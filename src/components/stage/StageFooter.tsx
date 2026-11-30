import {
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  EyeOff,
  Film,
  LayoutTemplate,
  Lock,
  Maximize,
  Search,
  Wand2,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { memo, useState } from "react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ButtonGroup } from "@/components/ui/button-group";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Slider } from "@/components/ui/slider";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { Slide } from "../../lib/api";
import { cn } from "../../lib/utils";
import { GRID_MAX, useApp } from "../../store";
import { LintStatus } from "../LintStatus";
import { LayoutPicker } from "../Templates";
import { useSlideReport } from "./editorState";
import { isMoved, useShownView, useStageView } from "./stageView";
import { sliderOf, ZOOM_LEVELS, ZOOM_STEP, zoomOf } from "./usePasteboard";

/**
 * The row under the slide: on the left the search and what shows or folds away the deck's
 * timeline under this row (see NarrationTimeline) and, with more slides picked than the stage
 * shows side by side, that it shows one, in the middle the arrows between slides and
 * where this one is (a field to jump to another), and on the right the zoom, what is wrong with
 * the slide or special about it (hidden, locked), its layout tools and the lint status.
 *
 * What the slide editor found running past the slide, and how far the slide is zoomed, it reads
 * for itself, where they show.
 */
export const StageFooter = memo(function StageFooter(props: {
  /** The current slide's place in the deck, -1 without one. */
  index: number;
  count: number;
  slide: Slide | undefined;
  onResetView: () => void;
  onZoomBy: (factor: number) => void;
  /** Zooms to `k` times the size the slide fits the stage at. */
  onZoomTo: (k: number) => void;
  /** The same for each zoom the slider passes as it is dragged. */
  onZoomThrough: (k: number) => void;
  /** Takes the selection out of the preview, for the screenshot Tidy layout sends. */
  onClearSelection: () => void;
}) {
  const { index, count, slide } = props;
  // What runs past the slide or is cut off, as the editor found.
  const overflow = useSlideReport((report) => report.overflow);
  const running = useApp((s) => s.running);
  const locked = !!slide?.locked;
  const picked = useApp((s) => s.railSelected.length);
  return (
    <div className="@container/footer grid h-10 shrink-0 grid-cols-[minmax(0,1fr)_auto_minmax(max-content,1fr)] items-center gap-2 px-3 text-xs text-muted-foreground">
      <div className="flex items-center gap-1">
        <Button
          variant="ghost"
          size="icon-xs"
          tooltip="Find in the slides"
          shortcut="mod+f"
          onClick={() => useApp.getState().openFind()}
        >
          <Search />
        </Button>
        <TimelineToggle />
        {picked > GRID_MAX && (
          <span
            data-testid="picked-note"
            title={`The stage shows up to ${GRID_MAX} picked slides side by side`}
            className="ml-1 truncate"
          >
            {picked} picked – showing one
          </span>
        )}
      </div>
      <div className="flex items-center gap-2">
        <Button
          variant="ghost"
          size="icon-xs"
          tooltip="Previous slide"
          shortcut="left"
          onClick={() => useApp.getState().selectRelative(-1)}
          disabled={index <= 0}
        >
          <ChevronLeft className="size-4" />
        </Button>
        <SlideCounter index={index} count={count} />
        <Button
          variant="ghost"
          size="icon-xs"
          tooltip="Next slide"
          shortcut="right"
          onClick={() => useApp.getState().selectRelative(1)}
          disabled={index >= count - 1}
        >
          <ChevronRight className="size-4" />
        </Button>
      </div>
      <div className="flex items-center justify-end">
        {slide && (
          <ZoomControls
            onFit={props.onResetView}
            onZoomBy={props.onZoomBy}
            onZoomTo={props.onZoomTo}
            onZoomThrough={props.onZoomThrough}
          />
        )}
        {overflow.length > 0 && (
          <Tooltip>
            <TooltipTrigger
              render={
                <Badge variant="ghost" data-testid="overflow-mark" className="mr-1 text-warning hover:text-warning" />
              }
            >
              <AlertTriangle data-icon="inline-start" />
              Overflow
            </TooltipTrigger>
            <TooltipContent className="block whitespace-pre-line">
              {`Runs past the slide or is cut off:\n${overflow.join("\n")}`}
            </TooltipContent>
          </Tooltip>
        )}
        {slide?.hidden && (
          <Button
            variant="ghost"
            size="xs"
            tooltip="Hidden: skipped when presenting. Click to show it again."
            onClick={() => void useApp.getState().setSlidesHidden([slide.id], false)}
            className="mr-1"
          >
            <EyeOff data-icon="inline-start" />
            Hidden
          </Button>
        )}
        {slide && locked && (
          <Button
            variant="ghost"
            size="xs"
            tooltip="Locked: neither you nor the agent can change this slide. Click to unlock it."
            onClick={() => void useApp.getState().setSlidesLocked([slide.id], false)}
            className="mr-1"
          >
            <Lock data-icon="inline-start" />
            Locked
          </Button>
        )}
        {slide && <ChangeLayoutButton disabled={running || locked} />}
        {slide && (
          <Button
            variant="ghost"
            size="xs"
            tooltip="Prepare a message, with a screenshot, asking the agent to rebuild this slide's layout, fixing overflow and clipping and keeping the elements you moved, rotated or scaled"
            disabled={running || locked}
            onClick={() => {
              props.onClearSelection();
              // Give the preview a frame to drop its selection outline before the screenshot.
              requestAnimationFrame(() => requestAnimationFrame(() => void useApp.getState().tidyLayout(overflow)));
            }}
            className={cn((slide.moved || overflow.length > 0) && "text-foreground")}
          >
            <Wand2 data-icon="inline-start" />
            Tidy layout
          </Button>
        )}
        <LintStatus />
      </div>
    </div>
  );
});

/**
 * Shows or folds away the timeline under the slide, which has what plays the deck in its own
 * bar. Named for what it shows either way, its state in whether it is pressed in.
 */
function TimelineToggle() {
  const open = useApp((s) => s.timelineOpen);
  const playable = useApp((s) => s.deck?.slides.some((slide) => !slide.hidden) ?? false);
  const label = open ? "Hide the timeline under the slide" : "Show the timeline under the slide";
  return (
    <Button
      variant="ghost"
      size="xs"
      aria-label={label}
      aria-pressed={open}
      tooltip={playable ? label : "Every slide is hidden: there is nothing to play"}
      disabled={!playable}
      onClick={() => useApp.getState().setTimelineOpen(!open)}
    >
      <Film data-icon="inline-start" />
      Timeline
    </Button>
  );
}

/**
 * Where the slide shown is in the deck, "3 / 20". Pressed, the 3 becomes a field: a number and
 * Enter go to that slide, Escape or leaving the field keeps the one shown.
 */
function SlideCounter({ index, count }: { index: number; count: number }) {
  const [typing, setTyping] = useState(false);
  const go = (text: string) => {
    setTyping(false);
    const number = Number.parseInt(text, 10);
    const slides = useApp.getState().deck?.slides ?? [];
    // Past either end goes to that end, as far as the number reaches.
    const slide = Number.isFinite(number) ? slides[Math.min(slides.length, Math.max(1, number)) - 1] : undefined;
    if (slide) useApp.getState().select(slide.id);
  };
  if (!typing) {
    return (
      <Button
        variant="ghost"
        size="xs"
        aria-label={`Slide ${index + 1} of ${count}. Go to a slide…`}
        tooltip="Go to a slide: type its number"
        disabled={count < 2}
        onClick={() => setTyping(true)}
        className="px-1.5 font-normal tabular-nums"
      >
        {index + 1} / {count}
      </Button>
    );
  }
  return (
    <span className="flex items-center gap-1 tabular-nums">
      <Input
        size="sm"
        autoFocus
        aria-label="Go to slide number"
        inputMode="numeric"
        defaultValue={index + 1}
        onFocus={(event) => event.currentTarget.select()}
        onBlur={() => setTyping(false)}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            go(event.currentTarget.value);
          } else if (event.key === "Escape") {
            // The field's own: nothing else that is open closes with it.
            event.stopPropagation();
            setTyping(false);
          }
        }}
        className="h-6 w-9 bg-background px-1 text-center text-foreground"
      />
      / {count}
    </span>
  );
}

/** A zoom level as the menu and the button write it. */
const percent = (zoom: number) => `${Math.round(zoom * 100)}%`;

/**
 * The stage's zoom: out, in, and between them a slider (if there is room); then how far it is
 * zoomed, which opens the levels to go to, and a button to fit the slide. "Fit" is the whole slide in the stage, where every slide starts; the percentages are the
 * slide's own pixels against the screen's, so 100% shows it at its real size. It follows the
 * pasteboard's view by itself, and renders when the zoom changes, not as the slide is panned.
 */
function ZoomControls(props: {
  onFit: () => void;
  onZoomBy: (factor: number) => void;
  onZoomTo: (k: number) => void;
  onZoomThrough: (k: number) => void;
}) {
  // How far the view is zoomed once it is panned or zoomed; null while it shows the whole slide.
  const zoomed = useShownView((view) => (view && isMoved(view) ? view.k : null));
  const fitScale = useStageView((s) => s.fitScale);
  const moved = zoomed !== null;
  const zoom = (zoomed ?? 1) * fitScale;
  const level = moved ? percent(zoom) : "Fit";
  return (
    <ButtonGroup aria-label="Zoom" className="mr-1 items-center">
      <Button
        variant="ghost"
        size="icon-xs"
        tooltip="Zoom out"
        shortcut="mod+-"
        onClick={() => props.onZoomBy(1 / ZOOM_STEP)}
      >
        <ZoomOut />
      </Button>
      <div className="hidden w-20 px-1 @3xl/footer:block">
        <Slider
          aria-label="Zoom"
          value={sliderOf(zoomed ?? 1)}
          getAriaValueText={() => level}
          onValueChange={(next) => props.onZoomThrough(zoomOf(Array.isArray(next) ? (next[0] ?? 0) : next))}
        />
      </div>
      <Button
        variant="ghost"
        size="icon-xs"
        tooltip="Zoom in"
        shortcut="mod+plus"
        onClick={() => props.onZoomBy(ZOOM_STEP)}
      >
        <ZoomIn />
      </Button>
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <Button
              variant="ghost"
              size="xs"
              aria-label={`Zoom: ${level}`}
              tooltip="Zoom level. Fit shows the whole slide"
              className="min-w-10 px-1 font-normal tabular-nums"
            />
          }
        >
          {level}
        </DropdownMenuTrigger>
        <DropdownMenuContent side="top" align="center" aria-label="Zoom level" className="min-w-28">
          {/* A level is gone to by its press, not by a change of value: the one shown can be gone back to once panned. */}
          <DropdownMenuRadioGroup value={level}>
            <DropdownMenuRadioItem value="Fit" closeOnClick onClick={props.onFit}>
              Fit
            </DropdownMenuRadioItem>
            {ZOOM_LEVELS.map((to) => (
              <DropdownMenuRadioItem
                key={to}
                value={percent(to)}
                closeOnClick
                onClick={() => props.onZoomTo(to / fitScale)}
              >
                {percent(to)}
              </DropdownMenuRadioItem>
            ))}
          </DropdownMenuRadioGroup>
        </DropdownMenuContent>
      </DropdownMenu>
      <Button variant="ghost" size="icon-xs" tooltip="Fit to screen" shortcut="mod+0" onClick={props.onFit}>
        <Maximize />
      </Button>
    </ButtonGroup>
  );
}

/** Opens the template layouts, to have the agent rebuild the current slide on one. */
function ChangeLayoutButton(props: { disabled: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={
          <Button
            variant="ghost"
            size="xs"
            tooltip="Rebuild this slide on a template layout"
            disabled={props.disabled}
            className="mr-1"
          />
        }
      >
        <LayoutTemplate data-icon="inline-start" />
        Layout
      </PopoverTrigger>
      <PopoverContent
        side="top"
        align="end"
        aria-label="Change layout"
        className="max-h-(--available-height) w-[560px] max-w-(--available-width) gap-0 overflow-hidden p-0"
      >
        <LayoutPicker mode="change" onDone={() => setOpen(false)} />
      </PopoverContent>
    </Popover>
  );
}
