//! Commands for the terminals under the slides (see [`crate::terminal`]). A window reaches only
//! the terminals it opened itself.

use std::path::PathBuf;

use serde::Serialize;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Window};

use crate::error::{Error, Result};
use crate::terminal::{self, Event, Terminals};
use crate::workspace::OpenWorkspace;

/// How a terminal's end is told to the window; what it writes goes there as plain bytes.
#[derive(Serialize)]
struct Ended {
    exit: u32,
}

/// Where a new terminal of `window` starts: in the folder of the deck it has open, else in the
/// folder it has open; None without one.
fn folder(open: &OpenWorkspace, window: &str) -> Option<PathBuf> {
    let root = open.get(window)?;
    let deck = open.deck(window);
    Some(
        deck.and_then(|file| Some(file.parent()?.to_path_buf()))
            .unwrap_or(root),
    )
}

/// Opens a terminal of `cols` by `rows` with the user's shell; its id. `on_event` gets what it
/// writes, and at last `{ "exit": code }`. Off the main thread: it waits for the environment of
/// the user's shell.
#[tauri::command(async)]
pub fn open_terminal(
    window: Window,
    open: State<OpenWorkspace>,
    terminals: State<Terminals>,
    cols: u16,
    rows: u16,
    on_event: Channel<InvokeResponseBody>,
) -> Result<String> {
    let no_folder = || Error::msg("No folder is open.");
    let root = open.get(window.label());
    let folder = folder(&open, window.label()).ok_or_else(no_folder)?;
    let shell = terminal::user_shell();
    let id = terminals.open(window.label(), shell, &folder, (cols, rows), move |event| {
        let body = match event {
            Event::Output(bytes) => InvokeResponseBody::Raw(bytes),
            Event::Exit(exit) => {
                InvokeResponseBody::Json(serde_json::json!(Ended { exit }).to_string())
            }
        };
        // The window may be gone by now; its terminals end with it.
        let _ = on_event.send(body);
    })?;
    // The folder was closed, and its terminals with it, while the shell started.
    if open.get(window.label()) != root {
        terminals.close(window.label(), &id);
        return Err(no_folder());
    }
    Ok(id)
}

/// On the main thread, as typed keys have to stay in the order they were sent.
#[tauri::command]
pub fn write_terminal(window: Window, terminals: State<Terminals>, id: String, text: String) {
    terminals.write(window.label(), &id, text);
}

#[tauri::command]
pub fn resize_terminal(
    window: Window,
    terminals: State<Terminals>,
    id: String,
    cols: u16,
    rows: u16,
) {
    terminals.resize(window.label(), &id, cols, rows);
}

/// The window has taken in `bytes` more of what the terminal wrote.
#[tauri::command]
pub fn ack_terminal(window: Window, terminals: State<Terminals>, id: String, bytes: usize) {
    terminals.ack(window.label(), &id, bytes);
}

/// The window's terminals in which a program runs.
#[tauri::command]
pub fn busy_terminals(window: Window, terminals: State<Terminals>) -> Vec<String> {
    terminals.busy(window.label())
}

#[tauri::command]
pub fn close_terminal(window: Window, terminals: State<Terminals>, id: String) {
    terminals.close(window.label(), &id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn a_terminal_starts_in_the_decks_folder_else_in_the_one_that_is_open() {
        let root = TempDir::canonical("terminal");
        let deck = root.write("talk/deck.html", "");
        let open = OpenWorkspace::default();
        assert_eq!(folder(&open, "main"), None);
        open.set("main", Some(root.path().to_path_buf()));
        assert_eq!(folder(&open, "main").as_deref(), Some(root.path()));
        open.open_deck("main", &deck, false).unwrap();
        assert_eq!(folder(&open, "main"), Some(root.join("talk")));
        assert_eq!(folder(&open, "window-2"), None);
    }
}
