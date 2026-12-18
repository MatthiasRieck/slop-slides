import { describe, expect, it } from "vitest";

import type { LintIssue, OpenedFile } from "../lib/api";
import { DEFAULT_SIZE } from "../lib/slideSize";
import { DECK_HTML, deckFor } from "../test/fixtures";
import type { UserMessage } from "./messages";
import {
  buildPrompt,
  cleanNarrationPrompt,
  lintFixPrompt,
  type PromptContext,
  pastedLookPrompt,
  resizePrompt,
  withRevertNotes,
} from "./prompts";
import { DECK } from "./testing";

describe("the context sent with a message", () => {
  const message = (patch: Partial<UserMessage> = {}): UserMessage => ({
    id: "u",
    role: "user",
    text: "Make it blue",
    slide: null,
    attachments: [],
    createdAt: 0,
    ...patch,
  });
  const at = (patch: Partial<PromptContext> = {}): PromptContext => ({
    workspace: { path: "/decks/talk", name: "talk" },
    deck: DECK,
    openedFile: null,
    template: null,
    ...patch,
  });

  it("names a deck file that is not deck.html for the agent", () => {
    const deck = { ...DECK, id: "/ws/talks/q3.html", path: "/ws/talks/q3.html" };
    expect(buildPrompt(message({ slide: "#2" }), at({ workspace: { path: "/ws", name: "ws" }, deck }))).toBe(
      `[context]\nOpen file: talks/q3.html (deck)\nCurrent slide: <section id="#2"> in talks/q3.html (slide 2 of 3)\n[/context]\n\nMake it blue`,
    );
  });

  it("tells the agent when the selected slide is locked", () => {
    const deck = deckFor(DECK_HTML.replace(`id="outro"`, `id="outro" data-locked`));
    expect(buildPrompt(message({ slide: "outro" }), at({ deck }))).toBe(
      `[context]\nOpen file: deck.html (deck)\nCurrent slide: <section id="outro"> in deck.html (slide 3 of 3)\nThe current slide is locked (data-locked): do not change it.\n[/context]\n\nMake it blue`,
    );
  });

  it("mentions an empty deck and attached files", () => {
    const attachments = ["assets/a.png", "assets/b.csv"];
    expect(buildPrompt(message({ text: "Start", attachments }), at({ deck: { ...DECK, slides: [] } }))).toBe(
      "[context]\nOpen file: deck.html (deck)\nThe deck has no slides yet.\nAttached files: assets/a.png, assets/b.csv\n[/context]\n\nStart",
    );
  });

  it.each([
    [null, "No file open"],
    [
      { path: "site/index.html", absolute: "/decks/talk/site/index.html", kind: "webpage" },
      "Open file: site/index.html (web page)",
    ],
    [{ path: "notes.md", absolute: "/decks/talk/notes.md", kind: "file" }, "Open file: notes.md (file)"],
  ] as [OpenedFile | null, string][])("describes the open file %j when there is no deck", (openedFile, context) => {
    expect(buildPrompt(message(), at({ deck: null, openedFile }))).toBe(
      `[context]\n${context}\n[/context]\n\nMake it blue`,
    );
  });

  it("shortens long markup of the element the message is about", () => {
    const markup = `<svg>${"x".repeat(5000)}</svg>`;
    const element = { path: "#intro > svg", markup, name: "<svg>", added: false };
    const prompt = buildPrompt(message({ slide: "intro", element }), at());
    expect(prompt).toContain(`Its markup: ${markup.slice(0, 4000)}…\n`);
    expect(prompt).not.toContain(markup);
  });
});

describe("requests for the agent", () => {
  const issue = (patch: Partial<LintIssue> = {}): LintIssue => ({
    rule: "unclosed-tag",
    severity: "error",
    message: "<div> is never closed.",
    line: 12,
    slide: "intro",
    ...patch,
  });

  it("lintFixPrompt lists every issue and asks the agent to verify with its tool", () => {
    const prompt = lintFixPrompt([
      issue(),
      issue({ severity: "warning", rule: "title", message: "Needs a title.", line: 1, slide: null }),
    ]);
    expect(prompt).toContain("- line 12 error [unclosed-tag] (slide `intro`): <div> is never closed.");
    expect(prompt).toContain("- line 1 warning [title]: Needs a title.");
    expect(prompt).toMatch(/run the lint_deck tool to verify/);
    expect(prompt).toMatch(/^deck\.html does not pass/);
    expect(lintFixPrompt([], "q3.html")).toMatch(/^q3\.html does not pass/);
  });

  it("tells the agent about several undone turns at once", () => {
    expect(withRevertNotes([], "P")).toBe("P");
    expect(withRevertNotes([{ label: '"a"' }, { label: '"b"' }], "P")).toMatch(
      /^\[note\]The user undid the changes your turns for the messages "a", "b" made to the deck;.*\[\/note\]\n\nP$/,
    );
  });
});

describe("cleanNarrationPrompt", () => {
  it("names the slide, or every slide", () => {
    expect(cleanNarrationPrompt("intro")).toContain("the narration of slide `intro`");
    expect(cleanNarrationPrompt(null)).toContain("every slide");
  });

  it("asks for clean, fluent text and keeps the agent to the narration", () => {
    const prompt = cleanNarrationPrompt(null);
    for (const part of ["stutters", "clean, fluent", "same language", '<aside class="narration">', "locked slides"]) {
      expect(prompt).toContain(part);
    }
  });
});

describe("resizePrompt", () => {
  it("asks the agent to lay the deck out again for the new size", () => {
    const prompt = resizePrompt(DEFAULT_SIZE, { width: 8.5, height: 11, unit: "in" });
    expect(prompt).toContain("from landscape, 1920 × 1080 px to portrait, 8.5 × 11 in (816 × 1056 px)");
    expect(prompt).toContain("Re-lay out every slide for the new canvas");
    expect(prompt).toContain("Keep all content, slide ids");
  });
});

describe("pastedLookPrompt", () => {
  const BLOCK =
    "That deck's styles came along in the `slopslide:pasted pasted-3f9a2c` block (the `<style>` between the comments of that name in `<head>`), every rule scoped to the class `pasted-3f9a2c` on";
  const SHOW_THROUGH = "but rules of this deck that match the same elements can still show through.";
  const RESCALE =
    "reworking each layout for its shape and rescaling type, spacing and any fixed sizes or positions so nothing is clipped, overflows or leaves awkward empty space.";

  it("asks for the look the pasted slides had, fixed inside their block and nowhere else", () => {
    expect(pastedLookPrompt(["a", "b", "c"], "pasted-3f9a2c")).toBe(
      [
        "I pasted slides `a`, `b` and `c` from another deck.",
        "Make them look as they did there.",
        `${BLOCK} these slides, ${SHOW_THROUGH}`,
        "Render them and fix what the paste broke: fonts or colors that are this deck's, boxes, borders or decorations their markup does not ask for, overflow.",
        "Change or add rules only inside that block, each scoped to `.pasted-3f9a2c` the way its other rules are.",
        "Keep their content and ids, the `pasted-3f9a2c` class and the block's comments, and do not change this deck's own rules or its other slides.",
      ].join(" "),
    );
  });

  it("speaks of one slide as one, and of two without a comma", () => {
    const prompt = pastedLookPrompt(["title-2"], "pasted-3f9a2c");
    expect(prompt).toMatch(/^I pasted slide `title-2` from another deck\. Make it look as it did there\./);
    expect(prompt).toContain("scoped to the class `pasted-3f9a2c` on the slide, but");
    expect(prompt).toContain("Render it and fix what the paste broke");
    expect(prompt).toContain("decorations its markup does not ask for");
    expect(prompt).toContain("Keep its content and id, the `pasted-3f9a2c` class");
    expect(pastedLookPrompt(["a", "b"], "pasted-3f9a2c")).toMatch(/^I pasted slides `a` and `b` from another deck\./);
  });

  it("adds that they were made for another slide size, to lay out for this deck's", () => {
    const prompt = pastedLookPrompt(["a", "b"], "pasted-3f9a2c", {
      sourceSize: "1920x1080",
      size: { width: 1080, height: 1350, unit: "px" },
    });
    const resize = `The other deck's slides are landscape, 1920 × 1080 px and this deck's are portrait, 1080 × 1350 px: re-lay them out for this deck's canvas, ${RESCALE}`;
    expect(prompt).toContain(`overflow. ${resize} Change or add rules only inside that block`);
    // Without a size that differs, nothing is said about sizes.
    expect(pastedLookPrompt(["a", "b"], "pasted-3f9a2c", { sourceSize: null })).not.toContain("canvas");
    expect(pastedLookPrompt(["a", "b"], "pasted-3f9a2c")).not.toContain("canvas");
  });

  it("asks only for the layout when no styles came along, naming sizes as the deck's settings do", () => {
    expect(pastedLookPrompt(["a"], null, { sourceSize: "8.5x11in" })).toBe(
      [
        "I pasted slide `a` from another deck.",
        `The other deck's slides are portrait, 8.5 × 11 in (816 × 1056 px) and this deck's are landscape, 1920 × 1080 px: re-lay it out for this deck's canvas, ${RESCALE}`,
        "Keep its content and id, and do not change this deck's own rules or its other slides.",
      ].join(" "),
    );
    // A size the app cannot read is passed on as it came.
    expect(pastedLookPrompt(["a"], null, { sourceSize: "A4" })).toContain("The other deck's slides are A4 and");
  });

  it("has the deck's own rules rescaled too when the pasted slides are its only ones", () => {
    const size = { width: 1920, height: 1080, unit: "px" as const };
    expect(pastedLookPrompt(["a", "b"], null, { sourceSize: "8.5x11in", size, whole: true })).toBe(
      [
        "I pasted slides `a` and `b` from another deck.",
        `The other deck's slides are portrait, 8.5 × 11 in (816 × 1056 px) and this deck's are landscape, 1920 × 1080 px: re-lay them out for this deck's canvas, ${RESCALE}`,
        "Keep their content and ids, and keep the design system.",
        "They are this deck's only slides, so the deck's own rules are for them alone: rescale those too, in the deck's `<style>`.",
      ].join(" "),
    );
    const one = pastedLookPrompt(["a"], null, { sourceSize: "8.5x11in", whole: true });
    expect(one).toMatch(
      /Keep its content and id, and keep the design system\. It is this deck's only slide, so the deck's own rules are for it alone: rescale those too, in the deck's `<style>`\.$/,
    );
    // Rules that are the deck's own are not forbidden, as they are where it has other slides.
    expect(one).not.toContain("do not change");
    expect(pastedLookPrompt(["a"], null, { sourceSize: "8.5x11in" })).toContain(
      "do not change this deck's own rules or its other slides.",
    );
    // Slides that came with a block of styles are fixed in it, whatever else the deck holds.
    expect(pastedLookPrompt(["a"], "pasted-3f9a2c", { sourceSize: "8.5x11in", whole: true })).toBe(
      pastedLookPrompt(["a"], "pasted-3f9a2c", { sourceSize: "8.5x11in" }),
    );
  });
});
