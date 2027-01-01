//! Text set in cards side by side on a slide is read card by card, and its first lines, which
//! level out across the cards, are no table.

mod common;

use common::{assemble, stream_object};

/// What is written for a slide with `lines` on it: where each stands, its size and its text.
fn slide(lines: &[(f32, f32, f32, &str)]) -> String {
    let content: String = lines
        .iter()
        .map(|(x, y, size, text)| format!("BT /F1 {size} Tf {x} {y} Td ({text}) Tj ET "))
        .collect();
    let pdf = assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 960 540]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>"
            .to_vec(),
        stream_object(&format!("<</Length {}>>", content.len()), content.as_bytes()),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_vec(),
    ]);
    let doc = unpdf::parse_bytes(&pdf).expect("parses");
    unpdf::render::to_markdown(&doc, &unpdf::RenderOptions::default()).expect("renders")
}

const TITLE: (f32, f32, f32, &str) = (
    64.0,
    460.0,
    22.0,
    "One service for the whole of the year, whatever the weather brings",
);

/// The first lines of three cards, on shared baselines.
const HEADS: [(f32, f32, f32, &str); 6] = [
    (64.0, 390.0, 12.0, "Repairs on the day"),
    (353.0, 390.0, 12.0, "Parts from the shelf"),
    (657.0, 390.0, 12.0, "Visits by appointment"),
    (64.0, 372.0, 12.0, "Calls are answered first"),
    (353.0, 372.0, 12.0, "Orders leave by noon"),
    (657.0, 372.0, 12.0, "Evenings are kept free"),
];

fn in_order(md: &str, texts: &[&str]) {
    let at: Vec<Option<usize>> = texts.iter().map(|text| md.find(text)).collect();
    assert!(
        at.iter().all(Option::is_some) && at.is_sorted(),
        "{texts:?} in order: {md}"
    );
}

#[test]
fn cards_side_by_side_are_read_one_by_one() {
    let mut lines = vec![TITLE];
    lines.extend(HEADS);
    lines.extend([
        (80.0, 325.0, 10.0, "Boilers and pumps"),
        (80.0, 301.0, 10.0, "Roofs and gutters"),
        (370.0, 318.0, 10.0, "Valves of every size"),
        (370.0, 283.0, 10.0, "Seals and filters"),
        (670.0, 330.0, 10.0, "Mornings in the town"),
        (670.0, 290.0, 10.0, "Afternoons elsewhere"),
    ]);
    let md = slide(&lines);
    assert!(!md.contains('|'), "no table: {md}");
    in_order(
        &md,
        &[
            "One service",
            "Repairs on the day",
            "Calls are answered",
            "Boilers and pumps",
            "Roofs and gutters",
            "Parts from the shelf",
            "Orders leave",
            "Valves of every",
            "Seals and filters",
            "Visits by",
            "Evenings are",
            "Mornings in",
            "Afternoons elsewhere",
        ],
    );
}

#[test]
fn a_table_over_a_note_across_its_columns_stays_a_table() {
    let mut lines = vec![TITLE];
    lines.extend(HEADS);
    lines.extend([
        (64.0, 330.0, 10.0, "All of this holds from the first of March to the last day of October, and in the winter months by arrangement"),
        (64.0, 316.0, 10.0, "with the office that looks after the district, whose number is on the back of the card each customer is sent."),
        (64.0, 302.0, 10.0, "Ask there"),
    ]);
    let md = slide(&lines);
    assert!(md.contains("| Visits by appointment |"), "a table: {md}");
}
