import { listen } from "@tauri-apps/api/event";

import { type AgentEventEnvelope, api, type WorkspaceChanged } from "../lib/api";
import { wroteAsset } from "../lib/ownAssets";
import { type AppSettings, readSettings, SETTINGS_CHANGED, takeInjectedNotice } from "../lib/settings";
import { basename, dirname } from "../lib/utils";
import { applyAgentEvent } from "./chat";
import { showErrorIn } from "./errors";
import { adoptReview } from "./review";
import { adoptSettings } from "./settings";
import type { AppStore } from "./types";

/**
 * Follows the backend's events: the agent's, changes in the open workspace, changes to the app's
 * settings (made in any window), and a folder opened from Finder.
 */
export async function initEventBridge(app: AppStore) {
  // The settings file could not be read and the app started on the defaults: said once, to stay
  // until dismissed.
  const notice = takeInjectedNotice();
  if (notice) app.getState().showToast("error", notice);
  // What the backend handed the window is as old as the window: a page loaded again asks anew.
  void api.getSettings().then(
    // Not an answer (a backend that has none, as in the browser preview's absence): the settings stay.
    (settings) => {
      if (settings && typeof settings === "object" && !Array.isArray(settings)) {
        adoptSettings(app, readSettings(settings));
      }
    },
    () => {},
  );
  // An export the page before this one started in this window (it was reloaded) has nobody left
  // to follow or cancel it, and would keep every other export waiting: it is given up.
  void api.abandonExports().catch(() => {});
  // Listing Codex models starts its app server; don't hold up the rest of the bridge.
  void app.getState().refreshProviders();
  try {
    // Registered together: the window shows nothing until they are up and the folder is known.
    await Promise.all([
      listen<AgentEventEnvelope>("agent-event", ({ payload }) => {
        if (payload.chat === app.getState().chatKey) applyAgentEvent(app, payload.event);
      }),
      listen<WorkspaceChanged>("workspace-changed", ({ payload }) => {
        if (payload.root === app.getState().workspace?.path) applyWorkspaceChanged(app, payload.paths);
      }),
      listen<AppSettings>(SETTINGS_CHANGED, ({ payload }) => adoptSettings(app, payload)),
      // A folder opened with the app from Finder may be waiting for this window: one opened before
      // the window was up, or one sent to it later.
      listen("folder-pending", () => void openPendingFolder(app)),
    ]);
    await openPendingFolder(app);
  } finally {
    // Whatever came of it, the window now shows what it has: that folder, or the start screen.
    app.setState({ booted: true });
  }
}

/** Opens the folder from Finder waiting for this window, if there is one. */
async function openPendingFolder(app: AppStore) {
  try {
    const path = await api.takePendingFolder();
    if (path) await app.getState().openWorkspace(path);
  } catch (error) {
    showErrorIn(app, error);
  }
}

/** Follows changes in the open workspace: the file tree, the open deck, the open page. */
function applyWorkspaceChanged(app: AppStore, paths: string[]) {
  const { openedFile, preview, deck } = app.getState();
  app.setState((s) => ({ workspaceChange: { paths, rev: (s.workspaceChange?.rev ?? 0) + 1 } }));
  if (preview && paths.includes(preview.path)) app.setState((s) => ({ fileRev: s.fileRev + 1 }));
  if (!openedFile) return;
  if (deck) {
    // The deck's own files, relative to its folder.
    const folder = dirname(openedFile.path);
    const inFolder = folder
      ? paths.filter((p) => p.startsWith(`${folder}/`)).map((p) => p.slice(folder.length + 1))
      : paths;
    return applyDeckChanged(app, inFolder, basename(openedFile.path));
  }
  if (paths.includes(openedFile.path)) app.setState((s) => ({ fileRev: s.fileRev + 1 }));
}

/** How long the deck file stays unchanged before it is reloaded. */
const RELOAD_DELAY = 120;
let reloadTimer: ReturnType<typeof setTimeout> | undefined;

/** `paths` are relative to the deck's folder; `file` is the deck file's name. */
function applyDeckChanged(app: AppStore, paths: string[], file: string) {
  const deckId = app.getState().deck?.id;
  // An asset changed or went: the previews showing it are stale. One the app just wrote itself is
  // new, and a slide shows it only once its markup names it, which loads that slide's preview.
  if (deckId && paths.some((p) => p.startsWith("assets/") && !wroteAsset(deckId, p))) {
    app.setState((s) => ({ assetsRev: s.assetsRev + 1 }));
  }
  if (!paths.includes(file)) return;
  // Edits arrive in bursts while the agent works; reload once they settle.
  clearTimeout(reloadTimer);
  reloadTimer = setTimeout(async () => {
    const { deck } = app.getState();
    if (!deck) return;
    try {
      const next = await api.loadDeck(deck.id);
      const before = new Map(deck.slides.map((s) => [s.id, s.hash]));
      const changed = next.slides.find((s) => before.get(s.id) !== s.hash);
      app.getState().setDeck(next);
      adoptReview(app, next);
      // Follow the agent to the slide it is working on.
      if (changed && app.getState().running) app.setState({ selected: changed.id });
    } catch {
      // The deck file is mid-write; the next change event retries.
    }
  }, RELOAD_DELAY);
}
