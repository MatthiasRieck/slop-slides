//! Video export: the deck as an AV1 MP4, each shown slide on screen for the same time, with
//! its entrance animations, slide fades and hero morphs playing as the presenter shows them.
//! With narration, each slide's narration (see narration/) is said over it, after a pause,
//! and the slide stays until a pause after it ends: longer than the set time, if need be.
//! The narration timeline can set otherwise: how long a slide shows and when its narration
//! starts, which can then run over into the slides around it ([`Options::timeline`]).
//! Narration without up-to-date audio is said first.
//!
//! A hidden window plays the deck (`?print`, its runtime current, as pdf.rs prints it) and the
//! page's helper (`assets/video.js`) takes over the clock of every animation in it, so each
//! frame is set to its exact moment before it is captured, however long a capture takes. Once
//! a slide has nothing left moving, the rest of its time repeats the last frame instead of
//! capturing more. The deck's own scripts follow the same clock (`assets/video-clock.js`, in
//! the page before any of them): a hidden page gets no frames, so each frame of the video runs
//! their `requestAnimationFrame` callbacks once, at its moment, and a scene a script draws
//! plays as smoothly as it does on screen. A hidden page skips view transitions, so the helper plays hero morphs
//! itself, with animations that follow the same clock. Without animations (`?static&print`) each slide is captured once.
//!
//! The video is the slides' own size or a set height ([`Options::resolution`]), and the encoder
//! spends as much on the picture as [`Quality`] says. On macOS each frame is drawn at that size;
//! on Windows and Linux it is a snapshot of the window, which is no larger than the screen, and
//! is scaled to size (see [`export_window::capture`]), so a video larger than that has more
//! pixels and no more detail, as the dialog says there.
//! Only the slides asked for play, with their narration: the export works from one snapshot of
//! the deck (see [`crate::export_snapshot`]), taken before any narration is said, and the page
//! that plays, the narration and its timing all come from it. A deck that is changed while its
//! narration is said (which can take minutes) is still shown and said as it was started.
//!
//! Frames are encoded on a thread of their own as AV1, a royalty-free codec, with rav1e
//! (written in Rust, so every platform encodes the same way), and written to the MP4 (see
//! mp4.rs) as they come. A frame held on screen is stored once, lasting as long as it shows.
//! The narration is one Opus audio track, royalty-free too, encoded once the frames are.

mod encoder;

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tokio::sync::{mpsc, oneshot};

use crate::capture::decode_png;
use crate::error::{Error, Result};
use crate::export_job::{Job, PartFile, Phase};
use crate::export_snapshot::Snapshot;
use crate::export_window::{self, Helper, Page};
use crate::mp4::AudioTrack;
use crate::narration::{self, Narration};
use crate::{deck, pdf, sound};
pub use encoder::VideoWriter;

/// Where the page's helper answers; the navigation is caught, never made.
const SIGNAL_PATH: &str = "/.video-signal";
/// The page's helper, run once it has loaded; it starts by reporting when it is ready.
const VIDEO_JS: &str = include_str!("../../assets/video.js");
/// The clock the deck's own scripts run on while it is recorded, in the page before any of
/// them: the helper gives `requestAnimationFrame` a frame for each frame of the video.
const VIDEO_CLOCK_JS: &str = include_str!("../../assets/video-clock.js");
/// The frame rates offered; each divides [`TIMESCALE`].
pub const FRAME_RATES: [u32; 3] = [24, 30, 60];
/// The video track's time units per second.
const TIMESCALE: u32 = 90_000;
/// The shortest and longest time a slide may be shown, in seconds.
pub const MIN_SECONDS: f64 = 0.5;
pub const MAX_SECONDS: f64 = 600.0;
/// The longest pause before or after a slide's narration, in seconds.
pub const MAX_PAUSE: f64 = 10.0;
/// The narration's bit rate: clear speech, mono.
const OPUS_BITRATE: i32 = 64_000;
/// The largest video, in pixels: 4K UHD. Larger slides are scaled down to fit.
const MAX_SIZE: (u32, u32) = (3840, 2160);
/// Frames waiting to be encoded; captures stop while the encoder catches up.
const QUEUE: usize = 4;
/// What the hidden window is for, as its errors name it.
const TASK: &str = "recording the video";
/// The video heights offered, in pixels; 0 is the slides' own size.
pub const RESOLUTIONS: [u32; 5] = [0, 720, 1080, 1440, 2160];

/// How much the encoder spends on the picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// A smaller file, made faster.
    Draft,
    #[default]
    Standard,
    /// A larger file that keeps more detail.
    High,
}

/// How the video is made, as the export dialog chose.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    /// How long each slide is shown, in seconds; with narration, at least.
    pub seconds_per_slide: f64,
    /// Frames per second, one of [`FRAME_RATES`].
    pub fps: u32,
    /// Play entrance animations, slide fades and morphs; otherwise each slide is a still.
    pub animate: bool,
    /// Say each slide's narration over it.
    #[serde(default)]
    pub narration: bool,
    /// Silence before and after a slide's narration, in seconds.
    #[serde(default)]
    pub pause_before: f64,
    #[serde(default)]
    pub pause_after: f64,
    /// The video's height in pixels, one of [`RESOLUTIONS`]; 0 for the slides' own size.
    #[serde(default)]
    pub resolution: u32,
    #[serde(default)]
    pub quality: Quality,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Draft, Quality::Standard, Quality::High];

    /// The name the frontend and the agent's tool give it.
    pub fn name(self) -> &'static str {
        match self {
            Quality::Draft => "draft",
            Quality::Standard => "standard",
            Quality::High => "high",
        }
    }

    pub fn parse(name: &str) -> Result<Quality> {
        Quality::ALL
            .into_iter()
            .find(|q| q.name() == name)
            .ok_or_else(|| {
                let names: Vec<&str> = Quality::ALL.iter().map(|q| q.name()).collect();
                Error::msg(format!("quality is one of {}", names.join(", ")))
            })
    }
}

impl Options {
    pub fn check(&self) -> Result<()> {
        if !FRAME_RATES.contains(&self.fps) {
            return Err(Error::msg(format!("unsupported frame rate: {}", self.fps)));
        }
        if !(MIN_SECONDS..=MAX_SECONDS).contains(&self.seconds_per_slide) {
            return Err(Error::msg(format!(
                "each slide must be shown for {MIN_SECONDS} to {MAX_SECONDS} seconds"
            )));
        }
        if !(0.0..=MAX_PAUSE).contains(&self.pause_before)
            || !(0.0..=MAX_PAUSE).contains(&self.pause_after)
        {
            return Err(Error::msg(format!(
                "the pauses around narration must be 0 to {MAX_PAUSE} seconds"
            )));
        }
        if !RESOLUTIONS.contains(&self.resolution) {
            return Err(Error::msg(format!(
                "unsupported video height: {}",
                self.resolution
            )));
        }
        Ok(())
    }

    /// How many frames each slide is shown for: at least one.
    pub fn frames_per_slide(&self) -> u32 {
        (self.seconds_per_slide * f64::from(self.fps))
            .round()
            .max(1.0) as u32
    }

    /// How many frames a slide whose narration lasts `narration` seconds is shown for: the
    /// set time, or longer to fit the narration and its pauses.
    pub fn slide_frames(&self, narration: Option<f64>) -> u32 {
        let least = self.frames_per_slide();
        match narration {
            Some(seconds) => {
                let needed = (self.pause_before + seconds + self.pause_after) * f64::from(self.fps);
                least.max(needed.ceil() as u32)
            }
            None => least,
        }
    }

    /// How the video's `slides` play out. A slide shows for its `duration`, or else works out
    /// its length with [`Self::slide_frames`]; its narration starts `narration_start` (or the
    /// pause before) into it. Narration never talks over the narration before it, and the
    /// last slide stays until the last word. src/lib/timeline.ts lays it out the same way.
    pub fn timeline(&self, slides: &[Timing]) -> Timeline {
        let fps = f64::from(self.fps);
        let mut frames = Vec::with_capacity(slides.len());
        let mut starts = Vec::with_capacity(slides.len());
        let mut shown = 0;
        let mut voice = 0.0_f64;
        // Where the slides so far end, unrounded: a pinned length ends its slide on the frame
        // nearest that, so rounding to frames never adds up over slides at any frame rate.
        let mut exact = 0.0_f64;
        for slide in slides {
            let offset = slide.narration_start.unwrap_or(self.pause_before);
            let length = match slide.duration {
                Some(seconds) => {
                    exact += seconds;
                    ((exact * fps).round() as u32).saturating_sub(shown).max(1)
                }
                None => Options {
                    pause_before: offset.max(0.0),
                    ..*self
                }
                .slide_frames(slide.narration),
            };
            if slide.duration.is_none() {
                exact = f64::from(shown + length) / fps;
            }
            let start = slide.narration.map(|seconds| {
                let start = (f64::from(shown) / fps + offset).max(voice);
                voice = start + seconds;
                start
            });
            frames.push(length);
            starts.push(start);
            shown += length;
        }
        if let Some(last) = frames.last_mut() {
            *last += ((voice * fps).ceil() as u32).saturating_sub(shown);
        }
        Timeline { frames, starts }
    }

    /// When frame `n` is shown, in milliseconds of video.
    fn millis(&self, n: u32) -> f64 {
        f64::from(n) * 1000.0 / f64::from(self.fps)
    }
}

/// A shown slide's part in the video's timing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Timing {
    /// How long its narration lasts, in seconds; None without any.
    pub narration: Option<f64>,
    /// How long the narration timeline shows it, in seconds, when it set that.
    pub duration: Option<f64>,
    /// When its narration starts, in seconds after the slide, when the timeline set that.
    pub narration_start: Option<f64>,
}

/// How a video's slides play out: see [`Options::timeline`].
#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    /// How many frames each slide shows for.
    pub frames: Vec<u32>,
    /// When each slide's narration starts in the video, in seconds; None without any.
    pub starts: Vec<Option<f64>>,
}

/// A shown slide as the export gets it: its narration audio, at [`narration::audio::RATE`], and
/// what the narration timeline set for it.
#[derive(Debug, Default)]
struct Cue {
    clip: Option<Vec<f32>>,
    duration: Option<f64>,
    narration_start: Option<f64>,
}

/// The video's size for slides `width` × `height`: `resolution` pixels high in the slides'
/// shape, or the slides' own size for 0; either way scaled down to fit [`MAX_SIZE`], in even
/// pixels, as 4:2:0 chroma needs.
pub fn video_size(width: u32, height: u32, resolution: u32) -> (u32, u32) {
    let (w, h) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let wanted = match resolution {
        0 => 1.0,
        pixels => f64::from(pixels) / h,
    };
    let scale = (f64::from(MAX_SIZE.0) / w)
        .min(f64::from(MAX_SIZE.1) / h)
        .min(wanted);
    let even = |v: f64| (((v * scale) / 2.0).round() as u32 * 2).max(2);
    (even(w), even(h))
}

/// Records the slides of `snapshot` (the deck as the export holds it, see
/// [`crate::export_snapshot`]) to `dest` as an MP4, telling `job` how far it is after each
/// frame. A failed or cancelled export leaves no file behind, and a file at `dest` as it was.
pub async fn export(
    app: &AppHandle,
    snapshot: &Snapshot,
    dest: &Path,
    options: Options,
    job: &Job<'_>,
) -> Result<()> {
    options.check()?;
    let _recording = crate::export_job::recording(job).await?;
    let cues = match options.narration {
        true => narrate(app, snapshot, job).await?,
        false => Vec::new(),
    };
    let canvas = snapshot.canvas();
    let dest = pdf::absolute_dest(dest)?;
    job.check()?;
    let part = PartFile::new(&dest);
    let state = if options.animate {
        "print"
    } else {
        "static&print"
    };
    // The page of the same snapshot the cues are of: its slides that show are the export's, in
    // the same order, so each plays with its own narration.
    let served = snapshot.serve();
    let (window, signals) = export_window::open(
        app,
        &served.url(state),
        canvas,
        Page {
            label: "video-export",
            title: "Video export",
            script: VIDEO_JS,
            before: Some(VIDEO_CLOCK_JS),
            signal: SIGNAL_PATH,
            purpose: "recording",
            out_of_sight: true,
        },
    )?;
    let mut helper = Helper {
        window: &window,
        signals,
        task: TASK,
    };
    let recorded = record(
        &mut helper,
        part.path(),
        video_size(canvas.0, canvas.1, options.resolution),
        options,
        &cues,
        job,
    )
    .await;
    let _ = window.destroy();
    recorded?;
    job.check()?;
    part.commit()
}

/// Says the narration of the slides of `snapshot` that has no up-to-date audio yet, then gives
/// each of those slides' narration audio and timing, in order. What is said is the snapshot's
/// narration, and each slide gets the audio that is its own, whatever the deck file has become
/// while it was said.
async fn narrate(app: &AppHandle, snapshot: &Snapshot, job: &Job<'_>) -> Result<Vec<Cue>> {
    use tauri::Manager;
    let home = crate::files::app_home()?;
    let (file, deck) = (snapshot.file(), snapshot.deck());
    let render =
        app.state::<Narration>()
            .inner()
            .render_of(&home, file, deck, snapshot.indexes(), |p| {
                job.report(Phase::Narration, p.done, p.total)
            });
    job.unless_cancelled(async {
        render.await?;
        Ok(())
    })
    .await?;
    let mut ready = narration::ready_audio(file, deck, snapshot.indexes());
    Ok(cues(snapshot, |place, _| ready.remove(&place)))
}

/// The slides of `snapshot` as the export gets them, in order; `audio` gives the narration
/// audio and its sample rate of the slide at a place in the deck.
fn cues(
    snapshot: &Snapshot,
    mut audio: impl FnMut(usize, &deck::Slide) -> Option<(Vec<f32>, u32)>,
) -> Vec<Cue> {
    snapshot
        .indexes()
        .iter()
        .zip(snapshot.slides())
        .map(|(place, s)| Cue {
            clip: audio(*place, s).map(|(samples, rate)| match rate {
                narration::audio::RATE => samples,
                rate => sound::resample(&samples, rate, narration::audio::RATE),
            }),
            duration: s.duration,
            narration_start: s.narration_start,
        })
        .collect()
}

/// The video's soundtrack, at [`AudioTrack::RATE`], as long as its `frames`: `clips` (at
/// [`narration::audio::RATE`]), each starting at its time in seconds.
pub fn soundtrack(frames: u32, fps: u32, clips: &[(f64, &[f32])]) -> Vec<f32> {
    let rate = f64::from(AudioTrack::RATE);
    let mut out = vec![0.0; (f64::from(frames) / f64::from(fps) * rate).round() as usize];
    for (start, clip) in clips {
        let from = ((start * rate).round() as usize).min(out.len());
        let clip = sound::resample(clip, narration::audio::RATE, AudioTrack::RATE);
        let len = clip.len().min(out.len() - from);
        out[from..from + len].copy_from_slice(&clip[..len]);
    }
    out
}

/// `samples` (mono, at [`AudioTrack::RATE`]) encoded as an Opus track.
pub fn encode_opus(samples: &[f32]) -> Result<AudioTrack> {
    let failed = |e: opus::Error| Error::msg(format!("cannot encode the narration: {e}"));
    let mut encoder = opus::Encoder::new(
        AudioTrack::RATE,
        opus::Channels::Mono,
        opus::Application::Audio,
    )
    .map_err(failed)?;
    encoder
        .set_bitrate(opus::Bitrate::Bits(OPUS_BITRATE))
        .map_err(failed)?;
    let pre_skip = encoder.get_lookahead().map_err(failed)?.clamp(0, 0xffff) as usize;
    // The decoder drops the first `pre_skip` samples; pad the end by as much, so none of the
    // audio is lost, and to whole packets.
    let packet = AudioTrack::PACKET as usize;
    let mut padded = samples.to_vec();
    padded.resize((samples.len() + pre_skip).div_ceil(packet) * packet, 0.0);
    let packets = padded
        .chunks(packet)
        .map(|chunk| encoder.encode_vec_float(chunk, 4000).map_err(failed))
        .collect::<Result<_>>()?;
    Ok(AudioTrack {
        packets,
        pre_skip: pre_skip as u16,
        input_rate: narration::audio::RATE,
        length: samples.len() as u64,
    })
}

/// Plays the deck in the helper's window, frame by frame, into the MP4 at `dest`.
async fn record(
    helper: &mut Helper<'_>,
    dest: &Path,
    size: (u32, u32),
    options: Options,
    cues: &[Cue],
    job: &Job<'_>,
) -> Result<()> {
    let ready = job.unless_cancelled(helper.answer("ready")).await?;
    export_window::check_view(&ready)?;
    let slides: u32 = ready
        .get("slides")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    if slides == 0 {
        return Err(Error::msg(crate::export_job::NO_SHOWN_SLIDES));
    }
    same_slides(cues.len(), slides as usize)?;
    let (rect, viewport) = export_window::geometry(&ready)?;
    let rect = export_window::inside_whole_points(rect);
    let timings: Vec<Timing> = (0..slides as usize)
        .map(|i| {
            cues.get(i).map_or_else(Timing::default, |cue| Timing {
                narration: cue
                    .clip
                    .as_ref()
                    .map(|c| c.len() as f64 / f64::from(narration::audio::RATE)),
                duration: cue.duration,
                narration_start: cue.narration_start,
            })
        })
        .collect();
    let timeline = options.timeline(&timings);
    let lengths = timeline.frames;
    let frames: u32 = lengths.iter().sum();
    let clips: Vec<(f64, &[f32])> = cues
        .iter()
        .zip(&timeline.starts)
        .filter_map(|(cue, start)| Some(((*start)?, cue.clip.as_deref()?)))
        .collect();
    let audio = (!clips.is_empty()).then(|| soundtrack(frames, options.fps, &clips));

    let (jobs, encoded) =
        spawn_encoder(dest.to_path_buf(), size, options, audio, job.cancel_flag())?;
    let played = async {
        let mut first = 0;
        for (slide, per_slide) in lengths.iter().copied().enumerate() {
            if slide > 0 {
                let at = options.millis(first);
                helper
                    .run(&format!("window.__slopVideo.next({at:.3})"), "next")
                    .await?;
            }
            // Each slide starts on a keyframe, so a player can jump straight to it.
            jobs.send(Frame::Keyframe)
                .await
                .map_err(|_| encoder_gone())?;
            let mut settled = false;
            for n in first..first + per_slide {
                job.check()?;
                let frame = if settled {
                    Frame::Repeat
                } else {
                    let at = options.millis(n);
                    let answer = helper
                        .run(&format!("window.__slopVideo.frame({at:.3})"), "frame")
                        .await?;
                    settled = answer.get("busy").map(String::as_str) == Some("0");
                    Frame::Png(export_window::capture(helper.window, rect, viewport, size.0).await?)
                };
                jobs.send(frame).await.map_err(|_| encoder_gone())?;
                job.report(Phase::Video, (n + 1) as usize, frames as usize);
            }
            first += per_slide;
        }
        Ok(())
    }
    .await;
    // Closing the queue lets the encoder finish the file (or stop, after a failure).
    drop(jobs);
    finish(job, played, encoded).await
}

/// Whether the page plays as many slides as the export has `cues` for (none without
/// narration, which pairs nothing). Both come from the one snapshot and so agree, unless its
/// markup is read differently by the webview than by the app (slides inside slides, say): then
/// no slide's voice can be told from another's, and the export fails rather than have a slide
/// speak with the wrong one.
fn same_slides(cues: usize, played: usize) -> Result<()> {
    if cues == 0 || cues == played {
        return Ok(());
    }
    Err(Error::msg(format!(
        "the deck plays {played} slides where {cues} were to be narrated, so their narration \
         cannot be matched; export the video without narration"
    )))
}

fn encoder_gone() -> Error {
    Error::msg("the video encoder stopped")
}

/// Waits for the encoder to finish the file once every frame was `played` to it, telling `job`
/// it is being written: the frames still queued, the soundtrack, the file's index. However the
/// recording went, the encoder's thread has ended when this returns, so its file can be put in
/// place or removed. A cancelled recording ends as one, whatever else went wrong on the way.
async fn finish(
    job: &Job<'_>,
    played: Result<()>,
    encoded: oneshot::Receiver<Result<()>>,
) -> Result<()> {
    if played.is_ok() {
        job.writing();
    }
    let written = encoded.await;
    job.check()?;
    played.and(written.map_err(|_| encoder_gone())?)
}

/// What the encoder does next.
enum Frame {
    /// Encode this captured frame.
    Png(Vec<u8>),
    /// Show the last frame for one more frame.
    Repeat,
    /// Make the next frame a keyframe.
    Keyframe,
}

/// Starts the encoder thread writing `dest` as `options` say; it ends when the job queue
/// closes, with how the file came out, or as soon as `cancel` is set, with
/// [`crate::export_job::CANCELLED`].
fn spawn_encoder(
    dest: PathBuf,
    size: (u32, u32),
    options: Options,
    audio: Option<Vec<f32>>,
    cancel: Arc<AtomicBool>,
) -> Result<(mpsc::Sender<Frame>, oneshot::Receiver<Result<()>>)> {
    let (jobs, mut queue) = mpsc::channel::<Frame>(QUEUE);
    let (done, encoded) = oneshot::channel();
    let out = BufWriter::new(File::create(&dest)?);
    std::thread::Builder::new()
        .name("video-encoder".into())
        .spawn(move || {
            let result = (|| {
                // Looked at between its steps, the long ones after the last frame too.
                let check = || match cancel.load(Ordering::SeqCst) {
                    true => Err(Error::msg(crate::export_job::CANCELLED)),
                    false => Ok(()),
                };
                let mut video = VideoWriter::new(out, size, options.fps, options.quality)?;
                while let Some(job) = queue.blocking_recv() {
                    check()?;
                    match job {
                        Frame::Png(png) => video.push(&decode_png(&png)?)?,
                        Frame::Repeat => video.repeat()?,
                        Frame::Keyframe => video.keyframe(),
                    }
                }
                check()?;
                let audio = audio.as_deref().map(encode_opus).transpose()?;
                check()?;
                video.finish(audio.as_ref())
            })();
            let _ = done.send(result);
        })?;
    Ok((jobs, encoded))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export_job::{Progress, CANCELLED};

    /// The phases a job heard of, and the job.
    fn heard() -> (Arc<std::sync::Mutex<Vec<Phase>>>, Job<'static>) {
        let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
        let said = heard.clone();
        let job = Job::unguarded(move |p: Progress| said.lock().unwrap().push(p.phase));
        (heard, job)
    }

    #[tokio::test]
    async fn finishing_the_file_is_the_writing_phase() {
        let (phases, job) = heard();
        let (done, encoded) = oneshot::channel();
        done.send(Ok(())).unwrap();
        assert!(finish(&job, Ok(()), encoded).await.is_ok());
        assert_eq!(*phases.lock().unwrap(), [Phase::Writing]);

        // The encoder's failure is the export's.
        let (done, encoded) = oneshot::channel();
        done.send(Err(Error::msg("disk full"))).unwrap();
        let failed = finish(&job, Ok(()), encoded).await.unwrap_err();
        assert_eq!(failed.to_string(), "disk full");
        let (done, encoded) = oneshot::channel::<Result<()>>();
        drop(done);
        let gone = finish(&job, Ok(()), encoded).await.unwrap_err();
        assert_eq!(gone.to_string(), "the video encoder stopped");
    }

    #[tokio::test]
    async fn a_failed_recording_is_not_written_but_waits_for_the_encoder() {
        let (phases, job) = heard();
        let (done, encoded) = oneshot::channel();
        let ended = Arc::new(AtomicBool::new(false));
        let flag = ended.clone();
        let encoder = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            flag.store(true, Ordering::SeqCst);
            let _ = done.send(Ok(()));
        });
        let failed = finish(&job, Err(Error::msg("the deck went away")), encoded)
            .await
            .unwrap_err();
        assert_eq!(failed.to_string(), "the deck went away");
        assert!(
            ended.load(Ordering::SeqCst),
            "its file is no longer written"
        );
        assert!(
            phases.lock().unwrap().is_empty(),
            "nothing is being written"
        );
        encoder.join().unwrap();
    }

    #[tokio::test]
    async fn a_recording_cancelled_while_its_file_is_written_ends_cancelled() {
        // Cancel is pressed as the last frames are encoded: the encoder stops, and the export
        // ends as cancelled, not as whatever the stopped encoder made of it.
        let job = Job::cancelling(|p| p.phase == Phase::Writing);
        let (done, encoded) = oneshot::channel();
        done.send(Ok(())).unwrap();
        let cancelled = finish(&job, Ok(()), encoded).await.unwrap_err();
        assert_eq!(cancelled.to_string(), CANCELLED);

        let job = Job::cancelling(|_| true);
        job.writing();
        let (done, encoded) = oneshot::channel();
        done.send(Err(Error::msg(CANCELLED))).unwrap();
        let played = Err(encoder_gone());
        let cancelled = finish(&job, played, encoded).await.unwrap_err();
        assert_eq!(cancelled.to_string(), CANCELLED);
    }

    #[tokio::test]
    async fn the_encoder_stops_once_the_export_is_cancelled() {
        let dir = crate::test_support::TempDir::new("video-cancel");
        let cancel = Arc::new(AtomicBool::new(false));
        let (jobs, encoded) = spawn_encoder(
            dir.join("talk.mp4"),
            (64, 36),
            options(1.0, 24),
            Some(vec![0.0; 4800]),
            cancel.clone(),
        )
        .unwrap();
        jobs.send(Frame::Keyframe).await.unwrap();
        cancel.store(true, Ordering::SeqCst);
        // Whether it sees the flag at a frame or once the queue closes, it ends cancelled.
        let _ = jobs.send(Frame::Repeat).await;
        drop(jobs);
        let ended = encoded.await.unwrap().unwrap_err();
        assert_eq!(ended.to_string(), CANCELLED);
    }

    fn options(seconds: f64, fps: u32) -> Options {
        Options {
            seconds_per_slide: seconds,
            fps,
            animate: true,
            narration: false,
            pause_before: 0.0,
            pause_after: 0.0,
            resolution: 0,
            quality: Quality::Standard,
        }
    }

    #[test]
    fn accepts_the_offered_rates_and_slide_times() {
        assert!(options(5.0, 30).check().is_ok());
        assert!(options(MIN_SECONDS, 24).check().is_ok());
        assert!(options(MAX_SECONDS, 60).check().is_ok());
        assert!(options(5.0, 29).check().is_err());
        assert!(options(0.1, 30).check().is_err());
        assert!(options(601.0, 30).check().is_err());
        assert!(options(f64::NAN, 30).check().is_err());
        for fps in FRAME_RATES {
            assert_eq!(TIMESCALE % fps, 0, "{fps} fps has whole frame durations");
        }
    }

    #[test]
    fn reads_options_from_the_frontend() {
        let parsed: Options =
            serde_json::from_str(r#"{"secondsPerSlide":2.5,"fps":60,"animate":false}"#).unwrap();
        assert_eq!(
            parsed,
            Options {
                seconds_per_slide: 2.5,
                fps: 60,
                animate: false,
                narration: false,
                pause_before: 0.0,
                pause_after: 0.0,
                resolution: 0,
                quality: Quality::Standard,
            }
        );
        let sized: Options = serde_json::from_str(
            r#"{"secondsPerSlide":2.5,"fps":60,"animate":false,"resolution":1080,"quality":"high"}"#,
        )
        .unwrap();
        assert_eq!((sized.resolution, sized.quality), (1080, Quality::High));
        let draft: Quality = serde_json::from_str("\"draft\"").unwrap();
        assert_eq!(draft, Quality::Draft);
        let narrated: Options = serde_json::from_str(
            r#"{"secondsPerSlide":3,"fps":30,"animate":true,"narration":true,"pauseBefore":0.5,"pauseAfter":1}"#,
        )
        .unwrap();
        assert!(narrated.narration);
        assert_eq!((narrated.pause_before, narrated.pause_after), (0.5, 1.0));
    }

    #[test]
    fn each_slide_gets_its_share_of_frames() {
        assert_eq!(options(5.0, 30).frames_per_slide(), 150);
        assert_eq!(options(2.5, 24).frames_per_slide(), 60);
        assert_eq!(options(0.5, 60).frames_per_slide(), 30);
        assert_eq!(options(1.0 / 70.0, 60).frames_per_slide(), 1);
        assert_eq!(options(1.0, 30).millis(15), 500.0);
        assert!((options(1.0, 24).millis(1) - 41.667).abs() < 0.001);
    }

    #[test]
    fn pauses_around_narration_are_checked() {
        let mut o = options(5.0, 30);
        o.pause_before = 0.5;
        o.pause_after = MAX_PAUSE;
        assert!(o.check().is_ok());
        o.pause_after = MAX_PAUSE + 0.1;
        assert!(o.check().is_err());
        o.pause_after = 1.0;
        o.pause_before = -0.1;
        assert!(o.check().is_err());
        o.pause_before = f64::NAN;
        assert!(o.check().is_err());
    }

    #[test]
    fn narrated_slides_stay_until_their_narration_and_pauses_end() {
        let mut o = options(5.0, 30);
        o.pause_before = 0.5;
        o.pause_after = 1.0;
        // The set time is the least a slide is shown.
        assert_eq!(o.slide_frames(None), 150);
        assert_eq!(o.slide_frames(Some(2.0)), 150);
        // 0.5 + 10 + 1 seconds, at 30 fps.
        assert_eq!(o.slide_frames(Some(10.0)), 345);
        // A part of a frame rounds up, so the narration is never cut short.
        assert_eq!(o.slide_frames(Some(10.01)), 346);
    }

    fn spoken(seconds: f64) -> Timing {
        Timing {
            narration: Some(seconds),
            ..Timing::default()
        }
    }

    #[test]
    fn without_a_set_timing_the_timeline_fits_each_slide_to_its_narration() {
        let o = Options {
            pause_before: 0.5,
            pause_after: 1.0,
            narration: true,
            ..options(3.0, 30)
        };
        let t = o.timeline(&[spoken(10.0), Timing::default(), spoken(1.0)]);
        assert_eq!(t.frames, [345, 90, 90]);
        assert_eq!(t.starts, [Some(0.5), None, Some(14.5 + 0.5)]);
    }

    #[test]
    fn a_set_timing_shows_the_slide_for_it_and_lets_narration_run_over() {
        let o = Options {
            pause_before: 0.5,
            narration: true,
            ..options(3.0, 30)
        };
        let t = o.timeline(&[
            // Cut short: its narration goes on over the next slide.
            Timing {
                duration: Some(2.0),
                ..spoken(5.0)
            },
            // Its narration starts before it does, right as the first one ends.
            Timing {
                duration: Some(6.0),
                narration_start: Some(3.5),
                ..spoken(1.0)
            },
        ]);
        assert_eq!(t.frames, [60, 180]);
        assert_eq!(t.starts, [Some(0.5), Some(5.5)]);
    }

    #[test]
    fn narration_waits_for_the_narration_before_it() {
        let o = Options {
            narration: true,
            ..options(1.0, 30)
        };
        let t = o.timeline(&[
            Timing {
                duration: Some(1.0),
                ..spoken(5.0)
            },
            spoken(1.0),
        ]);
        assert_eq!(t.starts, [Some(0.0), Some(5.0)]);
    }

    #[test]
    fn the_last_slide_stays_until_the_last_word() {
        let o = Options {
            narration: true,
            ..options(1.0, 30)
        };
        let t = o.timeline(&[Timing {
            duration: Some(1.0),
            ..spoken(4.0)
        }]);
        assert_eq!(t.frames, [120]);
        assert!(o.timeline(&[]).frames.is_empty());
    }

    #[test]
    fn a_narration_start_replaces_the_pause_when_the_length_is_automatic() {
        let o = Options {
            pause_before: 0.5,
            pause_after: 1.0,
            narration: true,
            ..options(1.0, 30)
        };
        let late = Timing {
            narration_start: Some(2.0),
            ..spoken(1.0)
        };
        let early = Timing {
            narration_start: Some(-1.0),
            ..spoken(1.0)
        };
        assert_eq!(o.timeline(&[late]).frames, [120]);
        // Before the slide starts means the video's start, for the first slide.
        assert_eq!(o.timeline(&[early]).starts, [Some(0.0)]);
    }

    #[test]
    fn pinned_lengths_do_not_drift_by_rounding_to_frames() {
        // Twenty slides of 3.33 s: each rounded alone, 80 frames at 24 fps (3.333 s) would put
        // the last start 0.07 s late; they end on the frames nearest where they should.
        let pinned = Timing {
            duration: Some(3.33),
            ..Timing::default()
        };
        for fps in [24, 30, 60] {
            let o = options(1.0, fps);
            let frames = o.timeline(&[pinned; 20]).frames;
            let mut shown = 0;
            for (i, length) in frames.iter().enumerate() {
                shown += length;
                let should = 3.33 * (i + 1) as f64;
                let off = (f64::from(shown) / f64::from(fps) - should).abs();
                assert!(
                    off <= 0.5 / f64::from(fps) + 1e-9,
                    "{fps} fps, slide {i}: {off} s off"
                );
            }
        }
        // After a slide that follows its narration, pinned slides count from where it ended.
        let o = Options {
            pause_before: 0.5,
            pause_after: 1.0,
            narration: true,
            ..options(1.0, 24)
        };
        let frames = o.timeline(&[spoken(1.01), pinned, pinned]).frames;
        assert_eq!(frames[0], 61);
        assert_eq!(frames[0] + frames[1] + frames[2], 61 + 160);
    }

    #[test]
    fn the_soundtrack_says_each_clip_at_its_time() {
        let rate = narration::audio::RATE as usize;
        let out_rate = AudioTrack::RATE as usize;
        let short = vec![0.5; rate / 2];
        let long = vec![0.25; rate * 2];
        // Three seconds at 30 fps.
        let track = soundtrack(90, 30, &[(0.25, &short), (2.25, &long)]);
        assert_eq!(track.len(), 3 * out_rate, "as long as the video");
        let quarter = out_rate / 4;
        assert!(track[..quarter].iter().all(|s| *s == 0.0), "before it");
        assert!(track[quarter + 10..quarter + out_rate / 2 - 10]
            .iter()
            .all(|s| (*s - 0.5).abs() < 1e-6));
        assert!(track[out_rate..2 * out_rate + quarter]
            .iter()
            .all(|s| *s == 0.0));
        // Past the video's end, it is cut.
        assert!(track[2 * out_rate + quarter + 10..]
            .iter()
            .all(|s| (*s - 0.25).abs() < 1e-6));
        assert!(soundtrack(30, 30, &[(5.0, &short)])
            .iter()
            .all(|s| *s == 0.0));
        assert_eq!(soundtrack(60, 30, &[]), vec![0.0; 2 * out_rate]);
    }

    #[test]
    fn narration_is_encoded_as_opus_that_decodes_to_the_same_length() {
        let rate = AudioTrack::RATE as usize;
        let tone: Vec<f32> = (0..rate)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.3)
            .collect();
        let track = encode_opus(&tone).unwrap();
        assert!(track.pre_skip > 0);
        assert_eq!(track.input_rate, narration::audio::RATE);
        let mut decoder = opus::Decoder::new(AudioTrack::RATE, opus::Channels::Mono).unwrap();
        let mut decoded = Vec::new();
        for packet in &track.packets {
            let mut out = vec![0.0; AudioTrack::PACKET as usize];
            let n = decoder.decode_float(packet, &mut out, false).unwrap();
            decoded.extend_from_slice(&out[..n]);
        }
        let decoded = &decoded[track.pre_skip as usize..];
        assert!(decoded.len() >= tone.len(), "none of the audio is lost");
        assert!(decoded.len() < tone.len() + AudioTrack::PACKET as usize);
        let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32;
        let (a, b) = (energy(&tone), energy(&decoded[..tone.len()]));
        assert!((a - b).abs() / a < 0.1, "{a} vs {b}");
    }

    #[test]
    fn videos_are_the_slide_size_in_even_pixels_up_to_4k() {
        assert_eq!(video_size(1920, 1080, 0), (1920, 1080));
        assert_eq!(video_size(1080, 1350, 0), (1080, 1350));
        assert_eq!(video_size(1281, 721, 0), (1282, 722));
        assert_eq!(video_size(7680, 4320, 0), (3840, 2160));
        assert_eq!(video_size(1080, 5000, 0), (466, 2160));
        assert_eq!(video_size(0, 0, 0), (2, 2));
    }

    #[test]
    fn a_set_height_keeps_the_slides_shape_in_even_pixels() {
        // 16:9 slides at each height offered, smaller and larger than they are.
        assert_eq!(video_size(1920, 1080, 720), (1280, 720));
        assert_eq!(video_size(1920, 1080, 1080), (1920, 1080));
        assert_eq!(video_size(1920, 1080, 1440), (2560, 1440));
        assert_eq!(video_size(1920, 1080, 2160), (3840, 2160));
        assert_eq!(video_size(1280, 720, 2160), (3840, 2160));
        // 4:3 and portrait slides are as high as asked and as wide as their shape makes them.
        assert_eq!(video_size(1024, 768, 1080), (1440, 1080));
        assert_eq!(video_size(1080, 1350, 720), (576, 720));
        assert_eq!(video_size(1080, 1920, 1080), (608, 1080));
        // An odd width is rounded to even pixels.
        assert_eq!(video_size(1000, 700, 720), (1028, 720));
        // Wider than 16:9, the height asked would be wider than 4K: the width is the limit.
        assert_eq!(video_size(2400, 1000, 2160), (3840, 1600));
        assert_eq!(video_size(0, 0, 720), (720, 720));
        for resolution in RESOLUTIONS {
            for (w, h) in [
                (1920, 1080),
                (1080, 1350),
                (5000, 300),
                (300, 5000),
                (1281, 721),
            ] {
                let (vw, vh) = video_size(w, h, resolution);
                assert!(vw % 2 == 0 && vh % 2 == 0, "{w}×{h} at {resolution}");
                assert!(vw >= 2 && vh >= 2, "{w}×{h} at {resolution}");
                assert!(
                    vw <= MAX_SIZE.0 && vh <= MAX_SIZE.1,
                    "{w}×{h} at {resolution}: {vw}×{vh}"
                );
                if resolution > 0 {
                    assert!(vh <= resolution, "{w}×{h} at {resolution}: {vh}");
                }
            }
        }
    }

    #[test]
    fn qualities_have_the_names_the_frontend_sends() {
        for quality in Quality::ALL {
            assert_eq!(Quality::parse(quality.name()).unwrap(), quality);
            let json = serde_json::to_string(&quality).unwrap();
            assert_eq!(json, format!("\"{}\"", quality.name()));
        }
        assert_eq!(Quality::default(), Quality::Standard);
        assert_eq!(
            Quality::parse("best").unwrap_err().to_string(),
            "quality is one of draft, standard, high"
        );
    }

    #[test]
    fn stored_options_without_a_size_or_quality_are_what_they_were() {
        // As a narration timeline or a session saved them before the options had these.
        let stored: Options = serde_json::from_str(
            r#"{"secondsPerSlide":5,"fps":30,"animate":true,"narration":true,"pauseBefore":0.5,"pauseAfter":1}"#,
        )
        .unwrap();
        assert_eq!((stored.resolution, stored.quality), (0, Quality::Standard));
        assert!(stored.check().is_ok());
        assert_eq!(video_size(1920, 1080, stored.resolution), (1920, 1080));
        // And they are written back under the names the frontend reads.
        let json = serde_json::to_value(stored).unwrap();
        assert_eq!(json["resolution"], 0);
        assert_eq!(json["quality"], "standard");
        assert!(serde_json::from_str::<Options>(
            r#"{"secondsPerSlide":5,"fps":30,"animate":true,"quality":"best"}"#
        )
        .is_err());
    }

    #[test]
    fn the_helper_answers_on_the_signal_path() {
        assert!(VIDEO_JS.contains(&format!("location.origin + \"{SIGNAL_PATH}?\"")));
        assert!(VIDEO_JS.contains("window.__slopVideo.ready();"));
    }

    #[test]
    fn the_helper_runs_the_decks_scripts_on_the_clock_the_page_starts_with() {
        // What the clock script defines is what the helper drives, frame by frame.
        assert!(VIDEO_CLOCK_JS.contains("window.__slopVideoClock = {"));
        assert!(VIDEO_CLOCK_JS.contains("window.requestAnimationFrame = function"));
        assert!(VIDEO_JS.contains("window.__slopVideoClock"));
        assert!(VIDEO_JS.contains("scripts.start()"));
        assert!(VIDEO_JS.contains("scripts.run(clock)"));
    }

    #[test]
    fn only_the_offered_video_heights_are_accepted() {
        for resolution in RESOLUTIONS {
            let sized = Options {
                resolution,
                ..options(5.0, 30)
            };
            assert!(sized.check().is_ok(), "{resolution}");
        }
        let odd = Options {
            resolution: 1000,
            ..options(5.0, 30)
        };
        assert_eq!(
            odd.check().unwrap_err().to_string(),
            "unsupported video height: 1000"
        );
    }

    use crate::export_snapshot::tests::{chosen, file_of, snapshot, DECK};

    #[test]
    fn narration_is_only_paired_with_a_page_that_plays_the_same_slides() {
        assert!(same_slides(3, 3).is_ok());
        // Without narration nothing is paired, whatever the page plays.
        assert!(same_slides(0, 4).is_ok());
        let error = same_slides(3, 4).unwrap_err().to_string();
        assert!(
            error.starts_with("the deck plays 4 slides where 3 were to be narrated"),
            "{error}"
        );
        assert!(same_slides(3, 2).is_err());
    }
    use crate::export_snapshot::Pick;

    #[test]
    fn the_video_has_a_cue_for_each_exported_slide_in_order() {
        let rate = narration::audio::RATE;
        let shown = snapshot(DECK, Pick::Shown);
        let made = cues(&shown, |_, slide| {
            (slide.id == "a").then(|| (vec![0.5; 4], rate))
        });
        assert_eq!(made.len(), 2);
        assert_eq!(made[0].clip.as_deref(), Some(&[0.5_f32; 4][..]));
        assert!(made[1].clip.is_none());

        // A hidden slide that is asked for is in the video, with its narration.
        let picked = chosen(shown.deck(), &[1, 3]);
        let picked = snapshot(DECK, Pick::Listed(&picked));
        let mut asked = Vec::new();
        let made = cues(&picked, |place, slide| {
            asked.push((place, slide.id.clone()));
            (slide.id == "b").then(|| (vec![0.25; 8], rate * 2))
        });
        assert_eq!(asked, [(1, "b".to_string()), (3, "d".to_string())]);
        assert_eq!(made.len(), 2);
        assert_eq!(made[0].clip.as_ref().map(Vec::len), Some(4), "resampled");
        assert!(made[1].clip.is_none());
    }

    /// The ids of the slides `page` shows, in order: the ones a hidden window plays.
    fn played(page: &str) -> Vec<String> {
        crate::html::find_slides(page)
            .into_iter()
            .filter(|s| s.hidden.is_none())
            .map(|s| s.id.unwrap_or_default())
            .collect()
    }

    fn narrated(id: &str, seconds: f64) -> String {
        format!(
            "<section class=\"slide\" id=\"{id}\" data-duration=\"{seconds}\">{id}<aside class=\"narration\">Say {id}.</aside></section>"
        )
    }

    #[test]
    fn a_slide_added_during_narration_does_not_shift_voices_or_pictures() {
        // The deck a, b, c, each with its narration and a length of its own.
        let deck = |slides: &[String]| format!("<main class=\"deck\">{}</main>", slides.join(""));
        let abc = [narrated("a", 1.0), narrated("b", 2.0), narrated("c", 3.0)];
        let (_dir, file) = file_of(&deck(&abc));
        let loaded = crate::deck::load(&file).unwrap();
        let every = chosen(&loaded, &[0, 1, 2]);
        let only_b = chosen(&loaded, &[1]);
        let all = Snapshot::take(&file, Pick::Listed(&every)).unwrap();
        let one = Snapshot::take(&file, Pick::Listed(&only_b)).unwrap();

        // While the narration is said, which takes minutes, a slide goes in at the front.
        let mut changed = vec![narrated("n", 9.0)];
        changed.extend(abc.iter().cloned());
        std::fs::write(&file, deck(&changed)).unwrap();
        assert_eq!(crate::deck::load(&file).unwrap().slides[0].id, "n");

        // Each slide's audio is as long as its place in the old deck says, so a voice that
        // went to another slide would show.
        let voice = |place: usize, slide: &deck::Slide| {
            assert_eq!(slide.narration, format!("Say {}.", slide.id));
            Some((vec![0.0; (place + 1) * 10], narration::audio::RATE))
        };
        let lengths = |made: &[Cue]| -> Vec<(usize, Option<f64>)> {
            made.iter()
                .map(|cue| (cue.clip.as_ref().map_or(0, Vec::len), cue.duration))
                .collect()
        };

        // All slides: the pictures are a, b, c and so are the voices and timings; n is not in.
        assert_eq!(played(&all.page()), ["a", "b", "c"]);
        assert_eq!(all.ids(), ["a", "b", "c"]);
        assert_eq!(
            lengths(&cues(&all, voice)),
            [(10, Some(1.0)), (20, Some(2.0)), (30, Some(3.0))]
        );
        // Only b: the picture is b, not the a that is now second, and the voice is b's.
        assert_eq!(played(&one.page()), ["b"]);
        assert_eq!(lengths(&cues(&one, voice)), [(20, Some(2.0))]);
        // The narration that is said is the snapshot's as well.
        assert_eq!(one.deck().slides.len(), 3);
        assert_eq!(one.deck().slides[1].narration, "Say b.");
    }

    #[test]
    fn slides_that_share_an_id_each_get_their_own_voice() {
        let twins = "<main class=\"deck\"><section class=\"slide\" id=\"twin\">One<aside class=\"narration\">First.</aside></section><section class=\"slide\" id=\"twin\">Two<aside class=\"narration\">Second.</aside></section><section class=\"slide\">Three</section></main>";
        let all = snapshot(twins, Pick::Shown);
        // The audio is asked for by the slide's place, which tells the twins apart.
        let made = cues(&all, |place, _| {
            (place == 1).then(|| (vec![0.5; 6], narration::audio::RATE))
        });
        assert_eq!(made.len(), 3);
        assert!(made[0].clip.is_none(), "not its twin's voice");
        assert_eq!(made[1].clip.as_ref().map(Vec::len), Some(6));
        assert!(made[2].clip.is_none());
    }
}
