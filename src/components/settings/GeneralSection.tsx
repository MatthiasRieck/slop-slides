import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { FolderOpen, FolderSearch } from "lucide-react";
import { useEffect, useId, useState } from "react";

import { Button } from "@/components/ui/button";
import { Field, FieldLabel } from "@/components/ui/field";
import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemFooter,
  ItemGroup,
  ItemSeparator,
  ItemTitle,
} from "@/components/ui/item";
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";

import { api } from "../../lib/api";
import { tidyInstructions } from "../../lib/instructions";
import { APPEARANCES, type Appearance, type RewindSetting } from "../../lib/settings";
import { revealLabel } from "../../lib/utils";
import { showError, useApp } from "../../store";
import { InstructionsField } from "../InstructionsField";
import { pickFolder } from "../openDialogs";

const APPEARANCE_LABELS: Record<Appearance, string> = { system: "System", light: "Light", dark: "Dark" };

/** What undoing an agent's changes does to the chat, as the settings offer it. */
const REWIND_OPTIONS: [RewindSetting, string][] = [
  ["ask", "Ask each time"],
  ["rewind", "Also rewind the chat"],
  ["deck", "Only undo the deck changes"],
];

/**
 * The settings' General section, for every deck alike: how the app looks, how undoing an agent's
 * changes treats the chat, where the library is, and what the agent is to keep to in every deck. (A deck's own settings, its title, slide
 * size and style, open from the file menu.) A choice is the backend's to keep: it shows once the
 * backend has it, in every window.
 */
export function GeneralSection() {
  const appearance = useApp((s) => s.settings.appearance);
  const rewind = useApp((s) => s.settings.rewind);
  /** The folder the settings name for new decks; null while it is the default one. */
  const saved = useApp((s) => s.settings.libraryFolder);
  const instructions = useApp((s) => s.settings.instructions);
  const [library, setLibrary] = useState<string | null>(null);
  const id = useId();

  // biome-ignore lint/correctness/useExhaustiveDependencies: `saved` is why the library is read again
  useEffect(() => {
    let gone = false;
    // Without it (the browser preview), the section just leaves the path out.
    Promise.resolve()
      .then(() => api.libraryFolder())
      .then(
        (path) => !gone && typeof path === "string" && setLibrary(path),
        () => {},
      );
    return () => {
      gone = true;
    };
  }, [saved]);

  const update = useApp.getState().updateSettings;

  const revealLibrary = async () => {
    try {
      // Made where it is missing: there is nothing to show of a folder that is not there.
      await revealItemInDir(await api.libraryFolder(true));
    } catch (error) {
      showError(error);
    }
  };

  /** Whether the settings hold `text` once the backend has answered: what it refuses, it says itself. */
  const saveInstructions = async (text: string) => {
    await update({ instructions: text });
    return useApp.getState().settings.instructions === tidyInstructions(text);
  };

  const changeLibrary = async () => {
    try {
      const folder = await pickFolder("Choose the folder for new decks", library);
      if (folder) await update({ libraryFolder: folder });
    } catch (error) {
      showError(error);
    }
  };

  return (
    <ItemGroup className="gap-0 rounded-lg border bg-card">
      <Item>
        <ItemContent>
          <ItemTitle role="heading" aria-level={4}>
            Appearance
          </ItemTitle>
          <ItemDescription className="text-xs">System follows your computer's light or dark mode.</ItemDescription>
        </ItemContent>
        <ItemActions>
          <RadioGroup
            aria-label="Appearance"
            value={appearance}
            onValueChange={(value) => void update({ appearance: value as Appearance })}
            className="flex w-auto gap-4"
          >
            {APPEARANCES.map((value) => (
              <Field key={value} orientation="horizontal" className="w-auto gap-1.5">
                <RadioGroupItem id={`${id}-appearance-${value}`} value={value} />
                <FieldLabel htmlFor={`${id}-appearance-${value}`} className="text-xs font-normal">
                  {APPEARANCE_LABELS[value]}
                </FieldLabel>
              </Field>
            ))}
          </RadioGroup>
        </ItemActions>
      </Item>
      <ItemSeparator className="my-0" />
      <Item>
        <ItemContent>
          <ItemTitle role="heading" aria-level={4}>
            Undoing a chat message's changes
          </ItemTitle>
          <ItemDescription className="text-xs">
            What happens to the chat when you undo what the agent did.
          </ItemDescription>
        </ItemContent>
        <ItemFooter>
          <RadioGroup
            aria-label="Undoing a chat message's changes"
            value={rewind}
            onValueChange={(value) => void update({ rewind: value as RewindSetting })}
          >
            {REWIND_OPTIONS.map(([value, label]) => (
              <Field key={value} orientation="horizontal">
                <RadioGroupItem id={`${id}-rewind-${value}`} value={value} />
                <FieldLabel htmlFor={`${id}-rewind-${value}`} className="text-xs font-normal">
                  {label}
                </FieldLabel>
              </Field>
            ))}
          </RadioGroup>
        </ItemFooter>
      </Item>
      <ItemSeparator className="my-0" />
      <Item>
        <ItemContent>
          <ItemTitle role="heading" aria-level={4}>
            Folder for new decks
          </ItemTitle>
          <ItemDescription className="text-xs">
            The SlopSlides library: new decks from the start screen are created here, unless you choose another location
            for one. Decks you already have stay where they are.
          </ItemDescription>
        </ItemContent>
        <ItemFooter className="justify-start">
          {library && (
            <span
              data-testid="library-path"
              title={library}
              className="selectable min-w-0 flex-1 truncate rounded-md border bg-muted px-2 py-1 font-mono text-xs"
            >
              {library}
            </span>
          )}
          <Button variant="outline" size="xs" onClick={() => void changeLibrary()}>
            <FolderOpen data-icon="inline-start" />
            Change…
          </Button>
          <Button variant="outline" size="xs" onClick={() => void revealLibrary()}>
            <FolderSearch data-icon="inline-start" />
            {revealLabel}
          </Button>
          {saved !== null && (
            <Button variant="ghost" size="xs" onClick={() => void update({ libraryFolder: null })}>
              Use default
            </Button>
          )}
        </ItemFooter>
      </Item>
      <ItemSeparator className="my-0" />
      <Item>
        <ItemContent>
          <ItemTitle role="heading" aria-level={4}>
            <label htmlFor={`${id}-instructions`}>Custom instructions</label>
          </ItemTitle>
          <ItemDescription id={`${id}-instructions-description`} className="line-clamp-none text-xs">
            What the agent should keep to in every deck: your language, tone, brand, do's and don'ts. They apply from
            the next message on. A deck adds its own in its deck settings.
          </ItemDescription>
        </ItemContent>
        <ItemFooter>
          <InstructionsField
            id={`${id}-instructions`}
            saved={instructions}
            describedBy={`${id}-instructions-description`}
            placeholder="e.g. Write in British English. Headlines of eight words at most. Never use emoji."
            onSave={saveInstructions}
            className="w-full"
          />
        </ItemFooter>
      </Item>
    </ItemGroup>
  );
}
