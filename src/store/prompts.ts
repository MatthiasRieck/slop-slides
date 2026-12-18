// What the app tells the agent: the context sent along with a message, and the requests it
// prepares in the composer.
import type { Deck, LintIssue, OpenedFile, TemplateSummary, WorkspaceInfo } from "../lib/api";
import { commentLine } from "../lib/comments";
import { DEFAULT_SIZE, describeSize, orientationOf, parseSize, pixelsOf, type SlideSize } from "../lib/slideSize";
import { layoutLabel } from "../lib/utils";
import type { UserMessage } from "./messages";
import { workspaceName } from "./paths";

/** How much of an element's markup goes in the prompt; the agent can read the rest in the deck. */
const ELEMENT_MARKUP_KEPT = 4000;

export const TIDY_PROMPT =
  "Tidy up the layout of this slide. I edited it by hand: keep my text, the styles I picked and what I added, and keep things where I moved them, at the size and angle I gave them, but rebuild the layout cleanly and fix any overflow or clipping.";

export const tidyPrompt = (overflow: string[] = []) =>
  overflow.length
    ? `${TIDY_PROMPT}\n\nThe editor found overflow:\n${overflow.map((o) => `- ${o}`).join("\n")}`
    : TIDY_PROMPT;

export const TIDY_ELEMENT_PROMPT =
  "Give this element a proper place in the slide's layout. I added it by hand: keep its content and the styles I picked, keep it about where I put it, and replace the hand-edit markers and offsets with clean markup. Leave the rest of the slide as it is, moving other elements only as far as needed to make room.";

/** How a prompt names a template's layout: its readable name, the slide and file to read. */
const layoutRef = (template: TemplateSummary, slide: string, path: string) =>
  `the "${layoutLabel(slide)}" layout of the "${template.title}" template (slide \`${slide}\` in \`${path}\`)`;

export const stylePrompt = (template: TemplateSummary, path: string) =>
  `Restyle the whole deck in the "${template.title}" style. The template is at \`${path}\`: take over its design system (fonts, colors, styles, decorative elements) and rebuild every slide on its closest layout. Keep all content, slide ids, and sections, and set <meta name="slopslide-template" content="${template.id}">.`;

export const addLayoutPrompt = (template: TemplateSummary, slide: string, path: string, after: string | null) =>
  `Add a new slide ${after ? "after this one" : "at the end of the deck"} based on ${layoutRef(template, slide, path)}. Recreate the layout with this deck's design system and fill it with content that fits the deck.`;

export const changeLayoutPrompt = (template: TemplateSummary, slide: string, path: string) =>
  `Change the layout of this slide to ${layoutRef(template, slide, path)}. Only change the arrangement: keep this slide's id, its content, and its style (this deck's fonts, colors, and decorative elements), and do not take over the template's style.`;

/** Chat instructions asking the agent to fix `issues` in the deck file `file` and verify with its lint tool. */
export function lintFixPrompt(issues: LintIssue[], file = "deck.html"): string {
  const lines = issues.map(
    (i) => `- line ${i.line} ${i.severity} [${i.rule}]${i.slide ? ` (slide \`${i.slide}\`)` : ""}: ${i.message}`,
  );
  return [
    `${file} does not pass the HTML lint. Fix these issues without changing how the slides look:`,
    "",
    ...lines,
    "",
    "Then run the lint_deck tool to verify, and repeat until it reports no issues.",
  ].join("\n");
}

/** A chat message, shortened and quoted, for telling the agent about it. */
export function quoteLabel(text: string): string {
  const line = text.replace(/\s+/g, " ").trim();
  return `"${line.length > 80 ? `${line.slice(0, 80).trimEnd()}…` : line}"`;
}

/** `prompt`, telling the agent first about the turns whose deck changes the user undid. */
export function withRevertNotes(notes: { label: string }[], prompt: string): string {
  if (notes.length === 0) return prompt;
  const which = notes.map((n) => n.label).join(", ");
  const turns = notes.length === 1 ? "your turn for the message" : "your turns for the messages";
  return `[note]The user undid the changes ${turns} ${which} made to the deck; the files are back to how they were before. Read them again before changing them.[/note]\n\n${prompt}`;
}

/** What the agent is told when the user takes the chat back to before their message `label` (see `quoteLabel`). */
export const rewindNote = (label: string) =>
  `[note]The user took the conversation back to before their message ${label}: your replies from there on are gone, and the changes you made to the files in those turns were undone. Disregard them, and read the files again before changing them.[/note]`;

/** Where a message is sent from: the open file (and deck), and a copy of the deck's template. */
export interface PromptContext {
  workspace: WorkspaceInfo | null;
  deck: Deck | null;
  openedFile: OpenedFile | null;
  /** Path of a copy of the deck's template; null when the deck has none. */
  template: string | null;
}

/** The prompt for `message`: its text, after what the agent needs to know about it. */
export function buildPrompt(message: UserMessage, { workspace, deck, openedFile, template }: PromptContext): string {
  const file = openedFile?.path ?? (deck ? workspaceName(workspace, deck.id) : null);
  const kind = deck ? "deck" : openedFile?.kind === "webpage" ? "web page" : openedFile?.kind;
  const context: string[] = [file ? `Open file: ${file} (${kind})` : "No file open"];
  if (deck && message.slide) {
    const index = deck.slides.findIndex((s) => s.id === message.slide);
    context.push(
      `Current slide: <section id="${message.slide}"> in ${file} (slide ${index + 1} of ${deck.slides.length})`,
    );
    if (deck.slides[index]?.locked) {
      context.push("The current slide is locked (data-locked): do not change it.");
    }
  } else if (deck && deck.slides.length === 0) {
    context.push("The deck has no slides yet.");
  }
  if (message.attachments.length > 0) {
    context.push(`Attached files: ${message.attachments.join(", ")}`);
  }
  if (deck && message.comments?.length) {
    const size = pixelsOf(deck);
    const lines = message.comments.map((c) => commentLine(c, size, deck.slides.length));
    context.push(`Comments from the user on elements of the deck:\n${lines.join("\n")}`);
  }
  if (deck && message.sketch) {
    const { image, bounds } = message.sketch;
    if (image) {
      context.push(`Sketch: ${image} (screenshot of the current slide with the user's marks drawn on top)`);
    }
    const size = pixelsOf(deck);
    context.push(
      `Marked area: x ${bounds.left}–${bounds.right}, y ${bounds.top}–${bounds.bottom} of the ${size.width}×${size.height} slide`,
    );
  }
  if (message.screenshot) {
    const shown = message.element ? "with the selected element outlined" : "with the user's hand edits";
    context.push(`Screenshot: ${message.screenshot} (screenshot of the slide ${shown})`);
  }
  if (message.element) {
    const { path, markup } = message.element;
    const shortened = markup.length > ELEMENT_MARKUP_KEPT ? `${markup.slice(0, ELEMENT_MARKUP_KEPT)}…` : markup;
    context.push(`Selected element: ${path} (CSS selector)`, `Its markup: ${shortened}`);
  }
  if (template) {
    context.push(`Deck template: ${template} (copy of the deck's template, for its layouts)`);
  }
  return `[context]\n${context.join("\n")}\n[/context]\n\n${message.text}`;
}

/**
 * What to ask the agent to turn the raw transcript of a recorded narration into a script, for
 * `slide` or (null) every slide.
 */
export function cleanNarrationPrompt(slide: string | null): string {
  const scope = slide ? `the narration of slide \`${slide}\`` : "the narration of every slide that has one";
  return `Clean up ${scope}. It was spoken off the cuff and transcribed as it came, so it is full of stutters, false starts, filler words, repeated words and sentences begun twice, and the speech recognition may have misheard things.

Rewrite it into clean, fluent spoken sentences in the same language, keeping what the speaker meant, their order, and their way of talking. Remove the stutters and repetition, fix what was misheard using the slide's content, and merge what was said in several goes into one flowing text. Do not add facts of your own or shorten it beyond that.

Change only the text inside each slide's \`<aside class="narration">\`, and leave locked slides alone.`;
}

/** A slide size as a prompt names it: "portrait, 8.5 × 11 in (816 × 1056 px)". */
const sizeShape = (size: SlideSize) => `${orientationOf(size)}, ${describeSize(size)}`;

/** The prompt asking the agent to adapt the deck after the slide size changed. */
export function resizePrompt(from: SlideSize, to: SlideSize): string {
  return (
    `I changed the slide size from ${sizeShape(from)} to ${sizeShape(to)}. ` +
    "Re-lay out every slide for the new canvas: rework each layout for its shape and rescale type, spacing and any fixed sizes or positions so nothing is clipped, overflows or leaves awkward empty space. " +
    "Keep all content, slide ids, sections, hidden slides, speaker notes and narration, and keep the design system."
  );
}

/**
 * The prompt asking the agent to see to `slides`, pasted from another deck, so that they look as
 * they did there. `scopeClass` is the `pasted-…` class they carry when that deck's styles came
 * along, which names the block in the deck file that holds them; null when none did.
 * `sourceSize` is the other deck's slide size as its meta names it (`1920x1080`) when it is not
 * this deck's, which is `size`: the slides then have to be laid out again as well. `whole` says
 * that they are the deck's only slides and brought no styles: a deck without slides takes the
 * other deck's rules for its own, so the deck's rules are for them alone and are rescaled with them.
 */
export function pastedLookPrompt(
  slides: string[],
  scopeClass: string | null,
  {
    sourceSize = null,
    size = DEFAULT_SIZE,
    whole = false,
  }: { sourceSize?: string | null; size?: SlideSize; whole?: boolean } = {},
): string {
  const one = slides.length === 1;
  const ids = slides.map((id) => `\`${id}\``);
  const named = one ? `slide ${ids[0]}` : `slides ${ids.slice(0, -1).join(", ")} and ${ids.at(-1)}`;
  const [it, its] = one ? ["it", "its"] : ["them", "their"];
  const kept = `${its} content and ${one ? "id" : "ids"}`;
  const parts = [`I pasted ${named} from another deck.`];
  if (scopeClass) {
    parts.push(
      `Make ${it} look as ${one ? "it" : "they"} did there. That deck's styles came along in the \`slopslide:pasted ${scopeClass}\` block (the \`<style>\` between the comments of that name in \`<head>\`), every rule scoped to the class \`${scopeClass}\` on ${one ? "the slide" : "these slides"}, but rules of this deck that match the same elements can still show through.`,
      `Render ${it} and fix what the paste broke: fonts or colors that are this deck's, boxes, borders or decorations ${its} markup does not ask for, overflow.`,
    );
  }
  if (sourceSize) {
    const from = parseSize(sourceSize);
    parts.push(
      `The other deck's slides are ${from ? sizeShape(from) : sourceSize} and this deck's are ${sizeShape(size)}: re-lay ${it} out for this deck's canvas, reworking each layout for its shape and rescaling type, spacing and any fixed sizes or positions so nothing is clipped, overflows or leaves awkward empty space.`,
    );
  }
  if (scopeClass) {
    parts.push(
      `Change or add rules only inside that block, each scoped to \`.${scopeClass}\` the way its other rules are. Keep ${kept}, the \`${scopeClass}\` class and the block's comments, and do not change this deck's own rules or its other slides.`,
    );
  } else if (whole) {
    parts.push(
      `Keep ${kept}, and keep the design system. ${one ? "It is this deck's only slide" : "They are this deck's only slides"}, so the deck's own rules are for ${it} alone: rescale those too, in the deck's \`<style>\`.`,
    );
  } else {
    parts.push(`Keep ${kept}, and do not change this deck's own rules or its other slides.`);
  }
  return parts.join(" ");
}
