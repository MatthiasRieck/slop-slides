import { Channel, invoke } from "@tauri-apps/api/core";
import type { SlideComment } from "./comments";
import type { Stroke } from "./ink";
import type { Provider, ProviderInfo } from "./models";
import type { Approval, ApprovalDecision, PermissionMode } from "./permissions";
import type { Question, QuestionReply } from "./questions";
import type { AppSettings, EnvironmentCheck, SettingsPatch } from "./settings";
import type { SizeInfo, SlideSize } from "./slideSize";
import type { VideoOptions } from "./video";

/** What a workspace file is, which decides what it opens in (see src-tauri/src/workspace.rs). */
export type FileKind = "directory" | "deck" | "slideshow" | "webpage" | "file";

/** A file or folder in the open workspace. */
export interface WorkspaceEntry {
  name: string;
  /** Workspace-relative, `/`-separated. */
  path: string;
  kind: FileKind;
}

/**
 * A slide chosen for an export, as the deck had it when it was chosen: its `Slide.id`, its
 * position in `deck.slides` (from 0) and its `Slide.hash`. The backend finds it again by these in
 * the one snapshot of the deck file it exports from, so a deck that changed meanwhile never has
 * another slide exported in its place; a chosen slide that is gone fails the export.
 */
export interface ExportSlide {
  id: string;
  index: number;
  hash: string;
}

/**
 * The slides an export holds: exactly these, in deck order, each as a showing slide (a hidden one
 * that is listed is exported like any other). The app's dialog always sends a list; null (the
 * agent's tool only) is every slide that is not hidden, and for HTML the whole deck untouched.
 */
export type ExportSlides = ExportSlide[] | null;

/** What a slide of an exported PowerPoint file is made of: editable elements, or one picture. */
export type PptxContent = "elements" | "pictures";

/** The file format of exported slide images. */
export type ImageFormat = "png" | "jpeg";

/**
 * How the deck is saved as one HTML file: the slides in it, none of them hidden there. The app's
 * comments and review marks are never in the file.
 */
export interface HtmlExportOptions {
  slides: ExportSlides;
  /** Keep speaker notes and narration scripts in the file. */
  notes: boolean;
}

export interface PdfExportOptions {
  slides: ExportSlides;
}

export interface PptxExportOptions {
  slides: ExportSlides;
  content: PptxContent;
  /** Write the speaker notes into the file. */
  notes: boolean;
}

export interface ImageExportOptions {
  slides: ExportSlides;
  format: ImageFormat;
  /** 1 to 100; JPEG only. */
  quality: number;
  /** The images are the slides' canvas width times this wide: 0.5, 1, 2 or 3. */
  scale: number;
}

/**
 * Payload of `export-progress` events (see EXPORT_PROGRESS in ./export.ts): the step an export is
 * at, and how far along it. `narration` counts the slides whose narration is spoken first
 * (video); `slides` the slides processed; `pictures` the pictures captured (PowerPoint); `video`
 * the frames recorded; `writing` is the file being printed, packaged or written. A `total` of 0
 * says the step's length is not known.
 */
export interface ExportProgress {
  /** The export it is of: the `run` its command was given. Events of other runs are not this window's. */
  run: string;
  phase: "narration" | "slides" | "pictures" | "video" | "writing";
  done: number;
  total: number;
}

/** A deck made from a PowerPoint file, and what could not come along. */
export interface ImportedPptx {
  deck: Deck;
  skipped: string[];
}

/** A workspace file the user opened, with the viewer it needs. */
export interface OpenedFile {
  /** Workspace-relative, `/`-separated. */
  path: string;
  /** Absolute path: a deck's id, and what the viewer loads the file by. */
  absolute: string;
  kind: FileKind;
}

/** The text of a workspace file, for its preview. */
export interface FileText {
  /** The start of it, up to a megabyte; null for a file that is not text. */
  text: string | null;
  /** How long the whole file is, in bytes. */
  size: number;
  /** The file goes on after `text`. */
  truncated: boolean;
}

export interface WorkspaceInfo {
  path: string;
  name: string;
}

export interface RecentWorkspace {
  path: string;
  name: string;
  openedMs: number;
}

/** A deck opened before, for the start screen to open again. */
export interface RecentDeck {
  /** The deck file's absolute path: the deck's id. */
  path: string;
  title: string;
  /** The folder it opens in. */
  workspace: string;
  openedMs: number;
}

export interface Slide {
  /** The slide's `id` attribute in the deck file. */
  id: string;
  /** Changes when the slide's markup changes. */
  hash: string;
  /** Has `data-hidden`: skipped when presenting, shown muted in the editor. */
  hidden: boolean;
  /** Has `data-locked`: neither the user nor the agent can change it until it is unlocked. */
  locked: boolean;
  /** Has elements moved by hand (`data-moved`) that the agent has not tidied up yet. */
  moved: boolean;
  /**
   * Its `pasted-…` class, when it was pasted from another deck with that deck's styles: the name
   * of the `slopslide:pasted` block in the deck file that holds them. Null for a slide of the deck's own.
   */
  pasted: string | null;
  /** What is said over the slide (its `<aside class="narration">`), as plain text; empty without any. */
  narration?: string;
  /** What the presenter reads alongside it (its `<aside class="notes">`), as plain text; empty without any. */
  notes?: string;
  /** The seconds the presenter expects to spend on it (its `data-time`); 0 or missing without any. */
  time?: number;
  /** How long the narration timeline shows it, in seconds (its `data-duration`); automatic without any. */
  duration?: number | null;
  /** When its narration starts, in seconds after the slide does (its `data-narration-start`); earlier when negative. */
  narrationStart?: number | null;
}

/** A slide's markup in the deck file, and its hash (see `Slide.hash`). */
export interface SlideSource {
  markup: string;
  hash: string;
}

/** What a slide's timing on the narration timeline becomes; null removes that part of it. */
export interface SlideTiming {
  slide: string;
  duration: number | null;
  narrationStart: number | null;
}

/** What a change from the slide rail did. The deck's history takes it back. */
export interface RailEdit {
  deck: Deck;
  /** Ids of the slides it added. */
  created: string[];
}

/** What pasting slides from the clipboard did, and what came along with them. */
export interface PastedSlides extends RailEdit {
  /**
   * The `pasted-…` class the slides were given, when the styles of the deck they come from came
   * along (see `Slide.pasted`); null when they take this deck's styles as they are.
   */
  styles: string | null;
  /** The slide size of the deck they come from, as its meta has it (`1920x1080`, `8.5x11in`), when this deck's is another; else null. */
  sourceSize: string | null;
}

/** A named group of slides, started by a marker between slides in the deck file. */
export interface Section {
  /** Position among the deck's section markers, in document order. */
  index: number;
  title: string;
  /** Number of slides before the marker: the section starts at the slide with this index. */
  before: number;
}

export interface Deck {
  /** The deck file's absolute path. */
  id: string;
  title: string;
  /** The deck file's absolute path (the same as `id`). */
  path: string;
  slides: Slide[];
  sections: Section[];
  /** Changes when anything outside the slides (styles, fonts) changes. */
  shellHash: string;
  /** Review marks the user drew, by slide id, stored in the deck file. */
  review?: Record<string, Stroke[]>;
  /** Comments on slides, by slide id, stored in the deck file. */
  comments?: Record<string, SlideComment[]>;
  /** Id of the template the deck's design comes from (its `slopslide-template` meta). */
  template?: string | null;
  /** Every slide's canvas (its `slopslide-size` meta); 1920×1080 px when missing. */
  size?: SizeInfo;
  /** The voice and language its narration is said in (its `slopslide-narration-*` metas). */
  narration?: NarrationSettings;
  /**
   * What the user asks of the agent for this deck alone (its `slopslide-instructions` meta), on
   * top of the settings' instructions; missing or null without any.
   */
  instructions?: string | null;
  /**
   * Changes when the instructions' tag in the file does. They are no part of `shellHash`, so that
   * typing them reloads no slide; what reads the file's text (the HTML view, the lint) counts this in.
   */
  instructionsRev?: string;
}

export interface NarrationSettings {
  /** Who says it: one of SpeechStatus.providers' ids (its `slopslide-narration-provider` meta); "local" when missing. */
  provider?: string;
  /** One of its provider's voices' ids. */
  voice: string;
  /** One of SpeechStatus.languages' ids. */
  language: string;
}

/** A deck of example layouts in one style; each slide is a layout for new or changed slides. */
export interface TemplateSummary {
  id: string;
  title: string;
  /** Ships with the app; otherwise it is the user's, in `~/.slopslides/templates/<id>`. */
  builtin: boolean;
  /** Folder of a user template. */
  path: string | null;
  /** Slide ids, one per layout, in order. */
  slides: string[];
  /** The template's slide size, which a deck made from it takes. */
  size?: SizeInfo;
}

/** What pasting into a deck brings in (see `paste_from_clipboard`). */
export type Pasted =
  | { kind: "element"; html: string }
  | { kind: "images"; images: string[] }
  | { kind: "text"; text: string }
  /** A slide copied from the slide rail: it goes in as a new slide (see `pasteSlides`). */
  | { kind: "slide" }
  | { kind: "nothing" };

export interface CreatedSlide {
  deck: Deck;
  slide: string;
}

/** What made a change in a deck's history (see src-tauri/src/history.rs). */
export type HistorySource =
  | "open"
  | "external"
  | "edit"
  | "rail"
  | "review"
  | "narration"
  | "notes"
  | "deck"
  | "code"
  | "chat";

/** One version in a deck's undo history, with the change that made it. */
export interface HistoryEntry {
  id: string;
  source: HistorySource;
  label: string;
  /** Milliseconds since the Unix epoch. */
  time: number;
  /** The chat message whose agent turn made the change. */
  message?: string;
  /** The run of changes it is one step to undo of, if it belongs to one (see src-tauri/src/history.rs). */
  group?: string | null;
}

/** What undo and redo would do in a deck now. */
export interface DeckHistory {
  /** The change undo takes back. */
  undo: HistoryEntry | null;
  /** The change redo makes again. */
  redo: HistoryEntry | null;
  /** The version the deck is at. */
  current: string | null;
}

/** What an undo or redo did: the deck it left, the change it took back or made again. */
export interface HistoryStep {
  deck: Deck;
  entry: HistoryEntry | null;
  status: DeckHistory;
}

/** How find and replace matches (see src-tauri/src/find.rs). */
export interface FindOptions {
  matchCase: boolean;
  /** Only where the query is not part of a longer word. */
  wholeWord: boolean;
}

/** One place the query is found on a slide, with some of the text around it. */
export interface FindMatch {
  slide: string;
  /** The slide's position in the deck, from 0. */
  index: number;
  /** Locked slides are found but never changed. */
  locked: boolean;
  /** In the slide's notes or narration, which the slide doesn't show. */
  notes: boolean;
  before: string;
  text: string;
  after: string;
}

export interface ReplacedText {
  deck: Deck;
  count: number;
  /** Slides that changed. */
  slides: string[];
  /** Locked slides with matches, left as they were. */
  skipped: string[];
}

export interface LintIssue {
  /** Rule id, e.g. `unclosed-tag` (see src-tauri/src/lint.rs). */
  rule: string;
  severity: "error" | "warning";
  message: string;
  /** 1-based line in the deck file. */
  line: number;
  slide: string | null;
}

export type AgentEvent =
  | { type: "approvalRequested"; approval: Approval }
  | { type: "approvalResolved"; id: string }
  | { type: "approvalReview"; id: string; status: string; detail: string | null }
  /** The agent asks `questions` about the deck at `path` (workspace-relative) and waits for the reply. */
  | { type: "questionsAsked"; id: string; path: string; questions: Question[] }
  /** The questions `id` were answered, or nobody waits for the answer any more. */
  | { type: "questionsClosed"; id: string }
  | { type: "openFile"; path: string }
  | { type: "started"; sessionId: string | null }
  | { type: "thinking" }
  | { type: "textStart" }
  | { type: "textDelta"; text: string }
  | { type: "toolUse"; id: string; name: string; input: Record<string, unknown> }
  | { type: "toolResult"; id: string; isError: boolean; output: string | null; images: string[] }
  | {
      type: "result";
      isError: boolean;
      text: string | null;
      costUsd: number | null;
      durationMs: number | null;
    }
  | { type: "error"; message: string }
  /** A null field is not known from this event; keep what was known before. */
  | { type: "usage"; contextTokens: number | null; contextWindow: number | null }
  | { type: "compacting" }
  | { type: "compacted" }
  /** The user's message `message` went into the running turn; what follows answers it. */
  | { type: "steered"; message: string | null }
  | { type: "finished"; interrupted: boolean };

export interface AgentEventEnvelope {
  /** The chat the event belongs to: a deck's id, or a folder's path for its own chat. */
  chat: string;
  event: AgentEvent;
}

export interface WorkspaceChanged {
  /** The workspace folder, as it was opened. */
  root: string;
  /** Workspace-relative, `/`-separated. */
  paths: string[];
}

/** Voice input's state (see src-tauri/src/voice.rs). */
export interface VoiceStatus {
  /** The speech model is downloaded, so recording can start at once. */
  modelReady: boolean;
  /** The model's download size. */
  modelBytes: number;
  downloading: boolean;
  recording: boolean;
}

/** A voice narration can be said in (see src-tauri/src/narration/). */
export interface NarrationVoice {
  id: string;
  name: string;
  description: string;
}

/** Where a hosted provider's API key comes from: saved in the app, or its environment variable. */
export type SpeechKeySource = "saved" | "environment";

/** A hosted service that can say narration with the user's API key (see src-tauri/src/narration/cloud.rs). */
export interface NarrationProvider {
  id: string;
  name: string;
  /** Where its key comes from; null while it has none. */
  key: SpeechKeySource | null;
  /** Its voices, the default first. */
  voices: NarrationVoice[];
}

export interface NarrationLanguage {
  /** ISO 639-1 code. */
  id: string;
  name: string;
}

/** What narration can do on this machine (see src-tauri/src/narration/mod.rs). */
export interface SpeechStatus {
  /** The deck whose narration is being said, if any. */
  rendering: string | null;
  /** Who can say narration, the default first. */
  providers: NarrationProvider[];
  languages: NarrationLanguage[];
}

/** Whether a slide's audio matches its narration: none without narration or recording, stale when made from another script, voice or language. */
export type AudioState = "none" | "missing" | "stale" | "ready";

export interface SlideAudio {
  slide: string;
  state: AudioState;
  /** How long the audio there plays (stale audio too); null without any. */
  seconds: number | null;
  /** It is the presenter's own recording, or audio made elsewhere: up to date whatever the script says. */
  recorded?: boolean;
  /** It is audio made elsewhere, brought in by the agent (`set_narration_audio`). */
  imported?: boolean;
  /** When each of its words is said is known (see `timeNarration`). */
  timed?: boolean;
}

/** A word said in a slide's narration audio, and when: seconds from the audio's start. */
export interface NarrationWord {
  text: string;
  start: number;
  end: number;
}

/** Payload of `narration-timing` events. */
export interface NarrationTimingProgress {
  deck: string;
  /** The slide being heard now; null once all are done. */
  slide: string | null;
  done: number;
  total: number;
}

/** What recording narration in the presenter view keeps: the words, or the voice. */
export type NarrationRecordMode = "text" | "audio";

/** Payload of `narration-render` events. */
export interface NarrationRenderProgress {
  deck: string;
  /** The slide being said now; null once all are done. */
  slide: string | null;
  done: number;
  total: number;
}

/** Payload of `voice-download` events. */
export interface VoiceDownloadProgress {
  received: number;
  total: number;
}

/** How a slide differs from the last commit (see src-tauri/src/git.rs). */
export type SlideStatus = "added" | "removed" | "modified" | "moved" | "unchanged";

export interface SlideChange {
  /** Tells the rows of the list apart. */
  key: string;
  status: SlideStatus;
  /** The slide's id in the deck; null for a removed slide. */
  id: string | null;
  /** The slide's id at the commit; null for an added slide. */
  oldId: string | null;
  /** What changed that the slide's picture may not show, such as its speaker notes. */
  details: string[];
  /** It is elsewhere in the deck than at the commit, whatever else changed. */
  moved: boolean;
  /** Its number in the deck at the commit; null for an added slide. */
  oldNumber: number | null;
  /** The index has the slide as it is now. */
  staged: boolean;
  /** The index has the slide where it is now. */
  moveStaged: boolean;
}

/** A change to stage or restore. */
export type Change =
  | { kind: "slide"; id: string | null; oldId: string | null }
  | { kind: "move"; id: string; oldId: string }
  | { kind: "styles" };

/** How a file around the deck differs from the last commit: `added` when that commit does not have it. */
export type FileStatus = "added" | "modified" | "deleted";

/** A file in the deck's folder, other than the deck, that changed or is new (see src-tauri/src/git/files.rs). */
export interface FileChange {
  /** Where the file is, from the deck's folder, with `/` between its parts. */
  path: string;
  status: FileStatus;
  /** The index has the file as it is on disk now, or as gone. */
  staged: boolean;
  /** The deck's source refers to the file. */
  used: boolean;
  /** The ids of the slides that refer to the file; none of a file that is `used` means what the slides share does. */
  slides: string[];
}

/** A file of the deck's `assets/` folder that is as the last commit has it (see src-tauri/src/git/files.rs). */
export interface Attachment {
  /** Where the file is, from the deck's folder, with `/` between its parts. */
  path: string;
  /** The deck's source refers to the file. */
  used: boolean;
  /** The ids of the slides that refer to the file, as a `FileChange`'s. */
  slides: string[];
}

/** A local branch of the deck's repository. */
export interface Branch {
  name: string;
  /** It is the branch checked out, which the next commit goes to. */
  current: boolean;
}

/** A name that points at a commit (see src-tauri/src/git/log.rs). */
export interface GraphRef {
  /** `head` is what is checked out: the current branch, or `HEAD` itself while a commit is. */
  kind: "head" | "branch" | "remote" | "tag";
  /** Without its `refs/…/` prefix: `main`, `origin/main`, `v1.0`. */
  name: string;
}

/** A commit of the deck's repository. */
export interface GraphCommit {
  hash: string;
  shortHash: string;
  /** The full hashes of its parents, the first parent first; none for a root commit. */
  parents: string[];
  author: string;
  /** When its author made it, in seconds since 1970. */
  date: number;
  subject: string;
  refs: GraphRef[];
  /** It is the commit checked out. */
  head: boolean;
}

/** The commits the commit graph draws. */
export interface CommitGraph {
  /** Newest first, and every commit before its parents. */
  commits: GraphCommit[];
  /** The repository has changes that are not committed, new files included. */
  uncommitted: boolean;
  /** The repository has more commits than were asked for. */
  hasMore: boolean;
}

/** The deck compared with the last commit. */
export interface DeckChanges {
  tracking: "noRepository" | "notCommitted" | "committed";
  /** The branch checked out, which the next commit goes to; null outside a repository and while `detached`. */
  branch: string | null;
  /** A commit is checked out rather than a branch, so the next commit is on no branch. */
  detached: boolean;
  /** The commit compared with; `hash` reloads what is shown from it when it changes. */
  commit: { hash: string; subject: string } | null;
  /** Something every slide shares changed, so any of them may look different. */
  stylesChanged: boolean;
  /** Every slide's canvas at the commit. */
  oldSize: SizeInfo | null;
  /** The deck's slides in order, with the removed ones where they used to be. */
  slides: SlideChange[];
  /** The index has the shared styles as they are now. */
  stylesStaged: boolean;
  /** How many files the next commit takes in. */
  stagedFiles: number;
  /** How many of those are outside the deck's folder. */
  stagedElsewhere: number;
  /** The deck or its folder has something the index does not. */
  hasUnstaged: boolean;
  /** The other files in the deck's folder that changed or are new, such as its images. */
  files: FileChange[];
  /** The files of the deck's `assets/` folder that are as the last commit has them. */
  attachments: Attachment[];
}

/** An attached screen (see src-tauri/src/screens.rs). */
export interface Screen {
  /** Position in the list, which `presentOn` takes. */
  index: number;
  name: string;
  /** Where it sits, in the desktop's units (one unit for all screens). */
  x: number;
  y: number;
  width: number;
  height: number;
  pixelWidth: number;
  pixelHeight: number;
  primary: boolean;
}

/** What a terminal's shell sends: what it wrote, as bytes (cut anywhere, also within a character), and at last that it ended. */
export type TerminalEvent = ArrayBuffer | { exit: number };

export const api = {
  /** The attached screens, left to right. */
  listScreens: () => invoke<Screen[]>("list_screens"),
  /**
   * A screenshot (data URL) of each screen in `listScreens`, or null where there is none.
   * `onGrabbed` is called when the screens are captured: what appears on them later isn't in the
   * screenshots, which take a moment longer.
   */
  screenPreviews: (onGrabbed: () => void) =>
    invoke<(string | null)[]>("screen_previews", { grabbed: new Channel<null>(onGrabbed) }),
  /** Moves this window to the `audience` screen and opens the presenter view on `presenter`. */
  presentOn: (audience: number, presenter: number | null) => invoke<void>("present_on", { audience, presenter }),
  /** Opens the presenter view in a window of its own; this window stays where and as it is. */
  presentInWindows: () => invoke<void>("present_in_windows"),
  /**
   * Fits this window to the slides' shape (`ratio`, width over height) and, on macOS, keeps it
   * to that shape as it is resized; null gives it back the size it had and lets it go.
   */
  shapeShow: (ratio: number | null) => invoke<void>("shape_show", { ratio }),
  /** Closes the presenter view window, if open. */
  closePresenterView: () => invoke<void>("close_presenter_view"),
  /** Opens another app window, on the start screen; each window has a folder of its own. */
  newWindow: () => invoke<void>("new_window"),
  /**
   * Starts the user's shell for a terminal of `cols` by `rows`, in the open deck's folder (else the
   * open folder); the id it goes by from here on. `onEvent` may hear of it before that is known.
   */
  openTerminal: (cols: number, rows: number, onEvent: (event: TerminalEvent) => void) =>
    invoke<string>("open_terminal", { cols, rows, onEvent: new Channel<TerminalEvent>(onEvent) }),
  /** Types `text` into a terminal. */
  writeTerminal: (id: string, text: string) => invoke<void>("write_terminal", { id, text }),
  resizeTerminal: (id: string, cols: number, rows: number) => invoke<void>("resize_terminal", { id, cols, rows }),
  /** Says that `bytes` more of what a terminal wrote are drawn; too far behind, its shell waits. */
  ackTerminal: (id: string, bytes: number) => invoke<void>("ack_terminal", { id, bytes }),
  /** This window's terminals in which a program runs (macOS and Linux; Windows does not tell). */
  busyTerminals: () => invoke<string[]>("busy_terminals"),
  /** Ends a terminal's shell and what runs in it. */
  closeTerminal: (id: string) => invoke<void>("close_terminal", { id }),
  /** The folder opened from Finder that is waiting to open in this window, once; null without one. */
  takePendingFolder: () => invoke<string | null>("take_pending_folder"),
  /** Opens a folder: the file tree shows it and the app serves and watches its files. */
  openWorkspace: (path: string) => invoke<WorkspaceInfo>("open_workspace", { path }),
  closeWorkspace: () => invoke<void>("close_workspace"),
  /** Folders opened before, newest first. */
  recentWorkspaces: () => invoke<RecentWorkspace[]>("recent_workspaces"),
  forgetWorkspace: (path: string) => invoke<void>("forget_workspace", { path }),
  /** Decks opened before, newest first. */
  recentDecks: () => invoke<RecentDeck[]>("recent_decks"),
  forgetDeck: (path: string) => invoke<void>("forget_deck", { path }),
  /**
   * The library, where new decks from the start screen go unless another folder is picked: the
   * folder the settings name, or `SlopSlides` in the user's documents. With `create` it is made
   * where it is missing (to open it); without, this only says where it is.
   */
  libraryFolder: (create = false) => invoke<string>("library_folder", { create }),
  /** One folder of the open workspace (`""` for its root), folders first. */
  listDir: (path: string) => invoke<WorkspaceEntry[]>("list_dir", { path }),
  /** A file of the open workspace, with the viewer it opens in. */
  openFile: (path: string) => invoke<OpenedFile>("open_file", { path }),
  /** The text of a file of the open workspace, by its workspace-relative path. */
  readFileText: (path: string) => invoke<FileText>("read_file_text", { path }),
  /** Opens a file of the open workspace in the app the system has for it. */
  openExternally: (path: string) => invoke<void>("open_externally", { path }),
  /** Converts a PowerPoint file into a new deck in the workspace; the file itself stays as it is. */
  importPptx: (path: string) => invoke<ImportedPptx>("import_pptx", { path }),
  /** Creates `<workspace>/<title>/deck.html`; with a template, it takes its styles (and names it). */
  createDeck: (title: string, template: string | null = null) => invoke<Deck>("create_deck", { title, template }),
  /**
   * Opens deck `id` in this window, whose chat becomes the deck's. A deck open in another window
   * is refused and shown there (not when `quiet`). With `keepChat`, the folder's own chat stays:
   * it made the deck and is still at work on it.
   */
  openDeck: (id: string, options: { keepChat?: boolean; quiet?: boolean } = {}) =>
    invoke<Deck>("open_deck", { id, keepChat: options.keepChat ?? false, quiet: options.quiet ?? false }),
  /** Closes this window's deck: the chat is the folder's own again. Refused while another window shows that chat. */
  closeDeck: () => invoke<void>("close_deck"),
  loadDeck: (id: string) => invoke<Deck>("load_deck", { id }),
  /** Stores the review marks (by slide id) in the deck file. */
  saveReview: (id: string, review: Record<string, Stroke[]>) => invoke<void>("save_review", { id, review }),
  /** Stores the comments (by slide id) in the deck file. */
  saveComments: (id: string, comments: Record<string, SlideComment[]>) =>
    invoke<void>("save_comments", { id, comments }),
  renameDeck: (id: string, title: string) => invoke<Deck>("rename_deck", { id, title }),
  /** Keeps the deck's instructions for the agent in the deck file; blank text removes them. */
  setDeckInstructions: (id: string, instructions: string) =>
    invoke<Deck>("set_deck_instructions", { id, instructions }),
  /** `slides` lists every slide id and section key (see `sectionKey`) in the new order. */
  reorderSlides: (id: string, slides: string[]) => invoke<RailEdit>("reorder_slides", { id, slides }),
  addSlide: (id: string, after: string | null) => invoke<CreatedSlide>("add_slide", { id, after }),
  /** Puts a copy of each of `slides` right after it. */
  duplicateSlides: (id: string, slides: string[]) => invoke<RailEdit>("duplicate_slides", { id, slides }),
  setSlidesHidden: (id: string, slides: string[], hidden: boolean) =>
    invoke<RailEdit>("set_slides_hidden", { id, slides, hidden }),
  setSlideLocked: (id: string, slide: string, locked: boolean) =>
    invoke<Deck>("set_slide_locked", { id, slide, locked }),
  /** Locks or unlocks `slides`, as one change to the deck. */
  setSlidesLocked: (id: string, slides: string[], locked: boolean) =>
    invoke<Deck>("set_slides_locked", { id, slides, locked }),
  /** Sets the seconds expected on a slide; 0 removes them. */
  setSlideTime: (id: string, slide: string, seconds: number) => invoke<Deck>("set_slide_time", { id, slide, seconds }),
  /** Sets the timing of slides on the narration timeline, all in one write. */
  setSlideTiming: (id: string, timing: SlideTiming[]) => invoke<RailEdit>("set_slide_timing", { id, timing }),
  /** Sets what is said over the slide; empty `text` removes its narration. */
  setSlideNarration: (id: string, slide: string, text: string) =>
    invoke<Deck>("set_slide_narration", { id, slide, text }),
  /** Sets the slide's speaker notes; empty `text` removes them. */
  setSlideNotes: (id: string, slide: string, text: string) => invoke<Deck>("set_slide_notes", { id, slide, text }),
  /** Gives every slide the canvas `size` (the slides' content stays as it is). */
  setSlideSize: (id: string, size: SlideSize) => invoke<Deck>("set_slide_size", { id, size }),
  addSection: (id: string, before: string | null, title: string) => invoke<Deck>("add_section", { id, before, title }),
  renameSection: (id: string, index: number, title: string) => invoke<Deck>("rename_section", { id, index, title }),
  deleteSection: (id: string, index: number) => invoke<Deck>("delete_section", { id, index }),
  /** Deletes `slides` along with their review marks; none of them if any is locked. */
  deleteSlides: (id: string, slides: string[]) => invoke<RailEdit>("delete_slides", { id, slides }),
  /**
   * Replaces one slide's markup; refused when the slide's hash is no longer `base`. `group` names
   * a run of small edits that belong together (the editor's arrow-key nudges of the same
   * elements): their saves, close together, are one step to undo.
   */
  updateSlide: (id: string, slide: string, markup: string, base: string, group?: string) =>
    invoke<Deck>("update_slide", { id, slide, markup, base, group }),
  /** One slide's markup as it is in the file, with the hash `updateSlide` takes as its base. */
  slideSource: (id: string, slide: string) => invoke<SlideSource>("slide_source", { id, slide }),
  saveDeckSource: (id: string, source: string, base: string | null) =>
    invoke<Deck>("save_deck_source", { id, source, base }),
  /** What undo and redo would do in the deck; notices changes made outside the app first. */
  deckHistory: (id: string) => invoke<DeckHistory>("deck_history", { id }),
  /** Takes back the deck's newest change, whatever made it. */
  undoDeck: (id: string) => invoke<HistoryStep>("undo_deck", { id }),
  /** Makes the change undone last again. */
  redoDeck: (id: string) => invoke<HistoryStep>("redo_deck", { id }),
  /** Puts `slides` back as they were at version `since` of the deck's history. */
  restoreSlides: (id: string, since: string, slides: string[]) => invoke<Deck>("restore_slides", { id, since, slides }),
  /** Where `query` is found in the text on the deck's slides (and their notes). */
  findInDeck: (id: string, query: string, options: FindOptions) =>
    invoke<FindMatch[]>("find_in_deck", { id, query, options }),
  /** Replaces `query` in the text of the deck's slides, or only of `slides`; locked slides are left alone. */
  replaceInDeck: (id: string, query: string, replacement: string, options: FindOptions, slides: string[] | null) =>
    invoke<ReplacedText>("replace_in_deck", { id, query, replacement, options, slides }),
  /** Replaces one match of `query`: the `nth` on `slide`, from 0, in the order `findInDeck` lists that slide's. */
  replaceMatchInDeck: (
    id: string,
    query: string,
    replacement: string,
    options: FindOptions,
    slide: string,
    nth: number,
  ) => invoke<ReplacedText>("replace_match_in_deck", { id, query, replacement, options, slide, nth }),
  importAssets: (id: string, paths: string[]) => invoke<string[]>("import_assets", { id, paths }),
  /** Saves pasted file contents (base64) into the deck's assets; returns its `assets/…` ref. */
  saveAsset: (id: string, name: string, data: string) => invoke<string>("save_asset", { id, name, data }),
  /**
   * Puts an element copied in the slide editor of deck `id` on the system clipboard, with
   * `text` for other apps. Naming the deck lets a paste into another deck bring its images.
   */
  copyToClipboard: (html: string, text: string, id: string | null = null) =>
    invoke<void>("copy_to_clipboard", { html, text, id }),
  /** Puts a whole slide on the system clipboard, to paste into this deck or another one. */
  copySlides: (id: string, slides: string[]) => invoke<void>("copy_slides", { id, slides }),
  /** Puts a screenshot of slide `slide` of deck `id` on the system clipboard, the slides' canvas width. */
  copySlideScreenshot: (id: string, slide: string) => invoke<void>("copy_slide_screenshot", { id, slide }),
  /**
   * Inserts the slides on the clipboard after `after`, in their order, with their images and, from
   * another deck, that deck's styles for them; null when there are none.
   */
  pasteSlides: (id: string, after: string | null) => invoke<PastedSlides | null>("paste_slides", { id, after }),
  /**
   * Gives `slides` that were pasted with another deck's styles (see `Slide.pasted`) this deck's
   * instead, leaving locked ones alone; styles no slide uses any more go from the deck file.
   */
  releasePastedSlides: (id: string, slides: string[]) => invoke<RailEdit>("release_pasted_slides", { id, slides }),
  /** The clipboard's plain text (empty without any), for pasting into text without its formatting. */
  readClipboardText: () => invoke<string>("read_clipboard_text"),
  /** What pasting into deck `id` brings in; pasted images are saved into its assets. */
  pasteFromClipboard: (id: string) => invoke<Pasted>("paste_from_clipboard", { id }),
  // Every export is given `run`, an id made for it (a UUID), and `id`, the deck file's path as it
  // was when the export was asked for. It tells how far it has got in `export-progress` events
  // that name the run (see `ExportProgress`). One runs at a time: another fails with "an export is
  // already running". One that is cancelled (see `cancelExport`) fails with EXPORT_CANCELLED and
  // leaves nothing behind: no partial file, and none of the images it had saved.
  /** Writes the deck to `dest` as one self-contained HTML file. */
  exportDeck: (run: string, id: string, dest: string, options: HtmlExportOptions) =>
    invoke<void>("export_deck", { run, id, dest, options }),
  /** Prints the deck to `dest` as a PDF: one page per exported slide, with selectable text. */
  exportPdf: (run: string, id: string, dest: string, options: PdfExportOptions) =>
    invoke<void>("export_pdf", { run, id, dest, options }),
  /**
   * Writes the deck as a PowerPoint file: of editable `elements`, or with every slide one of
   * `pictures`, which looks the same everywhere and cannot be edited.
   */
  exportPptx: (run: string, id: string, dest: string, options: PptxExportOptions) =>
    invoke<void>("export_pptx", { run, id, dest, options }),
  /**
   * Saves the exported slides as `slide-NN.png` (or `.jpg`) in `dir` (see `createImageExportDir`),
   * numbered from 1 over them; resolves to how many it saved.
   */
  exportImages: (run: string, id: string, dir: string, options: ImageExportOptions) =>
    invoke<number>("export_images", { run, id, dir, options }),
  /**
   * Records the deck to `dest` as an MP4, each exported slide on screen for the same time (longer
   * to fit its narration, with `options.narration`).
   */
  exportVideo: (run: string, id: string, dest: string, options: VideoOptions, slides: ExportSlides) =>
    invoke<void>("export_video", { run, id, dest, options, slides }),
  /**
   * Stops the export `run`, and no other; it then fails with EXPORT_CANCELLED. A run the backend
   * has not been given yet is remembered as cancelled, and fails so as soon as it starts.
   */
  cancelExport: (run: string) => invoke<void>("cancel_export", { run }),
  /**
   * Cancels every export this window started. Called once as the page loads: an export of the
   * page before it (the window was reloaded) has nobody left to follow or cancel it, and would
   * keep every other export waiting. The backend does the same when a window is closed.
   */
  abandonExports: () => invoke<void>("abandon_exports"),
  /** Creates a new folder named after the deck inside `parent`; returns its path. */
  createImageExportDir: (id: string, parent: string) => invoke<string>("create_image_export_dir", { id, parent }),
  /** Whether the deck is in a git repository, which takes git being installed. */
  deckInRepository: (id: string) => invoke<boolean>("deck_in_repository", { id }),
  /** How the deck differs from the last commit. */
  deckChanges: (id: string) => invoke<DeckChanges>("deck_changes", { id }),
  stageChange: (id: string, change: Change) => invoke<void>("stage_change", { id, change }),
  unstageChange: (id: string, change: Change) => invoke<void>("unstage_change", { id, change }),
  /** Puts a change back as it was committed, in the deck and the index. */
  restoreChange: (id: string, change: Change) => invoke<RailEdit>("restore_change", { id, change }),
  /** Puts the whole deck back as it was committed, as one change to undo. */
  restoreAllChanges: (id: string) => invoke<RailEdit>("restore_all_changes", { id }),
  /** Stages the whole deck and the changed files it refers to. */
  stageAll: (id: string) => invoke<void>("stage_all", { id }),
  /** Unstages everything in the deck's folder. */
  unstageAll: (id: string) => invoke<void>("unstage_all", { id }),
  /** Commits what is staged. */
  commitChanges: (id: string, message: string) => invoke<void>("commit_changes", { id, message }),
  /** Stages one of the files around the deck, by its path from the deck's folder. */
  stageFile: (id: string, path: string) => invoke<void>("stage_file", { id, path }),
  unstageFile: (id: string, path: string) => invoke<void>("unstage_file", { id, path }),
  /** Puts one of the files around the deck back as it was committed; fails for a new file, which stays. */
  discardFile: (id: string, path: string) => invoke<void>("discard_file", { id, path }),
  /** The local branches of the deck's repository, by name. */
  branches: (id: string) => invoke<Branch[]>("branches", { id }),
  /** Makes a branch where the repository is and goes to it, with everything not committed. */
  createBranch: (id: string, name: string) => invoke<void>("create_branch", { id, name }),
  /** Goes to a local branch; fails, in git's words, when changes not committed would be overwritten. */
  switchBranch: (id: string, name: string) => invoke<void>("switch_branch", { id, name }),
  /** The newest commits of the deck's repository (300 unless `limit` says), for the commit graph. */
  commitHistory: (id: string, limit?: number) => invoke<CommitGraph>("commit_history", { id, limit }),
  lintDeck: (id: string) => invoke<LintIssue[]>("lint_deck", { id }),
  /**
   * Screenshots `rect` of the window; returns an absolute session image path. Both are in CSS
   * pixels; the viewport size lets the backend work out the display's scale.
   */
  captureSketch: (
    id: string,
    rect: { x: number; y: number; width: number; height: number },
    viewport: { width: number; height: number },
  ) => invoke<string>("capture_sketch", { id, rect, viewport }),
  /**
   * Screenshots `rect` of the window like {@link captureSketch}, with what lies outside `outline`
   * (a polygon in fractions of `rect`) made transparent.
   */
  captureArea: (
    id: string,
    rect: { x: number; y: number; width: number; height: number },
    viewport: { width: number; height: number },
    outline: [number, number][],
  ) => invoke<string>("capture_area", { id, rect, viewport, outline }),
  sessionProvider: (id: string) => invoke<Provider | null>("session_provider", { id }),
  loadChat: (id: string) => invoke<unknown>("load_chat", { id }),
  saveChat: (id: string, chat: unknown) => invoke<void>("save_chat", { id, chat }),
  listChatThreads: (id: string) =>
    invoke<
      {
        id: string;
        title: string;
        createdAt: number | null;
        current: boolean;
        messageCount: number;
        association: string | null;
        /** The deck the conversation is about, when it is one that still exists. */
        deck: string | null;
      }[]
    >("list_chat_threads", { id }),
  selectChatThread: (id: string, thread: string) =>
    invoke<{ chat: unknown; provider: Provider | null }>("select_chat_thread", { id, thread }),
  resetChat: (id: string) => invoke<void>("reset_chat", { id }),
  /** Moves the folder's own chat to the deck open in this window, which it made. */
  moveChatToDeck: () => invoke<void>("move_chat_to_deck"),
  /** Starts a turn of chat `chat` (a deck's id, or the folder's path), the agent working in folder `workspace`. */
  sendMessage: (
    workspace: string,
    chat: string,
    prompt: string,
    selection: {
      provider: Provider;
      model: string;
      effort: string;
      contextWindow: string | null;
      permissionMode?: PermissionMode;
    },
    /** Summarize the conversation so far instead of sending `prompt`. */
    compact = false,
    /** The chat message the turn answers, and what the user wrote, for the decks' histories. */
    turn: { message: string; label: string } | null = null,
  ) => invoke<void>("send_message", { args: { workspace, chat, prompt, ...selection, compact, ...turn } }),
  /**
   * Takes chat `id`'s conversation back to before chat message `message` when its next turn
   * starts; that turn's prompt starts with `note` when the provider cannot do it.
   */
  rewindChat: (id: string, message: string, note: string) => invoke<void>("rewind_chat", { id, message, note }),
  /** The modes `provider` offers in workspace `id` (Codex: per its configuration). */
  permissionModes: (provider: Provider, id: string) => invoke<PermissionMode[]>("permission_modes", { provider, id }),
  setPermissionMode: (id: string, mode: PermissionMode) => invoke<void>("set_permission_mode", { id, mode }),
  respondApproval: (chat: string, id: string, decision: ApprovalDecision) =>
    invoke<void>("respond_approval", { chat, id, decision }),
  respondQuestion: (chat: string, id: string, reply: QuestionReply) =>
    invoke<void>("respond_question", { chat, id, reply }),
  interruptAgent: (id: string) => invoke<void>("interrupt_agent", { id }),
  /**
   * Sends `prompt` into the running turn, for chat message `message`; false when it did not
   * get in (the turn was ending), and it should run as the next turn instead.
   */
  steerAgent: (chat: string, prompt: string, message: string) =>
    invoke<boolean>("steer_agent", { chat, prompt, message }),
  agentRunning: (id: string) => invoke<boolean>("agent_running", { id }),
  listProviders: () => invoke<ProviderInfo[]>("list_providers"),
  /** The app's settings, as ~/.slopslides/settings.json has them. */
  getSettings: () => invoke<AppSettings>("get_settings"),
  /**
   * Changes what `patch` names in the app's settings and gives the settings as they are then;
   * every window is told (`settings-changed`). Rejects, saying why, what cannot be: the last
   * provider turned off, or one that is working in a chat.
   */
  updateSettings: (patch: SettingsPatch) => invoke<AppSettings>("update_settings", { patch }),
  /** The providers with a turn running right now, in any window. */
  busyProviders: () => invoke<Provider[]>("busy_providers"),
  /** What the agents need from the computer besides their CLIs: git, and an MCP config that parses. */
  checkEnvironment: () => invoke<EnvironmentCheck[]>("check_environment"),
  /** The user's templates first, then the built-in ones. */
  listTemplates: () => invoke<TemplateSummary[]>("list_templates"),
  /** Copies the template into the workspace's session for the agent; returns its absolute path. */
  stageTemplate: (id: string, template: string) => invoke<string>("stage_template", { id, template }),
  /** Gives a deck without slides the template's styles. */
  applyTemplate: (id: string, template: string) => invoke<Deck>("apply_template", { id, template }),
  /** Inserts a copy of the template's slide after `after` (or at the end). */
  addTemplateSlide: (id: string, template: string, slide: string, after: string | null) =>
    invoke<CreatedSlide>("add_template_slide", { id, template, slide, after }),
  /** Saves the deck as a user template with placeholder text in place of its content. */
  createTemplate: (id: string, name: string) => invoke<TemplateSummary>("create_template", { id, name }),
  voiceStatus: () => invoke<VoiceStatus>("voice_status"),
  /** Downloads the speech model to `~/.slopslides/models`, reporting `voice-download` events. */
  downloadVoiceModel: () => invoke<void>("download_voice_model"),
  /** Listens for the teleprompter, reporting recent words as `voice-heard` events; `cancelRecording` ends it. */
  followSpeech: () => invoke<void>("follow_speech"),
  /** Records the microphone, reporting its level as `voice-level` events. */
  startRecording: () => invoke<void>("start_recording"),
  /** Stops recording; resolves to what was said. */
  stopRecording: () => invoke<string>("stop_recording"),
  cancelRecording: () => invoke<void>("cancel_recording"),
  /**
   * Records the deck's narration from `slide` on: what is said is added to the slide on screen,
   * reporting `voice-level` and `narration-recorded` events (`narration-record-failed` when it
   * goes wrong). `narrationRecordingSlide` says when the slide changes.
   */
  startNarrationRecording: (id: string, slide: string, mode: NarrationRecordMode) =>
    invoke<void>("start_narration_recording", { id, slide, mode }),
  narrationRecordingSlide: (slide: string) => invoke<void>("narration_recording_slide", { slide }),
  /** Ends the narration recording; resolves once all of it is kept. */
  stopNarrationRecording: () => invoke<void>("stop_narration_recording"),
  /** Deletes a slide's recorded narration; resolves to every slide's audio. */
  deleteRecordedNarration: (id: string, slide: string) =>
    invoke<SlideAudio[]>("delete_recorded_narration", { id, slide }),
  speechStatus: () => invoke<SpeechStatus>("speech_status"),
  /** Each slide's narration audio, in slide order. */
  narrationAudio: (id: string) => invoke<SlideAudio[]>("narration_audio", { id }),
  /**
   * Says the narration of `slides` (all for null) that has no up-to-date audio, reporting
   * `narration-render` events; resolves to every slide's audio. Fails with NARRATION_CANCELLED
   * when cancelled.
   */
  renderNarration: (id: string, slides: string[] | null) => invoke<SlideAudio[]>("render_narration", { id, slides }),
  cancelNarration: () => invoke<void>("cancel_narration"),
  /**
   * Has the speech-to-text model hear the up-to-date audio of `slides` (all for null) again, to
   * know when each word is said, reporting `narration-timing` events; resolves to every slide's audio.
   */
  timeNarration: (id: string, slides: string[] | null) => invoke<SlideAudio[]>("time_narration", { id, slides }),
  /** When each word of a slide's narration audio is said; null until `timeNarration` heard it. */
  narrationWords: (id: string, slide: string) => invoke<NarrationWord[] | null>("narration_words", { id, slide }),
  /** A slide's narration audio, as WAV bytes. */
  narrationWav: (id: string, slide: string) => invoke<ArrayBuffer>("narration_wav", { id, slide }),
  /** How loud a slide's narration audio is along its length, 0 to 1, for drawing its waveform. */
  narrationPeaks: (id: string, slide: string) => invoke<number[]>("narration_peaks", { id, slide }),
  setNarrationVoice: (id: string, voice: string) => invoke<Deck>("set_narration_voice", { id, voice }),
  /** Sets who says the deck's narration; a voice the provider does not have becomes its default. */
  setNarrationProvider: (id: string, provider: string) => invoke<Deck>("set_narration_provider", { id, provider }),
  /** Saves a hosted provider's API key in `~/.slopslides`, or forgets it for null. */
  setSpeechKey: (provider: string, key: string | null) => invoke<SpeechStatus>("set_speech_key", { provider, key }),
  /** Every voice the provider's account can use (ElevenLabs: the account's own too). */
  speechVoices: (provider: string) => invoke<NarrationVoice[]>("speech_voices", { provider }),
  setNarrationLanguage: (id: string, language: string) => invoke<Deck>("set_narration_language", { id, language }),
};

export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
