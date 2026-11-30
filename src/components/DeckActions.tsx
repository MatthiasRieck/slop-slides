import { AppWindow, ChevronDown, Play, Share, SkipBack } from "lucide-react";

import { Button } from "@/components/ui/button";
import { ButtonGroup } from "@/components/ui/button-group";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Spinner } from "@/components/ui/spinner";
import type { Deck } from "../lib/api";
import { exportStatus } from "../lib/export";
import { formatKeys } from "../lib/keys";
import { SHELL_SHORTCUTS } from "../lib/shellKeys";
import { openExport, useApp } from "../store";
import { PRESENT_KEYS, usePresent } from "./presenter/present";
import { ScreenPicker } from "./ScreenPicker";

/** Why the deck can be neither exported nor presented while it has no slide. */
const EMPTY_DECK = "Add a slide first";

/**
 * Export and present, in the top bar next to the lint status. With no deck open there is nothing
 * of either, unless an export still runs (its deck was closed meanwhile): its progress stays, and
 * with it the way to the dialog that cancels it.
 */
export function DeckActions() {
  const deck = useApp((s) => s.deck);
  const exporting = useApp((s) => s.exportRun !== null);
  if (deck) return <Actions deck={deck} />;
  if (!exporting) return null;
  return (
    <div className="flex items-center gap-2">
      <ExportButton empty={false} />
    </div>
  );
}

function Actions({ deck }: { deck: Deck }) {
  const picker = usePresent();
  const empty = deck.slides.length === 0;
  return (
    <div className="flex items-center gap-2">
      <ExportButton empty={empty} />
      <PresentButton empty={empty} />
      {picker.screens && (
        <ScreenPicker
          screens={picker.screens}
          previews={picker.previews}
          onCancel={picker.close}
          onWindows={() => picker.presentInWindows(picker.from)}
          onStart={picker.start}
        />
      )}
    </div>
  );
}

/**
 * Present, from the slide selected, with a menu beside it for the other ways to start: from the
 * first slide, and in windows (the slides in this window, to share it in a call, and the
 * presenter view in a window of its own, which works on a single screen). ⌘↵ and ⇧⌘↵ do the
 * first two from anywhere (see `usePresentKeys`).
 */
function PresentButton({ empty }: { empty: boolean }) {
  const present = usePresent.getState();
  return (
    <ButtonGroup aria-label="Present" className="gap-px">
      <Button
        size="sm"
        disabled={empty}
        tooltip={empty ? EMPTY_DECK : "Present from the current slide"}
        {...(!empty && { shortcut: PRESENT_KEYS.current })}
        tooltipSide="bottom"
        onClick={() => void present.present("current")}
      >
        <Play className="fill-current" data-icon="inline-start" />
        Present
      </Button>
      <DropdownMenu>
        <DropdownMenuTrigger
          disabled={empty}
          render={
            <Button
              size="icon-sm"
              disabled={empty}
              aria-label="More ways to present"
              tooltip={empty ? EMPTY_DECK : "More ways to present"}
              tooltipSide="bottom"
              className="w-6"
            />
          }
        >
          <ChevronDown className="size-3" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-64">
          <MenuItem
            icon={SkipBack}
            label="From the beginning"
            shortcut={PRESENT_KEYS.start}
            onClick={() => void present.present("start")}
          />
          <MenuItem
            icon={Play}
            label="From current slide"
            shortcut={PRESENT_KEYS.current}
            onClick={() => void present.present("current")}
          />
          <MenuItem
            icon={AppWindow}
            label="Present in windows"
            hint="Slides in this window to share in a call; your notes in another"
            onClick={() => present.presentInWindows("current")}
          />
        </DropdownMenuContent>
      </DropdownMenu>
    </ButtonGroup>
  );
}

/**
 * The Export button: it opens the export dialog (see ./export/ExportDialog.tsx) on the format
 * exported last, as ⌘E does. While an export runs it shows how far that has got, and pressing it
 * brings the dialog back on the progress, with a way to cancel: whatever deck is open by then,
 * were it one with no slide to export (`empty`).
 */
function ExportButton(props: { empty: boolean }) {
  // The export running; null when none is.
  const run = useApp((s) => s.exportRun);
  const empty = props.empty && !run;
  // Neither label tells the time, so the moment of its last event does for reading them.
  const status = run ? exportStatus(run.tracker, run.kind, run.tracker.at) : null;
  return (
    <Button
      variant="outline"
      size="sm"
      disabled={empty}
      aria-label={status ? `Exporting: ${status.phaseLabel}` : "Export"}
      aria-haspopup="dialog"
      tooltip={empty ? EMPTY_DECK : run ? "Show the export's progress" : "Export the deck"}
      {...(!empty && { shortcut: SHELL_SHORTCUTS.export })}
      tooltipSide="bottom"
      onClick={() => openExport(run?.kind)}
    >
      {run ? (
        <Spinner aria-hidden="true" data-icon="inline-start" className="size-3.5" />
      ) : (
        <Share data-icon="inline-start" />
      )}
      {/* Idle, its name shows where the window is wide enough for it. */}
      {status ? (
        <span className="tabular-nums">{status.shortLabel}</span>
      ) : (
        <span className="hidden xl:inline">Export</span>
      )}
    </Button>
  );
}

/**
 * One choice of a menu of the shell (the top bar's, the file tree's): an icon, a label and,
 * optionally, a hint under it and the keys that do the same (`shortcut`, a `formatKeys` spec) at
 * its end. For use inside a `DropdownMenuContent`.
 */
export function MenuItem(props: {
  icon: typeof Share;
  label: string;
  hint?: string;
  shortcut?: string;
  onClick: () => void;
}) {
  const Icon = props.icon;
  return (
    <DropdownMenuItem onClick={props.onClick} className="items-start gap-2.5 px-2 py-1.5">
      <Icon className="mt-0.5 text-muted-foreground" />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="text-xs font-medium">{props.label}</span>
        {props.hint && <span className="text-2xs text-muted-foreground">{props.hint}</span>}
      </span>
      {props.shortcut && (
        <DropdownMenuShortcut className="text-2xs tracking-normal tabular-nums">
          {formatKeys(props.shortcut)}
        </DropdownMenuShortcut>
      )}
    </DropdownMenuItem>
  );
}
