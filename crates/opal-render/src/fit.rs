//! Fitting text to its box: the font size search, balanced line breaks,
//! and one size shared by every slide of an item.
//!
//! Text is shaped once, at its style's size, and every size the search
//! tries only re-breaks the lines at a proportionally wider or narrower
//! width (see [`crate::text`]): with unrounded metrics, text at scale `s`
//! in a box `w` wide breaks exactly as text at scale 1 in a box `w / s`
//! wide. So the search costs line breaking, not shaping, and the result
//! is the same at every resolution.
//!
//! Sizes here are fractions of the canvas height, like every size in a
//! theme.

use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};

use parley::{BreakReason, Brush, Layout, YieldData};

use crate::slide::Slide;

/// How text is sized to its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FitMode {
    /// Always the style's size, even if the text overflows the box.
    Fixed,
    /// The style's size, or smaller if that is needed to fit (never below
    /// the minimum).
    #[default]
    Shrink,
    /// As large as fits the box, up to the maximum size (never below the
    /// minimum).
    Fill,
}

/// How a text box fits its text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitSpec {
    /// How the size is chosen.
    pub mode: FitMode,
    /// The smallest size, as a fraction of the canvas height. Text that
    /// would need to be smaller overflows instead, and the outcome says so.
    pub min_size: f32,
    /// The largest size [`FitMode::Fill`] grows to, as a fraction of the
    /// canvas height.
    pub max_size: f32,
    /// Even out the lengths of the lines in each paragraph, so a paragraph
    /// that wraps does not leave a word alone on its last line. Line breaks
    /// the author typed are kept, the number of lines never changes, and
    /// text never overflows because of it.
    pub balance: bool,
}

impl Default for FitSpec {
    /// Shrinks to fit, down to 2 % of the canvas height, with balanced
    /// lines.
    fn default() -> Self {
        Self {
            mode: FitMode::Shrink,
            min_size: 0.02,
            max_size: 0.2,
            balance: true,
        }
    }
}

impl Eq for FitSpec {}

impl Hash for FitSpec {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.mode.hash(state);
        self.min_size.to_bits().hash(state);
        self.max_size.to_bits().hash(state);
        self.balance.hash(state);
    }
}

/// Where a text box is on the canvas, as fractions of the canvas width and
/// height (so the same frame suits every resolution of one aspect ratio).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextFrame {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
    /// Where text shorter than the box sits.
    pub vertical: VerticalAlign,
}

impl TextFrame {
    /// A box of the given size centred on the canvas.
    #[must_use]
    pub fn centred(width: f32, height: f32) -> Self {
        Self {
            x: (1.0 - width) / 2.0,
            y: (1.0 - height) / 2.0,
            width,
            height,
            vertical: VerticalAlign::Middle,
        }
    }

    pub(crate) fn key(&self) -> [u32; 5] {
        [
            self.x.to_bits(),
            self.y.to_bits(),
            self.width.to_bits(),
            self.height.to_bits(),
            self.vertical as u32,
        ]
    }
}

/// Where text shorter than its box sits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VerticalAlign {
    /// At the top.
    Top,
    /// In the middle.
    #[default]
    Middle,
    /// At the bottom.
    Bottom,
}

/// The size a box's text was given, and whether it fitted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitOutcome {
    /// The main font size used, as a fraction of the canvas height.
    pub font_size: f32,
    /// The largest size at which the text fits the box (capped at the
    /// mode's ceiling), as a fraction of the canvas height. Smaller than
    /// [`FitOutcome::font_size`] only when the text overflows.
    pub fits_at: f32,
    /// True if fitting needed a size below the minimum, so the text is
    /// drawn at the minimum and overflows its box. The theme editor warns
    /// about this; it depends on the aspect ratio, never the resolution.
    pub below_min: bool,
    /// True if the text is taller or wider than its box.
    pub overflows: bool,
}

/// How a block of text broke into lines.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Breaks {
    /// Lines, counting the author's line breaks.
    pub(crate) lines: usize,
    /// True if a word had to be broken because it was wider than the box.
    pub(crate) emergency: bool,
}

/// One paragraph's lines, as [`break_paragraph`] found them.
struct Paragraph {
    lines: usize,
    emergency: bool,
    /// The widest line, without trailing spaces.
    widest: f32,
    /// The lines' total advance.
    total: f32,
}

/// Breaks the next paragraph (up to an author's line break or the end)
/// with lines at most `width` wide, aligned as if `align_width` wide.
fn break_paragraph<B: Brush>(
    breaker: &mut parley::BreakLines<'_, B>,
    width: f32,
    align_width: f32,
) -> Paragraph {
    let mut paragraph = Paragraph {
        lines: 0,
        emergency: false,
        widest: 0.0,
        total: 0.0,
    };
    loop {
        breaker.state_mut().set_line_max_advance(width);
        match breaker.break_next() {
            None => break,
            Some(YieldData::LineBreak(line)) => {
                let advance = line.metrics.advance - line.metrics.hanging_advance;
                paragraph.lines += 1;
                paragraph.widest = paragraph.widest.max(advance);
                paragraph.total += advance;
                paragraph.emergency |= line.reason == BreakReason::Emergency;
                // Align every line within the box, not within its own
                // (narrower, balanced) breaking width.
                breaker.set_prior_line_width(align_width);
                if matches!(line.reason, BreakReason::Explicit | BreakReason::None) {
                    break;
                }
            }
            Some(YieldData::InlineBoxBreak(_) | YieldData::MaxHeightExceeded(_)) => {
                // Slides have no inline boxes or height limits; move on.
                let x = breaker.state().line_x();
                breaker.state_mut().append_inline_box_to_line(x, 0.0, 0.0);
            }
        }
    }
    paragraph
}

/// Breaks `layout` into lines at most `width` wide. With `balance`, each
/// paragraph that wraps gets the narrowest width that keeps its number of
/// lines, which evens the lines out (the last line no longer holds a lone
/// word). Lines are aligned within `width` either way.
pub(crate) fn break_lines<B: Brush>(layout: &mut Layout<B>, width: f32, balance: bool) -> Breaks {
    // A box with no room (or a width that isn't a number) still lays out:
    // a word to a line, as narrow as a pixel.
    let width = if width.is_nan() { 1.0 } else { width.max(1.0) };
    let mut breaks = Breaks::default();
    let mut breaker = layout.break_lines();
    breaker.state_mut().set_layout_max_advance(width);
    while !breaker.is_done() {
        let start = breaker.state().clone();
        let greedy = break_paragraph(&mut breaker, width, width);
        let mut chosen = (greedy.lines, greedy.emergency);
        if balance && greedy.lines >= 2 && !greedy.emergency {
            // The narrowest width with as many lines lies between the
            // average line and the widest greedy line.
            // A line can run past the box (a word wider than it), but no
            // trial may be wider than the box.
            let mut hi = greedy.widest.min(width);
            let mut lo = (greedy.total / greedy.lines as f32).min(hi);
            for _ in 0..12 {
                if hi - lo < hi * 0.002 {
                    break;
                }
                let mid = f32::midpoint(lo, hi);
                breaker.revert_to(start.clone());
                let trial = break_paragraph(&mut breaker, mid, width);
                if trial.lines <= greedy.lines && !trial.emergency {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            breaker.revert_to(start);
            let balanced = break_paragraph(&mut breaker, hi, width);
            chosen = (balanced.lines, balanced.emergency);
        }
        breaks.lines += chosen.0;
        breaks.emergency |= chosen.1;
        if greedy.lines == 0 {
            break;
        }
    }
    breaker.finish();
    breaks
}

/// The largest scale in `lo..=hi` at which `fits` holds, assuming fitting
/// only gets easier as the scale shrinks. `None` if even `lo` does not
/// fit. Stops within 0.2 % of the answer (about 14 tries at most).
pub(crate) fn largest_fitting(lo: f32, hi: f32, mut fits: impl FnMut(f32) -> bool) -> Option<f32> {
    let hi = hi.max(lo);
    if fits(hi) {
        return Some(hi);
    }
    if !fits(lo) {
        return None;
    }
    let (mut good, mut bad) = (lo, hi);
    for _ in 0..16 {
        if bad - good <= bad * 0.002 {
            break;
        }
        let mid = f32::midpoint(good, bad);
        if fits(mid) {
            good = mid;
        } else {
            bad = mid;
        }
    }
    Some(good)
}

/// Slides that share one text size, so the size does not jump from slide to
/// slide within an item: each output uses the largest size at which every
/// one of them fits its box.
///
/// Make one with [`SizeGroup::share`]. The size is worked out once per
/// aspect ratio and frame, the first time a slide of the group is laid out
/// at it, then remembered.
pub struct SizeGroup {
    slides: Vec<Slide>,
    key: u64,
    sizes: Mutex<Vec<(u32, [u32; 5], f32)>>,
}

impl SizeGroup {
    /// Puts `slides` in one group: each gets the group, so they are all
    /// drawn at the same size.
    pub fn share(slides: &mut [Slide]) {
        let members: Vec<Slide> = slides
            .iter()
            .map(|slide| Slide {
                size_group: None,
                ..slide.clone()
            })
            .collect();
        let key = {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            members.hash(&mut hasher);
            hasher.finish()
        };
        let group = Arc::new(Self {
            slides: members,
            key,
            sizes: Mutex::new(Vec::new()),
        });
        for slide in slides {
            slide.size_group = Some(group.clone());
        }
    }

    /// The slides in the group.
    #[must_use]
    pub fn slides(&self) -> &[Slide] {
        &self.slides
    }

    pub(crate) fn remembered(&self, aspect: f32, frame: &TextFrame) -> Option<f32> {
        let key = (aspect.to_bits(), frame.key());
        self.sizes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(a, f, _)| (*a, *f) == key)
            .map(|(_, _, size)| *size)
    }

    pub(crate) fn remember(&self, aspect: f32, frame: &TextFrame, size: f32) {
        let mut sizes = self.sizes.lock().unwrap_or_else(PoisonError::into_inner);
        if sizes.len() >= 16 {
            sizes.remove(0);
        }
        sizes.push((aspect.to_bits(), frame.key(), size));
    }
}

impl std::fmt::Debug for SizeGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SizeGroup")
            .field("slides", &self.slides.len())
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl PartialEq for SizeGroup {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.slides == other.slides
    }
}

impl Eq for SizeGroup {}

impl Hash for SizeGroup {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

#[cfg(test)]
mod tests {
    use super::largest_fitting;

    #[test]
    fn search_finds_the_edge() {
        let edge = 0.6137;
        let found = largest_fitting(0.1, 1.0, |s| s <= edge).unwrap();
        assert!(found <= edge && found > edge * 0.997, "{found}");
        assert_eq!(largest_fitting(0.1, 1.0, |_| true), Some(1.0));
        assert_eq!(largest_fitting(0.1, 1.0, |_| false), None);
    }

    #[test]
    fn search_is_bounded() {
        let mut tries = 0;
        let _ = largest_fitting(0.001, 10.0, |s| {
            tries += 1;
            s < 3.3
        });
        assert!(tries <= 18, "{tries}");
    }
}
