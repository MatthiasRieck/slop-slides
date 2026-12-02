import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// What tells how often the stage and its toolbars render: each calls its hook once per render.
vi.mock("./stage/useSlideKeyboard", async (original) => {
  const actual = await original<typeof import("./stage/useSlideKeyboard")>();
  return { ...actual, useSlideKeyboard: vi.fn(actual.useSlideKeyboard) };
});
vi.mock("./Ribbon", async (original) => {
  const actual = await original<typeof import("./Ribbon")>();
  return { ...actual, useRibbonFit: vi.fn(actual.useRibbonFit) };
});

import { parseSelection } from "../lib/editTools";
import { setSlideClock } from "../lib/slideClock";
import { flushReviewSave, useApp } from "../store";
import { DECK_HTML, deckFor } from "../test/fixtures";
import { useRibbonFit } from "./Ribbon";
import { Stage } from "./Stage";
import { useEditorState } from "./stage/editorState";
import { useSlideKeyboard } from "./stage/useSlideKeyboard";

/** How often the stage has rendered so far, and its toolbar (Edit's or View's). */
const renders = () => ({
  stage: vi.mocked(useSlideKeyboard).mock.calls.length,
  toolbar: vi.mocked(useRibbonFit).mock.calls.length,
});

/** The observers of the laid-out stage, each reporting the size a test hands it. */
let observers: { target: Element; report: (width: number, height: number) => void }[] = [];
const NoLayout = globalThis.ResizeObserver;
/** The frames asked for and not yet run. */
let frames: FrameRequestCallback[] = [];
const nextFrame = () =>
  act(() => {
    const due = frames;
    frames = [];
    for (const run of due) run(0);
  });

const stageFrame = (container: HTMLElement) => [...container.querySelectorAll("iframe")].at(-1)!;
const fromFrame = (frame: HTMLIFrameElement, data: unknown) =>
  act(() => void window.dispatchEvent(new MessageEvent("message", { data, source: frame.contentWindow })));

beforeEach(() => {
  observers = [];
  frames = [];
  // Lays everything out at 960 × 540, so the slide preview loads.
  globalThis.ResizeObserver = class {
    constructor(private callback: ResizeObserverCallback) {}
    report(target: Element, width: number, height: number) {
      this.callback(
        [{ target, contentRect: { width, height } } as unknown as ResizeObserverEntry],
        this as unknown as ResizeObserver,
      );
    }
    observe(target: Element) {
      observers.push({ target, report: (width, height) => this.report(target, width, height) });
      this.report(target, 960, 540);
    }
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
  vi.spyOn(window, "requestAnimationFrame").mockImplementation((run) => frames.push(run));
  useApp.setState({
    deck: deckFor(DECK_HTML),
    selected: "intro",
    presenting: false,
    sketches: {},
    comments: {},
    reviewVisible: true,
    finalState: false,
    editing: false,
    slideMode: "view",
    running: false,
  });
});

afterEach(async () => {
  globalThis.ResizeObserver = NoLayout;
  vi.restoreAllMocks();
  await flushReviewSave();
});

/** The stage in Edit mode with the editor loaded, one element selected at (`x`, `y`). */
function editing() {
  const utils = render(<Stage />);
  act(() => useApp.getState().setMode("edit"));
  const frame = stageFrame(utils.container);
  fireEvent.load(frame);
  fromFrame(frame, { type: "slop:edit-selection", slide: "intro", selection: { kind: "shape" } });
  fromFrame(frame, { type: "slop:edit-geometry", slide: "intro", geometry: geometry(10, 20) });
  return { ...utils, frame };
}

const geometry = (x: number, y: number) => ({ count: 1, x, y, w: 300, h: 200, rotation: 0 });
const field = (label: string) => (screen.getByLabelText(label) as HTMLInputElement).value;

describe("what renders on the stage", () => {
  it("follows a drag in the position fields alone: neither the toolbar nor the stage renders", () => {
    const { frame } = editing();
    fireEvent.click(screen.getByRole("button", { name: "Position and size" }));
    expect(field("Distance from the slide's left edge")).toBe("10");
    const before = renders();
    // The editor reports where the selection is once per frame of the drag.
    for (let step = 1; step <= 10; step++) {
      fromFrame(frame, {
        type: "slop:edit-geometry",
        slide: "intro",
        geometry: geometry(10 + step * 7, 20 + step * 3),
      });
    }
    expect(field("Distance from the slide's left edge")).toBe("80");
    expect(field("Distance from the slide's top edge")).toBe("50");
    expect(renders()).toEqual(before);
  });

  it("renders nothing at all for a report that says what the last one said", () => {
    const { frame } = editing();
    fireEvent.click(screen.getByRole("button", { name: "Position and size" }));
    const before = renders();
    const notified = vi.fn();
    const stop = useEditorState.subscribe(notified);
    for (let i = 0; i < 10; i++) {
      fromFrame(frame, { type: "slop:edit-geometry", slide: "intro", geometry: geometry(10, 20) });
      fromFrame(frame, { type: "slop:edit-selection", slide: "intro", selection: { kind: "shape" } });
      fromFrame(frame, { type: "slop:edit-layers", slide: "intro", layers: [] });
      fromFrame(frame, { type: "slop:edit-overflow", slide: "intro", items: [] });
      fromFrame(frame, { type: "slop:edit-fonts", slide: "intro", fonts: [] });
      fromFrame(frame, { type: "slop:edit-colors", slide: "intro", colors: [] });
    }
    stop();
    expect(notified).not.toHaveBeenCalled();
    expect(renders()).toEqual(before);
  });

  it("renders the toolbar's sections for a new selection, and not the stage", () => {
    const { frame } = editing();
    const before = renders();
    fromFrame(frame, {
      type: "slop:edit-selection",
      slide: "intro",
      selection: { kind: "text", text: true, bold: true },
    });
    expect(screen.getByRole("button", { name: /^Bold/ }).getAttribute("aria-pressed")).toBe("true");
    expect(useEditorState.getState().report.selection).toEqual(
      parseSelection({ kind: "text", text: true, bold: true }),
    );
    // The sections showing the selection rendered; the ribbon around them and the stage did not.
    expect(renders()).toEqual(before);
  });

  it("shows what runs past the slide under it without rendering the stage", () => {
    const { frame } = editing();
    const before = renders();
    fromFrame(frame, { type: "slop:edit-overflow", slide: "intro", items: ["<h1> Hello"] });
    expect(screen.getByText("Overflow")).toBeTruthy();
    expect(renders()).toEqual(before);
  });

  it("opens the editor's menu without rendering the stage", () => {
    const { frame } = editing();
    const before = renders();
    fromFrame(frame, { type: "slop:edit-menu", slide: "intro", x: 40, y: 50, element: null, elements: [] });
    expect(screen.getByRole("menu", { name: "Slide" })).toBeTruthy();
    fireEvent.click(screen.getByRole("menuitem", { name: /^Select all/ }));
    expect(screen.queryByRole("menu")).toBeNull();
    expect(renders()).toEqual(before);
  });

  it("takes a pan or a zoom up once per frame, in the ink's box and the zoom level alone", () => {
    const { frame } = editing();
    const ink = () => screen.getByTestId("annotation-view").style;
    const before = renders();
    // The pasteboard reports its view with every move of the wheel.
    for (let step = 1; step <= 20; step++) {
      fromFrame(frame, { type: "slop:view", slide: "intro", x: step * 2, y: -step, k: 1 + step / 8 });
    }
    // The first shows at once; the rest wait for the frame, which takes only the last.
    expect([ink().left, ink().width]).toEqual(["1px", "112.5%"]);
    nextFrame();
    expect([ink().left, ink().top, ink().width, ink().height]).toEqual(["20px", "-10px", "350%", "350%"]);
    expect(screen.getByRole("button", { name: /^Zoom: / }).textContent).toBe("175%");
    expect(renders()).toEqual(before);
  });

  it("does not render the ink for a pan, which only moves its box", () => {
    const { container } = render(<Stage />);
    const frame = stageFrame(container);
    fireEvent.load(frame);
    fireEvent.click(screen.getByRole("button", { name: "Draw on the slide" }));
    const layer = screen.getByTestId("annotation-layer");
    const svg = layer.querySelector("svg")!;
    const watch = new MutationObserver(() => {});
    watch.observe(layer, { childList: true, subtree: true, attributes: true });
    const before = renders();
    fromFrame(frame, { type: "slop:view", slide: "intro", x: 30, y: 40, k: 1 });
    nextFrame();
    fromFrame(frame, { type: "slop:view", slide: "intro", x: 60, y: 80, k: 1 });
    nextFrame();
    expect(screen.getByTestId("annotation-view").style.left).toBe("30px");
    expect(watch.takeRecords()).toEqual([]);
    watch.disconnect();
    expect(layer.querySelector("svg")).toBe(svg);
    expect(renders()).toEqual(before);
  });

  it("fits the slide to a resized area without rendering the toolbar or the stage", () => {
    const { container } = editing();
    const area = observers.find((observer) => observer.target === screen.getByTestId("stage-area"))!;
    const slideBox = () => container.querySelector<HTMLElement>("[data-sketch-target]")!.style.width;
    expect(slideBox()).toBe("960px");
    const before = renders();
    // A panel's separator dragged: the area narrows tick by tick.
    for (const width of [940, 920, 900, 900, 900.2]) act(() => area.report(width, 540));
    expect(slideBox()).toBe("900px");
    expect(renders()).toEqual(before);
  });

  // As the window is resized the area reports once a frame, before the frame is painted. All that
  // is sized by it has to be right when the report returns: a part that follows a render or a
  // measurement later is painted a frame behind, and the slide shakes.
  it("has the slide and its preview at the new size when the area's report returns", () => {
    const { container } = render(<Stage />);
    const area = observers.find((observer) => observer.target === screen.getByTestId("stage-area"))!;
    const preview = () => {
      const frame = stageFrame(container);
      return {
        slide: container.querySelector<HTMLElement>("[data-sketch-target]")!.style.width,
        scale: frame.style.transform,
        // The preview fills the area and its padding, around the slide's middle.
        middle: [
          Number.parseFloat(frame.style.left) + (Number.parseFloat(frame.style.width) * scaleOf(frame)) / 2,
          Number.parseFloat(frame.style.top) + (Number.parseFloat(frame.style.height) * scaleOf(frame)) / 2,
        ],
        covers: [
          Number.parseFloat(frame.style.width) * scaleOf(frame),
          Number.parseFloat(frame.style.height) * scaleOf(frame),
        ],
      };
    };
    const scaleOf = (frame: HTMLIFrameElement) => Number(/scale\((.+)\)/.exec(frame.style.transform)![1]);
    expect(preview()).toEqual({
      slide: "960px",
      scale: "scale(0.5)",
      middle: [480, 270],
      covers: [1024, 604],
    });
    const measured = observers.length;
    // The browser's own report: nothing of React's around it, and no other report after it.
    vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", false);
    const now = (() => {
      try {
        area.report(1200, 540);
        area.report(768, 540);
        return preview();
      } finally {
        vi.unstubAllGlobals();
      }
    })();
    expect(now.slide).toBe("768px");
    expect(now.scale).toBe("scale(0.4)");
    expect(now.middle.map(Math.round)).toEqual([384, 216]);
    expect(now.covers.map(Math.round)).toEqual([832, 604]);
    // The preview was not measured for it: no observer but the ones there were.
    expect(observers).toHaveLength(measured);
    expect(observers.some((observer) => observer.target.querySelector(":scope > iframe"))).toBe(false);
  });

  it("resizes the slide the timeline played on from along with the one it covers", () => {
    const { container } = render(<Stage />);
    act(() => useApp.setState({ finalState: true }));
    act(() => setSlideClock({ slide: "intro", at: 1 }));
    for (const frame of container.querySelectorAll("iframe")) fireEvent.load(frame);
    act(() => {
      useApp.getState().select("outro");
      setSlideClock({ slide: "outro", at: 0 });
    });
    const scales = () => [...container.querySelectorAll("iframe")].map((frame) => frame.style.transform);
    expect(container.querySelector("[data-stage-leaving] iframe")).not.toBeNull();
    expect(scales()).toEqual(["scale(0.5)", "scale(0.5)"]);
    const left = container.querySelector("[data-stage-leaving] iframe")!.getAttribute("src");
    const area = observers.find((observer) => observer.target === screen.getByTestId("stage-area"))!;
    act(() => area.report(768, 540));
    expect(scales()).toEqual(["scale(0.4)", "scale(0.4)"]);
    // It is held otherwise: the same document, whatever the stage would show of that slide now.
    expect(container.querySelector("[data-stage-leaving] iframe")!.getAttribute("src")).toBe(left);
    act(() => setSlideClock(null));
  });

  it("looks through the page for the preview at most once for a message, and not for the next from the same one", () => {
    const { frame } = editing();
    const inArea = vi.spyOn(screen.getByTestId("stage-area"), "querySelectorAll");
    const inPage = vi.spyOn(document, "querySelectorAll");
    for (let step = 1; step <= 60; step++) {
      fromFrame(frame, { type: "slop:edit-geometry", slide: "intro", geometry: geometry(step, step) });
      fromFrame(frame, { type: "slop:view", slide: "intro", x: step, y: step, k: 1 });
    }
    // The editor loaded and reported before: the stage knows the preview these come from.
    expect(inArea).not.toHaveBeenCalled();
    expect(inPage).not.toHaveBeenCalled();
  });

  it("does not put the tools away again with every render in Edit mode", () => {
    const setReviewVisible = vi.fn(useApp.getState().setReviewVisible);
    useApp.setState({ setReviewVisible });
    render(<Stage />);
    act(() => useApp.getState().setMode("edit"));
    const before = renders().stage;
    const updates = vi.fn();
    const stop = useApp.subscribe(updates);
    // The stage renders for other reasons, a tool picked say.
    act(() => useApp.setState({ editTool: "rect" }));
    act(() => useApp.setState({ editTool: "select" }));
    stop();
    expect(renders().stage).toBeGreaterThan(before);
    // Nothing followed from those renders: no tool put away again, no state set.
    expect(updates).toHaveBeenCalledTimes(2);
    expect(renders().stage - before).toBe(2);
  });
});
