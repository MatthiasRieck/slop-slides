import { ask } from "@tauri-apps/plugin-dialog";

import { api } from "../lib/api";
import type { AppStore, Slice } from "./types";

/** One terminal of the window: a tab in the panel under the slides, with a shell of its own. */
export interface TerminalTab {
  id: number;
  /** What tells it apart while it has no title: the lowest number no other tab had as it opened. */
  number: number;
  /** The title the shell, or the program in it, gave it. */
  title: string | null;
  /** Its shell in the backend; null until that has started, and when it could not. */
  shell: string | null;
}

/** The terminals under the slides. They are the open folder's: closing it ends them. */
export interface TerminalSlice {
  /** The panel is shown. Hidden, its terminals go on running. */
  terminalOpen: boolean;
  /** The open terminals, in the order of their tabs. They all run at once. */
  terminals: TerminalTab[];
  /** The id of the terminal shown; null without any. */
  terminal: number | null;
  /** Bumped when the terminal shown is to have the keyboard focus. */
  terminalFocus: number;

  /** Shows the panel, with a first terminal when there is none, or hides it. */
  setTerminalOpen: (open: boolean) => void;
  /** Opens another terminal, beside the ones there are, and shows it. */
  newTerminal: () => void;
  showTerminal: (id: number) => void;
  /** Shows the terminal `by` tabs after the one shown, going round at the ends. */
  stepTerminal: (by: number) => void;
  /** Closes a terminal's tab and ends what runs in it; the user is asked first while a program does. */
  closeTerminal: (id: number) => Promise<void>;
  /** Takes away the tab of a terminal that ended. The tab beside it shows; without any, the panel folds away. */
  removeTerminal: (id: number) => void;
  /** Keeps what came to be known of a terminal. */
  updateTerminal: (id: number, patch: Partial<Pick<TerminalTab, "title" | "shell">>) => void;
}

/** The panel without a terminal, as a folder starts with it. */
export const NO_TERMINALS = { terminalOpen: false, terminals: [] as TerminalTab[], terminal: null };

let nextId = 1;

/** How a terminal is called: by the title the program in it gave it, else by its number. */
export function terminalName(tab: TerminalTab): string {
  return tab.title?.trim() || `Terminal ${tab.number}`;
}

/** The open terminals in which a program runs; none when the backend cannot say. */
async function busyTerminals(app: AppStore): Promise<TerminalTab[]> {
  if (app.getState().terminals.length === 0) return [];
  const busy = await api.busyTerminals().catch((): string[] => []);
  return app.getState().terminals.filter((tab) => tab.shell !== null && busy.includes(tab.shell));
}

async function confirmEnd(message: string): Promise<boolean> {
  const title = "A program is still running";
  try {
    return await ask(message, { title, kind: "warning", okLabel: "End it", cancelLabel: "Cancel" });
  } catch {
    return window.confirm(message);
  }
}

/**
 * Whether the terminals may end for what the user is doing (`to`, as in "End it to …?"): they
 * are asked while programs run in any. True at once when none does.
 */
export async function confirmEndTerminals(app: AppStore, to: string): Promise<boolean> {
  const busy = await busyTerminals(app);
  if (busy.length === 0) return true;
  if (busy.length === 1) {
    return confirmEnd(`A program is still running in the terminal “${terminalName(busy[0]!)}”. End it to ${to}?`);
  }
  return confirmEnd(`Programs are still running in ${busy.length} terminals. End them to ${to}?`);
}

export const createTerminalSlice: Slice<TerminalSlice> = (set, get, app) => ({
  ...NO_TERMINALS,
  terminalFocus: 0,

  setTerminalOpen: (terminalOpen) => {
    if (!terminalOpen) return set({ terminalOpen });
    if (get().terminals.length === 0) return get().newTerminal();
    // The maximized sidebar lies over the panel.
    set((s) => ({ terminalOpen, sidebarMaximized: false, terminalFocus: s.terminalFocus + 1 }));
  },

  newTerminal: () => {
    const { terminals } = get();
    const taken = new Set(terminals.map((tab) => tab.number));
    let number = 1;
    while (taken.has(number)) number++;
    const tab: TerminalTab = { id: nextId++, number, title: null, shell: null };
    set((s) => ({
      terminals: [...terminals, tab],
      terminal: tab.id,
      terminalOpen: true,
      sidebarMaximized: false,
      terminalFocus: s.terminalFocus + 1,
    }));
  },

  showTerminal: (id) => {
    if (!get().terminals.some((tab) => tab.id === id)) return;
    set((s) => ({ terminal: id, terminalFocus: s.terminalFocus + 1 }));
  },

  stepTerminal: (by) => {
    const { terminals, terminal } = get();
    const at = terminals.findIndex((tab) => tab.id === terminal);
    if (at < 0) return;
    const next = terminals[(at + by + terminals.length) % terminals.length]!;
    get().showTerminal(next.id);
  },

  closeTerminal: async (id) => {
    const tab = (await busyTerminals(app)).find((busy) => busy.id === id);
    if (tab) {
      const message = `A program is still running in the terminal “${terminalName(tab)}”. End it to close the terminal?`;
      if (!(await confirmEnd(message))) return;
    }
    get().removeTerminal(id);
  },

  removeTerminal: (id) => {
    const { terminals: open, terminal: shown } = get();
    const at = open.findIndex((tab) => tab.id === id);
    if (at < 0) return;
    const terminals = open.filter((tab) => tab.id !== id);
    if (terminals.length === 0) return set(NO_TERMINALS);
    if (shown !== id) return set({ terminals });
    const beside = terminals[Math.min(at, terminals.length - 1)]!;
    // The focus goes along only where it was: in the panel, rather than in what hides it.
    set((s) => ({
      terminals,
      terminal: beside.id,
      terminalFocus: s.terminalOpen ? s.terminalFocus + 1 : s.terminalFocus,
    }));
  },

  updateTerminal: (id, patch) =>
    set((s) => ({ terminals: s.terminals.map((tab) => (tab.id === id ? { ...tab, ...patch } : tab)) })),
});
