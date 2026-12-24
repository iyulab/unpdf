//! Arabic and Persian share the shapes of some letters, and a producer that names a glyph by its shape
//! can name the wrong language's letter.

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

/// Chrome names the glyph of an initial yeh U+FBFE (Farsi yeh) and that of a medial heh U+FBAD
/// (heh doachashmee) in Arabic text, too: the font draws both languages' letters with it.
#[test]
fn shared_forms_are_arabic_letters_in_an_arabic_font() {
    let letters = [
        ('a', "\u{FBFE}"), // yeh, initial
        ('b', "\u{FBAD}"), // heh, medial
        ('c', "\u{FEE2}"), // meem, final
        ('d', "\u{FE93}"), // teh marbuta, which Persian does not write
        ('e', "\u{06BE}"), // heh
        (' ', " "),
    ];
    assert_eq!(text_of("72 300 Td (de cba) Tj", &letters), "يهم هة");
}

/// The same forms beside a letter that Arabic does not have, or with nothing that says Arabic.
#[test]
fn shared_forms_stay_as_named_otherwise() {
    let persian = [('a', "\u{FBFE}"), ('b', "\u{FB56}"), ('c', "\u{FE93}")];
    assert_eq!(text_of("72 300 Td (cba) Tj", &persian), "یپة");
    let unsaid = [('a', "\u{FBFE}"), ('b', "\u{FEE2}")];
    assert_eq!(text_of("72 300 Td (ba) Tj", &unsaid), "یم");
}

/// Persian writes the heh of Arabic and a yeh of its own.
#[test]
fn a_persian_font_has_the_common_heh_and_its_own_yeh() {
    let letters = [
        ('a', "\u{06BE}"), // heh, as Chrome names its initial form
        ('b', "\u{FEE2}"), // meem, final
        ('c', "\u{FB92}"), // gaf
        ('d', "\u{FBFE}"), // yeh, initial
        (' ', " "),
    ];
    assert_eq!(text_of("72 300 Td (cd ba) Tj", &letters), "هم یگ");
}

/// Urdu has a letter for each of the two hehs.
#[test]
fn an_urdu_font_keeps_its_heh_doachashmee() {
    let letters = [
        ('a', "\u{06A9}"), // keheh
        ('b', "\u{06BE}"), // heh doachashmee
        ('c', "\u{06C1}"), // heh goal
    ];
    assert_eq!(text_of("72 300 Td (cba) Tj", &letters), "کھہ");
}
