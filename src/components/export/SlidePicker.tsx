import { Check, EyeOff } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { FieldDescription, FieldError } from "@/components/ui/field";
import { Input } from "@/components/ui/input";

import type { Deck, ExportSlide, Slide } from "../../lib/api";
import {
  chooseLabel,
  chosenIndexes,
  selectAll,
  selectCurrent,
  selectIndexes,
  selectNone,
  selectRail,
  selectRange,
  slideName,
  slidesProblem,
  slidesSummary,
  toggleChosen,
} from "../../lib/export";
import { isMod } from "../../lib/keys";
import { type Pixels, pixelsOf } from "../../lib/slideSize";
import { cn } from "../../lib/utils";
import { railSelection, useApp } from "../../store";
import { SlideFrame, useSlideVersion } from "../SlideFrame";

/** How many slides the picker shows side by side; ↑ and ↓ move by as many. */
export const PICKER_COLUMNS = 4;

/**
 * The slides to export, to choose from, in place of a format's options (the selector under the
 * formats shows and hides it, see ./SlideSelector.tsx): every slide of the deck as a thumbnail
 * that is pressed to take it in or leave it out, with its number and its name. Chosen ones are
 * ringed and ticked. A slide hidden in the deck is marked "Hidden", its picture as clear as any:
 * chosen, it is exported as a showing slide.
 *
 * Over them, quick ways to choose: all, those not hidden (while some are hidden: the choice the
 * dialog opens with), none, the slide on the stage, those picked in the slide list (while several
 * are), and numbers typed as a print dialog takes them ("1-3, 5, 8-"), which choose on Enter, and
 * when the field or the picker is left: what was typed is never dropped unseen. Done stays while
 * the numbers have something wrong with them, and says what.
 *
 * The thumbnails are the rail's (`SlideFrame`, lazy): only those in view or near it load. A slide
 * that shares its id with another is shown by its place, so each has its own picture. They
 * are one tab stop: the arrows, Home and End move among them, Space and Enter choose, ⇧ with an
 * arrow or a click takes everything from where it started in, and ⌘A all.
 */
export function SlidePicker({ deck, onDone }: { deck: Deck; onDone: () => void }) {
  const chosen = useApp((s) => s.exportChosen);
  const selected = useApp((s) => s.selected);
  const railSelected = useApp((s) => s.railSelected);
  const choose = useApp((s) => s.chooseExportSlides);
  const { slides } = deck;
  const indexes = chosenIndexes(slides, chosen);
  const on = new Set(indexes);
  const picked = railSelection({ deck, selected, railSelected });
  const problem = slidesProblem(slides, chosen);
  const hasHidden = slides.some((slide) => slide.hidden);
  const size = pixelsOf(deck);

  // The numbers as typed, and what is wrong with them; neither outlives the picker.
  const [range, setRange] = useState("");
  const [rangeProblem, setRangeProblem] = useState<string | null>(null);
  // The thumbnail the Tab key stops at: the first chosen one to begin with.
  const [active, setActive] = useState(() => indexes[0] ?? 0);
  const current = Math.min(active, Math.max(0, slides.length - 1));
  // Where a ⇧-click's or a ⇧-arrow's run starts: the thumbnail pressed or left last.
  const anchor = useRef(current);
  const grid = useRef<HTMLDivElement>(null);

  // The numbers that were chosen as they stand in the field: they are not chosen a second time
  // when the field or the picker is left, over what the deck or a press has made of them since.
  const entered = useRef("");

  /** Chooses by a button: what was typed no longer says what is chosen. */
  const quick = (next: ExportSlide[] | null) => {
    setRange("");
    entered.current = "";
    setRangeProblem(null);
    choose(next);
  };
  /** Chooses the numbers typed, if any; false when they have something wrong, which is then said. */
  const applyRange = () => {
    if (range.trim() === "") {
      setRangeProblem(null);
      return true;
    }
    const next = selectRange(slides, range);
    setRangeProblem("problem" in next ? next.problem : null);
    if ("chosen" in next) {
      choose(next.chosen);
      entered.current = range;
    }
    return "chosen" in next;
  };
  /** The same for numbers typed and not entered yet. */
  const applyTyped = () => range === entered.current || applyRange();
  // Numbers typed and not yet chosen are, when the picker goes any other way (Back, Escape, the
  // selector, a format): they are what was asked for. With the dialog itself, they go.
  const typed = useRef({ range, slides });
  typed.current = { range, slides };
  useEffect(
    () => () => {
      const { range, slides } = typed.current;
      const app = useApp.getState();
      if (range.trim() === "" || range === entered.current || app.exportDialog === null) return;
      const next = selectRange(slides, range);
      if ("chosen" in next) app.chooseExportSlides(next.chosen);
    },
    [],
  );
  // Slides that share their id with another: an id says which slide only of the others.
  const shared = useMemo(() => {
    const seen = new Set<string>();
    return new Set(slides.flatMap((slide) => (seen.has(slide.id) || !seen.add(slide.id) ? [slide.id] : [])));
  }, [slides]);

  // Given to every thumbnail, so they read what is chosen when pressed, and stay the same function.
  const press = useCallback((index: number, extend: boolean) => {
    const app = useApp.getState();
    const all = app.deck?.slides ?? [];
    setRange("");
    entered.current = "";
    setRangeProblem(null);
    if (extend) {
      const [from, to] = [Math.min(anchor.current, index), Math.max(anchor.current, index)];
      const run = Array.from({ length: to - from + 1 }, (_, i) => from + i);
      app.chooseExportSlides(selectIndexes(all, [...chosenIndexes(all, app.exportChosen), ...run]));
    } else {
      anchor.current = index;
      app.chooseExportSlides(toggleChosen(all, app.exportChosen, index));
    }
  }, []);
  const focused = useCallback((index: number) => setActive(index), []);

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key.toLowerCase() === "a" && isMod(event) && !event.shiftKey && !event.altKey) {
      event.preventDefault();
      quick(selectAll(slides));
      return;
    }
    if (isMod(event) || event.altKey) return;
    const last = slides.length - 1;
    const to: Record<string, number> = {
      ArrowLeft: current - 1,
      ArrowRight: current + 1,
      ArrowUp: current - PICKER_COLUMNS,
      ArrowDown: current + PICKER_COLUMNS,
      Home: 0,
      End: last,
    };
    const next = to[event.key];
    if (next === undefined) return;
    event.preventDefault();
    // Under the last full row, ↓ goes to the last slide rather than nowhere.
    const below = event.key === "ArrowDown" && Math.floor(current / PICKER_COLUMNS) < Math.floor(last / PICKER_COLUMNS);
    const target = next > last && below ? last : next;
    if (target < 0 || target > last) return;
    if (event.shiftKey) press(target, true);
    else anchor.current = target;
    setActive(target);
    grid.current?.querySelector<HTMLElement>(`[data-export-slide="${target}"]`)?.focus();
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 flex-col gap-2 px-5 pt-4 pb-3">
        <div className="flex flex-wrap items-center gap-1.5">
          <Button variant="outline" size="xs" onClick={() => quick(selectAll(slides))}>
            All
          </Button>
          {hasHidden && (
            <Button variant="outline" size="xs" tooltip="Every slide that is not hidden" onClick={() => quick(null)}>
              Not hidden
            </Button>
          )}
          <Button variant="outline" size="xs" onClick={() => quick(selectNone())}>
            None
          </Button>
          <Button
            variant="outline"
            size="xs"
            disabled={selected === null}
            onClick={() => quick(selectCurrent(slides, selected))}
          >
            Current slide
          </Button>
          {railSelected.length > 1 && (
            <Button
              variant="outline"
              size="xs"
              tooltip="The slides selected in the slide list"
              onClick={() => quick(selectRail(slides, picked))}
            >
              Selected ({picked.length})
            </Button>
          )}
          <Input
            size="sm"
            aria-label="Slide numbers"
            placeholder="1-3, 5, 8-"
            autoComplete="off"
            spellCheck={false}
            value={range}
            aria-invalid={rangeProblem !== null || undefined}
            title="Slide numbers and ranges; Enter chooses them"
            onBlur={applyTyped}
            onChange={(event) => {
              setRange(event.target.value);
              setRangeProblem(null);
            }}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || isMod(event)) return;
              event.preventDefault();
              applyRange();
            }}
            className="ml-auto w-36 tabular-nums"
          />
        </div>
        {rangeProblem && (
          <p role="alert" className="text-right text-2xs text-destructive">
            {rangeProblem}
          </p>
        )}
      </div>
      {/* biome-ignore lint/a11y/useSemanticElements: a group of toggle buttons moved through with the arrows; a fieldset is for form fields */}
      {/* biome-ignore lint/a11y/noNoninteractiveElementInteractions: the keys are the buttons' in it, which the arrows move among */}
      <div
        ref={grid}
        role="group"
        aria-label="Slides to export"
        onKeyDown={onKeyDown}
        className="grid min-h-0 flex-1 auto-rows-min gap-x-3 gap-y-2 overflow-y-auto px-5 pt-1 pb-4"
        style={{ gridTemplateColumns: `repeat(${PICKER_COLUMNS}, minmax(0, 1fr))` }}
      >
        {slides.map((slide, index) => (
          <PickerSlide
            // By where it is: slides need not have ids of their own.
            // biome-ignore lint/suspicious/noArrayIndexKey: several slides may share an id, or have none
            key={index}
            deckId={deck.id}
            slide={slide}
            // By its place where the id is another slide's too ("#3", as a slide without an id is named).
            frameId={shared.has(slide.id) ? `#${index + 1}` : slide.id}
            index={index}
            size={size}
            on={on.has(index)}
            tabStop={index === current}
            onPress={press}
            onFocused={focused}
          />
        ))}
      </div>
      <div className="flex shrink-0 items-center gap-3 border-t px-5 py-3">
        {problem ? (
          <FieldError className="min-w-0 flex-1 text-xs">{problem}</FieldError>
        ) : (
          <FieldDescription data-testid="export-chosen" role="status" className="min-w-0 flex-1 text-xs tabular-nums">
            {slidesSummary(slides, chosen)}
          </FieldDescription>
        )}
        <Button
          size="sm"
          tooltip="Back to the format's options"
          shortcut="escape"
          onClick={() => {
            // Numbers still in the field are chosen first; wrong ones keep the picker to say so.
            if (applyTyped()) onDone();
          }}
        >
          Done
        </Button>
      </div>
    </div>
  );
}

/**
 * One slide to choose: its thumbnail as the rail shows it, a button that is pressed while the
 * slide is chosen, and under it the slide's number and name. Memoized, and given nothing that
 * changes with the others: choosing one renders that one.
 */
const PickerSlide = memo(function PickerSlide(props: {
  deckId: string;
  slide: Slide;
  /** What its picture is asked for by: its id, or its place ("#3") when the id is not its alone. */
  frameId: string;
  index: number;
  size: Pixels;
  on: boolean;
  /** The one of them the Tab key stops at. */
  tabStop: boolean;
  onPress: (index: number, extend: boolean) => void;
  onFocused: (index: number) => void;
}) {
  const { slide, index, on } = props;
  const version = useSlideVersion(slide);
  const name = slideName(slide);
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <button
        type="button"
        data-export-slide={index}
        data-autofocus={props.tabStop || undefined}
        tabIndex={props.tabStop ? 0 : -1}
        aria-pressed={on}
        aria-label={chooseLabel(index, slide)}
        onClick={(event) => props.onPress(index, event.shiftKey)}
        onFocus={() => props.onFocused(index)}
        className={cn(
          "relative block w-full overflow-hidden rounded-md shadow-thumbnail",
          "focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-ring",
          on ? "ring-2 ring-primary ring-offset-2 ring-offset-background" : "hover:ring-1 hover:ring-input",
        )}
      >
        {/* As clear as any other slide, hidden or not: chosen, it is exported showing. */}
        <SlideFrame deckId={props.deckId} slideId={props.frameId} version={version} size={props.size} thumbnail lazy />
        {/* Over the slide, so every press on it is the button's (see ../rail/Thumbnail.tsx). */}
        <span aria-hidden data-thumbnail-cover className="absolute inset-0" />
        <span
          aria-hidden
          data-testid="chosen-mark"
          className={cn(
            "absolute top-1 left-1 flex size-4 items-center justify-center rounded-full border",
            on
              ? "border-primary bg-primary text-primary-foreground"
              : "border-overlay-foreground/70 bg-overlay/40 text-transparent",
          )}
        >
          <Check className="size-3" />
        </span>
        {slide.hidden && (
          <span
            aria-hidden
            data-testid="hidden-badge"
            title="Hidden in the deck; exported as a showing slide when chosen"
            className="absolute top-1 right-1 flex items-center gap-0.5 rounded bg-overlay px-1 py-0.5 text-[10px] leading-none font-medium text-overlay-foreground"
          >
            <EyeOff className="size-2.5" />
            Hidden
          </span>
        )}
      </button>
      <span aria-hidden className="flex min-w-0 gap-1 text-2xs text-muted-foreground">
        <span className={cn("shrink-0 tabular-nums", on && "font-semibold text-foreground")}>{index + 1}</span>
        {name && <span className="truncate">{name}</span>}
      </span>
    </div>
  );
});
