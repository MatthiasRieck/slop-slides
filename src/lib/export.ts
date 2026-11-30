// What an export is made of, apart from the backend that writes it and the dialog that asks: the
// formats, which slides go in, the options remembered between exports, and how far a running
// export has got and how long it still takes. All of it pure: the time is passed in.
import type {
  ExportProgress,
  ExportSlide,
  HtmlExportOptions,
  ImageExportOptions,
  ImageFormat,
  PptxContent,
  PptxExportOptions,
  Slide,
} from "./api";
import { MAX_PX, type Pixels } from "./slideSize";
import { loadJson, saveJson } from "./storage";
import { basename, plural } from "./utils";
import type { VideoOptions } from "./video";

/** The formats the deck is exported as, in the order they are offered. */
export const EXPORT_KINDS = ["html", "pdf", "pptx", "images", "video"] as const;
export type ExportKind = (typeof EXPORT_KINDS)[number];
const isExportKind = (value: unknown): value is ExportKind => EXPORT_KINDS.includes(value as ExportKind);

/** The backend's event that says how far the running export has got; its payload is an `ExportProgress`. */
export const EXPORT_PROGRESS = "export-progress";
/** The backend's error for an export the user cancelled. */
export const EXPORT_CANCELLED = "the export was cancelled";

/** What there is to know about a format: its name, where it is saved, and what a failure says first. */
export interface ExportFile {
  /** Its name among the formats: "PDF". */
  label: string;
  /** The title of the dialog that asks where to save. */
  title: string;
  /** The saved file's extension and the save dialog's name for it; null for images, which go into a folder the user picks. */
  extension: string | null;
  filter: string | null;
  /** What a failure to save says first: "Could not save the PDF: ". */
  failure: string;
}

export const EXPORT_FILES: Record<ExportKind, ExportFile> = {
  html: {
    label: "HTML file",
    title: "Export presentation",
    extension: "html",
    filter: "HTML presentation",
    failure: "Could not save the HTML file: ",
  },
  pdf: {
    label: "PDF",
    title: "Export as PDF",
    extension: "pdf",
    filter: "PDF document",
    failure: "Could not save the PDF: ",
  },
  pptx: {
    label: "PowerPoint",
    title: "Export as PowerPoint",
    extension: "pptx",
    filter: "PowerPoint presentation",
    failure: "Could not save the PowerPoint file: ",
  },
  images: {
    label: "Images",
    title: "Choose where to save the slide images",
    extension: null,
    filter: null,
    failure: "Could not save the slide images: ",
  },
  video: {
    label: "Video",
    title: "Export as video",
    extension: "mp4",
    filter: "MP4 video",
    failure: "Could not save the video: ",
  },
};

/** A file name for a deck titled `title` that every OS takes, without its extension. */
export function exportFileName(title: string): string {
  return title.replace(/[\\/:*?"<>|]+/g, "").trim() || "presentation";
}

/**
 * What the save dialog is asked for a deck titled `title` saved as `kind`; null for images, which
 * go into a folder (a folder dialog titled `EXPORT_FILES.images.title` asks for its parent).
 */
export function saveDialogOptions(
  kind: ExportKind,
  title: string,
): { title: string; defaultPath: string; filters: { name: string; extensions: string[] }[] } | null {
  const file = EXPORT_FILES[kind];
  if (file.extension === null || file.filter === null) return null;
  return {
    title: file.title,
    defaultPath: `${exportFileName(title)}.${file.extension}`,
    filters: [{ name: file.filter, extensions: [file.extension] }],
  };
}

/**
 * An export as the dialog asks for it (see `startExport` in ../store/export.ts): the format and
 * how it is made. Neither the deck, nor its slides, nor where it goes are in it: the store takes
 * the open deck and the slides chosen at that moment, and then asks where to save.
 */
export type ExportPlan =
  | { kind: "html"; options: Omit<HtmlExportOptions, "slides"> }
  | { kind: "pdf" }
  | { kind: "pptx"; options: Omit<PptxExportOptions, "slides"> }
  | { kind: "images"; options: Omit<ImageExportOptions, "slides"> }
  | { kind: "video"; options: VideoOptions };

/** What the user is told once an export is saved at `dest`: "Saved Talk.pdf", "Saved 3 slide images in Talk". */
export function savedText(dest: string, images?: number): string {
  if (images === undefined) return `Saved ${basename(dest)}`;
  return `Saved ${images} ${images === 1 ? "slide image" : "slide images"} in ${basename(dest)}`;
}

// Which slides
//
// One choice of slides for every format, made in the export dialog and held by the store while
// the dialog is open (`exportChosen`). Slides are told apart by where they are and what is in
// them, not by their ids alone: a deck may have slides without an id, or several with the same.

/** What of a slide the choice goes by. */
export type ChoosableSlide = Pick<Slide, "id" | "hash" | "hidden">;

/**
 * The slides chosen for an export: each as the deck had it when it was chosen (see `ExportSlide`),
 * or null while nothing was chosen by hand, which is every slide that is not hidden. Read it with
 * `chosenIndexes`, which finds the slides again in the deck as it is now.
 */
export type SlideSelection = ExportSlide[] | null;

/** An id the backend gave a slide that has none: its number, which another slide has after an edit. */
const isPositional = (id: string) => /^#\d+$/.test(id);

const chosenAt = (slides: readonly ChoosableSlide[], indexes: Iterable<number>): ExportSlide[] =>
  [...new Set(indexes)]
    .sort((a, b) => a - b)
    .flatMap((index) => {
      const slide = slides[index];
      return slide ? [{ id: slide.id, index, hash: slide.hash }] : [];
    });

/**
 * Where in `slides` (from 0, ascending) the slides of `chosen` are. One chosen before the deck
 * changed is found as the backend finds it: in its place with the same content; else by its
 * content (of several alike, the one with its id, or the nearest); else, when its content changed
 * too, by its id, if that is one of the deck file and only one slide has it. One that is gone is
 * left out.
 */
export function chosenIndexes(slides: readonly ChoosableSlide[], chosen: SlideSelection): number[] {
  if (chosen === null) return slides.flatMap((slide, index) => (slide.hidden ? [] : [index]));
  const found = new Set<number>();
  const later: ExportSlide[] = [];
  for (const entry of chosen) {
    if (slides[entry.index]?.hash === entry.hash) found.add(entry.index);
    else later.push(entry);
  }
  for (const entry of later) {
    const alike = slides.flatMap((slide, index) => (slide.hash === entry.hash && !found.has(index) ? [index] : []));
    const named = alike.filter((index) => slides[index]?.id === entry.id);
    const near = (named.length > 0 ? named : alike).sort(
      (a, b) => Math.abs(a - entry.index) - Math.abs(b - entry.index),
    )[0];
    if (near !== undefined) {
      found.add(near);
      continue;
    }
    if (isPositional(entry.id)) continue;
    const same = slides.flatMap((slide, index) => (slide.id === entry.id ? [index] : []));
    if (same.length === 1 && same[0] !== undefined) found.add(same[0]);
  }
  return [...found].sort((a, b) => a - b);
}

/**
 * `chosen` as the deck is now (`slides`): the same slides, each as it is found there, without
 * those that are gone. The store does this whenever the deck changes while the dialog is open.
 */
export function reconcileChosen(slides: readonly ChoosableSlide[], chosen: SlideSelection): SlideSelection {
  return chosen === null ? null : chosenAt(slides, chosenIndexes(slides, chosen));
}

/** The slides of `deck` that `chosen` exports, as the backend takes them: in deck order. */
export function toExportSlides(deck: { slides: readonly ChoosableSlide[] }, chosen: SlideSelection): ExportSlide[] {
  return chosenAt(deck.slides, chosenIndexes(deck.slides, chosen));
}

/** Every slide, hidden ones too. (Every slide that is not hidden is the choice `null`.) */
export function selectAll(slides: readonly ChoosableSlide[]): ExportSlide[] {
  return chosenAt(
    slides,
    slides.map((_, index) => index),
  );
}

/** No slide: what is chosen next starts from nothing. */
export function selectNone(): ExportSlide[] {
  return [];
}

/** The slides at `indexes` (from 0), whatever was chosen before. */
export function selectIndexes(slides: readonly ChoosableSlide[], indexes: Iterable<number>): ExportSlide[] {
  return chosenAt(slides, indexes);
}

/** Only the slide on the stage (`current`, its id); none when there is none. */
export function selectCurrent(slides: readonly ChoosableSlide[], current: string | null): ExportSlide[] {
  const index = slides.findIndex((slide) => slide.id === current);
  return index < 0 ? [] : chosenAt(slides, [index]);
}

/**
 * Only the slides picked in the rail (`ids`, see `railSelection`). Of slides that share an id, the
 * first is the one the id names, as everywhere in the app: as many are chosen as were picked.
 */
export function selectRail(slides: readonly ChoosableSlide[], ids: readonly string[]): ExportSlide[] {
  return chosenAt(
    slides,
    ids.map((id) => slides.findIndex((slide) => slide.id === id)).filter((index) => index >= 0),
  );
}

/** `chosen` with the slide at `index` in it or not (`on`; the other way round when left out). */
export function toggleChosen(
  slides: readonly ChoosableSlide[],
  chosen: SlideSelection,
  index: number,
  on?: boolean,
): ExportSlide[] {
  const indexes = new Set(chosenIndexes(slides, chosen));
  if (on ?? !indexes.has(index)) indexes.add(index);
  else indexes.delete(index);
  return chosenAt(slides, indexes);
}

/**
 * The slide numbers `text` names, as a print dialog reads them: numbers and ranges separated by
 * commas or spaces, "1-3, 5, 8-" ("8-" runs to the last slide, "-3" from the first; "1 2" is the
 * slides 1 and 2, never slide 12). Numbers are the rail's: from 1, counting hidden slides, of a
 * deck with `count` slides. They come back in ascending order, each once; or what is wrong with
 * `text`.
 */
export function parseSlideRange(text: string, count: number): { numbers: number[] } | { problem: string } {
  const parts = text
    // The spaces around a dash belong to its range: "1 - 3". Any others separate numbers.
    .replace(/\s*([-–—])\s*/g, "$1")
    .split(/[,;\s]+/)
    .filter((part) => part !== "");
  if (parts.length === 0) return { problem: "Enter slide numbers or ranges, such as 1-3, 5." };
  const picked = new Set<number>();
  for (const part of parts) {
    const match = /^(\d*)(?:([-–—])(\d*))?$/.exec(part);
    if (!match || (match[1] === "" && !match[3])) {
      return { problem: `“${part}” is not a slide number or a range such as 2-5.` };
    }
    const first = match[1] === "" ? 1 : Number(match[1]);
    const last = match[2] === undefined ? first : !match[3] ? count : Number(match[3]);
    if (first < 1 || last < 1) return { problem: "Slide numbers start at 1." };
    const beyond = match[2] !== undefined && !match[3] ? first : Math.max(first, last);
    if (beyond > count) {
      return { problem: `There is no slide ${beyond}: the deck has ${count} ${count === 1 ? "slide" : "slides"}.` };
    }
    if (first > last) return { problem: `The range ${part} runs backwards; write it as ${last}-${first}.` };
    for (let n = first; n <= last; n++) picked.add(n);
  }
  return { numbers: [...picked].sort((a, b) => a - b) };
}

/** Only the slides `text` numbers (see `parseSlideRange`), hidden ones among them too; or what is wrong with it. */
export function selectRange(
  slides: readonly ChoosableSlide[],
  text: string,
): { chosen: ExportSlide[] } | { problem: string } {
  const range = parseSlideRange(text, slides.length);
  if ("problem" in range) return range;
  return {
    chosen: chosenAt(
      slides,
      range.numbers.map((n) => n - 1),
    ),
  };
}

/** How many of the deck's slides are chosen: "11 of 12 slides". */
export function slidesSummary(slides: readonly ChoosableSlide[], chosen: SlideSelection): string {
  return `${chosenIndexes(slides, chosen).length} of ${plural(slides.length, "slide")}`;
}

/** What a slide is called beside its number: its id in the deck file; null for a slide that has none. */
export function slideName(slide: Pick<Slide, "id">): string | null {
  return isPositional(slide.id) ? null : slide.id;
}

/** What a screen reader says of a slide to choose: "Slide 3: outro, hidden". Whether it is chosen is its state. */
export function chooseLabel(index: number, slide: Pick<Slide, "id" | "hidden">): string {
  const name = slideName(slide);
  return `Slide ${index + 1}${name ? `: ${name}` : ""}${slide.hidden ? ", hidden" : ""}`;
}

/** What the selector says is chosen: "11 of 12 slides", or that none is. */
export function chosenText(slides: readonly ChoosableSlide[], chosen: SlideSelection): string {
  return chosenIndexes(slides, chosen).length === 0 ? "No slides chosen" : slidesSummary(slides, chosen);
}

/** Why nothing can be exported as the slides are chosen; null when something can. */
export function slidesProblem(slides: readonly ChoosableSlide[], chosen: SlideSelection): string | null {
  if (slides.length === 0) return "The deck has no slides to export.";
  if (chosenIndexes(slides, chosen).length > 0) return null;
  return chosen === null
    ? "Every slide is hidden; choose the slides to export."
    : "Choose at least one slide to export.";
}

// The options remembered

/** How large slide images are, as a multiple of the slides' canvas width. */
export const IMAGE_SCALES = [0.5, 1, 2, 3] as const;
export type ImageScale = (typeof IMAGE_SCALES)[number];
export const IMAGE_FORMATS: readonly ImageFormat[] = ["png", "jpeg"];
export const PPTX_CONTENTS: readonly PptxContent[] = ["elements", "pictures"];
/** The range of a JPEG's quality. */
export const MIN_IMAGE_QUALITY = 1;
export const MAX_IMAGE_QUALITY = 100;

/**
 * How large the image of a slide with the canvas `canvas` is at `scale`: as wide as the canvas
 * times the scale, to the whole pixel and no wider than the backend makes one, the height following.
 */
export function imagePixels(canvas: Pixels, scale: number): Pixels {
  const width = Math.min(MAX_PX, Math.max(1, Math.round(canvas.width * scale)));
  return { width, height: Math.max(1, Math.round((width * canvas.height) / Math.max(1, canvas.width))) };
}

/**
 * What larger images are good for, where the app runs (`mac`). Only macOS renders a slide at the
 * size asked for; elsewhere the picture is taken from a window no larger than the screen and
 * scaled to size, so a larger image has more pixels, not more detail.
 */
export function imageSizeHint(mac: boolean): string {
  return mac
    ? "Larger images are rendered in more detail, and stay sharp on dense screens and in print."
    : "Larger images have more pixels, but are scaled up from what the screen can show, so they may not show more detail.";
}

/**
 * What the export dialog remembers between exports: the format used last, and the options of the
 * formats that have some. Which slides are exported is asked every time (see `SlideSelection`).
 * The video's own options are in ./video.ts, which the timeline and the show's Play read too.
 */
export interface ExportOptions {
  kind: ExportKind;
  html: { notes: boolean };
  pptx: { content: PptxContent; notes: boolean };
  images: { format: ImageFormat; quality: number; scale: ImageScale };
}

export const DEFAULT_EXPORT_OPTIONS: ExportOptions = {
  kind: "html",
  html: { notes: true },
  pptx: { content: "elements", notes: true },
  images: { format: "png", quality: 90, scale: 1 },
};

const STORAGE_KEY = "slopslide.export";

/** The options as last saved; each one that is missing or not one of its choices is its default. */
export function loadExportOptions(): ExportOptions {
  return loadJson(STORAGE_KEY, DEFAULT_EXPORT_OPTIONS, readExportOptions);
}

/** Remembers `options`. That they cannot be stored only loses them. */
export function saveExportOptions(options: ExportOptions): void {
  try {
    saveJson(STORAGE_KEY, options);
  } catch {
    // Only the remembered choice is lost.
  }
}

/**
 * Reads what was stored. What an older version kept beside these (whether each format took hidden
 * slides, which the choice of slides now says) is left behind.
 */
function readExportOptions(stored: unknown): ExportOptions {
  const d = DEFAULT_EXPORT_OPTIONS;
  if (!stored || typeof stored !== "object") return d;
  const saved = stored as Record<string, unknown>;
  const part = (key: ExportKind): Record<string, unknown> => {
    const value = saved[key];
    return value && typeof value === "object" ? (value as Record<string, unknown>) : {};
  };
  const flag = (value: unknown, fallback: boolean) => (typeof value === "boolean" ? value : fallback);
  const [html, pptx, images] = [part("html"), part("pptx"), part("images")];
  const quality = Number(images.quality);
  return {
    kind: isExportKind(saved.kind) ? saved.kind : d.kind,
    html: { notes: flag(html.notes, d.html.notes) },
    pptx: {
      content: PPTX_CONTENTS.includes(pptx.content as PptxContent) ? (pptx.content as PptxContent) : d.pptx.content,
      notes: flag(pptx.notes, d.pptx.notes),
    },
    images: {
      format: IMAGE_FORMATS.includes(images.format as ImageFormat) ? (images.format as ImageFormat) : d.images.format,
      quality:
        typeof images.quality === "number" && quality >= MIN_IMAGE_QUALITY && quality <= MAX_IMAGE_QUALITY
          ? Math.round(quality)
          : d.images.quality,
      scale: IMAGE_SCALES.includes(images.scale as ImageScale) ? (images.scale as ImageScale) : d.images.scale,
    },
  };
}

// How far a running export has got

/** The least a step has to have run, and how much of it has to be done, before its end is foretold. */
const ESTIMATE_AFTER_MS = 2000;
const ESTIMATE_AFTER_PART = 0.03;
/** How much of a new estimate replaces the one shown, so that the time left does not jump about. */
const ESTIMATE_BLEND = 0.3;

/**
 * A running export, as its progress events tell it: when it started, the step it is at, and how
 * fast that step goes. `startTracker` makes one, `trackProgress` takes an event, and
 * `exportStatus` reads what to show at any moment. Times are milliseconds, as `Date.now()` gives.
 */
export interface ExportTracker {
  startedAt: number;
  /** The newest event; null until the first one comes. */
  progress: ExportProgress | null;
  /** When the step it is at was first heard of, and how much of it was done by then. */
  phaseStartedAt: number;
  phaseStartDone: number;
  /** When the newest event came. */
  at: number;
  /** How long the step still takes, as estimated at `at`; null while there is too little to go by. */
  remainingMs: number | null;
}

export function startTracker(now: number): ExportTracker {
  return { startedAt: now, progress: null, phaseStartedAt: now, phaseStartDone: 0, at: now, remainingMs: null };
}

/**
 * The tracker after the event `progress` came at `now`. The time a step still takes is the rest
 * of it at the speed seen since it began, known only once it ran for 2 s and 3% of it is done;
 * each new estimate moves the one before only part of the way. A step that goes back begins anew.
 */
export function trackProgress(tracker: ExportTracker, progress: ExportProgress, now: number): ExportTracker {
  const before = tracker.progress;
  if (!before || before.phase !== progress.phase || progress.done < before.done) {
    return { ...tracker, progress, phaseStartedAt: now, phaseStartDone: progress.done, at: now, remainingMs: null };
  }
  const elapsed = now - tracker.phaseStartedAt;
  const advanced = progress.done - tracker.phaseStartDone;
  let remainingMs: number | null = null;
  if (
    progress.total > 0 &&
    elapsed >= ESTIMATE_AFTER_MS &&
    advanced > 0 &&
    advanced / progress.total >= ESTIMATE_AFTER_PART
  ) {
    const fresh = (Math.max(0, progress.total - progress.done) * elapsed) / advanced;
    const shown = tracker.remainingMs === null ? null : Math.max(0, tracker.remainingMs - (now - tracker.at));
    remainingMs = shown === null ? fresh : shown + (fresh - shown) * ESTIMATE_BLEND;
  }
  return { ...tracker, progress, at: now, remainingMs };
}

/** What to show of a running export. */
export interface ExportStatus {
  /** What it is doing, in full: "Generating narration 2 of 4", "Rendering slide 3 of 12", "Recording video". */
  phaseLabel: string;
  /** The same in the room of a button: "Narration 2/4", "Slide 3/12", "45%". */
  shortLabel: string;
  /** How far along its step it is, in whole percent; null when the step's length is not known. */
  percent: number | null;
  /** Since the export started. */
  elapsedMs: number;
  /** How long it still takes; null when that cannot be told (yet). */
  remainingMs: number | null;
  /**
   * What `remainingMs` is the rest of: the whole export, or only the step it is at, when steps
   * of unknown length follow it (see `formatRemaining`).
   */
  remainingOf: "export" | "step";
}

/** The step of each format after which only the writing of the file is left; null when writing is all there is. */
const LAST_STEP: Record<ExportKind, ExportProgress["phase"] | null> = {
  html: null,
  pdf: "slides",
  pptx: "pictures",
  images: "slides",
  video: "video",
};

/** How far along its step `progress` is, in whole percent; null when the step's length is not known. */
export function exportPercent(progress: ExportProgress | null): number | null {
  if (!progress || !(progress.total > 0)) return null;
  return Math.min(100, Math.max(0, Math.floor((progress.done / progress.total) * 100)));
}

/** What the export of `kind` that `tracker` follows has to show at `now`. */
export function exportStatus(tracker: ExportTracker, kind: ExportKind, now: number): ExportStatus {
  const { progress } = tracker;
  const percent = exportPercent(progress);
  const remainingMs = tracker.remainingMs === null ? null : Math.max(0, tracker.remainingMs - (now - tracker.at));
  return {
    ...phaseLabels(progress, percent),
    percent,
    elapsedMs: Math.max(0, now - tracker.startedAt),
    remainingMs,
    remainingOf: progress?.phase === LAST_STEP[kind] ? "export" : "step",
  };
}

function phaseLabels(
  progress: ExportProgress | null,
  percent: number | null,
): { phaseLabel: string; shortLabel: string } {
  if (!progress) return { phaseLabel: "Getting ready", shortLabel: "Exporting…" };
  // The one being worked on: the next after those done.
  const at = Math.min(progress.done + 1, progress.total);
  const counted = progress.total > 0;
  switch (progress.phase) {
    case "narration":
      return counted
        ? {
            phaseLabel: `Generating narration ${at} of ${progress.total}`,
            shortLabel: `Narration ${at}/${progress.total}`,
          }
        : { phaseLabel: "Generating narration", shortLabel: "Narration…" };
    case "slides":
      return counted
        ? { phaseLabel: `Rendering slide ${at} of ${progress.total}`, shortLabel: `Slide ${at}/${progress.total}` }
        : { phaseLabel: "Rendering slides", shortLabel: "Slides…" };
    case "pictures":
      return { phaseLabel: "Capturing pictures", shortLabel: percent === null ? "Pictures…" : `${percent}%` };
    case "video":
      return { phaseLabel: "Recording video", shortLabel: percent === null ? "Recording…" : `${percent}%` };
    case "writing":
      return { phaseLabel: "Writing the file", shortLabel: "Writing…" };
  }
}

/** A time that has passed, as a clock shows it: "0:07", "1:23", "1:02:03". */
export function formatElapsed(ms: number): string {
  const total = Math.max(0, Math.floor((Number.isFinite(ms) ? ms : 0) / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = String(total % 60).padStart(2, "0");
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${seconds}` : `${minutes}:${seconds}`;
}

/**
 * A time still to wait, as roughly as it is known: "a few seconds left", "about 40 seconds left",
 * "about 2 minutes left", "about 1 hour 10 minutes left". When it is the rest of the step only
 * (`of`, see `ExportStatus.remainingOf`), it says so: "about 40 seconds left for this step".
 */
export function formatRemaining(ms: number, of: "export" | "step" = "export"): string {
  const seconds = Math.max(0, ms) / 1000;
  const tail = of === "step" ? " left for this step" : " left";
  if (seconds < 8) return `a few seconds${tail}`;
  // To the nearest ten seconds under a minute, then to the minute.
  if (seconds < 55) return `about ${Math.max(10, Math.round(seconds / 10) * 10)} seconds${tail}`;
  const minutes = Math.max(1, Math.round(seconds / 60));
  if (minutes < 60) return `about ${minutes} ${minutes === 1 ? "minute" : "minutes"}${tail}`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  const hourText = `${hours} ${hours === 1 ? "hour" : "hours"}`;
  return `about ${hourText}${rest > 0 ? ` ${rest} ${rest === 1 ? "minute" : "minutes"}` : ""}${tail}`;
}
