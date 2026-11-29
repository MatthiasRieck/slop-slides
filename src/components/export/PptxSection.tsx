import { ItemSeparator } from "@/components/ui/item";

import type { PptxContent } from "../../lib/api";
import { type Choice, ChoiceItem, ExportPane, type SectionProps, SwitchItem } from "./parts";
import { SlidesBlock, useChosenSlides } from "./SlidesBlock";

/** What a PowerPoint slide can be made of, and what each means for the file. */
const CONTENTS: Choice<PptxContent>[] = [
  [
    "elements",
    "Editable elements",
    "Shapes and text you can edit; some effects are simplified, and text needs its fonts installed.",
  ],
  ["pictures", "Pictures", "Every slide one picture: looks the same everywhere, but cannot be edited."],
];

/**
 * Exporting a PowerPoint file: whether its slides are editable elements or one picture each,
 * which slides it holds, and whether the speaker notes go with them.
 */
export function PptxSection({ deck, options, onOptions, pick, onPick }: SectionProps<"pptx">) {
  const chosen = useChosenSlides(deck, "pptx", pick, options.hidden);
  return (
    <ExportPane
      kind="pptx"
      deck={deck}
      description="A PowerPoint file, to go on working in PowerPoint, Keynote or Google Slides."
      problem={chosen.problem}
      summary={`${chosen.summary} · ${options.content === "elements" ? "editable" : "as pictures"}${options.notes ? ", with notes" : ""}`}
      plan={() => ({
        kind: "pptx",
        options: { slides: chosen.exported, content: options.content, notes: options.notes },
      })}
    >
      <ChoiceItem
        stacked
        title="Slides made of"
        value={options.content}
        choices={CONTENTS}
        onChange={(content) => onOptions({ content })}
      />
      <ItemSeparator className="my-0" />
      <SlidesBlock
        deck={deck}
        kind="pptx"
        pick={pick}
        onPick={onPick}
        hidden={options.hidden}
        onHidden={(hidden) => onOptions({ hidden })}
        problem={chosen.problem}
      />
      <ItemSeparator className="my-0" />
      <SwitchItem
        title="Include speaker notes"
        description="Each slide's notes become its notes in PowerPoint."
        checked={options.notes}
        onChange={(notes) => onOptions({ notes })}
      />
    </ExportPane>
  );
}
