import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Deck } from "../../lib/api";
import { MAX_FRAME_LOADS } from "../../lib/frameLoads";
import { useApp } from "../../store";
import { DECK_HTML, deckFor } from "../../test/fixtures";
import { placeElements, resetPlaces } from "../../test/intersection";
import { SlidePicker } from "./SlidePicker";

const NoLayout = globalThis.ResizeObserver;

/** Says every observed element is 160 px wide, like a browser after layout. */
class MeasuringObserver {
  constructor(private readonly callback: ResizeObserverCallback) {}
  observe(target: Element) {
    this.callback(
      [{ target, contentRect: { width: 160 } } as unknown as ResizeObserverEntry],
      this as unknown as ResizeObserver,
    );
  }
  unobserve() {}
  disconnect() {}
}

const SMALL = deckFor(DECK_HTML);
/** A deck of `count` slides, the third hidden. */
const deckOf = (count: number): Deck => ({
  ...SMALL,
  slides: Array.from({ length: count }, (_, i) => ({
    ...SMALL.slides[0]!,
    id: `s${i + 1}`,
    hash: `h${i + 1}`,
    hidden: i === 2,
  })),
});

const thumbs = () => within(screen.getByRole("group", { name: "Slides to export" })).getAllByRole("button");
const frames = () => [...document.querySelectorAll("iframe")];
/** The slide a thumbnail's part belongs to, counted from 0. */
const slideOf = (element: Element) => Number(element.closest<HTMLElement>("[data-export-slide]")?.dataset.exportSlide);

/** Has every thumbnail that got its turn load, and so the next ones theirs, until none is waiting. */
function loadAll() {
  for (let before = -1; before !== frames().length; ) {
    before = frames().length;
    for (const frame of frames()) fireEvent.load(frame);
  }
}

function shown(deck: Deck) {
  useApp.setState({ deck, selected: deck.slides[0]?.id ?? null, railSelected: [], exportChosen: null });
  const onDone = vi.fn();
  return { onDone, ...render(<SlidePicker deck={deck} onDone={onDone} />) };
}

beforeEach(() => {
  globalThis.ResizeObserver = MeasuringObserver as unknown as typeof ResizeObserver;
});

afterEach(() => {
  globalThis.ResizeObserver = NoLayout;
  act(() => resetPlaces());
});

describe("SlidePicker", () => {
  it("shows every slide as the rail's thumbnail, the final frame of the deck's own slide", () => {
    shown(SMALL);
    expect(thumbs()).toHaveLength(3);
    loadAll();
    const sources = frames().map((frame) => frame.getAttribute("src") ?? "");
    expect(sources).toHaveLength(3);
    expect(sources[0]).toContain("intro");
    expect(sources[2]).toContain("outro");
    // Nothing in a thumbnail takes the pointer or the Tab key from its button.
    for (const frame of frames()) {
      expect(frame.tabIndex).toBe(-1);
      expect(frame.style.pointerEvents).toBe("none");
    }
  });

  it("loads only the thumbnails in view or near it, however large the deck", () => {
    // Four to a row: the rows from the third on are screenfuls away.
    act(() => placeElements((element) => (slideOf(element) < 8 ? 0 : 6)));
    shown(deckOf(200));
    expect(thumbs()).toHaveLength(200);
    // A few at a time, in their turn (see ../../lib/frameLoads.ts).
    expect(frames().length).toBeLessThanOrEqual(MAX_FRAME_LOADS);
    loadAll();
    expect(frames().map(slideOf)).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
    // Scrolled on, the next ones load.
    act(() => placeElements((element) => (slideOf(element) < 12 ? 0 : 6)));
    loadAll();
    expect(frames()).toHaveLength(12);
  });

  it("chooses a slide that is out of sight as well as one in view", () => {
    act(() => placeElements((element) => (slideOf(element) < 8 ? 0 : 6)));
    shown(deckOf(200));
    fireEvent.click(thumbs()[150]!);
    expect(thumbs()[150]!.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(thumbs()[2]!);
    // The hidden third slide is in now, the 151st out.
    expect(useApp.getState().exportChosen?.map((s) => s.index)).toEqual(
      Array.from({ length: 200 }, (_, i) => i).filter((i) => i !== 150),
    );
    expect(screen.getByTestId("export-chosen").textContent).toBe("199 of 200 slides");
  });

  it("shows slides that share an id each by its place, so each has its own picture", () => {
    // As an outside edit left the deck: the first and the third slide have one id.
    const slides = SMALL.slides.map((slide, index) => (index === 2 ? { ...slide, id: SMALL.slides[0]!.id } : slide));
    shown({ ...SMALL, slides });
    loadAll();
    const asked = frames().map((frame) =>
      new URL(frame.getAttribute("src") ?? "", "http://x").searchParams.get("slide"),
    );
    expect(asked).toEqual(["#1", slides[1]!.id, "#3"]);
    // Chosen by its picture, the third is the third.
    act(() => useApp.getState().chooseExportSlides([]));
    fireEvent.click(thumbs()[2]!);
    expect(useApp.getState().exportChosen?.map((s) => s.index)).toEqual([2]);
  });

  it("goes down to the last slide from over a last row that is not full", () => {
    // Ten slides, four to a row: the last row has two.
    shown(deckOf(10));
    const focusOn = (n: number) => {
      act(() => thumbs()[n]!.focus());
      return thumbs()[n]!;
    };
    fireEvent.keyDown(focusOn(6), { key: "ArrowDown" });
    expect(document.activeElement).toBe(thumbs()[9]);
    fireEvent.keyDown(focusOn(7), { key: "ArrowDown" });
    expect(document.activeElement).toBe(thumbs()[9]);
    // Straight under, there is one.
    fireEvent.keyDown(focusOn(5), { key: "ArrowDown" });
    expect(document.activeElement).toBe(thumbs()[9]);
    fireEvent.keyDown(focusOn(4), { key: "ArrowDown" });
    expect(document.activeElement).toBe(thumbs()[8]);
    // From the last row there is nowhere to go.
    fireEvent.keyDown(focusOn(8), { key: "ArrowDown" });
    expect(document.activeElement).toBe(thumbs()[8]);
  });

  it("chooses the numbers typed when the field is left, and keeps Done while they are wrong", () => {
    const { onDone } = shown(SMALL);
    const numbers = screen.getByRole("textbox", { name: "Slide numbers" });
    const chosen = () => useApp.getState().exportChosen?.map((s) => s.index) ?? null;
    fireEvent.change(numbers, { target: { value: "2-3" } });
    expect(chosen()).toBeNull();
    fireEvent.blur(numbers);
    expect(chosen()).toEqual([1, 2]);
    // Done chooses what is in the field first.
    fireEvent.change(numbers, { target: { value: "1" } });
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(chosen()).toEqual([0]);
    expect(onDone).toHaveBeenCalledOnce();
    // Numbers the deck does not have keep the picker, which says what is wrong with them.
    fireEvent.change(numbers, { target: { value: "2-9" } });
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(onDone).toHaveBeenCalledOnce();
    expect(screen.getByRole("alert").textContent).toBe("There is no slide 9: the deck has 3 slides.");
    expect(chosen()).toEqual([0]);
  });

  it("says Done is the way back", () => {
    const { onDone } = shown(SMALL);
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(onDone).toHaveBeenCalledOnce();
  });

  it("has no slide on the stage to offer when there is none", () => {
    shown(SMALL);
    act(() => useApp.setState({ selected: null }));
    const current = screen.getByRole("button", { name: "Current slide" }) as HTMLButtonElement;
    expect(current.disabled || current.getAttribute("aria-disabled") === "true").toBe(true);
  });
});
