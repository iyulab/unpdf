//! Heading levels, settled over a document.
//!
//! A page can say which of its lines are headings, but not how deep they stand: a chapter title
//! is the largest thing on a page that does not hold the document's title, and by that page
//! alone it would be the top of the document. So a page reports the size each heading was found
//! by, and the level is the rank of that size among all the headings of the document.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::model::{Block, Page};

/// What a page knows of one of its headings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HeadingMark {
    /// The size it is set in.
    pub size: f32,
    /// What made it a heading.
    pub sign: HeadingSign,
    /// How many numbers deep the section number it opens with is (`3.1.` is 2), 0 for none.
    pub number: u8,
}

/// What made a line a heading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeadingSign {
    /// Its size.
    Size,
    /// Its size with its weight: bold, a step above the body's.
    Step,
    /// The section number it opens with.
    Number,
    /// Bold capitals, or the words of a contents page's title.
    Style,
    /// A short line set apart from the plain text under it.
    RunIn,
}

/// Sizes less than this apart are one tier: a producer drifts by a point within one level.
const TIER_GAP: f32 = 2.0;

/// Sizes this close are the same size, measured twice.
const SAME_SIZE: f32 = 0.5;

/// On how many pages a line set apart at a page's edge is its running head and not a title.
const RUNNING_HEAD_PAGES: u32 = 3;

/// How many of a page's blocks at its top, and at its foot, a running head can be among.
const EDGE_BLOCKS: usize = 2;

/// The deepest level a size gives.
const DEEPEST: u8 = 6;

/// The sizes the headings of a document are set in, as far as it has been read.
#[derive(Debug, Clone, Default)]
pub(crate) struct HeadingLevels {
    /// Largest first, no two the same to a tenth of a point.
    sizes: Vec<f32>,
    /// The headings among them that open with a section number: size and depth of the number.
    numbered: Vec<(f32, u8)>,
    /// The least depth of a section number among the run-in titles that open with one.
    run_in_depth: Option<u8>,
    /// Whether any heading was found by its section number or style.
    styled: bool,
    /// Whether any was by its weight and a size a step above the body's.
    stepped: bool,
    /// On how many pages each run-in title stands at the page's edge, by its letters.
    at_edge: HashMap<String, u32>,
}

impl HeadingLevels {
    /// Take note of the headings of a page: `marks` runs beside the page's elements.
    pub fn note(&mut self, page: &Page, marks: &[Option<HeadingMark>]) {
        let mut at_edge: Vec<String> = (0..marks.len())
            .filter_map(|i| edge_title(page, marks, i))
            .collect();
        at_edge.sort_unstable();
        at_edge.dedup();
        for title in at_edge {
            *self.at_edge.entry(title).or_default() += 1;
        }
        for mark in marks.iter().flatten() {
            if !matches!(mark.sign, HeadingSign::Size | HeadingSign::Step) {
                self.styled |= mark.sign != HeadingSign::RunIn;
                if mark.sign == HeadingSign::RunIn && mark.number > 0 {
                    let depth = self.run_in_depth.unwrap_or(mark.number);
                    self.run_in_depth = Some(depth.min(mark.number));
                }
                continue;
            }
            self.stepped |= mark.sign == HeadingSign::Step;
            if mark.number > 0 && !self.numbered.contains(&(mark.size, mark.number)) {
                self.numbered.push((mark.size, mark.number));
            }
            let size = (mark.size * 10.0).round() / 10.0;
            if let Err(at) = self.sizes.binary_search_by(|s| size.total_cmp(s)) {
                self.sizes.insert(at, size);
            }
        }
    }

    /// How many tiers the sizes for which `within` holds make up.
    fn tiers(&self, within: impl Fn(f32) -> bool) -> u8 {
        let mut tiers = 0u8;
        let mut top_of_tier = f32::INFINITY;
        for &size in self.sizes.iter().take_while(|&&s| within(s)) {
            if top_of_tier - size >= TIER_GAP {
                tiers = tiers.saturating_add(1);
                top_of_tier = size;
            }
        }
        tiers
    }

    /// The level of a heading among the sizes noted so far.
    ///
    /// One found by its size stands at the rank of that size, and a part of a section set in the
    /// size of the section's own title below it by the depth of its number. One found otherwise stands below
    /// every larger heading, and no higher than its style alone would put it: a section title in
    /// the body's own size under the title of a paper, under the chapter titles of a report.
    fn level(&self, mark: HeadingMark) -> u8 {
        let HeadingMark { size, sign, number } = mark;
        let rank = |size: f32| self.tiers(|s| s >= size - SAME_SIZE);
        let above = self.tiers(|s| s > size + SAME_SIZE);
        let level = match sign {
            HeadingSign::Size | HeadingSign::Step => {
                let of_this_size = self.numbered.iter().filter(|(s, depth)| {
                    number > 0 && (s - size).abs() < SAME_SIZE && *depth < number
                });
                let rank = rank(size) + of_this_size.map(|(_, d)| number - d).max().unwrap_or(0);
                // A title is set larger than a step above the text, whether or not it was found.
                rank.max(1 + u8::from(sign == HeadingSign::Step))
            }
            HeadingSign::Number => {
                // The section it is part of may be set large enough to be found by its size:
                // `4.2` is one level below the size `4` is set in.
                let part_of = self
                    .numbered
                    .iter()
                    .filter(|(s, depth)| *s > size + SAME_SIZE && *depth < number)
                    .max_by(|a, b| {
                        (a.1, a.0)
                            .partial_cmp(&(b.1, b.0))
                            .unwrap_or(Ordering::Equal)
                    });
                match part_of {
                    Some((s, depth)) => (rank(*s) + number - depth).max(above + 1),
                    None => above.max(1) + number,
                }
            }
            HeadingSign::Style => above.max(1) + 1,
            // It may be set like a heading its size made one elsewhere; the two are one level.
            HeadingSign::RunIn if self.sizes.iter().any(|s| (s - size).abs() < SAME_SIZE) => {
                rank(size)
            }
            HeadingSign::RunIn => {
                let depth = number.saturating_sub(self.run_in_depth.unwrap_or(number));
                // Those found otherwise stand between -- not where the sections above have a size
                // of their own: capitals are then how the title is written (`FAQ`).
                let styled = self.styled && !self.stepped;
                (above + 1 + u8::from(styled)).max(3) + depth
            }
        };
        level.clamp(1, DEEPEST)
    }

    /// Give the headings of a page their level among the sizes noted so far.
    ///
    /// A running head is short and set apart from the text under it, as a run-in title is; that
    /// it stands at the edge of page after page is what tells them apart, and it is no heading.
    pub fn settle(&self, page: &mut Page, marks: &[Option<HeadingMark>]) {
        let running: Vec<bool> = (0..marks.len())
            .map(|i| {
                edge_title(page, marks, i)
                    .and_then(|title| self.at_edge.get(&title))
                    .is_some_and(|pages| *pages >= RUNNING_HEAD_PAGES)
            })
            .collect();
        for ((block, mark), running) in page.elements.iter_mut().zip(marks).zip(running) {
            if let (Block::Paragraph(paragraph), Some(mark)) = (block, mark) {
                paragraph.style.heading_level = (!running).then(|| self.level(*mark));
            }
        }
    }
}

/// The letters of the run-in title at `at`, where it is one of the first or last blocks of
/// `page`. A page number beside it is no part of them.
fn edge_title(page: &Page, marks: &[Option<HeadingMark>], at: usize) -> Option<String> {
    let mark = marks.get(at)?.as_ref()?;
    let inner = EDGE_BLOCKS..marks.len().saturating_sub(EDGE_BLOCKS);
    if mark.sign != HeadingSign::RunIn || inner.contains(&at) {
        return None;
    }
    let Block::Paragraph(paragraph) = page.elements.get(at)? else {
        return None;
    };
    let mut letters = paragraph.plain_text();
    letters.retain(char::is_alphabetic);
    (!letters.is_empty()).then_some(letters)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Paragraph;
    use HeadingSign::{RunIn, Size, Step, Style};

    /// A heading as a test names it: size, sign, and the depth of its section number.
    type Heading = (f32, HeadingSign, u8);

    /// The levels the headings of `pages` get.
    fn levels_of(pages: &[&[Heading]]) -> Vec<Vec<Option<u8>>> {
        let marks: Vec<Vec<Option<HeadingMark>>> = pages
            .iter()
            .map(|page| {
                page.iter()
                    .map(|&(size, sign, number)| Some(HeadingMark { size, sign, number }))
                    .collect()
            })
            .collect();
        let mut levels = HeadingLevels::default();
        let page_of = |marks: &[Option<HeadingMark>]| {
            let mut page = Page::new(1, 600.0, 800.0);
            for _ in marks {
                page.add_paragraph(Paragraph::heading("title", 1));
            }
            page
        };
        marks.iter().for_each(|m| levels.note(&page_of(m), m));
        marks
            .iter()
            .map(|marks| {
                let mut page = page_of(marks);
                levels.settle(&mut page, marks);
                page.elements
                    .iter()
                    .map(|b| match b {
                        Block::Paragraph(p) => p.heading_level(),
                        _ => None,
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_run_in_title_at_the_edge_of_page_after_page_is_a_running_head() {
        let page = |head: &str, inside: &str| {
            let mut page = Page::new(1, 600.0, 800.0);
            for text in [head, "text", "text", inside, "text", "text"] {
                page.add_paragraph(Paragraph::heading(text, 1));
            }
            page
        };
        let mark = Some(HeadingMark {
            size: 10.0,
            sign: RunIn,
            number: 0,
        });
        let marks = [mark, None, None, mark, None, None];
        let read = |pages: &[Page]| {
            let mut levels = HeadingLevels::default();
            pages.iter().for_each(|p| levels.note(p, &marks));
            let mut page = pages[0].clone();
            levels.settle(&mut page, &marks);
            [0, 3].map(|i| match &page.elements[i] {
                Block::Paragraph(p) => p.is_heading(),
                _ => false,
            })
        };
        let pages: Vec<Page> = (4..7)
            .map(|n| page(&format!("{n} Annual Report"), "Findings"))
            .collect();
        assert_eq!(read(&pages[..2]), [true, true]);
        assert_eq!(read(&pages), [false, true]);
    }

    #[test]
    fn one_size_is_one_level_on_every_page() {
        let got = levels_of(&[&[(20.0, Size, 0), (15.0, Size, 0)], &[(14.998, Size, 0)]]);
        assert_eq!(got, [vec![Some(1), Some(2)], vec![Some(2)]]);
    }

    #[test]
    fn a_larger_title_on_a_later_page_pushes_the_earlier_ones_down() {
        let got = levels_of(&[&[(15.0, Size, 0)], &[(24.0, Size, 0)]]);
        assert_eq!(got, [[Some(2)], [Some(1)]]);
    }

    #[test]
    fn sizes_less_than_a_tier_apart_are_one_level() {
        let got = levels_of(&[&[(20.0, Size, 0)], &[(18.5, Size, 0)], &[(17.0, Size, 0)]]);
        assert_eq!(got, [[Some(1)], [Some(1)], [Some(2)]]);
    }

    #[test]
    fn a_heading_found_by_its_style_stands_below_every_larger_one() {
        let small = [
            (11.0, HeadingSign::Number, 1),
            (11.0, HeadingSign::Number, 2),
            (11.0, Style, 0),
            (11.0, RunIn, 0),
        ];
        // Under one title they keep the level their style gives.
        let got = levels_of(&[&[(24.0, Size, 0)], &small]);
        assert_eq!(got[1], [Some(2), Some(3), Some(2), Some(3)]);
        // Under a cover, a part and a chapter title they go below all three.
        let got = levels_of(&[&[(36.0, Size, 0), (24.0, Size, 0), (16.0, Size, 0)], &small]);
        assert_eq!(got[1], [Some(4), Some(5), Some(4), Some(5)]);
    }

    /// A step above the body is a size of its own, but none a document's title is set in. What is
    /// bold in the body's size stands under it, in capitals or not.
    #[test]
    fn a_title_a_step_above_the_body_is_a_section_s() {
        let small = [(12.0, Step, 0), (11.0, RunIn, 0), (11.0, Style, 0)];
        let below = [Some(2), Some(3), Some(3)];
        assert_eq!(levels_of(&[&[(24.0, Size, 0)], &small])[1], below);
        let alone = levels_of(&[&[(12.0, Step, 0), (11.0, RunIn, 0)]]);
        assert_eq!(alone[0], [Some(2), Some(3)]);
    }

    #[test]
    fn a_run_in_title_set_like_a_heading_elsewhere_is_on_its_level() {
        let got = levels_of(&[&[(24.0, Size, 0), (13.0, Size, 0)], &[(13.0, RunIn, 0)]]);
        assert_eq!(got[1], [Some(2)]);
    }

    /// A section number says how deep the title stands even where a title without one has made
    /// its size a tier: `References` beside `2 Background` and `2.1 Build Systems`.
    #[test]
    fn a_section_number_outweighs_the_rank_of_its_size() {
        let got = levels_of(&[
            &[
                (17.0, Size, 0),
                (11.0, HeadingSign::Number, 1),
                (11.0, HeadingSign::Number, 2),
            ],
            &[(11.0, Size, 0)],
        ]);
        assert_eq!(got, [vec![Some(1), Some(2), Some(3)], vec![Some(2)]]);
    }
    /// `4.2` in the body's size under `4` set larger is one level below it, not two.
    #[test]
    fn a_section_number_counts_from_the_section_it_is_part_of() {
        let got = levels_of(&[&[
            (24.0, Size, 0),
            (14.0, Size, 1),
            (11.0, HeadingSign::Number, 2),
            (11.0, HeadingSign::Number, 3),
        ]]);
        assert_eq!(got[0], [Some(1), Some(2), Some(3), Some(4)]);
    }

    /// `2.1` in the size of `2`, or both as run-in titles, stands below it.
    #[test]
    fn a_part_in_the_size_of_its_section_is_below_it() {
        let got = levels_of(&[&[
            (24.0, Size, 0),
            (13.0, Size, 1),
            (13.0, Size, 2),
            (13.0, Size, 0),
        ]]);
        assert_eq!(got[0], [Some(1), Some(2), Some(3), Some(2)]);
        let got = levels_of(&[&[(24.0, Size, 0), (11.0, RunIn, 1), (11.0, RunIn, 2)]]);
        assert_eq!(got[0], [Some(1), Some(3), Some(4)]);
    }
}
