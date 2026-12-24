//! Text set with wide leading on a page that also holds small text set close.

mod common;

use unpdf::model::Block;

const FULL: &str =
    "the store room is locked at six and the lift is checked on the first monday of ever";

fn paragraphs(lines: &[(f32, f32, &str)]) -> Vec<String> {
    // A line of more than a few words is justified from 57 to 544.
    let word_space = |size: f32, text: &str| {
        let natural = text.chars().map(common::helvetica_advance).sum::<f32>() * size / 1000.0;
        match text.matches(' ').count() {
            spaces if spaces > 9 => (487.0 - natural) / spaces as f32,
            _ => 0.0,
        }
    };
    let content: String = lines
        .iter()
        .map(|(size, y, text)| {
            let space = word_space(*size, text);
            format!("BT /F1 {size} Tf {space} Tw 57 {y} Td ({text}) Tj ET ")
        })
        .collect();
    let pdf = common::page_pdf("", "/MediaBox[0 0 595 842]", content.as_bytes());
    let doc = unpdf::parse_bytes(&pdf).unwrap();
    doc.pages[0]
        .elements
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(p.plain_text()),
            _ => None,
        })
        .collect()
}

/// Notes of two lines, over or under a paragraph of three set 30 points apart: how far its lines
/// are from each other is told by them, not by the notes.
#[test]
fn the_lines_of_a_paragraph_are_not_measured_by_the_notes_beside_it() {
    let note = "see the plan of the building kept at the desk by the door and the list of keys that hangs beside it for the rooms";
    let body = |top: f32| {
        [
            (12.0, top, FULL),
            (12.0, top - 30.0, FULL),
            (12.0, top - 60.0, "month."),
        ]
    };
    let notes = |top: f32| [(9.0, top, note), (9.0, top - 12.0, "both are renewed")];
    let under = [&body(705.0)[..], &notes(107.0)].concat();
    let over = [&notes(792.0)[..], &body(705.0)].concat();
    // More lines set close than the paragraph has.
    let many: Vec<_> = body(705.0)
        .into_iter()
        .chain((0..5).map(|i| (9.0, 160.0 - 12.0 * i as f32, note)))
        .collect();
    for page in [under, over, many] {
        let read = paragraphs(&page);
        assert_eq!(
            read.iter().filter(|p| p.contains("store room")).count(),
            1,
            "{read:#?}"
        );
        assert!(read.iter().any(|p| p.ends_with("month.")), "{read:#?}");
        assert_eq!(read.len(), 2, "{read:#?}");
    }
}

/// Lines of one size set apart alike are entries, not a paragraph, where they stop short.
#[test]
fn short_lines_set_apart_stay_apart() {
    let mut page: Vec<_> = (0..5)
        .map(|i| (9.0, 160.0 - 12.0 * i as f32, FULL))
        .collect();
    page.extend([
        (12.0, 705.0, "Store room"),
        (12.0, 675.0, "Lift"),
        (12.0, 645.0, "Front desk"),
    ]);
    let read = paragraphs(&page);
    assert!(read.iter().any(|p| p == "Lift"), "{read:#?}");
}
