//! A standard font without `/Encoding` speaks its built-in encoding.
//!
//! The 14 standard fonts may be named by `/BaseFont` alone (ISO 32000-1 §9.6.6):
//! the Latin faces then use StandardEncoding, and Symbol and ZapfDingbats each use
//! an encoding of their own. Reading their codes as Latin-1 turns a check mark into
//! `4` and a Greek alpha into `a`.

mod common;

use unpdf::render::{to_text, RenderOptions};
use unpdf::PdfParser;

fn text_of(runs: &[(&str, &str)]) -> String {
    let doc = PdfParser::from_bytes(&common::standard_fonts_line_pdf(runs))
        .and_then(|p| p.parse())
        .expect("synthetic PDF should parse");
    to_text(&doc, &RenderOptions::default()).expect("text renders")
}

#[test]
fn zapf_dingbats_codes_read_as_the_dingbats_they_draw() {
    // `4` is the heavy check mark — drawn before a label the way forms mark a choice.
    let text = text_of(&[("ZapfDingbats", "4"), ("Helvetica", "Approved")]);
    assert!(
        text.contains("\u{2714}") && !text.contains('4'),
        "the check mark must come out as a check mark, got {text:?}"
    );
    assert!(
        text.contains("Approved"),
        "the label survives, got {text:?}"
    );
}

#[test]
fn symbol_codes_read_as_greek_and_math() {
    // `a b D` are alpha, beta, Delta; `\245` (0xA5) is infinity.
    let text = text_of(&[("Symbol", "abD \\245")]);
    assert!(
        text.contains("\u{03B1}\u{03B2}\u{0394} \u{221E}"),
        "Symbol must come out as the Greek and math glyphs it draws, got {text:?}"
    );
}

#[test]
fn a_latin_standard_font_uses_standard_encoding() {
    // StandardEncoding draws a right single quote at 0x27.
    let text = text_of(&[("Helvetica", "don't stop")]);
    assert!(
        text.contains("don\u{2019}t stop"),
        "the apostrophe is the glyph StandardEncoding draws, got {text:?}"
    );
}

#[test]
fn symbol_differences_apply_to_symbols_own_encoding() {
    // An encoding dictionary with `/Differences` and no `/BaseEncoding`: the codes it does
    // not rename keep Symbol's own meaning (§9.6.6.1), not StandardEncoding's.
    let content = b"BT /F1 12 Tf 72 700 Td (ab\\310) Tj ET\n";
    let pdf = common::assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 5 0 R>>>>\
          /Contents 4 0 R>>"
            .to_vec(),
        common::stream_object(&format!("<</Length {}>>", content.len()), content),
        b"<</Type/Font/Subtype/Type1/BaseFont/Symbol\
          /Encoding<</Type/Encoding/Differences[200/gamma]>>>>"
            .to_vec(),
    ]);
    let doc = PdfParser::from_bytes(&pdf)
        .and_then(|p| p.parse())
        .expect("synthetic PDF should parse");
    let text = to_text(&doc, &RenderOptions::default()).expect("text renders");
    assert!(
        text.contains("\u{03B1}\u{03B2}\u{03B3}"),
        "alpha, beta from Symbol's encoding, gamma from /Differences, got {text:?}"
    );
}

/// Form fields name WinAnsiEncoding for ZapfDingbats, which has none of its glyphs.
#[test]
fn a_latin_encoding_named_for_a_symbol_font_is_not_followed() {
    let content = b"BT /F1 12 Tf 72 700 Td (3) Tj /F2 12 Tf 40 0 Td (a) Tj ET\n";
    for encoding in [
        "/WinAnsiEncoding",
        "<</Type/Encoding/BaseEncoding/WinAnsiEncoding>>",
        "7 0 R",
    ] {
        let font = |name: &str| {
            format!("<</Type/Font/Subtype/Type1/BaseFont/{name}/Encoding {encoding}>>").into_bytes()
        };
        let pdf = common::assemble(vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 5 0 R\
              /F2 6 0 R>>>>/Contents 4 0 R>>"
                .to_vec(),
            common::stream_object(&format!("<</Length {}>>", content.len()), content),
            font("ZapfDingbats"),
            font("Symbol"),
            b"/WinAnsiEncoding".to_vec(),
        ]);
        let text = unpdf::parse_bytes(&pdf).unwrap().plain_text();
        assert!(
            text.contains('\u{2713}') && text.contains('\u{03B1}'),
            "{encoding}: {text:?}"
        );
    }
}

#[test]
fn ligature_names_in_differences_read_as_their_letters() {
    let content = b"BT /F1 12 Tf 72 700 Td (\\200e classi\\201es a\\202er) Tj ET\n";
    let pdf = common::assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 5 0 R>>>>\
          /Contents 4 0 R>>"
            .to_vec(),
        common::stream_object(&format!("<</Length {}>>", content.len()), content),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding<</Type/Encoding\
          /BaseEncoding/WinAnsiEncoding/Differences[128/T_h/uni00660069/f_t]>>>>"
            .to_vec(),
    ]);
    let doc = PdfParser::from_bytes(&pdf)
        .and_then(|p| p.parse())
        .expect("synthetic PDF should parse");
    let text = to_text(&doc, &RenderOptions::default()).expect("text renders");
    assert!(
        text.contains("The classifies after"),
        "each ligature reads as the letters it joins, got {text:?}"
    );
}

fn differences_past_a_byte_pdf() -> Vec<u8> {
    let content = b"BT /F1 12 Tf 72 700 Td (ab) Tj ET\n";
    common::assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 5 0 R>>>>\
          /Contents 4 0 R>>"
            .to_vec(),
        common::stream_object(&format!("<</Length {}>>", content.len()), content),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica\
          /Encoding<</Type/Encoding/Differences[4294967295/a]>>>>"
            .to_vec(),
    ])
}

#[test]
fn a_differences_code_past_a_byte_renames_nothing() {
    let doc = PdfParser::from_bytes(&differences_past_a_byte_pdf())
        .and_then(|p| p.parse())
        .expect("synthetic PDF should parse");
    let text = to_text(&doc, &RenderOptions::default()).expect("text renders");
    assert!(text.contains("ab"), "got {text:?}");
}

#[cfg(feature = "standard-fonts")]
#[test]
fn a_differences_code_past_a_byte_paints_the_page() {
    use unpdf::parser::raster::{PageRegion, RasterOptions};
    let page = PdfParser::from_bytes(&differences_past_a_byte_pdf())
        .and_then(|p| {
            p.render_page(
                1,
                &RasterOptions {
                    dpi: 18.0,
                    region: PageRegion::Crop,
                    ..Default::default()
                },
            )
        })
        .expect("the page renders");
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}
