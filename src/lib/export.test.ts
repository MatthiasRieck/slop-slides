import { beforeEach, describe, expect, it } from "vitest";

import type { ExportProgress } from "./api";
import {
  DEFAULT_EXPORT_OPTIONS,
  EXPORT_CANCELLED,
  EXPORT_FILES,
  EXPORT_KINDS,
  EXPORT_PROGRESS,
  type ExportTracker,
  exportFileName,
  exportPercent,
  exportSlides,
  exportStatus,
  formatElapsed,
  formatRemaining,
  imagePixels,
  loadExportOptions,
  parseSlideRange,
  resolveSlides,
  type SlideChoice,
  saveDialogOptions,
  savedText,
  saveExportOptions,
  startTracker,
  trackProgress,
} from "./export";

beforeEach(() => localStorage.clear());

describe("export formats", () => {
  it("are the five the backend writes, each with a name and what a failure says first", () => {
    expect(EXPORT_KINDS).toEqual(["html", "pdf", "pptx", "images", "video"]);
    expect(EXPORT_KINDS.map((kind) => EXPORT_FILES[kind].label)).toEqual([
      "HTML file",
      "PDF",
      "PowerPoint",
      "Images",
      "Video",
    ]);
    for (const kind of EXPORT_KINDS) expect(EXPORT_FILES[kind].failure).toMatch(/^Could not save the .+: $/);
  });

  it("speak to the backend in its words", () => {
    expect(EXPORT_PROGRESS).toBe("export-progress");
    expect(EXPORT_CANCELLED).toBe("the export was cancelled");
  });

  it.each([
    ["html", "Talk.html", "HTML presentation", "Export presentation"],
    ["pdf", "Talk.pdf", "PDF document", "Export as PDF"],
    ["pptx", "Talk.pptx", "PowerPoint presentation", "Export as PowerPoint"],
    ["video", "Talk.mp4", "MP4 video", "Export as video"],
  ] as const)("ask where to save a %s file", (kind, defaultPath, name, title) => {
    expect(saveDialogOptions(kind, "Talk")).toEqual({
      title,
      defaultPath,
      filters: [{ name, extensions: [defaultPath.split(".")[1]] }],
    });
  });

  it("ask for a folder for images, not a file", () => {
    expect(saveDialogOptions("images", "Talk")).toBeNull();
    expect(EXPORT_FILES.images.title).toBe("Choose where to save the slide images");
  });

  it.each([
    [`Q3: "Plan" / <2025>?`, "Q3 Plan  2025"],
    [`a\\b|c*d`, "abcd"],
    [`///`, "presentation"],
    ["  ", "presentation"],
  ])("name the file safely on every OS for %j", (title, expected) => {
    expect(exportFileName(title)).toBe(expected);
  });

  it("say what was saved", () => {
    expect(savedText("/Users/me/Desktop/Talk.pdf")).toBe("Saved Talk.pdf");
    expect(savedText("/Users/me/Desktop/Talk", 3)).toBe("Saved 3 slide images in Talk");
    expect(savedText("/Users/me/Desktop/Talk", 1)).toBe("Saved 1 slide image in Talk");
  });
});

describe("parseSlideRange", () => {
  it.each([
    ["3", [3]],
    ["1-3", [1, 2, 3]],
    ["1-3, 5, 8-", [1, 2, 3, 5, 8, 9, 10]],
    [" 2 - 4 ,7 ", [2, 3, 4, 7]],
    ["-2", [1, 2]],
    ["5,1,3-4,3", [1, 3, 4, 5]],
    ["1–2; 4", [1, 2, 4]],
    ["10-", [10]],
    ["2,,3,", [2, 3]],
  ])("reads %j as a print dialog does", (text, numbers) => {
    expect(parseSlideRange(text, 10)).toEqual({ numbers });
  });

  it.each([
    ["", "Enter slide numbers or ranges, such as 1-3, 5."],
    [" , ", "Enter slide numbers or ranges, such as 1-3, 5."],
    ["two", "“two” is not a slide number or a range such as 2-5."],
    ["1-2-3", "“1-2-3” is not a slide number or a range such as 2-5."],
    ["-", "“-” is not a slide number or a range such as 2-5."],
    ["1.5", "“1.5” is not a slide number or a range such as 2-5."],
    ["0", "Slide numbers start at 1."],
    ["0-3", "Slide numbers start at 1."],
    ["11", "There is no slide 11: the deck has 10 slides."],
    ["8-12", "There is no slide 12: the deck has 10 slides."],
    ["14-", "There is no slide 14: the deck has 10 slides."],
    ["5-2", "The range 5-2 runs backwards; write it as 2-5."],
  ])("says what is wrong with %j", (text, problem) => {
    expect(parseSlideRange(text, 10)).toEqual({ problem });
  });

  it("counts a single slide as one", () => {
    expect(parseSlideRange("2", 1)).toEqual({ problem: "There is no slide 2: the deck has 1 slide." });
  });
});

describe("resolveSlides", () => {
  // The second and the fourth are hidden.
  const slides = ["a", "b", "c", "d", "e"].map((id, i) => ({ id, hidden: i === 1 || i === 3 }));
  const choice = (patch: Partial<SlideChoice> = {}): SlideChoice => ({
    which: "all",
    range: "",
    hidden: false,
    ...patch,
  });

  it("takes every slide that is not hidden, or every slide", () => {
    expect(resolveSlides(slides, choice(), "a", [])).toEqual({ ids: ["a", "c", "e"] });
    expect(resolveSlides(slides, choice({ hidden: true }), "a", [])).toEqual({ ids: ["a", "b", "c", "d", "e"] });
  });

  it("takes the slide shown, hidden or not", () => {
    expect(resolveSlides(slides, choice({ which: "current" }), "c", [])).toEqual({ ids: ["c"] });
    expect(resolveSlides(slides, choice({ which: "current" }), "b", [])).toEqual({ ids: ["b"] });
    expect(resolveSlides(slides, choice({ which: "current" }), null, [])).toEqual({
      problem: "No slide is shown to export.",
    });
    expect(resolveSlides(slides, choice({ which: "current" }), "gone", [])).toEqual({
      problem: "No slide is shown to export.",
    });
  });

  it("takes the slides picked in the rail, in deck order", () => {
    const picked = choice({ which: "selection" });
    expect(resolveSlides(slides, picked, "a", ["e", "b", "a"])).toEqual({ ids: ["a", "e"] });
    expect(resolveSlides(slides, { ...picked, hidden: true }, "a", ["e", "b", "a"])).toEqual({
      ids: ["a", "b", "e"],
    });
    expect(resolveSlides(slides, picked, "a", [])).toEqual({ problem: "No slides are selected in the slide list." });
    expect(resolveSlides(slides, picked, "a", ["gone"])).toEqual({
      problem: "No slides are selected in the slide list.",
    });
  });

  it("takes the numbered slides, counting hidden ones as the rail does", () => {
    const range = (text: string, hidden = false) => choice({ which: "range", range: text, hidden });
    expect(resolveSlides(slides, range("1-3, 5"), null, [])).toEqual({ ids: ["a", "c", "e"] });
    expect(resolveSlides(slides, range("1-3, 5", true), null, [])).toEqual({ ids: ["a", "b", "c", "e"] });
    expect(resolveSlides(slides, range("4-"), null, [])).toEqual({ ids: ["e"] });
    expect(resolveSlides(slides, range("7"), null, [])).toEqual({
      problem: "There is no slide 7: the deck has 5 slides.",
    });
    expect(resolveSlides(slides, range(""), null, [])).toEqual({
      problem: "Enter slide numbers or ranges, such as 1-3, 5.",
    });
  });

  it("exports a hidden slide that was asked for by itself", () => {
    expect(resolveSlides(slides, choice({ which: "selection" }), "a", ["b"])).toEqual({ ids: ["b"] });
    expect(resolveSlides(slides, choice({ which: "range", range: "4" }), null, [])).toEqual({ ids: ["d"] });
  });

  it("says so when only hidden slides are left", () => {
    expect(resolveSlides(slides, choice({ which: "selection" }), "a", ["b", "d"])).toEqual({
      problem: "The chosen slides are all hidden; include hidden slides to export them.",
    });
    const allHidden = slides.map((s) => ({ ...s, hidden: true }));
    expect(resolveSlides(allHidden, choice(), "a", [])).toEqual({
      problem: "Every slide is hidden; include hidden slides, or show one.",
    });
    expect(resolveSlides(allHidden, choice({ hidden: true }), "a", [])).toEqual({
      ids: ["a", "b", "c", "d", "e"],
    });
  });

  it("has nothing to take from an empty deck", () => {
    expect(resolveSlides([], choice(), null, [])).toEqual({ problem: "The deck has no slides to export." });
  });
});

describe("exportSlides", () => {
  const slides = ["a", "b", "c"].map((id, i) => ({ id, hidden: i === 1 }));

  it.each(["pdf", "pptx", "images", "video"] as const)("leaves the usual %s export to the backend", (kind) => {
    expect(exportSlides(kind, slides, ["a", "c"])).toBeNull();
    expect(exportSlides(kind, slides, ["a", "b", "c"])).toEqual(["a", "b", "c"]);
    expect(exportSlides(kind, slides, ["a"])).toEqual(["a"]);
    expect(exportSlides(kind, slides, ["b"])).toEqual(["b"]);
  });

  it("keeps the whole deck in the usual HTML file, hidden slides too", () => {
    expect(exportSlides("html", slides, ["a", "b", "c"])).toBeNull();
    expect(exportSlides("html", slides, ["a", "c"])).toEqual(["a", "c"]);
  });
});

describe("imagePixels", () => {
  it("is the canvas times the scale, in whole pixels", () => {
    expect(imagePixels({ width: 1920, height: 1080 }, 1)).toEqual({ width: 1920, height: 1080 });
    expect(imagePixels({ width: 1920, height: 1080 }, 0.5)).toEqual({ width: 960, height: 540 });
    expect(imagePixels({ width: 1080, height: 1350 }, 3)).toEqual({ width: 3240, height: 4050 });
    expect(imagePixels({ width: 795, height: 1123 }, 0.5)).toEqual({ width: 398, height: 562 });
  });

  it("is no wider than the backend makes an image, the height following", () => {
    expect(imagePixels({ width: 5000, height: 2500 }, 3)).toEqual({ width: 10_000, height: 5000 });
  });
});

describe("remembered export options", () => {
  it("start on the defaults", () => {
    expect(loadExportOptions()).toEqual({
      kind: "html",
      html: { notes: true, hidden: true },
      pdf: { hidden: false },
      pptx: { content: "elements", notes: true, hidden: false },
      images: { format: "png", quality: 90, scale: 1, hidden: false },
      video: { hidden: false },
    });
  });

  it("are what was saved last, under the app's key", () => {
    const chosen = {
      kind: "images" as const,
      html: { notes: false, hidden: false },
      pdf: { hidden: true },
      pptx: { content: "pictures" as const, notes: false, hidden: true },
      images: { format: "jpeg" as const, quality: 75, scale: 2 as const, hidden: true },
      video: { hidden: true },
    };
    saveExportOptions(chosen);
    expect(JSON.parse(localStorage.getItem("slopslide.export")!)).toEqual(chosen);
    expect(loadExportOptions()).toEqual(chosen);
  });

  it("replace each value that is missing or not a choice with its default", () => {
    localStorage.setItem(
      "slopslide.export",
      JSON.stringify({
        kind: "gif",
        html: { notes: "no" },
        pdf: null,
        pptx: { content: "shapes", notes: false },
        images: { format: "webp", quality: 0, scale: 4, hidden: true },
      }),
    );
    expect(loadExportOptions()).toEqual({
      ...DEFAULT_EXPORT_OPTIONS,
      pptx: { content: "elements", notes: false, hidden: false },
      images: { format: "png", quality: 90, scale: 1, hidden: true },
    });
    localStorage.setItem("slopslide.export", JSON.stringify({ images: { quality: 79.6, scale: 0.5 } }));
    expect(loadExportOptions().images).toEqual({ format: "png", quality: 80, scale: 0.5, hidden: false });
    localStorage.setItem("slopslide.export", JSON.stringify({ images: { quality: "80" } }));
    expect(loadExportOptions().images.quality).toBe(90);
  });

  it.each(["not json", "null", "[]", "7"])("are the defaults when %s is stored", (raw) => {
    localStorage.setItem("slopslide.export", raw);
    expect(loadExportOptions()).toEqual(DEFAULT_EXPORT_OPTIONS);
  });
});

describe("export progress", () => {
  /** A tracker started at 0 that took `events`, each `[at, phase, done, total]`. */
  const tracked = (...events: [number, ExportProgress["phase"], number, number][]): ExportTracker =>
    events.reduce(
      (tracker, [at, phase, done, total]) => trackProgress(tracker, { phase, done, total }, at),
      startTracker(0),
    );

  it("gets ready until the first event comes", () => {
    expect(exportStatus(startTracker(1000), "pdf", 4500)).toEqual({
      phaseLabel: "Getting ready",
      shortLabel: "Exporting…",
      percent: null,
      elapsedMs: 3500,
      remainingMs: null,
      remainingOf: "step",
    });
  });

  it.each([
    ["narration", 1, 4, "Generating narration 2 of 4", "Narration 2/4", 25],
    ["narration", 4, 4, "Generating narration 4 of 4", "Narration 4/4", 100],
    ["narration", 0, 0, "Generating narration", "Narration…", null],
    ["slides", 2, 12, "Rendering slide 3 of 12", "Slide 3/12", 16],
    ["slides", 0, 0, "Rendering slides", "Slides…", null],
    ["pictures", 3, 10, "Capturing pictures", "30%", 30],
    ["pictures", 0, 0, "Capturing pictures", "Pictures…", null],
    ["video", 45, 100, "Recording video", "45%", 45],
    ["video", 0, 0, "Recording video", "Recording…", null],
    ["writing", 0, 0, "Writing the file", "Writing…", null],
  ] as const)("says what %s at %i of %i is doing, in full and in short", (phase, done, total, full, short, percent) => {
    const status = exportStatus(tracked([0, phase, done, total]), "video", 0);
    expect(status).toMatchObject({ phaseLabel: full, shortLabel: short, percent });
  });

  it("keeps the percentage whole and within the bar", () => {
    expect(exportPercent(null)).toBeNull();
    expect(exportPercent({ phase: "video", done: 300, total: 100 })).toBe(100);
    expect(exportPercent({ phase: "video", done: 199, total: 200 })).toBe(99);
    expect(exportPercent({ phase: "video", done: -1, total: 200 })).toBe(0);
    expect(exportPercent({ phase: "writing", done: 0, total: 0 })).toBeNull();
  });

  it("counts the time since the export started, through its steps", () => {
    const tracker = tracked([500, "narration", 0, 2], [9000, "video", 0, 100]);
    expect(exportStatus(tracker, "video", 12_000).elapsedMs).toBe(12_000);
  });

  it("does not foretell the end before there is enough to go by", () => {
    // Too soon, though a tenth is done.
    expect(tracked([0, "video", 0, 100], [1900, "video", 10, 100]).remainingMs).toBeNull();
    // Long enough, but too little done.
    expect(tracked([0, "video", 0, 100], [5000, "video", 2, 100]).remainingMs).toBeNull();
    // Nothing done since the step began.
    expect(tracked([0, "video", 20, 100], [5000, "video", 20, 100]).remainingMs).toBeNull();
    // A step of unknown length.
    expect(tracked([0, "writing", 0, 0], [5000, "writing", 0, 0]).remainingMs).toBeNull();
  });

  it("foretells the rest of the step from the speed seen since it began", () => {
    // 10 of 100 in 2 s: the other 90 take 18 s.
    const tracker = tracked([0, "video", 0, 100], [2000, "video", 10, 100]);
    expect(tracker.remainingMs).toBe(18_000);
    // What was done before the step was first heard of is not counted as its speed.
    expect(tracked([0, "video", 50, 100], [2000, "video", 60, 100]).remainingMs).toBe(8000);
  });

  it("counts the time left down between events", () => {
    const tracker = tracked([0, "video", 0, 100], [2000, "video", 10, 100]);
    expect(exportStatus(tracker, "video", 2000).remainingMs).toBe(18_000);
    expect(exportStatus(tracker, "video", 7000).remainingMs).toBe(13_000);
    // It never goes below nothing, however late the next event is.
    expect(exportStatus(tracker, "video", 60_000).remainingMs).toBe(0);
  });

  it("moves only part of the way to a new estimate, so the time left does not jump", () => {
    const steady = tracked([0, "video", 0, 100], [2000, "video", 10, 100]);
    // It slowed down: 12 of 100 after 4 s says 29.3 s are left, where 16 s were shown.
    const slowed = trackProgress(steady, { phase: "video", done: 12, total: 100 }, 4000);
    const fresh = (88 * 4000) / 12;
    expect(slowed.remainingMs).toBeCloseTo(16_000 + (fresh - 16_000) * 0.3, 6);
    expect(slowed.remainingMs!).toBeGreaterThan(16_000);
    expect(slowed.remainingMs!).toBeLessThan(fresh);
    // At an even speed the estimate stays where the countdown is.
    const even = trackProgress(steady, { phase: "video", done: 20, total: 100 }, 4000);
    expect(even.remainingMs).toBeCloseTo(16_000, 6);
  });

  it("starts over with each step, and with a step that starts over", () => {
    const first = tracked([0, "narration", 0, 4], [4000, "narration", 2, 4]);
    expect(first.remainingMs).toBe(4000);
    const next = trackProgress(first, { phase: "video", done: 0, total: 100 }, 8000);
    expect(next).toMatchObject({ phaseStartedAt: 8000, phaseStartDone: 0, remainingMs: null, startedAt: 0 });
    const again = trackProgress(
      trackProgress(next, { phase: "video", done: 50, total: 100 }, 12_000),
      { phase: "video", done: 0, total: 100 },
      13_000,
    );
    expect(again).toMatchObject({ phaseStartedAt: 13_000, phaseStartDone: 0, remainingMs: null });
  });

  it("says whether the time left is the export's or only the step's", () => {
    const at = (phase: ExportProgress["phase"]) => tracked([0, phase, 1, 10]);
    expect(exportStatus(at("narration"), "video", 0).remainingOf).toBe("step");
    expect(exportStatus(at("video"), "video", 0).remainingOf).toBe("export");
    expect(exportStatus(at("slides"), "pdf", 0).remainingOf).toBe("export");
    expect(exportStatus(at("slides"), "images", 0).remainingOf).toBe("export");
    // Pictures may follow the slides of a PowerPoint file.
    expect(exportStatus(at("slides"), "pptx", 0).remainingOf).toBe("step");
    expect(exportStatus(at("pictures"), "pptx", 0).remainingOf).toBe("export");
    expect(exportStatus(at("writing"), "html", 0).remainingOf).toBe("step");
  });
});

describe("formatElapsed", () => {
  it.each([
    [0, "0:00"],
    [7000, "0:07"],
    [7999, "0:07"],
    [83_000, "1:23"],
    [600_000, "10:00"],
    [3_723_000, "1:02:03"],
    [-5, "0:00"],
    [Number.NaN, "0:00"],
  ])("shows %i ms as %s", (ms, text) => {
    expect(formatElapsed(ms)).toBe(text);
  });
});

describe("formatRemaining", () => {
  it.each([
    [0, "a few seconds left"],
    [7900, "a few seconds left"],
    [9000, "about 10 seconds left"],
    [38_000, "about 40 seconds left"],
    [54_000, "about 50 seconds left"],
    [56_000, "about 1 minute left"],
    [89_000, "about 1 minute left"],
    [125_000, "about 2 minutes left"],
    [3_580_000, "about 1 hour left"],
    [4_200_000, "about 1 hour 10 minutes left"],
    [7_260_000, "about 2 hours 1 minute left"],
    [-100, "a few seconds left"],
  ])("rounds %i ms to %s", (ms, text) => {
    expect(formatRemaining(ms)).toBe(text);
  });

  it("says when it is only the step's", () => {
    expect(formatRemaining(38_000, "step")).toBe("about 40 seconds left for this step");
    expect(formatRemaining(1000, "step")).toBe("a few seconds left for this step");
    expect(formatRemaining(125_000, "export")).toBe("about 2 minutes left");
  });
});
