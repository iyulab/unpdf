//! A drop capital belongs to the word it opens.
//!
//! The first letter of a chapter's text may be set several lines high, with the lines beside it
//! set in from it. On the page it reads `India suffers from …`; as runs it is an `I` whose
//! baseline is that of the last line beside it, and `ndia suffers from …` two lines up. Read by
//! baselines, the letter ends up inside another line, and the word is found nowhere.
//!
//! The letter is put back where it is read: before the first of the lines beside it. Those lines
//! then reach to its left edge, which is that of the paragraph they open.

use super::layout::TextSpan;

/// How many times the size of the text beside it a drop capital is set at, at the least: it
/// stands two lines high.
const LEAST_SIZE: f32 = 1.9;

/// How far, in ems of the text, the text beside a capital stands from it at the most.
const REACH_EM: f32 = 1.5;

/// How far, in ems of the text, the lines beside a capital may start from one another. The first
/// starts further in by a word space where the capital is a word of its own.
const EDGE_EM: f32 = 0.5;

/// How much further in than the others, in ems of the text, a first line starts that a word
/// space parts from the capital.
const WORD_SPACE_EM: f32 = 0.12;

/// How much of its size a capital is high.
const CAP_HEIGHT: f32 = 0.75;

/// More large letters than this on one page are not the openings of its paragraphs.
const MOST_ON_A_PAGE: usize = 12;

/// Join each drop capital among `spans` to the word it opens.
pub(super) fn join_drop_capitals(spans: &mut Vec<TextSpan>) {
    let capitals: Vec<usize> = (0..spans.len())
        .filter(|&i| is_capital(&spans[i]))
        .collect();
    if capitals.len() > MOST_ON_A_PAGE {
        return;
    }
    let mut joined: Vec<usize> = Vec::new();
    for at in capitals {
        let Some((lines, parted)) = lines_beside(spans, at) else {
            continue;
        };
        let mut opening = spans[at].clone();
        opening.text = opening.text.trim().to_string();
        if parted {
            opening.text.push(' ');
        }
        let left = opening.x;
        opening.links.clear();
        let first = &mut spans[lines[0]];
        opening.append_span_text(first);
        first.text = opening.text;
        first.links = opening.links;
        for &line in &lines {
            let span = &mut spans[line];
            let by = span.x - left;
            span.x = left;
            span.width += by;
            span.ink_width = span.ink_width.map(|w| w + by);
        }
        joined.push(at);
    }
    let mut at = 0;
    spans.retain(|_| {
        at += 1;
        !joined.contains(&(at - 1))
    });
}

/// Whether `span` is one capital letter, as the page's own text has it.
fn is_capital(span: &TextSpan) -> bool {
    let mut chars = span.text.trim().chars();
    let (Some(letter), None) = (chars.next(), chars.next()) else {
        return false;
    };
    letter.is_uppercase()
        && !span.is_rotated()
        && !span.is_annotation
        && [span.x, span.y, span.width, span.font_size]
            .iter()
            .all(|v| v.is_finite())
}

/// The first runs of the lines set beside the capital at `at`, from the top down, and whether a
/// word space parts the capital from the first. None where it opens no text: fewer than two lines
/// stand beside it, it does not stand on the last of them, or the first does not go on from it.
fn lines_beside(spans: &[TextSpan], at: usize) -> Option<(Vec<usize>, bool)> {
    let capital = &spans[at];
    let right = capital.x + capital.width;
    let beside = |s: &TextSpan| {
        let size = s.font_size;
        size > 0.0
            && capital.font_size >= size * LEAST_SIZE
            && !s.is_rotated()
            && !s.is_annotation
            && !s.text.trim().is_empty()
            && s.x >= right - size * EDGE_EM
            && s.x <= right + size * REACH_EM
            && s.y >= capital.y - size * EDGE_EM
            && s.y <= capital.y + capital.font_size * CAP_HEIGHT
    };
    let mut lines: Vec<usize> = (0..spans.len())
        .filter(|&i| i != at && beside(&spans[i]))
        .collect();
    // The first run of each line: of those on one baseline, the one furthest left.
    lines.sort_by(|&a, &b| {
        let (a, b) = (&spans[a], &spans[b]);
        b.y.total_cmp(&a.y).then(a.x.total_cmp(&b.x))
    });
    lines.dedup_by(|b, a| (spans[*a].y - spans[*b].y).abs() < spans[*a].font_size * EDGE_EM);

    let (&first, others) = lines.split_first()?;
    let (size, last) = (spans[first].font_size, &spans[*others.last()?]);
    let edge = others.iter().map(|&i| spans[i].x).fold(f32::MAX, f32::min);
    let even = others.iter().all(|&i| {
        (spans[i].x - edge).abs() <= size * EDGE_EM && (spans[i].font_size - size).abs() < 1.0
    });
    let stands_on_the_last = (last.y - capital.y).abs() <= size * EDGE_EM;
    let indent = spans[first].x - edge;
    let goes_on = spans[first].text.starts_with(char::is_alphabetic);
    (even && stands_on_the_last && goes_on && indent.abs() <= size * EDGE_EM)
        .then_some((lines, indent >= size * WORD_SPACE_EM))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run at `x`, `y` set at `size`, half an em a letter.
    fn run(text: &str, x: f32, y: f32, size: f32) -> TextSpan {
        let mut span = TextSpan::new(text.to_string(), x, y, size, "Body".to_string());
        span.width = text.chars().count() as f32 * size / 2.0;
        span.width_measured = true;
        span
    }

    /// The page's runs from the top down after the capitals were joined.
    fn joined(mut spans: Vec<TextSpan>) -> Vec<(String, f32)> {
        join_drop_capitals(&mut spans);
        spans.into_iter().map(|s| (s.text, s.x)).collect()
    }

    /// An `I` three lines high at 100, the lines beside it from 125.
    fn opening(first_line_at: f32) -> Vec<TextSpan> {
        vec![
            run("I", 100.0, 668.0, 44.0),
            run("ndia suffers from a", first_line_at, 692.0, 10.0),
            run("burden that is getting", 125.0, 680.0, 10.0),
            run("in the way of business", 125.0, 668.0, 10.0),
            run("everywhere one looks.", 100.0, 656.0, 10.0),
        ]
    }

    #[test]
    fn a_drop_capital_opens_the_first_line_beside_it() {
        let got = joined(opening(125.0));
        assert_eq!(got[0], ("India suffers from a".to_string(), 100.0));
        // The lines beside it start where their paragraph does.
        assert!(got.iter().all(|(_, x)| *x == 100.0), "{got:?}");
        assert_eq!(got.len(), 4);
    }

    #[test]
    fn a_capital_that_is_a_word_keeps_its_space() {
        let mut spans = opening(127.5);
        spans[1].text = "was born in the south".to_string();
        assert_eq!(joined(spans)[0].0, "I was born in the south");
    }

    #[test]
    fn a_large_letter_beside_other_text_stays_where_it_is() {
        // One line beside it: a label and what it labels.
        let label = vec![
            run("A", 100.0, 668.0, 30.0),
            run("first", 118.0, 668.0, 10.0),
        ];
        assert_eq!(joined(label).len(), 2);
        // Lines centred on it: it stands on none of them.
        let mut centred = opening(125.0);
        centred[0].y = 674.0;
        assert_eq!(joined(centred).len(), 5);
        // A figure does not go on from a letter.
        let mut figures = opening(125.0);
        figures[1].text = "12.5 per cent".to_string();
        assert_eq!(joined(figures).len(), 5);
    }
}
