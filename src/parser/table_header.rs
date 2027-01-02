//! How many of a table's first rows are its header.
//!
//! A header is what stands over the columns: the title of the whole table, the names of groups of
//! columns and the names of the columns under them. What tells it from the rows below is what the
//! columns hold there: a column of figures has words over it.

use super::layout::TextSpan;
use super::table_detector::is_figure;
use crate::model::{Table, TableCell, TableRow};

/// The most rows a header has.
const MAX_ROWS: usize = 6;

/// What stands at each position of a table, a merged cell at its first one.
struct Positions<'a> {
    rows: Vec<Vec<Option<(&'a TableCell, String)>>>,
    width: usize,
}

impl<'a> Positions<'a> {
    fn of(table: &'a Table) -> Self {
        let width = table.column_count();
        let mut rows: Vec<Vec<Option<(&TableCell, String)>>> = Vec::new();
        // How many more rows the merged cells above reach down into each column.
        let mut covered = vec![0usize; width];
        for row in &table.rows {
            let mut slots = vec![None; width];
            let mut next = vec![0usize; width];
            for (left, &below) in next.iter_mut().zip(&covered) {
                *left = below.saturating_sub(1);
            }
            let mut at = 0;
            for cell in &row.cells {
                while at < width && covered[at] > 0 {
                    at += 1;
                }
                if at >= width {
                    break;
                }
                slots[at] = Some((cell, cell.plain_text().trim().to_string()));
                for _ in 0..cell.colspan.max(1) {
                    if at < width {
                        next[at] = next[at].max(usize::from(cell.rowspan).saturating_sub(1));
                        at += 1;
                    }
                }
            }
            covered = next;
            rows.push(slots);
        }
        Self { rows, width }
    }

    fn text(&self, row: usize, column: usize) -> &str {
        self.rows[row][column]
            .as_ref()
            .map_or("", |(_, text)| text.as_str())
    }

    fn texts(&self, row: usize) -> impl Iterator<Item = &str> {
        (0..self.width)
            .map(move |c| self.text(row, c))
            .filter(|t| !t.is_empty())
    }

    /// Whether one cell is all the row has, and the row can be the title of the table: of those of
    /// two columns only one that spans them.
    fn is_title(&self, row: usize) -> bool {
        self.width > 1
            && self.texts(row).count() == 1
            && self.rows[row].iter().flatten().any(|(cell, text)| {
                !text.is_empty() && (self.width > 2 || usize::from(cell.colspan) >= self.width)
            })
    }

    /// Whether `row` names groups of columns that the row under it names one by one.
    fn names_groups(&self, row: usize) -> bool {
        let below = row + 1;
        name_columns(self.texts(below))
            && self.rows[row].iter().enumerate().any(|(c, slot)| {
                slot.as_ref().is_some_and(|(cell, text)| {
                    let span = usize::from(cell.colspan);
                    span > 1
                        && span < self.width
                        && !text.is_empty()
                        && (c..(c + span).min(self.width))
                            .filter(|&under| !self.text(below, under).is_empty())
                            .count()
                            >= 2
                })
            })
    }
}

/// Whether the texts of a line can be the names of columns: no figures among them but those that
/// count -- three whole numbers or more, each as far from the one before (`1 | 2 | 3`,
/// `12 | 24 | 36`).
pub(super) fn name_columns<'a>(texts: impl Iterator<Item = &'a str>) -> bool {
    let figures: Option<Vec<i64>> = texts
        .filter(|text| is_value(text))
        .map(|text| text.parse().ok())
        .collect();
    figures.is_some_and(|n| {
        n.is_empty()
            || n.len() >= 3 && n[1] > n[0] && n.windows(2).all(|w| w[1] - w[0] == n[1] - n[0])
    })
}

/// Whether a cell holds what a header does not: a figure, with a unit of a letter or two, or the
/// dash that stands for none. A year is no such figure, nor are the years from one to another --
/// they head a column as often as not.
pub(super) fn is_value(text: &str) -> bool {
    if is_dash(text) {
        return true;
    }
    let is_year = |text: &str| {
        text.len() == 4
            && (text.starts_with("19") || text.starts_with("20"))
            && text.bytes().all(|b| b.is_ascii_digit())
    };
    text.split(|c: char| c.is_whitespace() || "-–/".contains(c))
        .any(|part| {
            // `P1` and `Q3` are names, not figures with a unit.
            let figure = part.find(|c: char| c.is_ascii_digit());
            !is_year(part)
                && figure.is_some_and(|at| !part[..at].ends_with(|c: char| c.is_ascii_alphabetic()))
        })
        && text.chars().filter(|c| c.is_alphabetic()).count() <= 2
}

fn is_dash(text: &str) -> bool {
    matches!(text, "-" | "–" | "—")
}

/// Whether a cell says that there is no figure, answers in a word where others have one, or goes
/// on after an amount (`3,854 (14,099 from abroad)`).
fn stands_for_a_value(text: &str) -> bool {
    const WORDS: [&str; 12] = [
        "n/a", "na", "none", "nil", "n/m", "nm", "*", "x", "yes", "no", "included", "$",
    ];
    WORDS.contains(&text.to_lowercase().as_str())
        || text.split_whitespace().next().is_some_and(|first| {
            is_figure(first) && first.trim_end_matches([',', '.']).contains([',', '.'])
        })
}

/// How many of the first rows of `table` are its header. A table of one row has none; any other
/// has one at least, since a table without a heading row cannot be told from one with it.
pub(super) fn header_rows(table: &Table) -> usize {
    let at = Positions::of(table);
    let rows = at.rows.len();
    if rows < 2 || at.width == 0 {
        return usize::from(rows > 1);
    }

    // Titles over the whole table are part of its header where the names of columns follow.
    let blank = |r: usize| at.texts(r).next().is_none();
    let titles = (0..rows)
        .take_while(|&r| at.is_title(r) || r > 0 && blank(r))
        .count();
    if titles > 0 {
        let names = titles + 1 < rows
            && titles < MAX_ROWS
            && at.texts(titles).count() >= 2
            && name_columns(at.texts(titles))
            && (titles + 1..rows).any(|r| at.texts(r).any(is_value));
        if names {
            return titles + names_from(&at, titles);
        }
        if at.rows[0].iter().flatten().count() == 1 {
            return 1;
        }
    }
    names_from(&at, 0)
}

/// How many rows from `first` on name the columns, one at least.
fn names_from(at: &Positions, first: usize) -> usize {
    let rows = at.rows.len() - first;
    if rows < 3 {
        return 1;
    }
    let mut header = 1;
    while header < MAX_ROWS && header + 1 < rows && at.names_groups(first + header - 1) {
        header += 1;
    }
    // A merged cell that begins in the header ends in it.
    let deepest = at.rows[first]
        .iter()
        .flatten()
        .map(|(cell, _)| usize::from(cell.rowspan))
        .max()
        .unwrap_or(1);
    if deepest <= MAX_ROWS && deepest < rows {
        header = header.max(deepest);
    }
    // The rows that have words in the columns that hold figures from there on. Rows that each
    // begin with a name and a colon are entries, whatever they hold; so is a row that has the
    // number of a line before its words, and one with a word that a row below has too.
    let is_entry = |r: usize| at.text(r, 0).ends_with(':');
    let is_numbered = |r: usize| is_value(at.text(r, 0)) && !name_columns(at.texts(r));
    let recurs_from = |k: usize, text: &str| {
        (first + k..first + rows).any(|r| at.texts(r).any(|below| below == text))
    };
    let over_figures = (header + 1..=MAX_ROWS.min(rows / 2)).rev().find(|&k| {
        let figures: Vec<usize> = (1..at.width)
            .filter(|&c| {
                let texts: Vec<&str> = (first + k..first + rows)
                    .map(|r| at.text(r, c))
                    .filter(|t| !t.is_empty())
                    .collect();
                let values = texts.iter().filter(|t| is_value(t)).count();
                let figures = texts.iter().filter(|t| is_value(t) && !is_dash(t)).count();
                texts.len() >= 2 && values * 10 >= texts.len() * 7 && figures * 2 >= values
            })
            .collect();
        !(first..first + k).all(is_entry)
            && (first + 1..first + k).all(|r| {
                let over: Vec<&str> = figures
                    .iter()
                    .map(|&c| at.text(r, c))
                    .filter(|t| !t.is_empty())
                    .collect();
                !over.is_empty()
                    && !is_numbered(r)
                    && !over
                        .iter()
                        .any(|t| is_value(t) || stands_for_a_value(t) || recurs_from(k, t))
            })
    });
    over_figures.unwrap_or(header)
}

/// Mark the header of `table` on it and on its rows.
pub(super) fn mark(table: &mut Table) {
    let header = header_rows(table);
    table.header_rows = u8::try_from(header).unwrap_or(u8::MAX);
    for (r, row) in table.rows.iter_mut().enumerate() {
        row.is_header = r < header;
    }
}

/// The room the text of a cell takes on its line, from its left edge to its right one.
pub(super) type Extent = Option<(f32, f32)>;

/// The room `spans` take together.
pub(super) fn extent<'a>(spans: impl IntoIterator<Item = &'a TextSpan>) -> Extent {
    spans
        .into_iter()
        .filter(|s| !s.text.trim().is_empty())
        .map(TextSpan::ink_extent)
        .reduce(|(l, r), (left, right)| (l.min(left), r.max(right)))
}

/// Give each name of a group of columns in the header of `table` the columns it names.
///
/// Where no rule says which columns a name stands over, its place does: it is centred over them.
/// Or it stands on a rule as long as they are wide: `bars` has the ends of the rules under each row,
/// and `None` for a row that rules divide. A row with a merged cell is left as it is. `extents` has
/// the room each cell's text takes, row by row.
pub(super) fn span_group_names(
    table: &mut Table,
    bars: &[Option<Vec<(f32, f32)>>],
    extents: &[Vec<Extent>],
) {
    /// How far the middle of a name may lie from the middle of its columns.
    const OFF_CENTRE: f32 = 4.0;
    let header = usize::from(table.header_rows);
    let width = table.column_count();
    let middle = |(left, right): (f32, f32)| (left + right) / 2.0;
    for r in 0..header.saturating_sub(1) {
        let bars = match bars.get(r) {
            Some(None) => continue,
            Some(Some(bars)) => bars.as_slice(),
            None => &[],
        };
        let merged = |cell: &TableCell| cell.colspan > 1 || cell.rowspan > 1;
        if table.rows[r].cells.len() != width || table.rows[r].cells.iter().any(merged) {
            continue;
        }
        let named = |c: usize| extents[r + 1..header].iter().any(|row| row[c].is_some());
        // The room of columns `from..=to`, by their names and by all that stands in them.
        let room = |from: usize, to: usize, rows: std::ops::Range<usize>| {
            extents[rows]
                .iter()
                .flat_map(|row| row[from..=to].iter().flatten().copied())
                .reduce(|(l, r), (left, right)| (l.min(left), r.max(right)))
        };
        let off = |name: f32, from: usize, to: usize| {
            [header, extents.len()]
                .into_iter()
                .filter_map(|end| room(from, to, r + 1..end))
                .map(|room| (middle(room) - name).abs())
                .fold(f32::MAX, f32::min)
        };
        // The one name of a row is over all the columns it is centred over, not over the few in
        // their midst that it is as well centred over.
        let is_alone = extents[r].iter().flatten().count() == 1;
        let mut groups: Vec<(usize, usize, usize)> = Vec::new();
        let mut free = 0;
        for c in 0..width {
            let Some((left, right)) = extents[r][c] else {
                continue;
            };
            let name = middle((left, right));
            let next = (c + 1..width)
                .find(|&k| extents[r][k].is_some())
                .unwrap_or(width);
            // The columns over the rule the name stands on, unless it is under the whole table.
            let on_bar = bars
                .iter()
                .filter(|bar| bar.0 <= left + 1.0 && bar.1 >= right - 1.0)
                .find_map(|bar| {
                    let over = |&k: &usize| {
                        room(k, k, r + 1..extents.len())
                            .is_some_and(|room| middle(room) > bar.0 && middle(room) < bar.1)
                    };
                    let from = (0..width).find(over)?;
                    let to = (0..width).rev().find(over)?;
                    (from >= free && from <= c && to >= c && to < next && to - from + 1 < width)
                        .then_some((from, to))
                });
            if let Some((from, to)) = on_bar {
                if from < to {
                    groups.push((from, c, to));
                }
                free = to + 1;
                continue;
            }
            let group = (free..=c)
                .rev()
                .flat_map(|from| (c..next).map(move |to| (from, to)))
                .filter(|&(from, to)| from < to && (from..=to).all(named))
                .map(|(from, to)| (off(name, from, to), from, to))
                .filter(|&(off, ..)| off <= OFF_CENTRE)
                .min_by(|a, b| {
                    let width = |g: &(f32, usize, usize)| match is_alone && g.1 > 0 {
                        true => g.2 - g.1,
                        false => 0,
                    };
                    width(b).cmp(&width(a)).then(a.0.total_cmp(&b.0))
                });
            match group {
                // A name as well centred over its own column is that column's.
                Some((_, from, to)) if off(name, c, c) > OFF_CENTRE => {
                    groups.push((from, c, to));
                    free = to + 1;
                }
                _ => free = c + 1,
            }
        }
        let cells = &mut table.rows[r].cells;
        for &(from, at, to) in groups.iter().rev() {
            let mut name = cells[at].clone();
            name.colspan = u8::try_from(to - from + 1).unwrap_or(u8::MAX);
            cells.splice(from..=to, [name]);
        }
    }
}

/// Drop the rows with nothing in them between the rows of the header of `table`, room left under
/// its title.
pub(super) fn drop_blank_rows(table: &mut Table) {
    let header = usize::from(table.header_rows);
    let reaches_down = |row: &TableRow| row.cells.iter().any(|cell| cell.rowspan > 1);
    if table.rows[..header].iter().any(reaches_down) {
        return;
    }
    for r in (1..header).rev() {
        if table.rows[r].cells.iter().all(TableCell::is_empty) {
            table.rows.remove(r);
            table.header_rows -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: &[&[&str]]) -> Table {
        let mut table = Table::new();
        for row in rows {
            // `text>2` spans two columns, `text^2` two rows.
            let cells = row.iter().map(|cell| {
                let (cell, down) = cell.split_once('^').unwrap_or((cell, "1"));
                let (cell, across) = cell.split_once('>').unwrap_or((cell, "1"));
                let mut made = TableCell::text(cell);
                made.colspan = across.parse().unwrap();
                made.rowspan = down.parse().unwrap();
                made
            });
            table.add_row(TableRow::new(cells.collect()));
        }
        table
    }

    #[test]
    fn rows_of_words_over_columns_of_figures_are_the_header() {
        let t = table(&[
            &["", "Average", "Shares That May"],
            &["", "Price Paid", "Yet Be Purchased"],
            &["Periods", "Per Share", "Under the Plans"],
            &["June", "$ 203.4", "1,024"],
            &["July", "$ 211.9", "998"],
            &["August", "$ 229.0", "870"],
        ]);
        assert_eq!(header_rows(&t), 3);
    }

    #[test]
    fn years_from_one_to_another_head_columns() {
        let t = table(&[
            &["Country", "", "", "Inflows"],
            &["", "2000-2004", "2004–2009", "in 2020"],
            &["Cambodia", "7.5%", "-0.7%", "1,272"],
            &["Indonesia", "9.4%", "29.5%", "9,651"],
            &["Vietnam", "5.1%", "8.8%", "7,002"],
        ]);
        assert_eq!(header_rows(&t), 2);
    }

    #[test]
    fn names_of_groups_and_the_names_under_them_are_the_header() {
        let t = table(&[
            &["Symbol^2", "Millimeters>2", "Inches>2"],
            &["Min.", "Max.", "Min.", "Max."],
            &["A", "0.700", "0.800", "0.028", "0.031"],
        ]);
        assert_eq!(header_rows(&t), 2);
    }

    #[test]
    fn a_title_over_the_names_of_columns_is_in_the_header() {
        let t = table(&[
            &["Thermal characteristics>3"],
            &["Parameter", "Typ", "Max"],
            &["Junction to case", "1.2", "1.5"],
        ]);
        assert_eq!(header_rows(&t), 2);
    }

    #[test]
    fn a_title_in_the_first_cell_and_names_with_numbers_are_the_header() {
        let t = table(&[
            &["Base rate", "", "", ""],
            &["Form", "P1", "P2", "P3"],
            &["A", "396.7", "51.8", "101.1"],
            &["B", "426.5", "55.7", "108.8"],
        ]);
        assert_eq!(header_rows(&t), 2);
    }

    #[test]
    fn room_under_a_title_is_no_row_of_the_header() {
        let mut t = table(&[
            &["Issued before 2000>2"],
            &[">2"],
            &["Age", "Rate"],
            &["65", "$195.70"],
            &["66", "$201.40"],
        ]);
        mark(&mut t);
        assert_eq!(t.header_rows, 3);
        drop_blank_rows(&mut t);
        assert_eq!((t.header_rows, t.rows.len()), (2, 4));
        assert_eq!(t.rows[1].cells[0].plain_text(), "Age");
    }

    #[test]
    fn columns_named_by_counting_under_the_name_of_their_group_are_the_header() {
        let t = table(&[
            &["", "Number of families>4"],
            &["Limit", "1", "2", "3", "4"],
            &["$100,000", "-", "-", "-", "-"],
            &["$200,000", "$11.00", "$19.00", "$24.00", "$29.00"],
        ]);
        assert_eq!(header_rows(&t), 2);
    }

    #[test]
    fn a_first_entry_without_figures_is_not_in_the_header() {
        // A word stands where the rows below have a number, and further down again.
        let t = table(&[
            &["Form", "Number", "File"],
            &["Auto policy", "standard", "standard"],
            &["Driver exclusion", "515A", "standard"],
            &["Rental", "523C", "standard"],
            &["Towing", "524A", "standard"],
            &["Misrepresentation", "77", "107794"],
        ]);
        assert_eq!(header_rows(&t), 1);
        // The lines are numbered from the first one on, and a year is not taken for a figure.
        let t = table(&[
            &["Line", "Type of data", "Most recent year"],
            &["(0)", "Calendar year", "2015"],
            &["(1)", "Claims outstanding", "5"],
            &["(2)", "Claims during the year", "8"],
            &["(3)", "Claims closed", "6"],
            &["(4)", "Unearned premiums", "$215,444"],
        ]);
        assert_eq!(header_rows(&t), 1);
    }

    #[test]
    fn the_name_of_a_group_of_rows_is_not_in_the_header() {
        let t = table(&[
            &["", "2025", "2024"],
            &["Assets", "", ""],
            &["Cash", "1,200", "1,100"],
            &["Stock", "310", "290"],
        ]);
        assert_eq!(header_rows(&t), 1);
        let t = table(&[
            &["Fee", "First", "Second"],
            &["Fuel", "n/a", "n/a"],
            &["Toll", "12.00", "14.00"],
            &["Ferry", "30.00", "31.00"],
        ]);
        assert_eq!(header_rows(&t), 1);
    }

    #[test]
    fn entries_over_a_column_of_figures_are_not_the_header() {
        let t = table(&[
            &["Appearance:", "dark green powder"],
            &["Name:", "ferric chloride"],
            &["Weight:", "162.20"],
            &["Density:", "2.90"],
        ]);
        assert_eq!(header_rows(&t), 1);
        let t = table(&[
            &["", "(£)"],
            &["Orthodontics", "3,854 (14,099 from abroad)"],
            &["Surgery", "3,000"],
            &["Oral health", "3,244"],
        ]);
        assert_eq!(header_rows(&t), 1);
        // A column of dashes is no column of figures.
        let t = table(&[
            &["Title", "Symbol"],
            &["Common stock", "ABCD"],
            &["Notes due 2025", "—"],
            &["Notes due 2027", "—"],
        ]);
        assert_eq!(header_rows(&t), 1);
    }

    /// The rows of a table as `(text, left, right)`, an empty text for an empty cell.
    fn spanned(header_rows: u8, rows: &[&[(&str, f32, f32)]]) -> Vec<Vec<(String, u8)>> {
        let texts: Vec<Vec<&str>> = rows
            .iter()
            .map(|row| row.iter().map(|cell| cell.0).collect())
            .collect();
        let texts: Vec<&[&str]> = texts.iter().map(Vec::as_slice).collect();
        let mut table = table(&texts);
        table.header_rows = header_rows;
        let extents: Vec<Vec<Extent>> = rows
            .iter()
            .map(|row| {
                let extent =
                    |&(text, l, r): &(&str, f32, f32)| (!text.is_empty()).then_some((l, r));
                row.iter().map(extent).collect()
            })
            .collect();
        span_group_names(&mut table, &[], &extents);
        let cells = |row: &TableRow| {
            let cells = row.cells.iter();
            cells.map(|c| (c.plain_text(), c.colspan)).collect()
        };
        table.rows[..1].iter().map(cells).collect()
    }

    /// The one name of a row is over all its columns, not over those in their midst.
    #[test]
    fn a_name_alone_takes_all_the_columns_it_is_centred_over() {
        let rows = spanned(
            2,
            &[
                &[
                    ("", 0.0, 0.0),
                    ("", 0.0, 0.0),
                    ("Year", 185.0, 215.0),
                    ("", 0.0, 0.0),
                    ("", 0.0, 0.0),
                ],
                &[
                    ("Item", 10.0, 30.0),
                    ("2007", 100.0, 120.0),
                    ("2006", 160.0, 180.0),
                    ("2005", 220.0, 240.0),
                    ("2004", 280.0, 300.0),
                ],
                &[
                    ("Sales", 10.0, 40.0),
                    ("7", 110.0, 120.0),
                    ("6", 170.0, 180.0),
                    ("5", 230.0, 240.0),
                    ("4", 290.0, 300.0),
                ],
            ],
        );
        assert_eq!(rows[0], [(String::new(), 1), ("Year".to_string(), 4)]);
    }

    #[test]
    fn a_name_centred_over_columns_spans_them() {
        const NONE: (&str, f32, f32) = ("", 0.0, 0.0);
        let names = [
            ("Item", 10.0, 30.0),
            ("Units", 100.0, 120.0),
            ("Price", 140.0, 160.0),
            ("Units", 200.0, 220.0),
            ("Price", 240.0, 260.0),
        ];
        let figures = [
            ("Bolt", 10.0, 30.0),
            ("12", 110.0, 120.0),
            ("0.40", 142.0, 160.0),
            ("9", 215.0, 220.0),
            ("0.35", 242.0, 260.0),
        ];
        // Whichever of its columns the text of a name begins in.
        let first = spanned(
            2,
            &[
                &[
                    NONE,
                    ("2024", 120.0, 140.0),
                    NONE,
                    NONE,
                    ("2023", 221.0, 241.0),
                ],
                &names,
                &figures,
            ],
        );
        let cell = |text: &str, span| (text.to_string(), span);
        assert_eq!(first, [[cell("", 1), cell("2024", 2), cell("2023", 2)]]);

        // Over its own column a name is that column's, and a column without a name is no one's.
        let own = spanned(
            2,
            &[
                &[NONE, ("Sold", 101.0, 119.0), NONE, NONE, NONE],
                &names,
                &figures,
            ],
        );
        assert!(own[0].iter().all(|(_, span)| *span == 1), "{own:?}");
    }

    #[test]
    fn a_table_of_words_has_one_heading_row() {
        let t = table(&[
            &["Name", "Role"],
            &["Reader", "opens the file"],
            &["Writer", "closes it"],
        ]);
        assert_eq!(header_rows(&t), 1);
        assert_eq!(header_rows(&table(&[&["only", "row"]])), 0);
    }
}
