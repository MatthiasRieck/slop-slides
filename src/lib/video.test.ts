import { beforeEach, describe, expect, it } from "vitest";

import {
  DEFAULT_VIDEO_OPTIONS,
  loadVideoOptions,
  MAX_PAUSE,
  MAX_SECONDS,
  MIN_SECONDS,
  onVideoOptions,
  pauseProblem,
  saveVideoOptions,
  secondsProblem,
  slideFrames,
  VIDEO_QUALITIES,
  VIDEO_RESOLUTIONS,
  type VideoOptions,
  videoPixels,
  videoSizeHint,
} from "./video";

const options = (overrides: Partial<VideoOptions> = {}): VideoOptions => ({ ...DEFAULT_VIDEO_OPTIONS, ...overrides });

beforeEach(() => localStorage.clear());

describe("secondsProblem", () => {
  it("accepts times the backend records", () => {
    expect(secondsProblem("5")).toBeNull();
    expect(secondsProblem("2.5")).toBeNull();
    expect(secondsProblem(String(MIN_SECONDS))).toBeNull();
    expect(secondsProblem(String(MAX_SECONDS))).toBeNull();
  });

  it("explains times it does not", () => {
    expect(secondsProblem("")).toMatch(/Enter/);
    expect(secondsProblem("abc")).toMatch(/Enter/);
    expect(secondsProblem("0.1")).toMatch(/0.5 to 600/);
    expect(secondsProblem("601")).toMatch(/0.5 to 600/);
  });
});

describe("pauseProblem", () => {
  it("accepts pauses the backend takes", () => {
    expect(pauseProblem("0")).toBeNull();
    expect(pauseProblem("0.5")).toBeNull();
    expect(pauseProblem(String(MAX_PAUSE))).toBeNull();
  });

  it("explains pauses it does not", () => {
    expect(pauseProblem("")).toMatch(/Enter/);
    expect(pauseProblem("-1")).toMatch(/0 to 10/);
    expect(pauseProblem("11")).toMatch(/0 to 10/);
  });
});

describe("slideFrames", () => {
  it("shows a slide for the set time, or until its narration and pauses end", () => {
    const o = options({ secondsPerSlide: 5, fps: 30, pauseBefore: 0.5, pauseAfter: 1 });
    expect(slideFrames(o, null)).toBe(150);
    expect(slideFrames(o, 2)).toBe(150);
    expect(slideFrames(o, 10)).toBe(345);
    expect(slideFrames(o, 10.01)).toBe(346);
    // Without narration, its length does not count.
    expect(slideFrames({ ...o, narration: false }, 10)).toBe(150);
  });
});

describe("video options", () => {
  it("defaults to five seconds a slide at 30 fps, with animations and narration", () => {
    expect(loadVideoOptions()).toEqual({
      secondsPerSlide: 5,
      fps: 30,
      animate: true,
      narration: true,
      pauseBefore: 0.5,
      pauseAfter: 1,
      resolution: 0,
      quality: "standard",
    });
  });

  it("remembers the last choice", () => {
    const chosen: VideoOptions = {
      secondsPerSlide: 3,
      fps: 60,
      animate: false,
      narration: false,
      pauseBefore: 0,
      pauseAfter: 2,
      resolution: 1080,
      quality: "high",
    };
    saveVideoOptions(chosen);
    expect(loadVideoOptions()).toEqual(chosen);
  });

  it("takes each size and quality the backend encodes, and the defaults for any other", () => {
    for (const resolution of VIDEO_RESOLUTIONS) {
      for (const quality of VIDEO_QUALITIES) {
        localStorage.setItem("slopslide.video", JSON.stringify({ resolution, quality }));
        expect(loadVideoOptions()).toEqual({ ...DEFAULT_VIDEO_OPTIONS, resolution, quality });
      }
    }
    localStorage.setItem("slopslide.video", JSON.stringify({ resolution: 480, quality: "best" }));
    expect(loadVideoOptions()).toEqual(DEFAULT_VIDEO_OPTIONS);
    localStorage.setItem("slopslide.video", JSON.stringify({ resolution: "1080", quality: 2 }));
    expect(loadVideoOptions()).toEqual(DEFAULT_VIDEO_OPTIONS);
    // The slides' own size, and the encoder as it always was.
    expect(DEFAULT_VIDEO_OPTIONS).toMatchObject({ resolution: 0, quality: "standard" });
  });

  it("fills in what older saved choices lack", () => {
    localStorage.setItem("slopslide.video", JSON.stringify({ secondsPerSlide: 3, fps: 60, animate: false }));
    expect(loadVideoOptions()).toEqual({ ...DEFAULT_VIDEO_OPTIONS, secondsPerSlide: 3, fps: 60, animate: false });
  });

  it("replaces saved values the backend would refuse", () => {
    localStorage.setItem(
      "slopslide.video",
      JSON.stringify({ secondsPerSlide: 0, fps: 29, animate: "yes", narration: 1, pauseBefore: -1, pauseAfter: 99 }),
    );
    expect(loadVideoOptions()).toEqual(DEFAULT_VIDEO_OPTIONS);
    localStorage.setItem("slopslide.video", "not json");
    expect(loadVideoOptions()).toEqual(DEFAULT_VIDEO_OPTIONS);
  });
});

describe("video options, shared", () => {
  beforeEach(() => localStorage.removeItem("slopslide.video"));

  it("are the same object until they change", () => {
    expect(loadVideoOptions()).toBe(loadVideoOptions());
    const before = loadVideoOptions();
    saveVideoOptions({ ...DEFAULT_VIDEO_OPTIONS, secondsPerSlide: 9 });
    expect(loadVideoOptions()).not.toBe(before);
    expect(loadVideoOptions()).toBe(loadVideoOptions());
    expect(loadVideoOptions().secondsPerSlide).toBe(9);
  });

  it("tell whoever listens when they are saved, until it stops listening", () => {
    let told = 0;
    const stop = onVideoOptions(() => told++);
    saveVideoOptions({ ...DEFAULT_VIDEO_OPTIONS, pauseAfter: 2 });
    expect(told).toBe(1);
    stop();
    saveVideoOptions(DEFAULT_VIDEO_OPTIONS);
    expect(told).toBe(1);
  });
});

describe("videoPixels", () => {
  it("is the slides' own size in even pixels, up to 4K, when no height is asked for", () => {
    expect(videoPixels({ width: 1920, height: 1080 }, 0)).toEqual({ width: 1920, height: 1080 });
    expect(videoPixels({ width: 1080, height: 1350 }, 0)).toEqual({ width: 1080, height: 1350 });
    expect(videoPixels({ width: 1281, height: 721 }, 0)).toEqual({ width: 1282, height: 722 });
    expect(videoPixels({ width: 7680, height: 4320 }, 0)).toEqual({ width: 3840, height: 2160 });
    expect(videoPixels({ width: 1080, height: 5000 }, 0)).toEqual({ width: 466, height: 2160 });
    expect(videoPixels({ width: 0, height: 0 }, 0)).toEqual({ width: 2, height: 2 });
  });

  it("is as high as asked for, the width following the slides' shape", () => {
    expect(videoPixels({ width: 1920, height: 1080 }, 720)).toEqual({ width: 1280, height: 720 });
    expect(videoPixels({ width: 1920, height: 1080 }, 2160)).toEqual({ width: 3840, height: 2160 });
    expect(videoPixels({ width: 1440, height: 1080 }, 1440)).toEqual({ width: 1920, height: 1440 });
    expect(videoPixels({ width: 1080, height: 1920 }, 1080)).toEqual({ width: 608, height: 1080 });
  });

  it("promises a video's size in detail only on macOS, which draws each frame at that size", () => {
    expect(videoSizeHint(true)).toBe("The video's height; its width follows the slides' shape. Never larger than 4K.");
    expect(videoSizeHint(false)).toMatch(
      /^The video's height; .* Never larger than 4K\. A video larger .* is scaled up/,
    );
    expect(videoSizeHint(false)).toMatch(/may not show more detail/);
  });

  it("stays within 4K however wide the slides are", () => {
    expect(videoPixels({ width: 4000, height: 1000 }, 2160)).toEqual({ width: 3840, height: 960 });
  });
});
