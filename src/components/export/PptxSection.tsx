import { ItemSeparator } from "@/components/ui/item";

import type { PptxContent } from "../../lib/api";
import { plural } from "../../lib/utils";
import { type Choice, ChoiceItem, ExportPane, type SectionProps, SwitchItem } from "./parts";
import { useChosenSlides } from "./SlideSelector";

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
 * Exporting a PowerPoint file of the slides chosen: whether they are editable elements or one
 * picture each, and whether the speaker notes go with them.
 */
export function PptxSection({ deck, options, onOptions }: SectionProps<"pptx">) {
  const chosen = useChosenSlides(deck);
  return (
    <ExportPane
      kind="pptx"
      description="A PowerPoint file, to go on working in PowerPoint, Keynote or Google Slides."
      problem={chosen.problem}
      summary={`${plural(chosen.slides.length, "slide")} · ${options.content === "elements" ? "editable" : "as pictures"}${options.notes ? ", with notes" : ""}`}
      plan={() => ({
        kind: "pptx",
        options: { content: options.content, notes: options.notes },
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
      <SwitchItem
        title="Include speaker notes"
        description="Each slide's notes become its notes in PowerPoint."
        checked={options.notes}
        onChange={(notes) => onOptions({ notes })}
      />
    </ExportPane>
  );
}
