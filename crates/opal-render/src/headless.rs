//! Rendering without a window: a slide to an image or PNG at any size.

use std::sync::Arc;

use crate::cache::SlideCache;
use crate::compositor::{BackgroundRef, Compositor, Frame, NO_FILTERS, Side};
use crate::filter::{FilterChain, Filters};
use crate::gpu::{Gpu, GpuError};
use crate::readback::{Readback, ReadbackError, RgbaImage, readable_target};
use crate::renderer::{Layer, Pipeline, RenderError, SlideRenderer};
use crate::slide::Slide;
use crate::transition::Picture;
use crate::video::VideoFrames;

/// Why a headless render failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadlessError {
    /// No GPU could be set up.
    Gpu(GpuError),
    /// The slide could not be drawn.
    Render(RenderError),
    /// The frame could not be read back or encoded.
    Readback(ReadbackError),
    /// The requested size is zero or larger than the GPU allows.
    Size {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
        /// The largest side the GPU allows.
        max: u32,
    },
}

impl std::fmt::Display for HeadlessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gpu(error) => error.fmt(f),
            Self::Render(error) => error.fmt(f),
            Self::Readback(error) => error.fmt(f),
            Self::Size { width, height, max } => write!(
                f,
                "cannot render at {width} × {height}: each side must be between 1 and {max} pixels"
            ),
        }
    }
}

impl std::error::Error for HeadlessError {}

impl From<GpuError> for HeadlessError {
    fn from(error: GpuError) -> Self {
        Self::Gpu(error)
    }
}

impl From<RenderError> for HeadlessError {
    fn from(error: RenderError) -> Self {
        Self::Render(error)
    }
}

impl From<ReadbackError> for HeadlessError {
    fn from(error: ReadbackError) -> Self {
        Self::Readback(error)
    }
}

/// Renders frames offscreen and reads them back. Used by `opal-cli render`,
/// tests, and anything else that needs pixels without a window.
pub struct HeadlessRenderer {
    gpu: Gpu,
    cache: SlideCache,
    compositor: Compositor,
    beneath: crate::compositor::VideosBeneath,
    filters: Filters,
    /// Draw keys instead of pictures ([`Frame::key`]).
    key: bool,
}

/// The safe area a slide that draws itself keeps to, for placing the
/// video on its page.
fn room_of(slide: Option<&Arc<Slide>>) -> Option<opal_model::theme::SafeArea> {
    slide?.drawn.as_ref()?.room()
}

impl HeadlessRenderer {
    /// Sets up its own GPU device. Returns [`GpuError::NoAdapter`] on
    /// machines without a usable GPU.
    pub fn new() -> Result<Self, HeadlessError> {
        Self::with_gpu(Gpu::new()?, Pipeline::Gpu)
    }

    /// Uses an existing GPU context.
    pub fn with_gpu(gpu: Gpu, pipeline: Pipeline) -> Result<Self, HeadlessError> {
        let renderer = SlideRenderer::new(&gpu, pipeline)?;
        Ok(Self {
            cache: SlideCache::new(renderer, 64 << 20),
            compositor: Compositor::new(&gpu),
            beneath: crate::compositor::VideosBeneath::default(),
            filters: Filters::new(&gpu),
            gpu,
            key: false,
        })
    }

    /// Draws keys instead of pictures from now on (or pictures again): how
    /// much of each pixel the picture covers, white on black.
    pub fn set_key(&mut self, key: bool) {
        self.key = key;
    }

    /// The GPU in use.
    #[must_use]
    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// Makes the fonts in `data` (a TrueType or OpenType file) available to
    /// slides and returns their family names.
    pub fn register_font(&mut self, data: Vec<u8>) -> Vec<String> {
        self.cache.register_font(data)
    }

    /// Loads a theme's embedded font into `scope` and returns its family
    /// name.
    pub fn embed_font(
        &mut self,
        scope: crate::FontScope,
        data: Vec<u8>,
    ) -> Result<String, crate::FontError> {
        self.cache.embed_font(scope, data)
    }

    /// Runs `f` with the text layout engine, to fit or measure text and
    /// report the fonts it uses.
    pub fn text<R>(&mut self, f: impl FnOnce(&mut crate::text::TextLayout) -> R) -> R {
        self.cache.with_renderer(|renderer| f(renderer.text()))
    }

    /// Renders `slide` over black at `width` × `height`.
    pub fn render_slide(
        &mut self,
        slide: &Slide,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, HeadlessError> {
        let picture = Picture::still(Some(Arc::new(slide.clone())));
        self.render(&picture, None, width, height)
    }

    /// Renders a single slide at elapsed animation `time` (in seconds).
    pub fn render_slide_at(
        &mut self,
        slide: &Slide,
        time: f32,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, HeadlessError> {
        let picture = Picture::still(Some(Arc::new(slide.clone())));
        self.render_at(&picture, None, time, width, height)
    }

    /// Renders a slide straight to PNG bytes.
    pub fn render_slide_png(
        &mut self,
        slide: &Slide,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, HeadlessError> {
        Ok(self.render_slide(slide, width, height)?.to_png()?)
    }

    /// Renders any picture. `video`, if given, is the background of any
    /// side of the picture that has none of its own (as an output's video
    /// background is).
    pub fn render(
        &mut self,
        picture: &Picture,
        video: Option<&VideoFrames>,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, HeadlessError> {
        self.render_at(picture, video, 0.0, width, height)
    }

    /// Renders any picture at elapsed animation `time` (in seconds).
    pub fn render_at(
        &mut self,
        picture: &Picture,
        video: Option<&VideoFrames>,
        time: f32,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, HeadlessError> {
        self.check_size(width, height)?;
        let target = readable_target(&self.gpu.device, width, height);
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("headless frame"),
            });
        self.record_at(
            &mut encoder,
            picture,
            video,
            time,
            (&view, target.format()),
            (width, height),
        )?;
        let readback = Readback::record(&self.gpu.device, &mut encoder, &target);
        self.gpu
            .gate
            .submit(|| self.gpu.queue.submit([encoder.finish()]));
        Ok(readback.wait(&self.gpu.device)?)
    }

    /// Renders any picture with several videos playing behind it, each
    /// in its place: the last of `videos` over the ones before it.
    pub fn render_over(
        &mut self,
        picture: &Picture,
        videos: &[&VideoFrames],
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, HeadlessError> {
        let Some((top, rest)) = videos.split_last() else {
            return self.render(picture, None, width, height);
        };
        self.check_size(width, height)?;
        let room = room_of(picture.to.as_ref());
        let under = self
            .beneath
            .draw(&mut self.compositor, &self.gpu, rest, room, (width, height));
        let target = readable_target(&self.gpu.device, width, height);
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("headless frame"),
            });
        let fallback = match &under {
            Some(under) => BackgroundRef::VideoOver(top, under),
            None => BackgroundRef::Video(top, &NO_FILTERS),
        };
        self.record_with(
            &mut encoder,
            picture,
            Some(fallback),
            0.0,
            (&view, target.format()),
            (width, height),
        )?;
        let readback = Readback::record(&self.gpu.device, &mut encoder, &target);
        self.gpu
            .gate
            .submit(|| self.gpu.queue.submit([encoder.finish()]));
        Ok(readback.wait(&self.gpu.device)?)
    }

    /// Records `picture` into `target` (of `size`) without submitting, for
    /// timing many frames.
    pub fn record(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        picture: &Picture,
        video: Option<&VideoFrames>,
        target: (&wgpu::TextureView, wgpu::TextureFormat),
        (width, height): (u32, u32),
    ) -> Result<(), HeadlessError> {
        self.record_at(encoder, picture, video, 0.0, target, (width, height))
    }

    /// Records `picture` at elapsed animation `time` into `target` (of `size`)
    /// without submitting.
    pub fn record_at(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        picture: &Picture,
        video: Option<&VideoFrames>,
        time: f32,
        target: (&wgpu::TextureView, wgpu::TextureFormat),
        (width, height): (u32, u32),
    ) -> Result<(), HeadlessError> {
        let fallback = video.map(|video| BackgroundRef::Video(video, &NO_FILTERS));
        self.record_with(encoder, picture, fallback, time, target, (width, height))
    }

    /// Records `picture` with `fallback` behind any side that has no
    /// background of its own.
    fn record_with(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        picture: &Picture,
        fallback: Option<BackgroundRef<'_>>,
        time: f32,
        target: (&wgpu::TextureView, wgpu::TextureFormat),
        (width, height): (u32, u32),
    ) -> Result<(), HeadlessError> {
        let layer = |slide: &Option<Arc<Slide>>| -> Result<_, RenderError> {
            match slide {
                Some(slide) => self.cache.get(slide, width, height),
                None => Ok(None),
            }
        };
        let from = layer(&picture.from)?;
        let to = layer(&picture.to)?;
        let backdrop = |slide: &Option<Arc<Slide>>| -> Result<_, RenderError> {
            match slide {
                Some(slide) => self.cache.backdrop(slide, width, height),
                None => Ok(None),
            }
        };
        let from_backdrop = backdrop(&picture.from)?;
        let to_backdrop = backdrop(&picture.to)?;
        let from_gradient = picture
            .from
            .as_ref()
            .and_then(|s| s.animated_gradient.as_deref())
            .map(BackgroundRef::Gradient);
        let to_gradient = picture
            .to
            .as_ref()
            .and_then(|s| s.animated_gradient.as_deref())
            .map(BackgroundRef::Gradient);
        let footer_of = |slide: &Option<Arc<Slide>>| -> Result<_, RenderError> {
            match slide {
                Some(slide) => self.cache.footer(slide, width, height),
                None => Ok(None),
            }
        };
        let footer = footer_of(&picture.to)?;
        let from_footer = footer_of(&picture.from)?;
        let overlay = match &picture.overlay {
            Some(overlay) => overlay.layers(&self.cache, picture.overlay_age, width, height)?,
            None => crate::alert::OverlayLayers::default(),
        };
        let ticker =
            overlay
                .ticker
                .as_ref()
                .map(|(layer, band, left)| crate::compositor::TickerFrame {
                    layer,
                    band: *band,
                    left: *left,
                });
        self.compositor.draw(
            encoder,
            &Frame {
                from: Side {
                    layer: from.as_deref(),
                    background: background(picture.from_background.as_ref())
                        .or(from_gradient)
                        .or(from_backdrop.as_deref().map(BackgroundRef::Image))
                        .or(fallback),
                    room: room_of(picture.from.as_ref()),
                },
                to: Side {
                    layer: to.as_deref(),
                    background: background(picture.to_background.as_ref())
                        .or(to_gradient)
                        .or(to_backdrop.as_deref().map(BackgroundRef::Image))
                        .or(fallback),
                    room: room_of(picture.to.as_ref()),
                },
                footer: footer.as_deref(),
                from_footer: from_footer.as_deref(),
                mix: picture.mix,
                transition: picture.transition,
                black: picture.black,
                overlay: overlay.layer.as_deref(),
                overlay_words: overlay.words.as_deref(),
                overlay_shift: picture.overlay.as_ref().map_or(0.0, |o| o.shift),
                overlay_mix: picture.overlay_mix,
                ticker,
                key: self.key,
                alpha: false,
                time,
            },
            &[target],
            (width, height),
        );
        Ok(())
    }

    /// A layer holding `image`, for image backgrounds and filter tests.
    #[must_use]
    pub fn layer_from_image(&self, image: &RgbaImage) -> Layer {
        let layer = Layer::new(&self.gpu.device, image.width, image.height);
        self.gpu.queue.write_texture(
            layer.texture.as_image_copy(),
            &image.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width * 4),
                rows_per_image: None,
            },
            layer.texture.size(),
        );
        layer
    }

    /// `layer` with `chain` applied.
    pub fn filter(&self, layer: &Layer, chain: &FilterChain) -> Layer {
        self.filters.apply(&self.gpu.gate, layer, chain)
    }

    fn check_size(&self, width: u32, height: u32) -> Result<(), HeadlessError> {
        let max = self.gpu.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(HeadlessError::Size { width, height, max });
        }
        Ok(())
    }
}

fn background(background: Option<&crate::Background>) -> Option<BackgroundRef<'_>> {
    background.map(crate::Background::as_ref)
}
