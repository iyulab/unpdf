//! End-to-end coverage for list detection through the real `PdfParser` ->
//! markdown pipeline (cycle-35).
//!
//! `src/parser/layout.rs`'s own unit tests already prove `detect_list_marker`
//! and `LayoutAnalyzer::finish_block` classify a line/block correctly in
//! isolation. What they cannot prove is that the parser actually wires a
//! `BlockType::ListItem` block through to a real `Paragraph` carrying
//! `ListInfo`, and that the markdown renderer turns *that* into real
//! per-item structure — before this cycle, `BlockType::ListItem` was
//! constructed nowhere in the parser, so the four lines below would have
//! merged into one `should_break_block`-undetected paragraph at this
//! uniform, ordinary-body-text line spacing (15pt): a single flowing line
//! joined by spaces, not four separate list-item lines. A `.contains()`
//! check on the marker text alone can't tell the two apart — the source
//! PDF's literal text already starts with `"- "`/`"1. "`, so *that* substring
//! survives even in the unfixed merged-paragraph fallback. The discriminator
//! that only a real fix produces is each item landing on its own line.

mod common;

use unpdf::render::{to_markdown, RenderOptions};
use unpdf::PdfParser;

#[test]
fn bullet_and_numbered_items_render_as_separate_markdown_list_lines() {
    let doc = PdfParser::from_bytes(&common::list_items_pdf())
        .and_then(|p| p.parse())
        .expect("fixture must parse");

    let text = to_markdown(&doc, &RenderOptions::default()).expect("markdown render");
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();

    assert!(
        lines.contains(&"- First bullet item"),
        "expected the first bullet on its own CommonMark unordered-list line, got: {text:?}"
    );
    assert!(
        lines.contains(&"- Second bullet item"),
        "expected the second bullet on its own CommonMark unordered-list line, got: {text:?}"
    );
    assert!(
        lines.contains(&"1. First numbered item"),
        "expected the first item on its own CommonMark ordered-list line \
         reading the printed number, got: {text:?}"
    );
    assert!(
        lines.contains(&"2. Second numbered item"),
        "expected the second item on its own CommonMark ordered-list line \
         reading the printed number, got: {text:?}"
    );

    // The unfixed fallback (all four lines merged into one paragraph block)
    // would join them with a single space on one line instead.
    assert!(
        !text.contains("bullet item - Second") && !text.contains("bullet item 1. First"),
        "list items must not be merged into one flowing paragraph line: {text:?}"
    );
}

#[test]
fn numbers_set_against_their_first_word_render_as_numbered_items() {
    let doc = PdfParser::from_bytes(&common::flush_numbered_items_pdf())
        .and_then(|p| p.parse())
        .expect("fixture must parse");

    let text = to_markdown(&doc, &RenderOptions::default()).expect("markdown render");
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();

    for item in [
        "1. First numbered item",
        "2. Second numbered item",
        "3. Third numbered item",
    ] {
        assert!(
            lines.contains(&item),
            "expected {item:?} on its own ordered-list line, got: {text:?}"
        );
    }
}

#[test]
fn a_wrapped_line_opening_with_a_version_number_stays_in_its_paragraph() {
    let doc = PdfParser::from_bytes(&common::wrapped_version_number_pdf())
        .and_then(|p| p.parse())
        .expect("fixture must parse");

    let text = to_markdown(&doc, &RenderOptions::default()).expect("markdown render");

    assert!(
        text.contains("Support for Python 2.x is deprecated."),
        "expected one paragraph line, got: {text:?}"
    );
}

/// WinAnsiEncoding reads every code it leaves unused as the bullet (ISO 32000-1 Annex D.2), and
/// some producers write their bullets as one of those.
#[test]
fn a_bullet_written_as_an_unused_win_ansi_code_opens_an_item() {
    for code in [
        "\\225", "\\177", "\\201", "\\215", "\\217", "\\220", "\\235",
    ] {
        let content = format!(
            "BT /F 12 Tf 14 TL 72 700 Td (A paragraph before the list.) Tj T* T* \
             ({code} first item) Tj T* ({code} second item) Tj ET"
        );
        let pdf = common::assemble(vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents 4 0 R/Resources<</Font<</F\
              <</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>>>>>>>"
                .to_vec(),
            common::stream_object(
                &format!("<</Length {}>>", content.len()),
                content.as_bytes(),
            ),
        ]);
        let doc = unpdf::parse_bytes(&pdf).unwrap();
        let markdown =
            unpdf::render::to_markdown(&doc, &unpdf::render::RenderOptions::default()).unwrap();
        assert!(
            markdown.contains("- first item\n- second item"),
            "{code}: {markdown}"
        );
    }
}
