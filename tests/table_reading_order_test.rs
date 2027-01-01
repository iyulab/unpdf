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

/// One line per height, each given as (x, y, text).
fn lines_at(lines: &[(i32, i32, &str)]) -> String {
    lines
        .iter()
        .map(|(x, y, text)| format!("BT /F1 11 Tf {x} {y} Td ({text}) Tj ET "))
        .collect()
}

fn assert_in_order(order: &[String], needles: &[&str]) {
    let text = order.join("\n");
    let at: Vec<usize> = needles
        .iter()
        .map(|n| {
            text.find(n)
                .unwrap_or_else(|| panic!("{n:?} not in {order:#?}"))
        })
        .collect();
    assert!(at.is_sorted(), "{needles:?} out of order in {order:#?}");
}

/// Lines set at the right edge of a page of one column stand beside nothing, so they are no
/// column: a date over a letter, and a date and a name under one, read where they stand.
#[test]
fn a_line_at_the_right_edge_reads_where_it_stands() {
    let letter = lines_at(&[
        (456, 760, "2 March 2026"),
        (63, 731, "To: all teams"),
        (63, 702, "The store is locked at six."),
        (63, 673, "The lift takes 1,200 kg."),
    ]);
    let doc = page_pdf("", A4, letter.as_bytes());
    assert_in_order(
        &reading_order(&doc),
        &["2 March 2026", "To: all teams", "The store", "The lift"],
    );

    let closing = lines_at(&[
        (63, 760, "The store is locked at six."),
        (63, 731, "Enclosed: stock list"),
        (456, 702, "2 March 2026"),
        (456, 673, "A. Keeper"),
        (63, 644, "Copy: office"),
    ]);
    let doc = page_pdf("", A4, closing.as_bytes());
    assert_in_order(
        &reading_order(&doc),
        &["The store", "Enclosed", "2 March", "A. Keeper", "Copy"],
    );
}

/// A letterhead has a part at either edge of one line; the page under it is still one column.
#[test]
fn one_line_with_a_part_at_either_edge_makes_no_columns() {
    let letter = lines_at(&[
        (63, 760, "Harbour Stores"),
        (456, 760, "No. 2026-031"),
        (63, 731, "To: all teams"),
        (456, 702, "2 March 2026"),
        (63, 673, "The store is locked at six."),
    ]);
    let doc = page_pdf("", A4, letter.as_bytes());
    assert_in_order(
        &reading_order(&doc),
        &["Harbour", "No. 2026", "To: all", "2 March", "The store"],
    );
}

/// Text side by side over a few lines is two blocks, each read whole: a sender and a receiver.
#[test]
fn two_blocks_of_lines_side_by_side_are_read_one_after_the_other() {
    let pair = lines_at(&[
        (63, 760, "Sender"),
        (63, 745, "1 Quay Road"),
        (63, 730, "Harbour"),
        (400, 753, "Receiver"),
        (400, 738, "9 Hill Street"),
        (400, 723, "Upper Town"),
    ]);
    let doc = page_pdf("", A4, pair.as_bytes());
    assert_in_order(
        &reading_order(&doc),
        &[
            "Sender",
            "1 Quay",
            "Harbour",
            "Receiver",
            "9 Hill",
            "Upper Town",
        ],
    );
}

/// A unit set at the right margin under a table that does not reach there comes after the
/// table, and before the text under both.
#[test]
fn a_unit_under_a_narrow_table_reads_between_it_and_the_text() {
    let mut content = String::new();
    for y in [760, 740, 720, 700] {
        content.push_str(&format!("63 {y} m 263 {y} l S "));
    }
    for x in [63, 163, 263] {
        content.push_str(&format!("{x} 700 m {x} 760 l S "));
    }
    let cells = [
        (68, 745, "Part"),
        (168, 745, "Count"),
        (68, 725, "Bolt"),
        (168, 725, "120"),
    ];
    content.push_str(&lines_at(&cells));
    content.push_str(&lines_at(&[
        (68, 705, "Nut"),
        (168, 705, "95"),
        (480, 676, "Unit: each"),
    ]));
    let below = "New parts go on the shelf once they are checked, and every box carries a note.";
    content.push_str(&lines_at(&[(63, 648, below)]));
    let doc = page_pdf("", A4, content.as_bytes());
    assert_in_order(
        &reading_order(&doc),
        &["[table: Part]", "Unit: each", "New parts"],
    );
}

const PARAGRAPH: [&str; 6] = [
    "The store is behind the main hall. Along the",
    "longest wall the shelves stand in four rows,",
    "called one, two, three and four from the front.",
    "There are two doors, and the wide door is only",
    "opened for a load. The narrow door is nearly",
    "always open.",
];

/// The names of parts in a picture beside a paragraph are no part of its sentences, whichever
/// side the picture is on, however many there are, and whether or not lines as wide as the page
/// stand above and below.
#[test]
fn a_label_beside_a_paragraph_does_not_cut_its_sentences() {
    let wide =
        "New parts go on the shelf once they are checked, and every box carries a note of the day.";
    for (text_x, label_x) in [(63, 420), (300, 90)] {
        for labels in [&[643][..], &[656], &[643, 613]] {
            for framed in [false, true] {
                let mut lines: Vec<(i32, i32, &str)> = (0..)
                    .step_by(15)
                    .zip(PARAGRAPH)
                    .map(|(down, text)| (text_x, 680 - down, text))
                    .collect();
                lines.extend(labels.iter().map(|&y| (label_x, y, "Narrow door")));
                if framed {
                    lines.push((63, 740, wide));
                    lines.push((63, 550, wide));
                }
                let doc = page_pdf("", A4, lines_at(&lines).as_bytes());
                let order = reading_order(&doc).join("\n");
                let words = order.split_whitespace().collect::<Vec<_>>().join(" ");
                let at =
                    format!("text at {text_x}, labels at {labels:?}, framed {framed}: {order}");
                assert!(words.contains(&PARAGRAPH.join(" ")), "{at}");
                assert_eq!(words.matches("Narrow door").count(), labels.len(), "{at}");
            }
        }
    }
}

/// Two entries of a contents page in a heading's type, each with its page number at the right,
/// are two headings; a title of two lines is one entry.
#[test]
fn contents_entries_set_as_headings_stay_apart() {
    let entry = |x: i32, y: i32, text: &str| format!("BT /F1 18 Tf {x} {y} Td ({text}) Tj ET ");
    let mut content = entry(63, 800, "Contents")
        + &entry(63, 760, "1 Introduction")
        + &entry(500, 760, "3")
        + &entry(63, 736, "2 Architecture, data and how")
        + &entry(63, 714, "the parts were tried")
        + &entry(500, 714, "4");
    for i in 0..6 {
        let y = 660 - i * 15;
        content.push_str(&lines_at(&[(
            63,
            y,
            "New parts go on the shelf once they are checked, and every box carries a note.",
        )]));
    }
    let order = reading_order(&page_pdf("", A4, content.as_bytes()));
    let of = |needle: &str| position(&order, needle);
    assert_ne!(of("Introduction"), of("Architecture"), "{order:#?}");
    assert_eq!(of("Architecture"), of("were tried"), "{order:#?}");
}

/// A ruled grid of two columns: `rows` at its left edges, ruled from `top` down.
fn ruled_pairs(xs: [i32; 3], top: i32, rows: &[[&str; 2]]) -> String {
    let bottom = top - 24 * rows.len() as i32;
    let mut content = String::new();
    for i in 0..=rows.len() as i32 {
        let y = top - 24 * i;
        content.push_str(&format!("{} {y} m {} {y} l S ", xs[0], xs[2]));
    }
    for x in xs {
        content.push_str(&format!("{x} {top} m {x} {bottom} l S "));
    }
    for (i, row) in rows.iter().enumerate() {
        let y = top - 24 * i as i32 - 16;
        for (x, text) in xs.iter().zip(row) {
            content.push_str(&format!("BT /F1 10 Tf {} {y} Td ({text}) Tj ET ", x + 6));
        }
    }
    content
}

/// The unit of a table narrower than the text stands past the table's right edge, over it -- also
/// where the table is the last thing on the page.
#[test]
fn a_unit_past_the_edge_of_the_last_table_is_read_before_it() {
    let table = ruled_pairs(
        [63, 200, 330],
        690,
        &[["Item", "Count"], ["Bolt", "12"], ["Nut", "31"]],
    );
    let content = lines_at(&[(63, 760, "Stock report"), (470, 700, "Unit: won")]) + &table;
    let doc = page_pdf("", A4, content.as_bytes());
    assert_in_order(
        &reading_order(&doc),
        &["Stock report", "Unit: won", "[table: Item]"],
    );

    let two = ruled_pairs([63, 200, 330], 740, &[["Part", "Count"], ["Belt", "3"]])
        + &ruled_pairs(
            [63, 200, 330],
            600,
            &[["Item", "Count"], ["Bolt", "12"], ["Nut", "31"]],
        );
    let content = lines_at(&[
        (63, 780, "Stock report"),
        (470, 750, "Unit: each"),
        (470, 610, "Unit: won"),
    ]) + &two;
    let doc = page_pdf("", A4, content.as_bytes());
    assert_in_order(
        &reading_order(&doc),
        &[
            "Stock report",
            "Unit: each",
            "[table: Part]",
            "Unit: won",
            "[table: Item]",
        ],
    );
}

/// A table without rules on either side of a ruled one: three tables, in their order, and each row
/// of words alone a row of its own.
#[test]
fn tables_without_rules_around_a_ruled_one_are_read_in_order() {
    let list = |top: i32, rows: [[&str; 2]; 4]| -> String {
        rows.iter()
            .enumerate()
            .map(|(i, [name, count])| {
                let y = top - 24 * i as i32;
                lines_at(&[(69, y, name), (219, y, count)])
            })
            .collect()
    };
    let first = [
        ["Item", "Count"],
        ["Bolt", "120"],
        ["Nut", "80"],
        ["Washer", "300"],
    ];
    let last = [
        ["Part", "State"],
        ["Belt", "worn"],
        ["Chain", "sound"],
        ["Hose", "split"],
    ];
    let ruled = ruled_pairs(
        [63, 213, 330],
        650,
        &[["Test", "Limit"], ["Heat", "40"], ["Damp", "60"]],
    );
    let content = list(760, first) + &ruled + &list(550, last);
    let doc = page_pdf("", A4, content.as_bytes());
    assert_eq!(
        reading_order(&doc),
        ["[table: Item]", "[table: Test]", "[table: Part]"]
    );
    let doc = parse_bytes(&doc).unwrap();
    for block in &doc.pages[0].elements {
        let Block::Table(table) = block else {
            unreachable!()
        };
        let rows = if table.rows[0].cells[0].plain_text().trim() == "Test" {
            3
        } else {
            4
        };
        assert_eq!(table.rows.len(), rows, "{table:#?}");
    }
}

/// A title over a ruled table is no row of the table without rules under that one, whichever of
/// its columns the title stands over.
#[test]
fn a_title_does_not_join_a_table_past_a_ruled_one() {
    for left in [246, 251, 256] {
        let content = lines_at(&[(left, 510, "Cost of checks")])
            + &ruled_pairs(
                [186, 360, 408],
                476,
                &[["Kind:", "Lift"], ["Cost:", "68,195"]],
            )
            + &["No", "1", "2"]
                .iter()
                .zip(["Checked on", "2031-04-02", "2032-04-02"])
                .zip(["Rate", "0.8783", "0.8466"])
                .enumerate()
                .map(|(i, ((no, day), rate))| {
                    let y = 406 - 12 * i as i32;
                    [(208, *no), (253, day), (365, rate)]
                        .map(|(x, t)| format!("BT /F1 9.7 Tf {x} {y} Td ({t}) Tj ET "))
                        .concat()
                })
                .collect::<String>();
        let doc = page_pdf("", A4, content.as_bytes());
        assert_in_order(
            &reading_order(&doc),
            &["Cost of checks", "[table: Kind:]", "[table: No]"],
        );
    }
}
