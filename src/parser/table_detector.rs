//! Table detection using text position analysis (Stream mode algorithm).
//!
//! Inspired by Camelot's Stream mode, this module detects tables by analyzing
//! text alignment patterns without relying on graphical lines.

use std::collections::BTreeMap;

use crate::hyphen::HYPHENS;
use crate::model::{Table, TableCell, TableRow};

use super::column_text::ColumnText;
use super::layout::{opens_with_signed_number, should_insert_space_between, TextSpan};

/// A detected table region with its content.
#[derive(Debug, Clone)]
pub struct DetectedTable {
    /// Starting Y coordinate (top of table, in PDF coords)
    pub top_y: f32,
    /// Ending Y coordinate (bottom of table)
    pub bottom_y: f32,
    /// Left X boundary
    pub left_x: f32,
    /// Right X boundary
    pub right_x: f32,
    /// Detected column boundaries (X coordinates)
    pub columns: Vec<f32>,
    /// Rows of text spans grouped by Y position
    pub rows: Vec<TableRowData>,
    /// Confidence score (0.0 - 1.0) for this table detection
    pub confidence: f32,
}

/// A row of text spans in a table.
#[derive(Debug, Clone)]
pub struct TableRowData {
    /// Y position of this row
    pub y: f32,
    /// Spans in this row, sorted by X
    pub spans: Vec<TextSpan>,
    /// Indices, into the spans the rows were grouped from, of every span this row
    /// holds — including marks folded into a span's text — so a table consumes
    /// exactly what it took, whatever became of the text.
    pub sources: Vec<usize>,
}

/// Which reading-order group each span falls in — XY-Cut over the spans a table detector
/// is given, the same partition the page's text is later read in.
struct ColumnContext {
    groups: Vec<Vec<usize>>,
    group_of: Vec<usize>,
    config: super::xycut::XyCutConfig,
}

impl ColumnContext {
    fn of(spans: &[TextSpan]) -> Self {
        let blocks = super::layout::xycut_blocks(spans);
        let config = super::layout::xycut_config(spans);
        let groups = super::xycut::xycut_partition(&blocks, &config).groups;
        let mut group_of = vec![0; spans.len()];
        for (g, members) in groups.iter().enumerate() {
            for &i in members {
                group_of[i] = g;
            }
        }
        ColumnContext {
            groups,
            group_of,
            config,
        }
    }

    /// The boundary between two reading flows that `rows` reach across, if they do: the
    /// rows draw on two reading-order groups or more, and those groups, taken whole, divide
    /// into two flows side by side — two columns of running text, or text and a strip of
    /// letters stacked in its margin ([`super::xycut::reading_boundary`]). A region read as
    /// two flows is never also taken for one table. A table XY-Cut splits at a wide channel
    /// between its own columns does not qualify: its groups hold cells, not lines of text.
    fn boundary_straddled_by(&self, rows: &[TableRowData], spans: &[TextSpan]) -> Option<f32> {
        let touched: std::collections::BTreeSet<usize> = rows
            .iter()
            .flat_map(|r| r.sources.iter())
            .map(|&i| self.group_of[i])
            .collect();
        if touched.len() < 2 {
            return None;
        }
        let members: Vec<TextSpan> = touched
            .iter()
            .flat_map(|&g| self.groups[g].iter().map(|&i| spans[i].clone()))
            .collect();
        let blocks = super::layout::xycut_blocks(&members);
        super::xycut::reading_boundary(&blocks, &self.config)
    }
}

/// Table detector configuration.
#[derive(Debug, Clone)]
pub struct TableDetectorConfig {
    /// Minimum number of rows to consider as table
    pub min_rows: usize,
    /// Minimum number of columns to consider as table
    pub min_columns: usize,
    /// The most columns taken without a further look: above this they may be the words of lines,
    /// and the rows have to fill them as those of a grid do
    pub max_columns: usize,
    /// Y tolerance for grouping spans into rows (fraction of font size)
    pub y_tolerance_factor: f32,
    /// Minimum column alignment ratio (0.0-1.0)
    pub min_alignment_ratio: f32,
    /// Minimum gap between columns (points)
    pub min_column_gap: f32,
}

impl Default for TableDetectorConfig {
    fn default() -> Self {
        Self {
            min_rows: 2,
            min_columns: 2,
            max_columns: 10,
            y_tolerance_factor: 0.4,
            min_alignment_ratio: 0.3,
            min_column_gap: 20.0, // Increased from 15 to prevent splitting within cells
        }
    }
}

/// Check if any span in the slice contains CJK characters.
fn has_cjk_text(spans: &[TextSpan]) -> bool {
    spans.iter().any(|s| {
        s.text.chars().any(|c| {
            matches!(c,
                // CJK Radicals Supplement through CJK Unified Ideographs (covers CJK, Kana, Bopomofo, etc.)
                '\u{2E80}'..='\u{9FFF}' |
                // CJK Compatibility Ideographs
                '\u{F900}'..='\u{FAFF}' |
                // Hangul Syllables
                '\u{AC00}'..='\u{D7AF}' |
                // Halfwidth and Fullwidth Forms
                '\u{FF00}'..='\u{FFEF}'
            )
        })
    })
}

/// Detects tables in a list of text spans.
pub struct TableDetector {
    config: TableDetectorConfig,
}

impl TableDetector {
    /// Create a new table detector with default configuration.
    pub fn new() -> Self {
        Self {
            config: TableDetectorConfig::default(),
        }
    }

    /// Create a new table detector with custom configuration.
    pub fn with_config(config: TableDetectorConfig) -> Self {
        Self { config }
    }

    /// Return the effective minimum column gap, adjusted upward for CJK text.
    ///
    /// CJK characters are fullwidth (~font_size wide), so gaps between characters
    /// within a single cell can look like column separators with the default threshold.
    fn effective_min_column_gap(&self, spans: &[TextSpan]) -> f32 {
        if has_cjk_text(spans) {
            let median_font = if spans.is_empty() {
                12.0
            } else {
                let mut sizes: Vec<f32> = spans.iter().map(|s| s.font_size).collect();
                sizes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                sizes[sizes.len() / 2]
            };
            // CJK chars are fullwidth (~font_size wide), so require larger gaps
            (median_font * 1.5).max(self.config.min_column_gap)
        } else {
            self.config.min_column_gap
        }
    }

    /// Detect tables in the given spans.
    ///
    /// Returns detected tables and the spans that were NOT part of tables.
    pub fn detect(&self, spans: Vec<TextSpan>) -> (Vec<DetectedTable>, Vec<TextSpan>) {
        self.detect_around(spans, &[])
    }

    /// [`detect`](Self::detect) for text that ruled tables were taken out of. A height in `cuts`
    /// is one such a table stood at with nothing beside it: no line of text joins a table across it.
    pub(crate) fn detect_around(
        &self,
        spans: Vec<TextSpan>,
        cuts: &[f32],
    ) -> (Vec<DetectedTable>, Vec<TextSpan>) {
        log::debug!("TableDetector: starting with {} spans", spans.len());

        if spans.len() < self.config.min_rows * self.config.min_columns {
            log::debug!(
                "TableDetector: not enough spans ({} < {})",
                spans.len(),
                self.config.min_rows * self.config.min_columns
            );
            return (vec![], spans);
        }

        // Step 1: Group spans into rows by Y position
        let rows = self.group_into_rows(&spans);
        log::debug!("TableDetector: grouped into {} rows", rows.len());

        if rows.len() < self.config.min_rows {
            log::debug!(
                "TableDetector: not enough rows ({} < {})",
                rows.len(),
                self.config.min_rows
            );
            return (vec![], spans);
        }

        // Step 2: Detect column boundaries from text edges
        let columns = self.detect_columns(&rows);
        log::debug!(
            "TableDetector: detected {} columns at positions: {:?}",
            columns.len(),
            columns
        );

        // Step 3: Find table regions — contiguous rows aligned with the page-wide
        // columns, plus runs of multi-span rows those columns miss. A table that fills
        // a small part of the page never contributes enough edges to page-wide
        // columns; its own rows are judged on their own columns in step 4.
        let mut table_regions = if columns.len() >= self.config.min_columns {
            self.find_table_regions(&rows, &columns)
        } else {
            log::debug!(
                "TableDetector: not enough page-wide columns ({} < {})",
                columns.len(),
                self.config.min_columns
            );
            Vec::new()
        };
        let mut local_regions = std::collections::HashSet::new();
        for local in self.find_multi_span_runs(&rows) {
            let overlaps = table_regions
                .iter()
                .any(|&(s, e)| local.0 <= e && s <= local.1);
            if !overlaps {
                table_regions.push(local);
                local_regions.insert(local);
            }
        }
        for region in std::mem::take(&mut table_regions) {
            let local = local_regions.remove(&region);
            for part in parts_between_cuts(&rows, region.0..region.1 + 1, cuts) {
                if part.len() >= self.config.min_rows {
                    let part = (part.start, part.end - 1);
                    table_regions.push(part);
                    if local {
                        local_regions.insert(part);
                    }
                }
            }
        }
        table_regions.sort_unstable();
        log::debug!("TableDetector: found {} table regions", table_regions.len());

        let mut grids: Vec<(Vec<TableRowData>, Vec<f32>)> = Vec::new();
        let mut banded = Vec::new();
        for rows in rows.chunk_by(|a, b| !parted_by_a_cut(a, b, cuts)) {
            let placed = placed_grids(rows).into_iter();
            grids.extend(placed.map(|(range, starts)| (rows[range].to_vec(), starts)));
            grids.extend(centred_grids(rows));
            grids.extend(set_off_grids(rows));
            banded.extend(banded_grids(rows));
            let paired = paired_grids(rows).into_iter();
            banded.extend(paired.filter(|(rows, starts)| {
                let cells = Self::column_texts(rows, starts);
                Self::reads_as_grid(&cells) && !Self::is_table_of_contents(&cells)
            }));
        }
        if table_regions.is_empty() && grids.is_empty() && banded.is_empty() {
            log::debug!("TableDetector: no table regions found");
            return (vec![], spans);
        }

        // The page's columns, as reading order will see them: a table region that draws
        // its rows from two columns of running text is judged against those whole columns,
        // not the few lines it happened to catch.
        let column_context = ColumnContext::of(&spans);

        // Step 4: Convert regions to detected tables
        let mut detected_tables = Vec::new();
        let mut used_span_indices: std::collections::HashSet<usize> =
            std::collections::HashSet::new();

        let mut waiting: std::collections::VecDeque<(usize, usize)> = table_regions.into();
        while let Some((start_row, end_row)) = waiting.pop_front() {
            let table_rows: Vec<TableRowData> = rows[start_row..=end_row].to_vec();

            if table_rows.is_empty() {
                continue;
            }

            // Lines of running text are not rows of cells, however their words happen to
            // line up: a justified line stretches its word spaces past any fixed cell gap.
            if Self::rows_read_as_running_text(&table_rows) {
                log::debug!(
                    "TableDetector: skipping region [{start_row}..{end_row}] — its rows are lines of running text"
                );
                continue;
            }

            // Text set in two flows side by side is no grid, however its lines happen to line
            // up — the lines of one column fall between those of the other, a margin tab's
            // letters fall beside them, and a justified line's widened word gaps pass for cell
            // boundaries. When the region reaches across a boundary reading order splits flows
            // at, each side is searched for tables of its own — unless its columns begin their
            // cells on shared rows ([`wrapped_row_starts`]): a table whose cells wrap reads as
            // two flows where two of its columns of wrapped text meet, but it is one grid.
            let table_columns = self.detect_columns(&table_rows);
            if heads_text_in_columns(&table_rows, &table_columns, &rows) {
                log::debug!(
                    "TableDetector: skipping region [{start_row}..{end_row}] — it heads text set in columns"
                );
                continue;
            }
            let wrapped = wrapped_row_starts(&table_rows, &table_columns);
            if let Some(boundary) = column_context
                .boundary_straddled_by(&table_rows, &spans)
                .filter(|_| wrapped.is_none())
            {
                log::debug!(
                    "TableDetector: region [{start_row}..{end_row}] reaches across a reading boundary at x={boundary:.0} — detecting each side on its own"
                );
                let sources: Vec<usize> = table_rows
                    .iter()
                    .flat_map(|r| r.sources.iter().copied())
                    .collect();
                for left in [true, false] {
                    let picks: Vec<usize> = sources
                        .iter()
                        .copied()
                        .filter(|&i| (spans[i].x + spans[i].width / 2.0 < boundary) == left)
                        .collect();
                    let (tables, _) =
                        self.detect_around(picks.iter().map(|&i| spans[i].clone()).collect(), cuts);
                    for mut table in tables {
                        for row in &mut table.rows {
                            for source in &mut row.sources {
                                *source = picks[*source];
                            }
                            used_span_indices.extend(row.sources.iter().copied());
                        }
                        detected_tables.push(table);
                    }
                }
                continue;
            }

            // The rows of wrapped cells, each one table row rather than one line.
            let table_rows = match &wrapped {
                Some(starts) => join_wrapped_rows(table_rows, starts),
                None => table_rows,
            };

            let (_, _, _, right_x) = region_bounds(&table_rows);

            if table_columns.len() >= self.config.min_columns {
                let local = local_regions.contains(&(start_row, end_row));
                if let Some(reason) =
                    self.refuses(&table_rows, &table_columns, &wrapped, local, right_x)
                {
                    log::debug!(
                        "TableDetector: skipping region [{start_row}..{end_row}] — {reason}"
                    );
                    // What stands under a table -- its sums, a list of terms -- fills few of its
                    // columns, and counted among its rows speaks against the grid above it.
                    let kept = self.rows_over_the_foot(&rows[start_row..=end_row]);
                    if start_row + kept <= end_row {
                        let shorter = (start_row, start_row + kept - 1);
                        if local {
                            local_regions.insert(shorter);
                        }
                        waiting.push_front(shorter);
                    }
                    continue;
                }

                // A region that passed as a table may have caught lines of text above it: the
                // tail of the paragraph before, a caption, a running head. They are not its
                // rows; the table is what is left, with its own columns.
                let (table_rows, table_columns) =
                    self.set_aside_text_head(table_rows, table_columns);
                let table_rows = self.set_aside_text_tail(table_rows, &rows);
                let table_rows = self.set_aside_wider_ends(table_rows);
                let (top_y, bottom_y, left_x, right_x) = region_bounds(&table_rows);

                // Compute confidence before marking spans as used
                let confidence = Self::table_confidence(&table_rows, &table_columns);
                log::debug!(
                    "TableDetector: region [{start_row}..{end_row}] confidence={:.2}",
                    confidence
                );

                // Mark spans as used — by the index each row carries, not by
                // matching text: a span whose marks were folded into it no longer
                // reads as it did on the page.
                for row in &table_rows {
                    used_span_indices.extend(row.sources.iter().copied());
                }

                detected_tables.push(DetectedTable {
                    top_y,
                    bottom_y,
                    left_x,
                    right_x,
                    columns: table_columns,
                    rows: table_rows,
                    confidence,
                });
            } else {
                log::debug!(
                    "TableDetector: skipping region [{start_row}..{end_row}] — {} column(s) survive the whitespace channels",
                    table_columns.len()
                );
            }
        }

        for (grid, starts) in grids {
            if heads_text_in_columns(&grid, &starts, &rows) {
                continue;
            }
            self.read_placed_grid(&grid, starts, &mut detected_tables, &mut used_span_indices);
        }

        for (grid, starts) in banded {
            if heads_text_in_columns(&grid, &starts, &rows) {
                continue;
            }
            self.read_banded_grid(&grid, starts, &mut detected_tables, &mut used_span_indices);
        }

        for table in &mut detected_tables {
            take_in_head_and_sums(table, &rows, &mut used_span_indices);
            self.divide_figures(table);
        }

        // Return unused spans
        let unused_spans: Vec<TextSpan> = spans
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !used_span_indices.contains(i))
            .map(|(_, span)| span)
            .collect();

        (detected_tables, unused_spans)
    }

    /// How many of a region's rows are left without the ones at its foot that are no rows of cells:
    /// items of a list, and sums ([`is_sum_row`]). All of them when too few rows of three cells or
    /// more would be left to be a table.
    fn rows_over_the_foot(&self, rows: &[TableRowData]) -> usize {
        let mut kept = rows.len();
        while kept > self.config.min_rows {
            let (over, last) = (&rows[..kept - 1], &rows[kept - 1]);
            if !is_list_item(last) && !is_sum_row(last, over) {
                break;
            }
            kept -= 1;
        }
        let rows_of_cells = rows[..kept].iter().filter(|r| separated_runs(r) >= 3);
        if rows_of_cells.count() >= self.config.min_rows {
            kept
        } else {
            rows.len()
        }
    }

    /// Take the rows of a placed grid (see [`placed_grids`]) for a table where the search by
    /// column gaps found none, or fewer of its rows or columns.
    fn read_placed_grid(
        &self,
        rows: &[TableRowData],
        columns: Vec<f32>,
        tables: &mut Vec<DetectedTable>,
        used: &mut std::collections::HashSet<usize>,
    ) {
        let cells = Self::column_texts(rows, &columns);
        if (columns.len() > self.config.max_columns && !Self::fills_its_columns(rows, &columns))
            || self.is_list_pattern(rows, &columns)
            || !Self::reads_as_grid(&cells)
            || Self::columns_read_as_prose(&cells)
            || Self::is_table_of_contents(&cells)
        {
            return;
        }
        let own: std::collections::HashSet<usize> = rows
            .iter()
            .flat_map(|r| r.sources.iter().copied())
            .collect();
        let is_own = |row: &TableRowData| row.sources.iter().any(|i| own.contains(i));
        let (found, others): (Vec<DetectedTable>, Vec<DetectedTable>) = std::mem::take(tables)
            .into_iter()
            .partition(|t| t.rows.iter().any(is_own));
        *tables = others;
        // What was found stands when it is as good, or knows rows of cells the grid does not.
        let stands = match found.as_slice() {
            [] => false,
            [table] => {
                let own_rows = table.rows.iter().filter(|r| is_own(r)).count();
                (own_rows >= rows.len() && table.columns.len() >= columns.len())
                    || table.columns.len() > columns.len()
                    || table
                        .rows
                        .iter()
                        .any(|r| !is_own(r) && separated_runs(r) > 1)
            }
            _ => true,
        };
        if stands {
            tables.extend(found);
            return;
        }
        for table in &found {
            for i in table.rows.iter().flat_map(|r| &r.sources) {
                used.remove(i);
            }
        }
        used.extend(own);
        let (top_y, bottom_y, left_x, right_x) = region_bounds(rows);
        tables.push(DetectedTable {
            top_y,
            bottom_y,
            left_x,
            right_x,
            confidence: Self::table_confidence(rows, &columns),
            columns,
            rows: rows.to_vec(),
        });
    }

    /// Take the rows of a banded grid (see [`banded_grids`]) for a table, in place of what the
    /// search by column gaps made of its lines.
    fn read_banded_grid(
        &self,
        rows: &[TableRowData],
        columns: Vec<f32>,
        tables: &mut Vec<DetectedTable>,
        used: &mut std::collections::HashSet<usize>,
    ) {
        if columns.len() > self.config.max_columns || self.is_list_pattern(rows, &columns) {
            return;
        }
        let own: std::collections::HashSet<usize> = rows
            .iter()
            .flat_map(|r| r.sources.iter().copied())
            .collect();
        let is_own = |row: &TableRowData| row.sources.iter().any(|i| own.contains(i));
        // A table that goes on past the grid with rows of cells knows more than the grid does.
        let stands = tables.iter().any(|t| {
            t.rows.iter().any(is_own) && t.rows.iter().any(|r| !is_own(r) && separated_runs(r) > 1)
        });
        if stands {
            return;
        }
        tables.retain(|table| {
            let shares = table.rows.iter().any(is_own);
            if shares {
                for i in table.rows.iter().flat_map(|r| &r.sources) {
                    used.remove(i);
                }
            }
            !shares
        });
        used.extend(own);
        let (top_y, bottom_y, left_x, right_x) = region_bounds(rows);
        // The table reaches down to the last line of its last row.
        let bottom_y = rows
            .iter()
            .flat_map(|r| &r.spans)
            .map(|s| s.y)
            .fold(bottom_y, f32::min);
        tables.push(DetectedTable {
            top_y,
            bottom_y,
            left_x,
            right_x,
            confidence: Self::table_confidence(rows, &columns),
            columns,
            rows: rows.to_vec(),
        });
    }

    /// Why the region `rows` is no table; `None` when nothing speaks against it.
    ///
    /// Judged at `columns` and, where there are more of them, at every place its words line up:
    /// what refuses the region there -- its columns flow as prose -- is no less true once an
    /// edge that parts nothing is dropped.
    fn refuses(
        &self,
        rows: &[TableRowData],
        columns: &[f32],
        wrapped: &Option<Vec<usize>>,
        local: bool,
        right_x: f32,
    ) -> Option<&'static str> {
        self.refuses_at(rows, columns, wrapped, local, right_x)
            .or_else(|| {
                let aligned = self.aligned_columns(rows);
                if aligned.len() > columns.len() {
                    self.refuses_at(rows, &aligned, wrapped, local, right_x)
                } else {
                    None
                }
            })
    }

    /// Why the region `rows`, cut at `columns`, is no table; `None` when nothing speaks against it.
    /// `local`: it was found as a run of multi-span rows, with no page-wide alignment behind it.
    fn refuses_at(
        &self,
        rows: &[TableRowData],
        columns: &[f32],
        wrapped: &Option<Vec<usize>>,
        local: bool,
        right_x: f32,
    ) -> Option<&'static str> {
        // Many columns may be the words of a few lines, one to a column. The rows of a wide
        // table fill them, line after line.
        if columns.len() > self.config.max_columns && !Self::fills_its_columns(rows, columns) {
            return Some("too many columns");
        }

        // Check if this is actually a list pattern, not a real table
        if self.is_list_pattern(rows, columns) {
            return Some("detected as list pattern");
        }

        // Reject 2-column page layouts that look like tables.
        // A 2-column document layout has many rows and each row's text
        // approaches the full column width, whereas a 2-column table
        // has shorter cell content.
        if wrapped.is_none() && Self::is_multicolumn_layout(rows, columns, right_x) {
            return Some("looks like 2-column page layout");
        }

        // Reject text columns set side by side: their lines run on into
        // the next row, which a table cell does not do.
        let cells = Self::column_texts(rows, columns);

        // A table puts values side by side: its rows hold two cells or more.
        // Lines that each fill one column — the staggered lines of two text
        // columns, whose heights never pair up — make a region of one-cell rows.
        if Self::rows_with_several_cells(&cells) < self.config.min_rows {
            return Some("no row holds two cells");
        }

        // A region found only as a run of multi-span rows has no page-wide
        // alignment behind it, so it must look like a grid on its own.
        if local && !Self::reads_as_grid(&cells) {
            return Some("not grid-like");
        }

        if Self::columns_read_as_prose(&cells) {
            return Some("columns flow as prose");
        }

        // One column of the region is running text with something set beside it
        // (a sidebar of short entries): the other column's complete cells hide it
        // from the pairwise count above. A table whose cells wrap is one grid, and
        // its wrapped cells fill their measure the same way.
        if wrapped.is_none()
            && (0..columns.len()).any(|col| Self::column_is_a_text_flow(rows, columns, col))
        {
            return Some("a column is a flow of text");
        }

        // Reject a table of contents: entries against page numbers that
        // never go down.
        if Self::is_table_of_contents(&cells) {
            return Some("table of contents");
        }

        // Reject sparse tables: if any column is occupied by fewer than
        // 25% of rows (and the region has > 5 rows), the structure is
        // likely a single text column with occasional indented spans,
        // not a real table.
        if Self::is_sparse_misdetection(rows, columns) {
            return Some("sparse column occupancy");
        }
        None
    }

    /// `rows` without the lines of running text at their head (see
    /// [`without_running_text_head`]), and the columns of what is left. Left whole when the rest
    /// would no longer be a table: its columns too few or too many, or too few rows holding
    /// two cells.
    fn set_aside_text_head(
        &self,
        rows: Vec<TableRowData>,
        columns: Vec<f32>,
    ) -> (Vec<TableRowData>, Vec<f32>) {
        let mut head = without_running_text_head(&rows, self.config.min_rows);
        if head == 0 {
            return (rows, columns);
        }
        // A row of labels reads as running text too — its cells are as close together as
        // words — but it stands over the table's columns, which a line of text does not: the
        // rows just above the body that begin at its columns are its header, and stay.
        let body_columns = self.detect_columns(&rows[head..]);
        while head > 0
            && separated_runs(&rows[head - 1]) >= 2
            && self.calculate_alignment_score(&rows[head - 1], &body_columns)
                >= HEAD_ROW_ALIGNED_AT_COLUMNS
        {
            head -= 1;
        }
        if head == 0 {
            return (rows, columns);
        }
        let trimmed = &rows[head..];
        let trimmed_columns = self.detect_columns(trimmed);
        let still_a_table = trimmed_columns.len() >= self.config.min_columns
            && (trimmed_columns.len() <= self.config.max_columns
                || Self::fills_its_columns(trimmed, &trimmed_columns))
            && Self::rows_with_several_cells(&Self::column_texts(trimmed, &trimmed_columns))
                >= self.config.min_rows;
        if !still_a_table {
            return (rows, columns);
        }
        log::debug!(
            "TableDetector: {head} line(s) of running text at the head of a table set aside"
        );
        (trimmed.to_vec(), trimmed_columns)
    }

    /// `rows` without the lines of text at their foot: the paragraph after a table, one line
    /// below its last row, stands within the column tolerance of its first column and passes for
    /// a row with one cell. A cell begins where the column's other cells do; such a line begins
    /// to their left, at the margin of the page's text outside the table.
    fn set_aside_text_tail(
        &self,
        mut rows: Vec<TableRowData>,
        page: &[TableRowData],
    ) -> Vec<TableRowData> {
        let left = |row: &TableRowData| row.spans.iter().map(|s| s.x).fold(f32::MAX, f32::min);
        let outside: Vec<f32> = page
            .iter()
            .filter(|p| !rows.iter().any(|r| (r.y - p.y).abs() <= SAME_EDGE))
            .map(left)
            .collect();
        while rows.len() > self.config.min_rows {
            let (last, body) = rows.split_last().expect("more rows than the minimum");
            let margin = left(last);
            let edge = left(&body[0]);
            let is_text = separated_runs(last) == 1
                && body.iter().all(|r| (left(r) - edge).abs() <= SAME_EDGE)
                && margin < edge - SAME_EDGE
                && outside.iter().any(|x| (x - margin).abs() <= SAME_EDGE);
            if !is_text {
                break;
            }
            rows.pop();
        }
        rows
    }

    /// `rows` without the lines at either end that are wider than the table: a paragraph set
    /// against a table starts where its first column does, and so passes for rows of one cell. A
    /// line that runs on past the last column is none, nor is what stands beyond it.
    fn set_aside_wider_ends(&self, mut rows: Vec<TableRowData>) -> Vec<TableRowData> {
        let right = |row: &TableRowData| {
            let ends = row.spans.iter().map(|s| s.ink_extent().1);
            ends.fold(f32::MIN, f32::max)
        };
        let is_line = |row: &TableRowData| separated_runs(row) == 1;
        let table = rows.iter().filter(|r| !is_line(r));
        let edge = table.map(right).fold(f32::MIN, f32::max);
        let is_wider = |row: &TableRowData| {
            is_line(row) && row.spans.iter().all(|s| right(row) > edge + s.font_size)
        };
        let head = rows.iter().take_while(|r| is_line(r)).count();
        let foot = rows.iter().rev().take_while(|r| is_line(r)).count();
        if head == rows.len() {
            return rows;
        }
        // Above the table the paragraph's last line stands between, however short it is.
        let start = if rows[..head].iter().any(is_wider) {
            head
        } else {
            0
        };
        let end = (rows.len() - foot..rows.len())
            .find(|&i| is_wider(&rows[i]))
            .unwrap_or(rows.len());
        if end - start >= self.config.min_rows {
            rows.truncate(end);
            rows.drain(..start);
        }
        rows
    }

    /// Whether most of `rows` that hold the region's main text are lines of running text —
    /// see [`is_running_text_row`]. Rows of smaller or larger print only (a margin tab's
    /// letters stacked beside the text, a chart's labels) say nothing either way.
    fn rows_read_as_running_text(rows: &[TableRowData]) -> bool {
        let mut sizes: Vec<f32> = rows
            .iter()
            .flat_map(|r| r.spans.iter().map(|s| s.font_size))
            .collect();
        sizes.sort_by(f32::total_cmp);
        let Some(&size) = sizes.get(sizes.len() / 2) else {
            return false;
        };
        let main: Vec<&TableRowData> = rows
            .iter()
            .filter(|r| {
                r.spans
                    .iter()
                    .any(|s| (s.font_size - size).abs() <= size * 0.25)
            })
            .collect();
        let running = main.iter().filter(|r| is_running_text_row(r)).count();
        running >= 2 && running * 2 > main.len()
    }

    /// Group spans into rows by Y position.
    fn group_into_rows(&self, spans: &[TextSpan]) -> Vec<TableRowData> {
        group_into_rows(spans, self.config.y_tolerance_factor)
    }

    /// Detect column boundaries from text edges.
    ///
    /// Uses a more sophisticated approach:
    /// 1. For each row, collect X positions where text starts
    /// 2. Find X positions that align across multiple rows
    /// 3. Additionally, detect columns by looking at per-row span count consistency
    fn detect_columns(&self, rows: &[TableRowData]) -> Vec<f32> {
        self.columns_where(rows, |edge| !Self::only_word_spaces_part(rows, edge))
    }

    /// Every place the rows' text lines up, a word space before it or more.
    fn aligned_columns(&self, rows: &[TableRowData]) -> Vec<f32> {
        self.columns_where(rows, |_| true)
    }

    fn columns_where(&self, rows: &[TableRowData], parts: impl Fn(f32) -> bool) -> Vec<f32> {
        if rows.is_empty() {
            return vec![];
        }

        // Approach 1: Look at rows with multiple spans (likely table rows)
        let multi_span_rows: Vec<&TableRowData> =
            rows.iter().filter(|r| r.spans.len() >= 2).collect();

        log::debug!(
            "TableDetector: {} rows have 2+ spans",
            multi_span_rows.len()
        );

        if multi_span_rows.len() < self.config.min_rows {
            // Not enough multi-span rows, fall back to simpler detection
            return self.detect_columns_simple(rows, parts);
        }

        // Collect all left edges from multi-span rows
        let mut edge_counts: BTreeMap<i32, usize> = BTreeMap::new();
        let bucket_size = 5.0; // Group X positions within 5pt

        for row in &multi_span_rows {
            // Use a set to count each bucket only once per row
            let mut row_buckets: std::collections::HashSet<i32> = std::collections::HashSet::new();
            for span in row.spans.iter().filter(|span| !goes_on_a_word(span, row)) {
                let bucket = (span.x / bucket_size).round() as i32;
                row_buckets.insert(bucket);
            }
            for bucket in row_buckets {
                *edge_counts.entry(bucket).or_insert(0) += 1;
            }
        }

        // Find edges that appear in a good portion of multi-span rows
        let min_occurrences =
            (multi_span_rows.len() as f32 * self.config.min_alignment_ratio) as usize;
        let min_occurrences = min_occurrences.max(2);

        log::debug!(
            "TableDetector: min_occurrences = {}, edge_counts = {:?}",
            min_occurrences,
            edge_counts
        );

        let mut column_edges: Vec<f32> = edge_counts
            .iter()
            .filter(|(_, count)| **count >= min_occurrences)
            .map(|(bucket, _)| *bucket as f32 * bucket_size)
            .collect();

        // Merge close edges — use a CJK-aware gap threshold
        let all_spans: Vec<TextSpan> = rows.iter().flat_map(|r| r.spans.iter().cloned()).collect();
        let min_gap = self.effective_min_column_gap(&all_spans);

        // Columns set flush right: their cells share a right edge, not a left one, and the
        // left edges inside such a column are no boundaries of their own.
        let right_aligned = right_aligned_columns(&multi_span_rows, min_occurrences, min_gap);
        column_edges.retain(|&edge| {
            !right_aligned
                .iter()
                .any(|&(start, _, right)| edge > start + BUCKET_SLACK && edge <= right)
        });
        column_edges.retain(|&edge| parts(edge));
        column_edges.extend(right_aligned.iter().map(|&(start, _, _)| start));
        column_edges.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let mut merged_edges: Vec<f32> = Vec::new();
        for edge in column_edges {
            if merged_edges.is_empty() {
                merged_edges.push(edge);
            } else {
                let last = *merged_edges.last().unwrap();
                if edge - last >= min_gap {
                    merged_edges.push(edge);
                }
            }
        }

        log::debug!("TableDetector: merged column edges = {:?}", merged_edges);

        Self::keep_whitespace_channels(rows, merged_edges)
    }

    /// Simpler column detection for when few rows have multiple spans.
    fn detect_columns_simple(
        &self,
        rows: &[TableRowData],
        parts: impl Fn(f32) -> bool,
    ) -> Vec<f32> {
        if rows.is_empty() {
            return vec![];
        }

        let mut edge_counts: BTreeMap<i32, usize> = BTreeMap::new();
        let bucket_size = 5.0;

        for row in rows {
            for span in &row.spans {
                let bucket = (span.x / bucket_size).round() as i32;
                *edge_counts.entry(bucket).or_insert(0) += 1;
            }
        }

        let min_occurrences = (rows.len() as f32 * self.config.min_alignment_ratio) as usize;
        let min_occurrences = min_occurrences.max(2);

        let mut column_edges: Vec<f32> = edge_counts
            .iter()
            .filter(|(_, count)| **count >= min_occurrences)
            .map(|(bucket, _)| *bucket as f32 * bucket_size)
            .filter(|&edge| parts(edge))
            .collect();

        column_edges.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let all_spans: Vec<TextSpan> = rows.iter().flat_map(|r| r.spans.iter().cloned()).collect();
        let min_gap = self.effective_min_column_gap(&all_spans);
        let mut merged_edges: Vec<f32> = Vec::new();
        for edge in column_edges {
            if merged_edges.is_empty() {
                merged_edges.push(edge);
            } else {
                let last = *merged_edges.last().unwrap();
                if edge - last >= min_gap {
                    merged_edges.push(edge);
                }
            }
        }

        Self::keep_whitespace_channels(rows, merged_edges)
    }

    /// Whether every row with text on both sides of `edge` leaves no more than a word space
    /// there ([`CELL_GAP_EM`]).
    ///
    /// Text drawn word by word starts a span at each word, and words of the same length line up
    /// from one line to the next -- in Hangul, where every syllable is as wide as the next, two
    /// lines whose words have as many syllables line up exactly. What parts two columns is room
    /// beyond a word space, on one row at least. An edge no row has text before (the left margin)
    /// is not judged, nor is a row whose widths are estimates.
    ///
    /// Two wider gaps are none either: the word spaces of a line justified by stretching them
    /// ([`stretched_word_space`]), and one that a formula's sub- and superscripts stand in, which
    /// are rows of their own ([`scripts_end`]).
    fn only_word_spaces_part(rows: &[TableRowData], edge: f32) -> bool {
        // Half an edge bucket and a little: see `keep_whitespace_channels`.
        const MARGIN: f32 = 3.0;
        let mut judged = false;
        for row in rows {
            let (before, after): (Vec<&TextSpan>, Vec<&TextSpan>) =
                row.spans.iter().partition(|s| s.x < edge - MARGIN);
            let Some(next) = after.iter().min_by(|a, b| a.x.total_cmp(&b.x)) else {
                continue;
            };
            let Some(previous) = before
                .iter()
                .max_by(|a, b| (a.x + a.width).total_cmp(&(b.x + b.width)))
            else {
                continue;
            };
            if !previous.width_measured {
                return false;
            }
            let end = previous.x + previous.width;
            if end > edge + MARGIN {
                // The row's text runs across the edge: it parts nothing here.
                continue;
            }
            let gap = next.x - scripts_end(rows, row, end, next);
            if gap > next.font_size * CELL_GAP_EM
                && stretched_word_space(row).is_none_or(|stretched| gap > stretched)
            {
                return false;
            }
            judged = true;
        }
        judged
    }

    /// Keep only the edges no row's text runs across.
    ///
    /// Text starting at the same x on several rows is not yet a column: in justified
    /// prose, runs broken at word or style boundaries line up by chance. A column
    /// boundary is a vertical channel of whitespace — the stream-mode criterion of
    /// Tabula and Camelot — so an edge that a row's run crosses is not one. A single
    /// crossing row is tolerated (a spanning title or a merged cell); prose, where
    /// nearly every row runs through, is not. Runs without a measured or estimated
    /// width cannot cross anything, which keeps the previous behaviour for them.
    ///
    /// A header is the other place a table's text crosses its channels: group labels
    /// span the columns they head, and a header set over several lines (or with
    /// subscripts, which form rows of their own) crosses on each of them. So the rows
    /// of a crossing run at the very top — at most [`MAX_HEADER_ROWS`], and fewer than
    /// half the rows — are not counted, as long as rows below them keep the channel.
    fn keep_whitespace_channels(rows: &[TableRowData], edges: Vec<f32>) -> Vec<f32> {
        // Edges are bucketed to 5 pt, so a run starting at an edge may sit up to 2.5 pt
        // either side of it; only a run clearly through the edge counts as crossing.
        const MARGIN: f32 = 3.0;
        const MAX_HEADER_ROWS: usize = 4;
        // The longest run of words that is a header's label rather than running text.
        const HEADER_LABEL_WORDS: usize = 4;
        let span_crosses = |s: &TextSpan, edge: f32| {
            s.width > 0.0 && s.x < edge - MARGIN && s.x + s.width > edge + MARGIN
        };
        let crosses =
            |row: &TableRowData, edge: f32| row.spans.iter().any(|s| span_crosses(s, edge));
        let header_rows = rows
            .iter()
            .take_while(|row| edges.iter().any(|&edge| crosses(row, edge)))
            .count();
        // Fewer than half the rows are a header. Exactly half — a header of two lines over
        // two rows of cells — is one only when what crosses the channels is a label (a
        // few words centred over its column), not a line of text or a leader of dots running
        // on through them.
        let labels_cross = || {
            rows[..header_rows].iter().all(|row| {
                row.spans
                    .iter()
                    .filter(|s| edges.iter().any(|&edge| span_crosses(s, edge)))
                    .all(|s| {
                        s.text.split_whitespace().count() <= HEADER_LABEL_WORDS
                            && s.text.chars().any(char::is_alphanumeric)
                    })
            })
        };
        let header_rows = if header_rows <= MAX_HEADER_ROWS
            && (header_rows * 2 < rows.len() || (header_rows * 2 == rows.len() && labels_cross()))
        {
            header_rows
        } else {
            0
        };
        let body = &rows[header_rows..];
        let allowed = (body.len() / 10).max(1);
        // The name of a group of rows, set over the columns it heads, crosses them as a
        // header does; between two rows of the same columns it is no sign of running text.
        let is_group_name = |at: usize| {
            at > 0 && at + 1 < rows.len() && labels_a_group(&rows[at], &rows[at - 1], &rows[at + 1])
        };
        edges
            .iter()
            .copied()
            .filter(|&edge| {
                body.iter()
                    .enumerate()
                    .filter(|(k, row)| crosses(row, edge) && !is_group_name(header_rows + k))
                    .count()
                    <= allowed
            })
            .collect()
    }

    /// Find contiguous row regions that form tables.
    fn find_table_regions(&self, rows: &[TableRowData], columns: &[f32]) -> Vec<(usize, usize)> {
        if rows.is_empty() || columns.len() < self.config.min_columns {
            return vec![];
        }

        let mut regions: Vec<(usize, usize)> = Vec::new();
        let mut current_start: Option<usize> = None;
        let mut consecutive_table_rows = 0;

        for (i, row) in rows.iter().enumerate() {
            // Check if this row has good column alignment
            let alignment_score = self.calculate_alignment_score(row, columns);

            if alignment_score >= self.config.min_alignment_ratio {
                if current_start.is_none() {
                    current_start = Some(i);
                }
                consecutive_table_rows += 1;
            } else {
                // End of a potential table region
                if let Some(start) = current_start {
                    if consecutive_table_rows >= self.config.min_rows {
                        regions.extend(self.without_heading_ends(rows, start, i - 1));
                    }
                }
                current_start = None;
                consecutive_table_rows = 0;
            }
        }

        // Check the last region
        if let Some(start) = current_start {
            if consecutive_table_rows >= self.config.min_rows {
                regions.extend(self.without_heading_ends(rows, start, rows.len() - 1));
            }
        }

        regions
    }

    /// The region `start..=end` without a section heading at either end (see
    /// [`without_heading_ends`]). `None` when what is left is too short to be a table.
    fn without_heading_ends(
        &self,
        rows: &[TableRowData],
        start: usize,
        end: usize,
    ) -> Option<(usize, usize)> {
        let kept = without_heading_ends(&rows[start..=end]);
        (kept.len() >= self.config.min_rows).then_some((start + kept.start, start + kept.end - 1))
    }

    /// Runs of at least `min_rows` consecutive rows that each hold two or more spans —
    /// the rows a table occupies, whatever the rest of the page looks like. A row that
    /// only labels a group ([`labels_a_group`]) does not end a run: the groups beneath
    /// such labels are one table.
    fn find_multi_span_runs(&self, rows: &[TableRowData]) -> Vec<(usize, usize)> {
        let mut runs = Vec::new();
        let mut start: Option<usize> = None;
        for (i, row) in rows.iter().enumerate() {
            if separated_runs(row) >= self.config.min_columns {
                start.get_or_insert(i);
            } else if start.is_some()
                && i + 1 < rows.len()
                && labels_a_group(row, &rows[i - 1], &rows[i + 1])
            {
                continue;
            } else if let Some(s) = start.take() {
                if i - s >= self.config.min_rows {
                    runs.push((s, i - 1));
                }
            }
        }
        if let Some(s) = start {
            if rows.len() - s >= self.config.min_rows {
                runs.push((s, rows.len() - 1));
            }
        }
        runs
    }

    /// Calculate how well a row aligns with the detected columns.
    fn calculate_alignment_score(&self, row: &TableRowData, columns: &[f32]) -> f32 {
        if row.spans.is_empty() || columns.is_empty() {
            return 0.0;
        }

        let tolerance = 5.0; // 5pt tolerance for alignment

        let aligned_spans = row
            .spans
            .iter()
            .filter(|span| columns.iter().any(|col| (span.x - col).abs() <= tolerance))
            .count();

        aligned_spans as f32 / row.spans.len() as f32
    }

    /// Convert a detected table to the model Table type.
    pub fn to_table_model(&self, detected: &DetectedTable) -> Table {
        let mut table = Table::new();

        // Store column widths for reference
        let columns = &detected.columns;

        // A line of spaces is no row.
        let rows: Vec<TableRowData> = detected
            .rows
            .iter()
            .filter(|row| row.spans.iter().any(|s| !s.text.trim().is_empty()))
            .cloned()
            .collect();

        // Each span by the column it starts in first — unless it starts just short of the
        // next column's boundary, within a font size of it, and most of it lies past the
        // boundary (a header over a column of figures set flush right starts in the channel
        // before them) — so every column's text is known.
        let mut column_text = ColumnText::new(columns.len());
        let placed: Vec<Vec<(usize, usize)>> = rows
            .iter()
            .enumerate()
            .map(|(row_idx, row_data)| {
                row_data
                    .spans
                    .iter()
                    .map(|span| {
                        let start = self.find_column_for_span(span.x, columns, detected.right_x);
                        let mut first = start;
                        if let Some(&edge) = columns.get(start + 1) {
                            let next_end = columns.get(start + 2).copied().unwrap_or(f32::MAX);
                            let before = edge - span.x;
                            let past = span.ink_extent().1.min(next_end) - edge;
                            if before > 0.0 && before <= span.font_size && past > before {
                                first += 1;
                            }
                        }
                        if !span.text.trim().is_empty() {
                            let (left, right) = span.ink_extent();
                            column_text.add(row_idx, first, left, right);
                        }
                        (start, first)
                    })
                    .collect()
            })
            .collect();

        let mut contents: Vec<Vec<Vec<TextSpan>>> = Vec::with_capacity(rows.len());
        for (row_idx, row_data) in rows.iter().enumerate() {
            // Create a cell content vector for each column
            let mut cell_contents: Vec<Vec<TextSpan>> = vec![Vec::new(); columns.len()];

            // Then each span in the column whose text, in the other rows, it lies over
            // (`ColumnText::column_for`); where it lies over none, where it was first put.
            for (span, &(start, first)) in row_data.spans.iter().zip(&placed[row_idx]) {
                let edge = columns.get(start + 1).copied();
                let (left, right) = span.ink_extent();
                let col_idx = column_text.column_for(row_idx, start, edge, left, right, first);

                if col_idx < cell_contents.len() {
                    cell_contents[col_idx].push(span.clone());
                }
            }

            contents.push(cell_contents);
        }

        // Build cells from collected content. The runs of a line stand in visual order:
        // right-to-left text is reordered to logical order the way `TextLine::text` reorders it.
        let row_of = |lines: &[Vec<Vec<TextSpan>>]| {
            let cells = (0..columns.len()).map(|c| {
                let lines: Vec<Vec<TextSpan>> = lines
                    .iter()
                    .flat_map(|line| lines_of_cell(&line[c]))
                    .collect();
                let lines: Vec<&[TextSpan]> = lines.iter().map(Vec::as_slice).collect();
                TableCell::with_content(vec![super::inline::paragraph(
                    super::inline::trim_leaders(super::inline::joined_span_lines(&lines)),
                )])
            });
            TableRow::new(cells.collect())
        };
        for row in contents.chunks(1) {
            table.add_row(row_of(row));
        }
        super::table_header::mark(&mut table);
        let header = usize::from(table.header_rows);
        let tiers = header_tiers(&rows, header, &contents);
        // A table of names and values: lines that hold both, as far apart as its rows are, are rows
        // themselves, and no name that wraps, unless they go on in small letters.
        let opens_small = |cell: &Vec<TextSpan>| {
            let first = cell.first().and_then(|s| s.text.trim().chars().next());
            first.is_some_and(char::is_lowercase)
        };
        let are_pairs = tiers.len() > 1
            && contents[..header].iter().enumerate().all(|(i, line)| {
                line.len() == 2
                    && line
                        .iter()
                        .all(|cell| cell.iter().any(|s| !s.text.trim().is_empty()))
                    && !(i > 0 && line.iter().all(opens_small))
            });
        if header > 1 && !are_pairs && are_lines_of_one_row(&rows[..header], &contents[header..]) {
            table.rows.splice(..header, [row_of(&contents[..header])]);
            table.header_rows = 1;
            table.rows[0].is_header = true;
        } else if tiers.len() < header {
            let named = tiers.iter().map(|tier| {
                let mut row = row_of(&contents[tier.clone()]);
                row.is_header = true;
                row
            });
            let named: Vec<TableRow> = named.collect();
            table.rows.splice(..header, named);
            table.header_rows = tiers.len() as u8;
        }

        if table.header_rows > 1 {
            // The rows of the table, each as the range of its lines.
            let lines = tiers
                .into_iter()
                .chain((header..contents.len()).map(|i| i..i + 1));
            let extents: Vec<Vec<super::table_header::Extent>> = lines
                .map(|lines| {
                    let cell = |c: usize| {
                        let spans = contents[lines.clone()].iter().flat_map(move |l| &l[c]);
                        super::table_header::extent(spans)
                    };
                    (0..columns.len()).map(cell).collect()
                })
                .collect();
            super::table_header::span_group_names(&mut table, &[], &extents);
        }

        // Calculate column widths
        let widths: Vec<f32> = (0..columns.len())
            .map(|i| {
                if i + 1 < columns.len() {
                    columns[i + 1] - columns[i]
                } else {
                    detected.right_x - columns[i]
                }
            })
            .collect();
        table.column_widths = Some(widths);
        drop_blank_columns(&mut table);

        table
    }

    /// Divide each column of `table` that holds several columns of figures into them.
    ///
    /// Figures set flush right begin at no common place, so the columns found by where their text
    /// begins may hold two of them or more. The stretches of the line they fill, row after row, have
    /// them ([`columns_of_figures`](super::lattice::columns_of_figures)).
    fn divide_figures(&self, table: &mut DetectedTable) {
        let mut starts = Vec::new();
        for c in 0..table.columns.len() {
            let lines: Vec<Vec<Run>> = table
                .rows
                .iter()
                .map(|row| {
                    let mut line = row.clone();
                    line.spans.retain(|s| {
                        !s.text.trim().is_empty()
                            && self.find_column_for_span(s.x, &table.columns, table.right_x) == c
                    });
                    super::lattice::with_units(inked_runs_of(&line))
                })
                .filter(|line| !line.is_empty())
                .collect();
            for boundary in super::lattice::columns_of_figures(&lines) {
                let past = lines.iter().flatten().map(|run| run.left);
                starts.extend(past.filter(|&x| x > boundary).min_by(f32::total_cmp));
            }
        }
        table.columns.extend(starts);
        table.columns.sort_by(f32::total_cmp);
    }

    /// Find which column a span belongs to based on its X position.
    fn find_column_for_span(&self, span_x: f32, columns: &[f32], right_x: f32) -> usize {
        if columns.is_empty() {
            return 0;
        }

        // Find the column where span_x falls within [col_start, col_end)
        for (i, &col_start) in columns.iter().enumerate() {
            let col_end = columns.get(i + 1).copied().unwrap_or(right_x + 100.0);

            // Span belongs to this column if its X is >= col_start and < col_end
            // Allow some tolerance (10pt) for spans slightly before column start
            if span_x >= col_start - 10.0 && span_x < col_end - 10.0 {
                return i;
            }
        }

        // If no exact match, find the closest column
        let mut min_dist = f32::MAX;
        let mut closest_col = 0;

        for (i, &col_start) in columns.iter().enumerate() {
            let dist = (span_x - col_start).abs();
            if dist < min_dist {
                min_dist = dist;
                closest_col = i;
            }
        }

        closest_col
    }

    /// Compute confidence score (0.0 - 1.0) for a detected table.
    fn table_confidence(rows: &[TableRowData], columns: &[f32]) -> f32 {
        let num_columns = columns.len();
        if rows.is_empty() || num_columns < 2 {
            return 0.0;
        }

        let mut score = 1.0_f32;

        // Penalize very few rows
        if rows.len() < 3 {
            score *= 0.7;
        }

        // Many columns may be the words of lines -- unless the rows fill them as those of a
        // grid do.
        if num_columns > 6 && !Self::fills_its_columns(rows, columns) {
            score *= if num_columns > 8 { 0.3 } else { 0.6 };
        }

        // Check column occupancy: how many cells are actually filled
        let total_cells = rows.len() * num_columns;
        let filled_cells: usize = rows.iter().map(|r| r.spans.len().min(num_columns)).sum();
        let occupancy = filled_cells as f32 / total_cells as f32;
        if occupancy < 0.3 {
            score *= 0.5; // Sparse table is likely not a real table
        }

        score.clamp(0.0, 1.0)
    }

    /// Detect sparse misdetections — regions where the table column structure is
    /// suspiciously imbalanced. Real tables tend to have most columns filled by
    /// most rows; if one or more columns are nearly always empty, the detector
    /// likely picked up an indented continuation line as a "second column".
    fn is_sparse_misdetection(rows: &[TableRowData], columns: &[f32]) -> bool {
        if rows.len() <= 5 || columns.len() < 2 {
            return false;
        }

        let mut col_occupancy = vec![0usize; columns.len()];
        for row in rows {
            for span in &row.spans {
                let mut col_idx = 0;
                for (i, &cs) in columns.iter().enumerate() {
                    if span.x >= cs - 5.0 {
                        col_idx = i;
                    } else {
                        break;
                    }
                }
                col_occupancy[col_idx] += 1;
            }
        }

        let row_count = rows.len();
        let min_required = (row_count as f32 * 0.25).ceil() as usize;
        let any_sparse = col_occupancy.iter().any(|c| *c < min_required);
        log::debug!(
            "TableDetector: sparse check rows={} cols={} occupancy={:?} min_required={} sparse={}",
            row_count,
            columns.len(),
            col_occupancy,
            min_required,
            any_sparse
        );
        any_sparse
    }

    /// How many rows hold text in two cells or more.
    fn rows_with_several_cells(cells: &[Vec<String>]) -> usize {
        cells
            .iter()
            .filter(|row| row.iter().filter(|c| !c.trim().is_empty()).count() >= 2)
            .count()
    }

    /// The text of each row, split into the region's columns (same assignment rule as
    /// [`Self::is_sparse_misdetection`]). Runs that land in one cell are joined by a space.
    fn column_texts(rows: &[TableRowData], columns: &[f32]) -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| {
                let mut cells = vec![String::new(); columns.len()];
                for span in &row.spans {
                    let col = columns
                        .iter()
                        .rposition(|&cs| span.x >= cs - 5.0)
                        .unwrap_or(0);
                    let text = span.text.trim();
                    if text.is_empty() {
                        continue;
                    }
                    if !cells[col].is_empty() {
                        cells[col].push(' ');
                    }
                    cells[col].push_str(text);
                }
                cells
            })
            .collect()
    }

    /// Whether cells look like a grid's: at least three rows, three quarters of the
    /// cells filled, and short cells — at most four words on average. Measured on
    /// born-digital pages, tables found this way average one to three and a half words
    /// a cell; the text columns, reference lists and diagram labels that also come as
    /// runs of multi-span rows average five to eleven, or leave a third of their cells
    /// empty.
    fn reads_as_grid(cells: &[Vec<String>]) -> bool {
        // A row that fills only its first cell, with a group's name, heads the rows below
        // it: it is no short row of the grid, and its empty cells say nothing against the
        // grid. Two rows in five at most — a column of names with a few rows of cells is
        // a list.
        let is_name =
            |row: &Vec<String>| row.iter().skip(1).all(|c| c.is_empty()) && names_a_group(&row[0]);
        let names = cells.iter().filter(|row| is_name(row)).count();
        let rows: Vec<&Vec<String>> = if names * 5 <= cells.len() * 2 {
            cells.iter().filter(|row| !is_name(row)).collect()
        } else {
            cells.iter().collect()
        };
        let total = rows.iter().map(|row| row.len()).sum::<usize>();
        let filled: Vec<&String> = rows
            .iter()
            .flat_map(|row| row.iter())
            .filter(|c| !c.is_empty())
            .collect();
        if rows.len() < 3 || total == 0 || filled.len() * 4 < total * 3 {
            return false;
        }
        let words: usize = filled.iter().map(|c| c.split_whitespace().count()).sum();
        words <= filled.len() * 4
    }

    /// Whether rows cut at many columns are those of a wide table: they fill the columns as a
    /// grid's do ([`Self::reads_as_grid`]), and what stands in a column begins, ends or has its
    /// middle at one place, further from its neighbour than a word is. The words of lines, and
    /// the signs of a formula, stand where the text before them ends.
    fn fills_its_columns(rows: &[TableRowData], columns: &[f32]) -> bool {
        /// How far from one another the edges of a column's cells may stand, in points.
        const SAME_PLACE: f32 = 2.0;
        if columns.is_empty() || !Self::reads_as_grid(&Self::column_texts(rows, columns)) {
            return false;
        }
        // The left and right edges of the cells of each column.
        let mut cells: Vec<Vec<(f32, f32)>> = vec![Vec::new(); columns.len()];
        let (mut gaps, mut wide_gaps) = (0usize, 0usize);
        for row in rows {
            let mut in_row: Vec<Option<(f32, f32)>> = vec![None; columns.len()];
            for span in row.spans.iter().filter(|s| !s.text.trim().is_empty()) {
                let col = columns
                    .iter()
                    .rposition(|&start| span.x >= start - 5.0)
                    .unwrap_or(0);
                let (left, right) = span.ink_extent();
                let cell = in_row[col].get_or_insert((left, right));
                *cell = (cell.0.min(left), cell.1.max(right));
            }
            let size = row.spans.iter().map(|s| s.font_size).fold(0.0, f32::max);
            let filled: Vec<(f32, f32)> = in_row.iter().copied().flatten().collect();
            gaps += filled.len().saturating_sub(1);
            wide_gaps += filled
                .windows(2)
                .filter(|pair| pair[1].0 - pair[0].1 > size * CELL_GAP_EM)
                .count();
            for (column, cell) in cells.iter_mut().zip(in_row) {
                column.extend(cell);
            }
        }
        let most_at_one_place = |mut at: Vec<f32>| {
            at.sort_by(f32::total_cmp);
            let most = (0..at.len())
                .map(|i| at[i..].partition_point(|x| x - at[i] <= SAME_PLACE))
                .max()
                .unwrap_or(0);
            most >= 3 && most * 5 >= at.len() * 3
        };
        let aligned = cells
            .iter()
            .filter(|column| {
                most_at_one_place(column.iter().map(|c| c.0).collect())
                    || most_at_one_place(column.iter().map(|c| c.1).collect())
                    || most_at_one_place(column.iter().map(|c| (c.0 + c.1) / 2.0).collect())
            })
            .count();
        aligned * 4 >= columns.len() * 3 && wide_gaps * 2 > gaps
    }

    /// Whether the region's columns read as running text rather than as cells.
    ///
    /// For each pair of vertically adjacent non-empty cells in a column, the upper one
    /// *runs on* into the lower one when it ends in a hyphen, or ends without closing
    /// punctuation while the lower one starts in lowercase. A table cell is complete in
    /// itself; a line of a text column is not. Measured on born-digital pages, real
    /// tables stay at or below a third of their pairs running on, and text columns laid
    /// side by side sit above half.
    fn columns_read_as_prose(cells: &[Vec<String>]) -> bool {
        let num_columns = cells.first().map_or(0, Vec::len);
        let mut pairs = 0usize;
        let mut run_on = 0usize;
        for col in 0..num_columns {
            for window in cells.windows(2) {
                let (upper, lower) = (window[0][col].as_str(), window[1][col].as_str());
                if upper.is_empty() || lower.is_empty() {
                    continue;
                }
                pairs += 1;
                let ends_closed = upper.ends_with(['.', ':', ';', '!', '?', ')', ']']);
                let starts_lower = lower.chars().next().is_some_and(char::is_lowercase);
                if upper.ends_with(HYPHENS) || (!ends_closed && starts_lower) {
                    run_on += 1;
                }
            }
        }
        pairs >= 2 && run_on * 2 > pairs
    }

    /// Whether one column of the region, taken alone, is a flow of running text: eight lines
    /// or more, each a sentence's worth of words (text columns average five to eleven words
    /// a line, the cells of a grid one to three and a half), most of them wrapped at one
    /// measure — their right edges stand within a sixth of the column's width of the widest
    /// — and most of them left open, not closed by a stop. Text set beside the column falls
    /// between its lines, so lines of this column are seldom on adjacent rows and the
    /// pairs [`Self::columns_read_as_prose`] counts are few; a sidebar of short complete
    /// entries would dilute them besides. Nothing here reads the next line's case, which
    /// is no sign of a run-on in a language that capitalises its nouns.
    fn column_is_a_text_flow(rows: &[TableRowData], columns: &[f32], col: usize) -> bool {
        const MIN_LINES: usize = 8;
        const MIN_WORDS_PER_LINE: usize = 6;
        const MEASURE_BAND: f32 = 1.0 / 6.0;
        let all_spans: Vec<&TextSpan> = rows.iter().flat_map(|r| r.spans.iter()).collect();
        if all_spans
            .iter()
            .any(|s| has_cjk_text(std::slice::from_ref(s)))
        {
            return false;
        }
        // (words, right edge, closed by a stop) of each row's text in this column.
        let mut lines: Vec<(usize, f32, bool)> = Vec::new();
        for row in rows {
            let mut words = 0usize;
            let mut right = f32::MIN;
            let mut closed = false;
            for span in &row.spans {
                let text = span.text.trim();
                let column = columns
                    .iter()
                    .rposition(|&cs| span.x >= cs - 5.0)
                    .unwrap_or(0);
                if column != col || text.is_empty() {
                    continue;
                }
                let width = if span.width > 0.0 {
                    span.width
                } else {
                    text.chars().count() as f32 * span.font_size * 0.55
                };
                words += text.split_whitespace().count();
                right = right.max(span.x + width);
                closed = text.ends_with(['.', ':', ';', '!', '?', ')', ']']);
            }
            if words > 0 {
                lines.push((words, right, closed));
            }
        }
        if lines.len() < MIN_LINES {
            return false;
        }
        let words: usize = lines.iter().map(|l| l.0).sum();
        if words < lines.len() * MIN_WORDS_PER_LINE {
            return false;
        }
        let widest = lines.iter().map(|l| l.1).fold(f32::MIN, f32::max);
        let measure = widest - columns[col];
        if measure <= 0.0 {
            return false;
        }
        let at_measure = lines
            .iter()
            .filter(|l| l.1 >= widest - measure * MEASURE_BAND)
            .count();
        let open = lines.iter().filter(|l| !l.2).count();
        at_measure * 2 > lines.len() && open * 2 > lines.len()
    }

    /// Whether the region is a table of contents: the last column holds page
    /// references — arabic numbers that never decrease and do not mostly repeat, or roman
    /// numerals for front matter — on most rows, and the entries before them are text.
    pub(crate) fn is_table_of_contents(cells: &[Vec<String>]) -> bool {
        let Some(last) = cells.first().map(|r| r.len().saturating_sub(1)) else {
            return false;
        };
        if last == 0 {
            return false;
        }
        let is_roman = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| matches!(c.to_ascii_lowercase(), 'i' | 'v' | 'x' | 'l' | 'c'))
        };
        let mut pages: Vec<u32> = Vec::new();
        let mut front_matter = std::collections::HashSet::new();
        let mut referenced_rows = 0usize;
        for row in cells {
            let page = row[last].as_str();
            if page.is_empty() {
                continue;
            }
            if let Ok(n) = page.parse::<u32>() {
                pages.push(n);
            } else if is_roman(page) {
                front_matter.insert(page);
            } else {
                return false;
            }
            if row[..last].iter().all(String::is_empty) {
                return false;
            }
            referenced_rows += 1;
        }
        // One quantity down the rows is a column of figures.
        let rising = pages.windows(2).filter(|w| w[0] < w[1]).count();
        let is_paged = pages.len() >= 2 && rising > 0 && (rising + 1) * 2 >= pages.len();
        (is_paged || (pages.len() < 2 && front_matter.len() >= 2))
            && referenced_rows >= 3
            && referenced_rows * 4 >= cells.len() * 3
            && pages.windows(2).all(|w| w[0] <= w[1])
    }

    /// Check if the detected table actually represents a multi-column page layout.
    ///
    /// A 2-column document layout (newspaper, academic paper) presents at the span
    /// level identically to a 2-column table: both have spans aligned to two X edges.
    /// The distinguishing signal is *fill ratio*: in a 2-col page layout each row's
    /// text approaches the full column width, while table cells contain short content.
    ///
    /// Heuristic (all must hold to classify as page layout):
    ///   1. exactly 2 columns
    ///   2. row count is large (> 12)
    ///   3. estimated text width per cell ≥ 60% of the column width on average
    fn is_multicolumn_layout(rows: &[TableRowData], columns: &[f32], _right_x: f32) -> bool {
        // Need at least 2 columns and a substantial number of rows (page-scale extent).
        if columns.len() < 2 || rows.len() < 8 {
            return false;
        }

        let all_spans: Vec<TextSpan> = rows.iter().flat_map(|r| r.spans.iter().cloned()).collect();
        let cjk = has_cjk_text(&all_spans);
        let factor = if cjk { 1.0 } else { 0.55 };

        // Compute the actual right extent using estimated span widths
        // (TextSpan.width is often 0.0 — fall back to char-based estimate).
        let est_span_right = |span: &TextSpan| -> f32 {
            let w = if span.width > 0.0 {
                span.width
            } else {
                span.text.chars().count() as f32 * span.font_size * factor
            };
            span.x + w
        };
        let right_extent = all_spans.iter().map(est_span_right).fold(0.0_f32, f32::max);

        // Compute per-column widths
        let mut col_widths: Vec<f32> = Vec::with_capacity(columns.len());
        for i in 0..columns.len() {
            let w = if i + 1 < columns.len() {
                columns[i + 1] - columns[i]
            } else {
                right_extent - columns[i]
            };
            col_widths.push(w);
        }
        log::debug!(
            "TableDetector: multicolumn entered rows={} cols={} right_extent={:.0} col_widths={:?}",
            rows.len(),
            columns.len(),
            right_extent,
            col_widths
        );

        // For each column, accumulate fill ratios from rows that have content there.
        let mut per_col_ratios: Vec<Vec<f32>> = vec![Vec::new(); columns.len()];

        for row in rows {
            // Per-column max span width on this row
            let mut per_col_max = vec![0.0f32; columns.len()];
            let mut per_col_chars = vec![0usize; columns.len()];

            for span in &row.spans {
                // Find the column this span belongs to (closest col_start <= span.x)
                let mut col_idx = 0;
                for (i, &cs) in columns.iter().enumerate() {
                    if span.x >= cs - 5.0 {
                        col_idx = i;
                    } else {
                        break;
                    }
                }
                let w_est = if span.width > 0.0 {
                    span.width
                } else {
                    span.text.chars().count() as f32 * span.font_size * factor
                };
                per_col_chars[col_idx] += span.text.chars().count();
                if w_est > per_col_max[col_idx] {
                    per_col_max[col_idx] = w_est;
                }
            }

            for (i, chars) in per_col_chars.iter().enumerate() {
                if *chars > 0 {
                    per_col_ratios[i].push((per_col_max[i] / col_widths[i]).min(2.0));
                }
            }
        }

        // Count columns whose used rows have high average fill (page-layout-like).
        let avg = |v: &[f32]| -> f32 {
            if v.is_empty() {
                0.0
            } else {
                v.iter().sum::<f32>() / v.len() as f32
            }
        };
        let mut layout_cols = 0usize;
        for (i, ratios) in per_col_ratios.iter().enumerate() {
            let a = avg(ratios);
            log::debug!(
                "TableDetector: multicolumn col {} — width={:.0} rows_with_text={}, avg_fill={:.2}",
                i,
                col_widths[i],
                ratios.len(),
                a
            );
            // Narrow columns (<80pt) are likely indent edges, not real column starts.
            // Skip them but don't disqualify the layout as a whole.
            if col_widths[i] < 80.0 {
                continue;
            }
            if ratios.len() >= 4 && a >= 0.6 {
                layout_cols += 1;
            }
        }

        // ≥ 2 columns each filled tightly across many rows ⇒ page layout.
        let is_layout = layout_cols >= 2;
        log::debug!(
            "TableDetector: multicolumn check rows={} cols={} layout_cols={} => {}",
            rows.len(),
            columns.len(),
            layout_cols,
            if is_layout {
                "REJECT-AS-LAYOUT"
            } else {
                "keep-as-table"
            }
        );

        is_layout
    }

    /// Check if detected table rows actually represent a numbered or bulleted list.
    ///
    /// When a PDF has a numbered list like "1. Item", the number and text often
    /// become separate spans at different X positions, which looks like a multi-column
    /// table to the detector. This method catches that false positive.
    fn is_list_pattern(&self, rows: &[TableRowData], columns: &[f32]) -> bool {
        if columns.len() < 2 || rows.is_empty() {
            return false;
        }

        let mut bullet_count = 0;
        let mut number_count = 0;

        for row in rows {
            if row.spans.is_empty() {
                continue;
            }

            // Check the leftmost span in this row
            let first_span = row
                .spans
                .iter()
                .min_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));

            if let Some(span) = first_span {
                let text = span.text.trim();
                if is_bullet_marker(text) && !signs_the_next_run(span, &row.spans) {
                    bullet_count += 1;
                } else if is_number_marker(text) {
                    number_count += 1;
                }
            }
        }

        let bullet_ratio = bullet_count as f32 / rows.len() as f32;
        let total_ratio = (bullet_count + number_count) as f32 / rows.len() as f32;
        log::debug!(
            "TableDetector: list markers: bullets={}, numbers={}, total rows={}, bullet_ratio={:.2}, total_ratio={:.2}",
            bullet_count,
            number_count,
            rows.len(),
            bullet_ratio,
            total_ratio
        );

        // Bullet markers (•, -, etc.) are almost never real table data
        if bullet_ratio >= 0.5 {
            return true;
        }

        // For numbered markers, only reject 2-column tables to avoid
        // false-negatives on real tables with numbered first columns
        if columns.len() == 2 && total_ratio >= 0.5 {
            return true;
        }

        false
    }
}

/// The fewest rows of a name and a short value that are a grid.
const MIN_ROWS_OF_TWO: usize = 4;
/// The furthest such values start from where their names do, in ems.
const NAMES_MAX_EMS: f32 = 12.0;
/// The widest a column's cells may be on average, in ems: a column of text is wider.
const CELL_MAX_EMS: f32 = 8.0;
/// How far apart the ends of the text before a column must lie, in ems, to show that the column
/// was put where it is.
const ENDS_SPREAD_EM: f32 = 0.5;

/// What a line of a grid of names and values holds (see [`paired_grids`]).
#[derive(Clone, Copy, PartialEq)]
enum PairLine {
    Both,
    Name,
    Value,
}

/// The names with short values beside them that [`placed_grids`] cannot tell by the starts of their
/// spans alone: a name of several words, each its own span, and a name that goes on over more lines
/// than its value has. Each row holds all the lines of its name.
///
/// The value stands level with the first line of such a name, or with the middle of them all. A
/// line under a name goes on with it only where its first word had no room beside the line above:
/// any other is a name without a value.
fn paired_grids(rows: &[TableRowData]) -> Vec<(Vec<TableRowData>, Vec<f32>)> {
    /// The widest space between two words, in ems.
    const WORD_SPACE_EM: f32 = 0.6;
    /// How far apart the lines of one name may be, in ems.
    const PITCH_EM: f32 = 2.2;
    /// The least room between a name and its value, in ems.
    const ROOM_EM: f32 = 0.75;
    /// The most places looked at for the values of a row's name to start.
    const MAX_STARTS: usize = 6;

    let line_of = |row: &TableRowData, name_at: f32, value_at: f32| -> Option<PairLine> {
        let size = row.spans.first()?.font_size;
        let plain =
            |s: &TextSpan| s.width_measured && !s.is_rotated() && !s.is_monospace && s.x > 0.0;
        let split = row.spans.iter().position(|s| s.x >= value_at - SAME_EDGE);
        let (name, value) = row.spans.split_at(split.unwrap_or(row.spans.len()));
        let one_run = |part: &[TextSpan], at: f32| {
            part.first().is_none_or(|s| (s.x - at).abs() <= SAME_EDGE)
                && part
                    .windows(2)
                    .all(|w| w[1].x - w[0].ink_extent().1 <= size * WORD_SPACE_EM)
        };
        if !row.spans.iter().all(plain) || !one_run(name, name_at) || !one_run(value, value_at) {
            return None;
        }
        match (name.is_empty(), value.is_empty()) {
            (false, false) => Some(PairLine::Both),
            (false, true) => Some(PairLine::Name),
            _ => Some(PairLine::Value),
        }
    };
    // Where the text of a line starts and ends left of `value_at`.
    let name_width = |row: &TableRowData, value_at: f32| {
        let names = row.spans.iter().filter(|s| s.x < value_at - SAME_EDGE);
        names.map(|s| s.ink_extent().1).fold(f32::MIN, f32::max) - row.spans[0].x
    };
    let goes_on = |upper: &TableRowData, lower: &TableRowData, value_at: f32| {
        let (first, above) = (&lower.spans[0], &upper.spans[0]);
        let size = first.font_size;
        let word = first
            .text
            .split_whitespace()
            .next()
            .map_or(0, |w| w.chars().count());
        let chars = first.text.trim().chars().count().max(1);
        let (start, end) = first.ink_extent();
        let word = (end - start) * word as f32 / chars as f32;
        let room = value_at - above.x - size * ROOM_EM;
        (above.font_size - size).abs() <= size * 0.05
            && upper.y - lower.y <= size * PITCH_EM
            && name_width(upper, value_at) + size * 0.25 + word > room
    };
    // The rows from `start` on, as the lines each has, their values level with the middle of their
    // names (`centred`) or with the first line of them.
    let read = |start: usize, name_at: f32, value_at: f32, centred: bool| {
        let line = |i: usize| rows.get(i).and_then(|r| line_of(r, name_at, value_at));
        let on = |i: usize| goes_on(&rows[i], &rows[i + 1], value_at);
        let mut found: Vec<std::ops::Range<usize>> = Vec::new();
        let mut i = start;
        loop {
            let mut end = i + 1;
            match line(i) {
                Some(PairLine::Both) if centred => {}
                Some(PairLine::Both) => {
                    while line(end) == Some(PairLine::Name) && on(end - 1) {
                        end += 1;
                    }
                }
                Some(PairLine::Name) if centred => {
                    while line(end) == Some(PairLine::Name) && on(end - 1) {
                        end += 1;
                    }
                    let over = end - i;
                    // The value's own line, between two of the name's or level with the middle one.
                    let mut above = end - 1;
                    match line(end) {
                        Some(PairLine::Both) if on(above) => above = end,
                        Some(PairLine::Value) => {}
                        _ => break,
                    }
                    for next in end + 1..=end + over {
                        if line(next) != Some(PairLine::Name)
                            || !goes_on(&rows[above], &rows[next], value_at)
                        {
                            return found;
                        }
                        above = next;
                    }
                    end += over + 1;
                }
                _ => break,
            }
            found.push(i..end);
            i = end;
        }
        found
    };

    let mut grids = Vec::new();
    let mut start = 0;
    while start < rows.len() {
        let first = &rows[start];
        let name_at = first.spans.first().map_or(0.0, |s| s.x);
        let size = first.spans.first().map_or(0.0, |s| s.font_size);
        // The first row with a value has it within the lines its name takes.
        let mut starts: Vec<f32> = rows[start..]
            .iter()
            .take(3)
            .flat_map(|r| r.spans.iter().map(|s| s.x))
            .filter(|&x| x > name_at + size && x <= name_at + size * NAMES_MAX_EMS)
            .collect();
        starts.sort_by(f32::total_cmp);
        starts.dedup_by(|a, b| (*a - *b).abs() <= SAME_EDGE);
        starts.truncate(MAX_STARTS);
        let best = starts
            .iter()
            .flat_map(|&value_at| {
                [false, true].map(|c| (read(start, name_at, value_at, c), value_at))
            })
            .max_by_key(|(found, _)| (found.len(), found.last().map(|lines| lines.end)));
        let Some((found, value_at)) = best.filter(|(f, _)| f.len() >= MIN_ROWS_OF_TWO) else {
            start += 1;
            continue;
        };
        let end = found[found.len() - 1].end;
        let lines = &rows[start..end];
        let names: Vec<f32> = lines
            .iter()
            .filter(|r| r.spans[0].x < value_at - SAME_EDGE)
            .map(|r| name_width(r, value_at))
            .collect();
        let values: Vec<f32> = lines
            .iter()
            .filter_map(|r| {
                let last = r.spans.last()?;
                (last.x >= value_at - SAME_EDGE).then(|| last.ink_extent().1 - value_at)
            })
            .collect();
        let short = |widths: &[f32]| {
            widths.iter().sum::<f32>() <= size * CELL_MAX_EMS * widths.len() as f32
        };
        let (least, most) = names
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), &w| (l.min(w), h.max(w)));
        // The colons after the blanks of a form stand one under the other, and are no values.
        let written = lines.iter().all(|r| {
            let value = r.spans.iter().filter(|s| s.x >= value_at - SAME_EDGE);
            let value: String = value.map(|s| s.text.as_str()).collect();
            value.is_empty() || value.contains(char::is_alphanumeric)
        });
        // What the starts of the spans tell alone is for `placed_grids`, and a column it finds among
        // the values makes them cells of their own.
        let told = lines.iter().all(|r| r.spans.len() == 2)
            || placed_grids(lines)
                .iter()
                .any(|(_, starts)| starts.len() > 2);
        if !told
            && written
            && short(&names)
            && short(&values)
            && most - least > size * ENDS_SPREAD_EM
        {
            let grid = found
                .into_iter()
                .map(|lines| {
                    let mut row = rows[lines.start].clone();
                    for line in &rows[lines.start + 1..lines.end] {
                        row.spans.extend(line.spans.iter().cloned());
                        row.sources.extend(line.sources.iter().copied());
                    }
                    row
                })
                .collect();
            grids.push((grid, vec![name_at, value_at]));
        }
        start = end;
    }
    grids
}

/// The runs of rows whose text was put at its columns rather than let flow there, with where the
/// columns start.
///
/// In a line of text a word starts a word space after the one before it ends. Where three rows
/// or more start every one of their runs at the same places and yet the runs before them end at
/// different ones, the places were given: the rows are cells, however narrow the columns and
/// however small the room between them -- a table without rules or padding leaves none beside its
/// widest cell. Three columns at least, since a term and the text beside it start at two places
/// too -- or four rows or more of a name and a short value right beside the names, as letters and
/// forms begin with (`Date | 3 May`): read a column at a time, the values lose their names.
fn placed_grids(rows: &[TableRowData]) -> Vec<(std::ops::Range<usize>, Vec<f32>)> {
    const MIN_ROWS: usize = 3;
    const MIN_COLUMNS: usize = 2;

    let readable = |row: &TableRowData| {
        row.spans.len() >= MIN_COLUMNS
            && row
                .spans
                .iter()
                .all(|s| s.width_measured && !s.is_rotated() && !s.is_monospace)
    };
    let same_starts = |a: &TableRowData, b: &TableRowData| {
        a.spans.len() == b.spans.len()
            && a.spans
                .iter()
                .zip(&b.spans)
                .all(|(a, b)| (a.x - b.x).abs() <= SAME_EDGE)
    };
    let is_placed = |grid: &[TableRowData]| {
        let size = grid[0].spans[0].font_size;
        let columns = grid[0].spans.len();
        if columns == 2
            && (grid.len() < MIN_ROWS_OF_TWO
                || grid[0].spans[1].x - grid[0].spans[0].x > size * NAMES_MAX_EMS)
        {
            return false;
        }
        let mut placed = false;
        for c in 0..columns {
            let widths = grid.iter().map(|r| r.spans[c].ink_extent());
            let mean = widths.clone().map(|(l, r)| r - l).sum::<f32>() / grid.len() as f32;
            if mean > size * CELL_MAX_EMS {
                return false;
            }
            if c + 1 < columns {
                let (low, high) = widths
                    .map(|(_, r)| r)
                    .fold((f32::MAX, f32::MIN), |(l, h), r| (l.min(r), h.max(r)));
                placed |= high - low > size * ENDS_SPREAD_EM;
            }
        }
        placed
    };
    let mut grids = Vec::new();
    let mut start = 0;
    while start < rows.len() {
        let mut end = start + 1;
        if readable(&rows[start]) {
            while end < rows.len() && readable(&rows[end]) && same_starts(&rows[start], &rows[end])
            {
                end += 1;
            }
            if end - start >= MIN_ROWS && is_placed(&rows[start..end]) {
                let starts = rows[start].spans.iter().map(|s| s.x).collect();
                grids.push((start..end, starts));
            }
        }
        start = end;
    }
    grids
}

/// Where the text before `next` ends once the small print raised or lowered beside `row` is
/// counted: `end`, or the end of the last sub- or superscript that stands between.
fn scripts_end(rows: &[TableRowData], row: &TableRowData, end: f32, next: &TextSpan) -> f32 {
    let size = next.font_size;
    rows.iter()
        .filter(|other| other.y != row.y && (other.y - row.y).abs() < size)
        .flat_map(|other| &other.spans)
        .filter(|s| s.font_size < size * 0.85 && s.x < next.x && s.x + s.width <= next.x + 1.0)
        .fold(end, |end, s| end.max(s.x + s.width))
}

/// The width of the word spaces of `row` when it is a line justified by stretching them.
///
/// Every word space of such a line is as wide as the next whatever the words between them, which
/// no row of cells is: its cells start where the columns do.
fn stretched_word_space(row: &TableRowData) -> Option<f32> {
    const MIN_SPACES: usize = 5;
    const WIDEST_EM: f32 = 1.5;
    const SAME_EM: f32 = 0.1;
    let size = row.spans.first()?.font_size;
    let mut spans: Vec<&TextSpan> = row.spans.iter().collect();
    spans.sort_by(|a, b| a.x.total_cmp(&b.x));
    let gaps: Vec<(f32, f32)> = spans
        .windows(2)
        .map(|pair| (pair[1].x - (pair[0].x + pair[0].width), pair[0].width))
        .collect();
    let widest = gaps.iter().map(|&(gap, _)| gap).fold(0.0, f32::max);
    if widest > size * WIDEST_EM {
        return None;
    }
    let even: Vec<f32> = gaps
        .iter()
        .filter(|&&(gap, _)| widest - gap <= size * SAME_EM)
        .map(|&(_, width)| width)
        .collect();
    let narrowest = even.iter().copied().fold(f32::MAX, f32::min);
    let broadest = even.iter().copied().fold(0.0, f32::max);
    (even.len() >= MIN_SPACES && broadest >= narrowest * 2.0).then_some(widest)
}

/// Tables whose cells wrap, drawn without rules: the rows, each with all the lines of its cells,
/// and where the columns start.
///
/// The cells of a row need not share a line -- each is centred in the height of the tallest -- so
/// their lines interleave, and only the space above and below a row reaches across every column.
/// A row of three labels or more says how many columns there are; the lines under it that keep to
/// as many columns are its body, and the bands of them parted by more than the pitch of a cell's
/// own lines are the rows.
fn banded_grids(rows: &[TableRowData]) -> Vec<(Vec<TableRowData>, Vec<f32>)> {
    const MIN_COLUMNS: usize = 3;
    const MIN_BANDS: usize = 2;
    const MAX_CELL_LINES: usize = 8;
    // The furthest one line of a table stands below another, in ems.
    const REACH_EM: f32 = 5.0;
    // How far left of where a column has started a line of it may start, in ems.
    const OUTDENT_EM: f32 = 0.5;

    let is_header = |row: &TableRowData| {
        let runs = runs_of(row);
        runs.len() >= MIN_COLUMNS
            && row
                .spans
                .iter()
                .all(|s| s.width_measured && !s.is_rotated())
            && runs.iter().all(|run| {
                run.text.starts_with(char::is_alphabetic)
                    && run.text.split_whitespace().count() <= HEADER_MAX_WORDS
                    && !run.text.contains(':')
                    && !run.text.ends_with(['.', ',', ';'])
            })
    };

    let mut grids = Vec::new();
    let mut start = 0;
    while start < rows.len() {
        let header = start;
        start += 1;
        if !is_header(&rows[header]) {
            continue;
        }
        let size = rows[header].spans[0].font_size;
        // What each column covers so far, and the heights its lines stand at.
        let mut columns: Vec<(f32, f32)> = runs_of(&rows[header])
            .iter()
            .map(|run| (run.left, run.right))
            .collect();
        let mut lines: Vec<Vec<f32>> = vec![vec![rows[header].y]; columns.len()];
        let mut placed: Vec<Vec<usize>> = Vec::new();
        let mut end = header + 1;
        while end < rows.len() && rows[end - 1].y - rows[end].y <= size * REACH_EM {
            let mut wider = columns.clone();
            let Some(at) = columns_of(&rows[end], &mut wider, size * OUTDENT_EM) else {
                break;
            };
            columns = wider;
            for (n, &c) in at.iter().enumerate() {
                if n == 0 || at[n - 1] != c {
                    lines[c].push(rows[end].y);
                }
            }
            placed.push(at);
            end += 1;
        }

        // The pitch of a cell's lines: the least any column steps by. Columns that never step by
        // less than their rows do have no wrapped cell, and nothing here to tell.
        let pitch = lines
            .iter()
            .flat_map(|ys| ys.windows(2).map(|w| w[0] - w[1]))
            .filter(|&step| step >= size * 0.8)
            .fold(f32::MAX, f32::min);
        let mut bands: Vec<std::ops::Range<usize>> = Vec::new();
        for i in header + 1..end {
            let apart = rows[i - 1].y - rows[i].y > pitch * CELL_BREAK_PITCH;
            match bands.last_mut() {
                Some(band) if !apart => band.end = i + 1,
                _ if apart => bands.push(i..i + 1),
                // The first line stands right under the labels: they head no table of bands.
                _ => break,
            }
        }
        let filled = |band: &std::ops::Range<usize>| {
            let mut at: Vec<usize> = band
                .clone()
                .flat_map(|i| placed[i - header - 1].iter().copied())
                .collect();
            at.sort_unstable();
            at.dedup();
            at.len()
        };
        // A line across one column is a title or a note under the table.
        let keep = bands
            .iter()
            .position(|band| filled(band) < 2)
            .unwrap_or(bands.len());
        bands.truncate(keep);
        let full = bands.iter().filter(|b| filled(b) == columns.len()).count();
        // A cell of many lines is a column of the page's text beside a table.
        let flows = bands.iter().any(|band| {
            (0..columns.len()).any(|c| {
                let lines = band.clone().filter(|i| placed[i - header - 1].contains(&c));
                lines.count() > MAX_CELL_LINES
            })
        });
        let further = || bands.iter().flat_map(|b| b.start + 1..b.end);
        // Of a row's further lines most stand in some columns only. Rows of one line each, set in
        // groups with a space between, fill every column on every line.
        let partial = further()
            .filter(|&i| {
                let mut at = placed[i - header - 1].clone();
                at.dedup();
                at.len() < columns.len()
            })
            .count();
        if bands.len() < MIN_BANDS
            || flows
            || full * 3 < bands.len() * 2
            || partial == 0
            || partial * 3 < further().count() * 2
        {
            continue;
        }
        let last = bands[bands.len() - 1].end;
        let mut grid = vec![rows[header].clone()];
        for band in &bands {
            let mut row = rows[band.start].clone();
            for line in &rows[band.start + 1..band.end] {
                row.spans.extend(line.spans.iter().cloned());
                row.sources.extend(line.sources.iter().copied());
            }
            grid.push(row);
        }
        grids.push((grid, columns.iter().map(|&(left, _)| left).collect()));
        start = last;
    }
    grids
}

/// The column of each span of `row`, `columns` being what every column covers so far, widened by
/// them; `None` when the row does not keep to these columns: a span reaches into two, stands left
/// of the first by more than `outdent`, or the row is one line of text.
fn columns_of(row: &TableRowData, columns: &mut [(f32, f32)], outdent: f32) -> Option<Vec<usize>> {
    let first_left = columns[0].0;
    let mut at = Vec::with_capacity(row.spans.len());
    let mut before: Option<(usize, f32)> = None;
    for span in &row.spans {
        if !span.width_measured || span.is_rotated() {
            return None;
        }
        let (left, right) = span.ink_extent();
        let over = |&(l, r): &(f32, f32)| left < r && l < right;
        let c = match columns.iter().position(over) {
            Some(c) => c,
            // Over none: the next word of the span before it, or text further right in the
            // column it stands in.
            None => match before {
                Some((c, end)) if left - end <= span.font_size * CELL_GAP_EM => c,
                _ => columns.iter().rposition(|&(l, _)| l <= left + outdent)?,
            },
        };
        if columns.get(c + 1).is_some_and(|&(l, _)| right > l) {
            return None;
        }
        let (l, r) = columns[c];
        if c == 0 && left < l - outdent {
            return None;
        }
        if c > 0 && left < columns[c - 1].1 {
            return None;
        }
        columns[c] = (l.min(left), r.max(right));
        before = Some((c, right));
        at.push(c);
    }
    // One run of text under several columns, or set out to the left of the first, is a line of
    // text whose words happen to start where they do.
    let mut under = at.clone();
    under.dedup();
    let set_out = row.spans[0].x + 1.0 < first_left;
    if under.len() > 1 && (under.len() > 2 || set_out) && separated_runs(row) == 1 {
        return None;
    }
    Some(at)
}

/// Tables whose cells are centred, across and down: the rows, each with the lines of its name, and
/// where the columns start.
///
/// The cells of a centred column share neither a left nor a right edge, only their middle, and the
/// figures of a row whose name takes two lines stand between those lines, on neither. So: rows of
/// three cells or more whose middles agree, a wide cell over a narrow one in some column, with
/// nothing between them but what stands left of their cells -- the names, each line of which
/// belongs to the nearest row.
fn centred_grids(rows: &[TableRowData]) -> Vec<(Vec<TableRowData>, Vec<f32>)> {
    const MIN_ROWS: usize = 3;
    const MIN_COLUMNS: usize = 3;
    const SAME_MIDDLE_EM: f32 = 0.2;
    // How much wider than another a cell of a centred column must be, in ems.
    const WIDER_EM: f32 = 1.0;

    let middle = |s: &TextSpan| {
        let (left, right) = s.ink_extent();
        (left + right) / 2.0
    };
    let is_row_of_cells = |row: &TableRowData| {
        row.spans.len() >= MIN_COLUMNS
            && separated_runs(row) == row.spans.len()
            && row.spans.iter().all(|s| {
                s.width_measured && !s.is_rotated() && s.text.chars().any(char::is_alphanumeric)
            })
    };
    // Compared from the right: a row whose name takes one line has it on the row itself.
    let same_middles = |a: &TableRowData, b: &TableRowData, columns: usize| {
        a.spans
            .iter()
            .rev()
            .zip(b.spans.iter().rev())
            .take(columns)
            .all(|(a, b)| (middle(a) - middle(b)).abs() <= a.font_size * SAME_MIDDLE_EM)
    };

    let mut grids = Vec::new();
    let mut start = 0;
    while start < rows.len() {
        let first = start;
        start += 1;
        if !is_row_of_cells(&rows[first]) {
            continue;
        }
        let mut columns = rows[first].spans.len();
        let mut own = vec![first];
        for i in first + 1..rows.len() {
            if !is_row_of_cells(&rows[i]) {
                if rows[i].spans.len() >= MIN_COLUMNS {
                    break;
                }
                continue;
            }
            let shared = columns.min(rows[i].spans.len());
            let odd = own
                .iter()
                .chain([&i])
                .any(|&r| rows[r].spans.len() - shared > 1);
            if odd || !same_middles(&rows[first], &rows[i], shared) {
                break;
            }
            columns = shared;
            own.push(i);
        }
        if own.len() < MIN_ROWS {
            continue;
        }
        let column = |c: usize| {
            own.iter().map(move |&r| {
                let row = &rows[r];
                row.spans[row.spans.len() - columns + c].ink_extent()
            })
        };
        let lefts: Vec<f32> = (0..columns)
            .map(|c| column(c).map(|(left, _)| left).fold(f32::MAX, f32::min))
            .collect();
        let size = rows[first].spans[0].font_size;
        let is_centred = (0..columns).any(|c| {
            let widths = column(c).map(|(left, right)| right - left);
            let (low, high) = widths.fold((f32::MAX, 0.0f32), |(l, h), w| (l.min(w), h.max(w)));
            high - low > size * WIDER_EM
        });
        if !is_centred {
            continue;
        }

        let last = own[own.len() - 1];
        let nearest = |y: f32| {
            (0..own.len())
                .min_by(|&a, &b| {
                    let far = |i: usize| (rows[own[i]].y - y).abs();
                    far(a).total_cmp(&far(b))
                })
                .unwrap_or(0)
        };
        // What stands beside the cells: a line of a name, or a mark raised at a cell's end.
        let is_mark = |s: &TextSpan, row: &TableRowData| {
            row.spans.iter().any(|cell| {
                let end = cell.ink_extent().1;
                s.font_size < cell.font_size * 0.85 && (s.x - end).abs() <= cell.font_size * 0.3
            })
        };
        let is_beside = |i: usize| {
            let row = &rows[own[nearest(rows[i].y)]];
            rows[i]
                .spans
                .iter()
                .all(|s| s.ink_extent().1 < lefts[0] || is_mark(s, row))
        };
        if (first..last).any(|i| !own.contains(&i) && !is_beside(i)) {
            continue;
        }
        // A name's lines go as far below its row as above it.
        let above = (first..last)
            .filter(|&i| !own.contains(&i) && nearest(rows[i].y) == own.len() - 1)
            .flat_map(|i| rows[i].spans.iter().map(|s| s.y - rows[last].y))
            .fold(0.0, f32::max);
        let end = (last + 1..rows.len())
            .take_while(|&i| rows[last].y - rows[i].y <= above + size * 0.25 && is_beside(i))
            .last()
            .unwrap_or(last);

        let mut joined: Vec<TableRowData> = own
            .iter()
            .map(|&r| TableRowData {
                y: rows[r].y,
                spans: Vec::new(),
                sources: Vec::new(),
            })
            .collect();
        for row in &rows[first..=end] {
            let at = nearest(row.y);
            joined[at].spans.extend(row.spans.iter().cloned());
            joined[at].sources.extend(&row.sources);
        }
        for (row, &r) in joined.iter_mut().zip(&own) {
            // A mark reads after the cell it stands at.
            let (marks, mut spans): (Vec<TextSpan>, Vec<TextSpan>) = std::mem::take(&mut row.spans)
                .into_iter()
                .partition(|s| s.x >= lefts[0] && s.y != rows[r].y && is_mark(s, &rows[r]));
            spans.extend(marks);
            row.spans = spans;
        }
        let mut starts = lefts.clone();
        let name = joined
            .iter()
            .flat_map(|row| &row.spans)
            .filter(|s| s.ink_extent().1 < lefts[0])
            .map(|s| s.x)
            .reduce(f32::min);
        if let Some(name) = name {
            starts.insert(0, name);
        }
        grids.push((joined, starts));
        start = end + 1;
    }
    grids
}

/// Lists of names and what each has: rows of one number of cells, two or more, some column of
/// which is centred or set flush right, so that its cells begin at no common place. The rows and
/// where the columns start.
///
/// The space between two columns of a list is told by all of its rows leaving it, and the columns
/// by their cells ending, or having their middle, at one place. What stands centred beside text
/// centred as well -- the names of two authors, each over an address -- is a list only when it is
/// figures.
fn set_off_grids(rows: &[TableRowData]) -> Vec<(Vec<TableRowData>, Vec<f32>)> {
    const MIN_ROWS: usize = 4;
    // How far apart the edges or the middles of a column's cells may stand, in ems.
    const SAME_PLACE_EM: f32 = 0.25;
    // How many of a column's cells stand at its place, of five.
    const AT_PLACE_OF_5: usize = 4;
    // The narrowest space between two columns, and the furthest one row stands below another.
    const GUTTER_EM: f32 = 1.0;
    const REACH_EM: f32 = 3.0;
    // The most lines the names of its columns take.
    const MAX_HEAD: usize = 3;

    let is_measured = |row: &TableRowData| {
        row.spans
            .iter()
            .all(|s| s.width_measured && !s.is_rotated())
    };
    // A currency sign set apart from its amount is one cell with it.
    let cells_of = |row: &TableRowData| {
        let mut cells: Vec<Run> = Vec::new();
        for run in runs_of(row) {
            match cells.last_mut() {
                Some(sign) if matches!(sign.text.trim(), "$" | "€" | "£" | "¥" | "₩") => {
                    sign.right = run.right;
                    sign.text.push_str(&run.text);
                }
                _ => cells.push(run),
            }
        }
        cells
    };
    let runs: Vec<Vec<Run>> = rows
        .iter()
        .map(|row| {
            if is_measured(row) {
                cells_of(row)
            } else {
                Vec::new()
            }
        })
        .collect();

    let mut grids = Vec::new();
    let mut start = 0;
    while start < rows.len() {
        let first = start;
        start += 1;
        let columns = runs[first].len();
        if columns < 2 {
            continue;
        }
        let size = rows[first].spans[0].font_size;
        let mut extents: Vec<(f32, f32)> = runs[first].iter().map(|r| (r.left, r.right)).collect();
        let mut end = first + 1;
        while end < rows.len()
            && runs[end].len() == columns
            && rows[end - 1].y - rows[end].y <= size * REACH_EM
        {
            let mut wider = extents.clone();
            for (extent, run) in wider.iter_mut().zip(&runs[end]) {
                *extent = (extent.0.min(run.left), extent.1.max(run.right));
            }
            if wider.windows(2).any(|p| p[1].0 - p[0].1 < size * GUTTER_EM) {
                break;
            }
            extents = wider;
            end += 1;
        }
        if end - first < MIN_ROWS {
            continue;
        }
        // Where most of a column's cells have their `place`, and how many of them do.
        let common = |place: &dyn Fn(&Run) -> f32, c: usize| {
            let mut at: Vec<f32> = runs[first..end].iter().map(|row| place(&row[c])).collect();
            at.sort_by(f32::total_cmp);
            (0..at.len())
                .map(|i| {
                    let most = at[i..].partition_point(|x| x - at[i] <= size * SAME_PLACE_EM);
                    (at[i], most)
                })
                .max_by_key(|&(_, most)| most)
                .unwrap_or((0.0, 0))
        };
        let stand_together = |place: &dyn Fn(&Run) -> f32, c: usize| {
            common(place, c).1 * 5 >= (end - first) * AT_PLACE_OF_5
        };
        let at_left = |c: usize| stand_together(&|run| run.left, c);
        let set_off = |c: usize| {
            stand_together(&|run| run.right, c)
                || stand_together(&|run| (run.left + run.right) / 2.0, c)
        };
        let holds_figures = |c: usize| {
            let figures = runs[first..end]
                .iter()
                .filter(|row| is_figure(&row[c].text));
            figures.count() * 5 >= (end - first) * AT_PLACE_OF_5
        };
        // Lines of running text all as wide as their column: a justified paragraph, whose indented
        // first lines leave its left edge for it to look flush right. Its edges are where most of
        // its lines begin and end: an opening quotation mark may hang out of it.
        let is_justified = |c: usize| {
            let (left, _) = common(&|run| run.left, c);
            let (right, _) = common(&|run| run.right, c);
            let at = |x: f32, edge: f32| (0.0..=size * SAME_PLACE_EM).contains(&(x - edge));
            let full = |row: &&Vec<Run>| at(row[c].left, left) && at(row[c].right, right);
            right - left >= size * super::layout::RUNNING_LINE_EM
                && runs[first..end].iter().filter(full).count() * 2 >= end - first
        };
        let is_list = !(0..columns).any(is_justified)
            && (0..columns).all(|c| at_left(c) || set_off(c))
            && (1..columns).any(|c| !at_left(c) || holds_figures(c))
            && (at_left(0) || (1..columns).all(holds_figures));
        if is_list {
            // The lines over the list that name its columns: each of their pieces stands over
            // one, and not all of them over the first.
            let middle = (extents[0].0 + extents[columns - 1].1) / 2.0;
            let is_title = |i: usize| {
                let run = &runs[i][0];
                runs[i].len() == 1
                    && ((run.left + run.right) / 2.0 - middle).abs() <= size * GUTTER_EM
            };
            let names_columns = |i: usize| {
                let over: Vec<usize> = runs[i]
                    .iter()
                    .map(|run| {
                        let under =
                            |&&(left, right): &&(f32, f32)| run.left < right && left < run.right;
                        match extents.iter().filter(under).count() {
                            1 => extents.iter().position(|e| under(&e)).unwrap_or(0),
                            _ => columns,
                        }
                    })
                    .collect();
                !over.is_empty()
                    && !is_title(i)
                    && over.windows(2).all(|p| p[0] < p[1])
                    && over.last().is_some_and(|&c| 0 < c && c < columns)
                    && rows[i].y - rows[i + 1].y <= size * REACH_EM
            };
            let head = (first.saturating_sub(MAX_HEAD)..first)
                .rev()
                .take_while(|&i| names_columns(i))
                .last()
                .unwrap_or(first);
            grids.push((
                rows[head..end].to_vec(),
                extents.iter().map(|&(left, _)| left).collect(),
            ));
            start = end;
        }
    }
    grids
}

/// Whether a height of `cuts` lies between two rows.
fn parted_by_a_cut(above: &TableRowData, below: &TableRowData, cuts: &[f32]) -> bool {
    cuts.iter().any(|&y| above.y > y && y > below.y)
}

/// The rows `range` between the heights of `cuts`, without the parts that hold no rows of cells: a
/// title over a ruled table is no row of the table under that one, also where its words stand as
/// far apart as cells. Rows of cells on both sides are two tables, one over and one under it.
fn parts_between_cuts(
    rows: &[TableRowData],
    range: std::ops::Range<usize>,
    cuts: &[f32],
) -> Vec<std::ops::Range<usize>> {
    let mut parts = Vec::new();
    let mut start = range.start;
    for i in range.start + 1..range.end {
        if parted_by_a_cut(&rows[i - 1], &rows[i], cuts) {
            parts.push(start..i);
            start = i;
        }
    }
    parts.push(start..range.end);
    if parts.len() > 1 {
        parts.retain(|part| {
            let of_cells = rows[part.clone()].iter();
            of_cells.filter(|row| separated_runs(row) >= 2).count() >= 2
        });
    }
    parts
}

/// Whether `text` could name a group of rows: four words at most, one of them a word of
/// four letters or more. A fragment of a formula («n», «k=1») or a leader of dots is not a
/// name, and neither is a line of running text.
fn names_a_group(text: &str) -> bool {
    text.split_whitespace().count() <= 4
        && text
            .split_whitespace()
            .any(|word| word.chars().filter(|c| c.is_alphabetic()).count() >= 4)
}

/// Whether `label` is the row of a group's name between two groups of one table: a single
/// short run of text (a name of four words at most, drawn in as many spans as it likes) set at or left of the first column,
/// between a row `before` and a row `after` whose runs fall in the same columns — each
/// column's runs share a left or a right edge, since figures are set either way. A table of
/// earnings keeps «Revenue:», «Adjusted EPS:» and «Reported EPS» between its pairs of rows;
/// without the bridge each pair is two rows, too few to read as a grid.
fn labels_a_group(label: &TableRowData, before: &TableRowData, after: &TableRowData) -> bool {
    const SAME_EDGE: f32 = 5.0;
    let (Some(name), Some(before_first), Some(after_first)) = (
        label.spans.first(),
        before.spans.first(),
        after.spans.first(),
    ) else {
        return false;
    };
    let text = label
        .spans
        .iter()
        .map(|s| s.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    // The neighbours' cells hold something: a row of leader dots between entries is no row
    // of cells.
    let cells_hold_text = |row: &TableRowData| {
        row.spans
            .iter()
            .all(|s| s.text.chars().any(char::is_alphanumeric))
    };
    if separated_runs(label) != 1
        || !names_a_group(&text)
        || before.spans.len() < 2
        || after.spans.len() < 2
        || !cells_hold_text(before)
        || !cells_hold_text(after)
        || name.x > before_first.x.min(after_first.x) + SAME_EDGE
    {
        return false;
    }
    let same_edge = |a: &TextSpan, b: &TextSpan| {
        (a.x - b.x).abs() <= SAME_EDGE
            || (a.width > 0.0
                && b.width > 0.0
                && ((a.x + a.width) - (b.x + b.width)).abs() <= SAME_EDGE)
    };
    // The columns after the first, counted from the right: a row's name may be drawn in
    // pieces, which shifts its own span count but none of the columns beyond it.
    let columns = before.spans.len().min(after.spans.len()) - 1;
    before
        .spans
        .iter()
        .rev()
        .zip(after.spans.iter().rev())
        .take(columns)
        .all(|(a, b)| same_edge(a, b))
}

/// Whether `dash`, a run of its own, is the minus sign of the number drawn right after it
/// (`-` against `0.2`) rather than a bullet: the two runs join with no gap between them,
/// the way a line's text joins them, and read as a signed number.
fn signs_the_next_run(dash: &TextSpan, row: &[TextSpan]) -> bool {
    let next = row
        .iter()
        .filter(|s| s.x > dash.x)
        .min_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    next.is_some_and(|next| {
        !should_insert_space_between(dash, next)
            && opens_with_signed_number(&format!("{}{}", dash.text.trim_start(), next.text))
    })
}

/// Check if text is a bullet marker (•, -, etc.).
fn is_bullet_marker(text: &str) -> bool {
    let trimmed = text.trim();
    matches!(
        trimmed,
        "-" | "–"
            | "—"
            | "•"
            | "·"
            | "*"
            | "○"
            | "▪"
            | "◦"
            | "▸"
            | "▹"
            | "►"
            | "■"
            | "●"
            | "※"
            | "□"
            | "◆"
            | "◇"
            | "▶"
            | "▷"
            | "☞"
            | "➤"
            | "➜"
    )
}

/// Check if text is a number-style list marker (1., 2), a., etc.).
fn is_number_marker(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }

    // Remove internal whitespace for pattern matching (handles "1 .")
    let cleaned: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();

    // Numbered markers: digits followed by "." or ")" — e.g., "1.", "12.", "1)"
    if let Some(pos) = cleaned.find(|c: char| !c.is_ascii_digit()) {
        let prefix = &cleaned[..pos];
        let suffix = &cleaned[pos..];
        if !prefix.is_empty() && (suffix == "." || suffix == ")") {
            return true;
        }
    }

    // Just a bare number
    if cleaned.parse::<u32>().is_ok() {
        return true;
    }

    // Letter marker: "a.", "B)"
    // Use chars().count() instead of len() — len() counts bytes, not characters,
    // so a single multi-byte UTF-8 char (e.g. 'α' = 2 bytes) would pass len()==2
    // but produce only 1 element in the chars vec, causing index-out-of-bounds.
    let chars: Vec<char> = cleaned.chars().collect();
    chars.len() == 2 && chars[0].is_alphabetic() && (chars[1] == '.' || chars[1] == ')')
}

/// Group spans into rows by baseline, top row first and left to right within a
/// row, with superscripts and subscripts kept in the row they mark
/// ([`attach_script_rows`]). Shared by stream-mode detection and by the cells of a
/// ruled table, so both read a row the same way.
pub(crate) fn group_into_rows(spans: &[TextSpan], y_tolerance_factor: f32) -> Vec<TableRowData> {
    if spans.is_empty() {
        return vec![];
    }

    // Sort by Y (descending for PDF coords) then X
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&spans[a], &spans[b]);
        let y_cmp = b.y.partial_cmp(&a.y).unwrap_or(std::cmp::Ordering::Equal);
        if y_cmp == std::cmp::Ordering::Equal {
            a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            y_cmp
        }
    });

    // A row is one line: its spans read left to right, whatever fraction of a point their
    // baselines differ by — an OCR layer lifts each word by its own text rise.
    fn finish(mut indices: Vec<usize>, spans: &[TextSpan]) -> TableRowData {
        indices.sort_by(|&a, &b| spans[a].x.total_cmp(&spans[b].x));
        let row_spans: Vec<TextSpan> = indices.iter().map(|&i| spans[i].clone()).collect();
        let avg_y = row_spans.iter().map(|s| s.y).sum::<f32>() / row_spans.len() as f32;
        TableRowData {
            y: avg_y,
            spans: row_spans,
            sources: indices,
        }
    }

    let mut rows: Vec<TableRowData> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut current_y: Option<f32> = None;

    for i in order {
        let span = &spans[i];
        let y_tolerance = span.font_size * y_tolerance_factor;

        match current_y {
            Some(y) if (span.y - y).abs() <= y_tolerance => current.push(i),
            _ => {
                if !current.is_empty() {
                    rows.push(finish(std::mem::take(&mut current), spans));
                }
                current_y = Some(span.y);
                current.push(i);
            }
        }
    }

    // Don't forget the last row
    if !current.is_empty() {
        rows.push(finish(current, spans));
    }

    attach_script_rows(rows)
}

/// How far a column edge found from left edges may sit from the true edge: they are counted in
/// 5 pt buckets, so an edge stands up to half a bucket from the text it came from.
const BUCKET_SLACK: f32 = 2.5;

/// Two edges set at one position differ by rounding only (points).
const SAME_EDGE: f32 = 0.5;

/// Columns whose cells are set flush right, as `(start, left, right)`: the column's left
/// boundary, its cells' leftmost start, and the right edge they share.
///
/// A column of figures set flush right shares no left edge — `2454` starts left of `958` — so
/// the left edges that find a left-aligned column find nothing here, or a boundary the wider
/// figures run across. What its cells share is the right edge. So spans of multi-span rows
/// whose right edges meet within a point, on at least `min_occurrences` rows, and whose left
/// edges do not, make such a column. Its boundary is the middle of the whitespace channel left
/// of the figures, from where the column before it ends — not where the widest figure starts: a
/// header over the column (`Foreign` over its numbers) starts in that channel, and the column
/// before may be a narrow one whose own edge stands close by. The channel must be at least
/// `min_gap` wide; justified prose, whose lines' last runs also end together, has only a word
/// space before them.
fn right_aligned_columns(
    multi_span_rows: &[&TableRowData],
    min_occurrences: usize,
    min_gap: f32,
) -> Vec<(f32, f32, f32)> {
    const RIGHT_BUCKET: f32 = 1.0;
    let mut by_right: BTreeMap<i32, Vec<(usize, &TextSpan)>> = BTreeMap::new();
    for (r, row) in multi_span_rows.iter().enumerate() {
        for span in row.spans.iter().filter(|s| s.width > 0.0) {
            let key = ((span.x + span.width) / RIGHT_BUCKET).round() as i32;
            by_right.entry(key).or_default().push((r, span));
        }
    }
    let mut columns = Vec::new();
    for group in by_right.values() {
        let mut row_ids: Vec<usize> = group.iter().map(|&(r, _)| r).collect();
        row_ids.sort_unstable();
        row_ids.dedup();
        let left = group.iter().map(|(_, s)| s.x).fold(f32::MAX, f32::min);
        let widest_start = group.iter().map(|(_, s)| s.x).fold(f32::MIN, f32::max);
        let right = group
            .iter()
            .map(|(_, s)| s.x + s.width)
            .fold(f32::MIN, f32::max);
        if row_ids.len() < min_occurrences || widest_start - left < BUCKET_SLACK {
            continue;
        }
        // Where the column before it ends: the furthest right edge of the text left of it, on
        // the rows the column has cells on — a header spanning columns above is no cell.
        let Some(channel) = row_ids
            .iter()
            .flat_map(|&r| multi_span_rows[r].spans.iter())
            .filter(|s| s.width > 0.0 && s.x < left && s.x + s.width <= left + 0.5)
            .map(|s| s.x + s.width)
            .reduce(f32::max)
        else {
            continue;
        };
        if left - channel >= min_gap {
            columns.push(((channel + left) / 2.0, left, right));
        }
    }
    columns
}

/// How much wider than a column's line pitch the step to a line must be for the line to
/// begin a new cell rather than continue the one above.
const CELL_BREAK_PITCH: f32 = 1.25;
/// Fewest cell starts a column needs before its starts say anything.
const MIN_CELL_STARTS: usize = 3;
/// Most words a column's label in a header row holds.
const HEADER_MAX_WORDS: usize = 4;

/// A column's lines — the indices of the rows holding text in it — and where it begins its
/// cells: the lines that stand clear of the line above them.
struct ColumnLines {
    lines: Vec<usize>,
    starts: Vec<usize>,
    pitch: f32,
}

/// The lines of the column whose spans start from `lo` up to `hi`, and its cell starts.
///
/// The pitch is the lower quartile of the steps between the column's lines — its line
/// spacing, which the lines within a cell keep; the steps between cells are wider, and a
/// column whose cells span several rows has few of them. A line further than
/// [`CELL_BREAK_PITCH`] pitches below the one above starts a cell, and so does the first.
fn cell_starts(rows: &[TableRowData], lo: f32, hi: f32) -> ColumnLines {
    let lines: Vec<usize> = (0..rows.len())
        .filter(|&i| rows[i].spans.iter().any(|s| s.x >= lo && s.x < hi))
        .collect();
    let mut steps: Vec<f32> = lines
        .windows(2)
        .map(|w| (rows[w[0]].y - rows[w[1]].y).abs())
        .collect();
    steps.sort_by(f32::total_cmp);
    let pitch = steps.get(steps.len() / 4).copied().unwrap_or(0.0);
    let starts = lines
        .iter()
        .enumerate()
        .filter(|&(k, &i)| {
            k == 0 || (rows[lines[k - 1]].y - rows[i].y).abs() > pitch * CELL_BREAK_PITCH
        })
        .map(|(_, &i)| i)
        .collect();
    ColumnLines {
        lines,
        starts,
        pitch,
    }
}

/// Where the rows of a table whose cells wrap begin, as indices into `rows` (one per text
/// line): `None` when the region shows no such rows.
///
/// A table's cells can hold wrapped text, and a stream of text lines then holds each table
/// row as several lines — with the label columns' few words on the first and the wrapped
/// cells running on below. Two columns of such cells look like two columns of running text
/// set side by side, each filling its width line after line; what tells them apart is that a
/// table row begins a cell in every column on its line. Where a cell starts in one column,
/// after the space that parts it from the cell above, a cell starts beside it in another —
/// paragraphs of two text columns start wherever each column's text runs out.
///
/// So the region's rows begin where at least two columns start cells within a line pitch of
/// each other, given that two columns each show at least [`MIN_CELL_STARTS`] starts and two
/// thirds of each one's starts are shared with the other. And the lines in between must be
/// what wrapped cells leave — most of them hold text in only some of the columns. A table
/// whose rows are one line each, set in groups with a space between, fills every column on
/// every line; its groups are not rows. Columns whose lines are evenly spaced — prose set
/// solid, a list of one-line entries — show no starts and say nothing.
///
/// Starts line up by chance too, where they come every line or two: two columns of
/// references, an entry's few lines apart from the next, share most of theirs. So the
/// region must also open as a table of wrapped cells does — with a header: its first line
/// sets a short label (at most [`HEADER_MAX_WORDS`] words) over every column, apart from
/// the cells below. Two flows of text open with lines of it.
fn wrapped_row_starts(rows: &[TableRowData], columns: &[f32]) -> Option<Vec<usize>> {
    const EDGE_SLACK: f32 = 5.0;
    let per_column: Vec<ColumnLines> = (0..columns.len())
        .map(|k| {
            let lo = columns[k] - EDGE_SLACK;
            let hi = columns.get(k + 1).map_or(f32::MAX, |&c| c - EDGE_SLACK);
            cell_starts(rows, lo, hi)
        })
        .collect();
    let telling: Vec<usize> = (0..columns.len())
        .filter(|&k| per_column[k].starts.len() >= MIN_CELL_STARTS)
        .collect();
    if telling.is_empty() {
        return None;
    }
    // Starts of one row stand within a line of each other (a cell may be centred in its
    // row). The line is the tightest column's: a column that never wraps steps a row at a
    // time, and its step would reach from one row to the next.
    let reach = telling
        .iter()
        .map(|&k| per_column[k].pitch)
        .fold(f32::MAX, f32::min);

    // The header: a short label over every column on the first line, a line and more above
    // the column's next.
    let header = &rows[0];
    let labels_every_column = per_column.iter().enumerate().all(|(k, column)| {
        let lo = columns[k] - EDGE_SLACK;
        let hi = columns.get(k + 1).map_or(f32::MAX, |&c| c - EDGE_SLACK);
        let words: usize = header
            .spans
            .iter()
            .filter(|s| s.x >= lo && s.x < hi)
            .map(|s| s.text.split_whitespace().count())
            .sum();
        let apart = column
            .lines
            .get(1)
            .is_none_or(|&next| (header.y - rows[next].y).abs() > reach * CELL_BREAK_PITCH);
        column.lines.first() == Some(&0) && apart && words <= HEADER_MAX_WORDS
    });
    if !labels_every_column {
        return None;
    }
    let near = |a: usize, b: usize| (rows[a].y - rows[b].y).abs() <= reach;
    let shared = |from: &[usize], to: &[usize]| {
        let matched = from
            .iter()
            .filter(|&&i| to.iter().any(|&j| near(i, j)))
            .count();
        matched * 3 >= from.len() * 2
    };
    let evidence = telling.iter().enumerate().any(|(n, &a)| {
        telling[n + 1..].iter().any(|&b| {
            shared(&per_column[a].starts, &per_column[b].starts)
                && shared(&per_column[b].starts, &per_column[a].starts)
        })
    });
    if !evidence {
        return None;
    }

    // Cluster every column's starts top to bottom; a cluster two columns share begins a row.
    let mut all: Vec<(usize, usize)> = per_column
        .iter()
        .enumerate()
        .flat_map(|(k, column)| column.starts.iter().map(move |&i| (i, k)))
        .collect();
    all.sort_unstable();
    let mut row_starts = vec![0];
    let mut cluster: Vec<(usize, usize)> = Vec::new();
    let close = |cluster: &mut Vec<(usize, usize)>, row_starts: &mut Vec<usize>| {
        let mut cols: Vec<usize> = cluster.iter().map(|&(_, k)| k).collect();
        cols.sort_unstable();
        cols.dedup();
        if cols.len() >= 2 && cluster[0].0 > *row_starts.last().unwrap_or(&0) {
            row_starts.push(cluster[0].0);
        }
        cluster.clear();
    };
    for start in all {
        if let Some(&(first, _)) = cluster.first() {
            if !near(first, start.0) {
                close(&mut cluster, &mut row_starts);
            }
        }
        cluster.push(start);
    }
    if !cluster.is_empty() {
        close(&mut cluster, &mut row_starts);
    }

    let occupied = |row: &TableRowData| {
        let mut cols: Vec<usize> = row
            .spans
            .iter()
            .filter_map(|s| columns.iter().rposition(|&c| s.x >= c - EDGE_SLACK))
            .collect();
        cols.sort_unstable();
        cols.dedup();
        cols.len()
    };
    let continuations: Vec<&TableRowData> = (0..rows.len())
        .filter(|i| !row_starts.contains(i))
        .map(|i| &rows[i])
        .collect();
    let partial = continuations
        .iter()
        .filter(|r| occupied(r) < columns.len())
        .count();
    (!continuations.is_empty() && partial * 3 >= continuations.len() * 2).then_some(row_starts)
}

/// `rows` (one per text line) joined into the table rows that begin at `starts`: each holds
/// its lines' spans line by line, so a cell's text reads down its lines in order.
fn join_wrapped_rows(rows: Vec<TableRowData>, starts: &[usize]) -> Vec<TableRowData> {
    let mut joined: Vec<TableRowData> = Vec::with_capacity(starts.len());
    for (i, row) in rows.into_iter().enumerate() {
        match joined.last_mut() {
            Some(last) if !starts.contains(&i) => {
                last.spans.extend(row.spans);
                last.sources.extend(row.sources);
            }
            _ => joined.push(row),
        }
    }
    joined
}

/// How many runs of text a row holds once spans set a word space apart are joined.
///
/// A span is not a cell: OCR text layers and some producers write one span per word, so a
/// caption line ("Table 4. Interactive canopy cover ...") arrives as several spans with
/// word spaces between them, and counted span by span every such line looked like a table
/// row. A gap wider than [`CELL_GAP_EM`] of the font size separates cells; a word space
/// (a quarter to a third of the size) does not, and a tight table column gap (two-thirds
/// of the size, measured) still does.
fn separated_runs(row: &TableRowData) -> usize {
    runs_of(row).len()
}

/// A run of text in a row: where it starts and ends, and what it says.
#[derive(PartialEq)]
pub(super) struct Run {
    pub(super) left: f32,
    pub(super) right: f32,
    pub(super) text: String,
}

/// The runs of text [`separated_runs`] counts, from left to right.
pub(super) fn runs_of(row: &TableRowData) -> Vec<Run> {
    runs_ending(row, |span| span.x + span.width)
}

/// The runs of a row of a table: a space drawn after a figure is no part of it, and does not bring
/// it nearer to the next.
pub(super) fn inked_runs_of(row: &TableRowData) -> Vec<Run> {
    runs_ending(row, |span| span.ink_extent().1)
}

fn runs_ending(row: &TableRowData, end_of: impl Fn(&TextSpan) -> f32) -> Vec<Run> {
    let mut spans: Vec<&TextSpan> = row.spans.iter().collect();
    spans.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    let mut runs: Vec<Run> = Vec::new();
    for span in spans {
        let end = end_of(span);
        match runs.last_mut() {
            Some(run) if span.x - run.right <= span.font_size * CELL_GAP_EM => {
                run.right = run.right.max(end);
                run.text.push(' ');
                run.text.push_str(span.text.trim());
            }
            _ => runs.push(Run {
                left: span.x,
                right: end,
                text: span.text.trim().to_string(),
            }),
        }
    }
    runs
}

/// Whether the rows of `header` over a table's `body` are the lines of one: names of columns too long for
/// one line, which stand a line's pitch apart, each over its own column. The name of a group of
/// columns stands over several, and is a row of its own.
fn are_lines_of_one_row(header: &[TableRowData], body: &[Vec<Vec<TextSpan>>]) -> bool {
    // The furthest the lines of a name stand apart, in ems.
    const PITCH_EM: f32 = 1.6;

    let close = header.windows(2).all(|pair| {
        let size = pair[0]
            .spans
            .iter()
            .map(|s| s.font_size)
            .fold(0.0, f32::max);
        pair[0].y - pair[1].y <= size * PITCH_EM
    });
    if !close {
        return false;
    }
    // Where the entries of each column lie.
    let columns = body.first().map_or(0, Vec::len);
    let extents: Vec<(f32, f32)> = (0..columns)
        .map(|c| {
            body.iter()
                .flat_map(|row| &row[c])
                .filter(|s| !s.text.trim().is_empty())
                .map(TextSpan::ink_extent)
                .fold((f32::MAX, f32::MIN), |(l, r), (left, right)| {
                    (l.min(left), r.max(right))
                })
        })
        .collect();
    let lines: Vec<Vec<Run>> = header.iter().map(runs_of).collect();
    let under = |run: &Run, extents: &mut dyn Iterator<Item = (f32, f32)>| {
        extents
            .filter(|&(left, right)| run.left < right && run.right > left)
            .count()
    };
    lines.iter().enumerate().all(|(i, line)| {
        line.iter().all(|run| {
            under(run, &mut extents.iter().copied()) <= 1
                && lines[i + 1..]
                    .iter()
                    .all(|below| under(run, &mut below.iter().map(|b| (b.left, b.right))) <= 1)
        })
    })
}

/// Drop the columns of `table` that nothing stands in, a name neither: places where the text of
/// other columns lined up. A merged cell stands in every column it covers.
pub(super) fn drop_blank_columns(table: &mut Table) {
    let columns = table.cell_columns();
    let mut filled = vec![false; table.column_count()];
    for (row, columns) in table.rows.iter().zip(&columns) {
        for (cell, &c) in row.cells.iter().zip(columns) {
            if !cell.plain_text().trim().is_empty() {
                let end = (c + usize::from(cell.colspan.max(1))).min(filled.len());
                filled[c..end].fill(true);
            }
        }
    }
    if !filled.contains(&false) || !filled.contains(&true) {
        return;
    }
    for (row, columns) in table.rows.iter_mut().zip(&columns) {
        let mut columns = columns.iter();
        row.cells
            .retain(|_| columns.next().is_none_or(|&c| filled[c]));
    }
    if let Some(widths) = &mut table.column_widths {
        let mut kept = filled.iter();
        widths.retain(|_| *kept.next().unwrap_or(&true));
    }
}

/// The rows of a table's header, each as the range of its lines among the first `header` of
/// `rows`: the names of groups of columns and the names of the columns under them may each take two
/// lines or three. The lines of one row stand closer together than the table's rows do, and than
/// the row after them; where the table is set as tight as a wrapped name, each line is a row.
pub(super) fn header_tiers(
    rows: &[TableRowData],
    header: usize,
    contents: &[Vec<Vec<TextSpan>>],
) -> Vec<std::ops::Range<usize>> {
    /// How close the lines of a name stand, against the rows of the table.
    const TIGHT: f32 = 0.75;
    let step = |i: usize| rows[i].y - rows[i + 1].y;
    let mut steps: Vec<f32> = (header..rows.len().saturating_sub(1)).map(step).collect();
    steps.sort_by(f32::total_cmp);
    let pitch = steps.get(steps.len() / 2).copied().unwrap_or(0.0);
    let mut tiers: Vec<std::ops::Range<usize>> = Vec::new();
    for i in 0..header {
        match tiers.last_mut() {
            Some(tier) if step(i - 1) <= pitch * TIGHT => tier.end = i + 1,
            _ => tiers.push(i..i + 1),
        }
    }
    let joined = |tier: &std::ops::Range<usize>| {
        tier.len() == 1 || are_lines_of_one_row(&rows[tier.clone()], &contents[header..])
    };
    if tiers.iter().all(joined) {
        tiers
    } else {
        (0..header).map(|i| i..i + 1).collect()
    }
}

/// Whether a cell holds a figure and nothing else: digits with their separators, sign, currency
/// or per cent sign.
pub(super) fn is_figure(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_digit())
        && text.chars().all(|c| {
            c.is_ascii_digit() || c.is_whitespace() || ",.'-−()+%$€£¥₩￦원円元".contains(c)
        })
}

/// Whether a row is one item of a list: its marker, and one run of text after it. A bare number is
/// no marker here -- it numbers the rows of a table as well.
fn is_list_item(row: &TableRowData) -> bool {
    match runs_of(row).as_slice() {
        [marker, _] => {
            is_bullet_marker(&marker.text)
                || (is_number_marker(&marker.text) && marker.text.parse::<u32>().is_err())
        }
        _ => false,
    }
}

/// How far apart two lines of one cell stand at the least, in ems.
const LINE_STEP_EM: f32 = 0.8;

/// How far apart the ends of figures set flush right may lie.
const FLUSH_EDGE: f32 = 1.5;

/// Whether `row` gives a sum of the rows `over` it: a name, and one figure that ends where the
/// figures of their last column do.
fn is_sum_row(row: &TableRowData, over: &[TableRowData]) -> bool {
    let runs = runs_of(row);
    let [name, sum] = runs.as_slice() else {
        return false;
    };
    if is_figure(&name.text) || !name.text.chars().any(char::is_alphabetic) || !is_figure(&sum.text)
    {
        return false;
    }
    let edge = over
        .iter()
        .flat_map(|r| &r.spans)
        .map(|s| s.x + s.width)
        .fold(f32::MIN, f32::max);
    let flush = over
        .iter()
        .filter(|r| {
            runs_of(r).last().is_some_and(|last| {
                is_figure(&last.text) && (last.right - edge).abs() <= FLUSH_EDGE
            })
        })
        .count();
    flush >= 2 && (sum.right - edge).abs() <= FLUSH_EDGE
}

/// Whether `row` names the columns of the rows under it: as many labels as there are columns, or one
/// less where the first has no name, each over a column of its own, over a first row that holds
/// figures and so is no header itself. A year names a column too.
fn heads_the_columns(row: &TableRowData, columns: &[f32], under: &[TableRowData]) -> bool {
    let labels = runs_of(row);
    let unnamed = columns.len().saturating_sub(labels.len());
    if columns.len() < 3
        || labels.len() > columns.len()
        || unnamed > 1
        || labels.iter().any(|label| {
            super::table_header::is_value(&label.text)
                || !label.text.chars().any(char::is_alphanumeric)
                || label.text.split_whitespace().count() > HEADER_MAX_WORDS
        })
        || !under
            .first()
            .is_some_and(|first| runs_of(first).iter().any(|run| is_figure(&run.text)))
    {
        return false;
    }
    let right = region_bounds(under).3;
    labels.iter().enumerate().all(|(i, label)| {
        let middle = (label.left + label.right) / 2.0;
        let c = i + unnamed;
        let end = columns.get(c + 1).copied().unwrap_or(right + FLUSH_EDGE);
        columns[c] <= middle && middle < end
    })
}

/// Give a table the row of labels right above it ([`heads_the_columns`]) and the sums right under
/// it ([`is_sum_row`]) that the search left out: labels centred over their columns start at none of
/// them, and a sum fills two cells of the row. Left outside, the names of the sums and the sums
/// themselves are read as two columns of text.
fn take_in_head_and_sums(
    table: &mut DetectedTable,
    rows: &[TableRowData],
    used: &mut std::collections::HashSet<usize>,
) {
    // How many times the widest step between the table's rows the step to one more may be.
    const STEP: f32 = 1.5;
    // How many lines may stand between the names of the columns and the first full row.
    const MAX_OPENINGS: usize = 2;
    let place = |row: &TableRowData| {
        let source = row.sources.first()?;
        rows.iter().position(|r| r.sources.contains(source))
    };
    let (Some(first), Some(last)) = (
        table.rows.first().and_then(place),
        table.rows.last().and_then(place),
    ) else {
        return;
    };
    let step = table
        .rows
        .windows(2)
        .map(|w| (w[0].y - w[1].y).abs())
        .fold(0.0, f32::max)
        * STEP;
    let body = table.rows.len();
    let is_free = |row: &TableRowData, used: &std::collections::HashSet<usize>| {
        !row.sources.iter().any(|i| used.contains(i))
    };
    let mut bottom = table.bottom_y;
    for row in rows.iter().skip(last + 1) {
        if (bottom - row.y).abs() > step
            || !is_free(row, used)
            || !is_sum_row(row, &table.rows[..body])
        {
            break;
        }
        bottom = row.y;
        used.extend(row.sources.iter().copied());
        table.rows.push(row.clone());
    }
    table.bottom_y = bottom;
    // The names may stand over a line or two that open the rows under them (`Revenues:`).
    let end_of_first = table.columns.get(1).copied().unwrap_or(f32::MIN);
    let opens_rows = |row: &TableRowData| {
        let runs = runs_of(row);
        runs.len() == 1 && runs[0].right <= end_of_first
    };
    let mut top = table.top_y;
    for (openings, row) in rows[..first]
        .iter()
        .rev()
        .take(MAX_OPENINGS + 1)
        .enumerate()
    {
        if (row.y - top).abs() > step || !is_free(row, used) {
            break;
        }
        if heads_the_columns(row, &table.columns, &table.rows[..body]) {
            for row in rows[first - openings - 1..first].iter().rev() {
                table.left_x = table.left_x.min(region_bounds(std::slice::from_ref(row)).2);
                used.extend(row.sources.iter().copied());
                table.rows.insert(0, row.clone());
            }
            table.top_y = row.y;
            break;
        }
        if !opens_rows(row) {
            break;
        }
        top = row.y;
    }
    take_in_group_names(table, rows, used);
}

/// Give a table the lines over its row of names that belong to its header: the names of groups of
/// columns, and the first lines of names that wrap ([`header_lines`](super::lattice::header_lines)).
/// They start at none of the columns, so the search for rows leaves them out.
fn take_in_group_names(
    table: &mut DetectedTable,
    rows: &[TableRowData],
    used: &mut std::collections::HashSet<usize>,
) {
    let Some(names) = table.rows.first() else {
        return;
    };
    let Some(first) = names
        .sources
        .first()
        .and_then(|source| rows.iter().position(|r| r.sources.contains(source)))
    else {
        return;
    };
    let size = names.spans.iter().map(|s| s.font_size).fold(0.0, f32::max);
    let Some(&second) = table.columns.get(1) else {
        return;
    };
    // Names of one line, of two and of three are set against each other's middle: lines nearer than
    // lines can stand are of one row.
    let mut names = names.clone();
    let mut low = names.y;
    for row in &table.rows[1..] {
        if low - row.y >= size {
            break;
        }
        low = row.y;
        names.spans.extend(row.spans.iter().cloned());
    }
    let names = &names;
    if separated_runs(names) < 2 {
        return;
    }
    let free = rows[..first]
        .iter()
        .rev()
        .take_while(|row| !row.sources.iter().any(|i| used.contains(i)));
    let lines: Vec<TableRowData> = std::iter::once(names)
        .chain(free)
        .take(6)
        .cloned()
        .collect();
    // The room each named column takes.
    let bodies: Vec<Vec<Run>> = table.rows.iter().map(inked_runs_of).collect();
    let rooms: Vec<(f32, f32)> = inked_runs_of(names)
        .iter()
        .map(|name| {
            let middle = (name.left + name.right) / 2.0;
            let c = table.columns.partition_point(|&start| start <= middle);
            let start = c.checked_sub(1).map_or(f32::MIN, |c| table.columns[c]);
            let end = table.columns.get(c).copied().unwrap_or(f32::MAX);
            bodies
                .iter()
                .flatten()
                .filter(|run| run.left >= start - FLUSH_EDGE && run.right < end)
                .fold((name.left, name.right), |(left, right), run| {
                    (left.min(run.left), right.max(run.right))
                })
        })
        .collect();
    let under = super::lattice::Under {
        bars: &[],
        rooms: Some(&rooms),
    };
    let over = super::lattice::header_lines(&lines, size, second, under);
    for (row, goes_on) in lines[1..].iter().zip(over) {
        table.top_y = row.y;
        used.extend(row.sources.iter().copied());
        if goes_on {
            let names = &mut table.rows[0];
            names.spans.extend(row.spans.iter().cloned());
            names.sources.extend(row.sources.iter().copied());
        } else {
            table.rows.insert(0, row.clone());
        }
    }
}

/// The lines of one cell, from the top one down: what its `spans` are where a name wraps.
fn lines_of_cell(spans: &[TextSpan]) -> Vec<Vec<TextSpan>> {
    let mut lines: Vec<Vec<TextSpan>> = Vec::new();
    for span in spans {
        let own = lines.iter_mut().find(|line| {
            let size = line[0].font_size.max(span.font_size);
            (line[0].y - span.y).abs() < size * LINE_STEP_EM
        });
        match own {
            Some(line) => line.push(span.clone()),
            None => lines.push(vec![span.clone()]),
        }
    }
    lines.sort_by(|a, b| b[0].y.total_cmp(&a[0].y));
    lines
}

/// The rows of a table region that are its rows, not the headings at its ends: a line of one
/// cell set larger than the table's text, or set out to the left of where its rows start, lines
/// up with the table's first column as well as any row does, and is read as its first or last
/// row (`LANGUAGES` closing a skills table, under a rule its section draws like the one before).
pub(crate) fn without_heading_ends(rows: &[TableRowData]) -> std::ops::Range<usize> {
    let mut sizes: Vec<f32> = rows
        .iter()
        .flat_map(|r| r.spans.iter().map(|s| s.font_size))
        .collect();
    sizes.sort_by(f32::total_cmp);
    let body = sizes.get(sizes.len() / 2).copied().unwrap_or(0.0);
    // Where the rows start, typically: a heading is set out to the left of it.
    let mut starts: Vec<f32> = rows
        .iter()
        .filter_map(|r| r.spans.iter().map(|s| s.x).reduce(f32::min))
        .collect();
    starts.sort_by(f32::total_cmp);
    let left = starts.get(starts.len() / 2).copied().unwrap_or(0.0);
    let heading = |row: &TableRowData| {
        let larger = row
            .spans
            .iter()
            .all(|s| s.font_size >= body * HEADING_SIZE_RATIO);
        let outdented = row.spans.iter().all(|s| s.x + s.font_size <= left);
        // A little of both says so too.
        let both = row
            .spans
            .iter()
            .all(|s| s.font_size >= body + 0.7 && s.x + 1.0 < left);
        separated_runs(row) == 1 && (larger || outdented || both)
    };
    let mut start = 0;
    let mut end = rows.len();
    while start + 1 < end && heading(&rows[start]) {
        start += 1;
    }
    while end > start + 1 && heading(&rows[end - 1]) {
        end -= 1;
    }
    start..end
}

/// Whether the few rows of `region` are the first lines of columns of text rather than a table: the
/// headings and opening lines of cards side by side on a slide. Each column goes on under them on
/// lines of its own, and nothing down to the foot of the `page` crosses the wide channels between.
///
/// Under a table stands text that takes no notice of its columns, or further rows that begin where
/// they do.
fn heads_text_in_columns(region: &[TableRowData], columns: &[f32], page: &[TableRowData]) -> bool {
    /// The most lines that level out by chance at the head of columns of text.
    const MAX_ROWS: usize = 5;
    /// How wide the channels are, at the least, in ems.
    const CHANNEL_EM: f32 = 5.0;
    /// How far from its column's start a cell may begin, in points.
    const AT_COLUMN: f32 = 5.0;

    if region.len() > MAX_ROWS || columns.len() < 2 {
        return false;
    }
    let Some(foot) = region.last().map(|row| row.y) else {
        return false;
    };
    let under: Vec<Vec<Run>> = page
        .iter()
        .filter(|row| row.y < foot)
        .map(inked_runs_of)
        .collect();
    let own: Vec<Vec<Run>> = region.iter().map(inked_runs_of).collect();
    if under.len() < region.len() || own.iter().flatten().any(|run| is_figure(&run.text)) {
        return false;
    }
    let size = region
        .iter()
        .flat_map(|row| &row.spans)
        .map(|span| span.font_size)
        .fold(0.0, f32::max);
    let channels_stay_open = columns[1..].iter().all(|&start| {
        let ends = own.iter().chain(&under).flatten();
        let end = ends
            .filter(|run| run.left < start - AT_COLUMN)
            .map(|run| run.right)
            .fold(f32::MIN, f32::max);
        start - end >= size * CHANNEL_EM
    });
    let rows_go_on = under
        .iter()
        .filter(|runs| {
            let at_column = |run: &&Run| columns.iter().any(|&c| (run.left - c).abs() <= AT_COLUMN);
            runs.iter().filter(at_column).count() > 1
        })
        .count();
    let past_the_first = under
        .iter()
        .flatten()
        .any(|run| run.left >= columns[1] - AT_COLUMN);
    channels_stay_open && past_the_first && rows_go_on * 3 < under.len()
}

/// The top, bottom, left and right of a table's rows.
fn region_bounds(rows: &[TableRowData]) -> (f32, f32, f32, f32) {
    let top_y = rows.first().map(|r| r.y).unwrap_or(0.0);
    let bottom_y = rows.last().map(|r| r.y).unwrap_or(0.0);
    let left_x = rows
        .iter()
        .flat_map(|r| r.spans.iter())
        .map(|s| s.x)
        .min_by(|a, b| a.partial_cmp(b).unwrap())
        .unwrap_or(0.0);
    let right_x = rows
        .iter()
        .flat_map(|r| r.spans.iter())
        .map(|s| s.x + s.width)
        .max_by(|a, b| a.partial_cmp(b).unwrap())
        .unwrap_or(0.0);
    (top_y, bottom_y, left_x, right_x)
}

/// The share of a row's spans that begin at the columns of the rows under it, from which it is
/// their header rather than a line of text that happens to lie above them (a header holds two
/// cells at least: a single line that begins where the first column does is a title).
const HEAD_ROW_ALIGNED_AT_COLUMNS: f32 = 0.6;

/// How many rows at the head of a table region are lines of running text (see
/// [`is_running_text_row`]): what a region reaches back into above the table — the last lines
/// of the paragraph before it, its caption, the running head over it — lines up with the table's
/// columns only by where its words fall. Never so many that fewer than `min_rows` remain:
/// whether that is a table at all is for the checks that follow to say. The foot of a region
/// is not trimmed the same way: notes below a table are a separate matter, and measured on the
/// benchmark pages the same rule at the foot moved a dozen more outputs for one lost test.
pub(crate) fn without_running_text_head(rows: &[TableRowData], min_rows: usize) -> usize {
    let mut head = 0;
    while rows.len() - head > min_rows && is_running_text_row(&rows[head]) {
        head += 1;
    }
    // The last line of the paragraph is too short to show how its words are spaced, but it
    // stands under the line before it, nearer to it than to the table.
    while head > 0 && rows.len() - head > min_rows && ends_the_text_above(&rows[head - 1..]) {
        head += 1;
    }
    head
}

/// Whether the second of `rows` is the last line of the text the first is a line of: a line of one
/// run that begins where the first does, ends short of it, and is set closer to it than to the row
/// under it.
fn ends_the_text_above(rows: &[TableRowData]) -> bool {
    /// How much wider the space to the table is than the step from line to line.
    const APART: f32 = 1.25;
    let [text, last, table, ..] = rows else {
        return false;
    };
    let (_, _, text_left, text_right) = region_bounds(std::slice::from_ref(text));
    let (_, _, left, right) = region_bounds(std::slice::from_ref(last));
    separated_runs(last) == 1
        && (left - text_left).abs() <= SAME_EDGE
        && right < text_right
        && (last.y - table.y).abs() > (text.y - last.y).abs() * APART
}

/// The gap, in multiples of the font size, beyond which two spans are separate cells.
const CELL_GAP_EM: f32 = 0.5;

/// Whether `span` starts where another of `row` ends, in another font: a sign or a bracket in a
/// font of its own, `−` before `0.04`, is a piece of the word it stands in, and no cell starts at
/// it. In one font it is a run of its own for another reason: the words of a scanned page's text
/// layer are often drawn as wide as the room up to the next.
fn goes_on_a_word(span: &TextSpan, row: &TableRowData) -> bool {
    row.spans.iter().any(|before| {
        let gap = span.x - before.ink_extent().1;
        before.x < span.x
            && before.width_measured
            && before.font_name != span.font_name
            && gap.abs() <= span.font_size * 0.1
    })
}

/// A line of one cell this much larger than a table's text is a heading, not its row.
const HEADING_SIZE_RATIO: f32 = 1.15;

/// Whether a row is a line of running text: every space in it is a word space.
///
/// A fixed gap cannot tell the two apart — justification stretches a line's word spaces to
/// fill the column, measured at up to two-thirds of the font size, past [`CELL_GAP_EM`].
/// What it cannot do is make one space stand out: it spreads the slack over all of them,
/// while a table row's cells stand apart by more than the word spaces inside them. So a row
/// is running text when it has at least [`RUNNING_TEXT_MIN_SPACES`] spaces (between its
/// spans, or written inside them), none of those between spans wider than the font size or
/// more than [`WORD_SPACE_SPREAD`] times the typical one, and its words are words rather
/// than figures. The line is measured where its main-size text runs: a footnote mark or a
/// superscript inside it belongs to it, a margin tab's letter beyond its end does not.
pub(crate) fn is_running_text_row(row: &TableRowData) -> bool {
    let mut sizes: Vec<f32> = row.spans.iter().map(|s| s.font_size).collect();
    sizes.sort_by(f32::total_cmp);
    let Some(&size) = sizes.get(sizes.len() / 2) else {
        return false;
    };
    if size <= 0.0 {
        return false;
    }
    // The line is where its main-size text runs; a smaller mark inside it (a footnote
    // reference, a superscript) is part of it, a letter beyond its ends (a margin tab) is not.
    let main = |s: &&TextSpan| (s.font_size - size).abs() <= size * 0.25;
    let start = row
        .spans
        .iter()
        .filter(main)
        .map(|s| s.x)
        .fold(f32::MAX, f32::min);
    let end = row
        .spans
        .iter()
        .filter(main)
        .map(|s| s.x + s.width)
        .fold(f32::MIN, f32::max);
    let mut spans: Vec<&TextSpan> = row
        .spans
        .iter()
        .filter(|s| s.x >= start - 0.5 && s.x + s.width <= end + 0.5)
        .collect();
    spans.sort_by(|a, b| a.x.total_cmp(&b.x));

    // Spaces: gaps wider than glyph fitting (a word drawn in pieces leaves gaps of a few
    // hundredths of the size, or overlaps).
    let mut spaces: Vec<f32> = Vec::new();
    for pair in spans.windows(2) {
        let gap = pair[1].x - (pair[0].x + pair[0].width);
        if gap > size * 0.15 {
            spaces.push(gap);
        }
    }
    // Spaces inside a span are word spaces as written; their width is not measured, but
    // they count toward how many the line has.
    let inner_spaces: usize = spans
        .iter()
        .map(|s| s.text.split_whitespace().count().saturating_sub(1))
        .sum();
    if spaces.len() + inner_spaces < RUNNING_TEXT_MIN_SPACES {
        return false;
    }
    let even = if spaces.is_empty() {
        true
    } else {
        spaces.sort_by(f32::total_cmp);
        let typical = spaces[spaces.len() / 2];
        let widest = spaces[spaces.len() - 1];
        widest <= size && widest <= typical * WORD_SPACE_SPREAD
    };
    let words: Vec<&str> = spans
        .iter()
        .flat_map(|s| s.text.split_whitespace())
        .collect();
    let lettered = words
        .iter()
        .filter(|w| w.chars().any(char::is_alphabetic))
        .count();
    even && lettered * 3 >= words.len() * 2
}

/// The fewest spaces a row needs before its spacing says anything: a row of two or three
/// cells has one or two, which are as even as word spaces by construction.
const RUNNING_TEXT_MIN_SPACES: usize = 3;

/// How much wider than the row's typical space its widest may be and still be a word space.
/// Justification keeps a line's spaces within a few percent of each other, a little more
/// after punctuation; measured up to 1.4.
const WORD_SPACE_SPREAD: f32 = 1.6;

/// Fold a row of superscripts or subscripts into the row of text they mark.
///
/// A superscript (`0.31*`, a footnote mark) sits on a baseline raised by about a
/// third of the text size and is set smaller, so row grouping — which compares
/// baselines against a fraction of the font size — gives it a row of its own
/// directly above its line. Its cell then reads the mark first (`* 0.31`), or the
/// table gains a row of nothing but marks.
///
/// A row is a script row of the row next to it only when it looks like marks on
/// that text and nothing else: every span is short (a mark, a footnote number),
/// clearly smaller, on a baseline within the text's line height, and set right
/// against the end of a span of that row. Smaller text in a neighbouring column
/// on a slightly different baseline shares the first three and fails the last —
/// folding it in turns running text into rows of a table.
fn attach_script_rows(rows: Vec<TableRowData>) -> Vec<TableRowData> {
    const MAX_MARK_CHARS: usize = 4;

    fn largest(row: &TableRowData) -> f32 {
        row.spans.iter().map(|s| s.font_size).fold(0.0, f32::max)
    }
    fn is_script_of(script: &TableRowData, text: &TableRowData) -> bool {
        let size = largest(text);
        let ratio = largest(script) / size;
        // Scripts are set at roughly 55-75% of the text size, and by browsers, which make them
        // `smaller`, at five sixths of it. Text at a fifth of the size of the row next to it is
        // ordinary text beside a display line or a watermark, not a mark on it.
        if !(0.45..=0.85).contains(&ratio) || (script.y - text.y).abs() > size * 0.6 {
            return false;
        }
        // Set against a span of the text row, or against another mark that is (`1•2`).
        let against = |mark: &TextSpan, other: &TextSpan| {
            let end = other.x + other.width;
            mark.x >= end - size * 0.3 && mark.x <= end + size * 0.5
        };
        let anchored = script
            .spans
            .iter()
            .any(|mark| text.spans.iter().any(|base| against(mark, base)));
        anchored
            && script.spans.iter().all(|mark| {
                mark.text.trim().chars().count() <= MAX_MARK_CHARS
                    && (text.spans.iter().any(|base| against(mark, base))
                        || script
                            .spans
                            .iter()
                            .any(|other| !std::ptr::eq(other, mark) && against(mark, other)))
            })
    }

    let mut out: Vec<TableRowData> = Vec::with_capacity(rows.len());
    let mut pending: Option<TableRowData> = None;
    for row in rows {
        // Rows run top to bottom: a superscript row arrives before its text row.
        if let Some(script) = pending.take() {
            if script.y > row.y && is_script_of(&script, &row) {
                let mut row = row;
                fold_marks(&mut row, script);
                pending = Some(row);
                continue;
            }
            out.push(script);
        }
        match out.last_mut() {
            Some(text) if row.y < text.y && is_script_of(&row, text) => fold_marks(text, row),
            _ => pending = Some(row),
        }
    }
    out.extend(pending);
    out
}

/// Append each mark of `script` to the span of `text` it is set against, so the
/// mark reads after its value (`0.31*`) and the row keeps its spans — a mark is
/// part of the token it marks, not a column of its own.
fn fold_marks(text: &mut TableRowData, script: TableRowData) {
    text.sources.extend(script.sources);
    let mut marks = script.spans;
    marks.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    for mark in marks {
        let base = text.spans.iter_mut().min_by(|a, b| {
            let da = (mark.x - (a.x + a.width)).abs();
            let db = (mark.x - (b.x + b.width)).abs();
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(base) = base {
            base.text.push_str(mark.text.trim());
            base.width = (mark.x + mark.width).max(base.x + base.width) - base.x;
            base.width_measured &= mark.width_measured;
            let base_ink = base.ink_extent().1;
            base.ink_width = Some(base_ink.max(mark.ink_extent().1) - base.x);
        }
    }
}

/// Check if a text string looks like a list marker (number, bullet, etc.).
#[cfg(test)]
fn is_list_marker(text: &str) -> bool {
    is_bullet_marker(text) || is_number_marker(text)
}

impl Default for TableDetector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_span(text: &str, x: f32, y: f32) -> TextSpan {
        TextSpan {
            text: text.to_string(),
            links: Vec::new(),
            x,
            y,
            width: text.len() as f32 * 6.0, // Approximate width
            width_measured: false,
            ink_width: None,
            font_size: 12.0,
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

    #[test]
    fn test_group_into_rows() {
        let detector = TableDetector::new();
        let spans = vec![
            make_span("A1", 10.0, 100.0),
            make_span("B1", 60.0, 100.0),
            make_span("A2", 10.0, 85.0),
            make_span("B2", 60.0, 85.0),
        ];

        let rows = detector.group_into_rows(&spans);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].spans.len(), 2);
        assert_eq!(rows[1].spans.len(), 2);
    }

    fn sized(text: &str, x: f32, y: f32, size: f32) -> TextSpan {
        TextSpan {
            font_size: size,
            ..make_span(text, x, y)
        }
    }

    /// A cell whose text is as wide as it says, ending at `right`.
    fn ending_at(text: &str, right: f32, y: f32) -> TextSpan {
        let width = text.chars().count() as f32 * 5.0;
        set_at(text, right - width, y)
    }

    fn set_at(text: &str, x: f32, y: f32) -> TextSpan {
        TextSpan {
            width: text.chars().count() as f32 * 5.0,
            width_measured: true,
            font_size: 10.0,
            ..make_span(text, x, y)
        }
    }

    /// An order without rules: labels centred over their columns, figures set flush right, the
    /// names of three sums halfway across the row, and the terms under it as a numbered list.
    fn order_without_rules(items: usize) -> Vec<TextSpan> {
        const ITEMS: [[&str; 5]; 5] = [
            ["Sensor", "M12", "1", "1,018,500", "1,018,500"],
            [
                "Cabinet, made",
                "W800 D400",
                "150",
                "924,500",
                "138,675,000",
            ],
            ["Cylinder", "80 x 300", "5", "781,000", "3,905,000"],
            ["Reducer", "0.75 kW", "150", "433,500", "65,025,000"],
            ["Inverter", "380 V", "1", "1,003,000", "1,003,000"],
        ];
        let mut spans = vec![
            set_at("No", 58.0, 600.0),
            set_at("Item", 110.0, 600.0),
            set_at("Size", 214.0, 600.0),
            set_at("Qty", 350.0, 600.0),
            set_at("Price", 405.0, 600.0),
            set_at("Amount", 485.0, 600.0),
        ];
        let mut y = 600.0;
        for (i, [name, size, count, price, amount]) in ITEMS.iter().take(items).enumerate() {
            y -= 30.0;
            spans.push(set_at(&(i + 1).to_string(), 54.0, y));
            spans.push(set_at(name, 82.0, y));
            spans.push(set_at(size, 180.0, y));
            spans.push(ending_at(count, 377.0, y));
            spans.push(ending_at(price, 451.0, y));
            spans.push(ending_at(amount, 541.0, y));
        }
        for (name, sum) in [
            ("Net", "209,626,500"),
            ("VAT (10%)", "20,962,650"),
            ("Total", "230,589,150"),
        ] {
            y -= 30.0;
            spans.push(set_at(name, 230.0, y));
            spans.push(ending_at(sum, 541.0, y));
        }
        for (marker, term) in [
            ("1.", "Delivery: 30 days after the order"),
            ("2.", "Valid for: 30 days"),
            ("3.", "Payment: in cash, at the end of the month"),
        ] {
            y -= 12.0;
            spans.push(set_at(marker, 72.0, y));
            spans.push(set_at(term, 87.0, y));
        }
        spans
    }

    /// The sums and the terms under a table fill few of its columns: counted among its rows they
    /// made the whole region no grid, and its amounts were read as a column of text of their own.
    /// Figures flush right begin at no common place; what one column found by its beginnings holds
    /// of them, line after line over the same stretches, is as many columns.
    #[test]
    fn figures_flush_right_in_one_column_are_columns() {
        let mut spans = Vec::new();
        for (n, (a, b)) in [
            ("7", "1,218"),
            ("115", "381"),
            ("9,741", "10,467"),
            ("28", "4"),
        ]
        .iter()
        .enumerate()
        {
            let y = 700.0 - 14.0 * n as f32;
            spans.push(set_at("Name", 60.0, y));
            spans.push(ending_at(a, 200.0, y));
            spans.push(ending_at(b, 250.0, y));
        }
        let detector = TableDetector::new();
        let mut table = DetectedTable {
            top_y: 710.0,
            bottom_y: 650.0,
            left_x: 60.0,
            right_x: 250.0,
            columns: vec![60.0, 170.0],
            rows: group_into_rows(&spans, 0.3),
            confidence: 1.0,
        };
        detector.divide_figures(&mut table);
        assert_eq!(table.columns.len(), 3, "{:?}", table.columns);
        let model = detector.to_table_model(&table);
        assert_eq!(model.rows[2].cells[1].plain_text(), "9,741");
        assert_eq!(model.rows[3].cells[2].plain_text(), "4");
    }

    #[test]
    fn a_table_without_rules_keeps_its_sums_and_leaves_the_list_under_it() {
        for items in 3..=5 {
            let detector = TableDetector::new();
            let (tables, rest) = detector.detect(order_without_rules(items));
            assert_eq!(tables.len(), 1, "{items} items");
            let table = detector.to_table_model(&tables[0]);
            let rows: Vec<Vec<String>> = table
                .rows
                .iter()
                .map(|r| r.cells.iter().map(|c| c.plain_text()).collect())
                .collect();
            assert_eq!(rows.len(), 1 + items + 3, "{items} items: {rows:?}");
            assert_eq!(rows[0], ["No", "Item", "Size", "Qty", "Price", "Amount"]);
            assert_eq!(
                rows[2],
                [
                    "2",
                    "Cabinet, made",
                    "W800 D400",
                    "150",
                    "924,500",
                    "138,675,000"
                ]
            );
            let total = rows.last().unwrap();
            assert_eq!(total[5], "230,589,150");
            assert_eq!(total.iter().filter(|c| !c.is_empty()).count(), 2);
            assert_eq!(rest.len(), 6, "{items} items: the terms stay text");
        }
    }

    #[test]
    fn a_sum_is_a_name_and_a_figure_flush_with_the_last_column() {
        let over = vec![
            row_of(vec![
                set_at("Pump", 50.0, 90.0),
                ending_at("1,200", 300.0, 90.0),
            ]),
            row_of(vec![
                set_at("Valve", 50.0, 80.0),
                ending_at("80", 300.0, 80.0),
            ]),
        ];
        let is_sum = |spans| is_sum_row(&row_of(spans), &over);
        assert!(is_sum(vec![
            set_at("Total", 150.0, 70.0),
            ending_at("1,280", 300.0, 70.0)
        ]));
        // Ends elsewhere: a figure of something else.
        assert!(!is_sum(vec![
            set_at("Total", 150.0, 70.0),
            ending_at("1,280", 290.0, 70.0)
        ]));
        // Text where the figure would be, and a figure where the name would.
        assert!(!is_sum(vec![
            set_at("See", 150.0, 70.0),
            ending_at("page 4", 300.0, 70.0)
        ]));
        assert!(!is_sum(vec![
            set_at("12", 150.0, 70.0),
            ending_at("1,280", 300.0, 70.0)
        ]));
    }

    #[test]
    fn labels_head_a_table_one_to_each_column() {
        let columns = [50.0, 120.0, 200.0];
        let under = vec![row_of(vec![
            set_at("Pump", 50.0, 90.0),
            set_at("DN50", 120.0, 90.0),
            ending_at("1,200", 280.0, 90.0),
        ])];
        let heads = |spans| heads_the_columns(&row_of(spans), &columns, &under);
        assert!(heads(vec![
            set_at("Item", 70.0, 100.0),
            set_at("Size", 145.0, 100.0),
            set_at("Price", 235.0, 100.0)
        ]));
        // A column without a label, two labels over one column, and a row of cells.
        assert!(!heads(vec![
            set_at("Item", 70.0, 100.0),
            set_at("Price", 235.0, 100.0)
        ]));
        assert!(!heads(vec![
            set_at("Item", 50.0, 100.0),
            set_at("Kind", 85.0, 100.0),
            set_at("Price", 235.0, 100.0)
        ]));
        assert!(!heads(vec![
            set_at("Valve", 50.0, 100.0),
            set_at("DN80", 120.0, 100.0),
            ending_at("80", 280.0, 100.0)
        ]));
    }

    #[test]
    fn years_head_a_table_whose_first_column_has_no_name() {
        let columns = [50.0, 200.0, 280.0];
        let under = vec![row_of(vec![
            set_at("Revenue", 50.0, 90.0),
            ending_at("1,200", 250.0, 90.0),
            ending_at("1,100", 330.0, 90.0),
        ])];
        let heads = |spans| heads_the_columns(&row_of(spans), &columns, &under);
        assert!(heads(vec![
            set_at("2017", 220.0, 100.0),
            set_at("2016", 300.0, 100.0)
        ]));
        assert!(!heads(vec![
            ending_at("980", 250.0, 100.0),
            ending_at("870", 330.0, 100.0)
        ]));
    }

    /// Between the names of the columns and the first full row may stand what opens the rows.
    #[test]
    fn a_line_that_opens_the_rows_does_not_part_them_from_their_names() {
        let rows_of = |between: &str| {
            let mut rows = vec![
                row_of(vec![
                    set_at("2017", 220.0, 124.0),
                    set_at("2016", 300.0, 124.0),
                ]),
                row_of(vec![set_at(between, 50.0, 112.0)]),
            ];
            for (i, name) in ["Sales", "Fees", "Other"].iter().enumerate() {
                let y = 100.0 - 12.0 * i as f32;
                rows.push(row_of(vec![
                    set_at(name, 50.0, y),
                    ending_at("1,200", 250.0, y),
                    ending_at("1,100", 330.0, y),
                ]));
            }
            for (i, row) in rows.iter_mut().enumerate() {
                row.sources = vec![i];
            }
            let mut table = DetectedTable {
                top_y: 100.0,
                bottom_y: 76.0,
                left_x: 50.0,
                right_x: 330.0,
                columns: vec![50.0, 200.0, 280.0],
                rows: rows[2..].to_vec(),
                confidence: 1.0,
            };
            let mut used = std::collections::HashSet::from([2, 3, 4]);
            take_in_head_and_sums(&mut table, &rows, &mut used);
            table.rows.len()
        };
        assert_eq!(rows_of("Revenues:"), 5);
        // A line of text runs past the first column.
        assert_eq!(rows_of("The amounts below are in thousands"), 3);
    }

    /// A name wraps: its lines are one cell.
    #[test]
    fn the_lines_of_a_cell_are_read_from_the_top() {
        let cell = [
            set_at("Ratio", 120.0, 100.0),
            set_at("Loss", 120.0, 112.0),
            sized("2", 145.0, 103.0, 6.0),
        ];
        let lines: Vec<Vec<String>> = lines_of_cell(&cell)
            .iter()
            .map(|line| line.iter().map(|s| s.text.clone()).collect())
            .collect();
        assert_eq!(lines, [vec!["Loss"], vec!["Ratio", "2"]]);
    }

    /// The name of a group of columns is centred over them and starts at none.
    #[test]
    fn names_of_groups_over_the_names_of_columns_belong_to_the_table() {
        let table_of = |over: Vec<TextSpan>| {
            let mut rows = vec![
                row_of(over),
                row_of(vec![
                    set_at("Age", 50.0, 110.0),
                    set_at("Female", 120.0, 110.0),
                    set_at("Male", 190.0, 110.0),
                ]),
                row_of(vec![
                    set_at("20", 50.0, 98.0),
                    set_at("0.12", 120.0, 98.0),
                    set_at("0.15", 190.0, 98.0),
                ]),
            ];
            for (i, row) in rows.iter_mut().enumerate() {
                row.sources = vec![i];
            }
            let mut used = std::collections::HashSet::from([1, 2]);
            let mut table = DetectedTable {
                top_y: 110.0,
                bottom_y: 98.0,
                left_x: 50.0,
                right_x: 210.0,
                columns: vec![50.0, 120.0, 190.0],
                rows: rows[1..].to_vec(),
                confidence: 1.0,
            };
            take_in_group_names(&mut table, &rows, &mut used);
            table.rows.len()
        };
        // Between the left of `Female` and the right of `Male`.
        let run = set_at("Male", 190.0, 110.0);
        let centre = (120.0 + run.x + run.width) / 2.0;
        let mut name = set_at("Non-Tobacco", 0.0, 122.0);
        name.x = centre - name.width / 2.0;
        assert_eq!(table_of(vec![name]), 3);
        // The end of a paragraph begins at the margin.
        assert_eq!(table_of(vec![set_at("as follows:", 50.0, 122.0)]), 2);
    }

    /// `0.31*` with the star set as a superscript: one row, the star after the value.
    #[test]
    fn test_group_into_rows_keeps_superscripts_with_their_row() {
        let detector = TableDetector::new();
        let spans = vec![
            sized("IM", 10.0, 400.0, 8.0),
            sized("0.31", 60.0, 400.0, 8.0),
            sized("*", 84.0, 404.0, 5.0),
            sized("0.77", 120.0, 400.0, 8.0),
            sized("**", 144.0, 404.0, 5.0),
            sized("IBE", 10.0, 390.0, 8.0),
            sized("0.30", 60.0, 390.0, 8.0),
            sized("2", 84.0, 387.0, 5.0),
        ];

        let rows = detector.group_into_rows(&spans);
        let texts: Vec<Vec<&str>> = rows
            .iter()
            .map(|r| r.spans.iter().map(|s| s.text.as_str()).collect())
            .collect();
        assert_eq!(
            texts,
            vec![vec!["IM", "0.31*", "0.77**"], vec!["IBE", "0.302"],]
        );
    }

    /// A browser sets `sup` at five sixths of the text.
    #[test]
    fn a_superscript_little_smaller_than_its_text_belongs_to_it() {
        let spans = vec![
            sized("24 m", 10.0, 400.0, 12.0),
            sized("2", 34.0, 405.5, 10.0),
            sized("and 60 m", 42.0, 400.0, 12.0),
            sized("3", 90.0, 405.5, 10.0),
        ];
        let rows = TableDetector::new().group_into_rows(&spans);
        assert_eq!(rows.len(), 1);
        let texts: Vec<&str> = rows[0].spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["24 m2", "and 60 m3"]);
    }

    /// Words whose baselines differ by a fraction of a point — an OCR layer lifts each by
    /// its own text rise — read left to right in their row.
    #[test]
    fn test_group_into_rows_reads_a_row_left_to_right() {
        let detector = TableDetector::new();
        let spans = vec![
            make_span("Fifth", 10.0, 400.0),
            make_span("day", 50.0, 400.0),
            make_span("a", 80.0, 400.4),
            make_span("syndrome", 95.0, 400.0),
        ];
        let rows = detector.group_into_rows(&spans);
        assert_eq!(rows.len(), 1);
        let words: Vec<&str> = rows[0].spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(words, ["Fifth", "day", "a", "syndrome"]);
    }

    /// Names of groups and names of columns, each over two lines, are two rows; a column nothing
    /// stands in, and a line of spaces, are none.
    #[test]
    fn a_header_of_wrapped_names_has_a_row_for_each_tier() {
        let row = |y: f32, cells: &[(f32, &str)]| TableRowData {
            y,
            spans: cells
                .iter()
                .map(|&(x, text)| {
                    let mut span = TextSpan::new(text.to_string(), x, y, 8.0, "Body".to_string());
                    span.width = text.len() as f32 * 4.0;
                    span
                })
                .collect(),
            sources: Vec::new(),
        };
        let model = |pitch: f32| {
            let mut rows = vec![
                row(700.0, &[(132.0, "Contour"), (214.0, "Contour Strip")]),
                row(691.0, &[(132.0, "Farming"), (214.0, "Cropping")]),
                row(683.0, &[(60.0, " ")]),
                row(
                    675.0,
                    &[(60.0, "Slope"), (132.0, "Length"), (214.0, "Width")],
                ),
                row(666.0, &[(60.0, "(%)"), (132.0, "(ft)"), (214.0, "(ft)")]),
            ];
            rows.extend((1..6).map(|i| {
                let y = 666.0 - pitch * i as f32;
                row(y, &[(60.0, "12"), (132.0, "400"), (214.0, "130")])
            }));
            TableDetector::new().to_table_model(&DetectedTable {
                top_y: 708.0,
                bottom_y: 500.0,
                left_x: 60.0,
                right_x: 300.0,
                columns: vec![60.0, 132.0, 180.0, 214.0],
                rows,
                confidence: 1.0,
            })
        };
        let text = |table: &Table, r: usize| -> Vec<String> {
            let cells = table.rows[r].cells.iter();
            cells.map(|c| c.plain_text().trim().to_string()).collect()
        };
        let open = model(16.0);
        assert_eq!(
            text(&open, 0),
            ["", "Contour Farming", "Contour Strip Cropping"]
        );
        assert_eq!(text(&open, 1), ["Slope (%)", "Length (ft)", "Width (ft)"]);
        assert_eq!((open.header_rows, open.rows.len()), (2, 7));
        assert_eq!(model(9.0).rows.len(), 9);
    }

    /// Smaller text in the next column, on a baseline a little above, is running
    /// text of its own — not marks on this row.
    #[test]
    fn test_group_into_rows_keeps_a_neighbouring_columns_line_apart() {
        let detector = TableDetector::new();
        let spans = vec![
            sized("True-crime series looks at", 10.0, 400.0, 9.0),
            sized("grimly chasing", 200.0, 404.5, 7.0),
        ];
        assert_eq!(detector.group_into_rows(&spans).len(), 2);
    }

    /// Body-size cells beside a large watermark glyph are not marks on the watermark.
    #[test]
    fn test_group_into_rows_does_not_fold_text_into_a_watermark() {
        let detector = TableDetector::new();
        let spans = vec![
            sized("A", 100.0, 440.0, 40.0),
            sized("PPO", 124.0, 430.0, 8.0),
            sized("31.1", 160.0, 430.0, 8.0),
        ];
        assert_eq!(detector.group_into_rows(&spans).len(), 2);
    }

    /// Marks set one after another (`1•2`) fold into the token before them and leave
    /// the row's span count alone — a caption with footnote marks is still one cell.
    #[test]
    fn test_group_into_rows_folds_chained_marks_into_their_token() {
        let detector = TableDetector::new();
        let spans = vec![
            sized("season.", 10.0, 400.0, 7.6),
            sized("1", 52.0, 404.5, 5.2),
            sized("2", 58.0, 404.5, 5.2),
        ];
        let rows = detector.group_into_rows(&spans);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].spans.len(), 1);
        assert_eq!(rows[0].spans[0].text, "season.12");
    }

    /// A row of smaller text a full line below is its own row, not a subscript.
    #[test]
    fn test_group_into_rows_keeps_a_smaller_row_at_line_spacing() {
        let detector = TableDetector::new();
        let spans = vec![
            sized("A", 10.0, 400.0, 10.0),
            sized("B", 60.0, 400.0, 10.0),
            sized("note", 10.0, 388.0, 7.0),
        ];
        assert_eq!(detector.group_into_rows(&spans).len(), 2);
    }

    /// A caption written one span per word is one run of text, not a table row.
    #[test]
    fn test_word_spans_are_one_run_and_cells_are_separate() {
        let row = |spans: Vec<TextSpan>| TableRowData {
            y: 100.0,
            spans,
            sources: Vec::new(),
        };
        // make_span widths are 6pt per character at 12pt: "Table" ends at 40, a 3pt word
        // space, then "4." ends at 55, another word space, then the caption.
        let caption = row(vec![
            make_span("Table", 10.0, 100.0),
            make_span("4.", 43.0, 100.0),
            make_span("Interactive", 58.0, 100.0),
        ]);
        assert_eq!(separated_runs(&caption), 1);
        let cells = row(vec![
            make_span("Name", 10.0, 100.0),
            make_span("Age", 60.0, 100.0),
            make_span("City", 110.0, 100.0),
        ]);
        assert_eq!(separated_runs(&cells), 3);
    }

    #[test]
    fn test_detect_columns() {
        let detector = TableDetector::new();
        let rows = vec![
            TableRowData {
                y: 100.0,
                spans: vec![make_span("A1", 10.0, 100.0), make_span("B1", 60.0, 100.0)],
                sources: Vec::new(),
            },
            TableRowData {
                y: 85.0,
                spans: vec![make_span("A2", 10.0, 85.0), make_span("B2", 60.0, 85.0)],
                sources: Vec::new(),
            },
            TableRowData {
                y: 70.0,
                spans: vec![make_span("A3", 10.0, 70.0), make_span("B3", 60.0, 70.0)],
                sources: Vec::new(),
            },
        ];

        let columns = detector.detect_columns(&rows);
        assert_eq!(columns.len(), 2);
    }

    #[test]
    fn test_detect_simple_table() {
        let detector = TableDetector::new();
        let spans = vec![
            // Header row
            make_span("Name", 10.0, 100.0),
            make_span("Age", 60.0, 100.0),
            // Data row 1
            make_span("Alice", 10.0, 85.0),
            make_span("30", 60.0, 85.0),
            // Data row 2
            make_span("Bob", 10.0, 70.0),
            make_span("25", 60.0, 70.0),
        ];

        let (tables, remaining) = detector.detect(spans);
        assert_eq!(tables.len(), 1);
        assert!(remaining.is_empty());

        let table = &tables[0];
        assert_eq!(table.rows.len(), 3);
        assert_eq!(table.columns.len(), 2);
    }

    /// A mark folded into its value's text is consumed with the table: matching
    /// consumed spans by their text left both the changed span and the mark behind,
    /// and they reappeared as body text after the table.
    #[test]
    fn test_detect_consumes_folded_marks_with_the_table() {
        let detector = TableDetector::new();
        let spans = vec![
            sized("Name", 10.0, 100.0, 12.0),
            sized("Value", 60.0, 100.0, 12.0),
            sized("Alice", 10.0, 85.0, 12.0),
            sized("30", 60.0, 85.0, 12.0),
            sized("*", 72.0, 90.0, 7.0),
            sized("Bob", 10.0, 70.0, 12.0),
            sized("25", 60.0, 70.0, 12.0),
        ];

        let (tables, remaining) = detector.detect(spans);
        assert_eq!(tables.len(), 1);
        assert!(remaining.is_empty(), "left behind: {remaining:?}");
        let texts: Vec<&str> = tables[0].rows[1]
            .spans
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(texts, vec!["Alice", "30*"]);
    }

    /// The paragraph after a table is no row of it, though it stands a row's height below and
    /// near the first column: it begins at the margin of the text above the table, not where
    /// the cells do. A last row that begins where they do stays.
    #[test]
    fn the_line_below_a_table_at_the_text_margin_is_not_its_row() {
        let spans = |tail_x: f32| {
            let mut spans = vec![make_span(
                "The figures of each line are as follows.",
                56.8,
                733.0,
            )];
            for (i, row) in [
                ["Item", "Rate", "Time"],
                ["Press", "92.5", "2"],
                ["Weld", "88.1", "5"],
                ["Paint", "95.0", "1"],
            ]
            .iter()
            .enumerate()
            {
                for (text, x) in row.iter().zip([58.2, 135.0, 193.0]) {
                    spans.push(make_span(text, x, 700.0 - 33.0 * i as f32));
                }
            }
            spans.push(make_span("End.", tail_x, 568.0));
            spans
        };
        let detector = TableDetector::new();
        let (tables, rest) = detector.detect(spans(56.8));
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].rows.len(), 4);
        assert!(rest.iter().any(|s| s.text == "End."));
        let (tables, _) = detector.detect(spans(58.2));
        assert_eq!(tables[0].rows.len(), 5);
    }

    #[test]
    fn test_no_table_single_column() {
        let detector = TableDetector::new();
        let spans = vec![
            make_span("Line 1", 10.0, 100.0),
            make_span("Line 2", 10.0, 85.0),
            make_span("Line 3", 10.0, 70.0),
        ];

        let (tables, remaining) = detector.detect(spans);
        assert!(tables.is_empty());
        assert_eq!(remaining.len(), 3);
    }

    #[test]
    fn test_table_model_conversion() {
        let detector = TableDetector::new();
        let detected = DetectedTable {
            top_y: 100.0,
            bottom_y: 70.0,
            left_x: 10.0,
            right_x: 100.0,
            columns: vec![10.0, 60.0],
            rows: vec![
                TableRowData {
                    y: 100.0,
                    spans: vec![
                        make_span("Name", 10.0, 100.0),
                        make_span("Age", 60.0, 100.0),
                    ],
                    sources: Vec::new(),
                },
                TableRowData {
                    y: 85.0,
                    spans: vec![make_span("Alice", 10.0, 85.0), make_span("30", 60.0, 85.0)],
                    sources: Vec::new(),
                },
            ],
            confidence: 1.0,
        };

        let table = detector.to_table_model(&detected);
        assert_eq!(table.row_count(), 2);
        assert_eq!(table.column_count(), 2);
        assert_eq!(table.header_rows, 1);
    }

    #[test]
    fn test_numbered_list_not_detected_as_table() {
        let detector = TableDetector::new();
        // Simulates a numbered list where number and text are separate spans
        let spans = vec![
            make_span("1.", 50.0, 400.0),
            make_span("장비관리설정", 80.0, 400.0),
            make_span("2.", 50.0, 370.0),
            make_span("Object관리", 80.0, 370.0),
            make_span("3.", 50.0, 340.0),
            make_span("정책관리 및 라우팅", 80.0, 340.0),
            make_span("4.", 50.0, 310.0),
            make_span("VPN", 80.0, 310.0),
            make_span("5.", 50.0, 280.0),
            make_span("운영관리", 80.0, 280.0),
        ];

        let (tables, remaining) = detector.detect(spans);
        assert!(
            tables.is_empty(),
            "Numbered list should not be detected as a table"
        );
        assert_eq!(remaining.len(), 10);
    }

    /// A dash drawn as a run of its own against the number after it is that number's sign:
    /// rows that open with one are not bullet items.
    #[test]
    fn a_minus_sign_drawn_as_its_own_run_is_not_a_bullet() {
        let detector = TableDetector::new();
        let row = |y: f32, dash: &str, gap: f32| TableRowData {
            y,
            spans: vec![
                measured(dash, 50.0, y, 4.0),
                measured("0.2", 54.0 + gap, y, 15.0),
                measured("4.5", 120.0, y, 15.0),
            ],
            sources: Vec::new(),
        };
        let columns = [50.0, 120.0];
        let signed: Vec<_> = (0..4)
            .map(|i| row(400.0 - 20.0 * i as f32, "-", 0.0))
            .collect();
        assert!(!detector.is_list_pattern(&signed, &columns));
        let signed: Vec<_> = (0..4)
            .map(|i| row(400.0 - 20.0 * i as f32, "\u{2013}", 0.0))
            .collect();
        assert!(!detector.is_list_pattern(&signed, &columns));
        // Set apart from the text after it, the dash is a bullet.
        let bullets: Vec<_> = (0..4)
            .map(|i| row(400.0 - 20.0 * i as f32, "-", 20.0))
            .collect();
        assert!(detector.is_list_pattern(&bullets, &columns));
    }

    #[test]
    fn test_bullet_list_not_detected_as_table() {
        let detector = TableDetector::new();
        // Simulates a bullet list with "-" markers
        let spans = vec![
            make_span("-", 50.0, 400.0),
            make_span("Management", 80.0, 400.0),
            make_span("-", 50.0, 370.0),
            make_span("Interface/Service Option", 80.0, 370.0),
            make_span("-", 50.0, 340.0),
            make_span("Firmware", 80.0, 340.0),
        ];

        let (tables, remaining) = detector.detect(spans);
        assert!(
            tables.is_empty(),
            "Bullet list should not be detected as a table"
        );
        assert_eq!(remaining.len(), 6);
    }

    fn make_span_w(text: &str, x: f32, y: f32, font_size: f32) -> TextSpan {
        TextSpan {
            text: text.to_string(),
            links: Vec::new(),
            x,
            y,
            width: 0.0,
            width_measured: false,
            ink_width: None,
            font_size,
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

    fn measured(text: &str, x: f32, y: f32, width: f32) -> TextSpan {
        TextSpan {
            width,
            width_measured: true,
            ink_width: None,
            ..make_span_w(text, x, y, 12.0)
        }
    }

    /// Rows of `cells` of `(text, x, width)`, 12 apart, at 10pt.
    fn cell_rows(rows: &[&[(&str, f32, f32)]]) -> Vec<TextSpan> {
        let at = |i: usize| 700.0 - 12.0 * i as f32;
        rows.iter()
            .enumerate()
            .flat_map(|(i, row)| row.iter().map(move |&(t, x, w)| measured(t, x, at(i), w)))
            .collect()
    }

    fn texts_of<'a>(table: &'a DetectedTable) -> Vec<Vec<&'a str>> {
        let texts = |r: &'a TableRowData| r.spans.iter().map(|s| s.text.as_str()).collect();
        table.rows.iter().map(texts).collect()
    }

    /// A table without rules whose cells wrap, each centred in the height of its row, as a word
    /// processor sets it: `(text, x, y down the page, width)`.
    fn banded_table() -> Vec<TextSpan> {
        [
            ("Symptom", 67.4, 154.5, 48.0),
            ("Cause", 170.9, 154.5, 32.0),
            ("Remedy", 331.0, 154.5, 44.0),
            ("The motor stands", 67.4, 200.6, 85.0),
            ("Something keeps the belt", 170.9, 191.4, 136.0),
            ("from turning.", 170.9, 209.7, 61.0),
            ("Switch the machine off at the", 331.0, 182.3, 195.0),
            ("wall and take out whatever is", 331.0, 200.6, 184.0),
            ("in the way.", 331.0, 218.9, 45.0),
            ("It does not get", 67.4, 246.7, 74.0),
            ("warm", 67.4, 265.0, 22.0),
            ("The probe reads more than", 170.9, 246.7, 136.0),
            ("there is.", 170.9, 265.0, 72.0),
            ("Hold it against the other one", 331.0, 246.7, 199.0),
            ("and note both.", 331.0, 265.0, 61.0),
        ]
        .iter()
        .map(|&(t, x, y, w)| measured(t, x, 800.0 - y, w))
        .collect()
    }

    #[test]
    fn rows_of_wrapped_cells_are_told_by_the_space_across_every_column() {
        let mut spans = banded_table();
        spans.push(measured("What to call it", 64.4, 505.0, 90.0));
        let (tables, rest) = TableDetector::new().detect(spans);
        assert_eq!(tables.len(), 1);
        let table = TableDetector::new().to_table_model(&tables[0]);
        let text: Vec<Vec<String>> = table
            .rows
            .iter()
            .map(|r| r.cells.iter().map(|c| c.plain_text()).collect())
            .collect();
        assert_eq!(
            text,
            [
                ["Symptom", "Cause", "Remedy"],
                [
                    "The motor stands",
                    "Something keeps the belt from turning.",
                    "Switch the machine off at the wall and take out whatever is in the way."
                ],
                [
                    "It does not get warm",
                    "The probe reads more than there is.",
                    "Hold it against the other one and note both."
                ],
            ]
        );
        assert_eq!(
            rest.len(),
            1,
            "the title under the table is not the table's"
        );
    }

    #[test]
    fn columns_of_the_pages_text_are_no_bands() {
        // Names of a schedule over what each says, not of columns.
        let mut spans = banded_table();
        spans[1].text = "Cause: found".to_string();
        assert!(banded_grids(&TableDetector::new().group_into_rows(&spans)).is_empty());

        // A cell of many lines is a column of text beside the rows.
        let mut spans = banded_table();
        assert_eq!(
            banded_grids(&TableDetector::new().group_into_rows(&spans)).len(),
            1
        );
        spans.extend((0..9).map(|i| {
            let y = 800.0 - 283.3 - 18.3 * i as f32;
            measured("and so on it goes", 331.0, y, 190.0)
        }));
        assert!(banded_grids(&TableDetector::new().group_into_rows(&spans)).is_empty());
    }

    /// Rows of one line each in groups with a space between: the groups are not rows.
    #[test]
    fn groups_of_one_line_rows_are_no_bands() {
        let row = |y: f32| {
            vec![
                measured("Name", 67.0, y, 40.0),
                measured("Place", 170.0, y, 40.0),
                measured("Post", 330.0, y, 40.0),
            ]
        };
        let ys = [700.0, 670.0, 655.0, 640.0, 610.0, 595.0, 580.0];
        let spans: Vec<TextSpan> = ys.iter().flat_map(|&y| row(y)).collect();
        assert!(banded_grids(&group_into_rows(&spans, 0.4)).is_empty());
        assert_eq!(
            banded_grids(&group_into_rows(&banded_table(), 0.4)).len(),
            1
        );
    }

    /// A justified line of text whose words happen to start at the columns stands under a table.
    #[test]
    fn a_line_of_text_under_the_columns_is_no_row_of_cells() {
        let mut columns = [(71.0, 94.0), (164.0, 198.0), (294.0, 361.0)];
        let line = |x: f32| TableRowData {
            y: 100.0,
            spans: vec![
                measured("a note that runs", x, 100.0, 92.0),
                measured("on over all the columns", x + 96.0, 100.0, 126.0),
                measured("of the table", x + 226.0, 100.0, 60.0),
            ],
            sources: vec![0, 1, 2],
        };
        assert!(columns_of(&line(68.2), &mut columns, 6.0).is_none());
    }

    /// `cells` of `(text, middle, width)` on the line at `y`.
    fn centred(y: f32, cells: &[(&str, f32, f32)]) -> Vec<TextSpan> {
        let place = |&(t, middle, w): &(&str, f32, f32)| measured(t, middle - w / 2.0, y, w);
        cells.iter().map(place).collect()
    }

    /// Cells centred across and down: the figures stand between the two lines of their row's name.
    fn centred_table(shift: f32) -> Vec<TextSpan> {
        let figures = |y: f32, count: &'static str| {
            let cells = [
                (count, 268.0, 28.0),
                ("1.0", 321.0, 20.0),
                ("6.0", 386.0 + shift, 20.0),
            ];
            centred(y, &cells)
        };
        let head = [
            ("N", 268.0, 9.0),
            ("Minimum", 321.0, 54.0),
            ("Maximum", 386.0, 57.0),
        ];
        [
            centred(728.0, &head),
            vec![measured("Sleep quality during", 76.0, 706.0, 122.0)],
            figures(700.0, "2017"),
            vec![measured("ordinary nights", 76.0, 692.0, 95.0)],
            vec![measured("Sleep quality during", 76.0, 670.0, 122.0)],
            figures(664.0, "1981"),
            vec![measured("nights on call", 76.0, 656.0, 90.0)],
        ]
        .concat()
    }

    #[test]
    fn centred_cells_are_a_table_and_a_name_of_two_lines_is_one_cell() {
        let mut spans = centred_table(0.0);
        let after = "The figures below show how the scores are spread.";
        spans.push(measured(after, 72.0, 610.0, 260.0));
        let (tables, rest) = TableDetector::new().detect(spans);
        assert_eq!(tables.len(), 1);
        let table = TableDetector::new().to_table_model(&tables[0]);
        let text: Vec<Vec<String>> = table
            .rows
            .iter()
            .map(|r| r.cells.iter().map(|c| c.plain_text()).collect())
            .collect();
        assert_eq!(
            text,
            [
                ["", "N", "Minimum", "Maximum"],
                ["Sleep quality during ordinary nights", "2017", "1.0", "6.0"],
                ["Sleep quality during nights on call", "1981", "1.0", "6.0"],
            ]
        );
        assert_eq!(rest.len(), 1, "the line of text below is not the table's");
    }

    #[test]
    fn cells_whose_middles_differ_are_not_centred() {
        let rows = |shift| group_into_rows(&centred_table(shift), 0.4);
        assert_eq!(centred_grids(&rows(0.0)).len(), 1);
        assert!(centred_grids(&rows(6.0)).is_empty());
    }

    #[test]
    fn the_word_spaces_of_a_line_stretched_to_its_measure_part_no_columns() {
        let words = [18.0, 40.0, 14.0, 22.0, 60.0, 12.0, 30.0];
        let line = |gaps: [f32; 6]| {
            let mut x = 72.0;
            let place = |(i, &w): (usize, &f32)| {
                let span = measured("word", x, 700.0, w);
                x += w + gaps.get(i).copied().unwrap_or(0.0);
                span
            };
            row_of(words.iter().enumerate().map(place).collect())
        };
        assert_eq!(stretched_word_space(&line([9.0; 6])), Some(9.0));
        // Cells: the room between them is what their words leave.
        assert_eq!(
            stretched_word_space(&line([9.0, 14.0, 6.0, 11.0, 16.0, 8.0])),
            None
        );
        // Figures of one width stand evenly in a table too.
        let figures = (0..7).map(|i| measured("0.91", 72.0 + 31.0 * i as f32, 700.0, 22.0));
        assert_eq!(stretched_word_space(&row_of(figures.collect())), None);
    }

    #[test]
    fn a_gap_that_holds_a_formula_s_scripts_is_not_empty() {
        let rows = |scripts: bool| {
            let mut rows = Vec::new();
            for i in 0..3 {
                let y = 700.0 - 33.0 * i as f32;
                rows.push(row_of(vec![
                    measured("norm q", 76.0, y, 34.0),
                    measured("is at most", 134.0, y, 50.0),
                ]));
                if scripts {
                    let mut script = measured("0,h", 111.0, y - 3.0, 20.0);
                    script.font_size = 8.0;
                    rows.push(row_of(vec![script]));
                }
            }
            rows
        };
        assert!(TableDetector::only_word_spaces_part(&rows(true), 134.0));
        assert!(!TableDetector::only_word_spaces_part(&rows(false), 134.0));
    }

    #[test]
    fn columns_narrower_than_the_least_gap_are_columns_where_their_places_were_given() {
        let rows: [&[(&str, f32, f32)]; 4] = [
            &[
                ("밸브", 72.0, 20.0),
                ("횟수", 95.0, 20.0),
                ("상태", 118.0, 20.0),
            ],
            &[
                ("주관", 72.0, 20.0),
                ("4", 95.0, 5.5),
                ("열림", 118.0, 20.0),
            ],
            &[
                ("배수", 72.0, 20.0),
                ("18", 95.0, 11.0),
                ("닫힘", 118.0, 20.0),
            ],
            &[
                ("비상", 72.0, 20.0),
                ("5", 95.0, 5.5),
                ("닫힘", 118.0, 20.0),
            ],
        ];
        let mut spans = cell_rows(&rows);
        spans.push(measured("아래 표를 본다.", 72.0, 712.0, 68.0));
        spans.push(measured(
            "표에 없는 것은 위원회가 정한다.",
            72.0,
            652.0,
            150.0,
        ));
        let (tables, rest) = TableDetector::new().detect(spans);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].columns.len(), 3);
        assert_eq!(texts_of(&tables[0])[2], ["배수", "18", "닫힘"]);
        assert_eq!(tables[0].rows.len(), 4);
        assert_eq!(rest.len(), 2);
    }

    #[test]
    fn cells_of_two_words_evenly_apart_are_not_a_line_of_text() {
        let rows: [&[(&str, f32, f32)]; 4] = [
            &[
                ("항목", 72.0, 20.0),
                ("담당", 121.0, 20.0),
                ("기한", 160.0, 20.0),
            ],
            &[
                ("온도 기록", 72.0, 43.0),
                ("설비팀", 121.0, 30.0),
                ("매달 말", 160.0, 33.0),
            ],
            &[
                ("압력 시험", 72.0, 43.0),
                ("안전팀", 121.0, 30.0),
                ("분기 말", 160.0, 33.0),
            ],
            &[
                ("밸브 점검", 72.0, 43.0),
                ("운영팀", 121.0, 30.0),
                ("매주 월", 160.0, 33.0),
            ],
        ];
        let (tables, rest) = TableDetector::new().detect(cell_rows(&rows));
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].columns.len(), 3);
        assert!(rest.is_empty());
    }

    /// Words that line up because each line's words are as long as the next's end where the
    /// others end too: nothing gave them their places.
    /// A wide table is one by its rows filling its columns, each at one place.
    #[test]
    fn a_wide_table_of_figures_is_a_table() {
        for columns in [9usize, 14] {
            let spans: Vec<TextSpan> = (0..6)
                .flat_map(|row| {
                    (0..columns).map(move |col| {
                        let text = format!("{}.{}{}", (row + col) % 10, row, col % 10);
                        measured(
                            &text,
                            40.0 + 36.0 * col as f32,
                            700.0 - 12.0 * row as f32,
                            16.0,
                        )
                    })
                })
                .collect();
            let (tables, rest) = TableDetector::new().detect(spans);
            assert_eq!(tables.len(), 1, "{columns} columns");
            assert_eq!(tables[0].columns.len(), columns);
            assert!(tables[0].confidence >= 0.9, "{}", tables[0].confidence);
            assert!(rest.is_empty());
        }
    }

    /// Text of width `width` with its middle at `x`, on line `row`.
    fn middle_at(text: &str, x: f32, row: usize, width: f32) -> TextSpan {
        measured(text, x - width / 2.0, 700.0 - 14.0 * row as f32, width)
    }

    /// A list of names and a centred column beside them, under a line that names that column.
    #[test]
    fn names_beside_a_centred_column_are_a_table() {
        let mut spans = vec![middle_at("Jurisdiction", 450.0, 0, 60.0)];
        for (i, (name, place, width)) in [
            ("First Holdings Limited", "Hong Kong", 50.0),
            ("Second LLC", "Delaware, U.S.", 72.0),
            ("Third Inc.", "Canada", 36.0),
            ("Fourth Insurance Company", "Arizona, U.S.", 66.0),
            ("Fifth K.K.", "Japan", 30.0),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 700.0 - 14.0 * (i + 1) as f32;
            spans.push(measured(name, 60.0, y, name.len() as f32 * 5.0));
            spans.push(middle_at(place, 450.0, i + 1, width));
        }
        let (tables, rest) = TableDetector::new().detect(spans);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].rows.len(), 6);
        assert_eq!(tables[0].columns.len(), 2);
        assert!(rest.is_empty());
    }

    /// Two authors side by side, each over an affiliation and an address.
    #[test]
    fn centred_text_beside_centred_text_is_no_list() {
        let spans: Vec<TextSpan> = [
            (("Ann Author", 60.0), ("Bernard Q. Writer", 92.0)),
            (("Some Institute", 78.0), ("Another University", 98.0)),
            (("Springfield", 58.0), ("Shelbyville Heights", 100.0)),
            (("ann at example", 80.0), ("writer at example", 94.0)),
        ]
        .into_iter()
        .enumerate()
        .flat_map(|(i, ((a, wa), (b, wb)))| {
            [middle_at(a, 180.0, i, wa), middle_at(b, 420.0, i, wb)]
        })
        .collect();
        let rows = TableDetector::new().group_into_rows(&spans);
        assert_eq!(rows.len(), 4);
        assert!(set_off_grids(&rows).is_empty());
    }

    /// Two columns of justified text, the paragraphs of the second opening further in: its lines
    /// end at one place and do not all begin at one.
    #[test]
    fn two_columns_of_justified_text_are_no_list() {
        let line = "처음부터 끝까지 이어지는 글의 한 줄";
        let page = |indent: f32| -> Vec<TextSpan> {
            (0..8)
                .flat_map(|row| {
                    let y = 700.0 - 14.0 * row as f32;
                    let set_in = if row % 3 == 0 { indent } else { 0.0 };
                    [
                        measured(line, 60.0, y, 230.0),
                        measured(line, 310.0 + set_in, y, 230.0 - set_in),
                    ]
                })
                .collect()
        };
        for indent in [10.0, 20.0] {
            let rows = TableDetector::new().group_into_rows(&page(indent));
            assert_eq!(rows.len(), 8);
            assert!(set_off_grids(&rows).is_empty(), "{indent}");
        }
        // A quotation mark hung out of the first column moves its leftmost ink, not its edge.
        let mut hung = page(20.0);
        hung[0] = measured(line, 55.0, 700.0, 235.0);
        let rows = TableDetector::new().group_into_rows(&hung);
        assert!(set_off_grids(&rows).is_empty());
    }

    /// The parts before a book's first page, whose pages are numbered in roman numerals.
    #[test]
    fn front_matter_and_its_roman_pages_are_contents() {
        let cells = |rows: &[(&str, &str)]| -> Vec<Vec<String>> {
            rows.iter()
                .map(|(a, b)| vec![a.to_string(), b.to_string()])
                .collect()
        };
        assert!(TableDetector::is_table_of_contents(&cells(&[
            ("Preface", "v"),
            ("Acknowledgments", "vii"),
            ("About the authors", "viii"),
            ("Introduction", "1"),
        ])));
        // One mark down a column is no page.
        assert!(!TableDetector::is_table_of_contents(&cells(&[
            ("Household type", "x"),
            ("Driver age", "x"),
            ("Vehicle use", "x"),
        ])));
    }

    /// As many pieces of text a row, but each where the one before it ends: words, or the signs
    /// of a formula.
    #[test]
    fn pieces_of_text_at_no_common_place_do_not_fill_columns() {
        let rows = |step: fn(usize, usize) -> f32| -> Vec<TableRowData> {
            let spans: Vec<TextSpan> = (0..6)
                .flat_map(|row| {
                    (0..9).map(move |col| {
                        let x = 40.0 + 40.0 * col as f32 + step(row, col);
                        measured("ab", x, 700.0 - 12.0 * row as f32, 11.0)
                    })
                })
                .collect();
            TableDetector::new().group_into_rows(&spans)
        };
        let columns: Vec<f32> = (0..9).map(|col| 40.0 + 40.0 * col as f32).collect();
        assert!(TableDetector::fills_its_columns(
            &rows(|_, _| 0.0),
            &columns
        ));
        let uneven = rows(|row, col| ((row * 7 + col * 5) % 6) as f32 * 4.0);
        assert!(!TableDetector::fills_its_columns(&uneven, &columns));
        assert!(!TableDetector::fills_its_columns(&uneven, &[]));
    }

    #[test]
    fn lines_of_equal_words_are_not_a_grid() {
        let line: &[(&str, f32, f32)] = &[
            ("기록은", 72.0, 30.0),
            ("삼년", 105.0, 20.0),
            ("동안", 128.0, 20.0),
            ("보관한다", 151.0, 40.0),
        ];
        let (tables, _) = TableDetector::new().detect(cell_rows(&[line, line, line, line]));
        assert!(tables.is_empty());
    }

    #[test]
    fn three_columns_of_running_text_are_not_a_grid() {
        let line = |a: f32| {
            [
                ("El trabajo aqui presentado", 72.0, 118.0 - a),
                ("O trabalho aqui apresentado", 200.0, 122.0 - a),
                ("The objective of this work", 328.0, 116.0 - a),
            ]
        };
        let rows = [line(0.0), line(9.0), line(3.0), line(12.0)];
        assert!(placed_grids(&group_into_rows(
            &cell_rows(&rows.each_ref().map(|r| r.as_slice())),
            0.4
        ))
        .is_empty());
    }

    /// The names and values a letter or a form begins with.
    #[test]
    fn short_values_beside_their_names_are_a_grid() {
        let found = |rows: usize, at: f32| {
            let cells = [
                [("Date", 72.0, 22.0), ("3 May", at, 28.0)],
                [("To", 72.0, 12.0), ("Site office", at, 48.0)],
                [("Keep for", 72.0, 38.0), ("3 years", at, 34.0)],
                [("From", 72.0, 24.0), ("Stores", at, 30.0)],
            ];
            let cells: Vec<&[(&str, f32, f32)]> = cells[..rows].iter().map(|r| &r[..]).collect();
            placed_grids(&group_into_rows(&cell_rows(&cells), 0.4)).len()
        };
        assert_eq!(found(4, 114.0), 1);
        // Too few rows to tell from text, and values too far off to be read with their names.
        assert_eq!(found(3, 114.0), 0);
        assert_eq!(found(4, 300.0), 0);
    }

    /// A name too long for its column goes on under itself, its value level with its first line or
    /// with the middle of them: one row either way.
    #[test]
    fn a_name_on_two_lines_has_one_row_with_its_value() {
        let grid = |lines: &[(&str, f32, f32, f32)]| -> Vec<String> {
            let spans: Vec<TextSpan> = lines
                .iter()
                .map(|&(text, x, down, width)| measured(text, x, 700.0 - down, width))
                .collect();
            let detector = TableDetector::new();
            let (tables, _) = detector.detect(spans);
            let Some(table) = tables.first() else {
                return Vec::new();
            };
            let table = detector.to_table_model(table);
            let text = |cell: &crate::model::TableCell| {
                let text = cell.plain_text();
                text.split_whitespace().collect::<Vec<_>>().join(" ")
            };
            let row = |r: &crate::model::TableRow| {
                let cells: Vec<String> = r.cells.iter().map(text).collect();
                cells.join("|")
            };
            table.rows.iter().map(row).collect()
        };
        let read = [
            "Unit|Stores",
            "Document number|QA-25",
            "To|Site office",
            "Issued|3 May",
        ];
        let under = grid(&[
            ("Unit", 72.0, 0.0, 18.0),
            ("Stores", 130.0, 0.0, 30.0),
            ("Document", 72.0, 16.0, 46.0),
            ("QA-25", 130.0, 16.0, 28.0),
            ("number", 72.0, 32.0, 34.0),
            ("To", 72.0, 48.0, 12.0),
            ("Site office", 130.0, 48.0, 48.0),
            ("Issued", 72.0, 64.0, 30.0),
            ("3 May", 130.0, 64.0, 28.0),
        ]);
        assert_eq!(under, read);
        let centred = grid(&[
            ("Unit", 72.0, 0.0, 18.0),
            ("Stores", 130.0, 0.0, 30.0),
            ("Document", 72.0, 18.0, 46.0),
            ("QA-25", 130.0, 26.0, 28.0),
            ("number", 72.0, 34.0, 34.0),
            ("To", 72.0, 52.0, 12.0),
            ("Site office", 130.0, 52.0, 48.0),
            ("Issued", 72.0, 70.0, 30.0),
            ("3 May", 130.0, 70.0, 28.0),
        ]);
        assert_eq!(centred, read);
    }

    /// Words of a name drawn apart are one name, and a name that had room for the next line's word
    /// beside it does not go on there: it is a name with no value.
    #[test]
    fn names_are_read_whole_and_no_further_than_they_go() {
        let rows = |cells: &[&[(&str, f32, f32)]]| -> Vec<Vec<String>> {
            paired_grids(&group_into_rows(&cell_rows(cells), 0.4))
                .iter()
                .flat_map(|(rows, _)| rows)
                .map(|r| r.spans.iter().map(|s| s.text.clone()).collect())
                .collect()
        };
        let pairs: Vec<&[(&str, f32, f32)]> = vec![
            &[("Date", 72.0, 22.0), ("3 May", 130.0, 28.0)],
            &[("To", 72.0, 12.0), ("Site office", 130.0, 48.0)],
            &[
                ("Keep", 72.0, 22.0),
                ("for", 96.5, 12.0),
                ("3 years", 130.0, 34.0),
            ],
            &[("From", 72.0, 24.0), ("Stores", 130.0, 30.0)],
        ];
        let whole = rows(&pairs);
        assert_eq!(whole.len(), 4);
        assert_eq!(whole[2], ["Keep", "for", "3 years"]);
        let mut more = pairs.clone();
        more.push(&[("Line", 72.0, 20.0)]);
        assert_eq!(rows(&more), whole);
        assert!(rows(&pairs[..3]).is_empty());
        let mut form = pairs.clone();
        form[1] = &[("To", 72.0, 12.0), (":", 130.0, 3.0)];
        assert!(rows(&form).is_empty());
    }

    /// The second line of a table of names and values is a pair of its own; over three columns of
    /// figures it is where the names of the columns go on.
    #[test]
    fn the_second_pair_of_names_and_values_is_a_row() {
        let first_row = |rows: &[&[(&str, f32, f32)]]| -> (usize, Vec<String>) {
            let detector = TableDetector::new();
            let (tables, _) = detector.detect(cell_rows(rows));
            assert_eq!(tables.len(), 1);
            let table = detector.to_table_model(&tables[0]);
            let cells = table.rows[0].cells.iter();
            let cells = cells.map(|c| c.plain_text().trim().to_string()).collect();
            (table.rows.len(), cells)
        };
        let pairs = first_row(&[
            &[("Author", 72.0, 32.0), ("Stores", 150.0, 30.0)],
            &[("Owner", 72.0, 30.0), ("Site office", 150.0, 48.0)],
            &[("Keep for", 72.0, 38.0), ("3", 150.0, 6.0)],
            &[("Line", 72.0, 20.0), ("821", 150.0, 18.0)],
        ]);
        assert_eq!(pairs, (4, vec!["Author".to_string(), "Stores".to_string()]));
        let figures: &[(&str, f32, f32)] = &[
            ("1,200", 72.0, 26.0),
            ("840", 190.0, 18.0),
            ("70", 290.0, 12.0),
        ];
        let (rows, names) = first_row(&[
            &[
                ("Earned", 72.0, 32.0),
                ("Incurred", 190.0, 38.0),
                ("Loss", 290.0, 22.0),
            ],
            &[
                ("Premium", 72.0, 40.0),
                ("Claims", 190.0, 34.0),
                ("Ratio", 290.0, 26.0),
            ],
            figures,
            figures,
            figures,
        ]);
        assert_eq!(names, ["Earned Premium", "Incurred Claims", "Loss Ratio"]);
        assert_eq!(rows, 4);
    }

    #[test]
    fn a_paragraph_wider_than_the_table_is_not_its_rows() {
        let rows: [&[(&str, f32, f32)]; 7] = [
            &[("The crew looks at every valve once a quarter.", 72.0, 230.0)],
            &[("It notes the day.", 72.0, 80.0)],
            &[("Main", 72.0, 22.0), ("open", 140.0, 22.0)],
            &[("Drain", 72.0, 25.0), ("closed", 140.0, 30.0)],
            &[("Spare", 72.0, 26.0), ("closed", 140.0, 30.0)],
            &[("What is left out is settled by the board.", 72.0, 210.0)],
            &[("It may wait.", 72.0, 55.0)],
        ];
        let (tables, rest) = TableDetector::new().detect(cell_rows(&rows));
        assert_eq!(tables.len(), 1);
        assert_eq!(texts_of(&tables[0])[0], ["Main", "open"]);
        assert_eq!(tables[0].rows.len(), 3);
        assert_eq!(rest.len(), 4);
    }

    /// Two columns parted by no more than a word space on every row are words; the same columns
    /// with room between them on one row are cells.
    #[test]
    fn a_column_needs_more_than_a_word_space_before_it_on_some_row() {
        let rows = |gap: f32| -> Vec<TableRowData> {
            (0..4)
                .map(|i| {
                    let y = 700.0 - i as f32 * 33.0;
                    let first = if i == 1 { 34.0 - gap } else { 31.0 };
                    row_of(vec![
                        measured("word", 76.0, y, first),
                        measured("word", 110.0, y, 31.0),
                    ])
                })
                .collect()
        };
        assert!(TableDetector::only_word_spaces_part(&rows(3.0), 110.0));
        assert!(!TableDetector::only_word_spaces_part(&rows(9.0), 110.0));
        assert!(!TableDetector::only_word_spaces_part(&rows(3.0), 75.0));
    }

    /// Lines of prose whose words line up at three places, one of them parted by a wide space.
    /// Cut at the wide space alone the halves do not run on often enough to read as prose; cut
    /// at every place the words line up, they do.
    #[test]
    fn prose_is_not_a_table_because_one_of_its_word_spaces_is_wide() {
        let lines = [
            ("Rates", "that follow", "from the first"),
            ("Terms", "which hold", "until the next"),
            ("Costs", "they bear", "when the owner"),
            ("Goods", "are moved", "before the sale"),
        ];
        let spans: Vec<TextSpan> = lines
            .iter()
            .enumerate()
            .flat_map(|(i, &(a, b, c))| {
                let y = 700.0 - i as f32 * 14.0;
                [
                    measured(a, 76.0, y, 31.0),
                    measured(b, 110.0, y, 60.0),
                    measured(c, 190.0, y, 84.0),
                ]
            })
            .collect();
        let detector = TableDetector::new();
        let rows = detector.group_into_rows(&spans);
        let columns = detector.detect_columns(&rows);
        assert_eq!(columns.len(), 2);
        assert_eq!(
            detector.refuses_at(&rows, &columns, &None, false, 274.0),
            None
        );
        assert_eq!(
            detector.refuses(&rows, &columns, &None, false, 274.0),
            Some("columns flow as prose")
        );
    }

    #[test]
    fn justified_prose_whose_runs_line_up_by_chance_is_not_a_table() {
        // Six justified lines, each broken into runs at word boundaries. Three rows
        // happen to start a run at x=200 and three at x=320 — but on every other row a
        // run passes straight through those x positions, so there is no whitespace
        // channel there and no column.
        let detector = TableDetector::new();
        let mut spans = Vec::new();
        for i in 0..6 {
            let y = 700.0 - i as f32 * 14.0;
            if i % 2 == 0 {
                spans.push(measured("the plastids are surrounded", 72.0, y, 124.0));
                spans.push(measured("by three membranes and in", 200.0, y, 116.0));
                spans.push(measured("the remaining lines by four", 320.0, y, 120.0));
            } else {
                spans.push(measured(
                    "a nucleomorph, remnants of the original",
                    72.0,
                    y,
                    180.0,
                ));
                spans.push(measured(
                    "algal nucleus located between the",
                    256.0,
                    y,
                    180.0,
                ));
            }
        }
        let (tables, remaining) = detector.detect(spans);
        assert!(
            tables.is_empty(),
            "prose must not become a table: {tables:?}"
        );
        assert_eq!(remaining.len(), 15);
    }

    /// A justified line drawn word by word: `words` set from `x0`, each `word_width` wide,
    /// `space` apart.
    fn justified_line(
        words: &[&str],
        x0: f32,
        y: f32,
        word_width: f32,
        space: f32,
    ) -> Vec<TextSpan> {
        words
            .iter()
            .enumerate()
            .map(|(i, w)| measured(w, x0 + i as f32 * (word_width + space), y, word_width))
            .collect()
    }

    #[test]
    fn justified_lines_whose_word_spaces_pass_a_cell_gap_are_not_a_table() {
        // Word spaces stretched to two-thirds of the font size — wider than a cell gap —
        // and spread evenly, and the word starts of every line coincide.
        let detector = TableDetector::new();
        let mut spans = Vec::new();
        for i in 0..4 {
            let y = 700.0 - i as f32 * 18.0;
            spans.extend(justified_line(
                &["monetary", "policy", "was", "kept", "tight"],
                72.0,
                y,
                40.0,
                8.0,
            ));
        }
        let (tables, remaining) = detector.detect(spans);
        assert!(
            tables.is_empty(),
            "running text must not become a table: {tables:?}"
        );
        assert_eq!(remaining.len(), 20);
    }

    #[test]
    fn a_sign_in_a_font_of_its_own_starts_no_column() {
        let row = |font: &str| {
            let mut sign = measured("-", 100.0, 500.0, 6.0);
            sign.font_name = font.to_string();
            row_of(vec![sign, measured("0.04", 106.2, 500.0, 24.0)])
        };
        let signed = row("Symbol");
        assert!(goes_on_a_word(&signed.spans[1], &signed));
        assert!(!goes_on_a_word(&signed.spans[0], &signed));
        let scanned = row(&signed.spans[1].font_name);
        assert!(!goes_on_a_word(&scanned.spans[1], &scanned));
    }

    fn row_of(spans: Vec<TextSpan>) -> TableRowData {
        let sources = (0..spans.len()).collect();
        TableRowData {
            y: spans[0].y,
            spans,
            sources,
        }
    }

    #[test]
    fn a_footnote_mark_inside_a_line_is_part_of_it() {
        // A smaller reference mark right after a word, then a word space: measured without
        // the mark, its place would look like a gap twice the font size.
        let mut spans = justified_line(&["will", "likely", "slow"], 72.0, 700.0, 40.0, 5.0);
        let mut mark = make_span_w("12)", 202.0, 702.0, 8.0);
        mark.width = 17.0;
        spans.push(mark);
        spans.extend(justified_line(
            &["but", "policy", "shifts"],
            224.0,
            700.0,
            40.0,
            5.0,
        ));
        assert!(is_running_text_row(&row_of(spans)));
    }

    #[test]
    fn a_margin_letter_beyond_a_line_is_not_part_of_it() {
        let mut spans = justified_line(&["the", "rate", "was", "held"], 72.0, 700.0, 36.0, 6.0);
        let mut tab = make_span_w("T", 300.0, 700.0, 7.0);
        tab.width = 5.0;
        spans.push(tab);
        assert!(is_running_text_row(&row_of(spans)));
    }

    #[test]
    fn a_row_of_cells_is_not_running_text() {
        let row = row_of(vec![
            measured("Gross domestic product", 72.0, 700.0, 130.0),
            measured("2.1 percent", 240.0, 700.0, 64.0),
            measured("rose", 360.0, 700.0, 36.0),
        ]);
        assert!(!is_running_text_row(&row));
    }

    #[test]
    fn a_table_whose_cells_hold_several_words_is_still_a_table() {
        // Word spaces inside the cells, wider gaps between them: the cell gaps stand out.
        let detector = TableDetector::new();
        let mut spans = Vec::new();
        for (i, (a, b, c)) in [
            ("Gross domestic product", "2.1 percent", "rose"),
            ("Consumer price index", "3.2 percent", "fell"),
            ("Policy interest rate", "3.5 percent", "held"),
            ("Household credit growth", "1.0 percent", "slowed"),
        ]
        .iter()
        .enumerate()
        {
            let y = 700.0 - i as f32 * 16.0;
            spans.push(measured(a, 72.0, y, 130.0));
            spans.push(measured(b, 240.0, y, 64.0));
            spans.push(measured(c, 360.0, y, 36.0));
        }
        let (tables, _) = detector.detect(spans);
        assert_eq!(tables.len(), 1, "a real table must survive: {tables:?}");
    }

    #[test]
    fn interleaved_lines_of_two_text_columns_are_not_a_table() {
        // Two columns whose baselines are offset by half a line, each justified and drawn
        // word by word, so rows alternate between the columns. Lines are 180 wide, the
        // gutter 24.
        let detector = TableDetector::new();
        let mut spans = Vec::new();
        for i in 0..10 {
            let left_y = 700.0 - i as f32 * 18.0;
            spans.extend(justified_line(
                &["aa", "bb", "cc", "dd"],
                72.0,
                left_y,
                39.0,
                8.0,
            ));
            spans.extend(justified_line(
                &["ee", "ff", "gg"],
                276.0,
                left_y - 9.0,
                54.0,
                9.0,
            ));
        }
        // A real stretch of misalignment: one line in each column broken by a wide gap.
        spans.push(measured("hh", 72.0, 500.0, 20.0));
        spans.push(measured("ii", 150.0, 500.0, 102.0));
        let total = spans.len();
        let (tables, remaining) = detector.detect(spans);
        assert!(
            tables.is_empty(),
            "two text columns must not become a table: {tables:?}"
        );
        assert_eq!(remaining.len(), total);
    }

    #[test]
    fn a_margin_tab_beside_running_text_does_not_make_it_a_table() {
        // A thumb-index tab set as stacked letters at the margin, between and on the
        // text's lines.
        let detector = TableDetector::new();
        let mut spans = Vec::new();
        for i in 0..6 {
            let y = 700.0 - i as f32 * 18.0;
            spans.extend(justified_line(
                &["the", "rate", "was", "held"],
                72.0,
                y,
                36.0,
                6.0,
            ));
            let mut tab = make_span_w("T", 300.0, y, 7.0);
            tab.width = 5.0;
            spans.push(tab);
            let mut between = make_span_w("A", 300.0, y - 9.0, 7.0);
            between.width = 5.0;
            spans.push(between);
        }
        let (tables, _) = detector.detect(spans);
        assert!(tables.is_empty(), "{tables:?}");
    }

    #[test]
    fn a_table_with_one_spanning_row_keeps_its_columns() {
        // A real three-column table whose title row spans every column: one crossing
        // row is tolerated.
        let detector = TableDetector::new();
        let mut spans = vec![measured(
            "Timescale of photosynthesis stages",
            72.0,
            720.0,
            300.0,
        )];
        for i in 0..5 {
            let y = 700.0 - i as f32 * 14.0;
            spans.push(measured("Stage", 72.0, y, 30.0));
            spans.push(measured("Event", 200.0, y, 30.0));
            spans.push(measured("Site", 320.0, y, 24.0));
        }
        let (tables, _) = detector.detect(spans);
        assert_eq!(tables.len(), 1, "the table must still be found");
        assert!(
            tables[0].columns.len() >= 3,
            "columns: {:?}",
            tables[0].columns
        );
    }

    #[test]
    fn test_two_column_layout_not_detected_as_table() {
        let detector = TableDetector::new();
        // Simulate a 2-column page layout: ~80-char lines in each column,
        // 20 rows. Should NOT be detected as a table.
        let mut spans = Vec::new();
        let line_text = "Lorem ipsum dolor sit amet consectetuer adipiscing elit ut purus elit"; // ~70 chars
        for i in 0..20 {
            let y = 700.0 - (i as f32) * 14.0;
            spans.push(make_span_w(line_text, 70.0, y, 11.0));
            spans.push(make_span_w(line_text, 320.0, y, 11.0));
        }
        let (tables, _remaining) = detector.detect(spans);
        assert!(
            tables.is_empty(),
            "Two-column layout should not be detected as a table, got {} tables",
            tables.len()
        );
    }

    /// Two text columns of a page set side by side: each column's lines run on into
    /// the next row (no closing punctuation, next line starts lowercase or the line
    /// ends in a hyphen). Table cells are independent of the cell below them.
    #[test]
    fn side_by_side_prose_columns_are_not_a_table() {
        let detector = TableDetector::new();
        let left = [
            "the model is first trained on",
            "a large corpus of web text and",
            "then adapted to the target do-",
            "main with a smaller learning",
            "rate, which keeps the general",
            "knowledge it acquired earlier.",
        ];
        let right = [
            "whereas the second approach",
            "starts from scratch and relies",
            "on curated data alone; it is",
            "slower but avoids inheriting",
            "the biases of the larger cor-",
            "pus that the first one uses.",
        ];
        let mut spans = Vec::new();
        for i in 0..6 {
            let y = 700.0 - i as f32 * 14.0;
            spans.push(measured(left[i], 72.0, y, 150.0));
            spans.push(measured(right[i], 320.0, y, 150.0));
        }
        let (tables, remaining) = detector.detect(spans);
        assert!(
            tables.is_empty(),
            "prose columns must not become a table: {tables:?}"
        );
        assert_eq!(remaining.len(), 12);
    }

    const FLOW: [&str; 10] = [
        "the market for coal and coke has changed a great deal over the",
        "past years according to the plant manager who has watched the",
        "former exporting countries turn into importers while the world",
        "market price of coal keeps rising without any pause and with",
        "the substitution of coal by plastics the carbon in them is no",
        "longer burnt but used as a raw material for new products so",
        "that the process ranks higher in the order of priorities than",
        "the incineration of waste plastics as a substitute fuel for",
        "the furnaces which is why a new project now sets out to find",
        "a way of using the chlorine in the same way as the carbon",
    ];
    const ENTRIES: [&str; 8] = [
        "Project organisation",
        "Federal Ministry",
        "Berlin",
        "Project executing agency",
        "Research centre",
        "Reference number",
        "Publisher",
        "Author",
    ];

    /// A column of running text with a sidebar of short entries beside it: the sidebar's
    /// lines fall between the text's, so the text's lines are never on adjacent rows, and
    /// its complete entries must not dilute the count of lines that run on.
    #[test]
    fn a_text_column_beside_a_sidebar_of_short_entries_is_not_a_table() {
        let detector = TableDetector::new();
        let mut spans = Vec::new();
        let mut line = 0;
        for k in 0..14 {
            let y = 700.0 - k as f32 * 12.0;
            // The text breaks for a paragraph every third row; the sidebar goes on.
            if k % 3 != 2 {
                spans.push(measured(FLOW[line], 55.0, y, 340.0));
                line += 1;
            }
            // One long entry sets the sidebar's width; the others fill about half of it.
            let width = if k == 0 { 133.0 } else { 55.0 };
            spans.push(measured(ENTRIES[k % ENTRIES.len()], 410.0, y, width));
        }
        let total = spans.len();
        let (tables, remaining) = detector.detect(spans);
        assert!(
            tables.is_empty(),
            "a text column and a sidebar must not become a table: {tables:?}"
        );
        assert_eq!(remaining.len(), total);
    }

    /// The rows a text column with a sidebar makes, as the detector sees them.
    fn flow_rows(entry_width: impl Fn(usize) -> f32) -> Vec<TableRowData> {
        let mut rows = Vec::new();
        let mut line = 0;
        for k in 0..14 {
            let y = 700.0 - k as f32 * 12.0;
            let mut spans = Vec::new();
            if k % 3 != 2 {
                // Lines wrapped at one measure, a little ragged.
                spans.push(measured(
                    FLOW[line],
                    55.0,
                    y,
                    340.0 - (line % 3) as f32 * 8.0,
                ));
                line += 1;
            }
            spans.push(measured(
                ENTRIES[k % ENTRIES.len()],
                410.0,
                y,
                entry_width(k),
            ));
            rows.push(row_of(spans));
        }
        rows
    }

    #[test]
    fn a_column_of_lines_wrapped_at_one_measure_is_a_text_flow() {
        let rows = flow_rows(|_| 55.0);
        let columns = [55.0, 410.0];
        assert!(TableDetector::column_is_a_text_flow(&rows, &columns, 0));
        // The sidebar's entries are two words and complete: cells.
        assert!(!TableDetector::column_is_a_text_flow(&rows, &columns, 1));
    }

    #[test]
    fn short_lowercase_terms_beside_their_descriptions_are_not_a_text_flow() {
        // Units and their names: every cell starts in lowercase and none ends in
        // punctuation, but a cell is two words at most — a grid, not a flow.
        let terms = [
            ("kg", "kilogram"),
            ("m", "metre"),
            ("s", "second"),
            ("a", "ampere"),
            ("k", "kelvin"),
            ("mol", "mole"),
            ("cd", "candela"),
            ("hz", "hertz"),
            ("pa", "pascal"),
            ("j", "joule"),
        ];
        let rows: Vec<TableRowData> = terms
            .iter()
            .enumerate()
            .map(|(i, (a, b))| {
                let y = 700.0 - i as f32 * 14.0;
                row_of(vec![
                    measured(a, 72.0, y, 20.0),
                    measured(b, 200.0, y, 50.0),
                ])
            })
            .collect();
        let columns = [72.0, 200.0];
        assert!(!TableDetector::column_is_a_text_flow(&rows, &columns, 0));
        assert!(!TableDetector::column_is_a_text_flow(&rows, &columns, 1));
    }

    #[test]
    fn long_cells_that_are_each_complete_are_not_a_text_flow() {
        // A column of full sentences of one length, each closed by its full stop: long
        // cells at one measure, but none is left open.
        let rows: Vec<TableRowData> = (0..10)
            .map(|i| {
                let y = 700.0 - i as f32 * 14.0;
                row_of(vec![
                    measured("Requirement", 72.0, y, 60.0),
                    measured(
                        "The component shall report every failure of its supply line within one second.",
                        200.0,
                        y,
                        340.0,
                    ),
                ])
            })
            .collect();
        assert!(!TableDetector::column_is_a_text_flow(
            &rows,
            &[72.0, 200.0],
            1
        ));
    }

    #[test]
    fn long_open_cells_of_every_length_are_not_a_text_flow() {
        // Phrases of seven words or more with no stop and no common measure: a column of
        // descriptions, not lines wrapped at one width.
        let widths = [
            120.0, 340.0, 200.0, 90.0, 260.0, 150.0, 310.0, 110.0, 230.0, 170.0,
        ];
        let rows: Vec<TableRowData> = widths
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let y = 700.0 - i as f32 * 14.0;
                row_of(vec![
                    measured("Item", 72.0, y, 30.0),
                    measured(
                        "reduced pressure drop across the cooling stage of the unit",
                        200.0,
                        y,
                        *w,
                    ),
                ])
            })
            .collect();
        assert!(!TableDetector::column_is_a_text_flow(
            &rows,
            &[72.0, 200.0],
            1
        ));
    }

    /// Rows of figures in groups of two under a name each: «Revenue:», «Adjusted EPS*:»,
    /// «Reported EPS». Each pair alone is too few rows to be a grid; the names between
    /// them do not end the run of rows. `shift` moves the middle group's figures sideways.
    fn grouped_figures(shift: f32) -> Vec<TableRowData> {
        let mut rows = Vec::new();
        let mut y = 700.0;
        for (group, name) in ["Revenue:", "Adjusted EPS*:", "Reported EPS"]
            .iter()
            .enumerate()
        {
            let shift = if group == 1 { shift } else { 0.0 };
            rows.push(row_of(vec![measured(name, 40.0, y, 60.0)]));
            y -= 14.0;
            for row in ["Q3", "9 Months"] {
                let mut spans = vec![measured(row, 60.0, y, 40.0)];
                for (c, value) in ["$448", "$427", "7%", "5%"].iter().enumerate() {
                    spans.push(measured(value, 140.0 + shift + c as f32 * 60.0, y, 30.0));
                }
                rows.push(row_of(spans));
                y -= 14.0;
            }
        }
        rows
    }

    #[test]
    fn groups_of_figure_rows_under_their_names_are_one_run_of_rows() {
        let runs = TableDetector::new().find_multi_span_runs(&grouped_figures(0.0));
        assert_eq!(runs, vec![(1, 8)]);
    }

    #[test]
    fn a_name_between_rows_of_other_columns_does_not_join_them() {
        // The middle group's figures stand in other columns: three unrelated pairs.
        let runs = TableDetector::new().find_multi_span_runs(&grouped_figures(25.0));
        assert_eq!(runs, vec![(1, 2), (4, 5), (7, 8)]);
    }

    #[test]
    fn only_a_short_line_with_a_word_in_it_is_a_group_name() {
        let figures = |y: f32| {
            row_of(vec![
                measured("Q3", 60.0, y, 40.0),
                measured("$448", 140.0, y, 30.0),
                measured("$427", 200.0, y, 30.0),
            ])
        };
        let label = |text: &str| row_of(vec![measured(text, 40.0, 686.0, 200.0)]);
        let (before, after) = (figures(700.0), figures(672.0));
        assert!(labels_a_group(&label("Revenue:"), &before, &after));
        assert!(labels_a_group(&label("Reported EPS"), &before, &after));
        // A line of running text, a fragment of a formula, a leader of dots.
        for text in [
            "the quarter ended on the last day of the month",
            "n",
            "k = 1",
            ". . . . .",
        ] {
            assert!(!labels_a_group(&label(text), &before, &after), "{text}");
        }
    }

    #[test]
    fn a_name_between_two_rows_of_dotted_leaders_is_not_a_group_name() {
        let leaders = |y: f32| {
            row_of(vec![
                measured("Seeders", 60.0, y, 40.0),
                measured(". . . .", 140.0, y, 30.0),
                measured(". . .", 200.0, y, 30.0),
            ])
        };
        let label = row_of(vec![measured("Harrows", 40.0, 686.0, 50.0)]);
        assert!(!labels_a_group(&label, &leaders(700.0), &leaders(672.0)));
    }

    #[test]
    fn the_names_of_groups_do_not_close_the_channels_between_columns() {
        // Each name stands over the first column and its figures: three rows crossing the
        // edge at 60 would be too many for a table of nine rows, were they counted.
        let rows = grouped_figures(0.0);
        let edges = vec![60.0, 140.0, 200.0, 260.0, 320.0];
        let kept = TableDetector::keep_whitespace_channels(&rows[1..], edges.clone());
        assert_eq!(kept, edges);
        // With the names among the rows the edge at 60 survives; fewer rows would not decide.
        let with_names = TableDetector::keep_whitespace_channels(&rows, edges.clone());
        assert_eq!(with_names, edges);
    }

    #[test]
    fn rows_of_figures_under_group_names_read_as_a_grid() {
        let named = |name: &str| {
            let mut row = vec![name.to_string()];
            row.resize(5, String::new());
            row
        };
        let figures = |a: &str| {
            let mut row = vec![a.to_string()];
            row.extend(["$448", "$427", "7%", "5%"].map(String::from));
            row
        };
        let cells = vec![
            named("Revenue:"),
            figures("Q3"),
            figures("9 Months"),
            named("Reported EPS"),
            figures("Q3"),
            figures("9 Months"),
        ];
        assert!(TableDetector::reads_as_grid(&cells));
        // Two names in three rows are no group names but a column of entries with few cells.
        let list = vec![named("Revenue:"), named("Expenses"), figures("Q3")];
        assert!(!TableDetector::reads_as_grid(&list));
    }

    #[test]
    fn a_two_line_label_header_over_two_rows_keeps_its_channels() {
        // Labels centred over their columns cross the channel at 300 on both header lines;
        // two rows of cells under them keep it.
        let row = |y: f32, a: &str, wa: f32, b: &str, c: &str| {
            row_of(vec![
                measured(a, 154.0, y, wa),
                measured(b, 273.0, y, 89.0),
                measured(c, 392.0, y, 63.0),
            ])
        };
        let mut rows = vec![
            row(
                220.0,
                "In the case of an eligible",
                104.0,
                "The earned income",
                "The phaseout",
            ),
            row(230.0, "individual with:", 92.0, "amount is:", "amount is:"),
        ];
        for (k, (a, b, c)) in [
            ("1 qualifying child", "$6,330", "$11,610"),
            ("2 qualifying children", "$8,890", "$11,610"),
        ]
        .iter()
        .enumerate()
        {
            let y = 252.0 + k as f32 * 12.0;
            rows.push(row_of(vec![
                measured(a, 154.0, y, 80.0),
                measured(b, 302.0, y, 30.0),
                measured(c, 392.0, y, 35.0),
            ]));
        }
        let kept = TableDetector::keep_whitespace_channels(&rows, vec![155.0, 300.0, 395.0]);
        assert_eq!(kept, vec![155.0, 300.0, 395.0]);
    }

    #[test]
    fn two_lines_of_text_over_two_rows_do_not_pass_for_a_header() {
        // The same count of rows, but what crosses the channel is a sentence running on.
        let rows = vec![
            row_of(vec![
                measured(
                    "amendments to directly ameliorate adverse spoil",
                    154.0,
                    220.0,
                    300.0,
                ),
                measured("attributes", 460.0, 220.0, 40.0),
            ]),
            row_of(vec![
                measured(
                    "attributes of the soil and sedbrook et al",
                    154.0,
                    232.0,
                    300.0,
                ),
                measured("later", 460.0, 232.0, 30.0),
            ]),
            row_of(vec![
                measured("one", 154.0, 244.0, 20.0),
                measured("two", 300.0, 244.0, 20.0),
            ]),
            row_of(vec![
                measured("three", 154.0, 256.0, 20.0),
                measured("four", 300.0, 256.0, 20.0),
            ]),
        ];
        let kept = TableDetector::keep_whitespace_channels(&rows, vec![155.0, 300.0]);
        assert!(!kept.contains(&300.0), "{kept:?}");
    }

    /// Three lines of cells under the tail of a paragraph and a caption: the region a page's
    /// columns reach back over the text above the table.
    fn rows_under_a_paragraph_tail() -> Vec<TableRowData> {
        let sentence = |text: &str, y: f32| row_of(vec![measured(text, 37.0, y, 220.0)]);
        let cells = |a: &str, b: &str, c: &str, y: f32| {
            row_of(vec![
                measured(a, 40.0, y, 40.0),
                measured(b, 150.0, y, 40.0),
                measured(c, 260.0, y, 40.0),
            ])
        };
        vec![
            sentence("to administration of an anticonvulsant but other", 526.0),
            sentence(
                "Table 4 Duration of fits and number of infants given",
                561.0,
            ),
            cells("Duration", "Phenytoin", "Calcium", 576.0),
            cells("<12", "15", "3", 588.0),
            cells("12-24", "20", "7", 600.0),
        ]
    }

    #[test]
    fn lines_of_text_at_the_top_of_a_region_are_not_its_rows() {
        let rows = rows_under_a_paragraph_tail();
        assert_eq!(without_running_text_head(&rows, 3), 2);
    }

    #[test]
    fn lines_of_text_at_the_bottom_of_a_region_stay_in_it() {
        let mut rows = rows_under_a_paragraph_tail();
        rows.drain(0..2);
        rows.push(row_of(vec![measured(
            "Values are numbers of infants given each drug",
            37.0,
            612.0,
            220.0,
        )]));
        assert_eq!(without_running_text_head(&rows, 3), 0);
    }

    #[test]
    fn the_short_last_line_of_a_paragraph_goes_with_the_line_above_it() {
        let mut rows = rows_under_a_paragraph_tail();
        let head = without_running_text_head(&rows, 3);
        let above = &rows[head - 1];
        let (x, y) = (above.spans[0].x, above.y);
        let step = y - rows[head].y;
        let line = |y: f32| row_of(vec![measured("each.", x, y, 20.0)]);

        rows.insert(head, line(y - step * 0.4));
        assert_eq!(without_running_text_head(&rows, 3), head + 1);

        // As near to the table as to the text it may be the table's.
        rows[head] = line(y - step * 0.5);
        assert_eq!(without_running_text_head(&rows, 3), head);
    }

    #[test]
    fn a_line_of_text_between_rows_of_cells_stays_in_the_region() {
        let mut rows = rows_under_a_paragraph_tail();
        rows.drain(0..2);
        rows.insert(
            1,
            row_of(vec![measured(
                "Values are numbers of infants given each drug",
                37.0,
                582.0,
                220.0,
            )]),
        );
        assert_eq!(without_running_text_head(&rows, 3), 0);
    }

    #[test]
    fn the_text_above_a_table_is_set_aside_with_the_table_left_as_it_was() {
        let detector = TableDetector::new();
        let rows = rows_under_a_paragraph_tail();
        let columns = vec![40.0, 150.0, 260.0];
        let (kept, kept_columns) = detector.set_aside_text_head(rows, columns);
        assert_eq!(kept.len(), 3);
        assert_eq!(kept_columns, vec![40.0, 150.0, 260.0]);
    }

    #[test]
    fn a_row_of_labels_over_the_columns_is_the_tables_header_not_text_above_it() {
        // Labels set as close as words, a few words each — a line of text by its spacing, a
        // header by standing over the columns the rows below it begin at.
        let detector = TableDetector::new();
        let mut rows = vec![row_of(vec![
            measured("Terrace Interval", 40.0, 540.0, 100.0),
            measured("Underground Outlets", 150.0, 540.0, 100.0),
            measured("Waterways with percent grade of:", 260.0, 540.0, 100.0),
        ])];
        rows.extend(rows_under_a_paragraph_tail().split_off(2));
        let columns = vec![40.0, 150.0, 260.0];
        let (kept, _) = detector.set_aside_text_head(rows, columns);
        assert_eq!(kept.len(), 4);
    }

    #[test]
    fn a_region_is_not_trimmed_below_the_rows_a_table_needs() {
        // Three rows of which the first two read as text: trimming would leave one row, so
        // the region is left to the checks that follow.
        let rows = rows_under_a_paragraph_tail()[..3].to_vec();
        assert_eq!(without_running_text_head(&rows, 3), 0);
    }

    #[test]
    fn leaders_of_dots_over_two_rows_do_not_pass_for_a_header() {
        // An index: an entry, then a leader of dots across the channel, then more.
        let rows = vec![
            row_of(vec![
                measured("Seeders", 154.0, 220.0, 60.0),
                measured(". . . .", 220.0, 220.0, 120.0),
                measured("12", 400.0, 220.0, 10.0),
            ]),
            row_of(vec![
                measured("Harrows", 154.0, 232.0, 60.0),
                measured(". . . .", 220.0, 232.0, 120.0),
                measured("14", 400.0, 232.0, 10.0),
            ]),
            row_of(vec![
                measured("Ploughs", 154.0, 244.0, 50.0),
                measured("16", 400.0, 244.0, 10.0),
            ]),
            row_of(vec![
                measured("Rollers", 154.0, 256.0, 50.0),
                measured("18", 400.0, 256.0, 10.0),
            ]),
        ];
        let kept = TableDetector::keep_whitespace_channels(&rows, vec![155.0, 300.0, 400.0]);
        assert!(!kept.contains(&300.0), "{kept:?}");
    }

    /// A table of contents lines entries up against page numbers, but it is a list of
    /// references in reading order, not a grid: its page column never goes down.
    #[test]
    fn table_of_contents_is_not_a_table() {
        let detector = TableDetector::new();
        let entries = [
            ("Executive Summary", "4"),
            ("Legal Framework", "6"),
            ("Election Administration", "11"),
            ("Campaign", ""),
            ("Media Freedom", "25"),
            ("Recommendations", "39"),
        ];
        let mut spans = Vec::new();
        for (i, (title, page)) in entries.iter().enumerate() {
            let y = 700.0 - i as f32 * 14.0;
            spans.push(measured(title, 72.0, y, 120.0));
            if !page.is_empty() {
                spans.push(measured(page, 400.0, y, 10.0));
            }
        }
        let (tables, _) = detector.detect(spans);
        assert!(
            tables.is_empty(),
            "a table of contents is not a table: {tables:?}"
        );
    }

    /// A small table on a page of single-column text: its column edges recur on only a
    /// handful of the page's rows, too few to count as page-wide columns, but within
    /// its own rows they are on every one.
    #[test]
    fn a_small_table_among_body_text_is_found() {
        let detector = TableDetector::new();
        let mut spans = Vec::new();
        let mut y = 760.0;
        for i in 0..14 {
            spans.push(measured(
                &format!("Body line {i} of the procedure that runs across the page"),
                72.0,
                y,
                400.0,
            ));
            y -= 14.0;
        }
        for row in [
            ["Tube", "Water", "Glucose", "Yeast"],
            ["1", "8 ml", "6 ml", "0 ml"],
            ["2", "12 ml", "0 ml", "2 ml"],
            ["3", "6 ml", "6 ml", "2 ml"],
            ["4", "2 ml", "6 ml", "6 ml"],
        ] {
            for (j, cell) in row.iter().enumerate() {
                spans.push(measured(cell, 72.0 + j as f32 * 110.0, y, 30.0));
            }
            y -= 14.0;
        }
        for i in 0..6 {
            spans.push(measured(
                &format!("More body text {i} after the table"),
                72.0,
                y,
                400.0,
            ));
            y -= 14.0;
        }
        let (tables, _) = detector.detect(spans);
        assert_eq!(tables.len(), 1, "{tables:?}");
        assert_eq!(tables[0].columns.len(), 4);
        assert_eq!(tables[0].rows.len(), 5);
    }

    /// A header set over two lines whose group labels span several columns crosses
    /// the column channels — on its own rows only; the body below keeps them clear.
    /// Coordinates are a real page's: the header's subscripts (`r` with `t` below it)
    /// each make a row of their own, so more than one row crosses each channel.
    #[test]
    fn a_multi_line_spanning_header_keeps_the_body_columns() {
        let detector = TableDetector::new();
        let sized = |text: &str, x: f32, y: f32, width: f32, size: f32| TextSpan {
            width,
            width_measured: true,
            ink_width: None,
            ..make_span_w(text, x, y, size)
        };
        let mut spans = vec![
            sized("Observed returns on the firm's ", 112.6, 649.2, 140.3, 9.0),
            sized(
                "Observed returns on a potential new investment ",
                277.8,
                649.2,
                221.1,
                9.0,
            ),
            sized("Time ", 58.0, 644.0, 24.8, 9.0),
            sized("t ", 82.9, 644.0, 6.0, 9.0),
            sized("p ", 225.2, 643.1, 6.8, 7.2),
            sized("j ", 419.3, 643.1, 3.9, 7.2),
            sized("portfolio over time ", 133.0, 638.8, 85.7, 9.0),
            sized("r", 218.7, 638.8, 3.6, 9.0),
            sized("for the firm's ", 352.9, 638.8, 59.9, 9.0),
            sized("r", 412.8, 638.8, 3.6, 9.0),
            sized("t", 222.3, 637.6, 2.9, 7.2),
            sized("t", 416.4, 637.6, 2.9, 7.2),
        ];
        for (i, (year, a, b)) in [
            ("2012 ", "10% ", "7% "),
            ("2013 ", "6% ", "8% "),
            ("2014 ", "7% ", "5% "),
            ("2015 ", "3% ", "2% "),
            ("2016 ", "5% ", "3% "),
        ]
        .iter()
        .enumerate()
        {
            let y = 620.8 - i as f32 * 18.0;
            spans.push(sized(year, 58.0, y, 21.7, 9.0));
            spans.push(sized(a, 175.2, y, 15.1, 9.0));
            spans.push(sized(b, 380.8, y, 15.0, 9.0));
        }
        let (tables, _) = detector.detect(spans);
        assert_eq!(tables.len(), 1, "{tables:?}");
        assert_eq!(tables[0].columns.len(), 3, "{:?}", tables[0].columns);
    }

    /// Two columns of references side by side also come as a run of two-span rows, and
    /// their entries close with a period, so they do not read as running text — but
    /// their cells are far longer than a grid's.
    #[test]
    fn side_by_side_reference_entries_are_not_a_table() {
        let detector = TableDetector::new();
        let mut spans = Vec::new();
        for i in 0..14 {
            spans.push(measured(
                &format!("Body line {i} of the discussion that runs across the page"),
                72.0,
                760.0 - i as f32 * 14.0,
                440.0,
            ));
        }
        let left = [
            "Jack Rae, Sebastian Borgeaud, Trevor Cai.",
            "Millican Jordan Hoffmann and Francis Song.",
            "Scaling language models: methods and analysis.",
            "Alec Radford, Jeffrey Wu, Rewon Child et al.",
        ];
        let right = [
            "Nazneen Rajani, Kashif Rasul, Younes Belkada.",
            "Shengyi Huang, Leandro von Werra et al.",
            "Zephyr: direct distillation of alignment.",
            "Hugo Touvron, Louis Martin, Kevin Stone et al.",
        ];
        for i in 0..4 {
            let y = 550.0 - i as f32 * 14.0;
            spans.push(measured(left[i], 72.0, y, 210.0));
            spans.push(measured(right[i], 300.0, y, 210.0));
        }
        let (tables, _) = detector.detect(spans);
        assert!(tables.is_empty(), "{tables:?}");
    }

    /// A table whose last two columns hold wrapped sentences: line by line they look like two
    /// columns of running text side by side, but every row begins a cell in each column on
    /// one line, so it is one grid — and each row is one table row, not one per line.
    #[test]
    fn a_table_of_wrapped_cells_is_one_grid_of_whole_rows() {
        let detector = TableDetector::new();
        let header = ["Stage", "Function", "Explanation", "Benefit"];
        let xs = [72.0, 160.0, 250.0, 460.0];
        let mut spans: Vec<TextSpan> = header
            .iter()
            .zip(xs)
            .map(|(text, x)| measured(text, x, 700.0, 50.0))
            .collect();
        let body: [(&str, &str, &[&str], &[&str]); 4] = [
            (
                "1. Create",
                "Projects",
                &[
                    "Select a document type to run the",
                    "whole project setup at once.",
                ],
                &[
                    "The person in charge proceeds from",
                    "creation to deployment quickly.",
                ],
            ),
            (
                "2. Label",
                "Storage",
                &[
                    "Upload raw data, browse it in a viewer",
                    "and search it by image metadata and",
                    "tags set on the image data.",
                ],
                &["Raw data for the pack is managed", "in one place."],
            ),
            (
                "3. Train",
                "Models",
                &[
                    "Compare the basic models chosen for",
                    "each document and train them.",
                ],
                &[
                    "Customers build and upgrade their",
                    "own models suited to their needs",
                    "without outside help.",
                ],
            ),
            (
                "4. Watch",
                "Monitoring",
                &[
                    "Deployed pipelines are watched and",
                    "issues reported to the customer.",
                ],
                &["Issues are found and answered early", "for each project."],
            ),
        ];
        let mut y = 678.0;
        for (stage, function, explanation, benefit) in body {
            spans.push(measured(stage, xs[0], y, 50.0));
            spans.push(measured(function, xs[1], y, 60.0));
            for (k, line) in explanation.iter().enumerate() {
                spans.push(measured(line, xs[2], y - k as f32 * 14.0, 190.0));
            }
            for (k, line) in benefit.iter().enumerate() {
                spans.push(measured(line, xs[3], y - k as f32 * 14.0, 190.0));
            }
            let lines = explanation.len().max(benefit.len());
            y -= (lines - 1) as f32 * 14.0 + 24.0;
        }
        let total = spans.len();
        let (tables, remaining) = detector.detect(spans);
        assert_eq!(tables.len(), 1, "{tables:?}");
        assert!(remaining.is_empty(), "{remaining:?}");
        let table = detector.to_table_model(&tables[0]);
        assert_eq!(table.rows.len(), 5, "{table:?}");
        assert_eq!(table.rows[0].cells.len(), 4);
        assert_eq!(
            table.rows[2].cells[2].plain_text(),
            "Upload raw data, browse it in a viewer and search it by image metadata and tags set on the image data."
        );
        assert_eq!(
            table.rows[3].cells[3].plain_text(),
            "Customers build and upgrade their own models suited to their needs without outside help."
        );
        assert_eq!(
            tables[0]
                .rows
                .iter()
                .map(|r| r.sources.len())
                .sum::<usize>(),
            total
        );
    }

    /// Two columns of references, an entry's lines and a space before the next: entries start
    /// beside one another as a table's cells do, and their first line stands apart like a
    /// header row — but it is no row of labels, and the two flows are not joined into one
    /// grid.
    #[test]
    fn spaced_reference_columns_are_not_a_table_of_wrapped_cells() {
        let detector = TableDetector::new();
        let mut spans = Vec::new();
        let mut y = 700.0;
        for i in 0..9 {
            spans.push(measured(
                &format!("[{i}] Author A, Author B (2020) A study of the matter"),
                72.0,
                y,
                210.0,
            ));
            // The first entries are one line each; the left ones after them run to two lines,
            // some to three.
            if i > 0 {
                spans.push(measured(
                    "in question. Journal of Things 12: 3-4.",
                    72.0,
                    y - 12.0,
                    170.0,
                ));
            }
            if i == 2 || i == 6 {
                spans.push(measured("Second edition.", 72.0, y - 24.0, 80.0));
            }
            spans.push(measured(
                &format!("[{}] Author C (2021) Another look, Proc. 7.", i + 9),
                300.0,
                y,
                210.0,
            ));
            if i % 3 == 1 {
                spans.push(measured(
                    "and the same question again, pp. 1-9.",
                    300.0,
                    y - 12.0,
                    170.0,
                ));
            }
            y -= 40.0;
        }
        let rows = group_into_rows(&spans, 0.4);
        let columns = detector.detect_columns(&rows);
        assert_eq!(columns.len(), 2, "{columns:?}");
        assert_eq!(wrapped_row_starts(&rows, &columns), None);
    }

    /// Figures set flush right: `2454` starts left of `958`, so no left edge is shared, and
    /// the wider figures run across any edge the narrower ones give. Their right edges are the
    /// column; its boundary is where the names end, so the header over the figures, starting
    /// left of them, heads that column too.
    #[test]
    fn a_column_of_figures_set_flush_right_is_a_column() {
        let detector = TableDetector::new();
        let mut spans = vec![
            measured("Port", 77.0, 700.0, 28.0),
            measured("Foreign", 178.0, 700.0, 36.0),
            measured("Domestic", 236.0, 700.0, 45.0),
        ];
        let rows = [
            ("MANILA", 40.0, "2454", "6,125"),
            ("CEBU", 27.0, "1138", "79,500"),
            ("BATANGAS", 54.0, "958", "13,196"),
            ("CAGAYAN DE ORO", 87.0, "137", "3,159"),
            ("ZAMBOANGA", 65.0, "40", "41,27"),
            ("LUCENA", 39.0, "74", "4,428"),
        ];
        for (i, (name, name_width, foreign, domestic)) in rows.into_iter().enumerate() {
            let y = 685.0 - i as f32 * 15.0;
            spans.push(measured(name, 77.0, y, name_width));
            let fw = foreign.len() as f32 * 6.2;
            spans.push(measured(foreign, 228.0 - fw, y, fw));
            let dw = domestic.len() as f32 * 5.5;
            spans.push(measured(domestic, 300.0 - dw, y, dw));
        }
        let (tables, _) = detector.detect(spans);
        assert_eq!(tables.len(), 1, "{tables:?}");
        let table = detector.to_table_model(&tables[0]);
        assert_eq!(table.rows[0].cells.len(), 3, "{:?}", tables[0].columns);
        let header: Vec<String> = table.rows[0].cells.iter().map(|c| c.plain_text()).collect();
        assert_eq!(header, ["Port", "Foreign", "Domestic"]);
        let first: Vec<String> = table.rows[1].cells.iter().map(|c| c.plain_text()).collect();
        assert_eq!(first, ["MANILA", "2454", "6,125"]);
    }

    /// A column whose cells all start just short of its boundary, inside a font size of it,
    /// is that column: its text is where those cells are put, not where they start. Taken by
    /// where they start, the figures would be the text of the column before, and the header
    /// over them would follow them there.
    #[test]
    fn cells_put_in_their_column_by_the_boundary_nudge_are_its_text() {
        let detector = TableDetector::new();
        let row = |y: f32, cells: [(&str, f32, f32); 3]| TableRowData {
            y,
            spans: cells
                .iter()
                .map(|&(text, x, width)| measured(text, x, y, width))
                .collect(),
            sources: Vec::new(),
        };
        // Column 1 starts at 130; its header and figures start 11 points short of it, and
        // most of each lies past it.
        let detected = DetectedTable {
            top_y: 700.0,
            bottom_y: 670.0,
            left_x: 72.0,
            right_x: 260.0,
            columns: vec![72.0, 130.0, 200.0],
            rows: vec![
                row(
                    700.0,
                    [
                        ("Langue", 72.0, 34.0),
                        ("Degrees", 118.5, 40.0),
                        ("Sum", 200.0, 20.0),
                    ],
                ),
                row(
                    685.0,
                    [
                        ("Anglais", 72.0, 36.0),
                        ("12.75", 119.0, 28.0),
                        ("3.39", 200.0, 22.0),
                    ],
                ),
                row(
                    670.0,
                    [
                        ("Allemand", 72.0, 44.0),
                        ("10.50", 119.0, 28.0),
                        ("2.77", 200.0, 22.0),
                    ],
                ),
            ],
            confidence: 1.0,
        };
        let table = detector.to_table_model(&detected);
        let cells = |r: usize| -> Vec<String> {
            table.rows[r].cells.iter().map(|c| c.plain_text()).collect()
        };
        assert_eq!(cells(0), ["Langue", "Degrees", "Sum"]);
        assert_eq!(cells(1), ["Anglais", "12.75", "3.39"]);
        assert_eq!(cells(2), ["Allemand", "10.50", "2.77"]);
    }

    /// One-line rows set in groups with a space between them fill every column on every
    /// line: the groups are spacing, not rows of wrapped cells, so no lines are joined.
    #[test]
    fn grouped_one_line_rows_are_not_joined() {
        let detector = TableDetector::new();
        let mut spans = vec![
            measured("Region", 72.0, 700.0, 40.0),
            measured("Sales", 200.0, 700.0, 30.0),
            measured("Units", 320.0, 700.0, 30.0),
        ];
        let mut y = 680.0;
        for group in 0..3 {
            for row in 0..3 {
                spans.push(measured(&format!("Area {group}{row}"), 72.0, y, 40.0));
                spans.push(measured(
                    &format!("{}", 100 + group * 10 + row),
                    200.0,
                    y,
                    18.0,
                ));
                spans.push(measured(&format!("{}", 7 + row), 320.0, y, 6.0));
                y -= 14.0;
            }
            y -= 10.0;
        }
        let (tables, _) = detector.detect(spans);
        assert_eq!(tables.len(), 1, "{tables:?}");
        assert_eq!(tables[0].rows.len(), 10);
    }

    /// A count column that happens to be sorted is still data when it descends.
    #[test]
    fn a_ranked_count_table_stays_a_table() {
        let detector = TableDetector::new();
        let rows = [
            ("Alpha", "17,266"),
            ("Beta", "9,835"),
            ("Gamma", "711"),
            ("Delta", "46"),
        ];
        let mut spans = Vec::new();
        for (i, (name, count)) in rows.iter().enumerate() {
            let y = 700.0 - i as f32 * 14.0;
            spans.push(measured(name, 72.0, y, 40.0));
            spans.push(measured(count, 300.0, y, 30.0));
        }
        let (tables, _) = detector.detect(spans);
        assert_eq!(tables.len(), 1);
    }

    #[test]
    fn test_real_two_column_table_still_detected() {
        let detector = TableDetector::new();
        // Real 2-col table: short cell content, balanced occupancy
        let spans = vec![
            make_span_w("Name", 50.0, 100.0, 11.0),
            make_span_w("Age", 200.0, 100.0, 11.0),
            make_span_w("Alice", 50.0, 85.0, 11.0),
            make_span_w("30", 200.0, 85.0, 11.0),
            make_span_w("Bob", 50.0, 70.0, 11.0),
            make_span_w("25", 200.0, 70.0, 11.0),
            make_span_w("Carol", 50.0, 55.0, 11.0),
            make_span_w("40", 200.0, 55.0, 11.0),
        ];
        let (tables, _remaining) = detector.detect(spans);
        assert_eq!(tables.len(), 1, "Real 2-col table should still be detected");
    }

    #[test]
    fn test_sparse_misdetection_rejected() {
        let detector = TableDetector::new();
        // 10 rows with col_0 fully occupied, col_1 occupied only twice.
        // Should be rejected as sparse misdetection.
        let mut spans = Vec::new();
        for i in 0..10 {
            let y = 200.0 - (i as f32) * 14.0;
            spans.push(make_span_w("Some text content", 50.0, y, 11.0));
            if i == 2 || i == 7 {
                spans.push(make_span_w("note", 200.0, y, 11.0));
            }
        }
        let (tables, _remaining) = detector.detect(spans);
        assert!(
            tables.is_empty(),
            "Sparse 2-col misdetection should be rejected, got {} tables",
            tables.len()
        );
    }

    #[test]
    fn test_is_list_marker() {
        // Numbered markers
        assert!(is_list_marker("1."));
        assert!(is_list_marker("12."));
        assert!(is_list_marker("1)"));
        assert!(is_list_marker("1 .")); // with space
        assert!(is_list_marker("3")); // bare number

        // Bullet markers
        assert!(is_list_marker("-"));
        assert!(is_list_marker("•"));
        assert!(is_list_marker("*"));
        assert!(is_list_marker("–"));

        // Letter markers
        assert!(is_list_marker("a."));
        assert!(is_list_marker("B)"));

        // Not markers
        assert!(!is_list_marker("Name"));
        assert!(!is_list_marker("Hello World"));
        assert!(!is_list_marker("Alice"));
        assert!(!is_list_marker(""));
    }
}
