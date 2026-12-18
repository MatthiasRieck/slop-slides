// The workbench's own keyboard shortcuts: which keys ask for what. Acting on them is
// hooks/useShellKeys.ts; the specs here are what the tooltips and the list of shortcuts in the settings show.

/** What a shell shortcut asks for: a mode, a panel shown or hidden, the app's settings, another folder, the export dialog. */
export type ShellCommand =
  | "view"
  | "edit"
  | "git"
  | "sidebar"
  | "rail"
  | "terminal"
  | "appSettings"
  | "openFolder"
  | "export";

/** The keys of each command, as `formatKeys` specs. */
export const SHELL_SHORTCUTS: Record<ShellCommand, string> = {
  view: "mod+1",
  edit: "mod+2",
  git: "mod+3",
  sidebar: "mod+\\",
  rail: "mod+shift+\\",
  // Not ⇧⌘J, which justifies text in the editor.
  terminal: "mod+j",
  appSettings: "mod+,",
  openFolder: "mod+o",
  // Not ⇧⌘E, which centers text in the editor.
  export: "mod+e",
};

/** A key as pressed: in the app (a keyboard event) or in a slide preview, which forwards it. */
export interface PressedKey {
  key: string;
  /** The physical key, when known: Shift turns `\` into `|`, and layouts move both. */
  code?: string;
  /** The platform's command modifier is held (see `isMod`). */
  mod: boolean;
  shift: boolean;
  alt?: boolean;
}

const MODES: Record<string, ShellCommand> = { "1": "view", "2": "edit", "3": "git" };

/** The command the pressed key asks for; null when it is not a shell shortcut. */
export function shellCommand({ key, code, mod, shift, alt = false }: PressedKey): ShellCommand | null {
  if (!mod || alt) return null;
  if (key === "\\" || key === "|" || code === "Backslash") return shift ? "rail" : "sidebar";
  if (shift) return null;
  if (key === ",") return "appSettings";
  if (key.toLowerCase() === "j") return "terminal";
  if (key.toLowerCase() === "o") return "openFolder";
  if (key.toLowerCase() === "e") return "export";
  return MODES[key] ?? null;
}
