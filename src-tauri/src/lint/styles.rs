//! The checks of the deck's styles: its `<style>` blocks, and inline styles. What they look
//! for in the CSS is in [`super::css`].

use std::collections::HashSet;
use std::ops::Range;

use crate::html::{parse_tag, MOVED_ATTR};

use super::css::{
    animates_reveal, css_id_references, easing_vars, hiding_keyframes, sets_property, steep_tilts,
    timed_exits, transform_keyframes, untimed_delays, without_comments, STEEPEST_TILT,
};
use super::{in_markup, truncate, Issue, Linter, Severity};

/// The content of each `<style>` block in the deck's markup (not in a comment or script).
fn style_blocks(l: &Linter) -> Vec<Range<usize>> {
    let html = l.html;
    let mut blocks = Vec::new();
    let mut from = 0;
    while let Some(open) = l.marks.styles.next_open(from) {
        let Some(start) = html[open..].find('>').map(|i| open + i + 1) else {
            break;
        };
        let end = l.marks.styles.next_close(start).unwrap_or(html.len());
        from = end;
        if in_markup(l, open) {
            blocks.push(start..end);
        }
    }
    blocks
}

/// Slide ids are identity, not styling hooks: copies get new ids but retain classes.
pub(super) fn check_slide_id_styles(l: &mut Linter) {
    let ids: HashSet<_> = l.slides.iter().filter_map(|s| s.id.as_deref()).collect();
    let mut references = Vec::new();
    let mut from = 0;
    while let Some(open) = l.marks.styles.next_open(from) {
        let Some(tag) = parse_tag(l.html, open) else {
            break;
        };
        let end = l.marks.styles.next_close(tag.end).unwrap_or(l.html.len());
        from = end;
        if !tag.is("style") || !in_markup(l, open) {
            continue;
        }
        let css = &l.html[tag.end..end];
        // The selectors are read block by block, each one a call deeper: styles nested
        // without end (no stylesheet written to be read is) would take the stack, and the
        // app, with them. They are not read.
        if crate::pasted_styles::too_deep(css) {
            continue;
        }
        let mut input = cssparser::ParserInput::new(css);
        let mut parser = cssparser::Parser::new(&mut input);
        let mut found = Vec::new();
        css_id_references(&mut parser, &mut found);
        references.extend(
            found
                .into_iter()
                .filter(|(_, id)| ids.contains(id.as_str()))
                .map(|(at, id)| (tag.end + at, id)),
        );
    }
    for (at, id) in references {
        l.issues.push(Issue {
            rule: "slide-id-style",
            severity: Severity::Error,
            message: format!("CSS targets slide id `{id}`; copying the slide changes its id and breaks these styles. Add a reusable layout class to the slide and replace its id-based selectors with that class, preserving its appearance and keeping its id for tracking."),
            line: l.line(at),
            slide: Some(id),
        });
    }
}

/// Entrance keyframes (those a `.reveal` rule animates with) must not animate `transform`:
/// held by `both` fill, it would replace each element's own transform and tilt.
pub(super) fn check_entrances(l: &mut Linter) {
    for Range { start, end } in style_blocks(l) {
        let css = &l.html[start..end];
        for (at, name) in transform_keyframes(css) {
            if animates_reveal(css, name) {
                l.report(
                    "entrance-transform",
                    Severity::Warning,
                    start + at,
                    format!(
                        "@keyframes {name} animates `transform` for a `.reveal` entrance, which overrides the elements' own transforms and hand edits. Animate `translate`, `scale`, or `rotate` instead and leave them out of the last frame."
                    ),
                );
            }
        }
    }
}

/// Animations delayed to time them (by [`TIMED_DELAY`] or more, or by a `var()` or `calc()`) in
/// rules not under `.active`: such an animation starts when the page loads, so in the show and
/// in video exports its delay counts from then rather than from when its slide shows, and what
/// it is timed to has long passed. A loop that runs whatever slide shows has no such delay.
pub(super) fn check_untimed_delays(l: &mut Linter) {
    let html = l.html;
    let easings = easing_vars(html);
    for Range { start, end } in style_blocks(l) {
        let css = without_comments(&html[start..end]);
        for (at, selector) in untimed_delays(&css, &easings) {
            l.report(
                "untimed-animation-delay",
                Severity::Warning,
                start + at,
                format!(
                    "`{}` delays an animation to time it, but the rule is not under `.active`: the animation starts when the deck loads, so in the show and video exports its delay counts from then, not from when its slide shows. Put it under `.slide.active` (as `.slide.active .word {{ animation: … var(--at) both; }}`), so it starts as the slide shows.",
                    truncate(selector.trim(), 80)
                ),
            );
        }
    }
}

/// Animations timed to their slide that leave what they animate hidden (an element that goes
/// away at a word of the narration). Presented by hand, the player shows each slide as it ends
/// up, its timed animations done (see `settle` in `assets/runtime.js`), so such an element is
/// never seen then: the user is told, as it may hold something they mean to show.
pub(super) fn check_timed_exits(l: &mut Linter) {
    let html = l.html;
    let easings = easing_vars(html);
    let blocks: Vec<(usize, String)> = style_blocks(l)
        .into_iter()
        .map(|block| (block.start, without_comments(&html[block])))
        .collect();
    // Keyframes may be in another block than the rule that uses them.
    let mut hiding = HashSet::new();
    for (_, css) in &blocks {
        hiding.extend(hiding_keyframes(css));
    }
    if hiding.is_empty() {
        return;
    }
    for (start, css) in &blocks {
        let start = *start;
        for (at, selector, name) in timed_exits(css, &easings, &hiding) {
            l.report(
                "timed-exit",
                Severity::Warning,
                start + at,
                format!(
                    "`{}` is timed to go away (`@keyframes {name}` ends hidden). It shows and leaves while the show plays and in video exports, but presented by hand a slide shows as it ends up, so this is never seen then. Fine for something only the narrated show needs; otherwise keep it on the slide, or give it a slide of its own.",
                    truncate(selector.trim(), 80)
                ),
            );
        }
    }
}

/// 3D tilts steeper than [`STEEPEST_TILT`] in the deck's styles: WebKit draws a page off screen
/// (video and image exports, PDFs, `render_slide`) with perspective flattened, so a steep tilt
/// comes out sheared and squashed, or as a thin line, though the editor shows it right. The
/// user's own tilts (on `data-moved` elements) are theirs.
pub(super) fn check_tilts(l: &mut Linter) {
    let html = l.html;
    let mut found = Vec::new();
    for Range { start, end } in style_blocks(l) {
        found.extend(
            steep_tilts(&html[start..end])
                .into_iter()
                .map(|(at, deg)| (start + at, deg)),
        );
    }
    for (at, _) in html.match_indices("style=\"") {
        let value_end = html[at + 7..].find('"').map_or(html.len(), |e| at + 7 + e);
        // Nearly no style tilts, so the costlier checks below run only for one that does.
        let tilts = steep_tilts(&html[at + 7..value_end]);
        if tilts.is_empty() {
            continue;
        }
        // The whole tag: the editor writes `data-moved` after the style it sets.
        let tag_start = html[..at].rfind('<').unwrap_or(at);
        let tag_end = html[value_end..]
            .find('>')
            .map_or(html.len(), |e| value_end + e);
        let moved = html[tag_start..tag_end]
            .split(|c: char| c.is_whitespace() || c == '=' || c == '"')
            .any(|word| word == MOVED_ATTR);
        if moved || !in_markup(l, at) {
            continue;
        }
        found.extend(tilts.into_iter().map(|(i, deg)| (at + 7 + i, deg)));
    }
    for (at, degrees) in found {
        l.report(
            "steep-3d-tilt",
            Severity::Warning,
            at,
            format!(
                "A 3D tilt of {degrees:.0}° shows right in the editor, but video and image exports, PDFs and render_slide draw perspective flattened: past about {STEEPEST_TILT:.0}° it comes out sheared and squashed, or as a thin line. Draw depth in 2D instead (a trapezoid with clip-path, rows that widen toward the viewer, scale), or keep the tilt within {STEEPEST_TILT:.0}°."
            ),
        );
    }
}

/// The custom properties a deck names its primary colors with: the background its slides are
/// painted in, and the text color that reads on it. The editor starts what its tools add out
/// in them (see `slideTheme` in `assets/editor/70-look.js`).
pub(super) const THEME_COLORS: [&str; 2] = ["--bg", "--ink"];

/// A deck with slides must define its primary colors (see [`THEME_COLORS`]) in its styles.
/// The styles slides pasted from another deck brought along (see [`html::pasted_blocks`]) are
/// not the deck's: what they name the colors of is those slides' alone.
pub(super) fn check_theme_colors(l: &mut Linter) {
    if l.slides.is_empty() {
        return;
    }
    let mut blocks = style_blocks(l);
    blocks.retain(|b| !l.pasted.iter().any(|block| block.range.contains(&b.start)));
    let missing: Vec<_> = THEME_COLORS
        .into_iter()
        .filter(|name| {
            !blocks
                .iter()
                .any(|b| sets_property(&l.html[b.clone()], name))
        })
        .map(|name| format!("`{name}`"))
        .collect();
    if missing.is_empty() {
        return;
    }
    // Where the deck's own styles are (after the runtime's), for a deck that has any.
    let at = blocks.last().map_or(0, |b| b.start);
    l.issues.push(Issue {
        rule: "theme-colors",
        severity: Severity::Warning,
        message: format!(
            "The deck's CSS does not define {}. Declare the deck's primary background color as `--bg` and its primary text color as `--ink` on `:root` in <style>, and paint the slides with them (`.slide {{ background: var(--bg); color: var(--ink); }}`): shapes and text the user adds in the editor take these colors. A slide with other colors sets both again for itself.",
            missing.join(" and ")
        ),
        line: l.line(at),
        slide: None,
    });
}
