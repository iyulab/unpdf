//! Layout analysis for PDF documents.
//!
//! This module provides text extraction with position and font information,
//! enabling proper heading detection, paragraph separation, and structure analysis.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::backend::{
    get_number_from_value, ContentOp, DecodedRun, ObjectId, PdfBackend, PdfValue, ResourceScope,
    TextSuppression,
};
use super::clip::{Bounds, ClipTracker};
use super::heading_levels::{HeadingMark, HeadingSign};
use super::korean_words::KoreanWords;
use super::link::{LinkAnnotations, LinkArea, LinkSpanStyle, PageLinks, TextLink};
use super::numbering::{Folio, Folios, Place};
use super::page_turn::PageTurn;
use super::text_ranges::{copy_ranges, push_range};
use super::text_state::Shift;
use crate::error::{Error, Result};
use crate::hyphen::{DASHES, HYPHENS};
use crate::model::{ImagePlacement, OmittedPageNumber, UnreadableFont, UnseenText};

/// A text span with position and style information.
#[derive(Debug, Clone)]
pub struct TextSpan {
    /// The text content
    pub text: String,
    /// URI ownership of exact UTF-8 byte ranges, independent of layout segmentation.
    pub links: Vec<TextLink>,
    /// X position (left edge)
    pub x: f32,
    /// Y position (baseline)
    pub y: f32,
    /// Width of the text
    pub width: f32,
    /// Whether `width` is the run's advance from the font's glyph widths. Otherwise it is an
    /// estimate from the characters and the font size — a plausible box, too coarse to
    /// measure gaps with.
    pub width_measured: bool,
    /// How far the run's inked glyphs reach from `x`: `width` less the advance of its trailing
    /// word spaces, as measured — `Tw` and `Tc` included, which can make a justified line's
    /// last space many times its nominal width. `None` when the widths were not measured, or
    /// when a trailing space could not be told from a glyph (a space in a multi-byte font is
    /// not a word space to `Tw`, and is not marked as one).
    pub ink_width: Option<f32>,
    /// Font size in points
    pub font_size: f32,
    /// Font name (e.g., "Helvetica-Bold")
    pub font_name: String,
    /// Whether the font appears to be bold
    pub is_bold: bool,
    /// Whether the font appears to be italic
    pub is_italic: bool,
    /// Whether a rule is drawn through the run's text, as a strike-out is
    pub is_struck: bool,
    /// Whether an annotation shows the run -- a filled form field, a text box, a stamp -- and
    /// not the page's own content.
    pub is_annotation: bool,
    /// Whether the run is set in a fixed-pitch font, every glyph the same width.
    pub is_monospace: bool,
    /// The direction its baseline runs on the page, a unit vector: `[1.0, 0.0]` for text read
    /// left to right ([`TextSpan::LEFT_TO_RIGHT`]), `[0.0, 1.0]` for text turned to read up the
    /// page. A run read along any other direction is one line of its own, placed by the box it
    /// covers on the page (see [`join_rotated_runs`]): `x` and `width` are that box's horizontal
    /// extent, `y` is where the reading starts.
    pub direction: [f32; 2],
    /// The room between two letters of a word in the run, in thousandths of an em: the
    /// character spacing (`Tc`) it was set with, less where its strings stand closer. A word
    /// gap is room well beyond the letters' -- in the run, or, for a run that shows no letter
    /// room of its own but its `Tc`, on its line (see [`space_out_wide_tracking`]).
    pub letter_spacing: f32,
}

/// The advance of a space, in multiples of the font size -- what most text faces draw.
const SPACE_EM: f32 = 0.25;

/// The narrowest gap, in multiples of the font size, between two pieces of text that are not
/// words of one line: justification stretches word spaces to about two-thirds of the size at
/// most, and a table's columns stand at least this far apart.
pub(crate) const COLUMN_GAP_EM: f32 = 0.8;

impl TextSpan {
    fn append_span_text(&mut self, other: &Self) {
        copy_ranges(
            &mut self.links,
            &other.links,
            0..other.text.len(),
            self.text.len(),
        );
        self.text.push_str(&other.text);
    }
    /// The direction of text read left to right, the way most text runs (see
    /// [`TextSpan::direction`]).
    pub const LEFT_TO_RIGHT: [f32; 2] = [1.0, 0.0];

    /// Whether the run reads along a direction other than left to right.
    pub fn is_rotated(&self) -> bool {
        self.direction != Self::LEFT_TO_RIGHT
    }

    /// Where the run lies in ink, left to right: its trailing spaces are advance, not ink.
    /// A gap measured to them comes out a space short (a header cell drawn as
    /// `Added cation ` stood 5 pt from the next one instead of 7), and a run padded with
    /// spaces to a fixed width (`.009` followed by twenty-eight of them) reaches into the
    /// column after its own.
    pub(crate) fn ink_extent(&self) -> (f32, f32) {
        if let (true, Some(ink)) = (self.width_measured, self.ink_width) {
            return (self.x, self.x + ink);
        }
        let width = if self.width > 0.0 {
            self.width
        } else {
            estimate_text_width(&self.text, self.font_size)
        };
        let trailing = self.text.len() - self.text.trim_end().len();
        let ink = (width - trailing as f32 * self.font_size * SPACE_EM).max(0.0);
        (self.x, self.x + ink)
    }

    /// Create a new text span.
    pub fn new(text: String, x: f32, y: f32, font_size: f32, font_name: String) -> Self {
        let is_bold = font_name.to_lowercase().contains("bold")
            || font_name.to_lowercase().contains("black")
            || font_name.to_lowercase().contains("heavy");
        let is_italic = font_name.to_lowercase().contains("italic")
            || font_name.to_lowercase().contains("oblique");

        Self {
            text,
            links: Vec::new(),
            x,
            y,
            width: 0.0, // Will be calculated later if needed
            width_measured: false,
            ink_width: None,
            font_size,
            font_name,
            is_bold,
            is_italic,
            is_struck: false,
            is_annotation: false,
            is_monospace: false,
            direction: Self::LEFT_TO_RIGHT,
            letter_spacing: 0.0,
        }
    }

    /// Get the bottom Y coordinate (approximate, based on font size).
    pub fn bottom(&self) -> f32 {
        self.y - self.font_size * 0.2 // Approximate descender
    }

    /// Get the top Y coordinate (approximate, based on font size).
    pub fn top(&self) -> f32 {
        self.y + self.font_size * 0.8 // Approximate ascender
    }
}

/// A gap between two runs of one line wider than this fraction of the font size separates
/// words; narrower ones are kerning, or a change of font inside a word.
const WORD_GAP_EM: f32 = 0.15;

/// How much more room than a syllable and a space, in ems of the line's font size, a line
/// of a producer that breaks at any syllable may show — the slack of reading glyph extents.
const SYLLABLE_ROOM_SLACK: f32 = 0.25;

/// A line ending within this fraction of an em of its block's right edge runs to it.
const FLUSH_EM: f32 = 0.25;

/// Below this much room, in ems (a Hangul syllable's width), a justified column's line that
/// breaks between two syllables ends inside a word more often than not.
const IN_WORD_ROOM_EM: f32 = 0.8;

/// A text line composed of multiple spans on the same baseline.
#[derive(Debug, Clone)]
pub struct TextLine {
    /// The spans in this line, sorted by X position
    pub spans: Vec<TextSpan>,
    /// Y position (baseline)
    pub y: f32,
    /// Leftmost X position
    pub x: f32,
    /// Dominant font size in this line
    pub font_size: f32,
    /// Whether this line appears to be a heading
    pub is_heading: bool,
    /// Detected heading level (1-6, or 0 for non-heading), as far as the page alone can say:
    /// the rank of a size among a document's headings is not known here.
    pub heading_level: u8,
    /// What made this line a heading, and the size it stands for as one.
    pub(crate) heading_mark: Option<HeadingMark>,
}

/// Whether every run of `line` with text in it is set in a fixed-pitch font
/// ([`TextSpan::is_monospace`]): a line of preformatted text, such as a program's. A
/// fixed-pitch word inside a proportional line does not make it one.
pub(super) fn is_monospaced_line(line: &TextLine) -> bool {
    let mut spans = line
        .spans
        .iter()
        .filter(|span| !span.text.trim().is_empty());
    spans.next().is_some_and(|s| s.is_monospace) && spans.all(|s| s.is_monospace)
}

/// Preformatted lines this close, in ems, are lines of one listing.
const LISTING_PITCH_EM: f32 = 1.5;

/// The share of a page's text that fixed-pitch runs must carry for the page to be typewritten.
const TYPEWRITTEN_SHARE: f32 = 0.9;

/// The share of a typewritten page's characters that are symbols, from which it reads as a
/// listing: prose carries well under a hundredth of them (full stops and commas are not among
/// them), a program a tenth or more.
const LISTING_SYMBOL_SHARE: f32 = 0.03;

/// Whether `c` is one of the characters a program is made of far more than prose is.
fn is_listing_symbol(c: char) -> bool {
    matches!(
        c,
        '{' | '}'
            | '['
            | ']'
            | '<'
            | '>'
            | '='
            | ';'
            | '+'
            | '*'
            | '/'
            | '\\'
            | '|'
            | '&'
            | '^'
            | '~'
            | '#'
            | '$'
            | '@'
            | '%'
            | '_'
    )
}

/// Settles what the fixed pitch of a page's text means.
///
/// Fixed pitch sets a run apart only against proportional text around it: a listing in a report,
/// a command in a manual. A page whose text is almost all fixed-pitch is typewritten -- a decree,
/// a manuscript, a form filled in on a typewriter -- and the pitch is its typeface, not a
/// declaration that every line is code. Such a page is read as prose (its lines wrapped by the
/// typist, its words hyphenated at the line end) unless its characters read as a program's.
/// Nothing is dropped either way; only whether the lines are kept as printed changes.
pub(super) fn settle_page_pitch(spans: &mut [TextSpan]) {
    let (mut fixed, mut total, mut symbols) = (0usize, 0usize, 0usize);
    for span in spans.iter() {
        let chars = span.text.chars().filter(|c| !c.is_whitespace());
        let count = if span.is_monospace {
            let (n, s) = chars.fold((0, 0), |(n, s), c| {
                (n + 1, s + is_listing_symbol(c) as usize)
            });
            fixed += n;
            symbols += s;
            n
        } else {
            chars.count()
        };
        total += count;
    }
    if fixed == 0 || (fixed as f32) < TYPEWRITTEN_SHARE * total as f32 {
        return;
    }
    if (symbols as f32) >= LISTING_SYMBOL_SHARE * fixed as f32 {
        return;
    }
    for span in spans.iter_mut() {
        span.is_monospace = false;
    }
}

/// The pitch of the lines around the gap above line `i`: the smallest of the two spacings before
/// that gap and the two after it (`spacings[j]` is the distance from line `j - 1` to line `j`),
/// or `None` when there are none.
///
/// A spacing under 0.8 of the type size is not a line pitch -- a superscript set on a line of
/// its own, a run nudged off its baseline -- and is passed over.
fn local_line_pitch(spacings: &[f32], sizes: &[f32], i: usize) -> Option<f32> {
    let floor = sizes[i] * 0.8;
    let neighbours = [i.checked_sub(2), i.checked_sub(1), Some(i + 1), Some(i + 2)];
    neighbours
        .into_iter()
        .flatten()
        .filter(|&j| j >= 1 && j != i)
        .filter_map(|j| spacings.get(j).copied())
        .filter(|&s| s >= floor)
        .min_by(f32::total_cmp)
}

/// Whether line `i` stands as far below the line before it as lines of its size do on the page,
/// under three times that size apart. The text beside them has no say: notes set close
/// measure nothing of a body set wide.
fn at_the_pitch_of_its_size(spacings: &[f32], sizes: &[f32], i: usize) -> bool {
    /// The fewest gaps between lines of one size that tell how far apart they are set.
    const MIN_GAPS: usize = 2;
    let size = sizes[i];
    let same = |j: usize| (sizes[j] - size).abs() < 0.5 && (sizes[j - 1] - size).abs() < 0.5;
    if !same(i) || spacings[i] > size * 3.0 {
        return false;
    }
    let mut own: Vec<f32> = (1..sizes.len())
        .filter(|&j| same(j))
        .map(|j| spacings[j])
        .collect();
    own.sort_by(f32::total_cmp);
    own.len() >= MIN_GAPS && spacings[i] <= own[(own.len() - 1) / 2] * 1.1
}

/// The size a line of faux small capitals is set at, or `None` for any other line.
///
/// A word processor without a small-caps face fakes one: each word's initial at the type size
/// and the rest of the word as capitals a few points smaller ("R" 14 pt + "ECOLLECTION" 11 pt).
/// Weighted by characters, such a line reads as the smaller size -- on a page whose body is set
/// at that size, a title that reads as body text. The line is set at the size of its initials.
///
/// `spans` are in reading order. The pattern is strict, so that a line merely mixing two sizes
/// is not taken for it: no lowercase letters, exactly two sizes a capital-to-small-capital ratio
/// apart, at most one letter per word at the larger size, and every smaller run that opens with
/// a letter continuing a word whose initial ends the run before it.
fn faux_small_caps_size(spans: &[TextSpan]) -> Option<f32> {
    let big = spans.iter().map(|s| s.font_size).fold(f32::MIN, f32::max);
    let small = spans.iter().map(|s| s.font_size).fold(f32::MAX, f32::min);
    if !(big * 0.6..=big * 0.9).contains(&small) {
        return None;
    }
    let is_big = |s: &TextSpan| (s.font_size - big).abs() < 0.25;
    let is_small = |s: &TextSpan| (s.font_size - small).abs() < 0.25;
    if spans.iter().any(|s| !is_big(s) && !is_small(s))
        || spans.iter().any(|s| s.text.chars().any(char::is_lowercase))
    {
        return None;
    }
    let mut continued = 0;
    for (i, span) in spans.iter().enumerate() {
        if is_big(span) {
            let initials_only = span
                .text
                .split_whitespace()
                .all(|word| word.chars().filter(|c| c.is_alphabetic()).count() <= 1);
            if !initials_only {
                return None;
            }
        } else if span.text.chars().next().is_some_and(char::is_alphabetic) {
            let previous = &spans[i.checked_sub(1)?];
            let after_initial =
                is_big(previous) && previous.text.chars().last().is_some_and(char::is_uppercase);
            if !after_initial {
                return None;
            }
            continued += 1;
        }
    }
    (continued > 0).then_some(big)
}

/// The runs of the page's own content among `spans`, or all of them where nothing but
/// annotations shows text.
pub(super) fn own_text(spans: &[TextSpan]) -> impl Iterator<Item = &TextSpan> {
    let all = only_annotations(spans);
    spans.iter().filter(move |span| all || !span.is_annotation)
}

/// Whether every run of `spans` with text in it is an annotation's.
fn only_annotations(spans: &[TextSpan]) -> bool {
    let mut shown = spans.iter().filter(|span| !span.text.trim().is_empty());
    shown.all(|span| span.is_annotation)
}

impl TextLine {
    /// Create a new text line from spans.
    pub fn from_spans(mut spans: Vec<TextSpan>) -> Self {
        if spans.is_empty() {
            return Self {
                spans: vec![],
                y: 0.0,
                x: 0.0,
                font_size: 0.0,
                is_heading: false,
                heading_level: 0,
                heading_mark: None,
            };
        }

        // Sort spans by X position
        spans.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));

        let y = spans[0].y;
        let x = spans[0].x;

        // Calculate dominant font size (weighted by text length) -- except on a line of faux
        // small capitals, which is set at the size of its initials. A value filled in beside the
        // page's own text does not change the size that is set in.
        let total_chars: usize = own_text(&spans).map(|s| s.text.len()).sum();
        let weighted_size: f32 = own_text(&spans)
            .map(|s| s.font_size * s.text.len() as f32)
            .sum();
        let font_size = if let Some(size) = faux_small_caps_size(&spans) {
            size
        } else if total_chars > 0 {
            weighted_size / total_chars as f32
        } else {
            spans[0].font_size
        };

        Self {
            spans,
            y,
            x,
            font_size,
            is_heading: false,
            heading_level: 0,
            heading_mark: None,
        }
    }

    /// Get the combined text of all spans with appropriate spacing.
    ///
    /// Inserts spaces between spans based on their X coordinate gaps.
    /// For CJK characters, no space is inserted between adjacent characters.
    pub fn text(&self) -> String {
        if self.spans.is_empty() {
            return String::new();
        }

        let mut result = String::new();

        for (i, span) in self.spans.iter().enumerate() {
            if i == 0 {
                result.push_str(&span.text);
                continue;
            }

            if should_insert_space_between(&self.spans[i - 1], span) {
                result.push(' ');
            }

            result.push_str(&span.text);
        }

        // Runs are joined in the order they stand on the page, which for right-to-left
        // text (Arabic, Hebrew) is visual order: reorder to logical, a one-run line too.
        if super::bidi::contains_rtl(&result) {
            result = super::bidi::reorder_bidi(&result);
        }

        result
    }

    /// Where the line's text ends on the right.
    fn right(&self) -> f32 {
        self.spans
            .iter()
            .map(|s| s.x + s.width)
            .fold(self.x, f32::max)
    }

    /// Where the line's ink ends: [`right`](Self::right) without its trailing spaces.
    pub(crate) fn ink_right(&self) -> f32 {
        self.spans
            .iter()
            .map(|s| s.ink_extent().1)
            .fold(self.x, f32::max)
    }

    /// The gaps between the line's spans that separate words — wider than [`WORD_GAP_EM`]
    /// of an em — or `None` when the line's spacing cannot be read off its gaps: some span's
    /// width is an estimate, or some span holds whitespace (its producer writes spaces as
    /// glyphs, and how far those were stretched does not show).
    pub(crate) fn word_gaps(&self) -> Option<Vec<f32>> {
        if self.spans.is_empty()
            || self
                .spans
                .iter()
                .any(|s| !s.width_measured || s.text.contains(char::is_whitespace))
        {
            return None;
        }
        Some(
            self.spans
                .windows(2)
                .map(|pair| pair[1].x - (pair[0].x + pair[0].width))
                .filter(|&gap| gap > self.font_size * WORD_GAP_EM)
                .collect(),
        )
    }

    /// How wide the line's first unit of breaking is for a producer that breaks lines at any
    /// syllable: one syllable (an em) when the line starts with Hangul or another script
    /// broken anywhere, otherwise the leading run of characters that is not — a Latin word
    /// or a number, which is not broken.
    pub(crate) fn leading_unit_width(&self) -> f32 {
        let Some(first) = self.spans.first() else {
            return 0.0;
        };
        let breaks_anywhere = |c: char| is_hangul_char(c) || is_spaceless_script_char(c);
        let chars = first.text.chars().count().max(1);
        let lead = first
            .text
            .chars()
            .take_while(|&c| !breaks_anywhere(c) && !c.is_whitespace())
            .count();
        if lead == 0 {
            first.font_size
        } else {
            first.width * lead as f32 / chars as f32
        }
    }

    /// Check if the line is predominantly bold.
    pub fn is_bold(&self) -> bool {
        let bold_chars: usize = self
            .spans
            .iter()
            .filter(|s| s.is_bold)
            .map(|s| s.text.len())
            .sum();
        let total_chars: usize = self.spans.iter().map(|s| s.text.len()).sum();
        total_chars > 0 && bold_chars as f32 / total_chars as f32 > 0.5
    }

    /// Whether every span carrying visible text is bold — unlike [`Self::is_bold`],
    /// a bold lead-in followed by regular text does not count.
    pub fn is_all_bold(&self) -> bool {
        let mut visible = self.spans.iter().filter(|s| !s.text.trim().is_empty());
        let mut any = false;
        let all = visible.all(|s| {
            any = true;
            s.is_bold
        });
        any && all
    }

    /// Check if the line appears to be uppercase.
    pub fn is_uppercase(&self) -> bool {
        let text = self.text();
        let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
        !letters.is_empty() && letters.iter().all(|c| c.is_uppercase())
    }
}

/// A text block (paragraph, heading, etc.).
#[derive(Debug, Clone)]
pub struct TextBlock {
    /// The lines in this block
    pub lines: Vec<TextLine>,
    /// Block type
    pub block_type: BlockType,
    /// Heading level (1-6 for headings, 0 otherwise)
    pub heading_level: u8,
    /// For `BlockType::ListItem`: the item's printed number, or `None` for an
    /// unordered (bullet/enclosed-enumeration) item. Meaningless otherwise.
    pub list_item_number: Option<u32>,
    /// For `BlockType::ListItem`: bytes of `text()` that are the marker and its
    /// trailing whitespace — stripped by [`TextBlock::list_item_text`].
    list_marker_len: usize,
    /// For `BlockType::ListItem`: the marker as printed (`3)`, `①`, `-`).
    pub(crate) list_marker_text: Option<String>,
    /// The Korean words the block's page writes whole, which say where a break is inside one.
    pub(crate) page_words: Arc<KoreanWords>,
}

/// Type of text block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockType {
    /// A heading (H1-H6)
    Heading,
    /// A regular paragraph
    Paragraph,
    /// A list item
    ListItem,
    /// Unknown or unclassified
    Unknown,
}

impl TextBlock {
    /// Create a new text block.
    pub fn new(lines: Vec<TextLine>, block_type: BlockType) -> Self {
        Self {
            lines,
            block_type,
            heading_level: 0,
            list_item_number: None,
            list_marker_len: 0,
            list_marker_text: None,
            page_words: Arc::default(),
        }
    }

    /// What the page knows of this block as a heading.
    pub(crate) fn heading_mark(&self) -> Option<HeadingMark> {
        if self.block_type != BlockType::Heading {
            return None;
        }
        let marks = self.lines.iter().filter_map(|l| l.heading_mark);
        marks
            .clone()
            .filter(|m| m.sign == HeadingSign::Size)
            .max_by(|a, b| a.size.total_cmp(&b.size))
            .or_else(|| marks.clone().next())
            .or_else(|| {
                // A line of bold capitals on its own ([`LayoutAnalyzer::finish_block`]).
                let size = self.lines.iter().map(|l| l.font_size).fold(0.0, f32::max);
                Some(HeadingMark {
                    size,
                    sign: HeadingSign::Style,
                    number: 0,
                })
            })
    }

    /// The block's lines joined as [`line_join`] says: by one space where the break is a
    /// word boundary, by nothing inside a word of a script that breaks lines anywhere.
    /// Whitespace a line ends or starts with at a join is the line break's, not text, and
    /// does not double the space.
    pub fn text(&self) -> String {
        let in_word = self.hangul_breaks_in_words();
        let texts: Vec<String> = self.lines.iter().map(TextLine::text).collect();
        let last = texts.len().saturating_sub(1);
        let mut out = String::new();
        for (i, text) in texts.iter().enumerate() {
            let piece = if i > 0 {
                text.trim_start()
            } else {
                text.as_str()
            };
            let piece = if i < last { piece.trim_end() } else { piece };
            if i > 0 {
                out.push_str(line_join(&texts[i - 1], text, in_word[i - 1]));
            }
            out.push_str(piece);
        }
        out
    }

    /// For each line break of the block (after line `i`), whether a break there between two
    /// Hangul syllables with no space falls inside a word — what [`line_join`] needs to join
    /// Korean, which uses spaces between words but may break a line at any syllable. Such a
    /// break says nothing by itself; the block has to show how its producer breaks lines:
    ///
    /// - It writes a space at the breaks between words ([`Self::marks_word_boundaries`]):
    ///   every break without one is inside a word.
    /// - It draws word gaps as moves, so its lines show how full they are
    ///   ([`Self::tight_breaks`]): in a justified column, a line that lacks less of it than
    ///   most of a syllable ends inside a word.
    ///
    /// Where neither does, the words can: the next line starts with a particle or an ending, or
    /// a line too full for its next syllable ends in half a word: the page writes it whole
    /// elsewhere, or the next line starts with what ends words (see [`super::korean_words`]).
    pub(crate) fn hangul_breaks_in_words(&self) -> Vec<bool> {
        let breaks = self.lines.len().saturating_sub(1);
        if self.marks_word_boundaries() {
            return vec![true; breaks];
        }
        let mut in_word = self.tight_breaks();
        let right = self
            .lines
            .iter()
            .map(TextLine::ink_right)
            .fold(f32::MIN, f32::max);
        for (pair, in_word) in self.lines.windows(2).zip(&mut in_word) {
            if *in_word || right - pair[0].ink_right() >= pair[1].leading_unit_width() {
                continue;
            }
            let (above, below) = (pair[0].text(), pair[1].text());
            // A line of one syllable is a label set down the page, not a line that ran full.
            let wraps = above.trim().chars().nth(1).is_some();
            *in_word = wraps && self.page_words.one_word(&above, &below);
        }
        in_word
    }

    /// Whether the producer writes a space at the line breaks that fall between words: some
    /// line of the block ends with one, or the next starts with one. Then a break with none
    /// is inside a word.
    fn marks_word_boundaries(&self) -> bool {
        self.lines.windows(2).any(|pair| {
            let (a, b) = (pair[0].text(), pair[1].text());
            !a.trim().is_empty()
                && !b.trim().is_empty()
                && (a.ends_with(char::is_whitespace) || b.starts_with(char::is_whitespace))
        })
    }

    /// For each line break, whether the line before it is too full to end between words.
    ///
    /// This reads a justified column: its lines run to the column's right edge, and a line
    /// hands what it lacks of the column — its *room* — to its word gaps, which stretch past
    /// the block's narrowest one by that much. A producer that breaks at any syllable leaves
    /// a line less room than the next line's first syllable (or unbreakable run of Latin or
    /// digits) and a space; one that breaks only between words leaves up to a whole word.
    ///
    /// In a column of the first kind a line ending inside a word has less room than a
    /// syllable, and one ending between words keeps the dropped space in its room as well,
    /// so the two overlap but lean apart: below [`IN_WORD_ROOM_EM`] of a syllable a break is
    /// inside a word about three times in four, above it mostly between words (measured on
    /// justified Korean reports, a few hundred breaks). The break is joined below it.
    ///
    /// The block reads as such a column when most of its lines whose word gaps can be
    /// measured ([`TextLine::word_gaps`]) — two at least — run to its right edge, and hardly
    /// any of those has more room than a producer breaking at syllables would leave. Lines
    /// that stop short are not read: a paragraph's last line, where blocks hold several.
    fn tight_breaks(&self) -> Vec<bool> {
        let breaks = self.lines.len().saturating_sub(1);
        let no = vec![false; breaks];
        let gaps: Vec<Option<Vec<f32>>> = self.lines.iter().map(TextLine::word_gaps).collect();
        let Some(space) = gaps
            .iter()
            .flatten()
            .flatten()
            .copied()
            .min_by(f32::total_cmp)
        else {
            return no;
        };
        let right = self
            .lines
            .iter()
            .zip(&gaps)
            .filter(|(_, g)| g.is_some())
            .map(|(line, _)| line.right())
            .fold(f32::MIN, f32::max);
        // The room of each line before a break that runs to the right edge.
        let rooms: Vec<Option<f32>> = (0..breaks)
            .map(|i| {
                let line = &self.lines[i];
                let line_gaps = gaps[i].as_ref()?;
                (right - line.right() < line.font_size * FLUSH_EM)
                    .then(|| line_gaps.iter().map(|g| g - space).sum())
            })
            .collect();
        let measured = gaps[..breaks].iter().flatten().count();
        let flush = rooms.iter().flatten().count();
        // Lines with more room than breaking at syllables leaves. One in ten is tolerated:
        // something else on the line — a page number set on its baseline — widens a gap.
        let roomy = (0..breaks)
            .filter(|&i| {
                rooms[i].is_some_and(|room| {
                    let next = &self.lines[i + 1];
                    room >= next.leading_unit_width() + space + next.font_size * SYLLABLE_ROOM_SLACK
                })
            })
            .count();
        if flush < 2 || flush * 2 < measured || roomy * 10 > flush {
            return no;
        }
        (0..breaks)
            .map(|i| {
                rooms[i].is_some_and(|room| room < self.lines[i + 1].font_size * IN_WORD_ROOM_EM)
            })
            .collect()
    }

    /// The list item's visible text with its marker (bullet or `N.`/`N)`) and
    /// the whitespace after it stripped from the front. Meaningless when
    /// `block_type` isn't `ListItem` (returns the same as [`Self::text`]).
    pub fn list_item_text(&self) -> String {
        let full = self.text();
        full.get(self.list_marker_len..)
            .unwrap_or(&full)
            .trim_start()
            .to_string()
    }

    /// Check if the block is empty.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() || self.text().trim().is_empty()
    }
}

/// How many of each kind of painting operator a page's content holds, forms interpreted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageOpCounts {
    /// Text-showing operators (`Tj`, `TJ`, `'`, `"`).
    pub text: u32,
    /// Image paints: `Do` of an image (or of anything that is not a form) and inline
    /// images (`BI`), including inside forms.
    pub image: u32,
    /// `Do` of a Form XObject.
    pub form: u32,
}

/// What reading the page last analysed found out about it, beyond its text — the facts a
/// consumer needs to tell a page that was read well from one that was not.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PageFacts {
    /// Supported URI links could not all be preserved. Proven links remain unless bounded
    /// annotation reading or indexing left their overlap priority unknown.
    pub link_annotations_incomplete: bool,
    /// Share of the page box painted by images (0–1): the union of every image paint's
    /// rectangle, clipped to the page box.
    pub image_coverage: f32,
    /// Share of the page box painted by bilevel images (0–1): the union of their paints'
    /// rectangles, clipped as `image_coverage` is.
    pub bilevel_image_coverage: f32,
    /// Text runs whose baseline is not horizontal left-to-right — rotated, vertical or
    /// upside-down text, which the reading order treats as horizontal.
    pub rotated_text_runs: u32,
    /// Characters other than whitespace drawn in a rendering mode that paints nothing: 3,
    /// or 7, which only adds to the clipping path.
    pub invisible_text_chars: u32,
    /// Characters other than whitespace drawn in a rendering mode that paints them.
    pub painted_text_chars: u32,
    /// Painted characters other than whitespace whose baseline is in the top or bottom
    /// tenth of the page box, where running heads and page numbers sit.
    pub margin_text_chars: u32,
    /// Non-whitespace Unicode scalar values removed by the page-number filters, including
    /// decorations. Resets when the page is read again; saturates at `u32::MAX`.
    pub omitted_page_number_chars: u32,
    /// Text runs the clipping path or the page box hides entirely.
    pub clipped_text_runs: u32,
    /// Non-whitespace characters of text in layers the document leaves off, left out of the text.
    pub hidden_layer_text_chars: u32,
    /// Text runs whose text is only whitespace.
    pub blank_text_runs: u32,
    /// Path-filling operators: `f`, `F`, `f*`, `B`, `B*`, `b` and `b*`.
    pub fill_op_count: u32,
    /// Path-stroking operators: `S`, `s`, `B`, `B*`, `b` and `b*`.
    pub stroke_op_count: u32,
    /// Codes a composite font's `ToUnicode` and own data give no character although their
    /// glyph advances, in runs that give other text.
    pub undecoded_text_codes: u32,
    /// Ruling-line grids drawn on the page.
    pub ruled_grids: u32,
    /// Tables built from those grids.
    pub ruled_tables: u32,
    /// Text regions the reading order read independently.
    pub reading_regions: u32,
    /// The most of those regions set side by side at any height (1 for a single column).
    pub column_count: u32,
    /// Regions read line by line across although their text looked like two columns —
    /// where the reading order had to guess.
    pub ambiguous_layout_regions: u32,
}

/// A table taken out of a page's text: its top and its left and right edges, in page space.
#[derive(Debug, Clone, Copy)]
pub struct TakenTable {
    pub top: f32,
    pub left: f32,
    pub right: f32,
    /// Drawn with rules, not told from how its text lines up.
    pub ruled: bool,
    /// Its first row is one of figures: the line over it holds the labels of its columns.
    pub unlabelled: bool,
}

/// Where a line of text stands: its baseline and the edges of its ink.
struct LinePlace {
    y: f32,
    left: f32,
    right: f32,
}

impl LinePlace {
    fn of(line: &TextLine) -> Self {
        Self {
            y: line.y,
            left: line.x,
            right: line.ink_right(),
        }
    }
}

impl TakenTable {
    /// Whether the table stands between two lines: its top between their baselines, and across
    /// both of them. A table in another column is beside the lines, not between them.
    fn parts(&self, a: &LinePlace, b: &LinePlace) -> bool {
        let across = |l: &LinePlace| l.left < self.right && self.left < l.right;
        self.top > a.y.min(b.y) && self.top < a.y.max(b.y) && across(a) && across(b)
    }

    /// Whether the table stands right under `line`, as what it titles does: close, over the line
    /// `next` below it, and with labels of its own.
    fn stands_under(&self, line: &TextLine, next: Option<f32>) -> bool {
        const REACH_EM: f32 = 3.5;
        let gap = line.y - self.top;
        !self.unlabelled
            && gap > 0.0
            && gap <= line.font_size * REACH_EM
            && next.is_none_or(|y| y < self.top)
            && line.x < self.right
            && self.left < line.ink_right()
    }
}

/// Layout analyzer for extracting structured text from PDF pages.
pub struct LayoutAnalyzer<'a> {
    backend: &'a dyn PdfBackend,
    /// Font size statistics for the document
    font_stats: FontStatistics,
    /// Whether to drop an invisible OCR text layer that decodes to nothing meaningful.
    suppress_low_confidence_ocr: bool,
    omit_running_heads: bool,
    keep_unconfirmed_page_numbers: bool,
    /// Set when a page's text layer was dropped by that gate.
    ocr_text_suppressed: Cell<bool>,
    /// 마지막으로 분석한 페이지의 텍스트 쇼잉 오퍼레이터(Tj/TJ/'/") 수.
    /// `read_operations` 진입 시 리셋 — 같은 페이지가 재분석돼도 최종값이 유효.
    text_op_count: Cell<u32>,
    /// 마지막으로 분석한 페이지의 이미지 XObject `Do` 호출 수 — Form XObject 안의 것 포함,
    /// Form 자체를 그리는 `Do` 는 제외(그것은 `form_op_count`).
    image_op_count: Cell<u32>,
    /// Form XObjects the page last analysed painted.
    form_op_count: Cell<u32>,
    /// Text runs the font decoder discarded on the page last analysed.
    ///
    /// Reset on entry to `read_operations`, like the operator counts above, so a
    /// re-analysed page reports the last pass rather than the sum of every pass.
    suppressed_text_runs: Cell<usize>,
    /// The fonts those runs were discarded for, reset together with the count.
    unreadable_fonts: RefCell<Vec<UnreadableFont>>,
    /// The fonts text of that page was read in with damaged data.
    damaged_fonts: RefCell<Vec<String>>,
    /// The text of the page last analysed that does not show.
    unseen_text: RefCell<Vec<UnseenText>>,
    /// The image XObjects the page last analysed paints, and where, in painting order.
    image_placements: RefCell<Vec<(ObjectId, ImagePlacement)>>,
    /// Content streams of the page last analysed that could not be decoded.
    ///
    /// Set each time the page's content is read, so it reports the last pass.
    undecodable_content_streams: Cell<usize>,
    /// The page last analysed, as far as reading it found out. The paint facts are set by
    /// `read_operations`, the reading-order facts each time spans are grouped into lines,
    /// so a re-analysed page reports its last pass.
    page_facts: Cell<PageFacts>,
    /// The page numbers left out of the page last analysed.
    omitted: RefCell<Vec<Omitted>>,
    /// The numbers of the document's pages, shared by the analyzers of its pages.
    folios: std::sync::Arc<Folios>,
    links: RefCell<Option<PageLinks>>,
}

/// What a page's content stream says about how its text was produced.
///
/// A searchable scan draws the page as one raster image and puts the OCR result on
/// top in rendering mode 3, which paints nothing — the text exists only to be
/// selected and searched. That combination identifies an OCR layer; whether the
/// layer is worth keeping is a separate question, answered by [`super::ocr_gate`].
#[derive(Debug, Clone, Copy, Default)]
pub struct PageTextLayerSignals {
    /// Share of characters drawn in text rendering mode 3 (invisible).
    pub invisible_char_ratio: f32,
    /// Whether an XObject was drawn covering essentially the whole page.
    pub has_page_covering_image: bool,
}

impl PageTextLayerSignals {
    /// Fraction of the page an image must cover to count as the page itself.
    const PAGE_COVERAGE: f32 = 0.9;
    /// Share of invisible characters above which the layer is not meant to be read.
    const INVISIBLE_TEXT: f32 = 0.9;

    /// Whether the page looks like a scan with an OCR text layer on top.
    pub fn is_ocr_layer_over_scan(&self) -> bool {
        self.has_page_covering_image && self.invisible_char_ratio >= Self::INVISIBLE_TEXT
    }
}

/// The depth of the section number a line opens with — `5.`/`12` → 1, `3.1.` → 2,
/// `3.2.6.` → 3, a roman `III.` → 1 — when the rest of the line reads as a title: it
/// starts with a capital (or a letter with no case) and does not end like a sentence.
///
/// Each numeric component has at most three digits, which keeps a year ("2024 Annual
/// Report") from passing for a section number.
/// Whether `text` is a section or chapter number and nothing else: `4`, `4.2`, `IV`, `A.`.
fn is_bare_section_number(text: &str) -> bool {
    let text = text.trim();
    let number = text.strip_suffix('.').unwrap_or(text);
    let arabic = !number.is_empty()
        && number.split('.').count() <= 4
        && number
            .split('.')
            .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()));
    let roman = !number.is_empty()
        && number.len() <= 6
        && number
            .chars()
            .all(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C'));
    let letter = number.len() == 1 && number.bytes().all(|b| b.is_ascii_uppercase());
    arabic || roman || letter
}

/// Whether `text` is what the title of a contents page says, and nothing else: "Table of
/// Contents" or "Contents", optionally closed by a colon.
fn names_a_contents_page(text: &str) -> bool {
    let text = text.trim().trim_end_matches(':').trim_end();
    text.eq_ignore_ascii_case("table of contents") || text.eq_ignore_ascii_case("contents")
}

/// How far above its title a chapter label may sit, in the label's font sizes — a chapter opening
/// leaves a gap of about two and a half lines between its label and its title.
const CHAPTER_LABEL_REACH: f32 = 4.0;

/// Whether `text` is the label a book class sets above a chapter title: a word that names a
/// division ("CHAPTER", "Part", "Appendix") and its number ("CHAPTER 1.", "Part II"), nothing
/// else on the line. The word is what says it is a label and not a page number, so unlike a
/// bare number it is not held to the title's size — chapter labels are usually set smaller.
fn is_chapter_label(text: &str) -> bool {
    const DIVISIONS: [&str; 3] = ["chapter", "part", "appendix"];
    let mut words = text.split_whitespace();
    let (Some(word), Some(number), None) = (words.next(), words.next(), words.next()) else {
        return false;
    };
    word.chars().next().is_some_and(char::is_uppercase)
        && DIVISIONS.iter().any(|d| word.eq_ignore_ascii_case(d))
        && is_bare_section_number(number)
}

/// Whether `number` sits just above `title`: its baseline higher by no more than two and a
/// half of the number's own font size, and starting near the title's left edge or centred
/// over it.
fn number_sits_over(number: &TextLine, title: &TextLine) -> bool {
    sits_over_within(number, title, 2.5)
}

/// [`number_sits_over`] with the reach given in font sizes of the line above: a chapter label
/// is set apart from its title by a larger gap than a bare number is.
fn sits_over_within(number: &TextLine, title: &TextLine, reach: f32) -> bool {
    let gap = number.y - title.y;
    let centre = |line: &TextLine| {
        let right = line
            .spans
            .iter()
            .map(|s| s.x + s.width)
            .fold(line.x, f32::max);
        (line.x + right) / 2.0
    };
    let aligned = (number.x - title.x).abs() <= number.font_size * 2.0
        || (centre(number) - centre(title)).abs() <= number.font_size * 2.0;
    gap > 0.0 && gap <= number.font_size * reach && aligned
}

/// Whether `lower` carries on the text of `upper` as the next line of one wrapped title, both
/// set at `size`: stacked one line apart, short (the second line no longer than the first), and joined mid-phrase — the lower
/// line opens in lowercase or with a bracket, or the upper one breaks after a comma, a hyphen
/// or a word that cannot end a title ("of", "and", "the" …). Lines that each open a phrase of
/// their own ("Cell one of a row" | "Cell two of a row") are siblings, not one title.
fn wraps_into(upper: &str, upper_y: f32, lower: &str, lower_y: f32, size: f32) -> bool {
    const OPEN_ENDED: [&str; 16] = [
        "a", "an", "and", "as", "at", "by", "for", "from", "in", "of", "on", "or", "the", "to",
        "with", "&",
    ];
    let gap = upper_y - lower_y;
    let stacked = gap >= size * 0.6 && gap <= size * 1.8;
    let visible = |s: &str| s.chars().filter(|c| !c.is_whitespace()).count();
    // A title wraps short and its second line runs no longer than its first; a body line that
    // happens to start in lowercase under a long line is a paragraph going on.
    let short = visible(upper) <= 70 && visible(lower) <= visible(upper);
    let lower_continues = lower
        .chars()
        .next()
        .is_some_and(|c| c.is_lowercase() || c == '(');
    let upper_open = upper.ends_with(',')
        || upper.ends_with(HYPHENS)
        || upper
            .rsplit(char::is_whitespace)
            .next()
            .is_some_and(|w| OPEN_ENDED.contains(&w.to_lowercase().as_str()));
    stacked && short && (lower_continues || upper_open)
}

/// Make both lines of a title in bold capitals headings where one of them is: the length of a
/// line and the lines beside it decide each line alone, so the full first line of a wrapped title
/// and the short rest below it can come out as two headings, or as a title and a paragraph.
///
/// The two are one title where they stand one line apart in one size, no third line of the kind
/// adjoins them, and the upper one is longer and ends no sentence. (A short line over a longer one
/// is a title over its subtitle.)
fn join_wrapped_capitals(lines: &mut [TextLine]) {
    /// The characters of a line that a title may be wrapped after, as many as
    /// `detect_headings` lets a line of capitals within running text have.
    const FULL: usize = 40;
    let visible = |line: &TextLine| {
        let text = line.text();
        text.chars().filter(|c| !c.is_whitespace()).count()
    };
    let capitals: Vec<bool> = lines
        .iter()
        .map(|l| {
            l.is_all_bold() && l.is_uppercase() && !l.is_rotated() && !only_annotations(&l.spans)
        })
        .collect();
    let adjoin = |lines: &[TextLine], upper: usize| {
        let (Some(a), Some(b)) = (lines.get(upper), lines.get(upper + 1)) else {
            return false;
        };
        let gap = a.y - b.y;
        capitals[upper]
            && capitals[upper + 1]
            && (a.font_size - b.font_size).abs() < 0.5
            && gap >= a.font_size * 0.6
            && gap <= a.font_size * 1.8
            && a.x < b.ink_right()
            && b.x < a.ink_right()
    };
    for i in 0..lines.len().saturating_sub(1) {
        if lines[i].is_heading == lines[i + 1].is_heading
            || !adjoin(lines, i)
            || (i > 0 && adjoin(lines, i - 1))
            || adjoin(lines, i + 1)
        {
            continue;
        }
        let upper = visible(&lines[i]);
        if upper <= FULL
            || visible(&lines[i + 1]) >= upper
            || lines[i].text().trim_end().ends_with(['.', ':', '?', '!'])
            || opens_a_list_item(lines[i + 1].text().trim_start())
        {
            continue;
        }
        let (from, to) = if lines[i].is_heading {
            (i, i + 1)
        } else {
            (i + 1, i)
        };
        lines[to].is_heading = true;
        lines[to].heading_level = lines[from].heading_level;
        lines[to].heading_mark = lines[from].heading_mark;
    }
}

/// Whether a section number set as a line of its own sits beside `title`, on the same
/// baseline and just to its left ("3." | "RECOLLECTION OF NATIONAL INITIATIVES").
fn number_sits_beside(number: &TextLine, title: &TextLine) -> bool {
    let right = number
        .spans
        .iter()
        .map(|s| s.x + s.width)
        .fold(number.x, f32::max);
    (number.y - title.y).abs() <= number.font_size * 0.5
        && number.x < title.x
        && title.x - right <= number.font_size * 3.0
}

fn section_number_depth(text: &str) -> Option<usize> {
    let text = text.trim();
    let (number, rest) = text.split_once(char::is_whitespace)?;
    // A dash, colon or closing parenthesis may separate the number from the title, against
    // either ("01 - Introduction", "02- Methods", "3) Results").
    let separator = |c: char| DASHES.contains(&c) || matches!(c, ':' | ')');
    let number = number.trim_end_matches(separator);
    let rest = rest.trim_start();
    let rest = match rest.strip_prefix(separator) {
        Some(after) if after.starts_with(char::is_whitespace) => after.trim_start(),
        _ => rest,
    };

    let is_roman = number.strip_suffix('.').is_some_and(|r| {
        !r.is_empty() && r.len() <= 6 && r.chars().all(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C'))
    });
    let depth = if is_roman {
        1
    } else {
        let digits = number.strip_suffix('.').unwrap_or(number);
        let parts: Vec<&str> = digits.split('.').collect();
        let numeric =
            |p: &&str| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit());
        // An appendix is numbered by a capital letter ("B", "B.1", "C.2.1"): the letter stands in
        // for the first number.
        let lettered = parts[0].len() == 1 && parts[0].as_bytes()[0].is_ascii_uppercase();
        let numbers = if lettered { &parts[1..] } else { &parts[..] };
        if parts.len() > 4 || !numbers.iter().all(numeric) {
            return None;
        }
        // A question set in bold ("Q What is …?") is no section title.
        if lettered && rest.ends_with('?') {
            return None;
        }
        parts.len()
    };

    let first = rest.chars().next()?;
    let title_start = first.is_alphabetic() && !first.is_lowercase();
    let sentence_end = rest.ends_with(['.', ',', ';']);
    let words = rest.split_whitespace().count();
    (title_start && !sentence_end && words <= 16).then_some(depth)
}

/// The section number `text` opens with, number by number: `[2, 1]` for `2.1 Results`, a letter by
/// its place in the alphabet. None for a Roman one, and where [`section_number_depth`] sees none.
fn section_path(text: &str) -> Option<Vec<u32>> {
    section_number_depth(text)?;
    let number = text.split_whitespace().next()?;
    number
        .trim_end_matches(|c: char| !c.is_ascii_alphanumeric())
        .split('.')
        .map(|part| match part.as_bytes() {
            [letter @ b'A'..=b'Z'] => Some(u32::from(letter - b'A') + 1),
            _ => part.parse().ok(),
        })
        .collect()
}

/// Whether `lower` is the title of the first part of the section `upper` is the title of: `2.1 …`
/// right under `2. …`, an article right under its chapter's title. Entries of a contents page, which end in their page numbers, are not.
fn opens_its_first_part(upper: &str, lower: &str) -> bool {
    let is_entry = |text: &str| ends_in_a_page_number(text) || ends_a_contents_entry(text);
    if names_a_chapter(upper) && names_an_article(lower) {
        return !is_entry(upper);
    }
    match (section_path(upper), section_path(lower)) {
        (Some(section), Some(part)) => {
            part.split_last() == Some((&1, section.as_slice()))
                && !is_entry(upper)
                && !is_entry(lower)
        }
        _ => false,
    }
}

/// Whether `lower` is the title of the section after the one `upper` is the title of: `2.2 …`
/// after `2.1 …`.
fn is_the_next_section(upper: &str, lower: &str) -> bool {
    match (section_path(upper), section_path(lower)) {
        (Some(one), Some(next)) => match (one.split_last(), next.split_last()) {
            (Some((a, before_a)), Some((b, before_b))) => before_a == before_b && *b == a + 1,
            _ => false,
        },
        _ => false,
    }
}

/// Whether `line`, set as the body is, titles a part of a numbered section. The type says nothing,
/// so all else has to: a number of two parts or more that goes on from the `before` heading, a
/// few words that are no sentence, and the text under it running on past them.
fn is_plain_part_title(
    line: &TextLine,
    text: &str,
    visible_chars: usize,
    below: Option<(&LineSetting, &str)>,
    before: Option<&str>,
    body_size: f32,
) -> bool {
    let size = line.font_size;
    (size - body_size).abs() <= 0.5
        && visible_chars <= 40
        && !text
            .trim_end()
            .ends_with(['!', '?', ':', '。', '，', '、', ')'])
        && section_path(text).is_some_and(|path| path.len() > 1)
        && before.is_some_and(|b| opens_its_first_part(b, text) || is_the_next_section(b, text))
        && below.is_some_and(|(l, text_below)| {
            (l.size - body_size).abs() <= 0.5
                && (l.left - line.x).abs() <= size * 2.0
                && l.right > line.ink_right() + size
                && section_path(text_below).is_none()
        })
}

/// Whether `line` could title what follows as a run-in title in the body face: bold
/// throughout, the body's size or a little above it, a dozen words at most, and not a sentence (it may end in a
/// colon or be a question, as those of a list of frequent ones, but not end in a full stop). A line that opens with a number is a section title only by its
/// section number (`section_number_depth`), so it is left to that test.
fn is_bold_run_in_title(line: &TextLine, text: &str, body_size: f32) -> bool {
    is_bold_title(line, text, body_size) && !text.trim_end().ends_with('!')
}

/// [`is_bold_run_in_title`] for a line that its size, too, sets apart: it may exclaim
/// ("Welcome to the project!").
fn is_bold_title(line: &TextLine, text: &str, body_size: f32) -> bool {
    let text = text.trim_end();
    // Up to the size at which a bold line is a heading by size alone
    // (`FontStatistics::get_heading_level`): a title a point or so above the body — 12pt
    // over 11pt — has nothing else to make it one.
    line.is_all_bold()
        && line.font_size >= body_size - 1.0
        && !text.starts_with(|c: char| c.is_ascii_digit())
        && text.split_whitespace().count() <= 12
        && !text.ends_with(['.', ',', ';'])
}

/// Whether the line after `i` is plain text of the body's size, mostly not bold — what a
/// title stands over.
///
/// What the last line of a page stands over is on the next page. Its size has to speak for it
/// there: a bold line of the body's own size at the foot of a page is as likely a signature or
/// a note as a title. And it has to read as one: a page's number and a link back to the contents
/// are set there too.
fn lines_follow_as_body(
    texts: &[impl AsRef<str>],
    sizes: &[f32],
    has_bold: &[bool],
    i: usize,
    body_size: f32,
) -> bool {
    match (sizes.get(i + 1), has_bold.get(i + 1)) {
        (Some(&size), Some(&bold)) => !bold && (size - body_size).abs() <= 1.0,
        _ => {
            let text = texts[i].as_ref().trim();
            sizes[i] >= body_size + TITLE_STEP
                && !text.starts_with(char::is_lowercase)
                && !counts_pages(text)
        }
    }
}

/// Whether `text` says which page of how many it is on: `6 / 12`, whatever word stands before it.
fn counts_pages(text: &str) -> bool {
    is_page_number_pattern(text.trim_start_matches(|c: char| !c.is_ascii_digit()))
}

/// How much larger than the body a line is set for its size to say it is no part of it, where
/// something else says so too. Less than that is one size written twice.
const TITLE_STEP: f32 = 0.7;

/// The shortest line of running text that fills its column, in multiples of the font size: the
/// labels of an axis and the parts of an equation are as long as one another too.
pub(super) const RUNNING_LINE_EM: f32 = 18.0;

/// Whether nothing wider than a word space parts the text of `line`: the labels of a table's
/// columns stand further apart.
fn is_one_run(line: &TextLine) -> bool {
    const LABEL_GAP_EM: f32 = 0.5;
    line.spans
        .windows(2)
        .all(|pair| pair[1].x - pair[0].ink_extent().1 <= pair[0].font_size * LABEL_GAP_EM)
}

/// The characters of `text` that are neither space nor ASCII punctuation.
fn count_visible_chars(text: &str) -> usize {
    text.chars()
        .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
        .count()
}

/// What stands right under a line that may be a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Under {
    /// Text, or nothing on the page.
    Text,
    /// The first of its section's parts, or of a numbered list.
    Numbers,
    /// A table.
    Table,
}

/// How the text under line `i` is set: as the line below it is, but that where a paragraph's first
/// line is indented, its text starts where the second does.
fn set_below(settings: &[LineSetting], i: usize, body_size: f32) -> Option<LineSetting> {
    /// The deepest indent of a first line, in ems.
    const INDENT_EM: f32 = 3.0;
    let first = settings.get(i + 1)?;
    let is_body = |l: &LineSetting| (l.size - body_size).abs() < 0.3;
    let left = settings
        .get(i + 2)
        .filter(|second| {
            let indent = first.left - second.left;
            is_body(first)
                && is_body(second)
                && (0.0..=first.size * INDENT_EM).contains(&indent)
                // The top of the next column is no second line.
                && second.left < first.right
                && second.right > first.left
        })
        .map_or(first.left, |second| second.left);
    Some(LineSetting { left, ..*first })
}

/// Whether `line`, set a little larger than the body in a face with no bold, titles the lines
/// after it. A line that size is a heading by size alone only from
/// [`FontStatistics::get_heading_level`]'s threshold up; below it, the line has to be set in one
/// size throughout, stand alone in that size, be a few words that are no sentence, leave the
/// rest of its line empty, and have plain body text start under its own first word. The title of a
/// numbered section may instead have the first of its parts or of a list, or a table, `under` it,
/// however short that is, and that of its first part the section's own title over it
/// (`opens_the_one_above`), set in the same size.
fn is_plain_title(
    line: &TextLine,
    text: &str,
    (above, below): (Option<&LineSetting>, Option<&LineSetting>),
    text_above: Option<&LineSetting>,
    under: Under,
    opens_the_one_above: bool,
    body_size: f32,
) -> bool {
    let text = text.trim_end();
    let size = line.font_size;
    let one_size = || {
        line.spans
            .iter()
            .filter(|s| !s.text.trim().is_empty())
            .all(|s| (s.font_size - size).abs() < 0.3)
    };
    let is_body = |l: &LineSetting| {
        (l.size - body_size).abs() < 0.3 && !l.bold && (l.left - line.x).abs() <= size
    };
    size >= body_size + TITLE_STEP
        && count_visible_chars(text) <= 40
        && text.split_whitespace().count() <= 12
        && !text.ends_with(['.', '!', '?', ',', ';', ':', '。', '，', '、'])
        && !text.starts_with(char::is_lowercase)
        && !counts_pages(text)
        && text.chars().any(char::is_alphabetic)
        && one_size()
        && (opens_the_one_above || above.is_none_or(|l| (l.size - size).abs() >= 0.5))
        && match (above, below) {
            _ if under == Under::Table => true,
            (_, Some(l)) if under == Under::Numbers => {
                (l.size - body_size).abs() < 0.3 || (l.size - size).abs() < 0.3
            }
            (_, Some(l)) => is_body(l) && l.right > line.ink_right() + size,
            // At the foot of a page what it stands over is on the next one: the body text it
            // follows, the headings between them aside, has to say where the body's lines start.
            (_, None) => text_above.is_some_and(is_body),
        }
}

/// Whether `text` ends in a number of its own, as an entry of a contents page does.
fn ends_in_a_page_number(text: &str) -> bool {
    text.rsplit_once(char::is_whitespace)
        .is_some_and(|(_, last)| !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()))
}

/// How far apart, in ems, the baselines of one line's pieces may be.
const LEVEL_EM: f32 = 0.3;

/// The least room, in ems, between the title of a contents entry and its page number.
const NUMBER_ROOM_EM: f32 = 2.0;

/// The end of `line` as an entry of a contents page as printed: its last run is a number, with
/// clear room between it and the title. A title of two lines has it on the last.
fn entry_end(line: &TextLine) -> Option<EntryEnd> {
    let mut runs = line
        .spans
        .iter()
        .rev()
        .filter(|s| !s.text.trim().is_empty());
    let (number, title) = (runs.next()?, runs.next()?);
    let value = page_number(&number.text).filter(|_| ends_a_title(&title.text))?;
    let title_right = title.ink_extent().1;
    (number.x - title_right >= line.font_size * NUMBER_ROOM_EM).then(|| EntryEnd {
        number: value,
        title_left: line.x,
        title_right,
        right: number.ink_extent().1,
        y: line.y,
        size: line.font_size,
    })
}

/// The end of `line` as an entry of a contents page whose leader runs up to its page number.
fn leader_entry_end(line: &TextLine) -> Option<EntryEnd> {
    let text = line.text();
    let last = text.split_whitespace().next_back()?;
    let number = last.trim_start_matches(['.', '…', '·', '‥']);
    let value = page_number(number).filter(|_| ends_a_contents_entry(&text))?;
    Some(EntryEnd {
        number: value,
        title_left: line.x,
        // Where the title ends is not where the leader does.
        title_right: f32::MIN,
        right: line.ink_right(),
        y: line.y,
        size: line.font_size,
    })
}

/// Where an entry of a contents list ends: the number at the right edge.
#[derive(Clone, Copy)]
struct EntryEnd {
    number: i32,
    title_left: f32,
    title_right: f32,
    right: f32,
    y: f32,
    size: f32,
}

impl EntryEnd {
    /// Whether `below` ends the next entry of the same list: its number stands under this one, at
    /// the same right edge, and counts on from it.
    fn is_followed_by(&self, below: &EntryEnd) -> bool {
        /// How far apart two entries may be, in ems: a title of two lines, or a part's first entry.
        const REACH_EM: f32 = 4.0;
        const EDGE_EM: f32 = 0.3;
        let size = self.size.max(below.size);
        let down = self.y - below.y;
        down > size / 2.0
            && down <= size * REACH_EM
            && (self.right - below.right).abs() <= size * EDGE_EM
            && self.number <= below.number
    }
}

/// The page number `text` is, if it is one: `12`, or `xii` of the pages before the first, which
/// comes before every other.
fn page_number(text: &str) -> Option<i32> {
    /// More pages than are numbered in small roman numerals.
    const FRONT_PAGES: i32 = 100;
    let text = text.trim();
    if text.is_empty() || text.len() > 6 {
        return None;
    }
    if text.len() <= 4 && text.bytes().all(|b| b.is_ascii_digit()) {
        return text.parse().ok();
    }
    let mut rest = text;
    let mut value = 0;
    for (numeral, worth) in [("xc", 90), ("l", 50), ("xl", 40), ("x", 10), ("ix", 9)]
        .into_iter()
        .chain([("v", 5), ("iv", 4), ("i", 1)])
    {
        let most = if matches!(numeral, "x" | "i") { 3 } else { 1 };
        for _ in 0..most {
            let Some(after) = rest.strip_prefix(numeral) else {
                break;
            };
            (rest, value) = (after, value + worth);
        }
    }
    (rest.is_empty() && value < FRONT_PAGES).then_some(value - FRONT_PAGES)
}

/// Whether `text` could end the title of a contents entry: it has a word, not a symbol of a
/// formula.
fn ends_a_title(text: &str) -> bool {
    text.split(|c: char| !c.is_alphabetic())
        .any(|word| word.chars().nth(1).is_some() || word.chars().any(is_hangul_char))
}

/// Which of `ends`, from the top down, end an entry of a contents list: two or more that follow
/// each other, their numbers going up.
///
/// Numbers that count one by one, a gap for an empty line aside, are those of the lines, printed
/// in the margin of a manuscript, when the lines beside them are long and end at one edge as
/// titles do not. Beside short names they are the figures of a table (`Part A  640` over
/// `Part B  641`), which go with the names as page numbers do with titles.
/// Numbers that are mostly the same are a column of figures.
fn contents_entries(ends: &[Option<EntryEnd>]) -> Vec<bool> {
    /// The fewest lines counted one by one that are numbered lines.
    const NUMBERED_LINES: usize = 3;
    let mut entries = vec![false; ends.len()];
    let mut run: Vec<(usize, EntryEnd)> = Vec::new();
    let mut close = |run: &mut Vec<(usize, EntryEnd)>| {
        let steps = || run.windows(2).map(|w| w[1].1.number - w[0].1.number);
        let rising = steps().filter(|&step| step > 0).count();
        let by_one = steps().filter(|&step| step == 1).count();
        let edge = run
            .iter()
            .map(|(_, e)| e.title_right)
            .fold(f32::MIN, f32::max);
        let full = |(_, e): &&(usize, EntryEnd)| {
            edge - e.title_right < e.size
                && e.title_right - e.title_left >= e.size * RUNNING_LINE_EM
        };
        let counts_lines = run.len() >= NUMBERED_LINES
            && by_one * 4 >= steps().count() * 3
            && run.iter().filter(full).count() * 2 >= run.len();
        if rising > 0 && (rising + 1) * 2 >= run.len() && !counts_lines {
            run.iter().for_each(|&(i, _)| entries[i] = true);
        }
        run.clear();
    };
    for (i, end) in ends.iter().enumerate() {
        let Some(end) = *end else { continue };
        if run
            .last()
            .is_some_and(|(_, above)| !above.is_followed_by(&end))
        {
            close(&mut run);
        }
        run.push((i, end));
    }
    close(&mut run);
    entries
}

/// Text drawn without a break on one baseline, in one size, however many runs it is drawn in: some
/// producers place every letter by itself, and one such run is neither a word nor a figure.
struct Piece {
    /// The runs it is drawn in, from left to right.
    of: Vec<usize>,
    text: String,
    /// Where its ink begins and ends.
    x: (f32, f32),
    y: f32,
    size: f32,
}

/// The pieces of level text on a page.
fn pieces(spans: &[TextSpan]) -> Vec<Piece> {
    let one_size = |&a: &usize, &b: &usize| {
        let (a, b) = (spans[a].font_size, spans[b].font_size);
        a.min(b) >= a.max(b) * 0.9
    };
    line_stretches(spans)
        .iter()
        .filter(|stretch| !spans[stretch[0]].is_rotated())
        // An exponent is not the last digit of what it is set to.
        .flat_map(|stretch| stretch.chunk_by(one_size))
        .map(|of| Piece {
            text: stretch_text(spans, of),
            x: of
                .iter()
                .map(|&i| (spans[i].x, spans[i].ink_extent().1))
                .fold((f32::MAX, f32::MIN), |e, x| (e.0.min(x.0), e.1.max(x.1))),
            y: spans[of[0]].y,
            size: spans[of[0]].font_size,
            of: of.to_vec(),
        })
        .collect()
}

/// The entries of the contents lists on a page: the end of the title and the number.
fn contents_numbers(pieces: &[Piece]) -> Vec<(&Piece, &Piece)> {
    /// How far apart two numbers of the lines of one listing or two notes may stand, in ems.
    const REACH_EM: f32 = 4.0;
    // The numbers of what follows them: of the note after one, level with the last line of a note in
    // the column before, or of a line of a listing.
    let leading: Vec<&Piece> = pieces
        .iter()
        .filter(|number| {
            page_number(&number.text).is_some()
                && pieces.iter().any(|t| {
                    (t.y - number.y).abs() < number.size * LEVEL_EM
                        && t.x.0 > number.x.0
                        && t.x.0 - number.x.1 < number.size * NUMBER_ROOM_EM
                })
        })
        .collect();
    let mut found: Vec<((&Piece, &Piece), EntryEnd)> = pieces
        .iter()
        .filter_map(|number| {
            let (value, size) = (page_number(&number.text)?, number.size);
            // A line set further in stands further from its number, which is in one column with
            // the others.
            let one = |a: f32, b: f32| (a - b).abs() < size * LEVEL_EM;
            let numbers_what_follows = leading.iter().any(|other| {
                (other.y - number.y).abs() <= size * REACH_EM
                    && (one(other.x.0, number.x.0) || one(other.x.1, number.x.1))
            });
            if numbers_what_follows {
                return None;
            }
            let before = || {
                pieces
                    .iter()
                    .filter(|t| t.x.0 < number.x.0 && (t.y - number.y).abs() < size * LEVEL_EM)
            };
            let title = before().max_by(|a, b| a.x.0.total_cmp(&b.x.0))?;
            let room = number.x.0 - title.x.1;
            (ends_a_title(&title.text) && room >= size * NUMBER_ROOM_EM).then(|| {
                let end = EntryEnd {
                    number: value,
                    title_left: before().map(|t| t.x.0).fold(f32::MAX, f32::min),
                    title_right: title.x.1,
                    right: number.x.1,
                    y: number.y,
                    size,
                };
                ((title, number), end)
            })
        })
        .collect();
    // One list after another: the numbers at one edge from the top down.
    found.sort_by(|(_, a), (_, b)| {
        let edge = |e: &EntryEnd| (e.right / e.size.max(1.0)).round();
        edge(a).total_cmp(&edge(b)).then(b.y.total_cmp(&a.y))
    });
    let ends: Vec<_> = found.iter().map(|&(_, end)| Some(end)).collect();
    found
        .into_iter()
        .zip(contents_entries(&ends))
        .filter_map(|((entry, _), is_entry)| is_entry.then_some(entry))
        .collect()
}

/// The entries of the contents lists on a page as rows from title to number, so that the room
/// between the two is not taken for one between columns.
fn contents_rows(pieces: &[Piece]) -> impl Iterator<Item = super::xycut::Block> + '_ {
    contents_numbers(pieces)
        .into_iter()
        .map(|(title, number)| super::xycut::Block {
            x: title.x.0,
            y: number.y + number.size,
            width: number.x.1 - title.x.0,
            height: number.size,
        })
}

/// The rows a column of figures makes with the short texts level with it (`640  Part A` over
/// `641  Part B`), so that the room between the two is not taken for one between columns: figures
/// alone are never a column of text.
///
/// Two or more figures one under the other at one edge are such a column when the rows all begin
/// at one place and together hold more room than ink: one long name does not fill a table. Beside running text they are something else -- the
/// numbers of its lines, a page number, a chart's scale in the next column.
fn figure_rows(pieces: &[Piece]) -> Vec<super::xycut::Block> {
    /// How far apart two rows may be, in ems.
    const REACH_EM: f32 = 4.0;
    const EDGE_EM: f32 = 0.3;

    struct Row {
        figure: (f32, f32),
        ends: (f32, f32),
        ink: f32,
        y: f32,
        size: f32,
    }
    let is_figure = |text: &str| {
        text.len() <= 15
            && text.bytes().any(|b| b.is_ascii_digit())
            && text
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b',' | b'.' | b'-' | b'%'))
    };
    let mut level: Vec<&Piece> = pieces.iter().collect();
    level.sort_by(|a, b| b.y.total_cmp(&a.y));
    let mut rows: Vec<Row> = Vec::new();
    for (i, figure) in level.iter().enumerate() {
        if !is_figure(&figure.text) {
            continue;
        }
        let (size, own) = (figure.size, figure.x);
        let on_its_line = |s: &&&Piece| (s.y - figure.y).abs() < size * LEVEL_EM;
        let above = level[..i].iter().rev().take_while(on_its_line);
        let below = level[i + 1..].iter().take_while(on_its_line);
        let (mut ends, mut ink) = (own, own.1 - own.0);
        let (mut room, mut has_words) = (f32::MAX, false);
        // An exponent or an index is smaller than what it is set to.
        let mut full_size = true;
        let mut beside: Vec<(f32, f32)> = Vec::new();
        for other in above.chain(below) {
            let (left, right) = other.x;
            ends = (ends.0.min(left), ends.1.max(right));
            ink += right - left;
            room = room.min((left - own.1).max(own.0 - right));
            // One letter is a symbol, not a name.
            has_words |= other.text.chars().filter(|c| c.is_alphabetic()).count() > 1;
            full_size &= size >= other.size * 0.9;
            beside.push((left, right));
        }
        beside.sort_by(|a, b| a.0.total_cmp(&b.0));
        beside.dedup_by(|next, run| {
            // Past what a line sets off its baseline: an index, a fraction.
            let joined = next.0 - run.1 < size * 3.0;
            if joined {
                run.1 = run.1.max(next.1);
            }
            joined
        });
        let runs_on = |run: &(f32, f32)| run.1 - run.0 >= size * RUNNING_LINE_EM;
        if has_words && full_size && !beside.iter().any(runs_on) && room >= size * NUMBER_ROOM_EM {
            rows.push(Row {
                figure: own,
                ends,
                ink,
                y: figure.y,
                size,
            });
        }
    }
    let follows = |above: &Row, below: &Row| {
        let size = above.size.max(below.size);
        let one = |a: f32, b: f32| (a - b).abs() <= size * EDGE_EM;
        let down = above.y - below.y;
        down > size / 2.0
            && down <= size * REACH_EM
            && one(above.ends.0, below.ends.0)
            && (one(above.figure.0, below.figure.0) || one(above.figure.1, below.figure.1))
    };
    // The columns the rows make, each named by its first.
    let mut column: Vec<usize> = (0..rows.len()).collect();
    for i in 0..rows.len() {
        let reach = |r: &Row| rows[i].y - r.y <= rows[i].size.max(r.size) * REACH_EM;
        for j in i + 1..rows.len() {
            if !reach(&rows[j]) {
                break;
            }
            if follows(&rows[i], &rows[j]) {
                column[j] = column[i];
                break;
            }
        }
    }
    let is_table = |of: usize| {
        let own = || rows.iter().zip(&column).filter(|(_, &c)| c == of);
        let (rows, ink) = own().fold((0, 0.0), |(n, ink), (r, _)| (n + 1, ink + r.ink));
        let wide = own().map(|(r, _)| r.ends.1 - r.ends.0).fold(0.0, f32::max);
        rows > 1 && ink * 2.0 <= wide * rows as f32
    };
    rows.iter()
        .zip(&column)
        .filter(|(_, &of)| is_table(of))
        .map(|(row, _)| super::xycut::Block {
            x: row.ends.0,
            y: row.y + row.size,
            width: row.ends.1 - row.ends.0,
            height: row.size,
        })
        .collect()
}

/// How a line of a page is set, for telling its neighbours apart.
struct LineSetting {
    size: f32,
    bold: bool,
    left: f32,
    right: f32,
}

/// Whether `text` opens with a list item's glyph — a bullet or an enclosed enumeration —
/// rather than a heading or plain text.
///
/// Such a line is an enumeration inside body content no matter how large its font is, and a
/// document that renders its lists in a display face would otherwise fill the output with
/// headings. Enclosed enumerations (①, ⒈, ㈀, ❶ …) count: Korean documents use them for
/// choices and clause lists, which are the least heading-like things on the page.
///
/// A dash that signs a number is not a bullet ([`opens_with_signed_number`]): a statistical
/// table drawn as text lines puts `-0.2` at the start of a line, and read as a marker the
/// value lost its sign.
fn opens_a_list_item(text: &str) -> bool {
    let text = text.trim_start();
    let mut chars = text.chars();
    let first = chars.next();
    // A bullet stands alone: the same glyph twice is text (a masked name, `○○○`; a rule, `--`).
    first.is_some_and(is_list_glyph) && chars.next() != first && !opens_with_signed_number(text)
}

/// Whether `text` is a word of two Hangul syllables or ideographs: `보고`, `目的`. In these
/// scripts that is a whole title, where two letters of another are a label or a fragment.
fn is_short_cjk_word(text: &str) -> bool {
    let text = text.trim();
    text.chars().count() == 2
        && text
            .chars()
            .all(|c| is_hangul_char(c) || matches!(c, '\u{3400}'..='\u{9FFF}'))
}

/// Whether `curr`, which opens with what could be a list marker, continues the sentence
/// `prev` was broken in rather than opening a list item.
///
/// A dash is a character as well as a bullet: `51 – 99 staff` broken after `51` puts the en
/// dash at the start of the next line. A number set against a word with no gap (`3.Results`)
/// is a list marker or a reference in running text (`see Chapter` / `3.Results`). Where `prev`
/// runs to the column's edge (`prev_wraps`) the typesetter broke it there, and where it ends
/// without closing a sentence or clause the sentence goes on — a list item would start after
/// the sentence that introduces it. A bullet glyph is never running text, and a number with a
/// space after it is a marker as it always was.
fn continues_after_a_wrap(prev: &str, curr: &str, prev_wraps: bool) -> bool {
    let curr = curr.trim_start();
    let opens_with_dash = curr.starts_with(['-', '\u{2012}', '\u{2013}', '\u{2014}']);
    let closes = prev
        .trim_end()
        .ends_with(['.', ':', ';', '!', '?', '。', '：']);
    // A number after a line that is itself a list item is the next item, not a reference the
    // item's sentence carried over.
    let numbered_continuation =
        opens_with_number_against_a_word(curr) && detect_list_marker(prev).is_none();
    prev_wraps && (opens_with_dash || numbered_continuation) && !closes
}

/// Whether `text` opens with a list number set against its first word, no gap between them
/// (`1.First`, `12)Twelfth`).
fn opens_with_number_against_a_word(text: &str) -> bool {
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    (1..=3).contains(&digits)
        && text[digits..].starts_with(['.', ')'])
        && text[digits + 1..]
            .chars()
            .next()
            .is_some_and(char::is_alphabetic)
}

/// Whether `text` opens with a number carrying a minus sign: a dash printed against a digit
/// (`-0.2`, `−12`, `–3`) or against a decimal point and a digit (`-.5`).
///
/// A bullet is followed by its item's words, a sign by its number, and nothing comes between
/// a sign and its number — so a dash with a space after it is a marker even before a number
/// (`- 2023.1.12 …`), and a dash against a letter is a bullet drawn without a gap
/// (`-item`). A sign drawn as a run of its own against the number joins it the same way, as
/// [`TextLine::text`] joins two runs with no gap between them.
pub(crate) fn opens_with_signed_number(text: &str) -> bool {
    let mut chars = text.trim_start().chars();
    let (Some(sign), Some(next)) = (chars.next(), chars.next()) else {
        return false;
    };
    is_minus_sign(sign)
        && (next.is_ascii_digit()
            || (next == '.' && chars.next().is_some_and(|c| c.is_ascii_digit())))
}

/// The characters a number's minus sign is printed with: the hyphen-minus, the minus sign
/// itself, the figure and en dashes typesetters set for it, and their small and fullwidth
/// forms. The em dash is not among them.
fn is_minus_sign(c: char) -> bool {
    HYPHENS.contains(&c)
        || matches!(
            c,
            '\u{2012}' | '\u{2013}' | '\u{2212}' | '\u{FE63}' | '\u{FF0D}'
        )
}

/// Whether `c` is a bullet or an enclosed-enumeration glyph — what can open a list item.
fn is_list_glyph(c: char) -> bool {
    const BULLETS: &[char] = &[
        '*', '·', '∙', 'ㆍ', 'ㅇ', '•', '◦', '○', '●', '◎', '■', '□', '▪', '▫', '◼', '◾', '◆',
        '◇', '★', '☆', '※', '→', '▶', '►', '▷', '▹', '◁', '◀', '◃', '◂', '☞',
    ];

    DASHES.contains(&c)
        || BULLETS.contains(&c)
        || matches!(c,
            // Enclosed Alphanumerics: ①-⑳, ⑴-⒇, ⒈-⒛, ⓐ-ⓩ, Ⓐ-Ⓩ, ⓪, ⓫-⓾
            '\u{2460}'..='\u{24FF}'
            // Dingbats: negative and sans-serif circled digits ❶-➓
            | '\u{2776}'..='\u{2793}'
            // Enclosed CJK: parenthesized hangul ㈀-㈜, circled hangul ㉠-㉻
            | '\u{3200}'..='\u{32FF}'
        )
}

/// A list marker recognized at the very start of a line's text.
struct ListMarkerMatch {
    /// `Some(n)` for an ordered item's printed number; `None` for a bullet or
    /// enclosed-enumeration glyph ([`opens_a_list_item`]).
    ordered_number: Option<u32>,
    /// Bytes of the line's text — the marker plus the whitespace right after
    /// it — to strip before treating the rest as the item's visible content.
    prefix_len: usize,
}

/// Recognize a list marker opening `text`, if any.
///
/// The unordered case reuses [`opens_a_list_item`]'s bullet/enclosed-enumeration
/// glyphs, so a dash that signs a number (`-0.2`) is not a marker. The ordered case is a
/// literal `"<1-3 digits>."` or `"<1-3 digits>)"`
/// prefix, followed by a space or by a word set against it with no gap whose first
/// letter is not lowercase and is followed by another letter (`1.First`, not
/// `2.x` or `3.B`, which more often wrap prose) — the number is read off the page
/// as printed, not inferred: unpdf
/// analyzes one page at a time and has no cross-line state to detect a
/// *continuing* sequence the way undoc/unhwp's two-pass IR can (see the
/// umbrella ROADMAP's U-3 notes on why that logic doesn't port). The 3-digit
/// cap keeps a 4+ digit prefix (a year, in "2024. 01. 15") from being read as
/// an implausible ordered-list start.
fn detect_list_marker(text: &str) -> Option<ListMarkerMatch> {
    let leading_ws = text.len() - text.trim_start().len();
    let trimmed = &text[leading_ws..];
    let first = trimmed.chars().next()?;

    if opens_a_list_item(trimmed) {
        let marker_len = first.len_utf8();
        let after = &trimmed[marker_len..];
        let ws_len = after.len() - after.trim_start().len();
        return Some(ListMarkerMatch {
            ordered_number: None,
            prefix_len: leading_ws + marker_len + ws_len,
        });
    }

    let digits_len = trimmed
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(trimmed.len());
    if digits_len == 0 || digits_len > 3 {
        return None;
    }
    let after_digits = &trimmed[digits_len..];
    let delim = after_digits.chars().next()?;
    if delim != '.' && delim != ')' {
        return None;
    }
    let after_delim = &after_digits[delim.len_utf8()..];
    let mut next = after_delim.chars();
    let opens_a_word = match (next.next(), next.next()) {
        (Some(c), Some(d)) => c.is_alphabetic() && !c.is_lowercase() && d.is_alphabetic(),
        _ => false,
    };
    if !after_delim.is_empty() && !after_delim.starts_with(char::is_whitespace) && !opens_a_word {
        return None;
    }
    let number: u32 = trimmed[..digits_len].parse().ok()?;
    let ws_len = after_delim.len() - after_delim.trim_start().len();
    Some(ListMarkerMatch {
        ordered_number: Some(number),
        prefix_len: leading_ws + digits_len + delim.len_utf8() + ws_len,
    })
}

/// Font statistics for heading detection.
#[derive(Debug, Clone, Default)]
pub struct FontStatistics {
    /// Body text font size (most common)
    pub body_size: f32,
    /// Font sizes larger than body (potential headings)
    pub heading_sizes: Vec<f32>,
    /// All observed font sizes with frequency (BTreeMap for deterministic iteration)
    pub size_histogram: BTreeMap<i32, usize>,
}

impl FontStatistics {
    /// Add a font size observation.
    pub fn add_size(&mut self, size: f32) {
        self.add_weighted(size, 1);
    }

    /// Add `text` set at `size`, counted by its characters: the body size is the size most
    /// of the text is set in. Counted by span, it would be whatever size a producer drew in
    /// the most pieces — and on a page whose running text sits in a table, a heading or two
    /// left outside it would pass for the body.
    pub fn add_text(&mut self, size: f32, text: &str) {
        self.add_chars(size, Self::weight_of(text));
    }

    /// Add `chars` characters set at `size` — see [`Self::add_text`].
    pub fn add_chars(&mut self, size: f32, chars: usize) {
        if chars > 0 {
            self.add_weighted(size, chars);
        }
    }

    /// What `text` counts for in the histogram: its characters other than whitespace.
    pub fn weight_of(text: &str) -> usize {
        text.chars().filter(|c| !c.is_whitespace()).count()
    }

    fn add_weighted(&mut self, size: f32, weight: usize) {
        let key = (size * 10.0) as i32; // Round to 0.1 precision
        *self.size_histogram.entry(key).or_insert(0) += weight;
    }

    /// Calculate body size and heading sizes.
    pub fn analyze(&mut self) {
        if self.size_histogram.is_empty() {
            self.body_size = 12.0;
            return;
        }

        // Find the most common font size (body text)
        let (body_key, _) = self
            .size_histogram
            .iter()
            .max_by_key(|(_, count)| *count)
            .unwrap();
        self.body_size = *body_key as f32 / 10.0;

        // Find sizes larger than body (potential headings)
        let mut larger_sizes: Vec<f32> = self
            .size_histogram
            .keys()
            .filter(|k| **k as f32 / 10.0 > self.body_size + 0.5)
            .map(|k| *k as f32 / 10.0)
            .collect();
        larger_sizes.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        self.heading_sizes = larger_sizes;
    }

    /// Get heading level for a font size (1-6, or 0 for body text).
    ///
    /// Conservative: requires font size ≥ body + 2.5 to qualify, or body + 1.5
    /// combined with bold. Caps at level 4 to avoid `#####` spam.
    pub fn get_heading_level(&self, font_size: f32, is_bold: bool) -> u8 {
        let strong_threshold = self.body_size + 2.5;
        let bold_threshold = self.body_size + 1.5;

        let qualifies = font_size >= strong_threshold || (is_bold && font_size >= bold_threshold);
        if !qualifies {
            return 0;
        }

        // Rank within distinct heading-size tiers. We dedupe `heading_sizes`
        // on the fly so that sizes clustered within 2pt count as one tier —
        // Hancom docs have many discrete sizes that would otherwise produce
        // erratic H-level assignment.
        let mut tier = 0u8;
        let mut last_tier_size: Option<f32> = None;
        for &heading_size in &self.heading_sizes {
            let is_new_tier = match last_tier_size {
                None => true,
                Some(prev) => (prev - heading_size).abs() >= 2.0,
            };
            if is_new_tier {
                tier = tier.saturating_add(1);
                last_tier_size = Some(heading_size);
            }
            if font_size >= heading_size - 0.5 {
                return tier.min(4);
            }
        }
        4
    }
}

impl<'a> LayoutAnalyzer<'a> {
    /// Create a new layout analyzer.
    pub fn new(backend: &'a dyn PdfBackend) -> Self {
        Self {
            backend,
            font_stats: FontStatistics::default(),
            suppress_low_confidence_ocr: true,
            omit_running_heads: false,
            keep_unconfirmed_page_numbers: false,
            ocr_text_suppressed: Cell::new(false),
            text_op_count: Cell::new(0),
            image_op_count: Cell::new(0),
            form_op_count: Cell::new(0),
            suppressed_text_runs: Cell::new(0),
            unreadable_fonts: RefCell::new(Vec::new()),
            damaged_fonts: RefCell::new(Vec::new()),
            unseen_text: RefCell::new(Vec::new()),
            image_placements: RefCell::new(Vec::new()),
            undecodable_content_streams: Cell::new(0),
            page_facts: Cell::new(PageFacts::default()),
            omitted: RefCell::new(Vec::new()),
            folios: std::sync::Arc::default(),
            links: RefCell::new(None),
        }
    }

    /// Enable or disable dropping of low-confidence OCR text layers.
    pub fn with_ocr_suppression(mut self, enabled: bool) -> Self {
        self.suppress_low_confidence_ocr = enabled;
        self
    }

    /// Omit or keep the running heads and feet of a page (default: keep).
    pub fn with_running_head_omission(mut self, enabled: bool) -> Self {
        self.omit_running_heads = enabled;
        self
    }

    /// Keep or drop the numbers with text on their line that no other page confirms as page
    /// numbers (default: drop; see
    /// [`ParseOptions::keep_unconfirmed_page_numbers`](super::ParseOptions::keep_unconfirmed_page_numbers)).
    pub fn with_unconfirmed_page_numbers(mut self, keep: bool) -> Self {
        self.keep_unconfirmed_page_numbers = keep;
        self
    }

    /// Share `folios` with the analyzers of the document's other pages.
    pub(crate) fn with_folios(mut self, folios: std::sync::Arc<Folios>) -> Self {
        self.folios = folios;
        self
    }

    /// The page numbers left out of the page last analysed
    /// (see [`Page::omitted_page_numbers`](crate::model::Page::omitted_page_numbers)).
    pub fn omitted_page_numbers(&self) -> Vec<OmittedPageNumber> {
        self.omitted
            .borrow()
            .iter()
            .filter(|o| !o.in_cell)
            .map(|o| o.number.clone())
            .collect()
    }

    /// Whether any page analysed so far had its OCR text layer dropped.
    pub fn ocr_text_suppressed(&self) -> bool {
        self.ocr_text_suppressed.get()
    }

    /// Text runs discarded by the font decoder on the page last analysed.
    ///
    /// Non-zero means the page's output is missing content the document contained —
    /// the decoder could not read those runs and dropped them rather than emit noise.
    pub fn suppressed_text_runs(&self) -> usize {
        self.suppressed_text_runs.get()
    }

    /// The fonts behind [`Self::suppressed_text_runs`] on the page last analysed: one
    /// entry per font and reason, in order of first occurrence.
    pub fn unreadable_fonts(&self) -> Vec<UnreadableFont> {
        self.unreadable_fonts.borrow().clone()
    }

    /// Fonts of the page last analysed whose text was read with damaged data
    /// (see [`Page::damaged_fonts`](crate::model::Page::damaged_fonts)).
    pub fn damaged_fonts(&self) -> Vec<String> {
        self.damaged_fonts.borrow().clone()
    }

    /// The text of the page last analysed that a viewer does not show, with why.
    pub fn unseen_text(&self) -> Vec<UnseenText> {
        self.unseen_text.borrow().clone()
    }

    /// The image XObjects the page last analysed paints, and where, in painting order.
    pub fn image_placements(&self) -> Vec<(ObjectId, ImagePlacement)> {
        self.image_placements.borrow().clone()
    }

    /// Content streams of the page last analysed that could not be decoded.
    ///
    /// Non-zero means the page's output is missing whatever those streams held.
    pub fn undecodable_content_streams(&self) -> usize {
        self.undecodable_content_streams.get()
    }

    /// The operator counts of the page last analysed — what tells an image-only scanned
    /// page apart from a blank one; `parse_single_page` copies them onto the `Page`.
    pub fn page_op_counts(&self) -> PageOpCounts {
        PageOpCounts {
            text: self.text_op_count.get(),
            image: self.image_op_count.get(),
            form: self.form_op_count.get(),
        }
    }

    /// What reading the page last analysed found out about it.
    pub fn page_facts(&self) -> PageFacts {
        let mut facts = self.page_facts.get();
        facts.link_annotations_incomplete = self
            .links
            .borrow()
            .as_ref()
            .is_some_and(PageLinks::incomplete);
        facts
    }

    fn has_links(&self) -> bool {
        self.links
            .borrow()
            .as_ref()
            .is_some_and(PageLinks::has_links)
    }

    pub(crate) fn clear_page_links(&self) -> bool {
        self.links
            .borrow()
            .as_ref()
            .is_some_and(PageLinks::clear_all_links)
    }

    fn links_for_run(
        &self,
        run: &DecodedRun,
        position: Option<Shift>,
        params: &super::text_state::TextParams,
        matrix: &super::text_state::TextMatrix,
        ctm: &[f32; 6],
        clip: &ClipTracker,
    ) -> Vec<TextLink> {
        let links = self.links.borrow();
        let Some(page) = links.as_ref().filter(|p| p.has_links()) else {
            return Vec::new();
        };
        if run.decoded.text.trim().is_empty() || matches!(params.render_mode, 3 | 7) {
            return Vec::new();
        }
        let start = position.unwrap_or_default();
        let start = matrix.point(start.tx, start.ty + params.rise);
        let start = apply_ctm(ctm, start.0, start.1);
        let size = params.size * matrix.vertical_scale() * ctm_y_scale(ctm);
        let (Some(mut position), Some(glyphs)) = (position, run.glyphs.as_deref()) else {
            if clip.admits(&run_bounds(start, None, size)) {
                page.mark_incomplete();
            }
            return Vec::new();
        };
        let whole = super::backend::TextCluster {
            text: 0..run.decoded.text.len(),
            glyphs: 0..glyphs.len(),
        };
        let clusters = run
            .clusters
            .as_deref()
            .unwrap_or(std::slice::from_ref(&whole));
        let mut result = Vec::new();
        let mut at = 0;
        for cluster in clusters {
            if cluster.glyphs.start != at
                || cluster.glyphs.end > glyphs.len()
                || run.decoded.text.get(cluster.text.clone()).is_none()
            {
                page.mark_incomplete();
                return Vec::new();
            }
            let mut owner = None;
            let mut first = true;
            let mut mixed = false;
            let mut any = false;
            for glyph in &glyphs[cluster.glyphs.clone()] {
                let origin = position + params.origin_offset(glyph);
                let center = matrix.point(
                    origin.tx + glyph.width * params.size * params.horizontal_scale / 2000.0,
                    origin.ty + params.rise + params.size * 0.3,
                );
                let center = apply_ctm(ctm, center.0, center.1);
                let point = Bounds {
                    x0: center.0,
                    y0: center.1,
                    x1: center.0,
                    y1: center.1,
                };
                let current = if clip.admits(&point) {
                    page.owner(center)
                } else {
                    None
                };
                any |= current.is_some();
                if first {
                    owner = current;
                    first = false;
                } else if owner != current {
                    mixed = true;
                }
                position += params.glyph_advance(glyph);
            }
            at = cluster.glyphs.end;
            if !cluster.text.is_empty() {
                if mixed && any {
                    page.mark_incomplete();
                } else if let Some(owner) = owner {
                    push_range(&mut result, cluster.text.clone(), LinkSpanStyle::new(owner));
                }
            }
        }
        result
    }

    /// Record how many tables were built from the page's ruling-line grids.
    pub(crate) fn note_ruled_tables(&self, tables: usize) {
        let mut facts = self.page_facts.get();
        facts.ruled_tables = tables as u32;
        self.page_facts.set(facts);
    }

    /// The display names of the fonts the names in `scope` refer to.
    fn font_names(&self, scope: ResourceScope) -> HashMap<Vec<u8>, FontInfo> {
        self.backend
            .page_fonts(scope)
            .unwrap_or_default()
            .into_iter()
            .map(|fi| {
                (
                    fi.name,
                    FontInfo {
                        name: fi.base_font,
                        bold: fi.bold,
                        italic: fi.italic,
                        fixed_pitch: fi.fixed_pitch,
                    },
                )
            })
            .collect()
    }

    /// Get mutable reference to font statistics (for external use).
    pub fn font_stats_mut(&mut self) -> &mut FontStatistics {
        &mut self.font_stats
    }

    /// Public wrapper for group_spans_into_lines.
    pub fn group_spans_into_lines_pub(&self, spans: Vec<TextSpan>) -> Vec<TextLine> {
        self.group_spans_into_lines(spans)
    }

    /// [`group_spans_into_lines_pub`](Self::group_spans_into_lines_pub) on a page whose tables
    /// were taken out of `spans`, each row of one a block of `table_rows`.
    ///
    /// The rows hold the tables' places while the page is divided. Without them a table leaves
    /// a blank band behind, and two columns with a table each at about one height are cut across
    /// there: the right column's upper half was read before the left column's lower one.
    pub(crate) fn group_spans_into_lines_around(
        &self,
        spans: Vec<TextSpan>,
        table_rows: &[super::xycut::Block],
    ) -> Vec<TextLine> {
        self.group_spans_with(spans, table_rows)
    }

    /// Public wrapper for detect_headings.
    pub fn detect_headings_pub(&self, lines: Vec<TextLine>) -> Vec<TextLine> {
        Self::detect_headings(&self.font_stats, lines)
    }

    /// Public wrapper for detect_headings around tables taken out of the text.
    pub fn detect_headings_around_pub(
        &self,
        lines: Vec<TextLine>,
        tables: &[TakenTable],
    ) -> Vec<TextLine> {
        Self::detect_headings_around(&self.font_stats, lines, tables)
    }

    /// Public wrapper for group_lines_into_blocks around tables taken out of the text: no
    /// block runs across one.
    pub fn group_lines_into_blocks_around_pub(
        &self,
        lines: Vec<TextLine>,
        tables: &[TakenTable],
    ) -> Vec<TextBlock> {
        Self::group_lines_into_blocks_around(lines, tables)
    }

    /// The turn of a page: how `/Rotate` takes its user space to the page as shown.
    fn page_turn(&self, page_id: super::backend::PageId) -> PageTurn {
        PageTurn::new(
            self.backend.crop_box(page_id),
            self.backend.page_rotation(page_id),
        )
    }

    /// Measure `spans` from the lower left corner of the page as shown, where a crop box may stand
    /// away from the origin the page's content is drawn from.
    pub(crate) fn place_on_shown_page(&self, spans: &mut [TextSpan], page_num: u32) {
        if let Some(&page_id) = self.backend.pages().get(&page_num) {
            let shown = self.page_turn(page_id).shown;
            for span in spans {
                span.x -= shown.llx;
                span.y -= shown.lly;
            }
        }
    }

    /// Filter header/footer spans in-place using page dimensions.
    ///
    /// Exposed so callers that operate on raw spans (e.g., the table-detection
    /// path) can apply the same margin filtering that `extract_page_blocks` uses.
    pub fn filter_spans_for_page(&self, spans: &mut Vec<TextSpan>, page_num: u32) {
        let pages = self.backend.pages();
        if let Some(&page_id) = pages.get(&page_num) {
            let page_box = self.page_turn(page_id).shown;
            self.folios.note(page_num, folios_of(spans, page_box));
            let count = pages.len() as u32;
            let count_on = |folio: Folio, enough: usize| {
                self.folios
                    .count_on(folio, page_num, count, enough, |p| self.read_folios(p))
            };
            let numbering = Numbering {
                page: page_num,
                count_on: &count_on,
            };
            // What a document of one page is held to when its numbers are to be confirmed: pages
            // that confirm none.
            let unconfirmed = Numbering {
                page: u32::MAX,
                count_on: &|_, _| false,
            };
            let numbering = match count {
                0 | 1 => self.keep_unconfirmed_page_numbers.then_some(&unconfirmed),
                _ => Some(&numbering),
            };
            let mut numbers = filter_header_footer_spans(spans, page_box, numbering);
            if let Some(numbering) = numbering {
                numbers.extend(take_last_line_number(spans, page_box, numbering));
            }
            let mut omitted = numbers
                .iter()
                .fold(0u32, |n, o| n.saturating_add(o.chars()));
            self.omitted.borrow_mut().extend(numbers);
            if self.omit_running_heads {
                omitted = omitted.saturating_add(remove_running_lines(spans, page_box));
            }
            let mut facts = self.page_facts.get();
            facts.omitted_page_number_chars =
                facts.omitted_page_number_chars.saturating_add(omitted);
            self.page_facts.set(facts);
        }
    }

    /// The numbers of another page of the document that may be its page number.
    fn read_folios(&self, page_num: u32) -> Vec<Folio> {
        let page = LayoutAnalyzer::new(self.backend)
            .with_ocr_suppression(self.suppress_low_confidence_ocr);
        match (
            self.backend.pages().get(&page_num),
            page.extract_page_spans(page_num),
        ) {
            (Some(&id), Ok(spans)) => folios_of(&spans, page.page_turn(id).shown),
            _ => Vec::new(),
        }
    }

    /// [`filter_spans_for_page`](Self::filter_spans_for_page) on a page with ruled `grids`: a
    /// number in a cell of a ruled row is the table's, wherever on the page the row stands.
    ///
    /// A cell counts as one only with text in another column of its row. A page's folio can stand
    /// inside a frame drawn round the page, and stands alone there.
    ///
    /// The numbers kept as cells are put last; their count is returned.
    pub(crate) fn filter_spans_around_grids(
        &self,
        spans: &mut Vec<TextSpan>,
        page_num: u32,
        grids: &[&super::lattice::LatticeGrid],
    ) -> usize {
        let cells = super::lattice::cells_of_ruled_rows(grids, spans);
        self.filter_spans_for_page(spans, page_num);
        let mut returned = 0;
        let kept = spans.len();
        for cell in cells {
            let there = |s: &TextSpan| s.x == cell.x && s.y == cell.y && s.text == cell.text;
            if !spans.iter().any(there) {
                returned += cell.text.chars().filter(|c| !c.is_whitespace()).count();
                self.mark_omitted(&cell, true);
                spans.push(cell);
            }
        }
        let mut facts = self.page_facts.get();
        facts.omitted_page_number_chars = facts
            .omitted_page_number_chars
            .saturating_sub(u32::try_from(returned).unwrap_or(u32::MAX));
        self.page_facts.set(facts);
        spans.len() - kept
    }

    /// Say of the number left out that `span` is a piece of whether it stands in a table's cell.
    fn mark_omitted(&self, span: &TextSpan, in_cell: bool) {
        for omitted in self.omitted.borrow_mut().iter_mut() {
            if omitted.pieces.contains(&(span.x, span.y)) {
                omitted.in_cell = in_cell;
            }
        }
    }

    /// Count `spans` as page numbers left out after all: the ruled row that held them made no table.
    pub(crate) fn count_as_page_numbers(&self, spans: &[TextSpan]) {
        for span in spans {
            self.mark_omitted(span, false);
        }
        let chars = spans
            .iter()
            .flat_map(|s| s.text.chars())
            .filter(|c| !c.is_whitespace())
            .count();
        let mut facts = self.page_facts.get();
        facts.omitted_page_number_chars = facts
            .omitted_page_number_chars
            .saturating_add(u32::try_from(chars).unwrap_or(u32::MAX));
        self.page_facts.set(facts);
    }

    /// Extract text spans from a page with position and font information.
    pub fn extract_page_spans(&self, page_num: u32) -> Result<Vec<TextSpan>> {
        Ok(self.extract_page_spans_and_lattice_grids(page_num)?.0)
    }

    /// Like [`extract_page_spans`](Self::extract_page_spans), but also returns
    /// the page's inferred lattice (ruling-line) grids — used by lattice-mode
    /// table detection. Kept `pub(crate)`: `LatticeGrid` is an internal
    /// detection-pipeline type, not part of this crate's public surface.
    pub(crate) fn extract_page_spans_and_lattice_grids(
        &self,
        page_num: u32,
    ) -> Result<(Vec<TextSpan>, PageRulings)> {
        let pages = self.backend.pages();
        let page_id = pages
            .get(&page_num)
            .ok_or(Error::PageOutOfRange(page_num, pages.len() as u32))?;

        if self
            .links
            .borrow()
            .as_ref()
            .is_none_or(|links| links.page != *page_id)
        {
            let turn = self.page_turn(*page_id);
            *self.links.borrow_mut() = Some(PageLinks::new(
                *page_id,
                turned_links(self.backend.link_annotations(*page_id), &turn),
                turn.shown,
            ));
        }

        let (mut spans, signals, grids) = self.read_operations(*page_id)?;
        settle_page_pitch(&mut spans);
        super::overprint::drop_overprinted_runs(&mut spans);
        let spans = join_rtl_marks(spans);

        if self.suppress_low_confidence_ocr && signals.is_ocr_layer_over_scan() {
            let text = spans
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if super::ocr_gate::is_incoherent_text(&text) {
                log::debug!(
                    "Page {}: dropping invisible OCR text layer — no readable text recognised",
                    page_num
                );
                self.ocr_text_suppressed.set(true);
                return Ok((Vec::new(), PageRulings::default()));
            }
        }

        Ok((spans, grids))
    }

    /// Extract structured text blocks from a page.
    pub fn extract_page_blocks(&mut self, page_num: u32) -> Result<Vec<TextBlock>> {
        let mut spans = self.extract_page_spans(page_num)?;

        // Filter out page numbers / running headers from top/bottom margins
        self.filter_spans_for_page(&mut spans, page_num);

        Ok(self.blocks_of(spans))
    }

    /// The text blocks of a page's `spans`, its page numbers already left out.
    pub(crate) fn blocks_of(&mut self, spans: Vec<TextSpan>) -> Vec<TextBlock> {
        // Update font statistics
        for span in own_text(&spans) {
            self.font_stats.add_text(span.font_size, &span.text);
        }
        self.font_stats.analyze();

        // Group spans into lines
        let lines = self.group_spans_into_lines(spans);

        // Detect headings
        let lines = Self::detect_headings(&self.font_stats, lines);

        // Group lines into blocks (paragraphs)
        Self::group_lines_into_blocks(lines)
    }

    /// Read a page's operations, forms interpreted in place, into text spans.
    ///
    /// Delegates text decoding to the backend, keeping layout.rs free from concrete PDF
    /// library types.
    ///
    /// Each is read once and none is kept: a drawing has hundreds of thousands. Those of the
    /// page's annotations are read for their text; what kind of page it is and its rules are told
    /// from the page's own.
    fn read_operations(
        &self,
        page_id: super::backend::PageId,
    ) -> Result<(Vec<TextSpan>, PageTextLayerSignals, PageRulings)> {
        // Font names resolve per resource scope: the same `/F1` can be a different font
        // inside a form than on the page.
        let mut fonts: HashMap<Option<super::backend::ObjectId>, HashMap<Vec<u8>, FontInfo>> =
            HashMap::new();
        // The page as it is shown: everything below is placed by the page's turn (`/Rotate`).
        let turn = self.page_turn(page_id);
        let mut lines = super::vector_graphics::LineReader::new(turn.shown, turn.ctm);
        // 페이지 오퍼레이터 통계 리셋 — 같은 페이지를 재분석해도(fallback 경로)
        // 마지막 호출의 집계가 그대로 유효하도록 진입 시점에 0으로 되돌린다.
        self.text_op_count.set(0);
        self.image_op_count.set(0);
        self.suppressed_text_runs.set(0);
        self.unreadable_fonts.borrow_mut().clear();
        self.damaged_fonts.borrow_mut().clear();
        self.unseen_text.borrow_mut().clear();
        self.omitted.borrow_mut().clear();
        let mut facts = self.page_facts.get();
        facts.omitted_page_number_chars = 0;
        self.page_facts.set(facts);
        // What the page shows: marks outside its crop box or its clipping path are never
        // seen, so they are not page content.
        let visible = turn.shown;
        let mut clip = ClipTracker::new(visible);
        // The top and bottom tenth of the page as it is shown. A geometric stand-in -- the
        // format's own signal for running heads and folios is a `/Pagination` artifact
        // (ISO 32000-1 §14.8.2.2), which tagged files alone carry.
        let in_margin = |(_, y): (f32, f32)| {
            let band = 0.1 * visible.height();
            y <= visible.lly + band || y >= visible.ury - band
        };
        // Where each image paint shows on the page, in page space.
        let mut image_rects: Vec<Bounds> = Vec::new();
        let mut image_placements = Vec::new();
        let mut bilevel_rects: Vec<Bounds> = Vec::new();
        let mut rotated_text_runs = 0u32;
        let mut clipped_text_runs = 0u32;
        let mut hidden_layer_text_chars = 0usize;
        let mut blank_text_runs = 0u32;
        let mut margin_text_chars = 0usize;
        let mut fill_op_count = 0u32;
        let mut stroke_op_count = 0u32;
        let mut painted = PaintTally::default();
        let mut undecoded_text_codes = 0u32;
        let mut suppressed_runs = 0usize;
        let mut unreadable_fonts: Vec<UnreadableFont> = Vec::new();
        let mut signals = PageTextLayerSignals::default();

        let mut spans = Vec::new();
        let mut run_gaps: Vec<RunGap> = Vec::new();
        // Text state (ISO 32000-1 §9.3) is part of the graphics state: `q`/`Q` save and
        // restore it along with the CTM, and it persists across `BT`/`ET`.
        let mut text_state = TextState::default();
        let mut text_state_stack: Vec<TextState> = Vec::new();
        let mut text_matrix = super::text_state::TextMatrix::default();
        let mut in_text_block = false;
        // Current Transformation Matrix: it starts as the page's turn (the identity for a page
        // that is not turned), so every position is a position on the page as shown.
        let mut ctm: [f32; 6] = turn.ctm;
        let mut ctm_stack: Vec<[f32; 6]> = Vec::new();

        let mut replacements = super::replacement::Replacements::new();
        let mut unseen = super::unseen::UnseenTracker::new(self.backend, page_id);
        let mut read = |op: &ContentOp, of_page: bool| {
            if of_page {
                lines.read(op);
            }
            unseen.observe(op, &ctm, &clip);
            clip.observe(op, &ctm);
            // 페이지 판별용 오퍼레이터 통계 — 아래 본 match 의 가드 조건과
            // 무관하게 항상 집계한다 (`Do` arm 은 page_area 가드가 있음).
            match &*op.operator {
                _ if !of_page => {}
                "Tj" | "TJ" | "'" | "\"" if !op.hidden => {
                    self.text_op_count.set(self.text_op_count.get() + 1)
                }
                "f" | "F" | "f*" => {
                    fill_op_count += 1;
                    painted.paint();
                }
                "B" | "B*" | "b" | "b*" => {
                    fill_op_count += 1;
                    stroke_op_count += 1;
                    painted.paint();
                }
                "S" | "s" => {
                    stroke_op_count += 1;
                    painted.paint();
                }
                "sh" => painted.paint(),
                // An image paint maps the unit square through the CTM — an XObject's `Do`
                // and an inline image (`BI ... EI`) alike. Forms are interpreted in place,
                // so a `Do` left here is never a form's.
                "Do" | "BI" => {
                    self.image_op_count.set(self.image_op_count.get() + 1);
                    if let Some(shown) = clip.visible_part(&unit_square_on_page(&ctm)) {
                        image_rects.push(shown);
                        let id = match op.operands.first() {
                            Some(PdfValue::Name(name)) => {
                                self.backend.image_xobject_id(op.scope(page_id), name)
                            }
                            _ => None,
                        };
                        if let Some(id) = id {
                            let placement = ImagePlacement {
                                x: shown.x0 - visible.llx,
                                y: shown.y0 - visible.lly,
                                width: shown.x1 - shown.x0,
                                height: shown.y1 - shown.y0,
                            };
                            image_placements.push((id, placement));
                        }
                        let bilevel = match op.operands.first() {
                            Some(PdfValue::Name(name)) => {
                                self.backend.bilevel_image_xobject(op.scope(page_id), name)
                            }
                            Some(PdfValue::Str(body)) => self.backend.bilevel_inline_image(body),
                            _ => false,
                        };
                        if bilevel {
                            bilevel_rects.push(shown);
                        }
                    }
                    painted.paint();
                }
                "q" => painted.save(),
                "Q" => painted.restore(),
                "ET" => painted.end_text(),
                _ => {}
            }
            let operand = |i: usize| op.operands.get(i).and_then(get_number_from_value);
            // The text state and the text position, read as page rendering reads them.
            text_state.params.apply(op);
            text_matrix.apply(op, &text_state.params);
            match &*op.operator {
                "q" => {
                    ctm_stack.push(ctm);
                    text_state_stack.push(text_state.clone());
                }
                "Q" => {
                    if let Some(saved) = ctm_stack.pop() {
                        ctm = saved;
                    }
                    if let Some(saved) = text_state_stack.pop() {
                        text_state = saved;
                    }
                }
                "cm" if op.operands.len() >= 6 => {
                    let cm = [
                        operand(0).unwrap_or(1.0),
                        operand(1).unwrap_or(0.0),
                        operand(2).unwrap_or(0.0),
                        operand(3).unwrap_or(1.0),
                        operand(4).unwrap_or(0.0),
                        operand(5).unwrap_or(0.0),
                    ];
                    ctm = apply_cm(&ctm, &cm);
                }
                "BMC" | "BDC" => {
                    let scope = op.scope(page_id);
                    replacements.begin(self.backend, scope, op, spans.len(), || {
                        (
                            undecoded_text_codes,
                            suppressed_runs,
                            unreadable_fonts.clone(),
                        )
                    });
                }
                "EMC" => {
                    // What the fonts did not say of these runs, their text does.
                    if let Some(before) = replacements.end(op, &mut spans) {
                        (undecoded_text_codes, suppressed_runs, unreadable_fonts) = before;
                        run_gaps.retain(|gap| gap.span + 1 < spans.len());
                    }
                }
                "BT" => in_text_block = true,
                "ET" => {
                    in_text_block = false;
                }
                "Tf" => {
                    if let Some(PdfValue::Name(font_name)) = op.operands.first() {
                        text_state.font_resource = font_name.clone();
                        let fonts = fonts
                            .entry(op.form)
                            .or_insert_with(|| self.font_names(op.scope(page_id)));
                        let info = fonts.get(font_name.as_slice());
                        text_state.font = match info {
                            Some(info) => info.name.clone(),
                            None => String::from_utf8_lossy(font_name.as_slice()).to_string(),
                        };
                        text_state.font_bold = info.is_some_and(|info| info.bold);
                        text_state.font_italic = info.is_some_and(|info| info.italic);
                        text_state.font_fixed_pitch = info.is_some_and(|info| info.fixed_pitch);
                    }
                }
                // `'` and `"` have already moved to the next line, and `"` set its spacing.
                "Tj" | "TJ" | "'" | "\"" => {
                    if !in_text_block {
                        return;
                    }

                    let items: &[PdfValue] = match &*op.operator {
                        "TJ" => match op.operands.first() {
                            Some(PdfValue::Array(arr)) => arr,
                            _ => &[],
                        },
                        "\"" => op.operands.get(2..3).unwrap_or(&[]),
                        _ => op.operands.get(..1).unwrap_or(&[]),
                    };

                    // A cell gap drawn inside one TJ is not a word space: LaTeX sets a table row
                    // as one array, the space between its cells as one large adjustment, and a
                    // run spanning the row crosses every column. The array is split there and
                    // each part placed where the array draws it — the adjustment becomes the
                    // next part's lead. Only when every string's glyph widths are known, since
                    // the next part starts where the previous one's advance ends.
                    let measured = !self
                        .backend
                        .is_vertical_font(op.scope(page_id), &text_state.font_resource)
                        && items.iter().all(|item| match item {
                            PdfValue::Str(bytes) => self
                                .backend
                                .glyph_advances(op.scope(page_id), &text_state.font_resource, bytes)
                                .is_some(),
                            _ => true,
                        });
                    let splittable = op.operator == "TJ" && measured;
                    // Character spacing wide enough to be a cell gap does the same by `Tc`: a
                    // row's cells spread across it by the spacing after each glyph, which is
                    // room between cells and not between letters. Each glyph is then a part
                    // of its own, drawn where the spacing leaves it.
                    let spread = measured
                        && matches!(&*op.operator, "Tj" | "TJ")
                        && text_state.params.size > 0.0
                        && text_state.params.char_spacing / text_state.params.size * 1000.0
                            >= TC_CELL_GAP;
                    // So does word spacing by `Tw`, added to every space (ISO 32000-1, 9.3.3):
                    // the cells of a row are then one string with a space between them. The
                    // spaces of a justified line are stretched so too, but not as far, and those
                    // between figures hardly ever.
                    let word_room = if text_state.params.size > 0.0 {
                        text_state.params.word_spacing / text_state.params.size * 1000.0
                    } else {
                        0.0
                    };
                    let space_width = (measured
                        && matches!(&*op.operator, "Tj" | "TJ")
                        && word_room >= TJ_CELL_GAP)
                        .then(|| {
                            self.backend.glyph_advances(
                                op.scope(page_id),
                                &text_state.font_resource,
                                b" ",
                            )
                        })
                        .flatten()
                        .filter(|glyphs| glyphs.len() == 1 && glyphs[0].is_word_space)
                        .map(|glyphs| glyphs[0].width);
                    let one_byte_glyphs = |bytes: &[u8]| {
                        self.backend
                            .glyph_advances(op.scope(page_id), &text_state.font_resource, bytes)
                            .is_some_and(|glyphs| glyphs.len() == bytes.len())
                    };
                    let glyph_strings;
                    let parts = if spread {
                        glyph_strings = one_glyph_strings(items, one_byte_glyphs);
                        split_before_each_string(&glyph_strings)
                    } else if let Some(width) = space_width {
                        let space = width
                            + word_room
                            + text_state.params.char_spacing / text_state.params.size * 1000.0;
                        let all = word_room >= TW_CELL_GAP;
                        glyph_strings = spaces_as_gaps(items, space, all, one_byte_glyphs);
                        split_at_cell_gaps(&glyph_strings)
                    } else if splittable {
                        split_at_cell_gaps(items)
                    } else {
                        vec![items]
                    };
                    for items in parts {
                        // The run's text, and how far it moves the text position in text
                        // space — `None` as soon as one string's glyph widths are unknown.
                        let mut text = String::new();
                        let mut text_links = Vec::new();
                        let mut spacing_proven = true;
                        let mut advance: Option<Shift> = Some(Shift::default());
                        // `advance` as it stood after the last glyph that is not a word space:
                        // where the run's ink ends. Trailing word spaces and adjustments move
                        // the text position without inking anything.
                        let mut ink_advance = Shift::default();
                        // The room after the last glyph shown, in thousandths of an em beyond the
                        // glyphs' own widths: the character spacing `Tc` that follows every glyph,
                        // plus the adjustments since. A word gap is this room, however a producer
                        // makes it — a `TJ` adjustment, or `Tc` that the adjustments inside each
                        // word take back.
                        let mut room: Option<f32> = None;
                        let char_room = if text_state.params.size > 0.0 {
                            text_state.params.char_spacing / text_state.params.size * 1000.0
                        } else {
                            0.0
                        };
                        // The room between two letters of a word in this run, which a word gap
                        // is measured from: letter-spaced type has wide room between letters,
                        // tightly tracked type little or none.
                        let letter_room = letter_room(items, char_room);
                        // Adjustments before the first string move where the run *starts*, not
                        // how long it is: a TJ that opens with a large offset draws its first
                        // glyph far to the right of the text origin (a right-aligned date, a
                        // tab stop). They depend on the font size only, never on glyph widths.
                        let mut lead = Shift::default();
                        let mut drawn = false;
                        // A vertical font writes down the page, so its adjustments move y.
                        let vertical = self
                            .backend
                            .is_vertical_font(op.scope(page_id), &text_state.font_resource);
                        // Where the first glyph's origin lies from the text position, and how wide
                        // the widest glyph is (the horizontal extent of a vertical run).
                        let mut origin = Shift::default();
                        let mut cell: f32 = 0.0;
                        let mut first_glyph = true;
                        let mut gaps: Vec<(usize, usize, Shift, Option<Shift>, Shift)> = Vec::new();
                        let mut gap_opened: Option<(usize, Shift, Option<Shift>)> = None;
                        // What the run lost is counted once the clip is known to show it.
                        let mut suppressions = Vec::new();
                        let mut undecoded_codes = 0u32;
                        for item in items {
                            match item {
                                PdfValue::Str(bytes) => {
                                    drawn = true;
                                    // Sanitized-away codes can make glyph and scalar counts coincide.
                                    let run = if self.has_links() || char_room > 0.0 {
                                        self.backend.decode_run(
                                            op.scope(page_id),
                                            &text_state.font_resource,
                                            bytes,
                                        )
                                    } else {
                                        DecodedRun {
                                            decoded: self.backend.decode_text(
                                                op.scope(page_id),
                                                &text_state.font_resource,
                                                bytes,
                                            ),
                                            glyphs: self.backend.glyph_advances(
                                                op.scope(page_id),
                                                &text_state.font_resource,
                                                bytes,
                                            ),
                                            clusters: None,
                                        }
                                    };
                                    let aligned = run.clusters.as_ref().is_some_and(|clusters| {
                                        clusters.iter().all(|cluster| {
                                            cluster.glyphs.len() == 1
                                                && run
                                                    .decoded
                                                    .text
                                                    .get(cluster.text.clone())
                                                    .is_some_and(|text| text.chars().count() == 1)
                                        })
                                    });
                                    spacing_proven &= aligned;
                                    let decoded_links = self.links_for_run(
                                        &run,
                                        advance,
                                        &text_state.params,
                                        &text_matrix,
                                        &ctm,
                                        &clip,
                                    );
                                    let DecodedRun {
                                        decoded, glyphs, ..
                                    } = run;
                                    suppressions.extend(
                                        decoded
                                            .suppressed
                                            .map(|reason| (reason, decoded.suppressed_codes)),
                                    );
                                    undecoded_codes += decoded.undecoded_codes;
                                    if let Some(room) = room.take() {
                                        maybe_insert_space_tj(&mut text, room - letter_room);
                                    }
                                    if let (Some((at, from, ink)), Some(to)) =
                                        (gap_opened.take(), advance)
                                    {
                                        if to.tx > from.tx {
                                            gaps.push((at, text.len(), from, ink, to));
                                        }
                                    }
                                    push_spaced_with_links(
                                        &mut text,
                                        &decoded.text,
                                        glyphs.as_deref(),
                                        char_room - letter_room,
                                        |g| {
                                            if g.is_word_space && text_state.params.size > 0.0 {
                                                text_state.params.word_spacing
                                                    / text_state.params.size
                                                    * 1000.0
                                            } else {
                                                0.0
                                            }
                                        },
                                        Some((&mut text_links, &decoded_links)),
                                        aligned,
                                    );
                                    room = Some(char_room);
                                    if let Some(glyphs) = &glyphs {
                                        if let (true, Some(first)) = (first_glyph, glyphs.first()) {
                                            origin = text_state.params.origin_offset(first);
                                            first_glyph = false;
                                        }
                                        for g in glyphs {
                                            cell = cell.max(
                                                g.width / 1000.0
                                                    * text_state.params.size
                                                    * text_state.params.horizontal_scale,
                                            );
                                        }
                                    }
                                    match (advance.as_mut(), &glyphs) {
                                        (Some(sum), Some(glyphs)) => {
                                            for g in glyphs {
                                                *sum += text_state.params.glyph_advance(g);
                                                if !g.is_word_space {
                                                    ink_advance = *sum;
                                                }
                                            }
                                        }
                                        _ => advance = None,
                                    }
                                }
                                // TJ adjustments: thousandths of text space, subtracted.
                                PdfValue::Integer(_) | PdfValue::Real(_) => {
                                    let n = get_number_from_value(item).unwrap_or(0.0);
                                    let shift = text_state.params.adjustment(n, vertical);
                                    if !drawn {
                                        lead += shift;
                                    } else if let (None, Some(sum)) = (gap_opened, advance) {
                                        let ink = (!text.ends_with(char::is_whitespace)
                                            || sum != ink_advance)
                                            .then_some(ink_advance);
                                        gap_opened = Some((text.len(), sum, ink));
                                    }
                                    room = Some(room.unwrap_or(0.0) - n);
                                    if let Some(sum) = advance.as_mut() {
                                        *sum += shift;
                                    }
                                }
                                _ => {}
                            }
                        }
                        // An adjustment that closes the run still leaves its gap at the end, as it
                        // always did; character spacing alone after the last glyph does not.
                        if let Some(room) = room.filter(|&r| r != char_room) {
                            maybe_insert_space_tj(&mut text, room - letter_room);
                        }

                        // The run's baseline is lifted by the text rise, as a superscript's is.
                        let rise = text_state.params.rise;
                        let start = lead + origin;
                        let (tx, ty) = text_matrix.point(start.tx, rise + start.ty);
                        let (x, y) = apply_ctm(&ctm, tx, ty);
                        let effective_size = text_state.params.size
                            * text_matrix.vertical_scale()
                            * ctm_y_scale(&ctm);
                        // The run's extent in device space, from its first glyph to where it
                        // left the text position.
                        // Spread by `Tc`, a glyph's own extent stops where it does: the spacing
                        // after it is room to the next one, not part of the glyph's run.
                        let trailing = if spread {
                            text_state.params.char_spacing * text_state.params.horizontal_scale
                        } else {
                            0.0
                        };
                        let end = advance.map(|run| {
                            let end = run + origin;
                            let end = Shift {
                                tx: end.tx - trailing,
                                ..end
                            };
                            let (ex, ey) = text_matrix.point(end.tx, rise + end.ty);
                            apply_ctm(&ctm, ex, ey)
                        });
                        // A vertical run is as wide as its widest glyph; its length is down the
                        // page, not along the line.
                        // The ink is known when nothing trails the last inked glyph, or when what
                        // trails it was measured as word space or adjustment. A run ending in a
                        // space whose glyph was not a word space (a multi-byte font's) leaves
                        // `ink_advance` at the run's end: it cannot be told from ink.
                        let ink_width = advance
                            .filter(|run| {
                                !vertical
                                    && (!text.ends_with(char::is_whitespace) || *run != ink_advance)
                            })
                            .map(|_| {
                                let end = ink_advance + origin;
                                let end = Shift {
                                    tx: end.tx - trailing,
                                    ..end
                                };
                                let (ex, ey) = text_matrix.point(end.tx, rise + end.ty);
                                let (ex, ey) = apply_ctm(&ctm, ex, ey);
                                (ex - x).hypot(ey - y)
                            });
                        let measured_width = if vertical {
                            advance.map(|_| {
                                let (ex, ey) = text_matrix.point(start.tx + cell, rise + start.ty);
                                let (ex, ey) = apply_ctm(&ctm, ex, ey);
                                (ex - x).hypot(ey - y)
                            })
                        } else {
                            end.map(|(dx, dy)| (dx - x).hypot(dy - y))
                        };

                        // A run the clip hides entirely shows nothing — the margin text of a
                        // larger page placed onto a smaller one, a form's content beyond its box.
                        // So does one of a layer the document leaves off.
                        if op.hidden || !clip.admits(&run_bounds((x, y), end, effective_size)) {
                            if op.hidden {
                                hidden_layer_text_chars +=
                                    text.chars().filter(|c| !c.is_whitespace()).count();
                            } else if !text.trim().is_empty() {
                                clipped_text_runs += 1;
                            }
                            if let Some(run) = advance {
                                text_matrix.advance(run);
                            }
                            continue;
                        }
                        undecoded_text_codes += undecoded_codes;
                        if self
                            .backend
                            .read_damaged_font(op.scope(page_id), &text_state.font_resource)
                        {
                            let name = font_identity(&text_state);
                            let mut damaged = self.damaged_fonts.borrow_mut();
                            if !damaged.contains(&name) {
                                damaged.push(name);
                            }
                        }
                        for (reason, codes) in suppressions {
                            note_suppression(
                                reason,
                                codes,
                                &text_state,
                                &mut suppressed_runs,
                                &mut unreadable_fonts,
                            );
                        }

                        let blank = text.trim().is_empty();
                        // A run without text still has a place in what a text stands for.
                        if !blank || replacements.is_open() {
                            if !blank && !reads_left_to_right(&text_matrix.tm, &ctm) {
                                rotated_text_runs += 1;
                            }
                            if !matches!(text_state.params.render_mode, 3 | 7) && in_margin((x, y))
                            {
                                margin_text_chars +=
                                    text.chars().filter(|c| !c.is_whitespace()).count();
                            }
                            painted.text(&text, text_state.params.render_mode);
                            if !blank {
                                unseen.text(
                                    op,
                                    &text_state.font_resource,
                                    super::unseen::Run {
                                        text: &text,
                                        start: (x, y),
                                        end,
                                        ink_end: advance.map(|_| {
                                            let ink = ink_advance + origin;
                                            let (ix, iy) = text_matrix.point(ink.tx, rise + ink.ty);
                                            apply_ctm(&ctm, ix, iy).0
                                        }),
                                        size: effective_size,
                                        render_mode: text_state.params.render_mode,
                                        upright: !vertical
                                            && reads_left_to_right(&text_matrix.tm, &ctm),
                                    },
                                );
                            }
                            let mut span =
                                TextSpan::new(text, x, y, effective_size, text_state.font.clone());
                            span.is_annotation = !of_page;
                            span.links = text_links;
                            // Spread by `Tc` the glyphs are parts of their own: the room between
                            // them is between spans now, not between letters.
                            span.letter_spacing = if spacing_proven && !spread {
                                letter_room
                            } else {
                                0.0
                            };
                            // A vertical font writes down the page by design and is read as it
                            // always was; any other run not read left to right carries its
                            // direction, to be joined along it.
                            if !vertical && !reads_left_to_right(&text_matrix.tm, &ctm) {
                                span.direction = baseline_direction(&text_matrix.tm, &ctm);
                            }
                            span.is_bold |= text_state.font_bold;
                            span.is_italic |= text_state.font_italic;
                            // An invisible text layer's font is a stand-in, not the page's type:
                            // OCR engines set theirs fixed-pitch (Tesseract's GlyphLessFont).
                            span.is_monospace =
                                text_state.font_fixed_pitch && text_state.params.render_mode != 3;
                            if let Some(width) = measured_width {
                                span.width = width;
                                span.width_measured = true;
                                span.ink_width = ink_width.map(|ink| ink.min(width));
                            }
                            if !vertical
                                && advance.is_some()
                                && reads_left_to_right(&text_matrix.tm, &ctm)
                            {
                                let place = |at: Shift| {
                                    let at = at + origin;
                                    let (tx, ty) = text_matrix.point(at.tx, rise + at.ty);
                                    apply_ctm(&ctm, tx, ty)
                                };
                                for (before_len, after_from, from, ink, to) in gaps {
                                    run_gaps.push(RunGap {
                                        span: spans.len(),
                                        before_len,
                                        after_from,
                                        blank_start: place(from).0,
                                        ink_end: ink.map(|ink| place(ink).0),
                                        after_origin: place(to),
                                    });
                                }
                            }
                            spans.push(span);
                        } else if text.chars().any(char::is_whitespace) {
                            blank_text_runs += 1;
                            let direction =
                                if vertical || reads_left_to_right(&text_matrix.tm, &ctm) {
                                    TextSpan::LEFT_TO_RIGHT
                                } else {
                                    baseline_direction(&text_matrix.tm, &ctm)
                                };
                            attach_word_space(
                                &mut spans,
                                (x, y),
                                effective_size,
                                measured_width,
                                direction,
                            );
                        }

                        if let Some(run) = advance {
                            text_matrix.advance(run);
                        }
                    }
                }
                _ => {}
            }
        };
        let counts = super::form_xobject::each_shown_operation(
            self.backend,
            page_id,
            &mut |op, of_page| read(&op, of_page),
        )?;
        self.undecodable_content_streams
            .set(counts.undecodable_streams + counts.too_deep_forms);
        self.form_op_count.set(counts.forms_painted);

        let ruling_lines = lines.finish();
        let lattice_grids =
            super::lattice::infer_grids(&ruling_lines, &super::lattice::LatticeConfig::default());
        let ruled_strips = super::lattice::infer_strips(&ruling_lines);
        let rule_stacks = super::ruled_rows::rule_stacks(&ruling_lines);
        log::debug!(
            "page has {} painted vector line segments; {} lattice grid(s) inferred",
            ruling_lines.len(),
            lattice_grids.len()
        );

        let (total_chars, invisible_chars) = painted.finish();
        if total_chars > 0 {
            signals.invisible_char_ratio = invisible_chars as f32 / total_chars as f32;
        }
        self.suppressed_text_runs.set(suppressed_runs);
        *self.unreadable_fonts.borrow_mut() = unreadable_fonts;

        let page = Bounds::from_page_box(visible);
        let page_area = page.area();
        let visible_area =
            f64::from((page.x1 - page.x0).max(0.0)) * f64::from((page.y1 - page.y0).max(0.0));
        let clipped = image_rects;
        if page_area > 0.0 {
            signals.has_page_covering_image = clipped
                .iter()
                .any(|r| r.area() / page_area >= PageTextLayerSignals::PAGE_COVERAGE);
        }
        *self.image_placements.borrow_mut() = image_placements;
        *self.unseen_text.borrow_mut() = unseen.finish(signals.has_page_covering_image);
        let coverage = |rects: &[Bounds]| {
            if visible_area > 0.0 {
                (union_area(rects) / visible_area).clamp(0.0, 1.0) as f32
            } else {
                0.0
            }
        };
        let mut facts = self.page_facts.get();
        facts.image_coverage = coverage(&clipped);
        facts.bilevel_image_coverage = coverage(&bilevel_rects).min(facts.image_coverage);
        facts.rotated_text_runs = rotated_text_runs;
        facts.invisible_text_chars = invisible_chars as u32;
        facts.painted_text_chars = (total_chars - invisible_chars) as u32;
        facts.margin_text_chars = margin_text_chars as u32;
        facts.clipped_text_runs = clipped_text_runs;
        facts.hidden_layer_text_chars = u32::try_from(hidden_layer_text_chars).unwrap_or(u32::MAX);
        facts.blank_text_runs = blank_text_runs;
        facts.fill_op_count = fill_op_count;
        facts.stroke_op_count = stroke_op_count;
        facts.undecoded_text_codes = undecoded_text_codes;
        facts.ruled_grids = lattice_grids.len() as u32;
        facts.ruled_tables = 0;
        self.page_facts.set(facts);

        let mut spans = split_runs_at_filled_gaps(spans, run_gaps);
        // Left by a marked-content sequence that has a text and no end.
        spans.retain(|span| !span.text.trim().is_empty());
        if self.clear_page_links() {
            for span in &mut spans {
                span.links.clear();
            }
        }
        mark_annotated_strike_outs(&mut spans, &self.backend.struck_out_areas(page_id));
        mark_struck_runs(&mut spans, &ruling_lines);
        for span in &mut spans {
            for link in &mut span.links {
                link.value.bold = span.is_bold;
                link.value.italic = span.is_italic;
                link.value.strikethrough = span.is_struck;
            }
        }
        Ok((
            join_rotated_runs(spans),
            signals,
            PageRulings {
                grids: lattice_grids,
                strips: ruled_strips,
                rule_stacks,
            },
        ))
    }

    /// Group spans into lines based on Y position, using XY-Cut for layout segmentation.
    ///
    /// Uses the recursive XY-Cut algorithm to detect multi-column layouts and
    /// other complex structures. Each segmented region is processed independently
    /// as a single-column block.
    fn group_spans_into_lines(&self, spans: Vec<TextSpan>) -> Vec<TextLine> {
        self.group_spans_with(spans, &[])
    }

    fn group_spans_with(
        &self,
        spans: Vec<TextSpan>,
        table_rows: &[super::xycut::Block],
    ) -> Vec<TextLine> {
        if spans.is_empty() {
            return vec![];
        }

        // Convert spans to XY-cut blocks
        let mut blocks = xycut_blocks(&spans);
        blocks.extend_from_slice(table_rows);
        let pieces = pieces(&spans);
        blocks.extend(contents_rows(&pieces));
        blocks.extend(figure_rows(&pieces));
        let config = xycut_config(&spans);
        let mut segmentation = super::xycut::xycut_partition(&blocks, &config);
        for group in &mut segmentation.groups {
            group.retain(|&i| i < spans.len());
        }
        segmentation.groups.retain(|group| !group.is_empty());

        log::debug!(
            "XY-Cut segmented {} spans into {} groups, {} ambiguous ({:?})",
            spans.len(),
            segmentation.groups.len(),
            segmentation.ambiguous_regions,
            config,
        );

        let mut facts = self.page_facts.get();
        facts.reading_regions = segmentation.groups.len() as u32;
        facts.column_count = segmentation.column_count(&blocks) as u32;
        facts.ambiguous_layout_regions = segmentation.ambiguous_regions as u32;
        self.page_facts.set(facts);

        if segmentation.groups.len() <= 1 {
            // Single column — use simple grouping
            return self.group_spans_into_lines_single_column(spans);
        }

        // Multi-column: process each group independently. The groups hold the indices of
        // the blocks built from `spans`, one block per span, so each span lands in exactly
        // one group.
        let mut slots: Vec<Option<TextSpan>> = spans.into_iter().map(Some).collect();
        let mut all_lines = Vec::new();
        for group in &segmentation.groups {
            let group_spans: Vec<TextSpan> =
                group.iter().filter_map(|&i| slots[i].take()).collect();
            let lines = self.group_spans_into_lines_single_column(group_spans);
            all_lines.extend(lines);
        }
        // A script can be a region of its own: lines set across a gutter are cut off one band
        // at a time, and a superscript raised into the gap above its line has a baseline of its
        // own, so it is a band between its line and the one above. Its owner is then its
        // neighbour in reading order across that boundary -- the same test as within a region.
        attach_script_lines(all_lines)
    }

    /// Simple Y-based line grouping for single-column layout.
    fn group_spans_into_lines_single_column(&self, spans: Vec<TextSpan>) -> Vec<TextLine> {
        if spans.is_empty() {
            return vec![];
        }

        let mut spans = coalesce_runs(spans);

        // Widths are needed downstream by `should_insert_space_between` and by table
        // detection, but they must be assigned *after* merging: `merge_fragmented_spans`
        // uses `width == 0.0` as its "unmeasured fragment" signal. The estimate is also
        // only ever used as a plausible bounding box — it is not an advance width.
        for span in &mut spans {
            if span.width <= 0.0 {
                span.width = estimate_text_width(&span.text, span.font_size);
            }
        }

        let mut lines: Vec<TextLine> = Vec::new();
        let mut current_line_spans: Vec<TextSpan> = Vec::new();
        let mut current_y: Option<f32> = None;
        // Font size of the span that opened the current line. Used together with
        // the incoming span's size so a large-font line can't pull a small-font
        // neighbour onto its baseline (a 20pt title's 30% tolerance would
        // otherwise swallow a 10pt line sitting a few points above it and the
        // two would average into a mid-size pseudo-heading).
        let mut current_line_font_size: f32 = 0.0;

        // Rotated lines (see `join_rotated_runs`) share no baseline with the text read left to
        // right around them: they make lines only with one another -- a row of labels turned the
        // same way, starting at one height, reads left to right as one line.
        let mut rotated_line: Vec<TextSpan> = Vec::new();
        for span in spans {
            if span.is_rotated() {
                let continues = rotated_line.last().is_some_and(|last: &TextSpan| {
                    last.direction == span.direction
                        && (last.y - span.y).abs() <= last.font_size.min(span.font_size) * 0.3
                });
                if !continues && !rotated_line.is_empty() {
                    lines.push(TextLine::from_spans(std::mem::take(&mut rotated_line)));
                }
                rotated_line.push(span);
                continue;
            }
            // The text read left to right has moved past the rotated line's height: it is done,
            // and stands in the reading order where it began.
            if rotated_line.last().is_some_and(|last: &TextSpan| {
                (last.y - span.y).abs() > last.font_size.min(span.font_size) * 0.3
            }) {
                lines.push(TextLine::from_spans(std::mem::take(&mut rotated_line)));
            }
            // Allow 30% of font size variance, measured on the *smaller* of the
            // two sizes so tolerance scales with the line, not with whichever
            // span happens to arrive next.
            let y_tolerance = span.font_size.min(current_line_font_size) * 0.3;

            if let Some(y) = current_y {
                if (span.y - y).abs() <= y_tolerance {
                    // Same line
                    current_line_spans.push(span);
                } else {
                    // New line
                    if !current_line_spans.is_empty() {
                        lines.push(TextLine::from_spans(std::mem::take(
                            &mut current_line_spans,
                        )));
                    }
                    current_line_font_size = span.font_size;
                    current_y = Some(span.y);
                    current_line_spans.push(span);
                }
            } else {
                current_line_font_size = span.font_size;
                current_y = Some(span.y);
                current_line_spans.push(span);
            }
        }

        // Don't forget the last line
        if !current_line_spans.is_empty() {
            lines.push(TextLine::from_spans(current_line_spans));
        }
        if !rotated_line.is_empty() {
            lines.push(TextLine::from_spans(rotated_line));
        }

        attach_script_lines(lines)
    }

    /// Detect headings based on font size hierarchy.
    /// Takes the font statistics explicitly rather than reading `self`: everything this
    /// decision depends on is in there, and a heading rule that can be exercised without a
    /// backend is a heading rule that can be tested.
    fn detect_headings(font_stats: &FontStatistics, lines: Vec<TextLine>) -> Vec<TextLine> {
        Self::detect_headings_around(font_stats, lines, &[])
    }

    /// [`Self::detect_headings`] for text `tables` were taken out of: the lines above and below
    /// one are not taken for neighbours.
    fn detect_headings_around(
        font_stats: &FontStatistics,
        mut lines: Vec<TextLine>,
        tables: &[TakenTable],
    ) -> Vec<TextLine> {
        // Snapshot each line's font size so neighbour lookups aren't polluted
        // by mutations inside the loop.
        let sizes: Vec<f32> = lines.iter().map(|l| l.font_size).collect();
        // Whether each line is mostly bold.
        let has_bold: Vec<bool> = lines.iter().map(TextLine::is_bold).collect();
        // Each line's text and baseline, for telling a wrapped title from a run of siblings.
        let texts: Vec<String> = lines.iter().map(|l| l.text().trim().to_string()).collect();
        let ys: Vec<f32> = lines.iter().map(|l| l.y).collect();
        let places: Vec<LinePlace> = lines.iter().map(LinePlace::of).collect();
        let settings: Vec<LineSetting> = lines
            .iter()
            .map(|l| LineSetting {
                size: l.font_size,
                bold: l.is_bold(),
                left: l.x,
                right: l.ink_right(),
            })
            .collect();
        let lists_contents = texts.iter().any(|t| names_a_contents_page(t));
        let body_size = font_stats.body_size;
        // Whether a table stands right under each line, before any other line under it.
        let over_table: Vec<bool> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let next = (i + 1..ys.len()).find(|&j| ys[j] < line.y);
                tables
                    .iter()
                    .any(|t| t.stands_under(line, next.map(|j| ys[j])))
            })
            .collect();
        // Whether two lines are the titles of one section and the next with a table between them.
        let next_section_after_a_table = |upper: usize, lower: usize| {
            is_the_next_section(&texts[upper], &texts[lower])
                && tables
                    .iter()
                    .any(|t| t.parts(&places[upper], &places[lower]))
        };
        // Whether each line is one of a run of preformatted lines: a keyword in bold on a line of
        // its own ("end", "return") titles nothing.
        let code: Vec<bool> = lines.iter().map(is_monospaced_line).collect();
        let in_a_listing: Vec<bool> = (0..lines.len())
            .map(|i| {
                let next_to = |j: usize| {
                    let apart = (ys[i] - ys[j]).abs();
                    code[j]
                        && (sizes[i] - sizes[j]).abs() < 0.5
                        && apart > 0.0
                        && apart <= sizes[i] * LISTING_PITCH_EM
                };
                code[i] && (i > 0 && next_to(i - 1) || i + 1 < ys.len() && next_to(i + 1))
            })
            .collect();
        // Whether each line, once reached, was made a heading: a bold line under a larger heading
        // is a heading's heading-chain, not a bold neighbour.
        let mut titled = vec![false; lines.len()];
        // Whether it was made one by its number alone (see `is_plain_part_title`).
        let mut plain_part = vec![false; lines.len()];

        for (i, line) in lines.iter_mut().enumerate() {
            let visible_chars = count_visible_chars(&line.text());
            if visible_chars < 3 && !is_short_cjk_word(&line.text()) {
                continue;
            }
            // A heading is read left to right: a line turned on the page -- an identifier
            // stamped up the margin, a chart's axis title -- is no title, whatever its size.
            if line.is_rotated() {
                continue;
            }
            // What is filled in or stamped on a page titles nothing on it, however large.
            if only_annotations(&line.spans) || in_a_listing[i] {
                continue;
            }

            // List / bullet marker exclusion — never promote a line that
            // begins with a common bullet/list glyph. These are inline
            // enumerations inside body content, regardless of font size.
            let trimmed = line.text();
            let trimmed = trimmed.trim_start();
            if opens_a_list_item(trimmed) {
                continue;
            }

            // Uppercase stands in for bold: a run of capitals is how many PDFs mark a heading
            // whose font carries no bold variant.
            let size_level =
                font_stats.get_heading_level(line.font_size, line.is_bold() || line.is_uppercase());

            // Style-based fallback: a short, bold, ALL-CAPS line at body size is a
            // section header ("EDUCATION", "EXPERIENCE") even though its font size
            // never reaches the size thresholds. Mixed-case bold lines (job titles,
            // names-in-bold) are deliberately excluded by the uppercase test so they
            // stay body text. These get a fixed level rather than a size tier.
            let runs_in = is_bold_run_in_title(line, trimmed, body_size)
                && (i == 0
                    || !has_bold[i - 1]
                    // A table stands between them, or did before it was taken out.
                    || tables.iter().any(|t| t.parts(&places[i - 1], &places[i]))
                    // The line above is a bold title set larger (a chapter title over its first
                    // section title): the one is not a sibling of the other.
                    || (titled[i - 1] && sizes[i - 1] >= line.font_size + TITLE_STEP))
                && if over_table[i] {
                    !opens_a_caption(trimmed) && is_one_run(line)
                } else {
                    lines_follow_as_body(&texts, &sizes, &has_bold, i, body_size)
                };
            let (mut level, mut sign) = if size_level > 0 {
                (size_level, HeadingSign::Size)
            } else if line.is_bold() && line.is_uppercase() && visible_chars <= 40 {
                (2, HeadingSign::Style)
            } else if line.is_all_bold()
                && line.font_size >= body_size - 0.5
                && names_a_contents_page(trimmed)
            {
                // The title of a contents page. Its entries are set in the same bold, so the
                // bold-neighbour rules below would read it as one of them; the words say what it is.
                (2, HeadingSign::Style)
            } else if let Some(depth) =
                (line.is_all_bold() && line.font_size >= body_size - 0.5 && visible_chars <= 100)
                    .then(|| section_number_depth(trimmed))
                    .flatten()
                    // On a contents page, a section's number and title with its page number is the
                    // entry of the section.
                    .filter(|_| !(lists_contents && ends_in_a_page_number(trimmed)))
            {
                // A numbered section title in the body face's bold ("5. The dynamics",
                // "3.1. Status of operations") carries no size signal at all; the section
                // number on a line that is bold throughout does the work. The number's
                // depth gives the level, below a size-tier title.
                ((depth + 1).min(4) as u8, HeadingSign::Number)
            } else if line.font_size >= body_size + TITLE_STEP
                && (runs_in
                    || is_bold_title(line, trimmed, body_size)
                        // The last line of a page has to read as a title.
                        && (i + 1 < texts.len()
                            || lines_follow_as_body(&texts, &sizes, &has_bold, i, body_size)))
            {
                // Bold and a step above the body: LaTeX sets the titles of its lower sections one
                // size up, 12pt over 11pt.
                (2, HeadingSign::Step)
            } else if runs_in {
                // A short line in the body face's bold, standing between plain lines and
                // followed by plain body text, titles what follows ("Procedure:",
                // "Steps for Using the Microscope"). A bold line next to lines mostly in bold
                // (a list of names, a bold paragraph, a contents page's bold entries) or one
                // ending a sentence does not.
                (3, HeadingSign::RunIn)
            } else if !lists_contents
                && line.font_size >= body_size - 0.5
                && names_a_chapter(trimmed)
                && (line.is_all_bold()
                    || texts
                        .get(i + 1)
                        .is_some_and(|below| ys[i + 1] < line.y && names_an_article(below)))
            {
                // The number says what it is; bold, or the first article right under it, that it
                // is no mention of the chapter in a sentence.
                (3, HeadingSign::RunIn)
            } else if !has_bold[i]
                // On a contents page it is a part's name over the entries of its sections.
                && !lists_contents
                && !texts.get(i + 1).is_some_and(|t| {
                    // A line of running text may end in a number too.
                    ends_in_a_page_number(t)
                        && settings[i + 1].right - settings[i + 1].left < body_size * RUNNING_LINE_EM
                })
                && is_plain_title(
                line,
                trimmed,
                (
                    i.checked_sub(1)
                        .filter(|&j| !(titled[j] && next_section_after_a_table(j, i)))
                        .and_then(|j| settings.get(j)),
                    set_below(&settings, i, body_size).as_ref(),
                ),
                (0..i).rev().find(|&j| !titled[j]).map(|j| &settings[j]),
                if over_table[i] && section_path(trimmed).is_some() {
                    Under::Table
                } else if texts.get(i + 1).is_some_and(|below| {
                    ys[i + 1] < line.y
                        && section_path(trimmed).is_some()
                        && (opens_its_first_part(trimmed, below)
                            || detect_list_marker(below)
                                .is_some_and(|m| m.ordered_number == Some(1)))
                }) {
                    Under::Numbers
                } else {
                    Under::Text
                },
                // The title right above may be that of the section this one opens.
                i > 0 && titled[i - 1] && opens_its_first_part(&texts[i - 1], trimmed),
                body_size,
            ) || (!lists_contents
                && is_clause_title(trimmed, line, body_size)
                && match i + 1 {
                    // The line after it in the list is higher on the page: the next column.
                    j if j < ys.len() && ys[j] <= line.y => {
                        clause_text_follows(line, &settings[j], &texts[j], body_size)
                    }
                    // At the foot of a page or a column, what it stands over is not in reach.
                    _ => {
                        i == 0
                            || titled[i - 1]
                            || clause_may_start_after(&texts[i - 1], &settings[i - 1], &settings)
                    }
                })
            {
                (3, HeadingSign::RunIn)
            } else if !has_bold[i]
                && !lists_contents
                && is_plain_part_title(
                    line,
                    trimmed,
                    visible_chars,
                    settings
                        .get(i + 1)
                        .filter(|_| ys[i + 1] < line.y)
                        .map(|below| (below, texts[i + 1].as_str())),
                    // The heading right above, or the last one where that was such a title too.
                    (0..i)
                        .rev()
                        .find(|&j| titled[j])
                        .filter(|&j| j + 1 == i || plain_part[j])
                        .map(|j| texts[j].as_str()),
                    body_size,
                )
            {
                plain_part[i] = true;
                (3, HeadingSign::RunIn)
            } else {
                continue;
            };

            // Neighbour-context suppression — if EITHER adjacent line shares this line's font
            // size (±0.5pt), the line is probably one of a run of siblings: a table column, a
            // list, a paragraph whose body font drifts by a point or two between cells. A
            // heading normally sits alone within its size cohort. The `body_size + 6.0` escape
            // keeps genuinely large headings that happen to be adjacent to another. Only
            // applies to size-based headings: a style-based header shares the body size with
            // its neighbours by definition, so the check would always suppress it.
            // Two kinds of same-size neighbour are not siblings: a section number set as a line
            // of its own beside or above its title ("3." | "RECOLLECTION OF …"), and the other
            // half of a title wrapped over two lines ("… balance of wood pellets and" |
            // "structure in Japan").
            if matches!(sign, HeadingSign::Size | HeadingSign::Step) {
                let same = |a: f32, b: f32| (a - b).abs() < 0.5;
                // A neighbour in the list is not a sibling across a table taken out of the text
                // between them: the titles above and below it are next to each other only in
                // the list. Only a ruled one -- a table guessed from aligned text (a page of
                // displayed equations) is not evidence enough to part lines of one size.
                let sibling = |at: usize, j: usize| {
                    let (upper, lower) = (at.min(j), at.max(j));
                    same(sizes[j], line.font_size)
                        && !tables
                            .iter()
                            .any(|t| t.ruled && t.parts(&places[at], &places[j]))
                        && !next_section_after_a_table(upper, lower)
                        && !is_bare_section_number(&texts[j])
                        && !wraps_into(
                            &texts[upper],
                            ys[upper],
                            &texts[lower],
                            ys[lower],
                            line.font_size,
                        )
                };
                // A section's title and that of its first part right under it ("2. Methods" |
                // "2.1 Materials") are not siblings either: together they stand as one title does.
                let opens = |upper: usize| {
                    upper + 1 < sizes.len()
                        && ys[upper + 1] < ys[upper]
                        && same(sizes[upper], sizes[upper + 1])
                        && opens_its_first_part(&texts[upper], &texts[upper + 1])
                };
                let first = (0..i).rev().take_while(|&j| opens(j)).last().unwrap_or(i);
                let last = (i..sizes.len()).find(|&j| !opens(j)).unwrap_or(i);
                let matches_prev = first > 0 && sibling(first, first - 1);
                let matches_next = last + 1 < sizes.len() && sibling(last, last + 1);
                if (matches_prev || matches_next) && line.font_size < body_size + 6.0 {
                    if sign == HeadingSign::Size || !runs_in {
                        continue;
                    }
                    // Its size is that of the text beside it; it may still title what follows.
                    (level, sign) = (3, HeadingSign::RunIn);
                }
            }

            line.is_heading = true;
            line.heading_level = level;
            line.heading_mark = Some(HeadingMark {
                size: line.font_size,
                sign,
                number: section_number_depth(trimmed)
                    .or_else(|| clause_depth(trimmed))
                    .unwrap_or(0) as u8,
            });
            titled[i] = true;
        }

        join_wrapped_capitals(&mut lines);

        // A chapter or section number set on a line of its own above its title ("4" over
        // "Basis Fields", as book classes lay out a chapter opening) is part of that title —
        // too short to be a heading by itself, so it joins the one below it. It must be set
        // at least as large as the title: a page number above a heading is smaller. A chapter
        // label ("CHAPTER 1.") carries its word, so it need only be body-sized.
        for i in 0..lines.len().saturating_sub(1) {
            let (head, rest) = lines.split_at_mut(i + 1);
            let (number, title) = (&mut head[i], &rest[0]);
            let text = number.text();
            // How the line must be set against the title depends on what it is: a bare number
            // is as large as the title (a page number is smaller) and close above it; a chapter
            // label has its word to vouch for it, so it need only be body-sized, and it is set
            // further from the title.
            let (qualifies, reach) = if is_bare_section_number(&text) {
                (number.font_size >= title.font_size - 0.5, 2.5)
            } else if is_chapter_label(&text) {
                (number.font_size >= body_size - 0.5, CHAPTER_LABEL_REACH)
            } else {
                (false, 0.0)
            };
            if !number.is_heading
                && !only_annotations(&number.spans)
                && title.is_heading
                && qualifies
                && (sits_over_within(number, title, reach) || number_sits_beside(number, title))
            {
                let own = font_stats.get_heading_level(number.font_size, number.is_bold());
                number.is_heading = true;
                number.heading_level = match own {
                    0 => title.heading_level,
                    own => own.min(title.heading_level),
                };
                let size = title.heading_mark.map_or(0.0, |m| m.size);
                number.heading_mark = if own > 0 && number.font_size > size {
                    Some(HeadingMark {
                        size: number.font_size,
                        sign: HeadingSign::Size,
                        number: 1,
                    })
                } else {
                    title.heading_mark
                };
            }
        }
        lines
    }

    /// Group lines into blocks (paragraphs) based on spacing.
    fn group_lines_into_blocks(lines: Vec<TextLine>) -> Vec<TextBlock> {
        Self::group_lines_into_blocks_around(lines, &[])
    }

    /// [`Self::group_lines_into_blocks`] for text `tables` were taken out of. The lines above
    /// and below one are next to each other only in the list, and the table goes between them in
    /// the output, so no paragraph runs across it, however far apart the lines are.
    fn group_lines_into_blocks_around(
        lines: Vec<TextLine>,
        tables: &[TakenTable],
    ) -> Vec<TextBlock> {
        if lines.is_empty() {
            return vec![];
        }

        let mut blocks: Vec<TextBlock> = Vec::new();
        let mut current_block_lines: Vec<TextLine> = Vec::new();

        // Calculate average line spacing
        let avg_spacing = Self::calculate_avg_line_spacing(&lines);
        // The distance from each line to the one before it (0 for the first).
        let spacings: Vec<f32> = std::iter::once(0.0)
            .chain(lines.windows(2).map(|w| (w[0].y - w[1].y).abs()))
            .collect();
        let sizes: Vec<f32> = lines.iter().map(|l| l.font_size).collect();
        // Where the region's lines end at most: a line whose ink reaches it was broken there by
        // the typesetter, not by its author.
        let rights: Vec<f32> = lines.iter().map(TextLine::ink_right).collect();
        let column_right = rights.iter().copied().fold(f32::MIN, f32::max);
        // Where no two lines end there, the page is one of one-line paragraphs, and what shows the
        // measure is a table set to it.
        let at_it = |&(r, size): &(&f32, &f32)| column_right - r <= size * 0.5;
        let measure_right = if rights.iter().zip(&sizes).filter(at_it).count() < 2 {
            tables.iter().map(|t| t.right).fold(column_right, f32::max)
        } else {
            column_right
        };
        let entry_ends: Vec<Option<EntryEnd>> = lines.iter().map(entry_end).collect();
        // The parts of a contents page often have no leader where their sections have one: each
        // stands alone between lines that are entries too.
        let mixed: Vec<Option<EntryEnd>> = lines
            .iter()
            .zip(&entry_ends)
            .map(|(line, end)| end.or_else(|| leader_entry_end(line)))
            .collect();
        let entries: Vec<bool> = contents_entries(&entry_ends)
            .into_iter()
            .zip(contents_entries(&mixed))
            .map(|(alone, among_leaders)| alone || among_leaders)
            .collect();

        let alone = one_line_paragraphs(&lines);
        let indented: Vec<bool> = (0..lines.len())
            .map(|i| opens_an_indented_paragraph(&lines, i, column_right))
            .collect();

        for (i, line) in lines.into_iter().enumerate() {
            if i == 0 {
                current_block_lines.push(line);
                continue;
            }

            let prev_line = current_block_lines.last().unwrap();

            // Check if this should start a new block
            let local_pitch = local_line_pitch(&spacings, &sizes, i);
            let prev_wraps = column_right - prev_line.ink_right() < prev_line.font_size * FLUSH_EM;
            // A rotated line is a block of its own: it continues no paragraph read left to
            // right, and none continues it.
            let parted = tables
                .iter()
                .any(|t| t.parts(&LinePlace::of(prev_line), &LinePlace::of(&line)));
            let full = ends_at_its_columns_edge(&rights, &sizes, i - 1);
            // A line of text as long as its column goes on below, at the pitch such lines have.
            let runs_on = (prev_wraps || full)
                && prev_line.ink_right() - prev_line.x >= prev_line.font_size * RUNNING_LINE_EM
                && at_the_pitch_of_its_size(&spacings, &sizes, i);
            let should_break = parted
                || (alone[i - 1] && alone[i])
                || indented[i]
                || leaves_a_hanging_item(&current_block_lines, &line)
                || is_the_next_label(prev_line, &line, measure_right)
                || ends_a_paragraph(prev_line, &line, measure_right, full)
                || entries[i - 1]
                || (prev_line.is_heading && entry_end(prev_line).is_some())
                || is_a_larger_line_over_text(&current_block_lines, &line, column_right)
                || (!full
                    && !prev_line.is_heading
                    && !line.is_heading
                    && !ends_at_the_regions_edge(&rights, &sizes, i - 1)
                    && is_set_off_with_room_left(prev_line, &line, column_right))
                || prev_line.is_rotated()
                || line.is_rotated()
                || Self::should_break_block(
                    prev_line,
                    &line,
                    avg_spacing,
                    local_pitch,
                    prev_wraps,
                    runs_on,
                    // Below a full line, a line set further in hangs from it and opens nothing.
                    current_block_lines.len() == 1
                        && (i < 2 || column_right - rights[i - 2] >= sizes[i - 2] * FLUSH_EM),
                );

            if should_break {
                // Create block from current lines
                if !current_block_lines.is_empty() {
                    Self::push_block(
                        &mut blocks,
                        std::mem::take(&mut current_block_lines),
                        avg_spacing,
                    );
                }
            }

            current_block_lines.push(line);
        }

        // Don't forget the last block
        if !current_block_lines.is_empty() {
            Self::push_block(&mut blocks, current_block_lines, avg_spacing);
        }

        blocks
    }

    /// Finish `lines` as a block and append it — or, when it is a lone number that
    /// nothing continued, append it to the block before.
    ///
    /// A line starting `N.` opens a new block so that each list item is its own
    /// block. A marker alone on its line (`01.` with the item text on the lines
    /// below) is still an item when the lines after it join its block. When none
    /// do, the "marker" is the end of the previous block's text — the second half
    /// of a page range wrapped onto its own line (`432: 298-` / `306.`) — and as a
    /// list item it would be stripped to nothing and dropped.
    fn push_block(blocks: &mut Vec<TextBlock>, lines: Vec<TextLine>, avg_spacing: f32) {
        if let [line] = lines.as_slice() {
            let text = line.text();
            let is_bare_number = detect_list_marker(&text)
                .is_some_and(|m| m.ordered_number.is_some() && m.prefix_len >= text.len());
            if is_bare_number {
                if let Some(prev) = blocks.last_mut() {
                    let close = prev
                        .lines
                        .last()
                        .is_some_and(|p| (p.y - line.y).abs() <= avg_spacing * 1.5);
                    if close && prev.block_type != BlockType::Heading {
                        prev.lines.extend(lines);
                        return;
                    }
                }
            }
        }
        blocks.push(Self::finish_block(lines));
    }

    /// Classify a finished run of lines into a [`TextBlock`], deriving the
    /// heading level or list-item marker each type carries.
    ///
    /// Heading takes precedence over list-marker detection: `detect_headings`
    /// already declines to promote a bullet/enclosed-enumeration line (see
    /// `opens_a_list_item`), so a line that still reaches here `is_heading`
    /// is never itself an unordered marker — but an ordered numeral prefix
    /// (`"1. "`) isn't excluded there, since a numbered *heading*
    /// ("1. Introduction") is common and must stay a heading when the
    /// font-size heuristic already caught it.
    fn finish_block(lines: Vec<TextLine>) -> TextBlock {
        // A line of bold capitals that is a block of its own titles what follows, however long
        // it runs. (Within running text `detect_headings` caps such a line at 40 characters: a
        // bold capital sentence inside a paragraph is emphasis. Set off on its own, it is not.)
        if let [line] = lines.as_slice() {
            let visible = line
                .text()
                .chars()
                .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
                .count();
            if !line.is_heading
                && !only_annotations(&line.spans)
                && line.is_all_bold()
                && line.is_uppercase()
                && (3..=100).contains(&visible)
                && !opens_a_list_item(line.text().trim_start())
            {
                let mut block = TextBlock::new(lines, BlockType::Heading);
                block.heading_level = 2;
                return block;
            }
        }
        if lines.iter().any(|l| l.is_heading) {
            let heading_level = lines
                .iter()
                .filter(|l| l.is_heading)
                .map(|l| l.heading_level)
                .min()
                .unwrap_or(0);
            let mut block = TextBlock::new(lines, BlockType::Heading);
            block.heading_level = heading_level;
            return block;
        }

        let first = lines.first().map(TextLine::text).unwrap_or_default();
        // A reference mark opens a note, not an item: it starts a block of its own, and stays in
        // its text.
        let marker = detect_list_marker(&first).filter(|_| !first.trim_start().starts_with('※'));
        if let Some(marker) = marker {
            let mut block = TextBlock::new(lines, BlockType::ListItem);
            block.list_item_number = marker.ordered_number;
            block.list_marker_len = marker.prefix_len;
            block.list_marker_text = Some(first[..marker.prefix_len].trim().to_string());
            // An item is its text; with the marker stripped this one has none, and
            // would be dropped. What is left is a number standing on its own.
            if !block.list_item_text().trim().is_empty() {
                return block;
            }
            return TextBlock::new(block.lines, BlockType::Paragraph);
        }

        TextBlock::new(lines, BlockType::Paragraph)
    }

    /// Calculate average line spacing.
    /// The typical distance from one line to the next: the median of the spacings between
    /// consecutive lines.
    ///
    /// Not the mean. The spacings that matter least -- the jump over a figure, from the body to
    /// the footnotes, from one column to the next -- are the largest, and a few of them pulled a
    /// mean so far up that a title set off by twice the line pitch no longer counted as set off
    /// at all, and ran into the paragraph after it.
    fn calculate_avg_line_spacing(lines: &[TextLine]) -> f32 {
        let mut spacings: Vec<f32> = lines
            .windows(2)
            .map(|w| (w[0].y - w[1].y).abs())
            .filter(|s| *s > 0.1) // Filter out very small spacings
            .collect();
        if spacings.is_empty() {
            return 12.0; // Default
        }
        spacings.sort_by(f32::total_cmp);
        let mid = spacings.len() / 2;
        if spacings.len() % 2 == 1 {
            spacings[mid]
        } else {
            (spacings[mid - 1] + spacings[mid]) / 2.0
        }
    }

    /// Determine if a new block should start.
    fn should_break_block(
        prev_line: &TextLine,
        curr_line: &TextLine,
        avg_spacing: f32,
        local_pitch: Option<f32>,
        prev_wraps: bool,
        at_own_pitch: bool,
        prev_opens_paragraph: bool,
    ) -> bool {
        /// The deepest indent of a first line, as a share of its length. What is centered or
        /// ends at the right is set further in.
        const FIRST_LINE_INDENT: f32 = 0.25;
        /// The widest space within a line of text, in multiples of the font size. The one before
        /// the number of an equation is wider.
        const SPACE_WITHIN_EM: f32 = 2.0;
        // Heading always starts a new block, UNLESS the previous line is
        // also a heading of the same size sitting close by (within ~2x
        // line-height). This merges decorative stacked titles on covers —
        // e.g. "스마트\n제조혁신\n통합공고" stays one heading block.
        if curr_line.is_heading {
            // Merge consecutive heading lines that are spatially close and set in one size: the
            // lines of a title stacked over several. A line set smaller is the title below it --
            // the first section under its chapter -- however close the two sizes are.
            // A section number on its own line opens the title below it, whatever the
            // difference in size (see `detect_headings`).
            if prev_line.is_heading
                && is_bare_section_number(&prev_line.text())
                && number_sits_over(prev_line, curr_line)
            {
                return false;
            }
            // Two section numbers are two titles, however close.
            let (upper, lower) = (prev_line.text(), curr_line.text());
            if prev_line.is_heading
                && (prev_line.font_size - curr_line.font_size).abs() < TITLE_STEP
                && !opens_its_first_part(&upper, &lower)
                && !is_the_next_section(&upper, &lower)
            {
                let gap = (prev_line.y - curr_line.y).abs();
                let bigger = prev_line.font_size.max(curr_line.font_size);
                let close = gap <= (bigger * 2.5).max(avg_spacing * 2.0);
                if close {
                    return false;
                }
            }
            return true;
        }

        // After a heading, start new block
        if prev_line.is_heading {
            return true;
        }

        // Lines of preformatted text are not prose to be joined: joining them can put the next
        // statement inside a preceding `//` comment. A listing is one block while its lines
        // follow at about one pitch, a blank source line or so included; the pitch is bounded by
        // the type size so a large gap elsewhere on the page cannot widen it.
        let previous_code = is_monospaced_line(prev_line);
        let current_code = is_monospaced_line(curr_line);
        if previous_code || current_code {
            let size = prev_line.font_size.abs().max(curr_line.font_size.abs());
            let pitch = local_pitch.unwrap_or(avg_spacing);
            let pitch = if size > 0.0 {
                pitch.clamp(size, size * 1.5)
            } else {
                pitch
            };
            return previous_code != current_code
                || (prev_line.font_size.abs() - curr_line.font_size.abs()).abs() >= 2.0
                || (prev_line.x - curr_line.x).abs() > size * 12.0
                || prev_line.y - curr_line.y <= 0.0
                || prev_line.y - curr_line.y > pitch * 2.25;
        }

        // A list marker (bullet or "N."/"N)") always opens a new item — never
        // silently merge it into whatever block precedes it, the way the
        // indentation tolerance below deliberately merges a wrapped item's
        // own continuation lines (no marker) into the same block. Neither
        // `curr_line` nor `prev_line` can be a heading here (both cases
        // returned above), so a numbered *heading* never reaches this check.
        if detect_list_marker(&curr_line.text()).is_some()
            && !continues_after_a_wrap(&prev_line.text(), &curr_line.text(), prev_wraps)
        {
            return true;
        }

        // A contents entry ends at its page reference. Its lines are set at the body's pitch,
        // so nothing else tells them apart, and joined they run every entry of a contents page
        // into one paragraph.
        if ends_a_contents_entry(&prev_line.text()) {
            return true;
        }

        // Large spacing indicates new paragraph
        let spacing = (prev_line.y - curr_line.y).abs();
        if !at_own_pitch && spacing > avg_spacing * 1.5 {
            return true;
        }
        // Set off from the lines around it: half as far again as the pitch of the neighbouring
        // lines, and at least twice the type size -- more than any leading, double spacing
        // included. A page with few lines has no typical spacing to compare against (a title, two
        // lines of text, a figure), and its lines are still set off from one another.
        let size = prev_line.font_size.max(curr_line.font_size);
        let set_off = |pitch| spacing > pitch * 1.5 && spacing > size * 2.0;
        if !at_own_pitch && local_pitch.is_some_and(set_off) {
            return true;
        }

        // Significant font size change (only break on >=2pt difference —
        // smaller changes are common in superscripts / mixed-font Korean
        // text and shouldn't fragment paragraphs).
        if (prev_line.font_size - curr_line.font_size).abs() >= 2.0 {
            return true;
        }

        // Significant left margin change (indentation) — raised from 20pt
        // to 40pt so minor indent variation within a Hancom bullet list
        // doesn't start a new block per line. A first line that runs to the edge goes on below,
        // however deep it is indented; after the lines that hang below one, a line further left
        // is the next entry.
        let first_line_indent = prev_opens_paragraph
            && prev_wraps
            && prev_line.x - curr_line.x
                <= (prev_line.ink_right() - prev_line.x) * FIRST_LINE_INDENT
            && curr_line.x < prev_line.x
            && prev_line
                .spans
                .windows(2)
                .all(|s| s[1].x - (s[0].x + s[0].width) <= prev_line.font_size * SPACE_WITHIN_EM);
        (prev_line.x - curr_line.x).abs() > 40.0 && !first_line_indent
    }
}

/// Whether `text` opens with a clause number Korean documents set their clauses and items with,
/// and no list marker read as one: `(4)`, `가.`, `나)`, `제3조`.
fn opens_a_clause(text: &str) -> bool {
    static CLAUSE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"^\s*(?:\(\d{1,2}\)\s|[가나다라마바사아자차카타파하][.)]\s|제\s?\d{1,4}\s?[장절조항](?:의\d+)?[\s(])",
        )
        .unwrap()
    });
    CLAUSE.is_match(text)
}

/// Whether `text` is the number and title of an article and nothing else: `제3조(점검)`,
/// `제3조의2 (점검)`.
fn names_an_article(text: &str) -> bool {
    static TITLE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^제\s?\d{1,4}\s?조(?:의\s?\d+)?\s?[(（][^()（）]{1,40}[)）]$").unwrap()
    });
    TITLE.is_match(text.trim())
}

/// Whether `text` is the number and title of a chapter or a section of a regulation and nothing
/// else: `제1장 총칙`, `제2절 점검과 기록`.
fn names_a_chapter(text: &str) -> bool {
    static TITLE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^제\s?\d{1,3}\s?[편장절관](?:의\s?\d+)?\s+[^.,;:]{1,30}$").unwrap()
    });
    let text = text.trim();
    TITLE.is_match(text) && !ends_in_a_page_number(text)
}

/// How many numbers deep a title of a regulation stands: the title of a chapter 1, those of its
/// sections and articles 2.
fn clause_depth(text: &str) -> Option<usize> {
    let text = text.trim();
    if names_an_article(text) {
        return Some(2);
    }
    names_a_chapter(text).then(|| {
        let sub = text
            .chars()
            .find(|c| matches!(c, '편' | '장' | '절' | '관'))
            .is_some_and(|c| matches!(c, '절' | '관'));
        if sub {
            2
        } else {
            1
        }
    })
}

/// Whether `text` opens as the caption of a table or a figure does: `표 1. …`, `Table 2: …`.
fn opens_a_caption(text: &str) -> bool {
    static CAPTION: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"^\s*[<\[(〈《【]?\s*(?i:표|그림|table|tab\.|figure|fig\.|tableau|tabelle|tabla|tabella|exhibit)\s*[-A-Z]?\d",
        )
        .unwrap()
    });
    CAPTION.is_match(text)
}

/// Whether `line` can be the title of an article: the number and the parenthesized title are how
/// Korean regulations head one, so they say it where the type does not, set in the body's size in
/// a face with no bold. What stands around it has to agree: [`clause_text_follows`], or at the
/// foot of a page [`clause_may_start_after`].
fn is_clause_title(text: &str, line: &TextLine, body_size: f32) -> bool {
    line.font_size >= body_size - 0.5 && names_an_article(text)
}

/// Whether the line `below` an article's title `line` is the article's text: it starts under the
/// title, runs further, and is no clause of its own.
fn clause_text_follows(
    line: &TextLine,
    below: &LineSetting,
    text_below: &str,
    body_size: f32,
) -> bool {
    let size = line.font_size;
    !opens_a_clause(text_below)
        && (below.size - body_size).abs() <= 1.0
        && (below.left - line.x).abs() <= size * 2.0
        && below.right > line.ink_right() + size
}

/// Whether an article can start after the line `above`: that line closes its sentence or leaves
/// room at its end, so what follows is not the rest of it, and it is not itself an article's title
/// (a list of them). `settings` are the page's lines: a full one ends at the furthest edge of those
/// over or under it, not at another column's.
fn clause_may_start_after(text: &str, above: &LineSetting, settings: &[LineSetting]) -> bool {
    let edge = settings
        .iter()
        .filter(|l| l.left < above.right && above.left < l.right)
        .map(|l| l.right)
        .fold(f32::MIN, f32::max);
    !names_an_article(text)
        && (text.ends_with(['.', '!', '?', '。', '！', '？'])
            || above.right + above.size * 3.0 < edge)
}

/// Whether `prev` is the last line of its paragraph, by how it ends: a closed sentence that
/// leaves room on its line for what comes next. A typesetter filling lines would have put the
/// next word there; only the author ends a line with the room for it left. The spacing between
/// the lines says nothing on a page of one-line paragraphs, where it is all paragraph spacing.
///
/// `full` is whether the line ends at its own column's edge ([`ends_at_its_columns_edge`]), so has
/// no room left whatever `column_right` says.
///
/// A line that opens with a clause number ([`opens_a_clause`]) needs no such room: after a closed
/// sentence it is the next clause.
fn ends_a_paragraph(prev: &TextLine, next: &TextLine, column_right: f32, full: bool) -> bool {
    let text = prev.text();
    let end = text.trim_end();
    let closed = closes_a_sentence(end);
    let measured = |line: &TextLine| line.spans.iter().all(|s| s.width_measured);
    if !closed || is_monospaced_line(prev) {
        return false;
    }
    let next_text = next.text();
    if opens_a_clause(&next_text) {
        return true;
    }
    if full || !measured(prev) || !measured(next) {
        return false;
    }
    // A small letter goes on with a sentence, or starts something that is no paragraph.
    if next_text.trim_start().starts_with(char::is_lowercase) {
        return false;
    }
    has_room_for_the_next_word(prev, next, column_right)
}

/// Which of `lines` stand in a run of paragraphs of one line each: three or more under one another
/// that all close a sentence, evenly spaced, and end at different places. The lines of one paragraph would all
/// have to break where a sentence ends.
fn one_line_paragraphs(lines: &[TextLine]) -> Vec<bool> {
    const MIN_RUN: usize = 3;
    let closes = |line: &TextLine| {
        let text = line.text();
        let end = text.trim_end();
        closes_a_sentence(end)
            && !end.ends_with("..")
            && !line.is_heading
            && !line.is_rotated()
            && !is_monospaced_line(line)
            && line.spans.iter().all(|s| s.width_measured)
            && !text.trim_start().starts_with(char::is_lowercase)
    };
    let goes_on = |a: &TextLine, b: &TextLine| {
        (a.x - b.x).abs() <= a.font_size * 0.5
            && (a.font_size - b.font_size).abs() < 0.5
            && a.y > b.y
            && a.y - b.y <= a.font_size * 5.0
    };
    // A line that ends where others do is a full one, wherever the sentence ends.
    let full = |line: &TextLine| {
        let right = line.ink_right();
        let there = lines
            .iter()
            .filter(|l| (l.ink_right() - right).abs() <= line.font_size * 0.3);
        there.count() > 2
    };
    let closed: Vec<bool> = lines.iter().map(|l| closes(l) && !full(l)).collect();
    let mut alone = vec![false; lines.len()];
    let mut start = 0;
    while start < lines.len() {
        let mut end = start + 1;
        while closed[start]
            && end < lines.len()
            && closed[end]
            && goes_on(&lines[end - 1], &lines[end])
            && ((lines[start].y - lines[start + 1].y) - (lines[end - 1].y - lines[end].y)).abs()
                <= lines[start].font_size * 0.15
        {
            end += 1;
        }
        let ends = lines[start..end].iter().map(TextLine::ink_right);
        let (low, high) = ends.fold((f32::MAX, f32::MIN), |(l, h), r| (l.min(r), h.max(r)));
        if end - start >= MIN_RUN && high - low > lines[start].font_size {
            alone[start..end].fill(true);
        }
        start = end;
    }
    alone
}

/// Whether line `i` is the indented first line of a paragraph: the line after it is back under the
/// one before it, which had room for more. Under a numbered title (`1) Subjects`) the lines of an
/// item would go on where it is, and in a list whose entries hang, as references do, about as many
/// lines are set in as are not.
fn opens_an_indented_paragraph(lines: &[TextLine], i: usize, column_right: f32) -> bool {
    /// The indent of a first line, in ems.
    const INDENT_EM: std::ops::RangeInclusive<f32> = 0.5..=3.0;
    let around = i.checked_sub(1).and_then(|before| lines.get(before..));
    let Some([prev, first, second, ..]) = around else {
        return false;
    };
    let size = first.font_size;
    let hangs = || {
        let at = |x: f32| {
            lines
                .iter()
                .filter(|l| (l.x - x).abs() < size * 0.3)
                .count()
        };
        at(first.x) * 2 > at(prev.x) + 1
    };
    let level = |line: &TextLine| !line.is_rotated() && !line.is_heading;
    INDENT_EM.contains(&((first.x - prev.x) / size))
        && (second.x - prev.x).abs() < size * 0.3
        && (second.font_size - size).abs() < 0.5
        && first.y - second.y <= size * 2.0
        // The numerator of a fraction is closer to the line it stands in.
        && prev.y - first.y >= size
        && first.y - second.y >= size
        && ends_a_title(&prev.text())
        && first.ink_right() - first.x >= size * RUNNING_LINE_EM
        && level(first)
        && level(second)
        && detect_list_marker(&second.text()).is_none()
        && !first.text().trim_start().starts_with(char::is_lowercase)
        && has_room_for_the_next_word(prev, first, column_right)
        && !hangs()
}

/// Whether `next` stands left of the item that `block` is, whose further lines hang from its
/// text: they end where a line starts left of its marker.
fn leaves_a_hanging_item(block: &[TextLine], next: &TextLine) -> bool {
    let (Some(first), Some(last)) = (block.first(), block.last()) else {
        return false;
    };
    let hang = first.font_size * 0.7;
    block.len() > 1
        && detect_list_marker(&first.text()).is_some()
        && last.x > first.x + hang
        && next.x <= first.x
        && next.x + hang < last.x
        && !next.text().trim_start().starts_with(char::is_lowercase)
}

/// Whether `prev` and `next` are entries of a form -- `수신: …`, `제목: …` -- each a line of its
/// own: both open with a word and a colon, under one another, and the first had room to go on.
fn is_the_next_label(prev: &TextLine, next: &TextLine, column_right: f32) -> bool {
    /// How much of its line an entry leaves empty, in multiples of the font size.
    const ROOM_EM: f32 = 5.0;
    let labelled = |line: &TextLine| {
        let text = line.text();
        text.trim_start()
            .split_once([':', '：'])
            .is_some_and(|(label, rest)| {
                (1..=10).contains(&label.chars().count())
                    && label
                        .trim_end()
                        .chars()
                        .all(|c| is_hangul_char(c) || c == ' ')
                    && !rest.trim().is_empty()
            })
    };
    (prev.x - next.x).abs() <= prev.font_size * 0.5
        && column_right - prev.ink_right() > prev.font_size * ROOM_EM
        && labelled(prev)
        && labelled(next)
}

/// Whether the first word of `next` would have fitted on the line of `prev`, which could run on
/// to `column_right`.
fn has_room_for_the_next_word(prev: &TextLine, next: &TextLine, column_right: f32) -> bool {
    /// Room beyond the next word, in multiples of the font size: its word space, and slack for
    /// a width estimated from the characters.
    const ROOM_TO_SPARE_EM: f32 = 1.0;
    /// The longest word of Korean, in ems: some files hold no spaces, and a line is no word.
    const KOREAN_WORD_EM: f32 = 8.0;
    let next_text = next.text();
    let word = next_text.split_whitespace().next().unwrap_or_default();
    let mut word_width = estimate_text_width(word, next.font_size);
    if word.contains(is_hangul_char) {
        word_width = word_width.min(next.font_size * KOREAN_WORD_EM);
    }
    column_right - prev.ink_right() > word_width + next.font_size * ROOM_TO_SPARE_EM
}

/// Whether `next` stands further below `prev` than single-spaced lines do, and the first word of
/// it would have fitted on `prev`.
///
/// On a page of one-line paragraphs every space between lines is paragraph spacing, so no pitch
/// around them says that it is wide. Against the type size it is, as it is between the lines of
/// double-spaced text -- which are full. That is set at a usual measure, so where the lines around
/// are all short, the line could have run on to a short measure's edge at least.
fn is_set_off_with_room_left(prev: &TextLine, next: &TextLine, column_right: f32) -> bool {
    /// The distance between lines, in multiples of the font size, from which they may be set off.
    const SET_OFF_EM: f32 = 1.8;
    /// A short measure, in multiples of the font size: some fifty characters.
    const SHORT_MEASURE_EM: f32 = 25.0;
    let size = prev.font_size.max(next.font_size);
    let measured = |line: &TextLine| line.spans.iter().all(|s| s.width_measured);
    if prev.y - next.y <= size * SET_OFF_EM || !measured(prev) || !measured(next) {
        return false;
    }
    !next.text().trim_start().starts_with(char::is_lowercase)
        && has_room_for_the_next_word(
            prev,
            next,
            column_right.max(prev.x + size * SHORT_MEASURE_EM),
        )
}

/// Whether `block`, a line or two in one size, is set a little larger than `next`, the text under
/// it, and ends with room for the first word of it: a title too close to the body's size to be told by it, or a
/// label. A line merely mixing sizes says nothing, nor does one that fills its column or that the
/// next goes on from in the middle of a sentence: recognised text is of a size to each line.
fn is_a_larger_line_over_text(block: &[TextLine], next: &TextLine, column_right: f32) -> bool {
    /// The least step between two sizes that are not one size written twice.
    const STEP: f32 = 0.4;
    let set_in = |line: &TextLine, size: f32| {
        let mut inked = line.spans.iter().filter(|s| !s.text.trim().is_empty());
        inked.all(|s| s.width_measured && (s.font_size - size).abs() < STEP / 2.0)
    };
    let [.., prev] = block else { return false };
    let size = prev.font_size;
    block.len() <= 2
        && size - next.font_size >= STEP
        && block.iter().all(|line| set_in(line, size))
        && set_in(next, next.font_size)
        && next.ink_right() - next.x >= next.font_size * RUNNING_LINE_EM
        && !next.text().trim_start().starts_with(char::is_lowercase)
        && has_room_for_the_next_word(prev, next, column_right)
}

/// Whether line `i` ends where lines around it end -- `rights` are the right ends of a region's
/// lines, `sizes` their font sizes. That is the edge of a column, which the region may be wider
/// than: the line is full, and no more ended by its author than they are.
fn ends_at_its_columns_edge(rights: &[f32], sizes: &[f32], i: usize) -> bool {
    /// How far apart two ends at one edge are, in multiples of the font size: the side bearing
    /// of the last character.
    const EDGE_EM: f32 = 0.3;
    let around = i.saturating_sub(2)..(i + 4).min(rights.len());
    around
        .filter(|&j| j != i && (rights[j] - rights[i]).abs() <= sizes[i] * EDGE_EM)
        .count()
        >= 2
}

/// Whether line `i` ends where other lines of its region end, and few reach further -- the edge its
/// full lines share, wherever they are: the full line of a two-line paragraph has none beside it.
fn ends_at_the_regions_edge(rights: &[f32], sizes: &[f32], i: usize) -> bool {
    /// How far apart two ends at one edge are, in multiples of the font size.
    const EDGE_EM: f32 = 0.3;
    let slack = sizes[i] * EDGE_EM;
    let at_it = rights.iter().filter(|&&r| (r - rights[i]).abs() <= slack);
    let beyond = rights.iter().filter(|&&r| r > rights[i] + slack).count();
    // The line itself is one of them.
    at_it.count() >= 3 && beyond * 4 <= rights.len()
}

/// Whether `end` ends as a sentence does. A person's initial does not, nor does an abbreviation
/// right after an opening parenthesis: `(n.` goes on with the number.
fn closes_a_sentence(end: &str) -> bool {
    let opened = end
        .rsplit_once('(')
        .is_some_and(|(_, word)| !word.contains([')', ' ']) && word.len() <= 5);
    end.ends_with(['.', '!', '?', '。', '！', '？']) && !opened && !ends_with_an_initial(end)
}

/// Whether `text` ends with a person's initial -- `P. Malini, E.` -- whose period ends no sentence.
fn ends_with_an_initial(text: &str) -> bool {
    let word = text.rsplit(char::is_whitespace).next().unwrap_or_default();
    let mut chars = word.chars();
    matches!((chars.next(), chars.next(), chars.next()),
        (Some(initial), Some('.'), None) if initial.is_uppercase())
}

/// Whether `text` ends the way a table-of-contents entry does: a dot leader, then the page
/// reference -- `Methods ........ 12`, `Preface . . . . . ix`, `Results…………32`.
///
/// The leader is what makes it an entry: a number at the end of a line is common in prose, a run
/// of four or more leader dots before it is not. All three ways a leader is set count -- one run of
/// periods, periods spaced out one by one, and the ellipsis character.
pub(crate) fn ends_a_contents_entry(text: &str) -> bool {
    let text = text.trim_end();
    let reference_len = text
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || "ivxlcdmIVXLCDM".contains(*c))
        .count();
    if reference_len == 0 || reference_len > 7 {
        return false;
    }
    let (rest, reference) = text.split_at(text.len() - reference_len);
    let is_number = reference.chars().all(|c| c.is_ascii_digit());
    let is_roman = reference.chars().all(|c| "ivxlcdm".contains(c))
        || reference.chars().all(|c| "IVXLCDM".contains(c));
    if !(is_number && reference.len() <= 4 || is_roman) {
        return false;
    }
    starts_with_leader(rest.chars().rev())
}

/// Whether a run of characters starts with a dot leader: four dots or more -- periods count one,
/// the ellipsis character three -- or three periods spaced out. A long title leaves room for
/// only a few dots, and a spaced-out `. . .` is the leader's own form: the ellipsis of prose is
/// set solid (`...`, `…`).
fn starts_with_leader(chars: impl Iterator<Item = char>) -> bool {
    let mut dots = 0;
    let mut spaced = false;
    let mut gap = false;
    for c in chars {
        match c {
            '.' => {
                spaced |= gap && dots > 0;
                gap = false;
                dots += 1;
            }
            '…' => dots += 3,
            ' ' | '\u{a0}' => gap = true,
            _ => break,
        }
    }
    dots >= 4 || (dots >= 3 && spaced)
}

/// A table cell's text without a dot leader at either end.
///
/// A contents page read as a table puts each entry's leader at the edge of its title cell or its
/// page cell: on the page the leader joins the two, and in a table the column boundary does that.
/// Left in, it is fill, like the spaces a cell is padded with. A leader is four dots or more, so
/// an ellipsis that ends a cell's sentence stays -- and a cell that holds nothing but dots keeps
/// them: with no text for them to lead to or from, they are what the cell says (the `. . .` of a
/// matrix that continues).
pub(crate) fn trim_leaders(text: &str) -> &str {
    let whole = text.trim();
    let mut text = whole;
    if starts_with_leader(text.chars().rev()) {
        let cut = text
            .char_indices()
            .rev()
            .find(|&(_, c)| !matches!(c, '.' | '…' | ' ' | '\u{a0}'))
            .map_or(0, |(i, c)| i + c.len_utf8());
        text = text[..cut].trim_end();
    }
    if starts_with_leader(text.chars()) {
        let cut = text
            .char_indices()
            .find(|&(_, c)| !matches!(c, '.' | '…' | ' ' | '\u{a0}'))
            .map_or(text.len(), |(i, _)| i);
        text = text[cut..].trim_start();
    }
    if text.is_empty() {
        whole
    } else {
        text
    }
}

/// Link areas placed on the page as shown, like the text they lie over.
fn turned_links(links: LinkAnnotations, turn: &PageTurn) -> LinkAnnotations {
    let mut links = links;
    if turn.ctm == [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] {
        return links;
    }
    for annotation in &mut links.annotations {
        for area in &mut annotation.areas {
            *area = LinkArea {
                points: area.points.map(|p| turn.apply(p)),
            };
        }
    }
    links
}

/// For each of `spans`, the stretch of line it is drawn in, by number, and its text, when that is
/// a page number as a whole.
///
/// A producer may draw a line in pieces, down to a letter each, and the last digits of
/// `Total 1,250,000` are then a run of digits by themselves. Pieces close together on
/// one baseline are one stretch: a number is a page number only with nothing that close to it.
/// The words of running heads and feet stand up to four tenths of an em apart, a page number set
/// in line with them half an em or more.
fn page_numbers(spans: &[TextSpan]) -> Vec<Option<(usize, String)>> {
    let mut numbers = vec![None; spans.len()];
    for (at, stretch) in line_stretches(spans).into_iter().enumerate() {
        let text = stretch_text(spans, &stretch);
        if !text.is_empty()
            && (text.chars().all(|c| c.is_ascii_digit()) || is_page_number_pattern(&text))
        {
            for i in stretch {
                numbers[i] = Some((at, text.clone()));
            }
        }
    }
    numbers
}

/// The stretches of line `spans` are drawn in: the pieces close together on one baseline, from
/// left to right.
fn line_stretches(spans: &[TextSpan]) -> Vec<Vec<usize>> {
    /// Pieces this far apart, in ems, stand apart.
    const APART_EM: f32 = 0.42;

    let mut order: Vec<usize> = (0..spans.len())
        .filter(|&i| {
            spans[i].direction == TextSpan::LEFT_TO_RIGHT && !spans[i].text.trim().is_empty()
        })
        .collect();
    order.sort_by(|&a, &b| spans[b].y.total_cmp(&spans[a].y));
    let mut stretches: Vec<Vec<usize>> = (0..spans.len())
        .filter(|&i| spans[i].direction != TextSpan::LEFT_TO_RIGHT)
        .map(|i| vec![i])
        .collect();
    let mut start = 0;
    while start < order.len() {
        let first = &spans[order[start]];
        let level =
            |i: usize| first.y - spans[i].y <= first.font_size.max(spans[i].font_size) * LEVEL_EM;
        // At least the first, whose place may be no number at all in a damaged file.
        let on_it = order[start..].iter().take_while(|&&i| level(i)).count();
        let end = start + on_it.max(1);
        let mut line = order[start..end].to_vec();
        line.sort_by(|&a, &b| spans[a].x.total_cmp(&spans[b].x));
        let on_line = stretches.len();
        let mut reach = f32::MIN;
        for i in line {
            let (x0, x1) = spans[i].ink_extent();
            match stretches.last_mut() {
                Some(stretch) if x0 - reach < spans[i].font_size * APART_EM => stretch.push(i),
                _ => stretches.push(vec![i]),
            }
            reach = if x0 - reach < spans[i].font_size * APART_EM {
                reach.max(x1)
            } else {
                x1
            };
        }
        join_dashed_numbers(spans, &mut stretches, on_line);
        start = end;
    }

    stretches
}

/// Join each number between two dashes, `- 12 -`, into one of the stretches of one line, those
/// from `first` on: some producers draw the three wider apart than words stand.
fn join_dashed_numbers(spans: &[TextSpan], stretches: &mut Vec<Vec<usize>>, first: usize) {
    /// Dashes this far from the number, in ems, are not its own.
    const APART_EM: f32 = 1.0;

    let near = |pair: &[Vec<usize>]| {
        let ends = pair[0].iter().map(|&i| spans[i].ink_extent().1);
        let next = &spans[pair[1][0]];
        next.ink_extent().0 - ends.fold(f32::MIN, f32::max) < next.font_size * APART_EM
    };
    let dashed = |pieces: &[Vec<usize>]| {
        let text = stretch_text(spans, &pieces.concat());
        DASHES.iter().any(|&dash| {
            let number = text.strip_prefix(dash).and_then(|t| t.strip_suffix(dash));
            number.is_some_and(|n| {
                !n.trim().is_empty() && n.trim().chars().all(|c| c.is_ascii_digit())
            })
        })
    };
    for at in first..stretches.len() {
        for end in [at + 2, at + 3] {
            let Some(pieces) = stretches.get(at..end) else {
                continue;
            };
            if pieces.windows(2).all(near) && dashed(pieces) {
                let whole = pieces.concat();
                stretches.splice(at..end, [whole]);
                break;
            }
        }
    }
}

/// The text of a stretch of line, a space where the pieces leave one.
fn stretch_text(spans: &[TextSpan], stretch: &[usize]) -> String {
    /// The narrowest gap, in ems, that is a space where none is drawn.
    const SPACE_GAP_EM: f32 = 0.2;

    let mut text = String::new();
    let mut reach = f32::MAX;
    for &i in stretch {
        let (x0, x1) = spans[i].ink_extent();
        if x0 - reach > spans[i].font_size * SPACE_GAP_EM {
            text.push(' ');
        }
        text.push_str(&spans[i].text);
        reach = x1;
    }
    text.trim().to_string()
}

/// For each of `spans`, whether the bare figure it is or is a piece of stands in a table's row,
/// and so is no page number wherever on the page it is.
///
/// A table that runs over the end of a page puts its last row where a page number stands, and the
/// next page opens with a row. Position alone does not tell `Total  1250` from a running foot, and
/// nor does the distance from the body, which many books set their running heads close to. A row
/// shows in what it continues: a line or so further into the page a figure stands in its column,
/// or a line set in the same columns throughout -- the table's head over its only row there.
fn figures_of_rows(spans: &[TextSpan], page_box: super::backend::PageBox) -> Vec<bool> {
    /// Two edges this close, in ems, are in line.
    const IN_LINE_EM: f32 = 0.3;
    /// The figures of a column are of one size, but for this share: a superscript or the number
    /// of a heading in line with a page number is none of its column.
    const SIZE: f32 = 0.1;
    /// How many lines into the page a figure in line with this one is looked for: a row's label
    /// may run over several.
    const LINES: usize = 3;
    /// The widest advance, in ems, from one row to the next.
    const ROW_EM: f32 = 3.2;
    /// The widest a column's head is, in ems; the text of a column of prose is wider.
    const HEAD_EM: f32 = 10.0;

    struct Stretch {
        spans: Vec<usize>,
        y: f32,
        x: (f32, f32),
        em: f32,
        /// All of it digits, and digits with what is written in and around them.
        digits: bool,
        figure: bool,
    }
    let in_line = |a: &Stretch, b: &Stretch| {
        let near = |d: f32| d.abs() <= a.em.max(b.em) * IN_LINE_EM;
        near(a.x.0 - b.x.0) || near(a.x.1 - b.x.1) || near((a.x.0 + a.x.1 - b.x.0 - b.x.1) / 2.0)
    };

    let mut stretches: Vec<Stretch> = line_stretches(spans)
        .into_iter()
        .filter(|of| {
            let first = &spans[of[0]];
            first.direction == TextSpan::LEFT_TO_RIGHT && first.y.is_finite()
        })
        .map(|of| {
            let text = stretch_text(spans, &of);
            let x = of
                .iter()
                .map(|&i| spans[i].ink_extent())
                .fold((f32::MAX, f32::MIN), |e, x| (e.0.min(x.0), e.1.max(x.1)));
            Stretch {
                y: spans[of[0]].y,
                x,
                em: spans[of[0]].font_size,
                digits: !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()),
                figure: text.contains(|c: char| c.is_ascii_digit())
                    && !text.contains(|c: char| c.is_alphanumeric() && !c.is_ascii_digit()),
                spans: of,
            }
        })
        .collect();
    stretches.sort_by(|a, b| b.y.total_cmp(&a.y).then(a.x.0.total_cmp(&b.x.0)));
    let lines: Vec<&[Stretch]> = stretches
        .chunk_by(|a, b| a.y - b.y <= a.em.max(b.em) * LEVEL_EM)
        .collect();

    let middle = (page_box.lly + page_box.ury) / 2.0;
    let mut of_rows = vec![false; spans.len()];
    for (at, line) in lines.iter().enumerate() {
        let inwards: Vec<&[Stretch]> = if line[0].y < middle {
            lines[..at].iter().rev().take(LINES).copied().collect()
        } else {
            lines[at + 1..].iter().take(LINES).copied().collect()
        };
        let Some(next) = inwards.first() else {
            continue;
        };
        let advance = (next[0].y - line[0].y).abs();
        for number in line.iter().filter(|s| s.digits) {
            let of_column = |s: &Stretch| {
                s.figure && in_line(s, number) && (s.em - number.em).abs() <= number.em * SIZE
            };
            let figure_in = |l: &[Stretch]| l.iter().any(of_column);
            let further = inwards.get(1).is_some_and(|after| {
                figure_in(after) && advance <= (after[0].y - next[0].y).abs() * 1.25
            });
            let follows = advance <= number.em * ROW_EM;
            // A figure with a label beside it continues one that has its own; with nothing beside
            // it to be the figure of, it takes more than one to be a column.
            let labelled = line.len() > 1;
            let enough = if labelled { 1 } else { 2 };
            let rows_inwards = inwards
                .iter()
                .filter(|l| figure_in(l) && (l.len() > 1 || !labelled))
                .count();
            let in_column = figure_in(next) && further
                || follows && rows_inwards >= enough
                || follows
                    && labelled
                    && line.len() == next.len()
                    && line.iter().zip(*next).all(|(a, b)| in_line(a, b))
                    && next
                        .iter()
                        .any(|s| in_line(s, number) && s.x.1 - s.x.0 <= s.em * HEAD_EM);
            if in_column {
                // What it continues is of the column as well: its first row has none before it.
                let column = inwards
                    .iter()
                    .flat_map(|l| l.iter())
                    .filter(|s| of_column(s));
                for &i in column.chain([number]).flat_map(|s| &s.spans) {
                    of_rows[i] = true;
                }
            }
        }
    }
    of_rows
}

/// Keep the elements of `list` that `keep`, as long, says to.
fn retain_marked<T>(list: &mut Vec<T>, keep: &[bool]) {
    let mut keep = keep.iter();
    list.retain(|_| keep.next().is_none_or(|&k| k));
}

/// A page number left out of a page, with where its pieces stood.
struct Omitted {
    number: OmittedPageNumber,
    pieces: Vec<(f32, f32)>,
    /// It is a table's after all: it stands in a cell of a ruled row.
    in_cell: bool,
}

impl Omitted {
    fn chars(&self) -> u32 {
        let chars = self.number.text.chars().filter(|c| !c.is_whitespace());
        u32::try_from(chars.count()).unwrap_or(u32::MAX)
    }
}

/// How the pages near a page of more than one are numbered.
struct Numbering<'a> {
    page: u32,
    /// Whether so many of the pages near it hold a number that counts on to this one.
    count_on: &'a dyn Fn(Folio, usize) -> bool,
}

/// Where `span` stands up the page, as a share of its height.
fn place_on_page(span: &TextSpan, page_box: super::backend::PageBox) -> f32 {
    (span.y - page_box.lly) / page_box.height()
}

/// The other spans on the line of `spans[i]` than those of its own number, from left to right.
fn beside_number(spans: &[TextSpan], numbers: &[Option<(usize, String)>], i: usize) -> Vec<usize> {
    let s = &spans[i];
    let mut beside: Vec<usize> = (0..spans.len())
        .filter(|&j| {
            let o = &spans[j];
            j != i
                && (numbers[i].is_none() || numbers[j] != numbers[i])
                && (o.y - s.y).abs() <= s.font_size.max(o.font_size) * LEVEL_EM
                && !o.text.trim().is_empty()
        })
        .collect();
    beside.sort_by(|&a, &b| spans[a].x.total_cmp(&spans[b].x));
    beside
}

/// Whether the number of `spans[i]` is the only one on its line. One set in another size, the tick of
/// a chart in the next column, is not of its line.
fn is_only_number(spans: &[TextSpan], numbers: &[Option<(usize, String)>], i: usize) -> bool {
    /// How far two sizes may differ, as a share, and be one.
    const SIZE: f32 = 0.1;

    let em = spans[i].font_size;
    beside_number(spans, numbers, i)
        .iter()
        .filter(|&&j| (spans[j].font_size - em).abs() <= em * SIZE)
        .all(|&j| numbers[j].is_none())
}

/// The numbers of a page that may be its page number, by where they stand: in its margins, and no
/// other number on their line -- the years over a table's columns count on as well.
fn folios_of(spans: &[TextSpan], page_box: super::backend::PageBox) -> Vec<Folio> {
    let (width, height) = (page_box.width(), page_box.height());
    if width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let numbers = page_numbers(spans);
    let mut seen = std::collections::HashSet::new();
    let mut folios = Vec::new();
    for (i, s) in spans.iter().enumerate() {
        let Some((stretch, text)) = &numbers[i] else {
            continue;
        };
        let place = place_on_page(s, page_box);
        let (x0, x1) = s.ink_extent();
        let in_margin = place <= FOOTER_SHARE
            || place >= 1.0 - HEADER_SHARE
            || x1 <= page_box.llx + width * SIDE_MARGIN_SHARE
            || x0 >= page_box.urx - width * SIDE_MARGIN_SHARE;
        if !in_margin || !seen.insert(*stretch) {
            continue;
        }
        let value = text
            .split(|c: char| !c.is_ascii_digit())
            .find(|t| !t.is_empty())
            .and_then(|t| t.parse().ok());
        let only = || is_only_number(spans, &numbers, i);
        if let Some(value) = value.filter(|_| only()) {
            folios.push(Folio {
                value,
                place: Place::Up(place),
            });
        }
    }
    folios.extend(last_line_number(spans, page_box).map(|(_, _, folio)| folio));
    folios
}

/// The number that is all of the page's last line, wherever on the page that is: its spans, its
/// text, and what it says to the pages near it.
///
/// It may name the part it numbers, `F-12`.
fn last_line_number(
    spans: &[TextSpan],
    page_box: super::backend::PageBox,
) -> Option<(Vec<usize>, String, Folio)> {
    let written = |s: &&TextSpan| !s.text.trim().is_empty() && s.y.is_finite();
    let lowest = spans
        .iter()
        .filter(written)
        .min_by(|a, b| a.y.total_cmp(&b.y))?;
    let mut line: Vec<usize> = (0..spans.len())
        .filter(|&i| {
            let s = &spans[i];
            let level = s.font_size.max(lowest.font_size) * LEVEL_EM;
            written(&s) && s.y - lowest.y <= level
        })
        .collect();
    // Not a line of text: its pieces are few, and the page has others.
    if line.len() > 12
        || line.len() == spans.len()
        || line
            .iter()
            .any(|&i| spans[i].direction != TextSpan::LEFT_TO_RIGHT)
    {
        return None;
    }
    line.sort_by(|&a, &b| spans[a].x.total_cmp(&spans[b].x));
    let text = stretch_text(spans, &line);
    let digits = match text.split_once('-') {
        Some((part, number))
            if (1..=2).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_uppercase()) =>
        {
            number
        }
        _ if is_page_number_pattern(&text) => text
            .split(|c: char| !c.is_ascii_digit())
            .find(|t| !t.is_empty())?,
        _ => &text,
    };
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value = digits.parse().ok()?;
    let (x0, _) = spans[line[0]].ink_extent();
    let (_, x1) = spans[*line.last()?].ink_extent();
    let across = ((x0 + x1) / 2.0 - page_box.llx) / page_box.width();
    let folio = Folio {
        value,
        place: Place::LastLine(across),
    };
    Some((line, text, folio))
}

/// Take out the number the page's last line is, when the pages near it end with the numbers before
/// and after it at the same place across the page. How far down the page the line stands says
/// nothing then: a page that ends early has its number where its text ends.
fn take_last_line_number(
    spans: &mut Vec<TextSpan>,
    page_box: super::backend::PageBox,
    numbering: &Numbering,
) -> Option<Omitted> {
    let (line, text, folio) = last_line_number(spans, page_box)?;
    if !(numbering.count_on)(folio, 2) {
        return None;
    }
    let omitted = Omitted {
        number: OmittedPageNumber {
            text,
            line: String::new(),
        },
        pieces: line.iter().map(|&i| (spans[i].x, spans[i].y)).collect(),
        in_cell: false,
    };
    let keep: Vec<bool> = (0..spans.len()).map(|i| !line.contains(&i)).collect();
    retain_marked(spans, &keep);
    Some(omitted)
}

/// Whether the line of `spans[i]`, at the foot of the page, is one more of the lines over it: set
/// in one size with the two before it, and as far from the last as that is from the one before.
fn is_next_line(spans: &[TextSpan], i: usize, page_box: super::backend::PageBox) -> bool {
    /// How far two distances between lines may differ, in ems, and be one.
    const EVEN_EM: f32 = 0.1;

    let of = &spans[i];
    let em = of.font_size;
    if place_on_page(of, page_box) > FOOTER_SHARE {
        return false;
    }
    let mut last = 0.0;
    let mut advances = [0.0; 2];
    for advance in &mut advances {
        let over = spans
            .iter()
            .filter(|s| !s.text.trim().is_empty())
            .map(|s| s.y - of.y)
            .filter(|d| *d > last + em * LEVEL_EM)
            .fold(f32::MAX, f32::min);
        *advance = over - last;
        last = over;
    }
    (advances[0] - advances[1]).abs() <= em * EVEN_EM
        && spans
            .iter()
            .filter(|s| s.y - of.y <= last + em * LEVEL_EM && !s.text.trim().is_empty())
            .all(|s| (s.font_size - em).abs() <= em * EVEN_EM)
}

/// Whether the number `spans[i]` and the text `beside` it are a line of the body: set in the size
/// and the font most of the page's text is, close over or under a line of that text, the number no
/// further out than its lines reach. A running foot is mostly set apart, in a size or a face of its
/// own, and a number in the side margin stands out of the text.
fn is_body_line(spans: &[TextSpan], i: usize, beside: &[usize]) -> bool {
    /// The furthest, in ems, the next line of the body is.
    const NEAR_EM: f32 = 2.5;

    let em = spans[i].font_size;
    let Some(font) = beside.first().map(|&j| &spans[j].font_name) else {
        return false;
    };
    let same = |s: &TextSpan| (s.font_size - em).abs() <= em * 0.03 && s.font_name == *font;
    if !beside.iter().all(|&j| same(&spans[j])) {
        return false;
    }
    let mut nearest = f32::MAX;
    let (mut alike, mut all) = (0, 0);
    let (mut left, mut right) = (f32::MAX, f32::MIN);
    for s in spans {
        let letters = s.text.chars().filter(|c| !c.is_whitespace()).count();
        all += letters;
        if letters > 0 && same(s) {
            alike += letters;
            if (s.y - spans[i].y).abs() > em * LEVEL_EM {
                let (l, r) = s.ink_extent();
                left = left.min(l);
                right = right.max(r);
                nearest = nearest.min((s.y - spans[i].y).abs());
            }
        }
    }
    let (l, r) = spans[i].ink_extent();
    alike * 2 > all && nearest <= em * NEAR_EM && l >= left - em && r <= right + em
}

/// Take out of `leaves` the numbers with text on their line that no other page confirms as page
/// numbers, and count them among the figures of tables' `rows`.
///
/// `Total  1740` is set as `Annual Report  17` is, and one page does not tell the value from the
/// page number. The pages of a document do: its page number is the page's place in the document,
/// or counts on from the pages near it. A document of one page has its own lines alone to go by:
/// a line at its foot set as the two over it are, and as far from them as they are from each
/// other, is one more of them. A number without a word on its line says nothing else than a page number
/// would, and is one by its place.
fn keep_values(
    spans: &[TextSpan],
    leaves: &mut [bool],
    rows: &mut [bool],
    page_box: super::backend::PageBox,
    numbering: Option<&Numbering>,
) {
    if !leaves.contains(&true) {
        return;
    }
    let numbers = page_numbers(spans);
    for i in 0..spans.len() {
        let Some((_, text)) = numbers[i].as_ref().filter(|_| leaves[i]) else {
            continue;
        };
        let beside = beside_number(spans, &numbers, i);
        if beside.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let value = match numbering {
            None => is_next_line(spans, i, page_box) || is_body_line(spans, i, &beside),
            Some(numbering) => {
                let only = is_only_number(spans, &numbers, i);
                let folio = text.parse().ok().filter(|_| only).map(|value| Folio {
                    value,
                    place: Place::Up(place_on_page(&spans[i], page_box)),
                });
                !folio.is_some_and(|f: Folio| {
                    f.value == u64::from(numbering.page) || (numbering.count_on)(f, 1)
                })
            }
        };
        if value {
            for j in (0..spans.len()).filter(|&j| numbers[j] == numbers[i]) {
                leaves[j] = false;
                rows[j] = true;
            }
        }
    }
}

/// Take out of `rows` the number of the page's first or last line that the pages near it count on
/// to: a running head set close over a table's figures looks like one more row of it.
fn release_page_numbers(
    spans: &[TextSpan],
    rows: &mut [bool],
    page_box: super::backend::PageBox,
    numbering: &Numbering,
) {
    let numbers = page_numbers(spans);
    let written = || spans.iter().filter(|s| !s.text.trim().is_empty());
    let highest = written().map(|s| s.y).fold(f32::MIN, f32::max);
    let lowest = written().map(|s| s.y).fold(f32::MAX, f32::min);
    for i in 0..spans.len() {
        let Some((_, text)) = numbers[i].as_ref().filter(|_| rows[i]) else {
            continue;
        };
        let place = place_on_page(&spans[i], page_box);
        let level = spans[i].font_size * LEVEL_EM;
        let outermost = place <= FOOTER_SHARE && spans[i].y <= lowest + level
            || place >= 1.0 - HEADER_SHARE && spans[i].y >= highest - level;
        let only = || is_only_number(spans, &numbers, i);
        let Some(value) = text.parse().ok().filter(|_| outermost && only()) else {
            continue;
        };
        let folio = Folio {
            value,
            place: Place::Up(place),
        };
        if (numbering.count_on)(folio, 2) {
            for j in (0..spans.len()).filter(|&j| numbers[j] == numbers[i]) {
                rows[j] = false;
            }
        }
    }
}

/// Take the spans that leave out of `spans`, and out of `rows` with them, and say which numbers
/// they were in `omitted`.
fn omit(
    spans: &mut Vec<TextSpan>,
    rows: &mut Vec<bool>,
    leaves: &[bool],
    omitted: &mut Vec<Omitted>,
) {
    if !leaves.contains(&true) {
        return;
    }
    let numbers = page_numbers(spans);
    let mut told = std::collections::HashSet::new();
    for i in (0..spans.len()).filter(|&i| leaves[i]) {
        let Some((stretch, text)) = &numbers[i] else {
            continue; // An empty span.
        };
        if !told.insert(*stretch) {
            continue;
        }
        let beside = beside_number(spans, &numbers, i);
        omitted.push(Omitted {
            number: OmittedPageNumber {
                text: text.clone(),
                line: stretch_text(spans, &beside),
            },
            pieces: (0..spans.len())
                .filter(|&j| numbers[j] == numbers[i])
                .map(|j| (spans[j].x, spans[j].y))
                .collect(),
            in_cell: false,
        });
    }
    let keep: Vec<bool> = leaves.iter().map(|&l| !l).collect();
    retain_marked(spans, &keep);
    retain_marked(rows, &keep);
}

/// Take a page's numbers out of its text.
///
/// Removes spans in the top/bottom margin that contain only numbers or short
/// page-number patterns (e.g. "- 3 -", "Page 5", "2 / 10"). A figure of a table's row is kept
/// wherever the row stands ([`figures_of_rows`]), and so is a value beside its label where other
/// pages can tell it from a page number ([`keep_values`]).
fn filter_header_footer_spans(
    spans: &mut Vec<TextSpan>,
    page_box: super::backend::PageBox,
    numbering: Option<&Numbering>,
) -> Vec<Omitted> {
    let page_height = page_box.height();
    let mut omitted = Vec::new();
    if spans.is_empty() || page_height <= 0.0 {
        return omitted;
    }

    // Define margin regions: top/bottom 5% of page height.
    // PDF Y axis is bottom-up, measured from the page box's lower edge.
    let margin = page_height * 0.05;
    let top_threshold = page_box.ury - margin; // Near the top edge
    let bottom_threshold = page_box.lly + margin; // Near the bottom edge
    let in_header = |s: &TextSpan| s.y >= top_threshold;
    let in_footer = |s: &TextSpan| s.y <= bottom_threshold;

    let mut rows = figures_of_rows(spans, page_box);
    if let Some(numbering) = numbering {
        release_page_numbers(spans, &mut rows, page_box, numbering);
    }
    let numbers = page_numbers(spans);
    let mut leaves: Vec<bool> = (0..spans.len())
        .map(|i| (in_header(&spans[i]) || in_footer(&spans[i])) && numbers[i].is_some() && !rows[i])
        .collect();
    keep_values(spans, &mut leaves, &mut rows, page_box, numbering);
    // Whether the page's number stood at its very top, and at its very bottom.
    let mut found = (false, false);
    for (s, leaves) in spans.iter().zip(&mut leaves) {
        found.0 |= *leaves && in_header(s);
        found.1 |= *leaves && in_footer(s);
        // Neither an empty span nor a bare page number.
        *leaves |= (in_header(s) || in_footer(s)) && s.text.trim().is_empty();
    }
    omit(spans, &mut rows, &leaves, &mut omitted);

    let keep = folio_lines(spans, &rows, page_box, found);
    let mut leaves: Vec<bool> = keep.iter().map(|&k| !k).collect();
    keep_values(spans, &mut leaves, &mut rows, page_box, numbering);
    omit(spans, &mut rows, &leaves, &mut omitted);

    let mut leaves = side_margin_numbers(spans, &rows, page_box);
    keep_values(spans, &mut leaves, &mut rows, page_box, numbering);
    omit(spans, &mut rows, &leaves, &mut omitted);
    omitted
}

/// How far, as a share of the page height, a running head or a running foot may sit from the
/// top and the bottom edge.
const RUNNING_BAND_SHARE: f32 = 0.08;

/// How far, in lines of its own size, a running head stands clear of the body under it.
const RUNNING_GAP_EM: f32 = 1.8;

/// A running head set this much smaller than the body is one whatever its distance.
const RUNNING_SMALLER: f32 = 0.92;

/// A running head set at the body's size stands this many lines of its own size clear of it.
const RUNNING_CLEAR_EM: f32 = 2.6;

/// ... and, either way, at most this share of the width of the body's text.
const RUNNING_SHORT_SHARE: f32 = 0.6;

/// Remove a page's running heads and feet -- the lines set in the top or the bottom band of the
/// page, no larger than the body and standing clear of it -- and return how many characters went.
///
/// One page shows no repetition, so the judgement is its own layout: where the line is, how it is
/// set against the body, how long it is. A line is kept when it could be content: larger than the
/// body (a title), not clear of the body (a table's first row at the top, text on a page of narrow
/// margins), as long as a line of the body (the first line of a paragraph that starts the page), or
/// a footnote at the foot (it opens with a number or a mark). Measured on a page-at-a-time
/// benchmark this is right far more often than wrong, and on documents whose reference keeps the
/// running heads it is wrong often enough that it is an option, not a default.
fn remove_running_lines(spans: &mut Vec<TextSpan>, page_box: super::backend::PageBox) -> u32 {
    let height = page_box.height();
    if spans.len() < 6 || height <= 0.0 {
        return 0;
    }
    let chars = |spans: &[TextSpan]| {
        spans
            .iter()
            .flat_map(|span| span.text.chars())
            .filter(|c| !c.is_whitespace())
            .count()
    };
    let before = chars(spans);
    if before == 0 {
        return 0;
    }
    let mut sized: Vec<(f32, usize)> = spans
        .iter()
        .map(|s| {
            (
                s.font_size,
                s.text.chars().filter(|c| !c.is_whitespace()).count(),
            )
        })
        .collect();
    sized.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut seen = 0;
    let mut body = sized[0].0;
    for (size, n) in &sized {
        seen += n;
        if seen * 2 >= before {
            body = *size;
            break;
        }
    }
    let top = page_box.ury - height * RUNNING_BAND_SHARE;
    let bottom = page_box.lly + height * RUNNING_BAND_SHARE;
    let content: Vec<&TextSpan> = spans.iter().filter(|s| s.y < top && s.y > bottom).collect();
    if content.len() < 4 {
        return 0;
    }
    let highest = content.iter().map(|s| s.y).fold(f32::MIN, f32::max);
    let lowest = content.iter().map(|s| s.y).fold(f32::MAX, f32::min);
    let left = content
        .iter()
        .map(|s| s.ink_extent().0)
        .fold(f32::MAX, f32::min);
    let right = content
        .iter()
        .map(|s| s.ink_extent().1)
        .fold(f32::MIN, f32::max);
    let furniture = |s: &TextSpan| {
        if s.direction != TextSpan::LEFT_TO_RIGHT
            || s.font_size > body * 1.1
            || s.text.trim().is_empty()
        {
            return false;
        }
        let (gap, foot) = if s.y >= top {
            (s.y - highest, false)
        } else if s.y <= bottom {
            (lowest - s.y, true)
        } else {
            return false;
        };
        if foot && opens_like_a_footnote(&s.text) {
            return false;
        }
        let (x0, x1) = s.ink_extent();
        gap >= s.font_size * RUNNING_GAP_EM
            && x1 - x0 <= (right - left) * RUNNING_SHORT_SHARE
            && (s.font_size <= body * RUNNING_SMALLER || gap >= s.font_size * RUNNING_CLEAR_EM)
    };
    spans.retain(|s| !furniture(s));
    u32::try_from(before - chars(spans)).unwrap_or(u32::MAX)
}

/// Whether a line opens as a footnote does: a number or a mark, then its text.
fn opens_like_a_footnote(text: &str) -> bool {
    let text = text.trim_start();
    let mark: String = text
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '*' | '†' | '‡' | '§' | '¹' | '²' | '³'))
        .collect();
    !mark.is_empty()
        && text[mark.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace() || c == '.' || c == ')')
}

/// How far, as a share of the page height, a page number may sit from the bottom and the top
/// edge — a page's own margins, which are wider than the 5% `filter_header_footer_spans`
/// takes unconditionally.
const FOOTER_SHARE: f32 = 0.15;
const HEADER_SHARE: f32 = 0.10;

/// Which of `spans` stay when a bare page number goes that is the page's last line (or first),
/// alone on its baseline, within the page's own margins.
///
/// Nearer the edge than 5% a bare number is taken for a page number unconditionally. Further
/// in, a number alone could be a value — the last row of a table, a chart's tick — so it is
/// one only where a page number is: below (or above) all other text on the page, with nothing
/// beside it, not in a table's row, and where the edge itself held none (`found`, at the top and
/// at the bottom).
fn folio_lines(
    spans: &[TextSpan],
    rows: &[bool],
    page_box: super::backend::PageBox,
    found: (bool, bool),
) -> Vec<bool> {
    let mut keep = vec![true; spans.len()];
    let height = page_box.height();
    if spans.len() < 2 || height <= 0.0 {
        return keep;
    }
    let numbers = page_numbers(spans);
    // Alone on its baseline, or set apart from what shares it — a running footer's title at
    // one side and the folio at the other — with no other number there, as a table row would
    // have.
    let width = page_box.width();
    let alone = |i: usize| {
        let s = &spans[i];
        let (x0, x1) = s.ink_extent();
        spans.iter().enumerate().all(|(j, o)| {
            if j == i || (o.y - s.y).abs() > s.font_size.max(o.font_size) * 0.5 {
                return true;
            }
            let (o0, o1) = o.ink_extent();
            let gap = (o0 - x1).max(x0 - o1);
            // A piece of the number itself, as each word of `Page 8 of 13` may be.
            if numbers[i].is_some() && numbers[j] == numbers[i] {
                return true;
            }
            numbers[j].is_none() && gap >= width * 0.15
        })
    };
    for (i, s) in spans.iter().enumerate() {
        if numbers[i].is_none() || rows[i] || !alone(i) {
            continue;
        }
        // What is on other lines; what shares the folio's baseline was judged by `alone`.
        let others = spans
            .iter()
            .enumerate()
            .filter(|&(j, o)| j != i && (o.y - s.y).abs() > s.font_size.max(o.font_size) * 0.5);
        let in_footer = !found.1
            && s.y <= page_box.lly + height * FOOTER_SHARE
            && others.clone().all(|(_, o)| o.y > s.y);
        let in_header = !found.0
            && s.y >= page_box.ury - height * HEADER_SHARE
            && others.clone().all(|(_, o)| o.y < s.y);
        keep[i] = !in_footer && !in_header;
    }
    keep
}

/// How far, as a share of the page width, the side margins reach in from the page edges.
const SIDE_MARGIN_SHARE: f32 = 0.15;

/// Which of `spans` are page numbers set in a side margin — beside the text rather than above or below
/// it, as books and reports with a thumb tab or an outer-edge folio do.
///
/// Such a number often shares a baseline with a body line, which then reads it as a word:
/// `국내 46 경제는`. A run is taken for one when it is a bare page number lying in a side
/// margin entirely outside the horizontal extent of the page's other text, at least an em
/// clear of it, and set no larger than that text. Two things that look alike are kept: a
/// section number hanging in the margin beside its heading (its baseline holds bold or larger
/// text), and line numbers (more than two numbers down one margin). So are the numbers of a
/// contents list, however short ([`contents_numbers`]), and the figures of a table's column.
fn side_margin_numbers(
    spans: &[TextSpan],
    rows: &[bool],
    page_box: super::backend::PageBox,
) -> Vec<bool> {
    let none = vec![false; spans.len()];
    let width = page_box.urx - page_box.llx;
    if spans.len() < 2 || width <= 0.0 {
        return none;
    }
    let extent = |s: &TextSpan| {
        let w = if s.width > 0.0 {
            s.width
        } else {
            estimate_text_width(s.text.trim(), s.font_size)
        };
        (s.x, s.x + w)
    };
    let is_number: Vec<bool> = page_numbers(spans)
        .iter()
        .map(|n| {
            n.as_ref()
                .is_some_and(|(_, n)| n.len() <= 4 || !n.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    let text: Vec<&TextSpan> = spans
        .iter()
        .zip(&is_number)
        .filter(|(_, &number)| !number)
        .map(|(s, _)| s)
        .collect();
    if text.is_empty() {
        return none;
    }
    let left = text.iter().map(|s| extent(s).0).fold(f32::MAX, f32::min);
    let right = text.iter().map(|s| extent(s).1).fold(f32::MIN, f32::max);
    // Numbers aside: a table of small figures, a run each, is not what the page is set in.
    let figures = |s: &&TextSpan| s.text.trim().bytes().all(|b| b.is_ascii_digit());
    let mut sizes: Vec<f32> = text
        .iter()
        .filter(|s| !figures(s))
        .map(|s| s.font_size)
        .collect();
    sizes.sort_by(f32::total_cmp);
    let Some(&body) = sizes.get(sizes.len() / 2) else {
        return none;
    };

    // -1 for the left margin, 1 for the right, 0 for neither.
    let side = |s: &TextSpan, number: bool| -> i8 {
        if !number || s.font_size > body * 1.05 {
            return 0;
        }
        let (x0, x1) = extent(s);
        let em = s.font_size;
        if x1 <= page_box.llx + width * SIDE_MARGIN_SHARE && x1 + em <= left {
            -1
        } else if x0 >= page_box.urx - width * SIDE_MARGIN_SHARE && x0 >= right + em {
            1
        } else {
            0
        }
    };
    let beside_a_heading = |s: &TextSpan| {
        text.iter().any(|t| {
            (t.y - s.y).abs() <= t.font_size.max(s.font_size) * 0.3
                && (t.is_bold || t.font_size > body * 1.1)
        })
    };
    let pieces = pieces(spans);
    let entries: Vec<usize> = contents_numbers(&pieces)
        .into_iter()
        .flat_map(|(_, number)| number.of.iter().copied())
        .collect();
    let sides: Vec<i8> = spans
        .iter()
        .zip(&is_number)
        .enumerate()
        .map(|(i, (s, &number))| match side(s, number) {
            0 => 0,
            _ if beside_a_heading(s) || entries.contains(&i) => 0,
            d => d,
        })
        .collect();
    // How many numbers stand down a margin; one drawn in pieces is one.
    let down = |d: i8| {
        let mut baselines: Vec<f32> = spans
            .iter()
            .zip(&sides)
            .filter(|(_, &side)| side == d)
            .map(|(s, _)| s.y)
            .collect();
        baselines.sort_by(f32::total_cmp);
        baselines.dedup_by(|a, b| (*a - *b).abs() <= body * 0.3);
        baselines.len()
    };
    let (left_count, right_count) = (down(-1), down(1));
    // A page number stands in the margin. What ends within the text's own block -- its margin on
    // the right as wide as the one on the left -- beside words of its line is their value, but for
    // the lines at the page's head and foot, which are set to the block's width as well.
    let numbers = page_numbers(spans);
    let in_block = |i: usize| {
        let place = place_on_page(&spans[i], page_box);
        place > FOOTER_SHARE
            && place < 1.0 - HEADER_SHARE
            && extent(&spans[i]).1
                <= page_box.urx - (left - page_box.llx) + spans[i].font_size * 0.5
            && !beside_number(spans, &numbers, i).is_empty()
    };
    sides
        .iter()
        .enumerate()
        .map(|(i, &d)| {
            !rows[i] && (d == -1 && left_count <= 2 || d == 1 && right_count <= 2 && !in_block(i))
        })
        .collect()
}

/// Return `true` if `text` matches a common page-number decoration pattern.
///
/// Recognised patterns:
/// - `"- N -"` / `"– N –"` / `"— N —"` (hyphen/dash-surrounded numbers)
/// - `"N / M"` or `"N of M"` (which of how many)
/// - either of `N` and those after the word for a page: `"Page N"`, `"Page N of M"`,
///   `"Seite N von M"`
fn is_page_number_pattern(text: &str) -> bool {
    let text = text.trim();

    // Pattern: "- N -" or "– N –" or "— N —"
    for dash in &DASHES {
        let dash_str = dash.to_string();
        if let Some(inner) = text.strip_prefix(dash_str.as_str()) {
            if let Some(inner) = inner.trim().strip_suffix(dash_str.as_str()) {
                if inner.trim().chars().all(|c| c.is_ascii_digit()) {
                    return true;
                }
            }
        }
    }

    let number = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let after_word = text
        .split_once(char::is_whitespace)
        .and_then(|(word, rest)| {
            let word = word.to_lowercase();
            matches!(&*word, "page" | "seite" | "p\u{e1}gina" | "pagina").then(|| rest.trim())
        });
    if after_word.is_some_and(number) {
        return true;
    }

    let counted = after_word.unwrap_or(text);
    if let Some((n, m)) = counted.split_once('/') {
        return number(n.trim()) && number(m.trim());
    }
    let words: Vec<&str> = counted.split_whitespace().collect();
    matches!(words[..], [n, "of" | "von" | "de" | "di" | "sur", m] if number(n) && number(m))
}

#[cfg(test)]
mod page_number_tests {
    use super::is_page_number_pattern;

    #[test]
    fn a_page_number_may_say_page_and_of_how_many() {
        for text in [
            "Page 8 of 13",
            "page 3 / 4",
            "Page 3/4",
            "PAGE 7",
            "8 of 13",
            "3 / 4",
            "- 5 -",
            "Seite 2 von 9",
            "P\u{e1}gina 2 de 9",
            "Pagina 2 di 9",
            "Page 2 sur 9",
        ] {
            assert!(is_page_number_pattern(text), "{text}");
        }
        for text in [
            "Page",
            "Page of 13",
            "Page 8 of",
            "Page 8 of 13 pages read",
            "Pages 8",
            "8 von",
            "Page 13 of 1\u{2013}15",
            "Homepage 8",
            "2 die 9",
            "",
        ] {
            assert!(!is_page_number_pattern(text), "{text}");
        }
    }
}

/// Font information.
#[derive(Debug, Clone)]
struct FontInfo {
    name: String,
    /// The font declares itself bold, whatever its name says.
    bold: bool,
    /// The font declares itself italic, whatever its name says.
    italic: bool,
    /// Every glyph of the font has the same width (see [`super::backend::BackendFontInfo`]).
    fixed_pitch: bool,
}

/// The text-related parameters of the graphics state (ISO 32000-1 §9.3).
#[derive(Debug, Clone, Default)]
struct TextState {
    /// Font resource name as `Tf` names it (the key into the page's `/Font`).
    font_resource: Vec<u8>,
    /// The font's base name, for bold/italic detection.
    font: String,
    /// The font declares itself bold (descriptor or program), whatever its name says.
    font_bold: bool,
    /// The font declares itself italic (descriptor), whatever its name says.
    font_italic: bool,
    /// The font declares every glyph the same width.
    font_fixed_pitch: bool,
    /// The rest of the text state.
    params: super::text_state::TextParams,
}

/// Where a text run can paint, in page space: from its origin to where it left the text
/// position (`end`, when its glyph widths are known), and from its descent below the baseline
/// to a full font size above it. It decides only whether the run can be visible at all.
fn run_bounds(origin: (f32, f32), end: Option<(f32, f32)>, size: f32) -> Bounds {
    let size = size.abs();
    let b = Bounds::around([origin, end.unwrap_or(origin)]).expect("at least one point");
    Bounds {
        y0: b.y0 - size * 0.3,
        y1: b.y1 + size,
        ..b
    }
}

/// Mark the runs a strike-out annotation covers: a run whose ink, at half its size above the
/// baseline, lies at least half inside one of `areas` across.
///
/// The annotation is the document stating the strike-out (ISO 32000-1 §12.5.6.10), so it is read
/// before the drawn rules [`mark_struck_runs`] infers one from. A run is marked whole, as a run
/// is the unit of style here.
fn mark_annotated_strike_outs(spans: &mut [TextSpan], areas: &[super::backend::PageBox]) {
    if areas.is_empty() {
        return;
    }
    for span in spans.iter_mut().filter(|s| !s.is_rotated()) {
        let (left, right) = span.ink_extent();
        if right <= left {
            continue;
        }
        let middle = span.y + span.font_size.abs() / 2.0;
        span.is_struck |= areas.iter().any(|a| {
            let covered = right.min(a.urx) - left.max(a.llx);
            (a.lly..=a.ury).contains(&middle) && covered >= (right - left) / 2.0
        });
    }
}

/// Mark the runs a horizontal rule is struck through: one between a sixth and a half of their
/// size above their baseline (under the x-height's top, over an underline's place) that crosses
/// their ink by more than a fifth of an em, starts with it and ends with it or with the advance
/// of the last run's trailing space, to within a fifth of an em, and crosses no gap wider than a
/// column gap. A rule that runs on past the text it crosses -- a chart's line through a data label,
/// a figure's frame -- strikes nothing.
fn mark_struck_runs(spans: &mut [TextSpan], lines: &[super::vector_graphics::GraphicsLine]) {
    for line in lines
        .iter()
        .filter(|l| l.ruled && (l.y0 - l.y1).abs() <= 0.5)
    {
        let (x0, x1, y) = (
            line.x0.min(line.x1),
            line.x0.max(line.x1),
            (line.y0 + line.y1) / 2.0,
        );
        let mut crossed: Vec<(usize, f32, f32, f32, f32)> = spans
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_rotated())
            .filter_map(|(i, s)| {
                let size = s.font_size.abs();
                let rise = y - s.y;
                if !(size / 6.0..=size / 2.0).contains(&rise) {
                    return None;
                }
                let (left, right) = s.ink_extent();
                let slack = size * 0.2;
                (right > left && left < x1 - slack && right > x0 + slack).then_some((
                    i,
                    left,
                    right,
                    right.max(s.x + s.width),
                    size,
                ))
            })
            .collect();
        crossed.sort_by(|a, b| a.1.total_cmp(&b.1));
        let Some(&(_, start, ..)) = crossed.first() else {
            continue;
        };
        let size = crossed.iter().map(|c| c.4).fold(0.0, f32::max);
        let (mut end, mut advance_end) = (start, start);
        let mut unbroken = true;
        for &(_, left, right, advance, _) in &crossed {
            unbroken &= left - end <= size * COLUMN_GAP_EM;
            if right > end {
                (end, advance_end) = (right, advance);
            }
        }
        let slack = size * 0.2;
        let ends_with_run = (end - x1).abs() <= slack || (advance_end - x1).abs() <= slack;
        if unbroken && (start - x0).abs() <= slack && ends_with_run {
            for &(i, ..) in &crossed {
                spans[i].is_struck = true;
            }
        }
    }
}

/// The bounding box, in page space, of the unit square mapped through `ctm` — where an
/// image paint lands.
fn unit_square_on_page(ctm: &[f32; 6]) -> Bounds {
    let corners =
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(x, y)| apply_ctm(ctm, x, y));
    Bounds::around(corners).expect("four corners")
}

/// The area covered by the union of `rects`, exact for any number of them: a sweep along x
/// over their left and right edges, with the length of y they cover kept in a segment tree
/// over their distinct y edges, in O(n log n).
fn union_area(rects: &[Bounds]) -> f64 {
    let rects: Vec<&Bounds> = rects
        .iter()
        .filter(|r| r.x1 > r.x0 && r.y1 > r.y0)
        .collect();
    let mut ys: Vec<f32> = rects.iter().flat_map(|r| [r.y0, r.y1]).collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup();
    let mut edges: Vec<(f32, i32, usize, usize)> = rects
        .iter()
        .flat_map(|r| {
            let lo = ys.partition_point(|&y| y < r.y0);
            let hi = ys.partition_point(|&y| y < r.y1);
            [(r.x0, 1, lo, hi), (r.x1, -1, lo, hi)]
        })
        .collect();
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut covered = CoveredLength::new(&ys);
    let mut area = 0.0f64;
    let mut last = edges.first().map_or(0.0, |edge| edge.0);
    for (x, step, lo, hi) in edges {
        let length = covered.length();
        if length > 0.0 && x > last {
            area += length * f64::from(x - last);
        }
        covered.add(lo, hi, step);
        last = x;
    }
    area
}

/// The length of y covered by the rectangles open at a point of the sweep: a segment tree
/// over the intervals between consecutive edges of `ys`, each node holding how many
/// rectangles span all of its interval and how much of it is covered.
struct CoveredLength<'a> {
    ys: &'a [f32],
    spanning: Vec<i32>,
    covered: Vec<f64>,
}

impl<'a> CoveredLength<'a> {
    fn new(ys: &'a [f32]) -> Self {
        let nodes = 4 * ys.len();
        Self {
            ys,
            spanning: vec![0; nodes],
            covered: vec![0.0; nodes],
        }
    }

    fn length(&self) -> f64 {
        self.covered[1]
    }

    /// Opens (`step` 1) or closes (`step` -1) a rectangle spanning `ys[lo]` to `ys[hi]`.
    fn add(&mut self, lo: usize, hi: usize, step: i32) {
        self.update(1, (0, self.ys.len() - 1), (lo, hi), step);
    }

    fn update(&mut self, node: usize, (l, r): (usize, usize), (lo, hi): (usize, usize), step: i32) {
        if hi <= l || r <= lo {
            return;
        }
        if lo <= l && r <= hi {
            self.spanning[node] += step;
        } else {
            let mid = (l + r) / 2;
            self.update(2 * node, (l, mid), (lo, hi), step);
            self.update(2 * node + 1, (mid, r), (lo, hi), step);
        }
        self.covered[node] = if self.spanning[node] > 0 {
            f64::from(self.ys[r] - self.ys[l])
        } else if r - l > 1 {
            self.covered[2 * node] + self.covered[2 * node + 1]
        } else {
            0.0
        };
    }
}

/// Whether text set with text matrix `tm` under `ctm` runs left to right along a
/// horizontal baseline — within about five degrees, as text set on a horizontal line is.
/// The text-space x axis in device space, as a unit vector: the direction a run's baseline
/// runs on the page. Left to right when the matrices leave no direction to take.
fn baseline_direction(tm: &[f32; 6], ctm: &[f32; 6]) -> [f32; 2] {
    let dx = tm[0] * ctm[0] + tm[1] * ctm[2];
    let dy = tm[0] * ctm[1] + tm[1] * ctm[3];
    let length = dx.hypot(dy);
    if length > f32::EPSILON {
        [dx / length, dy / length]
    } else {
        TextSpan::LEFT_TO_RIGHT
    }
}

/// The runs set along a baseline that is not horizontal, joined along it, each line one span.
///
/// Every reader of spans groups them into lines left to right, by their baselines' height. A
/// run turned to read up the page has no such baseline: a chart's date labels drawn a few
/// glyphs at a time (`0`, `1/`, `201`, `9`) were taken as text on as many lines as they had
/// pieces -- every label's `0` on one line, every `201` on the next. The pieces of each
/// rotated line are joined here, in reading order along their own baseline, with a space
/// where they stand a word space apart, and the line is placed by the box it covers on the
/// page: `x` and `width` are its horizontal extent and `y` is where the reading starts, so a
/// row of labels turned the same way reads left to right like any line. Runs of one direction
/// are one line when their baselines are within a third of a font size of each other and
/// they follow closer than [`COLUMN_GAP_EM`] -- further apart they are separate pieces of text,
/// like the labels of neighbouring cells of a table set turned on the page.
pub(crate) fn join_rotated_runs(spans: Vec<TextSpan>) -> Vec<TextSpan> {
    let (rotated, mut out): (Vec<TextSpan>, Vec<TextSpan>) =
        spans.into_iter().partition(TextSpan::is_rotated);
    if rotated.is_empty() {
        return out;
    }
    let along = |s: &TextSpan| s.x * s.direction[0] + s.y * s.direction[1];
    let across = |s: &TextSpan| s.y * s.direction[0] - s.x * s.direction[1];

    let mut by_direction: Vec<Vec<TextSpan>> = Vec::new();
    for span in rotated {
        let same = by_direction.iter_mut().find(|group| {
            let d = group[0].direction;
            d[0] * span.direction[0] + d[1] * span.direction[1] > 0.999
        });
        match same {
            Some(group) => group.push(span),
            None => by_direction.push(vec![span]),
        }
    }
    for mut group in by_direction {
        group.sort_by(|a, b| across(a).total_cmp(&across(b)));
        let mut lines: Vec<Vec<TextSpan>> = Vec::new();
        for span in group {
            match lines.last_mut() {
                Some(line)
                    if (across(&span) - across(&line[0])).abs()
                        <= span.font_size.min(line[0].font_size) * 0.3 =>
                {
                    line.push(span)
                }
                _ => lines.push(vec![span]),
            }
        }
        for mut line in lines {
            line.sort_by(|a, b| along(a).total_cmp(&along(b)));
            let mut run: Option<TextSpan> = None;
            for span in line {
                let Some(current) = run.as_mut() else {
                    run = Some(span);
                    continue;
                };
                let size = current.font_size.max(span.font_size);
                let gap = along(&span) - (along(current) + current.width);
                if gap >= size * COLUMN_GAP_EM {
                    out.extend(run.replace(span).map(placed_on_page));
                    continue;
                }
                if gap > size * SPACE_EM * 0.6
                    && !current.text.ends_with(char::is_whitespace)
                    && !span.text.starts_with(char::is_whitespace)
                {
                    current.text.push(' ');
                }
                current.append_span_text(&span);
                current.width = (along(&span) + span.width - along(current)).max(current.width);
                current.width_measured &= span.width_measured;
                current.is_bold &= span.is_bold;
                current.is_italic &= span.is_italic;
            }
            out.extend(run.map(placed_on_page));
        }
    }
    out
}

/// A rotated line placed by the box it covers on the page: from where its reading starts, a
/// font size of glyphs high on the side its glyphs stand, along its baseline for `width`.
fn placed_on_page(mut line: TextSpan) -> TextSpan {
    let [dx, dy] = line.direction;
    // Glyphs stand on the baseline's left as the line reads: the text-space y axis, whose
    // horizontal part is `-dy`.
    let up = -dy;
    let (length, height) = (line.width, line.font_size);
    let xs = [
        line.x,
        line.x + dx * length,
        line.x + up * height,
        line.x + dx * length + up * height,
    ];
    let left = xs.iter().copied().fold(f32::INFINITY, f32::min);
    let right = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    line.x = left;
    line.width = right - left;
    line.ink_width = Some(line.width);
    line
}

fn reads_left_to_right(tm: &[f32; 6], ctm: &[f32; 6]) -> bool {
    // The text-space x axis in device space.
    let dx = tm[0] * ctm[0] + tm[1] * ctm[2];
    let dy = tm[0] * ctm[1] + tm[1] * ctm[3];
    dx > 0.0 && dy.abs() <= dx * 0.0875
}

/// Insert a space into `text` if it doesn't already end with one and the
/// last character is not from a spaceless script (CJK/Japanese).
/// A TJ adjustment at least this wide (thousandths of text space, i.e. of the font size)
/// separates cells, not words ([`COLUMN_GAP_EM`]).
const TJ_CELL_GAP: f32 = COLUMN_GAP_EM * 1000.0;

/// The same between two figures, which no justified line stretches so far: the columns of a table
/// of figures may stand this close.
const TJ_FIGURE_GAP: f32 = 450.0;

/// Whether the adjustment at `at` stands between two figures. A figure may be set in several
/// strings, its glyphs kerned: they are one up to an adjustment as wide as a word space.
fn parts_figures(items: &[PdfValue], at: usize) -> bool {
    const WORD_SPACE: f32 = 200.0;
    let within = |item: &&PdfValue| match item {
        PdfValue::Str(_) => true,
        other => get_number_from_value(other).is_some_and(|n| n.abs() < WORD_SPACE),
    };
    let codes = |item: &PdfValue| match item {
        PdfValue::Str(bytes) => bytes.clone(),
        _ => Vec::new(),
    };
    let mut before: Vec<Vec<u8>> = items[..at]
        .iter()
        .rev()
        .take_while(within)
        .map(codes)
        .collect();
    before.reverse();
    let after: Vec<Vec<u8>> = items[at + 1..]
        .iter()
        .take_while(within)
        .map(codes)
        .collect();
    is_figures(&before.concat()) && is_figures(&after.concat())
}

/// Whether the codes of a string are those of a figure of two digits or more.
fn is_figures(bytes: &[u8]) -> bool {
    let bytes = bytes.trim_ascii();
    let digits = bytes.iter().filter(|b| b.is_ascii_digit()).count();
    digits * 2 >= bytes.len().max(4)
        && bytes
            .iter()
            .all(|b| b.is_ascii_digit() || b".,%$()-".contains(b))
}

/// The parts of a TJ array between its cell gaps — adjustments of at least [`TJ_CELL_GAP`]
/// that follow a drawn string and precede another. Each gap starts the part after it, so
/// that part's lead carries it. Between two figures a gap of [`TJ_FIGURE_GAP`] does.
fn split_at_cell_gaps(items: &[PdfValue]) -> Vec<&[PdfValue]> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut drawn = false;
    for (i, item) in items.iter().enumerate() {
        match item {
            PdfValue::Str(_) => drawn = true,
            PdfValue::Integer(_) | PdfValue::Real(_) => {
                let gap = -get_number_from_value(item).unwrap_or(0.0);
                let more = items[i + 1..]
                    .iter()
                    .any(|later| matches!(later, PdfValue::Str(_)));
                let apart = gap >= TJ_CELL_GAP || (gap >= TJ_FIGURE_GAP && parts_figures(items, i));
                if drawn && more && apart {
                    parts.push(&items[start..i]);
                    start = i;
                    drawn = false;
                }
            }
            _ => {}
        }
    }
    parts.push(&items[start..]);
    parts
}

/// `items` with the spaces before another glyph written as the adjustment that moves as far,
/// `space` thousandths each: all of them, or those between two figures only. Not where the
/// adjustments after a space take its width back. A string is looked into
/// where its codes are of one byte (`one_byte_glyphs`).
fn spaces_as_gaps(
    items: &[PdfValue],
    space: f32,
    all: bool,
    one_byte_glyphs: impl Fn(&[u8]) -> bool,
) -> Vec<PdfValue> {
    let mut pieces: Vec<PdfValue> = Vec::with_capacity(items.len());
    for item in items {
        match item {
            PdfValue::Str(bytes) if bytes.contains(&b' ') && one_byte_glyphs(bytes) => {
                let cut = bytes.chunk_by(|&a, &b| a != b' ' || b == b' ');
                pieces.extend(cut.map(|piece| PdfValue::Str(piece.to_vec())));
            }
            other => pieces.push(other.clone()),
        }
    }
    let mut out = Vec::with_capacity(pieces.len());
    for (i, piece) in pieces.iter().enumerate() {
        let next = pieces[i + 1..].iter().find_map(|later| match later {
            PdfValue::Str(bytes) => Some(bytes),
            _ => None,
        });
        match (piece, next) {
            (PdfValue::Str(bytes), Some(next))
                if bytes.ends_with(b" ") && (all || (is_figures(bytes) && is_figures(next))) =>
            {
                let ink = bytes.len() - bytes.iter().rev().take_while(|&&b| b == b' ').count();
                let gap = space * (bytes.len() - ink) as f32;
                let back: f32 = pieces[i + 1..]
                    .iter()
                    .take_while(|later| !matches!(later, PdfValue::Str(_)))
                    .filter_map(get_number_from_value)
                    .sum();
                if gap - back < TJ_CELL_GAP {
                    out.push(piece.clone());
                    continue;
                }
                if ink > 0 {
                    out.push(PdfValue::Str(bytes[..ink].to_vec()));
                }
                out.push(PdfValue::Real(-gap));
            }
            _ => out.push(piece.clone()),
        }
    }
    out
}

/// Character spacing at least this wide (thousandths of the font size after every glyph) is
/// room between cells, not letters: tracking goes to two ems at most, and a row's cells
/// spread across a table by it stand that far apart.
const TC_CELL_GAP: f32 = 2100.0;

/// Word spacing at least this wide is room between cells: the spaces of a justified line are
/// stretched to two ems and more.
const TW_CELL_GAP: f32 = 3000.0;

/// `items` with each string of several single-byte glyphs (`one_byte_glyphs` says so of its
/// bytes) cut into one string per glyph; anything else is kept as it is.
fn one_glyph_strings(items: &[PdfValue], one_byte_glyphs: impl Fn(&[u8]) -> bool) -> Vec<PdfValue> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            PdfValue::Str(bytes) if bytes.len() > 1 && one_byte_glyphs(bytes) => {
                out.extend(bytes.iter().map(|&b| PdfValue::Str(vec![b])));
            }
            other => out.push(other.clone()),
        }
    }
    out
}

/// The parts of `items` that begin at each string after the first. The adjustments between two
/// strings go to the part of the string after them, as [`split_at_cell_gaps`] does.
fn split_before_each_string(items: &[PdfValue]) -> Vec<&[PdfValue]> {
    let mut parts = Vec::new();
    let mut start = 0;
    // Just after the last string seen: where the next part starts.
    let mut after_string: Option<usize> = None;
    for (i, item) in items.iter().enumerate() {
        if matches!(item, PdfValue::Str(_)) {
            if let Some(boundary) = after_string {
                parts.push(&items[start..boundary]);
                start = boundary;
            }
            after_string = Some(i + 1);
        }
    }
    parts.push(&items[start..]);
    parts
}

struct RunGap {
    span: usize,
    before_len: usize,
    after_from: usize,
    blank_start: f32,
    ink_end: Option<f32>,
    after_origin: (f32, f32),
}

fn split_runs_at_filled_gaps(spans: Vec<TextSpan>, gaps: Vec<RunGap>) -> Vec<TextSpan> {
    if gaps.is_empty() {
        return spans;
    }
    let mut by_height: Vec<usize> = (0..spans.len())
        .filter(|&i| !spans[i].is_rotated())
        .collect();
    by_height.sort_by(|&a, &b| spans[a].y.total_cmp(&spans[b].y));
    let filled: Vec<RunGap> = gaps
        .into_iter()
        .filter(|gap| {
            let run = &spans[gap.span];
            let slack = run.font_size / 10.0;
            let low = by_height.partition_point(|&i| spans[i].y < run.y - slack);
            by_height[low..]
                .iter()
                .take_while(|&&i| spans[i].y <= run.y + slack)
                .any(|&i| {
                    let (left, right) = spans[i].ink_extent();
                    i > gap.span
                        && left >= gap.blank_start - slack
                        && right <= gap.after_origin.0 + slack
                })
        })
        .collect();
    let mut filled = filled.into_iter().peekable();

    let mut out = Vec::with_capacity(spans.len());
    for (i, span) in spans.into_iter().enumerate() {
        let mut rest = span;
        let mut taken = 0;
        while let Some(gap) = filled.next_if(|gap| gap.span == i) {
            let (before, after) = (
                &rest.text[..gap.before_len - taken],
                &rest.text[gap.after_from - taken..],
            );
            if before.trim().is_empty()
                || after.trim().is_empty()
                || gap.blank_start.partial_cmp(&rest.x) != Some(std::cmp::Ordering::Greater)
            {
                continue;
            }
            let (before, after) = (before.to_string(), after.to_string());
            let right = rest.x + rest.width;
            let mut left = rest.clone();
            left.links.clear();
            copy_ranges(&mut left.links, &rest.links, 0..before.len(), 0);
            left.text = before;
            left.width = gap.blank_start - left.x;
            left.ink_width = gap.ink_end.map(|ink| (ink - left.x).clamp(0.0, left.width));
            out.push(left);
            rest.ink_width = rest
                .ink_width
                .map(|ink| (rest.x + ink - gap.after_origin.0).max(0.0));
            let after_from = rest.text.len() - after.len();
            let mut links = Vec::new();
            copy_ranges(&mut links, &rest.links, after_from..rest.text.len(), 0);
            rest.links = links;
            rest.text = after;
            (rest.x, rest.y) = gap.after_origin;
            rest.width = right - rest.x;
            taken = gap.after_from;
        }
        out.push(rest);
    }
    out
}

/// The room between two letters of a word in a run's items, in thousandths of an em: the
/// least room between two consecutive strings or between two glyphs of one string (the
/// character spacing), but never below no room at all unless the character spacing itself is
/// below it.
///
/// A word gap is room well beyond this. Absolute room misreads both ways: letter-spaced type
/// (`Tc` of a fifth of an em) has that much between every two letters, and tightly tracked type
/// (negative `Tc`) can make a word gap narrower than a fixed threshold. Kerning — a negative
/// adjustment inside a word — does not lower it below zero, or every unkerned pair would read
/// as a gap.
fn letter_room(items: &[PdfValue], char_room: f32) -> f32 {
    let mut least = char_room;
    let mut since: Option<f32> = None;
    for item in items {
        match item {
            PdfValue::Str(_) => {
                if let Some(room) = since.take() {
                    least = least.min(room);
                }
                since = Some(char_room);
            }
            PdfValue::Integer(_) | PdfValue::Real(_) => {
                if let Some(room) = since.as_mut() {
                    *room -= get_number_from_value(item).unwrap_or(0.0);
                }
            }
            _ => {}
        }
    }
    least.max(char_room.min(0.0))
}

/// Append the text of one string, with a space wherever the room after a glyph — the character
/// spacing, and the word spacing after a word space (`word_room`) — is a word gap by
/// [`maybe_insert_space_tj`]'s measure. Only when each glyph decoded to one character, so the
/// room after a glyph is the room after its character; otherwise the text goes in as decoded.
fn push_spaced_with_links(
    text: &mut String,
    decoded: &str,
    glyphs: Option<&[super::backend::GlyphAdvance]>,
    char_room: f32,
    word_room: impl Fn(&super::backend::GlyphAdvance) -> f32,
    links: Option<(&mut Vec<TextLink>, &[TextLink])>,
    aligned: bool,
) {
    let mut links = links.filter(|(_, source)| !source.is_empty());
    let chars = decoded.chars().count();
    let Some(glyphs) =
        glyphs.filter(|g| aligned && g.len() == chars && chars > 1 && char_room > 0.0)
    else {
        if let Some((destination, source)) = links {
            copy_ranges(destination, source, 0..decoded.len(), text.len());
        }
        text.push_str(decoded);
        return;
    };
    let mut prev: Option<char> = None;
    for (i, (byte, c)) in decoded.char_indices().enumerate() {
        // Spaced-out punctuation — a contents leader's dots — is a run of marks, not words.
        let between_marks = prev.is_some_and(|p| !p.is_alphanumeric()) && !c.is_alphanumeric();
        if let (Some(before), false) = (i.checked_sub(1).map(|j| &glyphs[j]), between_marks) {
            maybe_insert_space_tj(text, char_room + word_room(before));
        }
        if let Some((destination, source)) = links.as_mut() {
            copy_ranges(destination, source, byte..byte + c.len_utf8(), text.len());
        }
        text.push(c);
        prev = Some(c);
    }
}

/// Insert a space in TJ array based on kerning adjustment, with script-aware thresholds.
///
/// TJ adjustments are in 1/1000 text space units. The threshold for inserting a space
/// varies by script:
/// - Latin: 120 units. Real-world word gaps sit well under the nominal ~250-unit
///   space width of many fonts — EB Garamond body text, for example, spaces words
///   with adjustments of ~167-200, while intra-word kerning and display-header
///   letterspacing stay at or below ~95. 120 splits that gap; the previous 200
///   threshold missed genuine word spaces and concatenated whole sentences.
/// - Hangul (Korean): 500 units (~50% of typical char width 1000)
///   Korean uses word spaces, but kerning between syllables is typically 100-300 units.
/// - CJK (Chinese/Japanese): never insert spaces (handled by is_spaceless_script_char)
fn maybe_insert_space_tj(text: &mut String, adjustment: f32) {
    if text.is_empty() || text.ends_with(' ') || text.ends_with('\u{00A0}') {
        return;
    }

    if let Some(last_char) = text.chars().last() {
        if is_spaceless_script_char(last_char) {
            return;
        }

        let threshold = if is_hangul_char(last_char) {
            500.0
        } else {
            120.0
        };
        if adjustment > threshold {
            text.push(' ');
        }
    }
}

/// Concatenate two PDF transformation matrices (right-multiply: result = a × b).
/// Matrix form: `[a, b, c, d, e, f]` where a point `(x,y)` transforms as
/// `x' = a*x + c*y + e`,  `y' = b*x + d*y + f`.
fn concat_matrix(a: &[f32; 6], b: &[f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

/// What a page's report names the font of the text state by.
fn font_identity(text_state: &TextState) -> String {
    // A font without `/BaseFont` is listed as "Unknown" by the font table; the
    // resource name is the only identity it has.
    if text_state.font.is_empty() || text_state.font == "Unknown" {
        String::from_utf8_lossy(&text_state.font_resource).into_owned()
    } else {
        text_state.font.clone()
    }
}

/// Tally a decoded run that the font decoder discarded.
///
/// The run counts once, whatever its length: the discarded text was never decoded, so its
/// characters are unknown. `codes` adds the codes of the font's string to the font's tally.
///
/// The run is also attributed to the font it was set in, so a consumer can say which
/// font could not be read.
fn note_suppression(
    reason: TextSuppression,
    codes: u32,
    text_state: &TextState,
    suppressed_runs: &mut usize,
    unreadable_fonts: &mut Vec<UnreadableFont>,
) {
    *suppressed_runs += 1;
    let name = font_identity(text_state);
    match unreadable_fonts
        .iter_mut()
        .find(|f| f.reason == reason && f.name == name)
    {
        Some(entry) => {
            entry.runs += 1;
            entry.codes = entry.codes.saturating_add(codes);
        }
        None => unreadable_fonts.push(UnreadableFont {
            name,
            reason,
            runs: 1,
            codes,
        }),
    }
    log::debug!("dropped an unreadable text run: {:?}", reason);
}

/// Tallies characters by whether they show on the page, for [`PageTextLayerSignals`].
///
/// Rendering mode 3 draws nothing. Mode 7 draws nothing either, but adds the glyph
/// outlines to the clipping path, which takes effect at `ET` and lasts until the `Q`
/// that restores the graphics state (ISO 32000-1 §9.3.6, Table 106; §9.4.1). Whatever
/// is painted inside that clip — typically an image — shows only through the glyphs,
/// so the text is visible as the shape of that paint. A mode-7 character therefore
/// counts as invisible until something is painted while its clip is in force.
#[derive(Debug, Default)]
struct PaintTally {
    total: usize,
    invisible: usize,
    /// Mode-7 characters of the open text object; their clip starts at `ET`.
    clip_pending: usize,
    /// Mode-7 characters whose clip is in force and has shown nothing yet.
    clip_armed: usize,
    /// `clip_armed` as each `q` saved it.
    saved: Vec<usize>,
}

impl PaintTally {
    fn text(&mut self, text: &str, render_mode: i64) {
        let chars = text.chars().filter(|c| !c.is_whitespace()).count();
        self.total += chars;
        match render_mode {
            3 => self.invisible += chars,
            7 => {
                self.invisible += chars;
                self.clip_pending += chars;
            }
            // A painting mode paints inside whatever clip is in force.
            _ => self.paint(),
        }
    }

    fn end_text(&mut self) {
        self.clip_armed += std::mem::take(&mut self.clip_pending);
    }

    /// Something was painted: every text clip in force now shows its glyphs.
    fn paint(&mut self) {
        self.invisible -= std::mem::take(&mut self.clip_armed);
        // Outer clips are in force too and have just shown; what `Q` restores must not
        // count them again.
        self.saved.iter_mut().for_each(|armed| *armed = 0);
    }

    fn save(&mut self) {
        self.saved.push(self.clip_armed);
    }

    fn restore(&mut self) {
        // The clip set inside this `q` ends here, still unpainted if it is armed.
        if let Some(armed) = self.saved.pop() {
            self.clip_armed = armed;
        }
    }

    /// `(total, invisible)` non-whitespace characters.
    fn finish(&self) -> (usize, usize) {
        (self.total, self.invisible)
    }
}

/// The CTM after a `cm` operator with operands `cm`.
///
/// `cm` maps the new user space into the *current* one, so the operand matrix is
/// applied first: CTM' = cm × CTM (ISO 32000-1 §8.4.4). The reverse order agrees
/// with it only while the CTM is the identity or a pure scale, which is why it
/// goes unnoticed on simple files — and why a browser-printed page, which opens
/// with a flipped and scaled CTM and then nests `cm` translations, came out with
/// every coordinate far off the page.
pub(crate) fn apply_cm(ctm: &[f32; 6], cm: &[f32; 6]) -> [f32; 6] {
    concat_matrix(cm, ctm)
}

/// Apply a CTM to a user-space point, returning device-space coordinates.
#[inline]
pub(crate) fn apply_ctm(ctm: &[f32; 6], x: f32, y: f32) -> (f32, f32) {
    (
        ctm[0] * x + ctm[2] * y + ctm[4],
        ctm[1] * x + ctm[3] * y + ctm[5],
    )
}

/// Return the scaling factor applied by `ctm` to the Y axis.
/// Used to scale font sizes into device space for layout comparisons.
#[inline]
fn ctm_y_scale(ctm: &[f32; 6]) -> f32 {
    // Y-axis unit vector (0,1) transforms to (ctm[2], ctm[3]).
    (ctm[2] * ctm[2] + ctm[3] * ctm[3]).sqrt().max(0.01)
}

/// What joins line `prev` to the next line `next` of one block: a space, unless the break
/// falls inside a word.
///
/// A space the producer wrote at the break says it is a word boundary. Without one, two
/// characters of a script with no spaces between words (CJK ideographs, kana) join directly,
/// and so does a Hangul syllable after another, or after a digit (a counter or unit written
/// onto its number, `12월`), when the block shows this break is inside a word
/// (`hangul_in_word`, from [`TextBlock::hangul_breaks_in_words`]) — Korean may break a line
/// at any syllable. A particle or an ending at the start of the next line is part of the word
/// above whatever the block shows. Anything else keeps the space: a Latin line's producer rarely writes
/// one, and its words never break without a hyphen.
pub(crate) fn line_join(prev: &str, next: &str, hangul_in_word: bool) -> &'static str {
    if prev.ends_with(char::is_whitespace) || next.starts_with(char::is_whitespace) {
        return " ";
    }
    let (Some(a), Some(b)) = (
        prev.trim_end().chars().last(),
        next.trim_start().chars().next(),
    ) else {
        return " ";
    };
    let spaceless = is_spaceless_script_char(a) && is_spaceless_script_char(b);
    let hangul_word = is_hangul_char(b)
        && (hangul_in_word && (is_hangul_char(a) || a.is_ascii_digit())
            || super::korean_words::starts_with_a_word_part(prev, next));
    if spaceless || hangul_word {
        ""
    } else {
        " "
    }
}

/// What joins two lines of one table cell when the cell's line above is full: [`line_join`],
/// except between two Hangul syllables, which keep the space.
///
/// A cell lists its items one per line as often as it wraps one item over several -- a label
/// column of a form reads `관찰하기` over `느낌 표현하기` -- and a full line ending between two
/// syllables is drawn the same either way: inside a word, or at the end of an item. A number and
/// its counter or unit (`12` over `월`) are never two items, so that break joins; nor is a word
/// and its particle, the halves of a word the page writes whole elsewhere (`words`), or a word and
/// what ends words and starts none.
pub(crate) fn cell_line_join(prev: &str, next: &str, words: &KoreanWords) -> &'static str {
    let joined = line_join(prev, next, true);
    let between_syllables = prev.trim_end().chars().last().is_some_and(is_hangul_char)
        && next.trim_start().chars().next().is_some_and(is_hangul_char);
    if between_syllables && !words.one_word(prev.trim_end(), next.trim_start()) {
        " "
    } else {
        joined
    }
}

/// Check if a character is a Hangul (Korean) syllable or jamo.
pub(crate) fn is_hangul_char(c: char) -> bool {
    let code = c as u32;
    // Hangul Syllables
    (0xAC00..=0xD7AF).contains(&code)
    // Hangul Jamo
    || (0x1100..=0x11FF).contains(&code)
    // Hangul Compatibility Jamo
    || (0x3130..=0x318F).contains(&code)
    // Hangul Jamo Extended-A/B
    || (0xA960..=0xA97F).contains(&code)
    || (0xD7B0..=0xD7FF).contains(&code)
}

/// One XY-Cut block per span: where its ink lies on the page.
///
/// Ink, not advance: a line's trailing space reaches toward the next column, and across a
/// gutter half an em wide that is enough to join a line to the one beside it and read the two
/// columns as a single line set across both.
///
/// And up from the baseline, not down from it: a block's `y` is its top, and a run's letters
/// stand on its baseline ([`TextSpan::top`] to [`TextSpan::bottom`]). A box hung below the
/// baseline is out by most of a line for body text, the same for every line, so it cancelled
/// out — but a title set at 88 pt reached 88 pt under its own baseline, over the first rows of
/// the columns beneath it, and kept them in its band to be read across both columns.
///
/// A run turned on the page keeps the box it had: its `y` is where its reading starts, not a
/// baseline its letters stand on.
pub(crate) fn xycut_blocks(spans: &[TextSpan]) -> Vec<super::xycut::Block> {
    spans
        .iter()
        .map(|s| {
            let (left, right) = s.ink_extent();
            let top = if s.is_rotated() { s.y } else { s.top() };
            super::xycut::Block {
                x: left,
                y: top,
                width: right - left,
                height: s.font_size,
            }
        })
        .collect()
}

/// XY-Cut's gap thresholds for `spans`, scaled to their median font size.
///
/// The unconditional ones are intentionally large so XY-Cut only fires on true
/// multi-column layouts — not on intra-table cell gaps or bulleted list indentation, which
/// previously fragmented pages into dozens of groups on Hancom-produced PDFs.
///
/// A column gutter is far narrower than that, so a narrower channel still splits — but only
/// when text of real width lies on both sides of it (see `XyCutConfig::min_gutter`), which
/// list markers and indents never do. Half an em: a word space is a quarter, and gutters set
/// at two thirds of an em are in print. The same width is how far apart two runs may sit and
/// still be one line, so a floor above the gutter joined the two columns' lines into one and
/// left no gutter to find.
pub(crate) fn xycut_config(spans: &[TextSpan]) -> super::xycut::XyCutConfig {
    let median_font = median_font_size(spans);
    super::xycut::XyCutConfig {
        min_x_gap: (median_font * 5.0).max(60.0),
        min_y_gap: (median_font * 3.0).max(36.0),
        min_gutter: (median_font * 0.5).max(4.0),
    }
}

fn median_font_size(spans: &[TextSpan]) -> f32 {
    if spans.is_empty() {
        return 12.0;
    }
    let mut sizes: Vec<f32> = spans.iter().map(|s| s.font_size).collect();
    sizes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    sizes[sizes.len() / 2]
}

/// Decide whether a space belongs between two adjacent spans on the same line,
/// based on the gap between the previous span's right edge and the current
/// span's left edge. Shared by [`TextLine::text`] and [`TextLine::styled_segments`]
/// so the plain-text and styled-run views of a line always agree on spacing.
/// For CJK characters, no space is inserted between adjacent characters.
pub(crate) fn should_insert_space_between(prev_span: &TextSpan, span: &TextSpan) -> bool {
    // Calculate gap between end of previous span and start of current span
    let prev_end = prev_span.x + prev_span.width;
    let gap = span.x - prev_end;

    // Estimate average character width from current span
    let char_count = span.text.chars().count();
    let avg_char_width = if char_count > 0 && span.width > 0.0 {
        span.width / char_count as f32
    } else {
        span.font_size * 0.5 // Fallback: assume half of font size
    };

    // Gap threshold: if gap is more than 20% of average char width, insert space
    let space_threshold = avg_char_width * 0.2;
    if gap <= space_threshold {
        return false;
    }

    // Don't insert a space between two CJK characters
    let prev_is_cjk = prev_span
        .text
        .chars()
        .last()
        .map(is_spaceless_script_char)
        .unwrap_or(false);
    let curr_is_cjk = span
        .text
        .chars()
        .next()
        .map(is_spaceless_script_char)
        .unwrap_or(false);
    if prev_is_cjk && curr_is_cjk {
        return false;
    }

    // Don't double up when either side already carries whitespace
    let prev_ends_with_space =
        prev_span.text.ends_with(' ') || prev_span.text.ends_with('\u{00A0}');
    let curr_starts_with_space = span.text.starts_with(' ') || span.text.starts_with('\u{00A0}');
    !prev_ends_with_space && !curr_starts_with_space
}

/// Check if character is from a script that doesn't use word spaces.
/// Chinese and Japanese don't use spaces between words, but Korean does.
fn is_spaceless_script_char(c: char) -> bool {
    let code = c as u32;

    // CJK Unified Ideographs (Chinese characters, used in Chinese/Japanese)
    (0x4E00..=0x9FFF).contains(&code)
    // CJK Unified Ideographs Extension A
    || (0x3400..=0x4DBF).contains(&code)
    // CJK Unified Ideographs Extension B-F
    || (0x20000..=0x2A6DF).contains(&code)
    || (0x2A700..=0x2B73F).contains(&code)
    || (0x2B740..=0x2B81F).contains(&code)
    || (0x2B820..=0x2CEAF).contains(&code)
    || (0x2CEB0..=0x2EBEF).contains(&code)
    // Hiragana (Japanese)
    || (0x3040..=0x309F).contains(&code)
    // Katakana (Japanese)
    || (0x30A0..=0x30FF).contains(&code)
    // NOTE: Hangul (Korean) is NOT included - Korean uses word spaces like English
    // CJK Symbols and Punctuation
    || (0x3000..=0x303F).contains(&code)
}

/// Estimate the drawn width of a text run from its characters and font size.
///
/// The PDF text-showing operators don't report an advance width and unpdf does
/// not parse the font's glyph-width tables, so `TextSpan.width` would otherwise
/// stay 0 — which makes XY-Cut treat every span as a zero-width point and split
/// a single-column page on any horizontal gap (e.g. right-aligned dates), and
/// leaves the span-join spacing heuristic with nothing to measure against. A
/// per-script average advance is enough to give layout a plausible bounding box:
/// - CJK ideographs / kana / Hangul syllables: ~1.0 em (full-width)
/// - whitespace: ~0.25 em
/// - everything else (Latin, digits, punctuation): ~0.5 em
pub(super) fn estimate_text_width(text: &str, font_size: f32) -> f32 {
    let ems: f32 = text
        .chars()
        .map(|c| {
            if is_spaceless_script_char(c) || is_hangul_char(c) {
                1.0
            } else if c.is_whitespace() {
                0.25
            } else {
                0.5
            }
        })
        .sum();
    ems * font_size
}

/// Attach an inter-word space to the most recent span.
///
/// Some producers (Word/LibreOffice exports) emit
/// each word as its own `BT … ET` object and put the word gaps in
/// whitespace-only text runs such as `[( )] TJ`. Those runs carry no content of
/// their own, but they are the only in-band evidence of the gap: `span.width`
/// is an estimate and cannot reliably recover it. Append a single space to the
/// preceding run on the same baseline instead of dropping the whitespace run.
///
/// `x` and `measured_width` place the whitespace run itself: when the font's widths
/// are known, the preceding run's extent grows to cover it exactly.
pub(super) fn attach_word_space(
    spans: &mut [TextSpan],
    (x, y): (f32, f32),
    font_size: f32,
    measured_width: Option<f32>,
    direction: [f32; 2],
) {
    let Some(prev) = spans.last_mut() else {
        return;
    };

    // A whitespace run that opens a line is indentation, not a word gap: only
    // join it to a run on the same baseline -- along the direction both read in, so a word
    // space in text turned up the page joins too.
    let [dx, dy] = direction;
    let across = (y - prev.y) * dx - (x - prev.x) * dy;
    if prev.direction != direction || across.abs() > font_size.max(prev.font_size) * 0.3 {
        return;
    }

    // Don't accumulate spaces.
    if prev.text.ends_with(' ') || prev.text.ends_with('\u{00A0}') {
        return;
    }

    prev.text.push(' ');
    // Keep the extent consistent with the appended glyph: measured when both runs
    // were, otherwise estimated (a no-op for unmeasured runs, whose width is 0 until
    // after merging).
    match measured_width {
        Some(width) if prev.width > 0.0 => {
            let along = (x - prev.x) * dx + (y - prev.y) * dy;
            prev.width = prev.width.max(along + width);
        }
        _ if prev.width > 0.0 => {
            prev.width += estimate_text_width(" ", prev.font_size);
        }
        _ => {}
    }
}

/// Fold lines that are really subscripts or superscripts back into the line they belong to.
///
/// A script is set smaller and shifted off the baseline, often by more than the same-line
/// tolerance, so baseline grouping gives it a line of its own — which then becomes a
/// paragraph between two body lines and, for a superscript, comes *before* its own line.
/// `lines` is in reading order (top to bottom), so a script line's owner is one of its
/// two neighbours: the line above for a subscript, the line below for a superscript.
fn attach_script_lines(lines: Vec<TextLine>) -> Vec<TextLine> {
    let mut out: Vec<TextLine> = Vec::with_capacity(lines.len());
    let mut pending = lines.into_iter().peekable();
    while let Some(line) = pending.next() {
        let above = out.last().filter(|owner| is_script_of(&line, owner));
        let below = pending.peek().filter(|owner| is_script_of(&line, owner));
        // Both can qualify only for a script squeezed between two lines; the nearer
        // baseline is the one it was set against.
        let into_above = match (above, below) {
            (Some(a), Some(b)) => (a.y - line.y).abs() <= (b.y - line.y).abs(),
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => {
                out.push(line);
                continue;
            }
        };
        if into_above {
            let owner = out.pop().expect("checked above");
            out.push(owner.with_scripts(line));
        } else {
            let owner = pending.next().expect("checked below");
            out.push(owner.with_scripts(line));
        }
    }
    out
}

/// How a run sits against the text of its line: a script is set no larger than
/// [`SCRIPT_MAX_SIZE`] of the line's size and within [`SCRIPT_MAX_SHIFT`] of its baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScriptShift {
    /// Raised by at least [`SUPERSCRIPT_MIN_RISE`] of the line's size.
    Raised,
    /// Lowered by at least [`SUBSCRIPT_MIN_DROP`] of the line's size.
    Lowered,
    /// Smaller and near the baseline, but not moved off it far enough to be either.
    Level,
}

/// The largest size, as a share of its line's, a script is set at.
pub(crate) const SCRIPT_MAX_SIZE: f32 = 0.9;
/// The farthest, as a share of its line's size, a script is moved off the line's baseline.
pub(crate) const SCRIPT_MAX_SHIFT: f32 = 0.6;
/// The least rise, as a share of its line's size, that makes a superscript.
pub(crate) const SUPERSCRIPT_MIN_RISE: f32 = 1.0 / 7.0;
/// The least drop, as a share of its line's size, that makes a subscript.
pub(crate) const SUBSCRIPT_MIN_DROP: f32 = 1.0 / 10.0;

/// Where text of `size` standing on `y` sits as a script of a line of `owner_size` whose
/// baseline is `owner_y` — `None` when it is no script of it: not set smaller, or moved off
/// the baseline farther than a script is. The one definition both the reading order (which
/// folds a script line into its owner) and the inline styles (which mark it) use.
pub(crate) fn script_shift(
    size: f32,
    y: f32,
    owner_size: f32,
    owner_y: f32,
) -> Option<ScriptShift> {
    if owner_size <= 0.0 || size > owner_size * SCRIPT_MAX_SIZE {
        return None;
    }
    let shift = y - owner_y;
    if shift.abs() > owner_size * SCRIPT_MAX_SHIFT {
        return None;
    }
    Some(if shift >= owner_size * SUPERSCRIPT_MIN_RISE {
        ScriptShift::Raised
    } else if shift <= -owner_size * SUBSCRIPT_MIN_DROP {
        ScriptShift::Lowered
    } else {
        ScriptShift::Level
    })
}

/// Joins right-to-left marks to the letter they are drawn over. Word sets some pairs of Arabic
/// letters as a joined shape and dots: a glyph without a width, moved off the baseline and named as the
/// second letter (`في` is a feh, and the dots of the yeh). It sets vowel signs the same way. On a
/// baseline of their own, they would make a line of their own.
///
/// The mark is drawn right before its letter, which is its place in visual order.
fn join_rtl_marks(spans: Vec<TextSpan>) -> Vec<TextSpan> {
    let mut joined: Vec<TextSpan> = Vec::with_capacity(spans.len());
    for mut span in spans.into_iter().rev() {
        let is_mark =
            span.width_measured && span.width == 0.0 && super::bidi::contains_rtl(&span.text);
        let letter = joined.last_mut().filter(|letter| {
            is_mark
                && !span.is_rotated()
                && !letter.is_rotated()
                && super::bidi::contains_rtl(&letter.text)
                && (letter.x..=letter.x + letter.width).contains(&span.x)
                && (span.y - letter.y).abs() < letter.font_size
        });
        match letter {
            Some(letter) => {
                span.append_span_text(letter);
                letter.text = span.text;
                letter.links = span.links;
            }
            None => joined.push(span),
        }
    }
    joined.reverse();
    joined
}

/// Whether every span of `line` reads as a script of `owner`: set clearly smaller,
/// shifted off `owner`'s baseline by less than a script's usual rise or drop, and sitting
/// beside `owner`'s text rather than over it.
///
/// The last condition is what keeps a genuine small line — a byline under a title, a
/// caption line — its own: it runs *across* its neighbour's text, a script runs *after*
/// a word.
fn is_script_of(line: &TextLine, owner: &TextLine) -> bool {
    let size = owner.font_size;
    if line.spans.is_empty() || owner.spans.is_empty() || size <= 0.0 {
        return false;
    }
    // A script rides its owner's baseline: a line turned on the page has none in common with
    // the text read left to right beside it.
    if line.is_rotated() || owner.is_rotated() {
        return false;
    }
    if !line
        .spans
        .iter()
        .all(|s| script_shift(s.font_size, line.y, size, owner.y).is_some())
    {
        return false;
    }
    let extent = |s: &TextSpan| {
        let width = if s.width > 0.0 {
            s.width
        } else {
            estimate_text_width(&s.text, s.font_size)
        };
        (s.x, s.x + width)
    };
    let left = owner
        .spans
        .iter()
        .map(|s| extent(s).0)
        .fold(f32::MAX, f32::min);
    let right = owner
        .spans
        .iter()
        .map(|s| extent(s).1)
        .fold(f32::MIN, f32::max);
    // Estimated extents are approximate; a sliver of overlap is not "over the text".
    let slack = size * 0.25;
    line.spans.iter().all(|script| {
        let (x0, x1) = extent(script);
        let beside_owner = x0 >= left - size && x0 <= right + size;
        let over_text = owner.spans.iter().any(|s| {
            let (o0, o1) = extent(s);
            x0 < o1 - slack && x1 > o0 + slack
        });
        beside_owner && !over_text
    })
}

impl TextLine {
    /// Whether the line is text turned on the page: every span of it rotated (see
    /// [`join_rotated_runs`]).
    pub(crate) fn is_rotated(&self) -> bool {
        !self.spans.is_empty() && self.spans.iter().all(TextSpan::is_rotated)
    }

    /// This line with `scripts`' spans merged in, keeping this line's baseline.
    fn with_scripts(self, scripts: TextLine) -> TextLine {
        let (y, font_size) = (self.y, self.font_size);
        let mut spans = self.spans;
        spans.extend(scripts.spans);
        let mut merged = TextLine::from_spans(spans);
        merged.y = y;
        merged.font_size = font_size;
        merged
    }
}

/// Put spans in reading order (top to bottom, then left to right) and join the
/// fragments of one run: glyphs a producer drew one operator at a time, so that each
/// span is a stretch of text rather than an accident of how it was drawn.
///
/// Everything that reasons about span positions should see runs, not fragments —
/// line grouping, and table detection before it: a column edge found at the start of
/// a fragment is a boundary in the middle of a word. Applying it twice is harmless;
/// joined runs are no longer fragments.
pub(crate) fn coalesce_runs(mut spans: Vec<TextSpan>) -> Vec<TextSpan> {
    take_in_letter_room(&mut spans);
    space_out_wide_tracking(&mut spans);
    spans.sort_by(|a, b| {
        let y_cmp = b.y.partial_cmp(&a.y).unwrap_or(std::cmp::Ordering::Equal);
        if y_cmp == std::cmp::Ordering::Equal {
            a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            y_cmp
        }
    });
    merge_fragmented_spans(spans)
}

/// Take the room set after each letter of letter-spaced text into the letters' advance.
///
/// A producer that places letter-spaced text a glyph at a time leaves one room after every glyph,
/// which `Tc` would have made part of its advance. Left out of it, the room parts the letters of a
/// word as a word gap does. It is told from one by being the same all along a line, with the
/// line's word gaps written besides: as spaces, or as gaps wider by a space. Only the rooms between
/// two letters show it: the signs of a formula stand evenly apart too. A line too short to
/// show that is held to the rooms the page's other lines have shown. Says whether there was any.
pub(crate) fn take_in_letter_room(spans: &mut [TextSpan]) -> bool {
    /// The room that needs no help: glyphs this near are joined as they are (see [`abuts`]).
    const LEAST_EM: f32 = 0.05;
    /// No letter spacing opens text wider than this.
    const MOST_EM: f32 = 1.0;
    /// How far, in ems, two rooms may differ and be one: placements are rounded.
    const EVEN_EM: f32 = 0.02;
    /// How much wider than the letters' room, in ems, a gap between words is at the least.
    const WORD_EM: f32 = 0.15;
    /// The fewest letters with a room after them that show what the room of a line is.
    const MIN_ROOMS: usize = 6;

    let is_glyph = |s: &TextSpan| s.width_measured && s.text.trim().chars().count() == 1;
    let mut order: Vec<usize> = (0..spans.len())
        .filter(|&i| !spans[i].is_rotated() && is_glyph(&spans[i]))
        .filter(|&i| spans[i].x.is_finite() && spans[i].y.is_finite())
        .collect();
    if order.len() < 2 {
        return false;
    }
    order.sort_by(|&a, &b| {
        let (a, b) = (&spans[a], &spans[b]);
        b.y.total_cmp(&a.y).then(a.x.total_cmp(&b.x))
    });

    // The gaps between glyphs drawn side by side, in ems, line by line.
    let mut lines: Vec<Vec<(usize, usize, f32)>> = vec![Vec::new()];
    for pair in order.windows(2) {
        let (a, b) = (&spans[pair[0]], &spans[pair[1]]);
        let em = a.font_size;
        let gap = (b.x - a.x - a.width) / em;
        if em > 0.0 && a.y == b.y && (b.font_size - em).abs() < 0.1 && gap <= 2.0 * MOST_EM {
            lines
                .last_mut()
                .expect("never empty")
                .push((pair[0], pair[1], gap));
        } else {
            lines.push(Vec::new());
        }
    }

    let ends_word = |i: usize| spans[i].text.ends_with(char::is_whitespace);
    let is_letter = |i: usize| spans[i].text.trim().chars().all(char::is_alphanumeric);
    // Whether text of another make stands among the glyphs of a line: the scripts of a formula,
    // which leave its letters as far apart as they are wide.
    let is_broken_up = |line: &[(usize, usize, f32)]| {
        let (Some(first), Some(last)) = (line.first(), line.last()) else {
            return false;
        };
        let (from, to) = (&spans[first.0], &spans[last.1]);
        let among = |s: &&TextSpan| {
            s.x > from.x
                && s.x < to.x
                && (s.y - from.y).abs() < from.font_size * 0.6
                && !(s.y == from.y && is_glyph(s) && (s.font_size - from.font_size).abs() < 0.1)
        };
        spans.iter().filter(among).count() * 10 > line.len()
    };
    // The one room of a line that shows its own.
    let shown = |line: &[(usize, usize, f32)]| -> Option<f32> {
        let mut rooms: Vec<f32> = line
            .iter()
            .filter(|&&(i, next, _)| !ends_word(i) && is_letter(i) && is_letter(next))
            .map(|&(.., gap)| gap)
            .collect();
        if rooms.len() < MIN_ROOMS {
            return None;
        }
        rooms.sort_by(f32::total_cmp);
        let room = rooms[rooms.len() / 4];
        if !(LEAST_EM..=MOST_EM).contains(&room) {
            return None;
        }
        let even = |gap: f32| (gap - room).abs() <= EVEN_EM;
        let letters = rooms.iter().filter(|&&gap| even(gap)).count();
        let words = line
            .iter()
            .filter(|&&(i, _, gap)| ends_word(i) || gap >= room + WORD_EM)
            .count();
        let of_one_kind = rooms
            .iter()
            .filter(|&&gap| even(gap) || gap >= room + WORD_EM)
            .count();
        (letters * 2 >= rooms.len()
            && of_one_kind * 10 >= rooms.len() * 9
            && words > 0
            && !is_broken_up(line))
        .then_some(room)
    };
    let of_line: Vec<Option<f32>> = lines.iter().map(|line| shown(line)).collect();
    let on_page: Vec<f32> = of_line.iter().flatten().copied().collect();
    if on_page.is_empty() {
        return false;
    }
    for (line, room) in lines.iter().zip(of_line) {
        let as_elsewhere = || {
            let least = line.iter().map(|&(.., gap)| gap).reduce(f32::min)?;
            let same = |room: &f32| (least - room).abs() <= EVEN_EM;
            on_page.iter().copied().find(same)
        };
        let Some(room) = room.or_else(as_elsewhere) else {
            continue;
        };
        for &(i, _, gap) in line {
            if gap < room - EVEN_EM {
                continue;
            }
            // Where the ink ends is where it did.
            let span = &mut spans[i];
            let (left, right) = span.ink_extent();
            span.ink_width = Some(right - left);
            span.width += gap.min(room) * span.font_size;
        }
    }
    true
}

/// How far, in ems, a run may stand from another and still be evidence of its line's letter
/// room (see [`space_out_wide_tracking`]).
const TRACKING_NEIGHBOUR_EMS: f32 = 3.0;

/// Space out the letters of a run whose letter room stands out on its line.
///
/// A run's word gaps are measured from its own letter room (see `letter_room`), and a run of
/// one string shows none but its character spacing: a producer that draws the two letters
/// either side of a word gap as one string (`(ya)Tj` -- the `y` of `ability` and the `a` of
/// `and`) and opens them with a wide `Tc` leaves no gap the run can see. Its line can: the runs
/// around it set their letters closer. When a run's letter room exceeds its line's -- the
/// median over the runs of two letters or more beside it, by their letters, and never below
/// none -- by a word gap
/// ([`maybe_insert_space_tj`]'s measure), each of its letters stands a word apart. A
/// letter-spaced heading is spaced throughout its line, and stands out from nothing.
fn space_out_wide_tracking(spans: &mut [TextSpan]) {
    let letters = |s: &TextSpan| s.text.chars().filter(|c| c.is_alphanumeric()).count();
    let mut order: Vec<usize> = (0..spans.len())
        .filter(|&i| !spans[i].is_rotated())
        .collect();
    order.sort_by(|&a, &b| spans[b].y.total_cmp(&spans[a].y));
    let mut start = 0;
    while start < order.len() {
        let first = &spans[order[start]];
        let mut end = start + 1;
        while end < order.len()
            && (spans[order[end]].y - first.y).abs()
                <= first.font_size.min(spans[order[end]].font_size) * 0.3
        {
            end += 1;
        }
        let line: Vec<usize> = order[start..end].to_vec();
        start = end;
        if line.len() < 2 {
            continue;
        }
        for &i in &line {
            let span = &spans[i];
            if letters(span) < 2 || span.text.trim().contains(char::is_whitespace) {
                continue;
            }
            // The line's letter room: the median over the runs beside it, each counted by its
            // letters. Only a run of two letters or more has room between letters to show --
            // a lone capital set larger before small capitals has none -- and only runs within
            // a few ems are the same text: a column beside it on the same baseline is not.
            let (left, right) = span.ink_extent();
            let reach = span.font_size * TRACKING_NEIGHBOUR_EMS;
            let mut others: Vec<(f32, usize)> = line
                .iter()
                .filter(|&&j| j != i)
                .filter(|&&j| {
                    let (l, r) = spans[j].ink_extent();
                    l <= right + reach && r >= left - reach
                })
                .map(|&j| (spans[j].letter_spacing, letters(&spans[j])))
                .filter(|&(_, n)| n >= 2)
                .collect();
            let total: usize = others.iter().map(|&(_, n)| n).sum();
            if total == 0 {
                continue;
            }
            others.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut seen = 0;
            let typical = others
                .iter()
                .find(|&&(_, n)| {
                    seen += n;
                    seen * 2 >= total
                })
                .map_or(0.0, |&(room, _)| room);
            // Never measured from below no room at all: beside tightly tracked text, a run set
            // with ordinary letter spacing is not spaced out.
            let room = span.letter_spacing - typical.max(0.0);
            let mut text = String::with_capacity(span.text.len() * 2);
            let mut links = Vec::new();
            let mut prev: Option<char> = None;
            for (byte, c) in span.text.char_indices() {
                // Spaced-out punctuation -- a contents leader's dots -- is a run of marks.
                let between_marks =
                    prev.is_some_and(|p| !p.is_alphanumeric()) && !c.is_alphanumeric();
                if prev.is_some() && !between_marks && !c.is_whitespace() {
                    maybe_insert_space_tj(&mut text, room);
                }
                copy_ranges(
                    &mut links,
                    &span.links,
                    byte..byte + c.len_utf8(),
                    text.len(),
                );
                text.push(c);
                prev = Some(c);
            }
            spans[i].text = text;
            spans[i].links = links;
        }
    }
}

/// Whether `next` continues `prev` on the same line, in the same font, starting where
/// `prev` ends. Both extents must be measured.
///
/// The tolerance is a tenth of an em: kerning moves a glyph by a few hundredths, while
/// the narrowest word space in common fonts is about a fifth of an em.
fn abuts(prev: &TextSpan, next: &TextSpan) -> bool {
    let size = prev.font_size;
    let same_line = (prev.y - next.y).abs() <= size.min(next.font_size) * 0.3;
    let same_font = prev.font_name == next.font_name
        && (size - next.font_size).abs() < 0.1
        && prev.is_struck == next.is_struck
        && prev.is_annotation == next.is_annotation;
    let gap = next.x - (prev.x + prev.width);
    same_line && same_font && gap <= size * 0.1 && gap >= -size * 0.3
}

/// Merge adjacent fragmented spans that likely form words.
///
/// Some PDFs render text character-by-character with separate Tj operations,
/// creating many single-character spans with width=0. This function merges
/// consecutive short spans (≤3 chars) with width=0 that are:
/// - On the same baseline (same Y within tolerance)
/// - Using the same font at the same size
/// - Positioned sequentially without large gaps
///
/// Only merges into width=0 spans — when the previous span also has width=0 or
/// is itself a recently-merged fragment. This prevents merging normal
/// multi-character spans that happen to be adjacent.
fn merge_fragmented_spans(spans: Vec<TextSpan>) -> Vec<TextSpan> {
    if spans.len() < 2 {
        return spans;
    }

    let mut result: Vec<TextSpan> = Vec::with_capacity(spans.len());
    // Track which result spans were created by merging (started as width=0)
    let mut was_fragment: Vec<bool> = Vec::with_capacity(spans.len());

    for span in spans {
        // Runs whose extent was measured from the font's widths abut exactly when they
        // belong to one word, so they need no guess: join them when the next one starts
        // where the previous one ends. A word gap drawn as whitespace is already part of
        // the previous run (`attach_word_space`); a gap drawn as a move is left for the
        // line's spacing rule to turn into a space.
        if let Some(prev) = result.last_mut() {
            if prev.width > 0.0 && span.width > 0.0 && abuts(prev, &span) {
                prev.width = prev.width.max(span.x + span.width - prev.x);
                prev.width_measured &= span.width_measured;
                // The ink now ends where the later run's does.
                prev.ink_width = span.ink_width.map(|ink| span.x + ink - prev.x);
                prev.append_span_text(&span);
                continue;
            }
        }

        let is_fragment = span.text.chars().count() <= 3 && span.width <= 0.0;

        let should_merge =
            if let Some((prev, prev_was_frag)) = result.last().zip(was_fragment.last()) {
                // Only merge if BOTH are fragments (or prev was already merged from fragments)
                if !is_fragment || !prev_was_frag {
                    false
                } else {
                    // Same baseline (Y within tolerance)
                    let y_tolerance = span.font_size * 0.3;
                    let same_y = (prev.y - span.y).abs() <= y_tolerance;

                    // Same font and size
                    let same_font = prev.font_name == span.font_name
                        && (prev.font_size - span.font_size).abs() < 0.1
                        && prev.is_struck == span.is_struck
                        && prev.is_annotation == span.is_annotation;

                    if !same_y || !same_font {
                        false
                    } else {
                        // Estimate character width from font size
                        let est_char_width = prev.font_size * 0.6;

                        // Estimate where the previous span ends
                        let prev_end = if prev.width > 0.0 {
                            prev.x + prev.width
                        } else {
                            prev.x + est_char_width * prev.text.chars().count() as f32
                        };

                        let gap = span.x - prev_end;

                        // Merge if gap is small enough to not be a word space.
                        // Character-to-character gap within a word: 0 to ~0.3 * char_width
                        // Word space gap: ~0.4 * char_width or more
                        gap < est_char_width * 0.4 && gap > -est_char_width * 0.5
                    }
                }
            } else {
                false
            };

        if should_merge {
            let prev = result.last_mut().unwrap();
            // Update width to cover the merged extent
            let new_end = span.x + span.font_size * 0.6 * span.text.chars().count() as f32;
            prev.width = new_end - prev.x;
            prev.width_measured = false;
            prev.ink_width = None;
            prev.append_span_text(&span);

            // A merged fragment that now ends in a word space is a completed word:
            // don't let the next fragment chain onto it.
            if let Some(flag) = was_fragment.last_mut() {
                *flag = !prev.text.ends_with(char::is_whitespace);
            }
        } else {
            was_fragment.push(is_fragment);
            result.push(span);
        }
    }

    result
}

/// What a page's rules say about tables: grids ruled on both axes, and stacks of horizontal
/// rules that share an extent (tables ruled across but not down — see `ruled_rows`).
#[derive(Debug, Default)]
pub(crate) struct PageRulings {
    pub grids: Vec<super::lattice::LatticeGrid>,
    /// Rows of ruled cells that meet no other row.
    pub strips: Vec<super::lattice::LatticeGrid>,
    pub rule_stacks: Vec<super::ruled_rows::RuleStack>,
}

#[cfg(test)]
mod tests {

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Bounds {
        Bounds { x0, y0, x1, y1 }
    }

    #[test]
    fn union_area_counts_overlap_once() {
        let a = rect(0.0, 0.0, 10.0, 10.0);
        let b = rect(5.0, 5.0, 15.0, 15.0);
        assert_eq!(union_area(&[a, b]), 175.0);
        assert_eq!(union_area(&[a, a]), 100.0);
        assert_eq!(union_area(&[]), 0.0);
    }

    #[test]
    fn union_area_of_hundreds_of_overlapping_strips_is_exact() {
        let strips: Vec<Bounds> = (0..300)
            .map(|i| rect(i as f32, 0.0, i as f32 + 2.0, 800.0))
            .collect();
        assert_eq!(union_area(&strips), 301.0 * 800.0);
    }

    #[test]
    fn union_area_counts_strips_lying_between_any_grid_of_points() {
        let mut strips: Vec<Bounds> = (0..300)
            .map(|i| rect(i as f32 + 0.75, 0.0, i as f32 + 1.25, 400.0))
            .collect();
        strips.push(rect(0.0, 0.0, 0.25, 400.0));
        strips.push(rect(399.75, 0.0, 400.0, 400.0));
        assert_eq!(union_area(&strips), (300.0 * 0.5 + 2.0 * 0.25) * 400.0);
    }

    #[test]
    fn union_area_of_nested_and_touching_rectangles_counts_each_point_once() {
        let rects = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(2.0, 2.0, 4.0, 4.0),
            rect(10.0, 0.0, 20.0, 5.0),
            rect(0.0, 10.0, 5.0, 15.0),
            rect(3.0, 3.0, 3.0, 9.0),
        ];
        assert_eq!(union_area(&rects), 100.0 + 50.0 + 25.0);
    }

    #[test]
    fn union_area_of_a_page_too_small_for_an_f32_area_still_covers_it() {
        let (width, low, high) = (2.335_497_3e-23_f32, -1.0e-23_f32, 2.0e-23_f32);
        let halves = [rect(0.0, low, width, 0.0), rect(0.0, 0.0, width, high)];
        let page = f64::from(width) * (f64::from(high) - f64::from(low));
        assert!(rect(0.0, low, width, high).area() <= f32::from_bits(1));
        assert!((union_area(&halves) / page - 1.0).abs() < 1e-6);
    }

    /// A piece of a run turned to read up the page: `width` along its own baseline.
    fn up(text: &str, x: f32, y: f32, width: f32) -> TextSpan {
        let mut span = TextSpan::new(text.into(), x, y, 9.0, "F".into());
        span.width = width;
        span.width_measured = true;
        span.direction = [0.0, 1.0];
        span
    }

    /// Chart labels turned to read up the page, each drawn in pieces: each label is one span,
    /// and the row of labels reads left to right like a line.
    #[test]
    fn the_pieces_of_a_rotated_label_are_one_span() {
        let mut spans = Vec::new();
        for (i, year) in ["9", "0"].into_iter().enumerate() {
            let x = 100.0 + i as f32 * 20.0;
            spans.push(up("0", x, 50.0, 5.0));
            spans.push(up("1/", x, 55.0, 7.5));
            spans.push(up("201", x, 62.5, 15.0));
            spans.push(up(year, x, 77.5, 5.0));
        }
        spans.push(TextSpan::new("Source".into(), 90.0, 30.0, 9.0, "F".into()));
        let joined = join_rotated_runs(spans);
        let mut labels: Vec<&TextSpan> = joined.iter().filter(|s| s.is_rotated()).collect();
        labels.sort_by(|a, b| a.x.total_cmp(&b.x));
        let texts: Vec<&str> = labels.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["01/2019", "01/2010"]);
        // Placed by the box it covers: a font size wide, left of the baseline it reads up.
        assert_eq!(
            (labels[0].x, labels[0].width, labels[0].y),
            (91.0, 9.0, 50.0)
        );
        assert!(joined.iter().any(|s| s.text == "Source" && !s.is_rotated()));
    }

    /// A word space drawn as its own run in text turned up the page joins the run before it.
    #[test]
    fn a_word_space_in_rotated_text_joins_its_run() {
        let mut spans = vec![up("Homes", 54.0, 148.0, 70.0)];
        attach_word_space(&mut spans, (54.0, 218.9), 9.0, Some(4.9), [0.0, 1.0]);
        assert_eq!(spans[0].text, "Homes ");
        assert!((spans[0].width - 75.8).abs() < 0.01, "{}", spans[0].width);
    }

    /// Small text beside a large line turned on the page is no script of it: the two share no
    /// baseline, and each stays a line of its own.
    #[test]
    fn small_text_beside_a_rotated_line_is_not_its_script() {
        let mut tab = up("Homes and design", 54.0, 676.0, 150.0);
        tab.font_size = 20.0;
        let body = TextSpan::new("a fuzzy head".into(), 80.0, 674.0, 9.0, "F".into());
        let lines = attach_script_lines(vec![
            TextLine::from_spans(vec![tab]),
            TextLine::from_spans(vec![body]),
        ]);
        assert_eq!(lines.len(), 2);
    }

    /// Pieces of a rotated line a word space apart are words of one line; pieces far apart
    /// along it are separate lines.
    #[test]
    fn a_rotated_line_keeps_its_word_gaps_and_ends_at_a_wide_gap() {
        let spans = vec![
            up("Total", 40.0, 100.0, 20.0),
            up("revenue", 40.0, 123.0, 30.0),
            up("Notes", 40.0, 300.0, 20.0),
        ];
        let mut texts: Vec<String> = join_rotated_runs(spans)
            .into_iter()
            .map(|s| s.text)
            .collect();
        texts.sort();
        assert_eq!(texts, ["Notes", "Total revenue"]);
    }

    /// Labels of neighbouring cells of a table set turned on the page stand on one baseline,
    /// a little under a font size apart and more: they are separate pieces of text, not words
    /// of one line (a column of `AF15` … `AF11` became one label).
    #[test]
    fn rotated_labels_a_column_gap_apart_stay_separate() {
        let spans = vec![
            up("AF12", 40.0, 100.0, 15.0),
            up("AF11", 40.0, 123.0, 15.0), // 8 points after `AF12`: 0.9 of the size
            up("AF10", 40.0, 151.0, 15.0),
        ];
        let mut texts: Vec<String> = join_rotated_runs(spans)
            .into_iter()
            .map(|s| s.text)
            .collect();
        texts.sort();
        assert_eq!(texts, ["AF10", "AF11", "AF12"]);
    }

    /// Text set upside down reads right to left on the page: its pieces join in the order
    /// they are read.
    #[test]
    fn upside_down_pieces_join_in_reading_order() {
        let piece = |text: &str, x: f32| {
            let mut span = TextSpan::new(text.into(), x, 200.0, 9.0, "F".into());
            span.width = 10.0;
            span.width_measured = true;
            span.direction = [-1.0, 0.0];
            span
        };
        let joined = join_rotated_runs(vec![piece("ab", 300.0), piece("cd", 290.0)]);
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].text, "abcd");
        assert_eq!((joined[0].x, joined[0].width), (280.0, 20.0));
    }

    #[test]
    fn text_direction_comes_from_the_text_matrix_through_the_ctm() {
        const I: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        assert!(reads_left_to_right(&I, &I));
        assert!(
            !reads_left_to_right(&[0.0, 1.0, -1.0, 0.0, 0.0, 0.0], &I),
            "rotated 90"
        );
        assert!(
            !reads_left_to_right(&[-1.0, 0.0, 0.0, -1.0, 0.0, 0.0], &I),
            "upside down"
        );
        // A page whose CTM rotates by 90 turns horizontal text-space lines vertical.
        assert!(!reads_left_to_right(&I, &[0.0, 1.0, -1.0, 0.0, 0.0, 0.0]));
        // A slight skew is still a horizontal line.
        assert!(reads_left_to_right(&[1.0, 0.05, 0.0, 1.0, 0.0, 0.0], &I));
    }

    use super::*;

    /// A run padded with spaces to a fixed width ends where its ink does.
    #[test]
    fn an_xycut_block_ends_where_its_ink_does() {
        // A wrapped title's first line keeps its trailing space; read as advance it reached
        // across a gutter half an em wide and joined the line beside it.
        let mut title = TextSpan::new("Changing ".into(), 94.0, 351.0, 9.5, "Bold".into());
        title.width = 60.0;
        let block = xycut_blocks(&[title])[0];
        assert_eq!((block.x, block.width), (94.0, 60.0 - 9.5 * SPACE_EM));
    }

    #[test]
    fn a_gutter_is_half_an_em() {
        let span = TextSpan::new("text".into(), 0.0, 0.0, 9.5, "F".into());
        assert_eq!(xycut_config(&[span]).min_gutter, 4.75);
    }

    #[test]
    fn a_dash_continues_a_wrapped_sentence_and_opens_an_item_otherwise() {
        let en = "\u{2013} 99 staff are medium.";
        assert!(continues_after_a_wrap("and those with 51", en, true));
        // The sentence before closed: the dash opens an item.
        for closed in ["the sizes are:", "as follows.", "in three groups;"] {
            assert!(
                !continues_after_a_wrap(closed, "- small firms", true),
                "{closed}"
            );
        }
        // The line before ended short of the edge: its author broke it.
        assert!(!continues_after_a_wrap("and those with 51", en, false));
        // A bullet glyph is never running text.
        assert!(!continues_after_a_wrap(
            "and those with",
            "\u{2022} small firms",
            true
        ));
    }

    #[test]
    fn a_number_against_a_word_continues_a_wrapped_sentence_and_opens_an_item_otherwise() {
        assert!(continues_after_a_wrap(
            "as set out in Chapter",
            "3.Results show",
            true
        ));
        assert!(!continues_after_a_wrap(
            "The steps are:",
            "1.First step",
            true
        ));
        assert!(!continues_after_a_wrap(
            "as set out in Chapter",
            "3.Results",
            false
        ));
        // After a list item, the next number is the next item.
        assert!(!continues_after_a_wrap(
            "1.First numbered item",
            "2.Second numbered item",
            true
        ));
        // A number with a space after it opens an item, as before.
        assert!(!continues_after_a_wrap(
            "as set out in Chapter",
            "3. Results",
            true
        ));
    }

    #[test]
    fn ink_extent_leaves_out_trailing_spaces() {
        let mut padded = TextSpan::new(
            format!(".009{}", " ".repeat(28)),
            353.4,
            0.0,
            10.0,
            "F".into(),
        );
        padded.width = 18.0 + 28.0 * 2.5;
        assert_eq!(padded.ink_extent(), (353.4, 353.4 + 18.0));
        let mut plain = TextSpan::new("Size".into(), 160.0, 0.0, 10.0, "F".into());
        plain.width = 17.4;
        assert_eq!(plain.ink_extent(), (160.0, 177.4));
    }

    /// Font statistics for a document whose body text is 12pt.
    fn body_12pt_stats(heading_sizes: &[f32]) -> FontStatistics {
        let mut stats = FontStatistics::default();
        for _ in 0..100 {
            stats.add_size(12.0);
        }
        for size in heading_sizes {
            for _ in 0..3 {
                stats.add_size(*size);
            }
        }
        stats.analyze();
        stats
    }

    fn line_at(text: &str, y: f32, font_size: f32, font: &str) -> TextLine {
        TextLine::from_spans(vec![TextSpan::new(
            text.to_string(),
            0.0,
            y,
            font_size,
            font.to_string(),
        )])
    }

    /// A line of spans with widths assigned, as they are by the time lines are grouped.
    fn span_line(parts: &[(&str, f32, f32, f32)]) -> TextLine {
        TextLine::from_spans(
            parts
                .iter()
                .map(|&(text, x, y, size)| TextSpan {
                    width: estimate_text_width(text, size),
                    width_measured: false,
                    ink_width: None,
                    ..TextSpan::new(text.to_string(), x, y, size, "Helvetica".to_string())
                })
                .collect(),
        )
    }

    /// Lines of text at 10 pt, 15 pt apart, each running to the right end given.
    fn lines_ending_at(lines: &[(&str, f32)]) -> Vec<TextLine> {
        lines
            .iter()
            .enumerate()
            .map(|(i, &(text, right))| {
                TextLine::from_spans(vec![TextSpan {
                    width: right,
                    width_measured: true,
                    ..TextSpan::new(
                        text.to_string(),
                        0.0,
                        700.0 - 15.0 * i as f32,
                        10.0,
                        "Helvetica".to_string(),
                    )
                }])
            })
            .collect()
    }

    #[test]
    fn a_closed_sentence_that_leaves_room_ends_its_paragraph() {
        let blocks = |lines: &[(&str, f32)]| {
            LayoutAnalyzer::group_lines_into_blocks(lines_ending_at(lines)).len()
        };
        assert_eq!(
            blocks(&[
                ("The first paragraph runs on over", 200.0),
                ("to a second line.", 90.0),
                ("The next one opens on its own line.", 200.0),
            ]),
            2
        );
        // What may go on with the sentence does.
        for (end, next) in [
            ("and to P. Malini, E.", "Manzato and the others."),
            ("written as a.b.", "c is the part after it."),
        ] {
            assert_eq!(
                blocks(&[
                    ("A line that runs to the edge of it", 200.0),
                    (end, 90.0),
                    (next, 180.0)
                ]),
                1,
                "{next}"
            );
        }
    }

    /// A caption above a narrower column is wider than its lines: a sentence closing at the
    /// column's own edge is followed by the next one, not by a paragraph.
    #[test]
    fn a_line_full_to_its_columns_edge_ends_no_paragraph() {
        let blocks = LayoutAnalyzer::group_lines_into_blocks(lines_ending_at(&[
            ("A line as wide as the page is above the column,", 400.0),
            ("and the column is set below it to", 200.0),
            ("the same edge, where one closes.", 200.0),
            ("Another opens on the line after it", 200.0),
            ("and runs on to its own end", 150.0),
        ]));
        assert_eq!(blocks.len(), 1);
    }

    /// Lines at 10 pt, `pitch` apart: text, left and right end.
    fn lines_set(pitch: f32, lines: &[(&str, f32, f32)]) -> usize {
        let lines = lines
            .iter()
            .enumerate()
            .map(|(i, &(text, left, right))| {
                TextLine::from_spans(vec![TextSpan {
                    width: right - left,
                    width_measured: true,
                    ..TextSpan::new(
                        text.to_string(),
                        left,
                        700.0 - pitch * i as f32,
                        10.0,
                        "Helvetica".to_string(),
                    )
                }])
            })
            .collect();
        LayoutAnalyzer::group_lines_into_blocks(lines).len()
    }

    #[test]
    fn one_line_paragraphs_set_apart_stay_apart() {
        let paragraphs = [
            ("First comes the one thing", 0.0, 120.0),
            ("Then comes another", 0.0, 85.0),
            ("And one more after these", 0.0, 112.0),
        ];
        assert_eq!(lines_set(26.0, &paragraphs), 3);
        assert_eq!(lines_set(26.0, &paragraphs[..2]), 2);
        // Set as close as the lines of a paragraph, they are read as one.
        assert_eq!(lines_set(12.0, &paragraphs), 1);
    }

    #[test]
    fn lines_that_all_close_a_sentence_are_paragraphs() {
        let lines = [
            ("Each of them reads the gauge.", 0.0, 443.0),
            ("One who finds it high calls out.", 0.0, 430.0),
            ("Nobody turns the valve alone.", 0.0, 452.0),
            ("The sheet is kept three years.", 0.0, 400.0),
        ];
        assert_eq!(lines_set(16.0, &lines), 4);
        // Two may be the lines of one paragraph, broken there by chance.
        assert_eq!(lines_set(16.0, &lines[..2]), 1);
        // Lines that end at one edge are full, wherever their sentences end.
        let full = lines.map(|(text, left, _)| (text, left, 450.0));
        assert_eq!(lines_set(16.0, &full), 1);
        // `(n.` ends no sentence.
        let mut note = lines;
        note[1].0 = "The second is told at length (n.";
        note[2].0 = "68), 332-345.";
        assert_eq!(lines_set(16.0, &note[..3]), 1);
    }

    #[test]
    fn entries_of_a_form_are_lines_of_their_own() {
        let form = [
            ("수신: 품질보증팀장", 0.0, 142.0),
            ("제목: 하반기 점검 협조 요청", 0.0, 204.0),
            ("본문은 다음 줄에서 시작하며 끝까지 이어진다", 0.0, 460.0),
        ];
        assert_eq!(lines_set(15.7, &form), 2);
        // A line that ran to the edge goes on, whatever the next one opens with.
        let full = form.map(|(text, left, _)| (text, left, 455.0));
        assert_eq!(lines_set(15.7, &full), 1);
    }

    #[test]
    fn an_item_ends_where_a_line_stands_left_of_its_marker() {
        let item = [
            (
                "3. The foreman tries the button once a week and",
                64.4,
                509.0,
            ),
            ("writes down what he finds", 76.4, 400.0),
            ("Enclosed: one sheet", 62.5, 187.0),
        ];
        assert_eq!(lines_set(15.0, &item), 2);
        // Without hanging lines it may be the item's own second line.
        assert_eq!(lines_set(15.0, &[item[0], item[2]]), 1);
        // A line that starts in lower case goes on with the item, wherever it stands.
        let on = ("as he goes", 62.5, 187.0);
        assert_eq!(lines_set(15.0, &[item[0], item[1], on]), 1);
    }

    /// Double-spaced text is set apart as far as short paragraphs are; its lines are full.
    #[test]
    fn double_spaced_text_is_one_paragraph() {
        assert_eq!(
            lines_set(
                24.0,
                &[
                    ("The lines of a manuscript stand far apart and", 0.0, 440.0),
                    (
                        "Yet each of them runs on to where the next word",
                        0.0,
                        436.0
                    ),
                    (
                        "Would not have fitted, so that they are read on",
                        0.0,
                        440.0
                    ),
                    ("As one.", 0.0, 60.0),
                ]
            ),
            1
        );
        // A narrow column: the one full line of a paragraph ends where those of the others do.
        assert_eq!(
            lines_set(
                24.0,
                &[
                    ("A narrow column that", 0.0, 180.0),
                    ("Goes on.", 0.0, 50.0),
                    ("A second paragraph of", 0.0, 180.0),
                    ("Goes on as well.", 0.0, 70.0),
                    ("The third paragraph is", 0.0, 180.0),
                    ("No other.", 0.0, 50.0),
                ]
            ),
            3
        );
    }

    #[test]
    fn a_deep_first_line_indent_opens_a_paragraph_and_does_not_end_one() {
        assert_eq!(
            lines_set(
                15.0,
                &[
                    ("The first line is indented by six characters", 62.0, 480.0),
                    ("and the ones below it start at the margin and", 0.0, 480.0),
                    ("run on.", 0.0, 40.0),
                ]
            ),
            1
        );
        // Entries whose lines hang: the full line above the next entry is not a first line.
        assert_eq!(
            lines_set(
                15.0,
                &[
                    (
                        "An entry of a list of references, which runs on",
                        0.0,
                        480.0
                    ),
                    (
                        "below its first line to the edge of the column.",
                        62.0,
                        480.0
                    ),
                    (
                        "Another entry, which is set below the first one,",
                        0.0,
                        480.0
                    ),
                    ("and ends.", 62.0, 120.0),
                ]
            ),
            4
        );
    }

    /// "3. RECOLLECTION OF NATIONAL INITIATIVES" as a word processor fakes small caps: the
    /// number and each word's initial at 14 pt, the rest of each word as 11 pt capitals.
    fn faux_small_caps_title() -> Vec<(&'static str, f32, f32, f32)> {
        let runs = [
            ("3. ", 102.0, 14.0),
            ("R", 102.0, 14.0),
            ("ECOLLECTION OF ", 101.3, 11.0),
            ("N", 102.0, 14.0),
            ("ATIONAL ", 101.3, 11.0),
            ("I", 102.0, 14.0),
            ("NITIATIVES", 101.3, 11.0),
        ];
        // Each run starts where the one before it ends, as the glyphs are set.
        let mut x = 121.0;
        runs.iter()
            .map(|&(text, y, size)| {
                let at = x;
                x += estimate_text_width(text, size);
                (text, at, y, size)
            })
            .collect()
    }

    #[test]
    fn a_line_of_faux_small_caps_is_set_at_the_size_of_its_initials() {
        let line = span_line(&faux_small_caps_title());
        assert_eq!(line.font_size, 14.0);
        assert_eq!(line.text(), "3. RECOLLECTION OF NATIONAL INITIATIVES");
    }

    #[test]
    fn mixed_sizes_that_are_not_faux_small_caps_keep_the_weighted_size() {
        // Lowercase anywhere: an ordinary line with a larger word in it.
        let mut parts = faux_small_caps_title();
        parts[2].0 = "ecollection of ";
        assert!(span_line(&parts).font_size < 12.0);
        // A whole word at the larger size is not an initial.
        let mut parts = faux_small_caps_title();
        parts[1].0 = "RE";
        assert!(span_line(&parts).font_size < 12.0);
        // A smaller run that opens a word with no initial before it.
        let mut parts = faux_small_caps_title();
        parts[3].3 = 11.0;
        assert!(span_line(&parts).font_size < 12.0);
        // Sizes too far apart for capitals and small capitals (a 7 pt footnote mark).
        let mut parts = faux_small_caps_title();
        for part in &mut parts {
            if part.3 == 11.0 {
                part.3 = 7.0;
            }
        }
        assert!(span_line(&parts).font_size < 12.0);
    }

    #[test]
    fn a_superscript_line_joins_the_line_below_it() {
        let body = span_line(&[("own right.", 72.0, 686.0, 12.0)]);
        let sup = span_line(&[(
            "[35]",
            72.0 + estimate_text_width("own right.", 12.0),
            690.2,
            9.6,
        )]);
        let lines = attach_script_lines(vec![sup, body]);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text(), "own right.[35]");
        assert_eq!(lines[0].y, 686.0, "the merged line keeps the body baseline");
    }

    #[test]
    fn a_small_line_running_across_its_neighbour_is_not_a_script() {
        // A byline set smaller just under a title: close enough and small enough, but it
        // spans the title's text instead of sitting after a word.
        let title = span_line(&[("A Study of Leaf Anatomy", 72.0, 700.0, 14.0)]);
        let byline = span_line(&[("by A. Author and B. Author", 72.0, 694.0, 10.0)]);
        let lines = attach_script_lines(vec![title, byline]);
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn a_same_size_line_is_never_a_script() {
        let first = span_line(&[("first line", 72.0, 700.0, 12.0)]);
        let second = span_line(&[("tail", 200.0, 696.0, 12.0)]);
        assert_eq!(attach_script_lines(vec![first, second]).len(), 2);
    }

    #[test]
    fn test_detect_headings_joins_a_chapter_number_to_the_title_below_it() {
        let stats = body_12pt_stats(&[17.0, 25.0]);
        let lines = vec![
            line_at("4", 730.0, 25.0, "Helvetica-Bold"),
            line_at("Basis Fields", 705.0, 17.0, "Helvetica-Bold"),
            line_at(
                "A vector field may be written as a combination.",
                675.0,
                12.0,
                "Helvetica",
            ),
        ];
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(result[1].is_heading);
        assert!(result[0].is_heading, "the number opens the title");
        assert!(result[0].heading_level <= result[1].heading_level);
    }

    #[test]
    fn the_title_of_a_contents_page_is_a_heading_among_bold_entries() {
        // Body-sized bold, with the page's entries in the same bold below it.
        let stats = body_12pt_stats(&[]);
        let lines = vec![
            line_at("Table of Contents", 740.0, 12.0, "Arial-Bold"),
            line_at(
                "Introduction to Light Microscopes ..... 3",
                700.0,
                12.0,
                "Arial-Bold",
            ),
            line_at("Preparing the Specimen ..... 9", 685.0, 12.0, "Arial-Bold"),
        ];
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(result[0].is_heading, "the contents title");
        assert!(
            !result[1].is_heading && !result[2].is_heading,
            "the entries stay text"
        );
    }

    #[test]
    fn a_contents_title_is_the_words_and_bold_and_body_sized() {
        for text in [
            "Table of Contents",
            "CONTENTS",
            "Contents:",
            "table of contents",
        ] {
            assert!(names_a_contents_page(text), "{text}");
        }
        for text in [
            "Contents of the box",
            "Table of Contents 2",
            "Content",
            "A Table of Contents",
        ] {
            assert!(!names_a_contents_page(text), "{text}");
        }
        let stats = body_12pt_stats(&[]);
        for (font, size) in [("Arial", 12.0), ("Arial-Bold", 9.0)] {
            let lines = vec![
                line_at("Table of Contents", 740.0, size, font),
                line_at(
                    "Some body text of the page goes here.",
                    700.0,
                    12.0,
                    "Arial",
                ),
            ];
            let result = LayoutAnalyzer::detect_headings(&stats, lines);
            assert!(!result[0].is_heading, "{font} {size}");
        }
    }

    #[test]
    fn a_chapter_label_set_smaller_than_its_title_joins_the_title() {
        // "CHAPTER 1." in the body's size over a larger bold title — the opening of a chapter,
        // three lines of its own size above the title (a bare number may sit only 2.5 above).
        let stats = body_12pt_stats(&[17.0]);
        let lines = vec![
            line_at("CHAPTER 1.", 741.0, 12.0, "Helvetica"),
            line_at("CALIFORNIA", 705.0, 17.0, "Helvetica-Bold"),
            line_at(
                "A vector field may be written as a combination.",
                675.0,
                12.0,
                "Helvetica",
            ),
        ];
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(result[1].is_heading);
        assert!(result[0].is_heading, "the label opens the title");
        assert_eq!(result[0].heading_level, result[1].heading_level);
    }

    #[test]
    fn a_chapter_label_is_a_division_word_and_a_number_and_nothing_else() {
        for label in [
            "CHAPTER 1.",
            "Chapter 12",
            "Part II",
            "APPENDIX A",
            "Chapter  7.",
        ] {
            assert!(is_chapter_label(label), "{label}");
        }
        for text in [
            "chapter 1",
            "Chapter",
            "Chapter One",
            "Chapter 1 of the report",
            "Part",
            "1.",
            "Page 3",
            "Chapter 1: Basis",
        ] {
            assert!(!is_chapter_label(text), "{text}");
        }
    }

    #[test]
    fn a_chapter_label_with_no_title_below_it_stays_text() {
        let stats = body_12pt_stats(&[17.0]);
        let lines = vec![
            line_at("CHAPTER 1.", 730.0, 12.0, "Helvetica"),
            line_at(
                "A vector field may be written as a combination.",
                705.0,
                12.0,
                "Helvetica",
            ),
        ];
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(!result[0].is_heading);
    }

    #[test]
    fn a_chapter_label_far_above_the_title_or_set_below_body_size_stays_text() {
        let stats = body_12pt_stats(&[17.0]);
        for (y, size) in [(800.0, 12.0), (730.0, 8.0)] {
            let lines = vec![
                line_at("CHAPTER 1.", y, size, "Helvetica"),
                line_at("CALIFORNIA", 705.0, 17.0, "Helvetica-Bold"),
                line_at(
                    "A vector field may be written as a combination.",
                    675.0,
                    12.0,
                    "Helvetica",
                ),
            ];
            let result = LayoutAnalyzer::detect_headings(&stats, lines);
            assert!(result[1].is_heading);
            assert!(!result[0].is_heading, "y={y} size={size}");
        }
    }

    #[test]
    fn test_detect_headings_leaves_a_number_smaller_than_the_title_alone() {
        // A page number above a heading is set smaller than it.
        let stats = body_12pt_stats(&[17.0]);
        let lines = vec![
            line_at("12", 730.0, 10.0, "Helvetica"),
            line_at("Basis Fields", 715.0, 17.0, "Helvetica-Bold"),
            line_at(
                "A vector field may be written as a combination.",
                690.0,
                12.0,
                "Helvetica",
            ),
        ];
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(!result[0].is_heading);
    }

    #[test]
    fn test_detect_headings_leaves_a_number_far_above_the_title_alone() {
        let stats = body_12pt_stats(&[17.0, 25.0]);
        let lines = vec![
            line_at("4", 800.0, 25.0, "Helvetica-Bold"),
            line_at("Basis Fields", 705.0, 17.0, "Helvetica-Bold"),
            line_at(
                "A vector field may be written as a combination.",
                675.0,
                12.0,
                "Helvetica",
            ),
        ];
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(!result[0].is_heading);
    }

    #[test]
    fn test_is_bare_section_number() {
        for yes in ["4", "4.", "4.2", "1.2.3", "IV", "XII.", "A", "B."] {
            assert!(is_bare_section_number(yes), "{yes}");
        }
        for no in ["4 Basis", "1999", "page 4", "4.2a", "", "ab", "§4"] {
            assert!(!is_bare_section_number(no), "{no}");
        }
    }

    /// A large line turned up the margin -- an identifier stamped beside the text -- is no
    /// heading: a heading is read left to right.
    #[test]
    fn test_detect_headings_leaves_a_rotated_line_alone() {
        let stats = body_12pt_stats(&[20.0]);
        let mut stamp = line_at("arXiv:2312.15166v2 [cs.CL]", 80.0, 20.0, "Helvetica");
        for span in &mut stamp.spans {
            span.direction = [0.0, 1.0];
        }
        let lines = vec![
            line_at("Body text before the stamp.", 100.0, 12.0, "Helvetica"),
            stamp,
            line_at("Body text after the stamp.", 60.0, 12.0, "Helvetica"),
        ];

        let result = LayoutAnalyzer::detect_headings(&stats, lines);

        assert!(!result[1].is_heading);
    }

    #[test]
    fn an_appendix_letter_numbers_a_section_title() {
        assert_eq!(
            section_number_depth("B Related Works and Background"),
            Some(1)
        );
        assert_eq!(section_number_depth("B.1 Large Language Models"), Some(2));
        assert_eq!(section_number_depth("C.2.1 Details of the setup"), Some(3));
        // The numbered forms that already were.
        assert_eq!(section_number_depth("3.1. Status of operations"), Some(2));
        assert_eq!(section_number_depth("IV. Results"), Some(1));
        // A question, a lowercase letter, two letters, a letter with a non-number part, or a title
        // that is no title.
        for text in [
            "Q What is the refund policy?",
            "b Related works",
            "AB Related works",
            "B.x Related works",
            "B related works",
            "B Related works.",
        ] {
            assert_eq!(section_number_depth(text), None, "{text}");
        }
    }

    #[test]
    fn a_bold_title_under_a_larger_bold_heading_is_a_heading_too() {
        // A chapter title (17pt) and its first section title (12pt over 10.9pt body), both bold:
        // the section title is neither a sibling of the chapter title nor a bold paragraph.
        let stats = body_12pt_stats(&[17.0]);
        let body = |t, y| line_at(t, y, 12.0, "CMR10");
        let lines = vec![
            line_at("Prologue", 500.0, 17.0, "Lato-Bold"),
            line_at("Programming and Understanding", 470.0, 13.0, "Lato-Bold"),
            body("One way to become aware of the precision required.", 440.0),
            body("Rather than using canned programs purely as an aid.", 426.0),
        ];
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(result[0].is_heading, "the chapter title");
        assert!(result[1].is_heading, "the section title under it");
        assert!(!result[2].is_heading && !result[3].is_heading);

        // Under a bold line of its own size it is a bold line among bold lines.
        let lines = vec![
            line_at("Programming and Understanding", 500.0, 13.0, "Lato-Bold"),
            line_at("Programming and Understanding", 470.0, 13.0, "Lato-Bold"),
            body("One way to become aware of the precision required.", 440.0),
            body("Rather than using canned programs purely as an aid.", 426.0),
        ];
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(!result[1].is_heading);
    }

    /// An article's number and its title in parentheses, alone on a line set like the body.
    #[test]
    fn an_article_title_in_the_bodys_own_size_is_a_heading() {
        let headed = |title: &str, text: &str| {
            let lines = vec![
                span_line(&[("앞 문단의 마지막 줄이 여기에서 끝난다.", 0.0, 100.0, 11.0)]),
                span_line(&[(title, 0.0, 70.0, 11.0)]),
                span_line(&[(text, 0.0, 40.0, 11.0)]),
            ];
            LayoutAnalyzer::detect_headings(&body_11pt_stats(), lines)[1].is_heading
        };
        let text = "담당자는 분기마다 장비를 점검하고 그 결과를 대장에 적는다.";
        assert!(headed("제3조(점검)", text));
        assert!(headed("제3조의2 (점검의 주기)", text));
        // Running text that opens with one, a list of them, and one that ends its paragraph.
        assert!(!headed("제3조(점검)에 따라", text));
        assert!(!headed(
            "제3조(점검)",
            "제4조(반출)의 규정은 준용하지 않는 것으로 한다."
        ));
        assert!(!headed("제3조(점검)", "준용한다."));
    }

    /// The text of an article whose title is the last line of its page is on the next page.
    #[test]
    fn an_article_title_at_the_foot_of_a_page_is_a_heading() {
        let headed = |above: &str, above_size: f32, title: &str, next_column: bool| {
            let full = "담당자는 분기마다 장비를 점검하고 그 결과를 빠짐없이 대장에 적는다.";
            let mut lines = vec![
                span_line(&[(full, 0.0, 130.0, 11.0)]),
                span_line(&[(above, 0.0, 100.0, above_size)]),
                span_line(&[(title, 0.0, 70.0, 11.0)]),
            ];
            if next_column {
                lines.push(span_line(&[(full, 500.0, 130.0, 11.0)]));
            }
            LayoutAnalyzer::detect_headings(&body_11pt_stats(), lines)[2].is_heading
        };
        let title = "제7조(반출)";
        for next_column in [false, true] {
            assert!(headed("제2장 관리", 16.0, title, next_column));
            assert!(headed("장비는 보관실에 둔다.", 11.0, title, next_column));
            assert!(headed("2. 그 밖의 사항", 11.0, title, next_column));
            // The end of a sentence that runs over the line, and a list of articles.
            let open = "장비를 밖으로 가져갈 때에는 담당자의 승인을 미리 받아야 하며 절차는";
            assert!(!headed(open, 11.0, title, next_column));
            assert!(!headed("제6조(보관)", 11.0, title, next_column));
            assert!(!headed(
                "장비는 보관실에 둔다.",
                11.0,
                "제7조(반출)에 따른다",
                next_column
            ));
        }
    }

    fn body_11pt_stats() -> FontStatistics {
        let mut stats = FontStatistics::default();
        stats.add_chars(11.0, 500);
        stats.analyze();
        stats
    }

    #[test]
    fn test_detect_headings_promotes_a_lone_larger_line() {
        let stats = body_12pt_stats(&[20.0]);
        let lines = vec![
            line_at("Body text before the heading.", 100.0, 12.0, "Helvetica"),
            line_at("Chapter One", 80.0, 20.0, "Helvetica"),
            line_at("Body text after the heading.", 60.0, 12.0, "Helvetica"),
        ];

        let result = LayoutAnalyzer::detect_headings(&stats, lines);

        assert!(!result[0].is_heading);
        assert!(
            result[1].is_heading,
            "a lone 20pt line among 12pt body text"
        );
        assert!(result[1].heading_level > 0);
        assert!(!result[2].is_heading);
    }

    /// A line that opens with a list marker is an enumeration inside body content, whatever
    /// its font size. Enclosed enumerations count: Korean documents use them for choices and
    /// clause lists, and a document that sets them in a display face would otherwise turn
    /// every one of them into a heading.
    #[test]
    fn test_detect_headings_skips_list_markers_regardless_of_size() {
        let stats = body_12pt_stats(&[20.0]);
        for marker in ["- ", "• ", "① ", "❶ ", "㉠ ", "※ ", "◦ "] {
            let lines = vec![
                line_at("Body text.", 100.0, 12.0, "Helvetica"),
                line_at(
                    &format!("{marker}An enumerated item"),
                    80.0,
                    20.0,
                    "Helvetica",
                ),
                line_at("Body text.", 60.0, 12.0, "Helvetica"),
            ];

            let result = LayoutAnalyzer::detect_headings(&stats, lines);
            assert!(
                !result[1].is_heading,
                "{marker:?} opens a list item, not a heading"
            );
        }
    }

    /// A dash printed against a digit, or against a decimal point and a digit, is a minus
    /// sign — with the hyphen-minus, the minus sign, the figure and en dashes.
    #[test]
    fn a_dash_against_a_number_is_its_sign() {
        for signed in [
            "-0.2 4.5",
            "-12",
            "-.5",
            "  -3.1",
            "\u{2212}0.8 3.1",
            "\u{2013}0.7",
            "\u{2012}4",
            "\u{FF0D}2",
        ] {
            assert!(opens_with_signed_number(signed), "{signed:?}");
            assert!(!opens_a_list_item(signed), "{signed:?} is not a list item");
            assert!(detect_list_marker(signed).is_none(), "{signed:?}");
        }
    }

    /// A dash with a space after it is a marker whatever follows; so is a dash glued to a
    /// word (a bullet drawn without a gap), and a dash before a lone point. The em dash is
    /// never a sign.
    #[test]
    fn a_dash_before_a_space_or_a_word_is_a_list_marker() {
        for (item, rest) in [
            ("- 2023.1.12일 실시한 점검", "2023.1.12일 실시한 점검"),
            ("\u{2013} 0.3 하락", "0.3 하락"),
            ("-외화 유동성 점검", "외화 유동성 점검"),
            ("-item", "item"),
            ("-. trailing", ". trailing"),
            ("\u{2014}5 items", "5 items"),
        ] {
            assert!(!opens_with_signed_number(item), "{item:?}");
            let m = detect_list_marker(item).unwrap_or_else(|| panic!("{item:?} is a bullet"));
            assert_eq!(m.ordered_number, None);
            assert_eq!(&item[m.prefix_len..], rest);
        }
        assert!(!opens_with_signed_number("-"));
        assert!(!opens_with_signed_number(""));
        assert!(!opens_with_signed_number("5"));
    }

    /// A large line that opens with a negative number is not kept from being a heading as
    /// if it were a list item — the exclusion is for list items.
    #[test]
    fn test_detect_headings_does_not_take_a_signed_number_for_a_list_marker() {
        let stats = body_12pt_stats(&[20.0]);
        let lines = vec![
            line_at("Body text.", 100.0, 12.0, "Helvetica"),
            line_at("-3.9% growth forecast", 80.0, 20.0, "Helvetica"),
            line_at("Body text.", 60.0, 12.0, "Helvetica"),
        ];
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(result[1].is_heading, "the size makes it a heading");
    }

    #[test]
    fn test_detect_list_marker_bullet() {
        let m = detect_list_marker("- first item").expect("bullet should match");
        assert_eq!(m.ordered_number, None);
        assert_eq!(&"- first item"[m.prefix_len..], "first item");
    }

    #[test]
    fn test_detect_list_marker_ordered() {
        let m = detect_list_marker("12) twelfth item").expect("ordered marker should match");
        assert_eq!(m.ordered_number, Some(12));
        assert_eq!(&"12) twelfth item"[m.prefix_len..], "twelfth item");
    }

    /// A number drawn against its item's first word, with no gap between them, is a marker
    /// the way a bullet drawn against it is.
    #[test]
    fn a_number_against_a_word_is_a_list_marker() {
        for (item, number, rest) in [
            ("1.First numbered", 1, "First numbered"),
            ("12)Twelfth item", 12, "Twelfth item"),
            ("3.가나다", 3, "가나다"),
        ] {
            let m = detect_list_marker(item).unwrap_or_else(|| panic!("{item:?} is an item"));
            assert_eq!(m.ordered_number, Some(number));
            assert_eq!(&item[m.prefix_len..], rest);
        }
        for text in [
            "1.5cm gap",
            "2.0",
            "3.)",
            "4.-5",
            "2.x is deprecated",
            "3.B for",
            "12)twelfth item",
        ] {
            assert!(detect_list_marker(text).is_none(), "{text:?}");
        }
    }

    #[test]
    fn test_detect_list_marker_rejects_a_decimal_number() {
        assert!(detect_list_marker("1.5cm gap").is_none());
    }

    #[test]
    fn test_detect_list_marker_rejects_a_four_digit_year() {
        assert!(detect_list_marker("2024. 01. 15").is_none());
    }

    #[test]
    fn test_detect_list_marker_rejects_plain_prose() {
        assert!(detect_list_marker("Regular paragraph text.").is_none());
    }

    #[test]
    fn test_finish_block_classifies_bullet_as_list_item_with_marker_stripped() {
        let lines = vec![line_at("• Buy milk", 100.0, 12.0, "Helvetica")];
        let block = LayoutAnalyzer::finish_block(lines);
        assert_eq!(block.block_type, BlockType::ListItem);
        assert_eq!(block.list_item_number, None);
        assert_eq!(block.list_item_text(), "Buy milk");
    }

    #[test]
    fn test_finish_block_classifies_ordered_marker_as_list_item_with_number() {
        let lines = vec![line_at("3. Third step", 100.0, 12.0, "Helvetica")];
        let block = LayoutAnalyzer::finish_block(lines);
        assert_eq!(block.block_type, BlockType::ListItem);
        assert_eq!(block.list_item_number, Some(3));
        assert_eq!(block.list_item_text(), "Third step");
    }

    /// The second half of a page range wrapped onto its own line reads like an
    /// ordered marker (`306.`). Nothing continues it, so it is the end of the
    /// previous item — as an item of its own it was stripped to nothing and lost.
    #[test]
    fn test_push_block_keeps_a_lone_number_with_the_block_before() {
        let mut blocks = Vec::new();
        let item = |text: &str, y: f32| vec![line_at(text, y, 9.0, "Times")];
        LayoutAnalyzer::push_block(
            &mut blocks,
            item("24. Massagué J. Nature 2004; 432: 298-", 600.0),
            14.0,
        );
        LayoutAnalyzer::push_block(&mut blocks, item("306.", 586.0), 14.0);
        LayoutAnalyzer::push_block(
            &mut blocks,
            item("25. Wakefield LM, Roberts AB.", 572.0),
            14.0,
        );

        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].list_item_number, Some(24));
        assert!(
            blocks[0].text().ends_with("298- 306."),
            "{}",
            blocks[0].text()
        );
        assert_eq!(blocks[1].list_item_number, Some(25));
    }

    /// A marker on its own line whose item text follows on the next lines is still
    /// an item: those lines joined its block before `push_block` saw it.
    #[test]
    fn test_push_block_keeps_a_marker_line_that_its_text_continues() {
        let mut blocks = Vec::new();
        LayoutAnalyzer::push_block(
            &mut blocks,
            vec![line_at("Intro text.", 600.0, 9.0, "Times")],
            14.0,
        );
        LayoutAnalyzer::push_block(
            &mut blocks,
            vec![
                line_at("01.", 586.0, 9.0, "Times"),
                line_at("Item text", 572.0, 9.0, "Times"),
            ],
            14.0,
        );

        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[1].block_type, BlockType::ListItem);
        assert_eq!(blocks[1].list_item_number, Some(1));
    }

    /// A lone number far below the block before is not its continuation.
    /// A page with a title, two lines of text and a figure: the gap under the title is almost
    /// twice the text's pitch, but the jump over the figure makes the page's spacings no guide.
    #[test]
    fn a_title_set_off_from_the_lines_around_it_is_a_block_of_its_own() {
        let lines = vec![
            line_at("Print vs. Digital", 727.0, 11.5, "Montserrat"),
            line_at(
                "Why do some researchers abhor digital and favor print,",
                694.6,
                11.5,
                "Montserrat",
            ),
            line_at(
                "or vice-versa? The classic debate was necessary.",
                677.3,
                11.5,
                "Montserrat",
            ),
            line_at("format.", 402.8, 11.5, "Montserrat"),
        ];
        let blocks = LayoutAnalyzer::group_lines_into_blocks(lines);
        let texts: Vec<String> = blocks.iter().map(TextBlock::text).collect();
        assert_eq!(texts.len(), 3, "{texts:?}");
        assert_eq!(texts[0], "Print vs. Digital");
    }

    /// Double spacing is a pitch, not a paragraph break, however wide it is.
    #[test]
    fn evenly_double_spaced_lines_stay_one_block() {
        let lines: Vec<TextLine> = (0..6)
            .map(|i| {
                line_at(
                    "a line of double-spaced text",
                    700.0 - 26.0 * i as f32,
                    12.0,
                    "Times",
                )
            })
            .collect();
        assert_eq!(LayoutAnalyzer::group_lines_into_blocks(lines).len(), 1);
    }

    #[test]
    fn the_typical_line_spacing_is_not_pulled_up_by_a_jump_over_a_figure() {
        let lines = vec![
            line_at("one", 700.0, 11.0, "Times"),
            line_at("two", 685.0, 11.0, "Times"),
            line_at("three", 670.0, 11.0, "Times"),
            line_at("four", 400.0, 11.0, "Times"),
        ];
        assert_eq!(LayoutAnalyzer::calculate_avg_line_spacing(&lines), 15.0);
    }

    #[test]
    fn a_block_of_one_line_of_bold_capitals_is_a_heading_however_long() {
        let title = "ARE CIGARETTE SMOKERS HYPERBOLIC TIME DISCOUNTERS?";
        let block = LayoutAnalyzer::finish_block(vec![line_at(title, 500.0, 11.0, "Lato-Bold")]);
        assert_eq!(block.block_type, BlockType::Heading);
        // Not bold, or not all capitals: a line of its own, not a title.
        for (text, font) in [
            (title, "Lato"),
            ("Are Cigarette Smokers Discounters?", "Lato-Bold"),
        ] {
            let block = LayoutAnalyzer::finish_block(vec![line_at(text, 500.0, 11.0, font)]);
            assert_eq!(block.block_type, BlockType::Paragraph, "{text} in {font}");
        }
    }

    #[test]
    fn test_push_block_does_not_reach_across_a_paragraph_gap() {
        let mut blocks = Vec::new();
        LayoutAnalyzer::push_block(
            &mut blocks,
            vec![line_at("Body text.", 600.0, 9.0, "Times")],
            14.0,
        );
        LayoutAnalyzer::push_block(&mut blocks, vec![line_at("12.", 500.0, 9.0, "Times")], 14.0);
        assert_eq!(blocks.len(), 2);
        // Kept as text, not as an item that strips to nothing.
        assert_eq!(blocks[1].block_type, BlockType::Paragraph);
        assert_eq!(blocks[1].text(), "12.");
    }

    /// A numbered *heading* ("1. Introduction", large font) must stay a heading —
    /// `detect_headings` already decided that before `finish_block` ever runs, and an
    /// ordered-marker line isn't excluded there the way a bullet line is (see the doc
    /// comment on `finish_block`).
    #[test]
    fn test_finish_block_a_numbered_heading_stays_a_heading() {
        let mut line = line_at("1. Introduction", 100.0, 20.0, "Helvetica");
        line.is_heading = true;
        line.heading_level = 1;
        let block = LayoutAnalyzer::finish_block(vec![line]);
        assert_eq!(block.block_type, BlockType::Heading);
    }

    /// Sibling lines of the same size are a run — a table column, a list, a paragraph whose
    /// body font drifts between cells — and a heading normally sits alone in its size cohort.
    #[test]
    fn test_detect_headings_suppresses_a_line_with_a_same_size_neighbour() {
        let stats = body_12pt_stats(&[16.0]);
        let lines = vec![
            line_at("Body text.", 100.0, 12.0, "Helvetica"),
            line_at("Cell one of a row", 80.0, 16.0, "Helvetica"),
            line_at("Cell two of a row", 60.0, 16.0, "Helvetica"),
        ];

        let result = LayoutAnalyzer::detect_headings(&stats, lines);

        assert!(
            !result[1].is_heading && !result[2].is_heading,
            "16pt is under body + 6.0, so a same-size neighbour suppresses both"
        );
    }

    /// Two titles of one size with a table taken out between them are next to each other in
    /// the list of lines, but not on the page: neither is the other's sibling. Without the
    /// table between them they still are.
    #[test]
    fn test_detect_headings_keeps_same_size_titles_a_table_stands_between() {
        let stats = body_12pt_stats(&[16.0]);
        let lines = || {
            vec![
                line_at("Table 13.2. Effect of cations", 700.0, 16.0, "Helvetica"),
                line_at("Activity 4. Determining CEC", 560.0, 16.0, "Helvetica"),
                line_at("Body text follows the title.", 540.0, 12.0, "Helvetica"),
            ]
        };
        let table = |left: f32| TakenTable {
            top: 690.0,
            left,
            right: left + 1000.0,
            ruled: true,
            unlabelled: false,
        };
        let result = LayoutAnalyzer::detect_headings_around(&stats, lines(), &[table(0.0)]);
        assert!(result[0].is_heading && result[1].is_heading);
        // In the other column it stands beside them, and they are neighbours again.
        let result = LayoutAnalyzer::detect_headings_around(&stats, lines(), &[table(2000.0)]);
        assert!(!result[0].is_heading && !result[1].is_heading);
        let result = LayoutAnalyzer::detect_headings(&stats, lines());
        assert!(!result[0].is_heading && !result[1].is_heading);
    }

    /// A bold column head left over a table is not the line above the bold title under it.
    #[test]
    fn test_detect_headings_keeps_a_bold_title_under_a_table_with_a_bold_head() {
        let stats = body_12pt_stats(&[]);
        let lines = || {
            vec![
                line_at("Tube Water Glucose Yeast", 700.0, 12.0, "Helvetica-Bold"),
                line_at("Steps of the method:", 560.0, 12.0, "Helvetica-Bold"),
                line_at("Body text follows the title.", 545.0, 12.0, "Helvetica"),
            ]
        };
        let table = TakenTable {
            top: 690.0,
            left: 0.0,
            right: 1000.0,
            ruled: false,
            unlabelled: false,
        };
        let result = LayoutAnalyzer::detect_headings_around(&stats, lines(), &[table]);
        assert!(result[1].is_heading);
        let result = LayoutAnalyzer::detect_headings(&stats, lines());
        assert!(!result[1].is_heading);
    }

    fn table_at(top: f32, unlabelled: bool) -> TakenTable {
        TakenTable {
            top,
            left: 0.0,
            right: 1000.0,
            ruled: false,
            unlabelled,
        }
    }

    #[test]
    fn a_bold_line_right_over_a_table_titles_it() {
        let stats = body_12pt_stats(&[]);
        let titled = |title: &str, table: TakenTable| {
            let lines = vec![
                line_at("Body text before the title.", 720.0, 12.0, "Helvetica"),
                line_at(title, 700.0, 12.0, "Helvetica-Bold"),
                line_at("Next steps", 400.0, 12.0, "Helvetica-Bold"),
            ];
            LayoutAnalyzer::detect_headings_around(&stats, lines, &[table])[1].is_heading
        };
        assert!(titled("What was decided", table_at(675.0, false)));
        // Its caption, the labels of its columns, or a line far above it do not.
        assert!(!titled("Table 2. Decisions", table_at(675.0, false)));
        assert!(!titled("표 2 결정 사항", table_at(675.0, false)));
        assert!(!titled("What was decided", table_at(675.0, true)));
        assert!(!titled("What was decided", table_at(600.0, false)));
    }

    #[test]
    fn sections_that_hold_only_tables_keep_their_titles() {
        let lines = |size: f32| {
            vec![
                line_at("Body text before the title.", 720.0, 12.0, "Helvetica"),
                line_at("1. 증상별 조치", 700.0, size, "Batang"),
                line_at("2. 연락처", 400.0, size, "Batang"),
            ]
        };
        let tables = [table_at(675.0, false), table_at(375.0, false)];
        for size in [13.0, 15.0] {
            let stats = body_12pt_stats(&[size]);
            let result = LayoutAnalyzer::detect_headings_around(&stats, lines(size), &tables);
            assert!(result[1].is_heading && result[2].is_heading, "{size}");
        }
    }

    #[test]
    fn a_chapter_right_over_its_first_article_is_a_title() {
        let stats = body_12pt_stats(&[]);
        let headings = |upper: &str, font: &str| {
            let lines = vec![
                line_at("Body text before the title.", 730.0, 12.0, "Helvetica"),
                line_at(upper, 700.0, 12.0, font),
                line_at("제1조(점검)", 675.0, 12.0, font),
                line_at(
                    "담당자는 주 1회 보호구의 상태를 기록하여",
                    655.0,
                    12.0,
                    "Batang",
                ),
            ];
            let result = LayoutAnalyzer::detect_headings(&stats, lines);
            [result[1].is_heading, result[2].is_heading]
        };
        assert_eq!(headings("제1장 총칙", "Batang"), [true, true]);
        assert_eq!(headings("제1장 총칙", "Batang-Bold"), [true, true]);
        assert!(!headings("제1장 총칙은 다음과 같다.", "Batang")[0]);
        assert!(!headings("제1장 총칙 3", "Batang")[0]);
    }

    /// A line of running text may end in a number; an entry of a contents page is short.
    #[test]
    fn a_title_stands_over_text_that_ends_in_a_number() {
        let stats = body_12pt_stats(&[]);
        let titled = |below: &str| {
            let lines = vec![
                line_at("Body text before the title.", 720.0, 12.0, "Helvetica"),
                line_at("2.1 산세", 700.0, 13.0, "Batang"),
                line_at(below, 680.0, 12.0, "Batang"),
            ];
            LayoutAnalyzer::detect_headings(&stats, lines)[1].is_heading
        };
        assert!(titled(
            "안전관리자는 버튼의 작동을 기록하여 보관한다. 이 절차는 2026"
        ));
        assert!(!titled("2.2 농도 관리 7"));
    }

    /// A title wrapped over two lines is one heading, not two siblings: the second line opens
    /// in lowercase or a bracket, or the first breaks after a word no title ends on.
    #[test]
    fn test_detect_headings_keeps_a_title_wrapped_over_two_lines() {
        let stats = body_12pt_stats(&[16.0]);
        for (first, second) in [
            ("Observations from the Spitzer Space Telescope", "(SST)."),
            ("Balance of wood pellets and", "Cost Structure"),
            ("Supply and demand of wood", "pellets in Japan"),
        ] {
            let lines = vec![
                line_at("Body text before.", 120.0, 12.0, "Helvetica"),
                line_at(first, 100.0, 16.0, "Helvetica"),
                line_at(second, 82.0, 16.0, "Helvetica"),
                line_at("Body text after.", 60.0, 12.0, "Helvetica"),
            ];
            let result = LayoutAnalyzer::detect_headings(&stats, lines);
            assert!(
                result[1].is_heading && result[2].is_heading,
                "{first} / {second}"
            );
        }
    }

    /// The first line of a title in bold capitals is too long for the rule for such a line, and
    /// the rest of it is not: the two are one title. A short line over a longer one is a title of
    /// its own, and three lines are a paragraph set in bold.
    #[test]
    fn test_detect_headings_joins_a_title_in_capitals_wrapped_after_a_full_line() {
        const FULL: &str = "STABLE RECOVERY GUARANTEES FOR BLIND DECONVOLUTION UNDER";
        const REST: &str = "RANDOM MASK ASSUMPTION";
        let stats = body_12pt_stats(&[]);
        let headings = |texts: &[&str], pitch: f32| -> Vec<bool> {
            let lines = texts
                .iter()
                .enumerate()
                .map(|(i, t)| line_at(t, 700.0 - i as f32 * pitch, 12.0, "Helvetica-Bold"))
                .collect();
            LayoutAnalyzer::detect_headings(&stats, lines)
                .iter()
                .map(|l| l.is_heading)
                .collect()
        };
        assert_eq!(headings(&[FULL, REST], 14.0), [true, true]);
        assert_eq!(headings(&[FULL, REST], 40.0), [false, true]);
        assert_eq!(headings(&[REST, FULL], 14.0), [true, false]);
        assert_eq!(headings(&[FULL, FULL, REST], 14.0), [false, false, true]);
    }

    /// A long line over a lowercase one is a paragraph going on, not a wrapped title — and a
    /// second line longer than the first is not how a title wraps.
    #[test]
    fn test_detect_headings_still_suppresses_lines_that_do_not_wrap_like_a_title() {
        let stats = body_12pt_stats(&[16.0]);
        for (first, second) in [
            (
                // Two columns read as one line: a heading on the left, body text on the right.
                "6.2. Expectations for Re-Hiring Employees they had no plans to re-hire and another 36% said",
                "they did not know whether they would re-hire",
            ),
            ("Short and", "a second line that runs on much longer than the first"),
        ] {
            let lines = vec![
                line_at(first, 100.0, 16.0, "Helvetica"),
                line_at(second, 82.0, 16.0, "Helvetica"),
            ];
            let result = LayoutAnalyzer::detect_headings(&stats, lines);
            assert!(!result[0].is_heading && !result[1].is_heading, "{first} / {second}");
        }
    }

    /// A section number set as a line of its own is not a same-size sibling of its title.
    #[test]
    fn test_detect_headings_does_not_let_a_bare_section_number_suppress_its_title() {
        let stats = body_12pt_stats(&[16.0]);
        let lines = vec![
            line_at("3.", 101.0, 16.0, "Helvetica"),
            line_at(
                "RECOLLECTION OF NATIONAL INITIATIVES",
                100.0,
                16.0,
                "Helvetica",
            ),
            line_at("Body text.", 80.0, 12.0, "Helvetica"),
        ];
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(result[1].is_heading);
    }

    /// The suppression above has an escape hatch: a line far enough above body size is a
    /// heading even next to another of its size, or a document with two adjacent headings
    /// would lose both.
    #[test]
    fn test_detect_headings_keeps_large_lines_despite_a_same_size_neighbour() {
        let stats = body_12pt_stats(&[24.0]);
        let lines = vec![
            line_at("Part I", 100.0, 24.0, "Helvetica"),
            line_at("Chapter One", 80.0, 24.0, "Helvetica"),
            line_at("Body text.", 60.0, 12.0, "Helvetica"),
        ];

        let result = LayoutAnalyzer::detect_headings(&stats, lines);

        assert!(result[0].is_heading && result[1].is_heading);
    }

    /// Uppercase stands in for bold. A PDF whose heading font has no bold variant marks the
    /// heading by setting it in capitals, and that is the only signal available.
    #[test]
    fn test_detect_headings_treats_uppercase_as_bold() {
        // 14pt is body + 2.0: short of the plain threshold (+2.5), past the bold one (+1.5).
        let stats = body_12pt_stats(&[14.0]);
        let mixed = LayoutAnalyzer::detect_headings(
            &stats,
            vec![
                line_at("Body text.", 100.0, 12.0, "Helvetica"),
                line_at("Introduction here", 80.0, 14.0, "Helvetica"),
                line_at("Body text.", 60.0, 12.0, "Helvetica"),
            ],
        );
        assert!(
            !mixed[1].is_heading,
            "14pt alone does not reach the plain threshold"
        );

        let upper = LayoutAnalyzer::detect_headings(
            &stats,
            vec![
                line_at("Body text.", 100.0, 12.0, "Helvetica"),
                line_at("INTRODUCTION HERE", 80.0, 14.0, "Helvetica"),
                line_at("Body text.", 60.0, 12.0, "Helvetica"),
            ],
        );
        assert!(
            upper[1].is_heading,
            "the same size in capitals qualifies through the bold threshold"
        );
    }

    /// A short line in the body face's bold, between plain lines, titles what follows.
    #[test]
    fn test_detect_headings_promotes_a_bold_run_in_title() {
        let stats = body_12pt_stats(&[20.0]);
        for title in [
            "Procedure:",
            "Steps for Using the Microscope",
            "Why use a microscope?",
            "Our Mission",
        ] {
            let result = LayoutAnalyzer::detect_headings(
                &stats,
                vec![
                    line_at("Body text before it.", 100.0, 12.0, "Helvetica"),
                    line_at(title, 80.0, 12.0, "Helvetica-Bold"),
                    line_at("Body text after it.", 60.0, 12.0, "Helvetica"),
                ],
            );
            assert!(result[1].is_heading, "{title:?}");
            assert_eq!(result[1].heading_level, 3, "{title:?}");
        }
    }

    /// Bold a step above the body titles what is under it whatever that is -- the title of its
    /// first part, a list -- but not beside bold text of its own size.
    #[test]
    fn bold_a_step_above_the_body_is_a_heading() {
        let stats = body_12pt_stats(&[20.0]);
        let page = |size: f32, below: f32| {
            vec![
                line_at("Body text before it.", 120.0, 12.0, "Helvetica"),
                line_at("Welcome!", 100.0, size, "Helvetica-Bold"),
                line_at("Its first part", 80.0, below, "Helvetica-Bold"),
                line_at("Body text after it.", 60.0, 12.0, "Helvetica"),
            ]
        };
        let titled = |lines| {
            let lines = LayoutAnalyzer::detect_headings(&stats, lines);
            [1, 2].map(|i: usize| lines[i].heading_mark.map(|mark| mark.sign))
        };
        let step = Some(HeadingSign::Step);
        assert_eq!(titled(page(13.1, 12.0)), [step, Some(HeadingSign::RunIn)]);
        assert_eq!(titled(page(12.0, 13.1)), [None, step]);
        assert_eq!(titled(page(12.0, 12.0)), [None, None]);
        assert_eq!(titled(page(13.1, 13.1)), [None, None]);
    }

    /// A keyword in bold on a line of its own among lines of code is code.
    #[test]
    fn a_bold_line_of_a_listing_titles_nothing() {
        let stats = body_12pt_stats(&[20.0]);
        let mut lines = vec![
            line_at("  call it", 100.0, 12.0, "Courier"),
            line_at("end", 86.0, 12.0, "Courier-Bold"),
            line_at("Body text after it.", 60.0, 12.0, "Helvetica"),
        ];
        for line in &mut lines[..2] {
            line.spans[0].is_monospace = true;
        }
        let result = LayoutAnalyzer::detect_headings(&stats, lines);
        assert!(!result[1].is_heading);
    }

    /// What a bold run-in title is not: a sentence, a line among bold lines (names, a bold
    /// paragraph, a contents page's entries), a line over another bold line, or a long one.
    #[test]
    fn test_detect_headings_leaves_other_bold_lines_as_text() {
        let stats = body_12pt_stats(&[20.0]);
        let cases: [(&str, &str, &str, &str); 4] = [
            (
                "Helvetica",
                "Note that this is a sentence.",
                "Helvetica",
                "a sentence",
            ),
            (
                "Helvetica-Bold",
                "Campaign",
                "Helvetica",
                "after a bold line",
            ),
            (
                "Helvetica",
                "Campaign",
                "Helvetica-Bold",
                "before a bold line",
            ),
            (
                "Helvetica",
                "A bold line that runs on for well over a dozen words of text here",
                "Helvetica",
                "a long line",
            ),
        ];
        for (before, title, after, why) in cases {
            let result = LayoutAnalyzer::detect_headings(
                &stats,
                vec![
                    line_at("Body text before it", 100.0, 12.0, before),
                    line_at(title, 80.0, 12.0, "Helvetica-Bold"),
                    line_at("Body text after it", 60.0, 12.0, after),
                ],
            );
            assert!(!result[1].is_heading, "{why}");
        }
    }

    /// A numbered section title set in the body face's bold at body size: no size signal,
    /// but the section number plus a line that is bold throughout marks it. The level
    /// follows the number's depth.
    #[test]
    fn test_detect_headings_promotes_a_bold_numbered_section_title() {
        let stats = body_12pt_stats(&[20.0]);
        for (title, level) in [
            ("5. The dynamics", 2),
            ("12 Conclusion", 2),
            ("III. Regulatory cholesterol", 2),
            ("3.1. Status of Business Operations", 3),
            ("3.2.6. SDGs Dissemination in Social Media", 4),
            ("01 - Find Open Educational Resources", 2),
            ("02- Prepare Your Content", 2),
            ("3) Results", 2),
        ] {
            let lines = vec![
                line_at("Body text before.", 100.0, 12.0, "Helvetica"),
                line_at(title, 80.0, 12.0, "Helvetica-Bold"),
                line_at("Body text after.", 60.0, 12.0, "Helvetica"),
            ];
            let result = LayoutAnalyzer::detect_headings(&stats, lines);
            assert!(result[1].is_heading, "{title:?} is a section title");
            assert_eq!(result[1].heading_level, level, "{title:?}");
        }
    }

    /// The same shapes that are not section titles: a numbered sentence, a number
    /// that starts running text, a year, the plain face, and a bold lead-in on a
    /// line that continues in the regular face.
    #[test]
    fn test_detect_headings_leaves_numbered_body_lines_alone() {
        let stats = body_12pt_stats(&[20.0]);
        let bold = |t: &str| line_at(t, 80.0, 12.0, "Helvetica-Bold");
        let lead_in = TextLine::from_spans(vec![
            TextSpan::new(
                "2. Definition.".into(),
                0.0,
                80.0,
                12.0,
                "Helvetica-Bold".into(),
            ),
            TextSpan::new(
                " A universe is a chain of states with an extra property".into(),
                90.0,
                80.0,
                12.0,
                "Helvetica".into(),
            ),
        ]);
        for line in [
            bold("1. Install the package and run it."),
            bold("12 apples were sold that day"),
            bold("2024 Annual Report"),
            line_at("5. The dynamics", 80.0, 12.0, "Helvetica"),
            lead_in,
        ] {
            let text = line.text();
            let lines = vec![
                line_at("Body text before.", 100.0, 12.0, "Helvetica"),
                line,
                line_at("Body text after.", 60.0, 12.0, "Helvetica"),
            ];
            let result = LayoutAnalyzer::detect_headings(&stats, lines);
            assert!(!result[1].is_heading, "{text:?} is not a section title");
        }
    }

    /// Too few visible characters to be a heading — page furniture, a stray glyph, a rule.
    #[test]
    fn test_detect_headings_skips_lines_with_almost_no_text() {
        let stats = body_12pt_stats(&[20.0]);
        let lines = vec![
            line_at("Body text.", 100.0, 12.0, "Helvetica"),
            line_at("A.", 80.0, 20.0, "Helvetica"),
            line_at("Body text.", 60.0, 12.0, "Helvetica"),
        ];

        let result = LayoutAnalyzer::detect_headings(&stats, lines);

        assert!(!result[1].is_heading);
    }

    #[test]
    fn test_font_statistics() {
        let mut stats = FontStatistics::default();
        // Simulate body text (most common)
        for _ in 0..100 {
            stats.add_size(12.0);
        }
        // Simulate headings
        for _ in 0..5 {
            stats.add_size(18.0);
        }
        for _ in 0..3 {
            stats.add_size(24.0);
        }

        stats.analyze();

        assert!((stats.body_size - 12.0).abs() < 0.1);
        assert_eq!(stats.get_heading_level(12.0, false), 0);
        assert!(stats.get_heading_level(18.0, false) > 0);
        assert!(stats.get_heading_level(24.0, false) > 0);
    }

    #[test]
    fn test_text_span_bold_detection() {
        let span = TextSpan::new(
            "Test".to_string(),
            0.0,
            0.0,
            12.0,
            "Helvetica-Bold".to_string(),
        );
        assert!(span.is_bold);
        assert!(!span.is_italic);

        let span2 = TextSpan::new(
            "Test".to_string(),
            0.0,
            0.0,
            12.0,
            "Helvetica-Oblique".to_string(),
        );
        assert!(!span2.is_bold);
        assert!(span2.is_italic);
    }

    #[test]
    fn test_merge_fragmented_spans_single_chars() {
        // Simulate per-character rendering: "Hello" as 5 separate spans
        let spans: Vec<TextSpan> = "Hello"
            .chars()
            .enumerate()
            .map(|(i, c)| TextSpan {
                text: c.to_string(),
                links: Vec::new(),
                x: 100.0 + i as f32 * 6.0,
                y: 500.0,
                width: 0.0, // width=0 is the fragmentation signal
                width_measured: false,
                ink_width: None,
                font_size: 12.0,
                font_name: "Helvetica".to_string(),
                is_bold: false,
                is_italic: false,
                is_struck: false,
                is_annotation: false,
                is_monospace: false,
                direction: TextSpan::LEFT_TO_RIGHT,
                letter_spacing: 0.0,
            })
            .collect();

        let merged = merge_fragmented_spans(spans);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].text, "Hello");
    }

    #[test]
    fn test_merge_fragmented_spans_preserves_normal() {
        // Normal multi-character spans should not be merged unnecessarily
        let spans = vec![
            TextSpan {
                text: "Hello".to_string(),
                links: Vec::new(),
                x: 100.0,
                y: 500.0,
                width: 30.0,
                width_measured: true,
                ink_width: None,
                font_size: 12.0,
                font_name: "Helvetica".to_string(),
                is_bold: false,
                is_italic: false,
                is_struck: false,
                is_annotation: false,
                is_monospace: false,
                direction: TextSpan::LEFT_TO_RIGHT,
                letter_spacing: 0.0,
            },
            TextSpan {
                text: "World".to_string(),
                links: Vec::new(),
                x: 145.0, // gap indicates word space
                y: 500.0,
                width: 30.0,
                width_measured: true,
                ink_width: None,
                font_size: 12.0,
                font_name: "Helvetica".to_string(),
                is_bold: false,
                is_italic: false,
                is_struck: false,
                is_annotation: false,
                is_monospace: false,
                direction: TextSpan::LEFT_TO_RIGHT,
                letter_spacing: 0.0,
            },
        ];

        let merged = merge_fragmented_spans(spans);
        // Should not merge because fragmentation threshold is not met
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn test_attach_word_space_appends_once_on_the_same_baseline() {
        let mut spans = vec![TextSpan::new(
            "Hello".to_string(),
            0.0,
            500.0,
            12.0,
            "Helvetica".to_string(),
        )];

        attach_word_space(
            &mut spans,
            (0.0, 500.0),
            12.0,
            None,
            TextSpan::LEFT_TO_RIGHT,
        );
        assert_eq!(spans[0].text, "Hello ");

        attach_word_space(
            &mut spans,
            (0.0, 500.0),
            12.0,
            None,
            TextSpan::LEFT_TO_RIGHT,
        );
        assert_eq!(spans[0].text, "Hello ", "must not accumulate spaces");
    }

    #[test]
    fn test_attach_word_space_ignores_a_different_baseline() {
        let mut spans = vec![TextSpan::new(
            "Hello".to_string(),
            0.0,
            500.0,
            12.0,
            "Helvetica".to_string(),
        )];

        attach_word_space(
            &mut spans,
            (0.0, 400.0),
            12.0,
            None,
            TextSpan::LEFT_TO_RIGHT,
        );
        assert_eq!(spans[0].text, "Hello", "indentation is not a word gap");
    }

    #[test]
    fn test_merge_fragmented_spans_does_not_absorb_after_a_word_space() {
        let chars = ["H", "e", "l", "l", "o ", "W"];
        let xs = [0.0, 6.0, 12.0, 18.0, 24.0, 40.0];
        let spans: Vec<TextSpan> = chars
            .iter()
            .zip(xs)
            .map(|(c, x)| TextSpan::new(c.to_string(), x, 500.0, 12.0, "Helvetica".to_string()))
            .collect();

        let merged = merge_fragmented_spans(spans);

        assert_eq!(
            merged.len(),
            2,
            "a fragment ending in a space is a finished word"
        );
        assert_eq!(merged[0].text, "Hello ");
        assert_eq!(merged[1].text, "W");
    }

    fn span_at(text: &str, x: f32, width: f32) -> TextSpan {
        TextSpan {
            width,
            width_measured: true,
            ink_width: None,
            ..TextSpan::new(text.to_string(), x, 500.0, 12.0, "Helvetica".to_string())
        }
    }

    #[test]
    fn test_a_contents_entry_ends_at_its_page_reference() {
        for entry in [
            "Measurement Lab worksheet ........................ 3",
            "Foreword to the 2021 Edition . . . . . . . . . . . xi",
            "CellularBiology……………………………………32",
            "Appendix A .....................................XII",
            " .................. 33",
            // A long title leaves room for three spaced-out dots.
            "6.2 Resolution of Difficulties [A1] and [B1] . . . 23",
        ] {
            assert!(ends_a_contents_entry(entry), "{entry}");
        }
        for text in [
            // The first line of a wrapped entry: its leader is on the next line.
            "A cell is the smallest unit of life known to our planet.",
            // A number at the end of prose is not a page reference.
            "The sample was heated to 120",
            "as shown in Table 3",
            // An ellipsis in prose is three dots set solid, not a leader.
            "and so on... 12",
            "and so on … 12",
            // Two spaced dots are not yet a leader.
            "see . . 12",
            // A leader with nothing after it ends no entry yet.
            "Cellular Microscopy ...................",
            // Not a numeral: mixed-case roman letters, or a year-sized run of digits past four.
            "Chapter One ........ Mix",
            "Total ........ 123456",
        ] {
            assert!(!ends_a_contents_entry(text), "{text}");
        }
    }

    #[test]
    fn test_a_cell_loses_the_leader_at_its_edges_only() {
        assert_eq!(
            trim_leaders("1.5 Planar Graphs ......................."),
            "1.5 Planar Graphs"
        );
        assert_eq!(trim_leaders(". . . . . . 21"), "21");
        assert_eq!(trim_leaders("Results…………"), "Results");
        assert_eq!(trim_leaders("Difficulties [B1] . . ."), "Difficulties [B1]");
        // A cell of dots alone is its own content.
        assert_eq!(trim_leaders("  ....... "), ".......");
        assert_eq!(trim_leaders(". . ."), ". . .");
        // An ellipsis is not a leader, and dots inside the text are the text's own.
        assert_eq!(trim_leaders("and so on..."), "and so on...");
        assert_eq!(trim_leaders("1.2.3.4 Section"), "1.2.3.4 Section");
        assert_eq!(trim_leaders("U.S.A."), "U.S.A.");
    }

    #[test]
    fn test_contents_entries_set_at_body_pitch_are_separate_blocks() {
        // Same font, same pitch, same margin: only the page reference ends each entry. The
        // wrapped entry stays one block across its two lines.
        let line = |text: &str, y: f32| {
            TextLine::from_spans(vec![TextSpan::new(
                text.to_string(),
                72.0,
                y,
                12.0,
                "Arial-Black".to_string(),
            )])
        };
        let lines = vec![
            line("Measurement Lab worksheet ................ 3", 700.0),
            line("Scientific Method Lab .................... 6", 686.0),
            line("A cell is the smallest unit of life known", 672.0),
            line(" ........................................ 33", 658.0),
            line("Cellular Microscopy ...................... 34", 644.0),
        ];
        let blocks = LayoutAnalyzer::group_lines_into_blocks(lines);
        let texts: Vec<String> = blocks.iter().map(|b| b.text()).collect();
        assert_eq!(blocks.len(), 4, "{texts:#?}");
        assert!(
            texts[2].starts_with("A cell") && texts[2].ends_with("33"),
            "{texts:#?}"
        );
    }

    #[test]
    fn a_contents_entry_without_a_leader_ends_among_entries_with_one() {
        let span = |text: &str, x: f32, y: f32| {
            TextSpan::new(text.to_string(), x, y, 12.0, "Arial-Bold".to_string())
        };
        let part = |text: &str, number: &str, y: f32| {
            TextLine::from_spans(vec![span(text, 72.0, y), span(number, 500.0, y)])
        };
        let section = |text: &str, y: f32| {
            let mut span = span(text, 88.0, y);
            span.width = 500.0 + 6.672 - 88.0;
            TextLine::from_spans(vec![span])
        };
        let lines = vec![
            part("1 Introduction", "3", 700.0),
            part("2 Model architecture and data", "3", 665.0),
            section("2.1 Quantization . . . . . . . . . . . . . 4", 640.0),
            section("2.2 Architecture . . . . . . . . . . . . . 4", 625.0),
        ];
        let blocks = LayoutAnalyzer::group_lines_into_blocks(lines);
        let texts: Vec<String> = blocks.iter().map(|b| b.text()).collect();
        assert_eq!(blocks.len(), 4, "{texts:#?}");
    }

    #[test]
    fn test_from_spans_keeps_a_toc_leader_as_printed() {
        // A table-of-contents leader is the document's own text: the line reads as the
        // page prints it. Rewriting it is the opt-in cleanup's `remove_toc`, never layout's.
        let line = TextLine::from_spans(vec![
            span_at("Chapter 1", 100.0, 54.0),
            span_at("....................", 160.0, 120.0),
            span_at("6", 290.0, 6.0),
        ]);

        assert_eq!(line.text(), "Chapter 1 .................... 6");
    }

    /// A page set like a report with an outer-edge folio: a body column from x 68 to 255 in
    /// 9.3pt type, and `extra` runs beside it.
    fn margin_page(extra: Vec<TextSpan>) -> Vec<TextSpan> {
        let run = |text: &str, x: f32, y: f32, width: f32| TextSpan {
            width,
            width_measured: true,
            ink_width: None,
            ..TextSpan::new(text.to_string(), x, y, 9.3, "Body".to_string())
        };
        let mut spans = vec![
            run("국내", 68.0, 560.0, 18.6),
            run("경제는 소비 회복세가 더디고", 92.0, 546.0, 163.0),
            run("건설투자가 부진하겠지만", 68.0, 532.0, 120.0),
        ];
        spans.extend(extra);
        spans
    }

    fn omitted_chars(spans: &mut Vec<TextSpan>) -> u32 {
        filter_header_footer_spans(spans, REPORT_PAGE, None)
            .iter()
            .map(Omitted::chars)
            .sum()
    }

    const REPORT_PAGE: super::super::backend::PageBox = super::super::backend::PageBox {
        llx: 0.0,
        lly: 0.0,
        urx: 533.0,
        ury: 728.0,
    };

    fn number(text: &str, x: f32, y: f32, size: f32) -> TextSpan {
        TextSpan {
            width: estimate_text_width(text, size),
            width_measured: true,
            ink_width: None,
            ..TextSpan::new(text.to_string(), x, y, size, "Body".to_string())
        }
    }

    fn texts(spans: &[TextSpan]) -> Vec<&str> {
        spans.iter().map(|s| s.text.trim()).collect()
    }

    #[test]
    fn margin_filter_counts_removed_characters_without_whitespace() {
        let mut spans = margin_page(vec![
            number("Page 12", 300.0, 710.0, 8.6),
            number("- 12 -", 300.0, 20.0, 8.6),
            number("   ", 400.0, 20.0, 8.6),
        ]);
        assert_eq!(omitted_chars(&mut spans), 10);
        assert_eq!(spans.len(), 3);
        assert_eq!(omitted_chars(&mut spans), 0);
    }

    /// The folio on the outer edge shares a body line's baseline; it goes, as a folio at the
    /// foot of the page does.
    /// `text` drawn a letter at a time from `x`, each half an em wide, a space moving on by
    /// `space` ems.
    fn in_letters(text: &str, x: f32, y: f32, size: f32, space: f32) -> Vec<TextSpan> {
        let mut at = x;
        let mut spans = Vec::new();
        for c in text.chars() {
            if c == ' ' {
                at += size * space;
                continue;
            }
            let mut span = TextSpan::new(c.to_string(), at, y, size, "F".into());
            span.width = size * 0.5;
            at += span.width;
            spans.push(span);
        }
        spans
    }

    fn joined(spans: &[TextSpan]) -> String {
        spans.iter().map(|s| s.text.as_str()).collect()
    }

    /// The last digits of a line drawn in pieces lie in the side margin or the edge band by
    /// themselves; they are no page number.
    #[test]
    fn digits_of_a_line_drawn_in_pieces_are_kept() {
        for (line, space) in [
            ("Total 1,250,000", 0.25),
            ("Call 02-1234-5671", 0.25),
            ("No. 2026-031", 0.4),
            ("Extension 317", 0.25),
        ] {
            for y in [546.0, 20.0] {
                let mut spans = margin_page(vec![]);
                let body = spans.len();
                spans.extend(in_letters(line, 440.0, y, 9.0, space));
                filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
                assert_eq!(joined(&spans[body..]), line.replace(' ', ""), "at {y}");
            }
        }
    }

    /// `line` drawn a glyph at a time from `x`, `room` ems after each, its spaces glyphs too and
    /// `stretch` ems wider.
    fn letter_spaced(line: &str, y: f32, room: f32, stretch: f32) -> Vec<TextSpan> {
        const SIZE: f32 = 10.0;
        let (mut at, mut spans) = (72.0, Vec::<TextSpan>::new());
        for c in line.chars() {
            if c == ' ' {
                let space = Some(SIZE * 0.28);
                attach_word_space(&mut spans, (at, y), SIZE, space, TextSpan::LEFT_TO_RIGHT);
                at += SIZE * (0.28 + room + stretch);
                continue;
            }
            let mut span = TextSpan::new(c.to_string(), at, y, SIZE, "F".into());
            span.width = SIZE * if "il".contains(c) { 0.22 } else { 0.55 };
            span.width_measured = true;
            at += span.width + SIZE * room;
            spans.push(span);
        }
        spans
    }

    fn line_texts(spans: Vec<TextSpan>) -> Vec<String> {
        let mut lines: Vec<(f32, String)> = Vec::new();
        for span in coalesce_runs(spans) {
            match lines.last_mut() {
                Some((y, text)) if *y == span.y => {
                    text.push_str(if text.ends_with(' ') { "" } else { "|" });
                    text.push_str(&span.text);
                }
                _ => lines.push((span.y, span.text)),
            }
        }
        lines.into_iter().map(|(_, text)| text).collect()
    }

    #[test]
    fn letters_set_apart_evenly_are_words_still() {
        for room in [0.1, 0.15, 0.2, 0.3] {
            for stretch in [0.0, 0.35] {
                let mut spans =
                    letter_spaced("leave the building by the stair", 700.0, room, stretch);
                // Too short to show its own room, and held to the page's.
                spans.extend(letter_spaced("at once", 680.0, room, stretch));
                assert_eq!(
                    line_texts(spans),
                    ["leave the building by the stair", "at once"],
                    "{room} {stretch}"
                );
            }
        }
    }

    /// What stands evenly apart without a word gap between, or with signs between, is no text set
    /// with room after its letters.
    #[test]
    fn single_letters_and_formulas_stay_apart() {
        let drawn = |spans: Vec<TextSpan>| coalesce_runs(spans).len();
        assert_eq!(drawn(letter_spaced("abcdefgh", 700.0, 0.3, 0.0)), 8);
        assert_eq!(
            drawn(letter_spaced("a=b+c-d=e+f-g=h", 700.0, 0.28, 0.0)),
            15
        );
        // Scripts between the letters.
        let mut product = letter_spaced("abcd efgh ijkm", 700.0, 0.3, 0.0);
        let scripts: Vec<TextSpan> = product
            .iter()
            .map(|s| TextSpan {
                font_size: 7.0,
                width: 2.5,
                x: s.x + s.width,
                y: 698.0,
                ..s.clone()
            })
            .collect();
        product.extend(scripts);
        assert_eq!(drawn(product), 24);
    }

    /// A page number drawn a digit at a time is one, on its own or set apart from the title of
    /// a running foot.
    #[test]
    fn a_page_number_drawn_in_pieces_is_removed() {
        for (line, kept) in [("121", ""), ("Finance 121", "Finance")] {
            let mut spans = margin_page(vec![]);
            let body = spans.len();
            spans.extend(in_letters(line, 300.0, 20.0, 9.0, 0.55));
            filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
            assert_eq!(joined(&spans[body..]), kept, "{line}");
        }
    }

    /// A number between dashes is one, with the three of them drawn half an em and more apart; a
    /// row of a table that has a dash for no value is not.
    #[test]
    fn a_page_number_drawn_apart_from_its_dashes_is_removed() {
        let left = |apart: f32| {
            let mut spans = margin_page(vec![]);
            let body = spans.len();
            spans.push(number("-", 280.0, 45.0, 10.0));
            spans.push(number("3", 283.3 + apart, 45.0, 10.0));
            spans.push(number("-", 288.9 + 2.0 * apart, 45.0, 10.0));
            filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
            joined(&spans[body.min(spans.len())..])
        };
        assert_eq!(left(5.1), "");
        assert_eq!(left(60.0), "-3-");
    }

    /// What is left at the margins of a page of body text with `rows` -- a label at x 57 and a
    /// figure at x 400 -- one under another, the last on baseline `last`, and `extra` besides.
    fn after_rows(rows: &[(&str, &str)], last: f32, extra: Vec<TextSpan>) -> Vec<String> {
        let mut spans = margin_page(vec![]);
        let body = spans.len();
        for (up, (label, figure)) in rows.iter().rev().enumerate() {
            let y = last + up as f32 * 18.0;
            spans.push(number(label, 57.0, y, 11.0));
            spans.push(number(figure, 400.0, y, 11.0));
        }
        spans.extend(extra);
        filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
        spans[body.min(spans.len())..]
            .iter()
            .map(|s| s.text.clone())
            .collect()
    }

    /// The last row of a table that runs to the end of the page is no page number, however near
    /// the edge it stands.
    #[test]
    fn the_figure_of_a_tables_last_row_is_kept() {
        for total in ["1250", "12515", "7"] {
            for last in [18.0, 30.0, 52.0, 90.0] {
                let rows = [("Part H", "1318"), ("Part I", "1932"), ("Total", total)];
                let left = after_rows(&rows, last, vec![]);
                // Figures of unlike lengths share the edge they start from.
                assert!(
                    left.iter().any(|t| t == total),
                    "{total} at {last}: {left:?}"
                );
            }
        }
    }

    /// The page after opens with the table's next row.
    #[test]
    fn the_figure_of_a_tables_first_row_is_kept() {
        let mut spans = margin_page(vec![]);
        for (down, (label, figure)) in [("Part J", "844"), ("Part K", "120"), ("Part L", "77")]
            .iter()
            .enumerate()
        {
            let y = 700.0 - down as f32 * 18.0;
            spans.push(number(label, 57.0, y, 11.0));
            spans.push(number(figure, 400.0, y, 11.0));
        }
        filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
        assert!(texts(&spans).contains(&"844"), "{:?}", texts(&spans));
    }

    /// A short contents list at the foot of a page, its numbers in the side margin: the first
    /// entry has no number before it.
    #[test]
    fn the_numbers_of_a_short_list_at_the_foot_are_all_kept() {
        for size in [8.8, 9.7] {
            let mut spans = margin_page(vec![]);
            for (down, (label, page)) in [("Policy rate", "45"), ("Lending", "48"), ("Other", "49")]
                .iter()
                .enumerate()
            {
                let y = 97.0 - down as f32 * 18.0;
                spans.push(number(label, 187.0, y, 9.7));
                spans.push(number(page, 466.0, y, size));
            }
            filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
            for page in ["45", "48", "49"] {
                assert!(texts(&spans).contains(&page), "{page}: {:?}", texts(&spans));
            }
        }
    }

    /// A table whose head and one row end the page has no other figure to be in line with.
    #[test]
    fn a_row_alone_under_its_tables_head_is_kept() {
        let left = after_rows(&[("Item", "Quantity"), ("Part J", "844")], 30.0, vec![]);
        assert!(left.iter().any(|t| t == "844"), "{left:?}");
    }

    /// The page's own number, under the table, goes, and takes no row with it.
    #[test]
    fn a_page_number_under_a_table_is_removed_alone() {
        let rows = [("Part H", "318"), ("Part I", "932"), ("Total", "1250")];
        let left = after_rows(&rows, 60.0, vec![number("7", 264.0, 22.0, 11.0)]);
        assert!(left.iter().any(|t| t == "1250"), "{left:?}");
        assert!(!left.iter().any(|t| t == "7"), "{left:?}");
    }

    /// A running foot is a line like a row's, with nothing in line with its number.
    #[test]
    fn a_running_foot_in_line_with_no_column_still_goes() {
        let left = after_rows(&[("Annual report", "317")], 30.0, vec![]);
        assert_eq!(left, ["Annual report"]);
        // Nor does a number that stands by itself give it a column.
        let tab = vec![number("316", 400.0, 54.0, 11.0)];
        let left = after_rows(&[("Annual report", "317")], 30.0, tab);
        assert!(!left.iter().any(|t| t == "317"), "{left:?}");
    }

    /// A damaged file can place a run nowhere.
    #[test]
    fn a_run_without_a_place_does_not_hold_up_the_page_numbers() {
        let mut spans = margin_page(vec![number("46", f32::NAN, f32::NAN, 8.6)]);
        filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
        assert!(spans.len() >= 3);
    }

    #[test]
    fn a_page_number_in_the_side_margin_is_removed() {
        let mut spans = margin_page(vec![
            number("46", 30.0, 546.0, 8.6),
            number("47", 495.0, 546.0, 8.6),
        ]);
        filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
        assert_eq!(
            texts(&spans),
            [
                "국내",
                "경제는 소비 회복세가 더디고",
                "건설투자가 부진하겠지만"
            ]
        );
    }

    /// A section number hanging in the margin beside its bold heading stays with it.
    #[test]
    fn a_section_number_hanging_beside_its_heading_is_kept() {
        let mut heading =
            TextSpan::new("Results".to_string(), 68.0, 600.0, 9.3, "Body-Bold".into());
        heading.width = 40.0;
        heading.width_measured = true;
        let mut spans = margin_page(vec![heading, number("3", 50.0, 600.0, 9.3)]);
        filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
        assert!(texts(&spans).contains(&"3"));
    }

    /// Numbers down a margin beside many lines are line numbers, not a folio.
    #[test]
    fn line_numbers_down_the_margin_are_kept() {
        let mut spans = margin_page(
            (0..3)
                .map(|i| number(&(i + 1).to_string(), 40.0, 560.0 - i as f32 * 14.0, 8.6))
                .collect(),
        );
        filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
        assert_eq!(texts(&spans).iter().filter(|t| t.len() == 1).count(), 3);
    }

    /// A number inside the text's extent — a table's cell, a figure's label — is text.
    #[test]
    fn a_number_within_the_text_is_kept() {
        let mut spans = margin_page(vec![number("46", 200.0, 518.0, 9.3)]);
        filter_header_footer_spans(&mut spans, REPORT_PAGE, None);
        assert!(texts(&spans).contains(&"46"));
    }

    #[test]
    fn a_font_counts_its_lost_codes_up_to_the_u32_maximum() {
        let (mut runs, mut fonts) = (0, Vec::new());
        for codes in [u32::MAX, 1] {
            note_suppression(
                TextSuppression::BinaryDensity,
                codes,
                &TextState::default(),
                &mut runs,
                &mut fonts,
            );
        }
        assert_eq!((runs, fonts.len(), fonts[0].runs), (2, 1, 2));
        assert_eq!(fonts[0].codes, u32::MAX);
    }
}
