//! A slide coming in by Morph: each shape it shares with the slide before
//! moves and changes size from where that slide had it, what is new fades
//! in, and what is gone fades out.

use std::sync::Arc;

use opal_pptx::{Drawing, Fill as SlideFill, Frame, MorphBy, PartState, Seen, Shape, ShapeKind};
use vello::kurbo::{Affine, Point, Rect, Shape as _, Vec2};
use vello::peniko::{Fill, Mix};

use super::{Laid, Page, Painter, Piece, draw_layout, in_points, pieces, placed, tinted};

/// Where a slide is in coming in by Morph.
#[derive(Clone)]
pub(crate) struct Morph {
    /// The slide before it.
    pub(crate) from: Arc<Drawing>,
    /// How many thousandths of a second in it is.
    pub(crate) at: u32,
    /// How many thousandths of a second it takes.
    pub(crate) length: u32,
}

/// The words in `shape`, when it has any.
fn words(shape: &Shape) -> Option<String> {
    let ShapeKind::Geometry {
        text: Some(text), ..
    } = &shape.kind
    else {
        return None;
    };
    let words: Vec<String> = text
        .paragraphs
        .iter()
        .map(|paragraph| paragraph.runs.iter().map(|run| run.text.as_str()).collect())
        .collect();
    let words = words.join("\n");
    (!words.trim().is_empty()).then_some(words)
}

/// Whether `new` is `old` again under another name: the same picture, the
/// same words, or with no words the same drawn shape, of the same size
/// and look.
fn same_thing(old: &Shape, new: &Shape) -> bool {
    match (&old.kind, &new.kind) {
        (ShapeKind::Picture { part: old, .. }, ShapeKind::Picture { part: new, .. }) => old == new,
        (
            ShapeKind::Geometry {
                outlines: old_outlines,
                fill: old_fill,
                line: old_line,
                ..
            },
            ShapeKind::Geometry {
                outlines,
                fill,
                line,
                ..
            },
        ) => match (words(old), words(new)) {
            (Some(old), Some(new)) => old == new,
            (None, None) => {
                !outlines.is_empty()
                    && old_outlines == outlines
                    && old_fill == fill
                    && old_line == line
            }
            _ => false,
        },
        _ => false,
    }
}

/// For each of the shapes `after`, which of the shapes `before` it comes
/// from: the first not yet taken with its name and of its kind; then, for
/// one still with none, the nearest not yet taken that is the same thing
/// (see [`same_thing`]), as a file whose shapes have a new name on every
/// slide needs. A master's or a layout's shape comes from none.
pub(crate) fn pairs(before: &[Shape], after: &[Shape]) -> Vec<Option<usize>> {
    let mut taken = vec![false; before.len()];
    let alike = |old: &Shape, new: &Shape| match (&old.kind, &new.kind) {
        (ShapeKind::Picture { part: old, .. }, ShapeKind::Picture { part: new, .. }) => old == new,
        (ShapeKind::Geometry { .. }, ShapeKind::Geometry { .. })
        | (ShapeKind::Chart(_), ShapeKind::Chart(_)) => true,
        _ => false,
    };
    let mut pairs: Vec<Option<usize>> = after
        .iter()
        .map(|new| {
            if new.name.is_empty() || new.ids.is_empty() {
                return None;
            }
            let found = before.iter().enumerate().position(|(at, old)| {
                !taken[at] && !old.ids.is_empty() && old.name == new.name && alike(old, new)
            })?;
            taken[found] = true;
            Some(found)
        })
        .collect();
    let centre = |shape: &Shape| {
        let frame = shape.frame;
        (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0)
    };
    for (new, pair) in after.iter().zip(&mut pairs) {
        if pair.is_some() || new.ids.is_empty() {
            continue;
        }
        let (x, y) = centre(new);
        let nearest = before
            .iter()
            .enumerate()
            .filter(|(at, old)| !taken[*at] && !old.ids.is_empty() && same_thing(old, new))
            .map(|(at, old)| {
                let (old_x, old_y) = centre(old);
                (at, (old_x - x).hypot(old_y - y))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((found, _)) = nearest {
            taken[found] = true;
            *pair = Some(found);
        }
    }
    pairs
}

/// The box `played` of the way (from 0 to 1) from `was` to `now`.
fn between(was: Frame, now: Frame, played: f64) -> Frame {
    let part = |was: f64, now: f64| was + (now - was) * played;
    Frame {
        x: part(was.x, now.x),
        y: part(was.y, now.y),
        width: part(was.width, now.width),
        height: part(was.height, now.height),
        rotation: part(was.rotation, now.rotation),
        ..now
    }
}

/// The colour `played` of the way from `was` to `now`.
fn mixed(was: opal_pptx::Rgba, now: opal_pptx::Rgba, played: f64) -> opal_pptx::Rgba {
    let mut mixed = now;
    for (mixed, was) in mixed.iter_mut().zip(was) {
        let between = f64::from(was) + (f64::from(*mixed) - f64::from(was)) * played;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            *mixed = between.round().clamp(0.0, 255.0) as u8;
        }
    }
    mixed
}

/// The blend of colours `played` of the way from the fill `was` to the
/// fill `now`, when at least one is a blend and they can be matched: two
/// blends of as many colours that run the same way, or a blend and one
/// plain colour.
fn fill_between(was: &SlideFill, now: &SlideFill, played: f64) -> Option<SlideFill> {
    let part = |was: f64, now: f64| was + (now - was) * played;
    match (was, now) {
        (
            SlideFill::Gradient {
                stops: old,
                angle: old_angle,
                radial: old_radial,
            },
            SlideFill::Gradient {
                stops,
                angle,
                radial,
            },
        ) if old.len() == stops.len() && old_radial == radial && was != now => {
            Some(SlideFill::Gradient {
                stops: old
                    .iter()
                    .zip(stops)
                    .map(|(old, new)| (part(old.0, new.0), mixed(old.1, new.1, played)))
                    .collect(),
                angle: part(*old_angle, *angle),
                radial: *radial,
            })
        }
        // One plain colour is a blend of that colour all the way along.
        (
            SlideFill::Solid(plain),
            SlideFill::Gradient {
                stops,
                angle,
                radial,
            },
        ) => Some(SlideFill::Gradient {
            stops: stops
                .iter()
                .map(|(place, colour)| (*place, mixed(*plain, *colour, played)))
                .collect(),
            angle: *angle,
            radial: *radial,
        }),
        (
            SlideFill::Gradient {
                stops,
                angle,
                radial,
            },
            SlideFill::Solid(plain),
        ) => Some(SlideFill::Gradient {
            stops: stops
                .iter()
                .map(|(place, colour)| (*place, mixed(*colour, *plain, played)))
                .collect(),
            angle: *angle,
            radial: *radial,
        }),
        _ => None,
    }
}

/// Gives the words of `text` the sizes `played` of the way from those
/// `old` has, when the two have as many paragraphs and runs.
fn sizes_between(old: &opal_pptx::TextBody, text: &mut opal_pptx::TextBody, played: f64) {
    let alike = old.paragraphs.len() == text.paragraphs.len()
        && old
            .paragraphs
            .iter()
            .zip(&text.paragraphs)
            .all(|(old, new)| old.runs.len() == new.runs.len());
    if !alike {
        return;
    }
    let runs = text
        .paragraphs
        .iter_mut()
        .flat_map(|paragraph| &mut paragraph.runs);
    let before = old.paragraphs.iter().flat_map(|paragraph| &paragraph.runs);
    for (run, was) in runs.zip(before) {
        run.size = was.size + (run.size - was.size) * played;
        run.letter_spacing =
            was.letter_spacing + (run.letter_spacing - was.letter_spacing) * played;
    }
}

/// The shape `new` on its way from how `old` looks: its fill, its line
/// and its words, each on the way from one plain colour to another, a
/// blend of colours on the way from another, and its words on the way
/// from the sizes they had. `None` when nothing of the kind changes.
fn blended(old: &Shape, new: &Shape, played: f64) -> Option<Shape> {
    let (
        ShapeKind::Geometry {
            fill: old_fill,
            line: old_line,
            text: old_text,
            ..
        },
        ShapeKind::Geometry {
            fill: new_fill,
            line: new_line,
            text: new_text,
            ..
        },
    ) = (&old.kind, &new.kind)
    else {
        return None;
    };
    // The one colour all of a shape's words have, if they do.
    let words = |text: &Option<opal_pptx::TextBody>| {
        let mut colours = text
            .iter()
            .flat_map(|text| &text.paragraphs)
            .flat_map(|paragraph| &paragraph.runs)
            .map(|run| run.colour);
        let first = colours.next()?;
        colours.all(|colour| colour == first).then_some(first)
    };
    let mut from = new.clone();
    let ShapeKind::Geometry {
        fill, line, text, ..
    } = &mut from.kind
    else {
        return None;
    };
    let mut changed = opal_pptx::Changed::default();
    if let (Some(SlideFill::Solid(was)), Some(SlideFill::Solid(now))) = (old_fill, new_fill)
        && was != now
    {
        *fill = Some(SlideFill::Solid(*was));
        changed.fill = Some((*now, played));
    }
    if let (Some(was), Some(now), Some(line)) = (old_line, new_line, line.as_mut()) {
        line.width = was.width + (now.width - was.width) * played;
        if was.colour != now.colour {
            line.colour = was.colour;
            changed.line = Some((now.colour, played));
        }
    }
    if let (Some(was), Some(now), Some(text)) = (words(old_text), words(new_text), text.as_mut())
        && was != now
    {
        for run in text
            .paragraphs
            .iter_mut()
            .flat_map(|paragraph| &mut paragraph.runs)
        {
            run.colour = was;
        }
        changed.text = Some((now, played));
    }
    let mut shape = tinted(&from, &changed).unwrap_or(from);
    if let ShapeKind::Geometry { fill, text, .. } = &mut shape.kind {
        if let (Some(was), Some(now)) = (old_fill, new_fill)
            && let Some(between) = fill_between(was, now, played)
        {
            *fill = Some(between);
        }
        if let (Some(old), Some(text)) = (old_text, text.as_mut()) {
            sizes_between(old, text, played);
        }
    }
    (shape != *new).then_some(shape)
}

/// Which of `shape` is seen as its slide comes up, before any of its
/// animations has played.
fn at_first(slide: &Page, shape: &Shape) -> Seen {
    let paragraphs = match &shape.kind {
        ShapeKind::Geometry {
            text: Some(text), ..
        } => text.paragraphs.len(),
        _ => 0,
    };
    let timeline = &slide.drawing.timeline;
    if timeline.is_empty() || shape.ids.is_empty() {
        return Seen {
            body: true,
            paragraphs: vec![true; paragraphs],
        };
    }
    let moving = timeline.at(Some(0), 0.0, &shape.ids, paragraphs);
    // What is only starting to come in is yet to be seen.
    let there =
        |part: &PartState| part.seen && part.coming.as_ref().is_none_or(|(_, shown)| *shown > 0.0);
    Seen {
        body: there(&moving.body),
        paragraphs: moving.paragraphs.iter().map(there).collect(),
    }
}

/// Draws `slide` part-way in: `onto` places the slide on the output, whose
/// pixels are `scale` to a point, and `page` is the slide's box.
pub(crate) fn draw(
    painter: &mut Painter<'_>,
    slide: &Page,
    morph: &Morph,
    onto: Affine,
    scale: f64,
    page: Rect,
) {
    let played = (f64::from(morph.at) / f64::from(morph.length.max(1))).clamp(0.0, 1.0);
    // Slow away, and slow into place.
    let played = played * played * (3.0 - 2.0 * played);
    let within = onto.transform_rect_bbox(page);
    #[allow(clippy::cast_possible_truncation)]
    let faded = |painter: &mut Painter<'_>, solid: f64, draw: &mut dyn FnMut(&mut Painter<'_>)| {
        painter.scene.push_layer(
            Fill::NonZero,
            Mix::Normal,
            solid as f32,
            Affine::IDENTITY,
            &within,
        );
        draw(painter);
        painter.scene.pop_layer();
    };
    let white = SlideFill::Solid([255, 255, 255, 255]);
    let behind = |drawing: &Drawing| drawing.background.clone().unwrap_or_else(|| white.clone());
    painter.fill(&behind(&morph.from), onto, &page.to_path(0.1), page);
    if slide.drawing.background != morph.from.background {
        faded(painter, played, &mut |painter| {
            painter.fill(&behind(&slide.drawing), onto, &page.to_path(0.1), page);
        });
    }
    let before = &morph.from.shapes;
    let pairs = pairs(before, &slide.drawing.shapes);
    // What the slide before had alone fades out, beneath the rest.
    for (at, old) in before.iter().enumerate() {
        if !old.ids.is_empty() && !pairs.contains(&Some(at)) {
            faded(painter, 1.0 - played, &mut |painter| {
                painter.shape(old, in_points(old.frame), onto, scale);
            });
        }
    }
    for (shape, pair) in slide.drawing.shapes.iter().zip(&pairs) {
        let seen = at_first(slide, shape);
        if !seen.body && !seen.paragraphs.contains(&true) {
            continue;
        }
        let frame = in_points(shape.frame);
        let between_colours = pair.and_then(|old| blended(&before[old], shape, played));
        let shape = between_colours.as_ref().unwrap_or(shape);
        let Some(old) = pair.map(|old| in_points(before[old].frame)) else {
            painter.seen = Some(seen).filter(|seen| !seen.all());
            if shape.ids.is_empty() {
                painter.shape(shape, frame, onto, scale);
            } else {
                // New with this slide: it fades in.
                faded(painter, played, &mut |painter| {
                    painter.shape(shape, frame, onto, scale);
                });
            }
            painter.seen = None;
            continue;
        };
        let now = between(old, frame, played);
        if frame.width <= 0.0 || frame.height <= 0.0 {
            continue;
        }
        // Its body stretches from the old box to the new; its words keep
        // their size and go with the middle of it.
        let home = placed(frame, true).inverse();
        let stretched = placed(now, true)
            * Affine::scale_non_uniform(now.width / frame.width, now.height / frame.height)
            * home;
        let carried = Frame {
            x: now.x + (now.width - frame.width) / 2.0,
            y: now.y + (now.height - frame.height) / 2.0,
            width: frame.width,
            height: frame.height,
            ..now
        };
        let nothing = vec![false; seen.paragraphs.len()];
        painter.seen = Some(Seen {
            body: seen.body,
            paragraphs: nothing,
        });
        painter.shape(shape, frame, onto * stretched, scale);
        let apart = pair
            .filter(|_| slide.drawing.morph_by != MorphBy::Shape)
            .and_then(|old| {
                let letters = slide.drawing.morph_by == MorphBy::Letter;
                Words::of(painter, &before[old], shape, letters)
            });
        if let Some(words) = apart {
            words.draw(painter, &seen.paragraphs, onto, played, within);
        } else if seen.paragraphs.contains(&true) {
            painter.seen = Some(Seen {
                body: false,
                paragraphs: seen.paragraphs,
            });
            painter.shape(shape, frame, onto * placed(carried, true) * home, scale);
        }
        painter.seen = None;
    }
}

/// The most words or letters two shapes may have between them for each
/// to move on its own: past this, their words go as one.
const MOST_PIECES: usize = 600;

/// One shape's words laid out on its slide, piece by piece.
struct Side {
    laid: Laid,
    /// Where the shape's box is on the slide.
    home: Affine,
    /// Each piece with the paragraph it is in.
    pieces: Vec<(usize, Piece)>,
}

impl Side {
    fn of(painter: &mut Painter<'_>, shape: &Shape, letters: bool) -> Option<Self> {
        let ShapeKind::Geometry {
            text: Some(text), ..
        } = &shape.kind
        else {
            return None;
        };
        if text.warp.is_some() {
            return None;
        }
        let frame = in_points(shape.frame);
        let laid = painter.laid(text, frame);
        let pieces = laid
            .placed
            .iter()
            .enumerate()
            .flat_map(|(index, paragraph)| {
                pieces(&paragraph.layout, &paragraph.said, letters)
                    .into_iter()
                    .map(move |piece| (index, piece))
            })
            .collect();
        Some(Self {
            laid,
            home: placed(frame, false),
            pieces,
        })
    }

    /// Where piece `index` starts on the slide, at the top of its line.
    fn corner(&self, index: usize) -> Point {
        let (paragraph, piece) = &self.pieces[index];
        self.home
            * self.laid.place(*paragraph)
            * Point::new(f64::from(piece.from), f64::from(piece.top))
    }

    /// Draws piece `index`, its corner at `corner` on the slide and
    /// `grown` times its size.
    fn draw(
        &self,
        painter: &mut Painter<'_>,
        index: usize,
        onto: Affine,
        corner: Point,
        grown: f64,
    ) {
        let (paragraph, piece) = &self.pieces[index];
        let place = self.home * self.laid.place(*paragraph);
        let [a, b, c, d, _, _] = place.as_coeffs();
        let own = Vec2::new(f64::from(piece.from), f64::from(piece.top));
        let at = onto
            * Affine::translate(corner.to_vec2())
            * Affine::new([a, b, c, d, 0.0, 0.0])
            * Affine::scale(grown)
            * Affine::translate(-own);
        let paragraph = &self.laid.placed[*paragraph];
        draw_layout(
            painter.scene,
            &paragraph.layout,
            at,
            &paragraph.colours,
            Some(piece),
        );
    }
}

/// The words of a shape both slides have, when they are to move piece by
/// piece: those the two slides share, in order, and those only one has.
struct Words {
    old: Side,
    new: Side,
    /// For each piece of the new slide's, the old slide's it comes from.
    from: Vec<Option<usize>>,
}

impl Words {
    /// `None` when the words are the same on both slides, when either has
    /// none or has them bent into a shape, or when there are too many.
    fn of(painter: &mut Painter<'_>, old: &Shape, new: &Shape, letters: bool) -> Option<Self> {
        if words(old)? == words(new)? {
            return None;
        }
        let (old, new) = (
            Side::of(painter, old, letters)?,
            Side::of(painter, new, letters)?,
        );
        if old.pieces.len() + new.pieces.len() > MOST_PIECES {
            return None;
        }
        let from = matched(
            &old.pieces
                .iter()
                .map(|(_, piece)| piece.text.as_str())
                .collect::<Vec<_>>(),
            &new.pieces
                .iter()
                .map(|(_, piece)| piece.text.as_str())
                .collect::<Vec<_>>(),
        );
        Some(Self { old, new, from })
    }

    /// Draws them `played` of the way in: a piece both slides have goes
    /// from its old place and size to its new, what only the old slide
    /// had fades out and what is new fades in. `seen` says which of the
    /// new slide's paragraphs are seen at all.
    fn draw(
        &self,
        painter: &mut Painter<'_>,
        seen: &[bool],
        onto: Affine,
        played: f64,
        within: Rect,
    ) {
        #[allow(clippy::cast_possible_truncation)]
        let faded =
            |painter: &mut Painter<'_>, solid: f64, draw: &mut dyn FnMut(&mut Painter<'_>)| {
                painter.scene.push_layer(
                    Fill::NonZero,
                    Mix::Normal,
                    solid as f32,
                    Affine::IDENTITY,
                    &within,
                );
                draw(painter);
                painter.scene.pop_layer();
            };
        let shown = |index: usize| seen.get(self.new.pieces[index].0) != Some(&false);
        faded(painter, 1.0 - played, &mut |painter| {
            for index in 0..self.old.pieces.len() {
                if !self.from.contains(&Some(index)) {
                    self.old
                        .draw(painter, index, onto, self.old.corner(index), 1.0);
                }
            }
        });
        faded(painter, played, &mut |painter| {
            for (index, from) in self.from.iter().enumerate() {
                if from.is_none() && shown(index) {
                    self.new
                        .draw(painter, index, onto, self.new.corner(index), 1.0);
                }
            }
            for index in 0..self.new.laid.placed.len() {
                if seen.get(index) != Some(&false) {
                    self.new
                        .laid
                        .bullet(painter.scene, index, onto * self.new.home);
                }
            }
        });
        for (index, from) in self.from.iter().enumerate() {
            let Some(from) = from.filter(|_| shown(index)) else {
                continue;
            };
            let (was, now) = (self.old.corner(from), self.new.corner(index));
            let high = (self.old.pieces[from].1.high, self.new.pieces[index].1.high);
            let grown = if high.1 > 0.0 {
                f64::from(high.0 / high.1)
            } else {
                1.0
            };
            self.new.draw(
                painter,
                index,
                onto,
                was + (now - was) * played,
                grown + (1.0 - grown) * played,
            );
        }
    }
}

/// For each of the pieces `new`, which of the pieces `old` it comes from:
/// the pieces that say the same, as many as can be had with both in their
/// order, so that words kept stay put and only what changed comes or
/// goes; then, for a piece still with none, the first not yet taken that
/// says the same, as a word moved to another place needs.
fn matched(old: &[&str], new: &[&str]) -> Vec<Option<usize>> {
    // The most pieces kept in order from each place on.
    let mut kept = vec![vec![0_u16; new.len() + 1]; old.len() + 1];
    for was in (0..old.len()).rev() {
        for now in (0..new.len()).rev() {
            kept[was][now] = if old[was] == new[now] {
                kept[was + 1][now + 1] + 1
            } else {
                kept[was + 1][now].max(kept[was][now + 1])
            };
        }
    }
    let mut from = vec![None; new.len()];
    let mut taken = vec![false; old.len()];
    let (mut was, mut now) = (0, 0);
    while was < old.len() && now < new.len() {
        if old[was] == new[now] {
            from[now] = Some(was);
            taken[was] = true;
            (was, now) = (was + 1, now + 1);
        } else if kept[was + 1][now] >= kept[was][now + 1] {
            was += 1;
        } else {
            now += 1;
        }
    }
    for (now, from) in from.iter_mut().enumerate() {
        if from.is_none()
            && let Some(was) = (0..old.len()).find(|was| !taken[*was] && old[*was] == new[now])
        {
            taken[was] = true;
            *from = Some(was);
        }
    }
    from
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(name: &str, id: u32) -> Shape {
        Shape {
            frame: Frame::default(),
            kind: ShapeKind::Geometry {
                outlines: Vec::new(),
                fill: None,
                line: None,
                text: None,
            },
            shadow: None,
            glow: None,
            inner: None,
            ids: vec![id],
            name: name.to_owned(),
            soft: 0.0,
            blur: 0.0,
            reflection: None,
            solid: None,
        }
    }

    #[test]
    fn a_fill_is_part_of_the_way_between_two_colours() {
        let filled = |colour| {
            let mut shape = shape("Box", 2);
            if let ShapeKind::Geometry { fill, .. } = &mut shape.kind {
                *fill = Some(SlideFill::Solid(colour));
            }
            shape
        };
        let (red, blue) = (filled([200, 0, 0, 255]), filled([0, 0, 100, 255]));
        let half = blended(&red, &blue, 0.5).expect("the fill changes");
        assert_eq!(half, filled([100, 0, 50, 255]));
        // Nothing to blend when the two are filled alike.
        assert_eq!(blended(&red, &red, 0.5), None);
    }

    #[test]
    fn a_blend_of_colours_is_part_of_the_way_between_two_fills() {
        let filled = |fill: SlideFill| {
            let mut shape = shape("Box", 2);
            if let ShapeKind::Geometry { fill: own, .. } = &mut shape.kind {
                *own = Some(fill);
            }
            shape
        };
        let blend = |first, second, angle| SlideFill::Gradient {
            stops: vec![(0.0, first), (1.0, second)],
            angle,
            radial: false,
        };
        let (red, blue) = ([200, 0, 0, 255], [0, 0, 100, 255]);
        let (white, black) = ([255, 255, 255, 255], [0, 0, 0, 255]);
        // Two blends of as many colours: each colour and the way they
        // run are part of the way between.
        let old = filled(blend(red, white, 0.0));
        let new = filled(blend(blue, black, 90.0));
        let half = blended(&old, &new, 0.5).expect("the fill changes");
        assert_eq!(
            half,
            filled(blend([100, 0, 50, 255], [128, 128, 128, 255], 45.0))
        );
        // From one plain colour, every colour of the blend starts as it.
        let plain = filled(SlideFill::Solid(red));
        let start = blended(&plain, &new, 0.0).expect("the fill changes");
        assert_eq!(start, filled(blend(red, red, 90.0)));
        // To one plain colour, the blend ends as it.
        let nearly = blended(&new, &plain, 0.5).expect("the fill changes");
        assert_eq!(
            nearly,
            filled(blend([100, 0, 50, 255], [100, 0, 0, 255], 90.0))
        );
        // Blends of different numbers of colours are left to change at
        // once.
        let three = filled(SlideFill::Gradient {
            stops: vec![(0.0, red), (0.5, white), (1.0, blue)],
            angle: 0.0,
            radial: false,
        });
        assert_eq!(blended(&old, &three, 0.5), None);
    }

    #[test]
    fn words_are_part_of_the_way_between_two_sizes() {
        let worded = |sizes: &[f64]| {
            let mut shape = shape("Title", 2);
            if let ShapeKind::Geometry { text, .. } = &mut shape.kind {
                let run = |size: &f64| opal_pptx::Run {
                    text: "Word".to_owned(),
                    font: None,
                    size: *size,
                    colour: [0, 0, 0, 255],
                    bold: false,
                    italic: false,
                    underline: false,
                    strike: false,
                    rise: 0.0,
                    capitals: opal_pptx::Capitals::default(),
                    letter_spacing: 0.0,
                    highlight: None,
                    shadow: None,
                    outline: None,
                    blend: None,
                };
                *text = Some(opal_pptx::TextBody {
                    anchor: opal_pptx::Anchor::default(),
                    insets: [0.0; 4],
                    wrap: true,
                    scale: 1.0,
                    line_reduction: 0.0,
                    turn: opal_pptx::Turn::default(),
                    warp: None,
                    paragraphs: vec![opal_pptx::Paragraph {
                        runs: sizes.iter().map(run).collect(),
                        ..opal_pptx::Paragraph::default()
                    }],
                });
            }
            shape
        };
        let (small, large) = (worded(&[20.0, 30.0]), worded(&[40.0, 30.0]));
        let half = blended(&small, &large, 0.5).expect("the size changes");
        assert_eq!(half, worded(&[30.0, 30.0]));
        assert_eq!(blended(&small, &large, 1.0), None);
        // Words in another number of runs change at once.
        assert_eq!(blended(&worded(&[20.0]), &large, 0.5), None);
    }

    #[test]
    fn words_are_matched_in_order_and_then_wherever_they_went() {
        // Kept in order, with one new in the middle.
        assert_eq!(
            matched(&["a", "b", "c"], &["a", "x", "b", "c"]),
            [Some(0), None, Some(1), Some(2)]
        );
        // One moved to the front: the rest stay as they were.
        assert_eq!(
            matched(&["Grace", "is", "free"], &["free", "Grace", "is", "here"]),
            [Some(2), Some(0), Some(1), None]
        );
        // A word said twice is taken once each time.
        assert_eq!(
            matched(&["la", "la"], &["la", "la", "la"]),
            [Some(0), Some(1), None]
        );
        // Letters moved about all find their own.
        let (old, new) = (
            ["L", "I", "S", "T", "E", "N"],
            ["S", "I", "L", "E", "N", "T"],
        );
        let from = matched(&old, &new);
        assert!(from.iter().all(Option::is_some));
        for (now, was) in from.iter().enumerate() {
            assert_eq!(old[was.unwrap()], new[now]);
        }
        assert!(matched(&[], &["a"]) == [None] && matched(&["a"], &[]).is_empty());
    }

    #[test]
    fn shapes_are_paired_by_name_each_once() {
        let before = [shape("Title", 2), shape("Box", 3), shape("Box", 4)];
        let layout = Shape {
            ids: Vec::new(),
            ..shape("Box", 0)
        };
        let after = [
            shape("Box", 7),
            layout,
            shape("New", 8),
            shape("Box", 9),
            shape("Box", 10),
        ];
        // Two boxes come from the two before, in order; a layout's shape,
        // a new one and a third box come from none.
        assert_eq!(pairs(&before, &after), [Some(1), None, None, Some(2), None]);
    }

    #[test]
    fn shapes_with_new_names_are_paired_by_what_they_are() {
        let picture = |name: &str, id: u32, part: &str, x: f64| Shape {
            frame: Frame {
                x,
                ..Frame::default()
            },
            kind: ShapeKind::Picture {
                part: part.to_owned(),
                recolour: None,
                crop: [0.0; 4],
                media: None,
                outlines: Vec::new(),
                line: None,
                opacity: 1.0,
            },
            ..shape(name, id)
        };
        // Every shape has a name of its own on each slide, as in a file
        // made by another app.
        let before = [
            picture("Shape;1;p1", 1, "a.png", 0.0),
            picture("Shape;2;p1", 2, "a.png", 500.0),
            picture("Shape;3;p1", 3, "b.png", 0.0),
            shape("Shape;4;p1", 4),
        ];
        let after = [
            picture("Shape;5;p2", 5, "b.png", 90.0),
            picture("Shape;6;p2", 6, "a.png", 400.0),
            picture("Shape;7;p2", 7, "c.png", 0.0),
            shape("Shape;8;p2", 8),
        ];
        // The same picture pairs, with the nearer of two; a new picture
        // and a plain box with nothing to tell it by come from none.
        assert_eq!(pairs(&before, &after), [Some(2), Some(1), None, None]);
    }

    #[test]
    fn a_box_is_part_of_the_way_between_two() {
        let was = Frame {
            x: 0.0,
            y: 10.0,
            width: 100.0,
            height: 50.0,
            ..Frame::default()
        };
        let now = Frame {
            x: 100.0,
            y: 10.0,
            width: 200.0,
            height: 50.0,
            rotation: 90.0,
            ..Frame::default()
        };
        let half = between(was, now, 0.5);
        assert_eq!(
            (half.x, half.y, half.width, half.height),
            (50.0, 10.0, 150.0, 50.0)
        );
        assert!((half.rotation - 45.0).abs() < 1e-9);
    }
}
