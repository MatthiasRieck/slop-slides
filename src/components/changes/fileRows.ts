import { Paperclip } from "lucide-react";

import type { Attachment, FileChange, FileStatus, SlideChange } from "../../lib/api";
import { MARKS, type Mark, type RestoreAction, slideNumbers } from "./changeRows";

/** The files around the deck (its images and other attachments), as the header counts them. */
export const FILES: Mark = {
  label: "Files",
  icon: Paperclip,
  color: "bg-secondary text-secondary-foreground",
  ring: "ring-input",
};

const FILE_MARKS: Record<FileStatus, Mark> = {
  added: MARKS.added,
  modified: MARKS.modified,
  deleted: { ...MARKS.removed, label: "Deleted" },
};

/** How a file's kind of change looks: as a slide's does. */
export const fileMarkOf = (status: FileStatus): Mark => FILE_MARKS[status];

/** Whether a file is a picture the list can show small, going by its name. */
export const isImage = (path: string) => /\.(png|jpe?g|gif|webp|svg|avif)$/i.test(path);

/** A path as its folder, with the `/` it ends in, and its name. */
export function splitPath(path: string): { folder: string; name: string } {
  const at = path.lastIndexOf("/") + 1;
  return { folder: path.slice(0, at), name: path.slice(at) };
}

/** The slides that refer to a file, in the deck's order: each one's row in the list and its number. */
export function slidesUsing(file: Pick<FileChange, "slides">, rows: SlideChange[]): { key: string; number: number }[] {
  const numbers = slideNumbers(rows);
  return rows.flatMap((row) => {
    const number = numbers.get(row.key);
    return row.id && number && file.slides.includes(row.id) ? [{ key: row.key, number }] : [];
  });
}

/** Where the deck uses a file, in words, when no slide of the list stands for it. */
export function usageOf(file: Pick<FileChange, "used" | "slides">): string {
  if (!file.used) return "Not used by this deck";
  return file.slides.length === 0 ? "Used by the shared styles" : "Used by this deck";
}

/** "Slide 2" or "Slides 2, 5". */
export const slidesLabel = (numbers: number[]) => `${numbers.length === 1 ? "Slide" : "Slides"} ${numbers.join(", ")}`;

/**
 * What putting a file back as committed is called and does; null for a new file, which the last
 * commit has no version of: taking it away could not be undone.
 */
export function fileDiscardOf(status: FileStatus): RestoreAction | null {
  switch (status) {
    case "added":
      return null;
    case "deleted":
      return { label: "Bring back", title: "Put this file back, as it was committed", destructive: false };
    case "modified":
      return {
        label: "Discard changes",
        title: "Put this file back as committed, losing what changed since",
        destructive: true,
      };
  }
}

/** What the Stage / Unstage button of a file says it does. */
export function fileStageTitle(file: Pick<FileChange, "staged" | "status">): string {
  if (file.staged) return "Take this file out of the next commit";
  return file.status === "deleted"
    ? "Take this file out of the deck with the next commit"
    : "Add this file to the next commit";
}

/** A file's row to a screen reader: "assets/a.png, added, staged, not used by this deck". */
export const describeFile = (file: FileChange) =>
  [
    file.path,
    fileMarkOf(file.status).label.toLowerCase(),
    file.staged && "staged",
    !file.used && "not used by this deck",
  ]
    .filter(Boolean)
    .join(", ");

/** An attachment's row to a screen reader: "assets/a.png, not used by this deck". */
export const describeAttachment = (file: Attachment) =>
  [file.path, !file.used && "not used by this deck"].filter(Boolean).join(", ");

/** What the heading of the committed attachments says of them: how many the deck does not use, if any. */
export function unusedLabel(attachments: Attachment[]): string | null {
  const unused = attachments.filter((file) => !file.used).length;
  return unused === 0 ? null : `${unused} not used`;
}
