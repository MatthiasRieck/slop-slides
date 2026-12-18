// A terminal on the page: xterm.js in the app's colors, with the app's keys, on a shell of its own.
import "@xterm/xterm/css/xterm.css";
import { openUrl } from "@tauri-apps/plugin-opener";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { type ITheme, Terminal } from "@xterm/xterm";

import { api } from "../../lib/api";
import { isMod } from "../../lib/keys";
import { type TerminalKey, terminalKey } from "../../lib/terminalKeys";
import { openTerminalLink, type TerminalLink } from "../../lib/terminalLink";

/** How long a terminal waits for its place on the page before its shell starts at the usual size. */
export const PLACE_TIMEOUT_MS = 300;

/** How many lines that scrolled away are kept. */
const SCROLLBACK = 10_000;

export interface ScreenEvents {
  /** The shell runs, known to the backend as `shell`. */
  started: (shell: string) => void;
  titled: (title: string) => void;
  /** The terminal is done: its shell ended, and the user has seen why if it was none of their doing. */
  done: () => void;
  /** The user asks for another terminal, or for the one beside this one. */
  asked: (what: "new" | "next" | "previous") => void;
}

export interface Screen {
  focus: () => void;
  /** Takes the terminal off the page and ends its shell. */
  dispose: () => void;
}

/** The color tokens of the terminal (src/index.css), by what xterm.js calls them. */
const COLORS: Record<string, string> = {
  background: "--background",
  foreground: "--foreground",
  cursor: "--foreground",
  cursorAccent: "--background",
  selectionBackground: "--term-selection",
  black: "--term-black",
  red: "--term-red",
  green: "--term-green",
  yellow: "--term-yellow",
  blue: "--term-blue",
  magenta: "--term-magenta",
  cyan: "--term-cyan",
  white: "--term-white",
  brightBlack: "--term-bright-black",
  brightRed: "--term-bright-red",
  brightGreen: "--term-bright-green",
  brightYellow: "--term-bright-yellow",
  brightBlue: "--term-bright-blue",
  brightMagenta: "--term-bright-magenta",
  brightCyan: "--term-bright-cyan",
  brightWhite: "--term-bright-white",
};

/** The terminal's colors as the page shows them now. Read off an element in `host`, as tokens name other tokens. */
function theme(host: HTMLElement): ITheme {
  const probe = document.createElement("span");
  host.append(probe);
  const colors = Object.entries(COLORS).map(([name, token]) => {
    probe.style.color = `var(${token})`;
    return [name, getComputedStyle(probe).color];
  });
  probe.remove();
  return Object.fromEntries(colors);
}

/** Opens a link of the terminal in the browser, on a click with ⌘ or Ctrl: a plain one selects. */
function openLink(event: MouseEvent, url: string) {
  if (isMod(event)) void openUrl(url).catch(() => undefined);
}

/** Puts a terminal with a new shell into `host`, which it fills and follows in size. */
export function openScreen(host: HTMLElement, events: ScreenEvents): Screen {
  const term = new Terminal({
    cursorBlink: true,
    fontFamily: getComputedStyle(host).fontFamily || "monospace",
    fontSize: 12,
    lineHeight: 1.2,
    linkHandler: { activate: openLink },
    scrollback: SCROLLBACK,
    theme: theme(host),
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.loadAddon(new WebLinksAddon(openLink));

  let link: TerminalLink | null = null;
  /** The user typed something: the shell's end is their doing. */
  let used = false;
  /** The shell ended by itself, and the next key takes the terminal away. */
  let over = false;

  const say = (text: string) => {
    over = true;
    term.write(`\r\n\x1b[2m${text} Press any key to close the terminal.\x1b[0m`);
  };
  const start = () => {
    link ??= openTerminalLink(
      { cols: term.cols, rows: term.rows },
      {
        started: events.started,
        output: (bytes, done) => term.write(bytes, done),
        ended: (code) => (used ? events.done() : say(`The shell ended with code ${code}.`)),
        failed: (error) => say(`${String(error)}.`),
      },
    );
  };

  const act = (key: TerminalKey) => {
    switch (key.kind) {
      case "new":
      case "next":
      case "previous":
        return events.asked(key.kind);
      case "copy":
        if (term.hasSelection()) void navigator.clipboard.writeText(term.getSelection()).catch(() => undefined);
        return;
      case "paste":
        used = true;
        return void api.readClipboardText().then(
          (text) => term.paste(text),
          () => undefined,
        );
      case "clear":
        return term.clear();
      case "type":
        used = true;
        return term.input(key.text);
    }
  };
  // False: xterm.js does nothing with the key.
  term.attachCustomKeyEventHandler((event) => {
    const key = terminalKey(event);
    if (key.kind === "shell") return true;
    if (key.kind === "app") return false;
    event.preventDefault();
    if (event.type === "keydown") act(key);
    return false;
  });
  // The shell's keys end here; to the rest of the app an arrow would be the next slide.
  const keep = (event: KeyboardEvent) => {
    if (terminalKey(event).kind !== "app") event.stopPropagation();
  };
  host.addEventListener("keydown", keep);

  term.onData((data) => {
    if (over) return events.done();
    link?.type(data);
  });
  // Not told by the data: the terminal answers programs' questions with some as well.
  term.onKey(() => {
    used = true;
  });
  term.onResize((size) => link?.resize(size));
  term.onTitleChange(events.titled);
  term.open(host);

  /** Fits the terminal to its place, where it has one: none while the panel or its tab is hidden. */
  const place = () => {
    if (host.clientWidth === 0 || host.clientHeight === 0) return;
    fit.fit();
    start();
  };
  const placed = new ResizeObserver(place);
  placed.observe(host);
  const timeout = setTimeout(start, PLACE_TIMEOUT_MS);
  const themed = new MutationObserver(() => {
    term.options.theme = theme(host);
  });
  themed.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });

  return {
    focus: () => term.focus(),
    dispose: () => {
      clearTimeout(timeout);
      placed.disconnect();
      themed.disconnect();
      host.removeEventListener("keydown", keep);
      link?.close();
      term.dispose();
    },
  };
}
