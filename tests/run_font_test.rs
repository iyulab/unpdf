//! Every run of text says the font it is set in and its size, wherever on the page it stands.

mod common;

use common::{assemble, stream_object};
use unpdf::model::{Block, InlineContent, Page, Paragraph};

/// A page with `/F1` Times, `/F2` a subset of Arial and `/F3` Helvetica-Bold,
/// and `/F4` a font without a name.
fn page(content: &str) -> Page {
    let objects: Vec<Vec<u8>> = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]\
          /Resources<</Font<</F1 5 0 R/F2 6 0 R/F3 7 0 R/F4 8 0 R>>>>/Contents 4 0 R>>"
            .to_vec(),
        stream_object(
            &format!("<</Length {}>>", content.len()),
            content.as_bytes(),
        ),
        b"<</Type/Font/Subtype/Type1/BaseFont/Times-Roman>>".to_vec(),
        b"<</Type/Font/Subtype/TrueType/BaseFont/ABCDEF+ArialMT>>".to_vec(),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica-Bold>>".to_vec(),
        b"<</Type/Font/Subtype/Type1/Encoding/WinAnsiEncoding>>".to_vec(),
    ];
    let doc = unpdf::parse_bytes(&assemble(objects)).expect("parses");
    doc.pages.into_iter().next().unwrap()
}

fn runs(paragraph: &Paragraph) -> Vec<(String, Option<String>, Option<f32>)> {
    paragraph
        .content
        .iter()
        .filter_map(|item| match item {
            InlineContent::Text(run) => Some((
                run.text.trim().to_string(),
                run.style.font_name.clone(),
                run.style.font_size,
            )),
            _ => None,
        })
        .collect()
}

fn run(text: &str, font: &str, size: f32) -> (String, Option<String>, Option<f32>) {
    (text.into(), Some(font.into()), Some(size))
}

fn paragraphs(page: &Page) -> impl Iterator<Item = &Paragraph> {
    page.elements.iter().filter_map(|block| match block {
        Block::Paragraph(p) => Some(p),
        _ => None,
    })
}

const BODY: &str = "BT /F1 11 Tf 72 700 Td (The first line of a paragraph of body text on) Tj \
                    0 -13 Td (the page, and then the second line of it.) Tj ET\n";

#[test]
fn a_paragraph_in_one_font_is_one_run_across_its_lines() {
    let page = page(BODY);
    let first = paragraphs(&page).next().expect("a paragraph");
    assert_eq!(
        runs(first),
        [run(
            "The first line of a paragraph of body text on the page, and then the second line of it.",
            "Times-Roman",
            11.0
        )]
    );
}

/// A subset's tag is not part of the font's name.
#[test]
fn a_word_in_another_font_is_a_run_of_its_own() {
    let page = page(
        "BT /F1 11 Tf 72 700 Td (Set the option ) Tj /F2 11 Tf (verbose) Tj \
         /F1 11 Tf ( before the run.) Tj ET",
    );
    let first = paragraphs(&page).next().expect("a paragraph");
    assert_eq!(
        runs(first),
        [
            run("Set the option", "Times-Roman", 11.0),
            run("verbose", "ArialMT", 11.0),
            run("before the run.", "Times-Roman", 11.0),
        ]
    );
}

/// A font need not say its name; the size is the page's.
#[test]
fn a_font_without_a_name_gives_the_size_alone() {
    let page = page("BT /F4 11 Tf 72 700 Td (Some text on the page.) Tj ET");
    let first = paragraphs(&page).next().expect("a paragraph");
    assert_eq!(
        runs(first),
        [("Some text on the page.".into(), None, Some(11.0))]
    );
}

/// A heading is written without its marks, and still says its font.
#[test]
fn a_heading_says_its_font() {
    let page = page(&format!(
        "BT /F3 20 Tf 72 740 Td (Introduction) Tj ET\n{BODY}"
    ));
    let heading = paragraphs(&page)
        .find(|p| p.style.heading_level.is_some())
        .expect("a heading");
    assert_eq!(runs(heading), [run("Introduction", "Helvetica-Bold", 20.0)]);
}

#[test]
fn a_table_cell_says_its_font() {
    let mut content = String::from("1 w\n");
    for y in [600, 620, 640] {
        content.push_str(&format!("72 {y} m 372 {y} l S\n"));
    }
    for x in [72, 222, 372] {
        content.push_str(&format!("{x} 600 m {x} 640 l S\n"));
    }
    for (x, y, font, text) in [
        (80, 626, "F3", "Name"),
        (230, 626, "F3", "Value"),
        (80, 606, "F1", "width"),
        (230, 606, "F2", "12"),
    ] {
        content.push_str(&format!("BT /{font} 9 Tf {x} {y} Td ({text}) Tj ET\n"));
    }
    let page = page(&content);
    let table = page
        .elements
        .iter()
        .find_map(|block| match block {
            Block::Table(table) => Some(table),
            _ => None,
        })
        .expect("a table");
    let cells: Vec<_> = table
        .rows
        .iter()
        .flat_map(|row| &row.cells)
        .flat_map(|cell| cell.content.iter().flat_map(runs))
        .collect();
    assert_eq!(
        cells,
        [
            run("Name", "Helvetica-Bold", 9.0),
            run("Value", "Helvetica-Bold", 9.0),
            run("width", "Times-Roman", 9.0),
            run("12", "ArialMT", 9.0),
        ]
    );
}
