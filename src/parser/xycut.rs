//! Recursive XY-Cut algorithm for document layout segmentation.

/// A rectangular region with position and size, in page space (y grows up the page): `y` is
/// its top edge and [`Block::bottom`] its bottom edge, `height` below it.
#[derive(Debug, Clone, Copy)]
pub struct Block {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Block {
    pub fn right(&self) -> f32 {
        self.x + self.width
    }
    pub fn bottom(&self) -> f32 {
        self.y - self.height
    }
}

/// Gap thresholds for [`xycut_segment`].
#[derive(Debug, Clone, Copy)]
pub struct XyCutConfig {
    /// A vertical whitespace channel at least this wide splits a region whose two sides stand
    /// next to each other.
    pub min_x_gap: f32,
    /// A horizontal whitespace band at least this tall always splits a region.
    pub min_y_gap: f32,
    /// A narrower vertical channel, down to this width, splits a region only as a
    /// column gutter: when the text on each side spans at least
    /// [`GUTTER_MIN_SIDE_SHARE`] of the region's width and holds at least
    /// [`GUTTER_MIN_SIDE_BLOCKS`] lines. Gutters between text columns are a line
    /// height or two wide — far narrower than a safe unconditional cut — while the
    /// channel between a list's markers and its items is just as narrow but leaves
    /// a sliver on one side. Set it equal to `min_x_gap` to disable the rule.
    pub min_gutter: f32,
}

/// Minimum share of a region's width each side of a column gutter must span.
pub const GUTTER_MIN_SIDE_SHARE: f32 = 0.3;
/// Minimum number of lines on each side of a column gutter -- lines, not blocks: a page drawn a
/// word at a time puts a line's words on both sides of any space between two of them.
pub const GUTTER_MIN_SIDE_BLOCKS: usize = 3;

/// The narrowest a column beside a gutter can be when it is under [`GUTTER_MIN_SIDE_SHARE`]
/// of the region, in multiples of [`XyCutConfig::min_gutter`] — about six words of running
/// text; a list's markers or a column of figures is narrower.
pub const NARROW_COLUMN_MIN_GUTTERS: f32 = 6.0;
/// How much of such a column its lines of running text fill.
pub const NARROW_COLUMN_LINE_FILL: f32 = 0.6;

/// How far into a block its right edge is read when looking for a vertical channel, as a
/// share of [`XyCutConfig::min_gutter`] — the error a glyph-width estimate or a trailing side
/// bearing puts there.
pub const GUTTER_EDGE_SLACK: f32 = 0.2;

/// How far apart, in multiples of [`XyCutConfig::min_gutter`], two runs on one side of a channel
/// may stand and still be one line: an em, wider than the widest word space of a justified line.
///
/// A side's lines are joined only after the region is divided at the channel, so nothing
/// joined here crosses it. Across the whole region, runs are joined only up to the gutter
/// itself -- a wider join would put the two columns' lines together and close the gutter
/// being looked for.
pub const SIDE_JOIN_GUTTERS: f32 = 2.0;

/// Minimum share of a region's width a line must span to count as a line of running text
/// beside a gutter: a column's lines fill most of it, while the fragments a table of
/// contents (entries | page numbers), a chart's labels or a list's markers leave beside a
/// whitespace channel do not. A side reads as a text column when it holds at least
/// [`GUTTER_MIN_SIDE_BLOCKS`] such lines and they carry most of its text — a figure set in
/// the column adds many short label lines without making it any less a column of text.
pub const COLUMN_LINE_MIN_SHARE: f32 = 0.25;

/// The most bins a coverage profile holds, however far its text runs.
pub(crate) const MAX_PROFILE_BINS: f32 = 65_536.0;

/// The width of one bin of a coverage profile over `range` points: `finest`, or wider when that
/// would take more than [`MAX_PROFILE_BINS`] bins.
pub(crate) fn profile_bin(range: f32, finest: f32) -> f32 {
    (range / MAX_PROFILE_BINS).max(finest)
}

/// What recursive XY-cut made of a page's blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Segmentation {
    /// Reading-order groups, each a list of indices into the segmented blocks. Every block
    /// is in exactly one group.
    pub groups: Vec<Vec<usize>>,
    /// Regions left whole — read line by line across — although a whitespace channel
    /// divides their text into two sides that each look like a column of text (see
    /// [`COLUMN_LINE_MIN_SHARE`]). The split rules declined them; the reading order there
    /// is a guess.
    pub ambiguous_regions: usize,
}

impl Segmentation {
    /// The most groups set side by side at any height: 1 for a single column, 2 for two
    /// columns, and so on. 0 when there are no groups.
    ///
    /// XY-cut groups do not overlap, so groups whose vertical extents (the span of their
    /// blocks' centre lines) overlap stand next to each other.
    pub fn column_count(&self, blocks: &[Block]) -> usize {
        let mut events: Vec<(f32, i32)> = Vec::with_capacity(self.groups.len() * 2);
        for group in &self.groups {
            let centers = group.iter().map(|&i| blocks[i].y - blocks[i].height / 2.0);
            let (lo, hi) = centers.fold((f32::MAX, f32::MIN), |(lo, hi), c| (lo.min(c), hi.max(c)));
            if lo <= hi {
                events.push((lo, 1));
                events.push((hi, -1));
            }
        }
        // At equal heights, open before close: groups touching at a line overlap there.
        events.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
        let (mut open, mut most) = (0i32, 0i32);
        for (_, delta) in events {
            open += delta;
            most = most.max(open);
        }
        most as usize
    }
}

/// Segment blocks into reading-order groups using recursive XY-cut.
///
/// The groups as copies of the blocks; [`xycut_partition`] gives them as indices, with
/// what the segmentation could not decide.
pub fn xycut_segment(blocks: &[Block], config: &XyCutConfig) -> Vec<Vec<Block>> {
    xycut_partition(blocks, config)
        .groups
        .into_iter()
        .map(|group| group.into_iter().map(|i| blocks[i]).collect())
        .collect()
}

/// Segment blocks into reading-order groups using recursive XY-cut, by index.
pub fn xycut_partition(blocks: &[Block], config: &XyCutConfig) -> Segmentation {
    let mut segmentation = Segmentation::default();
    let all: Vec<usize> = (0..blocks.len()).collect();
    match blocks.len() {
        0 => {}
        1 => segmentation.groups.push(all),
        _ => {
            partition_recursive(blocks, &all, config, &mut segmentation);
            if segmentation.groups.is_empty() {
                segmentation.groups.push(all);
            }
        }
    }
    segmentation
}

fn partition_recursive(
    all: &[Block],
    indices: &[usize],
    config: &XyCutConfig,
    out: &mut Segmentation,
) {
    if indices.is_empty() {
        return;
    }
    if indices.len() == 1 {
        out.groups.push(indices.to_vec());
        return;
    }
    let blocks: Vec<Block> = indices.iter().map(|&i| all[i]).collect();

    let min_x = blocks.iter().map(|b| b.x).fold(f32::MAX, f32::min);
    let max_x = blocks.iter().map(|b| b.right()).fold(f32::MIN, f32::max);
    let min_y = blocks.iter().map(|b| b.bottom()).fold(f32::MAX, f32::min);
    let max_y = blocks.iter().map(|b| b.y).fold(f32::MIN, f32::max);

    let v_gap = find_best_vertical_gap(&blocks, min_x, max_x, config);
    let h_gap = find_best_horizontal_gap(&blocks, min_y, max_y, config.min_y_gap);

    let split_v = |at: f32| split_indices(all, indices, |b| b.x + b.width / 2.0 < at);
    let split_h = |at: f32| split_indices(all, indices, |b| b.y - b.height / 2.0 > at);

    // With no column gutter left in the region, a strip of letters stacked in its margin is
    // read on its own before the region is cut into bands, which would scatter it.
    if v_gap.is_none() {
        let strip = margin_strip(&blocks, min_x, max_x, config).map(split_v);
        if let Some(parts) = strip.filter(|parts| !parts.is_empty()) {
            for part in parts {
                partition_recursive(all, &part, config, out);
            }
            return;
        }
    }

    // A line centred over the region and standing above where its columns begin -- a byline
    // or a subtitle under a title -- is read before the columns, not as the first line of the
    // one it happens to stand over.
    if let Some((channel, _)) = v_gap {
        let head = centred_head(&blocks, min_x, max_x, config).map(split_h);
        // So is a caption with the channel between its number and its title; what is under it
        // divides at the channel all the same.
        let caption = || {
            let at = divided_head(&blocks, channel, config)?;
            let [caption, under] = <[Vec<usize>; 2]>::try_from(split_h(at)).ok()?;
            let sides = split_indices(all, &under, |b| b.x + b.width / 2.0 < channel);
            Some(std::iter::once(caption).chain(sides).collect())
        };
        let parts = head.filter(|parts| !parts.is_empty()).or_else(caption);
        if let Some(parts) = parts {
            for part in parts {
                partition_recursive(all, &part, config, out);
            }
            return;
        }
    }

    // What stands over wide columns -- the title of a slide whose text is set in cards -- is cut
    // off them before a band that runs through the columns is, which would read them in turns.
    if v_gap.is_none() {
        let tallest = h_gap.map_or(0.0, |(_, height)| height);
        let over = head_over_columns(&blocks, tallest, config).map(split_h);
        if let Some(parts) = over.filter(|parts| !parts.is_empty()) {
            for part in parts {
                partition_recursive(all, &part, config, out);
            }
            return;
        }
    }

    let parts: Vec<Vec<usize>> = match (v_gap, h_gap) {
        (Some((v_pos, v_width)), Some((_, h_height))) if v_width >= h_height => split_v(v_pos),
        (_, Some((h_pos, _))) => split_h(h_pos),
        (Some((v_pos, _)), None) => split_v(v_pos),
        (None, None) => match spanning_band(&blocks, min_x, max_x, config) {
            Some((band_top, band_bottom)) => {
                let center = |b: &Block| b.y - b.height / 2.0;
                let above = indices
                    .iter()
                    .copied()
                    .filter(|&i| center(&all[i]) > band_top);
                let below = indices
                    .iter()
                    .copied()
                    .filter(|&i| center(&all[i]) < band_bottom);
                let band = indices.iter().copied().filter(|&i| {
                    let c = center(&all[i]);
                    c <= band_top && c >= band_bottom
                });
                let parts: Vec<Vec<usize>> = [above.collect(), band.collect(), below.collect()]
                    .into_iter()
                    .filter(|p: &Vec<usize>| !p.is_empty())
                    .collect();
                if parts.len() > 1 {
                    parts
                } else {
                    Vec::new()
                }
            }
            None => match column_band(&blocks, config) {
                Some(at) => split_h(at),
                None => labelled_paragraph(all, indices, &blocks, config).unwrap_or_default(),
            },
        },
    };

    if parts.is_empty() {
        if reads_across_columns(&blocks, config) {
            out.ambiguous_regions += 1;
        }
        out.groups.push(indices.to_vec());
        return;
    }
    for part in parts {
        partition_recursive(all, &part, config, out);
    }
}

/// The height to cut `blocks` at to set apart their top line, when it stands over the columns
/// below it rather than in one: centred on the region (within half an em -- the gutter's
/// width) and with its centre above every other block's top. A column's own first line
/// starts at its column's edge, not at the region's centre; one that stands higher than
/// the other columns begin is still level with nothing but itself.
fn centred_head(blocks: &[Block], min_x: f32, max_x: f32, config: &XyCutConfig) -> Option<f32> {
    let centre = |b: &Block| b.y - b.height / 2.0;
    let lines = lines_of(blocks, config.min_gutter);
    let top = lines
        .iter()
        .max_by(|a, b| centre(&a.extent).total_cmp(&centre(&b.extent)))?;
    let middle = (top.extent.x + top.extent.right()) / 2.0;
    if (middle - (min_x + max_x) / 2.0).abs() > config.min_gutter {
        return None;
    }
    let others = || {
        blocks
            .iter()
            .enumerate()
            .filter(|(i, _)| !top.members.contains(i))
            .map(|(_, b)| b)
    };
    // A heading that starts where a column's text starts is that column's, however near the
    // region's centre it falls.
    if others().any(|b| (b.x - top.extent.x).abs() <= config.min_gutter / 2.0) {
        return None;
    }
    let others_top = others().map(|b| b.y).fold(f32::MIN, f32::max);
    (others_top > f32::MIN && centre(&top.extent) > others_top).then_some(others_top)
}

/// The height to cut `blocks` at to set apart their top line, when the `channel` found in what is
/// under it runs through a wide space of its own: `FIGURE 1-2:`, a tab, `BLOCK DIAGRAM` over a
/// drawing whose labels stand to the left of its boxes. Cut at the channel, the title would come
/// after the labels.
///
/// The line is in one size, larger than all under it. Titles of two columns side by side are, too,
/// and each of them starts where its column does or stands centred over it: here the part before
/// the channel starts where nothing under it does, and the one after it does neither.
fn divided_head(blocks: &[Block], channel: f32, config: &XyCutConfig) -> Option<f32> {
    /// How much larger the line is set than what is under it, at the least.
    const LARGER: f32 = 1.1;

    let centre = |b: &Block| b.y - b.height / 2.0;
    let middle = |b: &Block| b.x + b.width / 2.0;
    let top = blocks
        .iter()
        .max_by(|a, b| centre(a).total_cmp(&centre(b)))?;
    let (line, under): (Vec<&Block>, Vec<&Block>) = blocks
        .iter()
        .partition(|b| (centre(b) - centre(top)).abs() <= top.height / 2.0);
    let one_size = line
        .iter()
        .all(|b| (b.height - top.height).abs() <= top.height * 0.05);
    let under_top = under.iter().map(|b| b.y).fold(f32::MIN, f32::max);
    if !one_size
        || under.is_empty()
        || under.iter().any(|b| b.height * LARGER > top.height)
        || centre(top) <= under_top
    {
        return None;
    }
    // Where a side's part of the line, and its lines under it, start and end.
    let side = |of: &[&Block], left: bool| -> Vec<Block> {
        of.iter()
            .filter(|b| (middle(b) < channel) == left)
            .map(|b| **b)
            .collect()
    };
    let extent = |of: &[Block]| {
        let start = of.iter().map(|b| b.x).fold(f32::MAX, f32::min);
        (start, of.iter().map(Block::right).fold(f32::MIN, f32::max))
    };
    let heads = [side(&line, true), side(&line, false)];
    let columns = [side(&under, true), side(&under, false)];
    if heads.iter().chain(&columns).any(Vec::is_empty) {
        return None;
    }
    let aligned = |i: usize| {
        let (at, _) = extent(&heads[i]);
        lines_of(&columns[i], config.min_gutter)
            .iter()
            .any(|l| (l.extent.x - at).abs() <= config.min_gutter / 2.0)
    };
    let centred = {
        let centre_of = |(start, end): (f32, f32)| (start + end) / 2.0;
        let apart = centre_of(extent(&heads[1])) - centre_of(extent(&columns[1]));
        apart.abs() <= config.min_gutter
    };
    (!aligned(0) && !aligned(1) && !centred).then_some(under_top)
}

/// The height to cut `blocks` at to set apart the lines over columns that stand as far apart as
/// [`XyCutConfig::min_x_gap`]: the highest white band at least a line tall under which a channel of
/// that width, and no narrower than the `tallest` band of the region, divides all that is left.
fn head_over_columns(blocks: &[Block], tallest: f32, config: &XyCutConfig) -> Option<f32> {
    /// The most lines that are a head. Longer text over columns is a part of the page of its own.
    const HEAD_LINES: usize = 6;

    let em = type_size(blocks, config);
    let mut lines = lines_of(blocks, config.min_gutter);
    lines.sort_by(|a, b| b.extent.y.total_cmp(&a.extent.y));
    let mut floor = f32::MAX;
    for (over, line) in lines.iter().enumerate().take(HEAD_LINES + 1) {
        let top = line.extent.y;
        if over > 0 && floor - top >= em {
            let under: Vec<Block> = lines[over..]
                .iter()
                .flat_map(|l| l.members.iter().map(|&i| blocks[i]))
                .collect();
            let left = under.iter().map(|b| b.x).fold(f32::MAX, f32::min);
            let right = under.iter().map(Block::right).fold(f32::MIN, f32::max);
            let channel = find_best_vertical_gap(&under, left, right, config);
            if channel.is_some_and(|(_, width)| width >= config.min_x_gap.max(tallest)) {
                return Some((floor + top) / 2.0);
            }
        }
        floor = floor.min(line.extent.bottom());
    }
    None
}

/// `indices` split into those whose block satisfies `first` and the rest, in that order.
fn split_indices(
    all: &[Block],
    indices: &[usize],
    first: impl Fn(&Block) -> bool,
) -> Vec<Vec<usize>> {
    let (a, b): (Vec<usize>, Vec<usize>) = indices.iter().partition(|&&i| first(&all[i]));
    if a.is_empty() || b.is_empty() {
        Vec::new()
    } else {
        vec![a, b]
    }
}

/// Whether a region left whole nonetheless looks like two columns of text — see
/// [`text_column_gutter`].
fn reads_across_columns(blocks: &[Block], config: &XyCutConfig) -> bool {
    text_column_gutter(blocks, config.min_gutter).is_some()
}

/// The whitespace channel that divides `blocks` into two columns of text, if there is one:
/// a vertical channel at least `min_gutter` wide with a column of running text on each
/// side (see [`COLUMN_LINE_MIN_SHARE`]). The channel is looked for among all the
/// blocks, then among the narrow ones (at most half the extent) — a line set across both
/// columns fills the channel on its own line. Returns the channel's centre.
///
/// The fragments a table of contents (entries | page numbers), a chart's labels, a list's
/// markers or a table's cells leave beside a channel are short, so they never qualify:
/// what does is running text on both sides.
pub fn text_column_gutter(blocks: &[Block], min_gutter: f32) -> Option<f32> {
    let min_x = blocks.iter().map(|b| b.x).fold(f32::MAX, f32::min);
    let max_x = blocks.iter().map(|b| b.right()).fold(f32::MIN, f32::max);
    let range = max_x - min_x;
    if range <= 0.0 {
        return None;
    }
    let narrow = narrow_blocks(blocks, range, min_gutter);
    let divides_into_text_columns = |set: &[Block], channel: f32| -> bool {
        let side = |left: bool| {
            line_widths(
                set.iter()
                    .filter(|b| (b.x + b.width / 2.0 < channel) == left),
                min_gutter * SIDE_JOIN_GUTTERS,
            )
        };
        reads_as_text_column(&side(true), range) && reads_as_text_column(&side(false), range)
    };
    let two_columns = |set: &[Block]| -> Option<f32> {
        if set.len() < 2 * GUTTER_MIN_SIDE_BLOCKS {
            return None;
        }
        // Every channel wide enough, widest first: the widest is not always the gutter — a
        // margin tab or a column of figures beside the text leaves a wider one.
        vertical_channels(set, min_gutter)
            .into_iter()
            .find(|&channel| divides_into_text_columns(set, channel))
    };
    two_columns(blocks).or_else(|| two_columns(&narrow))
}

/// When a block that spans a column gutter is all that keeps a region from splitting,
/// cut the region into bands at that block: above it, its own line, below it.
///
/// A caption, title or running head set across both columns fills the gutter channel
/// on its line, so no vertical cut exists — and when it sits a line away from the
/// text, no horizontal one either; the columns were then read line by line across.
/// The gutter is found among the region's *narrow* blocks (at most half its width),
/// which must be the majority — in single-column text the wide lines are, and
/// nothing is banded. Returns the band's top and bottom, or `None` when there is no
/// such gutter or nothing crosses it; the caller bands the region only when that makes
/// it smaller.
fn spanning_band(
    blocks: &[Block],
    min_x: f32,
    max_x: f32,
    config: &XyCutConfig,
) -> Option<(f32, f32)> {
    let range = max_x - min_x;
    let narrow = narrow_blocks(blocks, range, config.min_gutter);
    if narrow.len() * 2 <= blocks.len() {
        return None;
    }
    let gutter_among = |set: &[Block]| {
        let lo = set.iter().map(|b| b.x).fold(f32::MAX, f32::min);
        let hi = set.iter().map(|b| b.right()).fold(f32::MIN, f32::max);
        find_best_vertical_gap(set, lo, hi, config).map(|(gutter, _)| gutter)
    };
    // A short line set across the columns -- a running head centred over the gutter, the
    // first half of a running foot -- is as narrow as a column's line and closes the gutter
    // among the narrow blocks on its own line. When no gutter shows, it is looked for past the
    // few lines that cross it (see `gutter_past_few_lines`).
    let gutter =
        gutter_among(&narrow).or_else(|| gutter_past_few_lines(&narrow, config, &gutter_among))?;

    // Lines of a text column fill most of their column; the fragments a table of
    // contents (entries | page numbers) or a chart's labels leave either side of a
    // channel do not.
    let text_column = |left: bool| {
        let lines = line_widths(
            narrow
                .iter()
                .filter(|b| (b.x + b.width / 2.0 < gutter) == left),
            config.min_gutter * SIDE_JOIN_GUTTERS,
        );
        reads_as_text_column(&lines, range)
    };
    if !text_column(true) || !text_column(false) {
        return None;
    }

    // A line set across the columns may be drawn in pieces none of which crosses the
    // gutter on its own; the line does.
    let spanning = lines_of(blocks, config.min_gutter)
        .into_iter()
        .map(|line| line.extent)
        .filter(|b| b.x < gutter && b.right() > gutter)
        .max_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal))?;
    Some((spanning.y, spanning.bottom()))
}

/// The most lines a channel may be crossed by and still be looked at as a gutter in
/// [`gutter_past_few_lines`]: a running head and a running foot.
const GUTTER_CROSSING_LINES: usize = 2;

/// How far past a gutter, on each side, a line crossing it must reach to be set across the
/// columns, in multiples of [`XyCutConfig::min_gutter`] (see [`gutter_past_few_lines`]). A
/// column's line that only pokes into a channel is not one.
const GUTTER_CROSSING_REACH: f32 = 2.0;

/// A gutter among `blocks` once the few lines set across it are set aside: a vertical channel
/// at least `min_gutter` wide that at most [`GUTTER_CROSSING_LINES`] lines cross, which
/// `gutter_among` finds a gutter in once those lines are gone -- and which each of them
/// reaches well past on both sides ([`GUTTER_CROSSING_REACH`]).
fn gutter_past_few_lines(
    blocks: &[Block],
    config: &XyCutConfig,
    gutter_among: &dyn Fn(&[Block]) -> Option<f32>,
) -> Option<f32> {
    let lines = lines_of(blocks, config.min_gutter);
    let most_crossing = GUTTER_CROSSING_LINES;
    let lo = lines.iter().map(|l| l.extent.x).fold(f32::MAX, f32::min);
    let hi = lines
        .iter()
        .map(|l| l.extent.right())
        .fold(f32::MIN, f32::max);
    if !(hi - lo).is_finite() {
        return None;
    }
    let resolution = profile_bin(hi - lo, 2.0);
    let bins = (((hi - lo) / resolution) as usize).max(1);
    let mut coverage = vec![0usize; bins];
    for line in &lines {
        let start = ((line.extent.x - lo) / resolution) as usize;
        let end = (((line.extent.right() - lo) / resolution) as usize).min(bins);
        for slot in coverage.iter_mut().take(end).skip(start) {
            *slot += 1;
        }
    }
    // Runs of bins crossed by few lines, widest first.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (i, &count) in coverage
        .iter()
        .chain(std::iter::once(&usize::MAX))
        .enumerate()
    {
        match (count <= most_crossing, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                runs.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    runs.retain(|&(s, e)| (e - s) as f32 * resolution >= config.min_gutter);
    runs.sort_by_key(|&(s, e)| std::cmp::Reverse(e - s));
    runs.into_iter().find_map(|(s, e)| {
        let centre = lo + (s + e) as f32 * resolution / 2.0;
        let crossing: Vec<&Line> = lines
            .iter()
            .filter(|l| l.extent.x < centre && l.extent.right() > centre)
            .collect();
        if crossing.is_empty() || crossing.len() > most_crossing {
            return None;
        }
        let set_aside: Vec<usize> = crossing
            .iter()
            .flat_map(|l| l.members.iter().copied())
            .collect();
        let rest: Vec<Block> = blocks
            .iter()
            .enumerate()
            .filter(|(i, _)| !set_aside.contains(i))
            .map(|(_, b)| *b)
            .collect();
        let gutter = gutter_among(&rest)?;
        let reach = config.min_gutter * GUTTER_CROSSING_REACH;
        crossing
            .iter()
            .all(|l| l.extent.x <= gutter - reach && l.extent.right() >= gutter + reach)
            .then_some(gutter)
    })
}

/// A line of text: blocks on one baseline that sit a word space apart or closer.
struct Line {
    extent: Block,
    members: Vec<usize>,
}

/// The lines `blocks` make: blocks on one baseline (centres within half a block height)
/// joined while the space between them is under `join_gap`.
///
/// A block is not always a line — a producer that positions justified text word by word
/// leaves one block per word — and the column tests are about lines: how far they run, and
/// whether one crosses a gutter. A gap of `join_gap` (the narrowest column gutter) or more
/// is never a word space, so no line is joined across a gutter.
fn lines_of(blocks: &[Block], join_gap: f32) -> Vec<Line> {
    let centre = |b: &Block| b.y - b.height / 2.0;
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    order.sort_by(|&a, &b| centre(&blocks[b]).total_cmp(&centre(&blocks[a])));

    let mut lines = Vec::new();
    let mut start = 0;
    while start < order.len() {
        // One baseline: every block whose centre is within half a height of the first's.
        let first = &blocks[order[start]];
        let mut end = start + 1;
        while end < order.len() {
            let b = &blocks[order[end]];
            if (centre(first) - centre(b)).abs() > first.height.max(b.height) / 2.0 {
                break;
            }
            end += 1;
        }
        let mut baseline = order[start..end].to_vec();
        baseline.sort_by(|&a, &b| blocks[a].x.total_cmp(&blocks[b].x));
        let mut current: Option<Line> = None;
        for i in baseline {
            let b = blocks[i];
            match &mut current {
                Some(line) if b.x - line.extent.right() < join_gap => {
                    let top = line.extent.y.max(b.y);
                    let bottom = line.extent.bottom().min(b.bottom());
                    let right = line.extent.right().max(b.right());
                    line.extent = Block {
                        x: line.extent.x,
                        y: top,
                        width: right - line.extent.x,
                        height: top - bottom,
                    };
                    line.members.push(i);
                }
                _ => {
                    lines.extend(current.take());
                    current = Some(Line {
                        extent: b,
                        members: vec![i],
                    });
                }
            }
        }
        lines.extend(current);
        start = end;
    }
    lines
}

/// The widths of the lines `blocks` make (see [`lines_of`]), shortest first.
fn line_widths<'a>(blocks: impl Iterator<Item = &'a Block>, join_gap: f32) -> Vec<f32> {
    let blocks: Vec<Block> = blocks.copied().collect();
    let mut widths: Vec<f32> = lines_of(&blocks, join_gap)
        .iter()
        .map(|line| line.extent.width)
        .collect();
    widths.sort_by(f32::total_cmp);
    widths
}

/// The blocks whose line spans at most half of `range` — what can make up a column. A line
/// set across the columns is wide even when drawn word by word, so none of its pieces is
/// kept.
fn narrow_blocks(blocks: &[Block], range: f32, join_gap: f32) -> Vec<Block> {
    lines_of(blocks, join_gap)
        .into_iter()
        .filter(|line| line.extent.width <= range * 0.5)
        .flat_map(|line| line.members.into_iter().map(|i| blocks[i]))
        .collect()
}

/// The fewest lines a band cut off by [`column_band`] has.
const BAND_MIN_LINES: usize = 2;

/// The height to cut a region at so that one part reads as two columns of text, when the
/// region as a whole does not: the columns end (or begin) at a band set across them — a
/// run of footnotes, a full-width table — that leaves no whitespace channel through the
/// region and too little space above it for a plain horizontal cut. Lines are tried as cut
/// points from the outside in, and the cut that leaves the larger columns part wins.
///
/// [`spanning_band`] covers the single line set across the columns; this covers the band of
/// several, whose lines need not even reach across both columns on their own — a
/// footnote's continuation line can be no wider than a column and still close the gutter.
///
/// What the other part is decides whether the cut is a boundary at all. A band is set
/// *across* the columns: some line of it crosses their gutter — a title over two columns, a
/// footnote rule's first note. A last line that stands inside one column is the column's
/// own, and cutting it off left the column part one line larger than the true boundary's,
/// so it won. And where the other part reads as columns too, the region is two column
/// systems stacked, and the boundary between them is where the gutter moves: a cut whose
/// two parts share a gutter is inside one system. The band can be two lines — a two-line
/// title over the columns is cut off as itself, not with the columns' first rows.
fn column_band(blocks: &[Block], config: &XyCutConfig) -> Option<f32> {
    let centre = |b: &Block| b.y - b.height / 2.0;
    let mut lines = lines_of(blocks, config.min_gutter);
    if lines.len() < GUTTER_MIN_SIDE_BLOCKS + BAND_MIN_LINES {
        return None;
    }
    lines.sort_by(|a, b| centre(&b.extent).total_cmp(&centre(&a.extent)));
    let gutter = |part: &[Line]| -> Option<f32> {
        let members: Vec<Block> = part
            .iter()
            .flat_map(|line| line.members.iter().map(|&i| blocks[i]))
            .collect();
        text_column_gutter(&members, config.min_gutter)
    };
    let crosses = |part: &[Line], at: f32| {
        part.iter()
            .any(|line| line.extent.x < at && line.extent.right() > at)
    };
    let mut best: Option<(usize, f32)> = None;
    // One line set across the columns is `spanning_band`'s, under its own stricter test.
    for cut in BAND_MIN_LINES..=lines.len() - BAND_MIN_LINES {
        let (above, below) = lines.split_at(cut);
        let (last_above, first_below) = (&above[above.len() - 1].extent, &below[0].extent);
        // Never between two lines that overlap: that would cut through text.
        if last_above.bottom() < first_below.y {
            continue;
        }
        let at = (centre(last_above) + centre(first_below)) / 2.0;
        for (part, other) in [(above, below), (below, above)] {
            if part.len() < GUTTER_MIN_SIDE_BLOCKS
                || best.is_some_and(|(size, _)| size >= part.len())
            {
                continue;
            }
            let Some(g) = gutter(part) else {
                continue;
            };
            let boundary = match gutter(other) {
                None => crosses(other, g),
                Some(h) => (h - g).abs() >= config.min_gutter,
            };
            if boundary {
                best = Some((part.len(), at));
            }
        }
    }
    best.map(|(_, at)| at)
}

/// Where `blocks` divide into separate reading flows side by side, if they do: the gutter
/// between two columns of text ([`text_column_gutter`]) or the channel that sets a margin
/// strip apart — the boundaries XY-Cut reads across only as two flows.
pub fn reading_boundary(blocks: &[Block], config: &XyCutConfig) -> Option<f32> {
    let min_x = blocks.iter().map(|b| b.x).fold(f32::MAX, f32::min);
    let max_x = blocks.iter().map(|b| b.right()).fold(f32::MIN, f32::max);
    text_column_gutter(blocks, config.min_gutter)
        .or_else(|| margin_strip(blocks, min_x, max_x, config))
}

/// Widest share of a region a margin strip may take — see [`margin_strip`].
pub const MARGIN_STRIP_MAX_SHARE: f32 = 0.12;

/// A strip of short blocks along the region's left or right edge that is a flow of its own,
/// returned as the centre of the channel that sets it apart.
///
/// A thumb-index tab set as letters stacked down the margin, or a column of margin notes,
/// stands beside the text with a channel narrower than a column gutter, so no other rule
/// cuts it off — and read with the text, its letters fall between the text's lines and
/// break its paragraphs apart. What sets it apart from a list's markers or a page's line
/// numbers, which also stand in a narrow strip, is that its lines are not the text's
/// lines: markers and line numbers sit on the baselines of the text beside them, a tab's
/// letters mostly do not. So the strip — at most [`MARGIN_STRIP_MAX_SHARE`] of the region,
/// at least [`GUTTER_MIN_SIDE_BLOCKS`] short blocks, across a channel at least
/// `min_gutter` wide — is cut off when most of its blocks share no baseline with the text and
/// it stands beside that text. Lines at the edge above or below the text's lines, as the units
/// of the tables taken out from under them are, belong where they stand.
fn margin_strip(blocks: &[Block], min_x: f32, max_x: f32, config: &XyCutConfig) -> Option<f32> {
    let range = max_x - min_x;
    if range <= 0.0 {
        return None;
    }
    let channels = vertical_channels(blocks, config.min_gutter);
    channels.into_iter().find(|&channel| {
        let (left, right): (Vec<&Block>, Vec<&Block>) =
            blocks.iter().partition(|b| b.x + b.width / 2.0 < channel);
        let sides = [(&left, &right), (&right, &left)];
        let is_strip = sides.into_iter().any(|(strip, text)| {
            let lo = strip.iter().map(|b| b.x).fold(f32::MAX, f32::min);
            let hi = strip.iter().map(|b| b.right()).fold(f32::MIN, f32::max);
            let at_edge = lo <= min_x + 0.5 || hi >= max_x - 0.5;
            let aligned = strip.iter().filter(|b| on_a_baseline_of(b, text)).count();
            at_edge
                && strip.len() >= GUTTER_MIN_SIDE_BLOCKS
                && text.len() >= GUTTER_MIN_SIDE_BLOCKS
                && hi - lo <= range * MARGIN_STRIP_MAX_SHARE
                && aligned * 2 < strip.len()
        });
        let whole = |side: Vec<&Block>| side.into_iter().copied().collect::<Vec<Block>>();
        is_strip && stand_side_by_side(&whole(left), &whole(right), type_size(blocks, config))
    })
}

/// Whether `b` stands on one line with any of `others`.
///
/// Text on one line shares its baseline to within a point or two, whatever its size; a
/// block's bottom stands just under its baseline, by a share of its height small enough
/// for the bottoms of one line's blocks to agree as closely.
fn on_a_baseline_of(b: &Block, others: &[&Block]) -> bool {
    others
        .iter()
        .any(|o| (o.bottom() - b.bottom()).abs() <= b.height.max(o.height) * 0.2)
}

/// The centres of the vertical whitespace channels at least `min_width` wide that run
/// through `blocks` — no block reaches into them — widest first.
fn vertical_channels(blocks: &[Block], min_width: f32) -> Vec<f32> {
    let lo = blocks.iter().map(|b| b.x).fold(f32::MAX, f32::min);
    let mut edges: Vec<(f32, f32)> = blocks.iter().map(|b| (b.x, b.right())).collect();
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut channels: Vec<(f32, f32)> = Vec::new();
    let mut reach = lo;
    for (left, right) in edges {
        if left - reach >= min_width {
            channels.push(((reach + left) / 2.0, left - reach));
        }
        reach = reach.max(right);
    }
    channels.sort_by(|a, b| b.1.total_cmp(&a.1));
    channels.into_iter().map(|(centre, _)| centre).collect()
}

/// The fewest lines of an aside set in a narrow column beside the text.
const ASIDE_MIN_LINES: usize = 6;

/// Whether lines of these widths fill a column `width` wide as running text does: at least
/// [`GUTTER_MIN_SIDE_BLOCKS`] of them span [`NARROW_COLUMN_LINE_FILL`] of it, and those carry
/// most of the text. A column of figures, a table's column of short cells or a list's markers
/// leave most of their width empty.
fn fills_its_column(widths: &[f32], width: f32) -> bool {
    let long: Vec<f32> = widths
        .iter()
        .copied()
        .filter(|&w| w >= width * NARROW_COLUMN_LINE_FILL)
        .collect();
    let all: f32 = widths.iter().sum();
    long.len() >= GUTTER_MIN_SIDE_BLOCKS && long.iter().sum::<f32>() * 2.0 >= all
}

/// Whether lines of these widths make a column of running text in a region `range` wide:
/// at least [`GUTTER_MIN_SIDE_BLOCKS`] of them span [`COLUMN_LINE_MIN_SHARE`] of it, and
/// those carry most of the text.
fn reads_as_text_column(widths: &[f32], range: f32) -> bool {
    let long: Vec<f32> = widths
        .iter()
        .copied()
        .filter(|&w| w >= range * COLUMN_LINE_MIN_SHARE)
        .collect();
    let all: f32 = widths.iter().sum();
    long.len() >= GUTTER_MIN_SIDE_BLOCKS && long.iter().sum::<f32>() * 2.0 >= all
}

fn find_best_vertical_gap(
    blocks: &[Block],
    min_x: f32,
    max_x: f32,
    config: &XyCutConfig,
) -> Option<(f32, f32)> {
    let min_gap = config.min_gutter.min(config.min_x_gap);
    let range = max_x - min_x;
    if !range.is_finite() || range < min_gap * 2.0 {
        return None;
    }

    let resolution = profile_bin(range, 2.0);
    let num_bins = ((range / resolution) as usize).max(1);
    let mut profile = vec![0u32; num_bins];

    // A block's right edge is where its text position ended, from glyph widths that are
    // often estimated: a column's line can reach a point or two past where its ink stops and
    // close a gutter only a line height wide. Its edge is read this much further in.
    let edge_slack = config.min_gutter * GUTTER_EDGE_SLACK;
    for block in blocks {
        let start = ((block.x - min_x) / resolution) as usize;
        let right = (block.right() - edge_slack).max(block.x);
        // However narrow it is, something stands there: a full stop drawn by itself.
        let end = (((right - min_x) / resolution) as usize).max(start + 1);
        for slot in profile.iter_mut().take(end.min(num_bins)).skip(start) {
            *slot += 1;
        }
    }

    let em = type_size(blocks, config);
    let qualifies = |start: usize, len: usize| -> bool {
        let width = len as f32 * resolution;
        if width < min_gap {
            return false;
        }
        let gap_left = min_x + start as f32 * resolution;
        let gap_right = gap_left + width;
        let center = (gap_left + gap_right) / 2.0;
        let (left, right): (Vec<Block>, Vec<Block>) =
            blocks.iter().partition(|b| b.x + b.width / 2.0 < center);
        // Two columns of running text are two columns wherever each starts and ends: the captions
        // of two figures set at different heights.
        let text_column = |side: &[Block]| {
            let widths = line_widths(side.iter(), config.min_gutter * SIDE_JOIN_GUTTERS);
            reads_as_text_column(&widths, range)
        };
        if !stand_side_by_side(&left, &right, em)
            && !stands_beside_a_paragraph(&left, &right, em, config)
            && !(text_column(&left) && text_column(&right))
        {
            return false;
        }
        if two_lines_across(&left, &right, width, em) {
            return false;
        }
        if width >= config.min_x_gap {
            return true;
        }
        if is_word_space(blocks, center, config) || names_beside_values(&left, &right, em) {
            return false;
        }
        // Each side is already one side of the channel, so its runs on one baseline are one
        // line however far apart. `column_band` counts lines of a region not yet split, where
        // joining without a limit would merge the columns, so it keeps its half-em join.
        if lines_of(&left, f32::INFINITY).len() < GUTTER_MIN_SIDE_BLOCKS
            || lines_of(&right, f32::INFINITY).len() < GUTTER_MIN_SIDE_BLOCKS
        {
            return false;
        }
        let min_side = range * GUTTER_MIN_SIDE_SHARE;
        let (left_width, right_width) = (gap_left - min_x, max_x - gap_right);
        if left_width >= min_side && right_width >= min_side {
            return true;
        }
        // In a region of three or more columns the gutter beside an outer column leaves it
        // well under the share — a quarter of four columns. It still divides text columns when
        // the other side holds a gutter of its own and this side is a column of text: wide
        // enough for one, its lines filling it. Two columns of unequal width stay declined.
        let narrow_is_left = left_width < right_width;
        let narrow_width = left_width.min(right_width);
        let wide_width = left_width.max(right_width);
        if right_width.max(left_width) < min_side
            || narrow_width < config.min_gutter * NARROW_COLUMN_MIN_GUTTERS
        {
            return false;
        }
        let beside_text = |narrow: &[Block], wide: &[Block]| {
            let lines = |side: &[Block]| lines_of(side, config.min_gutter * SIDE_JOIN_GUTTERS);
            let widths = |lines: &[Line]| lines.iter().map(|l| l.extent.width).collect::<Vec<_>>();
            let (narrow, wide) = (lines(narrow), lines(wide));
            let text: Vec<&Block> = wide.iter().map(|l| &l.extent).collect();
            let level = narrow
                .iter()
                .filter(|l| on_a_baseline_of(&l.extent, &text))
                .count();
            narrow.len() >= ASIDE_MIN_LINES
                && level * 2 < narrow.len()
                && fills_its_column(&widths(&narrow), narrow_width)
                && fills_its_column(&widths(&wide), wide_width)
        };
        // An aside is narrower than the text it stands beside and is lines of its own: most of
        // them are on no line of the text. The names beside the lines of a table are.
        let (narrow, wide) = if narrow_is_left {
            (&left, &right)
        } else {
            (&right, &left)
        };
        if beside_text(narrow, wide) {
            return true;
        }
        // A box or a heading set across the other side's columns closes its gutters on its
        // own lines; the gutter is looked for among the blocks no wider than half that side.
        let wide_columns: Vec<Block> = blocks
            .iter()
            .filter(|b| (b.x + b.width / 2.0 < center) != narrow_is_left)
            .filter(|b| b.width <= wide_width / 2.0)
            .copied()
            .collect();
        if vertical_channels(&wide_columns, config.min_gutter).is_empty() {
            return false;
        }
        let side = blocks
            .iter()
            .filter(|b| (b.x + b.width / 2.0 < center) == narrow_is_left);
        fills_its_column(
            &line_widths(side, config.min_gutter * SIDE_JOIN_GUTTERS),
            narrow_width,
        )
    };

    widest_qualifying_gap(&profile, resolution, min_x, qualifies)
}

/// The type size of a region: what most of its blocks are tall, no more than twice the narrowest
/// gutter, which is half an em of the page's text. A font whose glyphs are drawn at another scale
/// states a size of next to nothing, so it is taken to be at least [`MIN_TYPE_SIZE`].
fn type_size(blocks: &[Block], config: &XyCutConfig) -> f32 {
    /// Below this no text is set to be read.
    const MIN_TYPE_SIZE: f32 = 8.0;
    let mut heights: Vec<f32> = blocks.iter().map(|b| b.height).collect();
    heights.sort_by(f32::total_cmp);
    let median = heights.get(heights.len() / 2).copied().unwrap_or(0.0);
    median.min(config.min_gutter * 2.0).max(MIN_TYPE_SIZE)
}

/// Whether the two sides of a channel stand next to each other as columns do: level with one
/// another over more than one line.
///
/// Lines one below the other do not, whichever edge each is set at -- a date or a signature at
/// the right of a letter, a unit under a table -- and read from the top down. Nor does a line
/// with a part at either edge, as a letterhead has: it reads across, and what is under it after.
///
/// A line is taken to be at least `em` tall, the region's [`type_size`]: lines of next to no
/// stated height would be level with none but those on their very baseline.
fn stand_side_by_side(left: &[Block], right: &[Block], em: f32) -> bool {
    /// The lines that overlap in height, one with the next: one row of the page, or a stretch of
    /// lines set off against each other. `lines` counts each side's.
    #[derive(Default)]
    struct Row {
        lines: [usize; 2],
        last: [f32; 2],
    }
    let mut extents: Vec<(f32, f32, usize)> = [left, right]
        .into_iter()
        .enumerate()
        .flat_map(|(side, blocks)| {
            blocks.iter().map(move |b| {
                // Boxes of lines set tight touch or overlap a little without being level.
                let half = b.height.max(em) * (1.0 - TIGHT_LINES_OVERLAP) / 2.0;
                let centre = b.y - b.height / 2.0;
                (centre - half, centre + half, side)
            })
        })
        .collect();
    extents.sort_by(|a, b| a.0.total_cmp(&b.0));

    let (mut row, mut row_top, mut row_before_is_shared) = (Row::default(), f32::MIN, false);
    for (bottom, top, side) in extents {
        if bottom >= row_top {
            row_before_is_shared = row.lines[0] > 0 && row.lines[1] > 0;
            row = Row::default();
        }
        row_top = row_top.max(top);
        if row.lines[side] == 0 || bottom - row.last[side] > em / 2.0 {
            row.lines[side] += 1;
            row.last[side] = bottom;
        }
        let shared = row.lines[0] > 0 && row.lines[1] > 0;
        if shared && (row_before_is_shared || row.lines[0] > 1 || row.lines[1] > 1) {
            return true;
        }
    }
    false
}

/// Whether what a channel `gap` wide divides is two lines read across, and no columns: one side
/// is much narrower than the gap and is two lines, each on the baseline of a line of the other
/// side, whose own further lines are all above the two or all below them.
///
/// The first rows of a table that goes on over the page are such, `Item  Amount` over
/// `Part A  558` under the paragraph before it. As columns the names would come apart from their
/// figures.
fn two_lines_across(left: &[Block], right: &[Block], gap: f32, em: f32) -> bool {
    /// Two baselines this close, in ems, are one.
    const LEVEL: f32 = 0.1;

    let level = |a: f32, b: f32| (a - b).abs() <= em * LEVEL;
    let ends = |side: &[Block], other: &[Block]| {
        let start = side.iter().map(|b| b.x).fold(f32::MAX, f32::min);
        let end = side.iter().map(Block::right).fold(f32::MIN, f32::max);
        let low = side.iter().map(Block::bottom).fold(f32::MAX, f32::min);
        let high = side.iter().map(Block::bottom).fold(f32::MIN, f32::max);
        let either = |b: &Block| level(b.bottom(), low) || level(b.bottom(), high);
        let further = || other.iter().filter(|b| !either(b));
        (end - start) * 2.0 <= gap
            && !level(low, high)
            && side.iter().all(either)
            && [low, high]
                .iter()
                .all(|&line| other.iter().any(|b| level(b.bottom(), line)))
            && (further().all(|b| b.bottom() > high) || further().all(|b| b.bottom() < low))
    };
    ends(left, right) || ends(right, left)
}

/// Whether the lines left of a channel name those right of it: `Department` over `Issued on`, each
/// with its value on its own line. Read as columns, all the names would come before the values.
///
/// Every value stands on the line of a name, the names and the values start at one place each, and
/// both are short; what else the left side has, a heading, is above the first name or below the
/// last.
fn names_beside_values(left: &[Block], right: &[Block], em: f32) -> bool {
    /// The mean length of names, and of values, in ems.
    const SHORT: f32 = 8.0;
    /// How far apart names and values start, in ems.
    const NEAR: f32 = 12.0;
    /// Two starts, or two baselines, this close, in ems, are at one place.
    const AT_ONE: f32 = 0.25;

    let sorted = |side: &[Block]| {
        let mut lines: Vec<Block> = lines_of(side, f32::INFINITY)
            .into_iter()
            .map(|l| l.extent)
            .collect();
        lines.sort_by(|a, b| b.bottom().total_cmp(&a.bottom()));
        lines
    };
    let (names, values) = (sorted(left), sorted(right));
    let level = |a: &Block, b: &Block| (a.bottom() - b.bottom()).abs() <= em * AT_ONE;
    let Some(first) = values
        .first()
        .and_then(|v| names.iter().position(|n| level(n, v)))
    else {
        return false;
    };
    let Some(names) = names.get(first..first + values.len()) else {
        return false;
    };
    let short = |lines: &[Block]| {
        lines.iter().map(|l| l.width).sum::<f32>() <= em * SHORT * lines.len() as f32
    };
    let one_start = |lines: &[Block]| {
        lines
            .iter()
            .all(|l| (l.x - lines[0].x).abs() <= em * AT_ONE)
    };
    names.iter().zip(&values).all(|(n, v)| level(n, v))
        && short(names)
        && short(&values)
        && one_start(names)
        && one_start(&values)
        && values[0].x - names[0].x <= em * NEAR
}

/// Baselines at least this many ems apart leave room for a line between them.
const ROOM_FOR_A_LINE: f32 = 2.0;

/// How much of the measure a line that runs on fills.
const FULL_LINE: f32 = 0.75;

/// The fewest lines that make a paragraph a label can stand beside (see [`paragraph_beside`]).
const LABELLED_PARAGRAPH_LINES: usize = 3;

/// The most lines of a region looked at for a label, each against those around it: more than a
/// page of text has.
const LABELLED_REGION_MAX_LINES: usize = 1000;

/// The paragraph that `lines` -- the text to one side of `label`, from the top down -- runs on in
/// past the height `label` stands at, as the range of its lines in `lines`.
///
/// Lines that start at one place (an indent apart at most) with no room for another line
/// between them are one passage, and the line above the label's place reaching the passage's
/// end says the next one goes on from it: what stands beside them there, the name of a part in
/// a picture, is no part of the sentence. Short lines, as an address has, do not run on, and a
/// date or a unit on a line of its own has no line level with it.
fn paragraph_beside(lines: &[Block], label: &Block, em: f32) -> Option<std::ops::Range<usize>> {
    const MAX_INDENT: f32 = 2.0;
    /// How much further apart than the lines at the label two others of the passage may be.
    const PITCH_SLACK: f32 = 1.25;
    /// The narrowest measure running text is set in, in ems.
    const MIN_MEASURE: f32 = 10.0;
    let centre = |b: &Block| b.y - b.height / 2.0;
    let at = centre(label);
    let next = lines.partition_point(|l| centre(l) >= at - em / 4.0);
    if next == 0 || next == lines.len() {
        return None;
    }
    let pitch = centre(&lines[next - 1]) - centre(&lines[next]);
    let follows = |upper: usize, most: f32| {
        let (upper, lower) = (&lines[upper], &lines[upper + 1]);
        let apart = centre(upper) - centre(lower);
        (upper.x - lower.x).abs() <= em * MAX_INDENT && apart > em / 2.0 && apart <= most
    };
    if pitch >= em * ROOM_FOR_A_LINE || !follows(next - 1, pitch) {
        return None;
    }
    let (mut start, mut end) = (next - 1, next + 1);
    while start > 0 && follows(start - 1, pitch * PITCH_SLACK) {
        start -= 1;
    }
    while end < lines.len() && follows(end - 1, pitch * PITCH_SLACK) {
        end += 1;
    }
    let passage = &lines[start..end];
    let measure = passage.iter().map(|l| l.width).fold(0.0, f32::max);
    (passage.len() >= LABELLED_PARAGRAPH_LINES
        && measure >= em * MIN_MEASURE
        && lines[next - 1].width >= measure * FULL_LINE)
        .then_some(start..end)
}

/// The passage of `text` that `label` stands beside, when what is beside that passage is no
/// part of its lines: a label or two with clear room between, or a passage of its own.
///
/// Most lines of the passage fill its measure: one long line among short ones, as in the entries
/// of a resume with their dates at the right edge, does not make them a sentence.
///
/// The page numbers of a contents list and the cells of a table also stand beside lines set one
/// under the other, but at most of those lines; the number of an equation and the limits of a
/// sum stand close, or by lines that do not fill a measure.
fn labelled_passage(
    text: &[Block],
    others: &[Block],
    label: &Block,
    em: f32,
) -> Option<std::ops::Range<usize>> {
    /// The lines of a passage for each label beside it.
    const LINES_PER_LABEL: usize = 2;
    /// The most pairs of lines compared for a passage beside a passage: two columns of a hundred.
    const OWN_PASSAGE_MAX_PAIRS: usize = 10_000;
    /// How far from the passage a label stands, in ems.
    const LABEL_ROOM: f32 = 2.0;

    let range = paragraph_beside(text, label, em)?;
    let passage = &text[range.clone()];
    let measure = passage.iter().map(|b| b.width).fold(0.0, f32::max);
    let full = |b: &&Block| b.width >= measure * FULL_LINE;
    if passage.iter().filter(full).count() * 2 < passage.len() {
        return None;
    }
    let centre = |b: &Block| b.y - b.height / 2.0;
    let (top, bottom) = (
        centre(&passage[0]) + em / 4.0,
        centre(&passage[passage.len() - 1]) - em / 4.0,
    );
    let left = passage.iter().map(|b| b.x).fold(f32::MAX, f32::min);
    let right = passage.iter().map(Block::right).fold(f32::MIN, f32::max);
    let room = |b: &Block| (b.x - right).max(left - b.right());
    let beside: Vec<Block> = others
        .iter()
        .filter(|b| (bottom..=top).contains(&centre(b)) && room(b) > 0.0)
        .copied()
        .collect();
    let labels = beside.len() * LINES_PER_LABEL <= passage.len() && room(label) >= em * LABEL_ROOM;
    let own_passage = || {
        passage.len() * beside.len() <= OWN_PASSAGE_MAX_PAIRS
            && passage
                .iter()
                .any(|line| paragraph_beside(&beside, line, em).is_some())
    };
    (labels || own_passage()).then_some(range)
}

/// Whether a line on one side of a channel stands beside a paragraph on the other (see
/// [`labelled_passage`]).
fn stands_beside_a_paragraph(
    left: &[Block],
    right: &[Block],
    em: f32,
    config: &XyCutConfig,
) -> bool {
    let lines = |side: &[Block]| -> Vec<Block> {
        lines_of(side, config.min_gutter * SIDE_JOIN_GUTTERS)
            .into_iter()
            .map(|l| l.extent)
            .collect()
    };
    let (left, right) = (lines(left), lines(right));
    if left.len() + right.len() > LABELLED_REGION_MAX_LINES {
        return false;
    }
    let beside = |labels: &[Block], text: &[Block]| {
        labels
            .iter()
            .any(|label| labelled_passage(text, labels, label, em).is_some())
    };
    beside(&right, &left) || beside(&left, &right)
}

/// The region cut above and below a paragraph with a label beside it, where lines as wide as
/// the region over or under the two close the channel between them.
fn labelled_paragraph(
    all: &[Block],
    indices: &[usize],
    blocks: &[Block],
    config: &XyCutConfig,
) -> Option<Vec<Vec<usize>>> {
    let lines: Vec<Block> = lines_of(blocks, config.min_gutter)
        .into_iter()
        .map(|l| l.extent)
        .collect();
    if lines.len() > LABELLED_REGION_MAX_LINES {
        return None;
    }
    let em = type_size(blocks, config);
    let centre = |b: &Block| b.y - b.height / 2.0;
    lines.iter().find_map(|label| {
        let side = |on_side: &dyn Fn(&Block) -> bool| {
            // Another label's letters can stand between this one and the text.
            let widest = lines
                .iter()
                .filter(|l| on_side(l) && (centre(l) - centre(label)).abs() < em * 2.0)
                .max_by(|a, b| a.width.total_cmp(&b.width))?;
            let text: Vec<Block> = lines
                .iter()
                .filter(|l| on_side(l) && l.x < widest.right() && widest.x < l.right())
                .copied()
                .collect();
            let paragraph = labelled_passage(&text, &lines, label, em)?;
            let (first, last) = (&text[paragraph.start], &text[paragraph.end - 1]);
            // A line set in pieces -- words spaced out to the measure, the terms of a formula --
            // right above or below is more of the paragraph, and no place to cut.
            let next_line = em * ROOM_FOR_A_LINE;
            let runs_on = text[..paragraph.start]
                .last()
                .is_some_and(|l| centre(l) - centre(first) < next_line)
                || text
                    .get(paragraph.end)
                    .is_some_and(|l| centre(last) - centre(l) < next_line);
            if runs_on {
                return None;
            }
            let (top, bottom) = (centre(first) + em / 4.0, centre(last) - em / 4.0);
            let mut parts = vec![Vec::new(), Vec::new(), Vec::new()];
            for &i in indices {
                let c = centre(&all[i]);
                parts[usize::from(c <= top) + usize::from(c < bottom)].push(i);
            }
            let band: Vec<Block> = parts[1].iter().map(|&i| all[i]).collect();
            let left = band.iter().map(|b| b.x).fold(f32::MAX, f32::min);
            let right = band.iter().map(|b| b.right()).fold(f32::MIN, f32::max);
            parts.retain(|part| !part.is_empty());
            (parts.len() > 1 && find_best_vertical_gap(&band, left, right, config).is_some())
                .then_some(parts)
        };
        side(&|l| l.right() + config.min_gutter <= label.x)
            .or_else(|| side(&|l| l.x >= label.right() + config.min_gutter))
    })
}

/// How much of their height two lines one below the other may share (see [`stand_side_by_side`]).
const TIGHT_LINES_OVERLAP: f32 = 0.25;

/// Whether the channel at `center` is the space between two words that happens to fall at one
/// place on every line, as in a list whose items open with the same words.
///
/// On most of the lines that run on across it, the room it leaves is no gutter's -- the profile
/// that found it is read in bins, up to two of them wider than the room itself -- or is the room
/// between the line's other words. Only a line of several short pieces shows its word spaces: the
/// other gaps of a line drawn a column at a time are gutters.
fn is_word_space(blocks: &[Block], center: f32, config: &XyCutConfig) -> bool {
    let reach = config.min_gutter * GUTTER_EDGE_SLACK;
    let narrowest = config.min_gutter - reach;
    let (mut across, mut spaces) = (0, 0);
    for line in lines_of(blocks, f32::INFINITY) {
        // The line's words, a producer that places every letter by itself drawing them in letters.
        let letters: Vec<Block> = line.members.iter().map(|&i| blocks[i]).collect();
        let words = lines_of(&letters, config.min_gutter * LETTER_JOIN_GUTTERS);
        let gaps: Vec<f32> = words
            .windows(2)
            .map(|w| w[1].extent.x - w[0].extent.right())
            .collect();
        // The channel's edges were read in bins and a little way into the words before it, which
        // can put its centre just inside the last of their letters.
        let off = |w: &[Line]| (w[0].extent.right() + w[1].extent.x - center * 2.0).abs();
        let Some((at, _)) = words
            .windows(2)
            .enumerate()
            .filter(|(_, w)| w[0].extent.right() <= center + reach && w[1].extent.x >= center)
            .min_by(|(_, a), (_, b)| off(a).total_cmp(&off(b)))
        else {
            continue;
        };
        across += 1;
        let mut others = gaps.clone();
        let room = others.remove(at);
        others.sort_by(f32::total_cmp);
        let drawn_in_words = others.len() >= 2
            && words.iter().map(|w| w.extent.width).sum::<f32>()
                <= line.extent.height * WORD_MAX_EMS * words.len() as f32;
        if room < narrowest
            || (drawn_in_words && room <= others[others.len() / 2] * WORD_SPACE_EVENNESS)
        {
            spaces += 1;
        }
    }
    spaces * 2 > across
}

/// The mean length of a line's pieces, in multiples of the line's height, up to which they are
/// its words (see [`is_word_space`]).
const WORD_MAX_EMS: f32 = 5.0;

/// How far apart, in multiples of [`XyCutConfig::min_gutter`], two blocks of a line may stand and
/// still be letters of one word (see [`is_word_space`]): a seventh of an em.
const LETTER_JOIN_GUTTERS: f32 = 0.3;

/// How much wider than a line's middle word space another of its word spaces may be.
const WORD_SPACE_EVENNESS: f32 = 1.2;

/// The widest run of empty bins that `qualifies(start_bin, len_bins)` accepts, as
/// `(center, width)`.
fn widest_qualifying_gap(
    profile: &[u32],
    resolution: f32,
    offset: f32,
    qualifies: impl Fn(usize, usize) -> bool,
) -> Option<(f32, f32)> {
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < profile.len() {
        if profile[i] != 0 {
            i += 1;
            continue;
        }
        let start = i;
        while i < profile.len() && profile[i] == 0 {
            i += 1;
        }
        let len = i - start;
        if best.is_none_or(|(_, best_len)| len > best_len) && qualifies(start, len) {
            best = Some((start, len));
        }
    }
    best.map(|(start, len)| {
        let width = len as f32 * resolution;
        (
            offset + (start as f32 + len as f32 / 2.0) * resolution,
            width,
        )
    })
}

fn find_best_horizontal_gap(
    blocks: &[Block],
    min_y: f32,
    max_y: f32,
    min_gap: f32,
) -> Option<(f32, f32)> {
    let range = max_y - min_y;
    if !range.is_finite() || range < min_gap * 2.0 {
        return None;
    }

    let resolution = profile_bin(range, 2.0);
    let num_bins = ((range / resolution) as usize).max(1);
    let mut profile = vec![0u32; num_bins];

    for block in blocks {
        let top = block.y;
        let bottom = block.bottom();
        let start = ((bottom - min_y) / resolution).max(0.0) as usize;
        let end = ((top - min_y) / resolution) as usize;
        for slot in profile.iter_mut().take(end.min(num_bins)).skip(start) {
            *slot += 1;
        }
    }

    find_widest_gap(&profile, resolution, min_y, min_gap)
}

fn find_widest_gap(
    profile: &[u32],
    resolution: f32,
    offset: f32,
    min_gap: f32,
) -> Option<(f32, f32)> {
    let mut best_start = 0;
    let mut best_len = 0;
    let mut cur_start = 0;
    let mut cur_len = 0;

    for (i, &count) in profile.iter().enumerate() {
        if count == 0 {
            if cur_len == 0 {
                cur_start = i;
            }
            cur_len += 1;
        } else {
            if cur_len > best_len {
                best_start = cur_start;
                best_len = cur_len;
            }
            cur_len = 0;
        }
    }
    if cur_len > best_len {
        best_start = cur_start;
        best_len = cur_len;
    }

    let gap_width = best_len as f32 * resolution;
    if gap_width >= min_gap {
        let gap_center = offset + (best_start as f32 + best_len as f32 / 2.0) * resolution;
        Some((gap_center, gap_width))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of one column's lines, `count` of them `width` wide from `top` down at a 12 pt pitch.
    fn column(x: f32, top: f32, count: usize, width: f32, height: f32) -> Vec<Block> {
        (0..count)
            .map(|i| Block {
                x,
                y: top - i as f32 * 12.0,
                width,
                height,
            })
            .collect()
    }

    /// A font whose glyphs are drawn at another scale states a size near nothing; lines set a
    /// little lower than their neighbours' are level with them all the same.
    #[test]
    fn columns_of_a_font_of_no_stated_size_stand_side_by_side() {
        let left = column(72.0, 700.0, 6, 220.0, 0.12);
        let right = column(312.0, 697.0, 6, 220.0, 0.12);
        assert!(stand_side_by_side(&left, &right, 8.0));
    }

    /// A full stop drawn by itself, narrower than the profile is fine, is there all the same: the
    /// room around it is no gap between two columns.
    #[test]
    fn a_full_stop_by_itself_stands_in_the_space_around_it() {
        let config = XyCutConfig {
            min_x_gap: 60.0,
            min_y_gap: 36.0,
            min_gutter: 5.0,
        };
        let line = |y: f32| {
            let at = |x: f32, width: f32| Block {
                x,
                y,
                width,
                height: 11.0,
            };
            // Two passages, the stop of each line under 3 points from either.
            [at(72.0, 200.0), at(274.8, 2.4), at(279.8, 200.0)]
        };
        let blocks: Vec<Block> = (0..6).flat_map(|i| line(700.0 - 16.0 * i as f32)).collect();
        assert_eq!(xycut_segment(&blocks, &config).len(), 1);
    }

    /// `FIGURE 1-2:   BLOCK DIAGRAM` over a drawing with labels to the left of its boxes, and two
    /// titles each over a column of its own.
    #[test]
    fn a_caption_with_the_channel_in_it_is_read_before_the_drawing() {
        let config = XyCutConfig {
            min_x_gap: 10.0,
            min_y_gap: 36.0,
            min_gutter: 5.0,
        };
        let under = |x: f32, width: f32| {
            (0..6).map(move |i| Block {
                x,
                y: 460.0 - 20.0 * i as f32,
                width,
                height: 8.0,
            })
        };
        let first_group = |number_at: f32, title_at: f32| {
            let head = |x: f32, width: f32| Block {
                x,
                y: 485.0,
                width,
                height: 10.0,
            };
            let mut blocks = vec![head(number_at, 40.0), head(title_at, 86.0)];
            blocks.extend(under(106.0, 18.0));
            blocks.extend(under(160.0, 10.0));
            // The rest of each line is a piece of its own, by chance where the title starts.
            blocks.extend(under(171.0, 229.0));
            xycut_segment(&blocks, &config)[0].len()
        };
        assert_eq!(first_group(81.0, 171.0), 2, "the caption by itself");
        assert_eq!(first_group(81.0, 160.0), 7, "a title at its column's edge");
        assert_eq!(first_group(81.0, 237.0), 7, "a title centred over it");
        assert_eq!(first_group(106.0, 171.0), 7, "the first at its column's");
    }

    /// Two passages of text at the two edges, one ending above where the other starts, are
    /// columns; two short lines there are not.
    #[test]
    fn passages_at_different_heights_are_columns_and_single_lines_are_not() {
        let config = XyCutConfig {
            min_x_gap: 60.0,
            min_y_gap: 36.0,
            min_gutter: 5.0,
        };
        let split = |right_top: f32, count: usize| {
            let mut blocks = column(72.0, 640.0, count, 160.0, 10.0);
            blocks.extend(column(400.0, right_top, count, 160.0, 10.0));
            find_best_vertical_gap(&blocks, 72.0, 560.0, &config).is_some()
        };
        assert!(split(700.0, 4));
        assert!(!split(660.0, 1));
        assert!(!split(640.0, 1), "one line with a part at either edge");
        assert!(split(640.0, 2));
    }

    /// An aside of short lines beside the text is read on its own, whatever its width; names on
    /// the lines of what they name are read with them.
    #[test]
    fn an_aside_beside_the_text_is_a_column() {
        let page = |offset: f32| {
            let mut blocks = column(57.0, 700.0, 30, 159.0, 9.0);
            let pitch = blocks[0].y - blocks[1].y;
            let mut aside = column(246.0, 700.0 + pitch * offset, 25, 62.0, 9.0);
            blocks.append(&mut aside);
            blocks
        };
        let config = XyCutConfig {
            min_x_gap: 60.0,
            min_y_gap: 36.0,
            min_gutter: 4.5,
        };
        assert_eq!(xycut_segment(&page(0.4), &config).len(), 2);
        assert_eq!(xycut_segment(&page(0.0), &config).len(), 1);
    }

    /// Where the lines of a page say the same, their word spaces stand one under the other, and
    /// with the widths read in bins the middle of one can fall on the letter before it.
    #[test]
    fn a_word_space_at_one_place_on_every_line_is_no_gutter() {
        let config = XyCutConfig {
            min_x_gap: 60.0,
            min_y_gap: 36.0,
            min_gutter: 6.0,
        };
        for at in [0.0, 0.5, 1.0, 1.5] {
            let mut blocks = Vec::new();
            for line in 0..5 {
                let top = 769.0 - 33.0 * line as f32;
                let mut x = 57.0;
                for word in [1, 4, 14, 9, 3] {
                    for _ in 0..word {
                        blocks.push(Block {
                            x,
                            y: top,
                            width: 10.4,
                            height: 12.0,
                        });
                        x += 10.4;
                    }
                    x += 3.1;
                }
                let last = Block {
                    x: 57.0 - at,
                    y: top,
                    width: 1.0,
                    height: 12.0,
                };
                blocks.push(last);
            }
            assert_eq!(xycut_segment(&blocks, &config).len(), 1, "{at}");
        }
    }

    /// Three names with their values are three lines, over the heading and the text under them.
    #[test]
    fn short_names_beside_their_values_are_no_columns() {
        let config = XyCutConfig {
            min_x_gap: 60.0,
            min_y_gap: 36.0,
            min_gutter: 6.0,
        };
        let block = |x: f32, line: usize, width: f32| Block {
            x,
            y: 700.0 - 19.0 * line as f32,
            width,
            height: 12.0,
        };
        let mut blocks = vec![
            block(57.0, 0, 21.0),
            block(119.0, 0, 52.0),
            block(57.0, 1, 31.0),
            block(119.0, 1, 31.0),
            block(57.0, 2, 31.0),
            block(119.0, 2, 60.0),
            block(57.0, 4, 45.0),
        ];
        let found =
            |blocks: &[Block]| find_best_vertical_gap(blocks, 57.0, 181.0, &config).is_some();
        assert!(!found(&blocks));
        // Lines of two columns stand at heights of their own.
        for b in blocks.iter_mut().filter(|b| b.x > 100.0) {
            b.y -= 7.0;
        }
        assert!(found(&blocks));
    }

    /// Two names at one edge and their figures at the other are two lines; three are left to be
    /// columns, and so are lines not on the names' baselines.
    #[test]
    fn the_ends_of_two_lines_are_no_column() {
        let config = XyCutConfig {
            min_x_gap: 60.0,
            min_y_gap: 36.0,
            min_gutter: 5.0,
        };
        let split = |count: usize, down: f32| {
            let mut blocks = column(72.0, 640.0, count, 40.0, 10.0);
            blocks.extend(column(500.0, 640.0 - down, count, 20.0, 10.0));
            find_best_vertical_gap(&blocks, 72.0, 520.0, &config).is_some()
        };
        assert!(!split(2, 0.0));
        assert!(split(3, 0.0));
        assert!(split(2, 4.0));

        // Under a paragraph's short lines they are still two lines; with a line of the paragraph
        // between them they are notes at its side.
        let mut blocks = column(72.0, 700.0, 3, 90.0, 10.0);
        blocks.extend(column(72.0, 640.0, 2, 40.0, 10.0));
        blocks.extend(column(500.0, 640.0, 2, 20.0, 10.0));
        assert!(find_best_vertical_gap(&blocks, 72.0, 520.0, &config).is_none());
        blocks.push(Block {
            y: 634.0,
            ..blocks[3]
        });
        assert!(find_best_vertical_gap(&blocks, 72.0, 520.0, &config).is_some());
    }
}
