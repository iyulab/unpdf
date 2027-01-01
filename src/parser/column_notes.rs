//! The notes at the foot of a column are read after the text of the columns.
//!
//! Text set in columns runs on from the foot of one to the head of the next. Notes at the foot of
//! the first stand between the two, and read where they stand they cut a sentence in half:
//! `the influence of the` -- two notes -- `medicine first on …`. They are read after the last
//! column instead, as the notes of a page with one column are after its text.

use super::layout::{opens_like_a_footnote, TextLine};

/// How large notes are set against the text, at the most.
const NOTE_SIZE: f32 = 0.93;

/// The fewest lines of text a column of it has over its notes, and the column after it at all.
const LEAST_TEXT: usize = 3;

/// The lines of each of `groups` in reading order, one group after another, the notes at the foot
/// of a column after the text of the columns beside it.
pub(super) fn in_reading_order(mut groups: Vec<Vec<TextLine>>) -> Vec<TextLine> {
    let mut notes_after: Vec<Vec<TextLine>> = vec![Vec::new(); groups.len()];
    let mut moved = false;
    for at in 0..groups.len() {
        let Some((start, body)) = notes_of(&groups[at]) else {
            continue;
        };
        let text = &groups[at][..start];
        let last = (at + 1..groups.len())
            .take_while(|&next| stands_beside(text, &groups[next]))
            .filter(|&next| text_lines(&groups[next], body) >= LEAST_TEXT)
            .last();
        // Those of the last column follow those of the columns before it.
        let Some(after) = last.or_else(|| (!notes_after[at].is_empty()).then_some(at)) else {
            continue;
        };
        let notes = groups[at].split_off(start);
        notes_after[after].extend(notes);
        moved = true;
    }
    if !moved {
        return groups.into_iter().flatten().collect();
    }
    groups
        .into_iter()
        .zip(notes_after)
        .flat_map(|(text, notes)| text.into_iter().chain(notes))
        .collect()
}

fn is_text(line: &TextLine, body: f32) -> bool {
    (line.font_size - body).abs() <= body * (1.0 - NOTE_SIZE) && !line.is_rotated()
}

fn text_lines(lines: &[TextLine], body: f32) -> usize {
    lines.iter().filter(|line| is_text(line, body)).count()
}

/// Where the notes at the foot of a column start among its `lines`, and the size of the text over
/// them: the last lines set alike and smaller than the line before them, one of them opening as a
/// note does. The first may go on with a note of the page before.
fn notes_of(lines: &[TextLine]) -> Option<(usize, f32)> {
    let size = lines.last()?.font_size;
    let start = lines
        .iter()
        .rposition(|line| line.is_rotated() || line.font_size * NOTE_SIZE > size)?
        + 1;
    let body = lines[start - 1].font_size;
    let notes = &lines[start..];
    (notes.iter().all(|line| line.font_size <= body * NOTE_SIZE)
        && is_text(&lines[start - 1], body)
        && text_lines(&lines[..start], body) >= LEAST_TEXT
        && notes.iter().any(|line| opens_like_a_footnote(&line.text())))
    .then_some((start, body))
}

/// Whether `next` is set beside the column of `text`, to the right of it: some of it is higher on
/// the page than the last line of the text is.
fn stands_beside(text: &[TextLine], next: &[TextLine]) -> bool {
    let right = text
        .iter()
        .map(TextLine::ink_right)
        .fold(f32::MIN, f32::max);
    let low = text.iter().map(|line| line.y).fold(f32::MAX, f32::min);
    let left = next.iter().map(|line| line.x).fold(f32::MAX, f32::min);
    let high = next.iter().map(|line| line.y).fold(f32::MIN, f32::max);
    left >= right && high > low
}

#[cfg(test)]
mod tests {
    use super::super::layout::TextSpan;
    use super::*;

    fn column(x: f32, top: f32, lines: &[(&str, f32)]) -> Vec<TextLine> {
        lines
            .iter()
            .enumerate()
            .map(|(i, &(text, size))| {
                let y = top - 12.0 * i as f32;
                let mut span = TextSpan::new(text.to_string(), x, y, size, "Body".to_string());
                span.width = 200.0;
                TextLine::from_spans(vec![span])
            })
            .collect()
    }

    fn read(groups: Vec<Vec<TextLine>>) -> Vec<String> {
        in_reading_order(groups)
            .iter()
            .map(|l| l.text().trim().to_string())
            .collect()
    }

    const FIRST: [(&str, f32); 5] = [
        ("one", 10.0),
        ("two", 10.0),
        ("three", 10.0),
        ("ends a note", 8.0),
        ("4 A note", 8.0),
    ];
    const SECOND: [(&str, f32); 4] = [
        ("four", 10.0),
        ("five", 10.0),
        ("six", 10.0),
        ("5 Another", 8.0),
    ];

    #[test]
    fn the_notes_of_a_column_follow_the_text_of_the_next() {
        let groups = vec![column(50.0, 700.0, &FIRST), column(300.0, 700.0, &SECOND)];
        let expected = [
            "one",
            "two",
            "three",
            "four",
            "five",
            "six",
            "ends a note",
            "4 A note",
            "5 Another",
        ];
        assert_eq!(read(groups), expected);
    }

    /// Text in smaller type with no note in it, and notes with nothing beside them, stay.
    #[test]
    fn what_is_no_note_of_a_column_stays() {
        let mut quoted = FIRST;
        quoted[4].0 = "A quotation";
        let groups = vec![column(50.0, 700.0, &quoted), column(300.0, 700.0, &SECOND)];
        assert_eq!(read(groups)[3], "ends a note");
        let groups = vec![column(50.0, 700.0, &FIRST), column(50.0, 500.0, &SECOND)];
        assert_eq!(read(groups)[3], "ends a note");
    }
}
