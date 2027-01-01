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
    let content = |lines: &&[&str]| -> String {
        let lines = lines.iter().enumerate().filter(|(_, l)| !l.is_empty());
        lines
            .map(|(n, line)| {
                let y = 700 - 14 * n;
                format!("BT /F1 11 Tf 72 {y} Td ({line}) Tj ET\n")
            })
            .collect()
    };
    document(&pages.iter().map(content).collect::<Vec<_>>())
}

/// A document of a page for each of `pages`, with Helvetica as F1 and Courier as F2.
fn document(pages: &[String]) -> Document {
    let font = 3 + 2 * pages.len();
    let kids: String = (0..pages.len())
        .map(|i| format!("{} 0 R ", 3 + 2 * i))
        .collect();
    let mut objects = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        format!("<</Type/Pages/Kids[{kids}]/Count {}>>", pages.len()).into_bytes(),
    ];
    for (i, content) in pages.iter().enumerate() {
        objects.push(
            format!(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 {font} 0 R/F2 {} 0 R>>>>/Contents {} 0 R>>",
                font + 1,
                4 + 2 * i
            )
            .into_bytes(),
        );
        objects.push(stream_object(
            &format!("<</Length {}>>", content.len()),
            content.as_bytes(),
        ));
    }
    for face in ["Helvetica", "Courier"] {
        objects.push(
            format!("<</Type/Font/Subtype/Type1/BaseFont/{face}/Encoding/WinAnsiEncoding>>")
                .into_bytes(),
        );
    }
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

/// A page of code whose lines are numbered from `first`, in Helvetica with their right edges
/// aligned.
fn listing(first: usize, lines: &[&str]) -> String {
    let mut content = String::new();
    for (i, line) in lines.iter().enumerate() {
        let y = 700 - 12 * i;
        let number = (first + i).to_string();
        let x = 86.0 - 5.56 * number.len() as f32;
        content += &format!("BT /F1 10 Tf {x} {y} Td ({number}) Tj ET\n");
        let code = line.trim_start();
        let x = 92 + 6 * (line.len() - code.len());
        content += &format!("BT /F2 10 Tf {x} {y} Td ({code}) Tj ET\n");
    }
    content
}

/// The halves of a listing are one block of code, each line as far in as on paper: a page none of
/// whose lines starts at the left says so only beside the page before, and the page after it too.
#[test]
fn a_listing_cut_by_page_breaks_is_one_block_of_code() {
    let document = document(&[
        listing(8, &["while true; do", "  make one"]),
        listing(10, &["  make two", "    make three"]),
        listing(12, &["  make four", "done"]),
    ]);
    let code = "while true; do\n  make one\n  make two\n    make three\n  make four\ndone";
    assert_eq!(document.pages[0].continues_previous, None);
    for page in &document.pages[1..] {
        assert_eq!(page.continues_previous, Some(Continuation::Code));
    }
    let options = RenderOptions::default();
    let whole = markdown(&document, &options);
    assert_eq!(whole.trim_end(), format!("```\n{code}\n```"));
    assert_eq!(to_text(&document, &options).unwrap().trim_end(), code);
    assert_eq!(document.plain_text().trim_end(), code);

    let streamed =
        unpdf::render::collect_content(StreamingRenderer::new(&document, options.clone()).unwrap());
    assert_eq!(streamed.trim_end(), whole.trim_end());
    let mut blocks = BlockRenderer::new(options.clone());
    let pages = document.pages.iter();
    let mut paged: String = pages.map(|page| blocks.render_page(page)).collect();
    paged.push_str(&blocks.finish());
    assert_eq!(paged.trim_end(), whole.trim_end());

    let marked = options.with_page_markers(PageMarkerStyle::Comment);
    let marked = markdown(&document, &marked);
    assert_eq!(marked.matches("```").count(), 6, "{marked}");
}

/// Numbers that start again are another listing's, and a half that needs a longer fence than the
/// other keeps its own.
#[test]
fn listings_that_are_not_one_stay_apart() {
    let first = listing(1, &["make one", "make two"]);
    let other = document(&[first.clone(), listing(1, &["make three", "make four"])]);
    assert_eq!(other.pages[1].continues_previous, None);
    let fenced = document(&[first, listing(3, &["echo ```", "make four"])]);
    let options = RenderOptions::default();
    for document in [&other, &fenced] {
        let md = markdown(document, &options);
        assert!(md.contains("make two\n```\n"), "{md}");
    }
    let md = markdown(&fenced, &options);
    assert!(md.contains("````\necho ```\nmake four\n````"), "{md}");
}

/// A page of two columns of these lines each, a line every 14 points down to y 100.
fn columns(left: &[&str], right: &[&str]) -> Document {
    let column = |x: u32, lines: &[&str], top: usize| -> String {
        let lines = lines.iter().enumerate().filter(|(_, l)| !l.is_empty());
        lines
            .map(|(n, line)| {
                let y = top - 14 * n;
                format!("BT /F1 9 Tf {x} {y} Td ({line}) Tj ET\n")
            })
            .collect()
    };
    document(&[column(72, left, 700) + &column(320, right, 700)])
}

const FOOT: &[&str] = &[
    "The valve is opened only after the pressure in the",
    "line has been read twice, and the reading is set",
    "down in the log by the person who took it, with the",
    "time and the number of the gauge. The log stays by",
    "the machine until the shift that follows signs it,",
    "and a copy of it goes to the office with each of the",
];

#[test]
fn a_paragraph_that_runs_over_the_foot_of_a_column_is_one() {
    let head = &[
        "reports that the shift has made out that day, so",
        "that the two can be read side by side.",
        "",
        "The second paragraph starts here and it says other",
        "things, about the way the valve is closed again at",
        "the end of the day and who is to be told of that.",
    ];
    let document = columns(FOOT, head);
    let out = markdown(&document, &RenderOptions::default());
    assert!(
        out.contains("with each of the reports that the shift"),
        "{out}"
    );
    assert!(out.contains("side by side.\n\nThe second"), "{out}");
}

#[test]
fn a_column_that_opens_with_a_capital_opens_a_paragraph() {
    let head = &[
        "Reports are made out by each shift at the end of",
        "its day, and the two are read side by side by the",
        "office, which keeps them for as long as the plant",
        "is in use and for the three years that follow it,",
        "as the rules of the trade ask of every plant that",
        "runs under pressure.",
    ];
    let document = columns(FOOT, head);
    let out = markdown(&document, &RenderOptions::default());
    assert!(out.contains("each of the\n\nReports are"), "{out}");
}

#[test]
fn a_space_that_ends_a_line_is_not_doubled_where_its_paragraph_goes_on() {
    let spaced: Vec<String> = FIRST.iter().map(|line| format!("{line} ")).collect();
    let spaced: Vec<&str> = spaced.iter().map(String::as_str).collect();
    let document = parse(&[&spaced, SECOND]);
    let out = markdown(&document, &RenderOptions::default());
    assert!(out.contains(JOINED), "{out}");
}
