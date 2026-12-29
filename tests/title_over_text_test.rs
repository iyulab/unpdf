//! A title may be only half a point larger than the text it stands over, with no space between
//! the two: the step in size and the room left on its line tell it.

mod common;

use common::{assemble, stream_object};

/// The Markdown of a page where `line`, set in 10.5 points, stands over a paragraph of 10 points
/// whose first line is `first`, `indent` points in.
fn page_with(line: &str, first: &str, indent: u32) -> String {
    page_with_title_of("10.5", line, first, indent)
}

fn page_with_title_of(size: &str, line: &str, first: &str, indent: u32) -> String {
    let at = |x: u32, y: u32, size: &str, text: &str| {
        let text = text.replace(')', "\\)");
        format!("BT /F1 {size} Tf {x} {y} Td ({text}) Tj ET\n")
    };
    let rest = [
        "morning, but for the days on which the office is closed and",
        "no one comes to open it before the afternoon of that day.",
    ];
    let paragraph = |y: u32, first: &str, indent: u32| {
        at(72 + indent, y, "10", first)
            + &at(72, y - 13, "10", rest[0])
            + &at(72, y - 26, "10", rest[1])
    };
    let content =
        paragraph(752, OPENING, 0) + &at(72, 701, size, line) + &paragraph(688, first, indent);
    let widths = ["500"; 95].join(" ");
    let pdf = assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>"
            .to_vec(),
        stream_object(&format!("<</Length {}>>", content.len()), content.as_bytes()),
        format!("<</Type/Font/Subtype/Type1/BaseFont/Helvetica/FirstChar 32/LastChar 126/Widths[{widths}]>>")
            .into_bytes(),
    ]);
    let doc = unpdf::parse_bytes(&pdf).expect("parses");
    unpdf::render::to_markdown(&doc, &unpdf::RenderOptions::default()).expect("renders")
}

const OPENING: &str = "The gate is locked at six and opened again at eight in the";

#[test]
fn a_title_half_a_point_larger_stands_apart_from_its_text() {
    for indent in [0, 10] {
        let md = page_with("Opening hours", OPENING, indent);
        assert!(md.contains("Opening hours\n\nThe gate is locked"), "{md}");
    }
}

/// Recognised text has a size of its own on every line.
#[test]
fn a_line_the_next_goes_on_from_is_no_title() {
    let md = page_with(
        "The office is closed on",
        "the days on which no one comes to open it before noon, in",
        0,
    );
    assert!(
        md.contains("The office is closed on the days on which"),
        "{md}"
    );
}

/// A numbered title over a paragraph is not a list item whose lines hang from its text: only the
/// first line is set in.
#[test]
fn an_indented_first_line_under_a_numbered_title_opens_a_paragraph() {
    for title in ["1) Subjects", "Subjects of the study"] {
        let md = page_with_title_of("10", title, OPENING, 10);
        assert!(
            md.contains(
                "The gate is locked at six and opened again at eight in the morning, but for the \
                 days on which the office is closed and no one"
            ),
            "{md}"
        );
        let words = title.trim_start_matches("1) ");
        assert!(md.contains(&format!("{words}\n\nThe gate")), "{md}");
    }
}
