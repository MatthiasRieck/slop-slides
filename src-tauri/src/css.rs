//! What the linter and the styles of pasted slides (see [`crate::pasted_styles`]) both need to
//! know of CSS text: where its comments are.

use std::ops::Range;

/// Where the comments of `css` are, each from its `/*` to the end of its `*/` (or to the end of
/// the text, for one never closed). A `/*` in a string or a `url()` starts no comment.
fn comments(css: &str) -> Vec<Range<usize>> {
    let bytes = css.as_bytes();
    let mut found = Vec::new();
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
            b'(' if i >= 3 && bytes[i - 3..i].eq_ignore_ascii_case(b"url") => {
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
                found.push(i..end);
                i = end;
            }
            _ => i += 1,
        }
    }
    found
}

/// `css` with each comment blanked out, everything else where it was: what is commented out
/// styles nothing. A `/*` in a string or a `url()` starts no comment.
pub(crate) fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    // Where what is not yet copied starts.
    let mut kept = 0;
    for comment in comments(css) {
        out.push_str(&css[kept..comment.start]);
        // Line breaks stay, and a space for every other byte, so places still are the same.
        out.extend(
            css[comment.clone()]
                .bytes()
                .map(|b| if b == b'\n' { '\n' } else { ' ' }),
        );
        kept = comment.end;
    }
    out.push_str(&css[kept.min(css.len())..]);
    out
}

/// `css` with its comments taken out, and with them the lines that held nothing else: the
/// styles a deck hands on with its slides (see [`crate::pasted_styles::own_styles`]). A comment
/// between two words leaves an empty one, `/**/`: it kept them apart without being white
/// space, which between two parts of a selector (`.btn/* variant */.primary`) would say
/// something else.
pub(crate) fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut kept = 0;
    // Where the line being written starts in `out`, and whether it holds white space only.
    let mut line_start = 0;
    let mut blank = true;
    let keep = |out: &mut String, text: &str, line_start: &mut usize, blank: &mut bool| {
        match text.rfind('\n') {
            Some(at) => {
                *line_start = out.len() + at + 1;
                *blank = text[at + 1..].trim().is_empty();
            }
            None => *blank &= text.trim().is_empty(),
        }
        out.push_str(text);
    };
    for comment in comments(css) {
        keep(
            &mut out,
            &css[kept.min(comment.start)..comment.start],
            &mut line_start,
            &mut blank,
        );
        let rest = &css[comment.end..];
        // What follows on the line: nothing but white space, or something to keep.
        let next = rest.find(|c: char| c == '\n' || !c.is_whitespace());
        let ends_line = !next.is_some_and(|at| rest.as_bytes()[at] != b'\n');
        if blank && ends_line {
            // The whole line goes: its indent, and its line break.
            out.truncate(line_start);
            kept = next.map_or(css.len(), |at| comment.end + at + 1);
        } else {
            let apart = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
            if apart(out.chars().next_back()) && apart(rest.chars().next()) {
                out.push_str("/**/");
            }
            kept = comment.end;
        }
    }
    keep(
        &mut out,
        &css[kept.min(css.len())..],
        &mut line_start,
        &mut blank,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blanks_comments_and_keeps_every_place() {
        let css = "a { color: red; /* b { x: y }\n */ }\n/* c */d {}";
        let blank = without_comments(css);
        assert_eq!(blank.len(), css.len());
        assert_eq!(blank, "a { color: red;              \n    }\n       d {}");
        assert_eq!(
            without_comments("a {} /* never closed"),
            "a {}                "
        );
        assert_eq!(without_comments(""), "");
    }

    #[test]
    fn a_comment_start_in_a_string_or_an_address_is_none() {
        for css in [
            r#"a::before { content: "/* not one */"; }"#,
            "a::before { content: '/* \\' still not */'; }",
            "a { background: url(http://x/*y*/z.png); }",
            "a { background: URL( 'a/*b*/c.png' ); }",
        ] {
            assert_eq!(without_comments(css), css);
            assert_eq!(strip_comments(css), css);
        }
        // A broken string ends with its line, as it does in a browser.
        assert_eq!(
            without_comments("a { content: \"x\n/* gone */ }"),
            "a { content: \"x\n           }"
        );
    }

    #[test]
    fn strips_comments_and_the_lines_they_had_to_themselves() {
        let css = "    @import url(\"x\");\n\n    /* Layouts shared by all:\n       title. */\n    .slide { color: red; /* why */ }\n    /* Swiss */\n    :root { --bg: #fff; }\n";
        assert_eq!(
            strip_comments(css),
            "    @import url(\"x\");\n\n    .slide { color: red;  }\n    :root { --bg: #fff; }\n"
        );
        assert_eq!(strip_comments("a /* x */ b { }"), "a  b { }");
        assert_eq!(
            strip_comments("a { b: c; /* x */\n  /* y */ /* z */\n}"),
            "a { b: c; \n}"
        );
        assert_eq!(strip_comments("  /* x */ a {}\n"), "   a {}\n");
        assert_eq!(strip_comments("/* only */"), "");
        assert_eq!(strip_comments("a {}\n/* never closed"), "a {}\n");
        assert_eq!(strip_comments(".a {}"), ".a {}");
    }

    #[test]
    fn a_comment_between_two_words_keeps_them_apart_without_a_space() {
        // No white space: two parts of one compound selector stay one compound.
        for (css, stripped) in [
            (".a/* x */.b { color: red }", ".a/**/.b { color: red }"),
            (".c/**/:hover{}", ".c/**/:hover{}"),
            ("a/* x */b { }", "a/**/b { }"),
            (
                "@media screen and/* x */(min-width: 1px) {}",
                "@media screen and/**/(min-width: 1px) {}",
            ),
            (".a { margin: 1/* x */.5px }", ".a { margin: 1/**/.5px }"),
            // White space on either side says it already.
            (".a /* x */.b {}", ".a .b {}"),
            (".a/* x */ .b {}", ".a .b {}"),
            (".a {}/* x */", ".a {}"),
            ("/* x */.a {}", ".a {}"),
        ] {
            assert_eq!(strip_comments(css), stripped, "{css}");
        }
    }

    #[test]
    fn stripping_comments_takes_time_in_line_with_the_text() {
        // Each of these took time with the square of its length: every comment looked at the
        // whole of its line, before it and after.
        for unit in ["/**/x", "x /* c */ ", "/* c */ ", " /* c */\n", "url( "] {
            let css = unit.repeat((1 << 20) / unit.len());
            let started = std::time::Instant::now();
            let stripped = strip_comments(&css);
            assert!(stripped.len() <= css.len(), "{unit:?}");
            assert!(without_comments(&css).len() == css.len(), "{unit:?}");
            let took = started.elapsed();
            assert!(took.as_secs() < 10, "{unit:?} took {took:?}");
        }
    }
}
