import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { keepingCommits, useGraph } from "./graphStore";
import type { CommitGraph } from "./lib/api";
import { useApp } from "./store";
import { DECK_HTML, deckFor } from "./test/fixtures";

const DECK = "/decks/talk/deck.html";
const graph = (subject: string): CommitGraph => ({
  commits: [
    { hash: "a".repeat(40), shortHash: "aaaaaaa", parents: [], author: "Ada", date: 1, subject, refs: [], head: true },
  ],
  uncommitted: false,
  hasMore: false,
});

/** Opens the deck `id`: the commits are read for the open deck only. */
const open = (id: string) => useApp.setState({ deck: { ...deckFor(DECK_HTML), id } });

beforeEach(() => {
  vi.mocked(invoke).mockReset();
  open(DECK);
  useGraph.setState({ graph: null, deck: null, loading: false, error: null });
});

describe("the commit graph's store", () => {
  it("reads the commits of a deck", async () => {
    vi.mocked(invoke).mockResolvedValue(graph("First"));
    const reading = useGraph.getState().refresh(DECK);
    expect(useGraph.getState()).toMatchObject({ deck: DECK, loading: true, graph: null });
    await reading;
    expect(invoke).toHaveBeenCalledWith("commit_history", { id: DECK, limit: undefined });
    expect(useGraph.getState()).toMatchObject({ loading: false, error: null, graph: graph("First") });
  });

  it("keeps what it read while it reads again, and drops it for another deck", async () => {
    vi.mocked(invoke).mockResolvedValue(graph("First"));
    await useGraph.getState().refresh(DECK);
    const again = useGraph.getState().refresh(DECK);
    expect(useGraph.getState().graph).toEqual(graph("First"));
    await again;
    open("/decks/other/deck.html");
    const other = useGraph.getState().refresh("/decks/other/deck.html");
    expect(useGraph.getState()).toMatchObject({ deck: "/decks/other/deck.html", graph: null });
    await other;
  });

  it("says why the commits could not be read, and reads them on the next try", async () => {
    vi.mocked(invoke).mockRejectedValueOnce("Could not read the commits.");
    await useGraph.getState().refresh(DECK);
    expect(useGraph.getState()).toMatchObject({ loading: false, error: "Could not read the commits.", graph: null });
    vi.mocked(invoke).mockResolvedValue(graph("First"));
    await useGraph.getState().refresh(DECK);
    expect(useGraph.getState()).toMatchObject({ error: null, graph: graph("First") });
  });

  it("goes by the last reading asked for, whichever comes back last", async () => {
    let first!: (value: CommitGraph) => void;
    vi.mocked(invoke).mockReturnValueOnce(new Promise((resolve) => (first = resolve)));
    vi.mocked(invoke).mockResolvedValueOnce(graph("Second"));
    const early = useGraph.getState().refresh(DECK);
    await useGraph.getState().refresh(DECK);
    first(graph("First"));
    await early;
    expect(useGraph.getState().graph).toEqual(graph("Second"));
    expect(useGraph.getState().loading).toBe(false);
  });

  it("does not read the commits of a deck that is not the open one", async () => {
    vi.mocked(invoke).mockResolvedValue(graph("First"));
    await useGraph.getState().refresh(DECK);
    vi.mocked(invoke).mockClear();
    // Asked for late, by something started for a deck that was open then.
    await useGraph.getState().refresh("/decks/other/deck.html");
    expect(invoke).not.toHaveBeenCalled();
    expect(useGraph.getState()).toMatchObject({ deck: DECK, graph: graph("First"), loading: false });
  });

  it("keeps the graph it has when the commits read again are the same", async () => {
    vi.mocked(invoke).mockImplementation(async () => graph("First"));
    await useGraph.getState().refresh(DECK);
    const first = useGraph.getState().graph!;
    await useGraph.getState().refresh(DECK);
    expect(useGraph.getState().graph).toBe(first);
  });

  it("keeps the commits that did not change when others did", () => {
    const [old] = graph("First").commits;
    const before: CommitGraph = {
      commits: [{ ...old!, refs: [{ kind: "head", name: "main" }] }],
      uncommitted: false,
      hasMore: false,
    };
    const added = { ...old!, hash: "b".repeat(40), parents: [old!.hash], subject: "Second" };
    const next = keepingCommits(before, { ...before, commits: [added, structuredClone(before.commits[0]!)] });
    expect(next).not.toBe(before);
    expect(next.commits[0]).toBe(added);
    expect(next.commits[1]).toBe(before.commits[0]);
    // A commit that something else points at now is another row.
    const moved = keepingCommits(before, { ...before, commits: [{ ...before.commits[0]!, refs: [], head: false }] });
    expect(moved.commits[0]).not.toBe(before.commits[0]);
    // And what is not committed is part of the graph.
    const dirty = keepingCommits(before, { ...structuredClone(before), uncommitted: true });
    expect(dirty).not.toBe(before);
    expect(dirty.uncommitted).toBe(true);
    expect(dirty.commits[0]).toBe(before.commits[0]);
    expect(keepingCommits(null, before)).toBe(before);
  });
});
