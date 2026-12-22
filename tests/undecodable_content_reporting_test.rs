//! A content stream the parser cannot decode is content the page lost, and lenient
//! parsing -- the default -- keeps going without it. That is the point of lenient, but
//! the loss has to be reported: a page whose only content stream failed comes back
//! empty, which otherwise reads exactly like a blank page. A stream that is damaged -- cut
//! short, or its checksum wrong -- is read as far as it can be and counted the same.

mod common;

use unpdf::parser::ErrorMode;
use unpdf::{parse_bytes_with_options, Document, ParseOptions};

fn lenient(bytes: &[u8]) -> Document {
    parse_bytes_with_options(
        bytes,
        ParseOptions::default().with_error_mode(ErrorMode::Lenient),
    )
    .expect("lenient must not fail the document over an undecodable content stream")
}

/// The more common shape: the page has one content stream, and it is the one that failed.
#[test]
fn a_page_whose_only_content_stream_cannot_be_decoded_reports_it() {
    let doc = lenient(&common::undecodable_content_pdf());

    assert_eq!(doc.pages.len(), 1, "the page is kept, empty");
    assert_eq!(doc.pages[0].undecodable_content_streams, 1);
    assert_eq!(doc.extraction_quality.undecodable_content_streams, 1);
}

#[test]
fn a_content_array_with_one_undecodable_part_reports_it() {
    let doc = lenient(&common::partly_undecodable_content_pdf());

    assert!(
        doc.plain_text().contains("Hello World"),
        "the readable part is kept"
    );
    assert_eq!(doc.pages[0].undecodable_content_streams, 1);
    assert_eq!(doc.extraction_quality.undecodable_content_streams, 1);
}

#[test]
fn undecodable_content_produces_a_warning() {
    let doc = lenient(&common::undecodable_content_pdf());

    let warning = doc
        .extraction_quality
        .warning_message()
        .expect("a document that lost content must warn");
    assert!(
        warning.contains("content stream"),
        "the warning must name what was lost, not guess at causes: {warning:?}"
    );
}

#[test]
fn a_healthy_document_reports_no_undecodable_content() {
    let doc = lenient(&common::text_pdf());

    assert_eq!(doc.pages[0].undecodable_content_streams, 0);
    assert_eq!(doc.extraction_quality.undecodable_content_streams, 0);
}

/// The document total is built from the pages, and the count reaches the JSON the
/// bindings read.
#[test]
fn the_count_is_the_sum_of_its_pages_and_reaches_the_json() {
    let doc = lenient(&common::partly_undecodable_content_pdf());

    let total: usize = doc
        .pages
        .iter()
        .map(|p| p.undecodable_content_streams)
        .sum();
    assert_eq!(total, doc.extraction_quality.undecodable_content_streams);

    let json = serde_json::to_string(&doc.extraction_quality).expect("quality serialises");
    assert!(json.contains("\"undecodable_content_streams\":1"), "{json}");
}

/// Two hundred numbered lines, compressed: long enough that half of it still holds text.
fn compressed_lines() -> Vec<u8> {
    use std::io::Write;
    let mut content = b"BT /F1 3 Tf 72 800 Td 3.5 TL\n".to_vec();
    for line in 0..200 {
        content.extend_from_slice(format!("(Line {line} of the page) Tj T*\n").as_bytes());
    }
    content.extend_from_slice(b"ET\n");
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&content).unwrap();
    encoder.finish().unwrap()
}

fn strict(bytes: &[u8]) -> unpdf::Result<Document> {
    parse_bytes_with_options(
        bytes,
        ParseOptions::default().with_error_mode(ErrorMode::Strict),
    )
}

/// The page as far as it can be read, the count, and a strict parse that refuses it.
#[test]
fn a_content_stream_cut_short_is_read_as_far_as_it_goes_and_counted() {
    let whole = compressed_lines();
    let pdf = common::flate_content_pdf(&whole[..whole.len() / 2]);
    let doc = lenient(&pdf);

    let text = doc.plain_text();
    assert!(text.contains("Line 0 of the page"), "{text}");
    assert!(!text.contains("Line 199 of the page"), "{text}");
    assert_eq!(doc.pages[0].undecodable_content_streams, 1);
    assert_eq!(doc.extraction_quality.undecodable_content_streams, 1);
    assert!(doc.extraction_quality.warning_message().is_some());
    assert!(strict(&pdf).is_err());
}

#[test]
fn a_content_stream_whose_checksum_does_not_match_is_counted() {
    let mut data = compressed_lines();
    *data.last_mut().unwrap() ^= 1;
    let doc = lenient(&common::flate_content_pdf(&data));

    assert!(doc.plain_text().contains("Line 199 of the page"));
    assert_eq!(doc.pages[0].undecodable_content_streams, 1);
}

/// Streams that only lack what follows their data are whole: producers write them, and every
/// reader shows them in full.
#[test]
fn a_content_stream_without_its_checksum_is_whole() {
    let data = compressed_lines();
    for (name, data) in [
        ("whole", data.clone()),
        ("no checksum", data[..data.len() - 4].to_vec()),
        ("bytes after its end", [&data[..], b"\r\n\r\n"].concat()),
    ] {
        let pdf = common::flate_content_pdf(&data);
        let doc = lenient(&pdf);
        assert!(doc.plain_text().contains("Line 199 of the page"), "{name}");
        assert_eq!(doc.pages[0].undecodable_content_streams, 0, "{name}");
        assert!(strict(&pdf).is_ok(), "{name}");
    }
}

/// A form painted twice is one stream.
#[test]
fn a_damaged_form_is_counted_once() {
    let whole = compressed_lines();
    let half = &whole[..whole.len() / 2];
    let form = common::stream_object(
        &format!(
            "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]/Filter/FlateDecode\
              /Resources<</Font<</F1<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>>>\
              /Length {}>>",
            half.len()
        ),
        half,
    );
    let doc = lenient(&common::page_pdf_with_xobjects(
        "/MediaBox[0 0 595 842]",
        b"q /Fm1 Do Q q /Fm1 Do Q\n",
        vec![("Fm1", form)],
    ));

    assert!(doc.plain_text().contains("Line 0 of the page"));
    assert_eq!(doc.pages[0].undecodable_content_streams, 1);
}
