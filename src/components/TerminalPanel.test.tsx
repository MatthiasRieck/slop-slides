import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { TerminalEvent } from "../lib/api";
import { useApp } from "../store";
import { NO_TERMINALS } from "../store/terminal";
import { backend, calls, invoke } from "../test/tauri";
import { TerminalPanel } from "./TerminalPanel";

/** The shells the panel started, as the backend sees them: what they can say, by id. */
let shells: Map<string, (event: TerminalEvent) => void>;
const say = (id: string, text: string) => act(() => shells.get(id)!(new TextEncoder().encode(text).buffer));

const app = useApp.getState;

beforeEach(() => {
  shells = new Map();
  invoke.mockReset();
  backend({
    open_terminal: ({ onEvent }) => {
      const id = String(shells.size + 1);
      shells.set(id, (onEvent as { onmessage: (event: TerminalEvent) => void }).onmessage);
      return id;
    },
    busy_terminals: () => [],
  });
  useApp.setState({ ...NO_TERMINALS, presenting: false, workspace: { path: "/decks", name: "decks" } });
});
afterEach(() => act(() => useApp.setState(NO_TERMINALS)));

/** The panel with `count` terminals, each with its shell running. */
async function openPanel(count = 1) {
  for (let n = 0; n < count; n++) app().newTerminal();
  render(<TerminalPanel />);
  await waitFor(() => expect(app().terminals.every((tab) => tab.shell)).toBe(true));
}
const screens = () => Array.from(document.querySelectorAll<HTMLElement>(".xterm"));
const input = (n: number) => screens()[n]!.querySelector("textarea")!;
const tabs = () => screen.getAllByRole("tab").map((tab) => tab.textContent);
const typed = (id: string) =>
  calls("write_terminal")
    .filter((call) => call.id === id)
    .map((call) => call.text)
    .join("");

describe("TerminalPanel", () => {
  it("runs a shell per tab, side by side, and shows one of them", async () => {
    await openPanel(2);
    expect(calls("open_terminal")).toHaveLength(2);
    expect(tabs()).toEqual(["Terminal 1", "Terminal 2"]);
    expect(screens()).toHaveLength(2);
    expect(screen.getByRole("tab", { name: "Terminal 2" }).getAttribute("aria-selected")).toBe("true");
    const panel = (n: number) => screens()[n]!.closest("[role=tabpanel]")!;
    expect(panel(0).hasAttribute("hidden")).toBe(true);
    expect(panel(1).hasAttribute("hidden")).toBe(false);
    fireEvent.click(screen.getByRole("tab", { name: "Terminal 1" }));
    expect(panel(0).hasAttribute("hidden")).toBe(false);
    // The one behind it was neither started again nor ended.
    expect(calls("open_terminal")).toHaveLength(2);
    expect(calls("close_terminal")).toHaveLength(0);
  });

  it("sends what is typed to the shell of that terminal, and no key of it to the app", async () => {
    await openPanel(2);
    const onWindow = vi.fn();
    window.addEventListener("keydown", onWindow);
    fireEvent.keyDown(input(1), { key: "ArrowUp", keyCode: 38 });
    fireEvent.keyDown(input(1), { key: "e", keyCode: 69, ctrlKey: true });
    expect(onWindow).not.toHaveBeenCalled();
    // Ctrl+J is the app's: it hides the panel.
    fireEvent.keyDown(input(1), { key: "j", keyCode: 74, ctrlKey: true });
    expect(onWindow).toHaveBeenCalledTimes(1);
    window.removeEventListener("keydown", onWindow);
    await waitFor(() => expect(typed("2")).toBe("\x1b[A\x05"));
    expect(typed("1")).toBe("");
  });

  it("names a tab after the title its program sets", async () => {
    await openPanel(2);
    say("1", "\x1b]0;claude\x07");
    await waitFor(() => expect(tabs()).toEqual(["claude", "Terminal 2"]));
  });

  it("opens another terminal and goes through them with the buttons and the keys", async () => {
    await openPanel();
    fireEvent.click(screen.getByRole("button", { name: "New terminal" }));
    expect(tabs()).toHaveLength(2);
    const [first, second] = app().terminals.map((tab) => tab.id);
    expect(app().terminal).toBe(second);
    fireEvent.keyDown(input(1), { key: "Tab", ctrlKey: true });
    expect(app().terminal).toBe(first);
    fireEvent.keyDown(input(0), { key: "T", ctrlKey: true, shiftKey: true });
    expect(tabs()).toHaveLength(3);
  });

  it("closes a tab and ends its shell, and hides without ending any", async () => {
    await openPanel(2);
    fireEvent.click(screen.getByRole("button", { name: "Close Terminal 1" }));
    await waitFor(() => expect(tabs()).toEqual(["Terminal 2"]));
    expect(calls("close_terminal")).toEqual([{ id: "1" }]);
    fireEvent.click(screen.getByRole("button", { name: "Hide the terminal" }));
    expect(app().terminalOpen).toBe(false);
    expect(calls("close_terminal")).toHaveLength(1);
  });

  it("takes the tab away when the user ended the shell, with exit or Ctrl+D", async () => {
    await openPanel(2);
    fireEvent.keyDown(input(0), { key: "d", keyCode: 68, ctrlKey: true });
    act(() => shells.get("1")!({ exit: 1 }));
    expect(tabs()).toEqual(["Terminal 2"]);
  });

  it("says why a shell that nobody used ended, or could not start, until a key is pressed", async () => {
    await openPanel();
    act(() => shells.get("1")!({ exit: 127 }));
    await waitFor(() => expect(screens()[0]!.textContent).toContain("The shell ended with code 127."));
    expect(tabs()).toHaveLength(1);
    fireEvent.keyDown(input(0), { key: "Enter", keyCode: 13 });
    expect(app().terminals).toHaveLength(0);

    backend({ open_terminal: () => Promise.reject("cannot open a terminal: no pty") });
    act(() => app().newTerminal());
    await waitFor(() => expect(screens()[0]!.textContent).toContain("cannot open a terminal: no pty."));
  });

  it("gives the keys to a show that starts over it", async () => {
    await openPanel();
    act(() => input(0).focus());
    expect(document.activeElement).toBe(input(0));
    act(() => useApp.setState({ presenting: true }));
    expect(document.activeElement).toBe(document.body);
  });
});
