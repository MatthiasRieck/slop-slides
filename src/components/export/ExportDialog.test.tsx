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
import { PICKER_COLUMNS } from "./SlidePicker";

const DECK = deckFor(DECK_HTML);
const ID = "/decks/talk/deck.html";
const TALK = { id: ID, title: "Talk" };
/** The deck's slides as an export is given them. */
const SLIDES = DECK.slides.map((s, index) => ({ id: s.id, index, hash: s.hash }));
/** What every export command is given first: its run and its deck. */
const OF = { run: expect.any(String), id: ID };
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
    exportChosen: null,
    exportAsking: null,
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
const button = (name: string | RegExp) => screen.getByRole("button", { name });
/** How many slides the selector under the formats says are chosen. */
const chosen = () => screen.getByTestId("export-slides").textContent;
const toggle = (name: string) => screen.getByRole("switch", { name });
const isOn = (name: string) => toggle(name).getAttribute("aria-checked") === "true";
const list = (name: string) => screen.getByRole("combobox", { name }) as HTMLSelectElement;
const range = () => screen.getByRole("textbox", { name: "Slide numbers" }) as HTMLInputElement;
/** The selector under the formats, which shows and hides the slides to choose from. */
const selector = () => screen.getByRole("button", { name: /^Slides/ }) as HTMLButtonElement;
/** Whether the slides to choose from are shown. */
const picking = () => screen.queryByRole("group", { name: "Slides to export" }) !== null;
/** Shows the slides to choose from. */
const pick = () => {
  if (!picking()) fireEvent.click(selector());
};
/** Puts them away again, for the format's options. */
const done = () => fireEvent.click(button("Done"));
/** The thumbnails to choose from, in the deck's order; the one of slide `n` (counted from 1). */
const thumbs = () => within(screen.getByRole("group", { name: "Slides to export" })).getAllByRole("button");
const thumb = (n: number) => thumbs()[n - 1] as HTMLButtonElement;
/** The numbers of the slides whose thumbnails are pressed. */
const pressed = () => thumbs().flatMap((t, i) => (t.getAttribute("aria-pressed") === "true" ? [i + 1] : []));
/** Chooses by one of the quick ways over the thumbnails, and goes back to the options. */
const quick = (name: string | RegExp) => {
  pick();
  fireEvent.click(button(name));
  done();
};
/** Types slide numbers and presses Enter; the thumbnails stay shown. */
const typeRange = (text: string) => {
  pick();
  fireEvent.change(range(), { target: { value: text } });
  fireEvent.keyDown(range(), { key: "Enter" });
};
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
    const run = { run: "r1", deck: TALK, kind: "video" as const, dest: "/out/Talk.mp4", tracker: startTracker(0) };

    it("still shows the progress, with the way to cancel, and no options", () => {
      useApp.setState({ deck: null, exportRun: run, exportDialog: "video" });
      render(<ExportDialog />);
      expect(dialog()).toBeTruthy();
      expect(shown()).toBe("Video");
      expect(screen.getByRole("progressbar", { name: "Talk.mp4" })).toBeTruthy();
      expect(screen.queryByRole("button", { name: "Export…" })).toBeNull();
      // Which deck, now that none is open to say.
      expect(screen.getByTestId("export-deck").textContent).toBe("Talk");
      // No slides to choose either.
      expect(screen.queryByTestId("export-slides")).toBeNull();
    });

    it("says how it ended, then closes instead of asking for another", () => {
      useApp.setState({ deck: null, exportRun: run, exportDialog: "video" });
      render(<ExportDialog />);
      act(() =>
        useApp.setState({
          exportRun: null,
          exportResult: { kind: "video", deck: TALK, dest: "/out/Talk.mp4", tookMs: 4000 },
        }),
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
    it("exports every slide that is not hidden unless told otherwise, and says how many", async () => {
      await opened("pdf");
      expect(selector().getAttribute("aria-expanded")).toBe("false");
      expect(chosen()).toBe("3 of 3 slides");
      expect(summary()).toBe("3 slides · pages of 1920 × 1080 px");
      // What becomes of hidden slides is no option of a format any more.
      expect(screen.queryByRole("switch")).toBeNull();
      await exportTo("/out/Talk.pdf");
      expect(save).toHaveBeenCalledWith({
        title: "Export as PDF",
        defaultPath: "Talk.pdf",
        filters: [{ name: "PDF document", extensions: ["pdf"] }],
      });
      // Always as a list, each slide as the deck has it.
      expect(sent("export_pdf")).toEqual({ ...OF, dest: "/out/Talk.pdf", options: { slides: SLIDES } });
    });

    it("shows the slides as thumbnails to choose from, in place of the options", async () => {
      useApp.setState({ deck: hiding(1) });
      await opened("pdf");
      expect(picking()).toBe(false);
      pick();
      expect(selector().getAttribute("aria-expanded")).toBe("true");
      expect(shown()).toBe("Slides to export");
      // The options, and their Export…, make room.
      expect(screen.queryByRole("tabpanel")).toBeNull();
      expect(screen.queryByRole("button", { name: "Export…" })).toBeNull();
      // Each slide by its number and name, hidden ones said to be; chosen is the button's state.
      expect(thumbs().map((t) => t.getAttribute("aria-label"))).toEqual([
        "Slide 1: intro",
        "Slide 2, hidden",
        "Slide 3: outro",
      ]);
      expect(pressed()).toEqual([1, 3]);
      expect(screen.getByTestId("export-chosen").textContent).toBe("2 of 3 slides");
    });

    it("marks a hidden slide as hidden, its picture as clear as any other", async () => {
      useApp.setState({ deck: hiding(1) });
      await opened("pdf");
      pick();
      expect(within(thumb(2)).getByTestId("hidden-badge").textContent).toBe("Hidden");
      expect(within(thumb(1)).queryByTestId("hidden-badge")).toBeNull();
      // Not muted, as the rail shows it.
      for (const part of [thumb(2), ...thumb(2).querySelectorAll("*")]) {
        expect(part.getAttribute("class") ?? "").not.toMatch(/opacity-|grayscale/);
      }
    });

    it("takes a slide in or out with a press on its thumbnail", async () => {
      useApp.setState({ deck: hiding(1) });
      await opened("pdf");
      pick();
      fireEvent.click(thumb(2));
      expect(pressed()).toEqual([1, 2, 3]);
      fireEvent.click(thumb(1));
      expect(pressed()).toEqual([2, 3]);
      expect(chosen()).toBe("2 of 3 slides");
      done();
      expect(picking()).toBe(false);
      expect(summary()).toMatch(/^2 slides ·/);
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: [SLIDES[1], SLIDES[2]] });
    });

    it("takes every slide up to the one pressed with Shift", async () => {
      await opened("pdf");
      quick("None");
      pick();
      fireEvent.click(thumb(1));
      fireEvent.click(thumb(3), { shiftKey: true });
      expect(pressed()).toEqual([1, 2, 3]);
    });

    it("is worked with the keys: arrows move, Space chooses, Shift takes along, Ctrl+A all", async () => {
      await opened("pdf");
      pick();
      // One tab stop, on the first slide chosen, which has the focus.
      expect(thumbs().map((t) => t.tabIndex)).toEqual([0, -1, -1]);
      expect(document.activeElement).toBe(thumb(1));
      fireEvent.keyDown(thumb(1), { key: "ArrowRight" });
      expect(document.activeElement).toBe(thumb(2));
      expect(thumbs().map((t) => t.tabIndex)).toEqual([-1, 0, -1]);
      // Moving chooses nothing; Space is the button's press.
      expect(pressed()).toEqual([1, 2, 3]);
      fireEvent.click(thumb(2));
      expect(pressed()).toEqual([1, 3]);
      fireEvent.keyDown(thumb(2), { key: "End" });
      expect(document.activeElement).toBe(thumb(3));
      fireEvent.keyDown(thumb(3), { key: "Home" });
      expect(document.activeElement).toBe(thumb(1));
      // Past the ends there is nowhere to go.
      fireEvent.keyDown(thumb(1), { key: "ArrowLeft" });
      fireEvent.keyDown(thumb(1), { key: "ArrowUp" });
      expect(document.activeElement).toBe(thumb(1));
      fireEvent.click(button("None"));
      thumb(1).focus();
      fireEvent.keyDown(thumb(1), { key: "ArrowRight", shiftKey: true });
      expect(pressed()).toEqual([1, 2]);
      fireEvent.keyDown(thumb(2), { key: "a", ctrlKey: true });
      expect(pressed()).toEqual([1, 2, 3]);
    });

    it("moves a row up and down in a deck of several rows", async () => {
      const slides = Array.from({ length: 12 }, (_, i) => ({ ...DECK.slides[0]!, id: `s${i + 1}`, hash: `h${i + 1}` }));
      useApp.setState({ deck: { ...DECK, slides } });
      await opened("pdf");
      pick();
      expect(thumbs()).toHaveLength(12);
      fireEvent.keyDown(thumb(1), { key: "ArrowDown" });
      expect(document.activeElement).toBe(thumb(1 + PICKER_COLUMNS));
      fireEvent.keyDown(thumb(1 + PICKER_COLUMNS), { key: "ArrowUp" });
      expect(document.activeElement).toBe(thumb(1));
    });

    it("goes back to the options on Escape, which closes the dialog only from there", async () => {
      await opened("pdf");
      pick();
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
      expect(dialog()).toBeTruthy();
      expect(picking()).toBe(false);
      expect(shown()).toBe("PDF");
      // The focus is back on what showed the slides.
      expect(document.activeElement).toBe(selector());
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
      expect(dialog()).toBeNull();
    });

    it("goes back to the options from its buttons, the selector and the format's tab", async () => {
      await opened("pdf");
      /** Presses `control` as a user does: it has the focus when it is pressed. */
      const press = (control: HTMLElement) => {
        act(() => control.focus());
        fireEvent.click(control);
      };
      // Each way back, and where the focus is after it: on the selector that showed the slides
      // when what had it went with them, and on the format's tab when that was pressed.
      for (const [back, focus] of [
        [() => press(button("Done")), selector],
        [() => press(button("Back to options")), selector],
        [() => press(selector()), selector],
        [() => press(tab("PDF")), () => tab("PDF")],
      ] as const) {
        pick();
        expect(picking()).toBe(true);
        back();
        expect(picking()).toBe(false);
        expect(shown()).toBe("PDF");
        expect(exportButton()).toBeTruthy();
        expect(document.activeElement).toBe(focus());
      }
      // Another format shows its own options, and its tab keeps the focus for the arrows.
      pick();
      press(tab("Images"));
      expect(picking()).toBe(false);
      expect(shown()).toBe("Images");
      expect(document.activeElement).toBe(tab("Images"));
    });

    it("chooses numbers typed and not entered, whichever way the slides are left", async () => {
      await opened("pdf");
      for (const [text, leave, slides] of [
        ["2-3", () => done(), [2, 3]],
        ["1", () => fireEvent.click(button("Back to options")), [1]],
        ["1, 3", () => fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" }), [1, 3]],
        ["2", () => fireEvent.click(selector()), [2]],
        ["3", () => fireEvent.click(tab("PDF")), [3]],
      ] as const) {
        pick();
        fireEvent.change(range(), { target: { value: text } });
        leave();
        expect(picking()).toBe(false);
        expect(chosen()).toBe(`${slides.length} of 3 slides`);
        pick();
        expect(pressed()).toEqual(slides);
        done();
      }
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: [SLIDES[2]] });
    });

    it("keeps the slides when Done finds something wrong with the numbers typed", async () => {
      await opened("pdf");
      pick();
      fireEvent.change(range(), { target: { value: "2-9" } });
      done();
      expect(picking()).toBe(true);
      expect(problem()).toBe("There is no slide 9: the deck has 3 slides.");
      expect(pressed()).toEqual([1, 2, 3]);
      // Closing the dialog with numbers in the field chooses nothing for the next time.
      fireEvent.change(range(), { target: { value: "2" } });
      act(() => useApp.getState().closeExport());
      expect(useApp.getState().exportChosen).toBeNull();
    });

    it("exports the slide on the stage", async () => {
      useApp.setState({ selected: "#2" });
      await opened("pdf");
      quick("Current slide");
      expect(chosen()).toBe("1 of 3 slides");
      expect(summary()).toMatch(/^1 slide ·/);
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: [SLIDES[1]] });
    });

    it("offers the slides picked in the list only while several are", async () => {
      await opened("pdf");
      pick();
      expect(screen.queryByRole("button", { name: /^Selected/ })).toBeNull();
      act(() => useApp.setState({ railSelected: ["outro", "intro"] }));
      quick("Selected (2)");
      expect(summary()).toMatch(/^2 slides ·/);
      await exportTo("/out/Talk.pdf");
      // In the deck's order, whatever order they were picked in.
      expect(sent("export_pdf").options).toEqual({ slides: [SLIDES[0], SLIDES[2]] });
    });

    it("offers the slides that are not hidden again, while some are hidden", async () => {
      await opened("pdf");
      pick();
      expect(screen.queryByRole("button", { name: "Not hidden" })).toBeNull();
      act(() => useApp.setState({ deck: hiding(1) }));
      fireEvent.click(button("All"));
      expect(pressed()).toEqual([1, 2, 3]);
      fireEvent.click(button("Not hidden"));
      expect(pressed()).toEqual([1, 3]);
      expect(useApp.getState().exportChosen).toBeNull();
    });

    it("takes slide numbers as a print dialog does, on Enter", async () => {
      await opened("pdf");
      pick();
      expect(range().placeholder).toBe("1-3, 5, 8-");
      fireEvent.change(range(), { target: { value: "1, 3" } });
      // Not while they are typed.
      expect(pressed()).toEqual([1, 2, 3]);
      fireEvent.keyDown(range(), { key: "Enter" });
      expect(pressed()).toEqual([1, 3]);
      expect(chosen()).toBe("2 of 3 slides");
      // Enter chose, and neither exported nor closed anything.
      expect(picking()).toBe(true);
      expect(save).not.toHaveBeenCalled();
      done();
      expect(summary()).toMatch(/^2 slides ·/);
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: [SLIDES[0], SLIDES[2]] });
    });

    it("reads numbers apart as numbers apart, never as one", async () => {
      // A deck with a slide 12 to mistake them for.
      const slides = Array.from({ length: 12 }, (_, i) => ({ ...DECK.slides[0]!, id: `s${i + 1}`, hash: `h${i + 1}` }));
      useApp.setState({ deck: { ...DECK, slides } });
      await opened("pdf");
      typeRange("1 2");
      expect(pressed()).toEqual([1, 2]);
      expect(chosen()).toBe("2 of 12 slides");
      done();
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options.slides.map((s: { id: string }) => s.id)).toEqual(["s1", "s2"]);
    });

    it("says what is wrong with the numbers, leaving the slides chosen as they were", async () => {
      await opened("pdf");
      typeRange("2-9");
      expect(problem()).toBe("There is no slide 9: the deck has 3 slides.");
      expect(range().getAttribute("aria-invalid")).toBe("true");
      expect(chosen()).toBe("3 of 3 slides");
      // Typing on takes the complaint back until Enter says otherwise.
      fireEvent.change(range(), { target: { value: "2-" } });
      expect(problem()).toBeNull();
      expect(range().hasAttribute("aria-invalid")).toBe(false);
      expect(chosen()).toBe("3 of 3 slides");
      fireEvent.keyDown(range(), { key: "Enter" });
      expect(chosen()).toBe("2 of 3 slides");
      // Emptied, the field says nothing wrong, and chooses nothing new.
      typeRange("");
      expect(problem()).toBeNull();
      expect(chosen()).toBe("2 of 3 slides");
      // A press on a thumbnail, or a quick way, leaves what was typed behind.
      typeRange("1");
      fireEvent.click(thumb(2));
      expect(range().value).toBe("");
    });

    it("does not export while no slide is chosen", async () => {
      await opened("pdf");
      pick();
      fireEvent.click(button("None"));
      expect(pressed()).toEqual([]);
      // Said as a warning on the selector, and under the thumbnails.
      expect(chosen()).toBe("No slides chosen");
      expect(screen.getByTestId("export-slides").className).toContain("text-destructive");
      expect(problem()).toBe("Choose at least one slide to export.");
      done();
      expect(problem()).toBe("Choose at least one slide to export.");
      expect(screen.queryByTestId("export-summary")).toBeNull();
      expect(isOff(exportButton())).toBe(true);
      // Nor from the keyboard.
      await act(async () => fireEvent.keyDown(tab("PDF"), { key: "Enter", ctrlKey: true }));
      expect(save).not.toHaveBeenCalled();
      expect(invoke).not.toHaveBeenCalled();
      // In no format.
      for (const format of ["HTML file", "PowerPoint", "Images", "Video"]) {
        fireEvent.click(tab(format));
        expect(problem()).toBe("Choose at least one slide to export.");
        expect(isOff(exportButton())).toBe(true);
      }
      quick("All");
      expect(problem()).toBeNull();
      expect(isOff(exportButton())).toBe(false);
    });

    it("does not export from the thumbnails on Ctrl+Enter", async () => {
      await opened("pdf");
      pick();
      await act(async () => fireEvent.keyDown(thumb(1), { key: "Enter", ctrlKey: true }));
      expect(save).not.toHaveBeenCalled();
    });

    it("keeps the slides chosen from one format to the next, and asks anew when opened again", async () => {
      const view = render(<ExportDialog />);
      act(() => openExport("pdf"));
      typeRange("2");
      done();
      for (const format of ["HTML file", "PowerPoint", "Images", "Video"]) {
        fireEvent.click(tab(format));
        expect(chosen()).toBe("1 of 3 slides");
        expect(summary()).toMatch(/^1 slide ·/);
        pick();
        expect(pressed()).toEqual([2]);
        done();
      }
      act(() => useApp.getState().closeExport());
      view.unmount();
      await opened("pdf");
      expect(chosen()).toBe("3 of 3 slides");
      expect(picking()).toBe(false);
    });

    it.each([
      ["html", "export_deck", "/out/Talk.html"],
      ["pdf", "export_pdf", "/out/Talk.pdf"],
      ["pptx", "export_pptx", "/out/Talk.pptx"],
      ["images", "export_images", "/out"],
      ["video", "export_video", "/out/Talk.mp4"],
    ] as const)("sends the slides chosen as a list, as %s", async (kind, command, dest) => {
      invoke.mockImplementation(async (command: string) =>
        command === "create_image_export_dir" ? "/out/Talk" : command === "export_images" ? 2 : undefined,
      );
      await opened(kind);
      pick();
      fireEvent.click(thumb(2));
      done();
      await exportTo(dest);
      const args = sent(command);
      expect(kind === "video" ? args.slides : args.options.slides).toEqual([SLIDES[0], SLIDES[2]]);
      expect(args).toMatchObject(OF);
    });

    it("leaves hidden slides out until they are chosen, then exports them like any other", async () => {
      useApp.setState({ deck: hiding(1) });
      await opened("pdf");
      expect(chosen()).toBe("2 of 3 slides");
      expect(summary()).toBe("2 slides · pages of 1920 × 1080 px");
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: [SLIDES[0], SLIDES[2]] });
      act(() => useApp.getState().clearExportResult());
      quick("All");
      expect(chosen()).toBe("3 of 3 slides");
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: SLIDES });
    });

    it.each([
      ["html", "export_deck", "/out/Talk.html"],
      ["pdf", "export_pdf", "/out/Talk.pdf"],
      ["pptx", "export_pptx", "/out/Talk.pptx"],
      ["images", "export_images", "/out"],
      ["video", "export_video", "/out/Talk.mp4"],
    ] as const)("exports a hidden slide chosen by itself as %s", async (kind, command, dest) => {
      useApp.setState({ deck: hiding(0, 1, 2), selected: "#2" });
      invoke.mockImplementation(async (command: string) =>
        command === "create_image_export_dir" ? "/out/Talk" : command === "export_images" ? 1 : undefined,
      );
      await opened(kind);
      // None shows: there is nothing to export until some are chosen.
      expect(problem()).toBe("Every slide is hidden; choose the slides to export.");
      expect(isOff(exportButton())).toBe(true);
      expect(chosen()).toBe("No slides chosen");
      quick("Current slide");
      expect(problem()).toBeNull();
      await exportTo(dest);
      const args = sent(command);
      expect(kind === "video" ? args.slides : args.options.slides).toEqual([SLIDES[1]]);
    });

    it("drops a chosen slide that is deleted while the dialog is open", async () => {
      await opened("pdf");
      typeRange("2-3");
      act(() => useApp.setState({ deck: { ...DECK, slides: DECK.slides.slice(0, 2) } }));
      expect(pressed()).toEqual([2]);
      done();
      expect(chosen()).toBe("1 of 2 slides");
      await exportTo("/out/Talk.pdf");
      expect(sent("export_pdf").options).toEqual({ slides: [SLIDES[1]] });
    });

    it("exports the deck Export… was pressed on, though another is opened while the save dialog is up", async () => {
      let answer!: (dest: string | null) => void;
      save.mockImplementation(() => new Promise((resolve) => (answer = resolve)));
      await opened("pdf");
      fireEvent.click(exportButton());
      const other = { ...DECK, id: "/decks/other/deck.html", path: "/decks/other/deck.html", title: "Other" };
      act(() => useApp.setState({ deck: other }));
      await act(async () => answer("/out/Talk.pdf"));
      expect(save).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: "Talk.pdf" }));
      // What is shown of it names the deck exported, not the one open now.
      expect(screen.queryByText(/Other/)).toBeNull();
      expect(sent("export_pdf")).toEqual({ ...OF, dest: "/out/Talk.pdf", options: { slides: SLIDES } });
      expect(screen.getByText("Talk · took 0:00")).toBeTruthy();
    });
  });

  describe("an HTML file", () => {
    it("is the whole deck with its notes unless told otherwise", async () => {
      await opened("html");
      expect(isOn("Include speaker notes and narration scripts")).toBe(true);
      expect(summary()).toBe("3 slides · with notes and narration scripts");
      await exportTo("/out/Talk.html");
      expect(sent("export_deck")).toEqual({ ...OF, dest: "/out/Talk.html", options: { slides: SLIDES, notes: true } });
    });

    it("leaves the notes out when asked, and remembers that", async () => {
      await opened("html");
      fireEvent.click(toggle("Include speaker notes and narration scripts"));
      expect(summary()).toBe("3 slides · without notes");
      expect(loadExportOptions().html.notes).toBe(false);
      await exportTo("/out/Talk.html");
      expect(sent("export_deck").options).toEqual({ slides: SLIDES, notes: false });
    });

    it("holds the slides chosen and no others, hidden ones only when chosen", async () => {
      useApp.setState({ deck: hiding(2) });
      await opened("html");
      // No switch of its own for hidden slides: the choice of slides says it.
      expect(screen.queryByRole("switch", { name: /hidden/i })).toBeNull();
      expect(summary()).toBe("2 slides · with notes and narration scripts");
      await exportTo("/out/Talk.html");
      expect(sent("export_deck").options.slides).toEqual([SLIDES[0], SLIDES[1]]);
      act(() => useApp.getState().clearExportResult());
      quick("All");
      expect(summary()).toMatch(/^3 slides ·/);
      await exportTo("/out/Talk.html");
      expect(sent("export_deck").options.slides).toEqual(SLIDES);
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
        ...OF,
        dest: "/out/Talk.pptx",
        options: { slides: SLIDES, content: "elements", notes: true },
      });
    });

    it("is made of pictures, without notes, of the slides asked for", async () => {
      await opened("pptx");
      fireEvent.click(radio(/^Pictures/));
      fireEvent.click(toggle("Include speaker notes"));
      typeRange("-2");
      done();
      expect(summary()).toBe("2 slides · as pictures");
      await exportTo("/out/Talk.pptx");
      expect(sent("export_pptx").options).toEqual({
        slides: [SLIDES[0], SLIDES[1]],
        content: "pictures",
        notes: false,
      });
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
        ...OF,
        dir: "/out/Talk",
        options: { slides: SLIDES, format: "png", quality: 90, scale: 1 },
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
      expect(loadExportOptions().images).toEqual({ format: "jpeg", quality: 60, scale: 2 });
      quick("Current slide");
      expect(summary()).toBe("1 slide · 1 JPEG image of 3840 × 2160 px");
      await exportTo("/out");
      expect(sent("export_images").options).toEqual({ slides: [SLIDES[0]], format: "jpeg", quality: 60, scale: 2 });
    });

    it("are sized from the deck's own slide size", async () => {
      useApp.setState({
        deck: { ...DECK, size: { width: 1080, height: 1350, unit: "px", pixelWidth: 1080, pixelHeight: 1350 } },
      });
      await opened("images");
      expect(screen.getByText(/The slides are 1080 × 1350 px/)).toBeTruthy();
      expect(list("Size").options[0]!.textContent).toBe("0.5× (540 × 675 px)");
    });

    it("do not promise more detail in larger images where the app cannot render it", async () => {
      // The tests do not run as the macOS app, the only one that renders a slide at any size.
      await opened("images");
      expect(screen.getByText(/Larger images have more pixels, but are scaled up/)).toBeTruthy();
      expect(screen.queryByText(/sharp|more detail,/)).toBeNull();
    });

    it("do not promise more detail in a larger video either", async () => {
      await opened("video");
      expect(screen.getByText(/A video larger than the slides are shown on this screen is scaled up/)).toBeTruthy();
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
        ...OF,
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
        slides: SLIDES,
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

    it("records the slides chosen, hidden ones only when chosen", async () => {
      useApp.setState({ deck: hiding(1, 2) });
      await opened("video");
      expect(summary()).toBe("1 slide · 0:05 long · 1920 × 1080 px, 30 fps");
      quick("All");
      expect(summary()).toMatch(/^3 slides · 0:15 long/);
      typeRange("2-3");
      done();
      expect(summary()).toMatch(/^2 slides · 0:10 long/);
      await exportTo("/out/Talk.mp4");
      expect(sent("export_video").slides).toEqual([SLIDES[1], SLIDES[2]]);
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
      typeRange("3");
      done();
      expect(screen.getByText("None of these slides has narration.")).toBeTruthy();
      expect(summary()).toMatch(/^1 slide · 0:05 long/);
    });

    it("speaks a recording on a slide without written narration, with no API key", async () => {
      // No slide has narration written; the first one has a recording of the presenter's voice.
      useApp.setState({ deck: { ...DECK, slides: DECK.slides.map((s) => ({ ...s, narration: "" })) } });
      invoke.mockImplementation(async (command: string) =>
        command === "speech_status"
          ? { rendering: null, providers: [{ id: "openai", name: "OpenAI", key: null, voices: [] }], languages: [] }
          : undefined,
      );
      useNarration.setState({
        audioDeck: DECK.id,
        audio: { intro: { slide: "intro", state: "ready", seconds: 20, recorded: true } },
      });
      await opened("video");
      // The recording counts as narration: its pauses are asked for, and it is in the length.
      expect(screen.queryByText("None of these slides has narration.")).toBeNull();
      expect(screen.getByLabelText("Pause before narration")).toBeTruthy();
      // 0.5 + 20 + 1 s, and two slides of 5 s.
      expect(summary()).toMatch(/^3 slides · 0:32 long/);
      // Nothing has to be spoken by a service: no key is asked for.
      expect(problem()).toBeNull();
      expect(isOff(exportButton())).toBe(false);
      // Left out of the export, it is no narration of the slides that are in it.
      typeRange("2-3");
      done();
      expect(screen.getByText("None of these slides has narration.")).toBeTruthy();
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
      expect(sent("export_pdf")).toEqual({ ...OF, dest: "/out/Talk.pdf", options: { slides: SLIDES } });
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
    const emit = (progress: Omit<ExportProgress, "run">, run = useApp.getState().exportRun?.run ?? "") =>
      act(() => {
        const call = listen.mock.calls.findLast(([event]) => event === "export-progress");
        const heard = call?.[1] as ((event: { payload: ExportProgress }) => void) | undefined;
        heard?.({ payload: { run, ...progress } });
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
      expect(text("export-deck")).toBe("Talk");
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
      expect(invoke).toHaveBeenCalledWith("cancel_export", { run: sent("export_pdf").run });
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
      expect(invoke).not.toHaveBeenCalledWith("cancel_export", expect.anything());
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
      // Of which deck, whatever is open by now.
      expect(screen.getByText("Talk · took 1:23")).toBeTruthy();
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
      expect(screen.getByText("The export of Talk failed")).toBeTruthy();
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
