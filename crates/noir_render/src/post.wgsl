// Post effects for 3D scenes: bloom (a bright pass at quarter size, then
// Gaussian blurs) and ACES tone mapping from the HDR image to the screen.

struct Params {
    exposure: f32,
    bloom: f32,
    threshold: f32,
    pad: f32,
};

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var glow: texture_2d<f32>;

struct V {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> V {
    let c = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: V;
    out.clip = vec4<f32>(c * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2<f32>(c.x, 1.0 - c.y);
    return out;
}

// Keeps what is brighter than the threshold, averaging a 4x4 block of the
// full-size image into each quarter-size pixel.
@fragment
fn fs_bright(v: V) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(src));
    var c = vec3<f32>(0.0);
    for (var i = 0; i < 4; i++) {
        let o = vec2<f32>(f32(i & 1) * 2.0 - 1.0, f32(i >> 1u) * 2.0 - 1.0) * t;
        c += textureSample(src, samp, v.uv + o).rgb;
    }
    return vec4<f32>(max(c / 4.0 - vec3<f32>(p.threshold), vec3<f32>(0.0)), 1.0);
}

fn blur(uv: vec2<f32>, step: vec2<f32>) -> vec4<f32> {
    let w = array<f32, 5>(0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    var c = textureSample(src, samp, uv).rgb * w[0];
    for (var i = 1; i < 5; i++) {
        let o = step * f32(i);
        c += (textureSample(src, samp, uv + o).rgb + textureSample(src, samp, uv - o).rgb) * w[i];
    }
    return vec4<f32>(c, 1.0);
}

@fragment
fn fs_blur_x(v: V) -> @location(0) vec4<f32> {
    return blur(v.uv, vec2<f32>(1.0 / f32(textureDimensions(src).x), 0.0));
}

@fragment
fn fs_blur_y(v: V) -> @location(0) vec4<f32> {
    return blur(v.uv, vec2<f32>(0.0, 1.0 / f32(textureDimensions(src).y)));
}

@fragment
fn fs_tonemap(v: V) -> @location(0) vec4<f32> {
    let hdr = textureSample(src, samp, v.uv).rgb + textureSample(glow, samp, v.uv).rgb * p.bloom;
    let x = hdr * p.exposure;
    // ACES filmic curve, Narkowicz's fit.
    let mapped = clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(mapped, 1.0);
}
