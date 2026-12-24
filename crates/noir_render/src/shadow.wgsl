// Depth-only pass that renders meshes from the sun into one shadow cascade, or from a light.

@group(0) @binding(0) var<uniform> cascade: mat4x4<f32>;

fn seen(v: In, pos: vec3<f32>) -> vec4<f32> {
    return cascade * vec4<f32>(rotation(v.rot) * (pos * v.scale) + v.at, 1.0);
}

fn posed(v: In, s: SkinIn) -> vec3<f32> {
    return (skin(v.joint_base, s) * vec4<f32>(morphed(v, s).pos, 1.0)).xyz;
}

@vertex
fn vs_shadow(v: In) -> @builtin(position) vec4<f32> {
    return seen(v, v.pos);
}

@vertex
fn vs_shadow_skinned(v: In, s: SkinIn) -> @builtin(position) vec4<f32> {
    return seen(v, posed(v, s));
}

// Parts with holes, such as leaves and fences, which cast the shadow of what is left.
@group(2) @binding(0) var base_tex: texture_2d<f32>;
@group(2) @binding(5) var map_sampler: sampler;

// As mesh.wgsl has it.
struct Material {
    emissive: vec4<f32>,
    more: vec4<f32>,
};
@group(2) @binding(6) var<uniform> material: Material;

struct Cut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) uv2: vec2<f32>,
    @location(2) alpha: f32,
    @location(3) @interpolate(flat) cutoff: f32,
};

@vertex
fn vs_cut(v: In) -> Cut {
    return Cut(seen(v, v.pos), v.uv, v.uv2, v.tint.a, v.cutoff);
}

@vertex
fn vs_cut_skinned(v: In, s: SkinIn) -> Cut {
    return Cut(seen(v, posed(v, s)), v.uv, v.uv2, v.tint.a, v.cutoff);
}

@fragment
fn fs_cut(v: Cut) {
    let uv = select(v.uv, v.uv2, (u32(material.more.w) & 1u) != 0u);
    if (v.alpha * textureSample(base_tex, map_sampler, uv).a < v.cutoff) {
        discard;
    }
}
