//! Form XObjects, interpreted where they are painted.
//!
//! A Form XObject is a content stream of its own that a page paints with `Do` (ISO 32000-1
//! §8.10). Painting it is defined as: save the graphics state, concatenate the form's
//! `/Matrix` onto the CTM, run the form's operators with the form's `/Resources`, restore the
//! graphics state. So everything a form paints -- text, images, ruling lines -- is part of
//! the page, and every reader of a page's operators has to see it.
//!
//! [`each_page_operation`] does that once, for every reader: a form's `Do` is replaced by
//! `q`, `cm <Matrix>`, the form's operators and `Q`, each operator tagged with the form it
//! came from so its names resolve in the form's resources ([`ContentOp::scope`]). What is
//! left as `Do` paints an image (or something that is neither image nor form).
//!
//! The form's `/BBox` clips what it paints, so it is emitted as a clip path (`re W n`) right
//! after the matrix: a reader that follows clipping sees the form exactly as a viewer shows
//! it, and one that does not is unaffected.
//!
//! Content of a layer the document leaves off (optional content, §8.11) is not painted: here its
//! operators keep the graphics state they set, its text-showing operators are marked
//! ([`ContentOp::hidden`]) and everything else it paints is left out. A form it paints is
//! interpreted all the same, for its text to be counted.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::rc::Rc;

use super::backend::{
    ContentOp, FormXObject, GroupAttributes, ObjectId, PageBox, PageId, PaintedXObject, PdfBackend,
    PdfValue, ResourceScope, MAX_FORM_DEPTH,
};
use crate::error::Result;

/// Pseudo-operators around a transparency group's content: everything between them is one
/// group, composited as a whole where it is painted. Never a real operator -- an operator in
/// a content stream is a run of letters and digits. The group's `/I` and `/K`, when true, are
/// [`BEGIN_GROUP`]'s operands, as names.
pub(crate) const BEGIN_GROUP: &str = "{group";
pub(crate) const END_GROUP: &str = "}group";

/// Pseudo-operator where a form nested past [`MAX_FORM_DEPTH`] was left unpainted, so a reader
/// that paints can count what it lost.
pub(crate) const FORM_TOO_DEEP: &str = "{deep";

/// Pseudo-operator for a `Do` of a form, before the form is read or found to be painting itself
/// again: a step for a reader that charges each one. Never among the operators collected for a
/// page.
pub(crate) const FORM_DO: &str = "{do";

/// The most operators a page's forms may add by being painted again: the first painting of each
/// form is as long as the file makes it, but forms that paint one another several times over
/// multiply, and a few of them nested in a file of 2 KB are more work than can be done. A form
/// whose painting would pass this is left out. A plot that stamps its marks with a form repaints
/// some 150 000 operators (the most of 1 600 pages measured).
const MAX_REPAINTED_OPS: usize = 1_000_000;

/// Takes each operator as it is interpreted, until it breaks.
pub(crate) type Emit<'e> = dyn FnMut(ContentOp) -> ControlFlow<()> + 'e;

/// What interpreting a page's operators found besides them.
pub(crate) struct PageCounts {
    /// Form XObjects painted -- each `Do` of a form that was interpreted.
    pub forms_painted: u32,
    /// Content streams that could not be decoded whole: the page's own, and those of the forms
    /// it paints, a form left out for being painted too often ([`MAX_REPAINTED_OPS`]) among them.
    /// Each is content the page lost.
    pub undecodable_streams: usize,
    /// Forms left out for nesting past [`MAX_FORM_DEPTH`].
    pub too_deep_forms: usize,
}

/// The Form XObjects read for a page: each is read and decoded once, however often and from
/// wherever it is painted, and one whose stream does not decode whole is counted once. Clones share
/// them.
#[derive(Clone, Default)]
pub(crate) struct Forms(Rc<RefCell<PageForms>>);

#[derive(Default)]
struct PageForms {
    decoded: HashMap<ObjectId, Rc<Form>>,
    undecodable: HashSet<ObjectId>,
    /// The forms painted at least once.
    painted: HashSet<ObjectId>,
    /// Operators of the forms painted again.
    repainted_ops: usize,
}

impl Forms {
    fn get(&self, id: ObjectId) -> Option<Rc<Form>> {
        self.0.borrow().decoded.get(&id).cloned()
    }

    /// `read` with its operators decoded, kept to be painted again.
    fn decode(&self, backend: &dyn PdfBackend, page: PageId, read: &FormXObject) -> Rc<Form> {
        let ops = read
            .content
            .as_deref()
            .and_then(|data| backend.decode_content(data).ok());
        if ops.is_none() || read.damaged {
            log::warn!(
                "page {:?}: form {:?} has a content stream that could not be decoded whole",
                page,
                read.id
            );
        }
        let form = Rc::new(Form {
            id: read.id,
            matrix: read.matrix,
            bbox: read.bbox,
            group: read
                .transparency_group
                .then(|| backend.group_attributes(read.id)),
            ops,
            damaged: read.damaged,
        });
        self.0
            .borrow_mut()
            .decoded
            .insert(form.id, Rc::clone(&form));
        form
    }

    /// Form XObject `id`, read and decoded once for the page; `None` when it is not a stream.
    pub(crate) fn form(
        &self,
        backend: &dyn PdfBackend,
        page: PageId,
        id: ObjectId,
    ) -> Option<Rc<Form>> {
        self.get(id).or_else(|| {
            backend
                .form_xobject(id)
                .map(|read| self.decode(backend, page, &read))
        })
    }

    /// `group`, a soft mask's group, decoded once for the page.
    #[cfg(feature = "raster")]
    pub(crate) fn mask_group(
        &self,
        backend: &dyn PdfBackend,
        page: PageId,
        group: &FormXObject,
    ) -> Rc<Form> {
        self.get(group.id)
            .unwrap_or_else(|| self.decode(backend, page, group))
    }

    /// Whether the page may paint `form` now: once in any case, and again while what is painted
    /// again stays within [`MAX_REPAINTED_OPS`].
    fn admit(&self, form: &Form) -> bool {
        let mut forms = self.0.borrow_mut();
        if forms.painted.insert(form.id) {
            return true;
        }
        // Painting a form takes a few operators of its own, an empty one too.
        let work = form.ops.as_ref().map_or(0, Vec::len) + 8;
        let within = forms.repainted_ops + work <= MAX_REPAINTED_OPS;
        if within {
            forms.repainted_ops += work;
        }
        within
    }

    /// Whether `id` is counted as a stream that does not decode whole for the first time.
    fn newly_undecodable(&self, id: ObjectId) -> bool {
        self.0.borrow_mut().undecodable.insert(id)
    }
}

/// The operators of [`each_page_operation`], as a list.
#[cfg(all(test, feature = "raster"))]
pub(crate) fn page_operations(backend: &dyn PdfBackend, page: PageId) -> Result<Vec<ContentOp>> {
    let mut ops = Vec::new();
    each_page_operation(backend, page, &Forms::default(), &mut |op| {
        ops.push(op);
        ControlFlow::Continue(())
    })?;
    Ok(ops)
}

/// Hand `emit` the operators of `page`, the Form XObjects it paints interpreted in place and read
/// into `forms`, one at a time until it breaks: the counts are then of what was interpreted. None
/// is kept, for a drawing has hundreds of thousands.
pub(crate) fn each_page_operation(
    backend: &dyn PdfBackend,
    page: PageId,
    forms: &Forms,
    emit: &mut Emit<'_>,
) -> Result<PageCounts> {
    let content = backend.page_content_with_losses(page)?;
    let mut expander = Expander::new(backend, page, forms, Vec::new());
    expander.undecodable_streams = content.undecodable_streams;
    let mut too_deep_forms = 0;
    let mut marked = expander.stream();
    backend.each_operation(&content.data, &mut |op| {
        expander.paint_next(&mut marked, &op, None, &mut |op| {
            too_deep_forms += usize::from(op.operator == FORM_TOO_DEEP);
            if op.operator == FORM_DO {
                return ControlFlow::Continue(());
            }
            emit(op)
        })
    })?;

    Ok(PageCounts {
        forms_painted: expander.forms_painted,
        undecodable_streams: expander.undecodable_streams,
        too_deep_forms,
    })
}

/// Hand `emit` what a page shows, one operator at a time, each with whether it is the page's own:
/// its operators, then the appearances of the annotations that show text -- a filled form field, a
/// text box, a stamp -- as a viewer paints them: over the page, each from the graphics state the
/// page begins with (ISO 32000-2 §12.5.5). An appearance without text, such as a highlight or a
/// link's border, is left out.
pub(crate) fn each_shown_operation(
    backend: &dyn PdfBackend,
    page: PageId,
    emit: &mut dyn FnMut(ContentOp, bool),
) -> Result<PageCounts> {
    let forms = Forms::default();
    let read = backend.annotation_appearances(page);
    // What the page leaves open is closed only where something follows it.
    let mut closing = (!read.appearances.is_empty()).then(Closing::default);
    if closing.is_some() {
        emit(bare("q"), true);
    }
    let mut counts = each_page_operation(backend, page, &forms, &mut |op| {
        if closing.as_mut().is_none_or(|closing| closing.keeps(&op)) {
            emit(op, true);
        }
        ControlFlow::Continue(())
    })?;
    for op in closing.map(Closing::finish).unwrap_or_default() {
        emit(op, true);
    }

    let mut appearances = Appearances::new(backend, page, &forms);
    for appearance in &read.appearances {
        let mut ops = vec![bare("q")];
        let _ = appearances.paint(appearance, &mut |op| {
            if op.operator != FORM_DO && op.operator != FORM_TOO_DEEP {
                ops.push(op);
            }
            ControlFlow::Continue(())
        });
        ops.push(bare("Q"));
        if ops.iter().any(shows_text) {
            ops.into_iter().for_each(|op| emit(op, false));
        }
    }
    counts.undecodable_streams +=
        appearances.unpainted as usize + appearances.undecodable_streams();
    Ok(counts)
}

fn bare(operator: &'static str) -> ContentOp {
    ContentOp::new(operator, Vec::new())
}

fn shows_text(op: &ContentOp) -> bool {
    !op.hidden && matches!(&*op.operator, "Tj" | "TJ" | "'" | "\"")
}

/// What a page's content, begun after a `q` of its own, leaves open, so that what follows starts
/// from the state it started from: content may leave a text object, marked content or saved
/// graphics states open, and restore more than it saved, which does nothing.
#[derive(Default)]
struct Closing {
    saved: usize,
    marked: usize,
    in_text: bool,
}

impl Closing {
    /// Note `op`; `false` for a `Q` that would restore the state saved before the page.
    fn keeps(&mut self, op: &ContentOp) -> bool {
        match &*op.operator {
            "q" => self.saved += 1,
            "Q" if self.saved == 0 => return false,
            "Q" => self.saved -= 1,
            "BMC" | "BDC" => self.marked += 1,
            "EMC" => self.marked = self.marked.saturating_sub(1),
            "BT" => self.in_text = true,
            "ET" => self.in_text = false,
            _ => {}
        }
        true
    }

    /// The operators that close it all, the `q` before the page included.
    fn finish(self) -> Vec<ContentOp> {
        let text = self.in_text.then(|| bare("ET"));
        text.into_iter()
            .chain((0..self.marked).map(|_| bare("EMC")))
            .chain((0..=self.saved).map(|_| bare("Q")))
            .collect()
    }
}

/// Hand `emit` the operators of content painted with `form`'s resources -- a tiling pattern's
/// cell or a soft mask's group, whose operators already carry it as their form -- with the Form
/// XObjects it paints interpreted in place, reading them into `forms`, until it breaks. Returns
/// how many of those forms' streams could not be decoded.
pub(crate) fn paint_content(
    backend: &dyn PdfBackend,
    page: PageId,
    forms: &Forms,
    ops: &[ContentOp],
    form: ObjectId,
    emit: &mut Emit<'_>,
) -> usize {
    let painting = vec![form];
    let mut expander = Expander::new(backend, page, forms, painting);
    let _ = expander.paint(ops, Some(form), emit);
    expander.undecodable_streams
}

/// Whether `op` paints an XObject or sets a color that can be a pattern.
fn names_a_resource(op: &ContentOp) -> bool {
    matches!(&*op.operator, "Do" | "scn" | "SCN")
}

/// The XObjects `page` paints with `Do` -- in its content, in the Form XObjects it paints and
/// in the cells of the tiling patterns it paints with -- each as the scope its name resolves in
/// and the name. Forms are interpreted in place, so what is left is an image (or something that
/// is neither image nor form).
///
/// A tiling pattern's cell is painted wherever the pattern fills (ISO 32000-1 §8.7.3.1): a
/// pattern set as a color (`scn`, `SCN`) is taken as painted, and its cell is read once however
/// often it is set.
pub(crate) fn painted_xobject_names(
    backend: &dyn PdfBackend,
    page: PageId,
) -> Result<Vec<(ResourceScope, Vec<u8>)>> {
    let forms = Forms::default();
    let mut pending = Vec::new();
    each_page_operation(backend, page, &forms, &mut |op| {
        if names_a_resource(&op) {
            pending.push(op);
        }
        ControlFlow::Continue(())
    })?;
    let mut patterns = HashSet::new();
    let mut names = Vec::new();
    while !pending.is_empty() {
        let mut cells = Vec::new();
        for op in &pending {
            let scope = op.scope(page);
            match &*op.operator {
                "Do" => {
                    if let Some(PdfValue::Name(name)) = op.operands.first() {
                        names.push((scope, name.clone()));
                    }
                }
                "scn" | "SCN" => {
                    let Some(PdfValue::Name(name)) = op.operands.last() else {
                        continue;
                    };
                    let Some(pattern) = backend.tiling_pattern(scope, name) else {
                        continue;
                    };
                    if patterns.insert(pattern.id) {
                        if let Some(ops) = pattern.ops {
                            cells.push((pattern.id, ops));
                        }
                    }
                }
                _ => {}
            }
        }
        pending = Vec::new();
        for (id, ops) in cells {
            paint_content(backend, page, &forms, &ops, id, &mut |op| {
                if names_a_resource(&op) {
                    pending.push(op);
                }
                ControlFlow::Continue(())
            });
        }
    }
    Ok(names)
}

/// The appearances of a page's annotations, interpreted one at a time as Form XObjects.
pub(crate) struct Appearances<'a> {
    expander: Expander<'a>,
    /// Appearances whose stream could not be read or decoded.
    pub unpainted: u32,
}

impl<'a> Appearances<'a> {
    pub(crate) fn new(backend: &'a dyn PdfBackend, page: PageId, forms: &Forms) -> Self {
        Appearances {
            expander: Expander::new(backend, page, forms, Vec::new()),
            unpainted: 0,
        }
    }

    /// Hand `emit` the operators of `appearance` -- the placement onto the annotation's
    /// rectangle, then the appearance as a Form XObject -- until it breaks. The stream is read
    /// once the placement is taken.
    pub(crate) fn paint(
        &mut self,
        appearance: &super::backend::AnnotationAppearance,
        emit: &mut Emit<'_>,
    ) -> ControlFlow<()> {
        emit(ContentOp::new(
            "cm",
            appearance.placement.map(PdfValue::Real).to_vec(),
        ))?;
        let expander = &mut self.expander;
        let form = expander
            .forms
            .form(expander.backend, expander.page, appearance.form);
        match form.filter(|form| form.ops.is_some()) {
            Some(form) => expander.paint_form(&form, None, emit),
            None => {
                self.unpainted += 1;
                ControlFlow::Continue(())
            }
        }
    }

    /// Content streams nested in the appearances that could not be decoded.
    pub(crate) fn undecodable_streams(&self) -> usize {
        self.expander.undecodable_streams
    }
}

/// A Form XObject as painted: where it goes, the transparency group it is if any, and its
/// operators -- `None` when its stream could not be decoded, what could be read of it when it was
/// damaged.
pub(crate) struct Form {
    id: ObjectId,
    pub(crate) matrix: [f32; 6],
    pub(crate) bbox: Option<PageBox>,
    pub(crate) group: Option<GroupAttributes>,
    pub(crate) ops: Option<Vec<ContentOp>>,
    damaged: bool,
}

impl Form {
    /// Whether the form's stream was decoded whole: some or all of its content is lost if not.
    pub(crate) fn is_whole(&self) -> bool {
        self.ops.is_some() && !self.damaged
    }
}

/// The form a `Do` paints: found by its object id without reading it, or read to find out.
enum Painted {
    Found(ObjectId),
    Read(FormXObject),
}

/// A content stream being interpreted: whether it is painted from a layer that is off, and what
/// each marked-content sequence open in it found hidden before it. They nest, and one never
/// reaches out of its stream (ISO 32000-1 §14.6.1).
struct OpenStream {
    outer: bool,
    open: Vec<bool>,
}

struct Expander<'a> {
    backend: &'a dyn PdfBackend,
    page: PageId,
    forms: Forms,
    forms_painted: u32,
    undecodable_streams: usize,
    /// The forms being interpreted, outermost first: a form that paints one of them (itself
    /// included) would never finish.
    path: Vec<ObjectId>,
    /// Whether the content being interpreted is painted from a layer that is off.
    hidden: bool,
    /// Whether the layer a `Properties` name stands for is off, by the form the name is in.
    layers: HashMap<(Option<ObjectId>, Vec<u8>), bool>,
}

impl<'a> Expander<'a> {
    fn new(backend: &'a dyn PdfBackend, page: PageId, forms: &Forms, path: Vec<ObjectId>) -> Self {
        Expander {
            backend,
            page,
            forms: forms.clone(),
            forms_painted: 0,
            undecodable_streams: 0,
            path,
            hidden: false,
            layers: HashMap::new(),
        }
    }

    fn paint(
        &mut self,
        ops: &[ContentOp],
        form: Option<ObjectId>,
        emit: &mut Emit<'_>,
    ) -> ControlFlow<()> {
        let mut stream = self.stream();
        let painted = ops
            .iter()
            .try_for_each(|op| self.paint_next(&mut stream, op, form, emit));
        self.hidden = stream.outer;
        painted
    }

    /// A content stream about to be interpreted here.
    fn stream(&self) -> OpenStream {
        OpenStream {
            outer: self.hidden,
            open: Vec::new(),
        }
    }

    /// Interpret the next operator of `stream`.
    fn paint_next(
        &mut self,
        stream: &mut OpenStream,
        op: &ContentOp,
        form: Option<ObjectId>,
        emit: &mut Emit<'_>,
    ) -> ControlFlow<()> {
        match &*op.operator {
            "BMC" | "BDC" => {
                stream.open.push(self.hidden);
                self.hidden |= self.opens_hidden_layer(op, form);
            }
            "EMC" => self.hidden = stream.open.pop().unwrap_or(stream.outer),
            _ => {}
        }
        self.paint_operator(op, form, emit)
    }

    fn paint_operator(
        &mut self,
        op: &ContentOp,
        form: Option<ObjectId>,
        emit: &mut Emit<'_>,
    ) -> ControlFlow<()> {
        let around = self.hidden;
        if let ("Do", false, Some(PdfValue::Name(name))) =
            (&*op.operator, around, op.operands.first())
        {
            self.hidden = self.backend.hides_xobject(self.scope(form), name);
        }
        let painted = match self.form_painted_by(op, form) {
            Some(painted) => self.paint_do(painted, form, emit),
            None => match self.shown(op) {
                Some(mut op) => {
                    op.form = form;
                    emit(op)
                }
                None => ControlFlow::Continue(()),
            },
        };
        self.hidden = around;
        painted
    }

    /// `op` as it takes effect: in a layer that is off, what it does besides painting.
    fn shown(&self, op: &ContentOp) -> Option<ContentOp> {
        let mut op = op.clone();
        if !self.hidden {
            return Some(op);
        }
        match &*op.operator {
            "Do" | "BI" | "sh" => return None,
            // A path that is not painted still ends, and clips when `W` says so.
            "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => op.operator = "n".into(),
            "Tj" | "TJ" | "'" | "\"" => op.hidden = true,
            _ => {}
        }
        Some(op)
    }

    /// Whether `op`, a `BMC` or `BDC`, opens content of a layer that is off.
    fn opens_hidden_layer(&mut self, op: &ContentOp, form: Option<ObjectId>) -> bool {
        let [PdfValue::Name(tag), PdfValue::Name(name)] = &*op.operands else {
            return false;
        };
        if self.hidden || tag != b"OC" {
            return false;
        }
        let key = (form, name.clone());
        if let Some(&hidden) = self.layers.get(&key) {
            return hidden;
        }
        let hidden = self.backend.hides_marked_content(self.scope(form), name);
        self.layers.insert(key, hidden);
        hidden
    }

    fn scope(&self, form: Option<ObjectId>) -> ResourceScope {
        ResourceScope {
            page: self.page,
            form,
        }
    }

    /// The form `op` paints, when it is a `Do` of one.
    fn form_painted_by(&self, op: &ContentOp, form: Option<ObjectId>) -> Option<Painted> {
        if op.operator != "Do" {
            return None;
        }
        let Some(PdfValue::Name(name)) = op.operands.first() else {
            return None;
        };
        let scope = self.scope(form);
        if let Some(id) = self.backend.form_xobject_id(scope, name) {
            return Some(Painted::Found(id));
        }
        match self.backend.xobject(scope, name)? {
            PaintedXObject::Form(read) => Some(Painted::Read(read)),
            PaintedXObject::Image | PaintedXObject::Other => None,
        }
    }

    /// Paint the form a `Do` paints, unless it is being painted already or nests too deep; each
    /// `Do` is one step, taken before the form is read.
    fn paint_do(
        &mut self,
        painted: Painted,
        outer: Option<ObjectId>,
        emit: &mut Emit<'_>,
    ) -> ControlFlow<()> {
        let id = match &painted {
            Painted::Found(id) => *id,
            Painted::Read(form) => form.id,
        };
        let cycle = self.path.contains(&id);
        if cycle || self.path.len() >= MAX_FORM_DEPTH {
            log::debug!(
                "page {:?}: not painting form {:?} again inside itself",
                self.page,
                id
            );
            let step = if cycle { FORM_DO } else { FORM_TOO_DEEP };
            return emit(in_form(step, Vec::new(), outer));
        }
        emit(in_form(FORM_DO, Vec::new(), outer))?;
        let form = match self.forms.get(id) {
            Some(form) => form,
            None => {
                let read = match painted {
                    Painted::Found(id) => self.backend.form_xobject(id),
                    Painted::Read(read) => Some(read),
                };
                let Some(read) = read else {
                    return ControlFlow::Continue(());
                };
                self.forms.decode(self.backend, self.page, &read)
            }
        };
        let admitted = self.forms.admit(&form);
        if !(admitted && form.is_whole()) && self.forms.newly_undecodable(id) {
            self.undecodable_streams += 1;
            if !admitted {
                log::warn!(
                    "page {:?}: form {:?} is painted too often; leaving it out from here on",
                    self.page,
                    id
                );
            }
        }
        if !admitted {
            return ControlFlow::Continue(());
        }
        self.paint_form(&form, outer, emit)
    }

    fn paint_form(
        &mut self,
        form: &Form,
        outer: Option<ObjectId>,
        emit: &mut Emit<'_>,
    ) -> ControlFlow<()> {
        self.forms_painted += 1;
        let Some(ops) = &form.ops else {
            return ControlFlow::Continue(());
        };

        emit(in_form("q", Vec::new(), outer))?;
        if form.matrix != [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] {
            emit(in_form(
                "cm",
                form.matrix.map(PdfValue::Real).to_vec(),
                outer,
            ))?;
        }
        if let Some(b) = form.bbox {
            let rect = [b.llx, b.lly, b.width(), b.height()]
                .map(PdfValue::Real)
                .to_vec();
            for (operator, operands) in [("re", rect), ("W", Vec::new()), ("n", Vec::new())] {
                emit(in_form(operator, operands, outer))?;
            }
        }

        // A hidden group composites nothing.
        let group = form.group.filter(|_| !self.hidden);
        if let Some(group) = group {
            let flags = [(group.isolated, "I"), (group.knockout, "K")]
                .into_iter()
                .filter(|(set, _)| *set)
                .map(|(_, key)| PdfValue::Name(key.as_bytes().to_vec()))
                .collect();
            emit(in_form(BEGIN_GROUP, flags, outer))?;
        }
        self.path.push(form.id);
        let painted = self.paint(ops, Some(form.id), emit);
        self.path.pop();
        painted?;
        if group.is_some() {
            emit(in_form(END_GROUP, Vec::new(), outer))?;
        }

        emit(in_form("Q", Vec::new(), outer))
    }
}

/// An operator placing or bracketing a form, in the scope of the content that paints it.
fn in_form(operator: &'static str, operands: Vec<PdfValue>, outer: Option<ObjectId>) -> ContentOp {
    let mut op = ContentOp::new(operator, operands);
    op.form = outer;
    op
}
