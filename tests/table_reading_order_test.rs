//! Where tables land in the reading order of a page, and what is not a table.

mod common;

use common::page_pdf;
use unpdf::model::Block;
use unpdf::parse_bytes;

const A4: &str = "/MediaBox[0 0 595 842]";

/// The page's blocks, as text, in output order — a table reads as `[table: first cell]`.
fn reading_order(pdf: &[u8]) -> Vec<String> {
    let doc = parse_bytes(pdf).unwrap();
    doc.pages[0]
        .elements
        .iter()
        .map(|b| match b {
            Block::Table(t) => format!(
                "[table: {}]",
                t.rows
                    .first()
                    .and_then(|r| r.cells.first())
                    .map(|c| c.plain_text())
                    .unwrap_or_default()
                    .trim()
            ),
            other => {
                let mut text = String::new();
                other.append_plain_text(&mut text);
                text.trim().to_string()
            }
        })
        .collect()
}

fn position(order: &[String], needle: &str) -> usize {
    order
        .iter()
        .position(|t| t.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} not in {order:#?}"))
}

/// Two columns of running text, each line on its own height — the right column set half a
/// line lower — are text, not a table whose rows each hold one cell.
#[test]
fn staggered_text_columns_are_not_a_table() {
    let mut content = String::new();
    for i in 0..5 {
        let y = 700 - i * 14;
        content.push_str(&format!("BT /F1 11 Tf 72 {y} Td (Left line {i}) Tj ET "));
        if i < 4 {
            let y = y - 7;
            content.push_str(&format!("BT /F1 11 Tf 320 {y} Td (Right line {i}) Tj ET "));
        }
    }
    let doc = parse_bytes(&page_pdf("", A4, content.as_bytes())).unwrap();
    let tables = doc.pages[0]
        .elements
        .iter()
        .filter(|b| matches!(b, Block::Table(_)))
        .count();
    assert_eq!(tables, 0, "{:#?}", doc.pages[0].elements);
}

/// A ruled table set in the right column of a two-column page is read where it stands:
/// after the whole left column and the right column's text above it, before the right
/// column's text below it. Sorting every block by height interleaved the two columns.
#[test]
fn a_table_in_a_column_is_read_in_that_column() {
    let mut content = String::new();
    // Left column: eight lines from the top of the page down.
    for i in 0..8 {
        let y = 760 - i * 14;
        content.push_str(&format!(
            "BT /F1 11 Tf 72 {y} Td (Left column running text line number {i}) Tj ET "
        ));
    }
    // Right column: three lines above the table, three below.
    for i in 0..3 {
        let y = 760 - i * 14;
        content.push_str(&format!(
            "BT /F1 11 Tf 320 {y} Td (Right column text above the table {i}) Tj ET "
        ));
    }
    for i in 0..3 {
        let y = 620 - i * 14;
        content.push_str(&format!(
            "BT /F1 11 Tf 320 {y} Td (Right column text below the table {i}) Tj ET "
        ));
    }
    // A 2x2 ruled table in the right column, between y = 640 and 700.
    content.push_str(
        "1 w 320 700 m 520 700 l S 320 670 m 520 670 l S 320 640 m 520 640 l S \
         320 640 m 320 700 l S 420 640 m 420 700 l S 520 640 m 520 700 l S \
         BT /F1 11 Tf 330 682 Td (Metric) Tj ET BT /F1 11 Tf 430 682 Td (Value) Tj ET \
         BT /F1 11 Tf 330 652 Td (Speed) Tj ET BT /F1 11 Tf 430 652 Td (42) Tj ET ",
    );
    let order = reading_order(&page_pdf("", A4, content.as_bytes()));

    let left_last = position(&order, "line number 7");
    let right_above = position(&order, "above the table 0");
    let table = position(&order, "[table: Metric]");
    let right_below = position(&order, "below the table 0");
    assert!(
        left_last < right_above,
        "the left column comes first: {order:#?}"
    );
    assert!(right_above < table, "{order:#?}");
    assert!(table < right_below, "{order:#?}");
    assert!(
        order
            .iter()
            .all(|t| !(t.contains("Left column") && t.contains("Right column"))),
        "no paragraph joins the two columns: {order:#?}"
    );
}

/// A ruled grid of `rows` with its top left corner at `(x, top)`: columns 60 wide, rows 20 tall.
fn ruled(x: i32, top: i32, rows: &[[&str; 3]]) -> String {
    let bottom = top - 20 * rows.len() as i32;
    let mut content = String::from("0.5 w ");
    for r in 0..=rows.len() as i32 {
        let y = top - 20 * r;
        content.push_str(&format!("{x} {y} m {} {y} l S ", x + 180));
    }
    for c in 0..=3 {
        let at = x + 60 * c;
        content.push_str(&format!("{at} {bottom} m {at} {top} l S "));
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let (at, y) = (x + 60 * c as i32 + 6, top - 20 * r as i32 - 14);
            content.push_str(&format!("BT /F1 10 Tf {at} {y} Td ({cell}) Tj ET "));
        }
    }
    content
}

const VALVES: [[&str; 3]; 3] = [
    ["Valve", "Turns", "State"],
    ["V-12", "18", "closed"],
    ["V-14", "6", "open"],
];

/// What a page break leaves of a table can be one row. Its cells are read together and in
/// order, apart from the text under it.
#[test]
fn one_ruled_row_is_read_whole_before_the_text_under_it() {
    let mut content = ruled(72, 780, &VALVES[2..]);
    content.push_str("BT /F1 10 Tf 72 746 Td (The text after the table goes on here.) Tj ET ");
    let order = reading_order(&page_pdf("", A4, content.as_bytes()));
    assert_eq!(
        order,
        ["V-14  6  open", "The text after the table goes on here."]
    );
}

/// The lines of a wrapped cell in such a row are one cell's.
#[test]
fn a_wrapped_cell_of_one_ruled_row_is_one_cell() {
    let content = "0.5 w 72 780 m 400 780 l S 72 740 m 400 740 l S \
        72 740 m 72 780 l S 150 740 m 150 780 l S 200 740 m 200 780 l S 400 740 m 400 780 l S \
        BT /F1 10 Tf 78 768 Td (Bypass) Tj ET BT /F1 10 Tf 78 752 Td (V-14) Tj ET \
        BT /F1 10 Tf 156 760 Td (6) Tj ET \
        BT /F1 10 Tf 206 768 Td (The night shift looks at the pressure) Tj ET \
        BT /F1 10 Tf 206 752 Td (and writes it down.) Tj ET ";
    assert_eq!(
        reading_order(&page_pdf("", A4, content.as_bytes())),
        ["Bypass V-14  6  The night shift looks at the pressure and writes it down."]
    );
}

/// Two columns with a table each at about one height: the blank bands the tables leave do not
/// cut the page across, and a table that broke at the foot of the left column goes on at the
/// head of the right one.
#[test]
fn columns_with_a_table_each_are_read_one_after_the_other() {
    let mut content = String::new();
    let mut lines = |x: i32, top: i32, name: &str| {
        for i in 0..8 {
            let y = top - i * 14;
            content.push_str(&format!(
                "BT /F1 10 Tf {x} {y} Td ({name} column text of line {i}) Tj ET "
            ));
        }
    };
    lines(72, 780, "Upper left");
    lines(72, 580, "Lower left");
    lines(320, 740, "Upper right");
    lines(320, 540, "Lower right");
    content.push_str(&ruled(72, 660, &VALVES));
    content.push_str(&ruled(320, 620, &VALVES));
    content.push_str(&ruled(72, 460, &VALVES[..2]));
    content.push_str(&ruled(320, 780, &VALVES[2..]));
    let order = reading_order(&page_pdf("", A4, content.as_bytes()));
    let tables: Vec<usize> = (0..order.len())
        .filter(|&i| order[i].starts_with("[table"))
        .collect();
    let at = |needle| position(&order, needle);
    assert_eq!(tables.len(), 3, "{order:#?}");
    let read = [
        at("Upper left"),
        tables[0],
        at("Lower left"),
        tables[1],
        at("V-14  6  open"),
        at("Upper right"),
        tables[2],
        at("Lower right"),
    ];
    assert!(read.is_sorted(), "{read:?} {order:#?}");
}

/// Lines that open alike, each word drawn by itself, have their word spaces at one place, and
/// that is not a gutter -- neither where the spaces are a little narrow for one nor where they
/// are as wide as one.
#[test]
fn lines_that_open_with_the_same_words_are_not_cut_into_columns() {
    for space in [4.4, 6.0] {
        let mut content = String::new();
        for (i, end) in ["intake", "bypass", "outlet"].iter().enumerate() {
            let y = 700 - 14 * i as i32;
            let mut x = 72.0;
            // Each word and its width in Helvetica at 10pt.
            for (word, width) in [
                ("Close", 25.6),
                ("the", 13.9),
                ("valve", 23.3),
                ("at", 8.3),
                ("the", 13.9),
                (end, 0.0),
            ] {
                content.push_str(&format!("BT /F1 10 Tf {x:.1} {y} Td ({word}) Tj ET "));
                x += width + space;
            }
        }
        let order = reading_order(&page_pdf("", A4, content.as_bytes()));
        assert_eq!(
            order
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            "Close the valve at the intake Close the valve at the bypass \
             Close the valve at the outlet",
            "{space}"
        );
    }
}
