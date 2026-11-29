import { ItemSeparator } from "@/components/ui/item";

import { ExportPane, type SectionProps, SwitchItem } from "./parts";
import { SlidesBlock, useChosenSlides } from "./SlidesBlock";

/**
 * Exporting one self-contained HTML file: which slides stay in it (hidden ones by default, as
 * the show skips them), and whether the speaker notes and narration scripts do.
 */
export function HtmlSection({ deck, options, onOptions, pick, onPick }: SectionProps<"html">) {
  const chosen = useChosenSlides(deck, "html", pick, options.hidden);
  return (
    <ExportPane
      kind="html"
      deck={deck}
      description="One self-contained file that plays in any browser, to share or to present from."
      problem={chosen.problem}
      summary={`${chosen.summary} · ${options.notes ? "with notes and narration scripts" : "without notes"}`}
      plan={() => ({ kind: "html", options: { slides: chosen.exported, notes: options.notes } })}
    >
      <SlidesBlock
        deck={deck}
        kind="html"
        pick={pick}
        onPick={onPick}
        hidden={options.hidden}
        onHidden={(hidden) => onOptions({ hidden })}
        problem={chosen.problem}
      />
      <ItemSeparator className="my-0" />
      <SwitchItem
        title="Include speaker notes and narration scripts"
        description="Whoever has the file can read them in it. Off, they are taken out of the exported file."
        checked={options.notes}
        onChange={(notes) => onOptions({ notes })}
      />
    </ExportPane>
  );
}
