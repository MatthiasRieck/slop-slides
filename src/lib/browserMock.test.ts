import { clearMocks } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { emit } from "../test/tauri";
import { installBrowserMock, MOCK_EXPORT_TICK_MS } from "./browserMock";
import type { ProviderInfo } from "./models";
import { defaultSettings, SETTINGS_CHANGED } from "./settings";

/** Asks the mocked backend, as `invoke` does in the browser preview. */
const ask = <T>(command: string, args?: Record<string, unknown>) =>
  (
    window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: Record<string, unknown>) => Promise<T> } }
  ).__TAURI_INTERNALS__.invoke(command, args);

beforeEach(installBrowserMock);
afterEach(() => {
  clearMocks();
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
});

it("gives the preview's terminals a pretended shell each", async () => {
  const onmessage = vi.fn();
  const id = await ask<string>("open_terminal", { cols: 80, rows: 24, onEvent: { onmessage } });
  const other = await ask<string>("open_terminal", { cols: 80, rows: 24, onEvent: { onmessage: vi.fn() } });
  expect(other).not.toBe(id);
  onmessage.mockClear();
  await ask("write_terminal", { id, text: "exit\r" });
  expect(onmessage).toHaveBeenLastCalledWith({ exit: 0 });
  onmessage.mockClear();
  await ask("close_terminal", { id });
  await ask("write_terminal", { id, text: "exit\r" });
  expect(onmessage).not.toHaveBeenCalled();
  expect(await ask("busy_terminals")).toEqual([]);
});

describe("the browser preview's settings", () => {
  it("start on the defaults and keep a change while the page is open, telling the window", async () => {
    expect(await ask("get_settings")).toEqual(defaultSettings());
    const changed = await ask("update_settings", {
      patch: { appearance: "dark", providers: { codex: { enabled: false } } },
    });
    expect(changed).toEqual({
      appearance: "dark",
      rewind: "ask",
      providers: { claude: { enabled: true }, codex: { enabled: false }, copilot: { enabled: true } },
      libraryFolder: null,
      instructions: "",
    });
    expect(await ask("get_settings")).toEqual(changed);
    expect(emit).toHaveBeenCalledWith(SETTINGS_CHANGED, changed);
  });

  it("name the folder for new decks, which the library then is", async () => {
    await ask("update_settings", { patch: { libraryFolder: "/Volumes/work/decks" } });
    expect(await ask("library_folder", { create: false })).toBe("/Volumes/work/decks");
    expect(emit).toHaveBeenCalledWith(
      SETTINGS_CHANGED,
      expect.objectContaining({ libraryFolder: "/Volumes/work/decks" }),
    );
  });

  it("keep the custom instructions, tidied as the app keeps them", async () => {
    const changed = await ask("update_settings", { patch: { instructions: " British spelling.\r\nNo emoji.\n" } });
    expect(changed).toEqual({ ...defaultSettings(), instructions: "British spelling.\nNo emoji." });
    expect(await ask("get_settings")).toEqual(changed);
  });

  it("keep a deck's instructions while the page is open, for the deck they were typed for", async () => {
    const served = { id: "/lib/talk/deck.html", title: "Talk", slides: [] };
    const fetched = vi.fn(async (url: string) => {
      const id = new URL(url, "http://localhost").searchParams.get("id");
      return new Response(JSON.stringify({ ...served, id }), { status: 200 });
    });
    vi.stubGlobal("fetch", fetched);
    try {
      expect(await ask("load_deck", { id: served.id })).toEqual(served);
      const saved = await ask("set_deck_instructions", { id: served.id, instructions: " Formal tone.\r\n" });
      expect(saved).toEqual({ ...served, instructions: "Formal tone." });
      expect(await ask("open_deck", { id: served.id })).toEqual(saved);
      expect(await ask("load_deck", { id: "/lib/other/deck.html" })).toEqual({ ...served, id: "/lib/other/deck.html" });
      // Blank text takes them away again.
      expect(await ask("set_deck_instructions", { id: served.id, instructions: " " })).toEqual({
        ...served,
        instructions: null,
      });
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("refuse to turn the last provider off, as the app does", async () => {
    const off = { enabled: false };
    await expect(
      ask("update_settings", { patch: { providers: { claude: off, codex: off, copilot: off } } }),
    ).rejects.toThrow("At least one provider has to stay on.");
    expect(await ask("get_settings")).toEqual(defaultSettings());
  });

  it("have no provider busy, and an environment that is fine", async () => {
    expect(await ask("busy_providers")).toEqual([]);
    expect(await ask("check_environment")).toEqual([
      { id: "git", ok: true, detail: expect.any(String) },
      { id: "mcpConfig", ok: true, detail: "No ~/.slopslides/mcp.json; nothing to load." },
    ]);
  });

  it("say each provider's version and whether it is signed in", async () => {
    const providers = await ask<ProviderInfo[]>("list_providers");
    expect(providers.map((p) => [p.id, p.version === null, p.auth])).toEqual([
      ["claude", false, "signedIn"],
      ["codex", true, "unknown"],
      ["copilot", false, "signedIn"],
    ]);
  });
});

describe("the browser preview's exports", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    emit.mockClear();
  });
  afterEach(() => void vi.useRealTimers());

  /** The progress events sent so far, as `[phase, done, total]`. */
  const sent = () =>
    emit.mock.calls
      .filter(([event]) => event === "export-progress")
      .map(([, p]) => [p.phase, p.done, p.total] as [string, number, number]);

  it("save where the save dialog would have, under the name offered", async () => {
    expect(await ask("plugin:dialog|save", { options: { defaultPath: "Talk.pdf" } })).toBe("/preview/Talk.pdf");
    const images = { options: { directory: true, title: "Choose where to save the slide images" } };
    expect(await ask("plugin:dialog|open", images)).toBe("/preview");
    // Any other folder asked for is not picked.
    expect(await ask("plugin:dialog|open", { options: { directory: true } })).toBeNull();
    expect(await ask("create_image_export_dir", { id: "talk", parent: "/preview" })).toBe("/preview/slides");
  });

  it("go through their steps with progress events that name the run, then are done", async () => {
    const done = ask("export_video", { run: "r1", id: "talk", dest: "/preview/Talk.mp4" });
    await vi.runAllTimersAsync();
    expect(await done).toBeNull();
    const events = sent();
    expect(events[0]).toEqual(["narration", 0, 4]);
    expect([...new Set(events.map(([phase]) => phase))]).toEqual(["narration", "video", "writing"]);
    expect(events).toContainEqual(["narration", 4, 4]);
    expect(events).toContainEqual(["video", 1800, 1800]);
    expect(events.at(-1)).toEqual(["writing", 0, 0]);
    const runs = emit.mock.calls.filter(([event]) => event === "export-progress").map(([, p]) => p.run);
    expect([...new Set(runs)]).toEqual(["r1"]);
  });

  it("say how many images were saved", async () => {
    const done = ask("export_images", { run: "r1", id: "talk", dir: "/preview/slides" });
    await vi.runAllTimersAsync();
    expect(await done).toBe(12);
    expect(sent().at(-1)).toEqual(["slides", 12, 12]);
  });

  it("stop when cancelled, as the backend's do, and leave the next one free to run", async () => {
    const done = ask("export_pdf", { run: "r1", id: "talk", dest: "/preview/Talk.pdf" });
    const failed = expect(done).rejects.toThrow("the export was cancelled");
    await vi.advanceTimersByTimeAsync(MOCK_EXPORT_TICK_MS * 2);
    await ask("cancel_export", { run: "r1" });
    await vi.runAllTimersAsync();
    await failed;
    expect(sent().some(([phase]) => phase === "writing")).toBe(false);

    const next = ask("export_deck", { run: "r2", id: "talk", dest: "/preview/Talk.html" });
    await vi.runAllTimersAsync();
    expect(await next).toBeNull();
  });

  it("are not stopped by the cancel of another run", async () => {
    const done = ask("export_pdf", { run: "r1", id: "talk", dest: "/preview/Talk.pdf" });
    await vi.advanceTimersByTimeAsync(MOCK_EXPORT_TICK_MS);
    await ask("cancel_export", { run: "other" });
    await vi.runAllTimersAsync();
    expect(await done).toBeNull();
  });

  it("fail as cancelled from the start when the cancel came first", async () => {
    await ask("cancel_export", { run: "early" });
    await expect(ask("export_pdf", { run: "early", id: "talk", dest: "/preview/Talk.pdf" })).rejects.toThrow(
      "the export was cancelled",
    );
    expect(sent()).toEqual([]);
    // Once only: the slot is free, and the cancel is spent.
    const next = ask("export_deck", { run: "r2", id: "talk", dest: "/preview/Talk.html" });
    await vi.runAllTimersAsync();
    expect(await next).toBeNull();
  });

  it("are all stopped when the page abandons them, as it does when it loads", async () => {
    const done = ask("export_video", { run: "r1", id: "talk", dest: "/preview/Talk.mp4" });
    const failed = expect(done).rejects.toThrow("the export was cancelled");
    await vi.advanceTimersByTimeAsync(MOCK_EXPORT_TICK_MS);
    expect(await ask("abandon_exports")).toBeNull();
    await vi.runAllTimersAsync();
    await failed;
    const next = ask("export_deck", { run: "r2", id: "talk", dest: "/preview/Talk.html" });
    await vi.runAllTimersAsync();
    expect(await next).toBeNull();
  });

  it("run one at a time", async () => {
    const first = ask("export_pdf", { run: "r1", id: "talk", dest: "/preview/Talk.pdf" });
    await vi.advanceTimersByTimeAsync(MOCK_EXPORT_TICK_MS);
    await expect(ask("export_deck", { run: "r2", id: "talk", dest: "/preview/Talk.html" })).rejects.toThrow(
      "an export is already running",
    );
    await vi.runAllTimersAsync();
    await first;
  });

  it("have nothing to abandon when none runs", async () => {
    expect(await ask("abandon_exports")).toBeNull();
  });
});

describe("the browser preview's slide clipboard", () => {
  it("has no slides to paste, and leaves a pasted slide's styles to the app", async () => {
    expect(await ask("copy_slides", { id: "/lib/talk/deck.html", slides: ["intro"] })).toBeNull();
    // As the app answers with nothing on the clipboard: the rail then pastes nothing and says nothing.
    expect(await ask("paste_slides", { id: "/lib/talk/deck.html", after: "intro" })).toBeNull();
    await expect(ask("release_pasted_slides", { id: "/lib/talk/deck.html", slides: ["intro"] })).rejects.toThrow(
      "Giving pasted slides this deck's style is not available in the browser preview.",
    );
  });
});

describe("the browser preview's files around a deck", () => {
  it("stages and unstages a file through the dev server, and leaves discarding to the app", async () => {
    const fetched = vi.fn(async (_url: string) => ({ ok: true, json: async () => true }));
    vi.stubGlobal("fetch", fetched);
    try {
      await ask("stage_file", { id: "/lib/talk/deck.html", path: "assets/a.png" });
      await ask("unstage_file", { id: "/lib/talk/deck.html", path: "assets/a.png" });
      const asked = fetched.mock.calls.map(([url]) => Object.fromEntries(new URL(url, "http://x").searchParams));
      expect(fetched.mock.calls.every(([url]) => url.startsWith("/__api/stage-file?"))).toBe(true);
      expect(asked).toEqual([
        { id: "/lib/talk/deck.html", path: "assets/a.png", staged: "true" },
        { id: "/lib/talk/deck.html", path: "assets/a.png", staged: "false" },
      ]);
      await expect(ask("discard_file", { id: "/lib/talk/deck.html", path: "assets/a.png" })).rejects.toThrow(
        "not available in the browser preview",
      );
      expect(fetched).toHaveBeenCalledTimes(2);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe("the browser preview's commit graph", () => {
  it("reads the commits through the dev server", async () => {
    const graph = { commits: [], uncommitted: false, hasMore: false };
    const fetched = vi.fn(async (_url: string) => ({ ok: true, json: async () => graph }));
    vi.stubGlobal("fetch", fetched);
    try {
      expect(await ask("commit_history", { id: "/lib/talk/deck.html" })).toEqual(graph);
      await ask("commit_history", { id: "/lib/talk/deck.html", limit: 50 });
      expect(fetched.mock.calls.map(([url]) => url)).toEqual([
        "/__api/history?id=%2Flib%2Ftalk%2Fdeck.html",
        "/__api/history?id=%2Flib%2Ftalk%2Fdeck.html&limit=50",
      ]);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe("the browser preview's branches", () => {
  it("lists, makes and switches them through the dev server", async () => {
    const fetched = vi.fn(async (_url: string) => ({ ok: true, json: async () => true }));
    vi.stubGlobal("fetch", fetched);
    try {
      await ask("branches", { id: "/lib/talk/deck.html" });
      await ask("create_branch", { id: "/lib/talk/deck.html", name: "q3" });
      await ask("switch_branch", { id: "/lib/talk/deck.html", name: "main" });
      expect(fetched.mock.calls.map(([url]) => url)).toEqual([
        "/__api/branches?id=%2Flib%2Ftalk%2Fdeck.html",
        "/__api/create-branch?id=%2Flib%2Ftalk%2Fdeck.html&name=q3",
        "/__api/switch-branch?id=%2Flib%2Ftalk%2Fdeck.html&name=main",
      ]);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("fails with what git said", async () => {
    const refused = { ok: false, status: 400, json: async () => ({ error: "A branch named q3 already exists." }) };
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => refused),
    );
    try {
      await expect(ask("create_branch", { id: "/lib/talk/deck.html", name: "q3" })).rejects.toThrow(
        "A branch named q3 already exists.",
      );
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
