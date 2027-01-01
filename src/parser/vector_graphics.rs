//! Vector graphics (line/rectangle) extraction from PDF content streams.
//!
//! Foundation for lattice-mode table detection (explicit ruling lines and cell
//! borders), complementing `table_detector`'s text-alignment-based stream mode.
//! Pure and backend-agnostic: takes the same [`ContentOp`] sequence the layout
//! analyzer already decodes, and returns straight line segments in device space
//! with no PDF-library-specific types crossing the boundary.
//!
//! Scope: this module only extracts geometry. Clustering lines into a table grid
//! (row/column boundaries, cell intersections) is a separate, later stage.

use super::backend::{get_number_from_value, ContentOp, PageBox, PdfValue};
use super::clip::{Bounds, ClipTracker};
use super::layout::{apply_cm, apply_ctm};

/// A straight line segment in device space, as painted by a content stream.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphicsLine {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// Drawn as a line: stroked with a pen no wider than a rule, or the outline of a filled
    /// shape thin enough to be one. `false` for the outline of a filled area — a chart bar,
    /// a shaded band — or a stroke as wide as a bar, which can complete a ruled grid but is
    /// no ruling of its own.
    pub ruled: bool,
}

/// How thick a filled shape, or a stroke's pen, may be and still be a rule. Generators that
/// draw table rules as filled rectangles (word processors, LaTeX) make them a point or two
/// thick.
const MAX_FILLED_RULE_THICKNESS: f32 = 3.0;

/// Reads every straight line segment painted by a content stream, one operator at a time, in device-space
/// coordinates, each marked [`GraphicsLine::ruled`] when it is drawn as a line — a
/// stroked path whose pen is no wider than [`MAX_FILLED_RULE_THICKNESS`] on the page (a
/// wider stroke is a bar drawn with a pen: a chart's bars set in a table's cells), or the
/// outline of a filled shape thin enough to be a rule.
///
/// The outline of a filled area is still returned: row shading and a frame painted as
/// one filled ring complete a table's grid. But it is no rule of its own — the bars of a
/// bar chart are filled areas, and a grid made only of their outlines turned the chart's
/// value labels into a table. A path filled *and* stroked (`B b`) has its outline drawn.
///
/// Only path-painting operators (`S s f F f* B B* b b*`) produce visible marks —
/// a path built but never painted (or terminated with `n`, the paint-nothing
/// operator used for clip-only paths) emits nothing, matching PDF semantics.
/// Curve segments (`c v y`) are not straight lines: the current point advances
/// to the curve's end so subsequent segments stay correctly anchored, but the
/// curve itself is not approximated as a line.
///
/// Lines are placed on the page as shown: `base` takes user space to it (the page's turn, see
/// `page_turn`) and `visible` is the page's box as shown.
///
/// Only what the page shows counts: a line outside `visible` or the
/// clipping path in force when it is painted — a printer's crop mark in the slug area, the
/// frame of a larger page placed onto a smaller one — is dropped. So is the outline of a filled
/// area inside another of the same colour ([`unseen_fills`]): its edges lie on paint of its own
/// colour and show nothing.
pub(crate) struct LineReader {
    lines: Vec<GraphicsLine>,
    /// Filled areas (not rules) as painted: where, in what colour, and which of `lines` they gave.
    areas: Vec<FilledArea>,
    /// The fill colour in force, as its operands; `None` when it is not a plain colour (a
    /// pattern) or not known. Saved and restored with the graphics state.
    fill: Option<Vec<i32>>,
    fill_stack: Vec<Option<Vec<i32>>>,
    clip: ClipTracker,
    ctm: [f32; 6],
    ctm_stack: Vec<[f32; 6]>,
    /// The line width in force (`w`, user space; 1.0 by default), saved and restored with the
    /// graphics state. A stroke wider than a rule is a bar drawn with a pen, not a rule.
    line_width: f32,
    width_stack: Vec<f32>,
    /// Path construction state. Not part of the graphics state stack (q/Q do
    /// not save/restore it) — points are transformed through `ctm` as they are
    /// appended, per PDF semantics (path construction uses user space at the
    /// time each operator executes).
    current: Option<(f32, f32)>,
    subpath_start: Option<(f32, f32)>,
    /// Segments of the path under construction, one entry per subpath: a fill keeps or
    /// drops each subpath by its own extent.
    pending: Vec<Vec<GraphicsLine>>,
}

fn shows(clip: &ClipTracker, line: &GraphicsLine) -> bool {
    clip.admits(&Bounds::around([(line.x0, line.y0), (line.x1, line.y1)]).expect("two points"))
}

impl LineReader {
    pub(crate) fn new(visible: PageBox, base: [f32; 6]) -> Self {
        LineReader {
            lines: Vec::new(),
            areas: Vec::new(),
            fill: Some(vec![0]),
            fill_stack: Vec::new(),
            clip: ClipTracker::new(visible),
            ctm: base,
            ctm_stack: Vec::new(),
            line_width: 1.0,
            width_stack: Vec::new(),
            current: None,
            subpath_start: None,
            pending: Vec::new(),
        }
    }

    pub(crate) fn read(&mut self, op: &ContentOp) {
        match &*op.operator {
            "q" => {
                self.ctm_stack.push(self.ctm);
                self.fill_stack.push(self.fill.clone());
                self.width_stack.push(self.line_width);
            }
            "Q" => {
                if let Some(saved) = self.ctm_stack.pop() {
                    self.ctm = saved;
                }
                if let Some(saved) = self.fill_stack.pop() {
                    self.fill = saved;
                }
                if let Some(saved) = self.width_stack.pop() {
                    self.line_width = saved;
                }
            }
            "w" if !op.operands.is_empty() => self.line_width = num(&op.operands[0]).abs(),
            "g" | "rg" | "k" | "sc" | "scn" => self.fill = colour_of(&op.operands),
            "cs" => self.fill = None,
            "cm" if op.operands.len() >= 6 => {
                let cm = [
                    num(&op.operands[0]),
                    num(&op.operands[1]),
                    num(&op.operands[2]),
                    num(&op.operands[3]),
                    num(&op.operands[4]),
                    num(&op.operands[5]),
                ];
                self.ctm = apply_cm(&self.ctm, &cm);
            }
            "m" if op.operands.len() >= 2 => {
                let p = apply_ctm(&self.ctm, num(&op.operands[0]), num(&op.operands[1]));
                self.current = Some(p);
                self.subpath_start = Some(p);
                self.pending.push(Vec::new());
            }
            "l" if op.operands.len() >= 2 => {
                let p = apply_ctm(&self.ctm, num(&op.operands[0]), num(&op.operands[1]));
                if let Some((x0, y0)) = self.current {
                    if self.pending.is_empty() {
                        self.pending.push(Vec::new());
                    }
                    if let Some(subpath) = self.pending.last_mut() {
                        subpath.push(GraphicsLine {
                            x0,
                            y0,
                            x1: p.0,
                            y1: p.1,
                            ruled: true,
                        });
                    }
                }
                self.current = Some(p);
            }
            "c" if op.operands.len() >= 6 => {
                let end = apply_ctm(&self.ctm, num(&op.operands[4]), num(&op.operands[5]));
                self.current = Some(end);
            }
            "v" if op.operands.len() >= 4 => {
                let end = apply_ctm(&self.ctm, num(&op.operands[2]), num(&op.operands[3]));
                self.current = Some(end);
            }
            "y" if op.operands.len() >= 4 => {
                let end = apply_ctm(&self.ctm, num(&op.operands[2]), num(&op.operands[3]));
                self.current = Some(end);
            }
            "h" => {
                if let (Some((x0, y0)), Some((x1, y1))) = (self.current, self.subpath_start) {
                    if (x0, y0) != (x1, y1) {
                        if let Some(subpath) = self.pending.last_mut() {
                            subpath.push(GraphicsLine {
                                x0,
                                y0,
                                x1,
                                y1,
                                ruled: true,
                            });
                        }
                    }
                    self.current = self.subpath_start;
                }
            }
            "re" if op.operands.len() >= 4 => {
                let x = num(&op.operands[0]);
                let y = num(&op.operands[1]);
                let w = num(&op.operands[2]);
                let h = num(&op.operands[3]);
                let p0 = apply_ctm(&self.ctm, x, y);
                let p1 = apply_ctm(&self.ctm, x + w, y);
                let p2 = apply_ctm(&self.ctm, x + w, y + h);
                let p3 = apply_ctm(&self.ctm, x, y + h);
                self.pending
                    .push(vec![seg(p0, p1), seg(p1, p2), seg(p2, p3), seg(p3, p0)]);
                self.current = Some(p0);
                self.subpath_start = Some(p0);
            }
            "S" | "s" | "B" | "B*" | "b" | "b*" => {
                // The pen's width on the page: the line width scaled by the CTM.
                let ruled = self.line_width
                    * (self.ctm[0] * self.ctm[3] - self.ctm[1] * self.ctm[2])
                        .abs()
                        .sqrt()
                    <= MAX_FILLED_RULE_THICKNESS;
                self.lines.extend(
                    self.pending
                        .drain(..)
                        .flatten()
                        .filter(|line| shows(&self.clip, line))
                        .map(|line| GraphicsLine { ruled, ..line }),
                );
                self.current = None;
                self.subpath_start = None;
            }
            "f" | "F" | "f*" => {
                for subpath in self.pending.drain(..) {
                    let ruled = is_rule_thin(&subpath);
                    let bounds =
                        Bounds::around(subpath.iter().flat_map(|l| [(l.x0, l.y0), (l.x1, l.y1)]));
                    let start = self.lines.len();
                    self.lines.extend(
                        subpath
                            .into_iter()
                            .filter(|line| shows(&self.clip, line))
                            .map(|line| GraphicsLine { ruled, ..line }),
                    );
                    if let (false, Some(bounds)) = (ruled, bounds) {
                        self.areas.push(FilledArea {
                            bounds,
                            colour: self.fill.clone(),
                            lines: start..self.lines.len(),
                            on_its_color: false,
                        });
                    }
                }
                self.current = None;
                self.subpath_start = None;
            }
            "n" => {
                // Clip-only (or abandoned) path — no marks painted.
                self.pending.clear();
                self.current = None;
                self.subpath_start = None;
            }
            _ => {}
        }
        // After the operator: a self.clip a path sets applies to what is painted after it, not to
        // the path's own paint (ISO 32000-1 §8.5.4).
        self.clip.observe(op, &self.ctm);
    }

    /// Read `op`, which fills a path in the color of all that is under it.
    pub(crate) fn read_unseen_fill(&mut self, op: &ContentOp) {
        let first = self.areas.len();
        self.read(op);
        for area in &mut self.areas[first..] {
            area.on_its_color = true;
        }
    }

    pub(crate) fn finish(self) -> Vec<GraphicsLine> {
        let LineReader { lines, areas, .. } = self;
        let unseen = unseen_fills(&areas);
        if unseen.is_empty() {
            return lines;
        }
        let dropped: std::collections::HashSet<usize> = unseen
            .into_iter()
            .flat_map(|a| areas[a].lines.clone())
            .collect();
        lines
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !dropped.contains(i))
            .map(|(_, line)| line)
            .collect()
    }
}

/// A filled area a content stream painted: its extent, its fill colour (see
/// [`LineReader`]) and the range of the extracted lines that are its outline.
struct FilledArea {
    bounds: Bounds,
    colour: Option<Vec<i32>>,
    lines: std::ops::Range<usize>,
    /// Painted over nothing but its own color: a white box on the bare page.
    on_its_color: bool,
}

/// How far apart two filled areas may stand and still be cells of one table (points).
const CELL_SPACING: f32 = 3.0;

/// How far apart the ends of two cells of one row or column may lie (points).
const ALIGNED: f32 = 1.0;

/// How far an area may reach past another and still lie within it (points).
const WITHIN_SLACK: f32 = 0.5;

/// The areas (indices into `areas`) whose outline shows nothing: each lies within another
/// area filled in the same plain colour — inside it, or over it, its edges are paint on paint
/// of one colour. A word processor shades a table cell and then shades each line of the cell's
/// text again over it; those inner edges are no boundaries of the table's rows. Of two areas
/// that are the same, the later is the unseen one.
///
/// So does an area painted in the color already under it, where it is no cell beside another.
/// Areas that adjoin and line up are the cells of a table, which its maker drew though their edges
/// do not show: the white rows between shaded ones.
fn unseen_fills(areas: &[FilledArea]) -> Vec<usize> {
    let within = |a: &Bounds, b: &Bounds| {
        a.x0 >= b.x0 - WITHIN_SLACK
            && a.y0 >= b.y0 - WITHIN_SLACK
            && a.x1 <= b.x1 + WITHIN_SLACK
            && a.y1 <= b.y1 + WITHIN_SLACK
    };
    (0..areas.len())
        .filter(|&i| {
            let a = &areas[i];
            if a.on_its_color && !is_cell_beside_another(areas, i) {
                return true;
            }
            a.colour.is_some()
                && areas.iter().enumerate().any(|(j, b)| {
                    j != i
                        && b.colour == a.colour
                        && within(&a.bounds, &b.bounds)
                        && (!within(&b.bounds, &a.bounds) || j < i)
                })
        })
        .collect()
}

/// Whether the area at `index` and another of `areas` are cells of one row or column: side by side
/// and as tall as each other, or one over the other and as wide.
fn is_cell_beside_another(areas: &[FilledArea], index: usize) -> bool {
    let a = &areas[index].bounds;
    let same = |a: f32, b: f32| (a - b).abs() <= ALIGNED;
    let meet = |end: f32, start: f32| (end - start).abs() <= CELL_SPACING;
    areas.iter().enumerate().any(|(i, area)| {
        let b = &area.bounds;
        let row = same(a.y0, b.y0) && same(a.y1, b.y1) && (meet(a.x1, b.x0) || meet(b.x1, a.x0));
        let column = same(a.x0, b.x0) && same(a.x1, b.x1) && (meet(a.y1, b.y0) || meet(b.y1, a.y0));
        i != index && (row || column)
    })
}

/// A fill colour set by `g`/`rg`/`k`/`sc`/`scn`, as its operands to a thousandth; `None` when
/// an operand is not a number (a pattern's name).
fn colour_of(operands: &[PdfValue]) -> Option<Vec<i32>> {
    operands
        .iter()
        .map(|v| get_number_from_value(v).map(|n| (n * 1000.0).round() as i32))
        .collect()
}

/// Whether a filled subpath is thin enough to be a rule: its extent along one axis is at
/// most [`MAX_FILLED_RULE_THICKNESS`].
fn is_rule_thin(subpath: &[GraphicsLine]) -> bool {
    let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
    let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for line in subpath {
        min_x = min_x.min(line.x0).min(line.x1);
        max_x = max_x.max(line.x0).max(line.x1);
        min_y = min_y.min(line.y0).min(line.y1);
        max_y = max_y.max(line.y0).max(line.y1);
    }
    !subpath.is_empty() && (max_x - min_x).min(max_y - min_y) <= MAX_FILLED_RULE_THICKNESS
}

fn num(v: &PdfValue) -> f32 {
    get_number_from_value(v).unwrap_or(0.0)
}

fn seg(a: (f32, f32), b: (f32, f32)) -> GraphicsLine {
    GraphicsLine {
        x0: a.0,
        y0: a.1,
        x1: b.0,
        y1: b.1,
        ruled: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extract_lines(ops: &[ContentOp], visible: PageBox, base: [f32; 6]) -> Vec<GraphicsLine> {
        let mut lines = LineReader::new(visible, base);
        ops.iter().for_each(|op| lines.read(op));
        lines.finish()
    }

    fn op(operator: &'static str, operands: &[f32]) -> ContentOp {
        ContentOp::new(
            operator,
            operands
                .iter()
                .map(|n| PdfValue::Real(*n))
                .collect::<Vec<_>>(),
        )
    }

    const PAGE: PageBox = PageBox {
        llx: 0.0,
        lly: 0.0,
        urx: 1000.0,
        ury: 1000.0,
    };

    fn lines_of(ops: &[ContentOp]) -> Vec<GraphicsLine> {
        extract_lines(ops, PAGE, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    }

    /// A cell shaded, then each line of its text shaded again in the same colour over it, as
    /// word processors draw it: the inner shading's edges are paint on paint and show nothing.
    #[test]
    fn a_fill_within_a_fill_of_its_colour_draws_no_edges() {
        let ops = [
            op("rg", &[0.9, 0.95, 1.0]),
            op("re", &[100.0, 200.0, 170.0, 30.0]),
            op("f", &[]),
            op("re", &[100.0, 214.0, 170.0, 16.0]),
            op("f", &[]),
        ];
        let lines = lines_of(&ops);
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines.iter().all(|l| l.y0 != 214.0 && l.y1 != 214.0));
    }

    /// The same shapes in another colour are a band of their own, edges and all.
    #[test]
    fn a_fill_within_a_fill_of_another_colour_keeps_its_edges() {
        let ops = [
            op("rg", &[0.9, 0.95, 1.0]),
            op("re", &[100.0, 200.0, 170.0, 30.0]),
            op("f", &[]),
            op("g", &[0.8]),
            op("re", &[100.0, 214.0, 170.0, 16.0]),
            op("f", &[]),
        ];
        assert_eq!(lines_of(&ops).len(), 8);
    }

    #[test]
    fn a_line_outside_the_visible_region_is_dropped() {
        // A crop mark in the slug area beyond the crop box.
        let ops = vec![
            op("m", &[-20.0, 500.0]),
            op("l", &[-5.0, 500.0]),
            op("S", &[]),
            op("m", &[10.0, 500.0]),
            op("l", &[90.0, 500.0]),
            op("S", &[]),
        ];
        let lines = lines_of(&ops);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].x0, 10.0);
    }

    #[test]
    fn a_line_outside_the_clip_path_is_dropped_but_the_clip_path_itself_paints() {
        let ops = vec![
            // `re W S`: the clip applies after this paint, so its own edges are kept.
            op("re", &[100.0, 100.0, 100.0, 100.0]),
            op("W", &[]),
            op("S", &[]),
            op("m", &[300.0, 150.0]),
            op("l", &[400.0, 150.0]),
            op("S", &[]),
            op("m", &[120.0, 150.0]),
            op("l", &[180.0, 150.0]),
            op("S", &[]),
        ];
        let lines = lines_of(&ops);
        assert_eq!(lines.len(), 5, "{lines:?}");
        assert!(lines.iter().all(|l| l.x0 < 300.0));
    }

    #[test]
    fn straight_line_stroked() {
        let ops = vec![
            op("m", &[100.0, 700.0]),
            op("l", &[200.0, 700.0]),
            op("S", &[]),
        ];
        let lines = lines_of(&ops);
        assert_eq!(
            lines,
            vec![GraphicsLine {
                x0: 100.0,
                y0: 700.0,
                x1: 200.0,
                y1: 700.0,
                ruled: true,
            }]
        );
    }

    /// A stroke whose pen is wider than a rule -- a chart's bar drawn as one line -- is no rule;
    /// the width is the page's, scaled by the CTM, and saved and restored with the state.
    #[test]
    fn a_stroke_as_wide_as_a_bar_is_no_rule() {
        let stroke = |width: f32, scale: f32| {
            vec![
                op("q", &[]),
                op("cm", &[scale, 0.0, 0.0, scale, 0.0, 0.0]),
                op("w", &[width]),
                op("m", &[100.0, 400.0]),
                op("l", &[200.0, 400.0]),
                op("S", &[]),
                op("Q", &[]),
                op("m", &[100.0, 600.0]),
                op("l", &[200.0, 600.0]),
                op("S", &[]),
            ]
        };
        let ruled = |ops: &[ContentOp]| lines_of(ops).iter().map(|l| l.ruled).collect::<Vec<_>>();
        assert_eq!(ruled(&stroke(5.0, 1.0)), vec![false, true]);
        assert_eq!(ruled(&stroke(0.5, 1.0)), vec![true, true]);
        assert_eq!(ruled(&stroke(2.0, 2.0)), vec![false, true]);
    }

    /// A rule drawn as a thin filled rectangle, as word processors and LaTeX draw them.
    #[test]
    fn thin_filled_rectangle_emits_four_edges() {
        let ops = vec![op("re", &[0.0, 0.0, 100.0, 0.8]), op("f", &[])];
        let lines = lines_of(&ops);
        assert_eq!(lines.len(), 4);
        assert_eq!(
            lines[0],
            GraphicsLine {
                x0: 0.0,
                y0: 0.0,
                x1: 100.0,
                y1: 0.0,
                ruled: true,
            }
        );
    }

    /// A filled area — a chart bar, a shaded box — is outlined but not ruled.
    #[test]
    fn filled_area_outline_is_not_ruled() {
        let ops = vec![op("re", &[0.0, 0.0, 100.0, 20.0]), op("f", &[])];
        let lines = lines_of(&ops);
        assert_eq!(lines.len(), 4);
        assert!(lines.iter().all(|l| !l.ruled));
    }

    /// Thickness is judged per subpath: one fill painting a rule and a block.
    #[test]
    fn a_fill_rules_its_thin_subpaths_only() {
        let ops = vec![
            op("re", &[0.0, 0.0, 100.0, 1.0]),
            op("re", &[0.0, 10.0, 100.0, 40.0]),
            op("f", &[]),
        ];
        let lines = lines_of(&ops);
        assert_eq!(lines.iter().filter(|l| l.ruled).count(), 4);
        assert_eq!(lines.iter().filter(|l| !l.ruled).count(), 4);
    }

    /// Filled and stroked, the outline is drawn.
    #[test]
    fn filled_and_stroked_area_is_ruled() {
        let ops = vec![op("re", &[0.0, 0.0, 100.0, 20.0]), op("B", &[])];
        let lines = lines_of(&ops);
        assert_eq!(lines.len(), 4);
        assert!(lines.iter().all(|l| l.ruled));
    }

    #[test]
    fn rectangle_stroked_also_emits_four_edges() {
        let ops = vec![op("re", &[10.0, 10.0, 50.0, 5.0]), op("S", &[])];
        let lines = lines_of(&ops);
        assert_eq!(lines.len(), 4);
    }

    #[test]
    fn cm_transform_applied_to_points() {
        // Translate by (100, 200), then draw a line from (0,0) to (10,0).
        let ops = vec![
            op("cm", &[1.0, 0.0, 0.0, 1.0, 100.0, 200.0]),
            op("m", &[0.0, 0.0]),
            op("l", &[10.0, 0.0]),
            op("S", &[]),
        ];
        let lines = lines_of(&ops);
        assert_eq!(
            lines,
            vec![GraphicsLine {
                x0: 100.0,
                y0: 200.0,
                x1: 110.0,
                y1: 200.0,
                ruled: true,
            }]
        );
    }

    #[test]
    fn nested_cm_applies_the_newer_matrix_first() {
        // Scale by 2 first, then translate by (10, 20) in the scaled space:
        // the translation is itself scaled, so (0,0) lands on (20, 40), not (10, 20).
        let ops = vec![
            op("cm", &[2.0, 0.0, 0.0, 2.0, 0.0, 0.0]),
            op("cm", &[1.0, 0.0, 0.0, 1.0, 10.0, 20.0]),
            op("m", &[0.0, 0.0]),
            op("l", &[5.0, 0.0]),
            op("S", &[]),
        ];
        let lines = lines_of(&ops);
        assert_eq!(
            lines,
            vec![GraphicsLine {
                x0: 20.0,
                y0: 40.0,
                x1: 30.0,
                y1: 40.0,
                ruled: true,
            }]
        );
    }

    #[test]
    fn q_q_isolates_transform() {
        let ops = vec![
            op("q", &[]),
            op("cm", &[1.0, 0.0, 0.0, 1.0, 1000.0, 1000.0]),
            op("Q", &[]),
            // After Q, ctm is back to identity — this line should NOT be translated.
            op("m", &[0.0, 0.0]),
            op("l", &[5.0, 0.0]),
            op("S", &[]),
        ];
        let lines = lines_of(&ops);
        assert_eq!(
            lines,
            vec![GraphicsLine {
                x0: 0.0,
                y0: 0.0,
                x1: 5.0,
                y1: 0.0,
                ruled: true,
            }]
        );
    }

    #[test]
    fn unpainted_path_emits_nothing() {
        let ops = vec![op("m", &[0.0, 0.0]), op("l", &[10.0, 0.0])];
        assert!(lines_of(&ops).is_empty());
    }

    #[test]
    fn clip_only_path_emits_nothing() {
        let ops = vec![
            op("re", &[0.0, 0.0, 100.0, 100.0]),
            ContentOp::new("W".to_string(), vec![]),
            op("n", &[]),
        ];
        assert!(lines_of(&ops).is_empty());
    }

    #[test]
    fn closepath_connects_back_to_subpath_start() {
        let ops = vec![
            op("m", &[0.0, 0.0]),
            op("l", &[10.0, 0.0]),
            op("l", &[10.0, 10.0]),
            ContentOp::new("h".to_string(), vec![]),
            op("S", &[]),
        ];
        let lines = lines_of(&ops);
        // Two explicit `l` segments plus the closing segment back to (0,0).
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[2],
            GraphicsLine {
                x0: 10.0,
                y0: 10.0,
                x1: 0.0,
                y1: 0.0,
                ruled: true,
            }
        );
    }

    #[test]
    fn curve_advances_current_point_without_emitting_a_line() {
        // c: control1, control2, end — end point is (30, 0).
        let ops = vec![
            op("m", &[0.0, 0.0]),
            op("c", &[5.0, 20.0, 25.0, 20.0, 30.0, 0.0]),
            // Straight segment continues from the curve's end point.
            op("l", &[40.0, 0.0]),
            op("S", &[]),
        ];
        let lines = lines_of(&ops);
        assert_eq!(
            lines,
            vec![GraphicsLine {
                x0: 30.0,
                y0: 0.0,
                x1: 40.0,
                y1: 0.0,
                ruled: true,
            }]
        );
    }

    #[test]
    fn multiple_subpaths_before_one_paint_op() {
        // Two disjoint segments, both painted by the single trailing `S`.
        let ops = vec![
            op("m", &[0.0, 0.0]),
            op("l", &[10.0, 0.0]),
            op("m", &[100.0, 100.0]),
            op("l", &[110.0, 100.0]),
            op("S", &[]),
        ];
        let lines = lines_of(&ops);
        assert_eq!(lines.len(), 2);
    }
}
