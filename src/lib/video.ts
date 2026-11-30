import type { Pixels } from "./slideSize";
import { loadText, saveJson } from "./storage";

/** How a video export is made (src-tauri/src/video.rs reads the same fields). */
export interface VideoOptions {
  /** How long each slide is shown, in seconds; with narration, at least. */
  secondsPerSlide: number;
  /** Frames per second, one of FRAME_RATES. */
  fps: number;
  /** Play entrance animations, slide fades and morphs; otherwise each slide is a still. */
  animate: boolean;
  /** Say each slide's narration over it, the slide staying until it ends. */
  narration: boolean;
  /** Silence before and after a slide's narration, in seconds. */
  pauseBefore: number;
  pauseAfter: number;
  /** The video's height in pixels, one of VIDEO_RESOLUTIONS; 0 is the slides' own size (up to 4K). */
  resolution: VideoResolution;
  /** How much the encoder spends on the picture: a smaller, quicker file or a sharper one. */
  quality: VideoQuality;
}

/** The frame rates the backend encodes. */
export const FRAME_RATES = [24, 30, 60] as const;
/** The heights a video can be made at, in pixels; 0 is the slides' own size, up to 4K. */
export const VIDEO_RESOLUTIONS = [0, 720, 1080, 1440, 2160] as const;
export type VideoResolution = (typeof VIDEO_RESOLUTIONS)[number];
/** How good the encoded picture is, from the smallest file to the sharpest. */
export const VIDEO_QUALITIES = ["draft", "standard", "high"] as const;
export type VideoQuality = (typeof VIDEO_QUALITIES)[number];
/** The largest a video is made: 4K. */
const MAX_VIDEO: Pixels = { width: 3840, height: 2160 };

/**
 * What the dialog says of a video's resolution. The macOS app draws each frame at the video's
 * size; on Windows and Linux a frame is taken from a window no larger than the screen and scaled
 * to size, so a video larger than that has more pixels and need not show more detail.
 */
export function videoSizeHint(mac: boolean): string {
  const size = "The video's height; its width follows the slides' shape. Never larger than 4K.";
  return mac
    ? size
    : `${size} A video larger than the slides are shown on this screen is scaled up, so it may not show more detail.`;
}

/**
 * How large the video of slides with the canvas `canvas` is at `resolution` (see
 * `video_size` in src-tauri/src/video/mod.rs): as high as the resolution says, or as the slides
 * are; the width following, within 4K, both in even pixels.
 */
export function videoPixels(canvas: Pixels, resolution: VideoResolution): Pixels {
  const width = Math.max(1, canvas.width);
  const height = Math.max(1, canvas.height);
  const wanted = resolution === 0 ? 1 : resolution / height;
  const scale = Math.min(wanted, MAX_VIDEO.width / width, MAX_VIDEO.height / height);
  const even = (side: number) => Math.max(2, Math.round((side * scale) / 2) * 2);
  return { width: even(width), height: even(height) };
}

/** The shortest and longest time a slide may be shown, in seconds, as the backend allows. */
export const MIN_SECONDS = 0.5;
export const MAX_SECONDS = 600;
/** The longest pause around a slide's narration, in seconds, as the backend allows. */
export const MAX_PAUSE = 10;

export const DEFAULT_VIDEO_OPTIONS: VideoOptions = {
  secondsPerSlide: 5,
  fps: 30,
  animate: true,
  narration: true,
  pauseBefore: 0.5,
  pauseAfter: 1,
  resolution: 0,
  quality: "standard",
};

const STORAGE_KEY = "slopslide.video";

/** What is wrong with showing each slide for `seconds`, or null when nothing is. */
export function secondsProblem(seconds: string): string | null {
  const value = Number(seconds);
  if (seconds.trim() === "" || !Number.isFinite(value)) return "Enter how many seconds each slide is shown.";
  if (value < MIN_SECONDS || value > MAX_SECONDS)
    return `Show each slide for ${MIN_SECONDS} to ${MAX_SECONDS} seconds.`;
  return null;
}

/** What is wrong with a pause of `seconds` around narration, or null when nothing is. */
export function pauseProblem(seconds: string): string | null {
  const value = Number(seconds);
  if (seconds.trim() === "" || !Number.isFinite(value)) return "Enter the pauses around narration in seconds.";
  if (value < 0 || value > MAX_PAUSE) return `Pause 0 to ${MAX_PAUSE} seconds around narration.`;
  return null;
}

/**
 * How many frames a slide is shown for, as the backend counts them: the set time, or longer to
 * fit its narration (`narration` seconds, null without) and the pauses around it.
 */
export function slideFrames(options: VideoOptions, narration: number | null): number {
  const least = Math.max(1, Math.round(options.secondsPerSlide * options.fps));
  if (!options.narration || narration === null) return least;
  return Math.max(least, Math.ceil((options.pauseBefore + narration + options.pauseAfter) * options.fps));
}

/** What is stored, and the options read from it: the same options for as long as what is stored stays. */
let read: { raw: string | null; options: VideoOptions } | null = null;
const listeners = new Set<() => void>();

/**
 * The options last set, or the defaults. Besides a video export, the timeline under the slide and
 * the show's Play lay the deck out with the times in them (how long a slide without narration
 * shows, and the pauses around narration), whatever `narration` says. The same object comes back
 * until they change.
 */
export function loadVideoOptions(): VideoOptions {
  const raw = loadText(STORAGE_KEY);
  if (!read || read.raw !== raw) read = { raw, options: parseVideoOptions(raw) };
  return read.options;
}

function parseVideoOptions(raw: string | null): VideoOptions {
  if (raw === null) return DEFAULT_VIDEO_OPTIONS;
  try {
    return readVideoOptions(JSON.parse(raw));
  } catch {
    return DEFAULT_VIDEO_OPTIONS;
  }
}

/** Calls `listener` whenever the options are saved; gives back how to stop. */
export function onVideoOptions(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Saved options, each one that is missing or out of range replaced by its default. */
function readVideoOptions(stored: unknown): VideoOptions {
  const saved = stored as Partial<VideoOptions> | null;
  if (!saved || typeof saved !== "object") return DEFAULT_VIDEO_OPTIONS;
  const seconds = Number(saved.secondsPerSlide);
  const pause = (value: unknown, fallback: number) => {
    const n = Number(value);
    return value !== undefined && Number.isFinite(n) && n >= 0 && n <= MAX_PAUSE ? n : fallback;
  };
  return {
    secondsPerSlide:
      Number.isFinite(seconds) && seconds >= MIN_SECONDS && seconds <= MAX_SECONDS
        ? seconds
        : DEFAULT_VIDEO_OPTIONS.secondsPerSlide,
    fps: FRAME_RATES.includes(saved.fps as (typeof FRAME_RATES)[number])
      ? (saved.fps as number)
      : DEFAULT_VIDEO_OPTIONS.fps,
    animate: typeof saved.animate === "boolean" ? saved.animate : DEFAULT_VIDEO_OPTIONS.animate,
    narration: typeof saved.narration === "boolean" ? saved.narration : DEFAULT_VIDEO_OPTIONS.narration,
    pauseBefore: pause(saved.pauseBefore, DEFAULT_VIDEO_OPTIONS.pauseBefore),
    pauseAfter: pause(saved.pauseAfter, DEFAULT_VIDEO_OPTIONS.pauseAfter),
    resolution: VIDEO_RESOLUTIONS.includes(saved.resolution as VideoResolution)
      ? (saved.resolution as VideoResolution)
      : DEFAULT_VIDEO_OPTIONS.resolution,
    quality: VIDEO_QUALITIES.includes(saved.quality as VideoQuality)
      ? (saved.quality as VideoQuality)
      : DEFAULT_VIDEO_OPTIONS.quality,
  };
}

/** Remembers `options`, and tells whoever lays the deck out with them (see `onVideoOptions`). */
export function saveVideoOptions(options: VideoOptions) {
  saveJson(STORAGE_KEY, options);
  for (const listener of listeners) listener();
}
