import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Deck } from "../lib/api";
import { DECK_HTML, deckFor } from "../test/fixtures";
import { lastError, toastTexts } from "./errors";
import { pastedLookPrompt } from "./prompts";
import { GRID_MAX, railStateOf, stageSlides } from "./slides";
import {
  backend,
  calls,
  DECK,
  freshStore,
  type Handler,
  historyEntry,
  historyStatus,
  resetBackend,
  type TestStore,
} from "./testing";

beforeEach(resetBackend);

describe("slide selection", () => {
  it("select changes the slide and bumps revealRev, even for the same slide", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: deckFor(DECK_HTML) });
    const rev = useApp.getState().revealRev;
    useApp.getState().select("outro");
    expect(useApp.getState().selected).toBe("outro");
    expect(useApp.getState().revealRev).toBe(rev + 1);
    // Clicking the selected thumbnail again must still reveal it in the HTML view.
    useApp.getState().select("outro");
    expect(useApp.getState().revealRev).toBe(rev + 2);
  });

  it("selectRelative moves within bounds and bumps revealRev", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: deckFor(DECK_HTML), selected: "intro" });
    useApp.getState().selectRelative(1);
    expect(useApp.getState().selected).toBe("#2");
    useApp.getState().selectRelative(5);
    expect(useApp.getState().selected).toBe("outro");
    useApp.getState().selectRelative(-10);
    expect(useApp.getState().selected).toBe("intro");
    expect(useApp.getState().revealRev).toBe(3);
  });

  it("selectRelative does nothing without slides", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: { ...deckFor(""), slides: [] }, selected: null });
    useApp.getState().selectRelative(1);
    expect(useApp.getState().selected).toBeNull();
    expect(useApp.getState().revealRev).toBe(0);
  });

  it("setDeck keeps the selection when the slide survives, else picks the first", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: deckFor(DECK_HTML), selected: "outro" });
    useApp.getState().setDeck(deckFor(DECK_HTML, "2"));
    expect(useApp.getState().selected).toBe("outro");
    useApp.getState().setDeck(deckFor(DECK_HTML.replace(` id="outro"`, ` id="end"`)));
    expect(useApp.getState().selected).toBe("intro");
  });
});

describe("the slides the stage shows side by side", () => {
  /** A deck of `count` slides, s0, s1, … */
  const many = (count: number): Deck => {
    const deck = deckFor(DECK_HTML);
    return { ...deck, slides: Array.from({ length: count }, (_, i) => ({ ...deck.slides[0]!, id: `s${i}` })) };
  };
  const shown = (useApp: TestStore) => stageSlides(useApp.getState());

  it("is just the selected slide until a few are picked", async () => {
    const useApp = await freshStore();
    expect(shown(useApp)).toEqual([]);
    useApp.setState({ deck: many(8), selected: "s3" });
    expect(shown(useApp)).toEqual(["s3"]);
    // Picked in any order, they show in the deck's.
    useApp.getState().pickSlides(["s5", "s3"]);
    expect(shown(useApp)).toEqual(["s3", "s5"]);
    useApp.getState().pickSlides(["s5", "s4", "s3", "s2", "s1", "s0"]);
    expect(shown(useApp)).toHaveLength(GRID_MAX);
    expect(shown(useApp)).toEqual(["s0", "s1", "s2", "s3", "s4", "s5"]);
  });

  it("is the selected slide alone with more picked than fit", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: many(8), selected: "s3" });
    useApp.getState().pickSlides(["s0", "s1", "s2", "s3", "s4", "s5", "s6"]);
    expect(useApp.getState().railSelected).toHaveLength(7);
    expect(shown(useApp)).toEqual(["s3"]);
  });

  it("is the selected slide alone when that is not one of the picked", async () => {
    const useApp = await freshStore();
    // The stage follows the agent to a slide outside the picks (see ./events.ts).
    useApp.setState({ deck: many(8), selected: "s7", railSelected: ["s1", "s2"] });
    expect(shown(useApp)).toEqual(["s7"]);
    // One pick left after the others went from the deck is no grid either.
    useApp.setState({ selected: "s1", railSelected: ["s1"] });
    expect(shown(useApp)).toEqual(["s1"]);
  });

  it("follows the deck as picked slides go from it", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: many(8), selected: "s3" });
    useApp.getState().pickSlides(["s1", "s3", "s5"]);
    expect(shown(useApp)).toEqual(["s1", "s3", "s5"]);
    const without = (...gone: string[]) => {
      const deck = useApp.getState().deck!;
      return { ...deck, slides: deck.slides.filter((slide) => !gone.includes(slide.id)) };
    };
    // One of the others went (the agent deleted it): the rest still show.
    useApp.getState().setDeck(without("s5"));
    expect(shown(useApp)).toEqual(["s1", "s3"]);
    // The one worked on went: a slide is shown alone, whichever the stage went to.
    useApp.getState().setDeck(without("s3"));
    expect(shown(useApp)).toEqual([useApp.getState().selected]);
    expect(useApp.getState().selected).not.toBe("s3");
  });

  it("activateSlide goes to another of them and keeps the picks; select leaves them", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: many(8), selected: "s1" });
    useApp.getState().pickSlides(["s1", "s2", "s4"]);
    const rev = useApp.getState().revealRev;
    useApp.getState().activateSlide("s4");
    expect(useApp.getState()).toMatchObject({ selected: "s4", railSelected: ["s1", "s2", "s4"], revealRev: rev + 1 });
    expect(shown(useApp)).toEqual(["s1", "s2", "s4"]);
    // A plain click in the rail, the arrows and the footer's buttons go to one slide.
    useApp.getState().select("s2");
    expect(shown(useApp)).toEqual(["s2"]);
    useApp.getState().pickSlides(["s1", "s2"]);
    useApp.getState().selectRelative(1);
    expect(shown(useApp)).toEqual(["s3"]);
  });
});

describe("slide rail changes", () => {
  const edited = (previous: string, source: string, deck: Deck = deckFor(DECK_HTML)) => ({
    deck,
    previous,
    source,
    created: [],
  });

  async function hide(useApp: TestStore, previous: string, source: string) {
    backend({ set_slides_hidden: () => edited(previous, source) });
    await useApp.getState().setSlidesHidden(["intro"], true);
  }

  it("shows the deck a change gives back and asks the deck's history what undo would do", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: deckFor(DECK_HTML), selected: "intro", history: null });
    const status = { undo: { id: "e1", source: "rail", label: "Hide slides", time: 0 }, redo: null, current: "e1" };
    await hide(useApp, "<0>", "<1>");
    backend({ deck_history: () => status });
    await useApp.getState().refreshHistory();
    expect(calls("set_slides_hidden")).toHaveLength(1);
    expect(useApp.getState().history).toEqual(status);
  });

  it("waits for slide edits still being saved", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: deckFor(DECK_HTML), selected: "intro" });
    const order: string[] = [];
    backend({
      update_slide: async () => {
        await new Promise((resolve) => setTimeout(resolve, 5));
        order.push("edit");
        return deckFor(DECK_HTML);
      },
      set_slides_hidden: () => {
        order.push("hide");
        return edited("<0>", "<1>");
      },
    });
    void useApp.getState().saveSlideEdit("intro", "<section></section>");
    await useApp.getState().setSlidesHidden(["intro"], true);
    expect(order).toEqual(["edit", "hide"]);
  });

  it("puts the optimistic order back from disk when a move fails", async () => {
    const useApp = await freshStore();
    const deck = deckFor(DECK_HTML);
    useApp.setState({ deck, selected: "intro" });
    backend({
      reorder_slides: () => {
        throw "The slides changed while reordering; try again.";
      },
      load_deck: () => deck,
    });
    await useApp.getState().moveSlides(1);
    expect(useApp.getState().deck).toEqual(deck);
    expect(lastError(useApp.getState())).toBe("The slides changed while reordering; try again.");
  });

  it("does not move past the end, or while a search shows only some slides", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: deckFor(DECK_HTML), selected: "intro" });
    await useApp.getState().moveSlides(-1);
    useApp.getState().setSearch({ query: "x" });
    useApp.getState().setSearchMatches([]);
    await useApp.getState().moveSlides(1);
    expect(calls("reorder_slides")).toEqual([]);
  });

  it("forgets picked slides that are gone", async () => {
    const useApp = await freshStore();
    const deck = deckFor(DECK_HTML);
    useApp.setState({ deck, selected: "intro", railSelected: ["intro", "gone"] });
    useApp.getState().setDeck(deckFor(DECK_HTML, "2"));
    expect(useApp.getState().railSelected).toEqual(["intro"]);
  });

  it("deletes nothing when all that was asked for is locked", async () => {
    const useApp = await freshStore();
    const deck = deckFor(DECK_HTML);
    useApp.setState({ deck: { ...deck, slides: deck.slides.map((s) => ({ ...s, locked: true })) } });
    await useApp.getState().deleteSlides(["intro"]);
    expect(calls("delete_slides")).toEqual([]);
  });
});

describe("the slide clipboard", () => {
  async function storeWith(deck: Deck) {
    const useApp = await freshStore();
    useApp.setState({ deck, selected: "intro" });
    return useApp;
  }
  /** What a rail change answers with; a paste also says what came along, here nothing. */
  const pasted = (deck: Deck, created: string[]) => ({ deck, created, styles: null, sourceSize: null });
  const withSlides = (...ids: string[]): Deck => ({ ...DECK, slides: ids.map((id) => ({ ...DECK.slides[0]!, id })) });

  it("copies the selected slide, says so, and pastes one from the clipboard after it", async () => {
    const useApp = await storeWith(DECK);
    const next = withSlides("intro", "pasted", "#2", "outro");
    backend({ paste_slides: () => pasted(next, ["pasted"]) });
    expect(await useApp.getState().copySlides()).toBe(true);
    expect(calls("copy_slides")).toEqual([{ id: DECK.id, slides: ["intro"] }]);
    expect(toastTexts(useApp.getState(), "success")).toEqual(["1 slide copied"]);
    expect(await useApp.getState().pasteSlides()).toBe(true);
    expect(calls("paste_slides")).toEqual([{ id: DECK.id, after: "intro" }]);
    expect(useApp.getState()).toMatchObject({ deck: next, selected: "pasted", railSelected: [] });
    // As before styles could come along: a paste that brought none says nothing.
    expect(toastTexts(useApp.getState(), "success")).toEqual(["1 slide copied"]);

    backend({ paste_slides: () => null });
    expect(await useApp.getState().pasteSlides()).toBe(false);
    expect(useApp.getState().selected).toBe("pasted");
  });

  it("copies a screenshot of a slide, or of the one on the stage, and says so", async () => {
    const useApp = await storeWith(DECK);
    expect(await useApp.getState().copySlideScreenshot("outro")).toBe(true);
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Screenshot copied"]);
    expect(await useApp.getState().copySlideScreenshot()).toBe(true);
    expect(calls("copy_slide_screenshot")).toEqual([
      { id: DECK.id, slide: "outro" },
      { id: DECK.id, slide: "intro" },
    ]);
  });

  it("reports a screenshot that could not be copied, and copies none without a slide", async () => {
    const useApp = await storeWith(DECK);
    backend({
      copy_slide_screenshot: () => {
        throw "the deck has no slide `gone`";
      },
    });
    expect(await useApp.getState().copySlideScreenshot("gone")).toBe(false);
    expect(lastError(useApp.getState())).toBe("Could not copy the screenshot: the deck has no slide `gone`");
    useApp.setState({ selected: null });
    expect(await useApp.getState().copySlideScreenshot()).toBe(false);
    expect(calls("copy_slide_screenshot")).toHaveLength(1);
  });

  it("copies every picked slide, in deck order whatever order they were picked in", async () => {
    const useApp = await storeWith(DECK);
    useApp.setState({ selected: "outro", railSelected: ["outro", "intro"] });
    await useApp.getState().copySlides();
    expect(calls("copy_slides")).toEqual([{ id: DECK.id, slides: ["intro", "outro"] }]);
    expect(toastTexts(useApp.getState(), "success")).toEqual(["2 slides copied"]);
  });

  it("picks all the slides a paste brought in, with the last of them on the stage", async () => {
    const useApp = await storeWith(DECK);
    const next = withSlides("intro", "a", "b", "#2", "outro");
    backend({ paste_slides: () => pasted(next, ["a", "b"]) });
    expect(await useApp.getState().pasteSlides()).toBe(true);
    expect(useApp.getState()).toMatchObject({ selected: "b", railSelected: ["a", "b"] });
  });

  it("cuts the picked slides that are not locked: copies them, deletes them, and offers to take it back", async () => {
    const deck = { ...DECK, slides: DECK.slides.map((s) => ({ ...s, locked: s.id === "#2" })) };
    const useApp = await storeWith(deck);
    useApp.setState({ railSelected: ["intro", "#2", "outro"] });
    const left = withSlides("#2");
    backend({ delete_slides: () => pasted(left, []) });
    await useApp.getState().cutSlides();
    expect(calls("copy_slides")).toEqual([{ id: DECK.id, slides: ["intro", "outro"] }]);
    expect(calls("delete_slides")).toEqual([{ id: DECK.id, slides: ["intro", "outro"] }]);
    expect(useApp.getState().toasts.at(-1)).toMatchObject({ kind: "success", text: "Cut 2 slides" });
    expect(useApp.getState().toasts.at(-1)!.action!.label).toBe("Undo");
  });

  it("deletes nothing when the slides could not be copied for a cut", async () => {
    const useApp = await storeWith(DECK);
    backend({
      copy_slides: () => {
        throw "could not copy";
      },
    });
    await useApp.getState().cutSlides();
    expect(calls("delete_slides")).toEqual([]);
    expect(lastError(useApp.getState())).toBe("could not copy");
  });

  it("pastes at the end without a selection, and reports failures", async () => {
    const useApp = await storeWith(DECK);
    useApp.setState({ selected: null });
    expect(await useApp.getState().copySlides()).toBe(false);
    expect(calls("copy_slides")).toEqual([]);
    backend({
      paste_slides: () => {
        throw "The clipboard holds no slide.";
      },
    });
    expect(await useApp.getState().pasteSlides()).toBe(false);
    expect(calls("paste_slides")).toEqual([{ id: DECK.id, after: null }]);
    expect(lastError(useApp.getState())).toBe("The clipboard holds no slide.");
  });
});

describe("slides pasted from another deck", () => {
  const P = "pasted-3f9a2c";
  /** The deck with slides `ids`; those named in `classes` were pasted with the styles of that class. */
  const deckOf = (ids: string[], classes: Record<string, string> = {}, patch: Partial<Deck> = {}): Deck => ({
    ...DECK,
    ...patch,
    slides: ids.map((id) => ({ ...DECK.slides[0]!, id, pasted: classes[id] ?? null })),
  });
  /** What a paste answers with: the deck after it, the slides it made, and what came along. */
  const pasted = (deck: Deck, created: string[], styles: string | null = null, sourceSize: string | null = null) => ({
    deck,
    created,
    styles,
    sourceSize,
  });
  async function storeWith(deck: Deck) {
    const useApp = await freshStore();
    useApp.setState({ deck, selected: "intro" });
    return useApp;
  }
  const asked = (useApp: TestStore) => useApp.getState().composerFill?.text;
  /** Another deck of the workspace, with slides `intro` and `a` of its own. */
  const OTHER = deckOf(["intro", "a"], {}, { id: "/decks/talk/other/deck.html", path: "/decks/talk/other/deck.html" });
  /** The backend answering `handlers`, and opening `OTHER` when asked for a deck. */
  const withOther = (handlers: Record<string, Handler>) =>
    backend({ open_deck: () => OTHER, load_chat: () => [], agent_running: () => false, ...handlers });

  it("says nothing when they brought no styles and fit the deck's size", async () => {
    const useApp = await storeWith(DECK);
    backend({ paste_slides: () => pasted(deckOf(["intro", "a", "#2", "outro"]), ["a"]) });
    expect(await useApp.getState().pasteSlides()).toBe(true);
    expect(useApp.getState().toasts).toEqual([]);
    expect(asked(useApp)).toBeUndefined();
  });

  it("says that their styles came along, and offers to have the agent check them", async () => {
    const useApp = await storeWith(DECK);
    const next = deckOf(["intro", "a", "b", "#2", "outro"], { a: P, b: P });
    backend({ paste_slides: () => pasted(next, ["a", "b"], P) });
    expect(await useApp.getState().pasteSlides()).toBe(true);
    expect(useApp.getState()).toMatchObject({ deck: next, selected: "b", railSelected: ["a", "b"] });
    const toast = useApp.getState().toasts.at(-1)!;
    expect(toast).toMatchObject({ kind: "success", text: "Pasted 2 slides with their styles" });
    expect(toast.action!.label).toBe("Check with the agent");
    // Nothing is put in the composer until the user asks for it.
    expect(asked(useApp)).toBeUndefined();
    useApp.setState({ sidebarOpen: false });
    toast.action!.run();
    expect(asked(useApp)).toBe(pastedLookPrompt(["a", "b"], P));
    expect(asked(useApp)).toContain("I pasted slides `a` and `b` from another deck.");
    expect(asked(useApp)).toContain("`slopslide:pasted pasted-3f9a2c` block");
    expect(asked(useApp)).not.toContain("canvas");
    expect(useApp.getState()).toMatchObject({ sidebarOpen: true, sidebarTab: "chat" });
  });

  it("speaks of one slide's styles as its own", async () => {
    const useApp = await storeWith(DECK);
    backend({ paste_slides: () => pasted(deckOf(["intro", "a", "#2", "outro"], { a: P }), ["a"], P) });
    await useApp.getState().pasteSlides();
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Pasted 1 slide with its styles"]);
  });

  it("has the agent told of the size they were made for along with their styles", async () => {
    const size = { width: 1080, height: 1350, unit: "px" as const, pixelWidth: 1080, pixelHeight: 1350 };
    const useApp = await storeWith({ ...DECK, size });
    const next = deckOf(["intro", "a", "#2", "outro"], { a: P }, { size });
    backend({ paste_slides: () => pasted(next, ["a"], P, "1920x1080") });
    await useApp.getState().pasteSlides();
    // What came along is what it says; the size is for the agent.
    expect(useApp.getState().toasts.at(-1)).toMatchObject({ kind: "success", text: "Pasted 1 slide with its styles" });
    useApp.getState().toasts.at(-1)!.action!.run();
    expect(asked(useApp)).toBe(pastedLookPrompt(["a"], P, { sourceSize: "1920x1080", size }));
    expect(asked(useApp)).toContain("are landscape, 1920 × 1080 px and this deck's are portrait, 1080 × 1350 px");
  });

  it("says what size they were made for when only that differs, and offers the same", async () => {
    const useApp = await storeWith(DECK);
    backend({ paste_slides: () => pasted(deckOf(["intro", "a", "b", "#2", "outro"]), ["a", "b"], null, "8.5x11in") });
    expect(await useApp.getState().pasteSlides()).toBe(true);
    const toast = useApp.getState().toasts.at(-1)!;
    expect(toast).toMatchObject({ kind: "info", text: "Pasted 2 slides made for 816×1056" });
    expect(toast.action!.label).toBe("Check with the agent");
    toast.action!.run();
    expect(asked(useApp)).toBe(pastedLookPrompt(["a", "b"], null, { sourceSize: "8.5x11in" }));
    expect(asked(useApp)).not.toContain("slopslide:pasted");
  });

  it("asks nothing about slides that are gone by the time the toast's button is pressed", async () => {
    const useApp = await storeWith(DECK);
    backend({ paste_slides: () => pasted(deckOf(["intro", "a", "b"], { a: P, b: P }), ["a", "b"], P) });
    await useApp.getState().pasteSlides();
    const { action } = useApp.getState().toasts.at(-1)!;
    // The paste was undone in part, then altogether.
    useApp.getState().setDeck(deckOf(["intro", "b"], { b: P }));
    action!.run();
    expect(asked(useApp)).toBe(pastedLookPrompt(["b"], P));
    useApp.getState().clearComposerFill();
    useApp.getState().setDeck(DECK);
    action!.run();
    expect(asked(useApp)).toBeUndefined();
  });

  it("pastes after the edits before it, behind the slide selected by then", async () => {
    const useApp = await storeWith(DECK);
    const order: string[] = [];
    const copied = deckOf(["intro", "intro-2", "#2", "outro"]);
    backend({
      duplicate_slides: async () => {
        await new Promise((resolve) => setTimeout(resolve, 5));
        order.push("duplicate");
        return { deck: copied, created: ["intro-2"] };
      },
      paste_slides: () => {
        order.push("paste");
        return pasted(deckOf(["intro", "intro-2", "a", "#2", "outro"]), ["a"]);
      },
    });
    const duplicated = useApp.getState().duplicateSlides(["intro"]);
    const done = useApp.getState().pasteSlides();
    await Promise.all([duplicated, done]);
    expect(order).toEqual(["duplicate", "paste"]);
    expect(calls("paste_slides")).toEqual([{ id: DECK.id, after: "intro-2" }]);
    expect(useApp.getState().selected).toBe("a");
  });

  it("selects nothing and says nothing in a deck opened while they were pasted into another", async () => {
    const useApp = await storeWith(DECK);
    const other = { ...DECK, id: "/decks/other/deck.html", path: "/decks/other/deck.html" };
    backend({
      paste_slides: () => {
        useApp.setState({ deck: other, selected: "outro" });
        return pasted(deckOf(["intro", "a"], { a: P }), ["a"], P);
      },
    });
    expect(await useApp.getState().pasteSlides()).toBe(true);
    expect(useApp.getState()).toMatchObject({ deck: other, selected: "outro", toasts: [] });
  });

  it("pastes nothing into a deck opened before the paste's turn came", async () => {
    const useApp = await storeWith(DECK);
    const answers: ((answer: unknown) => void)[] = [];
    withOther({ paste_slides: () => new Promise((resolve) => answers.push(resolve)) });
    const first = useApp.getState().pasteSlides();
    const second = useApp.getState().pasteSlides();
    await vi.waitFor(() => expect(answers).toHaveLength(1));
    // Opening a deck does not wait for the paste at work, nor for the one behind it.
    expect(await useApp.getState().openDeck(OTHER.id)).toBe(true);
    expect(useApp.getState().deck).toEqual(OTHER);
    useApp.getState().select("a");
    answers[0]!(pasted(deckOf(["intro", "x", "#2", "outro"], { x: P }), ["x"], P));
    // The first went into the deck it was asked for; the second was asked for there too, and is not made here.
    expect(await first).toBe(true);
    expect(await second).toBe(false);
    expect(calls("paste_slides")).toEqual([{ id: DECK.id, after: "intro" }]);
    expect(useApp.getState()).toMatchObject({ deck: OTHER, selected: "a", railSelected: [], toasts: [] });
    // One asked for in the deck now open is made in it.
    const third = useApp.getState().pasteSlides();
    await vi.waitFor(() => expect(answers).toHaveLength(2));
    answers[1]!(pasted({ ...OTHER, slides: [...OTHER.slides, { ...DECK.slides[0]!, id: "x", pasted: null }] }, ["x"]));
    expect(await third).toBe(true);
    expect(calls("paste_slides").at(-1)).toEqual({ id: OTHER.id, after: "a" });
    expect(useApp.getState().selected).toBe("x");
  });

  it("asks nothing in another deck when the toast's button is pressed there, even about a slide of the same name", async () => {
    const useApp = await storeWith(DECK);
    // The slide pasted ends up as `a`, which the other deck has a slide of its own named.
    const next = deckOf(["intro", "a", "#2", "outro"]);
    withOther({ paste_slides: () => pasted(next, ["a"], null, "8.5x11in") });
    expect(await useApp.getState().pasteSlides()).toBe(true);
    const toast = useApp.getState().toasts.at(-1)!;
    expect(toast).toMatchObject({ kind: "info", text: "Pasted 1 slide made for 816×1056" });
    // The toast stays while another deck opens.
    expect(await useApp.getState().openDeck(OTHER.id)).toBe(true);
    expect(useApp.getState().toasts).toContain(toast);
    toast.action!.run();
    expect(asked(useApp)).toBeUndefined();
    expect(useApp.getState().composerFill).toBeNull();
    // Back in the deck they were pasted into, it asks about them.
    useApp.setState({ deck: next });
    toast.action!.run();
    expect(asked(useApp)).toBe(pastedLookPrompt(["a"], null, { sourceSize: "8.5x11in" }));
  });

  it("has the deck's own rules rescaled with slides that are its only ones, as a deck without slides takes theirs", async () => {
    const empty = deckOf([]);
    const useApp = await freshStore();
    useApp.setState({ deck: empty, selected: null });
    // No class on them: what came along became the deck's own styles.
    const next = deckOf(["a", "b"]);
    backend({ paste_slides: () => pasted(next, ["a", "b"], null, "8.5x11in") });
    expect(await useApp.getState().pasteSlides()).toBe(true);
    expect(calls("paste_slides")).toEqual([{ id: DECK.id, after: null }]);
    const toast = useApp.getState().toasts.at(-1)!;
    expect(toast).toMatchObject({ kind: "info", text: "Pasted 2 slides made for 816×1056" });
    toast.action!.run();
    expect(asked(useApp)).toBe(pastedLookPrompt(["a", "b"], null, { sourceSize: "8.5x11in", whole: true }));
    expect(asked(useApp)).toContain("rescale those too, in the deck's `<style>`.");
    expect(asked(useApp)).not.toContain("do not change this deck's own rules");

    // A slide of the deck's own since, or one of them locked, relies on those rules as they are.
    useApp.getState().clearComposerFill();
    useApp.getState().setDeck(deckOf(["a", "b", "own"]));
    toast.action!.run();
    expect(asked(useApp)).toBe(pastedLookPrompt(["a", "b"], null, { sourceSize: "8.5x11in" }));
    expect(asked(useApp)).toContain("do not change this deck's own rules or its other slides.");
    useApp.getState().clearComposerFill();
    useApp.getState().setDeck({ ...next, slides: next.slides.map((s) => ({ ...s, locked: s.id === "b" })) });
    toast.action!.run();
    expect(asked(useApp)).toBe(pastedLookPrompt(["a"], null, { sourceSize: "8.5x11in" }));
  });

  it("leaves the deck's own rules alone when its only slides came with a block of styles", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: deckOf([]), selected: null });
    // Slides that were pasted before keep their block, in a deck without slides too.
    backend({ paste_slides: () => pasted(deckOf(["a", "b"], { b: P }), ["a", "b"], null, "8.5x11in") });
    await useApp.getState().pasteSlides();
    useApp.getState().toasts.at(-1)!.action!.run();
    const size = { sourceSize: "8.5x11in" };
    expect(asked(useApp)).toBe(`${pastedLookPrompt(["a"], null, size)}\n\n${pastedLookPrompt(["b"], P, size)}`);
    expect(asked(useApp)).not.toContain("rescale those too");
  });

  it("gives no slide of a deck opened before its turn this deck's style", async () => {
    const useApp = await storeWith(deckOf(["intro", "a"], { a: P }));
    const answers: ((answer: unknown) => void)[] = [];
    withOther({
      duplicate_slides: () => new Promise((resolve) => answers.push(resolve)),
      release_pasted_slides: () => ({ deck: OTHER, created: [] }),
    });
    const duplicated = useApp.getState().duplicateSlides(["intro"]);
    const released = useApp.getState().releasePastedSlides(["a"]);
    await vi.waitFor(() => expect(answers).toHaveLength(1));
    // The other deck has a slide `a` as well, of its own.
    expect(await useApp.getState().openDeck(OTHER.id)).toBe(true);
    answers[0]!({ deck: deckOf(["intro", "intro-2", "a"], { a: P }), created: ["intro-2"] });
    await Promise.all([duplicated, released]);
    expect(calls("release_pasted_slides")).toEqual([]);
    expect(useApp.getState().deck).toEqual(OTHER);
  });

  it("gives the pasted slides that are not locked this deck's style, as one change that shows", async () => {
    const before = deckOf(["intro", "a", "b", "c"], { a: P, b: P, c: "pasted-77b1d0" });
    const deck = { ...before, slides: before.slides.map((s) => ({ ...s, locked: s.id === "b" })) };
    const useApp = await storeWith(deck);
    const released = { ...deck, slides: deck.slides.map((s) => (s.locked ? s : { ...s, pasted: null })) };
    backend({ release_pasted_slides: () => ({ deck: released, created: [] }) });
    await useApp.getState().releasePastedSlides(["intro", "a", "b", "c"]);
    // Neither the deck's own slide nor the locked one is asked for.
    expect(calls("release_pasted_slides")).toEqual([{ id: DECK.id, slides: ["a", "c"] }]);
    expect(useApp.getState().deck).toEqual(released);
    expect(useApp.getState().deck!.slides.map((s) => s.pasted)).toEqual([null, null, P, null]);
    // It is one more change in the deck's history, which is asked what undo now takes back.
    expect(calls("deck_history")).toHaveLength(1);
    expect(useApp.getState().toasts).toEqual([]);
  });

  it("changes nothing when no slide asked for was pasted, or all of them are locked", async () => {
    const deck = deckOf(["intro", "a"], { a: P });
    const useApp = await storeWith({ ...deck, slides: deck.slides.map((s) => ({ ...s, locked: s.id === "a" })) });
    await useApp.getState().releasePastedSlides(["intro", "a", "gone"]);
    expect(calls("release_pasted_slides")).toEqual([]);
  });

  it("reports a style that could not be taken, and leaves the deck as it was", async () => {
    const deck = deckOf(["intro", "a"], { a: P });
    const useApp = await storeWith(deck);
    backend({
      release_pasted_slides: () => {
        throw "The slides changed; try again.";
      },
    });
    await useApp.getState().releasePastedSlides(["a"]);
    expect(lastError(useApp.getState())).toBe("The slides changed; try again.");
    expect(useApp.getState().deck).toBe(deck);
  });

  it("prepares a request about the pasted slides picked, one for each deck they came from", async () => {
    const before = deckOf(["intro", "a", "b", "c", "d"], { a: P, b: "pasted-77b1d0", c: P, d: P });
    const deck = { ...before, slides: before.slides.map((s) => ({ ...s, locked: s.id === "d" })) };
    const useApp = await storeWith(deck);
    // The deck's own slide and the locked one are not the agent's to fix.
    useApp.getState().askPastedLook(["d", "c", "b", "a", "intro"]);
    expect(asked(useApp)).toBe(`${pastedLookPrompt(["a", "c"], P)}\n\n${pastedLookPrompt(["b"], "pasted-77b1d0")}`);
    useApp.getState().clearComposerFill();
    useApp.getState().askPastedLook(["intro", "d"]);
    expect(asked(useApp)).toBeUndefined();
    expect(calls("send_message")).toEqual([]);
  });
});

describe("what the rail says after it took something away", () => {
  const edit = (deck: Deck) => ({ deck, previous: "<old>", source: "<new>", created: [] });
  const without = (...gone: string[]): Deck => ({ ...DECK, slides: DECK.slides.filter((s) => !gone.includes(s.id)) });

  it("says how many slides were deleted, and its Undo takes the deletion back", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "intro" });
    backend({
      delete_slides: () => edit(without("intro", "outro")),
      deck_history: () => historyStatus(historyEntry("Delete slides", "rail")),
      undo_deck: () => ({ deck: DECK, entry: historyEntry("Delete slides", "rail"), status: historyStatus() }),
    });
    await useApp.getState().deleteSlides(["intro", "outro"]);
    const toast = useApp.getState().toasts.at(-1)!;
    expect(toast).toMatchObject({ kind: "success", text: "Deleted 2 slides" });
    toast.action!.run();
    await vi.waitFor(() => expect(calls("undo_deck")).toHaveLength(1));
    await vi.waitFor(() => expect(useApp.getState().deck).toEqual(DECK));
  });

  it("does not undo something else when the deck changed since the deletion", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "intro" });
    backend({
      delete_slides: () => edit(without("intro")),
      deck_history: () => historyStatus(historyEntry("Edit slide")),
    });
    await useApp.getState().deleteSlides(["intro"]);
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Deleted 1 slide"]);
    useApp.getState().toasts.at(-1)!.action!.run();
    await vi.waitFor(() => expect(lastError(useApp.getState())).toContain("cannot be undone"));
    expect(calls("undo_deck")).toEqual([]);
  });

  it("says nothing when the deletion failed", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "intro" });
    backend({
      delete_slides: () => {
        throw "disk full";
      },
      load_deck: () => DECK,
    });
    await useApp.getState().deleteSlides(["intro"]);
    expect(toastTexts(useApp.getState(), "success")).toEqual([]);
    expect(lastError(useApp.getState())).toBe("disk full");
  });

  it("names the section it removed, whose slides stay, with an Undo", async () => {
    const useApp = await freshStore();
    const deck = { ...DECK, sections: [{ index: 0, title: "Opening", before: 0 }] };
    useApp.setState({ deck, selected: "intro" });
    backend({
      delete_section: () => DECK,
      deck_history: () => historyStatus(historyEntry("Delete section", "rail")),
      undo_deck: () => ({ deck, entry: null, status: historyStatus() }),
    });
    await useApp.getState().removeSection(0);
    expect(calls("delete_section")).toEqual([{ id: DECK.id, index: 0 }]);
    const toast = useApp.getState().toasts.at(-1)!;
    expect(toast.text).toBe("Removed the section “Opening”; its slides stay");
    toast.action!.run();
    await vi.waitFor(() => expect(calls("undo_deck")).toHaveLength(1));
  });
});

describe("going through the slides", () => {
  const found = (slide: string, index: number) => ({
    slide,
    index,
    locked: false,
    notes: false,
    before: "",
    text: "x",
    after: "",
  });
  const five: Deck = { ...DECK, slides: ["a", "b", "c", "d", "e"].map((id) => ({ ...DECK.slides[0]!, id })) };
  async function searching(selected: string, ...matches: [string, number][]) {
    const useApp = await freshStore();
    useApp.setState({ deck: five, selected });
    useApp.getState().setSearch({ query: "x" });
    useApp.getState().setSearchMatches(matches.map(([slide, index]) => found(slide, index)));
    return useApp;
  }

  it("steps through the slides a search found, the ones the rail lists, and stops at their ends", async () => {
    const useApp = await searching("b", ["b", 1], ["b", 1], ["d", 3], ["e", 4]);
    useApp.getState().selectRelative(1);
    expect(useApp.getState().selected).toBe("d");
    useApp.getState().selectRelative(1);
    useApp.getState().selectRelative(1);
    expect(useApp.getState().selected).toBe("e");
    useApp.getState().selectRelative(-1);
    useApp.getState().selectRelative(-1);
    useApp.getState().selectRelative(-1);
    expect(useApp.getState().selected).toBe("b");
  });

  it("goes from a slide without a match to the nearest one with, that way, or stays", async () => {
    const useApp = await searching("c", ["b", 1], ["e", 4]);
    useApp.getState().selectRelative(1);
    expect(useApp.getState().selected).toBe("e");
    useApp.getState().select("c");
    useApp.getState().selectRelative(-1);
    expect(useApp.getState().selected).toBe("b");
    useApp.getState().select("a");
    useApp.getState().selectRelative(-1);
    expect(useApp.getState().selected).toBe("a");
  });

  it("steps through every slide when the search found nothing, as the rail then lists none", async () => {
    const useApp = await searching("b");
    useApp.getState().selectRelative(1);
    expect(useApp.getState().selected).toBe("c");
  });

  it("goes to the first and the last slide, of those a search found while one is on", async () => {
    const useApp = await searching("c", ["b", 1], ["d", 3]);
    useApp.getState().selectEdge("last");
    expect(useApp.getState().selected).toBe("d");
    useApp.getState().selectEdge("first");
    expect(useApp.getState().selected).toBe("b");
    useApp.getState().clearSearch();
    useApp.getState().selectEdge("last");
    expect(useApp.getState().selected).toBe("e");
    useApp.getState().selectEdge("first");
    expect(useApp.getState().selected).toBe("a");
  });

  it("picks every slide the rail lists, keeping the one shown where it is among them", async () => {
    const useApp = await searching("d", ["b", 1], ["d", 3]);
    useApp.getState().selectAllSlides();
    expect(useApp.getState()).toMatchObject({ selected: "d", railSelected: ["b", "d"] });
    useApp.getState().clearSearch();
    useApp.getState().selectAllSlides();
    expect(useApp.getState().railSelected).toEqual(["a", "b", "c", "d", "e"]);
    // Picking slides the one shown is not among shows the first of them.
    useApp.getState().pickSlides(["a", "b"]);
    expect(useApp.getState()).toMatchObject({ selected: "a", railSelected: ["a", "b"] });
    useApp.getState().pickSlides(["c"]);
    expect(useApp.getState()).toMatchObject({ selected: "c", railSelected: [] });
  });
});

describe("the rail's other changes", () => {
  it("adds a blank slide after the selected one, or after the one named, and selects it", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "intro" });
    const next = { ...DECK, slides: [...DECK.slides, { ...DECK.slides[0]!, id: "slide" }] };
    backend({ add_slide: () => ({ deck: next, slide: "slide" }) });
    await useApp.getState().addSlide();
    expect(calls("add_slide")).toEqual([{ id: DECK.id, after: "intro" }]);
    expect(useApp.getState().selected).toBe("slide");
    await useApp.getState().addSlide("outro");
    expect(calls("add_slide").at(-1)).toEqual({ id: DECK.id, after: "outro" });
  });

  it("locks several slides as one change", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "intro" });
    const locked = { ...DECK, slides: DECK.slides.map((s) => ({ ...s, locked: true })) };
    backend({ set_slides_locked: () => locked });
    await useApp.getState().setSlidesLocked(["intro", "outro"], true);
    expect(calls("set_slides_locked")).toEqual([{ id: DECK.id, slides: ["intro", "outro"], locked: true }]);
    expect(useApp.getState().deck).toEqual(locked);
    await useApp.getState().setSlidesLocked([], true);
    expect(calls("set_slides_locked")).toHaveLength(1);
  });

  it("starts a section at a slide and says which one it made, for naming it", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "intro" });
    const next = { ...DECK, sections: [{ index: 0, title: "New section", before: 2 }] };
    backend({ add_section: () => next });
    expect(await useApp.getState().startSection("outro")).toBe(0);
    expect(calls("add_section")).toEqual([{ id: DECK.id, before: "outro", title: "New section" }]);
    expect(await useApp.getState().startSection("gone")).toBeNull();
  });

  it("remembers each deck's folded sections between launches", async () => {
    localStorage.clear();
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "intro" });
    useApp.getState().toggleSection("intro");
    useApp.getState().setSectionsCollapsed(["outro"], true);
    expect(useApp.getState().collapsedSections).toEqual(["intro", "outro"]);
    expect(railStateOf(DECK.id).collapsedSections).toEqual(["intro", "outro"]);
    expect(railStateOf("/other/deck.html").collapsedSections).toEqual([]);

    backend({
      open_workspace: () => ({ path: "/decks/talk", name: "talk" }),
      open_deck: () => DECK,
      load_chat: () => [],
      agent_running: () => false,
    });
    const again = await freshStore();
    await again.getState().openDeck(DECK.id);
    expect(again.getState().collapsedSections).toEqual(["intro", "outro"]);
    again.getState().setSectionsCollapsed([], false);
    expect(again.getState().collapsedSections).toEqual([]);
    expect(railStateOf(DECK.id).collapsedSections).toEqual([]);
    localStorage.clear();
  });

  it("opens a deck with nothing folded when what was remembered is no list of slides", async () => {
    localStorage.setItem("slopslide.collapsedSections", JSON.stringify({ [DECK.id]: "intro", other: [1] }));
    expect(railStateOf(DECK.id).collapsedSections).toEqual([]);
    localStorage.setItem("slopslide.collapsedSections", "not json");
    expect(railStateOf(DECK.id).collapsedSections).toEqual([]);
    localStorage.clear();
  });

  it("plays the shown slide's animations again, turning them on if the stage showed final states", async () => {
    const useApp = await freshStore();
    useApp.getState().setFinalState(true);
    const rev = useApp.getState().replayRev;
    useApp.getState().replaySlide();
    expect(useApp.getState()).toMatchObject({ finalState: false, replayRev: rev + 1 });
  });
});

describe("what a new deck leaves as it was", () => {
  const many = (count: number, changed = -1): Deck => ({
    ...DECK,
    slides: Array.from({ length: count }, (_, i) => ({
      id: `s${i}`,
      hash: i === changed ? "changed" : `h${i}`,
      hidden: false,
      locked: false,
      moved: false,
      pasted: null,
    })),
  });

  it("keeps every slide but the changed one the object it was", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: many(6), selected: "s0" });
    const before = useApp.getState().deck!;
    useApp.getState().setDeck(many(6, 2));
    const { deck } = useApp.getState();
    expect(deck!.slides[3]).toBe(before.slides[3]);
    expect(deck!.slides[2]).not.toBe(before.slides[2]);
    expect(deck!.slides[2]!.hash).toBe("changed");
    expect(deck!.sections).toBe(before.sections);
  });

  it("leaves the store alone, and the deck's history unasked, for a deck that is the one shown", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: many(6), selected: "s0" });
    const before = useApp.getState();
    const told = vi.fn();
    useApp.subscribe(told);
    useApp.getState().setDeck(many(6));
    expect(useApp.getState()).toBe(before);
    expect(told).not.toHaveBeenCalled();
    expect(calls("deck_history")).toEqual([]);
    // One that changed is asked about once.
    useApp.getState().setDeck(many(6, 1));
    expect(calls("deck_history")).toHaveLength(1);
  });

  it("keeps the empty list of picks the same list from one selection to the next", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: many(6), selected: "s0" });
    const { railSelected } = useApp.getState();
    useApp.getState().select("s1");
    useApp.getState().selectRelative(1);
    useApp.getState().setDeck(many(5));
    expect(useApp.getState().railSelected).toBe(railSelected);
  });
});

describe("changes to the slides that show before the deck file has them", () => {
  /** A backend that answers `command` when the test says so. */
  function held<T>(command: string, others: Record<string, () => unknown> = {}) {
    let settle: { resolve: (value: T) => void; reject: (error: unknown) => void } | undefined;
    backend({
      ...others,
      [command]: () => new Promise<T>((resolve, reject) => (settle = { resolve, reject })),
    });
    // The change waits for the ones before it, so the backend hears of it a moment later.
    const asked = () => vi.waitFor(() => expect(settle).toBeDefined());
    return {
      resolve: async (value: T) => {
        await asked();
        settle!.resolve(value);
      },
      reject: async (error: unknown) => {
        await asked();
        settle!.reject(error);
      },
    };
  }
  const answer = (deck: Deck) => ({ deck, previous: "<0>", source: "<1>", created: [] });
  const without = (id: string): Deck => ({ ...DECK, slides: DECK.slides.filter((s) => s.id !== id) });
  const marked = (id: string, marks: { hidden?: boolean; locked?: boolean }): Deck => ({
    ...DECK,
    slides: DECK.slides.map((s) => (s.id === id ? { ...s, ...marks } : s)),
  });
  const ids = (useApp: TestStore) => useApp.getState().deck!.slides.map((s) => s.id);

  it("takes a deleted slide out at once, with the next one on the stage, and says so once it is done", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "intro" });
    const backend = held("delete_slides");
    const done = useApp.getState().deleteSlides(["intro"]);
    expect(ids(useApp)).toEqual(["#2", "outro"]);
    expect(useApp.getState().selected).toBe("#2");
    expect(toastTexts(useApp.getState(), "success")).toEqual([]);
    await backend.resolve(answer(without("intro")));
    await done;
    expect(ids(useApp)).toEqual(["#2", "outro"]);
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Deleted 1 slide"]);
    // The history is asked once, when the deck file has the change.
    expect(calls("deck_history")).toHaveLength(1);
  });

  it("brings a deleted slide back, on the stage again, when the deck file refused", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "intro" });
    const backend = held("delete_slides", { load_deck: () => DECK });
    const done = useApp.getState().deleteSlides(["intro"]);
    expect(ids(useApp)).toEqual(["#2", "outro"]);
    await backend.reject("disk full");
    await done;
    expect(ids(useApp)).toEqual(["intro", "#2", "outro"]);
    expect(useApp.getState().selected).toBe("intro");
    expect(lastError(useApp.getState())).toBe("disk full");
    expect(toastTexts(useApp.getState(), "success")).toEqual([]);
  });

  it("goes back to the deck as it was when the deck file cannot be read either", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "outro" });
    const backend = held("delete_slides", {
      load_deck: () => {
        throw "gone";
      },
    });
    const done = useApp.getState().deleteSlides(["intro"]);
    await backend.reject("disk full");
    await done;
    expect(useApp.getState().deck).toEqual(DECK);
    expect(lastError(useApp.getState())).toBe("disk full");
  });

  it.each([
    ["hides", "set_slides_hidden", { hidden: true }, (deck: Deck) => answer(deck)],
    ["locks", "set_slides_locked", { locked: true }, (deck: Deck) => deck],
  ] as const)(
    "%s a slide at once, and takes it back when the deck file refused",
    async (_, command, marks, answered) => {
      const useApp = await freshStore();
      useApp.setState({ deck: DECK, selected: "intro" });
      const change = () =>
        "hidden" in marks
          ? useApp.getState().setSlidesHidden(["#2"], true)
          : useApp.getState().setSlidesLocked(["#2"], true);
      const slide = () => useApp.getState().deck!.slides[1]!;

      const first = held(command);
      const done = change();
      expect(slide()).toMatchObject(marks);
      // The slides that did not change are the objects they were.
      expect(useApp.getState().deck!.slides[0]).toBe(DECK.slides[0]);
      await first.resolve(answered(marked("#2", marks)));
      await done;
      expect(slide()).toMatchObject(marks);
      expect(calls("deck_history")).toHaveLength(1);

      useApp.setState({ deck: DECK });
      const second = held(command, { load_deck: () => DECK });
      const failed = change();
      expect(slide()).toMatchObject(marks);
      await second.reject("disk full");
      await failed;
      expect(slide()).toMatchObject({ hidden: false, locked: false });
      expect(lastError(useApp.getState())).toBe("disk full");
    },
  );

  it("keeps a deleted slide out of a deck that arrives before the deletion was made", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "outro" });
    const backend = held("delete_slides");
    const done = useApp.getState().deleteSlides(["intro"]);
    // A slide edit saved before it, or the deck file read again: the file still has the slide.
    useApp.getState().setDeck(deckFor(DECK_HTML, "2"));
    expect(ids(useApp)).toEqual(["#2", "outro"]);
    expect(useApp.getState().deck!.slides[0]!.hash).toBe("#2-2");
    await backend.resolve(answer({ ...deckFor(DECK_HTML, "2"), slides: deckFor(DECK_HTML, "2").slides.slice(1) }));
    await done;
    // Once made, nothing is held back from the decks that follow.
    useApp.getState().setDeck(deckFor(DECK_HTML, "3"));
    expect(ids(useApp)).toEqual(["intro", "#2", "outro"]);
  });

  it("asks the deck's history once for a move, when the deck file has it", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, selected: "intro" });
    const moved = { ...DECK, slides: [DECK.slides[1]!, DECK.slides[0]!, DECK.slides[2]!] };
    const backend = held("reorder_slides");
    const done = useApp.getState().moveSlides(1);
    expect(ids(useApp)).toEqual(["#2", "intro", "outro"]);
    expect(calls("deck_history")).toEqual([]);
    await backend.resolve(answer(moved));
    await done;
    expect(calls("deck_history")).toHaveLength(1);
  });
});
