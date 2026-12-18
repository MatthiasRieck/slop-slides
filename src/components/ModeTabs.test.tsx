import { invoke } from "@tauri-apps/api/core";
import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useChanges } from "../changesStore";
import { deckMode, useApp } from "../store";
import { DECK_HTML, deckFor } from "../test/fixtures";
import { settle, tooltipOf } from "../test/ui";
import { ModeTabs } from "./ModeTabs";

const tab = (name: string) => screen.getByRole("tab", { name }) as HTMLButtonElement;
const tabs = () => screen.getAllByRole("tab").map((t) => t.textContent);
const repositoryChecks = () => vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "deck_in_repository").length;
const inRepository = (found: boolean) => {
  vi.mocked(invoke).mockImplementation(async () => found);
};
const settled = () => act(async () => {});
const selected = () =>
  screen
    .getAllByRole("tab")
    .filter((t) => t.getAttribute("aria-selected") === "true")
    .map((t) => t.textContent);

beforeEach(() => {
  localStorage.clear();
  useApp.setState({
    deck: deckFor(DECK_HTML),
    selected: "intro",
    editing: false,
    slideMode: "view",
    codeDirty: false,
    running: false,
    preview: null,
  });
  vi.mocked(invoke).mockReset();
  inRepository(true);
  useChanges.setState({ repository: useApp.getState().deck?.id ?? null });
});

describe("ModeTabs", () => {
  it("lists the modes, with View selected", () => {
    render(<ModeTabs />);
    expect(tabs()).toEqual(["View", "Edit", "Git"]);
    expect(selected()).toEqual(["View"]);
  });

  it("selects none while a file is previewed over the deck, and goes back to it by any tab", () => {
    useApp.setState({ preview: { path: "notes.md", absolute: "/ws/notes.md", kind: "file" } });
    render(<ModeTabs />);
    expect(selected()).toEqual([]);
    fireEvent.click(tab("View"));
    expect(useApp.getState().preview).toBeNull();
    expect(selected()).toEqual(["View"]);
  });

  it("moves between the modes with the arrow keys, Tab stopping at the selected one", async () => {
    render(<ModeTabs />);
    expect(screen.getAllByRole("tab").map((t) => t.tabIndex)).toEqual([0, -1, -1]);
    tab("View").focus();
    fireEvent.keyDown(tab("View"), { key: "ArrowRight" });
    await settle();
    expect(document.activeElement).toBe(tab("Edit"));
    fireEvent.keyDown(tab("Edit"), { key: "End" });
    await settle();
    expect(document.activeElement).toBe(tab("Git"));
    fireEvent.keyDown(tab("Git"), { key: "ArrowRight" });
    await settle();
    expect(document.activeElement).toBe(tab("View"));
    // Moving the focus changes no mode; a click (Enter, Space) does.
    expect(selected()).toEqual(["View"]);
    expect(deckMode(useApp.getState())).toBe("view");
    // With the focus elsewhere (in the slide, say), Tab comes back to the mode picked.
    act(() => tab("View").blur());
    fireEvent.click(tab("Edit"));
    expect(deckMode(useApp.getState())).toBe("edit");
    await settle();
    expect(screen.getAllByRole("tab").map((t) => t.tabIndex)).toEqual([-1, 0, -1]);
  });

  it("takes a mode with Enter or Space on its tab", async () => {
    const user = userEvent.setup();
    render(<ModeTabs />);
    tab("View").focus();
    await user.keyboard("{ArrowRight}{Enter}");
    expect(deckMode(useApp.getState())).toBe("edit");
    await user.keyboard("{ArrowLeft} ");
    expect(deckMode(useApp.getState())).toBe("view");
  });

  it("leaves the focus where it is when a mode is pressed, for the keys that work there", () => {
    render(<ModeTabs />);
    const press = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    tab("Edit").dispatchEvent(press);
    expect(press.defaultPrevented).toBe(true);
  });

  it("leaves narration, notes and the HTML to the sidebar's tabs", () => {
    render(<ModeTabs />);
    for (const name of ["Narration", "Notes", "HTML"]) expect(screen.queryByRole("tab", { name })).toBeNull();
  });

  it.each([
    ["Edit", "edit"],
    ["Git", "git"],
  ])("switches to %s and back to View", (name, mode) => {
    render(<ModeTabs />);
    fireEvent.click(tab(name));
    expect(deckMode(useApp.getState())).toBe(mode);
    expect(selected()).toEqual([name]);
    fireEvent.click(tab("View"));
    expect(deckMode(useApp.getState())).toBe("view");
    expect(selected()).toEqual(["View"]);
  });

  it("shows each mode as an icon over its label, highlighting the selected one", () => {
    render(<ModeTabs />);
    fireEvent.click(tab("Git"));
    for (const t of screen.getAllByRole("tab")) {
      expect(t.querySelector("svg")).not.toBeNull();
      expect(t.className).toContain("flex-col");
      // The selected one is marked, which is what colors it and, so that it differs by more
      // than the color of its text, fills it.
      expect(t.hasAttribute("data-active")).toBe(t.textContent === "Git");
      expect(t.className).toContain("data-active:text-primary");
      expect(t.className).toContain("data-active:bg-primary/10");
    }
  });

  it("leaves edit mode when switching to another mode", () => {
    render(<ModeTabs />);
    fireEvent.click(tab("Edit"));
    fireEvent.click(tab("Git"));
    expect(useApp.getState()).toMatchObject({ editing: false, slideMode: "git" });
  });

  it("has no Play tab: the deck plays on the timeline, in View and in Edit", () => {
    render(<ModeTabs />);
    expect(screen.queryByRole("tab", { name: "Play" })).toBeNull();
  });

  it("says in one short line what each mode is for, and the keys that go to it", () => {
    render(<ModeTabs />);
    const hints = screen.getAllByRole("tab").map((t) => tooltipOf(t));
    expect(hints).toEqual([
      "View: present, play and commentCtrl+1",
      "Edit: change slides, their order and timingCtrl+2",
      "Git: see what changed since the last commitCtrl+3",
    ]);
    for (const hint of hints) expect(hint!.length).toBeLessThan(70);
    // The tooltip does not rename the tab.
    expect(tabs()).toEqual(["View", "Edit", "Git"]);
  });

  it("enters Edit on a locked slide too, and says the slide is locked", () => {
    useApp.setState({ deck: deckFor(DECK_HTML.replace(`id="intro"`, `id="intro" data-locked`)) });
    render(<ModeTabs />);
    expect(tab("Edit").disabled).toBe(false);
    expect(tooltipOf(tab("Edit"))).toBe("Edit: this slide is locked; unlock it to change itCtrl+2");
    fireEvent.click(tab("Edit"));
    expect(deckMode(useApp.getState())).toBe("edit");
  });

  it("has no Settings tab, and selects no tab in Settings mode", () => {
    useApp.setState({ slideMode: "settings" });
    render(<ModeTabs />);
    expect(screen.queryByRole("tab", { name: "Settings" })).toBeNull();
    expect(selected()).toEqual([]);
  });

  it("has Edit for a deck without slides, to add the first one in", () => {
    useApp.setState({ deck: { ...deckFor(DECK_HTML), slides: [] }, selected: null });
    render(<ModeTabs />);
    const enabled = screen.getAllByRole("tab").filter((t) => !(t as HTMLButtonElement).disabled);
    expect(enabled.map((t) => t.textContent)).toEqual(["View", "Edit", "Git"]);
  });

  describe("the Git tab", () => {
    beforeEach(() => {
      useChanges.setState({ repository: null });
    });

    it("is not there for a deck outside a repository, or without git", async () => {
      inRepository(false);
      render(<ModeTabs />);
      await settled();
      expect(tabs()).toEqual(["View", "Edit"]);
    });

    it("shows up once the deck is found in a repository", async () => {
      render(<ModeTabs />);
      expect(tabs()).not.toContain("Git");
      await settled();
      expect(tabs()).toContain("Git");
    });

    it("shows up on coming back to the window after a git init", async () => {
      inRepository(false);
      render(<ModeTabs />);
      await settled();
      inRepository(true);
      await act(async () => {
        fireEvent.focus(window);
      });
      expect(tabs()).toContain("Git");
    });

    it("shows up after a git init by the agent", async () => {
      useApp.setState({ running: true });
      inRepository(false);
      render(<ModeTabs />);
      await settled();
      inRepository(true);
      await act(async () => useApp.setState({ running: false }));
      expect(tabs()).toContain("Git");
    });

    it("closes Git mode when the repository goes away", async () => {
      inRepository(true);
      render(<ModeTabs />);
      await settled();
      fireEvent.click(tab("Git"));
      expect(deckMode(useApp.getState())).toBe("git");
      inRepository(false);
      await act(async () => {
        fireEvent.focus(window);
      });
      expect(deckMode(useApp.getState())).toBe("view");
      expect(tabs()).not.toContain("Git");
    });

    it("stops looking when closed", async () => {
      const { unmount } = render(<ModeTabs />);
      await settled();
      unmount();
      const before = repositoryChecks();
      fireEvent.focus(window);
      expect(repositoryChecks()).toBe(before);
    });
  });
});
