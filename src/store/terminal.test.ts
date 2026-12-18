import { beforeEach, describe, expect, it } from "vitest";

import { leaveForWindowClose, useApp } from "../store";
import { ask, backend, calls, invoke } from "../test/tauri";
import { NO_TERMINALS, terminalName } from "./terminal";

const app = useApp.getState;
const names = () => app().terminals.map(terminalName);

/** Opens `count` terminals, whose shells are "1", "2", … */
function openTerminals(count: number) {
  for (let n = 1; n <= count; n++) {
    app().newTerminal();
    app().updateTerminal(app().terminal!, { shell: String(n) });
  }
  return app().terminals.map((tab) => tab.id);
}

beforeEach(() => {
  invoke.mockReset();
  ask.mockReset();
  useApp.setState({ ...NO_TERMINALS, workspace: null, deck: null, running: false, sidebarMaximized: false });
});

describe("the terminal panel", () => {
  it("opens with a first terminal, and hides without ending it", () => {
    app().setTerminalOpen(true);
    expect(app()).toMatchObject({ terminalOpen: true, terminals: [{ number: 1 }] });
    expect(app().terminal).toBe(app().terminals[0]!.id);
    app().setTerminalOpen(false);
    expect(app().terminalOpen).toBe(false);
    expect(app().terminals).toHaveLength(1);
    // Shown again, it is the same terminal, and gets the focus.
    const before = app().terminalFocus;
    app().setTerminalOpen(true);
    expect(app().terminals).toHaveLength(1);
    expect(app().terminalFocus).toBeGreaterThan(before);
  });

  it("comes out from under the maximized sidebar", () => {
    useApp.setState({ sidebarMaximized: true });
    app().setTerminalOpen(true);
    expect(app().sidebarMaximized).toBe(false);
  });
});

describe("several terminals", () => {
  it("are numbered by the lowest free number, and named by the title a program gives them", () => {
    const [, second] = openTerminals(3);
    expect(names()).toEqual(["Terminal 1", "Terminal 2", "Terminal 3"]);
    app().removeTerminal(second!);
    app().newTerminal();
    expect(names()).toEqual(["Terminal 1", "Terminal 3", "Terminal 2"]);
    app().updateTerminal(app().terminal!, { title: "claude" });
    expect(names().at(-1)).toBe("claude");
    app().updateTerminal(app().terminal!, { title: " " });
    expect(names().at(-1)).toBe("Terminal 2");
  });

  it("are gone through in a circle", () => {
    const [first, second, third] = openTerminals(3);
    expect(app().terminal).toBe(third);
    app().stepTerminal(1);
    expect(app().terminal).toBe(first);
    app().stepTerminal(-1);
    expect(app().terminal).toBe(third);
    app().showTerminal(second!);
    expect(app().terminal).toBe(second);
    app().showTerminal(-1);
    expect(app().terminal).toBe(second);
  });

  it("give way to the one beside them as they close, and the panel folds away with the last", () => {
    const [first, second, third] = openTerminals(3);
    app().removeTerminal(first!);
    expect(app().terminal).toBe(third);
    app().removeTerminal(third!);
    expect(app().terminal).toBe(second);
    app().removeTerminal(second!);
    expect(app()).toMatchObject({ terminalOpen: false, terminals: [], terminal: null });
    app().removeTerminal(second!);
  });
});

describe("closing a terminal", () => {
  it("asks first while a program runs in that one, and not for another's", async () => {
    backend({ busy_terminals: () => ["1"] });
    const [first, second] = openTerminals(2);
    await app().closeTerminal(second!);
    expect(ask).not.toHaveBeenCalled();
    ask.mockResolvedValueOnce(false);
    await app().closeTerminal(first!);
    expect(ask.mock.calls[0]![0]).toContain("“Terminal 1”");
    expect(app().terminals).toHaveLength(1);
    ask.mockResolvedValueOnce(true);
    await app().closeTerminal(first!);
    expect(app().terminals).toHaveLength(0);
  });

  it("closes it without a question when the backend cannot say", async () => {
    invoke.mockRejectedValue("gone");
    const [only] = openTerminals(1);
    await app().closeTerminal(only!);
    expect(ask).not.toHaveBeenCalled();
    expect(app().terminals).toHaveLength(0);
  });
});

describe("leaving the folder or the window", () => {
  beforeEach(() => useApp.setState({ workspace: { path: "/decks", name: "decks" }, chatKey: "/decks" }));

  it("asks about running programs before the folder closes, and ends the terminals with it", async () => {
    backend({ busy_terminals: () => ["1", "2"] });
    openTerminals(3);
    ask.mockResolvedValueOnce(false);
    expect(await app().closeWorkspace()).toBe(false);
    expect(ask.mock.calls[0]![0]).toBe("Programs are still running in 2 terminals. End them to close the folder?");
    expect(app().terminals).toHaveLength(3);
    expect(calls("close_workspace")).toHaveLength(0);
    ask.mockResolvedValueOnce(true);
    expect(await app().closeWorkspace()).toBe(true);
    expect(app()).toMatchObject({ workspace: null, terminalOpen: false, terminals: [], terminal: null });
  });

  it("asks before the window closes, and not with every terminal at the prompt", async () => {
    let busy = ["1"];
    backend({ busy_terminals: () => busy });
    openTerminals(1);
    ask.mockResolvedValueOnce(false);
    expect(await leaveForWindowClose()).toBe(false);
    expect(ask.mock.calls[0]![0]).toContain("End it to close the window?");
    busy = [];
    expect(await leaveForWindowClose()).toBe(true);
    expect(ask).toHaveBeenCalledTimes(1);
  });
});
