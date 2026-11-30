//! What the linter looks for in CSS: selectors that name slide ids, animation delays, timed
//! exits, 3D tilts, and entrance keyframes. Plain text in, positions out; [`super::styles`] reports them.

use std::collections::HashSet;

/// Tokenize rather than search text: comments, strings, URL fragments and declaration
/// colors must not count as selectors. Pending references become selectors only when
/// followed by a rule block; recurse into grouping rules and CSS nesting as well.
pub(super) fn css_id_references<'i>(
    parser: &mut cssparser::Parser<'i, '_>,
    found: &mut Vec<(usize, String)>,
) -> Vec<(usize, String)> {
    use cssparser::Token;
    let mut pending = Vec::new();
    let mut at_rule = false;
    loop {
        let at = parser.position().byte_index();
        let Ok(token) = parser.next_including_whitespace_and_comments().cloned() else {
            break;
        };
        match token {
            Token::AtKeyword(name) => at_rule = !name.eq_ignore_ascii_case("scope"),
            Token::IDHash(id) => pending.push((at, id.to_string())),
            Token::Semicolon => {
                pending.clear();
                at_rule = false;
            }
            Token::CurlyBracketBlock => {
                if at_rule {
                    pending.clear();
                }
                at_rule = false;
                found.append(&mut pending);
                let _: Result<_, cssparser::ParseError<'i, ()>> = parser.parse_nested_block(|p| {
                    css_id_references(p, found);
                    Ok(())
                });
            }
            Token::Function(_) | Token::ParenthesisBlock => {
                let _: Result<_, cssparser::ParseError<'i, ()>> = parser.parse_nested_block(|p| {
                    pending.extend(css_id_references(p, found));
                    Ok(())
                });
            }
            Token::SquareBracketBlock => {
                let _: Result<_, cssparser::ParseError<'i, ()>> = parser.parse_nested_block(|p| {
                    // [id="title"] is just as dependent on identity as #title.
                    if p.expect_ident_matching("id").is_ok() && p.expect_delim('=').is_ok() {
                        if let Ok(Token::Ident(id) | Token::QuotedString(id)) = p.next() {
                            pending.push((at, id.to_string()));
                        }
                    }
                    // Consume flags / other attribute selectors without treating their
                    // values as CSS id selectors.
                    while p.next().is_ok() {}
                    Ok(())
                });
            }
            _ => {}
        }
    }
    pending
}

/// The steepest a 3D tilt (rotateX/rotateY) draws about right in exports, PDFs and renders.
pub(super) const STEEPEST_TILT: f64 = 45.0;

/// The shortest animation delay taken to time something to its slide, in seconds.
const TIMED_DELAY: f64 = 1.0;

/// The style rules of `css` (outside `@keyframes`): where each starts, its selector as written,
/// and its declarations.
fn style_rules(css: &str) -> Vec<(usize, &str, &str)> {
    let mut found = Vec::new();
    let bytes = css.as_bytes();
    // Where the text since the last rule (a selector or an at-rule's prelude) starts.
    let mut head = 0;
    // A rule's declarations are skipped whole, so the scan only ever is between rules here.
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = css[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |e| i + 2 + e + 2);
                head = i;
                continue;
            }
            // A statement at-rule (`@import url(…);`) ends before the next rule.
            b';' => head = i + 1,
            b'{' => {
                let prelude = css[head..i].trim();
                if prelude.starts_with("@keyframes") || prelude.starts_with("@-webkit-keyframes") {
                    // Skip the whole block: its "rules" are keyframes.
                    let mut depth = 0;
                    while i < bytes.len() {
                        match bytes[i] {
                            b'{' => depth += 1,
                            b'}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        i += 1;
                    }
                    head = i + 1;
                } else if prelude.starts_with('@') {
                    head = i + 1;
                } else {
                    let body_end = css[i..].find('}').map_or(css.len(), |e| i + e);
                    let selector = &css[head..i];
                    let lead = selector.len() - selector.trim_start().len();
                    found.push((head + lead, selector, &css[i + 1..body_end]));
                    i = body_end;
                    head = i + 1;
                }
            }
            b'}' => head = i + 1,
            _ => {}
        }
        i += 1;
    }
    found
}

/// The rules of `css` (outside `@keyframes`) that delay an animation to time it without being
/// under `.active`: where each starts, and its selector. `easings` are custom properties that
/// hold an easing, not a time.
pub(super) fn untimed_delays<'a>(css: &'a str, easings: &HashSet<&str>) -> Vec<(usize, &'a str)> {
    style_rules(css)
        .into_iter()
        .filter(|(_, selector, body)| {
            let ungated = selector.split(',').any(|part| !part.contains(".active"));
            ungated && delays_to_time(body, easings)
        })
        .map(|(at, selector, _)| (at, selector))
        .collect()
}

/// The names of the `@keyframes` in `css` whose last frame (`to` or `100%`) hides what they
/// animate: no opacity, no size, or not shown at all.
pub(super) fn hiding_keyframes(css: &str) -> HashSet<&str> {
    let mut found = HashSet::new();
    for (at, _) in css.match_indices("@keyframes") {
        let rest = &css[at + "@keyframes".len()..];
        let Some(brace) = rest.find('{') else {
            continue;
        };
        let name = rest[..brace].trim();
        // Each frame is `selectors { declarations }`; the block ends at a `}` with none open.
        let mut frames = &rest[brace + 1..];
        while let Some(open) = frames.find('{') {
            if frames[..open].contains('}') {
                break;
            }
            let close = frames[open..].find('}').map_or(frames.len(), |e| open + e);
            let last = frames[..open]
                .split(',')
                .any(|stop| matches!(stop.trim(), "to" | "100%"));
            if last && !name.is_empty() && hides(&frames[open + 1..close]) {
                found.insert(name);
            }
            frames = frames.get(close + 1..).unwrap_or("");
        }
    }
    found
}

/// Whether `declarations` leave an element unseen.
fn hides(declarations: &str) -> bool {
    declarations.split(';').any(|declaration| {
        let Some((name, value)) = declaration.split_once(':') else {
            return false;
        };
        let value = value.trim().trim_end_matches("!important").trim();
        let zero = |v: &str| v.trim_end_matches('%').parse::<f64>() == Ok(0.0);
        match name.trim().to_ascii_lowercase().as_str() {
            "opacity" => zero(value),
            "visibility" => value.eq_ignore_ascii_case("hidden"),
            "display" => value.eq_ignore_ascii_case("none"),
            "scale" => !value.is_empty() && value.split_whitespace().all(zero),
            "transform" => {
                let value = value.to_ascii_lowercase().replace(' ', "");
                value.contains("scale(0)") || value.contains("scale(0,0)")
            }
            _ => false,
        }
    })
}

/// How an animation is said to run, in the `animation` shorthand or set apart.
#[derive(Clone, Copy, Default)]
struct Run {
    /// A delay that times it to its slide (see [`delays_to_time`]); None while none is said.
    timed: Option<bool>,
    /// It keeps its last frame (`forwards` or `both`).
    kept: Option<bool>,
    /// It never ends.
    forever: bool,
    /// Whether it ends on the last of its keyframes, as far as its direction and count are
    /// said: backwards it ends on the first, back and forth on the one its count comes to.
    direction: Option<&'static str>,
    count: Option<f64>,
}

impl Run {
    /// What `words` (of the shorthand, or of a property set apart) say, over what `self` has.
    fn with(mut self, words: &[&str]) -> Self {
        for word in words {
            let word = word.trim_matches(',');
            match word {
                "forwards" | "both" => self.kept = Some(true),
                "none" | "backwards" => self.kept = Some(false),
                "infinite" => self.forever = true,
                "normal" => self.direction = None,
                "reverse" => self.direction = Some("reverse"),
                "alternate" => self.direction = Some("alternate"),
                "alternate-reverse" => self.direction = Some("alternate-reverse"),
                _ => {
                    if let Ok(count) = word.parse::<f64>() {
                        self.count = Some(count);
                        self.forever = false;
                    }
                }
            }
        }
        self
    }

    /// Whether it stays on the last of its keyframes for good.
    fn ends_on_last_frame(&self) -> bool {
        let count = self.count.unwrap_or(1.0);
        // Part of a round ends between frames.
        let whole = count.fract() == 0.0 && count >= 1.0;
        let odd = count % 2.0 == 1.0;
        let last = match self.direction {
            None => true,
            Some("alternate") => odd,
            Some("alternate-reverse") => !odd,
            Some(_) => false,
        };
        self.timed == Some(true) && self.kept == Some(true) && !self.forever && whole && last
    }
}

/// The rules of `css` under `.active` that time an animation to its slide (see
/// [`delays_to_time`]) which leaves what it animates hidden: where each starts, its selector,
/// and the keyframes, one of `hiding`, that it ends on. An animation that does not keep its last
/// frame (no `forwards` or `both`) hides nothing once it is over, one that repeats forever never
/// is, and one played backwards or back and forth may end on its first frame. The delay, the
/// fill mode, the count and the direction may each be in the `animation` shorthand or set apart
/// after it (the shorthand sets them all, so what is set apart before it counts for nothing).
pub(super) fn timed_exits<'a>(
    css: &'a str,
    easings: &HashSet<&str>,
    hiding: &HashSet<&'a str>,
) -> Vec<(usize, &'a str, &'a str)> {
    let mut found = Vec::new();
    for (at, selector, body) in style_rules(css) {
        if !selector.contains(".active") {
            continue;
        }
        // What the rule sets apart, for all of its animations, and the animations it names:
        // each with what the shorthand says of it.
        let mut apart = Run::default();
        let mut named: Vec<(&str, Run)> = Vec::new();
        for declaration in body.split(';') {
            let Some((name, value)) = declaration.split_once(':') else {
                continue;
            };
            let value = value.trim().trim_end_matches("!important").trim();
            let words = css_words(value);
            match name.trim().to_ascii_lowercase().as_str() {
                "animation-name" => {
                    // The names change; how the shorthand said they run does not.
                    let run = named.first().map_or_else(Run::default, |(_, run)| *run);
                    named = css_items(value)
                        .into_iter()
                        .map(|n| (n.trim(), run))
                        .collect();
                }
                "animation-delay" => apart.timed = Some(delays_to_time(declaration, easings)),
                "animation-fill-mode" | "animation-direction" => apart = apart.with(&words),
                "animation-iteration-count" => {
                    apart.forever = false;
                    apart = apart.with(&words);
                }
                "animation" => {
                    apart = Run::default();
                    named = css_items(value)
                        .into_iter()
                        .flat_map(|one| {
                            let words = css_words(one);
                            let timed = delays_to_time(&format!("animation:{one}"), easings);
                            let run = Run {
                                timed: Some(timed),
                                ..Run::default()
                            }
                            .with(&words);
                            words.into_iter().map(move |word| (word, run))
                        })
                        .collect();
                }
                _ => {}
            }
        }
        let exit = named.into_iter().find_map(|(name, said)| {
            let name = hiding.get(name).copied()?;
            // What is set apart after the shorthand is over what it said.
            let run = Run {
                timed: apart.timed.or(said.timed),
                kept: apart.kept.or(said.kept),
                forever: apart.forever || (said.forever && apart.count.is_none()),
                direction: apart.direction.or(said.direction),
                count: apart.count.or(said.count),
            };
            run.ends_on_last_frame().then_some(name)
        });
        if let Some(name) = exit {
            found.push((at, selector, name));
        }
    }
    found
}

/// Whether `word` starts a CSS function that computes a value (a time, where one may stand).
fn computed(word: &str) -> bool {
    let word = word.trim_start().to_ascii_lowercase();
    ["calc(", "min(", "max(", "clamp("]
        .iter()
        .any(|function| word.starts_with(function))
}

/// Whether `declarations` delay an animation by [`TIMED_DELAY`] or more, or by a `var()` or a
/// computed time (`calc()`, `min()`, `max()`, `clamp()`), as times set per element are: in
/// `animation-delay`, or as the second time of the `animation` shorthand, where a `var()` of one
/// of the `easings` is the easing, not a time.
fn delays_to_time(declarations: &str, easings: &HashSet<&str>) -> bool {
    let easing = |word: &str| {
        word.strip_prefix("var(")
            .and_then(|rest| rest.split([',', ')']).next())
            .is_some_and(|name| easings.contains(name.trim()))
    };
    let timed = |value: &str| {
        let value = value.trim();
        value.starts_with("var(")
            || computed(value)
            || seconds(value).is_some_and(|s| s >= TIMED_DELAY)
    };
    declarations.split(';').any(|declaration| {
        let Some((name, value)) = declaration.split_once(':') else {
            return false;
        };
        let value = value.trim().trim_end_matches("!important").trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "animation-delay" => css_items(value).into_iter().any(timed),
            "animation" => css_items(value).into_iter().any(|one| {
                // The first time is the duration, the second the delay.
                let times: Vec<&str> = css_words(one)
                    .into_iter()
                    .filter(|w| {
                        seconds(w).is_some() || (w.starts_with("var(") && !easing(w)) || computed(w)
                    })
                    .collect();
                times.get(1).is_some_and(|delay| timed(delay))
            }),
            _ => false,
        }
    })
}

/// `css` with each comment blanked out, everything else where it was: what is commented out
/// styles nothing. A `/*` in a string or a `url()` starts no comment.
pub(super) fn without_comments(css: &str) -> String {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len());
    // Where what is not yet copied starts.
    let mut kept = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            quote @ (b'"' | b'\'') => {
                i += 1;
                while i < bytes.len() && bytes[i] != quote && bytes[i] != b'\n' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'(' if css[..i].to_ascii_lowercase().ends_with("url") => {
                // Unquoted, an address ends at the bracket; quoted, the string is skipped above.
                let rest = css[i + 1..].trim_start();
                if rest.starts_with(['"', '\'']) {
                    i += 1;
                } else {
                    i = css[i..].find(')').map_or(bytes.len(), |e| i + e + 1);
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let end = css[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |e| i + 2 + e + 2);
                out.push_str(&css[kept..i]);
                // Line breaks stay, and a space for every other byte, so places still are the same.
                out.extend(
                    css[i..end]
                        .bytes()
                        .map(|b| if b == b'\n' { '\n' } else { ' ' }),
                );
                kept = end;
                i = end;
            }
            _ => i += 1,
        }
    }
    out.push_str(&css[kept.min(css.len())..]);
    out
}

/// Custom properties `html` sets to an easing (`--spring: cubic-bezier(…)`), in its styles or
/// inline: in the `animation` shorthand such a `var()` sits where a delay may, but is none.
pub(super) fn easing_vars(html: &str) -> HashSet<&str> {
    let mut found = HashSet::new();
    for (at, _) in html.match_indices("--") {
        let rest = &html[at..];
        let name_end = rest[2..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .map_or(rest.len(), |e| e + 2);
        let Some(value) = rest[name_end..].trim_start().strip_prefix(':') else {
            continue;
        };
        let value = value.trim_start().to_ascii_lowercase();
        let easing = [
            "cubic-bezier(",
            "steps(",
            "linear(",
            "ease",
            "step-start",
            "step-end",
        ]
        .iter()
        .any(|start| value.starts_with(start));
        if easing && name_end > 2 {
            found.insert(&rest[..name_end]);
        }
    }
    found
}

/// The items of a comma-separated CSS value: a comma inside a function call (the easing
/// `cubic-bezier(.2, .8, .2, 1)`) separates none.
fn css_items(value: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (i, c) in value.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth <= 0 => {
                items.push(&value[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    items.push(&value[start..]);
    items
}

/// The words of a CSS value, a function call with its arguments being one.
fn css_words(value: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let (mut depth, mut start) = (0, None);
    for (i, c) in value.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if c.is_whitespace() && depth == 0 => {
                if let Some(s) = start.take() {
                    words.push(&value[s..i]);
                }
                continue;
            }
            _ => {}
        }
        start.get_or_insert(i);
    }
    if let Some(s) = start {
        words.push(&value[s..]);
    }
    words
}

/// A CSS time in seconds: `s` or `ms`; None for anything else.
fn seconds(time: &str) -> Option<f64> {
    let time = time.trim().to_ascii_lowercase();
    if let Some(ms) = time.strip_suffix("ms") {
        return ms.parse::<f64>().ok().map(|ms| ms / 1000.0);
    }
    time.strip_suffix('s')?.parse().ok()
}

/// Where `css` tilts something in 3D by more than [`STEEPEST_TILT`], and by how much, in degrees.
pub(super) fn steep_tilts(css: &str) -> Vec<(usize, f64)> {
    let lower = css.to_ascii_lowercase();
    let mut found = Vec::new();
    for function in ["rotatex(", "rotatey(", "rotate3d("] {
        for (at, _) in lower.match_indices(function) {
            let args = &lower[at + function.len()..];
            let Some(close) = args.find(')') else {
                continue;
            };
            // rotate3d(x, y, z, angle) tilts in 3D unless it turns about z alone.
            let args = &args[..close];
            let angle = if function == "rotate3d(" {
                let parts: Vec<&str> = args.split(',').map(str::trim).collect();
                let flat =
                    parts.len() == 4 && parts[..2].iter().all(|p| p.parse::<f64>() == Ok(0.0));
                if parts.len() != 4 || flat {
                    continue;
                }
                parts[3]
            } else {
                args.trim()
            };
            if let Some(degrees) = degrees(angle).filter(|d| {
                d.abs() % 180.0 > STEEPEST_TILT && d.abs() % 180.0 < 180.0 - STEEPEST_TILT
            }) {
                found.push((at, degrees.abs()));
            }
        }
    }
    found.sort_by_key(|(at, _)| *at);
    found
}

/// A CSS angle in degrees: `deg`, `rad`, `grad` or `turn`; None for anything else (a `var()`).
fn degrees(angle: &str) -> Option<f64> {
    let angle = angle.trim();
    let split = angle.find(|c: char| c.is_ascii_alphabetic())?;
    let value: f64 = angle[..split].trim().parse().ok()?;
    Some(match &angle[split..] {
        "deg" => value,
        "rad" => value.to_degrees(),
        "grad" => value * 0.9,
        "turn" => value * 360.0,
        _ => return None,
    })
}

/// `@keyframes` blocks in `css` that set `transform`: where each starts, and its name.
pub(super) fn transform_keyframes(css: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    for (at, _) in css.match_indices("@keyframes") {
        let rest = &css[at + "@keyframes".len()..];
        let Some(brace) = rest.find('{') else {
            continue;
        };
        let name = rest[..brace].trim();
        let mut depth = 0;
        let body_end = rest[brace..]
            .char_indices()
            .find_map(|(i, c)| {
                match c {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
                (depth == 0).then_some(brace + i)
            })
            .unwrap_or(rest.len());
        if !name.is_empty() && sets_property(&rest[brace..body_end], "transform") {
            found.push((at, name));
        }
    }
    found
}

/// Whether `css` declares `property` itself (not, say, `text-transform` or `transform-origin`).
pub(super) fn sets_property(css: &str, property: &str) -> bool {
    css.match_indices(property).any(|(i, _)| {
        let before = css[..i].chars().next_back();
        let after = css[i + property.len()..].trim_start();
        !before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-') && after.starts_with(':')
    })
}

/// Whether a rule whose selector mentions `.reveal` uses the keyframes `name`.
pub(super) fn animates_reveal(css: &str, name: &str) -> bool {
    css.match_indices(name).any(|(i, _)| {
        let word =
            |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if word(css[..i].chars().next_back()) || word(css[i + name.len()..].chars().next()) {
            return false;
        }
        let Some(open) = css[..i].rfind('{') else {
            return false;
        };
        let selector_start = css[..open].rfind('}').map_or(0, |b| b + 1);
        let selector = &css[selector_start..open];
        !selector.contains("@keyframes")
            && selector.contains(".reveal")
            && css[open..i].find('}').is_none()
    })
}
