//! Paragraphs and listings a page break runs through.
//!
//! Each page is read by itself, so a paragraph that goes on over the page is two: the end of one
//! page and the start of the next. What tells is on both sides of the break -- a line that runs to
//! the column's edge without ending a sentence, and text of the same size that starts where a line
//! of the paragraph would -- so a page keeps those two of its lines until its neighbour is read.
//! The lines of a numbered listing tell by their numbers.
//!
//! The pages stay as they are: the second only says that it goes on ([`Continuation`]), and what
//! writes the pages one after another joins the two halves.

use super::layout::{line_join, BlockType, TextBlock, TextLine};
use super::listing::Numbered;
use crate::model::{Block, Continuation, Page};

/// The first and the last block of a page's text, as far as a paragraph may run through them.
#[derive(Debug, Clone, Default)]
pub(crate) struct PageEnds {
    opens: Option<Opening>,
    closes: Option<Closing>,
    /// The numbered listings the page starts and ends with.
    listings: (Option<Numbered>, Option<Numbered>),
}

/// How a page's text opens: with a paragraph.
#[derive(Debug, Clone)]
struct Opening {
    text: String,
    x: f32,
    size: f32,
    /// Where the second line of the paragraph starts, when it has one.
    second_line: Option<f32>,
}

/// How a page's text ends: with a paragraph or a list's item whose last line is full.
#[derive(Debug, Clone)]
struct Closing {
    text: String,
    x: f32,
    size: f32,
    /// How far the last line stops short of the lines over it, in ems.
    short: f32,
    /// Whether the lines of the paragraph break inside Korean words.
    breaks_words: bool,
    /// Whether the paragraph has a line over its last one.
    lines_above: bool,
}

/// Sizes this close are one.
const SAME_SIZE: f32 = 0.5;
/// Two lines whose starts are this close, in ems, start at one place.
const IN_LINE_EM: f32 = 0.5;
/// A line broken inside words stops short of the column by less than a letter and a half.
const FULL_EM: f32 = 1.5;
/// A line broken between words stops short of it by less than a long word.
const NEARLY_FULL_EM: f32 = 8.0;

impl PageEnds {
    /// The ends of a page whose text is `blocks`, in reading order, where `first` and `last` are
    /// the blocks its elements start and end with, if those are text.
    pub fn of(blocks: &[TextBlock], first: Option<&TextBlock>, last: Option<&TextBlock>) -> Self {
        let runs_on = |b: &&TextBlock| b.block_type != BlockType::Heading;
        let opens = first
            .filter(|b| matches!(b.block_type, BlockType::Paragraph | BlockType::Unknown))
            .and_then(|b| {
                let line = b.lines.first()?;
                Some(Opening {
                    text: line.text(),
                    x: line.x,
                    size: line.font_size,
                    second_line: b.lines.get(1).map(|l| l.x),
                })
            });
        let closes = last.filter(runs_on).and_then(|b| {
            let line = b.lines.last()?;
            Some(Closing {
                text: line.text(),
                x: line.x,
                size: line.font_size,
                short: short_of_column(line, blocks)?,
                lines_above: b.lines.len() > 1,
                breaks_words: b.hangul_breaks_in_words().last().is_some_and(|&b| b),
            })
        });
        Self {
            opens,
            closes,
            listings: (None, None),
        }
    }

    /// The same for a page that starts, or ends, with a numbered listing.
    pub fn with_listings(self, first: Option<Numbered>, last: Option<Numbered>) -> Self {
        Self {
            listings: (first, last),
            ..self
        }
    }

    /// Say on `page`, whose ends are `next`, that it goes on with what this page ends with. A
    /// listing is then set in as far as it is under the lines it goes on from, and `next` says so
    /// for the page after it.
    pub fn mark(&self, page: &mut Page, next: &mut Self) {
        let columns = match (&self.listings.1, &next.listings.0) {
            (Some(above), Some(below)) => above.goes_on(below),
            _ => None,
        };
        let Some(columns) = columns else {
            page.continues_previous = self.goes_on(next);
            return;
        };
        page.continues_previous = Some(Continuation::Code);
        if let Some(Block::Code { content }) = page.elements.first_mut() {
            *content = set_in(content, columns);
        }
        let (first, last) = &mut next.listings;
        if first == last {
            *last = last.map(|listing| listing.set_in(columns));
        }
    }

    /// Whether the text of the page after this one goes on with this page's last paragraph.
    pub fn goes_on(&self, next: &Self) -> Option<Continuation> {
        let (above, below) = (self.closes.as_ref()?, next.opens.as_ref()?);
        let em = above.size.max(1.0);
        if (above.size - below.size).abs() > SAME_SIZE
            || ends_a_sentence(&above.text)
            || opens_an_item(&below.text)
                // `다.` counts an item, and it is how a sentence ends when a line breaks before it.
                && !(above.breaks_words && below.text.starts_with("다."))
        {
            return None;
        }
        let start = below
            .text
            .chars()
            .find(|c| !c.is_whitespace() && !matches!(c, '(' | '“' | '"' | '‘' | '\''))?;
        // A paragraph's first line may be set in, its others are not.
        let set_in = match below.second_line {
            Some(second) => (below.x - second).abs() > em * IN_LINE_EM,
            None => (below.x - above.x).abs() > em * IN_LINE_EM,
        };
        // A name that only starts small (`eBay`) opens a line as any name does.
        let cased = start.is_lowercase()
            && below
                .text
                .split_whitespace()
                .next()
                .is_some_and(|word| !word.contains(char::is_uppercase));
        let uncased = start.is_alphabetic() && !start.is_uppercase() && !start.is_lowercase();
        // A small letter does not open a paragraph, so under lines of text it goes on with them
        // however short the last one is: a page broken by hand ends anywhere in a line.
        let goes_on = cased && (above.lines_above || above.short <= NEARLY_FULL_EM)
            || uncased && above.short <= FULL_EM && !set_in;
        goes_on.then(|| {
            if line_join(&above.text, &below.text, above.breaks_words).is_empty() {
                Continuation::Word
            } else {
                Continuation::Paragraph
            }
        })
    }
}

/// Whether `below` goes on with the paragraph or the item `above` ends with, `below` being read
/// after it at the head of another column. `blocks` are the page's. The head of a column tells
/// what the head of a page does ([`PageEnds`]).
pub(crate) fn goes_on_in_next_column(
    above: &TextBlock,
    below: &TextBlock,
    blocks: &[TextBlock],
) -> Option<Continuation> {
    let (last, first) = (above.lines.last()?, below.lines.first()?);
    // A column beside the other, and up the page from where that one ends.
    let beside = first.x
        >= above
            .lines
            .iter()
            .map(TextLine::ink_right)
            .fold(f32::MIN, f32::max);
    if !beside || first.y <= last.y || last.is_rotated() || first.is_rotated() {
        return None;
    }
    let ends = |block| PageEnds::of(blocks, Some(block), Some(block));
    let (closes, mut opens) = (ends(above), ends(below));
    // Where a line starts is told within its own column, which here is not the other's.
    if let Some(opens) = &mut opens.opens {
        let lines = blocks.iter().flat_map(|b| &b.lines);
        let own = lines.filter(|l| l.x < first.ink_right() && l.ink_right() > first.x);
        let edge = own
            .filter(|l| (l.font_size - first.font_size).abs() <= SAME_SIZE)
            .map(|l| l.x)
            .fold(first.x, f32::min);
        opens.second_line.get_or_insert(edge);
    }
    closes.goes_on(&opens)
}

/// The lines of `content`, each that is not empty after `columns` spaces.
fn set_in(content: &str, columns: usize) -> String {
    let space = " ".repeat(columns);
    let lines = content.split('\n').map(|line| match line {
        "" => String::new(),
        line => format!("{space}{line}"),
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// How far, in ems, `line` stops short of the edge the other lines of its column run to, of the
/// page's `blocks`. `None` when no other line shows where that is.
fn short_of_column(line: &TextLine, blocks: &[TextBlock]) -> Option<f32> {
    let em = line.font_size.max(1.0);
    let (x0, x1) = (line.x, line.ink_right());
    let rights = blocks
        .iter()
        .flat_map(|b| &b.lines)
        .filter(|l| {
            !std::ptr::eq(*l, line)
                && (l.font_size - line.font_size).abs() <= SAME_SIZE
                && l.x < x1
                && l.ink_right() > x0
        })
        .map(TextLine::ink_right);
    let edge = rights.fold(None, |edge: Option<f32>, r| {
        Some(edge.map_or(r, |e| e.max(r)))
    })?;
    Some((edge - x1).max(0.0) / em)
}

/// Whether `text` opens with what an item of an outline is counted by: `다. `, `(나) `, `b) `,
/// `(ii) `.
fn opens_an_item(text: &str) -> bool {
    let text = text.trim_start().trim_start_matches('(');
    let Some(end) = text.find(['.', ')']) else {
        return false;
    };
    let (marker, rest) = (&text[..end], &text[end + 1..]);
    let mut chars = marker.chars();
    let one_letter = chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none();
    let roman = !marker.is_empty() && marker.chars().all(|c| matches!(c, 'i' | 'v' | 'x'));
    (one_letter || roman) && !rest.starts_with(|c: char| !c.is_whitespace())
}

/// Whether `text` ends as a sentence, a clause a list follows, or a heading's leader does.
fn ends_a_sentence(text: &str) -> bool {
    let closing = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '”' | '’' | ')' | ']' | '}' | '〉' | '》' | '」' | '』' | '】'
            )
    };
    text.trim_end_matches(closing)
        .ends_with(['.', '!', '?', ':', ';', '。', '！', '？', '…', '：'])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closing(text: &str, short: f32) -> Closing {
        Closing {
            text: text.into(),
            x: 72.0,
            size: 10.0,
            short,
            breaks_words: false,
            lines_above: false,
        }
    }

    fn join(above: Closing, below: &str, x: f32) -> Option<Continuation> {
        let above = PageEnds {
            opens: None,
            listings: (None, None),
            closes: Some(above),
        };
        let below = PageEnds {
            opens: Some(Opening {
                text: below.into(),
                x,
                size: 10.0,
                second_line: Some(72.0),
            }),
            closes: None,
            listings: (None, None),
        };
        above.goes_on(&below)
    }

    #[test]
    fn a_small_letter_goes_on_with_a_line_that_ends_no_sentence() {
        let on = Some(Continuation::Paragraph);
        assert_eq!(join(closing("the total of", 3.0), "all orders", 72.0), on);
        assert_eq!(
            join(closing("the total is.", 0.0), "all orders", 72.0),
            None
        );
        assert_eq!(join(closing("the total of", 0.0), "All orders", 72.0), None);
    }

    #[test]
    fn a_short_last_line_goes_on_only_under_other_lines() {
        let mut above = closing("as we", 40.0);
        assert_eq!(join(above.clone(), "may find", 72.0), None);
        above.lines_above = true;
        let on = Some(Continuation::Paragraph);
        assert_eq!(join(above, "may find", 72.0), on);
    }

    #[test]
    fn korean_goes_on_only_under_a_full_line_and_not_set_in() {
        let on = Some(Continuation::Paragraph);
        assert_eq!(join(closing("작업 전에", 0.5), "확인한다.", 72.0), on);
        assert_eq!(join(closing("작업 전에", 4.0), "확인한다.", 72.0), None);
        assert_eq!(join(closing("작업 전에", 0.5), "확인한다.", 82.0), None);
    }

    #[test]
    fn a_word_broken_between_its_letters_is_one_word() {
        let mut above = closing("시작을 알", 0.2);
        above.breaks_words = true;
        assert_eq!(join(above, "린다.", 72.0), Some(Continuation::Word));
    }

    #[test]
    fn an_item_or_a_name_that_starts_small_opens_a_paragraph() {
        for below in [
            "다. 도면",
            "(나) 도면",
            "b) drawings",
            "(ii) drawings",
            "eBay Inc.",
        ] {
            assert_eq!(
                join(closing("나. 분양가", 0.0), below, 72.0),
                None,
                "{below}"
            );
        }
        // The end of a sentence whose last word the page break runs through.
        let mut above = closing("이미 확인했", 0.0);
        above.breaks_words = true;
        assert!(join(above.clone(), "다. 그 뒤에", 72.0).is_some());
        assert_eq!(join(above, "(c) 서면으로", 72.0), None);
    }
}
