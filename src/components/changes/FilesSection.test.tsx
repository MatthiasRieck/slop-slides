import { invoke } from "@tauri-apps/api/core";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useChanges } from "../../changesStore";
import type { DeckChanges, FileChange, SlideChange, SlideStatus } from "../../lib/api";
import { DEFAULT_DIVIDER } from "../../lib/compare";
import { deckFileUrl } from "../../lib/utils";
import { useApp } from "../../store";
import { DECK_HTML, deckFor } from "../../test/fixtures";
import { tooltipOf } from "../../test/ui";
import { ChangesRail } from "../ChangesView";

const row = (status: SlideStatus, id: string): SlideChange => ({
  key: id,
  status,
  id,
  oldId: status === "added" ? null : id,
  details: [],
  moved: false,
  oldNumber: status === "added" ? null : 1,
  staged: false,
  moveStaged: false,
});

const file = (path: string, more: Partial<FileChange> = {}): FileChange => ({
  path,
  status: "added",
  staged: false,
  used: true,
  slides: [],
  ...more,
});

const UNCHANGED = [row("unchanged", "intro"), row("unchanged", "#2"), row("unchanged", "outro")];

const changes = (overrides: Partial<DeckChanges> = {}): DeckChanges => ({
  tracking: "committed",
  branch: "main",
  detached: false,
  commit: { hash: "abc123", subject: "First draft" },
  stylesChanged: false,
  oldSize: null,
  slides: UNCHANGED,
  stylesStaged: false,
  stagedFiles: 0,
  stagedElsewhere: 0,
  hasUnstaged: true,
  files: [],
  attachments: [],
  ...overrides,
});

async function show(found: DeckChanges) {
  vi.mocked(invoke).mockResolvedValue(found);
  useChanges.setState({ changes: found, deck: useApp.getState().deck?.id ?? null });
  await act(async () => {
    render(<ChangesRail />);
  });
}

const fileRows = () => screen.getAllByTestId("file-row");
const called = () => vi.mocked(invoke).mock.calls.map(([cmd, args]) => [cmd, (args as { path?: string })?.path]);
const press = async (button: HTMLElement) => {
  await act(async () => {
    fireEvent.click(button);
  });
};

beforeEach(() => {
  vi.mocked(invoke).mockReset();
  useApp.setState({ deck: deckFor(DECK_HTML), selected: "intro", toasts: [], assetsRev: 3 });
  useChanges.setState({
    changes: null,
    deck: null,
    picked: null,
    onlyChanges: false,
    divider: DEFAULT_DIVIDER,
    view: "split",
    loading: false,
    error: null,
  });
});

describe("the files of Git mode", () => {
  it("has no section without changed files", async () => {
    await show(changes({ slides: [row("modified", "intro")] }));
    expect(screen.queryByTestId("files-section")).toBeNull();
    expect(screen.queryByTitle(/around the deck changed/)).toBeNull();
  });

  it("lists the committed attachments, folded, with the slides that use each and those the deck does not use", async () => {
    const attachments = [
      { path: "assets/a.png", used: true, slides: ["#2"] },
      { path: "assets/theme.css", used: true, slides: [] },
      { path: "assets/old.png", used: false, slides: [] },
    ];
    // With nothing changed at all: what the deck uses is not a matter of changes.
    await show(changes({ hasUnstaged: false, attachments }));
    expect(screen.queryByTestId("files-section")).toBeNull();
    const section = screen.getByTestId("attachments-section");
    const heading = within(section).getByRole("button", { name: /Attachments/ });
    expect(heading.textContent).toBe("Attachments3· 1 not used");
    // The note stays in one piece where the rail is too narrow for it beside the name.
    expect(within(heading).getByTestId("attachments-unused").className).toContain("whitespace-nowrap");
    expect(screen.queryAllByTestId("attachment-row")).toEqual([]);
    await press(heading);
    const rows = screen.getAllByTestId("attachment-row");
    expect(rows.map((r) => r.getAttribute("aria-label"))).toEqual([
      "assets/a.png",
      "assets/theme.css",
      "assets/old.png, not used by this deck",
    ]);
    expect(within(rows[1]!).getByTestId("file-usage").textContent).toBe("Used by the shared styles");
    expect(within(rows[2]!).getByTestId("file-usage").textContent).toBe("Not used by this deck");
    const deck = useApp.getState().deck!.id;
    expect(rows[0]!.querySelector("img")?.getAttribute("src")).toBe(deckFileUrl(deck, "assets/a.png", "v=3"));
    // Nothing to stage or discard: they are as committed.
    expect(within(section).queryByRole("button", { name: /Stage|Discard/ })).toBeNull();
    // The slide that uses one is a click away.
    await press(within(rows[0]!).getByRole("button", { name: "Slide 2" }));
    expect(useChanges.getState().picked).toBe("#2");
  });

  it("has no attachments section without committed attachments, and no count of unused ones when all are used", async () => {
    await show(changes({ attachments: [] }));
    expect(screen.queryByTestId("attachments-section")).toBeNull();
    cleanup();
    await show(changes({ attachments: [{ path: "assets/a.png", used: true, slides: [] }] }));
    expect(within(screen.getByTestId("attachments-section")).getByRole("button").textContent).toBe("Attachments1");
  });

  it("lists each file with its folder muted, its mark and whether it is staged", async () => {
    await show(
      changes({
        files: [
          file("assets/img/new.png", { staged: true }),
          file("assets/chart.svg", { status: "modified" }),
          file("assets/old.png", { status: "deleted" }),
        ],
      }),
    );
    expect(fileRows().map((r) => r.dataset.status)).toEqual(["added", "modified", "deleted"]);
    const [added, modified, deleted] = fileRows();
    expect(within(added!).getByTitle("assets/img/new.png").textContent).toBe("assets/img/new.png");
    expect(within(added!).getByText("assets/img/").className).toContain("text-muted-foreground");
    expect(within(added!).getByTestId("change-mark").title).toBe("Added");
    expect(within(added!).getByTestId("staged-mark")).toBeTruthy();
    expect(within(modified!).getByTestId("change-mark").title).toBe("Modified");
    expect(within(modified!).queryByTestId("staged-mark")).toBeNull();
    expect(within(deleted!).getByTestId("change-mark").title).toBe("Deleted");
    expect(added!.getAttribute("aria-label")).toBe("assets/img/new.png, added, staged");
  });

  it("shows a picture as it is on disk, and an icon for other files and for one that is gone", async () => {
    await show(
      changes({
        files: [
          file("assets/new.png"),
          file("notes.txt", { used: false }),
          file("assets/old.png", { status: "deleted" }),
        ],
      }),
    );
    const [image, text, gone] = fileRows().map((r) => within(r).getByTestId("file-picture"));
    const deck = useApp.getState().deck!.id;
    expect(image!.querySelector("img")?.getAttribute("src")).toBe(deckFileUrl(deck, "assets/new.png", "v=3"));
    expect(text!.querySelector("img")).toBeNull();
    expect(text!.querySelector("svg")).toBeTruthy();
    expect(gone!.querySelector("img")).toBeNull();
    expect(gone!.querySelector("svg")).toBeTruthy();
  });

  it("falls back to an icon when the picture does not load", async () => {
    await show(changes({ files: [file("assets/new.png")] }));
    const picture = within(fileRows()[0]!).getByTestId("file-picture");
    fireEvent.error(picture.querySelector("img")!);
    expect(picture.querySelector("img")).toBeNull();
    expect(picture.querySelector("svg")).toBeTruthy();
  });

  it("says which slides use a file, and picks the first of them on a click", async () => {
    await show(changes({ files: [file("assets/new.png", { slides: ["outro", "#2"] })] }));
    const slides = within(fileRows()[0]!).getByRole("button", { name: "Slides 2, 3" });
    fireEvent.click(slides);
    expect(useChanges.getState().picked).toBe("#2");
    expect(useApp.getState().selected).toBe("#2");
  });

  it("says when the deck does not use a file, or only its shared part does", async () => {
    await show(changes({ files: [file("notes.txt", { used: false }), file("assets/theme.css")] }));
    const usage = fileRows().map((r) => within(r).getByTestId("file-usage").textContent);
    expect(usage).toEqual(["Not used by this deck", "Used by the shared styles"]);
  });

  it("stages a file, and unstages a staged one", async () => {
    await show(changes({ files: [file("assets/new.png"), file("assets/in.png", { staged: true })] }));
    const [fresh, staged] = fileRows();
    const stage = within(fresh!).getByRole("button", { name: "Stage" });
    expect(tooltipOf(stage)).toBe("Add this file to the next commit");
    await press(stage);
    await press(within(staged!).getByRole("button", { name: "Unstage" }));
    expect(called()).toEqual([
      ["stage_file", "assets/new.png"],
      ["deck_changes", undefined],
      ["unstage_file", "assets/in.png"],
      ["deck_changes", undefined],
    ]);
  });

  it("has no way to discard a new file", async () => {
    await show(changes({ files: [file("assets/new.png")] }));
    expect(
      within(fileRows()[0]!)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["Stage"]);
  });

  it("brings a deleted file back at once", async () => {
    await show(changes({ files: [file("assets/old.png", { status: "deleted" })] }));
    await press(within(fileRows()[0]!).getByRole("button", { name: "Bring back" }));
    expect(called()[0]).toEqual(["discard_file", "assets/old.png"]);
  });

  it("asks before it discards the changes to a file", async () => {
    await show(changes({ files: [file("assets/chart.svg", { status: "modified" })] }));
    await press(within(fileRows()[0]!).getByRole("button", { name: "Discard changes…" }));
    expect(called()).toEqual([]);
    const dialog = screen.getByRole("alertdialog");
    expect(dialog.textContent).toContain("assets/chart.svg");
    expect(dialog.textContent).toContain("cannot be undone");
    await press(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(called()).toEqual([]);

    await press(within(fileRows()[0]!).getByRole("button", { name: "Discard changes…" }));
    await press(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Discard changes" }));
    expect(called()[0]).toEqual(["discard_file", "assets/chart.svg"]);
  });

  it("offers nothing to stage outside a repository's reach", async () => {
    await show(changes({ tracking: "noRepository", files: [file("assets/new.png")] }));
    expect(within(fileRows()[0]!).queryByRole("button", { name: "Stage" })).toBeNull();
  });

  it("counts the files in the header, so a deck with only a new image is not without changes", async () => {
    await show(changes({ hasUnstaged: false, files: [file("assets/new.png"), file("notes.txt", { used: false })] }));
    expect(screen.getByTitle("2 files around the deck changed").textContent).toBe("2");
    expect(screen.queryByTestId("no-changes")).toBeNull();
    expect(screen.queryByText("Changes")).toBeNull();
    expect(screen.getByRole("textbox", { name: "Commit message" })).toBeTruthy();
  });

  it("folds away under its heading", async () => {
    await show(changes({ files: [file("assets/new.png")] }));
    const heading = within(screen.getByTestId("files-section")).getByRole("button", { name: /Files\s*1/ });
    expect(heading.getAttribute("aria-expanded")).toBe("true");
    await press(heading);
    expect(heading.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryAllByTestId("file-row")).toEqual([]);
  });
});
