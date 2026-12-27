//! A heading's level is where its size stands among the headings of the whole document, not of
//! its own page: the largest line of page 2 is a chapter when page 1 holds the title.

mod common;

use std::ops::ControlFlow;

use unpdf::render::{to_markdown, RenderOptions};
use unpdf::{parse_bytes, Block, Page, PageStreamOptions, ParseEvent, PdfParser};

/// A line of a page: `(size, y, text)`.
type Line<'a> = (u32, u32, &'a str);

/// A document whose pages draw `pages`' lines, every one at the left margin in Helvetica.
fn document(pages: &[&[Line]]) -> Vec<u8> {
    let font = 3 + 2 * pages.len();
    let kids: String = (0..pages.len())
        .map(|i| format!("{} 0 R ", 3 + 2 * i))
        .collect();
    let mut objects = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        format!("<</Type/Pages/Kids[{kids}]/Count {}>>", pages.len()).into_bytes(),
    ];
    for (i, lines) in pages.iter().enumerate() {
        objects.push(
            format!(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]\
                  /Resources<</Font<</F1 {font} 0 R>>>>/Contents {} 0 R>>",
                4 + 2 * i
            )
            .into_bytes(),
        );
        let content: String = lines
            .iter()
            .map(|(size, y, text)| format!("BT /F1 {size} Tf 72 {y} Td ({text}) Tj ET\n"))
            .collect();
        objects.push(common::stream_object(
            &format!("<</Length {}>>", content.len()),
            content.as_bytes(),
        ));
    }
    objects.push(b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_vec());
    common::assemble(objects)
}

/// Two lines of 12-point body text from `y` down.
fn body(y: u32) -> [Line<'static>; 2] {
    [
        (
            12,
            y,
            "This paragraph of the body runs from one margin to the other,",
        ),
        (
            12,
            y - 15,
            "and it goes on for a second line before it comes to its end.",
        ),
    ]
}

fn headings(pages: &[Page]) -> Vec<(u8, String)> {
    pages
        .iter()
        .flat_map(|p| &p.elements)
        .filter_map(|b| match b {
            Block::Paragraph(p) => p.style.heading_level.map(|l| (l, p.plain_text())),
            _ => None,
        })
        .collect()
}

fn title_then_chapters() -> Vec<u8> {
    let first = [&[(24, 760, "The Document")][..], &body(720), &body(680)].concat();
    let chapter = [&[(18, 760, "A Chapter")][..], &body(720), &body(680)].concat();
    document(&[&first, &chapter, &chapter])
}

#[test]
fn a_chapter_at_the_top_of_its_page_ranks_below_the_title_on_page_one() {
    let doc = parse_bytes(&title_then_chapters()).unwrap();
    let found = headings(&doc.pages);
    assert_eq!(
        found,
        [
            (1, "The Document".to_string()),
            (2, "A Chapter".to_string()),
            (2, "A Chapter".to_string()),
        ]
    );
    let markdown = to_markdown(&doc, &RenderOptions::default()).unwrap();
    assert!(markdown.contains("\n## A Chapter"), "{markdown}");
}

/// Delivered one at a time, a page's headings are ranked among those delivered so far.
#[test]
fn streamed_pages_rank_their_headings_among_the_pages_before_them() {
    let mut pages = Vec::new();
    PdfParser::from_bytes(&title_then_chapters())
        .unwrap()
        .for_each_page(PageStreamOptions::default(), |event| {
            if let ParseEvent::PageParsed(page) = event {
                pages.push(page);
            }
            ControlFlow::Continue(())
        })
        .unwrap();
    let levels: Vec<u8> = headings(&pages).into_iter().map(|(l, _)| l).collect();
    assert_eq!(levels, [1, 2, 2]);
}

/// The last line of a page heads the text on the next one.
#[test]
fn a_title_on_the_last_line_of_a_page_is_a_heading() {
    let first = [
        &[(24, 760, "The Document")][..],
        &body(720),
        &body(680),
        &[(16, 60, "The Next Section")],
    ]
    .concat();
    let second = [&body(760)[..], &body(720)].concat();
    let doc = parse_bytes(&document(&[&first, &second])).unwrap();
    let found = headings(&doc.pages);
    assert!(
        found.contains(&(2, "The Next Section".to_string())),
        "{found:?}"
    );
}

/// What a page's footer says there is no title.
#[test]
fn a_page_number_or_a_link_on_the_last_line_of_a_page_is_not_a_heading() {
    for text in ["Page 6 / 12", "Folio 6 of 12", "return to contents"] {
        let page = [
            &[(24, 760, "The Document")][..],
            &body(720),
            &body(680),
            &[(13, 60, text)],
        ]
        .concat();
        let bold = String::from_utf8_lossy(&document(&[&page]))
            .replace("/BaseFont/Helvetica>>", "/BaseFont/Helvetica-Bold>>");
        for pdf in [document(&[&page]), bold.into_bytes()] {
            let doc = parse_bytes(&pdf).unwrap();
            let found = headings(&doc.pages);
            assert!(found.iter().all(|(_, t)| t != text), "{found:?}");
        }
    }
}

/// A face with no bold leaves a small step in size as the only sign of a section title.
#[test]
fn a_short_line_a_little_larger_than_the_body_over_body_text_is_a_heading() {
    let page = [
        &[(24, 760, "The Document")][..],
        &body(720),
        &[(13, 680, "Purpose of the work")],
        &body(660),
        &body(620),
    ]
    .concat();
    let doc = parse_bytes(&document(&[&page])).unwrap();
    let found = headings(&doc.pages);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[1].1, "Purpose of the work");
    assert!(found[1].0 > found[0].0, "{found:?}");
}

/// The same line that is a sentence, or body text a size up, is text.
#[test]
fn a_sentence_a_little_larger_than_the_body_is_not_a_heading() {
    for text in ["It was a note.", "and so on to the end"] {
        let page = [
            &[(24, 760, "The Document")][..],
            &body(720),
            &[(13, 680, text)],
            &body(660),
            &body(620),
        ]
        .concat();
        let doc = parse_bytes(&document(&[&page])).unwrap();
        assert_eq!(headings(&doc.pages).len(), 1, "{text}");
    }
}

/// On a contents page a part's name over the entries of its sections is an entry too.
#[test]
fn a_contents_page_entry_a_little_larger_than_the_rest_is_not_a_heading() {
    let page = [
        (24, 760, "Contents"),
        (13, 720, "Part One"),
        (12, 700, "The first section of the first part of the book 3"),
        (
            12,
            685,
            "The second section of the first part of the book 9",
        ),
        (13, 660, "Part Two"),
        (
            12,
            640,
            "The first section of the second part of the book 14",
        ),
        (
            12,
            625,
            "The second section of the second part of the book 21",
        ),
    ];
    let doc = parse_bytes(&document(&[&page])).unwrap();
    let found = headings(&doc.pages);
    assert_eq!(found, [(1, "Contents".to_string())]);
}

/// `document(pages)` with every line in bold, the 10-point ones excepted.
fn with_bold_titles(pages: &[&[Line]]) -> Vec<u8> {
    let pdf = String::from_utf8_lossy(&document(pages)).into_owned();
    let mut objects: Vec<Vec<u8>> = Vec::new();
    for object in pdf.split("endobj").filter(|o| o.contains(" 0 obj")) {
        let (_, body) = object.split_once(" 0 obj").unwrap();
        objects.push(body.trim().as_bytes().to_vec());
    }
    let bold = objects.len() + 1;
    for object in &mut objects {
        let text = String::from_utf8_lossy(object).into_owned();
        if let Some((_, content)) = text.split_once("stream") {
            let content = content.trim().trim_end_matches("endstream").trim();
            let content = content
                .replace("/F1 1", "/F2 1")
                .replace("/F2 10 ", "/F1 10 ");
            *object = common::stream_object(
                &format!("<</Length {}>>", content.len()),
                content.as_bytes(),
            );
        } else {
            *object = text
                .replace("/Font<<", &format!("/Font<</F2 {bold} 0 R"))
                .into_bytes();
        }
    }
    objects.push(b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica-Bold>>".to_vec());
    common::assemble(objects)
}

/// A chapter and its first section, two points apart, are two headings and not one title.
#[test]
fn a_section_title_under_its_chapter_is_a_heading_of_its_own() {
    const TEXT: &str = "The paragraph under the title runs on well past the end of it.";
    let page = [
        (18, 760, "The Regulation"),
        (14, 720, "Chapter One"),
        (12, 695, "Purpose of this"),
        (10, 675, TEXT),
        (12, 640, "Scope of this"),
        (10, 620, TEXT),
        (14, 580, "Chapter Two"),
        (12, 555, "Inspection of it"),
        (10, 535, TEXT),
    ];
    let expected = [
        (1, "The Regulation"),
        (2, "Chapter One"),
        (3, "Purpose of this"),
        (3, "Scope of this"),
        (2, "Chapter Two"),
        (3, "Inspection of it"),
    ];
    let expected = expected.map(|(level, text)| (level, text.to_string()));
    // The step between a title and the body: enough to be a heading by size, and not.
    for body in [10, 11] {
        let page = page.map(|(size, y, text)| (if size == 10 { body } else { size }, y, text));
        let pdf = with_bold_titles(&[&page]);
        let pdf = if body == 11 {
            String::from_utf8_lossy(&pdf)
                .replace("/F2 11 ", "/F1 11 ")
                .into_bytes()
        } else {
            pdf
        };
        let doc = parse_bytes(&pdf).unwrap();
        assert_eq!(headings(&doc.pages), expected, "body {body}");
    }
}

/// In a face with no bold, the last line of a page under a chapter title heads the next page.
#[test]
fn a_section_title_under_its_chapter_at_the_foot_of_a_page_is_a_heading() {
    let first = [
        &[(24, 760, "The Document")][..],
        &body(720),
        &body(680),
        &[(17, 100, "Chapter Three"), (13, 60, "Scope of the work")],
    ]
    .concat();
    let doc = parse_bytes(&document(&[&first, &body(760)])).unwrap();
    let found = headings(&doc.pages);
    assert_eq!(found.len(), 3, "{found:?}");
    assert_eq!(found[2], (3, "Scope of the work".to_string()));
}

/// The title of a numbered section right over that of its first part, or over a numbered list, is a
/// heading, and the part one level below the section however the two are set.
#[test]
fn a_section_and_its_first_part_under_it_are_two_headings() {
    const TEXT: &str = "The paragraph under the title runs on well past the end of it.";
    let page = |section: u32, part: u32| {
        [
            (20, 760, "Plating Standard"),
            (section, 725, "1. Scope of use"),
            (10, 705, TEXT),
            (section, 675, "2. Preparation"),
            (part, 652, "2.1 Degreasing"),
            (10, 632, TEXT),
            (part, 602, "2.2 Pickling"),
            (10, 582, TEXT),
            (section, 552, "3. When it fails"),
            (10, 532, "1. Turn off the rectifier."),
            (10, 517, "2. Tell the foreman."),
            (section, 487, "4. Plating"),
            (10, 467, TEXT),
        ]
    };
    let expect = |found: Vec<(u8, String)>, section: u8, how: &str| {
        let expected = [
            (1, "Plating Standard"),
            (section, "1. Scope of use"),
            (section, "2. Preparation"),
            (section + 1, "2.1 Degreasing"),
            (section + 1, "2.2 Pickling"),
            (section, "3. When it fails"),
            (section, "4. Plating"),
        ]
        .map(|(level, text)| (level, text.to_string()));
        assert_eq!(found, expected, "{how}");
    };
    // In bold, both a little larger than the text or the section alone.
    for part in [13, 11] {
        let doc = parse_bytes(&with_bold_titles(&[&page(13, part)])).unwrap();
        expect(headings(&doc.pages), 2, &format!("bold, part {part}"));
    }
    // In no bold, the part in the size of the text: its number alone says what it is.
    let doc = parse_bytes(&document(&[&page(12, 10)])).unwrap();
    expect(headings(&doc.pages), 3, "one face");
}

/// Lines of the text that open with a number like a section's are no titles without one to go on
/// from, nor are the entries of a contents page.
#[test]
fn a_numbered_line_of_the_text_is_not_a_part_title() {
    let page = [
        (20, 760, "Plating Standard"),
        (10, 725, "2.4 Rinse"),
        (
            10,
            710,
            "The paragraph under the line runs on well past the end of it.",
        ),
        (12, 675, "1. Scope of use 3"),
        (10, 660, "1.1 Where it holds 4"),
        (
            10,
            645,
            "1.2 Where it does not hold, with the reasons for each case 5",
        ),
    ];
    let doc = parse_bytes(&document(&[&page])).unwrap();
    let found = headings(&doc.pages);
    assert!(
        !found
            .iter()
            .any(|(_, t)| t.starts_with("2.4") || t.starts_with("1.")),
        "{found:?}"
    );
}
