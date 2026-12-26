//! Pictures whose colours a presentation changes: shown in greys, in two
//! colours, in black and white, brighter or with more contrast, or with
//! one colour swapped for another.

use std::borrow::Cow;
use std::sync::Arc;

use opal_pptx::{Recolour, Rgba};
use vello::peniko::{Blob, ImageData};

/// The name the picture in `part` goes by once `recolour` has changed it:
/// the part's own when nothing does.
pub(crate) fn name<'a>(part: &'a str, recolour: Option<&Recolour>) -> Cow<'a, str> {
    match recolour {
        Some(recolour) => Cow::Owned(format!("{part}\u{0}{recolour:?}")),
        None => Cow::Borrowed(part),
    }
}

/// Keeps each picture of `shapes` whose colours the file changes again
/// among `pictures`, changed, under the name it then goes by.
pub(crate) fn keep<'a>(
    pictures: &mut std::collections::HashMap<String, ImageData>,
    shapes: impl Iterator<Item = &'a opal_pptx::Shape>,
) {
    for shape in shapes {
        if let opal_pptx::ShapeKind::Picture {
            part,
            recolour: Some(recolour),
            ..
        } = &shape.kind
        {
            let name = name(part, Some(recolour)).into_owned();
            if let Some(image) = pictures.get(part).filter(|_| !pictures.contains_key(&name)) {
                let changed = recoloured(image, recolour);
                pictures.insert(name, changed);
            }
        }
    }
}

/// `image` with its colours changed as `recolour` says.
pub(crate) fn recoloured(image: &ImageData, recolour: &Recolour) -> ImageData {
    let mut pixels = image.data.data().to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        *pixel = change(*pixel, recolour);
    }
    ImageData {
        data: Blob::new(Arc::new(pixels)),
        ..image.clone()
    }
}

/// How close to a swapped colour a pixel has to be, in each of its parts.
const NEAR: u8 = 2;

/// One pixel, changed.
fn change(mut pixel: Rgba, recolour: &Recolour) -> Rgba {
    if let Some((from, to)) = recolour.swap
        && (0..3).all(|part| pixel[part].abs_diff(from[part]) <= NEAR)
    {
        let solid = u16::from(pixel[3]) * u16::from(to[3]) / 255;
        pixel = [to[0], to[1], to[2], u8::try_from(solid).unwrap_or(u8::MAX)];
    }
    let mut colour = [0, 1, 2].map(|part| f64::from(pixel[part]) / 255.0);
    let light = 0.299 * colour[0] + 0.587 * colour[1] + 0.114 * colour[2];
    if let Some(at) = recolour.threshold {
        colour = [if light >= at { 1.0 } else { 0.0 }; 3];
    } else if let Some((dark, pale)) = recolour.duotone {
        colour = [0, 1, 2].map(|part| {
            let (dark, pale) = (f64::from(dark[part]), f64::from(pale[part]));
            (dark + (pale - dark) * light) / 255.0
        });
    } else if recolour.grey {
        colour = [light; 3];
    }
    // More contrast spreads the colours from mid grey, and brighter
    // then lifts every one by as much, up to half the way from black to
    // white: only what ends past white or black is lost, so a picture
    // with more of both keeps its darks.
    let spread = if recolour.contrast >= 0.0 {
        1.0 / (1.0 - recolour.contrast).max(0.01)
    } else {
        1.0 + recolour.contrast
    };
    let shown = colour.map(|part| {
        let part = (part - 0.5) * spread + 0.5 + recolour.bright / 2.0;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let part = (part.clamp(0.0, 1.0) * 255.0).round() as u8;
        part
    });
    [shown[0], shown[1], shown[2], pixel[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pixel_is_changed_as_the_file_says() {
        let red = [200, 40, 40, 255];
        let grey = change(
            red,
            &Recolour {
                grey: true,
                ..Recolour::default()
            },
        );
        assert_eq!((grey[0], grey[1]), (grey[1], grey[2]));
        // Two colours: the darks take the first, the lights the second.
        let two = Recolour {
            duotone: Some(([0, 0, 100, 255], [255, 255, 255, 255])),
            ..Recolour::default()
        };
        assert_eq!(change([0, 0, 0, 255], &two), [0, 0, 100, 255]);
        assert_eq!(change([255, 255, 255, 128], &two), [255, 255, 255, 128]);
        // Black and white only.
        let level = Recolour {
            threshold: Some(0.5),
            ..Recolour::default()
        };
        assert_eq!(change(red, &level), [0, 0, 0, 255]);
        // A colour swapped for a clear one.
        let swap = Recolour {
            swap: Some(([200, 40, 40, 255], [255, 255, 255, 0])),
            ..Recolour::default()
        };
        assert_eq!(change(red, &swap)[3], 0);
        assert_eq!(change([10, 10, 10, 255], &swap), [10, 10, 10, 255]);
        // Brighter lifts every colour by as much, without passing white:
        // all the way brighter is half the way from black to white.
        let bright = Recolour {
            bright: 0.5,
            ..Recolour::default()
        };
        assert_eq!(change([0, 0, 0, 255], &bright), [64, 64, 64, 255]);
        assert_eq!(change([255, 255, 255, 255], &bright), [255, 255, 255, 255]);
        assert_eq!(change([64, 64, 64, 255], &bright), [128, 128, 128, 255]);
        // Brighter with more contrast keeps black black, and loses the
        // palest to white.
        let punchy = Recolour {
            bright: 0.5,
            contrast: 0.5,
            ..Recolour::default()
        };
        assert_eq!(change([0, 0, 0, 255], &punchy), [0, 0, 0, 255]);
        assert_eq!(change([64, 64, 64, 255], &punchy), [64, 64, 64, 255]);
        assert_eq!(change([128, 128, 128, 255], &punchy), [192, 192, 192, 255]);
        assert_eq!(change([200, 200, 200, 255], &punchy), [255, 255, 255, 255]);
        // Darker takes as much from every colour.
        let dark = Recolour {
            bright: -0.5,
            ..Recolour::default()
        };
        assert_eq!(change([255, 255, 255, 255], &dark), [191, 191, 191, 255]);
        assert_eq!(change([64, 64, 64, 255], &dark), [0, 0, 0, 255]);
        // Washed out, as PowerPoint makes it: white stays white and
        // black is a pale grey.
        let washed = Recolour {
            bright: 0.7,
            contrast: -0.7,
            ..Recolour::default()
        };
        assert_eq!(change([255, 255, 255, 255], &washed), [255, 255, 255, 255]);
        let black = change([0, 0, 0, 255], &washed)[0];
        assert!((176..=181).contains(&black), "{black}");
    }

    #[test]
    fn a_changed_picture_goes_by_another_name() {
        assert_eq!(name("ppt/media/image1.png", None), "ppt/media/image1.png");
        let grey = Recolour {
            grey: true,
            ..Recolour::default()
        };
        assert_ne!(
            name("ppt/media/image1.png", Some(&grey)),
            "ppt/media/image1.png"
        );
    }
}
