import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";

import type { Deck, ExportProgress } from "../lib/api";
import { type ExportPlan, exportStatus, loadExportOptions, selectAll, selectIndexes, selectNone } from "../lib/export";
import { DEFAULT_VIDEO_OPTIONS } from "../lib/video";
import { listen, open as openDialog, revealItemInDir, save } from "../test/tauri";
import { lastError, toastTexts } from "./errors";
import { backend, calls, DECK, freshStore, listeners, resetBackend, type TestStore, withBridge } from "./testing";

beforeEach(() => {
  resetBackend();
  revealItemInDir.mockReset();
  save.mockReset().mockResolvedValue("/out/Talk.pdf");
  openDialog.mockReset().mockResolvedValue("/out");
  localStorage.clear();
  vi.useRealTimers();
});

const PDF = { kind: "pdf" } as const;
/** The deck's slides as an export is given them: `intro`, `#2` and `outro`. */
const SLIDES = DECK.slides.map((s, index) => ({ id: s.id, index, hash: s.hash }));
const TALK = { id: DECK.id, title: "Talk" };
/** Another deck, with a slide of its own. */
const OTHER: Deck = {
  ...DECK,
  id: "/decks/other/deck.html",
  path: "/decks/other/deck.html",
  title: "Other",
  slides: [{ ...DECK.slides[0]!, id: "only", hash: "only-1" }],
};

/** The id of the export the store shows running or asking. */
const runOf = (useApp: TestStore) => (useApp.getState().exportRun ?? useApp.getState().exportAsking)?.run as string;

/** A store with the deck open, and an export command that runs until it is settled by hand. */
async function running(command = "export_pdf") {
  const useApp = await freshStore();
  useApp.setState({ deck: DECK });
  const settle = { finish: (_value?: unknown) => {}, fail: (_reason: unknown) => {} };
  backend({
    [command]: () =>
      new Promise((resolve, reject) => {
        settle.finish = resolve;
        settle.fail = reject;
      }),
    create_image_export_dir: ({ parent }) => `${parent}/Talk`,
  });
  /** A progress event of the export that runs, or of `run`. */
  const progress = (payload: Omit<ExportProgress, "run">, run = runOf(useApp)) =>
    listeners.get("export-progress")?.({ payload: { run, ...payload } });
  return { useApp, settle, progress };
}

/** A save dialog that stays open until it is answered by hand. */
function savePanel() {
  const panel = { answer: (_dest: string | null) => {} };
  save.mockImplementation(() => new Promise((resolve) => (panel.answer = resolve)));
  return panel;
}

describe("the export dialog", () => {
  it("opens on the format asked for, or the one exported last", async () => {
    const useApp = await freshStore();
    expect(useApp.getState().exportDialog).toBeNull();
    useApp.getState().openExport();
    expect(useApp.getState().exportDialog).toBe("html");
    useApp.getState().openExport("video");
    expect(useApp.getState().exportDialog).toBe("video");
    useApp.getState().closeExport();
    expect(useApp.getState().exportDialog).toBeNull();

    useApp.setState({ deck: DECK });
    await useApp.getState().startExport(PDF);
    expect(loadExportOptions().kind).toBe("pdf");
    useApp.getState().openExport();
    expect(useApp.getState().exportDialog).toBe("pdf");
  });

  it("opens from anywhere in the app", async () => {
    const module = await import("../store");
    module.openExport("pptx");
    expect(module.useApp.getState().exportDialog).toBe("pptx");
    module.useApp.getState().closeExport();
  });

  it("closes with the deck", async () => {
    const useApp = await freshStore();
    useApp.setState({
      deck: DECK,
      exportDialog: "pdf",
      exportChosen: selectNone(),
      exportResult: { kind: "pdf", deck: TALK, error: "Could not save" },
    });
    await useApp.getState().closeDeck();
    expect(useApp.getState().exportDialog).toBeNull();
    expect(useApp.getState().exportResult).toBeNull();
    expect(useApp.getState().exportChosen).toBeNull();
  });

  it("forgets how the last export ended when it closes, or when asked to", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, exportDialog: "pdf" });
    await useApp.getState().startExport(PDF);
    expect(useApp.getState().exportResult).toMatchObject({ kind: "pdf", dest: "/out/Talk.pdf" });
    useApp.getState().clearExportResult();
    expect(useApp.getState().exportResult).toBeNull();
    expect(useApp.getState().exportDialog).toBe("pdf");
    await useApp.getState().startExport(PDF);
    useApp.getState().closeExport();
    expect(useApp.getState().exportResult).toBeNull();
  });
});

describe("the slides chosen for an export", () => {
  it("are every slide that is not hidden until some are chosen, and again each time the dialog opens", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    useApp.getState().openExport("pdf");
    expect(useApp.getState().exportChosen).toBeNull();
    useApp.getState().chooseExportSlides(selectIndexes(DECK.slides, [1]));
    expect(useApp.getState().exportChosen).toEqual([SLIDES[1]]);
    useApp.getState().closeExport();
    expect(useApp.getState().exportChosen).toBeNull();
    useApp.getState().chooseExportSlides(selectNone());
    useApp.getState().openExport("pdf");
    expect(useApp.getState().exportChosen).toBeNull();
  });

  it("hold from one format to the next", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    useApp.getState().openExport("pdf");
    useApp.getState().chooseExportSlides(selectIndexes(DECK.slides, [0, 2]));
    useApp.getState().openExport("video");
    expect(useApp.getState().exportDialog).toBe("video");
    expect(useApp.getState().exportChosen).toEqual([SLIDES[0], SLIDES[2]]);
  });

  it("are found again when the deck's slides change, those deleted dropping out", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    useApp.getState().openExport("pdf");
    useApp.getState().chooseExportSlides(selectIndexes(DECK.slides, [1, 2]));
    // A slide comes in at the front: the chosen ones are the same slides, one place on.
    const added = { ...DECK.slides[0]!, id: "new", hash: "new-1" };
    useApp.setState({ deck: { ...DECK, slides: [added, ...DECK.slides] } });
    expect(useApp.getState().exportChosen).toEqual([
      { id: "#2", index: 2, hash: SLIDES[1]!.hash },
      { id: "outro", index: 3, hash: SLIDES[2]!.hash },
    ]);
    // The last one is deleted.
    useApp.setState({ deck: { ...DECK, slides: [added, ...DECK.slides.slice(0, 2)] } });
    expect(useApp.getState().exportChosen).toEqual([{ id: "#2", index: 2, hash: SLIDES[1]!.hash }]);
  });

  it("are another deck's default, not this one's choice", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    useApp.getState().openExport("pdf");
    useApp.getState().chooseExportSlides(selectAll(DECK.slides));
    useApp.setState({ deck: OTHER });
    expect(useApp.getState().exportChosen).toBeNull();
  });

  it("are exported as chosen, in deck order, a hidden one among them too", async () => {
    const useApp = await freshStore();
    const deck = { ...DECK, slides: DECK.slides.map((s, i) => ({ ...s, hidden: i === 1 })) };
    useApp.setState({ deck });
    // Unless chosen otherwise: every slide that is not hidden, as a list.
    await useApp.getState().startExport(PDF);
    expect(calls("export_pdf").at(-1)?.options).toEqual({ slides: [SLIDES[0], SLIDES[2]] });
    useApp.getState().chooseExportSlides(selectIndexes(deck.slides, [2, 1]));
    await useApp.getState().startExport(PDF);
    expect(calls("export_pdf").at(-1)?.options).toEqual({ slides: [SLIDES[1], SLIDES[2]] });
  });

  it("keep the export from starting while none is chosen", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    useApp.getState().chooseExportSlides(selectNone());
    await useApp.getState().startExport(PDF);
    expect(save).not.toHaveBeenCalled();
    expect(calls("export_pdf")).toEqual([]);
    expect(lastError(useApp.getState())).toBe("Choose at least one slide to export.");
    expect(useApp.getState().exportRun).toBeNull();
    // The next one is free to start.
    useApp.getState().chooseExportSlides(null);
    await useApp.getState().startExport(PDF);
    expect(calls("export_pdf")).toHaveLength(1);
  });
});

describe("running an export", () => {
  it.each([
    [
      { kind: "html", options: { notes: false } },
      "/out/Talk.html",
      "export_deck",
      { dest: "/out/Talk.html", options: { notes: false, slides: SLIDES } },
    ],
    [PDF, "/out/Talk.pdf", "export_pdf", { dest: "/out/Talk.pdf", options: { slides: SLIDES } }],
    [
      { kind: "pptx", options: { content: "pictures", notes: true } },
      "/out/Talk.pptx",
      "export_pptx",
      { dest: "/out/Talk.pptx", options: { content: "pictures", notes: true, slides: SLIDES } },
    ],
    [
      { kind: "video", options: DEFAULT_VIDEO_OPTIONS },
      "/out/Talk.mp4",
      "export_video",
      { dest: "/out/Talk.mp4", options: DEFAULT_VIDEO_OPTIONS, slides: SLIDES },
    ],
  ] as [ExportPlan, string, string, Record<string, unknown>][])(
    "asks where to save, then has the backend write a $0.kind file",
    async (plan, dest, command, args) => {
      const useApp = await freshStore();
      useApp.setState({ deck: DECK });
      save.mockResolvedValue(dest);
      await useApp.getState().startExport(plan);
      expect(save).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: dest.split("/").pop() }));
      expect(calls(command)).toEqual([{ run: expect.any(String), id: DECK.id, ...args }]);
      expect(toastTexts(useApp.getState(), "success")).toEqual([`Saved ${dest.split("/").pop()}`]);
      expect(useApp.getState().exportRun).toBeNull();
      expect(useApp.getState().exportAsking).toBeNull();
      expect(loadExportOptions().kind).toBe(plan.kind);
    },
  );

  it("gives every export an id of its own", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    await useApp.getState().startExport(PDF);
    await useApp.getState().startExport(PDF);
    const [first, second] = calls("export_pdf").map((args) => args.run as string);
    expect(first).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/);
    expect(second).toMatch(/^[0-9a-f-]{36}$/);
    expect(second).not.toBe(first);
  });

  it("saves images into a new folder in the one picked, and says how many", async () => {
    const { useApp, settle } = await running("export_images");
    const options = { format: "jpeg", quality: 80, scale: 2 } as const;
    const done = useApp.getState().startExport({ kind: "images", options });
    await vi.waitFor(() => expect(calls("export_images")).toHaveLength(1));
    expect(openDialog).toHaveBeenCalledWith({ directory: true, title: "Choose where to save the slide images" });
    expect(save).not.toHaveBeenCalled();
    const run = runOf(useApp);
    await vi.waitFor(() =>
      expect(calls("export_images")).toEqual([
        { run, id: DECK.id, dir: "/out/Talk", options: { ...options, slides: SLIDES } },
      ]),
    );
    expect(calls("create_image_export_dir")).toEqual([{ id: DECK.id, parent: "/out" }]);
    // Once it is made, the folder is where the export goes.
    expect(useApp.getState().exportRun?.dest).toBe("/out/Talk");
    settle.finish(3);
    await done;
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Saved 3 slide images in Talk"]);
    const toast = useApp.getState().toasts.at(-1)!;
    expect(toast.action?.label).toBe("Show in folder");
    toast.action?.run();
    expect(revealItemInDir).toHaveBeenCalledWith("/out/Talk");
  });

  it("does not export when the save dialog is dismissed, and is free for the next", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    save.mockResolvedValue(null);
    await useApp.getState().startExport(PDF);
    expect(calls("export_pdf")).toEqual([]);
    expect(useApp.getState().exportRun).toBeNull();
    expect(useApp.getState().exportAsking).toBeNull();
    expect(useApp.getState().toasts).toEqual([]);
    // The format is remembered once it is exported, not when it is only asked about.
    expect(loadExportOptions().kind).toBe("html");
    save.mockResolvedValue("/out/Talk.pdf");
    await useApp.getState().startExport(PDF);
    expect(calls("export_pdf")).toHaveLength(1);
  });

  it("asks where to save once, however often it is asked to export meanwhile", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    const panel = savePanel();
    const done = useApp.getState().startExport(PDF);
    expect(useApp.getState().exportAsking).toEqual({ run: expect.any(String), kind: "pdf", deck: TALK });
    // Nothing runs yet.
    expect(useApp.getState().exportRun).toBeNull();
    await useApp.getState().startExport(PDF);
    await useApp.getState().startExport({ kind: "html", options: { notes: true } });
    expect(save).toHaveBeenCalledTimes(1);
    panel.answer(null);
    await done;
    expect(useApp.getState().exportAsking).toBeNull();
  });

  it("reports a save dialog that cannot be opened, and is free for the next", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    save.mockRejectedValue("no dialog");
    await useApp.getState().startExport(PDF);
    expect(lastError(useApp.getState())).toBe("no dialog");
    expect(calls("export_pdf")).toEqual([]);
    expect(useApp.getState().exportAsking).toBeNull();
    save.mockResolvedValue("/out/Talk.pdf");
    await useApp.getState().startExport(PDF);
    expect(calls("export_pdf")).toHaveLength(1);
  });

  describe("of the deck it was asked for", () => {
    it("exports that deck, under its name, though another is opened while the save dialog is up", async () => {
      const { useApp, settle } = await running();
      useApp.getState().openExport("pdf");
      const panel = savePanel();
      const done = useApp.getState().startExport(PDF);
      // The agent opens another deck while the user still picks a folder.
      useApp.setState({ deck: OTHER });
      panel.answer("/out/Talk.pdf");
      await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
      // The first deck, by its file, with its own slides; named after it.
      expect(calls("export_pdf")).toEqual([
        { run: expect.any(String), id: DECK.id, dest: "/out/Talk.pdf", options: { slides: SLIDES } },
      ]);
      expect(save).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: "Talk.pdf" }));
      expect(useApp.getState().exportRun).toMatchObject({ kind: "pdf", deck: TALK });
      settle.finish();
      await done;
      expect(useApp.getState().exportResult).toMatchObject({ kind: "pdf", deck: TALK, dest: "/out/Talk.pdf" });
    });

    it("tells decks with the same title apart by their files", async () => {
      const useApp = await freshStore();
      const twin: Deck = { ...OTHER, title: "Talk" };
      useApp.setState({ deck: twin });
      const panel = savePanel();
      const done = useApp.getState().startExport(PDF);
      useApp.setState({ deck: DECK });
      panel.answer("/out/Talk.pdf");
      await done;
      expect(calls("export_pdf")[0]).toMatchObject({ id: twin.id, options: { slides: [{ id: "only", index: 0 }] } });
    });

    it("exports the slides chosen when it was asked for, whatever is chosen while the save dialog is up", async () => {
      const useApp = await freshStore();
      useApp.setState({ deck: DECK });
      useApp.getState().chooseExportSlides(selectIndexes(DECK.slides, [0]));
      const panel = savePanel();
      const done = useApp.getState().startExport(PDF);
      useApp.getState().chooseExportSlides(selectAll(DECK.slides));
      panel.answer("/out/Talk.pdf");
      await done;
      expect(calls("export_pdf")[0]?.options).toEqual({ slides: [SLIDES[0]] });
    });

    it("makes the images' folder for that deck too", async () => {
      const { useApp, settle } = await running("export_images");
      let answer!: (dest: string | null) => void;
      openDialog.mockImplementation(() => new Promise((resolve) => (answer = resolve)));
      const done = useApp.getState().startExport({ kind: "images", options: { format: "png", quality: 90, scale: 1 } });
      useApp.setState({ deck: OTHER });
      answer("/out");
      await vi.waitFor(() => expect(calls("export_images")).toHaveLength(1));
      expect(calls("create_image_export_dir")).toEqual([{ id: DECK.id, parent: "/out" }]);
      expect(calls("export_images")[0]).toMatchObject({ id: DECK.id, dir: "/out/Talk" });
      settle.finish(3);
      await done;
    });

    it("goes on when its deck is closed", async () => {
      const { useApp, settle } = await running();
      const done = useApp.getState().startExport(PDF);
      await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
      await useApp.getState().closeDeck();
      expect(useApp.getState().exportRun).toMatchObject({ deck: TALK });
      settle.finish();
      await done;
      expect(toastTexts(useApp.getState(), "success")).toEqual(["Saved Talk.pdf"]);
    });
  });

  it("follows the progress of its own run while it runs, and stops listening after", async () => {
    vi.useFakeTimers({ now: 10_000 });
    const off = vi.fn();
    const { useApp, settle, progress } = await running();
    const usual = listen.getMockImplementation();
    listen.mockImplementation(async (name: string, handler: (event: { payload: unknown }) => void) => {
      listeners.set(name, handler);
      return off;
    });
    onTestFinished(() => void listen.mockImplementation(usual!));
    const done = useApp.getState().startExport(PDF);
    // The save dialog answers, and the export starts, with no time passing.
    await vi.advanceTimersByTimeAsync(0);
    expect(calls("export_pdf")).toHaveLength(1);
    expect(useApp.getState().exportRun).toMatchObject({ kind: "pdf", dest: "/out/Talk.pdf", deck: TALK });
    expect(useApp.getState().exportRun?.run).toBe(calls("export_pdf")[0]?.run);
    const status = (now: number) => {
      const run = useApp.getState().exportRun!;
      return exportStatus(run.tracker, run.kind, now);
    };
    expect(status(10_500)).toMatchObject({ phaseLabel: "Getting ready", elapsedMs: 500, percent: null });

    vi.setSystemTime(11_000);
    progress({ phase: "slides", done: 0, total: 10 });
    vi.setSystemTime(14_000);
    progress({ phase: "slides", done: 3, total: 10 });
    expect(status(14_000)).toEqual({
      phaseLabel: "Rendering slide 4 of 10",
      shortLabel: "Slide 4/10",
      percent: 30,
      elapsedMs: 4000,
      remainingMs: 7000,
      remainingOf: "export",
    });
    vi.setSystemTime(15_000);
    progress({ phase: "writing", done: 0, total: 0 });
    expect(status(15_000)).toMatchObject({ phaseLabel: "Writing the file", percent: null, remainingMs: null });

    expect(off).not.toHaveBeenCalled();
    vi.setSystemTime(16_500);
    settle.finish();
    await done;
    expect(off).toHaveBeenCalledOnce();
    expect(useApp.getState().exportRun).toBeNull();
    // What comes after it ended changes nothing.
    progress({ phase: "writing", done: 0, total: 0 }, calls("export_pdf")[0]?.run as string);
    expect(useApp.getState().exportRun).toBeNull();
  });

  it("does not take the progress of another window's export for its own", async () => {
    const { useApp, settle, progress } = await running();
    const done = useApp.getState().startExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    const before = useApp.getState().exportRun;
    progress({ phase: "video", done: 90, total: 100 }, "another-run");
    expect(useApp.getState().exportRun).toBe(before);
    expect(useApp.getState().exportRun?.tracker.progress).toBeNull();
    progress({ phase: "slides", done: 1, total: 3 });
    expect(useApp.getState().exportRun?.tracker.progress).toMatchObject({ phase: "slides", done: 1 });
    settle.finish();
    await done;
  });

  it("tells the open dialog how it ended, in place of a toast", async () => {
    vi.useFakeTimers({ now: 1000 });
    const { useApp, settle } = await running();
    useApp.getState().openExport("pdf");
    const done = useApp.getState().startExport(PDF);
    await vi.advanceTimersByTimeAsync(0);
    expect(calls("export_pdf")).toHaveLength(1);
    vi.setSystemTime(3500);
    settle.finish();
    await done;
    expect(useApp.getState().exportResult).toEqual({ kind: "pdf", deck: TALK, dest: "/out/Talk.pdf", tookMs: 2500 });
    expect(useApp.getState().toasts).toEqual([]);
  });

  it("tells the open dialog how many images it saved, and where", async () => {
    const { useApp, settle } = await running("export_images");
    useApp.getState().openExport("images");
    const done = useApp.getState().startExport({ kind: "images", options: { format: "png", quality: 90, scale: 1 } });
    await vi.waitFor(() => expect(calls("export_images")).toHaveLength(1));
    settle.finish(2);
    await done;
    expect(useApp.getState().exportResult).toEqual({
      kind: "images",
      deck: TALK,
      dest: "/out/Talk",
      tookMs: expect.any(Number),
      images: 2,
    });
  });

  it("says in a toast that it is saved when the dialog was closed meanwhile", async () => {
    const { useApp, settle } = await running();
    useApp.getState().openExport("pdf");
    const done = useApp.getState().startExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    useApp.getState().closeExport();
    // It goes on without its dialog.
    expect(useApp.getState().exportRun).not.toBeNull();
    settle.finish();
    await done;
    expect(useApp.getState().exportResult).toBeNull();
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Saved Talk.pdf"]);
  });

  it.each([
    [{ kind: "html", options: { notes: true } }, "Could not save the HTML file: "],
    [{ kind: "pdf" }, "Could not save the PDF: "],
    [{ kind: "pptx", options: { content: "elements", notes: true } }, "Could not save the PowerPoint file: "],
    [{ kind: "images", options: { format: "png", quality: 90, scale: 1 } }, "Could not save the slide images: "],
    [{ kind: "video", options: DEFAULT_VIDEO_OPTIONS }, "Could not save the video: "],
  ] as [ExportPlan, string][])(
    "reports a $0.kind export that fails, by what it could not save",
    async (plan, failure) => {
      const useApp = await freshStore();
      useApp.setState({ deck: DECK });
      backend({
        export_deck: () => Promise.reject("Permission denied (os error 13)"),
        export_pdf: () => Promise.reject("Permission denied (os error 13)"),
        export_pptx: () => Promise.reject(new Error("Permission denied (os error 13)")),
        create_image_export_dir: () => Promise.reject("Permission denied (os error 13)"),
        export_video: () => Promise.reject("Permission denied (os error 13)"),
      });
      await useApp.getState().startExport(plan);
      expect(lastError(useApp.getState())).toBe(`${failure}Permission denied (os error 13)`);
      expect(toastTexts(useApp.getState(), "success")).toEqual([]);
      expect(useApp.getState().exportRun).toBeNull();
      expect(useApp.getState().exportResult).toBeNull();

      // With the dialog open, it is the dialog that says so.
      useApp.setState({ toasts: [], exportDialog: plan.kind });
      await useApp.getState().startExport(plan);
      expect(useApp.getState().exportResult).toEqual({
        kind: plan.kind,
        deck: TALK,
        error: `${failure}Permission denied (os error 13)`,
      });
      expect(lastError(useApp.getState())).toBeNull();
    },
  );

  it("runs one export at a time", async () => {
    const { useApp, settle } = await running();
    const done = useApp.getState().startExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    await useApp.getState().startExport({ kind: "html", options: { notes: true } });
    expect(save).toHaveBeenCalledTimes(1);
    expect(calls("export_deck")).toEqual([]);
    expect(useApp.getState().exportRun?.kind).toBe("pdf");
    settle.finish();
    await done;
  });

  it("starts a new export clear of the last one's end", async () => {
    const { useApp, settle } = await running();
    useApp.setState({
      exportDialog: "pdf",
      exportResult: { kind: "pdf", deck: TALK, error: "Could not save the PDF: disk full" },
    });
    const done = useApp.getState().startExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    expect(useApp.getState().exportResult).toBeNull();
    settle.finish();
    await done;
  });

  it("does nothing without a deck", async () => {
    const useApp = await freshStore();
    await useApp.getState().startExport(PDF);
    expect(save).not.toHaveBeenCalled();
    expect(calls("export_pdf")).toEqual([]);
    expect(useApp.getState().exportRun).toBeNull();
  });

  it("says a saved file could not be shown, never that it could not be saved", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    revealItemInDir.mockRejectedValue("no file manager");
    await useApp.getState().startExport(PDF);
    useApp.getState().toasts.at(-1)?.action?.run();
    await vi.waitFor(() =>
      expect(lastError(useApp.getState())).toBe(
        "Talk.pdf is saved, but it could not be shown in its folder: no file manager",
      ),
    );
  });
});

describe("cancelling an export", () => {
  it.each([false, true])("stops that run, which ends without a word (dialog open: %s)", async (open) => {
    const { useApp, settle } = await running();
    if (open) useApp.getState().openExport("pdf");
    const done = useApp.getState().startExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    await useApp.getState().cancelExport();
    // Its own run, by its id: no other window's export is stopped by this.
    expect(calls("cancel_export")).toEqual([{ run: calls("export_pdf")[0]?.run }]);
    settle.fail("the export was cancelled");
    await done;
    expect(useApp.getState().toasts).toEqual([]);
    expect(useApp.getState().exportResult).toBeNull();
    expect(useApp.getState().exportRun).toBeNull();
    expect(useApp.getState().exportDialog).toBe(open ? "pdf" : null);
  });

  it("while the save dialog is up, starts no export at all", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    const panel = savePanel();
    const done = useApp.getState().startExport(PDF);
    await useApp.getState().cancelExport();
    // The user then picks a file all the same.
    panel.answer("/out/Talk.pdf");
    await done;
    expect(calls("export_pdf")).toEqual([]);
    // The backend never heard of the run: there is nothing to cancel there.
    expect(calls("cancel_export")).toEqual([]);
    expect(useApp.getState().exportRun).toBeNull();
    expect(useApp.getState().exportAsking).toBeNull();
    expect(useApp.getState().toasts).toEqual([]);
    // And the next export is not the cancelled one.
    save.mockResolvedValue("/out/Talk.pdf");
    await useApp.getState().startExport(PDF);
    expect(calls("export_pdf")).toHaveLength(1);
  });

  it("before the backend has the job, is not lost: the job never gets there", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    // The export waits to hear of its progress before the backend is asked.
    let heard!: (off: () => void) => void;
    const off = vi.fn();
    const usual = listen.getMockImplementation();
    listen.mockImplementation(() => new Promise((resolve) => (heard = resolve)));
    onTestFinished(() => void listen.mockImplementation(usual!));
    const done = useApp.getState().startExport(PDF);
    await vi.waitFor(() => expect(useApp.getState().exportRun).not.toBeNull());
    expect(calls("export_pdf")).toEqual([]);
    await useApp.getState().cancelExport();
    heard(off);
    await done;
    expect(calls("export_pdf")).toEqual([]);
    expect(calls("cancel_export")).toEqual([]);
    expect(off).toHaveBeenCalledOnce();
    expect(useApp.getState().exportRun).toBeNull();
    expect(useApp.getState().exportResult).toBeNull();
    expect(useApp.getState().toasts).toEqual([]);
  });

  it("while the images' folder is being made, reaches the backend, which then fails the export and clears up", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    let made!: (dir: string) => void;
    backend({
      create_image_export_dir: () => new Promise((resolve) => (made = resolve)),
      // The backend remembers a cancel that came before the job.
      export_images: ({ run }) =>
        calls("cancel_export").some((c) => c.run === run) ? Promise.reject("the export was cancelled") : 3,
    });
    const done = useApp.getState().startExport({ kind: "images", options: { format: "png", quality: 90, scale: 1 } });
    await vi.waitFor(() => expect(calls("create_image_export_dir")).toHaveLength(1));
    await useApp.getState().cancelExport();
    const run = runOf(useApp);
    expect(calls("cancel_export")).toEqual([{ run }]);
    made("/out/Talk");
    await done;
    // Asked for all the same, so that the backend takes the empty folder away again.
    expect(calls("export_images")).toMatchObject([{ run, dir: "/out/Talk" }]);
    expect(useApp.getState().toasts).toEqual([]);
    expect(useApp.getState().exportRun).toBeNull();
  });

  it("ends without a word when it was cancelled and then fails for another reason", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    let failed!: (reason: string) => void;
    backend({ create_image_export_dir: () => new Promise((_, reject) => (failed = reject)) });
    const done = useApp.getState().startExport({ kind: "images", options: { format: "png", quality: 90, scale: 1 } });
    await vi.waitFor(() => expect(calls("create_image_export_dir")).toHaveLength(1));
    await useApp.getState().cancelExport();
    failed("the folder cannot be written to");
    await done;
    expect(calls("export_images")).toEqual([]);
    expect(useApp.getState().toasts).toEqual([]);
    expect(useApp.getState().exportResult).toBeNull();
    expect(useApp.getState().exportRun).toBeNull();
    // Not cancelled, the same failure is said.
    const again = useApp.getState().startExport({ kind: "images", options: { format: "png", quality: 90, scale: 1 } });
    await vi.waitFor(() => expect(calls("create_image_export_dir")).toHaveLength(2));
    failed("the folder cannot be written to");
    await again;
    expect(lastError(useApp.getState())).toBe("Could not save the slide images: the folder cannot be written to");
  });

  it("has nothing to cancel when no export runs", async () => {
    const useApp = await freshStore();
    await useApp.getState().cancelExport();
    expect(calls("cancel_export")).toEqual([]);
  });

  it("reports a cancel that fails, and can be asked again", async () => {
    const { useApp, settle } = await running();
    const done = useApp.getState().startExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    backend({ cancel_export: () => Promise.reject("no export is running") });
    await useApp.getState().cancelExport();
    expect(lastError(useApp.getState())).toBe("no export is running");
    await useApp.getState().cancelExport();
    expect(calls("cancel_export")).toHaveLength(2);
    settle.finish();
    await done;
  });

  it("says an export is saved that finished before the cancel reached it", async () => {
    const { useApp, settle } = await running();
    const done = useApp.getState().startExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    await useApp.getState().cancelExport();
    settle.finish();
    await done;
    // The file is there: saying nothing would hide it.
    expect(toastTexts(useApp.getState(), "success")).toEqual(["Saved Talk.pdf"]);
  });
});

describe("when the app starts", () => {
  it("gives up the exports the page before it left running in this window", async () => {
    await withBridge();
    expect(calls("abandon_exports")).toEqual([undefined]);
  });

  it("starts all the same when they cannot be given up", async () => {
    const { useApp } = await withBridge({ abandon_exports: () => Promise.reject("unknown command") });
    expect(useApp.getState().booted).toBe(true);
    expect(useApp.getState().toasts).toEqual([]);
  });
});
