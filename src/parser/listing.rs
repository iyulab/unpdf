//! Program listings with numbered lines.
//!
//! Typesetters number the lines of a listing down its left side (LaTeX's `listings` and
//! `minted`, a manual's code boxes). The numbers belong to the page, not to the program: they
//! say which line it is, and nobody wants them in what is copied out. They are set in the
//! text's face or a small one of their own, beside lines in a fixed-pitch one, and that is what
//! tells them -- a number in the program's own face may be the program's.
//!
//! The numbers say what the page alone leaves open: that the lines are one listing, where it
//! starts and ends, which of its lines are empty. So it is taken out of the text whole, before
//! what lines up in it (`key: value` over `key: value`) can read as a table, a keyword in bold
//! as a title or an empty line as its end.

use std::collections::HashSet;

use super::lattice::LatticeGrid;
use super::layout::{TextSpan, COLUMN_GAP_EM};

/// Two runs whose baselines lie this close, in ems of the larger, are on one line.
const LEVEL_EM: f32 = 0.3;

/// A line under another within this distance, in ems, carries it on.
const NEXT_LINE_EM: f32 = 1.7;

/// The number of an empty line stands within this distance, in ems, of its neighbours'.
const EMPTY_LINE_EM: f32 = 3.0;

/// Numbers whose edges lie this close, in ems, are in one column.
const ALIGNED_EM: f32 = 0.3;

/// A gap wider than this, in ems, before text in another face ends a line: past it is the page's
/// next column.
const COLUMN_EM: f32 = 6.0;

/// The same before more fixed-pitch text, which may be a comment lined up with those of other
/// lines.
const LINE_GAP_EM: f32 = 20.0;

/// A line number on the page.
struct LineNumber {
    span: usize,
    value: u32,
    left: f32,
    right: f32,
    y: f32,
    size: f32,
    /// The size of its line, its own where the line is empty.
    line_size: f32,
    /// Where the line it numbers starts and ends; `None` where the line is empty.
    code: Option<(f32, f32)>,
}

/// The numbers of a listing, and where its lines stand by them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Numbered {
    first: u32,
    last: u32,
    /// The size of its lines, and the width of a column of their face.
    size: f32,
    column: f32,
    /// How far its leftmost line starts from the left edge and from the right edge of its first
    /// number, and of its last.
    from_first: (f32, f32),
    from_last: (f32, f32),
}

impl Numbered {
    /// How many columns further in `below` starts than this listing, when it is the same one going
    /// on over the page: its numbers go on, and no line of it starts left of all the lines here --
    /// how far in those stand is not in the text any more.
    pub fn goes_on(&self, below: &Self) -> Option<usize> {
        const SAME_SIZE: f32 = 0.5;
        if self.last.checked_add(1) != Some(below.first)
            || (self.size - below.size).abs() > SAME_SIZE
        {
            return None;
        }
        // The numbers are aligned at one of their edges, and 9 and 10 share only that one.
        let by = |a: f32, b: f32| ((b - a) / self.column).round() as i32;
        let left = by(self.from_last.0, below.from_first.0);
        let right = by(self.from_last.1, below.from_first.1);
        let further = if left.abs() < right.abs() {
            left
        } else {
            right
        };
        usize::try_from(further).ok()
    }

    /// The same listing once its lines are set `columns` further in: they start that much left of
    /// where they stand, and what goes on from them is measured from there.
    pub fn set_in(mut self, columns: usize) -> Self {
        let by = columns as f32 * self.column;
        for from in [&mut self.from_first, &mut self.from_last] {
            from.0 -= by;
            from.1 -= by;
        }
        self
    }
}

/// A listing taken out of a page's text.
#[derive(Debug, Clone)]
pub(crate) struct Listing {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    /// Its lines as printed, without their numbers: one too long for the page goes on in the
    /// next. Whether a space stood where it breaks the page does not say.
    pub content: String,
    /// The runs it is made of.
    pub spans: Vec<TextSpan>,
    pub numbered: Numbered,
}

/// Take the listings with numbered lines out of `spans`.
///
/// Their numbers stand in one column, each one more than the one above it, beside lines set all
/// in a fixed-pitch face. A listing of one line has its number 1 to go by, or that it opens the
/// page. Where a rule is drawn between the two they are the cells of a table and stay.
pub(crate) fn take_listings(spans: &mut Vec<TextSpan>, grids: &[LatticeGrid]) -> Vec<Listing> {
    if !spans.iter().any(|s| s.is_monospace) {
        return Vec::new();
    }
    let mut numbers: Vec<LineNumber> = (0..spans.len())
        .filter_map(|i| line_number(spans, i))
        .filter(|n| !is_ruled_off(n, grids))
        .collect();
    numbers.sort_by(|a, b| b.y.total_cmp(&a.y));

    let mut taken: HashSet<usize> = HashSet::new();
    let mut grouped = vec![false; numbers.len()];
    let mut listings = Vec::new();
    for first in 0..numbers.len() {
        if grouped[first] {
            continue;
        }
        let mut run = vec![first];
        for next in first + 1..numbers.len() {
            let last = &numbers[run[run.len() - 1]];
            if grouped[next] || !in_one_column(last, &numbers[next]) {
                continue;
            }
            // The next number of the column is the next line's, or another listing's.
            if !follows(last, &numbers[next]) || is_text_between(last, &numbers[next], spans) {
                break;
            }
            run.push(next);
        }
        if run.iter().all(|&i| numbers[i].code.is_none())
            || run.len() < 2 && numbers[first].value != 1 && !opens_the_page(&numbers[first], spans)
        {
            continue;
        }
        let lines = lines_of(&run, &numbers, spans);
        taken.extend(lines.iter().flat_map(|line| &line.pieces));
        for &i in &run {
            grouped[i] = true;
            taken.insert(numbers[i].span);
        }
        let ends = (&numbers[first], &numbers[run[run.len() - 1]]);
        listings.push(listing(&lines, ends, spans));
    }
    if !taken.is_empty() {
        let mut at = 0;
        spans.retain(|_| {
            at += 1;
            !taken.contains(&(at - 1))
        });
    }
    listings
}

/// A line of a listing: its baseline and the runs on it, left to right; none where it is empty.
struct Line {
    y: f32,
    pieces: Vec<usize>,
}

/// The lines the numbers of `run` count, with those each goes on in, from the top.
fn lines_of(run: &[usize], numbers: &[LineNumber], spans: &[TextSpan]) -> Vec<Line> {
    let extents = run.iter().filter_map(|&i| numbers[i].code);
    let (left, right) = extents.fold((f32::MAX, f32::MIN), |(l, r), (left, right)| {
        (l.min(left), r.max(right))
    });
    let level = |a: f32, s: &TextSpan| (a - s.y).abs() <= s.font_size * LEVEL_EM;
    let mut lines: Vec<Line> = run
        .iter()
        .map(|&i| Line {
            y: numbers[i].y,
            pieces: Vec::new(),
        })
        .collect();
    let mut code: Vec<usize> = (0..spans.len())
        .filter(|&i| {
            let s = &spans[i];
            let slack = s.font_size * LEVEL_EM;
            s.is_monospace && !s.is_rotated() && s.y <= lines[0].y + slack && s.x >= left - slack
        })
        .collect();
    code.sort_by(|&a, &b| spans[b].y.total_cmp(&spans[a].y));
    let last_number = lines[lines.len() - 1].y;
    let mut last = last_number;
    for i in code {
        let s = &spans[i];
        if let Some(line) = lines.iter_mut().find(|line| level(line.y, s)) {
            line.pieces.push(i);
            continue;
        }
        if s.text.trim().is_empty() {
            continue;
        }
        // Under the last number only what carries its line on: right under it, and no line with
        // a number of another listing.
        if s.y < last_number {
            let next = last - s.y <= s.font_size * NEXT_LINE_EM;
            if !next || numbers.iter().any(|n| level(n.y, s)) {
                break;
            }
            last = s.y;
        }
        lines.push(Line {
            y: s.y,
            pieces: vec![i],
        });
    }
    lines.sort_by(|a, b| b.y.total_cmp(&a.y));
    for line in &mut lines {
        line.pieces
            .sort_by(|&a, &b| spans[a].x.total_cmp(&spans[b].x));
        // What a line goes on in may reach past the numbered lines, to the page's next column not.
        let mut end = right;
        let reach = line.pieces.iter().take_while(|&&i| {
            let s = &spans[i];
            let near = s.x - end <= s.font_size * LINE_GAP_EM;
            end = end.max(s.ink_extent().1);
            near
        });
        let reach = reach.count();
        line.pieces.truncate(reach);
    }
    lines
}

/// The listing of `lines`, its numbers those from the first to the last of `ends`. What stands apart in a line, and a line
/// from the edge of the others, stands as many columns of the face apart.
fn listing(lines: &[Line], ends: (&LineNumber, &LineNumber), spans: &[TextSpan]) -> Listing {
    let shown = |line: &Line| {
        let written = line.pieces.iter().map(|&i| &spans[i]);
        written
            .filter(|s| !s.text.trim().is_empty())
            .cloned()
            .collect::<Vec<_>>()
    };
    let rows: Vec<Vec<TextSpan>> = lines.iter().map(shown).collect();
    let all = || rows.iter().flatten();
    let edge = all().map(|s| s.x).fold(f32::MAX, f32::min);
    let right = all().map(|s| s.ink_extent().1).fold(f32::MIN, f32::max);
    let size = all().map(|s| s.font_size).fold(0.0, f32::max);
    // One column of the face, as its longest run measures it.
    let column = all()
        .map(|s| (s.text.chars().count(), s.width))
        .max_by_key(|(chars, _)| *chars)
        .map(|(chars, width)| width / chars as f32)
        .filter(|width| *width > 0.0)
        .unwrap_or(size * 0.6);
    let mut content = String::new();
    for row in &rows {
        let mut end = edge;
        for piece in row {
            let columns = ((piece.x - end) / column).round().clamp(0.0, 256.0);
            content.push_str(&" ".repeat(columns as usize));
            content.push_str(&piece.text);
            end = piece.x + piece.width;
        }
        content.truncate(content.trim_end_matches(' ').len());
        content.push('\n');
    }
    let first = content.len() - content.trim_start_matches('\n').len();
    Listing {
        top: lines[0].y + size,
        bottom: lines[lines.len() - 1].y,
        left: ends.0.left,
        right,
        content: content[first..].trim_end().to_string(),
        numbered: Numbered {
            first: ends.0.value,
            last: ends.1.value,
            size,
            column,
            from_first: (edge - ends.0.left, edge - ends.0.right),
            from_last: (edge - ends.1.left, edge - ends.1.right),
        },
        spans: rows.into_iter().flatten().collect(),
    }
}

/// Whether `number` stands on the first line of the page: what it numbers may be the last line of
/// a listing on the page before.
fn opens_the_page(number: &LineNumber, spans: &[TextSpan]) -> bool {
    !spans
        .iter()
        .any(|s| !s.text.trim().is_empty() && s.y > number.y + number.line_size * LEVEL_EM)
}

/// Whether two numbers are set alike and one under the other.
fn in_one_column(a: &LineNumber, b: &LineNumber) -> bool {
    let near = |x: f32, y: f32| (x - y).abs() <= a.size * ALIGNED_EM;
    near(a.size, b.size) && (near(a.right, b.right) || near(a.left, b.left))
}

/// Whether text that is no part of a listing stands between two of its numbers.
fn is_text_between(upper: &LineNumber, lower: &LineNumber, spans: &[TextSpan]) -> bool {
    let codes = [upper.code, lower.code];
    let right = codes.iter().flatten().fold(upper.right, |r, c| r.max(c.1));
    spans.iter().any(|s| {
        let level = s.font_size * LEVEL_EM;
        !s.is_monospace
            && !s.text.trim().is_empty()
            && s.y < upper.y - level
            && s.y > lower.y + level
            && s.x < right
            && s.ink_extent().1 > upper.right
    })
}

/// Whether `next` numbers the line after that of `last`, the number above it in its column.
fn follows(last: &LineNumber, next: &LineNumber) -> bool {
    let down = last.y - next.y;
    let empty = last.code.is_none() || next.code.is_none();
    next.value == last.value + 1
        && down > last.size * LEVEL_EM
        && (!empty || down <= last.line_size.max(next.line_size) * EMPTY_LINE_EM)
}

/// `spans[i]` as a line number: digits alone, in a face that is not fixed-pitch, with nothing
/// close before them and nothing or a line of fixed-pitch text after.
fn line_number(spans: &[TextSpan], i: usize) -> Option<LineNumber> {
    let span = &spans[i];
    let digits = span.text.trim();
    if span.is_monospace
        || span.is_rotated()
        || span.is_annotation
        || !(1..=5).contains(&digits.len())
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let (left, right) = span.ink_extent();
    let mut line: Vec<&TextSpan> = spans
        .iter()
        .enumerate()
        .filter(|(at, s)| {
            *at != i
                && !s.is_rotated()
                && !s.text.trim().is_empty()
                && (s.y - span.y).abs() <= s.font_size.max(span.font_size) * LEVEL_EM
        })
        .map(|(_, s)| s)
        .collect();
    line.sort_by(|a, b| a.x.total_cmp(&b.x));
    let is_before = |s: &&&TextSpan| s.x < span.x;
    let crowded = line.iter().take_while(is_before).any(|s| {
        let gap = left - s.ink_extent().1;
        gap < s.font_size.max(span.font_size) * COLUMN_GAP_EM
    });
    if crowded {
        return None;
    }
    let mut end = right;
    let mut code = None;
    let mut line_size = span.font_size;
    for s in line.iter().skip_while(is_before) {
        let gap = (s.x - end) / s.font_size;
        if s.is_monospace && code.is_some() && gap > LINE_GAP_EM
            || !s.is_monospace && gap > COLUMN_EM
        {
            break;
        }
        if !s.is_monospace {
            return None;
        }
        end = end.max(s.ink_extent().1);
        line_size = s.font_size;
        code = Some((code.map_or(s.x, |(start, _)| start), end));
    }
    Some(LineNumber {
        span: i,
        value: digits.parse().ok()?,
        left,
        right,
        y: span.y,
        size: span.font_size,
        line_size,
        code,
    })
}

/// Whether a grid is ruled down between a number and its line.
fn is_ruled_off(number: &LineNumber, grids: &[LatticeGrid]) -> bool {
    let Some((code, _)) = number.code else {
        return false;
    };
    grids.iter().any(|grid| {
        (grid.bottom_y..=grid.top_y).contains(&number.y)
            && grid
                .col_bounds
                .iter()
                .any(|&x| x > number.right - 0.5 && x < code + 0.5)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, x: f32, y: f32, mono: bool) -> TextSpan {
        let mut span = TextSpan::new(text.to_string(), x, y, 10.0, "F".to_string());
        span.width = text.chars().count() as f32 * if mono { 6.0 } else { 5.0 };
        span.width_measured = true;
        span.is_monospace = mono;
        span
    }

    /// The listings of a page, and what is left of its text.
    fn taken(mut spans: Vec<TextSpan>, grids: &[LatticeGrid]) -> (Vec<String>, Vec<String>) {
        let listings = take_listings(&mut spans, grids);
        (
            listings.into_iter().map(|l| l.content).collect(),
            spans.into_iter().map(|s| s.text).collect(),
        )
    }

    /// Lines 9 to 12 of a listing: the ninth too long for one line of the page, the tenth and
    /// the eleventh empty, the twelfth in two pieces.
    fn numbered() -> Vec<TextSpan> {
        vec![
            run("9", 85.0, 500.0, false),
            run("for x in y", 98.0, 500.0, true),
            run("wrapped", 116.0, 488.0, true),
            run("10", 80.0, 476.0, false),
            run("  ", 98.0, 476.0, true),
            run("11", 80.0, 464.0, false),
            run("12", 80.0, 452.0, false),
            run("done", 110.0, 452.0, true),
            run("# all", 152.0, 452.0, true),
        ]
    }

    #[test]
    fn a_listing_keeps_its_columns_and_empty_lines() {
        let content = "for x in y\n   wrapped\n\n\n  done   # all";
        assert_eq!(taken(numbered(), &[]), (vec![content.to_string()], vec![]));
    }

    /// The last line goes on in what is right under it; the rest of the page is no part of it.
    #[test]
    fn a_listing_ends_where_its_last_line_does() {
        let mut spans = vec![
            run("1", 85.0, 500.0, false),
            run("for x in y", 98.0, 500.0, true),
            run("on", 116.0, 488.0, true),
        ];
        let others = [
            run("aside", 400.0, 500.0, true),
            run("prose", 98.0, 476.0, false),
            run("other", 98.0, 450.0, true),
        ];
        spans.extend(others.clone());
        let (listings, rest) = taken(spans, &[]);
        assert_eq!(listings, ["for x in y\n   on"]);
        assert_eq!(rest, others.map(|s| s.text));
    }

    /// Each listing starts at 1 again; the numbers of the second do not carry the first on, nor
    /// those under a paragraph.
    #[test]
    fn each_listing_is_its_own() {
        let line = |n: &str, y: f32| [run(n, 85.0, y, false), run("make", 98.0, y, true)];
        let two = [line("1", 500.0), line("1", 470.0), line("2", 458.0)].concat();
        assert_eq!(taken(two, &[]).0, ["make", "make\nmake"]);
        let mut parted = [line("1", 500.0), line("2", 450.0), line("3", 438.0)].concat();
        parted.push(run("and then", 70.0, 475.0, false));
        assert_eq!(taken(parted, &[]).0, ["make", "make\nmake"]);
    }

    #[test]
    fn a_listing_of_one_line_is_numbered_one() {
        let line = |n: &str| {
            vec![
                run("so", 70.0, 520.0, false),
                run(n, 85.0, 500.0, false),
                run("make", 98.0, 500.0, true),
            ]
        };
        assert_eq!(taken(line("1"), &[]).0, ["make"]);
        assert_eq!(taken(line("7"), &[]).1, ["so", "7", "make"]);
        // The last line of one that broke at the foot of the page before.
        assert_eq!(taken(line("7").split_off(1), &[]).0, ["make"]);
    }

    /// `7` numbers an empty line at the top of a page, `9` one at the foot of another.
    #[test]
    fn empty_lines_at_its_ends_are_the_listings() {
        for (numbers, y) in [(["7", "8"], 488.0), (["8", "9"], 500.0)] {
            let page = vec![
                run(numbers[0], 85.0, 500.0, false),
                run(numbers[1], 85.0, 488.0, false),
                run("make", 98.0, y, true),
            ];
            assert_eq!(taken(page, &[]), (vec!["make".to_string()], vec![]));
        }
    }

    /// A number in the program's face, one in a sentence, one before a word in fixed pitch and
    /// one that does not count on from the last are not line numbers.
    #[test]
    fn other_numbers_stay() {
        for page in [
            vec![run("1", 85.0, 500.0, true), run("make", 98.0, 500.0, true)],
            vec![
                run("step", 60.0, 500.0, false),
                run("1", 85.0, 500.0, false),
                run("make", 98.0, 500.0, true),
            ],
            vec![
                run("1", 85.0, 500.0, false),
                run("make", 98.0, 500.0, true),
                run("builds it", 128.0, 500.0, false),
            ],
            vec![
                run("so", 70.0, 520.0, false),
                run("4", 85.0, 500.0, false),
                run("make", 98.0, 500.0, true),
                run("6", 85.0, 488.0, false),
                run("make", 98.0, 488.0, true),
            ],
        ] {
            let texts: Vec<String> = page.iter().map(|s| s.text.clone()).collect();
            assert_eq!(taken(page, &[]), (vec![], texts));
        }
    }

    #[test]
    fn the_cells_of_a_ruled_table_stay() {
        let grid = LatticeGrid {
            top_y: 510.0,
            bottom_y: 440.0,
            left_x: 75.0,
            right_x: 300.0,
            row_bounds: vec![510.0, 484.0, 472.0, 460.0, 440.0],
            col_bounds: vec![75.0, 94.0, 300.0],
            rules: Vec::new(),
        };
        let (listings, rest) = taken(numbered(), &[grid]);
        assert_eq!((listings.len(), rest.len()), (0, numbered().len()));
    }
}
