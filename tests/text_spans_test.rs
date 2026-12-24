//! The positioned text runs a page keeps on request.

mod common;

use common::{assemble, stream_object};
use unpdf::parser::TextSpan;
use unpdf::{PageStreamOptions, ParseEvent, ParseOptions, PdfParser};

/// Two pages of the same content, a line of text and a page number, with `extra` in the page
/// dictionaries.
fn document(extra: &str) -> Vec<u8> {
    let content = b"BT /F1 12 Tf 100 700 Td (Hello there) Tj ET BT /F1 9 Tf 300 20 Td (7) Tj ET";
    let page = format!(
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]{extra}\
          /Resources<</Font<</F1 6 0 R>>>>/Contents 5 0 R>>"
    );
    assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>".to_vec(),
        page.clone().into_bytes(),
        page.into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_vec(),
    ])
}

fn placed(spans: &[TextSpan]) -> Vec<(&str, f32, f32)> {
    spans
        .iter()
        .map(|span| (span.text.as_str(), span.x, span.y))
        .collect()
}

#[test]
fn a_page_keeps_its_text_runs_on_request_and_reads_the_same() {
    let bytes = document("");
    let parse = |options| {
        PdfParser::from_bytes_with_options(&bytes, options)
            .and_then(|parser| parser.parse())
            .expect("the fixture parses")
    };
    let plain = parse(ParseOptions::default());
    let kept = parse(ParseOptions::default().with_text_spans(true));

    assert!(plain.pages.iter().all(|page| page.text_spans.is_empty()));
    assert_eq!(kept.pages.len(), 2);
    for page in &kept.pages {
        assert_eq!(
            placed(&page.text_spans),
            [("Hello there", 100.0, 700.0), ("7", 300.0, 20.0)],
            "the page number, which no block holds, is kept too"
        );
    }
    assert_eq!(
        serde_json::to_string(&kept).unwrap(),
        serde_json::to_string(&plain).unwrap(),
        "the runs are not part of the JSON, and the blocks do not change"
    );
}

#[test]
fn streamed_pages_keep_their_text_runs() {
    let bytes = document("");
    let parser = PdfParser::from_bytes(&bytes).expect("the fixture opens");
    for parallel in [false, true] {
        let options = PageStreamOptions {
            keep_text_spans: true,
            parallel,
            ..Default::default()
        };
        let mut texts = Vec::new();
        parser
            .for_each_page(options, |event| {
                if let ParseEvent::PageParsed(page) = event {
                    texts.extend(page.text_spans.iter().map(|span| span.text.clone()));
                }
                std::ops::ControlFlow::Continue(())
            })
            .expect("the fixture streams");
        assert_eq!(texts, ["Hello there", "7", "Hello there", "7"]);
    }
}

#[test]
fn text_runs_are_measured_from_the_corner_of_the_page_as_shown() {
    let bytes = document("/CropBox[50 10 545 800]");
    let doc =
        PdfParser::from_bytes_with_options(&bytes, ParseOptions::default().with_text_spans(true))
            .and_then(|parser| parser.parse())
            .expect("the fixture parses");
    assert_eq!(
        placed(&doc.pages[0].text_spans),
        [("Hello there", 50.0, 690.0), ("7", 250.0, 10.0)]
    );
}
