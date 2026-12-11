import { ChevronRight, File, FileX, Minus, Plus, Trash2, Undo2 } from "lucide-react";
import { useState } from "react";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { useChanges } from "../../changesStore";
import type { Attachment, DeckChanges, FileChange, SlideChange } from "../../lib/api";
import { cn, deckFileUrl } from "../../lib/utils";
import { useApp } from "../../store";
import { SECTION_HEADING } from "../styles";
import {
  describeAttachment,
  describeFile,
  fileDiscardOf,
  fileMarkOf,
  fileStageTitle,
  isImage,
  slidesLabel,
  slidesUsing,
  splitPath,
  unusedLabel,
  usageOf,
} from "./fileRows";
import { MarkBadge, StagedDot } from "./marks";

/**
 * The files around the deck that changed or are new (its images and other attachments), above
 * the slides: which the deck uses and where, which the next commit takes, and staging or
 * discarding each. Folds away under its heading.
 */
export function FilesSection({ deck, changes, canStage }: { deck: string; changes: DeckChanges; canStage: boolean }) {
  const [open, setOpen] = useState(true);
  const { files } = changes;
  if (files.length === 0) return null;
  return (
    <li data-testid="files-section" className="flex gap-2">
      <span className="w-4 shrink-0" />
      <Collapsible open={open} onOpenChange={setOpen} className="flex min-w-0 flex-1 flex-col gap-1.5">
        <CollapsibleTrigger
          className={cn(
            "flex items-center gap-1 self-start rounded-sm outline-none focus-visible:ring-2",
            SECTION_HEADING,
          )}
        >
          <ChevronRight className={cn("size-3 shrink-0", open && "rotate-90")} />
          Files
          <span className="tabular-nums">{files.length}</span>
        </CollapsibleTrigger>
        <CollapsibleContent>
          <ul className="flex flex-col gap-1.5">
            {files.map((file) => (
              <FileRow key={file.path} deck={deck} file={file} changes={changes} canStage={canStage} />
            ))}
          </ul>
        </CollapsibleContent>
      </Collapsible>
    </li>
  );
}

/**
 * The files of the deck's `assets/` folder that are as the last commit has them, under the ones
 * that changed: which of them the deck uses and where, and which it does not use any more.
 * Folded away until asked for, as none of them is a change.
 */
export function AttachmentsSection({ deck, changes }: { deck: string; changes: DeckChanges }) {
  const [open, setOpen] = useState(false);
  const { attachments } = changes;
  if (attachments.length === 0) return null;
  const unused = unusedLabel(attachments);
  return (
    <li data-testid="attachments-section" className="flex gap-2">
      <span className="w-4 shrink-0" />
      <Collapsible open={open} onOpenChange={setOpen} className="flex min-w-0 flex-1 flex-col gap-1.5">
        <CollapsibleTrigger
          title="The committed files of this deck's assets folder, and where the deck uses them"
          className={cn(
            "flex items-start gap-1 self-start rounded-sm outline-none focus-visible:ring-2 [&>svg]:mt-0.5",
            SECTION_HEADING,
          )}
        >
          <ChevronRight className={cn("size-3 shrink-0", open && "rotate-90")} />
          {/* In a narrow rail the note goes under the name whole, instead of breaking in two. */}
          <span className="flex min-w-0 flex-wrap gap-x-1 text-left">
            Attachments
            <span className="tabular-nums">{attachments.length}</span>
            {unused && (
              <span
                data-testid="attachments-unused"
                className="font-normal tracking-normal whitespace-nowrap normal-case"
              >
                · {unused}
              </span>
            )}
          </span>
        </CollapsibleTrigger>
        <CollapsibleContent>
          <ul className="flex flex-col gap-1">
            {attachments.map((file) => (
              <li
                key={file.path}
                data-testid="attachment-row"
                data-used={file.used}
                aria-label={describeAttachment(file)}
                className="flex min-w-0 items-center gap-1.5 px-1.5 text-xs"
              >
                <FilePicture deck={deck} path={file.path} />
                <FileName file={file} slides={changes.slides} />
              </li>
            ))}
          </ul>
        </CollapsibleContent>
      </Collapsible>
    </li>
  );
}

/** A file's name, and under it the slides that use it (a click shows the first) or that none does. */
function FileName({ file, slides }: { file: FileChange | Attachment; slides: SlideChange[] }) {
  const { folder, name } = splitPath(file.path);
  const uses = slidesUsing(file, slides);
  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <span title={file.path} className="truncate">
        {folder && <span className="text-muted-foreground">{folder}</span>}
        {name}
      </span>
      {uses.length > 0 ? (
        <button
          type="button"
          title={`Show slide ${uses[0]?.number}, which uses this file`}
          onClick={() => uses[0] && useChanges.getState().pick(uses[0].key)}
          className="self-start truncate rounded-sm text-2xs tabular-nums text-muted-foreground underline-offset-2 outline-none hover:text-foreground hover:underline focus-visible:ring-2"
        >
          {slidesLabel(uses.map((use) => use.number))}
        </button>
      ) : (
        <span data-testid="file-usage" className="truncate text-2xs text-muted-foreground">
          {usageOf(file)}
        </span>
      )}
    </div>
  );
}

/** One file: its picture, name and mark, where the deck uses it, and its buttons. */
function FileRow(props: { deck: string; file: FileChange; changes: DeckChanges; canStage: boolean }) {
  const { deck, file, changes, canStage } = props;
  return (
    <li
      data-testid="file-row"
      data-status={file.status}
      aria-label={describeFile(file)}
      className="flex min-w-0 flex-col gap-1.5 rounded-md border border-dashed px-1.5 py-1.5 text-xs"
    >
      <div className="flex min-w-0 items-center gap-1.5">
        <FilePicture deck={deck} path={file.path} gone={file.status === "deleted"} />
        <FileName file={file} slides={changes.slides} />
        {file.staged && <StagedDot />}
        <MarkBadge mark={fileMarkOf(file.status)} small />
      </div>
      {canStage && <FileActions deck={deck} file={file} />}
    </li>
  );
}

/** The file as it is on disk, small, when it is a picture; an icon for any other and for one that is gone. */
function FilePicture({ deck, path, gone = false }: { deck: string; path: string; gone?: boolean }) {
  // An image that changed on disk is asked for again.
  const rev = useApp((s) => s.assetsRev);
  const [failed, setFailed] = useState<string | null>(null);
  const url = deckFileUrl(deck, path, `v=${rev}`);
  const shown = !gone && isImage(path) && failed !== url;
  const Icon = gone ? FileX : File;
  return (
    <span
      data-testid="file-picture"
      className="flex size-8 shrink-0 items-center justify-center overflow-hidden rounded-sm border bg-background text-muted-foreground"
    >
      {shown ? (
        // biome-ignore lint/a11y/noNoninteractiveElementInteractions: a failed load is not an interaction
        <img
          src={url}
          alt=""
          loading="lazy"
          draggable={false}
          onError={() => setFailed(url)}
          className="size-full object-contain"
        />
      ) : (
        <Icon aria-hidden="true" className="size-4" />
      )}
    </span>
  );
}

/** Stage a file (or take it out of the next commit again) and put it back as committed, where a commit has it. */
function FileActions({ deck, file }: { deck: string; file: FileChange }) {
  const [asking, setAsking] = useState(false);
  const { stageFile, unstageFile, discardFile } = useChanges.getState();
  const undo = fileDiscardOf(file.status);
  return (
    <fieldset aria-label={file.path} className="flex min-w-0 flex-wrap items-center gap-1">
      <Button
        variant="outline"
        size="2xs"
        tooltip={fileStageTitle(file)}
        onClick={() => void (file.staged ? unstageFile : stageFile)(deck, file.path)}
        className="bg-background"
      >
        {file.staged ? <Minus data-icon="inline-start" /> : <Plus data-icon="inline-start" />}
        {file.staged ? "Unstage" : "Stage"}
      </Button>
      {undo && (
        <Button
          size="2xs"
          variant={undo.destructive ? "destructive" : "outline"}
          tooltip={undo.title}
          // Nothing brings a discarded version of a file back, so that is asked about first.
          onClick={() => (undo.destructive ? setAsking(true) : void discardFile(deck, file.path))}
          className={cn(!undo.destructive && "bg-background")}
        >
          {undo.destructive ? <Trash2 data-icon="inline-start" /> : <Undo2 data-icon="inline-start" />}
          {undo.label}
          {undo.destructive && "…"}
        </Button>
      )}
      {asking && (
        <DiscardFileDialog
          path={file.path}
          onClose={() => setAsking(false)}
          onDiscard={() => {
            setAsking(false);
            void discardFile(deck, file.path);
          }}
        />
      )}
    </fieldset>
  );
}

/** Asks before a file goes back to its committed version: unlike a slide's, its changes cannot be brought back. */
function DiscardFileDialog(props: { path: string; onClose: () => void; onDiscard: () => void }) {
  return (
    <AlertDialog open onOpenChange={(open) => !open && props.onClose()}>
      <AlertDialogContent className="data-[size=default]:sm:max-w-[26rem]">
        <AlertDialogHeader>
          <AlertDialogTitle>Discard the changes to this file?</AlertDialogTitle>
          <AlertDialogDescription>
            <code>{props.path}</code> goes back to how it was at the last commit, and what is staged of it is unstaged.
            This cannot be undone.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel size="sm">Cancel</AlertDialogCancel>
          <AlertDialogAction variant="destructive" size="sm" onClick={props.onDiscard}>
            Discard changes
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
