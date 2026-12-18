import { describe, expect, it } from "vitest";

import { terminalKey } from "./terminalKeys";

type Held = { ctrl?: boolean; meta?: boolean; shift?: boolean; alt?: boolean };

const pressed =
  (mac: boolean) =>
  (key: string, held: Held = {}) =>
    terminalKey(
      {
        key,
        code: "",
        ctrlKey: !!held.ctrl,
        metaKey: !!held.meta,
        shiftKey: !!held.shift,
        altKey: !!held.alt,
      },
      mac,
    );

describe("the keys of a terminal on Windows and Linux", () => {
  const key = pressed(false);

  it("are the shell's, also where the app has a shortcut on them", () => {
    for (const k of ["a", "Escape", "ArrowDown", "Tab", "?"]) expect(key(k)).toEqual({ kind: "shell" });
    // End of line, clear, next command, save in nano, quit, interrupt.
    for (const k of ["e", "l", "n", "o", "\\", "c", "1", ","])
      expect(key(k, { ctrl: true })).toEqual({ kind: "shell" });
  });

  it("but for the one that hides the panel again", () => {
    expect(key("j", { ctrl: true })).toEqual({ kind: "app" });
    expect(key("j")).toEqual({ kind: "shell" });
  });

  it("copy and paste with Shift", () => {
    expect(key("C", { ctrl: true, shift: true })).toEqual({ kind: "copy" });
    expect(key("V", { ctrl: true, shift: true })).toEqual({ kind: "paste" });
  });
});

describe("the keys of a terminal on macOS", () => {
  const key = pressed(true);

  it("are the app's with ⌘ and the shell's without", () => {
    for (const k of ["e", "\\", "1", "j", "c", "v", ","]) expect(key(k, { meta: true })).toEqual({ kind: "app" });
    for (const k of ["e", "j", "l", "c"]) expect(key(k, { ctrl: true })).toEqual({ kind: "shell" });
    // Option types characters, such as @ on a German keyboard.
    expect(key("@", { alt: true })).toEqual({ kind: "shell" });
  });

  it("go to the ends of the line, delete to its start, clear and select all as in other Mac terminals", () => {
    expect(key("ArrowLeft", { meta: true })).toEqual({ kind: "type", text: "\x01" });
    expect(key("ArrowRight", { meta: true })).toEqual({ kind: "type", text: "\x05" });
    expect(key("Backspace", { meta: true })).toEqual({ kind: "type", text: "\x15" });
    expect(key("k", { meta: true })).toEqual({ kind: "clear" });
    expect(key("a", { meta: true })).toEqual({ kind: "shell" });
  });
});

describe("the keys of the terminals", () => {
  it.each([true, false])("open another and go through them (macOS: %s)", (mac) => {
    const key = pressed(mac);
    expect(key("T", { [mac ? "meta" : "ctrl"]: true, shift: true })).toEqual({ kind: "new" });
    expect(key("Tab", { ctrl: true })).toEqual({ kind: "next" });
    expect(key("Tab", { ctrl: true, shift: true })).toEqual({ kind: "previous" });
  });
});
