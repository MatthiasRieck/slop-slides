//! Which of the files around a deck its markup refers to.
//!
//! Git names a file as it is on disk (`assets/my dot.png`), while a deck may write the same
//! name as a URL does (`assets/my%20dot.png`, `&amp;` for `&`, a leading `./`). And a path that
//! merely occurs in the text is not a reference: `logo.png` is not in use because
//! `assets/logo.png` is, nor `notes.txt` because a slide mentions it.

use percent_encoding::percent_decode_str;

/// Markup read for the files it refers to.
pub(super) struct References(String);

impl References {
    pub(super) fn of(markup: &str) -> Self {
        // As a browser reads a reference: the entities of the attribute first, then the URL's
        // escapes.
        let text = markup
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&amp;", "&");
        Self(percent_decode_str(&text).decode_utf8_lossy().into_owned())
    }

    /// Whether an attribute's value or a `url(…)` is the file `path`, given from the deck's
    /// folder: the whole of it, with or without a leading `./`, a query or a fragment.
    pub(super) fn names(&self, path: &str) -> bool {
        let text = self.0.as_str();
        !path.is_empty()
            && text.match_indices(path).any(|(at, _)| {
                let before = &text[..at];
                let before = before.strip_suffix("./").unwrap_or(before);
                let ends = match text[at + path.len()..].chars().next() {
                    Some(next) => {
                        matches!(next, '"' | '\'' | ')' | '?' | '#' | '>') || next.is_whitespace()
                    }
                    None => true,
                };
                ends && before.ends_with(['"', '\'', '(', '='])
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(markup: &str, path: &str) -> bool {
        References::of(markup).names(path)
    }

    #[test]
    fn a_reference_is_a_whole_attribute_value_or_url() {
        assert!(names("<img src=\"assets/a.png\">", "assets/a.png"));
        assert!(names("<img src='./assets/a.png?v=2'>", "assets/a.png"));
        assert!(names("<link href=assets/a.css>", "assets/a.css"));
        assert!(names("<a href=notes.txt >x</a>", "notes.txt"));
        assert!(names("background: url(assets/a.png)", "assets/a.png"));
        assert!(names(
            "background: url('assets/a.svg#mark')",
            "assets/a.svg"
        ));
    }

    #[test]
    fn part_of_another_path_is_not_a_reference() {
        assert!(!names("<img src='assets/logo.png'>", "logo.png"));
        assert!(!names("<img src='assets/data.png'>", "a.png"));
        assert!(!names("<img src='assets/a.png.bak'>", "assets/a.png"));
        assert!(!names("<img src='more/assets/a.png'>", "assets/a.png"));
        assert!(!names("<img src='assets/a.png'>", ""));
    }

    #[test]
    fn a_name_in_the_text_of_a_slide_is_not_a_reference() {
        assert!(!names("<p>See notes.txt for more</p>", "notes.txt"));
        assert!(!names("<p>notes.txt</p>", "notes.txt"));
    }

    #[test]
    fn reads_names_written_as_urls() {
        assert!(names(
            "<img src=\"assets/my%20dot.png\">",
            "assets/my dot.png"
        ));
        assert!(names(
            "<img src=\"assets/my dot.png\">",
            "assets/my dot.png"
        ));
        assert!(names(
            "<img src=\"assets/caf%C3%A9.png\">",
            "assets/café.png"
        ));
        assert!(names("<img src=\"assets/a&amp;b.png\">", "assets/a&b.png"));
        assert!(names("<img src=\"assets/50%25.png\">", "assets/50%.png"));
    }
}
