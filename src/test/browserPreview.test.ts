// @vitest-environment node
/**
 * The scripts the dev-only browser preview (dev/browserPreview.ts) adds to a deck page, which
 * mirror src-tauri/src/protocol.rs.
 */
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

import {
  attachments,
  branches,
  changedFiles,
  commitHistory,
  createBranch,
  fileText,
  libraryFolder,
  pageFor,
  readDeck,
  scriptTags,
  singleSlide,
  stageFile,
  stageScriptAt,
  stageScripts,
  switchBranch,
} from "../../dev/browserPreview";
import OVERFLOW from "../../src-tauri/assets/overflow.js?raw";
import PASTEBOARD from "../../src-tauri/assets/pasteboard.js?raw";
import RUNTIME from "../../src-tauri/assets/runtime.js?raw";
import { openDeck } from "./deckDom";
import { EDITOR } from "./editorSource";
import DECK from "./fixtures/single-slide/deck.html?raw";
import SECOND from "./fixtures/single-slide/second.html?raw";
import SECOND_EDITED from "./fixtures/single-slide/second-edited.html?raw";

const scripts = (query: string) => stageScripts(new URLSearchParams(query));
const sources = (query: string) => scripts(query).map((script) => script.source);

describe("the text of a previewed file", () => {
  it("is its start, or nothing for a file that is not text or not there", () => {
    const root = mkdtempSync(join(tmpdir(), "slop-text-"));
    try {
      writeFileSync(join(root, "a.md"), "# Plan");
      writeFileSync(join(root, "a.bin"), Buffer.from([1, 0, 2]));
      expect(fileText(join(root, "a.md"))).toEqual({ text: "# Plan", size: 6, truncated: false });
      expect(fileText(join(root, "a.md"), 3)).toEqual({ text: "# P", size: 6, truncated: true });
      expect(fileText(join(root, "a.bin"))).toEqual({ text: null, size: 3, truncated: false });
      expect(fileText(root)).toBeNull();
      expect(fileText(join(root, "gone"))).toBeNull();
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});

describe("browser preview scripts", () => {
  it("adds the pasteboard to pan, the show and edit, and overflow detection with the editor to edit", () => {
    expect(sources("embed&slide=a&edit=0")).toEqual([PASTEBOARD, OVERFLOW + EDITOR]);
    expect(sources("edit&pan")).toEqual([PASTEBOARD, OVERFLOW + EDITOR]);
    expect(sources("embed&slide=a&pan")).toEqual([PASTEBOARD]);
    expect(sources("show")).toEqual([PASTEBOARD]);
    expect(sources("embed&slide=edit&static")).toEqual([]);
    expect(sources("")).toEqual([]);
  });

  it("gives edit mode what the editor needs to run", () => {
    const posted: { type: string }[] = [];
    const window = openDeck(
      '<!DOCTYPE html><html><head></head><body><main class="deck"><section class="slide" id="intro"><h1>Hi</h1></section></main></body></html>',
      {
        url: "https://example.test/deck.html?embed&slide=intro&static&edit=0",
        size: [1920, 1080],
        parent: { postMessage: (data: { type: string }) => posted.push(data) },
        visual: true,
        scripts: [RUNTIME, ...sources("embed&slide=intro&static&edit=0")],
      },
    );
    expect(window.document.querySelector("[data-slop-ui]")).not.toBeNull();
    // The editor's last statement before it waits for the slide to show reports the slide's
    // background: it ran to its end.
    expect(posted.map((m) => m.type)).toContain("slop:edit-background");
  });

  it("loads the scripts by tag, in order, from addresses that serve them", () => {
    const tags = scriptTags(scripts("embed&slide=a&edit=0"));
    const addresses = [...tags.matchAll(/<script src="([^"]+)"><\/script>\n/g)].map((match) => match[1]!);
    expect(addresses.map((address) => address.split("/").at(-1))).toEqual(["pasteboard.js", "editor.js"]);
    expect(tags.replace(/<script src="[^"]+"><\/script>\n/g, "")).toBe("");
    // Plain scripts: they run where they stand, after the player, as the inlined ones did.
    expect(tags).not.toMatch(/defer|async|module/);
    expect(addresses.map(stageScriptAt)).toEqual([PASTEBOARD, OVERFLOW + EDITOR]);
    expect(stageScriptAt("/__deck/.app/0000000000000000/editor.js")).toBeNull();
    expect(stageScriptAt(addresses[0]!.replace("pasteboard.js", "other.js"))).toBeNull();
  });

  it("puts the tags at the end of the body instead of the scripts' source", () => {
    const html = '<html><body><main class="deck"></main><script>player</script></BODY></html>';
    const page = pageFor(html, new URLSearchParams("embed&slide=a&edit=0"));
    expect(page.indexOf("player")).toBeLessThan(page.indexOf("/pasteboard.js"));
    expect(page.indexOf("/pasteboard.js")).toBeLessThan(page.indexOf("/editor.js"));
    expect(page.indexOf("/editor.js")).toBeLessThan(page.indexOf("</BODY>"));
    expect(page.length).toBeLessThan(html.length + 300);
    expect(pageFor(html, new URLSearchParams("static"))).toBe(html);
  });
});

describe("browser preview: one slide for a preview", () => {
  it("cuts the shared example exactly as the app does", () => {
    // src-tauri/src/html/single.rs is held to the same two files.
    expect(singleSlide(DECK, "#2")).toBe(SECOND);
    expect(singleSlide(SECOND, "#2")).toBe(SECOND);
    expect(singleSlide(DECK, "#2", true)).toBe(SECOND_EDITED);
  });

  it("keeps every id of the deck in the editor's page, and only there", () => {
    const edited = pageFor(DECK, new URLSearchParams("embed&slide=end&v=1&static&pan&edit=0"));
    expect(edited).toContain(`<i id="el-1"></i><i ID='logo'></i></section>`);
    expect(edited).toContain("<i id=clip></i></section>");
    expect(edited).not.toContain("assets/logo.png");
    const thumbnail = pageFor(DECK, new URLSearchParams("embed&slide=end&v=1&static"));
    expect(thumbnail).not.toContain("<i ");
  });

  it("keeps the slide a preview names, by id or position, as the player finds it", () => {
    const whole = (reference: string) => {
      const page = singleSlide(DECK, reference);
      return ["logo.png", "second.png", "plan.mp4", "Bye"].filter((mark) => page.includes(mark));
    };
    expect(whole("intro")).toEqual(["logo.png"]);
    expect(whole("plan")).toEqual(["plan.mp4"]);
    expect(whole("end")).toEqual(["Bye"]);
    expect(whole("#2")).toEqual(["second.png"]);
    expect(whole("#99")).toEqual(["Bye"]);
    expect(whole("#0")).toEqual(["logo.png"]);
    expect(whole("unknown")).toEqual(["logo.png"]);
    expect(whole("")).toEqual(["logo.png"]);
    expect(whole("in-script")).toEqual(["logo.png"]);
  });

  it("serves a preview its slide alone and the show the whole deck", () => {
    const preview = pageFor(DECK, new URLSearchParams("embed&slide=plan&v=1&static"));
    expect(preview).toContain("assets/plan.mp4");
    expect(preview).not.toContain("assets/logo.png");
    expect(preview).not.toContain("assets/cover.jpg");
    expect(preview).toContain("assets/odd.png");
    expect(pageFor(DECK, new URLSearchParams("v=1&show"))).toContain("assets/logo.png");
    expect(pageFor(DECK, new URLSearchParams("slide=plan"))).toBe(DECK);
    expect(singleSlide("<html><body><p>Page</p></body></html>", "a")).toBe("<html><body><p>Page</p></body></html>");
  });
});

describe("browser preview: the library", () => {
  it("is SlopSlides, or the folder by the app's first name where only that is there", () => {
    const documents = mkdtempSync(join(tmpdir(), "slopslides-library-"));
    try {
      expect(libraryFolder(documents)).toBe(join(documents, "SlopSlides"));
      mkdirSync(join(documents, "SlopSlide"));
      expect(libraryFolder(documents)).toBe(join(documents, "SlopSlide"));
      mkdirSync(join(documents, "SlopSlides"));
      expect(libraryFolder(documents)).toBe(join(documents, "SlopSlides"));
    } finally {
      rmSync(documents, { recursive: true, force: true });
    }
  });
});

describe("browser preview: the deck it reads", () => {
  it("tells the slides pasted with another deck's styles by their class, as the app does", () => {
    const folder = mkdtempSync(join(tmpdir(), "slopslides-deck-"));
    try {
      const file = join(folder, "deck.html");
      writeFileSync(
        file,
        [
          `<title>Talk</title>`,
          `<section class="slide" id="own"><p class="pasted-3f9a2c">Not a slide's class</p></section>`,
          `<section class="slide pasted-3f9a2c" id="brought" data-locked></section>`,
          `<section id="quoted" class='layout-title-3f9a2c pasted-77b1d0 slide'></section>`,
          `<section class="slide pasted-styles" id="named"></section>`,
        ].join("\n"),
      );
      expect(readDeck(file).slides.map((s) => [s.id, s.pasted, s.locked])).toEqual([
        ["own", null, false],
        ["brought", "pasted-3f9a2c", true],
        ["quoted", "pasted-77b1d0", false],
        ["named", null, false],
      ]);
    } finally {
      rmSync(folder, { recursive: true, force: true });
    }
  });
});

describe("browser preview: the files around a deck", () => {
  /** A repository whose last commit has a deck in `talk/` that shows `assets/a.png` on its slide `a`. */
  function repository() {
    const root = mkdtempSync(join(tmpdir(), "slopslides-files-"));
    const git = (...args: string[]) =>
      execFileSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.com", ...args], { cwd: root });
    const write = (name: string, text: string) => writeFileSync(join(root, name), text);
    mkdirSync(join(root, "talk/assets"), { recursive: true });
    git("init", "-q");
    write("talk/deck.html", `<section class="slide" id="a"><img src="assets/a.png"></section>`);
    write("talk/assets/a.png", "old");
    git("add", "-A");
    git("commit", "-q", "-m", "First");
    return { root, deck: join(root, "talk/deck.html"), write };
  }

  it("lists what changed or is new, as the app does, and stages one file at a time", () => {
    const { root, deck, write } = repository();
    try {
      expect(changedFiles(deck)).toEqual([]);
      write(
        "talk/deck.html",
        `<section class="slide" id="a"><img src="assets/a.png"></section><section class="slide" id="b"><img src="assets/new.png"></section>`,
      );
      write("talk/assets/a.png", "new");
      write("talk/assets/new.png", "new");
      write("talk/notes.txt", "x");
      write("elsewhere.txt", "x");
      const unstaged = [
        { path: "assets/a.png", status: "modified", staged: false, used: true, slides: ["a"] },
        { path: "assets/new.png", status: "added", staged: false, used: true, slides: ["b"] },
        { path: "notes.txt", status: "added", staged: false, used: false, slides: [] },
      ];
      expect(changedFiles(deck)).toEqual(unstaged);

      stageFile(deck, "assets/new.png", true);
      expect(changedFiles(deck).map((file) => file.staged)).toEqual([false, true, false]);
      stageFile(deck, "assets/new.png", false);
      expect(changedFiles(deck)).toEqual(unstaged);

      rmSync(join(root, "talk/assets/a.png"));
      expect(changedFiles(deck)[0]).toMatchObject({ path: "assets/a.png", status: "deleted" });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("lists the committed files of assets/ that did not change, as the app does", () => {
    const { root, deck, write } = repository();
    try {
      expect(attachments(deck)).toEqual([{ path: "assets/a.png", used: true, slides: ["a"] }]);
      write("talk/assets/new.png", "new");
      write("talk/notes.txt", "x");
      expect(attachments(deck), "new files are changes, and only assets/ is listed").toHaveLength(1);
      write("talk/deck.html", `<section class="slide" id="a"></section>`);
      expect(attachments(deck)).toEqual([{ path: "assets/a.png", used: false, slides: [] }]);
      write("talk/assets/a.png", "new");
      expect(attachments(deck), "a changed file is among the changes instead").toEqual([]);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("lists the commits with their parents and the names that point at them", () => {
    const { root, deck, write } = repository();
    const git = (...args: string[]) =>
      execFileSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.com", ...args], { cwd: root })
        .toString()
        .trim();
    try {
      const branch = git("symbolic-ref", "--short", "HEAD");
      const first = git("rev-parse", "HEAD");
      git("tag", "v1");
      git("update-ref", `refs/remotes/origin/${branch}`, "HEAD");
      write("talk/deck.html", "second");
      git("commit", "-qam", "Second, with\x1fa field mark");
      const second = git("rev-parse", "HEAD");

      const graph = commitHistory(deck);
      expect(graph).toMatchObject({ uncommitted: false, hasMore: false });
      expect(graph.commits).toMatchObject([
        {
          hash: second,
          parents: [first],
          author: "Test",
          subject: "Second, with\x1fa field mark",
          refs: [{ kind: "head", name: branch }],
          head: true,
        },
        {
          hash: first,
          parents: [],
          subject: "First",
          refs: [
            { kind: "remote", name: `origin/${branch}` },
            { kind: "tag", name: "v1" },
          ],
          head: false,
        },
      ]);
      expect(second.startsWith(graph.commits[0]!.shortHash)).toBe(true);
      expect(graph.commits[0]!.date).toBeGreaterThan(1_600_000_000);

      write("talk/assets/new.png", "new");
      const limited = commitHistory(deck, 1);
      expect(limited.commits.map((commit) => commit.subject)).toEqual(["Second, with\x1fa field mark"]);
      expect(limited).toMatchObject({ uncommitted: true, hasMore: true });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("makes a branch with what is not committed, and switches when nothing would be overwritten", () => {
    const { root, deck, write } = repository();
    const git = (...args: string[]) => execFileSync("git", args, { cwd: root }).toString().trim();
    try {
      const first = git("symbolic-ref", "--short", "HEAD");
      expect(branches(deck)).toEqual([{ name: first, current: true }]);
      const edited = `<section class="slide" id="a"><img src="assets/a.png"></section><section class="slide" id="b"></section>`;
      write("talk/deck.html", edited);

      createBranch(deck, " talks/q3 ");
      expect(branches(deck).find((branch) => branch.current)?.name).toBe("talks/q3");
      expect(readFileSync(deck, "utf8")).toBe(edited);
      expect(() => createBranch(deck, "talks/q3")).toThrow("A branch named talks/q3 already exists.");
      for (const name of ["", "two words", "-x", "@{-1}"]) {
        expect(() => createBranch(deck, name), name).toThrow("That is not a name a branch can have.");
      }

      git("-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qam", "Second");
      write("talk/deck.html", "mine");
      expect(() => switchBranch(deck, first)).toThrow("would be overwritten");
      expect(readFileSync(deck, "utf8")).toBe("mine");
      expect(() => switchBranch(deck, "nowhere")).toThrow("There is no branch named nowhere.");

      write("talk/deck.html", edited);
      switchBranch(deck, first);
      expect(readFileSync(deck, "utf8")).not.toBe(edited);
      expect(branches(deck).find((branch) => branch.current)?.name).toBe(first);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("stages nothing outside the deck's folder, nor the deck", () => {
    const { root, deck, write } = repository();
    try {
      write("elsewhere.txt", "x");
      for (const name of [
        "../elsewhere.txt",
        "assets/../../elsewhere.txt",
        join(root, "elsewhere.txt"),
        "",
        "deck.html",
      ]) {
        expect(() => stageFile(deck, name, true), name).toThrow("not in this deck's folder");
      }
      expect(readFileSync(join(root, "elsewhere.txt"), "utf8")).toBe("x");
      const staged = execFileSync("git", ["diff", "--cached", "--name-only"], { cwd: root }).toString();
      expect(staged).toBe("");
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});
