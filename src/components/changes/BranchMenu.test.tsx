import { invoke } from "@tauri-apps/api/core";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useChanges } from "../../changesStore";
import type { Branch, DeckChanges } from "../../lib/api";
import { useApp } from "../../store";
import { lastError, toastTexts } from "../../store/errors";
import { DECK_HTML, deckFor } from "../../test/fixtures";
import { isOff, tooltipOf } from "../../test/ui";
import { BranchMenu } from "./BranchMenu";

const changes = (overrides: Partial<DeckChanges> = {}): DeckChanges => ({
  tracking: "committed",
  branch: "main",
  detached: false,
  commit: { hash: "abc123", subject: "First draft" },
  stylesChanged: false,
  oldSize: null,
  slides: [],
  stylesStaged: false,
  stagedFiles: 0,
  stagedElsewhere: 0,
  hasUnstaged: true,
  files: [],
  attachments: [],
  ...overrides,
});

const LISTED: Branch[] = [
  { name: "draft", current: false },
  { name: "main", current: true },
];
const DECK = deckFor(DECK_HTML);

/** Answers each command by name: the branches, the changes, the deck, or what `more` says. */
function answers(found: DeckChanges, more: Record<string, () => unknown> = {}) {
  vi.mocked(invoke).mockImplementation(async (cmd) => {
    if (cmd in more) return more[cmd]!();
    if (cmd === "branches") return LISTED;
    return cmd === "load_deck" ? DECK : found;
  });
}

/** Shows the button for `found`, and opens it. */
async function open(found: DeckChanges = changes(), more: Record<string, () => unknown> = {}) {
  answers(found, more);
  useChanges.setState({ changes: found, deck: DECK.id });
  render(<BranchMenu deck={DECK.id} changes={found} />);
  await press(screen.getByTestId("branch"));
  return screen.getByRole("dialog", { name: "Branches" });
}

const press = async (button: HTMLElement) => {
  await act(async () => {
    fireEvent.click(button);
  });
};
const called = () => vi.mocked(invoke).mock.calls.map(([cmd]) => cmd);
const asked = (command: string) => vi.mocked(invoke).mock.calls.find(([cmd]) => cmd === command)?.[1];
const type = (text: string) =>
  fireEvent.change(screen.getByRole("textbox", { name: "Branch name" }), { target: { value: text } });
const create = () => screen.getByRole("button", { name: /^Create branch/ });

beforeEach(() => {
  vi.mocked(invoke).mockReset();
  useApp.setState({ deck: DECK, selected: "intro", toasts: [] });
  useChanges.setState({ changes: null, deck: null, branches: null, picked: null, loading: false, error: null });
});

describe("the branch button", () => {
  it("names the branch, and says what it is for", () => {
    render(<BranchMenu deck={DECK.id} changes={changes({ branch: "talks/q3" })} />);
    const button = screen.getByTestId("branch");
    expect(button.textContent).toBe("talks/q3");
    expect(tooltipOf(button)).toBe("On branch talks/q3: commits go here. Switch or make a branch");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(called()).toEqual([]);
  });

  it("is not there without a branch to name", () => {
    render(<BranchMenu deck={DECK.id} changes={changes({ branch: null })} />);
    expect(screen.queryByTestId("branch")).toBeNull();
  });

  it("lists the local branches once opened, with the one checked out marked", async () => {
    const menu = await open();
    expect(asked("branches")).toEqual({ id: DECK.id });
    const rows = within(within(menu).getByRole("list", { name: "Local branches" })).getAllByRole("button");
    expect(rows.map((row) => row.textContent)).toEqual(["draft", "main"]);
    expect(rows.map((row) => row.getAttribute("aria-current"))).toEqual([null, "true"]);
    expect(isOff(rows[1]!)).toBe(true);
    expect(tooltipOf(rows[1]!)).toBe("Commits go to this branch");
    expect(tooltipOf(rows[0]!)).toBe("Switch to draft");
  });

  it("says that the branches are being read until they are", async () => {
    let listed: (branches: Branch[]) => void = () => {};
    const menu = await open(changes(), { branches: () => new Promise<Branch[]>((resolve) => (listed = resolve)) });
    expect(within(menu).getByRole("status").textContent).toContain("Reading branches");
    await act(async () => listed(LISTED));
    expect(within(menu).queryByRole("status")).toBeNull();
    expect(within(menu).getByText("draft")).toBeTruthy();
  });
});

describe("switching", () => {
  it("goes to the branch clicked, loads its deck, and closes", async () => {
    const menu = await open();
    await press(within(menu).getByRole("button", { name: "draft" }));
    expect(asked("switch_branch")).toEqual({ id: DECK.id, name: "draft" });
    expect(called()).toContain("load_deck");
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Switched to draft"]);
    expect(screen.queryByRole("dialog", { name: "Branches" })).toBeNull();
  });

  it("does nothing for the branch checked out", async () => {
    const menu = await open();
    await press(within(menu).getByRole("button", { name: "main" }));
    expect(called()).not.toContain("switch_branch");
  });

  it("stays open with git's words when the switch is refused", async () => {
    const menu = await open(changes(), {
      switch_branch: () => {
        throw "error: Your local changes to the following files would be overwritten by checkout:\n\tdeck.html";
      },
    });
    await press(within(menu).getByRole("button", { name: "draft" }));
    expect(lastError(useApp.getState())).toContain("would be overwritten");
    expect(called()).not.toContain("load_deck");
    expect(screen.getByRole("dialog", { name: "Branches" })).toBeTruthy();
  });
});

describe("a new branch", () => {
  it("asks for a name once New branch… is pressed, and waits for one", async () => {
    const menu = await open();
    expect(within(menu).queryByRole("textbox")).toBeNull();
    await press(within(menu).getByRole("button", { name: "New branch…" }));
    expect(isOff(create())).toBe(true);
    expect(tooltipOf(create())).toBe("Name the branch first");
    fireEvent.submit(screen.getByRole("form", { name: "New branch" }));
    expect(called()).not.toContain("create_branch");
  });

  it("turns the spaces typed into dashes", async () => {
    const menu = await open();
    await press(within(menu).getByRole("button", { name: "New branch…" }));
    type("talks q3 final");
    expect((screen.getByRole("textbox", { name: "Branch name" }) as HTMLInputElement).value).toBe("talks-q3-final");
    expect(isOff(create())).toBe(false);
  });

  it("is made with Enter, says so, and closes", async () => {
    const menu = await open();
    await press(within(menu).getByRole("button", { name: "New branch…" }));
    type("talks q3");
    await act(async () => {
      fireEvent.submit(screen.getByRole("form", { name: "New branch" }));
    });
    expect(asked("create_branch")).toEqual({ id: DECK.id, name: "talks-q3" });
    expect(toastTexts(useApp.getState(), "success")).toEqual(["On new branch talks-q3"]);
    expect(screen.queryByRole("dialog", { name: "Branches" })).toBeNull();
  });

  it("is made with the button too", async () => {
    const menu = await open();
    await press(within(menu).getByRole("button", { name: "New branch…" }));
    type("q4");
    await press(create());
    expect(asked("create_branch")).toEqual({ id: DECK.id, name: "q4" });
  });

  it("cannot take the name of a branch there is", async () => {
    const menu = await open();
    await press(within(menu).getByRole("button", { name: "New branch…" }));
    type("draft");
    expect(isOff(create())).toBe(true);
    expect(tooltipOf(create())).toBe("A branch named draft already exists");
  });

  it("stays open with the reason when git does not take the name", async () => {
    const menu = await open(changes(), {
      create_branch: () => {
        throw "That is not a name a branch can have.";
      },
    });
    await press(within(menu).getByRole("button", { name: "New branch…" }));
    type("a..b");
    await press(create());
    expect(lastError(useApp.getState())).toContain("That is not a name a branch can have.");
    expect(toastTexts(useApp.getState(), "success")).toEqual([]);
    expect((screen.getByRole("textbox", { name: "Branch name" }) as HTMLInputElement).value).toBe("a..b");
  });

  it("forgets the name when the branches are closed", async () => {
    const menu = await open();
    await press(within(menu).getByRole("button", { name: "New branch…" }));
    type("half");
    await press(screen.getByTestId("branch"));
    await press(screen.getByTestId("branch"));
    expect(screen.queryByRole("textbox", { name: "Branch name" })).toBeNull();
  });
});

describe("with a commit checked out instead of a branch", () => {
  const DETACHED = changes({ branch: null, detached: true });

  it("warns, and asks for the new branch's name first", async () => {
    const menu = await open(DETACHED);
    expect(screen.getByTestId("branch").textContent).toBe("Detached HEAD");
    expect(screen.getByTestId("branch").className).toContain("text-warning");
    expect(within(menu).getByRole("alert").textContent).toContain("Make a branch here to keep the commits you make");
    const name = within(menu).getByRole("textbox", { name: "Branch name" });
    const list = within(menu).getByRole("list", { name: "Local branches" });
    expect(name.compareDocumentPosition(list) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(menu).queryByRole("button", { name: "New branch…" })).toBeNull();
  });

  it("makes the branch the commits go to", async () => {
    await open(DETACHED);
    type("rescue");
    await press(create());
    expect(asked("create_branch")).toEqual({ id: DECK.id, name: "rescue" });
    expect(toastTexts(useApp.getState(), "success")).toEqual(["On new branch rescue"]);
  });
});
