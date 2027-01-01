//! Tables ruled across but not down.
//!
//! The usual way to set a table in a paper or a report has no vertical rules at all: a rule
//! above the table, one under its header and one under its last row (LaTeX's `booktabs`,
//! APA style), or a rule between every row. Lattice detection needs rules on both axes and
//! never sees these; stream detection reads text only and never sees the rules. So the
//! rules here say *where* a table is — the bands between rules that share one horizontal
//! extent — and the text says *what columns* it has: the vertical gaps no line of it crosses.
//!
//! Two rules with text between them are not a table by themselves — a boxed note or a
//! pull quote is drawn the same way. A band counts only when its lines line up in columns
//! and do not read as running text, and a table is a run of such bands; a band that is a
//! caption or a paragraph ends it. A chart's gridlines are rules of one extent too, but
//! most of the bands between them hold no text: a stack like that is left alone.

use super::lattice::LatticeGrid;
use super::layout::{TextSpan, COLUMN_GAP_EM};
use super::table_detector::{
    group_into_rows, is_running_text_row, without_heading_ends, TableRowData,
};
use super::vector_graphics::GraphicsLine;

/// Shorter horizontal strokes are underlines, strike-outs or chart ticks, not table rules.
const MIN_RULE_LENGTH: f32 = 40.0;
/// How far two rules' ends may differ and still be the same table's (points).
const EXTENT_TOLERANCE: f32 = 3.0;
/// Rules closer than this are one rule drawn twice (points).
const SAME_RULE: f32 = 1.0;
/// Rules of a stack closer than this are one rule: a journal's double rule, two strokes 2–3
/// points apart, with no room between them for a line of text. pdfplumber snaps edges within
/// 3 points (`snap_tolerance`) for the same reason; kept apart, the strip between the strokes
/// is an empty band and the stack reads as a chart's gridlines.
const DOUBLE_RULE: f32 = 3.0;
/// Rows of a band are grouped like stream-mode rows: baselines within this share of the size.
const ROW_TOLERANCE: f32 = 0.5;
/// A cell this many words long is a line of prose, not a table entry.
const PROSE_WORDS: usize = 7;

/// Horizontal rules that share one extent, top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RuleStack {
    pub left_x: f32,
    pub right_x: f32,
    /// Rule positions, descending (PDF y grows upward).
    pub ys: Vec<f32>,
}

/// Rules drawn in pieces that meet are one rule: Word, among others, draws a table's border as
/// one filled rectangle per cell, and a joint a fraction of a point wide where two cells meet.
/// `(left, right, y)` pieces on one line (within [`SAME_RULE`]) whose ends touch (within
/// [`SAME_RULE`]) are joined; a gap wider than that keeps two rules apart.
fn joined_rules(pieces: impl Iterator<Item = (f32, f32, f32)>) -> Vec<(f32, f32, f32)> {
    let mut pieces: Vec<(f32, f32, f32)> = pieces.collect();
    pieces.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.total_cmp(&b.0)));
    let mut joined: Vec<(f32, f32, f32)> = Vec::new();
    for (left, right, y) in pieces {
        // Pieces arrive top to bottom, left to right: only a rule on this line can be joined
        // to, and the last such rule is the one that ends furthest right so far.
        let on_line = joined
            .iter_mut()
            .rev()
            .take_while(|j| (j.2 - y).abs() <= SAME_RULE)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match on_line {
            Some(rule) if left <= rule.1 + SAME_RULE => rule.1 = rule.1.max(right),
            _ => joined.push((left, right, y)),
        }
    }
    joined
}

/// Group a page's horizontal rules by the extent they share. Only stacks of two or more
/// rules can bound a table.
pub(crate) fn rule_stacks(lines: &[GraphicsLine]) -> Vec<RuleStack> {
    let mut rules = joined_rules(
        lines
            .iter()
            .filter(|l| l.ruled && (l.y0 - l.y1).abs() <= 1.0)
            .map(|l| (l.x0.min(l.x1), l.x0.max(l.x1), (l.y0 + l.y1) / 2.0)),
    );
    rules.retain(|(left, right, _)| right - left >= MIN_RULE_LENGTH);
    rules.sort_by(|a, b| b.2.total_cmp(&a.2));

    let mut stacks: Vec<RuleStack> = Vec::new();
    for (left, right, y) in rules {
        let same_extent = |s: &&mut RuleStack| {
            (s.left_x - left).abs() <= EXTENT_TOLERANCE
                && (s.right_x - right).abs() <= EXTENT_TOLERANCE
        };
        match stacks.iter_mut().find(same_extent) {
            Some(stack) => {
                if stack.ys.last().is_none_or(|&last| last - y > DOUBLE_RULE) {
                    stack.ys.push(y);
                }
            }
            None => stacks.push(RuleStack {
                left_x: left,
                right_x: right,
                ys: vec![y],
            }),
        }
    }
    stacks.retain(|s| s.ys.len() >= 2);
    stacks
}

/// The tables the rule stacks bound, as grids for [`super::lattice::build_table`]: one row per
/// line of text, one column per gap the lines leave open. A stack overlapping a ruled
/// (lattice) grid that found columns is that grid's business; one that overlaps only a frame of
/// one column is read for records alone.
pub(crate) fn grids(
    stacks: &[RuleStack],
    spans: &[TextSpan],
    lattice: &[LatticeGrid],
) -> Vec<LatticeGrid> {
    let mut out = Vec::new();
    for stack in stacks {
        let overlapping: Vec<&LatticeGrid> = lattice
            .iter()
            .filter(|g| {
                g.left_x < stack.right_x
                    && stack.left_x < g.right_x
                    && g.bottom_y < stack.ys[0]
                    && stack.ys[stack.ys.len() - 1] < g.top_y
            })
            .collect();
        // A grid that found columns is the owner of what it covers. A frame of one column found
        // none: the lattice reads it as a list of items or declines it as text drawn in boxes,
        // and what it declines nobody else reads — except records (see `record_run`), which a
        // grid that builds cannot be (a record that wraps is a cell of several lines).
        if overlapping.iter().any(|g| g.column_count() > 1) {
            continue;
        }
        let records_only = !overlapping.is_empty();
        // Each band between two neighbouring rules, with the lines of text inside it.
        let bands: Vec<(f32, f32, Vec<TableRowData>)> = stack
            .ys
            .windows(2)
            .map(|w| {
                let inside: Vec<TextSpan> = spans
                    .iter()
                    .filter(|s| {
                        let mid = s.x + s.width / 2.0;
                        s.y < w[0]
                            && s.y > w[1]
                            && mid >= stack.left_x - EXTENT_TOLERANCE
                            && mid <= stack.right_x + EXTENT_TOLERANCE
                            && !s.text.trim().is_empty()
                    })
                    .cloned()
                    .collect();
                (w[0], w[1], group_into_rows(&inside, ROW_TOLERANCE))
            })
            .collect();

        // A chart's gridlines: most bands between them are empty. Every band of a table holds
        // a row at least.
        let empty = bands.iter().filter(|b| b.2.is_empty()).count();
        if empty * 2 >= bands.len() {
            log::debug!(
                "ruled rows: {} rules at x {:.0}..{:.0} read as a chart's gridlines ({empty} of {} bands hold no text)",
                stack.ys.len(),
                stack.left_x,
                stack.right_x,
                bands.len()
            );
            continue;
        }

        // A table is a run of bands whose text lines up in columns.
        let mut i = 0;
        while i < bands.len() {
            if let Some((last, grid)) = record_run(&bands, i) {
                out.push(grid);
                i = last + 1;
                continue;
            }
            if records_only {
                i += 1;
                continue;
            }
            if !is_tabular(&bands[i].2) {
                log::debug!(
                    "ruled rows: band y {:.0}..{:.0} ({} lines) does not line up in columns or reads as prose",
                    bands[i].0,
                    bands[i].1,
                    bands[i].2.len()
                );
                i += 1;
                continue;
            }
            let mut j = i;
            while j + 1 < bands.len() && is_tabular(&bands[j + 1].2) {
                // Two columns of text ruled under a table in the same frame are not the table's
                // last band: their one gutter would give the whole table its columns.
                if is_page_columns(&bands[j + 1].2) {
                    log::debug!(
                        "ruled rows: band y {:.0}..{:.0} is a page's text in columns, not part of the table above it",
                        bands[j + 1].0,
                        bands[j + 1].1
                    );
                    break;
                }
                j += 1;
            }
            // The band right above the run may be its header, even when it does not line up
            // in columns by itself: a header of two lines, the second with one cell
            // (`Entry R Conditions Yield` over `cis:trans`), or one whose cells span columns.
            let first = if i > 0 && is_header_band(&bands[i - 1].2) {
                i - 1
            } else {
                i
            };
            let all: Vec<TableRowData> = bands[first..=j]
                .iter()
                .flat_map(|b| b.2.iter().cloned())
                .collect();
            // A section's heading under the rule its section draws is not the table's row, nor
            // is the table's own caption, drawn between its rules.
            let mut kept = without_heading_ends(&all);
            while kept.len() > 1 && is_caption_row(&all[kept.start]) {
                kept.start += 1;
            }
            let rows: Vec<&TableRowData> = all[kept.clone()].iter().collect();
            // The grid stops halfway to a heading it leaves out, so the heading is not binned
            // into the table's first or last row.
            let top = if kept.start > 0 {
                (all[kept.start - 1].y + all[kept.start].y) / 2.0
            } else {
                bands[first].0
            };
            let bottom = if kept.end < all.len() {
                (all[kept.end - 1].y + all[kept.end].y) / 2.0
            } else {
                bands[j].1
            };
            // Columns come from the body: the last band when the table has more than one,
            // because a header above a rule may hold cells that span several columns.
            let body: Vec<&TableRowData> = if j > i && bands[j].2.len() >= 2 {
                bands[j].2.iter().collect()
            } else if first < i {
                bands[i].2.iter().collect()
            } else {
                rows.clone()
            };
            if let Some(grid) = grid_of(stack, top, bottom, &rows, &body) {
                log::debug!(
                    "ruled rows: table y {top:.1}..{bottom:.1} from {} lines at {:?}; row bounds {:.1?}, column bounds {:.1?}",
                    rows.len(),
                    rows.iter().map(|r| r.y).collect::<Vec<_>>(),
                    grid.row_bounds,
                    grid.col_bounds
                );
                out.push(grid);
            }
            i = j + 1;
        }
    }
    let mut out = without_inner_grids(out);
    out.sort_by(|a, b| b.top_y.total_cmp(&a.top_y));
    out
}

/// The grids without those that are not tables where several share a place. The rule under a header
/// that spans some of a table's columns makes a stack of its own with a rule drawn in pieces under
/// the table, or under a later one: a grid narrower than the one it stands in, and what it holds is
/// the wider table's. A grid that holds several with more columns than its own is no table either:
/// its rules are those of the page, and its columns fit none of the tables in it. Groups of a
/// table's rows, each ruled off, have the table's columns.
fn without_inner_grids(grids: Vec<LatticeGrid>) -> Vec<LatticeGrid> {
    let tolerance = super::lattice::LatticeConfig::default().cluster_tolerance;
    let width = |g: &LatticeGrid| g.right_x - g.left_x;
    let height = |g: &LatticeGrid| g.top_y - g.bottom_y;
    let as_wide = |k: &LatticeGrid, g: &LatticeGrid| {
        k.left_x <= g.left_x + tolerance && k.right_x >= g.right_x - tolerance
    };
    let holds = |k: &LatticeGrid, g: &LatticeGrid| {
        k != g
            && as_wide(k, g)
            && k.top_y >= g.top_y - tolerance
            && k.bottom_y <= g.bottom_y + tolerance
    };
    let holds_several = |k: &LatticeGrid| {
        let inner: Vec<&LatticeGrid> = grids
            .iter()
            .filter(|g| holds(k, g) && g.column_count() > k.column_count())
            .collect();
        inner.iter().any(|a| {
            inner
                .iter()
                .any(|b| a.bottom_y >= b.top_y - tolerance || a.right_x <= b.left_x + tolerance)
        })
    };
    let tables: Vec<&LatticeGrid> = grids.iter().filter(|k| !holds_several(k)).collect();
    let under_a_spanning_name = |g: &LatticeGrid| {
        tables.iter().any(|k| {
            let shared = k.top_y.min(g.top_y) - k.bottom_y.max(g.bottom_y);
            as_wide(k, g)
                && width(k) > width(g) + 2.0 * tolerance
                && shared * 2.0 > height(k).min(height(g))
        })
    };
    tables
        .iter()
        .filter(|g| !under_a_spanning_name(g))
        .map(|g| (*g).clone())
        .collect()
}

/// Whether a row is a table's caption — one run of text that begins `Table 4.`, `Figure S2:`
/// and the like: what a caption says is a sentence, so it must not weigh on where the columns
/// of the table under it are.
fn is_caption_row(row: &TableRowData) -> bool {
    if row.spans.is_empty() || row.spans.iter().any(|s| s.text.trim().is_empty()) {
        return false;
    }
    let text: String = row
        .spans
        .iter()
        .map(|s| s.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    let mut words = text.split_whitespace();
    let (Some(label), Some(number)) = (words.next(), words.next()) else {
        return false;
    };
    let label = label.trim_end_matches(['.', ':']);
    let is_label = ["table", "tab", "figure", "fig"]
        .iter()
        .any(|l| label.eq_ignore_ascii_case(l));
    let number = number.trim_end_matches(['.', ':', ')']);
    let is_number = !number.is_empty()
        && number.len() <= 4
        && number.chars().all(|c| c.is_ascii_alphanumeric())
        && number
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c.is_ascii_uppercase());
    // A caption has a title after its number: a row of cells that happens to begin `Table 3`
    // does not run on.
    is_label && is_number && words.count() >= LABEL_WORDS_MIN
}

/// The words a caption holds after its number, at least.
const LABEL_WORDS_MIN: usize = 3;

/// Whether a band is a page's text set in columns (see [`set_in_page_columns`]) rather than rows
/// of a table.
fn is_page_columns(rows: &[TableRowData]) -> bool {
    let refs: Vec<&TableRowData> = rows.iter().collect();
    let gaps = column_gaps(&refs);
    if gaps.is_empty() {
        return false;
    }
    let spans = || refs.iter().flat_map(|r| r.spans.iter());
    let left = spans().map(|s| s.x).fold(f32::MAX, f32::min);
    let right = spans().map(|s| s.x + s.width).fold(f32::MIN, f32::max);
    let mut col_bounds = vec![left - 1.0];
    col_bounds.extend(gaps.iter().map(|(a, b)| (a + b) / 2.0));
    col_bounds.push(right + 1.0);
    set_in_page_columns(&refs, &col_bounds, left, right)
}

/// The most words a record's key holds: a name, an option, a reference, not a sentence.
const KEY_WORDS: usize = 5;

/// A band that is one record of a glossary-like table: its first line is a short key and the
/// text of its description, and every further line starts to the right of the key, as a wrapped
/// description does.
struct Record {
    key_right: f32,
    text_left: f32,
    /// Whether the description wraps onto lines of its own.
    wraps: bool,
}

fn record_of(rows: &[TableRowData]) -> Option<Record> {
    let first = rows.first()?;
    // Exactly a key and its description: a row of three cells is three columns, and two would
    // run the last pair together.
    let [key, text] = first.spans.as_slice() else {
        return None;
    };
    // Both are words: a chart's figures between its rules have a key and a description too.
    let worded = |s: &TextSpan| s.text.chars().filter(|c| c.is_alphabetic()).count() >= 2;
    if key.text.split_whitespace().count() > KEY_WORDS || !worded(key) || !worded(text) {
        return None;
    }
    let key_right = key.ink_extent().1;
    let gap = key.font_size * COLUMN_GAP_EM;
    if text.x - key_right < gap {
        return None;
    }
    // A wrapped description stays right of the gap; a line that comes back to the key's
    // column is another row, or a paragraph.
    let wraps = rows.len() > 1;
    if rows[1..]
        .iter()
        .any(|r| r.spans.iter().any(|s| s.x < key_right + gap))
    {
        return None;
    }
    Some(Record {
        key_right,
        text_left: text.x,
        wraps,
    })
}

/// The table made of the records that start at band `start`: bands each holding a short key and
/// a description, ruled apart, at least two and at least one of them wrapped. A band alone shows
/// no column (one line has text on both sides of the gap) and its description lines read as long
/// cells; the same gap in every band does show it. The row is the band, so a description that
/// wraps stays in its cell. A single band is a note with a label, not a table.
fn record_run(
    bands: &[(f32, f32, Vec<TableRowData>)],
    start: usize,
) -> Option<(usize, LatticeGrid)> {
    let mut records = Vec::new();
    for band in &bands[start..] {
        match record_of(&band.2) {
            Some(r) => records.push(r),
            None => break,
        }
    }
    // The description column starts at one x in every band.
    let text_left = records.first()?.text_left;
    let aligned = records
        .iter()
        .take_while(|r| (r.text_left - text_left).abs() <= EXTENT_TOLERANCE)
        .count();
    records.truncate(aligned);
    if records.len() < 2 || !records.iter().any(|r| r.wraps) {
        return None;
    }
    let last = start + records.len() - 1;
    let run = &bands[start..=last];
    let key_right = records.iter().map(|r| r.key_right).fold(f32::MIN, f32::max);

    let cells: Vec<Vec<String>> = run
        .iter()
        .map(|b| {
            let first = &b.2[0];
            let rest: Vec<&str> =
                b.2.iter()
                    .flat_map(|r| r.spans.iter())
                    .skip(1)
                    .map(|s| s.text.trim())
                    .collect();
            vec![first.spans[0].text.trim().to_string(), rest.join(" ")]
        })
        .collect();
    if super::table_detector::TableDetector::is_table_of_contents(&cells) {
        return None;
    }

    let spans = || {
        run.iter()
            .flat_map(|b| b.2.iter())
            .flat_map(|r| r.spans.iter())
    };
    let left = spans().map(|s| s.x).fold(f32::MAX, f32::min);
    let right = spans().map(|s| s.x + s.width).fold(f32::MIN, f32::max);
    let mut row_bounds: Vec<f32> = run.iter().map(|b| b.0).collect();
    row_bounds.push(run[run.len() - 1].1);
    let grid = LatticeGrid {
        top_y: run[0].0,
        bottom_y: run[run.len() - 1].1,
        left_x: left - 1.0,
        right_x: right + 1.0,
        row_bounds,
        col_bounds: vec![left - 1.0, (key_right + text_left) / 2.0, right + 1.0],
        rules: Vec::new(),
    };
    log::debug!(
        "ruled rows: {} records ruled apart, keys left of x {key_right:.0}, descriptions from x {text_left:.0}",
        run.len()
    );
    Some((last, grid))
}

/// Whether a band that is not a table by itself can head the table below it: its lines are
/// not prose, and one of them is set in cells (two runs or more, a caption is one).
fn is_header_band(rows: &[TableRowData]) -> bool {
    let refs: Vec<&TableRowData> = rows.iter().collect();
    !rows.is_empty()
        && !is_tabular(rows)
        && !reads_as_prose(&refs)
        && rows.iter().any(|r| r.spans.len() >= 2)
}

/// Whether a band's lines read as table rows: some gap stays open down all of them, and
/// they are not prose.
fn is_tabular(rows: &[TableRowData]) -> bool {
    if rows.is_empty() {
        return false;
    }
    let refs: Vec<&TableRowData> = rows.iter().collect();
    !reads_as_prose(&refs) && !column_gaps(&refs).is_empty()
}

/// Lines of running text, or cells as long as sentences.
pub(crate) fn reads_as_prose(rows: &[&TableRowData]) -> bool {
    let running = rows.iter().filter(|r| is_running_text_row(r)).count();
    let cells: Vec<usize> = rows
        .iter()
        .flat_map(|r| r.spans.iter())
        .map(|s| s.text.split_whitespace().count())
        .collect();
    let long = cells.iter().filter(|&&w| w >= PROSE_WORDS).count();
    running * 2 > rows.len() || long * 2 > cells.len()
}

/// The vertical gaps, as `(start, end)` x ranges, that the rows leave open between two
/// columns: wide enough to separate cells, with text on both sides in two rows (or the one
/// row a header band may hold).
///
/// A row may cross a gap when the rest leave it open — a producer can draw a short cell and
/// the next one as one run of text (`montmorillonite/smectite 100`), and that run is not a
/// reason to lose the table. Up to a fifth of the rows may cross, and none in a table of
/// fewer than five rows; the run that crosses stays in the cell it starts in.
fn column_gaps(rows: &[&TableRowData]) -> Vec<(f32, f32)> {
    let mut sizes: Vec<f32> = rows
        .iter()
        .flat_map(|r| r.spans.iter())
        .map(|s| s.font_size)
        .collect();
    if sizes.len() < 2 {
        return Vec::new();
    }
    sizes.sort_by(f32::total_cmp);
    let min_gap = sizes[sizes.len() / 2] * COLUMN_GAP_EM;
    let allowed = |n: usize| if n >= 5 { n / 5 } else { 0 };

    let mut gaps = open_gaps(rows, min_gap, allowed(rows.len()), rows.len().min(2));

    // A row that is one run of text -- a table's own title, a label that spans its columns --
    // says nothing about where the columns are, yet by crossing a gap it can close it. A gap the
    // rows set in cells keep open stands anyway when at least three of them have text on both
    // sides of it, the evidence pdfplumber asks of a text edge (`min_words_vertical`). Without
    // these rows the table would lose a column to two heading lines, as one with its title and a
    // group label did (nine lines, one allowed to cross).
    let cells: Vec<&TableRowData> = rows
        .iter()
        .copied()
        .filter(|r| r.spans.len() >= 2)
        .collect();
    let runs = rows.len() - cells.len();
    // Only a label or a title: a line of running text under the table is not one, and letting
    // it through would draw the paragraph below a table into its cells.
    let labels_only = rows.iter().filter(|r| r.spans.len() < 2).all(|r| {
        r.spans
            .iter()
            .map(|s| s.text.split_whitespace().count())
            .sum::<usize>()
            <= LABEL_WORDS
    });
    if runs > 0 && runs * 2 <= rows.len() && labels_only && cells.len() >= MIN_EDGE_ROWS {
        for gap in open_gaps(&cells, min_gap, allowed(cells.len()), MIN_EDGE_ROWS) {
            if !gaps.iter().any(|g| g.0 < gap.1 && gap.0 < g.1) {
                gaps.push(gap);
            }
        }
        gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    if gaps.is_empty() {
        gaps = worksheet_gaps(rows, min_gap);
    }
    gaps
}

/// The longest line, in words, that counts as a label or a title rather than running text.
const LABEL_WORDS: usize = 10;

/// Rows with text on both sides of a gap that let it stand without the rows that are one run of
/// text (see [`column_gaps`]).
const MIN_EDGE_ROWS: usize = 3;

/// The x ranges, as `(start, end)`, that at most `allowed` of `rows` cover, wide enough to part
/// two cells, with text on both sides of the gap in `need_both_sides` rows.
fn open_gaps(
    rows: &[&TableRowData],
    min_gap: f32,
    allowed: usize,
    need_both_sides: usize,
) -> Vec<(f32, f32)> {
    let extent = TextSpan::ink_extent;
    let left = rows
        .iter()
        .flat_map(|r| r.spans.iter())
        .map(|s| extent(s).0)
        .fold(f32::MAX, f32::min);
    let right = rows
        .iter()
        .flat_map(|r| r.spans.iter())
        .map(|s| extent(s).1)
        .fold(f32::MIN, f32::max);
    if !(right - left).is_finite() {
        return Vec::new();
    }
    // How many rows cover each step of the width: half a point, wider for very wide text.
    let step = super::xycut::profile_bin(right - left, 0.5);
    let bins = ((right - left) / step).ceil().max(1.0) as usize;
    let mut covering = vec![0usize; bins];
    for row in rows {
        let mut mark = vec![false; bins];
        for span in &row.spans {
            let (a, b) = extent(span);
            let from = ((a - left) / step).floor().max(0.0) as usize;
            let to = (((b - left) / step).ceil() as usize).min(bins);
            for m in &mut mark[from..to] {
                *m = true;
            }
        }
        for (count, m) in covering.iter_mut().zip(mark) {
            *count += m as usize;
        }
    }

    let mut gaps = Vec::new();
    let mut i = 0;
    while i < bins {
        if covering[i] > allowed {
            i += 1;
            continue;
        }
        let start = i;
        while i < bins && covering[i] <= allowed {
            i += 1;
        }
        let (a, b) = (left + start as f32 * step, left + i as f32 * step);
        // Interior only, and wide enough to part two cells.
        if start == 0 || i >= bins || b - a < min_gap {
            continue;
        }
        let both_sides = rows
            .iter()
            .filter(|r| {
                r.spans.iter().any(|s| extent(s).1 <= a + step)
                    && r.spans.iter().any(|s| extent(s).0 >= b - step)
            })
            .count();
        if both_sides >= need_both_sides {
            gaps.push((a, b));
        }
    }
    gaps
}

/// The gaps no row crosses, where one row has text in every column they make and every column
/// has text in two rows: a table of marks, whose columns are too sparse for [`column_gaps`],
/// with its line of totals. Empty where the rows show no such thing.
fn gaps_of_a_filled_row(rows: &[&TableRowData]) -> Vec<(f32, f32)> {
    let mut sizes: Vec<f32> = rows
        .iter()
        .flat_map(|r| r.spans.iter())
        .map(|s| s.font_size)
        .collect();
    if rows.len() < MIN_FILLED_ROWS || sizes.is_empty() {
        return Vec::new();
    }
    sizes.sort_by(f32::total_cmp);
    let gaps = open_gaps(rows, sizes[sizes.len() / 2] * COLUMN_GAP_EM, 0, 1);
    let mut in_column = vec![0usize; gaps.len() + 1];
    let mut filled = false;
    for row in rows {
        let mut columns: Vec<usize> = row
            .spans
            .iter()
            .map(|s| gaps.iter().take_while(|g| s.x >= (g.0 + g.1) / 2.0).count())
            .collect();
        columns.sort_unstable();
        columns.dedup();
        filled |= columns.len() == in_column.len();
        for column in columns {
            in_column[column] += 1;
        }
    }
    if filled && in_column.iter().all(|&n| n >= 2) {
        gaps
    } else {
        Vec::new()
    }
}

/// The fewest rows whose gaps are told from the one that fills every column.
const MIN_FILLED_ROWS: usize = 5;

/// The gaps between a worksheet's header cells ([`is_worksheet`]). Found from the header alone:
/// with only one row crossing to the right, the scan above lets that row cross and reads the
/// whole width beside the entries as one open edge.
fn worksheet_gaps(rows: &[&TableRowData], min_gap: f32) -> Vec<(f32, f32)> {
    let Some(header) = rows.first() else {
        return Vec::new();
    };
    header
        .spans
        .windows(2)
        .map(|w| (w[0].ink_extent().1, w[1].x))
        .filter(|&(a, b)| b - a >= min_gap && is_worksheet(rows, (a, b)))
        .collect()
}

/// Whether rows that line up in columns are a table rather than a chart drawn between rules:
/// most rows have text on both sides of some column gap, and most carry words or a header names
/// the columns — a chart's data labels are figures alone, its words (axis titles, the legend) sit
/// outside the rules.
fn reads_as_table(rows: &[&TableRowData], gaps: &[(f32, f32)]) -> bool {
    let split = rows
        .iter()
        .filter(|r| {
            gaps.iter().any(|&(a, b)| {
                r.spans.iter().any(|s| s.x < a) && r.spans.iter().any(|s| s.x >= b - 0.5)
            })
        })
        .count();
    let worded = rows
        .iter()
        .filter(|r| {
            r.spans
                .iter()
                .any(|s| s.text.chars().filter(|c| c.is_alphabetic()).count() >= 2)
        })
        .count();
    let worksheet = gaps.iter().any(|&gap| is_worksheet(rows, gap));
    (split * 2 >= rows.len() || worksheet)
        && (worded * 2 >= rows.len() || header_names_columns(rows, gaps))
}

/// Whether the rows above the first one of figures alone name the columns: words stand in most of
/// them. Rows of figures under such a header are a table's, however few words they have.
fn header_names_columns(rows: &[&TableRowData], gaps: &[(f32, f32)]) -> bool {
    let worded = |s: &&TextSpan| s.text.chars().filter(|c| c.is_alphabetic()).count() >= 2;
    let mut named = vec![false; gaps.len() + 1];
    for row in rows
        .iter()
        .take_while(|r| r.spans.iter().any(|s| worded(&s)))
    {
        for span in row.spans.iter().filter(worded) {
            let middle = span.x + span.width / 2.0;
            named[gaps
                .iter()
                .take_while(|g| middle >= (g.0 + g.1) / 2.0)
                .count()] = true;
        }
    }
    let names = named.iter().filter(|&&n| n).count();
    names >= MIN_NAMED_COLUMNS && names * 3 >= named.len() * 2 && !names_come_again(rows)
}

/// Whether a row that names the columns stands among `rows` twice: each time it opens a table of
/// its own, and the rules over the first and under the last are not those of one.
fn names_come_again(rows: &[&TableRowData]) -> bool {
    let names: Vec<Vec<&str>> = rows
        .iter()
        .filter(|r| r.spans.len() >= MIN_NAMED_COLUMNS)
        .map(|r| r.spans.iter().map(|s| s.text.trim()).collect())
        .filter(|texts: &Vec<&str>| {
            let worded = |t: &&&str| t.chars().any(char::is_alphabetic);
            texts.iter().filter(worded).count() >= MIN_NAMED_COLUMNS
        })
        .collect();
    names
        .iter()
        .enumerate()
        .any(|(i, row)| names[i + 1..].contains(row))
}

/// The fewest columns a header names to show a table by itself: a title over a chart is one run
/// of text, and a legend of two entries two.
const MIN_NAMED_COLUMNS: usize = 3;

/// A table to be filled in: a header row naming its columns, and rows under it that fill only
/// the columns left of `gap` -- the rest is blank for the reader to write in. Only the header
/// crosses the gap, so nothing else shows the column; three rows at least, each entry short.
fn is_worksheet(rows: &[&TableRowData], gap: (f32, f32)) -> bool {
    let [header, body @ ..] = rows else {
        return false;
    };
    let (a, b) = gap;
    rows.len() >= 3
        && header.spans.iter().any(|s| s.ink_extent().1 <= a + 0.5)
        && header.spans.iter().any(|s| s.x >= b - 0.5)
        && body.iter().all(|r| {
            r.spans
                .iter()
                .all(|s| s.ink_extent().1 <= a + 0.5 && s.text.split_whitespace().count() <= 3)
        })
}

/// The fewest lines of text a band holds to be taken for a page's body set in columns.
const PAGE_COLUMN_LINES: usize = 12;

/// Whether rows are a page's text set in columns rather than a table: two columns, each running
/// across about two fifths of the table's width or more and standing side by side, sentence-like
/// lines, and nothing else but narrow strips. A page of body text between its running head's rule
/// and its foot's has all of it — the rules bound the page, the gutter is the one gap no line
/// crosses — and read as a table, its lines come out one from each column, interleaved. A table
/// of two wide text columns and some narrow figures has runs of a word or two, and a heading
/// across the columns makes them overlap.
fn set_in_page_columns(rows: &[&TableRowData], col_bounds: &[f32], left: f32, right: f32) -> bool {
    if rows.len() < PAGE_COLUMN_LINES || col_bounds.len() < 3 {
        return false;
    }
    let spans = || rows.iter().flat_map(|r| r.spans.iter());
    let (words, runs) = spans().fold((0usize, 0usize), |(w, r), s| {
        (w + s.text.split_whitespace().count(), r + 1)
    });
    if (words as f32) < runs as f32 * PAGE_COLUMN_WORDS {
        return false;
    }
    let width = (right - left).max(1.0);
    // Whether the columns' ink, leaving out the spans `skip` names, is two columns side by side
    // and nothing else but strips.
    let in_columns = |skip: &dyn Fn(&TextSpan) -> bool| {
        let mut ink = vec![(f32::MAX, f32::MIN); col_bounds.len() - 1];
        for span in spans().filter(|s| !skip(s)) {
            let column = col_bounds
                .iter()
                .skip(1)
                .take_while(|&&b| span.x >= b)
                .count()
                .min(col_bounds.len() - 2);
            let (a, b) = span.ink_extent();
            ink[column] = (ink[column].0.min(a), ink[column].1.max(b));
        }
        let shares: Vec<f32> = ink
            .iter()
            .map(|&(a, b)| if b > a { (b - a) / width } else { 0.0 })
            .collect();
        let mut wide: Vec<f32> = shares
            .iter()
            .copied()
            .filter(|&s| s >= PAGE_COLUMN_SHARE)
            .collect();
        wide.sort_by(|a, b| b.total_cmp(a));
        let side_by_side = wide.len() >= 2 && wide[0] + wide[1] <= PAGE_COLUMN_FIT;
        let rest_narrow = shares
            .iter()
            .all(|&s| s >= PAGE_COLUMN_SHARE || s < PAGE_COLUMN_STRIP);
        side_by_side && rest_narrow
    };
    // A line set across the gutter -- a figure's caption, a note over the columns -- is the
    // page's own flow, not a column, yet it stretches the column it starts in over the other and
    // makes the two overlap. So when the columns do not fit as they stand, a few such lines, each
    // a sentence long, are left out and the columns are looked at again. A heading of a word or
    // two across a table's columns, a tick label that overhangs the gutter, and many lines across
    // are not that. Looking again only ever turns a table into text, never the reverse: a bullet
    // line that runs from a narrow marker strip across the first boundary is no caption.
    let flow_line = |span: &TextSpan| {
        let end = span.x + span.width;
        span.text.split_whitespace().count() >= PAGE_FLOW_LINE_WORDS
            && col_bounds[1..col_bounds.len() - 1]
                .iter()
                .any(|&b| span.x < b && b < end)
    };
    let flow_lines = spans().filter(|s| flow_line(s)).count();
    let text = in_columns(&|_| false)
        || (flow_lines > 0
            && flow_lines * PAGE_FLOW_LINES_ONE_IN <= rows.len()
            && in_columns(&flow_line));
    if text {
        log::debug!(
            "ruled rows: {} lines set in page columns, not a table",
            rows.len()
        );
    }
    text
}

/// A column that runs across this share of the table's width is a column of the page's text.
const PAGE_COLUMN_SHARE: f32 = 0.4;

/// The two widest columns stand side by side: together at most this share of the width.
const PAGE_COLUMN_FIT: f32 = 1.05;

/// Any other column is a strip narrower than this share (a margin number, a stray run).
const PAGE_COLUMN_STRIP: f32 = 0.15;

/// Words per run, at least, of lines of sentences; a table's cells are a word or two.
const PAGE_COLUMN_WORDS: f32 = 2.5;

/// A line across the gutter is the page's flow, not a column, when it holds at least this many
/// words (a caption's line is a sentence; a table's title across its columns is shorter)...
const PAGE_FLOW_LINE_WORDS: usize = 6;

/// ...and there are at most one such line in this many rows.
const PAGE_FLOW_LINES_ONE_IN: usize = 6;

/// The grid of one ruled table: columns at the body's gaps, a row per line of text.
fn grid_of(
    stack: &RuleStack,
    top: f32,
    bottom: f32,
    rows: &[&TableRowData],
    body: &[&TableRowData],
) -> Option<LatticeGrid> {
    let mut gaps = column_gaps(body);
    if gaps.is_empty() {
        gaps = column_gaps(rows);
    }
    let filled = gaps_of_a_filled_row(rows);
    if filled.len() > gaps.len() {
        gaps = filled;
    }
    if gaps.is_empty() || rows.len() < 2 || !reads_as_table(rows, &gaps) {
        log::debug!(
            "ruled rows: run y {top:.0}..{bottom:.0} is not a table ({} lines, {} column gaps)",
            rows.len(),
            gaps.len()
        );
        return None;
    }
    let left = rows
        .iter()
        .flat_map(|r| r.spans.iter())
        .map(|s| s.x)
        .fold(stack.left_x, f32::min);
    let right = rows
        .iter()
        .flat_map(|r| r.spans.iter())
        .map(|s| s.x + s.width)
        .fold(stack.right_x, f32::max);
    let mut col_bounds = vec![left - 1.0];
    col_bounds.extend(gaps.iter().map(|(a, b)| (a + b) / 2.0));
    col_bounds.push(right + 1.0);
    if set_in_page_columns(rows, &col_bounds, left, right) {
        return None;
    }

    // Entries ruled off against page references are a table of contents, which is a list, as
    // stream detection reads one.
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let mut cells = vec![String::new(); col_bounds.len() - 1];
            for span in &row.spans {
                // A run that crosses a column boundary stays in the cell it starts in; a run
                // inside one cell is placed by its middle.
                let end = span.x + span.width;
                let crosses = col_bounds[1..col_bounds.len() - 1]
                    .iter()
                    .any(|&b| span.x < b && b < end);
                let at = if crosses {
                    span.x
                } else {
                    span.x + span.width / 2.0
                };
                let column = col_bounds.iter().skip(1).take_while(|&&b| at >= b).count();
                let cell = &mut cells[column.min(col_bounds.len() - 2)];
                if !cell.is_empty() {
                    cell.push(' ');
                }
                cell.push_str(span.text.trim());
            }
            cells
        })
        .collect();
    if super::table_detector::TableDetector::is_table_of_contents(&cells) {
        return None;
    }

    let mut ys: Vec<f32> = rows.iter().map(|r| r.y).collect();
    ys.sort_by(|a, b| b.total_cmp(a));
    let mut row_bounds = vec![top];
    row_bounds.extend(ys.windows(2).map(|w| (w[0] + w[1]) / 2.0));
    row_bounds.push(bottom);

    Some(LatticeGrid {
        top_y: top,
        bottom_y: bottom,
        left_x: col_bounds[0],
        right_x: col_bounds[col_bounds.len() - 1],
        row_bounds,
        col_bounds,
        // Columns found from the text, not drawn: no edge is evidence of a merge.
        rules: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(y: f32, x0: f32, x1: f32) -> GraphicsLine {
        GraphicsLine {
            x0,
            y0: y,
            x1,
            y1: y,
            ruled: true,
        }
    }

    fn span(text: &str, x: f32, y: f32) -> TextSpan {
        TextSpan {
            text: text.to_string(),
            links: Vec::new(),
            x,
            y,
            width: text.len() as f32 * 5.0,
            width_measured: false,
            ink_width: None,
            font_size: 10.0,
            font_name: "Helvetica".to_string(),
            is_bold: false,
            is_italic: false,
            is_struck: false,
            is_annotation: false,
            is_monospace: false,
            direction: TextSpan::LEFT_TO_RIGHT,
            letter_spacing: 0.0,
        }
    }

    /// A booktabs table: rules above, under the header, and under the last row.
    fn three_rule_table() -> (Vec<GraphicsLine>, Vec<TextSpan>) {
        let rules = vec![
            h(500.0, 100.0, 400.0),
            h(484.0, 100.0, 400.0),
            h(440.0, 100.0, 400.0),
        ];
        let spans = vec![
            span("Mineral", 105.0, 488.0),
            span("CEC", 300.0, 488.0),
            span("kaolinite", 105.0, 470.0),
            span("10", 300.0, 470.0),
            span("illite", 105.0, 458.0),
            span("30", 300.0, 458.0),
            span("humus", 105.0, 446.0),
            span("200", 300.0, 446.0),
        ];
        (rules, spans)
    }

    /// A table of marks: each column but the first has a mark in a line or two, and only the
    /// last line, the totals, has text in all of them. Up to a fifth of the lines may cross a
    /// gap between columns, and a column marked that seldom was taken for part of one.
    #[test]
    fn a_column_with_a_mark_in_few_rows_is_a_column() {
        let rules = vec![
            h(500.0, 100.0, 420.0),
            h(484.0, 100.0, 420.0),
            h(360.0, 100.0, 420.0),
        ];
        let columns = [200.0, 250.0, 300.0, 350.0, 400.0];
        let mut spans = vec![span("Species", 105.0, 488.0)];
        for (name, x) in ["East", "West", "Nord", "Sud", "Mid"]
            .into_iter()
            .zip(columns)
        {
            spans.push(span(name, x, 488.0));
        }
        for (row, at) in [0, 1, 0, 2, 0, 1, 3, 0, 4, 1].into_iter().enumerate() {
            let y = 474.0 - 10.0 * row as f32;
            spans.push(span("Veenia", 105.0, y));
            spans.push(span("x", columns[at], y));
        }
        spans.push(span("Number", 105.0, 368.0));
        for x in columns {
            spans.push(span("3", x, 368.0));
        }
        let found = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].column_count(), 6, "{found:?}");
    }

    /// Word draws a table's border in one piece per cell, with a joint a half point wide where
    /// two cells meet; the pieces end where the next begins. They are one rule, as drawn.
    #[test]
    fn a_rule_drawn_in_pieces_per_cell_is_one_rule() {
        let (_, spans) = three_rule_table();
        let rules: Vec<GraphicsLine> = [500.0, 484.0, 440.0]
            .into_iter()
            .flat_map(|y| [h(y, 100.0, 250.0), h(y, 250.0, 250.4), h(y, 250.4, 400.0)])
            .collect();
        let stacks = rule_stacks(&rules);
        assert_eq!(stacks.len(), 1, "{stacks:?}");
        assert_eq!((stacks[0].left_x, stacks[0].right_x), (100.0, 400.0));
        assert_eq!(grids(&stacks, &spans, &[]).len(), 1);
    }

    /// A journal draws the rules above and under a table twice, a few points apart. The strip
    /// between the two strokes holds no text and is not a band: counted as one, two of the four
    /// bands are empty and the stack reads as a chart's gridlines.
    #[test]
    fn a_rule_drawn_twice_a_few_points_apart_is_one_rule() {
        let rules = vec![
            h(500.0, 100.0, 400.0),
            h(497.2, 100.0, 400.0),
            h(484.0, 100.0, 400.0),
            h(440.0, 100.0, 400.0),
            h(437.2, 100.0, 400.0),
        ];
        let (_, spans) = three_rule_table();
        let stacks = rule_stacks(&rules);
        assert_eq!(stacks.len(), 1, "{stacks:?}");
        assert_eq!(stacks[0].ys.len(), 3, "{stacks:?}");
        let grids = grids(&stacks, &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        let (table, consumed) = super::super::lattice::build_table(&grids[0], &spans).unwrap();
        assert_eq!(consumed.len(), spans.len());
        assert_eq!(table.rows.len(), 4);
    }

    /// A double rule between the header and the body does not cut the table in two.
    #[test]
    fn a_double_rule_under_the_header_does_not_split_the_table() {
        let rules = vec![
            h(500.0, 100.0, 400.0),
            h(484.0, 100.0, 400.0),
            h(481.2, 100.0, 400.0),
            h(440.0, 100.0, 400.0),
        ];
        let (_, spans) = three_rule_table();
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        assert_eq!((grids[0].top_y, grids[0].bottom_y), (500.0, 440.0));
    }

    /// A column of text beside the table, its baselines a few points off the table's, must not
    /// pull a row of the table into the line above: the lines are the table's own, not the page's.
    #[test]
    fn text_beside_a_table_does_not_move_its_rows() {
        let (rules, mut spans) = three_rule_table();
        let mut aside = span("beside", 420.0, 462.0);
        aside.font_size = 12.0;
        spans.push(aside);
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        let (table, _) = super::super::lattice::build_table(&grids[0], &spans).unwrap();
        let first_column: Vec<String> =
            table.rows.iter().map(|r| r.cells[0].plain_text()).collect();
        assert_eq!(first_column, ["Mineral", "kaolinite", "illite", "humus"]);
    }

    /// A rule between records, each a short key and a description that wraps under its own first
    /// line: a glossary, a list of options. A band holds one line with text on both sides of the
    /// gap, the rest start to its right, so the band alone shows no column and the description
    /// lines read as long cells; the same gap in every band does show it. The row is the band.
    fn glossary() -> (Vec<GraphicsLine>, Vec<TextSpan>) {
        let rules = [500.0, 484.0, 452.0, 420.0, 388.0]
            .into_iter()
            .map(|y| h(y, 100.0, 460.0))
            .collect();
        let spans = vec![
            span("Option", 105.0, 488.0),
            span("Description", 250.0, 488.0),
            span("Accessibility", 105.0, 470.0),
            span(
                "Turns on the mode that lets you drive the page",
                250.0,
                470.0,
            ),
            span("from the keyboard only", 250.0, 458.0),
            span("Email", 105.0, 438.0),
            span("Reserved for future use and not yet working", 250.0, 438.0),
            span("in this release", 250.0, 426.0),
            span("Password", 105.0, 406.0),
            span("Use the Password tab to change your password", 250.0, 406.0),
            span("or reset it from the sign in page", 250.0, 394.0),
        ];
        (rules, spans)
    }

    #[test]
    fn records_ruled_apart_with_wrapped_descriptions_are_a_table() {
        let (rules, spans) = glossary();
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        let (table, consumed) = super::super::lattice::build_table(&grids[0], &spans).unwrap();
        assert_eq!(consumed.len(), spans.len());
        let rows: Vec<Vec<String>> = table
            .rows
            .iter()
            .map(|r| r.cells.iter().map(|c| c.plain_text()).collect())
            .collect();
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert_eq!(rows[0], ["Option", "Description"]);
        assert_eq!(rows[1][0], "Accessibility");
        assert!(
            rows[1][1].contains("drive the page") && rows[1][1].contains("keyboard only"),
            "{rows:?}"
        );
        assert_eq!(rows[3][0], "Password");
    }

    /// The same records inside a frame drawn round them, with no rule between the key and the
    /// description: the rules found one column, and a column whose cells hold paragraphs is text
    /// drawn in boxes, which the grid declines. The records are still a table. A frame that
    /// found columns of its own keeps the stack.
    #[test]
    fn records_in_a_frame_of_one_column_are_a_table_a_frame_of_two_keeps_them() {
        let (rules, spans) = glossary();
        let frame = |columns: &[f32]| LatticeGrid {
            top_y: 500.0,
            bottom_y: 388.0,
            left_x: 100.0,
            right_x: 460.0,
            row_bounds: vec![500.0, 484.0, 452.0, 420.0, 388.0],
            col_bounds: columns.to_vec(),
            rules: Vec::new(),
        };
        let stacks = rule_stacks(&rules);
        assert_eq!(grids(&stacks, &spans, &[frame(&[100.0, 460.0])]).len(), 1);
        assert!(grids(&stacks, &spans, &[frame(&[100.0, 200.0, 460.0])]).is_empty());
    }

    /// One boxed note with a label hanging beside its paragraph is drawn the same way, and is
    /// not a table: a record is evidence only in a run of them.
    #[test]
    fn a_single_labelled_paragraph_between_rules_is_not_a_table() {
        let rules = vec![h(500.0, 100.0, 460.0), h(430.0, 100.0, 460.0)];
        let spans = vec![
            span("NOTE", 105.0, 488.0),
            span(
                "Turns on the mode that lets you drive the page",
                250.0,
                488.0,
            ),
            span(
                "from the keyboard only and is meant for those",
                250.0,
                476.0,
            ),
            span("who cannot use a pointing device at all", 250.0, 464.0),
            span("and for nobody else on this release", 250.0, 452.0),
        ];
        assert!(grids(&rule_stacks(&rules), &spans, &[]).is_empty());
    }

    /// A chart's figures between its rules have a «key» and a «description» too, and no words.
    #[test]
    fn figures_ruled_apart_are_not_records() {
        let rules: Vec<GraphicsLine> = [500.0, 460.0, 420.0, 380.0]
            .into_iter()
            .map(|y| h(y, 100.0, 460.0))
            .collect();
        let spans = vec![
            span("32", 105.0, 488.0),
            span("37 20", 250.0, 488.0),
            span("40", 250.0, 476.0),
            span("30", 105.0, 448.0),
            span("17 21", 250.0, 448.0),
            span("46", 250.0, 436.0),
            span("20", 105.0, 408.0),
            span("38 22", 250.0, 408.0),
            span("19", 250.0, 396.0),
        ];
        assert!(grids(&rule_stacks(&rules), &spans, &[]).is_empty());
    }

    /// A row of three cells is a table of three columns, not a key and its description: reading
    /// it as two would run the last two together.
    #[test]
    fn a_row_of_three_cells_is_not_a_record() {
        let rules: Vec<GraphicsLine> = [500.0, 460.0, 420.0, 380.0]
            .into_iter()
            .map(|y| h(y, 100.0, 460.0))
            .collect();
        let spans = vec![
            span("Salt", 105.0, 480.0),
            span("Sea salt", 200.0, 480.0),
            span("Storms over the sea", 330.0, 480.0),
            span("and spray", 330.0, 468.0),
            span("Nitric acid", 105.0, 440.0),
            span("Lightning", 200.0, 440.0),
            span("Forest fires", 330.0, 440.0),
            span("and traffic", 330.0, 428.0),
            span("Heavy metals", 105.0, 400.0),
            span("Mining", 200.0, 400.0),
            span("Industry", 330.0, 400.0),
            span("and waste", 330.0, 388.0),
        ];
        // Whatever reads it, no grid of two columns.
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert!(grids.iter().all(|g| g.col_bounds.len() >= 4), "{grids:?}");
    }

    /// Paragraphs ruled apart that each start at the left are not records: no short key on its
    /// own, no gap the lines leave open.
    #[test]
    fn paragraphs_ruled_apart_are_not_records() {
        let rules: Vec<GraphicsLine> = [500.0, 460.0, 420.0, 380.0]
            .into_iter()
            .map(|y| h(y, 100.0, 460.0))
            .collect();
        let spans = vec![
            span(
                "Turns on the mode that lets you drive the page",
                105.0,
                480.0,
            ),
            span(
                "from the keyboard only and is meant for those",
                105.0,
                468.0,
            ),
            span(
                "who cannot use a pointing device at all today",
                105.0,
                440.0,
            ),
            span("and for nobody else on this release of it", 105.0, 428.0),
            span(
                "A third paragraph of ordinary running text here",
                105.0,
                400.0,
            ),
            span("and a fourth line that goes on and on", 105.0, 388.0),
        ];
        assert!(grids(&rule_stacks(&rules), &spans, &[]).is_empty());
    }

    /// A page's body set in two columns between a rule under the running head and one over the
    /// foot: the rules bound the page, the gutter is the gap no line crosses. Not a table.
    #[test]
    fn a_page_of_text_in_two_columns_between_two_rules_is_not_a_table() {
        // The rules run the width of the text, as a running head's and a foot's do.
        let rules = vec![h(740.0, 103.0, 545.0), h(60.0, 103.0, 545.0)];
        let line = |i: usize| -> [&'static str; 2] {
            // Narrow columns: a line of five or six words, short of a «long» cell.
            let words = [
                "the committee reviewed the proposal",
                "while members asked several questions",
                "and the chair summarised the points",
            ];
            [words[i % 3], words[(i + 1) % 3]]
        };
        let mut spans = Vec::new();
        for i in 0..16 {
            let y = 720.0 - i as f32 * 12.0;
            let [left, right] = line(i);
            spans.push(span(left, 105.0, y));
            spans.push(span(right, 355.0, y));
        }
        assert!(grids(&rule_stacks(&rules), &spans, &[]).is_empty());
    }

    /// The page's two columns with `lines` of text across the gutter under them: sixteen rows,
    /// then the lines of a caption.
    fn page_columns_with_lines_across(lines: &[&str]) -> Vec<TextSpan> {
        let words = [
            "the committee reviewed the proposal",
            "while members asked several questions",
            "and the chair summarised the points",
        ];
        let mut spans = Vec::new();
        for i in 0..16 {
            let y = 720.0 - i as f32 * 12.0;
            spans.push(span(words[i % 3], 105.0, y));
            spans.push(span(words[(i + 1) % 3], 355.0, y));
        }
        for (i, line) in lines.iter().enumerate() {
            spans.push(span(line, 105.0, 520.0 - i as f32 * 12.0));
        }
        spans
    }

    /// A caption set across both columns, a sentence a line, is the page's flow: it must not
    /// stretch the left column over the right and make the page a table.
    #[test]
    fn a_caption_across_the_gutter_does_not_make_a_page_of_columns_a_table() {
        let rules = vec![h(740.0, 103.0, 545.0), h(60.0, 103.0, 545.0)];
        let spans = page_columns_with_lines_across(&[
            "Figure 3 Cells were stained according to the protocol and then analysed",
            "on a flow cytometer with two bandpass filters for each of the dyes",
        ]);
        assert!(grids(&rule_stacks(&rules), &spans, &[]).is_empty());
    }

    /// `set_in_page_columns` over the page's columns with `lines` across the gutter.
    fn page_columns_read_as_text(lines: &[&str]) -> bool {
        spans_read_as_text(page_columns_with_lines_across(lines))
    }

    fn spans_read_as_text(spans: Vec<TextSpan>) -> bool {
        // A row per line of text: the spans at one height.
        let mut rows: Vec<TableRowData> = Vec::new();
        for s in spans {
            match rows.iter_mut().find(|r| r.y == s.y) {
                Some(row) => row.spans.push(s),
                None => rows.push(TableRowData {
                    y: s.y,
                    spans: vec![s],
                    sources: Vec::new(),
                }),
            }
        }
        let refs: Vec<&TableRowData> = rows.iter().collect();
        // The gutter between the columns sits at 317.5.
        set_in_page_columns(&refs, &[100.0, 317.5, 560.0], 100.0, 560.0)
    }

    /// Only a few lines a sentence long are the page's flow. A heading of a few words across the
    /// columns, or many lines across, still stretch the column they start in.
    #[test]
    fn only_a_few_sentence_lines_across_the_gutter_are_the_pages_flow() {
        let caption = "Figure 3 Cells were stained according to the protocol and then analysed";
        assert!(page_columns_read_as_text(&[]));
        assert!(page_columns_read_as_text(&[caption, caption]));
        // Three words, but long ones, set over the whole width of the columns.
        assert!(!page_columns_read_as_text(&[
            "Internationalization-and-localization Considerations-for-documentation Specifications-and-guidelines"
        ]));
        assert!(!page_columns_read_as_text(&[caption; 6]));
        // A tick label of a figure that overhangs the gutter by a few points is no caption line,
        // and does not keep the captions' lines from being left out.
        let mut spans = page_columns_with_lines_across(&[caption, caption]);
        spans.push(span("262,144", 290.0, 530.0));
        assert!(spans_read_as_text(spans));
    }

    /// A table of three columns with two columns of text ruled under it in the same frame: the
    /// text is not the table's last band, so its single gutter does not give the table its
    /// columns.
    #[test]
    fn two_columns_of_text_under_a_table_do_not_give_it_their_columns() {
        let rules = vec![
            h(500.0, 100.0, 545.0),
            h(484.0, 100.0, 545.0),
            h(380.0, 100.0, 545.0),
            h(180.0, 100.0, 545.0),
        ];
        let mut spans = vec![
            span("Feature", 105.0, 488.0),
            span("Alpha", 255.0, 488.0),
            span("Beta", 405.0, 488.0),
        ];
        for (i, row) in [("Pain", "Nil", "Yes"), ("Fields", "Scotoma", "Normal")]
            .iter()
            .enumerate()
        {
            let y = 470.0 - i as f32 * 36.0;
            spans.push(span(row.0, 105.0, y));
            spans.push(span(row.1, 255.0, y));
            spans.push(span(row.2, 405.0, y));
            spans.push(span("later", 105.0, y - 12.0));
            spans.push(span("on", 255.0, y - 12.0));
        }
        let lines = [
            "the committee reviewed the proposal",
            "while members asked several questions",
            "and the chair summarised the points",
        ];
        for i in 0..12 {
            let y = 360.0 - i as f32 * 12.0;
            spans.push(span(lines[i % 3], 105.0, y));
            spans.push(span(lines[(i + 1) % 3], 355.0, y));
        }
        let found = grids(&rule_stacks(&rules), &spans, &[]);
        let table = found
            .iter()
            .find(|g| g.top_y >= 484.0)
            .expect("the table above");
        assert_eq!(table.column_count(), 3, "{table:?}");
        assert!(table.bottom_y >= 380.0, "{table:?}");
    }

    /// Two wide columns of words beside narrow figures, a word or two a cell, stay a table.
    #[test]
    fn two_wide_columns_of_short_entries_stay_a_table() {
        let rules = vec![
            h(740.0, 100.0, 600.0),
            h(700.0, 100.0, 600.0),
            h(60.0, 100.0, 600.0),
        ];
        let mut spans = vec![span("Name", 105.0, 710.0), span("Role", 355.0, 710.0)];
        for i in 0..16 {
            let y = 688.0 - i as f32 * 12.0;
            spans.push(span("Alpha", 105.0, y));
            spans.push(span("Lead", 355.0, y));
        }
        assert_eq!(grids(&rule_stacks(&rules), &spans, &[]).len(), 1);
    }

    /// Rules a line of text can fit between stay apart: a table ruled between its rows.
    #[test]
    fn rules_a_line_of_text_apart_are_not_merged() {
        let rules: Vec<GraphicsLine> = [500.0, 488.0, 476.0, 464.0]
            .into_iter()
            .map(|y| h(y, 100.0, 400.0))
            .collect();
        assert_eq!(rule_stacks(&rules)[0].ys.len(), 4);
    }

    /// A contents list ruled between its entries is still a list: entries against page numbers
    /// that never go down.
    #[test]
    fn a_ruled_table_of_contents_is_not_a_table() {
        let rules: Vec<GraphicsLine> = [500.0, 480.0, 460.0, 440.0, 420.0]
            .into_iter()
            .map(|y| h(y, 100.0, 400.0))
            .collect();
        let entries = [
            ("Executive Summary", "4"),
            ("Legal Framework", "6"),
            ("Election Administration", "11"),
            ("Civil Society Engagement", "15"),
        ];
        let spans = |second: &[&str]| -> Vec<TextSpan> {
            entries
                .iter()
                .zip(second)
                .enumerate()
                .flat_map(|(i, ((name, _), value))| {
                    let y = 486.0 - i as f32 * 20.0;
                    [span(name, 105.0, y), span(value, 380.0, y)]
                })
                .collect()
        };
        let pages = spans(&["4", "6", "11", "15"]);
        assert!(grids(&rule_stacks(&rules), &pages, &[]).is_empty());
        // The same layout with words in the second column is a table.
        let words = spans(&["Annex", "Note", "Index", "Other"]);
        assert_eq!(grids(&rule_stacks(&rules), &words, &[]).len(), 1);
    }

    /// A header of two lines, the second with one cell, does not line up in columns by itself
    /// (the second line crosses no gap) but heads the table under it.
    #[test]
    fn a_two_line_header_with_a_sparse_second_line_stays_in_its_table() {
        let rules = vec![
            h(500.0, 100.0, 400.0),
            h(460.0, 100.0, 400.0),
            h(400.0, 100.0, 400.0),
        ];
        let spans = vec![
            span("Entry", 105.0, 488.0),
            span("Yield", 300.0, 488.0),
            span("cis:trans", 300.0, 474.0),
            span("alpha", 105.0, 448.0),
            span("71", 300.0, 448.0),
            span("beta", 105.0, 436.0),
            span("85", 300.0, 436.0),
            span("gamma", 105.0, 424.0),
            span("62", 300.0, 424.0),
        ];
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        assert_eq!(grids[0].top_y, 500.0);
        let (table, consumed) = super::super::lattice::build_table(&grids[0], &spans).unwrap();
        assert_eq!(consumed.len(), spans.len());
        let first: Vec<String> = table.rows[0].cells.iter().map(|c| c.plain_text()).collect();
        assert_eq!(first, ["Entry", "Yield"]);
    }

    /// A caption over a table is one run of text, not a header band.
    #[test]
    fn a_caption_over_a_ruled_table_is_not_its_header() {
        let (rules, spans) = three_rule_table();
        let mut rules = rules;
        rules.insert(0, h(540.0, 100.0, 400.0));
        let mut spans = spans;
        spans.push(span("Table 1", 105.0, 520.0));
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert!(grids.iter().all(|g| g.top_y <= 500.0), "{grids:?}");
    }

    /// Cultivars at the left of a group and their shares at its right, with a header that
    /// stands across both: a caption of eleven words in the first band crosses every gap of
    /// the table under it, and is not a label, so it closed them.
    fn grouped_shares(caption: &str) -> (Vec<GraphicsLine>, Vec<TextSpan>) {
        let rules = vec![
            h(520.0, 100.0, 500.0),
            h(484.0, 100.0, 500.0),
            h(380.0, 100.0, 500.0),
        ];
        let mut spans = vec![span(caption, 105.0, 506.0)];
        for (k, group) in [
            ("DISTRICT 10 (NORTHWEST)", 105.0),
            ("DISTRICT 40 (NORTH CENTRAL)", 300.0),
        ]
        .iter()
        .enumerate()
        {
            let _ = k;
            spans.push(span(group.0, group.1, 488.0));
        }
        for (r, (a, b, c, d)) in [
            ("Jagger", "23.0", "Jagger", "23.6"),
            ("TAM 107", "13.5", "2137", "16.0"),
            ("2137", "12.9", "Karl/Karl 92", "12.2"),
            ("Trego-HWWW", "7.5", "Dominator", "6.5"),
            ("AgriPro Thunderbolt", "4.3", "2163", "1.5"),
        ]
        .iter()
        .enumerate()
        {
            let y = 470.0 - r as f32 * 12.0;
            spans.push(span(a, 105.0, y));
            spans.push(span(b, 190.0, y));
            spans.push(span(c, 300.0, y));
            spans.push(span(d, 390.0, y));
        }
        (rules, spans)
    }

    #[test]
    fn a_caption_inside_the_first_band_does_not_close_the_columns_under_it() {
        let (rules, spans) = grouped_shares(
            "Table 4. Top wheat cultivars planted in Kansas by district and percent of acreage.",
        );
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        // The cultivar and its share are cells of their own in each group: four columns.
        assert_eq!(grids[0].column_count(), 4, "{:?}", grids[0].col_bounds);
        // The caption stays out of the grid.
        assert!(grids[0].top_y < 506.0, "{:?}", grids[0].top_y);
    }

    #[test]
    fn a_row_that_begins_like_a_caption_but_holds_cells_is_a_row() {
        let caption = |text: &str| TableRowData {
            y: 500.0,
            spans: vec![span(text, 105.0, 500.0)],
            sources: vec![0],
        };
        assert!(is_caption_row(&caption(
            "Table 4. Top wheat cultivars planted in Kansas"
        )));
        assert!(is_caption_row(&caption(
            "Figure S2: Sample composition by age and gender"
        )));
        assert!(!is_caption_row(&caption("Table 3")));
        assert!(!is_caption_row(&caption(
            "Tables of figures and data in the report body"
        )));
        assert!(!is_caption_row(&caption(
            "Mineral content of the soil in ten samples"
        )));
    }

    /// Rules with a real gap between them are two rules: two tables side by side, not one.
    #[test]
    fn rules_with_a_gap_between_them_stay_apart() {
        let rules: Vec<GraphicsLine> = [500.0, 440.0]
            .into_iter()
            .flat_map(|y| [h(y, 100.0, 240.0), h(y, 260.0, 400.0)])
            .collect();
        assert_eq!(rule_stacks(&rules).len(), 2);
    }

    #[test]
    fn a_table_ruled_only_across_is_a_grid() {
        let (rules, spans) = three_rule_table();
        let stacks = rule_stacks(&rules);
        assert_eq!(stacks.len(), 1);
        let grids = grids(&stacks, &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        let grid = &grids[0];
        assert_eq!((grid.row_count(), grid.column_count()), (4, 2));
        assert_eq!((grid.top_y, grid.bottom_y), (500.0, 440.0));

        let (table, consumed) = super::super::lattice::build_table(grid, &spans).unwrap();
        assert_eq!(consumed.len(), spans.len());
        let cells: Vec<Vec<String>> = table
            .rows
            .iter()
            .map(|r| r.cells.iter().map(|c| c.plain_text()).collect())
            .collect();
        assert_eq!(cells[0], ["Mineral", "CEC"]);
        assert_eq!(cells[3], ["humus", "200"]);
    }

    /// A table to fill in, ruled above and below: a header naming two columns, entries in the
    /// first, the second left blank.
    fn worksheet(header_gap: f32) -> (Vec<GraphicsLine>, Vec<TextSpan>) {
        let rules = vec![h(500.0, 100.0, 400.0), h(420.0, 100.0, 400.0)];
        let header = span("Added cation ", 105.0, 488.0);
        let second_x = 105.0 + header.width - 2.5 + header_gap;
        let spans = vec![
            header,
            span("Settling Rates of Floccules", second_x, 488.0),
            span("K+", 105.0, 474.0),
            span("Na+", 105.0, 462.0),
            span("Ca2+", 105.0, 450.0),
            span("Check", 105.0, 438.0),
        ];
        (rules, spans)
    }

    #[test]
    fn a_header_over_a_blank_column_is_a_worksheet_table() {
        // Nine points of ink-to-ink gap: under one em, over the column threshold -- but only
        // once the header cell's trailing space is not counted as ink.
        let (rules, spans) = worksheet(9.0);
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        assert_eq!((grids[0].row_count(), grids[0].column_count()), (5, 2));
        let (table, _) = super::super::lattice::build_table(&grids[0], &spans).unwrap();
        assert_eq!(
            table.to_csv(),
            "Added cation,Settling Rates of Floccules\r\nK+,\r\nNa+,\r\nCa2+,\r\nCheck,\r\n"
        );
    }

    #[test]
    fn a_header_over_a_column_of_sentences_is_not_a_worksheet() {
        let (rules, mut spans) = worksheet(9.0);
        spans[2].text = "Potassium settles slowly in the clay".to_string();
        spans[2].width = spans[2].text.len() as f32 * 5.0;
        assert!(grids(&rule_stacks(&rules), &spans, &[]).is_empty());
    }

    #[test]
    fn prose_between_two_rules_is_not_a_table() {
        let rules = vec![h(500.0, 100.0, 400.0), h(440.0, 100.0, 400.0)];
        let spans = vec![
            span(
                "A boxed note says something worth reading here",
                105.0,
                488.0,
            ),
            span("and goes on for another line of the same", 105.0, 476.0),
            span("paragraph before it ends.", 105.0, 464.0),
        ];
        assert!(grids(&rule_stacks(&rules), &spans, &[]).is_empty());
    }

    #[test]
    fn two_columns_of_prose_between_rules_are_not_a_table() {
        // A page's running head rule and footer rule bound both text columns; the gutter is
        // a gap down every line, but the cells are sentences.
        let rules = vec![h(760.0, 50.0, 550.0), h(60.0, 50.0, 550.0)];
        let mut spans = Vec::new();
        for i in 0..6 {
            let y = 700.0 - i as f32 * 12.0;
            spans.push(span(
                "the left column carries its own running text",
                55.0,
                y,
            ));
            spans.push(span("while the right column carries another one", 310.0, y));
        }
        assert!(grids(&rule_stacks(&rules), &spans, &[]).is_empty());
    }

    #[test]
    fn a_caption_between_two_tables_on_one_extent_splits_them() {
        // Two booktabs tables of the same width, the second one's caption between them.
        let mut rules = Vec::new();
        for y in [500.0, 484.0, 452.0, 400.0, 384.0, 352.0] {
            rules.push(h(y, 100.0, 400.0));
        }
        let mut spans = Vec::new();
        for (top, name) in [(500.0, "first"), (400.0, "second")] {
            spans.push(span("Name", 105.0, top - 12.0));
            spans.push(span("Value", 300.0, top - 12.0));
            spans.push(span(name, 105.0, top - 28.0));
            spans.push(span("1", 300.0, top - 28.0));
            spans.push(span("other", 105.0, top - 42.0));
            spans.push(span("2", 300.0, top - 42.0));
        }
        spans.push(span(
            "Table 2: The second table, measured the same way as the first one",
            105.0,
            430.0,
        ));
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        let bounds: Vec<(f32, f32)> = grids.iter().map(|g| (g.top_y, g.bottom_y)).collect();
        assert_eq!(bounds, [(500.0, 452.0), (400.0, 352.0)]);
    }

    #[test]
    fn rules_inside_a_ruled_grid_are_left_to_it() {
        let (rules, spans) = three_rule_table();
        let lattice = LatticeGrid {
            top_y: 510.0,
            bottom_y: 430.0,
            left_x: 90.0,
            right_x: 410.0,
            row_bounds: vec![510.0, 470.0, 430.0],
            col_bounds: vec![90.0, 250.0, 410.0],
            rules: Vec::new(),
        };
        assert!(grids(&rule_stacks(&rules), &spans, &[lattice]).is_empty());
    }

    #[test]
    fn short_strokes_and_single_rules_bound_nothing() {
        // An underline and a lone separator rule.
        let rules = vec![
            h(500.0, 100.0, 130.0),
            h(480.0, 100.0, 130.0),
            h(300.0, 50.0, 550.0),
        ];
        assert!(rule_stacks(&rules).is_empty());
    }

    #[test]
    fn a_charts_gridlines_are_not_a_table() {
        // Six gridlines of one extent; data labels sit in two of the five bands.
        let rules: Vec<GraphicsLine> = (0..6)
            .map(|i| h(500.0 - i as f32 * 20.0, 100.0, 400.0))
            .collect();
        let spans = vec![
            span("40", 150.0, 470.0),
            span("81", 250.0, 470.0),
            span("73", 350.0, 470.0),
            span("12", 150.0, 430.0),
            span("9", 250.0, 430.0),
        ];
        assert!(grids(&rule_stacks(&rules), &spans, &[]).is_empty());
    }

    /// Rows of figures, most of them without a word: what shows the table is its header. Without
    /// one, they may be a chart's values.
    #[test]
    fn rows_of_figures_under_a_header_that_names_them_are_a_table() {
        let rules = vec![
            h(500.0, 100.0, 420.0),
            h(484.0, 100.0, 420.0),
            h(400.0, 100.0, 420.0),
        ];
        let columns = [105.0, 180.0, 260.0, 340.0];
        let figures =
            (0..5).flat_map(|row| columns.map(|x| span("1.25", x, 472.0 - row as f32 * 16.0)));
        let mut spans: Vec<TextSpan> = figures.collect();
        assert!(grids(&rule_stacks(&rules[1..]), &spans, &[]).is_empty());
        for (x, name) in columns
            .into_iter()
            .zip(["Level", "Score", "Protein", "Total"])
        {
            spans.push(span(name, x, 488.0));
        }
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        assert_eq!((grids[0].row_count(), grids[0].column_count()), (6, 4));
    }

    /// Each time the names come again a table of its own begins.
    #[test]
    fn figures_under_names_that_come_again_are_not_one_table() {
        let rules = vec![h(500.0, 100.0, 420.0), h(340.0, 100.0, 420.0)];
        let columns = [105.0, 180.0, 260.0, 340.0];
        let block = |top: f32| {
            let names = columns
                .into_iter()
                .zip(["Date", "Score", "Protein", "Total"])
                .map(move |(x, name)| span(name, x, top));
            let figures = (1..5)
                .flat_map(move |row| columns.map(|x| span("1.25", x, top - row as f32 * 14.0)));
            names.chain(figures)
        };
        let one: Vec<TextSpan> = block(488.0).collect();
        assert_eq!(grids(&rule_stacks(&rules), &one, &[]).len(), 1);
        let two: Vec<TextSpan> = block(488.0).chain(block(414.0)).collect();
        assert!(grids(&rule_stacks(&rules), &two, &[]).is_empty());
    }

    #[test]
    fn a_grid_that_holds_several_is_not_a_table() {
        let grid = |top_y: f32, bottom_y: f32, left_x: f32, right_x: f32| LatticeGrid {
            top_y,
            bottom_y,
            left_x,
            right_x,
            row_bounds: vec![top_y, bottom_y],
            col_bounds: vec![left_x, right_x],
            rules: Vec::new(),
        };
        let page = grid(700.0, 200.0, 50.0, 500.0);
        let cut = |g: LatticeGrid| LatticeGrid {
            col_bounds: vec![g.left_x, 250.0, g.right_x],
            ..g
        };
        let (first, second) = (
            cut(grid(600.0, 500.0, 100.0, 450.0)),
            cut(grid(400.0, 300.0, 100.0, 450.0)),
        );
        assert_eq!(
            without_inner_grids(vec![page.clone(), first.clone(), second.clone()]),
            [first.clone(), second.clone()]
        );
        // Groups of the rows of one table, which has their columns.
        let table = cut(page.clone());
        assert_eq!(
            without_inner_grids(vec![table.clone(), first.clone(), second]),
            [table]
        );
        assert_eq!(
            without_inner_grids(vec![first.clone(), page.clone()]),
            [page]
        );
        // From the name over some columns of the first table down into the second.
        let across = grid(580.0, 350.0, 200.0, 450.0);
        assert_eq!(
            without_inner_grids(vec![first.clone(), across]),
            vec![first.clone()]
        );
        let beside = grid(620.0, 480.0, 300.0, 550.0);
        assert_eq!(
            without_inner_grids(vec![first.clone(), beside.clone()]),
            [first, beside]
        );
    }

    /// `Parental` spans the last three columns with a rule under it, and a rule of the same extent
    /// ends the table under them: two stacks, and one table.
    #[test]
    fn a_rule_under_a_header_over_some_columns_makes_no_table_of_its_own() {
        let rules = vec![
            h(516.0, 100.0, 420.0),
            h(500.0, 170.0, 420.0),
            h(484.0, 100.0, 420.0),
            h(404.0, 170.0, 420.0),
            h(400.0, 100.0, 420.0),
        ];
        let columns = [105.0, 180.0, 260.0, 340.0];
        let mut spans = vec![span("Parental", 250.0, 504.0)];
        for (x, name) in columns
            .into_iter()
            .zip(["Size", "Super", "Bangkok", "Arab"])
        {
            spans.push(span(name, x, 488.0));
        }
        for row in 0..5 {
            let y = 472.0 - row as f32 * 15.0;
            spans.push(span("BeL", columns[0], y));
            spans.extend(columns[1..].iter().map(|&x| span("1.25", x, y)));
        }
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        assert_eq!(grids[0].column_count(), 4);
    }

    #[test]
    fn one_row_drawn_across_the_column_gap_keeps_the_table() {
        // A producer drew `montmorillonite/smectite 100` as one run, across the gap every
        // other row leaves open between the columns.
        let rules = vec![h(500.0, 100.0, 400.0), h(400.0, 100.0, 400.0)];
        let mut spans = Vec::new();
        for (i, (name, value)) in [
            ("kaolinite", "10"),
            ("illite", "30"),
            ("vermiculite", "150"),
            ("humus", "200"),
            ("chlorite", "40"),
        ]
        .iter()
        .enumerate()
        {
            let y = 490.0 - i as f32 * 14.0;
            spans.push(span(name, 105.0, y));
            spans.push(span(value, 300.0, y));
        }
        let mut long = span("montmorillonite/smectite 100", 105.0, 410.0);
        long.width = 210.0;
        spans.push(long);
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(grids.len(), 1, "{grids:?}");
        assert_eq!((grids[0].row_count(), grids[0].column_count()), (6, 2));
    }

    /// A specification sheet: a group heading and a label that span the table, over a header and
    /// rows of three cells. The two spanning lines cross the gap between the first two columns,
    /// and in a table of nine lines one line may cross -- the heading rows used to close the
    /// column. Lines that are one run say nothing about where the columns are.
    fn specification_sheet(heading_rows: usize) -> Vec<TextSpan> {
        let mut spans = Vec::new();
        let mut y = 590.0;
        if heading_rows >= 1 {
            spans.push(span("GENERAL DESCRIPTION OF THE PRODUCT", 105.0, y));
            y -= 14.0;
        }
        if heading_rows >= 2 {
            spans.push(span("Wettable Powder Formulation", 105.0, y));
            y -= 14.0;
        }
        for (a, b, c) in [
            ("CHARACTERISTIC", "SPECIFICATION", "METHOD"),
            ("AI, as Methomyl", "87.5 - 92.5", "HPLC"),
            ("pH in water", "4.0 - 8.0", "pH-meter"),
            ("Appearance", "White", "Visual"),
        ] {
            y -= 12.0;
            spans.push(span(a, 105.0, y));
            spans.push(span(b, 230.0, y));
            spans.push(span(c, 340.0, y));
        }
        spans
    }

    #[test]
    fn headings_that_span_the_columns_do_not_close_a_column() {
        let rules = vec![h(610.0, 100.0, 450.0), h(400.0, 100.0, 450.0)];
        let spans = specification_sheet(2);
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert_eq!(grids.len(), 1);
        assert_eq!(
            grids[0].col_bounds.len(),
            4,
            "three columns: {:?}",
            grids[0].col_bounds
        );
    }

    #[test]
    fn rows_set_in_cells_are_what_open_a_column() {
        // Three rows in cells hold both gaps open; one spanning line is no veto.
        let rules = vec![h(610.0, 100.0, 450.0), h(400.0, 100.0, 450.0)];
        let one = grids(&rule_stacks(&rules), &specification_sheet(1), &[]);
        assert_eq!(one[0].col_bounds.len(), 4);
        // Without spanning lines nothing changed.
        let none = grids(&rule_stacks(&rules), &specification_sheet(0), &[]);
        assert_eq!(none[0].col_bounds.len(), 4);
    }

    #[test]
    fn lines_of_one_run_alone_do_not_make_columns() {
        // Only two rows are set in cells, among several that are one run: not enough to hold a
        // gap against the lines that cross it.
        let rules = vec![h(610.0, 100.0, 450.0), h(400.0, 100.0, 450.0)];
        let spans = vec![
            span("GENERAL DESCRIPTION", 105.0, 590.0),
            span("Wettable Powder Formulation", 105.0, 576.0),
            span("A long label across", 105.0, 562.0),
            span("one", 105.0, 548.0),
            span("left", 105.0, 520.0),
            span("right", 340.0, 520.0),
            span("second", 105.0, 508.0),
            span("pair", 340.0, 508.0),
        ];
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        assert!(
            grids.iter().all(|g| g.col_bounds.len() <= 3),
            "no third column from two rows: {:?}",
            grids.iter().map(|g| &g.col_bounds).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_paragraph_under_the_table_is_not_drawn_into_it() {
        // The relaxation is for labels and titles: lines of running text between the rules
        // still close the column they cross.
        let rules = vec![h(610.0, 100.0, 450.0), h(400.0, 100.0, 450.0)];
        let mut spans = specification_sheet(0);
        for (i, line) in [
            "Another way to represent the two rates of return measures is to draw a scatter graph",
            "We may visually observe how the two sets of rates of return move together by drawing",
        ]
        .iter()
        .enumerate()
        {
            spans.push(span(line, 105.0, 520.0 - i as f32 * 12.0));
        }
        let grids = grids(&rule_stacks(&rules), &spans, &[]);
        let cells: usize = grids.iter().map(|g| g.col_bounds.len()).sum();
        assert!(
            grids.is_empty() || cells <= 4,
            "paragraph lines must not become rows of a wider grid: {:?}",
            grids.iter().map(|g| &g.col_bounds).collect::<Vec<_>>()
        );
    }

    #[test]
    fn cells_set_absurdly_far_apart_are_profiled_in_bounded_bins() {
        let far = 1.0e30;
        let rows: Vec<TableRowData> = (0..3)
            .map(|i| {
                let y = 700.0 - 20.0 * i as f32;
                TableRowData {
                    y,
                    spans: vec![span("Name", 72.0, y), span("Value", far, y)],
                    sources: Vec::new(),
                }
            })
            .collect();
        let refs: Vec<&TableRowData> = rows.iter().collect();
        assert!(column_gaps(&refs).len() <= 1);
    }
}
