//! Workspace MCP tools: lint_deck validates a workspace-relative deck, open_file queues a
//! request in the current workspace session for the app to show a file, and render_slide
//! asks the app, the same way, for images of slides (see render.rs). set_narration_audio
//! makes an audio file the narration of a slide and times its words, and
//! generate_narration_audio has the deck's voice say slides' narration scripts. export_deck
//! exports a deck as the export dialog does (see export.rs). ask_user asks the user questions
//! in the chat and waits for the answers (see questions.rs).
//! Started as `slopslide --lint-mcp [workspace root] [session folder]`. This file speaks the protocol; the
//! tools are in `mcp/tools.rs` and `mcp/narration_tools.rs`.

use std::collections::HashSet;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};

use serde_json::{json, Value};

use crate::sessions::Sessions;

mod narration_tools;
mod tools;

pub use tools::take_open_requests;

pub const FLAG: &str = "--lint-mcp";
pub const SERVER: &str = "slopslide";
pub const TOOL: &str = "lint_deck";
pub const OPEN_TOOL: &str = "open_file";
pub const RENDER_TOOL: &str = "render_slide";
pub const NARRATION_TOOL: &str = "set_narration_audio";
pub const TIMELINE_TOOL: &str = "narration_timeline";
pub const BEATS_TOOL: &str = "narration_beats";
pub const GENERATE_TOOL: &str = "generate_narration_audio";
pub const EXPORT_TOOL: &str = "export_deck";
pub const ASK_TOOL: &str = "ask_user";
/// Claude Code's rule for every tool of this server, for `--allowedTools`; its tools are
/// named `mcp__slopslide__<tool>`.
pub const CLAUDE_TOOLS: &str = "mcp__slopslide";

/// Whether Claude Code tool `name` is one of this server's. The agent may always use them.
pub fn is_claude_tool(name: &str) -> bool {
    claude_tool(name).is_some()
}

fn claude_tool(name: &str) -> Option<&str> {
    name.strip_prefix(CLAUDE_TOOLS)?
        .strip_prefix("__")
        .filter(|tool| !tool.is_empty())
}

/// The name the chat shows for a tool: this server's tools without the prefix each
/// provider adds (Claude Code's `mcp__slopslide__`, Copilot's `slopslide-`), so they read
/// alike for every provider; other tools as named.
pub fn display_name(name: &str) -> &str {
    claude_tool(name)
        .or_else(|| {
            name.strip_prefix(SERVER)?
                .strip_prefix('-')
                .filter(|tool| !tool.is_empty())
        })
        .unwrap_or(name)
}

const DEFAULT_PROTOCOL: &str = "2024-11-05";

/// What starts this server for a turn in workspace `dir` whose chat is the session `session`,
/// after the executable.
pub fn launch_args(dir: &Path, session: &Path) -> [String; 3] {
    [
        FLAG.into(),
        dir.to_string_lossy().into_owned(),
        session.to_string_lossy().into_owned(),
    ]
}

/// The session the tools work in: the turn's own (`given`, see [`launch_args`]), where the app
/// serves render and export requests and records locked slides while the turn runs. A deck's
/// chat is a session of the deck, not of the workspace, so it cannot be found from `dir`;
/// started without one, the workspace's current session is the best guess.
fn turn_session(given: Option<&Path>, sessions: Option<&Sessions>, dir: &Path) -> Option<PathBuf> {
    given
        .map(Path::to_path_buf)
        .or_else(|| sessions?.current(dir))
}

/// Serves requests from stdin until it closes, for the turn whose session is `given`.
pub fn serve(dir: &Path, given: Option<&Path>) {
    let sessions = crate::files::app_home()
        .ok()
        .map(|home| Sessions::new(&home));
    let session = |_: &Path| turn_session(given, sessions.as_ref(), dir);
    let mut stdout = std::io::stdout();
    // Read beside the calls, which may wait for long: what cancels one arrives meanwhile.
    let (sender, lines) = mpsc::channel();
    let client = Arc::new(Client::default());
    let listener = client.clone();
    std::thread::spawn(move || listener.listen(std::io::stdin().lock(), &sender));
    for line in lines {
        let response = match serde_json::from_str::<Value>(&line) {
            Ok(request) => handle_notifying(
                &request,
                dir,
                &session,
                &|notification| {
                    let mut stdout = std::io::stdout();
                    let _ = writeln!(stdout, "{notification}").and_then(|_| stdout.flush());
                },
                &client,
            ),
            Err(e) => Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
        };
        if let Some(response) = response {
            if writeln!(stdout, "{response}")
                .and_then(|_| stdout.flush())
                .is_err()
            {
                break;
            }
        }
    }
    narration_tools::shutdown();
}

/// What the client said that calls under way are to hear of.
#[derive(Default)]
pub struct Client(Mutex<Heard>);

#[derive(Default)]
struct Heard {
    /// The requests it takes back, as JSON texts of their ids.
    cancelled: HashSet<String>,
    /// It is gone: nobody waits for any answer.
    gone: bool,
}

impl Client {
    /// Reads `input` until it closes, passing its lines on and noting what calls are to hear of.
    fn listen(&self, input: impl BufRead, lines: &mpsc::Sender<String>) {
        for line in input.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            if let Some(id) = cancels(&line) {
                self.heard().cancelled.insert(id);
            }
            if lines.send(line).is_err() {
                break;
            }
        }
        self.heard().gone = true;
    }

    /// Whether nobody waits for the answer to request `id` any more.
    fn cancelled(&self, id: &Value) -> bool {
        let heard = self.heard();
        heard.gone || heard.cancelled.contains(&id.to_string())
    }

    fn heard(&self) -> std::sync::MutexGuard<'_, Heard> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The request that `line` takes back, as the JSON text of its id, if it does.
fn cancels(line: &str) -> Option<String> {
    let message: Value = serde_json::from_str(line).ok()?;
    let id = message["params"].get("requestId")?;
    (message["method"] == "notifications/cancelled").then(|| id.to_string())
}

/// Answers one JSON-RPC message; notifications get no response. `session` finds the turn's session.
#[cfg(test)]
pub fn handle(
    request: &Value,
    dir: &Path,
    session: &dyn Fn(&Path) -> Option<PathBuf>,
) -> Option<Value> {
    handle_notifying(request, dir, session, &|_| {}, &Client::default())
}

/// The `notifications/progress` message telling the client that the call it gave `token` has
/// got as far as `message` says: the `sent`th it hears of the call. A client that stops
/// waiting for a silent tool (Claude Code, after half an hour) waits on for one that reports.
/// The progress is how many reports there were, as it must grow and a long call has no total
/// that holds from its start to its end.
fn progress_notification(token: &Value, sent: u64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/progress",
        "params": { "progressToken": token, "progress": sent, "message": message },
    })
}

/// [`handle`], giving `notify` the notifications a long tool call sends the client before
/// its response: its progress, when the client asked for it with a progress token. A call that
/// waits for the user stops once `client` takes it back.
pub fn handle_notifying(
    request: &Value,
    dir: &Path,
    session: &dyn Fn(&Path) -> Option<PathBuf>,
    notify: &dyn Fn(Value),
    client: &Client,
) -> Option<Value> {
    let id = request.get("id")?.clone();
    let result = match request["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": request["params"]["protocolVersion"]
                .as_str()
                .unwrap_or(DEFAULT_PROTOCOL),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": SERVER, "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools::definitions() }),
        "tools/call" => {
            let token = &request["params"]["_meta"]["progressToken"];
            let sent = std::cell::Cell::new(0u64);
            let progress = |message: &str| {
                if token.is_string() || token.is_number() {
                    sent.set(sent.get() + 1);
                    notify(progress_notification(token, sent.get(), message));
                }
            };
            let call = tools::Call {
                arguments: &request["params"]["arguments"],
                dir,
                session,
                progress: &progress,
                cancelled: &|| client.cancelled(&id),
            };
            let name = request["params"]["name"].as_str().unwrap_or_default();
            match tools::call(name, &call) {
                Some(result) => result,
                None => return Some(error(id, -32602, "unknown tool")),
            }
        }
        method => return Some(error(id, -32601, &format!("method not found: {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
mod tests;
