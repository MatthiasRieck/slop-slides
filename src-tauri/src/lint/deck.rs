//! The checks of the deck format the app and player rely on: the document, slides, their
//! attributes and narration, section markers, the app-managed blocks and settings, assets and
//! links.

use std::collections::HashSet;

use crate::comments;
use crate::html::{
    self, parse_tag, Tag, DURATION_ATTR, HIDDEN_ATTR, LOCKED_ATTR, NARRATION_START_ATTR,
    SECTION_TITLE_ATTR, TIME_ATTR,
};
use crate::narration;
use crate::pasted_styles;
use crate::review;
use crate::size::{self, SlideSize};

use super::{in_markup, truncate, Linter, Severity};

/// Document-level structure: doctype, title, deck container, runtime blocks.
pub(super) fn check_document(l: &mut Linter) {
    let html = l.html;
    if !html
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("<!doctype html")
    {
        l.report(
            "doctype",
            Severity::Warning,
            0,
            "The deck should start with <!DOCTYPE html>.".into(),
        );
    }
    if html::title(html).is_none() {
        l.report(
            "title",
            Severity::Warning,
            0,
            "The deck needs a non-empty <title> in <head>.".into(),
        );
    }
    if !html::has_deck_container(html) {
        l.report(
            "deck-container",
            Severity::Error,
            0,
            "There is no <main class=\"deck\"> element holding the slides.".into(),
        );
    }
    if !html.contains(html::CSS_START) || !html.contains(html::JS_START) {
        l.report(
            "runtime-missing",
            Severity::Warning,
            0,
            "The slopslide:runtime-css / runtime-js blocks are missing; keep them intact.".into(),
        );
    }
}

/// Shared-element names are unique within each click state, reusable across slides.
pub(super) fn check_morphs(l: &mut Linter) {
    for slide in l.slides {
        let mut seen = HashSet::new();
        for (at, tag) in tags_in(l.html, slide.range.clone()) {
            let Some(name) = tag.attr("data-morph").map(|a| a.value) else {
                continue;
            };
            if name.is_empty()
                || !name.as_bytes()[0].is_ascii_lowercase()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                l.report(
                    "morph-name",
                    Severity::Warning,
                    at,
                    "data-morph needs a lowercase name such as product-hero.".into(),
                );
            } else if !seen.insert(name) {
                l.report("morph-duplicate", Severity::Warning, at,
                    format!("data-morph=\"{name}\" occurs twice on this slide; use each name once per slide."));
            }
        }
    }
}

/// Every start tag in `range` of `html`, with where it starts. Each `<` is tried, also in
/// comments and scripts.
fn tags_in(html: &str, range: std::ops::Range<usize>) -> impl Iterator<Item = (usize, Tag<'_>)> {
    let mut at = range.start;
    std::iter::from_fn(move || loop {
        let start = at + html.get(at..range.end)?.find('<')?;
        match parse_tag(html, start) {
            Some(tag) => {
                at = tag.end;
                if !tag.closing {
                    return Some((start, tag));
                }
            }
            None => at = start + 1,
        }
    })
}

/// The ends of a line the user stuck to elements in the editor: `data-from` / `data-to` name
/// an element on the same slide by id, and `data-from-at` / `data-to-at` the spot on its box
/// as two percentages (`"50% 100%"`), followed by `edge` when the end is stuck to the element's
/// outline there (`"0% 0% edge"`).
pub(super) fn check_stuck_lines(l: &mut Linter) {
    const ENDS: [(&str, &str); 2] = [("data-from", "data-from-at"), ("data-to", "data-to-at")];
    for slide in l.slides {
        let mut ids = HashSet::new();
        let mut stuck = Vec::new();
        for (at, tag) in tags_in(l.html, slide.range.clone()) {
            // The first of each of the five attributes, from one reading of the tag.
            const NAMES: [&str; 5] = ["id", ENDS[0].0, ENDS[0].1, ENDS[1].0, ENDS[1].1];
            let mut values = [None; 5];
            for attr in tag.attrs() {
                for (value, name) in values.iter_mut().zip(NAMES) {
                    if value.is_none() && attr.is(name) {
                        *value = Some(attr.value.trim());
                    }
                }
            }
            let [id, ends @ ..] = values;
            if let Some(id) = id {
                ids.insert(id);
            }
            for ((end, spot), found) in ENDS.iter().copied().zip(ends.chunks(2)) {
                match (found[0], found[1]) {
                    (Some(id), spot) => stuck.push((at, end, id, spot)),
                    (None, Some(_)) => l.report(
                        "stuck-line-anchor",
                        Severity::Warning,
                        at,
                        format!("`{spot}` means nothing without `{end}`; remove it."),
                    ),
                    (None, None) => {}
                }
            }
        }
        for (at, end, id, spot) in stuck {
            if !ids.contains(id) {
                l.report(
                    "stuck-line-target",
                    Severity::Warning,
                    at,
                    format!("This line's `{end}` names `{id}`, but no element on this slide has that id. Give the element it ends on that id, or remove `{end}` and its `-at`."),
                );
            }
            if !spot.is_some_and(is_anchor) {
                l.report(
                    "stuck-line-anchor",
                    Severity::Warning,
                    at,
                    format!("`{end}-at` needs the spot on the element's box the line ends at, as two percentages from 0% to 100% (e.g. \"50% 100%\"), and then `edge` if the end is stuck to the element's outline (\"0% 0% edge\")."),
                );
            }
        }
    }
}

/// Two percentages from 0% to 100%, such as `50% 100%`, and maybe `edge` after them.
fn is_anchor(value: &str) -> bool {
    let mut parts: Vec<_> = value.split_whitespace().collect();
    if parts.len() == 3 && parts[2] == "edge" {
        parts.pop();
    }
    parts.len() == 2
        && parts.iter().all(|p| {
            p.strip_suffix('%')
                .and_then(|n| n.parse::<f64>().ok())
                .is_some_and(|n| (0.0..=100.0).contains(&n))
        })
}

/// Slide ids: present, unique, kebab-case.
pub(super) fn check_slides(l: &mut Linter) {
    let mut seen = HashSet::new();
    for (index, slide) in l.slides.iter().enumerate() {
        let at = slide.range.start;
        match &slide.id {
            None => l.report(
                "slide-id-missing",
                Severity::Error,
                at,
                format!("Slide {} has no id.", index + 1),
            ),
            Some(id) if !seen.insert(id.clone()) => l.report(
                "slide-id-duplicate",
                Severity::Error,
                at,
                format!("The slide id `{id}` is used more than once."),
            ),
            Some(id) if !is_kebab_case(id) => l.report(
                "slide-id-format",
                Severity::Warning,
                at,
                format!("The slide id `{id}` should be kebab-case (e.g. `pricing-tiers`)."),
            ),
            Some(_) => {}
        }
        let valued = |range: &Option<std::ops::Range<usize>>| {
            range.as_ref().is_some_and(|r| {
                let attr = &l.html[r.clone()];
                attr.contains('=') && !attr.ends_with("\"\"") && !attr.ends_with("''")
            })
        };
        if valued(&slide.hidden) {
            l.report(
                "hidden-value",
                Severity::Warning,
                at,
                format!("Write `{HIDDEN_ATTR}` without a value; any value still hides the slide."),
            );
        }
        if valued(&slide.locked) {
            l.report(
                "locked-value",
                Severity::Warning,
                at,
                format!("Write `{LOCKED_ATTR}` without a value; any value still locks the slide."),
            );
        }
        if let Some((_, value)) = slide
            .time
            .as_ref()
            .filter(|(_, v)| html::parse_time(v).is_none())
        {
            l.report(
                "time-value",
                Severity::Warning,
                at,
                format!(
                    "`{TIME_ATTR}=\"{value}\"` is ignored: it takes the whole seconds expected on the slide, like `{TIME_ATTR}=\"90\"`."
                ),
            );
        }
        if let Some((_, value)) = slide
            .duration
            .as_ref()
            .filter(|(_, v)| html::parse_duration(v).is_none())
        {
            l.report(
                "duration-value",
                Severity::Warning,
                at,
                format!(
                    "`{DURATION_ATTR}=\"{value}\"` is ignored: it takes the seconds the slide is shown, {} to {}, like `{DURATION_ATTR}=\"12.5\"`. The user sets it on the narration timeline; keep it as it was.",
                    html::MIN_DURATION,
                    html::MAX_DURATION
                ),
            );
        }
        if let Some((_, value)) = slide
            .narration_start
            .as_ref()
            .filter(|(_, v)| html::parse_narration_start(v).is_none())
        {
            l.report(
                "narration-start-value",
                Severity::Warning,
                at,
                format!(
                    "`{NARRATION_START_ATTR}=\"{value}\"` is ignored: it takes the seconds from the slide's start to its narration's, negative when it starts earlier, like `{NARRATION_START_ATTR}=\"0.5\"`. The user sets it on the narration timeline; keep it as it was."
                ),
            );
        }
        let pinned = |attr: &Option<(std::ops::Range<usize>, String)>,
                      parse: fn(&str) -> Option<f64>| {
            attr.as_ref().and_then(|(_, v)| parse(v))
        };
        if let (Some(start), Some(duration)) = (
            pinned(&slide.narration_start, html::parse_narration_start),
            pinned(&slide.duration, html::parse_duration),
        ) {
            if start >= duration {
                l.report(
                    "narration-start-after-end",
                    Severity::Error,
                    at,
                    format!(
                        "The slide's narration starts {start} s in (`{NARRATION_START_ATTR}`), but the slide only shows for {duration} s (`{DURATION_ATTR}`): start it before the slide ends. Audio that is to play on over the next slides starts on a short first slide."
                    ),
                );
            }
        }
    }
}

/// Narration: one `<aside class="narration">` of Markdown text per slide, no HTML in it.
pub(super) fn check_narration(l: &mut Linter) {
    for slide in l.slides {
        let markup = &l.html[slide.range.clone()];
        let spans = html::narration_spans(markup);
        for extra in spans.iter().skip(1) {
            l.report(
                "narration-duplicate",
                Severity::Warning,
                slide.range.start + extra.range.start,
                "This slide has more than one narration; merge them into a single <aside class=\"narration\">.".into(),
            );
        }
        for span in &spans {
            let inner = &markup[span.inner.clone()];
            let has_markup = inner
                .match_indices('<')
                .any(|(at, _)| html::parse_tag(inner, at).is_some_and(|t| !t.is("br")));
            if has_markup {
                l.report(
                    "narration-markup",
                    Severity::Warning,
                    slide.range.start + span.range.start,
                    "Narration is text read out loud, formatted in Markdown if at all; remove the HTML inside it (keep its text, separate paragraphs with a blank line).".into(),
                );
            }
        }
    }
}

/// Locked slides the agent changed or removed this turn; the app puts them back after it.
pub(super) fn check_locked(l: &mut Linter, locked: &[html::LockedSlide]) {
    for id in html::changed_locked_in(l.html, l.slides, locked) {
        let span = l.slides.iter().find(|s| s.id.as_deref() == Some(&id));
        let (at, message) = match span {
            Some(span) => (
                span.range.start,
                format!(
                    "The slide `{id}` is locked ({LOCKED_ATTR}) but was changed. Undo every \
                     change to it: the user locked it, and the app restores it after your turn."
                ),
            ),
            None => (
                0,
                format!(
                    "The locked slide `{id}` was removed or renamed. Put it back unchanged: \
                     the user locked it, and the app restores it after your turn."
                ),
            ),
        };
        l.report("locked-slide-changed", Severity::Error, at, message);
    }
}

/// Section markers between slides: each needs a title and no content of its own.
pub(super) fn check_sections(l: &mut Linter) {
    for (index, section) in l.sections.iter().enumerate() {
        let at = section.range.start;
        if section.title.is_empty() {
            l.report(
                "section-title-missing",
                Severity::Warning,
                at,
                format!(
                    "Section {} needs a non-empty {SECTION_TITLE_ATTR} attribute.",
                    index + 1
                ),
            );
        }
        if !section.empty {
            l.report(
                "section-marker-content",
                Severity::Warning,
                at,
                "A section marker must be empty: <div class=\"deck-section\" data-title=\"…\"></div>."
                    .into(),
            );
        }
    }
}

/// The app-managed review block (the user's marks on slides): readable, and outside the slides.
pub(super) fn check_review(l: &mut Linter) {
    let html = l.html;
    let Some(at) = html.find(review::START) else {
        return;
    };
    if let Err(problem) = review::parse(html) {
        l.report(
            "review-invalid",
            Severity::Warning,
            at,
            format!(
                "{problem} The slopslide:review block holds the user's review marks and is managed by the app: restore it as it was, or delete the whole block (from its start comment to its end comment) if the user asked to clear the review."
            ),
        );
    }
    if l.slide_span_at(at).is_some() {
        l.report(
            "review-misplaced",
            Severity::Warning,
            at,
            "The slopslide:review block belongs at the end of <body>, outside the slides; move it back there unchanged.".into(),
        );
    }
}

/// The app-managed comments block (what the user wrote about slides): readable, and outside the
/// slides.
pub(super) fn check_comments(l: &mut Linter) {
    let html = l.html;
    let Some(at) = html.find(comments::START) else {
        return;
    };
    if let Err(problem) = comments::parse(html) {
        l.report(
            "comments-invalid",
            Severity::Warning,
            at,
            format!(
                "{problem} The slopslide:comments block holds the user's comments and is managed by the app: restore it as it was, or delete the whole block (from its start comment to its end comment) if the user asked to clear the comments."
            ),
        );
    }
    if l.slide_span_at(at).is_some() {
        l.report(
            "comments-misplaced",
            Severity::Warning,
            at,
            "The slopslide:comments block belongs at the end of <body>, outside the slides; move it back there unchanged.".into(),
        );
    }
}

/// The blocks of pasted styles (see [`html::pasted_blocks`]) and the slides styled by them: a
/// block is for the slides that carry its class, and such a slide needs its block. The app
/// keeps the two together (it removes a block with its last slide); what is left apart is
/// from the file being changed elsewhere.
///
/// A block is for those slides alone: the app writes none whose rules reach further (see
/// [`pasted_styles::is_scoped`]), so one that does was changed elsewhere too, or came with a
/// deck from somewhere else.
pub(super) fn check_pasted_styles(l: &mut Linter) {
    let html = l.html;
    let blocks = std::mem::take(&mut l.pasted);
    // The slides that carry a class of pasted styles, with that class.
    let carrying: Vec<(&html::SlideSpan, &str)> = l
        .slides
        .iter()
        .filter_map(|slide| {
            let tag = parse_tag(html, slide.range.start)?;
            Some((slide, html::pasted_class_of(&tag)?))
        })
        .collect();
    for block in &blocks {
        let class = &block.class;
        if !carrying.iter().any(|(_, carried)| carried == class) {
            l.report(
                "unused-pasted-styles",
                Severity::Warning,
                block.range.start,
                format!(
                    "No slide carries the class `{class}`, so the slopslide:pasted {class} block styles nothing. Remove the whole block: its start comment, its end comment and the <style> between them."
                ),
            );
            continue;
        }
        if !pasted_styles::is_scoped(&html[block.css.clone()], class) {
            l.report(
                "pasted-styles-unscoped",
                Severity::Warning,
                block.range.start,
                format!(
                    "The slopslide:pasted {class} block holds styles that reach past the slides carrying the class `{class}`, so it can change the deck's own slides. Tie every selector in it to the class, as its other rules are (`.slide.{class} h1`, `.{class} .card`), also in rules nested in a rule, and move what is meant for the whole deck into the deck's own <style>. Besides such rules the block may hold `@keyframes`, `@font-face`, `@property`, `@layer`, `@media`, `@supports`, `@container`, `@starting-style` and an `@import` of a web font ({}) only, and every block, string and comment in it must be closed.",
                    pasted_styles::FONT_HOSTS.join(", ")
                ),
            );
        }
    }
    for (slide, class) in carrying {
        if blocks.iter().any(|block| block.class == class) {
            continue;
        }
        let suffix = &class[html::PASTED_PREFIX.len()..];
        let fix = if slide.locked.is_some() {
            "The slide is locked, so leave it as it is and tell the user that its styles are missing.".to_string()
        } else {
            format!(
                "Restyle the slide on the deck's own design system (its layouts and classes), keeping its content, and remove the class `{class}` and the `-{suffix}` ending of its other class names."
            )
        };
        l.report(
            "pasted-styles-missing",
            Severity::Warning,
            slide.range.start,
            format!(
                "The slide carries the class `{class}` of the styles it was pasted with from another deck, but the deck has no slopslide:pasted {class} block (the comment `<!-- slopslide:pasted {class} -->`, one <style> and the comment `<!-- /slopslide:pasted {class} -->`, one right after the other in <head>): those styles are gone. {fix}"
            ),
        );
    }
    l.pasted = blocks;
}

/// The template `<meta>`: at most one, in `<head>`, naming a template.
pub(super) fn check_template(l: &mut Linter) {
    check_app_meta(
        l,
        html::TEMPLATE_META,
        [
            "template-meta-empty",
            "template-meta-duplicate",
            "template-meta-misplaced",
        ],
        |content| {
            content.is_empty().then(|| {
                format!(
                    "<meta name=\"{}\"> needs the template's id in `content`; remove the tag if the deck follows no template.",
                    html::TEMPLATE_META
                )
            })
        },
    );
}

/// The instructions `<meta>`, which the agent gets with every message in the deck's chat: at
/// most one (the first is the one read), in `<head>`, holding the instructions, which are no
/// longer than the app lets the user write them.
pub(super) fn check_instructions(l: &mut Linter) {
    check_app_meta(
        l,
        html::INSTRUCTIONS_META,
        [
            "instructions-meta-empty",
            "instructions-meta-duplicate",
            "instructions-meta-misplaced",
        ],
        |content| {
            content.is_empty().then(|| {
                format!(
                    "<meta name=\"{}\"> needs the deck's instructions in `content`; remove the tag if the deck has none.",
                    html::INSTRUCTIONS_META
                )
            })
        },
    );
    // Longer ones the app neither lets the user write nor sends to the agent.
    let max = crate::settings::MAX_INSTRUCTIONS;
    let Some(length) = html::instructions(l.html).map(|text| text.chars().count()) else {
        return;
    };
    if length > max {
        let at = html::instructions_range(l.html).map_or(0, |range| range.end - 1);
        l.report(
            "instructions-meta-too-long",
            Severity::Warning,
            at,
            format!(
                "<meta name=\"{}\"> holds {length} characters, more than the {max} the agent is given: shorten the deck's instructions.",
                html::INSTRUCTIONS_META
            ),
        );
    }
}

/// The slide size meta must name a size the app can use (see [`size::SlideSize::parse`]).
pub(super) fn check_slide_size(l: &mut Linter) {
    check_app_meta(
        l,
        size::SIZE_META,
        [
            "slide-size-invalid",
            "slide-size-duplicate",
            "slide-size-misplaced",
        ],
        |content| {
            if SlideSize::parse(content).is_some() {
                return None;
            }
            let problem = if content.is_empty() {
                "is empty".to_string()
            } else {
                format!("\"{}\" is not a usable size", truncate(content, 40))
            };
            Some(format!(
                "<meta name=\"{}\"> {problem}: use WIDTHxHEIGHT in px, in or cm (e.g. 1920x1080, 8.5x11in, 21x29.7cm), {}–{} px a side. Remove it for the default 1920x1080.",
                size::SIZE_META,
                size::MIN_PX,
                size::MAX_PX
            ))
        },
    );
}

/// The narration's provider, voice and language metas must name ones the app has; the voice
/// one the provider has.
pub(super) fn check_narration_settings(l: &mut Linter) {
    let list = |ids: Vec<&str>| ids.join(", ");
    check_app_meta(
        l,
        html::NARRATION_PROVIDER_META,
        [
            "narration-provider-invalid",
            "narration-provider-duplicate",
            "narration-provider-misplaced",
        ],
        |content| {
            narration::Provider::parse(content).is_none().then(|| {
                format!(
                    "<meta name=\"{}\"> names no known narration provider (\"{}\"): use one of {}. Remove it for the default, {}.",
                    html::NARRATION_PROVIDER_META,
                    truncate(content, 40),
                    list(narration::cloud::PROVIDERS.iter().map(|p| p.id()).collect()),
                    narration::DEFAULT_PROVIDER.id(),
                )
            })
        },
    );
    // The voice is checked against the provider the deck names (the default otherwise).
    let provider = narration::provider_of(l.html);
    check_app_meta(
        l,
        html::NARRATION_VOICE_META,
        [
            "narration-voice-invalid",
            "narration-voice-duplicate",
            "narration-voice-misplaced",
        ],
        |content| {
            if provider.accepts_voice(content) {
                return None;
            }
            let choices = match provider {
                narration::Provider::ElevenLabs => format!(
                    "an ElevenLabs voice id (letters and digits, e.g. {})",
                    provider.default_voice()
                ),
                narration::Provider::OpenAi => {
                    list(provider.voices().iter().map(|v| v.id).collect())
                }
            };
            Some(format!(
                "<meta name=\"{}\"> names no voice {} has (\"{}\"): use {}{}. Remove it for the default, {}.",
                html::NARRATION_VOICE_META,
                provider.name(),
                truncate(content, 40),
                if provider == narration::Provider::ElevenLabs { "" } else { "one of " },
                choices,
                provider.default_voice()
            ))
        },
    );
    check_app_meta(
        l,
        html::NARRATION_LANGUAGE_META,
        [
            "narration-language-invalid",
            "narration-language-duplicate",
            "narration-language-misplaced",
        ],
        |content| {
            narration::language(content).is_none().then(|| {
                format!(
                    "<meta name=\"{}\"> names no language the narration can be said in (\"{}\"): use one of {}. Remove it for the default, {}.",
                    html::NARRATION_LANGUAGE_META,
                    truncate(content, 40),
                    list(narration::LANGUAGES.iter().map(|l| l.id).collect()),
                    narration::DEFAULT_LANGUAGE
                )
            })
        },
    );
}

/// An app setting in `<meta name="<name>">`: at most one, in `<head>`, with a `content`
/// that `invalid` accepts (it returns the message for one it rejects). `rules` names the
/// invalid, duplicate and misplaced issues.
fn check_app_meta(
    l: &mut Linter,
    name: &str,
    rules: [&'static str; 3],
    invalid: impl Fn(&str) -> Option<String>,
) {
    let [invalid_rule, duplicate_rule, misplaced_rule] = rules;
    let html = l.html;
    let body = l.marks.body.unwrap_or(html.len());
    let mut seen = 0;
    for index in 0..l.marks.metas.len() {
        let at = l.marks.metas[index];
        let Some(tag) = parse_tag(html, at) else {
            continue;
        };
        let named = tag
            .attrs()
            .any(|a| a.is("name") && a.value.trim().eq_ignore_ascii_case(name));
        if !tag.is("meta") || !named || !in_markup(l, at) {
            continue;
        }
        seen += 1;
        let content = tag.attr("content").map_or("", |a| a.value.trim());
        if let Some(message) = invalid(content) {
            l.report(invalid_rule, Severity::Warning, at, message);
        }
        if seen > 1 {
            l.report(
                duplicate_rule,
                Severity::Warning,
                at,
                format!("Keep only one <meta name=\"{name}\">."),
            );
        }
        if at > body {
            l.report(
                misplaced_rule,
                Severity::Warning,
                at,
                format!("<meta name=\"{name}\"> belongs in <head>."),
            );
        }
    }
}

pub(super) fn is_kebab_case(id: &str) -> bool {
    !id.is_empty()
        && id.split('-').all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// Images and media: attached files exist, nothing is hotlinked, images have alt text.
pub(super) fn check_assets(l: &mut Linter, asset_exists: impl Fn(&str) -> bool) {
    let html = l.html;
    for (range, path) in html::asset_refs(html) {
        if !asset_exists(path) {
            l.report(
                "missing-asset",
                Severity::Error,
                range.start,
                format!("`{path}` does not exist relative to the deck file."),
            );
        }
    }
    for index in 0..l.marks.images.len() {
        let at = l.marks.images[index];
        let Some(tag) = parse_tag(html, at).filter(|t| t.is("img")) else {
            continue;
        };
        if !in_markup(l, at) {
            continue;
        }
        let attr = |name: &str| tag.attr(name).map(|a| a.value);
        if attr("src").is_some_and(|s| s.starts_with("http://") || s.starts_with("https://")) {
            l.report(
                "remote-image",
                Severity::Warning,
                at,
                "Images should be attached files (assets/…), not hotlinked URLs.".into(),
            );
        }
        if attr("src").is_some_and(|s| {
            let decoded = percent_encoding::percent_decode_str(s).decode_utf8_lossy();
            decoded.split('/').any(|part| part == "..") || decoded.starts_with('/')
        }) {
            l.report("asset-outside-deck", Severity::Error, at,
                "Keep images in assets/ next to the deck file; references outside its folder are not supported.".into());
        }
        if attr("alt").is_none() {
            l.report(
                "img-alt",
                Severity::Warning,
                at,
                "<img> needs an alt attribute (use alt=\"\" for decoration).".into(),
            );
        }
    }
}

/// Links on slides go to web pages, email addresses, or other slides (`#slide-id`, or `#3` for
/// the third slide), which the player shows when they are clicked.
pub(super) fn check_links(l: &mut Linter) {
    let html = l.html;
    let ids: HashSet<String> = l.slides.iter().filter_map(|s| s.id.clone()).collect();
    let count = l.slides.len();
    for index in 0..l.marks.links.len() {
        let at = l.marks.links[index];
        let Some(tag) = parse_tag(html, at).filter(|t| t.is("a") && !t.closing) else {
            continue;
        };
        if !in_markup(l, at) || l.slide_span_at(at).is_none() {
            continue;
        }
        let Some(href) = tag.attr("href").map(|a| a.value.trim()) else {
            continue;
        };
        let scheme = "javascript:";
        if href
            .get(..scheme.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
        {
            l.report(
                "script-link",
                Severity::Warning,
                at,
                "Links on slides should go to web pages, email addresses or other slides (`#slide-id`), not run scripts.".into(),
            );
            continue;
        }
        let Some(target) = href.strip_prefix('#') else {
            continue;
        };
        let target = percent_encoding::percent_decode_str(target).decode_utf8_lossy();
        let by_number = target
            .parse::<usize>()
            .is_ok_and(|n| (1..=count).contains(&n));
        if !ids.contains(target.as_ref()) && !by_number {
            l.report(
                "broken-slide-link",
                Severity::Warning,
                at,
                if target.is_empty() {
                    "This link goes nowhere (`href=\"#\"`); point it at a slide (`#slide-id`) or remove it.".into()
                } else {
                    format!("This link goes to the slide `{target}`, but no slide has that id.")
                },
            );
        }
    }
}
