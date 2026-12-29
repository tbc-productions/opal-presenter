//! Video frames on the GPU: NV12 planes uploaded from a decoder and
//! converted to RGB by the compositor's shader.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Instant;

/// One decoded NV12 frame in CPU memory: a full-size luma plane and a
/// half-size plane of interleaved chroma pairs.
#[derive(Clone, Copy, Debug)]
pub struct Nv12Frame<'a> {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The luma plane.
    pub y: &'a [u8],
    /// Bytes per row of the luma plane.
    pub y_stride: u32,
    /// The interleaved chroma plane (Cb, Cr pairs).
    pub uv: &'a [u8],
    /// Bytes per row of the chroma plane.
    pub uv_stride: u32,
}

/// One frame's planes on the GPU.
pub(crate) struct Nv12Textures {
    pub(crate) y: wgpu::TextureView,
    pub(crate) uv: wgpu::TextureView,
    y_texture: wgpu::Texture,
    uv_texture: wgpu::Texture,
}

impl Nv12Textures {
    pub(crate) fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let make = |label, w: u32, h: u32, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w.max(1),
                    height: h.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let y_texture = make("video Y", width, height, wgpu::TextureFormat::R8Unorm);
        let uv_texture = make(
            "video UV",
            width.div_ceil(2),
            height.div_ceil(2),
            wgpu::TextureFormat::Rg8Unorm,
        );
        Self {
            y: y_texture.create_view(&wgpu::TextureViewDescriptor::default()),
            uv: uv_texture.create_view(&wgpu::TextureViewDescriptor::default()),
            y_texture,
            uv_texture,
        }
    }

    /// A tiny black frame, used when there is no video.
    pub(crate) fn black(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let textures = Self::new(device, 2, 2);
        let write = |texture: &wgpu::Texture, data: &[u8], row: u32| {
            queue.write_texture(
                texture.as_image_copy(),
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
                texture.size(),
            );
        };
        write(&textures.y_texture, &[16; 4], 2);
        write(&textures.uv_texture, &[128, 128], 2);
        textures
    }
}

/// A ring of three frames. The decoder writes into a slot nobody is showing,
/// then publishes it; outputs always sample the latest.
pub(crate) struct Ring {
    pub(crate) width: u32,
    pub(crate) height: u32,
    slots: [Nv12Textures; 3],
    latest: AtomicUsize,
}

impl Ring {
    pub(crate) fn latest(&self) -> &Nv12Textures {
        &self.slots[self.latest.load(Ordering::Acquire)]
    }
}

/// Where a video source puts its frames, and where outputs read them.
///
/// Shared between the decoder thread and every output that shows the video.
pub struct VideoFrames {
    device: wgpu::Device,
    queue: wgpu::Queue,
    ring: RwLock<Option<Arc<Ring>>>,
    frames: AtomicU64,
    upload_nanos: AtomicU64,
    /// Where the video goes on the screen.
    placement: RwLock<opal_model::media::VideoPlacement>,
}

impl std::fmt::Debug for VideoFrames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoFrames")
            .field("frames", &self.frames_uploaded())
            .finish_non_exhaustive()
    }
}

impl VideoFrames {
    /// Creates an empty frame store on the shared device.
    #[must_use]
    pub fn new(gpu: &crate::Gpu) -> Self {
        Self {
            device: gpu.device.clone(),
            queue: gpu.queue.clone(),
            ring: RwLock::new(None),
            frames: AtomicU64::new(0),
            upload_nanos: AtomicU64::new(0),
            placement: RwLock::new(opal_model::media::VideoPlacement::default()),
        }
    }

    /// Where the video goes on every screen that shows it: covering the
    /// screen (the default), contained with a colour around it, or
    /// stretched.
    pub fn set_placement(&self, placement: opal_model::media::VideoPlacement) {
        *self
            .placement
            .write()
            .unwrap_or_else(PoisonError::into_inner) = placement;
    }

    /// Where the video goes on the screen.
    #[must_use]
    pub fn placement(&self) -> opal_model::media::VideoPlacement {
        *self
            .placement
            .read()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn ring(&self) -> Option<Arc<Ring>> {
        self.ring
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The size of the latest frame, if any frame has arrived.
    #[must_use]
    pub fn size(&self) -> Option<(u32, u32)> {
        self.ring().map(|ring| (ring.width, ring.height))
    }

    /// How many frames have been uploaded.
    #[must_use]
    pub fn frames_uploaded(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    /// Mean CPU time per upload, in milliseconds.
    #[must_use]
    pub fn mean_upload_ms(&self) -> f64 {
        let frames = self.frames_uploaded();
        if frames == 0 {
            return 0.0;
        }
        self.upload_nanos.load(Ordering::Relaxed) as f64 / frames as f64 / 1e6
    }

    /// Uploads one frame and makes it the latest. Call from the decoder's
    /// thread. `queue.write_texture` only stages the data; it reaches the GPU
    /// with the next submission, so this does not need the submission gate.
    pub fn upload(&self, frame: &Nv12Frame<'_>) {
        let start = Instant::now();
        let ring = match self.ring() {
            Some(ring) if ring.width == frame.width && ring.height == frame.height => ring,
            _ => {
                let ring = Arc::new(Ring {
                    width: frame.width,
                    height: frame.height,
                    slots: std::array::from_fn(|_| {
                        Nv12Textures::new(&self.device, frame.width, frame.height)
                    }),
                    latest: AtomicUsize::new(0),
                });
                *self.ring.write().unwrap_or_else(PoisonError::into_inner) = Some(ring.clone());
                ring
            }
        };
        let slot = (ring.latest.load(Ordering::Acquire) + 1) % ring.slots.len();
        let target = &ring.slots[slot];
        let write = |texture: &wgpu::Texture, data: &[u8], stride: u32| {
            self.queue.write_texture(
                texture.as_image_copy(),
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
                texture.size(),
            );
        };
        write(&target.y_texture, frame.y, frame.y_stride);
        write(&target.uv_texture, frame.uv, frame.uv_stride);
        ring.latest.store(slot, Ordering::Release);
        self.frames.fetch_add(1, Ordering::Relaxed);
        self.upload_nanos.fetch_add(
            u64::try_from(start.elapsed().as_nanos()).unwrap_or(0),
            Ordering::Relaxed,
        );
    }
}

impl VideoFrames {
    /// Uploads one still picture (a video's frame read for a thumbnail or
    /// a screenshot) as the latest frame, so it is drawn exactly as a
    /// playing video's frames are.
    pub fn upload_still(&self, image: &crate::RgbaImage) {
        let (y, uv) = nv12_of(image);
        self.upload(&Nv12Frame {
            width: image.width,
            height: image.height,
            y: &y,
            y_stride: image.width,
            uv: &uv,
            uv_stride: image.width.div_ceil(2) * 2,
        });
    }
}

/// `image` as NV12 planes, BT.709 limited range (what the compositor reads
/// back to RGB), with each chroma pair the mean of its 2 × 2 pixels.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "values clamped to a byte"
)]
fn nv12_of(image: &crate::RgbaImage) -> (Vec<u8>, Vec<u8>) {
    let (width, height) = (image.width as usize, image.height as usize);
    let rgb = |col: usize, row: usize| {
        let at = (row * width + col) * 4;
        let pixel = &image.pixels[at..at + 3];
        [pixel[0], pixel[1], pixel[2]].map(|c| f32::from(c) / 255.0)
    };
    let luma = |[red, green, blue]: [f32; 3]| 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    let byte = |value: f32| value.round().clamp(0.0, 255.0) as u8;
    let mut y_plane = vec![0; width * height];
    for row in 0..height {
        for col in 0..width {
            y_plane[row * width + col] = byte(16.0 + 219.0 * luma(rgb(col, row)));
        }
    }
    let (half_width, half_height) = (width.div_ceil(2), height.div_ceil(2));
    let mut uv_plane = vec![0; half_width * half_height * 2];
    for row in 0..half_height {
        for col in 0..half_width {
            let mut sum = [0.0; 3];
            let mut count = 0.0;
            for (across, down) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (at_col, at_row) = (col * 2 + across, row * 2 + down);
                if at_col < width && at_row < height {
                    let colour = rgb(at_col, at_row);
                    sum = [sum[0] + colour[0], sum[1] + colour[1], sum[2] + colour[2]];
                    count += 1.0;
                }
            }
            let mean = sum.map(|total| total / count);
            let light = luma(mean);
            let at = (row * half_width + col) * 2;
            uv_plane[at] = byte(128.0 + 224.0 * (mean[2] - light) / 1.8556);
            uv_plane[at + 1] = byte(128.0 + 224.0 * (mean[0] - light) / 1.5748);
        }
    }
    (y_plane, uv_plane)
}

/// A generated moving test pattern in NV12, so the video path can run
/// without a decoder: diagonal colour bands and a sweeping bright bar, which
/// make dropped frames easy to see.
pub struct TestPattern {
    width: u32,
    height: u32,
    y: Vec<u8>,
    uv: Vec<u8>,
}

impl TestPattern {
    /// Creates a pattern of the given size.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            y: vec![0; (width * height) as usize],
            uv: vec![0; (width.div_ceil(2) * height.div_ceil(2) * 2) as usize],
        }
    }

    /// Draws the pattern at time `t` seconds and returns it as a frame.
    pub fn frame(&mut self, t: f32) -> Nv12Frame<'_> {
        let (w, h) = (self.width as usize, self.height as usize);
        let bar = ((t * 0.25).fract() * self.width as f32) as usize;
        for row in 0..h {
            for col in 0..w {
                let band = ((col + row) as f32 / 90.0 + t * 1.5).sin() * 0.5 + 0.5;
                let mut luma = 40.0 + band * 120.0;
                if col.abs_diff(bar) < 6 {
                    luma = 235.0;
                }
                self.y[row * w + col] = luma as u8;
            }
        }
        let cw = w.div_ceil(2);
        for row in 0..h.div_ceil(2) {
            for col in 0..cw {
                let phase = (row + col) as f32 / 60.0 + t * 0.7;
                self.uv[(row * cw + col) * 2] = (128.0 + phase.sin() * 60.0) as u8;
                self.uv[(row * cw + col) * 2 + 1] = (128.0 + phase.cos() * 60.0) as u8;
            }
        }
        Nv12Frame {
            width: self.width,
            height: self.height,
            y: &self.y,
            y_stride: self.width,
            uv: &self.uv,
            uv_stride: (cw * 2) as u32,
        }
    }
}

/// The latest picture of a video, small and in CPU memory, for showing in
/// the operator's interface rather than on an output (the Preview panel's
/// picture). The player puts each picture here; the interface takes it when
/// it has moved on.
#[derive(Debug, Default)]
pub struct LatestPicture {
    /// How many times it has changed, and the picture now.
    latest: std::sync::Mutex<(u64, Option<Arc<crate::RgbaImage>>)>,
    /// Where each picture goes on a screen of this shape (width over
    /// height), as an output would show it; `None` keeps pictures as they
    /// come.
    placement: std::sync::Mutex<Option<(opal_model::media::VideoPlacement, f64)>>,
    /// What shows around a placed picture in place of its colour: the
    /// slide a video sits on.
    backdrop: std::sync::Mutex<Option<Arc<crate::RgbaImage>>>,
    /// Whether the player gave up: the device or stream couldn't be
    /// opened, or stopped with an error.
    failed: std::sync::atomic::AtomicBool,
}

impl LatestPicture {
    /// The widest picture worth keeping, in pixels.
    pub const WIDTH: u32 = 640;

    /// An empty slot.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Places each picture from now on as an output of shape `aspect`
    /// (width over height) shows it, or (with `None`) keeps pictures as
    /// they come.
    pub fn set_placement(&self, placement: Option<(opal_model::media::VideoPlacement, f64)>) {
        *self
            .placement
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = placement;
    }

    /// Shows `backdrop` around each placed picture from now on, stretched
    /// over the whole screen, or (with `None`) the placement's colour.
    pub fn set_backdrop(&self, backdrop: Option<crate::RgbaImage>) {
        *self.backdrop.lock().unwrap_or_else(PoisonError::into_inner) = backdrop.map(Arc::new);
    }

    /// Keeps `image` as the latest picture.
    pub fn put(&self, image: crate::RgbaImage) {
        let placement = *self
            .placement
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let image = match placement {
            Some((placement, aspect)) => {
                let backdrop = self
                    .backdrop
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                place(&image, &placement, aspect, backdrop.as_deref())
            }
            None => image,
        };
        let mut latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        latest.0 += 1;
        latest.1 = Some(Arc::new(image));
        self.failed
            .store(false, std::sync::atomic::Ordering::Relaxed);
    }

    /// Notes that the player gave up, and forgets its picture, so the
    /// interface can say so.
    pub fn fail(&self) {
        let mut latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        latest.0 += 1;
        latest.1 = None;
        self.failed
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether the player gave up since the slot was last cleared.
    #[must_use]
    pub fn failed(&self) -> bool {
        self.failed.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Forgets the picture, so the interface shows something else.
    pub fn clear(&self) {
        let mut latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        let failed = self
            .failed
            .swap(false, std::sync::atomic::Ordering::Relaxed);
        if latest.1.is_some() || failed {
            latest.0 += 1;
            latest.1 = None;
        }
    }

    /// The change's number and the picture (`None` once cleared), if it
    /// has changed since change number `seen`.
    #[must_use]
    pub fn since(&self, seen: u64) -> Option<(u64, Option<Arc<crate::RgbaImage>>)> {
        let latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        (latest.0 != seen).then(|| (latest.0, latest.1.clone()))
    }
}

/// `image` on a screen of shape `aspect`, [`LatestPicture::WIDTH`] wide,
/// placed as `placement` says, with `backdrop` around it, or else its
/// colour (or black).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "pixel positions within small pictures"
)]
fn place(
    image: &crate::RgbaImage,
    placement: &opal_model::media::VideoPlacement,
    aspect: f64,
    backdrop: Option<&crate::RgbaImage>,
) -> crate::RgbaImage {
    if image.width == 0 || image.height == 0 || !(aspect.is_finite() && aspect > 0.0) {
        return image.clone();
    }
    let width = LatestPicture::WIDTH;
    let height = ((f64::from(width) / aspect).round() as u32).max(1);
    let (scale, offset) = placement.rect(
        f64::from(image.width) / f64::from(image.height),
        f64::from(width) / f64::from(height),
    );
    let colour = placement.background.unwrap_or([0, 0, 0, 255]);
    let backdrop = backdrop.filter(|around| around.width > 0 && around.height > 0);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let v = ((f64::from(y) + 0.5) / f64::from(height) - offset[1]) / scale[1];
        for x in 0..width {
            let u = ((f64::from(x) + 0.5) / f64::from(width) - offset[0]) / scale[0];
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                let sx = ((u * f64::from(image.width)) as u32).min(image.width - 1);
                let sy = ((v * f64::from(image.height)) as u32).min(image.height - 1);
                let at = ((sy * image.width + sx) * 4) as usize;
                pixels.extend_from_slice(&image.pixels[at..at + 4]);
            } else if let Some(around) = backdrop {
                let sx = (u64::from(x) * u64::from(around.width) / u64::from(width)) as u32;
                let sy = (u64::from(y) * u64::from(around.height) / u64::from(height)) as u32;
                let at = ((sy * around.width + sx) * 4) as usize;
                pixels.extend_from_slice(&around.pixels[at..at + 4]);
            } else {
                pixels.extend_from_slice(&colour);
            }
        }
    }
    crate::RgbaImage {
        width,
        height,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::TestPattern;

    #[test]
    fn preview_pictures_are_placed_as_outputs_show_them() {
        use opal_model::media::{VideoFit, VideoPlacement};
        let slot = super::LatestPicture::new();
        slot.set_placement(Some((
            VideoPlacement {
                fit: VideoFit::Contain,
                focus: (0.5, 0.5),
                background: Some([10, 20, 30, 255]),
                within: None,
            },
            16.0 / 9.0,
        )));
        // A white 4:3 picture, contained on a 16:9 screen: bars at the sides.
        slot.put(crate::RgbaImage {
            width: 4,
            height: 3,
            pixels: vec![255; 4 * 3 * 4],
        });
        let picture = slot.since(0).unwrap().1.unwrap();
        assert_eq!((picture.width, picture.height), (640, 360));
        let at = |x: u32, y: u32| {
            let i = ((y * picture.width + x) * 4) as usize;
            picture.pixels[i..i + 4].to_vec()
        };
        assert_eq!(at(5, 180), [10, 20, 30, 255]);
        assert_eq!(at(320, 180), [255, 255, 255, 255]);
        assert_eq!(at(634, 180), [10, 20, 30, 255]);
    }

    #[test]
    fn a_preview_picture_sits_in_its_box_on_its_slide() {
        use opal_model::media::{PageBox, VideoPlacement};
        let slot = super::LatestPicture::new();
        // A video in the right half of a 16:9 slide that is all red.
        slot.set_placement(Some((
            VideoPlacement {
                within: Some(PageBox {
                    x: 0.5,
                    y: 0.0,
                    width: 0.5,
                    height: 1.0,
                    aspect: 16.0 / 9.0,
                }),
                ..VideoPlacement::default()
            },
            16.0 / 9.0,
        )));
        slot.set_backdrop(Some(crate::RgbaImage {
            width: 2,
            height: 2,
            pixels: [255, 0, 0, 255].repeat(4),
        }));
        slot.put(crate::RgbaImage {
            width: 4,
            height: 3,
            pixels: vec![255; 4 * 3 * 4],
        });
        let picture = slot.since(0).unwrap().1.unwrap();
        let at = |x: u32, y: u32| {
            let i = ((y * picture.width + x) * 4) as usize;
            picture.pixels[i..i + 4].to_vec()
        };
        assert_eq!(at(100, 180), [255, 0, 0, 255]);
        assert_eq!(at(500, 180), [255, 255, 255, 255]);
        // Without the slide, its colour is around it again.
        slot.set_backdrop(None);
        slot.put(crate::RgbaImage {
            width: 4,
            height: 3,
            pixels: vec![255; 4 * 3 * 4],
        });
        let picture = slot.since(0).unwrap().1.unwrap();
        assert_eq!(picture.pixels[..4], [0, 0, 0, 255]);
    }

    /// A video filling a 4:3 page is as wide as the page on a 16:9 screen,
    /// with the slide's own picture at its sides.
    #[test]
    fn a_preview_picture_keeps_to_a_page_narrower_than_the_screen() {
        use opal_model::media::{PageBox, VideoPlacement};
        let slot = super::LatestPicture::new();
        slot.set_placement(Some((
            VideoPlacement {
                within: Some(PageBox {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                    aspect: 4.0 / 3.0,
                }),
                ..VideoPlacement::default()
            },
            16.0 / 9.0,
        )));
        slot.set_backdrop(Some(crate::RgbaImage {
            width: 2,
            height: 2,
            pixels: [255, 0, 0, 255].repeat(4),
        }));
        slot.put(crate::RgbaImage {
            width: 4,
            height: 3,
            pixels: vec![255; 4 * 3 * 4],
        });
        let picture = slot.since(0).unwrap().1.unwrap();
        assert_eq!((picture.width, picture.height), (640, 360));
        let at = |x: u32, y: u32| {
            let i = ((y * picture.width + x) * 4) as usize;
            picture.pixels[i..i + 4].to_vec()
        };
        assert_eq!(at(40, 180), [255, 0, 0, 255]);
        assert_eq!(at(100, 180), [255, 255, 255, 255]);
        assert_eq!(at(540, 180), [255, 255, 255, 255]);
        assert_eq!(at(600, 180), [255, 0, 0, 255]);
    }

    #[test]
    fn latest_picture_says_when_it_changed() {
        let slot = super::LatestPicture::new();
        assert!(slot.since(0).is_none());
        slot.put(crate::RgbaImage {
            width: 1,
            height: 1,
            pixels: vec![0; 4],
        });
        let (seen, picture) = slot.since(0).unwrap();
        assert_eq!(picture.unwrap().width, 1);
        assert!(slot.since(seen).is_none());
        slot.clear();
        assert!(slot.since(seen).unwrap().1.is_none());
    }

    #[test]
    fn pattern_planes_have_nv12_sizes() {
        let mut pattern = TestPattern::new(7, 5);
        let frame = pattern.frame(0.5);
        assert_eq!(frame.y.len(), 35);
        assert_eq!(frame.uv.len(), 4 * 3 * 2);
        assert_eq!(frame.uv_stride, 8);
    }
}
