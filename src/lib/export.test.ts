import { beforeEach, describe, expect, it } from "vitest";

import type { ExportProgress } from "./api";
import {
  chooseLabel,
  chosenIndexes,
  chosenText,
  DEFAULT_EXPORT_OPTIONS,
  EXPORT_CANCELLED,
  EXPORT_FILES,
  EXPORT_KINDS,
  EXPORT_PROGRESS,
  type ExportTracker,
  exportFileName,
  exportPercent,
  exportStatus,
  formatElapsed,
  formatRemaining,
  imagePixels,
  imageSizeHint,
  loadExportOptions,
  parseSlideRange,
  reconcileChosen,
  type SlideSelection,
  saveDialogOptions,
  savedText,
  saveExportOptions,
  selectAll,
  selectCurrent,
  selectIndexes,
  selectNone,
  selectRail,
  selectRange,
  slideName,
  slidesProblem,
  slidesSummary,
  startTracker,
  toExportSlides,
  toggleChosen,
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
    // A space separates numbers as a comma does: never one number of two.
    ["1 2", [1, 2]],
    ["1  2\t3", [1, 2, 3]],
    ["1 0", null],
    ["2 4-6 9", [2, 4, 5, 6, 9]],
    ["1 -3", [1, 2, 3]],
    ["8 -", [8, 9, 10]],
    ["-2", [1, 2]],
    ["5,1,3-4,3", [1, 3, 4, 5]],
    ["1–2; 4", [1, 2, 4]],
    ["10-", [10]],
    ["2,,3,", [2, 3]],
  ])("reads %j as a print dialog does", (text, numbers) => {
    if (numbers === null) expect(parseSlideRange(text, 10)).toEqual({ problem: "Slide numbers start at 1." });
    else expect(parseSlideRange(text, 10)).toEqual({ numbers });
  });

  it("never reads two numbers apart as one", () => {
    // Slide 12 exists: "1 2" is still the slides 1 and 2.
    expect(parseSlideRange("1 2", 12)).toEqual({ numbers: [1, 2] });
    expect(parseSlideRange("1 2", 12)).not.toEqual(parseSlideRange("12", 12));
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

describe("the slides chosen", () => {
  // The second and the fourth are hidden.
  const slides = ["a", "b", "c", "d", "e"].map((id, i) => ({ id, hash: `h-${id}`, hidden: i === 1 || i === 3 }));
  const at = (...indexes: number[]) =>
    indexes.map((index) => ({ id: slides[index]!.id, index, hash: `h-${slides[index]!.id}` }));

  it("are every slide that is not hidden until some are chosen", () => {
    expect(chosenIndexes(slides, null)).toEqual([0, 2, 4]);
    expect(toExportSlides({ slides }, null)).toEqual(at(0, 2, 4));
    expect(slidesSummary(slides, null)).toBe("3 of 5 slides");
    expect(slidesProblem(slides, null)).toBeNull();
  });

  it("are all of them, hidden ones too, or none", () => {
    expect(selectAll(slides)).toEqual(at(0, 1, 2, 3, 4));
    expect(slidesSummary(slides, selectAll(slides))).toBe("5 of 5 slides");
    expect(selectNone()).toEqual([]);
    expect(slidesSummary(slides, selectNone())).toBe("0 of 5 slides");
    expect(slidesSummary(slides.slice(0, 1), null)).toBe("1 of 1 slide");
  });

  it("are the slide shown, hidden or not", () => {
    expect(selectCurrent(slides, "c")).toEqual(at(2));
    expect(selectCurrent(slides, "b")).toEqual(at(1));
    expect(selectCurrent(slides, null)).toEqual([]);
    expect(selectCurrent(slides, "gone")).toEqual([]);
  });

  it("are the slides picked in the rail, in deck order, hidden ones too", () => {
    expect(selectRail(slides, ["e", "b", "a"])).toEqual(at(0, 1, 4));
    expect(selectRail(slides, [])).toEqual([]);
    expect(selectRail(slides, ["gone"])).toEqual([]);
  });

  it("take the first of slides that share an id, which is the one the app means by it", () => {
    // As an outside edit left the deck: the second and the fifth slide are both "b".
    const twins = slides.map((slide, index) => (index === 4 ? { ...slide, id: "b" } : slide));
    expect(selectCurrent(twins, "b").map((s) => s.index)).toEqual([1]);
    expect(selectRail(twins, ["b", "a"]).map((s) => s.index)).toEqual([0, 1]);
    // Each is still chosen by its own place, and exported as itself.
    expect(selectIndexes(twins, [4]).map((s) => [s.id, s.index, s.hash])).toEqual([["b", 4, twins[4]?.hash]]);
  });

  it("are the numbered slides, counting hidden ones as the rail does", () => {
    expect(selectRange(slides, "1-3, 5")).toEqual({ chosen: at(0, 1, 2, 4) });
    expect(selectRange(slides, "4-")).toEqual({ chosen: at(3, 4) });
    expect(selectRange(slides, "1 2")).toEqual({ chosen: at(0, 1) });
    expect(selectRange(slides, "7")).toEqual({ problem: "There is no slide 7: the deck has 5 slides." });
    expect(selectRange(slides, "")).toEqual({ problem: "Enter slide numbers or ranges, such as 1-3, 5." });
  });

  it("are those at the places asked for, each once, in deck order", () => {
    expect(selectIndexes(slides, [4, 0, 4, 9, -1])).toEqual(at(0, 4));
  });

  it("take a slide in or out one at a time, starting from what is chosen", () => {
    // From the default: the hidden slide joins those that show.
    expect(toggleChosen(slides, null, 1)).toEqual(at(0, 1, 2, 4));
    expect(toggleChosen(slides, null, 0)).toEqual(at(2, 4));
    expect(toggleChosen(slides, at(0), 0, true)).toEqual(at(0));
    expect(toggleChosen(slides, at(0), 0, false)).toEqual([]);
    expect(toggleChosen(slides, at(0), 3, true)).toEqual(at(0, 3));
  });

  it("block the export while none is chosen", () => {
    expect(slidesProblem(slides, [])).toBe("Choose at least one slide to export.");
    const allHidden = slides.map((s) => ({ ...s, hidden: true }));
    expect(slidesProblem(allHidden, null)).toBe("Every slide is hidden; choose the slides to export.");
    expect(slidesProblem(allHidden, selectCurrent(allHidden, "a"))).toBeNull();
    expect(slidesProblem([], null)).toBe("The deck has no slides to export.");
    expect(slidesProblem([], [])).toBe("The deck has no slides to export.");
    // Every chosen slide was deleted since.
    expect(slidesProblem(slides.slice(0, 2), at(4))).toBe("Choose at least one slide to export.");
  });

  describe("when the deck changes under them", () => {
    const chosen: SlideSelection = at(1, 2);

    it("drop the slides that were deleted", () => {
      const without = slides.filter((s) => s.id !== "c");
      expect(chosenIndexes(without, chosen)).toEqual([1]);
      expect(reconcileChosen(without, chosen)).toEqual([{ id: "b", index: 1, hash: "h-b" }]);
      expect(reconcileChosen([], chosen)).toEqual([]);
    });

    it("follow slides that moved, by what is in them", () => {
      const moved = [{ id: "new", hash: "h-new", hidden: false }, ...slides];
      expect(chosenIndexes(moved, chosen)).toEqual([2, 3]);
      expect(reconcileChosen(moved, chosen)).toEqual([
        { id: "b", index: 2, hash: "h-b" },
        { id: "c", index: 3, hash: "h-c" },
      ]);
      // The new slide was not chosen, and is not now.
      expect(toExportSlides({ slides: moved }, chosen).map((s) => s.id)).toEqual(["b", "c"]);
    });

    it("keep a slide whose content was edited, by its id", () => {
      const edited = slides.map((s) => (s.id === "c" ? { ...s, hash: "h-c2" } : s));
      expect(reconcileChosen(edited, chosen)).toEqual([
        { id: "b", index: 1, hash: "h-b" },
        { id: "c", index: 2, hash: "h-c2" },
      ]);
    });

    it("do not take another slide for one without an id of its own", () => {
      // "#2" is a place, not a name: after an insert it is another slide's.
      const numbered = [
        { id: "a", hash: "h-a", hidden: false },
        { id: "#2", hash: "h-x", hidden: false },
        { id: "#3", hash: "h-y", hidden: false },
      ];
      const picked = selectIndexes(numbered, [1]);
      expect(picked).toEqual([{ id: "#2", index: 1, hash: "h-x" }]);
      const inserted = [
        { id: "#1", hash: "h-n", hidden: false },
        { id: "a", hash: "h-a", hidden: false },
        { id: "#3", hash: "h-x", hidden: false },
        { id: "#4", hash: "h-y", hidden: false },
      ];
      // Found by its content, in its new place.
      expect(reconcileChosen(inserted, picked)).toEqual([{ id: "#3", index: 2, hash: "h-x" }]);
      // Edited as well, it cannot be told from the slide now numbered 2: it is not chosen.
      const editedToo = inserted.map((s) => (s.hash === "h-x" ? { ...s, hash: "h-x2" } : s));
      expect(reconcileChosen(editedToo, picked)).toEqual([]);
    });

    it("do not guess between slides that share an id", () => {
      const twins = [
        { id: "dup", hash: "h-1", hidden: false },
        { id: "dup", hash: "h-2", hidden: false },
      ];
      // Told apart by place and content while those hold.
      expect(toExportSlides({ slides: twins }, selectIndexes(twins, [1]))).toEqual([
        { id: "dup", index: 1, hash: "h-2" },
      ]);
      const edited = [twins[0]!, { ...twins[1]!, hash: "h-3" }];
      expect(reconcileChosen(edited, selectIndexes(twins, [1]))).toEqual([]);
    });

    it("tell slides with the same content apart by place, then by id, then by the nearest", () => {
      const alike = [
        { id: "x", hash: "same", hidden: false },
        { id: "y", hash: "same", hidden: false },
        { id: "z", hash: "other", hidden: false },
      ];
      const picked = selectIndexes(alike, [1]);
      const moved = [alike[2]!, alike[1]!, alike[0]!];
      expect(reconcileChosen(moved, picked)).toEqual([{ id: "y", index: 1, hash: "same" }]);
      // In its place with its content, a slide is the one chosen, whatever it is called: the
      // export is the same, and the backend reads it so.
      const shifted = [alike[2]!, alike[0]!, alike[1]!];
      expect(reconcileChosen(shifted, picked)).toEqual([{ id: "x", index: 1, hash: "same" }]);
      // Neither in its place nor under its id, the nearest of those alike.
      const renamed = [alike[2]!, alike[2]!, alike[2]!, { ...alike[0]!, id: "p" }, { ...alike[0]!, id: "q" }];
      expect(reconcileChosen(renamed, picked)).toEqual([{ id: "p", index: 3, hash: "same" }]);
    });

    it("stay the default, which follows the deck by itself", () => {
      expect(reconcileChosen(slides.slice(0, 2), null)).toBeNull();
      expect(chosenIndexes(slides.slice(0, 2), null)).toEqual([0]);
    });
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
      html: { notes: true },
      pptx: { content: "elements", notes: true },
      images: { format: "png", quality: 90, scale: 1 },
    });
  });

  it("are what was saved last, under the app's key", () => {
    const chosen = {
      kind: "images" as const,
      html: { notes: false },
      pptx: { content: "pictures" as const, notes: false },
      images: { format: "jpeg" as const, quality: 75, scale: 2 as const },
    };
    saveExportOptions(chosen);
    expect(JSON.parse(localStorage.getItem("slopslide.export")!)).toEqual(chosen);
    expect(loadExportOptions()).toEqual(chosen);
  });

  it("load what an older version stored, without what it kept about hidden slides", () => {
    // Each format once said whether it took hidden slides; the choice of slides says that now.
    localStorage.setItem(
      "slopslide.export",
      JSON.stringify({
        kind: "video",
        html: { notes: false, hidden: false },
        pdf: { hidden: true },
        pptx: { content: "pictures", notes: false, hidden: true },
        images: { format: "jpeg", quality: 75, scale: 2, hidden: true },
        video: { hidden: true },
      }),
    );
    expect(loadExportOptions()).toEqual({
      kind: "video",
      html: { notes: false },
      pptx: { content: "pictures", notes: false },
      images: { format: "jpeg", quality: 75, scale: 2 },
    });
    // Saved again, the old values are gone from the store too.
    saveExportOptions(loadExportOptions());
    expect(localStorage.getItem("slopslide.export")).not.toContain("hidden");
  });

  it("replace each value that is missing or not a choice with its default", () => {
    localStorage.setItem(
      "slopslide.export",
      JSON.stringify({
        kind: "gif",
        html: { notes: "no" },
        pdf: null,
        pptx: { content: "shapes", notes: false },
        images: { format: "webp", quality: 0, scale: 4 },
      }),
    );
    expect(loadExportOptions()).toEqual({
      ...DEFAULT_EXPORT_OPTIONS,
      pptx: { content: "elements", notes: false },
    });
    localStorage.setItem("slopslide.export", JSON.stringify({ images: { quality: 79.6, scale: 0.5 } }));
    expect(loadExportOptions().images).toEqual({ format: "png", quality: 80, scale: 0.5 });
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
      (tracker, [at, phase, done, total]) => trackProgress(tracker, { run: "r1", phase, done, total }, at),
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
    expect(exportPercent({ run: "r1", phase: "video", done: 300, total: 100 })).toBe(100);
    expect(exportPercent({ run: "r1", phase: "video", done: 199, total: 200 })).toBe(99);
    expect(exportPercent({ run: "r1", phase: "video", done: -1, total: 200 })).toBe(0);
    expect(exportPercent({ run: "r1", phase: "writing", done: 0, total: 0 })).toBeNull();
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
    const slowed = trackProgress(steady, { run: "r1", phase: "video", done: 12, total: 100 }, 4000);
    const fresh = (88 * 4000) / 12;
    expect(slowed.remainingMs).toBeCloseTo(16_000 + (fresh - 16_000) * 0.3, 6);
    expect(slowed.remainingMs!).toBeGreaterThan(16_000);
    expect(slowed.remainingMs!).toBeLessThan(fresh);
    // At an even speed the estimate stays where the countdown is.
    const even = trackProgress(steady, { run: "r1", phase: "video", done: 20, total: 100 }, 4000);
    expect(even.remainingMs).toBeCloseTo(16_000, 6);
  });

  it("starts over with each step, and with a step that starts over", () => {
    const first = tracked([0, "narration", 0, 4], [4000, "narration", 2, 4]);
    expect(first.remainingMs).toBe(4000);
    const next = trackProgress(first, { run: "r1", phase: "video", done: 0, total: 100 }, 8000);
    expect(next).toMatchObject({ phaseStartedAt: 8000, phaseStartDone: 0, remainingMs: null, startedAt: 0 });
    const again = trackProgress(
      trackProgress(next, { run: "r1", phase: "video", done: 50, total: 100 }, 12_000),
      { run: "r1", phase: "video", done: 0, total: 100 },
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

describe("what the picker says of a slide", () => {
  it("names a slide by its id in the deck file, and one without an id by its number alone", () => {
    expect(slideName({ id: "intro" })).toBe("intro");
    expect(slideName({ id: "#2" })).toBeNull();
    expect(chooseLabel(0, { id: "intro", hidden: false })).toBe("Slide 1: intro");
    expect(chooseLabel(2, { id: "outro", hidden: true })).toBe("Slide 3: outro, hidden");
    expect(chooseLabel(1, { id: "#2", hidden: true })).toBe("Slide 2, hidden");
  });

  it("says how many are chosen, or that none is", () => {
    const slides = [
      { id: "a", hash: "1", hidden: false },
      { id: "b", hash: "2", hidden: true },
    ];
    expect(chosenText(slides, null)).toBe("1 of 2 slides");
    expect(chosenText(slides, selectAll(slides))).toBe("2 of 2 slides");
    expect(chosenText(slides, selectNone())).toBe("No slides chosen");
    // Every slide hidden: none is chosen until some are picked.
    expect(chosenText(slides.slice(1), null)).toBe("No slides chosen");
  });
});

describe("imageSizeHint", () => {
  it("promises more detail in larger images only on macOS, which renders them at their size", () => {
    expect(imageSizeHint(true)).toMatch(/rendered in more detail/);
    expect(imageSizeHint(false)).not.toMatch(/sharp|rendered in more detail/);
    expect(imageSizeHint(false)).toMatch(/scaled up/);
  });
});
