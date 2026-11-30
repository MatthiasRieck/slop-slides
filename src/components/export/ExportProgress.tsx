import { CircleAlert, CircleCheck, FolderSearch, X } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { Progress, ProgressLabel } from "@/components/ui/progress";

import { exportStatus, formatElapsed, formatRemaining, savedText } from "../../lib/export";
import { basename, revealLabel } from "../../lib/utils";
import { type ExportResult, type ExportRun, revealSaved, useApp } from "../../store";

/** How often the times of a running export are told anew, in milliseconds. */
const TICK_MS = 1000;

/** The time, told anew every second while what asks for it is shown. */
function useNow(): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), TICK_MS);
    return () => clearInterval(timer);
  }, []);
  return now;
}

/**
 * An export under way, in place of the options: the deck exported (as it was called when Export…
 * was pressed, whatever is open now) and the file it writes, what it is doing, how far
 * along that step is (a bar and its percentage; a step of unknown length has neither, and the
 * bar keeps moving), how long it has run and how long it still takes, told every second. Cancel
 * stops it, leaving nothing behind (no partial file, none of the images it had saved); Hide
 * closes the dialog, the export going on with the Export button showing how far it is.
 */
export function ExportProgressView({ run }: { run: ExportRun }) {
  const now = useNow();
  // An event newer than the last tick is not in the past.
  const status = exportStatus(run.tracker, run.kind, Math.max(now, run.tracker.at));
  const { phaseLabel, percent } = status;
  // What the bar reads as: "Recording video 45%", not a bare 45%.
  const valueText = percent === null || /\d/.test(phaseLabel) ? phaseLabel : `${phaseLabel} ${percent}%`;
  // Said once per step, not for every slide or percent of it.
  const step = phaseLabel.replace(/ \d+ of \d+$/, "");
  const name = basename(run.dest);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex min-h-0 flex-1 flex-col justify-center gap-4 overflow-y-auto px-10 py-5">
        <Progress
          value={percent}
          getAriaValueText={() => valueText}
          className="gap-x-3 gap-y-1 [&_[data-slot=progress-indicator]]:rounded-full [&_[data-slot=progress-track]]:mt-2 [&_[data-slot=progress-track]]:h-2.5"
        >
          <ProgressLabel className="min-w-0 basis-full truncate" title={run.dest}>
            {name}
          </ProgressLabel>
          <span data-testid="export-deck" title={run.deck.id} className="-mt-1 min-w-0 basis-full truncate text-xs">
            {run.deck.title}
          </span>
          <span data-testid="export-phase" className="min-w-0 flex-1 self-end pb-1 text-xs text-muted-foreground">
            {phaseLabel}
          </span>
          {/* The bar says its own value; this is the same for the eye. */}
          <span
            aria-hidden="true"
            data-testid="export-percent"
            className="text-4xl leading-none font-semibold tabular-nums"
          >
            {percent === null ? " " : `${percent}%`}
          </span>
        </Progress>
        <div className="flex justify-between gap-3 text-xs text-muted-foreground tabular-nums">
          <span data-testid="export-elapsed">Elapsed {formatElapsed(status.elapsedMs)}</span>
          <span data-testid="export-remaining">
            {status.remainingMs === null
              ? percent === null
                ? ""
                : "Estimating time left…"
              : formatRemaining(status.remainingMs, status.remainingOf)}
          </span>
        </div>
        {/* The bar is silent as it fills; each new step is announced. */}
        <span role="status" className="sr-only">
          {step}
        </span>
      </div>
      <div className="flex shrink-0 items-center justify-end gap-2 border-t px-5 py-3">
        {/* The focus starts on Hide: a stray Space or Enter then loses nothing. */}
        <Button
          data-autofocus
          variant="outline"
          size="sm"
          tooltip="Close this; the export goes on"
          onClick={() => useApp.getState().closeExport()}
        >
          Hide
        </Button>
        <Button variant="outline" size="sm" onClick={() => void useApp.getState().cancelExport()}>
          <X data-icon="inline-start" />
          Cancel export
        </Button>
      </div>
    </div>
  );
}

/**
 * How the export ended, in place of the options: saved (which deck, what, where, and how long it
 * took), with a way to the file and one back to the options for another export; or what went
 * wrong, and with which deck.
 */
export function ExportResultView({ result }: { result: ExportResult }) {
  const app = useApp.getState();
  if ("error" in result) {
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 overflow-y-auto px-10 py-5 text-center">
          <CircleAlert aria-hidden="true" className="size-10 text-destructive" />
          <div className="text-sm font-medium">The export of {result.deck.title} failed</div>
          <p role="alert" className="selectable max-w-full text-xs break-words text-muted-foreground">
            {result.error}
          </p>
        </div>
        <div className="flex shrink-0 items-center justify-end gap-2 border-t px-5 py-3">
          <Button data-autofocus size="sm" onClick={app.clearExportResult}>
            Back to options
          </Button>
        </div>
      </div>
    );
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 overflow-y-auto px-10 py-5 text-center">
        <CircleCheck aria-hidden="true" className="size-10 text-success" />
        <div role="status" className="max-w-full text-sm font-medium break-words">
          {savedText(result.dest, result.images)}
        </div>
        <p className="max-w-full text-xs text-muted-foreground">
          <span className="tabular-nums">
            {result.deck.title} · took {formatElapsed(result.tookMs)}
          </span>
          <span title={result.dest} className="selectable mt-1 block truncate font-mono text-2xs">
            {result.dest}
          </span>
        </p>
      </div>
      <div className="flex shrink-0 items-center justify-end gap-2 border-t px-5 py-3">
        <Button variant="ghost" size="sm" className="mr-auto" onClick={app.clearExportResult}>
          Back to options
        </Button>
        <Button variant="outline" size="sm" onClick={() => void revealSaved(result.dest)}>
          <FolderSearch data-icon="inline-start" />
          {revealLabel}
        </Button>
        <Button data-autofocus size="sm" onClick={app.closeExport}>
          Done
        </Button>
      </div>
    </div>
  );
}
