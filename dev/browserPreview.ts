// Dev-only Vite plugin: lets the UI run in a plain browser (no Tauri) against the real deck
// library as its only workspace, read-only but for staging the files around a deck in its git
// repository. Used for visual checks; the desktop app uses the `slop://` protocol.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import type { Plugin } from "vite";

/** Like `library_root` in src-tauri/src/files.rs: a library from when the app was "SlopSlide" is kept. */
export function libraryFolder(documents: string): string {
  const current = path.join(documents, "SlopSlides");
  const legacy = path.join(documents, "SlopSlide");
  return !fs.existsSync(current) && fs.existsSync(legacy) && fs.statSync(legacy).isDirectory() ? legacy : current;
}

const library = libraryFolder(path.join(os.homedir(), "Documents"));
const userTemplates = path.join(os.homedir(), ".slopslides", "templates");
const builtinTemplates = new URL("../src-tauri/templates/", import.meta.url);
const asset = (name: string) => fs.readFileSync(new URL(`../src-tauri/assets/${name}`, import.meta.url), "utf8");

/** The slide editor: the parts in src-tauri/assets/editor/, joined in the order of their names, as src-tauri/build.rs joins them. */
export function editorScript(): string {
  const dir = new URL("../src-tauri/assets/editor/", import.meta.url);
  return fs
    .readdirSync(dir)
    .filter((name) => name.endsWith(".js"))
    .sort()
    .map((name) => fs.readFileSync(new URL(name, dir), "utf8"))
    .join("");
}

/** One of the app's own scripts for a deck page, by the name it is served under. */
export interface StageScript {
  name: string;
  source: string;
}

/**
 * Like `for_query` in src-tauri/src/protocol/scripts.rs: the scripts a deck page gets for its
 * query, in the order they run. `?pan` and `?show` add the pasteboard; `?edit` adds it too, then
 * overflow detection with the slide editor, which needs it, in one script.
 */
export function stageScripts(query: URLSearchParams): StageScript[] {
  const edit = query.has("edit");
  return [
    ...(edit || query.has("pan") || query.has("show")
      ? [{ name: "pasteboard.js", source: asset("pasteboard.js") }]
      : []),
    ...(edit ? [{ name: "editor.js", source: asset("overflow.js") + editorScript() }] : []),
  ];
}

/** First path segment of the app's scripts, as in src-tauri/src/protocol/scripts.rs. */
const APP_PREFIX = ".app";

/** What a script is, as a few hex digits: the version in its address, which is kept for good. */
const scriptVersion = (script: StageScript) => createHash("sha1").update(script.source).digest("hex").slice(0, 16);

/**
 * Like `tags` in src-tauri/src/protocol/scripts.rs: the tags that load `scripts`, each from an
 * address of its own that carries its version. Plain scripts, neither deferred nor asynchronous:
 * each runs where it stands, in order, as the page is read, right after the player.
 */
export function scriptTags(scripts: StageScript[]): string {
  return scripts
    .map((script) => `<script src="/__deck/${APP_PREFIX}/${scriptVersion(script)}/${script.name}"></script>\n`)
    .join("");
}

/** The script served at `/__deck/.app/<version>/<name>`; null for another version or name. */
export function stageScriptAt(pathname: string): string | null {
  const [, version, name] = /^\/__deck\/\.app\/([^/]+)\/([^/]+)$/.exec(pathname) ?? [];
  const all = stageScripts(new URLSearchParams("edit"));
  return all.find((script) => script.name === name && scriptVersion(script) === version)?.source ?? null;
}

/** A quoted or bare attribute value, as the first of its three groups that matched. */
const VALUE = String.raw`(?:"([^"]*)"|'([^']*)'|([^\s>]+))`;
const attribute = (tag: string, name: string) => {
  const found = new RegExp(String.raw`\s${name}\s*=\s*${VALUE}`, "i").exec(tag);
  return found ? (found[1] ?? found[2] ?? found[3] ?? "") : null;
};

/** The top-level slides of `html`: where each starts and ends, its opening tag and its id. */
function slideSpans(html: string) {
  // Comments and the text of scripts and styles are skipped whole; what is left are the tags.
  const scan =
    /<!--[\s\S]*?(?:-->|$)|<(script|style|textarea|title)\b[^>]*>[\s\S]*?(?=<\/\1|$)|<(\/?)section\b(?:"[^"]*"|'[^']*'|[^>"'])*>/gi;
  const slides: { start: number; end: number; open: string; id: string | null }[] = [];
  let open: { start: number; tag: string; depth: number } | null = null;
  for (const match of html.matchAll(scan)) {
    if (!/^<\/?section/i.test(match[0])) continue;
    const closing = match[2] === "/";
    if (open && !closing) open.depth++;
    else if (open && open.depth > 0) open.depth--;
    else if (open) {
      slides.push({
        start: open.start,
        end: match.index + match[0].length,
        open: open.tag,
        id: attribute(open.tag, "id"),
      });
      open = null;
    } else if (!closing && (attribute(match[0], "class") ?? "").split(/\s+/).includes("slide")) {
      open = { start: match.index, tag: match[0], depth: 0 };
    }
  }
  return slides;
}

/** The ids written inside a slide's markup (not on scripts or styles, nor in comments), each as it is written. */
function idsWithin(markup: string): string[] {
  const scan =
    /<!--[\s\S]*?(?:-->|$)|<(script|style|textarea|title)\b[^>]*>[\s\S]*?(?=<\/\1|$)|<[a-z][^\s/>]*(?:"[^"]*"|'[^']*'|[^>"'])*>/gi;
  const written = new RegExp(String.raw`(?<=\s)id\s*=\s*${VALUE}`, "i");
  return [...markup.matchAll(scan)].flatMap((match) => {
    const id = /^<[a-z]/i.test(match[0]) && !match[1] ? written.exec(match[0]) : null;
    return id && (id[1] ?? id[2] ?? id[3]) ? [id[0]] : [];
  });
}

/**
 * Like `single_slide` in src-tauri/src/html/single.rs: `html` with only the slide `reference`
 * names (an id, or a position as `#3`) left whole. Each other slide stays as its opening tag,
 * without a `style` that loads something, and `</section>`, so the slides keep their count and
 * places; with `ids`, for the slide editor, it also holds an empty element for each id that was
 * in it. Both are held to the same example (src/test/fixtures/single-slide).
 */
export function singleSlide(html: string, reference: string, ids = false): string {
  const slides = slideSpans(html);
  if (slides.length === 0) return html;
  // As the player's `indexFor` (src-tauri/assets/runtime.js) finds it.
  const byId = reference ? slides.findIndex((slide) => slide.id === reference) : 0;
  const position = Number.parseInt(reference.replace(/^#/, ""), 10);
  const fallback = Number.isNaN(position) ? 0 : Math.min(slides.length - 1, Math.max(0, position - 1));
  const kept = byId >= 0 ? byId : fallback;
  let out = "";
  let at = 0;
  slides.forEach((slide, index) => {
    out += html.slice(at, slide.start);
    if (index === kept) out += html.slice(slide.start, slide.end);
    else {
      const style = attribute(slide.open, "style");
      const loads = style?.includes("url(") ?? false;
      const tag = loads ? slide.open.replace(new RegExp(String.raw`(?<=\s)style\s*=\s*${VALUE}`, "i"), "") : slide.open;
      const inside = html.slice(slide.start + slide.open.length, slide.end);
      const holders = ids ? idsWithin(inside).map((id) => `<i ${id}></i>`) : [];
      out += `${tag}${holders.join("")}</section>`;
    }
    at = slide.end;
  });
  return out + html.slice(at);
}

/**
 * Like `page_for` in src-tauri/src/protocol.rs: a deck page as its frame asked for it, cut down
 * to the one slide a preview shows (`embed` with `slide`) and with the tags of the app's scripts
 * for the stage and the show.
 */
export function pageFor(html: string, query: URLSearchParams): string {
  const slide = query.has("embed") ? query.get("slide") : null;
  const page = slide === null ? html : singleSlide(html, slide, query.has("edit"));
  const added = stageScripts(query);
  return added.length > 0 ? beforeBodyEnd(page, scriptTags(added)) : page;
}

/** Like src-tauri/src/templates.rs: the user's templates first, then the built-in ones they do not replace. */
function listTemplates() {
  const read = (id: string, file: string, builtin: boolean) => {
    const html = fs.readFileSync(file, "utf8");
    const slides = [...html.matchAll(/<section\b[^>]*\bclass=["'][^"']*\bslide\b[^"']*["'][^>]*>/gi)].flatMap(
      (m) => /\bid=["']([^"']+)["']/i.exec(m[0])?.[1] ?? [],
    );
    const title = /<title>([^<]*)<\/title>/i.exec(html)?.[1] ?? id;
    return { id, title, builtin, path: builtin ? null : path.dirname(file), slides };
  };
  const own = fs.existsSync(userTemplates)
    ? fs
        .readdirSync(userTemplates)
        .filter((id) => !id.startsWith(".") && fs.existsSync(path.join(userTemplates, id, "deck.html")))
        .map((id) => read(id, path.join(userTemplates, id, "deck.html"), false))
    : [];
  const builtin = fs
    .readdirSync(builtinTemplates)
    .filter((f) => f.endsWith(".html"))
    .map((f) => f.slice(0, -5))
    .filter((id) => !own.some((t) => t.id === id))
    .map((id) => read(id, new URL(`${id}.html`, builtinTemplates).pathname, true));
  return [...own, ...builtin];
}

/** `html` with `scripts` (markup) at the end of its body, as the app adds them to a page it serves. */
function beforeBodyEnd(html: string, scripts: string): string {
  const at = html.toLowerCase().lastIndexOf("</body");
  return at < 0 ? html + scripts : html.slice(0, at) + scripts + html.slice(at);
}

/** A template's deck.html with the player runtime, as the app serves it. */
function templateHtml(id: string): string | null {
  const own = path.join(userTemplates, id, "deck.html");
  const builtin = new URL(`${id}.html`, builtinTemplates).pathname;
  const file =
    !id.includes("/") && fs.existsSync(own) ? own : !id.includes("/") && fs.existsSync(builtin) ? builtin : null;
  if (!file) return null;
  const html = fs.readFileSync(file, "utf8");
  if (html.includes("slopslide:runtime-js")) return html;
  const css = `<style>\n${asset("runtime.css")}</style><script>document.documentElement.setAttribute("data-slop-player", "");</script>`;
  const withCss = html.replace(/<head[^>]*>/i, (head) => head + css);
  return beforeBodyEnd(withCss, `<script>\n${asset("runtime.js")}</script>`);
}
/** Roughly src-tauri/src/git.rs: a file as of the last commit; null when it has none. */
function atHead(file: string): Buffer | null {
  try {
    const dir = path.dirname(file);
    return execFileSync("git", ["cat-file", "blob", `HEAD:./${path.basename(file)}`], {
      cwd: dir,
      stdio: ["ignore", "pipe", "ignore"],
    });
  } catch {
    return null;
  }
}

/** Slides by id, with their markup. */
const slidesOf = (html: string) =>
  [...html.matchAll(/<section\b[^>]*\bid="([^"]+)"[^>]*>[\s\S]*?<\/section>/g)].map((m) => ({
    id: m[1]!,
    markup: m[0],
  }));

/** The NUL-separated paths `git <args>` prints in `dir`; none when it fails. */
function gitPaths(dir: string, args: string[]): string[] {
  try {
    const out = execFileSync("git", args, { cwd: dir, stdio: ["ignore", "pipe", "ignore"] });
    return out.toString("utf8").split("\0").filter(Boolean);
  } catch {
    return [];
  }
}

/**
 * Like `changed` in src-tauri/src/git/files.rs: the files around the deck `file` that differ from
 * the last commit or are new, with whether the index has them as they are and where the deck
 * refers to them.
 */
export function changedFiles(file: string) {
  const dir = path.dirname(file);
  const html = fs.readFileSync(file, "utf8");
  const slides = slidesOf(html);
  const status = gitPaths(dir, ["diff", "--cached", "--name-status", "--no-renames", "-z", "--relative", "--", "."]);
  const committed = new Map<string, boolean>();
  for (let at = 0; at + 1 < status.length; at += 2) committed.set(status[at + 1]!, status[at] !== "A");
  const tracked = gitPaths(dir, ["diff", "--name-only", "-z", "--relative", "--", "."]);
  const fresh = gitPaths(dir, ["ls-files", "-o", "--exclude-standard", "-z"]);
  for (const name of tracked) if (!committed.has(name)) committed.set(name, true);
  for (const name of fresh) if (!committed.has(name)) committed.set(name, false);
  const unstaged = new Set([...tracked, ...fresh]);
  return [...committed]
    .filter(([name]) => name !== path.basename(file))
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([name, inCommit]) => ({
      path: name,
      status: !fs.existsSync(path.join(dir, name)) ? "deleted" : inCommit ? "modified" : "added",
      staged: !unstaged.has(name),
      used: html.includes(name),
      slides: slides.filter((slide) => slide.markup.includes(name)).map((slide) => slide.id),
    }));
}

/**
 * Like `unchanged` in src-tauri/src/git/files.rs: the files of the `assets/` folder around the
 * deck `file` that the repository has and that did not change, with where the deck refers to them.
 */
export function attachments(file: string) {
  const dir = path.dirname(file);
  const html = fs.readFileSync(file, "utf8");
  const slides = slidesOf(html);
  const changed = new Set(changedFiles(file).map((change) => change.path));
  // Relative to the deck's folder, as `--relative` gives the changed ones.
  const tracked = gitPaths(dir, ["ls-files", "-z", "--", "assets"]);
  return [...new Set(tracked)]
    .filter((name) => !changed.has(name))
    .sort()
    .map((name) => ({
      path: name,
      used: html.includes(name),
      slides: slides.filter((slide) => slide.markup.includes(name)).map((slide) => slide.id),
    }));
}

/**
 * Like `stage_file` and `unstage_file` in src-tauri/src/git/files.rs: stages the file `name`
 * around the deck `file`, or takes it out of the index again. An error for the deck itself and
 * for a path that leads out of its folder.
 */
export function stageFile(file: string, name: string, staged: boolean) {
  const dir = path.dirname(file);
  const parts = name.split("/");
  const inside =
    !path.isAbsolute(name) && !/[\\:]/.test(name) && parts.every((part) => part && part !== "." && part !== "..");
  if (!inside || name === path.basename(file)) throw new Error(`${name} is not in this deck's folder`);
  const args = staged ? ["add", "-A"] : ["reset", "-q"];
  execFileSync("git", ["--literal-pathspecs", ...args, "--", name], { cwd: dir, stdio: "ignore" });
}

/** What `git <args>` prints in `dir`, trimmed; null when it fails. */
function gitLine(dir: string, args: string[]): string | null {
  try {
    return execFileSync("git", args, { cwd: dir, stdio: ["ignore", "pipe", "ignore"] })
      .toString("utf8")
      .trim();
  } catch {
    return null;
  }
}

/** `git <args>` in `dir`, which changes the repository; an error with what git said when it fails. */
function gitWrite(dir: string, args: string[]) {
  try {
    execFileSync("git", args, { cwd: dir, stdio: ["ignore", "pipe", "pipe"] });
  } catch (error) {
    const said = String((error as { stderr?: Buffer }).stderr ?? "").trim();
    throw new Error(said || "git failed");
  }
}

/** Like `current_branch` in src-tauri/src/git/process.rs: null while a commit is checked out instead. */
const currentBranch = (dir: string) => gitLine(dir, ["symbolic-ref", "--short", "-q", "HEAD"]) || null;

const hasBranch = (dir: string, name: string) =>
  name !== "" && gitLine(dir, ["show-ref", "--verify", "--quiet", `refs/heads/${name}`]) !== null;

/** Like `branches` in src-tauri/src/git/branches.rs: the local branches around the deck `file`. */
export function branches(file: string) {
  const dir = path.dirname(file);
  const current = currentBranch(dir);
  const listed = gitLine(dir, ["for-each-ref", "--format=%(refname)", "refs/heads/"]) ?? "";
  const names = listed
    .split("\n")
    .filter((name) => name.startsWith("refs/heads/"))
    .map((name) => name.slice("refs/heads/".length));
  if (current && !names.includes(current)) names.push(current);
  return names.sort().map((name) => ({ name, current: name === current }));
}

/** Like `create_branch` in src-tauri/src/git/branches.rs: a new branch where the repository is, checked out. */
export function createBranch(file: string, typed: string) {
  const dir = path.dirname(file);
  const name = typed.trim();
  if (gitLine(dir, ["check-ref-format", "--branch", name]) !== name) {
    throw new Error("That is not a name a branch can have.");
  }
  if (hasBranch(dir, name) || currentBranch(dir) === name) throw new Error(`A branch named ${name} already exists.`);
  gitWrite(dir, ["switch", "-q", "-c", name]);
}

/** Like `switch_branch` in src-tauri/src/git/branches.rs: goes to a local branch that has the deck. */
export function switchBranch(file: string, name: string) {
  const dir = path.dirname(file);
  if (!hasBranch(dir, name)) throw new Error(`There is no branch named ${name}.`);
  const has = (rev: string) => gitLine(dir, ["cat-file", "-e", `${rev}:./${path.basename(file)}`]) !== null;
  if (has("HEAD") && !has(`refs/heads/${name}`)) throw new Error(`The branch ${name} does not have this deck.`);
  gitWrite(dir, ["switch", "-q", "--no-guess", name]);
}

/** A name of `%D` with full ref names, as `parse_refs` in src-tauri/src/git/log.rs reads it; null for one left out. */
function graphRef(entry: string) {
  if (entry === "HEAD") return { kind: "head", name: "HEAD" };
  const kinds = [
    ["HEAD -> refs/heads/", "head"],
    ["tag: refs/tags/", "tag"],
    ["refs/heads/", "branch"],
    ["refs/remotes/", "remote"],
  ] as const;
  const found = kinds.find(([prefix]) => entry.startsWith(prefix));
  if (!found || (found[1] === "remote" && entry.endsWith("/HEAD"))) return null;
  return { kind: found[1], name: entry.slice(found[0].length) };
}

const REF_ORDER = ["head", "branch", "remote", "tag"];

/** Like `history` in src-tauri/src/git/log.rs: the newest commits of the repository around the deck `file`. */
export function commitHistory(file: string, limit = 300) {
  const dir = path.dirname(file);
  const head = gitLine(dir, ["rev-parse", "--verify", "--quiet", "HEAD"]) || null;
  const most = Math.max(1, limit);
  const format = ["%H", "%h", "%P", "%an", "%at", "%D", "%s"].join("%x1f");
  const args = ["log", "--date-order", "--decorate=full", "--decorate-refs-exclude=refs/stash", "-z"];
  args.push(`--max-count=${most + 1}`, `--format=${format}`, "--branches", "--tags", "--remotes");
  if (head) args.push("HEAD");
  const commits = gitPaths(dir, [...args, "--"]).map((record) => {
    const [hash = "", shortHash = "", parents = "", author = "", date = "", refs = "", ...subject] =
      record.split("\x1f");
    return {
      hash,
      shortHash,
      parents: parents.split(" ").filter(Boolean),
      author,
      date: Number(date) || 0,
      subject: subject.join("\x1f"),
      refs: refs
        .split(", ")
        .map(graphRef)
        .filter((ref) => ref !== null)
        .sort((a, b) => REF_ORDER.indexOf(a.kind) - REF_ORDER.indexOf(b.kind)),
      head: hash === head,
    };
  });
  return {
    commits: commits.slice(0, most),
    uncommitted: gitPaths(dir, ["status", "--porcelain", "-z"]).length > 0,
    hasMore: commits.length > most,
  };
}

/** Roughly src-tauri/src/git.rs: the slides by id, the removed ones after the slide they followed. */
function deckChanges(file: string) {
  const committed = atHead(file)?.toString("utf8");
  const dir = path.dirname(file);
  const branch = currentBranch(dir);
  const unknown = {
    branch,
    detached: branch === null && gitLine(dir, ["rev-parse", "--verify", "--quiet", "HEAD"]) !== null,
    commit: null,
    stylesChanged: false,
    oldSize: null,
    stylesStaged: false,
    stagedFiles: 0,
    stagedElsewhere: 0,
    hasUnstaged: true,
  };
  const now = slidesOf(fs.readFileSync(file, "utf8"));
  const row = (status: string, id: string | null, oldId: string | null) => ({
    key: id ?? `removed:${oldId}`,
    status,
    id,
    oldId,
    details: [],
    moved: false,
    oldNumber: null,
    staged: false,
    moveStaged: false,
  });
  const none = { ...unknown, files: changedFiles(file), attachments: attachments(file) };
  if (committed === undefined) {
    return { ...none, tracking: "notCommitted", slides: now.map((s) => row("added", s.id, null)) };
  }
  const old = slidesOf(committed);
  const rows = now.map((slide) => {
    const before = old.find((s) => s.id === slide.id);
    const status = !before ? "added" : before.markup === slide.markup ? "unchanged" : "modified";
    return row(status, slide.id, before?.id ?? null);
  });
  old.forEach((slide, index) => {
    if (now.some((s) => s.id === slide.id)) return;
    const after = rows.findIndex((r) => r.id === old[index - 1]?.id);
    rows.splice(after + 1, 0, row("removed", null, slide.id));
  });
  const subject = execFileSync("git", ["log", "-1", "--format=%h%x00%s"], { cwd: path.dirname(file) });
  const [hash, title] = subject.toString("utf8").trim().split("\0");
  return { ...none, tracking: "committed", commit: { hash, subject: title }, slides: rows };
}

const hash = (text: string) => createHash("sha1").update(text).digest("hex").slice(0, 12);

/** A workspace-relative path inside the library; null for anything outside it. */
function inLibrary(rel: string): string | null {
  const file = path.resolve(library, rel);
  return file === library || file.startsWith(library + path.sep) ? file : null;
}

/** How much of a file its preview shows, as in src-tauri/src/workspace.rs. */
const PREVIEW_BYTES = 1024 * 1024;

/** Like `read_text` in src-tauri/src/workspace.rs, for UTF-8: the text of `file`; null when it is no file. */
export function fileText(file: string, limit = PREVIEW_BYTES) {
  if (!fs.existsSync(file) || !fs.statSync(file).isFile()) return null;
  const all = fs.readFileSync(file);
  const start = all.subarray(0, limit);
  return {
    text: start.includes(0) ? null : new TextDecoder().decode(start),
    size: all.length,
    truncated: all.length > limit,
  };
}

type Kind = "directory" | "deck" | "slideshow" | "webpage" | "file";

// Approximates src-tauri/src/workspace.rs `classify`.
function kindOf(file: string): Kind {
  if (fs.statSync(file).isDirectory()) return "directory";
  if (!/\.html?$/i.test(file)) return "file";
  const html = fs.readFileSync(file, "utf8");
  if (/slopslide:runtime-|<meta\s+name=["']slopslide-|<main\b[^>]*\bclass=["'][^"']*\bdeck\b/i.test(html))
    return "deck";
  if (/class="reveal"|reveal\.js|id="impress"|data-marpit-svg|remark\.create\(/i.test(html)) return "slideshow";
  return "webpage";
}

function listDir(rel: string) {
  const dir = inLibrary(rel);
  if (!dir || !fs.existsSync(dir)) return null;
  return fs
    .readdirSync(dir)
    .filter((name) => !name.startsWith(".") && !name.includes(".tmp-"))
    .map((name) => ({ name, path: rel ? `${rel}/${name}` : name, kind: kindOf(path.join(dir, name)) }))
    .sort((a, b) => Number(a.kind !== "directory") - Number(b.kind !== "directory") || a.name.localeCompare(b.name));
}

// Approximates src-tauri/src/html.rs: good enough for previews of well-formed decks.
export function readDeck(file: string) {
  const html = fs.readFileSync(file, "utf8");
  const slideTags = [...html.matchAll(/<section\b[^>]*\bclass=["']([^"']*\bslide\b[^"']*)["'][^>]*>/gi)];
  const slides = slideTags.map((match, index) => {
    const id = /\bid=["']([^"']+)["']/i.exec(match[0])?.[1] ?? `#${index + 1}`;
    const hidden = /\sdata-hidden\b/i.test(match[0]);
    const locked = /\sdata-locked\b/i.test(match[0]);
    const source = html.slice(match.index, html.indexOf("</section>", match.index));
    const moved = /<[^>]*\sdata-(moved|added)\b/i.test(source);
    // The class of a slide pasted with another deck's styles, which names their block in <head>.
    const pasted = match[1]!.split(/\s+/).find((name) => /^pasted-[0-9a-f]{6}$/.test(name)) ?? null;
    return { id, hash: hash(source), hidden, locked, moved, pasted };
  });
  const sections = [...html.matchAll(/<div\b[^>]*\bclass=["'][^"']*\bdeck-section\b[^"']*["'][^>]*>/gi)].map(
    (match, index) => ({
      index,
      title: /\bdata-title=["']([^"']*)["']/i.exec(match[0])?.[1] ?? "",
      before: slideTags.filter((slide) => slide.index < match.index).length,
    }),
  );
  const title = /<title>([^<]*)<\/title>/i.exec(html)?.[1] ?? path.basename(file, path.extname(file));
  return { id: file, title, path: file, slides, sections, shellHash: hash(html) };
}

export function browserPreview(): Plugin {
  return {
    name: "slopslide-browser-preview",
    apply: "serve",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const url = new URL(req.url ?? "/", "http://x");
        const json = (body: unknown) => {
          if (body === null) res.statusCode = 404;
          res.setHeader("content-type", "application/json");
          return res.end(JSON.stringify(body));
        };
        const rel = url.searchParams.get("path") ?? "";
        if (url.pathname === "/__api/library") return json(library);
        if (url.pathname === "/__api/dir") return json(listDir(rel));
        if (url.pathname === "/__api/open") {
          const file = inLibrary(rel);
          return json(file && fs.existsSync(file) ? { path: rel, absolute: file, kind: kindOf(file) } : null);
        }
        if (url.pathname === "/__api/file-text") {
          const file = inLibrary(rel);
          return json(file && fileText(file));
        }
        if (url.pathname === "/__api/deck") {
          const file = url.searchParams.get("id") ?? "";
          return json(file.startsWith(library + path.sep) && fs.existsSync(file) ? readDeck(file) : null);
        }
        if (url.pathname === "/__api/changes") {
          const file = url.searchParams.get("id") ?? "";
          return json(file.startsWith(library + path.sep) && fs.existsSync(file) ? deckChanges(file) : null);
        }
        // Staging one file around a deck, or unstaging it; discarding stays with the app.
        if (url.pathname === "/__api/stage-file") {
          const file = url.searchParams.get("id") ?? "";
          if (!file.startsWith(library + path.sep) || !fs.existsSync(file)) return json(null);
          try {
            stageFile(file, rel, url.searchParams.get("staged") === "true");
            return json(true);
          } catch {
            return json(null);
          }
        }
        // Branches really are made and switched in the library's repository; git's refusal is the answer.
        if (["/__api/branches", "/__api/create-branch", "/__api/switch-branch"].includes(url.pathname)) {
          const file = url.searchParams.get("id") ?? "";
          if (!file.startsWith(library + path.sep) || !fs.existsSync(file)) return json(null);
          const name = url.searchParams.get("name") ?? "";
          try {
            if (url.pathname === "/__api/branches") return json(branches(file));
            if (url.pathname === "/__api/create-branch") createBranch(file, name);
            else switchBranch(file, name);
            return json(true);
          } catch (error) {
            res.statusCode = 400;
            return json({ error: (error as Error).message });
          }
        }
        if (url.pathname === "/__api/history") {
          const file = url.searchParams.get("id") ?? "";
          const limit = Number(url.searchParams.get("limit")) || undefined;
          return json(file.startsWith(library + path.sep) && fs.existsSync(file) ? commitHistory(file, limit) : null);
        }
        if (url.pathname === "/__api/templates") return json(listTemplates());
        if (!url.pathname.startsWith("/__deck/")) return next();
        const template = /^\/__deck\/\.template\/([^/]+)\/deck\.html$/.exec(url.pathname);
        if (template) {
          const html = templateHtml(decodeURIComponent(template[1]!));
          if (html === null) {
            res.statusCode = 404;
            return res.end();
          }
          res.setHeader("content-type", "text/html; charset=utf-8");
          return res.end(pageFor(html, url.searchParams));
        }
        // The app's own scripts, which the pages load by tag (see `scriptTags`).
        if (url.pathname.startsWith(`/__deck/${APP_PREFIX}/`)) {
          const script = stageScriptAt(url.pathname);
          if (script === null) {
            res.statusCode = 404;
            return res.end();
          }
          res.setHeader("content-type", "text/javascript; charset=utf-8");
          res.setHeader("cache-control", "public, max-age=31536000, immutable");
          return res.end(script);
        }
        // Files as of the last commit, like src-tauri/src/protocol.rs: what it does not have
        // comes from the workspace.
        const head = /^\/__deck\/\.head\/(.+)$/.exec(url.pathname);
        if (head) {
          const file = path.resolve("/", decodeURIComponent(head[1]!));
          const committed = file.startsWith(library + path.sep) ? atHead(file) : null;
          if (committed) {
            if (!file.endsWith(".html")) return res.end(committed);
            res.setHeader("content-type", "text/html; charset=utf-8");
            return res.end(pageFor(committed.toString("utf8"), url.searchParams));
          }
          url.pathname = url.pathname.replace("/.head/", "/.file/");
        }
        // Workspace files come by absolute path: `/__deck/.file/<path without its leading />`.
        const served = /^\/__deck\/\.file\/(.+)$/.exec(url.pathname);
        const file = served ? path.resolve("/", decodeURIComponent(served[1]!)) : "";
        if (!file.startsWith(library + path.sep) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
          res.statusCode = 404;
          return res.end();
        }
        if (file.endsWith(".html")) {
          res.setHeader("content-type", "text/html; charset=utf-8");
          return res.end(pageFor(fs.readFileSync(file, "utf8"), url.searchParams));
        }
        // The one image a browser does not tell by its contents.
        if (/\.svg$/i.test(file)) res.setHeader("content-type", "image/svg+xml");
        fs.createReadStream(file).pipe(res);
      });
    },
  };
}
