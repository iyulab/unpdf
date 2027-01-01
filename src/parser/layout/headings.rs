//! Which lines of a page are its headings.
//!
//! A line is judged by how it is set -- size, weight, capitals --, by what it says -- a section
//! number, a chapter of a regulation, a caption -- and by the lines around it. How deep a heading
//! stands is settled over the document, by [`crate::parser::heading_levels`].

use super::*;

/// Say which of `lines` are headings. `tables` were taken out of the text: the lines above and
/// below one are not taken for neighbours.
pub(super) fn detect(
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
    let in_a_caption = captions(&texts, &ys, &settings);
    let in_a_wrapped_title = wrapped_titles(&texts, &ys, &settings, body_size);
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
        // Nor does what is set at both ends of its line, as the head of a page is, or the name of
        // a table or a figure, which says what stands beside it and opens no text. The second line
        // of an entry of the contents, its page number at the far end, goes on with the first.
        let goes_on = i > 0 && wraps_into(&texts[i - 1], ys[i - 1], &texts[i], ys[i], sizes[i]);
        if is_spread_out(line) && !goes_on || in_a_caption[i] {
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
                    && !in_a_caption[j]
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
            if (matches_prev || matches_next)
                && line.font_size < body_size + 6.0
                && !(sign == HeadingSign::Size && in_a_wrapped_title[i])
            {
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
    join_wrapped_numbered(&mut lines);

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

/// How a line of a page is set, for telling its neighbours apart.
pub(super) struct LineSetting {
    pub(super) size: f32,
    pub(super) bold: bool,
    pub(super) left: f32,
    pub(super) right: f32,
}

/// Whether `text` is a section or chapter number and nothing else: `4`, `4.2`, `IV`, `A.`.
pub(super) fn is_bare_section_number(text: &str) -> bool {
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
pub(super) fn names_a_contents_page(text: &str) -> bool {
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
pub(super) fn is_chapter_label(text: &str) -> bool {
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
pub(super) fn number_sits_over(number: &TextLine, title: &TextLine) -> bool {
    sits_over_within(number, title, 2.5)
}

/// [`number_sits_over`] with the reach given in font sizes of the line above: a chapter label
/// is set apart from its title by a larger gap than a bare number is.
pub(super) fn sits_over_within(number: &TextLine, title: &TextLine, reach: f32) -> bool {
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

/// The widest leading of a title of several lines, in multiples of its size. A slide opens them
/// wider than a page does.
const TITLE_LEADING: f32 = 2.0;

/// The most characters a line of a title has: a longer one is a line of text.
const TITLE_LINE: usize = 70;

/// Whether `line` is set in pieces that stand far apart: a name at one edge of the page and a
/// number or a date at the other. The space between is that of the page, not one a title has,
/// but after the number it opens with.
fn is_spread_out(line: &TextLine) -> bool {
    /// The least of it, in ems.
    const SPREAD_EM: f32 = 5.0;
    /// As many spaces in a row, where it is typed.
    const SPREAD_SPACES: &str = "            ";
    let mut before = String::new();
    let mut right: Option<f32> = None;
    for span in line.spans.iter().filter(|s| !s.text.trim().is_empty()) {
        let apart = right.is_some_and(|right| span.x - right > line.font_size * SPREAD_EM);
        if apart && !is_bare_section_number(&before) {
            return true;
        }
        before.push_str(&span.text);
        right = Some(span.ink_extent().1);
    }
    before.trim().contains(SPREAD_SPACES)
}

/// Whether `text` is the name of a table or a figure: `Table 13.2. Effect of …`. An exhibit is a
/// document of its own, and its number the title of one.
pub(super) fn names_a_figure(text: &str) -> bool {
    let exhibit = text
        .trim_start()
        .get(..7)
        .is_some_and(|word| word.eq_ignore_ascii_case("exhibit"));
    opens_a_caption(text) && !exhibit
}

/// Which lines are the name of a table or a figure, or go on with one: the next line, set as the
/// name is and no longer than it, where the name does not end.
fn captions(texts: &[String], ys: &[f32], settings: &[LineSetting]) -> Vec<bool> {
    let mut named: Vec<bool> = texts.iter().map(|text| names_a_figure(text)).collect();
    for i in 1..named.len() {
        let (above, line) = (&settings[i - 1], &settings[i]);
        let gap = ys[i - 1] - ys[i];
        let centre = |l: &LineSetting| (l.left + l.right) / 2.0;
        named[i] |= named[i - 1]
            && !texts[i - 1].ends_with('.')
            && (above.size - line.size).abs() < 0.5
            && above.bold == line.bold
            && gap > 0.0
            && gap <= line.size * 1.6
            && line.right - line.left <= (above.right - above.left) * 1.1
            && ((above.left - line.left).abs() <= line.size * 0.5
                || (centre(above) - centre(line)).abs() <= line.size * 0.5)
            && section_number_depth(&texts[i]).is_none();
    }
    named
}

/// Which lines are parts of one title broken over two lines or three: set alike and well above
/// the text, a title's leading apart, centred on one another or flush left, every line but the
/// last about as long as the longest, and no other line of their size next to them. Where each
/// line opens with a capital, [`wraps_into`] cannot tell them from two titles; that the first is
/// full and the last is not can.
fn wrapped_titles(
    texts: &[String],
    ys: &[f32],
    settings: &[LineSetting],
    body_size: f32,
) -> Vec<bool> {
    /// The most lines of a title.
    const MOST_LINES: usize = 3;
    /// How much above the body a title is set to be one by its size alone.
    const ABOVE_BODY: f32 = 2.5;
    /// The shortest line, in ems, that a title is broken after.
    const FULL_EM: f32 = 15.0;
    let mut wrapped = vec![false; texts.len()];
    let follows = |i: usize| {
        let (a, b) = (&settings[i], &settings[i + 1]);
        let gap = ys[i] - ys[i + 1];
        (a.size - b.size).abs() < 0.5 && gap > 0.0 && gap <= a.size * 4.0
    };
    let mut start = 0;
    while start < texts.len() {
        let mut end = start;
        while end + 1 < texts.len() && follows(end) {
            end += 1;
        }
        let run = start..end + 1;
        start = end + 1;
        if run.len() < 2 || run.len() > MOST_LINES {
            continue;
        }
        let lines = &settings[run.clone()];
        let (size, width) = (lines[0].size, |l: &LineSetting| l.right - l.left);
        let full = lines.iter().map(width).fold(0.0, f32::max);
        let (last, upper) = (&lines[lines.len() - 1], &lines[..lines.len() - 1]);
        let set_together = lines.windows(2).all(|pair| {
            let centre = |l: &LineSetting| (l.left + l.right) / 2.0;
            (pair[0].left - pair[1].left).abs() <= size * 0.5
                || (centre(&pair[0]) - centre(&pair[1])).abs() <= size
        });
        let one_title = size >= body_size + ABOVE_BODY
            && full >= size * FULL_EM
            && upper.iter().all(|l| width(l) >= full * 0.8)
            && width(last) < full * 0.8
            && lines.iter().all(|l| l.bold == last.bold)
            && run
                .clone()
                .all(|i| count_visible_chars(&texts[i]) <= TITLE_LINE)
            && set_together
            && run
                .clone()
                .skip(1)
                .all(|i| ys[i - 1] - ys[i] <= size * TITLE_LEADING)
            && run.clone().all(|i| {
                !texts[i].ends_with(['.', ';', ':'])
                    && (i == run.start || section_number_depth(&texts[i]).is_none())
            });
        if one_title {
            wrapped[run].fill(true);
        }
    }
    wrapped
}

/// Whether `lower` carries on the text of `upper` as the next line of one wrapped title, both
/// set at `size`: stacked one line apart, short (the second line no longer than the first), and joined mid-phrase — the lower
/// line opens in lowercase or with a bracket, or the upper one breaks after a comma, a hyphen
/// or a word that cannot end a title ("of", "and", "the" …). Lines that each open a phrase of
/// their own ("Cell one of a row" | "Cell two of a row") are siblings, not one title.
pub(super) fn wraps_into(upper: &str, upper_y: f32, lower: &str, lower_y: f32, size: f32) -> bool {
    const OPEN_ENDED: [&str; 16] = [
        "a", "an", "and", "as", "at", "by", "for", "from", "in", "of", "on", "or", "the", "to",
        "with", "&",
    ];
    let gap = upper_y - lower_y;
    let stacked = gap >= size * 0.6 && gap <= size * TITLE_LEADING;
    let visible = |s: &str| s.chars().filter(|c| !c.is_whitespace()).count();
    // A title wraps short and its second line runs no longer than its first; a body line that
    // happens to start in lowercase under a long line is a paragraph going on.
    let short = visible(upper) <= TITLE_LINE && visible(lower) <= visible(upper);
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

/// Make the whole of a numbered title in bold a heading where it is wrapped: the line below it, set
/// alike and under it, goes on with it where the one above runs as far as the text of the page does.
/// That it opens with a capital says nothing: every word of a title may.
pub(super) fn join_wrapped_numbered(lines: &mut [TextLine]) {
    /// The most lines of a title.
    const MOST_LINES: usize = 3;
    for first in 0..lines.len() {
        let title = &lines[first];
        let numbered = title
            .heading_mark
            .is_some_and(|mark| mark.sign == HeadingSign::Number);
        if !title.is_heading || !numbered {
            continue;
        }
        let size = title.font_size;
        let bold_as_it = |l: &TextLine| l.is_all_bold() && (l.font_size - size).abs() < 0.5;
        // The bold lines one leading apart from here on, this one included.
        let run = 1 + lines[first..]
            .windows(2)
            .take_while(|pair| {
                let gap = pair[0].y - pair[1].y;
                bold_as_it(&pair[1]) && gap >= size * 0.6 && gap <= size * 1.8
            })
            .count();
        if !(2..=MOST_LINES).contains(&run) {
            continue;
        }
        let (parts, below) = lines[first..].split_at(run);
        // Where the text under it ends, among the next few lines.
        let end = below
            .iter()
            .take(6)
            .filter(|l| l.y < title.y && (l.x - title.x).abs() <= size && !l.is_bold())
            .map(TextLine::ink_right)
            .fold(0.0, f32::max);
        let wrapped = end > 0.0
            && parts[..run - 1]
                .iter()
                .all(|l| (l.ink_right() - end).abs() <= (end - title.x) * 0.15)
            && parts[run - 1].ink_right() < end
            && parts[1..].iter().all(|l| {
                let text = l.text();
                !l.is_heading
                    && (-size..=size * 4.0).contains(&(l.x - title.x))
                    && section_number_depth(text.trim()).is_none()
                    && !opens_a_list_item(text.trim_start())
                    && !names_a_figure(&text)
            });
        if !wrapped {
            continue;
        }
        let (level, mark) = (title.heading_level, title.heading_mark);
        for line in &mut lines[first + 1..first + run] {
            line.is_heading = true;
            line.heading_level = level;
            line.heading_mark = mark;
        }
    }
}

/// Make both lines of a title in bold capitals headings where one of them is: the length of a
/// line and the lines beside it decide each line alone, so the full first line of a wrapped title
/// and the short rest below it can come out as two headings, or as a title and a paragraph.
///
/// The two are one title where they stand one line apart in one size, no third line of the kind
/// adjoins them, and the upper one is longer and ends no sentence. (A short line over a longer one
/// is a title over its subtitle.)
pub(super) fn join_wrapped_capitals(lines: &mut [TextLine]) {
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
pub(super) fn number_sits_beside(number: &TextLine, title: &TextLine) -> bool {
    let right = number
        .spans
        .iter()
        .map(|s| s.x + s.width)
        .fold(number.x, f32::max);
    (number.y - title.y).abs() <= number.font_size * 0.5
        && number.x < title.x
        && title.x - right <= number.font_size * 3.0
}

/// The depth of the section number a line opens with — `5.`/`12` → 1, `3.1.` → 2,
/// `3.2.6.` → 3, a roman `III.` → 1 — when the rest of the line reads as a title: it
/// starts with a capital (or a letter with no case) and does not end like a sentence.
///
/// Each numeric component has at most three digits, which keeps a year ("2024 Annual
/// Report") from passing for a section number.
pub(super) fn section_number_depth(text: &str) -> Option<usize> {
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
pub(super) fn section_path(text: &str) -> Option<Vec<u32>> {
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
pub(super) fn opens_its_first_part(upper: &str, lower: &str) -> bool {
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
pub(super) fn is_the_next_section(upper: &str, lower: &str) -> bool {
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
pub(super) fn is_plain_part_title(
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
pub(super) fn is_bold_run_in_title(line: &TextLine, text: &str, body_size: f32) -> bool {
    is_bold_title(line, text, body_size) && !text.trim_end().ends_with('!')
}

/// [`is_bold_run_in_title`] for a line that its size, too, sets apart: it may exclaim
/// ("Welcome to the project!").
pub(super) fn is_bold_title(line: &TextLine, text: &str, body_size: f32) -> bool {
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
pub(super) fn lines_follow_as_body(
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
pub(super) fn counts_pages(text: &str) -> bool {
    is_page_number_pattern(text.trim_start_matches(|c: char| !c.is_ascii_digit()))
}

/// How much larger than the body a line is set for its size to say it is no part of it, where
/// something else says so too. Less than that is one size written twice.
pub(super) const TITLE_STEP: f32 = 0.7;

/// Whether nothing wider than a word space parts the text of `line`: the labels of a table's
/// columns stand further apart.
pub(super) fn is_one_run(line: &TextLine) -> bool {
    const LABEL_GAP_EM: f32 = 0.5;
    line.spans
        .windows(2)
        .all(|pair| pair[1].x - pair[0].ink_extent().1 <= pair[0].font_size * LABEL_GAP_EM)
}

/// The characters of `text` that are neither space nor ASCII punctuation.
pub(super) fn count_visible_chars(text: &str) -> usize {
    text.chars()
        .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
        .count()
}

/// What stands right under a line that may be a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Under {
    /// Text, or nothing on the page.
    Text,
    /// The first of its section's parts, or of a numbered list.
    Numbers,
    /// A table.
    Table,
}

/// How the text under line `i` is set: as the line below it is, but that where a paragraph's first
/// line is indented, its text starts where the second does.
pub(super) fn set_below(settings: &[LineSetting], i: usize, body_size: f32) -> Option<LineSetting> {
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
pub(super) fn is_plain_title(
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
    let right = line.ink_right();
    // It starts where the text does, or is centred over it with room at both ends. The name of an
    // author is centred over the abstract too, but under lines that are centred as it is.
    let is_body = |l: &LineSetting| {
        let centred = || {
            let off = (l.left + l.right - line.x - right) / 2.0;
            off.abs() <= size * 0.5
                && line.x - l.left >= size * 2.0
                && text_above.is_none_or(|above| (above.left - l.left).abs() <= size)
                && l.right - l.left >= body_size * RUNNING_LINE_EM
        };
        (l.size - body_size).abs() < 0.3
            && !l.bold
            && ((l.left - line.x).abs() <= size || centred())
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
pub(super) fn ends_in_a_page_number(text: &str) -> bool {
    text.rsplit_once(char::is_whitespace)
        .is_some_and(|(_, last)| !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `text` is the number and title of an article and nothing else: `제3조(점검)`,
/// `제3조의2 (점검)`.
pub(super) fn names_an_article(text: &str) -> bool {
    static TITLE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^제\s?\d{1,4}\s?조(?:의\s?\d+)?\s?[(（][^()（）]{1,40}[)）]$").unwrap()
    });
    TITLE.is_match(text.trim())
}

/// Whether `text` is the number and title of a chapter or a section of a regulation and nothing
/// else: `제1장 총칙`, `제2절 점검과 기록`.
pub(super) fn names_a_chapter(text: &str) -> bool {
    static TITLE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^제\s?\d{1,3}\s?[편장절관](?:의\s?\d+)?\s+[^.,;:]{1,30}$").unwrap()
    });
    let text = text.trim();
    TITLE.is_match(text) && !ends_in_a_page_number(text)
}

/// How many numbers deep a title of a regulation stands: the title of a chapter 1, those of its
/// sections and articles 2.
pub(super) fn clause_depth(text: &str) -> Option<usize> {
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
pub(super) fn opens_a_caption(text: &str) -> bool {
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
pub(super) fn is_clause_title(text: &str, line: &TextLine, body_size: f32) -> bool {
    line.font_size >= body_size - 0.5 && names_an_article(text)
}

/// Whether the line `below` an article's title `line` is the article's text: it starts under the
/// title, runs further, and is no clause of its own.
pub(super) fn clause_text_follows(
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
pub(super) fn clause_may_start_after(
    text: &str,
    above: &LineSetting,
    settings: &[LineSetting],
) -> bool {
    let edge = settings
        .iter()
        .filter(|l| l.left < above.right && above.left < l.right)
        .map(|l| l.right)
        .fold(f32::MIN, f32::max);
    !names_an_article(text)
        && (text.ends_with(['.', '!', '?', '。', '！', '？'])
            || above.right + above.size * 3.0 < edge)
}
