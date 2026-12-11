//! Pictures of a page as it is shown, so Live can show what the audience
//! sees: the web view draws over the output window natively, never through
//! Opal's renderer, so without them Live would show only the page's empty
//! slide.
//!
//! On macOS `WebKit` takes the picture itself, playing video included. A
//! picture about 480 points across takes `WebKit` some 40 ms, so a few a
//! second keep Live moving without the audience's page noticing.

/// A picture of a page: `width × height` pixels, four bytes each (red,
/// green, blue, alpha), row by row from the top.
#[derive(Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels.
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Snapshot")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// The size a picture `(width, height)` is drawn at to be at most `widest`
/// pixels across, keeping its shape. Never smaller than one pixel.
#[must_use]
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "pictures are macOS only so far")
)]
pub(crate) fn fitted((width, height): (usize, usize), widest: u32) -> (u32, u32) {
    let widest = usize::try_from(widest.max(1)).unwrap_or(usize::MAX);
    let (width, height) = (width.max(1), height.max(1));
    let (out_width, out_height) = if width > widest {
        (widest, (height * widest).div_ceil(width))
    } else {
        (width, height)
    };
    (
        u32::try_from(out_width).unwrap_or(u32::MAX).max(1),
        u32::try_from(out_height).unwrap_or(u32::MAX).max(1),
    )
}

#[cfg(target_os = "macos")]
pub(crate) mod macos {
    //! `WebKit`'s own snapshots of a web view.
    #![allow(unsafe_code)]

    use std::cell::RefCell;
    use std::ffi::c_void;

    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSImage;
    use objc2_core_graphics::{
        CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    };
    use objc2_foundation::{NSError, NSNumber, NSPoint, NSRect, NSSize};
    use objc2_web_kit::{WKSnapshotConfiguration, WKWebView};

    use super::{Snapshot, fitted};

    /// Asks `view` for a picture at most `widest` pixels across and gives
    /// it to `done` on this (the main) thread when it is ready, or `None`
    /// when `WebKit` can't take one. Returns false, without calling `done`,
    /// when it can't be asked at all.
    pub(crate) fn take(
        view: &WKWebView,
        widest: u32,
        done: Box<dyn FnOnce(Option<Snapshot>)>,
    ) -> bool {
        let Some(main) = MainThreadMarker::new() else {
            return false;
        };
        let scale = view
            .window()
            .map_or(1.0, |window| window.backingScaleFactor())
            .max(1.0);
        // WebKit's width is in points; the picture comes at the screen's
        // scale, and is drawn down to `widest` pixels below.
        let points = f64::from(widest.max(1)) / scale;
        let configuration = unsafe { WKSnapshotConfiguration::new(main) };
        unsafe {
            configuration.setSnapshotWidth(Some(&NSNumber::new_f64(points)));
            configuration.setAfterScreenUpdates(false);
        }
        let done = RefCell::new(Some(done));
        let handler = RcBlock::new(move |image: *mut NSImage, _error: *mut NSError| {
            let Some(done) = done.borrow_mut().take() else {
                return;
            };
            // SAFETY: WebKit passes a valid image, or null when it failed.
            let image = unsafe { image.as_ref() };
            done(image.and_then(|image| pixels(image, widest)));
        });
        unsafe {
            view.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &handler);
        }
        true
    }

    /// `image` drawn into RGBA pixels, at most `widest` across.
    fn pixels(image: &NSImage, widest: u32) -> Option<Snapshot> {
        let picture: objc2::rc::Retained<CGImage> = unsafe {
            image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None)
        }?;
        let (width, height) = fitted(
            (
                CGImage::width(Some(&picture)),
                CGImage::height(Some(&picture)),
            ),
            widest,
        );
        let (columns, rows) = (width as usize, height as usize);
        let mut pixels = vec![0_u8; columns * rows * 4];
        let space = CGColorSpace::new_device_rgb()?;
        // SAFETY: `pixels` holds `rows` rows of `columns * 4` bytes and
        // outlives the context, which is dropped before it is returned.
        let context = unsafe {
            CGBitmapContextCreate(
                pixels.as_mut_ptr().cast::<c_void>(),
                columns,
                rows,
                8,
                columns * 4,
                Some(&space),
                CGImageAlphaInfo::PremultipliedLast.0,
            )
        }?;
        CGContext::draw_image(
            Some(&context),
            NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(f64::from(width), f64::from(height)),
            ),
            Some(&picture),
        );
        drop(context);
        Some(Snapshot {
            width,
            height,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_shrink_to_fit_and_keep_their_shape() {
        assert_eq!(fitted((1920, 1080), 960), (960, 540));
        assert_eq!(fitted((640, 360), 960), (640, 360));
        assert_eq!(fitted((1000, 3), 10), (10, 1));
        assert_eq!(fitted((0, 0), 0), (1, 1));
    }
}
