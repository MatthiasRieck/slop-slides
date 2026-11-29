//! What the exports share (pdf.rs, pptx/export, video, the slide images of export.rs): how far
//! one is ([`Progress`]), the one export the app's windows run at a time and its cancelling
//! ([`Job`]), which slides an export holds ([`Selection`]), and a file that only appears once
//! it is whole ([`PartFile`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

use crate::deck::Deck;
use crate::error::{Error, Result};
use crate::html;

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

/// The export the app's windows are running, if any: only one may at a time.
static RUNNING: Slot = Slot::new();

/// The video being recorded, if any, for the app's windows or for the agent: only one may be
/// at a time, as its window is the one of its kind.
static RECORDING: Slot = Slot::new();

/// Where the one running export's cancel flag is kept.
struct Slot(Mutex<Option<Arc<AtomicBool>>>);

impl Slot {
    const fn new() -> Slot {
        Slot(Mutex::new(None))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Arc<AtomicBool>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes the slot for a new export, not cancelled; its cancel flag. It fails with `taken`
    /// while another has it.
    fn take(&self, taken: &str) -> Result<Arc<AtomicBool>> {
        let mut running = self.lock();
        if running.is_some() {
            return Err(Error::msg(taken));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *running = Some(cancel.clone());
        Ok(cancel)
    }

    /// Frees the slot, if `cancel` is the export that has it.
    fn free(&self, cancel: &Arc<AtomicBool>) {
        let mut running = self.lock();
        if running.as_ref().is_some_and(|c| Arc::ptr_eq(c, cancel)) {
            *running = None;
        }
    }

    /// Cancels the export that has the slot, if any.
    fn cancel(&self) {
        if let Some(cancel) = self.lock().as_ref() {
            cancel.store(true, Ordering::SeqCst);
        }
    }
}

/// Stops the running export, if any; it ends with [`CANCELLED`].
pub fn cancel() {
    RUNNING.cancel();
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

/// Starts recording a video; it fails with [`ALREADY_RECORDING`] while another is recorded.
pub fn recording() -> Result<Recording> {
    Recording::in_slot(&RECORDING)
}

/// One export as it runs: where it says how far it is, and whether it was cancelled.
pub struct Job<'a> {
    cancel: Arc<AtomicBool>,
    /// The slot it has while it runs, when it is the app's one export.
    slot: Option<&'static Slot>,
    progress: Box<dyn Fn(Progress) + Send + Sync + 'a>,
}

impl<'a> Job<'a> {
    /// The app's one running export, telling `progress` how far it is; it fails with
    /// [`ALREADY_RUNNING`] while another runs. The next can start once this is dropped.
    pub fn start(progress: impl Fn(Progress) + Send + Sync + 'a) -> Result<Job<'a>> {
        Job::in_slot(&RUNNING, progress)
    }

    fn in_slot(
        slot: &'static Slot,
        progress: impl Fn(Progress) + Send + Sync + 'a,
    ) -> Result<Job<'a>> {
        Ok(Job {
            cancel: slot.take(ALREADY_RUNNING)?,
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

/// The slides an export holds, in the deck's order.
#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    /// Their ids, as the deck names them.
    pub ids: Vec<String>,
    /// Their places in the deck.
    pub indexes: Vec<usize>,
    /// Whether they are the slides the deck shows anyway, as no list was given.
    pub as_shown: bool,
}

impl Selection {
    /// The slides of `deck` that `slides` names, hidden or not; every slide that is not hidden
    /// for None. An id the deck does not have names nothing. Selecting no slide is an error.
    pub fn of(deck: &Deck, slides: Option<&[String]>) -> Result<Selection> {
        let picked: Vec<(usize, &crate::deck::Slide)> = deck
            .slides
            .iter()
            .enumerate()
            .filter(|(_, slide)| match slides {
                Some(ids) => ids.contains(&slide.id),
                None => !slide.hidden,
            })
            .collect();
        if picked.is_empty() {
            return Err(Error::msg(match slides {
                Some(_) => NO_SLIDES,
                None => NO_SHOWN_SLIDES,
            }));
        }
        Ok(Selection {
            ids: picked.iter().map(|(_, slide)| slide.id.clone()).collect(),
            indexes: picked.iter().map(|(index, _)| *index).collect(),
            as_shown: slides.is_none(),
        })
    }

    /// Whether the slide at `index` of the deck is one of them.
    pub fn has(&self, index: usize) -> bool {
        self.indexes.binary_search(&index).is_ok()
    }

    /// The query a hidden export window loads the deck with (see protocol.rs) so that it shows
    /// exactly these slides: `state` (`print` or `static&print`), with `only=` when they are
    /// not the slides the deck shows anyway.
    pub fn query(&self, state: &str) -> String {
        match self.as_shown {
            true => state.to_string(),
            false => format!("{state}&only={}", html::index_list(&self.indexes)),
        }
    }
}

/// A file being written next to where it goes, under another name: it takes its place only
/// once it is whole ([`PartFile::commit`]), and is removed when dropped before. A failed or
/// cancelled export so leaves nothing behind, and a file it was to replace as it was.
pub struct PartFile {
    part: PathBuf,
    dest: PathBuf,
    committed: bool,
}

impl PartFile {
    /// For the file `dest`, with its extension, as some writers go by it.
    pub fn new(dest: &Path) -> PartFile {
        let name = |part: Option<&std::ffi::OsStr>| {
            part.map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let unique = uuid::Uuid::new_v4().simple().to_string();
        let mut part_name = format!(".{}.{}.part", name(dest.file_stem()), &unique[..8]);
        if let Some(extension) = dest.extension() {
            part_name.push('.');
            part_name.push_str(&extension.to_string_lossy());
        }
        PartFile {
            part: dest.with_file_name(part_name),
            dest: dest.to_path_buf(),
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

    /// A deck of the slides a, b (hidden), one without an id, and d (hidden).
    pub(crate) const DECK: &str = "<html><head><title>Talk</title></head><body><main class=\"deck\">\n  <div class=\"deck-section\" data-title=\"Intro\"></div>\n  <section class=\"slide\" id=\"a\">A<aside class=\"notes\">Say hello</aside></section>\n  <section class=\"slide\" data-hidden id=\"b\">B<aside class=\"narration\">Spoken</aside></section>\n  <div class=\"deck-section\" data-title=\"Middle\"></div>\n  <section class=\"slide\">C</section>\n  <div class=\"deck-section\" data-title=\"End\"></div>\n  <section class=\"slide\" id=\"d\" data-hidden>D</section>\n</main></body></html>";

    /// [`DECK`] as a file in a folder of its own, loaded.
    pub(crate) fn deck() -> (TempDir, Deck) {
        let dir = TempDir::canonical("export-job");
        let file = dir.write("deck.html", DECK);
        let deck = crate::deck::load(&file).unwrap();
        (dir, deck)
    }

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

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
        assert_eq!(CANCELLED, "the export was cancelled");
        assert_eq!(ALREADY_RUNNING, "an export is already running");
        assert_eq!(PROGRESS_EVENT, "export-progress");
    }

    #[test]
    fn only_one_export_runs_at_a_time_and_only_it_is_cancelled() {
        static SLOT: Slot = Slot::new();
        let first = Job::in_slot(&SLOT, |_| {}).unwrap();
        let second = Job::in_slot(&SLOT, |_| {}).err().unwrap();
        assert_eq!(second.to_string(), ALREADY_RUNNING);
        let beside = Job::unguarded(|_| {});
        assert!(first.check().is_ok());
        SLOT.cancel();
        assert!(first.is_cancelled());
        assert_eq!(first.check().unwrap_err().to_string(), CANCELLED);
        assert!(!beside.is_cancelled(), "the agent's export goes on");
        drop(first);
        let again = Job::in_slot(&SLOT, |_| {}).unwrap();
        assert!(!again.is_cancelled(), "a new export starts uncancelled");
        drop(again);
        SLOT.cancel();
        assert!(!Job::in_slot(&SLOT, |_| {}).unwrap().is_cancelled());
    }

    #[test]
    fn a_failed_start_leaves_the_running_export_its_slot() {
        static SLOT: Slot = Slot::new();
        let first = Job::in_slot(&SLOT, |_| {}).unwrap();
        assert!(Job::in_slot(&SLOT, |_| {}).is_err());
        assert!(Job::in_slot(&SLOT, |_| {}).is_err(), "still taken");
        SLOT.cancel();
        assert!(first.is_cancelled());
    }

    #[test]
    fn only_one_video_is_recorded_at_a_time_beside_the_other_exports() {
        static VIDEOS: Slot = Slot::new();
        static EXPORTS: Slot = Slot::new();
        // The agent records a video: the app's windows can still export anything else.
        let agents = Recording::in_slot(&VIDEOS).unwrap();
        let pdf = Job::in_slot(&EXPORTS, |_| {}).unwrap();
        drop(pdf);
        // A video of the app's takes its export slot, then finds one being recorded.
        let video = Job::in_slot(&EXPORTS, |_| {}).unwrap();
        let second = Recording::in_slot(&VIDEOS).err().unwrap();
        assert_eq!(second.to_string(), "a video is already being exported");
        drop(video);
        // Cancelling the app's export does not free the agent's recording.
        EXPORTS.cancel();
        VIDEOS.cancel();
        assert!(Recording::in_slot(&VIDEOS).is_err(), "still recording");
        drop(agents);
        let next = Recording::in_slot(&VIDEOS).unwrap();
        // The app's long export does not stop the agent's video either.
        let _images = Job::in_slot(&EXPORTS, |_| {}).unwrap();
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
        static SLOT: Slot = Slot::new();
        let job = Job::in_slot(&SLOT, |_| {}).unwrap();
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
            SLOT.cancel();
        };
        let (ended, ()) = tokio::join!(forever, cancel);
        assert_eq!(ended.unwrap_err().to_string(), CANCELLED);
        let after = job.unless_cancelled(async { Ok(()) }).await;
        assert_eq!(after.unwrap_err().to_string(), CANCELLED);
    }

    #[test]
    fn without_a_list_an_export_holds_the_shown_slides() {
        let (_dir, deck) = deck();
        let all = Selection::of(&deck, None).unwrap();
        assert_eq!(all.ids, ["a", deck.slides[2].id.as_str()]);
        assert_eq!(all.indexes, [0, 2]);
        assert_eq!(all.query("static&print"), "static&print");
    }

    #[test]
    fn a_list_names_exactly_its_slides_in_the_decks_order() {
        let (_dir, deck) = deck();
        let unnamed = deck.slides[2].id.clone();
        let picked = Selection::of(
            &deck,
            Some(&[
                "d".to_string(),
                "gone".to_string(),
                "b".to_string(),
                unnamed.clone(),
            ]),
        )
        .unwrap();
        assert_eq!(picked.ids, ["b", unnamed.as_str(), "d"], "hidden ones too");
        assert_eq!(picked.indexes, [1, 2, 3]);
        assert!(picked.has(1) && !picked.has(0));
        assert_eq!(picked.query("print"), "print&only=1-3");
        let shown = Selection::of(&deck, Some(&ids(&["a"]))).unwrap();
        assert_eq!(shown.query("static&print"), "static&print&only=0");
    }

    #[test]
    fn an_export_of_no_slides_is_an_error() {
        let (dir, deck) = deck();
        let none = Selection::of(&deck, Some(&[])).unwrap_err();
        assert_eq!(none.to_string(), "no slides to export");
        let unknown = Selection::of(&deck, Some(&ids(&["gone"]))).unwrap_err();
        assert_eq!(unknown.to_string(), NO_SLIDES);
        let file = dir.write(
            "hidden.html",
            "<main class=\"deck\"><section class=\"slide\" data-hidden id=\"a\"></section></main>",
        );
        let hidden = crate::deck::load(&file).unwrap();
        let err = Selection::of(&hidden, None).unwrap_err();
        assert_eq!(err.to_string(), NO_SHOWN_SLIDES);
        assert!(Selection::of(&hidden, Some(&ids(&["a"]))).is_ok());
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
}
