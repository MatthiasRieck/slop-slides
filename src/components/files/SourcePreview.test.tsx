import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { SourcePreview } from "./SourcePreview";

const content = () => screen.getByLabelText(/^Contents of/);

describe("SourcePreview", () => {
  it("shows the text with its lines numbered and colored, to read only", () => {
    render(<SourcePreview path="src/app.ts" text={'const a = "x";\nlet b;'} wrap={false} />);
    expect(content().textContent).toContain('const a = "x";');
    expect(document.querySelector(".cm-lineNumbers")!.textContent).toContain("2");
    expect(document.querySelector(".tok-keyword")!.textContent).toBe("const");
    expect(content().getAttribute("contenteditable")).toBe("false");
    expect(content().tabIndex).toBe(0);
  });

  it("follows the file and the wrapping without starting over", () => {
    const { rerender } = render(<SourcePreview path="a.txt" text={"one\ntwo"} wrap={false} />);
    const editor = document.querySelector(".cm-editor");
    expect(content().classList.contains("cm-lineWrapping")).toBe(false);
    rerender(<SourcePreview path="a.txt" text={"one\nthree"} wrap />);
    expect(content().textContent).toBe("onethree");
    expect(content().classList.contains("cm-lineWrapping")).toBe(true);
    expect(document.querySelector(".cm-editor")).toBe(editor);
  });

  it("opens its search with ⌘F from anywhere, unless something else took the keys", () => {
    render(<SourcePreview path="a.txt" text="one" wrap={false} />);
    const taken = new KeyboardEvent("keydown", { key: "f", ctrlKey: true, metaKey: true, cancelable: true });
    taken.preventDefault();
    window.dispatchEvent(taken);
    expect(document.querySelector(".cm-search")).toBeNull();
    fireEvent.keyDown(document.body, { key: "f", ctrlKey: true, metaKey: true });
    expect(document.querySelector(".cm-search")).not.toBeNull();
  });
});
