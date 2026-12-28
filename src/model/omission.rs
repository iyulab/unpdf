//! What the output of a document leaves out, in the shape every parser of this family reports it.

use serde::{Deserialize, Serialize};

use super::Document;

/// Something the document holds and its output does not.
///
/// Counts in different units do not add up. An empty list means that nothing is known to be missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Omission {
    /// Why it is left out.
    pub reason: OmissionReason,
    /// What `count` counts.
    pub unit: OmissionUnit,
    /// How much of it; never 0.
    pub count: usize,
    /// Whether the document shows it and it could not be read, so that the output is incomplete.
    /// `false` for what is left out on purpose.
    pub lost: bool,
    /// The option that decides whether it is left out, when there is one.
    pub option: Option<String>,
}

/// Why something is left out. Serialized as a stable `snake_case` string; treat a value you do not
/// know as a generic "left out".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum OmissionReason {
    /// In a layer the document leaves off.
    Hidden,
    /// Outside the page box or the clipping path.
    OutOfView,
    /// A page number, or a running head or foot that was asked to be left out.
    PageFurniture,
    /// Its codes could not be turned into characters.
    Unreadable,
    /// The file is damaged there.
    Damaged,
    /// In a form this crate does not read.
    Unsupported,
}

/// What an [`Omission`] counts. Serialized as a stable `snake_case` string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum OmissionUnit {
    /// Characters, white space aside.
    Characters,
    /// Strings the page draws.
    TextRuns,
    /// Images.
    Images,
    /// Pages.
    Pages,
    /// Content streams of pages and forms.
    ContentStreams,
    /// Nodes of the page tree: one can stand for one page or for many.
    PageTreeNodes,
}

impl Document {
    /// What the output leaves out of the pages that were read: see [`Omission`].
    ///
    /// A summary. The pages say more: [`Page::unreadable_fonts`](super::Page::unreadable_fonts),
    /// [`Page::omitted_page_numbers`](super::Page::omitted_page_numbers).
    pub fn omissions(&self) -> Vec<Omission> {
        use OmissionReason::*;
        use OmissionUnit::*;
        let pages = |count: fn(&super::Page) -> u32| -> usize {
            self.pages.iter().map(|page| count(page) as usize).sum()
        };
        let quality = &self.extraction_quality;
        [
            (
                Hidden,
                Characters,
                pages(|p| p.hidden_layer_text_chars),
                Some("include_hidden_layers"),
            ),
            (OutOfView, TextRuns, pages(|p| p.clipped_text_runs), None),
            (
                PageFurniture,
                Characters,
                pages(|p| p.omitted_page_number_chars),
                None,
            ),
            (Unreadable, TextRuns, quality.suppressed_text_runs, None),
            (
                Unreadable,
                Pages,
                quality.suppressed_ocr_pages,
                Some("suppress_low_confidence_ocr"),
            ),
            (
                Damaged,
                ContentStreams,
                quality.undecodable_content_streams,
                None,
            ),
            (Damaged, PageTreeNodes, quality.unresolved_page_nodes, None),
            (Unsupported, Images, quality.unsupported_image_count, None),
        ]
        .into_iter()
        .filter(|&(_, _, count, _)| count > 0)
        .map(|(reason, unit, count, option)| Omission {
            reason,
            unit,
            count,
            lost: matches!(reason, Unreadable | Damaged | Unsupported),
            option: option.map(str::to_string),
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::Page;
    use super::*;

    #[test]
    fn every_loss_has_a_line_and_nothing_else_does() {
        let mut doc = Document::new();
        doc.pages = vec![Page::new(1, 100.0, 100.0), Page::new(2, 100.0, 100.0)];
        assert_eq!(doc.omissions(), []);

        doc.pages[0].hidden_layer_text_chars = 3;
        doc.pages[1].hidden_layer_text_chars = 4;
        doc.pages[0].clipped_text_runs = 1;
        doc.pages[1].omitted_page_number_chars = 2;
        doc.extraction_quality.suppressed_text_runs = 5;
        doc.extraction_quality.suppressed_ocr_pages = 6;
        doc.extraction_quality.undecodable_content_streams = 7;
        doc.extraction_quality.unresolved_page_nodes = 8;
        doc.extraction_quality.unsupported_image_count = 9;
        let line = |reason: &str, unit: &str, count: usize, lost: bool, option: Option<&str>| serde_json::json!({"reason": reason, "unit": unit, "count": count, "lost": lost, "option": option});
        assert_eq!(
            serde_json::to_value(doc.omissions()).unwrap(),
            serde_json::json!([
                line(
                    "hidden",
                    "characters",
                    7,
                    false,
                    Some("include_hidden_layers")
                ),
                line("out_of_view", "text_runs", 1, false, None),
                line("page_furniture", "characters", 2, false, None),
                line("unreadable", "text_runs", 5, true, None),
                line(
                    "unreadable",
                    "pages",
                    6,
                    true,
                    Some("suppress_low_confidence_ocr")
                ),
                line("damaged", "content_streams", 7, true, None),
                line("damaged", "page_tree_nodes", 8, true, None),
                line("unsupported", "images", 9, true, None),
            ])
        );
    }
}
