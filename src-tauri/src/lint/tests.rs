use super::*;
use crate::size::SlideSize;
use crate::{comments, review};
use deck::is_kebab_case;

const RUNTIME: &str = "<!-- slopslide:runtime-css (managed by SlopSlide, do not edit) -->\
        <!-- slopslide:runtime-js (managed by SlopSlide, do not edit) -->";

fn deck(body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<title>Talk</title>\n{RUNTIME}\n<style>:root {{ --bg: #fff; --ink: #111; }}</style><style>.slide {{}}</style>\n</head>\n<body>\n<main class=\"deck\">\n{body}\n</main>\n</body>\n</html>\n"
    )
}

fn rules(html: &str) -> Vec<&'static str> {
    lint(html, |p| p == "assets/logo.png", &[])
        .into_iter()
        .map(|i| i.rule)
        .collect()
}

#[test]
fn stuck_lines_name_an_element_on_their_slide_and_a_spot_on_it() {
    let line =
        |attrs: &str| format!(r#"<svg {attrs} viewBox="0 0 10 10"><path d="M0 0 L10 10"/></svg>"#);
    let clean = deck(&format!(
        r#"<section class="slide" id="a"><div id="box"></div><div id="other"></div>{}</section>"#,
        line(
            r#"data-from="box" data-from-at="50% 100%" data-to="other" data-to-at="0% 25.5% edge""#
        )
    ));
    let issues = lint(&clean, |_| true, &[]);
    assert!(
        !issues.iter().any(|i| i.rule.starts_with("stuck-line")),
        "{issues:?}"
    );

    let broken = deck(&format!(
        r#"<section class="slide" id="a"><div id="box"></div>{}{}{}{}{}</section><section class="slide" id="b"><div id="far"></div></section>"#,
        line(r#"data-to="far" data-to-at="50% 100%""#),
        line(r#"data-from-at="50% 50%""#),
        line(r#"data-to="here" data-to-at="center""#),
        line(r#"data-to="box" data-to-at="50% 100% border""#),
        line(r#"data-to="box" data-to-at="edge 50% 100%""#),
    ));
    let issues = lint(&broken, |_| true, &[]);
    let count = |rule| issues.iter().filter(|i| i.rule == rule).count();
    // `far` is on another slide, and `here` on none.
    assert_eq!(count("stuck-line-target"), 2);
    // `data-from-at` alone, `center` is no spot, and only `edge` may follow one, after it.
    assert_eq!(count("stuck-line-anchor"), 4);
    assert!(issues
        .iter()
        .filter(|i| i.rule.starts_with("stuck-line"))
        .all(|i| i.slide.as_deref() == Some("a")));
}

#[test]
fn morph_names_are_valid_and_unique_per_slide() {
    let source = deck(
        r#"<section class="slide" id="a"><img data-morph="hero" alt=""><div data-morph="hero"></div><p data-morph="Bad name">X</p></section><section class="slide" id="b"><img data-morph="hero" alt=""></section>"#,
    );
    let issues = lint(&source, |_| true, &[]);
    assert_eq!(
        issues
            .iter()
            .filter(|i| i.rule == "morph-duplicate")
            .count(),
        1
    );
    assert_eq!(issues.iter().filter(|i| i.rule == "morph-name").count(), 1);
}

#[test]
fn only_tags_carry_morph_names_and_stuck_ends() {
    // Text that reads like attributes is no tag: the checks look at what starts with `<`.
    let html = deck(
        r#"<section class="slide" id="a"><p>Write data-morph="Bad Name" > or data-to-at="x"> in text</p><P DATA-MORPH="Hero">x</P><svg><path data-from="gone" data-from-at="50% 50%"/></svg></section>"#,
    );
    let issues = lint(&html, |_| true, &[]);
    let count = |rule: &str| issues.iter().filter(|i| i.rule == rule).count();
    assert_eq!(count("morph-name"), 1, "the tag's, whatever its case");
    assert_eq!(count("stuck-line-target"), 1);
    assert_eq!(count("stuck-line-anchor"), 0);
}

#[test]
fn tags_and_attributes_are_read_whatever_their_case() {
    let html = deck(
        r#"<SECTION CLASS="slide" ID="a"><IMG SRC="https://example.com/x.png"><DIV ID="x" Id="y"><A HREF="JavaScript:void(0)">go</A></DIV><Script>1</Script></SECTION>"#,
    );
    let issues = lint(&html, |_| true, &[]);
    let message = |rule: &str| {
        let found = issues.iter().find(|i| i.rule == rule);
        found.map(|i| i.message.as_str()).unwrap_or_default()
    };
    assert!(
        issues
            .iter()
            .all(|i| i.rule != "unclosed-tag" && i.rule != "stray-end-tag"),
        "{issues:?}"
    );
    assert_eq!(
        message("duplicate-attribute"),
        "<div> has the attribute `id` more than once."
    );
    assert!(!message("remote-image").is_empty() && !message("img-alt").is_empty());
    assert!(!message("script-link").is_empty() && !message("script-in-slide").is_empty());
    let unclosed = lint(
        &deck("<section class=\"slide\" id=\"a\"><DIV><Span>x</DIV></section>"),
        |_| true,
        &[],
    );
    assert!(
        unclosed.iter().any(|i| i
            .message
            .starts_with("<span> is never closed (</div> on line")),
        "{unclosed:?}"
    );
}

#[test]
fn the_hero_morph_example_in_the_design_reference_is_clean() {
    let reference = include_str!("../../prompts/design-reference.md");
    let section = &reference[reference.find("## Hero Morphs").unwrap()..];
    let start = section.find("```html\n").unwrap() + "```html\n".len();
    let example = &section[start..start + section[start..].find("```").unwrap()];
    let (style, slides) = example.split_at(example.find("<section").unwrap());
    let html = deck(slides).replace("<style>.slide {}</style>", style.trim());
    assert_eq!(
        lint(&html, |_| true, &[])
            .into_iter()
            .map(|i| i.rule)
            .collect::<Vec<_>>(),
        Vec::<&str>::new()
    );
    assert_eq!(example.matches(r#"data-morph="orbit""#).count(), 3);
}

#[test]
fn a_clean_deck_passes() {
    let html = deck(
        r#"<section class="slide" id="intro">
  <h1 class="reveal">Hi</h1>
  <p>Unclosed paragraphs are fine<p>and so is this
  <ul><li>one<li>two</ul>
  <img src="assets/logo.png" alt="Logo"><br>
  <svg viewBox="0 0 10 10"><path d="M0 0"/><circle r="1" /></svg>
  <aside class="notes">Say hi</aside>
</section>
<!-- <div> commented out -->
<section class="slide" id="plan-2025" data-hidden><p>Plan</p></section>"#,
    );
    assert_eq!(lint(&html, |p| p == "assets/logo.png", &[]), vec![]);
}

fn stroke() -> review::Stroke {
    review::Stroke {
        tool: review::InkTool::Pen,
        color: "#ef4444".into(),
        points: vec![[0.5, 0.5]],
    }
}

fn commented() -> String {
    let comment = comments::Comment {
        id: "first".into(),
        text: "Bigger".into(),
        x: 0.5,
        y: 0.5,
        target: None,
        area: None,
        time: None,
    };
    let on_area = comments::Comment {
        id: "second".into(),
        text: "Too crowded".into(),
        area: Some(comments::Area {
            shape: comments::Shape::Lasso,
            points: vec![[0.1, 0.1], [0.5, 0.1], [0.3, 0.4]],
        }),
        ..comment.clone()
    };
    let on_a_moment = comments::Comment {
        id: "third".into(),
        text: "Too fast".into(),
        time: Some(3.25),
        ..comment.clone()
    };
    comments::write(
        &deck(r#"<section class="slide" id="intro"><p>Hi</p></section>"#),
        &[("intro".to_string(), vec![comment, on_area, on_a_moment])].into(),
    )
}

#[test]
fn accepts_comments() {
    let html = commented();
    assert!(html.contains(comments::START));
    assert_eq!(rules(&html), Vec::<&str>::new());
}

#[test]
fn flags_damaged_or_misplaced_comments() {
    let html = commented();
    assert_eq!(
        rules(&html.replace("\"Bigger\"", "\"\"")),
        ["comments-invalid"]
    );
    assert_eq!(
        rules(&html.replace(comments::END, "")),
        ["comments-invalid"]
    );
    assert_eq!(
        rules(&html.replace("\"lasso\"", "\"blob\"")),
        ["comments-invalid"]
    );
    // A comment's moment is seconds since its slide showed: a number, and not before that.
    assert!(html.contains("\"time\":3.25"));
    for bad in ["\"time\":-3.25", "\"time\":\"soon\""] {
        assert_eq!(
            rules(&html.replace("\"time\":3.25", bad)),
            ["comments-invalid"]
        );
    }
    let block = &html[comments::block_range(&html).unwrap()];
    let inside = deck(&format!(
        r#"<section class="slide" id="intro"><p>Hi</p>{block}</section>"#
    ));
    let found = rules(&inside);
    assert!(found.contains(&"comments-misplaced"), "{found:?}");
}

#[test]
fn accepts_review_marks() {
    let marks = [("intro".to_string(), vec![stroke()])].into();
    let html = review::write(
        &deck(r#"<section class="slide" id="intro"><p>Hi</p></section>"#),
        &marks,
    );
    assert!(html.contains(review::START));
    assert_eq!(rules(&html), Vec::<&str>::new());
}

#[test]
fn flags_damaged_or_misplaced_review_marks() {
    let marks = [("intro".to_string(), vec![stroke()])].into();
    let html = review::write(
        &deck(r#"<section class="slide" id="intro"><p>Hi</p></section>"#),
        &marks,
    );
    assert_eq!(rules(&html.replace("#ef4444", "red")), ["review-invalid"]);
    assert_eq!(rules(&html.replace(review::END, "")), ["review-invalid"]);
    let block = &html[review::block_range(&html).unwrap()];
    let inside = deck(&format!(
        r#"<section class="slide" id="intro"><p>Hi</p>{block}</section>"#
    ));
    let found = rules(&inside);
    assert!(found.contains(&"review-misplaced"), "{found:?}");
    let issue = lint(&html.replace("[[", "["), |_| true, &[]).remove(0);
    assert_eq!(
        issue.line,
        html[..html.find(review::START).unwrap()].lines().count()
    );
}

#[test]
fn the_app_templates_pass() {
    let template = include_str!("../../assets/deck-template.html").replace("{{TITLE}}", "Talk");
    let blank = include_str!("../../assets/blank-slide.html").replace("{{ID}}", "untitled");
    let with_slide = template.replace(
        "<main class=\"deck\">",
        &format!("<main class=\"deck\">\n    {blank}"),
    );
    let html = html::ensure_runtime(&with_slide);
    assert_eq!(rules(&html), Vec::<&str>::new());
}

#[test]
fn accepts_the_player_flag_script_in_the_runtime_css_block() {
    let html = html::ensure_runtime(&deck(
        r#"<section class="slide" id="intro"><p>Hi</p></section>"#,
    ));
    let head = &html[..html.find("</head>").unwrap()];
    assert!(
        head.contains(html::PLAYER_FLAG),
        "flag script sits in <head>"
    );
    assert_eq!(rules(&html), Vec::<&str>::new());
}

#[test]
fn reports_unclosed_and_stray_tags_with_lines() {
    let html = deck("<section class=\"slide\" id=\"a\">\n<div><span>x</div>\n</section>\n</em>");
    let issues = lint(&html, |_| true, &[]);
    let unclosed = issues.iter().find(|i| i.rule == "unclosed-tag").unwrap();
    assert!(unclosed.message.contains("<span>"));
    assert_eq!(unclosed.line, 11);
    assert_eq!(unclosed.slide.as_deref(), Some("a"));
    let stray = issues.iter().find(|i| i.rule == "stray-end-tag").unwrap();
    assert!(stray.message.contains("</em>"));
    assert_eq!(stray.line, 13);
}

#[test]
fn reports_elements_left_open_at_the_end() {
    let html = deck("<section class=\"slide\" id=\"a\"><div>never closed</section>");
    assert!(rules(&html).contains(&"unclosed-tag"));
    let html = "<!DOCTYPE html><html><head><title>T</title></head><body><main class=\"deck\"><section class=\"slide\" id=\"a\">";
    let found = rules(html);
    assert_eq!(
        found.iter().filter(|r| **r == "unclosed-tag").count(),
        2,
        "{found:?}"
    );
}

#[test]
fn reports_unterminated_tags_and_comments() {
    assert!(rules(&deck(
        "<section class=\"slide\" id=\"a\"><img src=\"x></section>"
    ))
    .contains(&"unterminated-tag"));
    assert!(rules(&deck(
        "<!-- open forever <section class=\"slide\" id=\"a\"></section>"
    ))
    .contains(&"unclosed-comment"));
    // A lone `<` in text is not a tag.
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\"><p>1 < 2</p></section>"
        )),
        Vec::<&str>::new()
    );
}

#[test]
fn rejects_self_closing_html_elements_outside_svg() {
    let found = rules(&deck("<section class=\"slide\" id=\"a\"><div/></section>"));
    assert!(found.contains(&"self-closing-tag"));
    assert_eq!(rules(&deck("<section class=\"slide\" id=\"a\"><br/><img src=\"assets/logo.png\" alt=\"\"/></section>")), Vec::<&str>::new());
}

#[test]
fn ignores_markup_inside_scripts_styles_and_comments() {
    let html = deck("<section class=\"slide\" id=\"a\"></section>\n<script>const s = '<div><img src=x>';</script>")
        .replace(".slide {}", ".slide {} /* <div> <img src=x> */");
    assert_eq!(rules(&html), Vec::<&str>::new());
}

#[test]
fn reports_duplicate_attributes() {
    assert!(rules(&deck(
        "<section class=\"slide\" id=\"a\"><p class=\"x\" class=\"y\">x</p></section>"
    ))
    .contains(&"duplicate-attribute"));
}

#[test]
fn checks_document_structure() {
    let found = rules(
        "<html><head></head><body><section class=\"slide\" id=\"a\"></section></body></html>",
    );
    for rule in [
        "doctype",
        "title",
        "deck-container",
        "runtime-missing",
        "slide-outside-deck",
    ] {
        assert!(found.contains(&rule), "{rule} missing from {found:?}");
    }
}

#[test]
fn checks_slide_ids() {
    let found = rules(&deck(
        r#"<section class="slide"></section>
<section class="slide" id="a"></section>
<section class="slide" id="a"></section>
<section class="slide" id="Big_Title"></section>"#,
    ));
    assert_eq!(
        found,
        ["slide-id-missing", "slide-id-duplicate", "slide-id-format"]
    );
    assert!(is_kebab_case("q3-plan-2"));
    assert!(!is_kebab_case("-a") && !is_kebab_case("a--b") && !is_kebab_case("A"));
}

#[test]
fn rejects_slide_id_styles_including_nested_and_escaped_selectors() {
    let styled = |css: &str| {
        deck(
            r#"<section class="slide layout-title" id="title"></section>
<section class="slide" id="title-copy"></section>"#,
        )
        .replace(
            "<style>.slide {}</style>",
            &format!("<style>\n{css}\n</style>"),
        )
    };
    for selector in [
        "#title",
        "section#title .card",
        "#title:hover",
        ".other, #title > h1",
        ":is(#title, .other)",
        ":where(#title)",
        "[id=title] .card",
        "[id=\"title\"]",
        r"#\74 itle",
        "#title-copy",
    ] {
        for css in [
            format!("{selector} {{ color: red; }}"),
            format!("@media print {{ {selector} {{ color: red; }} }}"),
            format!(".deck {{ color: black; & {selector} {{ color: red; }} }}"),
        ] {
            let issues = lint(&styled(&css), |_| true, &[]);
            assert_eq!(issues.len(), 1, "{css}: {issues:?}");
            assert_eq!(issues[0].rule, "slide-id-style");
            assert_eq!(issues[0].severity, Severity::Error);
            assert_eq!(issues[0].line, 7);
            assert_eq!(
                issues[0].slide.as_deref(),
                Some(if selector == "#title-copy" {
                    "title-copy"
                } else {
                    "title"
                })
            );
            assert!(format_report(&issues).contains("reusable layout class"));
        }
    }
    let fixed = styled(".layout-title { color: red; } .layout-title .card { padding: 20px; }");
    assert!(lint(&fixed, |_| true, &[]).is_empty());
}

#[test]
fn slide_id_styles_ignore_declarations_comments_strings_and_other_ids() {
    let source =
        deck(r##"<section class="slide" id="abc"><svg><path id="icon"/></svg></section>"##)
            .replace(
                "<style>.slide {}</style>",
                r##"<style>
/* #abc { color: red; } */
#icon { fill: red; }
#abc-longer { color: red; }
.layout { color: #abc; --color: #abc; content: "#abc { }"; background: url(#abc); }
[data-label="#abc"] { color: blue; }
@supports (color: #abc) { .layout { color: #abc; } }
</style>"##,
            );
    assert!(lint(&source, |_| true, &[]).is_empty());
    let fake = format!(
        "{}<!-- <style>#abc {{}}</style> --><script>const s = '<style>#abc {{}}</style>';</script>",
        source
    );
    assert!(lint(&fake, |_| true, &[]).is_empty());
}

#[test]
fn slide_id_styles_report_each_selector_at_its_line_in_any_style_block() {
    let source = deck(r#"<section class="slide" id="title"></section>"#)
        .replace("<style>.slide {}</style>", "<style>\n#title { color: red; }\n@media print {\n#title h1 { color: black; }\n}\n</style>\n<style>#title { padding: 1px; }</style>");
    let issues = lint(&source, |_| true, &[]);
    assert_eq!(
        issues
            .iter()
            .map(|i| (i.rule, i.line, i.slide.as_deref()))
            .collect::<Vec<_>>(),
        vec![
            ("slide-id-style", 7, Some("title")),
            ("slide-id-style", 9, Some("title")),
            ("slide-id-style", 12, Some("title")),
        ]
    );
}

#[test]
fn copying_a_slide_does_not_silence_id_style_errors_or_rewrite_css() {
    let css = "#title { padding: 52px 60px; }\n#title .hero-image { width: 700px; }";
    let source = deck(
        r#"<section class="slide" id="title"><img class="hero-image" src="assets/logo.png" alt="Logo"></section>"#,
    )
    .replace(".slide {}", css);
    let before = lint(&source, |_| true, &[]);
    let (copied, copy_id) = html::duplicate(&source, "title").unwrap();

    assert_eq!(copy_id, "title-copy");
    assert_eq!(html::find_slides(&copied).len(), 2);
    assert!(copied.contains(&format!("<style>{css}</style>")));
    assert_eq!(lint(&copied, |_| true, &[]), before);
    assert_eq!(before.len(), 2);
    assert!(before.iter().all(|issue| issue.rule == "slide-id-style"
        && issue.severity == Severity::Error
        && issue.slide.as_deref() == Some("title")));
}

#[test]
fn class_based_repair_passes_lint_and_survives_repeated_copying() {
    let source = deck(r#"<section class="slide" id="title"><h1>AI-KIT</h1></section>"#).replace(
        ".slide {}",
        "#title { padding: 52px 60px; } #title h1 { font-size: 100px; }",
    );
    assert_eq!(rules(&source), ["slide-id-style", "slide-id-style"]);

    // The agent's repair changes styling hooks, retaining the slide identity/content.
    let repaired = source
        .replace("class=\"slide\"", "class=\"slide layout-title\"")
        .replace("#title", ".layout-title");
    let (once, first_id) = html::duplicate(&repaired, "title").unwrap();
    let (twice, second_id) = html::duplicate(&once, &first_id).unwrap();
    assert_ne!(first_id, second_id);
    for version in [&repaired, &once, &twice] {
        assert!(lint(version, |_| true, &[]).is_empty());
        assert!(version.contains(".layout-title { padding: 52px 60px; }"));
        assert!(version.contains(".layout-title h1 { font-size: 100px; }"));
        for slide in html::find_slides(version) {
            let markup = &version[slide.range];
            assert!(markup.contains("class=\"slide layout-title\""));
            assert!(markup.contains("<h1>AI-KIT</h1>"));
        }
    }
}

#[test]
fn slide_id_styles_reject_grouping_rules_and_copy_id_workarounds() {
    let source = deck(
        r#"<section class="slide" id="title"></section>
<section class="slide" id="title-copy" data-hidden></section>"#,
    );
    for css in [
        "@layer layouts { @supports (display: grid) { #title .card { display: grid; } } }",
        "@container (width > 100px) { #title { color: red; } }",
        "@scope (#title) { .card { color: red; } }",
        ":is(#title, #title-copy) .card { color: red; }",
        "#title, #title-copy { color: red; }",
    ] {
        let styled = source.replace(".slide {}", css);
        let issues = lint(&styled, |_| true, &[]);
        let slides: Vec<_> = issues.iter().map(|i| i.slide.as_deref()).collect();
        assert_eq!(
            slides,
            if css.contains("#title-copy") {
                vec![Some("title"), Some("title-copy")]
            } else {
                vec![Some("title")]
            },
            "{css}: {issues:?}"
        );
        assert!(issues
            .iter()
            .all(|i| i.rule == "slide-id-style" && i.severity == Severity::Error));
    }
}

#[test]
fn flags_timing_the_app_cannot_read() {
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\" data-duration=\"12.5\" data-narration-start=\"-1.5\"></section>"
        )),
        Vec::<&str>::new()
    );
    for value in ["soon", "0.1", "-3", ""] {
        assert_eq!(
            rules(&deck(&format!(
                "<section class=\"slide\" id=\"a\" data-duration=\"{value}\"></section>"
            ))),
            ["duration-value"]
        );
    }
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\" data-narration-start=\"later\"></section>"
        )),
        ["narration-start-value"]
    );
}

#[test]
fn flags_narration_that_starts_after_its_slide_ends() {
    let slide = |attrs: &str| {
        rules(&deck(&format!(
            "<section class=\"slide\" id=\"a\" {attrs}></section>"
        )))
    };
    assert_eq!(
        slide("data-duration=\"4\" data-narration-start=\"5\""),
        ["narration-start-after-end"]
    );
    assert_eq!(
        slide("data-duration=\"4\" data-narration-start=\"4\""),
        ["narration-start-after-end"]
    );
    for fine in [
        "data-duration=\"4\" data-narration-start=\"3.9\"",
        "data-duration=\"4\" data-narration-start=\"-2\"",
        // Without a pinned length the slide lasts its narration out.
        "data-narration-start=\"30\"",
        "data-duration=\"4\"",
    ] {
        assert!(slide(fine).is_empty(), "{fine}");
    }
    // A value the app cannot read is reported as that alone.
    assert_eq!(
        slide("data-duration=\"soon\" data-narration-start=\"5\""),
        ["duration-value"]
    );
}

#[test]
fn reports_narration_that_waits_for_audio_still_playing() {
    use crate::narration::timeline::Overlap;
    let source = deck(
        "<section class=\"slide\" id=\"song\"></section>\n<section class=\"slide\" id=\"talk\"></section>",
    );
    let overlap = |slide: &str, after_end| Overlap {
        slide: slide.into(),
        under: "song".into(),
        waits: 2.54,
        after_end,
    };
    let slides = html::find_slides(&source);
    let issues = narration_overlaps(
        &source,
        &slides,
        &[overlap("talk", true), overlap("gone", false)],
    );
    assert_eq!(issues.len(), 1, "slides no longer there are skipped");
    let issue = &issues[0];
    assert_eq!(
        (issue.rule, issue.severity),
        ("narration-overlap", Severity::Warning)
    );
    assert_eq!(issue.slide.as_deref(), Some("talk"));
    assert!(
        issue.message.contains("slide `song` still plays")
            && issue
                .message
                .contains("waits 2.5 s, after the slide stopped showing"),
        "{}",
        issue.message
    );
    assert!(narration_overlaps(&source, &slides, &[]).is_empty());
    // The line and slide are those the lint itself gives an issue at the slide's start.
    let at = source.find("<section class=\"slide\" id=\"talk\"").unwrap();
    let l = Linter::new(&source, &slides, &[]);
    assert_eq!(issue.line, l.line(at));
    assert_eq!(issue.slide, l.slide_at(at));
}

#[test]
fn the_slide_a_place_is_in_is_found_as_a_walk_over_the_slides_would() {
    let html = deck(
        "<section class=\"slide\" id=\"a\"><p>A</p></section>\n<p>between</p><section class=\"slide\"><p>no id</p></section><section class=\"slide\" id=\"c\"></section>\n",
    );
    let slides = html::find_slides(&html);
    assert_eq!(slides.len(), 3);
    let l = Linter::new(&html, &slides, &[]);
    for at in 0..=html.len() {
        let walked = slides.iter().find(|s| s.range.contains(&at));
        assert_eq!(
            l.slide_span_at(at).map(|s| s.range.clone()),
            walked.map(|s| s.range.clone()),
            "at {at}"
        );
        assert_eq!(l.slide_at(at), walked.and_then(|s| s.id.clone()), "at {at}");
    }
    assert!(Linter::new("", &[], &[]).slide_span_at(0).is_none());
}

#[test]
fn flags_3d_tilts_exports_draw_flattened() {
    let with = |css: &str, slide: &str| {
        let html =
            deck(slide).replace("<style>.slide {}</style>", &format!("<style>{css}</style>"));
        rules(&html)
    };
    let plain = "<section class=\"slide\" id=\"a\"></section>";
    assert_eq!(
        with(
            ".floor { transform: perspective(900px) rotateX(58deg); }",
            plain
        ),
        ["steep-3d-tilt"]
    );
    for steep in [
        "rotateY(-50deg)",
        "rotateX(1rad)",
        "rotate3d(1, 0, 0, 0.2turn)",
        "ROTATEX(60DEG)",
    ] {
        assert_eq!(
            with(&format!(".a {{ transform: {steep}; }}"), plain),
            ["steep-3d-tilt"],
            "{steep}"
        );
    }
    for fine in [
        "rotateX(20deg)",
        "rotateY(-44deg)",
        "rotateX(45deg)",
        "rotateX(180deg)",
        "rotate(90deg)",
        "rotate3d(0, 0, 1, 90deg)",
        "rotateX(var(--tilt))",
    ] {
        assert!(
            with(&format!(".a {{ transform: {fine}; }}"), plain).is_empty(),
            "{fine}"
        );
    }
    // In an inline style too, but not on what the user tilted by hand.
    let inline = "<section class=\"slide\" id=\"a\"><div style=\"transform: rotateX(60deg)\">x</div></section>";
    assert_eq!(with(".slide {}", inline), ["steep-3d-tilt"]);
    let moved = inline.replace("<div style", "<div data-moved style");
    assert!(!with(".slide {}", &moved).contains(&"steep-3d-tilt"));
    // The editor writes the style first and marks the element after it.
    let moved = inline.replace("60deg)\"", "60deg)\" data-moved=\"\"");
    assert!(
        !with(".slide {}", &moved).contains(&"steep-3d-tilt"),
        "{moved}"
    );
    // Only the attribute itself counts, not a word in another one.
    let named = inline.replace("<div style", "<div class=\"not-data-moved\" style");
    assert_eq!(with(".slide {}", &named), ["steep-3d-tilt"]);
}

#[test]
fn tilt_lint_stays_fast_on_decks_with_many_inline_styles() {
    // A big deck: thousands of inline styles, none tilted (lint runs on every change).
    let body: String = (0..4000)
        .map(|i| format!("<p style=\"translate: {i}px 0; color: #123\">Word {i}</p>\n"))
        .collect();
    let html = deck(&format!(
        "<section class=\"slide\" id=\"a\">{body}</section>"
    ));
    let started = std::time::Instant::now();
    let found = rules(&html);
    assert!(!found.contains(&"steep-3d-tilt"), "{found:?}");
    // Quadratic in the deck's size this took seconds in debug builds.
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn flags_animations_timed_to_a_slide_that_start_with_the_deck() {
    let with = |css: &str| {
        rules(
            &deck("<section class=\"slide\" id=\"a\"></section>")
                .replace("<style>.slide {}</style>", &format!("<style>{css}</style>")),
        )
    };
    for untimed in [
        ".word { animation: pop 0.4s ease-out 3.2s both; }",
        ".word { animation: pop .4s var(--at) both; }",
        ".scene .tile { animation-delay: calc(var(--b0) + 0.5s); }",
        ".a, .slide.active .b { animation: pop 1s 2s; }",
        "@media (min-width: 1px) { .word { animation-delay: 1500ms; } }",
        ".a { opacity: 0; } .word { animation: spin 2s linear infinite, pop 1s 4s both; }",
        // The commas of an easing separate no animations.
        ".word { animation: pop 0.4s cubic-bezier(0.2, 0.8, 0.2, 1) 3.2s both; }",
        // A font import before the rule does not hide it.
        "@import url(https://fonts.googleapis.com/css2?family=Inter); .word { animation-delay: 2s; }",
        // A time worked out from the slide's own, however.
        ".word { animation-delay: max(var(--at), 1s); }",
        ".word { animation-delay: min(2s, var(--at)); }",
        ".word { animation-delay: clamp(1s, var(--at), 9s); }",
        ".word { animation: pop .4s ease max(var(--at), 1s) both; }",
        ".word { animation: pop .4s clamp(1s, calc(var(--i) * 1s), 9s) both; }",
        // A "/*" in a string or an address starts no comment.
        ".a::before { content: \"/*\"; } .word { animation-delay: 3s; }",
        ".a { background: url( img/*.png ); } .word { animation-delay: 3s; } .b::after { content: \"*/\"; }",
        // A comment among the declarations hides none of them.
        ".word { /* later: 0.2s */ animation-delay: 3s; }",
    ] {
        assert_eq!(with(untimed), ["untimed-animation-delay"], "{untimed}");
    }
    for fine in [
        ".slide.active .word { animation: pop 0.4s ease-out var(--at, 0s) both; }",
        ".logo { animation: spin 8s linear infinite; }",
        ".dot { animation: pulse 1s ease 0.2s infinite; }",
        ".slide.active .a, .slide.active .b { animation-delay: 2s; }",
        "@keyframes pop { 0% { opacity: 0; } 100% { opacity: 1; } } .x { color: red; }",
        "/* .word { animation-delay: 3s; } */ .x { color: red; }",
        // A declaration commented out delays nothing.
        ".word { /* animation-delay: 3s; */ color: red; }",
        ".word { animation: pop .4s both; /* animation: pop .4s 3s both; */ }",
        ".x { transition: opacity 0.3s 2s; }",
        ".badge { animation: pop 0.4s cubic-bezier(0.2, 0.8, 0.2, 1) both; }",
        // A var() holding an easing is no delay, set in the styles or inline.
        ":root { --spring: cubic-bezier(.3, 1.4, .5, 1); } .badge { animation: pop .4s var(--spring) both; }",
        ":root { --ease: ease-in-out; } .logo { animation: float 3s var(--ease) infinite; }",
    ] {
        assert!(with(fine).is_empty(), "{fine}: {:?}", with(fine));
    }
    // A var() holding a time still delays, beside an easing one.
    let both = ":root { --spring: cubic-bezier(.3, 1.4, .5, 1); --at: 2s; } .w { animation: pop .4s var(--spring) var(--at) both; }";
    assert_eq!(with(both), ["untimed-animation-delay"], "{both}");
}

#[test]
fn flags_timed_animations_that_leave_an_element_hidden() {
    let with = |css: &str| {
        rules(
            &deck("<section class=\"slide\" id=\"a\"></section>")
                .replace("<style>.slide {}</style>", &format!("<style>{css}</style>")),
        )
    };
    let out = "@keyframes out { from { opacity: 1; } to { opacity: 0; } }";
    for exit in [
        ".slide.active .hint { animation: out 0.4s ease 6s forwards; }",
        ".slide.active .hint { animation: in 0.4s 1s both, out .4s var(--gone) both; }",
        ".slide.active .hint { animation-name: out; animation-delay: 4s; animation-fill-mode: forwards; }",
        // The commas of an easing separate no animations.
        ".slide.active .hint { animation: out 0.6s cubic-bezier(0.5, 0, 0.9, 0.4) var(--t2) forwards; }",
        ".slide.active .hint { animation: in .4s cubic-bezier(.2, .8, .2, 1) both, out .5s cubic-bezier(.5, 0, 1, 1) 7s both; }",
        // The delay, the fill mode or both set apart from the shorthand, before or after it.
        ".slide.active .hint { animation: out .4s ease forwards; animation-delay: var(--at); }",
        ".slide.active .hint { animation: out .4s ease both; animation-delay: 3s; }",
        ".slide.active .hint { animation: out .4s 5s; animation-fill-mode: forwards; }",
        ".slide.active .hint { animation: out .4s; animation-delay: max(var(--at), 1s); animation-fill-mode: both; }",
        // Played the way it is written, said aloud.
        ".slide.active .hint { animation: out .4s 5s normal both; animation-direction: normal; }",
        // Back and forth, it ends hidden when its count comes to that; a direction or a count
        // set before the shorthand counts for nothing.
        ".slide.active .hint { animation: out .4s 5s alternate both; }",
        ".slide.active .hint { animation: out .4s 5s 3 alternate both; }",
        ".slide.active .hint { animation: out .4s 5s 2 alternate-reverse both; }",
        ".slide.active .hint { animation: out .4s 5s both; animation-direction: alternate; animation-iteration-count: 3; }",
        ".slide.active .hint { animation-direction: reverse; animation: out .4s 5s both; }",
        ".slide.active .hint { animation-iteration-count: infinite; animation: out .4s 5s both; }",
        ".slide.active .hint { animation: in .4s 5s both; animation-name: out; }",
        // A "/*" in a string or an address starts no comment.
        ".a::before { content: \"/*\"; } .slide.active .hint { animation: out .4s 5s both; }",
        ".a { background: url(img/*.png); } .slide.active .hint { animation: out .4s 5s both; }",
        ".a::before { content: 'it\\'s /*'; } .slide.active .hint { animation: out .4s 5s both; }",
        // A comment beside it changes nothing.
        ".slide.active .hint { /* leaves at the punchline */ animation: out .4s 5s both; }",
    ] {
        assert_eq!(with(&format!("{out} {exit}")), ["timed-exit"], "{exit}");
    }
    // Every way a last frame hides, also when it is not the last one written.
    for frames in [
        "0% { opacity: 1 } 100% { visibility: hidden }",
        "to { display: none; } from { opacity: 1; }",
        "50%, 100% { scale: 0 }",
        "to { transform: translateY(20px) scale(0); }",
    ] {
        let css = format!(
            "@keyframes gone {{ {frames} }} .slide.active .x {{ animation: gone 1s 3s both; }}"
        );
        assert_eq!(with(&css), ["timed-exit"], "{frames}");
    }
    for fine in [
        // An entrance, however it is timed.
        "@keyframes in { from { opacity: 0; } to { opacity: 1; } } .slide.active .w { animation: in .4s var(--at) both; }",
        // An exit that is not timed, one that does not keep its end, and one hidden only midway.
        ".slide.active .hint { animation: out 0.4s ease 0.3s forwards; }",
        ".slide.active .hint { animation: out 0.4s ease 6s; }",
        "@keyframes blink { 50% { opacity: 0; } to { opacity: 0.5; } } .slide.active .x { animation: blink 1s 3s both; }",
        // A loop that ends hidden each time round comes back: in the shorthand and set apart.
        ".slide.active .coin { animation: out 3s linear var(--d) infinite both; }",
        ".slide.active .coin { animation-name: out; animation-delay: 2s; animation-fill-mode: both; animation-iteration-count: infinite; }",
        // Played backwards, or back and forth, it may end on its first frame, where it shows.
        ".slide.active .hint { animation: out .4s 5s reverse both; }",
        ".slide.active .hint { animation: out .4s 5s 2 alternate both; }",
        ".slide.active .hint { animation: out .4s 5s both; animation-direction: alternate-reverse; }",
        ".slide.active .hint { animation: out .4s 5s 3 reverse both; }",
        ".slide.active .hint { animation: out .4s 5s 1.5 both; }",
        ".slide.active .hint { animation: out .4s 5s both; animation-iteration-count: 2; animation-direction: alternate; }",
        // The shorthand sets everything: a delay or a fill mode before it counts for nothing.
        ".slide.active .hint { animation-delay: 3s; animation: out .4s ease both; }",
        ".slide.active .hint { animation-fill-mode: forwards; animation: out .4s 5s; }",
        ".slide.active .hint { animation: out .4s 5s both; animation-fill-mode: none; }",
        ".slide.active .hint { animation: out .4s 5s both; animation-delay: .2s; }",
        ".slide.active .hint { animation: out .4s 5s both; animation-name: in; }",
        // Set apart, too: neither kept, nor timed, nor ending.
        ".slide.active .hint { animation: out .4s; animation-delay: 3s; }",
        ".slide.active .hint { animation: out .4s forwards; animation-delay: .3s; }",
        ".slide.active .hint { animation: out 3s 2s both; animation-iteration-count: infinite; }",
        // Commented out, it does nothing: the rule, its keyframes' last frame, or the declaration.
        "/* .slide.active .hint { animation: out .4s 6s forwards; } */",
        ".slide.active .hint { /* animation: out .4s 6s forwards; */ color: red; }",
        ".slide.active .hint { animation: out .4s forwards; /* animation-delay: 3s; */ }",
        "@keyframes fade { from { opacity: 1; } /* to { opacity: 0; } */ to { opacity: .5; } } .slide.active .x { animation: fade 1s 3s both; }",
        "/* @keyframes old { to { opacity: 0; } } */ @keyframes old { to { opacity: 1; } } .slide.active .x { animation: old 1s 3s both; }",
        // Keyframes nothing times, and a rule that starts with the deck (another rule's matter).
        ".slide.active .hint { animation: other 0.4s ease 6s forwards; }",
    ] {
        let css = format!("{out} {fine}");
        assert!(with(&css).is_empty(), "{fine}: {:?}", with(&css));
    }
    // The keyframes may be in another style block than the rule, and the issue is on the rule's
    // line, whatever comments (of more than one line, with letters of more than one byte) precede it.
    let source = deck("<section class=\"slide\" id=\"a\"></section>").replace(
        "<style>.slide {}</style>",
        &format!("<style>{out}</style>\n<style>\n/* Große\n   Überschrift */\n.slide.active .hint {{ animation: out 1s 5s both; }}</style>"),
    );
    let issues = lint(&source, |_| true, &[]);
    let issue = issues.iter().find(|i| i.rule == "timed-exit").unwrap();
    assert_eq!(issue.severity, Severity::Warning);
    assert!(
        issue.message.contains("`.slide.active .hint`") && issue.message.contains("@keyframes out")
    );
    let line = source[..source.find(".slide.active .hint").unwrap()]
        .matches('\n')
        .count()
        + 1;
    assert_eq!(issue.line, line);
}

#[test]
fn flags_valued_hidden_attributes() {
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\" data-hidden=\"\"></section>"
        )),
        Vec::<&str>::new()
    );
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\" data-hidden=\"false\"></section>"
        )),
        ["hidden-value"]
    );
}

#[test]
fn flags_time_attributes_that_are_no_whole_seconds() {
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\" data-time=\"90\"></section>"
        )),
        Vec::<&str>::new()
    );
    for value in ["1:30", "soon", "0", "-5", "1.5", ""] {
        assert_eq!(
            rules(&deck(&format!(
                "<section class=\"slide\" id=\"a\" data-time=\"{value}\"></section>"
            ))),
            ["time-value"],
            "{value}"
        );
    }
}

#[test]
fn flags_valued_locked_attributes() {
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\" data-locked></section>"
        )),
        Vec::<&str>::new()
    );
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\" data-locked=\"false\"></section>"
        )),
        ["locked-value"]
    );
}

#[test]
fn flags_locked_slides_changed_during_a_turn() {
    let before = deck(
        "<section class=\"slide\" id=\"a\" data-locked>A</section>\n<section class=\"slide\" id=\"b\" data-locked>B</section>\n<section class=\"slide\" id=\"c\">C</section>",
    );
    let locked = html::locked_slides(&before);
    assert_eq!(lint(&before, |_| true, &locked), vec![]);
    let edited = before.replace(">C<", ">C!<");
    assert_eq!(
        lint(&edited, |_| true, &locked),
        vec![],
        "other slides are free"
    );

    let changed = html::delete(&before.replace(">A<", ">A!<"), "b").unwrap();
    let issues = lint(&changed, |_| true, &locked);
    let found: Vec<_> = issues
        .iter()
        .map(|i| (i.rule, i.severity, i.slide.as_deref(), i.line))
        .collect();
    assert_eq!(
        found,
        [
            ("locked-slide-changed", Severity::Error, None, 1),
            ("locked-slide-changed", Severity::Error, Some("a"), 10),
        ]
    );
    assert!(issues[0].message.contains("`b` was removed"));
    assert!(issues[1].message.contains("`a` is locked"));
}

#[test]
fn flags_content_outside_slides_in_the_deck() {
    let found = rules(&deck(
        "<div>loose</div>\nloose text\n<section class=\"slide\" id=\"a\"><div>fine</div></section>",
    ));
    assert_eq!(found, ["deck-stray-content", "deck-stray-content"]);
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\"><section class=\"slide\">nested</section></section>"
        )),
        Vec::<&str>::new()
    );
}

#[test]
fn accepts_one_plain_narration_per_slide() {
    let found = rules(&deck(
        "<section class=\"slide\" id=\"a\"><h1>A</h1>\n<aside class=\"narration\">Say &amp; this.<br>\n\nThen that.</aside></section>",
    ));
    assert_eq!(found, Vec::<&str>::new());
}

#[test]
fn accepts_markdown_in_narration() {
    let found = rules(&deck(
        "<section class=\"slide\" id=\"a\"><h1>A</h1>\n<aside class=\"narration\"># Say **this**\n\n- `one` &lt; two\n  - [three](https://a.b)</aside></section>",
    ));
    assert_eq!(found, Vec::<&str>::new());
}

#[test]
fn flags_misplaced_duplicate_or_marked_up_narration() {
    let found = rules(&deck(
        "<section class=\"slide\" id=\"a\"><div><aside class=\"narration\">Nested</aside></div><p class=\"narration\">Wrong tag</p></section>",
    ));
    assert_eq!(found, ["narration-misplaced", "narration-misplaced"]);
    let found = rules(&deck(
        "<section class=\"slide\" id=\"a\"><aside class=\"narration\">One</aside><aside class=\"narration\">Two</aside></section>",
    ));
    assert_eq!(found, ["narration-duplicate"]);
    let found = rules(&deck(
        "<section class=\"slide\" id=\"a\"><aside class=\"narration\"><p>Say <b>this</b></p></aside></section>",
    ));
    assert_eq!(found, ["narration-markup"]);
}

#[test]
fn flags_styles_and_scripts_inside_slides() {
    let found = rules(&deck(
        "<section class=\"slide\" id=\"a\"><style>p{}</style><script>1</script></section>",
    ));
    assert_eq!(found, ["style-in-slide", "script-in-slide"]);
}

#[test]
fn hand_styling_needs_no_rules_of_its_own() {
    // Cut-out shapes and arrows are added elements like any other, and the look the toolbar
    // sets (opacity, shadow, radius, image fit and flips, a slide's background) is inline style.
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\" style=\"background-color: #ff0000; background-image: none\">\n<div data-added=\"shape\" style=\"position: absolute; clip-path: polygon(50% 0%, 100% 100%, 0% 100%)\">Hi</div>\n<svg data-added=\"drawing\" viewBox=\"0 0 30 30\" style=\"position: absolute; filter: drop-shadow(0px 4px 12px rgba(0, 0, 0, 0.35))\"><path d=\"M3 15 L27 15 M15 3 L27 15 L15 27\" stroke=\"#111111\"/></svg>\n<img src=\"https://example.test/a.png\" alt=\"A cat\" style=\"opacity: 0.5; box-shadow: 0px 8px 24px black; border-radius: 16px; object-fit: cover; object-position: 50% 0%; transform: scaleX(-1) !important\">\n</section>",
        ),
        |_| true,
        &[],
    );
    let rules: Vec<_> = found.iter().map(|i| i.rule).collect();
    assert_eq!(rules, ["added-element", "added-element", "remote-image"]);
}

#[test]
fn figures_need_no_rules_of_their_own() {
    // A figure is a box an SVG in its background draws, with the shape's kind in `data-shape`;
    // brackets and braces are drawings with one stroke.
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\">\n<div data-added=\"shape\" data-shape=\"block-arrow\" style=\"position: absolute; left: 0px; top: 0px; width: 320px; height: 200px; padding: 54px 96px 54px 13px; background-image: url(&quot;data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100' preserveAspectRatio='none'%3E%3Cg transform='matrix(-1 0 0 1 100 0)'%3E%3Cpath d='M0 25 L65 25 L65 0 L100 50 L65 100 L65 75 L0 75 Z' fill='%233b82f6'/%3E%3C/g%3E%3C/svg%3E&quot;); background-size: 100% 100%; background-repeat: no-repeat; filter: drop-shadow(0px 8px 24px rgba(0, 0, 0, 0.35))\">Next</div>\n<svg data-added=\"drawing\" data-outline=\"brace\" viewBox=\"0 0 60 200\" style=\"position: absolute; left: 400px; top: 0px; width: 60px; height: 200px\"><path d=\"M57 3 Q30 3 30 57 L30 46 Q30 100 3 100\" stroke=\"#111111\" stroke-width=\"6\" fill=\"none\"/></svg>\n</section>",
        ),
        |_| true,
        &[],
    );
    let rules: Vec<_> = found.iter().map(|i| i.rule).collect();
    assert_eq!(rules, ["added-element", "added-element"]);
}

#[test]
fn connectors_groups_and_locks_need_no_rules_of_their_own() {
    // A connector's heads are paths of their own; a group holds what it groups; a lock is a flag.
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\">\n<div id=\"box\" data-lock=\"\" style=\"position: absolute\">A</div>\n<div data-group=\"\" style=\"position: absolute; left: 0px; top: 0px; width: 500px; height: 300px\"><div data-shape=\"star\" data-adjust=\"7\" style=\"position: absolute\">Hi</div><div data-shape=\"cylinder\" data-adjust=\"12.5\">Db</div></div>\n<svg data-route=\"elbow\" data-from=\"box\" data-from-at=\"50% 100%\" viewBox=\"0 0 10 10\"><path d=\"M3 3 L3 103 L453 103\" stroke=\"#111111\" stroke-dasharray=\"12 18\" fill=\"none\"/><path data-head=\"start dot\" d=\"M0 3 A3 3 0 1 0 6 3 A3 3 0 1 0 0 3 Z\"/><path data-head=\"end triangle\" d=\"M0 0 L5 5 L0 10 Z\"/></svg>\n</section>",
        ),
        |_| true,
        &[],
    );
    assert_eq!(found, vec![]);
}

#[test]
fn flags_figure_proportions_heads_and_routes_the_editor_cannot_read() {
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\">\n<div data-shape=\"star\" data-adjust=\"lots\">Hi</div>\n<svg data-route=\"zigzag\" viewBox=\"0 0 10 10\">\n<path data-head=\"middle arrow\" d=\"M0 0 L1 1\"/>\n<path data-head=\"end star\" d=\"M0 0 L1 1\"/>\n<path data-head=\"end\" d=\"M0 0 L1 1\"/>\n</svg>\n</section>",
        ),
        |_| true,
        &[],
    );
    let found: Vec<_> = found.iter().map(|i| (i.rule, i.line)).collect();
    assert_eq!(
        found,
        [
            ("shape-adjust", 11),
            ("line-route", 12),
            ("line-head", 13),
            ("line-head", 14),
            ("line-head", 15),
        ]
    );
}

#[test]
fn flags_shapes_the_editor_cannot_draw() {
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\">\n<div data-shape=\"cloud\">Hi</div>\n<div data-shape=\"hexagon\">Ok</div>\n</section>",
        ),
        |_| true,
        &[],
    );
    let found: Vec<_> = found.iter().map(|i| (i.rule, i.line)).collect();
    assert_eq!(found, [("shape-kind", 11)]);
}

#[test]
fn checks_the_text_body_of_text_boxes_and_shapes() {
    // The body is the box's only child and holds whatever the text is made of.
    let fine = "<section class=\"slide\" id=\"a\">\n<div class=\"note\" style=\"display: flex\"><div data-text-body=\"\">One <span style=\"font-weight: 700\">bold</span><br>Two<ul><li>Three</li></ul></div></div>\n</section>";
    assert_eq!(rules(&deck(fine)), Vec::<&str>::new());
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\">\n<div class=\"a\"><div data-text-body=\"\">One</div><span>Two</span><span>Three</span></div>\n<div class=\"b\"><p>One</p><div data-text-body=\"\">Two</div></div>\n<p data-text-body=\"\">Three</p>\n</section>",
        ),
        |_| true,
        &[],
    );
    let found: Vec<_> = found.iter().map(|i| (i.rule, i.line)).collect();
    assert_eq!(
        found,
        [("text-body", 11), ("text-body", 12), ("text-body", 13)]
    );
}

#[test]
fn checks_the_frames_of_cropped_images() {
    let fine = "<section class=\"slide\" id=\"a\">\n<div class=\"photo\" data-crop=\"\" style=\"position: absolute; width: 400px; height: 200px; overflow: hidden\">\n  <img src=\"assets/a.png\" alt=\"A\" style=\"position: absolute; left: -10%; top: 0%; width: 120%; height: 100%\">\n</div>\n</section>";
    let found = lint(&deck(fine), |_| true, &[]);
    assert!(found.iter().all(|i| i.rule != "image-crop"), "{found:?}");
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\">\n<div data-crop=\"\"></div>\n<div data-crop=\"\"><img src=\"assets/a.png\" alt=\"A\"><p>Caption</p></div>\n<img data-crop=\"\" src=\"assets/a.png\" alt=\"A\">\n<div data-crop=\"\">Text <img src=\"assets/a.png\" alt=\"A\"></div>\n</section>",
        ),
        |_| true,
        &[],
    );
    let found: Vec<_> = found
        .iter()
        .filter(|i| i.rule == "image-crop")
        .map(|i| i.line)
        .collect();
    assert_eq!(found, [11, 12, 13, 14]);
}

#[test]
fn curved_lines_need_no_rules_of_their_own() {
    // A line the user bent is a drawing like a straight one: one path, the arrow's head in it.
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\">\n<svg data-added=\"drawing\" viewBox=\"0 0 206 106\" style=\"position: absolute; left: 97px; top: 97px; width: 206px; height: 106px; overflow: visible\"><path d=\"M3 3 C36.3 3 69.7 103 103 103 C136.3 103 169.7 3 203 3 M182 15 L203 3 L182 -9\" stroke=\"#111111\" stroke-width=\"6\" fill=\"none\"/></svg>\n</section>",
        ),
        |_| true,
        &[],
    );
    let rules: Vec<_> = found.iter().map(|i| i.rule).collect();
    assert_eq!(rules, ["added-element"]);
}

#[test]
fn flags_elements_added_by_hand() {
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\">\n<div data-added=\"text\" style=\"position: absolute; left: 10px; top: 20px\">Hi</div>\n<div data-added=\"shape\" style=\"position: absolute; left: 0px; top: 0px; width: 320px; height: 200px\"></div>\n<svg data-added=\"drawing\" viewBox=\"0 0 10 10\" style=\"position: absolute\"><path d=\"M0 0 L10 10\" stroke=\"#111111\"/></svg>\n</section>",
        ),
        |_| true,
        &[],
    );
    let found: Vec<_> = found.iter().map(|i| (i.rule, i.line)).collect();
    assert_eq!(
        found,
        [
            ("added-element", 11),
            ("added-element", 12),
            ("added-element", 13)
        ]
    );
    let messages: Vec<_> = lint(
        &deck("<section class=\"slide\" id=\"a\"><div data-added=\"shape\"></div><svg data-added=\"drawing\"></svg></section>"),
        |_| true,
        &[],
    )
    .into_iter()
    .map(|i| i.message)
    .collect();
    assert!(messages[0].starts_with("This shape was added by hand"));
    assert!(messages[1].starts_with("This drawing was added by hand"));
    // As text it means nothing to the editor.
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\"><p>data-added</p></section>"
        )),
        Vec::<&str>::new()
    );
}

#[test]
fn flags_links_to_missing_slides_and_scripts() {
    let source = deck(
        "<section class=\"slide\" id=\"intro\">\n<a href=\"#pricing\">Pricing</a>\n<a href=\"#2\">Two</a>\n<a href=\"#outro\">Out</a>\n<a href=\"#\">Nowhere</a>\n<a href=\"#9\">Nine</a>\n<a href=\"javascript:go()\">Go</a>\n<a href=\"https://example.com\" target=\"_blank\" rel=\"noopener\">Web</a>\n<a href=\"mailto:a@b.c\">Mail</a>\n</section>\n<section class=\"slide\" id=\"outro\"><a>no href</a></section>",
    );
    let found: Vec<_> = lint(&source, |_| true, &[])
        .into_iter()
        .map(|i| (i.rule, i.line, i.slide))
        .collect();
    let intro = Some("intro".to_string());
    assert_eq!(
        found,
        [
            ("broken-slide-link", 11, intro.clone()),
            ("broken-slide-link", 14, intro.clone()),
            ("broken-slide-link", 15, intro.clone()),
            ("script-link", 16, intro),
        ]
    );
    let messages: Vec<_> = lint(&source, |_| true, &[])
        .into_iter()
        .map(|i| i.message)
        .collect();
    assert!(messages[0].contains("`pricing`"));
    assert!(messages[1].contains("goes nowhere"));
    // Links outside slides (in the head, say) and link-like text are not checked.
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\"><p>&lt;a href=\"#x\"&gt;</p></section>"
        )),
        Vec::<&str>::new()
    );
}

#[test]
fn flags_unknown_autofit_values() {
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\"><div data-autofit=\"shrink\">A</div><div data-autofit=\"grow\">B</div><div data-autofit=\"squeeze\">C</div></section>"
        )),
        ["autofit-value"]
    );
}

#[test]
fn flags_resize_placeholders_awaiting_cleanup() {
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\"><p style=\"position: absolute; width: 300px\">Edited</p><p data-resize-placeholder aria-hidden=\"true\" inert style=\"visibility: hidden\">Original</p></section>"
        )),
        ["resize-placeholder"]
    );
    assert!(rules(&deck(
        "<section class=\"slide\" id=\"a\"><p>data-resize-placeholder</p></section>"
    ))
    .is_empty());
    assert!(rules(&format!(
        "{}<div data-resize-placeholder></div>",
        deck("<section class=\"slide\" id=\"a\"></section>")
    ))
    .is_empty());
}

#[test]
fn flags_delete_placeholders_awaiting_cleanup() {
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\"><p data-delete-placeholder aria-hidden=\"true\" inert style=\"visibility: hidden\">Gone</p><p>Kept</p></section>",
        ),
        |_| true,
        &[],
    );
    assert_eq!(
        found.iter().map(|f| f.rule).collect::<Vec<_>>(),
        ["delete-placeholder"]
    );
    assert!(found[0]
        .message
        .contains("Do not bring the deleted content back"));
    assert!(rules(&deck(
        "<section class=\"slide\" id=\"a\"><p>data-delete-placeholder</p></section>"
    ))
    .is_empty());
    assert!(rules(&format!(
        "{}<div data-delete-placeholder></div>",
        deck("<section class=\"slide\" id=\"a\"></section>")
    ))
    .is_empty());
}

#[test]
fn flags_hand_edits_awaiting_cleanup() {
    let found = lint(
        &deck(
            "<section class=\"slide\" id=\"a\">\n<h2 data-moved style=\"translate: 40px -12px\">Moved</h2>\n<img data-moved style=\"translate: 0px 12px; rotate: 15deg; scale: 1.5 0.8\" src=\"a.png\" alt=\"\">\n<div data-moved style=\"transform: perspective(1000px) rotateX(10deg) rotateY(30deg) !important\">Tilted</div>\n<p contenteditable=\"true\" data-slop-selected>Left over</p>\n</section>",
        ),
        |_| true,
        &[],
    );
    let found: Vec<_> = found.iter().map(|i| (i.rule, i.slide.as_deref())).collect();
    assert_eq!(
        found,
        [
            ("moved-element", Some("a")),
            ("moved-element", Some("a")),
            ("moved-element", Some("a")),
            ("editor-leftover", Some("a"))
        ]
    );
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\" data-slop-typing><p>Hi</p></section>"
        )),
        ["editor-leftover"]
    );
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\"><p spellcheck=\"true\">Hi</p></section>"
        )),
        ["editor-leftover"]
    );
    // Outside slides (or as text) the attributes mean nothing to the editor.
    assert_eq!(
        rules(&deck(
            "<section class=\"slide\" id=\"a\"><p>data-moved</p></section>"
        )),
        Vec::<&str>::new()
    );
    assert_eq!(
        rules(&format!(
            "{}<div data-moved contenteditable></div>",
            deck("<section class=\"slide\" id=\"a\"></section>")
        )),
        Vec::<&str>::new()
    );
}

#[test]
fn flags_dropped_images_awaiting_a_place() {
    let found = rules(&deck(
        "<section class=\"slide\" id=\"a\">\n<img src=\"assets/logo.png\" alt=\"\" data-dropped data-moved style=\"position: absolute; left: 0px; top: 0px; width: 640px; translate: 640px 300px\">\n</section>",
    ));
    // One warning covers both markers.
    assert_eq!(found, ["dropped-image"]);
    let issues = lint(
        &deck("<section class=\"slide\" id=\"a\"><img src=\"assets/logo.png\" alt=\"\" data-dropped></section>"),
        |_| true,
        &[],
    );
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].slide.as_deref(), Some("a"));
    assert_eq!(issues[0].severity, Severity::Warning);
    // Outside slides the attribute means nothing to the editor.
    assert_eq!(
        rules(&format!(
            "{}<img src=\"assets/logo.png\" alt=\"\" data-dropped>",
            deck("<section class=\"slide\" id=\"a\"></section>")
        )),
        Vec::<&str>::new()
    );
}

#[test]
fn rejects_image_references_outside_the_deck_folder() {
    let html = deck("<section class=\"slide\" id=\"a\"><img src=\"../shared/x.png\" alt=\"X\"><img src=\"%2e%2e/shared/x.png\" alt=\"X\"></section>");
    assert_eq!(
        lint(&html, |_| true, &[])
            .iter()
            .filter(|i| i.rule == "asset-outside-deck")
            .count(),
        2
    );
}

#[test]
fn checks_images_and_assets() {
    let found = rules(&deck(
        r#"<section class="slide" id="a">
<img src="assets/missing.png" alt="">
<img src="https://example.com/x.png" alt="x">
<img src="assets/logo.png">
<div style="background: url(./assets/logo.png)"></div>
</section>"#,
    ));
    assert_eq!(found, ["missing-asset", "remote-image", "img-alt"]);
}

#[test]
fn sorts_by_line_and_formats_a_report() {
    let html = deck("<section class=\"slide\" id=\"Bad\"><span></section>");
    let issues = lint(&html, |_| true, &[]);
    assert!(issues.windows(2).all(|w| w[0].line <= w[1].line));
    let report = format_report(&issues);
    assert!(
        report.starts_with("The deck has 1 error(s) and 1 warning(s):"),
        "{report}"
    );
    assert!(report.contains("line 10 error [unclosed-tag] (slide `Bad`): <span> is never closed"));
    assert_eq!(format_report(&[]), "The deck passes lint: no issues.");
}

#[test]
fn serializes_for_the_frontend() {
    let issue = Issue {
        rule: "title",
        severity: Severity::Warning,
        message: "m".into(),
        line: 1,
        slide: None,
    };
    assert_eq!(
        serde_json::to_value(&issue).unwrap(),
        serde_json::json!({"rule":"title","severity":"warning","message":"m","line":1,"slide":null})
    );
}

#[test]
fn accepts_section_markers_between_slides() {
    let html = deck(
        r#"<section class="slide" id="a">A</section>
<div class="deck-section" data-title="Part two"></div>
<section class="slide" id="b">B</section>"#,
    );
    assert_eq!(rules(&html), Vec::<&str>::new());
}

#[test]
fn flags_section_markers_without_title_or_with_content() {
    let found = rules(&deck(
        r#"<div class="deck-section"></div>
<div class="deck-section" data-title="  "></div>
<section class="slide" id="a">A</section>
<div class="deck-section" data-title="Ok"><p>x</p></div>"#,
    ));
    assert_eq!(
        found,
        [
            "section-title-missing",
            "section-title-missing",
            "section-marker-content"
        ]
    );
    let issues = lint(
        &deck("<div class=\"deck-section\"></div>\n<section class=\"slide\" id=\"a\">A</section>"),
        |_| true,
        &[],
    );
    assert_eq!(issues[0].line, 10);
    assert!(issues[0].message.contains("Section 1"));
}

#[test]
fn flags_section_markers_outside_the_deck_level() {
    let inside = rules(&deck(
        r#"<section class="slide" id="a"><div class="deck-section" data-title="X"></div></section>"#,
    ));
    assert_eq!(inside, ["section-marker-misplaced"]);
    let wrapped = rules(&deck(
        r#"<div class="wrap"><div class="deck-section" data-title="X"></div></div>
<section class="slide" id="a">A</section>"#,
    ));
    assert!(wrapped.contains(&"section-marker-misplaced"));
    assert!(wrapped.contains(&"deck-stray-content"));
}

#[test]
fn warns_about_entrances_that_animate_transform() {
    let styled = |css: &str| {
        deck(r#"<section class="slide" id="a"><h1 class="reveal">Hi</h1></section>"#)
            .replace("<style>.slide {}</style>", &format!("<style>{css}</style>"))
    };
    let own = "@keyframes rise { from { opacity: 0; translate: 0 20px; } to { opacity: 1; } }\n\
            .slide.active .reveal { animation: rise 0.6s ease both; }";
    assert_eq!(rules(&styled(own)), Vec::<&str>::new());
    let transform = "@keyframes rise { from { opacity: 0; transform: translateY(20px); } to { opacity: 1; transform: none; } }\n\
            .slide.active .reveal { animation: rise 0.6s ease both; }";
    assert_eq!(rules(&styled(transform)), ["entrance-transform"]);
    let issue = &lint(&styled(transform), |_| false, &[])[0];
    assert_eq!(issue.line, 6, "reported at the keyframes");
    assert!(issue.message.contains("@keyframes rise"));
    let in_media = "@keyframes rise { from { transform: scale(0.9); } }\n\
            @media (min-width: 1px) { .slide.active .reveal { animation-name: rise; } }";
    assert_eq!(rules(&styled(in_media)), ["entrance-transform"]);
    let not_an_entrance = "@keyframes spin { to { transform: rotate(1turn); } }\n\
            .slide .logo { animation: spin 4s linear infinite; }\n\
            .slide.active .reveal { animation: spinner 1s both; }";
    assert_eq!(rules(&styled(not_an_entrance)), Vec::<&str>::new());
    let lookalikes = "@keyframes rise { from { text-transform: none; transform-origin: 0 0; } }\n\
            .slide.active .reveal { animation: rise 1s both; }";
    assert_eq!(rules(&styled(lookalikes)), Vec::<&str>::new());
    let commented = deck(&format!(
        "<!-- <style>{transform}</style> -->\n<section class=\"slide\" id=\"a\"></section>"
    ));
    assert_eq!(rules(&commented), Vec::<&str>::new());
}

#[test]
fn checks_the_template_meta() {
    let named = html::set_template(
        &deck(r#"<section class="slide" id="a"></section>"#),
        Some("swiss"),
    );
    assert_eq!(rules(&named), Vec::<&str>::new());
    let empty = named.replace("content=\"swiss\"", "content=\" \"");
    assert_eq!(rules(&empty), ["template-meta-empty"]);
    let no_content = named.replace(" content=\"swiss\"", "");
    assert_eq!(rules(&no_content), ["template-meta-empty"]);
    let twice = named.replace(
        "<title>Talk</title>",
        "<title>Talk</title><meta name=\"slopslide-template\" content=\"bohemian\">",
    );
    assert_eq!(rules(&twice), ["template-meta-duplicate"]);
    let in_body = deck(
        r#"<section class="slide" id="a"><meta name="slopslide-template" content="x"></section>"#,
    );
    assert_eq!(rules(&in_body), ["template-meta-misplaced"]);
    let commented = deck(r#"<!-- <meta name="slopslide-template" content=""> -->"#);
    assert_eq!(rules(&commented), Vec::<&str>::new());
    let other = deck("").replace("<title>", "<meta name=\"description\" content=\"\"><title>");
    assert_eq!(rules(&other), Vec::<&str>::new());
}

#[test]
fn checks_the_instructions_meta() {
    let plain = deck(r#"<section class="slide" id="a"></section>"#);
    // As the app writes it: any number of lines, markup and quotes escaped.
    let set = html::set_instructions(
        &plain,
        Some("Use British spelling.\n\n- \"Quote\" sources\n- No <b>bold</b>, no <meta> --> tags"),
    );
    assert_eq!(html::instructions(&set).map(|t| t.lines().count()), Some(4));
    assert_eq!(rules(&set), Vec::<&str>::new());
    let message = |html: &str| lint(html, |_| true, &[])[0].message.clone();
    let empty = plain.replace(
        "<title>Talk</title>",
        "<title>Talk</title><meta name=\"slopslide-instructions\" content=\" \n \">",
    );
    assert_eq!(rules(&empty), ["instructions-meta-empty"]);
    assert!(
        message(&empty).contains("remove the tag"),
        "{}",
        message(&empty)
    );
    let no_content = plain.replace(
        "<title>Talk</title>",
        "<title>Talk</title><meta name=\"slopslide-instructions\">",
    );
    assert_eq!(rules(&no_content), ["instructions-meta-empty"]);
    let twice = set.replace(
        "<title>Talk</title>",
        "<title>Talk</title><meta name=\"SlopSlide-Instructions\" content=\"Others.\">",
    );
    assert_eq!(rules(&twice), ["instructions-meta-duplicate"]);
    let in_body = deck(
        r#"<section class="slide" id="a"><meta name="slopslide-instructions" content="x"></section>"#,
    );
    assert_eq!(rules(&in_body), ["instructions-meta-misplaced"]);
    let commented = deck(r#"<!-- <meta name="slopslide-instructions" content=""> -->"#);
    assert_eq!(rules(&commented), Vec::<&str>::new());
    // As long as the app lets them be, and no longer.
    let max = crate::settings::MAX_INSTRUCTIONS;
    let fits = html::set_instructions(&plain, Some(&"é".repeat(max)));
    assert_eq!(rules(&fits), Vec::<&str>::new());
    let long = html::set_instructions(&plain, Some(&"x".repeat(max + 5)));
    assert_eq!(rules(&long), ["instructions-meta-too-long"]);
    assert!(
        message(&long).contains("holds 20005 characters"),
        "{}",
        message(&long)
    );
}

#[test]
fn checks_the_narration_voice_and_language_metas() {
    let set = html::set_narration_language(
        &html::set_narration_voice(
            &deck(r#"<section class="slide" id="a"></section>"#),
            "coral",
        ),
        "de",
    );
    assert_eq!(rules(&set), Vec::<&str>::new());
    assert_eq!(rules(&html::ensure_runtime(&set)), Vec::<&str>::new());
    for bad in ["", "Coral", "bob"] {
        let html = set.replace("content=\"coral\"", &format!("content=\"{bad}\""));
        assert_eq!(rules(&html), ["narration-voice-invalid"], "{bad}");
    }
    for bad in ["", "german", "xx"] {
        let html = set.replace("content=\"de\"", &format!("content=\"{bad}\""));
        assert_eq!(rules(&html), ["narration-language-invalid"], "{bad}");
    }
    let message = &lint(&set.replace("coral", "bob"), |_| true, &[])[0].message;
    assert!(message.contains("marin, cedar"), "{message}");
    let twice = set.replace(
        "<title>Talk</title>",
        "<title>Talk</title><meta name=\"slopslide-narration-voice\" content=\"marin\">",
    );
    assert_eq!(rules(&twice), ["narration-voice-duplicate"]);
    let in_body = deck(
        r#"<section class="slide" id="a"><meta name="slopslide-narration-language" content="en"></section>"#,
    );
    assert_eq!(rules(&in_body), ["narration-language-misplaced"]);
}

#[test]
fn checks_the_narration_provider_and_its_voices() {
    let base = deck(r#"<section class="slide" id="a"></section>"#);
    let with = |provider: &str, voice: &str| {
        html::set_narration_voice(&html::set_narration_provider(&base, Some(provider)), voice)
    };
    for (provider, voice) in [
        ("openai", "coral"),
        ("elevenlabs", "JBFqnCBsd6RMkjVDRZzb"),
        ("elevenlabs", "abcdefghij1234567890"),
    ] {
        let html = with(provider, voice);
        assert_eq!(rules(&html), Vec::<&str>::new(), "{provider} {voice}");
        assert_eq!(rules(&html::ensure_runtime(&html)), Vec::<&str>::new());
    }
    // A voice of another provider.
    assert_eq!(
        rules(&with("openai", "JBFqnCBsd6RMkjVDRZzb")),
        ["narration-voice-invalid"]
    );
    assert_eq!(
        rules(&with("elevenlabs", "coral")),
        ["narration-voice-invalid"]
    );
    let message = &lint(&with("openai", "ryan"), |_| true, &[])[0].message;
    assert!(
        message.contains("OpenAI") && message.contains("marin, cedar"),
        "{message}"
    );
    let message = &lint(&with("elevenlabs", "x"), |_| true, &[])[0].message;
    assert!(message.contains("ElevenLabs voice id"), "{message}");
    // An unknown provider (the removed local model too): the voice is checked as the
    // default's.
    for bad in ["", "ElevenLabs", "google", "local"] {
        let html =
            with("openai", "coral").replace("content=\"openai\"", &format!("content=\"{bad}\""));
        assert_eq!(rules(&html), ["narration-provider-invalid"], "{bad}");
    }
    let message = &lint(&with("acme", "coral"), |_| true, &[])[0].message;
    assert!(
        message.contains("openai, elevenlabs") && message.contains("default, openai"),
        "{message}"
    );
    let twice = with("openai", "coral").replace(
        "<title>Talk</title>",
        "<title>Talk</title><meta name=\"slopslide-narration-provider\" content=\"openai\">",
    );
    assert_eq!(rules(&twice), ["narration-provider-duplicate"]);
    let in_body = deck(
        r#"<section class="slide" id="a"><meta name="slopslide-narration-provider" content="openai"></section>"#,
    );
    assert_eq!(rules(&in_body), ["narration-provider-misplaced"]);
}

#[test]
fn checks_the_slide_size_meta() {
    let sized = html::set_slide_size(
        &deck(r#"<section class="slide" id="a"></section>"#),
        SlideSize::parse("8.5x11in").unwrap(),
    );
    assert_eq!(rules(&sized), Vec::<&str>::new());
    assert_eq!(rules(&html::ensure_runtime(&sized)), Vec::<&str>::new());
    for bad in ["", " ", "portrait", "1920", "50x50", "1920x1080mm"] {
        let html = sized.replace("8.5x11in", bad);
        assert_eq!(rules(&html), ["slide-size-invalid"], "{bad}");
    }
    let no_content = sized.replace(" content=\"8.5x11in\"", "");
    assert_eq!(rules(&no_content), ["slide-size-invalid"]);
    let message = &lint(&sized.replace("8.5x11in", "big"), |_| true, &[])[0].message;
    assert!(
        message.contains("\"big\" is not a usable size"),
        "{message}"
    );
    let twice = sized.replace(
        "<title>Talk</title>",
        "<title>Talk</title><meta name=\"slopslide-size\" content=\"1080x1080\">",
    );
    assert_eq!(rules(&twice), ["slide-size-duplicate"]);
    let in_body = deck(
        r#"<section class="slide" id="a"><meta name="slopslide-size" content="1080x1080"></section>"#,
    );
    assert_eq!(rules(&in_body), ["slide-size-misplaced"]);
    let commented = deck(r#"<!-- <meta name="slopslide-size" content="nope"> -->"#);
    assert_eq!(rules(&commented), Vec::<&str>::new());
}

#[test]
fn markup_is_told_from_comments_scripts_and_styles_as_a_scan_of_the_text_before_would() {
    // What `in_markup` answered before the ranges were found once per run: a scan of
    // everything before `at`.
    fn scanned(html: &str, at: usize) -> bool {
        let before = &html[..at];
        let lower = before.to_ascii_lowercase();
        let open_comment = before
            .rfind("<!--")
            .is_some_and(|c| before[c..].find("-->").is_none());
        let raw = ["script", "style"].iter().any(|t| {
            lower
                .rfind(&format!("<{t}"))
                .is_some_and(|o| lower[o..].find(&format!("</{t}")).is_none())
        });
        !open_comment && !raw
    }
    let documents = [
        "<p>a</p><!-- <meta> --><p>b</p><!--> c <!-- open <p>",
        "<STYLE>.a{}</Style><p>x</p><style>.b{}<style>.c{}</style><p>y</p>",
        "<script>if (a</b) '<!--'</script><p>-->x</p><ScRiPt>let s = '</style>'",
        "<style>/* <script> */</style><p>z</p></script><!---->-->",
        "",
    ];
    for html in documents {
        let l = Linter::new(html, &[], &[]);
        for at in 0..=html.len() {
            assert_eq!(in_markup(&l, at), scanned(html, at), "{html:?} at {at}");
        }
    }
}

/// How long each check of a deck of 60 heavy slides takes. Run it with
/// `cargo test lints_a_big_deck -- --ignored --nocapture`.
#[test]
#[ignore = "a timing, not a check"]
fn lints_a_big_deck_fast() {
    let html = html::fixtures::big_deck(60);
    let (slides, sections) = html::find_spans(&html);
    let runs = 10;
    let time = |what: &str, check: &dyn Fn(&mut Linter)| {
        let started = std::time::Instant::now();
        for _ in 0..runs {
            check(&mut Linter::new(&html, &slides, &sections));
        }
        println!("{what}: {:?}", started.elapsed() / runs);
    };
    println!("{} KB deck", html.len() / 1024);
    time("nothing (what every run sets up)", &|_| {});
    time("markup", &|l| check_markup(l));
    time("document", &|l| check_document(l));
    time("slides", &|l| check_slides(l));
    time("narration", &|l| check_narration(l));
    time("slide id styles", &|l| check_slide_id_styles(l));
    time("sections", &|l| check_sections(l));
    time("review and comments", &|l| {
        check_review(l);
        check_comments(l)
    });
    time("app metas", &|l| {
        check_template(l);
        check_slide_size(l);
        check_narration_settings(l)
    });
    time("entrances", &|l| check_entrances(l));
    time("tilts", &|l| check_tilts(l));
    time("untimed delays", &|l| check_untimed_delays(l));
    time("morphs", &|l| check_morphs(l));
    time("stuck lines", &|l| check_stuck_lines(l));
    time("assets", &|l| check_assets(l, |_| true));
    time("links", &|l| check_links(l));
    time("all of it", &|l| {
        l.issues = lint_parsed(&html, &slides, &sections, |_| true, &[]);
    });
}

#[test]
fn a_deck_names_its_primary_colors() {
    let slide = r#"<section class="slide" id="a"><h1>Hi</h1></section>"#;
    assert!(!rules(&deck(slide)).contains(&"theme-colors"));

    let with = |css: &str| deck(slide).replace(":root { --bg: #fff; --ink: #111; }", css);
    let issues = lint(&with(""), |_| true, &[]);
    let issue = issues.iter().find(|i| i.rule == "theme-colors").unwrap();
    assert_eq!(issue.severity, Severity::Warning);
    assert!(issue.message.contains("`--bg` and `--ink`"), "{issue:?}");
    // It points at the deck's styles, and is about no one slide.
    assert_eq!(issue.line, 6);
    assert_eq!(issue.slide, None);

    // Each is asked for by itself; using one, or naming one that starts the same, defines none.
    let issues = lint(&with(":root { --bg: #fff; }"), |_| true, &[]);
    let issue = issues.iter().find(|i| i.rule == "theme-colors").unwrap();
    assert!(issue.message.contains("not define `--ink`."), "{issue:?}");
    let used = with(":root { --bg-soft: #eee; --inky: #000; } .slide { background: var(--bg); color: var(--ink); }");
    assert!(lint(&used, |_| true, &[])
        .iter()
        .any(|i| i.rule == "theme-colors" && i.message.contains("`--bg` and `--ink`")));

    // Anywhere in the styles will do: a layout may set them again for its slides.
    let scoped = with(".slide { --ink: #111; } .layout-dark { --bg: #000; }");
    assert!(!rules(&scoped).contains(&"theme-colors"));
    // Text that reads like it is no style, nor is a comment.
    let text = with("").replace(
        "<h1>Hi</h1>",
        "<p>--bg: red; --ink: blue;</p><!-- <style>:root { --bg: red; --ink: blue; }</style> -->",
    );
    assert!(rules(&text).contains(&"theme-colors"));

    // A deck without slides has nothing to add to yet.
    assert!(!rules(&with("").replace(slide, "")).contains(&"theme-colors"));
    // A deck without styles is told all the same.
    let bare = deck(slide).replace(
        "<style>:root { --bg: #fff; --ink: #111; }</style><style>.slide {}</style>\n",
        "",
    );
    assert!(!bare.contains("<style"));
    let issues = lint(&bare, |_| true, &[]);
    assert_eq!(
        issues
            .iter()
            .find(|i| i.rule == "theme-colors")
            .unwrap()
            .line,
        1
    );
}

/// `html` with `slide`, the markup of a slide of a deck whose styles are `styles`, pasted in
/// as the app pastes it into another deck: after the last slide, fitted to a block of pasted
/// styles made of `styles`.
fn with_pasted(html: &str, styles: &str, slide: &str) -> String {
    use crate::pasted_styles::{adopt, hash, keyframes, renames_classes, scope, scope_class};
    let hash = hash(styles);
    let class = scope_class(&hash);
    let facts = crate::pasted_styles::TargetFacts::of_deck(html);
    let block = scope(styles, &hash, &facts);
    let html = html::insert_pasted_block(html, &class, &block).unwrap_or(html.to_string());
    let slide = adopt(slide, &hash, renames_classes(styles), &keyframes(styles));
    let after = html::find_slides(&html).last().and_then(|s| s.id.clone());
    html::paste_slide(&html, after.as_deref(), &slide)
        .unwrap()
        .0
}

/// The class of the one block of pasted styles in `html`.
fn pasted_class(html: &str) -> String {
    let [block] = html::pasted_blocks(html).try_into().unwrap();
    block.class
}

#[test]
fn a_slide_pasted_with_its_styles_is_clean() {
    let own = deck(r#"<section class="slide" id="own"><h1 class="reveal">Own</h1></section>"#);
    assert_eq!(lint(&own, |_| true, &[]), vec![]);
    // Styles of the kinds the checks of a deck's CSS read: the page and its colors, an
    // entrance, an animation timed to its slide, one that leaves, selector lists, a tilt.
    let styles = r#"
      @import url("https://fonts.googleapis.com/css2?family=Inter:wght@400;700&display=swap");
      :root { --bg: #111; --ink: #eee; --ease: cubic-bezier(0.2, 0.7, 0.2, 1); }
      html, body { background: #000; color: var(--ink); }
      .slide { background: var(--bg); color: var(--ink); }
      .slide::before { content: ""; position: absolute; inset: 40px; border: 1px solid; }
      h1, .slide .lede, .card > p { margin: 0; }
      @keyframes rise { from { opacity: 0; translate: 0 24px; } }
      @keyframes leave { to { opacity: 0; } }
      .slide.active .reveal { animation: rise 0.6s var(--ease) both; }
      .slide.active .word, .active .beat { animation: rise 0.4s var(--at) both; }
      .slide.active .aside { animation: leave 0.4s 6s both; }
      .card { transform: perspective(900px) rotateY(12deg); }
      @media (min-width: 600px) { .card { padding: 40px; } }
    "#;
    let slide = r#"<section class="slide layout-cards" id="guest"><h1 class="reveal">Guest</h1><p class="lede reveal reveal-delay-1">Hi</p><div class="card"><p><span class="word" style="--at: 1.5s">one</span></p></div></section>"#;
    // In a deck of its own, these styles raise what they raise.
    let source = own
        .replace(":root { --bg: #fff; --ink: #111; }", styles)
        .replace(
            r#"<section class="slide" id="own"><h1 class="reveal">Own</h1></section>"#,
            slide,
        );
    let before: Vec<_> = rules(&source);
    assert_eq!(before, ["timed-exit"]);

    // Pasted into another deck, block and slide raise the same and nothing else: no check
    // takes the block for the deck's own styles gone wrong, or the slide for a damaged one.
    let pasted = with_pasted(&own, styles, slide);
    let class = pasted_class(&pasted);
    assert!(pasted.contains(&format!(r#"<section class="slide {class} layout-cards-"#)));
    let issues = lint(&pasted, |_| true, &[]);
    assert_eq!(
        issues.iter().map(|i| i.rule).collect::<Vec<_>>(),
        before,
        "{issues:?}"
    );
    // A second slide from there shares the block.
    let twice = with_pasted(&pasted, styles, &slide.replace("guest", "guest-two"));
    assert_eq!(html::pasted_blocks(&twice).len(), 1);
    assert_eq!(rules(&twice), before);
}

#[test]
fn flags_pasted_styles_without_slides_and_pasted_slides_without_styles() {
    let own = deck(r#"<section class="slide" id="own"><h1>Own</h1></section>"#);
    let slide = r#"<section class="slide layout-big" id="guest"><h1>Guest</h1></section>"#;
    let pasted = with_pasted(&own, ".layout-big h1 { font-size: 200px; }", slide);
    let class = pasted_class(&pasted);
    let hash = &class["pasted-".len()..];
    assert_eq!(rules(&pasted), Vec::<&str>::new());

    // The slide went (the agent deleted it, say) and its block stayed.
    let unused = html::delete(&pasted, "guest").unwrap();
    let issues = lint(&unused, |_| true, &[]);
    let [issue] = issues.as_slice() else {
        panic!("{issues:?}");
    };
    assert_eq!(issue.rule, "unused-pasted-styles");
    assert_eq!(issue.severity, Severity::Warning);
    assert_eq!(issue.slide, None);
    // It points at the block's start comment.
    let at = html::pasted_blocks(&unused)[0].range.start;
    assert_eq!(issue.line, unused[..at].matches('\n').count() + 1);
    assert!(
        issue.message.contains(&format!(
            "the slopslide:pasted {class} block styles nothing"
        )) && issue.message.contains("Remove the whole block"),
        "{issue:?}"
    );
    // Doing as it says clears it.
    assert_eq!(
        rules(&html::prune_pasted_blocks(&unused)),
        Vec::<&str>::new()
    );

    // The block went (the styles were rewritten, say) and the slide kept its class.
    let block = html::pasted_blocks(&pasted)[0].range.clone();
    let missing = format!("{}{}", &pasted[..block.start], &pasted[block.end..]);
    let issues = lint(&missing, |_| true, &[]);
    let [issue] = issues.as_slice() else {
        panic!("{issues:?}");
    };
    assert_eq!(issue.rule, "pasted-styles-missing");
    assert_eq!(issue.severity, Severity::Warning);
    assert_eq!(issue.slide.as_deref(), Some("guest"));
    assert!(
        issue
            .message
            .contains(&format!("the deck has no slopslide:pasted {class} block"))
            && issue.message.contains(&format!(
                "remove the class `{class}` and the `-{hash}` ending of its other class names"
            )),
        "{issue:?}"
    );
    // Doing as it says clears it, and so does the block coming back.
    let released =
        crate::pasted_styles::release(html::slide_markup(&missing, "guest").unwrap(), hash);
    let fixed = html::replace_slide(&missing, "guest", &released).unwrap().0;
    assert_eq!(rules(&fixed), Vec::<&str>::new());
    // A locked slide is not the agent's to change: it is told so.
    let locked = missing.replace(r#"id="guest""#, r#"id="guest" data-locked"#);
    let issues = lint(&locked, |_| true, &[]);
    assert!(
        issues.len() == 1
            && issues[0].rule == "pasted-styles-missing"
            && issues[0].message.contains("The slide is locked")
            && !issues[0].message.contains("remove the class"),
        "{issues:?}"
    );

    // Each block and each slide is looked at by itself: another block's slide does not make
    // up for a missing one, and a damaged block (its end comment gone) is none.
    let other = "pasted-00ff7a";
    let two = missing.replace(
        "</section>\n</main>",
        &format!(
            "</section><section class=\"slide {other}\" id=\"late\"><p>Late</p></section>\n</main>"
        ),
    );
    let two = html::insert_pasted_block(&two, other, "    .pasted-00ff7a .x { y: z; }").unwrap();
    assert_eq!(rules(&two), ["pasted-styles-missing"]);
    let damaged = two.replace(&format!("<!-- /slopslide:pasted {other} -->"), "");
    assert_eq!(
        rules(&damaged),
        ["pasted-styles-missing", "pasted-styles-missing"]
    );
    // Classes that only look the part are the author's own.
    let named = own.replace(
        r#"class="slide" id="own""#,
        r#"class="slide pasted-note pasted-3F9A2C" id="own""#,
    );
    assert_eq!(rules(&named), Vec::<&str>::new());
    // Nor is the class on an element inside a slide a pasted slide.
    let inside = own.replace("<h1>Own</h1>", r#"<h1 class="pasted-3f9a2c">Own</h1>"#);
    assert_eq!(rules(&inside), Vec::<&str>::new());
}

#[test]
fn flags_pasted_styles_that_reach_past_their_slides() {
    let own = deck(r#"<section class="slide" id="own"><h1>Own</h1></section>"#);
    let slide = r#"<section class="slide layout-big" id="guest"><h1>Guest</h1></section>"#;
    let pasted = with_pasted(&own, ".layout-big h1 { font-size: 200px; }", slide);
    let class = pasted_class(&pasted);
    assert_eq!(rules(&pasted), Vec::<&str>::new());
    let block = &pasted[html::pasted_blocks(&pasted)[0].css.clone()];
    // The block with `rule` after the rules it has.
    let with = |rule: &str| pasted.replace(block, &format!("{block}  {rule}\n  "));

    // Rules the agent may add to a block: scoped as the app scopes them.
    for rule in [
        format!(".slide.{class} h1 {{ color: red; }}"),
        format!(".{class} .card, .{class}.card {{ margin: 0; }}"),
        format!("@media (min-width: 600px) {{ .slide.{class} h1 {{ color: red; }} }}"),
        format!(".slide.{class} .card {{ color: red; &:hover {{ color: blue; }} }}"),
        "@keyframes rise { from { opacity: 0; } }".to_string(),
        "@font-face { font-family: \"Brand\"; src: url(assets/logo.png); }".to_string(),
        "@import url(\"https://fonts.googleapis.com/css2?family=Inter\");".to_string(),
    ] {
        assert_eq!(rules(&with(&rule)), Vec::<&str>::new(), "{rule}");
    }

    // What reaches the deck's own slides, the page, or nobody can tell what.
    for rule in [
        "h1 { color: red; }".to_string(),
        ".slide h1 { color: red; }".to_string(),
        "html, body { background: red; }".to_string(),
        format!(".slide:not(.{class}) {{ display: none; }}"),
        format!(".slide.{class} ~ .slide h1 {{ color: red; }}"),
        format!(".slide.{class} h1, .slide h2 {{ color: red; }}"),
        "@media print { .slide { color: red; } }".to_string(),
        format!(".slide.{class} .card {{ :not(&) {{ color: red; }} }}"),
        "@import url(\"https://example.com/theme.css\");".to_string(),
        "@import \"assets/theme.css\";".to_string(),
        "@page { margin: 0; }".to_string(),
        format!(".slide.{class} h1 {{ color: red;"),
        format!(".slide.{class} h1::after {{ content: \"open; }}"),
        format!(
            ".slide.{class} h1 {{ width: calc{}; }}",
            "(".repeat(100_000)
        ),
    ] {
        let issues = lint(&with(&rule), |_| true, &[]);
        let [issue] = issues.as_slice() else {
            panic!("{}: {issues:?}", &rule[..rule.len().min(80)]);
        };
        assert_eq!(issue.rule, "pasted-styles-unscoped");
        assert_eq!(issue.severity, Severity::Warning);
        assert_eq!(issue.slide, None);
        // It points at the block's start comment, and says what to do about it.
        let at = html::pasted_blocks(&pasted)[0].range.start;
        assert_eq!(issue.line, pasted[..at].matches('\n').count() + 1);
        for said in [
            format!("The slopslide:pasted {class} block holds styles that reach past the slides carrying the class `{class}`"),
            format!("Tie every selector in it to the class, as its other rules are (`.slide.{class} h1`, `.{class} .card`)"),
            "move what is meant for the whole deck into the deck's own <style>".to_string(),
            "an `@import` of a web font (fonts.googleapis.com, ".to_string(),
        ] {
            assert!(issue.message.contains(&said), "{said}: {issue:?}");
        }
    }

    // A block no slide carries the class of is to go, whatever it holds: one thing to do.
    let unused = html::delete(&with("h1 { color: red; }"), "guest").unwrap();
    assert_eq!(rules(&unused), ["unused-pasted-styles"]);
}

#[test]
fn styles_nested_without_end_do_not_stop_the_lint() {
    // A deck from somewhere else may hold anything. Read one level of nesting a call deeper,
    // these would take the stack and the app with it.
    let deep = format!("#own {{ width: calc{}; }}", "(".repeat(100_000));
    let blocks = format!(
        "{}#own {{ color: red; }}",
        "@media print { ".repeat(100_000)
    );
    for css in [deep, blocks] {
        let own = deck(&format!(
            r#"<section class="slide" id="own"><h1>Own</h1><svg><style>{css}</style></svg></section>"#
        ));
        assert_eq!(rules(&own), ["style-in-slide"], "{}", &css[..40]);
        let head = deck(r#"<section class="slide" id="own"><h1>Own</h1></section>"#)
            .replace("<style>.slide {}</style>", &format!("<style>{css}</style>"));
        assert_eq!(rules(&head), Vec::<&str>::new(), "{}", &css[..40]);
    }
    // Nested as stylesheets are, an id of a slide in a selector is found as before.
    let nested = deck(r#"<section class="slide" id="own"><h1>Own</h1></section>"#).replace(
        "<style>.slide {}</style>",
        "<style>@media print { @supports (display: grid) { .a { #own & { color: red; } } } }</style>",
    );
    assert_eq!(rules(&nested), ["slide-id-style"]);
}

#[test]
fn text_that_names_a_block_of_pasted_styles_is_no_block() {
    // The comments of a block in strings of the deck's own CSS, in a slide and in a script:
    // nothing there is a block to report, or to make up for one that is missing.
    let start = "<!-- slopslide:pasted pasted-3f9a2c -->";
    let end = "<!-- /slopslide:pasted pasted-3f9a2c -->";
    let own = deck(&format!(
        r#"<section class="slide" id="own"><h1>Own</h1>{start}<style>.slide.pasted-3f9a2c h1 {{ color: red; }}</style>{end}</section>"#
    ))
    .replace(
        "<style>.slide {}</style>",
        &format!("<style>.slide {{}} .a::before {{ content: \"{start}\"; }} h1 {{}} .a::after {{ content: \"{end}\"; }}</style>\n<script>const block = '{start}<style>h1 {{}}</style>{end}';</script>"),
    );
    assert_eq!(html::pasted_blocks(&own), []);
    assert_eq!(rules(&own), ["style-in-slide"]);
    let carried = own.replace(
        r#"class="slide" id="own""#,
        r#"class="slide pasted-3f9a2c" id="own""#,
    );
    assert_eq!(rules(&carried), ["style-in-slide", "pasted-styles-missing"]);
}

#[test]
fn pasted_styles_do_not_name_the_decks_primary_colors() {
    let own = deck(r#"<section class="slide" id="own"><h1>Own</h1></section>"#);
    let styles = ":root { --bg: #111; --ink: #eee; } .slide { background: var(--bg); }";
    let slide = r#"<section class="slide" id="guest"><h1>Guest</h1></section>"#;
    // The block names both colors, for its slides.
    let pasted = with_pasted(&own, styles, slide);
    let block = &pasted[html::pasted_blocks(&pasted)[0].css.clone()];
    assert!(block.contains("--bg: #111; --ink: #eee;"), "{block}");
    assert!(!rules(&pasted).contains(&"theme-colors"));

    // A deck that names none of its own is told so all the same, at its own styles.
    let nameless = pasted.replace(":root { --bg: #fff; --ink: #111; }", "");
    let issues = lint(&nameless, |_| true, &[]);
    let [issue] = issues.as_slice() else {
        panic!("{issues:?}");
    };
    assert_eq!(issue.rule, "theme-colors");
    assert!(issue.message.contains("`--bg` and `--ink`"), "{issue:?}");
    assert_eq!(issue.line, 6);
    // Naming them in the deck's own styles is what clears it.
    assert_eq!(lint(&pasted, |_| true, &[]), vec![]);
}
