//! A page number is left out by where it sits — the page's own margin, below (or above) all
//! other text — not by being a number: a chart's value or a table's row keeps its numbers.

mod common;

use common::{assemble, page_pdf, stream_object};
use unpdf::model::{Block, Page};
use unpdf::parser::{backend::RawBackend, LayoutAnalyzer};

const LETTER: &str = "/MediaBox[0 0 612 792]";

fn markdown(content: &str) -> String {
    let doc = unpdf::parse_bytes(&page_pdf("", LETTER, content.as_bytes())).expect("parses");
    unpdf::render::to_markdown(&doc, &unpdf::RenderOptions::default()).expect("renders")
}

fn parse_page(content: &str) -> Page {
    let doc = unpdf::parse_bytes(&page_pdf("", LETTER, content.as_bytes())).expect("parses");
    doc.pages.into_iter().next().unwrap()
}

const BODY: &str = "BT /F1 11 Tf 72 700 Td (A paragraph of body text on the page.) Tj ET\n\
                    BT /F1 11 Tf 72 686 Td (It goes on for a second line.) Tj ET\n";

/// A document of a page for each of `contents`.
fn pages_pdf(contents: &[String]) -> Vec<u8> {
    let font_id = 3 + 2 * contents.len();
    let kids: String = (0..contents.len())
        .map(|i| format!("{} 0 R ", 3 + 2 * i))
        .collect();
    let mut objects = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        format!("<</Type/Pages/Kids[{kids}]/Count {}>>", contents.len()).into_bytes(),
    ];
    for (i, content) in contents.iter().enumerate() {
        objects.push(
            format!(
                "<</Type/Page/Parent 2 0 R{LETTER}/Resources<</Font<</F1 {font_id} 0 R>>>>/Contents {} 0 R>>",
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
    assemble(objects)
}

/// `text` at `x`, `y`, set in `size` points.
fn at(x: u32, y: u32, size: u32, text: &str) -> String {
    format!("BT /F1 {size} Tf {x} {y} Td ({text}) Tj ET\n")
}

/// What each page says was left out: the number, and the rest of its line.
fn omitted(contents: &[String]) -> Vec<Vec<(String, String)>> {
    let document = unpdf::parse_bytes(&pages_pdf(contents)).expect("parses");
    document
        .pages
        .iter()
        .map(|p| {
            p.omitted_page_numbers
                .iter()
                .map(|n| (n.text.clone(), n.line.clone()))
                .collect()
        })
        .collect()
}

/// A folio 9% above the bottom edge — inside the page's margin, outside the 5% band.
#[test]
fn a_folio_in_the_bottom_margin_is_left_out() {
    let md = markdown(&format!("{BODY}BT /F1 11 Tf 500 72 Td (362) Tj ET"));
    assert!(md.contains("body text"), "{md}");
    assert!(!md.contains("362"), "{md}");
}

/// Each word of the folio is a run of its own, all of one number.
#[test]
fn a_folio_that_says_page_and_of_how_many_is_left_out_whole() {
    let md = markdown(&format!(
        "{BODY}BT /F1 10 Tf 1 0 0 1 480 60 Tm (Page) Tj 1 0 0 1 505.6 60 Tm (8) Tj \
         1 0 0 1 513.9 60 Tm (of) Tj 1 0 0 1 525.1 60 Tm (13) Tj ET"
    ));
    assert!(md.contains("body text"), "{md}");
    assert!(!md.contains("Page") && !md.contains("13"), "{md}");
}

/// A running title at one side and the folio at the other share a baseline.
#[test]
fn a_folio_beside_a_running_title_is_left_out() {
    let md = markdown(&format!(
        "{BODY}BT /F1 8 Tf 72 72 Td (Milken Institute School of Public Health) Tj ET\n\
         BT /F1 8 Tf 560 72 Td (6) Tj ET"
    ));
    assert!(!md.contains(" 6") && !md.contains("\n6"), "{md}");
}

/// A chart's values sit mid-page, each a line of its own: content, not page numbers.
#[test]
fn a_charts_values_mid_page_are_kept() {
    let md = markdown(&format!(
        "{BODY}BT /F1 7 Tf 100 500 Td (100) Tj ET\nBT /F1 7 Tf 100 450 Td (80) Tj ET\n\
         BT /F1 7 Tf 100 400 Td (60) Tj ET"
    ));
    for value in ["100", "80", "60"] {
        assert!(md.contains(value), "{value} kept:\n{md}");
    }
}

/// The last row of a table near the bottom has more than one number on its baseline.
#[test]
fn a_tables_last_row_near_the_bottom_is_kept() {
    let md = markdown(&format!(
        "{BODY}BT /F1 10 Tf 72 80 Td (12) Tj ET\nBT /F1 10 Tf 200 80 Td (15) Tj ET\n\
         BT /F1 10 Tf 330 80 Td (27) Tj ET"
    ));
    for value in ["12", "15", "27"] {
        assert!(md.contains(value), "{value} kept:\n{md}");
    }
}

#[test]
fn page_numbers_in_the_edge_bands_are_counted_once_without_tables() {
    let page = parse_page(&format!(
        "{BODY}BT /F1 10 Tf 500 770 Td (12) Tj ET\n\
         BT /F1 10 Tf 500 20 Td (- 12 -) Tj ET"
    ));
    assert!(!page.elements.iter().any(|b| matches!(b, Block::Table(_))));
    assert!(page.plain_text().contains("body text"));
    assert!(!page.plain_text().contains("12"));
    assert_eq!(page.omitted_page_number_chars, 6);
}

#[test]
fn an_isolated_folio_within_the_pages_margin_is_counted() {
    let page = parse_page(&format!("{BODY}BT /F1 11 Tf 500 72 Td (362) Tj ET"));
    assert!(!page.plain_text().contains("362"));
    assert_eq!(page.omitted_page_number_chars, 3);
}

#[test]
fn folios_in_both_side_margins_are_counted() {
    let page = parse_page(&format!(
        "{BODY}BT /F1 8 Tf 15 686 Td (46) Tj ET\n\
         BT /F1 8 Tf 570 686 Td (47) Tj ET"
    ));
    let text = page.plain_text();
    assert!(!text.contains("46") && !text.contains("47"), "{text}");
    assert_eq!(page.omitted_page_number_chars, 4);
}

#[test]
fn a_page_number_below_a_ruled_table_is_counted() {
    let page = parse_page(
        "2 w 70 660 m 70 700 l S 170 660 m 170 700 l S 270 660 m 270 700 l S \
         70 700 m 270 700 l S 70 680 m 270 680 l S 70 660 m 270 660 l S \
         BT /F1 12 Tf 80 690 Td (Name) Tj ET \
         BT /F1 12 Tf 180 690 Td (Age) Tj ET \
         BT /F1 12 Tf 80 670 Td (Alice) Tj ET \
         BT /F1 12 Tf 180 670 Td (30) Tj ET \
         BT /F1 10 Tf 500 20 Td (12) Tj ET",
    );
    assert!(page.elements.iter().any(|b| matches!(b, Block::Table(_))));
    let text = page.plain_text();
    assert!(text.contains("30"), "{text}");
    assert!(!text.contains("12"), "{text}");
    assert_eq!(page.omitted_page_number_chars, 2);
}

#[test]
fn a_folio_only_page_stays_empty_when_raw_fallback_runs() {
    let page = parse_page("BT /F1 10 Tf 500 20 Td (362) Tj ET");
    assert!(page.plain_text().is_empty());
    assert_eq!(page.omitted_page_number_chars, 3);
}

#[test]
fn kept_numbers_and_margin_whitespace_are_not_reported_as_omitted() {
    let page = parse_page(&format!(
        "{BODY}BT /F1 10 Tf 100 400 Td (100) Tj ET\n\
         BT /F1 10 Tf 100 20 Td (   ) Tj ET"
    ));
    assert!(page.plain_text().contains("100"));
    assert_eq!(page.omitted_page_number_chars, 0);
}

#[test]
fn decorations_count_as_characters_independent_of_encoding_or_run_boundaries() {
    for (folio, expected) in [
        ("(Page 12) Tj", 6),
        ("<d020313220d0> Tj", 4),
        ("(1) Tj (2) Tj", 2),
    ] {
        let page = parse_page(&format!("{BODY}BT /F1 10 Tf 500 20 Td {folio} ET"));
        assert_eq!(page.omitted_page_number_chars, expected, "{folio}");
        assert!(!page.plain_text().contains("12"));
    }
}

#[test]
fn extracting_the_same_page_again_replaces_its_omission_count() {
    let pdf = page_pdf(
        "",
        LETTER,
        format!("{BODY}BT /F1 10 Tf 500 20 Td (12) Tj ET").as_bytes(),
    );
    let backend = RawBackend::load_bytes(&pdf).unwrap();
    let mut analyzer = LayoutAnalyzer::new(&backend);
    for _ in 0..2 {
        analyzer.extract_page_blocks(1).unwrap();
        assert_eq!(analyzer.page_facts().omitted_page_number_chars, 2);
    }
    let mut spans = analyzer.extract_page_spans(1).unwrap();
    assert_eq!(analyzer.page_facts().omitted_page_number_chars, 0);
    for _ in 0..2 {
        analyzer.filter_spans_for_page(&mut spans, 1);
        assert_eq!(analyzer.page_facts().omitted_page_number_chars, 2);
    }
}

#[test]
fn page_json_omits_zero_defaults_missing_counts_and_preserves_nonzero_counts() {
    let page = parse_page(BODY);
    let value = serde_json::to_value(&page).unwrap();
    assert!(value.get("omitted_page_number_chars").is_none());
    let restored: Page = serde_json::from_value(value).unwrap();
    assert_eq!(restored.omitted_page_number_chars, 0);

    let page = parse_page("BT /F1 10 Tf 500 20 Td (12) Tj ET");
    let value = serde_json::to_value(&page).unwrap();
    assert_eq!(value["omitted_page_number_chars"], 2);
    let restored: Page = serde_json::from_value(value).unwrap();
    assert_eq!(restored.omitted_page_number_chars, 2);
}

#[test]
fn batch_and_streaming_keep_each_pages_omission_count() {
    let content = [
        format!("{BODY}BT /F1 10 Tf 500 20 Td (12) Tj ET"),
        BODY.to_string(),
        "BT /F1 10 Tf 500 20 Td (362) Tj ET".to_string(),
    ];
    let parser = unpdf::PdfParser::from_bytes(&pages_pdf(&content)).unwrap();
    let document = parser.parse().unwrap();
    let expected = [2, 0, 3];
    let counts: Vec<_> = document
        .pages
        .iter()
        .map(|p| p.omitted_page_number_chars)
        .collect();
    assert_eq!(counts, expected);
    let mut streamed = Vec::new();
    parser
        .for_each_page(unpdf::PageStreamOptions::default(), |event| {
            if let unpdf::ParseEvent::PageParsed(page) = event {
                streamed.push((page.number, page.omitted_page_number_chars));
            }
            std::ops::ControlFlow::Continue(())
        })
        .unwrap();
    assert_eq!(streamed, [(1, 2), (2, 0), (3, 3)]);
}

/// A number in the last row of a ruled table is the table's, however low on the page it stands.
#[test]
fn a_number_in_a_ruled_row_at_the_foot_of_the_page_is_kept() {
    let page = parse_page(&format!(
        "{BODY}0.5 w 72 62 m 372 62 l S 72 42 m 372 42 l S 72 22 m 372 22 l S \
         72 22 m 72 62 l S 172 22 m 172 62 l S 272 22 m 272 62 l S 372 22 m 372 62 l S \
         BT /F1 10 Tf 78 48 Td (Outlet) Tj ET BT /F1 10 Tf 178 48 Td (18) Tj ET \
         BT /F1 10 Tf 278 48 Td (closed) Tj ET BT /F1 10 Tf 78 28 Td (Bypass) Tj ET \
         BT /F1 10 Tf 178 28 Td (6) Tj ET BT /F1 10 Tf 278 28 Td (open) Tj ET"
    ));
    let table = page
        .elements
        .iter()
        .find_map(|b| match b {
            Block::Table(t) => Some(t.plain_text()),
            _ => None,
        })
        .expect("a table");
    assert!(table.contains("18") && table.contains('6'), "{table}");
    assert_eq!(page.omitted_page_number_chars, 0);
}

/// A frame drawn round the page has the folio in one of its cells, alone in its row.
#[test]
fn a_folio_alone_in_a_row_of_the_pages_frame_is_left_out() {
    let page = parse_page(&format!(
        "{BODY}0.5 w 40 20 532 740 re S 40 50 m 572 50 l S 300 20 m 300 50 l S \
         BT /F1 10 Tf 420 30 Td (17) Tj ET"
    ));
    assert_eq!(page.omitted_page_number_chars, 2);
}

fn left_out(text: &str, line: &str) -> Vec<(String, String)> {
    vec![(text.to_string(), line.to_string())]
}

/// The last row of a table, alone at the head of the next page: `Total` is not a running head.
#[test]
fn a_value_beside_its_label_at_the_head_of_a_page_is_kept() {
    let table = [("Part A", "704"), ("Part B", "401"), ("Part C", "334")];
    let first: String = table
        .iter()
        .zip([88, 72, 56])
        .map(|((name, n), y)| at(72, y, 11, name) + &at(520, y, 11, n))
        .collect();
    let last = at(72, 735, 11, "Total") + &at(520, 735, 11, "840");
    for after in ["", BODY] {
        let contents = [format!("{BODY}{first}"), format!("{last}{after}")];
        let document = unpdf::parse_bytes(&pages_pdf(&contents)).unwrap();
        for value in ["704", "401", "334"] {
            assert!(document.pages[0].plain_text().contains(value), "{value}");
        }
        let text = document.pages[1].plain_text();
        assert!(text.contains("Total") && text.contains("840"), "{text}");
        assert!(document
            .pages
            .iter()
            .all(|p| p.omitted_page_numbers.is_empty()));
    }
}

/// A running head with its number: beside the same words on each page a number that counts on.
#[test]
fn a_number_beside_a_running_head_is_left_out_and_listed_with_it() {
    let page = |number: u32| {
        at(72, 735, 9, "Annual report") + &at(520, 735, 9, &number.to_string()) + BODY
    };
    let contents: Vec<String> = [212, 213, 214].map(page).to_vec();
    assert_eq!(
        omitted(&contents),
        ["212", "213", "214"].map(|n| left_out(n, "Annual report"))
    );
    // The numbers of pages that do not follow one another say nothing of the kind.
    let contents: Vec<String> = [212, 340, 97].map(page).to_vec();
    assert_eq!(omitted(&contents), [vec![], vec![], vec![]]);
    // The page's place in the document does, though no other page has a number.
    let contents = [BODY.to_string(), page(2)];
    assert_eq!(omitted(&contents), [vec![], left_out("2", "Annual report")]);
}

/// The years over a table's columns count on from page to page as page numbers do.
#[test]
fn the_years_at_the_head_of_every_page_are_kept() {
    let head = at(72, 735, 9, "Item") + &at(300, 735, 9, "2023") + &at(420, 735, 9, "2024");
    let contents = vec![format!("{head}{BODY}"); 3];
    assert!(omitted(&contents).iter().all(Vec::is_empty));
}

/// A running head's number over a table's column is no row of the table.
#[test]
fn a_page_number_in_line_with_a_column_under_it_is_left_out() {
    let page = |number: u32| {
        let rows: String = [("Alpha", "41"), ("Beta", "57"), ("Gamma", "63")]
            .iter()
            .zip([718, 702, 686])
            .map(|((name, n), y)| at(72, y, 10, name) + &at(520, y, 10, n))
            .collect();
        at(72, 735, 10, "Annual report") + &at(520, 735, 10, &number.to_string()) + &rows
    };
    let contents: Vec<String> = [12, 13, 14].map(page).to_vec();
    assert_eq!(
        omitted(&contents),
        ["12", "13", "14"].map(|n| left_out(n, "Annual report"))
    );
}

/// The only line of the page as wide as its text block ends in a value: within the block, not in
/// the margin beside it.
#[test]
fn a_value_at_the_end_of_a_line_of_the_text_block_is_kept() {
    let page = parse_page(&format!(
        "{BODY}{}{}",
        at(72, 640, 11, "Total"),
        at(520, 640, 11, "1740")
    ));
    assert!(page.plain_text().contains("1740"), "{}", page.plain_text());
    assert!(page.omitted_page_numbers.is_empty());
}

/// A number alone on its line is a page number by its place, and is listed without a line.
#[test]
fn a_number_alone_on_its_line_is_listed() {
    let contents = [
        format!("{BODY}{}", at(300, 20, 10, "- 7 -")),
        format!("{BODY}{}", at(300, 20, 10, "31")),
    ];
    assert_eq!(
        omitted(&contents),
        [left_out("- 7 -", ""), left_out("31", "")]
    );
}

/// A number returned to a ruled table is not left out.
#[test]
fn a_number_in_a_ruled_row_is_not_listed() {
    let page = parse_page(&format!(
        "{BODY}0.5 w 72 42 m 372 42 l S 72 22 m 372 22 l S 72 62 m 372 62 l S \
         72 22 m 72 62 l S 222 22 m 222 62 l S 372 22 m 372 62 l S \
         BT /F1 10 Tf 78 48 Td (Outlet) Tj ET BT /F1 10 Tf 228 48 Td (open) Tj ET \
         BT /F1 10 Tf 78 28 Td (Bypass) Tj ET BT /F1 10 Tf 228 28 Td (6) Tj ET"
    ));
    assert!(page.plain_text().contains('6'));
    assert!(
        page.omitted_page_numbers.is_empty(),
        "{:?}",
        page.omitted_page_numbers
    );
}

/// On the only page of a document, the last of evenly set lines is one of them, a foot set apart
/// or in another size is not.
#[test]
fn a_value_on_the_last_of_the_pages_even_lines_is_kept() {
    let lines: String = [150, 130, 110]
        .map(|y| at(72, y, 11, "Return goods apart."))
        .concat();
    let with = |y, size| {
        let foot = at(72, y, size, "Total") + &at(520, y, size, "1740");
        parse_page(&format!("{BODY}{lines}{foot}")).plain_text()
    };
    assert!(with(90, 11).contains("1740"));
    assert!(!with(80, 11).contains("1740"));
    assert!(!with(90, 8).contains("1740"));
}

/// Two rows are not two columns: each name keeps its figure.
#[test]
fn two_rows_of_a_table_at_the_foot_of_a_page_read_across() {
    let paragraph: String = (0..6u32)
        .map(|i| at(72, 700 - i * 30, 11, "Lock the gate at six."))
        .collect();
    let md = markdown(&format!(
        "{paragraph}{}{}{}{}",
        at(72, 520, 11, "Item"),
        at(500, 520, 11, "Amount"),
        at(72, 500, 11, "Part A"),
        at(519, 500, 11, "558"),
    ));
    let words: Vec<&str> = md.split_whitespace().filter(|w| *w != "|").collect();
    let text = words.join(" ");
    assert!(text.contains("Item Amount"), "{md}");
    assert!(text.contains("Part A 558"), "{md}");
}

/// The names and figures of a table that is all a page holds stay together whatever the figures
/// do from row to row: going up one by one they are not the line numbers of a manuscript, and all
/// alike they are not the page numbers of a contents list.
#[test]
fn a_page_of_names_and_figures_reads_across() {
    for figures in [
        ["640", "641", "642"],
        ["1", "2", "3"],
        ["5", "5", "5"],
        ["640", "700", "845"],
        ["1563", "1445", "640"],
    ] {
        let rows: String = ["Part A", "Part B", "Total"]
            .iter()
            .zip(figures)
            .zip([760, 738, 716])
            .map(|((name, figure), y)| at(69, y, 11, name) + &at(319, y, 11, figure))
            .collect();
        let md = markdown(&rows);
        let words: Vec<&str> = md.split_whitespace().filter(|w| *w != "|").collect();
        let text = words.join(" ");
        for (name, figure) in ["Part A", "Part B", "Total"].iter().zip(figures) {
            assert!(text.contains(&format!("{name} {figure}")), "{md}");
        }
    }
}

/// So do they where the figure comes first, or a unit stands between the two.
#[test]
fn figures_before_the_names_or_after_a_unit_read_across() {
    let names = ["Part A", "Part B", "Total"];
    for figures in [["640", "641", "642"], ["1563", "1445", "640"]] {
        for unit in [None, Some("EA")] {
            let rows: String = names
                .iter()
                .zip(figures)
                .zip([760, 738, 716])
                .map(|((name, figure), y)| match unit {
                    None => at(69, y, 11, figure) + &at(319, y, 11, name),
                    Some(unit) => {
                        at(69, y, 11, name) + &at(250, y, 11, unit) + &at(420, y, 11, figure)
                    }
                })
                .collect();
            let md = markdown(&rows);
            let words: Vec<&str> = md.split_whitespace().filter(|w| *w != "|").collect();
            let text = words.join(" ");
            for (name, figure) in names.iter().zip(figures) {
                let row = match unit {
                    None => format!("{figure} {name}"),
                    Some(unit) => format!("{name} {unit} {figure}"),
                };
                assert!(text.contains(&row), "{md}");
            }
        }
    }
}

/// The scale of a chart level with lines of the next column does not make rows with them: the
/// column is read down.
#[test]
fn a_charts_scale_beside_a_column_of_text_is_not_a_table() {
    let lines = [
        "In the furnace the current between the rods is high",
        "and it takes about as much power as a small town to",
        "make one tonne of the product out of lime and coke.",
        "Waste had not been used in a furnace of this kind",
        "and many questions had to be answered before that.",
        "The share was raised step by step up to twelve parts.",
    ];
    let mut content = String::new();
    for (i, line) in (0u32..).zip(lines) {
        let y = 700 - 14 * i;
        content += &at(330, y, 9, line);
        if i % 2 == 0 {
            content += &at(72, y, 9, &(120 - 20 * i).to_string());
        }
    }
    let md = markdown(&content);
    let text = md.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.contains(&lines.join(" ")), "{md}");
}

/// A page number in the side margin level with a line of the text is left out of the sentence,
/// though a chart in the next column has a tick, in smaller type, at the same height.
#[test]
fn a_page_number_in_line_with_a_charts_tick_is_left_out() {
    let page = |number: u32| {
        let text: String = [
            "The growth of the region goes on as",
            "production and exports hold up in",
            "the second half of the year and the",
            "next, as the survey of firms shows.",
        ]
        .iter()
        .zip([420, 404, 388, 372])
        .map(|(line, y)| at(72, y, 11, line))
        .collect();
        let ticks: String = [("30", 420), ("20", 404), ("10", 388), ("0", 372)]
            .iter()
            .map(|(n, y)| at(330, *y, 6, n))
            .collect();
        at(20, 404, 10, &number.to_string()) + &text + &ticks
    };
    let contents: Vec<String> = [64, 65, 66].map(page).to_vec();
    let document = unpdf::parse_bytes(&pages_pdf(&contents)).unwrap();
    for (page, number) in document.pages.iter().zip(["64", "65", "66"]) {
        assert!(!page.plain_text().contains(number), "{}", page.plain_text());
        assert_eq!(page.omitted_page_numbers[0].text, number);
    }
}

/// A document printed from a web page ends each page where its text ends, with the number right
/// under it, at whatever height that is.
#[test]
fn a_number_under_text_that_ends_early_is_left_out() {
    for numbers in [["8", "9", "10"], ["F-8", "F-9", "F-10"]] {
        let contents: Vec<String> = numbers
            .iter()
            .zip([420, 610, 300])
            .map(|(number, y)| {
                let x = if number.ends_with("10") { 300 } else { 303 };
                format!("{BODY}{}", at(x, y, 9, number))
            })
            .collect();
        let left_out: Vec<Vec<(String, String)>> = numbers
            .iter()
            .map(|n| vec![(n.to_string(), String::new())])
            .collect();
        assert_eq!(omitted(&contents), left_out);
    }
}

/// A figure on a page's last line is a value unless the pages near it end with the numbers before
/// and after it, at the same place.
#[test]
fn a_figure_on_the_last_line_is_kept() {
    let page = |(number, x): (&str, u32)| format!("{BODY}{}", at(x, 420, 9, number));
    for ends in [
        [("8", 303), ("15", 303), ("10", 303)],
        [("8", 303), ("9", 400), ("10", 500)],
    ] {
        let contents: Vec<String> = ends.into_iter().map(page).collect();
        assert!(omitted(&contents).iter().all(Vec::is_empty), "{ends:?}");
    }
    let two = [("8", 303), ("9", 303)].map(page);
    assert!(omitted(&two).iter().all(Vec::is_empty));
}

/// The only page of a document does not tell a total from a page number. Set as a line of the body
/// it is a value; else it is kept where the caller asks for what no other page confirms.
#[test]
fn a_total_on_the_only_page_is_kept_where_it_is_set_as_the_body_is_or_asked_for() {
    let body: String = (0..30)
        .map(|n| {
            at(
                72,
                720 - n * 20,
                11,
                "Return the goods apart from the rest, and keep the slip of paper.",
            )
        })
        .collect();
    let read = |foot: &str, keep: bool| {
        let pdf = page_pdf("", LETTER, format!("{body}{foot}").as_bytes());
        let options = unpdf::ParseOptions::new().with_unconfirmed_page_numbers(keep);
        let doc = unpdf::parse_bytes_with_options(&pdf, options).expect("parses");
        let page = &doc.pages[0];
        assert_eq!(
            page.plain_text().contains("1740"),
            page.omitted_page_numbers.is_empty()
        );
        page.plain_text().contains("1740")
    };
    let row = |y, size| at(72, y, size, "Total") + &at(300, y, size, "1740");
    // A paragraph's distance under the last line, not a line's.
    assert!(read(&row(115, 11), false));
    // Small, or far down: a running foot by the look of it.
    for foot in [row(115, 8), row(30, 11)] {
        assert!(!read(&foot, false));
        assert!(read(&foot, true));
    }
    // Further out than the lines of the body reach, as in the side margin.
    let outside = at(72, 115, 11, "Total") + &at(560, 115, 11, "1740");
    assert!(!read(&outside, false));
    assert!(read(&outside, true));
    // A number that stands alone says nothing else than a page number would.
    assert!(!read(&at(300, 30, 11, "1740"), true));
}

/// The value of a page's last line may be the page's place in the document. Where numbers that no
/// other page confirms are kept, only the numbers of the pages near it make it a page number.
#[test]
fn a_value_equal_to_the_place_of_its_page_is_kept() {
    let sum = at(72, 60, 11, "Total") + &at(500, 60, 11, "2");
    let numbered = |n: u32| at(72, 60, 11, "Annual Report") + &at(500, 60, 11, &n.to_string());
    let left_out = |contents: &[String]| {
        let options = unpdf::ParseOptions::new().with_unconfirmed_page_numbers(true);
        let doc = unpdf::parse_bytes_with_options(&pages_pdf(contents), options).expect("parses");
        let pages = doc.pages.iter();
        pages
            .map(|p| p.omitted_page_numbers.len())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        left_out(&[BODY.to_string(), format!("{BODY}{sum}")]),
        [0, 0]
    );
    let pages: Vec<String> = (1..=3).map(|n| format!("{BODY}{}", numbered(n))).collect();
    assert_eq!(left_out(&pages), [1, 1, 1]);
}
