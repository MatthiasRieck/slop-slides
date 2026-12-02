//! Commands for the user's templates and decks made from them.

use std::time::Duration;

use tauri::{State, Window};

use super::{changing, session, CreatedSlide};
use crate::deck::{self, Deck};
use crate::error::Result;
use crate::files;
use crate::history::{Change, Source};
use crate::settings::Settings;
use crate::templates::{self, Library};

/// How long a template repository asked once is taken to be up to date for looking at its
/// templates. What makes a deck from one asks whenever it does.
const FRESH: Duration = Duration::from_secs(60);

/// The templates as they are here: the user's own, and those of the settings' sources.
pub(crate) fn library(settings: &Settings) -> Result<Library> {
    let sources = settings.get().template_sources;
    Ok(Library::new(
        &templates::user_root()?,
        &files::app_home()?,
        &sources,
    ))
}

/// The templates with the source of template `id` brought up to date first, when it comes
/// from a repository asked more than `max_age` ago (None: whenever it was).
pub(crate) fn fresh_library(
    settings: &Settings,
    id: &str,
    max_age: Option<Duration>,
) -> Result<Library> {
    let sources = settings.get().template_sources;
    let (home, root) = (files::app_home()?, templates::user_root()?);
    Ok(templates::refresh(&home, &root, &sources, id, max_age))
}

/// The templates there are. Off the main thread: each of the user's own is read, and the
/// repositories among the template sources are asked for what they have now.
#[tauri::command(async)]
pub fn list_templates(settings: State<Settings>) -> Result<Vec<templates::TemplateSummary>> {
    let sources = settings.get().template_sources;
    templates::sync_sources(&files::app_home()?, &sources, Some(FRESH));
    Ok(templates::list(&library(&settings)?))
}

/// Brings every template source up to date and says how each is doing. Off the main thread:
/// the repositories among them are asked, however long ago they were.
#[tauri::command(async)]
pub fn sync_template_sources(settings: State<Settings>) -> Result<Vec<templates::SourceStatus>> {
    let sources = settings.get().template_sources;
    Ok(templates::sync_sources(&files::app_home()?, &sources, None))
}

/// Copies a template into the deck's session for the agent; returns its absolute path. Off
/// the main thread: a template from a repository is brought up to date first.
#[tauri::command(async)]
pub fn stage_template(
    window: Window,
    settings: State<Settings>,
    id: String,
    template: String,
) -> Result<String> {
    deck::deck_file(&id)?;
    let library = fresh_library(&settings, &template, Some(FRESH))?;
    templates::stage(&session(&window)?, &library, &template)
}

/// Gives a deck without slides the template's styles, as the template is now. Off the main
/// thread: a template from a repository is brought up to date first.
#[tauri::command(async)]
pub fn apply_template(settings: State<Settings>, id: String, template: String) -> Result<Deck> {
    let html = templates::source(&fresh_library(&settings, &template, None)?, &template)?;
    let source = deck::TemplateSource {
        id: &template,
        html: &html,
    };
    changing(&id, Change::new(Source::Deck, "Apply template"), |file| {
        deck::apply_template(file, source)
    })
}

/// Adds a copy of one of the template's slides after `after`.
#[tauri::command]
pub fn add_template_slide(
    settings: State<Settings>,
    id: String,
    template: String,
    slide: String,
    after: Option<String>,
) -> Result<CreatedSlide> {
    let html = templates::source(&library(&settings)?, &template)?;
    let (deck, slide) = changing(&id, Change::new(Source::Rail, "Add slide"), |file| {
        deck::add_template_slide(file, after, &html, &slide)
    })?;
    Ok(CreatedSlide { deck, slide })
}

/// Saves the deck as a new user template, with placeholder text in place of its content. Off
/// the main thread: the deck's assets are copied along.
#[tauri::command(async)]
pub fn create_template(id: String, name: String) -> Result<templates::TemplateSummary> {
    templates::create_from_deck(&deck::deck_file(&id)?, &templates::user_root()?, &name)
}
