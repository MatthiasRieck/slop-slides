// What the sections of the export dialog are made of: the pane every format's options sit in,
// with the line under them that says what is exported and the button that exports it, and the
// rows of options, in the look of the settings.
import { createContext, type ReactNode, type RefObject, useContext, useEffect, useId } from "react";

import { Button } from "@/components/ui/button";
import { Field, FieldDescription, FieldError, FieldLabel } from "@/components/ui/field";
import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemFooter,
  ItemGroup,
  ItemTitle,
} from "@/components/ui/item";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";
import { Switch } from "@/components/ui/switch";

import type { Deck } from "../../lib/api";
import type { ExportKind, ExportOptions, ExportPlan } from "../../lib/export";
import { useApp } from "../../store";

/** The formats with options the dialog remembers. */
export type OptionKind = Exclude<keyof ExportOptions, "kind">;

/**
 * What a format's section is given: the deck and the format's remembered options. Which slides
 * are exported is the dialog's (see ./SlideSelector.tsx), the same for every format.
 */
export interface SectionProps<K extends OptionKind> {
  deck: Deck;
  options: ExportOptions[K];
  /** Changes some of the options, which are remembered at once. */
  onOptions: (patch: Partial<ExportOptions[K]>) => void;
}

/**
 * Where the pane shown puts its way to start the export, for the dialog's ⌘↵, which works
 * wherever in the dialog the focus is.
 */
export const ExportStart = createContext<RefObject<(() => void) | null> | null>(null);

/**
 * The pane of a format: what it is for, its options (`children`), and under them the line that
 * says what would be exported (`summary`), or what keeps it from being exported (`problem`),
 * beside the button that exports. The button has the store take the deck and the slides chosen as
 * they are at the press, ask where to save, and export (see `startExport`); the dialog goes on to
 * show it.
 */
export function ExportPane(props: {
  kind: ExportKind;
  description: string;
  summary: string;
  problem: string | null;
  /** The export as the options stand; called only without a problem. */
  plan: () => ExportPlan;
  children: ReactNode;
}) {
  const { problem } = props;
  // While the save dialog is open, a second press does not open another: the store sees to that.
  const start = async () => {
    if (!problem) await useApp.getState().startExport(props.plan());
  };
  const shared = useContext(ExportStart);
  useEffect(() => {
    if (!shared) return;
    shared.current = () => void start();
    return () => {
      shared.current = null;
    };
  });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-5">
        <p className="text-xs text-muted-foreground">{props.description}</p>
        <ItemGroup className="gap-0 rounded-lg border bg-card">{props.children}</ItemGroup>
      </div>
      <div className="flex shrink-0 items-center gap-3 border-t px-5 py-3">
        {problem ? (
          <FieldError className="min-w-0 flex-1 text-xs">{problem}</FieldError>
        ) : (
          <FieldDescription data-testid="export-summary" className="min-w-0 flex-1 text-xs">
            {props.summary}
          </FieldDescription>
        )}
        <Button
          size="sm"
          disabled={!!problem}
          shortcut="mod+enter"
          tooltip="Choose where to save, then export"
          onClick={() => void start()}
        >
          Export…
        </Button>
      </div>
    </div>
  );
}

/** The title and the line under it of a row of options. */
function Heading({ title, description }: { title: string; description?: ReactNode }) {
  return (
    <ItemContent>
      <ItemTitle role="heading" aria-level={4}>
        {title}
      </ItemTitle>
      {description && <ItemDescription className="line-clamp-none text-xs">{description}</ItemDescription>}
    </ItemContent>
  );
}

/** A row that only says something: what the format keeps, say. */
export function NoteItem(props: { title: string; description: ReactNode }) {
  return (
    <Item>
      <Heading title={props.title} description={props.description} />
    </Item>
  );
}

/** A row with a switch at its end, named by the row's title. */
export function SwitchItem(props: {
  title: string;
  description?: ReactNode;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <Item>
      <Heading title={props.title} description={props.description} />
      <ItemActions>
        <Switch
          aria-label={props.title}
          checked={props.checked}
          disabled={props.disabled}
          onCheckedChange={props.onChange}
        />
      </ItemActions>
    </Item>
  );
}

/** One of a few to pick, as radio buttons: [what it is, what it is called, what it means]. */
export type Choice<T extends string> = readonly [value: T, label: string, hint?: string];

/**
 * A row with a few choices to pick one of: side by side at its end, or (`stacked`) under each
 * other below its title, each with a line saying what it means.
 */
export function ChoiceItem<T extends string>(props: {
  title: string;
  description?: ReactNode;
  value: T;
  choices: readonly Choice<T>[];
  stacked?: boolean;
  onChange: (value: T) => void;
}) {
  const id = useId();
  const group = (
    <RadioGroup
      aria-label={props.title}
      value={props.value}
      onValueChange={(value) => props.onChange(value as T)}
      className={props.stacked ? undefined : "flex w-auto gap-4"}
    >
      {props.choices.map(([value, label, hint]) => (
        <Field key={value} orientation="horizontal" className={props.stacked ? "items-start" : "w-auto gap-1.5"}>
          <RadioGroupItem
            id={`${id}-${value}`}
            value={value}
            aria-describedby={hint ? `${id}-${value}-hint` : undefined}
          />
          <div className="flex min-w-0 flex-col gap-0.5">
            <FieldLabel htmlFor={`${id}-${value}`} className="text-xs font-normal">
              {label}
            </FieldLabel>
            {hint && (
              <span id={`${id}-${value}-hint`} className="text-2xs text-muted-foreground">
                {hint}
              </span>
            )}
          </div>
        </Field>
      ))}
    </RadioGroup>
  );
  return (
    <Item>
      <Heading title={props.title} description={props.description} />
      {props.stacked ? <ItemFooter>{group}</ItemFooter> : <ItemActions>{group}</ItemActions>}
    </Item>
  );
}

/** A row with a list to pick one of at its end, named by the row's title. */
export function SelectItem<T extends string | number>(props: {
  title: string;
  description?: ReactNode;
  value: T;
  options: readonly (readonly [value: T, label: string])[];
  onChange: (value: T) => void;
}) {
  return (
    <Item>
      <Heading title={props.title} description={props.description} />
      <ItemActions>
        <NativeSelect
          size="sm"
          aria-label={props.title}
          value={props.value}
          onChange={(event) => {
            const picked = props.options.find(([value]) => String(value) === event.target.value);
            if (picked) props.onChange(picked[0]);
          }}
        >
          {props.options.map(([value, label]) => (
            <NativeSelectOption key={value} value={value}>
              {label}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      </ItemActions>
    </Item>
  );
}
