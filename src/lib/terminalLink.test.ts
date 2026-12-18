// @vitest-environment node
import { beforeEach, describe, expect, it, vi } from "vitest";

import { backend, calls, invoke } from "../test/tauri";
import type { TerminalEvent } from "./api";
import { openTerminalLink } from "./terminalLink";

/** A backend whose shell starts when it is told to, and takes what is typed as slowly as it is told to. */
function slowBackend() {
  let tell: (event: TerminalEvent) => void = () => {};
  let start: (id: string) => void = () => {};
  let fail: (error: unknown) => void = () => {};
  const writes: (() => void)[] = [];
  backend({
    open_terminal: ({ onEvent }) => {
      tell = (onEvent as { onmessage: (event: TerminalEvent) => void }).onmessage;
      return new Promise<string>((resolve, reject) => {
        start = resolve;
        fail = reject;
      });
    },
    write_terminal: () => new Promise<void>((resolve) => writes.push(resolve)),
  });
  return {
    start: (id: string) => settleAfter(() => start(id)),
    fail: (error: unknown) => settleAfter(() => fail(error)),
    tell: (event: TerminalEvent) => tell(event),
    /** The shell took what was written last. */
    taken: () => settleAfter(() => writes.shift()!()),
  };
}
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
const settleAfter = (act: () => void) => {
  act();
  return settle();
};

const events = () => ({ started: vi.fn(), output: vi.fn(), ended: vi.fn(), failed: vi.fn() });
const bytes = (length: number) => new Uint8Array(length).buffer;

beforeEach(() => void invoke.mockReset());

describe("a terminal's link to its shell", () => {
  it("keeps what is typed before the shell runs, and sends it in order, one call at a time", async () => {
    const shell = slowBackend();
    const heard = events();
    const link = openTerminalLink({ cols: 80, rows: 24 }, heard);
    expect(calls("open_terminal")[0]).toMatchObject({ cols: 80, rows: 24 });
    link.type("l");
    link.type("s");
    expect(calls("write_terminal")).toEqual([]);
    await shell.start("7");
    expect(heard.started).toHaveBeenCalledWith("7");
    expect(calls("write_terminal")).toEqual([{ id: "7", text: "ls" }]);
    // Typed while that is on its way: it goes after it, together.
    link.type(" -");
    link.type("l\r");
    await settle();
    expect(calls("write_terminal")).toHaveLength(1);
    await shell.taken();
    expect(calls("write_terminal")[1]).toEqual({ id: "7", text: " -l\r" });
  });

  it("sends only the last of several sizes", async () => {
    const shell = slowBackend();
    const link = openTerminalLink({ cols: 80, rows: 24 }, events());
    for (const cols of [81, 82, 90]) link.resize({ cols, rows: 30 });
    await shell.start("1");
    expect(calls("resize_terminal")).toEqual([{ id: "1", cols: 90, rows: 30 }]);
  });

  it("says how much it has drawn, once that is worth a call", async () => {
    const shell = slowBackend();
    const heard = events();
    openTerminalLink({ cols: 80, rows: 24 }, heard);
    // The first output may be there before the shell's id is.
    shell.tell(bytes(20 * 1024));
    heard.output.mock.calls[0]![1]();
    await shell.start("1");
    expect(calls("ack_terminal")).toEqual([]);
    shell.tell(bytes(20 * 1024));
    expect(calls("ack_terminal")).toEqual([]);
    heard.output.mock.calls[1]![1]();
    expect(calls("ack_terminal")).toEqual([{ id: "1", bytes: 40 * 1024 }]);
  });

  it("tells of the shell's end, and of one that did not start", async () => {
    const shell = slowBackend();
    const heard = events();
    openTerminalLink({ cols: 80, rows: 24 }, heard);
    await shell.start("1");
    shell.tell({ exit: 3 });
    expect(heard.ended).toHaveBeenCalledWith(3);

    const other = slowBackend();
    const failing = events();
    openTerminalLink({ cols: 80, rows: 24 }, failing);
    await other.fail("cannot open a terminal: no pty");
    expect(failing.failed).toHaveBeenCalledWith("cannot open a terminal: no pty");
    expect(failing.started).not.toHaveBeenCalled();
  });

  it("ends the shell when it closes, also one that was still starting, and hears nothing after", async () => {
    const shell = slowBackend();
    const heard = events();
    const link = openTerminalLink({ cols: 80, rows: 24 }, heard);
    link.close();
    await shell.start("5");
    expect(calls("close_terminal")).toEqual([{ id: "5" }]);
    expect(heard.started).not.toHaveBeenCalled();
    shell.tell(bytes(1));
    shell.tell({ exit: 0 });
    expect(heard.output).not.toHaveBeenCalled();
    expect(heard.ended).not.toHaveBeenCalled();
    link.close();
    expect(calls("close_terminal")).toHaveLength(1);
  });
});
