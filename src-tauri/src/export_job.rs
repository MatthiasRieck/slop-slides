//! What the exports share (pdf.rs, pptx/export, video, the slide images of export.rs): how far
//! one is ([`Progress`]), the one export the app's windows run at a time, which is a run of
//! the window that started it, and its cancelling ([`Job`]), and a file that only appears once
//! it is whole ([`PartFile`]). Which slides an export holds is in export_snapshot.rs.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

use crate::error::{Error, Result};

/// The error an export the user cancelled ends with.
pub const CANCELLED: &str = "the export was cancelled";
/// The error an export ends with that was started while another runs.
pub const ALREADY_RUNNING: &str = "an export is already running";
/// The error a video ends with that was started while another is recorded, whoever asked for
/// either: the app's windows or the agent's export tool.
pub const ALREADY_RECORDING: &str = "a video is already being exported";
/// The error an export of no slides ends with.
pub const NO_SLIDES: &str = "no slides to export";
/// The error an export of every shown slide ends with when the deck shows none.
pub const NO_SHOWN_SLIDES: &str = "the deck has no shown slides to export";
/// The event the app's windows hear an export's [`Progress`] by.
pub const PROGRESS_EVENT: &str = "export-progress";
/// How often a waiting export looks whether it was cancelled.
const POLL: Duration = Duration::from_millis(100);
/// How long a video waits for the one before it to let go of its window before it fails with
/// [`ALREADY_RECORDING`]: an export that was cancelled, or whose window went away (see
/// [`abandon`]), is still winding down then, and the next was started in good faith.
const RECORDING_WAIT: Duration = Duration::from_secs(10);

/// What an export is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// Saying narration that has no up-to-date audio (a video); counts slides.
    Narration,
    /// Going through the slides: capturing a PDF's decor, reading a PowerPoint file's
    /// elements, saving slide images.
    Slides,
    /// Capturing a PowerPoint file's pictures.
    Pictures,
    /// Recording a video's frames.
    Video,
    /// Printing, packaging or writing the file; nothing is counted.
    Writing,
}

/// How far an export has got: `done` of `total` in its `phase`. A `total` of 0 says it cannot
/// tell how much there is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub phase: Phase,
    pub done: u32,
    pub total: u32,
}

/// How far the export `run` of a window has got, as the window hears it: the frontend makes a
/// run's name when it starts an export, and shows only what is said of the run it is waiting
/// for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunProgress<'a> {
    pub run: &'a str,
    #[serde(flatten)]
    pub progress: Progress,
}

/// The export the app's windows are running, if any: only one may at a time.
static RUNNING: Runs = Runs::new();

/// The video being recorded, if any, for the app's windows or for the agent: only one may be
/// at a time, as its window is the one of its kind.
static RECORDING: Slot = Slot::new();

/// The most cancelled runs remembered that had not started yet (see [`Runs::cancel`]).
const EARLY_CANCELS: usize = 32;

/// The one export the app's windows run.
struct Run {
    /// The name the frontend gave it.
    name: String,
    /// The label of the window that started it.
    window: String,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct RunsState {
    running: Option<Run>,
    /// Runs cancelled before they started, oldest first: Cancel was pressed while the export
    /// had not reached the backend yet.
    cancelled_early: VecDeque<String>,
}

/// Where the app's one running export is kept, by its run and its window.
struct Runs(Mutex<RunsState>);

impl Runs {
    const fn new() -> Runs {
        Runs(Mutex::new(RunsState {
            running: None,
            cancelled_early: VecDeque::new(),
        }))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, RunsState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes the slot for the export `run` of `window`; its cancel flag. A run that was
    /// cancelled before it got here fails with [`CANCELLED`], and any other fails with
    /// [`ALREADY_RUNNING`] while another has the slot.
    fn take(&self, run: &str, window: &str) -> Result<Arc<AtomicBool>> {
        let mut state = self.lock();
        if let Some(at) = state.cancelled_early.iter().position(|name| name == run) {
            state.cancelled_early.remove(at);
            return Err(Error::msg(CANCELLED));
        }
        if state.running.is_some() {
            return Err(Error::msg(ALREADY_RUNNING));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        state.running = Some(Run {
            name: run.to_string(),
            window: window.to_string(),
            cancel: cancel.clone(),
        });
        Ok(cancel)
    }

    /// Frees the slot, if `cancel` is the export that has it.
    fn free(&self, cancel: &Arc<AtomicBool>) {
        let mut state = self.lock();
        if state
            .running
            .as_ref()
            .is_some_and(|run| Arc::ptr_eq(&run.cancel, cancel))
        {
            state.running = None;
        }
    }

    /// Cancels the export `run`, and no other. One that has not started yet is remembered, and
    /// ends cancelled as soon as it does; only the last few are, as a run that never starts
    /// (or has long ended) is never asked about again.
    fn cancel(&self, run: &str) {
        let mut state = self.lock();
        match state.running.as_ref().filter(|running| running.name == run) {
            Some(running) => running.cancel.store(true, Ordering::SeqCst),
            None => {
                if state.cancelled_early.iter().any(|name| name == run) {
                    return;
                }
                if state.cancelled_early.len() >= EARLY_CANCELS {
                    state.cancelled_early.pop_front();
                }
                state.cancelled_early.push_back(run.to_string());
            }
        }
    }

    /// Cancels the export `window` started, if it is the one running, and frees its slot at
    /// once: nobody waits for it any more (the window was closed, or its page loaded again),
    /// so the next export need not either while this one winds down.
    fn abandon(&self, window: &str) {
        let mut state = self.lock();
        if state
            .running
            .as_ref()
            .is_some_and(|run| run.window == window)
        {
            if let Some(run) = state.running.take() {
                run.cancel.store(true, Ordering::SeqCst);
            }
        }
    }

    /// What the exports make of `event` of the window `window`: one that is destroyed
    /// abandons its export.
    fn window_event(&self, window: &str, event: &tauri::WindowEvent) {
        if let tauri::WindowEvent::Destroyed = event {
            self.abandon(window);
        }
    }
}

/// Where the one video being recorded is kept.
struct Slot(Mutex<Option<Arc<AtomicBool>>>);

impl Slot {
    const fn new() -> Slot {
        Slot(Mutex::new(None))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Arc<AtomicBool>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes the slot; what it is held by. It fails with `taken` while another has it.
    fn take(&self, taken: &str) -> Result<Arc<AtomicBool>> {
        let mut running = self.lock();
        if running.is_some() {
            return Err(Error::msg(taken));
        }
        let held = Arc::new(AtomicBool::new(false));
        *running = Some(held.clone());
        Ok(held)
    }

    /// Frees the slot, if `held` is what has it.
    fn free(&self, held: &Arc<AtomicBool>) {
        let mut running = self.lock();
        if running.as_ref().is_some_and(|c| Arc::ptr_eq(c, held)) {
            *running = None;
        }
    }
}

/// Stops the export `run` of the app's windows, and no other; it ends with [`CANCELLED`]. A
/// run that has not started yet ends so as soon as it does.
pub fn cancel(run: &str) {
    RUNNING.cancel(run);
}

/// Stops the export the window `window` started, if it still runs, and lets the next start:
/// for a window that was closed, or whose page loaded again and so waits for nothing.
pub fn abandon(window: &str) {
    RUNNING.abandon(window);
}

/// Tells the exports of an `event` of the window `window`, which every app that runs exports
/// does for each of its windows' events (lib.rs, and the export smoke test): an export a
/// destroyed window started has nobody left to wait for it, and ends (see [`abandon`]).
pub fn window_event(window: &str, event: &tauri::WindowEvent) {
    RUNNING.window_event(window, event);
}

/// A video being recorded: the next can start once this is dropped.
pub struct Recording {
    held: Arc<AtomicBool>,
    slot: &'static Slot,
}

impl Recording {
    fn in_slot(slot: &'static Slot) -> Result<Recording> {
        Ok(Recording {
            held: slot.take(ALREADY_RECORDING)?,
            slot,
        })
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.slot.free(&self.held);
    }
}

/// Starts recording the video of `job`. While another is recorded it waits a little for that
/// one to end, as an export that was cancelled or abandoned (see [`abandon`]) frees the app's
/// slot at once and lets go of its window a moment later; it fails with [`ALREADY_RECORDING`]
/// when the other is still recording then, and with [`CANCELLED`] when `job` is cancelled
/// while it waits.
pub async fn recording(job: &Job<'_>) -> Result<Recording> {
    wait_for(job, RECORDING_WAIT, || Recording::in_slot(&RECORDING)).await
}

/// What `take` gives once it gives something, trying again for `wait` at most; then its error.
async fn wait_for<T>(job: &Job<'_>, wait: Duration, take: impl Fn() -> Result<T>) -> Result<T> {
    let until = std::time::Instant::now() + wait;
    loop {
        job.check()?;
        match take() {
            Err(_) if std::time::Instant::now() < until => tokio::time::sleep(POLL).await,
            taken => return taken,
        }
    }
}

/// One export as it runs: where it says how far it is, and whether it was cancelled.
pub struct Job<'a> {
    cancel: Arc<AtomicBool>,
    /// The slot it has while it runs, when it is the app's one export.
    slot: Option<&'static Runs>,
    progress: Box<dyn Fn(Progress) + Send + Sync + 'a>,
}

impl<'a> Job<'a> {
    /// The app's one running export: the run `run` of the window `window`, telling `progress`
    /// how far it is. It fails with [`ALREADY_RUNNING`] while another runs, and with
    /// [`CANCELLED`] when the run was cancelled before it got here. The next can start once
    /// this is dropped, which it is however the export ends, or once its window lets go of it
    /// (see [`abandon`]).
    pub fn start(
        run: &str,
        window: &str,
        progress: impl Fn(Progress) + Send + Sync + 'a,
    ) -> Result<Job<'a>> {
        Job::in_slot(&RUNNING, run, window, progress)
    }

    fn in_slot(
        slot: &'static Runs,
        run: &str,
        window: &str,
        progress: impl Fn(Progress) + Send + Sync + 'a,
    ) -> Result<Job<'a>> {
        Ok(Job {
            cancel: slot.take(run, window)?,
            slot: Some(slot),
            progress: Box::new(progress),
        })
    }

    /// An export beside the app's one, which [`cancel`] does not stop: one the agent's export
    /// tool asked for.
    pub fn unguarded(progress: impl Fn(Progress) + Send + Sync + 'a) -> Job<'a> {
        Job {
            cancel: Arc::new(AtomicBool::new(false)),
            slot: None,
            progress: Box::new(progress),
        }
    }

    /// An export that tells no one how far it is and cannot be cancelled.
    pub fn silent() -> Job<'static> {
        Job::unguarded(|_| {})
    }

    /// An export beside the app's one that cancels itself as soon as it says it is as far as
    /// `when` holds for: what pressing Cancel at that moment does, for the checks of it.
    pub fn cancelling(when: impl Fn(Progress) -> bool + Send + Sync + 'static) -> Job<'static> {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        Job {
            cancel,
            slot: None,
            progress: Box::new(move |progress| {
                if when(progress) {
                    flag.store(true, Ordering::SeqCst);
                }
            }),
        }
    }

    /// The flag that is set once the export is cancelled, for a thread of its own to watch.
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    /// Says how far the export is.
    pub fn report(&self, phase: Phase, done: usize, total: usize) {
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        (self.progress)(Progress {
            phase,
            done: count(done),
            total: count(total),
        });
    }

    /// Says the export is writing its file.
    pub fn writing(&self) {
        self.report(Phase::Writing, 0, 0);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Fails with [`CANCELLED`] once the export was cancelled; asked between its steps.
    pub fn check(&self) -> Result<()> {
        match self.is_cancelled() {
            true => Err(Error::msg(CANCELLED)),
            false => Ok(()),
        }
    }

    /// Resolves once the export is cancelled.
    pub async fn cancelled(&self) {
        while !self.is_cancelled() {
            tokio::time::sleep(POLL).await;
        }
    }

    /// What `step` gives, or [`CANCELLED`] as soon as the export is cancelled while it runs.
    pub async fn unless_cancelled<T>(
        &self,
        step: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        self.check()?;
        tokio::select! {
            done = step => done,
            _ = self.cancelled() => Err(Error::msg(CANCELLED)),
        }
    }
}

impl Drop for Job<'_> {
    fn drop(&mut self) {
        if let Some(slot) = self.slot {
            slot.free(&self.cancel);
        }
    }
}

/// A file being written next to where it goes, under another name: it takes its place only
/// once it is whole ([`PartFile::commit`]), and is removed when dropped before. A failed or
/// cancelled export so leaves nothing behind, and a file it was to replace as it was.
///
/// Its name while it is written is short and its own (`.1a2b3c4d.part.pdf`), whatever the file
/// is called: a name as long as a file name may be has no room for more. Where the file goes
/// is a link, it is written to what the link names, and the link stays one.
pub struct PartFile {
    part: PathBuf,
    dest: PathBuf,
    committed: bool,
}

/// The longest extension a part file keeps, in bytes.
const MAX_EXTENSION: usize = 16;

/// How many links are followed from a destination to the file it names.
const MAX_LINKS: usize = 16;

/// The file that writing to `dest` writes: `dest` itself, or what it names when it is a
/// symbolic link (to a file that need not exist yet), through as many links as it takes.
fn written_through(dest: &Path) -> PathBuf {
    let mut file = dest.to_path_buf();
    for _ in 0..MAX_LINKS {
        let Ok(target) = std::fs::read_link(&file) else {
            break;
        };
        // A relative link is read from the folder it is in; an absolute one replaces it.
        file = file.parent().unwrap_or(Path::new("")).join(target);
    }
    file
}

impl PartFile {
    /// For the file `dest`, with its extension, as some writers go by it.
    pub fn new(dest: &Path) -> PartFile {
        let dest = written_through(dest);
        let unique = uuid::Uuid::new_v4().simple().to_string();
        let mut part_name = format!(".{}.part", &unique[..8]);
        // An extension is what a writer may know the kind of file by; one too long to be that
        // is left off, as the name must stay short.
        let extension = dest.extension().map(|e| e.to_string_lossy());
        if let Some(extension) = extension.filter(|e| e.len() <= MAX_EXTENSION) {
            part_name.push('.');
            part_name.push_str(&extension);
        }
        PartFile {
            part: dest.with_file_name(part_name),
            dest,
            committed: false,
        }
    }

    /// Where to write.
    pub fn path(&self) -> &Path {
        &self.part
    }

    /// Puts what was written where it goes, in place of a file there.
    pub fn commit(mut self) -> Result<()> {
        std::fs::rename(&self.part, &self.dest)?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

/// Writes the bytes `make` gives to `dest`, off the async threads, telling `job` it is writing.
/// The file takes its place only once it is whole and the export was not cancelled meanwhile:
/// a failed or cancelled write leaves nothing behind, and a file at `dest` as it was.
pub async fn write_file(
    dest: &Path,
    job: &Job<'_>,
    make: impl FnOnce() -> Result<Vec<u8>> + Send + 'static,
) -> Result<()> {
    job.check()?;
    job.writing();
    let part = PartFile::new(dest);
    let to = part.path().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::write(to, make()?)?;
        Ok::<(), Error>(())
    })
    .await
    .map_err(|e| Error::msg(format!("writing the file failed: {e}")))??;
    job.check()?;
    part.commit()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn progress_reads_as_the_frontend_expects() {
        let json = |phase| {
            serde_json::to_string(&Progress {
                phase,
                done: 3,
                total: 12,
            })
            .unwrap()
        };
        assert_eq!(
            json(Phase::Narration),
            r#"{"phase":"narration","done":3,"total":12}"#
        );
        for (phase, name) in [
            (Phase::Slides, "slides"),
            (Phase::Pictures, "pictures"),
            (Phase::Video, "video"),
            (Phase::Writing, "writing"),
        ] {
            assert!(json(phase).contains(&format!("\"phase\":\"{name}\"")));
        }
        // As a window hears it: with the run it is of.
        let heard = serde_json::to_string(&RunProgress {
            run: "r-1",
            progress: Progress {
                phase: Phase::Video,
                done: 3,
                total: 12,
            },
        })
        .unwrap();
        assert_eq!(
            heard,
            r#"{"run":"r-1","phase":"video","done":3,"total":12}"#
        );
        assert_eq!(CANCELLED, "the export was cancelled");
        assert_eq!(ALREADY_RUNNING, "an export is already running");
        assert_eq!(PROGRESS_EVENT, "export-progress");
    }

    #[test]
    fn only_one_export_runs_at_a_time_and_only_its_run_is_cancelled() {
        static SLOT: Runs = Runs::new();
        let first = Job::in_slot(&SLOT, "one", "main", |_| {}).unwrap();
        let second = Job::in_slot(&SLOT, "two", "main", |_| {}).err().unwrap();
        assert_eq!(second.to_string(), ALREADY_RUNNING);
        let beside = Job::unguarded(|_| {});
        assert!(first.check().is_ok());
        SLOT.cancel("one");
        assert!(first.is_cancelled());
        assert_eq!(first.check().unwrap_err().to_string(), CANCELLED);
        assert!(!beside.is_cancelled(), "the agent's export goes on");
        drop(first);
        let again = Job::in_slot(&SLOT, "three", "main", |_| {}).unwrap();
        assert!(!again.is_cancelled(), "a new export starts uncancelled");
    }

    #[test]
    fn one_window_cannot_cancel_anothers_export() {
        static SLOT: Runs = Runs::new();
        let video = Job::in_slot(&SLOT, "video-run", "main", |_| {}).unwrap();
        // Another window presses Cancel on its own export, which never got the slot.
        SLOT.cancel("other-run");
        assert!(!video.is_cancelled());
        SLOT.cancel("");
        assert!(!video.is_cancelled());
        // Nor does that window closing or loading again end it.
        SLOT.abandon("window-2");
        assert!(!video.is_cancelled());
        assert!(Job::in_slot(&SLOT, "next", "window-2", |_| {}).is_err());
        SLOT.cancel("video-run");
        assert!(video.is_cancelled());
    }

    #[test]
    fn a_failed_start_leaves_the_running_export_its_slot() {
        static SLOT: Runs = Runs::new();
        let first = Job::in_slot(&SLOT, "one", "main", |_| {}).unwrap();
        assert!(Job::in_slot(&SLOT, "two", "main", |_| {}).is_err());
        assert!(
            Job::in_slot(&SLOT, "two", "main", |_| {}).is_err(),
            "still taken"
        );
        SLOT.cancel("one");
        assert!(first.is_cancelled());
    }

    #[test]
    fn an_export_whose_window_went_away_does_not_block_the_next() {
        static SLOT: Runs = Runs::new();
        // A video is started, and its window is reloaded (or closed) while it records.
        let orphan = Job::in_slot(&SLOT, "video-run", "main", |_| {}).unwrap();
        SLOT.abandon("main");
        assert!(orphan.is_cancelled(), "it stops, as nobody waits for it");
        assert_eq!(orphan.check().unwrap_err().to_string(), CANCELLED);
        // The next export starts at once, while the old one still winds down.
        let next = Job::in_slot(&SLOT, "html-run", "main", |_| {}).unwrap();
        assert!(!next.is_cancelled());
        // The old one ending does not free the slot the new one has.
        drop(orphan);
        assert!(Job::in_slot(&SLOT, "third", "window-2", |_| {}).is_err());
        assert!(!next.is_cancelled());
        drop(next);
        // With nothing running, a window going away changes nothing.
        SLOT.abandon("main");
        assert!(Job::in_slot(&SLOT, "fourth", "main", |_| {}).is_ok());
    }

    #[test]
    fn a_destroyed_window_abandons_its_export_and_no_other_event_does() {
        static SLOT: Runs = Runs::new();
        let job = Job::in_slot(&SLOT, "video-run", "main", |_| {}).unwrap();
        SLOT.window_event("main", &tauri::WindowEvent::Focused(false));
        SLOT.window_event("main", &tauri::WindowEvent::Moved(Default::default()));
        // Another window is closed: a hidden export window, or one beside it.
        SLOT.window_event("video-export", &tauri::WindowEvent::Destroyed);
        assert!(!job.is_cancelled());
        assert!(Job::in_slot(&SLOT, "next", "window-2", |_| {}).is_err());
        SLOT.window_event("main", &tauri::WindowEvent::Destroyed);
        assert!(job.is_cancelled());
        assert!(Job::in_slot(&SLOT, "next", "window-2", |_| {}).is_ok());
    }

    #[tokio::test]
    async fn a_video_waits_a_little_for_the_one_before_it_to_let_go() {
        static VIDEOS: Slot = Slot::new();
        let take = || Recording::in_slot(&VIDEOS);
        let job = Job::unguarded(|_| {});
        // An abandoned video still winds down: the next one gets its turn once it has.
        let orphan = take().unwrap();
        let ended = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(orphan);
        });
        let next = wait_for(&job, Duration::from_secs(5), take).await;
        assert!(next.is_ok(), "it started once the other had ended");
        ended.join().unwrap();
        // One that really is being recorded is the old error, after the wait.
        let late = wait_for(&job, Duration::from_millis(250), take).await;
        assert_eq!(late.err().unwrap().to_string(), ALREADY_RECORDING);
        // Cancelled while it waits, it ends cancelled rather than going on waiting.
        let cancelling = Job::cancelling(|_| true);
        cancelling.report(Phase::Narration, 0, 1);
        let waited = wait_for(&cancelling, Duration::from_secs(60), take).await;
        assert_eq!(waited.err().unwrap().to_string(), CANCELLED);
        drop(next);
        assert!(wait_for(&job, Duration::ZERO, take).await.is_ok());
    }

    #[test]
    fn a_cancel_that_comes_before_its_export_is_not_lost() {
        static SLOT: Runs = Runs::new();
        // Cancel is pressed while the save panel's answer is still on its way to the backend.
        SLOT.cancel("early");
        SLOT.cancel("early");
        let cancelled = Job::in_slot(&SLOT, "early", "main", |_| {}).err().unwrap();
        assert_eq!(cancelled.to_string(), CANCELLED);
        // It took no slot, and is forgotten: the next export runs.
        let next = Job::in_slot(&SLOT, "next", "main", |_| {}).unwrap();
        assert!(!next.is_cancelled());
        drop(next);
        assert!(Job::in_slot(&SLOT, "early", "main", |_| {}).is_ok());

        // A cancelled run ends cancelled even while another export has the slot.
        let running = Job::in_slot(&SLOT, "running", "main", |_| {}).unwrap();
        SLOT.cancel("queued");
        let queued = Job::in_slot(&SLOT, "queued", "window-2", |_| {})
            .err()
            .unwrap();
        assert_eq!(queued.to_string(), CANCELLED);
        assert!(!running.is_cancelled());
    }

    #[test]
    fn only_the_last_few_early_cancels_are_remembered() {
        static SLOT: Runs = Runs::new();
        for n in 0..EARLY_CANCELS * 4 {
            SLOT.cancel(&format!("run-{n}"));
        }
        assert_eq!(SLOT.lock().cancelled_early.len(), EARLY_CANCELS);
        // The oldest are forgotten, the newest still end cancelled.
        let old = Job::in_slot(&SLOT, "run-0", "main", |_| {}).unwrap();
        drop(old);
        let last = format!("run-{}", EARLY_CANCELS * 4 - 1);
        let new = Job::in_slot(&SLOT, &last, "main", |_| {}).err().unwrap();
        assert_eq!(new.to_string(), CANCELLED);
        assert_eq!(SLOT.lock().cancelled_early.len(), EARLY_CANCELS - 1);
    }

    #[test]
    fn the_slot_is_freed_when_an_export_panics() {
        static SLOT: Runs = Runs::new();
        let panicked = std::panic::catch_unwind(|| {
            let _job = Job::in_slot(&SLOT, "one", "main", |_| {}).unwrap();
            panic!("the export broke");
        });
        assert!(panicked.is_err());
        assert!(Job::in_slot(&SLOT, "two", "main", |_| {}).is_ok());
    }

    #[test]
    fn only_one_video_is_recorded_at_a_time_beside_the_other_exports() {
        static VIDEOS: Slot = Slot::new();
        static EXPORTS: Runs = Runs::new();
        // The agent records a video: the app's windows can still export anything else.
        let agents = Recording::in_slot(&VIDEOS).unwrap();
        let pdf = Job::in_slot(&EXPORTS, "pdf", "main", |_| {}).unwrap();
        drop(pdf);
        // A video of the app's takes its export slot, then finds one being recorded.
        let video = Job::in_slot(&EXPORTS, "video", "main", |_| {}).unwrap();
        let second = Recording::in_slot(&VIDEOS).err().unwrap();
        assert_eq!(second.to_string(), "a video is already being exported");
        // Cancelling the app's export does not free the agent's recording.
        EXPORTS.cancel("video");
        EXPORTS.abandon("main");
        drop(video);
        assert!(Recording::in_slot(&VIDEOS).is_err(), "still recording");
        drop(agents);
        let next = Recording::in_slot(&VIDEOS).unwrap();
        // The app's long export does not stop the agent's video either.
        let _images = Job::in_slot(&EXPORTS, "images", "main", |_| {}).unwrap();
        drop(next);
        assert!(Recording::in_slot(&VIDEOS).is_ok());
    }

    #[test]
    fn a_job_can_cancel_itself_at_a_point_and_hands_out_its_flag() {
        let job = Job::cancelling(|p| p.phase == Phase::Slides && p.done == 1);
        let flag = job.cancel_flag();
        job.report(Phase::Slides, 0, 3);
        job.writing();
        assert!(job.check().is_ok());
        assert!(!flag.load(Ordering::SeqCst));
        job.report(Phase::Slides, 1, 3);
        assert_eq!(job.check().unwrap_err().to_string(), CANCELLED);
        assert!(flag.load(Ordering::SeqCst), "a thread watching it sees it");
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn a_written_file_takes_its_place_and_says_so() {
        let dir = TempDir::new("export-job");
        let dest = dir.join("Talk.pptx");
        let heard = Mutex::new(Vec::new());
        let job = Job::unguarded(|p: Progress| heard.lock().unwrap().push(p.phase));
        write_file(&dest, &job, || Ok(b"whole".to_vec()))
            .await
            .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"whole");
        assert_eq!(entries(&dir), ["Talk.pptx"]);
        assert_eq!(*heard.lock().unwrap(), [Phase::Writing]);
    }

    #[tokio::test]
    async fn a_cancelled_or_failed_write_leaves_nothing_and_the_old_file() {
        let dir = TempDir::new("export-job");
        let dest = dir.join("Talk.pptx");
        std::fs::write(&dest, "old").unwrap();

        // Cancelled before it starts: nothing is made at all.
        let before = Job::cancelling(|_| true);
        before.writing();
        let made = Arc::new(AtomicBool::new(false));
        let flag = made.clone();
        let err = write_file(&dest, &before, move || {
            flag.store(true, Ordering::SeqCst);
            Ok(Vec::new())
        })
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), CANCELLED);
        assert!(!made.load(Ordering::SeqCst));

        // Cancelled while it writes: the whole file is thrown away.
        let during = Job::cancelling(|p| p.phase == Phase::Writing);
        let err = write_file(&dest, &during, || Ok(b"new".to_vec()))
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), CANCELLED);

        // Failed to make, and failed to write (its folder is gone).
        let err = write_file(&dest, &Job::silent(), || Err(Error::msg("broke")))
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "broke");
        let nowhere = dir.join("gone/Talk.pptx");
        assert!(write_file(&nowhere, &Job::silent(), || Ok(Vec::new()))
            .await
            .is_err());

        assert_eq!(entries(&dir), ["Talk.pptx"], "no part file is left");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "old");
    }

    #[test]
    fn a_job_tells_how_far_it_is() {
        let heard = Mutex::new(Vec::new());
        let job = Job::unguarded(|p| heard.lock().unwrap().push(p));
        job.report(Phase::Slides, 2, 7);
        job.writing();
        job.report(Phase::Video, usize::MAX, usize::MAX);
        drop(job);
        let heard = heard.into_inner().unwrap();
        assert_eq!(
            heard[0],
            Progress {
                phase: Phase::Slides,
                done: 2,
                total: 7
            }
        );
        assert_eq!(
            heard[1],
            Progress {
                phase: Phase::Writing,
                done: 0,
                total: 0
            }
        );
        assert_eq!((heard[2].done, heard[2].total), (u32::MAX, u32::MAX));
    }

    #[tokio::test]
    async fn a_step_ends_when_the_export_is_cancelled() {
        static SLOT: Runs = Runs::new();
        let job = Job::in_slot(&SLOT, "one", "main", |_| {}).unwrap();
        assert_eq!(job.unless_cancelled(async { Ok(7) }).await.unwrap(), 7);
        let failed = job
            .unless_cancelled(async { Err::<(), _>(Error::msg("broke")) })
            .await;
        assert_eq!(failed.unwrap_err().to_string(), "broke");
        let forever = job.unless_cancelled(async {
            std::future::pending::<()>().await;
            Ok(())
        });
        let cancel = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            SLOT.cancel("one");
        };
        let (ended, ()) = tokio::join!(forever, cancel);
        assert_eq!(ended.unwrap_err().to_string(), CANCELLED);
        let after = job.unless_cancelled(async { Ok(()) }).await;
        assert_eq!(after.unwrap_err().to_string(), CANCELLED);
    }

    #[test]
    fn a_part_file_takes_its_place_only_when_committed() {
        let dir = TempDir::new("export-job");
        let dest = dir.join("Talk.pdf");
        std::fs::write(&dest, "old").unwrap();

        let part = PartFile::new(&dest);
        assert_eq!(part.path().parent(), dest.parent());
        assert_eq!(part.path().extension().unwrap(), "pdf");
        assert_ne!(part.path(), dest);
        std::fs::write(part.path(), "half").unwrap();
        let path = part.path().to_path_buf();
        drop(part);
        assert!(!path.exists(), "nothing is left behind");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "old");

        let part = PartFile::new(&dest);
        std::fs::write(part.path(), "new").unwrap();
        let path = part.path().to_path_buf();
        part.commit().unwrap();
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

        // Never written: there is nothing to put in place.
        assert!(PartFile::new(&dir.join("none")).commit().is_err());
        assert_ne!(
            PartFile::new(&dest).path(),
            PartFile::new(&dest).path(),
            "two exports to one file do not share"
        );
    }

    #[test]
    fn a_file_with_the_longest_name_there_is_can_be_written() {
        let dir = TempDir::canonical("export-job");
        // 255 bytes: as long as a file name may be on every platform's file systems.
        let name = format!("{}.pdf", "n".repeat(251));
        assert_eq!(name.len(), 255);
        let dest = dir.join(&name);
        let part = PartFile::new(&dest);
        let part_name = part
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(part_name.len() <= 32, "{part_name}");
        assert!(part_name.starts_with('.') && part_name.ends_with(".part.pdf"));
        std::fs::write(part.path(), "whole").unwrap();
        part.commit().unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "whole");
        assert_eq!(entries(&dir), [name]);
        // An extension that long is not kept: the name stays short.
        let odd = dir.join(format!("a.{}", "x".repeat(253)));
        let part = PartFile::new(&odd);
        assert!(part.path().file_name().unwrap().len() <= 32);
        std::fs::write(part.path(), "odd").unwrap();
        part.commit().unwrap();
        assert_eq!(std::fs::read_to_string(&odd).unwrap(), "odd");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_destination_that_is_a_link_is_written_through() {
        use std::os::unix::fs::symlink;
        let dir = TempDir::canonical("export-job");
        std::fs::create_dir(dir.join("real")).unwrap();
        let target = dir.join("real/Talk.pdf");
        std::fs::write(&target, "old").unwrap();
        // A relative link, as `ln -s real/Talk.pdf Talk.pdf` makes it.
        let link = dir.join("Talk.pdf");
        symlink("real/Talk.pdf", &link).unwrap();
        write_file(&link, &Job::silent(), || Ok(b"new".to_vec()))
            .await
            .unwrap();
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new");
        assert_eq!(entries(&dir), ["Talk.pdf", "real"]);
        assert_eq!(entries(&dir.join("real")), ["Talk.pdf"]);

        // A link to a link, absolute, and to a file that is not there yet.
        let second = dir.join("Second.pdf");
        symlink(&link, &second).unwrap();
        let part = PartFile::new(&second);
        assert_eq!(part.path().parent().unwrap(), dir.join("real"));
        std::fs::write(part.path(), "newer").unwrap();
        part.commit().unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "newer");
        let dangling = dir.join("Later.pdf");
        symlink(dir.join("real/Later.pdf"), &dangling).unwrap();
        write_file(&dangling, &Job::silent(), || Ok(b"made".to_vec()))
            .await
            .unwrap();
        assert!(dangling
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(
            std::fs::read_to_string(dir.join("real/Later.pdf")).unwrap(),
            "made"
        );

        // A failed write leaves the link and its file as they were.
        let failed = write_file(&link, &Job::silent(), || Err(Error::msg("broke"))).await;
        assert!(failed.is_err());
        assert_eq!(std::fs::read_to_string(&link).unwrap(), "newer");
        assert_eq!(entries(&dir.join("real")), ["Later.pdf", "Talk.pdf"]);
        // Links that go round in a circle end, with an error from the write.
        symlink(dir.join("b"), dir.join("a")).unwrap();
        symlink(dir.join("a"), dir.join("b")).unwrap();
        let _ = PartFile::new(&dir.join("a"));
    }
}
