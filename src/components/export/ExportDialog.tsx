import { ArrowLeft, FileCode2, FileText, Film, Images, Presentation, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";

import type { Deck } from "../../lib/api";
import {
  EXPORT_FILES,
  EXPORT_KINDS,
  type ExportKind,
  type ExportOptions,
  loadExportOptions,
  saveExportOptions,
} from "../../lib/export";
import { isMod } from "../../lib/keys";
import { useApp } from "../../store";
import { ExportProgressView, ExportResultView } from "./ExportProgress";
import { HtmlSection } from "./HtmlSection";
import { ImagesSection } from "./ImagesSection";
import { PdfSection } from "./PdfSection";
import { PptxSection } from "./PptxSection";
import { ExportStart, type OptionKind } from "./parts";
import { SlidePicker } from "./SlidePicker";
import { SlideSelector } from "./SlideSelector";
import { VideoSection } from "./VideoSection";

/** The picture of each format in the list. Add a format here and to `EXPORT_KINDS` in ../../lib/export.ts. */
const ICONS: Record<ExportKind, typeof X> = {
  html: FileCode2,
  pdf: FileText,
  pptx: Presentation,
  images: Images,
  video: Film,
};

/**
 * Exporting the deck, in a dialog over the app in the look of the settings: the formats listed
 * on the left (↑ and ↓ go through them), the options of the one picked on the right under its
 * name, and under those what would be exported and the button that asks where to save and
 * exports (⌘↵ from anywhere in the dialog). It opens from Export in the top bar and on ⌘E, on
 * the format exported last; `openExport` in ../../store.ts opens it on any. Options are
 * remembered as they are set. Which slides are exported is chosen under the list of formats, for
 * all of them alike, and asked every time: the selector there says how many are chosen, and shows
 * the slides to choose from in place of the options (see ./SlidePicker.tsx) until it is pressed
 * again, a format is picked, Done or Back is pressed, or Escape, which closes the dialog only
 * from the options.
 *
 * While an export runs, its progress is shown in place of the options, and the other formats
 * wait; closing the dialog (Hide, Escape, the close button) leaves the export running, and the
 * top bar's button brings this back. Ended with the dialog open, it says here how. A press
 * beside the dialog does not close it. Rendered while `exportDialog` says a format (see
 * ../../App.tsx).
 *
 * An export goes on when its deck is closed. With no deck open the dialog has no options to
 * show, only that export: its progress, with Cancel, and how it ended; after that it closes.
 */
export function ExportDialog() {
  const kind = useApp((s) => s.exportDialog);
  const deck = useApp((s) => s.deck);
  const busy = useApp((s) => s.exportRun !== null || s.exportResult !== null);
  // Nothing to show: closed, so that it does not come back by itself with the next deck.
  const stale = kind !== null && !deck && !busy;
  useEffect(() => {
    if (stale) useApp.getState().closeExport();
  }, [stale]);
  if (!kind || (!deck && !busy)) return null;
  return <Opened kind={kind} deck={deck} />;
}

function Opened({ kind, deck }: { kind: ExportKind; deck: Deck | null }) {
  const run = useApp((s) => s.exportRun);
  const result = useApp((s) => s.exportResult);
  const [options, setOptions] = useState(loadExportOptions);
  const box = useRef<HTMLDivElement>(null);
  const selector = useRef<HTMLButtonElement>(null);
  // Whether the slides to choose from are asked for; an export under way or just ended comes first.
  const [picking, setPicking] = useState(false);
  const start = useRef<(() => void) | null>(null);

  /** Changes options of a format and remembers them, beside whatever else is remembered by now. */
  const change = <K extends OptionKind>(of: K, patch: Partial<ExportOptions[K]>) => {
    const next = { ...loadExportOptions(), [of]: { ...options[of], ...patch } };
    saveExportOptions(next);
    setOptions(next);
  };
  // The export under way, or just ended, is what the pane shows, whichever format it is of.
  const shown = run?.kind ?? result?.kind ?? kind;
  const pane = () => {
    if (run) return <ExportProgressView run={run} />;
    if (result) return <ExportResultView result={result} />;
    // Options are a deck's.
    if (!deck) return null;
    switch (kind) {
      case "html":
        return <HtmlSection deck={deck} options={options.html} onOptions={(patch) => change("html", patch)} />;
      case "pdf":
        return <PdfSection deck={deck} />;
      case "pptx":
        return <PptxSection deck={deck} options={options.pptx} onOptions={(patch) => change("pptx", patch)} />;
      case "images":
        return <ImagesSection deck={deck} options={options.images} onOptions={(patch) => change("images", patch)} />;
      case "video":
        return <VideoSection deck={deck} />;
    }
  };
  const view = run ? "progress" : result ? "result" : picking && deck ? "slides" : "options";
  // The focus moves on with the view: to what the progress, the result or the slides to choose
  // mark for it, or, when what had it went with its view (Cancel, Back to options), to the
  // format's tab; from the slides it goes back to the selector that showed them, unless a
  // format's tab took it. Opening, the dialog sees to it.
  const settled = useRef(false);
  const viewBefore = useRef(view);
  useEffect(() => {
    if (!settled.current) {
      settled.current = true;
      return;
    }
    const dialog = box.current;
    const from = viewBefore.current;
    viewBefore.current = view;
    if (!dialog) return;
    if (from === "slides" && view === "options") {
      // Back from the slides: what had the focus there went with them (a thumbnail, Done, Back),
      // and the selector that showed them takes it. A format's tab that was pressed keeps it.
      if (!dialog.contains(document.activeElement)) selector.current?.focus();
      return;
    }
    const marked = dialog.querySelector<HTMLElement>("[data-autofocus]");
    if (marked) marked.focus();
    else if (!dialog.contains(document.activeElement)) {
      (dialog.querySelector<HTMLElement>("[role=tab][aria-selected=true]") ?? dialog).focus();
    }
  }, [view]);

  return (
    <Dialog
      open
      disablePointerDismissal
      onOpenChange={(open, details) => {
        if (open) return;
        // Escape first goes back from the slides to the options.
        if (view === "slides" && details.reason === "escape-key") setPicking(false);
        else useApp.getState().closeExport();
      }}
    >
      <DialogContent
        ref={box}
        showCloseButton={false}
        initialFocus={() => box.current?.querySelector<HTMLElement>("[data-autofocus]") ?? true}
        onKeyDown={(event) => {
          if (event.key !== "Enter" || !isMod(event) || event.shiftKey || event.altKey) return;
          event.preventDefault();
          start.current?.();
        }}
        className="flex h-[38rem] max-h-[calc(100vh-4rem)] w-[54rem] gap-0 overflow-hidden bg-background p-0 text-foreground sm:max-w-[calc(100vw-2rem)]"
      >
        <Tabs
          orientation="vertical"
          value={shown}
          onValueChange={(value) => {
            const app = useApp.getState();
            // Picking a format leaves how the last export ended behind.
            app.clearExportResult();
            app.openExport(value as ExportKind);
            setPicking(false);
          }}
          className="min-w-0 flex-1 gap-0"
        >
          <nav className="flex w-48 shrink-0 flex-col gap-3 border-r bg-sidebar p-3">
            <DialogTitle className="px-2 pt-1.5 text-sm font-semibold">Export</DialogTitle>
            <TabsList aria-label="Export as" className="w-full items-stretch gap-0.5 bg-transparent p-0">
              {EXPORT_KINDS.map((id) => {
                const Icon = ICONS[id];
                return (
                  <TabsTrigger
                    key={id}
                    value={id}
                    // One export runs at a time: the others wait for it. So they do with no
                    // deck open to export.
                    disabled={(run !== null || !deck) && id !== shown}
                    // The format shown already, pressed while the slides are: back to its options.
                    onClick={() => setPicking(false)}
                    className="h-auto flex-none gap-2 px-2 py-1.5 text-xs text-muted-foreground hover:bg-accent data-active:bg-accent data-active:shadow-none dark:data-active:border-transparent dark:data-active:bg-accent"
                  >
                    <Icon aria-hidden="true" className="size-3.5" />
                    {EXPORT_FILES[id].label}
                  </TabsTrigger>
                );
              })}
            </TabsList>
            {/* Which slides, for every format alike; an export under way has its own already. */}
            {deck && (view === "options" || view === "slides") && (
              <SlideSelector
                ref={selector}
                deck={deck}
                open={view === "slides"}
                onToggle={() => setPicking(view !== "slides")}
              />
            )}
          </nav>
          <div className="flex min-w-0 flex-1 flex-col">
            <div className="flex h-12 shrink-0 items-center justify-between border-b pl-5 pr-3">
              {view === "slides" ? (
                <div className="-ml-2 flex min-w-0 items-center gap-1">
                  <Button
                    variant="tool"
                    size="icon-sm"
                    aria-label="Back to options"
                    tooltip={`Back to the options of the ${EXPORT_FILES[shown].label}`}
                    onClick={() => setPicking(false)}
                  >
                    <ArrowLeft />
                  </Button>
                  <h3 className="text-sm font-medium">Slides to export</h3>
                </div>
              ) : (
                <h3 className="text-sm font-medium">{EXPORT_FILES[shown].label}</h3>
              )}
              <DialogClose
                render={<Button variant="tool" size="icon-sm" tooltip={run ? "Hide; the export goes on" : "Close"} />}
              >
                <X />
              </DialogClose>
            </div>
            {/* Keyed: each format starts scrolled to its top, and the progress takes the focus when it comes. */}
            {view === "slides" && deck ? (
              // Not a format's: the slides are every format's.
              <SlidePicker deck={deck} onDone={() => setPicking(false)} />
            ) : (
              <TabsContent key={`${shown}-${view}`} value={shown} className="flex min-h-0 flex-col">
                <ExportStart.Provider value={start}>{pane()}</ExportStart.Provider>
              </TabsContent>
            )}
          </div>
        </Tabs>
      </DialogContent>
    </Dialog>
  );
}
