// @vitest-environment node
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const docs = ["README.md", "docs/features.md"];

/** Every link and image target of a Markdown text: `[text](target)`, `![alt](target)`
 * and the `src` / `href` of inline HTML. Fenced code is left out. */
function targets(markdown: string): string[] {
  const prose = markdown.replace(/^```[\s\S]*?^```/gm, "");
  const found: string[] = [];
  for (const match of prose.matchAll(/!?\[[^\]]*\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)/g)) {
    found.push(match[1] ?? "");
  }
  for (const match of prose.matchAll(/\b(?:src|href)="([^"]+)"/g)) found.push(match[1] ?? "");
  return found;
}

const isRelative = (target: string) => !/^([a-z][a-z0-9+.-]*:|\/\/|#)/i.test(target);

/** GitHub's anchor for a heading. */
function slug(heading: string): string {
  return heading
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N} _-]/gu, "")
    .replace(/ /g, "-");
}

function anchors(markdown: string): Set<string> {
  const prose = markdown.replace(/^```[\s\S]*?^```/gm, "");
  return new Set([...prose.matchAll(/^#{1,6}\s+(.+)$/gm)].map((match) => slug(match[1] ?? "")));
}

/** The relative targets of a document, as paths from the repository root, with their anchor. */
function relativeTargets(doc: string): { path: string; anchor: string }[] {
  const text = readFileSync(resolve(root, doc), "utf8");
  return targets(text)
    .filter(isRelative)
    .map((target) => {
      const [file, anchor = ""] = target.split("#");
      const path = relative(root, resolve(root, dirname(doc), decodeURIComponent(file ?? "")));
      return { path, anchor };
    });
}

describe("targets", () => {
  it("finds images, links and inline HTML, but not what is in a code block", () => {
    const text = [
      "![alt (text)](docs/media/a.png)",
      '[clip](docs/media/b.mp4 "title") and [site](https://example.com)',
      '<img src="docs/media/c.png" width="300" alt="c">',
      "```",
      "[not](a/link.md)",
      "```",
    ].join("\n");
    expect(targets(text)).toEqual(["docs/media/a.png", "docs/media/b.mp4", "https://example.com", "docs/media/c.png"]);
  });
});

describe("slug", () => {
  it("makes the anchor GitHub gives a heading", () => {
    expect(slug("How it works")).toBe("how-it-works");
    expect(slug("See what changed with Git")).toBe("see-what-changed-with-git");
    expect(slug("The deck's HTML")).toBe("the-decks-html");
  });
});

describe.each(docs)("%s", (doc) => {
  it("exists", () => {
    expect(existsSync(resolve(root, doc))).toBe(true);
  });

  it("links only to files that exist", () => {
    const missing = relativeTargets(doc)
      .map((target) => target.path)
      .filter((path) => !existsSync(resolve(root, path)));
    expect(missing).toEqual([]);
  });

  it("links only to headings that exist", () => {
    const missing = relativeTargets(doc)
      .filter((target) => target.anchor && target.path.endsWith(".md"))
      .filter((target) => !anchors(readFileSync(resolve(root, target.path), "utf8")).has(target.anchor))
      .map((target) => `${target.path}#${target.anchor}`);
    expect(missing).toEqual([]);
  });
});

describe("README.md", () => {
  it("has media to show", () => {
    expect(readdirSync(resolve(root, "docs/media")).length).toBeGreaterThan(0);
  });

  it("uses every file in docs/media", () => {
    const used = new Set(relativeTargets("README.md").map((target) => target.path.replaceAll("\\", "/")));
    const unused = readdirSync(resolve(root, "docs/media"))
      .filter((name) => !name.startsWith("."))
      .map((name) => `docs/media/${name}`)
      .filter((path) => !used.has(path));
    expect(unused).toEqual([]);
  });

  it("shows every clip as a GIF and links its MP4", () => {
    const media = readdirSync(resolve(root, "docs/media"));
    const gifs = media.filter((name) => name.endsWith(".gif")).map((name) => name.slice(0, -4));
    const mp4s = media.filter((name) => name.endsWith(".mp4")).map((name) => name.slice(0, -4));
    expect(gifs.sort()).toEqual(mp4s.sort());
    // GitHub plays no video from the repository: the GIF is the picture, the MP4 only a link.
    const readme = readFileSync(resolve(root, "README.md"), "utf8");
    const shown = (name: string) =>
      readme.includes(`src="docs/media/${name}"`) || readme.includes(`](docs/media/${name})`);
    expect(gifs.filter((name) => !shown(`${name}.gif`))).toEqual([]);
    expect(mp4s.filter((name) => !readme.includes(`href="docs/media/${name}.mp4"`))).toEqual([]);
    expect(readme).not.toMatch(/(src="|!\[[^\]]*\]\()[^")]*\.mp4/);
  });

  it("links to the feature reference", () => {
    const paths = relativeTargets("README.md").map((target) => target.path.replaceAll("\\", "/"));
    expect(paths).toContain("docs/features.md");
  });
});
