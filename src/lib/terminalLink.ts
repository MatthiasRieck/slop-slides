// A terminal's way to its shell in the backend (see src-tauri/src/terminal.rs): what is typed goes
// there in order, and what the shell writes comes back, as fast as the terminal can draw it.
import { api } from "./api";

/** How many bytes are taken in before the backend hears of it; it waits at many times that. */
const ACK_EVERY = 32 * 1024;

export interface TerminalSize {
  cols: number;
  rows: number;
}

/** What the terminal hears of its shell. */
export interface TerminalLinkEvents {
  /** The shell runs, known to the backend as `shell`. */
  started: (shell: string) => void;
  /** The shell wrote `bytes`; `done` is to be called once they are drawn. */
  output: (bytes: Uint8Array, done: () => void) => void;
  /** The shell ended with the exit code `code`. */
  ended: (code: number) => void;
  /** The shell could not be started. */
  failed: (error: unknown) => void;
}

export interface TerminalLink {
  /** Types `text` into the shell; before it runs, that waits for it. */
  type: (text: string) => void;
  resize: (size: TerminalSize) => void;
  /** Ends the shell; nothing is heard of it any more. */
  close: () => void;
}

/** Starts a shell for a terminal of `size`. */
export function openTerminalLink(size: TerminalSize, events: TerminalLinkEvents): TerminalLink {
  let shell: string | null = null;
  let closed = false;
  let typed = "";
  let resized: TerminalSize | null = null;
  let drawn = 0;
  let sending = false;

  // One call at a time: calls on their way together could arrive in another order.
  const send = async () => {
    if (sending || shell === null) return;
    sending = true;
    try {
      while (!closed && (typed || resized)) {
        if (resized) {
          const { cols, rows } = resized;
          resized = null;
          await api.resizeTerminal(shell, cols, rows);
        } else {
          const text = typed;
          typed = "";
          await api.writeTerminal(shell, text);
        }
      }
    } catch {
      // The window's link to the backend is gone, and the shell with it.
    } finally {
      sending = false;
    }
  };

  const acknowledge = () => {
    if (shell === null || closed || drawn < ACK_EVERY) return;
    const bytes = drawn;
    drawn = 0;
    api.ackTerminal(shell, bytes).catch(() => undefined);
  };

  api
    .openTerminal(size.cols, size.rows, (event) => {
      if (closed) return;
      if ("exit" in event) return events.ended(event.exit);
      const bytes = new Uint8Array(event);
      events.output(bytes, () => {
        drawn += bytes.length;
        acknowledge();
      });
    })
    .then(
      (id) => {
        // Closed while the shell was starting.
        if (closed) return void api.closeTerminal(id).catch(() => undefined);
        shell = id;
        events.started(id);
        acknowledge();
        void send();
      },
      (error: unknown) => {
        if (!closed) events.failed(error);
      },
    );

  return {
    type: (text) => {
      typed += text;
      void send();
    },
    resize: (next) => {
      resized = next;
      void send();
    },
    close: () => {
      if (closed) return;
      closed = true;
      if (shell !== null) api.closeTerminal(shell).catch(() => undefined);
    },
  };
}
