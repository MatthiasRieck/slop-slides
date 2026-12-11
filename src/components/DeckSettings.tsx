import { ArrowLeft } from "lucide-react";
import { useId, useLayoutEffect } from "react";

import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field";
import { openLayer } from "../lib/layers";
import { useApp } from "../store";
import { InstructionsField } from "./InstructionsField";
import { SlideSizeSettings } from "./SlideSize";
import { StylePicker } from "./Templates";
import { TitleField } from "./TitleField";

/** A card of the settings: what is in it brings its own padding and dividers. */
const card = "gap-0 py-0";

/** How the header names the mode Done goes back to. */
const MODE_NAMES = { view: "View", edit: "Edit", git: "Git" };

/**
 * The deck's settings, in the place of the slide: its title, the slide size, what the agent is
 * to keep to in it, and its style. No
 * mode tab is selected meanwhile; the header's Done button, and Escape, go back to the mode the
 * settings opened from. (The app's own settings are a tab of the sidebar.)
 */
export function DeckSettings() {
  const from = useApp((s) => s.settingsReturn);
  const done = () => useApp.getState().closeDeckSettings();

  // Escape leaves the settings, after whatever is open over them (a menu, a dialog): they lie
  // under all of it, and a field that has its own use for the key keeps it.
  useLayoutEffect(() => openLayer(() => useApp.getState().closeDeckSettings(), { base: true }), []);

  return (
    <section aria-label="Deck settings" className="h-full overflow-y-auto bg-canvas p-6">
      <div className="mx-auto flex max-w-2xl flex-col gap-4">
        <header className="flex items-center gap-3">
          <h1 className="text-base font-semibold tracking-tight text-foreground">Deck settings</h1>
          <span className="flex-1" />
          <Button size="sm" tooltip={`Back to ${MODE_NAMES[from]}`} shortcut="escape" onClick={done}>
            <ArrowLeft data-icon="inline-start" />
            Done
          </Button>
        </header>
        <Card className={card}>
          <DeckTitle />
        </Card>
        <Card className={card}>
          <SlideSizeSettings />
        </Card>
        <Card className={card}>
          <DeckInstructions />
        </Card>
        <Card className={card}>
          <StylePicker />
        </Card>
      </div>
    </section>
  );
}

/** The deck's title, as the top bar, the window and exports show it. */
function DeckTitle() {
  const title = useApp((s) => s.deck?.title ?? "");
  const id = useId();
  return (
    <Field className="gap-1 p-3">
      <FieldLabel htmlFor={id} className="text-xs">
        Title
      </FieldLabel>
      <TitleField
        id={id}
        title={title}
        onCommit={(next) => useApp.getState().renameDeck(next)}
        className="h-7 w-full px-2"
      />
      <FieldDescription className="text-2xs">
        Shown in the top bar and the window, and what exports are named after. The deck's file keeps its name.
      </FieldDescription>
    </Field>
  );
}

/** What the user asks of the agent for this deck alone: kept in the deck file, and given to the agent with every message. */
function DeckInstructions() {
  const deckId = useApp((s) => s.deck?.id);
  const instructions = useApp((s) => s.deck?.instructions ?? "");
  const id = useId();
  return (
    <Field className="gap-1 p-3">
      <FieldLabel htmlFor={id} className="text-xs">
        Instructions for the agent
      </FieldLabel>
      <FieldDescription id={`${id}-description`} className="text-2xs">
        What the agent should keep to in this deck: its audience, tone, wording, do's and don'ts. They add to the custom
        instructions in the app's settings and win where the two disagree. Kept in the deck file, so a template saved
        from this deck brings them to the decks made from it.
      </FieldDescription>
      <InstructionsField
        // Another deck's are another field's: nothing typed for one is saved to the other.
        key={deckId}
        id={id}
        saved={instructions}
        describedBy={`${id}-description`}
        placeholder="e.g. For the board: formal tone, a number on every slide, no stock photos."
        // For this deck, also when the text is saved as the field goes away for another's.
        onSave={(text) => useApp.getState().setDeckInstructions(text, deckId)}
      />
    </Field>
  );
}
