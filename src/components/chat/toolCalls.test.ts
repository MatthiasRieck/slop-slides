import { FileText, Globe, Pencil, Search, SquareTerminal, Wrench } from "lucide-react";
import { describe, expect, it } from "vitest";

import { slideNumbers } from "../../lib/slideNumbers";
import {
  describeTool,
  editedIds,
  editedSlide,
  editLines,
  groupParts,
  stepsLabel,
  type ToolPart,
  textLanguage,
  toolArguments,
  toolName,
} from "./toolCalls";

const DECK = "/decks/talk/deck.html";

const tool = (name: string, input: Record<string, unknown>): ToolPart => ({
  kind: "tool",
  id: name,
  name,
  input,
  status: "done",
});

describe("describeTool", () => {
  it.each([
    ["Write", { file_path: "/decks/talk/deck.html" }, FileText, "Wrote", "deck.html"],
    ["Edit", { file_path: "\\decks\\talk\\assets\\x.css" }, Pencil, "Edited", "assets/x.css"],
    ["Edit", { file_path: "/decks/talk-old/deck.html" }, Pencil, "Edited", "/decks/talk-old/deck.html"],
    ["MultiEdit", { file_path: "/elsewhere/file.txt" }, Pencil, "Edited", "/elsewhere/file.txt"],
    ["Read", { file_path: "/decks/talk/assets/notes.md" }, FileText, "Read", "assets/notes.md"],
    ["Grep", { pattern: 'class="slide"' }, Search, "Searched", 'class="slide"'],
    ["Glob", { pattern: "assets/*" }, Search, "Searched", "assets/*"],
    ["WebSearch", { query: "pitch deck tips" }, Globe, "Searched the web for", "pitch deck tips"],
    ["WebFetch", { url: "https://example.com" }, Globe, "Fetched", "https://example.com"],
    ["Bash", { command: "ls assets" }, SquareTerminal, "Ran", "ls assets"],
    ["TodoWrite", { todos: [] }, Wrench, "Todo write", ""],
    ["mcp__github__create_issue", { title: "x" }, Wrench, "Create issue", ""],
    ["mcp__docs__search", { q: "x" }, Wrench, "Search", ""],
    ["mcp__slopslide__lint_deck", { path: "talk/deck.html" }, Wrench, "Checked the deck's HTML", "talk/deck.html"],
    ["lint_deck", {}, Wrench, "Checked the deck's HTML", ""],
    ["mcp__slopslide__open_file", { path: "talk/notes.md" }, Wrench, "Opened", "talk/notes.md"],
    ["mcp__slopslide__render_slide", { path: "talk/deck.html" }, Wrench, "Looked at the slides", "talk/deck.html"],
    ["mcp__slopslide__set_narration_audio", { slide: "intro" }, Wrench, "Set the narration audio of", "intro"],
    ["mcp__slopslide__narration_timeline", {}, Wrench, "Read the narration timeline", ""],
    ["mcp__slopslide__narration_beats", { slide: "intro" }, Wrench, "Set the narration beats of", "intro"],
    ["mcp__slopslide__generate_narration_audio", {}, Wrench, "Generated narration audio", ""],
    ["mcp__slopslide__ask_user", { questions: [] }, Wrench, "Asked you", ""],
    ["mcp__slopslide__export_deck", { format: "pdf" }, Wrench, "Exported the deck as", "pdf"],
    ["Write", { file_path: 42 }, FileText, "Wrote", ""],
  ])("describes %s calls", (name, input, icon, label, target) => {
    expect(describeTool(tool(name, input), DECK)).toEqual({ icon, label, target });
  });
});

describe("toolArguments", () => {
  it("lists text as it is and anything else as JSON, leaving out what is missing", () => {
    const part = tool("Edit", {
      file_path: "/decks/talk/deck.html",
      new_string: "<h1>\n  New\n</h1>",
      replace_all: false,
      limit: 20,
      edits: [{ a: 1 }],
      nothing: null,
    });
    expect(toolArguments(part)).toEqual([
      { name: "file_path", value: "/decks/talk/deck.html" },
      { name: "new_string", value: "<h1>\n  New\n</h1>" },
      { name: "replace_all", value: "false" },
      { name: "limit", value: "20" },
      { name: "edits", value: '[\n  {\n    "a": 1\n  }\n]' },
    ]);
  });

  it("lists nothing for a call without arguments, or one saved without any", () => {
    expect(toolArguments(tool("lint_deck", {}))).toEqual([]);
    expect(toolArguments({ ...tool("lint_deck", {}), input: null as unknown as Record<string, unknown> })).toEqual([]);
  });
});

describe("editedSlide", () => {
  const slides = slideNumbers([{ id: "intro" }, { id: "outro" }]);
  /** The slide `edit` of the file `target` touched. */
  const touched = (edit: ToolPart, target = "deck.html") => editedSlide(editedIds(edit, target, DECK), slides);

  it("finds the slide an edit of the deck file touched, in the new text or else the old", () => {
    const edit = tool("Edit", { old_string: `<section id="intro">`, new_string: `<section class="slide" id='outro'>` });
    expect(touched(edit)).toBe("outro");
    expect(touched(tool("Edit", { old_string: `<section id="intro">` }))).toBe("intro");
  });

  it("finds nothing for unknown ids or other files", () => {
    expect(touched(tool("Edit", { new_string: `<div id="not-a-slide">` }))).toBeNull();
    expect(touched(tool("Edit", { new_string: `<section id="intro">` }), "notes.html")).toBeNull();
  });

  it("reads the ids of an edit in the order to look for a slide among them, new text first", () => {
    const edit = tool("Edit", { old_string: `<section id="intro">`, new_string: `<b id="x"><i id='outro'>` });
    expect(editedIds(edit, "deck.html", DECK)).toEqual(["x", "outro", "intro"]);
  });

  it("reads nothing of an edit of another file, or of a call that edits no text", () => {
    const other = editedIds(tool("Edit", { new_string: `<section id="intro">` }), "notes.html", DECK);
    expect(other).toEqual([]);
    // The same empty list each time: a row that asks about it has nothing new to render.
    expect(editedIds(tool("Read", { file_path: DECK }), "deck.html", DECK)).toBe(other);
  });
});

describe("toolName", () => {
  it("leaves out what agents put before the tool of an MCP server", () => {
    expect(toolName("mcp__slopslide__lint_deck")).toBe("lint_deck");
    expect(toolName("mcp__my_server__do__it")).toBe("do__it");
    expect(toolName("Bash")).toBe("Bash");
  });
});

describe("groupParts", () => {
  const text = (value: string) => ({ kind: "text" as const, text: value });
  const kinds = (parts: Parameters<typeof groupParts>[0]) =>
    groupParts(parts).map((group) => (group.kind === "part" ? group.part.kind : group.tools.map((t) => t.id)));

  it("puts tool calls in a row into one group of steps", () => {
    const parts = [
      text("First"),
      tool("a", {}),
      tool("b", {}),
      tool("c", {}),
      text("Then"),
      tool("d", {}),
      tool("e", {}),
    ];
    expect(kinds(parts)).toEqual(["text", ["a", "b", "c"], "text", ["d", "e"]]);
  });

  const keys = (parts: Parameters<typeof groupParts>[0], fold?: boolean) =>
    groupParts(parts, fold).map((group) => (group.kind === "part" ? group.key : group.tools.map((t) => t.id)));

  it("leaves a tool call on its own a row, not a fold of steps, each text with a key of its own", () => {
    const groups = groupParts([text("First"), tool("a", {}), text("Then")]);
    expect(groups.map((g) => g.kind)).toEqual(["part", "tools", "part"]);
    expect(keys([text("First"), tool("a", {}), text("Then")])).toEqual(["text-0", ["a"], "text-1"]);
  });

  it("shows each tool call while the reply comes in, those in a row as the rows of one group", () => {
    const groups = groupParts([text("First"), tool("a", {}), tool("b", {}), text("Then"), tool("c", {})], false);
    expect(groups.map((g) => g.kind)).toEqual(["part", "tools", "part", "tools"]);
    expect(keys([text("First"), tool("a", {}), tool("b", {}), text("Then"), tool("c", {})], false)).toEqual([
      "text-0",
      ["a", "b"],
      "text-1",
      ["c"],
    ]);
  });

  it("keeps the key of a text when a blank text before it goes, as it does when the agent calls a tool", () => {
    const before = [text("First"), text(" "), tool("a", {}), text("Then")];
    const after = before.filter((part) => part.kind !== "text" || part.text.trim() !== "");
    expect(keys(before, false)).toEqual(["text-0", ["a"], "text-1"]);
    expect(keys(after, false)).toEqual(keys(before, false));
  });

  it("names approvals and reviews by their ids", () => {
    const approval = { kind: "approval" as const, status: "pending" as const, approval: { id: "ap1" } as never };
    const review = { kind: "approvalReview" as const, id: "rv1", status: "approved", detail: null };
    expect(keys([approval, review])).toEqual(["ap1", "rv1"]);
  });

  it("does not let blank text part two tool calls, and leaves it out", () => {
    expect(kinds([tool("a", {}), text("  \n"), tool("b", {})])).toEqual([["a", "b"]]);
    expect(kinds([text(" ")])).toEqual([]);
  });

  it("names a group by its steps, and says how many failed", () => {
    const failed: ToolPart = { ...tool("b", {}), status: "error" };
    expect(stepsLabel([tool("a", {}), tool("c", {})])).toBe("2 steps");
    expect(stepsLabel([tool("a", {}), failed, tool("c", {})])).toBe("3 steps · 1 failed");
  });
});

describe("editLines", () => {
  const edit = (input: Record<string, unknown>): ToolPart => ({
    kind: "tool",
    id: "t",
    name: "Edit",
    input,
    status: "done",
  });
  const shown = (part: ToolPart) => editLines(part)?.map((line) => `${line.change}: ${line.text}`);

  it("is null for a tool call that does not put one text in place of another", () => {
    expect(editLines(edit({ file_path: "a.html" }))).toBeNull();
    expect(editLines(edit({ file_path: "a.html", new_string: "x" }))).toBeNull();
    expect(editLines(edit({ old_string: 1, new_string: "x" }))).toBeNull();
  });

  it("tells the lines taken out from those put in", () => {
    expect(shown(edit({ old_string: "one\ntwo", new_string: "uno\ndos\ntres" }))).toEqual([
      "removed: one",
      "removed: two",
      "added: uno",
      "added: dos",
      "added: tres",
    ]);
  });

  it("leaves the lines both texts start and end with as they are, around the change", () => {
    expect(
      shown(edit({ old_string: "<ul>\n<li>a</li>\n</ul>", new_string: "<ul>\n<li>b</li>\n<li>c</li>\n</ul>" })),
    ).toEqual(["default: <ul>", "removed: <li>a</li>", "added: <li>b</li>", "added: <li>c</li>", "default: </ul>"]);
  });

  it("counts a line once when the texts overlap: lines put in before the same line, or taken out", () => {
    expect(shown(edit({ old_string: "a", new_string: "a\na" }))).toEqual(["default: a", "added: a"]);
    expect(shown(edit({ old_string: "a\na", new_string: "a" }))).toEqual(["default: a", "removed: a"]);
  });

  it("shows a text put in where there was none, or taken out for nothing, and no line for a text that is empty", () => {
    expect(shown(edit({ old_string: "", new_string: "new\n" }))).toEqual(["added: new"]);
    expect(shown(edit({ old_string: "old", new_string: "" }))).toEqual(["removed: old"]);
    expect(shown(edit({ old_string: "", new_string: "" }))).toEqual([]);
  });
});

describe("textLanguage", () => {
  it("reads a command as a shell's", () => {
    expect(textLanguage("command", "ls -la", "")).toBe("bash");
  });

  it("reads what is written to a file as that file's language, by its name", () => {
    expect(textLanguage("content", "<section>", "/decks/talk/deck.html")).toBe("html");
    expect(textLanguage("content", "a { }", "/decks/talk/Theme.CSS")).toBe("css");
    expect(textLanguage("content", "plain", "/decks/talk/notes.txt")).toBe("");
    // Only the content is the file's: its path is a path.
    expect(textLanguage("file_path", "/decks/talk/deck.html", "/decks/talk/deck.html")).toBe("");
  });

  it("reads what looks like JSON as JSON, an argument or the output", () => {
    expect(textLanguage("slides", '["intro",\n "outro"]', "")).toBe("json");
    expect(textLanguage("", ' {"ok": true}\n', "")).toBe("json");
    expect(textLanguage("", "{not closed", "")).toBe("");
    expect(textLanguage("", "logo.png", "")).toBe("");
  });
});
