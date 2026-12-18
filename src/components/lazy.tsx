// The parts of the app the window does not need to start: each is loaded on first use, and all
// of them once the browser is idle after the first paint, so using one does not wait in practice.
// The chat (with its Markdown) and the slide rail are on the first screen and are not here.
import { preloadWhenIdle } from "../lib/idle";
import { lazyPart } from "../lib/lazyPart";

/** Holds a panel's place, at its size, until the panel's code is there. */
const panelPlaceholder = <div className="h-full" />;

/** The sidebar's HTML tab, with the code editor it brings (CodeMirror). */
export const CodePanel = lazyPart(() => import("./CodeView").then((m) => m.CodePanel), panelPlaceholder);
export const SvgEditor = lazyPart(() => import("./SvgEditor").then((m) => m.SvgEditor), panelPlaceholder);
export const ChangesView = lazyPart(() => import("./ChangesView").then((m) => m.ChangesView), panelPlaceholder);
export const ChangesRail = lazyPart(() => import("./ChangesView").then((m) => m.ChangesRail), panelPlaceholder);
/** The text of a previewed file, in the same editor (CodeMirror). */
export const SourcePreview = lazyPart(
  () => import("./files/SourcePreview").then((m) => m.SourcePreview),
  panelPlaceholder,
);
/** The sidebar's Graph tab: the repository's commits. */
export const GitGraph = lazyPart(() => import("./changes/GitGraph").then((m) => m.GitGraph), panelPlaceholder);
export const DeckSettings = lazyPart(() => import("./DeckSettings").then((m) => m.DeckSettings), panelPlaceholder);
export const NarrationTimeline = lazyPart(() => import("./NarrationTimeline").then((m) => m.NarrationTimeline));
/** The terminals under the slides, with the terminal emulator they bring (xterm.js). */
export const TerminalPanel = lazyPart(() => import("./TerminalPanel").then((m) => m.TerminalPanel), panelPlaceholder);
export const Presenter = lazyPart(() => import("./Presenter").then((m) => m.Presenter));
export const RewindDialog = lazyPart(() => import("./RewindDialog").then((m) => m.RewindDialog));
export const SettingsDialog = lazyPart(() => import("./settings/SettingsDialog").then((m) => m.SettingsDialog));
export const ExportDialog = lazyPart(() => import("./export/ExportDialog").then((m) => m.ExportDialog));

/** In the order they are likely to be wanted. */
const PARTS = [
  NarrationTimeline,
  Presenter,
  CodePanel,
  SourcePreview,
  ChangesView,
  ChangesRail,
  GitGraph,
  DeckSettings,
  ExportDialog,
  RewindDialog,
  SettingsDialog,
  TerminalPanel,
  SvgEditor,
];

/** Loads every lazy part now. Tests call it (or a part's own `preload`) to render them at once. */
export const preloadLazyParts = () => Promise.all(PARTS.map((part) => part.preload())).then(() => undefined);

/** Loads the lazy parts one at a time while the browser is idle. Returns what calls the rest off. */
export const preloadLazyPartsWhenIdle = () => preloadWhenIdle(PARTS.map((part) => part.preload));
