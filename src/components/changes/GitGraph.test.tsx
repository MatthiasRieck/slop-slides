import { invoke } from "@tauri-apps/api/core";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useChanges } from "../../changesStore";
import { useGraph } from "../../graphStore";
import type { CommitGraph, GraphCommit, GraphRef } from "../../lib/api";
import { useApp } from "../../store";
import { lastError, toastTexts } from "../../store/errors";
import { DECK_HTML, deckFor } from "../../test/fixtures";
import { GitGraph } from "./GitGraph";

const DECK = deckFor(DECK_HTML);
const hash = (name: string) => name.padEnd(40, "0");
const ref = (kind: GraphRef["kind"], name: string): GraphRef => ({ kind, name });

/** A commit named by one letter, with the letters of its parents. */
const commit = (name: string, parents: string, more: Partial<GraphCommit> = {}): GraphCommit => ({
  hash: hash(name),
  shortHash: hash(name).slice(0, 7),
  parents: [...parents].map(hash),
  author: "Ada",
  date: Math.floor(Date.now() / 1000) - 3600,
  subject: `Commit ${name}`,
  refs: [],
  head: false,
  ...more,
});

/** main (d, checked out) merged side (c) in; both come from a. */
const MERGED: CommitGraph = {
  commits: [
    commit("d", "bc", {
      subject: "Merge side",
      head: true,
      refs: [ref("head", "main"), ref("remote", "origin/main"), ref("tag", "v2")],
    }),
    commit("c", "a", { refs: [ref("branch", "side"), ref("remote", "origin/other")] }),
    commit("b", "a"),
    commit("a", ""),
  ],
  uncommitted: false,
  hasMore: false,
};

/** Answers the commits with `graph`, and the other commands with what `more` says. */
function answers(graph: CommitGraph | (() => unknown), more: Record<string, () => unknown> = {}) {
  vi.mocked(invoke).mockImplementation(async (cmd) => {
    if (cmd in more) return more[cmd]!();
    if (cmd === "commit_history") return typeof graph === "function" ? graph() : graph;
    return cmd === "load_deck" ? DECK : null;
  });
}

async function show(graph: CommitGraph | (() => unknown), more: Record<string, () => unknown> = {}) {
  answers(graph, more);
  render(<GitGraph />);
  await act(async () => {});
}

const rows = () => within(screen.getByRole("list", { name: "Commits" })).getAllByRole("listitem");
const row = (subject: string) => rows().find((item) => item.textContent?.includes(subject))!;
const chips = (item: HTMLElement) =>
  [...item.querySelectorAll("[data-ref]")].map((chip) => `${chip.getAttribute("data-ref")} ${chip.textContent}`);
/** The drawing beside the rows. */
const lanes = () => screen.getByTestId("lanes");
const dots = () => [...lanes().querySelectorAll("circle")].map((dot) => dot.getAttribute("data-dot"));
const asked = (command: string) => vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === command);

beforeEach(() => {
  vi.mocked(invoke).mockReset();
  useApp.setState({ deck: DECK, toasts: [] });
  useChanges.setState({ repository: DECK.id, changes: null, deck: null });
  useGraph.setState({ graph: null, deck: null, loading: false, error: null });
});

describe("GitGraph", () => {
  it("lists the commits newest first, each with its subject and hash", async () => {
    await show(MERGED);
    expect(asked("commit_history")).toEqual([["commit_history", { id: DECK.id, limit: undefined }]]);
    expect(rows().map((item) => within(item).getByTestId("subject").textContent)).toEqual([
      "Merge side",
      "Commit c",
      "Commit b",
      "Commit a",
    ]);
    expect(within(row("Commit b")).getByRole("button", { name: "b000000" })).toBeTruthy();
    expect(row("Commit b").textContent).toContain("1h ago");
    expect(row("Commit b").textContent).toContain("Ada");
    // What a narrow sidebar has no room for is in the row's title.
    expect(row("Commit b").title).toContain(`Ada, `);
    expect(row("Commit b").title).toContain(hash("b"));
  });

  it("shows the names at a commit as chips, a local branch with its remote in one", async () => {
    await show(MERGED);
    expect(chips(row("Merge side"))).toEqual(["head main | origin", "tag v2"]);
    expect(chips(row("Commit c"))).toEqual(["branch side", "remote origin/other"]);
    expect(chips(row("Commit a"))).toEqual([]);
    // In the colour of the commit's lane: the branch checked out filled with it, the others outlined.
    const [main, tag] = row("Merge side").querySelectorAll<HTMLElement>("[data-ref]");
    expect(main!.style.backgroundColor).toBe("var(--primary)");
    expect(tag!.style.color).toBe("var(--primary)");
    const side = row("Commit c").querySelector<HTMLElement>("[data-ref]")!;
    expect(side.style.color).toBe("var(--success)");
  });

  it("draws the commit checked out as a ring and its row bold, and mutes a merge's subject", async () => {
    await show({ ...MERGED, commits: [commit("e", "d"), ...MERGED.commits] });
    expect(dots()).toEqual(["commit", "head", "commit", "commit", "commit"]);
    const ring = lanes().querySelector('circle[data-dot="head"]')!;
    expect(ring.getAttribute("fill")).toBe("var(--background)");
    expect(ring.getAttribute("stroke")).toBe("var(--primary)");
    expect(row("Merge side").getAttribute("data-row")).toBe("head");
    const subject = (name: string) => within(row(name)).getByTestId("subject").className;
    expect(subject("Merge side")).toContain("font-semibold");
    expect(subject("Merge side")).toContain("text-muted-foreground");
    expect(subject("Commit e")).not.toContain("font-semibold");
    expect(subject("Commit e")).not.toContain("text-muted-foreground");
  });

  it("draws a line of each branch's colour, curved where the branches part and meet", async () => {
    await show(MERGED);
    const paths = [...lanes().querySelectorAll("path")];
    expect(paths.map((path) => path.getAttribute("stroke"))).toEqual(["var(--primary)", "var(--success)"]);
    // The merge's line to the side branch, and the side branch's back to where it began.
    expect(paths[1]!.getAttribute("d")!.match(/C/g)).toHaveLength(2);
    expect(lanes().getAttribute("height")).toBe(String(4 * 28));
    expect(lanes().getAttribute("width")).toBe(String(10 + 14 + 10));
  });

  it("puts a row for what is not committed above the commits, attached to the commit checked out", async () => {
    await show({ ...MERGED, uncommitted: true });
    expect(rows()[0]!.textContent).toBe("Uncommitted changes");
    expect(rows()).toHaveLength(5);
    expect(dots()).toEqual(["uncommitted", "head", "commit", "commit", "commit"]);
    expect(lanes().querySelector('circle[data-dot="uncommitted"]')!.getAttribute("stroke-dasharray")).toBeTruthy();
    // A line goes from it down to the commit checked out.
    expect(lanes().querySelector("path")!.getAttribute("d")).toMatch(/^M10 14V42/);
  });

  it("shows what is not committed before the first commit too", async () => {
    await show({ commits: [], uncommitted: true, hasMore: false });
    expect(rows().map((item) => item.textContent)).toEqual(["Uncommitted changes"]);
    expect(dots()).toEqual(["uncommitted"]);
  });

  it("says so when the repository has no commit", async () => {
    await show({ commits: [], uncommitted: false, hasMore: false });
    expect(screen.getByText("No commits yet")).toBeTruthy();
    expect(screen.queryByRole("list")).toBeNull();
  });

  it("says that there are more commits than it shows", async () => {
    await show({ ...MERGED, hasMore: true });
    expect(screen.getByText("The newest 4 commits; the repository has more.")).toBeTruthy();
  });

  it("says that it reads the commits until it has them", async () => {
    let done!: (graph: CommitGraph) => void;
    await show(() => new Promise((resolve) => (done = resolve)));
    expect(screen.getByRole("status").textContent).toBe("Reading commits…");
    await act(async () => done(MERGED));
    expect(rows()).toHaveLength(4);
  });

  it("says why the commits could not be read, and reads them again on Retry", async () => {
    let fail = true;
    await show(() => {
      if (fail) throw "Could not read the commits.";
      return MERGED;
    });
    expect(screen.getByRole("alert").textContent).toContain("Could not read the commits.");
    fail = false;
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(rows()).toHaveLength(4);
  });

  it("has nothing to show for a deck outside a repository, and does not ask git", async () => {
    useChanges.setState({ repository: null });
    await show(MERGED);
    expect(screen.getByText("No repository")).toBeTruthy();
    useApp.setState({ deck: null });
    await act(async () => {});
    expect(screen.getByText("No deck open")).toBeTruthy();
    expect(asked("commit_history")).toEqual([]);
  });

  it("copies a commit's hash, in full, on a click on it", async () => {
    const writeText = vi.fn(async (_text: string) => {});
    vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
    try {
      await show(MERGED);
      await act(async () => {
        fireEvent.click(within(row("Commit b")).getByRole("button", { name: "b000000" }));
      });
      expect(writeText).toHaveBeenCalledWith(hash("b"));
      expect(toastTexts(useApp.getState(), "success")).toEqual(["Copied b000000"]);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("does nothing to the repository on a click on a row", async () => {
    await show(MERGED);
    fireEvent.click(row("Commit b"));
    fireEvent.click(within(row("Commit b")).getByTestId("subject"));
    expect(vi.mocked(invoke).mock.calls.map(([cmd]) => cmd)).toEqual(["commit_history"]);
  });

  it("offers to switch to another local branch from its chip, and reads the commits again", async () => {
    await show(MERGED, { deck_changes: () => ({ slides: [], branch: "side", commit: null }), branches: () => [] });
    // Only another local branch is a button: not the one checked out, a remote or a tag.
    expect([...document.querySelectorAll("button[data-ref]")].map((chip) => chip.textContent)).toEqual(["side"]);
    fireEvent.click(screen.getByRole("button", { name: "side" }));
    await act(async () => {
      fireEvent.click(screen.getByRole("menuitem", { name: "Switch to this branch" }));
    });
    await waitFor(() => expect(asked("switch_branch")).toEqual([["switch_branch", { id: DECK.id, name: "side" }]]));
    await waitFor(() => expect(asked("commit_history").length).toBeGreaterThan(1));
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Switched to side"]);
    expect(lastError(useApp.getState())).toBeNull();
  });

  it("reads the commits again when the window gets the focus, and after Git mode found another commit", async () => {
    await show(MERGED);
    expect(asked("commit_history")).toHaveLength(1);
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
    });
    expect(asked("commit_history")).toHaveLength(2);
    const found = { commit: { hash: "eeeeeee", subject: "New" }, branch: "main" };
    await act(async () => {
      useChanges.setState({ deck: DECK.id, changes: found as never });
    });
    expect(asked("commit_history")).toHaveLength(3);
    // The same commit and branch read again is no reason to.
    await act(async () => {
      useChanges.setState({ changes: { ...found } as never });
    });
    expect(asked("commit_history")).toHaveLength(3);
  });

  it("squeezes many branches into a drawing no wider than its cap", async () => {
    const tips = Array.from({ length: 20 }, (_, at) => commit(String.fromCharCode(98 + at), "a"));
    await show({ commits: [...tips, commit("a", "")], uncommitted: false, hasMore: false });
    expect(lanes().getAttribute("width")).toBe("90");
    expect(rows()[0]!.style.paddingLeft).toBe("90px");
  });

  it("renders three hundred commits", async () => {
    const many = Array.from({ length: 300 }, (_, at) =>
      commit("x", "", { hash: `h${at}`, shortHash: `h${at}`, parents: at < 299 ? [`h${at + 1}`] : [], head: at === 0 }),
    );
    await show({ commits: many, uncommitted: false, hasMore: true });
    expect(rows()).toHaveLength(300);
    // One path for the one branch, however long.
    expect(lanes().querySelectorAll("path")).toHaveLength(1);
  });
});
