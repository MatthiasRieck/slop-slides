//! Commands that export a deck as a file of its own: HTML, images, PDF, PowerPoint, video.
//! Each takes the options the Export dialog chose, says how far it is with `export-progress`
//! events to the window that asked (see [`Progress`]), and can be cancelled
//! ([`cancel_export`]). Only one runs at a time.

use std::path::Path;

use serde::Deserialize;
use tauri::{AppHandle, Emitter, Window};

use crate::deck;
use crate::error::Result;
use crate::export::{self, ImageOptions};
use crate::export_job::{self, Job, Progress, PROGRESS_EVENT};
use crate::files;
use crate::pdf;
use crate::pptx;
use crate::video;

/// How a standalone HTML file is made.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HtmlOptions {
    /// The slides left in the file; the whole deck for None.
    pub slides: Option<Vec<String>>,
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
    pub slides: Option<Vec<String>>,
}

/// How a PowerPoint file is made.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PptxOptions {
    /// The slides it holds; every shown slide for None.
    pub slides: Option<Vec<String>>,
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

/// The app's one running export, saying how far it is to `window`.
fn job(window: &Window) -> Result<Job<'_>> {
    Job::start(move |progress: Progress| {
        let _ = window.emit_to(window.label(), PROGRESS_EVENT, progress);
    })
}

/// Writes a standalone copy of the deck to `dest`, of the slides and with the notes `options`
/// say.
#[tauri::command]
pub async fn export_deck(
    window: Window,
    id: String,
    dest: String,
    options: HtmlOptions,
) -> Result<()> {
    let job = job(&window)?;
    export::html(
        &deck::deck_file(&id)?,
        Path::new(&dest),
        options.slides.as_deref(),
        options.notes,
        &job,
    )
    .await
}

/// Creates `<parent>/<deck title>` (or `<deck title> 2`, …) for exported slide images.
#[tauri::command]
pub fn create_image_export_dir(id: String, parent: String) -> Result<String> {
    let deck = deck::load(&deck::deck_file(&id)?)?;
    let dir = files::create_export_dir(Path::new(&parent), &deck.title)?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Saves an image of each slide `options` name in `dir`, numbered from 1 in the deck's order;
/// how many it saved. An export that saved none (it failed, or was cancelled first) takes the
/// folder away again, which was made for it.
#[tauri::command]
pub async fn export_images(
    app: AppHandle,
    window: Window,
    id: String,
    dir: String,
    options: ImageOptions,
) -> Result<usize> {
    let dir = Path::new(&dir);
    let saved = async {
        let job = job(&window)?;
        export::images(&app, &deck::deck_file(&id)?, dir, &options, &job).await
    }
    .await;
    without_empty_dir(dir, saved)
}

/// `exported` as it is; when it failed, `dir` is removed if nothing is in it, so a failed
/// export leaves no empty folder behind. What it had saved stays, and the folder with it.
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
    id: String,
    dest: String,
    options: PdfOptions,
) -> Result<()> {
    let job = job(&window)?;
    pdf::export(
        &app,
        &deck::deck_file(&id)?,
        Path::new(&dest),
        options.slides.as_deref(),
        &job,
    )
    .await
}

/// Writes the deck to `dest` as a PowerPoint file, one slide per slide `options` name: of
/// editable elements, or each one picture, with or without the speaker notes.
#[tauri::command]
pub async fn export_pptx(
    app: AppHandle,
    window: Window,
    id: String,
    dest: String,
    options: PptxOptions,
) -> Result<()> {
    let job = job(&window)?;
    let options = pptx::Options {
        content: options.content,
        slides: options.slides.as_deref(),
        notes: options.notes,
    };
    pptx::export(
        &app,
        &deck::deck_file(&id)?,
        Path::new(&dest),
        options,
        &job,
    )
    .await
}

/// Records the deck to `dest` as an MP4, each slide `slides` names (every shown one for None)
/// on screen for the same time (or, speaking its narration, as long as the narration timeline
/// says).
#[tauri::command]
pub async fn export_video(
    app: AppHandle,
    window: Window,
    id: String,
    dest: String,
    options: video::Options,
    slides: Option<Vec<String>>,
) -> Result<()> {
    let job = job(&window)?;
    video::export(
        &app,
        &deck::deck_file(&id)?,
        Path::new(&dest),
        options,
        slides.as_deref(),
        &job,
    )
    .await
}

/// Stops the running export, whichever it is; it fails with "the export was cancelled".
#[tauri::command]
pub fn cancel_export() {
    export_job::cancel();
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

        // A cancelled export keeps the images it saved.
        let some = parent.join("Talk 2");
        std::fs::create_dir(&some).unwrap();
        std::fs::write(some.join("slide-1.png"), "png").unwrap();
        assert!(without_empty_dir(&some, failed()).is_err());
        assert!(some.join("slide-1.png").is_file());

        // One that worked keeps its folder, whatever is in it.
        let done = parent.join("Talk 3");
        std::fs::create_dir(&done).unwrap();
        assert_eq!(without_empty_dir(&done, Ok(0)).unwrap(), 0);
        assert!(done.is_dir());
    }

    #[test]
    fn reads_html_options_from_the_frontend() {
        let whole: HtmlOptions = serde_json::from_str(r#"{"slides":null,"notes":true}"#).unwrap();
        assert_eq!(whole, HtmlOptions::default());
        let some: HtmlOptions =
            serde_json::from_str(r#"{"slides":["a","b"],"notes":false}"#).unwrap();
        assert_eq!(some.slides, Some(vec!["a".to_string(), "b".to_string()]));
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
        let pdf: PdfOptions = serde_json::from_str(r#"{"slides":["a"]}"#).unwrap();
        assert_eq!(pdf.slides, Some(vec!["a".to_string()]));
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
