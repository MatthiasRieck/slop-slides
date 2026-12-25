// Dev-only: when the UI runs in a plain browser, fake the Tauri IPC with read-only data
// served by dev/browserPreview.ts, which also stages and unstages the files around a deck, makes and switches branches and lists the commits. Never loaded inside the desktop app.
import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

import type { ExportProgress, TerminalEvent } from "./api";
import { BrowserShell } from "./browserShell";
import { EXPORT_CANCELLED, EXPORT_FILES, EXPORT_PROGRESS } from "./export";
import { tidyInstructions } from "./instructions";
import { PROVIDER_IDS } from "./models";
import { defaultSettings, patchSettings, SETTINGS_CHANGED, type SettingsPatch } from "./settings";
import { loadJson } from "./storage";

/** How long a pretended export waits between two of its progress events, in milliseconds. */
export const MOCK_EXPORT_TICK_MS = 250;
/** How many events each step of a pretended export sends before it is done. */
const MOCK_EXPORT_TICKS = 12;

/** The steps the backend's exports go through, by command, and how long each pretended one is. */
const MOCK_EXPORTS: Record<string, [phase: ExportProgress["phase"], total: number][]> = {
  export_deck: [["writing", 0]],
  export_pdf: [
    ["slides", 12],
    ["writing", 0],
  ],
  export_pptx: [
    ["slides", 12],
    ["pictures", 30],
    ["writing", 0],
  ],
  export_images: [["slides", 12]],
  export_video: [
    ["narration", 4],
    ["video", 1800],
    ["writing", 0],
  ],
};

export function installBrowserMock() {
  mockWindows("main");
  /** The dev server's answer to `/__api/<route>?<query>`; a 404 is an error. */
  const fromServer = async (route: string, query: Record<string, string> = {}) => {
    const res = await fetch(`/__api/${route}?${new URLSearchParams(query)}`);
    if (!res.ok) {
      // What went wrong, when the server says so (git's own words, for a branch).
      const said = res.status === 400 ? ((await res.json()) as { error?: string }).error : undefined;
      throw new Error(said ?? `not found: ${Object.values(query).join(" ") || route}`);
    }
    return res.json();
  };
  /** The app's settings, kept while the page is open: the preview has no file to keep them in. */
  let settings = defaultSettings();
  /** The instructions typed for decks, by deck id, kept while the page is open: the preview writes no deck. */
  const deckInstructions = new Map<string, string>();
  /** The deck `id` as the server reads it, with the instructions typed for it here. */
  const deckFromServer = async (id: string) => {
    const deck = await fromServer("deck", { id });
    return deckInstructions.has(id) ? { ...deck, instructions: deckInstructions.get(id) || null } : deck;
  };
  /** The pretended shells of the open terminals, by id. */
  const shells = new Map<string, BrowserShell>();
  let nextShell = 1;
  /** The pretended export that is running (its run id, and what stops it); null when none is. */
  let exporting: { run: string; stop: () => void } | null = null;
  const running = () => exporting;
  /** The runs cancelled before they started: they fail as cancelled as soon as they do. */
  const cancelled = new Set<string>();
  /**
   * Pretends to export: nothing is written, but the steps of `command` go by with their progress
   * events, a few seconds each, until done or cancelled, so the preview shows an export running.
   * As the backend's, it is known by its `run`: its events name it, and only its own cancel stops it.
   */
  const pretendExport = async (command: string, run: string) => {
    if (cancelled.delete(run)) throw new Error(EXPORT_CANCELLED);
    if (exporting) throw new Error("an export is already running");
    let stopped = false;
    const job = {
      run,
      stop: () => {
        stopped = true;
      },
    };
    exporting = job;
    try {
      for (const [phase, total] of MOCK_EXPORTS[command] ?? []) {
        for (let tick = 0; tick <= (total > 0 ? MOCK_EXPORT_TICKS : 1); tick++) {
          if (stopped) throw new Error(EXPORT_CANCELLED);
          const done = Math.round((total * tick) / MOCK_EXPORT_TICKS);
          void emit(EXPORT_PROGRESS, { run, phase, done, total } satisfies ExportProgress);
          await new Promise((resolve) => setTimeout(resolve, MOCK_EXPORT_TICK_MS));
        }
      }
      if (stopped) throw new Error(EXPORT_CANCELLED);
      return command === "export_images" ? 12 : null;
    } finally {
      if (exporting === job) exporting = null;
    }
  };
  mockIPC(
    async (cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      switch (cmd) {
        // The library is the only folder the preview can open; one the settings name is only shown.
        case "library_folder":
          return settings.libraryFolder ?? fromServer("library");
        case "recent_workspaces":
        case "recent_decks":
          return [];
        case "open_workspace": {
          const path = String(a.path);
          return { path, name: path.split("/").pop() };
        }
        case "list_dir":
          return fromServer("dir", { path: String(a.path) });
        case "open_file":
          return fromServer("open", { path: String(a.path) });
        case "read_file_text":
          return fromServer("file-text", { path: String(a.path) });
        case "open_deck":
        case "load_deck":
          return deckFromServer(String(a.id));
        case "set_deck_instructions":
          deckInstructions.set(String(a.id), tidyInstructions(String(a.instructions)));
          return deckFromServer(String(a.id));
        case "list_providers":
          return [
            {
              id: "claude",
              installed: true,
              path: "/mock/claude",
              models: [
                {
                  id: "claude-opus-5-5",
                  label: "Claude Opus 5.5",
                  isDefault: true,
                  efforts: ["low", "medium", "high", "xhigh", "max"],
                  defaultEffort: "medium",
                  contextWindows: ["200k", "1m"],
                  defaultContextWindow: "1m",
                },
                {
                  id: "claude-sonnet-5",
                  label: "Claude Sonnet 5",
                  isDefault: false,
                  efforts: ["low", "medium", "high", "xhigh", "max"],
                  defaultEffort: "medium",
                  contextWindows: ["200k", "1m"],
                  defaultContextWindow: "200k",
                },
              ],
              error: null,
              version: "2.1.0",
              auth: "signedIn",
            },
            { id: "codex", installed: false, path: null, models: [], error: null, version: null, auth: "unknown" },
            {
              id: "copilot",
              installed: true,
              path: "/mock/copilot",
              models: [
                {
                  id: "gpt-6-astra",
                  label: "GPT-6 Astra",
                  isDefault: false,
                  efforts: ["low", "medium", "high"],
                  defaultEffort: "medium",
                  contextWindows: [],
                  defaultContextWindow: null,
                },
                {
                  id: "claude-sonnet-5",
                  label: "Claude Sonnet 5",
                  isDefault: false,
                  efforts: [],
                  defaultEffort: null,
                  contextWindows: [],
                  defaultContextWindow: null,
                },
              ],
              error: null,
              version: "1.0.4",
              auth: "signedIn",
            },
          ];
        case "get_settings":
          return settings;
        case "update_settings": {
          const next = patchSettings(settings, a.patch as SettingsPatch);
          if (!PROVIDER_IDS.some((id) => next.providers[id].enabled)) {
            throw new Error("At least one provider has to stay on.");
          }
          settings = next;
          void emit(SETTINGS_CHANGED, settings);
          return settings;
        }
        case "busy_providers":
          return [];
        case "check_environment":
          return [
            { id: "git", ok: true, detail: "/usr/bin/git" },
            { id: "mcpConfig", ok: true, detail: "No ~/.slopslides/mcp.json; nothing to load." },
          ];
        case "agent_running":
          return false;
        case "list_templates":
          return (await fetch("/__api/templates")).json();
        case "stage_template":
          return `/home/.slopslides/sessions/preview/templates/${String(a.template)}.html`;
        case "permission_modes":
          if (a.provider === "codex") throw new Error("Codex permissions require the desktop app.");
          return ["ask", "fullAccess"];
        case "lint_deck":
          return [];
        case "deck_in_repository":
          return true;
        case "deck_changes":
          return fromServer("changes", { id: String(a.id) });
        case "stage_file":
        case "unstage_file":
          return fromServer("stage-file", {
            id: String(a.id),
            path: String(a.path),
            staged: String(cmd === "stage_file"),
          });
        case "branches":
          return fromServer("branches", { id: String(a.id) });
        case "create_branch":
        case "switch_branch":
          return fromServer(cmd === "create_branch" ? "create-branch" : "switch-branch", {
            id: String(a.id),
            name: String(a.name),
          });
        case "commit_history":
          return fromServer("history", { id: String(a.id), ...(a.limit ? { limit: String(a.limit) } : {}) });
        case "discard_file":
          throw new Error("Discarding a file is not available in the browser preview.");
        case "save_deck_source":
          throw new Error("Saving is not available in the browser preview.");
        // It would rewrite the deck file, which the preview only reads.
        case "release_pasted_slides":
          throw new Error("Giving pasted slides this deck's style is not available in the browser preview.");
        // Where an export is saved: the preview has no save dialog, and takes the name offered.
        case "plugin:dialog|save":
          return `/preview/${String((a.options as { defaultPath?: string } | undefined)?.defaultPath ?? "deck")}`;
        // The folder slide images go into; any other folder asked for is not picked.
        case "plugin:dialog|open":
          return (a.options as { title?: string } | undefined)?.title === EXPORT_FILES.images.title ? "/preview" : null;
        case "create_image_export_dir":
          return `${String(a.parent)}/slides`;
        case "export_deck":
        case "export_pdf":
        case "export_pptx":
        case "export_images":
        case "export_video":
          return pretendExport(cmd, String(a.run));
        case "cancel_export":
          // That run only; one not started yet is remembered.
          if (running()?.run === a.run) running()?.stop();
          else cancelled.add(String(a.run));
          return null;
        case "abandon_exports":
          // The preview is one window: whatever runs is its own.
          running()?.stop();
          cancelled.clear();
          return null;
        case "open_terminal": {
          const channel = a.onEvent as { onmessage: (event: TerminalEvent) => void };
          const id = String(nextShell++);
          shells.set(id, new BrowserShell((event) => channel.onmessage(event)));
          return id;
        }
        case "write_terminal":
          shells.get(String(a.id))?.type(String(a.text));
          return null;
        case "close_terminal":
          shells.delete(String(a.id));
          return null;
        case "busy_terminals":
          return [];
        case "save_asset":
          return `assets/${String(a.name)}`;
        case "copy_to_clipboard":
        case "copy_slides":
        case "new_window":
        case "present_on":
        case "present_in_windows":
        case "shape_show":
        case "close_presenter_view":
          return null;
        case "list_screens":
        case "screen_previews":
          return [];
        // Nothing is copied in the preview (see `copy_slides`), so its clipboard holds no slides to paste.
        case "paste_slides":
        case "take_pending_folder":
          return null;
        case "paste_from_clipboard":
          return { kind: "nothing" };
        case "read_clipboard_text":
          return "";
        case "find_in_deck":
          return [];
        case "replace_in_deck":
        case "replace_match_in_deck":
          throw new Error("Replacing is not available in the browser preview.");
        case "session_provider":
          return null;
        case "voice_status":
          return { modelReady: false, modelBytes: 190_085_487, downloading: false, recording: false };
        case "download_voice_model":
        case "follow_speech":
        case "start_recording":
        case "start_narration_recording":
          throw new Error("Voice input requires the desktop app.");
        case "speech_status":
          return {
            rendering: null,
            providers: [
              {
                id: "openai",
                name: "OpenAI",
                key: null,
                voices: [{ id: "marin", name: "Marin", description: "Natural, clear voice" }],
              },
              { id: "elevenlabs", name: "ElevenLabs", key: null, voices: [] },
            ],
            languages: [{ id: "en", name: "English" }],
          };
        case "narration_audio":
          return [];
        case "narration_words":
          return null;
        case "render_narration":
        case "time_narration":
        case "set_narration_voice":
        case "set_narration_language":
          throw new Error("Narration requires the desktop app.");
        case "load_chat":
          return loadJson(`mock-chat-${String(a.id)}`, null, (saved) => saved);
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
}
