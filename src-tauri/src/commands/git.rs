//! Commands for the git repository a deck is in. Off the main thread: they run git.

use super::{changing, reading};
use crate::deck::{self, RailEdit};
use crate::error::Result;
use crate::git;
use crate::history::{Change, Source};

/// Whether the deck is in a git repository. Off the main thread: it runs git.
#[tauri::command(async)]
pub fn deck_in_repository(id: String) -> Result<bool> {
    git::in_repository(&deck::deck_file(&id)?)
}

/// What changed in the deck since the last commit. Off the main thread: it runs git.
#[tauri::command(async)]
pub fn deck_changes(id: String) -> Result<git::DeckChanges> {
    git::changes(&deck::deck_file(&id)?)
}

#[tauri::command(async)]
pub fn stage_change(id: String, change: git::Change) -> Result<()> {
    git::stage(&deck::deck_file(&id)?, &change)
}

#[tauri::command(async)]
pub fn unstage_change(id: String, change: git::Change) -> Result<()> {
    git::unstage(&deck::deck_file(&id)?, &change)
}

/// Puts a change back as it was committed, in the deck and the index; the slide list's undo
/// takes the deck's part back.
#[tauri::command(async)]
pub fn restore_change(id: String, change: git::Change) -> Result<RailEdit> {
    let file = deck::deck_file(&id)?;
    let before = deck::read_html(&file)?;
    let source = git::restored(&file, &change)?;
    let slide = match &change {
        git::Change::Slide { id, .. } => id.as_deref(),
        git::Change::Move { id, .. } => Some(id.as_str()),
        git::Change::Styles => None,
    };
    let edit = changing(&id, Change::new(Source::Deck, "Restore from git"), |file| {
        deck::restore(file, slide, source)
    })?;
    git::finish_restore(&file, &change, &before)?;
    Ok(edit)
}

/// Puts the whole deck back as it was committed, as one change the slide list's undo takes back.
#[tauri::command(async)]
pub fn restore_all_changes(id: String) -> Result<RailEdit> {
    let file = deck::deck_file(&id)?;
    let before = deck::read_html(&file)?;
    let source = git::restored_all(&file)?;
    let edit = changing(
        &id,
        Change::new(Source::Deck, "Discard all changes"),
        |file| deck::restore(file, None, source),
    )?;
    git::finish_restore_all(&file, &before)?;
    Ok(edit)
}

#[tauri::command(async)]
pub fn stage_all(id: String) -> Result<()> {
    git::stage_all(&deck::deck_file(&id)?)
}

#[tauri::command(async)]
pub fn unstage_all(id: String) -> Result<()> {
    git::unstage_all(&deck::deck_file(&id)?)
}

#[tauri::command(async)]
pub fn commit_changes(id: String, message: String) -> Result<()> {
    git::commit(&deck::deck_file(&id)?, &message)
}

/// Stages one of the files around the deck, by its path from the deck's folder.
#[tauri::command(async)]
pub fn stage_file(id: String, path: String) -> Result<()> {
    git::stage_file(&deck::deck_file(&id)?, &path)
}

#[tauri::command(async)]
pub fn unstage_file(id: String, path: String) -> Result<()> {
    git::unstage_file(&deck::deck_file(&id)?, &path)
}

/// Puts one of the files around the deck back as it was committed; a new file stays.
#[tauri::command(async)]
pub fn discard_file(id: String, path: String) -> Result<()> {
    git::discard_file(&deck::deck_file(&id)?, &path)
}

/// The local branches of the deck's repository, with the one checked out marked.
#[tauri::command(async)]
pub fn branches(id: String) -> Result<Vec<git::Branch>> {
    git::branches(&deck::deck_file(&id)?)
}

/// Makes a branch where the repository is and goes to it; the deck and what is staged stay.
#[tauri::command(async)]
pub fn create_branch(id: String, name: String) -> Result<()> {
    git::create_branch(&deck::deck_file(&id)?, &name)
}

/// Goes to another branch, once no change to the deck is under way. The deck on disk may be
/// another one after it: the frontend loads it again, as after any change from outside.
#[tauri::command(async)]
pub fn switch_branch(id: String, name: String) -> Result<()> {
    reading(&id, |file| git::switch_branch(file, &name))
}

/// The newest commits of the deck's repository, with their parents and the names that point at
/// them, for the commit graph; `limit` is how many at most (300 unless said).
#[tauri::command(async)]
pub fn commit_history(id: String, limit: Option<usize>) -> Result<git::CommitGraph> {
    git::commit_history(&deck::deck_file(&id)?, limit)
}
