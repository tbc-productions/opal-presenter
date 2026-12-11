//! Filters for layer textures: blur, brightness, contrast, saturation,
//! tint, greyscale and vignette, chained in order.
//!
//! A chain is applied once, when a layer is drawn and cached
//! ([`crate::SlideCache::get_filtered`], [`Filters::apply`]), never every
//! frame. Video backgrounds take the cheap steps (everything but blur) in
//! the compositor's shader every frame instead.
//!
//! - Consecutive colour steps fold into one affine colour matrix, so any
//!   number of them costs one pass. They work on non-linear sRGB values, as
//!   the rest of the compositor does.
//! - Blur is a separable Gaussian whose radius is a fraction of the output
//!   height, so it looks the same at every resolution. It blurs in linear
//!   light with premultiplied alpha (so bright edges do not darken and
//!   transparent edges do not fringe), at a reduced size when the radius is
//!   large, so its cost stays small at 4K.

use std::hash::{Hash, Hasher};

use crate::renderer::{LAYER_FORMAT, Layer};
use crate::slide::Rgba;

/// One step of a filter chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Filter {
    /// Gaussian blur. `radius` is the standard deviation as a fraction of
    /// the output height (0.01 is about 11 pixels at 1080p).
    Blur {
        /// Standard deviation, as a fraction of the output height.
        radius: f32,
    },
    /// Multiplies every channel: 1 leaves it, 0 is black, 1.5 is brighter.
    Brightness(f32),
    /// Spreads values from mid-grey: 1 leaves it, 0 is flat grey.
    Contrast(f32),
    /// 1 leaves it, 0 is grey, above 1 is more vivid.
    Saturation(f32),
    /// Multiplies by `colour`, by `amount` (0 to 1).
    Tint {
        /// The tint colour (alpha is ignored).
        colour: Rgba,
        /// How much of it, 0 to 1.
        amount: f32,
    },
    /// Removes colour, by `amount` (0 to 1).
    Greyscale(f32),
    /// Darkens towards the corners.
    Vignette {
        /// How dark the corners get, 0 to 1.
        amount: f32,
        /// Where darkening starts, from the centre (0) to the corners (1).
        size: f32,
    },
    /// Adds fine film grain, by `amount` (0 none to 1 full).
    Noise(f32),
}

impl Filter {
    /// True for steps the compositor can apply to video every frame.
    #[must_use]
    pub fn is_cheap(&self) -> bool {
        !matches!(self, Self::Blur { .. })
    }
}

/// Filters applied in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilterChain(pub Vec<Filter>);

impl Eq for FilterChain {}

impl Hash for FilterChain {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for filter in &self.0 {
            let bits = |values: &[f32], state: &mut H| {
                for value in values {
                    value.to_bits().hash(state);
                }
            };
            match filter {
                Filter::Blur { radius } => {
                    0_u8.hash(state);
                    bits(&[*radius], state);
                }
                Filter::Brightness(v) => {
                    1_u8.hash(state);
                    bits(&[*v], state);
                }
                Filter::Contrast(v) => {
                    2_u8.hash(state);
                    bits(&[*v], state);
                }
                Filter::Saturation(v) => {
                    3_u8.hash(state);
                    bits(&[*v], state);
                }
                Filter::Tint { colour, amount } => {
                    4_u8.hash(state);
                    colour.hash(state);
                    bits(&[*amount], state);
                }
                Filter::Greyscale(v) => {
                    5_u8.hash(state);
                    bits(&[*v], state);
                }
                Filter::Vignette { amount, size } => {
                    6_u8.hash(state);
                    bits(&[*amount, *size], state);
                }
                Filter::Noise(v) => {
                    7_u8.hash(state);
                    bits(&[*v], state);
                }
            }
        }
    }
}

impl FilterChain {
    /// No filters.
    #[must_use]
    pub fn none() -> Self {
        Self(Vec::new())
    }

    /// True if there is nothing to do.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The chain as passes: blurs, and colour steps folded together.
    pub(crate) fn passes(&self) -> Vec<Pass> {
        let mut passes = Vec::new();
        let mut colour = ColourStep::IDENTITY;
        let mut pending = false;
        for filter in &self.0 {
            match *filter {
                Filter::Blur { radius } => {
                    if pending {
                        passes.push(Pass::Colour(colour));
                        colour = ColourStep::IDENTITY;
                        pending = false;
                    }
                    if radius > 0.0 {
                        passes.push(Pass::Blur(radius));
                    }
                }
                Filter::Vignette { amount, size } => {
                    // Vignette darkens after the colour matrix; a colour step
                    // after it starts a new pass.
                    if colour.vignette[0] > 0.0 || colour.noise > 0.0 {
                        passes.push(Pass::Colour(colour));
                        colour = ColourStep::IDENTITY;
                    }
                    colour.vignette = [amount.clamp(0.0, 1.0), size.clamp(0.0, 0.99)];
                    pending = true;
                }
                Filter::Noise(amount) => {
                    if colour.noise > 0.0 {
                        passes.push(Pass::Colour(colour));
                        colour = ColourStep::IDENTITY;
                    }
                    colour.noise = amount.clamp(0.0, 1.0);
                    pending = true;
                }
                other => {
                    if colour.vignette[0] > 0.0 || colour.noise > 0.0 {
                        passes.push(Pass::Colour(colour));
                        colour = ColourStep::IDENTITY;
                    }
                    colour.matrix = Affine3::of(&other).then(&colour.matrix);
                    pending = true;
                }
            }
        }
        if pending {
            passes.push(Pass::Colour(colour));
        }
        passes
    }

    /// The cheap steps as one colour step, for video and animated gradients:
    /// every step but blur. Only the last vignette and noise count.
    pub(crate) fn cheap_step(&self) -> ColourStep {
        let mut step = ColourStep::IDENTITY;
        for filter in self.0.iter().filter(|f| f.is_cheap()) {
            match *filter {
                Filter::Vignette { amount, size } => {
                    step.vignette = [amount.clamp(0.0, 1.0), size.clamp(0.0, 0.99)];
                }
                Filter::Noise(amount) => {
                    step.noise = amount.clamp(0.0, 1.0);
                }
                _ => {
                    step.matrix = Affine3::of(filter).then(&step.matrix);
                }
            }
        }
        step
    }
}

/// An affine colour transform on RGB: `out = m · rgb + offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Affine3 {
    /// Rows of the matrix.
    pub(crate) m: [[f32; 3]; 3],
    pub(crate) offset: [f32; 3],
}

/// Rec. 709 luma weights.
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

impl Affine3 {
    const IDENTITY: Self = Self {
        m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        offset: [0.0; 3],
    };

    fn scale(s: [f32; 3]) -> Self {
        Self {
            m: [[s[0], 0.0, 0.0], [0.0, s[1], 0.0], [0.0, 0.0, s[2]]],
            offset: [0.0; 3],
        }
    }

    fn saturation(s: f32) -> Self {
        let mut m = [[0.0; 3]; 3];
        for (row, out) in m.iter_mut().enumerate() {
            for (col, value) in out.iter_mut().enumerate() {
                *value = LUMA[col] * (1.0 - s) + if row == col { s } else { 0.0 };
            }
        }
        Self {
            m,
            offset: [0.0; 3],
        }
    }

    fn of(filter: &Filter) -> Self {
        match *filter {
            Filter::Brightness(b) => Self::scale([b.max(0.0); 3]),
            Filter::Contrast(c) => {
                let c = c.max(0.0);
                Self {
                    offset: [0.5 * (1.0 - c); 3],
                    ..Self::scale([c; 3])
                }
            }
            Filter::Saturation(s) => Self::saturation(s.max(0.0)),
            Filter::Greyscale(g) => Self::saturation(1.0 - g.clamp(0.0, 1.0)),
            Filter::Tint { colour, amount } => {
                let a = amount.clamp(0.0, 1.0);
                let c = colour.0.map(|v| f32::from(v) / 255.0);
                Self::scale([1.0 - a + a * c[0], 1.0 - a + a * c[1], 1.0 - a + a * c[2]])
            }
            Filter::Blur { .. } | Filter::Vignette { .. } | Filter::Noise(_) => Self::IDENTITY,
        }
    }

    /// `self` applied after `before`.
    fn then(&self, before: &Self) -> Self {
        let mut m = [[0.0; 3]; 3];
        let mut offset = self.offset;
        for row in 0..3 {
            for col in 0..3 {
                m[row][col] = (0..3).map(|k| self.m[row][k] * before.m[k][col]).sum();
            }
            offset[row] += (0..3)
                .map(|k| self.m[row][k] * before.offset[k])
                .sum::<f32>();
        }
        Self { m, offset }
    }

    /// Applies the transform to one colour, for tests.
    #[cfg(test)]
    fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut out = self.offset;
        for (row, value) in out.iter_mut().enumerate() {
            *value += (0..3).map(|k| self.m[row][k] * rgb[k]).sum::<f32>();
        }
        out
    }

    /// As a WGSL `mat4x4` (column-major) and offset.
    pub(crate) fn to_gpu(self) -> ([[f32; 4]; 4], [f32; 4]) {
        let mut columns = [[0.0; 4]; 4];
        for (col, column) in columns.iter_mut().enumerate().take(3) {
            for row in 0..3 {
                column[row] = self.m[row][col];
            }
        }
        columns[3][3] = 1.0;
        (
            columns,
            [self.offset[0], self.offset[1], self.offset[2], 0.0],
        )
    }
}

/// Colour steps folded together: a matrix, a vignette, then film grain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ColourStep {
    pub(crate) matrix: Affine3,
    /// Amount and size; amount 0 is none.
    pub(crate) vignette: [f32; 2],
    /// Film grain amount, 0 to 1; 0 is none.
    pub(crate) noise: f32,
}

impl ColourStep {
    pub(crate) const IDENTITY: Self = Self {
        matrix: Affine3::IDENTITY,
        vignette: [0.0, 0.0],
        noise: 0.0,
    };
}

/// One GPU pass of a chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pass {
    Blur(f32),
    Colour(ColourStep),
}

/// The vignette and film grain helpers, shared with the compositor's shader.
pub(crate) const VIGNETTE_WGSL: &str = r"
fn vignette(uv: vec2<f32>, aspect: f32, amount: f32, size: f32) -> f32 {
    let d = length((uv - vec2<f32>(0.5)) * vec2<f32>(aspect, 1.0))
        / length(vec2<f32>(aspect, 1.0) * 0.5);
    return 1.0 - amount * smoothstep(size, 1.0, d);
}

fn grain(pos: vec2<f32>, amount: f32) -> f32 {
    if amount <= 0.0 {
        return 0.0;
    }
    let p = floor(pos);
    let h = fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453);
    return (h - 0.5) * amount * 0.35;
}
";

const SHADER: &str = r"
struct Params {
    matrix: mat4x4<f32>,
    offset: vec4<f32>,
    // x: vignette amount, y: vignette size, z: aspect, w: 1 if the source
    // is linear premultiplied (a blur result), 0 if straight sRGB.
    misc: vec4<f32>,
    // Blur: xy step between taps in source uv, z: sigma in taps, w: taps
    // each side.
    blur: vec4<f32>,
};

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var src: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    let q = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: VsOut;
    out.pos = vec4<f32>(q * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2<f32>(q.x, 1.0 - q.y);
    return out;
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let c1 = max(c, vec3<f32>(0.0));
    return select(1.055 * pow(c1, vec3<f32>(1.0 / 2.4)) - 0.055, c1 * 12.92, c1 <= vec3<f32>(0.0031308));
}

// A source texel as linear light, premultiplied.
fn linear_premul(uv: vec2<f32>) -> vec4<f32> {
    let s = textureSampleLevel(src, samp, uv, 0.0);
    if p.misc.w > 0.5 {
        return s;
    }
    return vec4<f32>(to_linear(s.rgb) * s.a, s.a);
}

@fragment
fn blur(in: VsOut) -> @location(0) vec4<f32> {
    let sigma = p.blur.z;
    let taps = i32(p.blur.w);
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    for (var k = -taps; k <= taps; k = k + 1) {
        let x = f32(k);
        let w = exp(-x * x / (2.0 * sigma * sigma));
        sum = sum + linear_premul(in.uv + p.blur.xy * x) * w;
        weight = weight + w;
    }
    return sum / weight;
}
";

const COLOUR_SHADER: &str = r"
@fragment
fn colour(in: VsOut) -> @location(0) vec4<f32> {
    var c: vec4<f32>;
    let s = textureSampleLevel(src, samp, in.uv, 0.0);
    if p.misc.w > 0.5 {
        // Linear premultiplied, from a blur: back to straight sRGB.
        let a = s.a;
        let rgb = select(vec3<f32>(0.0), s.rgb / max(a, 1e-6), a > 0.0);
        c = vec4<f32>(to_srgb(rgb), a);
    } else {
        c = s;
    }
    var rgb = (p.matrix * vec4<f32>(c.rgb, 1.0)).rgb + p.offset.rgb;
    rgb = rgb * vignette(in.uv, p.misc.z, p.misc.x, p.misc.y);
    rgb = rgb + vec3<f32>(grain(in.pos.xy, p.offset.w));
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), c.a);
}
";

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    matrix: [[f32; 4]; 4],
    offset: [f32; 4],
    misc: [f32; 4],
    blur: [f32; 4],
}

/// The blur's working format: linear light needs more than 8 bits.
const WORK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The most taps each side of a blur pass; larger radii work at a reduced
/// size instead.
const MAX_SIGMA_TAPS: f32 = 4.0;

/// Applies filter chains on the GPU. Keep one per thread that draws
/// layers; it owns its pipelines.
pub struct Filters {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    blur: wgpu::RenderPipeline,
    colour: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
}

impl Filters {
    /// Creates the filter pipelines on the shared device.
    #[must_use]
    pub fn new(gpu: &crate::Gpu) -> Self {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("filters"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{SHADER}\n{VIGNETTE_WGSL}\n{COLOUR_SHADER}").into(),
            ),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("filters"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("filters"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            blur: pipeline("blur", WORK_FORMAT),
            colour: pipeline("colour", LAYER_FORMAT),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("filters"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                ..Default::default()
            }),
            layout,
            device: device.clone(),
            queue: gpu.queue.clone(),
        }
    }

    /// Records `chain` applied to `source` into `encoder` and returns the
    /// filtered layer (the source itself if the chain is empty). Radii are
    /// relative to the source's height.
    pub fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        source: &Layer,
        chain: &FilterChain,
    ) -> Layer {
        let passes = chain.passes();
        if passes.is_empty() {
            return source.clone();
        }
        let (width, height) = source.size();
        let aspect = width as f32 / height.max(1) as f32;
        // The texture the next pass reads, and whether it holds linear
        // premultiplied values (a blur's output) rather than straight sRGB.
        let mut current: (wgpu::TextureView, bool) = (source.view.clone(), false);
        let mut out = None;
        let count = passes.len();
        for (index, pass) in passes.iter().enumerate() {
            let last = index + 1 == count;
            match *pass {
                Pass::Blur(radius) => {
                    let sigma = radius * height as f32;
                    let mut scale = 1_u32;
                    while sigma / scale as f32 > MAX_SIGMA_TAPS && scale < 64 {
                        scale *= 2;
                    }
                    let (w, h) = (width.div_ceil(scale).max(1), height.div_ceil(scale).max(1));
                    let sigma_taps = (sigma / scale as f32).max(0.5);
                    let taps = (sigma_taps * 3.0).ceil();
                    let horizontal = work_texture(&self.device, w, h);
                    self.draw(
                        encoder,
                        &self.blur,
                        &current.0,
                        &horizontal,
                        &Params {
                            matrix: identity4(),
                            offset: [0.0; 4],
                            misc: [0.0, 0.0, aspect, f32::from(u8::from(current.1))],
                            blur: [1.0 / w as f32, 0.0, sigma_taps, taps],
                        },
                    );
                    let vertical = work_texture(&self.device, w, h);
                    self.draw(
                        encoder,
                        &self.blur,
                        &horizontal,
                        &vertical,
                        &Params {
                            matrix: identity4(),
                            offset: [0.0; 4],
                            misc: [0.0, 0.0, aspect, 1.0],
                            blur: [0.0, 1.0 / h as f32, sigma_taps, taps],
                        },
                    );
                    current = (vertical, true);
                    if last {
                        // Back to a layer: straight sRGB at full size.
                        let layer = Layer::new(&self.device, width, height);
                        self.colour_pass(encoder, &current, &layer, ColourStep::IDENTITY, aspect);
                        out = Some(layer);
                    }
                }
                Pass::Colour(step) => {
                    let layer = Layer::new(&self.device, width, height);
                    self.colour_pass(encoder, &current, &layer, step, aspect);
                    current = (layer.view.clone(), false);
                    out = Some(layer);
                }
            }
        }
        out.unwrap_or_else(|| source.clone())
    }

    /// Applies `chain` to `source` now and returns the filtered layer. The
    /// work is submitted through `gate`.
    pub fn apply(&self, gate: &crate::SubmitGate, source: &Layer, chain: &FilterChain) -> Layer {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("filters"),
            });
        let layer = self.record(&mut encoder, source, chain);
        gate.submit(|| self.queue.submit([encoder.finish()]));
        layer
    }

    fn colour_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        source: &(wgpu::TextureView, bool),
        target: &Layer,
        step: ColourStep,
        aspect: f32,
    ) {
        let (matrix, mut offset) = step.matrix.to_gpu();
        offset[3] = step.noise;
        self.draw(
            encoder,
            &self.colour,
            &source.0,
            &target.view,
            &Params {
                matrix,
                offset,
                misc: [
                    step.vignette[0],
                    step.vignette[1],
                    aspect,
                    f32::from(u8::from(source.1)),
                ],
                blur: [0.0; 4],
            },
        );
    }

    fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        source: &wgpu::TextureView,
        target: &wgpu::TextureView,
        params: &Params,
    ) {
        use wgpu::util::DeviceExt as _;
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("filter params"),
                contents: bytemuck::bytes_of(params),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("filters"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(source),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("filter"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn identity4() -> [[f32; 4]; 4] {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn work_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("blur"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: WORK_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    #[test]
    fn colour_steps_fold_into_one_pass() {
        let chain = FilterChain(vec![
            Filter::Brightness(1.2),
            Filter::Contrast(0.8),
            Filter::Saturation(0.5),
            Filter::Tint {
                colour: Rgba([255, 128, 0, 255]),
                amount: 0.5,
            },
        ]);
        let passes = chain.passes();
        assert_eq!(passes.len(), 1);
        let Pass::Colour(step) = passes[0] else {
            panic!("{passes:?}")
        };
        // Same as applying each in turn.
        let rgb = [0.3, 0.6, 0.9];
        let mut expected = rgb;
        for filter in &chain.0 {
            expected = Affine3::of(filter).apply(expected);
        }
        assert!(close(step.matrix.apply(rgb), expected));
    }

    #[test]
    fn each_colour_step_does_what_it_says() {
        let grey = Affine3::of(&Filter::Greyscale(1.0)).apply([1.0, 0.0, 0.0]);
        assert!(close(grey, [LUMA[0]; 3]), "{grey:?}");
        let flat = Affine3::of(&Filter::Contrast(0.0)).apply([0.9, 0.1, 0.4]);
        assert!(close(flat, [0.5; 3]));
        let dark = Affine3::of(&Filter::Brightness(0.5)).apply([0.8, 0.4, 0.2]);
        assert!(close(dark, [0.4, 0.2, 0.1]));
        let tinted = Affine3::of(&Filter::Tint {
            colour: Rgba([255, 0, 0, 255]),
            amount: 1.0,
        })
        .apply([0.5, 0.5, 0.5]);
        assert!(close(tinted, [0.5, 0.0, 0.0]));
        let same = Affine3::of(&Filter::Saturation(1.0)).apply([0.2, 0.5, 0.7]);
        assert!(close(same, [0.2, 0.5, 0.7]));
    }

    #[test]
    fn blur_and_vignette_split_passes() {
        let chain = FilterChain(vec![
            Filter::Greyscale(1.0),
            Filter::Blur { radius: 0.01 },
            Filter::Vignette {
                amount: 0.5,
                size: 0.4,
            },
            Filter::Brightness(1.1),
        ]);
        let passes = chain.passes();
        assert!(matches!(passes[0], Pass::Colour(_)));
        assert!(matches!(passes[1], Pass::Blur(_)));
        assert!(matches!(passes[2], Pass::Colour(s) if s.vignette[0] > 0.0));
        assert!(matches!(passes[3], Pass::Colour(s) if s.vignette[0] == 0.0));
        // Video takes everything but the blur.
        let cheap = chain.cheap_step();
        assert!(cheap.vignette[0] > 0.0);
        assert_eq!(FilterChain::none().passes(), []);
    }
}
