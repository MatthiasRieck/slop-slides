import { act, render, screen } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useContentSize } from "./useContentSize";

/** The observers made, each reporting the sizes a test hands it. */
const observers: { report: (width: number, height: number) => void; disconnected: boolean }[] = [];

class ReportingObserver {
  private entry: (typeof observers)[number];
  constructor(callback: ResizeObserverCallback) {
    this.entry = {
      report: (width, height) =>
        callback([{ contentRect: { width, height } } as ResizeObserverEntry], this as unknown as ResizeObserver),
      disconnected: false,
    };
    observers.push(this.entry);
  }
  observe() {}
  unobserve() {}
  disconnect() {
    this.entry.disconnected = true;
  }
}

let renders = 0;

function Measured() {
  const ref = useRef<HTMLDivElement>(null);
  const size = useContentSize(ref);
  renders++;
  return <div ref={ref}>{size ? `${size.width}x${size.height}` : "unmeasured"}</div>;
}

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  observers.length = 0;
});

describe("useContentSize", () => {
  it("is null until measured, then follows the box as it resizes, and stops watching on unmount", () => {
    vi.stubGlobal("ResizeObserver", ReportingObserver);
    const { unmount } = render(<Measured />);
    expect(screen.getByText("unmeasured")).toBeTruthy();
    act(() => observers[0]!.report(320, 180));
    expect(screen.getByText("320x180")).toBeTruthy();
    act(() => observers[0]!.report(640, 360));
    expect(screen.getByText("640x360")).toBeTruthy();
    unmount();
    expect(observers[0]!.disconnected).toBe(true);
  });

  it("renders once for a size reported twice, or one less than a pixel off", () => {
    vi.stubGlobal("ResizeObserver", ReportingObserver);
    render(<Measured />);
    act(() => observers[0]!.report(320, 180));
    const measured = renders;
    act(() => observers[0]!.report(320, 180));
    act(() => observers[0]!.report(320.3, 179.8));
    expect(renders).toBe(measured);
    expect(screen.getByText("320x180")).toBeTruthy();
    act(() => observers[0]!.report(321, 180));
    expect(renders).toBe(measured + 1);
  });

  // A browser reports after it has laid the page out and before it paints it. Rendered only later,
  // what is sized by the box is painted once at the size the box had before: it trails a window
  // that is resized by a frame, and shakes.
  it("has rendered the new size by the time the report returns, so it is in the frame painted next", () => {
    vi.stubGlobal("ResizeObserver", ReportingObserver);
    render(<Measured />);
    // As a browser reports: on its own, outside anything React knows of.
    vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", false);
    observers[0]!.report(320, 180);
    expect(screen.getByText("320x180")).toBeTruthy();
    observers[0]!.report(300, 170);
    expect(screen.getByText("300x170")).toBeTruthy();
  });

  it("takes a report made while it starts observing, where React cannot render at once", () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    vi.stubGlobal(
      "ResizeObserver",
      class extends ReportingObserver {
        observe() {
          observers.at(-1)!.report(640, 360);
        }
      },
    );
    render(<Measured />);
    expect(screen.getByText("640x360")).toBeTruthy();
    expect(errors).not.toHaveBeenCalled();
  });
});
