//! `slopslide --export-smoke <deck.html> <out dir> [text…]`: runs every export the app offers
//! with the real webview of the platform and checks each result: PDF, PowerPoint (and its
//! import back), MP4 video (animated and still), slide images, the agent's slide renders (with
//! every animation finished, and a moment after each slide shows), and the standalone HTML
//! deck, which is then opened again. Then:
//!
//! - the exports of some of the slides (a hidden one among them, a shown one left out), at
//!   another size;
//! - each export cancelled on its way, which must leave no file, and no image either;
//! - every export of a deck the linter refuses (a slide without an id, two with the same one),
//!   from a folder no window has open;
//! - the HTML file of only a hidden slide, which must show it, and of a deck with comments,
//!   which must have none of them;
//! - exports of a deck that changes once they have started, which must be of the deck as it
//!   was;
//! - the video of a deck with a canvas a script draws frame by frame, which must have every
//!   frame of that slide drawn, and hold the slide the script leaves alone;
//! - exports as runs of a window, as the app starts them: cancelled by their run, abandoned by
//!   their window, and the next one starting at once.
//!
//! CI runs it on every platform (see .github/workflows/ci.yml), as the exports drive platform
//! code no unit test reaches: hidden windows, printing, captures. Locally:
//!
//! ```sh
//! cargo build --manifest-path src-tauri/Cargo.toml --bin slopslides
//! src-tauri/target/debug/slopslides --export-smoke fixtures/export-smoke/deck.html <out dir> \
//!     "Export smoke test" "Shapes and pictures" "Gradient card" "Badge label"
//! ```
//!
//! Exits 0 when every export worked, 1 otherwise, naming what failed on stderr. Each `text`
//! must come through in the PowerPoint file.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Arc;

use tauri::{AppHandle, Manager, RunEvent};

use crate::capture::{self, Image};
use crate::error::{Error, Result};
use crate::export::{ImageFormat, ImageOptions};
use crate::export_job::{self, Job, Phase, Progress, ALREADY_RUNNING, CANCELLED};
use crate::export_snapshot::{ExportSlide, Pick, Snapshot};
use crate::workspace::OpenWorkspace;
use crate::{deck, html, pdf, pptx, protocol, render, video};

pub const FLAG: &str = "--export-smoke";
/// The label the workspace is opened under; no window has it, the exports only need the
/// folder served.
const WORKSPACE_LABEL: &str = "export-smoke";
/// The label the output folder is opened under, to open the exported HTML deck again.
const OUT_LABEL: &str = "export-smoke-out";
/// Each slide's time in the videos: the shortest the export allows keeps the run short.
const VIDEO_SECONDS: f64 = video::MIN_SECONDS;
const VIDEO_FPS: u32 = 24;

/// What to export and where, from the arguments after [`FLAG`].
#[derive(Debug, PartialEq)]
pub struct Args {
    pub deck: PathBuf,
    pub out: PathBuf,
    pub texts: Vec<String>,
}

impl Args {
    pub fn parse(args: &[String]) -> Result<Args> {
        match args {
            [deck, out, texts @ ..] => Ok(Args {
                deck: PathBuf::from(deck),
                out: PathBuf::from(out),
                texts: texts.to_vec(),
            }),
            _ => Err(Error::msg(format!(
                "usage: slopslide {FLAG} <deck.html> <out dir> [text…]"
            ))),
        }
    }
}

/// Runs the exports in an app with no windows of its own, and returns the exit code.
pub fn run(context: tauri::Context<tauri::Wry>, args: &[String]) -> i32 {
    let args = match Args::parse(args) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let mut context = context;
    context.config_mut().app.windows.clear();
    let code = Arc::new(AtomicI32::new(1));
    let result_code = code.clone();
    let app = tauri::Builder::default()
        .manage(OpenWorkspace::default())
        // As the app does (lib.rs): a window that is destroyed ends the export it started.
        .on_window_event(|window, event| export_job::window_event(window.label(), event))
        .register_uri_scheme_protocol("slop", |ctx, request| {
            protocol::handle(ctx.app_handle(), request)
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let exit = match export_all(&handle, &args).await {
                    Ok(()) => {
                        println!("export smoke test passed");
                        0
                    }
                    Err(e) => {
                        eprintln!("export smoke test failed: {e}");
                        1
                    }
                };
                result_code.store(exit, Ordering::SeqCst);
                handle.exit(exit);
            });
            Ok(())
        })
        .build(context);
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            eprintln!("cannot start the app: {e}");
            return 1;
        }
    };
    app.run(|_, event| {
        // Closing an export's hidden window must not end the app; only `exit` does.
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
    code.load(Ordering::SeqCst)
}

async fn export_all(app: &AppHandle, args: &Args) -> Result<()> {
    let file = std::path::absolute(&args.deck)?.canonicalize()?;
    let folder = deck::folder(&file).to_path_buf();
    app.state::<OpenWorkspace>()
        .set(WORKSPACE_LABEL, Some(folder));
    std::fs::create_dir_all(&args.out)?;
    let out = args.out.canonicalize()?;
    let loaded = deck::load(&file)?;
    let shown: Vec<String> = loaded
        .slides
        .iter()
        .filter(|s| !s.hidden)
        .map(|s| s.id.clone())
        .collect();
    let canvas = html::slide_size(&deck::read_html(&file)?).pixels();

    step("PDF export", async {
        let pdf_file = out.join("deck.pdf");
        let snapshot = Snapshot::take(&file, Pick::Shown)?;
        pdf::export(app, &snapshot, &pdf_file, &Job::silent()).await?;
        check_pdf(
            &std::fs::read(&pdf_file)?,
            shown.len(),
            pdf::PageSize::of_slides(canvas.0, canvas.1),
        )?;
        Ok(pdf_file)
    })
    .await?;

    let pptx_file = step("PowerPoint export", async {
        let pptx_file = out.join("deck.pptx");
        let options = pptx::Options::of(pptx::Slides::Elements);
        let snapshot = Snapshot::take(&file, Pick::Shown)?;
        pptx::export(app, &snapshot, &pptx_file, options, &Job::silent()).await?;
        check_pptx(&std::fs::read(&pptx_file)?, shown.len(), &args.texts)?;
        Ok(pptx_file)
    })
    .await?;

    step("PowerPoint export (pictures)", async {
        let pictures_file = out.join("deck-pictures.pptx");
        let options = pptx::Options::of(pptx::Slides::Pictures);
        let snapshot = Snapshot::take(&file, Pick::Shown)?;
        pptx::export(app, &snapshot, &pictures_file, options, &Job::silent()).await?;
        let bytes = std::fs::read(&pictures_file)?;
        check_pptx(&bytes, shown.len(), &[])?;
        check_pptx_pictures(&bytes, shown.len(), canvas)?;
        Ok(pictures_file)
    })
    .await?;

    step("PowerPoint import", async {
        let import_root = out.join("imported");
        std::fs::create_dir_all(&import_root)?;
        let imported = pptx::import(&pptx_file, &import_root)?;
        if imported.deck.slides.len() != shown.len() {
            return Err(Error::msg(format!(
                "{} slides back from {}",
                imported.deck.slides.len(),
                shown.len()
            )));
        }
        Ok(PathBuf::from(imported.deck.path))
    })
    .await?;

    for animate in [true, false] {
        let (name, path) = match animate {
            true => ("Video export (animated)", out.join("deck.mp4")),
            false => ("Video export (still)", out.join("deck-still.mp4")),
        };
        step(name, async {
            let options = video::Options {
                seconds_per_slide: VIDEO_SECONDS,
                fps: VIDEO_FPS,
                animate,
                narration: false,
                pause_before: 0.0,
                pause_after: 0.0,
                resolution: 0,
                quality: video::Quality::Standard,
            };
            let snapshot = Snapshot::take(&file, Pick::Shown)?;
            video::export(app, &snapshot, &path, options, &Job::silent()).await?;
            check_mp4(
                &std::fs::read(&path)?,
                &VideoExpect {
                    size: video::video_size(canvas.0, canvas.1, 0),
                    fps: VIDEO_FPS,
                    slides: shown.len(),
                    frames_per_slide: options.frames_per_slide(),
                },
            )?;
            Ok(path)
        })
        .await?;
    }

    step("Slide image export", async {
        let dir = crate::files::create_export_dir(&out, &loaded.title)?;
        let images = slide_images(app, &file, &dir).await?;
        for image in &images {
            check_slide_image(&std::fs::read(image)?, canvas)
                .map_err(|e| Error::msg(format!("{}: {e}", image.display())))?;
        }
        Ok(dir)
    })
    .await?;

    // "Copy screenshot": one slide rendered, put on the clipboard and read back from it.
    step("Slide screenshot", async {
        let first = shown
            .first()
            .ok_or_else(|| Error::msg("the deck shows no slides"))?;
        let png = render::slide_image(app, &file, first).await?;
        check_png(&png, canvas)?;
        let path = out.join("screenshot.png");
        std::fs::write(&path, &png)?;
        let image = capture::decode_png(&png)?;
        crate::clipboard::write_image(&png)?;
        let (width, height, _) = crate::clipboard::read()?
            .pixels
            .ok_or_else(|| Error::msg("the clipboard holds no image after copying one"))?;
        if (width, height) != (image.width as usize, image.height as usize) {
            return Err(Error::msg(format!(
                "copied a {}×{} screenshot, the clipboard holds {width}×{height}",
                image.width, image.height
            )));
        }
        Ok(path)
    })
    .await?;

    step("Slide render", async {
        let dir = out.join("rendered");
        for rendered in check_renders(app, &file, &shown, None, &dir, canvas).await? {
            if !rendered.overflow.is_empty() {
                println!(
                    "  {} overflows: {}",
                    rendered.id,
                    rendered.overflow.join("; ")
                );
            }
        }
        Ok(dir)
    })
    .await?;

    // The same, a moment after each slide shows, with its animations held there.
    step("Slide render at a moment", async {
        let dir = out.join("rendered-at");
        check_renders(app, &file, &shown, Some(0.25), &dir, canvas).await?;
        Ok(dir)
    })
    .await?;

    step("HTML export", async {
        let html_file = out.join("deck-export.html");
        deck::export(&file, &html_file)?;
        check_html_export(&std::fs::read_to_string(&html_file)?, &shown)?;
        // Opened again away from the deck's folder, it must show its slides on its own.
        app.state::<OpenWorkspace>()
            .set(OUT_LABEL, Some(out.clone()));
        let dir = out.join("html-export-slides");
        std::fs::create_dir_all(&dir)?;
        let html_file = html_file.canonicalize()?;
        for image in slide_images(app, &html_file, &dir).await? {
            check_png(&std::fs::read(&image)?, canvas)
                .map_err(|e| Error::msg(format!("{}: {e}", image.display())))?;
        }
        Ok(html_file)
    })
    .await?;

    export_selection(app, &file, &out, &loaded, canvas).await?;
    export_cancelled(app, &file, &out, &loaded).await?;
    export_broken(app, &file, &out, canvas).await?;
    export_odd(app, &out).await?;
    export_scripted(app, &out).await?;
    export_private(app, &file, &out, canvas).await?;
    export_changing(app, &file, &out, canvas).await?;
    export_runs(app, &file, &out).await
}

/// A copy of the deck `file` in the new folder `folder`, its source as `edit` leaves it, with
/// the assets beside it.
fn copy_of(
    file: &Path,
    folder: &Path,
    edit: impl FnOnce(&str) -> Result<String>,
) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    copy_dir(&deck::folder(file).join("assets"), &folder.join("assets"))?;
    let copy = folder.join("deck.html");
    std::fs::write(&copy, edit(&deck::read_html(file)?)?)?;
    Ok(copy.canonicalize()?)
}

/// Copies the folder `from`, if there is one, with all in it to `to`.
fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(from) else {
        return Ok(());
    };
    std::fs::create_dir_all(to)?;
    for entry in entries {
        let path = entry?.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        match path.is_dir() {
            true => copy_dir(&path, &to.join(name))?,
            false => {
                std::fs::copy(&path, to.join(name))?;
            }
        }
    }
    Ok(())
}

/// What a comment on the smoke deck says, which no exported file may hold.
pub const PRIVATE_REMARK: &str = "Smoke remark that stays private";

/// `source` with a comment on its slide `id`, as the app keeps comments: in its block at the
/// end of the deck.
pub fn commented(source: &str, id: &str) -> Result<String> {
    let comment = crate::comments::Comment {
        id: "c1".into(),
        text: PRIVATE_REMARK.into(),
        x: 0.5,
        y: 0.5,
        target: None,
        area: None,
        time: None,
    };
    let mut comments = crate::comments::Comments::default();
    comments.insert(id.to_string(), vec![comment]);
    let out = crate::comments::write(source, &comments);
    if crate::comments::read(&out) != comments {
        return Err(Error::msg("the comment did not go into the deck"));
    }
    Ok(out)
}

/// `source` with a slide more, in front of all it has, as an agent may add one while a long
/// export runs: every slide is one place further on.
pub fn with_a_slide_in_front(source: &str) -> Result<String> {
    const FIRST: &str = "<section class=\"slide";
    const ADDED: &str =
        "<section class=\"slide\" id=\"smoke-added\"><h1>Added during the export</h1></section>\n    ";
    let before = html::find_slides(source).len();
    let out = source.replacen(FIRST, &format!("{ADDED}{FIRST}"), 1);
    let slides = html::find_slides(&out);
    let first = slides.first().and_then(|s| s.id.as_deref());
    if slides.len() != before + 1 || first != Some("smoke-added") {
        return Err(Error::msg("could not add a slide in front of the deck's"));
    }
    Ok(out)
}

/// What is private stays out of an exported HTML file, and a hidden slide that is asked for
/// shows in it: the file of only a hidden slide, opened again, shows that slide; the file of a
/// deck with a comment has no comment, whichever slides and notes it holds. The deck keeps its
/// slide hidden and its comment.
async fn export_private(
    app: &AppHandle,
    file: &Path,
    out: &Path,
    canvas: (u32, u32),
) -> Result<()> {
    let out = out.join("private");
    let loaded = deck::load(file)?;
    let hidden = loaded
        .slides
        .iter()
        .position(|s| s.hidden)
        .ok_or_else(|| Error::msg("the deck needs a hidden slide"))?;
    let hidden_id = loaded.slides[hidden].id.clone();
    let copy = copy_of(file, &out.join("deck"), |source| {
        commented(source, &hidden_id)
    })?;
    let file = copy.as_path();
    let before = deck::read_html(file)?;
    let loaded = deck::load(file)?;

    step("HTML export (only a hidden slide)", async {
        let only = [ExportSlide::of(&loaded, hidden)];
        let dest = out.join("hidden-only.html");
        let snapshot = Snapshot::take(file, Pick::Listed(&only))?;
        crate::export::html(snapshot, &dest, true, &Job::silent()).await?;
        let exported = std::fs::read_to_string(&dest)?;
        let slides = html::find_slides(&exported);
        let ids: Vec<&str> = slides.iter().filter_map(|s| s.id.as_deref()).collect();
        if ids != [hidden_id.as_str()] || slides[0].hidden.is_some() {
            return Err(Error::msg(format!(
                "it holds the slides {ids:?}, hidden: {:?}",
                slides
                    .iter()
                    .map(|s| s.hidden.is_some())
                    .collect::<Vec<_>>()
            )));
        }
        no_marks(&exported)?;
        // Opened again, it shows its one slide: an image of every slide that shows is one image
        // with something on it.
        let dest = dest.canonicalize()?;
        let images = slide_images(app, &dest, &out.join("hidden-only-slides")).await?;
        if images.len() != 1 {
            return Err(Error::msg(format!("it shows {} slides", images.len())));
        }
        check_png(&std::fs::read(&images[0])?, canvas)?;
        Ok(dest)
    })
    .await?;

    step("HTML export (no comments)", async {
        let every = ExportSlide::those(&loaded, |_, _| true);
        let shown = ExportSlide::those(&loaded, |_, slide| !slide.hidden);
        for (name, list, notes) in [
            ("every-slide.html", &every, true),
            ("shown-without-notes.html", &shown, false),
        ] {
            let dest = out.join(name);
            let snapshot = Snapshot::take(file, Pick::Listed(list))?;
            crate::export::html(snapshot, &dest, notes, &Job::silent()).await?;
            let exported = std::fs::read_to_string(&dest)?;
            no_marks(&exported).map_err(|e| Error::msg(format!("{name}: {e}")))?;
            if html::find_slides(&exported).len() != list.len() {
                return Err(Error::msg(format!("{name} does not hold its slides")));
            }
        }
        // The agent's export is the whole deck as it is, as it has always been.
        let whole = out.join("whole.html");
        deck::export(file, &whole)?;
        if !std::fs::read_to_string(&whole)?.contains(PRIVATE_REMARK) {
            return Err(Error::msg("the agent's export lost the deck's comments"));
        }
        Ok(out.clone())
    })
    .await?;

    if deck::read_html(file)? != before {
        return Err(Error::msg("exporting changed the deck"));
    }
    Ok(())
}

/// Whether the exported HTML `source` is free of the app's comments and review marks.
pub fn no_marks(source: &str) -> Result<()> {
    let marks = [
        PRIVATE_REMARK,
        crate::comments::START,
        crate::comments::END,
        crate::review::START,
        crate::review::END,
    ];
    let ids =
        [crate::comments::SCRIPT_ID, crate::review::SCRIPT_ID].map(|id| format!("id=\"{id}\""));
    let found: Vec<&str> = marks
        .into_iter()
        .chain(ids.iter().map(String::as_str))
        .filter(|mark| source.contains(mark))
        .collect();
    match found.is_empty() {
        true => Ok(()),
        false => Err(Error::msg(format!("it holds {found:?}"))),
    }
}

/// Exports of a deck that changes once they have started: a slide is chosen, the export takes
/// its snapshot, and then a slide goes in at the front of the deck file, so the chosen slide's
/// place is another slide's. Each export must be of the chosen slide as it was: one slide, and
/// as images the very picture an export of the unchanged deck gave.
async fn export_changing(
    app: &AppHandle,
    file: &Path,
    out: &Path,
    canvas: (u32, u32),
) -> Result<()> {
    let out = out.join("changing");
    let copy = copy_of(file, &out.join("deck"), |source| Ok(source.to_string()))?;
    let file = copy.as_path();
    let original = deck::read_html(file)?;
    let changed = with_a_slide_in_front(&original)?;
    let loaded = deck::load(file)?;
    // The second slide: after the change, the first of the original deck is in its place.
    if loaded.slides.len() < 2 {
        return Err(Error::msg(
            "the deck needs two slides to check a changing one",
        ));
    }
    let only = [ExportSlide::of(&loaded, 1)];
    let id = only[0].id.clone();
    // The snapshot of the deck as it is, and then the change, as if made while it exports.
    let taken_then_changed = || -> Result<Snapshot> {
        std::fs::write(file, &original)?;
        let snapshot = Snapshot::take(file, Pick::Listed(&only))?;
        std::fs::write(file, &changed)?;
        Ok(snapshot)
    };
    let options = ImageOptions::default();

    let reference = step("Slide image export (before the deck changes)", async {
        let dir = out.join("before");
        let snapshot = Snapshot::take(file, Pick::Listed(&only))?;
        crate::export::images(app, &snapshot, &dir, &options, &Job::silent()).await?;
        Ok(dir.join(crate::files::slide_image_name(0, 1, "png")))
    })
    .await?;

    step("Slide image export (deck changed meanwhile)", async {
        let dir = out.join("images");
        let snapshot = taken_then_changed()?;
        let saved = crate::export::images(app, &snapshot, &dir, &options, &Job::silent()).await?;
        if saved != 1 {
            return Err(Error::msg(format!("{saved} images for one slide")));
        }
        let image = dir.join(crate::files::slide_image_name(0, 1, "png"));
        let (before, after) = (std::fs::read(&reference)?, std::fs::read(&image)?);
        check_slide_image(&after, canvas)?;
        if !same_picture(
            &capture::decode_png(&before)?,
            &capture::decode_png(&after)?,
        ) {
            return Err(Error::msg(format!(
                "{} is not the slide that was chosen ({})",
                image.display(),
                reference.display()
            )));
        }
        Ok(dir)
    })
    .await?;

    step("HTML export (deck changed meanwhile)", async {
        let dest = out.join("deck-export.html");
        crate::export::html(taken_then_changed()?, &dest, true, &Job::silent()).await?;
        let exported = std::fs::read_to_string(&dest)?;
        let ids: Vec<String> = html::find_slides(&exported)
            .iter()
            .map(|s| s.id.clone().unwrap_or_default())
            .collect();
        if ids != [id.clone()] {
            return Err(Error::msg(format!("it holds {ids:?}, not {id}")));
        }
        Ok(dest)
    })
    .await?;

    step("PDF export (deck changed meanwhile)", async {
        let dest = out.join("deck.pdf");
        pdf::export(app, &taken_then_changed()?, &dest, &Job::silent()).await?;
        let page = pdf::PageSize::of_slides(canvas.0, canvas.1);
        check_pdf(&std::fs::read(&dest)?, 1, page)?;
        Ok(dest)
    })
    .await?;

    step("PowerPoint export (deck changed meanwhile)", async {
        let dest = out.join("deck.pptx");
        let options = pptx::Options::of(pptx::Slides::Elements);
        pptx::export(app, &taken_then_changed()?, &dest, options, &Job::silent()).await?;
        let bytes = std::fs::read(&dest)?;
        check_pptx(&bytes, 1, &[])?;
        // The slide that went in at the front is not what the file holds.
        if check_pptx(&bytes, 1, &["Added during the export".to_string()]).is_ok() {
            return Err(Error::msg("it holds the slide added meanwhile"));
        }
        Ok(dest)
    })
    .await?;

    step("Video export (deck changed meanwhile)", async {
        let dest = out.join("deck.mp4");
        let options = video::Options {
            seconds_per_slide: VIDEO_SECONDS,
            fps: VIDEO_FPS,
            animate: false,
            narration: false,
            pause_before: 0.0,
            pause_after: 0.0,
            resolution: 0,
            quality: video::Quality::Draft,
        };
        video::export(app, &taken_then_changed()?, &dest, options, &Job::silent()).await?;
        check_mp4(
            &std::fs::read(&dest)?,
            &VideoExpect {
                size: video::video_size(canvas.0, canvas.1, 0),
                fps: VIDEO_FPS,
                slides: 1,
                frames_per_slide: options.frames_per_slide(),
            },
        )?;
        Ok(dest)
    })
    .await?;

    // A slide that is gone by the time the export starts fails it, naming the slide.
    step("Export of a slide that is gone", async {
        // Its id is another's now, and so its markup: nothing says it is the slide chosen.
        let gone = original.replacen(&format!(" id=\"{id}\""), " id=\"smoke-other\"", 1);
        if gone == original {
            return Err(Error::msg(
                "could not take the chosen slide out of the deck",
            ));
        }
        std::fs::write(file, gone)?;
        let error = match Snapshot::take(file, Pick::Listed(&only)) {
            Ok(_) => return Err(Error::msg("it found a slide that is not there")),
            Err(error) => error.to_string(),
        };
        if error != crate::export_snapshot::gone(&only[0]) {
            return Err(Error::msg(format!("it failed otherwise: {error}")));
        }
        Ok(out.clone())
    })
    .await?;
    Ok(())
}

/// Whether the images `a` and `b` are one picture: the same size, and all but one pixel in a
/// hundred close in colour (two captures of one slide need not agree to the last bit).
pub fn same_picture(a: &Image, b: &Image) -> bool {
    if (a.width, a.height) != (b.width, b.height) {
        return false;
    }
    let differs = |(p, q): (&[u8], &[u8])| p.iter().zip(q).any(|(x, y)| x.abs_diff(*y) > 32);
    let pixels = a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4));
    pixels.filter(|pair| differs(*pair)).count() * 100 < (a.width * a.height) as usize
}

/// Exports as the app's windows start them: each a run of a window, one at a time. Cancel
/// stops the run it names and no other, a Cancel that comes before its run is not lost, a
/// window that goes away ends its export, and the next export starts at once either way.
async fn export_runs(app: &AppHandle, file: &Path, out: &Path) -> Result<()> {
    const WINDOW: &str = "smoke-window";
    const OTHER_WINDOW: &str = "smoke-window-2";
    let out = out.join("runs");
    std::fs::create_dir_all(&out)?;
    let shown = || Snapshot::take(file, Pick::Shown);
    // Whether the next export can start: it takes the app's one slot, and gives it back.
    let slot_is_free = || Job::start("smoke-next", OTHER_WINDOW, |_| {}).map(drop);

    step("Export run, cancelled by its name", async {
        let dir = out.join("images");
        const RUN: &str = "smoke-images";
        let job = Job::start(RUN, WINDOW, |p: Progress| {
            // Another window's Cancel, for a run of its own, changes nothing here.
            export_job::cancel("smoke-somebody-else");
            if p.phase == Phase::Slides && p.done >= 1 {
                export_job::cancel(RUN);
            }
        })?;
        match Job::start("smoke-second", OTHER_WINDOW, |_| {}) {
            Err(e) if e.to_string() == ALREADY_RUNNING => {}
            Err(e) => return Err(Error::msg(format!("a second export failed with: {e}"))),
            Ok(_) => return Err(Error::msg("a second export started beside the first")),
        }
        let options = ImageOptions::default();
        cancelled(crate::export::images(app, &shown()?, &dir, &options, &job).await)?;
        drop(job);
        if dir.exists() {
            return Err(Error::msg(format!(
                "it left {:?} behind",
                file_names(&dir)?
            )));
        }
        slot_is_free()?;
        // The other window's run, cancelled before it started, ends cancelled when it does.
        cancelled(Job::start("smoke-somebody-else", OTHER_WINDOW, |_| {}).map(drop))?;
        slot_is_free()?;
        Ok(out.clone())
    })
    .await?;

    step("Export run, cancelled before it starts", async {
        export_job::cancel("smoke-early");
        cancelled(Job::start("smoke-early", WINDOW, |_| {}).map(drop))?;
        slot_is_free()?;
        Ok(out.clone())
    })
    .await?;

    // Its window is closed, or its page loads again, while a video records: the export ends,
    // and the next one starts while it still winds down.
    step("Export run, abandoned by its window", async {
        let dest = out.join("deck.mp4");
        let abandoned = AtomicBool::new(false);
        let next_started = AtomicBool::new(false);
        let job = Job::start("smoke-video", WINDOW, |p: Progress| {
            if p.phase == Phase::Video && !abandoned.swap(true, Ordering::SeqCst) {
                // Another window going away is nothing to this export.
                export_job::abandon(OTHER_WINDOW);
                let other = Job::start("smoke-blocked", OTHER_WINDOW, |_| {});
                if other.is_ok() {
                    return;
                }
                export_job::abandon(WINDOW);
                next_started.store(slot_is_free().is_ok(), Ordering::SeqCst);
            }
        })?;
        let options = video::Options {
            seconds_per_slide: VIDEO_SECONDS,
            fps: VIDEO_FPS,
            animate: true,
            narration: false,
            pause_before: 0.0,
            pause_after: 0.0,
            resolution: 0,
            quality: video::Quality::Draft,
        };
        cancelled(video::export(app, &shown()?, &dest, options, &job).await)?;
        if !next_started.load(Ordering::SeqCst) {
            return Err(Error::msg(
                "the next export could not start while the abandoned one wound down",
            ));
        }
        // The abandoned export ending does not take the slot from the one that has it now.
        let next = Job::start("smoke-after", OTHER_WINDOW, |_| {})?;
        drop(job);
        if slot_is_free().is_ok() {
            return Err(Error::msg("the abandoned export freed the next one's slot"));
        }
        drop(next);
        slot_is_free()?;
        let left = file_names(&out)?;
        if !left.is_empty() {
            return Err(Error::msg(format!("it left {left:?} behind")));
        }
        Ok(out.clone())
    })
    .await?;

    // A real window that started an export is closed: the app hears of it and ends the export,
    // with no one calling for that.
    step("Export run, ended by closing its window", async {
        const CLOSED: &str = "smoke-closed-window";
        let window = tauri::WebviewWindowBuilder::new(
            app,
            CLOSED,
            tauri::WebviewUrl::App("about:blank".into()),
        )
        .visible(false)
        .build()
        .map_err(|e| Error::msg(format!("cannot open a window: {e}")))?;
        let job = Job::start("smoke-closed", CLOSED, |_| {})?;
        // A hidden export window closing, as every export's does, is none of its business.
        export_job::window_event("video-export", &tauri::WindowEvent::Destroyed);
        if job.is_cancelled() {
            return Err(Error::msg("another window closing cancelled the export"));
        }
        window
            .destroy()
            .map_err(|e| Error::msg(format!("cannot close the window: {e}")))?;
        let ended = tokio::time::timeout(std::time::Duration::from_secs(20), job.cancelled()).await;
        if ended.is_err() {
            return Err(Error::msg("the export went on after its window was closed"));
        }
        // The slot is free while the export of the closed window still holds its job.
        slot_is_free()?;
        drop(job);
        Ok(out.clone())
    })
    .await?;

    // And an export of the window after all that goes through.
    step("Export run, after the others", async {
        let dest = out.join("deck.html");
        let job = Job::start("smoke-html", WINDOW, |_| {})?;
        crate::export::html(Snapshot::take(file, Pick::Whole)?, &dest, true, &job).await?;
        Ok(dest)
    })
    .await?;
    Ok(())
}

/// A deck the player displays and the linter refuses: before its two slides, a red element with
/// the slide class that is no `<section>`. The webview takes it for the first slide; the app
/// counts the green slide `a` and the blue slide `b`, the second with notes.
pub const ODD_DECK: &str = "<!DOCTYPE html><html><head><title>Odd</title></head><body><main class=\"deck\">\n  <div class=\"slide\" id=\"x\" style=\"background:#ff0000\"></div>\n  <section class=\"slide\" id=\"a\" style=\"background:#00ff00\"></section>\n  <section class=\"slide\" id=\"b\" style=\"background:#0000ff\"><aside class=\"notes\">Notes of b</aside></section>\n</main></body></html>";

/// Which of red, green and blue (0, 1, 2) the middle of `image` is, if it is clearly one.
pub fn middle_colour(image: &Image) -> Option<usize> {
    let at = (image.height as usize / 2 * image.width as usize + image.width as usize / 2) * 4;
    let pixel = image.rgba.get(at..at + 3)?;
    (0..3).find(|c| pixel[*c] > 200 && (0..3).all(|other| other == *c || pixel[other] < 60))
}

/// Exports of [`ODD_DECK`], where the page shows a slide more than the app counts: a slide
/// asked for by its place is that slide in the picture too, never the one the page has there.
async fn export_odd(app: &AppHandle, out: &Path) -> Result<()> {
    let out = out.join("odd");
    let folder = out.join("deck");
    std::fs::create_dir_all(&folder)?;
    let deck_file = folder.join("deck.html");
    std::fs::write(&deck_file, ODD_DECK)?;
    let deck_file = deck_file.canonicalize()?;
    let file = deck_file.as_path();

    // As the agent's tool exports them, and as the dialog does.
    let loaded = deck::load(file)?;
    let every = ExportSlide::those(&loaded, |_, _| true);
    for (name, pick) in [
        ("whole deck", Pick::Whole),
        ("chosen", Pick::Listed(&every)),
    ] {
        step(&format!("Slide image export (odd deck, {name})"), async {
            let dir = out.join(format!("images-{}", name.replace(' ', "-")));
            let options = ImageOptions::default();
            let snapshot = Snapshot::take(file, pick)?;
            let saved =
                crate::export::images(app, &snapshot, &dir, &options, &Job::silent()).await?;
            if saved != 2 {
                return Err(Error::msg(format!("{saved} images of 2 slides")));
            }
            for (number, colour) in [(1, 1), (2, 2)] {
                let image = dir.join(format!("slide-{number:02}.png"));
                let shown = middle_colour(&capture::decode_png(&std::fs::read(&image)?)?);
                if shown != Some(colour) {
                    return Err(Error::msg(format!(
                        "slide-{number:02}.png is the picture of another slide (colour {shown:?})"
                    )));
                }
            }
            Ok(dir)
        })
        .await?;
    }

    // The notes of b are on b's slide, wherever the page has it among its own.
    step("PowerPoint export (odd deck, elements)", async {
        let dest = out.join("deck.pptx");
        let options = pptx::Options::of(pptx::Slides::Elements);
        let snapshot = Snapshot::take(file, Pick::Shown)?;
        pptx::export(app, &snapshot, &dest, options, &Job::silent()).await?;
        let mut archive = zip::ZipArchive::new(Cursor::new(std::fs::read(&dest)?))
            .map_err(|e| Error::msg(format!("unreadable PowerPoint file: {e}")))?;
        let notes: Vec<String> = archive
            .file_names()
            .filter_map(|name| Some(name.ok()?.into_owned()))
            .filter(|n| n.starts_with("ppt/notesSlides/notesSlide"))
            .collect();
        let mut rels = String::new();
        archive
            .by_name("ppt/slides/_rels/slide3.xml.rels")
            .map_err(|e| Error::msg(format!("the file has no third slide: {e}")))?
            .read_to_string(&mut rels)?;
        if notes.len() != 1 || !rels.contains("notesSlide") {
            return Err(Error::msg(format!(
                "the notes of b are not on its slide: {notes:?}"
            )));
        }
        Ok(dest)
    })
    .await?;
    Ok(())
}

/// A deck whose first slide is a canvas that a script draws anew on every frame the browser
/// gives it, from the frame's time, as a three.js scene is drawn; the second slide has no
/// script's doing on it. A hidden window gives a page no frames: the video does (see
/// `assets/video-clock.js`).
pub const SCRIPTED_DECK: &str = "<!DOCTYPE html><html><head><title>Scripted</title></head><body><main class=\"deck\">\n  <section class=\"slide\" id=\"drawn\"><canvas id=\"scene\" width=\"1920\" height=\"1080\" style=\"position:absolute;left:0;top:0;width:100%;height:100%\"></canvas></section>\n  <section class=\"slide\" id=\"still\" style=\"background:#f4f1ea;color:#1c1b19\"><h1 style=\"font-size:160px;margin:120px\">A slide the script leaves alone</h1></section>\n</main>\n<script>(function () {\n  var c = document.getElementById(\"scene\").getContext(\"2d\");\n  (function draw(t) {\n    t = t || 0;\n    for (var i = 0; i < 16; i++) {\n      c.fillStyle = \"hsl(\" + ((i * 40 + t / 2) % 360) + \",80%,50%)\";\n      c.fillRect(i * 120, 0, 120, 1080);\n    }\n    c.fillStyle = \"#fff\";\n    c.fillRect(((t % 2000) / 2000) * 1800, 400, 120, 280);\n    requestAnimationFrame(draw);\n  })();\n})();</script>\n</body></html>";

/// The video of [`SCRIPTED_DECK`]: the script's frames come from the video, one for each of
/// its frames, so every frame of the first slide is drawn and stored, while the second slide,
/// which the script (still running) does not touch, is held once its fade is over.
async fn export_scripted(app: &AppHandle, out: &Path) -> Result<()> {
    let out = out.join("scripted");
    let folder = out.join("deck");
    std::fs::create_dir_all(&folder)?;
    let deck_file = folder.join("deck.html");
    std::fs::write(&deck_file, SCRIPTED_DECK)?;
    let deck_file = deck_file.canonicalize()?;
    let file = deck_file.as_path();
    let canvas = html::slide_size(SCRIPTED_DECK).pixels();

    step("Video export (script-drawn canvas)", async {
        let dest = out.join("deck.mp4");
        let options = video::Options {
            seconds_per_slide: VIDEO_SECONDS,
            fps: VIDEO_FPS,
            animate: true,
            narration: false,
            pause_before: 0.0,
            pause_after: 0.0,
            resolution: 0,
            quality: video::Quality::Draft,
        };
        let snapshot = Snapshot::take(file, Pick::Whole)?;
        video::export(app, &snapshot, &dest, options, &Job::silent()).await?;
        let expect = VideoExpect {
            size: video::video_size(canvas.0, canvas.1, 0),
            fps: VIDEO_FPS,
            slides: 2,
            frames_per_slide: options.frames_per_slide(),
        };
        let bytes = std::fs::read(&dest)?;
        check_mp4(&bytes, &expect)?;
        check_scripted(&stored_frames(&bytes, &expect)?, expect.frames_per_slide)?;
        Ok(dest)
    })
    .await?;
    Ok(())
}

/// Whether the frames stored for the two slides of [`SCRIPTED_DECK`] are those of a script
/// that got its frames: all of the first slide's, and fewer of the second's, which is held.
pub fn check_scripted(stored: &[usize], frames_per_slide: u32) -> Result<()> {
    let all = frames_per_slide as usize;
    match stored {
        [drawn, _] if *drawn != all => Err(Error::msg(format!(
            "the script drew {drawn} of the {all} frames of its slide"
        ))),
        [_, still] if *still >= all => Err(Error::msg(format!(
            "the slide the script leaves alone was not held ({still} frames stored)"
        ))),
        [_, _] => Ok(()),
        _ => Err(Error::msg(format!("{} slides, not 2", stored.len()))),
    }
}

/// The slides the selection exports hold, as the Export dialog names them: every slide but the
/// first shown one, so with the hidden ones. Given out of order, as the deck's order is what
/// counts.
pub fn selection(loaded: &deck::Deck) -> Vec<ExportSlide> {
    let first_shown = loaded.slides.iter().position(|s| !s.hidden);
    let mut picked: Vec<ExportSlide> = (0..loaded.slides.len())
        .filter(|index| Some(*index) != first_shown)
        .map(|index| ExportSlide::of(loaded, index))
        .collect();
    picked.reverse();
    picked
}

/// `source` (a deck with three slides or more, each with an id) as an edit outside the app
/// may leave it, which the linter refuses: its first slide without an id, and its last with
/// the id of the one before it.
pub fn unlinted(source: &str) -> Result<String> {
    let slides = html::find_slides(source);
    let ids: Vec<&str> = slides.iter().filter_map(|s| s.id.as_deref()).collect();
    if slides.len() < 3 || ids.len() != slides.len() {
        return Err(Error::msg(
            "the deck needs three slides with ids to check a broken one",
        ));
    }
    let (first, before_last, last) = (ids[0], ids[ids.len() - 2], ids[ids.len() - 1]);
    let renamed = source.replacen(
        &format!(" id=\"{last}\""),
        &format!(" id=\"{before_last}\""),
        1,
    );
    let out = renamed.replacen(&format!(" id=\"{first}\""), "", 1);
    let left = html::find_slides(&out);
    let named = |at: usize| left.get(at).and_then(|s| s.id.as_deref());
    let end = left.len().saturating_sub(1);
    if left.len() != slides.len() || named(0).is_some() || named(end) != Some(before_last) {
        return Err(Error::msg("could not break the deck's slide ids"));
    }
    Ok(out)
}

/// Every export of a deck the linter refuses (see [`unlinted`]), every slide of it chosen as the
/// Export dialog would, from a folder no window has open: each must hold all its slides, the
/// one without an id and the two that share one too, each showing. Nothing in an export asks
/// the linter, and nothing in it needs the workspace open.
async fn export_broken(app: &AppHandle, file: &Path, out: &Path, canvas: (u32, u32)) -> Result<()> {
    let out = out.join("broken");
    let folder = out.join("deck");
    std::fs::create_dir_all(&folder)?;
    let deck_file = folder.join("deck.html");
    std::fs::write(&deck_file, unlinted(&deck::read_html(file)?)?)?;
    let deck_file = deck_file.canonicalize()?;
    let file = deck_file.as_path();
    let errors = deck::lint(file, None)?
        .into_iter()
        .filter(|issue| issue.severity == crate::lint::Severity::Error)
        .count();
    if errors == 0 {
        return Err(Error::msg("the broken deck lints clean"));
    }
    let loaded = deck::load(file)?;
    let every = ExportSlide::those(&loaded, |_, _| true);
    let count = every.len();
    let taken = || Snapshot::take(file, Pick::Listed(&every));

    step("HTML export (broken deck)", async {
        let dest = out.join("deck-export.html");
        crate::export::html(taken()?, &dest, false, &Job::silent()).await?;
        let exported = std::fs::read_to_string(&dest)?;
        let slides = html::find_slides(&exported);
        if slides.len() != count || slides.iter().any(|s| s.hidden.is_some()) {
            return Err(Error::msg(format!(
                "{} slides, {} of them hidden, for {count} chosen",
                slides.len(),
                slides.iter().filter(|s| s.hidden.is_some()).count()
            )));
        }
        Ok(dest)
    })
    .await?;

    step("PDF export (broken deck)", async {
        let dest = out.join("deck.pdf");
        pdf::export(app, &taken()?, &dest, &Job::silent()).await?;
        let page = pdf::PageSize::of_slides(canvas.0, canvas.1);
        check_pdf(&std::fs::read(&dest)?, count, page)?;
        Ok(dest)
    })
    .await?;

    for content in pptx::Slides::ALL {
        let name = format!("PowerPoint export (broken deck, {})", content.name());
        step(&name, async {
            let dest = out.join(format!("deck-{}.pptx", content.name()));
            let options = pptx::Options::of(content);
            pptx::export(app, &taken()?, &dest, options, &Job::silent()).await?;
            check_pptx(&std::fs::read(&dest)?, count, &[])?;
            Ok(dest)
        })
        .await?;
    }

    step("Video export (broken deck)", async {
        let dest = out.join("deck.mp4");
        let options = video::Options {
            seconds_per_slide: VIDEO_SECONDS,
            fps: VIDEO_FPS,
            animate: false,
            narration: false,
            pause_before: 0.0,
            pause_after: 0.0,
            resolution: 0,
            quality: video::Quality::Draft,
        };
        video::export(app, &taken()?, &dest, options, &Job::silent()).await?;
        check_mp4(
            &std::fs::read(&dest)?,
            &VideoExpect {
                size: video::video_size(canvas.0, canvas.1, 0),
                fps: VIDEO_FPS,
                slides: count,
                frames_per_slide: options.frames_per_slide(),
            },
        )?;
        Ok(dest)
    })
    .await?;

    step("Slide image export (broken deck)", async {
        let dir = out.join("images");
        let options = ImageOptions::default();
        let saved = crate::export::images(app, &taken()?, &dir, &options, &Job::silent()).await?;
        if saved != count || file_names(&dir)?.len() != count {
            return Err(Error::msg(format!(
                "{saved} images saved as {:?} for {count} slides",
                file_names(&dir)?
            )));
        }
        for index in 0..saved {
            let name = crate::files::slide_image_name(index, saved, "png");
            check_slide_image(&std::fs::read(dir.join(&name))?, canvas)
                .map_err(|e| Error::msg(format!("{name}: {e}")))?;
        }
        Ok(dir)
    })
    .await?;
    Ok(())
}

/// The exports of some of the slides, through the real export windows: each must hold exactly
/// those, the hidden one too.
async fn export_selection(
    app: &AppHandle,
    file: &Path,
    out: &Path,
    loaded: &deck::Deck,
    canvas: (u32, u32),
) -> Result<()> {
    let picked = selection(loaded);
    if !loaded.slides.iter().any(|s| s.hidden) || picked.len() == loaded.slides.len() {
        return Err(Error::msg(
            "the deck needs a hidden slide and a shown one to check a selection",
        ));
    }
    let out = out.join("selection");
    std::fs::create_dir_all(&out)?;
    let taken = || Snapshot::take(file, Pick::Listed(&picked));

    step("PDF export (selection)", async {
        let pdf_file = out.join("deck.pdf");
        pdf::export(app, &taken()?, &pdf_file, &Job::silent()).await?;
        check_pdf(
            &std::fs::read(&pdf_file)?,
            picked.len(),
            pdf::PageSize::of_slides(canvas.0, canvas.1),
        )?;
        Ok(pdf_file)
    })
    .await?;

    for content in pptx::Slides::ALL {
        let name = format!("PowerPoint export (selection, {})", content.name());
        step(&name, async {
            let pptx_file = out.join(format!("deck-{}.pptx", content.name()));
            let options = pptx::Options {
                content,
                notes: false,
            };
            pptx::export(app, &taken()?, &pptx_file, options, &Job::silent()).await?;
            check_pptx(&std::fs::read(&pptx_file)?, picked.len(), &[])?;
            Ok(pptx_file)
        })
        .await?;
    }

    step("Video export (selection, 720p)", async {
        let path = out.join("deck-720.mp4");
        let options = video::Options {
            seconds_per_slide: VIDEO_SECONDS,
            fps: VIDEO_FPS,
            animate: false,
            narration: false,
            pause_before: 0.0,
            pause_after: 0.0,
            resolution: 720,
            quality: video::Quality::Draft,
        };
        video::export(app, &taken()?, &path, options, &Job::silent()).await?;
        check_mp4(
            &std::fs::read(&path)?,
            &VideoExpect {
                size: video::video_size(canvas.0, canvas.1, 720),
                fps: VIDEO_FPS,
                slides: picked.len(),
                frames_per_slide: options.frames_per_slide(),
            },
        )?;
        Ok(path)
    })
    .await?;

    step("Slide image export (selection, JPEG at 2×)", async {
        let dir = out.join("images");
        let options = ImageOptions {
            slides: None,
            format: ImageFormat::Jpeg,
            quality: 80.0,
            scale: 2.0,
        };
        let saved = crate::export::images(app, &taken()?, &dir, &options, &Job::silent()).await?;
        if saved != picked.len() || file_names(&dir)?.len() != picked.len() {
            return Err(Error::msg(format!(
                "{saved} images saved as {:?} for {} slides",
                file_names(&dir)?,
                picked.len()
            )));
        }
        for index in 0..saved {
            let name = crate::files::slide_image_name(index, saved, "jpg");
            check_jpeg(&std::fs::read(dir.join(&name))?, canvas, options.scale)
                .map_err(|e| Error::msg(format!("{name}: {e}")))?;
        }
        Ok(dir)
    })
    .await?;
    Ok(())
}

/// Each export cancelled on its way, as Cancel in the Export dialog does: it must end as
/// cancelled, leave no file of its own, and the file it was to replace as it was.
async fn export_cancelled(
    app: &AppHandle,
    file: &Path,
    out: &Path,
    loaded: &deck::Deck,
) -> Result<()> {
    const OLD: &str = "an earlier export";
    let out = out.join("cancelled");
    std::fs::create_dir_all(&out)?;
    // Cancelled the first time it says how far it is.
    let at_once = || Job::cancelling(|_| true);
    let dest = |name: &str| -> Result<PathBuf> {
        let dest = out.join(name);
        std::fs::write(&dest, OLD)?;
        Ok(dest)
    };
    let shown = || Snapshot::take(file, Pick::Shown);
    let untouched = |dest: &Path| -> Result<()> {
        let names = file_names(&out)?;
        let name = dest.file_name().unwrap_or_default().to_string_lossy();
        if names != [name.as_ref()] {
            return Err(Error::msg(format!("it left {names:?} behind")));
        }
        if std::fs::read_to_string(dest)? != OLD {
            return Err(Error::msg("it changed the file it was to replace"));
        }
        std::fs::remove_file(dest)?;
        Ok(())
    };

    step("PDF export, cancelled", async {
        let dest = dest("deck.pdf")?;
        cancelled(pdf::export(app, &shown()?, &dest, &at_once()).await)?;
        untouched(&dest)?;
        Ok(out.clone())
    })
    .await?;

    for content in pptx::Slides::ALL {
        let name = format!("PowerPoint export ({}), cancelled", content.name());
        step(&name, async {
            let dest = dest("deck.pptx")?;
            let options = pptx::Options::of(content);
            cancelled(pptx::export(app, &shown()?, &dest, options, &at_once()).await)?;
            untouched(&dest)?;
            Ok(out.clone())
        })
        .await?;
    }

    // While the file is packaged, too: the finished file is thrown away.
    step("PowerPoint export, cancelled while writing", async {
        let dest = dest("deck.pptx")?;
        let options = pptx::Options::of(pptx::Slides::Pictures);
        let job = Job::cancelling(|p| p.phase == Phase::Writing);
        cancelled(pptx::export(app, &shown()?, &dest, options, &job).await)?;
        untouched(&dest)?;
        Ok(out.clone())
    })
    .await?;

    let options = video::Options {
        seconds_per_slide: VIDEO_SECONDS,
        fps: VIDEO_FPS,
        animate: true,
        narration: false,
        pause_before: 0.0,
        pause_after: 0.0,
        resolution: 0,
        quality: video::Quality::Standard,
    };
    step("Video export, cancelled", async {
        let dest = dest("deck.mp4")?;
        cancelled(video::export(app, &shown()?, &dest, options, &at_once()).await)?;
        untouched(&dest)?;
        Ok(out.clone())
    })
    .await?;

    // After the last frame, while the encoder finishes the file.
    step("Video export, cancelled while writing", async {
        let dest = dest("deck.mp4")?;
        let job = Job::cancelling(|p| p.phase == Phase::Writing);
        cancelled(video::export(app, &shown()?, &dest, options, &job).await)?;
        untouched(&dest)?;
        Ok(out.clone())
    })
    .await?;

    step("HTML export, cancelled", async {
        let dest = dest("deck.html")?;
        let whole = Snapshot::take(file, Pick::Whole)?;
        cancelled(crate::export::html(whole, &dest, true, &at_once()).await)?;
        untouched(&dest)?;
        Ok(out.clone())
    })
    .await?;

    // The images saved before Cancel go again, and the folder made for them: one was saved here.
    step("Slide image export, cancelled", async {
        let dir = out.join("images");
        let options = ImageOptions::default();
        let every = Snapshot::take(file, Pick::Whole)?;
        let saved_one = AtomicBool::new(false);
        let first = dir.join(crate::files::slide_image_name(
            0,
            loaded.slides.len(),
            "png",
        ));
        let job = Job::unguarded(|p: Progress| {
            if p.phase == Phase::Slides && p.done >= 1 {
                saved_one.store(first.is_file(), Ordering::SeqCst);
            }
        });
        let after_one = Job::cancelling(|p: Progress| p.phase == Phase::Slides && p.done >= 1);
        // Once to see that an image is saved by then, and once cancelled at that moment.
        crate::export::images(app, &every, &dir, &options, &job).await?;
        if !saved_one.load(Ordering::SeqCst) {
            return Err(Error::msg("no image was saved before the cancel"));
        }
        std::fs::remove_dir_all(&dir)?;
        cancelled(crate::export::images(app, &every, &dir, &options, &after_one).await)?;
        if dir.exists() {
            return Err(Error::msg(format!(
                "it left {:?} behind",
                file_names(&dir)?
            )));
        }
        // In a folder that was there, with a file of the user's: only its own images go.
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("notes.txt"), OLD)?;
        let after_one = Job::cancelling(|p: Progress| p.phase == Phase::Slides && p.done >= 1);
        cancelled(crate::export::images(app, &every, &dir, &options, &after_one).await)?;
        let names = file_names(&dir)?;
        if names != ["notes.txt"] {
            return Err(Error::msg(format!("it left {names:?}")));
        }
        std::fs::remove_dir_all(&dir)?;
        Ok(out.clone())
    })
    .await?;
    Ok(())
}

/// Whether an export ended as a cancelled one does.
pub fn cancelled<T>(exported: Result<T>) -> Result<()> {
    match exported {
        Err(e) if e.to_string() == CANCELLED => Ok(()),
        Err(e) => Err(Error::msg(format!("it failed otherwise: {e}"))),
        Ok(_) => Err(Error::msg("it went through although it was cancelled")),
    }
}

/// The names of what is in `dir`, sorted.
fn file_names(dir: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

/// Runs the export `name`, printing where it wrote; its errors are named after it.
async fn step<T: AsRef<Path>>(
    name: &str,
    export: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    let started = std::time::Instant::now();
    let written = export
        .await
        .map_err(|e| Error::msg(format!("{name}: {e}")))?;
    println!(
        "{name} ok in {:.1}s: {}",
        started.elapsed().as_secs_f64(),
        written.as_ref().display()
    );
    Ok(written)
}

/// Renders the `shown` slides of the deck `file` for the agent, `at` seconds after each shows
/// (every animation finished for None), checks each image and saves it in `dir`.
async fn check_renders(
    app: &AppHandle,
    file: &Path,
    shown: &[String],
    at: Option<f64>,
    dir: &Path,
    canvas: (u32, u32),
) -> Result<Vec<render::Rendered>> {
    use base64::Engine as _;
    std::fs::create_dir_all(dir)?;
    let rendered = render::render(app, file, shown, at).await?;
    for slide in &rendered {
        let png = slide
            .png
            .as_ref()
            .ok_or_else(|| Error::msg(format!("slide {} was not found", slide.id)))?;
        let png = base64::engine::general_purpose::STANDARD
            .decode(png)
            .map_err(|e| Error::msg(format!("slide {}: {e}", slide.id)))?;
        check_png(&png, canvas).map_err(|e| Error::msg(format!("slide {}: {e}", slide.id)))?;
        std::fs::write(dir.join(format!("{}.png", slide.id)), png)?;
    }
    Ok(rendered)
}

/// Exports the shown slides of the deck `file` as images into `dir`, as the app's slide image
/// export does.
async fn slide_images(app: &AppHandle, file: &Path, dir: &Path) -> Result<Vec<PathBuf>> {
    let options = crate::export::ImageOptions::default();
    let snapshot = Snapshot::take(file, Pick::Shown)?;
    let saved = crate::export::images(app, &snapshot, dir, &options, &Job::silent()).await?;
    Ok((0..saved)
        .map(|index| dir.join(crate::files::slide_image_name(index, saved, "png")))
        .collect())
}

/// Whether `bytes` are a whole PDF of `pages` pages of `page` size, with text in it.
pub fn check_pdf(bytes: &[u8], pages: usize, page: pdf::PageSize) -> Result<()> {
    if !bytes.starts_with(b"%PDF-") {
        return Err(Error::msg("the file is not a PDF"));
    }
    let tail = &bytes[bytes.len().saturating_sub(1024)..];
    if !tail.windows(5).any(|w| w == b"%%EOF") {
        return Err(Error::msg("the PDF is cut short"));
    }
    let found = pdf_pages(bytes);
    if found != pages {
        return Err(Error::msg(format!(
            "{found} pages in the PDF, {pages} shown in the deck"
        )));
    }
    let boxes = media_boxes(bytes);
    if boxes.is_empty() {
        return Err(Error::msg("the PDF gives no page size"));
    }
    let near = |a: f64, b: f64| (a - b).abs() <= 1.0;
    if let Some((w, h)) = boxes
        .iter()
        .find(|(w, h)| !near(*w, page.width) || !near(*h, page.height))
    {
        return Err(Error::msg(format!(
            "a {w}×{h} pt page, not {}×{} pt",
            page.width, page.height
        )));
    }
    if !contains(bytes, b"/Font") {
        return Err(Error::msg("the PDF has no text: no fonts"));
    }
    Ok(())
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// How many page objects (`/Type /Page`, not `/Pages`) the PDF has. Every platform's printer
/// writes them uncompressed, outside object streams.
fn pdf_pages(bytes: &[u8]) -> usize {
    let mut count = 0;
    let mut at = 0;
    while let Some(found) = find(&bytes[at..], b"/Type") {
        at += found + 5;
        let mut name = at;
        while bytes.get(name).is_some_and(u8::is_ascii_whitespace) {
            name += 1;
        }
        let page = bytes[name..].starts_with(b"/Page")
            && !bytes
                .get(name + 5)
                .is_some_and(|c| c.is_ascii_alphanumeric());
        count += usize::from(page);
    }
    count
}

/// The width and height of every `/MediaBox [x0 y0 x1 y1]`, in points.
fn media_boxes(bytes: &[u8]) -> Vec<(f64, f64)> {
    let mut boxes = Vec::new();
    let mut at = 0;
    while let Some(found) = find(&bytes[at..], b"/MediaBox") {
        at += found + 9;
        let rest = &bytes[at..bytes.len().min(at + 128)];
        let text = String::from_utf8_lossy(rest);
        let Some(inner) = text
            .trim_start()
            .strip_prefix('[')
            .and_then(|t| t.split(']').next())
        else {
            continue;
        };
        let n: Vec<f64> = inner
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        if let [x0, y0, x1, y1] = n[..] {
            boxes.push((x1 - x0, y1 - y0));
        }
    }
    boxes
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// What a video of the deck must be.
#[derive(Debug, Clone, Copy)]
pub struct VideoExpect {
    /// Its frames' size, in pixels.
    pub size: (u32, u32),
    pub fps: u32,
    /// How many shown slides it shows, each for `frames_per_slide` frames, from a keyframe.
    pub slides: usize,
    pub frames_per_slide: u32,
}

/// A one-colour frame compresses to well under a byte per thousand pixels (about 700 bytes
/// for 1920×1080); a slide with any text on it to many times that.
const BYTES_PER_KILOPIXEL: u64 = 1;

/// Whether `bytes` are an AV1 MP4 as `expect` says, with something on every slide: no slide
/// whose frames together are so small they can only be one colour. (A slide's first frame
/// may well be one colour: its entrance starts from nothing.)
pub fn check_mp4(bytes: &[u8], expect: &VideoExpect) -> Result<()> {
    let track = read_video_track(bytes)?;
    if (track.width, track.height) != expect.size {
        return Err(Error::msg(format!(
            "a {}×{} video, not {}×{}",
            track.width, track.height, expect.size.0, expect.size.1
        )));
    }
    let timescale = u64::from(track.timescale.max(1));
    let fps = u64::from(expect.fps.max(1));
    let frames = u64::from(expect.frames_per_slide) * expect.slides as u64;
    let length: u64 = track.durations.iter().map(|d| u64::from(*d)).sum();
    if length * fps != frames * timescale || track.duration != length {
        return Err(Error::msg(format!(
            "{:.3}s of video, not {:.3}s",
            length as f64 / timescale as f64,
            frames as f64 / fps as f64
        )));
    }
    if track.sizes.len() != track.durations.len() || track.sizes.is_empty() {
        return Err(Error::msg(format!(
            "{} frames but {} frame times",
            track.sizes.len(),
            track.durations.len()
        )));
    }
    // Each slide's bytes, by when its frames start.
    let slide_length = u64::from(expect.frames_per_slide.max(1)) * timescale;
    let mut bytes_per_slide = vec![0u64; expect.slides];
    let mut starts_key = vec![false; expect.slides];
    let mut at = 0u64;
    for (n, (size, duration)) in track.sizes.iter().zip(&track.durations).enumerate() {
        let slide = ((at * fps / slide_length) as usize).min(expect.slides.saturating_sub(1));
        if at * fps % slide_length == 0 && track.keys.contains(&(n as u32 + 1)) {
            starts_key[slide] = true;
        }
        bytes_per_slide[slide] += u64::from(*size);
        at += u64::from(*duration);
    }
    if let Some(slide) = starts_key.iter().position(|key| !key) {
        return Err(Error::msg(format!(
            "slide {} does not start on a keyframe",
            slide + 1
        )));
    }
    let least = u64::from(expect.size.0) * u64::from(expect.size.1) * BYTES_PER_KILOPIXEL / 1000;
    if let Some(slide) = bytes_per_slide.iter().position(|b| *b < least) {
        return Err(Error::msg(format!(
            "slide {} is all one colour ({} bytes)",
            slide + 1,
            bytes_per_slide[slide]
        )));
    }
    Ok(())
}

/// How many frames the video stores for each slide of `expect`, by when they start: as many
/// as the slide is shown for if each was captured, and fewer where a frame is held (a held
/// frame is stored once, lasting as long as it shows).
pub fn stored_frames(bytes: &[u8], expect: &VideoExpect) -> Result<Vec<usize>> {
    let track = read_video_track(bytes)?;
    let fps = u64::from(expect.fps.max(1));
    let slide_length =
        u64::from(expect.frames_per_slide.max(1)) * u64::from(track.timescale.max(1));
    let mut stored = vec![0usize; expect.slides];
    let mut at = 0u64;
    for duration in &track.durations {
        let slide = (at * fps / slide_length) as usize;
        if let Some(count) = stored.get_mut(slide) {
            *count += 1;
        }
        at += u64::from(*duration);
    }
    Ok(stored)
}

/// A video track's index, from an MP4 as mp4.rs writes it.
#[derive(Debug, PartialEq)]
struct VideoTrack {
    width: u32,
    height: u32,
    timescale: u32,
    /// The track's length, from `mdhd`, in its time units.
    duration: u64,
    durations: Vec<u32>,
    /// The keyframes, numbered from 1.
    keys: Vec<u32>,
    sizes: Vec<u32>,
}

fn read_video_track(file: &[u8]) -> Result<VideoTrack> {
    let top = mp4_boxes(file)?;
    let kinds: Vec<&[u8; 4]> = top.iter().map(|(k, _)| k).collect();
    if kinds.first() != Some(&b"ftyp") {
        return Err(Error::msg("the file is not an MP4"));
    }
    let moov = child(&top, b"moov")?;
    let trak = child(&mp4_boxes(moov)?, b"trak")?;
    let trak = mp4_boxes(trak)?;
    let mdia = mp4_boxes(child(&trak, b"mdia")?)?;
    let hdlr = child(&mdia, b"hdlr")?;
    if hdlr.get(8..12) != Some(b"vide") {
        return Err(Error::msg("the first track is not video"));
    }
    let mdhd = child(&mdia, b"mdhd")?;
    let (timescale, duration) = match mdhd.first() {
        Some(1) => (u32_at(mdhd, 20)?, u64_at(mdhd, 24)?),
        _ => (u32_at(mdhd, 12)?, u64::from(u32_at(mdhd, 16)?)),
    };
    let minf = mp4_boxes(child(&mdia, b"minf")?)?;
    let stbl = mp4_boxes(child(&minf, b"stbl")?)?;
    let stsd = child(&stbl, b"stsd")?;
    let entries = mp4_boxes(stsd.get(8..).unwrap_or_default())?;
    let entry = child(&entries, b"av01").map_err(|_| Error::msg("the video is not AV1"))?;
    let width = u32::from(u16_at(entry, 24)?);
    let height = u32::from(u16_at(entry, 26)?);
    let mut durations = Vec::new();
    for run in table(child(&stbl, b"stts")?, 0, 8)? {
        let (count, duration) = (u32_at(run, 0)?, u32_at(run, 4)?);
        durations.extend((0..count).map(|_| duration));
    }
    let keys = table(child(&stbl, b"stss")?, 0, 4)?
        .iter()
        .map(|e| u32_at(e, 0))
        .collect::<Result<_>>()?;
    let sizes = table(child(&stbl, b"stsz")?, 4, 4)?
        .iter()
        .map(|e| u32_at(e, 0))
        .collect::<Result<_>>()?;
    Ok(VideoTrack {
        width,
        height,
        timescale,
        duration,
        durations,
        keys,
        sizes,
    })
}

fn broken() -> Error {
    Error::msg("the MP4 is broken")
}

/// The boxes in `data`: (type, body).
fn mp4_boxes(data: &[u8]) -> Result<Vec<([u8; 4], &[u8])>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let size32 = u32_at(data, at)? as usize;
        let kind: [u8; 4] = data
            .get(at + 4..at + 8)
            .and_then(|k| k.try_into().ok())
            .ok_or_else(broken)?;
        let (head, size) = match size32 {
            1 => (16, u64_at(data, at + 8)? as usize),
            0 => (8, data.len() - at),
            n => (8, n),
        };
        let body = data.get(at + head..at + size).ok_or_else(broken)?;
        out.push((kind, body));
        at += size;
    }
    Ok(out)
}

fn child<'a>(boxes: &[([u8; 4], &'a [u8])], kind: &[u8; 4]) -> Result<&'a [u8]> {
    boxes
        .iter()
        .find(|(k, _)| k == kind)
        .map(|(_, body)| *body)
        .ok_or_else(|| {
            Error::msg(format!(
                "the MP4 has no {} box",
                String::from_utf8_lossy(kind)
            ))
        })
}

/// A full box's table: its entry count after `skip` bytes, then entries `width` bytes each.
fn table(body: &[u8], skip: usize, width: usize) -> Result<Vec<&[u8]>> {
    let n = u32_at(body, 4 + skip)? as usize;
    (0..n)
        .map(|i| {
            body.get(8 + skip + i * width..8 + skip + (i + 1) * width)
                .ok_or_else(broken)
        })
        .collect()
}

fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    let bytes = data.get(at..at + 2).ok_or_else(broken)?;
    Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    let bytes = data.get(at..at + 4).ok_or_else(broken)?;
    Ok(u32::from_be_bytes(bytes.try_into().expect("4 bytes")))
}

fn u64_at(data: &[u8], at: usize) -> Result<u64> {
    let bytes = data.get(at..at + 8).ok_or_else(broken)?;
    Ok(u64::from_be_bytes(bytes.try_into().expect("8 bytes")))
}

/// Whether `bytes` are a PNG of a slide `canvas` (w, h) pixels: its shape, at most its width,
/// and not blank.
pub fn check_png(bytes: &[u8], canvas: (u32, u32)) -> Result<()> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(Error::msg("the file is not a PNG"));
    }
    let image = capture::decode_png(bytes)?;
    let (w, h) = (f64::from(image.width), f64::from(image.height));
    let tall = w * f64::from(canvas.1) / f64::from(canvas.0.max(1));
    // The capture leaves out the edge under a point of the fitted slide (see
    // `inside_whole_points`): up to two points of its height.
    if image.width > canvas.0 || (h - tall).abs() > 2.0 {
        return Err(Error::msg(format!(
            "a {}×{} image of a {}×{} slide",
            image.width, image.height, canvas.0, canvas.1
        )));
    }
    if is_blank(&image) {
        return Err(Error::msg("the image is blank"));
    }
    Ok(())
}

/// Whether `bytes` are a JPEG of a slide `canvas` (w, h) pixels at `scale`: exactly the canvas
/// times the scale.
pub fn check_jpeg(bytes: &[u8], canvas: (u32, u32), scale: f64) -> Result<()> {
    if !bytes.starts_with(&[0xff, 0xd8]) || !bytes.ends_with(&[0xff, 0xd9]) {
        return Err(Error::msg("the file is not a whole JPEG"));
    }
    let (width, height) = jpeg_size(bytes).ok_or_else(|| Error::msg("the JPEG has no size"))?;
    let wide = (f64::from(canvas.0) * scale).round();
    let tall = (wide * f64::from(canvas.1) / f64::from(canvas.0.max(1))).round();
    if (f64::from(width), f64::from(height)) != (wide, tall) {
        return Err(Error::msg(format!(
            "a {width}×{height} image of a {}×{} slide at {scale}×",
            canvas.0, canvas.1
        )));
    }
    Ok(())
}

/// The width and height a JPEG's frame header gives.
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        let marker = *bytes.get(at + 1)?;
        if *bytes.get(at)? != 0xff {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([
            *bytes.get(at + 2)?,
            *bytes.get(at + 3)?,
        ]));
        // A start of frame, of any kind but the tables that share its range.
        if (0xc0..=0xcf).contains(&marker) && ![0xc4, 0xc8, 0xcc].contains(&marker) {
            let side = |from: usize| {
                Some(u32::from(u16::from_be_bytes([
                    *bytes.get(from)?,
                    *bytes.get(from + 1)?,
                ])))
            };
            return Some((side(at + 7)?, side(at + 5)?));
        }
        at += 2 + length;
    }
}

/// Whether `bytes` are an exported image of a slide `canvas` (w, h) pixels, at its own size:
/// a PNG of exactly that size, whatever the screen it was captured on, and not blank.
pub fn check_slide_image(bytes: &[u8], canvas: (u32, u32)) -> Result<()> {
    check_png(bytes, canvas)?;
    let image = capture::decode_png(bytes)?;
    if (image.width, image.height) != canvas {
        return Err(Error::msg(format!(
            "a {}×{} image of a {}×{} slide",
            image.width, image.height, canvas.0, canvas.1
        )));
    }
    Ok(())
}

/// Whether nearly every pixel (all but one in a thousand) is the image's most common colour,
/// or the image is fully transparent: nothing was drawn.
pub fn is_blank(image: &Image) -> bool {
    let pixels: Vec<[u8; 4]> = image
        .rgba
        .chunks_exact(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect();
    if pixels.iter().all(|p| p[3] == 0) {
        return true;
    }
    let mut counts = std::collections::HashMap::<[u8; 4], usize>::new();
    for p in &pixels {
        *counts.entry(*p).or_default() += 1;
    }
    let Some((&common, _)) = counts.iter().max_by_key(|(_, n)| **n) else {
        return true;
    };
    let differs = |p: &&[u8; 4]| p.iter().zip(common).any(|(a, b)| a.abs_diff(b) > 16);
    pixels.iter().filter(differs).count() * 1000 < pixels.len()
}

/// Whether `source` is a deck that stands on its own, showing the `shown` slides: the
/// runtime is in it and every asset is inlined.
pub fn check_html_export(source: &str, shown: &[String]) -> Result<()> {
    let slides: Vec<String> = html::find_slides(source)
        .iter()
        .filter(|s| s.hidden.is_none())
        .map(|s| s.id.clone().unwrap_or_default())
        .collect();
    if slides != shown {
        return Err(Error::msg(format!(
            "shows slides {slides:?}, not {shown:?}"
        )));
    }
    if !source.contains(html::CSS_START) || !source.contains(html::JS_START) {
        return Err(Error::msg("the runtime is missing"));
    }
    let left: Vec<&str> = html::asset_refs(source).iter().map(|(_, p)| *p).collect();
    if !left.is_empty() {
        return Err(Error::msg(format!(
            "assets not inlined: {}",
            left.join(", ")
        )));
    }
    Ok(())
}

/// Whether `bytes` are a presentation of `slides` slides holding every one of `texts`.
pub fn check_pptx(bytes: &[u8], slides: usize, texts: &[String]) -> Result<()> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| Error::msg(format!("the file is not a PowerPoint package: {e}")))?;
    let slide_files: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.name_for_index(i)?.ok())
        .map(|name| name.into_owned())
        .filter(|name| is_slide_part(name))
        .collect();
    if slide_files.len() != slides {
        return Err(Error::msg(format!(
            "{} slides in the file, {slides} shown in the deck",
            slide_files.len()
        )));
    }
    let mut xml = String::new();
    for name in &slide_files {
        zip.by_name(name)
            .map_err(|e| Error::msg(format!("cannot read {name}: {e}")))?
            .read_to_string(&mut xml)?;
    }
    for name in ["[Content_Types].xml", "ppt/presentation.xml"] {
        if zip.by_name(name).is_err() {
            return Err(Error::msg(format!("{name} is missing")));
        }
    }
    let missing: Vec<&str> = texts
        .iter()
        .filter(|t| !xml.contains(t.as_str()))
        .map(String::as_str)
        .collect();
    if !missing.is_empty() {
        return Err(Error::msg(format!("text missing: {}", missing.join(", "))));
    }
    Ok(())
}

/// Whether the presentation `bytes` holds `slides` slides that are each one picture and no
/// text, every picture a PNG in the shape of the `canvas` with something drawn on it.
pub fn check_pptx_pictures(bytes: &[u8], slides: usize, canvas: (u32, u32)) -> Result<()> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| Error::msg(format!("the file is not a PowerPoint package: {e}")))?;
    let names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.name_for_index(i)?.ok())
        .map(|name| name.into_owned())
        .collect();
    for name in names.iter().filter(|name| is_slide_part(name)) {
        let mut xml = String::new();
        zip.by_name(name)
            .map_err(|e| Error::msg(format!("cannot read {name}: {e}")))?
            .read_to_string(&mut xml)?;
        let pictures = xml.matches("<p:pic>").count();
        if pictures != 1 || xml.contains("<a:t>") {
            return Err(Error::msg(format!(
                "{name} is not one picture: {pictures} pictures{}",
                if xml.contains("<a:t>") {
                    ", and text"
                } else {
                    ""
                }
            )));
        }
    }
    let media: Vec<&String> = names
        .iter()
        .filter(|name| name.starts_with("ppt/media/"))
        .collect();
    if media.len() != slides {
        return Err(Error::msg(format!(
            "{} pictures in the file, {slides} slides",
            media.len()
        )));
    }
    for name in media {
        let mut png = Vec::new();
        zip.by_name(name)
            .map_err(|e| Error::msg(format!("cannot read {name}: {e}")))?
            .read_to_end(&mut png)?;
        let image = capture::decode_png(&png).map_err(|e| Error::msg(format!("{name}: {e}")))?;
        // In the slide's shape: but for the edge under a point of the fitted slide that is left
        // out of the capture, which a larger picture has more pixels of. How large it is depends
        // on the platform: where a capture is of the window's own pixels, it is no wider than
        // the window.
        let expected = f64::from(image.width) * f64::from(canvas.1) / f64::from(canvas.0);
        let slack = 2.0 + expected * 0.005;
        if (f64::from(image.height) - expected).abs() > slack {
            return Err(Error::msg(format!(
                "{name} is {}×{}, not a {}×{} slide",
                image.width, image.height, canvas.0, canvas.1
            )));
        }
        if is_blank(&image) {
            return Err(Error::msg(format!("{name} is blank")));
        }
    }
    Ok(())
}

/// `ppt/slides/slide<n>.xml`.
fn is_slide_part(name: &str) -> bool {
    name.strip_prefix("ppt/slides/slide")
        .and_then(|rest| rest.strip_suffix(".xml"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::lint;

    fn package(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in parts {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn package_bytes(parts: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in parts {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_the_deck_the_folder_and_the_texts() {
        let args = Args::parse(&strings(&["a/deck.html", "out", "Hello", "World"])).unwrap();
        assert_eq!(
            args,
            Args {
                deck: PathBuf::from("a/deck.html"),
                out: PathBuf::from("out"),
                texts: strings(&["Hello", "World"]),
            }
        );
        assert!(Args::parse(&strings(&["a/deck.html"])).is_err());
    }

    const PAGE: pdf::PageSize = pdf::PageSize {
        width: 1440.0,
        height: 810.0,
    };

    fn pdf_of(pages: &[&str]) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n1 0 obj << /Type /Pages /Count 2 >> endobj\n".to_vec();
        for page in pages {
            out.extend_from_slice(page.as_bytes());
            out.push(b'\n');
        }
        out.extend_from_slice(b"5 0 obj << /Type /Font >> endobj\n%%EOF\n");
        out
    }

    #[test]
    fn a_pdf_needs_its_header_and_end() {
        let page = "<< /Type /Page /MediaBox [0 0 1440 810] >>";
        assert!(check_pdf(&pdf_of(&[page, page]), 2, PAGE).is_ok());
        assert!(check_pdf(b"<html></html>", 0, PAGE).is_err());
        assert!(check_pdf(b"%PDF-1.7\n1 0 obj\n", 0, PAGE).is_err());
    }

    #[test]
    fn a_pdf_needs_a_page_per_shown_slide() {
        // Spaced as WebView2 and Cairo write it, and packed as other writers do.
        let spaced = "<< /Type /Page /MediaBox [0 0 1440 810] >>";
        let packed = "<</Type/Page/MediaBox[0 0 1440.0 810.0]>>";
        assert!(check_pdf(&pdf_of(&[spaced, packed]), 2, PAGE).is_ok());
        let err = check_pdf(&pdf_of(&[spaced]), 2, PAGE)
            .unwrap_err()
            .to_string();
        assert!(err.contains("1 pages"), "{err}");
        assert_eq!(pdf_pages(b"/Type /Pages /Type /PageLabel /Type /Page>>"), 1);
    }

    #[test]
    fn a_pdf_needs_pages_of_the_slide_size() {
        let a4 = "<< /Type /Page /MediaBox [0 0 595.28 841.89] >>";
        let err = check_pdf(&pdf_of(&[a4]), 1, PAGE).unwrap_err().to_string();
        assert!(err.contains("595.28"), "{err}");
        let inherited = "<< /Type /Page >>";
        assert!(
            check_pdf(&pdf_of(&[inherited]), 1, PAGE).is_err(),
            "no size at all"
        );
        assert_eq!(
            media_boxes(b"/MediaBox [ 0 0 1440 810.4 ] /MediaBox [x]"),
            [(1440.0, 810.4)]
        );
    }

    #[test]
    fn a_pdf_needs_text() {
        let page = "<< /Type /Page /MediaBox [0 0 1440 810] >>";
        let file = pdf_of(&[page]);
        let without = String::from_utf8(file)
            .unwrap()
            .replace("/Font", "/XObject");
        let err = check_pdf(without.as_bytes(), 1, PAGE)
            .unwrap_err()
            .to_string();
        assert!(err.contains("no text"), "{err}");
    }

    /// An image of `width` × `height` in the fixture's paper colour, with `ink` of its pixels,
    /// scattered, dark, as text would be.
    fn slide_image(width: u32, height: u32, ink: usize) -> Image {
        let pixels = (width * height) as usize;
        let mut rgba = [244u8, 241, 234, 255].repeat(pixels);
        let mut at = 0usize;
        for _ in 0..ink {
            // Steps coprime to any frame size here, so no pixel is inked twice.
            at = (at + 7919) % pixels;
            rgba[at * 4..at * 4 + 4].copy_from_slice(&[28, 27, 25, 255]);
        }
        Image {
            width,
            height,
            rgba,
        }
    }

    /// A video of one keyframe per image, each shown for `frames` frames at 24 fps.
    fn video_of(images: &[Image], frames: u32) -> Vec<u8> {
        let (w, h) = (images[0].width, images[0].height);
        let mut out = Cursor::new(Vec::new());
        let mut writer =
            video::VideoWriter::new(&mut out, (w, h), 24, video::Quality::Standard).unwrap();
        for image in images {
            writer.keyframe();
            writer.push(image).unwrap();
            for _ in 1..frames {
                writer.repeat().unwrap();
            }
        }
        writer.finish(None).unwrap();
        out.into_inner()
    }

    fn expect(size: (u32, u32), frames_per_slide: u32, slides: usize) -> VideoExpect {
        VideoExpect {
            size,
            fps: 24,
            slides,
            frames_per_slide,
        }
    }

    #[test]
    fn a_video_is_its_size_and_length_with_a_keyframe_per_slide() {
        let images = [slide_image(320, 180, 4000), slide_image(320, 180, 9000)];
        let file = video_of(&images, 12);
        assert!(check_mp4(&file, &expect((320, 180), 12, 2)).is_ok());

        let size = check_mp4(&file, &expect((640, 360), 12, 2))
            .unwrap_err()
            .to_string();
        assert!(size.contains("320×180"), "{size}");
        let length = check_mp4(&file, &expect((320, 180), 18, 2))
            .unwrap_err()
            .to_string();
        assert!(length.contains("1.000s of video, not 1.500s"), "{length}");
        let keys = check_mp4(&file, &expect((320, 180), 8, 3))
            .unwrap_err()
            .to_string();
        assert!(
            keys.contains("slide 2 does not start on a keyframe"),
            "{keys}"
        );
    }

    #[test]
    fn a_slide_of_one_colour_fails() {
        // The 0×0 window of a hidden Linux webview gives frames with nothing on them.
        let blank = slide_image(1920, 1080, 0);
        let file = video_of(&[slide_image(1920, 1080, 200_000), blank], 2);
        let err = check_mp4(&file, &expect((1920, 1080), 2, 2))
            .unwrap_err()
            .to_string();
        assert!(err.contains("slide 2 is all one colour"), "{err}");
    }

    #[test]
    fn a_slide_may_start_from_one_colour_as_its_entrance_plays() {
        let (w, h) = (1920, 1080);
        let mut out = Cursor::new(Vec::new());
        let mut writer =
            video::VideoWriter::new(&mut out, (w, h), 24, video::Quality::Standard).unwrap();
        for _ in 0..2 {
            writer.keyframe();
            writer.push(&slide_image(w, h, 0)).unwrap();
            writer.push(&slide_image(w, h, 200_000)).unwrap();
        }
        writer.finish(None).unwrap();
        assert!(check_mp4(&out.into_inner(), &expect((w, h), 2, 2)).is_ok());
    }

    #[test]
    fn a_broken_or_foreign_file_is_not_a_video() {
        assert!(check_mp4(b"not an mp4 at all", &expect((2, 2), 1, 1)).is_err());
        let file = video_of(&[slide_image(64, 36, 100)], 1);
        let cut = &file[..file.len() - 40];
        assert!(check_mp4(cut, &expect((64, 36), 1, 1)).is_err());
    }

    #[test]
    fn a_slide_image_is_a_png_of_the_slide_shape_with_something_on_it() {
        let png = |image: &Image| capture::encode_png(image).unwrap();
        assert!(check_png(&png(&slide_image(1920, 1080, 50_000)), (1920, 1080)).is_ok());
        // Captured smaller than the canvas (a window fitted to the screen) is fine.
        assert!(check_png(&png(&slide_image(1536, 864, 40_000)), (1920, 1080)).is_ok());

        let shape = check_png(&png(&slide_image(1920, 1200, 50_000)), (1920, 1080))
            .unwrap_err()
            .to_string();
        assert!(shape.contains("1920×1200"), "{shape}");
        assert!(check_png(&png(&slide_image(3840, 2160, 50_000)), (1920, 1080)).is_err());
        let blank = check_png(&png(&slide_image(1920, 1080, 0)), (1920, 1080))
            .unwrap_err()
            .to_string();
        assert!(blank.contains("blank"), "{blank}");
        assert!(check_png(b"GIF89a", (1920, 1080)).is_err());
    }

    #[test]
    fn a_slide_jpeg_is_whole_and_the_canvas_times_the_scale_wide() {
        let jpeg = |w, h| crate::export::encode_jpeg(&slide_image(w, h, 400), 80).unwrap();
        assert_eq!(jpeg_size(&jpeg(128, 72)), Some((128, 72)));
        assert!(check_jpeg(&jpeg(128, 72), (64, 36), 2.0).is_ok());
        assert!(
            check_jpeg(&jpeg(128, 70), (64, 36), 2.0).is_err(),
            "an edge off"
        );
        let small = check_jpeg(&jpeg(64, 36), (64, 36), 2.0).unwrap_err();
        assert_eq!(small.to_string(), "a 64×36 image of a 64×36 slide at 2×");
        assert!(check_jpeg(&jpeg(128, 128), (64, 36), 2.0).is_err());
        let whole = jpeg(128, 72);
        let cut = check_jpeg(&whole[..whole.len() - 2], (64, 36), 2.0).unwrap_err();
        assert_eq!(cut.to_string(), "the file is not a whole JPEG");
        let png = capture::encode_png(&slide_image(128, 72, 400)).unwrap();
        assert!(check_jpeg(&png, (64, 36), 2.0).is_err());
        assert_eq!(jpeg_size(&[0xff, 0xd8, 0xff, 0xd9]), None);
    }

    #[test]
    fn only_a_cancelled_export_counts_as_cancelled() {
        assert!(cancelled(Err::<(), _>(Error::msg("the export was cancelled"))).is_ok());
        let failed = cancelled(Err::<(), _>(Error::msg("no printer"))).unwrap_err();
        assert_eq!(failed.to_string(), "it failed otherwise: no printer");
        let done = cancelled(Ok(3)).unwrap_err();
        assert_eq!(
            done.to_string(),
            "it went through although it was cancelled"
        );
    }

    #[test]
    fn the_selection_of_the_fixture_has_its_hidden_slide_and_leaves_one_out() {
        let loaded = deck::load(&fixture()).unwrap();
        let picked = selection(&loaded);
        let ids: Vec<&str> = picked.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["hidden", "shapes"]);
        // Out of the deck's order, they are found in it where they are.
        let snapshot = Snapshot::take(&fixture(), Pick::Listed(&picked)).unwrap();
        assert_eq!(snapshot.ids(), ["shapes", "hidden"]);
    }

    #[test]
    fn the_scripted_deck_draws_its_first_slide_frame_by_frame() {
        let dir = crate::test_support::TempDir::canonical("export-smoke");
        let file = dir.write("deck.html", SCRIPTED_DECK);
        let loaded = deck::load(&file).unwrap();
        let ids: Vec<&str> = loaded.slides.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["drawn", "still"]);
        // The page the export loads still has the script and the canvas it draws on.
        let served = Snapshot::take(&file, Pick::Whole).unwrap().served_page();
        assert!(served.contains("<canvas id=\"scene\""));
        assert!(served.contains("requestAnimationFrame(draw);"));
    }

    #[test]
    fn a_video_stores_a_frame_for_each_capture_and_one_for_a_held_slide() {
        // The first slide captured on each of its 4 frames, the second held from its second.
        let (drawn, still) = (slide_image(320, 180, 4000), slide_image(320, 180, 9000));
        let mut out = Cursor::new(Vec::new());
        let mut writer =
            video::VideoWriter::new(&mut out, (320, 180), 24, video::Quality::Standard).unwrap();
        writer.keyframe();
        for _ in 0..4 {
            writer.push(&drawn).unwrap();
        }
        writer.keyframe();
        writer.push(&still).unwrap();
        writer.push(&still).unwrap();
        writer.repeat().unwrap();
        writer.repeat().unwrap();
        writer.finish(None).unwrap();
        let file = out.into_inner();
        let stored = stored_frames(&file, &expect((320, 180), 4, 2)).unwrap();
        assert_eq!(stored, [4, 2]);
        assert!(check_scripted(&stored, 4).is_ok());
        assert!(stored_frames(b"not a video", &expect((320, 180), 4, 2)).is_err());
    }

    #[test]
    fn a_script_must_draw_every_frame_of_its_slide_and_leave_the_other_held() {
        // The hidden window gave the script no frames: its slide is one still.
        let frozen = check_scripted(&[1, 6], 12).unwrap_err().to_string();
        assert_eq!(frozen, "the script drew 1 of the 12 frames of its slide");
        // The script, still running, kept a slide busy that it does not touch.
        let busy = check_scripted(&[12, 12], 12).unwrap_err().to_string();
        assert!(busy.contains("was not held (12 frames stored)"), "{busy}");
        assert!(check_scripted(&[12, 6], 12).is_ok());
        assert!(check_scripted(&[12], 12).is_err());
    }

    #[test]
    fn the_odd_deck_shows_a_slide_more_than_the_app_counts() {
        let dir = crate::test_support::TempDir::canonical("export-smoke");
        let file = dir.write("deck.html", ODD_DECK);
        let loaded = deck::load(&file).unwrap();
        let ids: Vec<&str> = loaded.slides.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"], "the <div> is none of the app's slides");
        // The page the export loads says which of its slides is which of those.
        let served = Snapshot::take(&file, Pick::Whole).unwrap().served_page();
        assert!(served.contains("<div class=\"slide\" id=\"x\""));
        assert!(served.contains("<section data-slopslide-place=\"0\" class=\"slide\" id=\"a\""));
        assert!(served.contains("<section data-slopslide-place=\"1\" class=\"slide\" id=\"b\""));

        let plain = |rgb: [u8; 3]| Image {
            width: 4,
            height: 4,
            rgba: [rgb[0], rgb[1], rgb[2], 255].repeat(16),
        };
        assert_eq!(middle_colour(&plain([255, 0, 0])), Some(0));
        assert_eq!(middle_colour(&plain([0, 250, 10])), Some(1));
        assert_eq!(middle_colour(&plain([0, 0, 255])), Some(2));
        assert_eq!(middle_colour(&plain([255, 255, 255])), None);
        assert_eq!(middle_colour(&plain([90, 90, 90])), None);
    }

    #[test]
    fn the_broken_fixture_has_lint_errors_and_all_its_slides_are_still_chosen() {
        let source = std::fs::read_to_string(fixture()).unwrap();
        let dir = crate::test_support::TempDir::canonical("export-smoke");
        let file = dir.write("deck.html", unlinted(&source).unwrap());
        let errors = deck::lint(&file, None)
            .unwrap()
            .into_iter()
            .filter(|issue| issue.severity == crate::lint::Severity::Error)
            .count();
        assert!(errors > 0, "the linter refuses it");
        let loaded = deck::load(&file).unwrap();
        assert_eq!(loaded.slides[0].id, "#1", "one has no id");
        let last = loaded.slides.len() - 1;
        assert_eq!(loaded.slides[last].id, loaded.slides[last - 1].id);
        let every = ExportSlide::those(&loaded, |_, _| true);
        let snapshot = Snapshot::take(&file, Pick::Listed(&every)).unwrap();
        assert_eq!(snapshot.len(), loaded.slides.len());
        // As HTML, every one of them shows.
        let exported = snapshot.standalone(false);
        let slides = html::find_slides(&exported);
        assert_eq!(slides.len(), loaded.slides.len());
        assert!(slides.iter().all(|s| s.hidden.is_none()));
        assert!(unlinted("<main class=\"deck\"></main>").is_err());
    }

    #[test]
    fn the_fixture_takes_a_comment_and_a_slide_in_front() {
        let source = std::fs::read_to_string(fixture()).unwrap();
        let noted = commented(&source, "hidden").unwrap();
        assert!(noted.contains(PRIVATE_REMARK));
        let read = crate::comments::read(&noted);
        assert_eq!(
            serde_json::to_string(&read)
                .unwrap()
                .matches(PRIVATE_REMARK)
                .count(),
            1
        );
        assert!(no_marks(&source).is_ok());
        let found = no_marks(&noted).unwrap_err().to_string();
        assert!(found.contains(PRIVATE_REMARK), "{found}");
        // An exported list of its slides has none of it.
        let dir = crate::test_support::TempDir::canonical("export-smoke");
        let file = dir.write("deck.html", &noted);
        let loaded = deck::load(&file).unwrap();
        let every = ExportSlide::those(&loaded, |_, _| true);
        let exported = Snapshot::take(&file, Pick::Listed(&every))
            .unwrap()
            .standalone(true);
        no_marks(&exported).unwrap();

        let changed = with_a_slide_in_front(&source).unwrap();
        let ids: Vec<String> = html::find_slides(&changed)
            .iter()
            .map(|s| s.id.clone().unwrap_or_default())
            .collect();
        assert_eq!(ids, ["smoke-added", "title", "shapes", "hidden"]);
        assert!(with_a_slide_in_front("<main class=\"deck\"></main>").is_err());
        // The slide chosen before is found where it is now, not where it was.
        let before = deck::load(&fixture()).unwrap();
        let only = [ExportSlide::of(&before, 1)];
        let file = dir.write("changed.html", &changed);
        let later = Snapshot::take(&file, Pick::Listed(&only)).unwrap();
        assert_eq!(later.indexes(), [2]);
    }

    #[test]
    fn a_copy_of_the_deck_has_its_assets() {
        let dir = crate::test_support::TempDir::canonical("export-smoke");
        let copy = copy_of(&fixture(), &dir.join("copy"), |s| {
            Ok(s.replace("Shapes", "Forms"))
        })
        .unwrap();
        assert_eq!(copy, dir.join("copy/deck.html"));
        assert!(dir.join("copy/assets/checks.png").is_file());
        assert!(std::fs::read_to_string(&copy).unwrap().contains("Forms"));
        assert!(copy_of(&fixture(), &dir.join("bad"), |_| Err(Error::msg("no"))).is_err());
    }

    #[test]
    fn two_captures_of_one_slide_are_one_picture_and_two_slides_are_not() {
        let slide = slide_image(200, 100, 3000);
        assert!(same_picture(&slide, &slide));
        // A few pixels off, as an antialiased edge may be.
        let mut near = slide_image(200, 100, 3000);
        for px in near.rgba.chunks_exact_mut(4).take(100) {
            px.copy_from_slice(&[0, 0, 0, 255]);
        }
        assert!(same_picture(&slide, &near));
        assert!(!same_picture(&slide, &slide_image(200, 100, 9000)));
        assert!(!same_picture(&slide, &slide_image(200, 100, 0)));
        assert!(!same_picture(&slide, &slide_image(100, 50, 3000)));
    }

    #[test]
    fn an_exported_slide_image_is_exactly_the_slides_size() {
        let png = |w, h| capture::encode_png(&slide_image(w, h, 400)).unwrap();
        assert!(check_slide_image(&png(64, 36), (64, 36)).is_ok());
        // A render for the agent may be an edge short; an exported image may not.
        assert!(check_png(&png(64, 35), (64, 36)).is_ok());
        let short = check_slide_image(&png(64, 35), (64, 36)).unwrap_err();
        assert_eq!(short.to_string(), "a 64×35 image of a 64×36 slide");
        assert!(check_slide_image(&png(32, 18), (64, 36)).is_err());
    }

    #[test]
    fn blank_means_one_colour_or_see_through() {
        assert!(is_blank(&slide_image(100, 100, 5)));
        assert!(!is_blank(&slide_image(100, 100, 50)));
        let mut dark = slide_image(100, 100, 50);
        for px in dark.rgba.chunks_exact_mut(4).take(10) {
            px.copy_from_slice(&[0, 0, 0, 255]);
        }
        assert!(!is_blank(&dark), "whatever colour the first pixels are");
        let clear = Image {
            width: 2,
            height: 1,
            rgba: vec![0, 0, 0, 0, 255, 255, 255, 0],
        };
        assert!(is_blank(&clear));
    }

    #[test]
    fn the_html_export_of_the_fixture_stands_on_its_own() {
        let file = fixture();
        let dir = crate::test_support::TempDir::new("export-smoke");
        let out = dir.join("deck.html");
        deck::export(&file, &out).unwrap();
        let shown = strings(&["title", "shapes"]);
        check_html_export(&std::fs::read_to_string(&out).unwrap(), &shown).unwrap();
    }

    #[test]
    fn an_html_export_needs_its_slides_runtime_and_assets() {
        let shown = strings(&["a"]);
        let deck = |body: &str| {
            format!(
                "<html><head>{} {}</head><body><main class=\"deck\">{body}</main></body></html>",
                html::CSS_START,
                html::JS_START
            )
        };
        let one = r#"<section class="slide" id="a"></section><section class="slide" id="b" data-hidden></section>"#;
        assert!(check_html_export(&deck(one), &shown).is_ok());
        let err = check_html_export(&deck(r#"<section class="slide" id="b"></section>"#), &shown)
            .unwrap_err()
            .to_string();
        assert!(err.contains("\"b\""), "{err}");
        let bare = one.to_string();
        assert!(check_html_export(&bare, &shown)
            .unwrap_err()
            .to_string()
            .contains("runtime"));
        let linked = deck(r#"<section class="slide" id="a"><img src="assets/x.png"></section>"#);
        let err = check_html_export(&linked, &shown).unwrap_err().to_string();
        assert!(err.contains("assets/x.png"), "{err}");
    }

    #[test]
    fn a_presentation_needs_its_slides_and_texts() {
        let file = package(&[
            ("[Content_Types].xml", "<Types/>"),
            ("ppt/presentation.xml", "<p:presentation/>"),
            ("ppt/slides/slide1.xml", "<a:t>Export smoke test</a:t>"),
            ("ppt/slides/slide2.xml", "<a:t>Shapes</a:t>"),
            ("ppt/slides/_rels/slide1.xml.rels", "<Relationships/>"),
        ]);
        assert!(check_pptx(&file, 2, &strings(&["Export smoke test", "Shapes"])).is_ok());
        let wrong_count = check_pptx(&file, 3, &[]).unwrap_err().to_string();
        assert!(wrong_count.contains("2 slides"), "{wrong_count}");
        let missing = check_pptx(&file, 2, &strings(&["Nowhere"]))
            .unwrap_err()
            .to_string();
        assert!(missing.contains("Nowhere"), "{missing}");
        assert!(check_pptx(b"not a zip", 0, &[]).is_err());
    }

    #[test]
    fn a_presentation_of_pictures_is_one_picture_a_slide() {
        let png = |width, height| capture::encode_png(&slide_image(width, height, 40)).unwrap();
        let file = |slide: &str, picture: Vec<u8>| {
            package_bytes(&[
                ("ppt/slides/slide1.xml", slide.as_bytes().to_vec()),
                ("ppt/media/image1.png", picture),
            ])
        };
        let one = "<p:pic></p:pic>";
        assert!(check_pptx_pictures(&file(one, png(32, 18)), 1, (16, 9)).is_ok());
        let text = check_pptx_pictures(
            &file("<p:pic></p:pic><a:t>x</a:t>", png(32, 18)),
            1,
            (16, 9),
        )
        .unwrap_err()
        .to_string();
        assert!(text.contains("and text"), "{text}");
        let none = check_pptx_pictures(&file("<p:sp/>", png(32, 18)), 1, (16, 9))
            .unwrap_err()
            .to_string();
        assert!(none.contains("0 pictures"), "{none}");
        let count = check_pptx_pictures(&file(one, png(32, 18)), 2, (16, 9))
            .unwrap_err()
            .to_string();
        assert!(
            count.contains("1 pictures in the file, 2 slides"),
            "{count}"
        );
        let shape = check_pptx_pictures(&file(one, png(32, 32)), 1, (16, 9))
            .unwrap_err()
            .to_string();
        assert!(shape.contains("32×32"), "{shape}");
        // A capture of a small window is a smaller picture, and still the slide.
        assert!(check_pptx_pictures(&file(one, png(16, 9)), 1, (1920, 1080)).is_ok());
        let blank = capture::encode_png(&slide_image(32, 18, 0)).unwrap();
        let blank = check_pptx_pictures(&file(one, blank), 1, (16, 9))
            .unwrap_err()
            .to_string();
        assert!(blank.contains("is blank"), "{blank}");
    }

    #[test]
    fn a_presentation_needs_its_main_parts() {
        let file = package(&[("ppt/slides/slide1.xml", "<a:t>x</a:t>")]);
        assert!(check_pptx(&file, 1, &[]).is_err());
    }

    #[test]
    fn only_slide_parts_count_as_slides() {
        assert!(is_slide_part("ppt/slides/slide12.xml"));
        assert!(!is_slide_part("ppt/slides/_rels/slide1.xml.rels"));
        assert!(!is_slide_part("ppt/slides/slide.xml"));
        assert!(!is_slide_part("ppt/slideLayouts/slideLayout1.xml"));
    }

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/export-smoke/deck.html")
    }

    #[test]
    fn the_fixture_deck_has_shown_and_hidden_slides() {
        let loaded = deck::load(&fixture()).unwrap();
        let shown: Vec<&str> = loaded
            .slides
            .iter()
            .filter(|s| !s.hidden)
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(shown, ["title", "shapes"]);
        assert_eq!(loaded.slides.len(), 3);
    }

    #[test]
    fn the_fixture_deck_lints_clean_and_has_a_picture_to_inline() {
        let file = fixture();
        let errors: Vec<_> = deck::lint(&file, None)
            .unwrap()
            .into_iter()
            .filter(|issue| issue.severity == lint::Severity::Error)
            .collect();
        assert_eq!(errors, []);
        let source = deck::read_html(&file).unwrap();
        let assets: Vec<&str> = html::asset_refs(&source).iter().map(|(_, p)| *p).collect();
        assert_eq!(assets, ["assets/checks.png"]);
        assert!(file.with_file_name("assets/checks.png").is_file());
    }
}
