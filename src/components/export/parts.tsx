// What the sections of the export dialog are made of: the pane every format's options sit in,
// with the line under them that says what is exported and the button that exports it, and the
// rows of options, in the look of the settings.
import { open, save } from "@tauri-apps/plugin-dialog";
import { createContext, type ReactNode, type RefObject, useContext, useEffect, useId, useRef } from "react";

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
import {
  EXPORT_FILES,
  type ExportKind,
  type ExportOptions,
  type ExportRequest,
  type SlideChoice,
  saveDialogOptions,
} from "../../lib/export";
import { showError, useApp } from "../../store";

/** Which slides are asked for, apart from what becomes of hidden ones, which each format remembers. */
export type SlidePick = Pick<SlideChoice, "which" | "range">;

/** What a format's section is given: the deck, the format's remembered options, and the slides asked for. */
export interface SectionProps<K extends ExportKind> {
  deck: Deck;
  options: ExportOptions[K];
  /** Changes some of the options, which are remembered at once. */
  onOptions: (patch: Partial<ExportOptions[K]>) => void;
  pick: SlidePick;
  onPick: (pick: SlidePick) => void;
}

/** An export as its section makes it: all but where it goes, which is asked for last. */
export type ExportPlan = ExportRequest extends infer R ? (R extends ExportRequest ? Omit<R, "dest"> : never) : never;

/**
 * Where the pane shown puts its way to start the export, for the dialog's ⌘↵, which works
 * wherever in the dialog the focus is.
 */
export const ExportStart = createContext<RefObject<(() => void) | null> | null>(null);

/**
 * The pane of a format: what it is for, its options (`children`), and under them the line that
 * says what would be exported (`summary`), or what keeps it from being exported (`problem`),
 * beside the button that exports. The button asks where to save (a file; for images, the folder
 * theirs is made in) and then starts the export, which the dialog goes on to show.
 */
export function ExportPane(props: {
  kind: ExportKind;
  deck: Deck;
  description: string;
  summary: string;
  problem: string | null;
  /** The export as the options stand; called only without a problem. */
  plan: () => ExportPlan;
  children: ReactNode;
}) {
  const { kind, deck, problem } = props;
  /** The save dialog is open: a second press does not open another. */
  const asking = useRef(false);
  const start = async () => {
    if (problem || asking.current) return;
    asking.current = true;
    let dest: string | string[] | null;
    try {
      const file = saveDialogOptions(kind, deck.title);
      dest = file ? await save(file) : await open({ directory: true, title: EXPORT_FILES[kind].title });
    } catch (error) {
      showError(error);
      return;
    } finally {
      asking.current = false;
    }
    if (!dest || Array.isArray(dest)) return;
    await useApp.getState().runExport({ ...props.plan(), dest } as ExportRequest);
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
