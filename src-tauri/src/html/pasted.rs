//! Blocks of pasted styles: the styles slides pasted from another deck brought along, each
//! source deck's in a `<style>` of its own at the end of `<head>`, after the deck's own styles
//! and the player runtime's, so that its rules win ties with theirs:
//!
//! ```html
//! <!-- slopslide:pasted pasted-3f9a2c -->
//! <style>
//! …the other deck's rules, scoped to the class `pasted-3f9a2c`…
//! </style>
//! <!-- /slopslide:pasted pasted-3f9a2c -->
//! ```
//!
//! The slides the block styles carry its class on their `<section>`. What is in a block, and
//! how slides are fitted to it, is in [`crate::pasted_styles`]; this is where the blocks and
//! the classes are in a document.

use std::collections::BTreeSet;
use std::ops::Range;

use super::edit::remove;
use super::scan::{find_ci, parse_tag, tags, Attr, Tag, RAW_TEXT};
use super::spans::{find_slides, SlideSpan};

/// What the class of a block of pasted styles starts with; six hex digits follow.
pub const PASTED_PREFIX: &str = "pasted-";

/// How many hex digits name a block (see [`crate::pasted_styles::hash`]).
pub const PASTED_HASH_LEN: usize = 6;

/// What the comments around a block name it by. No block holds it in its CSS.
const MARK: &str = "slopslide:pasted";
const START: &str = "<!-- slopslide:pasted ";
const END: &str = "<!-- /slopslide:pasted ";
const COMMENT_END: &str = " -->";

/// Whether `class` names a block of pasted styles: `pasted-` and six lowercase hex digits.
/// Any other class starting `pasted-` is the deck author's own.
pub fn is_pasted_class(class: &str) -> bool {
    class.strip_prefix(PASTED_PREFIX).is_some_and(|hash| {
        hash.len() == PASTED_HASH_LEN
            && hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// The class of the block of pasted styles `tag` is styled by, when it carries one.
pub(crate) fn pasted_class_of<'a>(tag: &Tag<'a>) -> Option<&'a str> {
    tag.attr("class")?
        .value
        .split_ascii_whitespace()
        .find(|class| is_pasted_class(class))
}

/// The class of the block of pasted styles a slide is styled by, given the slide's markup
/// (its `<section>` first); None for a slide that is styled by the deck alone.
pub fn pasted_class(slide: &str) -> Option<String> {
    let tag = parse_tag(slide, slide.find('<')?)?;
    pasted_class_of(&tag).map(str::to_string)
}

/// The classes of pasted styles the slides of `html` carry.
pub fn pasted_classes(html: &str) -> BTreeSet<String> {
    find_slides(html)
        .iter()
        .filter_map(|slide| pasted_class_of(&parse_tag(html, slide.range.start)?))
        .map(str::to_string)
        .collect()
}

/// One block of pasted styles as it is written in the document.
#[derive(Debug, Clone, PartialEq)]
pub struct PastedBlock {
    /// The class its rules are scoped to, and the slides it styles carry: `pasted-3f9a2c`.
    pub class: String,
    /// The whole block, from its start comment to the end of its end comment.
    pub range: Range<usize>,
    /// The CSS it holds: everything between the tags of its `<style>`.
    pub css: Range<usize>,
}

/// The blocks of pasted styles in `html`, in order.
///
/// A block is known by its whole shape, in the document's markup: its start comment, outside
/// every slide, comment and element whose content is text; white space; one `<style>` element;
/// white space; the end comment of the same class. Anything else is no block, however much it
/// looks the part: a comment that only names one (in a CSS string, in a slide), a start
/// comment whose end comment is further on, a class that is none. So what a block spans is
/// never more than its two comments and the styles between them, and removing one (see
/// [`prune_pasted_blocks`]) takes nothing else along.
pub fn pasted_blocks(html: &str) -> Vec<PastedBlock> {
    let shaped = shaped_blocks(html);
    if shaped.is_empty() {
        return shaped;
    }
    outside_slides(shaped, &find_slides(html))
}

/// [`pasted_blocks`] of a document whose `slides` are found already (see [`find_slides`]).
pub fn pasted_blocks_outside(html: &str, slides: &[SlideSpan]) -> Vec<PastedBlock> {
    outside_slides(shaped_blocks(html), slides)
}

/// Those of `blocks` that start in none of `slides`, which are in document order and apart.
fn outside_slides(mut blocks: Vec<PastedBlock>, slides: &[SlideSpan]) -> Vec<PastedBlock> {
    blocks.retain(|block| {
        let at = block.range.start;
        let before = slides.partition_point(|slide| slide.range.start <= at);
        !slides[..before]
            .last()
            .is_some_and(|slide| slide.range.contains(&at))
    });
    blocks
}

/// What has the shape of a block of pasted styles in the markup of `html` (see
/// [`pasted_blocks`]), in or outside a slide. One pass: a comment that starts no block is
/// passed by, and what follows it is read as the markup it is.
fn shaped_blocks(html: &str) -> Vec<PastedBlock> {
    let mut found = Vec::new();
    let mut i = 0;
    while let Some(at) = html.get(i..).and_then(|rest| rest.find('<')).map(|p| i + p) {
        if html[at..].starts_with("<!--") {
            // Past the comment, or past the whole block it starts.
            let comment_end = html[at..].find("-->").map_or(html.len(), |e| at + e + 3);
            i = match block_at(html, at) {
                Some(block) => {
                    let end = block.range.end;
                    found.push(block);
                    end
                }
                None => comment_end,
            };
            continue;
        }
        let Some(tag) = parse_tag(html, at) else {
            i = at + 1;
            continue;
        };
        i = match !tag.closing && tag.is_any(RAW_TEXT) {
            // What a script or a style holds is text: a comment in it is none.
            true => tag.end_tag().unwrap_or(html.len()).max(at + 1),
            false => tag.end,
        };
    }
    found
}

/// The block of pasted styles that starts with the comment at `at`, when what follows the
/// comment is the rest of one (see [`pasted_blocks`]).
fn block_at(html: &str, at: usize) -> Option<PastedBlock> {
    let rest = html[at..].strip_prefix(START)?;
    let class = rest.get(..PASTED_PREFIX.len() + PASTED_HASH_LEN)?;
    let rest = rest[class.len()..].strip_prefix(COMMENT_END)?;
    if !is_pasted_class(class) {
        return None;
    }
    let style_at = html.len() - rest.trim_start_matches(is_space).len();
    let style = Some(style_at)
        .filter(|&at| html[at..].starts_with('<'))
        .and_then(|at| parse_tag(html, at))
        .filter(|tag| !tag.closing && tag.is("style"))?;
    let css = style.end..style.end_tag()?;
    let closed = css.end + html[css.end..].find('>')? + 1;
    let rest = html[closed..].trim_start_matches(is_space);
    let end_at = html.len() - rest.len();
    let rest = rest.strip_prefix(END)?.strip_prefix(class)?;
    rest.starts_with(COMMENT_END).then(|| PastedBlock {
        class: class.to_string(),
        range: at..end_at + END.len() + class.len() + COMMENT_END.len(),
        css,
    })
}

/// White space as HTML has it between the parts of a block.
fn is_space(c: char) -> bool {
    c.is_ascii_whitespace()
}

/// The block of pasted styles for `class` in `html`, when it has one.
pub fn pasted_block(html: &str, class: &str) -> Option<PastedBlock> {
    pasted_blocks(html)
        .into_iter()
        .find(|block| block.class == class)
}

/// Where the app puts styles into a document, and the indent it gives them: before `</head>`,
/// after the white space that ends the line before it. A document without a head takes them
/// before its `<body>`, else before its `<main>`, else before its first slide (styles work
/// anywhere, and must come before the player script at the end), else at its end.
///
/// The tags are those of the document's markup (see [`tags`]): `</head>` written in a
/// comment or in a stylesheet is text, and `</header>` is another tag. One inside a slide is
/// that slide's, where a block would be none: the place is before the first slide then.
fn head_end(html: &str) -> usize {
    let (mut head, mut body, mut main) = (None, None, None);
    for (at, tag) in tags(html) {
        match tag.closing {
            true if tag.is("head") => {
                head = Some(at);
                break;
            }
            false if body.is_none() && tag.is("body") => body = Some(at),
            false if main.is_none() && tag.is("main") => main = Some(at),
            _ => {}
        }
    }
    let slides = find_slides(html);
    let first_slide = slides.first().map(|slide| slide.range.start);
    let before = head
        .or(body)
        .or(main)
        .map(|at| at.min(first_slide.unwrap_or(at)))
        .or(first_slide)
        .unwrap_or(html.len());
    html[..before].trim_end().len()
}

/// The indent of what the app writes into `<head>`.
const INDENT: &str = "  ";

/// Where a `<style>` holding the deck's own styles goes when it has none (see
/// [`super::replace_own_styles`]), and its indent: before the first block of pasted styles,
/// which are to come after the deck's own, else where such a block would go.
pub(super) fn styles_place(html: &str) -> (usize, &'static str) {
    let at = pasted_blocks(html).first().map_or_else(
        || head_end(html),
        |b| html[..b.range.start].trim_end().len(),
    );
    (at, INDENT)
}

/// `html` with a block of pasted styles for `class` holding `css`, put in as the last thing
/// in `<head>`: after the deck's own styles, the player runtime's and the blocks already
/// there. A document without `</head>` takes it before its body (see [`head_end`]).
///
/// None when nothing may be written: `class` names no block (see [`is_pasted_class`]), `css`
/// would end the `<style>` it is put in (it holds `</style`, in whatever case) or names a
/// block's comments (`slopslide:pasted`), `html` has a block for `class` already, or what
/// would be written is no block where it would go (in a comment or a script the document
/// never closes). A clipboard may hold anything, so ask before changing the slides that are
/// to be styled by the block.
pub fn insert_pasted_block(html: &str, class: &str, css: &str) -> Option<String> {
    if !is_pasted_class(class)
        || find_ci(css, 0, "</style").is_some()
        || find_ci(css, 0, MARK).is_some()
        || pasted_block(html, class).is_some()
    {
        return None;
    }
    // The CSS on lines of its own, however it came: a block copied on from another deck is
    // what was between its `<style>` tags there.
    let css = css.trim_end().trim_start_matches(['\n', '\r']);
    let at = head_end(html);
    let out = format!(
        "{}\n{INDENT}{START}{class}{COMMENT_END}\n{INDENT}<style>\n{css}\n{INDENT}</style>\n{INDENT}{END}{class}{COMMENT_END}{}",
        &html[..at],
        &html[at..]
    );
    pasted_block(&out, class).is_some().then_some(out)
}

/// `html` without its block of pasted styles for `class`, and without the white space before
/// it: as it was before [`insert_pasted_block`] put the block in. The app removes the blocks
/// no slide needs (see [`prune_pasted_blocks`]); this is the removal of one, which tests hold
/// that against.
#[cfg(test)]
pub fn remove_pasted_block(html: &str, class: &str) -> String {
    match pasted_block(html, class) {
        Some(block) => remove(html, &block.range),
        None => html.to_string(),
    }
}

/// `html` without the blocks of pasted styles whose class none of its slides carries any
/// more: what removing slides, or giving them the deck's own style, leaves behind.
pub fn prune_pasted_blocks(html: &str) -> String {
    let carried = pasted_classes(html);
    let mut out = html.to_string();
    // From the last one back, so the places before it stay.
    for block in pasted_blocks(html).iter().rev() {
        if !carried.contains(&block.class) {
            out = remove(&out, &block.range);
        }
    }
    out
}

/// `markup` with other values for its attributes: `edit` is asked about every attribute that
/// has a value, of every element in turn (the first is element 0), and gives the new value or
/// None to leave it. A value written without quotes gets them when the new one needs them.
pub(crate) fn rewrite_attrs(
    markup: &str,
    mut edit: impl FnMut(usize, &Attr) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(markup.len() + 64);
    // Where what is not yet copied starts.
    let mut kept = 0;
    let elements = tags(markup).filter(|(_, tag)| !tag.closing);
    for (index, (_, tag)) in elements.enumerate() {
        for attr in tag.attrs() {
            if attr.range.len() == attr.raw_name().len() {
                continue;
            }
            let Some(value) = edit(index, &attr).filter(|value| value != attr.value) else {
                continue;
            };
            out.push_str(&markup[kept..attr.value_range.start]);
            let quoted = attr.range.end > attr.value_range.end;
            let bare = !value.is_empty()
                && !value.contains(|c: char| c.is_ascii_whitespace() || "\"'=<>`".contains(c));
            if quoted || bare {
                out.push_str(&value);
            } else {
                let quote = if value.contains('"') { '\'' } else { '"' };
                out.push(quote);
                out.push_str(&value);
                out.push(quote);
            }
            kept = attr.value_range.end;
        }
    }
    out.push_str(&markup[kept..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::fixtures::*;
    use crate::html::*;

    const CLASS: &str = "pasted-3f9a2c";
    const OTHER: &str = "pasted-00ff7a";

    #[test]
    fn a_pasted_class_is_the_prefix_and_six_lowercase_hex_digits() {
        for class in [CLASS, OTHER, "pasted-000000", "pasted-abcdef"] {
            assert!(is_pasted_class(class), "{class}");
        }
        for class in [
            "pasted-",
            "pasted-3f9a2",
            "pasted-3f9a2c0",
            "pasted-3F9A2C",
            "pasted-note",
            "pasted-3f9a2g",
            "pasted",
            "unpasted-3f9a2c",
            " pasted-3f9a2c",
            "",
        ] {
            assert!(!is_pasted_class(class), "{class}");
        }
    }

    #[test]
    fn reads_the_pasted_class_a_slide_carries() {
        for (slide, class) in [
            (
                r#"<section class="slide pasted-3f9a2c" id="a"></section>"#,
                Some(CLASS),
            ),
            (
                "<section id=a class='pasted-3f9a2c slide'></section>",
                Some(CLASS),
            ),
            ("<section class=pasted-3f9a2c></section>", Some(CLASS)),
            (
                "\n  <SECTION CLASS=\"slide  hero\tpasted-00ff7a pasted-3f9a2c\">",
                Some(OTHER),
            ),
            (
                r#"<section class="slide pasted-note" id="a"></section>"#,
                None,
            ),
            (
                r#"<section class="slide" id="a"><div class="pasted-3f9a2c"></div></section>"#,
                None,
            ),
            (
                r#"<section data-x="pasted-3f9a2c" class="slide"></section>"#,
                None,
            ),
            ("<section></section>", None),
            ("no markup", None),
            ("", None),
        ] {
            assert_eq!(pasted_class(slide).as_deref(), class, "{slide}");
        }
        let deck = DECK
            .replace(
                "class=\"slide intro\"",
                "class=\"slide intro pasted-3f9a2c\"",
            )
            .replace(
                "class='slide' id=plan",
                "class='slide pasted-00ff7a' id=plan",
            )
            .replace("id=\"ghost\"", "id=\"ghost\" class=\"slide pasted-111111\"");
        assert_eq!(
            pasted_classes(&deck).into_iter().collect::<Vec<_>>(),
            [OTHER, CLASS],
            "of the slides alone, each once"
        );
        assert!(pasted_classes(DECK).is_empty());
    }

    #[test]
    fn a_block_goes_last_in_head_and_comes_out_as_it_went_in() {
        let deck = ensure_runtime(STYLED);
        let css = "    .slide.pasted-3f9a2c { color: red; }\n    .pasted-3f9a2c h1 { margin: 0; }";
        let with = insert_pasted_block(&deck, CLASS, css).unwrap();
        let block = format!(
            "\n  <!-- slopslide:pasted {CLASS} -->\n  <style>\n{css}\n  </style>\n  <!-- /slopslide:pasted {CLASS} -->\n</head>"
        );
        assert_eq!(with, deck.replace("\n</head>", &block));
        // After the deck's own styles and the runtime's, so its rules win ties with theirs.
        let at = with.find(START).unwrap();
        assert!(
            at > with.find(".x {}").unwrap() && at > with.find("/slopslide:runtime-css").unwrap()
        );
        assert!(at < with.find("<body").unwrap());

        let blocks = pasted_blocks(&with);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].class, CLASS);
        assert_eq!(&with[blocks[0].css.clone()], format!("\n{css}\n  "));
        assert!(with[blocks[0].range.clone()].starts_with(START));
        assert!(with[blocks[0].range.clone()].ends_with("-->"));
        assert_eq!(pasted_block(&with, CLASS), Some(blocks[0].clone()));
        assert_eq!(pasted_block(&with, OTHER), None);
        assert_eq!(find_slides(&with).len(), 2, "the slides stay");
        assert_eq!(with, ensure_runtime(&with), "the runtime stays where it is");

        assert_eq!(remove_pasted_block(&with, CLASS), deck);
        assert_eq!(remove_pasted_block(&with, OTHER), with);
        assert_eq!(remove_pasted_block(&deck, CLASS), deck);
    }

    #[test]
    fn blocks_come_one_after_the_other_and_each_comes_out_alone() {
        let first = insert_pasted_block(STYLED, CLASS, ".a {}").unwrap();
        let both = insert_pasted_block(&first, OTHER, ".b {}").unwrap();
        let classes: Vec<_> = pasted_blocks(&both).into_iter().map(|b| b.class).collect();
        assert_eq!(classes, [CLASS, OTHER]);
        assert_eq!(remove_pasted_block(&both, OTHER), first);
        assert_eq!(
            remove_pasted_block(&both, CLASS),
            insert_pasted_block(STYLED, OTHER, ".b {}").unwrap()
        );
        // One block for a class: a second paste from the same deck finds its styles there.
        assert_eq!(insert_pasted_block(&both, CLASS, ".c {}"), None);
    }

    #[test]
    fn a_block_copied_on_from_another_deck_keeps_its_css() {
        let with = insert_pasted_block(STYLED, CLASS, "    .a {}\n    .b {}").unwrap();
        let css = with[pasted_block(&with, CLASS).unwrap().css].to_string();
        assert_eq!(css, "\n    .a {}\n    .b {}\n  ");
        let again = insert_pasted_block(STYLED, CLASS, &css).unwrap();
        assert_eq!(again, with);
        let crlf = insert_pasted_block(STYLED, CLASS, "\r\n    .a {}\n    .b {}\r\n  ").unwrap();
        assert_eq!(crlf, with);
    }

    #[test]
    fn nothing_is_written_that_would_break_out_of_the_block() {
        for css in [
            ".a {} </style><script>alert(1)</script>",
            ".a {} </STYLE >",
            "</Style",
        ] {
            assert_eq!(insert_pasted_block(STYLED, CLASS, css), None, "{css}");
        }
        for class in [
            "pasted-3f9a2c --><script>alert(1)</script>",
            "pasted-note",
            "slide",
            "",
        ] {
            assert_eq!(insert_pasted_block(STYLED, class, ".a {}"), None, "{class}");
        }
        // A comment start or an end comment in the CSS is text of the style, as in a browser.
        let odd =
            insert_pasted_block(STYLED, CLASS, ".a::before { content: \"<!-- x -->\" }").unwrap();
        assert_eq!(pasted_blocks(&odd).len(), 1);
        assert_eq!(remove_pasted_block(&odd, CLASS), STYLED);
        // But none that names a block: no CSS has a use for the mark of a block's comments.
        for css in [
            ".a::before { content: \"<!-- /slopslide:pasted pasted-3f9a2c -->\" }",
            ".a::before { content: \"<!-- slopslide:pasted pasted-00ff7a -->\" }",
            "/* SlopSlide:Pasted */ .a {}",
        ] {
            assert_eq!(insert_pasted_block(STYLED, CLASS, css), None, "{css}");
        }
        // Nor is anything written where it would be no block: here the head never ends, in a
        // comment nobody closed.
        let open = "<html><head><title>T</title><!-- never closed";
        assert_eq!(insert_pasted_block(open, CLASS, ".a {}"), None);
    }

    /// The comments of a block of pasted styles for `class`.
    fn marks(class: &str) -> (String, String) {
        (
            format!("<!-- slopslide:pasted {class} -->"),
            format!("<!-- /slopslide:pasted {class} -->"),
        )
    }

    #[test]
    fn only_what_has_the_whole_shape_of_a_block_is_one() {
        let (start, end) = marks(CLASS);
        let (other_start, other_end) = marks(OTHER);
        let slide = |id: &str, inner: &str| {
            format!("<section class=\"slide {CLASS}\" id=\"{id}\">{inner}</section>")
        };
        let deck = |head: &str, slides: &str, tail: &str| {
            format!("<!DOCTYPE html><html><head>\n  <title>T</title>\n{head}</head><body>\n  <main class=\"deck\">\n{slides}  </main>\n{tail}</body></html>")
        };
        let own = "  <style>.x {}</style>\n";
        let cases = [
            // The comments in strings of the deck's own CSS: text of the stylesheet.
            deck(
                &format!("  <style>.a::before {{ content: \"{start}\"; }} .b {{}} .c::after {{ content: \"{end}\"; }}</style>\n"),
                &slide("a", "A"),
                "",
            ),
            // A start comment in the head, its end comment in a slide: a whole deck between.
            deck(
                &format!("{own}  {start}\n  <style>.y {{}}</style>\n"),
                &format!("{}{}", slide("a", "A"), slide("b", &end)),
                "",
            ),
            // The same with the end comment after the slides.
            deck(
                &format!("{own}  {start}\n"),
                &format!("{}<style>.y {{}}</style>", slide("a", "A")),
                &format!("{end}\n"),
            ),
            // From one slide to the next.
            deck(
                own,
                &format!(
                    "{}{}",
                    slide("a", &format!("{start}<style>.y {{}}</style>")),
                    slide("b", &end)
                ),
                "",
            ),
            // A whole block, but in a slide: that is the slide's content.
            deck(
                own,
                &slide("a", &format!("{start}\n<style>.y {{}}</style>\n{end}")),
                "",
            ),
            // In a comment, and in a script.
            deck(
                &format!("{own}  <!-- was: {start}<style>.y {{}}</style>{end} -->\n  <script>const block = '{start}<style>.y {{}}</style>{end}';</script>\n"),
                &slide("a", "A"),
                "",
            ),
            // Something between its parts, two styles, or none.
            deck(
                &format!("{own}  {start}\n  <meta name=\"x\">\n  <style>.y {{}}</style>\n  {end}\n"),
                &slide("a", "A"),
                "",
            ),
            deck(
                &format!("{own}  {start}<style>.y {{}}</style> and <style>.z {{}}</style>{end}\n"),
                &slide("a", "A"),
                "",
            ),
            deck(
                &format!("{own}  {start}<style>.y {{}}</style><style>.z {{}}</style>{end}\n"),
                &slide("a", "A"),
                "",
            ),
            deck(&format!("{own}  {start}\n  {end}\n"), &slide("a", "A"), ""),
            // The end comment of another block, or the comments of one inside another's.
            deck(
                &format!("{own}  {start}<style>.y {{}}</style>{other_end}{end}\n"),
                &slide("a", "A"),
                "",
            ),
            deck(
                &format!("{own}  {start}{other_start}{end}<style>.y {{}}</style>{other_end}\n"),
                &slide("a", "A"),
                "",
            ),
            // A comment that only starts like the block's.
            deck(
                &format!("{own}  <!-- slopslide:pasted {CLASS} keep --><style>.y {{}}</style>{end}\n"),
                &slide("a", "A"),
                "",
            ),
        ];
        for html in &cases {
            assert_eq!(pasted_blocks(html), [], "{html}");
            assert_eq!(pasted_block(html, CLASS), None);
            // So nothing of the document is ever taken for a block and removed as one, with
            // or without a slide that carries its class.
            assert_eq!(prune_pasted_blocks(html), *html, "{html}");
            let unused = html.replace(&format!("slide {CLASS}"), "slide");
            assert_eq!(prune_pasted_blocks(&unused), unused, "{unused}");
            assert_eq!(remove_pasted_block(html, CLASS), *html);
            assert_eq!(ids(&prune_pasted_blocks(&unused)), ids(html));
        }

        // A block in a document that has such text too is found as it is, and it alone goes.
        for html in &cases {
            let unused = html.replace(&format!("slide {CLASS}"), "slide");
            let Some(with) = insert_pasted_block(&unused, OTHER, ".pasted-00ff7a .y {}") else {
                panic!("{unused}");
            };
            let [block] = pasted_blocks(&with).try_into().unwrap();
            assert_eq!(block.class, OTHER);
            assert_eq!(
                &with[block.range.clone()],
                format!(
                    "{other_start}\n  <style>\n.pasted-00ff7a .y {{}}\n  </style>\n  {other_end}"
                )
            );
            assert_eq!(prune_pasted_blocks(&with), unused, "{with}");
        }

        // The shape is the app's own, however it is spaced, and whatever case the tag is in.
        let odd = format!("<head>{start}<STYLE media=\"all\">.y {{}}</Style >\n\t {end}</head>");
        let [block] = pasted_blocks(&odd).try_into().unwrap();
        assert_eq!(&odd[block.css.clone()], ".y {}");
        assert_eq!(block.range, "<head>".len()..odd.len() - "</head>".len());
    }

    #[test]
    fn the_blocks_of_a_document_full_of_block_comments_are_found_in_one_pass() {
        // Start comments without end, by the hundred thousand: each was once searched for its
        // end to the end of the document.
        let (start, end) = marks(CLASS);
        let open = format!("{start}\n").repeat(100_000);
        let styled = format!("{start}<style>.y {{}}</style>\n").repeat(100_000);
        let unclosed = format!("{start}<style>.y {{}}\n").repeat(100_000);
        let good = format!("{start}<style>.y {{}}</style>{end}");
        for junk in [open, styled, unclosed] {
            let html = format!("<html><head>{junk}{good}</head><body></body></html>");
            let started = std::time::Instant::now();
            let found = pasted_blocks(&html).len();
            assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
            // The one at the end, or, where no style before it closes, one from the first
            // comment to the last.
            assert_eq!(found, 1, "{}", &junk[..80]);
        }
    }

    #[test]
    fn a_document_without_a_head_takes_the_block_before_its_content() {
        let block = |class: &str| {
            format!("<!-- slopslide:pasted {class} -->\n  <style>\n.a {{}}\n  </style>\n  <!-- /slopslide:pasted {class} -->")
        };
        let cases = [
            // Before the body, when the head is never closed.
            (
                "<html><head><title>T</title>\n<body><main class=\"deck\"></main></body></html>",
                "<title>T</title>\n  BLOCK\n<body>",
            ),
            // Before the deck, in a document with no body tag.
            (
                "<style>.x {}</style>\n<main class=\"deck\">\n  <section class=\"slide\"></section>\n</main>",
                "<style>.x {}</style>\n  BLOCK\n<main",
            ),
            // Before the first slide of a bare fragment, and at the end of text without one.
            (
                "<section class=\"slide\" id=\"a\"></section>",
                "\n  BLOCK<section",
            ),
            ("just text", "just text\n  BLOCK"),
            ("", "\n  BLOCK"),
            // A slide's `</header>` is no end of a head: the block goes before the slides,
            // not into the first of them.
            (
                "<section class=\"slide\" id=\"a\"><header>Top</header></section>\n<section class=\"slide\" id=\"b\"></section>",
                "\n  BLOCK<section class=\"slide\" id=\"a\"><header>",
            ),
        ];
        for (html, expected) in cases {
            let with = insert_pasted_block(html, CLASS, ".a {}").unwrap();
            let expected = expected.replace("BLOCK", &block(CLASS));
            assert!(with.contains(&expected), "{html:?} gave {with:?}");
            assert_eq!(pasted_blocks(&with).len(), 1, "{html:?}");
            assert_eq!(remove_pasted_block(&with, CLASS), html, "{html:?}");
            // The slides are the same, and the runtime still goes before the block.
            assert_eq!(ids(&with), ids(html));
            let run = ensure_runtime(&with);
            assert!(run.find("/slopslide:runtime-css").unwrap() < run.find(START).unwrap());
            assert_eq!(pasted_blocks(&run).len(), 1);
        }
        // Nor is a `</head>` or a `<main>` that a slide holds this document's: in a slide the
        // block would be none.
        for (html, expected) in [
            (
                "<main class=\"deck\">\n<section class=\"slide\" id=\"a\"><main>x</main></head></section>\n</main>",
                "<main class=\"deck\">\n  BLOCK\n<section",
            ),
            (
                "<section class=\"slide\" id=\"a\"><main>x</main></head></section>",
                "\n  BLOCK<section",
            ),
        ] {
            let with = insert_pasted_block(html, CLASS, ".a {}").unwrap();
            let expected = expected.replace("BLOCK", &block(CLASS));
            assert!(with.starts_with(&expected), "{html:?} gave {with:?}");
            assert_eq!(pasted_blocks(&with).len(), 1, "{html:?}");
            assert_eq!(remove_pasted_block(&with, CLASS), html, "{html:?}");
        }
    }

    #[test]
    fn the_end_of_head_is_its_end_tag_not_text_that_reads_like_it() {
        let css = ".pasted-3f9a2c .a {}";
        let block = format!(
            "\n  <!-- slopslide:pasted {CLASS} -->\n  <style>\n{css}\n  </style>\n  <!-- /slopslide:pasted {CLASS} -->\n</head><body>"
        );
        for head in [
            // In a comment of the head, ahead of the deck's own styles.
            "<!-- keep the styles before </head> -->\n  <style>.x {}</style>",
            // In a string and in a comment of the deck's own CSS.
            "<style>.t::after { content: \"</head>\"; } /* before </head> */ .x {}</style>",
            // In a script, and as the start of another tag's name.
            "<script>const end = '</head>';</script>\n  <style>.x {}</style></header>",
            "<style>.x {}</style>\n  <title>The </head> tag</title>",
        ] {
            let html = format!(
                "<html><head>\n  {head}\n</head><body><main class=\"deck\"><section class=\"slide\" id=\"a\"></section></main></body></html>"
            );
            let with = insert_pasted_block(&html, CLASS, css).unwrap();
            // After everything the head holds, which stays whole.
            assert_eq!(with, html.replacen("\n</head><body>", &block, 1), "{head}");
            assert_eq!(pasted_blocks(&with).len(), 1);
            assert_eq!(remove_pasted_block(&with, CLASS), html);
            // A second block goes after the first, not into it.
            let two = insert_pasted_block(&with, OTHER, ".pasted-00ff7a .b {}").unwrap();
            let classes: Vec<_> = pasted_blocks(&two).into_iter().map(|b| b.class).collect();
            assert_eq!(classes, [CLASS, OTHER], "{head}");
            assert_eq!(remove_pasted_block(&two, OTHER), with);
        }
        // Text like it in a block's own CSS does not move the next block either.
        let first = insert_pasted_block(
            STYLED,
            CLASS,
            ".pasted-3f9a2c .t::after { content: \"</head>\"; }",
        )
        .unwrap();
        let two = insert_pasted_block(&first, OTHER, ".pasted-00ff7a .b {}").unwrap();
        let classes: Vec<_> = pasted_blocks(&two).into_iter().map(|b| b.class).collect();
        assert_eq!(classes, [CLASS, OTHER]);
        assert!(two.contains(&format!(
            "content: \"</head>\"; }}\n  </style>\n  <!-- /slopslide:pasted {CLASS} -->\n  <!-- slopslide:pasted {OTHER} -->"
        )));
    }

    #[test]
    fn a_damaged_block_is_none() {
        let good = insert_pasted_block(STYLED, CLASS, ".a {}").unwrap();
        let end = format!("<!-- /slopslide:pasted {CLASS} -->");
        for damaged in [
            good.replace(&end, ""),
            good.replace(&end, &format!("<!-- /slopslide:pasted {OTHER} -->")),
            good.replace("<style>\n.a {}\n  </style>", ".a {}"),
            good.replace("  </style>\n  <!-- /slop", "  <!-- /slop"),
            good.replace(CLASS, "pasted-note"),
            good.replace(
                &format!("{CLASS} -->\n  <style>"),
                &format!("{CLASS}-->\n  <style>"),
            ),
        ] {
            assert_eq!(pasted_blocks(&damaged), [], "{damaged}");
            assert_eq!(remove_pasted_block(&damaged, CLASS), damaged);
        }
        // A good block after a damaged one is still found.
        let both = insert_pasted_block(&good.replace(&end, ""), OTHER, ".b {}").unwrap();
        let classes: Vec<_> = pasted_blocks(&both).into_iter().map(|b| b.class).collect();
        assert_eq!(classes, [OTHER]);
    }

    #[test]
    fn prunes_the_blocks_no_slide_carries() {
        let deck = STYLED.replace(
            "<section class=\"slide\" id=\"a\">",
            "<section class=\"slide pasted-3f9a2c\" id=\"a\">",
        );
        let kept = insert_pasted_block(&deck, CLASS, ".a {}").unwrap();
        let both = insert_pasted_block(&kept, OTHER, ".b {}").unwrap();
        assert_eq!(prune_pasted_blocks(&both), kept);
        assert_eq!(prune_pasted_blocks(&kept), kept);
        assert_eq!(prune_pasted_blocks(STYLED), STYLED);
        // Once its last slide is gone, or uses the deck's style, the block goes too.
        let released = both.replace(" pasted-3f9a2c\" id=\"a\"", "\" id=\"a\"");
        assert_eq!(prune_pasted_blocks(&released), STYLED);
        let first = insert_pasted_block(&deck, OTHER, ".b {}").unwrap();
        let swapped = insert_pasted_block(&first, CLASS, ".a {}").unwrap();
        assert_eq!(prune_pasted_blocks(&swapped), kept, "whichever comes first");
    }

    #[test]
    fn rewrites_attribute_values_however_they_are_quoted() {
        let markup = "<section class=\"slide\" id='a' hidden data-x=1><p class=b style=\"color: red\">x</p><!-- <i class=\"ghost\"> --><script>'<b class=\"fake\">'</script><b class='c'></b></section>";
        let mut seen = Vec::new();
        let out = rewrite_attrs(markup, |index, attr| {
            seen.push((index, attr.name(), attr.value.to_string()));
            attr.is("class").then(|| format!("{} new", attr.value))
        });
        assert_eq!(
            out,
            "<section class=\"slide new\" id='a' hidden data-x=1><p class=\"b new\" style=\"color: red\">x</p><!-- <i class=\"ghost\"> --><script>'<b class=\"fake\">'</script><b class='c new'></b></section>"
        );
        let seen: Vec<_> = seen
            .iter()
            .map(|(i, name, value)| (*i, name.as_str(), value.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                (0, "class", "slide"),
                (0, "id", "a"),
                (0, "data-x", "1"),
                (1, "class", "b"),
                (1, "style", "color: red"),
                (2, "class", "c"),
            ]
        );
        assert_eq!(rewrite_attrs(markup, |_, _| None), markup);
        assert_eq!(
            rewrite_attrs(markup, |_, attr| Some(attr.value.to_string())),
            markup
        );
        assert_eq!(
            rewrite_attrs("<p class=a>", |_, _| Some("say \"hi\"".into())),
            "<p class='say \"hi\"'>"
        );
        // A value that needs no quotes stays without them.
        assert_eq!(
            rewrite_attrs("<p class=a id=b>", |_, attr| Some(format!(
                "{}-2",
                attr.value
            ))),
            "<p class=a-2 id=b-2>"
        );
        assert_eq!(
            rewrite_attrs("<p class=a>", |_, _| Some(String::new())),
            "<p class=\"\">"
        );
    }
}
