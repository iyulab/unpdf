use unpdf::render::PageSelection;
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

    #[wasm_bindgen_test]
    fn test_parse_options_with_omit_running_heads() {
        assert!(!ParseOptions::new().inner.omit_running_heads);
        let opts = ParseOptions::new().with_omit_running_heads(true);
        assert!(opts.inner.omit_running_heads);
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
