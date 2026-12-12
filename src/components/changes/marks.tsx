import { Check } from "lucide-react";

import { cn } from "../../lib/utils";
import type { Mark } from "./changeRows";

/** The round icon of a kind of change. */
export function MarkBadge({ mark, small, className }: { mark: Mark; small?: boolean; className?: string }) {
  const { label, icon: Icon, color } = mark;
  return (
    <span
      data-testid="change-mark"
      title={label}
      className={cn(
        "flex shrink-0 items-center justify-center rounded-full shadow-md",
        small ? "size-4" : "size-6",
        color,
        className,
      )}
    >
      <Icon className={small ? "size-2.5" : "size-3.5"} />
    </span>
  );
}

/** The check beside the name of what is staged, in a row of its own. */
export function StagedDot() {
  return (
    <span
      data-testid="staged-mark"
      title="Staged"
      className="shrink-0 rounded-full bg-overlay p-0.5 text-overlay-foreground"
    >
      <Check className="size-2.5" />
    </span>
  );
}
