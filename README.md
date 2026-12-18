# SlopSlides

A desktop slide editor you drive by chatting. Describe a presentation, and an agent writes
the slides. Keep talking to it to restyle, rewrite, split, or add slides while you watch them
change. You can also edit the slides directly, mark them up for review, compare them with the
last Git commit, present them, narrate them, and export them as HTML, PDF, PowerPoint, PNG
images or video. A deck is a plain folder: one `deck.html` and its images.

![The SlopSlides window: the slide list on the left, the current slide in the middle and the chat with the agent on the right](docs/media/hero.png)

## Get it

Installers for macOS (Apple Silicon), Windows and Linux are on the
[Releases](https://github.com/MatthiasRieck/slop-slides/releases/latest) page. You also need
an agent CLI installed and signed in: Claude Code, OpenAI Codex or GitHub Copilot (see
[Requirements](#requirements)). To build from source, see [Development](#development).

## Feature tour

The app has three modes: View shows the slides and takes review marks and comments, Edit
changes the deck, and Git compares it with the last commit. Click a clip to open a sharper
MP4 of it.

### Chat with the agent

Every deck has a chat of its own. The agent knows which slide you are on, and you can attach
images and other files. By default it asks before it runs shell commands or touches files
outside the folder (see [Permissions](#permissions)). What it changes is undone with ⌘Z like
any other change, and a locked slide can be changed by neither you nor the agent.

<a href="docs/media/chat-turn.mp4"><img src="docs/media/chat-turn.gif" alt="A request is typed in the chat, the agent works through its steps, and the headline of the slide changes"></a>

### Edit directly

In Edit, click an element to select it, drag it (or use the arrow keys) to move it, and
double-click it to edit its text. The ribbon above the slide groups its tools in sections
(Insert, Text, Paragraph, Style, Slide, Arrange), which collapse to an icon that opens them
when the window gets narrow. After you move things around, **Tidy layout** sends the agent a
screenshot so it rebuilds the slide's layout around where you put them.

<a href="docs/media/edit-direct.mp4"><img src="docs/media/edit-direct.gif" alt="A quote is dragged up, retyped in place and given another text color from the ribbon"></a>

![Edit mode with a heading selected and the Arrange section of the ribbon open](docs/media/edit-ribbon.png)

A right-click on an element has its actions: cut, copy and paste, its stacking order, copying
its style, locking it, and asking the agent about it. The menu shows only what applies.

![The right-click menu of a selected heading](docs/media/context-menu.png)

### Styles and layouts

Decks can follow a template, a deck of example layouts in one style, with its own entrance
animation. Twelve come with the app, from neutral corporate and consulting to editorial, a
dark keynote and an investor pitch, each with the same 22 layouts: title, section, agenda,
summary, one, two and three columns, image layouts, a statement, big numbers, a bar, line and
donut chart, a table, a comparison, a timeline, a process, a 2×2 matrix, quote, team and
closing. Add your own as folders in `~/.slopslides/templates/<name>/deck.html`. Pick a style when
creating a deck or in the deck's settings, where **Save deck as template** is too.

### Custom instructions

Tell the agent once what it should always keep to. **Settings › General › Custom
instructions** hold for every deck (your language, tone, brand, do's and don'ts);
**Deck settings › Instructions for the agent** hold for one deck, on top of those, and win
where the two disagree. A deck's instructions are kept in its file, so a template saved from
it brings them to every deck made from it. Both apply from the next message on.

<a href="docs/media/styles-tour.mp4"><img src="docs/media/styles-tour.gif" alt="A scroll through the built-in styles in the deck's settings"></a>

[All twelve styles in one picture](docs/media/style-gallery.png)

The slide list's `+` shows a blank slide and every layout of the deck's style as thumbnails
and adds the one you click; **Layout** below the slide asks the agent to rebuild the current
slide on a layout.

![The New slide popover with a blank slide and the layouts of the deck's style](docs/media/new-slide-layouts.png)

### Present

Present starts a full-screen slideshow from the selected slide (⌘↵ / Ctrl+Enter) or, from the
menu beside the button, from the beginning. Entrance animations and slide fades play, and so
do hero morphs, where an element moves and changes size from one slide to the next.

<a href="docs/media/present-show.mp4"><img src="docs/media/present-show.gif" alt="The show starts from the Present menu and steps through four slides, each with its entrance animation"></a>

<a href="docs/media/present-morph.mp4"><img src="docs/media/present-morph.gif" alt="An image moves and grows from one slide to the next as a hero morph"></a>

One bar at the bottom holds the tools (`L` laser, `P` pen, `H` highlighter, `E` eraser),
previous and next around the slide's number, Play, the presenter view and **End show**. It
comes up only when the pointer moves near the bottom of the show.

![A slide in the show with a pen circle, a highlighter stroke and a laser trail, and the tool bar at the bottom](docs/media/present-tools.png)

The presenter view (`N`) shows the time since the show started, the time on the slide, the
time of day, the notes at a size you pick and the next slide. Its teleprompter listens to you
and follows you through the slide's narration or notes, and two more buttons record the
narration while you talk through the deck. With several screens attached, a picker chooses
where the slides and the presenter view go.

![The show with the presenter view beside it: timers, the slide's notes and the next slide](docs/media/presenter-view.png)

### Export and PowerPoint

Export (⌘E) opens a dialog that saves the deck as one self-contained HTML file that plays in
any browser, a PDF, PNG or JPEG images (one per slide, at up to three times the slide size in
pixels; rendered in that detail on macOS, scaled up on Windows and Linux), a PowerPoint file of
native, editable shapes and text or with every slide as one picture, or a video. Each format
has its own options, and all of them share one choice of slides: **Slides** under the formats
shows the deck as thumbnails to pick from, with all, none, the current slide, the selected ones
or a range such as `1-3, 5, 8-` as shortcuts. Every slide that is not hidden is chosen to begin
with; a hidden slide that is chosen is exported as a showing slide. Comments and review marks
are never in an exported HTML file. While an export runs, the dialog shows its progress, the
time elapsed and the time left, and can be hidden or cancelled, which leaves no files behind. **Import PowerPoint…** turns a `.pptx` into a new deck.

![The export dialog showing the deck's twelve slides as thumbnails, nine of them chosen, one of those marked Hidden](docs/media/export-slides.png)

<table>
<tr>
<td width="50%"><img src="docs/media/export-options.png" alt="The export dialog on Video: timing, animations, narration, resolution and quality, with Slides under the list of formats"><br><b>Options per format.</b> The formats on the left, the options of the one picked beside them, and under the formats the slides that every format exports.</td>
<td width="50%"><img src="docs/media/export-progress.png" alt="A video export at 42 percent: the file and the deck, the time elapsed and the time left, with Hide and Cancel export"><br><b>Progress.</b> What the export is doing, how far it is, and how long it still takes. Hide lets it go on in the background.</td>
</tr>
</table>

A video export saves an MP4 (AV1; the slide size or 720p to 4K, 24, 30 or 60 fps, in draft,
standard or high quality; drawn in that detail on macOS, scaled up from what the screen shows
on Windows and Linux). Animations play as they do when presenting, or each slide can be a
still of its final frame. With **Speak narration**, each slide's narration is said over it.

### Review with marks and comments

In View, nothing in the deck changes except its review marks and comments. The ribbon has a
pen, a highlighter and an eraser for marking up the slide, and the comment tool: click an
element (or the slide) and write what should change. Comments show as numbered pins that
follow their element, and thumbnails show how many comments a slide has. Marks and comments
are saved in the deck file.

![A slide with a pen mark, a highlighter mark, two comment pins and a comment being written](docs/media/comments.png)

**Comments** in the ribbon lists every comment of the deck by slide: press one to go to it,
or send them all to the agent.

<img src="docs/media/comments-list.png" width="640" alt="The Comments list with five comments on three slides and the Send to agent button">

### See what changed with Git

For a deck in a git repository, the Git tab shows what changed since the last commit. The
slide list marks each slide with an icon in a corner of its thumbnail: added, modified,
removed or moved. Click a modified slide to compare its two versions: **Split** shows both,
**Before** and **After** one of them. Under each changed slide, **Stage** adds that change to
the next commit, and a second button puts it back as it was committed. The box above the list
commits what is staged, or with nothing staged everything.

![The Git tab with the commit box and the changed slides on the left and a modified slide in the split view](docs/media/git-compare.png)

In the split view, drag across the slide to move the divider and drag its round handle to
rotate it.

<a href="docs/media/git-split.mp4"><img src="docs/media/git-split.gif" alt="The divider of the split view is dragged across the title slide and then rotated"></a>

### Narration and timeline

The sidebar's Narration tab holds what is said over each slide. It is spoken by a hosted
text-to-speech service, OpenAI (the default) or ElevenLabs, with your own API key, in the
voice and one of ten languages chosen per deck. The tab shows the slide's audio as a waveform
above its text, with each word where it is said once the words are synced to the audio. The
timeline under the slide shows the slides above the audio; in Edit, drag the end of a slide
to change how long it shows, or drag a narration to move it.

<a href="docs/media/timeline-play.mp4"><img src="docs/media/timeline-play.gif" alt="The timeline under the slide, with the slides above their narration audio, and the Narration tab in the sidebar; it plays, and the words appear on the slide as they are said"></a>

### And more

<table>
<tr>
<td width="50%"><img src="docs/media/find.png" alt="A search for stations: the slide list shows the four slides that contain it and the match is highlighted on the slide"><br><b>Find and replace.</b> ⌘F searches the text of all slides and their notes as you type; in Edit, the button next to it replaces the matches.</td>
<td width="50%"><img src="docs/media/deck-settings.png" alt="Deck settings with the title, the slide size and the first styles"><br><b>Slide size.</b> Landscape, portrait or square, a width and height in px, in or cm, or a common size (16:9, 4:3, 4:5, 9:16, A4, US Letter).</td>
</tr>
<tr>
<td><img src="docs/media/html-view.png" alt="The HTML tab beside the slide, with the lines of the current slide highlighted"><br><b>The deck's HTML.</b> <code>deck.html</code> holds the whole presentation, and the sidebar's <code>+</code> opens it in a tab, like Notes and Narration.</td>
<td><img src="docs/media/keyboard-shortcuts.png" alt="Settings on the Keyboard shortcuts section, with the filter box and the General shortcuts"><br><b>Keyboard shortcuts.</b> <code>?</code> lists every shortcut by where it works, with a box that filters the list by keys or by what they do.</td>
</tr>
<tr>
<td><img src="docs/media/start-screen.png" alt="The start screen: the New deck form, the Open buttons, Recent decks and Recent folders"><br><b>Start screen.</b> Starts a deck in the library (<code>~/Documents/SlopSlides</code>) or any other folder, opens a folder or a deck, also one opened before, or imports a PowerPoint file.</td>
<td><img src="docs/media/files-tab.png" alt="The Files tab with a folder of three decks and an image open as a preview"><br><b>Files.</b> The Files tab of the sidebar is the folder as a tree. A click on a file previews it in the place of the slide: Markdown, tables, code, images, PDFs, sound and video.</td>
</tr>
<tr>
<td><img src="docs/media/hero-dark.png" alt="The SlopSlides window in dark appearance"><br><b>Light and dark.</b> The app follows the system's appearance, unless Settings › General › Appearance says Light or Dark.</td>
<td></td>
</tr>
</table>

- **Undo:** ⌘Z / Ctrl+Z undoes in the deck's one history, whatever made the change.
- **Locked slides:** a locked slide can be changed by neither you nor the agent; if the agent
  changes it anyway, the app puts it back after the turn.
- **Sections:** group slides under a heading in the slide list (never in the presentation).
- **Slide list:** drag to reorder; hover to lock, hide, duplicate or delete; copy and paste
  slides, also into another window.
- **Windows:** File › New Window (⌘N) opens another window with a folder and a deck of its
  own, and the agent can work on both decks at once.
- **Terminal:** ⌘J / Ctrl+J opens your own shell under the slides, in the deck's folder. Open as
  many as you like in tabs; they all run at once, so agent CLIs, a dev server and `git` can work
  side by side.
- **Paste from other apps:** ⌘V also pastes images and text copied in other apps, like a
  browser.
- **Text:** fonts, sizes, lists, links to web pages, email addresses or other slides, and
  text boxes that shrink their text or grow to fit.
- **Crop:** double-click an image to crop it: drag the frame's handles, move and zoom the
  picture under it, or pick proportions. The file stays whole, so a crop can always be changed.
- **Lines and arrows:** drag an end to move it, and drag the small handle on the line to add
  a point that curves it.
- **Ask the agent for a table, a chart or an icon** from Insert: the chat gets the start of
  the request, with the slide, for you to finish.
- **Dictation:** the microphone button in the chat transcribes what you say on your computer
  with [Whisper](https://github.com/ggml-org/whisper.cpp).
- **Notes and narration in Markdown,** with a preview in their panels.
- **Past chats:** lists the chats of every deck in the folder.
- **Reduced motion:** the app follows the system's request for it.

The full reference, with every key and every detail, is in
[docs/features.md](docs/features.md).

Built with Tauri 2 (Rust) and React. It runs on macOS, Windows, and Linux.

## Requirements

- An installed, signed-in agent CLI: [Claude Code](https://claude.com/claude-code),
  [OpenAI Codex](https://developers.openai.com/codex/cli), or GitHub Copilot. Select its
  model in the chat composer. To use a binary outside your PATH, set
  `SLOPSLIDE_CLAUDE_PATH`, `SLOPSLIDE_CODEX_PATH`, or `SLOPSLIDE_COPILOT_PATH`.
- For development: Node 22+, pnpm, Rust (stable), CMake (to build whisper.cpp and libopus),
  and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS; on
  Linux also `libasound2-dev` for the microphone.

## Development

On **Windows x64**, install the [Windows prerequisites](docs/windows-build.md)
once, then use PowerShell from the checkout:

```powershell
./start.ps1                 # set up native dependencies, then start dev mode
./start.ps1 -Mode release   # build and launch an optimized executable
./start.ps1 -Mode build     # build Windows installers
```

The launcher detects Visual Studio/LLVM/CMake and Rust;
`-Mode browser` previews the UI without native tools. Setup runs in the current
process and does not install system tools or change your permanent PATH.

On **macOS/Linux**, or in an already configured build environment:

```sh
pnpm install
pnpm app:dev        # desktop app with hot reload
pnpm app:build      # installers for the current OS → src-tauri/target/release/bundle
```

`pnpm dev` alone serves the UI at http://localhost:1420 in a plain browser, with mocked IPC
and read-only access to your deck library (`dev/browserPreview.ts`). This is handy for
UI work. Chat and editing need the desktop app.

Run `./check.sh` for Biome linting/formatting, typechecking, frontend tests/build, Rust
formatting, clippy, Rust tests, and dependency audits (`pnpm audit`, `cargo audit`); run
`./check.sh --fix` to format and autofix first. Every tool comes from `package.json` or
`src-tauri/Cargo.toml`, except `cargo-audit`, which the script installs on first run. CI runs this same script on macOS, Linux, and Windows, including approval
routing and cancellation tests against a mock Codex app-server built into the Rust test
binary. The full chat approval flow is tested through events, the store, UI, IPC
responses, and transcript persistence.

Biome enables the recommended accessibility rules and `noNoninteractiveElementInteractions`.
`noAutofocus` is disabled because desktop dialogs, rename fields, and model pickers
intentionally focus their input when opened. Scoped suppressions explain supplemental
mouse shortcuts, the input resize handle, and iframe load handlers.

The Rust tests also validate every request and approval response we send to Codex against
protocol schemas pinned from Codex **0.147.0** (the tested baseline) in
`fixtures/codex-schemas/`. This catches protocol drift, including changes to MCP approval
shapes, without an account, credentials, or model inference. To check a newer Codex
release, run `scripts/update-codex-schemas.sh <version>` and then `./check.sh`. Live
behavior tests below remain opt-in; schema validation cannot detect every behavioral
change in an external CLI.

The row under the slide shows whether the open deck file passes the HTML lint. When it does not,
it says how many problems there are; clicking that lists them all, with **Ask the agent to fix**,
which puts fix instructions into the chat composer (the agent then fixes the issues and
re-checks with its `lint_deck` tool), and **Check again**. A check that could not run says so
and is tried again with a click.

## Permissions

The composer shows a permissions picker for every agent. Each agent remembers its own mode:

- **Ask for approval** (default): the agent reads and edits files in the workspace, fetches
  web pages, and uses SlopSlides' own tools (`lint_deck`, `open_file`, `render_slide`, `ask_user`) without
  asking.
  Shell commands, files outside the workspace, and other tools ask first. (Codex runs
  commands inside its workspace sandbox and asks for anything beyond it.)
- **Approve for me** (Codex only): the same workspace boundary, with Codex's automatic
  reviewer handling eligible approval requests. Automatic reviews can consume additional
  subscription usage.
- **Full access**: no sandbox or approval prompts. Selecting it requires confirmation.
- **Custom** (Codex only): use the current Codex configuration, including sandbox, approval
  policy, and reviewer.

SlopSlides' own MCP tools never ask in any mode. The selection is remembered locally and
can change while the agent works: Claude Code and GitHub Copilot apply it to the requests that
follow, and switching to Full access also allows the requests waiting in chat. Codex fixes its
sandbox and approval policy when a turn starts, so it applies a change from the next message.
It is reapplied when resuming a conversation and never modifies
the agent's own configuration (`~/.codex/config.toml`, Claude Code settings). Codex modes
unavailable in the installed CLI or disallowed by managed requirements are omitted; Codex
remains responsible for enforcing the effective policy.

Requests appear in chat with the command, proposed file changes, network destination, or
requested permissions; scrolled away from one, the button that jumps down says **Approval
needed**. Choose **Allow once** or **Deny**, or **Stop** to end the turn; **Allow for session** is
shown when the agent offers it (Claude Code's session rules are kept for the session only,
never saved to settings). Codex's additional permission grants are limited to the current
turn. Automatic reviews show their status and rationale. Requests close when their turn ends.
Leaving a deck stops its active turn and saves the interrupted transcript, so an approval
cannot remain waiting in a hidden deck.
Codex MCP tool approval confirmations use the same cards. Structured input forms, URL
authentication, and device verification are not supported yet and receive an explicit error
instead of being automatically approved.

Codex chat uses `codex app-server` with your existing CLI login. ChatGPT sign-in uses your
subscription; API-key sign-in uses API billing. Update an older CLI with `codex update` if
permission discovery fails. Claude and Copilot retain their existing permission behavior.

Checks include an offline mock app-server. An optional live test makes two tiny inference
requests, verifies streaming and resume, and requests no file changes:

```sh
cargo test --manifest-path src-tauri/Cargo.toml real_codex_smoke_test -- --ignored
```

To inspect the installed server's effective permission presets without model inference:

```sh
cargo test --manifest-path src-tauri/Cargo.toml real_codex_permission_modes_test -- --ignored
```

The live MCP regression test approves only `slopslide/lint_deck` on a temporary deck
and makes one model request:

```sh
cargo build --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml real_codex_lint_approval_test -- --ignored
```

## Releases

Push a tag such as `v0.1.0`. `.github/workflows/release.yml` then builds macOS (Apple
Silicon), Windows (MSI/NSIS), and Linux (AppImage/deb/rpm) installers into a
draft GitHub release. Code signing and notarization secrets are listed in the workflow.

To build a signed and notarized macOS app and DMG locally, copy
`scripts/signing.env.example` to `.signing.env` (git-ignored), fill in your certificate and
notarization credentials, then run `scripts/build-signed.sh` (`--no-notarize` to only sign,
`--check` to validate the settings without building). Signing uses the hardened runtime with `src-tauri/Entitlements.plist`, which grants
the microphone for dictation.

## How it works

```
src/                    React UI (Zustand store, Tailwind)
src-tauri/src/
  deck.rs               deck folders: load/normalize, slide operations, export
  history.rs            each deck's undo history: whole-file versions of every change
                        (edits, rail, review, narration, code view, agent, other apps)
  rewind.rs             takes an agent's conversation back to before a message
  sessions.rs           chat sessions in `~/.slopslides/sessions`, each tied to one deck (or folder)
  html.rs               finds the slide <section>s in deck.html and rewrites them;
                        installs the player runtime (assets/runtime.{css,js})
  size.rs               the deck's slide size (`slopslide-size` meta) and the stage CSS for it
  templates.rs          built-in and user templates (`~/.slopslides/templates`): listing,
                        new decks in a template's style, saving a deck as a template
  comments.rs           the user's comments on slide elements, in a managed block in deck.html
  find.rs               find and replace in the text on a deck's slides (never markup)
  lint.rs               HTML lint for deck.html: well-formed markup plus the deck format
                        rules; shown as the status button in the row under the slide
  mcp.rs                stdio MCP server (`slopslides --lint-mcp [workspace] [session]`) exposing the
                        linter to the agent as its `lint_deck` tool, and `render_slide`
  render.rs             renders slides in a hidden window for `render_slide`, answering
                        the MCP server through the session folder
  questions.rs          the agent's questions to the user (`ask_user`), from the MCP server to the
                        chat and back through the session folder
  agent.rs              manages turns; normalizes provider events for the UI
  extensions.rs         the user's MCP servers, skills, plugins, AGENTS.md and custom
                        instructions, passed to every provider (see below)
  codex.rs              Codex app-server transport, permissions, and approval responses
  protocol.rs           `slop://` scheme serving deck files to the slide iframes;
                        adds the slide editor (assets/editor/) for edit mode
  video.rs              MP4 export: plays the deck frame by frame in a hidden window
                        (assets/video.js, with the deck's scripts on the video's clock:
                        assets/video-clock.js) and encodes it as AV1 with rav1e
  mp4.rs                the MP4 file video.rs writes: one AV1 track, held frames stored
                        once, and an Opus track for narration
  narration/            spoken narration: each deck's audio (`narration/` next to it) and
                        when it is out of date; cloud.rs has OpenAI or ElevenLabs say it
  watcher.rs            file watcher → `deck-changed` events, so edits stream into the UI
src-tauri/prompts/      the agent's system prompt and design references, compiled into the
                        app and injected into every session
src-tauri/templates/    the built-in templates, one deck.html each (served with the runtime)
```

Each deck is a plain folder, `~/Documents/SlopSlides/<deck>/` unless another location is chosen:

```
deck.html        the whole presentation: <section class="slide" id="…"> per slide,
                 optional <div class="deck-section" data-title="…"> markers between them
                 that start a section, shared styles, the embedded player runtime, and
                 optionally <meta name="slopslide-template" content="…"> naming its template
                 and <meta name="slopslide-instructions" content="…"> with the deck's
                 instructions for the agent
assets/          attached images and media (inlined on export)
```

Nothing else, so a deck folder can be shared or committed as it is. The app keeps
everything else in `~/.slopslides/`:

```
templates/<name>/          user templates
history/<key>/             one deck's undo history: journal.json and each version
                           of its HTML (assets are not kept), the newest 100
sessions/<session id>/     one chat about a deck, or about a folder: meta.json (the
                           deck file or the folder), chat.json, each provider's session id,
                           rewind.json, sketches/, templates staged for the agent,
                           and Claude Code's generated system-prompt.md, mcp.json
                           and claude-plugins/
recent-workspaces.json     the folders opened last, for the start screen
recent-decks.json          the decks opened last, each with the folder it was open in
settings.json              the app's settings, your custom instructions among them
mcp.json                   your MCP servers, for every agent (see Extensions)
skills/<name>/SKILL.md     your skills
plugins/<name>/            your plugins
AGENTS.md                  your instructions, appended to the system prompt
```

A deck's newest session is its current chat (a folder's, the chat with no deck open); New chat
starts another and keeps the old one. The session's Claude Code files are rewritten by the app when
they change.

### Extensions

Every agent gets the same MCP servers, skills, plugins and instructions, from
`~/.slopslides` and from the workspace:

| | `~/.slopslides` | workspace |
|---|---|---|
| MCP servers | `mcp.json` | `.mcp.json` |
| skills | `skills/<name>/SKILL.md` | `.agents/skills/<name>/SKILL.md` |
| plugins | `plugins/<name>/` | `.agents/plugins/<name>/` |
| instructions | `AGENTS.md` | `AGENTS.md` |

MCP files use Claude Code's `.mcp.json` format (`{"mcpServers": {"name": {"command": …}}}`
or `{"url": …, "headers": …}`); the workspace's servers win over yours of the same name, and
`slopslide` is reserved for the app. Plugins use the Claude Code plugin layout
(`.claude-plugin/plugin.json`, `skills/`, `agents/`, `hooks/`, `.mcp.json`). Each agent gets
them its own way:

| | Claude Code | Codex | Copilot |
|---|---|---|---|
| MCP servers | session `mcp.json`, with plugins' servers | `-c mcp_servers.<name>=…` | `mcpServers` |
| skills | a generated `slopslides` plugin | `skills/extraRoots/set` (finds `.agents/skills` itself) | `skillDirectories` |
| plugins | `--plugin-dir` | skills and MCP servers only | `pluginDirectories` |
| instructions | appended to the system prompt | `developerInstructions` | `systemMessage` |

The instructions are, in this order, after the app's own: the custom instructions of the
settings, `~/.slopslides/AGENTS.md`, and the instructions of the deck the chat is about (its
`slopslide-instructions` meta). They are read anew for every message. Every agent reads the
workspace's `AGENTS.md` itself. MCP tools other than the app's ask
for approval as the permission mode says; loading a skill never asks. The agents' own setup
(`~/.claude`, `~/.codex`, `~/.copilot`) is mostly left out: Copilot loads none of it,
Claude Code none of its MCP servers, but Claude Code and Codex still load their own skills
and plugins, and Codex its MCP servers.

`deck.html` already plays standalone in a browser. The editor renders individual slides of
it in sandboxed iframes (`deck.html?embed&slide=<id>`), so the thumbnails, stage, and
exported file all use the same player.

Every change to a deck goes into its undo history, whatever made it: one entry per edit
gesture, rail change, find and replace, code view save, setting, and agent turn (each deck
the turn changed gets one entry, labeled with the message); typing notes or narration and
drawing review marks close together make one entry. A change made in another app is noticed
the next time the app looks (opening the deck, a reload, before an undo) and becomes an
"Outside change" entry. ⌘Z / ⇧⌘Z and the top bar's buttons step through it, in any mode,
except while the agent works; a new change drops what could be redone. Undoing an agent
turn asks whether the chat goes back too: the message returns to the composer, and the
provider's conversation is cut back when the next turn starts (Claude Code resumes with
`--resume-session-at`, Codex reverts the thread, Copilot truncates its history), or, where
it cannot be, the next prompt says what was undone. Keeping the chat marks the message and
tells the agent with the next one.
The turn of a deck's chat answers for that deck alone (its locked slides, its history entry):
the chats of other decks in the folder may be at work beside it. The turn of a folder's own
chat answers for every deck in the folder, so it does not run beside theirs. Its safety scan
skips dot folders and is bounded to 10,000 entries and 64 MiB of HTML;
turns refuse to start if those limits are exceeded. Chats saved for a folder before decks had
their own stay the folder's, and are listed under Past chats.

Claude receives file tools (Read/Write/Edit/Glob/Grep plus web search/fetch), skills, the
app's `lint_deck`, `open_file`, `render_slide` and `ask_user` tools and the MCP servers from Extensions. Codex uses its
configured tools and MCP servers, plus `lint_deck`, `open_file`, `render_slide`, `ask_user` and the extensions, under the
selected permission mode. Copilot uses its
workspace-scoped read/write permission handler. You can also edit `deck.html` by hand in any
editor; the app picks up the changes.

The design guidance in the agent's prompt draws on
[frontend-slides](https://github.com/zarazhangrui/frontend-slides) (MIT). See
`src-tauri/prompts/THIRD_PARTY_NOTICES.md`.

## License

[MIT](LICENSE) © 2026 Matthias Rieck. Third-party notices are in
`src-tauri/prompts/THIRD_PARTY_NOTICES.md`.
