//! Text a page paints and nobody sees: in a rendering mode that paints nothing, fully
//! transparent, too small to be text, in the color of what is under it, or painted over.
//!
//! It stays in the page's text -- an OCR layer is such text -- and is listed with the reason, for
//! the caller to judge ([`Page::unseen_text`](crate::model::Page::unseen_text)). On request it is
//! left out of the text, except what lies over an image as its text layer
//! ([`ParseOptions::omit_unseen_text`](super::ParseOptions::omit_unseen_text)).
//!
//! The color of the background is known only where it is plain: the page itself, taken as white,
//! or a rectangle filled with an opaque color. Over an image, a shading, a pattern or any other
//! shape the text is not judged, so that white text on a photograph is never listed.

use std::collections::HashMap;

use super::backend::{
    get_number_from_value, BlendMode, ContentOp, ObjectId, PageId, PdfBackend, PdfValue,
    SoftMaskRef,
};
use super::clip::{Bounds, ClipTracker};
use super::form_xobject::BEGIN_GROUP;
use super::layout::apply_ctm;
use super::paint_space::{PaintSpace, Rgb};
use crate::model::{UnseenReason, UnseenText};

/// Text no taller than this, in points, shows as a hairline at best.
const TINY: f32 = 1.0;

/// How far apart two colors may be, in each component, and still look the same: 5 of 255.
const SAME_COLOR: f32 = 0.02;

/// The page itself.
const PAPER: Rgb = Rgb(1.0, 1.0, 1.0);

/// The most painted areas remembered; past it no background is known.
const MAX_AREAS: usize = 4096;

/// The most runs held against rectangles painted over them, over a page.
const MAX_COMPARED: usize = 20_000_000;

/// The share of a page's text that has to be unseen for it to be the layer of a scan.
const SCAN_LAYER: f32 = 0.9;

/// A stroke wider than this, in points, can be a bar text is set on.
const BAR_WIDTH: f32 = 2.0;

/// Something painted, with its color where it is one plain color over the whole rectangle.
struct Area {
    bounds: Bounds,
    color: Option<Rgb>,
}

/// The part of the graphics state that says what a fill looks like.
#[derive(Clone)]
struct Fill {
    space: PaintSpace,
    color: Option<Rgb>,
    alpha: f32,
    blend: BlendMode,
    masked: bool,
    /// Inside a transparency group that is itself composited with an effect.
    veiled: bool,
    /// Inside a clip made of glyph outlines, which the clip tracker does not follow.
    glyph_clip: bool,
    line_width: f32,
}

impl Fill {
    /// Whether painting replaces what is under it with the color set.
    fn is_opaque(&self) -> bool {
        self.alpha >= 1.0 && self.blend == BlendMode::Normal && !self.masked && !self.veiled
    }
}

/// The path under construction, as far as knowing it is made of upright rectangles.
#[derive(Default)]
struct Shape {
    rectangles: Vec<Bounds>,
    bounds: Option<Bounds>,
    other: bool,
}

/// The text that does not show.
pub(crate) struct Unseen {
    pub listed: Vec<UnseenText>,
    /// The runs listed that are not the text layer of an image, by [`Run::index`].
    pub to_omit: Vec<usize>,
}

/// A run of text as it is placed on the page.
pub(crate) struct Run<'a> {
    pub text: &'a str,
    /// What the caller knows the run by.
    pub index: usize,
    /// Where its baseline starts and ends; no end when its width is not known.
    pub start: (f32, f32),
    pub end: Option<(f32, f32)>,
    /// How far along the line its last inked glyph reaches.
    pub ink_end: Option<f32>,
    pub size: f32,
    pub render_mode: i64,
    /// Whether it reads left to right along a horizontal baseline.
    pub upright: bool,
}

/// A run already painted, and why it does not show if so.
struct Placed {
    index: usize,
    text: String,
    start: (f32, f32),
    end: Option<(f32, f32)>,
    size: f32,
    ink: Option<Bounds>,
    reason: Option<UnseenReason>,
}

impl Placed {
    /// Whether `next` goes on where this run ends, with no room for a space between them.
    fn runs_into(&self, next: &Placed) -> bool {
        self.end.is_some_and(|(x, y)| {
            let gap = next.start.0 - x;
            next.size == self.size
                && (next.start.1 - y).abs() < self.size * 0.2
                && gap > -self.size
                && gap < self.size * 0.15
        })
    }
}

/// Follows what a page paints and lists the text that does not show.
pub(crate) struct UnseenTracker<'a> {
    backend: &'a dyn PdfBackend,
    page: PageId,
    fill: Fill,
    stack: Vec<Fill>,
    shape: Shape,
    areas: Vec<Area>,
    spaces: HashMap<(Option<ObjectId>, Vec<u8>), PaintSpace>,
    type3: HashMap<(Option<ObjectId>, Vec<u8>), bool>,
    runs: Vec<Placed>,
    /// Runs held against the rectangles painted over them so far.
    compared: usize,
}

impl<'a> UnseenTracker<'a> {
    pub fn new(backend: &'a dyn PdfBackend, page: PageId) -> Self {
        UnseenTracker {
            backend,
            page,
            fill: Fill {
                space: PaintSpace::Gray,
                color: Some(Rgb::BLACK),
                alpha: 1.0,
                blend: BlendMode::Normal,
                masked: false,
                veiled: false,
                glyph_clip: false,
                line_width: 1.0,
            },
            stack: Vec::new(),
            shape: Shape::default(),
            areas: Vec::new(),
            spaces: HashMap::new(),
            type3: HashMap::new(),
            runs: Vec::new(),
            compared: 0,
        }
    }

    /// Follow `op`, painted with `ctm` inside `clip` -- the clip as it was before a path `op` ends
    /// narrows it.
    pub fn observe(&mut self, op: &ContentOp, ctm: &[f32; 6], clip: &ClipTracker) {
        let n = |i: usize| op.operands.get(i).and_then(get_number_from_value);
        match &*op.operator {
            "q" => self.stack.push(self.fill.clone()),
            "Q" => {
                if let Some(saved) = self.stack.pop() {
                    self.fill = saved;
                }
            }
            "g" => self.set_color(PaintSpace::Gray, op),
            "rg" => self.set_color(PaintSpace::Rgb, op),
            "k" => self.set_color(PaintSpace::Cmyk, op),
            "cs" => {
                if let Some(PdfValue::Name(name)) = op.operands.first() {
                    let space = self.space_named(op, name);
                    self.fill.color = space.color(&space.initial_color());
                    self.fill.space = space;
                }
            }
            "sc" | "scn" => {
                let space = self.fill.space.clone();
                self.set_color(space, op);
            }
            "w" => self.fill.line_width = n(0).unwrap_or(1.0),
            "gs" => {
                if let Some(PdfValue::Name(name)) = op.operands.first() {
                    self.set_gstate(op, name);
                }
            }
            BEGIN_GROUP => self.fill.veiled |= !self.fill.is_opaque(),
            "re" => {
                if let (Some(x), Some(y), Some(w), Some(h)) = (n(0), n(1), n(2), n(3)) {
                    let corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)]
                        .map(|(x, y)| apply_ctm(ctm, x, y));
                    self.extend(corners);
                    match Bounds::around(corners) {
                        Some(b) if is_upright(ctm) => self.shape.rectangles.push(b),
                        _ => self.shape.other = true,
                    }
                }
            }
            "m" | "l" | "c" | "v" | "y" => {
                self.shape.other = true;
                let points = (0..op.operands.len() / 2)
                    .filter_map(|i| Some(apply_ctm(ctm, n(2 * i)?, n(2 * i + 1)?)));
                self.extend(points);
            }
            "n" => self.shape = Shape::default(),
            "f" | "F" | "f*" => self.paint_shape(op, clip, true, false, ctm),
            "B" | "B*" | "b" | "b*" => self.paint_shape(op, clip, true, true, ctm),
            "S" | "s" => self.paint_shape(op, clip, false, true, ctm),
            "sh" => self.paint(clip.bounds(), None),
            // A layer or a scan: what it hides is not known, as an image may be a mask.
            "Do" | "BI" => {
                let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
                    .map(|(x, y)| apply_ctm(ctm, x, y));
                if let Some(shown) = Bounds::around(corners).and_then(|b| clip.visible_part(&b)) {
                    self.paint(shown, None);
                }
            }
            _ => {}
        }
    }

    fn extend(&mut self, points: impl IntoIterator<Item = (f32, f32)>) {
        let points = points.into_iter().chain(
            self.shape
                .bounds
                .into_iter()
                .flat_map(|b| [(b.x0, b.y0), (b.x1, b.y1)]),
        );
        self.shape.bounds = Bounds::around(points);
    }

    fn set_color(&mut self, space: PaintSpace, op: &ContentOp) {
        let values: Vec<f32> = op
            .operands
            .iter()
            .filter_map(get_number_from_value)
            .collect();
        self.fill.color = match space {
            // What a pattern paints is not one color, an uncolored one's cell included.
            PaintSpace::Pattern(_) => None,
            _ => space.color(&values),
        };
        self.fill.space = space;
    }

    fn space_named(&mut self, op: &ContentOp, name: &[u8]) -> PaintSpace {
        let scope = op.scope(self.page);
        self.spaces
            .entry((op.form, name.to_vec()))
            .or_insert_with(|| PaintSpace::named(self.backend, scope, name, &mut |_| true))
            .clone()
    }

    fn set_gstate(&mut self, op: &ContentOp, name: &[u8]) {
        let Some((gs, mask)): Option<(_, Option<SoftMaskRef>)> =
            self.backend.ext_gstate_ref(op.scope(self.page), name)
        else {
            return;
        };
        if let Some(alpha) = gs.fill_alpha {
            self.fill.alpha = alpha;
        }
        if let Some(blend) = gs.blend_mode {
            self.fill.blend = blend;
        }
        if let Some(width) = gs.line_width {
            self.fill.line_width = width;
        }
        if mask.is_some() {
            self.fill.masked = true;
        } else if gs.soft_mask.is_some() {
            self.fill.masked = false;
        }
    }

    fn paint_shape(
        &mut self,
        op: &ContentOp,
        clip: &ClipTracker,
        fills: bool,
        strokes: bool,
        ctm: &[f32; 6],
    ) {
        let shape = std::mem::take(&mut self.shape);
        let Some(bounds) = shape.bounds else {
            return;
        };
        if fills && self.fill.alpha > 0.0 {
            // Even-odd, rectangles that overlap leave holes.
            let plain = !shape.other
                && (shape.rectangles.len() == 1 || !op.operator.ends_with('*'))
                && clip.is_rectangle()
                && !self.fill.glyph_clip
                && self.fill.is_opaque();
            if plain {
                let color = self.fill.color;
                for rectangle in &shape.rectangles {
                    if let Some(shown) = clip.visible_part(rectangle) {
                        self.paint(shown, color);
                    }
                }
            } else if let Some(shown) = clip.visible_part(&bounds) {
                self.paint(shown, None);
            }
        }
        let width = self.fill.line_width * scale_of(ctm);
        if strokes && width > BAR_WIDTH {
            let half = width / 2.0;
            let reach = Bounds {
                x0: bounds.x0 - half,
                y0: bounds.y0 - half,
                x1: bounds.x1 + half,
                y1: bounds.y1 + half,
            };
            if let Some(shown) = clip.visible_part(&reach) {
                self.paint(shown, None);
            }
        }
    }

    fn paint(&mut self, bounds: Bounds, color: Option<Rgb>) {
        if color.is_some() {
            self.cover(&bounds);
        }
        if self.areas.len() <= MAX_AREAS {
            self.areas.push(Area { bounds, color });
        }
    }

    /// Whether the path `op` is about to fill shows nothing: one rectangle in the color of all
    /// that is under it -- a white box on the bare page. Asked before [`observe`](Self::observe)
    /// sees `op`.
    pub fn fills_unseen(&self, op: &ContentOp, clip: &ClipTracker) -> bool {
        let [rectangle] = self.shape.rectangles[..] else {
            return false;
        };
        matches!(&*op.operator, "f" | "F" | "f*")
            && !self.shape.other
            && self.fill.is_opaque()
            && self.fill.color.is_some_and(|color| {
                clip.visible_part(&rectangle)
                    .is_some_and(|shown| self.is_all_under(&shown, color))
            })
    }

    /// Whether all that is under `mark` is known to be of `color`, painted in one piece or more.
    fn is_all_under(&self, mark: &Bounds, color: Rgb) -> bool {
        if self.areas.len() > MAX_AREAS {
            return false;
        }
        for area in self.areas.iter().rev() {
            if area.bounds.overlap(mark).is_none() {
                continue;
            }
            if !area.color.is_some_and(|under| look_the_same(under, color)) {
                return false;
            }
            if area.bounds.holds(mark) {
                return true;
            }
        }
        look_the_same(color, PAPER)
    }

    /// The one color under all of `mark`; `None` when it is not known to be one.
    fn background(&self, mark: &Bounds) -> Option<Rgb> {
        if self.areas.len() > MAX_AREAS {
            return None;
        }
        let Some(area) = self
            .areas
            .iter()
            .rev()
            .find(|area| area.bounds.overlap(mark).is_some())
        else {
            return Some(PAPER);
        };
        area.color.filter(|_| area.bounds.holds(mark))
    }

    /// Judge a run `op` shows with font `font`.
    pub fn text(&mut self, op: &ContentOp, font: &[u8], run: Run<'_>) {
        if (4..=7).contains(&run.render_mode) {
            self.fill.glyph_clip = true;
        }
        let reason = self.reason(op, font, &run);
        // As tall as the letters stand, with room for what hangs below the baseline.
        let ink = run.ink_end.filter(|_| run.upright).map(|end| Bounds {
            x0: run.start.0.min(end),
            x1: run.start.0.max(end),
            y0: run.start.1 - run.size.abs() * 0.1,
            y1: run.start.1 + run.size.abs() * 0.7,
        });
        self.runs.push(Placed {
            text: run.text.to_owned(),
            index: run.index,
            start: run.start,
            end: run.end,
            size: run.size.abs(),
            ink,
            reason,
        });
    }

    /// An opaque rectangle hides the runs already on the page that lie inside it.
    fn cover(&mut self, rectangle: &Bounds) {
        if self.compared > MAX_COMPARED {
            return;
        }
        self.compared += self.runs.len();
        for run in self.runs.iter_mut().filter(|run| run.reason.is_none()) {
            if run.ink.is_some_and(|ink| rectangle.holds(&ink)) {
                run.reason = Some(UnseenReason::Covered);
            }
        }
    }

    fn reason(&mut self, op: &ContentOp, font: &[u8], run: &Run<'_>) -> Option<UnseenReason> {
        if run.render_mode == 3 {
            return Some(UnseenReason::InvisibleMode);
        }
        if run.size.abs() <= TINY && !self.is_type3(op, font) {
            return Some(UnseenReason::Tiny);
        }
        // Only what fills and does nothing else is judged by its fill.
        if !matches!(run.render_mode, 0 | 4) {
            return None;
        }
        if self.fill.alpha <= 0.0 {
            return Some(UnseenReason::Transparent);
        }
        let color = self.fill.color.filter(|_| self.fill.is_opaque())?;
        let end = run.ink_end.filter(|_| run.upright)?;
        // The body of the letters: a box as tall as the line would reach into its neighbors.
        let mark = Bounds {
            x0: run.start.0.min(end),
            x1: run.start.0.max(end),
            y0: run.start.1,
            y1: run.start.1 + run.size.abs() * 0.5,
        };
        if mark.area() <= 0.0 {
            return None;
        }
        let under = self.background(&mark)?;
        let same = look_the_same(color, under);
        // The glyphs of a Type 3 font may set colors of their own.
        (same && !self.is_type3(op, font)).then_some(UnseenReason::BackgroundColor)
    }

    /// Whether `font` is a Type 3 font: its size says nothing without its own matrix.
    fn is_type3(&mut self, op: &ContentOp, font: &[u8]) -> bool {
        let scope = op.scope(self.page);
        *self
            .type3
            .entry((op.form, font.to_vec()))
            .or_insert_with(|| self.backend.type3_font(scope, font).is_some())
    }

    /// The text that does not show, runs that follow one another joined. On a page an image
    /// covers (`page_image`) and nearly all of whose text is unseen, that text is the layer of a
    /// scan, whichever way it was hidden, and is not listed. `images` are where the page's images
    /// show.
    pub fn finish(mut self, page_image: bool, images: &[Bounds]) -> Unseen {
        let is_layer = |run: &Placed| {
            matches!(
                run.reason,
                Some(
                    UnseenReason::InvisibleMode
                        | UnseenReason::Transparent
                        | UnseenReason::BackgroundColor
                )
            )
        };
        if page_image {
            let chars = |keep: &dyn Fn(&Placed) -> bool| {
                let kept = self.runs.iter().filter(|run| keep(run));
                kept.map(|run| run.text.len()).sum::<usize>() as f32
            };
            if chars(&is_layer) >= SCAN_LAYER * chars(&|_| true) {
                self.runs.retain(|run| !is_layer(run));
            }
        }

        let on_layer = self.on_image_layers(images);

        // What is covered and drawn again on top shows.
        let place = |run: &Placed| (run.start.0.round() as i64, run.start.1.round() as i64);
        let mut shown: HashMap<(i64, i64), Vec<&str>> = HashMap::new();
        for run in self.runs.iter().filter(|run| run.reason.is_none()) {
            shown.entry(place(run)).or_default().push(&run.text);
        }
        let mut listed: Vec<UnseenText> = Vec::new();
        let mut to_omit = Vec::new();
        let mut last: Option<&Placed> = None;
        for (run, &image_layer) in self.runs.iter().zip(&on_layer) {
            let Some(reason) = run.reason else {
                last = None;
                continue;
            };
            if shown
                .get(&place(run))
                .is_some_and(|texts| texts.iter().take(16).any(|text| *text == run.text))
            {
                continue;
            }
            if !image_layer {
                to_omit.push(run.index);
            }
            match listed.last_mut() {
                Some(entry) if (entry.reason, entry.image_layer) == (reason, image_layer) => {
                    if !last.is_some_and(|last| last.runs_into(run))
                        && !entry.text.ends_with(' ')
                        && !run.text.starts_with(' ')
                    {
                        entry.text.push(' ');
                    }
                    entry.text.push_str(&run.text);
                }
                _ => listed.push(UnseenText {
                    reason,
                    text: run.text.clone(),
                    image_layer,
                }),
            }
            last = Some(run);
        }
        Unseen { listed, to_omit }
    }

    /// Which runs are the text layer of an image: nearly all the text on the image is unseen, and
    /// none of it because something was painted over it.
    fn on_image_layers(&self, images: &[Bounds]) -> Vec<bool> {
        let mut on_layer = vec![false; self.runs.len()];
        let unseen = |run: &Placed| !matches!(run.reason, None | Some(UnseenReason::Covered));
        if images.len() * self.runs.len() > MAX_COMPARED || !self.runs.iter().any(unseen) {
            return on_layer;
        }
        for image in images {
            let holds = |(x, y): (f32, f32)| {
                (image.x0..=image.x1).contains(&x) && (image.y0..=image.y1).contains(&y)
            };
            let on_it = |run: &Placed| holds(run.start) && run.end.is_none_or(holds);
            let on: Vec<usize> = (0..self.runs.len())
                .filter(|&i| on_it(&self.runs[i]))
                .collect();
            let chars = |keep: &dyn Fn(&Placed) -> bool| {
                let kept = on.iter().map(|&i| &self.runs[i]).filter(|run| keep(run));
                kept.map(|run| run.text.len()).sum::<usize>() as f32
            };
            if chars(&unseen) >= SCAN_LAYER * chars(&|_| true) {
                for i in on {
                    on_layer[i] = unseen(&self.runs[i]);
                }
            }
        }
        on_layer
    }
}

/// Whether two colors look the same side by side.
fn look_the_same(a: Rgb, b: Rgb) -> bool {
    (a.0 - b.0).abs() <= SAME_COLOR
        && (a.1 - b.1).abs() <= SAME_COLOR
        && (a.2 - b.2).abs() <= SAME_COLOR
}

/// Whether `ctm` keeps an upright rectangle upright.
fn is_upright(ctm: &[f32; 6]) -> bool {
    (ctm[1] == 0.0 && ctm[2] == 0.0) || (ctm[0] == 0.0 && ctm[3] == 0.0)
}

fn scale_of(ctm: &[f32; 6]) -> f32 {
    (ctm[0] * ctm[3] - ctm[1] * ctm[2]).abs().sqrt()
}
