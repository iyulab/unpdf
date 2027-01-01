//! Page-level types.

use super::{Paragraph, Resource, Table};
use crate::parser::backend::TextSuppression;
use crate::parser::TextSpan;
use serde::{Deserialize, Serialize};

/// A font whose text runs were discarded on a page, and why.
///
/// Attributes [`Page::suppressed_text_runs`] and [`Page::suppressed_text_codes`] to the fonts
/// that caused them: the sums of `runs` and of `codes` over a page's
/// [`Page::unreadable_fonts`] equal that page's `suppressed_text_runs` and
/// `suppressed_text_codes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadableFont {
    /// The font's `/BaseFont`, as written (a subset prefix such as `ABCDEF+` is kept).
    /// The font's resource name (the key in the page's `/Font`) when it has no `/BaseFont`.
    pub name: String,

    /// Why the font's runs were discarded. Serialized as a stable `snake_case` string
    /// (`composite_unresolved`, `binary_density`, `unmapped_codes`); consumers must treat a
    /// value they do not know as a generic "unreadable".
    pub reason: TextSuppression,

    /// Text runs of this font discarded for this reason on the page.
    pub runs: usize,

    /// Codes in those runs, as [`Page::suppressed_text_codes`] counts them.
    #[serde(default)]
    pub codes: u32,
}

/// A page number left out of a page's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OmittedPageNumber {
    /// The number as the page writes it: `17`, `- 17 -`, `Page 17 of 20`.
    pub text: String,

    /// The other text on its line, which stays in the page: a running head or foot, or the label
    /// of a value taken for a page number. Empty when there is none.
    pub line: String,
}

/// Text of a page that a viewer does not show, with why. The OCR layer of a scan -- a page an image
/// covers and nearly all of whose text is unseen -- is not listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnseenText {
    /// Serialized as a stable `snake_case` string (`invisible_mode`, `transparent`, `tiny`,
    /// `background_color`, `covered`); consumers must treat a value they do not know as a generic "not
    /// seen".
    pub reason: UnseenReason,

    /// The text, runs that follow one another joined.
    pub text: String,

    /// Whether the text lies on an image, nearly all of whose text is unseen like it: the layer that
    /// makes a picture of text searchable. What it says may well be seen -- in the image.
    /// `ParseOptions::omit_unseen_text` keeps such text.
    pub image_layer: bool,
}

/// Why text does not show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum UnseenReason {
    /// Drawn in rendering mode 3, which paints nothing.
    InvisibleMode,
    /// Filled with an opacity of 0.
    Transparent,
    /// Set at most 1 point high.
    Tiny,
    /// Filled with the color of what is under it, where that is one plain color: the page, taken
    /// as white, or a filled rectangle.
    BackgroundColor,
    /// Painted over with an opaque rectangle, as a box drawn to redact it does.
    Covered,
}

/// What the first block of a page goes on with from the page before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Continuation {
    /// Its last paragraph, between two words.
    Paragraph,
    /// The last word of its last paragraph, as Korean, Chinese and Japanese lines may break.
    Word,
    /// Its last block of code, whose lines are numbered on from one page to the other.
    Code,
}

impl Continuation {
    /// Whether `above`, the last block of a page, and `below`, the first of the next, can be the
    /// two halves of what goes on so.
    pub fn joins(self, above: &Block, below: &Block) -> bool {
        let is_text = |b: &Block| matches!(b, Block::Paragraph(p) if !p.is_empty());
        let is_code = |b: &Block| matches!(b, Block::Code { .. });
        match self {
            Self::Paragraph | Self::Word => is_text(above) && is_text(below),
            Self::Code => is_code(above) && is_code(below),
        }
    }

    /// What stands between the text of the two halves once they are one.
    pub fn separator(self) -> &'static str {
        match self {
            Self::Paragraph => " ",
            Self::Word => "",
            Self::Code => "\n",
        }
    }
}

/// A single page in the document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page {
    /// Page number (1-indexed)
    pub number: u32,

    /// Page width in points (1 point = 1/72 inch): the page's `/MediaBox` as written, with
    /// neither `/CropBox` nor `/Rotate` applied. The size a page is *displayed* at, which is what
    /// a rendered page measures, is `PdfParser::page_size` (feature `raster`).
    pub width: f32,

    /// Page height in points, as [`width`](Self::width) is the width: the `/MediaBox`.
    pub height: f32,

    /// Content blocks on the page
    pub elements: Vec<Block>,

    /// Whether the page opens in the middle of the paragraph or the numbered listing the page
    /// before ends with, by the layout of both. The two halves stay on their pages here; Markdown
    /// and plain text written of the whole document have them as one, unless pages are marked.
    /// Omitted from JSON when the page starts with something of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues_previous: Option<Continuation>,

    /// Page rotation in degrees (0, 90, 180, 270): the page's `/Rotate`, how far clockwise
    /// it is turned for display. `width` and `height` are the unrotated page box's.
    pub rotation: u16,

    /// 이 페이지에 포함된 이미지 리소스. `(resource_id, resource)` 형식.
    /// `Block::Image { resource_id, .. }` 의 id 와 동일하며, 스트리밍 writer
    /// 가 페이지 파싱 직후 즉시 디스크로 flush 할 수 있도록 제공.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<(String, Resource)>,

    /// The page's text runs with their positions, when `ParseOptions::keep_text_spans` asks for
    /// them: the runs `elements` is built from, before they are put in reading order. A page number,
    /// which no block holds, is among them.
    ///
    /// `x` and `y` are in points from the lower left corner of the page as shown (its `/CropBox` and
    /// `/Rotate` applied), as an image block's `placements` are. Never part of the JSON.
    #[serde(skip)]
    pub text_spans: Vec<TextSpan>,

    /// 이 페이지의 OCR 텍스트 레이어가 읽을 수 없다고 판단되어 폐기된 경우 `true`.
    /// 스캔 이미지 위의 투명 텍스트가 아무 의미도 이루지 못할 때만 설정된다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ocr_text_suppressed: bool,
    /// Text runs the font decoder could not read and discarded on this page.
    ///
    /// Non-zero means the page is missing content the document held. Unlike
    /// `ocr_text_suppressed` this counts runs, not the page as a whole — a page can
    /// lose a few runs and still carry most of its text.
    pub suppressed_text_runs: usize,

    /// The fonts behind [`Self::suppressed_text_runs`]: one entry per distinct font and
    /// reason, in the order each first lost a run on the page. Empty when nothing was
    /// discarded. Omitted from JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable_fonts: Vec<UnreadableFont>,

    /// Fonts whose text on this page was read with damaged data, by the name
    /// [`UnreadableFont::name`] gives: a `/ToUnicode`, an `/Encoding` CMap or a font program that
    /// does not decode, or whose compressed data stops before its end or fails its checksum. Their
    /// text is read with what is left, so it may hold wrong characters or miss some. Omitted from
    /// JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub damaged_fonts: Vec<String>,

    /// Text a viewer does not show, with why: it is in the page's text all the same, for the
    /// caller to judge. Not judged, and so not listed: text over an image, a shading, a pattern or
    /// a shape that is not a rectangle, or painted over with one; text drawn sideways or only
    /// outlined. Omitted from JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unseen_text: Vec<UnseenText>,

    /// Codes in the runs counted by [`Self::suppressed_text_runs`], whatever their rendering
    /// mode, to weigh the text lost against `painted_text_chars` and `invisible_text_chars`.
    ///
    /// A simple font's code is a byte; a composite font's is as long as its `/Encoding` makes
    /// it and counts only when its glyph advances; a string the `/Encoding` cannot split counts
    /// none. The [`UnreadableFont::codes`] sum to it, so `unmapped_codes` entries, whose glyphs
    /// the page may show, can be left out. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub suppressed_text_codes: u32,

    /// Content streams of this page that could not be decoded whole, those of the Form XObjects
    /// it paints among them, and forms left out: nested more than 32 deep, or painted again past
    /// a million operators in all.
    ///
    /// Lenient parsing keeps what can be read: nothing of a stream that does not decode — an
    /// empty page when it was the page's only one, which otherwise reads exactly like a blank
    /// page — and of a damaged one (compressed data that stops before its end or fails its
    /// checksum) what was decoded, which may be short or hold wrong characters. Non-zero means the page is missing content. Strict
    /// parsing fails the page instead, so this is only ever non-zero under lenient.
    #[serde(default)]
    pub undecodable_content_streams: usize,

    /// 콘텐츠 스트림의 텍스트 쇼잉 오퍼레이터(`Tj`/`TJ`/`'`/`"`) 수.
    /// 0이면서 `image_op_count > 0` 이면 텍스트 레이어 없는 스캔 페이지,
    /// 둘 다 0이면 진짜 빈 페이지 — 소비자가 이 둘을 구분하는 판별자.
    /// JSON에서는 0일 때 생략된다(부재 = 0).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub text_op_count: u32,

    /// Image paints: `Do` operators that paint an image (or anything that is not a Form
    /// XObject) and inline images (`BI`), including those inside the forms the page paints.
    /// Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub image_op_count: u32,

    /// Form XObject paints: `Do` operators that paint a form. A form's content is part of
    /// the page -- its text is counted in `text_op_count`, its images in `image_op_count` --
    /// so this says how the page was assembled, not what it shows. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub form_op_count: u32,

    /// Path-filling operators (`f`, `F`, `f*`, `B`, `B*`, `b`, `b*`), including those inside
    /// the forms the page paints. Glyphs drawn as filled outlines show as text but carry
    /// none: many fills with no text operator. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub fill_op_count: u32,

    /// Path-stroking operators (`S`, `s`, `B`, `B*`, `b`, `b*`), including those inside the forms
    /// the page paints; one that fills as well is in both counts. A chart or a diagram drawn in
    /// lines has many, and otherwise reads as a page of text. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stroke_op_count: u32,

    /// Image XObjects on this page recognized as images but not extractable in the
    /// current output format (unsupported color space or bit depth), so dropped.
    #[serde(default)]
    pub unsupported_image_count: usize,

    /// Share of the page's visible region (its crop box) that images show in, 0 to 1: the
    /// union of every image paint's rectangle (XObject or inline, inside forms too), clipped
    /// to the crop box and the clipping path it is painted through. Near 1 with
    /// little text is a scan; a logo is a few hundredths. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub image_coverage: f32,

    /// The part of `image_coverage` the bilevel images make up, 0 to 1: the union of the
    /// paints of image masks, images of one bit per component, and CCITT or JBIG2 coded
    /// images, read from their dictionaries without decoding. A black-and-white page scan is
    /// bilevel; a photograph is not. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub bilevel_image_coverage: f32,

    /// Text runs whose baseline is not horizontal left to right — rotated, vertical or
    /// upside-down text. The reading order treats every run as horizontal, so text set
    /// this way may come out in the wrong order. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotated_text_runs: u32,

    /// Characters other than whitespace drawn in a rendering mode that paints nothing (3, or
    /// 7, which only adds to the clipping path, when nothing is painted inside that clip): the
    /// OCR layer of a searchable scan, or text meant to be found and not seen. Their text is
    /// extracted although nothing shows it, unless the OCR layer was dropped
    /// (`ocr_text_suppressed`), which leaves this count as it was. Against `painted_text_chars` it weighs an invisible layer against the text
    /// that shows. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub invisible_text_chars: u32,

    /// Characters other than whitespace drawn in a rendering mode that paints them (or in
    /// mode 7 with something painted inside its clip), outside what the clipping path hides.
    /// Painted is not visible: white text on white, a zero alpha, or text under an opaque
    /// image is painted. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub painted_text_chars: u32,

    /// Those of `painted_text_chars` whose baseline is in the top or bottom tenth of the
    /// page as shown (its `/Rotate` applied), where running heads and page numbers sit: a
    /// scan whose only text is its folio has all its painted text there. A geometric count,
    /// not the tagged-PDF pagination artifacts. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub margin_text_chars: u32,

    /// Non-whitespace Unicode scalar values removed by the page-number filters, including
    /// decorations such as `Page` or dashes. Counts characters, not semantic page numbers or
    /// text runs; saturates at `u32::MAX`. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub omitted_page_number_chars: u32,

    /// The page numbers left out, each with what else its line says, to check that none was a
    /// value. The running heads and feet `ParseOptions::omit_running_heads` leaves out are not
    /// among them. Omitted from JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omitted_page_numbers: Vec<OmittedPageNumber>,

    /// A link bound or unsupported text association limited URI preservation. Text and
    /// proven links remain; unread annotations or incomplete indexing clear all page links.
    /// Missing means false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link_annotations_incomplete: bool,

    /// Text runs the clipping path or the page box hides entirely. Their text is left out,
    /// as it does not show. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub clipped_text_runs: u32,

    /// Non-whitespace characters of text in layers (optional content) the document leaves off:
    /// a viewer does not show them when it opens the file, so they are left out of the text
    /// unless `ParseOptions::include_hidden_layers` is set. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hidden_layer_text_chars: u32,

    /// Text runs whose text is only whitespace: they space the words around them and show
    /// nothing of their own. A blank run the clip hides is in neither this count nor
    /// `clipped_text_runs`. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub blank_text_runs: u32,
    /// Codes a composite font's `ToUnicode` and own data give no character although their
    /// glyph advances, in runs that give other text. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub undecoded_text_codes: u32,

    /// Ruling-line grids drawn on the page. More grids than `ruled_tables` means a drawn
    /// grid produced no table. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ruled_grids: u32,

    /// Tables built from the page's ruling-line grids (tables found from text alignment
    /// alone are not counted). Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ruled_tables: u32,

    /// Text regions the reading order read one after another — columns, and the bands a
    /// heading or a full-width line divides them into. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub reading_regions: u32,

    /// The most of those regions set side by side at any height: 1 for a single column,
    /// 2 for two columns. Omitted from JSON when 0 (no text).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub column_count: u32,

    /// Regions read line by line across although a whitespace channel divides their text
    /// into two sides that each look like a column of text: the rules that split columns
    /// declined, so the reading order there is a guess. Omitted from JSON when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ambiguous_layout_regions: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn is_zero_f32(n: &f32) -> bool {
    *n == 0.0
}

impl Page {
    /// Create a new page with the given dimensions.
    pub fn new(number: u32, width: f32, height: f32) -> Self {
        Self {
            number,
            width,
            height,
            elements: Vec::new(),
            continues_previous: None,
            rotation: 0,
            images: Vec::new(),
            text_spans: Vec::new(),
            ocr_text_suppressed: false,
            suppressed_text_runs: 0,
            unreadable_fonts: Vec::new(),
            damaged_fonts: Vec::new(),
            unseen_text: Vec::new(),
            suppressed_text_codes: 0,
            undecodable_content_streams: 0,
            text_op_count: 0,
            image_op_count: 0,
            form_op_count: 0,
            fill_op_count: 0,
            stroke_op_count: 0,
            unsupported_image_count: 0,
            image_coverage: 0.0,
            bilevel_image_coverage: 0.0,
            rotated_text_runs: 0,
            invisible_text_chars: 0,
            painted_text_chars: 0,
            margin_text_chars: 0,
            omitted_page_number_chars: 0,
            omitted_page_numbers: Vec::new(),
            link_annotations_incomplete: false,
            clipped_text_runs: 0,
            hidden_layer_text_chars: 0,
            blank_text_runs: 0,
            undecoded_text_codes: 0,
            ruled_grids: 0,
            ruled_tables: 0,
            reading_regions: 0,
            column_count: 0,
            ambiguous_layout_regions: 0,
        }
    }

    /// Create a new page with standard Letter size (8.5 x 11 inches).
    pub fn letter(number: u32) -> Self {
        Self::new(number, 612.0, 792.0) // 8.5 * 72, 11 * 72
    }

    /// Create a new page with standard A4 size (210 x 297 mm).
    pub fn a4(number: u32) -> Self {
        Self::new(number, 595.0, 842.0) // 210mm * 2.834, 297mm * 2.834
    }

    /// Add a block to the page.
    pub fn add_block(&mut self, block: Block) {
        self.elements.push(block);
    }

    /// Add a paragraph to the page.
    pub fn add_paragraph(&mut self, paragraph: Paragraph) {
        self.elements.push(Block::Paragraph(paragraph));
    }

    /// Add a table to the page.
    pub fn add_table(&mut self, table: Table) {
        self.elements.push(Block::Table(table));
    }

    /// Get plain text content of the page.
    pub fn plain_text(&self) -> String {
        self.elements
            .iter()
            .filter_map(|block| {
                let mut text = String::new();
                block.append_plain_text(&mut text);
                (!text.is_empty()).then_some(text)
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// What stands between the text of `previous` and this page's when a paragraph or a listing
    /// goes on from one to the other and nothing comes between its halves; `None` when each ends
    /// and starts blocks of its own.
    pub fn join_to(&self, previous: &Page) -> Option<&'static str> {
        let goes_on = self.continues_previous?;
        let (above, below) = (previous.elements.last()?, self.elements.first()?);
        let adjacent = previous.number.checked_add(1) == Some(self.number);
        (adjacent && goes_on.joins(above, below)).then(|| goes_on.separator())
    }

    /// Check if the page is empty (no content blocks).
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// Get the number of blocks on the page.
    pub fn block_count(&self) -> usize {
        self.elements.len()
    }

    /// Get page dimensions as (width, height) tuple.
    pub fn dimensions(&self) -> (f32, f32) {
        (self.width, self.height)
    }

    /// Check if the page is in landscape orientation.
    pub fn is_landscape(&self) -> bool {
        self.width > self.height
    }
}

impl Default for Page {
    fn default() -> Self {
        Self::letter(1)
    }
}

/// Where a page paints an image: the box around it as shown, less what clipping or the edge of
/// the page hides.
///
/// In points from the lower left corner of the page as shown -- the page [`Page::width`] by
/// [`Page::height`] describes, `/Rotate` applied -- with y going up.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImagePlacement {
    /// Left edge.
    pub x: f32,
    /// Lower edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

/// A content block on a page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    /// A paragraph of text
    Paragraph(Paragraph),

    /// A table
    Table(Table),

    /// An image reference
    Image {
        /// Resource ID for the image
        resource_id: String,
        /// Alternative text
        alt_text: Option<String>,
        /// Width of the image itself, in pixels.
        #[serde(default)]
        pixel_width: Option<u32>,
        /// Height of the image itself, in pixels.
        #[serde(default)]
        pixel_height: Option<u32>,
        /// Where the page paints the image, once for each time it does, in painting order.
        /// Empty for an image only a tiling pattern paints.
        #[serde(default)]
        placements: Vec<ImagePlacement>,
    },

    /// A horizontal rule / separator
    HorizontalRule,

    /// A page break marker
    PageBreak,

    /// A section break marker
    SectionBreak,

    /// Preformatted text set in a fixed-pitch font, such as a program listing: its lines as
    /// printed, each indented by the spaces its offset from the block's left edge amounts to,
    /// with no joining, escaping or clean-up. The Markdown renderer writes it as a fenced code
    /// block; plain text and JSON carry the lines as they are.
    Code {
        /// The lines, joined by `\n`.
        content: String,
    },

    /// Raw/unstructured content
    Raw {
        /// Raw content text
        content: String,
    },
}

impl Block {
    /// Append the plain-text representation of this block to `out`.
    ///
    /// Produces the same text as calling `plain_text()` on the underlying
    /// variant (Paragraph / Table / etc.); a code or raw block contributes its content as it
    /// is. [`Page::plain_text`] reads every block through this.
    pub fn append_plain_text(&self, out: &mut String) {
        match self {
            Block::Paragraph(p) => out.push_str(&p.plain_text()),
            Block::Table(t) => out.push_str(&t.plain_text()),
            Block::Code { content } | Block::Raw { content } => out.push_str(content),
            // Image, HorizontalRule, PageBreak, SectionBreak contribute no text.
            _ => {}
        }
    }

    /// Create an image block.
    pub fn image(resource_id: impl Into<String>) -> Self {
        Block::Image {
            resource_id: resource_id.into(),
            alt_text: None,
            pixel_width: None,
            pixel_height: None,
            placements: Vec::new(),
        }
    }

    /// Check if this block is a paragraph.
    pub fn is_paragraph(&self) -> bool {
        matches!(self, Block::Paragraph(_))
    }

    /// Check if this block is a table.
    pub fn is_table(&self) -> bool {
        matches!(self, Block::Table(_))
    }

    /// Check if this block is an image.
    pub fn is_image(&self) -> bool {
        matches!(self, Block::Image { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_page_new() {
        let page = Page::new(1, 612.0, 792.0);
        assert_eq!(page.number, 1);
        assert_eq!(page.width, 612.0);
        assert_eq!(page.height, 792.0);
        assert!(page.is_empty());
    }

    #[test]
    fn test_page_letter_a4() {
        let letter = Page::letter(1);
        assert!(!letter.is_landscape());

        let a4 = Page::a4(1);
        assert!(!a4.is_landscape());
    }

    #[test]
    fn test_block_variants() {
        let img = Block::image("img1");
        assert!(img.is_image());
        assert!(!img.is_paragraph());
    }
}
