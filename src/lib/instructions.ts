// The user's instructions for the agent: those of the app's settings, for every deck, and those a
// deck keeps for itself in its `slopslide-instructions` meta. The backend gives both to the agent
// with its own instructions at every turn (see src-tauri/src/extensions.rs).

/** Longest instructions the backend keeps, in characters (`MAX_INSTRUCTIONS` in src-tauri/src/settings.rs). */
export const MAX_INSTRUCTIONS = 20_000;

/** `text` the way the backend keeps instructions: plain line ends, nothing around the text. */
export function tidyInstructions(text: string): string {
  return text.replace(/\r\n?/g, "\n").trim();
}

/** How many characters `text` is as the backend counts them, which takes an emoji for one. */
export function instructionsLength(text: string): number {
  return Array.from(tidyInstructions(text)).length;
}
