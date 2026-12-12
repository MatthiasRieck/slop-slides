//! The styles slides bring along when they are pasted into another deck, so that they look
//! there as they did in their own.
//!
//! A deck's design is in its own `<style>` elements ([`own_styles`]). Copied slides carry that
//! whole stylesheet; pasted into another deck, it is written there once, as a block of pasted
//! styles (see [`crate::html::pasted_blocks`]) whose every rule is scoped to one class,
//! `pasted-<hash>`, named after the stylesheet ([`hash`], [`scope_class`]). The pasted slides
//! get that class ([`adopt`]), and lose it again when they are to take the deck's own style
//! ([`release`]).
//!
//! What [`scope`] makes of a stylesheet:
//! - every selector is tied to the class, which adds exactly one class to its specificity, so
//!   the rules keep their order of precedence among themselves and win over the deck's equal
//!   ones by coming after them;
//! - the classes of the stylesheet are renamed (`eyebrow` to `eyebrow-<hash>`, in the rules
//!   and, by [`adopt`], on the slides), so the deck's own rules for a class of the same name
//!   leave the pasted slides alone; classes the app gives a meaning to keep their name;
//! - what the stylesheet sets on the page (`:root`, `html`, `body`, `.deck`) and a slide
//!   inherits is set on the pasted slides instead;
//! - a first rule takes the deck's own `.slide { … }` rules off the pasted slides;
//! - `@keyframes` are renamed like the classes, so they neither replace nor are replaced by
//!   the deck's own of the same name.
//!
//! All of it is plain text in, plain text out. The stylesheet is read with `cssparser` for
//! where its rules, selectors and values are, and what is written is the source's own text
//! with those places changed: nothing is serialised again, so comments, strings and syntax
//! this module knows nothing of come through as they were.
//!
//! A paste from one deck into another goes like this (`styles` is what the copy put on the
//! clipboard, [`own_styles`] of the source):
//!
//! ```ignore
//! let hash = pasted_styles::hash(&styles);
//! let class = pasted_styles::scope_class(&hash);
//! let renaming = pasted_styles::renames_classes(&styles);
//! let keyframes = pasted_styles::keyframes(&styles);
//! let slide = pasted_styles::adopt(&slide, &hash, renaming, &keyframes);
//! if html::pasted_block(&deck, &class).is_none() {
//!     let css = pasted_styles::scope(&styles, &hash, &TargetFacts::of_deck(&deck));
//!     deck = html::insert_pasted_block(&deck, &class, &css)?;
//! }
//! ```
//!
//! A block that comes from somewhere else than [`scope`] (a clipboard, a deck someone sent)
//! is checked with [`is_scoped`] before it is written into a deck, and one that goes on to a
//! third deck is completed with [`completed`].
//!
//! What a pasted slide does not keep:
//! - lengths in `rem`, and a font size the stylesheet's page gives relative to the one above
//!   it (`html { font-size: 20px } body { font-size: 110% }`, or a `%` or `em` size in
//!   `font`): both are counted from the page of the deck the slide is in now, not from the
//!   page of its own deck. The rule for `body` is set on the pasted slide as it is written, so
//!   its `110%` is of what the slide inherits there;
//! - what a rule for the page in a `@layer` sets when a rule outside every layer sets the same
//!   further up (`@layer base { body { color: red } } html { color: blue }`): both are rules
//!   for the pasted slide now, where the one outside the layers wins;
//! - anything a `<script>` does with a class by its name;
//! - a stylesheet loaded with `@import` that is no web font's (see [`FONT_HOSTS`]): what it
//!   holds cannot be scoped, so it would style the whole deck.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use cssparser::{Parser, ParserInput, Token};
use sha2::{Digest, Sha256};

use crate::css::strip_comments;
use crate::html;

/// Classes the app itself gives a meaning to (the deck format, the player, the editor and the
/// exports look for them by name, see `html/attrs.rs` and `assets/`): a pasted slide keeps
/// them as they are. So does every class starting with one of [`EXEMPT_PREFIXES`], and the
/// stagger classes `reveal-delay-<n>`.
const EXEMPT_CLASSES: &[&str] = &[
    "slide",
    "active",
    "reveal",
    "deck",
    html::NOTES_CLASS,
    html::NARRATION_CLASS,
    html::SECTION_CLASS,
];

/// What the classes of the player (`slop-controls`, `slop-review`) and of pasted styles start
/// with (see [`EXEMPT_CLASSES`]).
const EXEMPT_PREFIXES: &[&str] = &["slop-", html::PASTED_PREFIX];

/// Whether `class` keeps its name on a pasted slide (see [`EXEMPT_CLASSES`]).
fn exempt(class: &str) -> bool {
    EXEMPT_CLASSES.contains(&class)
        || EXEMPT_PREFIXES
            .iter()
            .any(|prefix| class.starts_with(prefix))
        || class
            .strip_prefix("reveal-delay-")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// At-rules that hold rules, which are scoped like those outside them.
const GROUPS: &[&str] = &["media", "supports", "container", "layer", "starting-style"];

/// The names `@keyframes` goes by.
const KEYFRAMES: &[&str] = &[
    "keyframes",
    "-webkit-keyframes",
    "-moz-keyframes",
    "-o-keyframes",
];

/// The properties that name keyframes and nothing else.
const ANIMATION_NAMES: &[&str] = &["animation-name", "-webkit-animation-name"];

/// The properties that name keyframes among the other parts of an animation. Custom
/// properties may too (`--enter: rise 1s`).
const ANIMATIONS: &[&str] = &["animation", "-webkit-animation"];

/// The words the parts of an `animation` other than its name are written with, one list for
/// each part. A word of a part not given yet is that part, not the name: in
/// `animation: ease 1s ease` the keyframes are the second `ease`.
const ANIMATION_WORDS: &[&[&str]] = &[
    // The timing function. Must stay first, see `TIMING`.
    &[
        "ease",
        "ease-in",
        "ease-out",
        "ease-in-out",
        "linear",
        "step-start",
        "step-end",
    ],
    // The iteration count. Must stay second, see `COUNT`.
    &["infinite"],
    &["normal", "reverse", "alternate", "alternate-reverse"],
    &["none", "forwards", "backwards", "both"],
    &["running", "paused"],
];

/// Where the timing function and the iteration count are in [`ANIMATION_WORDS`]: a function
/// (`steps(2)`) and a number give them too.
const TIMING: usize = 0;
const COUNT: usize = 1;

/// The functions that give an animation's timing.
const TIMING_FUNCTIONS: &[&str] = &["cubic-bezier", "steps", "linear"];

/// Pseudo-elements that may be written with one colon.
const ONE_COLON_ELEMENTS: &[&str] = &["before", "after", "first-line", "first-letter"];

/// The pseudo-classes that hold a list of selectors and select what one of them selects.
const SELECTOR_LISTS: &[&str] = &["is", "where", "matches", "-webkit-any", "-moz-any"];

/// Properties a slide inherits from the page, which the rules a stylesheet has for the page
/// (`:root`, `html`, `body`, `.deck`) are therefore set on a pasted slide for. Besides these:
/// custom properties, and everything starting with one of [`INHERITED_PREFIXES`].
const INHERITED: &[&str] = &[
    "color",
    "font",
    "line-height",
    "letter-spacing",
    "word-spacing",
    "text-align",
    "text-transform",
    "text-indent",
    "text-shadow",
    "text-rendering",
    "white-space",
    "word-break",
    "overflow-wrap",
    "hyphens",
    "tab-size",
    "quotes",
    "direction",
    "writing-mode",
    "cursor",
    "visibility",
    "color-scheme",
    "fill",
    "stroke",
    "-webkit-font-smoothing",
    "-moz-osx-font-smoothing",
    "accent-color",
    "caret-color",
];

/// See [`INHERITED`]. A page's background is not inherited, but it is what shows behind a
/// slide that paints none of its own.
const INHERITED_PREFIXES: &[&str] = &[
    "--",
    "font-",
    "list-style",
    "-webkit-text-stroke",
    "background",
];

/// What a slide inherits from a page that sets nothing, set on every pasted slide before the
/// rules for the stylesheet's page (see [`INHERITED`]): a slide takes none of it from the page
/// of the deck it is pasted into, whose text may be spaced, cased or coloured another way. Not
/// among them is what the player and the editor set on the page for the slides in it (`cursor`,
/// `visibility`) and what the document's markup decides (`direction`, `writing-mode`).
const PAGE_DEFAULTS: &[&str] = &[
    "color",
    "font",
    "letter-spacing",
    "word-spacing",
    "text-align",
    "text-transform",
    "text-indent",
    "text-shadow",
    "text-rendering",
    "white-space",
    "word-break",
    "overflow-wrap",
    "hyphens",
    "tab-size",
    "quotes",
    "list-style",
    "color-scheme",
    "accent-color",
    "caret-color",
    "-webkit-font-smoothing",
    "-webkit-text-stroke",
];

/// The indent of the rules in a block of pasted styles.
const INDENT: &str = "    ";

/// How deep the brackets, functions and blocks of CSS may be nested for this module to read
/// it (see [`nesting`]). What reads CSS here goes into a block by calling itself, so text
/// nested without end would take the stack with it, and the app. No stylesheet written to be
/// read comes near this, and one nested deeper is not read at all: its styles are not brought
/// ([`scope`] gives the block of an empty stylesheet, [`keyframes`] none, [`TargetFacts`]
/// nothing), and an inline style or a `<style>` in a slide is left as it is ([`adopt`],
/// [`release`]).
pub const MAX_NESTING: usize = 64;

/// The hosts an `@import` may load a stylesheet from to be brought along: the web-font
/// services, over `https`. Any other stylesheet holds rules nobody can scope, which would
/// style the whole of the deck the slides are pasted into.
pub const FONT_HOSTS: &[&str] = &[
    "fonts.googleapis.com",
    "fonts.bunny.net",
    "use.typekit.net",
    "api.fontshare.com",
    "fonts.cdnfonts.com",
    "rsms.me",
];

/// How many rules for the pasted slides one rule for the page may become (see
/// [`Scoper::hoist`]): one for each rank its selectors have. A rule with more keeps them in
/// one.
const MAX_RANKS: usize = 8;

/// The six hex digits that name a stylesheet: the start of the SHA-256 of `styles`, white
/// space apart (see [`normalized`]). Take it of the styles as the clipboard holds them, before
/// anything in them is changed, so that every paste from one deck comes to the same name.
pub fn hash(styles: &str) -> String {
    let digest = format!("{:x}", Sha256::digest(normalized(styles).as_bytes()));
    digest[..html::PASTED_HASH_LEN].to_string()
}

/// The class a stylesheet's rules are scoped to, given its [`hash`]: `pasted-3f9a2c`.
pub fn scope_class(hash: &str) -> String {
    format!("{}{hash}", html::PASTED_PREFIX)
}

/// The hash in a class of pasted styles (see [`scope_class`]); None for any other class.
pub fn hash_of(class: &str) -> Option<&str> {
    html::is_pasted_class(class).then(|| &class[html::PASTED_PREFIX.len()..])
}

/// `css` with every run of white space as one space, and none at its ends: what two
/// stylesheets are compared by, and named after.
pub fn normalized(css: &str) -> String {
    css.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether two stylesheets are the same but for their white space: slides going between two
/// decks of one untouched design bring nothing.
pub fn same_styles(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

/// How deep the brackets, functions and blocks of `css` are nested: 0 for none, 1 for
/// `a { b: c }`, 2 for `a { b: calc(1px) }`. It is counted as this module reads CSS (a bracket
/// in a string or a comment is none, and one that closes nothing is ignored), in one pass
/// over the text that never calls itself, and no further than one past [`MAX_NESTING`], which
/// is all [`too_deep`] asks.
pub fn nesting(css: &str) -> usize {
    // What closes each of the blocks that are open, the innermost last.
    let mut open = Vec::new();
    let mut deepest = 0;
    let mut at = 0;
    'blocks: while deepest <= MAX_NESTING {
        // The parser takes a block for one token. What it holds is read from its start, as
        // text of its own, with the brackets that close the blocks around it counted here.
        let mut input = ParserInput::new(&css[at..]);
        let mut parser = Parser::new(&mut input);
        while let Ok(token) = parser.next_including_whitespace_and_comments() {
            let (opens, closes) = match token {
                Token::Function(_) | Token::ParenthesisBlock => (Some(')'), None),
                Token::SquareBracketBlock => (Some(']'), None),
                Token::CurlyBracketBlock => (Some('}'), None),
                Token::CloseParenthesis => (None, Some(')')),
                Token::CloseSquareBracket => (None, Some(']')),
                Token::CloseCurlyBracket => (None, Some('}')),
                _ => continue,
            };
            if closes.is_some() && open.last() == closes.as_ref() {
                open.pop();
            }
            if let Some(closer) = opens {
                open.push(closer);
                deepest = deepest.max(open.len());
                at += parser.position().byte_index();
                continue 'blocks;
            }
        }
        break;
    }
    deepest
}

/// Whether `css` is nested deeper than this module reads (see [`MAX_NESTING`]). Everything
/// here that takes CSS from outside asks this first.
pub fn too_deep(css: &str) -> bool {
    nesting(css) > MAX_NESTING
}

/// The deck's own CSS: what each of its own `<style>` elements holds (see
/// [`html::own_style_elements`]: those in markup, outside the slides, the player runtime and
/// the blocks of pasted styles), without comments, one after the other with a line break
/// between. Each element is a stylesheet of its own, and stays one:
/// - one that is no CSS (a `type` other than `text/css`) is left out;
/// - one for some media only (`media="print"`) is put in `@media print { … }`;
/// - what one leaves open at its end (a block, a string) is closed where something follows
///   it, so that the next is not read as a part of it.
///
/// The white space around it is kept, so a deck taking these styles whole (see
/// [`html::replace_own_styles`]) reads as the one they are from; a deck with no styles of its
/// own gives white space at most.
pub fn own_styles(html: &str) -> String {
    // The CSS of each element, and the media it is for when those are not all.
    let sheets: Vec<(String, Option<&str>)> = html::own_style_elements(html)
        .iter()
        .filter_map(|style| {
            let tag = html::parse_tag(html, style.range.start)?;
            let attr = |name: &str| tag.attr(name).map(|attr| attr.value.trim());
            let kind = attr("type").unwrap_or("");
            if !kind.is_empty() && !kind.eq_ignore_ascii_case("text/css") {
                return None;
            }
            let media = attr("media")
                .filter(|media| !media.is_empty() && !media.eq_ignore_ascii_case("all"));
            // Nothing that would end the rule the CSS is written into.
            if media.is_some_and(|media| media.contains(['{', '}', ';']) || too_deep(media)) {
                return None;
            }
            Some((strip_comments(&html[style.css.clone()]), media))
        })
        .collect();
    let styles: Vec<String> = sheets
        .iter()
        .enumerate()
        .map(|(at, (css, media))| {
            // One nested too deep to be read (see `MAX_NESTING`) is taken by nobody, as it is.
            let followed = at + 1 < sheets.len() || media.is_some();
            let css = match followed && !too_deep(css) {
                true => closed(css),
                false => css.clone(),
            };
            match media {
                Some(media) => format!("@media {} {{\n{css}\n}}", closed(media)),
                None => css,
            }
        })
        .collect();
    styles.join("\n")
}

/// Whether a stylesheet's classes are renamed for its pasted slides. They are, unless one of
/// its selectors reads the `class` attribute itself (`[class*="col-"]`), which a renamed class
/// may no longer match. It is a fact of the stylesheet alone, so every paste from one deck
/// treats its slides the same.
pub fn renames_classes(styles: &str) -> bool {
    too_deep(styles) || !reads_class_attribute(styles)
}

/// Whether `text` has an attribute selector on `class`, at whatever depth.
fn reads_class_attribute(text: &str) -> bool {
    toks(text).iter().any(|tok| {
        match (&tok.token, &tok.inner) {
            (Token::SquareBracketBlock, Some(inner)) => toks(&text[inner.clone()])
                .iter()
                .find(|tok| !blank(&tok.token))
                .is_some_and(|tok| {
                    matches!(&tok.token, Token::Ident(name) if name.eq_ignore_ascii_case("class"))
                }),
            (_, Some(inner)) => reads_class_attribute(&text[inner.clone()]),
            _ => false,
        }
    })
}

/// The names of the `@keyframes` a stylesheet defines, in order, each once: those [`scope`]
/// renames, and [`adopt`] is to rename in the slides' inline styles.
pub fn keyframes(styles: &str) -> Vec<String> {
    let mut names = Vec::new();
    if !too_deep(styles) {
        keyframes_in(styles, &mut names, &mut HashSet::new());
    }
    names
}

fn keyframes_in(css: &str, names: &mut Vec<String>, seen: &mut HashSet<String>) {
    for part in parts(css, true) {
        let Part::Rule {
            at: Some(at),
            prelude,
            body,
            ..
        } = part
        else {
            continue;
        };
        if GROUPS.contains(&at.as_str()) {
            keyframes_in(&css[body], names, seen);
        } else if KEYFRAMES.contains(&at.as_str()) {
            let name = toks(&css[prelude])
                .into_iter()
                .find(|tok| !blank(&tok.token))
                .and_then(|tok| match tok.token {
                    Token::Ident(name) | Token::QuotedString(name) => Some(name.to_string()),
                    _ => None,
                });
            if let Some(name) = name.filter(|name| seen.insert(name.clone())) {
                names.push(name);
            }
        }
    }
}

/// What a deck already defines for the whole page, and pasted styles therefore must not
/// define again: its slides are never to change because others were pasted next to them.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct TargetFacts {
    /// The families its `@font-face` rules define, in lowercase.
    pub font_families: HashSet<String>,
    /// The custom properties its `@property` rules register.
    pub properties: HashSet<String>,
    /// The addresses its `@import` rules load.
    pub imports: HashSet<String>,
}

impl TargetFacts {
    /// The facts of one stylesheet.
    pub fn of(css: &str) -> Self {
        Self::default().with(css)
    }

    /// These facts and those of the stylesheet `css`. One nested too deep to be read (see
    /// [`MAX_NESTING`]) adds none.
    pub fn with(mut self, css: &str) -> Self {
        if !too_deep(css) {
            self.read(css, true);
        }
        self
    }

    /// The facts of a deck: those of its own styles (see [`own_styles`]). What the blocks of
    /// pasted styles in it define is not among them: each block holds all its slides need, so
    /// that it can go when they do without taking a font from the slides of another.
    pub fn of_deck(html: &str) -> Self {
        Self::of(&own_styles(html))
    }

    fn read(&mut self, css: &str, top: bool) {
        for part in parts(css, true) {
            match part {
                Part::Rule {
                    at: Some(at),
                    prelude,
                    body,
                    ..
                } => match at.as_str() {
                    "font-face" => self.font_families.extend(font_family(&css[body])),
                    "property" => {
                        self.properties.insert(css[prelude].trim().to_string());
                    }
                    at if GROUPS.contains(&at) => self.read(&css[body], false),
                    _ => {}
                },
                Part::Statement { at, prelude, .. } if top && at == "import" => {
                    self.imports.extend(import_address(&css[prelude]));
                }
                _ => {}
            }
        }
    }

    /// Whether the deck defines what the rule `@font-face` or `@property` (`at`) with this
    /// prelude and these descriptors does: that family, or that property.
    fn defines(&self, at: &str, prelude: &str, descriptors: &str) -> bool {
        match at {
            "font-face" => {
                font_family(descriptors).is_some_and(|family| self.font_families.contains(&family))
            }
            _ => self.properties.contains(prelude.trim()),
        }
    }
}

/// The family a `@font-face` rule with these descriptors defines, in lowercase.
fn font_family(descriptors: &str) -> Option<String> {
    let value = parts(descriptors, false)
        .into_iter()
        .find_map(|part| match part {
            Part::Declaration { name, value }
                if descriptors[name.clone()].eq_ignore_ascii_case("font-family") =>
            {
                Some(&descriptors[value])
            }
            _ => None,
        })?;
    let toks = toks(value);
    let quoted = toks.iter().find_map(|tok| match &tok.token {
        Token::QuotedString(name) => Some(name.to_string()),
        _ => None,
    });
    let family = quoted.unwrap_or_else(|| {
        let words: Vec<&str> = toks
            .iter()
            .filter_map(|tok| match &tok.token {
                Token::Ident(word) => Some(&**word),
                _ => None,
            })
            .collect();
        words.join(" ")
    });
    let family = normalized(&family).to_lowercase();
    (!family.is_empty()).then_some(family)
}

/// The address an `@import` rule with this prelude loads.
fn import_address(prelude: &str) -> Option<String> {
    let first = toks(prelude).into_iter().find(|tok| !blank(&tok.token))?;
    match (first.token, first.inner) {
        (Token::QuotedString(address) | Token::UnquotedUrl(address), _) => {
            Some(address.to_string())
        }
        (Token::Function(name), Some(inner)) if name.eq_ignore_ascii_case("url") => {
            toks(&prelude[inner])
                .into_iter()
                .find_map(|tok| match tok.token {
                    Token::QuotedString(address) => Some(address.to_string()),
                    _ => None,
                })
        }
        _ => None,
    }
}

/// Whether `address` is a stylesheet of one of the web-font services (see [`FONT_HOSTS`]),
/// loaded over `https`. It is read strictly: what a browser would have to mend to load it
/// (white space, a login, a port, another way to write the host) is none.
fn loads_fonts(address: &str) -> bool {
    const SCHEME: &str = "https://";
    let scheme = address
        .get(..SCHEME.len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case(SCHEME));
    if !scheme || address.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let host = address[SCHEME.len()..]
        .split(['/', '\\', '?', '#'])
        .next()
        .unwrap_or("");
    FONT_HOSTS
        .iter()
        .any(|allowed| host.eq_ignore_ascii_case(allowed))
}

/// The `@import` rule `statement` with this prelude as it is brought along; None when it is
/// not: it loads no web font (see [`loads_fonts`]; a stylesheet next to the source deck, or
/// any other from the web, would style the whole of this one), the deck loads it already, or
/// it is in `seen`, where it is noted.
fn font_import(
    statement: &str,
    prelude: &str,
    target: &TargetFacts,
    seen: &mut HashSet<String>,
) -> Option<String> {
    let address = import_address(prelude)?;
    let brought =
        loads_fonts(&address) && !target.imports.contains(&address) && seen.insert(address);
    brought.then(|| format!("{};", closed(statement.trim())))
}

/// One token of CSS text and where it is; a bracket, a function or a block is one token with
/// all it holds.
struct Tok<'a> {
    token: Token<'a>,
    /// The whole token, a block with what it holds and its closing bracket.
    range: Range<usize>,
    /// What a block holds, between its brackets.
    inner: Option<Range<usize>>,
}

impl Tok<'_> {
    /// Whether a block's closing bracket is written (the text may end before it).
    fn closed(&self) -> bool {
        match &self.inner {
            Some(inner) => self.range.end > inner.end,
            None => true,
        }
    }
}

/// Hands `each` the tokens of `text` in order, white space and comments among them. What
/// blocks hold is not read here: ask again with the text in [`Tok::inner`].
fn each_tok<'a>(text: &'a str, mut each: impl FnMut(Tok<'a>)) {
    let mut input = ParserInput::new(text);
    let mut parser = Parser::new(&mut input);
    loop {
        let start = parser.position().byte_index();
        let Ok(token) = parser.next_including_whitespace_and_comments().cloned() else {
            break;
        };
        let block = matches!(
            token,
            Token::Function(_)
                | Token::ParenthesisBlock
                | Token::SquareBracketBlock
                | Token::CurlyBracketBlock
        );
        let inner = block.then(|| {
            let open = parser.position().byte_index();
            let end: Result<usize, cssparser::ParseError<'_, ()>> =
                parser.parse_nested_block(|block| {
                    while block.next_including_whitespace_and_comments().is_ok() {}
                    Ok(block.position().byte_index())
                });
            open..end.unwrap_or(text.len())
        });
        each(Tok {
            token,
            range: start..parser.position().byte_index(),
            inner,
        });
    }
}

/// The tokens of `text` (see [`each_tok`]).
fn toks(text: &str) -> Vec<Tok<'_>> {
    let mut found = Vec::new();
    each_tok(text, |tok| found.push(tok));
    found
}

/// Whether a token is white space or a comment.
fn blank(token: &Token) -> bool {
    matches!(token, Token::WhiteSpace(_) | Token::Comment(_))
}

/// Whether a token stands between the parts of a stylesheet (`top`) or of a rule's block and
/// starts none: white space and comments, and the `;` that ends a declaration. A stray `;` in
/// a stylesheet is no such thing: it starts a rule that is none, as in a browser.
fn between(token: &Token, top: bool) -> bool {
    blank(token)
        || match token {
            Token::CDO | Token::CDC => top,
            Token::Semicolon => !top,
            _ => false,
        }
}

/// Whether a string token's text has its closing quote.
fn string_closed(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let escapes = bytes[..bytes.len().saturating_sub(1)]
        .iter()
        .rev()
        .take_while(|b| **b == b'\\')
        .count();
    bytes.len() >= 2 && bytes[bytes.len() - 1] == bytes[0] && escapes % 2 == 0
}

/// Whether `text` ends in a backslash that would escape what is put after it.
fn ends_in_escape(text: &str) -> bool {
    text.bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1
}

/// What closes the last token of a text, written `raw`, when the text ends in the middle of
/// it: a string, a comment or a `url(`.
fn open_end<'a>(token: &Token, raw: &'a str) -> Option<&'a str> {
    match token {
        Token::Comment(_) if raw.len() < 4 || !raw.ends_with("*/") => Some("*/"),
        Token::QuotedString(_) if !string_closed(raw) => Some(&raw[..1]),
        Token::UnquotedUrl(_) | Token::BadUrl(_) if !raw.ends_with(')') || raw.ends_with("\\)") => {
            Some(")")
        }
        _ => None,
    }
}

/// What closes everything `text` leaves open at its end: a string, a comment, a `url(`, and
/// the brackets around them. A browser closes them at the end of a stylesheet; written into
/// the middle of one they have to be closed in so many words.
fn closers(text: &str) -> String {
    let mut out = String::new();
    if ends_in_escape(text) {
        out.push(' ');
    }
    close(text, &mut out);
    out
}

fn close(text: &str, out: &mut String) {
    let toks = toks(text);
    let Some(last) = toks.last() else {
        return;
    };
    if let Some(end) = open_end(&last.token, &text[last.range.clone()]) {
        out.push_str(end);
    } else if !last.closed() {
        if let Some(inner) = &last.inner {
            close(&text[inner.clone()], out);
        }
        out.push(match last.token {
            Token::CurlyBracketBlock => '}',
            Token::SquareBracketBlock => ']',
            _ => ')',
        });
    }
}

/// `text` with everything it leaves open closed (see [`closers`]): what is written after it
/// is no part of it. A rule's selectors or an at-rule's prelude with a string that its line
/// ended in the source would else take the block written after them for more of the string.
fn closed(text: &str) -> String {
    format!("{text}{}", closers(text))
}

/// `text` as a block: in braces, everything it leaves open closed first (see [`closers`]).
fn block(text: &str) -> String {
    format!("{{{}}}", closed(text))
}

/// Whether every block, string and comment of `text` is closed, and no `}` closes what was
/// not opened.
fn balanced(text: &str) -> bool {
    let toks = toks(text);
    let whole = toks.iter().all(|tok| {
        let inside = tok.inner.as_ref();
        !matches!(tok.token, Token::CloseCurlyBracket)
            && tok.closed()
            && inside.map_or(true, |inner| balanced(&text[inner.clone()]))
    });
    let open = toks
        .last()
        .is_some_and(|last| open_end(&last.token, &text[last.range.clone()]).is_some());
    whole && !open && !ends_in_escape(text)
}

/// One thing in a stylesheet or in a rule's block.
enum Part {
    /// `name: value`, without the `;` after it.
    Declaration {
        name: Range<usize>,
        value: Range<usize>,
    },
    /// A rule with a block: a style rule (`at` is None) or an at-rule.
    Rule {
        /// The at-rule's name in lowercase, without the `@`.
        at: Option<String>,
        /// The whole rule, to the end of its block.
        range: Range<usize>,
        /// Everything before the block: the selectors, or the at-rule with its prelude.
        head: Range<usize>,
        /// The same without the at-rule's name.
        prelude: Range<usize>,
        /// What the block holds.
        body: Range<usize>,
    },
    /// An at-rule without a block (`@import …;`), without the `;` after it.
    Statement {
        at: String,
        range: Range<usize>,
        prelude: Range<usize>,
    },
}

/// The parts of `text`: of a stylesheet (`top`), where everything up to a block is a rule's
/// selectors, or of a rule's block, where declarations and nested rules mix.
fn parts(text: &str, top: bool) -> Vec<Part> {
    let toks = toks(text);
    let mut found = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if between(&toks[i].token, top) {
            i += 1;
            continue;
        }
        let first = &toks[i];
        let at = match &first.token {
            Token::AtKeyword(name) => Some(name.to_ascii_lowercase()),
            _ => None,
        };
        // `name:` starts a declaration; a custom property's value may hold blocks.
        let colon = (!top && matches!(first.token, Token::Ident(_)))
            .then(|| (i + 1..toks.len()).find(|&j| !blank(&toks[j].token)))
            .flatten()
            .filter(|&j| matches!(toks[j].token, Token::Colon));
        let custom = colon.is_some() && text[first.range.clone()].starts_with("--");
        let mut j = i;
        let mut body = None;
        while j < toks.len() {
            match toks[j].token {
                Token::Semicolon if !top || at.is_some() => break,
                Token::CurlyBracketBlock if !custom => {
                    body = toks[j].inner.clone();
                    break;
                }
                _ => j += 1,
            }
        }
        let end = toks.get(j).map_or(text.len(), |tok| tok.range.start);
        let prelude = if at.is_some() {
            first.range.end..end
        } else {
            first.range.start..end
        };
        i = j + 1;
        if let Some(body) = body {
            found.push(Part::Rule {
                at,
                range: first.range.start..toks[j].range.end,
                head: first.range.start..end,
                prelude,
                body,
            });
        } else if let Some(at) = at {
            found.push(Part::Statement {
                at,
                range: first.range.start..end,
                prelude,
            });
        } else if let Some(colon) = colon {
            found.push(Part::Declaration {
                name: first.range.clone(),
                value: toks[colon].range.end..end,
            });
        }
    }
    found
}

/// Text to put in place of a range of a text; an empty range puts it in there.
type Edit = (Range<usize>, String);

/// `text` with `edits` made. Edits at one place are made in the order given; one inside
/// another made before it is not made.
fn apply(text: &str, mut edits: Vec<Edit>) -> String {
    edits.sort_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(text.len() + edits.len() * 8);
    let mut at = 0;
    for (range, with) in edits {
        if range.start < at {
            continue;
        }
        out.push_str(&text[at..range.start]);
        out.push_str(&with);
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}

/// Which words of a value are names of keyframes.
#[derive(Clone, Copy, PartialEq)]
enum Names {
    /// Every one: the value of `animation-name`, and what follows `@keyframes`.
    All,
    /// The value of `animation`: in each animation, a word one of its other parts is written
    /// with is that part, as long as that part is not given yet (see [`ANIMATION_WORDS`]).
    Animation,
    /// A custom property's value, which may be either: a single word is a name
    /// (`--enter: rise`), more are read as an `animation` (`--enter: rise 1s ease`).
    Custom,
}

/// The `-<hash>` the names of one stylesheet end in, put on them or taken off.
struct Suffix<'a> {
    hash: &'a str,
    /// The names to put it on; None takes it off every name that ends in it.
    names: Option<HashSet<&'a str>>,
}

impl<'a> Suffix<'a> {
    /// What puts the hash on `names`.
    fn on(hash: &'a str, names: &'a [String]) -> Self {
        Suffix {
            hash,
            names: Some(names.iter().map(String::as_str).collect()),
        }
    }

    /// What changes the name `value`, whose text ends at `end` of `text`.
    fn edit(&self, value: &str, text: &str, end: usize) -> Option<Edit> {
        let suffix = format!("-{}", self.hash);
        match &self.names {
            Some(names) => names.contains(value).then_some((end..end, suffix)),
            None => (value.len() > suffix.len()
                && value.ends_with(&suffix)
                && text[..end].ends_with(&suffix))
            .then(|| (end - suffix.len()..end, String::new())),
        }
    }

    /// The edits to the keyframes named in the value of the declaration `property`: in
    /// `animation` and `animation-name`, and in a custom property, which may hold either.
    fn in_declaration(&self, property: &str, value: &str, base: usize, edits: &mut Vec<Edit>) {
        let is = |names: &[&str]| names.iter().any(|name| property.eq_ignore_ascii_case(name));
        let names = if property.starts_with("--") {
            Names::Custom
        } else if is(ANIMATION_NAMES) {
            Names::All
        } else if is(ANIMATIONS) {
            Names::Animation
        } else {
            return;
        };
        self.in_value(value, base, names, edits);
    }

    /// The edits to the names in `value`, which starts at `base` of the text edited: idents
    /// and strings, those `names` takes for names. Of what brackets hold only a `var()`'s
    /// fallback is read: a word in any other (`color-mix(in srgb, …)`, `steps(2, start)`) is
    /// no name, whatever the keyframes are called.
    fn in_value(&self, value: &str, base: usize, names: Names, edits: &mut Vec<Edit>) {
        let toks = toks(value);
        for animation in toks.split(|tok| matches!(tok.token, Token::Comma)) {
            let words = animation.iter().filter(|tok| !blank(&tok.token)).count();
            let mixed = match names {
                Names::All => false,
                Names::Animation => true,
                Names::Custom => words > 1,
            };
            // The parts of the animation given so far.
            let mut given = [false; ANIMATION_WORDS.len()];
            for tok in animation {
                let found = match &tok.token {
                    Token::Ident(name) => {
                        let part = ANIMATION_WORDS.iter().position(|words| {
                            words.iter().any(|word| name.eq_ignore_ascii_case(word))
                        });
                        match part.filter(|_| mixed) {
                            Some(part) if !std::mem::replace(&mut given[part], true) => None,
                            _ => self.edit(name, value, tok.range.end),
                        }
                    }
                    Token::QuotedString(name) => {
                        let closed = string_closed(&value[tok.range.clone()]);
                        self.edit(name, value, tok.range.end - usize::from(closed))
                    }
                    Token::Function(function) if function.eq_ignore_ascii_case("var") => {
                        let inner = tok.inner.clone().unwrap_or_default();
                        self.in_value(&value[inner.clone()], base + inner.start, names, edits);
                        None
                    }
                    Token::Function(function) => {
                        let timing = TIMING_FUNCTIONS
                            .iter()
                            .any(|name| function.eq_ignore_ascii_case(name));
                        given[TIMING] |= timing;
                        None
                    }
                    Token::Number { .. } => {
                        given[COUNT] = true;
                        None
                    }
                    _ => None,
                };
                edits.extend(
                    found.map(|(range, with)| (base + range.start..base + range.end, with)),
                );
            }
        }
    }

    /// An inline style (the value of a `style` attribute) with its keyframes renamed. One
    /// nested too deep to be read (see [`MAX_NESTING`]) is left as it is.
    fn inline_style(&self, style: &str) -> String {
        if too_deep(style) {
            return style.to_string();
        }
        let mut edits = Vec::new();
        for part in parts(style, false) {
            if let Part::Declaration { name, value } = part {
                self.in_declaration(&style[name], &style[value.clone()], value.start, &mut edits);
            }
        }
        apply(style, edits)
    }
}

/// The classes named in `text` (a selector, or a part of one), each with where its name ends
/// (after `base`): at whatever depth of `:is()`, `:not()`, `:where()`, `:has()` and the like,
/// but not in an attribute selector, where a `.` is text.
fn class_names(text: &str, base: usize, found: &mut Vec<(String, usize)>) {
    let toks = toks(text);
    for (k, tok) in toks.iter().enumerate() {
        match (&tok.token, &tok.inner) {
            (Token::Delim('.'), _) => {
                if let Some(Tok {
                    token: Token::Ident(name),
                    range,
                    ..
                }) = toks.get(k + 1)
                {
                    if range.start == tok.range.end {
                        found.push((name.to_string(), base + range.end));
                    }
                }
            }
            (Token::Function(_) | Token::ParenthesisBlock, Some(inner)) => {
                class_names(&text[inner.clone()], base + inner.start, found);
            }
            _ => {}
        }
    }
}

/// Where `text` (a selector, or a part of one) names the rule it is nested in with `&`
/// (after `base`), at whatever depth of `:is()`, `:not()` and the like.
fn parent_names(text: &str, base: usize, found: &mut Vec<Range<usize>>) {
    for tok in toks(text) {
        match (&tok.token, &tok.inner) {
            (Token::Delim('&'), _) => found.push(base + tok.range.start..base + tok.range.end),
            (Token::Function(_) | Token::ParenthesisBlock, Some(inner)) => {
                parent_names(&text[inner.clone()], base + inner.start, found);
            }
            _ => {}
        }
    }
}

/// How the names of one stylesheet are changed, in its rules and on its slides: its keyframes
/// and its classes get the hash for a suffix, or lose it.
struct Renames<'a> {
    keyframes: Suffix<'a>,
    /// Whether the classes get the suffix (true), lose it (false), or stay as they are.
    classes: Option<bool>,
}

impl Renames<'_> {
    /// What changes the class `name`, whose text ends at `end` of `text`.
    fn class(&self, name: &str, text: &str, end: usize) -> Option<Edit> {
        let suffix = format!("-{}", self.keyframes.hash);
        match self.classes? {
            true => (!exempt(name)).then_some((end..end, suffix)),
            false => (name.len() > suffix.len()
                && name.ends_with(&suffix)
                && text[..end].ends_with(&suffix)
                && !html::is_pasted_class(name))
            .then(|| (end - suffix.len()..end, String::new())),
        }
    }

    /// The edits to the classes in the selectors `text`, which start at `base` of the text
    /// edited.
    fn class_edits(&self, text: &str, base: usize, edits: &mut Vec<Edit>) {
        if self.classes.is_none() {
            return;
        }
        let mut classes = Vec::new();
        class_names(text, 0, &mut classes);
        for (name, end) in classes {
            let edit = self.class(&name, text, end);
            edits.extend(edit.map(|(range, with)| (base + range.start..base + range.end, with)));
        }
    }

    /// The edits to a rule's block `text` (which starts at `base` of the text edited): the
    /// keyframes renamed where it names them, and the classes in the selectors of the rules
    /// nested in it.
    fn body_edits(&self, text: &str, base: usize, edits: &mut Vec<Edit>) {
        for part in parts(text, false) {
            match part {
                Part::Declaration { name, value } => {
                    let at = base + value.start;
                    self.keyframes
                        .in_declaration(&text[name], &text[value], at, edits);
                }
                Part::Rule {
                    at, prelude, body, ..
                } => {
                    match at.as_deref() {
                        None => {
                            self.class_edits(&text[prelude.clone()], base + prelude.start, edits)
                        }
                        Some(at) if GROUPS.contains(&at) => {}
                        Some(_) => continue,
                    }
                    self.body_edits(&text[body.clone()], base + body.start, edits);
                }
                Part::Statement { .. } => {}
            }
        }
    }

    /// The edits to a stylesheet that is not scoped, only renamed: one in a slide's own
    /// markup (an inline SVG's, say), whose rules are for the slide's renamed classes. Its
    /// own `@keyframes` of a renamed name are renamed with it: they came after the deck's
    /// and so were the ones that counted.
    fn stylesheet_edits(&self, css: &str, base: usize, edits: &mut Vec<Edit>) {
        for part in parts(css, true) {
            let Part::Rule {
                at, prelude, body, ..
            } = part
            else {
                continue;
            };
            match at.as_deref() {
                None => {
                    self.class_edits(&css[prelude.clone()], base + prelude.start, edits);
                    self.body_edits(&css[body.clone()], base + body.start, edits);
                }
                Some(at) if GROUPS.contains(&at) => {
                    self.stylesheet_edits(&css[body.clone()], base + body.start, edits);
                }
                Some(at) if KEYFRAMES.contains(&at) => {
                    let at = base + prelude.start;
                    self.keyframes
                        .in_value(&css[prelude], at, Names::All, edits);
                }
                Some(_) => {}
            }
        }
    }

    /// A slide's markup with the names changed in the `<style>` elements it holds. One nested
    /// too deep to be read (see [`MAX_NESTING`]) is left as it is.
    fn in_slide_styles(&self, slide: &str) -> String {
        let mut edits = Vec::new();
        for style in html::style_elements(slide) {
            let css = &slide[style.css.clone()];
            if !too_deep(css) {
                self.stylesheet_edits(css, style.css.start, &mut edits);
            }
        }
        apply(slide, edits)
    }
}

/// How much a selector weighs: its ids, its classes (attributes and pseudo-classes among
/// them) and its elements. Of two rules for one element the heavier wins.
type Weight = [u32; 3];

fn add(a: Weight, b: Weight) -> Weight {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// One compound selector (`h1.big:hover`) of a complex one, as far as scoping needs it.
#[derive(Default)]
struct Compound {
    range: Range<usize>,
    /// What joins it to the compound before it: a space for a descendant, `>`, `+` or `~`.
    /// None for the first, unless the selector starts with one (`> p`, in a nested rule).
    joined: Option<char>,
    /// Its type selector in lowercase, or `*`.
    kind: Option<String>,
    /// Where the type selector ends: where a class is put into the compound.
    lead_end: Option<usize>,
    /// Its own classes (not those in `:not()` and the like), each with where its name ends.
    classes: Vec<(String, usize)>,
    /// Whether it has `:root`.
    root: bool,
    /// Whether it has an `:is()` or `:where()` whose every selector is of the page alone.
    page: bool,
    /// What its `:is()` and `:where()` hold (see [`SELECTOR_LISTS`]).
    lists: Vec<Range<usize>>,
    /// Whether it names the rule it is nested in, with `&`.
    parent: bool,
    pseudo_element: bool,
    /// Whether its pseudo-element is one of the view transition's.
    view_transition: bool,
    /// Whether it is nothing but an element name, `:root` and `.deck`: what holds of the page
    /// of every deck.
    plain: bool,
    /// Whether something is in it that no selector has.
    broken: bool,
    weight: Weight,
    /// How far down the page the element is, for one of the page (see [`Compound::ancestor`]):
    /// 0 for `html` and `:root`, 1 for `body`, 2 for `main` and `.deck`.
    level: u8,
}

impl Compound {
    fn has_class(&self, class: &str) -> bool {
        self.classes.iter().any(|(name, _)| name == class)
    }

    /// Whether it selects the page around the slides (`html`, `body`, `main`, `:root`,
    /// `.deck`), never a slide or anything in one.
    fn ancestor(&self) -> bool {
        self.root
            || self.page
            || self.has_class("deck")
            || matches!(self.kind.as_deref(), Some("html" | "body" | "main"))
    }

    /// Where a class or a pseudo-class is put into it: after its type selector, else first.
    fn place(&self) -> usize {
        self.lead_end.unwrap_or(self.range.start)
    }

    /// The compound the tokens `toks` of `text` make up, joined to the one before it by
    /// `joined`. A comment between its parts is none of them.
    fn read(toks: &[Tok], text: &str, joined: Option<char>) -> Self {
        let toks: Vec<&Tok> = toks
            .iter()
            .filter(|tok| !matches!(tok.token, Token::Comment(_)))
            .collect();
        let mut compound = Compound {
            range: toks[0].range.start..toks[toks.len() - 1].range.end,
            joined,
            plain: true,
            ..Compound::default()
        };
        // How far down the page an `:is()` of the page's selectors is.
        let mut level = None;
        let mut k = 0;
        while k < toks.len() {
            let tok = toks[k];
            match &tok.token {
                Token::Ident(name) if k == 0 => {
                    compound.kind = Some(name.to_ascii_lowercase());
                    compound.lead_end = Some(tok.range.end);
                    compound.weight[2] += 1;
                }
                Token::Delim('*') if k == 0 => {
                    compound.kind = Some("*".into());
                    compound.lead_end = Some(tok.range.end);
                    compound.plain = false;
                }
                Token::Delim('.') => match toks.get(k + 1) {
                    Some(Tok {
                        token: Token::Ident(name),
                        range,
                        ..
                    }) if range.start == tok.range.end => {
                        compound.plain &= &**name == "deck";
                        compound.classes.push((name.to_string(), range.end));
                        compound.weight[1] += 1;
                        k += 1;
                    }
                    _ => compound.broken = true,
                },
                Token::Colon => {
                    let element = matches!(toks.get(k + 1).map(|t| &t.token), Some(Token::Colon));
                    k += usize::from(element);
                    match toks.get(k + 1) {
                        Some(Tok {
                            token: Token::Ident(name),
                            ..
                        }) => {
                            let name = name.to_ascii_lowercase();
                            if element || ONE_COLON_ELEMENTS.contains(&name.as_str()) {
                                compound.pseudo_element = true;
                                compound.view_transition |= name.starts_with("view-transition");
                                compound.plain = false;
                                compound.weight[2] += 1;
                            } else {
                                compound.root |= name == "root";
                                compound.plain &= name == "root";
                                compound.weight[1] += 1;
                            }
                            k += 1;
                        }
                        Some(Tok {
                            token: Token::Function(name),
                            inner,
                            ..
                        }) => {
                            let name = name.to_ascii_lowercase();
                            if element {
                                compound.pseudo_element = true;
                                compound.view_transition |= name.starts_with("view-transition");
                                compound.plain = false;
                                compound.weight[2] += 1;
                            } else {
                                let inner = inner.clone().unwrap_or_default();
                                level = level.max(compound.function(&name, inner, text));
                            }
                            k += 1;
                        }
                        _ => compound.broken = true,
                    }
                }
                Token::IDHash(_) => {
                    compound.plain = false;
                    compound.weight[0] += 1;
                }
                Token::SquareBracketBlock => {
                    compound.plain = false;
                    compound.weight[1] += 1;
                }
                Token::Delim('&') => {
                    compound.plain = false;
                    compound.parent = true;
                }
                // A namespace (`svg|a`), or anything no selector holds.
                _ => compound.broken = true,
            }
            k += 1;
        }
        compound.level = match compound.kind.as_deref() {
            Some("html") => 0,
            Some("body") => 1,
            Some("main") => 2,
            _ if compound.root => 0,
            _ if compound.has_class("deck") => 2,
            _ => level.unwrap_or(2),
        };
        compound
    }

    /// Reads the pseudo-class `:name(…)`, which holds `inner` of `text`, into the compound.
    /// For one that makes the compound one of the page, gives how far down the page it is.
    fn function(&mut self, name: &str, inner: Range<usize>, text: &str) -> Option<u8> {
        let inside = &text[inner.clone()];
        if SELECTOR_LISTS.contains(&name) {
            let selectors = selector_list(inside);
            if name != "where" {
                self.weight = add(self.weight, heaviest(&selectors));
            }
            self.lists.push(inner);
            let page = selectors.as_ref().is_some_and(|selectors| {
                let mut compounds = selectors.iter().flatten();
                compounds.all(|compound| compound.ancestor() && !compound.pseudo_element)
            });
            let selectors = selectors.filter(|_| page).unwrap_or_default();
            self.page |= page;
            self.plain &= page && selectors.iter().flatten().all(|compound| compound.plain);
            return selectors
                .iter()
                .filter_map(|selector| selector.last())
                .map(|last| last.level)
                .max();
        }
        self.plain = false;
        match name {
            "not" | "has" => self.weight = add(self.weight, heaviest(&selector_list(inside))),
            "nth-child" | "nth-last-child" => {
                // `:nth-child(2 of .item)` weighs what it is to be one of, too.
                let toks = toks(inside);
                let of = toks
                    .iter()
                    .find(|tok| matches!(&tok.token, Token::Ident(word) if word.eq_ignore_ascii_case("of")));
                let of = of.map(|of| selector_list(&inside[of.range.end..]));
                self.weight = add(add(self.weight, [0, 1, 0]), heaviest(&of.flatten()));
            }
            _ => self.weight[1] += 1,
        }
        None
    }
}

/// The compounds of one complex selector, given its tokens (those of the whole selector list
/// `text`). None when it is no selector: nothing, a combinator with nothing before or after
/// it, or something no selector holds. One that starts with a combinator (`> p`) is one only
/// where it may be `relative`: in a nested rule, and in `:has()`.
fn compounds(toks: &[Tok], text: &str, relative: bool) -> Option<Vec<Compound>> {
    let mut found: Vec<Compound> = Vec::new();
    // The compound being read: where it starts, and what joins it to the one before.
    let mut open: Option<(usize, Option<char>)> = None;
    // The `>`, `+` or `~` that waits for the compound after it.
    let mut waiting = None;
    let read = |start: usize, end: usize, joined| {
        // A comment separates nothing, and after the last part it is no part of the compound.
        let comments = toks[start..end]
            .iter()
            .rev()
            .take_while(|tok| matches!(tok.token, Token::Comment(_)));
        Compound::read(&toks[start..end - comments.count()], text, joined)
    };
    for (k, tok) in toks.iter().enumerate() {
        let combinator = match tok.token {
            Token::Comment(_) => continue,
            Token::Delim(c @ ('>' | '+' | '~')) => Some(c),
            Token::WhiteSpace(_) => None,
            _ => {
                if open.is_none() {
                    let joined = waiting.take().or((!found.is_empty()).then_some(' '));
                    open = Some((k, joined));
                }
                continue;
            }
        };
        if let Some((start, joined)) = open.take() {
            found.push(read(start, k, joined));
        }
        if let Some(combinator) = combinator {
            if waiting.is_some() || (found.is_empty() && !relative) {
                return None;
            }
            waiting = Some(combinator);
        }
    }
    if let Some((start, joined)) = open {
        found.push(read(start, toks.len(), joined));
    }
    let broken =
        waiting.is_some() || found.is_empty() || found.iter().any(|compound| compound.broken);
    (!broken).then_some(found)
}

/// The selectors of the list `text` (what `:is()`, `:not()` or `:has()` holds), each as its
/// compounds. None when one of them is no selector.
fn selector_list(text: &str) -> Option<Vec<Vec<Compound>>> {
    toks(text)
        .split(|tok| matches!(tok.token, Token::Comma))
        .map(|selector| compounds(selector, text, true))
        .collect()
}

/// What the heaviest selector of a list weighs; nothing for a list that is none.
fn heaviest(selectors: &Option<Vec<Vec<Compound>>>) -> Weight {
    let weigh =
        |selector: &Vec<Compound>| selector.iter().fold([0; 3], |sum, c| add(sum, c.weight));
    let weights = selectors.iter().flatten().map(weigh);
    weights.max().unwrap_or_default()
}

/// How far a selector has got, compound by compound, with respect to the pasted slides.
#[derive(Clone, Copy, PartialEq)]
enum Reach {
    /// Nowhere yet: what it selects so far may be anything in the deck.
    Out,
    /// At a pasted slide itself (or, in a block that came from elsewhere, at whatever else
    /// carries the class): what is in it is in a pasted slide, what is next to it is not.
    Slide,
    /// In a pasted slide: everything in it and next to it is, too.
    Inside,
}

impl Reach {
    /// Where a selector that was at `self` is after `compound`, which is tied to the class
    /// itself or not (`carries`).
    fn after(self, compound: &Compound, carries: bool) -> Reach {
        let within = matches!(compound.joined, Some(' ' | '>'));
        match self {
            Reach::Inside => Reach::Inside,
            Reach::Slide if within => Reach::Inside,
            _ if carries => Reach::Slide,
            _ => Reach::Out,
        }
    }
}

/// Whether what a selector nested in a rule selects is what that rule selects, or in it,
/// whatever the rule: the rule itself with more said of it (`&:hover`, `.dark &`), or
/// something in it (`p`, `> p`, `& p`). Not so what is next to it (`+ p`, `& ~ p`), and what
/// names the rule only to say what else it means (`:not(&)`, `body:has(&)`). `parents` says
/// whether it names the rule at all, at whatever depth.
fn contained(compounds: &[Compound], parents: bool) -> bool {
    let within = |compound: &Compound| !matches!(compound.joined, Some('+' | '~'));
    match compounds.iter().rposition(|compound| compound.parent) {
        Some(named) => compounds.get(named + 1).map_or(true, within),
        // One that starts with a combinator starts at the rule; so does one that never
        // names it.
        None => (!parents || compounds[0].joined.is_some()) && within(&compounds[0]),
    }
}

/// One selector for the page (`:root`, `html.dark body`), read for the rule it becomes for the
/// pasted slides.
struct PageSelector {
    /// As it is written.
    source: String,
    /// The selector of the rule for the pasted slides.
    hoisted: String,
    /// Whether it holds of the page of every deck (see [`Compound::plain`]).
    plain: bool,
    rank: Rank,
}

/// Where a rule for the page stands among such rules: how far down the page its element is,
/// then what its selector weighs. In its own deck a slide took a value from the nearest
/// element that set it, and there from the heaviest rule; the rules for the pasted slides
/// are all of one weight, so they are written in that order.
type Rank = (u8, Weight);

/// What the selectors of one style rule come to (see [`Scoper::selectors`]).
#[derive(Default)]
struct Selectors {
    /// Those for the page.
    page: Vec<PageSelector>,
    /// The others, scoped, each with whether it selects a pasted slide itself.
    scoped: Vec<(String, bool)>,
}

/// What scoping one stylesheet takes: the stylesheet's facts, and what is gathered on the
/// way to be written before its rules.
struct Scoper<'a> {
    /// The class every rule is scoped to.
    class: String,
    /// How the stylesheet's classes (see [`renames_classes`]) and keyframes are renamed.
    renames: Renames<'a>,
    target: &'a TargetFacts,
    /// The `@import` rules brought along, which go first.
    imports: Vec<String>,
    /// The addresses of `imports`.
    imported: HashSet<String>,
    /// The rules for the page, turned into rules for the pasted slides, which go before all
    /// others, in the order of their ranks.
    hoisted: Vec<(Rank, String)>,
    /// The names of the stylesheet's own layers, in the order they are first named.
    layers: Vec<String>,
    /// The same, to look one up.
    layered: HashSet<String>,
    /// Whether one of `hoisted` is in a layer, whose place among the layers must then be
    /// kept, as the rule now comes before the stylesheet names them.
    hoisted_in_layer: bool,
    /// How much text may still be written for rules taken out of the rules for the page they
    /// are nested in (see [`Scoper::unnested`]): each is written with its page's selectors,
    /// so a stylesheet made for it could come to many times its own length.
    budget: usize,
}

impl Scoper<'_> {
    /// What scopes a rule that starts the block: the pasted slides themselves.
    fn slides(&self) -> String {
        format!(":where(.slide).{}", self.class)
    }

    /// The selectors of a style rule, scoped: those for the page (which become rules for the
    /// pasted slides, see [`Scoper::rules`]), and the others. Both are empty for a rule that
    /// is none.
    fn selectors(&self, prelude: &str) -> Selectors {
        let toks = toks(prelude);
        let mut found = Selectors::default();
        for selector in toks.split(|tok| matches!(tok.token, Token::Comma)) {
            // One selector that is none makes the whole rule none, as in a browser.
            let Some(compounds) = compounds(selector, prelude, false) else {
                return Selectors::default();
            };
            self.selector(prelude, &compounds, &mut found);
        }
        found
    }

    /// One complex selector, scoped (see [`Scoper::selectors`]).
    fn selector(&self, prelude: &str, compounds: &[Compound], found: &mut Selectors) {
        let last = &compounds[compounds.len() - 1];
        let whole = compounds[0].range.start..last.range.end;
        // The view transition's pseudo-elements are the page's: nothing of a slide.
        if compounds[0].view_transition {
            return;
        }
        let Some(first) = compounds.iter().position(|compound| !compound.ancestor()) else {
            // Only the page. Its pseudo-elements (`body::before`) are no part of a slide.
            if compounds.iter().any(|compound| compound.pseudo_element) {
                return;
            }
            let slides = self.slides();
            let plain = compounds.iter().all(|compound| compound.plain);
            let source = prelude[whole].to_string();
            let hoisted = if plain {
                slides
            } else {
                // What the page has to be like stays, at no weight: the rule is to lose to
                // every rule for the slides themselves.
                format!(":where({source}) {slides}")
            };
            let weight = compounds.iter().fold([0; 3], |sum, c| add(sum, c.weight));
            found.page.push(PageSelector {
                source,
                hoisted,
                plain,
                rank: (last.level, weight),
            });
            return;
        };
        let scope = format!(".{}", self.class);
        // The classes of the page stay as they are; the others are renamed.
        let mut edits = Vec::new();
        for compound in compounds.iter().filter(|compound| !compound.ancestor()) {
            let range = compound.range.clone();
            self.renames
                .class_edits(&prelude[range.clone()], range.start, &mut edits);
        }
        let write = |mut edits: Vec<Edit>| {
            for (range, _) in &mut edits {
                *range = range.start - whole.start..range.end - whole.start;
            }
            apply(&prelude[whole.clone()], edits)
        };
        let names_slide = |compound: &Compound| compound.has_class("slide");
        if compounds.iter().any(names_slide) {
            // Every slide it names is a pasted one, so it reaches no slide of the deck's own.
            let slides = compounds.iter().flat_map(|compound| &compound.classes);
            let slides = slides.filter(|(name, _)| name == "slide");
            edits.extend(slides.map(|(_, end)| (*end..*end, scope.clone())));
            let slide = self.tie_siblings(compounds, &|at| names_slide(&compounds[at]), &mut edits);
            found.scoped.push((write(edits), slide));
            return;
        }
        // The first thing in it that can be in a slide is the pasted slide itself, or in one.
        // An element other than a section is never the slide.
        let slide = &compounds[first];
        if matches!(slide.kind.as_deref(), None | Some("section" | "*")) {
            let at = slide.place();
            let mut edits = edits.clone();
            edits.push((at..at, scope.clone()));
            let slide = self.tie_siblings(compounds, &|at| at == first, &mut edits);
            found.scoped.push((write(edits), slide));
        }
        let at = slide.range.start;
        // Before the renames of that same compound, which come after its start.
        edits.insert(0, (at..at, format!("{scope} ")));
        found.scoped.push((write(edits), false));
    }

    /// Ties to the class what a selector selects next to a pasted slide: `section + section`
    /// would else go from a pasted slide on to the deck's own that follows it. Each compound
    /// that is a sibling of the slide gets `:where(.pasted-…)`, which weighs nothing, so the
    /// selector still gains the one class. `carries` says which compounds get the class
    /// themselves. Returns whether what the selector selects is a pasted slide itself.
    fn tie_siblings(
        &self,
        compounds: &[Compound],
        carries: &dyn Fn(usize) -> bool,
        edits: &mut Vec<Edit>,
    ) -> bool {
        let mut reach = Reach::Out;
        for (at, compound) in compounds.iter().enumerate() {
            let before = reach;
            reach = before.after(compound, carries(at));
            if reach == Reach::Out && before == Reach::Slide {
                let place = compound.place();
                edits.push((place..place, format!(":where(.{})", self.class)));
                reach = Reach::Slide;
            }
        }
        reach == Reach::Slide && !compounds[compounds.len() - 1].pseudo_element
    }

    /// A rule's block as it is brought along: the keyframes renamed where it names them, the
    /// classes in the selectors of the rules nested in it, and those rules kept to the pasted
    /// slides (see [`Scoper::nested_edits`]).
    fn body(&self, text: &str) -> String {
        let mut edits = Vec::new();
        self.renames.body_edits(text, 0, &mut edits);
        self.nested_edits(text, 0, &mut edits);
        apply(text, edits)
    }

    /// The edits to a rule's block `text` (which starts at `base` of the text edited) that
    /// keep the rules nested in it to the pasted slides. The rule around them is scoped, and
    /// most of them select what it selects, or something in that. One that does not (see
    /// [`contained`]: `+ p`, `:not(&)`) has what it selects tied to the pasted slides and
    /// what is in them, at no weight. What cannot be read, or scoped, goes: a rule with a
    /// selector that is none, and an at-rule that holds no rules of the rule around it
    /// (`@scope`, which starts anew at any element it names).
    fn nested_edits(&self, text: &str, base: usize, edits: &mut Vec<Edit>) {
        for part in parts(text, false) {
            let Part::Rule {
                at,
                range,
                prelude,
                body,
                ..
            } = part
            else {
                continue;
            };
            let kept = match at.as_deref() {
                None => self.nested_selector_edits(&text[prelude.clone()], base + prelude.start),
                Some(at) => GROUPS.contains(&at).then(Vec::new),
            };
            match kept {
                Some(kept) => {
                    edits.extend(kept);
                    self.nested_edits(&text[body.clone()], base + body.start, edits);
                }
                None => edits.push((base + range.start..base + range.end, String::new())),
            }
        }
    }

    /// The edits to the selectors of a nested rule (see [`Scoper::nested_edits`]); None when
    /// one of them is none.
    fn nested_selector_edits(&self, prelude: &str, base: usize) -> Option<Vec<Edit>> {
        let toks = toks(prelude);
        let mut edits = Vec::new();
        for selector in toks.split(|tok| matches!(tok.token, Token::Comma)) {
            let compounds = compounds(selector, prelude, true)?;
            if contained(&compounds, names_parent(selector, prelude)) {
                continue;
            }
            let at = base + compounds[compounds.len() - 1].place();
            edits.push((at..at, format!(":where(.{0}, .{0} *)", self.class)));
        }
        Some(edits)
    }

    /// Writes the rules for the pasted slides that a rule for the page with the selectors
    /// `page` and the declarations `inherited` becomes, inside the `wrappers` it is in: one
    /// for each rank its selectors have (see [`Rank`]), so that each stands where it counts
    /// among the others.
    fn hoist(&mut self, page: &[PageSelector], inherited: &str, wrappers: &[&str]) {
        if inherited.is_empty() {
            return;
        }
        // Of the selectors that hold of every page, the one that counts last says it all:
        // they all become the same rule.
        let plain = page.iter().filter(|s| s.plain).map(|s| s.rank).max();
        let mut ranks: Vec<(Rank, Vec<&str>)> = Vec::new();
        let mut places = HashMap::new();
        let mut seen = HashSet::new();
        for selector in page {
            let rank = selector.rank;
            let dropped = selector.plain && Some(rank) != plain;
            if dropped || !seen.insert((rank, selector.hoisted.as_str())) {
                continue;
            }
            let place = *places.entry(rank).or_insert(ranks.len());
            if place == ranks.len() {
                ranks.push((rank, Vec::new()));
            }
            ranks[place].1.push(&selector.hoisted);
        }
        if ranks.len() > MAX_RANKS {
            let last = ranks
                .iter()
                .map(|(rank, _)| *rank)
                .max()
                .unwrap_or_default();
            let all = ranks.into_iter().flat_map(|(_, selectors)| selectors);
            ranks = vec![(last, all.collect())];
        }
        self.hoisted_in_layer |= wrappers
            .iter()
            .any(|wrapper| wrapper[1..].to_ascii_lowercase().starts_with("layer"));
        for (rank, selectors) in ranks {
            let rule = format!("{} {{ {inherited} }}", selectors.join(", "));
            let rule = wrappers
                .iter()
                .rev()
                .fold(rule, |rule, wrapper| format!("{wrapper} {{ {rule} }}"));
            self.hoisted.push((rank, rule));
        }
    }

    /// The rules nested in the block `body` of a rule for the page, scoped: each is taken out
    /// of the rule and read as the rule of its own it stands for, `.deck { h1 { … } }` as
    /// `.deck h1 { … }`, and a grouping rule as one that holds the rule for the page,
    /// `:root { @media print { … } }` as `@media print { :root { … } }`. `pages` are the
    /// page's selectors as written (`single`, or a list).
    fn unnested(
        &mut self,
        pages: &str,
        single: bool,
        body: &str,
        wrappers: &[&str],
    ) -> Vec<String> {
        let mut out = Vec::new();
        for part in parts(body, false) {
            let Part::Rule {
                at,
                head,
                prelude,
                body: inner,
                ..
            } = part
            else {
                continue;
            };
            let room = self.budget.saturating_sub(inner.len() + 8);
            let rule = match at.as_deref() {
                None => unnested_selectors(pages, single, &body[prelude], room)
                    .map(|selectors| format!("{selectors} {}", block(&body[inner]))),
                Some(at) if GROUPS.contains(&at) && pages.len() + head.len() <= room => {
                    let head = closed(body[head].trim());
                    Some(format!("{head} {{ {pages} {} }}", block(&body[inner])))
                }
                Some(_) => None,
            };
            let Some(rule) = rule else {
                continue;
            };
            self.budget = self.budget.saturating_sub(rule.len());
            out.extend(self.rules(&rule, wrappers));
        }
        out
    }

    /// The rules of `css` (a stylesheet, or what a grouping at-rule in `wrappers` holds),
    /// scoped, one text each. What goes before all rules is gathered in `self`.
    fn rules(&mut self, css: &str, wrappers: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        for part in parts(css, true) {
            match part {
                Part::Rule {
                    at: None,
                    prelude,
                    body,
                    ..
                } => {
                    let Selectors { page, scoped } = self.selectors(&css[prelude]);
                    if page.is_empty() && scoped.is_empty() {
                        continue;
                    }
                    let source = &css[body];
                    let body = self.body(source);
                    if !page.is_empty() {
                        self.hoist(&page, &inherited(&body), wrappers);
                    }
                    let list = |of: &dyn Fn(bool) -> bool| {
                        let selectors: Vec<&str> = scoped
                            .iter()
                            .filter(|(_, slide)| of(*slide))
                            .map(|(selector, _)| selector.as_str())
                            .collect();
                        selectors.join(", ")
                    };
                    match without_page_values(&body) {
                        // What the slide itself is to take from the page is what the rules
                        // for the page set on it, before all others: the rule says nothing
                        // of it for the slide, and all it says for what is in the slide.
                        Some(own) if scoped.iter().any(|(_, slide)| *slide) => {
                            if !parts(&own, false).is_empty() {
                                out.push(format!("{} {}", list(&|slide| slide), block(&own)));
                            }
                            let rest = list(&|slide| !slide);
                            if !rest.is_empty() {
                                out.push(format!("{rest} {}", block(&body)));
                            }
                        }
                        _ if !scoped.is_empty() => {
                            out.push(format!("{} {}", list(&|_| true), block(&body)));
                        }
                        _ => {}
                    }
                    if !page.is_empty() {
                        // What is nested in a rule for the page is for the slides.
                        let pages: Vec<&str> = page.iter().map(|s| s.source.as_str()).collect();
                        let single = pages.len() == 1;
                        out.extend(self.unnested(&pages.join(", "), single, source, wrappers));
                    }
                }
                Part::Rule {
                    at: Some(at),
                    head,
                    prelude,
                    body,
                    ..
                } => out.extend(self.at_rule(css, &at, head, prelude, body, wrappers)),
                Part::Statement { at, range, prelude } => match at.as_str() {
                    "import" if wrappers.is_empty() => {
                        let import = font_import(
                            &css[range],
                            &css[prelude],
                            self.target,
                            &mut self.imported,
                        );
                        self.imports.extend(import);
                    }
                    "layer" => {
                        if wrappers.is_empty() {
                            self.name_layers(&css[prelude]);
                        }
                        out.push(format!("{};", closed(css[range].trim())));
                    }
                    // `@charset`, `@namespace` and the like are the source document's.
                    _ => {}
                },
                Part::Declaration { .. } => {}
            }
        }
        out
    }

    /// One at-rule with a block, as it is brought along; None for one that is not.
    fn at_rule(
        &mut self,
        css: &str,
        at: &str,
        head: Range<usize>,
        prelude: Range<usize>,
        body: Range<usize>,
        wrappers: &[&str],
    ) -> Option<String> {
        // A string left open before the block ended with its line in the source. Here the
        // block follows on the same line, and would be more of the string.
        let head_text = closed(css[head.clone()].trim());
        match at {
            at if GROUPS.contains(&at) => {
                if at == "layer" && wrappers.is_empty() {
                    self.name_layers(&css[prelude]);
                }
                let mut inside = wrappers.to_vec();
                inside.push(&head_text);
                let rules = self.rules(&css[body.clone()], &inside);
                // A layer without rules still has its place among the layers.
                if rules.is_empty() {
                    return (at == "layer").then(|| format!("{head_text} {{}}"));
                }
                let rules: Vec<String> = rules.iter().map(|rule| format!("  {rule}")).collect();
                Some(format!("{head_text} {{\n{}\n}}", rules.join("\n")))
            }
            at if KEYFRAMES.contains(&at) => {
                // Always under another name: the deck's own keyframes of the same name are
                // neither replaced by these nor replace them. One without a name is none.
                let name = &css[prelude.clone()];
                let first = toks(name).into_iter().find(|tok| !blank(&tok.token))?;
                if !matches!(first.token, Token::Ident(_) | Token::QuotedString(_)) {
                    return None;
                }
                let mut edits = Vec::new();
                self.renames.keyframes.in_value(
                    &name[first.range.clone()],
                    first.range.start,
                    Names::All,
                    &mut edits,
                );
                let name = apply(name, edits);
                Some(format!(
                    "{}{} {}",
                    &css[head.start..prelude.start],
                    closed(name.trim_end()),
                    block(&css[body.clone()])
                ))
            }
            "font-face" | "property" => {
                let defined = self.target.defines(at, &css[prelude], &css[body.clone()]);
                (!defined).then(|| format!("{head_text} {}", block(&css[body])))
            }
            // `@page`, `@view-transition`, `@counter-style`, `@scope` and what else there is
            // style the page or cannot be scoped: they stay behind.
            _ => None,
        }
    }

    /// Notes the layers a `@layer` rule with this prelude names.
    fn name_layers(&mut self, prelude: &str) {
        for name in prelude.split(',').map(str::trim) {
            // What is written into the block as a layer's name is one: `base`, `theme.dark`.
            let toks = toks(name);
            let named = !toks.is_empty()
                && toks
                    .iter()
                    .all(|tok| matches!(tok.token, Token::Ident(_) | Token::Delim('.')));
            if named && self.layered.insert(name.to_string()) {
                self.layers.push(name.to_string());
            }
        }
    }
}

/// Whether one of the tokens `selector` (of `text`) names the rule it is nested in, with `&`,
/// at whatever depth.
fn names_parent(selector: &[Tok], text: &str) -> bool {
    let (Some(first), Some(last)) = (selector.first(), selector.last()) else {
        return false;
    };
    let mut found = Vec::new();
    parent_names(&text[first.range.start..last.range.end], 0, &mut found);
    !found.is_empty()
}

/// The selectors `nested` of a rule nested in a rule for the page, as those of a rule of its
/// own. `pages` are the page's selectors as written, one (`single`) or a list: `h1` in
/// `.deck` becomes `.deck h1`, in `html, body` it becomes `:is(html, body) h1`, and where the
/// rule names the page itself (`&.dark h1`) the page's selectors stand in `:is()` for the `&`.
/// None when one of them is nothing, or when they would come to more than `room`.
fn unnested_selectors(pages: &str, single: bool, nested: &str, room: usize) -> Option<String> {
    let list = format!(":is({pages})");
    let page = if single { pages } else { &list };
    let toks = toks(nested);
    let mut out = String::new();
    for selector in toks.split(|tok| matches!(tok.token, Token::Comma)) {
        let mut words = selector.iter().filter(|tok| !blank(&tok.token));
        let first = words.next()?;
        let last = words.next_back().unwrap_or(first);
        let text = &nested[first.range.start..last.range.end];
        let mut parents = Vec::new();
        parent_names(text, 0, &mut parents);
        // One that never names the page, or starts with a combinator, starts at the page.
        let relative = matches!(first.token, Token::Delim('>' | '+' | '~'));
        let starts = parents.is_empty() || relative;
        let length = text.len() + parents.len() * list.len() + page.len() + 3;
        if out.len() + length > room {
            return None;
        }
        if !out.is_empty() {
            out.push_str(", ");
        }
        if starts {
            out.push_str(page);
            out.push(' ');
        }
        let edits = parents.into_iter().map(|range| (range, list.clone()));
        out.push_str(&apply(text, edits.collect()));
    }
    Some(out)
}

/// Whether a rule for the page sets `property` on the pasted slides (see [`INHERITED`]).
fn inherits(property: &str) -> bool {
    let lower = property.to_ascii_lowercase();
    INHERITED.contains(&lower.as_str())
        || INHERITED_PREFIXES
            .iter()
            .any(|prefix| lower.starts_with(prefix))
}

/// The declarations of a rule for the page that a slide inherits (see [`INHERITED`]), as the
/// declarations of a rule for the pasted slides. None is `!important` there: on the page they
/// lost to every rule for the slide itself.
fn inherited(body: &str) -> String {
    let declarations: Vec<String> = parts(body, false)
        .into_iter()
        .filter_map(|part| match part {
            Part::Declaration { name, value } if inherits(&body[name.clone()]) => {
                let value = unimportant(body[value].trim());
                Some(format!("{}: {};", &body[name], closed(value)))
            }
            _ => None,
        })
        .collect();
    declarations.join(" ")
}

/// Whether a declaration has an element take the value of the page it is in: `inherit`, or
/// for what is inherited anyway `unset` and `revert`, of something a rule for the page sets
/// on the pasted slides (see [`INHERITED`]).
fn from_page(property: &str, value: &str) -> bool {
    let value = unimportant(value.trim());
    let background = property.to_ascii_lowercase().starts_with("background");
    let keywords: &[&str] = if background {
        &["inherit"]
    } else {
        &["inherit", "unset", "revert"]
    };
    inherits(property)
        && keywords
            .iter()
            .any(|keyword| value.eq_ignore_ascii_case(keyword))
}

/// A rule's block as it is for the pasted slide itself, when that is not all of it: without
/// the declarations that have the slide take a value from the page (see [`from_page`]). In its
/// own deck that was the value of the stylesheet's page, which the rules for the page set on
/// the pasted slide; in another deck it would be the value of that deck's page.
fn without_page_values(body: &str) -> Option<String> {
    let mut edits = Vec::new();
    for part in parts(body, false) {
        let Part::Declaration { name, value } = part else {
            continue;
        };
        if !from_page(&body[name.clone()], &body[value.clone()]) {
            continue;
        }
        // With the `;` after it, and the space up to what follows.
        let end = body[value.end..]
            .strip_prefix(';')
            .map_or(value.end, |rest| body.len() - rest.trim_start().len());
        edits.push((name.start..end, String::new()));
    }
    (!edits.is_empty()).then(|| apply(body, edits))
}

/// A declaration's value without the `!important` after it.
fn unimportant(value: &str) -> &str {
    let toks = toks(value);
    let mut words = toks.iter().rev().filter(|tok| !blank(&tok.token));
    let important = matches!(
        words.next().map(|tok| &tok.token),
        Some(Token::Ident(word)) if word.eq_ignore_ascii_case("important")
    );
    match words.next() {
        Some(bang) if important && matches!(bang.token, Token::Delim('!')) => {
            value[..bang.range.start].trim_end()
        }
        _ => value,
    }
}

/// The CSS of the block of pasted styles for the stylesheet `styles` (a deck's
/// [`own_styles`]), whose [`hash`] is `hash`: the whole stylesheet, every rule scoped to the
/// class [`scope_class`] gives. Nothing is left out for the slides at hand, so no slide of
/// that deck pasted later lacks a rule. `target` says what the deck it is for defines already.
///
/// In order, the block holds:
/// - the stylesheet's `@import` rules for web fonts (see [`FONT_HOSTS`]) that the deck does
///   not load itself. Every other stylesheet it loads stays behind: one next to the source
///   deck, and one from anywhere else on the web, whose rules would style the whole deck;
/// - the reset: `all: revert` on the pasted slides and their `::before` and `::after`, which
///   takes the deck's own `.slide { … }` rules off them (the block comes after the deck's
///   styles). `box-sizing: border-box`, which the player runtime sets on everything at no
///   weight, is set again;
/// - the page's defaults: what a slide inherits from a page that sets nothing (see
///   [`PAGE_DEFAULTS`]), set on the pasted slides, so that they take none of it from the page
///   of the deck they are in;
/// - the rules for the page (`:root`, `html`, `body`, `.deck`), as rules for the pasted
///   slides holding what a slide inherits from the page (see [`INHERITED`]), inside the
///   `@media` or other group they were in. They come before all other rules and weigh one
///   class, so every rule for a slide wins over them, as it did over what the slide
///   inherited. Among themselves they are in the order in which they counted for a slide
///   (see [`Rank`]): `html` before `body` before `.deck`, then the lighter selector before
///   the heavier, then as the stylesheet has them;
/// - every other rule, in the stylesheet's order:
///   - a style rule's selectors each weigh one class more: `.slide.active .word` becomes
///     `.slide.pasted-3f9a2c.active .word`, and one that names no slide, `.card:hover`, becomes
///     `.pasted-3f9a2c.card:hover, .pasted-3f9a2c .card:hover` (the pasted slide itself, or
///     in it). What a selector says of the page before that (`html[data-slop-static] .word`)
///     stays. What a selector selects next to a pasted slide is tied to the class at no
///     weight, so it is a pasted slide too: `section + section` becomes
///     `section.pasted-3f9a2c + section:where(.pasted-3f9a2c)`. A rule that has the slide
///     itself take a value from the page (`* { font: inherit }`) is written twice: for the
///     slide without that, for what is in it whole. Classes are renamed with the hash unless
///     the app gives them a meaning or the stylesheet reads the `class` attribute (see
///     [`renames_classes`]). Selectors of a view transition's pseudo-elements and of the
///     page's own (`body::before`) are dropped;
///   - the rules nested in a style rule stay in it, kept to the pasted slides (see
///     [`Scoper::nested_edits`]); those nested in a rule for the page become rules of their
///     own (see [`Scoper::unnested`]);
///   - `@media`, `@supports`, `@container`, `@layer` and `@starting-style` hold rules scoped
///     the same way; `@layer a, b;` is kept;
///   - `@keyframes` are renamed with the hash, and so is their name in `animation`,
///     `animation-name` and custom properties of the rules (see [`keyframes`], and [`Names`]
///     for which words are names);
///   - `@font-face` and `@property` are kept unless the deck defines that family or property;
///   - every other at-rule (`@charset`, `@namespace`, `@page`, `@view-transition`,
///     `@counter-style`, `@scope`, unknown ones) is dropped, as is a second `@import` of one
///     address and a rule with a selector that is none.
///
/// Ids in selectors stay as they are. Whatever the stylesheet leaves open (a block, a string,
/// a comment, at its end or before a block) is closed, so what follows in the block and
/// after it in the deck is safe. A stylesheet nested too deep to be read (see
/// [`MAX_NESTING`]) gives the block of an empty one. The rules are indented for a `<style>`
/// in `<head>`; [`html::insert_pasted_block`] writes them. What comes out holds for
/// [`is_scoped`].
pub fn scope(styles: &str, hash: &str, target: &TargetFacts) -> String {
    let styles = if too_deep(styles) { "" } else { styles };
    let mut keyframes = Vec::new();
    keyframes_in(styles, &mut keyframes, &mut HashSet::new());
    let mut scoper = Scoper {
        class: scope_class(hash),
        renames: Renames {
            keyframes: Suffix::on(hash, &keyframes),
            classes: (!reads_class_attribute(styles)).then_some(true),
        },
        target,
        imports: Vec::new(),
        imported: HashSet::new(),
        hoisted: Vec::new(),
        layers: Vec::new(),
        layered: HashSet::new(),
        hoisted_in_layer: false,
        budget: styles.len() * 8 + (1 << 16),
    };
    let rules = scoper.rules(styles, &[]);
    let slides = scoper.slides();
    let mut lines = std::mem::take(&mut scoper.imports);
    if scoper.hoisted_in_layer && !scoper.layers.is_empty() {
        lines.push(format!("@layer {};", scoper.layers.join(", ")));
    }
    lines.push(format!(
        "{slides}, {slides}::before, {slides}::after {{ all: revert; box-sizing: border-box; }}"
    ));
    let defaults: Vec<String> = PAGE_DEFAULTS
        .iter()
        .map(|property| format!("{property}: initial;"))
        .collect();
    lines.push(format!("{slides} {{ {} }}", defaults.join(" ")));
    // Stable: rules of one rank stay in the stylesheet's order.
    scoper.hoisted.sort_by_key(|(rank, _)| *rank);
    lines.extend(scoper.hoisted.drain(..).map(|(_, rule)| rule));
    lines.extend(rules);
    indented(&lines)
}

/// Rules as a block of pasted styles has them: one after the other, each indented for a
/// `<style>` in `<head>`.
fn indented(rules: &[String]) -> String {
    let lines: Vec<String> = rules.iter().map(|rule| format!("{INDENT}{rule}")).collect();
    lines.join("\n")
}

/// What the stylesheet `styles` sets up for the whole page that `target` lacks, as a block of
/// pasted styles holds it: first its `@import` rules for web fonts (see [`FONT_HOSTS`]), then
/// its `@font-face` and `@property` rules, those in a `@media` or other group inside it.
/// Either is empty when there is none.
///
/// A block leaves these out when the deck it is made for defines them itself (see [`scope`]).
/// Slides that are copied on from that deck bring the block as it is, into a deck that may
/// define none of them: what the block leaned on is in the styles of the deck it comes from,
/// and this takes it from there. [`with_page_rules`] puts it into the block; [`completed`]
/// does both.
pub fn page_rules(styles: &str, target: &TargetFacts) -> (String, String) {
    if too_deep(styles) {
        return (String::new(), String::new());
    }
    let mut imports = Vec::new();
    let rules = page_rules_in(styles, target, true, &mut imports, &mut HashSet::new());
    (indented(&imports), indented(&rules))
}

fn page_rules_in(
    css: &str,
    target: &TargetFacts,
    top: bool,
    imports: &mut Vec<String>,
    imported: &mut HashSet<String>,
) -> Vec<String> {
    let mut rules = Vec::new();
    for part in parts(css, true) {
        match part {
            Part::Rule {
                at: Some(at),
                head,
                prelude,
                body,
                ..
            } => {
                let head = closed(css[head].trim());
                if GROUPS.contains(&at.as_str()) {
                    let inside = page_rules_in(&css[body], target, false, imports, imported);
                    if !inside.is_empty() {
                        rules.push(format!("{head} {{ {} }}", inside.join(" ")));
                    }
                } else if ["font-face", "property"].contains(&at.as_str())
                    && !target.defines(&at, &css[prelude], &css[body.clone()])
                {
                    rules.push(format!("{head} {}", block(&css[body])));
                }
            }
            Part::Statement { at, range, prelude } if top && at == "import" => {
                imports.extend(font_import(&css[range], &css[prelude], target, imported));
            }
            _ => {}
        }
    }
    rules
}

/// The CSS of a block of pasted styles with `imports` and `rules` (see [`page_rules`]) put
/// into it: the imports before everything else, where alone a browser takes them, the rules
/// at the end. Either may be empty.
pub fn with_page_rules(block_css: &str, imports: &str, rules: &str) -> String {
    let parts = [imports, block_css, rules];
    let parts: Vec<&str> = parts
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect();
    parts.join("\n")
}

/// The CSS of a block of pasted styles as it goes on into another deck: with the web fonts,
/// `@font-face` and `@property` rules of `styles` (the own styles of the deck the block comes
/// from, see [`own_styles`]) that neither the block itself nor `target`, the deck it goes
/// into, defines (see [`page_rules`]). Bring the assets of what comes out, as for any block.
pub fn completed(block_css: &str, styles: &str, target: &TargetFacts) -> String {
    let defined = target.clone().with(block_css);
    let (imports, rules) = page_rules(styles, &defined);
    with_page_rules(block_css, &imports, &rules)
}

/// Whether `block_css` is what a block of pasted styles for `class` may hold: nothing in it
/// styles anything but the slides that carry the class and what is in them, and nothing in
/// it ends the block. [`scope`] gives nothing else; a block from a clipboard or from a deck
/// someone sent may be anything, and is written into a deck only when this holds. It does
/// when all of these do:
/// - it is nested no deeper than this module reads (see [`MAX_NESTING`]), every block,
///   string and comment in it is closed, and it holds neither `</style` nor
///   `slopslide:pasted`, the mark of a block's comments;
/// - its `@import` rules load web fonts (see [`FONT_HOSTS`]);
/// - every style rule in it, also in `@media` and the other grouping rules, is tied to the
///   class in each of its selectors, the way [`scope`] ties them: by `.class` in a compound
///   of its own (`.slide.class h1`, `.class.card`, `:where(.slide).class`), with nothing
///   after that going on to what is next to that element, unless that is tied too
///   (`section.class + section:where(.class)`);
/// - the rules nested in those select what their rule selects or something in it, or are
///   tied to the class themselves (see [`Scoper::nested_edits`]);
/// - besides, it holds only `@keyframes`, `@font-face`, `@property` and `@layer`.
pub fn is_scoped(block_css: &str, class: &str) -> bool {
    !too_deep(block_css)
        && html::find_ci(block_css, 0, "</style").is_none()
        && html::find_ci(block_css, 0, "slopslide:pasted").is_none()
        && balanced(block_css)
        && rules_scoped(block_css, class)
}

/// Whether the rules of `css` (a block of pasted styles, or what a grouping rule in it holds)
/// are scoped to `class` (see [`is_scoped`]).
fn rules_scoped(css: &str, class: &str) -> bool {
    parts(css, true).into_iter().all(|part| match part {
        Part::Rule {
            at: None,
            prelude,
            body,
            ..
        } => selectors_scoped(&css[prelude], class, false) && nested_scoped(&css[body], class),
        Part::Rule {
            at: Some(at), body, ..
        } => match at.as_str() {
            at if GROUPS.contains(&at) => rules_scoped(&css[body], class),
            at => KEYFRAMES.contains(&at) || ["font-face", "property"].contains(&at),
        },
        Part::Statement { at, prelude, .. } => match at.as_str() {
            "import" => import_address(&css[prelude]).is_some_and(|address| loads_fonts(&address)),
            at => at == "layer",
        },
        Part::Declaration { .. } => true,
    })
}

/// Whether the rules nested in a rule's block `body` stay with what the rule selects, or are
/// scoped to `class` themselves (see [`is_scoped`]).
fn nested_scoped(body: &str, class: &str) -> bool {
    parts(body, false).into_iter().all(|part| match part {
        Part::Rule {
            at: None,
            prelude,
            body: inner,
            ..
        } => selectors_scoped(&body[prelude], class, true) && nested_scoped(&body[inner], class),
        Part::Rule {
            at: Some(at),
            body: inner,
            ..
        } => GROUPS.contains(&at.as_str()) && nested_scoped(&body[inner], class),
        _ => true,
    })
}

/// Whether each selector of the list `prelude` is scoped to `class`: what it selects is an
/// element that carries the class, or is in one (see [`Reach`]). One of a `nested` rule may
/// instead stay with the rule it is nested in (see [`contained`]).
fn selectors_scoped(prelude: &str, class: &str, nested: bool) -> bool {
    let toks = toks(prelude);
    let mut selectors = toks.split(|tok| matches!(tok.token, Token::Comma));
    selectors.all(|selector| {
        let Some(compounds) = compounds(selector, prelude, nested) else {
            return false;
        };
        if nested && contained(&compounds, names_parent(selector, prelude)) {
            return true;
        }
        let reach = compounds.iter().fold(Reach::Out, |reach, compound| {
            // Tied by the class itself, or by a `:where()` of selectors that are.
            let lists = || compound.lists.iter();
            let tied = compound.has_class(class)
                || lists().any(|list| selectors_scoped(&prelude[list.clone()], class, false));
            reach.after(compound, tied)
        });
        reach != Reach::Out
    })
}

/// The pieces of a `class` attribute's value: its classes, and the white space between them.
fn class_pieces(value: &str) -> impl Iterator<Item = &str> {
    let mut rest = value;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let space = first.is_ascii_whitespace();
        let end = rest
            .find(|c: char| c.is_ascii_whitespace() != space)
            .unwrap_or(rest.len());
        let (piece, after) = rest.split_at(end);
        rest = after;
        Some(piece)
    })
}

/// The markup of a slide (its `<section>` first) fitted to the block of pasted styles for
/// `hash`, which [`scope`] made of the slide's own deck's styles:
/// - its `<section>` gets the class [`scope_class`] gives, right after `slide`, however the
///   attribute is quoted;
/// - with `renaming` (see [`renames_classes`]), every class of every element in it gets the
///   hash for a suffix, as in the block; classes the app gives a meaning to keep their name;
/// - the `keyframes` (see [`keyframes`]) named in inline styles, in `animation`,
///   `animation-name` and custom properties, get the suffix too;
/// - a `<style>` in the slide (an inline SVG's) has its selectors' classes and the keyframes
///   it names renamed the same way. Its rules are not scoped: they were the slide's before.
///
/// What a `<script>` in the slide does with a class by its name is not followed. An inline
/// style or a `<style>` nested too deep to be read (see [`MAX_NESTING`]) is left as it is.
///
/// A slide that carries a class of pasted styles already is left as it is: it was pasted
/// before and brings the block it was styled by. [`release`] undoes this.
pub fn adopt(slide: &str, hash: &str, renaming: bool, keyframes: &[String]) -> String {
    if html::pasted_class(slide).is_some() {
        return slide.to_string();
    }
    let class = scope_class(hash);
    // A section without classes gets the attribute.
    let section = slide
        .find('<')
        .and_then(|at| html::parse_tag(slide, at))
        .filter(|tag| !tag.closing);
    let Some(section) = section else {
        return slide.to_string();
    };
    let classless;
    let slide = match section.attr("class") {
        Some(attr) if attr.range.len() > attr.raw_name().len() => slide,
        _ => {
            let at = section.name_end;
            classless = format!("{} class=\"{class}\"{}", &slide[..at], &slide[at..]);
            &classless
        }
    };
    let renames = Renames {
        keyframes: Suffix::on(hash, keyframes),
        classes: renaming.then_some(true),
    };
    let adopted = html::rewrite_attrs(slide, |element, attr| {
        if attr.is("class") {
            let mut out = String::with_capacity(attr.value.len() + class.len() + 1);
            // Whether the section still is to get its class.
            let mut wanted =
                element == 0 && !attr.value.split_ascii_whitespace().any(|c| c == class);
            for piece in class_pieces(attr.value) {
                out.push_str(piece);
                if piece.starts_with(|c: char| c.is_ascii_whitespace()) {
                    continue;
                }
                if renaming && !exempt(piece) {
                    out.push('-');
                    out.push_str(hash);
                }
                if wanted && piece == "slide" {
                    out.push(' ');
                    out.push_str(&class);
                    wanted = false;
                }
            }
            if wanted {
                let space = out.is_empty() || out.ends_with(|c: char| c.is_ascii_whitespace());
                out.push_str(if space { "" } else { " " });
                out.push_str(&class);
            }
            Some(out)
        } else if attr.is("style") && !keyframes.is_empty() {
            Some(renames.keyframes.inline_style(attr.value))
        } else {
            None
        }
    });
    renames.in_slide_styles(&adopted)
}

/// The markup of a slide taken off the block of pasted styles for `hash` (the six digits of
/// the class it carries, see [`html::pasted_class`] and [`hash_of`]), for it to take the
/// deck's own style: the class goes from its `<section>`, and the hash from the end of every
/// class and of every keyframes name, in inline styles and in the slide's own `<style>`
/// elements as on its elements. It is [`adopt`] undone: what `adopt`
/// made of a slide comes back as it was, except that a `class` attribute `adopt` had to put
/// in quotes keeps them. The block stays; see [`html::prune_pasted_blocks`].
pub fn release(slide: &str, hash: &str) -> String {
    let class = scope_class(hash);
    let ending = format!("-{hash}");
    let renames = Renames {
        keyframes: Suffix { hash, names: None },
        classes: Some(false),
    };
    let released = html::rewrite_attrs(slide, |element, attr| {
        if attr.is("class") {
            let mut out = String::with_capacity(attr.value.len());
            // Whether the class was taken off without the space before it.
            let mut leading = false;
            for piece in class_pieces(attr.value) {
                if element == 0 && piece == class {
                    // With the one space it was put in with.
                    match out.pop() {
                        Some(_) => {}
                        None => leading = true,
                    }
                } else if std::mem::take(&mut leading)
                    && piece.starts_with(|c: char| c.is_ascii_whitespace())
                {
                    out.push_str(&piece[1..]);
                } else if piece.len() > ending.len()
                    && piece.ends_with(&ending)
                    && !html::is_pasted_class(piece)
                {
                    out.push_str(&piece[..piece.len() - ending.len()]);
                } else {
                    out.push_str(piece);
                }
            }
            Some(out)
        } else if attr.is("style") {
            Some(renames.keyframes.inline_style(attr.value))
        } else {
            None
        }
    });
    renames.in_slide_styles(&released)
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "3f9a2c";
    const P: &str = "pasted-3f9a2c";

    /// `text` with the scope class written `P` and the suffix `-H`, to read the cases by.
    fn short(text: &str) -> String {
        text.replace(P, "P").replace("-3f9a2c", "-H")
    }

    /// The lines of the block for `css` (see [`short`]), for a deck that defines nothing.
    fn lines(css: &str) -> Vec<String> {
        lines_for(css, &TargetFacts::default())
    }

    /// The block for `css` in a deck that defines `target`, checked for what holds of every
    /// block: nothing in it is left open, and nothing in it reaches past its slides.
    fn scoped(css: &str, target: &TargetFacts) -> String {
        let block = scope(css, H, target);
        assert_balanced(&block);
        assert!(is_scoped(&block, P), "not scoped:\n{block}\nfrom:\n{css}");
        block
    }

    /// The same for a deck that defines `target`. The line of the page's defaults, the same
    /// in every block and long, is left out: one test reads it.
    fn lines_for(css: &str, target: &TargetFacts) -> Vec<String> {
        let block = scoped(css, target);
        let mut lines: Vec<String> = block.lines().map(|line| short(line.trim())).collect();
        let reset = lines.iter().position(|line| line == RESET).expect("reset");
        let defaults = lines.remove(reset + 1);
        assert!(defaults.starts_with(DEFAULTS), "{defaults}");
        lines
    }

    const RESET: &str =
        ":where(.slide).P, :where(.slide).P::before, :where(.slide).P::after { all: revert; box-sizing: border-box; }";

    /// How the line after the reset starts: what a slide inherits from a page that sets
    /// nothing.
    const DEFAULTS: &str = ":where(.slide).P { color: initial; font: initial; ";

    /// The lines after the reset: the rules for the page, then the stylesheet's own.
    fn rules(css: &str) -> Vec<String> {
        let lines = lines(css);
        let reset = lines.iter().position(|line| line == RESET).expect("reset");
        lines[reset + 1..].to_vec()
    }

    /// The scoped selectors of the one rule `selector { x: y }` gives; empty when it gives
    /// none.
    fn selectors(selector: &str) -> String {
        let rules = rules(&format!("{selector} {{ x: y }}"));
        match rules.as_slice() {
            [] => String::new(),
            [rule] => rule
                .strip_suffix(" { x: y }")
                .unwrap_or_else(|| panic!("{rule}"))
                .to_string(),
            more => panic!("{selector} gave {more:?}"),
        }
    }

    /// Fails unless every block, string and comment of `css` is closed, and nothing closes
    /// that was not opened.
    fn assert_balanced(css: &str) {
        fn check(text: &str, whole: &str) {
            let toks = toks(text);
            for tok in &toks {
                let raw = &text[tok.range.clone()];
                // A stray `)` or `]` closes nothing, a stray `}` would close the rule around it.
                let stray = matches!(tok.token, Token::CloseCurlyBracket);
                assert!(!stray, "stray {raw:?} in {whole}");
                assert!(tok.closed(), "{raw:?} is left open in {whole}");
                if let Some(inner) = &tok.inner {
                    check(&text[inner.clone()], whole);
                }
            }
            assert_eq!(closers(text), "", "left open in {whole}");
        }
        check(css, css);
    }

    #[test]
    fn a_stylesheet_is_named_by_its_text_white_space_apart() {
        // Pinned: the name is written into decks, so it must never change.
        assert_eq!(hash("a { b: c }"), "40e1b5");
        assert_eq!(hash("\n  a   {\n\tb: c }\r\n"), "40e1b5");
        assert_eq!(hash(".slide { color: red; }"), "bad264");
        assert_ne!(hash("a{b:c}"), "40e1b5");
        assert_eq!(scope_class("40e1b5"), "pasted-40e1b5");
        assert!(html::is_pasted_class(&scope_class(&hash(""))));
        assert_eq!(hash_of("pasted-40e1b5"), Some("40e1b5"));
        assert_eq!(hash_of("pasted-note"), None);
        assert_eq!(hash_of("40e1b5"), None);

        assert_eq!(normalized("  a \n\n {\tb:  c }  "), "a { b: c }");
        assert_eq!(normalized(" \n "), "");
        assert!(same_styles("a { b: c }", "\n  a   {\n\tb: c }\n"));
        assert!(same_styles("", "  \n"));
        assert!(!same_styles("a { b: c }", "a { b: d }"));
        assert!(!same_styles("a { b: c }", "a { b: c } a {}"));
    }

    #[test]
    fn a_decks_own_styles_leave_out_slides_runtime_pasted_blocks_and_comments() {
        let deck = "<html><head>\n<style>\n  /* The design. */\n  .slide { color: red; } /* why */\n</style>\n<!-- <style>.ghost {}</style> -->\n<script>'<style>.fake {}</style>'</script>\n</head><body><main class=\"deck\">\n<section class=\"slide\" id=\"a\"><style>.in-slide {}</style></section>\n</main><style>.late {}</style></body></html>";
        let deck = html::ensure_runtime(deck);
        let deck = html::insert_pasted_block(&deck, P, ".pasted-3f9a2c .x {}").unwrap();
        assert_eq!(own_styles(&deck), "\n  .slide { color: red; } \n\n.late {}");
        assert_eq!(own_styles("<main class=\"deck\"></main>"), "");
        // What a deck hands on is what it takes back: the styles are the same either way.
        let own = own_styles(&deck);
        let taken = html::replace_own_styles(&deck, &own).unwrap();
        assert!(same_styles(&own_styles(&taken), &own));
        assert_eq!(hash(&own_styles(&taken)), hash(&own));
    }

    #[test]
    fn each_style_element_of_a_deck_stays_a_stylesheet_of_its_own() {
        // One for some media is for those media only, and one that is no CSS is none.
        let deck = "<head><style>.slide { background: #111 }</style><style media=\"print\">.slide { background: #fff }</style><style media=\" ALL \">.b {}</style><style media=\"\">.c {}</style><style type=\"text/x-handlebars\">{{#each a}}</style><style TYPE=\" Text/CSS \" MEDIA=\"screen and (min-width: 1px\">.d {}</style><style media=\"print { } .x\">.e {}</style><style media=\"print; .x\">.f {}</style></head><main class=\"deck\"></main>";
        assert_eq!(
            own_styles(deck),
            ".slide { background: #111 }\n@media print {\n.slide { background: #fff }\n}\n.b {}\n.c {}\n@media screen and (min-width: 1px) {\n.d {}\n}"
        );
        assert_eq!(
            rules(&own_styles(deck)),
            [
                ".slide.P { background: #111 }",
                "@media print {",
                ".slide.P { background: #fff }",
                "}",
                ".P.b-H, .P .b-H {}",
                ".P.c-H, .P .c-H {}",
                "@media screen and (min-width: 1px) {",
                ".P.d-H, .P .d-H {}",
                "}",
            ]
        );
        // What one leaves open ends with it: the next is no part of it.
        let deck = "<head><style>.a { margin: 0 </style><style>.b { content: \"x</style><style media=\"print\">.c { color: red</style><style>.d { color: blue }</style></head><main class=\"deck\"></main>";
        assert_eq!(
            own_styles(deck),
            ".a { margin: 0 }\n.b { content: \"x\"}\n@media print {\n.c { color: red}\n}\n.d { color: blue }"
        );
        assert_eq!(
            rules(&own_styles(deck)),
            [
                ".P.a-H, .P .a-H { margin: 0 }",
                ".P.b-H, .P .b-H { content: \"x\"}",
                "@media print {",
                ".P.c-H, .P .c-H { color: red}",
                "}",
                ".P.d-H, .P .d-H { color: blue }",
            ]
        );
        // The last has nothing after it, and stays as it is written.
        let deck = "<head><style>.a { x: y </style><style>.b { content: \"x</style></head><main class=\"deck\"></main>";
        assert_eq!(own_styles(deck), ".a { x: y }\n.b { content: \"x");
        let deck = "<head><style>.b { content: \"x</style></head><main class=\"deck\"></main>";
        assert_eq!(own_styles(deck), ".b { content: \"x");
        // A comment between two parts of a selector leaves them one compound.
        let deck = "<head><style>.btn/* variant */.primary { color: red }</style></head><main class=\"deck\"></main>";
        assert_eq!(own_styles(deck), ".btn/**/.primary { color: red }");
        assert_eq!(
            rules(&own_styles(deck)),
            [".P.btn-H/**/.primary-H, .P .btn-H/**/.primary-H { color: red }"]
        );
    }

    #[test]
    fn selectors_are_tied_to_the_class_at_one_class_of_weight() {
        for (selector, scoped) in [
            // A slide it names is a pasted one, every time it names one.
            (".slide", ".slide.P"),
            (".slide.active .word", ".slide.P.active .word-H"),
            (".slide h1", ".slide.P h1"),
            (".slide::before", ".slide.P::before"),
            (".deck > .slide", ".deck > .slide.P"),
            ("section.slide:nth-child(2)", "section.slide.P:nth-child(2)"),
            (".slide.cover + .slide h1", ".slide.P.cover-H + .slide.P h1"),
            (
                "html[data-slop-static] .slide .word",
                "html[data-slop-static] .slide.P .word-H",
            ),
            // Else what comes first is the pasted slide itself, or in one.
            (".card:hover", ".P.card-H:hover, .P .card-H:hover"),
            (
                ".layout-title h1",
                ".P.layout-title-H h1, .P .layout-title-H h1",
            ),
            (
                ".a > .b ~ .c",
                ".P.a-H > .b-H ~ .c-H, .P .a-H > .b-H ~ .c-H",
            ),
            ("*", "*.P, .P *"),
            ("*::before", "*.P::before, .P *::before"),
            ("section", "section.P, .P section"),
            (
                "section.big > p",
                "section.P.big-H > p, .P section.big-H > p",
            ),
            ("::selection", ".P::selection, .P ::selection"),
            (":focus-visible", ".P:focus-visible, .P :focus-visible"),
            ("#title h1", ".P#title h1, .P #title h1"),
            ("[data-kind]", ".P[data-kind], .P [data-kind]"),
            ("&", ".P&, .P &"),
            // An element that is no section is never the slide.
            ("h1", ".P h1"),
            ("h1.big::before", ".P h1.big-H::before"),
            ("a:hover > span", ".P a:hover > span"),
            (
                "li:nth-child(2n + 1)::marker",
                ".P li:nth-child(2n + 1)::marker",
            ),
            ("svg text", ".P svg text"),
            // What a selector says of the page stays as it is, and is never the slide.
            ("body .lede", "body .P.lede-H, body .P .lede-H"),
            (
                "html[data-slop-static] .word",
                "html[data-slop-static] .P.word-H, html[data-slop-static] .P .word-H",
            ),
            (
                "html:not([data-slop-player]) body.dark h1",
                "html:not([data-slop-player]) body.dark .P h1",
            ),
            (
                ":root.dark .card",
                ":root.dark .P.card-H, :root.dark .P .card-H",
            ),
            (".deck > section", ".deck > section.P, .deck > .P section"),
            (
                "main.deck .card",
                "main.deck .P.card-H, main.deck .P .card-H",
            ),
            // What is next to a pasted slide is one too, at no weight: never a slide of the
            // deck's own.
            (
                "section + section",
                "section.P + section:where(.P), .P section + section",
            ),
            (
                ".deck > * + *",
                ".deck > *.P + *:where(.P), .deck > .P * + *",
            ),
            (".slide ~ *", ".slide.P ~ *:where(.P)"),
            (".slide + .x p", ".slide.P + :where(.P).x-H p"),
            (".slide > .x + .y", ".slide.P > .x-H + .y-H"),
            (".x + .slide + .y", ".x-H + .slide.P + :where(.P).y-H"),
            (".slide + .slide ~ .slide", ".slide.P + .slide.P ~ .slide.P"),
            (
                ".a + .b ~ .c > .d + .e",
                ".P.a-H + :where(.P).b-H ~ :where(.P).c-H > .d-H + .e-H, .P .a-H + .b-H ~ .c-H > .d-H + .e-H",
            ),
            ("* ~ h1::before", "*.P ~ h1:where(.P)::before, .P * ~ h1::before"),
            // The page's selectors in `:is()` are the page as well.
            (
                ":is(html, body) .lede",
                ":is(html, body) .P.lede-H, :is(html, body) .P .lede-H",
            ),
            (":where(:root, main.deck) > h1", ":where(:root, main.deck) > .P h1"),
            (
                ":is(html, .x) .lede",
                ".P:is(html, .x-H) .lede-H, .P :is(html, .x-H) .lede-H",
            ),
            // A comment in a compound is no space: it stays one compound.
            (
                ".deck/**/.wide .lede",
                ".deck/**/.wide .P.lede-H, .deck/**/.wide .P .lede-H",
            ),
            (".a/**/:hover", ".P.a-H/**/:hover, .P .a-H/**/:hover"),
            ("h1/**/.big", ".P h1/**/.big-H"),
            (".a /**/ > /**/ .b", ".P.a-H /**/ > /**/ .b-H, .P .a-H /**/ > /**/ .b-H"),
            // White space and comments in a selector stay.
            (".a   >\t.b", ".P.a-H   >\t.b-H, .P .a-H   >\t.b-H"),
            (
                ".a/* x */.b /* y */ p",
                ".P.a-H/* x */.b-H /* y */ p, .P .a-H/* x */.b-H /* y */ p",
            ),
        ] {
            assert_eq!(selectors(selector), scoped, "{selector}");
        }
    }

    #[test]
    fn every_selector_of_a_list_is_scoped() {
        assert_eq!(
            selectors(".layout-bullets, .layout-stats"),
            ".P.layout-bullets-H, .P .layout-bullets-H, .P.layout-stats-H, .P .layout-stats-H"
        );
        assert_eq!(
            selectors(".slide h1,\n    .slide h2 , h3"),
            ".slide.P h1, .slide.P h2, .P h3"
        );
        assert_eq!(
            selectors("a[title=\"x, y\"], b:is(.c, .d)"),
            ".P a[title=\"x, y\"], .P b:is(.c-H, .d-H)"
        );
    }

    #[test]
    fn classes_in_functional_pseudo_classes_are_renamed_too() {
        for (selector, scoped) in [
            (
                ".a:is(.b, .c > .d):not(.e) .f",
                ".P.a-H:is(.b-H, .c-H > .d-H):not(.e-H) .f-H, .P .a-H:is(.b-H, .c-H > .d-H):not(.e-H) .f-H",
            ),
            (":is(.slide, .x) h1", ".P:is(.slide, .x-H) h1, .P :is(.slide, .x-H) h1"),
            (":where(.a, .b):has(> .c)", ".P:where(.a-H, .b-H):has(> .c-H), .P :where(.a-H, .b-H):has(> .c-H)"),
            ("li:not(.done):nth-child(2 of .item)", ".P li:not(.done-H):nth-child(2 of .item-H)"),
            (".slide:not(.active) .x", ".slide.P:not(.active) .x-H"),
            (".slide:has(.reveal.big)", ".slide.P:has(.reveal.big-H)"),
        ] {
            assert_eq!(selectors(selector), scoped, "{selector}");
        }
    }

    #[test]
    fn attribute_selectors_are_text() {
        for (selector, scoped) in [
            (
                "[data-x=\".a, .b {c}\"] p",
                ".P[data-x=\".a, .b {c}\"] p, .P [data-x=\".a, .b {c}\"] p",
            ),
            ("a[href$=\".pdf\"].doc", ".P a[href$=\".pdf\"].doc-H"),
            (
                ".x[data-state='on'] > .y",
                ".P.x-H[data-state='on'] > .y-H, .P .x-H[data-state='on'] > .y-H",
            ),
            (
                "[id=\"title\"] h1",
                ".P[id=\"title\"] h1, .P [id=\"title\"] h1",
            ),
        ] {
            assert_eq!(selectors(selector), scoped, "{selector}");
        }
    }

    #[test]
    fn classes_the_app_gives_a_meaning_keep_their_name() {
        for class in [
            "slide",
            "active",
            "reveal",
            "reveal-delay-1",
            "reveal-delay-12",
            "notes",
            "narration",
            "deck",
            "deck-section",
            "slop-review",
            "slop-controls",
            "pasted-00ff7a",
            "pasted-note",
        ] {
            assert!(exempt(class), "{class}");
        }
        for class in [
            "reveal-delay-",
            "reveal-delay-x",
            "reveals",
            "slides",
            "eyebrow",
            "Slide",
            "slop",
        ] {
            assert!(!exempt(class), "{class}");
        }
        for (selector, scoped) in [
            (
                ".reveal.reveal-delay-2",
                ".P.reveal.reveal-delay-2, .P .reveal.reveal-delay-2",
            ),
            (".slide.active .reveal", ".slide.P.active .reveal"),
            (".active .word", ".P.active .word-H, .P .active .word-H"),
            (
                ".slide .notes, .slide .narration",
                ".slide.P .notes, .slide.P .narration",
            ),
            (".slide > .slop-review", ".slide.P > .slop-review"),
            (
                ".pasted-00ff7a .x, .pasted-note",
                ".P.pasted-00ff7a .x-H, .P .pasted-00ff7a .x-H, .P.pasted-note, .P .pasted-note",
            ),
            (".deck-section + .slide", ".deck-section + .slide.P"),
        ] {
            assert_eq!(selectors(selector), scoped, "{selector}");
        }
    }

    #[test]
    fn classes_keep_their_names_when_the_stylesheet_reads_the_class_attribute() {
        let css = ".grid [class*=\"col-\"] { x: y }\n.card .title:not(.big) { x: y }\n.slide.dark h1 { x: y }";
        assert!(!renames_classes(css));
        assert_eq!(
            rules(css),
            [
                ".P.grid [class*=\"col-\"], .P .grid [class*=\"col-\"] { x: y }",
                ".P.card .title:not(.big), .P .card .title:not(.big) { x: y }",
                ".slide.P.dark h1 { x: y }",
            ]
        );
        for css in [
            "[class] { x: y }",
            "div[ CLASS ~= 'a' ] { x: y }",
            "p:not([class^=x]) { x: y }",
            "@media print { .a { .b[class|=c] { x: y } } }",
        ] {
            assert!(!renames_classes(css), "{css}");
        }
        for css in [
            ".a { x: y }",
            "[data-class] { x: y }",
            "[classy] { x: y }",
            ".a::before { content: \"[class]\" }",
            ".a { background: url(x[class].png) }",
            "",
        ] {
            assert!(renames_classes(css), "{css}");
        }
    }

    #[test]
    fn rules_for_the_page_become_first_rules_for_the_pasted_slides() {
        let css = ".slide { color: var(--ink); }\n:root { --ink: #111; --font: \"A, B\", serif; margin: 0; }\nhtml, body { height: 100%; background: #000; color: #eee; }\n.deck { font-family: Georgia; width: 10px; }\nmain.deck { letter-spacing: 1px; }\nhtml body { text-align: center; }";
        assert_eq!(
            rules(css),
            [
                ":where(.slide).P { --ink: #111; --font: \"A, B\", serif; }",
                ":where(.slide).P { background: #000; color: #eee; }",
                // `html body` is a rule for `body`: before those for `.deck`.
                ":where(.slide).P { text-align: center; }",
                ":where(.slide).P { font-family: Georgia; }",
                ":where(.slide).P { letter-spacing: 1px; }",
                ".slide.P { color: var(--ink); }",
            ]
        );
        // A rule for the page that sets nothing a slide inherits brings nothing.
        assert_eq!(
            rules("html, body { margin: 0; height: 100%; }"),
            [] as [&str; 0]
        );
    }

    #[test]
    fn a_page_rule_brings_what_a_slide_inherits_and_nothing_important() {
        let css = "body { margin: 0; color: #eee !important; font: 16px/1.4 \"Inter\", sans-serif; font-size: 24px; --x: { a: b }; --y:1px!important; text-decoration: underline; text-overflow: clip; LINE-HEIGHT: 2 ! IMPORTANT ; list-style-type: none; background-image: url(\"a;b.png\"); -webkit-text-stroke-width: 1px; border: 0; cursor: default }";
        assert_eq!(
            rules(css),
            [":where(.slide).P { color: #eee; font: 16px/1.4 \"Inter\", sans-serif; font-size: 24px; --x: { a: b }; --y: 1px; LINE-HEIGHT: 2; list-style-type: none; background-image: url(\"a;b.png\"); -webkit-text-stroke-width: 1px; cursor: default; }"]
        );
        for property in [
            "color",
            "font",
            "font-family",
            "font-variant-numeric",
            "font-feature-settings",
            "line-height",
            "letter-spacing",
            "word-spacing",
            "text-align",
            "text-transform",
            "text-indent",
            "text-shadow",
            "text-rendering",
            "white-space",
            "word-break",
            "overflow-wrap",
            "hyphens",
            "tab-size",
            "quotes",
            "list-style",
            "list-style-position",
            "direction",
            "writing-mode",
            "cursor",
            "visibility",
            "color-scheme",
            "fill",
            "stroke",
            "-webkit-font-smoothing",
            "-moz-osx-font-smoothing",
            "-webkit-text-stroke",
            "accent-color",
            "caret-color",
            "background",
            "background-color",
            "--anything",
            "Color",
        ] {
            assert!(inherits(property), "{property}");
        }
        for property in [
            "margin",
            "padding",
            "text-decoration",
            "text-overflow",
            "stroke-width",
            "fill-opacity",
            "width",
            "display",
            "overflow",
            "border-color",
            "colors",
        ] {
            assert!(!inherits(property), "{property}");
        }
    }

    #[test]
    fn a_page_rule_with_a_condition_keeps_it_at_no_weight() {
        assert_eq!(
            rules("html[data-theme=\"dark\"] body { color: white; }\n:root.dark { --bg: #000; }\nbody:has(.x) { color: red; }"),
            [
                ":where(:root.dark) :where(.slide).P { --bg: #000; }",
                ":where(body:has(.x)) :where(.slide).P { color: red; }",
                ":where(html[data-theme=\"dark\"] body) :where(.slide).P { color: white; }",
            ]
        );
    }

    #[test]
    fn rules_for_the_page_count_as_they_did_for_a_slide() {
        // The nearest element that set a value gave it to the slide, wherever its rule stood.
        assert_eq!(
            rules(".deck { color: red } body { color: blue } html { color: green } main { color: gray }"),
            [
                ":where(.slide).P { color: green; }",
                ":where(.slide).P { color: blue; }",
                ":where(.slide).P { color: gray; }",
                ":where(.slide).P { color: red; }",
            ]
        );
        // On one element the heavier selector won, then the later rule.
        assert_eq!(
            rules("html:not([data-nope]) body { color: red } body { color: blue } body { color: gray } html body#b { color: pink } :root:is(html, #x) { color: navy } :root { color: teal }"),
            [
                ":where(.slide).P { color: teal; }",
                ":where(:root:is(html, #x)) :where(.slide).P { color: navy; }",
                ":where(.slide).P { color: blue; }",
                ":where(.slide).P { color: gray; }",
                ":where(html:not([data-nope]) body) :where(.slide).P { color: red; }",
                ":where(html body#b) :where(.slide).P { color: pink; }",
            ]
        );
        // Each selector of a list stands where it counts: `html` here loses to the later
        // `body`, `body.dark` wins over it.
        assert_eq!(
            rules("html, body.dark { color: red } body { color: blue }"),
            [
                ":where(.slide).P { color: red; }",
                ":where(.slide).P { color: blue; }",
                ":where(body.dark) :where(.slide).P { color: red; }",
            ]
        );
        // Selectors that hold of every page are one rule, where the last of them counts.
        assert_eq!(
            rules("html, body, :root, .deck, html { color: red } main { color: blue } body { color: gray }"),
            [
                ":where(.slide).P { color: gray; }",
                ":where(.slide).P { color: blue; }",
                ":where(.slide).P { color: red; }",
            ]
        );
        // In a group they stand among the others the same way.
        assert_eq!(
            rules(
                "body { color: blue } @media print { html { color: red } .deck { color: gray } }"
            ),
            [
                "@media print { :where(.slide).P { color: red; } }",
                ":where(.slide).P { color: blue; }",
                "@media print { :where(.slide).P { color: gray; } }",
            ]
        );
        // What a selector weighs: ids, then classes, attributes and pseudo-classes, then
        // elements; `:where()` nothing, `:is()`, `:not()` and `:has()` their heaviest.
        for (selector, weight) in [
            ("html", [0, 0, 1]),
            ("*", [0, 0, 0]),
            (":root", [0, 1, 0]),
            ("html body main.deck", [0, 1, 3]),
            ("body#b.c[d]:hover::before", [1, 3, 2]),
            (":where(#a, .b) c", [0, 0, 1]),
            (":is(#a, .b c):not(.d, e):has(> f g)", [1, 1, 2]),
            ("li:nth-child(2n + 1 of .a.b, c)", [0, 3, 1]),
            ("a:nth-child(2)", [0, 1, 1]),
            ("&", [0, 0, 0]),
        ] {
            let toks = toks(selector);
            let compounds = compounds(&toks, selector, false).expect(selector);
            let sum = compounds.iter().fold([0; 3], |sum, c| add(sum, c.weight));
            assert_eq!(sum, weight, "{selector}");
        }
    }

    #[test]
    fn rules_nested_in_a_rule_for_the_page_become_rules_of_their_own() {
        for (css, scoped) in [
            (
                ".deck { color: rgb(1,2,3); .slide { padding: 40px } h1 { color: red } }",
                vec![
                    ":where(.slide).P { color: rgb(1,2,3); }",
                    ".deck .slide.P { padding: 40px }",
                    ".deck .P h1 { color: red }",
                ],
            ),
            ("body { h1 { color: red } }", vec!["body .P h1 { color: red }"]),
            (
                "main.deck { > section, .card:hover { x: y } }",
                vec!["main.deck > section.P, main.deck > .P section, main.deck .P.card-H:hover, main.deck .P .card-H:hover { x: y }"],
            ),
            // What the page has to be like for the rule stays.
            (
                "html.dark { h1 { color: white } }",
                vec!["html.dark .P h1 { color: white }"],
            ),
            // A rule for the page nested in one is one still.
            (
                "html { body { .deck { h1 { x: y } color: red } color: blue } }",
                vec![
                    ":where(.slide).P { color: blue; }",
                    ":where(.slide).P { color: red; }",
                    "html body .deck .P h1 { x: y }",
                ],
            ),
            // The page named with `&`, and a list of selectors for it, stand in `:is()`.
            (
                "html, body { margin: 0; h1, .big { color: red } &.dark h2 { color: white } > main p { x: y } }",
                vec![
                    ":is(html, body) .P h1, :is(html, body) .P.big-H, :is(html, body) .P .big-H { color: red }",
                    ":is(html, body).dark .P h2 { color: white }",
                    ":is(html, body) > main .P p { x: y }",
                ],
            ),
            (
                ".deck { & > .slide { x: y } .x:not(&) { x: y } }",
                vec![
                    ":is(.deck) > .slide.P { x: y }",
                    ".P.x-H:not(:is(.deck)), .P .x-H:not(:is(.deck)) { x: y }",
                ],
            ),
            // In a list with selectors for the slides, those keep the rule in them.
            (
                ":root, .dark { --bg: #000; h1 { color: red } }",
                vec![
                    ":where(.slide).P { --bg: #000; }",
                    ".P.dark-H, .P .dark-H { --bg: #000; h1 { color: red } }",
                    ":root .P h1 { color: red }",
                ],
            ),
            // A grouping rule holds the rule for the page.
            (
                ":root { --a: 1; @media (min-width: 900px) { --a: 2 } }",
                vec![
                    ":where(.slide).P { --a: 1; }",
                    "@media (min-width: 900px) { :where(.slide).P { --a: 2; } }",
                ],
            ),
            (
                "html, body { @supports (x: y) { color: blue; .k { x: y } @media print { color: red } } }",
                vec![
                    "@supports (x: y) { :where(.slide).P { color: blue; } }",
                    "@supports (x: y) { @media print { :where(.slide).P { color: red; } } }",
                    "@supports (x: y) {",
                    ":is(html, body) .P.k-H, :is(html, body) .P .k-H { x: y }",
                    "}",
                ],
            ),
            // What is left open is closed, what is no rule of the page's goes.
            (
                "body { h1 { color: red",
                vec!["body .P h1 { color: red}"],
            ),
            ("body { @scope (main) { h1 { x: y } } @page { margin: 0 } , { x: y } }", vec![]),
        ] {
            assert_eq!(rules(css), scoped, "{css}");
        }
        // A stylesheet written to grow with every rule taken out of its page is cut short.
        let pages = "html,".repeat(20_000) + "html";
        let nested = "a{x:y}".repeat(20_000);
        let block = scoped(&format!("{pages} {{ {nested} }}"), &TargetFacts::default());
        assert!(
            block.len() < 16 * (pages.len() + nested.len()),
            "{}",
            block.len()
        );
        let parents = "&".repeat(20_000);
        let block = scoped(
            &format!("{pages} {{ {parents} {{ x: y }} }}"),
            &TargetFacts::default(),
        );
        assert!(block.len() < 4000, "{}", block.len());
    }

    #[test]
    fn a_pasted_slide_inherits_what_a_page_that_sets_nothing_gives() {
        let block = short(&scoped(
            "body { color: red; } .slide { font-size: 2em; }",
            &TargetFacts::default(),
        ));
        let lines: Vec<&str> = block.lines().map(str::trim).collect();
        // After the reset, before the rules for the page, at the weight of both: what the
        // stylesheet's page sets still wins, and so does every rule for a slide.
        assert_eq!(lines[0], RESET);
        assert_eq!(
            lines[1],
            ":where(.slide).P { color: initial; font: initial; letter-spacing: initial; \
             word-spacing: initial; text-align: initial; text-transform: initial; \
             text-indent: initial; text-shadow: initial; text-rendering: initial; \
             white-space: initial; word-break: initial; overflow-wrap: initial; \
             hyphens: initial; tab-size: initial; quotes: initial; list-style: initial; \
             color-scheme: initial; accent-color: initial; caret-color: initial; \
             -webkit-font-smoothing: initial; -webkit-text-stroke: initial; }"
        );
        assert_eq!(lines[2], ":where(.slide).P { color: red; }");
        assert_eq!(lines[3], ".slide.P { font-size: 2em; }");
        // Not what the player and the editor set on the page for the slides in it.
        for kept in [
            "cursor",
            "visibility",
            "direction",
            "writing-mode",
            "background",
        ] {
            assert!(!lines[1].contains(&format!(" {kept}:")), "{kept}");
        }
        // Every one of them is something a rule for the page sets on the slides.
        for property in PAGE_DEFAULTS {
            assert!(inherits(property), "{property}");
        }
    }

    #[test]
    fn what_a_slide_takes_from_the_page_is_left_to_the_rules_for_the_page() {
        // The slide itself says nothing of it, what is in the slide says all.
        assert_eq!(
            rules("* { margin: 0; font: inherit; color: INHERIT !important; }"),
            [
                "*.P { margin: 0; }",
                ".P * { margin: 0; font: inherit; color: INHERIT !important; }"
            ]
        );
        assert_eq!(
            rules(".slide, .card { letter-spacing: unset; --ink: revert; padding: 0 }"),
            [
                ".slide.P, .P.card-H { padding: 0 }",
                ".P .card-H { letter-spacing: unset; --ink: revert; padding: 0 }"
            ]
        );
        // Nothing is left to say for the slide itself.
        assert_eq!(rules(".deck > .slide { color: inherit; }"), [] as [&str; 0]);
        assert_eq!(
            rules(".slide.active, h1 { color: inherit }"),
            [".P h1 { color: inherit }"]
        );
        // Nested rules are for what is in the slide either way.
        assert_eq!(
            rules(".slide { font: inherit; p { color: inherit; } }"),
            [".slide.P { p { color: inherit; } }"]
        );
        // What is not the slide itself keeps it: its pseudo-elements and what is in it take
        // the slide's value, and an element other than a section is never the slide.
        for kept in [
            ".slide::before { color: inherit; }",
            ".slide p { color: inherit; }",
            "h1 { font: inherit; }",
            ".card .title { color: inherit; }",
        ] {
            let rules = rules(kept);
            assert_eq!(rules.len(), 1, "{kept}");
            assert!(rules[0].contains("inherit"), "{kept}");
        }
        // What is not inherited stays, and so does a value that is the slide's own.
        for kept in [
            ".slide { margin: inherit; padding: unset; }",
            ".slide { color: red; font: 1em serif; background: unset; }",
            ".slide { color: inherited; --a: inherit-ish; }",
        ] {
            let rules = rules(kept);
            assert_eq!(rules.len(), 1, "{kept}");
            assert_eq!(rules[0], kept.replace(".slide", ".slide.P"), "{kept}");
        }
        // A page's background shows behind a slide that takes it over.
        assert_eq!(
            rules("body { background: navy; } .slide { background: inherit; color: red; }"),
            [
                ":where(.slide).P { background: navy; }",
                ".slide.P { color: red; }"
            ]
        );
    }

    #[test]
    fn a_selector_list_of_page_and_slides_is_split() {
        assert_eq!(
            rules(":root, .slide, .dark { --bg: #000; color: red; padding: 1px; }\nbody, html, :root { color: blue; }"),
            [
                ":where(.slide).P { --bg: #000; color: red; }",
                ":where(.slide).P { color: blue; }",
                ".slide.P, .P.dark-H, .P .dark-H { --bg: #000; color: red; padding: 1px; }",
            ]
        );
    }

    #[test]
    fn the_pages_own_pseudo_elements_and_view_transitions_stay_behind() {
        for selector in [
            "body::before",
            "html::after",
            ":root::selection",
            "body:before",
            "::view-transition-group(*)",
            "::view-transition-old(root)",
            "::view-transition",
            "html::view-transition-new(hero)",
            "::view-transition-group(*) .x",
        ] {
            assert_eq!(selectors(selector), "", "{selector}");
        }
        // The rest of a list comes along.
        assert_eq!(
            selectors("body::before, .a::before"),
            ".P.a-H::before, .P .a-H::before"
        );
        assert_eq!(
            rules("::view-transition-old(root), :root { color: red; margin: 0 }"),
            [":where(.slide).P { color: red; }"]
        );
    }

    #[test]
    fn a_rule_with_a_selector_that_is_none_is_dropped_whole() {
        for selector in [
            ".a, 50%",
            "> .a",
            ".a >",
            ".a > > .b",
            ".a,, .b",
            ".a,",
            "svg|a",
            ".a; .b",
            ".",
            ".a:",
            ". a",
            "a b c 12px",
            "} .a",
        ] {
            assert_eq!(selectors(selector), "", "{selector}");
        }
        assert_eq!(
            rules(".a { x: y } ; .b { x: y } .c { x: y }"),
            [".P.a-H, .P .a-H { x: y }", ".P.c-H, .P .c-H { x: y }",]
        );
        assert_eq!(rules(".a { x: y } .b"), [".P.a-H, .P .a-H { x: y }"]);
    }

    #[test]
    fn blocks_are_carried_as_they_are_written() {
        let css = ".a::before { content: \"}, {\"; background: url(a,b{c}.png), url( \"d}e.png\" ); }\n.b { content: '/* no comment */'; /* a comment { */ color: red }\n.c{}\n.d {\n      color: red;\n\n      margin: 0\n    }";
        assert_eq!(
            scoped(css, &TargetFacts::default())
                .lines()
                .skip(2)
                .collect::<Vec<_>>()
                .join("\n"),
            "    .pasted-3f9a2c.a-3f9a2c::before, .pasted-3f9a2c .a-3f9a2c::before { content: \"}, {\"; background: url(a,b{c}.png), url( \"d}e.png\" ); }\n    .pasted-3f9a2c.b-3f9a2c, .pasted-3f9a2c .b-3f9a2c { content: '/* no comment */'; /* a comment { */ color: red }\n    .pasted-3f9a2c.c-3f9a2c, .pasted-3f9a2c .c-3f9a2c {}\n    .pasted-3f9a2c.d-3f9a2c, .pasted-3f9a2c .d-3f9a2c {\n      color: red;\n\n      margin: 0\n    }"
        );
    }

    #[test]
    fn nested_rules_stay_in_their_rule_with_their_classes_renamed() {
        let css = "@keyframes pop { to { scale: 1 } }\n.card { color: red; .title { color: blue; &:hover, & > .icon { animation: pop 1s } } @media (min-width: 1px) { .x { animation-name: pop } } a:hover { color: green } --shape: { .not-a-rule: 1 }; @supports (x: y) { & .z { color: red } } }";
        assert_eq!(
            rules(css),
            [
                "@keyframes pop-H { to { scale: 1 } }",
                ".P.card-H, .P .card-H { color: red; .title-H { color: blue; &:hover, & > .icon-H { animation: pop-H 1s } } @media (min-width: 1px) { .x-H { animation-name: pop-H } } a:hover { color: green } --shape: { .not-a-rule: 1 }; @supports (x: y) { & .z-H { color: red } } }",
            ]
        );
    }

    #[test]
    fn rules_nested_in_a_rule_stay_with_the_pasted_slides() {
        for (nested, kept) in [
            // What its rule selects with more said of it, or something in that: as it is.
            ("p { x: y }", "p { x: y }"),
            ("> p + p { x: y }", "> p + p { x: y }"),
            ("& p ~ b { x: y }", "& p ~ b { x: y }"),
            ("&:hover, .dark & { x: y }", "&:hover, .dark-H & { x: y }"),
            (".dark & > b { x: y }", ".dark-H & > b { x: y }"),
            ("& :not(&) { x: y }", "& :not(&) { x: y }"),
            ("> :not(&) { x: y }", "> :not(&) { x: y }"),
            ("@media print { p { x: y } }", "@media print { p { x: y } }"),
            // What is next to it, or anything that only names it: tied to the pasted slides
            // and what is in them, at no weight.
            ("+ p { x: y }", "+ p:where(.P, .P *) { x: y }"),
            ("~ .guest { x: y }", "~ :where(.P, .P *).guest-H { x: y }"),
            ("& + p > b { x: y }", "& + p > b:where(.P, .P *) { x: y }"),
            (".x & ~ p { x: y }", ".x-H & ~ p:where(.P, .P *) { x: y }"),
            (":not(&) { x: y }", ":where(.P, .P *):not(&) { x: y }"),
            (
                "body:has(&) p::before { x: y }",
                "body:has(&) p:where(.P, .P *)::before { x: y }",
            ),
            (
                ":is(&, html) { x: y }",
                ":where(.P, .P *):is(&, html) { x: y }",
            ),
            ("p, + p { x: y }", "p, + p:where(.P, .P *) { x: y }"),
            (
                "@media print { + p { x: y } }",
                "@media print { + p:where(.P, .P *) { x: y } }",
            ),
            (
                "p { + p { x: y } & + b { x: y } }",
                "p { + p:where(.P, .P *) { x: y } & + b:where(.P, .P *) { x: y } }",
            ),
            // What cannot be scoped, or read, goes.
            ("@scope (body) { * { x: y } }", ""),
            (
                "@scope (body) to (p) { * { x: y } } p { x: y }",
                " p { x: y }",
            ),
            ("svg|a { x: y }", ""),
            ("p, > > b { x: y }", ""),
            ("@unknown { p { x: y } }", ""),
            (
                "@media print { @scope (html) { * { x: y } } }",
                "@media print {  }",
            ),
            ("p { @scope (html) { * { x: y } } }", "p {  }"),
        ] {
            let css = format!(".guest {{ color: green; {nested} }}");
            let scoped = format!(".P.guest-H, .P .guest-H {{ color: green; {kept} }}");
            assert_eq!(rules(&css), [scoped], "{nested}");
        }
        // The same in a rule for the slides, for what is in them, and in a group.
        assert_eq!(
            rules(".slide { + .slide { x: y } } h1 { ~ * { x: y } } @media print { .a { :not(&) { x: y } } }"),
            [
                ".slide.P { + :where(.P, .P *).slide { x: y } }",
                ".P h1 { ~ *:where(.P, .P *) { x: y } }",
                "@media print {",
                ".P.a-H, .P .a-H { :where(.P, .P *):not(&) { x: y } }",
                "}",
            ]
        );
    }

    #[test]
    fn grouping_rules_hold_rules_scoped_the_same_way() {
        let css = "@media (min-width: 100px) and (orientation: landscape) {\n  .a { x: y }\n  @supports (display: grid) { h1 { x: y } .slide { x: y } }\n  :root { --a: 1; margin: 0 }\n}\n@media print { :root { --b: 2 } body { margin: 0 } }\n@container card (min-width: 1px) { .a { x: y } }\n@starting-style { .a { opacity: 0 } }\n@supports not (x: y) { }";
        assert_eq!(
            rules(css),
            [
                "@media (min-width: 100px) and (orientation: landscape) { :where(.slide).P { --a: 1; } }",
                "@media print { :where(.slide).P { --b: 2; } }",
                "@media (min-width: 100px) and (orientation: landscape) {",
                ".P.a-H, .P .a-H { x: y }",
                "@supports (display: grid) {",
                ".P h1 { x: y }",
                ".slide.P { x: y }",
                "}",
                "}",
                "@container card (min-width: 1px) {",
                ".P.a-H, .P .a-H { x: y }",
                "}",
                "@starting-style {",
                ".P.a-H, .P .a-H { opacity: 0 }",
                "}",
            ]
        );
    }

    #[test]
    fn layers_keep_their_rules_and_their_order() {
        let css = "@layer reset, base;\n@layer base { .a { x: y } }\n@layer reset { }\n@layer { h1 { x: y } }";
        assert_eq!(
            rules(css),
            [
                "@layer reset, base;",
                "@layer base {",
                ".P.a-H, .P .a-H { x: y }",
                "}",
                "@layer reset {}",
                "@layer {",
                ".P h1 { x: y }",
                "}",
            ]
        );
        // A page rule in a layer goes first with its layer, whose place among the layers
        // is said before it.
        let css = "@layer base { :root { --a: 1 } }\n@layer theme { .a { x: y } }\n@layer theme, base, late;";
        assert_eq!(
            lines(css),
            [
                "@layer base, theme, late;",
                RESET,
                "@layer base { :where(.slide).P { --a: 1; } }",
                "@layer base {}",
                "@layer theme {",
                ".P.a-H, .P .a-H { x: y }",
                "}",
                "@layer theme, base, late;",
            ]
        );
    }

    #[test]
    fn keyframes_are_renamed_where_they_are_defined_and_named() {
        let css = "@keyframes rise { from { opacity: 0; translate: 0 20px } to { opacity: 1 } }\n@-webkit-keyframes \"pop\" { 50% { scale: 1.2 } }\n@media (prefers-reduced-motion: no-preference) { @keyframes spin { to { rotate: 1turn } } }\n.a { animation: 1s rise both, pop 2s 0.1s infinite, slop-reveal 1s; }\n.b { animation-name: \"rise\", none, RISE; animation-duration: 1s; }\n.c { --enter: rise 1s ease; --both: calc(1 * (2px)) spin; --name: \"pop\"; animation: var(--enter); }\n.d { animation: var(--missing, spin) 1s steps(2, rise); transition: rise 1s; background: url(rise.png); content: \"rise\"; -webkit-animation: pop 1s; }\n:root { --anim: rise; }\n@keyframes rise { to { opacity: 1 } }";
        assert_eq!(keyframes(css), ["rise", "pop", "spin"]);
        assert_eq!(
            rules(css),
            [
                ":where(.slide).P { --anim: rise-H; }",
                "@keyframes rise-H { from { opacity: 0; translate: 0 20px } to { opacity: 1 } }",
                "@-webkit-keyframes \"pop-H\" { 50% { scale: 1.2 } }",
                "@media (prefers-reduced-motion: no-preference) {",
                "@keyframes spin-H { to { rotate: 1turn } }",
                "}",
                ".P.a-H, .P .a-H { animation: 1s rise-H both, pop-H 2s 0.1s infinite, slop-reveal 1s; }",
                ".P.b-H, .P .b-H { animation-name: \"rise-H\", none, RISE; animation-duration: 1s; }",
                ".P.c-H, .P .c-H { --enter: rise-H 1s ease; --both: calc(1 * (2px)) spin-H; --name: \"pop-H\"; animation: var(--enter); }",
                ".P.d-H, .P .d-H { animation: var(--missing, spin-H) 1s steps(2, rise); transition: rise 1s; background: url(rise.png); content: \"rise\"; -webkit-animation: pop-H 1s; }",
                "@keyframes rise-H { to { opacity: 1 } }",
            ]
        );
        assert_eq!(keyframes(".a { animation: x 1s }"), [] as [&str; 0]);
        assert_eq!(
            keyframes("@keyframes { } @keyframes 12px { }"),
            [] as [&str; 0]
        );
    }

    #[test]
    fn a_word_that_only_reads_like_the_keyframes_is_left_alone() {
        // In a bracket of a custom property it is a word of that function.
        let css = "@keyframes in { from { opacity: 0 } }\n:root { --tint: color-mix(in srgb, red 50%, blue); --enter: in 1s; --name: in; --names: in, \"in\"; --fall: var(--x, in); --deep: var(--x, calc(in)) [in] {in} }\n.card { background: var(--tint); animation: in 1s; transition: in 1s }";
        assert_eq!(
            rules(css),
            [
                ":where(.slide).P { --tint: color-mix(in srgb, red 50%, blue); --enter: in-H 1s; --name: in-H; --names: in-H, \"in-H\"; --fall: var(--x, in-H); --deep: var(--x, calc(in)) [in] {in}; }",
                "@keyframes in-H { from { opacity: 0 } }",
                ".P.card-H, .P .card-H { background: var(--tint); animation: in-H 1s; transition: in 1s }",
            ]
        );
        // In an animation, a word another part is written with is that part, once.
        let css = "@keyframes ease { to { x: y } }\n@keyframes both { to { x: y } }\n@keyframes infinite { to { x: y } }\n.x { animation: ease 1000s ease; animation: 1s EASE, ease-in ease 1s, steps(2) ease, cubic-bezier(0, 0, 1, 1) 1s ease both both; animation: 2 infinite 1s, infinite infinite; -webkit-animation: both; animation: \"ease\" ease; animation-name: ease, both; --a: ease; --b: ease 1s ease; --c: both ease, ease; --d: ease !important }";
        assert_eq!(
            rules(css),
            [
                "@keyframes ease-H { to { x: y } }",
                "@keyframes both-H { to { x: y } }",
                "@keyframes infinite-H { to { x: y } }",
                ".P.x-H, .P .x-H { animation: ease 1000s ease-H; animation: 1s EASE, ease-in ease-H 1s, steps(2) ease-H, cubic-bezier(0, 0, 1, 1) 1s ease-H both both-H; animation: 2 infinite-H 1s, infinite infinite-H; -webkit-animation: both; animation: \"ease-H\" ease; animation-name: ease-H, both-H; --a: ease-H; --b: ease 1s ease-H; --c: both ease, ease-H; --d: ease !important }",
            ]
        );
        // The same in a slide's inline styles, and back.
        let slide = "<section class=\"slide\" style=\"animation: ease 1s ease; --tint: color-mix(in srgb, red, blue); --name: in\"></section>";
        let keyframes = ["in".to_string(), "ease".to_string()];
        let adopted = adopt(slide, H, true, &keyframes);
        assert_eq!(
            adopted,
            "<section class=\"slide pasted-3f9a2c\" style=\"animation: ease 1s ease-3f9a2c; --tint: color-mix(in srgb, red, blue); --name: in-3f9a2c\"></section>"
        );
        assert_eq!(release(&adopted, H), slide);
    }

    #[test]
    fn imports_of_web_fonts_go_first_and_others_stay_behind() {
        let fonts = "@import url(\"https://fonts.googleapis.com/css2?family=Hanken+Grotesk:wght@400;700;800&family=Inter:ital,wght@0,400;1,700&display=swap\");";
        let css = format!(
            "{fonts}\n@import \"local.css\";\n@import url(assets/theme.css) screen;\n.a {{ x: y }}\n@import url(https://fonts.bunny.net/css?family=a,b;c) screen and (min-width: 1px);\n@import 'HTTPS://RSMS.ME/inter/inter.css' layer(base);\n@import \"//fonts.googleapis.com/css?family=A\";\n@import url( 'https://fonts.bunny.net/css?family=a,b;c' );\n@import;\n@import url(\"https://x.test/reset.css\");\n@media print {{ @import \"https://use.typekit.net/in-media.css\"; }}\n@import url(\"https://api.fontshare.com/v2/css?f[]=satoshi@400\")"
        );
        assert_eq!(
            lines(&css),
            [
                fonts,
                "@import url(https://fonts.bunny.net/css?family=a,b;c) screen and (min-width: 1px);",
                "@import 'HTTPS://RSMS.ME/inter/inter.css' layer(base);",
                "@import url(\"https://api.fontshare.com/v2/css?f[]=satoshi@400\");",
                RESET,
                ".P.a-H, .P .a-H { x: y }",
            ]
        );
        // What the deck loads already is not loaded again.
        let target = TargetFacts::of(&format!(
            "{fonts}\n@import \"HTTPS://RSMS.ME/inter/inter.css\";\n.x {{ color: red }}"
        ));
        assert_eq!(target.imports.len(), 2);
        assert_eq!(
            lines_for(&css, &target),
            [
                "@import url(https://fonts.bunny.net/css?family=a,b;c) screen and (min-width: 1px);",
                "@import url(\"https://api.fontshare.com/v2/css?f[]=satoshi@400\");",
                RESET,
                ".P.a-H, .P .a-H { x: y }",
            ]
        );
    }

    #[test]
    fn only_a_web_fonts_stylesheet_is_imported() {
        // Any other holds rules nobody can scope: it would style the whole deck.
        for address in [
            "https://x.test/reset.css",
            "http://127.0.0.1:38917/lib.css",
            "https://cdn.jsdelivr.net/npm/highlight.js/styles/github.css",
            "http://fonts.googleapis.com/css?family=A",
            "https://fonts.googleapis.com.evil.example/css",
            "https://fonts.googleapis.com@evil.example/css",
            "https://user:pass@fonts.googleapis.com/css",
            "https://evil.example/fonts.googleapis.com/css",
            "https://evil.example/?https://fonts.googleapis.com/",
            "https://evil.example#https://fonts.googleapis.com/",
            "https://fonts.googleapis.com:8443/css",
            "https://fonts.googleapis.com./css",
            "https://fonts.googleapis.com\t.evil.example/css",
            "https://fonts.googleapis.com /css",
            " https://fonts.googleapis.com/css",
            "https:/fonts.googleapis.com/css",
            "https:fonts.googleapis.com/css",
            "ftp://fonts.googleapis.com/css",
            "//fonts.googleapis.com/css",
            "fonts.googleapis.com/css",
            "data:text/css,*{color:red}",
            "https://",
            "https://\u{e9}",
            "",
        ] {
            assert!(!loads_fonts(address), "{address}");
            let css = format!("@import \"{address}\";\n@import url('{address}') screen;");
            assert_eq!(lines(&css), [RESET], "{address}");
        }
        for host in FONT_HOSTS {
            for address in [
                format!("https://{host}/css2?family=A:wght@400;700&display=swap"),
                format!("https://{host}"),
                format!("HTTPS://{}/a", host.to_uppercase()),
                format!("https://{host}?family=A"),
                format!("https://{host}#a"),
                format!("https://{host}\\a"),
            ] {
                assert!(loads_fonts(&address), "{address}");
            }
            let import = format!("@import url(\"https://{host}/css?family=A\");");
            assert_eq!(lines(&import), [import.as_str(), RESET]);
        }
        assert_eq!(FONT_HOSTS.len(), 6);
    }

    #[test]
    fn fonts_and_registered_properties_the_deck_defines_stay_behind() {
        let css = "@font-face { font-family: \"Brand Sans\"; src: url(assets/brand.woff2) format(\"woff2\"); }\n@font-face { src: url(assets/mono.woff2); font-family: Brand   Mono }\n@font-face { src: url(assets/none.woff2) }\n@property --angle { syntax: \"<angle>\"; inherits: false; initial-value: 0deg }\n@property --other { syntax: \"*\"; inherits: true }";
        assert_eq!(
            rules(css),
            [
                "@font-face { font-family: \"Brand Sans\"; src: url(assets/brand.woff2) format(\"woff2\"); }",
                "@font-face { src: url(assets/mono.woff2); font-family: Brand   Mono }",
                "@font-face { src: url(assets/none.woff2) }",
                "@property --angle { syntax: \"<angle>\"; inherits: false; initial-value: 0deg }",
                "@property --other { syntax: \"*\"; inherits: true }",
            ]
        );
        let target = TargetFacts::of(
            "@font-face { font-family: 'BRAND sans'; src: url(assets/old.woff2) }\n@media screen { @font-face { font-family: brand mono; src: url(x) } }\n@property --angle { syntax: \"<angle>\"; inherits: true; initial-value: 90deg }\n.x { font-family: \"Not Defined\" }",
        );
        assert_eq!(
            target,
            TargetFacts {
                font_families: ["brand sans".to_string(), "brand mono".to_string()].into(),
                properties: ["--angle".to_string()].into(),
                imports: HashSet::new(),
            }
        );
        let kept: Vec<String> = lines_for(css, &target).into_iter().skip(1).collect();
        assert_eq!(
            kept,
            [
                "@font-face { src: url(assets/none.woff2) }",
                "@property --other { syntax: \"*\"; inherits: true }",
            ]
        );
    }

    #[test]
    fn a_decks_facts_are_those_of_its_own_styles_alone() {
        let deck = "<html><head>\n<style>@import \"https://x.test/own.css\";\n@font-face { font-family: Own; src: url(a) }</style>\n<style media=\"print\">@font-face { font-family: \"Print Only\"; src: url(p) }</style>\n<style type=\"text/plain\">@font-face { font-family: Plain; src: url(t) }</style>\n</head><body><main class=\"deck\">\n<section class=\"slide\" id=\"a\"><style>@font-face { font-family: InSlide; src: url(b) }</style></section>\n</main></body></html>";
        let deck = html::ensure_runtime(deck);
        let own = TargetFacts {
            font_families: ["own".to_string(), "print only".to_string()].into(),
            properties: HashSet::new(),
            imports: ["https://x.test/own.css".to_string()].into(),
        };
        assert_eq!(TargetFacts::of_deck(&deck), own);
        // What a block of pasted styles defines is no fact of the deck.
        let pasted = html::insert_pasted_block(
            &deck,
            P,
            "@import \"https://x.test/pasted.css\";\n@font-face { font-family: Pasted; src: url(c) }\n@property --p { syntax: \"*\"; inherits: false }",
        )
        .unwrap();
        assert_eq!(TargetFacts::of_deck(&pasted), own);
        assert_eq!(
            TargetFacts::of_deck("<p>no styles</p>"),
            TargetFacts::default()
        );
        assert_eq!(
            own.clone()
                .with("@property --p { syntax: \"*\"; inherits: false }"),
            TargetFacts {
                properties: ["--p".to_string()].into(),
                ..own
            }
        );
    }

    #[test]
    fn each_block_holds_the_fonts_its_slides_need() {
        // Two decks of one design, each changed a little, pasted into a third: the second
        // block does not lean on the first, which goes when its slides do.
        let shared = "@import url(\"https://fonts.googleapis.com/css2?family=Brand\");\n@font-face { font-family: \"Local Brand\"; src: url(assets/brand.woff2) }\n@property --angle { syntax: \"<angle>\"; inherits: false; initial-value: 0deg }";
        let deck = "<html><head><style>.slide { padding: 0 }</style></head><body><main class=\"deck\"></main></body></html>".to_string();
        let first = scope(
            &format!("{shared}\n.a {{ x: y }}"),
            "aaaaaa",
            &TargetFacts::of_deck(&deck),
        );
        let deck = html::insert_pasted_block(&deck, "pasted-aaaaaa", &first).unwrap();
        let second = scope(
            &format!("{shared}\n.b {{ x: y }}"),
            "bbbbbb",
            &TargetFacts::of_deck(&deck),
        );
        for block in [&first, &second] {
            let lines: Vec<&str> = block.lines().map(str::trim).collect();
            for held in shared.lines() {
                assert!(lines.contains(&held), "{held}\nnot in\n{block}");
            }
        }
        // What the deck's own styles define still stays out of every block.
        let deck = deck.replace(".slide { padding: 0 }", shared);
        let third = scope(
            &format!("{shared}\n.c {{ x: y }}"),
            "cccccc",
            &TargetFacts::of_deck(&deck),
        );
        for left in ["@import", "@font-face", "@property"] {
            assert!(!third.contains(left), "{left} in\n{third}");
        }
    }

    #[test]
    fn what_a_block_left_to_the_deck_it_was_made_for_comes_from_that_decks_styles() {
        // Deck B defines what the slides of A need, so the block made for B has none of it.
        let needed = "@import url(\"https://fonts.googleapis.com/css2?family=Brand\");\n@font-face { font-family: \"Local Brand\"; src: url(assets/brand.woff2) }\n@property --angle { syntax: \"<angle>\"; inherits: false; initial-value: 0deg }";
        let a = format!("{needed}\n.lede {{ font-family: \"Local Brand\" }}");
        let b = format!(
            "@import \"reset.css\";\n@import 'https://x.test/lib.css';\n{needed}\n@media print {{ @font-face {{ font-family: Print; src: url(p.woff2) }} .x {{ y: z }} }}\n@supports (x: y) {{ .x {{ y: z }} }}\n.slide {{ color: red }}\n@keyframes k {{ to {{ x: y }} }}\n@import url(\"https://fonts.googleapis.com/css2?family=Brand\");\n@font-face {{ font-family: \"Open"
        );
        let in_b = scoped(&a, &TargetFacts::of(&b));
        for left in ["@import", "@font-face", "@property"] {
            assert!(!in_b.contains(left), "{left} in\n{in_b}");
        }
        // Copied on into C, which defines nothing, it takes them from B's styles: the fonts
        // from the web first, the rest at the end.
        let (imports, rules) = page_rules(&b, &TargetFacts::default());
        assert_eq!(
            imports,
            "    @import url(\"https://fonts.googleapis.com/css2?family=Brand\");"
        );
        assert_eq!(
            rules,
            "    @font-face { font-family: \"Local Brand\"; src: url(assets/brand.woff2) }\n    @property --angle { syntax: \"<angle>\"; inherits: false; initial-value: 0deg }\n    @media print { @font-face { font-family: Print; src: url(p.woff2) } }\n    @font-face { font-family: \"Open\"}"
        );
        let whole = with_page_rules(&in_b, &imports, &rules);
        assert_eq!(whole, format!("{imports}\n{in_b}\n{rules}"));
        assert_balanced(&whole);
        assert!(is_scoped(&whole, P), "{whole}");
        assert_eq!(completed(&in_b, &b, &TargetFacts::default()), whole);
        // What C defines itself stays out.
        let c = TargetFacts::of(
            "@import url(\"https://fonts.googleapis.com/css2?family=Brand\");\n@font-face { font-family: 'local brand'; src: url(c) }\n@font-face { font-family: Open; src: url(o) }",
        );
        assert_eq!(
            page_rules(&b, &c),
            (
                String::new(),
                "    @property --angle { syntax: \"<angle>\"; inherits: false; initial-value: 0deg }\n    @media print { @font-face { font-family: Print; src: url(p.woff2) } }".to_string()
            )
        );
        // And what the block holds already is not written a second time.
        let direct = scoped(&a, &TargetFacts::default());
        assert_eq!(completed(&direct, &a, &TargetFacts::default()), direct);
        assert_eq!(
            completed(&direct, &b, &c),
            direct.clone()
                + "\n    @media print { @font-face { font-family: Print; src: url(p.woff2) } }"
        );
        // Nothing to add leaves the block as it is.
        assert_eq!(with_page_rules(&in_b, "", ""), in_b);
        assert_eq!(completed(&in_b, ".slide { color: red }", &c), in_b);
        assert_eq!(
            page_rules("", &TargetFacts::default()),
            (String::new(), String::new())
        );
    }

    #[test]
    fn at_rules_for_the_document_stay_behind() {
        let css = "@charset \"utf-8\";\n@namespace svg url(http://www.w3.org/2000/svg);\n@page { margin: 0 }\n@view-transition { navigation: auto }\n@counter-style thumbs { system: cyclic; symbols: \"x\" }\n@scope (.card) to (.content) { img { border: 1px solid } }\n@font-feature-values Font One { @styleset { nice-style: 12; } }\n@unknown x { .a { x: y } }\n@unknown y;\n@media";
        assert_eq!(rules(css), [] as [&str; 0]);
        assert_eq!(lines(css), [RESET]);
        assert_eq!(lines(""), [RESET]);
        assert_eq!(lines("  \n /* nothing */ "), [RESET]);
    }

    #[test]
    fn what_a_stylesheet_leaves_open_is_closed() {
        for (css, scoped) in [
            (".a { color: red", ".P.a-H, .P .a-H { color: red}"),
            (
                ".a { color: red; .b { margin: 0",
                ".P.a-H, .P .a-H { color: red; .b-H { margin: 0}}",
            ),
            (".a { content: \"x", ".P.a-H, .P .a-H { content: \"x\"}"),
            (".a { content: 'x\\'", ".P.a-H, .P .a-H { content: 'x\\''}"),
            (
                ".a { content: \"x\\",
                ".P.a-H, .P .a-H { content: \"x\\ \"}",
            ),
            (".a { color: red\\", ".P.a-H, .P .a-H { color: red\\ }"),
            (
                ".a { width: calc(1px + (2px",
                ".P.a-H, .P .a-H { width: calc(1px + (2px))}",
            ),
            (
                ".a { background: url(x.png",
                ".P.a-H, .P .a-H { background: url(x.png)}",
            ),
            (
                ".a { background: url( \"x.png",
                ".P.a-H, .P .a-H { background: url( \"x.png\")}",
            ),
            (".a { grid-area: [x", ".P.a-H, .P .a-H { grid-area: [x]}"),
            (
                ".a { color: red; /* never closed",
                ".P.a-H, .P .a-H { color: red; /* never closed*/}",
            ),
            (
                ".a { color: red; /*/",
                ".P.a-H, .P .a-H { color: red; /*/*/}",
            ),
            (
                "@keyframes k { to { opacity: 1",
                "@keyframes k-H { to { opacity: 1}}",
            ),
            (
                "@font-face { font-family: \"X",
                "@font-face { font-family: \"X\"}",
            ),
            ("@layer a, b", "@layer a, b;"),
        ] {
            assert_eq!(rules(css), [scoped], "{css}");
        }
        assert_eq!(
            rules("@media print { .a { color: red"),
            ["@media print {", ".P.a-H, .P .a-H { color: red}", "}"]
        );
        assert_eq!(
            rules(":root { --x: \"a"),
            [":where(.slide).P { --x: \"a\"; }"]
        );
        assert_eq!(
            lines("@import \"https://fonts.googleapis.com/css2?family=A"),
            [
                "@import \"https://fonts.googleapis.com/css2?family=A\";",
                RESET
            ]
        );
        // Nothing of a rule that never gets to its block.
        for css in [
            ".a",
            ".a:is(.b { color: red }",
            ".a[x { color: red }",
            "@media (x",
        ] {
            assert_eq!(rules(css), [] as [&str; 0], "{css}");
        }
    }

    #[test]
    fn a_string_left_open_before_a_block_lets_nothing_out_of_it() {
        // In its own deck the string ended with its line, and what follows was the at-rule's
        // block. Written on one line, the block would be more of the string, and what it
        // holds rules for the whole deck.
        for (css, scoped) in [
            (
                "@font-face \"x\n{\n; * { color: red !important } }\n.t { margin: 0 }",
                vec![
                    "@font-face \"x\" {",
                    "; * { color: red !important } }",
                    ".P.t-H, .P .t-H { margin: 0 }",
                ],
            ),
            (
                "@media \"y\n{ .c { x: y } }\n.d { color: blue }",
                vec![
                    "@media \"y\" {",
                    ".P.c-H, .P .c-H { x: y }",
                    "}",
                    ".P.d-H, .P .d-H { color: blue }",
                ],
            ),
            (
                "@keyframes rise '\n{\n; html, body, .slide * { background: red !important; }\n}",
                vec![
                    "@keyframes rise-H '' {",
                    "; html, body, .slide * { background: red !important; }",
                    "}",
                ],
            ),
            (
                "@property --x '\n{\n; html { background: red }\n}",
                vec!["@property --x '' {", "; html { background: red }", "}"],
            ),
            (
                "@supports (x: y) \"\n{ @layer a 'b\n{ :root { color: red } .c { x: y } } }",
                vec![
                    "@supports (x: y) \"\" { @layer a 'b' { :where(.slide).P { color: red; } } }",
                    "@supports (x: y) \"\" {",
                    "@layer a 'b' {",
                    ".P.c-H, .P .c-H { x: y }",
                    "}",
                    "}",
                ],
            ),
            (
                "html { @media \"y\n{ color: red; * { x: y } } }",
                vec![
                    "@media \"y\" { :where(.slide).P { color: red; } }",
                    "@media \"y\" {",
                    "html *.P, html .P * { x: y }",
                    "}",
                ],
            ),
            // Keyframes without a name are none.
            ("@keyframes '\n{\n; html { background: red }\n}", vec![]),
            ("@keyframes 12px { to { x: y } }", vec![]),
            ("@keyframes { to { x: y } }", vec![]),
        ] {
            assert_eq!(rules(css), scoped, "{css}");
            // No rule in the block is without the class, at the top or in a group.
            let block = scope(css, H, &TargetFacts::default());
            let mut preludes = Vec::new();
            style_rules(&block, &mut preludes);
            for selector in preludes.iter().flat_map(|prelude| selector_list(prelude)) {
                assert!(selector.contains(P), "`{selector}` in\n{block}");
            }
            assert!(is_scoped(&block, P), "{block}");
        }
        // As it was written before, the block is none `is_scoped` lets through.
        assert!(!is_scoped(
            "@font-face \"x {\n; * { color: red !important } }",
            P
        ));
        assert!(!is_scoped(
            "@keyframes rise-3f9a2c ' {\n; html, body { background: red }\n}",
            P
        ));
    }

    #[test]
    fn a_block_is_scoped_when_nothing_in_it_reaches_past_its_slides() {
        // What `scope` writes is; every stylesheet scoped in these tests is asked the same
        // (see `scoped`), the bundled templates among them.
        for css in [
            "",
            ".pasted-3f9a2c { x: y }",
            ".slide.pasted-3f9a2c.active .word, .pasted-3f9a2c.card:hover, .pasted-3f9a2c h1 > b + i { x: y }",
            ":where(.slide).pasted-3f9a2c, :where(.slide).pasted-3f9a2c::before { all: revert }",
            ":where(html.dark body) :where(.slide).pasted-3f9a2c { color: red }",
            "html[data-slop-static] .pasted-3f9a2c .word { x: y }",
            "section.pasted-3f9a2c + section:where(.pasted-3f9a2c) { x: y }",
            ".pasted-3f9a2c ~ :where(.pasted-3f9a2c, .pasted-3f9a2c *).a { x: y }",
            ".pasted-3f9a2c + :is(.pasted-3f9a2c) p { x: y }",
            ".deck-section + .slide.pasted-3f9a2c { x: y }",
            "@media print { @supports (x: y) { .pasted-3f9a2c h1 { x: y } } }",
            "@layer a, b;\n@layer a { .pasted-3f9a2c h1 { x: y } }\n@layer b {}",
            "@keyframes k { to { opacity: 1 } }\n@font-face { font-family: A; src: url(a) }\n@property --a { syntax: \"*\"; inherits: false }",
            "@import url(\"https://fonts.googleapis.com/css2?family=A\");\n.pasted-3f9a2c { x: y }",
            ".pasted-3f9a2c .a { p { x: y } &:hover { x: y } > b + i { x: y } + :where(.pasted-3f9a2c, .pasted-3f9a2c *).a { x: y } @media print { & p { x: y } } }",
            ".pasted-3f9a2c { --shape: { .not-a-rule: 1 }; content: \"</sty\" \"le>\"; background: url(a{b}.png) }",
        ] {
            assert!(is_scoped(css, P), "{css}");
        }
        for css in [
            // A rule for the whole deck, or for more than the slides with the class.
            "* { color: red }",
            ".slide { color: red }",
            "html, body, .slide, .slide * { background: red !important; }",
            ".pasted-3f9a2c h1, h1 { x: y }",
            ".slide:not(.pasted-3f9a2c) { display: none !important; }",
            ".pasted-3f9a2c ~ * { x: y }",
            ".pasted-3f9a2c + section h1 { x: y }",
            ".pasted-3f9a2c + :where(.pasted-3f9a2c, section) { x: y }",
            "body:has(.pasted-3f9a2c) { x: y }",
            ":is(.pasted-3f9a2c, body) { x: y }",
            ":where(.pasted-3f9a2c) + p { x: y }",
            ".pasted-00ff7a .a { x: y }",
            ".Pasted-3f9a2c { x: y }",
            "[class~=\"pasted-3f9a2c\"] ~ * { x: y }",
            "@media print { h1 { x: y } }",
            "@layer a { @supports (x: y) { .pasted-3f9a2c { x: y } body { x: y } } }",
            ".pasted-3f9a2c \"x\" { x: y }",
            // A nested rule that leaves its rule.
            ".pasted-3f9a2c { :not(&) { x: y } }",
            ".pasted-3f9a2c { + section { x: y } }",
            ".pasted-3f9a2c { & ~ * { x: y } }",
            ".pasted-3f9a2c { p { body:has(&) { x: y } } }",
            ".pasted-3f9a2c { @media print { :is(&, html) { x: y } } }",
            ".pasted-3f9a2c { @scope (body) { * { x: y } } }",
            ".pasted-3f9a2c { svg|a { x: y } }",
            // At-rules that style the page, or are not known to style only the slides.
            "@scope (body) { .pasted-3f9a2c { x: y } }",
            "@page { margin: 0 }",
            "@view-transition { navigation: auto }",
            "@unknown { .pasted-3f9a2c { x: y } }",
            "@namespace svg url(http://www.w3.org/2000/svg);",
            "@charset \"utf-8\";",
            "@keyframes k;",
            // A stylesheet from somewhere that is no font service.
            "@import url(\"https://evil.example/track.css\");\n.pasted-3f9a2c { x: y }",
            "@import \"local.css\";",
            "@import 'http://fonts.googleapis.com/css';",
            "@import;",
            "@media print { @import url(https://x.test/a.css); }",
            // What ends the block, or the element it is in.
            ".pasted-3f9a2c .a { content: \"x }",
            ".pasted-3f9a2c .a { color: red",
            ".pasted-3f9a2c .a { color: red } }",
            ".pasted-3f9a2c .a { color: red; /* never closed",
            ".pasted-3f9a2c .a { background: url(x }",
            ".pasted-3f9a2c .a { color: red }\\",
            ".pasted-3f9a2c .a { content: \"</style>\" }",
            ".pasted-3f9a2c .a { content: \"</STYLE \" }",
            ".pasted-3f9a2c .a { content: \"<!-- /slopslide:pasted pasted-3f9a2c -->\" }",
            "/* slopslide:pasted */",
        ] {
            assert!(!is_scoped(css, P), "{css}");
        }
        // Another class is another block.
        assert!(is_scoped(".pasted-00ff7a .a { x: y }", "pasted-00ff7a"));
        assert!(!is_scoped(".pasted-3f9a2c .a { x: y }", "pasted-00ff7a"));
    }

    #[test]
    fn scoping_takes_time_in_line_with_the_stylesheet() {
        const MEGABYTE: usize = 1 << 20;
        // `unit(0)`, `unit(1)`, … one after the other, a megabyte of them.
        let many = |unit: &dyn Fn(usize) -> String| {
            let mut css = String::with_capacity(MEGABYTE + 64);
            let mut n = 0;
            while css.len() < MEGABYTE {
                css.push_str(&unit(n));
                n += 1;
            }
            css
        };
        let listed = |unit: &dyn Fn(usize) -> String| {
            let list = many(&|n| unit(n) + ",");
            list.trim_end_matches(',').to_string()
        };
        // Each of these took time with the square of its length, seconds for a megabyte:
        // every name, selector or rule was looked up among all those before it.
        let shapes = [
            (
                "layer names",
                format!("@layer {};", listed(&|n| format!("l{n}"))),
            ),
            ("keyframes", many(&|n| format!("@keyframes k{n}{{}}"))),
            (
                "keyframes named",
                format!(
                    "{}.a{{animation:{}}}",
                    many(&|n| format!("@keyframes k{n}{{}}")),
                    listed(&|n| format!("k{n} 1s"))
                ),
            ),
            (
                "page selectors",
                format!("{}{{color:red}}", listed(&|n| format!("html.a{n}"))),
            ),
            (
                "page selectors of every weight",
                format!(
                    "{}{{color:red;{}}}",
                    listed(&|n| format!("html{}", ".a".repeat(n % 700))),
                    "--a:b;".repeat(50_000)
                ),
            ),
            (
                "selectors",
                format!("{}{{x:y}}", listed(&|n| format!(".a{n}"))),
            ),
            (
                "siblings",
                format!("{}{{x:y}}", many(&|_| ".a+".to_string()) + ".a"),
            ),
            ("rules", many(&|n| format!(".a{n}{{x:y}}"))),
            ("page rules", many(&|n| format!("html.a{n}{{color:red}}"))),
            (
                "imports",
                many(&|n| format!("@import \"https://fonts.googleapis.com/css?family=F{n}\";")),
            ),
            (
                "rules nested in a page rule",
                format!("html{{{}}}", many(&|n| format!("h{n}{{x:y}}"))),
            ),
            (
                "rules nested in page rules",
                many(&|n| format!("html,body{{.a{n}{{x:y}}}}")),
            ),
            (
                "nested rules",
                format!(".a{{{}}}", many(&|_| "+p{x:y}:not(&){x:y}".to_string())),
            ),
            (
                "page selectors and nested selectors",
                format!(
                    "{}{{{}{{x:y}}}}",
                    listed(&|_| "html".to_string()),
                    listed(&|_| "&".to_string())
                ),
            ),
            (
                "declarations",
                format!(".a{{{}}}", many(&|n| format!("--a{n}:k{n} 1s ease;"))),
            ),
        ];
        for (name, css) in shapes {
            let started = std::time::Instant::now();
            assert!(!too_deep(&css), "{name}");
            let block = scope(&css, H, &TargetFacts::default());
            let facts = TargetFacts::of(&css);
            let (renaming, keyframes) = (renames_classes(&css), keyframes(&css));
            assert!(is_scoped(&block, P), "{name}");
            let _ = completed(&block, &css, &facts);
            let style = css[..1000].replace('"', "'");
            let slide = format!("<section class=\"slide\" style=\"{style}\"></section>");
            let adopted = adopt(&slide, H, renaming, &keyframes);
            assert_eq!(release(&adopted, H), slide, "{name}");
            let took = started.elapsed();
            assert!(took.as_secs() < 20, "{name} took {took:?}");
        }
        // A deck's own styles: comments, and elements that are no CSS.
        let deck = format!(
            "<head><style>{}</style>{}</head><main class=\"deck\"></main>",
            many(&|_| "/**/x".to_string()),
            "<style media=\"print\">.a{}</style>".repeat(10_000)
        );
        let started = std::time::Instant::now();
        let own = own_styles(&deck);
        TargetFacts::of_deck(&deck);
        assert!(own.len() > MEGABYTE);
        let took = started.elapsed();
        assert!(took.as_secs() < 20, "own styles took {took:?}");
    }

    const SWISS: &str = include_str!("../templates/swiss.html");

    /// The style rules of a block of pasted styles, at whatever depth: each rule's
    /// selectors, as written.
    fn style_rules(css: &str, found: &mut Vec<String>) {
        for part in parts(css, true) {
            match part {
                Part::Rule {
                    at: None, prelude, ..
                } => found.push(css[prelude].trim().to_string()),
                Part::Rule {
                    at: Some(at), body, ..
                } if GROUPS.contains(&at.as_str()) => style_rules(&css[body], found),
                _ => {}
            }
        }
    }

    /// The selectors of a selector list.
    fn selector_list(prelude: &str) -> Vec<String> {
        toks(prelude)
            .split(|tok| matches!(tok.token, Token::Comma))
            .map(|toks| {
                prelude[toks[0].range.start..toks[toks.len() - 1].range.end]
                    .trim()
                    .to_string()
            })
            .collect()
    }

    /// The classes of every element in `markup`.
    fn markup_classes(markup: &str) -> Vec<String> {
        let mut classes = Vec::new();
        html::rewrite_attrs(markup, |_, attr| {
            if attr.is("class") {
                classes.extend(attr.value.split_ascii_whitespace().map(str::to_string));
            }
            None
        });
        classes
    }

    /// Checks what must hold of any stylesheet scoped and any slide adopted: see the
    /// assertions. Returns the block.
    fn assert_invariants(name: &str, deck: &str) -> String {
        let styles = own_styles(deck);
        let hash = hash(&styles);
        let class = scope_class(&hash);
        let suffix = format!("-{hash}");
        let block = scope(&styles, &hash, &TargetFacts::default());
        assert_balanced(&block);
        assert!(is_scoped(&block, &class), "{name}: not scoped");
        assert!(!block.contains("/*"), "{name}: comments stay behind");

        // Every selector is tied to the class, exactly once in each compound it is in.
        let mut preludes = Vec::new();
        style_rules(&block, &mut preludes);
        assert!(preludes.len() > 40, "{name}: {} rules", preludes.len());
        for prelude in &preludes {
            for selector in selector_list(prelude) {
                assert!(
                    selector.contains(&format!(".{class}")),
                    "{name}: `{selector}` is not scoped"
                );
            }
        }
        // Only what the format lets through is left at the top: no rule for the page.
        for part in parts(&block, true) {
            match part {
                Part::Rule { at: Some(at), .. } => assert!(
                    GROUPS.contains(&at.as_str())
                        || KEYFRAMES.contains(&at.as_str())
                        || ["font-face", "property"].contains(&at.as_str()),
                    "{name}: @{at}"
                ),
                Part::Statement { at, .. } => {
                    assert!(["import", "layer"].contains(&at.as_str()), "{name}: @{at}")
                }
                _ => {}
            }
        }

        // The classes are renamed the same way in the rules and on the slides.
        let renaming = renames_classes(&styles);
        assert!(renaming, "{name}");
        let mut source_css = Vec::new();
        let mut source_preludes = Vec::new();
        style_rules(&styles, &mut source_preludes);
        for prelude in &source_preludes {
            class_names(prelude, 0, &mut source_css);
        }
        let mut block_css = Vec::new();
        for prelude in &preludes {
            class_names(prelude, 0, &mut block_css);
        }
        let block_css: HashSet<String> = block_css.into_iter().map(|(name, _)| name).collect();
        for (source, _) in &source_css {
            let renamed = if exempt(source) {
                source.clone()
            } else {
                format!("{source}{suffix}")
            };
            assert!(
                block_css.contains(&renamed),
                "{name}: .{source} in the rules"
            );
        }
        for class_name in &block_css {
            assert!(
                exempt(class_name) || class_name.ends_with(&suffix),
                "{name}: .{class_name} kept its name in the rules"
            );
        }
        let keyframes = keyframes(&styles);
        assert!(!keyframes.is_empty(), "{name}");
        for keyframe in &keyframes {
            assert!(
                block.contains(&format!("@keyframes {keyframe}{suffix} {{")),
                "{name}: {keyframe}"
            );
            assert!(
                !block.contains(&format!("{keyframe} ")),
                "{name}: {keyframe} is still named"
            );
        }
        for slide in html::find_slides(deck) {
            let markup = &deck[slide.range.clone()];
            let adopted = adopt(markup, &hash, renaming, &keyframes);
            assert_eq!(
                html::pasted_class(&adopted).as_deref(),
                Some(class.as_str())
            );
            let renamed: Vec<String> = markup_classes(markup)
                .into_iter()
                .map(|c| {
                    if exempt(&c) {
                        c
                    } else {
                        format!("{c}{suffix}")
                    }
                })
                .collect();
            let adopted_classes: Vec<String> = markup_classes(&adopted)
                .into_iter()
                .filter(|c| *c != class)
                .collect();
            assert_eq!(adopted_classes, renamed, "{name}");
            assert_eq!(release(&adopted, &hash), markup, "{name}");
            assert_eq!(
                adopt(&adopted, &hash, renaming, &keyframes),
                adopted,
                "{name}: once"
            );
            assert_eq!(html::find_slides(&adopted).len(), 1);
        }
        block
    }

    #[test]
    fn a_bundled_templates_stylesheet_is_scoped_whole() {
        let block = assert_invariants("swiss", SWISS);
        let lines: Vec<String> = block
            .lines()
            .map(|line| short(&line.replace(&hash(&own_styles(SWISS)), H)))
            .collect();
        assert_eq!(
            lines[0],
            "    @import url(\"https://fonts.googleapis.com/css2?family=Hanken+Grotesk:wght@400;700;800&display=swap\");"
        );
        assert_eq!(lines[1], format!("    {RESET}"));
        assert!(
            lines[2].starts_with(&format!("    {DEFAULTS}")),
            "{}",
            lines[2]
        );
        assert_eq!(
            lines[3],
            "    :where(.slide).P { --bg: #f4f4f0; --ink: #111111; --muted: #3c3c3c; --accent: #e30613; --panel: #dcdcd6; --font-display: \"Hanken Grotesk\", \"Helvetica Neue\", sans-serif; --font-body: \"Hanken Grotesk\", \"Helvetica Neue\", sans-serif; }"
        );
        for line in [
            "    .slide.P h1, .slide.P h2, .slide.P p, .slide.P ul, .slide.P blockquote, .slide.P figure { margin: 0; }",
            "    .slide.P .deco-H span:nth-child(1) { right: 120px; top: 96px; width: 420px; height: 420px; border-radius: 50%; background: var(--accent); }",
            "    .P.layout-bullets-H .deco-H span:nth-child(1), .P .layout-bullets-H .deco-H span:nth-child(1), .P.layout-stats-H .deco-H span:nth-child(1), .P .layout-stats-H .deco-H span:nth-child(1), .P.layout-split-H .deco-H span, .P .layout-split-H .deco-H span, .P.layout-quote-H .deco-H span:nth-child(1), .P .layout-quote-H .deco-H span:nth-child(1) { display: none; }",
            "    .slide.P .stat-H:first-child .value-H { color: var(--accent); }",
            "    .slide.P.active .reveal { animation: swiss-reveal-H 0.55s cubic-bezier(0.7, 0, 0.2, 1) both; }",
        ] {
            assert!(lines.iter().any(|l| l == line), "{line}\nnot in\n{}", lines.join("\n"));
        }
        // One rule for each of the source's, the page's among them, the reset and the page's
        // defaults.
        let mut source = Vec::new();
        style_rules(&own_styles(SWISS), &mut source);
        let mut scoped = Vec::new();
        style_rules(&block, &mut scoped);
        assert_eq!(scoped.len(), source.len() + 2);
    }

    #[test]
    fn every_bundled_template_and_example_deck_is_scoped_whole() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut decks: Vec<std::path::PathBuf> = std::fs::read_dir(root.join("templates"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|e| e == "html"))
            .collect();
        decks.sort();
        assert!(decks.len() >= 30);
        for path in decks {
            let deck = std::fs::read_to_string(&path).unwrap();
            assert_invariants(&path.display().to_string(), &deck);
        }
        // Decks written by hand and by agents: whatever is in them, the block is whole.
        for entry in std::fs::read_dir(root.join("../examples")).unwrap() {
            let path = entry.unwrap().path().join("deck.html");
            let Ok(deck) = std::fs::read_to_string(&path) else {
                continue;
            };
            let styles = own_styles(&deck);
            let hash = hash(&styles);
            let block = scope(&styles, &hash, &TargetFacts::default());
            assert_balanced(&block);
            assert!(
                is_scoped(&block, &scope_class(&hash)),
                "{}: not scoped",
                path.display()
            );
            let mut preludes = Vec::new();
            style_rules(&block, &mut preludes);
            for selector in preludes.iter().flat_map(|prelude| selector_list(prelude)) {
                assert!(
                    selector.contains(&scope_class(&hash)),
                    "{}: {selector}",
                    path.display()
                );
            }
            let (renaming, keyframes) = (renames_classes(&styles), keyframes(&styles));
            for slide in html::find_slides(&deck) {
                let markup = &deck[slide.range.clone()];
                let adopted = adopt(markup, &hash, renaming, &keyframes);
                assert_eq!(release(&adopted, &hash), markup, "{}", path.display());
            }
        }
    }

    #[test]
    fn a_stylesheet_cut_off_anywhere_still_gives_a_whole_block() {
        let styles = own_styles(SWISS);
        // Every place in the first rules and the last, and a spread of those between.
        let places =
            (0..styles.len()).filter(|at| *at < 1500 || *at > styles.len() - 600 || at % 37 == 0);
        for at in places.filter(|at| styles.is_char_boundary(*at)) {
            scoped(&styles[..at], &TargetFacts::default());
        }
        for css in [
            ".a { content: \"\\",
            ".a { b: url(",
            ".a { b: url(\\",
            ".a { b: c( d[ e{ \"f",
            "@media x { @supports y { .a { b: 'c",
            ":root { --a: (\"",
            "@keyframes \"k",
            "@keyframes k { to { a: url(x",
            ".a { /* *",
            ".a {} */ .b { }",
            "} ) ] .a { b: c }",
            ".a { b: c } }",
            ".a { ) }",
            "\u{feff}.a { b: \"\u{1F600}",
            "@media \"",
            "@media \"\n{ .a { b: c",
            "@font-face 'x\n{ * { b: c",
            "@keyframes k \"\n{ * { b: c",
            "@layer a, \"b\n; .a { b: c",
            "html { @media 'x\n{ * { b: c",
            ".a { + .b { :not(&) { c: d",
            ".a { @scope (b) { c { d: e",
        ] {
            scoped(css, &TargetFacts::default());
        }
    }

    #[test]
    fn a_slide_is_given_the_class_however_its_classes_are_written() {
        for (slide, adopted) in [
            (
                "<section class=\"slide\" id=\"a\"></section>",
                "<section class=\"slide pasted-3f9a2c\" id=\"a\"></section>",
            ),
            (
                "<section id=a class='slide'></section>",
                "<section id=a class='slide pasted-3f9a2c'></section>",
            ),
            (
                "<section class=slide id=a></section>",
                "<section class=\"slide pasted-3f9a2c\" id=a></section>",
            ),
            (
                "<section class=\"slide \" id=\"a\"></section>",
                "<section class=\"slide pasted-3f9a2c \" id=\"a\"></section>",
            ),
            (
                "<section class=\"hero  slide\tdark\"></section>",
                "<section class=\"hero-3f9a2c  slide pasted-3f9a2c\tdark-3f9a2c\"></section>",
            ),
            (
                "<SECTION CLASS=\"slide\"></SECTION>",
                "<SECTION CLASS=\"slide pasted-3f9a2c\"></SECTION>",
            ),
            (
                "\n  <section data-locked class=\"slide\">\n  </section>",
                "\n  <section data-locked class=\"slide pasted-3f9a2c\">\n  </section>",
            ),
            // No slide by the deck format, but a section all the same.
            (
                "<section id=\"a\"></section>",
                "<section class=\"pasted-3f9a2c\" id=\"a\"></section>",
            ),
            (
                "<section class></section>",
                "<section class=\"pasted-3f9a2c\" class></section>",
            ),
            (
                "<section class=\"\"></section>",
                "<section class=\"pasted-3f9a2c\"></section>",
            ),
            (
                "<section class=\"hero\"></section>",
                "<section class=\"hero-3f9a2c pasted-3f9a2c\"></section>",
            ),
        ] {
            let out = adopt(slide, H, true, &[]);
            assert_eq!(out, adopted, "{slide}");
            assert_eq!(html::pasted_class(&out).as_deref(), Some(P));
            assert_eq!(adopt(&out, H, true, &[]), out, "never twice");
        }
        assert_eq!(adopt("no markup", H, true, &[]), "no markup");
        assert_eq!(adopt("", H, true, &[]), "");
    }

    #[test]
    fn a_slide_pasted_before_keeps_the_block_it_came_with() {
        let slide = "<section class=\"slide pasted-00ff7a\" id=\"a\"><p class=\"lede-00ff7a\">x</p></section>";
        assert_eq!(adopt(slide, H, true, &["rise".into()]), slide);
        // A class of the author's own that only looks like one is none.
        let own = "<section class=\"slide pasted-note\" id=\"a\"></section>";
        assert_eq!(
            adopt(own, H, true, &[]),
            "<section class=\"slide pasted-3f9a2c pasted-note\" id=\"a\"></section>"
        );
    }

    const SLIDE: &str = "<section class=\"slide layout-title dark\" id=\"title\" data-time=\"30\">\n  <!-- <p class=\"ghost\"> -->\n  <div class=\"deco\" aria-hidden=\"true\"><span></span></div>\n  <h1 class=\"reveal reveal-delay-1 big\" style=\"animation: rise 1s both; color: red\">Title</h1>\n  <p class='lede reveal' style='--enter: pop 2s; animation-name: \"rise\", none; transition: rise 1s'>Lede</p>\n  <svg class=\"chart\"><style>.bar, .chart .reveal:not(.axis) { fill: red; animation: rise 1s; .tick { --a: pop } } @keyframes rise { to { opacity: 1 } } @keyframes local { to { opacity: 1 } } @media print { .bar { animation-name: local } }</style><title>class=\"x\"</title><rect class=bar /></svg>\n  <script>document.querySelector(\".deco\").className = \"deco\";</script>\n  <aside class=\"notes\">Say <b class=\"x\">this</b>.</aside>\n  <aside class=\"narration\">And this.</aside>\n</section>";

    #[test]
    fn adopting_renames_classes_and_keyframes_all_over_the_slide() {
        let keyframes = ["rise".to_string(), "pop".to_string()];
        let adopted = adopt(SLIDE, H, true, &keyframes);
        assert_eq!(
            adopted,
            "<section class=\"slide pasted-3f9a2c layout-title-3f9a2c dark-3f9a2c\" id=\"title\" data-time=\"30\">\n  <!-- <p class=\"ghost\"> -->\n  <div class=\"deco-3f9a2c\" aria-hidden=\"true\"><span></span></div>\n  <h1 class=\"reveal reveal-delay-1 big-3f9a2c\" style=\"animation: rise-3f9a2c 1s both; color: red\">Title</h1>\n  <p class='lede-3f9a2c reveal' style='--enter: pop-3f9a2c 2s; animation-name: \"rise-3f9a2c\", none; transition: rise 1s'>Lede</p>\n  <svg class=\"chart-3f9a2c\"><style>.bar-3f9a2c, .chart-3f9a2c .reveal:not(.axis-3f9a2c) { fill: red; animation: rise-3f9a2c 1s; .tick-3f9a2c { --a: pop-3f9a2c } } @keyframes rise-3f9a2c { to { opacity: 1 } } @keyframes local { to { opacity: 1 } } @media print { .bar-3f9a2c { animation-name: local } }</style><title>class=\"x\"</title><rect class=bar-3f9a2c /></svg>\n  <script>document.querySelector(\".deco\").className = \"deco\";</script>\n  <aside class=\"notes\">Say <b class=\"x-3f9a2c\">this</b>.</aside>\n  <aside class=\"narration\">And this.</aside>\n</section>"
        );
        // Without renaming only the section's class and the keyframes change.
        assert_eq!(
            adopt(SLIDE, H, false, &keyframes),
            SLIDE
                .replace(
                    "class=\"slide layout-title dark\"",
                    "class=\"slide pasted-3f9a2c layout-title dark\""
                )
                .replace("animation: rise 1s", "animation: rise-3f9a2c 1s")
                .replace("--enter: pop 2s", "--enter: pop-3f9a2c 2s")
                .replace("\"rise\", none", "\"rise-3f9a2c\", none")
                .replace(".tick { --a: pop }", ".tick { --a: pop-3f9a2c }")
                .replace("@keyframes rise {", "@keyframes rise-3f9a2c {")
        );
        // Keyframes the stylesheet does not define are the deck's, or the player's.
        assert_eq!(
            adopt(SLIDE, H, false, &[]),
            SLIDE.replace(
                "class=\"slide layout-title dark\"",
                "class=\"slide pasted-3f9a2c layout-title dark\""
            )
        );
    }

    #[test]
    fn releasing_a_slide_undoes_adopting_it() {
        let keyframes = ["rise".to_string(), "pop".to_string()];
        let slides = [
            SLIDE,
            "<section class=\"slide\" id=\"a\"></section>",
            "<section id=a class='slide hero'><p class='x  y'>z</p></section>",
            "<section class=\"slide \" id=\"a\"></section>",
            "<section class=\" slide\tbig \n dark \" id=\"a\"><p class=\"\"></p><p class></p></section>",
            "<section class=\"hero slide\"><p style=\"animation:rise 1s,pop 2s;--a:rise\">x</p></section>",
            "<SECTION CLASS=\"slide\" STYLE=\"ANIMATION: rise 1s\"></SECTION>",
            "<section class=\"slide pasted-note reveal-delay-3\"><p class=\"pasted-note\">x</p></section>",
            "<section class=\"hero\"></section>",
            "<section class=\"\"></section>",
            "\n    <section class=\"slide\" id=\"a\">\n      <p>Text &amp; more</p>\n    </section>\n",
        ];
        for slide in slides {
            for renaming in [true, false] {
                let adopted = adopt(slide, H, renaming, &keyframes);
                assert_ne!(adopted, slide);
                assert_eq!(
                    release(&adopted, H),
                    slide,
                    "{slide} (renaming: {renaming})"
                );
            }
        }
        // A class attribute that had to be quoted keeps its quotes: the same classes.
        let unquoted = "<section class=slide id=a><p class=lede>x</p></section>";
        for renaming in [true, false] {
            assert_eq!(
                release(&adopt(unquoted, H, renaming, &[]), H),
                "<section class=\"slide\" id=a><p class=lede>x</p></section>"
            );
        }
    }

    #[test]
    fn releasing_takes_off_one_stylesheets_names_only() {
        let slide = "<section class=\"pasted-3f9a2c slide dark-3f9a2c wide-00ff7a\" id=\"a\"><p class=\"pasted-3f9a2c lede-3f9a2c -3f9a2c\" style=\"animation: rise-3f9a2c 1s, pop-00ff7a 2s; color: red-3f9a2c\">x</p></section>";
        assert_eq!(
            release(slide, H),
            "<section class=\"slide dark wide-00ff7a\" id=\"a\"><p class=\"pasted-3f9a2c lede -3f9a2c\" style=\"animation: rise 1s, pop-00ff7a 2s; color: red-3f9a2c\">x</p></section>"
        );
        // Another stylesheet's slide, or one of the deck's own, is left as it is.
        let other =
            "<section class=\"slide pasted-00ff7a\"><p class=\"lede-00ff7a\">x</p></section>";
        assert_eq!(release(other, H), other);
        assert_eq!(release(SLIDE, H), SLIDE);
        assert_eq!(release("", H), "");
    }

    /// Writes decks as a paste makes them, for a check in a real browser: run with
    /// `SLOP_PASTED_JOBS=<file> cargo test writes_pasted_decks -- --ignored`. Each line of the
    /// file is `source deck<TAB>target deck<TAB>slide ids, comma-separated<TAB>folder`; the
    /// folder gets `source.html` (the source deck with the current runtime), `pasted.html`
    /// (the target with the slides pasted after its last slide, their styles in a block) and
    /// `ids.txt` (the ids the pasted slides got, one per line).
    #[test]
    #[ignore = "writes files for a check by hand"]
    fn writes_pasted_decks() {
        let Some(jobs) = std::env::var_os("SLOP_PASTED_JOBS") else {
            return;
        };
        for job in std::fs::read_to_string(jobs).unwrap().lines() {
            let fields: Vec<&str> = job.split('\t').collect();
            let [source, target, ids, folder] = fields.as_slice() else {
                panic!("{job}");
            };
            let source = std::fs::read_to_string(source).unwrap();
            let mut deck = std::fs::read_to_string(target).unwrap();
            let styles = own_styles(&source);
            let hash = hash(&styles);
            let class = scope_class(&hash);
            let bring = !same_styles(&styles, &own_styles(&deck));
            let (renaming, keyframes) = (renames_classes(&styles), keyframes(&styles));
            if bring && html::pasted_block(&deck, &class).is_none() {
                let css = scope(&styles, &hash, &TargetFacts::of_deck(&deck));
                deck = html::insert_pasted_block(&deck, &class, &css).unwrap();
            }
            let mut pasted = Vec::new();
            for id in ids.split(',') {
                let markup = html::slide_markup(&source, id.trim()).unwrap();
                let markup = if bring {
                    adopt(markup, &hash, renaming, &keyframes)
                } else {
                    markup.to_string()
                };
                let after = html::find_slides(&deck).last().and_then(|s| s.id.clone());
                let (out, id) = html::paste_slide(&deck, after.as_deref(), &markup).unwrap();
                deck = out;
                pasted.push(id);
            }
            let folder = std::path::Path::new(folder);
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("source.html"), html::ensure_runtime(&source)).unwrap();
            std::fs::write(folder.join("pasted.html"), html::ensure_runtime(&deck)).unwrap();
            std::fs::write(folder.join("ids.txt"), pasted.join("\n")).unwrap();
        }
    }

    /// Runs `run` on a thread with a stack of 1 MB, half of what a command that runs off
    /// the main thread has.
    fn on_a_small_stack(run: impl FnOnce() + Send + 'static) {
        let thread = std::thread::Builder::new().stack_size(1 << 20);
        thread.spawn(run).unwrap().join().unwrap();
    }

    #[test]
    fn nesting_is_counted_as_the_css_is_read() {
        for (css, depth) in [
            ("", 0),
            ("a, b", 0),
            ("a { b: c }", 1),
            ("a { b: calc(1px) } c {}", 2),
            ("@media x { a { b: var(--c, calc(1px * (2 + 3))) } }", 5),
            ("a[b=\"((((\"] { c: ')))'; /* {{{{ */ d: url(e(f) }", 1),
            // A bracket that closes nothing is ignored, as where the CSS is read.
            ("a ) ] } { b: c ] ) }", 1),
            ("( ] ( ] ( ]", 3),
            ("(\")\" (\")\" (", 3),
            ("a { b: ( [ {", 4),
            ("a\\{ b\\( c", 0),
        ] {
            assert_eq!(nesting(css), depth, "{css}");
            assert!(!too_deep(css), "{css}");
        }
        for unit in ["(", "[", "{", "a{", "f(", "(]", "(\")\" "] {
            let at_most = unit.repeat(MAX_NESTING);
            assert_eq!(nesting(&at_most), MAX_NESTING, "{unit}");
            assert!(!too_deep(&at_most), "{unit}");
            // Counting stops one past what is read.
            for deeper in [MAX_NESTING + 1, MAX_NESTING + 2, 5000] {
                let css = unit.repeat(deeper);
                assert_eq!(nesting(&css), MAX_NESTING + 1, "{unit} x {deeper}");
                assert!(too_deep(&css), "{unit} x {deeper}");
            }
        }
    }

    /// Stylesheets nested `depth` deep, one for each thing that reads CSS by going into a
    /// block: a value's brackets, nested rules, grouping rules, selectors, strings in them.
    fn nested(depth: usize) -> Vec<String> {
        let within = depth - 1;
        vec![
            format!(".a {{ x: {}", "(".repeat(within)),
            format!(".a {{ --x: {}", "[".repeat(within)),
            format!(".a {{ --x: {}", "{".repeat(within)),
            format!(
                ".a {{ animation: k 1s, var(--a, {}",
                "var(--b, ".repeat(within - 1)
            ),
            "a{".repeat(depth),
            format!(".a {}", "{ .b ".repeat(depth)),
            format!("{}.a {{ x: y", "@media screen {".repeat(within)),
            format!("{}:root {{ color: red", "@layer a {".repeat(within)),
            format!("html {}", "{ body ".repeat(depth)),
            format!(".a{} {{ x: y", ":not(.b".repeat(within)),
            format!(":is(html{} {{ color: red", ", :is(body".repeat(within - 1)),
            format!(".a {{ {}", "& + .b { ".repeat(within)),
            format!(".a {{ x: {}\"", "(".repeat(within)),
        ]
    }

    #[test]
    fn css_nested_as_deep_as_is_read_fits_a_small_stack() {
        on_a_small_stack(|| {
            for css in nested(MAX_NESTING) {
                assert_eq!(nesting(&css), MAX_NESTING, "{css}");
                let block = scoped(&css, &TargetFacts::default());
                renames_classes(&css);
                keyframes(&css);
                TargetFacts::of(&css);
                page_rules(&css, &TargetFacts::default());
                completed(&block, &css, &TargetFacts::default());
                let deck = format!("<head><style>{css}</style></head><main class=\"deck\"></main>");
                assert!(!too_deep(&own_styles(&deck)), "{css}");
                TargetFacts::of_deck(&deck);
                let slide = format!(
                    "<section class=\"slide\" style='animation: k 1s; --x: {}'><style>{css}</style></section>",
                    "(".repeat(MAX_NESTING)
                );
                let adopted = adopt(&slide, H, true, &["k".to_string()]);
                assert!(adopted.contains("animation: k-3f9a2c 1s; --x: ("), "{css}");
                assert_eq!(release(&adopted, H), slide, "{css}");
            }
        });
    }

    #[test]
    fn css_nested_without_end_is_not_read() {
        on_a_small_stack(|| {
            let nothing = scope("", H, &TargetFacts::default());
            let mut sheets = nested(100_000);
            sheets.extend(nested(MAX_NESTING + 1));
            for css in sheets {
                let start: String = css.chars().take(40).collect();
                assert!(too_deep(&css), "{start}");
                // Its styles are not brought.
                assert_eq!(scope(&css, H, &TargetFacts::default()), nothing, "{start}");
                assert!(renames_classes(&css), "{start}");
                assert_eq!(keyframes(&css), [] as [&str; 0], "{start}");
                assert_eq!(TargetFacts::of(&css), TargetFacts::default(), "{start}");
                assert_eq!(
                    page_rules(&css, &TargetFacts::default()),
                    (String::new(), String::new()),
                    "{start}"
                );
                assert_eq!(completed(&nothing, &css, &TargetFacts::default()), nothing);
                assert!(!is_scoped(&css, P), "{start}");
                let font = "@font-face { font-family: Brand; src: url(a) }";
                let deck = format!(
                    "<head><style>{font}</style><style media=\"{css}\">.a {{}}</style><style>{css}</style></head><main class=\"deck\"></main>"
                );
                assert!(too_deep(&own_styles(&deck)), "{start}");
                assert_eq!(
                    TargetFacts::of_deck(&deck),
                    TargetFacts::default(),
                    "{start}"
                );
                // In a slide it is left as it is, and what can be read around it is renamed.
                let slide = format!(
                    "<section class=\"slide lede\" style='animation: k 1s; --x: {css}'><p class=\"lede\" style=\"animation: k 1s\">x</p><style>.lede {{ {css}</style><style>.lede {{ animation: k 1s }}</style></section>"
                );
                let adopted = adopt(&slide, H, true, &["k".to_string()]);
                assert_eq!(
                    adopted,
                    format!(
                        "<section class=\"slide pasted-3f9a2c lede-3f9a2c\" style='animation: k 1s; --x: {css}'><p class=\"lede-3f9a2c\" style=\"animation: k-3f9a2c 1s\">x</p><style>.lede {{ {css}</style><style>.lede-3f9a2c {{ animation: k-3f9a2c 1s }}</style></section>"
                    ),
                    "{start}"
                );
                assert_eq!(release(&adopted, H), slide, "{start}");
            }
        });
    }
}
