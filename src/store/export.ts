import { listen } from "@tauri-apps/api/event";
import { revealItemInDir } from "@tauri-apps/plugin-opener";

import { api, type ExportProgress, errorMessage } from "../lib/api";
import {
  EXPORT_CANCELLED,
  EXPORT_FILES,
  EXPORT_PROGRESS,
  type ExportKind,
  type ExportRequest,
  type ExportTracker,
  loadExportOptions,
  savedText,
  saveExportOptions,
  startTracker,
  trackProgress,
} from "../lib/export";
import { basename, revealLabel } from "../lib/utils";
import { reportingErrorsIn, showErrorIn, showSuccessIn } from "./errors";
import type { AppStore, Slice } from "./types";

/** The export under way: what it writes, and how far it has got. */
export interface ExportRun {
  kind: ExportKind;
  /** The file it writes; for images, the folder they go into (their parent until that folder is made). */
  dest: string;
  /** When it started, as `Date.now()` gives it. */
  startedAt: number;
  /** Its progress events so far (see `exportStatus` in ../lib/export.ts for what to show of them). */
  tracker: ExportTracker;
}

/** How the last export ended, for the dialog that was open when it did: saved, or why not. */
export type ExportResult =
  | {
      kind: ExportKind;
      /** The file saved; for images, their folder. */
      dest: string;
      /** How long it took, in milliseconds. */
      tookMs: number;
      /** How many images were saved, for an export of images. */
      images?: number;
    }
  | {
      kind: ExportKind;
      /** What went wrong, after what a failure of the format says first: "Could not save the PDF: disk full". */
      error: string;
    };

/** Exporting the deck: the dialog that asks how, and the export that runs. */
export interface ExportSlice {
  /** The format the export dialog shows; null while it is closed. */
  exportDialog: ExportKind | null;
  /** The export under way; null when none is. One runs at a time, and goes on with the dialog closed. */
  exportRun: ExportRun | null;
  /** How the last export ended while the dialog was open, for it to show; null once it is closed, or cancelled. */
  exportResult: ExportResult | null;

  /** Opens the export dialog on `kind`, or on the format exported last; open already, it goes to it. */
  openExport: (kind?: ExportKind) => void;
  /** Closes the dialog and forgets how the last export ended. An export under way goes on. */
  closeExport: () => void;
  /** Forgets how the last export ended, for the dialog to ask for another. */
  clearExportResult: () => void;
  /**
   * Exports the open deck as `request` says, following its progress in `exportRun`, and remembers
   * the format. Does nothing while another export runs. Saved with the dialog open, `exportResult`
   * says so; with it closed, a toast does, with a button to show the file in its folder. A failure
   * goes the same two ways. A cancelled export (see `cancelExport`) ends without a word.
   */
  runExport: (request: ExportRequest) => Promise<void>;
  /** Asks the backend to stop the export under way; `runExport` then ends quietly. */
  cancelExport: () => Promise<void>;
}

/**
 * Shows `path` (a file or a folder) in the system's file manager. That it cannot be shown is said
 * as that, never as a failure to save: the file is there.
 */
export async function revealSavedIn(app: AppStore, path: string): Promise<void> {
  try {
    await revealItemInDir(path);
  } catch (error) {
    showErrorIn(app, error, `${basename(path)} is saved, but it could not be shown in its folder: `);
  }
}

/**
 * Says that an export is saved at `path` (as `text`, or "Saved deck.pdf"), with a button that
 * shows it in its folder: the file manager opens when asked for, not by itself.
 */
export function showSavedIn(app: AppStore, path: string, text = savedText(path)): void {
  showSuccessIn(app, text, { label: revealLabel, run: () => void revealSavedIn(app, path) });
}

/** Has the backend write `request` for deck `id`; `at` is told the folder images go into. Resolves to how many images it saved, if any. */
async function write(id: string, request: ExportRequest, at: (dest: string) => void): Promise<number | undefined> {
  switch (request.kind) {
    case "html":
      await api.exportDeck(id, request.dest, request.options);
      return undefined;
    case "pdf":
      await api.exportPdf(id, request.dest, request.options);
      return undefined;
    case "pptx":
      await api.exportPptx(id, request.dest, request.options);
      return undefined;
    case "video":
      await api.exportVideo(id, request.dest, request.options, request.slides);
      return undefined;
    case "images": {
      const dir = await api.createImageExportDir(id, request.dest);
      at(dir);
      return api.exportImages(id, dir, request.options);
    }
  }
}

export const createExportSlice: Slice<ExportSlice> = (set, get, app) => ({
  exportDialog: null,
  exportRun: null,
  exportResult: null,

  openExport: (kind) => set({ exportDialog: kind ?? loadExportOptions().kind }),

  closeExport: () => set({ exportDialog: null, exportResult: null }),

  clearExportResult: () => set({ exportResult: null }),

  runExport: async (request) => {
    const { deck } = get();
    if (!deck || get().exportRun) return;
    const { kind } = request;
    const { failure } = EXPORT_FILES[kind];
    const startedAt = Date.now();
    saveExportOptions({ ...loadExportOptions(), kind });
    set({ exportRun: { kind, dest: request.dest, startedAt, tracker: startTracker(startedAt) }, exportResult: null });
    const onProgress = (progress: ExportProgress) =>
      set((s) =>
        s.exportRun
          ? { exportRun: { ...s.exportRun, tracker: trackProgress(s.exportRun.tracker, progress, Date.now()) } }
          : s,
      );
    let unlisten = () => {};
    // How it ended: saved, failed, or (null) cancelled.
    let result: ExportResult | null = null;
    try {
      unlisten = await listen<ExportProgress>(EXPORT_PROGRESS, ({ payload }) => onProgress(payload));
      const images = await write(deck.id, request, (dest) =>
        set((s) => (s.exportRun ? { exportRun: { ...s.exportRun, dest } } : s)),
      );
      const dest = get().exportRun?.dest ?? request.dest;
      result = { kind, dest, tookMs: Date.now() - startedAt, ...(images !== undefined && { images }) };
    } catch (error) {
      const message = errorMessage(error);
      if (message !== EXPORT_CANCELLED) result = { kind, error: failure + message };
    } finally {
      unlisten();
    }
    // The dialog shows how it ended; closed meanwhile, a toast does.
    const shown = get().exportDialog !== null;
    set({ exportRun: null, exportResult: shown ? result : null });
    if (shown || !result) return;
    if ("error" in result) showErrorIn(app, result.error);
    else showSavedIn(app, result.dest, savedText(result.dest, result.images));
  },

  cancelExport: async () => {
    if (get().exportRun) await reportingErrorsIn(app, () => api.cancelExport());
  },
});
