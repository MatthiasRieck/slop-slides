// What a workspace file shows as in the main area (see components/FileViewer.tsx), told by its name.
import type { OpenedFile } from "./api";
import { isImage } from "./drop";
import { basename } from "./utils";

/** How a file shows when it is more than its text. */
export type Rendering = "page" | "image" | "pdf" | "audio" | "video" | "markdown" | "table";

export interface FilePreview {
  /** Null for a file that is only its text, as far as its name tells. */
  rendering: Rendering | null;
  /** Its text can be shown: as all there is to it, or in place of what it renders as. */
  source: boolean;
}

/** The end of a file's name after its last dot, in lower case; empty when it has none. */
export function extensionOf(path: string): string {
  const name = basename(path);
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
}

const RENDERINGS: Record<string, Rendering> = {
  bmp: "image",
  ico: "image",
  pdf: "pdf",
  mp3: "audio",
  m4a: "audio",
  wav: "audio",
  ogg: "audio",
  flac: "audio",
  mp4: "video",
  m4v: "video",
  mov: "video",
  webm: "video",
  md: "markdown",
  markdown: "markdown",
  csv: "table",
  tsv: "table",
};

export function previewOf(file: Pick<OpenedFile, "path" | "kind">): FilePreview {
  if (file.kind === "webpage" || file.kind === "slideshow") return { rendering: "page", source: true };
  const extension = extensionOf(file.path);
  const rendering = isImage(file.path) ? "image" : (RENDERINGS[extension] ?? null);
  const text = rendering === null || rendering === "markdown" || rendering === "table" || extension === "svg";
  return { rendering, source: text };
}

/** The languages the source of a file is colored in. */
export type SourceLanguage = "html" | "css" | "javascript" | "typescript" | "json" | "markdown" | "python" | "yaml";

const LANGUAGES: Record<string, SourceLanguage> = {
  html: "html",
  htm: "html",
  svg: "html",
  xml: "html",
  css: "css",
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  jsx: "javascript",
  ts: "typescript",
  mts: "typescript",
  tsx: "typescript",
  json: "json",
  md: "markdown",
  markdown: "markdown",
  py: "python",
  yml: "yaml",
  yaml: "yaml",
};

export const languageOf = (path: string): SourceLanguage | null => LANGUAGES[extensionOf(path)] ?? null;

/** What parts the cells of a table: the mark its first line has most of, outside quotes. */
export function delimiterOf(text: string): string {
  const counts: Record<string, number> = { ",": 0, ";": 0, "\t": 0 };
  let quoted = false;
  for (const char of text) {
    if (char === '"') quoted = !quoted;
    else if (quoted) continue;
    else if (char === "\n") break;
    else if (char in counts) counts[char]!++;
  }
  return Object.entries(counts).reduce((most, each) => (each[1] > most[1] ? each : most))[0];
}

/**
 * The rows of a CSV or TSV file, `limit` at most; `more` says there are others. Cells in quotes
 * may hold the delimiter, line breaks and quotes (written twice). Empty lines are no rows.
 */
export function parseTable(text: string, limit: number): { rows: string[][]; more: boolean } {
  const delimiter = delimiterOf(text);
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = "";
  let quoted = false;
  const endRow = () => {
    row.push(cell);
    cell = "";
    if (row.length > 1 || row[0] !== "") rows.push(row);
    row = [];
  };
  for (let at = 0; at < text.length; at++) {
    const char = text[at]!;
    if (quoted) {
      if (char !== '"') cell += char;
      else if (text[at + 1] === '"') {
        cell += '"';
        at++;
      } else quoted = false;
    } else if (char === '"' && cell === "") quoted = true;
    else if (char === delimiter) {
      row.push(cell);
      cell = "";
    } else if (char === "\n" || char === "\r") {
      if (char === "\r" && text[at + 1] === "\n") at++;
      endRow();
      // One past the limit tells that there are more.
      if (rows.length > limit) return { rows: rows.slice(0, limit), more: true };
    } else cell += char;
  }
  endRow();
  return { rows: rows.slice(0, limit), more: rows.length > limit };
}

/** `text` without the YAML settings some Markdown files start with, between two lines of `---`. */
export const withoutFrontmatter = (text: string) =>
  text.replace(/^---[ \t]*\r?\n[\s\S]*?\r?\n---[ \t]*(?:\r?\n|$)/, "");
