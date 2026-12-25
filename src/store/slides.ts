import { api, type Deck, type RailEdit, type Slide } from "../lib/api";
import { applyOrder, railItems, stepRows, withoutSlides, withSlidesMarked } from "../lib/sections";
import { shareDeck } from "../lib/share";
import { DEFAULT_SIZE, parseSize, toPixels } from "../lib/slideSize";
import { loadJson, saveJson } from "../lib/storage";
import { plural } from "../lib/utils";
import { promptAgent } from "./composer";
import { queueEdit } from "./editQueue";
import { showErrorIn, showInfoIn, showSuccessIn } from "./errors";
import { refreshHistory, undoNewest } from "./history";
import { pastedLookPrompt } from "./prompts";
import type { AppState, AppStore, Slice } from "./types";
import type { ToastAction } from "./ui";

/** The open deck, the slide selected in it, and the slide rail's picks and changes to the slides. */
export interface SlidesSlice {
  deck: Deck | null;
  /** Id of the selected slide. */
  selected: string | null;
  /** Bumped whenever the user picks a slide, so views can reveal it even if unchanged. */
  revealRev: number;
  /** The slides picked in the rail when there are several; empty when it is just `selected`. */
  railSelected: string[];
  /**
   * The rail's folded sections, each named by its first slide's id, which moves with the section.
   * Remembered per deck between launches (see `railStateOf`).
   */
  collapsedSections: string[];
  /** Bumped to play the animations of the slide on the stage again (see `replaySlide`). */
  replayRev: number;

  /**
   * Shows `deck` as the open deck's new state. What did not change in it stays the very objects
   * it was (see `shareDeck`), and a deck that changed nothing leaves the store untouched.
   */
  setDeck: (deck: Deck) => void;
  select: (slide: string | null) => void;
  /** The slide highlighted for a moment, for the user to see which one is meant. */
  flashed: string | null;
  /** Selects a slide and highlights it for a moment. */
  showSlide: (slide: string) => void;
  /** Puts another of the slides the stage shows side by side (see `stageSlides`) to work on, keeping the picks. */
  activateSlide: (slide: string) => void;
  /**
   * Goes `delta` slides on from the selected one. While a search lists only the slides it found,
   * those are the ones it steps through, as they are the ones the rail shows.
   */
  selectRelative: (delta: number) => void;
  /** Goes to the first or the last slide (of those a search found, while one is on). */
  selectEdge: (edge: "first" | "last") => void;
  /** Picks every slide the rail lists, keeping the selected one on the stage. */
  selectAllSlides: () => void;
  /** Picks `slides` in the rail, with the first of them on the stage unless one of them already is. */
  pickSlides: (slides: string[]) => void;
  /**
   * A click on a slide in the rail with a modifier: `toggle` (⌘) adds or removes the slide,
   * `range` (⇧) picks everything from the selected slide to it, which stays on the stage.
   */
  extendRailSelection: (slide: string, how: "toggle" | "range") => void;
  /** Back to just the selected slide. */
  clearRailSelection: () => void;
  /** Folds the rail's section that starts with slide `first` to its header, or opens it again. */
  toggleSection: (first: string, collapsed?: boolean) => void;
  /** Folds every section whose first slide is in `firsts`, or opens all of them (and any other). */
  setSectionsCollapsed: (firsts: string[], collapsed: boolean) => void;
  /** Adds a blank slide after `after` (the selected one unless given) and selects it. */
  addSlide: (after?: string | null) => Promise<void>;
  /**
   * Deletes `slides`, leaving locked ones alone, and selects a slide next to them if need be.
   * They go from the rail right away, and come back should the deck file refuse the change.
   * Says how many went, with a way to take it back; `verb` is what happened to them ("Deleted").
   */
  deleteSlides: (slides: string[], verb?: string) => Promise<void>;
  /** Starts a section named "New section" at `slide`; resolves to its index, null when it failed. */
  startSection: (slide: string) => Promise<number | null>;
  renameSection: (index: number, title: string) => Promise<void>;
  /** Takes section `index` out of the rail, leaving its slides where they are; it can be taken back. */
  removeSection: (index: number) => Promise<void>;
  /** Runs a change to the deck file as one the slide list can undo; null when it failed. */
  editRail: (change: (id: string) => Promise<RailEdit>) => Promise<RailEdit | null>;
  /** Hides or shows `slides`, as one change, which shows right away. */
  setSlidesHidden: (slides: string[], hidden: boolean) => Promise<void>;
  /** Locks or unlocks `slides`, as one change, which shows right away. */
  setSlidesLocked: (slides: string[], locked: boolean) => Promise<void>;
  /** Copies `slides`, each right after itself, and selects the copies. */
  duplicateSlides: (slides: string[]) => Promise<void>;
  /** Puts the rail's rows (see `sectionKey`) into `order`, showing it right away. */
  reorderRail: (order: string[]) => Promise<void>;
  /** Moves the picked slides one rail row up (-1) or down (1), section markers included. */
  moveSlides: (delta: -1 | 1) => Promise<void>;
  /**
   * Puts the picked slides (see `railSelection`) on the system clipboard, in deck order, to paste
   * into this deck or another one, and says how many. Resolves to whether they were copied.
   */
  copySlides: () => Promise<boolean>;
  /**
   * Puts a screenshot of slide `slide` (the one on the stage when not given) on the system
   * clipboard, as a picture for any app, and says so. Resolves to whether it did.
   */
  copySlideScreenshot: (slide?: string) => Promise<boolean>;
  /** Copies the picked slides, then deletes those of them that are not locked. */
  cutSlides: () => Promise<void>;
  /**
   * Inserts the slides on the system clipboard (copied here or in another window) after the
   * selected one, in their order, and picks them. Their images come along, and from another deck
   * its styles for them (see `Slide.pasted`): it then says so, as it does when they were made for
   * another slide size, and offers to have the agent check them (see `askPastedLook`). They go
   * into the deck open now: with another one open by the paste's turn, after the edits before
   * it, nothing is pasted. Resolves to whether slides were pasted.
   */
  pasteSlides: () => Promise<boolean>;
  /**
   * Gives those of `slides` that were pasted with another deck's styles this deck's instead, as
   * one change, leaving locked ones alone. Nothing changes when another deck is open by its turn.
   */
  releasePastedSlides: (slides: string[]) => Promise<void>;
  /**
   * Puts a message in the chat, for the user to send, asking the agent to make those of `slides`
   * that were pasted with another deck's styles look as they did there. With `sourceSize`, the
   * other deck's slide size (see `PastedSlides.sourceSize`), it is about every one of `slides`
   * and asks to lay them out for this deck's size too: with the deck's own rules when they are
   * its only slides and brought no styles, as a deck without slides takes the other deck's rules
   * for its own. Locked slides, and ones that are gone, are left out; nothing is asked when none
   * is left.
   */
  askPastedLook: (slides: string[], sourceSize?: string | null) => void;
  /** Plays the animations of the slide on the stage from their start, turning them on if the stage showed final states. */
  replaySlide: () => void;
}

/** The rail's picks when no deck is open. */
export const NO_RAIL_STATE = { railSelected: [], collapsedSections: [] };

/** Where the folded sections of every deck are remembered, by the deck file's path. */
const COLLAPSED_KEY = "slopslide.collapsedSections";

/** How many decks' folds are remembered; the ones opened longest ago go first. */
const REMEMBERED_DECKS = 50;

const isStrings = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === "string");

/** Every deck's folded sections as remembered, most recently changed last. */
function loadCollapsed(): Record<string, string[]> {
  return loadJson(COLLAPSED_KEY, {}, (saved) =>
    Object.fromEntries(Object.entries(saved as Record<string, unknown>).filter(([, firsts]) => isStrings(firsts))),
  ) as Record<string, string[]>;
}

/** Remembers which sections of deck `id` are folded. Losing it only opens them on the next launch. */
function saveCollapsed(id: string, firsts: string[]) {
  const { [id]: _, ...rest } = loadCollapsed();
  const kept = Object.entries(firsts.length > 0 ? { ...rest, [id]: firsts } : rest).slice(-REMEMBERED_DECKS);
  try {
    saveJson(COLLAPSED_KEY, Object.fromEntries(kept));
  } catch {
    // Only the remembered folds are lost.
  }
}

/** The rail's picks as deck `id` opens: nothing picked, its sections folded as they were left. */
export function railStateOf(id: string) {
  return { railSelected: [], collapsedSections: loadCollapsed()[id] ?? [] };
}

/** The slides the rail lists, in deck order: all of them, or while a search is on only those it found. */
export function listedSlides(state: Pick<AppState, "deck" | "search">): string[] {
  const ids = (state.deck?.slides ?? []).map((s) => s.id);
  const { matches } = state.search;
  if (!matches) return ids;
  const found = new Set(matches.map((m) => m.slide));
  return ids.filter((id) => found.has(id));
}

/** How the deck's history labels the rail's changes that a toast offers to take back (see src-tauri/src/commands/deck.rs). */
const DELETE_SLIDES_LABEL = "Delete slides";
const DELETE_SECTION_LABEL = "Delete section";

/** The Undo of a toast about the change labelled `label`; `what` names it if it can no longer be undone. */
const undoAction = (app: AppStore, label: string, what: string): ToastAction => ({
  label: "Undo",
  run: () => void undoNewest(app, label, what),
});

/** The canvas of a slide size as a deck's meta names it (`8.5x11in`), in pixels: "816×1056"; the name itself when it is none. */
function canvasOf(size: string): string {
  const parsed = parseSize(size);
  if (!parsed) return size;
  const { width, height } = toPixels(parsed);
  return `${width}×${height}`;
}

/** The slides the rail's actions apply to, in deck order. */
export function railSelection(state: Pick<AppState, "deck" | "selected" | "railSelected">): string[] {
  const picked = state.railSelected.length > 0 ? state.railSelected : state.selected ? [state.selected] : [];
  return (state.deck?.slides ?? []).map((s) => s.id).filter((id) => picked.includes(id));
}

/** How many picked slides the stage shows side by side; with more it shows just the selected one. */
export const GRID_MAX = 6;

/**
 * The slides the stage shows, in deck order: the picked ones side by side when there are a few
 * (2 to `GRID_MAX`) and the selected slide is one of them, else just the selected slide.
 */
export function stageSlides(state: Pick<AppState, "deck" | "selected" | "railSelected">): string[] {
  const { selected } = state;
  if (selected === null) return [];
  const picked = railSelection(state);
  return picked.length >= 2 && picked.length <= GRID_MAX && picked.includes(selected) ? picked : [selected];
}

/** The slide shown on the stage, if any. */
export function selectedSlide(state: Pick<AppState, "deck" | "selected">): Slide | undefined {
  return state.deck?.slides.find((s) => s.id === state.selected);
}

/** No slides picked. The same list every time, so that picking none again changes nothing. */
const unpicked = (state: Pick<AppState, "railSelected">) => (state.railSelected.length === 0 ? state.railSelected : []);

/** A change to the open deck that is shown before the backend has made it (see `editAhead`). */
type Prediction = { deck: string; predict: (deck: Deck) => Deck };

/**
 * The changes shown ahead, oldest first. Until the backend has answered one, every deck it sends
 * (a slide edit saved before it, the deck file read again) still lacks it, so each is shown with
 * these applied: a deleted slide does not come back for a moment.
 */
const ahead: Prediction[] = [];

/** Shows the deck the backend sent, with the changes shown ahead of it; see `putDeck`. */
function showDeck(app: AppStore, incoming: Deck): boolean {
  return putDeck(
    app,
    ahead.reduce((deck, shown) => (shown.deck === deck.id ? shown.predict(deck) : deck), incoming),
  );
}

/**
 * Makes `next` the open deck, keeping what did not change as the objects they were, the
 * selection on a slide that is still there and the picks that are. Resolves to whether anything
 * changed: a deck that is the one shown already does not touch the store.
 */
function putDeck(app: AppStore, next: Deck): boolean {
  const { deck: before, selected, railSelected } = app.getState();
  const deck = shareDeck(before, next);
  if (deck === before) return false;
  if (deck.slides === before?.slides) {
    app.setState({ deck });
    return true;
  }
  const ids = new Set(deck.slides.map((s) => s.id));
  app.setState({
    deck,
    selected: selected !== null && ids.has(selected) ? selected : (deck.slides[0]?.id ?? null),
    railSelected: railSelected.every((id) => ids.has(id)) ? railSelected : railSelected.filter((id) => ids.has(id)),
  });
  return true;
}

/**
 * Shows a change to the open deck right away, as `predict` says the deck will be, then makes it
 * after the edits queued before it and shows the deck the backend answers with (`deckOf` its
 * answer). One that fails is reported and the deck read from its file again, which takes what
 * was shown ahead back. Resolves to the backend's answer, null when it failed. The deck's
 * history is asked once, when the change is made: what was shown ahead is not in it yet.
 */
function editAhead<T>(
  app: AppStore,
  predict: (deck: Deck) => Deck,
  change: (id: string) => Promise<T>,
  deckOf: (answer: T) => Deck,
): Promise<T | null> {
  const { deck } = app.getState();
  if (!deck) return Promise.resolve(null);
  const shown: Prediction = { deck: deck.id, predict };
  putDeck(app, predict(deck));
  ahead.push(shown);
  const open = () => app.getState().deck?.id === deck.id;
  return queueEdit(async () => {
    try {
      const answer = await change(deck.id);
      ahead.splice(ahead.indexOf(shown), 1);
      if (open()) {
        showDeck(app, deckOf(answer));
        void refreshHistory(app);
      }
      return answer;
    } catch (error) {
      ahead.splice(ahead.indexOf(shown), 1);
      showErrorIn(app, error);
      if (!open()) return null;
      // What was shown ahead did not happen: back to the deck as its file has it, or, should
      // that not be readable either, as it was before the change.
      const saved = await api.loadDeck(deck.id).catch(() => deck);
      if (open()) showDeck(app, saved);
      return null;
    }
  });
}

/**
 * Queues a rail change after the edits before it and shows its deck; one that answers null did
 * nothing. The change is one more in the deck's history even when it leaves the slides as the app
 * has them, so the history is asked. Resolves to its answer, null also when it failed.
 */
export function editRail<T extends RailEdit>(
  app: AppStore,
  change: (id: string) => Promise<T | null>,
): Promise<T | null> {
  return queueEdit(async () => {
    const { deck } = app.getState();
    if (!deck) return null;
    try {
      const edit = await change(deck.id);
      if (!edit || app.getState().deck?.id !== deck.id) return edit;
      showDeck(app, edit.deck);
      void refreshHistory(app);
      return edit;
    } catch (error) {
      showErrorIn(app, error);
      return null;
    }
  });
}

/**
 * `change` as a rail change of the deck open now and of no other. Opening a deck does not wait
 * for the edits queued, so another one may be open by the change's turn: it does nothing then,
 * as what it names (slides, the place to put them) is this deck's.
 */
function inOpenDeck<T>(app: AppStore, change: (id: string) => Promise<T | null>): (id: string) => Promise<T | null> {
  const asked = app.getState().deck?.id;
  return (id) => (id === asked ? change(id) : Promise.resolve(null));
}

/** How long a slide shown to the user stays highlighted. */
export const FLASH_MS = 2000;
/** What ends the highlight on now. */
let flashing: ReturnType<typeof setTimeout> | undefined;

export const createSlidesSlice: Slice<SlidesSlice> = (set, get, app) => ({
  deck: null,
  selected: null,
  revealRev: 0,
  flashed: null,
  railSelected: [],
  collapsedSections: [],
  replayRev: 0,

  setDeck: (deck) => {
    // Only a deck that changed can have a history that did.
    if (showDeck(app, deck)) void refreshHistory(app);
  },

  showSlide: (slide) => {
    get().select(slide);
    set({ flashed: slide });
    clearTimeout(flashing);
    flashing = setTimeout(() => set({ flashed: null }), FLASH_MS);
  },

  select: (slide) =>
    set((s) => ({ preview: null, selected: slide, railSelected: unpicked(s), revealRev: s.revealRev + 1 })),

  activateSlide: (slide) => set((s) => ({ preview: null, selected: slide, revealRev: s.revealRev + 1 })),

  selectRelative: (delta) => {
    const { deck, selected } = get();
    if (!deck || deck.slides.length === 0) return;
    const all = deck.slides.map((s) => s.id);
    const listed = listedSlides(get());
    // A search that found nothing lists no slide to step through; the keys then go through them all.
    const ids = listed.length > 0 ? listed : all;
    const at = ids.indexOf(selected ?? "");
    let next = ids[Math.min(ids.length - 1, Math.max(0, at + delta))];
    // The slide shown is not one of those listed: on to the nearest listed one that way, if any.
    if (at < 0) {
      const here = all.indexOf(selected ?? "");
      next = delta > 0 ? ids.find((id) => all.indexOf(id) > here) : ids.findLast((id) => all.indexOf(id) < here);
      if (next === undefined) return;
    }
    set((s) => ({ preview: null, selected: next ?? null, railSelected: unpicked(s), revealRev: s.revealRev + 1 }));
  },

  selectEdge: (edge) => {
    const listed = listedSlides(get());
    const ids = listed.length > 0 ? listed : (get().deck?.slides ?? []).map((s) => s.id);
    const slide = edge === "first" ? ids[0] : ids.at(-1);
    if (slide !== undefined) get().select(slide);
  },

  selectAllSlides: () => get().pickSlides(listedSlides(get())),

  pickSlides: (slides) => {
    if (slides.length === 0) return;
    set((s) => {
      const selected = s.selected && slides.includes(s.selected) ? s.selected : slides[0]!;
      return {
        preview: null,
        selected,
        railSelected: slides.length > 1 ? slides : [],
        revealRev: selected === s.selected ? s.revealRev : s.revealRev + 1,
      };
    });
  },

  extendRailSelection: (slide, how) => {
    const { deck, selected, search } = get();
    if (!deck) return;
    const picked = railSelection(get());
    if (how === "range") {
      const ids = deck.slides.map((s) => s.id);
      const [from, to] = [ids.indexOf(selected ?? slide), ids.indexOf(slide)].sort((a, b) => a - b) as [number, number];
      // A search only shows some slides; those are the ones to pick.
      const shown = search.matches && new Set(search.matches.map((m) => m.slide));
      const range = ids.slice(from, to + 1).filter((id) => !shown || shown.has(id));
      set({ railSelected: range.length > 1 ? range : [] });
    } else if (!picked.includes(slide)) {
      set((s) => ({ preview: null, railSelected: [...picked, slide], selected: slide, revealRev: s.revealRev + 1 }));
    } else if (picked.length > 1) {
      const rest = picked.filter((id) => id !== slide);
      set((s) => ({
        railSelected: rest.length > 1 ? rest : [],
        selected: rest.includes(s.selected ?? "") ? s.selected : (rest.at(-1) ?? null),
      }));
    }
  },

  clearRailSelection: () => set({ railSelected: [] }),

  toggleSection: (first, collapsed) => {
    const { deck, collapsedSections } = get();
    const now = collapsedSections.includes(first);
    if ((collapsed ?? !now) === now) return;
    const next = now ? collapsedSections.filter((id) => id !== first) : [...collapsedSections, first];
    set({ collapsedSections: next });
    if (deck) saveCollapsed(deck.id, next);
  },

  setSectionsCollapsed: (firsts, collapsed) => {
    const { deck, collapsedSections } = get();
    const next = collapsed ? [...new Set([...collapsedSections, ...firsts])] : [];
    if (next.length === collapsedSections.length) return;
    set({ collapsedSections: next });
    if (deck) saveCollapsed(deck.id, next);
  },

  editRail: (change) => editRail(app, change),

  addSlide: async (after) => {
    const { deck } = get();
    if (!deck) return;
    try {
      const created = await api.addSlide(deck.id, after === undefined ? get().selected : after);
      if (get().deck?.id !== deck.id) return;
      get().setDeck(created.deck);
      get().select(created.slide);
    } catch (error) {
      showErrorIn(app, error);
    }
  },

  deleteSlides: async (slides, verb = "Deleted") => {
    const { deck, selected } = get();
    const doomed = new Set(deck?.slides.filter((s) => slides.includes(s.id) && !s.locked).map((s) => s.id));
    if (!deck || doomed.size === 0) return;
    // The slide on the stage goes: on to the next one that stays, else the one before it.
    const leaving = selected !== null && doomed.has(selected);
    const here = deck.slides.findIndex((s) => s.id === selected);
    const left = (s: Slide) => !doomed.has(s.id);
    const neighbor = deck.slides.slice(here + 1).find(left) ?? deck.slides.slice(0, here).findLast(left);
    if (leaving) get().select(neighbor?.id ?? null);
    set((s) => ({ railSelected: unpicked(s) }));
    const edit = await editAhead(
      app,
      (shown) => withoutSlides(shown, doomed),
      (id) => api.deleteSlides(id, [...doomed]),
      (answer) => answer.deck,
    );
    if (!edit) {
      // The slides are back: so is the one that was on the stage, unless the user went on since.
      if (leaving && get().selected === (neighbor?.id ?? null) && get().deck?.slides.some((s) => s.id === selected)) {
        get().select(selected);
      }
      return;
    }
    // The deck file drops the slides' review marks with them; forget them here too.
    for (const slide of doomed) get().clearSketch(slide);
    const text = `${verb} ${plural(doomed.size, "slide")}`;
    showSuccessIn(app, text, undoAction(app, DELETE_SLIDES_LABEL, "delete"));
  },

  startSection: async (slide) => {
    const { deck } = get();
    const before = deck?.slides.findIndex((s) => s.id === slide) ?? -1;
    if (!deck || before < 0) return null;
    try {
      const next = await api.addSection(deck.id, slide, "New section");
      if (get().deck?.id !== deck.id) return null;
      get().setDeck(next);
      return next.sections.filter((s) => s.before === before).at(-1)?.index ?? null;
    } catch (error) {
      showErrorIn(app, error);
      return null;
    }
  },

  renameSection: async (index, title) => {
    const { deck } = get();
    if (!deck) return;
    try {
      const next = await api.renameSection(deck.id, index, title);
      if (get().deck?.id === deck.id) get().setDeck(next);
    } catch (error) {
      showErrorIn(app, error);
    }
  },

  removeSection: async (index) => {
    const { deck } = get();
    const section = deck?.sections.find((s) => s.index === index);
    if (!deck || !section) return;
    try {
      const next = await api.deleteSection(deck.id, index);
      if (get().deck?.id !== deck.id) return;
      get().setDeck(next);
      const name = section.title ? `the section “${section.title}”` : "the section";
      showSuccessIn(app, `Removed ${name}; its slides stay`, undoAction(app, DELETE_SECTION_LABEL, "removal"));
    } catch (error) {
      showErrorIn(app, error);
    }
  },

  setSlidesHidden: async (slides, hidden) => {
    if (slides.length === 0) return;
    await editAhead(
      app,
      (shown) => withSlidesMarked(shown, slides, { hidden }),
      (id) => api.setSlidesHidden(id, slides, hidden),
      (answer) => answer.deck,
    );
  },

  setSlidesLocked: async (slides, locked) => {
    if (slides.length === 0) return;
    await editAhead(
      app,
      (shown) => withSlidesMarked(shown, slides, { locked }),
      (id) => api.setSlidesLocked(id, slides, locked),
      (answer) => answer,
    );
  },

  duplicateSlides: async (slides) => {
    if (slides.length === 0) return;
    const edit = await editRail(app, (id) => api.duplicateSlides(id, slides));
    if (!edit) return;
    get().select(edit.created.at(-1) ?? null);
    if (edit.created.length > 1) set({ railSelected: edit.created });
  },

  reorderRail: async (order) => {
    const rows = new Set(order);
    // An order only says where the rows it names go: a deck with other rows is left as it is.
    const complete = (shown: Deck) => {
      const items = railItems(shown);
      return items.length === rows.size && items.every((item) => rows.has(item.key));
    };
    await editAhead(
      app,
      (shown) => (complete(shown) ? applyOrder(shown, order) : shown),
      (id) => api.reorderSlides(id, order),
      (answer) => answer.deck,
    );
  },

  moveSlides: async (delta) => {
    const { deck, search } = get();
    if (!deck || search.matches) return;
    const keys = railItems(deck).map((item) => item.key);
    const order = stepRows(keys, railSelection(get()), delta);
    if (order.some((key, i) => key !== keys[i])) await get().reorderRail(order);
  },

  copySlides: async () => {
    const { deck } = get();
    const slides = railSelection(get());
    if (!deck || slides.length === 0) return false;
    try {
      await api.copySlides(deck.id, slides);
      showSuccessIn(app, `${plural(slides.length, "slide")} copied`);
      return true;
    } catch (error) {
      showErrorIn(app, error);
      return false;
    }
  },

  copySlideScreenshot: async (slide) => {
    const { deck, selected } = get();
    const id = slide ?? selected;
    if (!deck || !id) return false;
    try {
      await api.copySlideScreenshot(deck.id, id);
      showSuccessIn(app, "Screenshot copied");
      return true;
    } catch (error) {
      showErrorIn(app, error, "Could not copy the screenshot: ");
      return false;
    }
  },

  cutSlides: async () => {
    const { deck } = get();
    const picked = railSelection(get());
    const free = (deck?.slides ?? []).filter((s) => picked.includes(s.id) && !s.locked).map((s) => s.id);
    if (!deck || free.length === 0) return;
    try {
      // Only what goes is taken along: a locked slide stays, so it is not on the clipboard either.
      await api.copySlides(deck.id, free);
    } catch (error) {
      showErrorIn(app, error);
      return;
    }
    await get().deleteSlides(free, "Cut");
  },

  pasteSlides: async () => {
    // After the slide selected once the edits before it are done: one of them may have made it.
    const pasted = await editRail(
      app,
      inOpenDeck(app, (id) => api.pasteSlides(id, get().selected)),
    );
    if (!pasted) return false;
    const { created, styles, sourceSize } = pasted;
    const into = pasted.deck.id;
    // Another deck was opened meanwhile: the slides went into the one it was asked for.
    if (get().deck?.id !== into) return true;
    get().select(created.at(-1) ?? null);
    if (created.length > 1) set({ railSelected: created });
    // The toast outlives the deck on show: its button is about these slides, so about this deck only.
    const check: ToastAction = {
      label: "Check with the agent",
      run: () => {
        if (get().deck?.id === into) get().askPastedLook(created, sourceSize);
      },
    };
    const slides = plural(created.length, "slide");
    if (styles) {
      showSuccessIn(app, `Pasted ${slides} with ${created.length === 1 ? "its" : "their"} styles`, check);
    } else if (sourceSize) {
      showInfoIn(app, `Pasted ${slides} made for ${canvasOf(sourceSize)}`, check);
    }
    return true;
  },

  releasePastedSlides: async (slides) => {
    const free = (get().deck?.slides ?? []).filter((s) => slides.includes(s.id) && s.pasted && !s.locked);
    if (free.length === 0) return;
    const ids = free.map((s) => s.id);
    await editRail(
      app,
      inOpenDeck(app, (id) => api.releasePastedSlides(id, ids)),
    );
  },

  askPastedLook: (slides, sourceSize = null) => {
    const { deck } = get();
    const scopeOf = (slide: Slide) => slide.pasted || null;
    // A slide that brought no styles is only asked about for its size.
    const asked = (deck?.slides ?? []).filter((s) => slides.includes(s.id) && !s.locked && (scopeOf(s) || sourceSize));
    if (!deck || asked.length === 0) return;
    // The deck's only slides, none with a block of its own: the deck's rules are for them alone
    // (it had no slides, so it may have taken the other deck's rules whole), and theirs to change.
    const whole = asked.length === deck.slides.length && !asked.some(scopeOf);
    // Slides from several decks have a block of styles each: one request for each of them.
    const requests = [...new Set(asked.map(scopeOf))].map((scope) =>
      pastedLookPrompt(
        asked.filter((s) => scopeOf(s) === scope).map((s) => s.id),
        scope,
        { sourceSize, size: deck.size ?? DEFAULT_SIZE, whole },
      ),
    );
    promptAgent(app, requests.join("\n\n"));
  },

  replaySlide: () => {
    if (get().finalState) get().setFinalState(false);
    set((s) => ({ replayRev: s.replayRev + 1 }));
  },
});
