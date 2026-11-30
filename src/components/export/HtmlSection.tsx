import { plural } from "../../lib/utils";
import { ExportPane, type SectionProps, SwitchItem } from "./parts";
import { useChosenSlides } from "./SlideSelector";

/**
 * Exporting one self-contained HTML file of the slides chosen: whether the speaker notes and
 * narration scripts stay in it.
 */
export function HtmlSection({ deck, options, onOptions }: SectionProps<"html">) {
  const chosen = useChosenSlides(deck);
  return (
    <ExportPane
      kind="html"
      description="One self-contained file that plays in any browser, to share or to present from."
      problem={chosen.problem}
      summary={`${plural(chosen.slides.length, "slide")} · ${options.notes ? "with notes and narration scripts" : "without notes"}`}
      plan={() => ({ kind: "html", options: { notes: options.notes } })}
    >
      <SwitchItem
        title="Include speaker notes and narration scripts"
        description="Whoever has the file can read them in it. Off, they are taken out of the exported file."
        checked={options.notes}
        onChange={(notes) => onOptions({ notes })}
      />
    </ExportPane>
  );
}
