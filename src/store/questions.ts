// Which slides the agent's questions are about.
import { memoizeLast } from "../lib/memo";
import { slideNumbers } from "../lib/slideNumbers";
import { relativePath } from "./paths";
import type { AppState } from "./types";

type DeckState = Pick<AppState, "deck" | "workspace">;

/** The slide `slide` of the deck at `path` when that deck is the open one and has it; null otherwise. */
export function questionSlide({ deck, workspace }: DeckState, path: string, slide: string | null): string | null {
  if (!deck || !slide || relativePath(workspace, deck.id) !== path) return null;
  return slideNumbers(deck.slides).has(slide) ? slide : null;
}

const NONE: ReadonlySet<string> = new Set();

/** The slides of the open deck that questions waiting for an answer are about. */
const asked = memoizeLast(
  (messages: AppState["messages"], deck: AppState["deck"], workspace: AppState["workspace"]): ReadonlySet<string> => {
    const last = messages.findLast((message) => message.role === "assistant");
    if (last?.role !== "assistant") return NONE;
    const slides = last.parts.flatMap((part) =>
      part.kind === "questions" && part.status === "pending"
        ? part.questions.flatMap((q) => questionSlide({ deck, workspace }, part.path, q.slide) ?? [])
        : [],
    );
    return slides.length > 0 ? new Set(slides) : NONE;
  },
);

/** Whether a question waiting for an answer is about `slide`. A selector: every row of the rail asks. */
export function isAskedAbout(state: DeckState & Pick<AppState, "messages">, slide: string): boolean {
  return asked(state.messages, state.deck, state.workspace).has(slide);
}
