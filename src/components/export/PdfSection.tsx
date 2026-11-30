import type { Deck } from "../../lib/api";
import { formatSize } from "../../lib/slideSize";
import { plural } from "../../lib/utils";
import { ExportPane, NoteItem } from "./parts";
import { useChosenSlides } from "./SlideSelector";

/** Exporting a PDF, one page per slide chosen. */
export function PdfSection({ deck }: { deck: Deck }) {
  const chosen = useChosenSlides(deck);
  const size = deck.size ? formatSize(deck.size) : "1920 × 1080 px";
  return (
    <ExportPane
      kind="pdf"
      description="One page per slide, for printing, handouts or sharing."
      problem={chosen.problem}
      summary={`${plural(chosen.slides.length, "slide")} · pages of ${size}`}
      plan={() => ({ kind: "pdf" })}
    >
      <NoteItem
        title="Text stays selectable"
        description="Each page is the size of the slide and shows it as it looks once its animations finish, with real text to select, search and copy."
      />
    </ExportPane>
  );
}
