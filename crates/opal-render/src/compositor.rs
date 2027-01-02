//! The wgpu compositor: one pass per frame that puts each side's background
//! (a colour, video converted from NV12, or a still image) under its slide
//! layer, runs the transition between the two sides, then fades the lot to
//! black.
//!
//! **Transitions are a registry.** The shader is a common prelude, one small
//! WGSL function per transition, and a common ending. A transition's
//! function is `transition(uv, p) -> vec4<f32>`: it returns premultiplied
//! colour at `uv` for progress `p`, using `from_at(uv)` and `to_at(uv)`,
//! which give each side's picture (transparent outside the screen). Adding
//! a transition is a [`TransitionKind`] variant and an entry in
//! [`shader_for`]. Pipelines are built the first time each is used.
//!
//! **Footers stay still.** A slide whose theme leaves its footer out of
//! transitions has the footer drawn as a layer of its own, which goes over
//! the transition's result: the footers do not move, but the old one fades
//! into the new one over the transition's time (a footer that stays the same
//! does not change at all).
//!
//! **Shared backgrounds stay still.** When both sides have the same
//! background (the same video, image or colour) the transition runs on the
//! slide layers only and the background is drawn under the result, so a
//! looping video carries on through a slide change without a flash. When
//! the backgrounds differ (a new item), each side's background travels with
//! it.
//!
//! Blending happens on non-linear sRGB values, so targets should
//! use a non-sRGB format such as `Bgra8Unorm` or `Rgba8Unorm`.

use crate::filter::{ColourStep, FilterChain, VIGNETTE_WGSL};
use crate::renderer::Layer;
use crate::slide::{AnimatedGradient, GradientEffect, MAX_GRADIENT_STOPS, Rgba};
use crate::transition::{Axis, Direction, RevealShape, Transition, TransitionKind};
use crate::video::{Nv12Textures, VideoFrames};

const PRELUDE: &str = r"
struct Side {
    // Cheap filters for video and animated gradients: a colour matrix and offset, then a vignette.
    matrix: mat4x4<f32>,
    offset: vec4<f32>,
    // Video crop: xy scale, zw offset.
    crop: vec4<f32>,
    // Flat colour, straight alpha (also backdrop colour behind video / gradient).
    colour: vec4<f32>,
    // x: vignette amount, y: vignette size.
    vignette: vec4<f32>,
    // x: 0 none, 1 colour, 2 video, 3 image, 4 animated gradient.
    // y: 1 when the image shows around a video in a box.
    kind: vec4<f32>,
    // Animated gradient: x (0 linear, 1 radial), y (1 wave, 2 flow, 3 swirl, 4 pulse),
    // z (linear angle in radians, or radial radius), w (cycle duration in seconds).
    grad_params: vec4<f32>,
    // Animated gradient: xy radial centre (0..1), z stop count (2..8), w opacity (0..1).
    grad_meta: vec4<f32>,
    // Up to 8 gradient colour stops (straight RGBA 0..1) and their positions (0..1).
    grad_colours: array<vec4<f32>, 8>,
    grad_stops: array<vec4<f32>, 2>,
};

struct Uniforms {
    side_a: Side,
    side_b: Side,
    // x: progress, y: black, z: 1 if the background is shared, w: aspect.
    state: vec4<f32>,
    // See `TransitionShader::params`.
    params: vec4<f32>,
    // xy: the target's size in pixels, z: the overlay's mix, w: 1 for a key
    // output.
    size: vec4<f32>,
    // An alert's scrolling words: the band they show in, in pixels (left,
    // top, right, bottom); then their left edge, width and height in
    // pixels, and w 1 when there are any.
    ticker_band: vec4<f32>,
    ticker: vec4<f32>,
    // An alert coming and going: x how far its band is moved off (in uv,
    // up or down), y how much of the band shows, z how much of its still
    // words show.
    overlay_motion: vec4<f32>,
    // x: elapsed seconds for animated backgrounds.
    time: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var from_y: texture_2d<f32>;
@group(0) @binding(3) var from_uv: texture_2d<f32>;
@group(0) @binding(4) var from_image: texture_2d<f32>;
@group(0) @binding(5) var to_y: texture_2d<f32>;
@group(0) @binding(6) var to_uv: texture_2d<f32>;
@group(0) @binding(7) var to_image: texture_2d<f32>;
@group(0) @binding(8) var from_layer: texture_2d<f32>;
@group(0) @binding(9) var to_layer: texture_2d<f32>;
@group(0) @binding(10) var overlay_layer: texture_2d<f32>;
@group(0) @binding(11) var ticker_layer: texture_2d<f32>;
@group(0) @binding(12) var footer_layer: texture_2d<f32>;
@group(0) @binding(13) var words_layer: texture_2d<f32>;
@group(0) @binding(14) var from_footer_layer: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    // One triangle that covers the whole target.
    let q = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: VsOut;
    out.pos = vec4<f32>(q * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2<f32>(q.x, 1.0 - q.y);
    return out;
}

fn premul(c: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(c.rgb * c.a, c.a);
}

fn mod289_3(x: vec3<f32>) -> vec3<f32> { return x - floor(x * (1.0 / 289.0)) * 289.0; }
fn mod289_4(x: vec4<f32>) -> vec4<f32> { return x - floor(x * (1.0 / 289.0)) * 289.0; }
fn permute4(x: vec4<f32>) -> vec4<f32> { return mod289_4(((x * 34.0) + 1.0) * x); }
fn taylor_inv_sqrt4(r: vec4<f32>) -> vec4<f32> { return 1.79284291400159 - 0.85373472095314 * r; }

fn snoise3(v: vec3<f32>) -> f32 {
    let C = vec2<f32>(1.0 / 6.0, 1.0 / 3.0);
    let D = vec4<f32>(0.0, 0.5, 1.0, 2.0);
    var i = floor(v + dot(v, C.yyy));
    let x0 = v - i + dot(i, C.xxx);
    let g = step(x0.yzx, x0.xyz);
    let l = vec3<f32>(1.0) - g;
    let i1 = min(g.xyz, l.zxy);
    let i2 = max(g.xyz, l.zxy);
    let x1 = x0 - i1 + C.xxx;
    let x2 = x0 - i2 + C.yyy;
    let x3 = x0 - D.yyy;
    i = mod289_3(i);
    let p = permute4(permute4(permute4(
        i.z + vec4<f32>(0.0, i1.z, i2.z, 1.0))
        + i.y + vec4<f32>(0.0, i1.y, i2.y, 1.0))
        + i.x + vec4<f32>(0.0, i1.x, i2.x, 1.0));
    let n_ = 0.142857142857;
    let ns = n_ * D.wyz - D.xzx;
    let j = p - 49.0 * floor(p * ns.z * ns.z);
    let x_ = floor(j * ns.z);
    let y_ = floor(j - 7.0 * x_);
    let x = x_ * ns.x + ns.yyyy;
    let y = y_ * ns.x + ns.yyyy;
    let h = vec4<f32>(1.0) - abs(x) - abs(y);
    let b0 = vec4<f32>(x.xy, y.xy);
    let b1 = vec4<f32>(x.zw, y.zw);
    let s0 = floor(b0) * 2.0 + 1.0;
    let s1 = floor(b1) * 2.0 + 1.0;
    let sh = -step(h, vec4<f32>(0.0));
    let a0 = b0.xzyw + s0.xzyw * sh.xxyy;
    let a1 = b1.xzyw + s1.xzyw * sh.zzww;
    var p0 = vec3<f32>(a0.xy, h.x);
    var p1 = vec3<f32>(a0.zw, h.y);
    var p2 = vec3<f32>(a1.xy, h.z);
    var p3 = vec3<f32>(a1.zw, h.w);
    let norm = taylor_inv_sqrt4(vec4<f32>(dot(p0, p0), dot(p1, p1), dot(p2, p2), dot(p3, p3)));
    p0 = p0 * norm.x;
    p1 = p1 * norm.y;
    p2 = p2 * norm.z;
    p3 = p3 * norm.w;
    var m = max(vec4<f32>(0.6) - vec4<f32>(dot(x0, x0), dot(x1, x1), dot(x2, x2), dot(x3, x3)), vec4<f32>(0.0));
    m = m * m;
    return 42.0 * dot(m * m, vec4<f32>(dot(p0, x0), dot(p1, x1), dot(p2, x2), dot(p3, x3)));
}

fn stop_at(s: Side, i: u32) -> f32 {
    let v = s.grad_stops[i >> 2u];
    let lane = i & 3u;
    if lane == 0u { return v.x; }
    if lane == 1u { return v.y; }
    if lane == 2u { return v.z; }
    return v.w;
}

fn sample_gradient(s: Side, t_in: f32) -> vec4<f32> {
    let t = clamp(t_in, 0.0, 1.0);
    let count = clamp(u32(s.grad_meta.z + 0.5), 2u, 8u);
    var prev_at = stop_at(s, 0u);
    var prev_col = s.grad_colours[0u];
    if t <= prev_at {
        return prev_col;
    }
    for (var i = 1u; i < 8u; i = i + 1u) {
        if i >= count {
            break;
        }
        let next_at = stop_at(s, i);
        let next_col = s.grad_colours[i];
        if t <= next_at {
            let span = max(next_at - prev_at, 0.0001);
            return mix(prev_col, next_col, clamp((t - prev_at) / span, 0.0, 1.0));
        }
        prev_at = next_at;
        prev_col = next_col;
    }
    return prev_col;
}

fn linear_coord(p: vec2<f32>, aspect: f32, angle: f32) -> f32 {
    let dir = vec2<f32>(sin(angle), -cos(angle));
    let half = 0.5 * (aspect * abs(dir.x) + abs(dir.y));
    return dot(p, dir) / (2.0 * max(half, 0.0001)) + 0.5;
}

fn radial_coord(p: vec2<f32>, aspect: f32, centre: vec2<f32>, radius: f32) -> f32 {
    let c = vec2<f32>((centre.x - 0.5) * aspect, centre.y - 0.5);
    let far_x = max(centre.x, 1.0 - centre.x) * aspect;
    let far_y = max(centre.y, 1.0 - centre.y);
    let r = max(radius * length(vec2<f32>(far_x, far_y)), 0.0001);
    return length(p - c) / r;
}

fn animated_gradient(s: Side, uv: vec2<f32>) -> vec4<f32> {
    let aspect = max(u.state.w, 0.1);
    let radial = s.grad_params.x > 0.5;
    let effect = s.grad_params.y;
    let duration = max(s.grad_params.w, 0.1);
    let ph = fract(u.time.x / duration);
    let tau = 6.2831853 * ph;
    let p = vec2<f32>((uv.x - 0.5) * aspect, uv.y - 0.5);

    var t = 0.0;
    var sheen = 0.0;

    if effect < 1.5 {
        // Wave: silky undulating waves with soft luminous depth.
        let base_t = select(
            linear_coord(p, aspect, s.grad_params.z),
            radial_coord(p, aspect, s.grad_meta.xy, s.grad_params.z),
            radial,
        );
        let c1 = vec3<f32>(cos(tau), sin(tau), sin(tau + 1.0472)) * 0.55;
        let c2 = vec3<f32>(cos(tau + 2.0944), sin(tau + 2.0944), cos(tau + 0.7)) * 0.42;
        let w1 = snoise3(vec3<f32>(p * 1.35, 0.0) + c1);
        let w2 = snoise3(vec3<f32>(p * 2.35 + vec2<f32>(w1 * 0.45, -w1 * 0.35), 2.7) + c2);
        let wave = w1 * 0.65 + w2 * 0.35;
        t = clamp(base_t + wave * 0.38, 0.0, 1.0);
        sheen = clamp(wave * 0.075, -0.06, 0.08);
    } else if effect < 2.5 {
        // Flow: fluid domain-warped colour currents flowing seamlessly.
        let base_t = select(
            linear_coord(p, aspect, s.grad_params.z),
            radial_coord(p, aspect, s.grad_meta.xy, s.grad_params.z),
            radial,
        );
        let c1 = vec3<f32>(cos(tau), sin(tau), cos(tau + 1.2)) * 0.50;
        let qx = snoise3(vec3<f32>(p * 1.35, 1.1) + c1);
        let qy = snoise3(vec3<f32>(p * 1.35 + vec2<f32>(3.7, 1.9), 4.3) + c1);
        let warp = snoise3(vec3<f32>(p * 1.6 + vec2<f32>(qx, qy) * 0.65, 2.3) + c1 * 0.7);
        let flowed = base_t * 0.5 - ph + warp * 0.18;
        t = 1.0 - abs(fract(flowed) * 2.0 - 1.0);
        sheen = clamp(warp * 0.05, -0.04, 0.05);
    } else if effect < 3.5 {
        // Swirl: slow organic curl eddies gently folding the colours together.
        let dist = length(p);
        let c1 = vec3<f32>(cos(tau), sin(tau), sin(tau + 1.5)) * 0.50;
        let n1 = snoise3(vec3<f32>(p * 1.45, 0.5) + c1);
        let swirl_ang = (1.15 * exp(-dist * 1.2) + 0.35) * (sin(tau) * 0.85 + n1 * 0.85);
        let cs = cos(swirl_ang);
        let sn = sin(swirl_ang);
        let sp = vec2<f32>(p.x * cs - p.y * sn, p.x * sn + p.y * cs);
        let base_t = select(
            linear_coord(sp, aspect, s.grad_params.z + tau),
            radial_coord(
                sp,
                aspect,
                s.grad_meta.xy + vec2<f32>(0.12 * sin(tau), 0.10 * sin(2.0 * tau)),
                s.grad_params.z,
            ),
            radial,
        );
        t = clamp(base_t + n1 * 0.22, 0.0, 1.0);
        sheen = clamp(n1 * 0.06, -0.05, 0.06);
    } else {
        // Pulse: soft luminous clouds breathing in and out.
        let breath = 0.5 - 0.5 * cos(tau);
        let c1 = vec3<f32>(cos(tau), sin(tau), cos(tau + 0.9)) * 0.45;
        let cloud = snoise3(vec3<f32>(p * 1.55, 3.1) + c1);
        if radial {
            let r = s.grad_params.z * mix(0.85, 1.55, breath);
            t = clamp(radial_coord(p, aspect, s.grad_meta.xy, r) + cloud * 0.18, 0.0, 1.0);
        } else {
            let base_t = linear_coord(p, aspect, s.grad_params.z);
            let scale = mix(0.85, 1.65, breath);
            t = clamp((base_t - 0.5) / scale + 0.5 + cloud * 0.20, 0.0, 1.0);
        }
        sheen = (breath - 0.5) * 0.08 + cloud * 0.035;
    }

    let sample = sample_gradient(s, t);
    let alpha = clamp(sample.a * s.grad_meta.w, 0.0, 1.0);
    let shaded = clamp(sample.rgb * (1.0 + sheen) + vec3<f32>(max(sheen, 0.0) * 0.22), vec3<f32>(0.0), vec3<f32>(1.0));
    let fg = vec4<f32>(shaded * alpha, alpha);
    let bg = premul(s.colour);
    var out_c = fg + bg * (1.0 - fg.a);
    // Apply cheap filters (colour matrix, offset, vignette and film grain).
    if out_c.a > 0.0001 {
        var rgb = out_c.rgb / out_c.a;
        rgb = (s.matrix * vec4<f32>(rgb, 1.0)).rgb + s.offset.rgb;
        rgb = rgb * vignette(uv, u.state.w, s.vignette.x, s.vignette.y);
        rgb = rgb + vec3<f32>(grain(uv * u.size.xy, s.vignette.z));
        rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        out_c = vec4<f32>(rgb * out_c.a, out_c.a);
    }
    return out_c;
}

// A side's background at uv, premultiplied (opaque where there is one).
// Samples with an explicit level so it may be called anywhere.
fn background(s: Side, ty: texture_2d<f32>, tuv: texture_2d<f32>, image: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let kind = s.kind.x;
    if kind < 0.5 {
        return vec4<f32>(0.0);
    }
    if kind < 1.5 {
        return premul(s.colour);
    }
    if kind < 2.5 {
        // NV12, BT.709 limited range, to non-linear RGB. Outside the
        // video (a contained one), its background colour, or the picture
        // it plays over.
        let vuv = uv * s.crop.xy + s.crop.zw;
        if any(vuv < vec2<f32>(0.0)) || any(vuv > vec2<f32>(1.0)) {
            if s.kind.y > 0.5 {
                return premul(textureSampleLevel(image, samp, uv, 0.0));
            }
            return premul(s.colour);
        }
        let y = (textureSampleLevel(ty, samp, vuv, 0.0).r - 16.0 / 255.0) * (255.0 / 219.0);
        let c = (textureSampleLevel(tuv, samp, vuv, 0.0).rg - vec2<f32>(128.0 / 255.0)) * (255.0 / 224.0);
        var rgb = clamp(vec3<f32>(
            y + 1.5748 * c.y,
            y - 0.1873 * c.x - 0.4681 * c.y,
            y + 1.8556 * c.x,
        ), vec3<f32>(0.0), vec3<f32>(1.0));
        rgb = (s.matrix * vec4<f32>(rgb, 1.0)).rgb + s.offset.rgb;
        rgb = rgb * vignette(uv, u.state.w, s.vignette.x, s.vignette.y);
        rgb = rgb + vec3<f32>(grain(uv * u.size.xy, s.vignette.z));
        return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }
    if kind < 3.5 {
        return premul(textureSampleLevel(image, samp, uv, 0.0));
    }
    return animated_gradient(s, uv);
}

// How much of the pixel at uv a picture filling the screen covers: 1
// inside, 0 outside, and a one-pixel ramp at the edges, so moved and scaled
// pictures have smooth edges on every GPU.
fn coverage(uv: vec2<f32>) -> f32 {
    let px = min(uv, vec2<f32>(1.0) - uv) * u.size.xy;
    return clamp(min(px.x, px.y) + 0.5, 0.0, 1.0);
}

// Each side's picture at uv, premultiplied: its slide over its background,
// or just its slide when the background is shared (it goes under the
// transition's result instead). Transparent outside the screen.
fn from_at(uv: vec2<f32>) -> vec4<f32> {
    let c = coverage(uv);
    if c <= 0.0 {
        return vec4<f32>(0.0);
    }
    let fg = premul(textureSampleLevel(from_layer, samp, uv, 0.0));
    if u.state.z > 0.5 {
        return fg * c;
    }
    return (fg + background(u.side_a, from_y, from_uv, from_image, uv) * (1.0 - fg.a)) * c;
}

fn to_at(uv: vec2<f32>) -> vec4<f32> {
    let c = coverage(uv);
    if c <= 0.0 {
        return vec4<f32>(0.0);
    }
    let fg = premul(textureSampleLevel(to_layer, samp, uv, 0.0));
    if u.state.z > 0.5 {
        return fg * c;
    }
    return (fg + background(u.side_b, to_y, to_uv, to_image, uv) * (1.0 - fg.a)) * c;
}

// uv held to the screen's edge pixels, for pictures that move or blur but
// should still fill the screen: their edges stretch rather than leave a
// gap.
fn inside(uv: vec2<f32>) -> vec2<f32> {
    let half = vec2<f32>(0.5) / u.size.xy;
    return clamp(uv, half, vec2<f32>(1.0) - half);
}

// A number from 0 to 1 for the whole numbers in `at`, scattered so that
// neighbours have nothing in common. In whole-number arithmetic, which
// every GPU does alike: one made with sin() differs from GPU to GPU.
fn scatter(at: vec2<f32>) -> f32 {
    let n = bitcast<vec2<u32>>(vec2<i32>(at));
    var h = (n.x * 1597334677u) ^ (n.y * 3812015801u);
    h = (h ^ (h >> 16u)) * 2246822519u;
    h = (h ^ (h >> 13u)) * 3266489917u;
    h = h ^ (h >> 16u);
    return f32(h >> 8u) / 16777216.0;
}

fn over(top: vec4<f32>, below: vec4<f32>) -> vec4<f32> {
    return top + below * (1.0 - top.a);
}

// An alert's scrolling words at uv, premultiplied: their texture slid to
// its left edge and clipped to the band, with soft one-pixel edges.
fn ticker_at(uv: vec2<f32>) -> vec4<f32> {
    if u.ticker.w < 0.5 {
        return vec4<f32>(0.0);
    }
    let px = uv * u.size.xy;
    let b = u.ticker_band;
    let inside = clamp(min(min(px.x - b.x, b.z - px.x), min(px.y - b.y, b.w - px.y)) + 0.5, 0.0, 1.0);
    let tuv = vec2<f32>((px.x - u.ticker.x) / u.ticker.y, (px.y - b.y) / u.ticker.z);
    let edge = min(min(tuv.x, 1.0 - tuv.x) * u.ticker.y, min(tuv.y, 1.0 - tuv.y) * u.ticker.z);
    let shown = clamp(edge + 0.5, 0.0, 1.0) * inside;
    if shown <= 0.0 {
        return vec4<f32>(0.0);
    }
    return premul(textureSampleLevel(ticker_layer, samp, tuv, 0.0)) * shown;
}
";

const ENDING: &str = r"
@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    var c = transition(in.uv, clamp(u.state.x, 0.0, 1.0));
    if u.state.z > 0.5 {
        c = over(c, background(u.side_b, to_y, to_uv, to_image, in.uv));
    }
    // The footers, when they stay still: over the transition, the old one
    // fading into the new one as the transition goes.
    let footer = mix(
        premul(textureSampleLevel(from_footer_layer, samp, in.uv, 0.0)),
        premul(textureSampleLevel(footer_layer, samp, in.uv, 0.0)),
        clamp(u.state.x, 0.0, 1.0),
    );
    c = over(footer, c);
    // Over black, then faded to black, then the overlay (an alert) on top,
    // faded by u.size.z.
    let shown = vec4<f32>(c.rgb * (1.0 - u.state.y), 1.0);
    // The band slides in from its nearest edge (or fades, in the middle)
    // with any scrolling words in it; still words fade in once it is
    // there, and out before it goes.
    let mix = clamp(u.size.z, 0.0, 1.0);
    let m = u.overlay_motion;
    let band_uv = vec2<f32>(in.uv.x, in.uv.y - m.x);
    let inside = select(0.0, 1.0, band_uv.y >= 0.0 && band_uv.y <= 1.0);
    let band = premul(textureSampleLevel(overlay_layer, samp, band_uv, 0.0)) * inside;
    let moving = over(ticker_at(band_uv), band) * clamp(m.y, 0.0, 1.0);
    let words = premul(textureSampleLevel(words_layer, samp, in.uv, 0.0)) * clamp(m.z, 0.0, 1.0);
    let top = over(words, moving) * mix;
    // A transparent output (u.size.w of 2): the picture's own coverage,
    // faded with it, under the overlay, in straight alpha.
    if u.size.w > 1.5 {
        let under = c * (1.0 - u.state.y);
        let out_c = top + under * (1.0 - top.a);
        if out_c.a <= 0.0 {
            return vec4<f32>(0.0);
        }
        return vec4<f32>(out_c.rgb / out_c.a, out_c.a);
    }
    // A key output: how much of each pixel the picture covers, white on
    // black, for a vision mixer's keyer (u.size.w).
    if u.size.w > 0.5 {
        let covered = c.a * (1.0 - u.state.y);
        let k = top.a + covered * (1.0 - top.a);
        return vec4<f32>(k, k, k, 1.0);
    }
    return vec4<f32>(top.rgb + shown.rgb * (1.0 - top.a), 1.0);
}
";

/// A transition's shader: its name (also the pipeline's label) and its
/// `transition(uv, p)` function. `params` reach the shader as
/// `u.params` (a slide's, wipe's, cover's or uncover's direction in `xy`
/// and a wipe's or split's softness in `z`; whether a split closes in `x`; a blur, drop or rise amount in `x`; a scale's start and the old
/// picture's growth, or a zoom's growth and shrink, in `xy`).
#[derive(Clone, Copy, Debug)]
pub struct TransitionShader {
    /// A name unique to the WGSL.
    pub name: &'static str,
    /// The WGSL defining `fn transition(uv: vec2<f32>, p: f32) -> vec4<f32>`.
    pub wgsl: &'static str,
    /// Values for `u.params`.
    pub params: [f32; 4],
}

const CUT: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    return select(from_at(uv), to_at(uv), p >= 0.5);
}
";

const FADE: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    return mix(from_at(uv), to_at(uv), p);
}
";

const THROUGH_BLACK: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The old picture fades to black over the first half, the new one in
    // from black over the second.
    let black = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    if p < 0.5 {
        return mix(from_at(uv), black, p * 2.0);
    }
    return mix(black, to_at(uv), p * 2.0 - 1.0);
}
";

const WIPE: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // A soft edge u.params.z wide crosses the screen the way u.params.xy
    // points, uncovering the new picture behind it. `along` is 0 where
    // the edge starts and 1 where it leaves.
    let d = u.params.xy;
    let soft = u.params.z;
    let along = 0.5 + dot(uv - vec2<f32>(0.5), d);
    let edge = p * (1.0 + soft);
    let shown = 1.0 - smoothstep(edge - soft, edge, along);
    return mix(from_at(uv), to_at(uv), shown);
}
";

const COVER: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The new picture moves in the way u.params.xy points, over the old
    // one, which stays where it is.
    let at = uv + u.params.xy * (1.0 - p);
    let covered = step(0.0, at.x) * step(at.x, 1.0) * step(0.0, at.y) * step(at.y, 1.0);
    return mix(from_at(uv), to_at(at), covered);
}
";

const UNCOVER: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The old picture moves away the way u.params.xy points; the new one
    // is already in its place behind it.
    let at = uv - u.params.xy * p;
    let covered = step(0.0, at.x) * step(at.x, 1.0) * step(0.0, at.y) * step(at.y, 1.0);
    return mix(to_at(uv), from_at(at), covered);
}
";

const SPLIT: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // Two soft edges u.params.z wide, one each side of the middle: they
    // part from it (u.params.x of 0) or meet there (1), and the new
    // picture shows where they have been.
    let soft = u.params.z;
    var along = abs(uv.x - 0.5) * 2.0;
    if u.params.x > 0.5 {
        along = 1.0 - along;
    }
    let edge = p * (1.0 + soft);
    let shown = 1.0 - smoothstep(edge - soft, edge, along);
    return mix(from_at(uv), to_at(uv), shown);
}
";

const REVEAL: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The new picture shows where `along` (0 where it shows first, 1
    // where last) is behind an edge u.params.z wide. u.params.x chooses
    // what `along` follows, and u.params.y its variant: a shape closing
    // (1), or slats, squares and bars ranged down the screen (1).
    // u.params.zw of a stepped edge or a wave are the way it goes.
    let mode = i32(u.params.x + 0.5);
    let other = u.params.y > 0.5;
    var soft = u.params.z;
    let aspect = max(u.state.w, 0.1);
    let wide = vec2<f32>(aspect, 1.0);
    let q = uv - vec2<f32>(0.5);
    let run = select(uv.x, uv.y, other);
    // Round from the top, clockwise, from 0 to 1.
    let round = fract(atan2(q.x * aspect, -q.y) / 6.2831853 + 1.0);
    var along = 0.0;
    if mode == 0 {
        along = length(q * wide) / length(0.5 * wide);
    } else if mode == 1 {
        along = abs(q.x) + abs(q.y);
    } else if mode == 2 {
        along = max(abs(q.x), abs(q.y)) * 2.0;
    } else if mode == 3 {
        along = min(abs(q.x), abs(q.y)) * 2.0;
    } else if mode == 4 {
        along = round;
    } else if mode == 5 {
        along = 1.0 - abs(round * 2.0 - 1.0);
    } else if mode == 6 {
        along = fract(round * 4.0);
    } else if mode == 7 {
        along = fract(run * 6.0);
    } else if mode == 8 {
        // Eight squares across the longer way; every other square, in
        // both ways, opens in the second half.
        let cells = select(vec2<f32>(8.0, 8.0 / aspect), vec2<f32>(8.0 * aspect, 8.0), aspect < 1.0);
        let cell = floor(uv * cells);
        let late = (i32(cell.x) + i32(cell.y)) % 2;
        let within = fract(select(uv.x * cells.x, uv.y * cells.y, other));
        along = (within + f32(late)) * 0.5;
    } else if mode == 9 {
        // Each bar's turn comes by its number, scattered.
        along = scatter(vec2<f32>(floor(run * 96.0 + 0.01), 7.0));
    } else if mode == 10 {
        // Steps towards the corner u.params.zw points to.
        let step = (floor(uv * 14.0) + vec2<f32>(0.5)) / 14.0 - vec2<f32>(0.5);
        along = 0.5 + dot(step, u.params.zw) * 0.5;
        soft = 0.02;
    } else if mode == 11 {
        along = scatter(floor(uv * wide * 90.0));
        soft = 0.02;
    } else if mode == 12 {
        // Six-sided cells, twelve rows of them.
        let h = uv * wide * 12.0;
        let r = vec2<f32>(1.0, 1.7320508);
        let a = (h / r - floor(h / r)) * r - r * 0.5;
        let hb = h - r * 0.5;
        let b = (hb / r - floor(hb / r)) * r - r * 0.5;
        let cell = select(h - a, h - b, dot(a, a) > dot(b, b));
        along = scatter(floor(cell * 8.0 + vec2<f32>(0.5)));
        soft = 0.1;
    } else {
        // Diamonds, in a wave the way u.params.zw points, each a little
        // before or after its place in it.
        let g = uv * wide * 28.0;
        let cell = floor(vec2<f32>(g.x + g.y, g.x - g.y) + vec2<f32>(0.01));
        along = (0.5 + dot(q, u.params.zw)) * 0.75 + scatter(cell) * 0.25;
        soft = 0.04;
    }
    if other && mode < 4 {
        along = 1.0 - along;
    }
    let edge = p * (1.0 + soft);
    let shown = 1.0 - smoothstep(edge - soft, edge, along);
    return mix(from_at(uv), to_at(uv), shown);
}
";

const COMB: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // Ten strips, each the new picture pushing the old one out: every
    // other strip the other way. u.params.x of 1 has them move down and
    // up rather than across.
    let down = u.params.x > 0.5;
    let strip = floor(select(uv.y, uv.x, down) * 10.0);
    let way = select(-1.0, 1.0, i32(strip) % 2 == 0);
    let axis = select(vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0), down);
    let coming = uv + axis * way * (1.0 - p);
    let at = select(coming.x, coming.y, down);
    if at >= 0.0 && at <= 1.0 {
        return to_at(coming);
    }
    return from_at(uv - axis * way * p);
}
";

const NEWSFLASH: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The new picture grows from the middle, turning twice round as it
    // comes, over the old one.
    let aspect = max(u.state.w, 0.1);
    let wide = vec2<f32>(aspect, 1.0);
    let turn = (1.0 - p) * 12.566371;
    let q = (uv - vec2<f32>(0.5)) * wide / max(p, 0.0001);
    let spun = vec2<f32>(q.x * cos(turn) - q.y * sin(turn), q.x * sin(turn) + q.y * cos(turn));
    let at = spun / wide + vec2<f32>(0.5);
    // A hair inside the picture, so a pixel right on its edge is drawn
    // the same by every GPU.
    let inner = step(vec2<f32>(0.0001), at) * step(at, vec2<f32>(0.9999));
    return mix(from_at(uv), to_at(at), inner.x * inner.y);
}
";

const FLASH: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // Quickly up to white, then the new picture out of it.
    let white = vec4<f32>(1.0);
    if p < 0.25 {
        return mix(from_at(uv), white, p * 4.0);
    }
    return mix(white, to_at(uv), (p - 0.25) / 0.75);
}
";

const RIPPLE: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // Rings spread from the middle, bending both pictures a little as
    // they pass; the new one is left behind the widest.
    let aspect = max(u.state.w, 0.1);
    let wide = vec2<f32>(aspect, 1.0);
    let q = (uv - vec2<f32>(0.5)) * wide;
    let far = length(q) / length(0.5 * wide);
    let swell = sin(p * 3.1415927);
    let wave = sin(far * 30.0 - p * 18.0) * 0.012 * swell;
    let bent = inside(uv + normalize(q + vec2<f32>(0.00001)) / wide * wave);
    let front = p * 1.3;
    let shown = 1.0 - smoothstep(front - 0.3, front, far);
    return mix(from_at(bent), to_at(bent), shown);
}
";

const SHRED: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // Thirty strips, each in its own time and every other one the other
    // way: the new picture's come in from above and below (u.params.x of
    // 0), or the old one's leave (1).
    let strip = floor(uv.x * 30.0);
    let way = select(-1.0, 1.0, i32(strip) % 2 == 0);
    let wait = scatter(vec2<f32>(strip, 0.0)) * 0.5;
    let own = clamp(p * 1.5 - wait, 0.0, 1.0);
    if u.params.x > 0.5 {
        let going = uv.y - way * own;
        if going >= 0.0 && going <= 1.0 {
            return from_at(vec2<f32>(uv.x, going));
        }
        return to_at(uv);
    }
    let coming = uv.y + way * (1.0 - own);
    if coming >= 0.0 && coming <= 1.0 {
        return to_at(vec2<f32>(uv.x, coming));
    }
    return from_at(uv);
}
";

/// What the transitions that turn pictures in space share: the screen is
/// a square two across at depth 0, seen from `EYE` in front of its
/// middle, and a picture is a sheet standing in that space.
const SPACE: &str = r"
const EYE: f32 = 3.0;

// Where the ray through the screen at `s` (-1 to 1 each way) meets the
// sheet through `o` whose width runs along `w` (a unit vector lying
// flat): how far along its width and up its height from `o`, and how far
// along the ray. A ray that misses, or meets it behind the eye, gives a
// distance of -1.
fn sheet(s: vec2<f32>, o: vec3<f32>, w: vec3<f32>) -> vec3<f32> {
    let eye = vec3<f32>(0.0, 0.0, -EYE);
    let ray = vec3<f32>(s, EYE);
    let normal = vec3<f32>(-w.z, 0.0, w.x);
    let facing = dot(ray, normal);
    if abs(facing) < 1e-5 {
        return vec3<f32>(0.0, 0.0, -1.0);
    }
    let t = dot(o - eye, normal) / facing;
    if t <= 0.0 {
        return vec3<f32>(0.0, 0.0, -1.0);
    }
    let at = eye + ray * t - o;
    return vec3<f32>(dot(at, w), at.y, t);
}

// The screen at `uv` with the way in u.params.xy made to run leftwards:
// -1 to 1 each way.
fn turned(uv: vec2<f32>) -> vec2<f32> {
    var s = uv * 2.0 - vec2<f32>(1.0);
    if abs(u.params.y) > 0.5 {
        s = s.yx;
    }
    if u.params.x + u.params.y > 0.0 {
        s.x = -s.x;
    }
    return s;
}

// A place on a picture (-1 to 1 each way), as `turned` gave the screen,
// back as the picture has it.
fn unturned(at: vec2<f32>) -> vec2<f32> {
    var s = at;
    if u.params.x + u.params.y > 0.0 {
        s.x = -s.x;
    }
    if abs(u.params.y) > 0.5 {
        s = s.yx;
    }
    return s * 0.5 + vec2<f32>(0.5);
}

// What shows round a picture turned away: black, or nothing where the
// two pictures share a background, which stays still behind them.
fn dark() -> vec4<f32> {
    if u.state.z > 0.5 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

// `colour` in less light, from 0 (none) to 1 (as it is).
fn lit(colour: vec4<f32>, light: f32) -> vec4<f32> {
    return vec4<f32>(colour.rgb * light, colour.a);
}
";

const CUBE: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The old picture is the front of a cube and the new one its side:
    // the cube turns a quarter of the way round, set back a little while
    // it turns so its corner stays on the screen.
    let s = turned(uv);
    let angle = p * 1.5707963;
    let c = cos(angle);
    let n = sin(angle);
    let middle = vec3<f32>(0.0, 0.0, 1.0 + 0.9 * sin(p * 3.1415927));
    // The front's width runs to the right, and the side's away.
    let front_w = vec3<f32>(c, 0.0, -n);
    let side_w = vec3<f32>(n, 0.0, c);
    let front = sheet(s, middle - side_w, front_w);
    let side = sheet(s, middle + front_w, side_w);
    let on_front = front.z > 0.0 && abs(front.x) <= 1.0 && abs(front.y) <= 1.0;
    let on_side = side.z > 0.0 && abs(side.x) <= 1.0 && abs(side.y) <= 1.0;
    if on_side && (!on_front || side.z < front.z) {
        return lit(to_at(inside(unturned(side.xy))), mix(0.45, 1.0, n));
    }
    if on_front {
        return lit(from_at(inside(unturned(front.xy))), mix(0.45, 1.0, c));
    }
    return dark();
}
";

const FLIP: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // A card turns half-way round on its middle, set back a little while
    // it turns: the old picture is its face and the new one its back.
    let s = turned(uv);
    let angle = p * 3.1415927;
    let w = vec3<f32>(cos(angle), 0.0, -sin(angle));
    let card = sheet(s, vec3<f32>(0.0, 0.0, 0.9 * sin(angle)), w);
    if card.z <= 0.0 || abs(card.x) > 1.0 || abs(card.y) > 1.0 {
        return dark();
    }
    let light = mix(1.0, 0.45, sin(angle));
    if p < 0.5 {
        return lit(from_at(inside(unturned(card.xy))), light);
    }
    return lit(to_at(inside(unturned(vec2<f32>(-card.x, card.y)))), light);
}
";

const DOORS: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The old picture's halves are doors hung on the screen's edges,
    // side by side or (u.params.x of 1) one above the other. They swing
    // away, past square to the screen until they are out of sight, and
    // the new picture comes forward between them.
    var s = uv * 2.0 - vec2<f32>(1.0);
    let stacked = u.params.x > 0.5;
    if stacked {
        s = s.yx;
    }
    let angle = p * 1.92;
    let c = cos(angle);
    let n = sin(angle);
    // The nearer door for this side of the screen: its width runs from
    // its hinge towards the middle.
    let side = select(-1.0, 1.0, s.x >= 0.0);
    let door = sheet(s, vec3<f32>(side, 0.0, 0.0), vec3<f32>(-side * c, 0.0, n));
    if door.z > 0.0 && door.x >= 0.0 && door.x <= 1.0 && abs(door.y) <= 1.0 {
        var at = vec2<f32>(side * (1.0 - door.x), door.y);
        if stacked {
            at = at.yx;
        }
        return lit(from_at(inside(at * 0.5 + vec2<f32>(0.5))), mix(1.0, 0.5, min(p * 1.4, 1.0)));
    }
    // The new picture, from a little way back.
    let back = (1.0 - p) * 0.6;
    var at = s * (EYE + back) / EYE;
    if abs(at.x) > 1.0 || abs(at.y) > 1.0 {
        return dark();
    }
    if stacked {
        at = at.yx;
    }
    return lit(to_at(inside(at * 0.5 + vec2<f32>(0.5))), mix(0.4, 1.0, p));
}
";

const PAN: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The pictures move as in a slide, the way u.params.xy points, but
    // where they meet they run into each other across a band up to
    // u.params.z of the screen wide, widest half-way.
    let d = u.params.xy;
    // How far across the screen, against the way they move.
    let across = dot(uv - vec2<f32>(0.5), -d) + 0.5;
    let wide = max(u.params.z * sin(p * 3.1415927), 1e-4);
    let coming = smoothstep(-0.5 * wide, 0.5 * wide, across - (1.0 - p));
    // Clamped, so each picture's edge fills its side of the band.
    return mix(from_at(inside(uv - d * p)), to_at(inside(uv + d * (1.0 - p))), coming);
}
";

const FERRIS_WHEEL: &str = r"
// `v` turned by `angle` about the wheel's hub at `hub`.
fn about(v: vec2<f32>, hub: vec2<f32>, angle: f32) -> vec2<f32> {
    let c = cos(angle);
    let n = sin(angle);
    let out = v - hub;
    return hub + vec2<f32>(c * out.x - n * out.y, n * out.x + c * out.y);
}

fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The two pictures are a little way apart on the rim of a great wheel
    // whose hub is far below the screen: it turns, and the old one swings
    // away over the top as the new one swings in after it. Each is a
    // little smaller on the way.
    let s = turned(uv);
    let hub = vec2<f32>(0.0, 4.2);
    let apart = 0.56;
    let small = 1.0 - 0.12 * sin(p * 3.1415927);
    let last = about(s, hub, p * apart) / small;
    let next = about(s, hub, -(1.0 - p) * apart) / small;
    return over(over(to_at(unturned(next)), from_at(unturned(last))), dark());
}
";

const CONVEYOR: &str = r"
// What stands on the belt at `at` (-1 to 1 each way on the picture, and
// below it): the picture, or under it, faintly, the picture upside down
// in the belt's shine.
fn standing(at: vec2<f32>, next: bool) -> vec4<f32> {
    var place = at;
    var shown = 1.0;
    if at.y > 1.0 {
        place.y = 2.0 - at.y;
        shown = 0.22 * clamp(1.0 - (at.y - 1.0) / 0.5, 0.0, 1.0);
    }
    if next {
        return to_at(unturned(place)) * shown;
    }
    return from_at(unturned(place)) * shown;
}

fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The pictures step back, travel along the way u.params.xy points with
    // a gap between them, and the new one comes forward: back and forward
    // in the first and last parts, along in the middle.
    let s = turned(uv);
    let small = 1.0 - 0.3 * smoothstep(0.0, 0.3, p) * (1.0 - smoothstep(0.7, 1.0, p));
    let along = smoothstep(0.1, 0.9, p) * 2.4;
    let last = s / small + vec2<f32>(along, 0.0);
    let next = s / small - vec2<f32>(2.4 - along, 0.0);
    // The shine is only on the belt, which shows across the turned way.
    let lies = abs(u.params.y) < 0.5;
    var going = standing(last, false);
    var coming = standing(next, true);
    if !lies {
        going = from_at(unturned(last));
        coming = to_at(unturned(next));
    }
    return over(over(coming, going), dark());
}
";

const GALLERY: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The pictures hang side by side on a wall. The viewer steps back and
    // turns a little along it, walks from the old one to the new, and
    // turns to face that: the wall is a sheet set back and swung, and the
    // pictures move along it.
    let s = turned(uv);
    let away = sin(p * 3.1415927);
    let swing = 0.5 * away;
    let w = vec3<f32>(cos(swing), 0.0, sin(swing));
    let wall = sheet(s, vec3<f32>(0.0, 0.0, 0.8 * away), w);
    if wall.z <= 0.0 {
        return dark();
    }
    let along = smoothstep(0.0, 1.0, p) * 2.3;
    let light = mix(1.0, 0.8, away);
    let last = vec2<f32>(wall.x + along, wall.y);
    let next = vec2<f32>(wall.x - (2.3 - along), wall.y);
    let coming = lit(to_at(unturned(next)), light);
    let going = lit(from_at(unturned(last)), light);
    return over(over(coming, going), dark());
}
";

const FLY_THROUGH: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    let c = vec2<f32>(0.5);
    if u.params.x < 0.5 {
        // In: the old picture flies out past the viewer, growing fast as
        // it fades, and the new one comes up from far away behind it.
        let near = from_at(c + (uv - c) / (1.0 + 2.2 * p * p));
        let far = to_at(c + (uv - c) / mix(0.45, 1.0, smoothstep(0.0, 1.0, p)));
        let behind = over(far * smoothstep(0.0, 0.5, p), dark());
        let gone = smoothstep(0.15, 0.8, p);
        return near * (1.0 - gone) + behind * gone;
    }
    // Out: the old picture flies off into the distance as it fades, and
    // the new one comes in from behind the viewer, large at first.
    let far = from_at(c + (uv - c) / mix(1.0, 0.45, smoothstep(0.0, 1.0, p)));
    let near = to_at(c + (uv - c) / (1.0 + 2.2 * (1.0 - p) * (1.0 - p)));
    let behind = over(far * (1.0 - smoothstep(0.5, 1.0, p)), dark());
    let here = smoothstep(0.2, 0.85, p);
    return behind * (1.0 - here) + near * here;
}
";

const WINDOW: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The old picture's halves move apart from the middle: across, or
    // (u.params.x of 1) up and down.
    let down = u.params.x > 0.5;
    let at = select(uv.x, uv.y, down);
    let side = select(-1.0, 1.0, at >= 0.5);
    let source = at - side * p * 0.5;
    // A hair to spare, so a pixel right on the edge is drawn the same by
    // every GPU.
    if (source - 0.5) * side < -0.0001 {
        return to_at(uv);
    }
    return from_at(select(vec2<f32>(source, uv.y), vec2<f32>(uv.x, source), down));
}
";

const ZOOM_IN: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The old picture grows towards the viewer as it fades; the new one
    // settles from a little smaller into place.
    let c = vec2<f32>(0.5);
    let leaving = from_at(inside(c + (uv - c) / (1.0 + u.params.x * p)));
    let coming = to_at(inside(c + (uv - c) / mix(1.0 - u.params.y, 1.0, p)));
    return mix(leaving, coming, p);
}
";

const ZOOM_OUT: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The old picture shrinks away as it fades; the new one settles from a
    // little larger into place.
    let c = vec2<f32>(0.5);
    let leaving = from_at(c + (uv - c) / (1.0 - u.params.y * p));
    let coming = to_at(c + (uv - c) / mix(1.0 + u.params.x, 1.0, p));
    return mix(leaving, coming, p);
}
";

const BLUR_IN: &str = r"
// A picture at uv, blurred by `radius` pixels: thirteen taps on two rings,
// weighted towards the centre. Cheap enough for every frame of a short
// transition, soft enough at slide sizes.
fn blurred_to(uv: vec2<f32>, radius: f32) -> vec4<f32> {
    if radius < 0.25 {
        return to_at(uv);
    }
    let px = vec2<f32>(radius) / u.size.xy;
    var sum = to_at(uv) * 0.2;
    for (var i = 0; i < 6; i = i + 1) {
        let a = f32(i) * 1.0471976;
        let o = vec2<f32>(cos(a), sin(a));
        sum = sum + to_at(inside(uv + o * px * 0.5)) * 0.08 + to_at(inside(uv + o.yx * vec2<f32>(1.0, -1.0) * px)) * 0.053333;
    }
    return sum;
}

fn blurred_from(uv: vec2<f32>, radius: f32) -> vec4<f32> {
    if radius < 0.25 {
        return from_at(uv);
    }
    let px = vec2<f32>(radius) / u.size.xy;
    var sum = from_at(uv) * 0.2;
    for (var i = 0; i < 6; i = i + 1) {
        let a = f32(i) * 1.0471976;
        let o = vec2<f32>(cos(a), sin(a));
        sum = sum + from_at(inside(uv + o * px * 0.5)) * 0.08 + from_at(inside(uv + o.yx * vec2<f32>(1.0, -1.0) * px)) * 0.053333;
    }
    return sum;
}

fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // A pull of focus: the old picture goes out of focus as it fades, by
    // up to u.params.x pixels, while the new one comes into focus from as
    // far out. Sharp words never sit on top of each other.
    let radius = u.params.x * (u.size.y / 1080.0);
    return mix(blurred_from(uv, radius * p), blurred_to(uv, radius * (1.0 - p)), p);
}
";

const DROP_IN: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The new picture starts u.params.x of the screen higher and settles
    // into place as it fades in; the old one sinks half as far as it
    // fades out, so both move the same way and the eye follows one
    // movement.
    let coming = vec2<f32>(0.0, u.params.x * (1.0 - p));
    let leaving = vec2<f32>(0.0, u.params.x * 0.5 * p);
    // Clamped, so backgrounds fill the strips the movement leaves,
    // rather than showing through to black.
    return mix(from_at(inside(uv - leaving)), to_at(inside(uv + coming)), p);
}
";

const SLIDE: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    let d = u.params.xy;
    // The old picture moves by d * p; the new one follows a screen behind.
    // They never overlap, and their edge pixels share coverage, so adding
    // them leaves no seam.
    return to_at(uv + d * (1.0 - p)) + from_at(uv - d * p);
}
";

const FADE_AND_SCALE: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // The new picture grows from u.params.x of its size to full size about
    // the centre as it fades in; the old one grows a little past full
    // size (by u.params.y) as it fades out, as if both came towards the
    // viewer.
    let c = vec2<f32>(0.5);
    let coming = mix(u.params.x, 1.0, p);
    let leaving = 1.0 + u.params.y * p;
    // Clamped, so a new background fills the edges (see the drop).
    return mix(from_at(c + (uv - c) / leaving), to_at(inside(c + (uv - c) / coming)), p);
}
";

const RISE: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // Both pictures move up u.params.x of the screen at one pace as they
    // cross-fade: the old one rises out of its place as the new one rises
    // into it, the way a song's lines roll on. One movement, one way.
    let leaving = vec2<f32>(0.0, u.params.x * p);
    let coming = vec2<f32>(0.0, u.params.x * (1.0 - p));
    // Clamped, so backgrounds fill the strips the movement leaves (see the
    // drop).
    return mix(from_at(inside(uv + leaving)), to_at(inside(uv - coming)), p);
}
";

const DRIFT: &str = r"
fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // Both pictures drift u.params.z of the screen the way u.params.xy
    // points, at one pace, as they cross-fade: the old one away from its
    // place as the new one comes into its own.
    let way = u.params.xy * u.params.z;
    // Clamped, so backgrounds fill the strips the movement leaves (see the
    // drop).
    return mix(from_at(inside(uv - way * p)), to_at(inside(uv + way * (1.0 - p))), p);
}
";

const FILM_DISSOLVE: &str = r"
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let k = max(c, vec3<f32>(0.0));
    return select(1.055 * pow(k, vec3<f32>(1.0 / 2.4)) - 0.055, k * 12.92, k <= vec3<f32>(0.0031308));
}

// A side's picture with a shared background put under it, so the light
// of the words mixes with the light behind them (the ending's own
// background then goes under an opaque picture and changes nothing).
fn whole(c: vec4<f32>, uv: vec2<f32>) -> vec4<f32> {
    if u.state.z > 0.5 {
        return over(c, background(u.side_b, to_y, to_uv, to_image, uv));
    }
    return c;
}

// Premultiplied sRGB to premultiplied linear light, and back.
fn to_light(c: vec4<f32>) -> vec4<f32> {
    if c.a <= 0.0 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(srgb_to_linear(c.rgb / c.a) * c.a, c.a);
}

fn from_light(c: vec4<f32>) -> vec4<f32> {
    if c.a <= 0.0 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(linear_to_srgb(c.rgb / c.a) * c.a, c.a);
}

fn transition(uv: vec2<f32>, p: f32) -> vec4<f32> {
    // A cross-fade of light rather than of sRGB values, as two exposures
    // on film add: white words on a dark screen stay bright half-way
    // instead of dimming to grey, and each picture's light gives way
    // smoothly to the other's.
    let leaving = to_light(whole(from_at(uv), uv));
    let coming = to_light(whole(to_at(uv), uv));
    return from_light(mix(leaving, coming, p));
}
";

/// How blurred a Blur in starts (and how blurred the old picture ends), in
/// pixels on a screen 1080 high (scaled with the screen in the shader's
/// uniforms).
pub const BLUR_IN_RADIUS: f32 = 24.0;

/// How far a Drop in starts above its place, as a fraction of the screen:
/// enough to read as a movement, not so far that words are chased by the
/// eye.
pub const DROP_IN_DISTANCE: f32 = 0.04;

/// The size a Fade and scale starts at: a small change of size reads as
/// depth, a large one as a zoom.
pub const FADE_AND_SCALE_START: f32 = 0.92;

/// How much the old picture grows as a Fade and scale takes it away.
pub const FADE_AND_SCALE_LEAVING: f32 = 0.04;

/// How wide the band is where a Pan's two pictures run into each other,
/// as a fraction of the screen, at its widest.
pub const PAN_SOFTNESS: f32 = 0.3;

/// How far a Reveal drifts each picture, as a fraction of the screen:
/// further than a Rise, as it plays over a longer time.
pub const REVEAL_DISTANCE: f32 = 0.08;

/// How far a Rise moves each picture, as a fraction of the screen: like a
/// Drop in's, a movement the eye reads without chasing the words.
pub const RISE_DISTANCE: f32 = 0.05;

/// A wipe's soft edge, as a fraction of the screen.
pub const WIPE_SOFTNESS: f32 = 0.08;

/// The soft edge of slats, squares, bars and a clock's hand, as a
/// fraction of their run: finer than a wipe's, as they are smaller.
pub const REVEAL_SOFTNESS: f32 = 0.03;

/// How much a zoom grows the picture growing (0.4: to 140%) and shrinks
/// the one shrinking (0.2: to 80%).
pub const ZOOM_GROWTH: f32 = 0.4;
/// See [`ZOOM_GROWTH`].
pub const ZOOM_SHRINK: f32 = 0.2;

/// The shader for each kind of transition: the registry.
#[must_use]
pub fn shader_for(kind: TransitionKind) -> TransitionShader {
    let directed = |name, wgsl, d: Direction, softness| {
        let [x, y] = d.vector();
        TransitionShader {
            name,
            wgsl,
            params: [x, y, softness, 0.0],
        }
    };
    let plain = |name, wgsl| TransitionShader {
        name,
        wgsl,
        params: [0.0; 4],
    };
    // A reveal's soft edge is in `z`, unless it goes some `way`: then
    // the shader has its own, and the way is in `zw`.
    let reveal = |mode: f32, other: bool, softness: f32, way: Option<[f32; 2]>| TransitionShader {
        name: "reveal",
        wgsl: REVEAL,
        params: match way {
            None => [mode, f32::from(u8::from(other)), softness, 0.0],
            Some([x, y]) => [mode, f32::from(u8::from(other)), x, y],
        },
    };
    let upright = |a: Axis| f32::from(u8::from(a == Axis::Vertical));
    let with = |name, wgsl, value| TransitionShader {
        name,
        wgsl,
        params: [value, 0.0, 0.0, 0.0],
    };
    match kind {
        TransitionKind::Cut => plain("cut", CUT),
        TransitionKind::Fade => plain("fade", FADE),
        TransitionKind::ThroughBlack => plain("through-black", THROUGH_BLACK),
        TransitionKind::BlurIn => with("blur-in", BLUR_IN, BLUR_IN_RADIUS),
        TransitionKind::DropIn => with("drop-in", DROP_IN, DROP_IN_DISTANCE),
        TransitionKind::Slide(d) => directed("slide", SLIDE, d, 0.0),
        TransitionKind::FadeAndScale => TransitionShader {
            name: "fade-and-scale",
            wgsl: FADE_AND_SCALE,
            params: [FADE_AND_SCALE_START, FADE_AND_SCALE_LEAVING, 0.0, 0.0],
        },
        TransitionKind::Wipe(d) => directed("wipe", WIPE, d, WIPE_SOFTNESS),
        TransitionKind::ZoomIn => TransitionShader {
            name: "zoom-in",
            wgsl: ZOOM_IN,
            params: [ZOOM_GROWTH, ZOOM_SHRINK, 0.0, 0.0],
        },
        TransitionKind::ZoomOut => TransitionShader {
            name: "zoom-out",
            wgsl: ZOOM_OUT,
            params: [ZOOM_GROWTH, ZOOM_SHRINK, 0.0, 0.0],
        },
        TransitionKind::Rise => with("rise", RISE, RISE_DISTANCE),
        TransitionKind::Reveal(d) => directed("drift", DRIFT, d, REVEAL_DISTANCE),
        TransitionKind::FilmDissolve => plain("film-dissolve", FILM_DISSOLVE),
        TransitionKind::Cover(d) => directed("cover", COVER, d, 0.0),
        TransitionKind::Uncover(d) => directed("uncover", UNCOVER, d, 0.0),
        TransitionKind::SplitOut => TransitionShader {
            name: "split",
            wgsl: SPLIT,
            params: [0.0, 0.0, WIPE_SOFTNESS, 0.0],
        },
        TransitionKind::SplitIn => TransitionShader {
            name: "split",
            wgsl: SPLIT,
            params: [1.0, 0.0, WIPE_SOFTNESS, 0.0],
        },
        TransitionKind::Shape { shape, closing } => reveal(
            match shape {
                RevealShape::Circle => 0.0,
                RevealShape::Diamond => 1.0,
                RevealShape::Box => 2.0,
                RevealShape::Plus => 3.0,
            },
            closing,
            WIPE_SOFTNESS,
            None,
        ),
        TransitionKind::Clock => reveal(4.0, false, REVEAL_SOFTNESS, None),
        TransitionKind::Wedge => reveal(5.0, false, REVEAL_SOFTNESS, None),
        TransitionKind::Wheel => reveal(6.0, false, REVEAL_SOFTNESS, None),
        // Horizontal slats and bars are ranged down the screen; squares
        // that open downwards are the vertical ones.
        TransitionKind::Blinds(a) => reveal(7.0, a == Axis::Horizontal, WIPE_SOFTNESS, None),
        TransitionKind::Checkerboard(a) => reveal(8.0, a == Axis::Vertical, WIPE_SOFTNESS, None),
        TransitionKind::Bars(a) => reveal(9.0, a == Axis::Horizontal, REVEAL_SOFTNESS, None),
        TransitionKind::Strips(corner) => reveal(10.0, false, 0.0, Some(corner.vector())),
        TransitionKind::Dissolve => reveal(11.0, false, 0.0, None),
        TransitionKind::Honeycomb => reveal(12.0, false, 0.0, None),
        TransitionKind::Glitter(d) => reveal(13.0, false, 0.0, Some(d.vector())),
        TransitionKind::Comb(a) => with("comb", COMB, upright(a)),
        TransitionKind::Newsflash => plain("newsflash", NEWSFLASH),
        TransitionKind::Flash => plain("flash", FLASH),
        TransitionKind::Ripple => plain("ripple", RIPPLE),
        TransitionKind::Shred { leaving } => with("shred", SHRED, f32::from(u8::from(leaving))),
        TransitionKind::Window(a) => with("window", WINDOW, 1.0 - upright(a)),
        TransitionKind::Doors(a) => with("doors", DOORS, 1.0 - upright(a)),
        _ => through_space(kind),
    }
}

/// The shader for a kind that turns or carries the pictures through
/// space.
fn through_space(kind: TransitionKind) -> TransitionShader {
    let (name, wgsl, way, value) = match kind {
        TransitionKind::Cube(d) => ("cube", CUBE, d.vector(), 0.0),
        TransitionKind::Flip(d) => ("flip", FLIP, d.vector(), 0.0),
        TransitionKind::Pan(d) => ("pan", PAN, d.vector(), PAN_SOFTNESS),
        TransitionKind::FerrisWheel(d) => ("ferris-wheel", FERRIS_WHEEL, d.vector(), 0.0),
        TransitionKind::Conveyor(d) => ("conveyor", CONVEYOR, d.vector(), 0.0),
        TransitionKind::Gallery(d) => ("gallery", GALLERY, d.vector(), 0.0),
        TransitionKind::FlyThroughOut => ("fly-through", FLY_THROUGH, [1.0, 0.0], 0.0),
        _ => ("fly-through", FLY_THROUGH, [0.0, 0.0], 0.0),
    };
    TransitionShader {
        name,
        wgsl,
        params: [way[0], way[1], value, 0.0],
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SideUniform {
    matrix: [[f32; 4]; 4],
    offset: [f32; 4],
    crop: [f32; 4],
    colour: [f32; 4],
    vignette: [f32; 4],
    kind: [f32; 4],
    grad_params: [f32; 4],
    grad_meta: [f32; 4],
    grad_colours: [[f32; 4]; MAX_GRADIENT_STOPS],
    grad_stops: [[f32; 4]; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    from: SideUniform,
    to: SideUniform,
    state: [f32; 4],
    params: [f32; 4],
    size: [f32; 4],
    ticker_band: [f32; 4],
    ticker: [f32; 4],
    overlay_motion: [f32; 4],
    time: [f32; 4],
}

/// A background as the compositor draws it this frame.
#[derive(Clone, Copy, Debug)]
pub enum BackgroundRef<'a> {
    /// A flat colour.
    Colour(Rgba),
    /// The latest frame of a video, with filters whose cheap steps apply.
    Video(&'a VideoFrames, &'a FilterChain),
    /// The latest frame of a video in its box, and a picture drawn at the
    /// target's size everywhere around it: other videos, say.
    VideoOver(&'a VideoFrames, &'a Layer),
    /// A still image layer, drawn at the target's size.
    Image(&'a Layer),
    /// A GPU-animated gradient, evaluated every frame in the shader.
    Gradient(&'a AnimatedGradient),
}

impl BackgroundRef<'_> {
    /// True if both are the same background (the same video or image, or
    /// equal colours or animated gradients).
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Colour(a), Self::Colour(b)) => a == b,
            (Self::Video(a, fa), Self::Video(b, fb)) => std::ptr::eq(*a, *b) && fa == fb,
            (Self::VideoOver(a, under_a), Self::VideoOver(b, under_b)) => {
                std::ptr::eq(*a, *b) && under_a.texture == under_b.texture
            }
            (Self::Image(a), Self::Image(b)) => a.texture == b.texture,
            (Self::Gradient(a), Self::Gradient(b)) => a == b,
            _ => false,
        }
    }
}

impl crate::transition::Background {
    /// The background as the compositor takes it.
    #[must_use]
    pub fn as_ref(&self) -> BackgroundRef<'_> {
        match self {
            Self::Colour(colour) => BackgroundRef::Colour(*colour),
            Self::Video(video, filters) => BackgroundRef::Video(video, filters),
            Self::Image(layer) => BackgroundRef::Image(layer),
            Self::Gradient(gradient) => BackgroundRef::Gradient(gradient),
        }
    }
}

/// The videos that play beneath an output's top one, drawn together into
/// one picture the size of the output, for the top one to play over
/// ([`BackgroundRef::VideoOver`]).
#[derive(Debug, Default)]
pub struct VideosBeneath {
    /// Two pictures, drawn in turn: each video goes over the one before.
    layers: [Option<Layer>; 2],
}

impl VideosBeneath {
    /// Draws the latest frame of each of `videos` in its place, the first
    /// at the bottom, and gives the picture. `None` with no videos.
    /// `room` is the safe area their slide keeps to, as for a
    /// [`Side`]. Each is its own submission, made before the frame that
    /// uses the picture is recorded.
    pub fn draw(
        &mut self,
        compositor: &mut Compositor,
        gpu: &crate::Gpu,
        videos: &[&VideoFrames],
        room: Option<opal_model::theme::SafeArea>,
        (width, height): (u32, u32),
    ) -> Option<Layer> {
        let mut under: Option<Layer> = None;
        for (at, video) in videos.iter().enumerate() {
            let slot = &mut self.layers[at % 2];
            if slot
                .as_ref()
                .is_none_or(|layer| layer.size() != (width, height))
            {
                *slot = Some(Layer::new(&gpu.device, width, height));
            }
            let target = slot.clone()?;
            let background = match &under {
                Some(under) => BackgroundRef::VideoOver(video, under),
                None => BackgroundRef::Video(video, &NO_FILTERS),
            };
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("videos beneath"),
                });
            compositor.draw(
                &mut encoder,
                &Frame {
                    to: Side {
                        layer: None,
                        background: Some(background),
                        room,
                    },
                    mix: 1.0,
                    ..Frame::default()
                },
                &[(&target.view, crate::renderer::LAYER_FORMAT)],
                (width, height),
            );
            gpu.gate.submit(|| gpu.queue.submit([encoder.finish()]));
            under = Some(target);
        }
        under
    }
}

/// No filters, for video given without any.
pub static NO_FILTERS: FilterChain = FilterChain(Vec::new());

/// One side of a frame: a slide layer over a background.
#[derive(Clone, Copy, Debug, Default)]
pub struct Side<'a> {
    /// The slide layer, drawn at the target's size.
    pub layer: Option<&'a Layer>,
    /// What is behind it.
    pub background: Option<BackgroundRef<'a>>,
    /// The safe area its slide keeps to, when it draws itself inside
    /// one: a video on its page goes inside the same.
    pub room: Option<opal_model::theme::SafeArea>,
}

/// What to draw in one frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame<'a> {
    /// The picture transitioning out.
    pub from: Side<'a>,
    /// The picture transitioning in (or shown).
    pub to: Side<'a>,
    /// The new picture's footer when it stays still through the
    /// transition (drawn over it, fading in as it goes), at the targets'
    /// size. `None` when the footer takes part (it is in the layers).
    pub footer: Option<&'a Layer>,
    /// The old picture's footer when it stays still, fading out as `footer`
    /// fades in.
    pub from_footer: Option<&'a Layer>,
    /// Eased progress: 0 shows `from`, 1 shows `to`.
    pub mix: f32,
    /// The transition between them.
    pub transition: Transition,
    /// Fade to black: 0 shows the picture, 1 is fully black.
    pub black: f32,
    /// A layer over everything, black included (an alert's band).
    pub overlay: Option<&'a Layer>,
    /// The alert's words when they stand still, over its band.
    pub overlay_words: Option<&'a Layer>,
    /// How far up (negative) or down the band moves to be out of sight,
    /// in fractions of the height; 0 for one that fades instead.
    pub overlay_shift: f32,
    /// How far the alert has come in, 0 to 1: the band first, then its
    /// still words (and back the other way as it goes).
    pub overlay_mix: f32,
    /// An alert's scrolling words, over the overlay, faded with it.
    pub ticker: Option<TickerFrame<'a>>,
    /// Draw the key instead of the picture: how much of each pixel the
    /// picture covers, white on black, for a vision mixer's keyer. Pictures
    /// for keying have no backgrounds.
    pub key: bool,
    /// Keep the picture's transparency instead of drawing it over black:
    /// straight (not premultiplied) alpha, for a stream a vision mixer
    /// keys over cameras. Fading to black fades to transparent.
    pub alpha: bool,
    /// Elapsed seconds for animated backgrounds (such as animated gradients).
    pub time: f32,
}

impl Frame<'_> {
    /// How the shader finishes each pixel: 0 the picture over black, 1 the
    /// key, 2 the picture with its transparency.
    fn mode(&self) -> f32 {
        if self.key {
            1.0
        } else if self.alpha {
            2.0
        } else {
            0.0
        }
    }
}

/// An alert's scrolling words for one frame.
#[derive(Clone, Copy, Debug)]
pub struct TickerFrame<'a> {
    /// The words on one line, as tall as the band.
    pub layer: &'a Layer,
    /// The band the words show in, in pixels: left, top, right, bottom.
    pub band: [f32; 4],
    /// The words' left edge, in pixels.
    pub left: f32,
}

/// Composites frames into render targets. Keep one per render thread: the
/// uniform buffer is not shared.
pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    modules: Vec<(&'static str, wgpu::ShaderModule)>,
    pipelines: Vec<((&'static str, wgpu::TextureFormat), wgpu::RenderPipeline)>,
    no_video: Nv12Textures,
    no_layer: Layer,
}

impl Compositor {
    /// Creates a compositor on the shared device.
    #[must_use]
    pub fn new(gpu: &crate::Gpu) -> Self {
        let device = &gpu.device;
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let mut entries = vec![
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
        ];
        entries.extend((2..=14).map(texture_entry));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("compositor"),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("compositor"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("compositor"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("compositor uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            device: device.clone(),
            queue: gpu.queue.clone(),
            layout,
            pipeline_layout,
            sampler,
            uniforms,
            modules: Vec::new(),
            pipelines: Vec::new(),
            no_video: Nv12Textures::black(device, &gpu.queue),
            // A 1 × 1 transparent layer stands in for "no slide" and "no
            // image". New textures are zeroed: transparent black.
            no_layer: Layer::new(device, 1, 1),
        }
    }

    fn pipeline(
        &mut self,
        shader: &TransitionShader,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        let key = (shader.name, format);
        if let Some((_, pipeline)) = self.pipelines.iter().find(|(k, _)| *k == key) {
            return pipeline.clone();
        }
        let module = if let Some((_, module)) = self.modules.iter().find(|(n, _)| *n == shader.name)
        {
            module.clone()
        } else {
            let module = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(shader.name),
                    source: wgpu::ShaderSource::Wgsl(
                        format!(
                            "{PRELUDE}\n{VIGNETTE_WGSL}\n{SPACE}\n{}\n{ENDING}",
                            shader.wgsl
                        )
                        .into(),
                    ),
                });
            self.modules.push((shader.name, module.clone()));
            module
        };
        let pipeline = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(shader.name),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        self.pipelines.push((key, pipeline.clone()));
        pipeline
    }

    /// Builds every transition's pipeline for `format` now, so the first
    /// use of a transition on a live output does not stall a frame.
    pub fn prepare(&mut self, format: wgpu::TextureFormat) {
        for kind in TransitionKind::ALL {
            let _ = self.pipeline(&shader_for(kind), format);
        }
    }

    /// Records `frame` into every target. All targets must have the same
    /// size, `target_size` in pixels; slide layers and
    /// image backgrounds should have been drawn at the targets' size.
    pub fn draw(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame<'_>,
        targets: &[(&wgpu::TextureView, wgpu::TextureFormat)],
        target_size: (u32, u32),
    ) {
        let target_aspect = target_size.0 as f32 / target_size.1.max(1) as f32;
        let shared = match (&frame.from.background, &frame.to.background) {
            (Some(a), Some(b)) => a.same(b),
            (None, None) => true,
            _ => false,
        };
        let shader = shader_for(frame.transition.kind);
        let (from_side, from_textures) = self.side(&frame.from, target_aspect);
        let (to_side, to_textures) = self.side(&frame.to, target_aspect);
        self.queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&Uniforms {
                from: from_side,
                to: to_side,
                state: [
                    frame.mix.clamp(0.0, 1.0),
                    frame.black.clamp(0.0, 1.0),
                    if shared { 1.0 } else { 0.0 },
                    target_aspect,
                ],
                params: shader.params,
                size: [
                    target_size.0 as f32,
                    target_size.1 as f32,
                    if frame.overlay.is_some() { 1.0 } else { 0.0 },
                    frame.mode(),
                ],
                ticker_band: frame.ticker.map_or([0.0; 4], |ticker| ticker.band),
                ticker: frame.ticker.map_or([0.0; 4], |ticker| {
                    let (width, height) = ticker.layer.size();
                    [ticker.left, width as f32, height as f32, 1.0]
                }),
                overlay_motion: overlay_motion(frame.overlay_mix, frame.overlay_shift),
                time: [frame.time, 0.0, 0.0, 0.0],
            }),
        );
        let from_layer = frame.from.layer.unwrap_or(&self.no_layer);
        let to_layer = frame.to.layer.unwrap_or(&self.no_layer);
        let overlay_layer = frame.overlay.unwrap_or(&self.no_layer);
        let ticker_layer = frame.ticker.map_or(&self.no_layer, |ticker| ticker.layer);
        let footer_layer = frame.footer.unwrap_or(&self.no_layer);
        let words_layer = frame.overlay_words.unwrap_or(&self.no_layer);
        let from_footer_layer = frame.from_footer.unwrap_or(&self.no_layer);
        let views = [
            &from_textures.0,
            &from_textures.1,
            &from_textures.2,
            &to_textures.0,
            &to_textures.1,
            &to_textures.2,
            &from_layer.view,
            &to_layer.view,
            &overlay_layer.view,
            &ticker_layer.view,
            &footer_layer.view,
            &words_layer.view,
            &from_footer_layer.view,
        ];
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: self.uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&self.sampler),
            },
        ];
        for (binding, view) in (2..).zip(views) {
            entries.push(wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            });
        }
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("compositor"),
            layout: &self.layout,
            entries: &entries,
        });
        for (view, format) in targets {
            let pipeline = self.pipeline(&shader, *format);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// A side's uniforms and its background's textures (Y, UV, image).
    fn side(
        &self,
        side: &Side<'_>,
        target_aspect: f32,
    ) -> (
        SideUniform,
        (wgpu::TextureView, wgpu::TextureView, wgpu::TextureView),
    ) {
        let mut uniform = SideUniform {
            matrix: ColourStep::IDENTITY.matrix.to_gpu().0,
            offset: [0.0; 4],
            crop: [1.0, 1.0, 0.0, 0.0],
            colour: [0.0; 4],
            vignette: [0.0; 4],
            kind: [0.0; 4],
            grad_params: [0.0; 4],
            grad_meta: [0.0; 4],
            grad_colours: [[0.0; 4]; MAX_GRADIENT_STOPS],
            grad_stops: [[0.0; 4]; 2],
        };
        let mut textures = (
            self.no_video.y.clone(),
            self.no_video.uv.clone(),
            self.no_layer.view.clone(),
        );
        // A video over a picture is a video, with the picture around it.
        let (background, around) = match side.background {
            Some(BackgroundRef::VideoOver(video, around)) => {
                (Some(BackgroundRef::Video(video, &NO_FILTERS)), Some(around))
            }
            other => (other, None),
        };
        if let Some(around) = around {
            // Until the video has a picture, the one around it is all.
            uniform.kind = [3.0, 1.0, 0.0, 0.0];
            textures.2 = around.view.clone();
        }
        match background {
            None | Some(BackgroundRef::VideoOver(..)) => {}
            Some(BackgroundRef::Colour(colour)) => {
                uniform.kind[0] = 1.0;
                uniform.colour = colour.0.map(|v| f32::from(v) / 255.0);
            }
            Some(BackgroundRef::Video(video, filters)) => {
                if let Some(ring) = video.ring() {
                    let placement = video.placement();
                    let (scale, offset) = crop(
                        &placement,
                        ring.width as f32 / ring.height as f32,
                        target_aspect,
                        side.room.filter(|_| placement.within.is_some()),
                    );
                    uniform.crop = [scale[0], scale[1], offset[0], offset[1]];
                    let colour = placement.background.unwrap_or([0, 0, 0, 255]);
                    uniform.colour = colour.map(|v| f32::from(v) / 255.0);
                    let latest = ring.latest();
                    textures.0 = latest.y.clone();
                    textures.1 = latest.uv.clone();
                    uniform.kind[0] = 2.0;
                    let step = filters.cheap_step();
                    let (matrix, offset) = step.matrix.to_gpu();
                    uniform.matrix = matrix;
                    uniform.offset = offset;
                    uniform.vignette = [step.vignette[0], step.vignette[1], step.noise, 0.0];
                }
            }
            Some(BackgroundRef::Image(layer)) => {
                uniform.kind[0] = 3.0;
                textures.2 = layer.view.clone();
            }
            Some(BackgroundRef::Gradient(gradient)) => {
                uniform.kind[0] = 4.0;
                uniform.colour = gradient.backdrop_colour.0.map(|v| f32::from(v) / 255.0);
                let effect = match gradient.effect {
                    GradientEffect::Wave => 1.0,
                    GradientEffect::Flow => 2.0,
                    GradientEffect::Swirl => 3.0,
                    GradientEffect::Pulse => 4.0,
                };
                uniform.grad_params = [
                    if gradient.radial { 1.0 } else { 0.0 },
                    effect,
                    if gradient.radial {
                        gradient.radius.max(0.001)
                    } else {
                        gradient.angle_deg.to_radians()
                    },
                    gradient.duration.max(0.1),
                ];
                let count = gradient.stops.len().clamp(2, MAX_GRADIENT_STOPS);
                uniform.grad_meta = [
                    gradient.centre[0],
                    gradient.centre[1],
                    count as f32,
                    gradient.opacity.clamp(0.0, 1.0),
                ];
                for (i, (at, colour)) in gradient.stops.iter().take(MAX_GRADIENT_STOPS).enumerate()
                {
                    uniform.grad_colours[i] = *colour;
                    uniform.grad_stops[i / 4][i % 4] = *at;
                }
                let step = gradient.filters.cheap_step();
                let (matrix, offset) = step.matrix.to_gpu();
                uniform.matrix = matrix;
                uniform.offset = offset;
                uniform.vignette = [step.vignette[0], step.vignette[1], step.noise, 0.0];
            }
        }
        (uniform, textures)
    }
}

/// Scale and offset from the target's coordinates to the video's, so the
/// video sits where `placement` puts it: covering the target around its
/// focal point, contained, or stretched.
#[allow(
    clippy::cast_possible_truncation,
    reason = "fractions of the screen, well within f32"
)]
fn crop(
    placement: &opal_model::media::VideoPlacement,
    video_aspect: f32,
    target_aspect: f32,
    room: Option<opal_model::theme::SafeArea>,
) -> ([f32; 2], [f32; 2]) {
    // Inside a safe area, the page sits whole in the middle of that.
    let room = room
        .map(|room| room.rect(opal_model::theme::Size::new(1.0, 1.0)))
        .filter(|room| room.width > 0.0 && room.height > 0.0);
    let (scale, offset) = match room {
        Some(room) => {
            let aspect = f64::from(target_aspect) * room.width / room.height;
            let (scale, offset) = placement.rect(f64::from(video_aspect), aspect);
            (
                [scale[0] * room.width, scale[1] * room.height],
                [
                    room.x + offset[0] * room.width,
                    room.y + offset[1] * room.height,
                ],
            )
        }
        None => placement.rect(f64::from(video_aspect), f64::from(target_aspect)),
    };
    let axis = |scale: f64, offset: f64| {
        let scale = scale.max(1e-6);
        ((1.0 / scale) as f32, (-offset / scale) as f32)
    };
    let (sx, ox) = axis(scale[0], offset[0]);
    let (sy, oy) = axis(scale[1], offset[1]);
    ([sx, sy], [ox, oy])
}

#[cfg(test)]
mod tests {
    use super::{crop, shader_for};
    use crate::transition::TransitionKind;
    use opal_model::media::{VideoFit, VideoPlacement};

    fn cover(video_aspect: f32, target_aspect: f32) -> ([f32; 2], [f32; 2]) {
        crop(
            &VideoPlacement::default(),
            video_aspect,
            target_aspect,
            None,
        )
    }

    #[test]
    fn a_video_on_a_page_goes_inside_the_safe_area_the_page_keeps_to() {
        use opal_model::media::PageBox;
        use opal_model::theme::SafeArea;
        // The right half of a page as wide as the screen.
        let placement = VideoPlacement {
            within: Some(PageBox {
                x: 0.5,
                y: 0.0,
                width: 0.5,
                height: 1.0,
                aspect: 16.0 / 9.0,
            }),
            ..VideoPlacement::default()
        };
        // Where the video's left and top edges, and its size, are on the
        // screen.
        let placed = |room| {
            let (scale, offset) = crop(&placement, 4.0 / 3.0, 16.0 / 9.0, room);
            [
                -offset[0] / scale[0],
                -offset[1] / scale[1],
                1.0 / scale[0],
                1.0 / scale[1],
            ]
        };
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
        assert!(near(placed(None), [0.5, 0.0, 0.5, 1.0]));
        // A tenth in from every edge, the page is four fifths the size.
        assert!(near(
            placed(Some(SafeArea::uniform(0.1))),
            [0.5, 0.1, 0.4, 0.8]
        ));
    }

    #[test]
    fn contained_video_leaves_bars() {
        let placement = VideoPlacement {
            fit: VideoFit::Contain,
            ..VideoPlacement::default()
        };
        // 4:3 on 16:9: the video's x runs 0 to 1 across the middle three
        // quarters of the screen.
        let (scale, offset) = crop(&placement, 4.0 / 3.0, 16.0 / 9.0, None);
        assert!((scale[0] - 4.0 / 3.0).abs() < 1e-6);
        assert!((offset[0] + 1.0 / 6.0).abs() < 1e-6);
        assert!((scale[1] - 1.0).abs() < 1e-6 && offset[1].abs() < 1e-6);
    }

    #[test]
    fn cover_crops_the_long_side() {
        // 16:9 video on a 4:3 screen keeps full height and crops the sides.
        let (scale, offset) = cover(16.0 / 9.0, 4.0 / 3.0);
        assert!((scale[1] - 1.0).abs() < 1e-6);
        assert!((scale[0] - 0.75).abs() < 1e-6);
        assert!((offset[0] - 0.125).abs() < 1e-6);
        // 16:9 video on a 32:9 screen keeps full width and crops top and bottom.
        let (scale, offset) = cover(16.0 / 9.0, 32.0 / 9.0);
        assert!((scale[0] - 1.0).abs() < 1e-6);
        assert!((scale[1] - 0.5).abs() < 1e-6);
        assert!((offset[1] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn every_transition_has_a_shader() {
        for kind in TransitionKind::ALL {
            let shader = shader_for(kind);
            assert!(shader.wgsl.contains("fn transition("), "{kind:?}");
        }
    }
}

/// An alert's motion for the compositor, `mix` of the way in: its band's
/// offset (towards `shift` while out of sight), how much of the band shows,
/// and how much of its still words. The band takes the first 60% of the
/// way, easing in; the words the last half, so they fade in as the band
/// settles and out before it leaves.
fn overlay_motion(mix: f32, shift: f32) -> [f32; 4] {
    let mix = mix.clamp(0.0, 1.0);
    let band = (mix / 0.6).min(1.0);
    // Ease out: quick to move, gentle to settle.
    let eased = 1.0 - (1.0 - band).powi(3);
    let words = ((mix - 0.5) / 0.5).clamp(0.0, 1.0);
    if shift == 0.0 {
        [0.0, eased, words, 0.0]
    } else {
        [
            (1.0 - eased) * shift,
            if mix > 0.0 { 1.0 } else { 0.0 },
            words,
            0.0,
        ]
    }
}

#[cfg(test)]
mod overlay_motion_tests {
    use super::overlay_motion;

    #[test]
    fn the_band_comes_first_and_the_words_after() {
        // Out of sight, below.
        assert_eq!(overlay_motion(0.0, 0.3)[0], 0.3);
        // Part way: the band is moving in, the words not yet there.
        let early = overlay_motion(0.3, 0.3);
        assert!(early[0] > 0.0 && early[0] < 0.3);
        assert_eq!(early[2], 0.0);
        // The band is in place before the words are whole.
        let late = overlay_motion(0.8, 0.3);
        assert!(late[0].abs() < 1e-6);
        assert!(late[2] > 0.0 && late[2] < 1.0);
        assert_eq!(overlay_motion(1.0, 0.3)[2], 1.0);
        // In the middle it fades instead of moving.
        assert_eq!(overlay_motion(0.3, 0.0)[0], 0.0);
        assert!(overlay_motion(0.3, 0.0)[1] < 1.0);
    }
}
