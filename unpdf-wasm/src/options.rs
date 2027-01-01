use unpdf::render::{PageMarkerStyle, PageSelection, TableFallback};
use unpdf::CleanupPreset;
use wasm_bindgen::prelude::*;

#[derive(Default)]
#[wasm_bindgen]
pub struct ParseOptions {
    #[allow(dead_code)]
    pub(crate) inner: unpdf::ParseOptions,
}

#[wasm_bindgen]
impl ParseOptions {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn lenient(mut self) -> Self {
        self.inner = self.inner.lenient();
        self
    }

    #[wasm_bindgen(js_name = withPassword)]
    pub fn with_password(mut self, password: &str) -> Self {
        self.inner = self.inner.with_password(password);
        self
    }

    /// Read pages `from` to `to`, counted from 1. Throws where one is no whole number a page can
    /// have: JavaScript would hand over 4294967297 as 1 and 1.5 as 1, and other pages be read.
    #[wasm_bindgen(js_name = withPages)]
    pub fn with_pages(mut self, from: f64, to: f64) -> Result<ParseOptions, JsValue> {
        let page = |n: f64| {
            page_number(n).ok_or_else(|| JsValue::from_str(&format!("invalid page number: {n}")))
        };
        self.inner = self
            .inner
            .with_pages(PageSelection::Range(page(from)?..=page(to)?));
        Ok(self)
    }

    /// Enable or disable resource (embedded image) extraction. Off by default —
    /// large PDFs loading every embedded image into memory is the largest peak-
    /// memory vector in this library. See `withMinImageDimension` to also tune
    /// which images count.
    #[wasm_bindgen(js_name = withResources)]
    pub fn with_resources(mut self, extract: bool) -> Self {
        self.inner = self.inner.with_resources(extract);
        self
    }

    /// Leave a page's running heads and feet (a title, volume or date in the top and bottom
    /// margin) out of the text, judged from that page's own layout; a footnote is kept. Off by
    /// default. It is for a pipeline that handles one page at a time, and costs accuracy on
    /// documents whose reference keeps the running heads.
    #[wasm_bindgen(js_name = withOmitRunningHeads)]
    pub fn with_omit_running_heads(mut self, enabled: bool) -> Self {
        self.inner = self.inner.with_omit_running_heads(enabled);
        self
    }

    /// Keep a number at the top or foot of a page, with text on its line, that no other page of
    /// the document confirms as a page number: the total of a one-page invoice, set as a running
    /// foot and its page number are. Off by default.
    #[wasm_bindgen(js_name = withUnconfirmedPageNumbers)]
    pub fn with_unconfirmed_page_numbers(mut self, keep: bool) -> Self {
        self.inner = self.inner.with_unconfirmed_page_numbers(keep);
        self
    }

    /// Leave out text a viewer does not show: invisible, transparent, in the color of its
    /// background, painted over, or too small to read. The text layer of a scan or of an image on
    /// the page is kept. Off by default.
    #[wasm_bindgen(js_name = withOmitUnseenText)]
    pub fn with_omit_unseen_text(mut self, enabled: bool) -> Self {
        self.inner = self.inner.with_omit_unseen_text(enabled);
        self
    }

    /// Read the layers (optional content) the document leaves off as if they were on. Off by
    /// default: a viewer does not show them when it opens the file.
    #[wasm_bindgen(js_name = withHiddenLayers)]
    pub fn with_hidden_layers(mut self, include: bool) -> Self {
        self.inner = self.inner.with_hidden_layers(include);
        self
    }

    /// Minimum pixel width/height for an extracted image to be kept — images
    /// below this on either axis are dropped as decorative (logos, rule lines,
    /// tracking pixels). Default 64; `0` keeps every image regardless of size.
    #[wasm_bindgen(js_name = withMinImageDimension)]
    pub fn with_min_image_dimension(mut self, min_px: u32) -> Self {
        self.inner = self.inner.with_min_image_dimension(min_px);
        self
    }
}

/// How `PdfDocument.toMarkdownWithOptions` writes the Markdown. With none of these set it is what
/// `toMarkdown` gives.
#[derive(Default)]
#[wasm_bindgen]
pub struct RenderOptions {
    pub(crate) inner: unpdf::RenderOptions,
}

#[wasm_bindgen]
impl RenderOptions {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Write `<!-- page N -->` before the content of each page. Off by default.
    #[wasm_bindgen(js_name = withPageMarkers)]
    pub fn with_page_markers(mut self, enabled: bool) -> Self {
        self.inner.page_markers = if enabled {
            PageMarkerStyle::Comment
        } else {
            PageMarkerStyle::None
        };
        self
    }

    /// How a table with merged cells, which Markdown cannot express, is written: `"markdown"`
    /// (the default; a merged cell's text in the first position it covers), `"html"` (with
    /// `rowspan` and `colspan`, and for a header of several rows too) or `"repeat"` (the text in every position it covers). Throws on
    /// another name.
    #[wasm_bindgen(js_name = withTableFallback)]
    pub fn with_table_fallback(mut self, fallback: &str) -> Result<RenderOptions, JsValue> {
        self.inner.table_fallback =
            table_fallback(fallback).ok_or_else(|| unknown("table fallback", fallback))?;
        Ok(self)
    }

    /// Start with a YAML front matter of the document's metadata. Off by default.
    #[wasm_bindgen(js_name = withFrontmatter)]
    pub fn with_frontmatter(mut self, include: bool) -> Self {
        self.inner = self.inner.with_frontmatter(include);
        self
    }

    /// The deepest heading level written, 1 to 6; deeper headings take it. 6 by default. Throws on
    /// another number.
    #[wasm_bindgen(js_name = withMaxHeadingLevel)]
    pub fn with_max_heading_level(mut self, level: f64) -> Result<RenderOptions, JsValue> {
        self.inner.max_heading_level =
            heading_level(level).ok_or_else(|| unknown("heading level", &level.to_string()))?;
        Ok(self)
    }

    /// Keep the line breaks inside paragraphs. Off by default: the lines are joined.
    #[wasm_bindgen(js_name = withLineBreaks)]
    pub fn with_line_breaks(mut self, preserve: bool) -> Self {
        self.inner = self.inner.with_line_breaks(preserve);
        self
    }

    /// The cleanup run over the output: `"none"`, `"minimal"`, `"standard"` (the default) or
    /// `"aggressive"`. Throws on another name.
    #[wasm_bindgen(js_name = withCleanup)]
    pub fn with_cleanup(mut self, preset: &str) -> Result<RenderOptions, JsValue> {
        self.inner = match cleanup_preset(preset).ok_or_else(|| unknown("cleanup", preset))? {
            Some(preset) => self.inner.with_cleanup_preset(preset),
            None => self.inner.without_cleanup(),
        };
        Ok(self)
    }
}

fn unknown(what: &str, value: &str) -> JsValue {
    JsValue::from_str(&format!("invalid {what}: {value}"))
}

fn table_fallback(name: &str) -> Option<TableFallback> {
    match name {
        "markdown" => Some(TableFallback::Markdown),
        "html" => Some(TableFallback::Html),
        "repeat" => Some(TableFallback::Repeat),
        _ => None,
    }
}

/// The preset `name` stands for, `Some(None)` for no cleanup at all.
fn cleanup_preset(name: &str) -> Option<Option<CleanupPreset>> {
    match name {
        "none" => Some(None),
        "minimal" => Some(Some(CleanupPreset::Minimal)),
        "standard" => Some(Some(CleanupPreset::Standard)),
        "aggressive" => Some(Some(CleanupPreset::Aggressive)),
        _ => None,
    }
}

fn heading_level(n: f64) -> Option<u8> {
    (n.fract() == 0.0 && (1.0..=6.0).contains(&n)).then_some(n as u8)
}

/// `n` as a page number, or `None` where it is not a whole number a `u32` holds.
fn page_number(n: f64) -> Option<u32> {
    (n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&n)).then_some(n as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_node_experimental);

    #[wasm_bindgen_test]
    fn test_parse_options_new() {
        let opts = ParseOptions::new();
        assert!(matches!(
            opts.inner.error_mode,
            unpdf::parser::ErrorMode::Lenient
        ));
    }

    #[wasm_bindgen_test]
    fn test_parse_options_with_password() {
        let opts = ParseOptions::new().with_password("test");
        assert_eq!(opts.inner.password, Some("test".to_string()));
    }

    #[wasm_bindgen_test]
    fn test_parse_options_pages() {
        let opts = ParseOptions::new().with_pages(1.0, 3.0).unwrap();
        assert!(matches!(
            opts.inner.pages,
            unpdf::render::PageSelection::Range(_)
        ));
        assert!(ParseOptions::new().with_pages(1.0, 4294967297.0).is_err());
    }

    #[test]
    fn a_page_number_is_a_whole_number_a_page_can_have() {
        assert_eq!(page_number(7.0), Some(7));
        assert_eq!(page_number(4294967295.0), Some(u32::MAX));
        for n in [
            4294967296.0,
            4294967297.0,
            -1.0,
            1.5,
            f64::NAN,
            f64::INFINITY,
        ] {
            assert_eq!(page_number(n), None, "{n}");
        }
    }

    #[test]
    fn render_options_take_the_names_and_levels_there_are() {
        assert_eq!(table_fallback("markdown"), Some(TableFallback::Markdown));
        assert_eq!(table_fallback("html"), Some(TableFallback::Html));
        assert_eq!(table_fallback("repeat"), Some(TableFallback::Repeat));
        assert_eq!(table_fallback("HTML"), None);
        assert_eq!(cleanup_preset("none"), Some(None));
        assert!(matches!(
            cleanup_preset("aggressive"),
            Some(Some(CleanupPreset::Aggressive))
        ));
        assert_eq!(cleanup_preset(""), None);
        assert_eq!(heading_level(1.0), Some(1));
        assert_eq!(heading_level(6.0), Some(6));
        for n in [0.0, 7.0, 2.5, 257.0, f64::NAN] {
            assert_eq!(heading_level(n), None, "{n}");
        }
    }

    #[wasm_bindgen_test]
    fn test_render_options_throw_on_a_value_there_is_not() {
        assert!(RenderOptions::new().with_table_fallback("xml").is_err());
        assert!(RenderOptions::new().with_max_heading_level(7.0).is_err());
        assert!(RenderOptions::new().with_cleanup("some").is_err());
    }

    #[wasm_bindgen_test]
    fn test_parse_options_with_omit_running_heads() {
        assert!(!ParseOptions::new().inner.omit_running_heads);
        let opts = ParseOptions::new().with_omit_running_heads(true);
        assert!(opts.inner.omit_running_heads);
    }

    #[test]
    fn test_parse_options_with_unconfirmed_page_numbers() {
        assert!(!ParseOptions::new().inner.keep_unconfirmed_page_numbers);
        let opts = ParseOptions::new().with_unconfirmed_page_numbers(true);
        assert!(opts.inner.keep_unconfirmed_page_numbers);
    }

    #[test]
    fn test_parse_options_with_omit_unseen_text() {
        assert!(!ParseOptions::new().inner.omit_unseen_text);
        let opts = ParseOptions::new().with_omit_unseen_text(true);
        assert!(opts.inner.omit_unseen_text);
    }

    #[test]
    fn test_parse_options_with_hidden_layers() {
        assert!(!ParseOptions::new().inner.include_hidden_layers);
        let opts = ParseOptions::new().with_hidden_layers(true);
        assert!(opts.inner.include_hidden_layers);
    }

    #[wasm_bindgen_test]
    fn test_parse_options_with_resources() {
        let opts = ParseOptions::new().with_resources(true);
        assert!(opts.inner.extract_resources);
    }

    #[wasm_bindgen_test]
    fn test_parse_options_with_min_image_dimension() {
        let opts = ParseOptions::new().with_min_image_dimension(0);
        assert_eq!(opts.inner.min_image_dimension, 0);
    }
}
