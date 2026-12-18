// Dev-only: a pretended shell for the terminals of the browser preview, which has no way to run one.
import type { TerminalEvent } from "./api";

const PROMPT = "\x1b[32mpreview\x1b[0m \x1b[34m~/slides\x1b[0m $ ";

/** A shell that says what is typed back and knows `echo` and `exit`. */
export class BrowserShell {
  private line = "";

  constructor(private readonly tell: (event: TerminalEvent) => void) {
    this.write(`The browser preview has no shell; this one only pretends.\r\n${PROMPT}`);
  }

  private write(text: string) {
    this.tell(new TextEncoder().encode(text).buffer);
  }

  type(text: string) {
    for (const key of text) {
      if (key === "\r") this.run();
      else if (key === "\x7f") {
        if (this.line) this.write("\b \b");
        this.line = this.line.slice(0, -1);
      } else if (key >= " ") {
        this.line += key;
        this.write(key);
      }
    }
  }

  private run() {
    const [command, ...words] = this.line.trim().split(/\s+/);
    this.line = "";
    this.write("\r\n");
    if (command === "exit") return this.tell({ exit: Number(words[0] ?? 0) });
    if (command === "echo") this.write(`${words.join(" ")}\r\n`);
    else if (command) this.write(`${command}: not available in the browser preview\r\n`);
    this.write(PROMPT);
  }
}
