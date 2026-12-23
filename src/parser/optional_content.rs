//! Optional content (ISO 32000-1 §8.11): the layers a document shows and hides.
//!
//! Content marked `/OC`, and an XObject or annotation with an `/OC` entry, belongs to an
//! optional content group (a layer) or to a membership dictionary that combines several. The
//! document's default configuration (`/OCProperties /D`) says which groups a viewer shows when
//! it opens the file; content of a group that is off is not painted.
//!
//! A group whose usage says it is off for viewing (`/Usage /View /ViewState /OFF`) is taken as
//! off even where the configuration has no `/AS` entry to apply that usage by, which §8.11.4.5
//! asks for: MuPDF, PDFium and pdf.js all hide it. The other way round -- a group the
//! configuration turns off and whose usage says on -- needs the `/AS` entry.

use std::collections::HashSet;

use super::backend::ObjectId;
use super::raw::tokenizer::{dict_get, PdfDict, PdfObject};
use super::raw::RawDocument;

/// How deep a visibility expression (`/VE`) is followed.
const MAX_EXPRESSION_DEPTH: usize = 16;

/// The most operands one membership dictionary's groups or expression may have examined:
/// arrays that share their operands multiply.
const MAX_EXAMINED: usize = 4096;

/// The optional content groups a document's default configuration leaves off.
#[derive(Debug, Default)]
pub(crate) struct HiddenLayers {
    off: HashSet<ObjectId>,
}

impl HiddenLayers {
    /// Read `doc`'s default configuration. A document without one hides nothing.
    pub(crate) fn read(doc: &RawDocument) -> Self {
        let Some(properties) = doc
            .catalog()
            .ok()
            .and_then(|catalog| dict_get(catalog, b"OCProperties"))
            .and_then(|properties| doc.resolve(properties).as_dict())
        else {
            return Self::default();
        };
        let Some(config) =
            dict_get(properties, b"D").and_then(|config| doc.resolve(config).as_dict())
        else {
            return Self::default();
        };
        let on = references(doc, config, b"ON");
        let off = references(doc, config, b"OFF");
        let applied = usage_applied_for_viewing(doc, config);
        let base_off = doc.dict_name(config, b"BaseState") == Some(b"OFF".as_slice());

        // A group is one `/OCGs` lists; one only `/OFF` names is a group all the same.
        let mut groups = references(doc, properties, b"OCGs");
        groups.extend(&off);
        let hidden = |id: &ObjectId| {
            let Some(group) = doc.get_object(*id).and_then(|g| doc.resolve(g).as_dict()) else {
                return false;
            };
            if !is_for_viewing(doc, group) {
                return false;
            }
            // `/ON` and `/OFF` are applied to the base state in that order.
            let configured_off = off.contains(id) || (base_off && !on.contains(id));
            match view_state(doc, group) {
                Some(false) => true,
                Some(true) if applied.contains(id) => false,
                _ => configured_off,
            }
        };
        Self {
            off: groups.into_iter().filter(|id| hidden(id)).collect(),
        }
    }

    /// Whether content whose `/OC` is `value` is not shown.
    pub(crate) fn hides(&self, doc: &RawDocument, value: &PdfObject) -> bool {
        let Some(dict) = doc.resolve(value).as_dict() else {
            return false;
        };
        if doc.dict_name(dict, b"Type") != Some(b"OCMD".as_slice()) {
            return self.is_off(value);
        }
        let mut examined = 0;
        if let Some(expression) =
            dict_get(dict, b"VE").and_then(|expression| doc.resolve(expression).as_array())
        {
            if let Some(shown) = self.evaluate(doc, expression, 0, &mut examined) {
                return !shown;
            }
        }
        let Some(groups) = dict_get(dict, b"OCGs") else {
            return false;
        };
        let states: Vec<bool> = match doc.resolve(groups) {
            PdfObject::Array(groups) => groups
                .iter()
                .take(MAX_EXAMINED)
                .filter(|group| doc.resolve(group).as_dict().is_some())
                .map(|group| !self.is_off(group))
                .collect(),
            PdfObject::Dict(_) => vec![!self.is_off(groups)],
            _ => Vec::new(),
        };
        if states.is_empty() {
            return false;
        }
        let shown = match doc.dict_name(dict, b"P") {
            Some(b"AllOn") => states.iter().all(|on| *on),
            Some(b"AnyOff") => states.iter().any(|on| !on),
            Some(b"AllOff") => states.iter().all(|on| !on),
            _ => states.iter().any(|on| *on),
        };
        !shown
    }

    fn is_off(&self, group: &PdfObject) -> bool {
        group
            .as_reference()
            .is_some_and(|id| self.off.contains(&id))
    }

    /// The value of a visibility expression, `None` when it is not one.
    fn evaluate(
        &self,
        doc: &RawDocument,
        expression: &[PdfObject],
        depth: usize,
        examined: &mut usize,
    ) -> Option<bool> {
        if depth >= MAX_EXPRESSION_DEPTH {
            return None;
        }
        let (operator, operands) = expression.split_first()?;
        let mut values = Vec::new();
        for operand in operands {
            *examined += 1;
            if *examined > MAX_EXAMINED {
                return None;
            }
            match doc.resolve(operand) {
                PdfObject::Array(nested) => {
                    values.push(self.evaluate(doc, nested, depth + 1, examined)?);
                }
                PdfObject::Dict(_) => values.push(!self.is_off(operand)),
                _ => {}
            }
        }
        match doc.resolve(operator).as_name()? {
            b"And" => Some(values.iter().all(|on| *on)),
            b"Or" => Some(values.iter().any(|on| *on)),
            b"Not" => values.first().map(|on| !on),
            _ => None,
        }
    }
}

/// The references `dict`'s array `key` holds.
fn references(doc: &RawDocument, dict: &PdfDict, key: &[u8]) -> HashSet<ObjectId> {
    dict_get(dict, key)
        .and_then(|value| doc.resolve(value).as_array())
        .unwrap_or(&[])
        .iter()
        .filter_map(PdfObject::as_reference)
        .collect()
}

/// The groups a usage application dictionary (`/AS`) for the event `View` applies the `View`
/// usage of.
fn usage_applied_for_viewing(doc: &RawDocument, config: &PdfDict) -> HashSet<ObjectId> {
    let mut applied = HashSet::new();
    let entries = dict_get(config, b"AS")
        .and_then(|entries| doc.resolve(entries).as_array())
        .unwrap_or(&[]);
    for entry in entries {
        let Some(entry) = doc.resolve(entry).as_dict() else {
            continue;
        };
        if doc.dict_name(entry, b"Event") == Some(b"View".as_slice())
            && names(doc, entry, b"Category").contains(&b"View".as_slice())
        {
            applied.extend(references(doc, entry, b"OCGs"));
        }
    }
    applied
}

/// Whether the group's intent is viewing: one meant only for its author's `/Design` has no
/// effect on what is shown (§8.11.2.1).
fn is_for_viewing(doc: &RawDocument, group: &PdfDict) -> bool {
    let intents = names(doc, group, b"Intent");
    intents.is_empty()
        || intents
            .iter()
            .any(|intent| matches!(*intent, b"View" | b"All"))
}

/// `/Usage /View /ViewState`: whether the group should be on in a viewer.
fn view_state(doc: &RawDocument, group: &PdfDict) -> Option<bool> {
    let usage = doc.resolve(dict_get(group, b"Usage")?).as_dict()?;
    let view = doc.resolve(dict_get(usage, b"View")?).as_dict()?;
    match doc.dict_name(view, b"ViewState")? {
        b"ON" => Some(true),
        b"OFF" => Some(false),
        _ => None,
    }
}

/// The names `dict`'s entry `key` gives, as one name or an array of them.
fn names<'d>(doc: &'d RawDocument, dict: &'d PdfDict, key: &[u8]) -> Vec<&'d [u8]> {
    match dict_get(dict, key).map(|value| doc.resolve(value)) {
        Some(PdfObject::Array(names)) => names
            .iter()
            .filter_map(|name| doc.resolve(name).as_name())
            .collect(),
        Some(PdfObject::Name(name)) => vec![name.as_slice()],
        _ => Vec::new(),
    }
}
