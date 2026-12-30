//! How many of a table's first rows are its header.
//!
//! A header is what stands over the columns: the title of the whole table, the names of groups of
//! columns and the names of the columns under them. What tells it from the rows below is what the
//! columns hold there: a column of figures has words over it.

use super::table_detector::is_figure;
use crate::model::{Table, TableCell};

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

    /// Whether one cell across the whole width is all the row has.
    fn is_title(&self, row: usize) -> bool {
        self.width > 1
            && self.texts(row).count() == 1
            && self.rows[row]
                .iter()
                .flatten()
                .any(|(cell, text)| !text.is_empty() && usize::from(cell.colspan) >= self.width)
    }

    /// Whether `row` names groups of columns that the row under it names one by one.
    fn names_groups(&self, row: usize) -> bool {
        let below = row + 1;
        !self.texts(below).any(is_value)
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

/// Whether a cell holds what a header does not: a figure, with a unit of a letter or two, or the
/// dash that stands for none. A year is no such figure, nor are the years from one to another --
/// they head a column as often as not.
fn is_value(text: &str) -> bool {
    if is_dash(text) {
        return true;
    }
    let is_year = |text: &str| {
        text.len() == 4
            && (text.starts_with("19") || text.starts_with("20"))
            && text.bytes().all(|b| b.is_ascii_digit())
    };
    text.split(|c: char| c.is_whitespace() || "-–/".contains(c))
        .any(|part| !is_year(part) && part.chars().any(|c| c.is_ascii_digit()))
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
    let titles = (0..rows).take_while(|&r| at.is_title(r)).count();
    if titles > 0 {
        let names = titles + 1 < rows
            && titles < MAX_ROWS
            && at.texts(titles).count() >= 2
            && !at.texts(titles).any(is_value)
            && (titles + 1..rows).any(|r| at.texts(r).any(is_value));
        return if names {
            titles + names_from(&at, titles)
        } else {
            1
        };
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
    // begin with a name and a colon are entries, whatever they hold.
    let is_entry = |r: usize| at.text(r, 0).ends_with(':');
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
                !over.is_empty() && !over.iter().any(|t| is_value(t) || stands_for_a_value(t))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TableRow;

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
