import { ItemSeparator } from "@/components/ui/item";

import { formatSize } from "../../lib/slideSize";
import { ExportPane, NoteItem, type SectionProps } from "./parts";
import { SlidesBlock, useChosenSlides } from "./SlidesBlock";

/** Exporting a PDF, one page per slide: which slides it holds. */
export function PdfSection({ deck, options, onOptions, pick, onPick }: SectionProps<"pdf">) {
  const chosen = useChosenSlides(deck, "pdf", pick, options.hidden);
  const size = deck.size ? formatSize(deck.size) : "1920 × 1080 px";
  return (
    <ExportPane
      kind="pdf"
      deck={deck}
      description="One page per slide, for printing, handouts or sharing."
      problem={chosen.problem}
      summary={`${chosen.summary} · pages of ${size}`}
      plan={() => ({ kind: "pdf", options: { slides: chosen.exported } })}
    >
      <SlidesBlock
        deck={deck}
        kind="pdf"
        pick={pick}
        onPick={onPick}
        hidden={options.hidden}
        onHidden={(hidden) => onOptions({ hidden })}
        problem={chosen.problem}
      />
      <ItemSeparator className="my-0" />
      <NoteItem
        title="Text stays selectable"
        description="Each page is the size of the slide and shows it as it looks once its animations finish, with real text to select, search and copy."
      />
    </ExportPane>
  );
}
