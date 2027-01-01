//! Rules that frame text are not a table: the text inside keeps its lines.
//!
//! A page of typewritten text inside a ruled box (a printout, a form's instructions) gives a
//! grid whose cells are all empty but one. Read as a table that cell was one run of text; read
//! as the page's text, the lines stay as printed.

mod common;

use common::{assemble, stream_object};

fn courier_page(content: &str) -> Vec<u8> {
    assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 400]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>"
            .to_vec(),
        stream_object(&format!("<</Length {}>>", content.len()), content.as_bytes()),
        b"<</Type/Font/Subtype/Type1/BaseFont/Courier>>".to_vec(),
    ])
}

/// A box ruled into nine cells, every line of text in the middle one -- a report's lines drawn
/// with `|` and `=`, which read as a listing, not as a typewritten page of prose.
fn framed_lines() -> String {
    let rules = "0.5 w 50 50 300 300 re S 150 50 m 150 350 l S 250 50 m 250 350 l S                  50 150 m 350 150 l S 50 250 m 350 250 l S";
    let text = "BT /F1 6 Tf 155 240 Td 8 TL (| first line = report |) Tj T* (| second = aligned    here |) Tj T* (| third line = end |) Tj ET";
    format!("{rules} {text}")
}

#[test]
fn text_in_a_ruled_frame_keeps_its_lines() {
    let pdf = courier_page(&framed_lines());
    let doc = unpdf::parse_bytes(&pdf).expect("parses");
    let md = unpdf::render::to_markdown(&doc, &unpdf::RenderOptions::default()).expect("renders");
    assert!(
        md.contains(
            "| first line = report |
| second = aligned    here |
| third line = end |"
        ),
        "the three lines must stay lines, got {md:?}"
    );
}

/// A label on a tab over the left end of a box of text. `right_corner` draws the rules round the
/// place beside the label, which makes it the blank cell of a form.
fn label_on_a_box(right_corner: &str) -> String {
    format!(
        "0.5 w 50 330 m 120 330 l S 50 310 m 350 310 l S 50 250 m 350 250 l S \
         50 250 m 50 330 l S 120 310 m 120 330 l S 350 250 m 350 310 l S {right_corner} \
         BT /F1 9 Tf 55 316 Td (Example) Tj ET \
         BT /F1 9 Tf 55 290 Td 12 TL (The box under the label holds running text) Tj T* \
         (that goes on over a second line of it.) Tj ET"
    )
}

fn markdown(content: &str) -> String {
    let doc = unpdf::parse_bytes(&courier_page(content)).expect("parses");
    unpdf::render::to_markdown(&doc, &unpdf::RenderOptions::default()).expect("renders")
}

#[test]
fn a_label_standing_on_a_box_is_not_a_table() {
    let md = markdown(&label_on_a_box(""));
    assert!(!md.contains('|'), "no table: {md}");
    let (label, text) = (md.find("Example"), md.find("The box under"));
    assert!(label.is_some() && label < text, "label first: {md}");
    assert!(md.contains("second line of it."), "all of the text: {md}");
}

#[test]
fn a_blank_cell_ruled_round_beside_a_label_stays_a_cell() {
    let md = markdown(&label_on_a_box(
        "120 330 m 350 330 l S 350 310 m 350 330 l S",
    ));
    assert!(md.contains("| Example |"), "a form's row: {md}");
}

/// Three columns ruled round two rows, the text in the middle one; `beside` goes in the last.
fn text_between_ruled_margins(beside: &str) -> String {
    format!(
        "0.5 w 50 330 m 350 330 l S 50 290 m 350 290 l S 50 250 m 350 250 l S \
         50 250 m 50 330 l S 75 250 m 75 330 l S 310 250 m 310 330 l S 350 250 m 350 330 l S \
         BT /F1 9 Tf 79 312 Td (May a record be shared after that day?) Tj ET \
         BT /F1 9 Tf 79 272 Td 12 TL (It may, where the one it tells of has) Tj T* \
         (been asked, and has said that it may.) Tj ET {beside}"
    )
}

#[test]
fn text_between_two_ruled_margins_is_not_a_table() {
    let md = markdown(&text_between_ruled_margins(""));
    assert!(!md.contains('|'), "no table: {md}");
    let (asked, told) = (md.find("May a record"), md.find("It may, where"));
    assert!(asked.is_some() && asked < told, "in order: {md}");
    assert!(md.contains("said that it may."), "all of the text: {md}");
}

#[test]
fn a_mark_in_a_margin_makes_it_a_column() {
    let md = markdown(&text_between_ruled_margins(
        "BT /F1 9 Tf 322 312 Td (Yes) Tj ET",
    ));
    assert!(md.contains("| Yes |"), "a table: {md}");
}

/// Six notices, three abreast, in a frame ruled across its middle, over the `boxes` painted.
fn notices_over(boxes: &str) -> String {
    let notices = [
        ("The garden opens", "late in May."),
        ("Our library lends", "tools to members."),
        ("Dogs are welcome", "if on a leash."),
        ("Ask at the desk", "for a fuller list."),
        ("Parking is free", "after six o'clock."),
        ("The bus stops", "by the east gate."),
    ];
    let mut content = format!("{boxes} 0 0 0 rg 0.5 w 50 120 300 160 re 50 200 m 350 200 l S ");
    for (i, (first, second)) in (0..).zip(notices) {
        let (x, y) = (55 + 100 * (i % 3), 265 - 80 * (i / 3) - 14 * (i % 3));
        content += &format!("BT /F1 7 Tf {x} {y} Td 10 TL ({first}) Tj T* ({second}) Tj ET ");
    }
    content
}

const WHITE_BOX: &str = "1 1 1 rg 150 120 100 160 re f";

#[test]
fn a_white_box_alone_on_the_bare_page_rules_nothing() {
    let md = markdown(&notices_over(WHITE_BOX));
    assert!(!md.contains('|'), "no table: {md}");
    assert!(md.contains("by the east gate."), "all text: {md}");
}

#[test]
fn a_white_box_on_a_colored_ground_keeps_its_edges() {
    let ground = "0.6 0.7 0.9 rg 40 110 320 180 re f";
    let md = markdown(&notices_over(&format!("{ground} {WHITE_BOX}")));
    assert!(md.contains('|'), "three columns: {md}");
}

#[test]
fn white_boxes_that_adjoin_are_cells() {
    let beside = "50 120 100 160 re f 250 120 100 160 re f";
    let md = markdown(&notices_over(&format!("{WHITE_BOX} {beside}")));
    assert!(md.contains('|'), "three columns: {md}");
}

#[test]
fn white_boxes_that_touch_out_of_line_are_no_cells() {
    let over = "40 278 150 20 re f";
    let md = markdown(&notices_over(&format!("{WHITE_BOX} {over}")));
    assert!(!md.contains('|'), "no table: {md}");
}
