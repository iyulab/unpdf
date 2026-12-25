//! The text a viewer shows in annotations -- filled form fields, text boxes, stamps -- is text of
//! the page, read where it stands (ISO 32000-2 §12.5.5).

mod common;

use common::assemble;
use unpdf::model::{FieldType, FieldValue, FormField};

/// A page showing `content`, with the annotations `annotations` and the form fields `fields`.
/// Objects from 6 on are `extra`; each annotation's appearance is among them.
fn page(content: &str, annotations: &str, fields: &str, extra: &[String]) -> Vec<u8> {
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [{fields}] >> >>"),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> /Annots [{annotations}] >>"
        ),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    objects.extend(extra.iter().cloned());
    let objects = objects.into_iter().map(String::into_bytes).collect();
    assemble(objects)
}

fn appearance(content: &str) -> String {
    format!(
        "<< /Type /XObject /Subtype /Form /BBox [0 0 200 20] \
         /Resources << /Font << /Helv 5 0 R >> >> /Length {} >>\nstream\n{content}\nendstream",
        content.len()
    )
}

fn shows(text: &str) -> String {
    appearance(&format!("/Tx BMC BT /Helv 11 Tf 2 5 Td ({text}) Tj ET EMC"))
}

const LABEL: &str = "BT /F1 11 Tf 60 705 Td (Name:) Tj ET BT /F1 11 Tf 60 600 Td (Below it.) Tj ET";

fn text_of(pdf: &[u8]) -> String {
    unpdf::parse_bytes(pdf).unwrap().plain_text()
}

#[test]
fn the_value_shown_in_a_form_field_reads_beside_its_label() {
    let field = "<< /Type /Annot /Subtype /Widget /FT /Tx /T (n) /V (Hong Gildong) \
                 /Rect [100 700 300 720] /AP << /N 7 0 R >> >>";
    let pdf = page(
        LABEL,
        "6 0 R",
        "6 0 R",
        &[field.into(), shows("Hong Gildong")],
    );
    let text = text_of(&pdf);
    assert!(text.contains("Name: Hong Gildong"), "{text:?}");
    assert!(
        text.find("Gildong") < text.find("Below"),
        "read where it stands: {text:?}"
    );
}

#[test]
fn a_text_box_is_read_and_a_hidden_one_is_not() {
    let text_box = |flags: u32| {
        format!(
            "<< /Type /Annot /Subtype /FreeText /F {flags} /Contents (Approved) \
             /Rect [100 650 300 670] /AP << /N 7 0 R >> >>"
        )
    };
    let shown = page(LABEL, "6 0 R", "", &[text_box(4), shows("Approved")]);
    assert!(text_of(&shown).contains("Approved"));
    let hidden = page(LABEL, "6 0 R", "", &[text_box(2), shows("Approved")]);
    assert!(!text_of(&hidden).contains("Approved"));
}

/// What the page's content leaves behind -- a matrix, saved states, a text object, marked
/// content -- does not reach the annotations.
#[test]
fn an_annotation_starts_from_the_state_the_page_begins_with() {
    let text_box = "<< /Type /Annot /Subtype /FreeText /Rect [100 700 300 720] \
                    /AP << /N 7 0 R >> >>";
    for content in [
        format!("{LABEL} q 9 0 0 9 700 900 cm"),
        format!("Q Q {LABEL} 9 0 0 9 700 900 cm"),
        format!("{LABEL} 0 0 5 5 re W n /Artifact BMC BT /F1 40 Tf 3 Tr"),
    ] {
        let pdf = page(&content, "6 0 R", "", &[text_box.into(), shows("Approved")]);
        let doc = unpdf::parse_bytes(&pdf).unwrap();
        let text = doc.plain_text();
        assert!(text.contains("Name: Approved"), "{content}: {text:?}");
        assert!(doc.pages[0].unseen_text.is_empty(), "{content}");
    }
}

/// A page that is a picture stays one when something is stamped on it, and boxes drawn by
/// annotations are no table of the page's.
#[test]
fn an_annotation_does_not_change_what_kind_of_page_it_is() {
    let stamp = "<< /Type /Annot /Subtype /Stamp /Rect [100 700 300 720] /AP << /N 7 0 R >> >>";
    let pdf = page("", "6 0 R", "", &[stamp.into(), shows("RECEIVED")]);
    let doc = unpdf::parse_bytes(&pdf).unwrap();
    assert!(doc.plain_text().contains("RECEIVED"));
    assert_eq!(doc.pages[0].text_op_count, 0);
}

/// `/FT`, `/Ff`, `/V` and `/DV` of a field hold for what is under it, and kids without a name are
/// the places one field is shown at (ISO 32000-2 §12.7.4.2).
#[test]
fn a_field_apart_from_its_widgets_has_its_value_once() {
    let widget = "<< /Type /Annot /Subtype /Widget /Parent 6 0 R /Rect [0 0 9 9] >>";
    let extra = [
        "<< /FT /Tx /T (n) /V (Hong) /DV (Kim) /Kids [7 0 R 8 0 R] >>",
        widget,
        widget,
        "<< /T (group) /FT /Ch /Ff 131072 /V (Red) /Kids [10 0 R 9 0 R 11 0 R] >>",
        "<< /T (color) /Parent 9 0 R >>",
        "<< /T (other) /Parent 9 0 R /V (Blue) >>",
    ]
    .map(String::from);
    let doc = unpdf::parse_bytes(&page(LABEL, "7 0 R 8 0 R", "6 0 R 9 0 R", &extra)).unwrap();
    let read: Vec<(&str, &FieldType, String)> = doc
        .form_fields
        .iter()
        .map(|f: &FormField| (f.name.as_str(), &f.field_type, f.display_value()))
        .collect();
    assert_eq!(
        read,
        [
            ("n", &FieldType::Text, "Hong".to_string()),
            ("group.color", &FieldType::Dropdown, "Red".to_string()),
            ("group.other", &FieldType::Dropdown, "Blue".to_string()),
        ]
    );
    assert!(matches!(&doc.form_fields[0].default_value, Some(FieldValue::Text(t)) if t == "Kim"));
}

/// Each field of a damaged tree leading to the next one twice would be read 2^40 times.
#[test]
fn a_field_reached_many_ways_is_read_once() {
    let extra: Vec<String> = (0..40)
        .map(|i| {
            let next = 7 + i;
            format!("<< /T (f{i}) /FT /Tx /V (x) /Kids [{next} 0 R {next} 0 R] >>")
        })
        .chain(["<< /T (last) >>".to_string()])
        .collect();
    let doc = unpdf::parse_bytes(&page(LABEL, "", "6 0 R", &extra)).unwrap();
    assert_eq!(doc.form_fields.len(), 1);
}

/// The heading level of each paragraph of `pdf`, with its text.
fn headings(pdf: &[u8]) -> Vec<(String, Option<u8>)> {
    let doc = unpdf::parse_bytes(pdf).unwrap();
    let blocks = doc.pages.iter().flat_map(|page| &page.elements);
    blocks
        .filter_map(|block| match block {
            unpdf::model::Block::Paragraph(p) => Some((p.plain_text(), p.heading_level())),
            _ => None,
        })
        .collect()
}

#[test]
fn what_is_filled_in_or_stamped_on_a_page_is_no_heading() {
    let place = |kind: &str, y: u32, form: u32| {
        format!(
            "<< /Type /Annot /Subtype /{kind} /Rect [60 {y} 260 {}] /AP << /N {form} 0 R >> >>",
            y + 20
        )
    };
    let set = |text: &str, font: &str, size: u32| {
        appearance(&format!("BT /{font} {size} Tf 2 5 Td ({text}) Tj ET"))
            .replace("5 0 R >>", "5 0 R /Bold 12 0 R >>")
    };
    let content = "BT /F1 20 Tf 60 780 Td (Application form) Tj ET \
                   BT /F1 11 Tf 60 750 Td (Fill in every field of this form for the office.) Tj ET \
                   BT /F1 11 Tf 60 500 Td (Signed at the permit office on the day of issue.) Tj ET";
    let pdf = page(
        content,
        "6 0 R 7 0 R 8 0 R",
        "",
        &[
            place("Widget", 700, 9),
            place("FreeText", 640, 10),
            place("Stamp", 580, 11),
            set("Hong Gildong", "Helv", 16),
            set("Team B", "Helv", 24),
            set("APPROVED", "Bold", 11),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".into(),
        ],
    );
    let found = headings(&pdf);
    for text in ["Hong Gildong", "Team B", "APPROVED"] {
        let level = found
            .iter()
            .find(|(t, _)| t == text)
            .map(|(_, level)| *level);
        assert_eq!(level, Some(None), "{text}: {found:?}");
    }
    // The page's own title is one, at the level it has without them.
    assert_eq!(found[0], ("Application form".to_string(), Some(1)));
}

#[test]
fn a_large_value_does_not_make_a_heading_of_its_label() {
    let field = "<< /Type /Annot /Subtype /Widget /FT /Tx /T (n) /V (x) \
                 /Rect [100 700 300 720] /AP << /N 7 0 R >> >>";
    let value = appearance("BT /Helv 18 Tf 2 5 Td (Hong Gildong) Tj ET");
    let found = headings(&page(LABEL, "6 0 R", "6 0 R", &[field.into(), value]));
    assert!(found.iter().any(|(t, _)| t.contains("Hong")), "{found:?}");
    assert!(found.iter().all(|(_, level)| level.is_none()), "{found:?}");
}
