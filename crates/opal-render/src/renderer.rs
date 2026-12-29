//! Draws slides into GPU textures with vello.

use std::fmt;
use std::sync::Arc;

use crate::gpu::SubmitGate;
use crate::pictures::{Pictures, Wanted};
use crate::slide::Slide;
use crate::text::TextLayout;

/// The format of slide layer textures. Straight alpha, non-linear sRGB
/// values (output rule 8).
pub const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Why a slide could not be drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderError(pub String);

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "slide rendering failed: {}", self.0)
    }
}

impl std::error::Error for RenderError {}

/// A drawn slide: a texture the size of the output it was drawn for.
#[derive(Clone, Debug)]
pub struct Layer {
    /// The texture.
    pub texture: wgpu::Texture,
    /// A view of the whole texture.
    pub view: wgpu::TextureView,
}

impl Layer {
    /// Creates an empty layer texture.
    #[must_use]
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("slide layer"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LAYER_FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self { texture, view }
    }

    /// The layer's size in pixels.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.texture.width(), self.texture.height())
    }
}

/// Which vello pipeline to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pipeline {
    /// vello's compute shaders on the GPU (the default; about 1.5 ms a slide).
    #[default]
    Gpu,
    /// vello's CPU pipeline: identical pixels at about nine times the cost,
    /// for GPUs that cannot run vello's shaders.
    Cpu,
}

/// Lays slides out and draws them into layer textures.
pub struct SlideRenderer {
    renderer: vello::Renderer,
    pipeline: Pipeline,
    /// The pictures `renderer` holds.
    pictures: Pictures,
    filters: crate::Filters,
    text: TextLayout,
    device: wgpu::Device,
    queue: wgpu::Queue,
    gate: Arc<SubmitGate>,
}

impl SlideRenderer {
    /// Creates the renderer on the shared device. vello submits work itself,
    /// so it goes through `gate`.
    pub fn new(gpu: &crate::Gpu, pipeline: Pipeline) -> Result<Self, RenderError> {
        Ok(Self {
            renderer: vello_renderer(&gpu.device, pipeline)?,
            pipeline,
            pictures: Pictures::new(),
            filters: crate::Filters::new(gpu),
            text: TextLayout::new(),
            device: gpu.device.clone(),
            queue: gpu.queue.clone(),
            gate: gpu.gate.clone(),
        })
    }

    /// The widest or tallest texture the GPU can hold, in pixels.
    #[must_use]
    pub fn max_texture_size(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    /// The text layout engine, for measuring slides.
    pub fn text(&mut self) -> &mut TextLayout {
        &mut self.text
    }

    /// Makes the fonts in `data` available to slides and returns their
    /// family names. See [`TextLayout::register_font`].
    pub fn register_font(&mut self, data: Vec<u8>) -> Vec<String> {
        self.text.register_font(data)
    }

    /// Loads a theme's embedded font into `scope`. See
    /// [`TextLayout::embed_font`].
    pub fn embed_font(
        &mut self,
        scope: crate::FontScope,
        data: Vec<u8>,
    ) -> Result<String, crate::FontError> {
        self.text.embed_font(scope, data)
    }

    /// Draws `slide` into a new layer of `width` × `height` pixels.
    pub fn render(&mut self, slide: &Slide, width: u32, height: u32) -> Result<Layer, RenderError> {
        let layer = Layer::new(&self.device, width, height);
        self.render_into(slide, &layer)?;
        Ok(layer)
    }

    /// Draws `slide` into a new layer and applies `filters` to it, once.
    pub fn render_filtered(
        &mut self,
        slide: &Slide,
        width: u32,
        height: u32,
        filters: &crate::FilterChain,
    ) -> Result<Layer, RenderError> {
        let layer = self.render(slide, width, height)?;
        if filters.is_empty() {
            return Ok(layer);
        }
        Ok(self.filters.apply(&self.gate, &layer, filters))
    }

    /// Draws `slide` into an existing layer, sized from the layer.
    pub fn render_into(&mut self, slide: &Slide, layer: &Layer) -> Result<(), RenderError> {
        let (width, height) = layer.size();
        let mut scene = self.text.scene(slide, width, height);
        keep_pictures(&mut scene);
        self.make_room(&scene)?;
        self.gate
            .submit(|| {
                self.renderer.render_to_texture(
                    &self.device,
                    &self.queue,
                    &scene,
                    &layer.view,
                    &vello::RenderParams {
                        base_color: vello::peniko::Color::TRANSPARENT,
                        width,
                        height,
                        antialiasing_method: vello::AaConfig::Area,
                    },
                )
            })
            .map_err(|error| RenderError(format!("vello: {error}")))
    }
}

impl SlideRenderer {
    /// Sees that every picture of `scene`, the next to be drawn, will be.
    ///
    /// vello leaves out a picture it finds no room for among those it holds
    /// from earlier scenes (see [`Pictures`]). When that would happen, and
    /// starting afresh avoids it, vello is started afresh.
    fn make_room(&mut self, scene: &vello::Scene) -> Result<(), RenderError> {
        use vello::low_level::vello_encoding::Patch;

        let wanted: Vec<Wanted> = scene
            .encoding()
            .resources
            .patches
            .iter()
            .filter_map(|patch| match patch {
                Patch::Image { image, .. } => Some(Wanted {
                    id: image.data.id(),
                    width: image.width,
                    height: image.height,
                }),
                _ => None,
            })
            .collect();
        if !self.pictures.has_room(&wanted) && Pictures::new().has_room(&wanted) {
            self.renderer = vello_renderer(&self.device, self.pipeline)?;
            self.pictures = Pictures::new();
        }
        self.pictures.take(&wanted);
        Ok(())
    }
}

fn vello_renderer(
    device: &wgpu::Device,
    pipeline: Pipeline,
) -> Result<vello::Renderer, RenderError> {
    vello::Renderer::new(
        device,
        vello::RendererOptions {
            use_cpu: pipeline == Pipeline::Cpu,
            antialiasing_support: vello::AaSupport::area_only(),
            num_init_threads: None,
            pipeline_cache: None,
        },
    )
    .map_err(|error| RenderError(format!("vello: {error}")))
}

/// Keeps the renderer's pictures for the next scene that draws them.
///
/// vello keeps the pictures it has drawn in one texture between scenes and
/// uploads each only once. A scene with no text, gradient or picture (an
/// empty one, such as a footer turned off, or a plain colour) is drawn
/// without that texture: vello swaps it for an empty one, but still
/// believes the pictures are uploaded, so from then on they draw as
/// nothing. A clear gradient over one pixel draws nothing, but gives every
/// scene something for vello to resolve, so the texture stays. (An empty
/// shape is left out of the scene, so it has to cover a pixel.)
fn keep_pictures(scene: &mut vello::Scene) {
    use vello::kurbo::{Affine, Point, Rect};
    use vello::peniko::{Color, Fill, Gradient};

    if !scene.encoding().resources.patches.is_empty() {
        return;
    }
    let clear = Gradient::new_linear(Point::ZERO, Point::new(1.0, 0.0))
        .with_stops([Color::TRANSPARENT, Color::TRANSPARENT]);
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        &clear,
        None,
        &Rect::new(0.0, 0.0, 1.0, 1.0),
    );
}
