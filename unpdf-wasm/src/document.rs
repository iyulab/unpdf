use crate::RenderOptions;
use unpdf::render::JsonFormat;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct PdfDocument {
    #[allow(dead_code)]
    pub(crate) inner: unpdf::Document,
}

#[wasm_bindgen]
impl PdfDocument {
    #[wasm_bindgen(js_name = fromBytes)]
    pub fn from_bytes(data: &[u8]) -> Result<PdfDocument, JsValue> {
        unpdf::parse_bytes(data)
            .map(|inner| PdfDocument { inner })
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    #[wasm_bindgen(js_name = toMarkdown)]
    pub fn to_markdown(&self) -> Result<String, JsValue> {
        self.to_markdown_with_options(&RenderOptions::default())
    }

    /// The Markdown as `opts` asks for it, with a marker before each page for example.
    #[wasm_bindgen(js_name = toMarkdownWithOptions)]
    pub fn to_markdown_with_options(&self, opts: &RenderOptions) -> Result<String, JsValue> {
        unpdf::render::to_markdown(&self.inner, &opts.inner)
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    #[wasm_bindgen(js_name = toText)]
    pub fn to_text(&self) -> Result<String, JsValue> {
        let opts = unpdf::RenderOptions::default();
        unpdf::render::to_text(&self.inner, &opts).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    #[wasm_bindgen(js_name = toJson)]
    pub fn to_json(&self) -> Result<String, JsValue> {
        unpdf::render::to_json(&self.inner, JsonFormat::Compact)
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    #[wasm_bindgen(js_name = pageCount)]
    pub fn page_count(&self) -> u32 {
        self.inner.page_count()
    }

    pub fn metadata(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.inner.metadata).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// What the output leaves out, as a JSON array of
    /// `{"reason","unit","count","lost","option"}`: text in layers the document leaves off or
    /// outside the page, page numbers, and what could not be read: fonts, damaged content,
    /// images in an unsupported form. `lost` is true where the document shows it and it could
    /// not be read.
    pub fn omissions(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.inner.omissions())
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Extraction diagnostics as a JSON string, mirroring the other bindings.
    ///
    /// `pagesIncomplete` is the field to check before indexing the result: a damaged
    /// PDF parses successfully over a short page set, and a page that never arrived
    /// is otherwise indistinguishable from a page that never existed.
    #[wasm_bindgen(js_name = extractionQuality)]
    pub fn extraction_quality(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.inner.extraction_quality)
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_node_experimental);

    const MINIMAL_PDF: &[u8] = b"%PDF-1.4\n\
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/MediaBox[0 0 612 792]>>endobj\n\
xref\n\
0 4\n\
0000000000 65535 f \n\
0000000009 00000 n \n\
0000000052 00000 n \n\
0000000101 00000 n \n\
trailer<</Size 4/Root 1 0 R>>\n\
startxref\n\
151\n\
%%EOF";

    #[wasm_bindgen_test]
    fn test_page_count() {
        let doc = PdfDocument::from_bytes(MINIMAL_PDF).unwrap();
        assert_eq!(doc.page_count(), 1);
    }

    #[wasm_bindgen_test]
    fn test_to_text_returns_string() {
        let doc = PdfDocument::from_bytes(MINIMAL_PDF).unwrap();
        let text = doc.to_text().unwrap();
        // Any string is valid (empty PDF has no text content)
        let _ = text;
    }

    #[wasm_bindgen_test]
    fn test_to_markdown_returns_string() {
        let doc = PdfDocument::from_bytes(MINIMAL_PDF).unwrap();
        let md = doc.to_markdown().unwrap();
        let _ = md;
    }

    #[wasm_bindgen_test]
    fn test_page_markers_are_written_where_asked_for() {
        let doc = PdfDocument::from_bytes(MINIMAL_PDF).unwrap();
        let marked = |opts: &RenderOptions| {
            let md = doc.to_markdown_with_options(opts).unwrap();
            md.contains("<!-- page 1 -->")
        };
        assert!(marked(&RenderOptions::new().with_page_markers(true)));
        assert!(!marked(&RenderOptions::new()));
        assert!(!doc.to_markdown().unwrap().contains("<!--"));
    }

    #[wasm_bindgen_test]
    fn test_to_json_is_valid_json() {
        let doc = PdfDocument::from_bytes(MINIMAL_PDF).unwrap();
        let json = doc.to_json().unwrap();
        let trimmed = json.trim();
        assert!(trimmed.starts_with('{') || trimmed.starts_with('['));
    }

    #[wasm_bindgen_test]
    fn test_extraction_quality_reports_intact_document() {
        let doc = PdfDocument::from_bytes(MINIMAL_PDF).unwrap();
        let json = doc.extraction_quality().unwrap();
        // An intact document must not claim damage — the field has to be present and
        // false, not merely absent.
        assert!(
            json.contains("\"pages_incomplete\":false"),
            "quality JSON should report an intact page set: {json}"
        );
    }

    #[wasm_bindgen_test]
    fn test_invalid_bytes_returns_error() {
        let result = PdfDocument::from_bytes(b"not a pdf");
        assert!(result.is_err());
    }
}
