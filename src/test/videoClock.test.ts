// @vitest-environment node
/**
 * The clock a deck's own scripts run on while it is recorded (src-tauri/assets/video-clock.js),
 * and the video helper (video.js) driving it: a hidden window paints no frames, so the video
 * gives `requestAnimationFrame` its frames and the clocks their time.
 */
import { describe, expect, it, vi } from "vitest";
import VIDEO_JS from "../../src-tauri/assets/video.js?raw";
import VIDEO_CLOCK_JS from "../../src-tauri/assets/video-clock.js?raw";
import { openHelper } from "./deckDom";

const DECK = `<!DOCTYPE html><html><head></head><body>
<main class="deck">
  <section class="slide active" id="intro"><canvas id="scene"></canvas></section>
  <section class="slide" id="end"><p id="body">End</p></section>
</main></body></html>`;

interface Helper {
  next: (at: number) => void;
  frame: (at: number) => void;
}

interface Clock {
  start: () => void;
  set: (at: number) => void;
  run: (at: number) => boolean;
}

/** A stand-in for a Web Animations `Animation` on `target`, ending at `end` ms. */
class FakeAnimation {
  currentTime: number | null = 0;
  paused = false;
  finished = false;
  effect: { target: Element; getComputedTiming: () => { endTime: number } };
  constructor(target: Element, end: number) {
    this.effect = { target, getComputedTiming: () => ({ endTime: end }) };
  }
  pause() {
    this.paused = true;
  }
  finish() {
    this.finished = true;
  }
}

/** Loads the deck with the clock in place before its scripts, as the app does, then the helper. */
function record(options: { url?: string; helper?: boolean } = {}) {
  const animations: FakeAnimation[] = [];
  const opened = openHelper<Helper>(DECK, "Video", {
    url: options.url ?? "https://example.test/talk/deck.html?print",
    setup(window) {
      Object.assign(window.document, { getAnimations: () => animations.filter((a) => !a.finished) });
      // The player shows the next slide and hides the one before, as its stylesheet does.
      window.addEventListener("keydown", () => {
        window.document.querySelectorAll<HTMLElement>(".slide").forEach((el, i) => {
          el.classList.toggle("active", i === 1);
          el.style.visibility = i === 1 ? "" : "hidden";
        });
      });
      window.eval(VIDEO_CLOCK_JS);
    },
    scripts: options.helper === false ? [] : [VIDEO_JS],
  });
  const clock = (opened.window as unknown as { __slopVideoClock: Clock }).__slopVideoClock;
  return { ...opened, clock, animations };
}

/** A script that draws every frame, as a three.js scene does; gives the times it drew at. */
function animate(window: Window) {
  const drawn: { stamp: number; now: number }[] = [];
  const loop = (stamp: number) => {
    drawn.push({ stamp, now: window.performance.now() });
    window.requestAnimationFrame(loop);
  };
  window.requestAnimationFrame(loop);
  return drawn;
}

describe("video clock", () => {
  it("runs a script's frames off a timer until the recording starts", async () => {
    const { window, settle } = record({ helper: false });
    const drawn = animate(window as unknown as Window);
    expect(drawn).toHaveLength(0);
    await settle();
    // The page set itself up, however rarely the hidden window's timers ran.
    expect(drawn.length).toBeGreaterThan(1);
  });

  it("gives a drawing script one frame for each frame of the video, at the video's time", async () => {
    const { window, api, answers, settle } = record();
    const drawn = animate(window as unknown as Window);
    await settle();
    const before = drawn.length;
    const start = window.performance.now();

    api.frame(0);
    api.frame(1000 / 30);
    api.frame(2000 / 30);
    const frames = drawn.slice(before);
    expect(frames).toHaveLength(3);
    expect(frames.map((f) => Math.round(f.stamp - start))).toEqual([0, 33, 67]);
    // The timestamp and the clock agree, as in a browser's frame.
    expect(frames.every((f) => f.now === f.stamp)).toBe(true);
    // A script that keeps drawing keeps the slide from being held as a still.
    expect(answers.at(-1)).toBe("frame&busy=1");
  });

  it("stands still between frames, however long a capture takes", async () => {
    const { window, api, settle } = record();
    await settle();
    api.frame(500);
    const [now, date] = [window.performance.now(), window.Date.now()];
    await settle();
    expect(window.performance.now()).toBe(now);
    expect(window.Date.now()).toBe(date);
    api.frame(750);
    expect(window.performance.now() - now).toBeCloseTo(250, 6);
    expect(window.Date.now() - date).toBe(250);
  });

  it("no longer runs frames off the timer once the video gives them", async () => {
    const { window, api, settle } = record();
    const drawn = animate(window as unknown as Window);
    await settle();
    const before = drawn.length;
    await settle();
    expect(drawn).toHaveLength(before);
    api.frame(40);
    expect(drawn).toHaveLength(before + 1);
  });

  it("lets a slide settle once no script asks for frames", async () => {
    const { window, api, answers, settle } = record();
    let left = 2;
    const once = () => {
      if (--left > 0) window.requestAnimationFrame(once);
    };
    await settle();
    window.requestAnimationFrame(once);
    api.frame(0);
    expect(answers.at(-1)).toBe("frame&busy=1");
    api.frame(40);
    expect(left).toBe(0);
    expect(answers.at(-1)).toBe("frame&busy=0");
  });

  it("does not run a canceled frame, nor let it keep the slide busy", async () => {
    const { window, api, answers, settle } = record();
    await settle();
    let ran = false;
    const id = window.requestAnimationFrame(() => {
      ran = true;
    });
    window.cancelAnimationFrame(id);
    api.frame(40);
    expect(ran).toBe(false);
    expect(answers.at(-1)).toBe("frame&busy=0");
  });

  it("keeps running frames after a script's frame fails", async () => {
    const { window, clock, settle } = record({ helper: false });
    await settle();
    const errors: unknown[] = [];
    Object.assign(window.console, { error: (e: unknown) => errors.push(e) });
    let ran = false;
    window.requestAnimationFrame(() => {
      throw new Error("lost WebGL context");
    });
    window.requestAnimationFrame(() => {
      ran = true;
    });
    clock.start();
    expect(clock.run(0)).toBe(false);
    expect(ran).toBe(true);
    expect(errors).toHaveLength(1);
  });

  it("draws a still's slides once, without holding them busy", async () => {
    const { window, doc, api, answers, settle } = record({ url: "https://example.test/talk/deck.html?static&print" });
    doc.documentElement.setAttribute("data-slop-static", "");
    const drawn = animate(window as unknown as Window);
    await settle();
    const before = drawn.length;
    api.frame(0);
    expect(drawn).toHaveLength(before + 1);
    expect(answers.at(-1)).toBe("frame&busy=0");
  });

  it("draws the next slide at the moment the video moves on", async () => {
    const { window, doc, api, settle } = record();
    await settle();
    const start = window.performance.now();
    const seen: { slide: string; at: number }[] = [];
    const loop = (stamp: number) => {
      seen.push({ slide: doc.querySelector(".slide.active")!.id, at: Math.round(stamp - start) });
      window.requestAnimationFrame(loop);
    };
    window.requestAnimationFrame(loop);
    api.frame(4960);
    api.next(5000);
    api.frame(5000);
    expect(seen).toEqual([
      { slide: "intro", at: 4960 },
      { slide: "end", at: 5000 },
    ]);
  });

  it("keeps its callbacks when it is run again", async () => {
    const { window, clock, settle } = record({ helper: false });
    await settle();
    let ran = false;
    window.requestAnimationFrame(() => {
      ran = true;
    });
    window.eval(VIDEO_CLOCK_JS);
    expect((window as unknown as { __slopVideoClock: Clock }).__slopVideoClock).toBe(clock);
    clock.start();
    clock.run(0);
    expect(ran).toBe(true);
  });
  it("does not run a frame that an earlier callback of the same frame canceled", async () => {
    const { window, api, answers, settle } = record();
    await settle();
    api.next(1000); // on the slide without a canvas
    let runs = 0;
    let loop = 0;
    const draw = () => {
      runs++;
      loop = window.requestAnimationFrame(draw);
    };
    // Queued first, so it runs first and stops the loop queued behind it.
    window.requestAnimationFrame(() => window.cancelAnimationFrame(loop));
    loop = window.requestAnimationFrame(draw);
    api.frame(1000);
    api.frame(1040);
    expect(runs).toBe(0);
    expect(answers.at(-1)).toBe("frame&busy=0");
  });

  it("cancels within a frame the timer runs, too", async () => {
    const { window, settle } = record({ helper: false });
    let ran = false;
    let later = 0;
    window.requestAnimationFrame(() => window.cancelAnimationFrame(later));
    later = window.requestAnimationFrame(() => {
      ran = true;
    });
    await settle();
    expect(ran).toBe(false);
  });

  it("leaves a frame the timer still owes to the video", async () => {
    const { window, clock, settle } = record({ helper: false });
    const drawn = animate(window as unknown as Window);
    await vi.advanceTimersByTimeAsync(20); // one frame ran off the timer; the next is owed
    const before = drawn.length;
    expect(before).toBeGreaterThan(0);
    clock.start();
    await settle();
    expect(drawn).toHaveLength(before);
    clock.run(0);
    expect(drawn).toHaveLength(before + 1);
  });

  it("shows the next slide at its moment for the deck's scripts, though the one before had settled", async () => {
    const { window, api, settle } = record();
    await settle();
    const start = window.performance.now();
    api.frame(500); // the last frame taken of a slide that then stood still
    let shownAt = -1;
    window.addEventListener("keydown", () => {
      shownAt = window.performance.now() - start;
    });
    api.next(5000);
    expect(shownAt).toBeCloseTo(5000, 6);
  });

  it("moves the clock without running a frame", async () => {
    const { window, clock, settle } = record({ helper: false });
    await settle();
    clock.start();
    const start = window.performance.now();
    let ran = false;
    window.requestAnimationFrame(() => {
      ran = true;
    });
    clock.set(700);
    expect(window.performance.now() - start).toBeCloseTo(700, 6);
    expect(ran).toBe(false);
  });

  it("lets a slide settle that a running script leaves alone", async () => {
    const { window, api, answers, settle } = record();
    const drawn = animate(window as unknown as Window);
    await settle();
    api.frame(0);
    // The slide with the canvas the script may be drawing on is never held.
    expect(answers.at(-1)).toBe("frame&busy=1");
    api.next(1000);
    const before = drawn.length;
    api.frame(1000);
    // The script still gets its frames, but nothing shown is its to move.
    expect(drawn).toHaveLength(before + 1);
    expect(answers.at(-1)).toBe("frame&busy=0");
  });

  it("keeps a slide busy while a script's frames change it, and a second after", async () => {
    const { window, doc, api, answers, settle } = record();
    await settle();
    api.next(1000);
    const body = doc.getElementById("body")!;
    let moving = true;
    const loop = (stamp: number) => {
      if (moving) body.style.left = `${stamp}px`;
      window.requestAnimationFrame(loop);
    };
    window.requestAnimationFrame(loop);
    api.frame(1000);
    api.frame(1040);
    expect(answers.at(-1)).toBe("frame&busy=1");
    moving = false;
    // It may only be pausing: the slide is held for a second of quiet.
    api.frame(2000);
    expect(answers.at(-1)).toBe("frame&busy=1");
    api.frame(2040);
    expect(answers.at(-1)).toBe("frame&busy=0");
  });

  it("does not count what a script changes on a slide hidden behind", async () => {
    const { window, doc, api, answers, settle } = record();
    await settle();
    api.next(1000);
    const scene = doc.getElementById("scene")!;
    const loop = (stamp: number) => {
      scene.setAttribute("data-t", String(stamp));
      window.requestAnimationFrame(loop);
    };
    window.requestAnimationFrame(loop);
    api.frame(1000);
    expect(answers.at(-1)).toBe("frame&busy=0");
  });

  it("does not count what changed the page outside the scripts' frames", async () => {
    const { window, doc, api, answers, settle } = record();
    animate(window as unknown as Window);
    await settle();
    api.next(1000);
    doc.getElementById("body")!.textContent = "Changed by a timer";
    api.frame(1000);
    expect(answers.at(-1)).toBe("frame&busy=0");
  });

  it("puts an animation a script's frame starts on the video's clock at once", async () => {
    const { window, doc, api, answers, settle, animations } = record();
    await settle();
    api.next(1000);
    let entrance: FakeAnimation | null = null;
    window.requestAnimationFrame(() => {
      entrance = new FakeAnimation(doc.getElementById("body")!, 700);
      animations.push(entrance);
    });
    api.frame(1000);
    // Paused where the video is, and the slide is not held as a still before it has played.
    expect(entrance!.paused).toBe(true);
    expect(answers.at(-1)).toBe("frame&busy=1");
    api.frame(1200);
    expect(entrance!.currentTime).toBe(200);
    api.frame(1700);
    expect(entrance!.finished).toBe(true);
    expect(answers.at(-1)).toBe("frame&busy=0");
  });
});
