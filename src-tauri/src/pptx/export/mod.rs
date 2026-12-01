//! Writes a deck as a new `.pptx`. The page helper (`assets/pptx.js`) reads each shown slide as
//! rendered, in a hidden window, into a [`Scene`]; [`package`] turns that into a presentation of
//! native shapes, text and pictures, so it stays editable in PowerPoint.
//!
//! PowerPoint cannot draw everything a browser can. Transparent fills, linear gradients and
//! outer shadows map onto its own effects, an SVG's shapes, lines and text become freeforms,
//! lines and text boxes, backdrop blur is dropped, and anything else (filters, masks, 3D, an
//! SVG using those) comes as a picture. A picture needs its transparency: [`matte`] works it
//! out from two captures of the element alone, over white and over black.
//!
//! Asked for [`Slides::Pictures`], every slide is one picture instead (see [`pictures`]):
//! faithful everywhere, and not editable.
//!
//! An export holds the slides of its snapshot (see [`crate::export_snapshot`]), with or without
//! their speaker notes, and only the sections that have one of those slides.

mod pictures;
mod scene;
mod write;

use std::collections::HashMap;
use std::path::Path;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::capture::{self, Image};
use crate::deck;
use crate::error::{Error, Result};
use crate::export_job::{self, Job, Phase};
use crate::export_snapshot::Snapshot;
use crate::export_window::{self, Helper, Page};
pub(super) use scene::*;
pub(super) use write::package;

/// Where the page's helper answers; the navigation is caught, never made.
const SIGNAL_PATH: &str = "/.pptx-signal";
/// The page's helper, run once it has loaded; it starts by reporting when it is ready.
const PPTX_JS: &str = include_str!("../../../assets/pptx.js");
/// Pictures have this many pixels per slide pixel.
const SHOT_SCALE: f64 = 2.0;
const TASK: &str = "the PowerPoint export";

/// What a slide of the exported file is made of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Slides {
    /// Native shapes, text and pictures, editable in PowerPoint; what it cannot draw is
    /// simplified, and text is laid out again with the fonts found where the file is opened.
    #[default]
    Elements,
    /// One picture of the whole slide: exactly as the deck looks, and not editable.
    Pictures,
}

impl Slides {
    pub const ALL: [Slides; 2] = [Slides::Elements, Slides::Pictures];

    /// The name the export tool takes.
    pub fn name(self) -> &'static str {
        match self {
            Slides::Elements => "elements",
            Slides::Pictures => "pictures",
        }
    }

    pub fn parse(name: &str) -> Result<Slides> {
        Slides::ALL
            .into_iter()
            .find(|s| s.name().eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| {
                let names: Vec<&str> = Slides::ALL.iter().map(|s| s.name()).collect();
                Error::msg(format!("pptx_slides is one of {}", names.join(", ")))
            })
    }
}

/// What a PowerPoint export holds of its slides.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Options {
    /// What its slides are made of.
    pub content: Slides,
    /// Whether each slide comes with its speaker notes.
    pub notes: bool,
}

impl Options {
    /// Slides made of `content` with their notes: what the export has always been.
    pub fn of(content: Slides) -> Options {
        Options {
            content,
            notes: true,
        }
    }
}

/// Exports the slides of `snapshot` (the deck as the export holds it, see
/// [`crate::export_snapshot`]) to `dest` as a PowerPoint file, as `options` say, telling `job`
/// how far it is. The page that is read, the notes and the sections all come from the one
/// snapshot. A failed or cancelled export leaves no file behind, and a file at `dest` as it
/// was.
pub async fn export(
    app: &AppHandle,
    snapshot: &Snapshot,
    dest: &Path,
    options: Options,
    job: &Job<'_>,
) -> Result<()> {
    job.check()?;
    let (scene, shots) = match options.content {
        Slides::Elements => read_elements(app, snapshot, job).await?,
        Slides::Pictures => pictures::read(app, snapshot, job).await?,
    };
    let meta = meta(snapshot, options, &scene);
    let folder = deck::folder(snapshot.file()).to_path_buf();
    export_job::write_file(dest, job, move || {
        package(&scene, &meta, &shots, |src| {
            let path = deck::resolve_in_deck(&folder, src).ok()?;
            std::fs::read(path).ok()
        })
    })
    .await
}

/// What the file says besides its slides: the deck's title and canvas, and the notes and
/// sections of the snapshot's slides. Each goes to the slide of `scene` that is at its place in
/// the deck, which the export's page has every slide say (see
/// [`crate::html::with_places`]), so a note is never another slide's, also where the webview
/// shows other slides than the app counts (an element that is no `<section>` with the slide
/// class, say): such a slide has no notes, and the others keep theirs.
fn meta(snapshot: &Snapshot, options: Options, scene: &Scene) -> Meta {
    // Where in the scene the export's slide `nth` is.
    let read = |nth: usize| {
        let place = snapshot.indexes().get(nth)?;
        scene.slides.iter().position(|s| s.place == Some(*place))
    };
    let notes = match options.notes {
        true => snapshot
            .notes()
            .into_iter()
            .filter_map(|(nth, text)| Some((read(nth)?, text)))
            .collect(),
        false => HashMap::new(),
    };
    // A section starts at the first of its slides that was read.
    let all = snapshot.sections();
    let sections = all
        .iter()
        .enumerate()
        .filter_map(|(n, (title, first))| {
            let end = all.get(n + 1).map_or(snapshot.len(), |next| next.1);
            let at = (*first..end).find_map(read)?;
            Some((title.clone(), at))
        })
        .collect();
    Meta {
        title: snapshot.deck().title.clone(),
        canvas: snapshot.canvas(),
        notes,
        sections,
    }
}

/// The scene of the slides of `snapshot` as native elements, read by the page's helper from
/// the snapshot's page, which shows exactly those slides, with the pictures of what cannot be
/// an element.
async fn read_elements(
    app: &AppHandle,
    snapshot: &Snapshot,
    job: &Job<'_>,
) -> Result<(Scene, HashMap<usize, Vec<u8>>)> {
    let served = snapshot.serve();
    let (window, signals) = export_window::open(
        app,
        &served.url("static&print"),
        snapshot.canvas(),
        Page {
            label: "pptx-export",
            title: "PowerPoint export",
            script: PPTX_JS,
            before: None,
            signal: SIGNAL_PATH,
            purpose: "export",
            out_of_sight: true,
        },
    )?;

    let mut helper = Helper {
        window: &window,
        signals,
        task: TASK,
    };
    let read = read_scene(&mut helper, job).await;
    let _ = window.destroy();
    read
}

/// Reads the scene from the page and captures its pictures.
async fn read_scene(
    helper: &mut Helper<'_>,
    job: &Job<'_>,
) -> Result<(Scene, HashMap<usize, Vec<u8>>)> {
    let ready = job.unless_cancelled(helper.answer("ready")).await?;
    let count: usize = ready
        .get("slides")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    if count == 0 {
        return Err(Error::msg(crate::export_job::NO_SHOWN_SLIDES));
    }
    export_window::check_view(&ready)?;
    // A step for each slide: a hidden window's timers stop before a long deck is read through.
    let mut chunks: usize = 0;
    for index in 0..count {
        job.check()?;
        job.report(Phase::Slides, index, count);
        let scanned = helper
            .run(&format!("window.__slopPptx.scan({index})"), "scanned")
            .await?;
        chunks = scanned
            .get("chunks")
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
    }
    job.report(Phase::Slides, count, count);
    let mut encoded = String::new();
    for index in 0..chunks {
        job.check()?;
        let answer = helper
            .run(&format!("window.__slopPptx.chunk({index})"), "chunk")
            .await?;
        encoded.push_str(answer.get("data").map_or("", String::as_str));
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|e| Error::msg(format!("unreadable answer from the deck: {e}")))?;
    let scene: Scene = serde_json::from_slice(&bytes)
        .map_err(|e| Error::msg(format!("unreadable answer from the deck: {e}")))?;

    let mut shots = HashMap::new();
    let pictures = scene.shots.len();
    for (index, shot) in scene.shots.iter().enumerate() {
        job.check()?;
        job.report(Phase::Pictures, index, pictures);
        let png = if shot.opaque {
            capture_shot(helper, index, None).await?
        } else {
            let white = capture_shot(helper, index, Some("#ffffff")).await?;
            let black = capture_shot(helper, index, Some("#000000")).await?;
            capture::encode_png(&matte(
                &capture::decode_png(&white)?,
                &capture::decode_png(&black)?,
            )?)?
        };
        shots.insert(index, png);
    }
    if pictures > 0 {
        job.report(Phase::Pictures, pictures, pictures);
    }
    Ok((scene, shots))
}

async fn capture_shot(
    helper: &mut Helper<'_>,
    index: usize,
    paper: Option<&str>,
) -> Result<Vec<u8>> {
    let paper = paper.map_or("null".to_string(), |p| format!("\"{p}\""));
    let shown = helper
        .run(
            &format!("window.__slopPptx.isolate({index}, {paper})"),
            "isolated",
        )
        .await?;
    let (rect, viewport) = export_window::geometry(&shown)?;
    let scale: f64 = shown
        .get("scale")
        .and_then(|s| s.parse().ok())
        .filter(|s: &f64| *s > 0.0)
        .unwrap_or(1.0);
    let pixels = (rect.width / scale * SHOT_SCALE)
        .round()
        .clamp(1.0, f64::from(crate::size::MAX_PX)) as u32;
    export_window::capture(helper.window, rect, viewport, pixels).await
}

/// The picture with its transparency, from the same picture over white and over black. A pixel
/// lets through as much as it differs between the two; its colour is what it adds over black.
pub(super) fn matte(white: &Image, black: &Image) -> Result<Image> {
    if (white.width, white.height) != (black.width, black.height) {
        return Err(Error::msg("the two captures differ in size"));
    }
    let mut rgba = Vec::with_capacity(white.rgba.len());
    for (w, b) in white.rgba.chunks_exact(4).zip(black.rgba.chunks_exact(4)) {
        let through: i32 = (0..3)
            .map(|i| i32::from(w[i]) - i32::from(b[i]))
            .sum::<i32>()
            / 3;
        let alpha = (255 - through).clamp(0, 255);
        for channel in &b[..3] {
            rgba.push(if alpha == 0 {
                0
            } else {
                ((i32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8
            });
        }
        rgba.push(alpha as u8);
    }
    Ok(Image {
        width: white.width,
        height: white.height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_has_its_notes_unless_asked() {
        let options = Options::of(Slides::Pictures);
        assert_eq!(options.content, Slides::Pictures);
        assert!(options.notes);
        assert_eq!(Options::of(Slides::default()).content, Slides::Elements);
    }

    /// A scene of slides at these places of the deck; None for one the app does not count.
    fn scene_of(places: &[Option<usize>]) -> Scene {
        Scene {
            slides: places
                .iter()
                .map(|place| SceneSlide {
                    place: *place,
                    ..SceneSlide::default()
                })
                .collect(),
            shots: Vec::new(),
        }
    }

    #[test]
    fn notes_and_sections_are_only_paired_with_the_slides_they_are_of() {
        use crate::export_snapshot::tests::{snapshot, DECK};
        use crate::export_snapshot::Pick;
        // The slides a (with notes, in Intro) and the third (in Middle) show.
        let shown = snapshot(DECK, Pick::Shown);
        assert_eq!(shown.indexes(), [0, 2]);
        let with_notes = Options::of(Slides::Elements);
        let read = meta(&shown, with_notes, &scene_of(&[Some(0), Some(2)]));
        assert_eq!(read.title, "Talk");
        assert_eq!(read.canvas, shown.canvas());
        assert_eq!(read.notes, shown.notes());
        assert_eq!(read.sections, shown.sections());
        assert!(!read.notes.is_empty() && !read.sections.is_empty());
        let without = Options {
            notes: false,
            ..with_notes
        };
        assert!(meta(&shown, without, &scene_of(&[Some(0), Some(2)]))
            .notes
            .is_empty());

        // The page shows a slide more than the app counts, before the others: each note and
        // section still goes to its own slide, and the extra one has none.
        let extra = meta(&shown, with_notes, &scene_of(&[None, Some(0), Some(2)]));
        assert_eq!(extra.notes, HashMap::from([(1, "Say hello".to_string())]));
        assert_eq!(
            extra.sections,
            [("Intro".to_string(), 1), ("Middle".to_string(), 2)]
        );
        // A slide the page does not show takes its notes with it, and a section none of whose
        // slides is read is not in the file.
        let fewer = meta(&shown, with_notes, &scene_of(&[Some(2)]));
        assert!(fewer.notes.is_empty());
        assert_eq!(fewer.sections, [("Middle".to_string(), 0)]);
        // A page whose slides say no place pairs nothing.
        let unplaced = meta(&shown, with_notes, &scene_of(&[None, None]));
        assert!(unplaced.notes.is_empty() && unplaced.sections.is_empty());
        assert_eq!(unplaced.title, "Talk");
    }

    #[test]
    fn the_helper_reads_the_slides_the_page_shows() {
        // The snapshot's page shows exactly the export's slides (see export_snapshot.rs), and
        // the helper goes through those, by their place.
        assert!(PPTX_JS.contains(".deck > .slide:not([data-hidden])"));
        // Each slide it reads says which slide of the deck it is.
        assert!(PPTX_JS.contains(&format!(
            "slide.getAttribute(\"{}\")",
            crate::html::PLACE_ATTR
        )));
        assert!(PPTX_JS.contains(&format!("location.origin + \"{SIGNAL_PATH}?\"")));
    }
}
