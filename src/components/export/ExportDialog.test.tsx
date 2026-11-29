import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Deck, ExportProgress } from "../../lib/api";
import { DEFAULT_EXPORT_OPTIONS, loadExportOptions, saveExportOptions, startTracker } from "../../lib/export";
import { DEFAULT_VIDEO_OPTIONS, loadVideoOptions, saveVideoOptions } from "../../lib/video";
import { useNarration } from "../../narrationStore";
import { openExport, useApp } from "../../store";
import { lastError, toastTexts } from "../../store/errors";
import { DECK_HTML, deckFor } from "../../test/fixtures";
import { invoke, listen, open as openDialog, revealItemInDir, save } from "../../test/tauri";
import { isOff, tooltipOf } from "../../test/ui";
import { DeckActions } from "../DeckActions";
import { ExportDialog } from "./ExportDialog";

const DECK = deckFor(DECK_HTML);
const ID = "/decks/talk/deck.html";
const unlisten = vi.fn();

/** The deck with the slides at `hidden` (counted from 0) hidden. */
const hiding = (...hidden: number[]): Deck => ({
  ...DECK,
  slides: DECK.slides.map((s, i) => ({ ...s, hidden: hidden.includes(i) })),
});

beforeEach(() => {
  invoke.mockReset().mockResolvedValue(undefined);
  save.mockReset();
  openDialog.mockReset();
  revealItemInDir.mockReset();
  listen.mockReset().mockResolvedValue(unlisten);
  unlisten.mockReset();
  localStorage.removeItem("slopslide.video");
  localStorage.removeItem("slopslide.export");
  useNarration.setState({ speech: null, audio: {}, audioDeck: null, render: null });
  useApp.setState({
    workspace: { path: "/decks", name: "decks" },
    deck: DECK,
    selected: "intro",
    railSelected: [],
    presenting: false,
    toasts: [],
    exportDialog: null,
    exportRun: null,
    exportResult: null,
  });
});

afterEach(() => vi.useRealTimers());

const dialog = () => screen.queryByRole("dialog", { name: "Export" });
const tab = (name: string) => screen.getByRole("tab", { name });
const selected = () => screen.getAllByRole("tab").filter((t) => t.getAttribute("aria-selected") === "true");
/** The name over the pane shown. */
const shown = () => screen.getByRole("heading", { level: 3 }).textContent;
const radio = (name: string | RegExp) => screen.getByRole("radio", { name });
const toggle = (name: string) => screen.getByRole("switch", { name });
const isOn = (name: string) => toggle(name).getAttribute("aria-checked") === "true";
const list = (name: string) => screen.getByRole("combobox", { name }) as HTMLSelectElement;
const range = () => screen.getByRole("textbox", { name: "Slide numbers" }) as HTMLInputElement;
const exportButton = () => screen.getByRole("button", { name: "Export…" }) as HTMLButtonElement;
const summary = () => screen.getByTestId("export-summary").textContent;
const problem = () => screen.queryByRole("alert")?.textContent ?? null;

/** Shows the dialog on `kind`, or on the format exported last. */
async function opened(kind?: Parameters<typeof openExport>[0]) {
  render(<ExportDialog />);
  act(() => openExport(kind));
  await act(async () => {});
}

/** Presses Export…, the save dialog answering `dest`. */
async function exportTo(dest: string | null) {
  save.mockResolvedValue(dest);
  openDialog.mockResolvedValue(dest);
  await act(async () => fireEvent.click(exportButton()));
}

/** The arguments the backend's `command` was last called with. */
const sent = (command: string) => invoke.mock.calls.findLast(([name]) => name === command)?.[1];

describe("ExportDialog", () => {
  it("is not there until exporting is asked for, then opens on the HTML file", async () => {
    render(<ExportDialog />);
    expect(dialog()).toBeNull();
    act(() => openExport());
    expect(dialog()).toBeTruthy();
    expect(screen.getByRole("heading", { level: 2, name: "Export" })).toBeTruthy();
    expect(shown()).toBe("HTML file");
    expect(selected()).toEqual([tab("HTML file")]);
    expect(screen.getByText(/One self-contained file that plays in any browser/)).toBeTruthy();
  });

  it("opens on the format exported last, or on the one asked for", async () => {
    saveExportOptions({ ...DEFAULT_EXPORT_OPTIONS, kind: "pdf" });
    await opened();
    expect(shown()).toBe("PDF");
    act(() => openExport("video"));
    expect(shown()).toBe("Video");
    expect(selected()).toEqual([tab("Video")]);
  });

  it("lists the formats in order, each with what it is for", async () => {
    await opened("html");
    const formats = screen.getByRole("tablist", { name: "Export as" });
    expect(formats.getAttribute("aria-orientation")).toBe("vertical");
    expect(screen.getAllByRole("tab").map((t) => t.textContent)).toEqual([
      "HTML file",
      "PDF",
      "PowerPoint",
      "Images",
      "Video",
    ]);
    for (const [name, what] of [
      ["PDF", /One page per slide/],
      ["PowerPoint", /A PowerPoint file/],
      ["Images", /One image per slide, in a new folder/],
      ["Video", /An MP4 that plays the slides/],
    ] as const) {
      fireEvent.click(tab(name));
      expect(shown()).toBe(name);
      expect(useApp.getState().exportDialog).not.toBe("html");
      expect(screen.getByText(what)).toBeTruthy();
      const pane = screen.getByRole("tabpanel");
      expect(pane.getAttribute("aria-labelledby")).toBe(tab(name).id);
    }
  });

  it("closes on Escape and from its button, but not on a press beside it", async () => {
    await opened("pdf");
    fireEvent.pointerDown(document.body);
    fireEvent.click(document.body);
    expect(dialog()).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(dialog()).toBeNull();
    expect(useApp.getState().exportDialog).toBeNull();
    act(() => openExport("pdf"));
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    expect(dialog()).toBeNull();
  });

  it("is not there without a deck, and does not come back with the next one", () => {
    useApp.setState({ deck: null, exportDialog: "pdf" });
    render(<ExportDialog />);
    expect(dialog()).toBeNull();
    // Closed, not waiting out of sight for a deck to show its options of.
    expect(useApp.getState().exportDialog).toBeNull();
    act(() => useApp.setState({ deck: DECK }));
    expect(dialog()).toBeNull();
  });

  describe("when the deck is closed while its export runs", () => {
    const run = { kind: "video" as const, dest: "/out/Talk.mp4", startedAt: Date.now(), tracker: startTracker(0) };

    it("still shows the progress, with the way to cancel, and no options", () => {
      useApp.setState({ deck: null, exportRun: run, exportDialog: "video" });
      render(<ExportDialog />);
      expect(dialog()).toBeTruthy();
      expect(shown()).toBe("Video");
      expect(screen.getByRole("progressbar", { name: "Talk.mp4" })).toBeTruthy();
      expect(screen.queryByRole("button", { name: "Export…" })).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: "Cancel export" }));
      expect(invoke).toHaveBeenCalledWith("cancel_export");
    });

    it("says how it ended, then closes instead of asking for another", () => {
      useApp.setState({ deck: null, exportRun: run, exportDialog: "video" });
      render(<ExportDialog />);
      act(() =>
        useApp.setState({ exportRun: null, exportResult: { kind: "video", dest: "/out/Talk.mp4", tookMs: 4000 } }),
      );
      expect(screen.getByRole("status").textContent).toBe("Saved Talk.mp4");
      // There is no deck to export as another format.
      expect(isOff(tab("PDF"))).toBe(true);
      fireEvent.click(screen.getByRole("button", { name: "Back to options" }));
      expect(dialog()).toBeNull();
      expect(useApp.getState().exportDialog).toBeNull();
    });

    it("closes once a cancelled export has ended", () => {
      useApp.setState({ deck: null, exportRun: run, exportDialog: "video" });
      render(<ExportDialog />);
      act(() => useApp.setState({ exportRun: null, exportResult: null }));
      expect(dialog()).toBeNull();
      expect(useApp.getState().exportDialog).toBeNull();
    });
  });

  describe("which slides", () => {
    it("exports all slides unless told otherwise, and says how many", async () => {
      await opened("pdf");
      expect(radio("All slides (3)").getAttribute("aria-checked")).toBe("true");
      expect(summary()).toBe("3 slides · pages of 1920 × 1080 px");
      // No slide is hidden: there is nothing to ask about hidden slides.
      expect(screen.queryByRole("switch")).toBeNull();
      await exportTo("/out/Talk.pdf");
      expect(save).toHaveBeenCalledWith({
        title: "Export as PDF",
        defaultPath: "Talk.pdf",
        filters: [{ name: "PDF document", extensions: ["pdf"] }],
      });
      expect(sent("export_pdf")).toEqual({ id: ID, dest: "/out/Talk.pdf", options: { slides: null } });
    });

    it("exports the slide on the stage", async () => {
      useApp.setState({ selected: "#2" });
      await opened("pdf");
      fireEvent.click(radio("Current slide (2)"));
      expect(summary()).toMatch(/^1 slide ·/);
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: ["#2"] });
    });

    it("offers the slides picked in the list only while several are", async () => {
      await opened("pdf");
      expect(screen.queryByRole("radio", { name: /Selected slides/ })).toBeNull();
      act(() => useApp.setState({ railSelected: ["outro", "intro"] }));
      fireEvent.click(radio("Selected slides (2)"));
      expect(summary()).toMatch(/^2 slides ·/);
      await exportTo("/out/Talk.pdf");
      // In the deck's order, whatever order they were picked in.
      expect(sent("export_pdf").options).toEqual({ slides: ["intro", "outro"] });
    });

    it("takes slide numbers as a print dialog does", async () => {
      await opened("pdf");
      expect(range().placeholder).toBe("1-3, 5, 8-");
      // Typing numbers is asking for them.
      fireEvent.change(range(), { target: { value: "1, 3" } });
      expect(radio("Range").getAttribute("aria-checked")).toBe("true");
      expect(summary()).toMatch(/^2 slides ·/);
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: ["intro", "outro"] });
    });

    it("takes a press on the field of numbers as asking for them", async () => {
      await opened("pdf");
      fireEvent.pointerDown(range());
      expect(radio("Range").getAttribute("aria-checked")).toBe("true");
      expect(problem()).toBe("Enter slide numbers or ranges, such as 1-3, 5.");
    });

    it("chooses nothing when Tab passes through the field of numbers", async () => {
      await opened("pdf");
      // Tab from the choices lands on the field, on its way to the Export button.
      act(() => range().focus());
      fireEvent.focus(range());
      expect(document.activeElement).toBe(range());
      expect(radio("All slides (3)").getAttribute("aria-checked")).toBe("true");
      expect(radio("Range").getAttribute("aria-checked")).toBe("false");
      expect(problem()).toBeNull();
      expect(isOff(exportButton())).toBe(false);
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: null });
    });

    it("keeps the arrow keys of the field of numbers to its caret", async () => {
      await opened("pdf");
      // The field is beside the choices, not one of them: their arrow keys are not its.
      expect(range().closest("[role=radiogroup]")).toBeNull();
      expect(within(screen.getByRole("radiogroup", { name: "Slides" })).queryByRole("textbox")).toBeNull();
      fireEvent.change(range(), { target: { value: "1-2" } });
      act(() => range().focus());
      // At the end of the text, where the group would have taken the key for its own.
      range().setSelectionRange(3, 3);
      for (const key of ["ArrowRight", "ArrowDown", "ArrowLeft", "ArrowUp"]) {
        fireEvent.keyDown(range(), { key });
        fireEvent.keyUp(range(), { key });
      }
      expect(document.activeElement).toBe(range());
      expect(radio("Range").getAttribute("aria-checked")).toBe("true");
      expect(summary()).toMatch(/^2 slides ·/);
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: ["intro", "#2"] });
    });

    it("says what is wrong with the numbers in place of the summary, and does not export then", async () => {
      await opened("pdf");
      fireEvent.click(radio("Range"));
      expect(problem()).toBe("Enter slide numbers or ranges, such as 1-3, 5.");
      expect(isOff(exportButton())).toBe(true);
      fireEvent.change(range(), { target: { value: "2-9" } });
      expect(problem()).toBe("There is no slide 9: the deck has 3 slides.");
      expect(range().getAttribute("aria-invalid")).toBe("true");
      expect(screen.queryByTestId("export-summary")).toBeNull();
      expect(isOff(exportButton())).toBe(true);
      // Nor from the keyboard.
      await act(async () => fireEvent.keyDown(range(), { key: "Enter", ctrlKey: true }));
      expect(save).not.toHaveBeenCalled();
      fireEvent.change(range(), { target: { value: "2-" } });
      expect(problem()).toBeNull();
      expect(range().hasAttribute("aria-invalid")).toBe(false);
      expect(isOff(exportButton())).toBe(false);
    });

    it("keeps the slides asked for from one format to the next, and asks anew when opened again", async () => {
      const view = render(<ExportDialog />);
      act(() => openExport("pdf"));
      fireEvent.change(range(), { target: { value: "2" } });
      fireEvent.click(tab("PowerPoint"));
      expect(range().value).toBe("2");
      expect(radio("Range").getAttribute("aria-checked")).toBe("true");
      act(() => useApp.getState().closeExport());
      view.unmount();
      await opened("pdf");
      expect(radio("All slides (3)").getAttribute("aria-checked")).toBe("true");
      expect(range().value).toBe("");
    });

    it("leaves hidden slides out unless they are asked for", async () => {
      useApp.setState({ deck: hiding(1) });
      await opened("pdf");
      expect(isOn("Include hidden slides")).toBe(false);
      expect(screen.getByText(/1 slide is hidden/)).toBeTruthy();
      expect(summary()).toBe("2 slides · 1 hidden slide left out · pages of 1920 × 1080 px");
      await exportTo("/out/Talk.pdf");
      // What the backend exports by itself.
      expect(sent("export_pdf").options).toEqual({ slides: null });
      act(() => useApp.getState().clearExportResult());
      fireEvent.click(toggle("Include hidden slides"));
      expect(summary()).toBe("3 slides (1 hidden) · pages of 1920 × 1080 px");
      expect(loadExportOptions().pdf.hidden).toBe(true);
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: ["intro", "#2", "outro"] });
    });

    it("exports a hidden slide chosen by itself, and none of a deck whose slides are all hidden", async () => {
      useApp.setState({ deck: hiding(0, 1, 2) });
      await opened("pdf");
      expect(problem()).toBe("Every slide is hidden; include hidden slides, or show one.");
      expect(isOff(exportButton())).toBe(true);
      fireEvent.click(radio("Current slide (1)"));
      expect(problem()).toBeNull();
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: ["intro"] });
    });
  });

  describe("an HTML file", () => {
    it("is the whole deck with its notes unless told otherwise", async () => {
      await opened("html");
      expect(isOn("Include speaker notes and narration scripts")).toBe(true);
      expect(summary()).toBe("3 slides · with notes and narration scripts");
      await exportTo("/out/Talk.html");
      expect(sent("export_deck")).toEqual({ id: ID, dest: "/out/Talk.html", options: { slides: null, notes: true } });
    });

    it("leaves the notes out when asked, and remembers that", async () => {
      await opened("html");
      fireEvent.click(toggle("Include speaker notes and narration scripts"));
      expect(summary()).toBe("3 slides · without notes");
      expect(loadExportOptions().html.notes).toBe(false);
      await exportTo("/out/Talk.html");
      expect(sent("export_deck").options).toEqual({ slides: null, notes: false });
    });

    it("keeps hidden slides in the file, where the show skips them, unless told not to", async () => {
      useApp.setState({ deck: hiding(2) });
      await opened("html");
      expect(screen.queryByRole("switch", { name: "Include hidden slides" })).toBeNull();
      expect(isOn("Keep hidden slides in the file")).toBe(true);
      expect(summary()).toMatch(/^3 slides \(1 hidden, which the show skips\)/);
      await exportTo("/out/Talk.html");
      expect(sent("export_deck").options.slides).toBeNull();
      act(() => useApp.getState().clearExportResult());
      fireEvent.click(toggle("Keep hidden slides in the file"));
      expect(summary()).toMatch(/^2 slides · 1 hidden slide left out/);
      await exportTo("/out/Talk.html");
      expect(sent("export_deck").options.slides).toEqual(["intro", "#2"]);
    });
  });

  describe("a PDF", () => {
    it("says that its text stays selectable, and names the pages' size", async () => {
      useApp.setState({
        deck: { ...DECK, size: { width: 21, height: 29.7, unit: "cm", pixelWidth: 794, pixelHeight: 1123 } },
      });
      await opened("pdf");
      expect(screen.getByRole("heading", { level: 4, name: "Text stays selectable" })).toBeTruthy();
      expect(summary()).toBe("3 slides · pages of 21 × 29.7 cm");
    });
  });

  describe("a PowerPoint file", () => {
    it("is made of editable elements with notes unless told otherwise", async () => {
      await opened("pptx");
      expect(radio(/^Editable elements/).getAttribute("aria-checked")).toBe("true");
      expect(screen.getByText(/text needs its fonts installed/)).toBeTruthy();
      expect(screen.getByText(/looks the same everywhere, but cannot be edited/)).toBeTruthy();
      expect(summary()).toBe("3 slides · editable, with notes");
      await exportTo("/out/Talk.pptx");
      expect(sent("export_pptx")).toEqual({
        id: ID,
        dest: "/out/Talk.pptx",
        options: { slides: null, content: "elements", notes: true },
      });
    });

    it("is made of pictures, without notes, of the slides asked for", async () => {
      await opened("pptx");
      fireEvent.click(radio(/^Pictures/));
      fireEvent.click(toggle("Include speaker notes"));
      fireEvent.change(range(), { target: { value: "-2" } });
      expect(summary()).toBe("2 slides · as pictures");
      await exportTo("/out/Talk.pptx");
      expect(sent("export_pptx").options).toEqual({ slides: ["intro", "#2"], content: "pictures", notes: false });
    });

    it("remembers what was picked, for the next time the dialog opens", async () => {
      const view = render(<ExportDialog />);
      act(() => openExport("pptx"));
      fireEvent.click(radio(/^Pictures/));
      expect(loadExportOptions().pptx.content).toBe("pictures");
      act(() => useApp.getState().closeExport());
      view.unmount();
      await opened("pptx");
      expect(radio(/^Pictures/).getAttribute("aria-checked")).toBe("true");
    });
  });

  describe("images", () => {
    const backend = () =>
      invoke.mockImplementation(async (command: string) =>
        command === "create_image_export_dir" ? "/out/Talk" : command === "export_images" ? 3 : undefined,
      );

    it("are PNGs of the slides' size in a new folder unless told otherwise", async () => {
      backend();
      await opened("images");
      expect(radio("PNG").getAttribute("aria-checked")).toBe("true");
      // The quality is a JPEG's.
      expect(screen.queryByRole("heading", { name: "JPEG quality" })).toBeNull();
      expect(list("Size").value).toBe("1");
      expect([...list("Size").options].map((o) => o.textContent)).toEqual([
        "0.5× (960 × 540 px)",
        "1× (1920 × 1080 px)",
        "2× (3840 × 2160 px)",
        "3× (5760 × 3240 px)",
      ]);
      expect(summary()).toBe("3 slides · 3 PNG images of 1920 × 1080 px");
      await exportTo("/out");
      expect(openDialog).toHaveBeenCalledWith({ directory: true, title: "Choose where to save the slide images" });
      expect(save).not.toHaveBeenCalled();
      expect(sent("create_image_export_dir")).toEqual({ id: ID, parent: "/out" });
      expect(sent("export_images")).toEqual({
        id: ID,
        dir: "/out/Talk",
        options: { slides: null, format: "png", quality: 90, scale: 1 },
      });
      expect(screen.getByRole("status").textContent).toBe("Saved 3 slide images in Talk");
    });

    it("are JPEGs of a quality and a size, both remembered", async () => {
      backend();
      await opened("images");
      fireEvent.click(radio("JPEG"));
      expect(screen.getByRole("heading", { name: "JPEG quality" })).toBeTruthy();
      expect(screen.getByTestId("jpeg-quality").textContent).toBe("90");
      const slider = within(screen.getByRole("group", { name: "JPEG quality" })).getByRole("slider", { hidden: true });
      fireEvent.change(slider, { target: { value: "60" } });
      expect(screen.getByTestId("jpeg-quality").textContent).toBe("60");
      fireEvent.change(list("Size"), { target: { value: "2" } });
      expect(summary()).toBe("3 slides · 3 JPEG images of 3840 × 2160 px");
      expect(loadExportOptions().images).toEqual({ format: "jpeg", quality: 60, scale: 2, hidden: false });
      fireEvent.click(radio("Current slide (1)"));
      expect(summary()).toBe("1 slide · 1 JPEG image of 3840 × 2160 px");
      await exportTo("/out");
      expect(sent("export_images").options).toEqual({ slides: ["intro"], format: "jpeg", quality: 60, scale: 2 });
    });

    it("are sized from the deck's own slide size", async () => {
      useApp.setState({
        deck: { ...DECK, size: { width: 1080, height: 1350, unit: "px", pixelWidth: 1080, pixelHeight: 1350 } },
      });
      await opened("images");
      expect(screen.getByText(/The slides are 1080 × 1350 px/)).toBeTruthy();
      expect(list("Size").options[0]!.textContent).toBe("0.5× (540 × 675 px)");
    });

    it("are not exported when no folder is chosen", async () => {
      await opened("images");
      await exportTo(null);
      expect(invoke).not.toHaveBeenCalled();
      expect(useApp.getState().exportRun).toBeNull();
      expect(exportButton()).toBeTruthy();
    });
  });

  describe("a video", () => {
    const seconds = () => screen.getByRole("spinbutton", { name: /^Seconds per slide/ }) as HTMLInputElement;

    it("offers what was picked last, and records the deck with what is picked now", async () => {
      await opened("video");
      expect(seconds().value).toBe("5");
      expect(list("Frame rate").value).toBe("30");
      expect([...list("Frame rate").options].map((o) => o.textContent)).toContain("60 fps");
      expect(isOn("Play animations")).toBe(true);
      expect(isOn("Speak narration")).toBe(true);
      expect(screen.getByText("None of these slides has narration.")).toBeTruthy();
      expect([...list("Resolution").options].map((o) => o.textContent)).toEqual([
        "Slide size (1920 × 1080 px)",
        "720p (1280 × 720 px)",
        "1080p (1920 × 1080 px)",
        "1440p (2560 × 1440 px)",
        "4K (3840 × 2160 px)",
      ]);
      expect(
        screen.getAllByRole("radio", { name: /Draft|Standard|High/ }).map((r) => r.getAttribute("aria-checked")),
      ).toEqual(["false", "true", "false"]);
      expect(summary()).toBe("3 slides · 0:15 long · 1920 × 1080 px, 30 fps");

      fireEvent.change(seconds(), { target: { value: "2.5" } });
      fireEvent.change(list("Frame rate"), { target: { value: "60" } });
      fireEvent.click(toggle("Play animations"));
      fireEvent.change(list("Resolution"), { target: { value: "720" } });
      fireEvent.click(radio("High — slowest"));
      expect(summary()).toBe("3 slides · 0:08 long · 1280 × 720 px, 60 fps");
      await exportTo("/out/Talk.mp4");
      expect(save).toHaveBeenCalledWith(
        expect.objectContaining({ defaultPath: "Talk.mp4", filters: [{ name: "MP4 video", extensions: ["mp4"] }] }),
      );
      expect(sent("export_video")).toEqual({
        id: ID,
        dest: "/out/Talk.mp4",
        options: {
          secondsPerSlide: 2.5,
          fps: 60,
          animate: false,
          narration: true,
          pauseBefore: 0.5,
          pauseAfter: 1,
          resolution: 720,
          quality: "high",
        },
        // Every slide that is not hidden.
        slides: null,
      });
    });

    it("remembers each choice as it is made, for the timeline and the show's Play, without exporting", async () => {
      await opened("video");
      const stored = () => JSON.parse(localStorage.getItem("slopslide.video") ?? "null");
      // Opening it changes nothing.
      expect(stored()).toBeNull();
      fireEvent.change(seconds(), { target: { value: "8" } });
      expect(stored().secondsPerSlide).toBe(8);
      fireEvent.click(toggle("Speak narration"));
      expect(stored().narration).toBe(false);
      fireEvent.change(list("Resolution"), { target: { value: "1440" } });
      expect(loadVideoOptions()).toMatchObject({ resolution: 1440, quality: "standard" });
      // A time the backend would refuse is not kept.
      fireEvent.change(seconds(), { target: { value: "0" } });
      expect(stored().secondsPerSlide).toBe(8);
      fireEvent.click(tab("PDF"));
      fireEvent.click(tab("Video"));
      expect(seconds().value).toBe("8");
      expect(list("Resolution").value).toBe("1440");
    });

    it("starts with the size and quality last set", async () => {
      saveVideoOptions({ ...DEFAULT_VIDEO_OPTIONS, resolution: 1080, quality: "draft" });
      await opened("video");
      expect(list("Resolution").value).toBe("1080");
      expect(radio("Draft — fastest").getAttribute("aria-checked")).toBe("true");
    });

    it("refuses a slide time the backend would", async () => {
      await opened("video");
      fireEvent.change(seconds(), { target: { value: "0" } });
      expect(problem()).toMatch(/0.5 to 600 seconds/);
      expect(seconds().getAttribute("aria-invalid")).toBe("true");
      expect(isOff(exportButton())).toBe(true);
    });

    it("records the slides asked for, hidden ones only when included", async () => {
      useApp.setState({ deck: hiding(1, 2) });
      await opened("video");
      expect(summary()).toBe("1 slide · 2 hidden slides left out · 0:05 long · 1920 × 1080 px, 30 fps");
      fireEvent.click(toggle("Include hidden slides"));
      expect(summary()).toMatch(/^3 slides \(2 hidden\) · 0:15 long/);
      expect(loadExportOptions().video.hidden).toBe(true);
      fireEvent.change(range(), { target: { value: "2-3" } });
      expect(summary()).toMatch(/^2 slides \(2 hidden\) · 0:10 long/);
      await exportTo("/out/Talk.mp4");
      expect(sent("export_video").slides).toEqual(["#2", "outro"]);
    });

    /** The deck with narration on its first two slides; the first one's audio ready. */
    function narrated(key: "saved" | null) {
      const words = (n: number) => Array(n).fill("word").join(" ");
      useApp.setState({
        deck: {
          ...DECK,
          slides: DECK.slides.map((s, i) => ({
            ...s,
            narration: i === 0 ? "Hello there." : i === 1 ? words(150) : "",
          })),
        },
      });
      invoke.mockImplementation(async (command: string) =>
        command === "speech_status"
          ? { rendering: null, providers: [{ id: "openai", name: "OpenAI", key, voices: [] }], languages: [] }
          : undefined,
      );
      useNarration.setState({
        audioDeck: DECK.id,
        audio: {
          intro: { slide: "intro", state: "ready", seconds: 20 },
          "#2": { slide: "#2", state: "missing", seconds: null },
        },
      });
    }

    it("speaks narration, each slide staying until its narration and the pauses end", async () => {
      narrated("saved");
      await opened("video");
      // 0.5 + 20 + 1 s, about 0.5 + 60 + 1 s for the 150 words not yet spoken, and 5 s.
      expect(summary()).toMatch(/^3 slides · about 1:28 long/);
      expect(screen.getByText(/1 slide is spoken first/)).toBeTruthy();
      // With narration, the seconds are for the slides that have none.
      expect(screen.getByRole("spinbutton", { name: "Seconds per slide without narration" })).toBeTruthy();
      fireEvent.change(screen.getByLabelText("Pause before narration"), { target: { value: "0" } });
      fireEvent.change(screen.getByLabelText("Pause after narration"), { target: { value: "0" } });
      expect(summary()).toMatch(/about 1:25 long/);
      fireEvent.change(screen.getByLabelText("Pause after narration"), { target: { value: "11" } });
      expect(problem()).toMatch(/0 to 10 seconds/);
      // Without narration, every slide gets the set time.
      fireEvent.click(toggle("Speak narration"));
      expect(screen.queryByLabelText("Pause before narration")).toBeNull();
      expect(screen.getByRole("spinbutton", { name: "Seconds per slide" })).toBeTruthy();
      expect(summary()).toMatch(/^3 slides · 0:15 long/);
    });

    it("counts only the narration of the slides asked for", async () => {
      narrated("saved");
      await opened("video");
      fireEvent.change(range(), { target: { value: "3" } });
      expect(screen.getByText("None of these slides has narration.")).toBeTruthy();
      expect(summary()).toMatch(/^1 slide · 0:05 long/);
    });

    it("asks for the API key when narration still has to be spoken", async () => {
      narrated(null);
      await opened("video");
      expect(problem()).toMatch(/Add your OpenAI API key/);
      expect(isOff(exportButton())).toBe(true);
      fireEvent.click(toggle("Speak narration"));
      expect(problem()).toBeNull();
      expect(isOff(exportButton())).toBe(false);
    });
  });

  describe("asking where to save", () => {
    it("says on the button what it does, and that Ctrl+Enter does the same", async () => {
      await opened("pdf");
      expect(tooltipOf(exportButton())).toBe("Choose where to save, then exportCtrl+Enter");
    });

    it("exports on Ctrl+Enter from anywhere in the dialog", async () => {
      save.mockResolvedValue("/out/Talk.pdf");
      await opened("pdf");
      tab("PDF").focus();
      // Not on a plain Enter, nor with more held.
      await act(async () => fireEvent.keyDown(tab("PDF"), { key: "Enter" }));
      await act(async () => fireEvent.keyDown(tab("PDF"), { key: "Enter", ctrlKey: true, shiftKey: true }));
      expect(save).not.toHaveBeenCalled();
      await act(async () => fireEvent.keyDown(tab("PDF"), { key: "Enter", ctrlKey: true }));
      expect(sent("export_pdf")).toEqual({ id: ID, dest: "/out/Talk.pdf", options: { slides: null } });
    });

    it("does not export when the save dialog is cancelled, and stays on the options", async () => {
      await opened("pptx");
      await exportTo(null);
      expect(invoke).not.toHaveBeenCalled();
      expect(shown()).toBe("PowerPoint");
      expect(isOff(exportButton())).toBe(false);
    });

    it("asks once, however often the button is pressed meanwhile", async () => {
      let answer!: (dest: string | null) => void;
      save.mockImplementation(() => new Promise((resolve) => (answer = resolve)));
      await opened("pdf");
      fireEvent.click(exportButton());
      fireEvent.click(exportButton());
      expect(save).toHaveBeenCalledTimes(1);
      await act(async () => answer(null));
      await act(async () => fireEvent.click(exportButton()));
      expect(save).toHaveBeenCalledTimes(2);
    });

    it("reports a save dialog that cannot be opened", async () => {
      save.mockRejectedValue("no dialog");
      await opened("pdf");
      await act(async () => fireEvent.click(exportButton()));
      expect(lastError(useApp.getState())).toBe("no dialog");
      expect(invoke).not.toHaveBeenCalled();
    });

    it("suggests a file name safe on every OS", async () => {
      useApp.setState({ deck: { ...DECK, title: `Q3: "Plan" / <2025>?` } });
      await opened("html");
      await exportTo(null);
      expect(save).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: "Q3 Plan  2025.html" }));
    });
  });

  describe("while an export runs", () => {
    /** The listener the store gave for progress events. */
    const emit = (progress: ExportProgress) =>
      act(() => {
        const call = listen.mock.calls.find(([event]) => event === "export-progress");
        const heard = call?.[1] as ((event: { payload: ExportProgress }) => void) | undefined;
        heard?.({ payload: progress });
      });
    const bar = () => screen.getByRole("progressbar");
    const text = (id: string) => screen.getByTestId(id).textContent;

    /** Starts exporting `kind` to a file, the backend working until `run.finish` or `run.fail`. */
    async function started(
      kind: "pdf" | "video" = "pdf",
      dest = `/Users/me/Desktop/Talk.${kind === "pdf" ? "pdf" : "mp4"}`,
    ) {
      const run = { finish: () => {}, fail: (_reason: string) => {} };
      invoke.mockImplementation((command: string) =>
        command === "export_pdf" || command === "export_video"
          ? new Promise<void>((resolve, reject) => {
              run.finish = resolve;
              run.fail = reject;
            })
          : Promise.resolve(),
      );
      await opened(kind);
      await exportTo(dest);
      return run;
    }

    it("shows the file, the step and a bar in place of the options", async () => {
      await started();
      expect(screen.queryByRole("button", { name: "Export…" })).toBeNull();
      expect(shown()).toBe("PDF");
      // The bar is named by the file it writes, whose whole path is its title.
      expect(screen.getByRole("progressbar", { name: "Talk.pdf" })).toBe(bar());
      expect(bar().querySelector("[data-slot=progress-label]")!.getAttribute("title")).toBe(
        "/Users/me/Desktop/Talk.pdf",
      );
      expect(text("export-phase")).toBe("Getting ready");
      // Nothing is known of its length yet: no value, no percentage, the bar moving by itself.
      expect(bar().hasAttribute("aria-valuenow")).toBe(false);
      expect(bar().getAttribute("aria-valuetext")).toBe("Getting ready");
      expect(text("export-percent")?.trim()).toBe("");
      const indicator = bar().querySelector<HTMLElement>("[data-slot=progress-indicator]")!;
      expect(indicator.hasAttribute("data-indeterminate")).toBe(true);
      expect(indicator.className).toContain("data-indeterminate:progress-indeterminate");
      expect(text("export-remaining")).toBe("");

      emit({ phase: "slides", done: 3, total: 12 });
      expect(text("export-phase")).toBe("Rendering slide 4 of 12");
      expect(text("export-percent")).toBe("25%");
      expect(bar().getAttribute("aria-valuenow")).toBe("25");
      expect(bar().getAttribute("aria-valuetext")).toBe("Rendering slide 4 of 12");
      expect(indicator.style.width).toBe("25%");
      expect(indicator.hasAttribute("data-indeterminate")).toBe(false);
      // The track is thick enough to be seen from across the desk.
      expect(bar().className).toContain("[&_[data-slot=progress-track]]:h-2.5");
      expect(text("export-remaining")).toBe("Estimating time left…");

      emit({ phase: "writing", done: 0, total: 0 });
      expect(text("export-phase")).toBe("Writing the file");
      expect(bar().hasAttribute("aria-valuenow")).toBe(false);
    });

    it("moves the focus on with what is shown: to Hide, then to Done, or back to the format's tab", async () => {
      const run = await started();
      // Not on Cancel, which a stray Space would press.
      expect(document.activeElement).toBe(screen.getByRole("button", { name: "Hide" }));
      await act(async () => run.finish());
      expect(document.activeElement).toBe(screen.getByRole("button", { name: "Done" }));
      screen.getByRole("button", { name: "Back to options" }).focus();
      fireEvent.click(screen.getByRole("button", { name: "Back to options" }));
      expect(document.activeElement).toBe(tab("PDF"));
    });

    it("announces each step once, not every slide of it", async () => {
      await started("video");
      const status = () => screen.getByRole("status").textContent;
      expect(status()).toBe("Getting ready");
      emit({ phase: "narration", done: 0, total: 4 });
      expect(status()).toBe("Generating narration");
      emit({ phase: "narration", done: 2, total: 4 });
      expect(status()).toBe("Generating narration");
      emit({ phase: "video", done: 45, total: 100 });
      expect(status()).toBe("Recording video");
      expect(bar().getAttribute("aria-valuetext")).toBe("Recording video 45%");
    });

    it("tells the time it has run and the time left, every second", async () => {
      vi.useFakeTimers();
      vi.setSystemTime(new Date("2026-01-01T10:00:00Z"));
      await started();
      expect(text("export-elapsed")).toBe("Elapsed 0:00");
      await act(async () => vi.advanceTimersByTime(3000));
      expect(text("export-elapsed")).toBe("Elapsed 0:03");
      emit({ phase: "slides", done: 0, total: 100 });
      expect(text("export-remaining")).toBe("Estimating time left…");
      await act(async () => vi.advanceTimersByTime(4000));
      // A tenth of the step in 4 s: 36 s for the rest, which is all that is left of a PDF.
      emit({ phase: "slides", done: 10, total: 100 });
      expect(text("export-elapsed")).toBe("Elapsed 0:07");
      expect(text("export-remaining")).toBe("about 40 seconds left");
      // It counts down between two events.
      await act(async () => vi.advanceTimersByTime(12_000));
      expect(text("export-elapsed")).toBe("Elapsed 0:19");
      expect(text("export-remaining")).toBe("about 20 seconds left");
      await act(async () => vi.advanceTimersByTime(60_000));
      expect(text("export-elapsed")).toBe("Elapsed 1:19");
      expect(text("export-remaining")).toBe("a few seconds left");
    });

    it("says when the time left is that of the step only", async () => {
      vi.useFakeTimers();
      await started("video");
      emit({ phase: "narration", done: 0, total: 4 });
      await act(async () => vi.advanceTimersByTime(60_000));
      emit({ phase: "narration", done: 2, total: 4 });
      expect(text("export-remaining")).toBe("about 1 minute left for this step");
    });

    it("lets no other format be picked meanwhile", async () => {
      const run = await started();
      expect(isOff(tab("Video"))).toBe(true);
      expect(isOff(tab("PDF"))).toBe(false);
      fireEvent.click(tab("Video"));
      expect(shown()).toBe("PDF");
      await act(async () => run.finish());
      expect(isOff(tab("Video"))).toBe(false);
    });

    it("cancels from its button, and goes back to the options without a word", async () => {
      const run = await started();
      fireEvent.click(screen.getByRole("button", { name: "Cancel export" }));
      expect(invoke).toHaveBeenCalledWith("cancel_export");
      await act(async () => run.fail("the export was cancelled"));
      expect(lastError(useApp.getState())).toBeNull();
      expect(toastTexts(useApp.getState(), "success")).toEqual([]);
      expect(screen.queryByRole("progressbar")).toBeNull();
      expect(isOff(exportButton())).toBe(false);
      expect(unlisten).toHaveBeenCalled();
    });

    it("hides, the export going on with the top bar showing how far it is", async () => {
      render(<DeckActions />);
      const run = await started();
      fireEvent.click(screen.getByRole("button", { name: "Hide" }));
      expect(dialog()).toBeNull();
      expect(useApp.getState().exportRun).not.toBeNull();
      expect(invoke).not.toHaveBeenCalledWith("cancel_export");
      emit({ phase: "slides", done: 3, total: 12 });
      const button = screen.getByRole("button", { name: "Exporting: Rendering slide 4 of 12" });
      expect(button.textContent).toBe("Slide 4/12");
      // Pressed, it brings the progress back.
      fireEvent.click(button);
      expect(screen.getByTestId("export-percent").textContent).toBe("25%");
      // Hidden again, it ends with a message instead.
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
      expect(dialog()).toBeNull();
      await act(async () => run.finish());
      expect(toastTexts(useApp.getState(), "success")).toEqual(["Saved Talk.pdf"]);
      expect(dialog()).toBeNull();
    });

    it("shows the export running whichever format the dialog is opened on", async () => {
      await started("video");
      act(() => useApp.getState().closeExport());
      act(() => openExport("pdf"));
      expect(shown()).toBe("Video");
      expect(selected()).toEqual([tab("Video")]);
      expect(bar()).toBeTruthy();
    });

    it("says it is saved and how long it took, with a way to the file", async () => {
      vi.useFakeTimers();
      const run = await started();
      await act(async () => vi.advanceTimersByTime(83_000));
      await act(async () => run.finish());
      expect(screen.queryByRole("progressbar")).toBeNull();
      expect(screen.getByRole("status").textContent).toBe("Saved Talk.pdf");
      expect(screen.getByText("Took 1:23")).toBeTruthy();
      expect(screen.getByTitle("/Users/me/Desktop/Talk.pdf").textContent).toBe("/Users/me/Desktop/Talk.pdf");
      // The dialog says it: no message beside.
      expect(toastTexts(useApp.getState(), "success")).toEqual([]);
      expect(revealItemInDir).not.toHaveBeenCalled();
      await act(async () => fireEvent.click(screen.getByRole("button", { name: "Show in folder" })));
      expect(revealItemInDir).toHaveBeenCalledWith("/Users/me/Desktop/Talk.pdf");
      fireEvent.click(screen.getByRole("button", { name: "Done" }));
      expect(dialog()).toBeNull();
      expect(useApp.getState().exportResult).toBeNull();
    });

    it("goes back to the options for another export", async () => {
      const run = await started();
      await act(async () => run.finish());
      fireEvent.click(screen.getByRole("button", { name: "Back to options" }));
      expect(isOff(exportButton())).toBe(false);
      expect(shown()).toBe("PDF");
    });

    it("leaves how it ended behind when another format is picked", async () => {
      const run = await started();
      await act(async () => run.finish());
      fireEvent.click(tab("Images"));
      expect(shown()).toBe("Images");
      expect(useApp.getState().exportResult).toBeNull();
      expect(exportButton()).toBeTruthy();
    });

    it("says why it failed, and goes back to the options", async () => {
      const run = await started();
      await act(async () => run.fail("Permission denied (os error 13)"));
      expect(screen.getByText("The export failed")).toBeTruthy();
      expect(problem()).toBe("Could not save the PDF: Permission denied (os error 13)");
      // Said here, not in a message beside.
      expect(lastError(useApp.getState())).toBeNull();
      expect(screen.queryByRole("button", { name: "Show in folder" })).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: "Back to options" }));
      expect(problem()).toBeNull();
      expect(isOff(exportButton())).toBe(false);
    });
  });
});
