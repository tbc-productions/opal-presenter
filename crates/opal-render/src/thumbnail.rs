//! Small pictures for thumbnails: shrinking RGBA pixels, keeping their
//! shape, and writing them as PNGs. Drawing them is CPU work, away from
//! the GPU and the outputs.

use crate::RgbaImage;

/// `image` shrunk so its longest side is at most `longest` pixels, keeping
/// its shape; each new pixel is the average of the pixels it covers. A
/// picture that is already small enough is returned as it is.
#[must_use]
pub fn shrink(image: RgbaImage, longest: u32) -> RgbaImage {
    let (w, h) = (image.width, image.height);
    let longest = longest.max(1);
    if w == 0 || h == 0 || image.pixels.len() < (w as usize) * (h as usize) * 4 {
        return RgbaImage {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
    }
    if w <= longest && h <= longest {
        return image;
    }
    let (out_w, out_h) = if w >= h {
        let out_h = (u64::from(h) * u64::from(longest) / u64::from(w)).max(1);
        (longest, u32::try_from(out_h).unwrap_or(1))
    } else {
        let out_w = (u64::from(w) * u64::from(longest) / u64::from(h)).max(1);
        (u32::try_from(out_w).unwrap_or(1), longest)
    };
    let pixels = &image.pixels;
    let mut out = Vec::with_capacity((out_w as usize) * (out_h as usize) * 4);
    let span = |i: u32, out: u32, size: u32| {
        let start = (u64::from(i) * u64::from(size) / u64::from(out)) as usize;
        let end = ((u64::from(i) + 1) * u64::from(size) / u64::from(out)) as usize;
        (start, end.max(start + 1))
    };
    for y in 0..out_h {
        let (y0, y1) = span(y, out_h, h);
        for x in 0..out_w {
            let (x0, x1) = span(x, out_w, w);
            let mut sum = [0u64; 4];
            for sy in y0..y1 {
                let row = sy * w as usize;
                for sx in x0..x1 {
                    let at = (row + sx) * 4;
                    for (c, total) in sum.iter_mut().enumerate() {
                        *total += u64::from(pixels[at + c]);
                    }
                }
            }
            let count = ((y1 - y0) * (x1 - x0)) as u64;
            out.extend(sum.map(|total| u8::try_from(total / count).unwrap_or(u8::MAX)));
        }
    }
    RgbaImage {
        width: out_w,
        height: out_h,
        pixels: out,
    }
}

/// A picture file (PNG or JPEG) shrunk to at most `longest` pixels on its
/// longest side. `None` for a file that isn't a picture Opal can read.
#[must_use]
pub fn picture(bytes: &[u8], longest: u32) -> Option<RgbaImage> {
    let decoded = crate::theme::decode_rgba(bytes)?;
    Some(shrink(decoded, longest)).filter(|image| image.width > 0)
}

/// `image` as a PNG file.
///
/// # Errors
///
/// When the pixels don't match the size, in English.
pub fn png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&image.pixels)
            .map_err(|e| e.to_string())?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> RgbaImage {
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                pixels.extend(pixel(x, y));
            }
        }
        RgbaImage {
            width,
            height,
            pixels,
        }
    }

    #[test]
    fn shrinking_keeps_the_shape_and_averages() {
        // 4 × 2: the left half black, the right half white.
        let halves = image(4, 2, |x, _| if x < 2 { [0; 4] } else { [255; 4] });
        let small = shrink(halves, 2);
        assert_eq!((small.width, small.height), (2, 1));
        assert_eq!(small.pixels, [0, 0, 0, 0, 255, 255, 255, 255]);
        // Tall pictures are fitted by their height.
        let tall = shrink(image(300, 900, |_, _| [9; 4]), 384);
        assert_eq!((tall.width, tall.height), (128, 384));
        // Very wide ones keep at least a pixel of height.
        let wide = shrink(image(4000, 2, |_, _| [9; 4]), 384);
        assert_eq!((wide.width, wide.height), (384, 1));
        // Small ones are left alone.
        let small = shrink(image(10, 5, |_, _| [9; 4]), 384);
        assert_eq!((small.width, small.height), (10, 5));
    }

    #[test]
    fn thumbnails_round_trip_as_pngs() {
        let picture_bytes = png(&image(800, 450, |x, _| {
            [u8::try_from(x % 256).unwrap(), 0, 0, 255]
        }))
        .unwrap();
        let small = picture(&picture_bytes, 384).unwrap();
        assert_eq!((small.width, small.height), (384, 216));
        assert_eq!(picture(b"not a picture", 384), None);
    }
}
