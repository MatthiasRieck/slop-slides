// @vitest-environment node
import { expect, it } from "vitest";

import type { TerminalEvent } from "./api";
import { BrowserShell } from "./browserShell";

it("is a shell that echoes, says what it cannot do, and exits", () => {
  let text = "";
  let exit: number | null = null;
  const shell = new BrowserShell((event: TerminalEvent) => {
    if ("exit" in event) exit = event.exit;
    else text += new TextDecoder().decode(event);
  });
  expect(text).toContain("only pretends");
  text = "";
  shell.type("echo hix\x7f\r");
  expect(text).toContain("echo hix\b \b\r\nhi\r\n");
  shell.type("ls\r");
  expect(text).toContain("ls: not available in the browser preview");
  expect(exit).toBeNull();
  shell.type("exit 2\r");
  expect(exit).toBe(2);
});
