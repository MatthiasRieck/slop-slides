//! The deck as an export holds it: one [`Snapshot`] of its source, read once when the export
//! starts, with the slides it was asked for found in it. Everything the export makes comes from
//! that snapshot: the page its hidden window loads (served by protocol.rs in place of the
//! file), the standalone HTML file, the narration, timings, notes and sections. So the deck may
//! change while a long export runs (a narration that takes minutes to say) and the export still
//! shows and says the slides it was started for, each paired with its own voice and notes.
//!
//! The Export dialog names its slides as the deck had them when they were chosen
//! ([`ExportSlide`]): they are found again by what they are, not by where they were (see
//! [`resolve`]). A slide needs no id for any of it, and two may share one: within a snapshot a
//! slide is its place in the deck. Nothing here asks the linter: a deck that can be displayed
//! can be exported.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::deck::{self, Deck, Slide};
use crate::error::{Error, Result};
use crate::export_job::{NO_SHOWN_SLIDES, NO_SLIDES};
use crate::protocol::snapshots::{self, Served};
use crate::{comments, html, review};

/// A slide chosen for an export, as the deck had it when it was chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSlide {
    /// Its id, as the deck named it (`#3` for the third slide when it has none).
    pub id: String,
    /// Its place in the deck, from 0.
    pub index: usize,
    /// The hash of its markup.
    pub hash: String,
}

impl ExportSlide {
    /// The slide at `index` of `deck`, as it is.
    pub fn of(deck: &Deck, index: usize) -> ExportSlide {
        let slide = &deck.slides[index];
        ExportSlide {
            id: slide.id.clone(),
            index,
            hash: slide.hash.clone(),
        }
    }

    /// The slides of `deck` that `wanted` holds for, as they are.
    pub fn those(deck: &Deck, wanted: impl Fn(usize, &Slide) -> bool) -> Vec<ExportSlide> {
        (0..deck.slides.len())
            .filter(|index| wanted(*index, &deck.slides[*index]))
            .map(|index| ExportSlide::of(deck, index))
            .collect()
    }
}

/// Which slides an export holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick<'a> {
    /// Every slide that is not hidden, as the deck shows itself: what the agent's export tool
    /// has always made. A deck that shows none is an error.
    Shown,
    /// The whole deck as it is, hidden slides hidden: the agent's standalone HTML file and its
    /// slide images, which have always held every slide.
    Whole,
    /// Exactly these slides, each as a showing slide, hidden in the deck or not: what the
    /// Export dialog asks for. An empty list is an error.
    Listed(&'a [ExportSlide]),
}

impl<'a> Pick<'a> {
    /// The slides the dialog chose, or every shown slide without a list.
    pub fn of(slides: Option<&'a [ExportSlide]>) -> Pick<'a> {
        slides.map_or(Pick::Shown, Pick::Listed)
    }

    /// The slides the dialog chose, or the whole deck as it is without a list.
    pub fn or_whole(slides: Option<&'a [ExportSlide]>) -> Pick<'a> {
        slides.map_or(Pick::Whole, Pick::Listed)
    }
}

/// How the slides of a snapshot were picked (see [`Pick`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Shown,
    Whole,
    Listed,
}

/// The error an export ends with whose chosen slide is no longer in the deck.
pub fn gone(slide: &ExportSlide) -> String {
    format!(
        "slide {} is no longer in the deck; choose the slides again",
        slide.index + 1
    )
}

/// Whether `id` only says where a slide without an id was (`#3`), which another slide is by
/// the time one is added or removed before it.
fn positional(id: &str) -> bool {
    id.strip_prefix('#')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Where the `chosen` slides are in `deck`, in the deck's order. Each is found by what it is:
/// at the same place with the same markup; else the slide with that markup (the one with that
/// id, or the nearest, when several have it); else the slide with that id, when exactly one has
/// it and the id is its own (its markup was edited meanwhile: it is exported as it is now). A
/// slide that is none of those is gone, which fails the export rather than exporting another.
pub fn resolve(deck: &Deck, chosen: &[ExportSlide]) -> Result<Vec<usize>> {
    if chosen.is_empty() {
        return Err(Error::msg(NO_SLIDES));
    }
    // A slide named twice is in the export once.
    let mut once: Vec<&ExportSlide> = Vec::with_capacity(chosen.len());
    for slide in chosen {
        if !once.contains(&slide) {
            once.push(slide);
        }
    }
    let chosen = once;
    let slides = &deck.slides;
    let mut found: Vec<Option<usize>> = vec![None; chosen.len()];
    let mut taken: HashSet<usize> = HashSet::new();
    // Those still where they were come first, so that none of them is taken for a copy of
    // itself that moved.
    for (at, slide) in chosen.iter().enumerate() {
        let same = slides
            .get(slide.index)
            .is_some_and(|s| s.hash == slide.hash);
        if same && taken.insert(slide.index) {
            found[at] = Some(slide.index);
        }
    }
    for (at, slide) in chosen.iter().enumerate() {
        if found[at].is_some() {
            continue;
        }
        let free = |index: &usize| !taken.contains(index);
        let distance = |index: &usize| index.abs_diff(slide.index);
        let by_hash = || {
            let same: Vec<usize> = (0..slides.len())
                .filter(|i| slides[*i].hash == slide.hash)
                .filter(free)
                .collect();
            let named: Vec<usize> = same
                .iter()
                .copied()
                .filter(|i| slides[*i].id == slide.id)
                .collect();
            let among = if named.is_empty() { same } else { named };
            among.into_iter().min_by_key(distance)
        };
        let by_id = || {
            if positional(&slide.id) {
                return None;
            }
            let mut named = (0..slides.len()).filter(|i| slides[*i].id == slide.id);
            let only = named.next()?;
            (named.next().is_none() && free(&only)).then_some(only)
        };
        let index = by_hash()
            .or_else(by_id)
            .ok_or_else(|| Error::msg(gone(slide)))?;
        taken.insert(index);
        found[at] = Some(index);
    }
    let mut indexes: Vec<usize> = found.into_iter().flatten().collect();
    indexes.sort_unstable();
    Ok(indexes)
}

/// One deck as an export holds it: its source as it was read, once, and the slides picked.
pub struct Snapshot {
    file: PathBuf,
    source: String,
    deck: Deck,
    /// Where the export's slides are in the deck, in its order.
    indexes: Vec<usize>,
    kind: Kind,
    /// The folders the snapshot's page may load files from, besides the deck's own.
    roots: Vec<PathBuf>,
}

impl Snapshot {
    /// The deck `file` as it is on disk now, holding the slides `pick` names.
    pub fn take(file: &Path, pick: Pick) -> Result<Snapshot> {
        let cached = crate::deck_cache::get(file)?;
        let deck = cached.parsed().deck(file);
        Snapshot::new(file, cached.source().to_string(), deck, pick)
    }

    /// The deck `file` with the text `source`, holding the slides `pick` names.
    #[cfg(test)]
    pub fn of(file: &Path, source: &str, pick: Pick) -> Result<Snapshot> {
        let deck = deck::Parsed::of(source).deck(file);
        Snapshot::new(file, source.to_string(), deck, pick)
    }

    fn new(file: &Path, source: String, deck: Deck, pick: Pick) -> Result<Snapshot> {
        let (indexes, kind) = match pick {
            Pick::Shown => {
                let shown: Vec<usize> = (0..deck.slides.len())
                    .filter(|i| !deck.slides[*i].hidden)
                    .collect();
                if shown.is_empty() {
                    return Err(Error::msg(NO_SHOWN_SLIDES));
                }
                (shown, Kind::Shown)
            }
            Pick::Whole => ((0..deck.slides.len()).collect(), Kind::Whole),
            Pick::Listed(chosen) => (resolve(&deck, chosen)?, Kind::Listed),
        };
        Ok(Snapshot {
            file: file.to_path_buf(),
            source,
            deck,
            indexes,
            kind,
            roots: Vec::new(),
        })
    }

    /// The snapshot with the files of `root` (the workspace the deck is exported from) served
    /// to its page too, when the deck is in there: a deck may load what lies beside its folder.
    pub fn within(mut self, root: Option<&Path>) -> Snapshot {
        if let Some(root) = root.filter(|root| crate::workspace::inside(root, &self.file)) {
            self.roots.push(root.to_path_buf());
        }
        self
    }

    /// The deck file the snapshot is of.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The deck's source as the snapshot read it.
    #[cfg(test)]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The deck as the snapshot read it: every slide, exported or not.
    pub fn deck(&self) -> &Deck {
        &self.deck
    }

    /// The slides' canvas, in CSS pixels.
    pub fn canvas(&self) -> (u32, u32) {
        html::slide_size(&self.source).pixels()
    }

    /// Where the export's slides are in the deck, in its order.
    pub fn indexes(&self) -> &[usize] {
        &self.indexes
    }

    /// How many slides the export holds.
    pub fn len(&self) -> usize {
        self.indexes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.indexes.is_empty()
    }

    /// The export's slides, in the deck's order.
    pub fn slides(&self) -> impl Iterator<Item = &Slide> + '_ {
        self.indexes.iter().map(|index| &self.deck.slides[*index])
    }

    /// The ids of the export's slides, as the deck names them, in order.
    pub fn ids(&self) -> Vec<String> {
        self.slides().map(|slide| slide.id.clone()).collect()
    }

    /// The page an export's hidden window loads: the snapshot's source with every slide in
    /// place, so the styles that count slides (`:nth-child`) apply as they do in the deck. For
    /// a list, exactly its slides show (they lose their `data-hidden`, every other slide gets
    /// it), so the page's helpers, which go through the slides that show, and the export agree
    /// on each slide by its place among them. Without a list it is the source as it is.
    pub fn page(&self) -> String {
        match self.kind {
            Kind::Listed => html::show_only(&self.source, &self.indexes),
            Kind::Shown | Kind::Whole => self.source.clone(),
        }
    }

    /// [`Snapshot::page`] as a hidden window is served it: each slide says its place in the
    /// deck (see [`html::with_places`]), which the page's helpers find it by. So the slide the
    /// export means by a place is the one the page shows for it, also where the webview takes
    /// other elements for slides than the app does.
    pub fn served_page(&self) -> String {
        html::with_places(&self.page())
    }

    /// Serves [`Snapshot::served_page`] to a hidden window until what this gives is dropped
    /// (see [`snapshots`]), with the files of the deck's folder (and of [`Snapshot::within`])
    /// for the page to load, whatever becomes of the open workspace meanwhile.
    pub fn serve(&self) -> Served {
        let mut roots = vec![deck::folder(&self.file).to_path_buf()];
        roots.extend(self.roots.iter().cloned());
        snapshots::serve(&self.file, self.served_page(), &roots)
    }

    /// The export's slides as one HTML file that stands on its own, its assets inlined. A list
    /// leaves exactly its slides in the file, each showing, and none of the app's comments,
    /// review marks or instructions for the agent, which are the author's own; the whole deck is the source as it is. Without
    /// `notes`, the slides lose their speaker notes and narration scripts.
    pub fn standalone(&self, notes: bool) -> String {
        let source = html::ensure_runtime(&self.standalone_source(notes));
        let folder = deck::folder(&self.file);
        html::inline_assets(&source, |rel| {
            let path = deck::resolve_in_deck(folder, rel).ok()?;
            Some((
                crate::assets::mime_for(rel).to_string(),
                std::fs::read(path).ok()?,
            ))
        })
    }

    /// What [`Snapshot::standalone`] is made from, before the runtime and the assets go in.
    fn standalone_source(&self, notes: bool) -> String {
        let mut out = match self.kind {
            Kind::Listed => {
                let kept = html::keep_slides(&self.source, &self.indexes);
                html::set_instructions(&without_marks(&html::show_all(&kept)), None)
            }
            Kind::Shown | Kind::Whole => self.source.clone(),
        };
        if !notes {
            out = html::without_notes(&out);
        }
        out
    }

    /// The notes of the export's slides, by each one's place among them; narration stands in
    /// where a slide has none, as the words go on being said.
    pub fn notes(&self) -> HashMap<usize, String> {
        self.slides()
            .enumerate()
            .filter_map(|(place, slide)| {
                let text = if slide.notes.is_empty() {
                    &slide.narration
                } else {
                    &slide.notes
                };
                (!text.is_empty()).then(|| (place, text.clone()))
            })
            .collect()
    }

    /// The deck's sections that have one of the export's slides: each one's name, and the place
    /// among the export's slides of the first it has.
    pub fn sections(&self) -> Vec<(String, usize)> {
        let sections = &self.deck.sections;
        sections
            .iter()
            .enumerate()
            .filter_map(|(i, section)| {
                let end = sections
                    .get(i + 1)
                    .map_or(self.deck.slides.len(), |next| next.before);
                let first = self
                    .indexes
                    .iter()
                    .position(|index| (section.before..end).contains(index))?;
                Some((section.title.clone(), first))
            })
            .collect()
    }
}

/// `html` without the app's comments and review marks: the blocks at the end of `<body>` (see
/// [`crate::app_block`]), which sit outside the slides and are keyed by slide. What is left of a
/// damaged block (its data, a marker without its other half) goes too.
pub fn without_marks(html: &str) -> String {
    let mut out = html.to_string();
    while let Some(range) = review::block_range(&out).or_else(|| comments::block_range(&out)) {
        out = html::remove(&out, &range);
    }
    for id in [review::SCRIPT_ID, comments::SCRIPT_ID] {
        while let Some(range) = script_with_id(&out, id) {
            out = html::remove(&out, &range);
        }
    }
    for marker in [review::START, review::END, comments::START, comments::END] {
        while let Some(at) = out.find(marker) {
            out = html::remove(&out, &(at..at + marker.len()));
        }
    }
    out
}

/// The whole `<script id="{id}">…</script>` element of `html`, if it has one.
fn script_with_id(html: &str, id: &str) -> Option<std::ops::Range<usize>> {
    let mut from = 0;
    while let Some(start) = html::find_ci(html, from, "<script") {
        from = start + 1;
        let Some(tag) = html::parse_tag(html, start) else {
            continue;
        };
        if !tag.is("script") || tag.attr("id").map_or(true, |attr| attr.value != id) {
            continue;
        }
        let end = tag
            .end_tag()
            .map_or(html.len(), |close| match html[close..].find('>') {
                Some(e) => close + e + 1,
                None => html.len(),
            });
        return Some(start..end);
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_support::TempDir;

    /// A deck of the slides a, b (hidden), one without an id, and d (hidden).
    pub(crate) const DECK: &str = "<html><head><title>Talk</title></head><body><main class=\"deck\">\n  <div class=\"deck-section\" data-title=\"Intro\"></div>\n  <section class=\"slide\" id=\"a\">A<aside class=\"notes\">Say hello</aside></section>\n  <section class=\"slide\" data-hidden id=\"b\">B<aside class=\"narration\">Spoken</aside></section>\n  <div class=\"deck-section\" data-title=\"Middle\"></div>\n  <section class=\"slide\">C</section>\n  <div class=\"deck-section\" data-title=\"End\"></div>\n  <section class=\"slide\" id=\"d\" data-hidden>D</section>\n</main></body></html>";

    /// A deck the linter has much to say about, and which displays all the same: a slide
    /// without an id, two with the same id, two that are the same to the letter, an asset that
    /// is not there, an element never closed, and a hidden slide.
    pub(crate) const BROKEN: &str = "<html><head><title>Broken</title></head><body><main class=\"deck\">\n  <section class=\"slide\"><h1>No id</h1><aside class=\"notes\">First notes</aside></section>\n  <section class=\"slide\" id=\"twin\"><h1>Twin one</h1><aside class=\"notes\">One</aside></section>\n  <section class=\"slide\" id=\"twin\"><h1>Twin two</h1><img src=\"assets/missing.png\"><aside class=\"notes\">Two</aside></section>\n  <section class=\"slide\" id=\"same\"><p>Same</p></section>\n  <section class=\"slide\" id=\"same\"><p>Same</p></section>\n  <section class=\"slide\" data-hidden><div><p>Never closed</section>\n</main>\n  <!-- slopslide:comments (managed by SlopSlide, do not edit) -->\n  <script type=\"application/json\" id=\"slopslide-comments\">{\"twin\":[{\"id\":\"c1\",\"text\":\"Private remark\"}]}</script>\n  <!-- /slopslide:comments -->\n</body></html>";

    /// `source` as the deck file of a folder of its own.
    pub(crate) fn file_of(source: &str) -> (TempDir, PathBuf) {
        let dir = TempDir::canonical("export-snapshot");
        let file = dir.write("deck.html", source);
        (dir, file)
    }

    /// The snapshot of `source` holding the slides `pick` names.
    pub(crate) fn snapshot(source: &str, pick: Pick) -> Snapshot {
        Snapshot::of(Path::new("/talk/deck.html"), source, pick).unwrap()
    }

    fn parsed(source: &str) -> Deck {
        deck::Parsed::of(source).deck(Path::new("/talk/deck.html"))
    }

    /// The slides of `deck` at `indexes`, as the dialog would name them.
    pub(crate) fn chosen(deck: &Deck, indexes: &[usize]) -> Vec<ExportSlide> {
        ExportSlide::those(deck, |index, _| indexes.contains(&index))
    }

    fn hidden(source: &str) -> Vec<bool> {
        html::find_slides(source)
            .iter()
            .map(|s| s.hidden.is_some())
            .collect()
    }

    fn slide(id: &str, body: &str) -> String {
        format!("<section class=\"slide\" id=\"{id}\">{body}</section>")
    }

    fn deck_of(slides: &[String]) -> String {
        format!("<main class=\"deck\">{}</main>", slides.join(""))
    }

    fn abc() -> String {
        deck_of(&[slide("a", "A"), slide("b", "B"), slide("c", "C")])
    }

    #[test]
    fn a_chosen_slide_reads_as_the_frontend_sends_it() {
        let slide: ExportSlide =
            serde_json::from_str(r#"{"id":"intro","index":2,"hash":"abc"}"#).unwrap();
        assert_eq!(
            slide,
            ExportSlide {
                id: "intro".into(),
                index: 2,
                hash: "abc".into()
            }
        );
        assert!(serde_json::from_str::<ExportSlide>(r#"{"id":"intro"}"#).is_err());
        assert!(serde_json::from_str::<ExportSlide>("\"intro\"").is_err());
        let deck = parsed(&abc());
        let b = ExportSlide::of(&deck, 1);
        assert_eq!((b.id.as_str(), b.index), ("b", 1));
        assert_eq!(b.hash, deck.slides[1].hash);
    }

    #[test]
    fn slides_that_did_not_change_are_where_they_were() {
        let deck = parsed(&abc());
        assert_eq!(resolve(&deck, &chosen(&deck, &[0, 2])).unwrap(), [0, 2]);
        // In the deck's order, however the list came, and each once.
        let mut backwards = chosen(&deck, &[0, 2]);
        backwards.reverse();
        backwards.push(backwards[0].clone());
        assert_eq!(resolve(&deck, &backwards).unwrap(), [0, 2]);
        assert_eq!(
            resolve(&deck, &[]).unwrap_err().to_string(),
            "no slides to export"
        );
    }

    #[test]
    fn a_moved_slide_is_found_by_its_markup() {
        let before = parsed(&abc());
        let only_b = chosen(&before, &[1]);
        // A slide goes in at the front, as an agent adds one during a long narration.
        let after = parsed(&deck_of(&[
            slide("n", "New"),
            slide("a", "A"),
            slide("b", "B"),
            slide("c", "C"),
        ]));
        assert_eq!(resolve(&after, &only_b).unwrap(), [2]);
        assert_eq!(
            resolve(&after, &chosen(&before, &[0, 1, 2])).unwrap(),
            [1, 2, 3],
            "the new slide is not in the export"
        );
        // Reordered: each is still itself.
        let shuffled = parsed(&deck_of(&[
            slide("c", "C"),
            slide("a", "A"),
            slide("b", "B"),
        ]));
        assert_eq!(
            resolve(&shuffled, &chosen(&before, &[0, 2])).unwrap(),
            [0, 1]
        );
    }

    #[test]
    fn an_edited_slide_is_found_by_its_id_and_exported_as_it_is_now() {
        let before = parsed(&abc());
        let after = parsed(&deck_of(&[
            slide("n", "New"),
            slide("a", "A"),
            slide("b", "B, reworded"),
            slide("c", "C"),
        ]));
        assert_eq!(resolve(&after, &chosen(&before, &[1])).unwrap(), [2]);
        // Edited where it was, with nothing moved.
        let in_place = parsed(&deck_of(&[
            slide("a", "A"),
            slide("b", "B!"),
            slide("c", "C"),
        ]));
        assert_eq!(resolve(&in_place, &chosen(&before, &[1])).unwrap(), [1]);
    }

    #[test]
    fn a_deleted_slide_fails_the_export_naming_its_number() {
        let before = parsed(&abc());
        let after = parsed(&deck_of(&[slide("a", "A"), slide("c", "C")]));
        let error = resolve(&after, &chosen(&before, &[0, 1])).unwrap_err();
        assert_eq!(
            error.to_string(),
            "slide 2 is no longer in the deck; choose the slides again"
        );
        // The slide now at its place is another one: it is not exported instead.
        assert_eq!(resolve(&after, &chosen(&before, &[2])).unwrap(), [1]);
        let none = parsed("<main class=\"deck\"></main>");
        assert!(resolve(&none, &chosen(&before, &[0])).is_err());
    }

    #[test]
    fn a_slide_without_an_id_is_found_by_its_markup_wherever_it_is() {
        let bare = |body: &str| format!("<section class=\"slide\">{body}</section>");
        let before = parsed(&deck_of(&[slide("a", "A"), bare("Two"), bare("Three")]));
        let third = chosen(&before, &[2]);
        assert_eq!(third[0].id, "#3", "named by its place");
        assert_eq!(resolve(&before, &third).unwrap(), [2]);

        // A slide goes in at the front: `#3` is now the slide that was second.
        let after = parsed(&deck_of(&[
            slide("n", "New"),
            slide("a", "A"),
            bare("Two"),
            bare("Three"),
        ]));
        assert_eq!(after.slides[2].id, "#3");
        assert_eq!(resolve(&after, &third).unwrap(), [3]);

        // Edited as well, nothing says which slide it was: its place is never trusted.
        let edited = parsed(&deck_of(&[
            slide("n", "New"),
            slide("a", "A"),
            bare("Two"),
            bare("Three!"),
        ]));
        let error = resolve(&edited, &third).unwrap_err().to_string();
        assert!(
            error.starts_with("slide 3 is no longer in the deck"),
            "{error}"
        );
        assert!(positional("#3") && positional("#12"));
        assert!(!positional("#") && !positional("#a") && !positional("3") && !positional("a#3"));
    }

    #[test]
    fn slides_that_share_an_id_are_told_apart_by_their_markup() {
        let twins = [slide("twin", "One"), slide("twin", "Two"), slide("z", "Z")];
        let before = parsed(&deck_of(&twins));
        assert_eq!(resolve(&before, &chosen(&before, &[1])).unwrap(), [1]);
        assert_eq!(resolve(&before, &chosen(&before, &[0, 1])).unwrap(), [0, 1]);

        // Moved: the second twin is still the second twin.
        let mut moved = vec![slide("n", "New")];
        moved.extend(twins.iter().cloned());
        let after = parsed(&deck_of(&moved));
        assert_eq!(resolve(&after, &chosen(&before, &[1])).unwrap(), [2]);

        // Edited, its id does not say which of the two it was.
        let edited = parsed(&deck_of(&[
            slide("twin", "One"),
            slide("twin", "Two, reworded"),
            slide("z", "Z"),
        ]));
        let error = resolve(&edited, &chosen(&before, &[1])).unwrap_err();
        assert!(error.to_string().starts_with("slide 2 is no longer"));
    }

    #[test]
    fn slides_that_are_the_same_to_the_letter_are_each_exported_once() {
        let same = [slide("s", "Same"), slide("s", "Same"), slide("z", "Z")];
        let before = parsed(&deck_of(&same));
        assert_eq!(before.slides[0].hash, before.slides[1].hash);
        assert_eq!(resolve(&before, &chosen(&before, &[0, 1])).unwrap(), [0, 1]);
        assert_eq!(resolve(&before, &chosen(&before, &[1])).unwrap(), [1]);

        let mut moved = vec![slide("n", "New")];
        moved.extend(same.iter().cloned());
        let after = parsed(&deck_of(&moved));
        // The first of the two is now where the second was: both are still exported.
        assert_eq!(resolve(&after, &chosen(&before, &[0, 1])).unwrap(), [1, 2]);
        // One of them alone is the nearest to where it was.
        assert_eq!(resolve(&after, &chosen(&before, &[1])).unwrap(), [1]);
        // More chosen than there are left: the export fails rather than holding one twice.
        let one_left = parsed(&deck_of(&[slide("n", "New"), slide("s", "Same")]));
        assert!(resolve(&one_left, &chosen(&before, &[0, 1])).is_err());
    }

    #[test]
    fn without_a_list_a_snapshot_holds_the_shown_slides_or_the_whole_deck() {
        let shown = snapshot(DECK, Pick::Shown);
        assert_eq!(shown.indexes(), [0, 2]);
        assert_eq!(shown.ids(), ["a", "#3"]);
        assert_eq!(shown.len(), 2);
        assert_eq!(shown.page(), DECK, "the deck as it shows itself");
        assert_eq!(shown.deck().title, "Talk");
        assert_eq!(shown.canvas(), html::slide_size(DECK).pixels());

        let whole = snapshot(DECK, Pick::Whole);
        assert_eq!(whole.indexes(), [0, 1, 2, 3]);
        assert_eq!(whole.page(), DECK, "hidden slides stay hidden");
        assert_eq!(Pick::of(None), Pick::Shown);
        assert_eq!(Pick::or_whole(None), Pick::Whole);

        let all_hidden =
            "<main class=\"deck\"><section class=\"slide\" data-hidden id=\"a\"></section></main>";
        let file = Path::new("/talk/deck.html");
        let error = Snapshot::of(file, all_hidden, Pick::Shown).err().unwrap();
        assert_eq!(error.to_string(), "the deck has no shown slides to export");
        assert!(Snapshot::of(file, all_hidden, Pick::Whole).is_ok());
        let none = Snapshot::of(file, DECK, Pick::Listed(&[])).err().unwrap();
        assert_eq!(none.to_string(), "no slides to export");
    }

    #[test]
    fn a_list_shows_exactly_its_slides_in_the_page_with_every_slide_in_place() {
        let deck = parsed(DECK);
        let picked = chosen(&deck, &[1, 3]);
        let listed = snapshot(DECK, Pick::Listed(&picked));
        assert_eq!(listed.indexes(), [1, 3]);
        assert_eq!(listed.ids(), ["b", "d"]);
        let page = listed.page();
        assert_eq!(hidden(&page), [true, false, true, false]);
        assert_eq!(html::find_slides(&page).len(), 4, "none is taken out");
        assert_eq!(listed.source(), DECK, "the deck itself is as it was");
        assert_eq!(Pick::of(Some(&picked)), Pick::Listed(&picked));
        assert_eq!(Pick::or_whole(Some(&picked)), Pick::Listed(&picked));
    }

    #[test]
    fn a_snapshot_is_of_the_file_as_it_was_when_taken() {
        let (_dir, file) = file_of(&abc());
        let before = deck::load(&file).unwrap();
        let only_b = chosen(&before, &[1]);
        let taken = Snapshot::take(&file, Pick::Listed(&only_b)).unwrap();
        assert_eq!(taken.file(), file);
        // The deck changes under the export: a slide goes in at the front.
        let changed = deck_of(&[
            slide("n", "New"),
            slide("a", "A"),
            slide("b", "B"),
            slide("c", "C"),
        ]);
        std::fs::write(&file, &changed).unwrap();
        assert_eq!(taken.ids(), ["b"]);
        assert_eq!(taken.source(), abc());
        assert_eq!(hidden(&taken.page()), [true, false, true]);
        // An export started now finds the slide where it is by then.
        let later = Snapshot::take(&file, Pick::Listed(&only_b)).unwrap();
        assert_eq!(later.indexes(), [2]);
        assert_eq!(later.source(), changed);
    }

    #[test]
    fn notes_and_sections_come_for_the_exported_slides_by_their_place() {
        let shown = snapshot(DECK, Pick::Shown);
        assert_eq!(shown.notes(), HashMap::from([(0, "Say hello".to_string())]));
        assert_eq!(
            shown.sections(),
            [("Intro".to_string(), 0), ("Middle".to_string(), 1)],
            "one with only hidden slides is left out"
        );
        // A hidden slide that is asked for brings its narration, as it has no notes.
        let deck = parsed(DECK);
        let picked = chosen(&deck, &[1, 3]);
        let listed = snapshot(DECK, Pick::Listed(&picked));
        assert_eq!(listed.notes(), HashMap::from([(0, "Spoken".to_string())]));
        assert_eq!(
            listed.sections(),
            [("Intro".to_string(), 0), ("End".to_string(), 1)]
        );
    }

    #[test]
    fn a_listed_hidden_slide_is_exported_showing_and_the_deck_keeps_it_hidden() {
        let (_dir, file) = file_of(DECK);
        let deck = deck::load(&file).unwrap();
        let only_hidden = chosen(&deck, &[1]);
        let taken = Snapshot::take(&file, Pick::Listed(&only_hidden)).unwrap();
        let exported = taken.standalone(true);
        let slides = html::find_slides(&exported);
        assert_eq!(slides.len(), 1);
        assert_eq!(slides[0].id.as_deref(), Some("b"));
        assert!(slides[0].hidden.is_none(), "it shows in the exported file");
        assert!(!exported.contains("data-hidden id=\"b\""));
        assert!(exported.contains("Spoken"), "with its narration");
        assert!(exported.contains("slopslide:runtime-js"));
        let sections: Vec<String> = html::find_sections(&exported)
            .into_iter()
            .map(|s| s.title)
            .collect();
        assert_eq!(sections, ["Intro"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), DECK);
    }

    const MARKED: &str = "<html><body>\n  <main class=\"deck\">\n    <section class=\"slide\" id=\"a\">A<aside class=\"notes\">Note A</aside></section>\n    <section class=\"slide\" id=\"b\">B</section>\n    <section class=\"slide\" id=\"i\">I</section>\n  </main>\n  <!-- slopslide:review (managed by SlopSlide, do not edit) -->\n  <script type=\"application/json\" id=\"slopslide-review\">{\"i\":[{\"tool\":\"pen\",\"color\":\"#ff0000\",\"points\":[[0.1,0.2]]}]}</script>\n  <!-- /slopslide:review -->\n  <!-- slopslide:comments (managed by SlopSlide, do not edit) -->\n  <script type=\"application/json\" id=\"slopslide-comments\">{\"i\":[{\"id\":\"c1\",\"text\":\"Do not show the client\"}],\"b\":[{\"id\":\"c2\",\"text\":\"Check the number\"}]}</script>\n  <!-- /slopslide:comments -->\n</body></html>";

    #[test]
    fn a_listed_export_leaves_the_instructions_for_the_agent_out() {
        let source = html::set_instructions(
            &MARKED.replace("<html><body>", "<html><head><title>T</title></head><body>"),
            Some("Never mention the pricing dispute."),
        );
        let deck = parsed(&source);
        let listed = snapshot(&source, Pick::Listed(&chosen(&deck, &[0, 1, 2]))).standalone(true);
        assert!(!listed.contains("pricing dispute"), "{listed}");
        assert!(!listed.contains(html::INSTRUCTIONS_META));
        assert!(listed.contains("<title>T</title>"));
        // The whole deck is the source as it is, its instructions with it.
        let whole = snapshot(&source, Pick::Whole).standalone(true);
        assert_eq!(
            html::instructions(&whole).as_deref(),
            Some("Never mention the pricing dispute.")
        );
    }

    #[test]
    fn a_listed_export_has_no_comments_or_review_marks() {
        let deck = parsed(MARKED);
        // Only the second slide, without notes: the comment on the last one stays private.
        let only_b = chosen(&deck, &[1]);
        let bare = snapshot(MARKED, Pick::Listed(&only_b)).standalone(false);
        // And with every slide and its notes too: the marks are the author's own.
        let every = chosen(&deck, &[0, 1, 2]);
        let full = snapshot(MARKED, Pick::Listed(&every)).standalone(true);
        for exported in [&bare, &full] {
            // The player's own code names the blocks it would read; none of them is there.
            for private in [
                "Do not show the client",
                "Check the number",
                comments::START,
                comments::END,
                review::START,
                review::END,
                "id=\"slopslide-comments\"",
                "id=\"slopslide-review\"",
                "ff0000",
            ] {
                assert!(!exported.contains(private), "{private} is in {exported}");
            }
            assert!(exported.contains("slopslide:runtime-js"));
        }
        assert!(!bare.contains("Note A") && full.contains("Note A"));
        assert_eq!(html::find_slides(&bare).len(), 1);
        assert_eq!(html::find_slides(&full).len(), 3);
    }

    #[test]
    fn the_whole_deck_is_exported_as_it_is_for_the_agent() {
        // What the agent's tool has always written: the source with the runtime current.
        let whole = snapshot(MARKED, Pick::Whole);
        assert_eq!(whole.standalone_source(true), MARKED);
        assert_eq!(whole.standalone(true), html::ensure_runtime(MARKED));
        let hidden_too = snapshot(DECK, Pick::Whole);
        assert_eq!(hidden_too.standalone_source(true), DECK);
        assert_eq!(
            hidden(&hidden_too.standalone(true)),
            [false, true, false, true]
        );
        assert_eq!(
            hidden_too.standalone_source(false),
            html::without_notes(DECK)
        );
    }

    #[test]
    fn damaged_blocks_of_marks_do_not_leak_either() {
        // A block without its end marker, a second block, and data left without its markers.
        let damaged = "<body><main class=\"deck\"><section class=\"slide\" id=\"a\">A</section></main>\n  <!-- slopslide:comments (managed by SlopSlide, do not edit) -->\n  <script type=\"application/json\" id=\"slopslide-comments\">{\"a\":[{\"text\":\"first secret\"}]}</script>\n  <!-- slopslide:review (managed by SlopSlide, do not edit) -->\n  <script type=\"application/json\" id=\"slopslide-review\">{}</script>\n  <!-- /slopslide:review -->\n  <!-- slopslide:review (managed by SlopSlide, do not edit) -->\n  <script type=\"application/json\" id=\"slopslide-review\">{\"a\":\"second secret\"}</script>\n  <!-- /slopslide:review -->\n  <SCRIPT ID='slopslide-comments'>{\"a\":\"third secret\"}</SCRIPT>\n  <script id=\"mine\">keep()</script>\n</body>";
        let clean = without_marks(damaged);
        assert_eq!(
            clean,
            "<body><main class=\"deck\"><section class=\"slide\" id=\"a\">A</section></main>\n  <script id=\"mine\">keep()</script>\n</body>"
        );
        assert_eq!(without_marks("<p>none</p>"), "<p>none</p>");
        assert_eq!(
            without_marks("<script id=\"slopslide-review\">never closed"),
            ""
        );
    }

    #[test]
    fn a_deck_with_lint_errors_is_exported_all_the_same() {
        let (_dir, file) = file_of(BROKEN);
        let issues = deck::lint(&file, None).unwrap();
        assert!(
            issues
                .iter()
                .any(|i| i.severity == crate::lint::Severity::Error),
            "the fixture has lint errors: {issues:?}"
        );
        let deck = deck::load(&file).unwrap();
        assert_eq!(deck.slides.len(), 6);
        assert_eq!(deck.slides[0].id, "#1");
        assert_eq!(deck.slides[1].id, deck.slides[2].id);
        assert_eq!(deck.slides[3].hash, deck.slides[4].hash);

        // Every slide, as the dialog names them: each is found, none twice.
        let every = chosen(&deck, &[0, 1, 2, 3, 4, 5]);
        let all = Snapshot::take(&file, Pick::Listed(&every)).unwrap();
        assert_eq!(all.indexes(), [0, 1, 2, 3, 4, 5]);
        assert_eq!(hidden(&all.page()), [false; 6]);
        // The second twin, the second of the same two, and the slide without an id.
        let some = chosen(&deck, &[0, 2, 4]);
        let picked = Snapshot::take(&file, Pick::Listed(&some)).unwrap();
        assert_eq!(picked.indexes(), [0, 2, 4]);
        assert_eq!(
            hidden(&picked.page()),
            [false, true, false, true, false, true]
        );
        // Notes go by place, not by an id two slides share or one has not.
        assert_eq!(
            picked.notes(),
            HashMap::from([(0, "First notes".to_string()), (1, "Two".to_string())])
        );

        // HTML: exactly those slides, showing, without the private remark.
        let exported = picked.standalone(true);
        let slides = html::find_slides(&exported);
        assert_eq!(slides.len(), 3);
        assert!(exported.contains("No id") && exported.contains("Twin two"));
        assert!(!exported.contains("Twin one") && !exported.contains("Private remark"));
        assert!(exported.contains("assets/missing.png"), "left as it is");
        let hidden_one = chosen(&deck, &[5]);
        let alone = Snapshot::take(&file, Pick::Listed(&hidden_one)).unwrap();
        let exported = alone.standalone(false);
        assert_eq!(hidden(&exported), [false]);
        assert!(exported.contains("Never closed"));

        // What the agent's tool exports is as it has always been.
        let shown = Snapshot::take(&file, Pick::Shown).unwrap();
        assert_eq!(shown.indexes(), [0, 1, 2, 3, 4]);
        assert_eq!(shown.page(), BROKEN);
        let whole = Snapshot::take(&file, Pick::Whole).unwrap();
        assert_eq!(whole.standalone(true), html::ensure_runtime(BROKEN));
    }

    #[test]
    fn the_served_page_says_each_slides_place_and_no_file_does() {
        // A deck the player displays with a slide the app does not count: the webview's first
        // slide is X, the app's is a.
        let odd = "<main class=\"deck\"><div class=\"slide\" id=\"x\">X</div><section class=\"slide\" id=\"a\">A</section><section class=\"slide\" id=\"b\" data-hidden>B</section></main>";
        for pick in [Pick::Shown, Pick::Whole] {
            let taken = snapshot(odd, pick);
            let served = taken.served_page();
            assert!(
                served.contains("<div class=\"slide\" id=\"x\">"),
                "{served}"
            );
            assert!(
                served.contains("<section data-slopslide-place=\"0\" class=\"slide\" id=\"a\">")
            );
            assert!(served.contains(
                "<section data-slopslide-place=\"1\" class=\"slide\" id=\"b\" data-hidden>"
            ));
            // Neither the page as the tests read it nor an exported file has the places.
            assert_eq!(taken.page(), odd);
            assert!(!taken.standalone(true).contains(html::PLACE_ATTR));
        }
        let deck = parsed(odd);
        let only_b = chosen(&deck, &[1]);
        let listed = snapshot(odd, Pick::Listed(&only_b));
        let served = listed.served_page();
        assert!(
            served.contains(
                "<section data-slopslide-place=\"0\" data-hidden class=\"slide\" id=\"a\">"
            ),
            "{served}"
        );
        assert!(
            served.contains("<section data-slopslide-place=\"1\" class=\"slide\" id=\"b\">"),
            "{served}"
        );
        assert!(!listed.standalone(true).contains(html::PLACE_ATTR));
        // Slides that share an id, or have none, each say a place of their own.
        let broken = snapshot(BROKEN, Pick::Whole).served_page();
        for place in 0..6 {
            assert_eq!(
                broken
                    .matches(&format!("data-slopslide-place=\"{place}\""))
                    .count(),
                1
            );
        }
    }

    #[test]
    fn the_page_is_served_with_the_decks_folder_and_its_workspace() {
        let root = TempDir::canonical("export-snapshot");
        let file = root.write("ws/talk/deck.html", DECK);
        root.write("other/deck.html", DECK);
        let inside = Snapshot::take(&file, Pick::Shown)
            .unwrap()
            .within(Some(&root.join("ws")));
        assert_eq!(inside.roots, [root.join("ws")]);
        // A folder the deck is not in is not served for it.
        let outside = Snapshot::take(&file, Pick::Shown)
            .unwrap()
            .within(Some(&root.join("other")));
        assert!(outside.roots.is_empty());
        assert!(Snapshot::take(&file, Pick::Shown)
            .unwrap()
            .within(None)
            .roots
            .is_empty());
        let served = inside.serve();
        let url = served.url("print");
        assert!(url.contains("/talk/deck.html?print&snapshot="), "{url}");
    }
}
