use std::sync::Arc;

use super::layout::{ScriptShift, TextBlock, TextLine, TextSpan, SCRIPT_MAX_SIZE};
use super::link::LinkTarget;
use super::text_ranges::{push_range, TaggedText, TextRange};
use crate::model::{InlineContent, Paragraph, TextRun, TextStyle};

/// The font a piece of text is set in, as the page names it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Font<'a> {
    name: &'a str,
    size: f32,
}

impl<'a> Font<'a> {
    fn of(span: &'a TextSpan) -> Self {
        // A subset's tag (`ABCDEF+`) names the subset, not the font (ISO 32000-1 9.6.4).
        let name = match span.font_name.split_once('+') {
            Some((tag, name)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => {
                name
            }
            // What the font table lists a font without `/BaseFont` as.
            _ if span.font_name == "Unknown" => "",
            _ => &span.font_name,
        };
        // Sizes come out of matrix products: what differs past a hundredth of a point is the
        // arithmetic, and would cut a line set in one size into runs.
        Self {
            name,
            size: (span.font_size * 100.0).round() / 100.0,
        }
    }
}

/// What a range of text carries: the marks it is written with (`style`, whose font fields stay
/// empty until [`paragraph`] fills them from `font`), its font and the link it belongs to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Owner<'a> {
    style: TextStyle,
    font: Option<Font<'a>>,
    target: Option<Arc<LinkTarget>>,
}

impl Owner<'_> {
    /// Whether the two are written alike: the same marks and link, in whatever fonts.
    fn is_written_as(&self, other: &Self) -> bool {
        self.style == other.style && self.target == other.target
    }

    fn run_style(&self) -> TextStyle {
        TextStyle {
            font_name: self
                .font
                .map(|font| font.name.to_string())
                .filter(|name| !name.is_empty()),
            font_size: self.font.map(|font| font.size),
            ..self.style.clone()
        }
    }
}

pub(crate) type Text<'a> = TaggedText<Owner<'a>>;

/// Add `text` that no span of the page holds: a space or a line break between two. It is set
/// in the font of what it follows.
fn insert(output: &mut Text, text: &str, style: TextStyle) {
    let start = output.text.len();
    let font = output.ranges.last().and_then(|last| last.value.font);
    output.insert(text);
    push_range(
        &mut output.ranges,
        start..output.text.len(),
        Owner {
            style,
            font,
            target: None,
        },
    );
}

fn append_span<'a>(
    output: &mut Text<'a>,
    span: &'a TextSpan,
    script: Option<ScriptShift>,
    styled: bool,
) {
    let base = if styled {
        TextStyle {
            bold: span.is_bold,
            italic: span.is_italic,
            strikethrough: span.is_struck,
            ..Default::default()
        }
    } else {
        TextStyle::default()
    };
    let font = Some(Font::of(span));
    let ink_start = span.text.len() - span.text.trim_start().len();
    let ink_end = span.text.trim_end().len();
    let mut at = 0;
    let mut link = 0;
    while at < span.text.len() {
        while span.links.get(link).is_some_and(|l| l.range.end <= at) {
            link += 1;
        }
        let current = span.links.get(link);
        let mut end = span.text.len();
        let target = if let Some(current) = current {
            if current.range.start <= at {
                end = end.min(current.range.end);
                Some(current.value.target.clone())
            } else {
                end = end.min(current.range.start);
                None
            }
        } else {
            None
        };
        let mut style = base.clone();
        if let Some(current) = current.filter(|current| current.range.contains(&at)) {
            style.bold = current.value.bold;
            style.italic = current.value.italic;
            style.strikethrough = current.value.strikethrough;
        }
        if styled && script.is_some() {
            if at < ink_start {
                end = end.min(ink_start);
            } else if at < ink_end {
                end = end.min(ink_end);
                style.superscript = script == Some(ScriptShift::Raised);
                style.subscript = script == Some(ScriptShift::Lowered);
            }
        }
        let Some(piece) = span.text.get(at..end).filter(|_| end > at) else {
            let start = output.text.len();
            output.text.push_str(&span.text[at..]);
            push_range(
                &mut output.ranges,
                start..output.text.len(),
                Owner {
                    style: base,
                    font,
                    target: None,
                },
            );
            return;
        };
        let start = output.text.len();
        output.text.push_str(piece);
        push_range(
            &mut output.ranges,
            start..output.text.len(),
            Owner {
                style,
                font,
                target,
            },
        );
        at = end;
    }
}

pub(crate) fn line(line: &TextLine, styled: bool) -> Text<'_> {
    let baseline = line
        .spans
        .iter()
        .filter(|s| !s.is_rotated() && s.font_size > line.font_size * SCRIPT_MAX_SIZE)
        .max_by_key(|s| s.text.trim().chars().count())
        .map_or(line.y, |s| s.y);
    let mut output = Text::new();
    for (i, span) in line.spans.iter().enumerate() {
        if i > 0 && super::layout::should_insert_space_between(&line.spans[i - 1], span) {
            let previous = &line.spans[i - 1];
            insert(
                &mut output,
                " ",
                if styled {
                    TextStyle {
                        bold: previous.is_bold,
                        italic: previous.is_italic,
                        strikethrough: previous.is_struck,
                        ..Default::default()
                    }
                } else {
                    TextStyle::default()
                },
            );
        }
        let shift = (!span.is_rotated())
            .then(|| super::layout::script_shift(span.font_size, span.y, line.font_size, baseline))
            .flatten();
        append_span(&mut output, span, shift, styled || !span.links.is_empty());
    }
    super::bidi::reorder_tagged(output)
}

/// The text of a block, without the spaces some writers end a line with: what goes on with it in
/// another column or on another page brings its own.
pub(crate) fn block(block: &TextBlock) -> Paragraph {
    let text = block_text(block, true);
    let end = text.text.trim_end().len();
    paragraph(text.slice(0..end))
}

/// The block's text with its ownership ranges. Unstyled keeps only fonts and link targets: a
/// heading's text is written plain, its links still marked.
fn block_text(block: &TextBlock, styled: bool) -> Text<'_> {
    let plain = block.text();
    if super::bidi::contains_rtl(&plain)
        && block
            .lines
            .iter()
            .flat_map(|l| &l.spans)
            .all(|s| s.links.is_empty())
    {
        let mut output = Text::new();
        output.insert(&plain);
        // The lines are reordered whole, so no piece can be told its span any more: the font is
        // known where the block is set in one.
        let mut fonts = block
            .lines
            .iter()
            .flat_map(|l| &l.spans)
            .filter(|s| !s.text.trim().is_empty())
            .map(Font::of);
        if let Some(font) = fonts.next().filter(|&font| fonts.all(|f| f == font)) {
            push_range(
                &mut output.ranges,
                0..plain.len(),
                Owner {
                    style: TextStyle::default(),
                    font: Some(font),
                    target: None,
                },
            );
        }
        return output;
    }
    let breaks = block.hangul_breaks_in_words();
    let mut output = Text::new();
    let mut previous = String::new();
    for (i, source) in block.lines.iter().enumerate() {
        let current = line(source, true);
        if i > 0 {
            insert(
                &mut output,
                super::layout::line_join(&previous, &current.text, breaks[i - 1]),
                TextStyle::default(),
            );
        }
        let start = if i > 0 {
            current.text.len() - current.text.trim_start().len()
        } else {
            0
        };
        let end = if i + 1 < block.lines.len() {
            current.text.trim_end().len().max(start)
        } else {
            current.text.len()
        };
        output.copy(&current.text, &current.ranges, start..end);
        previous = current.text;
    }
    if !styled {
        let mut ranges = Vec::with_capacity(output.ranges.len());
        for TextRange { range, value } in std::mem::take(&mut output.ranges) {
            let value = Owner {
                style: TextStyle::default(),
                ..value
            };
            push_range(&mut ranges, range, value);
        }
        output.ranges = ranges;
    }
    output
}

pub(crate) fn heading(block: &TextBlock, level: u8) -> Paragraph {
    let mut paragraph = self::paragraph(block_text(block, false));
    paragraph.style.heading_level = Some(level.clamp(1, 6));
    paragraph
}

pub(crate) fn joined_spans<'a>(
    spans: &'a [TextSpan],
    separator: &str,
    trim_each: bool,
) -> Text<'a> {
    let mut output = Text::new();
    for (i, span) in spans.iter().enumerate() {
        if i > 0 {
            insert(&mut output, separator, TextStyle::default());
        }
        let mut part = Text::new();
        append_span(&mut part, span, None, !span.links.is_empty());
        let (start, end) = if trim_each {
            (
                part.text.len() - part.text.trim_start().len(),
                part.text.trim_end().len(),
            )
        } else {
            (0, part.text.len())
        };
        output.copy(&part.text, &part.ranges, start..end.max(start));
    }
    super::bidi::reorder_tagged(output)
}

/// The lines of one cell, each given by its spans, as one text.
pub(crate) fn joined_span_lines<'a>(lines: &[&'a [TextSpan]]) -> Text<'a> {
    let mut output = Text::new();
    for (i, spans) in lines.iter().enumerate() {
        if i > 0 {
            insert(&mut output, " ", TextStyle::default());
        }
        let line = joined_spans(spans, " ", true);
        output.copy(&line.text, &line.ranges, 0..line.text.len());
    }
    output
}

pub(crate) fn joined_lines<'a>(
    lines: &'a [TextLine],
    separator: &str,
    trim_each: bool,
) -> Text<'a> {
    joined_lines_by(lines, |_| separator, trim_each)
}

/// [`joined_lines`] with the separator before each line after the first chosen by its index.
pub(crate) fn joined_lines_by<'a, 's>(
    lines: &'a [TextLine],
    separator: impl Fn(usize) -> &'s str,
    trim_each: bool,
) -> Text<'a> {
    let mut output = Text::new();
    for (i, source) in lines.iter().enumerate() {
        if i > 0 {
            insert(&mut output, separator(i), TextStyle::default());
        }
        let current = line(source, false);
        let (start, end) = if trim_each {
            (
                current.text.len() - current.text.trim_start().len(),
                current.text.trim_end().len(),
            )
        } else {
            (0, current.text.len())
        };
        output.copy(&current.text, &current.ranges, start..end.max(start));
    }
    output
}

pub(crate) fn trim_leaders(text: Text<'_>) -> Text<'_> {
    let kept = super::layout::trim_leaders(&text.text);
    let start = kept.as_ptr() as usize - text.text.as_ptr() as usize;
    text.slice(start..start + kept.len())
}

pub(crate) fn paragraph(text: Text) -> Paragraph {
    if text.ranges.is_empty() {
        return Paragraph::with_text(text.text);
    }
    let mut paragraph = Paragraph::new();
    for TextRange { range, value } in coalesce(&text.text, text.ranges) {
        let piece = text.text[range].to_string();
        let style = value.run_style();
        let inline = value
            .target
            .and_then(|target| target.copy_uri())
            .map(|url| InlineContent::Link {
                text: piece.clone(),
                url,
                title: None,
                style: style.clone(),
            })
            .unwrap_or_else(|| InlineContent::Text(TextRun { text: piece, style }));
        paragraph.content.push(inline);
    }
    paragraph
}

/// One link annotation usually covers several spans and often several lines, and the spaces
/// the reading order puts between them belong to no span. A whitespace-only gap with no target
/// between two pieces of the same target and style is part of that link's label, so the link
/// comes out once (`[a changing climate](uri)`) rather than once per word.
fn coalesce<'a>(text: &str, ranges: Vec<TextRange<Owner<'a>>>) -> Vec<TextRange<Owner<'a>>> {
    let mut out: Vec<TextRange<Owner<'a>>> = Vec::with_capacity(ranges.len());
    let mut ranges = ranges.into_iter().peekable();
    while let Some(mut range) = ranges.next() {
        // The space a line break stands for is written as the lines it joins are: emphasis that
        // runs over the end of a line is one, not one for each line.
        if range.value.style == TextStyle::default() && text[range.range.clone()].trim().is_empty()
        {
            if let (Some(previous), Some(next)) = (out.last(), ranges.peek()) {
                if previous.value.style == next.value.style
                    && previous.range.end == range.range.start
                    && range.range.end == next.range.start
                {
                    range.value.style = next.value.style.clone();
                }
            }
        }
        if range.value.target.is_none() && text[range.range.clone()].trim().is_empty() {
            if let (Some(previous), Some(next)) = (out.last_mut(), ranges.peek()) {
                if previous.value.target.is_some()
                    && previous.value.is_written_as(&next.value)
                    && previous.range.end == range.range.start
                    && range.range.end == next.range.start
                {
                    if previous.value.font != next.value.font {
                        // Two runs of one link: the space goes with the first.
                        previous.range.end = range.range.end;
                        continue;
                    }
                    previous.range.end = next.range.end;
                    ranges.next();
                    continue;
                }
            }
        }
        push_range(&mut out, range.range, range.value);
    }
    out
}

pub(crate) fn clear_links(page: &mut crate::model::Page) {
    fn clear(paragraph: &mut Paragraph) {
        for inline in &mut paragraph.content {
            if let InlineContent::Link { text, style, .. } = inline {
                *inline = InlineContent::Text(TextRun {
                    text: std::mem::take(text),
                    style: std::mem::take(style),
                });
            }
        }
    }
    for element in &mut page.elements {
        match element {
            crate::model::Block::Paragraph(paragraph) => clear(paragraph),
            crate::model::Block::Table(table) => {
                for paragraph in table
                    .rows
                    .iter_mut()
                    .flat_map(|r| &mut r.cells)
                    .flat_map(|c| &mut c.content)
                {
                    clear(paragraph);
                }
            }
            _ => {}
        }
    }
}
