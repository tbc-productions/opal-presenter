//! Words that flow onto more slides: splitting a slide whose text does not
//! fit its box.
//!
//! A slide may carry optional break points ([`Slide::optional_breaks`],
//! from the item's `{"break": "optional"}` lines), places the author marked
//! as good to split at. Breaks the author forced are separate slides
//! already.
//!
//! **Splitting comes before shrinking.** When a slide's words do
//! not fit at their style's size, [`TextLayout::flow_cuts`] finds where to
//! cut them, on every output size given at once (so every output shows the
//! same slides):
//!
//! 1. At the optional breaks alone, if that is enough: as few as make every
//!    part fit, then the largest smallest text, then the most even parts.
//! 2. Otherwise the parts between breaks are put together where they fit,
//!    and a part that does not fit on its own is cut between its lines
//!    (never inside a line) into as few parts as fit, its lines spread
//!    evenly: six lines that need two slides become three and three.
//! 3. Only a line too long for the box on its own shrinks (down to the
//!    minimum, then it overflows). It goes on a slide of its own, so the
//!    lines around it keep their size.
//!
//! "Fits" follows the fit mode: fixed text must not overflow; other text
//! must not overflow, go below its minimum or need to be smaller than its
//! style's size.
//!
//! [`TextLayout::split_item`] splits each of an item's slides this way. With
//! one size across the item, the parts count as slides of the item and
//! share one size.

use crate::fit::{FitMode, SizeGroup, TextFrame};
use crate::slide::{Slide, TextBlock};
use crate::text::TextLayout;

/// With more optional breaks than this, the breaks are chosen greedily (as
/// many lines as fit) instead of trying every combination.
const EXHAUSTIVE_LIMIT: usize = 12;

/// Lines `from..to` of `slide`, keeping its look and the optional breaks
/// inside the range. The second language takes the matching lines
/// ([`opal_model::resolve::matching_line`]).
#[must_use]
pub fn piece(slide: &Slide, from: usize, to: usize) -> Slide {
    let count = slide.primary.lines.len();
    let to = to.min(count);
    let from = from.min(to);
    let lines = |block: &TextBlock, a: usize, b: usize| TextBlock {
        lines: block.lines[a.min(block.lines.len())..b.min(block.lines.len())].to_vec(),
        language: block.language.clone(),
    };
    let secondary = slide.secondary.as_ref().and_then(|block| {
        let m = block.lines.len();
        let at = |i: usize| opal_model::resolve::matching_line(i, count, m);
        let part = lines(block, at(from), at(to));
        (!part.is_empty()).then_some(part)
    });
    Slide {
        primary: lines(&slide.primary, from, to),
        secondary,
        optional_breaks: slide
            .optional_breaks
            .iter()
            .filter(|&&b| b > from && b < to)
            .map(|b| b - from)
            .collect(),
        size_group: None,
        ..slide.clone()
    }
}

/// `slide` cut at `cuts` (line indices, in order).
#[must_use]
pub fn pieces(slide: &Slide, cuts: &[usize]) -> Vec<Slide> {
    bounds(cuts, slide.primary.lines.len())
        .windows(2)
        .map(|pair| piece(slide, pair[0], pair[1]))
        .collect()
}

/// `0`, the cuts, then `end`.
fn bounds(cuts: &[usize], end: usize) -> Vec<usize> {
    let mut bounds = Vec::with_capacity(cuts.len() + 2);
    bounds.push(0);
    bounds.extend_from_slice(cuts);
    bounds.push(end);
    bounds
}

/// The usable breaks of `slide`: inside its lines, sorted, without repeats.
fn breaks(slide: &Slide) -> Vec<usize> {
    let count = slide.primary.lines.len();
    let mut breaks: Vec<usize> = slide
        .optional_breaks
        .iter()
        .copied()
        .filter(|&b| b > 0 && b < count)
        .collect();
    breaks.sort_unstable();
    breaks.dedup();
    breaks
}

/// Every way of choosing `k` of `n` items, as index lists in order.
fn combinations(n: usize, k: usize) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let mut chosen: Vec<usize> = (0..k).collect();
    if k > n {
        return out;
    }
    loop {
        out.push(chosen.clone());
        // Advance the rightmost index that can move.
        let Some(i) = (0..k).rev().find(|&i| chosen[i] < n - k + i) else {
            return out;
        };
        chosen[i] += 1;
        for j in i + 1..k {
            chosen[j] = chosen[j - 1] + 1;
        }
    }
}

/// Where `count` lines split evenly into `parts` parts, the longer parts
/// first: 7 into 2 is 4 and 3.
fn even_cuts(count: usize, parts: usize) -> Vec<usize> {
    let parts = parts.clamp(1, count.max(1));
    let (each, extra) = (count / parts, count % parts);
    let mut cuts = Vec::with_capacity(parts - 1);
    let mut at = 0;
    for part in 0..parts - 1 {
        at += each + usize::from(part < extra);
        cuts.push(at);
    }
    cuts
}

/// One way to cut a run of lines: how many slides it makes, how uneven
/// they are (the sum of their squared line counts, smaller is more even),
/// and the cuts inside it.
#[derive(Clone, Debug)]
struct Plan {
    slides: usize,
    unevenness: usize,
    cuts: Vec<usize>,
}

impl Plan {
    fn better_than(&self, other: &Self) -> bool {
        (self.slides, self.unevenness) < (other.slides, other.unevenness)
    }
}

/// What a split is measured against: the box, the output sizes and the
/// size the words must keep.
struct Target<'a> {
    frame: &'a TextFrame,
    sizes: &'a [(u32, u32)],
    at_least: f32,
}

impl TextLayout {
    /// The smallest fitted size of `slide` across the target's sizes, if it
    /// fits on all of them under its fit mode (and is at least the target's
    /// size).
    fn fits_everywhere(&mut self, slide: &Slide, target: &Target<'_>) -> Option<f32> {
        let mut smallest = f32::INFINITY;
        for &(width, height) in target.sizes {
            let fit = self.fit(slide, target.frame, width, height);
            let fits = match slide.style.fit.mode {
                FitMode::Fixed => !fit.overflows,
                FitMode::Shrink | FitMode::Fill => !fit.overflows && !fit.below_min,
            };
            if !fits || fit.font_size < target.at_least {
                return None;
            }
            smallest = smallest.min(fit.font_size);
        }
        Some(smallest)
    }

    /// Whether lines `from..to` of `slide` fit the target.
    fn lines_fit(&mut self, slide: &Slide, from: usize, to: usize, target: &Target<'_>) -> bool {
        let part = piece(slide, from, to);
        self.fits_everywhere(&part, target).is_some()
    }

    /// Where to cut `slide` so its words flow onto as many slides as they
    /// need (see the module notes): line indices, in order; empty when it
    /// fits as it is or has a single line. `frame` is the box for words and
    /// `sizes` the outputs' sizes (pixels), all of which the parts must
    /// fit.
    pub fn flow_cuts(
        &mut self,
        slide: &Slide,
        frame: &TextFrame,
        sizes: &[(u32, u32)],
    ) -> Vec<usize> {
        let count = slide.primary.lines.len();
        let target = Target {
            frame,
            sizes,
            at_least: slide.style.font_size * 0.999,
        };
        if count < 2 || self.fits_everywhere(slide, &target).is_some() {
            return Vec::new();
        }
        let breaks = breaks(slide);
        if let Some(cuts) = self.cuts_at_breaks(slide, &breaks, &target) {
            return cuts;
        }
        self.cuts_between_lines(slide, &breaks, &target)
    }

    /// Splits `slide` where [`TextLayout::flow_cuts`] says. Returns the
    /// slide alone when it fits as it is.
    pub fn split_to_fit(
        &mut self,
        slide: &Slide,
        frame: &TextFrame,
        sizes: &[(u32, u32)],
    ) -> Vec<Slide> {
        let cuts = self.flow_cuts(slide, frame, sizes);
        pieces(slide, &cuts)
    }

    /// The fewest optional breaks that make every part fit, if any do:
    /// then the largest smallest text, then the most even parts.
    fn cuts_at_breaks(
        &mut self,
        slide: &Slide,
        breaks: &[usize],
        target: &Target<'_>,
    ) -> Option<Vec<usize>> {
        if breaks.is_empty() {
            return None;
        }
        if breaks.len() > EXHAUSTIVE_LIMIT {
            return self.breaks_greedily(slide, breaks, target);
        }
        let end = slide.primary.lines.len();
        for k in 1..=breaks.len() {
            let mut best: Option<(Vec<usize>, f32, usize)> = None;
            'choices: for choice in combinations(breaks.len(), k) {
                let cuts: Vec<usize> = choice.iter().map(|&i| breaks[i]).collect();
                let edges = bounds(&cuts, end);
                let mut smallest = f32::INFINITY;
                for pair in edges.windows(2) {
                    let part = piece(slide, pair[0], pair[1]);
                    let Some(size) = self.fits_everywhere(&part, target) else {
                        continue 'choices;
                    };
                    smallest = smallest.min(size);
                }
                let lengths = edges.windows(2).map(|pair| pair[1] - pair[0]);
                let spread = lengths.clone().max().unwrap_or(0) - lengths.min().unwrap_or(0);
                let better = best.as_ref().is_none_or(|(_, size, s)| {
                    smallest > size * 1.001 || (smallest > size * 0.999 && spread < *s)
                });
                if better {
                    best = Some((cuts, smallest, spread));
                }
            }
            if let Some((cuts, _, _)) = best {
                return Some(cuts);
            }
        }
        None
    }

    /// As many lines between breaks as fit, for slides with very many
    /// breaks; `None` when a part between two breaks does not fit alone.
    fn breaks_greedily(
        &mut self,
        slide: &Slide,
        breaks: &[usize],
        target: &Target<'_>,
    ) -> Option<Vec<usize>> {
        let end = slide.primary.lines.len();
        let mut stops: Vec<usize> = breaks.to_vec();
        stops.push(end);
        let mut cuts = Vec::new();
        let mut from = 0;
        while from < end {
            let mut reached = None;
            for &to in stops.iter().filter(|&&to| to > from) {
                if self.lines_fit(slide, from, to, target) {
                    reached = Some(to);
                } else {
                    break;
                }
            }
            let to = reached?;
            if to < end {
                cuts.push(to);
            }
            from = to;
        }
        Some(cuts)
    }

    /// Cuts for a slide that the optional breaks alone can't make fit: the
    /// parts between breaks put together where they fit, and each part
    /// that doesn't fit alone cut evenly between its lines. Fewest slides
    /// first, then the most even.
    fn cuts_between_lines(
        &mut self,
        slide: &Slide,
        breaks: &[usize],
        target: &Target<'_>,
    ) -> Vec<usize> {
        let end = slide.primary.lines.len();
        let edges = bounds(breaks, end);
        let parts = edges.len() - 1;
        // best[i]: the best plan for the lines before part i.
        let mut best: Vec<Option<Plan>> = vec![None; parts + 1];
        best[0] = Some(Plan {
            slides: 0,
            unevenness: 0,
            cuts: Vec::new(),
        });
        for i in 1..=parts {
            let mut chosen: Option<Plan> = None;
            // Parts j..i together, longest last: once they don't fit
            // together, more of them won't either.
            for j in (0..i).rev() {
                let (from, to) = (edges[j], edges[i]);
                let together = if i - j == 1 {
                    if self.lines_fit(slide, from, to, target) {
                        Some((1, (to - from).pow(2), Vec::new()))
                    } else {
                        let cuts = self.even_split(slide, from, to, target);
                        let lengths = bounds(&cuts, to - from);
                        let unevenness = lengths.windows(2).map(|p| (p[1] - p[0]).pow(2)).sum();
                        Some((
                            cuts.len() + 1,
                            unevenness,
                            cuts.iter().map(|c| c + from).collect(),
                        ))
                    }
                } else if self.lines_fit(slide, from, to, target) {
                    Some((1, (to - from).pow(2), Vec::new()))
                } else {
                    None
                };
                let Some((slides, unevenness, inner)) = together else {
                    break;
                };
                let Some(before) = &best[j] else { continue };
                let mut cuts = before.cuts.clone();
                if j > 0 {
                    cuts.push(from);
                }
                cuts.extend(inner);
                let plan = Plan {
                    slides: before.slides + slides,
                    unevenness: before.unevenness + unevenness,
                    cuts,
                };
                if chosen.as_ref().is_none_or(|c| plan.better_than(c)) {
                    chosen = Some(plan);
                }
            }
            best[i] = chosen;
        }
        best[parts].take().map_or_else(Vec::new, |plan| plan.cuts)
    }

    /// Cuts lines `from..to` (which don't fit together) between lines,
    /// evenly, into as few parts as fit; cuts relative to `from`. A line too
    /// long to fit on its own gets a slide of its own and shrinks; the
    /// lines around it are cut evenly as usual.
    fn even_split(
        &mut self,
        slide: &Slide,
        from: usize,
        to: usize,
        target: &Target<'_>,
    ) -> Vec<usize> {
        let count = to - from;
        'parts: for parts in 2..=count {
            let cuts = even_cuts(count, parts);
            for pair in bounds(&cuts, count).windows(2) {
                if !self.lines_fit(slide, from + pair[0], from + pair[1], target) {
                    continue 'parts;
                }
            }
            return cuts;
        }
        // Even a line a slide doesn't fit: some line is too long on its
        // own. It goes alone, and the runs of lines between such lines are
        // cut evenly.
        let alone: Vec<usize> = (from..to)
            .filter(|&line| !self.lines_fit(slide, line, line + 1, target))
            .collect();
        let mut cuts = Vec::new();
        let mut start = from;
        for stop in alone.iter().flat_map(|&line| [line, line + 1]).chain([to]) {
            if stop > start {
                let run = if self.lines_fit(slide, start, stop, target) {
                    Vec::new()
                } else {
                    let mut inner = Vec::new();
                    for parts in 2..=stop - start {
                        let tried = even_cuts(stop - start, parts);
                        let fits = bounds(&tried, stop - start).windows(2).all(|pair| {
                            self.lines_fit(slide, start + pair[0], start + pair[1], target)
                        });
                        inner = tried;
                        if fits {
                            break;
                        }
                    }
                    inner
                };
                if start > from {
                    cuts.push(start - from);
                }
                cuts.extend(run.iter().map(|c| c + start - from));
                start = stop;
            }
        }
        cuts
    }

    /// Splits each of an item's slides where needed (as
    /// [`TextLayout::split_to_fit`]) and returns the parts of each. With
    /// `same_size`, the parts count as slides of the item and all share one
    /// text size (a [`SizeGroup`]).
    pub fn split_item(
        &mut self,
        slides: &[Slide],
        frame: &TextFrame,
        sizes: &[(u32, u32)],
        same_size: bool,
    ) -> Vec<Vec<Slide>> {
        let mut parts: Vec<Vec<Slide>> = slides
            .iter()
            .map(|slide| self.split_to_fit(slide, frame, sizes))
            .collect();
        if same_size {
            let mut flat: Vec<Slide> = parts.iter().flatten().cloned().collect();
            SizeGroup::share(&mut flat);
            let mut flat = flat.into_iter();
            for group in &mut parts {
                for slide in group.iter_mut() {
                    if let Some(shared) = flat.next() {
                        *slide = shared;
                    }
                }
            }
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_are_complete() {
        assert_eq!(combinations(3, 2), [vec![0, 1], vec![0, 2], vec![1, 2]]);
        assert_eq!(combinations(4, 1).len(), 4);
        assert_eq!(combinations(5, 5), [vec![0, 1, 2, 3, 4]]);
        assert_eq!(combinations(2, 3), Vec::<Vec<usize>>::new());
    }

    #[test]
    fn even_cuts_spread_the_lines() {
        assert_eq!(even_cuts(6, 2), [3]);
        assert_eq!(even_cuts(7, 2), [4]);
        assert_eq!(even_cuts(7, 3), [3, 5]);
        assert_eq!(even_cuts(4, 4), [1, 2, 3]);
        assert_eq!(even_cuts(3, 1), Vec::<usize>::new());
    }

    #[test]
    fn pieces_keep_their_lines_and_breaks() {
        let mut slide = Slide::from_text("a\nb\nc\nd\ne\nf");
        slide.optional_breaks = vec![2, 4];
        slide.secondary = Some(TextBlock::plain("A\nB\nC"));
        let part = piece(&slide, 2, 6);
        assert_eq!(part.primary.text(), "c\nd\ne\nf");
        assert_eq!(part.optional_breaks, [2]);
        // Three lines of the second language for six of the first: the
        // matching half.
        assert_eq!(part.secondary.unwrap().text(), "B\nC");
        let all = pieces(&slide, &[2, 4]);
        assert_eq!(
            all.iter().map(|p| p.primary.text()).collect::<Vec<_>>(),
            ["a\nb", "c\nd", "e\nf"]
        );
    }
}
