mod agent;
mod app_block;
mod assets;
mod capture;
mod claude;
mod clipboard;
mod codex;
mod commands;
mod comments;
mod copilot;
mod css;
mod deck;
mod deck_cache;
mod deck_lock;
mod env;
mod error;
mod export;
mod export_job;
mod export_smoke;
mod export_snapshot;
mod export_window;
mod extensions;
mod files;
mod find;
mod git;
mod guard;
mod history;
mod html;
mod inbox;
mod lint;
mod mcp;
mod mp4;
mod narration;
mod pasted_styles;
mod pdf;
mod permissions;
mod pptx;
mod process;
mod protocol;
mod providers;
mod questions;
mod render;
mod review;
mod rewind;
mod safety;
mod screens;
mod sessions;
mod settings;
mod size;
mod sound;
mod stamp;
mod templates;
mod terminal;
#[cfg(test)]
mod test_support;
mod video;
mod voice;
mod watcher;
mod windows;
mod workspace;

use tauri::Manager;

use agent::AgentManager;
use watcher::WorkspaceWatcher;
use workspace::OpenWorkspace;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    process::worker_if_requested();
    // `slopslide --lint-mcp [workspace root] [session folder]`: the agent's tools, started by
    // the agent CLI for a turn (see mcp.rs).
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(mcp::FLAG) {
        let dir = args
            .get(2)
            .map_or_else(|| ".".into(), std::path::PathBuf::from);
        return mcp::serve(&dir, args.get(3).map(std::path::Path::new));
    }
    let context = tauri::generate_context!();
    // `slopslide --export-smoke <deck.html> <out dir> [text…]`: exports a deck with the
    // platform's webview and exits, for CI (see export_smoke.rs).
    if args.get(1).map(String::as_str) == Some(export_smoke::FLAG) {
        std::process::exit(export_smoke::run(context, &args[2..]));
    }
    // Asked on a thread of its own: the window does not wait for the user's shell profile.
    env::adopt_login_shell_env();
    let builder = tauri::Builder::default().setup(|app| {
        // The first window is built here, not from the configuration (`"create": false`
        // there): only a window built in code can be handed the settings before its page
        // loads (see `windows::open_first`).
        windows::open_first(app.handle())?;
        #[cfg(target_os = "macos")]
        windows::dock::add_menu(app.handle());
        Ok(())
    });
    #[cfg(target_os = "macos")]
    let builder = builder.menu(windows::menu);
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AgentManager::default())
        .manage(settings::Settings::load_from_home())
        .manage(WorkspaceWatcher::default())
        .manage(OpenWorkspace::default())
        .manage(windows::PendingFolders::default())
        .manage(terminal::Terminals::default())
        .manage(screens::ShowShapes::default())
        .manage(voice::Voice::default())
        .manage(narration::Narration::default())
        .on_menu_event(|app, event| {
            if event.id() == windows::NEW_WINDOW_MENU {
                if let Err(e) = windows::open_new(app) {
                    eprintln!("{e}");
                }
            }
        })
        .on_window_event(|window, event| {
            // An export a destroyed window started has nobody left to wait for it.
            export_job::window_event(window.label(), event);
            if let tauri::WindowEvent::Destroyed = event {
                windows::closed(window);
                window.state::<voice::Voice>().window_closed(window.label());
            }
        })
        // Answered off the main thread, which routes input: a request reads files and may
        // start `git`, and a deck's previews ask for dozens at once.
        .register_asynchronous_uri_scheme_protocol("slop", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(protocol::handle(&app, request));
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::workspace::new_window,
            commands::workspace::list_screens,
            commands::workspace::screen_previews,
            commands::workspace::present_on,
            commands::workspace::close_presenter_view,
            commands::workspace::present_in_windows,
            commands::workspace::shape_show,
            commands::workspace::take_pending_folder,
            commands::workspace::open_workspace,
            commands::workspace::close_workspace,
            commands::workspace::recent_workspaces,
            commands::workspace::forget_workspace,
            commands::workspace::recent_decks,
            commands::workspace::forget_deck,
            commands::workspace::library_folder,
            commands::workspace::list_dir,
            commands::workspace::open_file,
            commands::workspace::read_file_text,
            commands::workspace::open_externally,
            commands::deck::create_deck,
            commands::deck::open_deck,
            commands::deck::close_deck,
            commands::deck::load_deck,
            commands::deck::rename_deck,
            commands::deck::set_deck_instructions,
            commands::deck::save_review,
            commands::deck::save_comments,
            commands::deck::reorder_slides,
            commands::deck::add_slide,
            commands::deck::duplicate_slides,
            commands::deck::set_slides_hidden,
            commands::deck::set_slide_locked,
            commands::deck::set_slides_locked,
            commands::deck::set_slide_narration,
            commands::deck::set_slide_notes,
            commands::deck::set_slide_time,
            commands::deck::set_slide_timing,
            commands::deck::set_slide_size,
            commands::deck::add_section,
            commands::deck::rename_section,
            commands::deck::delete_section,
            commands::deck::delete_slides,
            commands::deck::release_pasted_slides,
            commands::deck::update_slide,
            commands::deck::slide_source,
            commands::deck::save_deck_source,
            commands::history::deck_history,
            commands::history::undo_deck,
            commands::history::redo_deck,
            commands::history::restore_slides,
            commands::chat::rewind_chat,
            commands::deck::import_assets,
            commands::deck::save_asset,
            commands::clipboard::copy_to_clipboard,
            commands::clipboard::copy_slides,
            commands::clipboard::copy_slide_screenshot,
            commands::clipboard::paste_slides,
            commands::clipboard::paste_from_clipboard,
            commands::clipboard::read_clipboard_text,
            commands::deck::find_in_deck,
            commands::deck::replace_in_deck,
            commands::deck::replace_match_in_deck,
            commands::export::export_deck,
            commands::git::deck_in_repository,
            commands::git::deck_changes,
            commands::git::stage_change,
            commands::git::unstage_change,
            commands::git::restore_change,
            commands::git::restore_all_changes,
            commands::git::stage_all,
            commands::git::unstage_all,
            commands::git::commit_changes,
            commands::git::stage_file,
            commands::git::unstage_file,
            commands::git::discard_file,
            commands::git::branches,
            commands::git::create_branch,
            commands::git::switch_branch,
            commands::git::commit_history,
            commands::deck::lint_deck,
            commands::chat::capture_sketch,
            commands::chat::capture_area,
            commands::export::create_image_export_dir,
            commands::export::export_images,
            commands::export::export_pdf,
            commands::export::export_pptx,
            commands::deck::import_pptx,
            commands::export::export_video,
            commands::export::cancel_export,
            commands::export::abandon_exports,
            commands::chat::load_chat,
            commands::chat::session_provider,
            commands::chat::save_chat,
            commands::chat::reset_chat,
            commands::chat::move_chat_to_deck,
            commands::chat::list_chat_threads,
            commands::chat::select_chat_thread,
            commands::chat::send_message,
            commands::chat::interrupt_agent,
            commands::chat::steer_agent,
            commands::chat::permission_modes,
            commands::chat::respond_approval,
            commands::chat::respond_question,
            commands::chat::set_permission_mode,
            commands::chat::agent_running,
            commands::chat::list_providers,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::settings::busy_providers,
            commands::settings::check_environment,
            commands::templates::list_templates,
            commands::templates::stage_template,
            commands::templates::apply_template,
            commands::templates::add_template_slide,
            commands::templates::create_template,
            commands::terminal::open_terminal,
            commands::terminal::write_terminal,
            commands::terminal::resize_terminal,
            commands::terminal::ack_terminal,
            commands::terminal::busy_terminals,
            commands::terminal::close_terminal,
            commands::voice::voice_status,
            commands::voice::download_voice_model,
            commands::voice::follow_speech,
            commands::voice::start_recording,
            commands::voice::stop_recording,
            commands::voice::cancel_recording,
            commands::narration::start_narration_recording,
            commands::narration::narration_recording_slide,
            commands::narration::stop_narration_recording,
            commands::narration::delete_recorded_narration,
            commands::narration::speech_status,
            commands::narration::narration_audio,
            commands::narration::render_narration,
            commands::narration::cancel_narration,
            commands::narration::narration_wav,
            commands::narration::narration_peaks,
            commands::narration::time_narration,
            commands::narration::narration_words,
            commands::narration::set_narration_voice,
            commands::narration::set_narration_provider,
            commands::narration::set_speech_key,
            commands::narration::speech_voices,
            commands::narration::set_narration_language,
        ])
        .build(context)
        .expect("error while running SlopSlides")
        .run(|app, event| match event {
            tauri::RunEvent::Exit => app.state::<voice::Voice>().shutdown(),
            // Opening the app again: a double-click in Finder, a click on its Dock icon.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } => {
                if let Err(e) = windows::reopened(app, has_visible_windows) {
                    eprintln!("{e}");
                }
            }
            // Folders opened with the app from Finder (dropped on its icon, Open With).
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Opened { urls } => {
                let folders = urls
                    .iter()
                    .filter_map(|url| url.to_file_path().ok())
                    .filter(|path| path.is_dir());
                for folder in folders {
                    if let Err(e) = windows::open_folder(app, folder) {
                        eprintln!("{e}");
                    }
                }
            }
            _ => {}
        });
}

#[cfg(test)]
mod build_profile_tests {
    /// The lines of the `[name]` table of Cargo.toml.
    fn table(name: &str) -> Vec<&'static str> {
        let manifest = include_str!("../Cargo.toml");
        let (_, after) = manifest
            .split_once(&format!("\n[{name}]\n"))
            .unwrap_or_else(|| panic!("no [{name}] in Cargo.toml"));
        after
            .lines()
            .take_while(|line| !line.starts_with('['))
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect()
    }

    #[test]
    fn the_app_ships_optimized_across_crates_and_still_unwinds() {
        let release = table("profile.release");
        assert!(release.contains(&"lto = \"thin\""), "{release:?}");
        assert!(release.contains(&"codegen-units = 1"), "{release:?}");
        // Locks are taken back from a thread that panicked while holding them
        // (`unwrap_or_else(|e| e.into_inner())`): with `panic = "abort"` there is no taking back.
        assert!(
            !release.iter().any(|line| line.starts_with("panic")),
            "{release:?}"
        );
    }

    #[test]
    fn dev_builds_optimize_their_dependencies() {
        assert_eq!(table("profile.dev.package.\"*\""), ["opt-level = 2"]);
        // The ones that need more keep asking for it.
        assert_eq!(table("profile.dev.package.rav1e"), ["opt-level = 3"]);
        assert_eq!(table("profile.dev.package.slopslides"), ["opt-level = 2"]);
    }
}

#[cfg(test)]
mod window_config_tests {
    #[test]
    fn traffic_lights_are_vertically_centered_in_the_top_bar() {
        // The top bar and home header are `h-14` (56px); macOS window buttons are 14px tall.
        // tao grows the title bar container to button height + y, and AppKit keeps the
        // buttons 9px up from its bottom edge, so a button's top edge lands at y - 9.
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let position = &config["app"]["windows"][0]["trafficLightPosition"];
        assert_eq!(position["y"].as_f64(), Some((56.0 - 14.0) / 2.0 + 9.0));
        // Leaves room before the `pl-[84px]` content padding.
        assert!(position["x"].as_f64().unwrap() + 54.0 < 84.0);
    }

    #[test]
    fn the_first_window_is_built_in_code_not_from_the_configuration() {
        // `windows::open_first` builds it from this configuration, with the settings in its
        // initialization script. Created by Tauri as well, there would be two called `main`.
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let windows = config["app"]["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0]["create"], false);
        assert_eq!(crate::windows::FIRST_LABEL, "main");
        assert!(windows[0]["label"].is_null(), "the default label: main");
    }
}
