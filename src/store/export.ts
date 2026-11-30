import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";

import { api, type ExportProgress, type ExportSlide, errorMessage } from "../lib/api";
import {
  EXPORT_CANCELLED,
  EXPORT_FILES,
  EXPORT_PROGRESS,
  type ExportKind,
  type ExportPlan,
  type ExportTracker,
  loadExportOptions,
  reconcileChosen,
  type SlideSelection,
  saveDialogOptions,
  savedText,
  saveExportOptions,
  slidesProblem,
  startTracker,
  toExportSlides,
  trackProgress,
} from "../lib/export";
import { basename, revealLabel } from "../lib/utils";
import { reportingErrorsIn, showErrorIn, showSuccessIn } from "./errors";
import type { AppStore, Slice } from "./types";

/**
 * The deck an export is of, as it was when Export… was pressed: the export stays this deck's
 * whatever is opened meanwhile.
 */
export interface ExportDeck {
  /** The deck file's absolute path. Titles are not unique; this is. */
  id: string;
  title: string;
}

/** An export that waits for the save dialog to say where it goes. Nothing runs yet. */
export interface ExportAsking {
  /** The id made for this export (see `ExportRun.run`). */
  run: string;
  kind: ExportKind;
  deck: ExportDeck;
}

/** The export under way: what it writes, and how far it has got. */
export interface ExportRun {
  /** The id made for this export: the backend's job and its progress events are known by it. */
  run: string;
  kind: ExportKind;
  /** The deck exported, which need not be the one open by now. */
  deck: ExportDeck;
  /** The file it writes; for images, the folder they go into (their parent until that folder is made). */
  dest: string;
  /** Its progress events so far (see `exportStatus` in ../lib/export.ts for what to show of them). */
  tracker: ExportTracker;
}

/** How the last export ended, for the dialog that was open when it did: saved, or why not. */
export type ExportResult =
  | {
      kind: ExportKind;
      /** The deck that was exported. */
      deck: ExportDeck;
      /** The file saved; for images, their folder. */
      dest: string;
      /** How long it took, in milliseconds. */
      tookMs: number;
      /** How many images were saved, for an export of images. */
      images?: number;
    }
  | {
      kind: ExportKind;
      /** The deck that was to be exported. */
      deck: ExportDeck;
      /** What went wrong, after what a failure of the format says first: "Could not save the PDF: disk full". */
      error: string;
    };

/** Exporting the deck: the dialog that asks how, and the export that runs. */
export interface ExportSlice {
  /** The format the export dialog shows; null while it is closed. */
  exportDialog: ExportKind | null;
  /**
   * The slides chosen in the dialog, for every format alike (see `SlideSelection` in
   * ../lib/export.ts): null, every slide that is not hidden, until some are chosen by hand, and
   * again each time the dialog opens. Kept as the deck is: when its slides change, the chosen ones
   * are found again and those deleted drop out; another deck starts from null.
   */
  exportChosen: SlideSelection;
  /** The export waiting for the save dialog's answer; null when none is. */
  exportAsking: ExportAsking | null;
  /** The export under way; null when none is. One runs at a time, and goes on with the dialog closed. */
  exportRun: ExportRun | null;
  /** How the last export ended while the dialog was open, for it to show; null once it is closed, or cancelled. */
  exportResult: ExportResult | null;

  /** Opens the export dialog on `kind`, or on the format exported last; open already, it goes to it. */
  openExport: (kind?: ExportKind) => void;
  /** Closes the dialog and forgets how the last export ended, and the slides chosen. An export under way goes on. */
  closeExport: () => void;
  /** Forgets how the last export ended, for the dialog to ask for another. */
  clearExportResult: () => void;
  /** Chooses the slides to export (see `selectAll` and the like in ../lib/export.ts); null is the default again. */
  chooseExportSlides: (chosen: SlideSelection) => void;
  /**
   * Exports the open deck as `plan` says: the slides chosen (`exportChosen`), to where the save
   * dialog it opens says (a file; for images, the folder theirs is made in). The deck and its
   * slides are taken as they are at the call, before the save dialog opens, and the whole export
   * is of them: whatever is opened or chosen meanwhile, that deck is exported, under its name.
   *
   * Does nothing while another export runs or asks where to save, nor when the save dialog is
   * dismissed. Its progress is in `exportRun`, and the format is remembered. Saved with the dialog
   * open, `exportResult` says so; with it closed, a toast does, with a button to show the file in
   * its folder. A failure goes the same two ways. A cancelled export (see `cancelExport`) ends
   * without a word.
   */
  startExport: (plan: ExportPlan) => Promise<void>;
  /**
   * Stops the export this window started, wherever it has got: still asking where to save or
   * getting ready, it never reaches the backend; under way, the backend is asked to stop that run.
   * `startExport` then ends quietly.
   */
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

/** The export this window has started and not yet seen end. */
interface Job {
  run: string;
  /** Cancel was pressed. */
  cancelled: boolean;
  /** The backend has been given the run, or is about to be: a cancel has to reach it there. */
  sent: boolean;
}

/** Has the backend write `plan` for the job; `at` is told the folder images go into. Resolves to how many images it saved, if any. */
async function write(
  job: Job,
  deck: ExportDeck,
  plan: ExportPlan,
  slides: ExportSlide[],
  dest: string,
  at: (dest: string) => void,
): Promise<number | undefined> {
  const { run } = job;
  switch (plan.kind) {
    case "html":
      await api.exportDeck(run, deck.id, dest, { ...plan.options, slides });
      return undefined;
    case "pdf":
      await api.exportPdf(run, deck.id, dest, { slides });
      return undefined;
    case "pptx":
      await api.exportPptx(run, deck.id, dest, { ...plan.options, slides });
      return undefined;
    case "video":
      await api.exportVideo(run, deck.id, dest, plan.options, slides);
      return undefined;
    case "images": {
      const dir = await api.createImageExportDir(deck.id, dest);
      at(dir);
      // Cancelled meanwhile, the export is still asked for: the backend, which knows of the
      // cancel, fails it at once and takes the folder just made away again.
      return api.exportImages(run, deck.id, dir, { ...plan.options, slides });
    }
  }
}

export const createExportSlice: Slice<ExportSlice> = (set, get, app) => {
  /**
   * This window's exports that have not ended, by run: the one the state shows (`exportAsking`,
   * then `exportRun`) is the one a cancel is for.
   */
  const jobs = new Map<string, Job>();

  // The slides chosen are slides of the deck as it is: found again when it changes.
  app.subscribe((state, before) => {
    if (state.deck === before.deck || state.exportChosen === null) return;
    const same = state.deck && before.deck && state.deck.id === before.deck.id;
    set({ exportChosen: same ? reconcileChosen(state.deck?.slides ?? [], state.exportChosen) : null });
  });

  return {
    exportDialog: null,
    exportChosen: null,
    exportAsking: null,
    exportRun: null,
    exportResult: null,

    openExport: (kind) =>
      set((s) => ({
        exportDialog: kind ?? loadExportOptions().kind,
        // Asked anew each time it opens; kept from one format to the next.
        ...(s.exportDialog === null && { exportChosen: null }),
      })),

    closeExport: () => set({ exportDialog: null, exportResult: null, exportChosen: null }),

    clearExportResult: () => set({ exportResult: null }),

    chooseExportSlides: (exportChosen) => set({ exportChosen }),

    startExport: async (plan) => {
      const opened = get().deck;
      if (!opened || get().exportRun || get().exportAsking) return;
      // The deck, as it is at the press: nothing after this reads the store for what to export.
      const deck: ExportDeck = { id: opened.id, title: opened.title };
      const problem = slidesProblem(opened.slides, get().exportChosen);
      if (problem) {
        showErrorIn(app, problem);
        return;
      }
      const slides = toExportSlides(opened, get().exportChosen);
      const { kind } = plan;
      const { failure } = EXPORT_FILES[kind];
      const mine: Job = { run: crypto.randomUUID(), cancelled: false, sent: false };
      jobs.set(mine.run, mine);
      set({ exportAsking: { run: mine.run, kind, deck } });

      let dest: string | string[] | null = null;
      try {
        const file = saveDialogOptions(kind, deck.title);
        dest = file ? await save(file) : await open({ directory: true, title: EXPORT_FILES[kind].title });
      } catch (error) {
        showErrorIn(app, error);
      }
      // Nowhere to save, or cancelled while the save dialog was up: no export starts.
      if (!dest || Array.isArray(dest) || mine.cancelled) {
        jobs.delete(mine.run);
        set({ exportAsking: null });
        return;
      }

      const startedAt = Date.now();
      saveExportOptions({ ...loadExportOptions(), kind });
      set({
        exportAsking: null,
        exportRun: { run: mine.run, kind, deck, dest, tracker: startTracker(startedAt) },
        exportResult: null,
      });
      /** Changes the run shown, while it is still this one. */
      const update = (change: (run: ExportRun) => Partial<ExportRun>) =>
        set((s) => (s.exportRun?.run === mine.run ? { exportRun: { ...s.exportRun, ...change(s.exportRun) } } : s));
      let unlisten = () => {};
      // How it ended: saved, failed, or (null) cancelled.
      let result: ExportResult | null = null;
      try {
        // Every window hears every export's events: only this run's are this export's.
        unlisten = await listen<ExportProgress>(EXPORT_PROGRESS, ({ payload }) => {
          if (payload.run !== mine.run) return;
          update((run) => ({ tracker: trackProgress(run.tracker, payload, Date.now()) }));
        });
        // Cancelled before the backend heard of it, it never does.
        if (!mine.cancelled) {
          mine.sent = true;
          let saved = dest;
          const images = await write(mine, deck, plan, slides, dest, (dir) => {
            saved = dir;
            update(() => ({ dest: dir }));
          });
          result = { kind, deck, dest: saved, tookMs: Date.now() - startedAt, ...(images !== undefined && { images }) };
        }
      } catch (error) {
        const message = errorMessage(error);
        // Cancelled, it ends without a word, also when something else failed first on the way
        // (the images' folder could not be made): the export was not wanted any more.
        if (message !== EXPORT_CANCELLED && !mine.cancelled) result = { kind, deck, error: failure + message };
      } finally {
        unlisten();
        jobs.delete(mine.run);
      }
      // The dialog shows how it ended; closed meanwhile, a toast does.
      const shown = get().exportDialog !== null;
      set((s) => ({ ...(s.exportRun?.run === mine.run && { exportRun: null }), exportResult: shown ? result : null }));
      if (shown || !result) return;
      if ("error" in result) showErrorIn(app, result.error);
      else {
        const { dest: path } = result;
        showSuccessIn(app, savedText(path, result.images), {
          label: revealLabel,
          run: () => void revealSavedIn(app, path),
        });
      }
    },

    cancelExport: async () => {
      const shown = get().exportRun ?? get().exportAsking;
      const mine = shown && jobs.get(shown.run);
      if (!mine) return;
      mine.cancelled = true;
      // Not with the backend yet, it is stopped here, before it gets there.
      if (mine.sent) await reportingErrorsIn(app, () => api.cancelExport(mine.run));
    },
  };
};
