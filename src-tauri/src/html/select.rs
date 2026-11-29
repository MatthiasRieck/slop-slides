//! The deck with only some of its slides, for an export of those: shown alone in a hidden
//! export window ([`show_only`], which keeps every slide in place), or alone in the file
//! ([`keep_slides`]). Slides are named by their place in the deck, which every slide has, an
//! id or not. [`index_list`] writes those places compactly, for the address of an export
//! window (see protocol.rs).

use std::collections::HashSet;

use super::asides::{aside_limit, aside_span};
use super::attrs::{HIDDEN_ATTR, NARRATION_CLASS, NOTES_CLASS};
use super::batch::apply;
use super::edit::with_indent;
use super::scan::{has_class, tags};
use super::slide_attrs::{flag_edit, Edit};
use super::spans::{find_slides, find_spans};

/// `html` with exactly the slides at `indexes` shown: those lose their `data-hidden`, and
/// every other slide gets it. No slide is taken out, so the styles that count slides
/// (`:nth-child`) apply as they do in the deck.
pub fn show_only(html: &str, indexes: &[usize]) -> String {
    let shown: HashSet<usize> = indexes.iter().copied().collect();
    let edits: Vec<Edit> = find_slides(html)
        .iter()
        .enumerate()
        .filter_map(|(index, span)| {
            let hidden = !shown.contains(&index);
            flag_edit(html, span, HIDDEN_ATTR, span.hidden.clone(), hidden)
        })
        .collect();
    apply(html, edits)
}

/// `html` with only the slides at `indexes` left, as they are. A section marker none of whose
/// slides is left goes too.
pub fn keep_slides(html: &str, indexes: &[usize]) -> String {
    let kept: HashSet<usize> = indexes.iter().copied().collect();
    let (slides, sections) = find_spans(html);
    let mut edits: Vec<Edit> = slides
        .iter()
        .enumerate()
        .filter(|(index, _)| !kept.contains(index))
        .map(|(_, span)| (with_indent(html, &span.range), String::new()))
        .collect();
    for (i, section) in sections.iter().enumerate() {
        let end = sections.get(i + 1).map_or(slides.len(), |next| next.before);
        if !(section.before..end).any(|index| kept.contains(&index)) {
            edits.push((with_indent(html, &section.range), String::new()));
        }
    }
    apply(html, edits)
}

/// `html` without the speaker notes and narration scripts of its slides.
pub fn without_notes(html: &str) -> String {
    let mut edits: Vec<Edit> = Vec::new();
    for span in find_slides(html) {
        let slide = &html[span.range.clone()];
        let limit = aside_limit(slide);
        let mut end = 0;
        for (start, tag) in tags(slide) {
            let aside = !tag.closing
                && tag.is("aside")
                && (has_class(&tag, NOTES_CLASS) || has_class(&tag, NARRATION_CLASS));
            if !aside || start < end || start >= limit {
                continue;
            }
            let found = aside_span(slide, start, &tag, limit).range;
            end = found.end;
            let range = span.range.start + found.start..span.range.start + found.end;
            edits.push((with_indent(html, &range), String::new()));
        }
    }
    apply(html, edits)
}

/// `indexes` (ascending) as text, runs of them as `first-last`: `0-3,7,9-10`.
pub fn index_list(indexes: &[usize]) -> String {
    let mut out = String::new();
    let mut at = 0;
    while at < indexes.len() {
        let first = indexes[at];
        let mut last = first;
        while indexes.get(at + 1) == Some(&(last + 1)) {
            last += 1;
            at += 1;
        }
        if !out.is_empty() {
            out.push(',');
        }
        out.push_str(&match last == first {
            true => first.to_string(),
            false => format!("{first}-{last}"),
        });
        at += 1;
    }
    out
}

/// The most indexes a list may name: more slides than any deck has, and few enough that a
/// made-up list cannot ask for much.
const MAX_INDEXES: usize = 100_000;

/// The indexes [`index_list`] wrote as `text`; None for anything else.
pub fn parse_index_list(text: &str) -> Option<Vec<usize>> {
    let mut indexes = Vec::new();
    for part in text.split(',').filter(|part| !part.is_empty()) {
        let (first, last) = match part.split_once('-') {
            Some((first, last)) => (first.parse().ok()?, last.parse().ok()?),
            None => {
                let index: usize = part.parse().ok()?;
                (index, index)
            }
        };
        if last < first || last - first >= MAX_INDEXES - indexes.len() {
            return None;
        }
        indexes.extend(first..=last);
    }
    Some(indexes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::fixtures::ids;

    const DECK: &str = "<html><body><main class=\"deck\">\n  <div class=\"deck-section\" data-title=\"Intro\"></div>\n  <section class=\"slide\" id=\"a\">A\n    <aside class=\"notes\">Say hello</aside>\n  </section>\n  <section class=\"slide\" data-hidden id=\"b\">B</section>\n  <div class=\"deck-section\" data-title=\"Middle\"></div>\n  <section class=\"slide\">C\n    <aside class=\"narration\">Third &amp; last</aside>\n    <aside class=\"notes\">Do not forget</aside>\n  </section>\n  <div class=\"deck-section\" data-title=\"End\"></div>\n  <section class=\"slide\" id=\"d\" data-hidden>D</section>\n</main></body></html>";

    fn hidden(html: &str) -> Vec<bool> {
        find_slides(html)
            .iter()
            .map(|s| s.hidden.is_some())
            .collect()
    }

    #[test]
    fn shows_exactly_the_listed_slides_and_keeps_the_others_in_place() {
        let shown = show_only(DECK, &[1, 2]);
        assert_eq!(hidden(&shown), [true, false, false, true]);
        assert_eq!(ids(&shown), ["a", "b", "", "d"]);
        assert!(shown.contains("<section data-hidden class=\"slide\" id=\"a\">"));
        assert!(shown.contains("<section class=\"slide\" id=\"b\">B</section>"));
        assert!(shown.contains("<section class=\"slide\" id=\"d\" data-hidden>"));
        assert_eq!(hidden(&show_only(DECK, &[])), [true; 4]);
        assert_eq!(
            hidden(&show_only(DECK, &[3, 0, 9])),
            [false, true, true, false]
        );
        // As the deck shows them already: nothing changes.
        assert_eq!(show_only(DECK, &[0, 2]), DECK);
    }

    #[test]
    fn keeps_only_the_listed_slides_as_they_are() {
        let kept = keep_slides(DECK, &[1, 2]);
        assert_eq!(ids(&kept), ["b", ""]);
        assert_eq!(hidden(&kept), [true, false], "hidden stays hidden");
        assert_eq!(
            kept,
            "<html><body><main class=\"deck\">\n  <div class=\"deck-section\" data-title=\"Intro\"></div>\n  <section class=\"slide\" data-hidden id=\"b\">B</section>\n  <div class=\"deck-section\" data-title=\"Middle\"></div>\n  <section class=\"slide\">C\n    <aside class=\"narration\">Third &amp; last</aside>\n    <aside class=\"notes\">Do not forget</aside>\n  </section>\n</main></body></html>"
        );
        assert_eq!(keep_slides(DECK, &[0, 1, 2, 3]), DECK);
    }

    #[test]
    fn a_section_with_no_slide_left_goes_with_its_slides() {
        let kept = keep_slides(DECK, &[3]);
        assert_eq!(ids(&kept), ["d"]);
        let sections: Vec<String> = find_spans(&kept).1.into_iter().map(|s| s.title).collect();
        assert_eq!(sections, ["End"]);
        assert!(!kept.contains("Intro") && !kept.contains("Middle"));
        let none = keep_slides(DECK, &[]);
        assert_eq!(
            none,
            "<html><body><main class=\"deck\">\n</main></body></html>"
        );
    }

    #[test]
    fn slides_before_the_first_section_do_not_keep_a_later_one() {
        let deck = "<main class=\"deck\">\n  <section class=\"slide\" id=\"a\">A</section>\n  <div class=\"deck-section\" data-title=\"Two\"></div>\n  <section class=\"slide\" id=\"b\">B</section>\n</main>";
        assert_eq!(
            keep_slides(deck, &[0]),
            "<main class=\"deck\">\n  <section class=\"slide\" id=\"a\">A</section>\n</main>"
        );
    }

    #[test]
    fn strips_notes_and_narration_and_nothing_else() {
        let bare = without_notes(DECK);
        assert!(!bare.contains("<aside"), "{bare}");
        assert!(!bare.contains("Say hello") && !bare.contains("Third"));
        assert!(bare.contains("<section class=\"slide\" id=\"a\">A\n  </section>"));
        assert!(bare.contains("<section class=\"slide\">C\n  </section>"));
        assert_eq!(ids(&bare), ["a", "b", "", "d"]);
        assert_eq!(find_spans(&bare).1.len(), 3);

        let other = "<main class=\"deck\"><section class=\"slide\" id=\"a\"><aside class=\"callout\">Stays</aside><aside class=\"notes\">open</section><aside class=\"notes\">outside a slide</aside></main>";
        assert_eq!(
            without_notes(other),
            "<main class=\"deck\"><section class=\"slide\" id=\"a\"><aside class=\"callout\">Stays</aside></section><aside class=\"notes\">outside a slide</aside></main>"
        );
        assert_eq!(without_notes("<p>no deck</p>"), "<p>no deck</p>");
    }

    #[test]
    fn writes_and_reads_indexes_compactly() {
        assert_eq!(index_list(&[0, 1, 2, 3, 7, 9, 10]), "0-3,7,9-10");
        assert_eq!(index_list(&[5]), "5");
        assert_eq!(index_list(&[]), "");
        for indexes in [vec![], vec![0], vec![0, 1, 2, 3, 7, 9, 10], vec![4, 6, 8]] {
            assert_eq!(parse_index_list(&index_list(&indexes)), Some(indexes));
        }
        let every_other: Vec<usize> = (0..1000).step_by(2).collect();
        assert!(
            index_list(&every_other).len() < 2000,
            "short enough for a URL"
        );
        let all: Vec<usize> = (0..1000).collect();
        assert_eq!(index_list(&all), "0-999");
    }

    #[test]
    fn refuses_index_lists_it_did_not_write() {
        for bad in ["a", "1-", "-1", "3-1", "1,x", "0-99999999999", "1.5"] {
            assert_eq!(parse_index_list(bad), None, "{bad}");
        }
        assert_eq!(parse_index_list("0-200000"), None, "too many");
    }
}
