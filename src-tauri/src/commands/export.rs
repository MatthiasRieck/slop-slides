//! Commands that export a deck as a file of its own: HTML, images, PDF, PowerPoint, video.
//! Each takes the options the Export dialog chose and the deck it was opened for (`id`, the
//! deck file's path as it was when Export… was pressed), and is a run of the window that asked:
//! `run` is the name the frontend gave this export. It says how far it is with
//! `export-progress` events that name the run (see [`RunProgress`]), can be cancelled by its
//! run ([`cancel_export`]), and ends when its window goes ([`abandon_exports`], and lib.rs for a
//! window that is closed). Only one runs at a time.
//!
//! An export works from one snapshot of the deck, taken as it starts (see
//! [`crate::export_snapshot`]): the slides the dialog chose are found in it, and everything the
//! export makes comes from it, whatever happens to the deck file or the open workspace while it
//! runs.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use tauri::{AppHandle, Emitter, Runtime, State, Window};

use crate::deck;
use crate::error::Result;
use crate::export::{self, ImageOptions};
use crate::export_job::{self, Job, Progress, RunProgress, PROGRESS_EVENT};
use crate::export_snapshot::{ExportSlide, Pick, Snapshot};
use crate::files;
use crate::pdf;
use crate::pptx;
use crate::video;
use crate::workspace::OpenWorkspace;

/// How a standalone HTML file is made.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HtmlOptions {
    /// The slides left in the file, each showing; the whole deck as it is for None.
    pub slides: Option<Vec<ExportSlide>>,
    /// Whether the slides keep their speaker notes and narration scripts.
    pub notes: bool,
}

impl Default for HtmlOptions {
    fn default() -> Self {
        HtmlOptions {
            slides: None,
            notes: true,
        }
    }
}

/// How a PDF is made.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PdfOptions {
    /// The slides it has a page of; every shown slide for None.
    pub slides: Option<Vec<ExportSlide>>,
}

/// How a PowerPoint file is made.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PptxOptions {
    /// The slides it holds; every shown slide for None.
    pub slides: Option<Vec<ExportSlide>>,
    /// What its slides are made of.
    pub content: pptx::Slides,
    /// Whether each slide comes with its speaker notes.
    pub notes: bool,
}

impl Default for PptxOptions {
    fn default() -> Self {
        PptxOptions {
            slides: None,
            content: pptx::Slides::default(),
            notes: true,
        }
    }
}

/// The app's one running export, the run `run` of `window`, saying how far it is to that
/// window with the run's name.
fn job<'a, R: Runtime>(window: &'a Window<R>, run: &'a str) -> Result<Job<'a>> {
    Job::start(run, window.label(), move |progress: Progress| {
        let _ = window.emit_to(
            window.label(),
            PROGRESS_EVENT,
            RunProgress { run, progress },
        );
    })
}

/// The folder `window` has open, whose files an export started there may load.
fn workspace_of(window: &Window, open: &OpenWorkspace) -> Option<PathBuf> {
    open.get(window.label())
}

/// The deck `id` as it is now, holding the slides `pick` names: what an export started in a
/// window with the folder `root` open works from until it ends.
fn snapshot(id: &str, pick: Pick, root: Option<PathBuf>) -> Result<Snapshot> {
    Ok(Snapshot::take(&deck::deck_file(id)?, pick)?.within(root.as_deref()))
}

/// Writes a standalone copy of the deck to `dest`, of the slides and with the notes `options`
/// say.
#[tauri::command]
pub async fn export_deck(
    window: Window,
    open: State<'_, OpenWorkspace>,
    run: String,
    id: String,
    dest: String,
    options: HtmlOptions,
) -> Result<()> {
    let job = job(&window, &run)?;
    let pick = Pick::or_whole(options.slides.as_deref());
    let snapshot = snapshot(&id, pick, workspace_of(&window, &open))?;
    export::html(snapshot, Path::new(&dest), options.notes, &job).await
}

/// Creates `<parent>/<deck title>` (or `<deck title> 2`, …) for exported slide images.
#[tauri::command]
pub fn create_image_export_dir(id: String, parent: String) -> Result<String> {
    let deck = deck::load(&deck::deck_file(&id)?)?;
    let dir = files::create_export_dir(Path::new(&parent), &deck.title)?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Saves an image of each slide `options` name in `dir`, numbered from 1 in the deck's order;
/// how many it saved. An export that failed or was cancelled leaves none of its images (see
/// [`export::images`]), and takes the folder away again, which was made for it, unless
/// something else is in it by then.
#[tauri::command]
pub async fn export_images(
    app: AppHandle,
    window: Window,
    open: State<'_, OpenWorkspace>,
    run: String,
    id: String,
    dir: String,
    options: ImageOptions,
) -> Result<usize> {
    let dir = Path::new(&dir);
    let saved = async {
        let job = job(&window, &run)?;
        let pick = Pick::of(options.slides.as_deref());
        let snapshot = snapshot(&id, pick, workspace_of(&window, &open))?;
        export::images(&app, &snapshot, dir, &options, &job).await
    }
    .await;
    without_empty_dir(dir, saved)
}

/// `exported` as it is; when it failed, `dir` is removed if nothing is in it, so a failed
/// export leaves no empty folder behind: the export has removed its own images by then, and
/// only what is not its own keeps the folder.
fn without_empty_dir<T>(dir: &Path, exported: Result<T>) -> Result<T> {
    if exported.is_err() {
        // Only an empty folder can be removed this way.
        let _ = std::fs::remove_dir(dir);
    }
    exported
}

/// Prints the deck to `dest` as a PDF, one page per slide `options` name, with selectable
/// text.
#[tauri::command]
pub async fn export_pdf(
    app: AppHandle,
    window: Window,
    open: State<'_, OpenWorkspace>,
    run: String,
    id: String,
    dest: String,
    options: PdfOptions,
) -> Result<()> {
    let job = job(&window, &run)?;
    let pick = Pick::of(options.slides.as_deref());
    let snapshot = snapshot(&id, pick, workspace_of(&window, &open))?;
    pdf::export(&app, &snapshot, Path::new(&dest), &job).await
}

/// Writes the deck to `dest` as a PowerPoint file, one slide per slide `options` name: of
/// editable elements, or each one picture, with or without the speaker notes.
#[tauri::command]
pub async fn export_pptx(
    app: AppHandle,
    window: Window,
    open: State<'_, OpenWorkspace>,
    run: String,
    id: String,
    dest: String,
    options: PptxOptions,
) -> Result<()> {
    let job = job(&window, &run)?;
    let pick = Pick::of(options.slides.as_deref());
    let snapshot = snapshot(&id, pick, workspace_of(&window, &open))?;
    let made = pptx::Options {
        content: options.content,
        notes: options.notes,
    };
    pptx::export(&app, &snapshot, Path::new(&dest), made, &job).await
}

/// Records the deck to `dest` as an MP4, each slide `slides` names (every shown one for None)
/// on screen for the same time (or, speaking its narration, as long as the narration timeline
/// says). The slides are found in the deck before any narration is said, and the video shows
/// and says those, whatever is changed in the deck meanwhile.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn export_video(
    app: AppHandle,
    window: Window,
    open: State<'_, OpenWorkspace>,
    run: String,
    id: String,
    dest: String,
    options: video::Options,
    slides: Option<Vec<ExportSlide>>,
) -> Result<()> {
    let job = job(&window, &run)?;
    let pick = Pick::of(slides.as_deref());
    let snapshot = snapshot(&id, pick, workspace_of(&window, &open))?;
    video::export(&app, &snapshot, Path::new(&dest), options, &job).await
}

/// Stops the export `run`, and no other; it fails with "the export was cancelled". A run that
/// has not started yet (its command is still on its way) fails so as soon as it does.
#[tauri::command]
pub fn cancel_export(run: String) {
    export_job::cancel(&run);
}

/// Stops the export the calling window started, if it still runs, and lets the next one start.
/// The frontend calls it when its page loads: an export of the page before (a reload) has
/// nobody waiting for it, and would block every export until it ended.
#[tauri::command]
pub fn abandon_exports<R: Runtime>(window: Window<R>) {
    export_job::abandon(window.label());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use crate::test_support::TempDir;

    #[test]
    fn a_failed_image_export_leaves_no_empty_folder() {
        let parent = TempDir::new("export-images");
        let failed = || Err::<usize, _>(Error::msg(export_job::ALREADY_RUNNING));

        let empty = parent.join("Talk");
        std::fs::create_dir(&empty).unwrap();
        let error = without_empty_dir(&empty, failed()).unwrap_err();
        assert_eq!(error.to_string(), "an export is already running");
        assert!(!empty.exists(), "the folder made for it is gone");

        // What is not the export's own keeps the folder.
        let some = parent.join("Talk 2");
        std::fs::create_dir(&some).unwrap();
        std::fs::write(some.join("notes.txt"), "mine").unwrap();
        assert!(without_empty_dir(&some, failed()).is_err());
        assert!(some.join("notes.txt").is_file());

        // One that worked keeps its folder, whatever is in it.
        let done = parent.join("Talk 3");
        std::fs::create_dir(&done).unwrap();
        assert_eq!(without_empty_dir(&done, Ok(0)).unwrap(), 0);
        assert!(done.is_dir());
    }

    // Tauri's mock app is not built on Windows (see Cargo.toml); the export smoke run covers
    // the same wiring there, in the real app.
    #[cfg(not(windows))]
    #[test]
    fn a_run_tells_its_own_window_by_name_and_ends_when_that_window_lets_go() {
        use std::sync::{Arc, Mutex};
        use tauri::{Listener, WebviewUrl, WebviewWindowBuilder};
        let app = tauri::test::mock_app();
        let open = |label: &str| {
            WebviewWindowBuilder::new(&app, label, WebviewUrl::default())
                .build()
                .unwrap()
        };
        let (one, two) = (open("one"), open("two"));
        let heard = Arc::new(Mutex::new(Vec::<(&str, String)>::new()));
        for (label, window) in [("one", &one), ("two", &two)] {
            let heard = heard.clone();
            window.listen(PROGRESS_EVENT, move |event| {
                heard
                    .lock()
                    .unwrap()
                    .push((label, event.payload().to_string()));
            });
        }
        let (window_one, window_two) = (one.as_ref().window(), two.as_ref().window());

        // The export of window one says how far it is to window one alone, naming its run.
        let running = job(&window_one, "run-1").unwrap();
        running.report(export_job::Phase::Slides, 1, 3);
        assert_eq!(
            *heard.lock().unwrap(),
            [(
                "one",
                r#"{"run":"run-1","phase":"slides","done":1,"total":3}"#.to_string()
            )]
        );
        let blocked = job(&window_two, "run-2").err().unwrap();
        assert_eq!(blocked.to_string(), export_job::ALREADY_RUNNING);

        // Window two loads its page again: the export is not its own, and goes on.
        abandon_exports(window_two.clone());
        assert!(!running.is_cancelled());
        assert!(job(&window_two, "run-2").is_err());
        // Window one does: its export ends, and window two's starts at once.
        abandon_exports(window_one.clone());
        assert!(running.is_cancelled());
        let next = job(&window_two, "run-2").unwrap();
        next.report(export_job::Phase::Writing, 0, 0);
        assert_eq!(heard.lock().unwrap().last().unwrap().0, "two");
        // And a Cancel names its run: another window's run id does nothing to this one.
        cancel_export("run-1".into());
        assert!(!next.is_cancelled());
        cancel_export("run-2".into());
        assert!(next.is_cancelled());
    }

    fn chosen(id: &str, index: usize, hash: &str) -> ExportSlide {
        ExportSlide {
            id: id.into(),
            index,
            hash: hash.into(),
        }
    }

    #[test]
    fn a_dialogs_list_is_exactly_its_slides_and_the_agent_keeps_its_defaults() {
        let list = [chosen("a", 0, "h")];
        assert_eq!(Pick::of(Some(&list)), Pick::Listed(&list));
        assert_eq!(Pick::or_whole(Some(&list)), Pick::Listed(&list));
        // No list: every shown slide; for HTML the whole deck as it is.
        assert_eq!(Pick::of(None), Pick::Shown);
        assert_eq!(Pick::or_whole(None), Pick::Whole);
    }

    #[test]
    fn an_export_takes_its_deck_by_the_path_it_was_asked_for() {
        let ws = TempDir::canonical("export-commands");
        let deck = "<main class=\"deck\"><section class=\"slide\" id=\"a\">A</section></main>";
        let file = ws.write("talk/deck.html", deck);
        let id = file.to_string_lossy().into_owned();
        // Whatever the window has open by now, or nothing at all.
        for root in [Some(ws.to_path_buf()), Some(ws.join("elsewhere")), None] {
            let taken = snapshot(&id, Pick::Shown, root).unwrap();
            assert_eq!(taken.file(), file);
            assert_eq!(taken.ids(), ["a"]);
        }
        assert!(snapshot("talk/deck.html", Pick::Shown, None).is_err());
        let gone = ws.join("gone.html").to_string_lossy().into_owned();
        assert!(snapshot(&gone, Pick::Shown, None).is_err());
        // A chosen slide that is no longer in the deck says so.
        let list = [chosen("b", 1, "h")];
        let error = snapshot(&id, Pick::Listed(&list), None).err().unwrap();
        assert_eq!(
            error.to_string(),
            "slide 2 is no longer in the deck; choose the slides again"
        );
    }

    #[test]
    fn reads_html_options_from_the_frontend() {
        let whole: HtmlOptions = serde_json::from_str(r#"{"slides":null,"notes":true}"#).unwrap();
        assert_eq!(whole, HtmlOptions::default());
        let some: HtmlOptions = serde_json::from_str(
            r#"{"slides":[{"id":"a","index":0,"hash":"h1"},{"id":"b","index":4,"hash":"h2"}],"notes":false}"#,
        )
        .unwrap();
        assert_eq!(
            some.slides,
            Some(vec![chosen("a", 0, "h1"), chosen("b", 4, "h2")])
        );
        assert!(!some.notes);
        let none: HtmlOptions = serde_json::from_str(r#"{"slides":[]}"#).unwrap();
        assert_eq!(
            none.slides,
            Some(Vec::new()),
            "an empty list is not every slide"
        );
        assert!(none.notes);
    }

    #[test]
    fn reads_pdf_and_powerpoint_options_from_the_frontend() {
        let pdf: PdfOptions =
            serde_json::from_str(r#"{"slides":[{"id":"a","index":0,"hash":"h1"}]}"#).unwrap();
        assert_eq!(pdf.slides, Some(vec![chosen("a", 0, "h1")]));
        // A slide is named as the deck had it, never by a bare id.
        assert!(serde_json::from_str::<PdfOptions>(r#"{"slides":["a"]}"#).is_err());
        assert_eq!(
            serde_json::from_str::<PdfOptions>(r#"{"slides":null}"#).unwrap(),
            PdfOptions::default()
        );
        let pptx: PptxOptions =
            serde_json::from_str(r#"{"slides":null,"content":"pictures","notes":false}"#).unwrap();
        assert_eq!(
            pptx,
            PptxOptions {
                slides: None,
                content: pptx::Slides::Pictures,
                notes: false,
            }
        );
        let plain: PptxOptions = serde_json::from_str("{}").unwrap();
        assert_eq!(plain.content, pptx::Slides::Elements);
        assert!(plain.notes && plain.slides.is_none());
        assert!(serde_json::from_str::<PptxOptions>(r#"{"content":"images"}"#).is_err());
    }
}
