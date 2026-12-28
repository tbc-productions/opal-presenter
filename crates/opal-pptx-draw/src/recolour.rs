//! Pictures whose colours a presentation changes: shown in greys, in two
//! colours, in black and white, brighter or with more contrast, or with
//! one colour swapped for another; and pictures a presentation blurs.

use std::borrow::Cow;
use std::sync::Arc;

use opal_pptx::{Recolour, Rgba};
use vello::peniko::{Blob, ImageData};

/// The name the picture in `part` goes by once `recolour` has changed it
/// and it is blurred by `blur` ([`blur_of`]): the part's own when
/// neither does anything.
pub(crate) fn name<'a>(part: &'a str, recolour: Option<&Recolour>, blur: u32) -> Cow<'a, str> {
    match (recolour, blur) {
        (None, 0) => Cow::Borrowed(part),
        (Some(recolour), 0) => Cow::Owned(format!("{part}\u{0}{recolour:?}")),
        (None, blur) => Cow::Owned(format!("{part}\u{0}blur {blur}")),
        (Some(recolour), blur) => Cow::Owned(format!("{part}\u{0}{recolour:?} blur {blur}")),
    }
}

/// How far the picture `shape` shows is blurred, in thousandths of the
/// width of its whole picture, of which `crop` is cut from each side: 0
/// when it isn't.
pub(crate) fn blur_of(shape: &opal_pptx::Shape, crop: [f64; 4]) -> u32 {
    if shape.blur <= 0.0 || shape.frame.width <= 0.0 {
        return 0;
    }
    let shown = (1.0 - crop[0] - crop[2]).clamp(0.01, 1.0);
    let part = shape.blur / shape.frame.width * shown * 1000.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let part = part.round().clamp(1.0, 500.0) as u32;
    part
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
            recolour,
            crop,
            ..
        } = &shape.kind
        {
            let blur = blur_of(shape, *crop);
            if recolour.is_none() && blur == 0 {
                continue;
            }
            let name = name(part, recolour.as_ref(), blur).into_owned();
            if let Some(image) = pictures.get(part).filter(|_| !pictures.contains_key(&name)) {
                let mut changed = match recolour {
                    Some(recolour) => recoloured(image, recolour),
                    None => image.clone(),
                };
                if blur > 0 {
                    changed = blurred(&changed, blur);
                }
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

/// `image` blurred by `blur` thousandths of its width: each pixel takes
/// in those around it, nearer ones more, and the picture's edge counts
/// as going on past it.
pub(crate) fn blurred(image: &ImageData, blur: u32) -> ImageData {
    let (width, height) = (image.width as usize, image.height as usize);
    let bytes = image.data.data();
    if width == 0 || height == 0 || bytes.len() < width * height * 4 {
        return image.clone();
    }
    // Three passes of an even spread each way come close to a bell's.
    // PowerPoint's distance is about twice the bell's width.
    #[allow(clippy::cast_precision_loss)]
    let sigma = f64::from(blur) / 1000.0 * width as f64 / 2.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let reach = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as usize;
    if reach == 0 {
        return image.clone();
    }
    // With each colour times how solid it is, so clear parts add none.
    let mut now: Vec<f32> = bytes[..width * height * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| {
            let solid = f32::from(pixel[3]) / 255.0;
            [
                f32::from(pixel[0]) * solid,
                f32::from(pixel[1]) * solid,
                f32::from(pixel[2]) * solid,
                f32::from(pixel[3]),
            ]
        })
        .collect();
    let mut next = vec![0.0_f32; now.len()];
    for _ in 0..3 {
        spread(
            &now,
            &mut next,
            (width, height),
            reach.min(width),
            4,
            width * 4,
        );
        spread(
            &next,
            &mut now,
            (height, width),
            reach.min(height),
            width * 4,
            4,
        );
    }
    let pixels: Vec<u8> = now
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| {
            let solid = pixel[3] / 255.0;
            let byte = |value: f32| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let value = value.round().clamp(0.0, 255.0) as u8;
                value
            };
            let part = |value: f32| byte(if solid > 0.0 { value / solid } else { 0.0 });
            [
                part(pixel[0]),
                part(pixel[1]),
                part(pixel[2]),
                byte(pixel[3]),
            ]
        })
        .collect();
    ImageData {
        data: Blob::new(Arc::new(pixels)),
        ..image.clone()
    }
}

/// Each pixel of `from` as the mean of those within `reach` of it along
/// a line, into `to`: `lines` of `along` pixels, `step` apart along a
/// line and `stride` from one line to the next.
fn spread(
    from: &[f32],
    to: &mut [f32],
    (along, lines): (usize, usize),
    reach: usize,
    step: usize,
    stride: usize,
) {
    #[allow(clippy::cast_precision_loss)]
    let count = (2 * reach + 1) as f32;
    for line in 0..lines {
        let start = line * stride;
        let at = |place: usize, part: usize| from[start + place.min(along - 1) * step + part];
        for part in 0..4 {
            // The edge pixel stands for all those before the line.
            #[allow(clippy::cast_precision_loss)]
            let mut sum = at(0, part) * reach as f32;
            sum += (0..=reach).map(|place| at(place, part)).sum::<f32>();
            for place in 0..along {
                to[start + place * step + part] = sum / count;
                sum += at(place + reach + 1, part) - at(place.saturating_sub(reach), part);
            }
        }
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
        assert_eq!(
            name("ppt/media/image1.png", None, 0),
            "ppt/media/image1.png"
        );
        assert_ne!(
            name("ppt/media/image1.png", None, 20),
            "ppt/media/image1.png"
        );
        let grey = Recolour {
            grey: true,
            ..Recolour::default()
        };
        assert_ne!(
            name("ppt/media/image1.png", Some(&grey), 0),
            "ppt/media/image1.png"
        );
        assert_ne!(
            name("ppt/media/image1.png", Some(&grey), 20),
            name("ppt/media/image1.png", Some(&grey), 0)
        );
    }

    #[test]
    fn a_blurred_picture_runs_its_colours_together() {
        // Black on the left, white on the right, with a clear row under.
        let (width, height) = (40_u32, 4_u32);
        let pixels: Vec<u8> = (0..height)
            .flat_map(|y| {
                (0..width).flat_map(move |x| {
                    let light = if x < width / 2 { 0 } else { 255 };
                    [light, light, light, if y == 3 { 0 } else { 255 }]
                })
            })
            .collect();
        let image = ImageData {
            data: Blob::new(Arc::new(pixels)),
            format: vello::peniko::ImageFormat::Rgba8,
            alpha_type: vello::peniko::ImageAlphaType::Alpha,
            width,
            height,
        };
        let soft = blurred(&image, 200);
        let at = |x: usize, y: usize| {
            let from = (y * 40 + x) * 4;
            <[u8; 4]>::try_from(&soft.data.data()[from..from + 4]).unwrap()
        };
        // The ends keep their colours, and the middle is between them.
        assert!(at(0, 0)[0] < 10 && at(39, 0)[0] > 245, "{:?}", at(0, 0));
        let middle = at(20, 0)[0];
        assert!((100..=160).contains(&middle), "{middle}");
        assert!(at(17, 0)[0] > 20 && at(17, 0)[0] < middle);
        // The clear row takes some of the rows over it, and gives them
        // none of its black.
        assert!(at(39, 3)[3] > 0 && at(39, 0)[3] < 255);
        assert!(at(39, 2)[0] > 245);
        // Too little to move a pixel changes nothing.
        assert_eq!(blurred(&image, 1).data.data(), image.data.data());
    }
}
