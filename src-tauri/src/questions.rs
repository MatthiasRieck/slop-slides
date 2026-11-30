//! The agent's questions to the user: the ask_user tool (see mcp/tools.rs). Every provider gets
//! the app's MCP server, so asking works alike in all of them, unlike the CLIs' own question
//! tools, and a question can name the slide it is about. The tool runs in a process of its own:
//! it leaves what it asks as a file in the session and waits for the answer in another, while the
//! app, which looks for these as a turn runs, shows them in the chat. A request lies there for as
//! long as it is open: the tool takes it back when nobody waits for it any more, the app takes it
//! away when it has answered it or the turn is over.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::inbox::{self, Inbox};

pub const MAX_QUESTIONS: usize = 4;
pub const MAX_OPTIONS: usize = 6;
/// How long a question waits for the user, in seconds: the user may be away for the day. A
/// provider must let the tool run at least as long.
pub const WAIT_SECS: u64 = 24 * 60 * 60;
pub const WAIT: Duration = Duration::from_secs(WAIT_SECS);
/// How often the tool looks for the answer.
const POLL: Duration = Duration::from_millis(100);
/// How often the client hears that the tool still waits.
const BEAT: Duration = Duration::from_secs(10);

static INBOX: Inbox = Inbox {
    requests: "question-requests",
    results: "question-results",
};

/// An answer the user may pick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub question: String,
    /// The id of the slide it is about, if it is about one.
    pub slide: Option<String>,
    /// What to pick from; the user may always answer in their own words, and must without any.
    pub options: Vec<Choice>,
    pub multi_select: bool,
}

/// What one call of the tool asks, together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// The deck the questions' slides are in, relative to the workspace root, `/`-separated.
    pub path: String,
    pub questions: Vec<Question>,
}

/// What came of a request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Reply {
    /// For each question what was picked and written; nothing for one left out.
    Answered { answers: Vec<Vec<String>> },
    /// The user would rather not say.
    Skipped,
    /// The user sent a message into the turn instead.
    Message,
}

/// The questions in a call's `arguments`, or what is wrong with them.
pub fn parse(arguments: &Value) -> Result<Vec<Question>> {
    let asked = arguments["questions"]
        .as_array()
        .filter(|asked| !asked.is_empty())
        .ok_or_else(|| Error::msg("questions is required: list what to ask"))?;
    if asked.len() > MAX_QUESTIONS {
        return Err(Error::msg(format!(
            "at most {MAX_QUESTIONS} questions per call; ask what matters most"
        )));
    }
    asked.iter().map(parse_question).collect()
}

/// The text `value` holds, trimmed; None when there is none.
fn text(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn parse_question(asked: &Value) -> Result<Question> {
    let question = text(&asked["question"])
        .ok_or_else(|| Error::msg("each of the questions needs its `question`, the text"))?;
    let options = match &asked["options"] {
        Value::Null => Vec::new(),
        Value::Array(options) => options
            .iter()
            .map(|option| {
                let label = text(&option["label"])
                    .or_else(|| text(option))
                    .ok_or_else(|| Error::msg("each of the options needs its `label`"))?;
                Ok(Choice {
                    label,
                    description: text(&option["description"]),
                })
            })
            .collect::<Result<Vec<_>>>()?,
        _ => return Err(Error::msg("options is a list")),
    };
    if options.len() > MAX_OPTIONS {
        return Err(Error::msg(format!(
            "at most {MAX_OPTIONS} options per question"
        )));
    }
    let mut labels = HashSet::new();
    if let Some(twice) = options.iter().find(|o| !labels.insert(o.label.as_str())) {
        return Err(Error::msg(format!(
            "the option \"{}\" is there twice",
            twice.label
        )));
    }
    Ok(Question {
        question,
        slide: text(&asked["slide"]),
        options,
        multi_select: asked["multi_select"].as_bool().unwrap_or(false),
    })
}

/// Asks the user through the app serving `session` and waits up to `wait` for the reply. `hear`
/// is called every [`BEAT`] meanwhile; once `cancelled`, the request is taken back.
pub fn ask(
    session: &Path,
    request: &Request,
    wait: Duration,
    cancelled: &dyn Fn() -> bool,
    hear: &dyn Fn(),
) -> Result<Reply> {
    let name = uuid::Uuid::new_v4().to_string();
    let file = request_file(session, &name);
    let result = session.join(INBOX.results).join(format!("{name}.json"));
    inbox::put(&session.join(INBOX.requests), &name, request)?;
    let late = Instant::now() + wait;
    let mut heard = Instant::now();
    let reply = loop {
        // Before looking for the answer, which the app writes before it takes the request away.
        let open = file.exists();
        if let Ok(raw) = std::fs::read(&result) {
            break serde_json::from_slice(&raw)
                .map_err(|e| Error::msg(format!("unreadable answer: {e}")));
        }
        if !open || cancelled() {
            break Err(Error::msg("The question was closed without an answer."));
        }
        if Instant::now() >= late {
            break Err(Error::msg(
                "The user did not answer. Finish without the answer, or end your turn and say what you need to know.",
            ));
        }
        if heard.elapsed() >= BEAT {
            hear();
            heard = Instant::now();
        }
        std::thread::sleep(POLL);
    };
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(&result);
    reply
}

/// What the agent reads of `reply` to `request`.
pub fn report(request: &Request, reply: &Reply) -> String {
    let answers = match reply {
        Reply::Skipped => {
            return "The user skipped the questions. Go on with your own best judgement and say what you assumed.".into()
        }
        Reply::Message => {
            return "The user sent a message instead of answering. Read it and go on from there.".into()
        }
        Reply::Answered { answers } => answers,
    };
    let lines: Vec<String> = request
        .questions
        .iter()
        .enumerate()
        .map(|(i, question)| {
            let answer = match answers.get(i) {
                Some(answer) if !answer.is_empty() => answer.join("; "),
                _ => "(no answer: your choice)".into(),
            };
            format!("{}\n→ {answer}", question.question)
        })
        .collect();
    format!("The user answered:\n\n{}", lines.join("\n\n"))
}

fn request_file(session: &Path, name: &str) -> PathBuf {
    session.join(INBOX.requests).join(format!("{name}.json"))
}

/// The requests open in `session` by their names, oldest first, skipping what cannot be read.
fn open(session: &Path) -> Vec<(String, Request)> {
    INBOX.list(session)
}

/// Replies to the request `name` of `session`, which must be open.
fn reply(session: &Path, name: &str, reply: &Reply) -> Result<()> {
    let file = request_file(session, name);
    // The name comes from the frontend: only one this module gave names a file.
    if uuid::Uuid::parse_str(name).is_err() || !file.exists() {
        return Err(Error::msg("This question is no longer open."));
    }
    inbox::put(&session.join(INBOX.results), name, reply)?;
    // Gone already when the tool has taken the answer by now.
    let _ = std::fs::remove_file(file);
    Ok(())
}

/// What changed in the requests open since the last look.
#[derive(Debug, PartialEq)]
pub enum Change {
    Asked { id: String, request: Request },
    Closed { id: String },
}

/// The sessions of the chats a turn runs in, where their questions are.
#[derive(Default)]
pub struct Questions(Mutex<HashMap<String, PathBuf>>);

impl Questions {
    /// Follows the questions of the turn of `chat`, whose session is `session`.
    pub fn start(self: &Arc<Self>, chat: &str, session: &Path) -> Watching {
        INBOX.clear(session);
        self.sessions().insert(chat.into(), session.into());
        Watching {
            questions: self.clone(),
            chat: chat.into(),
            session: session.into(),
            shown: Mutex::default(),
        }
    }

    /// Replies to the request `id` of the turn running in `chat`.
    pub fn respond(&self, chat: &str, id: &str, answer: &Reply) -> Result<()> {
        let session = self
            .sessions()
            .get(chat)
            .cloned()
            .ok_or_else(|| Error::msg("This question is no longer open."))?;
        reply(&session, id, answer)
    }

    /// The user sent a message into the turn of `chat`: it is the reply to what is open there,
    /// which would otherwise keep the agent from reading it.
    pub fn message_sent(&self, chat: &str) {
        let Some(session) = self.sessions().get(chat).cloned() else {
            return;
        };
        for (name, _) in open(&session) {
            let _ = reply(&session, &name, &Reply::Message);
        }
    }

    fn sessions(&self) -> std::sync::MutexGuard<'_, HashMap<String, PathBuf>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Follows the questions of a turn until dropped, which closes those still open.
pub struct Watching {
    questions: Arc<Questions>,
    chat: String,
    session: PathBuf,
    /// The requests the chat shows as open.
    shown: Mutex<HashSet<String>>,
}

impl Watching {
    /// What changed since the last look.
    pub fn changes(&self) -> Vec<Change> {
        let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        let open = open(&self.session);
        let closed: Vec<String> = shown
            .iter()
            .filter(|id| !open.iter().any(|(name, _)| name == *id))
            .cloned()
            .collect();
        let mut changes = Vec::new();
        for id in closed {
            shown.remove(&id);
            changes.push(Change::Closed { id });
        }
        for (id, request) in open {
            if shown.insert(id.clone()) {
                changes.push(Change::Asked { id, request });
            }
        }
        changes
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.questions.sessions().remove(&self.chat);
        INBOX.clear(&self.session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use serde_json::json;

    fn request() -> Request {
        Request {
            path: "deck.html".into(),
            questions: parse(&json!({"questions": [
                {"question": "Which color?", "slide": "intro", "options": [{"label": "Red", "description": "Warm"}, "Blue"]},
                {"question": "What else?", "multi_select": true},
            ]}))
            .unwrap(),
        }
    }

    /// A tool asking in `session`, on a thread of its own.
    fn asking(
        session: &Path,
        wait: Duration,
        cancelled: Arc<std::sync::atomic::AtomicBool>,
    ) -> std::thread::JoinHandle<Result<Reply>> {
        let session = session.to_path_buf();
        std::thread::spawn(move || {
            let cancelled = || cancelled.load(std::sync::atomic::Ordering::Relaxed);
            ask(&session, &request(), wait, &cancelled, &|| {})
        })
    }

    /// The first change `watching` sees.
    fn change(watching: &Watching) -> Change {
        for _ in 0..1000 {
            if let Some(change) = watching.changes().pop() {
                return change;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("nothing changed");
    }

    fn asked(watching: &Watching) -> String {
        match change(watching) {
            Change::Asked { id, request: shown } => {
                assert_eq!(shown, request());
                id
            }
            other => panic!("{other:?}"),
        }
    }

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn reads_questions_and_says_what_is_wrong_with_them() {
        let questions = request().questions;
        assert_eq!(questions[0].slide.as_deref(), Some("intro"));
        assert_eq!(questions[0].options[0].description.as_deref(), Some("Warm"));
        assert_eq!(questions[0].options[1].label, "Blue");
        assert!(!questions[0].multi_select && questions[1].multi_select);
        assert_eq!(questions[1].slide, None, "a slide is optional");
        let many = |n: usize| (0..n).map(|i| json!(format!("o{i}"))).collect::<Vec<_>>();
        for (arguments, wrong) in [
            (json!({}), "questions is required"),
            (json!({"questions": []}), "questions is required"),
            (json!({"questions": [{"question": " "}]}), "the text"),
            (
                json!({"questions": vec![json!({"question": "a"}); MAX_QUESTIONS + 1]}),
                "at most 4",
            ),
            (
                json!({"questions": [{"question": "a", "options": "b"}]}),
                "options is a list",
            ),
            (
                json!({"questions": [{"question": "a", "options": [{}]}]}),
                "`label`",
            ),
            (
                json!({"questions": [{"question": "a", "options": ["b", "b"]}]}),
                "twice",
            ),
            (
                json!({"questions": [{"question": "a", "options": many(MAX_OPTIONS + 1)}]}),
                "at most 6",
            ),
        ] {
            let error = parse(&arguments).unwrap_err().to_string();
            assert!(error.contains(wrong), "{error}");
        }
    }

    #[test]
    fn takes_the_users_answer_to_the_tool() {
        let dir = TempDir::new("questions");
        let questions = Arc::new(Questions::default());
        let watching = questions.start("chat", &dir);
        let tool = asking(&dir, MINUTE, Arc::default());
        let id = asked(&watching);
        assert!(watching.changes().is_empty(), "shown once");
        let answer = Reply::Answered {
            answers: vec![vec!["Red".into()], vec![]],
        };
        assert!(questions.respond("other", &id, &answer).is_err());
        assert!(questions.respond("chat", "../evil", &answer).is_err());
        questions.respond("chat", &id, &answer).unwrap();
        assert_eq!(tool.join().unwrap().unwrap(), answer);
        assert_eq!(change(&watching), Change::Closed { id: id.clone() });
        assert!(
            questions.respond("chat", &id, &answer).is_err(),
            "answered once"
        );
    }

    #[test]
    fn a_message_into_the_turn_is_the_reply_to_what_is_open() {
        let dir = TempDir::new("questions");
        let questions = Arc::new(Questions::default());
        let watching = questions.start("chat", &dir);
        let tool = asking(&dir, MINUTE, Arc::default());
        asked(&watching);
        questions.message_sent("other");
        assert!(watching.changes().is_empty());
        questions.message_sent("chat");
        assert_eq!(tool.join().unwrap().unwrap(), Reply::Message);
    }

    #[test]
    fn a_question_closes_when_its_call_is_cancelled_or_too_late() {
        let dir = TempDir::new("questions");
        let questions = Arc::new(Questions::default());
        let watching = questions.start("chat", &dir);
        let cancelled = Arc::<std::sync::atomic::AtomicBool>::default();
        let tool = asking(&dir, MINUTE, cancelled.clone());
        let id = asked(&watching);
        cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(tool.join().unwrap().is_err());
        assert_eq!(change(&watching), Change::Closed { id });
        let late = asking(&dir, Duration::from_millis(1), Arc::default());
        let error = late.join().unwrap().unwrap_err().to_string();
        assert!(error.contains("did not answer"), "{error}");
        assert!(open(&dir).is_empty(), "withdrawn");
    }

    #[test]
    fn the_turns_end_closes_its_questions_and_the_next_starts_without_them() {
        let dir = TempDir::new("questions");
        let questions = Arc::new(Questions::default());
        inbox::put(&dir.join(INBOX.requests), "stale", &request()).unwrap();
        let watching = questions.start("chat", &dir);
        assert!(watching.changes().is_empty());
        let tool = asking(&dir, MINUTE, Arc::default());
        let id = asked(&watching);
        drop(watching);
        let error = tool.join().unwrap().unwrap_err().to_string();
        assert!(error.contains("closed"), "{error}");
        assert!(questions.respond("chat", &id, &Reply::Skipped).is_err());
    }

    #[test]
    fn reports_each_answer_with_its_question() {
        let answered = Reply::Answered {
            answers: vec![vec!["Red".into(), "but dark".into()]],
        };
        assert_eq!(
            report(&request(), &answered),
            "The user answered:\n\nWhich color?\n→ Red; but dark\n\nWhat else?\n→ (no answer: your choice)"
        );
        assert!(report(&request(), &Reply::Skipped).contains("best judgement"));
        assert!(report(&request(), &Reply::Message).contains("message instead"));
    }

    #[test]
    fn replies_read_as_the_frontend_writes_them() {
        let read = |value| serde_json::from_value::<Reply>(value).unwrap();
        assert_eq!(
            read(json!({"kind": "answered", "answers": [["Red"]]})),
            Reply::Answered {
                answers: vec![vec!["Red".into()]]
            }
        );
        assert_eq!(read(json!({"kind": "skipped"})), Reply::Skipped);
    }
}
