import { afterEach, describe, expect, it, vi } from "vitest";

import { defaultSettings, injectedSettings, patchSettings, readSettings, takeInjectedNotice } from "./settings";

afterEach(() => vi.unstubAllGlobals());

describe("readSettings", () => {
  it("keeps what is known and takes the default for the rest", () => {
    expect(readSettings(undefined)).toEqual(defaultSettings());
    expect(readSettings("dark")).toEqual(defaultSettings());
    expect(readSettings({ appearance: "light", more: 1 })).toEqual({ ...defaultSettings(), appearance: "light" });
    expect(
      readSettings({ rewind: "always", providers: { copilot: { enabled: false }, other: { enabled: false } } }),
    ).toEqual({
      ...defaultSettings(),
      providers: { claude: { enabled: true }, codex: { enabled: true }, copilot: { enabled: false } },
    });
  });

  it("turns every provider on when none is", () => {
    const off = { enabled: false };
    expect(readSettings({ providers: { claude: off, codex: off, copilot: off } }).providers).toEqual(
      defaultSettings().providers,
    );
  });
});

describe("the folder for new decks", () => {
  it("is the default one unless the settings name a folder", () => {
    expect(defaultSettings().libraryFolder).toBeNull();
    expect(readSettings({ libraryFolder: " H:\\Decks " }).libraryFolder).toBe("H:\\Decks");
    for (const none of [null, "", "   ", 7, ["/decks"]]) {
      expect(readSettings({ libraryFolder: none }).libraryFolder).toBeNull();
    }
  });
});

describe("the template sources", () => {
  it("are none unless the settings name folders or repositories, each once", () => {
    expect(defaultSettings().templateSources).toEqual([]);
    const repo = "https://example.com/acme/templates.git#main";
    expect(readSettings({ templateSources: [" /shared/templates ", repo, "/shared/templates", "", 7] })).toEqual({
      ...defaultSettings(),
      templateSources: ["/shared/templates", repo],
    });
    for (const none of [null, "/shared/templates", { 0: repo }]) {
      expect(readSettings({ templateSources: none }).templateSources).toEqual([]);
    }
  });
});

describe("patchSettings", () => {
  it("changes only what the patch names", () => {
    const settings = defaultSettings();
    expect(patchSettings(settings, {})).toEqual(settings);
    expect(patchSettings(settings, { rewind: "deck", providers: { codex: { enabled: false } } })).toEqual({
      appearance: "system",
      rewind: "deck",
      providers: { claude: { enabled: true }, codex: { enabled: false }, copilot: { enabled: true } },
      libraryFolder: null,
      templateSources: [],
    });
    // The template sources: left alone, or replaced as a whole.
    const linked = patchSettings(settings, { templateSources: ["/shared/templates"] });
    expect(patchSettings(linked, { appearance: "dark" }).templateSources).toEqual(["/shared/templates"]);
    expect(patchSettings(linked, { templateSources: [] }).templateSources).toEqual([]);
    // The folder for new decks: left alone, changed, and put back to the default with null.
    const moved = patchSettings(settings, { libraryFolder: "/Volumes/work/decks" });
    expect(moved.libraryFolder).toBe("/Volumes/work/decks");
    expect(patchSettings(moved, { appearance: "dark" }).libraryFolder).toBe("/Volumes/work/decks");
    expect(patchSettings(moved, { libraryFolder: null }).libraryFolder).toBeNull();
    // The settings patched are left as they were.
    expect(settings).toEqual(defaultSettings());
  });
});

describe("what the backend hands the window", () => {
  it("is read as it stands, each time", () => {
    expect(injectedSettings()).toEqual(defaultSettings());
    vi.stubGlobal("__SLOPSLIDE_SETTINGS__", { settings: { appearance: "dark" }, notice: null });
    expect(injectedSettings().appearance).toBe("dark");
    vi.stubGlobal("__SLOPSLIDE_SETTINGS__", "nonsense");
    expect(injectedSettings()).toEqual(defaultSettings());
  });

  it("has its notice taken once", () => {
    expect(takeInjectedNotice()).toBeNull();
    vi.stubGlobal("__SLOPSLIDE_SETTINGS__", { settings: defaultSettings(), notice: "The settings were reset." });
    expect(takeInjectedNotice()).toBe("The settings were reset.");
    expect(takeInjectedNotice()).toBeNull();
    vi.stubGlobal("__SLOPSLIDE_SETTINGS__", { settings: defaultSettings(), notice: null });
    expect(takeInjectedNotice()).toBeNull();
  });
});
