//! Text set sideways on an upright page: a table too wide for the page, turned by its content
//! and not by the page's `/Rotate`.
//!
//! Such text has lines, columns and rules of its own, all of them a quarter turn away from the
//! page's. It is read from the page turned to stand it upright, by itself, and put back where it
//! stands between the page's other text. What is set sideways without being text to read that way
//! -- the name of an axis, the labels under the bars of a chart, a note in the margin -- is left
//! to the page.

use super::layout::TextSpan;
use super::page_turn::PageTurn;

/// The least characters that are worth reading the page again for.
const MIN_CHARS: usize = 80;
/// The least lines that make a body of text.
const MIN_LINES: usize = 4;
/// The least pieces that make a line a row of a table: two labels can stand on one line by chance.
const ROW_PIECES: usize = 3;
/// The least length of a line of running text, in ems.
const LINE_EM: f32 = 15.0;

/// A box on the page.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Area {
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    pub top: f32,
}

/// The turn, clockwise in degrees, that stands `span` upright, when it is a quarter turn.
pub(crate) fn quarter_turn(span: &TextSpan) -> Option<u16> {
    let [dx, dy] = span.direction;
    if dx.abs() > 0.0875 {
        return None;
    }
    Some(if dy > 0.0 { 90 } else { 270 })
}

fn chars<'a>(spans: impl IntoIterator<Item = &'a TextSpan>) -> usize {
    let texts = spans.into_iter().flat_map(|s| s.text.chars());
    texts.filter(|c| !c.is_whitespace()).count()
}

/// The turns that may stand a body of text upright.
pub(crate) fn turns_to_try(spans: &[TextSpan]) -> impl Iterator<Item = u16> + '_ {
    [90, 270]
        .into_iter()
        .filter(|&turn| chars(spans.iter().filter(|s| quarter_turn(s) == Some(turn))) >= MIN_CHARS)
}

/// Whether `spans`, all upright, are text to read: rows of a table or lines of running text, and
/// not labels that happen to be turned the same way.
pub(crate) fn is_body(spans: &[TextSpan]) -> bool {
    let mut by_height: Vec<&TextSpan> = spans.iter().collect();
    by_height.sort_by(|a, b| b.y.total_cmp(&a.y));
    let mut lines: Vec<Vec<&TextSpan>> = Vec::new();
    for span in by_height {
        match lines.last_mut() {
            Some(line) if line[0].y - span.y <= span.font_size.min(line[0].font_size) * 0.5 => {
                line.push(span);
            }
            _ => lines.push(vec![span]),
        }
    }
    lines.retain(|line| {
        line.len() >= ROW_PIECES || line.iter().any(|s| s.width >= s.font_size * LINE_EM)
    });
    lines.len() >= MIN_LINES && chars(lines.into_iter().flatten()) * 2 >= chars(spans)
}

/// Where `spans`, read from the page turned by `turn`, stand on the page as shown.
pub(crate) fn area_on_page(spans: &[TextSpan], turn: &PageTurn) -> Area {
    let corners = spans.iter().flat_map(|s| {
        [
            turn.undo((s.x, s.y)),
            turn.undo((s.x + s.width, s.y + s.font_size)),
        ]
    });
    let none = Area {
        left: f32::MAX,
        right: f32::MIN,
        bottom: f32::MAX,
        top: f32::MIN,
    };
    corners.fold(none, |area, (x, y)| Area {
        left: area.left.min(x),
        right: area.right.max(x),
        bottom: area.bottom.min(y),
        top: area.top.max(y),
    })
}

/// Whether the sideways text `turned`, which covers `area`, stands by itself: the page's upright
/// text is not set among it, as it is in a drawing.
pub(crate) fn stands_apart(turned: &[TextSpan], area: &Area, page: &[TextSpan]) -> bool {
    let among = page.iter().filter(|s| {
        let (x, y) = (s.x + s.width / 2.0, s.y + s.font_size / 2.0);
        !s.is_rotated()
            && (area.left..=area.right).contains(&x)
            && (area.bottom..=area.top).contains(&y)
    });
    chars(among) * 10 <= chars(turned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str, x: f32, y: f32, width: f32) -> TextSpan {
        let mut span = TextSpan::new(text.to_string(), x, y, 10.0, "F1".to_string());
        span.width = width;
        span
    }

    fn rows(rows: usize, pieces: usize, width: f32) -> Vec<TextSpan> {
        let at = |i: usize| (i / pieces, i % pieces);
        (0..rows * pieces)
            .map(at)
            .map(|(row, n)| span("1.25", n as f32 * 60.0, 500.0 - row as f32 * 14.0, width))
            .collect()
    }

    #[test]
    fn rows_of_a_table_and_lines_of_prose_are_a_body_and_labels_are_not() {
        assert!(is_body(&rows(8, 4, 20.0)));
        assert!(is_body(&rows(4, 1, 300.0)));
        // The labels under the bars of a chart, and those of two charts one over the other.
        assert!(!is_body(&rows(20, 1, 40.0)));
        assert!(!is_body(&rows(20, 2, 40.0)));
        // A note of one line in the margin.
        assert!(!is_body(&rows(1, 1, 400.0)));
    }

    #[test]
    fn text_among_which_upright_text_stands_is_a_drawing() {
        let turned = rows(8, 4, 20.0);
        let area = Area {
            left: 100.0,
            right: 300.0,
            bottom: 100.0,
            top: 500.0,
        };
        let head = span("Journal of Things, volume 12", 100.0, 700.0, 150.0);
        assert!(stands_apart(&turned, &area, std::slice::from_ref(&head)));
        let inside = span("Pump house and the valves", 150.0, 300.0, 120.0);
        assert!(!stands_apart(&turned, &area, &[head, inside]));
    }
}
