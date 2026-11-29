// What an export is made of, apart from the backend that writes it and the dialog that asks: the
// formats, which slides go in, the options remembered between exports, and how far a running
// export has got and how long it still takes. All of it pure: the time is passed in.
import type {
  ExportProgress,
  ExportSlides,
  HtmlExportOptions,
  ImageExportOptions,
  ImageFormat,
  PdfExportOptions,
  PptxContent,
  PptxExportOptions,
  Slide,
} from "./api";
import { MAX_PX, type Pixels } from "./slideSize";
import { loadJson, saveJson } from "./storage";
import { basename } from "./utils";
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
 * An export to run (see `runExport` in ../store/export.ts): the format, where it goes, and how
 * it is made. `dest` is the file to write; for images, the folder the user picked, in which a new
 * folder named after the deck is made for them.
 */
export type ExportRequest =
  | { kind: "html"; dest: string; options: HtmlExportOptions }
  | { kind: "pdf"; dest: string; options: PdfExportOptions }
  | { kind: "pptx"; dest: string; options: PptxExportOptions }
  | { kind: "images"; dest: string; options: ImageExportOptions }
  | { kind: "video"; dest: string; options: VideoOptions; slides: ExportSlides };

/** What the user is told once an export is saved at `dest`: "Saved Talk.pdf", "Saved 3 slide images in Talk". */
export function savedText(dest: string, images?: number): string {
  if (images === undefined) return `Saved ${basename(dest)}`;
  return `Saved ${images} ${images === 1 ? "slide image" : "slide images"} in ${basename(dest)}`;
}

// Which slides

/** Which slides an export takes: all of them, the one shown, those picked in the rail, or numbered ones. */
export const SLIDE_CHOICES = ["all", "current", "selection", "range"] as const;
export type SlideWhich = (typeof SLIDE_CHOICES)[number];

export interface SlideChoice {
  which: SlideWhich;
  /** The slide numbers of `range`, as typed: "1-3, 5, 8-". */
  range: string;
  /** Hidden slides among the chosen ones are exported too. A single slide chosen by itself always is. */
  hidden: boolean;
}

/** The slides an export takes, by id in deck order; or why it can take none, to show the user. */
export type ResolvedSlides = { ids: string[] } | { problem: string };

/**
 * The slide numbers `text` names, as a print dialog reads them: numbers and ranges separated by
 * commas, "1-3, 5, 8-" ("8-" runs to the last slide, "-3" from the first). Numbers are the
 * rail's: from 1, counting hidden slides, of a deck with `count` slides. They come back in
 * ascending order, each once; or what is wrong with `text`.
 */
export function parseSlideRange(text: string, count: number): { numbers: number[] } | { problem: string } {
  const parts = text
    .split(/[,;]/)
    .map((part) => part.replace(/\s+/g, ""))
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

/**
 * The slides of the deck (`slides`) that `choice` exports. `current` is the slide on the stage
 * and `selection` the slides picked in the rail (see `railSelection`). Hidden slides among the
 * chosen ones are left out unless `choice.hidden`; a slide chosen by itself (the current one, a
 * selection or a range of one) is exported even when it is hidden, as it was asked for by name.
 */
export function resolveSlides(
  slides: Pick<Slide, "id" | "hidden">[],
  choice: SlideChoice,
  current: string | null,
  selection: string[],
): ResolvedSlides {
  if (slides.length === 0) return { problem: "The deck has no slides to export." };
  let chosen: Pick<Slide, "id" | "hidden">[];
  switch (choice.which) {
    case "all":
      chosen = slides;
      break;
    case "current":
      chosen = slides.filter((s) => s.id === current);
      if (chosen.length === 0) return { problem: "No slide is shown to export." };
      return { ids: chosen.map((s) => s.id) };
    case "selection":
      chosen = slides.filter((s) => selection.includes(s.id));
      if (chosen.length === 0) return { problem: "No slides are selected in the slide list." };
      break;
    case "range": {
      const range = parseSlideRange(choice.range, slides.length);
      if ("problem" in range) return range;
      chosen = slides.filter((_, index) => range.numbers.includes(index + 1));
      break;
    }
  }
  const [only] = chosen;
  if (choice.which !== "all" && chosen.length === 1 && only) return { ids: [only.id] };
  const kept = choice.hidden ? chosen : chosen.filter((s) => !s.hidden);
  if (kept.length > 0) return { ids: kept.map((s) => s.id) };
  return {
    problem:
      choice.which === "all"
        ? "Every slide is hidden; include hidden slides, or show one."
        : "The chosen slides are all hidden; include hidden slides to export them.",
  };
}

/**
 * The resolved slides (`ids`) as the backend takes them for `kind`: null when they are what it
 * exports by itself, so that the usual export stays the one it always was. That is every slide
 * that is not hidden; for the HTML file, the whole deck (hidden slides stay in it, and the show
 * skips them).
 */
export function exportSlides(kind: ExportKind, slides: Pick<Slide, "id" | "hidden">[], ids: string[]): ExportSlides {
  const usual = (kind === "html" ? slides : slides.filter((s) => !s.hidden)).map((s) => s.id);
  const same = usual.length === ids.length && usual.every((id) => ids.includes(id));
  return same ? null : ids;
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
 * What the export dialog remembers between exports: the format used last, and each format's
 * options. `hidden` is whether hidden slides are exported (see `SlideChoice.hidden`); which
 * slides are exported is asked every time. The video's own options are in ./video.ts, which the
 * timeline and the show's Play read too.
 */
export interface ExportOptions {
  kind: ExportKind;
  html: { notes: boolean; hidden: boolean };
  pdf: { hidden: boolean };
  pptx: { content: PptxContent; notes: boolean; hidden: boolean };
  images: { format: ImageFormat; quality: number; scale: ImageScale; hidden: boolean };
  video: { hidden: boolean };
}

export const DEFAULT_EXPORT_OPTIONS: ExportOptions = {
  kind: "html",
  // Hidden slides stay in the HTML file, where the show skips them.
  html: { notes: true, hidden: true },
  pdf: { hidden: false },
  pptx: { content: "elements", notes: true, hidden: false },
  images: { format: "png", quality: 90, scale: 1, hidden: false },
  video: { hidden: false },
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

function readExportOptions(stored: unknown): ExportOptions {
  const d = DEFAULT_EXPORT_OPTIONS;
  if (!stored || typeof stored !== "object") return d;
  const saved = stored as Record<string, unknown>;
  const part = (key: ExportKind): Record<string, unknown> => {
    const value = saved[key];
    return value && typeof value === "object" ? (value as Record<string, unknown>) : {};
  };
  const flag = (value: unknown, fallback: boolean) => (typeof value === "boolean" ? value : fallback);
  const [html, pdf, pptx, images, video] = [part("html"), part("pdf"), part("pptx"), part("images"), part("video")];
  const quality = Number(images.quality);
  return {
    kind: isExportKind(saved.kind) ? saved.kind : d.kind,
    html: { notes: flag(html.notes, d.html.notes), hidden: flag(html.hidden, d.html.hidden) },
    pdf: { hidden: flag(pdf.hidden, d.pdf.hidden) },
    pptx: {
      content: PPTX_CONTENTS.includes(pptx.content as PptxContent) ? (pptx.content as PptxContent) : d.pptx.content,
      notes: flag(pptx.notes, d.pptx.notes),
      hidden: flag(pptx.hidden, d.pptx.hidden),
    },
    images: {
      format: IMAGE_FORMATS.includes(images.format as ImageFormat) ? (images.format as ImageFormat) : d.images.format,
      quality:
        typeof images.quality === "number" && quality >= MIN_IMAGE_QUALITY && quality <= MAX_IMAGE_QUALITY
          ? Math.round(quality)
          : d.images.quality,
      scale: IMAGE_SCALES.includes(images.scale as ImageScale) ? (images.scale as ImageScale) : d.images.scale,
      hidden: flag(images.hidden, d.images.hidden),
    },
    video: { hidden: flag(video.hidden, d.video.hidden) },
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
