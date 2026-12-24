// Instanced 3D meshes with one directional light (the sun) and up to
// eight point and spot lights.

struct Light {
    // xyz: position; w: range.
    at: vec4<f32>,
    // rgb: linear color times intensity; w: cos of the spot's outer angle, or below -1 for a point light.
    color: vec4<f32>,
    // xyz: direction the spot shines in; w: cos of its inner angle.
    dir: vec4<f32>,
    // x: its first view in `lamps`, or below 0 without shadows; y: a texel's size at 1 m.
    shadow: vec4<f32>,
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
    // What each color byte is in linear light, 4 to a row, then as alpha.
    // One array, because WebGL2 has no arrays of arrays.
    tones: array<vec4<f32>, 128>,
    // What the lights with shadows see: one view for a spot, six for a point light.
    lamps: array<mat4x4<f32>, 16>,
    // The sun's color, times its brightness.
    sun: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var shadow_map: texture_depth_2d_array;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(0) @binding(3) var sky_image: texture_2d<f32>;
@group(0) @binding(4) var sky_sampler: sampler;
@group(0) @binding(5) var lamp_map: texture_depth_2d_array;
// The mesh part's textures, each white where it has none: base color,
// roughness (green) and metallic (blue), normals, emitted light, and how much
// sky light gets in (red).
@group(2) @binding(0) var base_tex: texture_2d<f32>;
@group(2) @binding(1) var rough_tex: texture_2d<f32>;
@group(2) @binding(2) var normal_tex: texture_2d<f32>;
@group(2) @binding(3) var emissive_tex: texture_2d<f32>;
@group(2) @binding(4) var occlusion_tex: texture_2d<f32>;
@group(2) @binding(5) var map_sampler: sampler;

struct Material {
    // rgb: emitted light; w: how far the normal map bends the surface.
    emissive: vec4<f32>,
    // x: how much the occlusion map counts; y: 1 with a normal map; z: 1 when unlit;
    // w: a bit for each texture that is laid out by `uv2`, then one for glass.
    more: vec4<f32>,
};
@group(2) @binding(6) var<uniform> material: Material;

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


// The same for a point or spot light, `d` away in the direction `dir`.
fn lamplight(l: Light, world: vec3<f32>, n: vec3<f32>, dir: vec3<f32>, d: f32) -> f32 {
    if (l.shadow.x < 0.0) {
        return 1.0;
    }
    let texel = d * l.shadow.y;
    let at = world + (n * 1.5 + dir) * texel;
    var view = u32(l.shadow.x);
    if (l.color.w < -1.0) {
        // Faces go x, -x, y, -y, z, -z.
        let v = at - l.at.xyz;
        let a = abs(v);
        if (a.x >= a.y && a.x >= a.z) {
            view += select(0u, 1u, v.x < 0.0);
        } else if (a.y >= a.z) {
            view += select(2u, 3u, v.y < 0.0);
        } else {
            view += select(4u, 5u, v.z < 0.0);
        }
    }
    let p = g.lamps[view] * vec4<f32>(at, 1.0);
    let uv = vec2<f32>(0.5 + 0.5 * p.x / p.w, 0.5 - 0.5 * p.y / p.w);
    return textureSampleCompareLevel(lamp_map, shadow_sampler, uv, view, p.z / p.w);
}

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
    @location(3) mr: vec2<f32>,
    @location(4) uv: vec2<f32>,
    // The mesh's own alpha, apart from the instance's in `color`.
    @location(5) alpha: f32,
    @location(6) @interpolate(flat) cutoff: f32,
    // 1 where metallic and roughness are the mesh's own, so its map counts.
    @location(7) @interpolate(flat) own_mr: vec2<f32>,
    @location(8) uv2: vec2<f32>,
};

fn tone(table: u32, byte: u32) -> f32 {
    return g.tones[table * 64u + byte / 4u][byte % 4u];
}

@vertex
fn vs_main(v: In) -> Out {
    return vertex(v, v.pos, v.normal);
}

@vertex
fn vs_skinned(v: In, s: SkinIn) -> Out {
    let m = skin(v.joint_base, s);
    let a = m[0].xyz; let b = m[1].xyz; let c = m[2].xyz;
    // The inverse transpose up to scale, so stretched or mirrored joints keep normals square to faces.
    let turn = mat3x3<f32>(cross(b, c), cross(c, a), cross(a, b));
    let shape = morphed(v, s);
    let n = turn * shape.normal * select(1.0, -1.0, dot(a, turn[0]) < 0.0);
    return vertex(v, (m * vec4<f32>(shape.pos, 1.0)).xyz, n);
}

fn vertex(v: In, pos: vec3<f32>, normal: vec3<f32>) -> Out {
    // Built here rather than on the CPU: 100,000 matrices a frame is GPU work.
    let r = rotation(v.rot);
    let world = r * (pos * v.scale) + v.at;
    var out: Out;
    out.clip = g.view_proj * vec4<f32>(world, 1.0);
    // Each axis times the other two scales is dividing by its own, up to
    // scale, but a flat mesh (scale 0) doesn't divide by zero. That keeps
    // normals square to stretched faces.
    let s = v.scale;
    let flip = select(1.0, -1.0, s.x * s.y * s.z < 0.0);
    out.normal = r * (normal * s.yzx * s.zxy) * flip;
    let c = (vec4<u32>(v.color) >> vec4<u32>(0u, 8u, 16u, 24u)) & vec4<u32>(255u);
    let linear = vec3<f32>(tone(0u, c.r), tone(0u, c.g), tone(0u, c.b));
    out.color = vec4<f32>(linear * v.tint.rgb, tone(1u, c.a));
    out.alpha = v.tint.a;
    out.cutoff = v.cutoff;
    out.world = world;
    let pbr = unpack2x16snorm(v.pbr);
    out.mr = select(v.mr, pbr, pbr >= vec2<f32>(0.0));
    out.own_mr = select(vec2<f32>(1.0), vec2<f32>(0.0), pbr >= vec2<f32>(0.0));
    out.uv = v.uv;
    out.uv2 = v.uv2;
    return out;
}

// The glTF metallic-roughness BRDF (glTF 2.0 spec, appendix B): GGX
// distribution, height-correlated Smith visibility, Schlick Fresnel.
// Returns pi times (diffuse + specular) times N.L, so a white rough
// surface facing a light of strength 1 comes out near 1.
fn brdf(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, f0: vec3<f32>, c_diff: vec3<f32>, a: f32) -> vec3<f32> {
    let n_l = max(dot(n, l), 0.0);
    if (n_l <= 0.0) {
        return vec3<f32>(0.0);
    }
    let h = normalize(l + v);
    let n_v = max(dot(n, v), 1e-4);
    let n_h = max(dot(n, h), 0.0);
    let v_h = max(dot(v, h), 0.0);
    let f = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - v_h, 5.0);
    let a2 = a * a;
    let k = n_h * n_h * (a2 - 1.0) + 1.0;
    let d = a2 / (PI * k * k);
    let vis = 0.5 / max(n_l * sqrt(n_v * n_v * (1.0 - a2) + a2) + n_v * sqrt(n_l * n_l * (1.0 - a2) + a2), 1e-6);
    return ((vec3<f32>(1.0) - f) * c_diff + PI * f * d * vis) * n_l;
}

// `n` bent by the normal map. The directions its x and y point in come from
// how the texture lies on the triangle on screen, so models need no tangents.
fn bumped(n: vec3<f32>, world: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    let px = dpdx(world);
    let py = dpdy(world);
    let ux = dpdx(uv);
    let uy = dpdy(uv);
    let texel = textureSample(normal_tex, map_sampler, uv).xyz * 2.0 - 1.0;
    let side = select(-1.0, 1.0, ux.x * uy.y - uy.x * ux.y >= 0.0);
    var t = (px * uy.y - py * ux.y) * side;
    // The image's y points up, and v goes down.
    var b = (px * uy.x - py * ux.x) * side;
    t -= n * dot(n, t);
    b -= n * dot(n, b);
    let lengths = vec2<f32>(length(t), length(b));
    if (min(lengths.x, lengths.y) <= 0.0) {
        return n;
    }
    let bend = texel.xy * material.emissive.w;
    return normalize(t / lengths.x * bend.x + b / lengths.y * bend.y + n * max(texel.z, 1e-3));
}

// Whether a pipeline draws materials that are glass or lie by `uv2`. The rest
// skip the questions.
override RARE: bool = false;

// Where to sample the texture that has this bit in the material.
fn place(v: Out, map: u32) -> vec2<f32> {
    return select(v.uv, v.uv2, RARE && (u32(material.more.w) & map) != 0u);
}

@fragment
fn fs_main(v: Out, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let texel = textureSample(base_tex, map_sampler, place(v, 1u));
    let rough_metal = textureSample(rough_tex, map_sampler, place(v, 2u)).bg;
    let glow = textureSample(emissive_tex, map_sampler, place(v, 8u)).rgb * material.emissive.rgb;
    let open = mix(1.0, textureSample(occlusion_tex, map_sampler, place(v, 16u)).r, material.more.x);
    let face = normalize(v.normal);
    var bent = face;
    if (material.more.y > 0.5) {
        bent = bumped(face, v.world, place(v, 4u));
    }
    var alpha = v.color.a;
    if (v.cutoff == 0.0) {
        alpha *= v.alpha * texel.a;
    } else if (v.alpha * texel.a < v.cutoff) {
        discard;
    }
    // The back of a double-sided face is lit as its own side.
    let side = select(-1.0, 1.0, front);
    let n = bent * side;
    let view = normalize(g.eye.xyz - v.world);
    let base = v.color.rgb * texel.rgb;
    if (RARE && (u32(material.more.w) & 32u) != 0u) {
        // Dark or deeply colored glass lets less through.
        alpha = v.color.a * texel.a * (1.0 - (1.0 - v.alpha) * dot(base, vec3<f32>(1.0 / 3.0)));
    }
    if (material.more.z > 0.5) {
        return vec4<f32>(base, alpha);
    }
    let mr = v.mr * mix(vec2<f32>(1.0), rough_metal, v.own_mr);
    let metallic = clamp(mr.x, 0.0, 1.0);
    let rough = clamp(mr.y, 0.03, 1.0);
    let a = rough * rough;
    let f0 = mix(vec3<f32>(0.04), base, metallic);
    let c_diff = base * (1.0 - metallic);
    var color = vec3<f32>(0.0);
    let sun = brdf(n, view, g.light.xyz, f0, c_diff, a) * g.sun.rgb;
    if (any(sun > vec3<f32>(0.0))) {
        color += sun * (1.0 - g.light.w) * sunlight(v.world, face * side);
    }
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
        let lit = brdf(n, view, dir, f0, c_diff, a) * l.color.rgb * fade * fade * cone;
        if (any(lit > vec3<f32>(0.0))) {
            color += lit * lamplight(l, v.world, face * side, dir, d);
        }
    }
    // Ambient: diffuse from the sky's irradiance; specular from the sky in
    // the mirror direction, blurred toward its irradiance as roughness rises.
    // shortcut: no prefiltered environment map or split-sum lookup; add them if glossy metals need to look exact.
    let r = reflect(-view, n);
    var env = vec3<f32>(1.0);
    if (g.sky_top.w > 0.5) {
        env = mix(sky(r), ambient(r), rough);
    }
    let n_v = max(dot(n, view), 0.0);
    let f_amb = f0 + (max(vec3<f32>(1.0 - rough), f0) - f0) * pow(1.0 - n_v, 5.0);
    color += (c_diff * ambient(n) + f_amb * env) * g.light.w * open;
    return vec4<f32>(color + glow, alpha);
}
