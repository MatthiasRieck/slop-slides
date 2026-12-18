import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Code, Eye, File, FileUp, FolderSearch, MonitorPlay, WrapText, X } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { CodeBlockCopyButton } from "@/components/ui/code-block";
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty";
import { Spinner } from "@/components/ui/spinner";
import type { OpenedFile } from "../lib/api";
import { previewOf } from "../lib/filePreview";
import { openLayer } from "../lib/layers";
import { isPowerPoint } from "../lib/opening";
import { loadFlag, saveFlag } from "../lib/storage";
import { basename, dirname, fileUrl, revealLabel } from "../lib/utils";
import { formatBytes } from "../lib/voice";
import { useApp } from "../store";
import { MarkdownPreview } from "./files/MarkdownPreview";
import { PreviewNote } from "./files/PreviewNote";
import { TablePreview } from "./files/TablePreview";
import { useFileText } from "./files/useFileText";
import { ImportPptxButton, NewDeckForm, usePptxImport } from "./Home";
import { SourcePreview } from "./lazy";

/**
 * The main area showing a file that is no deck: the one previewed over the open deck, or with no
 * deck open, the open file; with nothing open, a way to start a deck. Under a row with the file's
 * path and what can be done with it, a page is shown as it is, and so are images, PDFs, sound and
 * video; Markdown as it reads, CSV as a table, and any other file as its text, if it is one.
 */
export function FileViewer() {
  const file = useApp((s) => s.preview ?? s.openedFile);
  if (!file) return <StartDeck />;
  // Keyed: each file starts as it renders, with nothing of the one before.
  return <FileView key={file.absolute} file={file} />;
}

const WRAP_KEY = "slopslides.previewWrap";

function FileView({ file }: { file: OpenedFile }) {
  const over = useApp((s) => s.preview !== null);
  const { rendering, source } = previewOf(file);
  const [showSource, setShowSource] = useState(false);
  const [wrap, setWrap] = useState(() => loadFlag(WRAP_KEY, true));
  const powerPoint = isPowerPoint(file.path);
  const readable = source && !powerPoint && file.kind !== "directory";
  /** What it renders as is made of its text here, rather than by the webview from the file. */
  const fromText = rendering === "markdown" || rendering === "table";
  const readsText = readable && (showSource || rendering === null || fromText);
  const { read, error } = useFileText(file, readsText);
  const cut = read?.truncated ?? false;
  // Half of a long document is better read as it is written.
  const renders = rendering !== null && !(fromText && cut);
  const rendered = renders && !showSource;
  const text = readsText ? (read?.text ?? null) : null;

  // Escape goes back to the deck, after whatever is open over the file, as from the deck's settings.
  useLayoutEffect(() => {
    if (over) return openLayer(() => void useApp.getState().closeFile(), { base: true });
  }, [over]);

  const toggleWrap = () => {
    setWrap(!wrap);
    try {
      saveFlag(WRAP_KEY, !wrap);
    } catch {
      // Only the remembered choice is lost.
    }
  };

  const body = () => {
    if (rendered && rendering === "page") return <PageView file={file} />;
    if (rendered && rendering === "pdf") return <PdfView file={file} />;
    if (rendered && (rendering === "image" || rendering === "audio" || rendering === "video")) {
      return <MediaView file={file} as={rendering} />;
    }
    if (!readable) return <NoViewer file={file} />;
    if (error) {
      return (
        <Alert variant="destructive" className="rounded-none border-x-0 border-t-0 px-3 py-2">
          <AlertDescription className="selectable text-xs">{error}</AlertDescription>
        </Alert>
      );
    }
    if (!read) {
      return (
        <div className="flex h-full items-center justify-center text-muted-foreground">
          <Spinner />
        </div>
      );
    }
    if (text === null) return <NoViewer file={file} />;
    if (text === "") return <p className="p-4 text-xs text-muted-foreground">This file is empty.</p>;
    if (rendered && rendering === "markdown") return <MarkdownPreview path={file.path} text={text} />;
    if (rendered && rendering === "table") return <TablePreview text={text} />;
    return (
      <div className="flex h-full flex-col">
        {cut && <PreviewNote>Showing the start of the file, which is {formatBytes(read.size)} long.</PreviewNote>}
        <div className="min-h-0 flex-1">
          <SourcePreview path={file.path} text={text} wrap={wrap} />
        </div>
      </div>
    );
  };

  return (
    <section aria-label={`Preview of ${basename(file.path)}`} className="flex h-full flex-col bg-background">
      <header className="flex h-9 shrink-0 items-center gap-1 border-b pr-2 pl-3 text-xs">
        <FilePath path={file.path} />
        {text !== null && text !== "" && !rendered && (
          <Button
            variant="tool"
            size="icon-xs"
            tooltip="Wrap long lines"
            tooltipSide="bottom"
            aria-pressed={wrap}
            onClick={toggleWrap}
          >
            <WrapText />
          </Button>
        )}
        {renders && source && (
          <Button
            variant="tool"
            size="icon-xs"
            tooltip={showSource ? "Show preview" : "Show source"}
            tooltipSide="bottom"
            onClick={() => setShowSource(!showSource)}
          >
            {showSource ? <Eye /> : <Code />}
          </Button>
        )}
        {/* Of a file cut short, only a part would be copied. */}
        {text !== null && text !== "" && !cut && (
          <CodeBlockCopyButton value={text} variant="tool" tooltip="Copy contents" tooltipSide="bottom" />
        )}
        <Button
          variant="tool"
          size="icon-xs"
          tooltip={revealLabel}
          tooltipSide="bottom"
          onClick={() => void revealItemInDir(file.absolute)}
        >
          <FolderSearch />
        </Button>
        <Button
          variant="tool"
          size="icon-xs"
          tooltip={over ? "Back to the slides" : "Close file"}
          {...(over && { shortcut: "escape" })}
          tooltipSide="bottom"
          onClick={() => void useApp.getState().closeFile()}
        >
          <X />
        </Button>
      </header>
      <div className="min-h-0 flex-1">{body()}</div>
    </section>
  );
}

/** Where the file is in the workspace: its folders, which give way first, then its name. */
function FilePath({ path }: { path: string }) {
  const folder = dirname(path);
  return (
    <span title={path} className="flex min-w-0 flex-1 items-center">
      {folder && <span className="min-w-0 truncate text-muted-foreground">{folder}</span>}
      {folder && <span className="shrink-0 px-1 text-muted-foreground/40">/</span>}
      <span className="max-w-full shrink-0 truncate font-medium">{basename(path)}</span>
    </span>
  );
}

/** Nothing is open: start a deck in the workspace, or import one from PowerPoint. */
function StartDeck() {
  const workspace = useApp((s) => s.workspace);
  const pptx = usePptxImport();
  return (
    <div className="flex h-full items-center justify-center overflow-y-auto p-8">
      <div className="flex w-full max-w-2xl flex-col gap-3">
        <NewDeckForm
          heading="Start a deck"
          hint={`It goes in a new folder in ${workspace?.name ?? "the workspace"}. Or open a file from the Files tab.`}
          disabled={pptx.importing !== null}
        />
        <div>
          <ImportPptxButton job={pptx} size="xs" />
        </div>
      </div>
    </div>
  );
}

function PageView({ file }: { file: OpenedFile }) {
  const rev = useApp((s) => s.fileRev);
  return (
    <div className="flex h-full flex-col">
      {file.kind === "slideshow" && (
        <PreviewNote icon={MonitorPlay}>
          A slideshow made with another tool, shown as it is. Only SlopSlides decks open in the slide editor.
        </PreviewNote>
      )}
      <iframe
        title={basename(file.path)}
        src={fileUrl(file.absolute, `v=${rev}`)}
        // Its own scripts run, but it gets no access to the app.
        sandbox="allow-scripts allow-forms allow-popups allow-modals"
        className="min-h-0 w-full flex-1 bg-paper"
      />
    </div>
  );
}

/** A PDF in the webview's own viewer, which a sandboxed frame would not get. */
function PdfView({ file }: { file: OpenedFile }) {
  const rev = useApp((s) => s.fileRev);
  return (
    <iframe title={basename(file.path)} src={fileUrl(file.absolute, `v=${rev}`)} className="size-full bg-canvas" />
  );
}

/** An image, as large as fits, or sound or video with its controls; loaded again when the file changes. */
function MediaView({ file, as }: { file: OpenedFile; as: "image" | "audio" | "video" }) {
  const rev = useApp((s) => s.fileRev);
  const src = fileUrl(file.absolute, `v=${rev}`);
  /** The address that did not load; a file that changed since may. */
  const [failed, setFailed] = useState<string | null>(null);
  const name = basename(file.path);
  if (failed === src) return <NoViewer file={file} reason="This file could not be shown." />;
  const media = { src, onError: () => setFailed(src) };
  return (
    <div className="flex h-full items-center justify-center bg-canvas p-6">
      {as === "image" ? (
        <img alt={name} {...media} className="max-h-full max-w-full rounded-md object-contain shadow-thumbnail" />
      ) : as === "audio" ? (
        <audio controls aria-label={name} {...media} className="w-full max-w-lg" />
      ) : (
        <video controls aria-label={name} {...media} className="max-h-full max-w-full rounded-md" />
      )}
    </div>
  );
}

function NoViewer({ file, reason }: { file: OpenedFile; reason?: string }) {
  const powerPoint = isPowerPoint(file.path);
  const [importing, setImporting] = useState(false);
  /** Set at once, where the state only shows on the next render. */
  const busy = useRef(false);

  const importDeck = async () => {
    if (busy.current) return;
    busy.current = true;
    setImporting(true);
    try {
      await useApp.getState().importPptx(file.absolute);
    } finally {
      busy.current = false;
      setImporting(false);
    }
  };

  return (
    <Empty className="h-full p-8">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <File />
        </EmptyMedia>
        <EmptyTitle>{basename(file.path)}</EmptyTitle>
        <EmptyDescription className="text-xs">
          {powerPoint
            ? "Import it to make an editable deck. This file stays as it is."
            : (reason ?? "There is no preview for this kind of file.")}
        </EmptyDescription>
      </EmptyHeader>
      {powerPoint && (
        <EmptyContent>
          <Button size="xs" disabled={importing} aria-busy={importing || undefined} onClick={() => void importDeck()}>
            {importing ? (
              <>
                <Spinner aria-hidden="true" data-icon="inline-start" />
                {`Importing ${basename(file.path)}…`}
              </>
            ) : (
              <>
                <FileUp data-icon="inline-start" />
                Import as deck
              </>
            )}
          </Button>
        </EmptyContent>
      )}
    </Empty>
  );
}
