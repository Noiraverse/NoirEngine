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
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var shadow_map: texture_depth_2d_array;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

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
    var shade = vec3<f32>(g.light.w + (1.0 - g.light.w) * lit);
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
