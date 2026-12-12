//! Deck storage. A deck is one self-contained HTML file anywhere in a workspace (see
//! [`crate::workspace`]), with the media it uses in an `assets/` folder next to it:
//!
//! ```text
//! <folder>/
//!   talk.html      every slide, the shared styles, and the embedded player runtime
//!   assets/        user-attached media, referenced as assets/<file>
//! ```
//!
//! Decks the app creates get a folder of their own and the name `deck.html`
//! ([`DECK_FILE`]); any other file passing [`crate::workspace::classify`] opens as a deck too.
//! Nothing of the app's goes next to the deck: chat history and the other app state about a
//! workspace live in its sessions ([`crate::sessions`]), and what every deck shares lives in the
//! app ([`crate::agent::SYSTEM_PROMPT`]) or in the user's [`crate::files::app_home`] folder
//! (user templates, the agent's MCP config, sessions). Functions taking a `session` keep the
//! locked-slide guard of a running agent turn there (see [`crate::guard`]); the media in
//! `assets/` is handled by [`crate::assets`].
//!
//! A deck opens directly in any browser as a slideshow; [`export`] inlines the assets so the
//! single file can be shared on its own.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::assets::bring_assets;
use crate::clipboard::CopiedSlides;
use crate::comments::{self, Comments};
use crate::deck_cache::{self, Cached};
use crate::error::{Error, Result};
use crate::files::{atomic_write_stamped, canonical_file, unique_dir};
use crate::find;
use crate::guard::{self, read_guard, refresh_guard};
use crate::html;
use crate::lint;
use crate::narration;
use crate::pasted_styles::{self, TargetFacts};
use crate::review::{self, Review};
use crate::size::{SizeInfo, SlideSize, SIZE_META};
use crate::stamp::Stamp;
use crate::templates;

/// The file name of decks the app creates.
pub const DECK_FILE: &str = "deck.html";
const DECK_TEMPLATE: &str = include_str!("../assets/deck-template.html");
const BLANK_SLIDE: &str = include_str!("../assets/blank-slide.html");

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slide {
    pub id: String,
    /// Changes whenever this slide's markup changes, so only its preview reloads.
    pub hash: String,
    /// Skipped by the player (presenting, exported file); still shown in the editor.
    pub hidden: bool,
    /// Has elements the user moved by hand, waiting for the agent to tidy the layout.
    pub moved: bool,
    /// Can be changed by neither the user nor the agent until it is unlocked.
    pub locked: bool,
    /// The class of the block of pasted styles it is styled by (`pasted-3f9a2c`), for a slide
    /// pasted from another deck with that deck's styles (see [`paste_slides`]); None for a
    /// slide of the deck's own style.
    pub pasted: Option<String>,
    /// What is said over the slide, as plain text; empty without any (see [`html::narration`]).
    pub narration: String,
    /// What the presenter reads alongside it, as plain text; empty without any (see [`html::notes`]).
    pub notes: String,
    /// The seconds the presenter expects to spend on it; 0 without any (see [`html::TIME_ATTR`]).
    pub time: u32,
    /// How long the narration timeline shows it, in seconds; automatic without any (see
    /// [`html::DURATION_ATTR`]).
    pub duration: Option<f64>,
    /// When its narration starts on the timeline, in seconds after the slide does (see
    /// [`html::NARRATION_START_ATTR`]).
    pub narration_start: Option<f64>,
}

/// What a slide's timing on the narration timeline becomes; None removes that part of it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideTiming {
    pub slide: String,
    pub duration: Option<f64>,
    pub narration_start: Option<f64>,
}

/// A named group of slides, started by a marker between slides in the deck file.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    /// Position among the deck's section markers, in document order.
    pub index: usize,
    pub title: String,
    /// Number of slides before the marker; the section starts at the slide with this index.
    pub before: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deck {
    /// The deck file's absolute path; every command addresses the deck by it.
    pub id: String,
    pub title: String,
    /// The deck file's absolute path (the same as `id`).
    pub path: String,
    pub slides: Vec<Slide>,
    pub sections: Vec<Section>,
    /// Changes whenever anything outside the slides (styles, fonts, runtime) changes.
    pub shell_hash: String,
    /// What the user drew on slides, by slide id (see [`review`]).
    pub review: Review,
    /// What the user wrote about elements on slides, by slide id (see [`comments`]).
    pub comments: Comments,
    /// Id of the template the deck's design comes from (see [`crate::templates`]).
    pub template: Option<String>,
    /// Every slide's canvas (see [`crate::size`]).
    pub size: SizeInfo,
    /// The voice and language its narration is said in (see [`crate::narration`]).
    pub narration: narration::Settings,
    /// What the user asks of the agent for this deck alone (see [`html::INSTRUCTIONS_META`]).
    pub instructions: Option<String>,
    /// Changes whenever the instructions' tag does (its text, or where it is): it is no part
    /// of `shell_hash`, so that typing them reloads no slide. Empty without the tag.
    pub instructions_rev: String,
}

/// The deck file a command's deck id names: the absolute path of an existing HTML file.
pub fn deck_file(id: &str) -> Result<PathBuf> {
    let file = PathBuf::from(id);
    if !file.is_absolute() || !is_html(&file) {
        return Err(Error::msg(format!("invalid deck id: {id}")));
    }
    if !file.is_file() {
        return Err(Error::msg(format!("deck not found: {id}")));
    }
    Ok(file)
}

/// Whether the file name ends in `.html` or `.htm`.
pub fn is_html(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}

/// The folder holding the deck file, which its relative references resolve against.
pub fn folder(file: &Path) -> &Path {
    file.parent().unwrap_or(Path::new("."))
}

/// Resolves a deck-relative path, refusing anything that escapes the deck folder.
pub fn resolve_in_deck(dir: &Path, rel: &str) -> Result<PathBuf> {
    let rel_path = Path::new(rel);
    let safe = rel_path
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !safe || rel.is_empty() {
        return Err(Error::msg(format!("invalid path: {rel}")));
    }
    Ok(dir.join(rel_path))
}

pub fn read_html(file: &Path) -> Result<String> {
    Ok(fs::read_to_string(file)?)
}

pub(crate) fn write_html(file: &Path, html: &str) -> Result<()> {
    write_deck(file, html).map(drop)
}

/// Writes `html` over the deck and keeps it in the deck cache, so that what looks at the deck
/// next neither reads nor scans the file again; returns it as kept there.
fn write_deck(file: &Path, html: &str) -> Result<Arc<Cached>> {
    let written = atomic_write_stamped(file, html.as_bytes())?;
    let stamp = Stamp::from_metadata(&written)?;
    Ok(deck_cache::shared().put(file, html.into(), stamp))
}

/// Everything the app reads out of a deck's source, worked out in two passes over it (the
/// slides and sections, then what each slide holds) where each question used to scan the
/// document for itself. The deck cache keeps it with the source (see [`crate::deck_cache`]).
pub struct Parsed {
    pub slides: Vec<html::SlideSpan>,
    pub sections: Vec<html::SectionSpan>,
    /// Each slide's hash and what the app shows of it, in the order of `slides`.
    contents: Vec<(String, html::SlideContent)>,
    title: Option<String>,
    shell_hash: String,
    /// See [`Deck::instructions_rev`].
    instructions_rev: String,
    review: Review,
    comments: Comments,
    metas: html::AppMetas,
}

#[cfg(test)]
thread_local! {
    static PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many decks this thread has parsed, for tests that pin how often an operation does.
#[cfg(test)]
pub(crate) fn parses() -> usize {
    PARSES.get()
}

impl Parsed {
    pub fn of(source: &str) -> Self {
        #[cfg(test)]
        PARSES.set(PARSES.get() + 1);
        let (slides, sections) = html::find_spans(source);
        let contents = slides
            .iter()
            .map(|span| {
                let markup = &source[span.range.clone()];
                (html::content_hash(markup), html::slide_content(markup))
            })
            .collect();
        Self {
            contents,
            title: html::title(source),
            shell_hash: html::shell_hash(source, &slides, &sections),
            instructions_rev: html::instructions_range(source)
                .map(|r| html::content_hash(&format!("{}:{}", r.start, &source[r.clone()])))
                .unwrap_or_default(),
            review: review::read(source),
            comments: comments::read(source),
            metas: html::AppMetas::read(source),
            slides,
            sections,
        }
    }

    /// The slide `id`, with its hash.
    fn slide(&self, id: &str) -> Option<(&html::SlideSpan, &str)> {
        let index = self
            .slides
            .iter()
            .position(|s| s.id.as_deref() == Some(id))?;
        Some((&self.slides[index], &self.contents[index].0))
    }

    /// Whether slide `id` exists and is locked.
    fn is_locked(&self, id: &str) -> bool {
        self.slide(id)
            .is_some_and(|(span, _)| span.locked.is_some())
    }

    /// The deck in `file`, whose source this was parsed from.
    pub fn deck(&self, file: &Path) -> Deck {
        let slides = self
            .slides
            .iter()
            .zip(&self.contents)
            .enumerate()
            .map(|(index, (span, (hash, content)))| Slide {
                // A slide the agent has not given an id yet is addressed by position until
                // the turn ends and `normalize` assigns one.
                id: span.id.clone().unwrap_or_else(|| format!("#{}", index + 1)),
                hash: hash.clone(),
                hidden: span.hidden.is_some(),
                locked: span.locked.is_some(),
                moved: content.moved,
                pasted: content.pasted.clone(),
                narration: content.narration.clone(),
                notes: content.notes.clone(),
                time: span
                    .time
                    .as_ref()
                    .and_then(|(_, value)| html::parse_time(value))
                    .unwrap_or(0),
                duration: span
                    .duration
                    .as_ref()
                    .and_then(|(_, value)| html::parse_duration(value)),
                narration_start: span
                    .narration_start
                    .as_ref()
                    .and_then(|(_, value)| html::parse_narration_start(value)),
            })
            .collect();
        let path = file.to_string_lossy().into_owned();
        Deck {
            id: path.clone(),
            title: self.title.clone().unwrap_or_else(|| fallback_title(file)),
            path,
            shell_hash: self.shell_hash.clone(),
            review: self.review.clone(),
            comments: self.comments.clone(),
            template: self.metas.template.clone(),
            size: self.metas.slide_size().into(),
            narration: narration::Settings::from_metas(&self.metas),
            instructions: self.metas.instructions.clone(),
            instructions_rev: self.instructions_rev.clone(),
            sections: self
                .sections
                .iter()
                .enumerate()
                .map(|(index, span)| Section {
                    index,
                    title: span.title.clone(),
                    before: span.before,
                })
                .collect(),
            slides,
        }
    }
}

/// Writes `updated` over the deck unless it is `source`, the text it has now, so the watcher
/// stays quiet when nothing changed.
fn write_if_changed(file: &Path, source: &str, updated: &str) -> Result<()> {
    if updated != source {
        write_html(file, updated)?;
    }
    Ok(())
}

/// The deck's name when its `<title>` is missing: the folder's name for a `deck.html`, else
/// the file's.
fn fallback_title(file: &Path) -> String {
    let name = match file.file_name().and_then(|n| n.to_str()) {
        Some(DECK_FILE) => folder(file).file_name(),
        _ => file.file_stem(),
    };
    name.map(|n| n.to_string_lossy().replace(['-', '_'], " "))
        .unwrap_or_default()
}

/// Keeps the deck consistent: unique slide ids and the current player runtime. Safe to call
/// repeatedly; only writes when something changed.
pub fn normalize(file: &Path) -> Result<()> {
    let source = deck_cache::source_of(file)?;
    let fixed = html::normalize_ids(&source).unwrap_or_else(|| source.to_string());
    let fixed = html::ensure_runtime(&fixed);
    let fixed = prune_review(&fixed).unwrap_or(fixed);
    write_if_changed(file, &source, &fixed)
}

/// `html` without review marks and comments of slides it no longer has; None when there are
/// none to drop.
fn prune_review(html: &str) -> Option<String> {
    let slides = html::find_slides(html);
    let ids = slides.iter().filter_map(|s| s.id.as_deref()).collect();
    let marks = review::prune(html, &ids);
    comments::prune(marks.as_deref().unwrap_or(html), &ids).or(marks)
}

/// A template a new deck takes its design from: its id and deck.html.
pub struct TemplateSource<'a> {
    pub id: &'a str,
    pub html: &'a str,
}

/// Creates `<root>/<slugged title>/deck.html` and opens it.
pub fn create(root: &Path, title: &str, template: Option<TemplateSource>) -> Result<Deck> {
    let title = title.trim();
    let title = if title.is_empty() {
        "Untitled deck"
    } else {
        title
    };
    let dir = unique_dir(root, &html::slugify(title));
    // Said with the folder: it is the user's own choice of place, and may not take a deck.
    fs::create_dir_all(&dir).map_err(|e| {
        Error::msg(format!(
            "Cannot create the deck in {}: {e}. Choose another location.",
            root.display()
        ))
    })?;
    let source = match template {
        Some(t) => templates::deck_shell(t.html, t.id, title),
        None => html::set_title(DECK_TEMPLATE, title),
    };
    let file = dir.join(DECK_FILE);
    write_html(&file, &source)?;
    open(&file, None, true)
}

/// Loads a deck, normalizing it first unless the agent may be mid-edit.
pub fn open(file: &Path, session: Option<&Path>, normalize_first: bool) -> Result<Deck> {
    if normalize_first {
        normalize(file)?;
        // No turn is running: a guard left behind (say, the app quit mid-turn) is stale.
        if let Some(session) = session {
            guard::drop_stale(session);
        }
    }
    load(file)
}

/// The deck as it is on disk now. The file is read and parsed again only when it changed
/// since it was last looked at (see [`crate::deck_cache`]).
pub fn load(file: &Path) -> Result<Deck> {
    Ok(deck_cache::get(file)?.parsed().deck(file))
}

type EditResult<T> = std::result::Result<T, String>;

/// Writes the deck's source as `f` changes it; returns the deck as written, and what else `f`
/// gave. `f` refuses the change with a message for the user. The file is read once at most
/// and written once, and what was written is not read back.
fn rewrite<T>(
    file: &Path,
    f: impl FnOnce(&Cached) -> EditResult<(String, T)>,
) -> Result<(Arc<Cached>, T)> {
    let current = deck_cache::get(file)?;
    let (updated, value) = f(&current).map_err(Error::Message)?;
    Ok((write_deck(file, &updated)?, value))
}

/// Writes the deck's source as `f` changes it; returns the deck as it is then.
fn edit(file: &Path, f: impl FnOnce(&str) -> EditResult<String>) -> Result<Deck> {
    Ok(edit_with(file, |s| Ok((f(s)?, ())))?.0)
}

/// Like [`edit`], also returning the value `f` gives alongside the new source.
fn edit_with<T>(file: &Path, f: impl FnOnce(&str) -> EditResult<(String, T)>) -> Result<(Deck, T)> {
    let (written, value) = rewrite(file, |deck| f(deck.source()))?;
    Ok((written.parsed().deck(file), value))
}

/// Stores `marks` (review marks or comments) in deck.html with `write`, dropping those of
/// slides that are gone. Leaves the file alone when nothing changed, so the watcher stays quiet.
fn save_marks<M>(file: &Path, marks: &M, write: fn(&str, &M) -> String) -> Result<()> {
    let source = deck_cache::source_of(file)?;
    let updated = write(&source, marks);
    let updated = prune_review(&updated).unwrap_or(updated);
    write_if_changed(file, &source, &updated)
}

/// Stores the user's review marks in deck.html (see [`save_marks`]).
pub fn save_review(file: &Path, review: &Review) -> Result<()> {
    save_marks(file, review, review::write)
}

/// Stores the user's comments in deck.html (see [`save_marks`]).
pub fn save_comments(file: &Path, comments: &Comments) -> Result<()> {
    save_marks(file, comments, comments::write)
}

pub fn rename(file: &Path, title: &str) -> Result<Deck> {
    let title = title.trim().to_string();
    edit(file, |s| Ok(html::set_title(s, &title)))
}

/// Keeps what the user asks of the agent for this deck in the deck file (see
/// [`html::INSTRUCTIONS_META`]); blank text removes it.
pub fn set_instructions(file: &Path, instructions: &str) -> Result<Deck> {
    let text = crate::settings::instructions(instructions)?;
    edit(file, |s| Ok(html::set_instructions(s, Some(&text))))
}

/// The instructions the deck `file` has for the agent, as they are in the file now; None for
/// a file without any or with too long ones, and for what is no deck file (a folder's chat).
pub fn instructions(file: &Path) -> Option<String> {
    if !file.is_file() {
        return None;
    }
    let deck = deck_cache::get(file).ok()?;
    let text = deck.parsed().metas.instructions.clone()?;
    // Longer than the app lets anyone write them (the lint says so): not sent with every message.
    (text.chars().count() <= crate::settings::MAX_INSTRUCTIONS).then_some(text)
}

/// What a change from the slide rail did. The deck's history takes it back (see
/// [`crate::history`]), so the source before and after it does not travel to the frontend.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RailEdit {
    pub deck: Deck,
    /// Ids of the slides it added.
    pub created: Vec<String>,
}

fn rail_edit(
    file: &Path,
    f: impl FnOnce(&str) -> EditResult<(String, Vec<String>)>,
) -> Result<RailEdit> {
    let (deck, created) = edit_with(file, f)?;
    Ok(RailEdit { deck, created })
}

pub fn reorder(file: &Path, slides: Vec<String>) -> Result<RailEdit> {
    rail_edit(file, |s| Ok((html::reorder(s, &slides)?, Vec::new())))
}

pub fn add_blank(file: &Path, after: Option<String>) -> Result<(Deck, String)> {
    edit_with(file, |s| {
        html::insert(s, after.as_deref(), BLANK_SLIDE, "slide")
    })
}

/// Gives a deck without slides the template's design (styles, fonts), keeping its title.
/// `instructions_of` gives the instructions of the template with an id, if it has any: those
/// the deck took from the template it followed so far are not its own.
pub fn apply_template(
    file: &Path,
    template: TemplateSource,
    instructions_of: impl Fn(&str) -> Option<String>,
) -> Result<Deck> {
    edit(file, |s| {
        if !html::find_slides(s).is_empty() {
            return Err("Only a deck without slides takes a template's styles directly.".into());
        }
        let title = html::title(s).unwrap_or_else(|| fallback_title(file));
        let shell = templates::deck_shell(template.html, template.id, &title);
        // A size the user picked for the deck wins over the template's.
        let shell = match html::app_meta_content(s, SIZE_META) {
            Some(_) => html::ensure_runtime(&html::set_slide_size(&shell, html::slide_size(s))),
            None => shell,
        };
        // So do instructions the deck has of its own; without any, the template's come along,
        // in place of those of the template it followed before.
        let inherited =
            html::app_meta_content(s, html::TEMPLATE_META).and_then(|id| instructions_of(&id));
        Ok(match html::instructions(s) {
            Some(own) if Some(&own) != inherited.as_ref() => {
                html::set_instructions(&shell, Some(&own))
            }
            _ => shell,
        })
    })
}

/// Inserts a copy of the template's slide `slide` after `after` (or at the end). A slide that
/// was pasted into the template's deck with another deck's styles (see [`paste_slides`])
/// brings the block it is styled by, as the template has it, unless the deck has it or the
/// block holds styles for more than its slides.
pub fn add_template_slide(
    file: &Path,
    after: Option<String>,
    template: &str,
    slide: &str,
) -> Result<(Deck, String)> {
    edit_with(file, |s| {
        let (out, id) = html::copy_slide(s, after.as_deref(), template, slide)?;
        let class = html::pasted_class(html::slide_markup(template, slide)?);
        // A template is a deck from somewhere: its block is taken when it is for its slides
        // alone (see [`pasted_styles::is_scoped`]).
        let scoped = |class: &str| {
            html::pasted_block(template, class)
                .is_some_and(|block| pasted_styles::is_scoped(&template[block.css], class))
        };
        Ok(match class {
            Some(class) if scoped(&class) => (with_pasted_block_of(out, template, &class), id),
            _ => (out, id),
        })
    })
}

/// What a paste of slides did (see [`paste_slides`]). The deck's history takes it back.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PastedSlides {
    pub deck: Deck,
    /// Ids of the slides it added.
    pub created: Vec<String>,
    /// The class of the block of pasted styles the slides are styled by (see [`Slide::pasted`]),
    /// when they came from another deck and its styles came along; None when they take this
    /// deck's styles as they are.
    pub styles: Option<String>,
    /// The slide size of the deck they came from, as its meta names it (`1920x1080`), when
    /// this deck's canvas is another: they were laid out for that one.
    pub source_size: Option<String>,
}

/// The styles a paste scopes to the slides it brings (see [`paste_slides`]): how the slides
/// are fitted to the block that holds them (see [`pasted_styles::adopt`]).
struct ScopedStyles {
    /// What names the stylesheet (see [`pasted_styles::hash`]).
    hash: String,
    /// The class of its block.
    class: String,
    renaming: bool,
    keyframes: Vec<String>,
}

impl ScopedStyles {
    /// `styles`, another deck's, as the deck `html` takes them for slides pasted into it: the
    /// deck with their block, unless it has that from an earlier paste, and how the slides
    /// are fitted to it. `brought` brings the assets of what it is given. None when the block
    /// cannot be written, so that no slide is fitted to one that is not there.
    fn of(
        styles: &str,
        html: &str,
        brought: impl Fn(&str) -> std::result::Result<String, String>,
    ) -> std::result::Result<Option<(String, Self)>, String> {
        let hash = pasted_styles::hash(styles);
        let class = pasted_styles::scope_class(&hash);
        let with_block = match html::pasted_block(html, &class) {
            Some(_) => html.to_string(),
            None => {
                let css = pasted_styles::scope(styles, &hash, &TargetFacts::of_deck(html));
                // What scoping gives is scoped; nothing else is written, whatever came in.
                if !pasted_styles::is_scoped(&css, &class) {
                    return Ok(None);
                }
                match html::insert_pasted_block(html, &class, &brought(&css)?) {
                    Some(with_block) => with_block,
                    None => return Ok(None),
                }
            }
        };
        let scoped = Self {
            class,
            renaming: pasted_styles::renames_classes(styles),
            keyframes: pasted_styles::keyframes(styles),
            hash,
        };
        Ok(Some((with_block, scoped)))
    }
}

/// `css` without the names of the `assets/…` files it shows.
fn without_asset_names(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut at = 0;
    for (range, _) in html::asset_refs(css) {
        out.push_str(&css[at..range.start]);
        at = range.end;
    }
    out.push_str(&css[at..]);
    out
}

/// Whether `styles`, the own styles of the deck `from`, and `own`, those of the deck `file`,
/// are one design: the same but for white space, or the same but for that, for where their
/// `@import` rules stand and for the names of the `assets/…` files they show, when those
/// files hold the same. A deck that took a design whole has it so: written as one stylesheet
/// (see [`html::replace_own_styles`]), its assets under the names they were brought by (see
/// [`bring_assets`]). Slides going between such a deck and the one its design is from need
/// no styles, either way. Nothing is copied for the asking.
fn same_design(styles: &str, from: Option<&Path>, own: &str, file: &Path) -> bool {
    if pasted_styles::same_styles(styles, own) {
        return true;
    }
    // Without the deck the styles are from, there are no files to compare.
    let Some(from) = from else {
        return false;
    };
    let (taken, own) = (html::imports_first(styles), html::imports_first(own));
    if !pasted_styles::same_styles(&without_asset_names(&taken), &without_asset_names(&own)) {
        return false;
    }
    let file_of = |deck: &Path, rel: &str| {
        let dir = if deck.is_dir() { deck } else { folder(deck) };
        resolve_in_deck(dir, rel)
            .ok()
            .and_then(|path| fs::read(path).ok())
    };
    let (theirs, ours) = (html::asset_refs(&taken), html::asset_refs(&own));
    theirs.len() == ours.len()
        && theirs.iter().zip(&ours).all(|((_, theirs), (_, ours))| {
            match (file_of(from, theirs), file_of(file, ours)) {
                (Some(theirs), Some(ours)) => theirs == ours,
                // A file neither deck has is named as it was: it is not brought.
                (None, None) => theirs == ours,
                _ => false,
            }
        })
}

/// Whether `css` would end the `<style>` element it is written into. A clipboard may hold
/// anything; such styles are not brought.
fn ends_style(css: &str) -> bool {
    html::find_ci(css, 0, "</style").is_some()
}

/// Inserts the slides `copied` from a deck (this one or another) after `after`, one after the
/// other, all in one write. Their assets come along into this deck's `assets/` (see
/// [`crate::assets::bring_assets`]).
///
/// Slides from another deck file bring that deck's styles (see [`CopiedSlides::styles`]), to
/// look here as they did there:
/// - a deck without slides takes them whole, in place of its own: it becomes a deck of that
///   design (and names its template), keeping its title, slide size and instructions;
/// - a deck of the same design needs none of them (see [`same_design`]): one whose own
///   styles are the same but for white space, or one that took them whole before;
/// - any other deck gets them as a block of pasted styles, scoped to a class the pasted slides
///   are given (see [`crate::pasted_styles`]). One block serves every paste from that deck.
///
/// Slides that carry such a class already (they were pasted into the deck they are copied
/// from) are left as they are, and need none of that deck's styles. The block they are styled
/// by comes along as it is (see [`CopiedSlides::blocks`]) unless this deck has it: also within
/// one deck, where cutting the last of them took the block out. From another deck it comes
/// with the fonts it left to that deck's own styles (see [`pasted_styles::completed`]).
///
/// A clipboard may hold anything. Styles that would end their `<style>` element, or are
/// nested deeper than they are read (see [`pasted_styles::too_deep`]), are not brought, and
/// a block is written only when all of it is scoped to its class (see
/// [`pasted_styles::is_scoped`]); the slides go in without, and the lint says what a slide
/// that names a block is missing.
pub fn paste_slides(
    file: &Path,
    after: Option<String>,
    copied: &CopiedSlides,
) -> Result<PastedSlides> {
    if copied.slides.is_empty() {
        return Err(Error::msg("The clipboard holds no slide."));
    }
    let from = copied.deck.as_deref();
    // Two decks in one folder share their assets, but each has its own styles. A deck that is
    // gone is not this one.
    let other = !from.is_some_and(|from| canonical_file(from) == canonical_file(file));
    let slides = copied
        .slides
        .iter()
        .map(|markup| match from {
            Some(from) => bring_assets(markup, from, file),
            None => Ok(markup.clone()),
        })
        .collect::<Result<Vec<_>>>()?;
    // What `css` of the other deck becomes here: its fonts and pictures come along.
    let brought = |css: &str| match from {
        Some(from) if other => bring_assets(css, from, file).map_err(|e| e.to_string()),
        _ => Ok(css.to_string()),
    };
    // The other deck's own styles.
    let source_styles = copied.styles.as_deref().filter(|styles| {
        other
            && !styles.trim().is_empty()
            && !ends_style(styles)
            && !pasted_styles::too_deep(styles)
    });
    // They are for the slides that no block styles: one that only passed through that deck
    // has its own.
    let needs_styles = slides.iter().any(|m| html::pasted_class(m).is_none());
    let styles = source_styles.filter(|_| needs_styles);
    let (deck, (created, class, source_size)) = edit_with(file, |s| {
        let whole = styles.filter(|_| html::find_slides(s).is_empty());
        let mut out = s.to_string();
        let mut scoped = None;
        if let Some(styles) = styles.filter(|_| whole.is_none()) {
            let same = same_design(styles, from, &pasted_styles::own_styles(s), file);
            if !same {
                if let Some((with_block, fitted)) = ScopedStyles::of(styles, s, brought)? {
                    out = with_block;
                    scoped = Some(fitted);
                }
            }
        }

        let mut after = after;
        let mut created = Vec::with_capacity(slides.len());
        // The class of pasted styles each pasted slide carries.
        let mut classes = Vec::new();
        for markup in &slides {
            let markup = match (&scoped, html::pasted_class(markup)) {
                (_, Some(class)) => {
                    classes.push(class);
                    markup.clone()
                }
                (Some(scoped), None) => {
                    classes.push(scoped.class.clone());
                    pasted_styles::adopt(markup, &scoped.hash, scoped.renaming, &scoped.keyframes)
                }
                (None, None) => markup.clone(),
            };
            let (next, id) = html::paste_slide(&out, after.as_deref(), &markup)?;
            out = next;
            after = Some(id.clone());
            created.push(id);
        }

        if let Some(styles) = whole {
            if let Some(styled) = html::replace_own_styles(&out, &brought(styles)?) {
                let template = copied.template.as_deref();
                out = html::set_template(&styled, template.filter(|id| templates::is_valid_id(id)));
            }
        }
        // The blocks the slides were styled by where they were copied, as they were there.
        for (class, css) in &copied.blocks {
            let missing = classes.contains(class) && html::pasted_block(&out, class).is_none();
            if !missing || !pasted_styles::is_scoped(css, class) {
                continue;
            }
            let css = css.trim_end().trim_start_matches(['\n', '\r']);
            // What the block left to the deck it was made for is in that deck's own styles.
            let completed = source_styles
                .map(|styles| pasted_styles::completed(css, styles, &TargetFacts::of_deck(&out)))
                .filter(|completed| pasted_styles::is_scoped(completed, class));
            let css = brought(completed.as_deref().unwrap_or(css))?;
            if let Some(with_block) = html::insert_pasted_block(&out, class, &css) {
                out = with_block;
            }
        }

        let class = classes
            .into_iter()
            .find(|class| other && html::pasted_block(&out, class).is_some());
        let source_size = copied
            .size
            .as_deref()
            .filter(|_| other)
            .and_then(SlideSize::parse)
            .filter(|size| size.pixels() != html::slide_size(s).pixels())
            .map(|size| size.to_string());
        Ok((out, (created, class, source_size)))
    })?;
    Ok(PastedSlides {
        deck,
        created,
        styles: class,
        source_size,
    })
}

/// Gives `slides` that were pasted with another deck's styles (see [`paste_slides`]) this
/// deck's own, all in one write: each is taken off the block of pasted styles it carries the
/// class of (see [`pasted_styles::release`]), and a block that styles no slide any more goes.
/// Locked slides, and slides of the deck's own style, are left as they are.
pub fn release_pasted_slides(file: &Path, slides: &[String]) -> Result<RailEdit> {
    rail_edit(file, |s| {
        let spans = html::find_slides(s);
        let mut picked = Vec::with_capacity(slides.len());
        for slide in slides {
            let span = spans.iter().find(|s| s.id.as_deref() == Some(slide));
            picked.push(span.ok_or_else(|| format!("Slide not found: {slide}"))?);
        }
        // From the last one back, so the places of those before it stay.
        picked.sort_by_key(|span| std::cmp::Reverse(span.range.start));
        picked.dedup_by_key(|span| span.range.start);
        let mut out = s.to_string();
        for span in picked.into_iter().filter(|span| span.locked.is_none()) {
            let markup = &s[span.range.clone()];
            let class = html::pasted_class(markup);
            if let Some(hash) = class.as_deref().and_then(pasted_styles::hash_of) {
                out.replace_range(span.range.clone(), &pasted_styles::release(markup, hash));
            }
        }
        Ok((prune_pasted(out), Vec::new()))
    })
}

/// `html` with the block of pasted styles for `class` as `source` has it (an earlier version
/// of the deck, a template), when `html` has none and `source` has one.
fn with_pasted_block_of(html: String, source: &str, class: &str) -> String {
    let block = html::pasted_block(source, class);
    let css = block.map(|block| &source[block.css]);
    // None when the deck has the block.
    css.and_then(|css| html::insert_pasted_block(&html, class, css))
        .unwrap_or(html)
}

/// `html` without the blocks of pasted styles whose class none of its slides carries any more
/// (see [`html::prune_pasted_blocks`]): what removing slides leaves behind. The app takes out
/// what it put in, in the same write, so undoing that brings the block back with the slide.
fn prune_pasted(html: String) -> String {
    if html::pasted_blocks(&html).is_empty() {
        return html;
    }
    html::prune_pasted_blocks(&html)
}

/// Puts a copy of each of `slides` right after it, all in one write.
pub fn duplicate_slides(file: &Path, slides: &[String]) -> Result<RailEdit> {
    rail_edit(file, |s| {
        let mut created = Vec::with_capacity(slides.len());
        let out = html::edit_slides(s, slides.iter().map(String::as_str), |_, slide| {
            created.push(slide.duplicate()?);
            Ok(())
        })?;
        Ok((out, created))
    })
}

/// Hides or shows `slides`, all in one write.
pub fn set_slides_hidden(
    file: &Path,
    session: Option<&Path>,
    slides: &[String],
    hidden: bool,
) -> Result<RailEdit> {
    let done = rail_edit(file, |s| {
        let ids = slides.iter().map(String::as_str);
        let out = html::edit_slides(s, ids, |_, slide| slide.set_hidden(hidden))?;
        Ok((out, Vec::new()))
    })?;
    for slide in slides {
        refresh_guard(file, session, slide)?;
    }
    Ok(done)
}

/// Sets what is said over a slide (see [`html::set_narration`]); empty `text` removes it.
/// A locked slide keeps its narration too.
pub fn set_slide_narration(file: &Path, slide: &str, text: &str) -> Result<Deck> {
    edit(file, |s| {
        ensure_unlocked(s, slide)?;
        html::set_narration(s, slide, text)
    })
}

/// Adds `text` to what is said over a slide (see [`html::append_narration`]). A locked slide
/// keeps its narration.
pub fn append_slide_narration(
    file: &Path,
    slide: &str,
    text: &str,
    paragraph: bool,
) -> Result<Deck> {
    edit(file, |s| {
        ensure_unlocked(s, slide)?;
        html::append_narration(s, slide, text, paragraph)
    })
}

/// Whether the slide is locked.
pub fn slide_locked(file: &Path, slide: &str) -> Result<bool> {
    Ok(deck_cache::get(file)?.parsed().is_locked(slide))
}

/// Sets a slide's speaker notes (see [`html::set_notes`]); empty `text` removes them. A locked
/// slide keeps its notes too.
pub fn set_slide_notes(file: &Path, slide: &str, text: &str) -> Result<Deck> {
    edit(file, |s| {
        ensure_unlocked(s, slide)?;
        html::set_notes(s, slide, text)
    })
}

/// Sets the seconds the presenter expects to spend on a slide (see [`html::set_time`]); 0 removes
/// them. A locked slide keeps its time too.
pub fn set_slide_time(file: &Path, slide: &str, seconds: u32) -> Result<Deck> {
    edit(file, |s| {
        ensure_unlocked(s, slide)?;
        html::set_time(s, slide, seconds)
    })
}

/// Sets the timing of slides on the narration timeline, all in one write: resetting it changes
/// every slide. Locked slides keep theirs.
pub fn set_slide_timing(file: &Path, timing: &[SlideTiming]) -> Result<RailEdit> {
    rail_edit(file, |s| {
        let ids = timing.iter().map(|t| t.slide.as_str());
        let out = html::edit_slides(s, ids, |index, slide| {
            let t = &timing[index];
            if slide.is_locked() {
                return Err(locked_message(&t.slide));
            }
            slide.set_duration(t.duration)?;
            slide.set_narration_start(t.narration_start)
        })?;
        Ok((out, Vec::new()))
    })
}

/// Gives every slide the canvas `size` and refreshes the player runtime to match. The slides'
/// content stays as it is; the agent lays it out again for the new size.
pub fn set_slide_size(file: &Path, size: SlideSize) -> Result<Deck> {
    size.check().map_err(Error::Message)?;
    edit(file, |s| {
        Ok(html::ensure_runtime(&html::set_slide_size(s, size)))
    })
}

/// Sets the voice the deck's narration is said in: one its provider has (see
/// [`narration::Provider::accepts_voice`]).
pub fn set_narration_voice(file: &Path, voice: &str) -> Result<Deck> {
    edit(file, |s| {
        if !narration::provider_of(s).accepts_voice(voice) {
            return Err(format!("unknown narration voice: {voice}"));
        }
        Ok(html::set_narration_voice(s, voice))
    })
}

/// Sets who says the deck's narration (one of [`narration::cloud::PROVIDERS`]); the default
/// provider has no meta. A voice the new provider does not have becomes its default.
pub fn set_narration_provider(file: &Path, provider: &str) -> Result<Deck> {
    let provider = narration::Provider::named(provider)?;
    edit(file, |s| {
        let named = (provider != narration::DEFAULT_PROVIDER).then(|| provider.id());
        let mut out = html::set_narration_provider(s, named);
        let voice = html::narration_voice(&out);
        if voice.is_some_and(|v| !provider.accepts_voice(&v)) {
            out = html::set_narration_voice(&out, provider.default_voice());
        }
        Ok(out)
    })
}

/// Sets the language the deck's narration is in (one of [`narration::LANGUAGES`]).
pub fn set_narration_language(file: &Path, language: &str) -> Result<Deck> {
    if narration::language(language).is_none() {
        return Err(Error::msg(format!(
            "unknown narration language: {language}"
        )));
    }
    edit(file, |s| Ok(html::set_narration_language(s, language)))
}

/// Locks or unlocks a slide. Neither the user nor the agent can change a locked slide.
pub fn set_slide_locked(
    file: &Path,
    session: Option<&Path>,
    slide: &str,
    locked: bool,
) -> Result<Deck> {
    set_slides_locked(file, session, &[slide.to_string()], locked)
}

/// Locks or unlocks `slides`, all in one write. Each slide's guard is refreshed as
/// [`set_slide_locked`] does.
pub fn set_slides_locked(
    file: &Path,
    session: Option<&Path>,
    slides: &[String],
    locked: bool,
) -> Result<Deck> {
    let deck = edit(file, |s| {
        let ids = slides.iter().map(String::as_str);
        html::edit_slides(s, ids, |_, slide| slide.set_locked(locked))
    })?;
    for slide in slides {
        refresh_guard(file, session, slide)?;
    }
    Ok(deck)
}

fn locked_message(slide: &str) -> String {
    format!("The slide `{slide}` is locked; unlock it to change it.")
}

fn ensure_unlocked(source: &str, slide: &str) -> std::result::Result<(), String> {
    if html::is_locked(source, slide) {
        return Err(locked_message(slide));
    }
    Ok(())
}

pub fn add_section(file: &Path, before: Option<String>, title: &str) -> Result<Deck> {
    edit(file, |s| html::add_section(s, before.as_deref(), title))
}

pub fn rename_section(file: &Path, index: usize, title: &str) -> Result<Deck> {
    edit(file, |s| html::rename_section(s, index, title))
}

pub fn delete_section(file: &Path, index: usize) -> Result<Deck> {
    edit(file, |s| html::delete_section(s, index))
}

/// Deletes `slides` along with their review marks and comments, and with the blocks of pasted
/// styles only they were styled by (see [`paste_slides`]), all in one write; none if any is
/// locked.
pub fn delete_slides(file: &Path, slides: &[String]) -> Result<RailEdit> {
    let (written, ()) = rewrite(file, |deck| {
        if let Some(locked) = slides.iter().find(|s| deck.parsed().is_locked(s)) {
            return Err(locked_message(locked));
        }
        let ids = slides.iter().map(String::as_str);
        let out = html::edit_slides(deck.source(), ids, |_, slide| slide.delete())?;
        Ok((prune_pasted(prune_review(&out).unwrap_or(out)), ()))
    })?;
    Ok(RailEdit {
        deck: written.parsed().deck(file),
        created: Vec::new(),
    })
}

/// Writes `source` over the deck, as a change that can be undone. Locked `slides` refuse it, and
/// review marks and comments of slides that went with it are dropped. So are the blocks of
/// pasted styles (see [`paste_slides`]) no slide carries the class of when the change is to
/// `slide`: taking back the paste of a slide takes back the styles it brought. A change to
/// the deck's styles, or to the whole deck, is written as it is given.
pub fn restore(file: &Path, slide: Option<&str>, source: String) -> Result<RailEdit> {
    let (written, ()) = rewrite(file, |deck| {
        if let Some(slide) = slide.filter(|slide| deck.parsed().is_locked(slide)) {
            return Err(locked_message(slide));
        }
        let source = prune_review(&source).unwrap_or(source);
        Ok((
            match slide {
                Some(_) => prune_pasted(source),
                None => source,
            },
            (),
        ))
    })?;
    Ok(RailEdit {
        deck: written.parsed().deck(file),
        created: Vec::new(),
    })
}

/// One slide's markup as it is in the deck file, with the hash a save of it must name as its base.
#[derive(Debug, Serialize)]
pub struct SlideSource {
    pub markup: String,
    pub hash: String,
}

/// Slide `slide`'s markup and hash, read from the file: what an edit made outside the stage's
/// preview (such as the SVG editor's) starts from.
pub fn slide_source(file: &Path, slide: &str) -> Result<SlideSource> {
    let deck = deck_cache::get(file)?;
    let (span, hash) = deck
        .parsed()
        .slide(slide)
        .ok_or_else(|| Error::msg(format!("Slide not found: {slide}")))?;
    Ok(SlideSource {
        markup: deck.source()[span.range.clone()].to_string(),
        hash: hash.to_string(),
    })
}

/// Replaces one slide with markup edited on the stage. `base` is the slide's hash the edit
/// started from; the save is refused when the slide has changed since. Returns the slide's
/// previous markup, so the edit can be undone by saving it back.
///
/// The deck is read once (not at all when it is the one last looked at), written once, and
/// the deck returned comes from the text just written.
pub fn update_slide(file: &Path, slide: &str, markup: &str, base: &str) -> Result<(Deck, String)> {
    let (written, previous) = rewrite(file, |deck| {
        let (span, current) = deck
            .parsed()
            .slide(slide)
            .ok_or_else(|| format!("Slide not found: {slide}"))?;
        if span.locked.is_some() {
            return Err(locked_message(slide));
        }
        if current != base {
            return Err(
                "The slide changed while you were editing it; your last change was not saved."
                    .into(),
            );
        }
        html::replace_slide_at(deck.source(), span, markup)
    })?;
    Ok((written.parsed().deck(file), previous))
}

/// Puts `slides` back as they are in `version`, an earlier version of the deck, all in one
/// write. Slides it does not have, or the deck no longer has, are left alone; none if any of
/// them is locked.
///
/// A slide that was styled by a block of pasted styles then (see [`paste_slides`]) and took
/// the deck's own style since gets its block back as `version` has it, when the deck gave it
/// up; a block whose last slide is put back without its class goes.
pub fn restore_slides(file: &Path, version: &str, slides: &[String]) -> Result<Deck> {
    let old = html::find_slides(version);
    edit(file, |source| {
        let mut out = source.to_string();
        // The classes of pasted styles the slides put back carry.
        let mut classes = Vec::new();
        for slide in slides {
            let Some(span) = old.iter().find(|s| s.id.as_deref() == Some(slide.as_str())) else {
                continue;
            };
            if !html::find_slides(&out)
                .iter()
                .any(|s| s.id.as_deref() == Some(slide.as_str()))
            {
                continue;
            }
            ensure_unlocked(&out, slide)?;
            let markup = &version[span.range.clone()];
            out = html::replace_slide(&out, slide, markup)?.0;
            classes.extend(html::pasted_class(markup));
        }
        for class in classes {
            out = with_pasted_block_of(out, version, &class);
        }
        Ok(prune_pasted(out))
    })
}

/// What [`replace_text`] did. The deck's history takes it back (see [`crate::history`]).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplacedText {
    pub deck: Deck,
    /// How many matches were replaced.
    pub count: usize,
    /// The slides that changed.
    pub slides: Vec<String>,
    /// Locked slides with matches, left as they were.
    pub skipped: Vec<String>,
}

/// Where `query` is found on the deck's slides (see [`find::find_in`]).
pub fn find_text(file: &Path, query: &str, options: find::Options) -> Result<Vec<find::Match>> {
    let deck = deck_cache::get(file)?;
    Ok(find::find_in(deck.source(), deck.slides(), query, options))
}

/// Replaces `query` with `replacement` in the text of the deck's slides (or of `only`); locked
/// slides are left alone. The file is only written when something changed.
pub fn replace_text(
    file: &Path,
    query: &str,
    replacement: &str,
    options: find::Options,
    only: Option<&[String]>,
) -> Result<ReplacedText> {
    let current = deck_cache::get(file)?;
    let replaced = find::replace(current.source(), query, replacement, options, only);
    write_replaced(file, current, replaced)
}

/// Replaces one match of `query` with `replacement`: the `nth` on slide `slide` (see
/// [`find::replace_nth`]). The file is only written when something changed.
pub fn replace_match(
    file: &Path,
    query: &str,
    replacement: &str,
    options: find::Options,
    slide: &str,
    nth: usize,
) -> Result<ReplacedText> {
    let current = deck_cache::get(file)?;
    let replaced = find::replace_nth(current.source(), query, replacement, options, slide, nth);
    write_replaced(file, current, replaced)
}

/// Writes what a replace made of the deck (`current` before it), if it changed anything.
fn write_replaced(
    file: &Path,
    current: Arc<Cached>,
    replaced: find::Replaced,
) -> Result<ReplacedText> {
    let now = if replaced.count > 0 {
        write_deck(file, &replaced.html)?
    } else {
        current
    };
    Ok(ReplacedText {
        deck: now.parsed().deck(file),
        count: replaced.count,
        slides: replaced.slides,
        skipped: replaced.skipped,
    })
}

/// Replaces deck.html with hand-edited source. `base` is the text the edit started from;
/// when given and the file has changed since (say, the agent wrote to it), the save is
/// refused so neither side's work is silently lost.
pub fn save_source(
    file: &Path,
    source: &str,
    base: Option<&str>,
    normalize_after: bool,
) -> Result<Deck> {
    let current = deck_cache::source_of(file)?;
    if let Some(base) = base {
        if !same_text(&current, base) {
            return Err(Error::msg(
                "deck.html changed on disk since you started editing",
            ));
        }
    }
    let changed = html::changed_locked(
        &source.replace("\r\n", "\n"),
        &html::locked_slides(&current.replace("\r\n", "\n")),
    );
    if !changed.is_empty() {
        return Err(Error::msg(format!(
            "Locked slides cannot be changed: {}. Unlock them in the slide rail first.",
            changed.join(", ")
        )));
    }
    write_html(file, source)?;
    if normalize_after {
        normalize(file)?;
    }
    load(file)
}

/// Equal up to line endings (the editor normalizes them to `\n`).
fn same_text(a: &str, b: &str) -> bool {
    a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

/// Writes a standalone copy of the whole deck to `dest`, as it is, with attached assets
/// embedded as data URIs and the player runtime current. An export of some of the slides, or
/// without the notes, is made from an export's snapshot (see [`crate::export_snapshot`]), as
/// this one is.
pub fn export(file: &Path, dest: &Path) -> Result<()> {
    use crate::export_snapshot::{Pick, Snapshot};
    let part = crate::export_job::PartFile::new(dest);
    fs::write(
        part.path(),
        Snapshot::take(file, Pick::Whole)?.standalone(true),
    )?;
    part.commit()
}

/// Lints the deck file; asset references are checked against the files next to it, and during
/// an agent turn, locked slides against how they were when it started.
///
/// The deck comes from the deck cache: one that was just loaded or saved is not read or
/// scanned for its slides again.
pub fn lint(file: &Path, session: Option<&Path>) -> Result<Vec<lint::Issue>> {
    let cached = deck_cache::get(file)?;
    let (source, parsed) = (cached.source(), cached.parsed());
    let asset_exists = |rel: &str| {
        let rel = percent_encoding::percent_decode_str(rel).decode_utf8_lossy();
        resolve_in_deck(folder(file), &rel).is_ok_and(|path| path.is_file())
    };
    let mut issues = lint::lint_parsed(
        source,
        &parsed.slides,
        &parsed.sections,
        asset_exists,
        &read_guard(file, session),
    );
    let deck = parsed.deck(file);
    let slides = narration::timeline::layout(file, &deck, &narration::timeline::DEFAULTS);
    let overlaps = narration::timeline::overlaps(&slides);
    if !overlaps.is_empty() {
        issues.extend(lint::narration_overlaps(source, &parsed.slides, &overlaps));
        issues.sort_by_key(|i| (i.line, i.severity));
    }
    Ok(issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::guard_locked;
    use crate::test_support::TempDir;
    use std::time::SystemTime;

    #[test]
    fn resolve_rejects_escapes() {
        let dir = Path::new("/tmp/deck");
        assert!(resolve_in_deck(dir, "../secret").is_err());
        assert!(resolve_in_deck(dir, "/etc/passwd").is_err());
        assert!(resolve_in_deck(dir, "assets/../../x").is_err());
        assert!(resolve_in_deck(dir, "assets/photo.png").is_ok());
    }

    #[test]
    fn pastes_a_slide_from_another_deck_with_its_assets() {
        let lib = TempLib::new();
        let from = lib.add("from", ORIGINAL).join(DECK_FILE);
        let to = lib.add("to", ORIGINAL).join(DECK_FILE);
        fs::create_dir_all(folder(&from).join("assets")).unwrap();
        fs::write(folder(&from).join("assets/Photo.PNG"), b"photo").unwrap();
        let markup = r#"<section class="slide" id="a"><img src="assets/Photo.PNG"></section>"#;
        let pasted = paste_slides(&to, Some("a".into()), &clip(Some(&from), &[markup])).unwrap();
        assert_eq!(pasted.created, ["a-2"]);
        assert_eq!(slide_ids(&pasted.deck), ["a", "a-2"]);
        // Slides copied before styles came along, or from a deck without any, bring none.
        assert_eq!((pasted.styles, pasted.source_size), (None, None));
        let html = read_html(&to).unwrap();
        assert!(html.contains(r#"<section class="slide" id="a-2"><img src="assets/photo.png">"#));
        assert!(folder(&to).join("assets/photo.png").is_file());
        assert!(paste_slides(&to, None, &clip(None, &["<p>x</p>"])).is_err());
        assert!(paste_slides(&to, None, &clip(None, &[])).is_err());
    }

    #[test]
    fn pastes_several_slides_one_after_the_other_in_one_write() {
        let deck = TempDeck::new(THREE);
        let copied = clip(
            None,
            &[
                r#"<section class="slide" id="x">X</section>"#,
                r#"<section class="slide" id="a">A again</section>"#,
            ],
        );
        let pasted = paste_slides(&deck.file(), Some("a".into()), &copied).unwrap();
        assert_eq!(pasted.created, ["x", "a-2"]);
        assert_eq!(slide_ids(&pasted.deck), ["a", "x", "a-2", "b", "c"]);
        // Without a slide to go after, they go to the end, still in their order.
        let ended = paste_slides(&deck.file(), None, &copied).unwrap();
        assert_eq!(ended.created, ["x-2", "a-3"]);
        assert_eq!(
            slide_ids(&ended.deck),
            ["a", "x", "a-2", "b", "c", "x-2", "a-3"]
        );
        // A clip that is no slide pastes none of them.
        let before = deck.html();
        let broken = clip(None, &[copied.slides[0].as_str(), "<p>x</p>"]);
        assert!(paste_slides(&deck.file(), None, &broken).is_err());
        assert_eq!(deck.html(), before);
    }

    /// Slides as a clipboard from before styles came along holds them: their markup and the
    /// deck they are from.
    fn clip(from: Option<&Path>, slides: &[&str]) -> CopiedSlides {
        CopiedSlides {
            deck: from.map(Path::to_path_buf),
            slides: slides.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    /// The `slides` of the deck `file` as copying them puts them on the clipboard.
    fn copy(file: &Path, slides: &[&str]) -> CopiedSlides {
        let source = read_html(file).unwrap();
        let (html, _) = crate::clipboard::slides_clip(file, &source, &ids(slides)).unwrap();
        crate::clipboard::copied_slides(&html).unwrap()
    }

    /// A deck with `head` after its title and `slides` in it, with the player runtime.
    fn styled(title: &str, head: &str, slides: &str) -> String {
        html::ensure_runtime(&format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <title>{title}</title>\n{head}</head>\n<body>\n  <main class=\"deck\">\n{slides}  </main>\n</body>\n</html>\n"
        ))
    }

    const DARK_STYLE: &str = concat!(
        "  <style>\n",
        "    :root { --bg: #111; --ink: #eee; }\n",
        "    .slide { background: var(--bg); color: var(--ink); }\n",
        "    .slide .eyebrow { letter-spacing: 0.2em; }\n",
        "    .hero { background: url(assets/Photo.PNG); }\n",
        "    @keyframes rise { from { opacity: 0; } }\n",
        "    .slide.active .reveal { animation: rise 0.5s both; }\n",
        "  </style>\n",
    );
    const DARK_TITLE: &str = r#"<section class="slide layout-title" id="title"><p class="eyebrow reveal">Hi</p><div class="hero"></div></section>"#;
    const DARK_MORE: &str = r#"<section class="slide" id="more"><h1>More</h1></section>"#;
    const LIGHT_STYLE: &str = concat!(
        "  <style>\n",
        "    :root { --bg: #fff; --ink: #111; }\n",
        "    .slide { background: var(--bg); color: var(--ink); }\n",
        "    .slide .eyebrow { border: 4px solid; }\n",
        "  </style>\n",
    );
    const LIGHT_INTRO: &str =
        r#"<section class="slide" id="intro"><p class="eyebrow">Light</p></section>"#;

    impl TempLib {
        /// The deck `dark/deck.html`: a design of its own (it names the template `swiss`), two
        /// slides, and a picture its styles show.
        fn dark(&self) -> PathBuf {
            let head =
                format!("  <meta name=\"slopslide-template\" content=\"swiss\">\n{DARK_STYLE}");
            let slides = format!("    {DARK_TITLE}\n    {DARK_MORE}\n");
            let dir = self.add("dark", &styled("Dark", &head, &slides));
            fs::create_dir_all(dir.join("assets")).unwrap();
            fs::write(dir.join("assets/Photo.PNG"), b"photo").unwrap();
            dir.join(DECK_FILE)
        }

        /// The deck `<name>/deck.html`: another design, one slide.
        fn light(&self, name: &str) -> PathBuf {
            let slides = format!("    {LIGHT_INTRO}\n");
            self.add(name, &styled("Light", LIGHT_STYLE, &slides))
                .join(DECK_FILE)
        }
    }

    /// The class the styles of the deck `file` are scoped to in the decks its slides are
    /// pasted into.
    fn scope_class_of(file: &Path) -> String {
        let styles = pasted_styles::own_styles(&read_html(file).unwrap());
        pasted_styles::scope_class(&pasted_styles::hash(&styles))
    }

    /// The blocks of pasted styles in the deck `file`: their classes and what they hold.
    fn blocks(file: &Path) -> Vec<(String, String)> {
        let html = read_html(file).unwrap();
        html::pasted_blocks(&html)
            .into_iter()
            .map(|block| (block.class, html[block.css].to_string()))
            .collect()
    }

    /// The class of pasted styles each slide of `deck` carries.
    fn pasted_classes(deck: &Deck) -> Vec<Option<&str>> {
        deck.slides.iter().map(|s| s.pasted.as_deref()).collect()
    }

    /// What the lint finds in the deck `file`, without the lines, which a block in `<head>`
    /// moves.
    fn findings(file: &Path) -> Vec<(&'static str, Option<String>, String)> {
        let issues = lint(file, None).unwrap();
        issues
            .into_iter()
            .map(|i| (i.rule, i.slide, i.message))
            .collect()
    }

    #[test]
    fn slides_pasted_into_another_deck_bring_its_styles_as_a_block() {
        let lib = TempLib::new();
        let (dark, light) = (lib.dark(), lib.light("light"));
        assert_eq!(findings(&light), []);
        let class = scope_class_of(&dark);
        let hash = pasted_styles::hash_of(&class).unwrap();

        let pasted = paste_slides(&light, Some("intro".into()), &copy(&dark, &["title"])).unwrap();
        assert_eq!(pasted.created, ["title"]);
        assert_eq!(pasted.styles.as_deref(), Some(class.as_str()));
        assert_eq!(pasted.source_size, None);
        assert_eq!(slide_ids(&pasted.deck), ["intro", "title"]);
        assert_eq!(pasted_classes(&pasted.deck), [None, Some(class.as_str())]);

        // The slide carries the block's class, and its own classes the name the block gives
        // them; the classes the app knows keep theirs.
        let html = read_html(&light).unwrap();
        let slide = format!(
            r#"<section class="slide {class} layout-title-{hash}" id="title"><p class="eyebrow-{hash} reveal">Hi</p><div class="hero-{hash}"></div></section>"#
        );
        assert_eq!(html::slide_markup(&html, "title").unwrap(), slide);
        // One block, the last thing in <head>, after the deck's own styles, which stay.
        let [(block, css)] = blocks(&light).try_into().unwrap();
        assert_eq!(block, class);
        let range = html::pasted_block(&html, &class).unwrap().range;
        assert!(html[..range.start].ends_with(&format!("{LIGHT_STYLE}  ")));
        assert!(html[range.end..].starts_with("\n</head>"));
        assert!(html.contains(&format!("    {LIGHT_INTRO}\n")));
        // The other deck's rules, for the pasted slides alone, under the names they have there.
        for rule in [
            format!(":where(.slide).{class} {{ --bg: #111; --ink: #eee; }}"),
            format!(".slide.{class} {{ background: var(--bg); color: var(--ink); }}"),
            format!(".slide.{class} .eyebrow-{hash} {{ letter-spacing: 0.2em; }}"),
            format!("@keyframes rise-{hash} {{ from {{ opacity: 0; }} }}"),
            format!(".slide.{class}.active .reveal {{ animation: rise-{hash} 0.5s both; }}"),
        ] {
            assert!(css.contains(&rule), "{rule}\n{css}");
        }
        // The picture the styles show came along with them.
        assert!(css.contains("url(assets/photo.png)"), "{css}");
        assert_eq!(
            fs::read(folder(&light).join("assets/photo.png")).unwrap(),
            b"photo"
        );
        // The lint has nothing to say about the block or the slide.
        assert_eq!(findings(&light), []);
    }

    #[test]
    fn pasting_twice_from_one_deck_shares_one_block() {
        let lib = TempLib::new();
        let (dark, light) = (lib.dark(), lib.light("light"));
        let class = scope_class_of(&dark);
        paste_slides(&light, None, &copy(&dark, &["title"])).unwrap();
        // The block is the agent's to mend; what it changed there stays.
        let mended = read_html(&light)
            .unwrap()
            .replace("letter-spacing: 0.2em", "letter-spacing: 0.3em");
        fs::write(&light, &mended).unwrap();
        let block = blocks(&light);
        assert!(block[0].1.contains("letter-spacing: 0.3em"));

        let again = paste_slides(&light, None, &copy(&dark, &["more", "title"])).unwrap();
        assert_eq!(again.created, ["more", "title-2"]);
        assert_eq!(again.styles.as_deref(), Some(class.as_str()));
        assert_eq!(
            pasted_classes(&again.deck),
            [None, Some(&*class), Some(&*class), Some(&*class)]
        );
        assert_eq!(blocks(&light), block);
        assert_eq!(findings(&light), []);
    }

    #[test]
    fn a_deck_without_slides_takes_the_styles_of_the_slides_pasted_into_it() {
        let lib = TempLib::new();
        let dark = lib.dark();
        let head = format!(
            "  <meta name=\"slopslide-size\" content=\"1080x1350\">\n  <meta name=\"slopslide-template\" content=\"editorial\">\n  <meta name=\"slopslide-instructions\" content=\"British spelling.\">\n{LIGHT_STYLE}  <style>.more {{ color: red; }}</style>\n"
        );
        let empty = lib.add("new", &styled("New", &head, "")).join(DECK_FILE);

        let pasted = paste_slides(&empty, None, &copy(&dark, &["title", "more"])).unwrap();
        assert_eq!(pasted.created, ["title", "more"]);
        // The deck is of the other deck's design now: no class, no block.
        assert_eq!(pasted.styles, None);
        assert_eq!(pasted_classes(&pasted.deck), [None, None]);
        let html = read_html(&empty).unwrap();
        assert_eq!(blocks(&empty), []);
        assert_eq!(html::slide_markup(&html, "title").unwrap(), DARK_TITLE);
        assert_eq!(html::slide_markup(&html, "more").unwrap(), DARK_MORE);
        // Its own styles gave way to the other deck's, in one <style>, with their picture.
        assert_eq!(html::own_style_elements(&html).len(), 1);
        assert!(html.contains(&DARK_STYLE.replace("assets/Photo.PNG", "assets/photo.png")));
        assert!(!html.contains(".more { color: red; }") && !html.contains("border: 4px solid"));
        assert!(folder(&empty).join("assets/photo.png").is_file());
        // It follows the other deck's template; its title, slide size and instructions stay,
        // and the slides were laid out for another size.
        assert_eq!(pasted.deck.template.as_deref(), Some("swiss"));
        assert_eq!(pasted.deck.title, "New");
        assert_eq!(pasted.deck.size.size.to_string(), "1080x1350");
        assert_eq!(
            pasted.deck.instructions.as_deref(),
            Some("British spelling.")
        );
        assert_eq!(pasted.source_size.as_deref(), Some("1920x1080"));
        assert_eq!(findings(&empty), []);

        // It is a deck of that design from here on: more slides of the other deck are slides
        // of its own, though its styles name the picture as it was brought (`photo.png`) and
        // the other deck's as it is there (`Photo.PNG`).
        let styles = html::own_style_elements(&html);
        let more = paste_slides(&empty, None, &copy(&dark, &["more", "title"])).unwrap();
        assert_eq!(more.created, ["more-2", "title-2"]);
        assert_eq!(more.styles, None);
        assert_eq!(pasted_classes(&more.deck), [None, None, None, None]);
        assert_eq!(blocks(&empty), []);
        let html = read_html(&empty).unwrap();
        assert_eq!(html::own_style_elements(&html), styles);
        assert_eq!(
            fs::read_dir(folder(&empty).join("assets")).unwrap().count(),
            1
        );
        // So are its slides in the other deck, on the way back.
        let back = paste_slides(&dark, None, &copy(&empty, &["more-2"])).unwrap();
        assert_eq!(back.created, ["more-2"]);
        assert_eq!(back.styles, None);
        assert_eq!(blocks(&dark), []);
        assert_eq!(
            fs::read_dir(folder(&dark).join("assets")).unwrap().count(),
            1
        );
        // Until the picture one of them shows is another: then the designs differ, and the
        // slides bring their own.
        fs::write(folder(&dark).join("assets/Photo.PNG"), b"repainted").unwrap();
        let differs = paste_slides(&empty, None, &copy(&dark, &["more"])).unwrap();
        assert_eq!(differs.styles, Some(scope_class_of(&dark)));
        let [(_, css)] = blocks(&empty).try_into().unwrap();
        assert!(css.contains("url(assets/photo-2.png)"), "{css}");

        // Slides of a deck that follows no template leave the deck following none.
        let other = lib.light("other");
        let bare = lib.add("bare", &styled("Bare", &head, "")).join(DECK_FILE);
        let pasted = paste_slides(&bare, None, &copy(&other, &["intro"])).unwrap();
        assert_eq!(pasted.deck.template, None);
        assert_eq!(pasted.styles, None);
        assert!(read_html(&bare).unwrap().contains(LIGHT_STYLE));
    }

    #[test]
    fn slides_going_between_decks_of_one_design_bring_no_styles() {
        let lib = TempLib::new();
        let dark = lib.dark();
        // The same styles, written with other white space.
        let style = DARK_STYLE.replace("\n    ", "\n").replace(" { ", " {\n  ");
        assert_ne!(style, DARK_STYLE);
        let slides = format!("    {LIGHT_INTRO}\n");
        let twin = lib.add("twin", &styled("Twin", &style, &slides));
        let twin = twin.join(DECK_FILE);
        let before = read_html(&twin).unwrap();

        let pasted = paste_slides(&twin, Some("intro".into()), &copy(&dark, &["title"])).unwrap();
        assert_eq!(pasted.created, ["title"]);
        assert_eq!((pasted.styles, pasted.source_size), (None, None));
        assert_eq!(pasted_classes(&pasted.deck), [None, None]);
        // Only the slide went in.
        let html = read_html(&twin).unwrap();
        assert_eq!(
            html,
            before.replace(LIGHT_INTRO, &format!("{LIGHT_INTRO}\n    {DARK_TITLE}"))
        );
    }

    #[test]
    fn slides_pasted_on_to_a_third_deck_keep_the_block_they_came_with() {
        let lib = TempLib::new();
        let (dark, light) = (lib.dark(), lib.light("light"));
        let (of_dark, of_light) = (scope_class_of(&dark), scope_class_of(&light));
        paste_slides(&light, None, &copy(&dark, &["title"])).unwrap();
        let in_light = read_html(&light).unwrap();
        let title = html::slide_markup(&in_light, "title").unwrap();
        let block = blocks(&light);

        // Copied on alone, the slide and its block arrive as they were: scoped once, and
        // nothing of the deck it only passed through.
        let style =
            "  <style>:root { --bg: #eef; --ink: #223; } .slide { padding: 40px; }</style>\n";
        let start = "    <section class=\"slide\" id=\"start\">Start</section>\n";
        let third = lib.add("third", &styled("Third", style, start));
        let third = third.join(DECK_FILE);
        let pasted = paste_slides(&third, None, &copy(&light, &["title"])).unwrap();
        assert_eq!(pasted.styles.as_deref(), Some(of_dark.as_str()));
        assert_eq!(pasted_classes(&pasted.deck), [None, Some(of_dark.as_str())]);
        assert_eq!(blocks(&third), block);
        let html = read_html(&third).unwrap();
        assert_eq!(html::slide_markup(&html, "title").unwrap(), title);
        assert!(folder(&third).join("assets/photo.png").is_file());
        assert_eq!(findings(&third), []);

        // With a slide of the deck it passed through, that one is scoped to that deck's
        // styles; each block is there once.
        let fourth = lib.add("fourth", &styled("Fourth", style, start));
        let fourth = fourth.join(DECK_FILE);
        let pasted = paste_slides(&fourth, None, &copy(&light, &["intro", "title"])).unwrap();
        assert_eq!(pasted.created, ["intro", "title"]);
        assert_eq!(pasted.styles.as_deref(), Some(of_light.as_str()));
        assert_eq!(
            pasted_classes(&pasted.deck),
            [None, Some(of_light.as_str()), Some(of_dark.as_str())]
        );
        let html = read_html(&fourth).unwrap();
        assert_eq!(html::slide_markup(&html, "title").unwrap(), title);
        let [(first, css), second] = blocks(&fourth).try_into().unwrap();
        assert_eq!(first, of_light);
        assert!(
            css.contains(&format!(".slide.{of_light} .eyebrow-")),
            "{css}"
        );
        assert_eq!([second], *block);
        assert_eq!(findings(&fourth), []);

        // Into a deck without slides they go as that deck's own, and the block comes along.
        let empty = lib.add("empty", &styled("Empty", style, ""));
        let empty = empty.join(DECK_FILE);
        let pasted = paste_slides(&empty, None, &copy(&light, &["intro", "title"])).unwrap();
        assert_eq!(pasted_classes(&pasted.deck), [None, Some(of_dark.as_str())]);
        assert_eq!(blocks(&empty), block);
        assert!(read_html(&empty).unwrap().contains(LIGHT_STYLE));
        assert_eq!(findings(&empty), []);

        // Alone, the slide that only passed through needs nothing of that deck: a deck
        // without slides keeps its own design and the template it follows, and gets the block.
        let head = format!("  <meta name=\"slopslide-template\" content=\"editorial\">\n{style}");
        let kept = lib.add("kept", &styled("Kept", &head, ""));
        let kept = kept.join(DECK_FILE);
        let pasted = paste_slides(&kept, None, &copy(&light, &["title"])).unwrap();
        assert_eq!(pasted.styles.as_deref(), Some(of_dark.as_str()));
        assert_eq!(pasted_classes(&pasted.deck), [Some(of_dark.as_str())]);
        assert_eq!(pasted.deck.template.as_deref(), Some("editorial"));
        assert_eq!(blocks(&kept), block);
        let html = read_html(&kept).unwrap();
        assert!(html.contains(style) && !html.contains(LIGHT_STYLE));
        assert_eq!(html::own_style_elements(&html).len(), 1);
        assert_eq!(findings(&kept), []);
    }

    #[test]
    fn a_pasted_slide_cut_and_pasted_in_its_deck_gets_its_block_back() {
        let lib = TempLib::new();
        let (dark, light) = (lib.dark(), lib.light("light"));
        paste_slides(&light, Some("intro".into()), &copy(&dark, &["title"])).unwrap();
        let with_block = read_html(&light).unwrap();

        // A cut is a copy and a delete, which takes the block out with its last slide.
        let cut = copy(&light, &["title"]);
        delete_slides(&light, &ids(&["title"])).unwrap();
        assert_eq!(blocks(&light), []);

        let pasted = paste_slides(&light, Some("intro".into()), &cut).unwrap();
        assert_eq!(pasted.created, ["title"]);
        // Within one deck a paste says nothing of styles, as before.
        assert_eq!((pasted.styles, pasted.source_size), (None, None));
        assert_eq!(read_html(&light).unwrap(), with_block);

        // With its block there, a copy pasted next to it shares it.
        let pasted = paste_slides(&light, None, &copy(&light, &["title", "intro"])).unwrap();
        assert_eq!(pasted.created, ["title-2", "intro-2"]);
        assert_eq!(blocks(&light).len(), 1);
        let class = scope_class_of(&dark);
        assert_eq!(
            pasted_classes(&pasted.deck),
            [None, Some(class.as_str()), Some(class.as_str()), None]
        );
    }

    #[test]
    fn deleting_the_last_slide_of_a_block_of_pasted_styles_removes_the_block() {
        let lib = TempLib::new();
        let (dark, light) = (lib.dark(), lib.light("light"));
        let own = read_html(&light).unwrap();
        paste_slides(&light, None, &copy(&dark, &["title", "more"])).unwrap();
        let pasted = read_html(&light).unwrap();
        let block = blocks(&light);

        // While a slide carries its class, the block stays.
        delete_slides(&light, &ids(&["title"])).unwrap();
        assert_eq!(blocks(&light), block);
        // A locked slide is not deleted, nor is its block.
        set_slides_locked(&light, None, &ids(&["more"]), true).unwrap();
        assert!(delete_slides(&light, &ids(&["more"])).is_err());
        assert_eq!(blocks(&light), block);
        set_slides_locked(&light, None, &ids(&["more"]), false).unwrap();

        // With the last one it goes, in the same write: the deck is as it was before the paste.
        let deleted = delete_slides(&light, &ids(&["more"])).unwrap();
        assert_eq!(slide_ids(&deleted.deck), ["intro"]);
        assert_eq!(read_html(&light).unwrap(), own);
        assert_eq!(findings(&light), []);

        // Undoing is the history's: the source before the delete has the slides and the block.
        let restored = save_source(&light, &pasted, Some(&own), false).unwrap();
        assert_eq!(slide_ids(&restored), ["intro", "title", "more"]);
        assert_eq!(blocks(&light), block);
    }

    #[test]
    fn a_paste_with_its_styles_and_the_delete_that_takes_them_are_each_one_step_to_undo() {
        use crate::history::{self, Change, Source};
        let lib = TempLib::new();
        let (dark, light) = (lib.dark(), lib.light("light"));
        let home = lib.0.join("home");
        let own = read_html(&light).unwrap();
        let rail = |label: &str| Change::new(Source::Rail, label);
        history::change(&home, &light, rail("Paste slides"), || {
            paste_slides(&light, None, &copy(&dark, &["title"]))
        })
        .unwrap();
        let pasted = read_html(&light).unwrap();
        assert_eq!(blocks(&light).len(), 1);
        history::change(&home, &light, rail("Delete slides"), || {
            delete_slides(&light, &ids(&["title"]))
        })
        .unwrap();
        assert_eq!(read_html(&light).unwrap(), own);

        // The slide comes back with the block it took along, and both go with the paste.
        let undone = history::undo(&home, &light).unwrap();
        assert_eq!(undone.entry.unwrap().label, "Delete slides");
        assert_eq!(read_html(&light).unwrap(), pasted);
        let undone = history::undo(&home, &light).unwrap();
        assert_eq!(undone.entry.unwrap().label, "Paste slides");
        assert_eq!(read_html(&light).unwrap(), own);
        history::redo(&home, &light).unwrap();
        assert_eq!(read_html(&light).unwrap(), pasted);
    }

    #[test]
    fn released_slides_take_the_decks_own_style_and_the_last_takes_the_block_along() {
        let lib = TempLib::new();
        let (dark, light) = (lib.dark(), lib.light("light"));
        let own = read_html(&light).unwrap();
        let class = scope_class_of(&dark);
        paste_slides(&light, None, &copy(&dark, &["title", "more"])).unwrap();
        let block = blocks(&light);
        set_slides_locked(&light, None, &ids(&["more"]), true).unwrap();

        // A locked slide stays as it is, and so does the block it needs; a slide of the
        // deck's own style has nothing to give up.
        let released = release_pasted_slides(&light, &ids(&["title", "more", "intro"])).unwrap();
        assert!(released.created.is_empty());
        assert_eq!(
            pasted_classes(&released.deck),
            [None, None, Some(class.as_str())]
        );
        let html = read_html(&light).unwrap();
        // The slide is as it was in its own deck: on this deck's rules for its classes now.
        assert_eq!(html::slide_markup(&html, "title").unwrap(), DARK_TITLE);
        assert_eq!(blocks(&light), block);

        // The last slide takes the block along.
        set_slides_locked(&light, None, &ids(&["more"]), false).unwrap();
        let released = release_pasted_slides(&light, &ids(&["more"])).unwrap();
        assert_eq!(pasted_classes(&released.deck), [None, None, None]);
        assert_eq!(
            read_html(&light).unwrap(),
            own.replace(
                LIGHT_INTRO,
                &format!("{LIGHT_INTRO}\n    {DARK_TITLE}\n    {DARK_MORE}")
            )
        );
        assert_eq!(findings(&light), []);

        // Nothing left to release; a slide that is not there changes nothing.
        let before = read_html(&light).unwrap();
        release_pasted_slides(&light, &ids(&["title", "intro"])).unwrap();
        assert_eq!(read_html(&light).unwrap(), before);
        assert!(release_pasted_slides(&light, &ids(&["title", "gone"])).is_err());
        assert_eq!(read_html(&light).unwrap(), before);
    }

    #[test]
    fn a_paste_serializes_in_camel_case_for_the_frontend() {
        let lib = TempLib::new();
        let dark = lib.dark();
        let head = format!("  <meta name=\"slopslide-size\" content=\"1080x1350\">\n{LIGHT_STYLE}");
        let slides = format!("    {LIGHT_INTRO}\n");
        let tall = lib.add("tall", &styled("Tall", &head, &slides));
        let tall = tall.join(DECK_FILE);
        let class = scope_class_of(&dark);

        let pasted = paste_slides(&tall, None, &copy(&dark, &["title"])).unwrap();
        let json = serde_json::to_value(&pasted).unwrap();
        let keys: Vec<&String> = json.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["created", "deck", "sourceSize", "styles"]);
        assert_eq!(json["created"], serde_json::json!(["title"]));
        assert_eq!(json["styles"], class.as_str());
        assert_eq!(json["sourceSize"], "1920x1080");
        assert_eq!(json["deck"]["slides"][1]["pasted"], class.as_str());
        assert!(json["deck"]["slides"][0]["pasted"].is_null());
        assert!(json["deck"]["slides"][0]
            .as_object()
            .unwrap()
            .contains_key("pasted"));

        // A paste that brought nothing says so with nulls, not by leaving them out.
        let pasted = paste_slides(&tall, None, &copy(&tall, &["intro"])).unwrap();
        let json = serde_json::to_value(&pasted).unwrap();
        assert!(json["styles"].is_null() && json["sourceSize"].is_null());
        assert_eq!(json.as_object().unwrap().len(), 4);

        // Giving slides the deck's own style answers as the other changes from the rail do.
        let released = release_pasted_slides(&tall, &ids(&["title"])).unwrap();
        let json = serde_json::to_value(&released).unwrap();
        let keys: Vec<&String> = json.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["created", "deck"]);
        assert_eq!(json["created"], serde_json::json!([]));
        assert!(json["deck"]["slides"][1]["pasted"].is_null());
    }

    #[test]
    fn styles_that_would_end_their_style_element_are_not_brought() {
        let lib = TempLib::new();
        let (dark, light) = (lib.dark(), lib.light("light"));
        // A clipboard is written by whatever app was last: its styles are not ours to trust.
        let mut copied = copy(&dark, &["title"]);
        copied.styles = Some(".a { color: red; } </STYLE ><script>alert(1)</script>".into());
        let before = read_html(&light).unwrap();
        let pasted = paste_slides(&light, Some("intro".into()), &copied).unwrap();
        assert_eq!(pasted.styles, None);
        assert_eq!(pasted_classes(&pasted.deck), [None, None]);
        assert_eq!(
            read_html(&light).unwrap(),
            before.replace(LIGHT_INTRO, &format!("{LIGHT_INTRO}\n    {DARK_TITLE}"))
        );
        // Nor does a deck without slides take them.
        let empty = lib.add("empty", &styled("Empty", LIGHT_STYLE, ""));
        let empty = empty.join(DECK_FILE);
        paste_slides(&empty, None, &copied).unwrap();
        let html = read_html(&empty).unwrap();
        assert!(html.contains(LIGHT_STYLE) && !html.contains("alert(1)"));

        // The same for a block a slide came with: the slide goes in, the block does not, and
        // the lint says what the slide is missing.
        let slide = r#"<section class="slide pasted-3f9a2c" id="guest">Guest</section>"#;
        let mut copied = clip(Some(&dark), &[slide]);
        let css = "x { y: z } </style><script>alert(2)</script>".to_string();
        copied.blocks.insert("pasted-3f9a2c".into(), css);
        let pasted = paste_slides(&light, None, &copied).unwrap();
        assert_eq!(pasted.created, ["guest"]);
        assert_eq!(pasted.styles, None);
        assert_eq!(blocks(&light), []);
        assert!(!read_html(&light).unwrap().contains("alert(2)"));
        let rules: Vec<_> = findings(&light).into_iter().map(|f| f.0).collect();
        assert_eq!(rules, ["pasted-styles-missing"]);
    }

    #[test]
    fn a_block_from_the_clipboard_is_written_only_when_all_of_it_is_for_its_slides() {
        let lib = TempLib::new();
        let dark = lib.dark();
        let slide = r#"<section class="slide pasted-aaaaaa" id="guest">Guest</section>"#;
        let scoped = ".slide.pasted-aaaaaa { color: red; }";
        // What a clipboard written by something else may name a block: a stylesheet from
        // anywhere, rules for the whole deck, rules that hide the deck's own slides, a rule
        // left open, another block's rules.
        let loose = [
            format!("@import url(\"https://evil.example/track.css\");\n{scoped}"),
            format!("{scoped}\nhtml, body, .slide, .slide * {{ background: red !important; }}"),
            format!("{scoped}\n.slide:not(.pasted-aaaaaa) {{ display: none !important; }}"),
            format!("{scoped}\n.slide.pasted-aaaaaa ~ .slide {{ display: none !important; }}"),
            format!("{scoped} .slide.pasted-aaaaaa h1 {{ color: blue;"),
            ".slide.pasted-bbbbbb { color: red; }".to_string(),
        ];
        for (n, css) in loose.iter().enumerate() {
            let light = lib.light(&format!("light-{n}"));
            let before = read_html(&light).unwrap();
            let mut copied = clip(Some(&dark), &[slide]);
            copied.blocks.insert("pasted-aaaaaa".into(), css.clone());
            let pasted = paste_slides(&light, Some("intro".into()), &copied).unwrap();
            // The slide goes in, the block does not, and the lint says what is missing.
            assert_eq!(pasted.created, ["guest"]);
            assert_eq!(pasted.styles, None, "{css}");
            assert_eq!(
                read_html(&light).unwrap(),
                before.replace(LIGHT_INTRO, &format!("{LIGHT_INTRO}\n    {slide}")),
                "{css}"
            );
            let rules: Vec<_> = findings(&light).into_iter().map(|f| f.0).collect();
            assert_eq!(rules, ["pasted-styles-missing"]);

            // Nor within one deck, where a cut slide gets its block back from the clipboard.
            copied.deck = Some(light.clone());
            let pasted = paste_slides(&light, None, &copied).unwrap();
            assert_eq!(pasted.created, ["guest-2"]);
            assert_eq!(blocks(&light), [], "{css}");
        }

        // One that is for its slides alone is written as it came.
        let light = lib.light("light");
        let mut copied = clip(Some(&dark), &[slide]);
        copied.blocks.insert("pasted-aaaaaa".into(), scoped.into());
        let pasted = paste_slides(&light, None, &copied).unwrap();
        assert_eq!(pasted.styles.as_deref(), Some("pasted-aaaaaa"));
        assert_eq!(
            blocks(&light),
            [("pasted-aaaaaa".to_string(), format!("\n{scoped}\n  "))]
        );
        assert_eq!(findings(&light), []);
    }

    #[test]
    fn text_that_names_a_block_takes_nothing_of_the_deck_along_when_slides_go() {
        let lib = TempLib::new();
        let (dark, light) = (lib.dark(), lib.light("light"));
        let own = read_html(&light).unwrap();
        // A clipboard made to read as two blocks once it is in the deck: one from a string
        // of the first block's CSS to a comment in the slide, around the whole deck between.
        let slide = r#"<section class="slide pasted-bbbbbb" id="guest"><svg><style>.q { fill: red; }</style></svg><!-- /slopslide:pasted pasted-cccccc --></section>"#;
        let css = concat!(
            ".pasted-bbbbbb .a::before { content: \"<!-- /slopslide:pasted pasted-bbbbbb -->\"; }\n",
            ".pasted-bbbbbb .b::before { content: \"<!-- slopslide:pasted pasted-cccccc -->\"; }",
        );
        let mut copied = clip(Some(&dark), &[slide]);
        copied.blocks.insert("pasted-bbbbbb".into(), css.into());
        let pasted = paste_slides(&light, None, &copied).unwrap();
        assert_eq!(slide_ids(&pasted.deck), ["intro", "guest"]);
        // No CSS that names a block's comments is written as a block.
        assert_eq!(blocks(&light), []);
        assert!(!read_html(&light).unwrap().contains("content: \"<!--"));
        // The slide goes as it came: the deck is as it was.
        delete_slides(&light, &ids(&["guest"])).unwrap();
        assert_eq!(read_html(&light).unwrap(), own);

        // A deck from somewhere else may hold such text already, in its own styles and in a
        // slide. Removing a slide, or giving one the deck's style, takes that slide's part
        // and nothing else.
        let head = format!(
            "{LIGHT_STYLE}  <style>.a::before {{ content: \"<!-- slopslide:pasted pasted-cccccc -->\"; }}</style>\n"
        );
        let mid = "    <section class=\"slide\" id=\"mid\">Mid</section>\n";
        let last = "    <section class=\"slide pasted-bbbbbb\" id=\"last\"><svg><style>.q {}</style></svg><!-- /slopslide:pasted pasted-cccccc --></section>\n";
        let slides = format!("    {LIGHT_INTRO}\n{mid}{last}");
        let odd = lib.add("odd", &styled("Odd", &head, &slides));
        let odd = odd.join(DECK_FILE);
        let before = read_html(&odd).unwrap();
        assert_eq!(blocks(&odd), []);

        let deleted = delete_slides(&odd, &ids(&["mid"])).unwrap();
        assert_eq!(slide_ids(&deleted.deck), ["intro", "last"]);
        assert_eq!(read_html(&odd).unwrap(), before.replace(mid, ""));
        let released = release_pasted_slides(&odd, &ids(&["last"])).unwrap();
        assert_eq!(slide_ids(&released.deck), ["intro", "last"]);
        assert_eq!(pasted_classes(&released.deck), [None, None]);
        assert_eq!(
            read_html(&odd).unwrap(),
            before
                .replace(mid, "")
                .replace("class=\"slide pasted-bbbbbb\"", "class=\"slide\"")
        );
        // Nor does putting slides back from an earlier version, or from git.
        restore_slides(&odd, &before, &ids(&["last"])).unwrap();
        assert_eq!(read_html(&odd).unwrap(), before.replace(mid, ""));
        restore(&odd, Some("mid"), before.replace(last, "")).unwrap();
        assert_eq!(read_html(&odd).unwrap(), before.replace(last, ""));
    }

    /// The fonts and the registered property two decks of one family of designs share.
    const BRAND_FONTS: &str = concat!(
        "    @import url(\"https://fonts.googleapis.com/css2?family=Brand\");\n",
        "    @font-face { font-family: \"Local Brand\"; src: url(assets/brand.woff2); }\n",
        "    @property --turn { syntax: \"<angle>\"; inherits: false; initial-value: 0deg; }\n",
    );

    impl TempLib {
        /// The deck `<name>/deck.html` with [`BRAND_FONTS`], the font file they name, the
        /// `rule` that makes its design its own, and the slide `<name>1`.
        fn branded(&self, name: &str, rule: &str) -> PathBuf {
            let head = format!(
                "  <style>\n{BRAND_FONTS}    :root {{ --bg: #111; --ink: #eee; }}\n    {rule}\n  </style>\n"
            );
            let slide =
                format!("    <section class=\"slide\" id=\"{name}1\"><h1>{name}</h1></section>\n");
            let dir = self.add(name, &styled(name, &head, &slide));
            fs::create_dir_all(dir.join("assets")).unwrap();
            fs::write(dir.join("assets/brand.woff2"), b"font").unwrap();
            dir.join(DECK_FILE)
        }
    }

    /// Whether `css` holds each of [`BRAND_FONTS`]: the import, the font, the property.
    fn brand_fonts(css: &str) -> (bool, bool, bool) {
        (
            css.contains("@import url(\"https://fonts.googleapis.com/css2?family=Brand\");"),
            css.contains(
                "@font-face { font-family: \"Local Brand\"; src: url(assets/brand.woff2); }",
            ),
            css.contains("@property --turn {"),
        )
    }

    #[test]
    fn a_block_copied_on_to_a_third_deck_comes_with_the_fonts_it_left_to_the_second() {
        let lib = TempLib::new();
        let a = lib.branded(
            "a",
            ".slide h1 { font-family: \"Local Brand\"; rotate: var(--turn); }",
        );
        let b = lib.branded("b", ".slide h1 { font-family: Brand; }");
        let of_a = scope_class_of(&a);

        // In a deck that has the fonts itself the block leaves them out: that deck's own
        // slides are not to change.
        paste_slides(&b, None, &copy(&a, &["a1"])).unwrap();
        let [(class, left)] = blocks(&b).try_into().unwrap();
        assert_eq!(class, of_a);
        assert_eq!(brand_fonts(&left), (false, false, false));

        // Copied on into a deck that has none of them, the block brings them from the
        // styles of the deck it comes from: the import first, where a browser reads it, the
        // font file with them.
        let c = lib.light("c");
        let pasted = paste_slides(&c, None, &copy(&b, &["a1"])).unwrap();
        assert_eq!(pasted.styles.as_deref(), Some(of_a.as_str()));
        let [(class, carried)] = blocks(&c).try_into().unwrap();
        assert_eq!(class, of_a);
        assert_eq!(brand_fonts(&carried), (true, true, true), "{carried}");
        assert!(
            carried.trim_start().starts_with("@import url("),
            "{carried}"
        );
        // Its rules are as they were.
        assert!(
            carried.contains(left.trim_matches('\n').trim_end()),
            "{carried}"
        );
        assert_eq!(
            fs::read(folder(&c).join("assets/brand.woff2")).unwrap(),
            b"font"
        );
        assert!(pasted_styles::is_scoped(&carried, &class));
        assert_eq!(findings(&c), []);
        // As they are when the slide is pasted straight from its own deck.
        let direct = lib.light("direct");
        paste_slides(&direct, None, &copy(&a, &["a1"])).unwrap();
        let [(class, css)] = blocks(&direct).try_into().unwrap();
        assert_eq!(class, of_a);
        assert_eq!(brand_fonts(&css), (true, true, true));

        // Into a deck that has the fonts too, the block comes as it was.
        let d = lib.branded("d", ".slide h2 { color: red; }");
        paste_slides(&d, None, &copy(&b, &["a1"])).unwrap();
        assert_eq!(blocks(&d), blocks(&b));
        // And within the deck it is in, where cutting its slide took it out.
        let cut = copy(&c, &["a1"]);
        delete_slides(&c, &ids(&["a1"])).unwrap();
        assert_eq!(blocks(&c), []);
        paste_slides(&c, None, &cut).unwrap();
        assert_eq!(blocks(&c), [(class, carried)]);
    }

    #[test]
    fn each_block_keeps_its_fonts_when_the_slides_of_another_go() {
        for release in [false, true] {
            let lib = TempLib::new();
            let a = lib.branded("a", ".slide h1 { font-family: \"Local Brand\"; }");
            let b = lib.branded("b", ".slide h1 { font-family: Brand; }");
            let c = lib.light("c");
            paste_slides(&c, None, &copy(&a, &["a1"])).unwrap();
            paste_slides(&c, None, &copy(&b, &["b1"])).unwrap();
            // Two blocks, each with all its slides need: neither leans on the other.
            let [first, second] = blocks(&c).try_into().unwrap();
            assert_eq!(brand_fonts(&first.1), (true, true, true));
            assert_eq!(brand_fonts(&second.1), (true, true, true));

            // The first deck's slide goes, or takes this deck's style, and its block with
            // it; the other deck's slide keeps its fonts.
            match release {
                true => release_pasted_slides(&c, &ids(&["a1"])).unwrap(),
                false => delete_slides(&c, &ids(&["a1"])).unwrap(),
            };
            assert_eq!(blocks(&c), [second]);
            assert_eq!(brand_fonts(&read_html(&c).unwrap()), (true, true, true));
            assert_eq!(findings(&c), []);
        }
    }

    #[test]
    fn styles_taken_whole_show_on_screen_and_load_their_fonts() {
        let lib = TempLib::new();
        // A deck of two stylesheets, the second starting with an import, and one for print.
        let head = concat!(
            "  <style>\n    :root { --bg: #111; --ink: #eee; }\n    .slide { background: var(--bg); color: var(--ink); }\n  </style>\n",
            "  <style>\n    @import url(\"https://fonts.googleapis.com/css2?family=Inter\");\n    .slide h1 { font-family: Inter; }\n  </style>\n",
            "  <style media=\"print\">.slide { background: #fff; }</style>\n",
        );
        let slides = "    <section class=\"slide\" id=\"one\"><h1>One</h1></section>\n    <section class=\"slide\" id=\"two\"><h1>Two</h1></section>\n";
        let source = lib.add("source", &styled("Source", head, slides));
        let source = source.join(DECK_FILE);
        assert_eq!(findings(&source), []);
        // A deck without slides whose first stylesheet is for print alone.
        let own = "  <style media=\"print\">.slide { outline: 9px solid; }</style>\n  <style>:root { --bg: #fff; --ink: #111; }</style>\n";
        let empty = lib.add("empty", &styled("Empty", own, ""));
        let empty = empty.join(DECK_FILE);

        let pasted = paste_slides(&empty, None, &copy(&source, &["one"])).unwrap();
        assert_eq!(pasted.styles, None);
        let html = read_html(&empty).unwrap();
        // One stylesheet, for every medium, with the import where a browser reads it and
        // the rules for print still for print alone.
        let [style] = html::own_style_elements(&html).try_into().unwrap();
        assert!(html[style.range.clone()].starts_with("<style>\n"));
        assert_eq!(
            pasted_styles::normalized(&html[style.css.clone()]),
            concat!(
                "@import url(\"https://fonts.googleapis.com/css2?family=Inter\"); ",
                ":root { --bg: #111; --ink: #eee; } ",
                ".slide { background: var(--bg); color: var(--ink); } ",
                ".slide h1 { font-family: Inter; } ",
                "@media print { .slide { background: #fff; } }"
            )
        );
        assert!(!html.contains("outline: 9px"));
        assert_eq!(findings(&empty), []);

        // The next slide of that deck is one of this design, as written here.
        let again = paste_slides(&empty, None, &copy(&source, &["two"])).unwrap();
        assert_eq!(again.styles, None);
        assert_eq!(pasted_classes(&again.deck), [None, None]);
        assert_eq!(blocks(&empty), []);
        // Into a deck of another design, the print rules come as print rules too.
        let light = lib.light("light");
        paste_slides(&light, None, &copy(&source, &["one"])).unwrap();
        let [(class, css)] = blocks(&light).try_into().unwrap();
        assert!(
            pasted_styles::normalized(&css).contains(&format!(
                "@media print {{ .slide.{class} {{ background: #fff; }} }}"
            )),
            "{css}"
        );
    }

    #[test]
    fn styles_nested_without_end_are_not_brought_and_stop_nothing() {
        let lib = TempLib::new();
        let dark = lib.dark();
        // A clipboard may hold anything. Read one level of nesting a call deeper, these
        // would take the stack, and the app with it.
        let deep = [
            format!(".a {{ width: calc{}; }}", "(".repeat(100_000)),
            ".a { ".repeat(100_000),
            "@media screen { ".repeat(100_000),
        ];
        for (n, styles) in deep.iter().enumerate() {
            let light = lib.light(&format!("light-{n}"));
            let before = read_html(&light).unwrap();
            let mut copied = copy(&dark, &["title"]);
            copied.styles = Some(styles.clone());
            let pasted = paste_slides(&light, Some("intro".into()), &copied).unwrap();
            // The slide goes in as slides did before styles came along.
            assert_eq!(pasted.styles, None);
            assert_eq!(
                read_html(&light).unwrap(),
                before.replace(LIGHT_INTRO, &format!("{LIGHT_INTRO}\n    {DARK_TITLE}"))
            );
            // Nor does a deck without slides take them, or a deck take a block of them.
            let empty = lib.add(&format!("empty-{n}"), &styled("Empty", LIGHT_STYLE, ""));
            let empty = empty.join(DECK_FILE);
            paste_slides(&empty, None, &copied).unwrap();
            assert!(read_html(&empty).unwrap().contains(LIGHT_STYLE));
            let slide = r#"<section class="slide pasted-3f9a2c" id="guest">Guest</section>"#;
            let mut copied = clip(Some(&dark), &[slide]);
            let block = format!(".slide.pasted-3f9a2c {{ color: red; }} .pasted-3f9a2c {styles}");
            copied.blocks.insert("pasted-3f9a2c".into(), block);
            paste_slides(&light, None, &copied).unwrap();
            assert_eq!(blocks(&light), []);
        }

        // A slide that is nested so itself, in an inline style and in a style of its own,
        // is pasted with its deck's styles, and those parts of it are left as they are.
        let inline = format!("--x: {}", "(".repeat(100_000));
        let in_slide = ".q { ".repeat(100_000);
        let slide = format!(
            r#"<section class="slide" id="deep" style="{inline}"><svg><style>{in_slide}</style></svg><p class="eyebrow">Deep</p></section>"#
        );
        let class = scope_class_of(&dark);
        let hash = pasted_styles::hash_of(&class).unwrap();
        let light = lib.light("light");
        let mut copied = copy(&dark, &["title"]);
        copied.slides = vec![slide.clone()];
        let pasted = paste_slides(&light, None, &copied).unwrap();
        assert_eq!(pasted.styles.as_deref(), Some(class.as_str()));
        let html = read_html(&light).unwrap();
        let adopted = html::slide_markup(&html, "deep").unwrap();
        assert!(adopted.contains(&format!("class=\"eyebrow-{hash}\"")));
        assert!(adopted.contains(&inline) && adopted.contains(&in_slide));
        // The lint reads the deck, and the slide takes the deck's style and goes, as any.
        let rules: Vec<_> = findings(&light).into_iter().map(|f| f.0).collect();
        assert_eq!(rules, ["style-in-slide"]);
        let released = release_pasted_slides(&light, &ids(&["deep"])).unwrap();
        assert_eq!(pasted_classes(&released.deck), [None, None]);
        assert_eq!(blocks(&light), []);
        let html = read_html(&light).unwrap();
        assert_eq!(html::slide_markup(&html, "deep").unwrap(), slide);
        delete_slides(&light, &ids(&["deep"])).unwrap();
        assert_eq!(slide_ids(&load(&light).unwrap()), ["intro"]);
    }

    #[test]
    fn decks_sharing_a_folder_are_two_decks_for_their_styles() {
        let lib = TempLib::new();
        let dark = lib.dark();
        let light = folder(&dark).join("light.html");
        let slides = format!("    {LIGHT_INTRO}\n");
        fs::write(&light, styled("Light", LIGHT_STYLE, &slides)).unwrap();
        let class = scope_class_of(&dark);

        let pasted = paste_slides(&light, None, &copy(&dark, &["title"])).unwrap();
        assert_eq!(pasted.styles.as_deref(), Some(class.as_str()));
        // They share their assets: the styles show the picture where it is.
        let [(_, css)] = blocks(&light).try_into().unwrap();
        assert!(css.contains("url(assets/Photo.PNG)"), "{css}");
        assert_eq!(
            fs::read_dir(folder(&dark).join("assets")).unwrap().count(),
            1
        );

        // However the deck's own file is spelled, it is that deck: nothing is brought.
        let mut copied = copy(&dark, &["title"]);
        copied.deck = Some(folder(&dark).join(".").join(DECK_FILE));
        let pasted = paste_slides(&dark, None, &copied).unwrap();
        assert_eq!(pasted.styles, None);
        assert_eq!(blocks(&dark), []);
        assert_eq!(pasted_classes(&pasted.deck), [None, None, None]);

        // A deck that is gone since is another deck: its styles are on the clipboard, its
        // pictures are not.
        let mut copied = copy(&dark, &["more"]);
        copied.deck = None;
        let away = lib.light("away");
        let pasted = paste_slides(&away, None, &copied).unwrap();
        assert_eq!(pasted.styles.as_deref(), Some(class.as_str()));
        assert!(!folder(&away).join("assets").exists());
    }

    #[test]
    fn a_paste_names_the_other_decks_slide_size_when_this_decks_is_another() {
        let lib = TempLib::new();
        let sized = |name: &str, size: &str| {
            let head =
                format!("  <meta name=\"slopslide-size\" content=\"{size}\">\n{LIGHT_STYLE}");
            let slides = format!("    {LIGHT_INTRO}\n");
            lib.add(name, &styled(name, &head, &slides)).join(DECK_FILE)
        };
        let letter = sized("letter", "8.5x11in");
        let source_size =
            |to: &Path, copied: &CopiedSlides| paste_slides(to, None, copied).unwrap().source_size;
        let copied = copy(&letter, &["intro"]);
        assert_eq!(copied.size.as_deref(), Some("8.5x11in"));
        // As the other deck names it, for a deck of another canvas.
        assert_eq!(
            source_size(&lib.light("wide"), &copied).as_deref(),
            Some("8.5x11in")
        );
        // The same canvas under another name is the same canvas; so is the deck's own.
        assert_eq!(source_size(&sized("pixels", "816x1056"), &copied), None);
        assert_eq!(source_size(&letter, &copied), None);
        // A size that is none, or a clipboard from before sizes came along, says nothing.
        let mut odd = copied.clone();
        odd.size = Some("A4 \"><script>".into());
        assert_eq!(source_size(&lib.light("odd"), &odd), None);
        odd.size = None;
        assert_eq!(source_size(&lib.light("old"), &odd), None);
    }

    #[test]
    fn slides_put_back_bring_or_take_the_block_they_are_styled_by() {
        let lib = TempLib::new();
        let (dark, light) = (lib.dark(), lib.light("light"));
        paste_slides(&light, None, &copy(&dark, &["title"])).unwrap();
        let pasted = read_html(&light).unwrap();
        let block = blocks(&light);

        // Discarding the edits to a slide that was given the deck's own style since brings
        // back the block it was styled by before.
        release_pasted_slides(&light, &ids(&["title"])).unwrap();
        assert_eq!(blocks(&light), []);
        restore_slides(&light, &pasted, &ids(&["title"])).unwrap();
        assert_eq!(read_html(&light).unwrap(), pasted);
        // And the other way: put back as it was released, the slide leaves no block behind.
        let released = html::replace_slide(&pasted, "title", DARK_TITLE).unwrap().0;
        restore_slides(&light, &released, &ids(&["title"])).unwrap();
        assert_eq!(blocks(&light), []);
        assert_eq!(findings(&light), []);

        // Taking a pasted slide back out (a restore from git) takes its block along.
        fs::write(&light, &pasted).unwrap();
        let without = html::delete(&pasted, "title").unwrap();
        assert_eq!(html::pasted_blocks(&without).len(), 1);
        let restored = restore(&light, Some("title"), without.clone()).unwrap();
        assert_eq!(slide_ids(&restored.deck), ["intro"]);
        assert_eq!(blocks(&light), []);
        // The deck's styles, or the whole deck, are put back as they are given.
        restore(&light, None, without.clone()).unwrap();
        assert_eq!(read_html(&light).unwrap(), without);
        assert_eq!(blocks(&light), block);
    }

    #[test]
    fn slides_pasted_between_the_bundled_templates_lint_as_before() {
        let lib = TempLib::new();
        let nowhere = Path::new("/no-such-templates");
        let ids: Vec<String> = templates::list(nowhere).into_iter().map(|t| t.id).collect();
        assert!(ids.len() > 20, "{ids:?}");
        let files: Vec<PathBuf> = ids
            .iter()
            .map(|id| {
                let source = templates::source(nowhere, id).unwrap();
                lib.add(id, &html::ensure_runtime(&source)).join(DECK_FILE)
            })
            .collect();
        // Each takes every slide of the next; the last takes the first's, which by then has
        // slides of its own and slides pasted into it.
        for (index, to) in files.iter().enumerate() {
            let from = &files[(index + 1) % files.len()];
            let before = findings(to);
            let slides = load(from).unwrap().slides;
            let picked: Vec<&str> = slides.iter().map(|s| s.id.as_str()).collect();
            let pasted = paste_slides(to, None, &copy(from, &picked)).unwrap();
            assert_eq!(pasted.created.len(), picked.len());
            assert_eq!(
                pasted.styles,
                Some(scope_class_of(from)),
                "{}",
                to.display()
            );
            let created = &pasted.deck.slides[pasted.deck.slides.len() - picked.len()..];
            assert!(created.iter().all(|s| s.pasted.is_some()));
            assert_eq!(findings(to), before, "{}", to.display());
        }
        // The first got its slides before any were pasted into it; the last one's paste
        // brought the block those came with along: its rules as they were, and with them
        // what it had left to the first one's own styles.
        let (first, last) = (&files[0], &files[files.len() - 1]);
        let [_, (class, css)] = blocks(last).try_into().unwrap();
        let (came_as, came_with) = blocks(first)[0].clone();
        assert_eq!(class, came_as);
        assert!(
            css.contains(came_with.trim_matches('\n').trim_end()),
            "{css}"
        );
        assert!(pasted_styles::is_scoped(&css, &class));
    }

    /// A throwaway deck folder holding `html` as deck.html.
    /// A deck folder, `deck/` in a temporary folder that also holds its session.
    struct TempDeck(PathBuf, TempDir);

    impl TempDeck {
        /// The deck file, deck.html.
        fn file(&self) -> PathBuf {
            self.0.join(DECK_FILE)
        }
        fn new(html: &str) -> Self {
            let temp = TempDir::new("test");
            let dir = temp.join("deck");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(DECK_FILE), html).unwrap();
            TempDeck(dir, temp)
        }
        fn html(&self) -> String {
            fs::read_to_string(self.0.join(DECK_FILE)).unwrap()
        }
        /// The deck's session folder, outside the deck.
        fn session(&self) -> PathBuf {
            self.1.join("session")
        }
    }

    const ORIGINAL: &str = "<html><head><title>Talk</title></head><body><main>\n<section class=\"slide\" id=\"a\">A</section>\n</main></body></html>";
    const EDITED: &str = "<html><head><title>Talk</title></head><body><main>\n<section class=\"slide\" id=\"a\">A!</section>\n<section class=\"slide\" id=\"b\">B</section>\n</main></body></html>";

    #[test]
    fn saves_source_when_base_matches() {
        let deck = TempDeck::new(ORIGINAL);
        let saved = save_source(&deck.file(), EDITED, Some(ORIGINAL), false).unwrap();
        assert_eq!(deck.html(), EDITED);
        let ids: Vec<_> = saved.slides.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(saved.title, "Talk");
    }

    #[test]
    fn save_refuses_when_file_changed_since_base() {
        let deck = TempDeck::new(ORIGINAL);
        let agent_version = ORIGINAL.replace(">A<", ">Agent<");
        fs::write(deck.0.join(DECK_FILE), &agent_version).unwrap();
        let err = save_source(&deck.file(), EDITED, Some(ORIGINAL), false).unwrap_err();
        assert!(err.to_string().contains("changed on disk"), "{err}");
        assert_eq!(
            deck.html(),
            agent_version,
            "the agent's version must survive"
        );
    }

    #[test]
    fn save_without_base_overwrites() {
        let deck = TempDeck::new(ORIGINAL);
        fs::write(deck.0.join(DECK_FILE), "<html>agent</html>").unwrap();
        save_source(&deck.file(), EDITED, None, false).unwrap();
        assert_eq!(deck.html(), EDITED);
    }

    #[test]
    fn save_accepts_base_with_different_line_endings() {
        let deck = TempDeck::new(&ORIGINAL.replace('\n', "\r\n"));
        save_source(&deck.file(), EDITED, Some(ORIGINAL), false).unwrap();
        assert_eq!(deck.html(), EDITED);
    }

    #[test]
    fn save_normalizes_when_asked() {
        let deck = TempDeck::new(ORIGINAL);
        let no_id = EDITED.replace(" id=\"b\"", "");
        let saved = save_source(&deck.file(), &no_id, Some(ORIGINAL), true).unwrap();
        let html = deck.html();
        assert!(html.contains("slopslide:runtime-js"), "runtime installed");
        assert!(
            saved.slides.iter().all(|s| !s.id.starts_with('#')),
            "ids assigned"
        );
        assert_eq!(saved.slides.len(), 2);
    }

    #[test]
    fn save_leaves_markup_alone_without_normalizing() {
        let deck = TempDeck::new(ORIGINAL);
        let no_id = EDITED.replace(" id=\"b\"", "");
        let saved = save_source(&deck.file(), &no_id, None, false).unwrap();
        assert_eq!(deck.html(), no_id);
        assert_eq!(
            saved.slides[1].id, "#2",
            "unnamed slide addressed by position"
        );
    }

    #[test]
    fn replace_text_rewrites_slide_text_and_can_be_undone() {
        let deck = TempDeck::new(EDITED);
        let options = find::Options::default();
        let found = find_text(&deck.file(), "a!", options).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].slide, "a");

        let done = replace_text(&deck.file(), "A!", "Alpha", options, None).unwrap();
        assert_eq!(
            (done.count, done.slides.clone()),
            (1, vec!["a".to_string()])
        );
        let replaced = deck.html();
        assert!(replaced.contains(">Alpha</section>"));

        // Nothing found: the file is left alone.
        let none = replace_text(&deck.file(), "zzz", "x", options, None).unwrap();
        assert_eq!(none.count, 0);

        // One match: only that one, written the same way.
        let one = replace_match(&deck.file(), "alpha", "Beta", options, "a", 0).unwrap();
        assert_eq!(one.count, 1);
        let again = deck.html();
        assert!(again.contains(">Beta</section>"));
        let past = replace_match(&deck.file(), "beta", "x", options, "a", 1).unwrap();
        assert_eq!((past.count, deck.html()), (0, again.clone()));
        save_source(&deck.file(), &replaced, Some(&again), false).unwrap();

        // Undo: the previous source saved back over this one.
        save_source(&deck.file(), EDITED, Some(&replaced), false).unwrap();
        assert_eq!(deck.html(), EDITED);
    }

    #[test]
    fn slide_source_gives_the_markup_and_the_hash_a_save_needs() {
        let deck = TempDeck::new(EDITED);
        let source = slide_source(&deck.file(), "b").unwrap();
        assert_eq!(
            source.markup,
            "<section class=\"slide\" id=\"b\">B</section>"
        );
        assert_eq!(source.hash, load(&deck.file()).unwrap().slides[1].hash);
        let markup = "<section class=\"slide\" id=\"b\">B!</section>";
        update_slide(&deck.file(), "b", markup, &source.hash).unwrap();
        assert_eq!(slide_source(&deck.file(), "b").unwrap().markup, markup);
        assert!(slide_source(&deck.file(), "zz").is_err());
    }

    #[test]
    fn update_slide_replaces_it_and_returns_the_old_markup() {
        let deck = TempDeck::new(EDITED);
        let base = load(&deck.file()).unwrap().slides[0].hash.clone();
        let markup = "<section class=\"slide\" id=\"a\"><p data-moved=\"\" style=\"translate: 10px 0px\">A!</p></section>";
        let (saved, previous) = update_slide(&deck.file(), "a", markup, &base).unwrap();
        assert_eq!(previous, "<section class=\"slide\" id=\"a\">A!</section>");
        assert_eq!(deck.html(), EDITED.replace(&previous, markup));
        let moved: Vec<_> = saved.slides.iter().map(|s| s.moved).collect();
        assert_eq!(moved, [true, false]);
        assert_ne!(saved.slides[0].hash, base);

        // Undo: save the previous markup back on top of the new version.
        let (restored, _) =
            update_slide(&deck.file(), "a", &previous, &saved.slides[0].hash).unwrap();
        assert_eq!(deck.html(), EDITED);
        assert_eq!(restored.slides[0].hash, base);
    }

    #[test]
    fn update_slide_refuses_when_the_slide_changed_since_base() {
        let deck = TempDeck::new(EDITED);
        let markup = "<section class=\"slide\" id=\"a\">mine</section>";
        let err = update_slide(&deck.file(), "a", markup, "stale").unwrap_err();
        assert!(err.to_string().contains("changed"), "{err}");
        assert_eq!(deck.html(), EDITED);

        let base = load(&deck.file()).unwrap().slides[0].hash.clone();
        assert!(update_slide(&deck.file(), "zz", markup, &base).is_err());
        let other = "<section class=\"slide\" id=\"b\">mine</section>";
        assert!(update_slide(&deck.file(), "a", other, &base).is_err());
        assert_eq!(deck.html(), EDITED);
    }

    fn timing(slide: &str, duration: Option<f64>, narration_start: Option<f64>) -> SlideTiming {
        SlideTiming {
            slide: slide.into(),
            duration,
            narration_start,
        }
    }

    #[test]
    fn timing_changes_many_slides_in_one_write_and_can_be_removed() {
        let deck = TempDeck::new(EDITED);
        let edit = set_slide_timing(
            &deck.file(),
            &[
                timing("a", Some(4.5), Some(0.5)),
                timing("b", Some(2.0), Some(-1.25)),
            ],
        )
        .unwrap();
        assert_eq!(edit.deck.slides[0].duration, Some(4.5));
        assert_eq!(edit.deck.slides[1].narration_start, Some(-1.25));

        let edit = set_slide_timing(&deck.file(), &[timing("a", None, None)]).unwrap();
        assert_eq!(edit.deck.slides[0].duration, None);
        assert_eq!(edit.deck.slides[0].narration_start, None);
        assert_eq!(edit.deck.slides[1].duration, Some(2.0));
    }

    #[test]
    fn timing_leaves_the_deck_alone_when_a_slide_cannot_take_it() {
        let html = EDITED.replacen("id=\"b\"", "id=\"b\" data-locked", 1);
        let deck = TempDeck::new(&html);
        let locked = [timing("a", Some(4.0), None), timing("b", Some(4.0), None)];
        assert!(set_slide_timing(&deck.file(), &locked).is_err());
        assert!(set_slide_timing(&deck.file(), &[timing("nope", Some(4.0), None)]).is_err());
        assert!(set_slide_timing(&deck.file(), &[timing("a", Some(0.0), None)]).is_err());
        assert_eq!(deck.html(), html);
    }

    #[test]
    fn invalid_timing_reads_as_none() {
        let html = EDITED.replacen(
            "id=\"b\"",
            "id=\"b\" data-duration=\"soon\" data-narration-start=\"later\"",
            1,
        );
        let deck = TempDeck::new(&html);
        let loaded = load(&deck.file()).unwrap();
        assert_eq!(loaded.slides[1].duration, None);
        assert_eq!(loaded.slides[1].narration_start, None);
    }

    #[test]
    fn load_reports_hidden_slides() {
        let deck = TempDeck::new(&EDITED.replace(" id=\"b\"", " id=\"b\" data-hidden"));
        let loaded = load(&deck.file()).unwrap();
        let hidden: Vec<_> = loaded.slides.iter().map(|s| s.hidden).collect();
        assert_eq!(hidden, [false, true]);
    }

    #[test]
    fn narration_is_loaded_saved_and_refused_on_locked_slides() {
        let deck = TempDeck::new(EDITED);
        let narrations = |d: &Deck| {
            d.slides
                .iter()
                .map(|s| s.narration.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(narrations(&load(&deck.file()).unwrap()), ["", ""]);
        let before = load(&deck.file()).unwrap().slides[1].hash.clone();
        let saved = set_slide_narration(&deck.file(), "b", "Point at the chart.").unwrap();
        assert_eq!(narrations(&saved), ["", "Point at the chart."]);
        assert_ne!(saved.slides[1].hash, before);
        assert!(deck
            .html()
            .contains("<aside class=\"narration\">Point at the chart.</aside>"));
        let cleared = set_slide_narration(&deck.file(), "b", "").unwrap();
        assert_eq!(narrations(&cleared), ["", ""]);
        assert_eq!(deck.html(), EDITED);

        set_slide_locked(&deck.file(), None, "a", true).unwrap();
        let locked = deck.html();
        assert!(set_slide_narration(&deck.file(), "a", "No").is_err());
        assert_eq!(deck.html(), locked);
    }

    #[test]
    fn a_slide_keeps_its_expected_time() {
        let deck = TempDeck::new(EDITED);
        let times = |d: &Deck| d.slides.iter().map(|s| s.time).collect::<Vec<_>>();
        assert_eq!(times(&load(&deck.file()).unwrap()), [0, 0]);
        let saved = set_slide_time(&deck.file(), "b", 90).unwrap();
        assert_eq!(times(&saved), [0, 90]);
        assert!(deck.html().contains("data-time=\"90\""));
        let changed = set_slide_time(&deck.file(), "b", 45).unwrap();
        assert_eq!(times(&changed), [0, 45]);
        assert!(!deck.html().contains("data-time=\"90\""));
        let cleared = set_slide_time(&deck.file(), "b", 0).unwrap();
        assert_eq!(times(&cleared), [0, 0]);
        assert_eq!(deck.html(), EDITED);

        set_slide_locked(&deck.file(), None, "a", true).unwrap();
        let locked = deck.html();
        assert!(set_slide_time(&deck.file(), "a", 30).is_err());
        assert_eq!(deck.html(), locked);
        assert!(set_slide_time(&deck.file(), "nope", 30).is_err());
    }

    #[test]
    fn a_time_that_is_no_number_counts_as_none() {
        let deck = TempDeck::new(&EDITED.replacen("id=\"b\"", "id=\"b\" data-time=\"soon\"", 1));
        assert_eq!(load(&deck.file()).unwrap().slides[1].time, 0);
    }

    #[test]
    fn narration_is_added_to_and_refused_on_locked_slides() {
        let deck = TempDeck::new(EDITED);
        let saved = append_slide_narration(&deck.file(), "b", "First.", true).unwrap();
        assert_eq!(saved.slides[1].narration, "First.");
        let saved = append_slide_narration(&deck.file(), "b", "Second.", false).unwrap();
        assert_eq!(saved.slides[1].narration, "First. Second.");
        assert!(!slide_locked(&deck.file(), "b").unwrap());

        set_slide_locked(&deck.file(), None, "b", true).unwrap();
        assert!(slide_locked(&deck.file(), "b").unwrap());
        let locked = deck.html();
        assert!(append_slide_narration(&deck.file(), "b", "No.", true).is_err());
        assert_eq!(deck.html(), locked);
    }

    #[test]
    fn the_narration_voice_and_language_are_kept_in_the_deck() {
        let deck = TempDeck::new(EDITED);
        let settings = |d: &Deck| (d.narration.voice.clone(), d.narration.language.clone());
        assert_eq!(
            settings(&load(&deck.file()).unwrap()),
            ("marin".into(), "en".into())
        );
        let voiced = set_narration_voice(&deck.file(), "coral").unwrap();
        assert_eq!(settings(&voiced), ("coral".into(), "en".into()));
        let spoken = set_narration_language(&deck.file(), "ko").unwrap();
        assert_eq!(settings(&spoken), ("coral".into(), "ko".into()));
        assert!(deck
            .html()
            .contains("<meta name=\"slopslide-narration-voice\" content=\"coral\">"));
        assert!(deck
            .html()
            .contains("<meta name=\"slopslide-narration-language\" content=\"ko\">"));
        // Setting it again replaces the tag.
        set_narration_voice(&deck.file(), "ash").unwrap();
        assert_eq!(deck.html().matches("slopslide-narration-voice").count(), 1);
        let html = deck.html();
        assert!(set_narration_voice(&deck.file(), "nobody").is_err());
        assert!(set_narration_language(&deck.file(), "xx").is_err());
        assert_eq!(deck.html(), html);
    }

    #[test]
    fn the_narration_provider_is_kept_in_the_deck_with_a_voice_it_has() {
        let deck = TempDeck::new(EDITED);
        let narration = |d: &Deck| d.narration.clone();
        set_narration_voice(&deck.file(), "coral").unwrap();
        // An ElevenLabs voice id is no voice of OpenAI, the default.
        assert!(set_narration_voice(&deck.file(), "JBFqnCBsd6RMkjVDRZzb").is_err());

        let eleven = narration(&set_narration_provider(&deck.file(), "elevenlabs").unwrap());
        assert_eq!(eleven.provider, "elevenlabs");
        // OpenAI's voice is replaced by ElevenLabs' default rather than left invalid.
        assert_eq!(eleven.voice, "JBFqnCBsd6RMkjVDRZzb");
        assert!(deck
            .html()
            .contains("<meta name=\"slopslide-narration-provider\" content=\"elevenlabs\">"));
        assert!(deck.html().contains(
            "<meta name=\"slopslide-narration-voice\" content=\"JBFqnCBsd6RMkjVDRZzb\">"
        ));
        // Any ElevenLabs voice id, such as the user's own.
        let own = set_narration_voice(&deck.file(), "abcdefghij1234567890").unwrap();
        assert_eq!(narration(&own).voice, "abcdefghij1234567890");
        assert!(set_narration_voice(&deck.file(), "coral").is_err());

        // Back to OpenAI, the default: no provider meta, and one of its voices.
        let openai = narration(&set_narration_provider(&deck.file(), "openai").unwrap());
        assert_eq!(
            (openai.provider.as_str(), openai.voice.as_str()),
            ("openai", "marin")
        );
        assert!(!deck.html().contains("slopslide-narration-provider"));
        let html = deck.html();
        assert!(set_narration_provider(&deck.file(), "acme").is_err());
        // The removed local model is no provider any more.
        assert!(set_narration_provider(&deck.file(), "local").is_err());
        assert_eq!(deck.html(), html);
    }

    #[test]
    fn load_reports_locked_slides() {
        let deck = TempDeck::new(&EDITED.replace(" id=\"a\"", " id=\"a\" data-locked"));
        assert_eq!(locked_flags(&load(&deck.file()).unwrap()), [true, false]);
    }

    const LOCKED: &str = "<html><head><title>Talk</title></head><body><main>\n<section class=\"slide\" id=\"a\" data-locked>A</section>\n<section class=\"slide\" id=\"b\">B</section>\n</main></body></html>";

    fn locked_flags(deck: &Deck) -> Vec<bool> {
        deck.slides.iter().map(|s| s.locked).collect()
    }

    #[test]
    fn locks_and_unlocks_slides_on_disk() {
        let deck = TempDeck::new(EDITED);
        let locked = set_slide_locked(&deck.file(), Some(&deck.session()), "b", true).unwrap();
        assert_eq!(locked_flags(&locked), [false, true]);
        assert!(deck
            .html()
            .contains("<section data-locked class=\"slide\" id=\"b\">B<"));
        let unlocked = set_slide_locked(&deck.file(), Some(&deck.session()), "b", false).unwrap();
        assert_eq!(locked_flags(&unlocked), [false, false]);
        assert_eq!(deck.html(), EDITED);
        assert!(set_slide_locked(&deck.file(), Some(&deck.session()), "zz", true).is_err());
    }

    #[test]
    fn the_editor_cannot_change_or_delete_a_locked_slide() {
        let deck = TempDeck::new(LOCKED);
        let base = load(&deck.file()).unwrap().slides[0].hash.clone();
        let markup = "<section class=\"slide\" id=\"a\" data-locked>mine</section>";
        let err = update_slide(&deck.file(), "a", markup, &base).unwrap_err();
        assert!(err.to_string().contains("locked"), "{err}");
        let err = delete_slides(&deck.file(), &ids(&["a"])).unwrap_err();
        assert!(err.to_string().contains("locked"), "{err}");
        assert_eq!(deck.html(), LOCKED);

        // Other slides, hiding, and moving it stay open.
        let base = load(&deck.file()).unwrap().slides[1].hash.clone();
        let other = "<section class=\"slide\" id=\"b\">B!</section>";
        update_slide(&deck.file(), "b", other, &base).unwrap();
        set_slides_hidden(&deck.file(), Some(&deck.session()), &ids(&["a"]), true).unwrap();
        let moved = reorder(&deck.file(), vec!["b".into(), "a".into()]).unwrap();
        assert_eq!(slide_ids(&moved.deck), ["b", "a"]);
        delete_slides(&deck.file(), &ids(&["b"])).unwrap();
    }

    #[test]
    fn source_edits_cannot_change_a_locked_slide() {
        let deck = TempDeck::new(LOCKED);
        let changed = LOCKED.replace(">A<", ">mine<");
        let err = save_source(&deck.file(), &changed, Some(LOCKED), false).unwrap_err();
        assert!(
            err.to_string()
                .contains("Locked slides cannot be changed: a"),
            "{err}"
        );
        let unlocked = LOCKED.replace(" data-locked", "");
        assert!(save_source(&deck.file(), &unlocked, Some(LOCKED), false).is_err());
        assert_eq!(deck.html(), LOCKED);

        // Changing the rest of the deck, or locking another slide, is fine.
        let other = LOCKED
            .replace(">B<", ">B!<")
            .replace("id=\"b\"", "id=\"b\" data-locked");
        save_source(&deck.file(), &other, Some(LOCKED), false).unwrap();
        assert_eq!(deck.html(), other);
        let crlf = other.replace('\n', "\r\n").replace(">B!<", ">B<");
        assert!(
            save_source(&deck.file(), &crlf, Some(&other), false).is_err(),
            "line endings alone are not a change, the text is"
        );
        let crlf = other.replace('\n', "\r\n");
        save_source(&deck.file(), &crlf, Some(&other), false).unwrap();
    }

    #[test]
    fn opening_a_deck_drops_a_stale_guard() {
        let deck = TempDeck::new(LOCKED);
        guard_locked(&deck.file(), &deck.session()).unwrap();
        open(&deck.file(), Some(&deck.session()), false).unwrap();
        assert_eq!(
            read_guard(&deck.file(), Some(&deck.session())).len(),
            1,
            "a running turn keeps its guard"
        );
        open(&deck.file(), Some(&deck.session()), true).unwrap();
        assert!(read_guard(&deck.file(), Some(&deck.session())).is_empty());
    }

    #[test]
    fn save_reports_missing_deck() {
        let deck = TempDeck::new(ORIGINAL);
        fs::remove_file(deck.0.join(DECK_FILE)).unwrap();
        assert!(save_source(&deck.file(), EDITED, Some(ORIGINAL), false).is_err());
        assert!(!deck.0.join(DECK_FILE).exists());
    }

    #[test]
    fn edit_base_ignores_line_endings() {
        assert!(same_text("<p>\r\n</p>\r\n", "<p>\n</p>\n"));
        assert!(same_text("", ""));
        assert!(!same_text("<p>a</p>", "<p>b</p>"));
        assert!(!same_text("<p>\n</p>", "<p>\n\n</p>"));
    }

    #[test]
    fn template_is_a_valid_empty_deck() {
        let deck = html::ensure_runtime(&html::set_title(DECK_TEMPLATE, "Hello"));
        assert!(html::find_slides(&deck).is_empty());
        assert_eq!(html::title(&deck).as_deref(), Some("Hello"));
        let (with_slide, id) = html::insert(&deck, None, BLANK_SLIDE, "slide").unwrap();
        assert_eq!(id, "slide");
        assert_eq!(html::find_slides(&with_slide).len(), 1);
    }

    /// A throwaway library folder.
    struct TempLib(TempDir);

    impl TempLib {
        fn new() -> Self {
            TempLib(TempDir::new("lib"))
        }
        fn add(&self, id: &str, html: &str) -> PathBuf {
            let dir = self.0.join(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(DECK_FILE), html).unwrap();
            dir
        }
    }

    const THREE: &str = "<html><head><title>Three</title></head><body><main class=\"deck\">\n  <section class=\"slide\" id=\"a\">A</section>\n  <section class=\"slide\" id=\"b\">B</section>\n  <section class=\"slide\" id=\"c\">C</section>\n</main></body></html>";

    fn slide_ids(deck: &Deck) -> Vec<&str> {
        deck.slides.iter().map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn resolve_accepts_nested_and_dot_paths() {
        let dir = Path::new("/tmp/deck");
        assert_eq!(
            resolve_in_deck(dir, "./assets/a b.png").unwrap(),
            dir.join("./assets/a b.png")
        );
        assert!(resolve_in_deck(dir, "deck.html").is_ok());
        assert!(resolve_in_deck(dir, "").is_err());
        assert!(resolve_in_deck(dir, "..").is_err());
    }

    #[test]
    fn deck_file_takes_absolute_paths_of_html_files() {
        let lib = TempLib::new();
        let talk = lib.add("talk", ORIGINAL).join(DECK_FILE);
        let other = lib.0.join("talk/q3.HTM");
        fs::write(&other, ORIGINAL).unwrap();
        fs::write(lib.0.join("notes.txt"), "x").unwrap();
        assert_eq!(deck_file(&talk.to_string_lossy()).unwrap(), talk);
        assert_eq!(deck_file(&other.to_string_lossy()).unwrap(), other);
        for bad in [
            "".to_string(),
            "talk/deck.html".into(),
            lib.0.join("notes.txt").to_string_lossy().into_owned(),
            lib.0.join("talk").to_string_lossy().into_owned(),
        ] {
            let err = deck_file(&bad).unwrap_err().to_string();
            assert!(err.contains("invalid deck id"), "{bad}: {err}");
        }
        let missing = lib.0.join("missing.html");
        let err = deck_file(&missing.to_string_lossy())
            .unwrap_err()
            .to_string();
        assert!(err.contains("deck not found"), "{err}");
    }

    #[test]
    fn a_location_that_takes_no_deck_is_named_in_the_error() {
        let lib = TempLib::new();
        // A file where the location should be: no folder can be made in it.
        let taken = lib.0.join("taken");
        fs::write(&taken, b"a file").unwrap();
        let error = create(&taken, "Talk", None).unwrap_err().to_string();
        assert!(
            error.starts_with(&format!("Cannot create the deck in {}: ", taken.display())),
            "{error}"
        );
        assert!(error.ends_with("Choose another location."), "{error}");
    }

    #[test]
    fn creates_decks_in_unique_slugged_folders() {
        let lib = TempLib::new();
        let first = create(&lib.0, "  Series A pitch!  ", None).unwrap();
        let file = lib.0.join("series-a-pitch").join(DECK_FILE);
        assert_eq!(Path::new(&first.id), file);
        assert_eq!(first.path, first.id);
        assert_eq!(first.title, "Series A pitch!");
        assert!(first.slides.is_empty());
        let folder_of = |deck: &Deck| {
            let file = PathBuf::from(&deck.id);
            folder(&file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        };
        let second = create(&lib.0, "Series A Pitch", None).unwrap();
        assert_eq!(folder_of(&second), "series-a-pitch-2");
        let untitled = create(&lib.0, "   ", None).unwrap();
        assert_eq!(
            (folder_of(&untitled).as_str(), untitled.title.as_str()),
            ("untitled-deck", "Untitled deck")
        );
        let symbols = create(&lib.0, "日本語", None).unwrap();
        assert_eq!(folder_of(&symbols), "untitled");
        assert_eq!(symbols.title, "日本語");

        let html = fs::read_to_string(&file).unwrap();
        assert!(html.contains("<title>Series A pitch!</title>"));
        assert!(
            html.contains("slopslide:runtime-js"),
            "created decks are normalized"
        );
    }

    #[test]
    fn normalize_writes_only_the_deck_file_and_is_idempotent() {
        let deck = TempDeck::new(&EDITED.replace(" id=\"b\"", ""));
        normalize(&deck.file()).unwrap();
        let entries: Vec<_> = fs::read_dir(&deck.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, [DECK_FILE], "nothing next to the deck");
        let once = deck.html();
        assert!(once.contains("id=\"slide-2\""));
        normalize(&deck.file()).unwrap();
        assert_eq!(deck.html(), once);
    }

    #[test]
    fn normalize_does_not_rewrite_an_already_tidy_deck() {
        let deck = TempDeck::new(ORIGINAL);
        normalize(&deck.file()).unwrap();
        let past = SystemTime::now() - std::time::Duration::from_secs(3600);
        let file = deck.0.join(DECK_FILE);
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(past)
            .unwrap();
        let modified = |file: &Path| fs::metadata(file).unwrap().modified().unwrap();
        let before = modified(&file);
        normalize(&deck.file()).unwrap();
        assert_eq!(
            modified(&file),
            before,
            "no write, so the watcher stays quiet"
        );
    }

    #[test]
    fn open_only_normalizes_when_asked() {
        let deck = TempDeck::new(&EDITED.replace(" id=\"b\"", ""));
        let raw = open(&deck.file(), Some(&deck.session()), false).unwrap();
        assert_eq!(slide_ids(&raw), ["a", "#2"]);
        assert!(!deck.html().contains("slopslide:runtime"));
        let tidy = open(&deck.file(), Some(&deck.session()), true).unwrap();
        assert_eq!(slide_ids(&tidy), ["a", "slide-2"]);
    }

    #[test]
    fn load_hashes_change_per_slide() {
        let deck = TempDeck::new(THREE);
        let before = load(&deck.file()).unwrap();
        assert_eq!(Path::new(&before.id), deck.file());
        assert_eq!(before.path, before.id);
        assert_eq!(before.title, "Three");
        fs::write(deck.0.join(DECK_FILE), THREE.replace(">B<", ">Bee<")).unwrap();
        let after = load(&deck.file()).unwrap();
        let changed: Vec<_> = before
            .slides
            .iter()
            .zip(&after.slides)
            .filter(|(a, b)| a.hash != b.hash)
            .map(|(a, _)| a.id.as_str())
            .collect();
        assert_eq!(changed, ["b"]);
        assert_eq!(before.shell_hash, after.shell_hash);

        fs::write(
            deck.0.join(DECK_FILE),
            THREE.replace("<head>", "<head><style>x</style>"),
        )
        .unwrap();
        let restyled = load(&deck.file()).unwrap();
        assert_ne!(before.shell_hash, restyled.shell_hash);
        assert!(before
            .slides
            .iter()
            .zip(&restyled.slides)
            .all(|(a, b)| a.hash == b.hash));
    }

    #[test]
    fn load_falls_back_to_the_file_name_for_the_title() {
        let lib = TempLib::new();
        let file = lib.add("my-talk", "<main></main>").join(DECK_FILE);
        assert_eq!(load(&file).unwrap().title, "my talk");
        let other = file.with_file_name("q3_numbers.html");
        fs::write(&other, "<main></main>").unwrap();
        assert_eq!(load(&other).unwrap().title, "q3 numbers");
    }

    #[test]
    fn deck_serializes_in_camel_case_for_the_frontend() {
        let deck = TempDeck::new(ORIGINAL);
        let json = serde_json::to_value(load(&deck.file()).unwrap()).unwrap();
        assert!(json["shellHash"].is_string());
        assert_eq!(json["slides"][0]["id"], "a");
        assert!(json["slides"][0]["hash"].is_string());
        assert_eq!(
            json["size"],
            serde_json::json!({"width":1920.0,"height":1080.0,"unit":"px","pixelWidth":1920,"pixelHeight":1080})
        );
    }

    fn marks(ids: &[&str]) -> Review {
        ids.iter()
            .map(|id| {
                let stroke = review::Stroke {
                    tool: review::InkTool::Highlighter,
                    color: "#facc15".into(),
                    points: vec![[0.25, 0.5], [0.75, 0.5]],
                };
                (id.to_string(), vec![stroke])
            })
            .collect()
    }

    #[test]
    fn review_marks_are_saved_in_the_deck_and_loaded_back() {
        let deck = TempDeck::new(THREE);
        save_review(&deck.file(), &marks(&["b", "gone"])).unwrap();
        let loaded = load(&deck.file()).unwrap();
        assert_eq!(
            loaded.review,
            marks(&["b"]),
            "marks of missing slides are dropped"
        );
        assert!(deck.html().contains(review::START));

        save_review(&deck.file(), &Review::new()).unwrap();
        assert_eq!(deck.html(), THREE, "clearing every mark removes the block");
    }

    fn notes(ids: &[&str]) -> Comments {
        ids.iter()
            .map(|id| {
                let comment = comments::Comment {
                    id: format!("on-{id}"),
                    text: "Bigger".into(),
                    x: 0.5,
                    y: 0.5,
                    target: None,
                    area: None,
                    time: None,
                };
                (id.to_string(), vec![comment])
            })
            .collect()
    }

    #[test]
    fn comments_are_saved_in_the_deck_and_loaded_back() {
        let deck = TempDeck::new(THREE);
        save_comments(&deck.file(), &notes(&["b", "gone"])).unwrap();
        assert_eq!(load(&deck.file()).unwrap().comments, notes(&["b"]));
        assert!(deck.html().contains(comments::START));
        save_comments(&deck.file(), &Comments::new()).unwrap();
        assert!(!deck.html().contains(comments::START));
    }

    #[test]
    fn normalizing_drops_marks_and_comments_of_slides_that_are_gone() {
        let html = comments::write(
            &review::write(THREE, &marks(&["a", "gone"])),
            &notes(&["b", "gone"]),
        );
        let deck = TempDeck::new(&html);
        normalize(&deck.file()).unwrap();
        let loaded = load(&deck.file()).unwrap();
        assert_eq!(loaded.review, marks(&["a"]));
        assert_eq!(loaded.comments, notes(&["b"]));
    }

    #[test]
    fn saving_unchanged_review_marks_leaves_the_file_alone() {
        let deck = TempDeck::new(THREE);
        save_review(&deck.file(), &marks(&["a"])).unwrap();
        let path = deck.0.join(DECK_FILE);
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        save_review(&deck.file(), &marks(&["a"])).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn review_marks_and_comments_leave_slide_and_shell_hashes_alone() {
        let deck = TempDeck::new(THREE);
        let before = load(&deck.file()).unwrap();
        save_review(&deck.file(), &marks(&["a", "c"])).unwrap();
        save_comments(&deck.file(), &notes(&["a", "c"])).unwrap();
        let after = load(&deck.file()).unwrap();
        assert_eq!(before.shell_hash, after.shell_hash);
        let hashes = |d: &Deck| d.slides.iter().map(|s| s.hash.clone()).collect::<Vec<_>>();
        assert_eq!(hashes(&after), hashes(&before));
    }

    #[test]
    fn rename_trims_and_escapes() {
        let deck = TempDeck::new(THREE);
        let renamed = rename(&deck.file(), "  R&D <2025>  ").unwrap();
        assert_eq!(renamed.title, "R&D <2025>");
        assert!(deck.html().contains("<title>R&amp;D &lt;2025&gt;</title>"));
        assert_eq!(slide_ids(&renamed), ["a", "b", "c"]);
    }

    #[test]
    fn reorder_persists_and_refuses_stale_orders() {
        let deck = TempDeck::new(THREE);
        let order = vec!["c".to_string(), "a".to_string(), "b".to_string()];
        assert_eq!(
            slide_ids(&reorder(&deck.file(), order).unwrap().deck),
            ["c", "a", "b"]
        );
        assert_eq!(slide_ids(&load(&deck.file()).unwrap()), ["c", "a", "b"]);
        let before = deck.html();
        let err = reorder(&deck.file(), vec!["a".into(), "b".into()]).unwrap_err();
        assert!(err.to_string().contains("try again"), "{err}");
        assert_eq!(deck.html(), before, "a refused edit writes nothing");
    }

    #[test]
    fn add_blank_inserts_after_the_given_slide() {
        let deck = TempDeck::new(THREE);
        let (after_a, id) = add_blank(&deck.file(), Some("a".into())).unwrap();
        assert_eq!(id, "slide");
        assert_eq!(slide_ids(&after_a), ["a", "slide", "b", "c"]);
        let (at_end, id) = add_blank(&deck.file(), None).unwrap();
        assert_eq!(id, "slide-2");
        assert_eq!(slide_ids(&at_end), ["a", "slide", "b", "c", "slide-2"]);
        assert!(deck
            .html()
            .contains("<section class=\"slide layout-blank\" id=\"slide\"></section>"));
        assert!(!deck.html().contains("Untitled slide"));
    }

    #[test]
    fn restores_slides_from_an_earlier_version() {
        let deck = TempDeck::new(THREE);
        let version = deck.html();
        let edited = THREE
            .replace(">A<", ">A edited<")
            .replace(">B<", ">B edited<");
        fs::write(deck.file(), &edited).unwrap();
        let restored = restore_slides(&deck.file(), &version, &ids(&["a", "gone"])).unwrap();
        assert!(deck.html().contains(">A</section>"));
        assert!(
            deck.html().contains(">B edited<"),
            "other slides keep their edits"
        );
        assert_eq!(slide_ids(&restored), ["a", "b", "c"]);
        fs::write(
            deck.file(),
            edited.replace("id=\"b\"", "id=\"b\" data-locked"),
        )
        .unwrap();
        assert!(restore_slides(&deck.file(), &version, &ids(&["b"])).is_err());
    }

    fn ids(slides: &[&str]) -> Vec<String> {
        slides.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn rail_edits_change_many_slides_in_one_write() {
        let deck = TempDeck::new(THREE);
        let hidden = set_slides_hidden(&deck.file(), None, &ids(&["a", "c"]), true).unwrap();
        assert_eq!(
            hidden
                .deck
                .slides
                .iter()
                .map(|s| s.hidden)
                .collect::<Vec<_>>(),
            [true, false, true]
        );
        let copied = duplicate_slides(&deck.file(), &ids(&["a", "c"])).unwrap();
        assert_eq!(copied.created, ["a-copy", "c-copy"]);
        assert_eq!(slide_ids(&copied.deck), ["a", "a-copy", "b", "c", "c-copy"]);
        assert_eq!(
            deck.html().matches(">C</section>").count(),
            2,
            "copies the markup"
        );
        let deleted = delete_slides(&deck.file(), &ids(&["a", "b"])).unwrap();
        assert_eq!(slide_ids(&deleted.deck), ["a-copy", "c", "c-copy"]);
    }

    #[test]
    fn a_rail_edit_is_undone_by_saving_the_source_before_it_back() {
        let deck = TempDeck::new(THREE);
        save_review(&deck.file(), &marks(&["a", "b"])).unwrap();
        let before = deck.html();
        delete_slides(&deck.file(), &ids(&["b"])).unwrap();
        let after = deck.html();

        let restored = save_source(&deck.file(), &before, Some(&after), false).unwrap();
        assert_eq!(slide_ids(&restored), ["a", "b", "c"]);
        assert_eq!(restored.review, marks(&["a", "b"]));
        assert_eq!(deck.html(), before);

        reorder(&deck.file(), ids(&["c", "b", "a"])).unwrap();
        let moved = deck.html();
        set_slide_notes(&deck.file(), "a", "Changed since").unwrap();
        assert!(
            save_source(&deck.file(), &before, Some(&moved), false).is_err(),
            "an undo refuses to overwrite what came after the edit"
        );
    }

    #[test]
    fn a_rail_delete_with_a_locked_or_missing_slide_changes_nothing() {
        let deck = TempDeck::new(THREE);
        set_slide_locked(&deck.file(), None, "b", true).unwrap();
        let before = deck.html();
        let err = delete_slides(&deck.file(), &ids(&["a", "b"])).unwrap_err();
        assert!(err.to_string().contains("locked"), "{err}");
        assert!(delete_slides(&deck.file(), &ids(&["a", "nope"])).is_err());
        assert!(set_slides_hidden(&deck.file(), None, &ids(&["a", "nope"]), true).is_err());
        assert!(duplicate_slides(&deck.file(), &ids(&["a", "nope"])).is_err());
        assert_eq!(deck.html(), before);
    }

    #[test]
    fn notes_are_loaded_saved_and_refused_on_locked_slides() {
        let deck = TempDeck::new(EDITED);
        let notes = |d: &Deck| d.slides.iter().map(|s| s.notes.clone()).collect::<Vec<_>>();
        assert_eq!(notes(&load(&deck.file()).unwrap()), ["", ""]);
        let saved = set_slide_notes(&deck.file(), "b", "Mention the budget.").unwrap();
        assert_eq!(notes(&saved), ["", "Mention the budget."]);
        assert_eq!(saved.slides[1].narration, "");
        assert!(deck
            .html()
            .contains("<aside class=\"notes\">Mention the budget.</aside>"));
        assert_eq!(
            notes(&set_slide_notes(&deck.file(), "b", "").unwrap()),
            ["", ""]
        );
        assert_eq!(deck.html(), EDITED);

        set_slide_locked(&deck.file(), None, "a", true).unwrap();
        let locked = deck.html();
        let err = set_slide_notes(&deck.file(), "a", "No").unwrap_err();
        assert!(err.to_string().contains("locked"), "{err}");
        assert_eq!(deck.html(), locked);
    }

    #[test]
    fn deleting_a_slide_drops_its_review_marks_and_comments() {
        let deck = TempDeck::new(THREE);
        save_review(&deck.file(), &marks(&["a", "b"])).unwrap();
        save_comments(&deck.file(), &notes(&["a", "b"])).unwrap();
        let deleted = delete_slides(&deck.file(), &ids(&["b"])).unwrap();
        assert_eq!(deleted.deck.review, marks(&["a"]));
        assert_eq!(deleted.deck.comments, notes(&["a"]));
        let loaded = load(&deck.file()).unwrap();
        assert_eq!(
            (loaded.review, loaded.comments),
            (marks(&["a"]), notes(&["a"]))
        );

        delete_slides(&deck.file(), &ids(&["a"])).unwrap();
        assert!(
            !deck.html().contains(review::START),
            "deleting the last marked slide removes the block"
        );
    }

    #[test]
    fn the_teleprompter_example_lints_clean_and_has_a_script_to_follow() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/teleprompter/deck.html");
        let issues = lint(&file, None).unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        let deck = load(&file).unwrap();
        assert_eq!(deck.slides.len(), 8);
        let slide = |id: &str| deck.slides.iter().find(|s| s.id == id).unwrap();
        assert!(slide("origin").narration.contains("\n\n"));
        assert!(slide("notes-only").narration.is_empty());
        assert!(!slide("notes-only").notes.is_empty());
        assert!(slide("end").notes.is_empty());
    }

    #[test]
    fn lint_checks_assets_on_disk() {
        let deck = TempDeck::new(
            "<!DOCTYPE html><html><head><title>T</title></head><body><main class=\"deck\"><section class=\"slide\" id=\"a\"><img src=\"assets/my%20dot.png\" alt=\"\"><img src=\"assets/missing.png\" alt=\"\"><img src=\"assets/../deck.html\" alt=\"\"></section></main></body></html>",
        );
        fs::create_dir_all(deck.0.join("assets")).unwrap();
        fs::write(deck.0.join("assets/my dot.png"), [0]).unwrap();
        let missing: Vec<_> = lint(&deck.file(), Some(&deck.session()))
            .unwrap()
            .into_iter()
            .filter(|i| i.rule == "missing-asset")
            .map(|i| i.message)
            .collect();
        assert_eq!(missing.len(), 2, "{missing:?}");
        assert!(missing[0].contains("assets/missing.png"));
        assert!(
            missing[1].contains("assets/../deck.html"),
            "escaping paths count as missing"
        );
        assert!(lint(&deck.0.join("nope"), None).is_err());
    }

    #[test]
    fn export_keeps_shared_heroes_and_the_motion_player() {
        let deck = TempDeck::new(
            r#"<html><head></head><body><main class="deck"><section class="slide" id="a"><img data-morph="hero" src="assets/dot.png"></section><section class="slide" id="b"><img data-morph="hero" src="assets/dot.png"></section></main></body></html>"#,
        );
        fs::create_dir_all(deck.0.join("assets")).unwrap();
        fs::write(deck.0.join("assets/dot.png"), [0x89, b'P', b'N', b'G']).unwrap();
        let dest = deck.0.join("motion.html");
        export(&deck.file(), &dest).unwrap();
        let out = fs::read_to_string(dest).unwrap();
        assert_eq!(out.matches(r#"data-morph="hero""#).count(), 2);
        assert_eq!(out.matches("src=\"data:image/png;base64,").count(), 2);
        assert!(out.contains("document.startViewTransition(update)"));
        assert!(out.contains("::view-transition-group(*)"));
        assert!(!out.contains("src=\"assets/dot.png\""));
    }

    #[test]
    fn export_inlines_assets_and_installs_the_runtime() {
        let deck = TempDeck::new(
            "<html><head></head><body><main class=\"deck\"><section class=\"slide\" id=\"a\"><img src=\"assets/dot.png\"><img src=\"assets/missing.png\"><img src=\"assets/../../escape.png\"></section></main></body></html>",
        );
        fs::create_dir_all(deck.0.join("assets")).unwrap();
        fs::write(deck.0.join("assets/dot.png"), [0x89, b'P', b'N', b'G']).unwrap();
        let dest = deck.0.join("out.html");
        export(&deck.file(), &dest).unwrap();
        let out = fs::read_to_string(&dest).unwrap();
        assert!(
            out.contains("src=\"data:image/png;base64,iVBORw==\""),
            "{out}"
        );
        assert!(
            out.contains("src=\"assets/missing.png\""),
            "missing assets are left as-is"
        );
        assert!(
            out.contains("src=\"assets/../../escape.png\""),
            "escaping paths are not read"
        );
        assert!(out.contains("slopslide:runtime-js"));
        assert!(
            !deck.html().contains("data:"),
            "the deck itself is unchanged"
        );
    }

    #[test]
    fn named_decks_resolve_their_own_assets_and_reject_shared_parent_images() {
        let deck = TempDeck::new(ORIGINAL);
        fs::create_dir_all(deck.0.join("assets")).unwrap();
        fs::write(deck.0.join("assets/x.png"), "png").unwrap();
        let file = deck.0.join("q3.html");
        fs::write(&file, "<html><body><main class=\"deck\"><section class=\"slide\" id=\"a\"><img src=\"assets/x.png\" alt=\"X\"><img src=\"../shared/x.png\" alt=\"X\"></section></main></body></html>").unwrap();
        let issues = lint(&file, None).unwrap();
        assert!(!issues.iter().any(|i| i.rule == "missing-asset"));
        assert!(issues.iter().any(|i| i.rule == "asset-outside-deck"));
    }

    const SECTIONED: &str = "<html><head><title>S</title></head><body><main class=\"deck\">\n  <section class=\"slide\" id=\"a\">A</section>\n  <div class=\"deck-section\" data-title=\"Part two\"></div>\n  <section class=\"slide\" id=\"b\">B</section>\n  <section class=\"slide\" id=\"c\">C</section>\n</main></body></html>";

    fn sections(deck: &Deck) -> Vec<(usize, &str, usize)> {
        deck.sections
            .iter()
            .map(|s| (s.index, s.title.as_str(), s.before))
            .collect()
    }

    #[test]
    fn load_lists_sections_without_counting_them_as_slides() {
        let deck = TempDeck::new(SECTIONED);
        let loaded = load(&deck.file()).unwrap();
        assert_eq!(slide_ids(&loaded), ["a", "b", "c"]);
        assert_eq!(sections(&loaded), [(0, "Part two", 1)]);
        assert!(load(&TempDeck::new(THREE).file())
            .unwrap()
            .sections
            .is_empty());
        let json = serde_json::to_value(&loaded).unwrap();
        assert_eq!(json["sections"][0]["title"], "Part two");
        assert_eq!(json["sections"][0]["before"], 1);
    }

    #[test]
    fn adds_renames_and_deletes_sections() {
        let deck = TempDeck::new(THREE);
        let added = add_section(&deck.file(), Some("c".into()), "Finale").unwrap();
        assert_eq!(sections(&added), [(0, "Finale", 2)]);
        let added = add_section(&deck.file(), Some("a".into()), "Start").unwrap();
        assert_eq!(sections(&added), [(0, "Start", 0), (1, "Finale", 2)]);
        let renamed = rename_section(&deck.file(), 1, "The end").unwrap();
        assert_eq!(sections(&renamed), [(0, "Start", 0), (1, "The end", 2)]);
        let removed = delete_section(&deck.file(), 0).unwrap();
        assert_eq!(sections(&removed), [(0, "The end", 2)]);
        assert_eq!(slide_ids(&removed), ["a", "b", "c"]);
        assert!(delete_section(&deck.file(), 4).is_err());
        assert!(rename_section(&deck.file(), 4, "x").is_err());
        assert!(add_section(&deck.file(), Some("zzz".into()), "x").is_err());
    }

    #[test]
    fn section_edits_do_not_reload_slide_previews() {
        let deck = TempDeck::new(SECTIONED);
        let before = load(&deck.file()).unwrap();
        let renamed = rename_section(&deck.file(), 0, "Renamed").unwrap();
        assert_eq!(before.shell_hash, renamed.shell_hash);
        assert!(before
            .slides
            .iter()
            .zip(&renamed.slides)
            .all(|(a, b)| a.hash == b.hash));
    }

    #[test]
    fn reorder_slides_and_sections_together() {
        let deck = TempDeck::new(SECTIONED);
        let order = ["a", "b", "section:0", "c"].map(String::from).to_vec();
        let out = reorder(&deck.file(), order).unwrap().deck;
        assert_eq!(slide_ids(&out), ["a", "b", "c"]);
        assert_eq!(sections(&out), [(0, "Part two", 2)]);
        assert!(reorder(&deck.file(), vec!["a".into(), "b".into(), "c".into()]).is_err());
    }

    #[test]
    fn export_holds_the_whole_deck_as_it_is() {
        let deck = TempDeck::new(crate::export_snapshot::tests::DECK);
        let whole = deck.0.join("whole.html");
        export(&deck.file(), &whole).unwrap();
        let out = fs::read_to_string(&whole).unwrap();
        let slides = html::find_slides(&out);
        assert_eq!(slides.len(), 4, "hidden slides too");
        assert_eq!(
            slides.iter().filter(|s| s.hidden.is_some()).count(),
            2,
            "as hidden as they are"
        );
        assert_eq!(html::find_sections(&out).len(), 3);
        assert!(out.contains("<aside class=\"narration\">Spoken</aside>"));
        assert_eq!(
            out,
            html::ensure_runtime(crate::export_snapshot::tests::DECK)
        );
    }

    #[test]
    fn export_keeps_section_markers_for_the_player_to_hide() {
        let deck = TempDeck::new(SECTIONED);
        let dest = deck.0.join("out.html");
        export(&deck.file(), &dest).unwrap();
        let exported = fs::read_to_string(dest).unwrap();
        assert!(exported.contains("data-title=\"Part two\""));
        assert!(exported.contains(".deck > .deck-section"));
    }

    #[test]
    fn creates_decks_from_a_template() {
        let lib = TempLib::new();
        let source = include_str!("../templates/meridian.html");
        let deck = create(
            &lib.0,
            "Board update",
            Some(TemplateSource {
                id: "meridian",
                html: source,
            }),
        )
        .unwrap();
        assert_eq!(deck.title, "Board update");
        assert_eq!(deck.template.as_deref(), Some("meridian"));
        assert!(deck.slides.is_empty());
        let html = fs::read_to_string(PathBuf::from(&deck.id)).unwrap();
        assert!(
            html.contains("Hanken Grotesk"),
            "takes the template's styles"
        );
        assert_eq!(lint(Path::new(&deck.id), None).unwrap(), vec![]);
        assert_eq!(create(&lib.0, "Plain", None).unwrap().template, None);
    }

    #[test]
    fn applies_a_template_to_an_empty_deck_only() {
        let lib = TempLib::new();
        let deck = create(&lib.0, "Pitch", None).unwrap();
        let dir = PathBuf::from(&deck.id);
        let source = include_str!("../templates/obsidian.html");
        let template = || TemplateSource {
            id: "obsidian",
            html: source,
        };
        let styled = apply_template(&dir, template(), |_| None).unwrap();
        assert_eq!(styled.template.as_deref(), Some("obsidian"));
        assert_eq!(styled.title, "Pitch", "keeps the deck's title");
        assert!(read_html(&dir).unwrap().contains("Geist"));

        let (with_slide, _) = add_blank(&dir, None).unwrap();
        assert_eq!(with_slide.slides.len(), 1);
        let before = read_html(&dir).unwrap();
        assert!(apply_template(&dir, template(), |_| None).is_err());
        assert_eq!(read_html(&dir).unwrap(), before);
    }

    #[test]
    fn sets_the_slide_size_and_refreshes_the_runtime() {
        let lib = TempLib::new();
        let deck = create(&lib.0, "Poster", None).unwrap();
        assert_eq!(deck.size, SizeInfo::from(SlideSize::default()));
        let dir = PathBuf::from(&deck.id);
        add_blank(&dir, None).unwrap();

        let a4 = SlideSize::parse("21x29.7cm").unwrap();
        let resized = set_slide_size(&dir, a4).unwrap();
        assert_eq!(resized.size.size, a4);
        assert_eq!(
            (resized.size.pixel_width, resized.size.pixel_height),
            (794, 1123)
        );
        assert_eq!(resized.slides.len(), 1, "keeps the slides");
        let html = read_html(&dir).unwrap();
        assert!(html.contains("<meta name=\"slopslide-size\" content=\"21x29.7cm\">"));
        assert!(
            html.contains("--slop-w: 794px;"),
            "the stage takes the new size"
        );
        assert!(!html.contains("--slop-w: 1920px;"));
        assert_eq!(lint(&dir, None).unwrap(), vec![]);
        assert_eq!(load(&dir).unwrap().size, resized.size);

        // Back to the default: the meta goes away again.
        let back = set_slide_size(&dir, SlideSize::default()).unwrap();
        assert_eq!(back.size, SizeInfo::from(SlideSize::default()));
        let html = read_html(&dir).unwrap();
        assert!(!html.contains("<meta name=\"slopslide-size\""));
        assert!(html.contains("--slop-w: 1920px;"));

        let tiny = SlideSize {
            width: 10.0,
            ..SlideSize::default()
        };
        assert!(set_slide_size(&dir, tiny).is_err());
        assert_eq!(read_html(&dir).unwrap(), html, "a bad size changes nothing");
    }

    #[test]
    fn the_instructions_for_the_agent_are_kept_in_the_deck() {
        let deck = TempDeck::new(EDITED);
        let loaded = load(&deck.file()).unwrap();
        assert_eq!(loaded.instructions, None);
        assert_eq!(instructions(&deck.file()), None);

        let text = "Use British spelling.\n\n- \"Quote\" sources & no <b>bold</b>";
        let saved = set_instructions(&deck.file(), &format!("  {text}\r\n")).unwrap();
        assert_eq!(saved.instructions.as_deref(), Some(text));
        assert_eq!(saved.shell_hash, loaded.shell_hash, "no slide reloads");
        assert_eq!(saved.slides.len(), 2);
        assert!(deck.html().contains(
            "<title>Talk</title>\n  <meta name=\"slopslide-instructions\" content=\"Use British spelling.\n\n- &quot;Quote&quot; sources &amp; no &lt;b&gt;bold&lt;/b&gt;\">"
        ));
        // As the file has them now, for the turn that starts next.
        assert_eq!(instructions(&deck.file()).as_deref(), Some(text));
        assert_eq!(
            load(&deck.file()).unwrap().instructions.as_deref(),
            Some(text)
        );

        let saved = set_instructions(&deck.file(), "Other ones.").unwrap();
        assert_eq!(saved.instructions.as_deref(), Some("Other ones."));
        assert_eq!(deck.html().matches("slopslide-instructions").count(), 1);

        // Too long: refused, and the deck stays as it was.
        let before = deck.html();
        let long = "x".repeat(crate::settings::MAX_INSTRUCTIONS + 1);
        let error = set_instructions(&deck.file(), &long).unwrap_err();
        assert!(error.to_string().contains("at most 20000"), "{error}");
        assert_eq!(deck.html(), before);

        // Blank text removes them, and the file is as it was before any.
        assert_eq!(
            set_instructions(&deck.file(), " \n").unwrap().instructions,
            None
        );
        assert_eq!(deck.html(), EDITED);
        // Not a deck file: none.
        assert_eq!(instructions(deck.file().parent().unwrap()), None);
    }

    #[test]
    fn a_template_gives_its_instructions_to_decks_without_their_own() {
        let lib = TempLib::new();
        let guided = html::set_instructions(
            include_str!("../templates/meridian.html"),
            Some("White, ink and one blue.\nNo more than six words a headline."),
        );
        let template = || TemplateSource {
            id: "meridian",
            html: &guided,
        };
        // A new deck from the template starts with the template's.
        let made = create(&lib.0, "Guided", Some(template())).unwrap();
        assert_eq!(
            made.instructions.as_deref(),
            Some("White, ink and one blue.\nNo more than six words a headline.")
        );
        assert_eq!(lint(Path::new(&made.id), None).unwrap(), vec![]);

        // So does an empty deck that takes its style, unless it has its own.
        let plain = create(&lib.0, "Plain", None).unwrap();
        let styled = apply_template(Path::new(&plain.id), template(), |_| None).unwrap();
        assert!(styled.instructions.unwrap().starts_with("White, ink"));
        let own = create(&lib.0, "Own", None).unwrap();
        set_instructions(Path::new(&own.id), "Mine & only mine.").unwrap();
        let styled = apply_template(Path::new(&own.id), template(), |_| None).unwrap();
        assert_eq!(styled.template.as_deref(), Some("meridian"));
        assert_eq!(styled.instructions.as_deref(), Some("Mine & only mine."));
        let html = read_html(Path::new(&own.id)).unwrap();
        assert_eq!(html.matches("slopslide-instructions").count(), 1);
        assert_eq!(lint(Path::new(&own.id), None).unwrap(), vec![]);

        // A template without any leaves a deck's own alone, and adds none.
        let bare = || TemplateSource {
            id: "meridian",
            html: include_str!("../templates/meridian.html"),
        };
        let kept = apply_template(Path::new(&own.id), bare(), |_| None).unwrap();
        assert_eq!(kept.instructions.as_deref(), Some("Mine & only mine."));
        let none = create(&lib.0, "None", Some(bare())).unwrap();
        assert_eq!(none.instructions, None);
    }

    #[test]
    fn a_new_style_replaces_the_instructions_of_the_one_before() {
        let lib = TempLib::new();
        let meridian = html::set_instructions(
            include_str!("../templates/meridian.html"),
            Some("White, ink and one blue."),
        );
        let obsidian_guided = html::set_instructions(
            include_str!("../templates/obsidian.html"),
            Some("Blue on black."),
        );
        // What each template has, as the app looks it up by the deck's template id.
        let instructions_of = |id: &str| match id {
            "meridian" => html::instructions(&meridian),
            "obsidian" => html::instructions(&obsidian_guided),
            _ => None,
        };
        let made = create(
            &lib.0,
            "Restyled",
            Some(TemplateSource {
                id: "meridian",
                html: &meridian,
            }),
        )
        .unwrap();
        let file = PathBuf::from(&made.id);
        assert_eq!(
            made.instructions.as_deref(),
            Some("White, ink and one blue.")
        );
        // Meridian's instructions were never the deck's own: Obsidian's take their place.
        let obsidian = || TemplateSource {
            id: "obsidian",
            html: &obsidian_guided,
        };
        let styled = apply_template(&file, obsidian(), instructions_of).unwrap();
        assert_eq!(styled.template.as_deref(), Some("obsidian"));
        assert_eq!(styled.instructions.as_deref(), Some("Blue on black."));
        // Once the user changed them they are the deck's, and stay.
        set_instructions(&file, "Blue on black.\nNo more than five slides.").unwrap();
        let back = TemplateSource {
            id: "meridian",
            html: &meridian,
        };
        let styled = apply_template(&file, back, instructions_of).unwrap();
        assert_eq!(
            styled.instructions.as_deref(),
            Some("Blue on black.\nNo more than five slides.")
        );
        // A template without any takes the inherited ones away with the style.
        let made = create(
            &lib.0,
            "Plainer",
            Some(TemplateSource {
                id: "meridian",
                html: &meridian,
            }),
        )
        .unwrap();
        let bare = TemplateSource {
            id: "obsidian",
            html: include_str!("../templates/obsidian.html"),
        };
        let styled = apply_template(Path::new(&made.id), bare, instructions_of).unwrap();
        assert_eq!(styled.instructions, None);
    }

    #[test]
    fn the_instructions_tag_has_a_revision_of_its_own() {
        let deck = TempDeck::new(EDITED);
        let none = load(&deck.file()).unwrap();
        assert_eq!(none.instructions_rev, "");
        let set = set_instructions(&deck.file(), "Be brief.").unwrap();
        assert_ne!(set.instructions_rev, "");
        assert_eq!(set.shell_hash, none.shell_hash);
        let changed = set_instructions(&deck.file(), "Be thorough.").unwrap();
        assert_ne!(changed.instructions_rev, set.instructions_rev);
        // An empty tag reads as no instructions, but is there for the lint to see; so is one
        // that moved.
        let empty = EDITED.replace(
            "<title>Talk</title>",
            "<title>Talk</title><meta name=\"slopslide-instructions\" content=\"\">",
        );
        fs::write(deck.file(), &empty).unwrap();
        let loaded = load(&deck.file()).unwrap();
        assert_eq!(loaded.instructions, None);
        assert_ne!(loaded.instructions_rev, "");
        assert_eq!(loaded.shell_hash, none.shell_hash);
        let moved = empty.replace("<head><title>", "<head> <title>");
        fs::write(deck.file(), &moved).unwrap();
        assert_ne!(
            load(&deck.file()).unwrap().instructions_rev,
            loaded.instructions_rev
        );
        assert_eq!(
            set_instructions(&deck.file(), "").unwrap().instructions_rev,
            ""
        );
    }

    #[test]
    fn instructions_too_long_to_be_written_in_the_app_are_not_sent() {
        let max = crate::settings::MAX_INSTRUCTIONS;
        let deck = TempDeck::new(&html::set_instructions(EDITED, Some(&"é".repeat(max))));
        assert_eq!(
            instructions(&deck.file()).map(|t| t.chars().count()),
            Some(max)
        );
        fs::write(
            deck.file(),
            html::set_instructions(EDITED, Some(&"x".repeat(max + 1))),
        )
        .unwrap();
        assert_eq!(instructions(&deck.file()), None);
        // The deck's settings still show them, to be shortened there.
        assert!(load(&deck.file()).unwrap().instructions.is_some());
        // Line ends count once, as the settings count theirs.
        let lines = format!("{}\r\n{}", "x".repeat(max - 2), "y");
        assert!(set_instructions(&deck.file(), &lines).is_ok());
    }

    #[test]
    fn applying_a_template_keeps_a_chosen_slide_size() {
        let lib = TempLib::new();
        let source = include_str!("../templates/meridian.html");
        let template = || TemplateSource {
            id: "meridian",
            html: source,
        };
        let deck = create(&lib.0, "Square", None).unwrap();
        let dir = PathBuf::from(&deck.id);
        let square = SlideSize::parse("1080x1080").unwrap();
        set_slide_size(&dir, square).unwrap();
        let styled = apply_template(&dir, template(), |_| None).unwrap();
        assert_eq!(styled.template.as_deref(), Some("meridian"));
        assert_eq!(styled.size.size, square);
        assert!(read_html(&dir).unwrap().contains("--slop-h: 1080px;"));
        assert!(read_html(&dir).unwrap().contains("--slop-w: 1080px;"));
        assert_eq!(lint(&dir, None).unwrap(), vec![]);

        // A portrait template gives its size to a deck that never picked one.
        let portrait = html::set_slide_size(source, SlideSize::parse("1080x1350").unwrap());
        let plain = create(&lib.0, "Plain", None).unwrap();
        let styled = apply_template(
            Path::new(&plain.id),
            TemplateSource {
                id: "meridian",
                html: &portrait,
            },
            |_| None,
        )
        .unwrap();
        assert_eq!(
            (styled.size.pixel_width, styled.size.pixel_height),
            (1080, 1350)
        );
    }

    #[test]
    fn adds_slides_from_a_template() {
        let deck = TempDeck::new(THREE);
        let source = include_str!("../templates/broadsheet.html");
        let (after_a, id) =
            add_template_slide(&deck.file(), Some("a".into()), source, "quote").unwrap();
        assert_eq!(id, "quote");
        assert_eq!(slide_ids(&after_a), ["a", "quote", "b", "c"]);
        assert!(deck.html().contains("layout-quote"));
        let (at_end, second) = add_template_slide(&deck.file(), None, source, "quote").unwrap();
        assert_eq!(second, "quote-2");
        assert_eq!(slide_ids(&at_end).last(), Some(&"quote-2"));
        assert!(add_template_slide(&deck.file(), None, source, "nope").is_err());
        assert_eq!(blocks(&deck.file()), []);

        // A template made of a deck with a slide pasted from another deck: that slide comes
        // with the block it is styled by, once, and the others without.
        let css = "    .slide.pasted-3f9a2c { color: red; }";
        let template = html::insert_pasted_block(source, "pasted-3f9a2c", css).unwrap();
        let template = template.replace(
            "class=\"slide layout-quote\"",
            "class=\"slide pasted-3f9a2c layout-quote-3f9a2c\"",
        );
        assert_eq!(
            html::pasted_class(html::slide_markup(&template, "quote").unwrap()).as_deref(),
            Some("pasted-3f9a2c")
        );
        add_template_slide(&deck.file(), None, &template, "title").unwrap();
        assert_eq!(blocks(&deck.file()), []);
        let block = [("pasted-3f9a2c".to_string(), format!("\n{css}\n  "))];
        for _ in 0..2 {
            let (added, id) = add_template_slide(&deck.file(), None, &template, "quote").unwrap();
            let slide = added.slides.iter().find(|s| s.id == id).unwrap();
            assert_eq!(slide.pasted.as_deref(), Some("pasted-3f9a2c"));
            assert_eq!(blocks(&deck.file()), block);
        }

        // A block that styles more than its slides stays in the template: the slide comes
        // without, and the lint says what it is missing.
        let loose = template.replace(css, "    .slide { color: red; }");
        let other = TempDeck::new(THREE);
        let (added, id) = add_template_slide(&other.file(), None, &loose, "quote").unwrap();
        let slide = added.slides.iter().find(|s| s.id == id).unwrap();
        assert_eq!(slide.pasted.as_deref(), Some("pasted-3f9a2c"));
        assert_eq!(blocks(&other.file()), []);
        assert!(!other.html().contains(".slide { color: red; }"));
    }

    /// The slide's hash, as the frontend has it from the deck it was last given.
    fn hash_of(deck: &Deck, slide: &str) -> String {
        let slide = deck.slides.iter().find(|s| s.id == slide).unwrap();
        slide.hash.clone()
    }

    #[test]
    fn a_save_and_what_the_frontend_asks_after_it_parse_the_deck_twice_at_most() {
        let deck = TempDeck::new(&html::fixtures::big_deck(6));
        let file = deck.file();
        let before = parses();
        let opened = load(&file).unwrap();
        assert_eq!(parses() - before, 1);

        // One save of one slide, then what the frontend asks for after it.
        let before = (parses(), html::scans());
        let markup = "<section class=\"slide\" id=\"slide-2\"><h1>Edited</h1><aside class=\"narration\">Said.</aside></section>";
        let (saved, _) =
            update_slide(&file, "slide-2", markup, &hash_of(&opened, "slide-2")).unwrap();
        let loaded = load(&file).unwrap();
        let issues = lint(&file, None).unwrap();
        let audio = narration::statuses(&file, &load(&file).unwrap());
        let found = find_text(&file, "edited", find::Options::default()).unwrap();
        let source = slide_source(&file, "slide-2").unwrap();
        assert!(
            parses() - before.0 <= 2,
            "parsed {} times",
            parses() - before.0
        );
        // The deck as written is parsed once; the edited markup is scanned to check it is
        // the slide. The deck as it was came from the cache.
        assert_eq!(parses() - before.0, 1);
        assert_eq!(html::scans() - before.1, 2);

        assert_eq!(saved.slides[2].narration, "Said.");
        assert_eq!(hash_of(&loaded, "slide-2"), hash_of(&saved, "slide-2"));
        assert_ne!(hash_of(&saved, "slide-2"), hash_of(&opened, "slide-2"));
        assert_eq!(saved.shell_hash, opened.shell_hash);
        assert_eq!((audio.len(), found.len()), (6, 1));
        assert_eq!(
            (source.markup.as_str(), source.hash),
            (markup, hash_of(&saved, "slide-2"))
        );
        assert!(
            issues.iter().all(|i| i.rule != "unclosed-tag"),
            "{issues:?}"
        );
        assert!(deck.html().contains("<h1>Edited</h1>"));
    }

    #[test]
    fn a_change_made_outside_the_app_is_loaded_and_edited_not_the_deck_remembered() {
        let deck = TempDeck::new(THREE);
        let file = deck.file();
        assert_eq!(slide_ids(&load(&file).unwrap()), ["a", "b", "c"]);
        // Of the same length, right after: nothing but its text tells it from the last.
        let outside = THREE.replace(">B<", ">X<");
        fs::write(&file, &outside).unwrap();
        let loaded = load(&file).unwrap();
        assert_ne!(
            hash_of(&loaded, "b"),
            html::content_hash("<section class=\"slide\" id=\"b\">B</section>")
        );
        // An edit starts from it: the outside change stays, and a stale base is refused.
        let renamed = rename(&file, "Renamed").unwrap();
        assert_eq!(renamed.title, "Renamed");
        assert!(deck.html().contains(">X<"));
        fs::write(&file, THREE).unwrap();
        let stale = hash_of(&loaded, "b");
        let markup = "<section class=\"slide\" id=\"b\">Mine</section>";
        assert!(update_slide(&file, "b", markup, &stale).is_err());
        assert_eq!(deck.html(), THREE);
    }

    #[test]
    fn the_deck_parsed_once_is_the_deck_each_question_by_itself_gives() {
        let source = html::fixtures::big_deck(4)
            .replace("<title>Big deck</title>", "<title>Big deck</title>\n  <meta name=\"slopslide-template\" content=\"meridian\">\n  <meta name=\"slopslide-narration-language\" content=\"de\">")
            .replace("id=\"slide-1\"", "id=\"slide-1\" data-hidden data-locked data-duration=\"4.5\" data-narration-start=\"-1\"")
            .replace("<h1 class=\"title\">Slide 2", "<h1 class=\"title\" data-moved>Slide 2");
        let deck = TempDeck::new(&source);
        let loaded = load(&deck.file()).unwrap();
        let spans = html::find_slides(&source);
        let sections = html::find_sections(&source);
        assert_eq!(loaded.slides.len(), 4);
        for (slide, span) in loaded.slides.iter().zip(&spans) {
            let markup = &source[span.range.clone()];
            assert_eq!(slide.hash, html::content_hash(markup));
            assert_eq!(slide.moved, html::has_moved(markup));
            assert_eq!(slide.narration, html::narration(markup));
            assert_eq!(slide.notes, html::notes(markup));
        }
        let one = &loaded.slides[1];
        assert!(one.hidden && one.locked && !one.moved);
        assert_eq!(
            (one.duration, one.narration_start, one.time),
            (Some(4.5), Some(-1.0), 31)
        );
        assert!(loaded.slides[2].moved);
        assert_eq!(loaded.title, "Big deck");
        assert_eq!(loaded.template.as_deref(), Some("meridian"));
        assert_eq!(loaded.narration, narration::Settings::of(&source));
        assert_eq!(loaded.narration.language, "de");
        assert_eq!(
            loaded.shell_hash,
            html::shell_hash(&source, &spans, &sections)
        );
        assert_eq!(loaded.sections.len(), sections.len());
    }

    #[test]
    fn locks_and_unlocks_several_slides_in_one_write() {
        let deck = TempDeck::new(THREE);
        let before = html::scans();
        let locked = set_slides_locked(&deck.file(), None, &ids(&["a", "c"]), true).unwrap();
        assert_eq!(locked_flags(&locked), [true, false, true]);
        // One scan to lock them all, one of the deck as written.
        assert_eq!(html::scans() - before, 2);
        // Nothing is written when one of them is not there.
        let html = deck.html();
        assert!(set_slides_locked(&deck.file(), None, &ids(&["b", "zz"]), true).is_err());
        assert_eq!(deck.html(), html);
        let unlocked = set_slides_locked(&deck.file(), None, &ids(&["a", "c"]), false).unwrap();
        assert_eq!(locked_flags(&unlocked), [false, false, false]);
        assert_eq!(deck.html(), THREE);
    }

    #[test]
    fn resetting_the_timing_of_every_slide_scans_the_deck_once() {
        let deck = TempDeck::new(&html::fixtures::big_deck(20));
        let all: Vec<SlideTiming> = load(&deck.file())
            .unwrap()
            .slides
            .iter()
            .map(|s| timing(&s.id, Some(6.0), Some(0.5)))
            .collect();
        let before = html::scans();
        let set = set_slide_timing(&deck.file(), &all).unwrap();
        // The scan the changes are worked out against, and the one of the deck as written.
        assert_eq!(html::scans() - before, 2);
        assert!(set.deck.slides.iter().all(|s| s.duration == Some(6.0)));
        let none: Vec<SlideTiming> = all.iter().map(|t| timing(&t.slide, None, None)).collect();
        let reset = set_slide_timing(&deck.file(), &none).unwrap();
        assert!(reset
            .deck
            .slides
            .iter()
            .all(|s| s.duration.is_none() && s.narration_start.is_none()));
        assert_eq!(deck.html(), html::fixtures::big_deck(20));
    }

    /// How long one save of one slide of a deck of 60 heavy slides takes, with what the
    /// frontend asks for after it. Run it with
    /// `cargo test saves_a_slide_of_a_big_deck -- --ignored --nocapture`.
    #[test]
    #[ignore = "a timing, not a check"]
    fn saves_a_slide_of_a_big_deck_fast() {
        let deck = TempDeck::new(&html::fixtures::big_deck(60));
        let file = deck.file();
        let mut current = load(&file).unwrap();
        let runs = 20;
        let mut spent = [std::time::Duration::ZERO; 4];
        let mut time = |step: usize, run: &mut dyn FnMut()| {
            let started = std::time::Instant::now();
            run();
            spent[step] += started.elapsed();
        };
        for n in 0..runs {
            let markup =
                format!("<section class=\"slide\" id=\"slide-7\"><h1>Edit {n}</h1></section>");
            let base = hash_of(&current, "slide-7");
            time(0, &mut || {
                current = update_slide(&file, "slide-7", &markup, &base).unwrap().0
            });
            time(1, &mut || drop(load(&file).unwrap()));
            time(2, &mut || drop(lint(&file, None).unwrap()));
            time(3, &mut || {
                narration::statuses(&file, &load(&file).unwrap());
            });
        }
        println!(
            "{} KB deck, one save of one slide",
            deck.html().len() / 1024
        );
        for (step, spent) in ["update_slide", "load", "lint", "narration audio"]
            .iter()
            .zip(spent)
        {
            println!("{step}: {:?}", spent / runs);
        }
    }
}
