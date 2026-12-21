// Instanced 3D meshes with one directional light.

struct Globals {
    view_proj: mat4x4<f32>,
    // xyz: direction toward the light; w: ambient share (0..1).
    light: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;

struct In {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(7) tint: vec3<f32>,
    // Translation and uniform scale.
    @location(2) at: vec4<f32>,
    // Yaw, pitch and roll in radians.
    @location(3) rot: vec3<f32>,
    @location(4) color: vec4<f32>,
};

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
};

// Yaw about Y, then pitch about X, then roll about Z: R = Ry * Rx * Rz.
fn rotation(r: vec3<f32>) -> mat3x3<f32> {
    let cy = cos(r.x); let sy = sin(r.x);
    let cp = cos(r.y); let sp = sin(r.y);
    let cr = cos(r.z); let sr = sin(r.z);
    let ry = mat3x3<f32>(vec3(cy, 0.0, -sy), vec3(0.0, 1.0, 0.0), vec3(sy, 0.0, cy));
    let rx = mat3x3<f32>(vec3(1.0, 0.0, 0.0), vec3(0.0, cp, sp), vec3(0.0, -sp, cp));
    let rz = mat3x3<f32>(vec3(cr, sr, 0.0), vec3(-sr, cr, 0.0), vec3(0.0, 0.0, 1.0));
    return ry * rx * rz;
}

@vertex
fn vs_main(v: In) -> Out {
    // Built here rather than on the CPU: 100,000 matrices a frame is GPU work.
    let r = rotation(v.rot);
    let world = r * (v.pos * v.at.w) + v.at.xyz;
    var out: Out;
    out.clip = g.view_proj * vec4<f32>(world, 1.0);
    out.normal = r * v.normal;
    out.color = vec4<f32>(v.color.rgb * v.tint, v.color.a);
    return out;
}

@fragment
fn fs_main(v: Out) -> @location(0) vec4<f32> {
    let lit = max(dot(normalize(v.normal), g.light.xyz), 0.0);
    let shade = g.light.w + (1.0 - g.light.w) * lit;
    return vec4<f32>(v.color.rgb * shade, v.color.a);
}
