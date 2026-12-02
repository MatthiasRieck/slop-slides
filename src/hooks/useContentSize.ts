import { type RefObject, useLayoutEffect, useState } from "react";
import { flushSync } from "react-dom";

/** A box's width and height, in CSS pixels. */
export interface BoxSize {
  width: number;
  height: number;
}

/**
 * The size of the content box of what `ref` holds, to the whole pixel, kept up to date as it
 * resizes; null until it is measured. A report of the size it already has renders nothing again:
 * observers report more often than a box changes by a pixel (as a panel's separator is dragged,
 * say).
 *
 * A new size is rendered at once, in the observer's report: that is after the page is laid out
 * and before it is painted, so what is sized by it is never painted at the size the box had a
 * frame ago. Left to React's own time the render comes after the paint, and as a window is
 * resized everything in the box trails it by a frame.
 */
export function useContentSize(ref: RefObject<HTMLElement | null>): BoxSize | null {
  const [size, setSize] = useState<BoxSize | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    let last: BoxSize | null = null;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const next = { width: Math.round(entry.contentRect.width), height: Math.round(entry.contentRect.height) };
      if (last && last.width === next.width && last.height === next.height) return;
      last = next;
      // A report made inside `observe` (no browser's is) is inside this effect, where React cannot render.
      if (observing) setSize(next);
      else flushSync(() => setSize(next));
    });
    let observing = true;
    observer.observe(el);
    observing = false;
    return () => observer.disconnect();
  }, [ref]);
  return size;
}
