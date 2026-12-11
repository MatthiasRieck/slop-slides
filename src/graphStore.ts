import { create } from "zustand";

import { api, type CommitGraph, errorMessage, type GraphCommit } from "./lib/api";
import { useApp } from "./store";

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

/** Whether two readings of a commit say the same; what git gives of one is all plain data. */
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/**
 * `next` with what it has in common with `before` taken from there: the commits that are the
 * same are the same objects, and a graph that did not change at all is `before` itself. The
 * graph is read again with every change to the deck and is almost always what it was, and this
 * way neither its drawing nor its rows are made anew then.
 */
export function keepingCommits(before: CommitGraph | null, next: CommitGraph): CommitGraph {
  if (!before) return next;
  const known = new Map<string, GraphCommit>(before.commits.map((commit) => [commit.hash, commit]));
  const commits = next.commits.map((commit) => {
    const was = known.get(commit.hash);
    return was && same(was, commit) ? was : commit;
  });
  const unchanged =
    before.uncommitted === next.uncommitted &&
    before.hasMore === next.hasMore &&
    before.commits.length === commits.length &&
    commits.every((commit, at) => commit === before.commits[at]);
  return unchanged ? before : { ...next, commits };
}

export const useGraph = create<GraphState>((set, get) => ({
  graph: null,
  deck: null,
  loading: false,
  error: null,

  refresh: async (deck) => {
    // Asked for by something that took a while (a switch of branch), with another deck open by
    // now: its commits are not wanted any more, and must not take the place of the open deck's.
    if (useApp.getState().deck?.id !== deck) return;
    const ticket = ++lastRefresh;
    // Another deck's commits are not this one's, not even while its own are read.
    if (get().deck !== deck) set({ deck, graph: null, error: null });
    set({ loading: true });
    try {
      const graph = await api.commitHistory(deck);
      if (ticket === lastRefresh) set({ graph: keepingCommits(get().graph, graph), loading: false, error: null });
    } catch (error) {
      // The graph says so, with a way to try again.
      if (ticket === lastRefresh) set({ loading: false, error: errorMessage(error) });
    }
  },
}));
