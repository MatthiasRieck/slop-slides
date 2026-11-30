import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ExportProgress } from "../lib/api";
import { DEFAULT_EXPORT_OPTIONS, type ExportKind, saveExportOptions, startTracker, trackProgress } from "../lib/export";
import { useNarration } from "../narrationStore";
import { useApp } from "../store";
import { DECK_HTML, deckFor } from "../test/fixtures";
import { invoke, save } from "../test/tauri";
import { settle, tooltipOf } from "../test/ui";
import { DeckActions } from "./DeckActions";
import { usePresent, usePresentKeys } from "./presenter/present";

/** Mounts the keys that start a show, as the app does next to its other global keys. */
function Keys() {
  usePresentKeys();
  return null;
}

const WORKSPACE = { path: "/decks", name: "decks" };
const OPENED = { path: "talk/deck.html", absolute: "/decks/talk/deck.html", kind: "deck" as const };

beforeEach(() => {
  invoke.mockReset();
  save.mockReset();
  localStorage.removeItem("slopslide.video");
  localStorage.removeItem("slopslide.export");
  localStorage.removeItem("slopslide.screenChoices");
  usePresent.setState({ screens: null, previews: null, from: "current" });
  useNarration.setState({ speech: null, audio: {}, audioDeck: null, render: null });
  useApp.setState({
    workspace: WORKSPACE,
    openedFile: OPENED,
    deck: deckFor(DECK_HTML),
    editing: false,
    slideMode: "view",
    sidebarOpen: true,
    railOpen: true,
    codeDirty: false,
    presenting: false,
    toasts: [],
    exportDialog: null,
    exportRun: null,
    exportResult: null,
  });
});

describe("deck actions", () => {
  const exportButton = () => screen.getByRole("button", { name: /Export/ }) as HTMLButtonElement;
  const presentButton = () => screen.getByRole("button", { name: "Present" }) as HTMLButtonElement;

  it("presents right away with one screen", async () => {
    invoke.mockResolvedValue([
      {
        index: 0,
        name: "Built-in",
        x: 0,
        y: 0,
        width: 1512,
        height: 982,
        pixelWidth: 3024,
        pixelHeight: 1964,
        primary: true,
      },
    ]);
    render(<DeckActions />);
    await act(async () => fireEvent.click(presentButton()));
    expect(useApp.getState().presenting).toBe(true);
    expect(useApp.getState().screens).toBeNull();
    expect(useApp.getState().presentFrom).toBe("current");
  });

  describe("where the show starts", () => {
    const two = [
      { index: 0, name: "A", x: 0, y: 0, width: 100, height: 100, pixelWidth: 100, pixelHeight: 100, primary: true },
      { index: 1, name: "B", x: 100, y: 0, width: 100, height: 100, pixelWidth: 100, pixelHeight: 100, primary: false },
    ];
    const choose = async (item: RegExp) => {
      fireEvent.click(screen.getByRole("button", { name: "More ways to present" }));
      await act(async () => fireEvent.click(screen.getByRole("menuitem", { name: item })));
    };

    it("offers the beginning, the current slide and windows, with the keys of the first two", () => {
      render(<DeckActions />);
      fireEvent.click(screen.getByRole("button", { name: "More ways to present" }));
      expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual([
        "From the beginningCtrl+Shift+Enter",
        "From current slideCtrl+Enter",
        "Present in windowsSlides in this window to share in a call; your notes in another",
      ]);
      fireEvent.keyDown(document.body, { key: "Escape" });
      expect(tooltipOf(presentButton())).toBe("Present from the current slideCtrl+Enter");
      expect(tooltipOf(screen.getByRole("button", { name: "More ways to present" }))).toBe("More ways to present");
      // The two are one control: a group, named for what it does.
      expect(screen.getByRole("group", { name: "Present" }).contains(presentButton())).toBe(true);
    });

    it("presents from the beginning", async () => {
      invoke.mockResolvedValue([two[0]]);
      render(<DeckActions />);
      await choose(/From the beginning/);
      expect(useApp.getState().presenting).toBe(true);
      expect(useApp.getState().presentFrom).toBe("start");
      expect(screen.queryByRole("menu")).toBeNull();
    });

    it("presents from the current slide", async () => {
      invoke.mockResolvedValue([two[0]]);
      render(<DeckActions />);
      await choose(/From current slide/);
      expect(useApp.getState().presenting).toBe(true);
      expect(useApp.getState().presentFrom).toBe("current");
    });

    it("keeps where to start through the screen picker, and remembers the screens picked", async () => {
      invoke.mockImplementation(async (name: string) => (name === "list_screens" ? two : []));
      render(<DeckActions />);
      await choose(/From the beginning/);
      expect(useApp.getState().presenting).toBe(false);
      fireEvent.click(screen.getByRole("button", { name: "Swap" }));
      fireEvent.click(screen.getByText("Start presenting"));
      expect(useApp.getState().presentFrom).toBe("start");
      expect(useApp.getState().screens).toEqual({ audience: 0, presenter: 1 });
      // The next show on these screens starts with the same choice.
      useApp.setState({ presenting: false });
      await act(async () => fireEvent.click(presentButton()));
      expect(screen.getByTestId("screen-0").dataset.role).toBe("audience");
      fireEvent.click(screen.getByText("Start presenting"));
      expect(useApp.getState().presentFrom).toBe("current");
    });

    describe("from the keyboard", () => {
      const mount = () =>
        render(
          <>
            <Keys />
            <DeckActions />
            <input aria-label="A field" />
            <iframe title="Slide" />
          </>,
        );
      beforeEach(() => invoke.mockResolvedValue([two[0]]));

      it("Ctrl+Enter presents from the current slide, Ctrl+Shift+Enter from the beginning", async () => {
        mount();
        const event = new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true, bubbles: true, cancelable: true });
        await act(async () => void document.body.dispatchEvent(event));
        expect(event.defaultPrevented).toBe(true);
        expect(useApp.getState().presenting).toBe(true);
        expect(useApp.getState().presentFrom).toBe("current");
        useApp.setState({ presenting: false });
        await act(async () => void fireEvent.keyDown(document.body, { key: "Enter", metaKey: true, shiftKey: true }));
        expect(useApp.getState().presentFrom).toBe("start");
      });

      it("asks for the screens as the button does", async () => {
        invoke.mockImplementation(async (name: string) => (name === "list_screens" ? two : []));
        mount();
        await act(async () => void fireEvent.keyDown(document.body, { key: "Enter", ctrlKey: true, shiftKey: true }));
        expect(useApp.getState().presenting).toBe(false);
        fireEvent.click(screen.getByText("Start presenting"));
        expect(useApp.getState().presentFrom).toBe("start");
      });

      it("leaves the keys to a text field, and plain Enter and Alt to everything else", async () => {
        mount();
        await act(
          async () => void fireEvent.keyDown(screen.getByLabelText("A field"), { key: "Enter", ctrlKey: true }),
        );
        await act(async () => void fireEvent.keyDown(document.body, { key: "Enter" }));
        await act(async () => void fireEvent.keyDown(document.body, { key: "Enter", ctrlKey: true, altKey: true }));
        expect(useApp.getState().presenting).toBe(false);
        expect(invoke).not.toHaveBeenCalled();
      });

      it("does nothing during a show, on an empty deck, or under an open menu", async () => {
        mount();
        useApp.setState({ presenting: true, presentFrom: "current" });
        await act(async () => void fireEvent.keyDown(document.body, { key: "Enter", ctrlKey: true, shiftKey: true }));
        expect(useApp.getState().presentFrom).toBe("current");
        useApp.setState({ presenting: false, deck: { ...deckFor(DECK_HTML), slides: [] } });
        await act(async () => void fireEvent.keyDown(document.body, { key: "Enter", ctrlKey: true }));
        expect(useApp.getState().presenting).toBe(false);
        act(() => useApp.setState({ deck: deckFor(DECK_HTML) }));
        fireEvent.click(screen.getByRole("button", { name: "More ways to present" }));
        expect(screen.getByRole("menu")).toBeTruthy();
        await act(async () => void fireEvent.keyDown(document.body, { key: "Enter", ctrlKey: true }));
        expect(useApp.getState().presenting).toBe(false);
      });

      it("takes the keys pressed in a slide preview, and from nowhere else", async () => {
        mount();
        const frame = screen.getByTitle("Slide") as HTMLIFrameElement;
        const key = (source: MessageEventSource | null, data: object) =>
          act(async () => void window.dispatchEvent(new MessageEvent("message", { data, source })));
        await key(window, { type: "slop:key", key: "Enter", mod: true, shift: false });
        await key(frame.contentWindow, { type: "slop:key", key: "Enter", mod: false, shift: false });
        await key(frame.contentWindow, { type: "slop:key", key: "Enter", mod: true, shift: false, alt: true });
        expect(useApp.getState().presenting).toBe(false);
        await key(frame.contentWindow, { type: "slop:key", key: "Enter", mod: true, shift: true });
        expect(useApp.getState().presenting).toBe(true);
        expect(useApp.getState().presentFrom).toBe("start");
      });
    });
  });

  it("asks which screens to use when several are attached", async () => {
    invoke.mockResolvedValue([
      {
        index: 0,
        name: "Built-in",
        x: 0,
        y: 0,
        width: 1512,
        height: 982,
        pixelWidth: 3024,
        pixelHeight: 1964,
        primary: true,
      },
      {
        index: 1,
        name: "Projector",
        x: 1512,
        y: 0,
        width: 1920,
        height: 1080,
        pixelWidth: 1920,
        pixelHeight: 1080,
        primary: false,
      },
    ]);
    render(<DeckActions />);
    await act(async () => fireEvent.click(presentButton()));
    expect(useApp.getState().presenting).toBe(false);
    fireEvent.click(screen.getByText("Start presenting"));
    expect(useApp.getState().presenting).toBe(true);
    expect(useApp.getState().screens).toEqual({ audience: 1, presenter: 0 });
  });

  it("presents in windows from the menu beside Present, even on one screen", async () => {
    render(<DeckActions />);
    fireEvent.click(screen.getByRole("button", { name: "More ways to present" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /Present in windows/ }));
    expect(useApp.getState().presenting).toBe(true);
    expect(useApp.getState().screens).toBe("windows");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(invoke).not.toHaveBeenCalledWith("list_screens");
  });

  it("presents in windows from the screen picker", async () => {
    const attached = [
      { index: 0, name: "A", x: 0, y: 0, width: 100, height: 100, pixelWidth: 100, pixelHeight: 100, primary: true },
      { index: 1, name: "B", x: 100, y: 0, width: 100, height: 100, pixelWidth: 100, pixelHeight: 100, primary: false },
    ];
    invoke.mockImplementation(async (name: string) => (name === "list_screens" ? attached : []));
    render(<DeckActions />);
    await act(async () => fireEvent.click(presentButton()));
    fireEvent.click(screen.getByRole("button", { name: /Present in windows/ }));
    expect(useApp.getState().presenting).toBe(true);
    expect(useApp.getState().screens).toBe("windows");
    expect(screen.queryByText("Start presenting")).toBeNull();
  });

  describe("screenshots in the picker", () => {
    const attached = [
      { index: 0, name: "A", x: 0, y: 0, width: 100, height: 100, pixelWidth: 100, pixelHeight: 100, primary: true },
      { index: 1, name: "B", x: 100, y: 0, width: 100, height: 100, pixelWidth: 100, pixelHeight: 100, primary: false },
    ];

    /** Has the backend take screenshots until told to finish; `grabbed` reports the capture. */
    const capturing = () => {
      const run = { grabbed: () => {}, finish: (_: (string | null)[]) => {} };
      invoke.mockImplementation((command: string, args?: { grabbed: { onmessage: () => void } }) => {
        if (command !== "screen_previews") return Promise.resolve(attached);
        run.grabbed = () => args?.grabbed.onmessage();
        return new Promise((resolve) => (run.finish = resolve));
      });
      return run;
    };

    it("opens once the screens are captured, so that it isn't in them, and fills in after", async () => {
      const run = capturing();
      render(<DeckActions />);
      await act(async () => fireEvent.click(presentButton()));
      expect(screen.queryByText("Start presenting")).toBeNull();
      act(() => run.grabbed());
      expect(screen.getByText("Start presenting")).toBeTruthy();
      expect(screen.getAllByRole("status")).toHaveLength(2);
      await act(async () => run.finish(["data:image/png;base64,AAAA", null]));
      expect(screen.queryByRole("status")).toBeNull();
      expect(screen.getByAltText("A now").getAttribute("src")).toBe("data:image/png;base64,AAAA");
      expect(screen.queryByAltText("B now")).toBeNull();
    });

    it("opens anyway when capturing takes too long", async () => {
      vi.useFakeTimers();
      try {
        capturing();
        render(<DeckActions />);
        await act(async () => fireEvent.click(presentButton()));
        expect(screen.queryByText("Start presenting")).toBeNull();
        await act(async () => vi.advanceTimersByTime(150));
        expect(screen.getByText("Start presenting")).toBeTruthy();
        expect(screen.getAllByRole("status")).toHaveLength(2);
      } finally {
        vi.useRealTimers();
      }
    });

    it("stays closed when cancelled before the screenshots are there", async () => {
      const run = capturing();
      render(<DeckActions />);
      await act(async () => fireEvent.click(presentButton()));
      act(() => run.grabbed());
      fireEvent.click(screen.getByText("Cancel"));
      await act(async () => run.finish(["data:,", "data:,"]));
      expect(screen.queryByText("Start presenting")).toBeNull();
    });

    it("drops the placeholders when they cannot be taken", async () => {
      invoke.mockImplementation((command: string) =>
        command === "screen_previews" ? Promise.reject("nope") : Promise.resolve(attached),
      );
      render(<DeckActions />);
      await act(async () => fireEvent.click(presentButton()));
      expect(screen.getByText("Start presenting")).toBeTruthy();
      expect(screen.queryByRole("status")).toBeNull();
      expect(screen.queryByRole("img")).toBeNull();
    });

    it("are not taken with one screen", async () => {
      invoke.mockResolvedValue([attached[0]]);
      render(<DeckActions />);
      await act(async () => fireEvent.click(presentButton()));
      expect(invoke.mock.calls.map(([command]) => command)).not.toContain("screen_previews");
    });
  });

  it("does not present when the picker is cancelled", async () => {
    invoke.mockResolvedValue([
      { index: 0, name: "A", x: 0, y: 0, width: 100, height: 100, pixelWidth: 100, pixelHeight: 100, primary: true },
      { index: 1, name: "B", x: 100, y: 0, width: 100, height: 100, pixelWidth: 100, pixelHeight: 100, primary: false },
    ]);
    render(<DeckActions />);
    await act(async () => fireEvent.click(presentButton()));
    fireEvent.click(screen.getByText("Cancel"));
    expect(useApp.getState().presenting).toBe(false);
    expect(screen.queryByText("Start presenting")).toBeNull();
  });

  it("presents on this screen when the screens cannot be listed", async () => {
    invoke.mockRejectedValue("nope");
    render(<DeckActions />);
    await act(async () => fireEvent.click(presentButton()));
    expect(useApp.getState().presenting).toBe(true);
  });

  it("picks a way to present from the keyboard, and gives the focus back to the menu's button", async () => {
    invoke.mockResolvedValue([]);
    const user = userEvent.setup();
    render(<DeckActions />);
    const more = screen.getByRole("button", { name: "More ways to present" });
    expect(more.getAttribute("aria-haspopup")).toBe("menu");
    more.focus();
    await user.keyboard("{Enter}");
    await screen.findByRole("menu");
    expect(more.getAttribute("aria-expanded")).toBe("true");
    await settle();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    await settle();
    expect(document.activeElement).toBe(more);
  });

  describe("the Export button", () => {
    /** An export of `kind` under way, its last progress event being `progress`. */
    const running = (kind: ExportKind, progress?: ExportProgress) => {
      const tracker = progress ? trackProgress(startTracker(0), progress, 1000) : startTracker(0);
      act(() =>
        useApp.setState({
          exportRun: {
            run: "r1",
            deck: { id: "/decks/talk/deck.html", title: "Talk" },
            kind,
            dest: "/out/Talk.mp4",
            tracker,
          },
        }),
      );
    };

    it("opens the export dialog on the format exported last, and says its keys", () => {
      render(<DeckActions />);
      expect(exportButton().getAttribute("aria-label")).toBe("Export");
      expect(exportButton().getAttribute("aria-haspopup")).toBe("dialog");
      expect(tooltipOf(exportButton())).toBe("Export the deckCtrl+E");
      // Its name, which shows where the window is wide enough.
      expect(exportButton().textContent).toBe("Export");
      expect(exportButton().querySelector("span")?.className).toContain("hidden xl:inline");
      fireEvent.click(exportButton());
      expect(useApp.getState().exportDialog).toBe("html");
      // It is a dialog's button now: no menu opens under it.
      expect(screen.queryByRole("menu")).toBeNull();
      act(() => useApp.getState().closeExport());
      saveExportOptions({ ...DEFAULT_EXPORT_OPTIONS, kind: "pptx" });
      fireEvent.click(exportButton());
      expect(useApp.getState().exportDialog).toBe("pptx");
      // Nothing is exported, or asked, before the dialog's own button is pressed.
      expect(save).not.toHaveBeenCalled();
      expect(invoke).not.toHaveBeenCalled();
    });

    it("shows that an export runs, and how far it has got", () => {
      render(<DeckActions />);
      running("pdf");
      expect(exportButton().textContent).toBe("Exporting…");
      expect(exportButton().getAttribute("aria-label")).toBe("Exporting: Getting ready");
      expect(exportButton().querySelector(".animate-spin")).toBeTruthy();
      expect(tooltipOf(exportButton())).toBe("Show the export's progressCtrl+E");
      running("pdf", { run: "r1", phase: "slides", done: 2, total: 12 });
      expect(exportButton().textContent).toBe("Slide 3/12");
      expect(exportButton().getAttribute("aria-label")).toBe("Exporting: Rendering slide 3 of 12");
      running("video", { run: "r1", phase: "narration", done: 1, total: 4 });
      expect(exportButton().textContent).toBe("Narration 2/4");
      running("video", { run: "r1", phase: "video", done: 45, total: 100 });
      expect(exportButton().textContent).toBe("45%");
      expect(exportButton().getAttribute("aria-label")).toBe("Exporting: Recording video");
      running("video", { run: "r1", phase: "writing", done: 0, total: 0 });
      expect(exportButton().textContent).toBe("Writing…");
      // Once it has ended, the button is as it was.
      act(() => useApp.setState({ exportRun: null }));
      expect(exportButton().textContent).toBe("Export");
      expect(exportButton().querySelector(".animate-spin")).toBeNull();
    });

    it("brings the dialog back on the export that runs, whichever format was used last", () => {
      saveExportOptions({ ...DEFAULT_EXPORT_OPTIONS, kind: "pdf" });
      render(<DeckActions />);
      running("video", { run: "r1", phase: "video", done: 45, total: 100 });
      // It stays pressable while the export runs: that is how its progress is shown again.
      expect(exportButton().disabled).toBe(false);
      fireEvent.click(exportButton());
      expect(useApp.getState().exportDialog).toBe("video");
      expect(useApp.getState().exportRun).not.toBeNull();
    });
  });

  it("keeps the progress of an export whose deck was closed, as the way to see and cancel it", () => {
    render(<DeckActions />);
    const tracker = trackProgress(startTracker(0), { run: "r1", phase: "video", done: 45, total: 100 }, 0);
    act(() =>
      useApp.setState({
        deck: null,
        exportRun: {
          run: "r1",
          deck: { id: "/decks/talk/deck.html", title: "Talk" },
          kind: "video",
          dest: "/out/Talk.mp4",
          tracker,
        },
      }),
    );
    expect(exportButton().textContent).toBe("45%");
    expect(exportButton().disabled).toBe(false);
    // There is no deck to present.
    expect(screen.queryByRole("button", { name: "Present" })).toBeNull();
    fireEvent.click(exportButton());
    expect(useApp.getState().exportDialog).toBe("video");
    // Once it has ended, nothing is left of it.
    act(() => useApp.setState({ exportRun: null }));
    expect(screen.queryByRole("button", { name: /Export/ })).toBeNull();
  });

  it("shows a running export over a deck with no slide too", () => {
    useApp.setState({
      deck: { ...deckFor(DECK_HTML), slides: [] },
      exportRun: {
        run: "r1",
        deck: { id: "/decks/talk/deck.html", title: "Talk" },
        kind: "pdf",
        dest: "/out/Talk.pdf",
        tracker: startTracker(0),
      },
    });
    render(<DeckActions />);
    expect(exportButton().getAttribute("aria-disabled")).not.toBe("true");
    expect(tooltipOf(exportButton())).toBe("Show the export's progressCtrl+E");
    fireEvent.click(exportButton());
    expect(useApp.getState().exportDialog).toBe("pdf");
  });

  it("cannot export or present an empty deck", () => {
    useApp.setState({ deck: { ...deckFor(DECK_HTML), slides: [] } });
    render(<DeckActions />);
    const more = screen.getByRole("button", { name: "More ways to present" });
    // Off, they still take the pointer and the focus, as they say what they wait for.
    for (const button of [exportButton(), presentButton(), more]) {
      expect(button.getAttribute("aria-disabled")).toBe("true");
      expect(tooltipOf(button)).toBe("Add a slide first");
    }
    // Pressed all the same, they do nothing.
    fireEvent.click(presentButton());
    expect(invoke).not.toHaveBeenCalled();
    fireEvent.click(exportButton());
    expect(useApp.getState().exportDialog).toBeNull();
    fireEvent.click(more);
    expect(screen.queryByRole("menu")).toBeNull();
  });
});
