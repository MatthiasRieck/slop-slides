/**
 * Where the pasteboard puts the deck on screen, as one translate (screen px) then scale. It zooms
 * the deck in with `zoom`, pans it in zoomed px and shrinks it with a trailing `scale()`
 * (pasteboard.js), so the pan comes back multiplied by the zoom, rounded off. Out of a show the transform holds the
 * pan alone, and where the deck rests is the page's CSS (see `restingPlace`), which is added here.
 */
export function placement(deck: HTMLElement): string {
  const z = Number(deck.style.zoom || "1");
  const pan = /^translate\((-?[\d.e+-]+)px, ?(-?[\d.e+-]+)px\)(?: scale\(([\d.e+-]+)\))?$/.exec(deck.style.transform);
  if (!pan) return `unexpected transform: ${deck.style.transform}`;
  const round = (v: number) => Math.round(v * 1e6) / 1e6;
  const k = pan[3] ? round(z * Number(pan[3])) : z;
  const home = restingPlace(deck);
  return `translate(${round(Number(pan[1]) * z + home.x)}px,${round(Number(pan[2]) * z + home.y)}px) scale(${k})`;
}

/**
 * Where the page's CSS has the deck rest before the pan: in the middle of its window, or at the
 * window's corner when the slide is larger than it. The pasteboard gives the deck half its size
 * in unzoomed px for that (--slop-home-x and -y); a show has neither, and writes the whole place
 * into the transform.
 */
export function restingPlace(deck: HTMLElement): { x: number; y: number } {
  const z = Number(deck.style.zoom || "1");
  const view = deck.ownerDocument.defaultView;
  const along = (name: string, room: number) => {
    const half = deck.style.getPropertyValue(name);
    return half ? Math.max(0, room / 2 - Number.parseFloat(half) * z) : 0;
  };
  return { x: along("--slop-home-x", view?.innerWidth ?? 0), y: along("--slop-home-y", view?.innerHeight ?? 0) };
}

/** The pan the pasteboard has written for the slide's frame, away from where the page's CSS has it rest. */
export function framePan(frame: HTMLElement): [string, string] {
  return [frame.style.getPropertyValue("--slop-frame-x"), frame.style.getPropertyValue("--slop-frame-y")];
}

/** Half the slide in unzoomed px, as the pasteboard gives it to the CSS that centers the deck. */
export function homeHalf(deck: HTMLElement): [string, string] {
  return [deck.style.getPropertyValue("--slop-home-x"), deck.style.getPropertyValue("--slop-home-y")];
}
