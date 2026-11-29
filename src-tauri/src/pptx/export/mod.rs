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
//! An export holds the slides its [`Options`] name, with or without their speaker notes, and
//! only the sections that have one of those slides.

mod pictures;
mod scene;
mod write;

use std::collections::HashMap;
use std::path::Path;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::capture::{self, Image};
use crate::error::{Error, Result};
use crate::export_job::{self, Job, Phase, Selection};
use crate::export_window::{self, Helper, Page};
use crate::{deck, html};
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

/// What a PowerPoint export holds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Options<'a> {
    /// What its slides are made of.
    pub content: Slides,
    /// The slides it holds (see [`Selection::of`]).
    pub slides: Option<&'a [String]>,
    /// Whether each slide comes with its speaker notes.
    pub notes: bool,
}

impl Options<'_> {
    /// Every shown slide with its notes, made of `content`: what the export has always been.
    pub fn of(content: Slides) -> Options<'static> {
        Options {
            content,
            slides: None,
            notes: true,
        }
    }
}

/// Exports the deck `file` (in the open workspace) to `dest` as a PowerPoint file, as `options`
/// say, telling `job` how far it is. A failed or cancelled export leaves no file behind, and a
/// file at `dest` as it was.
pub async fn export(
    app: &AppHandle,
    file: &Path,
    dest: &Path,
    options: Options<'_>,
    job: &Job<'_>,
) -> Result<()> {
    let loaded = deck::load(file)?;
    let selection = Selection::of(&loaded, options.slides)?;
    let canvas = html::slide_size(&deck::read_html(file)?).pixels();
    job.check()?;
    let (scene, shots) = match options.content {
        Slides::Elements => read_elements(app, file, canvas, &selection, job).await?,
        Slides::Pictures => pictures::read(app, file, &selection.ids, canvas, job).await?,
    };
    let notes = match options.notes {
        true => deck_notes(&loaded, &selection),
        false => HashMap::new(),
    };
    let sections = deck_sections(&loaded, &selection);
    let meta = Meta {
        title: loaded.title.clone(),
        canvas,
        notes,
        sections,
    };
    let folder = deck::folder(file).to_path_buf();
    export_job::write_file(dest, job, move || {
        package(&scene, &meta, &shots, |src| {
            let path = deck::resolve_in_deck(&folder, src).ok()?;
            std::fs::read(path).ok()
        })
    })
    .await
}

/// The scene of the slides of `selection` as native elements, read by the page's helper, with
/// the pictures of what cannot be one.
async fn read_elements(
    app: &AppHandle,
    file: &Path,
    canvas: (u32, u32),
    selection: &Selection,
    job: &Job<'_>,
) -> Result<(Scene, HashMap<usize, Vec<u8>>)> {
    let (window, signals) = export_window::open(
        app,
        file,
        canvas,
        Page {
            label: "pptx-export",
            title: "PowerPoint export",
            query: selection.query("static&print"),
            script: PPTX_JS,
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

/// The notes of each slide of `selection`; narration stands in for them where there are none,
/// as the words go on being said.
fn deck_notes(loaded: &deck::Deck, selection: &Selection) -> HashMap<String, String> {
    loaded
        .slides
        .iter()
        .enumerate()
        .filter(|(index, _)| selection.has(*index))
        .filter_map(|(_, s)| {
            let text = if s.notes.is_empty() {
                &s.narration
            } else {
                &s.notes
            };
            (!text.is_empty()).then(|| (s.id.clone(), text.clone()))
        })
        .collect()
}

/// Sections with the first slide of `selection` in each; one with none of them is left out.
fn deck_sections(loaded: &deck::Deck, selection: &Selection) -> Vec<(String, String)> {
    loaded
        .sections
        .iter()
        .enumerate()
        .filter_map(|(i, section)| {
            let end = loaded
                .sections
                .get(i + 1)
                .map_or(loaded.slides.len(), |next| next.before);
            let first = (section.before..end).find(|index| selection.has(*index))?;
            Some((section.title.clone(), loaded.slides.get(first)?.id.clone()))
        })
        .collect()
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
    use crate::export_job::tests::deck;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn an_export_is_every_shown_slide_with_notes_unless_asked() {
        let options = Options::of(Slides::Pictures);
        assert_eq!(options.content, Slides::Pictures);
        assert_eq!(options.slides, None);
        assert!(options.notes);
    }

    #[test]
    fn notes_come_for_the_exported_slides_only() {
        let (_dir, loaded) = deck();
        let shown = Selection::of(&loaded, None).unwrap();
        assert_eq!(
            deck_notes(&loaded, &shown),
            HashMap::from([("a".to_string(), "Say hello".to_string())])
        );
        // A hidden slide that is asked for brings its narration, as it has no notes.
        let picked = Selection::of(&loaded, Some(&ids(&["b"]))).unwrap();
        assert_eq!(
            deck_notes(&loaded, &picked),
            HashMap::from([("b".to_string(), "Spoken".to_string())])
        );
    }

    #[test]
    fn sections_start_at_their_first_exported_slide() {
        let (_dir, loaded) = deck();
        let unnamed = loaded.slides[2].id.clone();
        let section = |title: &str, id: &str| (title.to_string(), id.to_string());
        let shown = Selection::of(&loaded, None).unwrap();
        assert_eq!(
            deck_sections(&loaded, &shown),
            [section("Intro", "a"), section("Middle", &unnamed)],
            "one with only hidden slides is left out"
        );
        let picked = Selection::of(&loaded, Some(&ids(&["b", "d"]))).unwrap();
        assert_eq!(
            deck_sections(&loaded, &picked),
            [section("Intro", "b"), section("End", "d")]
        );
    }
}
