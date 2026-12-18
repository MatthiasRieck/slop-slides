// The keys pressed in a terminal: which are the app's, which do something to the terminals, and
// which the shell gets. Nearly all are the shell's, as Ctrl+E, Ctrl+L and Escape mean something there.
import { isMod } from "./keys";
import { shellCommand } from "./shellKeys";
import { isMac } from "./utils";

/** The shortcuts of the terminals, as `formatKeys` specs. They work while the focus is in one. */
export const TERMINAL_SHORTCUTS = {
  new: "mod+shift+t",
  next: "ctrl+tab",
  previous: "ctrl+shift+tab",
} as const;

/** What a key pressed in a terminal does. */
export type TerminalKey =
  /** The program in the terminal gets it. */
  | { kind: "shell" }
  /** One of the app's shortcuts. */
  | { kind: "app" }
  | { kind: "new" | "next" | "previous" | "copy" | "paste" | "clear" }
  /** Typed in its place. */
  | { kind: "type"; text: string };

type Pressed = Pick<KeyboardEvent, "key" | "code" | "metaKey" | "ctrlKey" | "shiftKey" | "altKey">;

/** What macOS moves and deletes by the line with, as the shells know it: Ctrl+A, Ctrl+E and Ctrl+U. */
const MAC_LINE_KEYS: Record<string, string> = { ArrowLeft: "\x01", ArrowRight: "\x05", Backspace: "\x15" };

/**
 * What the key `event` does in a terminal. On macOS the keys with ⌘ are the app's, as no program in
 * a terminal hears of them. Elsewhere Ctrl is what programs listen to, so the app keeps only
 * the key that hides the panel again.
 */
export function terminalKey(event: Pressed, mac = isMac): TerminalKey {
  const { key, code, shiftKey: shift, altKey: alt } = event;
  const mod = isMod(event, mac);
  const letter = key.toLowerCase();
  if (event.ctrlKey && !event.metaKey && !alt && key === "Tab") return { kind: shift ? "previous" : "next" };
  if (mod && shift && !alt && letter === "t") return { kind: "new" };
  if (shellCommand({ key, code, mod, shift, alt }) === "terminal") return { kind: "app" };
  if (!mac) {
    // Ctrl+C and Ctrl+V are the program's, so copying and pasting take Shift, as in other terminals.
    if (mod && shift && !alt && letter === "c") return { kind: "copy" };
    if (mod && shift && !alt && letter === "v") return { kind: "paste" };
    return { kind: "shell" };
  }
  if (!mod || event.ctrlKey) return { kind: "shell" };
  if (!shift && !alt) {
    const text = MAC_LINE_KEYS[key];
    if (text) return { kind: "type", text };
    if (letter === "k") return { kind: "clear" };
    // Selects everything in the terminal, which it does itself.
    if (letter === "a") return { kind: "shell" };
  }
  return { kind: "app" };
}
