//! A paragraph a page break runs through is one paragraph in what is written of the whole
//! document, and stays in two halves on its pages.

mod common;

use common::{assemble, stream_object};
use unpdf::model::{Continuation, Document};
use unpdf::render::{
    to_json, to_markdown, to_text, BlockRenderer, CleanupPreset, JsonFormat, PageMarkerStyle,
    PageSelection, RenderOptions, StreamingRenderer,
};

/// A document of a page for each of `pages`, whose lines are set one under another.
fn parse(pages: &[&[&str]]) -> Document {
    let font = 3 + 2 * pages.len();
    let kids: String = (0..pages.len())
        .map(|i| format!("{} 0 R ", 3 + 2 * i))
        .collect();
    let mut objects = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        format!("<</Type/Pages/Kids[{kids}]/Count {}>>", pages.len()).into_bytes(),
    ];
    for (i, lines) in pages.iter().enumerate() {
        let content: String = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| !line.is_empty())
            .map(|(n, line)| {
                let y = 700 - 14 * n;
                format!("BT /F1 11 Tf 72 {y} Td ({line}) Tj ET\n")
            })
            .collect();
        objects.push(
            format!(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 {font} 0 R>>>>/Contents {} 0 R>>",
                4 + 2 * i
            )
            .into_bytes(),
        );
        objects.push(stream_object(
            &format!("<</Length {}>>", content.len()),
            content.as_bytes(),
        ));
    }
    objects.push(b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_vec());
    unpdf::parse_bytes(&assemble(objects)).expect("parses")
}

const FIRST: &[&str] = &[
    "The valve is opened only after the pressure in the line has",
    "been read twice, and the reading is written in the log by the",
    "person who took it, with the time and the number of the",
];
const SECOND: &[&str] = &[
    "gauge that was read. The log stays with the machine until the",
    "shift that follows has signed it.",
    "",
    "The second paragraph starts here and says something else.",
];

const JOINED: &str = "the number of the gauge that was read.";

fn markdown(document: &Document, options: &RenderOptions) -> String {
    to_markdown(document, options).expect("renders")
}

#[test]
fn a_paragraph_cut_by_a_page_break_is_one_in_markdown_and_text() {
    let document = parse(&[FIRST, SECOND]);
    assert_eq!(document.pages[0].continues_previous, None);
    assert_eq!(
        document.pages[1].continues_previous,
        Some(Continuation::Paragraph)
    );
    let options = RenderOptions::default();
    let cleaned = RenderOptions::new().with_cleanup_preset(CleanupPreset::Standard);
    for out in [
        markdown(&document, &options),
        markdown(&document, &cleaned),
        to_text(&document, &options).unwrap(),
        to_text(&document, &cleaned).unwrap(),
        document.plain_text(),
    ] {
        assert!(out.contains(JOINED), "{out}");
        assert!(out.contains("signed it.\n\nThe second"), "{out}");
    }
}

/// Every way of writing the pages one after another gives the same text.
#[test]
fn pages_rendered_one_by_one_join_as_the_document_does() {
    let document = parse(&[FIRST, SECOND, SECOND]);
    for markers in [PageMarkerStyle::None, PageMarkerStyle::Comment] {
        let options = RenderOptions::default().with_page_markers(markers);
        let whole = markdown(&document, &options);
        let streamed = unpdf::render::collect_content(
            StreamingRenderer::new(&document, options.clone()).unwrap(),
        );
        assert_eq!(streamed.trim_end(), whole.trim_end());
        if markers == PageMarkerStyle::None {
            let mut blocks = BlockRenderer::new(options);
            let mut paged: String = document
                .pages
                .iter()
                .map(|page| blocks.render_page(page))
                .collect();
            paged.push_str(&blocks.finish());
            assert_eq!(paged.trim_end(), whole.trim_end());
        }
    }
}

#[test]
fn a_page_marker_keeps_the_halves_apart() {
    let document = parse(&[FIRST, SECOND]);
    let options = RenderOptions::default().with_page_markers(PageMarkerStyle::Comment);
    let out = markdown(&document, &options);
    assert!(!out.contains(JOINED), "{out}");
    assert!(
        out.contains("<!-- page 2 -->\n\ngauge that was read."),
        "{out}"
    );
}

#[test]
fn pages_that_do_not_follow_each_other_are_not_joined() {
    let document = parse(&[FIRST, FIRST, SECOND]);
    let options = RenderOptions::default().with_pages(PageSelection::Pages(vec![1, 3]));
    assert!(!markdown(&document, &options).contains(JOINED));
    assert!(!to_text(&document, &options).unwrap().contains(JOINED));
}

#[test]
fn the_pages_of_json_say_that_the_paragraph_goes_on() {
    let document = parse(&[FIRST, SECOND]);
    let json: serde_json::Value =
        serde_json::from_str(&to_json(&document, JsonFormat::Compact).unwrap()).unwrap();
    assert!(json["pages"][0].get("continues_previous").is_none());
    assert_eq!(json["pages"][1]["continues_previous"], "paragraph");
}

#[test]
fn what_ends_or_starts_a_paragraph_is_left_alone() {
    let ended: &[&str] = &[
        FIRST[0],
        FIRST[1],
        "person who took it, with the time of reading it.",
    ];
    let capital: &[&str] = &[
        "Gauges are read twice and each reading is written in the",
        "log.",
    ];
    let item: &[&str] = &[
        "b\\) gauges that were read twice and each reading of them in",
        "logs.",
    ];
    for (first, second) in [(ended, SECOND), (FIRST, capital), (FIRST, item)] {
        let document = parse(&[first, second]);
        assert_eq!(document.pages[1].continues_previous, None, "{second:?}");
    }
}
