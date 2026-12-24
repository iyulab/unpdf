//! The text a marked-content sequence gives for what is painted in it (`/ActualText`,
//! ISO 32000-1 §14.9.4) is what the page says there.

mod common;

/// The text of a page painted by `content`, one space between words.
fn text(content: &str) -> String {
    let page = "/MediaBox[0 0 595 842]";
    let pdf = common::page_pdf("", page, content.as_bytes());
    let doc = unpdf::parse_bytes(&pdf).unwrap();
    let text = unpdf::render::to_text(&doc, &unpdf::RenderOptions::default()).unwrap();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn a_cluster_reads_as_its_text() {
    // The sign is painted before the letter it follows, in a run of its own.
    let content = "BT /F1 12 Tf 60 700 Td (x) Tj \
        /Span<</Lang (hi)/ActualText <FEFF0915093F>>> BDC (i) Tj 9 0 Td (k) Tj EMC \
        6 0 Td (y) Tj ET";
    assert_eq!(text(content), "x\u{915}\u{93F}y");
}

#[test]
fn a_literal_string_and_a_nested_sequence_are_read() {
    let content = "BT /F1 12 Tf 60 700 Td /Span <</ActualText (office) /MCID 3>> BDC \
        (o) Tj /Span <</ActualText (ffi)>> BDC (Z) Tj EMC (ce) Tj EMC ( hours) Tj ET";
    assert_eq!(text(content), "office hours");
}

#[test]
fn text_read_right_to_left_keeps_its_order() {
    // Two letters in reading order, painted as one cluster between two others.
    let content = "BT /F1 12 Tf 60 700 Td /Span<</ActualText <FEFF05D305D4>>> BDC (ab) Tj EMC \
        /Span<</ActualText <FEFF05D2>>> BDC (c) Tj EMC ET";
    assert_eq!(text(content), "\u{5D2}\u{5D3}\u{5D4}");
}

#[test]
fn a_text_that_shows_nothing_leaves_the_glyphs() {
    // What layout programs give a hyphen at a line's end, a tab, a fixed space.
    for shown_as in ["00AD", "0009", "00A0", "20030007"] {
        let content = format!(
            "BT /F1 12 Tf 60 700 Td (a) Tj /Span<</ActualText <FEFF{shown_as}>>> BDC (-) Tj EMC \
             (b) Tj ET"
        );
        assert_eq!(text(&content), "a-b", "{shown_as}");
    }
}

#[test]
fn a_marker_given_again_for_the_space_after_it_is_a_space() {
    let content = "BT /F1 12 Tf 60 700 Td (+) Tj /Span<</ActualText (+)>> BDC ( ) Tj EMC \
        (Item) Tj ET";
    assert_eq!(text(content), "+ Item");
}

#[test]
fn a_sequence_without_an_end_loses_nothing() {
    let content = "BT /F1 12 Tf 60 700 Td /Span<</ActualText (X)>> BDC (first line) Tj ET \
        BT /F1 12 Tf 60 680 Td (second line) Tj ET";
    assert_eq!(text(content), "first line second line");
}

#[test]
fn a_named_property_list_is_read() {
    let doc = {
        let content = b"BT /F1 12 Tf 60 700 Td /Span /P0 BDC (q) Tj EMC ET".to_vec();
        let objects = vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R\
              /Resources<</Font<</F1 5 0 R>>/Properties<</P0 6 0 R>>>>>>"
                .to_vec(),
            common::stream_object(&format!("<</Length {}>>", content.len()), &content),
            b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_vec(),
            b"<</ActualText(named)>>".to_vec(),
        ];
        unpdf::parse_bytes(&common::assemble(objects)).unwrap()
    };
    let text = unpdf::render::to_text(&doc, &unpdf::RenderOptions::default()).unwrap();
    assert_eq!(text.trim(), "named");
}
