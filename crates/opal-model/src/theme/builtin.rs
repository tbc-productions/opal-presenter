//! Opal's built-in theme, for items that have none.

use super::format::{FitMode, Fitting, Outline, Shadow, TextFormat};
use super::layer::{Anchor, Area, Axis, Frame, Layer, LayerType, Length, MediaFit, Placeholder};
use super::{ThemeContent, Transition, TransitionType};
use crate::ids::AssetRef;

fn text_layer(id: &str, placeholder: Placeholder, y: Axis, format: TextFormat) -> Layer {
    let mut layer = Layer::new(id, LayerType::Text);
    layer.props.placeholder = Some(placeholder);
    layer.props.frame = Some(Frame {
        area: Some(Area::Safe),
        x: Some(Axis {
            size: Some(Length::Fraction(0.9)),
            ..Axis::default()
        }),
        y: Some(y),
        ..Frame::default()
    });
    layer.props.format = Some(format);
    layer
}

pub(super) fn basic() -> ThemeContent {
    let lyrics = text_layer(
        "lyrics",
        Placeholder::Lyrics,
        Axis {
            anchor: Some(Anchor::Start),
            start: Some(Length::Fraction(0.05)),
            size: Some(Length::Fraction(0.65)),
            ..Axis::default()
        },
        TextFormat::default(),
    );
    let secondary = text_layer(
        "secondary",
        Placeholder::Secondary,
        Axis {
            anchor: Some(Anchor::End),
            end: Some(Length::Fraction(0.05)),
            size: Some(Length::Fraction(0.22)),
            ..Axis::default()
        },
        TextFormat {
            size: Some(Length::Fraction(0.05)),
            italic: Some(true),
            ..TextFormat::default()
        },
    );
    ThemeContent {
        background: Some("#000000".into()),
        format: Some(TextFormat {
            weight: Some(700.0),
            outline: Some(Outline {
                width: Some(0.04),
                color: Some("#000000".into()),
                ..Outline::default()
            }),
            shadow: Some(Shadow {
                color: Some("#000000B3".into()),
                ..Shadow::default()
            }),
            ..TextFormat::default()
        }),
        fitting: Some(Fitting {
            mode: Some(FitMode::Shrink),
            group: Some("lyrics".into()),
            ..Fitting::default()
        }),
        transition: Some(Transition::new(TransitionType::Fade, 0.5)),
        layers: vec![lyrics, secondary],
        ..ThemeContent::default()
    }
}

/// A text layer placed by start offsets and sizes in the safe area.
fn placed(
    id: &str,
    placeholder: Placeholder,
    (x, width): (f64, f64),
    (y, height): (f64, f64),
    format: TextFormat,
) -> Layer {
    let axis = |start: f64, size: f64| Axis {
        anchor: Some(Anchor::Start),
        start: Some(Length::Fraction(start)),
        size: Some(Length::Fraction(size)),
        ..Axis::default()
    };
    let mut layer = Layer::new(id, LayerType::Text);
    layer.props.placeholder = Some(placeholder);
    layer.props.frame = Some(Frame {
        area: Some(Area::Safe),
        x: Some(axis(x, width)),
        y: Some(axis(y, height)),
        ..Frame::default()
    });
    layer.props.format = Some(format);
    layer
}

pub(super) fn stage() -> ThemeContent {
    use super::format::Align;
    let start = |size: f64, colour: &str| TextFormat {
        size: Some(Length::Fraction(size)),
        color: Some(colour.into()),
        align: Some(Align::Start),
        ..TextFormat::default()
    };
    let current = placed(
        "current",
        Placeholder::Lyrics,
        (0.04, 0.92),
        (0.12, 0.56),
        start(0.075, "#FFFFFF"),
    );
    let next = placed(
        "next",
        Placeholder::Next,
        (0.04, 0.92),
        (0.74, 0.22),
        TextFormat {
            weight: Some(400.0),
            ..start(0.045, "#9AA4B2")
        },
    );
    let clock = placed(
        "clock",
        Placeholder::Clock,
        (0.7, 0.26),
        (0.02, 0.08),
        TextFormat {
            align: Some(Align::End),
            ..start(0.05, "#FFD36E")
        },
    );
    let title = placed(
        "title",
        Placeholder::Title,
        (0.04, 0.6),
        (0.02, 0.08),
        TextFormat {
            weight: Some(400.0),
            ..start(0.035, "#9AA4B2")
        },
    );
    let fixed = |mut layer: Layer| {
        layer.props.fitting = Some(Fitting {
            mode: Some(FitMode::Shrink),
            consistent: Some(false),
            ..Fitting::default()
        });
        layer
    };
    let (next, clock, title) = (fixed(next), fixed(clock), fixed(title));
    ThemeContent {
        background: Some("#000000".into()),
        format: Some(TextFormat {
            weight: Some(600.0),
            ..TextFormat::default()
        }),
        fitting: Some(Fitting {
            mode: Some(FitMode::Shrink),
            ..Fitting::default()
        }),
        transition: Some(Transition::new(TransitionType::Cut, 0.0)),
        layers: vec![title, clock, current, next],
        ..ThemeContent::default()
    }
}

pub(super) fn logo(asset: AssetRef, fit: MediaFit, background: &str) -> ThemeContent {
    // No frame, so the picture has the whole screen to fill.
    let mut image = Layer::new("logo", LayerType::Image);
    image.props.asset = Some(asset);
    image.props.fit = Some(fit);
    ThemeContent {
        background: Some(background.into()),
        transition: Some(Transition::new(TransitionType::Fade, 0.5)),
        layers: vec![image],
        ..ThemeContent::default()
    }
}

pub(super) fn picture(
    asset: AssetRef,
    fit: Option<MediaFit>,
    focus: Option<super::layer::Focus>,
) -> ThemeContent {
    // With no frame, the picture covers the whole screen.
    let mut image = Layer::new("picture", LayerType::Image);
    image.props.asset = Some(asset);
    image.props.fit = Some(fit.unwrap_or(MediaFit::Contain));
    image.props.focus = focus;
    ThemeContent {
        background: Some("#000000".into()),
        transition: Some(Transition::new(TransitionType::Fade, 0.5)),
        layers: vec![image],
        ..ThemeContent::default()
    }
}

/// A frame placed by start offsets and sizes in the safe area.
fn safe_frame((x, width): (f64, f64), (y, height): (f64, f64)) -> Frame {
    let axis = |start: f64, size: f64| Axis {
        anchor: Some(Anchor::Start),
        start: Some(Length::Fraction(start)),
        size: Some(Length::Fraction(size)),
        ..Axis::default()
    };
    Frame {
        area: Some(Area::Safe),
        x: Some(axis(x, width)),
        y: Some(axis(y, height)),
        ..Frame::default()
    }
}

/// Words in a frame, from the start edge unless `format` says otherwise,
/// shrunk to fit but no smaller than `min`.
fn shrunk_words(id: &str, text: Option<&str>, frame: Frame, format: TextFormat, min: f64) -> Layer {
    let mut layer = Layer::new(id, LayerType::Text);
    layer.props.text = text.map(str::to_owned);
    layer.props.frame = Some(frame);
    layer.props.format = Some(TextFormat {
        align: Some(format.align.unwrap_or(super::format::Align::Start)),
        ..format
    });
    layer.props.fitting = Some(Fitting {
        mode: Some(FitMode::Shrink),
        min: Some(Length::Fraction(min)),
        consistent: Some(false),
        ..Fitting::default()
    });
    layer
}

/// Where [`stage_notes`] has the slide's picture: its start and size
/// across the safe area, then down it.
pub(super) const STAGE_NOTES_LIVE: ((f64, f64), (f64, f64)) = ((0.04, 0.4), (0.14, 0.4));

pub(super) fn stage_notes(
    live: Option<AssetRef>,
    next: Option<AssetRef>,
    notes: &str,
    position: &str,
) -> ThemeContent {
    use super::format::{Align, VerticalAlign};
    let picture = |id: &str, asset: AssetRef, across, down| {
        let mut image = Layer::new(id, LayerType::Image);
        image.props.asset = Some(asset);
        image.props.fit = Some(MediaFit::Contain);
        image.props.frame = Some(safe_frame(across, down));
        image
    };
    let words = |id: &str, text: Option<&str>, across, down, format: TextFormat, min: f64| {
        shrunk_words(id, text, safe_frame(across, down), format, min)
    };
    let muted = |size: f64| TextFormat {
        size: Some(Length::Fraction(size)),
        weight: Some(400.0),
        color: Some("#9AA4B2".into()),
        ..TextFormat::default()
    };
    // The title and clock sit where the stage theme has them, so they
    // stay put from a song to a presentation.
    let mut title = words(
        "title",
        None,
        (0.04, 0.6),
        (0.02, 0.08),
        muted(0.035),
        0.025,
    );
    title.props.placeholder = Some(Placeholder::Title);
    let mut clock = words(
        "clock",
        None,
        (0.7, 0.26),
        (0.02, 0.08),
        TextFormat {
            size: Some(Length::Fraction(0.05)),
            color: Some("#FFD36E".into()),
            align: Some(Align::End),
            ..TextFormat::default()
        },
        0.025,
    );
    clock.props.placeholder = Some(Placeholder::Clock);
    let mut layers = vec![
        title,
        clock,
        // Beside the next slide, or in its place after the last.
        words(
            "position",
            Some(position),
            (if next.is_some() { 0.28 } else { 0.04 }, 0.16),
            (0.6, 0.06),
            muted(0.035),
            0.025,
        ),
        // The notes take the rest: they shrink to fit, down to a size
        // still read from the stage, and past that are cut off.
        words(
            "notes",
            Some(notes),
            (0.48, 0.48),
            (0.14, 0.82),
            TextFormat {
                size: Some(Length::Fraction(0.055)),
                weight: Some(400.0),
                color: Some("#FFFFFF".into()),
                vertical_align: Some(VerticalAlign::Start),
                line_height: Some(1.3),
                ..TextFormat::default()
            },
            0.024,
        ),
    ];
    // The slide brings its notes with their formatting; these words
    // stand in where it doesn't.
    if let Some(notes) = layers.last_mut() {
        notes.props.placeholder = Some(Placeholder::Notes);
    }
    if let Some(next) = next {
        layers.push(picture("next", next, (0.04, 0.22), (0.6, 0.22)));
    }
    // Without its picture the slide is drawn there itself, over black or
    // its video.
    let background = live.is_some().then(|| "#000000".to_owned());
    if let Some(live) = live {
        layers.push(picture(
            "live",
            live,
            STAGE_NOTES_LIVE.0,
            STAGE_NOTES_LIVE.1,
        ));
    }
    ThemeContent {
        background,
        format: Some(TextFormat {
            weight: Some(600.0),
            ..TextFormat::default()
        }),
        transition: Some(Transition::new(TransitionType::Cut, 0.0)),
        layers,
        ..ThemeContent::default()
    }
}

pub(super) fn playing() -> ThemeContent {
    // No background: the output's video shows through.
    ThemeContent {
        transition: Some(Transition::new(TransitionType::Fade, 0.5)),
        ..ThemeContent::default()
    }
}

/// The screen number's square, as fractions of the screen's width and
/// height.
pub const SCREEN_NUMBER_SIZE: (f64, f64) = (0.3, 0.5);

pub(super) fn screen_number(number: &str, whole: bool) -> ThemeContent {
    use super::layer::{Paint, ShapeKind};
    // A dark square in the middle with the number large in it, so it reads
    // across the room on any screen; or, in a window that is only the
    // square, all of it.
    let square = || {
        if whole {
            return Frame::default();
        }
        Frame {
            x: Some(Axis {
                size: Some(Length::Fraction(SCREEN_NUMBER_SIZE.0)),
                ..Axis::default()
            }),
            y: Some(Axis {
                size: Some(Length::Fraction(SCREEN_NUMBER_SIZE.1)),
                ..Axis::default()
            }),
            ..Frame::default()
        }
    };
    let mut panel = Layer::new("panel", LayerType::Shape);
    panel.props.frame = Some(square());
    panel.props.shape = Some(ShapeKind::Rectangle);
    panel.props.fill = Some(Paint::Colour("#101418E6".into()));
    let mut digits = Layer::new("number", LayerType::Text);
    digits.props.frame = Some(square());
    digits.props.text = Some(number.to_owned());
    digits.props.format = Some(TextFormat {
        size: Some(Length::Fraction(0.4)),
        weight: Some(700.0),
        color: Some("#FFFFFF".into()),
        ..TextFormat::default()
    });
    digits.props.fitting = Some(Fitting {
        mode: Some(FitMode::Shrink),
        ..Fitting::default()
    });
    ThemeContent {
        layers: vec![panel, digits],
        ..ThemeContent::default()
    }
}

pub(super) fn alert(text: &str) -> ThemeContent {
    use super::layer::{Paint, ShapeKind};
    let band_frame = || Frame {
        area: Some(Area::Safe),
        y: Some(Axis {
            anchor: Some(Anchor::End),
            size: Some(Length::Fraction(0.14)),
            ..Axis::default()
        }),
        ..Frame::default()
    };
    let mut band = Layer::new("band", LayerType::Shape);
    band.props.frame = Some(band_frame());
    band.props.shape = Some(ShapeKind::Rectangle);
    band.props.fill = Some(Paint::Colour("#101418E6".into()));
    let mut words = Layer::new("alert", LayerType::Text);
    words.props.frame = Some(Frame {
        x: Some(Axis {
            size: Some(Length::Fraction(0.92)),
            ..Axis::default()
        }),
        ..band_frame()
    });
    words.props.text = Some(text.to_owned());
    words.props.format = Some(TextFormat {
        size: Some(Length::Fraction(0.055)),
        weight: Some(600.0),
        color: Some("#FFFFFF".into()),
        ..TextFormat::default()
    });
    words.props.fitting = Some(Fitting {
        mode: Some(FitMode::Shrink),
        ..Fitting::default()
    });
    ThemeContent {
        layers: vec![band, words],
        ..ThemeContent::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer<'a>(theme: &'a ThemeContent, id: &str) -> Option<&'a Layer> {
        theme.layers.iter().find(|layer| layer.id.as_str() == id)
    }

    #[test]
    fn a_stage_slide_with_notes_shows_them_shrunk_to_fit_beside_the_slides() {
        let asset = |digit: &str| AssetRef::blake3(&digit.repeat(64));
        let theme = stage_notes(
            Some(asset("a")),
            Some(asset("b")),
            "Read slowly.\nPause.",
            "2 / 5",
        );
        let notes = layer(&theme, "notes").unwrap();
        assert_eq!(notes.props.text.as_deref(), Some("Read slowly.\nPause."));
        // The slide's own formatted notes show there when it has them.
        assert_eq!(notes.props.placeholder, Some(Placeholder::Notes));
        assert_eq!(
            notes.props.fitting.as_ref().unwrap().mode,
            Some(FitMode::Shrink)
        );
        assert_eq!(layer(&theme, "live").unwrap().props.asset, Some(asset("a")));
        assert_eq!(layer(&theme, "next").unwrap().props.asset, Some(asset("b")));
        assert_eq!(
            layer(&theme, "position").unwrap().props.text.as_deref(),
            Some("2 / 5")
        );
        assert_eq!(
            layer(&theme, "clock").unwrap().props.placeholder,
            Some(Placeholder::Clock)
        );
        // The last slide has no next slide to show.
        let last = stage_notes(Some(asset("a")), None, "", "5 / 5");
        assert!(layer(&last, "next").is_none());
        assert_eq!(last.background.as_deref(), Some("#000000"));
        // Around a slide drawn itself: no picture of it, and nothing
        // behind, so its video shows.
        let around = stage_notes(None, Some(asset("b")), "Pause.", "2 / 5");
        assert!(layer(&around, "live").is_none() && around.background.is_none());
        assert!(layer(&around, "notes").is_some() && layer(&around, "next").is_some());
    }
}
