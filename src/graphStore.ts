import { create } from "zustand";

import { api, type CommitGraph, errorMessage } from "./lib/api";

/** The commit graph of the open deck's repository (see components/changes/GitGraph.tsx). */
interface GraphState {
  /** The commits of `deck`'s repository; null until they have been read. */
  graph: CommitGraph | null;
  deck: string | null;
  /** The commits of `deck` are being read. */
  loading: boolean;
  /** Why the commits of `deck` could not be read, when the last reading failed. */
  error: string | null;
  /** Reads the commits of `deck`'s repository again. */
  refresh: (deck: string) => Promise<void>;
}

/** Only the last refresh counts: an earlier one can come back after it. */
let lastRefresh = 0;

export const useGraph = create<GraphState>((set, get) => ({
  graph: null,
  deck: null,
  loading: false,
  error: null,

  refresh: async (deck) => {
    const ticket = ++lastRefresh;
    // Another deck's commits are not this one's, not even while its own are read.
    if (get().deck !== deck) set({ deck, graph: null, error: null });
    set({ loading: true });
    try {
      const graph = await api.commitHistory(deck);
      if (ticket === lastRefresh) set({ graph, loading: false, error: null });
    } catch (error) {
      // The graph says so, with a way to try again.
      if (ticket === lastRefresh) set({ loading: false, error: errorMessage(error) });
    }
  },
}));
