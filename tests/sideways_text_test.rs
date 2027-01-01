//! Text set sideways on an upright page is read the way it runs.
//!
//! A table too wide for the page is often turned a quarter by its own text matrix while the page
//! keeps `/Rotate 0`. Its rows then run up or down the page, and a reader that stays in the page's
//! space sees every row as a column. What is turned without being text to read that way -- the
//! labels of a chart, a note in the margin -- stays with the page.

mod common;

use unpdf::render::{to_markdown, RenderOptions};
use unpdf::PdfParser;

const W: f32 = 612.0;
const H: f32 = 792.0;

/// Where a point of the page turned clockwise by `turn` lies on the upright page, and the text
/// matrix whose baseline runs to the right once it is turned.
fn placed(turn: u16, x: f32, y: f32) -> ((f32, f32), [f32; 4]) {
    match turn {
        90 => ((W - y, x), [0.0, 1.0, -1.0, 0.0]),
        270 => ((y, H - x), [0.0, -1.0, 1.0, 0.0]),
        _ => ((x, y), [1.0, 0.0, 0.0, 1.0]),
    }
}

fn show(turn: u16, x: f32, y: f32, text: &str) -> String {
    let ((x, y), [a, b, c, d]) = placed(turn, x, y);
    format!("BT /F1 10 Tf {a} {b} {c} {d} {x} {y} Tm ({text}) Tj ET\n")
}

fn page(content: &str, (w, h): (f32, f32)) -> String {
    let pdf = common::assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 {w} {h}]\
             /Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        common::stream_object(
            &format!("<</Length {}>>", content.len()),
            content.as_bytes(),
        ),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_vec(),
    ]);
    let doc = PdfParser::from_bytes(&pdf).unwrap().parse().unwrap();
    to_markdown(&doc, &RenderOptions::default()).unwrap()
}

const ROWS: usize = 11;
const COLUMNS: usize = 6;

/// A table of six columns and eleven rows with a rule above it, one under its header and one
/// under its last row, its top at `top` on the page turned by `turn`.
fn table(turn: u16, top: f32) -> String {
    let mut content = String::new();
    let bottom = top - ROWS as f32 * 16.0;
    for y in [top, top - 16.0, bottom] {
        let ((x0, y0), _) = placed(turn, 90.0, y);
        let ((x1, y1), _) = placed(turn, 690.0, y);
        content.push_str(&format!("0.5 w {x0} {y0} m {x1} {y1} l S\n"));
    }
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let text = match (row, column) {
                (0, 0) => "Sample".to_string(),
                (0, c) => format!("Site {c}"),
                (r, 0) => format!("Group {r}"),
                (r, c) => format!("{r}.{c}5"),
            };
            let (x, y) = (
                100.0 + column as f32 * 100.0,
                top - 12.0 - row as f32 * 16.0,
            );
            content.push_str(&show(turn, x, y, &text));
        }
    }
    content
}

fn rows(markdown: &str) -> Vec<&str> {
    markdown.lines().filter(|l| l.starts_with('|')).collect()
}

#[test]
fn a_table_set_sideways_on_an_upright_page_is_the_same_table() {
    let upright = page(&table(0, 500.0), (H, W));
    assert_eq!(rows(&upright).len(), ROWS + 1, "{upright}");
    for turn in [90, 270] {
        assert_eq!(page(&table(turn, 500.0), (W, H)), upright, "turned {turn}");
    }
}

#[test]
fn a_sideways_table_stands_where_it_is_on_the_page() {
    for turn in [90, 270] {
        let mut content = table(turn, 400.0);
        content.push_str(&show(0, 72.0, 760.0, "The head of the page."));
        content.push_str(&show(0, 72.0, 30.0, "The foot of the page."));
        let md = page(&content, (W, H));
        let at = |text: &str| md.find(text).unwrap_or_else(|| panic!("{text}: {md}"));
        assert_eq!(rows(&md).len(), ROWS + 1, "{md}");
        assert!(at("The head of the page.") < at("| Sample"), "{md}");
        assert!(at("| Group 10") < at("The foot of the page."), "{md}");
    }
}

/// Upright labels stand between the turned ones: a drawing, and not a page turned by its content.
#[test]
fn turned_labels_of_a_chart_stay_with_the_page() {
    let mut content = String::new();
    for n in 0..24 {
        content.push_str(&show(90, 100.0, 80.0 + n as f32 * 20.0, "Category"));
    }
    content.push_str(&show(0, 72.0, 700.0, "Share of each category, in percent"));
    let md = page(&content, (W, H));
    assert!(md.contains("Share of each category, in percent"), "{md}");
    assert_eq!(md.matches("Category").count(), 24, "{md}");
    assert!(rows(&md).is_empty(), "{md}");
}
