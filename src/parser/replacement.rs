//! Replacement text: the `/ActualText` of a marked-content sequence (ISO 32000-1 §14.9.4), what
//! the glyphs painted in it say.
//!
//! A font's `/ToUnicode` maps one glyph to text. Where shaping leaves no such glyph -- a vowel
//! sign drawn before the consonant it follows, a cluster set as three glyphs of which none is a
//! letter -- producers write the text of the cluster around it instead.

use super::backend::{
    sanitize_text_string, ContentOp, ObjectId, PdfBackend, PdfValue, ResourceScope,
};
use super::bidi::{contains_rtl, reorder_bidi};
use super::layout::{attach_word_space, TextSpan};

/// The replacement text `op`, a `BDC`, gives what is painted in it, in its own property list or
/// in the one it names -- only text that shows something. Layout programs also mark what they set
/// for a tab, a fixed space or a hyphen at a line's end; those are read from the page as they are.
pub(crate) fn replacement_text(
    backend: &dyn PdfBackend,
    scope: ResourceScope,
    op: &ContentOp,
) -> Option<String> {
    let text = match &*op.operands {
        // The keys and values of a property list written out follow its tag one after another.
        [PdfValue::Name(_), entries @ ..] if entries.len() > 1 => {
            entries.windows(2).find_map(|pair| match pair {
                [PdfValue::Name(key), PdfValue::Str(value)] if key == b"ActualText" => {
                    Some(sanitize_text_string(value))
                }
                _ => None,
            })?
        }
        [PdfValue::Name(_), PdfValue::Name(name)] => backend.replacement_text(scope, name)?,
        _ => return None,
    };
    let shows = |c: char| {
        !c.is_whitespace()
            && !c.is_control()
            && !matches!(
                c,
                '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}'
            )
    };
    if !text.chars().any(shows) {
        return None;
    }
    // Text read right to left is held in the order it is painted, until its line is whole.
    Some(match contains_rtl(&text) {
        true => reorder_bidi(&text),
        false => text,
    })
}

/// The marked-content sequences open at a point of a page's operators, and the outermost one
/// whose glyphs a text stands for.
pub(crate) struct Replacements<S> {
    /// The form each open sequence began in: one never reaches out of its content stream.
    open: Vec<Option<ObjectId>>,
    current: Option<Current<S>>,
}

struct Current<S> {
    /// How many sequences were open around it.
    depth: usize,
    text: String,
    /// The number of the page's runs before its first.
    first: usize,
    /// What the caller counted up to it.
    before: S,
}

impl<S> Replacements<S> {
    pub fn new() -> Self {
        Self {
            open: Vec::new(),
            current: None,
        }
    }

    /// Whether what is painted now stands in a sequence with a text of its own.
    pub fn is_open(&self) -> bool {
        self.current.is_some()
    }

    /// Follow `op`, a `BMC` or `BDC`, after `runs` runs. A sequence within one that has a text is
    /// part of what that text stands for.
    pub fn begin(
        &mut self,
        backend: &dyn PdfBackend,
        scope: ResourceScope,
        op: &ContentOp,
        runs: usize,
        before: impl FnOnce() -> S,
    ) {
        if self.current.is_none() && op.operator == "BDC" {
            if let Some(text) = replacement_text(backend, scope, op) {
                self.current = Some(Current {
                    depth: self.open.len(),
                    text,
                    first: runs,
                    before: before(),
                });
            }
        }
        self.open.push(op.form);
    }

    /// Follow `op`, an `EMC`: when it ends the sequence a text stands for, put the text in the
    /// place of the runs painted in it and return what was counted before them.
    pub fn end(&mut self, op: &ContentOp, spans: &mut Vec<TextSpan>) -> Option<S> {
        // Sequences a form left open ended with it.
        let at = self.open.iter().rposition(|form| *form == op.form)?;
        self.open.truncate(at);
        let current = self.current.take_if(|current| current.depth >= at)?;
        // The form that opened it ended without closing it: where the text ends is not known.
        if current.depth > at || current.first >= spans.len() {
            return None;
        }
        let painted = spans.split_off(current.first);
        // Nothing but spaces was painted: a list's marker given again for the room after it.
        let is_space = |span: &TextSpan| !span.text.is_empty() && span.text.trim().is_empty();
        if painted.iter().all(is_space) {
            for space in painted {
                let width = space.width_measured.then_some(space.width);
                attach_word_space(
                    spans,
                    (space.x, space.y),
                    space.font_size,
                    width,
                    space.direction,
                );
            }
            return None;
        }
        spans.extend(replaced(painted, current.text));
        Some(current.before)
    }
}

/// One run that says `text` where `painted` stand: as long as they reach along the line of the
/// first that has a width, set as that one is.
fn replaced(painted: Vec<TextSpan>, text: String) -> Option<TextSpan> {
    let head = painted
        .iter()
        .position(|span| span.width > 0.0 && !span.text.is_empty())
        .or_else(|| painted.iter().position(|span| span.width > 0.0))
        .unwrap_or(0);
    let mut run = painted.get(head)?.clone();
    let [dx, dy] = run.direction;
    let (mut from, mut to) = (0f32, run.width);
    for span in &painted {
        let (x, y) = (span.x - run.x, span.y - run.y);
        // A piece on another line: the text is read where it begins.
        if span.direction != run.direction || (y * dx - x * dy).abs() > run.font_size {
            continue;
        }
        let along = x * dx + y * dy;
        from = from.min(along);
        to = to.max(along + span.width);
    }
    run.x += from * dx;
    run.y += from * dy;
    run.width = to - from;
    run.width_measured = painted.iter().all(|span| span.width_measured);
    run.ink_width =
        (run.width_measured && !text.ends_with(char::is_whitespace)).then_some(run.width);
    run.letter_spacing = 0.0;
    let link = painted.iter().find_map(|span| span.links.first());
    run.links = link
        .map(|link| super::link::TextLink {
            range: 0..text.len(),
            value: link.value.clone(),
        })
        .into_iter()
        .collect();
    run.text = text;
    Some(run)
}
