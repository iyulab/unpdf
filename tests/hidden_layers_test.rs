//! Layers (optional content, ISO 32000-1 §8.11): what a document leaves off is not on the page a
//! viewer shows, so it is not in the text -- counted, and read when asked for.

use unpdf::model::Page;
use unpdf::{parse_bytes, ParseOptions, PdfParser};

/// Objects 1-5 are the catalog, the page tree, the page, its content and a font; 6 and 7 are the
/// groups `Off` and `On`; `more` follows from 8.
struct Doc<'a> {
    /// The default configuration's entries.
    config: &'a str,
    /// Entries of group 6.
    group: &'a str,
    properties: &'a str,
    xobjects: &'a str,
    page: &'a str,
    content: &'a str,
    more: &'a [(&'a str, Option<&'a str>)],
}

impl Default for Doc<'_> {
    fn default() -> Self {
        Self {
            config: "/OFF[6 0 R]",
            group: "",
            properties: "/L 6 0 R",
            xobjects: "",
            page: "",
            content: LAYERED,
            more: &[],
        }
    }
}

const LAYERED: &str = "BT /F1 12 Tf 72 700 Td (Shown text.) Tj ET \
     /OC /L BDC BT /F1 12 Tf 72 650 Td (Layer text.) Tj ET EMC \
     BT /F1 12 Tf 72 600 Td (After it.) Tj ET";

impl Doc<'_> {
    fn bytes(&self) -> Vec<u8> {
        let stream = |dict: &str, data: &str| {
            format!(
                "<<{dict}/Length {}>>\nstream\n{data}\nendstream",
                data.len()
            )
        };
        let mut objects = vec![
            format!(
                "<</Type/Catalog/Pages 2 0 R/OCProperties<</OCGs[6 0 R 7 0 R]/D<<{}>>>>>>",
                self.config
            ),
            "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
            format!(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R{}\
                 /Resources<</Font<</F1 5 0 R>>/Properties<<{}>>/XObject<<{}>>>>>>",
                self.page, self.properties, self.xobjects
            ),
            stream("", self.content),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into(),
            format!("<</Type/OCG/Name(Off){}>>", self.group),
            "<</Type/OCG/Name(On)>>".into(),
        ];
        for (dict, data) in self.more {
            objects.push(match data {
                Some(data) => stream(dict, data),
                None => format!("<<{dict}>>"),
            });
        }
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{object}\nendobj\n", i + 1).bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
        for offset in offsets {
            out.extend(format!("{offset:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .bytes(),
        );
        out
    }

    fn page(&self) -> Page {
        parse_bytes(&self.bytes()).unwrap().pages.remove(0)
    }

    fn page_with_hidden_layers(&self) -> Page {
        PdfParser::from_bytes_with_options(
            &self.bytes(),
            ParseOptions::new().with_hidden_layers(true),
        )
        .unwrap()
        .parse()
        .unwrap()
        .pages
        .remove(0)
    }

    #[track_caller]
    fn assert_layer(&self, shown: bool) {
        let page = self.page();
        let text = page.plain_text();
        assert_eq!(text.contains("Layer text."), shown, "{text:?}");
        assert_eq!(page.hidden_layer_text_chars, if shown { 0 } else { 10 });
    }
}

#[test]
fn text_of_a_layer_that_is_off_is_left_out_and_counted() {
    let doc = Doc::default();
    let page = doc.page();
    let text = page.plain_text();
    assert!(text.contains("Shown text.") && text.contains("After it."));
    assert!(!text.contains("Layer text."), "{text:?}");
    assert_eq!(page.hidden_layer_text_chars, 10);
    assert_eq!(page.painted_text_chars, 18);
    assert_eq!(page.text_op_count, 2);

    let all = doc.page_with_hidden_layers();
    assert!(all.plain_text().contains("Layer text."));
    assert_eq!(all.hidden_layer_text_chars, 0);
}

#[test]
fn the_default_configuration_settles_which_layers_are_off() {
    for (config, group, shown) in [
        ("", "", true),
        ("/ON[6 0 R]", "", true),
        ("/OFF[7 0 R]", "", true),
        ("/BaseState/OFF", "", false),
        ("/BaseState/OFF/ON[6 0 R]", "", true),
        ("/BaseState/OFF/ON[7 0 R]", "", false),
        // Meant for its author, not for viewing.
        ("/OFF[6 0 R]", "/Intent/Design", true),
        ("/OFF[6 0 R]", "/Intent[/Design/View]", false),
        // What the group's usage says about viewing.
        ("", "/Usage<</View<</ViewState/OFF>>>>", false),
        ("", "/Usage<</Print<</PrintState/OFF>>>>", true),
        ("/OFF[6 0 R]", "/Usage<</View<</ViewState/ON>>>>", false),
        (
            "/OFF[6 0 R]/AS[<</Event/View/Category[/View]/OCGs[6 0 R]>>]",
            "/Usage<</View<</ViewState/ON>>>>",
            true,
        ),
        (
            "/OFF[6 0 R]/AS[<</Event/Print/Category[/View]/OCGs[6 0 R]>>]",
            "/Usage<</View<</ViewState/ON>>>>",
            false,
        ),
    ] {
        println!("config {config:?}, group {group:?}");
        Doc {
            config,
            group,
            ..Doc::default()
        }
        .assert_layer(shown);
    }
}

#[test]
fn a_membership_dictionary_combines_its_groups() {
    // Group 6 is off, group 7 on.
    for (membership, shown) in [
        ("/OCGs 6 0 R", false),
        ("/OCGs[6 0 R 7 0 R]", true),
        ("/OCGs[6 0 R 7 0 R]/P/AllOn", false),
        ("/OCGs[6 0 R 7 0 R]/P/AnyOff", true),
        ("/OCGs[6 0 R 7 0 R]/P/AllOff", false),
        ("/OCGs[7 0 R]/P/AnyOff", false),
        ("/OCGs[]", true),
        ("/OCGs[null 6 0 R]", false),
        ("/VE[/Not 6 0 R]/OCGs 6 0 R", true),
        ("/VE[/And 7 0 R[/Not 6 0 R]]", true),
        ("/VE[/Or 6 0 R[/Not 7 0 R]]", false),
        // Not an expression: the groups decide.
        ("/VE[/Xor 7 0 R]/OCGs 6 0 R", false),
    ] {
        println!("{membership}");
        Doc {
            properties: "/L 8 0 R",
            more: &[(&format!("/Type/OCMD{membership}"), None)],
            ..Doc::default()
        }
        .assert_layer(shown);
    }
}

#[test]
fn a_visibility_expression_that_multiplies_is_cut_short() {
    let mut doc = Doc {
        properties: "/L 8 0 R",
        ..Doc::default()
    }
    .bytes();
    // Objects 9-20 are arrays that each name the next one 40 times: 40^12 operands.
    let nested: String = (0..12)
        .map(|i| {
            format!(
                "{} 0 obj\n[/Or{}]\nendobj\n",
                9 + i,
                format!(" {} 0 R", 10 + i).repeat(40)
            )
        })
        .collect();
    let first = format!(
        "8 0 obj\n<</Type/OCMD/OCGs 6 0 R/VE[/Or{}]>>\nendobj\n",
        " 9 0 R".repeat(40)
    );
    // The objects go in place of the cross-reference table, which is rebuilt.
    let cut = doc.windows(7).position(|w| w == b"\nxref\n0").unwrap() + 1;
    doc.truncate(cut);
    doc.extend(first.bytes());
    doc.extend(nested.bytes());
    doc.extend(b"trailer\n<</Root 1 0 R>>\n%%EOF\n");
    let page = parse_bytes(&doc).unwrap().pages.remove(0);
    // Undecided, so the groups decide.
    assert_eq!(page.hidden_layer_text_chars, 10);
}

#[test]
fn nested_marked_content_stays_hidden_until_its_layer_ends() {
    let page = Doc {
        content: "/OC /L BDC /Span <</ActualText(x)>> BDC BT /F1 12 Tf 72 700 Td (One) Tj ET EMC \
                  BT /F1 12 Tf 72 650 Td (Two) Tj ET EMC BT /F1 12 Tf 72 600 Td (Three) Tj ET \
                  EMC BT /F1 12 Tf 72 550 Td (Four) Tj ET",
        ..Doc::default()
    }
    .page();
    assert_eq!(page.hidden_layer_text_chars, 6);
    let text = page.plain_text();
    assert!(text.contains("Three") && text.contains("Four"), "{text:?}");
    assert!(!text.contains("One") && !text.contains("Two"), "{text:?}");
}

#[test]
fn hidden_text_still_moves_the_text_position_and_sets_the_state() {
    let page = Doc {
        content: "BT /F1 12 Tf 72 700 Td (Before) Tj /OC /L BDC /F1 20 Tf (hidden) Tj EMC \
                  (after) Tj ET",
        ..Doc::default()
    }
    .page();
    assert_eq!(page.hidden_layer_text_chars, 6);
    let text = page.plain_text();
    assert!(text.contains("Before") && text.contains("after"));
    assert!(!text.contains("Beforeafter"), "{text:?}");
}

#[test]
fn a_form_is_hidden_by_its_own_entry_and_by_the_content_that_paints_it() {
    const FORM: &str = "/Type/XObject/Subtype/Form/BBox[0 0 595 842]\
                        /Resources<</Font<</F1 5 0 R>>>>";
    const TEXT: &str = "BT /F1 12 Tf 72 650 Td (Layer text.) Tj ET";
    let own = format!("{FORM}/OC 6 0 R");
    Doc {
        content: "BT /F1 12 Tf 72 700 Td (Shown text.) Tj ET /X Do",
        xobjects: "/X 8 0 R",
        more: &[(&own, Some(TEXT))],
        ..Doc::default()
    }
    .assert_layer(false);
    Doc {
        content: "BT /F1 12 Tf 72 700 Td (Shown text.) Tj ET /OC /L BDC /X Do EMC",
        xobjects: "/X 8 0 R",
        more: &[(FORM, Some(TEXT))],
        ..Doc::default()
    }
    .assert_layer(false);
    // The form's own `Properties` name its layers.
    let named = format!(
        "{}/Properties<</M 6 0 R>>>>",
        FORM.strip_suffix(">>").unwrap()
    );
    Doc {
        content: "BT /F1 12 Tf 72 700 Td (Shown text.) Tj ET /X Do",
        xobjects: "/X 8 0 R",
        more: &[(&named, Some(&format!("/OC /M BDC {TEXT} EMC")))],
        ..Doc::default()
    }
    .assert_layer(false);
}

#[test]
fn a_layer_a_form_leaves_open_ends_with_the_form() {
    Doc {
        content: "/X Do BT /F1 12 Tf 72 650 Td (Layer text.) Tj ET",
        xobjects: "/X 8 0 R",
        more: &[(
            "/Type/XObject/Subtype/Form/BBox[0 0 595 842]",
            Some("/OC /L BDC"),
        )],
        ..Doc::default()
    }
    .assert_layer(true);
}

#[test]
fn images_and_rules_of_a_layer_that_is_off_are_left_out() {
    const IMAGE: &str = "/Type/XObject/Subtype/Image/Width 1/Height 1/BitsPerComponent 8\
                         /ColorSpace/DeviceGray";
    let grid = "72 500 m 372 500 l S 72 450 m 372 450 l S 72 400 m 372 400 l S \
                72 400 m 72 500 l S 222 400 m 222 500 l S 372 400 m 372 500 l S";
    let content = format!("/OC /L BDC q 400 0 0 400 0 0 cm /I Do Q {grid} 0 0 300 300 re f EMC");
    let doc = Doc {
        content: &content,
        xobjects: "/I 8 0 R",
        more: &[(IMAGE, Some("\0"))],
        ..Doc::default()
    };
    let page = doc.page();
    assert_eq!((page.image_op_count, page.fill_op_count), (0, 0));
    assert_eq!((page.image_coverage, page.ruled_grids), (0.0, 0));
    let all = doc.page_with_hidden_layers();
    assert_eq!((all.image_op_count, all.fill_op_count), (1, 1));
    assert_eq!(all.ruled_grids, 1);

    let own = format!("{IMAGE}/OC 6 0 R");
    let page = Doc {
        content: "q 400 0 0 400 0 0 cm /I Do Q",
        xobjects: "/I 8 0 R",
        more: &[(&own, Some("\0"))],
        ..Doc::default()
    }
    .page();
    assert_eq!(page.image_op_count, 0);
}

#[cfg(feature = "raster")]
mod rendered {
    use super::*;
    use unpdf::parser::raster::RasterOptions;

    fn has_ink(doc: &Doc<'_>, include: bool) -> bool {
        let parser = PdfParser::from_bytes_with_options(
            &doc.bytes(),
            ParseOptions::new().with_hidden_layers(include),
        )
        .unwrap();
        let page = parser.render_page(1, &RasterOptions::default()).unwrap();
        page.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] < 128)
    }

    #[test]
    fn a_layer_that_is_off_paints_nothing_and_a_clip_in_it_still_clips() {
        for content in [
            "/OC /L BDC 72 600 200 100 re f EMC",
            "/OC /L BDC BT /F1 40 Tf 72 600 Td (Text) Tj ET EMC",
            "/OC /L BDC q 200 0 0 200 72 500 cm BI /W 1/H 1/BPC 8/CS/G ID \0 EI Q EMC",
            "/OC /L BDC 0 0 10 10 re W f EMC 72 600 200 100 re f",
        ] {
            let doc = Doc {
                content,
                ..Doc::default()
            };
            assert!(!has_ink(&doc, false), "{content}");
        }
        let shown = Doc {
            content: "/OC /L BDC 72 600 200 100 re f EMC",
            ..Doc::default()
        };
        assert!(has_ink(&shown, true));
    }

    #[test]
    fn an_annotation_of_a_layer_that_is_off_is_not_painted() {
        const APPEARANCE: &str = "/Type/XObject/Subtype/Form/BBox[0 0 100 100]";
        let hidden = format!("{APPEARANCE}/OC 6 0 R");
        for (annotation, appearance, ink) in [
            ("", APPEARANCE, true),
            ("/OC 6 0 R", APPEARANCE, false),
            ("", hidden.as_str(), false),
        ] {
            let page = format!(
                "/Annots[<</Type/Annot/Subtype/Stamp/Rect[100 100 200 200]/AP<</N 8 0 R>>{annotation}>>]"
            );
            let doc = Doc {
                content: "",
                page: &page,
                more: &[(appearance, Some("0 0 100 100 re f"))],
                ..Doc::default()
            };
            assert_eq!(has_ink(&doc, false), ink, "{annotation} {appearance}");
        }
    }
}
