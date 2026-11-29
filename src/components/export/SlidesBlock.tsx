import { useId } from "react";

import { Field, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Item, ItemContent, ItemDescription, ItemFooter, ItemSeparator, ItemTitle } from "@/components/ui/item";
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";

import type { Deck, ExportSlides, Slide } from "../../lib/api";
import { type ExportKind, exportSlides, resolveSlides, type SlideWhich } from "../../lib/export";
import { plural } from "../../lib/utils";
import { railSelection, useApp } from "../../store";
import { type SlidePick, SwitchItem } from "./parts";

/** The slides an export takes, as the dialog's choice and the deck stand. */
export interface ChosenSlides {
  /** Those exported, in deck order; none while `problem` says why. */
  slides: Slide[];
  /** Why no slides can be exported as chosen; null when some can. */
  problem: string | null;
  /** The slides as the backend takes them (see `exportSlides`). */
  exported: ExportSlides;
  /** "3 slides", with what becomes of the hidden ones among those chosen. */
  summary: string;
}

/**
 * The slides of `deck` that an export as `kind` takes when `pick` is asked for, with hidden
 * slides (`hidden`) or without: the slide on the stage and the slides picked in the rail are the
 * app's.
 */
export function useChosenSlides(deck: Deck, kind: ExportKind, pick: SlidePick, hidden: boolean): ChosenSlides {
  const selected = useApp((s) => s.selected);
  const railSelected = useApp((s) => s.railSelected);
  const selection = railSelection({ deck, selected, railSelected });
  const resolved = resolveSlides(deck.slides, { ...pick, hidden }, selected, selection);
  if ("problem" in resolved) return { slides: [], problem: resolved.problem, exported: [], summary: "" };
  const slides = deck.slides.filter((s) => resolved.ids.includes(s.id));
  // What the same choice takes with hidden slides: those it leaves out are the rest.
  const withHidden = resolveSlides(deck.slides, { ...pick, hidden: true }, selected, selection);
  const leftOut = "ids" in withHidden ? withHidden.ids.length - slides.length : 0;
  const hiddenIn = slides.filter((s) => s.hidden).length;
  const kept =
    hiddenIn === 0 ? "" : kind === "html" ? ` (${hiddenIn} hidden, which the show skips)` : ` (${hiddenIn} hidden)`;
  const left = leftOut > 0 ? ` · ${plural(leftOut, "hidden slide")} left out` : "";
  return {
    slides,
    problem: null,
    exported: exportSlides(kind, deck.slides, resolved.ids),
    summary: `${plural(slides.length, "slide")}${kept}${left}`,
  };
}

/**
 * Which slides are exported, for every format alike: all of them, the one on the stage, those
 * picked in the slide list (offered while several are), or the ones numbered in a field as a
 * print dialog takes them ("1-3, 5, 8-"). The field stands beside the last choice, outside the
 * group of them: its arrow keys move its caret, never the choice, and passing through it with
 * Tab chooses nothing; typing in it, or pressing it, is asking for the numbers. Under it, while the deck has hidden slides, whether
 * those among the chosen ones are exported too; the HTML file, which the show plays, keeps them
 * in the file instead.
 */
export function SlidesBlock(props: {
  deck: Deck;
  kind: ExportKind;
  pick: SlidePick;
  onPick: (pick: SlidePick) => void;
  hidden: boolean;
  onHidden: (hidden: boolean) => void;
  /** What is wrong with the slides chosen, to mark the field of numbers with. */
  problem: string | null;
}) {
  const { deck, pick } = props;
  const id = useId();
  const selected = useApp((s) => s.selected);
  const railSelected = useApp((s) => s.railSelected);
  const several = railSelected.length > 1;
  const picked = railSelection({ deck, selected, railSelected }).length;
  const current = deck.slides.findIndex((s) => s.id === selected) + 1;
  const hiddenCount = deck.slides.filter((s) => s.hidden).length;

  const choices: [SlideWhich, string][] = [
    ["all", `All slides (${deck.slides.length})`],
    ["current", current > 0 ? `Current slide (${current})` : "Current slide"],
    ...(several || pick.which === "selection"
      ? [["selection", `Selected slides (${picked})`] as [SlideWhich, string]]
      : []),
    ["range", "Range"],
  ];

  return (
    <>
      <Item>
        <ItemContent>
          <ItemTitle role="heading" aria-level={4}>
            Slides
          </ItemTitle>
          <ItemDescription className="line-clamp-none text-xs">Which slides are exported.</ItemDescription>
        </ItemContent>
        {/* "Range" is the last choice: the field beside it lines up with the group's end. */}
        <ItemFooter className="items-end justify-start gap-2">
          <RadioGroup
            aria-label="Slides"
            value={pick.which}
            onValueChange={(value) => props.onPick({ ...pick, which: value as SlideWhich })}
            className="w-auto"
          >
            {choices.map(([value, label]) => (
              <Field key={value} orientation="horizontal" className="min-h-7">
                <RadioGroupItem id={`${id}-${value}`} value={value} />
                <FieldLabel htmlFor={`${id}-${value}`} className="flex-none! text-xs font-normal">
                  {label}
                </FieldLabel>
              </Field>
            ))}
          </RadioGroup>
          <Input
            size="sm"
            aria-label="Slide numbers"
            placeholder="1-3, 5, 8-"
            autoComplete="off"
            spellCheck={false}
            value={pick.range}
            aria-invalid={(pick.which === "range" && props.problem !== null) || undefined}
            // Pressing the field, as typing numbers in it, is asking for them; the focus alone
            // (Tab passes through here) is not.
            onPointerDown={() => pick.which !== "range" && props.onPick({ ...pick, which: "range" })}
            onChange={(event) => props.onPick({ which: "range", range: event.target.value })}
            className="w-44 tabular-nums"
          />
        </ItemFooter>
      </Item>
      {hiddenCount > 0 && (
        <>
          <ItemSeparator className="my-0" />
          <SwitchItem
            title={props.kind === "html" ? "Keep hidden slides in the file" : "Include hidden slides"}
            description={
              props.kind === "html"
                ? `${plural(hiddenCount, "slide is", "slides are")} hidden. Kept, the show still skips them; off, they are not in the file.`
                : `${plural(hiddenCount, "slide is", "slides are")} hidden. A slide chosen by itself is exported either way.`
            }
            checked={props.hidden}
            onChange={props.onHidden}
          />
        </>
      )}
    </>
  );
}
