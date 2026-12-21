// Instanced 3D meshes with one directional light (the sun) and up to
// eight point and spot lights.

struct Light {
    // xyz: position; w: range.
    at: vec4<f32>,
    // rgb: linear color times intensity; w: cos of the spot's outer angle, or below -1 for a point light.
    color: vec4<f32>,
    // xyz: direction the spot shines in; w: cos of its inner angle.
    dir: vec4<f32>,
};

struct Globals {
    view_proj: mat4x4<f32>,
    // xyz: direction toward the sun; w: ambient share (0..1).
    light: vec4<f32>,
    count: vec4<u32>,
    lights: array<Light, 8>,
    // The sun's shadow cascades: light-space matrices, how far from the
    // camera each reaches (w: 1 when shadows are on), and the size of one
    // shadow-map texel in meters.
    cascades: array<mat4x4<f32>, 3>,
    splits: vec4<f32>,
    texel: vec4<f32>,
    eye: vec4<f32>,
    // Sky: w of `sky_top` is 0 for none, 1 for the gradient, 2 for the image.
    inv_view_proj: mat4x4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_ground: vec4<f32>,
    // Spherical-harmonic irradiance from the sky (sky.rs).
    sh: array<vec4<f32>, 9>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var shadow_map: texture_depth_2d_array;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(0) @binding(3) var sky_image: texture_2d<f32>;
@group(0) @binding(4) var sky_sampler: sampler;

const PI: f32 = 3.14159265;

fn sky(d: vec3<f32>) -> vec3<f32> {
    if (g.sky_top.w > 1.5) {
        let uv = vec2<f32>(atan2(d.x, -d.z) / (2.0 * PI), acos(clamp(d.y, -1.0, 1.0)) / PI);
        return textureSampleLevel(sky_image, sky_sampler, uv, 0.0).rgb;
    }
    if (d.y >= 0.0) {
        return mix(g.sky_horizon.rgb, g.sky_top.rgb, sqrt(d.y));
    }
    return mix(g.sky_horizon.rgb, g.sky_ground.rgb, sqrt(-d.y));
}

// The sky's light on a white surface facing `n`; white with no sky.
fn ambient(n: vec3<f32>) -> vec3<f32> {
    if (g.sky_top.w < 0.5) {
        return vec3<f32>(1.0);
    }
    let b = array<f32, 9>(
        0.282095, 0.488603 * n.y, 0.488603 * n.z, 0.488603 * n.x,
        1.092548 * n.x * n.y, 1.092548 * n.y * n.z, 0.315392 * (3.0 * n.z * n.z - 1.0),
        1.092548 * n.x * n.z, 0.546274 * (n.x * n.x - n.y * n.y));
    var e = vec3<f32>(0.0);
    for (var i = 0u; i < 9u; i++) {
        e += g.sh[i].rgb * b[i];
    }
    return max(e, vec3<f32>(0.0));
}

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

// One triangle that covers the screen, at the far plane.
@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    var out: SkyOut;
    out.clip = vec4<f32>(p, 1.0, 1.0);
    out.ndc = p;
    return out;
}

@fragment
fn fs_sky(v: SkyOut) -> @location(0) vec4<f32> {
    let near = g.inv_view_proj * vec4<f32>(v.ndc, 0.0, 1.0);
    let far = g.inv_view_proj * vec4<f32>(v.ndc, 1.0, 1.0);
    return vec4<f32>(sky(normalize(far.xyz / far.w - near.xyz / near.w)), 1.0);
}

// 1 where the sun reaches this point, 0 in shadow, soft at edges.
fn sunlight(world: vec3<f32>, n: vec3<f32>) -> f32 {
    if (g.splits.w < 0.5) {
        return 1.0;
    }
    let d = distance(world, g.eye.xyz);
    if (d > g.splits.z) {
        return 1.0;
    }
    var c = 0u;
    if (d > g.splits.x) { c = 1u; }
    if (d > g.splits.y) { c = 2u; }
    // Nudge along the normal by a texel and a half so flat surfaces don't shadow themselves.
    let p = g.cascades[c] * vec4<f32>(world + n * g.texel[c] * 1.5, 1.0);
    let uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv, c, p.z - 0.001);
}


struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
};

@vertex
fn vs_main(v: In) -> Out {
    // Built here rather than on the CPU: 100,000 matrices a frame is GPU work.
    let r = rotation(v.rot);
    let world = r * (v.pos * v.at.w) + v.at.xyz;
    var out: Out;
    out.clip = g.view_proj * vec4<f32>(world, 1.0);
    out.normal = r * v.normal;
    out.color = vec4<f32>(v.color.rgb * v.tint, v.color.a);
    out.world = world;
    return out;
}

@fragment
fn fs_main(v: Out) -> @location(0) vec4<f32> {
    let n = normalize(v.normal);
    var lit = max(dot(n, g.light.xyz), 0.0);
    if (lit > 0.0) {
        lit *= sunlight(v.world, n);
    }
    var shade = ambient(n) * g.light.w + vec3<f32>((1.0 - g.light.w) * lit);
    for (var i = 0u; i < g.count.x; i++) {
        let l = g.lights[i];
        let to = l.at.xyz - v.world;
        let d = length(to);
        let dir = to / max(d, 1e-4);
        let fade = clamp(1.0 - d / l.at.w, 0.0, 1.0);
        var cone = 1.0;
        if (l.color.w >= -1.0) {
            cone = smoothstep(l.color.w, l.dir.w, dot(-dir, l.dir.xyz));
        }
        shade += l.color.rgb * max(dot(n, dir), 0.0) * fade * fade * cone;
    }
    return vec4<f32>(v.color.rgb * shade, v.color.a);
}
