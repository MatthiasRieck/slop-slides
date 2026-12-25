import type { Deck, Section, Slide } from "../lib/api";

/** A deck.html with three slides; the second has no id yet. */
export const DECK_HTML = [
  `<!DOCTYPE html>`,
  `<html><head><title>Talk</title><style>.slide { color: red }</style></head>`,
  `<body><main class="deck">`,
  `<section class="slide" id="intro">`,
  `  <h1>Hello</h1>`,
  `</section>`,
  `<section class="slide">`,
  `  <p>Second</p>`,
  `</section>`,
  `<section class="slide" id="outro">`,
  `  <p>Bye</p>`,
  `</section>`,
  `</main></body></html>`,
].join("\n");

/** Reads slides and `deck-section` markers the way the backend reports them. */
export function deckFor(html: string, rev = "1"): Deck {
  const slides: Omit<Slide, "hash">[] = [];
  const sections: Section[] = [];
  // A slide pasted with another deck's styles carries its `pasted-…` class after `slide`.
  const tags =
    /<section class="slide(?: (pasted-[0-9a-f]{6}))?"(?: id="([^"]+)")?([^>]*)>|<div class="deck-section" data-title="([^"]*)">/g;
  for (const m of html.matchAll(tags)) {
    if (m[4] !== undefined) sections.push({ index: sections.length, title: m[4], before: slides.length });
    else {
      const start = (m.index ?? 0) + m[0].length;
      const body = html.slice(start, html.indexOf("</section>", start));
      slides.push({
        id: m[2] ?? `#${slides.length + 1}`,
        hidden: /\bdata-hidden\b/.test(m[3] ?? ""),
        locked: /\bdata-locked\b/.test(m[3] ?? ""),
        moved: /<[^>]*\sdata-moved\b/.test(body),
        pasted: m[1] ?? null,
      });
    }
  }
  return {
    id: "/decks/talk/deck.html",
    title: "Talk",
    path: "/decks/talk/deck.html",
    slides: slides.map((slide) => ({ ...slide, hash: `${slide.id}-${rev}` })),
    sections,
    shellHash: `shell-${rev}`,
  };
}
