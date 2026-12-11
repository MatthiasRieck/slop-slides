import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useGraph } from "./graphStore";
import type { CommitGraph } from "./lib/api";

const DECK = "/decks/talk/deck.html";
const graph = (subject: string): CommitGraph => ({
  commits: [
    { hash: "a".repeat(40), shortHash: "aaaaaaa", parents: [], author: "Ada", date: 1, subject, refs: [], head: true },
  ],
  uncommitted: false,
  hasMore: false,
});

beforeEach(() => {
  vi.mocked(invoke).mockReset();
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
});
