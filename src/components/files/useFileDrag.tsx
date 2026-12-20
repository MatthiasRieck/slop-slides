import { File, ImageIcon } from "lucide-react";
import type React from "react";
import { type RefObject, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { type DropPoint, dropCovered, dropFiles, hoverFiles, isImage } from "../../lib/drop";
import { absolutePath } from "../../lib/fileTree";
import { cn } from "../../lib/utils";

/** How far the pointer goes, in CSS pixels, before a press on a file becomes a drag. */
export const DRAG_THRESHOLD = 5;

/** A file being dragged out of the tree: its name, and where the pointer is. */
interface Dragged {
  name: string;
  point: DropPoint;
  /** Something there (the slide being edited) would take it. */
  covered: boolean;
}

/**
 * Drags files out of the workspace's tree as if from another app: an image let go on the slide
 * being edited goes on it, any file let go on the chat is attached (see ../../lib/drop.ts).
 * Let go back over the tree, or with Escape, nothing happens. A press that does not move far
 * stays a click, which opens the file.
 *
 * `onPointerDown` goes on the tree; rows say what they are with `data-path` and `data-kind`.
 */
export function useFileDrag(root: string, treeRef: RefObject<HTMLElement | null>) {
  const [dragged, setDragged] = useState<Dragged | null>(null);
  const stop = useRef<(() => void) | null>(null);
  useEffect(() => () => stop.current?.(), []);

  const onPointerDown = (event: React.PointerEvent) => {
    if (event.button !== 0 || event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return;
    const row = (event.target as Element).closest<HTMLElement>("[role=treeitem]");
    const path = row?.dataset.path;
    if (!row || !path || row.dataset.kind === "directory") return;
    stop.current?.();
    const start = { x: event.clientX, y: event.clientY };
    const name = path.split("/").pop() ?? path;
    const pointerId = event.pointerId;
    let dragging = false;

    const inTree = (point: DropPoint) => {
      const box = treeRef.current?.getBoundingClientRect();
      return !!box && point.x >= box.left && point.x <= box.right && point.y >= box.top && point.y <= box.bottom;
    };
    const finish = () => {
      window.removeEventListener("pointermove", onMove, true);
      window.removeEventListener("pointerup", onUp, true);
      window.removeEventListener("pointercancel", onCancel, true);
      window.removeEventListener("keydown", onKey, true);
      if (row.hasPointerCapture?.(pointerId)) row.releasePointerCapture(pointerId);
      stop.current = null;
      if (dragging) {
        hoverFiles(false);
        setDragged(null);
      }
    };
    const onMove = (move: PointerEvent) => {
      if (move.pointerId !== pointerId) return;
      const point = { x: move.clientX, y: move.clientY };
      if (!dragging) {
        if (Math.hypot(point.x - start.x, point.y - start.y) < DRAG_THRESHOLD) return;
        dragging = true;
        // Kept on the row, the pointer is heard over the slide's frame too.
        row.setPointerCapture?.(pointerId);
      }
      move.preventDefault();
      const back = inTree(point);
      hoverFiles(!back, back ? null : point);
      setDragged({ name, point, covered: !back && dropCovered(point) });
    };
    const onUp = (up: PointerEvent) => {
      if (up.pointerId !== pointerId) return;
      const point = { x: up.clientX, y: up.clientY };
      const dropped = dragging && !inTree(point);
      if (dragging) swallowClick();
      finish();
      if (dropped) dropFiles([absolutePath(root, path)], point);
    };
    const onCancel = (cancel: PointerEvent) => {
      if (cancel.pointerId === pointerId) finish();
    };
    const onKey = (key: KeyboardEvent) => {
      if (key.key !== "Escape" || !dragging) return;
      key.preventDefault();
      key.stopPropagation();
      finish();
    };
    window.addEventListener("pointermove", onMove, true);
    window.addEventListener("pointerup", onUp, true);
    window.addEventListener("pointercancel", onCancel, true);
    window.addEventListener("keydown", onKey, true);
    stop.current = finish;
  };

  const ghost = dragged && <DragGhost {...dragged} />;
  return { onPointerDown, ghost };
}

/** The click a drag ends with is not one: it would open the file that was dragged. */
function swallowClick() {
  const swallow = (event: MouseEvent) => {
    event.stopPropagation();
    event.preventDefault();
  };
  window.addEventListener("click", swallow, { capture: true, once: true });
  // A drag that ends away from where it started has no click to follow it.
  setTimeout(() => window.removeEventListener("click", swallow, true), 0);
}

/** The file under the pointer while it is dragged; it lights up over what would take it. */
function DragGhost({ name, point, covered }: Dragged) {
  const Icon = isImage(name) ? ImageIcon : File;
  return createPortal(
    <div
      data-testid="file-drag-ghost"
      data-covered={covered || undefined}
      style={{ left: point.x + 12, top: point.y + 12 }}
      className={cn(
        "pointer-events-none fixed z-50 flex max-w-60 items-center gap-1.5 rounded-md border bg-popover px-2 py-1 text-xs text-popover-foreground shadow-md",
        covered && "border-primary ring-2 ring-primary/30",
      )}
    >
      <Icon className="size-3.5 shrink-0 text-muted-foreground" />
      <span className="truncate">{name}</span>
    </div>,
    document.body,
  );
}
