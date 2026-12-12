import { AlertTriangle, Check, ChevronDown, GitBranch, Plus } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Separator } from "@/components/ui/separator";
import { Spinner } from "@/components/ui/spinner";
import { useChanges } from "../../changesStore";
import type { DeckChanges } from "../../lib/api";
import { cn } from "../../lib/utils";
import { branchTitle, newBranchWaitsFor, typedBranchName } from "./branches";
import { branchLabel } from "./changeRows";

/**
 * Where the next commit goes, as a button: it opens the local branches, to switch to one, and
 * "New branch…", which makes one where the repository is and takes every change along. With a
 * commit checked out instead of a branch it warns, and the new branch comes first: that is how
 * commits made now get onto a branch.
 */
export function BranchMenu({ deck, changes, className }: { deck: string; changes: DeckChanges; className?: string }) {
  const branches = useChanges((s) => (s.deck === deck ? s.branches : null));
  const [open, setOpen] = useState(false);
  /** The name asked for; null while "New branch…" has not been pressed. */
  const [name, setName] = useState<string | null>(null);
  /** The branch being made or switched to. */
  const [busy, setBusy] = useState<string | null>(null);
  const label = branchLabel(changes);
  if (!label) return null;
  const { detached } = changes;
  const naming = name !== null || detached;
  const typed = name ?? "";
  const waitsFor = newBranchWaitsFor(typed, branches);

  const show = (next: boolean) => {
    setOpen(next);
    if (next) void useChanges.getState().loadBranches(deck);
    else setName(null);
  };
  /** Makes or switches, and closes once that worked; a refusal stays open under its error. */
  const go = async (branch: string, action: (deck: string, name: string) => Promise<boolean>) => {
    if (busy) return;
    setBusy(branch);
    const done = await action(deck, branch);
    setBusy(null);
    if (done) show(false);
  };
  const create = () => {
    if (!waitsFor) void go(typed, useChanges.getState().createBranch);
  };

  const fresh = naming ? (
    <form
      aria-label="New branch"
      className="flex flex-col gap-1.5 px-1 py-1"
      onSubmit={(event) => {
        event.preventDefault();
        create();
      }}
    >
      <Input
        size="sm"
        aria-label="Branch name"
        placeholder="Branch name"
        autoFocus
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        value={typed}
        onChange={(event) => setName(typedBranchName(event.currentTarget.value))}
      />
      <Button
        type="submit"
        size="xs"
        disabled={waitsFor !== null || busy !== null}
        aria-busy={busy === typed || undefined}
        tooltip={waitsFor ?? "Make this branch here and switch to it; your changes come along"}
        shortcut={waitsFor ? undefined : "enter"}
      >
        {busy !== null && busy === typed && <Spinner aria-hidden="true" data-icon="inline-start" />}
        Create branch
      </Button>
    </form>
  ) : (
    <Button variant="ghost" size="xs" className="justify-start" onClick={() => setName("")}>
      <Plus data-icon="inline-start" />
      New branch…
    </Button>
  );

  const list = (
    <ul aria-label="Local branches" className="flex max-h-56 flex-col overflow-y-auto">
      {!branches && (
        <li role="status" className="flex items-center gap-1.5 px-2 py-1 text-muted-foreground">
          <Spinner aria-hidden="true" className="size-3" />
          Reading branches…
        </li>
      )}
      {branches?.map((branch) => (
        <li key={branch.name} className="flex">
          <Button
            variant="ghost"
            size="xs"
            aria-current={branch.current || undefined}
            disabled={branch.current || busy !== null}
            tooltip={branch.current ? "Commits go to this branch" : `Switch to ${branch.name}`}
            tooltipSide="right"
            onClick={() => void go(branch.name, useChanges.getState().switchBranch)}
            className="min-w-0 flex-1 justify-start aria-[current]:opacity-100"
          >
            {busy === branch.name ? (
              <Spinner aria-hidden="true" data-icon="inline-start" />
            ) : (
              <Check data-icon="inline-start" className={cn(!branch.current && "invisible")} />
            )}
            <span className="truncate">{branch.name}</span>
          </Button>
        </li>
      ))}
    </ul>
  );

  return (
    <Popover open={open} onOpenChange={show}>
      <PopoverTrigger
        render={
          <Button
            variant="ghost"
            size="2xs"
            data-testid="branch"
            tooltip={branchTitle(changes)}
            className={cn(
              "-ml-1.5 max-w-full min-w-0 self-start px-1.5 font-normal",
              detached ? "font-medium text-warning hover:text-warning" : "text-muted-foreground",
              className,
            )}
          />
        }
      >
        {detached ? <AlertTriangle className="size-3 shrink-0" /> : <GitBranch className="size-3 shrink-0" />}
        <span className="truncate">{label}</span>
        <ChevronDown aria-hidden="true" className="size-3 shrink-0 opacity-60" />
      </PopoverTrigger>
      <PopoverContent align="start" aria-label="Branches" className="w-64 gap-1 p-1.5 text-xs">
        {detached && (
          <p role="alert" className="px-1 pt-0.5 leading-snug text-warning">
            A commit is checked out, not a branch. Make a branch here to keep the commits you make.
          </p>
        )}
        {detached && fresh}
        {detached && <Separator />}
        {list}
        {!detached && <Separator />}
        {!detached && fresh}
      </PopoverContent>
    </Popover>
  );
}
