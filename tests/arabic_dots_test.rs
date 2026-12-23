//! Word draws some Arabic letters in two glyphs: a joined shape, and dots without a width, moved off the
//! baseline. The second letter of the pair is the text of the dots.

mod common;

use common::{assemble, stream_object};

/// One page that shows `content` with a font of one-byte codes, all 500 units wide but `z`, which has
/// no width; `letters` says what the codes stand for.
fn text_of(content: &str, letters: &[(char, &str)]) -> String {
    let mappings: String = letters
        .iter()
        .map(|(code, text)| {
            let hex: String = text.encode_utf16().map(|u| format!("{u:04X}")).collect();
            format!("<{:02X}> <{hex}>\n", *code as u8)
        })
        .collect();
    let cmap = format!(
        "begincmap\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n{} beginbfchar\n{mappings}endbfchar\nendcmap",
        letters.len()
    );
    let widths: Vec<&str> = (b' '..=b'z')
        .map(|c| if c == b'z' { "0" } else { "500" })
        .collect();
    let font = format!(
        "<</Type/Font/Subtype/TrueType/BaseFont/ABCDEF+Arabic/FirstChar 32/LastChar 122/Widths[{}]/ToUnicode 6 0 R>>",
        widths.join(" ")
    );
    let content = format!("BT /F1 20 Tf {content} ET");
    let pdf = assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 400]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>"
            .to_vec(),
        stream_object(&format!("<</Length {}>>", content.len()), content.as_bytes()),
        font.into_bytes(),
        stream_object(&format!("<</Length {}>>", cmap.len()), cmap.as_bytes()),
    ]);
    unpdf::parse_bytes(&pdf)
        .expect("parses")
        .plain_text()
        .trim()
        .to_string()
}

const LETTERS: [(char, &str); 6] = [
    ('a', "\u{0641}"), // feh
    ('b', "\u{0628}"), // beh
    ('c', "\u{0644}"), // lam
    ('d', "\u{064E}"), // fatha
    ('z', "\u{064A}"), // yeh, drawn as dots
    (' ', " "),
];

/// `في بل`: the dots of the yeh stand 6 points below the line.
#[test]
fn dots_drawn_apart_belong_to_the_letter_under_them() {
    let content = "1 0 0 1 72 300 Tm (cb ) Tj 1 0 0 1 108 294 Tm (z) Tj 1 0 0 1 102 300 Tm (a) Tj";
    assert_eq!(text_of(content, &LETTERS), "في بل");
}

/// Two of them on one letter keep their order.
#[test]
fn several_marks_on_one_letter() {
    let letters = [('a', "\u{0641}"), ('b', "\u{0628}"), ('z', "\u{064E}")];
    let content = "1 0 0 1 72 300 Tm (b) Tj 1 0 0 1 88 309 Tm (z) Tj 1 0 0 1 87 294 Tm (z) Tj 1 0 0 1 82 300 Tm (a) Tj";
    assert_eq!(text_of(content, &letters), "ف\u{064E}\u{064E}ب");
}

/// A glyph without a width that stands over no letter is left where it is.
#[test]
fn a_mark_over_nothing_is_not_moved() {
    let content = "1 0 0 1 72 300 Tm (c) Tj 1 0 0 1 72 200 Tm (z) Tj 1 0 0 1 102 300 Tm (a) Tj";
    let text = text_of(content, &LETTERS);
    assert!(text.ends_with('\u{064A}'), "{text:?}");
}
