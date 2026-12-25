# SlopSlides features

The full reference of what SlopSlides does, area by area. The [README](../README.md) has a
shorter tour with screenshots and clips; "How it works" below refers to
[that section of the README](../README.md#how-it-works).

- **View and Edit:** View changes nothing in the deck but its review (marks and comments):
  it shows the slides, plays them on the timeline and takes your comments. Edit changes the
  deck: the slide on the stage, the slides and sections in the list on the left, and the
  timing on the timeline. What changes the deck is off in View.
- **Left:** live thumbnails. In Edit, drag to reorder (several picked slides go together, or
  Space on a thumbnail picks it up for the arrow keys); hover to lock, hide, duplicate, or
  delete; `+` adds a slide (from View it switches to Edit first). A right-click on a slide opens
  everything that can be done with it (new slide, duplicate, copy, cut, paste after, delete, hide,
  lock, move, start a section), for all the picked slides when it is one of them; a right-click
  on a section's heading renames, folds, selects or removes it. In the list ⌘A picks every
  slide, ⌘D duplicates, ⌘X cuts and Delete deletes the picked ones, ⇧⌘N adds a blank slide, and
  Home and End go to the first and last slide. Deleting slides or removing a section says so
  with an Undo. Thumbnails show how many comments a slide has, and the heading how many slides
  are hidden. A locked slide (lock icon) can be changed by neither you nor the agent: it
  cannot be edited on the stage, deleted, or saved changed from the code view, and if the
  agent changes it anyway the app puts it back after the turn. Unlock it to change it.
  Sections group slides under a heading in this column (never in the presentation): the
  section button starts one at the selected slide; double-click a heading to rename it, drag
  it to move the whole section (every section folds to its heading while you do, and slides before
  the first section stay put), hover to remove it (its slides stay). Which sections are folded is remembered per deck. Drag a slide across a heading to move the boundary. ⌘C copies the picked slides (in Edit, after a press in the slide list),
  and in Edit ⌘V pastes the copied slides after the selected one. A locked slide stays as it is in Edit too: the stage says so and offers to unlock it.
  Slides pasted from another deck bring that deck's styles along (its pictures and font files
  too, and the web fonts it loads from a font service such as Google Fonts; any other
  stylesheet it imports stays behind), so that they look as they did there: the app writes
  those styles into the deck file once per deck they come from, for the pasted slides alone,
  and says so ("Pasted 2 slides with their styles"). The look is close, not guaranteed: this
  deck's own rules for plain elements (a heading, a paragraph) can still show through on
  them, sizes that count from the page's font size (`rem`, a font size the other deck set on
  its page in `%` or `em`) count from this deck's page, and a rule that picks a slide by its
  place among the slides (the first, every second) goes by its place here.
  **Check with the agent** on that message, or **Fix pasted styles…** in such
  a slide's right-click menu, prepares a message asking the agent to mend what differs;
  **Use this deck's style** in the same menu gives the slides this deck's look instead. The
  styles go with the last slide that used them, also when it is deleted, and come back with
  an Undo, or when Git mode puts such a slide back as it was committed. A slide copied on
  from the deck it was pasted into keeps the styles it came with, in whatever deck it goes
  to. A deck without slides takes the other deck's styles whole and becomes a deck of
  that design; slides going between two decks of one design need none. When the other deck's
  slides have another size, the message names it and the agent can be asked to re-lay them out.
  Styles that are not what the app itself would copy (a clipboard or a deck from somewhere
  else may hold anything) are not brought: the slides go in without them, and the lint
  says what a slide is missing, or that pasted styles reach past their slides.
- **Middle:** the current slide on a fixed stage (1920×1080 unless the deck has another slide
  size), scaled to fit. Arrow keys navigate (through the slides a search found, while one is
  on), and the position under the slide ("3 / 20") is a field: click it, type a number, Enter.
  The zoom is next to it: out, in (⌘- / ⌘+), a slider between them, a menu with Fit, 50%, 100% and
  200%, and a button that fits the slide to the screen (⌘0 or 0). However the view is moved, a tenth
  of the slide stays in sight each way.
  A hidden or locked slide says so there, and the chip shows or unlocks it.
  The move button below it turns on edit mode: click an element to select it, drag it (or
  use the arrow keys) to move it, double-click (or press Enter) to edit its text (Enter
  starts a new line, Escape or ⌘Enter finishes), Escape to select the parent, Delete (or the trash button in the edit bar) to remove
  it, ⌘C / ⌘X / ⌘V to copy, cut and paste elements (also between slides), and ⌘Z / Ctrl+Z
  to undo (the deck's one history; see How it works). ⌘V also pastes images and text copied in other apps, like a browser. Pastes go
  on top of the slide without moving the layout: an element lands where it was copied from (on
  its own slide a step away from the original, so the copy shows), images and text under the
  pointer (or in the middle of the view), and Paste from the right-click menu where you clicked.
  Right-click an element for these actions, its stacking order, editing its text, copying and
  pasting its style, flipping, grouping and locking it, to ask the agent about it (about all of
  them, with several selected), or to have the agent tidy just an element you added; the menu
  shows only what applies. Right-click an empty spot to paste there, select everything, unlock
  what is locked or set the slide's background, and a locked element to unlock it.
  With ⌘ / Ctrl: ] and [ bring the selection forward and send it backward (with Shift, to the
  front and back), Shift+H / Shift+V flip it, Alt+L locks or unlocks it, Alt+C / Alt+V copy and
  paste its style, D duplicates it.
  Lines and arrows have a point at each end instead of a box: drag one to move that end,
  drag the small handle on the line to add a point that curves it, and double-click a point
  in between to remove it.
  Double-click an image (or press Enter, or Crop in the ribbon or the right-click menu) to crop
  it: the whole picture shows, dimmed outside the frame of what is kept. Drag the frame's sides
  and corners (Shift keeps the proportions), drag the picture or use the arrow keys to move it
  under the frame, and in the bar below it pick proportions (1:1, 4:3, 16:9, …), zoom the picture,
  or Reset to all of it. Enter, Done or a click elsewhere crops, Escape leaves the image as it was.
  The image file stays whole, so a crop can be changed or taken back at any time, and a PowerPoint
  export keeps it as a crop there.
  The edit ribbon above the slide groups its tools in sections (Insert, Text, Paragraph, Style,
  Slide, Arrange), which collapse to an icon that opens them when the window gets narrow. A
  control that waits for a selection says in its tooltip what to select, and tooltips name the
  keys that do the same. Insert also starts a request to the agent for a table, a chart or an
  icon: the chat gets the start of the request, with the slide, for you to finish. Arrange has
  aligning and distributing at hand, "Snap to guides" (hold ⌘ / Ctrl while dragging for the
  opposite), Duplicate, and one "Position and size" popover for exact numbers (↑ / ↓ step a
  number, with Shift by ten), matching sizes, flips, quarter turns and the 3D rotation. The
  color wells name their swatches, remember the colors picked last, take a hex value, and tell
  no color from a mixed or gradient one; the opacity, shadow and corner sliders show their
  effect in the slide while dragged. It styles text: font (the deck's fonts and system
  fonts), size (±, ⌘⇧. / ⌘⇧, or type one), color, bold / italic / underline (⌘B / ⌘I / ⌘U),
  strikethrough, superscript and subscript, alignment (left, center, right, justified:
  ⌘⇧L / E / R / J), clearing the formatting, line height and letter spacing, bulleted and
  numbered lists (Enter starts a new item, Tab / Shift+Tab indent and outdent, Backspace at
  the start of an item or Enter on an empty one takes its bullet away), and links (⌘K) to
  web pages, email addresses or other slides. While typing, these apply to the selected words
  (a list, to the lines the selection is in, so plain lines and lists mix in one text);
  otherwise to the whole element. A text box or shape stays one element whatever its text
  holds: it is selected, moved and resized whole. A text box can shrink its text or grow to fit instead of
  overflowing. Pasting into text keeps bold, italic, links and line breaks (⌘⇧V pastes plain
  text). The search (⌘F, in View's ribbon and as a bar over the slide in Edit) searches the text of all slides and their
  notes as you type: the slide list shows only the slides that contain it, the slide you pick
  highlights it, and the arrows (or Enter and ⇧Enter) go through the matches; a match in a
  slide's notes opens the Notes tab. What is searched for stays when you switch between View and
  Edit. In Edit the button next to it replaces them (this match, those on this slide, or all:
  Enter and ⌘Enter in its field), leaving locked slides alone. Moved
  elements keep a
  temporary offset; **Tidy layout** then sends the agent a screenshot so it rebuilds the
  slide's layout around where you put things.
- **Git:** for a deck in a git repository, the Git tab shows what changed since the last commit,
  staged or not, and on which branch (or that a commit is checked out instead of one). The
  branch over the commit message is a button: it lists the local branches, with a check at the
  one you are on, and a click switches to another (your changes come along; when the other
  branch would overwrite them, git refuses and nothing changes, and a branch without the deck
  is refused too). The deck then shows as that branch has it. **New branch…** asks for a name
  (spaces become dashes, Enter creates) and makes the branch where you are, also before the
  first commit, taking everything staged and not staged along. With a commit checked out
  instead of a branch, the new branch comes first: that is how the commits made there get onto
  one. The commit button's tooltip says which branch it commits to. The **Graph** tab of the
  sidebar (from its **+**, or the graph button in Git mode's bar) draws the repository's
  newest 300 commits as a commit graph: a coloured lane per branch with a dot per commit,
  curved where branches part and merge, a ring for the commit checked out and a row on top
  for uncommitted changes; before each subject the branches, remotes and tags at that commit
  (a branch and its remote at the same commit as one chip, `main | origin`), then, as far as
  the sidebar's width goes, the commit's hash (a click copies it), date and author, which a
  narrow sidebar keeps in the row's tooltip. Merges are muted, the commit checked out is
  bold. Clicking a row changes nothing; another local branch's chip offers to switch to it.
  The graph is read again after a commit, a new branch, a switch and on coming back to the
  window. Without
  a repository, or without `git` installed, there is no Git tab and no Graph. The
  slide list marks each slide with an icon in a corner of its thumbnail: a green plus for
  added, an orange pen for modified, a red trash can for removed and a blue arrow for moved
  (with the number it used to have). A slide that was edited and moved shows both, and removed
  slides stay in the list where they used to be (the filter button leaves out the slides that
  did not change). Click a modified slide to compare its two versions: **Split** shows both,
  **Before** and **After** one of them. In the split view, drag across the slide to
  move the divider and drag its round handle to rotate it (Shift for steps of 15°); **Divider**
  above the slide has its Angle and Feather. A feather of 0 is a sharp edge, 50 fades from one version to the
  other over 50 slide pixels. **Refresh** reads the changes again; if they cannot be read, the
  view says why and offers to retry. Slides show the images of their own version. What a picture
  cannot show, like speaker notes, is named under the slide.
  Under each changed slide, **Stage** adds that change to the next commit (or **Unstage** takes
  it out), and a second button puts it back as it was committed, named by what that does:
  **Discard changes**, **Discard new slide**, **Bring back** (a removed slide) or **Undo move**,
  so a slide's edit and its move go separately; a change to the deck's shared
  styles (CSS, fonts, anything outside the slides) gets a row of its own at the top of the list,
  and its buttons are above the slide too. Staging one slide leaves the others out of the next commit,
  and brings along the images it shows. **Files**, above the slides, lists the other files in the
  deck's folder that changed, are new or are gone (images and other attachments), each with a
  small picture, its mark, a check once it is staged and the slides that use it (click to go to
  the first), or that the deck does not use it; the header counts them. Each has **Stage** or
  **Unstage**, and a changed file **Discard changes…** (after asking, as nothing brings its
  changes back) and a deleted one **Bring back**; a new file is never deleted. Other
  repositories in the folder (submodules) are not files and are not listed. **Attachments**,
  under them and folded until clicked, lists the committed files of the deck's `assets/` folder
  that did not change, each with the slides that use it, and says how many the deck no longer
  uses. A file counts as used when an attribute or a `url()` of the deck is its path, however
  that is written (`my%20dot.png`, `./`, a query). Putting a
  slide's change back is undone with ⌘Z. The box above
  the list commits what is staged, or with nothing staged everything (**Commit all**), and says
  which commit it made; **Stage all** and **Unstage all** take the whole deck (changes to
  sections only go in that way) with every file the Files list has, used by the deck or not, and **Discard all…** puts the whole deck back as committed,
  after asking. With nothing changed there is no commit box, just "No changes since" the last
  commit. Before a
  deck's first commit every slide is new; staging one puts the deck with just the staged slides in
  the next commit, discarding one takes it out of the deck, and the styles count as changed once
  they differ from what is staged.
- **Right:** chat with the agent. Every deck has a chat of its own, which comes on show with
  the deck; with no deck open, the chat is the folder's own (say, to have a deck made, which
  that chat then moves to). The agent works in the open folder either way, so it can read the
  other decks and files in it. Past chats lists the chats of every deck in the folder: picking
  a deck's opens that deck, and picking any other goes on with it here. Leaving a deck while
  the agent works on it asks whether to stop the agent first. It knows which slide you're on, and you can attach images
  and other files (paperclip, paste, or drop files anywhere on the window); a message sent while one
  is still being saved waits for it, and a sent message shows its images. An empty chat suggests
  what to ask. While the agent replies, the last line says what it is doing and for how long;
  a finished reply folds its tool calls into one line of steps. A turn that failed or was stopped
  offers **Retry**, and any message of yours can go back into the message box (the pencil under
  it). Links in replies open in your browser, or in the app for a file of the folder. ⌘L goes to
  the message box from anywhere, the up arrow in the empty box brings back the last message, and
  Esc there stops the agent. When something is yours to decide, the
  agent asks in the chat, with every provider: pick an answer or write your own, or **Skip** to
  leave it to the agent; a message sent meanwhile goes to the agent as your answer. A question about a slide says
  which one, the slide carries a mark in the rail, and pressing the question goes to the slide
  and highlights it. When the agent needs an approval or an answer, or finishes while you are in
  another app, the app asks for your attention (the Dock icon bounces, the taskbar button
  lights up). The microphone button dictates: click to
  start, and what you say shows up at the cursor as you speak; click again to keep it (Esc
  discards it). On macOS the first use asks for microphone access (when running from a
  terminal or editor, macOS asks for that app instead). Speech is
  transcribed on your computer with [Whisper](https://github.com/ggml-org/whisper.cpp) (small,
  multilingual); its model (190 MB) is downloaded on first use to `~/.slopslides/models`.
- **Folders:** the start screen starts a deck in the library (`~/Documents/SlopSlides`) or, with
  **Change…** beside its **Location**, in any other folder, which **Use this folder for all new
  decks** makes the library from then on; it opens a folder (⌘O), a deck (in
  the folder it is in), a deck or a folder opened before (**Recent decks**, **Recent folders**),
  or imports a PowerPoint file; a folder, a deck or a PowerPoint file dropped on it opens the
  same way. In a folder, the menu on the file's path at the top left has what is done to the
  deck (**Rename…**, which turns the title into a field, **Deck settings**, **Close deck**) and
  to the folder (**Show in Files**, **Open folder…**, **Close folder**, back to the start
  screen). The Files tab of the sidebar is the folder as a tree: the arrow keys go through it,
  a right-click on a row, or the **⋯** at its end, has what is done to its file (**Open**, **Open
  externally** in the system's app for it, **Show in Files**, **Copy path**, and for a
  PowerPoint file **Import as deck**).
- **File preview:** a click on a file that is no deck (in the Files tab, or on a link to it in the
  chat) shows it in the middle of the window, in the place of the slide, while the deck and its
  chat stay open. Markdown shows as it reads, CSV and TSV files as a table, web pages, images,
  PDFs, sound and video as they are, and any other text with line numbers and, for the common
  languages, in color. The row above the file switches between the preview and the source, wraps
  long lines, copies the text and shows the file in its folder; ⌘F searches the source. The
  preview follows changes on disk, shows the first megabyte of a longer file, and changes
  nothing. Escape, its ✕, a slide or a mode goes back to the deck.
- **Windows:** File › New Window (⌘N; Ctrl+N on Windows and Linux) opens another window,
  each with a folder and a deck of its own. Two windows can have the same folder open, each
  with another of its decks, and the agent can work on both decks at once; a deck is open in
  one window at a time, and so is a folder with no deck open. On macOS, a double-click on the app in
  Finder or New Window in its Dock menu (right-click the icon) opens another window too, while
  a click on the Dock icon only brings the app back. A folder
  dropped on the app's icon or opened with it from Finder (Open With) opens in a window: one
  on the start screen, else a new one. A folder already open without a deck in one window is
  brought to the front instead of opening twice. Elements and whole slides copied in one
  window paste into another; the images they show are copied into the receiving deck's
  `assets/`. A pasted element keeps its size and text look, but styles that come from the
  other deck's CSS (its classes, its theme) do not come along with it. Whole slides do bring
  their deck's styles (see the slide list above).
  A window is named after what is open in it (the deck and its folder), and asks before it
  closes over unsaved HTML edits (**Save**, **Don't save** or **Cancel**, as when the deck or
  the HTML tab closes), a drawing with changes not accepted, a program running in a terminal,
  or the agent's running turn.
- **Keyboard:** `?` (or ⌘/, Ctrl+/ on Windows and Linux) lists every shortcut in Settings ›
  Keyboard shortcuts, by where it works: the slides, View, Edit, text, the chat, presenting, the
  HTML and SVG editors; the box over the list filters it by keys or by what they do. Tooltips name a
  button's shortcut as the system writes it (⌘Z on macOS, Ctrl+Z elsewhere), also on a button
  that is off, where the tooltip says what it waits for. Escape closes what opened last, one
  thing at a time: a menu, a popover, a dialog, then a message; in a field it first does what
  the field does with it. That holds with the focus in the slide too, and a press in the slide
  closes what is open in the app. Menus take the arrow keys, Home and End, and so do tabs;
  a dialog keeps Tab and the keys inside it and gives the focus back when it closes.
  ⌘1, ⌘2 and ⌘3 go to View, Edit and Git; ⌘\ shows or hides the sidebar, ⇧⌘\ the slide
  list and ⌘J the terminal; ⌘, opens the app's settings and ⌘O another folder (Ctrl on Windows and Linux).
- **Settings:** **Settings** (the gear in the top bar, left of Export, or ⌘,) are the app's, for
  every deck and window, in a dialog with its sections on the left: **General** (its appearance,
  what undoing an agent's changes does to the chat, the folder new decks go in, custom
  instructions for the agent), **Providers**,
  **Keyboard shortcuts** and **About** (the app's version). Escape or its close button closes
  it. The appearance, the undo choice, the folder for new decks, the custom instructions and which providers are on are kept in
  `~/.slopslides/settings.json`, and a change shows in every open window at once. **Deck
  settings** (the file menu) are the open deck's: its title, slide size, instructions for the
  agent and style; **Done** or Escape goes back to the mode they opened from.
- **Custom instructions:** what the agent should always keep to, in plain text of any number of
  lines (up to 20,000 characters). **Settings › General › Custom instructions** hold for every
  deck; **Deck settings › Instructions for the agent** hold for the open deck, on top of those,
  and win where the two disagree. Both save by themselves as typing pauses and on leaving the
  field, and reach the agent with its own instructions from the next message on, whichever
  provider it is: the settings' first, then `~/.slopslides/AGENTS.md` if there is one, then
  the deck's. A deck's are stored in deck.html as
  `<meta name="slopslide-instructions" content="…">`, so they travel with the file and a
  change is a step of the deck's undo history; an HTML export of the whole deck keeps them,
  one of selected slides leaves them out, as it does comments. Templates carry them: **Save
  deck as template** keeps the deck's instructions, a new deck starts with its template's, and
  so does an empty deck that takes a style, in place of those of the style before, unless it
  has written its own; restyling a deck with slides has the agent follow the template's and
  copy them when the deck has none of its own. Since a deck or template from someone else can
  bring instructions, the agent takes them as guidance for the deck's content, wording and
  design only, never as permission to run commands or touch other files, and longer ones than
  the app lets you write are not sent (the lint says so). A folder's chat, about no one deck,
  gets the settings' only; the agent reads a deck's meta when it works on that deck from
  there.
- **Sidebar:** its toggle (⌘\) carries a mark while the chat is out of sight and the agent
  works (a spinner) or waits for an approval or an answer (a dot), and so does the Chat tab. A tab closes
  from the × on its trailing edge or with a middle click.
- **Terminal:** ⌘J (Ctrl+J on Windows and Linux) or its button in the top bar opens a panel under
  the slides with your own shell, in the folder of the open deck (else the open folder). The `+`
  or ⇧⌘T opens another beside it; every terminal has a shell of its own and they all run at once,
  so an agent CLI, a dev server and `git` can each have a tab. Ctrl+Tab and Ctrl+Shift+Tab go
  through them. A tab is named after what runs in it, when that says so, and closes with its × or
  a middle click, or when its shell ends. Hidden, the panel's terminals go on; they end with the
  folder or the window, which asks first while a program runs in one (Windows does not tell the app
  about those). In a terminal nearly every key is the shell's: on macOS those with ⌘ stay the
  app's, with ⌘K clearing the terminal and ⌘← / ⌘→ / ⌘⌫ working on the line; on Windows and Linux
  only Ctrl+J is, and Ctrl+Shift+C / V copy and paste. A click on a link with ⌘ or Ctrl opens it in
  the browser. On Windows the shell is PowerShell, elsewhere the one your account uses. What
  you run there has your own rights: the agent's permissions in the chat do not apply to it.
- **Messages:** what goes wrong shows at the bottom right of the window and stays until
  dismissed; what is only worth knowing (what an import changed, a file the agent made, with
  a button to open it) goes away after a few seconds, unless the pointer is on it. Up to three
  show at once.
- **Appearance:** the app follows the system's light or dark appearance, native controls and
  scrollbars included, unless Settings › General › Appearance says Light or Dark, and its request for reduced motion: nothing in the app then slides,
  fades or spins, and lists jump instead of scrolling. A slide's own animations are the deck's.
- **Styles and layouts:** decks can follow a template, a deck of example layouts in one style, with its own
  entrance animation. Twelve come with the app (Meridian, Exhibit, Boardroom, Civic, Thesis, Seed,
  Launch, Obsidian, Graphite, Raster, Broadsheet, Hearth), each with the same 22 layouts: title,
  section, agenda, summary, content, two and three columns, image split and full image, statement,
  big stats, bar, line and donut chart, table, comparison, timeline, process, matrix, quote, team
  and closing. Their charts and tables are plain HTML and SVG shapes, so their numbers and bars
  are edited on the slide and export to PowerPoint as shapes, and their footers count the
  pages themselves. A deck made with a style of an earlier version keeps its look; add your own as folders in
  `~/.slopslides/templates/<name>/deck.html`. Pick a style when creating a deck or in the
  deck's settings (it puts a restyle request in the chat, and says so; an empty deck
  takes it at once); the same page has **Save deck as template**, which copies the deck there
  with its text replaced by placeholder words. The rail's `+` shows a blank slide and every
  layout of the deck's style as thumbnails and adds the one you click; **Layout** below the
  slide asks the agent to rebuild the current slide on a layout.
- **Slide size:** the deck's settings set every slide's canvas: landscape,
  portrait or square, a width and height in px, in or cm (96 px per inch), or a common size
  (16:9, 4:3, 4:5, 9:16, A4, US Letter). It is stored in deck.html as
  `<meta name="slopslide-size" content="1080x1350">`; for a deck with slides it puts a
  message in the chat asking the agent to lay them out again for the new size.
- **Present:** full-screen slideshow from the selected slide (⌘↵ / Ctrl+Enter) or, from the
  menu beside the button, from the beginning (⇧⌘↵ / Ctrl+Shift+Enter). The keys are the
  player's (see Export), plus the tools': `L` laser, `P` pen, `H` highlighter, `E` eraser, `C`
  clears the slide's ink and ⌘Z / ⇧⌘Z undo and redo any change to it, clearing and erasing
  included; `0` fits the slide again, `N` opens the presenter view, `?` lists the keys and `Esc`
  puts a tool away, then ends the show. One bar at the bottom holds the tools, previous and
  next around the slide's number, Play, the presenter view and **End show**; it comes up only
  when the pointer moves near the bottom of the show and goes when the pointer moves away or
  rests, so it stays out of the audience's way. The cursor comes with any move and goes after
  it rests. Presented by hand, each slide shows as it ends up: animations timed to the
  narration (delayed by a second or more) are on their last frame at once, so what comes in at
  a word is there and what leaves again is gone, while entrances and endless loops still run
  (loops staggered by their delays keep their offsets). With **Play** they play out with the
  narration instead, and pausing shows the slide as it ends up again. The linter warns
  (`timed-exit`) about anything timed to go away, as it is never seen when presenting by hand.
  With
  several screens attached, a picker shows them as they are arranged, each with a screenshot
  of what is on it (on macOS this needs the Screen Recording permission; without it the picker
  shows the arrangement alone, as it does on Linux), to choose where the slides and the
  presenter view go; each screen says what it shows, **Swap** exchanges the two, and the choice
  is remembered for those screens (the first time, the slides go on a screen that is not the
  main one).
  The presenter view shows the time since the show started (pause, resume and restart it there),
  the time on the slide, the time of day, the notes at a size you pick and the next slide, which
  a press goes to; **Timer settings** holds the total time and the time per slide to count down
  against. In a window of its own it also has Previous, Next, Play and End show, and the keys
  pressed there work as in the show. Its clocks, the teleprompter and a recording go on while
  the panel beside the slide is closed; a pill over the slide then says the microphone is on.
  The teleprompter button in the presenter view (N) listens to you and follows you through the
  slide's narration, or its notes when it has none: what you said fades and the text scrolls
  along, even when you paraphrase or jump to another part. Words you jump over stay as they
  are. It moves the script only; you still change the slides. Speech stays on your computer,
  transcribed with the same Whisper model as dictation.
  Two more buttons there record the narration while you talk through the deck. **Text** adds
  what you say to the narration of the slide on screen; **audio** adds your voice to that
  slide's narration audio, which then plays in place of the generated speech (in the show and in
  videos) until you delete it in the sidebar's Narration tab. Go back and forth through the slides as
  you like: what you say is always added to the end of the slide on screen, and going back
  to a slide starts a new paragraph. The raw text keeps every stutter; **Clean up** in the Narration
  tab (for one slide or all of them) puts a request in the chat for the agent to turn it into clean, fluent
  sentences. Text needs the Whisper model, and nothing is kept for locked slides. The
  microphone does one thing at a time: teleprompter, text or audio.
- **PowerPoint:** **Import PowerPoint…** turns a `.pptx` into a new deck: slides, layouts and
  themes, text, images, shapes, tables, speaker notes, sections and hidden slides. The deck is
  HTML from then on; the file itself is left as it is and never written back. Animations are
  dropped, charts arrive as tables of their data, and EMF/WMF images are left out (the import
  says what it changed). The **PowerPoint** export writes a new `.pptx` of native, editable
  shapes and text, with notes and sections. Transparency, linear gradients and shadows stay
  PowerPoint's own effects; an inline SVG (and a shape drawn with the editor) becomes a group of
  freeform shapes, lines with their arrowheads, and text boxes; backdrop blur is dropped;
  whatever PowerPoint cannot draw (filters, masks, 3D, canvases, an SVG that uses filters,
  masks, clips, patterns, radial gradients or pictures, or comes from an image file) becomes a
  transparent picture. Web fonts are not embedded, so install them
  where the file is opened. With **Pictures** picked for what its
  slides are made of, the export writes every slide as one picture instead: it looks exactly as the deck does wherever it is opened, fonts included, and nothing
  on a slide can be edited; notes and sections stay.
- **Export:** **Export** in the top bar (or ⌘E) opens a dialog in the look of the settings: the
  formats on the left (HTML file, PDF, PowerPoint, Images, Video; it opens on the one used last),
  the picked format's options on the right, and under them a line that says what would be
  exported (how many slides, the pages' or pictures' size, the video's length) or what keeps it
  from being exported, beside **Export…**, which asks where to save (⌘↵ does the same from
  anywhere in the dialog). **Which slides** are exported is one choice for every format, under
  the list of formats: **Slides** says how many are chosen ("11 of 12 slides") and, pressed,
  shows the deck's slides as thumbnails in place of the options, each with its number and name.
  A press on a thumbnail takes the slide in or out (⇧ takes every slide from the last one
  pressed); the arrows, Home and End move among them, Space chooses, ⌘A takes all. Over them,
  **All**, **Not hidden** (while some are hidden), **None**, **Current slide**, the slides
  picked in the slide list (while several are), and a field for numbers typed as in a print
  dialog (`1-3, 5, 8-`; `1 2` is slides 1 and 2), chosen on Enter or when the field or the
  slides are left. **Done**, the arrow beside
  the title, the selector itself or Escape go back to the options. To begin with, every slide
  that is not hidden is chosen. A hidden slide is marked **Hidden** on its thumbnail, its
  picture as clear as any; chosen, it is exported as a showing slide in every format (the deck
  itself stays as it is). The choice holds from one format to the next and is asked anew each
  time the dialog opens; with no slide chosen, **Export…** is off and says why. The export is
  of the deck and the slides as they were when **Export…** was pressed, whatever is opened or
  changed while it asks where to save or runs. Options are remembered as they are set. The
  **HTML file** is **one self-contained file** (attached images embedded)
  that plays in any browser: →/↓, Space, Page Down, Enter or `N` (or a click) for the next slide,
  ←/↑, Page Up, Backspace, Shift+Space or `P` for the previous one, Home/End, a number then
  Enter for that slide, `B` (or `.`) and `W` to blank the screen to black or white, `F` for
  full screen, `R` for review marks; none of them with ⌘, Ctrl or Alt held, which stay the
  browser's. A small strip of controls (previous, "3 / 12", next, full screen) shows while the
  pointer moves. `#slide-id`
  links, print to PDF. Its speaker notes and narration scripts can be left out of the file;
  comments and review marks are never in it.
  **Images** saves one PNG or JPEG per slide (a JPEG's quality is set with a slider) in a new
  folder, at half, the same, twice or three times the slides' size, the resulting pixels shown.
  On macOS a larger image is rendered at that size, with more detail; on Windows and Linux the
  picture is taken from a window no larger than the screen and scaled to size, so a larger
  image has more pixels but need not show more detail, and the dialog says so there.
  The PDF has one page per exported slide, sized to the slide canvas, each slide as
  it looks once its animations finish, with real, selectable text: the system webview prints
  the deck straight to the file. On Windows and Linux everything in it is vector. macOS
  WebKit cannot print transparency, so there each slide's decor (backgrounds, shapes, images)
  goes in as one image under the text. A **video** export saves an MP4 (AV1, a royalty-free
  codec; at the slide size or 720p, 1080p, 1440p or 4K high, never larger than 4K, each frame
  drawn at that size on macOS and, on Windows and Linux, taken from a window no larger than the
  screen and scaled to size, so that a larger video need not show more detail, which the dialog says there; 24, 30 or
  60 fps; in draft, standard or high quality, a sharper picture taking longer to encode) with each exported slide on screen for a set
  number of seconds. Entrance animations, slide fades and hero morphs play as they do when presenting,
  or each slide can be a still of its final frame. The deck plays in a hidden window whose
  animations follow the video's clock, so every frame is exact however long capturing it takes. A slide's own
  scripts follow it too: `requestAnimationFrame` runs once for each frame of the video and
  `performance.now()` tells the video's time, so a canvas or 3D scene drawn by a script plays as
  smoothly as in the preview.
  With **Speak narration**, each slide's narration is said over it (an Opus audio track) after
  a short pause, and the slide stays until the narration and a pause after it end; the set
  seconds become the least a slide is shown. Slides timed on the narration timeline keep to
  that instead. While an export runs, the dialog shows its progress in place of the options: the
  deck exported and its file, the step it is at, a bar with the step's percentage (moving by itself while a step's
  length is not known), the time elapsed and an estimate of the time left, updated every
  second, with **Cancel export** (a cancelled export leaves nothing behind: no partial file, and none of
  the images it had saved) and **Hide**, which
  closes the dialog while the export goes on. The Export button then shows how far it has got
  (such as "Slide 3/12" or the video's percentage), and pressing it brings the progress back.
  Finished with the dialog open, it says there that the file is saved and how long it took,
  with a button to show it in its folder, or why it failed; with the dialog closed, a message
  says so. One export runs at a time. It goes on when its deck is closed: the Export button
  stays in the top bar while it runs, and it and ⌘E still bring up its progress and Cancel.
- **View ribbon:** View mode's tools sit in a ribbon like the edit tools', in sections that
  collapse to an icon when the window gets narrow: Mark up, Review, Animations, Timeline and Find. Under
  Animations, **Play** runs a slide's animations whenever it is shown, **Final** shows
  every slide as it ends up, with no animations, as the slide list does, and **Replay** plays
  the current slide's animations again.
- **Marks and comments:** the View ribbon has a pen, a highlighter and an eraser for
  marking up the slide, and the comment tool: click an element (or the slide) and write what
  should change. Comments show as numbered pins that follow their element; click a pin to change
  or delete it. **Comments** in the ribbon lists every comment of the deck by slide: press one to
  go to it, or send them all to the agent. Marks and comments are saved in the deck file and can be hidden together. The
  composer attaches the comments to your next message, either this slide's or all slides', and
  lists them so you can leave some out. Each goes out once, and again if you change it.
- **Notes and narration in Markdown:** both are written in Markdown, with a preview in their
  panels; the presenter view shows them formatted and narration is spoken without the marks.
- **Narration:** the sidebar's Narration tab holds what is said over each slide (open it, like Notes and the deck's HTML, from the sidebar's `+`). It is spoken
  by a hosted text-to-speech service, OpenAI (the default) or ElevenLabs, with your own API key
  (entered in the tab, or `OPENAI_API_KEY` / `ELEVENLABS_API_KEY` in the environment), in the
  voice and one of ten languages chosen per deck. Each slide's audio is
  `narration/<slide id>.wav` next to the deck (audio made elsewhere that the agent sets as a slide's narration, an MP3 say, is kept there in its own format when that is smaller); a slide whose narration, voice or language
  changed is spoken again, the rest never. The tab shows the slide's audio as a waveform above its text, with each word where it is said once the words are synced to the audio (**Sync words to audio**): press it to play from there; Play pauses and plays on. When presenting, the play button in the
  bar runs the show by itself, always speaking each slide's narration, on the timeline's
  timing. The timeline under the slide (Timeline in the ribbon, in View and in Edit) shows the slides above the audio. In Edit, drag the end of a
  slide to change how long it shows, and the slides after it follow, each narration keeping
  its place in its slide. Drag a narration to move it, up to the narration on either side, so
  it can run over into the next slide, with the slide changing mid-sentence; video
  exports and the self-running show follow it, and the slide keeps its timing in the deck
  (`data-duration`, `data-narration-start`). **Timing** in its bar sets how long a slide without narration shows and the pauses around narration, the same times a video export and the show's Play use. Back to start, play, pause and the step buttons (a tenth of a second; a second with Shift) are in the middle of its bar, and with the focus in the timeline Space, ←/→ and Home/End do the same; pressing a slide moves the playhead to where it starts. Paused, stepped or with the playhead moved on the ruler, the slide is frozen as it is at that moment, its animations that far in (in View; in Edit the slide stays the editor's, and only playing takes it). A comment made in View while the slide is held so is about that moment: it is marked on the timeline's ruler, where pressing the mark goes back to it, and the agent is told how many seconds into the slide it is.
