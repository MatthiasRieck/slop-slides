//! The document's `<style>` elements, and which of them are the deck's own.

use std::ops::Range;

use cssparser::{Parser, ParserInput, Token};

use super::edit::remove;
use super::pasted::{pasted_blocks_outside, styles_place};
use super::runtime::css_block;
use super::scan::{find_ci, parse_tag, RAW_TEXT};
use super::spans::find_slides;

/// One `<style>` element as it is written in the document.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleSpan {
    /// The whole element, from `<style` to the end of its `</style>` (or to the end of the
    /// document, for one never closed).
    pub range: Range<usize>,
    /// The CSS it holds: everything between its tags.
    pub css: Range<usize>,
}

/// Every `<style>` element in the document's markup, in order: one in a comment, a script or
/// another element whose content is text is none. The tag scanner skips styles (their content
/// is no markup), so they are found here.
pub fn style_elements(html: &str) -> Vec<StyleSpan> {
    let mut found = Vec::new();
    let mut i = 0;
    while let Some(at) = html.get(i..).and_then(|rest| rest.find('<')).map(|p| i + p) {
        if html[at..].starts_with("<!--") {
            i = html[at..].find("-->").map_or(html.len(), |e| at + e + 3);
            continue;
        }
        let Some(tag) = parse_tag(html, at) else {
            i = at + 1;
            continue;
        };
        if tag.closing || !tag.is_any(RAW_TEXT) {
            i = tag.end;
            continue;
        }
        let end = tag.end_tag().unwrap_or(html.len());
        if tag.is("style") {
            let close = html[end..].find('>').map_or(html.len(), |e| end + e + 1);
            found.push(StyleSpan {
                range: at..close,
                css: tag.end..end,
            });
        }
        // The end tag is skipped as the tag it is.
        i = end.max(at + 1);
    }
    found
}

/// The deck's own `<style>` elements: those outside every slide, outside the player runtime's
/// block and outside every block of pasted styles (see [`super::pasted_blocks`]). They hold the
/// deck's design: what a slide copied from the deck brings along (see
/// [`crate::pasted_styles::own_styles`]), and what a deck without slides gives up for the
/// styles of the first slides pasted into it (see [`replace_own_styles`]).
pub fn own_style_elements(html: &str) -> Vec<StyleSpan> {
    let slides = find_slides(html);
    let blocks = pasted_blocks_outside(html, &slides);
    let mut apart: Vec<Range<usize>> = slides.into_iter().map(|s| s.range).collect();
    apart.extend(css_block(html));
    apart.extend(blocks.into_iter().map(|block| block.range));
    style_elements(html)
        .into_iter()
        .filter(|style| !apart.iter().any(|range| range.contains(&style.range.start)))
        .collect()
}

/// Whether the `<style>` element `style` of `html` holds CSS for every medium: its `type`, when
/// it has one, is `text/css`, and its `media`, when it has one, is `all`.
fn for_all_media(html: &str, style: &StyleSpan) -> (bool, bool) {
    let Some(tag) = parse_tag(html, style.range.start) else {
        return (true, true);
    };
    let attr = |name: &str| tag.attr(name).map_or("", |attr| attr.value.trim());
    let (kind, media) = (attr("type"), attr("media"));
    (
        kind.is_empty() || kind.eq_ignore_ascii_case("text/css"),
        media.is_empty() || media.eq_ignore_ascii_case("all"),
    )
}

/// `html` with `css` as the deck's own styles: in the first of its own `<style>` elements (see
/// [`own_style_elements`]), the others taken out; a deck with none gets one where a block of
/// pasted styles would go. None when `css` would end the element it is put in (it holds
/// `</style`).
///
/// The styles are to hold for the deck as it is shown: an element that is for some media only
/// (`<style media="print">`) gives its place to a plain `<style>`, one that holds no CSS (a
/// `type` other than `text/css`) is none of the deck's styles and stays as it is, and the
/// `@import` rules of `css` go first (see [`imports_first`]).
pub fn replace_own_styles(html: &str, css: &str) -> Option<String> {
    if find_ci(css, 0, "</style").is_some() {
        return None;
    }
    let css = imports_first(css);
    let mut own = own_style_elements(html);
    own.retain(|style| for_all_media(html, style).0);
    let Some(first) = own.first() else {
        let (at, indent) = styles_place(html);
        let element = if css.starts_with(['\n', '\r']) {
            format!("<style>{css}</style>")
        } else {
            format!("<style>\n{css}\n{indent}</style>")
        };
        return Some(format!("{}\n{indent}{element}{}", &html[..at], &html[at..]));
    };
    let mut out = html.to_string();
    // From the last one back, so the places before it stay.
    for style in own[1..].iter().rev() {
        out = remove(&out, &style.range);
    }
    out.replace_range(first.css.clone(), &css);
    if !for_all_media(html, first).1 {
        out.replace_range(first.range.start..first.css.start, "<style>");
    }
    Some(out)
}

/// The stylesheet `css` with its `@import` rules where a browser takes them: before every
/// other rule. Those that come later (in a deck's second `<style>`, say, once its styles are
/// one stylesheet) are moved up to the first rule that is none, in their order; a stylesheet
/// whose imports all come first is given back as it is. `@charset` and `@layer a, b;` may
/// stand before an import, and stay there.
///
/// Only a rule that ends with its `;` is moved: one the stylesheet leaves open would take
/// what follows it along.
pub fn imports_first(css: &str) -> String {
    // Where the first rule that must come after the imports starts, and the imports after it.
    let mut first_rule = None;
    let mut late: Vec<Range<usize>> = Vec::new();
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
    loop {
        parser.skip_whitespace();
        let start = parser.position().byte_index();
        // The name of an at-rule, in lowercase; None for a rule with a selector.
        let name = match parser.next() {
            Ok(Token::AtKeyword(name)) => Some(name.to_ascii_lowercase()),
            Ok(Token::CurlyBracketBlock) => {
                first_rule.get_or_insert(start);
                continue;
            }
            // What a stylesheet in HTML may be wrapped in is nothing to CSS.
            Ok(Token::CDO | Token::CDC) => continue,
            Ok(_) => None,
            Err(_) => break,
        };
        // A rule runs to its block, an at-rule without one to its `;`. The parser steps over
        // what a block holds by itself, however deep that goes.
        let statement = loop {
            match parser.next() {
                Ok(Token::Semicolon) if name.is_some() => break true,
                Ok(Token::CurlyBracketBlock) | Err(_) => break false,
                Ok(_) => {}
            }
        };
        match (name.as_deref(), statement, first_rule) {
            (Some("import"), true, Some(_)) => late.push(start..parser.position().byte_index()),
            (Some("import" | "charset" | "layer"), true, None) => {}
            _ => {
                first_rule.get_or_insert(start);
            }
        }
    }
    let Some(first) = first_rule.filter(|_| !late.is_empty()) else {
        return css.to_string();
    };
    // Each on a line of its own, indented as the rule they go before.
    let line = css[..first].rfind('\n').map_or(0, |at| at + 1);
    let indent = Some(&css[line..first])
        .filter(|indent| indent.trim().is_empty())
        .unwrap_or("");
    let mut out = String::with_capacity(css.len() + late.len() * (indent.len() + 1));
    out.push_str(&css[..first]);
    for import in &late {
        out.push_str(&css[import.clone()]);
        out.push('\n');
        out.push_str(indent);
    }
    let mut kept = first;
    for import in &late {
        // Without the line it was alone on.
        let before = css[kept..import.start].trim_end_matches([' ', '\t']);
        let alone = before.ends_with('\n') || before.is_empty();
        out.push_str(match alone {
            true => {
                let line = before.strip_suffix('\n').unwrap_or(before);
                line.strip_suffix('\r').unwrap_or(line)
            }
            false => &css[kept..import.start],
        });
        kept = import.end;
    }
    out.push_str(&css[kept..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::fixtures::*;
    use crate::html::*;

    fn css<'a>(html: &'a str, styles: &[StyleSpan]) -> Vec<&'a str> {
        styles.iter().map(|s| &html[s.css.clone()]).collect()
    }

    #[test]
    fn finds_the_style_elements_in_markup() {
        let html = "<head><STYLE media=\"all\">.a { content: \"<style>\" }</Style>\n<!-- <style>.ghost {}</style> -->\n<script>const s = '<style>.fake {}</style>';</script>\n<title><style>.title {}</style></title><style>.b {}</style></head><svg><style>.c {}</style></svg><style>.never { closed";
        let styles = style_elements(html);
        assert_eq!(
            css(html, &styles),
            [
                ".a { content: \"<style>\" }",
                ".b {}",
                ".c {}",
                ".never { closed"
            ]
        );
        assert_eq!(
            &html[styles[0].range.clone()],
            "<STYLE media=\"all\">.a { content: \"<style>\" }</Style>"
        );
        assert_eq!(styles[3].range.end, html.len());
        assert_eq!(style_elements("<p>no styles</p><"), []);
        assert_eq!(style_elements(""), []);
    }

    #[test]
    fn a_decks_own_styles_are_outside_its_slides_the_runtime_and_pasted_blocks() {
        let deck = ensure_runtime(STYLED);
        let deck = insert_pasted_block(&deck, "pasted-3f9a2c", ".pasted-3f9a2c { color: red }")
            .unwrap()
            .replace("</body>", "<style>.late {}</style></body>");
        assert_eq!(style_elements(&deck).len(), 5);
        let own = own_style_elements(&deck);
        assert_eq!(css(&deck, &own), [".x {}", ".late {}"]);
        assert_eq!(own_style_elements(DECK).len(), 1);
        assert_eq!(
            own_style_elements("<section class=\"slide\"><style>.in {}</style></section>"),
            []
        );
    }

    #[test]
    fn replaces_a_decks_own_styles_with_one_stylesheet() {
        let deck =
            ensure_runtime(STYLED).replace("</head>", "  <style>.second {}</style>\n</head>");
        let deck =
            insert_pasted_block(&deck, "pasted-3f9a2c", ".pasted-3f9a2c { color: red }").unwrap();
        let out = replace_own_styles(&deck, "\n    .slide { color: blue }\n  ").unwrap();
        let own = own_style_elements(&out);
        assert_eq!(css(&out, &own), ["\n    .slide { color: blue }\n  "]);
        assert!(!out.contains(".x {}") && !out.contains(".second"));
        // The runtime, the pasted block and the slides (one with a style of its own) stay.
        assert_eq!(style_elements(&out).len(), 4);
        assert_eq!(pasted_blocks(&out).len(), 1);
        assert_eq!(
            out,
            deck.replace(".x {}", "\n    .slide { color: blue }\n  ")
                .replace("  <style>.second {}</style>\n", ""),
            "nothing else changes"
        );
        assert_eq!(replace_own_styles(&out, ".a {}</STYLE><script>"), None);
    }

    #[test]
    fn styles_taken_whole_hold_on_every_medium() {
        // The deck's first own element was for print alone: left as it was, the design put
        // into it would show on paper and nowhere else.
        let deck = "<html><head>\n  <style media=\"print\">.p {}</style>\n  <style type=\"text/x-data\">{ \"a\": 1 }</style>\n  <style id=\"more\">.q {}</style>\n</head><body><main class=\"deck\"></main></body></html>";
        let out = replace_own_styles(deck, ".slide { color: blue }").unwrap();
        // What is no CSS is none of the deck's styles, and stays.
        assert_eq!(
            out,
            "<html><head>\n  <style>.slide { color: blue }</style>\n  <style type=\"text/x-data\">{ \"a\": 1 }</style>\n</head><body><main class=\"deck\"></main></body></html>"
        );
        // An element for every medium keeps its tag as it is written.
        for tag in [
            "<style MEDIA=\" All \" id=\"design\">",
            "<style media>",
            "<STYLE TYPE=\"Text/CSS\" media=\"\">",
        ] {
            let deck = format!("<head>{tag}.p {{}}</style></head>");
            assert_eq!(
                replace_own_styles(&deck, ".q {}").unwrap(),
                format!("<head>{tag}.q {{}}</style></head>")
            );
        }
        for tag in [
            "<style media=\"screen and (min-width: 600px)\">",
            "<style id=\"design\" Media=print>",
        ] {
            let deck = format!("<head>{tag}.p {{}}</style></head>");
            assert_eq!(
                replace_own_styles(&deck, ".q {}").unwrap(),
                "<head><style>.q {}</style></head>"
            );
        }
        // With nothing but what is no CSS, the deck gets an element for its styles.
        let deck =
            "<head>\n  <style type=\"text/x-data\">{}</style>\n</head><main class=\"deck\"></main>";
        assert_eq!(
            replace_own_styles(deck, ".q {}").unwrap(),
            "<head>\n  <style type=\"text/x-data\">{}</style>\n  <style>\n.q {}\n  </style>\n</head><main class=\"deck\"></main>"
        );
    }

    #[test]
    fn imports_go_before_every_other_rule() {
        let cases = [
            // Where they are when nothing is ahead of them but what may be.
            ("@charset \"utf-8\";\n@layer a, b;\n@import url(a.css);\n.x {}", None),
            ("<!-- @import url(a.css); -->\n.x {}", None),
            (".x {}", None),
            ("", None),
            // One after a rule moves up to it, each on a line of its own, in their order.
            (
                "\n    :root { --a: 1; }\n    @import url(\"a.css\");\n    .x {}\n    @IMPORT 'b.css' screen;\n  ",
                Some("\n    @import url(\"a.css\");\n    @IMPORT 'b.css' screen;\n    :root { --a: 1; }\n    .x {}\n  "),
            ),
            (
                "@import url(a.css);\n.x {}\r\n@import url(b.css);",
                Some("@import url(a.css);\n@import url(b.css);\n.x {}"),
            ),
            (
                ".x {} @import url(a.css); .y {}",
                Some("@import url(a.css);\n.x {}  .y {}"),
            ),
            // A block of rules is one too, and so is an at-rule that may not come first.
            (
                "@layer base { .x {} }\n@import url(a.css);",
                Some("@import url(a.css);\n@layer base { .x {} }"),
            ),
            (
                "@font-face { font-family: A; }\n@import url(a.css);",
                Some("@import url(a.css);\n@font-face { font-family: A; }"),
            ),
            // What ends a rule in a string or in brackets ends none.
            (
                ".x::before { content: \"} @import url(no.css);\" }\n@import url(\"a;{.css\") supports(display: grid);",
                Some("@import url(\"a;{.css\") supports(display: grid);\n.x::before { content: \"} @import url(no.css);\" }"),
            ),
            // One inside a block is no import, and one the stylesheet leaves open is not
            // moved to where it would take the rules after it along.
            ("@media print { @import url(a.css); }", None),
            (".x {}\n@import url(a.css)", None),
            (".x {}\n@import url(\"a.css", None),
            (".x {}\n@import url(a.css) { }", None),
        ];
        for (css, expected) in cases {
            assert_eq!(imports_first(css), expected.unwrap_or(css), "{css:?}");
            // Once they are first, they stay.
            let once = imports_first(css);
            assert_eq!(imports_first(&once), once, "{css:?}");
        }
        // However deep a stylesheet is nested, it is read without going deeper itself.
        let deep = format!(".a {{ x: {} }}\n@import url(a.css);", "(".repeat(200_000));
        assert_eq!(imports_first(&deep), deep);
        let deep = format!("{}\n@import url(a.css);", ".a { ".repeat(200_000));
        assert_eq!(imports_first(&deep), deep);

        // A deck that takes styles whole takes them so: its second stylesheet's import is
        // one a browser reads.
        let deck = "<head><style>.old {}</style></head><main class=\"deck\"></main>";
        let styles = ".slide { color: red }\n@import url(\"https://fonts.googleapis.com/css2?family=Inter\");\n.b {}";
        assert_eq!(
            replace_own_styles(deck, styles).unwrap(),
            "<head><style>@import url(\"https://fonts.googleapis.com/css2?family=Inter\");\n.slide { color: red }\n.b {}</style></head><main class=\"deck\"></main>"
        );
    }

    #[test]
    fn a_deck_without_styles_of_its_own_gets_a_style_element() {
        let bare = "<html><head>\n  <title>T</title>\n</head><body><main class=\"deck\"></main></body></html>";
        let out = replace_own_styles(bare, ".slide { color: blue }").unwrap();
        assert_eq!(
            out,
            "<html><head>\n  <title>T</title>\n  <style>\n.slide { color: blue }\n  </style>\n</head><body><main class=\"deck\"></main></body></html>"
        );
        assert_eq!(
            css(&out, &own_style_elements(&out)),
            ["\n.slide { color: blue }\n  "]
        );
        // Before the pasted blocks, which are to win ties with the deck's own styles.
        let pasted = insert_pasted_block(bare, "pasted-3f9a2c", ".pasted-3f9a2c {}").unwrap();
        let out = replace_own_styles(&pasted, "\n    .slide {}\n  ").unwrap();
        assert!(out.find(".slide {}").unwrap() < out.find("slopslide:pasted").unwrap());
        assert_eq!(own_style_elements(&out).len(), 1);
    }
}
