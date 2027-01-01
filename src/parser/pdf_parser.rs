//! PDF document parser.

use std::io::Read;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

#[cfg(not(target_arch = "wasm32"))]
use crate::detect::detect_format_from_path;
use crate::error::{Error, Result};
use crate::model::{
    Block, Document, InlineContent, ListInfo, OutlineItem, Page, Paragraph, Resource, ResourceType,
    TextRun, TextStyle,
};

use super::backend::{CodecParms, PdfBackend, RawBackend, RawXObject};
use super::heading_levels::{HeadingLevels, HeadingMark};
use super::options::{ErrorMode, ParseOptions};
use super::page_break::PageEnds;

/// PDF document parser.
pub struct PdfParser {
    backend: Box<dyn PdfBackend>,
    options: ParseOptions,
}

impl PdfParser {
    /// The size of page `page_num` (1-indexed) as [`render_page`](Self::render_page) paints
    /// `region` of it, `/Rotate` applied, without painting anything: what a caller needs to size
    /// a bitmap or choose a `dpi` before it renders. [`PageSize::pixels`] gives the pixels a
    /// `dpi` paints. Fails with [`Error::PageOutOfRange`] for a page the document does not have
    /// and [`Error::Render`] for a box too large for a finite size.
    ///
    /// [`PageSize::pixels`]: super::raster::PageSize::pixels
    #[cfg(feature = "raster")]
    pub fn page_size(
        &self,
        page_num: u32,
        region: super::raster::PageRegion,
    ) -> Result<super::raster::PageSize> {
        super::raster::page_size(&*self.backend, page_num, region)
    }

    /// Rasterize page `page_num` (1-indexed) — painted from the same content interpretation
    /// [`parse`](Self::parse) reads, so it is the same page. Anything the rasterizer cannot
    /// paint yet is counted in the result's `gaps`; the rest of the page is still painted.
    #[cfg(feature = "raster")]
    pub fn render_page(
        &self,
        page_num: u32,
        options: &super::raster::RasterOptions,
    ) -> Result<super::raster::RasteredPage> {
        self.render_page_with(page_num, options, &mut |_| {
            std::ops::ControlFlow::Continue(())
        })
    }

    /// [`render_page`](Self::render_page), charging `budget` before each step of painting an
    /// estimate of its work, in pixels and at least one, so a caller can bound a page's painting
    /// and stop it partway. The estimate counts chiefly the page's own pixels; one for each
    /// operator applied, in forms, tiling pattern cells, soft masks and Type 3 glyphs too, for
    /// each byte of a text string, and for each byte of the text, control characters included,
    /// a code whose glyph has no outline decodes to, the first time its font shows it; the
    /// pixels of the page a fill, stroke, glyph, shading or image covers and the edges walked
    /// for it; the dashes a dashed stroke lays; the bytes an image's filters gave and the
    /// samples its codec makes; the samples and stream bytes of each sampled function a color
    /// space, an image or a shading reads, before it reads them, the samples evaluating a
    /// shading's function reads, and those a tint transform reads to convert each color, each
    /// color of a shading and each pixel of an image, or each value a sample can take in an
    /// image of one colorant and at most 8 bits; the whole page for a clip and a soft mask; and
    /// the pixels of the clip's bounding box for a transparency group's layer and again for
    /// compositing it. When `budget` returns `Break`, painting stops before that
    /// step and this returns [`Error::RasterStopped`].
    #[cfg(feature = "raster")]
    pub fn render_page_with(
        &self,
        page_num: u32,
        options: &super::raster::RasterOptions,
        budget: &mut dyn FnMut(u64) -> std::ops::ControlFlow<()>,
    ) -> Result<super::raster::RasteredPage> {
        super::raster::render_page(&*self.backend, page_num, options, budget)
    }

    /// Open a PDF file.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        Self::open_with_options(path, ParseOptions::default())
    }

    /// Open a PDF file with custom options.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_with_options<P: AsRef<Path>>(path: P, options: ParseOptions) -> Result<Self> {
        let path = path.as_ref();

        // Verify it's a PDF
        detect_format_from_path(path)?;

        // Decryption is attempted inside RawDocument::load_with_password(): the empty
        // password first, then `options.password` if one was given. If we get here, the PDF
        // is usable (either not encrypted, or decrypted).
        let backend: Box<dyn PdfBackend> = Box::new(
            RawBackend::load_file_with_password(path, options.password.as_deref())?
                .with_hidden_layers(options.include_hidden_layers),
        );

        Ok(Self { backend, options })
    }

    /// Parse a PDF from bytes.
    pub fn from_bytes(data: &[u8]) -> Result<Self> {
        Self::from_bytes_with_options(data, ParseOptions::default())
    }

    /// Parse a PDF from bytes with custom options.
    pub fn from_bytes_with_options(data: &[u8], options: ParseOptions) -> Result<Self> {
        let backend: Box<dyn PdfBackend> = Box::new(
            RawBackend::load_bytes_with_password(data, options.password.as_deref())?
                .with_hidden_layers(options.include_hidden_layers),
        );
        Ok(Self { backend, options })
    }

    /// Parse a PDF from a reader.
    pub fn from_reader<R: Read>(reader: R) -> Result<Self> {
        Self::from_reader_with_options(reader, ParseOptions::default())
    }

    /// Parse a PDF from a reader with custom options.
    pub fn from_reader_with_options<R: Read>(reader: R, options: ParseOptions) -> Result<Self> {
        let backend: Box<dyn PdfBackend> = Box::new(
            RawBackend::load_reader_with_password(reader, options.password.as_deref())?
                .with_hidden_layers(options.include_hidden_layers),
        );
        Ok(Self { backend, options })
    }

    /// Parse the document and return a structured Document.
    ///
    /// Internally routes through the streaming pipeline (`run_stream`) with
    /// rayon parallel page parsing. The public signature is unchanged.
    pub fn parse(&self) -> Result<Document> {
        use std::ops::ControlFlow;

        use super::stream::{run_marked, PageStreamOptions, ParseEvent};

        let opts: PageStreamOptions = (&self.options).into();

        let mut document = Document::new();
        let mut err_out: Option<Error> = None;

        // The level of a heading is its rank in the document, known once every page is read.
        let mut levels = HeadingLevels::default();
        let mut marks: Vec<Vec<Option<HeadingMark>>> = Vec::new();

        let quality = run_marked(&*self.backend, &opts, |ev, page_marks| match ev {
            ParseEvent::DocumentStart {
                metadata,
                outline,
                form_fields,
                ..
            } => {
                document.metadata = metadata;
                document.outline = outline;
                document.form_fields = form_fields;
                ControlFlow::Continue(())
            }
            ParseEvent::PageParsed(page) => {
                levels.note(&page, &page_marks);
                document.add_page(page);
                marks.push(page_marks);
                ControlFlow::Continue(())
            }
            ParseEvent::PageFailed { page, error } => {
                log::warn!("page {} failed: {}", page, error);
                if self.options.error_mode == ErrorMode::Strict && err_out.is_none() {
                    err_out = Some(error);
                    return ControlFlow::Break(());
                }
                ControlFlow::Continue(())
            }
            ParseEvent::Progress { .. } | ParseEvent::DocumentEnd { .. } => {
                ControlFlow::Continue(())
            }
        })?;

        if let Some(e) = err_out {
            return Err(e);
        }

        for (page, marks) in document.pages.iter_mut().zip(&marks) {
            levels.settle(page, marks);
        }

        let mut final_q = quality;
        final_q.encrypted = document.metadata.encrypted;
        document.extraction_quality = final_q;

        // Before anything else looks at the resources -- the AI pass below most of all, since
        // it bills per image -- collapse entries whose bytes are identical. A shared logo would
        // otherwise be captioned once per page it appears on.
        if self.options.extract_resources {
            super::dedup::collapse_identical_resources(&mut document);
        }

        #[cfg(feature = "ai")]
        if let Some(ai_config) = &self.options.ai {
            crate::ai_wiring::apply(&mut document, ai_config);
            // `effective_extract_resources()` may have forced image-byte decoding
            // purely so the AI call above had bytes to send. If the caller never
            // asked for the resource inventory itself, drop it now — the IR changes
            // AI made (new Paragraph/Table blocks, filled alt_text) stay regardless,
            // only the raw byte inventory is scoped to `extract_resources`.
            if !self.options.extract_resources {
                for page in &mut document.pages {
                    page.images.clear();
                }
            }
        }

        Ok(document)
    }

    /// Get the number of pages.
    pub fn page_count(&self) -> u32 {
        self.backend.pages().len() as u32
    }

    /// Check if the document is encrypted.
    pub fn is_encrypted(&self) -> bool {
        self.backend.metadata().encrypted
    }

    /// Get PDF version.
    pub fn version(&self) -> String {
        self.backend.metadata().version
    }

    /// Stream pages in `page_num` ASC order via the provided callback.
    ///
    /// The callback receives `ParseEvent::DocumentStart`, then `PageParsed` /
    /// `PageFailed` / `Progress` events, and finally `DocumentEnd`. Return
    /// `ControlFlow::Break(())` from the callback to terminate early.
    ///
    /// Memory stays bounded because the pipeline consumes pages as the callback
    /// drains them — unlike [`PdfParser::parse`], the whole document is never
    /// materialized. Intended for very large PDFs.
    ///
    /// A heading's level is the rank of its size among the headings of the pages delivered so
    /// far, its own included. [`PdfParser::parse`] ranks it among those of the whole document,
    /// so the two differ on the pages before a document's largest title.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use std::ops::ControlFlow;
    /// use unpdf::{PdfParser, PageStreamOptions, ParseEvent};
    ///
    /// let parser = PdfParser::open("large.pdf")?;
    /// parser.for_each_page(PageStreamOptions::default(), |ev| {
    ///     if let ParseEvent::PageParsed(page) = ev {
    ///         println!("page {}: {} blocks", page.number, page.elements.len());
    ///     }
    ///     ControlFlow::Continue(())
    /// })?;
    /// # Ok::<(), unpdf::Error>(())
    /// ```
    pub fn for_each_page<F>(
        &self,
        opts: super::stream::PageStreamOptions,
        f: F,
    ) -> Result<crate::model::ExtractionQuality>
    where
        F: FnMut(super::stream::ParseEvent) -> std::ops::ControlFlow<()>,
    {
        super::stream::run_stream(&*self.backend, &opts, f)
    }
}

// ---------------------------------------------------------------------------
// Module-level free functions (backend-agnostic page parsing)
// ---------------------------------------------------------------------------

/// A page read by itself, with what is the document's to settle.
pub(crate) struct ParsedPage {
    pub page: Page,
    /// What the page knows of each of its elements as a heading ([`HeadingLevels`]).
    pub marks: Vec<Option<HeadingMark>>,
    pub ends: PageEnds,
}

/// Parse a single page without requiring `&PdfParser`. Enables per-page
/// parallel invocation in `run_stream`.
///
/// Beside the page come its headings, one entry per leading element of the page: their levels
/// are the document's to settle ([`HeadingLevels`]).
pub(crate) fn parse_single_page(
    backend: &dyn PdfBackend,
    page_num: u32,
    options: &ParseOptions,
    folios: &std::sync::Arc<super::numbering::Folios>,
) -> Result<ParsedPage> {
    let mut marks = Vec::new();
    let mut ends = PageEnds::default();
    let (width, height) = get_page_dimensions_fn(backend, page_num)?;
    let mut page = Page::new(page_num, width, height);
    if let Some(page_id) = backend.pages().get(&page_num) {
        page.rotation = backend.page_rotation(*page_id);
    }

    let mut image_placements = Vec::new();
    if options.extract_text {
        // One analyzer per page: the text paths below share its font statistics and
        // its record of whether an unreadable OCR layer was dropped.
        let mut analyzer = super::layout::LayoutAnalyzer::new(backend)
            .with_ocr_suppression(options.suppress_low_confidence_ocr)
            .with_running_head_omission(options.omit_running_heads)
            .with_unconfirmed_page_numbers(options.keep_unconfirmed_page_numbers)
            .with_unseen_text_omission(options.omit_unseen_text)
            .with_folios(folios.clone());

        let mut kept = Vec::new();
        let keep = options.keep_text_spans.then_some(&mut kept);
        match extract_page_with_tables_fn(&mut analyzer, page_num, keep) {
            Ok((blocks, at_ends)) if !blocks.is_empty() => {
                ends = at_ends;
                for (block, mark) in blocks {
                    page.add_block(block);
                    marks.push(mark);
                }
            }
            _ => {
                fallback_text_extraction_fn(&analyzer, &mut page, page_num, options)?;
            }
        }

        page.text_spans = kept;
        page.ocr_text_suppressed = analyzer.ocr_text_suppressed();
        page.suppressed_text_runs = analyzer.suppressed_text_runs();
        page.unreadable_fonts = analyzer.unreadable_fonts();
        page.damaged_fonts = analyzer.damaged_fonts();
        page.unseen_text = analyzer.unseen_text();
        image_placements = analyzer.image_placements();
        page.suppressed_text_codes = page
            .unreadable_fonts
            .iter()
            .fold(0, |total: u32, font| total.saturating_add(font.codes));
        let counts = analyzer.page_op_counts();
        page.text_op_count = counts.text;
        page.image_op_count = counts.image;
        page.form_op_count = counts.form;
        let facts = analyzer.page_facts();
        page.link_annotations_incomplete = facts.link_annotations_incomplete;
        if analyzer.clear_page_links() {
            super::inline::clear_links(&mut page);
            for span in &mut page.text_spans {
                span.links.clear();
            }
        }
        page.image_coverage = facts.image_coverage;
        page.bilevel_image_coverage = facts.bilevel_image_coverage;
        page.rotated_text_runs = facts.rotated_text_runs;
        page.invisible_text_chars = facts.invisible_text_chars;
        page.painted_text_chars = facts.painted_text_chars;
        page.margin_text_chars = facts.margin_text_chars;
        page.omitted_page_number_chars = facts.omitted_page_number_chars;
        page.omitted_page_numbers = analyzer.omitted_page_numbers();
        page.clipped_text_runs = facts.clipped_text_runs;
        page.hidden_layer_text_chars = facts.hidden_layer_text_chars;
        page.blank_text_runs = facts.blank_text_runs;
        page.fill_op_count = facts.fill_op_count;
        page.stroke_op_count = facts.stroke_op_count;
        page.undecoded_text_codes = facts.undecoded_text_codes;
        page.ruled_grids = facts.ruled_grids;
        page.ruled_tables = facts.ruled_tables;
        page.reading_regions = facts.reading_regions;
        page.column_count = facts.column_count;
        page.ambiguous_layout_regions = facts.ambiguous_layout_regions;

        // A content stream that could not be decoded whole is content this page lost. Lenient
        // keeps what could be read; strict fails the page, exactly as it does
        // when the page's only content stream cannot be decoded.
        let undecodable = analyzer.undecodable_content_streams();
        page.undecodable_content_streams = undecodable;
        if undecodable > 0 {
            if options.error_mode == ErrorMode::Strict {
                return Err(Error::PdfParse(format!(
                    "page {page_num}: {undecodable} content stream(s) could not be decoded whole"
                )));
            }
            log::warn!(
                "page {page_num}: {undecodable} content stream(s) could not be decoded whole"
            );
        }
    }

    // 이미지(XObject) 수집 — extract_resources 가 활성화된 경우.
    // 블록은 페이지 말미에 순서대로 append 하고, 그려진 자리는 `placements` 가 말한다.
    // id 는 확장자 포함: `page{N}_{name}.{ext}`. 이 id 를 곧 이미지의
    // 파일명으로도 사용하므로 writer 측에서 별도 suggested_filename 호출 불필요.
    if options.extract_resources {
        let pages = backend.pages();
        if let Some(page_id) = pages.get(&page_num) {
            // A page whose images cannot be listed has none.
            let _ = backend.visit_page_images(*page_id, &mut |xobj| {
                let base_id = format!("page{}_{}", page_num, xobj.name);
                let object = xobj.id;
                let (resource, unsupported) =
                    convert_resource_xobject(xobj, page_num, options.min_image_dimension);
                if unsupported {
                    page.unsupported_image_count += 1;
                }
                if let Some(resource) = resource {
                    let id = resource.suggested_filename(&base_id);
                    let mut img_block = Block::image(id.clone());
                    if let Block::Image {
                        pixel_width,
                        pixel_height,
                        placements,
                        ..
                    } = &mut img_block
                    {
                        *pixel_width = resource.width;
                        *pixel_height = resource.height;
                        *placements = image_placements
                            .iter()
                            .filter(|(id, _)| Some(*id) == object)
                            .map(|&(_, placement)| placement)
                            .collect();
                    }
                    page.add_block(img_block);
                    page.images.push((id, resource));
                }
            });
        }
    }

    Ok(ParsedPage { page, marks, ends })
}

/// Free-function version of `PdfParser::convert_xobject` so `parse_single_page`
/// (and other `run_stream` consumers) can use it without needing `&self`.
pub(crate) fn convert_xobject_pub(xobj: RawXObject) -> Option<Resource> {
    let RawXObject {
        data,
        filter,
        width,
        height,
        bits_per_component,
        color_space,
        color,
        decode,
        codec_parms,
        image_mask,
        ..
    } = xobj;

    // A stencil mask (ISO 32000-1 §8.9.6.2) has no color space and one bit per sample (its
    // `/BitsPerComponent` may be left out): the samples say where the fill color is painted,
    // 0 unless `/Decode` is `[1 0]`. Read as a 1-bit gray image with the same `/Decode`, the
    // painted samples are black and the rest white -- the marks as the page shows them in
    // black, which is what a scanned page stored as a mask is.
    let (bits_per_component, color) = if image_mask {
        (Some(1), Some(super::backend::ImageColorSpace::Gray))
    } else {
        (bits_per_component, color)
    };

    // A bi-level image (CCITT, JBIG2) is re-encoded as its decoded samples are: the bits the
    // codec decodes to are what a 1-bit image without a codec stores.
    let (data, filter) = match (filter.as_deref(), &codec_parms, width, height) {
        (Some("CCITTFaxDecode"), Some(CodecParms::Ccitt(parms)), Some(w), Some(h)) => {
            match super::ccitt::decode(&data, parms, w, h) {
                Some(samples) => (samples, None),
                None => (data, filter),
            }
        }
        (Some("JBIG2Decode"), Some(CodecParms::Jbig2 { globals }), Some(w), Some(h)) => {
            match super::jbig2::decode(&data, globals.as_deref(), w, h) {
                Some(samples) => (samples, None),
                None => (data, filter),
            }
        }
        _ => (data, filter),
    };

    let (data, mime_type) = match filter.as_deref() {
        Some("DCTDecode") => (data, "image/jpeg"),
        Some("JPXDecode") => (data, "image/jp2"),
        // Samples — whatever lossless chain produced them, or none at all.
        None => match reencode_samples_as_png(
            &data,
            width,
            height,
            bits_per_component,
            color.as_ref(),
            decode.as_deref(),
        ) {
            Some(png) => (png, "image/png"),
            None => (data, "application/octet-stream"),
        },
        _ => (data, "application/octet-stream"),
    };

    let mut resource = Resource::new(data, mime_type.to_string(), ResourceType::Image);
    if let (Some(w), Some(h)) = (width, height) {
        resource = resource.with_dimensions(w, h);
    }
    if let Some(b) = bits_per_component {
        resource = resource.with_bits_per_component(b);
    }
    if let Some(cs) = color_space {
        resource = resource.with_color_space(cs);
    }
    Some(resource)
}

/// Re-encode an image XObject's samples — its filter chain already applied — as PNG.
///
/// `None` means "not eligible" (a color space or bit depth [`super::png_encode::image_to_png`]
/// does not convert, or missing dimensions), not "encoding failed" — the caller falls back
/// to the raw/undecoded-drop path, which is reported as an unsupported image.
fn reencode_samples_as_png(
    data: &[u8],
    width: Option<u32>,
    height: Option<u32>,
    bits_per_component: Option<u8>,
    color: Option<&super::backend::ImageColorSpace>,
    decode: Option<&[f32]>,
) -> Option<Vec<u8>> {
    super::png_encode::image_to_png(width?, height?, bits_per_component?, color?, decode, data)
}

/// Convert an XObject into a resource for the document's resource inventory, applying the
/// filtering `extract_resources` consumers rely on: unsupported raw/undecoded image formats
/// (most Markdown/GetResourceData consumers can't render them) and images below
/// `min_image_dimension` (decorative logos, rule lines, tracking pixels) are dropped. `None`
/// means the XObject was filtered out, not that conversion failed.
///
/// The single gate for both [`PdfParser::parse`]'s resource collection and
/// [`parse_single_page`]'s inline-block collection — they must apply identical filtering, or
/// `ParseOptions::min_image_dimension`'s documented default silently stops applying to
/// whichever caller's copy of the filter drifts from the other's.
///
/// Returns `(resource, unsupported)`: `unsupported` is `true` only when the XObject was a
/// recognized image that couldn't be materialized (raw/undecoded) — not for a non-image or a
/// below-`min_image_dimension` drop, neither of which is a format-support gap worth a quality
/// warning.
fn convert_resource_xobject(
    xobj: RawXObject,
    page: u32,
    min_image_dimension: u32,
) -> (Option<Resource>, bool) {
    let resource = match convert_xobject_pub(xobj) {
        Some(r) => r.with_page(page),
        None => return (None, false),
    };
    if !resource.is_image() {
        return (None, false);
    }
    let ext = resource.extension();
    if ext == "raw" || ext == "bin" {
        return (None, true);
    }
    // Decorative-image cutoff applies only when both dimensions are known — measured is
    // conservative, unmeasured is kept as-is.
    if min_image_dimension > 0 {
        if let (Some(w), Some(h)) = (resource.width, resource.height) {
            if w < min_image_dimension || h < min_image_dimension {
                return (None, false);
            }
        }
    }
    (Some(resource), false)
}

/// Convert a raw outline item into a model `OutlineItem`. Exposed as
/// `pub(crate)` so `run_stream` can build the document outline.
pub(crate) fn convert_outline_item_pub(raw: super::backend::RawOutlineItem) -> OutlineItem {
    let mut item = OutlineItem::new(raw.title, raw.page, raw.level);
    item.children = raw
        .children
        .into_iter()
        .map(convert_outline_item_pub)
        .collect();
    item
}

fn get_page_dimensions_fn(backend: &dyn PdfBackend, page_num: u32) -> Result<(f32, f32)> {
    let pages = backend.pages();
    let page_id = pages
        .get(&page_num)
        .ok_or(Error::PageOutOfRange(page_num, pages.len() as u32))?;
    Ok(backend.page_dimensions(*page_id))
}

/// Whether every line of `block` is set in a fixed-pitch font: preformatted text, read as
/// printed rather than as prose. A list item or paragraph of such lines is code all the same
/// (`- x` and `1.` open lines of programs too); a heading stays a heading.
fn is_code_block(block: &super::layout::TextBlock) -> bool {
    !block.lines.is_empty() && block.lines.iter().all(super::layout::is_monospaced_line)
}

/// Note of the links in `spans` that their text goes where no link can: into code.
fn mark_links_incomplete<'a>(spans: impl IntoIterator<Item = &'a super::layout::TextSpan>) {
    for link in spans.into_iter().flat_map(|span| &span.links) {
        link.value.target.mark_incomplete();
    }
}

/// `block`'s lines as a [`Block::Code`]: each line's text, indented by the spaces its offset
/// from the block's left edge amounts to at the line's own character width, with blank lines
/// where a gap of more than a line pitch (at most two) stood between two lines.
fn code_block(block: &super::layout::TextBlock) -> Block {
    mark_links_incomplete(block.lines.iter().flat_map(|line| &line.spans));
    let lines = &block.lines;
    let left = lines
        .iter()
        .map(|line| line.x)
        .fold(f32::INFINITY, f32::min);
    let size = lines[0].font_size.abs();
    let pitch = lines
        .windows(2)
        .map(|pair| (pair[0].y - pair[1].y).abs())
        .filter(|gap| *gap > 0.0)
        .min_by(f32::total_cmp)
        .unwrap_or(size * 1.4);
    let pitch = if size > 0.0 {
        pitch.clamp(size, size * 1.5)
    } else {
        pitch
    };
    let content = lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            // One character's advance: a fixed-pitch run's width over its characters.
            let advance = line
                .spans
                .iter()
                .filter(|span| !span.text.is_empty() && span.width > 0.0)
                .map(|span| span.width / span.text.chars().count() as f32)
                .next()
                .unwrap_or(line.font_size.abs() * 0.6);
            let indent = if advance > 0.0 {
                ((line.x - left) / advance).round().clamp(0.0, 256.0) as usize
            } else {
                0
            };
            let blank_lines = match i {
                0 => 0,
                _ if pitch > 0.0 => (((lines[i - 1].y - line.y).abs() / pitch).round() as usize)
                    .saturating_sub(1)
                    .min(2),
                _ => 0,
            };
            format!(
                "{}{}{}",
                "\n".repeat(blank_lines),
                " ".repeat(indent),
                line.text()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Block::Code { content }
}

/// Build the `Paragraph` for a `BlockType::ListItem` block: the marker-stripped
/// text, carrying an ordered or unordered `ListInfo` per the block's detected
/// marker. Nesting level is always 0 — `layout::detect_list_marker` reads a
/// single line's text and has no indentation model to derive one from.
fn list_item_paragraph(block: &super::layout::TextBlock) -> Paragraph {
    let mut para = styled_paragraph(block);
    strip_prefix_bytes(&mut para.content, block_list_marker_len(block));
    let mut info = match block.list_item_number {
        Some(n) => ListInfo::numbered(0, n),
        None => ListInfo::bullet(0),
    };
    info.marker_text = block.list_marker_text.clone();
    para.style.list_info = Some(info);
    para
}

/// Byte length of the list marker prefix at the start of a `ListItem` block's
/// plain text. Mirrors `TextBlock::list_item_text`, which is what the marker
/// length is defined against; recomputed here so the styled-run builder can
/// strip the same prefix without re-deriving the block's joined text twice.
fn block_list_marker_len(block: &super::layout::TextBlock) -> usize {
    let full = block.text();
    let stripped = block.list_item_text();
    full.len() - stripped.len()
}

/// Build inline content with the shared span ownership and style rules.
fn styled_paragraph(block: &super::layout::TextBlock) -> Paragraph {
    super::inline::block(block)
}

/// Remove `n` bytes from the front of a run sequence (the list marker prefix),
/// then trim any whitespace left at the new start. Byte offsets are safe here
/// because the prefix being removed is the marker plus ASCII whitespace, and
/// the runs' concatenated text equals the block's plain text the length was
/// measured against.
fn strip_prefix_bytes(content: &mut Vec<InlineContent>, mut n: usize) {
    fn text(item: &mut InlineContent) -> Option<&mut String> {
        match item {
            InlineContent::Text(run) => Some(&mut run.text),
            InlineContent::Link { text, .. } => Some(text),
            _ => None,
        }
    }
    while n > 0 && !content.is_empty() {
        let remove_whole = text(&mut content[0]).is_some_and(|text| text.len() <= n);
        if remove_whole {
            n -= text(&mut content[0]).unwrap().len();
            content.remove(0);
        } else if let Some(text) = text(&mut content[0]) {
            *text = text[n..].to_string();
            n = 0;
        } else {
            break;
        }
    }
    if let Some(text) = content.first_mut().and_then(text) {
        *text = text.trim_start().to_string();
    }
}

/// A block of the page on its way out: its height (a text block's first baseline, a
/// table's top) and whether it is a single line.
struct Element {
    /// What the page knows of it as a heading, if it is one.
    heading: Option<HeadingMark>,
    y: f32,
    single_line: bool,
    block: Block,
    source: Option<Source>,
}

/// `blocks` with a paragraph that runs over the foot of a column into the next as one. `sources`
/// says which of the page's `text` each of them is.
fn join_over_columns<H>(
    blocks: Vec<(Block, H)>,
    sources: &[Option<Source>],
    text: &[super::layout::TextBlock],
) -> Vec<(Block, H)> {
    let text_of = |source: &Option<Source>| match source {
        Some(Source::Text(i)) => text.get(*i),
        _ => None,
    };
    let mut joined: Vec<(Block, H)> = Vec::with_capacity(blocks.len());
    for (i, (block, mark)) in blocks.into_iter().enumerate() {
        let goes_on = i
            .checked_sub(1)
            .and_then(|above| text_of(&sources[above]).zip(text_of(&sources[i])))
            .and_then(|(above, below)| {
                super::page_break::goes_on_in_next_column(above, below, text)
            });
        match (goes_on, joined.last_mut(), block) {
            (Some(goes_on), Some((Block::Paragraph(above), _)), Block::Paragraph(below)) => {
                let separator = goes_on.separator();
                if !separator.is_empty() {
                    above.content.push(InlineContent::Text(TextRun {
                        text: separator.to_string(),
                        style: TextStyle::default(),
                    }));
                }
                above.content.extend(below.content);
            }
            (_, _, block) => joined.push((block, mark)),
        }
    }
    joined
}

/// What an element is as a whole: which of the page's text blocks, or of its numbered listings.
#[derive(Debug, Clone, Copy)]
enum Source {
    Text(usize),
    Listing(usize),
}

/// The share of a table's cells that must hold text for it to be read as a table. Structure
/// recovered from a page's layout is only as good as what fills it: a chart's axis labels, a
/// block diagram's boxes, a displayed equation come out as grids of mostly empty cells.
const MIN_FILLED_CELLS: f32 = 0.30;

/// Whether a table the parser inferred from the page holds so little in its cells that it is
/// text laid out, not a table: at least two rows and two columns, fewer than
/// [`MIN_FILLED_CELLS`] of its cells with any text, and a top row that does not name its
/// columns (fewer than half its cells hold text). A worksheet to fill in has a header and
/// empty cells by design, and is a table. Cells that carry a link are not given up (a
/// paragraph of plain rows has nowhere to put the link).
fn is_mostly_empty(table: &crate::model::Table) -> bool {
    let cells: Vec<&crate::model::TableCell> =
        table.rows.iter().flat_map(|row| &row.cells).collect();
    if table.rows.len() < 2 || table.column_count() < 2 || cells.is_empty() {
        return false;
    }
    let linked = cells.iter().any(|cell| {
        cell.content
            .iter()
            .flat_map(|p| &p.content)
            .any(|i| matches!(i, crate::model::InlineContent::Link { .. }))
    });
    let filled = cells.iter().filter(|cell| !cell.is_empty()).count();
    let header = &table.rows[0].cells;
    let header_named = header.iter().filter(|cell| !cell.is_empty()).count() * 2 >= header.len();
    !linked && !header_named && (filled as f32) < MIN_FILLED_CELLS * cells.len() as f32
}

/// Whether the rules of `table` are a box of running text with the width of its margins ruled off:
/// all it holds is in one column, and the column on either side of that is blank in every row. A
/// form's blank cells stand on one side of what they are filled in for.
fn is_text_between_margins(table: &crate::model::Table) -> bool {
    /// The shortest text that is a line and not a value, in characters.
    const LINE_OF_TEXT: usize = 30;

    let mut filled = table.rows.iter().flat_map(|row| {
        let cells = row.cells.iter().enumerate();
        cells.filter(|(_, cell)| !cell.is_empty())
    });
    let Some((column, first)) = filled.next() else {
        return false;
    };
    let is_line = |cell: &crate::model::TableCell| {
        cell.colspan == 1 && cell.plain_text().chars().count() >= LINE_OF_TEXT
    };
    let (mut cells, mut lines) = (1usize, usize::from(is_line(first)));
    for (at, cell) in filled {
        if at != column {
            return false;
        }
        cells += 1;
        lines += usize::from(is_line(cell));
    }
    table.rows.len() > 1 && column > 0 && column + 1 < table.column_count() && lines * 2 > cells
}

/// Whether the rules of `table` hold a program listing and not a table: the text in it, `held`, is
/// all in a fixed-pitch face and all in one of its columns.
fn is_boxed_listing<'a>(
    table: &crate::model::Table,
    mut held: impl Iterator<Item = &'a super::layout::TextSpan>,
) -> bool {
    let mut filled = table.rows.iter().flat_map(|row| {
        let cells = row.cells.iter().enumerate();
        cells.filter(|(_, cell)| !cell.is_empty()).map(|(at, _)| at)
    });
    let column = filled.next();
    column.is_some()
        && filled.all(|at| Some(at) == column)
        && held.all(|span| span.is_monospace || span.text.trim().is_empty())
}

/// `table` as the page's element: the table, or -- when it is mostly empty -- its rows as
/// lines of text, each with its cells' text and nothing left out, as the rows of a table too
/// uncertain to keep are written.
fn table_elements(top: f32, table: crate::model::Table) -> Vec<Element> {
    if !is_mostly_empty(&table) {
        return vec![Element::table(top, table)];
    }
    table
        .rows
        .iter()
        .map(|row| {
            row.cells
                .iter()
                .map(|cell| cell.plain_text())
                .filter(|text| !text.trim().is_empty())
                .collect::<Vec<_>>()
                .join("  ")
        })
        .filter(|text| !text.is_empty())
        .map(|text| Element {
            y: top,
            // Not a single-line paragraph: rows share `top`, and single lines at one height
            // are merged back into one line (`merge_same_row_paragraphs`).
            single_line: false,
            block: Block::Paragraph(crate::model::Paragraph::with_text(text)),
            heading: None,
            source: None,
        })
        .collect()
}

impl Element {
    fn table(top: f32, table: crate::model::Table) -> Self {
        Element {
            y: top,
            single_line: true,
            block: Block::Table(table),
            heading: None,
            source: None,
        }
    }
}

/// The one row of `table` as a line of text, its cells in order.
///
/// Such a row is a title band (`Table 2 | title`), a form's line or what a page break left of a
/// table; none of them has a header over values, which is what a table says.
fn row_as_text(top: f32, table: crate::model::Table) -> Element {
    let mut line = crate::model::Paragraph::new();
    for cell in table.rows.into_iter().flat_map(|row| row.cells) {
        if !line.content.is_empty() {
            line.content.push(InlineContent::Text(TextRun::new("  ")));
        }
        line.content
            .extend(cell.content.into_iter().flat_map(|p| p.content));
    }
    Element {
        y: top,
        // Whole as it is: a line of the text level with it is not part of it.
        single_line: false,
        block: Block::Paragraph(line),
        heading: None,
        source: None,
    }
}

/// The rows of `grid` as blocks of the page.
fn rows_as_blocks(
    grid: &super::lattice::LatticeGrid,
) -> impl Iterator<Item = super::xycut::Block> + '_ {
    grid.row_bounds.windows(2).map(|w| super::xycut::Block {
        x: grid.left_x,
        y: w[0],
        width: grid.right_x - grid.left_x,
        height: w[0] - w[1],
    })
}

/// Whether text stands beside `grid`, level with it and outside its columns: the table is in a
/// column of the page, not across it.
fn has_text_beside(grid: &super::lattice::LatticeGrid, spans: &[super::layout::TextSpan]) -> bool {
    spans.iter().any(|s| {
        let (left, right) = s.ink_extent();
        s.y < grid.top_y
            && s.y > grid.bottom_y
            && (right <= grid.left_x || left >= grid.right_x)
            && !s.text.trim().is_empty()
    })
}

/// The text of the cells of a table's first row.
fn first_row(table: &crate::model::Table) -> Vec<String> {
    let first = table.rows.first();
    first.map_or_else(Vec::new, |row| {
        row.cells.iter().map(|c| c.plain_text()).collect()
    })
}

/// Where an element of a page sits, in page space.
#[derive(Debug, Clone, Copy)]
struct Extent {
    top: f32,
    bottom: f32,
    left: f32,
    right: f32,
}

impl Extent {
    fn of_listing(listing: &super::listing::Listing) -> Self {
        Extent {
            top: listing.top,
            bottom: listing.bottom,
            left: listing.left,
            right: listing.right,
        }
    }

    fn of_block(block: &super::layout::TextBlock) -> Self {
        let top = block
            .lines
            .iter()
            .map(|l| l.y + l.font_size)
            .fold(f32::MIN, f32::max);
        let bottom = block.lines.iter().map(|l| l.y).fold(f32::MAX, f32::min);
        let left = block.lines.iter().map(|l| l.x).fold(f32::MAX, f32::min);
        let right = block
            .lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .map(|s| s.x + s.width)
            .fold(f32::MIN, f32::max);
        Extent {
            top,
            bottom,
            left,
            right,
        }
    }

    /// `first` holds the cells of its first row.
    fn taken_table(&self, ruled: bool, first: &[String]) -> super::layout::TakenTable {
        let filled = first.iter().map(|c| c.trim()).filter(|c| !c.is_empty());
        let figures = filled
            .clone()
            .filter(|c| c.starts_with(|c: char| c.is_ascii_digit()));
        super::layout::TakenTable {
            top: self.top,
            left: self.left,
            right: self.right,
            ruled,
            unlabelled: figures.count() * 2 > filled.count(),
        }
    }

    fn overlaps_horizontally(&self, other: &Extent) -> bool {
        self.left < other.right && other.left < self.right
    }
}

/// Put each table into the text's reading order: before the first text block that starts
/// below the table's top and shares its horizontal span — in its own column, or, for a table
/// across the page, at the start of the band below it. A table no text block shares a span
/// with goes before the first block that starts below it.
///
/// The text keeps the order XY-Cut gave it. Sorting every element by height instead would
/// interleave the columns of a page that holds a table, block by block.
fn place_tables_in_reading_order(
    text: Vec<(Extent, Element)>,
    mut tables: Vec<(Extent, Vec<Element>)>,
) -> Vec<Element> {
    // Top-down, so that tables bound for the same place are read in order -- and a table before
    // one in a column to its right, however high that one starts: the end of a table that broke
    // at the foot of the left column stands at the head of the right one.
    tables.sort_by(|a, b| b.0.top.total_cmp(&a.0.top));
    for i in 1..tables.len() {
        let mut at = i;
        while at > 0 && tables[at].0.right <= tables[at - 1].0.left {
            tables.swap(at, at - 1);
            at -= 1;
        }
    }
    let starts_below = |block: &Extent, table: &Extent| block.top <= table.top + 1.0;
    let level_beside = |e: &Extent, table: &Extent| {
        e.bottom < table.top && e.top > table.bottom && !e.overlaps_horizontally(table)
    };
    // A line between the foot of the table and that block, set at the edge the table does not reach -- its
    // unit, at the right margin -- comes after it too. Not in columns, where what comes before a
    // block may be the foot of the column beside it: a table there has text level with it, and the
    // blocks do not follow one another down the page.
    let past_lines_beyond_its_edge = |table: &Extent, mut at: usize| -> usize {
        if text.iter().any(|(e, ..)| level_beside(e, table)) {
            return at;
        }
        while at > 0
            && at < text.len()
            && text[at - 1].0.top <= table.bottom + 1.0
            && text[at - 1].0.top > text[at].0.top
        {
            at -= 1;
        }
        at
    };
    // The last table of a page has no such block: the lines between the text over it and the table
    // stand at that edge.
    let past_lines_over_it = |table: &Extent, mut at: usize| -> usize {
        if text.iter().any(|(e, ..)| level_beside(e, table)) {
            return at;
        }
        while at > 0
            && at < text.len()
            && text[at].0.bottom >= table.top - 1.0
            && text[at].0.top < text[at - 1].0.top
        {
            at += 1;
        }
        at
    };
    let position = |table: &Extent| -> usize {
        text.iter()
            .position(|(e, ..)| starts_below(e, table) && e.overlaps_horizontally(table))
            .map(|at| past_lines_beyond_its_edge(table, at))
            .or_else(|| {
                text.iter()
                    .rposition(|(e, ..)| e.overlaps_horizontally(table))
                    .map(|i| past_lines_over_it(table, i + 1))
            })
            .or_else(|| text.iter().position(|(e, ..)| starts_below(e, table)))
            .unwrap_or(text.len())
    };
    let mut placed: Vec<(usize, Vec<Element>)> = tables
        .into_iter()
        .map(|(extent, unit)| (position(&extent), unit))
        .collect();
    // Stable: units bound for the same place stay in the order of `tables`.
    placed.sort_by_key(|(at, _)| *at);

    let mut out = Vec::new();
    let mut pending = placed.into_iter().peekable();
    for (i, (_, element)) in text.into_iter().enumerate() {
        while let Some((_, unit)) = pending.next_if(|(at, _)| *at <= i) {
            out.extend(unit);
        }
        out.push(element);
    }
    for (_, unit) in pending {
        out.extend(unit);
    }
    out
}

/// Merge consecutive single-line paragraphs that share the same visual row (baselines
/// within [`ROW_Y_TOLERANCE`]) into one paragraph. Recovers table-row structure XY-Cut
/// over-segmented into per-cell blocks. Headings, tables, images and rule blocks are never
/// merged — and neither is a paragraph of more than one line: two such paragraphs side by
/// side are columns of text that start at the same height, not cells of a row.
///
/// The merge appends inline content rather than re-joining plain text so any
/// per-span bold/italic styling survives (a bold row label stays bold next to
/// its regular-weight value).
fn merge_same_row_paragraphs(elements: Vec<Element>) -> Vec<Element> {
    let mut out: Vec<Element> = Vec::with_capacity(elements.len());
    for element in elements {
        let Element {
            y,
            single_line,
            block,
            heading,
            source,
        } = element;
        // Only plain single-line paragraphs (not headings or list items) are merge candidates.
        let para = match block {
            Block::Paragraph(p)
                if single_line
                    && p.style.heading_level.is_none()
                    && p.style.list_info.is_none() =>
            {
                p
            }
            other => {
                out.push(Element {
                    y,
                    single_line,
                    block: other,
                    heading,
                    source,
                });
                continue;
            }
        };

        if let Some(Element {
            y: prev_y,
            single_line: true,
            block: Block::Paragraph(prev_p),
            source: prev_source,
            ..
        }) = out.last_mut()
        {
            if prev_p.style.heading_level.is_none()
                && prev_p.style.list_info.is_none()
                && (*prev_y - y).abs() <= ROW_Y_TOLERANCE
            {
                let needs_gap = {
                    let prev_text = prev_p.plain_text();
                    let cur_text = para.plain_text();
                    !prev_text.ends_with(char::is_whitespace)
                        && !cur_text.starts_with(char::is_whitespace)
                };
                if needs_gap {
                    prev_p.content.push(InlineContent::Text(TextRun {
                        text: " ".to_string(),
                        style: TextStyle::default(),
                    }));
                }
                prev_p.content.extend(para.content);
                *prev_source = None;
                continue;
            }
        }

        out.push(Element {
            y,
            single_line,
            block: Block::Paragraph(para),
            heading,
            source,
        });
    }
    out
}

/// Tolerance ≈ half of body line height. Table cells in Hancom PDFs frequently sit on
/// slightly offset baselines within the same visual row (header centred vs. body
/// top-aligned). 6pt catches most real rows without merging across line breaks.
const ROW_Y_TOLERANCE: f32 = 6.0;

/// Render a table row detected with low confidence as plain paragraph text.
#[cfg(test)]
fn low_confidence_row_text(row: &super::table_detector::TableRowData) -> String {
    super::inline::joined_spans(&row.spans, "  ", false).text
}

/// Each span's size and the characters it counts for in the body-size histogram.
fn text_sizes(spans: &[super::layout::TextSpan]) -> Vec<(f32, usize)> {
    super::layout::own_text(spans)
        .map(|s| {
            (
                s.font_size,
                super::layout::FontStatistics::weight_of(&s.text),
            )
        })
        .collect()
}

/// The fewest lines the text of one size must run to before it is a page's body.
const BODY_MIN_LINES: usize = 3;

/// The text a page with tables measures its body size by: the text beside the tables, when it
/// has a body — its most used size runs to [`BODY_MIN_LINES`] lines or more — and otherwise
/// the whole page's (`page_text`).
///
/// The body is running text, and a table's cells are not that: a paper's table set smaller
/// than its paragraphs, with its notes and the figure captions around it, can hold more
/// characters than the paragraphs do, and counted in it would make the paragraphs headings.
/// But where tables hold all of a page's running text — a slide of one table under its title —
/// what is left beside them is the title, and taken for the body it would be no heading; the
/// tables' text is then the page's ordinary text.
fn body_text_sizes(
    beside: &[super::layout::TextSpan],
    page_text: Vec<(f32, usize)>,
) -> Vec<(f32, usize)> {
    let key = |size: f32| (size * 10.0) as i32;
    let mut chars: std::collections::BTreeMap<i32, usize> = std::collections::BTreeMap::new();
    for s in super::layout::own_text(beside) {
        *chars.entry(key(s.font_size)).or_insert(0) +=
            super::layout::FontStatistics::weight_of(&s.text);
    }
    let lines = chars
        .iter()
        .max_by_key(|&(_, &n)| n)
        .map_or(0, |(&body, _)| {
            let mut baselines: Vec<i32> = beside
                .iter()
                .filter(|s| key(s.font_size) == body)
                .map(|s| s.y.round() as i32)
                .collect();
            baselines.sort_unstable();
            baselines.dedup();
            baselines.len()
        });
    if lines >= BODY_MIN_LINES {
        text_sizes(beside)
    } else {
        page_text
    }
}

/// A block and what the page knows of it as a heading.
type MarkedBlock = (Block, Option<HeadingMark>);

fn extract_page_with_tables_fn(
    analyzer: &mut super::layout::LayoutAnalyzer,
    page_num: u32,
    keep: Option<&mut Vec<super::layout::TextSpan>>,
) -> Result<(Vec<MarkedBlock>, PageEnds)> {
    let (mut spans, rulings) = analyzer.extract_page_spans_and_lattice_grids(page_num)?;
    if let Some(kept) = keep {
        kept.clone_from(&spans);
        analyzer.place_on_shown_page(kept, page_num);
    }

    let sideways = take_sideways_text(analyzer, page_num, &mut spans);
    blocks_of_page(analyzer, page_num, spans, rulings, sideways)
}

/// Take the text set sideways out of `spans` and read it upright: where it stands on the page, and
/// its blocks (see [`sideways`](super::sideways)).
fn take_sideways_text(
    analyzer: &super::layout::LayoutAnalyzer,
    page_num: u32,
    spans: &mut Vec<super::layout::TextSpan>,
) -> Vec<(Extent, Vec<Element>)> {
    use super::sideways;
    let turns: Vec<u16> = sideways::turns_to_try(spans).collect();
    let mut found = Vec::new();
    for degrees in turns {
        let Some(turn) = analyzer.turn_of_shown_page(page_num, degrees) else {
            continue;
        };
        let mut turned = analyzer.turned(degrees);
        let Ok((mut text, rulings)) = turned.extract_page_spans_and_lattice_grids(page_num) else {
            continue;
        };
        text.retain(|span| !span.is_rotated());
        if !sideways::is_body(&text) {
            continue;
        }
        let area = sideways::area_on_page(&text, &turn);
        if !sideways::stands_apart(&text, &area, spans) {
            continue;
        }
        let Ok((blocks, _)) = blocks_of_page(&mut turned, page_num, text, rulings, Vec::new())
        else {
            continue;
        };
        analyzer.note_sideways(&turned);
        spans.retain(|span| sideways::quarter_turn(span) != Some(degrees));
        let extent = Extent {
            top: area.top,
            bottom: area.bottom,
            left: area.left,
            right: area.right,
        };
        let elements = blocks.into_iter().map(|(block, heading)| Element {
            heading,
            y: area.top,
            single_line: false,
            block,
            source: None,
        });
        found.push((extent, elements.collect()));
    }
    found
}

/// The blocks of a page's `spans`, with those of its `sideways` text where it stands.
fn blocks_of_page(
    analyzer: &mut super::layout::LayoutAnalyzer,
    page_num: u32,
    mut spans: Vec<super::layout::TextSpan>,
    rulings: super::layout::PageRulings,
    sideways: Vec<(Extent, Vec<Element>)>,
) -> Result<(Vec<MarkedBlock>, PageEnds)> {
    // Apply header/footer filter before table detection so page numbers
    // in margins don't end up as spurious table rows or body paragraphs.
    let drawn: Vec<_> = rulings.grids.iter().chain(&rulings.strips).collect();
    let numbers_in_cells = analyzer.filter_spans_around_grids(&mut spans, page_num, &drawn);
    // Listings, before their numbers and lines read as columns.
    let in_cells = spans.split_off(spans.len() - numbers_in_cells);
    let listings = super::listing::take_listings(&mut spans, &rulings.grids);
    spans.extend(in_cells);

    if spans.is_empty() && listings.is_empty() && sideways.is_empty() {
        return Ok(Default::default());
    }

    // The page's text, for the body size when the text beside its tables has no body of its
    // own (see `body_text_sizes`).
    let page_text: Vec<(f32, usize)> = text_sizes(&spans);
    // What a page without a table is read from: its runs as the page draws them.
    let letters_apart = super::layout::take_in_letter_room(&mut spans);
    let mut as_drawn = spans.clone();

    // Both table detectors reason about where text starts and ends, so they must see
    // runs, not the fragments a producer happened to draw them in.
    let spans = super::layout::coalesce_runs(spans);
    if letters_apart {
        // Its glyphs one by one stand as far apart as columns do.
        as_drawn.clone_from(&spans);
    }
    let words = std::sync::Arc::new(super::korean_words::KoreanWords::of(&spans));

    // Tables ruled across but not down: the rules bound them, the text's columns divide them.
    // Built after the spans are final, the same way a ruled grid's cells are filled.
    let mut lattice_grids = rulings.grids;
    let across_only =
        super::ruled_rows::grids(&rulings.rule_stacks, &spans, &lattice_grids).into_iter();
    // The lines of a wrapped cell are not rows: a row ruled down as well as across is one row.
    lattice_grids.extend(across_only.filter(|g| {
        !rulings.strips.iter().any(|strip| {
            g.top_y <= strip.top_y + 1.0
                && g.bottom_y >= strip.bottom_y - 1.0
                && g.left_x < strip.right_x
                && g.right_x > strip.left_x
        })
    }));

    // Lattice mode first: explicit ruling lines are direct structural
    // evidence, so a confirmed grid is accepted outright — it doesn't need
    // stream mode's alignment/occupancy heuristics, which exist only to
    // *guess* structure from text position when no such evidence exists.
    // Spans a lattice table consumes are removed before stream-mode
    // detection runs, so the same content isn't extracted twice.
    let mut lattice_tables: Vec<(Extent, crate::model::Table)> = Vec::new();
    let mut lattice_consumed = std::collections::HashSet::new();
    // Every row of a ruled table as a block, for the segmentation of the text round it.
    let mut table_rows: Vec<super::xycut::Block> = Vec::new();
    for grid in &lattice_grids {
        // What stands in another grid is no header of this one.
        let over: Vec<super::layout::TextSpan> = spans
            .iter()
            .filter(|s| s.y > grid.top_y)
            .filter(|s| {
                !lattice_grids.iter().any(|other| {
                    other.bottom_y >= grid.top_y - 1.0
                        && (other.bottom_y..=other.top_y).contains(&s.y)
                        && (other.left_x..=other.right_x).contains(&s.x)
                })
            })
            .cloned()
            .collect();
        let ruled = &super::lattice::with_header_above(grid, &over, &spans, &rulings.bars);
        let grid = &super::lattice::with_unruled_columns(ruled, &spans);
        let grid = &super::lattice::with_unruled_rows(grid, &spans);
        if let Some((mut table, consumed)) =
            super::lattice::build_table_under(grid, &spans, &rulings.bars)
        {
            // Rules that hold hardly any cell of text are a frame round text, not a table: the
            // text is the page's own and is read as such, lines as printed -- not as the one
            // run a cell makes of its lines.
            let as_drawn = super::lattice::as_drawn(ruled, grid, &spans);
            // A name over every column is a table's, however few of its rows are filled in.
            let named =
                table.column_count() > 1 && table.rows[0].cells.iter().all(|cell| !cell.is_empty());
            if is_mostly_empty(&table)
                || !named && as_drawn.as_ref().is_some_and(is_mostly_empty)
                || super::lattice::is_label_on_a_box(grid, &table)
                || is_text_between_margins(&table)
            {
                log::debug!(
                    "Ruled grid at y={} holds hardly any cell of text -- left to the page's text",
                    grid.top_y
                );
                continue;
            }
            if grid.rules.is_empty() {
                super::table_detector::drop_blank_columns(&mut table);
            }
            // One column of preformatted lines is a listing in a box, each line of it perhaps on a
            // band of its own shade.
            if is_boxed_listing(&table, consumed.iter().map(|&i| &spans[i])) {
                continue;
            }
            let extent = Extent {
                top: grid.top_y,
                bottom: grid.bottom_y,
                left: grid.left_x,
                right: grid.right_x,
            };
            lattice_tables.push((extent, table));
            lattice_consumed.extend(consumed);
            if has_text_beside(grid, &spans) {
                table_rows.extend(rows_as_blocks(grid));
            }
        }
    }
    let mut ruled_lines: Vec<(Extent, Element)> = Vec::new();
    for strip in &rulings.strips {
        let Some((table, consumed)) = super::lattice::build_table(strip, &spans) else {
            continue;
        };
        let taken = consumed.iter().any(|i| lattice_consumed.contains(i));
        let filled = table.rows.iter().flat_map(|row| &row.cells);
        if taken || table.rows[0].cells.len() < 2 || filled.clone().any(|cell| cell.is_empty()) {
            continue;
        }
        let extent = Extent {
            top: strip.top_y,
            bottom: strip.bottom_y,
            left: strip.left_x,
            right: strip.right_x,
        };
        ruled_lines.push((extent, row_as_text(strip.top_y, table)));
        lattice_consumed.extend(consumed);
        if has_text_beside(strip, &spans) {
            table_rows.extend(rows_as_blocks(strip));
        }
    }
    analyzer.note_ruled_tables(lattice_tables.len());
    let spans: Vec<super::layout::TextSpan> = if lattice_consumed.is_empty() {
        spans
    } else {
        spans
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !lattice_consumed.contains(i))
            .map(|(_, s)| s)
            .collect()
    };

    let table_detector = super::table_detector::TableDetector::new();
    // Where a ruled table stood with no text beside it.
    let cuts: Vec<f32> = lattice_tables
        .iter()
        .map(|(extent, _)| extent)
        .chain(ruled_lines.iter().map(|(extent, _)| extent))
        .copied()
        .chain(listings.iter().map(Extent::of_listing))
        .filter(|at| !spans.iter().any(|s| s.y < at.top && s.y > at.bottom))
        .map(|at| (at.top + at.bottom) / 2.0)
        .collect();
    let (detected_tables, remaining_spans) = table_detector.detect_around(spans, &cuts);

    let mut blocks: Vec<MarkedBlock> = Vec::new();
    // The page's text, and which piece of it each block is.
    let mut text_blocks: Vec<super::layout::TextBlock> = Vec::new();
    let mut sources: Vec<Option<Source>> = Vec::new();
    let mut numbered = Vec::new();

    if !lattice_tables.is_empty()
        || !ruled_lines.is_empty()
        || !detected_tables.is_empty()
        || !listings.is_empty()
        || !sideways.is_empty()
    {
        log::debug!(
            "Detected {} lattice + {} stream tables on page {}",
            lattice_tables.len(),
            detected_tables.len(),
            page_num
        );

        // Tables (and the rows of tables too uncertain to keep, as paragraphs) — each one
        // unit, placed into the text's reading order below.
        let mut tables: Vec<(Extent, Vec<Element>)> = Vec::new();
        // Where every table stands, ruled or not: its text was taken out from between the lines
        // above and below it, which are therefore not one paragraph.
        let mut taken: Vec<super::layout::TakenTable> = lattice_tables
            .iter()
            .map(|(extent, table)| extent.taken_table(true, &first_row(table)))
            .collect();
        taken.extend(ruled_lines.iter().map(|(at, _)| at.taken_table(false, &[])));

        taken.extend(sideways.iter().map(|(at, _)| at.taken_table(true, &[])));
        tables.extend(sideways);

        tables.extend(ruled_lines.into_iter().map(|(at, line)| (at, vec![line])));
        for (extent, table) in lattice_tables {
            tables.push((extent, table_elements(extent.top, table)));
        }
        // A listing stands in the text as a table does.
        numbered = listings.iter().map(|l| l.numbered).collect();
        for (i, listing) in listings.into_iter().enumerate() {
            let extent = Extent::of_listing(&listing);
            taken.push(extent.taken_table(true, &[]));
            mark_links_incomplete(&listing.spans);
            let code = Element {
                heading: None,
                y: extent.top,
                single_line: false,
                block: Block::Code {
                    content: listing.content,
                },
                source: Some(Source::Listing(i)),
            };
            tables.push((extent, vec![code]));
        }

        const TABLE_CONFIDENCE_THRESHOLD: f32 = 0.4;
        for detected in &detected_tables {
            let extent = Extent {
                top: detected.top_y,
                bottom: detected.bottom_y,
                left: detected.left_x,
                right: detected.right_x,
            };
            if detected.confidence < TABLE_CONFIDENCE_THRESHOLD {
                log::debug!(
                    "Table at y={} has low confidence ({:.2}), converting to paragraphs",
                    detected.top_y,
                    detected.confidence
                );
                let rows: Vec<Element> = detected
                    .rows
                    .iter()
                    .map(|row| (row.y, super::inline::joined_spans(&row.spans, "  ", false)))
                    .filter(|(_, text)| !text.text.trim().is_empty())
                    .map(|(y, text)| Element {
                        y,
                        single_line: true,
                        block: Block::Paragraph(super::inline::paragraph(text)),
                        heading: None,
                        source: None,
                    })
                    .collect();
                if !rows.is_empty() {
                    taken.push(extent.taken_table(false, &[]));
                    tables.push((extent, rows));
                }
            } else {
                let table = table_detector.to_table_model(detected);
                if !table.is_empty() {
                    taken.push(extent.taken_table(false, &first_row(&table)));
                    tables.push((extent, table_elements(extent.top, table)));
                }
            }
        }

        // The text around the tables, in the reading order XY-Cut gave it.
        let mut text: Vec<(Extent, Element)> = Vec::new();
        for (size, chars) in body_text_sizes(&remaining_spans, page_text) {
            analyzer.font_stats_mut().add_chars(size, chars);
        }
        analyzer.font_stats_mut().analyze();
        if !remaining_spans.is_empty() {
            let a = &mut *analyzer;
            // A box set over the gutter -- a pull quote -- is in no column, and would close it.
            let gutter = (!table_rows.is_empty())
                .then(|| {
                    super::xycut::text_column_gutter(
                        &super::layout::xycut_blocks(&remaining_spans),
                        super::layout::xycut_config(&remaining_spans).min_gutter,
                    )
                })
                .flatten();
            table_rows.retain(|row| !gutter.is_some_and(|at| row.x < at && at < row.right()));
            let lines = a.group_spans_into_lines_around(remaining_spans, &table_rows);
            let lines = a.detect_headings_around_pub(lines, &taken);
            text_blocks = a.group_lines_into_blocks_around_pub(lines, &taken);

            for (i, block) in text_blocks.iter_mut().enumerate() {
                block.page_words = words.clone();
                let block = &*block;
                if !block.is_empty() {
                    let extent = Extent::of_block(block);
                    let baseline = block.lines.first().map(|l| l.y).unwrap_or(0.0);
                    let para_block = match block.block_type {
                        super::layout::BlockType::Heading => {
                            let level = block.heading_level.clamp(1, 6);
                            Block::Paragraph(super::inline::heading(block, level))
                        }
                        _ if is_code_block(block) => code_block(block),
                        super::layout::BlockType::Paragraph | super::layout::BlockType::Unknown => {
                            Block::Paragraph(styled_paragraph(block))
                        }
                        super::layout::BlockType::ListItem => {
                            Block::Paragraph(list_item_paragraph(block))
                        }
                    };
                    text.push((
                        extent,
                        Element {
                            y: baseline,
                            single_line: block.lines.len() == 1,
                            source: matches!(para_block, Block::Paragraph(_))
                                .then_some(Source::Text(i)),
                            block: para_block,
                            heading: block.heading_mark(),
                        },
                    ));
                }
            }
        }

        let elements = place_tables_in_reading_order(text, tables);
        let merged = merge_same_row_paragraphs(elements);
        sources = merged.iter().map(|e| e.source).collect();
        blocks = merged.into_iter().map(|e| (e.block, e.heading)).collect();
    } else {
        analyzer.count_as_page_numbers(&as_drawn.split_off(as_drawn.len() - numbers_in_cells));
        text_blocks = analyzer.blocks_of(as_drawn);
        for (i, block) in text_blocks.iter_mut().enumerate() {
            block.page_words = words.clone();
            let block = &*block;
            if !block.is_empty() {
                let text = block.text();
                log::debug!(
                    "Block type: {:?}, heading_level: {}, text preview: {}",
                    block.block_type,
                    block.heading_level,
                    {
                        let t = text
                            .char_indices()
                            .nth(50)
                            .map_or(text.as_str(), |(i, _)| &text[..i]);
                        t
                    }
                );
                let mark = block.heading_mark();
                let para_block = match block.block_type {
                    super::layout::BlockType::Heading => {
                        let level = block.heading_level.clamp(1, 6);
                        Block::Paragraph(super::inline::heading(block, level))
                    }
                    _ if is_code_block(block) => code_block(block),
                    super::layout::BlockType::Paragraph | super::layout::BlockType::Unknown => {
                        Block::Paragraph(styled_paragraph(block))
                    }
                    super::layout::BlockType::ListItem => {
                        Block::Paragraph(list_item_paragraph(block))
                    }
                };
                let is_text = matches!(para_block, Block::Paragraph(_));
                sources.push(is_text.then_some(Source::Text(i)));
                blocks.push((para_block, mark));
            }
        }
    }

    let first = sources.first().copied().flatten();
    let last = sources.last().copied().flatten();
    let block_at = |end: Option<Source>| match end? {
        Source::Text(i) => text_blocks.get(i),
        Source::Listing(_) => None,
    };
    let listing_at = |end: Option<Source>| match end? {
        Source::Listing(i) => numbered.get(i).copied(),
        Source::Text(_) => None,
    };
    let ends = PageEnds::of(&text_blocks, block_at(first), block_at(last))
        .with_listings(listing_at(first), listing_at(last));
    Ok((join_over_columns(blocks, &sources, &text_blocks), ends))
}

fn fallback_text_extraction_fn(
    analyzer: &super::layout::LayoutAnalyzer,
    page: &mut Page,
    page_num: u32,
    options: &ParseOptions,
) -> Result<()> {
    match analyzer.extract_page_spans(page_num) {
        Ok(mut spans) if !spans.is_empty() => {
            analyzer.filter_spans_for_page(&mut spans, page_num);
            let lines = analyzer.group_spans_into_lines_pub(spans);
            let text = super::inline::joined_lines(&lines, "\n", false);
            if !text.text.trim().is_empty() {
                page.add_paragraph(super::inline::paragraph(text));
            }
        }
        Ok(_) => {}
        Err(e) => {
            if options.error_mode == ErrorMode::Strict {
                return Err(e);
            }
            log::warn!("Failed to extract text from page {}: {}", page_num, e);
        }
    }
    Ok(())
}

/// Parse a PDF date string (D:YYYYMMDDHHmmSSOHH'mm'). Exposed as `pub(crate)` for `run_stream`.
pub(crate) fn parse_pdf_date_pub(s: &str) -> Option<jiff::Timestamp> {
    parse_pdf_date(s)
}

/// Parse a PDF date string (`D:YYYYMMDDHHmmSSOHH'mm'`) into the instant it names.
///
/// Every field after the year is optional (ISO 32000-1 §7.9.4); a missing month or day is 1 and a
/// missing time field is 0. `O` is `+`, `-` or `Z`: the local time is `UT` plus (or minus, or exactly)
/// the `HH'mm'` offset that follows, so `D:20240115103045+09'00'` is `2024-01-15T01:30:45Z`. A date
/// with no offset is read as UTC, and an offset outside the range a time zone can have is ignored
/// rather than discarding a date that is otherwise readable.
fn parse_pdf_date(s: &str) -> Option<jiff::Timestamp> {
    let s = s.strip_prefix("D:")?;

    // At minimum we need YYYY
    if s.len() < 4 {
        return None;
    }

    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let year: i16 = s.get(0..4)?.parse().ok()?;
    let field = |from: usize, default: i8| -> i8 {
        // A field counts only when both of its digits are inside the leading run of digits.
        if digits >= from + 2 {
            s[from..from + 2].parse().unwrap_or(default)
        } else {
            default
        }
    };

    let date = jiff::civil::DateTime::new(
        year,
        field(4, 1),
        field(6, 1),
        field(8, 0),
        field(10, 0),
        field(12, 0),
        0,
    )
    .ok()?;
    let offset = parse_pdf_date_offset(&s[digits.max(4)..]).unwrap_or(jiff::tz::Offset::UTC);
    offset.to_timestamp(date).ok()
}

/// The `OHH'mm'` tail of a PDF date; `None` when there is none or it cannot be an offset.
fn parse_pdf_date_offset(tail: &str) -> Option<jiff::tz::Offset> {
    let mut chars = tail.chars();
    let sign: i32 = match chars.next()? {
        '+' => 1,
        '-' => -1,
        // `Z` — and the legacy `Z00'00'` spelling — is UT.
        _ => return Some(jiff::tz::Offset::UTC),
    };
    let rest = chars.as_str();
    let two = |s: &str| -> Option<i32> {
        let digits = s.get(0..2)?;
        digits
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| digits.parse().ok())
            .flatten()
    };
    let hours = two(rest)?;
    // The minutes follow an apostrophe (`+09'30'`); a few writers omit it (`+0930`).
    let after_hours = rest.get(2..).unwrap_or("");
    let minutes = two(after_hours.strip_prefix('\'').unwrap_or(after_hours)).unwrap_or(0);
    jiff::tz::Offset::from_seconds(sign * (hours * 3600 + minutes * 60)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Table, TableCell, TableRow};

    fn grid(rows: &[&[&str]]) -> Table {
        let mut table = Table::new();
        for row in rows {
            table.add_row(TableRow::new(
                row.iter()
                    .map(|text| {
                        if text.is_empty() {
                            TableCell::empty()
                        } else {
                            TableCell::text(*text)
                        }
                    })
                    .collect(),
            ));
        }
        table
    }

    /// A chart's axis labels or a diagram's boxes come out of layout analysis as a grid of
    /// mostly empty cells: its rows are written as lines, every word kept.
    #[test]
    fn a_table_that_is_mostly_empty_cells_is_written_as_rows_of_text() {
        let table = grid(&[
            &["0.8 0.6", "", "", "", ""],
            &["", "", "RF Chain", "", ""],
            &["", "0.5", "", "", "1"],
        ]);
        let elements = table_elements(700.0, table);
        let texts: Vec<String> = elements
            .iter()
            .map(|e| match &e.block {
                Block::Paragraph(p) => p.plain_text(),
                other => panic!("not a paragraph: {other:?}"),
            })
            .collect();
        assert_eq!(texts, ["0.8 0.6", "RF Chain", "0.5  1"]);
    }

    #[test]
    fn a_table_with_its_cells_filled_stays_a_table() {
        let table = grid(&[&["Name", "Qty"], &["bolt", "4"], &["nut", ""]]);
        let elements = table_elements(700.0, table);
        assert!(matches!(elements.as_slice(), [e] if matches!(e.block, Block::Table(_))));
    }

    /// A worksheet to fill in names its columns and leaves the cells empty: a table.
    #[test]
    fn a_blank_worksheet_with_a_header_stays_a_table() {
        let table = grid(&[
            &[
                "Dimension",
                "",
                "Strengths",
                "Weaknesses",
                "Opportunities",
                "Threats",
            ],
            &["", "a. Community", "", "", "", ""],
            &["", "", "", "", "", ""],
            &["", "", "", "", "", ""],
            &["", "b. Outreach", "", "", "", ""],
            &["", "", "", "", "", ""],
        ]);
        assert!(!is_mostly_empty(&table));
    }

    /// A small table with a blank column is still a table: the share is of all cells.
    #[test]
    fn a_table_with_one_blank_column_stays_a_table() {
        let table = grid(&[&["a", "b", ""], &["c", "d", ""]]);
        assert!(!is_mostly_empty(&table));
    }

    #[test]
    fn raw_fallback_keeps_links_on_ordinary_body_text() {
        let content = b"BT /F1 10 Tf 72 700 Td (Label) Tj ET";
        let pdf = crate::parser::test_pdf::pdf(vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R/Annots[<</Subtype/Link/Rect[72 697 110 709]/A<</S/URI/URI(https://example.test/paper)>>>>]>>".to_vec(),
            crate::parser::test_pdf::stream(&format!("<</Length {}>>", content.len()), content),
            b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_vec(),
        ], 1);
        let backend = RawBackend::load_bytes(&pdf).unwrap();
        let analyzer = crate::parser::LayoutAnalyzer::new(&backend);
        let mut page = Page::letter(1);
        fallback_text_extraction_fn(&analyzer, &mut page, 1, &ParseOptions::default()).unwrap();
        assert_eq!(page.plain_text().trim(), "Label");
        let Block::Paragraph(paragraph) = &page.elements[0] else {
            panic!("paragraph");
        };
        assert!(
            matches!(&paragraph.content[0], InlineContent::Link { url, .. } if url == "https://example.test/paper")
        );
    }
    // Assembled in the test rather than read from disk -- see that module's docs.
    use crate::parser::test_pdf::{pdf, stream};

    /// Two lines, the first ending in a space, the second starting with one.
    fn two_line_block() -> super::super::layout::TextBlock {
        use super::super::layout::{BlockType, TextBlock, TextLine, TextSpan};
        let line = |text: &str, y: f32| {
            TextLine::from_spans(vec![TextSpan::new(
                text.to_string(),
                72.0,
                y,
                12.0,
                "Helvetica-Bold".to_string(),
            )])
        };
        TextBlock::new(
            vec![line("III. ", 700.0), line(" Regulatory cholesterol", 686.0)],
            BlockType::Paragraph,
        )
    }

    /// A block of `lines`, as the layout pass leaves it.
    fn block_of(lines: &[&str]) -> super::super::layout::TextBlock {
        use super::super::layout::{BlockType, TextBlock, TextLine, TextSpan};
        TextBlock::new(
            lines
                .iter()
                .enumerate()
                .map(|(i, text)| {
                    TextLine::from_spans(vec![TextSpan::new(
                        text.to_string(),
                        72.0,
                        700.0 - i as f32 * 14.0,
                        10.0,
                        "Batang".to_string(),
                    )])
                })
                .collect(),
            BlockType::Paragraph,
        )
    }

    /// A column `width` wide of `lines` as a producer draws them that writes each word as its
    /// own run, measured, with the word gaps as moves: every line but the last justified to
    /// the column by stretching its gaps, the last set with natural gaps. Each syllable is
    /// 10pt wide (an em), a natural word gap 3.5pt.
    fn justified_block(lines: &[&str], width: f32) -> super::super::layout::TextBlock {
        use super::super::layout::{BlockType, TextBlock, TextLine, TextSpan};
        let last = lines.len() - 1;
        let lines = lines.iter().enumerate().map(|(i, text)| {
            let words: Vec<&str> = text.split(' ').collect();
            let ink: f32 = words.iter().map(|w| w.chars().count() as f32 * 10.0).sum();
            let natural = ink + 3.5 * (words.len() - 1) as f32;
            let gap = if i == last || words.len() < 2 {
                3.5
            } else {
                3.5 + (width - natural) / (words.len() - 1) as f32
            };
            let mut x = 72.0;
            let spans = words
                .iter()
                .map(|word| {
                    let w = word.chars().count() as f32 * 10.0;
                    let span = TextSpan {
                        width: w,
                        width_measured: true,
                        ink_width: None,
                        ..TextSpan::new(
                            word.to_string(),
                            x,
                            700.0 - i as f32 * 14.0,
                            10.0,
                            "Batang".to_string(),
                        )
                    };
                    x += w + gap;
                    span
                })
                .collect();
            TextLine::from_spans(spans)
        });
        TextBlock::new(lines.collect(), BlockType::Paragraph)
    }

    /// Both joins — the plain text and the styled runs — give the same text.
    fn joined(lines: &[&str]) -> String {
        joined_block(&block_of(lines))
    }

    fn joined_block(block: &super::super::layout::TextBlock) -> String {
        let plain = block.text();
        assert_eq!(styled_paragraph(block).plain_text(), plain);
        plain
    }

    /// A justified column whose producer marks no word boundary with a space glyph: the
    /// lines that lack less of the column than most of a syllable end inside a word; the one
    /// with more room ends between words.
    #[test]
    fn a_justified_korean_column_shows_its_breaks_inside_words_by_how_full_lines_are() {
        let block = justified_block(
            &[
                // 211pt of 212: inside 둔화.
                "먼저 회의 결과 물가상승률이 매우 기조적인 둔",
                // 201pt: more than a syllable's room — between words.
                "화 흐름을 계속 지속하고 있지만 여전히 높은",
                // 211pt: inside 기준금리를.
                "수준이고 전망 등 불확실성도 큰 만큼 기준금리",
                "를 현재의 수준에서 유지하였다.",
            ],
            212.0,
        );
        assert_eq!(
            joined_block(&block),
            "먼저 회의 결과 물가상승률이 매우 기조적인 둔화 흐름을 계속 지속하고 있지만 \
             여전히 높은 수준이고 전망 등 불확실성도 큰 만큼 기준금리를 현재의 수준에서 \
             유지하였다."
        );
    }

    /// A line that lacks more of the column than a syllable and a space — here stretched
    /// across the column with 125pt of room — is a producer that breaks between words: no
    /// line's fullness is read as a break inside a word.
    #[test]
    fn a_column_with_a_roomy_line_keeps_every_korean_break_spaced() {
        let block = justified_block(
            &[
                "먼저 회의 결과 물가상승률이 매우 기조적인 둔",
                "화되는 흐름을 지속",
                "하고 있지만 여전히 높은 수준이었다.",
            ],
            212.0,
        );
        assert_eq!(
            joined_block(&block),
            "먼저 회의 결과 물가상승률이 매우 기조적인 둔 화되는 흐름을 지속 하고 있지만 여전히 \
             높은 수준이었다."
        );
    }

    /// Spaces written as glyphs inside the runs hide how far they were stretched, so the
    /// lines' fullness is not read at all.
    #[test]
    fn korean_lines_with_space_glyphs_inside_runs_are_not_read_by_fullness() {
        use super::super::layout::{BlockType, TextBlock, TextLine, TextSpan};
        let line = |text: &str, i: usize| {
            TextLine::from_spans(vec![TextSpan {
                width: 212.0,
                width_measured: true,
                ink_width: None,
                ..TextSpan::new(
                    text.to_string(),
                    72.0,
                    700.0 - i as f32 * 14.0,
                    10.0,
                    "Batang".to_string(),
                )
            }])
        };
        let block = TextBlock::new(
            vec![
                line("먼저 회의 결과 물가상승률이 매우 기조적인 둔", 0),
                line("화되는 흐름을 계속 지속하고 있지만 여전히 높은", 1),
                line("수준이었다.", 2),
            ],
            BlockType::Paragraph,
        );
        assert_eq!(
            joined_block(&block),
            "먼저 회의 결과 물가상승률이 매우 기조적인 둔 화되는 흐름을 계속 지속하고 있지만 \
             여전히 높은 수준이었다."
        );
    }

    #[test]
    fn a_korean_word_broken_across_lines_is_joined_whole() {
        // The producer writes a space at the breaks between words ("연 "), none inside one.
        assert_eq!(
            joined(&[
                "기준금리를 연 ",
                "3.50%에서 유",
                "지하였다. 물가가 둔",
                "화되었다."
            ]),
            "기준금리를 연 3.50%에서 유지하였다. 물가가 둔화되었다."
        );
    }

    /// Nothing in the lines' shape says where the words end; the page's own words do.
    #[test]
    fn a_korean_word_the_page_writes_whole_elsewhere_is_joined() {
        use super::super::korean_words::KoreanWords;
        let mut block = block_of(&["신청은 미리 금융", "위원회에 한다"]);
        assert_eq!(joined_block(&block), "신청은 미리 금융 위원회에 한다");
        let page = block_of(&["이 경우 금융위원회는 여부를 정한다"]);
        block.page_words = std::sync::Arc::new(KoreanWords::of(&page.lines[0].spans));
        assert_eq!(joined_block(&block), "신청은 미리 금융위원회에 한다");
    }

    #[test]
    fn a_particle_joins_the_word_above_it() {
        assert_eq!(
            joined(&["현재의 기준금리", "를 유지"]),
            "현재의 기준금리를 유지"
        );
    }

    /// A line with no room for the next syllable, over what ends words and is none, ends inside
    /// a word; over anything else the page has not said so.
    #[test]
    fn what_ends_words_joins_the_full_line_above_it() {
        assert_eq!(joined(&["기조적인 둔", "화 흐름"]), "기조적인 둔화 흐름");
        // A label set down the page, a syllable a line.
        assert_eq!(joined(&["통", "화", "신", "용"]), "통 화 신 용");
        // The line above had room for more.
        assert_eq!(
            joined(&["물가가 둔", "화 흐름을 지속하는 모습"]),
            "물가가 둔 화 흐름을 지속하는 모습"
        );
    }

    #[test]
    fn korean_breaks_keep_their_space_when_nothing_shows_the_producer_marks_words() {
        assert_eq!(
            joined(&["기조적인 둔", "화되는 흐름"]),
            "기조적인 둔 화되는 흐름"
        );
    }

    #[test]
    fn chinese_and_japanese_lines_join_without_a_space() {
        assert_eq!(joined(&["这是一个", "测试。"]), "这是一个测试。");
        assert_eq!(joined(&["これはテス", "トです。"]), "これはテストです。");
    }

    #[test]
    fn latin_lines_still_join_with_a_space() {
        assert_eq!(
            joined(&["the first line ", "and the", "second"]),
            "the first line and the second"
        );
    }

    #[test]
    fn a_line_break_is_one_space_in_plain_text() {
        assert_eq!(two_line_block().text(), "III. Regulatory cholesterol");
    }

    #[test]
    fn a_line_break_is_one_space_in_styled_runs() {
        let para = styled_paragraph(&two_line_block());
        assert_eq!(para.plain_text(), "III. Regulatory cholesterol");
    }

    #[test]
    fn test_parse_pdf_date() {
        let date = parse_pdf_date("D:20240115103045").unwrap();
        assert_eq!(date.to_string(), "2024-01-15T10:30:45Z");
    }

    #[test]
    fn test_parse_pdf_date_minimal() {
        let date = parse_pdf_date("D:2024").unwrap();
        assert_eq!(date.to_string(), "2024-01-01T00:00:00Z");
    }

    /// ISO 32000-1 §7.9.4: the fields are local time and the `O HH'mm'` tail says how far from UT.
    #[test]
    fn test_parse_pdf_date_applies_the_utc_offset() {
        let utc = |s: &str| parse_pdf_date(s).unwrap().to_string();
        assert_eq!(utc("D:20240115103045+09'00'"), "2024-01-15T01:30:45Z");
        assert_eq!(utc("D:20240115103045-05'30'"), "2024-01-15T16:00:45Z");
        assert_eq!(utc("D:20240115103045Z"), "2024-01-15T10:30:45Z");
        assert_eq!(utc("D:20240115103045Z00'00'"), "2024-01-15T10:30:45Z");
        // Writers omit the closing apostrophe, the apostrophes, or the minutes.
        assert_eq!(utc("D:20240115103045+09'00"), "2024-01-15T01:30:45Z");
        assert_eq!(utc("D:20240115103045+0930"), "2024-01-15T01:00:45Z");
        assert_eq!(utc("D:20240115103045+09"), "2024-01-15T01:30:45Z");
        // The offset moves the date across a day, month and year boundary.
        assert_eq!(utc("D:20240101003000+01'00'"), "2023-12-31T23:30:00Z");
        // Fields after the year are optional and the offset still applies.
        assert_eq!(utc("D:2024+01'00'"), "2023-12-31T23:00:00Z");
        assert_eq!(utc("D:202401151030-02'00'"), "2024-01-15T12:30:00Z");
    }

    #[test]
    fn test_parse_pdf_date_ignores_an_impossible_offset() {
        // 99 hours is no zone: the date is still read, as UTC.
        let date = parse_pdf_date("D:20240115103045+99'00'").unwrap();
        assert_eq!(date.to_string(), "2024-01-15T10:30:45Z");
    }

    #[test]
    fn metadata_dates_round_trip_as_utc_strings() {
        let metadata = crate::model::Metadata {
            created: parse_pdf_date("D:20240115103045"),
            ..Default::default()
        };
        let mut json = serde_json::to_value(metadata).unwrap();
        assert_eq!(json["created"], "2024-01-15T10:30:45Z");
        assert!(json["modified"].is_null());

        json["created"] = serde_json::json!("2024-01-15T11:30:45.123+01:00");
        let metadata: crate::model::Metadata = serde_json::from_value(json).unwrap();
        assert_eq!(
            metadata.created.unwrap().to_string(),
            "2024-01-15T10:30:45.123Z"
        );
    }

    use crate::parser::layout::TextSpan;
    use crate::parser::table_detector::TableRowData;

    fn span_at(text: &str, x: f32, width: f32) -> TextSpan {
        TextSpan {
            width,
            width_measured: true,
            ink_width: None,
            ..TextSpan::new(text.to_string(), x, 500.0, 12.0, "Helvetica".into())
        }
    }

    #[test]
    fn test_low_confidence_row_text_keeps_a_toc_line_as_printed() {
        // A TOC line ("Chapter 1 .......... 6") is exactly the multi-span shape
        // that can make a table detector misclassify it as a low-confidence
        // table row — the fallback join reads it as the page prints it.
        let row = TableRowData {
            y: 500.0,
            spans: vec![
                span_at("Chapter 1", 100.0, 54.0),
                span_at("....................", 160.0, 120.0),
                span_at("6", 290.0, 6.0),
            ],
            sources: Vec::new(),
        };

        assert_eq!(
            low_confidence_row_text(&row),
            "Chapter 1  ....................  6"
        );
    }

    #[test]
    fn test_low_confidence_row_text_leaves_ordinary_rows_untouched() {
        let row = TableRowData {
            y: 500.0,
            spans: vec![span_at("Name", 100.0, 30.0), span_at("Value", 200.0, 30.0)],
            sources: Vec::new(),
        };

        assert_eq!(low_confidence_row_text(&row), "Name  Value");
    }
    /// One shared image XObject must cost one resource entry, whatever the page count.
    ///
    /// The key built a few hundred lines above is `page{n}_{name}`, a key space with no way to
    /// say "the same image", so extraction used to emit one entry per page: a logo in a 40-page
    /// document became 40 entries, 40 copies in `page.images`, and 40 VLM calls. The counts are
    /// checked across several page counts because the old behaviour was exactly linear in them,
    /// and a fix that only worked for small documents would still pass a single-size check.
    ///
    /// The fixture is built here rather than in `tests/common/` because what is being measured
    /// is this file's keying decision, and because a `#[cfg(test)]` unit test rides the library
    /// test binary -- which matters on a machine whose application-control policy blocks freshly
    /// built integration-test executables.
    fn shared_logo_pdf(pages: usize) -> Vec<u8> {
        let first_page_obj = 4usize;
        let font_obj = first_page_obj + pages * 2;
        let kids: Vec<String> = (0..pages)
            .map(|i| format!("{} 0 R", first_page_obj + i * 2))
            .collect();

        let mut objects: Vec<Vec<u8>> = vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            format!("<</Type/Pages/Kids[{}]/Count {}>>", kids.join(" "), pages).into_bytes(),
            // Object 3: the single image every page's resource dictionary points at. A
            // `/DCTDecode` stub, because an unfiltered sample has no recognisable format and
            // `convert_resource_xobject` drops it as unsupported before any of this matters.
            stream(
                "<</Type/XObject/Subtype/Image/Width 100/Height 100/ColorSpace/DeviceGray/BitsPerComponent 8/Filter/DCTDecode/Length 10>>",
                &[0xFFu8, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0xFF, 0xD9],
            ),
        ];

        for i in 0..pages {
            let content_obj = first_page_obj + i * 2 + 1;
            objects.push(
                format!(
                    "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</XObject<</Logo 3 0 R>>/Font<</F1 {font_obj} 0 R>>>>/Contents {content_obj} 0 R>>"
                )
                .into_bytes(),
            );
            let content = format!(
                "q 100 0 0 40 20 780 cm /Logo Do Q\nBT /F1 12 Tf 72 700 Td (Page {}) Tj ET\n",
                i + 1
            );
            objects.push(stream(
                &format!("<</Length {}>>", content.len()),
                content.as_bytes(),
            ));
        }
        objects.push(b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_vec());

        pdf(objects, 1)
    }

    #[test]
    fn one_shared_image_becomes_one_resource_entry_per_page() {
        for pages in [1usize, 2, 8, 40] {
            let pdf = shared_logo_pdf(pages);
            let options = ParseOptions {
                extract_resources: true,
                ..Default::default()
            };
            let doc = PdfParser::from_bytes_with_options(&pdf, options)
                .expect("the fixture parses")
                .parse()
                .expect("the fixture parses");

            let images: Vec<_> = doc
                .resources()
                .map(|(_, r)| r)
                .filter(|r| !r.data.is_empty())
                .collect();
            let distinct: std::collections::HashSet<&[u8]> =
                images.iter().map(|r| r.data.as_slice()).collect();

            assert_eq!(
                distinct.len(),
                1,
                "pages={pages}: the document holds exactly one image, whatever extraction did"
            );
            assert_eq!(
                images.len(),
                1,
                "pages={pages}: one image in the file is one entry out, however many pages drew it"
            );
        }
    }
    #[test]
    fn the_surviving_reference_is_the_first_occurrence_in_reading_order() {
        // Which occurrence keeps the id has to be a property of the document, not of how many
        // threads parsed it -- `parse_single_page` runs on a parallel path in `stream.rs`.
        let pdf = shared_logo_pdf(6);
        let options = ParseOptions {
            extract_resources: true,
            ..Default::default()
        };

        let ids: Vec<String> = (0..3)
            .map(|_| {
                let doc = PdfParser::from_bytes_with_options(&pdf, options.clone())
                    .expect("the fixture parses")
                    .parse()
                    .expect("the fixture parses");
                doc.pages
                    .iter()
                    .flat_map(|p| p.elements.iter())
                    .find_map(|b| match b {
                        Block::Image { resource_id, .. } => Some(resource_id.clone()),
                        _ => None,
                    })
                    .expect("the logo is drawn on page 1")
            })
            .collect();

        assert!(
            ids[0].starts_with("page1_"),
            "the first page's occurrence should win, got {}",
            ids[0]
        );
        assert!(
            ids.iter().all(|id| *id == ids[0]),
            "the winner must not depend on the run: {ids:?}"
        );
    }

    #[test]
    fn every_page_still_reports_its_image_and_points_at_a_resource_that_exists() {
        // Collapsing the inventory must not cost a page its picture: each page keeps its own
        // Image block, and the id that block carries has to resolve.
        let pages = 5;
        let pdf = shared_logo_pdf(pages);
        let options = ParseOptions {
            extract_resources: true,
            ..Default::default()
        };
        let doc = PdfParser::from_bytes_with_options(&pdf, options)
            .expect("the fixture parses")
            .parse()
            .expect("the fixture parses");

        let known: std::collections::HashSet<&str> = doc
            .pages
            .iter()
            .flat_map(|p| p.images.iter())
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(known.len(), 1, "one picture, one surviving entry");

        for page in &doc.pages {
            let blocks: Vec<&str> = page
                .elements
                .iter()
                .filter_map(|b| match b {
                    Block::Image { resource_id, .. } => Some(resource_id.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(
                blocks.len(),
                1,
                "page {} lost its image block to deduplication",
                page.number
            );
            assert!(
                known.contains(blocks[0]),
                "page {} points at {}, which no longer exists",
                page.number,
                blocks[0]
            );
        }
    }

    #[test]
    fn images_that_merely_look_alike_are_kept_apart() {
        // The whole pass turns on byte equality. A fixture whose pages carry *different*
        // pictures must come through untouched, or deduplication is silently losing content.
        let pdf = two_distinct_images_pdf();
        let options = ParseOptions {
            extract_resources: true,
            ..Default::default()
        };
        let doc = PdfParser::from_bytes_with_options(&pdf, options)
            .expect("the fixture parses")
            .parse()
            .expect("the fixture parses");

        let images: Vec<_> = doc
            .resources()
            .map(|(_, r)| r)
            .filter(|r| !r.data.is_empty())
            .collect();
        assert_eq!(images.len(), 2, "two different pictures stay two resources");
    }
    /// Two pages, each drawing a *different* image -- the control for the deduplication pass.
    fn two_distinct_images_pdf() -> Vec<u8> {
        let jpeg = |tail: u8| -> Vec<u8> {
            stream(
                "<</Type/XObject/Subtype/Image/Width 100/Height 100/ColorSpace/DeviceGray/BitsPerComponent 8/Filter/DCTDecode/Length 10>>",
                &[0xFFu8, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, tail, 0xFF, 0xD9],
            )
        };

        let objects: Vec<Vec<u8>> = vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[5 0 R 7 0 R]/Count 2>>".to_vec(),
            jpeg(0x46),
            jpeg(0x47),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</XObject<</Pic 3 0 R>>>>/Contents 6 0 R>>".to_vec(),
            stream("<</Length 34>>", b"q 100 0 0 40 20 780 cm /Pic Do Q\n\n"),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</XObject<</Pic 4 0 R>>>>/Contents 8 0 R>>".to_vec(),
            stream("<</Length 34>>", b"q 100 0 0 40 20 780 cm /Pic Do Q\n\n"),
        ];

        pdf(objects, 1)
    }
}
