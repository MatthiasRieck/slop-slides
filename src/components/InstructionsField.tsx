import { useCallback, useEffect, useRef, useState } from "react";

import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";

import { instructionsLength, MAX_INSTRUCTIONS, tidyInstructions } from "../lib/instructions";

/** How long typing pauses before the instructions are saved, in ms. */
export const INSTRUCTIONS_SAVE_DELAY = 800;

/** From how many characters on the field says how many are left. */
const COUNT_FROM = MAX_INSTRUCTIONS - 1000;

/**
 * Instructions for the agent, in a text field of as many lines as they take: the app's (Settings)
 * or a deck's (Deck settings). They save by themselves, once typing pauses, on leaving the field
 * and when the field goes away, one save after the other; `onSave` says whether the text was kept.
 * Text that is too long is not saved, and the field says by how much it is.
 */
export function InstructionsField(props: {
  id: string;
  /** The instructions as they are kept now; a change from elsewhere shows unless the user is typing. */
  saved: string;
  onSave: (text: string) => Promise<boolean>;
  placeholder: string;
  /** The id of what describes the field. */
  describedBy?: string;
  className?: string;
}) {
  const { saved } = props;
  const [draft, setDraft] = useState(saved);
  const [status, setStatus] = useState<"saving" | "saved" | "failed" | null>(null);
  const draftRef = useRef(saved);
  /** The text as kept: what the props say, or what a save here has put there since. */
  const kept = useRef(saved);
  const seen = useRef(saved);
  if (seen.current !== saved) {
    seen.current = saved;
    kept.current = saved;
  }
  const saveRef = useRef(props.onSave);
  saveRef.current = props.onSave;
  /** Typed but not saved yet. */
  const dirty = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** The saves so far: the next one starts when they are through, so the last text typed is the one kept. */
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  /** Counts the changes, so a save that typing has overtaken does not say "Saved". */
  const typed = useRef(0);
  const mounted = useRef(true);

  // Changed elsewhere (another window, the agent, an undo): show it, unless the user is typing.
  useEffect(() => {
    if (dirty.current || tidyInstructions(draftRef.current) === saved) return;
    draftRef.current = saved;
    setDraft(saved);
    setStatus(null);
  }, [saved]);

  const flush = useCallback(() => {
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = null;
    if (!dirty.current) return;
    const text = tidyInstructions(draftRef.current);
    // Too long to keep: it stays typed, and is saved once it fits.
    if (instructionsLength(text) > MAX_INSTRUCTIONS) return;
    dirty.current = false;
    const at = typed.current;
    queue.current = queue.current.then(async () => {
      let done = text === kept.current;
      if (!done) {
        done = await saveRef.current(text).catch(() => false);
        // Kept now, whether or not the field is still there to be told so.
        if (done) kept.current = text;
      }
      // Not kept, and nothing typed since: still to be saved, on leaving the field at the latest.
      if (!done && typed.current === at) dirty.current = true;
      if (mounted.current && typed.current === at) setStatus(done ? "saved" : "failed");
    });
  }, []);

  useEffect(() => {
    mounted.current = true;
    return () => {
      flush();
      mounted.current = false;
    };
  }, [flush]);

  const change = (text: string) => {
    draftRef.current = text;
    setDraft(text);
    dirty.current = true;
    typed.current++;
    setStatus("saving");
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = setTimeout(flush, INSTRUCTIONS_SAVE_DELAY);
  };

  const length = instructionsLength(draft);
  const over = length - MAX_INSTRUCTIONS;
  const note =
    over > 0
      ? `${over.toLocaleString("en-US")} characters too long: not saved`
      : status === "failed"
        ? "Not saved"
        : status === "saving"
          ? "Saving…"
          : status === "saved"
            ? "Saved"
            : null;
  const left = length >= COUNT_FROM && over <= 0 ? `${(-over).toLocaleString("en-US")} characters left` : null;

  return (
    <div className={cn("flex flex-col gap-1", props.className)}>
      <Textarea
        id={props.id}
        value={draft}
        placeholder={props.placeholder}
        aria-describedby={props.describedBy}
        aria-invalid={over > 0 || undefined}
        spellCheck
        onChange={(event) => change(event.target.value)}
        onBlur={flush}
        className="selectable max-h-72 min-h-24 overflow-y-auto text-xs leading-relaxed"
      />
      <div className="flex min-h-4 items-center justify-end gap-3 text-2xs text-muted-foreground">
        {left && <span>{left}</span>}
        {note && (
          <span role="status" className={cn((over > 0 || status === "failed") && "text-destructive")}>
            {note}
          </span>
        )}
      </div>
    </div>
  );
}
