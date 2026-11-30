//! Spoken narration: each slide's `<aside class="narration">` read out by a hosted
//! text-to-speech service, OpenAI or ElevenLabs (see [`cloud`]), with the user's API key.
//!
//! The deck names its provider, voice and language in `<meta>` tags (see
//! [`crate::html::narration_provider`]). Each slide's audio is a WAV file next to the deck,
//! `narration/<slide id>.wav` (slides that share an id each have their own, see [`keys`]), and
//! `narration/manifest.json` keeps the fingerprint of the script, provider, voice and language
//! it was made from, so a changed slide is said again and an unchanged one never is.
//!
//! A slide's audio can also be the presenter's own voice, recorded in the presenter view (see
//! [`crate::voice::Voice::record_narration`]) and marked so in the manifest. It is the slide's
//! audio whatever its script says, and is never said again; deleting it brings the service's
//! audio back. Audio made elsewhere (see [`set_audio`]) is kept the same way, in the file it
//! came as (an MP3 stays an MP3, named in the manifest) when that is smaller than a WAV of it.

pub mod audio;
pub mod beats;
pub mod cloud;
mod generate;
mod manifest;
mod recordings;
mod settings;
pub mod timeline;
mod words;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::Serialize;
use tokio::sync::Notify;

use crate::deck::{self, Deck};
use crate::error::{Error, Result};
pub use cloud::{Provider, DEFAULT_PROVIDER};
pub use generate::Outcome;
pub use manifest::{audio_dir, audio_file, file_stem, fingerprint, kept_audio};
use manifest::{Entry, Manifest};
pub use recordings::{append_recording, delete_recording, playable, refusal, set_audio, Refusal};
pub use settings::{language, provider_of, Language, Settings, DEFAULT_LANGUAGE, LANGUAGES};
pub use words::{time_words, words, TimingProgress, TIMING_EVENT};

/// Emitted as a deck's narration is said: `{ deck, slide, done, total }`.
pub const RENDER_EVENT: &str = "narration-render";
/// The error a render the user cancelled ends with.
pub const CANCELLED: &str = "the narration was cancelled";

/// What narration can do on this machine right now.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechStatus {
    /// The deck whose narration is being said, if any.
    pub rendering: Option<String>,
    /// Who can say narration, the default first.
    pub providers: Vec<ProviderStatus>,
    pub languages: &'static [Language],
}

/// A provider of narration, as the Narration panel shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub id: &'static str,
    pub name: &'static str,
    /// Where its key comes from; None while it has none.
    pub key: Option<cloud::KeySource>,
    /// Its voices, the default first.
    pub voices: Vec<cloud::VoiceOption>,
}

impl ProviderStatus {
    fn of(home: &Path, provider: Provider) -> Self {
        ProviderStatus {
            id: provider.id(),
            name: provider.name(),
            key: cloud::key(home, provider).map(|(_, source)| source),
            voices: provider.voices().iter().map(Into::into).collect(),
        }
    }
}

/// How far saying a deck's narration has got.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderProgress {
    pub deck: String,
    /// The slide being said now; None once all are done.
    pub slide: Option<String>,
    /// Slides said so far, and how many there are to say.
    pub done: usize,
    pub total: usize,
}

/// Narration state, managed by Tauri: the render running.
#[derive(Default)]
pub struct Narration {
    /// Held while a deck's narration is said: one at a time.
    render: tokio::sync::Mutex<()>,
    /// The deck being said, and how to stop it.
    running: Mutex<Option<(String, Arc<Notify>)>>,
}

impl Narration {
    pub fn status(&self, home: &Path) -> SpeechStatus {
        SpeechStatus {
            rendering: self
                .running
                .lock()
                .unwrap()
                .as_ref()
                .map(|(d, _)| d.clone()),
            providers: cloud::PROVIDERS
                .into_iter()
                .map(|p| ProviderStatus::of(home, p))
                .collect(),
            languages: LANGUAGES,
        }
    }

    /// Stops saying narration, if it is; the render ends with [`CANCELLED`].
    pub fn cancel(&self) {
        if let Some((_, stop)) = self.running.lock().unwrap().as_ref() {
            stop.notify_one();
        }
    }

    /// Says the narration of the deck `file`'s `slides` (all of them for None) that has no
    /// up-to-date audio yet, calling `progress` as it goes. Returns every slide's audio.
    pub async fn render(
        &self,
        home: &Path,
        file: &Path,
        slides: Option<&[String]>,
        progress: impl Fn(RenderProgress),
    ) -> Result<Vec<SlideAudio>> {
        let wanted = |job: &Job| slides.map_or(true, |s| s.contains(&job.slide));
        self.render_by(file, None, wanted, progress, |p| service(home, p))
            .await
    }

    /// Like [`Narration::render`], for the deck as `snapshot` has it rather than as the file is
    /// by the time its turn comes: what an export says is the narration of the slides it was
    /// started for (see [`crate::export_snapshot`]), whatever was changed in the deck since.
    /// The slides are named by their `places` in the snapshot (from 0), as one may have no id
    /// or share it with another. Returns the audio of the snapshot's slides.
    pub async fn render_of(
        &self,
        home: &Path,
        file: &Path,
        snapshot: &Deck,
        places: &[usize],
        progress: impl Fn(RenderProgress),
    ) -> Result<Vec<SlideAudio>> {
        let wanted = |job: &Job| places.contains(&job.place);
        self.render_by(file, Some(snapshot), wanted, progress, |p| service(home, p))
            .await
    }

    /// Says the narration of the `wanted` slides of `snapshot` (or of the deck `file` as it is)
    /// that has no up-to-date audio yet, with what `service` gives for the deck's provider.
    async fn render_by<S, Saying>(
        &self,
        file: &Path,
        snapshot: Option<&Deck>,
        wanted: impl Fn(&Job) -> bool,
        progress: impl Fn(RenderProgress),
        service: impl FnOnce(Provider) -> Result<S>,
    ) -> Result<Vec<SlideAudio>>
    where
        S: Fn(Job) -> Saying,
        Saying: std::future::Future<Output = Result<cloud::Said>>,
    {
        let _one_at_a_time = self.render.lock().await;
        let loaded;
        let deck = match snapshot {
            Some(deck) => deck,
            None => {
                loaded = deck::load(file)?;
                &loaded
            }
        };
        let todo: Vec<Job> = jobs(file, deck).into_iter().filter(wanted).collect();
        if todo.is_empty() {
            return Ok(statuses(file, deck));
        }
        let say = service(todo[0].provider)?;
        let stop = Arc::new(Notify::new());
        *self.running.lock().unwrap() = Some((deck.id.clone(), stop.clone()));
        // Cleared however this ends, also when the caller drops it (a cancelled video export).
        let _clear = Clear(&self.running);
        tokio::select! {
            said = say_all(&say, file, &deck.id, &todo, &progress) => said?,
            _ = stop.notified() => return Err(Error::msg(CANCELLED)),
        };
        progress(RenderProgress {
            deck: deck.id.clone(),
            slide: None,
            done: todo.len(),
            total: todo.len(),
        });
        match snapshot {
            Some(deck) => Ok(statuses(file, deck)),
            None => Ok(statuses(file, &deck::load(file)?)),
        }
    }
}

/// Narration being said by a hosted service.
type Hosted = std::pin::Pin<Box<dyn std::future::Future<Output = Result<cloud::Said>> + Send>>;

/// The hosted service of `provider` saying a job, with the key the app in `home` has for it.
fn service(home: &Path, provider: Provider) -> Result<impl Fn(Job) -> Hosted> {
    let Some((key, _)) = cloud::key(home, provider) else {
        return Err(Error::msg(format!(
            "Add your {} API key in the Narration tab first.",
            provider.name()
        )));
    };
    Ok(move |job: Job| {
        let key = key.clone();
        let saying: Hosted = Box::pin(async move {
            cloud::say(job.provider, &key, &job.text, &job.voice, job.language.name).await
        });
        saying
    })
}

/// Empties the running render's slot when dropped.
struct Clear<'a>(&'a Mutex<Option<(String, Arc<Notify>)>>);

impl Drop for Clear<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = None;
    }
}

/// Says each job with `say`; dropping the future (on cancel) drops the request. A slide's audio
/// is kept under its [`keys`] name, so slides that share an id each keep their own.
async fn say_all<S, Saying>(
    say: &S,
    file: &Path,
    deck: &str,
    todo: &[Job],
    progress: &impl Fn(RenderProgress),
) -> Result<()>
where
    S: Fn(Job) -> Saying,
    Saying: std::future::Future<Output = Result<cloud::Said>>,
{
    let dir = audio_dir(file);
    fs::create_dir_all(&dir)?;
    for (done, job) in todo.iter().enumerate() {
        progress(RenderProgress {
            deck: deck.to_string(),
            slide: Some(job.slide.clone()),
            done,
            total: todo.len(),
        });
        let dest = audio_file(file, &job.key);
        let part = dest.with_extension("wav.part");
        let said = say(job.clone()).await.and_then(|said| {
            audio::write_wav(&part, &said.samples, audio::RATE)?;
            Ok((said.samples.len(), said.words))
        });
        let (samples, words) = match said {
            Ok(said) => said,
            Err(e) => {
                let _ = fs::remove_file(&part);
                return Err(Error::msg(format!("Slide {}: {e}", job.slide)));
            }
        };
        fs::rename(&part, &dest)?;
        Manifest::update(&dir, |manifest| {
            let seconds = samples as f64 / f64::from(audio::RATE);
            let made = Entry::made(job.fingerprint.clone(), seconds, words);
            manifest.slides.insert(job.key.clone(), made);
        })?;
    }
    Ok(())
}

/// Whether a slide's audio matches its narration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioState {
    /// The slide has no narration and no recording.
    None,
    /// It has narration, but no audio yet.
    Missing,
    /// Its audio was made from another script, voice or language.
    Stale,
    Ready,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideAudio {
    pub slide: String,
    pub state: AudioState,
    /// How long the audio there is plays, in seconds (out of date audio too).
    pub seconds: Option<f64>,
    /// It is the presenter's own recording, or audio made elsewhere.
    pub recorded: bool,
    /// It is audio made elsewhere (see [`set_audio`]).
    pub imported: bool,
    /// When each word of the audio is said is known (see [`time_words`]).
    pub timed: bool,
}

/// A slide's narration to say.
#[derive(Debug, Clone)]
struct Job {
    slide: String,
    /// Its place in the deck, from 0.
    place: usize,
    /// The name its audio is kept under (see [`keys`]).
    key: String,
    text: String,
    provider: Provider,
    voice: String,
    language: &'static Language,
    fingerprint: String,
}

/// What is said of a narration, which is Markdown: its words, without the marks around them.
/// Plain text comes out as it went in, so its audio stays up to date.
pub fn spoken(narration: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut out = String::new();
    let separate = |out: &mut String, separator: &str| {
        let end = out.trim_end().len();
        if end > 0 && out[end..].matches('\n').count() < separator.len() {
            out.truncate(end);
            out.push_str(separator);
        }
    };
    for event in Parser::new_ext(narration, options) {
        match event {
            Event::Text(text) | Event::Code(text) | Event::Html(text) | Event::InlineHtml(text) => {
                out.push_str(&text)
            }
            Event::SoftBreak | Event::HardBreak => out.push('\n'),
            Event::Start(Tag::Item)
            | Event::End(TagEnd::Item | TagEnd::TableRow | TagEnd::TableHead) => {
                separate(&mut out, "\n")
            }
            Event::End(TagEnd::TableCell) => out.push(' '),
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::BlockQuote(_)
                | TagEnd::CodeBlock
                | TagEnd::HtmlBlock
                | TagEnd::List(_)
                | TagEnd::Table,
            ) => separate(&mut out, "\n\n"),
            _ => {}
        }
    }
    out.trim_end().to_string()
}

/// The name each slide of `deck` keeps its audio under, in slide order: its id. Slides that
/// share an id (which the linter reports, and an export works with all the same) cannot share
/// their audio: the first keeps the id, and each one after it gets the id with its number among
/// them, which is no id a slide can have. So each has audio of its own, said once.
fn keys(deck: &Deck) -> Vec<String> {
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    deck.slides
        .iter()
        .map(|slide| {
            let nth = seen.entry(slide.id.as_str()).or_insert(0);
            *nth += 1;
            match *nth {
                1 => slide.id.clone(),
                nth => format!("{} ({nth})", slide.id),
            }
        })
        .collect()
}

/// The slides whose narration has no up-to-date audio. Who says them is what `deck` names, as
/// [`statuses`] judges the audio by: the file is not read for that again, so a deck an export
/// holds is said as it was when the export started.
fn jobs(file: &Path, deck: &Deck) -> Vec<Job> {
    let (provider, voice, language) = deck.narration.resolved();
    let audio = statuses(file, deck);
    let keys = keys(deck);
    deck.slides
        .iter()
        .zip(audio)
        .zip(keys)
        .enumerate()
        .filter(|(_, ((_, a), _))| matches!(a.state, AudioState::Missing | AudioState::Stale))
        .map(|(place, ((slide, _), key))| Job {
            slide: slide.id.clone(),
            place,
            key,
            text: spoken(&slide.narration),
            provider,
            voice: voice.to_string(),
            language,
            fingerprint: fingerprint(provider, &spoken(&slide.narration), voice, language.id),
        })
        .collect()
}

/// Every slide's audio, in slide order.
pub fn statuses(file: &Path, deck: &Deck) -> Vec<SlideAudio> {
    // The deck names who says it: the file is not read for that again.
    let (provider, voice, language) = deck.narration.resolved();
    let dir = audio_dir(file);
    let manifest = Manifest::read(&dir);
    deck.slides
        .iter()
        .zip(keys(deck))
        .map(|(slide, key)| {
            let entry = manifest
                .slides
                .get(&key)
                .filter(|e| e.path(&dir, &key).is_file());
            let seconds = entry.map(|e| e.seconds);
            let text = spoken(&slide.narration);
            let recorded = entry.is_some_and(|e| e.recorded);
            let imported = entry.is_some_and(|e| e.imported);
            let timed = entry.is_some_and(|e| e.timed_words().is_some());
            let state = match entry {
                _ if recorded => AudioState::Ready,
                _ if text.is_empty() => AudioState::None,
                None => AudioState::Missing,
                Some(e) if e.fingerprint == fingerprint(provider, &text, voice, language.id) => {
                    AudioState::Ready
                }
                Some(_) => AudioState::Stale,
            };
            SlideAudio {
                slide: slide.id.clone(),
                state,
                seconds,
                recorded,
                imported,
                timed,
            }
        })
        .collect()
}

/// The up-to-date audio of the slides of `deck` at `places` (each one's place in the deck,
/// from 0) that have it, by place: its samples and their rate. A slide is asked for by its
/// place, as two slides may share an id: each has the audio kept for it (see [`keys`]).
pub fn ready_audio(file: &Path, deck: &Deck, places: &[usize]) -> BTreeMap<usize, (Vec<f32>, u32)> {
    let audio = statuses(file, deck);
    let keys = keys(deck);
    places
        .iter()
        .filter_map(|place| {
            if audio.get(*place)?.state != AudioState::Ready {
                return None;
            }
            let read = audio::read(&kept_audio(file, keys.get(*place)?)).ok()?;
            Some((*place, read))
        })
        .collect()
}

#[cfg(test)]
mod testing {
    use std::fs;
    use std::path::{Path, PathBuf};

    /// An MP3 file of `frames` frames of silence (1152 samples each, mono, at 44.1 kHz).
    pub fn silent_mp3(frames: usize) -> Vec<u8> {
        // MPEG-1 Layer III, 128 kbit/s, 44.1 kHz, mono: 417 bytes a frame, and one of zeros
        // after its header holds no sound.
        let mut frame = vec![0xFF, 0xFB, 0x90, 0xC4];
        frame.resize(417, 0);
        frame.repeat(frames)
    }

    pub fn temp_dir() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("slopslide-narration-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The deck file `name` in `dir`, with `head` in its head and `slides` in it.
    pub fn deck_with(dir: &Path, name: &str, head: &str, slides: &str) -> PathBuf {
        let file = dir.join(name);
        fs::write(
            &file,
            format!("<!DOCTYPE html><html><head><title>T</title>{head}</head><body><main class=\"deck\">{slides}</main></body></html>"),
        )
        .unwrap();
        file
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{deck_with, temp_dir};
    use super::*;

    #[test]
    fn only_the_words_of_markdown_are_said() {
        assert_eq!(
            spoken("Plain text.\nSame part\n\nNext < part."),
            "Plain text.\nSame part\n\nNext < part."
        );
        assert_eq!(
            spoken("# Title\n\nSay **this** and `that`, [here](https://a.b).\n\n- One\n  - Inner\n- Two\n\n> Quote"),
            "Title\n\nSay this and that, here.\n\nOne\nInner\n\nTwo\n\nQuote"
        );
        assert_eq!(spoken("| A | B |\n|---|---|\n| 1 | 2 |"), "A B\n1 2");
        assert_eq!(spoken("Say <hi> & wave"), "Say <hi> & wave");
        assert_eq!(spoken("---"), "");
    }

    #[test]
    fn formatting_narration_keeps_its_audio_and_marks_alone_are_no_narration() {
        let dir = temp_dir();
        let file = deck_with(
            &dir,
            "talk",
            "",
            r#"<section class="slide" id="a"><aside class="narration">Say **this**.</aside></section><section class="slide" id="b"><aside class="narration">---</aside></section>"#,
        );
        let settings = Settings::of(&fs::read_to_string(&file).unwrap());
        let (voice, language) = (settings.voice, settings.language);
        let audio = audio_dir(&file);
        fs::create_dir_all(&audio).unwrap();
        fs::write(audio_file(&file, "a"), "").unwrap();
        Manifest {
            slides: BTreeMap::from([(
                "a".to_string(),
                Entry::made(
                    fingerprint(Provider::OpenAi, "Say this.", &voice, &language),
                    1.0,
                    None,
                ),
            )]),
        }
        .write(&audio)
        .unwrap();
        let states: Vec<_> = statuses(&file, &deck::load(&file).unwrap())
            .into_iter()
            .map(|a| a.state)
            .collect();
        assert_eq!(states, [AudioState::Ready, AudioState::None]);
    }

    #[test]
    fn changing_the_provider_makes_the_audio_stale() {
        let dir = temp_dir();
        let file = deck_with(
            &dir,
            "deck.html",
            "",
            r#"<section class="slide" id="a"><aside class="narration">Say A.</aside></section>"#,
        );
        fs::create_dir_all(audio_dir(&file)).unwrap();
        fs::write(audio_file(&file, "a"), "").unwrap();
        Manifest {
            slides: BTreeMap::from([(
                "a".to_string(),
                Entry::made(
                    fingerprint(Provider::OpenAi, "Say A.", "marin", "en"),
                    1.0,
                    None,
                ),
            )]),
        }
        .write(&audio_dir(&file))
        .unwrap();
        let state = |file: &Path| statuses(file, &deck::load(file).unwrap())[0].state;
        assert_eq!(state(&file), AudioState::Ready);
        let html = fs::read_to_string(&file).unwrap();
        let html = crate::html::set_narration_voice(&html, "coral");
        fs::write(
            &file,
            crate::html::set_narration_provider(&html, Some("elevenlabs")),
        )
        .unwrap();
        assert_eq!(state(&file), AudioState::Stale);
        let jobs = jobs(&file, &deck::load(&file).unwrap());
        assert_eq!(jobs[0].provider, Provider::ElevenLabs);
        // OpenAI's voice is none of ElevenLabs': its default says it.
        let george = cloud::ELEVENLABS_VOICES[0].id;
        assert_eq!(jobs[0].voice, george);
        assert_eq!(
            jobs[0].fingerprint,
            fingerprint(Provider::ElevenLabs, "Say A.", george, "en")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_hosted_provider_needs_its_key_before_saying_anything() {
        let dir = temp_dir();
        let file = deck_with(
            &dir,
            "deck.html",
            r#"<meta name="slopslide-narration-provider" content="elevenlabs">"#,
            r#"<section class="slide" id="a"><aside class="narration">Hi.</aside></section>"#,
        );
        let narration = Narration::default();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // The app home has no key saved; only an environment key could get past this.
        if std::env::var("ELEVENLABS_API_KEY").is_err() {
            let err = rt
                .block_on(narration.render(&dir, &file, None, |_| {}))
                .unwrap_err();
            assert!(err.to_string().contains("ElevenLabs API key"), "{err}");
        }
        let status = narration.status(&dir);
        let ids: Vec<&str> = status.providers.iter().map(|p| p.id).collect();
        assert_eq!(ids, ["openai", "elevenlabs"]);
        assert_eq!(status.providers[0].voices[0].id, "marin");
        assert_eq!(
            status.providers[1].voices[0].id,
            cloud::ELEVENLABS_VOICES[0].id
        );
        cloud::set_key(&dir, Provider::OpenAi, Some("sk-x")).unwrap();
        let status = narration.status(&dir);
        assert_eq!(status.providers[0].key, Some(cloud::KeySource::Saved));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn statuses_tell_missing_stale_and_ready_audio_apart() {
        let dir = temp_dir();
        let slides = r#"<section class="slide" id="a"><aside class="narration">Say A.</aside></section><section class="slide" id="b"><aside class="narration">Say B.</aside></section><section class="slide" id="c"></section>"#;
        let file = deck_with(&dir, "deck.html", "", slides);
        let deck = deck::load(&file).unwrap();
        let states = |deck: &Deck| {
            statuses(&file, deck)
                .iter()
                .map(|a| a.state)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            states(&deck),
            [AudioState::Missing, AudioState::Missing, AudioState::None]
        );
        assert_eq!(jobs(&file, &deck).len(), 2);

        // Audio for a, made from its script; audio for b, made from an older one.
        let audio = audio_dir(&file);
        fs::create_dir_all(&audio).unwrap();
        audio::write_wav(&audio.join("a.wav"), &[0.0; 12_000], audio::RATE).unwrap();
        audio::write_wav(&audio.join("b.wav"), &[0.0; 24_000], audio::RATE).unwrap();
        let mut manifest = Manifest::default();
        manifest.slides.insert(
            "a".into(),
            Entry::made(
                fingerprint(Provider::OpenAi, "Say A.", "marin", "en"),
                0.5,
                None,
            ),
        );
        manifest.slides.insert(
            "b".into(),
            Entry::made(
                fingerprint(Provider::OpenAi, "Old B.", "marin", "en"),
                1.0,
                None,
            ),
        );
        manifest.write(&audio).unwrap();
        let found = statuses(&file, &deck);
        assert_eq!(
            found.iter().map(|a| a.state).collect::<Vec<_>>(),
            [AudioState::Ready, AudioState::Stale, AudioState::None]
        );
        assert_eq!(found[0].seconds, Some(0.5));
        assert_eq!(found[1].seconds, Some(1.0));
        let todo = jobs(&file, &deck);
        assert_eq!(todo.len(), 1);
        assert_eq!(
            (
                todo[0].slide.as_str(),
                todo[0].text.as_str(),
                todo[0].voice.as_str(),
                todo[0].language.name
            ),
            ("b", "Say B.", "marin", "English")
        );
        assert_eq!(
            ready_audio(&file, &deck, &[0, 1, 2, 9])
                .keys()
                .collect::<Vec<_>>(),
            [&0]
        );
        assert!(
            ready_audio(&file, &deck, &[1]).is_empty(),
            "only those asked"
        );

        // Another voice makes all of it out of date.
        let file = deck_with(
            &dir,
            "deck.html",
            "<meta name=\"slopslide-narration-voice\" content=\"coral\">",
            slides,
        );
        let deck = deck::load(&file).unwrap();
        assert_eq!(
            states(&deck),
            [AudioState::Stale, AudioState::Stale, AudioState::None]
        );
        assert_eq!(jobs(&file, &deck)[0].voice, "coral");

        // A missing audio file is missing, whatever the manifest says.
        fs::remove_file(audio.join("a.wav")).unwrap();
        assert_eq!(states(&deck)[0], AudioState::Missing);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_export_hears_the_audio_of_its_snapshots_slides_by_their_place() {
        let dir = temp_dir();
        let said = |id: &str, text: &str| {
            format!(
                r#"<section class="slide" id="{id}"><aside class="narration">{text}</aside></section>"#
            )
        };
        // Two slides share an id; only the first one's narration has been said.
        let slides = [
            said("a", "Say A."),
            said("twin", "One."),
            said("twin", "Two."),
        ];
        let file = deck_with(&dir, "deck.html", "", &slides.join(""));
        let snapshot = deck::load(&file).unwrap();
        let audio = audio_dir(&file);
        fs::create_dir_all(&audio).unwrap();
        audio::write_wav(&audio.join("a.wav"), &[0.0; 12_000], audio::RATE).unwrap();
        audio::write_wav(&audio.join("twin.wav"), &[0.0; 24_000], audio::RATE).unwrap();
        let mut manifest = Manifest::default();
        for (id, text) in [("a", "Say A."), ("twin", "One.")] {
            let made = Entry::made(
                fingerprint(Provider::OpenAi, text, "marin", "en"),
                0.5,
                None,
            );
            manifest.slides.insert(id.into(), made);
        }
        manifest.write(&audio).unwrap();
        let ready = ready_audio(&file, &snapshot, &[0, 1, 2]);
        assert_eq!(ready.keys().collect::<Vec<_>>(), [&0, &1]);
        assert_eq!(ready[&1].0.len(), 24_000);
        assert!(
            !ready.contains_key(&2),
            "the other twin is not given the first one's voice"
        );

        // The deck changes while its narration is said: a slide goes in at the front. Going by
        // the file as it is now, every place is another slide; the snapshot's are its own.
        let mut changed = vec![said("n", "New.")];
        changed.extend(slides.iter().cloned());
        deck_with(&dir, "deck.html", "", &changed.join(""));
        let now = deck::load(&file).unwrap();
        assert_eq!(
            ready_audio(&file, &now, &[0, 1, 2])
                .keys()
                .collect::<Vec<_>>(),
            [&1, &2]
        );
        let ready = ready_audio(&file, &snapshot, &[0, 1, 2]);
        assert_eq!(ready.keys().collect::<Vec<_>>(), [&0, &1]);
        assert_eq!(
            ready[&0].0.len(),
            12_000,
            "slide a's voice at slide a's place"
        );

        // Saying the snapshot's narration looks at the snapshot, not at the file: with nothing
        // of it left to say, it needs no key and reports the snapshot's slides.
        let snapshot =
            deck::load(&deck_with(&dir, "said.html", "", &slides[..1].join(""))).unwrap();
        fs::write(dir.join("said.html"), "<main class=\"deck\"></main>").unwrap();
        let narration = Narration::default();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let live = rt
            .block_on(narration.render(&dir, &dir.join("said.html"), None, |_| {}))
            .unwrap();
        assert!(live.is_empty(), "the file has no slides by now");
        let heard = rt
            .block_on(narration.render_of(&dir, &file, &snapshot, &[0], |_| {}))
            .unwrap();
        assert_eq!(heard.len(), 1);
        assert_eq!(
            (heard[0].slide.as_str(), heard[0].state),
            ("a", AudioState::Ready)
        );
        fs::remove_dir_all(dir).unwrap();
    }

    /// A service that says a job as silence a tenth of a second long for each letter of its
    /// text, and counts what it was asked to say.
    fn silence(
        said: &std::cell::RefCell<Vec<String>>,
    ) -> impl Fn(Job) -> std::future::Ready<Result<cloud::Said>> + '_ {
        move |job: Job| {
            said.borrow_mut().push(job.text.clone());
            std::future::ready(Ok(cloud::Said {
                samples: vec![0.0; job.text.len() * (audio::RATE as usize / 10)],
                words: None,
            }))
        }
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn slides_that_share_an_id_or_have_none_are_each_said_once_with_their_own_audio() {
        let dir = temp_dir();
        let said = |id: &str, text: &str| {
            format!(
                r#"<section class="slide"{id}><aside class="narration">{text}</aside></section>"#
            )
        };
        let twin = r#" id="twin""#;
        let slides = [
            said(r#" id="a""#, "A."),
            said(twin, "First twin."),
            said(twin, "The second twin."),
            said("", "A slide without an id."),
        ];
        let file = deck_with(&dir, "deck.html", "", &slides.join(""));
        let snapshot = deck::load(&file).unwrap();
        assert_eq!(keys(&snapshot), ["a", "twin", "twin (2)", "#4"]);
        let narration = Narration::default();
        let rt = runtime();
        let asked = std::cell::RefCell::new(Vec::new());
        let render = |places: &[usize]| {
            let wanted = |job: &Job| places.contains(&job.place);
            rt.block_on(narration.render_by(
                &file,
                Some(&snapshot),
                wanted,
                |_| {},
                |_| Ok(silence(&asked)),
            ))
            .unwrap()
        };

        // Only the first twin is exported: it alone is said, and it has its own voice.
        let states = |audio: &[SlideAudio]| audio.iter().map(|a| a.state).collect::<Vec<_>>();
        let (missing, ready) = (AudioState::Missing, AudioState::Ready);
        assert_eq!(states(&render(&[1])), [missing, ready, missing, missing]);
        assert_eq!(*asked.borrow(), ["First twin."]);
        let tenth = audio::RATE as usize / 10;
        let heard = ready_audio(&file, &snapshot, &[0, 1, 2, 3]);
        assert_eq!(heard.keys().collect::<Vec<_>>(), [&1]);
        assert_eq!(heard[&1].0.len(), "First twin.".len() * tenth);

        // Then both twins and the slide without an id: what is left of them is said, each
        // keeps its own audio, and none takes another's.
        assert_eq!(states(&render(&[1, 2, 3])), [missing, ready, ready, ready]);
        assert_eq!(asked.borrow().len(), 3);
        let heard = ready_audio(&file, &snapshot, &[1, 2, 3]);
        for (place, text) in [
            (1, "First twin."),
            (2, "The second twin."),
            (3, "A slide without an id."),
        ] {
            assert_eq!(heard[&place].0.len(), text.len() * tenth, "slide {place}");
        }

        // Nothing is said, or paid for, a second time.
        render(&[1, 2, 3]);
        assert_eq!(asked.borrow().len(), 3);
        // The app's own render of the deck finds the same audio up to date.
        assert_eq!(
            states(&statuses(&file, &deck::load(&file).unwrap())),
            [missing, ready, ready, ready]
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_snapshots_narration_is_said_in_the_voice_the_snapshot_names() {
        let dir = temp_dir();
        let slides =
            r#"<section class="slide" id="a"><aside class="narration">Say A.</aside></section>"#;
        let file = deck_with(&dir, "deck.html", "", slides);
        let snapshot = deck::load(&file).unwrap();
        assert_eq!(snapshot.narration.voice, "marin");
        // The deck gets another voice while the export waits for its turn.
        deck_with(
            &dir,
            "deck.html",
            "<meta name=\"slopslide-narration-voice\" content=\"ash\">",
            slides,
        );
        assert_eq!(deck::load(&file).unwrap().narration.voice, "ash");
        let todo = jobs(&file, &snapshot);
        assert_eq!(todo[0].voice, "marin");
        assert_eq!(
            todo[0].fingerprint,
            fingerprint(Provider::OpenAi, "Say A.", "marin", "en")
        );

        let asked = std::cell::RefCell::new(Vec::new());
        let narration = Narration::default();
        let audio = runtime()
            .block_on(narration.render_by(
                &file,
                Some(&snapshot),
                |_| true,
                |_| {},
                |_| Ok(silence(&asked)),
            ))
            .unwrap();
        assert_eq!(
            audio[0].state,
            AudioState::Ready,
            "what was paid for is heard"
        );
        assert_eq!(ready_audio(&file, &snapshot, &[0]).len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rendering_nothing_needs_no_key() {
        let dir = temp_dir();
        let file = deck_with(
            &dir,
            "deck.html",
            "",
            r#"<section class="slide" id="a"></section>"#,
        );
        let narration = Narration::default();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let audio = rt
            .block_on(narration.render(&dir, &file, None, |_| {}))
            .unwrap();
        assert_eq!(audio[0].state, AudioState::None);
        // With narration but no key for the default provider, it says what to do.
        if std::env::var("OPENAI_API_KEY").is_err() {
            let file = deck_with(
                &dir,
                "deck.html",
                "",
                r#"<section class="slide" id="a"><aside class="narration">Hi.</aside></section>"#,
            );
            let err = rt
                .block_on(narration.render(&dir, &file, None, |_| {}))
                .unwrap_err();
            assert!(err.to_string().contains("OpenAI API key"), "{err}");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
