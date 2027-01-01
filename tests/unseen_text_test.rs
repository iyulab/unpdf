//! Text a page paints and nobody sees stays in the text, and is listed with why.

mod common;

use common::{page_pdf, page_pdf_with_xobjects, stream_object};
use unpdf::model::{Page, UnseenReason, UnseenText};
use unpdf::{parse_bytes, ParseOptions, PdfParser};

const A4: &str = "/MediaBox[0 0 595 842]";

fn only_page(pdf: &[u8]) -> Page {
    parse_bytes(pdf).unwrap().pages.remove(0)
}

fn page(content: &str) -> Page {
    only_page(&page_pdf("", A4, content.as_bytes()))
}

#[track_caller]
fn assert_listed(page: &Page, expected: &[(UnseenReason, &str)]) {
    let expected: Vec<UnseenText> = expected
        .iter()
        .map(|&(reason, text)| UnseenText {
            reason,
            text: text.into(),
            image_layer: false,
        })
        .collect();
    assert_eq!(page.unseen_text, expected);
    let text = page.plain_text();
    for entry in &page.unseen_text {
        for word in entry.text.split_whitespace() {
            assert!(text.contains(word), "{word:?} is not in {text:?}");
        }
    }
}

#[test]
fn text_in_the_color_of_the_page_is_listed() {
    for white in ["1 g", "1 1 1 rg", "0 0 0 0 k", "/DeviceRGB cs 1 0.99 1 sc"] {
        let page = page(&format!(
            "BT /F1 12 Tf 72 700 Td (Seen) Tj ET q {white} BT /F1 12 Tf 72 650 Td (Unseen) Tj ET Q \
             BT /F1 12 Tf 72 600 Td (Black again) Tj ET"
        ));
        assert_listed(&page, &[(UnseenReason::BackgroundColor, "Unseen")]);
    }
}

#[test]
fn the_background_is_the_rectangle_last_filled_under_the_text() {
    const TEXT: &str = "BT /F1 12 Tf 72 700 Td (Words) Tj ET";
    for (before, listed) in [
        // White on a dark cell, and in the cell's own color.
        ("0 0 0.5 rg 60 690 200 30 re f 1 g", false),
        ("0 0 0.5 rg 60 690 200 30 re f", true),
        // A white box over the dark one.
        ("0 g 0 0 595 842 re f 1 g 60 690 200 30 re f", true),
        // The box does not hold the whole text, or lies elsewhere.
        ("0 0 0.5 rg 60 690 25 30 re f", false),
        ("0 0 0.5 rg 300 690 100 30 re f 1 g", true),
        // What the clip leaves of the box does not.
        ("q 60 690 25 30 re W n 0 g 0 0 595 842 re f Q 1 g", false),
        // Not a rectangle: not judged.
        ("0 g 50 680 m 300 680 l 170 800 l f 1 g", false),
        // Holes where they overlap.
        ("0 g 60 690 200 30 re 65 695 150 20 re f* 1 g", false),
        // A thick line is a bar; a thin one is not.
        ("20 w 60 705 m 260 705 l S 1 g", false),
        ("1 w 60 690 200 30 re S 1 g", true),
    ] {
        let page = page(&format!("{before} {TEXT}"));
        let expected: &[_] = if listed {
            &[(UnseenReason::BackgroundColor, "Words")]
        } else {
            &[]
        };
        println!("{before}");
        assert_listed(&page, expected);
    }
}

#[test]
fn text_over_an_image_is_not_judged() {
    let page = page(
        "q 300 0 0 100 50 650 cm /Im0 Do Q 1 g BT /F1 12 Tf 72 700 Td (On a photograph) Tj ET \
         BT /F1 12 Tf 72 500 Td (Beside it) Tj ET",
    );
    assert_listed(&page, &[(UnseenReason::BackgroundColor, "Beside it")]);
}

#[test]
fn text_painted_over_is_listed() {
    const TEXT: &str = "BT /F1 12 Tf 72 700 Td (Secret) Tj ET";
    let covered: &[_] = &[(UnseenReason::Covered, "Secret")];
    for (after, expected) in [
        ("0 g 60 690 200 30 re f", covered),
        ("1 g 0 0 595 842 re f", covered),
        // Half of it, a line under it, a line through it.
        ("0 g 90 690 200 30 re f", &[][..]),
        ("0 g 60 697 200 1 re f", &[]),
        ("0 g 60 703 200 1 re f", &[]),
        ("q 90 690 200 30 re W n 0 g 0 0 595 842 re f Q", &[]),
        // Shown again on top.
        (
            "1 g 0 0 595 842 re f 0 g BT /F1 12 Tf 72 700 Td (Secret) Tj ET",
            &[],
        ),
    ] {
        println!("{after}");
        assert_listed(&page(&format!("{TEXT} {after}")), expected);
    }
}

#[test]
fn a_run_that_moves_back_over_itself_is_judged_where_its_ink_is() {
    // The adjustment after the letter takes back its width: the run ends where it starts.
    let page = page("0 g 60 690 200 30 re f 1 g BT /F1 12 Tf 72 700 Td [(T)611] TJ ET");
    assert_listed(&page, &[]);
}

#[test]
fn the_white_layer_of_a_scan_is_not_listed() {
    let page = page(
        "1 g BT /F1 12 Tf 72 700 Td (What the scan says) Tj ET q 595 0 0 842 0 0 cm /Im0 Do Q",
    );
    assert_listed(&page, &[]);
}

#[test]
fn text_too_small_to_read_is_listed() {
    // The size as shown: 12 points scaled down, and a size of 1 scaled up.
    let page = page(
        "q 0.05 0 0 0.05 0 0 cm BT /F1 12 Tf 1440 14000 Td (Shrunk) Tj ET Q \
         BT /F1 1 Tf 12 0 0 12 72 600 Tm (Grown) Tj ET BT /F1 1 Tf 72 500 Td (Set at one) Tj ET",
    );
    assert_listed(&page, &[(UnseenReason::Tiny, "Shrunk Set at one")]);
}

#[test]
fn an_invisible_mode_is_listed_unless_it_is_the_layer_of_a_scan() {
    let hidden = "BT 3 Tr /F1 12 Tf 72 700 Td (Not painted) Tj ET";
    assert_listed(
        &page(&format!("{hidden} BT 0 Tr 72 600 Td (Painted) Tj ET")),
        &[(UnseenReason::InvisibleMode, "Not painted")],
    );
    assert_listed(
        &page(&format!("q 595 0 0 842 0 0 cm /Im0 Do Q {hidden}")),
        &[],
    );
}

fn without_unseen(pdf: &[u8]) -> Page {
    let options = ParseOptions::new().with_omit_unseen_text(true);
    let parser = PdfParser::from_bytes_with_options(pdf, options).unwrap();
    parser.parse().unwrap().pages.remove(0)
}

#[test]
fn on_request_it_is_left_out_before_it_joins_what_shows() {
    let pdf = page_pdf(
        "",
        A4,
        b"1 g BT /F1 12 Tf 72 700 Td (Old words?) Tj ET 0 g BT /F1 12 Tf 132 700 Td (New title) Tj ET \
          BT /F1 12 Tf 72 650 Td (Secret) Tj ET 0 g 60 640 200 30 re f \
          BT 3 Tr /F1 12 Tf 72 600 Td (Not painted) Tj 0 Tr 0 -20 Td (Body) Tj ET",
    );
    let listed = |page: &Page| page.unseen_text.clone();
    let (all, seen) = (only_page(&pdf), without_unseen(&pdf));
    assert!(all.plain_text().contains("Old words?"));
    assert_eq!(
        seen.plain_text().split_whitespace().collect::<Vec<_>>(),
        ["New", "title", "Body"]
    );
    assert_eq!(listed(&seen).len(), 3);
    assert_eq!(listed(&seen), listed(&all));
}

#[test]
fn the_text_layer_of_an_image_is_told_apart_and_stays() {
    const IMAGE: &str = "q 400 0 0 300 50 400 cm /Im0 Do Q";
    let layer = "BT /F1 0.9 Tf 72 600 Td (What the picture says) Tj ET";
    let beside = "BT /F1 0.9 Tf 72 100 Td (Hidden) Tj ET";
    let pdf = page_pdf("", A4, format!("{IMAGE} {layer} {beside}").as_bytes());
    let page = without_unseen(&pdf);
    let told: Vec<(&str, bool)> = page
        .unseen_text
        .iter()
        .map(|entry| (entry.text.as_str(), entry.image_layer))
        .collect();
    assert_eq!(told, [("What the picture says", true), ("Hidden", false)]);
    assert_eq!(page.plain_text().trim(), "What the picture says");

    // Text shows over the image: what does not is not its layer.
    let shown = "BT /F1 12 Tf 72 500 Td (A caption set on the picture) Tj ET";
    let pdf = page_pdf("", A4, format!("{IMAGE} {shown} {layer}").as_bytes());
    let page = without_unseen(&pdf);
    assert!(!page.unseen_text[0].image_layer);
    assert_eq!(page.plain_text().trim(), "A caption set on the picture");
}

#[test]
fn runs_that_follow_one_another_are_joined() {
    let page = page(
        "1 g BT /F1 12 Tf 72 700 Td (Ig) Tj (nore) Tj ( ) Tj (this) Tj 0 -14 Td (line) Tj ET \
         0 g BT /F1 12 Tf 72 600 Td (Body) Tj ET",
    );
    assert_listed(
        &page,
        &[(UnseenReason::BackgroundColor, "Ignore this line")],
    );
}

/// A form whose resources hold the graphics state `/G`.
fn with_gstate(gstate: &str, content: &str) -> Page {
    only_page(&page_pdf_with_xobjects(
        A4,
        b"/X Do",
        vec![(
            "X",
            stream_object(
                &format!(
                    "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]/Resources<</Font<</F1 6 0 R>>\
                     /ExtGState<</G<<{gstate}>>>>>>/Length {}>>",
                    content.len()
                ),
                content.as_bytes(),
            ),
        )],
    ))
}

#[test]
fn the_opacity_and_the_blend_mode_count() {
    const TEXT: &str = "/G gs BT /F1 12 Tf 72 700 Td (Words) Tj ET";
    assert_listed(
        &with_gstate("/ca 0", TEXT),
        &[(UnseenReason::Transparent, "Words")],
    );
    assert_listed(&with_gstate("/ca 0.5", TEXT), &[]);
    // Half a black box under white text is gray.
    let half = "q /G gs 60 690 200 30 re f Q 1 g BT /F1 12 Tf 72 700 Td (Words) Tj ET";
    assert_listed(&with_gstate("/ca 0.5", half), &[]);
    // A box that is not there leaves the page.
    assert_listed(
        &with_gstate("/ca 0", half),
        &[(UnseenReason::BackgroundColor, "Words")],
    );
    assert_listed(&with_gstate("/BM/Difference", &format!("1 g {TEXT}")), &[]);
}
