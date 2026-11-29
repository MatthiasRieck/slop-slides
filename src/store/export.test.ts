import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";

import type { ExportProgress } from "../lib/api";
import { type ExportRequest, exportStatus, loadExportOptions } from "../lib/export";
import { DEFAULT_VIDEO_OPTIONS } from "../lib/video";
import { listen, revealItemInDir } from "../test/tauri";
import { lastError, toastTexts } from "./errors";
import { backend, calls, DECK, freshStore, listeners, resetBackend } from "./testing";

beforeEach(() => {
  resetBackend();
  revealItemInDir.mockReset();
  localStorage.clear();
  vi.useRealTimers();
});

const PDF = { kind: "pdf", dest: "/out/Talk.pdf", options: { slides: null } } as const;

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
  const progress = (payload: ExportProgress) => listeners.get("export-progress")?.({ payload });
  return { useApp, settle, progress };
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
    await useApp.getState().runExport(PDF);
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
    useApp.setState({ deck: DECK, exportDialog: "pdf", exportResult: { kind: "pdf", error: "Could not save" } });
    await useApp.getState().closeDeck();
    expect(useApp.getState().exportDialog).toBeNull();
    expect(useApp.getState().exportResult).toBeNull();
  });

  it("forgets how the last export ended when it closes, or when asked to", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK, exportDialog: "pdf" });
    await useApp.getState().runExport(PDF);
    expect(useApp.getState().exportResult).toMatchObject({ kind: "pdf", dest: "/out/Talk.pdf" });
    useApp.getState().clearExportResult();
    expect(useApp.getState().exportResult).toBeNull();
    expect(useApp.getState().exportDialog).toBe("pdf");
    await useApp.getState().runExport(PDF);
    useApp.getState().closeExport();
    expect(useApp.getState().exportResult).toBeNull();
  });
});

describe("running an export", () => {
  it.each([
    [
      { kind: "html", dest: "/out/Talk.html", options: { slides: ["intro"], notes: false } },
      "export_deck",
      { dest: "/out/Talk.html", options: { slides: ["intro"], notes: false } },
    ],
    [PDF, "export_pdf", { dest: "/out/Talk.pdf", options: { slides: null } }],
    [
      { kind: "pptx", dest: "/out/Talk.pptx", options: { slides: null, content: "pictures", notes: true } },
      "export_pptx",
      { dest: "/out/Talk.pptx", options: { slides: null, content: "pictures", notes: true } },
    ],
    [
      { kind: "video", dest: "/out/Talk.mp4", options: DEFAULT_VIDEO_OPTIONS, slides: ["intro", "outro"] },
      "export_video",
      { dest: "/out/Talk.mp4", options: DEFAULT_VIDEO_OPTIONS, slides: ["intro", "outro"] },
    ],
  ] as [ExportRequest, string, Record<string, unknown>][])(
    "has the backend write a $0.kind file",
    async (request, command, args) => {
      const useApp = await freshStore();
      useApp.setState({ deck: DECK });
      await useApp.getState().runExport(request);
      expect(calls(command)).toEqual([{ id: DECK.id, ...args }]);
      expect(toastTexts(useApp.getState(), "success")).toEqual([`Saved ${request.dest.split("/").pop()}`]);
      expect(useApp.getState().exportRun).toBeNull();
      expect(loadExportOptions().kind).toBe(request.kind);
    },
  );

  it("saves images into a new folder in the one picked, and says how many", async () => {
    const { useApp, settle } = await running("export_images");
    const options = { slides: null, format: "jpeg", quality: 80, scale: 2 } as const;
    const done = useApp.getState().runExport({ kind: "images", dest: "/out", options });
    expect(useApp.getState().exportRun?.dest).toBe("/out");
    await vi.waitFor(() => expect(calls("export_images")).toEqual([{ id: DECK.id, dir: "/out/Talk", options }]));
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

  it("follows the backend's progress while it runs, and stops listening after", async () => {
    vi.useFakeTimers({ now: 10_000 });
    const off = vi.fn();
    const { useApp, settle, progress } = await running();
    const usual = listen.getMockImplementation();
    listen.mockImplementation(async (name: string, handler: (event: { payload: unknown }) => void) => {
      listeners.set(name, handler);
      return off;
    });
    onTestFinished(() => void listen.mockImplementation(usual!));
    const done = useApp.getState().runExport(PDF);
    expect(useApp.getState().exportRun).toMatchObject({ kind: "pdf", dest: "/out/Talk.pdf", startedAt: 10_000 });
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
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
    progress({ phase: "writing", done: 0, total: 0 });
    expect(useApp.getState().exportRun).toBeNull();
  });

  it("tells the open dialog how it ended, in place of a toast", async () => {
    vi.useFakeTimers({ now: 1000 });
    const { useApp, settle } = await running();
    useApp.getState().openExport("pdf");
    const done = useApp.getState().runExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    vi.setSystemTime(3500);
    settle.finish();
    await done;
    expect(useApp.getState().exportResult).toEqual({ kind: "pdf", dest: "/out/Talk.pdf", tookMs: 2500 });
    expect(useApp.getState().toasts).toEqual([]);
  });

  it("tells the open dialog how many images it saved, and where", async () => {
    const { useApp, settle } = await running("export_images");
    useApp.getState().openExport("images");
    const done = useApp.getState().runExport({
      kind: "images",
      dest: "/out",
      options: { slides: null, format: "png", quality: 90, scale: 1 },
    });
    await vi.waitFor(() => expect(calls("export_images")).toHaveLength(1));
    settle.finish(2);
    await done;
    expect(useApp.getState().exportResult).toEqual({
      kind: "images",
      dest: "/out/Talk",
      tookMs: expect.any(Number),
      images: 2,
    });
  });

  it("says in a toast that it is saved when the dialog was closed meanwhile", async () => {
    const { useApp, settle } = await running();
    useApp.getState().openExport("pdf");
    const done = useApp.getState().runExport(PDF);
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
    ["html", "Could not save the HTML file: "],
    ["pdf", "Could not save the PDF: "],
    ["pptx", "Could not save the PowerPoint file: "],
    ["images", "Could not save the slide images: "],
    ["video", "Could not save the video: "],
  ] as const)("reports a %s export that fails, by what it could not save", async (kind, failure) => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    backend({
      export_deck: () => Promise.reject("Permission denied (os error 13)"),
      export_pdf: () => Promise.reject("Permission denied (os error 13)"),
      export_pptx: () => Promise.reject(new Error("Permission denied (os error 13)")),
      create_image_export_dir: () => Promise.reject("Permission denied (os error 13)"),
      export_video: () => Promise.reject("Permission denied (os error 13)"),
    });
    const request = { kind, dest: "/read-only/Talk", options: {}, slides: null } as never;
    await useApp.getState().runExport(request);
    expect(lastError(useApp.getState())).toBe(`${failure}Permission denied (os error 13)`);
    expect(toastTexts(useApp.getState(), "success")).toEqual([]);
    expect(useApp.getState().exportRun).toBeNull();
    expect(useApp.getState().exportResult).toBeNull();

    // With the dialog open, it is the dialog that says so.
    useApp.setState({ toasts: [], exportDialog: kind });
    await useApp.getState().runExport(request);
    expect(useApp.getState().exportResult).toEqual({ kind, error: `${failure}Permission denied (os error 13)` });
    expect(lastError(useApp.getState())).toBeNull();
  });

  it.each([false, true])("ends a cancelled export without a word (dialog open: %s)", async (open) => {
    const { useApp, settle } = await running();
    if (open) useApp.getState().openExport("pdf");
    const done = useApp.getState().runExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    await useApp.getState().cancelExport();
    expect(calls("cancel_export")).toHaveLength(1);
    settle.fail("the export was cancelled");
    await done;
    expect(useApp.getState().toasts).toEqual([]);
    expect(useApp.getState().exportResult).toBeNull();
    expect(useApp.getState().exportRun).toBeNull();
    expect(useApp.getState().exportDialog).toBe(open ? "pdf" : null);
  });

  it("has nothing to cancel when no export runs", async () => {
    const useApp = await freshStore();
    await useApp.getState().cancelExport();
    expect(calls("cancel_export")).toEqual([]);
  });

  it("reports a cancel that fails", async () => {
    const { useApp, settle } = await running();
    const done = useApp.getState().runExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    backend({ cancel_export: () => Promise.reject("no export is running") });
    await useApp.getState().cancelExport();
    expect(lastError(useApp.getState())).toBe("no export is running");
    settle.finish();
    await done;
  });

  it("runs one export at a time", async () => {
    const { useApp, settle } = await running();
    const done = useApp.getState().runExport(PDF);
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    await useApp.getState().runExport({ kind: "html", dest: "/out/Talk.html", options: { slides: null, notes: true } });
    expect(calls("export_deck")).toEqual([]);
    expect(useApp.getState().exportRun?.kind).toBe("pdf");
    settle.finish();
    await done;
  });

  it("starts a new export clear of the last one's end", async () => {
    const { useApp, settle } = await running();
    useApp.setState({ exportDialog: "pdf", exportResult: { kind: "pdf", error: "Could not save the PDF: disk full" } });
    const done = useApp.getState().runExport(PDF);
    expect(useApp.getState().exportResult).toBeNull();
    await vi.waitFor(() => expect(calls("export_pdf")).toHaveLength(1));
    settle.finish();
    await done;
  });

  it("does nothing without a deck", async () => {
    const useApp = await freshStore();
    await useApp.getState().runExport(PDF);
    expect(calls("export_pdf")).toEqual([]);
    expect(useApp.getState().exportRun).toBeNull();
  });

  it("says a saved file could not be shown, never that it could not be saved", async () => {
    const useApp = await freshStore();
    useApp.setState({ deck: DECK });
    revealItemInDir.mockRejectedValue("no file manager");
    await useApp.getState().runExport(PDF);
    useApp.getState().toasts.at(-1)?.action?.run();
    await vi.waitFor(() =>
      expect(lastError(useApp.getState())).toBe(
        "Talk.pdf is saved, but it could not be shown in its folder: no file manager",
      ),
    );
  });
});
