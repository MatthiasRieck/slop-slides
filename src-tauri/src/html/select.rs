//! The deck with only some of its slides, for an export of those: shown alone in a hidden
//! export window ([`show_only`], which keeps every slide in place), or alone in the file
//! ([`keep_slides`]). Slides are named by their place in the deck, which every slide has, an
//! id or not, and whether or not another slide has the same id.

use std::collections::HashSet;

use super::asides::aside_limit;
use super::attrs::{HIDDEN_ATTR, NARRATION_CLASS, NOTES_CLASS};
use super::batch::apply;
use super::edit::with_indent;
use super::scan::{has_class, tags, Tag, VOID_ELEMENTS};
use super::slide_attrs::{flag_edit, value_edit, Edit};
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

/// The attribute that says a slide's place in the deck (from 0) on the page an export's hidden
/// window loads: see [`with_places`].
pub const PLACE_ATTR: &str = "data-slopslide-place";

/// `html` with each slide saying its place in the deck in [`PLACE_ATTR`], for the page an
/// export's hidden window loads, never for a deck or an exported file. The page's helpers find
/// a slide by it, so the app and the webview mean the same slide whatever each of them takes
/// for a slide in markup the other reads differently, and whether or not it has an id of its
/// own.
pub fn with_places(html: &str) -> String {
    let edits: Vec<Edit> = find_slides(html)
        .iter()
        .enumerate()
        .filter_map(|(index, span)| {
            value_edit(html, span, PLACE_ATTR, None, Some(index.to_string()))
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

/// `html` with every slide shown: none keeps its `data-hidden`.
pub fn show_all(html: &str) -> String {
    let edits: Vec<Edit> = find_slides(html)
        .iter()
        .filter_map(|span| flag_edit(html, span, HIDDEN_ATTR, span.hidden.clone(), false))
        .collect();
    apply(html, edits)
}

/// `html` without the speaker notes and narration scripts of its slides: every element of a
/// slide with the notes or the narration class, whatever its tag (the player shows none of
/// them), with all that is in it.
pub fn without_notes(html: &str) -> String {
    let mut edits: Vec<Edit> = Vec::new();
    for span in find_slides(html) {
        let slide = &html[span.range.clone()];
        let limit = aside_limit(slide);
        let all: Vec<(usize, Tag)> = tags(slide).collect();
        let mut end = 0;
        // How many `<svg>` and `<math>` elements are open: in those, `/>` ends an element.
        let mut foreign = 0_usize;
        // The first tag is the slide's own.
        for (at, (start, tag)) in all.iter().enumerate().skip(1) {
            if tag.is_any(FOREIGN) {
                foreign = match tag.closing {
                    true => foreign.saturating_sub(1),
                    false => foreign + 1,
                };
            }
            let noted =
                !tag.closing && (has_class(tag, NOTES_CLASS) || has_class(tag, NARRATION_CLASS));
            if !noted || *start < end || *start >= limit {
                continue;
            }
            end = match foreign > 0 && slide[..tag.end].ends_with("/>") {
                true => tag.end,
                false => element_end(&all[at..], limit),
            };
            let range = span.range.start + start..span.range.start + end;
            edits.push((with_indent(html, &range), String::new()));
        }
    }
    apply(html, edits)
}

/// The elements whose content is not HTML: there a tag written `<name/>` is a whole element.
const FOREIGN: &[&str] = &["svg", "math"];

/// The start tags that end an open `<p>`, as HTML has it: a paragraph holds none of them.
const ENDS_PARAGRAPH: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "details",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "ul",
];

/// The start tags that end an open element `open` whose end tag HTML lets be left out: None for
/// an element that only its end tag ends.
fn ended_by(open: &Tag) -> Option<&'static [&'static str]> {
    const CLOSERS: &[(&[&str], &[&str])] = &[
        (&["p"], ENDS_PARAGRAPH),
        (&["li"], &["li"]),
        (&["dt", "dd"], &["dt", "dd"]),
        (&["option"], &["option", "optgroup"]),
        (&["tr"], &["tr", "tbody", "tfoot"]),
        (&["td", "th"], &["td", "th", "tr", "tbody", "tfoot"]),
    ];
    CLOSERS
        .iter()
        .find(|(names, _)| open.is_any(names))
        .map(|(_, closers)| *closers)
}

/// Where the element ends that the first of `tags` opens: after its own end tag, or, for an
/// element whose end tag may be left out (a `<p>`, a `<li>`), before the tag that ends it as
/// HTML has it: the next element it cannot hold, or the end tag of what it is in. An element
/// never closed ends at `limit`.
fn element_end(tags: &[(usize, Tag)], limit: usize) -> usize {
    let (_, open) = &tags[0];
    if open.is_any(VOID_ELEMENTS) {
        return open.end;
    }
    let closers = ended_by(open);
    // The elements open inside it.
    let mut inside: Vec<&str> = Vec::new();
    let named = |name: &str, tag: &Tag| tag.raw_name().eq_ignore_ascii_case(name);
    for (start, tag) in &tags[1..] {
        if *start >= limit {
            break;
        }
        if !tag.closing {
            if inside.is_empty() && closers.is_some_and(|closers| tag.is_any(closers)) {
                return *start;
            }
            if !tag.is_any(VOID_ELEMENTS) {
                inside.push(tag.raw_name());
            }
        } else if let Some(at) = inside.iter().rposition(|name| named(name, tag)) {
            inside.truncate(at);
        } else if named(open.raw_name(), tag) {
            return tag.end;
        } else if closers.is_some() {
            // The end tag of what holds it ends it too.
            return *start;
        }
    }
    limit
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
    fn strips_nested_notes_and_notes_that_are_no_aside() {
        let deck = "<main class=\"deck\"><section class=\"slide\" id=\"a\"><h1>A</h1>\
            <aside class=\"notes\">outer <aside>inner</aside> tail</aside>\
            <div class=\"speaker notes\"><div>deep <div>deeper</div></div> more</div>\
            <p class=\"narration\">said</p>\
            <img class=\"notes\" src=\"private.png\"><b>kept</b>\
            <div><span class=\"narration\">wrapped</span></div>\
            <DIV CLASS=\"notes\">upper <div>x</div></DIV></section>\
            <section class=\"slide notes\" id=\"b\"><p>B</p><div class=\"notes\">never closed</section></main>";
        let bare = without_notes(deck);
        assert_eq!(
            bare,
            "<main class=\"deck\"><section class=\"slide\" id=\"a\"><h1>A</h1><b>kept</b><div></div></section><section class=\"slide notes\" id=\"b\"><p>B</p></section></main>"
        );
        for gone in [
            "outer", "inner", "tail", "deep", "more", "said", "private", "wrapped", "upper",
            "never",
        ] {
            assert!(!bare.contains(gone), "{gone} is left in {bare}");
        }
        assert_eq!(ids(&bare), ["a", "b"]);
    }

    #[test]
    fn notes_whose_end_tag_is_left_out_end_where_html_ends_them() {
        let slide = |body: &str| {
            format!(
                "<main class=\"deck\"><section class=\"slide\" id=\"a\">{body}</section></main>"
            )
        };
        for (with_notes, without) in [
            // The next paragraph or heading ends a paragraph; what follows is the slide's.
            (
                "<p class=\"notes\">remember<p>Visible paragraph</p><h1>Title</h1>",
                "<p>Visible paragraph</p><h1>Title</h1>",
            ),
            (
                "<p class=\"notes\">remember <b>this</b><h2>Title</h2>",
                "<h2>Title</h2>",
            ),
            // A list item ends at the next one, or with its list; an inner list is its own.
            (
                "<ul><li class=\"notes\">mine<ul><li>inner</li></ul><li>Shown</ul><p>After</p>",
                "<ul><li>Shown</ul><p>After</p>",
            ),
            (
                "<ul><li>Shown<li class=\"narration\">said</ul><p>After</p>",
                "<ul><li>Shown</ul><p>After</p>",
            ),
            (
                "<table><tr><td class=\"notes\">n<td>Cell<tr><td>Next</table>",
                "<table><tr><td>Cell<tr><td>Next</table>",
            ),
            // In an SVG a tag can be a whole element; the shapes after it stay.
            (
                "<svg><text class=\"narration\"/><rect width=\"1\"/><circle r=\"2\"/></svg><p>After</p>",
                "<svg><rect width=\"1\"/><circle r=\"2\"/></svg><p>After</p>",
            ),
            (
                "<svg><g class=\"notes\"><text>private</text></g><rect/></svg>",
                "<svg><rect/></svg>",
            ),
            // In HTML it is not: a `<div/>` holds what follows, and that goes with it.
            (
                "<h1>T</h1><div class=\"notes\"/>private</div><p>After</p>",
                "<h1>T</h1><p>After</p>",
            ),
        ] {
            assert_eq!(without_notes(&slide(with_notes)), slide(without), "{with_notes}");
        }
    }

    #[test]
    fn every_slide_says_its_place_on_an_exports_page() {
        let placed = with_places(DECK);
        assert!(placed.contains("<section data-slopslide-place=\"0\" class=\"slide\" id=\"a\">"));
        assert!(placed
            .contains("<section data-slopslide-place=\"1\" class=\"slide\" data-hidden id=\"b\">"));
        assert!(placed.contains("<section data-slopslide-place=\"2\" class=\"slide\">C"));
        assert!(placed
            .contains("<section data-slopslide-place=\"3\" class=\"slide\" id=\"d\" data-hidden>"));
        assert_eq!(placed.matches(PLACE_ATTR).count(), 4);
        assert_eq!(ids(&placed), ["a", "b", "", "d"]);
        assert_eq!(hidden(&placed), hidden(DECK));
        // Only what the app takes for a slide has a place: another element with the class,
        // which the player shows as one, has none and so is never taken for one of them.
        let odd = "<main class=\"deck\"><div class=\"slide\" id=\"x\">X</div><section class=\"slide\" id=\"a\">A</section></main>";
        assert_eq!(
            with_places(odd),
            "<main class=\"deck\"><div class=\"slide\" id=\"x\">X</div><section data-slopslide-place=\"0\" class=\"slide\" id=\"a\">A</section></main>"
        );
    }

    #[test]
    fn shows_every_slide() {
        let shown = show_all(DECK);
        assert_eq!(hidden(&shown), [false; 4]);
        assert_eq!(ids(&shown), ["a", "b", "", "d"]);
        assert!(shown.contains("<section class=\"slide\" id=\"b\">B</section>"));
        assert!(shown.contains("<section class=\"slide\" id=\"d\">D</section>"));
        assert_eq!(show_all(&shown), shown);
        assert_eq!(hidden(&show_all(&keep_slides(DECK, &[3]))), [false]);
    }
}
