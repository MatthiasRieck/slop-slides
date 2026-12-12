import { describe, expect, it } from "vitest";

import type { FileChange, SlideChange, SlideStatus } from "../../lib/api";
import { MARKS } from "./changeRows";
import {
  describeAttachment,
  describeFile,
  fileDiscardOf,
  fileMarkOf,
  fileStageTitle,
  isImage,
  slidesLabel,
  slidesUsing,
  splitPath,
  unusedLabel,
  usageOf,
} from "./fileRows";

const file = (more: Partial<FileChange> = {}): FileChange => ({
  path: "assets/a.png",
  status: "added",
  staged: false,
  used: true,
  slides: [],
  ...more,
});

const row = (status: SlideStatus, id: string): SlideChange => ({
  key: status === "removed" ? `removed:${id}` : id,
  status,
  id: status === "removed" ? null : id,
  oldId: status === "added" ? null : id,
  details: [],
  moved: false,
  oldNumber: null,
  staged: false,
  moveStaged: false,
});

describe("file rows", () => {
  it("knows a picture by its name", () => {
    for (const name of ["a.png", "a.JPG", "b/c.jpeg", "a.gif", "a.webp", "a.svg", "a.avif"]) {
      expect(isImage(name), name).toBe(true);
    }
    for (const name of ["a.pdf", "png", "a.png.txt", "fonts/a.woff2"]) expect(isImage(name), name).toBe(false);
  });

  it("splits a path into its folder and name", () => {
    expect(splitPath("assets/img/a.png")).toEqual({ folder: "assets/img/", name: "a.png" });
    expect(splitPath("notes.txt")).toEqual({ folder: "", name: "notes.txt" });
  });

  it("marks a file as a slide with the same kind of change, and a gone one as deleted", () => {
    expect(fileMarkOf("added")).toBe(MARKS.added);
    expect(fileMarkOf("modified")).toBe(MARKS.modified);
    expect(fileMarkOf("deleted")).toMatchObject({ label: "Deleted", color: MARKS.removed.color });
  });

  it("numbers the slides that use a file as the list does, past the removed ones", () => {
    const rows = [row("unchanged", "a"), row("removed", "gone"), row("modified", "b"), row("added", "c")];
    expect(slidesUsing(file({ slides: ["c", "b"] }), rows)).toEqual([
      { key: "b", number: 2 },
      { key: "c", number: 3 },
    ]);
    expect(slidesUsing(file({ slides: ["elsewhere"] }), rows)).toEqual([]);
    expect(slidesLabel([2])).toBe("Slide 2");
    expect(slidesLabel([2, 5])).toBe("Slides 2, 5");
  });

  it("says where a file is used when no slide stands for it", () => {
    expect(usageOf(file({ used: false }))).toBe("Not used by this deck");
    expect(usageOf(file())).toBe("Used by the shared styles");
  });

  it("never offers to discard a new file", () => {
    expect(fileDiscardOf("added")).toBeNull();
    expect(fileDiscardOf("modified")).toMatchObject({ label: "Discard changes", destructive: true });
    expect(fileDiscardOf("deleted")).toMatchObject({ label: "Bring back", destructive: false });
  });

  it("says what staging a file does", () => {
    expect(fileStageTitle(file())).toBe("Add this file to the next commit");
    expect(fileStageTitle(file({ status: "deleted" }))).toBe("Take this file out of the deck with the next commit");
    expect(fileStageTitle(file({ staged: true }))).toBe("Take this file out of the next commit");
  });

  it("describes a committed attachment, and counts those the deck does not use", () => {
    const used = { path: "assets/a.png", used: true, slides: ["a"] };
    const unused = { path: "assets/old.png", used: false, slides: [] };
    expect(describeAttachment(used)).toBe("assets/a.png");
    expect(describeAttachment(unused)).toBe("assets/old.png, not used by this deck");
    expect(unusedLabel([used])).toBeNull();
    expect(unusedLabel([used, unused, unused])).toBe("2 not used");
  });

  it("describes a file in words", () => {
    expect(describeFile(file())).toBe("assets/a.png, added");
    expect(describeFile(file({ status: "modified", staged: true, used: false }))).toBe(
      "assets/a.png, modified, staged, not used by this deck",
    );
  });
});
