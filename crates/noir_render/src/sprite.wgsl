// Instanced 2D sprites: one quad per instance, drawn as a 4-vertex triangle strip.

struct Light {
    // x, y, radius, and 1 when things cast shadows in it.
    at: vec4<f32>,
    // Linear color times intensity.
    color: vec4<f32>,
};

struct Camera {
    // World units to clip space: clip = world * scale + offset.
    scale: vec2<f32>,
    offset: vec2<f32>,
    // x: ambient, y: light count, z: 1 when lighting is on.
    ambient: vec4<f32>,
    lights: array<Light, 16>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
// For each light, a row of directions. For each of them: where the light meets something, where it
// would come out behind it, how far it gets into it, and the number of the side it hits.
@group(0) @binding(1) var shadows: texture_2d<f32>;
@group(1) @binding(0) var sprite_texture: texture_2d<f32>;
@group(1) @binding(1) var sprite_sampler: sampler;

struct Instance {
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) color: vec4<f32>,
    // Texture rectangle: min.xy, max.zw, in 0..1 texture coordinates.
    @location(3) uv: vec4<f32>,
    // Radians about the center, turning +x toward +y.
    @location(4) angle: f32,
    // 1 for sprites the 2D lights shade.
    @location(5) lit: f32,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) world: vec2<f32>,
    @location(3) lit: f32,
};

// Row 0 turns a color byte into linear light (x) and alpha (y). From row 1 on,
// each texel is the texture rectangle of one look.
@group(2) @binding(0) var table: texture_2d<f32>;

struct Quad {
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    // sRGB bytes.
    @location(2) color: vec4<u32>,
    @location(3) angle: f32,
    @location(4) look: u32,
};

@vertex
fn vs_quad(@builtin(vertex_index) vertex: u32, quad: Quad) -> VertexOut {
    let c = quad.color;
    var inst: Instance;
    inst.pos = quad.pos;
    inst.size = quad.size;
    inst.color = vec4<f32>(
        textureLoad(table, vec2<u32>(c.r, 0u), 0).x,
        textureLoad(table, vec2<u32>(c.g, 0u), 0).x,
        textureLoad(table, vec2<u32>(c.b, 0u), 0).x,
        textureLoad(table, vec2<u32>(c.a, 0u), 0).y,
    );
    inst.uv = textureLoad(table, vec2<u32>(quad.look % 256u, 1u + quad.look / 256u), 0);
    inst.angle = quad.angle;
    inst.lit = 1.0;
    return place(vertex, inst);
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, inst: Instance) -> VertexOut {
    return place(vertex, inst);
}

fn place(vertex: u32, inst: Instance) -> VertexOut {
    let corner = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    let half = inst.size * 0.5;
    let d = corner * inst.size - half;
    let c = cos(inst.angle);
    let s = sin(inst.angle);
    let world = inst.pos + half + vec2<f32>(c * d.x - s * d.y, s * d.x + c * d.y);
    var out: VertexOut;
    out.clip = vec4<f32>(world * camera.scale + camera.offset, 0.0, 1.0);
    out.color = inst.color;
    out.uv = mix(inst.uv.xy, inst.uv.zw, corner);
    out.world = world;
    out.lit = inst.lit;
    return out;
}

// How much of a light still gets as far as `d`, when it meets `hit`.
fn beyond(hit: vec4<f32>, d: f32) -> f32 {
    if (d >= hit.y) {
        return 0.0;
    }
    return clamp(1.0 - (d - hit.x) / hit.z, 0.0, 1.0);
}

// How much of light `i` gets to a place `to` away from it.
fn reaches(i: u32, to: vec2<f32>, d: f32) -> f32 {
    let steps = 1024u;
    let turn = (atan2(to.y, to.x) / 6.28318531 + 0.5) * f32(steps) - 0.5;
    let first = floor(turn);
    let a = textureLoad(shadows, vec2<u32>(u32(first + f32(steps)) % steps, i), 0);
    let b = textureLoad(shadows, vec2<u32>(u32(first + f32(steps) + 1.0) % steps, i), 0);
    let part = turn - first;
    if (a.w == b.w && a.w > 0.0) {
        // On a straight side, 1 / distance changes evenly from one direction to the next.
        let near = 1.0 / mix(1.0 / a.x, 1.0 / b.x, part);
        return beyond(vec4<f32>(near, mix(a.y, b.y, part), a.z, a.w), d);
    }
    return mix(beyond(a, d), beyond(b, d), part);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    var c = textureSample(sprite_texture, sprite_sampler, in.uv) * in.color;
    if (in.lit > 0.5 && camera.ambient.z > 0.5) {
        var light = vec3<f32>(camera.ambient.x);
        for (var i = 0u; i < u32(camera.ambient.y); i++) {
            let l = camera.lights[i];
            let to = in.world - l.at.xy;
            let d = length(to);
            var fade = clamp(1.0 - d / l.at.z, 0.0, 1.0);
            fade *= fade;
            if (l.at.w > 0.5 && fade > 0.0) {
                fade *= reaches(i, to, d);
            }
            light += l.color.rgb * fade;
        }
        c = vec4<f32>(c.rgb * light, c.a);
    }
    return c;
}
