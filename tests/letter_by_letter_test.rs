//! A page printed from a browser may draw every letter by itself. What stands on a line is then
//! no word and no figure, and the line has to be read as it looks.

mod common;

use common::{assemble, stream_object};

/// The Markdown of a page of `content`, in a face whose every character is half an em wide.
fn markdown(content: &str) -> String {
    let widths = ["500"; 95].join(" ");
    let pdf = assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>"
            .to_vec(),
        stream_object(&format!("<</Length {}>>", content.len()), content.as_bytes()),
        format!("<</Type/Font/Subtype/Type1/BaseFont/Helvetica/FirstChar 32/LastChar 126/Widths[{widths}]>>")
            .into_bytes(),
    ]);
    let doc = unpdf::parse_bytes(&pdf).expect("parses");
    unpdf::render::to_markdown(&doc, &unpdf::RenderOptions::default()).expect("renders")
}

fn at(x: u32, y: u32, size: u32, text: &str) -> String {
    format!("BT /F1 {size} Tf {x} {y} Td ({text}) Tj ET\n")
}

fn letters_at(x: u32, y: u32, size: u32, text: &str) -> String {
    let letters: String = text.chars().map(|c| format!("({c}) Tj ")).collect();
    format!("BT /F1 {size} Tf {x} {y} Td {letters}ET\n")
}

#[test]
fn names_and_their_figures_read_across() {
    for (names, figures, x) in [
        (
            ["Cost of sales of the parts", "Rent", "Total"],
            ["640", "641", "642"],
            319,
        ),
        // A contents list.
        (["Introduction", "Method", "Results"], ["1", "4", "9"], 480),
    ] {
        let rows: String = names
            .iter()
            .zip(figures)
            .zip([760, 738, 716])
            .map(|((name, figure), y)| letters_at(69, y, 11, name) + &letters_at(x, y, 11, figure))
            .collect();
        let md = markdown(&rows);
        for (name, figure) in names.iter().zip(figures) {
            assert!(md.contains(&format!("{name} {figure}")), "{md}");
        }
    }
}

/// The number of a note is level with the last line of a note in the column before, which is far
/// from it as the title of a contents entry is; what it numbers is right after it.
#[test]
fn the_numbers_of_notes_in_the_next_column_are_no_page_numbers() {
    let body: String = (0..28)
        .flat_map(|i| [57, 330].map(|x| (x, 700 - 13 * i)))
        .map(|(x, y)| at(x, y, 10, "The coffee was brought here by the merchants and"))
        .collect();
    let notes = [
        at(57, 300, 9, "26"),
        at(
            80,
            300,
            9,
            "The first of the notes, which is told here at some",
        ),
        at(80, 288, 9, "length and ends early, 18 to 19."),
        at(57, 276, 9, "27"),
        at(80, 276, 9, "Another note, 1 to 440."),
        at(330, 288, 9, "32"),
        at(353, 288, 9, "A short note, 792."),
        at(330, 276, 9, "33"),
        at(
            353,
            276,
            9,
            "A long note, which is told here at some length and",
        ),
        at(353, 264, 9, "goes on to a second line."),
    ]
    .concat();
    let md = markdown(&(body + &notes));
    for note in [
        "\n27 Another note, 1 to 440.\n",
        "\n32 A short note, 792.\n",
        "\n33 A long note, which is told here at some length and goes on",
    ] {
        assert!(md.contains(note), "{md}");
    }
}

/// The numbers of a listing's lines stand as far from the text of the column before as the page
/// numbers of a contents list do from its titles, and from a line set further in too.
#[test]
fn the_line_numbers_of_a_listing_in_the_next_column_are_no_page_numbers() {
    let full = "The text of this column runs on from line to line and";
    let left: String = (0..30)
        .map(|i| {
            let text = if i == 2 { "ends here." } else { full };
            at(54, 700 - 10 * i, 9, text)
        })
        .collect();
    let listing: String = [
        (317, "for each item {"),
        (336, "if done"),
        (345, "continue;"),
        (336, "for each part"),
        (345, "mark it;"),
        (326, "}"),
    ]
    .into_iter()
    .zip(1..)
    .map(|((x, code), n)| {
        let y = 701 - 10 * (n - 1);
        if n == 1 {
            at(317, y, 9, &format!("1 {code}"))
        } else {
            at(317, y, 9, &n.to_string()) + &at(x, y, 9, code)
        }
    })
    .collect();
    let right: String = (8..30).map(|i| at(317, 701 - 10 * i, 9, full)).collect();
    let md = markdown(&(left + &listing + &right));
    let one_line = md.replace('\n', " ");
    assert!(
        one_line.contains(&format!("{full} {full} ends here.")),
        "{md}"
    );
}
