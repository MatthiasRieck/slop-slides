import { type Playback, playNarration } from "./narrationAudio";
import { slideAt, type Timeline } from "./timeline";

/** What a playing timeline tells. */
export interface TimelineEvents {
  /**
   * It got to the slide at this index of the timeline's. A tick on that slide follows at once, and
   * none on it comes before, nor one on an earlier slide after.
   */
  slide: (index: number) => void;
  /** It reached its end. */
  ended: () => void;
  /**
   * Where it is, in seconds, about every {@link TICK} ms while it plays: often enough to keep a
   * slide's animations and a clock of one's own (see ./playbackClock.ts) with it. What must move
   * every frame follows such a clock, not this.
   */
  tick?: (time: number) => void;
}

/** How often a playing timeline tells where it is, in ms. */
export const TICK = 100;

/**
 * Plays `timeline` from `from` seconds on one clock: each slide at its time, and each slide's
 * narration at its time, from where it has got to if it already started, whichever slide is
 * showing. Audio that takes a while to load starts where the clock is by then, so it keeps
 * with the slides. Gives back how to stop it.
 */
export function playTimeline(deck: string, timeline: Timeline, from: number, on: TimelineEvents): () => void {
  let stopped = false;
  const voices = new Set<Playback>();
  const timers: ReturnType<typeof setTimeout>[] = [];
  const started = performance.now() - from * 1000;
  const now = () => (performance.now() - started) / 1000;
  const at = (seconds: number, run: () => void) => {
    timers.push(setTimeout(run, Math.max(0, (seconds - from) * 1000)));
  };
  const say = async (slide: string, start: number) => {
    try {
      const voice = await playNarration(deck, slide, () => now() - start);
      if (stopped) return voice.stop();
      voices.add(voice);
      void voice.ended.then(() => voices.delete(voice));
    } catch {
      // Audio that cannot play: the slides still get their time.
    }
  };
  for (const clip of timeline.clips) {
    if (clip.end > from) at(clip.start, () => void say(clip.slide, clip.start));
  }
  // The slide told of last. Timers run late, and a hair early: a tick due first at a slide's start
  // tells of the slide itself, and one right after it never falls back on the slide before.
  let reached = slideAt(timeline, from);
  const tell = (time: number) => {
    for (let next = reached + 1; next < timeline.slides.length && time >= timeline.slides[next]!.start; next++) {
      reached = next;
      on.slide(next);
      if (stopped) return;
    }
    const start = timeline.slides[reached]?.start ?? 0;
    on.tick?.(Math.min(Math.max(time, start), timeline.end));
  };
  for (const slide of timeline.slides) {
    if (slide.start > from) at(slide.start, () => !stopped && !ended && tell(Math.max(now(), slide.start)));
  }
  // The last tick is at the end, before it ends; none follows, though one may be due at the
  // same moment: the caller clears what ticks set (the slide clock) as it ends, and stops this
  // only after it rendered again.
  let ended = false;
  at(timeline.end, () => {
    ended = true;
    if (ticking) clearInterval(ticking);
    on.tick?.(timeline.end);
    on.ended();
  });
  const ticking =
    on.tick &&
    setInterval(() => {
      if (!stopped && !ended) tell(now());
    }, TICK);
  on.tick?.(from);
  return () => {
    stopped = true;
    for (const timer of timers) clearTimeout(timer);
    if (ticking) clearInterval(ticking);
    for (const voice of voices) voice.stop();
  };
}
