import { describe, expect, it } from "vitest";

import type { FileKind } from "./api";
import { delimiterOf, languageOf, parseTable, previewOf, withoutFrontmatter } from "./filePreview";

const preview = (path: string, kind: FileKind = "file") => previewOf({ path, kind });

describe("previewOf", () => {
  it.each([
    ["site/index.html", "webpage", "page", true],
    ["reveal.html", "slideshow", "page", true],
    ["a/photo.JPG", "file", "image", false],
    ["a/logo.svg", "file", "image", true],
    ["report.pdf", "file", "pdf", false],
    ["voice.wav", "file", "audio", false],
    ["clip.mp4", "file", "video", false],
    ["README.md", "file", "markdown", true],
    ["q3.csv", "file", "table", true],
    ["main.rs", "file", null, true],
    ["LICENSE", "file", null, true],
    // The dot is the folder's.
    ["v1.pdf/notes", "file", null, true],
  ] as const)("shows %s (%s) as %s", (path, kind, rendering, source) => {
    expect(preview(path, kind)).toEqual({ rendering, source });
  });
});

describe("languageOf", () => {
  it("goes by the end of the name", () => {
    expect(languageOf("a/style.CSS")).toBe("css");
    expect(languageOf("a/data.yml")).toBe("yaml");
    expect(languageOf("Makefile")).toBeNull();
    expect(languageOf("notes.txt")).toBeNull();
  });
});

describe("parseTable", () => {
  it("reads quoted cells with delimiters, line breaks and quotes in them", () => {
    const text = 'name,note\r\n"Rieck, M.","said ""hi""\nthen left"\r\n\r\nempty,\r\n';
    expect(parseTable(text, 10)).toEqual({
      rows: [
        ["name", "note"],
        ["Rieck, M.", 'said "hi"\nthen left'],
        ["empty", ""],
      ],
      more: false,
    });
  });

  it("finds out what parts the cells", () => {
    expect(delimiterOf('"a,b,c";d\n1,2,3')).toBe(";");
    expect(delimiterOf("a\tb,c\td")).toBe("\t");
    expect(parseTable("Jahr;Umsatz\n2025;1,5", 10).rows).toEqual([
      ["Jahr", "Umsatz"],
      ["2025", "1,5"],
    ]);
  });

  it("stops at the limit and says whether there are more rows", () => {
    expect(parseTable("a\nb\nc", 2)).toEqual({ rows: [["a"], ["b"]], more: true });
    expect(parseTable("a\nb\n", 2)).toEqual({ rows: [["a"], ["b"]], more: false });
    expect(parseTable("", 2)).toEqual({ rows: [], more: false });
  });
});

describe("withoutFrontmatter", () => {
  it("takes away the settings a file starts with, and nothing else", () => {
    expect(withoutFrontmatter("---\ntitle: Q3\n---\n# Q3")).toBe("# Q3");
    expect(withoutFrontmatter("# Q3\n\n---\n\nText\n\n---\n")).toBe("# Q3\n\n---\n\nText\n\n---\n");
  });
});
