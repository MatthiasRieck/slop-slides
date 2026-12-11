import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useChanges, visibleRows } from "./changesStore";
import type { DeckChanges, SlideChange, SlideStatus } from "./lib/api";
import { DEFAULT_DIVIDER } from "./lib/compare";
import { useApp } from "./store";
import { lastError, toastTexts } from "./store/errors";
import { DECK_HTML, deckFor } from "./test/fixtures";

const row = (status: SlideStatus, id: string): SlideChange => ({
  key: status === "removed" ? `removed:${id}` : id,
  status,
  id: status === "removed" ? null : id,
  oldId: status === "added" ? null : id,
  details: [],
  moved: false,
  oldNumber: null,
  staged: false,
  moveStaged: false,
});

const changes = (...slides: SlideChange[]): DeckChanges => ({
  tracking: "committed",
  branch: "main",
  detached: false,
  commit: { hash: "abc123", subject: "First" },
  stylesChanged: false,
  oldSize: null,
  slides,
  stylesStaged: false,
  stagedFiles: 0,
  stagedElsewhere: 0,
  hasUnstaged: true,
  files: [],
  attachments: [],
});

const answer = (value: DeckChanges) => vi.mocked(invoke).mockResolvedValue(value);
const DECK = "/decks/talk/deck.html";

beforeEach(() => {
  vi.mocked(invoke).mockReset();
  useApp.setState({ deck: deckFor(DECK_HTML), selected: "intro" });
  useChanges.setState({
    changes: null,
    deck: null,
    picked: null,
    onlyChanges: false,
    divider: DEFAULT_DIVIDER,
    view: "split",
    loading: false,
    error: null,
    branches: null,
  });
  useApp.setState({ toasts: [] });
});

describe("refresh", () => {
  it.each([
    ["the selected slide when it changed", [row("modified", "other"), row("modified", "intro")], "intro"],
    [
      "the first change when the selected slide did not change",
      [row("unchanged", "intro"), row("removed", "gone"), row("added", "new")],
      "removed:gone",
    ],
    ["the selected slide when nothing changed", [row("unchanged", "a"), row("unchanged", "intro")], "intro"],
  ])("starts at %s", async (_, rows, picked) => {
    answer(changes(...rows));
    await useChanges.getState().refresh(DECK);
    expect(useChanges.getState().picked).toBe(picked);
  });

  it("stays on the picked row", async () => {
    answer(changes(row("modified", "a"), row("modified", "b")));
    await useChanges.getState().refresh(DECK);
    useChanges.getState().pick("b");
    await useChanges.getState().refresh(DECK);
    expect(useChanges.getState().picked).toBe("b");
  });

  it("moves on when the picked row is gone", async () => {
    answer(changes(row("modified", "a"), row("modified", "b")));
    await useChanges.getState().refresh(DECK);
    useChanges.getState().pick("b");
    answer(changes(row("modified", "a")));
    await useChanges.getState().refresh(DECK);
    expect(useChanges.getState().picked).toBe("a");
  });

  it("forgets the picked row of another deck", async () => {
    answer(changes(row("unchanged", "a"), row("modified", "b")));
    useChanges.setState({ deck: "/other.html", picked: "a" });
    await useChanges.getState().refresh(DECK);
    expect(useChanges.getState().picked).toBe("b");
  });

  it("ignores an answer that comes back after a newer one", async () => {
    let answerFirst: (value: DeckChanges) => void = () => {};
    vi.mocked(invoke).mockReturnValueOnce(new Promise((resolve) => (answerFirst = resolve as typeof answerFirst)));
    const first = useChanges.getState().refresh(DECK);
    answer(changes(row("added", "new")));
    await useChanges.getState().refresh(DECK);
    answerFirst(changes(row("added", "stale")));
    await first;
    expect(useChanges.getState().changes?.slides[0]?.id).toBe("new");
  });

  it("says what went wrong in the view, which offers to try again, not in a message", async () => {
    vi.mocked(invoke).mockRejectedValue("the deck is gone");
    await useChanges.getState().refresh(DECK);
    expect(useChanges.getState()).toMatchObject({ deck: DECK, error: "the deck is gone", loading: false });
    expect(lastError(useApp.getState())).toBeNull();
    answer(changes(row("modified", "a")));
    await useChanges.getState().refresh(DECK);
    expect(useChanges.getState()).toMatchObject({ error: null, loading: false });
    expect(useChanges.getState().changes?.slides).toHaveLength(1);
  });

  it("keeps what was read when reading it again fails", async () => {
    answer(changes(row("modified", "a")));
    await useChanges.getState().refresh(DECK);
    vi.mocked(invoke).mockRejectedValue("git is busy");
    await useChanges.getState().refresh(DECK);
    expect(useChanges.getState().error).toBe("git is busy");
    expect(useChanges.getState().changes?.slides).toHaveLength(1);
  });

  it("is loading until the answer is there, and shows nothing of another deck meanwhile", async () => {
    answer(changes(row("modified", "a")));
    await useChanges.getState().refresh("/decks/other/deck.html");
    let finish!: (value: DeckChanges) => void;
    vi.mocked(invoke).mockReturnValue(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    const reading = useChanges.getState().refresh(DECK);
    expect(useChanges.getState()).toMatchObject({ deck: DECK, changes: null, picked: null, loading: true });
    finish(changes(row("modified", "b")));
    await reading;
    expect(useChanges.getState()).toMatchObject({ loading: false, picked: "b" });
  });
});

describe("the list", () => {
  beforeEach(async () => {
    answer(changes(row("modified", "a"), row("unchanged", "outro"), row("removed", "gone"), row("added", "b")));
    await useChanges.getState().refresh(DECK);
  });

  it("selects the slide picked, but a removed one has no slide to select", () => {
    useChanges.getState().pick("outro");
    expect(useApp.getState().selected).toBe("outro");
    useChanges.getState().pick("removed:gone");
    expect(useChanges.getState().picked).toBe("removed:gone");
    expect(useApp.getState().selected).toBe("outro");
  });

  it("steps through the rows and stops at the ends", () => {
    useChanges.getState().step(-1);
    expect(useChanges.getState().picked).toBe("a");
    useChanges.getState().step(1);
    useChanges.getState().step(1);
    expect(useChanges.getState().picked).toBe("removed:gone");
    useChanges.getState().step(1);
    useChanges.getState().step(1);
    expect(useChanges.getState().picked).toBe("b");
  });

  it("can leave the unchanged slides out, also when stepping", () => {
    useChanges.getState().setOnlyChanges(true);
    expect(visibleRows(useChanges.getState()).map((r) => r.key)).toEqual(["a", "removed:gone", "b"]);
    useChanges.getState().step(1);
    expect(useChanges.getState().picked).toBe("removed:gone");
  });

  it("moves off a row that gets left out", () => {
    useChanges.getState().pick("outro");
    useChanges.getState().setOnlyChanges(true);
    expect(useChanges.getState().picked).toBe("a");
  });
});

describe("checkRepository", () => {
  const OTHER = "/talks/other/deck.html";
  const found = (value: Promise<boolean>) => vi.mocked(invoke).mockReturnValue(value);

  it("remembers a deck in a repository, and forgets it when that is gone", async () => {
    useChanges.setState({ repositoryChecked: null });
    let answer!: (found: boolean) => void;
    found(new Promise((resolve) => (answer = resolve)));
    const checking = useChanges.getState().checkRepository(DECK);
    expect(useChanges.getState().repositoryChecked, "nothing is known until git answers").toBeNull();
    answer(true);
    await checking;
    expect(useChanges.getState().repository).toBe(DECK);
    expect(useChanges.getState().repositoryChecked).toBe(DECK);
    found(Promise.resolve(false));
    await useChanges.getState().checkRepository(DECK);
    expect(useChanges.getState().repository).toBeNull();
    expect(useChanges.getState().repositoryChecked, "found in none is an answer too").toBe(DECK);
  });

  it("counts a failed check as no repository, without an error", async () => {
    useApp.setState({ toasts: [] });
    useChanges.setState({ repository: DECK });
    found(Promise.reject("the deck is gone"));
    await useChanges.getState().checkRepository(DECK);
    expect(useChanges.getState().repository).toBeNull();
    expect(lastError(useApp.getState())).toBeNull();
  });

  it("ignores an answer about a deck that is no longer open", async () => {
    useChanges.setState({ repository: DECK });
    found(Promise.resolve(false));
    await useChanges.getState().checkRepository(OTHER);
    expect(useChanges.getState().repository).toBe(DECK);
  });
});

describe("changing the repository", () => {
  const STYLES = { kind: "styles" } as const;
  const called = () => vi.mocked(invoke).mock.calls.map(([cmd]) => cmd);

  it("reads the changes again after staging", async () => {
    answer(changes(row("modified", "a")));
    await useChanges.getState().stage(DECK, STYLES);
    expect(called()).toEqual(["stage_change", "deck_changes"]);
  });

  it("reports a failure, and still reads the changes again", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd) => {
      if (cmd === "unstage_change") throw "index.lock exists";
      return changes();
    });
    await useChanges.getState().unstage(DECK, STYLES);
    expect(lastError(useApp.getState())).toContain("index.lock exists");
    expect(called()).toContain("deck_changes");
  });

  it.each([
    ["stageFile", "stage_file"],
    ["unstageFile", "unstage_file"],
    ["discardFile", "discard_file"],
  ] as const)("%s names the file, then reads the changes again", async (action, command) => {
    answer(changes());
    await useChanges.getState()[action](DECK, "assets/a.png");
    expect(vi.mocked(invoke).mock.calls[0]).toEqual([command, { id: DECK, path: "assets/a.png" }]);
    expect(called()).toEqual([command, "deck_changes"]);
  });

  it("says why a file could not be discarded", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd) => {
      if (cmd === "discard_file") throw "notes.txt is new";
      return changes();
    });
    await useChanges.getState().discardFile(DECK, "notes.txt");
    expect(lastError(useApp.getState())).toContain("notes.txt is new");
    expect(called()).toContain("deck_changes");
  });

  it("selects another slide when a restore took the selected one away", async () => {
    useApp.setState({ selected: "added" });
    vi.mocked(invoke).mockImplementation(async (cmd) =>
      cmd === "restore_change" ? { deck: deckFor(DECK_HTML), previous: "", source: "", created: [] } : changes(),
    );
    await useChanges.getState().restore(DECK, { kind: "slide", id: "added", oldId: null });
    expect(useApp.getState().selected).toBe("intro");
  });

  it("says whether the commit worked, and which commit it made", async () => {
    answer({ ...changes(), commit: { hash: "def456", subject: "Fix" } });
    expect(await useChanges.getState().commit(DECK, "Fix")).toBe(true);
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Committed def456"]);
    useApp.setState({ toasts: [] });
    vi.mocked(invoke).mockImplementation(async (cmd) => {
      if (cmd === "commit_changes") throw "no";
      return changes();
    });
    expect(await useChanges.getState().commit(DECK, "Fix")).toBe(false);
    expect(toastTexts(useApp.getState(), "success")).toEqual([]);
    expect(lastError(useApp.getState())).toContain("no");
  });

  it("commits everything: stages it all, then commits", async () => {
    answer(changes());
    expect(await useChanges.getState().commitAll(DECK, "Fix")).toBe(true);
    expect(called()).toEqual(["stage_all", "commit_changes", "deck_changes"]);
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Committed abc123"]);
  });

  it("does not commit when staging everything failed", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd) => {
      if (cmd === "stage_all") throw "index.lock exists";
      return changes();
    });
    expect(await useChanges.getState().commitAll(DECK, "Fix")).toBe(false);
    expect(called()).not.toContain("commit_changes");
    expect(called()).toContain("deck_changes");
    expect(lastError(useApp.getState())).toContain("index.lock exists");
  });

  it("discards every change as one edit of the deck, and selects a slide that is still there", async () => {
    useApp.setState({ selected: "added" });
    vi.mocked(invoke).mockImplementation(async (cmd) =>
      cmd === "restore_all_changes" ? { deck: deckFor(DECK_HTML), previous: "", source: "", created: [] } : changes(),
    );
    await useChanges.getState().restoreAll(DECK);
    expect(called().filter((cmd) => cmd === "restore_all_changes")).toHaveLength(1);
    expect(called()).toContain("deck_changes");
    expect(useApp.getState().selected).toBe("intro");
  });
});

describe("branches", () => {
  const LISTED = [
    { name: "draft", current: false },
    { name: "main", current: true },
  ];
  const called = () => vi.mocked(invoke).mock.calls.map(([cmd]) => cmd);
  /** Answers each command by name; the changes and the branches unless told otherwise. */
  const answers = (more: Record<string, () => unknown> = {}) =>
    vi.mocked(invoke).mockImplementation(async (cmd) => {
      if (cmd in more) return more[cmd]!();
      return cmd === "branches" ? LISTED : changes();
    });

  it("reads the branches of the deck shown", async () => {
    answers();
    await useChanges.getState().refresh(DECK);
    await useChanges.getState().loadBranches(DECK);
    expect(useChanges.getState().branches).toEqual(LISTED);
    // Another deck's branches are not this one's.
    await useChanges.getState().loadBranches("/decks/other/deck.html");
    expect(vi.mocked(invoke)).toHaveBeenLastCalledWith("branches", { id: "/decks/other/deck.html" });
    expect(useChanges.getState().branches).toEqual(LISTED);
    await useChanges.getState().refresh("/decks/other/deck.html");
    expect(useChanges.getState().branches).toBeNull();
  });

  it("says why the branches could not be read", async () => {
    answers({
      branches: () => {
        throw "git is gone";
      },
    });
    await useChanges.getState().loadBranches(DECK);
    expect(lastError(useApp.getState())).toContain("git is gone");
  });

  it("makes a branch, says so, and reads the changes and the branches again", async () => {
    answers();
    expect(await useChanges.getState().createBranch(DECK, "talks/q3")).toBe(true);
    expect(vi.mocked(invoke).mock.calls[0]).toEqual(["create_branch", { id: DECK, name: "talks/q3" }]);
    expect(called()).toEqual(["create_branch", "deck_changes", "branches"]);
    expect(toastTexts(useApp.getState(), "success")).toEqual(["On new branch talks/q3"]);
    expect(useChanges.getState().branches).toEqual(LISTED);
  });

  it("says why a branch could not be made", async () => {
    answers({
      create_branch: () => {
        throw "A branch named main already exists.";
      },
    });
    expect(await useChanges.getState().createBranch(DECK, "main")).toBe(false);
    expect(lastError(useApp.getState())).toContain("A branch named main already exists.");
    expect(toastTexts(useApp.getState(), "success")).toEqual([]);
    expect(called()).toContain("deck_changes");
  });

  it("switches, loads the deck of the other branch, and reads the changes again", async () => {
    const open = useApp.getState().deck!;
    const other = { ...deckFor(DECK_HTML.replace('id="intro"', 'id="hello"'), "2"), id: open.id };
    answers({ load_deck: () => other });
    await useChanges.getState().refresh(open.id);
    vi.mocked(invoke).mockClear();

    expect(await useChanges.getState().switchBranch(open.id, "draft")).toBe(true);
    expect(called().slice(0, 2)).toEqual(["switch_branch", "load_deck"]);
    expect(vi.mocked(invoke).mock.calls[0]).toEqual(["switch_branch", { id: open.id, name: "draft" }]);
    expect(called()).toEqual(expect.arrayContaining(["deck_changes", "branches"]));
    expect(useApp.getState().deck!.slides.map((slide) => slide.id)).toContain("hello");
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Switched to draft"]);
  });

  it("leaves what Git mode shows alone when another deck was opened while git switched", async () => {
    const first = useApp.getState().deck!;
    const other = { ...first, id: "/decks/other/deck.html" };
    let switched!: () => void;
    answers({ switch_branch: () => new Promise<void>((resolve) => (switched = resolve)), load_deck: () => first });
    const switching = useChanges.getState().switchBranch(first.id, "draft");
    // The other deck opens, and Git mode reads its changes.
    useApp.setState({ deck: other });
    await useChanges.getState().refresh(other.id);
    vi.mocked(invoke).mockClear();
    switched();
    expect(await switching).toBe(true);
    expect(called()).toEqual(["load_deck"]);
    expect(useChanges.getState().deck).toBe(other.id);
    expect(useChanges.getState().changes).not.toBeNull();
    expect(useApp.getState().deck).toBe(other);
  });

  it("passes on why git refused to switch, and keeps the deck", async () => {
    const open = useApp.getState().deck!;
    answers({
      switch_branch: () => {
        throw "error: Your local changes to the following files would be overwritten by checkout";
      },
    });
    expect(await useChanges.getState().switchBranch(open.id, "draft")).toBe(false);
    expect(lastError(useApp.getState())).toContain("would be overwritten");
    expect(called()).not.toContain("load_deck");
    expect(called()).toContain("deck_changes");
    expect(useApp.getState().deck).toBe(open);
    expect(toastTexts(useApp.getState(), "success")).toEqual([]);
  });
});

describe("the view of a slide that changed", () => {
  it("is split until another is picked", () => {
    expect(useChanges.getState().view).toBe("split");
    useChanges.getState().setView("before");
    expect(useChanges.getState().view).toBe("before");
  });
});

describe("the divider", () => {
  it("keeps what is not changed, and resets", () => {
    useChanges.getState().setDivider({ angle: 30 });
    useChanges.getState().setDivider({ feather: 50 });
    expect(useChanges.getState().divider).toMatchObject({ angle: 30, feather: 50, x: 0.5 });
    useChanges.getState().resetDivider();
    expect(useChanges.getState().divider).toEqual(DEFAULT_DIVIDER);
  });
});
