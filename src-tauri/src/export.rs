//! Exports for the agent's export_deck tool (see mcp.rs): the deck as a standalone HTML file,
//! a PDF, a PowerPoint file, an MP4 video or a folder of slide images, as the export dialog makes
//! them. A standalone HTML file needs no webview, so the tool writes it itself. The others are
//! made by the app, like render_slide's images (see render.rs): the tool leaves a request in
//! the session's inbox and waits for the answer there, and the app serves the inbox while a
//! turn runs.
//!
//! The slide images are made here for the Export dialog too ([`images`], [`ImageOptions`]): as
//! PNG or JPEG files, at a multiple of the slides' size.

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::error::{Error, Result};
use crate::export_job::{Job, Phase, Progress};
use crate::export_snapshot::{ExportSlide, Pick, Snapshot};
use crate::inbox::{Inbox, Reporter, Serving};
use crate::{capture, export_window, pdf, render, video};

/// Longest wait for an export that says nothing new of its progress: a video says how far it
/// is as it goes, however long it takes, while the other exports are made in one go.
pub const WAIT: Duration = Duration::from_secs(60 * 60);
/// What a waiting tool hears of an export that has said nothing of its progress yet.
const WAITING: &str = "Exporting";
/// Where export requests and their answers go in a session.
static INBOX: Inbox = Inbox {
    requests: "export-requests",
    results: "export-results",
};
/// The folder next to the deck that exports go to unless the agent names another place.
pub const FOLDER: &str = "exports";
/// What the hidden window is for, as its errors name it.
const TASK: &str = "exporting";

/// What a deck is exported as: the formats of the export dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Html,
    Pdf,
    Pptx,
    Video,
    Images,
}

impl Format {
    pub const ALL: [Format; 5] = [
        Format::Html,
        Format::Pdf,
        Format::Pptx,
        Format::Video,
        Format::Images,
    ];

    /// The name the tool takes.
    pub fn name(self) -> &'static str {
        match self {
            Format::Html => "html",
            Format::Pdf => "pdf",
            Format::Pptx => "pptx",
            Format::Video => "video",
            Format::Images => "images",
        }
    }

    pub fn parse(name: &str) -> Result<Format> {
        Format::ALL
            .into_iter()
            .find(|f| f.name().eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| {
                let names: Vec<&str> = Format::ALL.iter().map(|f| f.name()).collect();
                Error::msg(format!("format is one of {}", names.join(", ")))
            })
    }

    /// The exported file's extension; None for slide images, which go in a folder.
    pub fn extension(self) -> Option<&'static str> {
        match self {
            Format::Html => Some("html"),
            Format::Pdf => Some("pdf"),
            Format::Pptx => Some("pptx"),
            Format::Video => Some("mp4"),
            Format::Images => None,
        }
    }

    /// What the export is, in words.
    pub fn label(self) -> &'static str {
        match self {
            Format::Html => "a standalone HTML file",
            Format::Pdf => "a PDF",
            Format::Pptx => "a PowerPoint file",
            Format::Video => "an MP4 video",
            Format::Images => "slide images",
        }
    }
}

/// An export the app is asked to make.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// The deck file, relative to the workspace root.
    pub path: String,
    pub format: Format,
    /// Where it goes, relative to the workspace root: a file, or a folder for slide images.
    pub dest: String,
    /// How a video is made; the narration timeline's defaults when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<video::Options>,
    /// What a PowerPoint file's slides are made of; editable elements when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pptx_slides: Option<crate::pptx::Slides>,
}

/// What the export made, in words, or why it failed.
#[cfg(test)]
pub type Answer = crate::inbox::Answer<String>;

/// `rel` as workspace-relative parts, refusing anything that could leave the workspace.
fn parts(rel: &str) -> Result<Vec<String>> {
    let parts: Vec<String> = Path::new(rel)
        .components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| match c {
            Component::Normal(part) => Ok(part.to_string_lossy().into_owned()),
            _ => Err(Error::msg(format!("invalid path: {rel}"))),
        })
        .collect::<Result<_>>()?;
    if parts.is_empty() {
        return Err(Error::msg(format!("invalid path: {rel}")));
    }
    Ok(parts)
}

/// Where the export of the deck `deck_rel` (titled `title`) as `format` goes, relative to the
/// workspace `root`: `dest` when given, with the format's extension added when it has none;
/// otherwise in the `exports` folder next to the deck, named after the deck's title. Its folder
/// is made. An existing file (or a folder of images that is not empty) is only replaced with
/// `overwrite`, and never the deck itself.
pub fn destination(
    root: &Path,
    deck_rel: &str,
    title: &str,
    format: Format,
    dest: Option<&str>,
    overwrite: bool,
) -> Result<String> {
    let mut parts = match dest.map(str::trim).filter(|d| !d.is_empty()) {
        Some(dest) => parts(dest)?,
        None => {
            let mut parts = parts(deck_rel)?;
            parts.pop();
            let name = crate::files::safe_file_name(title);
            parts.push(FOLDER.into());
            parts.push(if name.is_empty() {
                "presentation".into()
            } else {
                name
            });
            parts
        }
    };
    if let Some(ext) = format.extension() {
        let last = parts.last_mut().expect("parts are never empty");
        match Path::new(last.as_str()).extension() {
            None => last.push_str(&format!(".{ext}")),
            Some(found) if found.eq_ignore_ascii_case(ext) => {}
            Some(found) => {
                return Err(Error::msg(format!(
                    "{} export is a .{ext} file, not .{}",
                    format.label(),
                    found.to_string_lossy()
                )))
            }
        }
    }
    let rel = parts.join("/");
    let path = root.join(&rel);
    let parent = path.parent().unwrap_or(root);
    std::fs::create_dir_all(parent)?;
    if !crate::workspace::inside(root, parent) {
        return Err(Error::msg(format!("path outside workspace: {rel}")));
    }
    let deck_file = root.join(deck_rel).canonicalize().ok();
    if path.exists() && path.canonicalize().ok() == deck_file {
        return Err(Error::msg(format!(
            "{rel} is the deck itself; export it somewhere else"
        )));
    }
    match format {
        Format::Images if path.is_file() => {
            return Err(Error::msg(format!(
                "{rel} is a file; slide images go in a folder"
            )))
        }
        Format::Images => {
            let full = std::fs::read_dir(&path).is_ok_and(|mut d| d.next().is_some());
            if full && !overwrite {
                return Err(Error::msg(format!(
                    "{rel} is a folder that is not empty; pick another, or call again with overwrite: true to write the images into it"
                )));
            }
        }
        _ if path.is_dir() => return Err(Error::msg(format!("{rel} is a folder"))),
        _ if path.exists() && !overwrite => {
            return Err(Error::msg(format!(
                "{rel} exists; pick another name, or call again with overwrite: true to replace it"
            )))
        }
        _ => {}
    }
    Ok(rel)
}

/// Asks the app serving `session` for `request` and waits for its answer, as long as the app
/// says something new of its progress every `wait`. `hear` is told how far the export is,
/// whenever that changes and every few seconds besides.
pub fn ask(
    session: &Path,
    request: &Request,
    wait: Duration,
    hear: &dyn Fn(&str),
) -> Result<String> {
    INBOX.ask_hearing(
        session,
        request,
        wait,
        "unreadable export answer",
        "The app did not finish the export in time. It only exports while a turn is running.",
        &|words| hear(words.unwrap_or(WAITING)),
    )
}

/// How far an export is, in words, for the agent's tool.
fn progress_words(progress: Progress) -> String {
    let Progress { done, total, .. } = progress;
    match progress.phase {
        Phase::Narration => {
            format!("Saying the narration: {done} of {total} slides done")
        }
        Phase::Slides => format!("Exporting the slides: {done} of {total} done"),
        Phase::Pictures => format!("Capturing pictures: {done} of {total} done"),
        Phase::Video => {
            let percent = u64::from(done) * 100 / u64::from(total.max(1));
            format!("Recording the video: frame {done} of {total} ({percent}%)")
        }
        Phase::Writing => "Writing the file".to_string(),
    }
}

/// Drains the inbox, oldest first, skipping what cannot be read.
#[cfg(test)]
pub fn take_requests(session: &Path) -> Vec<(String, Request)> {
    INBOX.take(session)
}

#[cfg(test)]
pub fn answer(session: &Path, name: &str, answer: &Answer) -> Result<()> {
    INBOX.answer(session, name, answer)
}

/// Serves the inbox of `session` for a turn in workspace `dir`, one export at a time.
pub fn start(app: AppHandle, dir: PathBuf, session: PathBuf) -> Serving {
    INBOX.start(
        app,
        dir,
        session,
        |app, dir, request: Request, reporter| async move {
            serve(&app, &dir, &request, &reporter).await
        },
    )
}

/// Makes the export `request` asks for. Anything may write to the inbox, so its paths are
/// checked again: the destination must be in the workspace, its folder there already.
async fn serve(
    app: &AppHandle,
    dir: &Path,
    request: &Request,
    reporter: &Reporter,
) -> Result<String> {
    let file = PathBuf::from(crate::workspace::open_file(dir, &request.path)?.absolute);
    let dest = dir.join(parts(&request.dest)?.join("/"));
    if !dest
        .parent()
        .is_some_and(|parent| crate::workspace::inside(dir, parent))
    {
        return Err(Error::msg(format!(
            "path outside workspace: {}",
            request.dest
        )));
    }
    make(app, dir, &file, request, &dest, reporter).await
}

/// Exports the deck `file` (in the workspace `dir`) as `request` asks, to `dest`, telling
/// `reporter` how far it is; what it made, in words. The exports are what they have always been
/// for the agent: every shown slide (every slide, hidden or not, as images, and the whole deck
/// as it is as HTML), with notes. Like the app's, each works from one snapshot of the deck (see
/// [`Snapshot`]). They run beside the app's one export (see [`Job::unguarded`]) and neither
/// holds the other up; only a video waits its turn, as one is recorded at a time, whoever asked
/// (see [`crate::export_job::recording`]).
async fn make(
    app: &AppHandle,
    dir: &Path,
    file: &Path,
    request: &Request,
    dest: &Path,
    reporter: &Reporter,
) -> Result<String> {
    let job = Job::unguarded(|progress: Progress| reporter.say(&progress_words(progress)));
    let job = &job;
    let pick = match request.format {
        Format::Html | Format::Images => Pick::Whole,
        Format::Pdf | Format::Pptx | Format::Video => Pick::Shown,
    };
    let snapshot = Snapshot::take(file, pick)?.within(Some(dir));
    let made = match request.format {
        Format::Html => {
            html(snapshot, dest, true, job).await?;
            None
        }
        Format::Pdf => {
            pdf::export(app, &snapshot, dest, job).await?;
            None
        }
        Format::Pptx => {
            let options = crate::pptx::Options::of(request.pptx_slides.unwrap_or_default());
            crate::pptx::export(app, &snapshot, dest, options, job).await?;
            None
        }
        Format::Video => {
            let options = request
                .video
                .unwrap_or(crate::narration::timeline::DEFAULTS);
            video::export(app, &snapshot, dest, options, job).await?;
            None
        }
        Format::Images => Some(images(app, &snapshot, dest, &ImageOptions::default(), job).await?),
    };
    Ok(report(request, made, dest))
}

/// Writes the slides of `snapshot` to `dest` as one HTML file that stands on its own (see
/// [`Snapshot::standalone`]), with or without their `notes`, telling `job` it is writing. A
/// failed or cancelled export leaves no file behind, and a file at `dest` as it was.
pub async fn html(snapshot: Snapshot, dest: &Path, notes: bool, job: &Job<'_>) -> Result<()> {
    crate::export_job::write_file(dest, job, move || {
        Ok(snapshot.standalone(notes).into_bytes())
    })
    .await
}

/// What an export made, for the agent: the file and its size, or how many images.
pub fn report(request: &Request, images: Option<usize>, dest: &Path) -> String {
    let what = format!(
        "Exported {} as {} to {}",
        request.path,
        request.format.label(),
        request.dest
    );
    match images {
        Some(n) => format!("{what}/ ({n} image{}).", if n == 1 { "" } else { "s" }),
        None => match std::fs::metadata(dest) {
            Ok(meta) => format!("{what} ({}).", size(meta.len())),
            Err(_) => format!("{what}."),
        },
    }
}

/// A file size in words.
fn size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} bytes")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{:.1} MB", b / KB / KB)
    }
}

/// What kind of file a slide image is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    #[default]
    Png,
    Jpeg,
}

impl ImageFormat {
    /// The extension its files are saved with.
    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
        }
    }
}

/// The image sizes offered, as multiples of the slides' canvas width. Every image has the
/// pixels its scale says. How much detail is in them depends on the platform: macOS draws the
/// slide again at the size asked for, so 2× and 3× show finer detail; on Windows and Linux a
/// capture has no more pixels than the export's window shows (at most 80% of the screen, see
/// [`export_window::capture`]) and is stretched to the size, so a larger scale there is a
/// larger image, not a sharper one.
pub const IMAGE_SCALES: [f64; 4] = [0.5, 1.0, 2.0, 3.0];
/// The most a JPEG keeps of the picture, and the scale its quality is on.
const MAX_QUALITY: f64 = 100.0;
/// The longest side a JPEG file can have.
const JPEG_MAX_PX: u32 = u16::MAX as u32;

/// How slide images are made, as the export dialog chose.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageOptions {
    /// The slides that get an image, as the dialog chose them (see [`Pick::of`]); the export
    /// itself is handed their [`Snapshot`].
    pub slides: Option<Vec<ExportSlide>>,
    pub format: ImageFormat,
    /// How much of the picture a JPEG keeps, 1 to 100; a PNG keeps all of it.
    pub quality: f64,
    /// How many image pixels a slide pixel gets, one of [`IMAGE_SCALES`]: an image is the
    /// canvas width times this wide (with the detail the platform's capture has, see there).
    pub scale: f64,
}

impl Default for ImageOptions {
    /// Every shown slide as a PNG the slides' own size.
    fn default() -> Self {
        ImageOptions {
            slides: None,
            format: ImageFormat::Png,
            quality: 90.0,
            scale: 1.0,
        }
    }
}

impl ImageOptions {
    pub fn check(&self) -> Result<()> {
        if !IMAGE_SCALES.contains(&self.scale) {
            return Err(Error::msg(format!(
                "unsupported image scale: {}",
                self.scale
            )));
        }
        if self.format == ImageFormat::Jpeg && !(1.0..=MAX_QUALITY).contains(&self.quality) {
            return Err(Error::msg(format!(
                "JPEG quality must be 1 to {MAX_QUALITY}"
            )));
        }
        Ok(())
    }

    /// How wide the images of slides `canvas` pixels wide are: the canvas times the scale,
    /// within the size limit.
    pub fn width(&self, canvas: u32) -> u32 {
        (f64::from(canvas) * self.scale)
            .round()
            .clamp(1.0, f64::from(crate::size::MAX_PX)) as u32
    }

    /// The size of the images of slides `canvas` (w, h) pixels: [`ImageOptions::width`] wide, in
    /// the slides' shape.
    pub fn size(&self, canvas: (u32, u32)) -> (u32, u32) {
        let width = self.width(canvas.0);
        let height = f64::from(width) * f64::from(canvas.1) / f64::from(canvas.0.max(1));
        (width, (height.round() as u32).max(1))
    }

    /// The quality as the JPEG encoder takes it.
    fn jpeg_quality(&self) -> u8 {
        self.quality.round().clamp(1.0, MAX_QUALITY) as u8
    }
}

/// Saves the slides of `snapshot` (the deck as the export holds it, see
/// [`crate::export_snapshot`]) in `dir` as `slide-NN.png` or `slide-NN.jpg`, as `options` say,
/// numbered from 1 in the deck's order, each the slides' canvas width times the scale, every
/// animation finished, telling `job` after each. A slide is shown by its place in the
/// snapshot's page, so one without an id, or with the id of another, has its image like any
/// other. Images of the same kind an earlier export left there are replaced. How many it saved;
/// a cancelled or failed export leaves none of them (see [`RunImages`]).
pub async fn images(
    app: &AppHandle,
    snapshot: &Snapshot,
    dir: &Path,
    options: &ImageOptions,
    job: &Job<'_>,
) -> Result<usize> {
    options.check()?;
    if snapshot.is_empty() {
        return Err(Error::msg(crate::export_job::NO_SLIDES));
    }
    job.check()?;
    let mut run = RunImages::in_dir(dir)?;
    let canvas = snapshot.canvas();
    let size = options.size(canvas);
    let (format, quality) = (options.format, options.jpeg_quality());
    remove_old_images(dir, format);
    let count = snapshot.len();
    let served = snapshot.serve();
    let (window, signals) = render::open_served(app, &served, canvas)?;
    let mut helper = export_window::Helper {
        window: &window,
        signals,
        task: TASK,
    };
    let saved = async {
        job.unless_cancelled(helper.answer("ready")).await?;
        for (i, index) in snapshot.indexes().iter().enumerate() {
            job.report(Phase::Slides, i, count);
            job.check()?;
            let shown = render::show_at(&mut helper, *index).await?;
            let (rect, viewport) = export_window::geometry(&shown)?;
            // The fitted slide sits at a fraction of a point; keep its edge, which blends
            // with the page around it, out of the image, which is stretched over the slide.
            let rect = export_window::inside_whole_points(rect);
            let png = export_window::capture(helper.window, rect, viewport, size.0).await?;
            let image = tauri::async_runtime::spawn_blocking(move || {
                image_file(png, size, format, quality)
            })
            .await
            .map_err(|e| Error::msg(format!("cannot save the slide image: {e}")))??;
            let name = crate::files::slide_image_name(i, count, format.extension());
            run.save(&name, &image)?;
        }
        job.report(Phase::Slides, count, count);
        // Cancelled as the last image was saved is cancelled all the same.
        job.check()?;
        Ok::<usize, Error>(count)
    }
    .await;
    let _ = window.destroy();
    let saved = saved?;
    run.keep();
    Ok(saved)
}

/// The images one export has saved in its folder. Unless the export gets to keep them
/// ([`RunImages::keep`]), they are removed again when this is dropped: a cancelled or failed
/// export leaves none of its images behind, and not the folder either when it made it.
/// Whatever else is in the folder stays, and the folder with it.
struct RunImages {
    dir: PathBuf,
    /// Whether the folder was made for this export.
    made_dir: bool,
    saved: Vec<PathBuf>,
    kept: bool,
}

impl RunImages {
    /// For images in `dir`, which is made if it is not there.
    fn in_dir(dir: &Path) -> Result<RunImages> {
        let made_dir = !dir.exists();
        std::fs::create_dir_all(dir)?;
        Ok(RunImages {
            dir: dir.to_path_buf(),
            made_dir,
            saved: Vec::new(),
            kept: false,
        })
    }

    /// Saves `image` as `name` in the folder.
    fn save(&mut self, name: &str, image: &[u8]) -> Result<()> {
        let path = self.dir.join(name);
        // Counted before it is written: a file half written is the export's too.
        self.saved.push(path.clone());
        Ok(std::fs::write(path, image)?)
    }

    /// The export worked: its images stay.
    fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for RunImages {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        for image in &self.saved {
            let _ = std::fs::remove_file(image);
        }
        if self.made_dir {
            // Only an empty folder can be removed this way.
            let _ = std::fs::remove_dir(&self.dir);
        }
    }
}

/// The file of a slide image: the captured `png` as `format`, `size` (w, h) pixels. A capture
/// of another size is stretched over it: one with fewer pixels (a snapshot of the window has no
/// more than the screen shows, see [`export_window::capture`]), and one a few pixels off the
/// slide's shape, as its edge was left out (see [`export_window::inside_whole_points`]). So the
/// images are the size asked for on every platform and screen.
fn image_file(png: Vec<u8>, size: (u32, u32), format: ImageFormat, quality: u8) -> Result<Vec<u8>> {
    if format == ImageFormat::Png && png_size(&png) == Some(size) {
        return Ok(png);
    }
    let image = capture::stretch(&capture::decode_png(&png)?, size.0, size.1);
    match format {
        ImageFormat::Png => capture::encode_png(&image),
        ImageFormat::Jpeg => encode_jpeg(&image, quality),
    }
}

/// The width and height the PNG `bytes` say they have, from the header every PNG starts with.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    let header = bytes.strip_prefix(SIGNATURE)?;
    if header.get(4..8)? != b"IHDR" {
        return None;
    }
    let side = |at: usize| Some(u32::from_be_bytes(header.get(at..at + 4)?.try_into().ok()?));
    Some((side(8)?, side(12)?))
}

/// `image` as a JPEG of `quality` (1 to 100). A JPEG has no transparency: what is see-through
/// shows white behind it.
pub fn encode_jpeg(image: &capture::Image, quality: u8) -> Result<Vec<u8>> {
    let failed = |e: &dyn std::fmt::Display| Error::msg(format!("cannot encode the JPEG: {e}"));
    if image.width == 0
        || image.height == 0
        || image.width > JPEG_MAX_PX
        || image.height > JPEG_MAX_PX
    {
        return Err(failed(&format!(
            "{}×{} pixels is not a size a JPEG can have",
            image.width, image.height
        )));
    }
    let rgb: Vec<u8> = image
        .rgba
        .chunks_exact(4)
        .flat_map(|px| {
            let alpha = u32::from(px[3]);
            [px[0], px[1], px[2]]
                .map(|c| ((u32::from(c) * alpha + 255 * (255 - alpha) + 127) / 255) as u8)
        })
        .collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality.clamp(1, 100))
        .encode(
            &rgb,
            image.width as u16,
            image.height as u16,
            jpeg_encoder::ColorType::Rgb,
        )
        .map_err(|e| failed(&e))?;
    Ok(out)
}

/// Removes the `slide-NN` images of the kind `format` an earlier export left in `dir`, so a
/// deck with fewer slides leaves none of its old ones behind. Images of the other kind are
/// not this export's to remove: the agent's export, which makes PNGs into a folder it may be
/// told to write over, has only ever removed PNGs.
fn remove_old_images(dir: &Path, format: ImageFormat) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if crate::files::is_slide_image_name(name, &[format.extension()]) {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[tokio::test]
    async fn the_html_export_writes_a_whole_file_or_none() {
        let ws = workspace();
        let file = ws.write(
            "talk/deck.html",
            "<main class=\"deck\"><section class=\"slide\" id=\"a\">A</section>\
             <section class=\"slide\" id=\"b\">B</section></main>",
        );
        let dest = ws.join("talk/Talk.html");
        let names = || {
            let mut names: Vec<String> = std::fs::read_dir(ws.join("talk"))
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        let loaded = crate::deck::load(&file).unwrap();
        let only_b = [ExportSlide::of(&loaded, 1)];
        let of = |pick| Snapshot::take(&file, pick).unwrap();

        let heard = std::sync::Mutex::new(Vec::new());
        let job = Job::unguarded(|p: Progress| heard.lock().unwrap().push(p));
        html(of(Pick::Listed(&only_b)), &dest, true, &job)
            .await
            .unwrap();
        let written = std::fs::read_to_string(&dest).unwrap();
        assert!(written.contains("id=\"b\"") && !written.contains("id=\"a\""));
        assert_eq!(
            *heard.lock().unwrap(),
            [Progress {
                phase: Phase::Writing,
                done: 0,
                total: 0
            }]
        );

        // Cancelled while it writes: the file there stays as it was, with nothing beside it.
        let cancelled = Job::cancelling(|p| p.phase == Phase::Writing);
        let error = html(of(Pick::Whole), &dest, true, &cancelled)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), crate::export_job::CANCELLED);
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), written);
        // An export of no slides does not get as far as a file.
        let error = Snapshot::take(&file, Pick::Listed(&[])).err().unwrap();
        assert_eq!(error.to_string(), "no slides to export");
        assert_eq!(names(), ["Talk.html", "deck.html"]);

        // The agent's export is the whole deck as it is, with the runtime current.
        html(of(Pick::Whole), &dest, true, &Job::silent())
            .await
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&dest).unwrap(),
            crate::html::ensure_runtime(&std::fs::read_to_string(&file).unwrap())
        );
    }

    #[tokio::test]
    async fn the_html_export_is_of_the_deck_as_it_was_when_the_export_started() {
        let ws = workspace();
        let slides = |ids: &[&str]| {
            let slides: String = ids
                .iter()
                .map(|id| format!("<section class=\"slide\" id=\"{id}\">Slide-{id}</section>"))
                .collect();
            format!("<main class=\"deck\">{slides}</main>")
        };
        let file = ws.write("talk/deck.html", slides(&["a", "b", "c"]));
        let loaded = crate::deck::load(&file).unwrap();
        let only_b = [ExportSlide::of(&loaded, 1)];
        let snapshot = Snapshot::take(&file, Pick::Listed(&only_b)).unwrap();
        // The deck changes before the file is written: a slide goes in at the front.
        std::fs::write(&file, slides(&["n", "a", "b", "c"])).unwrap();
        let dest = ws.join("talk/Talk.html");
        html(snapshot, &dest, true, &Job::silent()).await.unwrap();
        let written = std::fs::read_to_string(&dest).unwrap();
        assert!(written.contains("Slide-b"), "{written}");
        for other in ["Slide-a", "Slide-c", "Slide-n"] {
            assert!(!written.contains(other), "{other} is in {written}");
        }
    }

    fn workspace() -> TempDir {
        let ws = TempDir::canonical("export");
        std::fs::create_dir_all(ws.join("talk")).unwrap();
        std::fs::write(ws.join("talk/deck.html"), "<main class=\"deck\"></main>").unwrap();
        ws
    }

    fn request(format: Format) -> Request {
        Request {
            path: "talk/deck.html".into(),
            format,
            dest: "talk/exports/Talk.pdf".into(),
            video: None,
            pptx_slides: None,
        }
    }

    #[test]
    fn formats_are_the_export_dialogs() {
        for format in Format::ALL {
            assert_eq!(Format::parse(format.name()).unwrap(), format);
            let json = serde_json::to_string(&format).unwrap();
            assert_eq!(json, format!("\"{}\"", format.name()));
        }
        assert_eq!(Format::parse(" PDF ").unwrap(), Format::Pdf);
        let error = Format::parse("gif").unwrap_err().to_string();
        assert_eq!(error, "format is one of html, pdf, pptx, video, images");
        assert_eq!(Format::Video.extension(), Some("mp4"));
        assert_eq!(Format::Images.extension(), None);
    }

    #[test]
    fn exports_go_next_to_the_deck_named_after_its_title() {
        let ws = workspace();
        let dest = |format| destination(&ws, "talk/deck.html", "Q3: Plans?", format, None, false);
        assert_eq!(dest(Format::Pdf).unwrap(), "talk/exports/Q3 Plans.pdf");
        assert_eq!(dest(Format::Pptx).unwrap(), "talk/exports/Q3 Plans.pptx");
        assert_eq!(dest(Format::Video).unwrap(), "talk/exports/Q3 Plans.mp4");
        assert_eq!(dest(Format::Html).unwrap(), "talk/exports/Q3 Plans.html");
        assert_eq!(dest(Format::Images).unwrap(), "talk/exports/Q3 Plans");
        assert!(ws.join("talk/exports").is_dir(), "its folder is made");
        let untitled = destination(&ws, "deck.html", "", Format::Pdf, None, false);
        assert_eq!(untitled.unwrap(), "exports/presentation.pdf");
    }

    #[test]
    fn a_named_destination_gets_the_formats_extension() {
        let ws = workspace();
        let dest =
            |format, dest| destination(&ws, "talk/deck.html", "T", format, Some(dest), false);
        assert_eq!(dest(Format::Pdf, "out/handout").unwrap(), "out/handout.pdf");
        assert_eq!(
            dest(Format::Pdf, "./out/handout.PDF").unwrap(),
            "out/handout.PDF"
        );
        assert_eq!(dest(Format::Images, "out/pics").unwrap(), "out/pics");
        let wrong = dest(Format::Video, "out/talk.mov").unwrap_err().to_string();
        assert_eq!(wrong, "an MP4 video export is a .mp4 file, not .mov");
    }

    #[test]
    fn a_destination_stays_in_the_workspace() {
        let ws = workspace();
        for dest in ["../out.pdf", "/tmp/out.pdf", "talk/../../out.pdf", "."] {
            let found = destination(&ws, "talk/deck.html", "T", Format::Pdf, Some(dest), false);
            assert!(found.is_err(), "{dest} was allowed");
        }
        #[cfg(unix)]
        {
            let outside = TempDir::canonical("export");
            std::os::unix::fs::symlink(&outside, ws.join("link")).unwrap();
            let found = destination(
                &ws,
                "talk/deck.html",
                "T",
                Format::Pdf,
                Some("link/a.pdf"),
                false,
            );
            assert!(found.unwrap_err().to_string().contains("outside workspace"));
        }
    }

    #[test]
    fn an_existing_export_is_replaced_only_when_asked() {
        let ws = workspace();
        std::fs::write(ws.join("talk.pdf"), "old").unwrap();
        let dest = |overwrite| {
            destination(
                &ws,
                "talk/deck.html",
                "T",
                Format::Pdf,
                Some("talk.pdf"),
                overwrite,
            )
        };
        assert!(dest(false)
            .unwrap_err()
            .to_string()
            .contains("overwrite: true"));
        assert_eq!(dest(true).unwrap(), "talk.pdf");
        std::fs::create_dir_all(ws.join("dir.pdf")).unwrap();
        let folder = destination(
            &ws,
            "talk/deck.html",
            "T",
            Format::Pdf,
            Some("dir.pdf"),
            true,
        );
        assert!(folder.is_err(), "a folder is not replaced by a file");
    }

    #[test]
    fn the_deck_itself_is_never_overwritten() {
        let ws = workspace();
        let found = destination(
            &ws,
            "talk/deck.html",
            "T",
            Format::Html,
            Some("talk/deck.html"),
            true,
        );
        assert!(found.unwrap_err().to_string().contains("the deck itself"));
    }

    #[test]
    fn images_go_in_an_empty_folder_unless_asked() {
        let ws = workspace();
        let dest = |rel, overwrite| {
            destination(
                &ws,
                "talk/deck.html",
                "T",
                Format::Images,
                Some(rel),
                overwrite,
            )
        };
        std::fs::create_dir_all(ws.join("empty")).unwrap();
        assert_eq!(dest("empty", false).unwrap(), "empty");
        assert!(dest("talk", false).is_err());
        assert_eq!(dest("talk", true).unwrap(), "talk");
        assert!(
            dest("talk/deck.html", true).is_err(),
            "a file is not a folder"
        );
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn old_slide_images_of_the_same_kind_are_removed_and_nothing_else() {
        let ws = TempDir::canonical("export");
        let fill = || {
            for name in [
                "slide-01.png",
                "slide-12.png",
                "slide-03.jpg",
                "slide-.png",
                "slide-a.png",
                "slide-01.gif",
                "notes.png",
            ] {
                std::fs::write(ws.join(name), "x").unwrap();
            }
        };
        // The agent's export makes PNGs: it removes the PNGs there, and no JPEG.
        fill();
        remove_old_images(&ws, ImageOptions::default().format);
        assert_eq!(
            names_in(&ws),
            [
                "notes.png",
                "slide-.png",
                "slide-01.gif",
                "slide-03.jpg",
                "slide-a.png"
            ]
        );
        fill();
        remove_old_images(&ws, ImageFormat::Jpeg);
        assert_eq!(
            names_in(&ws),
            [
                "notes.png",
                "slide-.png",
                "slide-01.gif",
                "slide-01.png",
                "slide-12.png",
                "slide-a.png"
            ]
        );
    }

    #[test]
    fn a_cancelled_or_failed_image_export_leaves_none_of_its_images() {
        let ws = TempDir::canonical("export");
        // A folder made for the export goes with its images.
        let dir = ws.join("Talk");
        let mut run = RunImages::in_dir(&dir).unwrap();
        run.save("slide-01.png", b"one").unwrap();
        run.save("slide-02.png", b"two").unwrap();
        assert_eq!(names_in(&dir), ["slide-01.png", "slide-02.png"]);
        drop(run);
        assert!(!dir.exists(), "nothing is left of it");

        // A folder that was there stays, with what else is in it.
        let old = ws.join("pics");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("notes.txt"), "mine").unwrap();
        std::fs::write(old.join("slide-09.jpg"), "earlier").unwrap();
        let mut run = RunImages::in_dir(&old).unwrap();
        run.save("slide-01.png", b"one").unwrap();
        // An image that could not be written whole is the export's too.
        assert!(run.save("gone/slide-02.png", b"two").is_err());
        drop(run);
        assert_eq!(names_in(&old), ["notes.txt", "slide-09.jpg"]);
        let empty = ws.join("empty");
        std::fs::create_dir(&empty).unwrap();
        drop(RunImages::in_dir(&empty).unwrap());
        assert!(empty.is_dir(), "it was not made for the export");
        // A folder made for the export that something else was put in stays.
        let shared = ws.join("shared");
        let mut run = RunImages::in_dir(&shared).unwrap();
        run.save("slide-01.png", b"one").unwrap();
        std::fs::write(shared.join("other.txt"), "x").unwrap();
        drop(run);
        assert_eq!(names_in(&shared), ["other.txt"]);

        // An export that worked keeps its images.
        let done = ws.join("Done");
        let mut run = RunImages::in_dir(&done).unwrap();
        run.save("slide-01.png", b"one").unwrap();
        run.keep();
        assert_eq!(names_in(&done), ["slide-01.png"]);
    }

    #[test]
    fn video_options_travel_with_the_request() {
        let mut sent = request(Format::Video);
        sent.video = Some(video::Options {
            fps: 60,
            ..crate::narration::timeline::DEFAULTS
        });
        let json = serde_json::to_string(&sent).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), sent);
        let plain: Request =
            serde_json::from_str(r#"{"path":"deck.html","format":"pdf","dest":"deck.pdf"}"#)
                .unwrap();
        assert_eq!(plain.video, None);
        assert_eq!(plain.pptx_slides, None);
        assert!(!json.contains("pptx_slides"), "{json}");

        let mut pictures = request(Format::Pptx);
        pictures.pptx_slides = Some(crate::pptx::Slides::Pictures);
        let json = serde_json::to_string(&pictures).unwrap();
        assert!(json.contains(r#""pptx_slides":"pictures""#), "{json}");
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), pictures);
    }

    #[test]
    fn says_how_far_an_export_is() {
        let at = |phase, done, total| progress_words(Progress { phase, done, total });
        assert_eq!(
            at(Phase::Narration, 3, 12),
            "Saying the narration: 3 of 12 slides done"
        );
        assert_eq!(
            at(Phase::Video, 18_900, 75_600),
            "Recording the video: frame 18900 of 75600 (25%)"
        );
        assert_eq!(
            at(Phase::Video, 0, 0),
            "Recording the video: frame 0 of 0 (0%)"
        );
        // More frames than a u32 holds a hundredfold of.
        assert!(at(Phase::Video, u32::MAX, u32::MAX).ends_with("(100%)"));
        assert_eq!(at(Phase::Slides, 2, 9), "Exporting the slides: 2 of 9 done");
        assert_eq!(at(Phase::Pictures, 1, 4), "Capturing pictures: 1 of 4 done");
        assert_eq!(at(Phase::Writing, 0, 0), "Writing the file");
    }

    #[test]
    fn reads_image_options_from_the_frontend() {
        let parsed: ImageOptions = serde_json::from_str(
            r##"{"slides":[{"id":"a","index":0,"hash":"h1"},{"id":"#3","index":2,"hash":"h3"}],"format":"jpeg","quality":80,"scale":0.5}"##,
        )
        .unwrap();
        let chosen = |id: &str, index, hash: &str| ExportSlide {
            id: id.into(),
            index,
            hash: hash.into(),
        };
        assert_eq!(
            parsed,
            ImageOptions {
                slides: Some(vec![chosen("a", 0, "h1"), chosen("#3", 2, "h3")]),
                format: ImageFormat::Jpeg,
                quality: 80.0,
                scale: 0.5,
            }
        );
        let every: ImageOptions =
            serde_json::from_str(r#"{"slides":null,"format":"png","quality":90,"scale":2}"#)
                .unwrap();
        assert_eq!(every.slides, None);
        assert_eq!((every.format, every.scale), (ImageFormat::Png, 2.0));
        // Left out, an option is what the images have always been.
        let plain: ImageOptions = serde_json::from_str("{}").unwrap();
        assert_eq!(plain, ImageOptions::default());
        assert_eq!((plain.format, plain.scale), (ImageFormat::Png, 1.0));
        assert!(serde_json::from_str::<ImageOptions>(r#"{"format":"gif"}"#).is_err());
        // Slides are named as the deck had them, never by a bare id.
        assert!(serde_json::from_str::<ImageOptions>(r#"{"slides":["a"]}"#).is_err());
    }

    fn image_options(format: ImageFormat, quality: f64, scale: f64) -> ImageOptions {
        ImageOptions {
            slides: None,
            format,
            quality,
            scale,
        }
    }

    #[test]
    fn only_the_offered_image_sizes_and_qualities_are_accepted() {
        for scale in IMAGE_SCALES {
            assert!(image_options(ImageFormat::Png, 90.0, scale).check().is_ok());
        }
        for scale in [0.0, 0.25, 1.5, 4.0, -1.0, f64::NAN, f64::INFINITY] {
            let error = image_options(ImageFormat::Png, 90.0, scale)
                .check()
                .unwrap_err()
                .to_string();
            assert!(error.starts_with("unsupported image scale: "), "{error}");
        }
        for quality in [1.0, 50.5, 100.0] {
            assert!(image_options(ImageFormat::Jpeg, quality, 1.0)
                .check()
                .is_ok());
        }
        for quality in [0.0, 0.9, 100.1, -5.0, f64::NAN] {
            let error = image_options(ImageFormat::Jpeg, quality, 1.0)
                .check()
                .unwrap_err()
                .to_string();
            assert_eq!(error, "JPEG quality must be 1 to 100");
        }
        // A PNG has no quality to get wrong.
        assert!(image_options(ImageFormat::Png, 0.0, 1.0).check().is_ok());
        assert!(ImageOptions::default().check().is_ok());
    }

    #[test]
    fn images_are_the_canvas_width_times_the_scale_within_the_size_limit() {
        let width = |canvas, scale| image_options(ImageFormat::Png, 90.0, scale).width(canvas);
        assert_eq!(width(1920, 1.0), 1920);
        assert_eq!(width(1920, 0.5), 960);
        assert_eq!(width(1920, 2.0), 3840);
        assert_eq!(width(1920, 3.0), 5760);
        assert_eq!(width(1081, 0.5), 541, "rounded");
        assert_eq!(width(4000, 3.0), crate::size::MAX_PX);
        assert_eq!(width(1, 0.5), 1);
        assert_eq!(width(0, 1.0), 1);
        // As the agent's images have always been.
        assert_eq!(
            ImageOptions::default().width(1280),
            capture::slide_image_width(Some(1280))
        );
    }

    #[test]
    fn image_files_are_named_by_their_kind() {
        assert_eq!(ImageFormat::Png.extension(), "png");
        assert_eq!(ImageFormat::Jpeg.extension(), "jpg");
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            let name = crate::files::slide_image_name(0, 3, format.extension());
            assert!(crate::files::is_slide_image_name(
                &name,
                &[format.extension()]
            ));
        }
        assert_eq!(
            image_options(ImageFormat::Jpeg, 79.6, 1.0).jpeg_quality(),
            80
        );
    }

    /// A picture with detail in it: a diagonal gradient with a dark square.
    fn picture(width: u32, height: u32) -> capture::Image {
        let rgba = (0..height)
            .flat_map(|y| {
                (0..width).flat_map(move |x| {
                    let dark = (4..12).contains(&x) && (4..12).contains(&y);
                    let v = if dark {
                        20
                    } else {
                        ((x * 5 + y * 3) % 256) as u8
                    };
                    [v, 255 - v, (x * 7 % 256) as u8, 255]
                })
            })
            .collect();
        capture::Image {
            width,
            height,
            rgba,
        }
    }

    /// The size a JPEG says it has, in its frame header, and its component count.
    fn jpeg_frame(bytes: &[u8]) -> Option<(u32, u32, u8)> {
        let mut at = 2;
        while at + 4 <= bytes.len() {
            assert_eq!(bytes[at], 0xff, "a marker at {at}");
            let marker = bytes[at + 1];
            let length = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
            if (0xc0..=0xc2).contains(&marker) {
                let be = |i: usize| u32::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
                return Some((be(at + 7), be(at + 5), bytes[at + 9]));
            }
            at += 2 + length;
        }
        None
    }

    #[test]
    fn encodes_jpegs_of_the_images_size_smaller_at_lower_quality() {
        let image = picture(64, 36);
        let fine = encode_jpeg(&image, 95).unwrap();
        let coarse = encode_jpeg(&image, 20).unwrap();
        for jpeg in [&fine, &coarse] {
            assert_eq!(jpeg[..2], [0xff, 0xd8], "starts a JPEG");
            assert_eq!(jpeg[jpeg.len() - 2..], [0xff, 0xd9], "and ends it");
            assert_eq!(jpeg_frame(jpeg), Some((64, 36, 3)), "RGB of its size");
        }
        assert!(
            coarse.len() < fine.len(),
            "{} vs {}",
            coarse.len(),
            fine.len()
        );
        // Odd sizes too, and sizes a JPEG cannot have are refused.
        assert_eq!(
            jpeg_frame(&encode_jpeg(&picture(13, 7), 90).unwrap()),
            Some((13, 7, 3))
        );
        let empty = capture::Image {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        let error = encode_jpeg(&empty, 90).unwrap_err().to_string();
        assert!(error.starts_with("cannot encode the JPEG"), "{error}");
        let long = capture::Image {
            width: JPEG_MAX_PX + 1,
            height: 1,
            rgba: vec![0; (JPEG_MAX_PX as usize + 1) * 4],
        };
        assert!(encode_jpeg(&long, 90).is_err());
    }

    #[test]
    fn a_jpeg_shows_white_behind_what_is_see_through() {
        let flat = |px: [u8; 4]| capture::Image {
            width: 16,
            height: 16,
            rgba: px.repeat(256),
        };
        // Black that is fully see-through is white; the same file as white itself.
        let clear = encode_jpeg(&flat([0, 0, 0, 0]), 90).unwrap();
        assert_eq!(clear, encode_jpeg(&flat([255, 255, 255, 255]), 90).unwrap());
        assert_ne!(clear, encode_jpeg(&flat([0, 0, 0, 255]), 90).unwrap());
        // Half see-through black is mid grey.
        let half = encode_jpeg(&flat([0, 0, 0, 128]), 90).unwrap();
        assert_eq!(half, encode_jpeg(&flat([127, 127, 127, 255]), 90).unwrap());
    }

    #[test]
    fn images_have_the_slides_shape_at_every_scale() {
        let size = |canvas, scale| image_options(ImageFormat::Png, 90.0, scale).size(canvas);
        assert_eq!(size((1920, 1080), 1.0), (1920, 1080));
        assert_eq!(size((1920, 1080), 0.5), (960, 540));
        assert_eq!(size((1280, 720), 3.0), (3840, 2160));
        assert_eq!(size((1000, 333), 0.5), (500, 167));
        assert_eq!(size((8000, 2), 0.5), (4000, 1));
        // Held to the size limit, the shape stays.
        assert_eq!(size((8000, 4000), 2.0), (10_000, 5000));
    }

    #[test]
    fn a_capture_becomes_the_image_file_asked_for() {
        let image = picture(40, 20);
        let png = capture::encode_png(&image).unwrap();
        assert_eq!(png_size(&png), Some((40, 20)));
        assert_eq!(png_size(b"not a png"), None);
        assert_eq!(png_size(&png[..12]), None);
        let size_of = |png: &[u8]| {
            let decoded = capture::decode_png(png).unwrap();
            (decoded.width, decoded.height)
        };

        // A capture of the size asked is saved as it came.
        let same = image_file(png.clone(), (40, 20), ImageFormat::Png, 90).unwrap();
        assert_eq!(same, png);
        // One with fewer pixels, as a window snapshot is at a larger scale, is stretched.
        let larger = image_file(png.clone(), (80, 40), ImageFormat::Png, 90).unwrap();
        assert_eq!(size_of(&larger), (80, 40));
        // One whose edge was left out (1920×1077 of a 1920×1080 slide, say) fills the slide's
        // shape, as a PNG and as a JPEG.
        let trimmed = capture::encode_png(&picture(40, 18)).unwrap();
        let whole = image_file(trimmed.clone(), (40, 20), ImageFormat::Png, 90).unwrap();
        assert_eq!(size_of(&whole), (40, 20));
        let whole = image_file(trimmed, (80, 40), ImageFormat::Jpeg, 80).unwrap();
        assert_eq!(jpeg_frame(&whole), Some((80, 40, 3)));
        let jpeg = image_file(png.clone(), (40, 20), ImageFormat::Jpeg, 80).unwrap();
        assert_eq!(jpeg_frame(&jpeg), Some((40, 20, 3)));
        let large_jpeg = image_file(png, (120, 60), ImageFormat::Jpeg, 80).unwrap();
        assert_eq!(jpeg_frame(&large_jpeg), Some((120, 60, 3)));
        assert!(image_file(b"junk".to_vec(), (40, 20), ImageFormat::Jpeg, 80).is_err());
    }

    #[test]
    fn reports_what_it_made() {
        let ws = TempDir::canonical("export");
        let file = ws.join("a.pdf");
        std::fs::write(&file, vec![0u8; 2048]).unwrap();
        let pdf = request(Format::Pdf);
        assert_eq!(
            report(&pdf, None, &file),
            "Exported talk/deck.html as a PDF to talk/exports/Talk.pdf (2.0 KB)."
        );
        let mut images = request(Format::Images);
        images.dest = "out".into();
        assert_eq!(
            report(&images, Some(1), &ws),
            "Exported talk/deck.html as slide images to out/ (1 image)."
        );
        assert_eq!(size(10), "10 bytes");
        assert_eq!(size(3 * 1024 * 1024), "3.0 MB");
    }
}
