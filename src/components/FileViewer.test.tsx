import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { useApp } from "../store";
import { DECK_HTML, deckFor } from "../test/fixtures";
import { invoke, open as openDialog, openUrl, revealItemInDir } from "../test/tauri";
import { FileViewer } from "./FileViewer";
import { SourcePreview } from "./lazy";

beforeAll(SourcePreview.preload);

beforeEach(() => {
  invoke.mockReset().mockResolvedValue([]);
  revealItemInDir.mockReset();
  useApp.setState({
    workspace: { path: "/ws", name: "ws" },
    openedFile: null,
    preview: null,
    deck: null,
    fileRev: 0,
    templates: [],
  });
  localStorage.clear();
});

/** Opens the file `path` in the viewer, its text (or what reading it answers) as given. */
async function view(path: string, read: string | { text: string | null; size: number; truncated: boolean }) {
  const answer = typeof read === "string" ? { text: read, size: read.length, truncated: false } : read;
  invoke.mockImplementation(async (command: string) => (command === "read_file_text" ? answer : []));
  useApp.setState({ openedFile: { path, absolute: `/ws/${path}`, kind: "file" } });
  const shown = render(<FileViewer />);
  await act(async () => {});
  return shown;
}
const button = (name: string) => screen.queryByRole("button", { name });

const frame = () => document.querySelector("iframe");

describe("FileViewer", () => {
  it("shows a web page as it is, sandboxed, and reloads it when it changes", () => {
    useApp.setState({ openedFile: { path: "site/index.html", absolute: "/ws/site/index.html", kind: "webpage" } });
    render(<FileViewer />);
    expect(frame()!.getAttribute("src")).toBe("/__deck/.file/ws/site/index.html?v=0");
    expect(frame()!.getAttribute("sandbox")).toBe("allow-scripts allow-forms allow-popups allow-modals");
    expect(frame()!.getAttribute("title")).toBe("index.html");
    expect(screen.queryByText(/made with another tool/)).toBeNull();
    act(() => useApp.setState({ fileRev: 1 }));
    expect(frame()!.getAttribute("src")).toBe("/__deck/.file/ws/site/index.html?v=1");
  });

  it("shows another tool's slideshow as it is, saying so", () => {
    useApp.setState({ openedFile: { path: "reveal.html", absolute: "/ws/reveal.html", kind: "slideshow" } });
    render(<FileViewer />);
    expect(frame()!.getAttribute("src")).toBe("/__deck/.file/ws/reveal.html?v=0");
    expect(screen.getByText(/made with another tool/)).toBeTruthy();
  });

  it("says so for a file that is not text, and reveals it", async () => {
    await view("data.bin", { text: null, size: 9, truncated: false });
    expect(invoke).toHaveBeenCalledWith("read_file_text", { path: "data.bin" });
    const empty = document.querySelector<HTMLElement>("[data-slot=empty]")!;
    expect(empty.querySelector("[data-slot=empty-title]")!.textContent).toBe("data.bin");
    expect(empty.querySelector("[data-slot=empty-description]")!.textContent).toBe(
      "There is no preview for this kind of file.",
    );
    expect(within(empty).queryAllByRole("button")).toEqual([]);
    expect(button("Copy contents")).toBeNull();
    fireEvent.click(button("Show in folder")!);
    expect(revealItemInDir).toHaveBeenCalledWith("/ws/data.bin");
  });

  it("shows any other file as its text, to copy and to wrap", async () => {
    const writeText = vi.fn(async () => {});
    vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { clipboard: { writeText } }));
    await view("src/main.rs", "fn main() {}\n");
    expect(screen.getByLabelText("Contents of main.rs").textContent).toContain("fn main() {}");
    expect(button("Show source")).toBeNull();
    fireEvent.click(button("Copy contents") ?? button("Copy")!);
    expect(writeText).toHaveBeenCalledWith("fn main() {}\n");
    const wrap = button("Wrap long lines")!;
    expect(wrap.getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(wrap);
    expect(wrap.getAttribute("aria-pressed")).toBe("false");
    expect(localStorage.getItem("slopslides.previewWrap")).toBe("false");
    vi.unstubAllGlobals();
  });

  it("reads the text again when the file changes", async () => {
    await view("notes.txt", "before");
    invoke.mockImplementation(async () => ({ text: "after", size: 5, truncated: false }));
    await act(async () => useApp.setState({ fileRev: 1 }));
    expect(screen.getByLabelText("Contents of notes.txt").textContent).toBe("after");
  });

  it("says why a file could not be read, and that one is empty", async () => {
    const { unmount } = await view("empty.txt", "");
    expect(screen.getByText("This file is empty.")).toBeTruthy();
    unmount();
    invoke.mockImplementation(async () => {
      throw "file not found: gone.txt";
    });
    useApp.setState({ openedFile: { path: "gone.txt", absolute: "/ws/gone.txt", kind: "file" } });
    render(<FileViewer />);
    expect((await screen.findByRole("alert")).textContent).toBe("file not found: gone.txt");
  });

  it("shows Markdown as it reads, and its source on request", async () => {
    await view(
      "docs/notes.md",
      "---\ntitle: x\n---\n# Plan\n\n[next](../next.md) [web](https://a.b/) ![logo](img/a%20b.png)",
    );
    expect(screen.getByRole("heading", { name: "Plan" })).toBeTruthy();
    expect(screen.queryByText(/title: x/)).toBeNull();
    expect(screen.getByRole("img", { name: "logo" }).getAttribute("src")).toBe(
      "/__deck/.file/ws/docs/img/a%20b.png?v=0",
    );
    const openPath = vi.fn(async () => {});
    useApp.setState({ openPath });
    fireEvent.click(screen.getByRole("link", { name: "next" }));
    expect(openPath).toHaveBeenCalledWith("/ws/next.md");
    fireEvent.click(screen.getByRole("link", { name: "web" }));
    expect(openUrl).toHaveBeenCalledWith("https://a.b/");

    fireEvent.click(button("Show source")!);
    expect(screen.getByLabelText("Contents of notes.md").textContent).toContain("# Plan");
    fireEvent.click(button("Show preview")!);
    expect(screen.getByRole("heading", { name: "Plan" })).toBeTruthy();
  });

  it("shows a CSV file as a table", async () => {
    await view("q3.csv", "Region,Sales\nNorth,12\nSouth");
    expect(screen.getAllByRole("columnheader").map((cell) => cell.textContent)).toEqual(["Region", "Sales"]);
    expect(screen.getAllByRole("cell").map((cell) => cell.textContent)).toEqual(["North", "12", "South", ""]);
    expect(button("Wrap long lines")).toBeNull();
  });

  it("shows the start of a long file as it is written, saying so, with no copy of only a part", async () => {
    await view("long.md", { text: "# Long", size: 5_200_000, truncated: true });
    expect(screen.getByRole("note").textContent).toBe("Showing the start of the file, which is 5 MB long.");
    expect(screen.getByLabelText("Contents of long.md").textContent).toBe("# Long");
    for (const name of ["Show source", "Show preview", "Copy contents", "Copy"]) expect(button(name)).toBeNull();
  });

  it("goes between a page and its source, however long that is", async () => {
    invoke.mockImplementation(async () => ({ text: "<p>Hi</p>", size: 5_200_000, truncated: true }));
    useApp.setState({ openedFile: { path: "a.html", absolute: "/ws/a.html", kind: "webpage" } });
    render(<FileViewer />);
    expect(invoke).not.toHaveBeenCalled();
    fireEvent.click(button("Show source")!);
    expect(frame()).toBeNull();
    expect((await screen.findByLabelText("Contents of a.html")).textContent).toBe("<p>Hi</p>");
    fireEvent.click(button("Show preview")!);
    expect(frame()).not.toBeNull();
    expect(button("Show source")).not.toBeNull();
  });

  it("shows PDFs, sound and video without reading them as text", () => {
    const open = (path: string) =>
      act(() => useApp.setState({ openedFile: { path, absolute: `/ws/${path}`, kind: "file" } }));
    render(<FileViewer />);
    open("report.pdf");
    expect(frame()!.getAttribute("src")).toBe("/__deck/.file/ws/report.pdf?v=0");
    // A sandboxed frame would not get the webview's PDF viewer.
    expect(frame()!.hasAttribute("sandbox")).toBe(false);
    open("voice.wav");
    expect(document.querySelector("audio")!.getAttribute("src")).toBe("/__deck/.file/ws/voice.wav?v=0");
    open("clip.mp4");
    expect(document.querySelector("video")!.controls).toBe(true);
    invoke.mockClear();
    fireEvent.error(document.querySelector("video")!);
    expect(screen.getByText("This file could not be shown.")).toBeTruthy();
    // It may load once the file has changed.
    act(() => useApp.setState({ fileRev: 1 }));
    expect(document.querySelector("video")).not.toBeNull();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("previews a file over the open deck, and goes back to it with its button or Escape", () => {
    const deck = deckFor(DECK_HTML);
    const preview = { path: "a.png", absolute: "/ws/a.png", kind: "file" } as const;
    useApp.setState({ deck, openedFile: { path: "deck.html", absolute: "/ws/deck.html", kind: "deck" }, preview });
    render(<FileViewer />);
    expect(screen.getByRole("img", { name: "a.png" })).toBeTruthy();
    fireEvent.click(button("Back to the slides")!);
    expect(useApp.getState()).toMatchObject({ preview: null, deck });
    act(() => useApp.setState({ preview }));
    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(useApp.getState()).toMatchObject({ preview: null, deck });
  });

  it("closes an open file, back to the folder", async () => {
    await view("notes.txt", "text");
    await act(async () => fireEvent.click(button("Close file")!));
    expect(useApp.getState().openedFile).toBeNull();
    expect(screen.getByText("Start a deck")).toBeTruthy();
  });

  it("offers to import a PowerPoint file as a deck", async () => {
    const importPptx = vi.fn(async () => {});
    useApp.setState({ importPptx, openedFile: { path: "talks/q3.pptx", absolute: "/ws/talks/q3.pptx", kind: "file" } });
    render(<FileViewer />);
    fireEvent.click(screen.getByRole("button", { name: "Import as deck" }));
    expect(importPptx).toHaveBeenCalledWith("/ws/talks/q3.pptx");
  });

  it("says it is importing, and imports the file once however often the button is pressed", async () => {
    let done = () => {};
    const importPptx = vi.fn(() => new Promise<void>((resolve) => (done = resolve)));
    useApp.setState({ importPptx, openedFile: { path: "talks/q3.pptx", absolute: "/ws/talks/q3.pptx", kind: "file" } });
    render(<FileViewer />);
    const button = () => screen.getByRole("button", { name: /Import/ }) as HTMLButtonElement;
    fireEvent.click(button());
    expect(button().textContent).toBe("Importing q3.pptx…");
    expect(button().disabled).toBe(true);
    expect(button().getAttribute("aria-busy")).toBe("true");
    fireEvent.click(button());
    expect(importPptx).toHaveBeenCalledOnce();
    await act(async () => done());
    expect(button().textContent).toBe("Import as deck");
    expect(button().disabled).toBe(false);
  });

  it.each(["png", "jpg", "jpeg", "gif", "svg", "webp"])(
    "shows a .%s image, and loads it again when it changes",
    (ext) => {
      const absolute = `/ws/assets/logo.${ext}`;
      useApp.setState({ openedFile: { path: `assets/logo.${ext}`, absolute, kind: "file" } });
      render(<FileViewer />);
      const image = screen.getByRole("img", { name: `logo.${ext}` }) as HTMLImageElement;
      expect(image.getAttribute("src")).toBe(`/__deck/.file/ws/assets/logo.${ext}?v=0`);
      act(() => useApp.setState({ fileRev: 1 }));
      expect(screen.getByRole("img").getAttribute("src")).toBe(`/__deck/.file/ws/assets/logo.${ext}?v=1`);
      fireEvent.click(screen.getByRole("button", { name: /Show in folder/ }));
      expect(revealItemInDir).toHaveBeenCalledWith(absolute);
    },
  );

  it("spins beside what it says while a PowerPoint file is imported, without saying it twice", async () => {
    let done!: () => void;
    const importPptx = vi.fn(() => new Promise<void>((resolve) => (done = resolve)));
    useApp.setState({ importPptx, openedFile: { path: "q3.pptx", absolute: "/ws/q3.pptx", kind: "file" } });
    render(<FileViewer />);
    fireEvent.click(screen.getByRole("button", { name: "Import as deck" }));
    const busy = screen.getByRole("button", { name: "Importing q3.pptx…" });
    expect(busy.querySelector("[data-slot=spinner]")?.getAttribute("aria-hidden")).toBe("true");
    expect(screen.queryByRole("status")).toBeNull();
    await act(async () => done());
    expect(document.querySelector("[data-slot=spinner]")).toBeNull();
  });

  it("notes that a slideshow of another tool is shown as it is, without interrupting", () => {
    useApp.setState({ openedFile: { path: "show.html", absolute: "/ws/show.html", kind: "slideshow" } });
    render(<FileViewer />);
    expect(screen.getByRole("note").textContent).toContain("Only SlopSlides decks open in the slide editor.");
    expect(screen.queryByRole("alert")).toBeNull();
    // A plain page has no such note.
    act(() => useApp.setState({ openedFile: { path: "site.html", absolute: "/ws/site.html", kind: "webpage" } }));
    expect(screen.queryByRole("note")).toBeNull();
  });

  it("uses the reveal icon, not the open folder's, for the file manager", () => {
    useApp.setState({ openedFile: { path: "a.png", absolute: "/ws/a.png", kind: "file" } });
    render(<FileViewer />);
    const reveal = screen.getByRole("button", { name: /Show in folder/ });
    expect(reveal.querySelector("svg")!.getAttribute("class")).toContain("lucide-folder-search");
  });

  it("offers to start a deck in the workspace when nothing is open", async () => {
    render(<FileViewer />);
    expect(screen.getByText("Start a deck")).toBeTruthy();
    expect(screen.getByText(/new folder in ws/)).toBeTruthy();
    fireEvent.change(screen.getByPlaceholderText(/Deck title/), { target: { value: "Board" } });
    await act(async () => fireEvent.click(screen.getByRole("button", { name: /Create deck/ })));
    expect(invoke).toHaveBeenCalledWith("create_deck", { title: "Board", template: null });
    expect(invoke).not.toHaveBeenCalledWith("open_workspace", expect.anything());
  });

  it("leaves the focus where it is when a deck closes: only the start screen's form takes it", () => {
    const composer = document.createElement("textarea");
    document.body.append(composer);
    composer.focus();
    render(<FileViewer />);
    expect(document.activeElement).toBe(composer);
    composer.remove();
  });

  it("imports a PowerPoint file into the workspace from where a deck is started", async () => {
    const importPptx = vi.fn(async () => {});
    useApp.setState({ importPptx });
    openDialog.mockResolvedValue("/Users/me/Downloads/q3.pptx");
    render(<FileViewer />);
    fireEvent.click(screen.getByRole("button", { name: "Import PowerPoint…" }));
    await waitFor(() => expect(importPptx).toHaveBeenCalledWith("/Users/me/Downloads/q3.pptx"));
    expect(invoke).not.toHaveBeenCalledWith("open_workspace", expect.anything());
  });
});
