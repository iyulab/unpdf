//! A glyph that stands for several right-to-left letters gives them in reading order, while the
//! glyphs of the line stand in visual order.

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

/// Word sets `على الإنسان` with one glyph for `لى` and one for `لإ`.
#[test]
fn the_letters_of_an_arabic_ligature_keep_their_order() {
    let letters = [
        ('a', "\u{0639}"),         // ain
        ('b', "\u{0644}\u{0649}"), // lam, alef maksura
        ('c', "\u{0627}"),         // alef
        ('d', "\u{0644}\u{0625}"), // lam, alef with hamza below
        ('e', "\u{0646}"),         // noon
        (' ', " "),
    ];
    assert_eq!(text_of("72 300 Td (edc ba) Tj", &letters), "على الإن");
}

/// Hebrew letters mapped together with their points.
#[test]
fn hebrew_points_stay_behind_their_letter() {
    let letters = [('a', "\u{05E9}\u{05C1}"), ('b', "\u{05DC}")];
    assert_eq!(
        text_of("72 300 Td (ba) Tj", &letters),
        "\u{05E9}\u{05C1}\u{05DC}"
    );
}

/// Left-to-right ligatures are as before.
#[test]
fn a_latin_ligature_is_not_reversed() {
    let letters = [('a', "ffi"), ('b', "ce"), ('o', "o")];
    assert_eq!(text_of("72 300 Td (oab) Tj", &letters), "office");
}
