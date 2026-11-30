import { ChevronRight } from "lucide-react";
import type { Ref } from "react";

import type { Deck, Slide } from "../../lib/api";
import { chosenIndexes, chosenText, slidesProblem } from "../../lib/export";
import { cn } from "../../lib/utils";
import { useApp } from "../../store";

/** The slides an export takes, as the dialog's choice and the deck stand. */
export interface ChosenSlides {
  /** Those exported, in deck order. */
  slides: Slide[];
  /** Why nothing can be exported as they are chosen; null when something can. */
  problem: string | null;
}

/** The slides of `deck` chosen in the export dialog (the store's `exportChosen`), for every format alike. */
export function useChosenSlides(deck: Deck): ChosenSlides {
  const chosen = useApp((s) => s.exportChosen);
  const indexes = chosenIndexes(deck.slides, chosen);
  return {
    slides: indexes.flatMap((index) => deck.slides[index] ?? []),
    problem: slidesProblem(deck.slides, chosen),
  };
}

/**
 * Which slides are exported, for every format alike, under the list of formats: one button that
 * says how many are chosen ("11 of 12 slides"; as a warning, that none is) and shows the slides
 * to choose from in place of the format's options (see ./SlidePicker.tsx); pressed again, it
 * puts them away. What is chosen is the store's (`exportChosen`), so it holds from one format to
 * the next.
 */
export function SlideSelector(props: {
  deck: Deck;
  open: boolean;
  onToggle: () => void;
  ref?: Ref<HTMLButtonElement>;
}) {
  const { deck, open } = props;
  const chosen = useApp((s) => s.exportChosen);
  const none = chosenIndexes(deck.slides, chosen).length === 0;
  return (
    <div className="mt-auto flex min-w-0 flex-col border-t pt-3">
      <button
        ref={props.ref}
        type="button"
        aria-expanded={open}
        title={open ? "Back to the format's options" : "Choose the slides to export"}
        onClick={props.onToggle}
        className={cn(
          "flex min-w-0 items-center gap-2 rounded-md px-2 py-1.5 text-left hover:bg-accent",
          "focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring",
          open && "bg-accent",
        )}
      >
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-xs font-medium">Slides</span>
          <span
            data-testid="export-slides"
            className={cn("truncate text-2xs tabular-nums", none ? "text-destructive" : "text-muted-foreground")}
          >
            {chosenText(deck.slides, chosen)}
          </span>
        </span>
        <ChevronRight aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground" />
      </button>
    </div>
  );
}
