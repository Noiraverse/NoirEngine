// Shared by mesh.wgsl and shadow.wgsl, which are appended to it.

struct In {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(7) tint: vec4<f32>,
    // Metallic and roughness from the mesh, and from the instance (below 0: use the mesh's).
    @location(8) mr: vec2<f32>,
    @location(11) uv: vec2<f32>,
    @location(14) uv2: vec2<f32>,
    // glTF alpha mode: below 0 opaque, 0 blended, above 0 cut out below it.
    @location(13) cutoff: f32,
    @location(2) at: vec3<f32>,
    @location(12) scale: vec3<f32>,
    // Yaw, pitch and roll in radians.
    @location(3) rot: vec3<f32>,
    // sRGB, a byte each, red lowest.
    @location(4) color: u32,
    // Metallic and roughness as two snorm16.
    @location(5) pbr: u32,
    // First of this instance's joint matrices, or 0xffffffff when not skinned.
    @location(6) joint_base: u32,
};

// Skinned meshes only, from a second vertex buffer, so other meshes stay lean.
struct SkinIn {
    @location(9) joints: vec4<u32>,
    @location(10) weights: vec4<f32>,
    // Where its moves by morph targets begin, and how many there are.
    @location(15) morph: vec2<u32>,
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


// Joint matrices, one per 4 texels (its columns), 256 to a row.
@group(1) @binding(0) var joints: texture_2d<f32>;

fn joint(i: u32) -> mat4x4<f32> {
    let at = vec2<u32>((i % 256u) * 4u, i / 256u);
    return mat4x4<f32>(textureLoad(joints, at, 0), textureLoad(joints, at + vec2<u32>(1u, 0u), 0),
        textureLoad(joints, at + vec2<u32>(2u, 0u), 0), textureLoad(joints, at + vec2<u32>(3u, 0u), 0));
}

const IDENTITY = mat4x4<f32>(vec4<f32>(1.0, 0.0, 0.0, 0.0), vec4<f32>(0.0, 1.0, 0.0, 0.0),
    vec4<f32>(0.0, 0.0, 1.0, 0.0), vec4<f32>(0.0, 0.0, 0.0, 1.0));

// The skinning matrix for a vertex: its joints' matrices blended by weight.
fn skin(b: u32, s: SkinIn) -> mat4x4<f32> {
    if (b == 0xffffffffu || dot(s.weights, vec4<f32>(1.0)) <= 0.0) {
        return IDENTITY;
    }
    return joint(b + s.joints.x) * s.weights.x + joint(b + s.joints.y) * s.weights.y
        + joint(b + s.joints.z) * s.weights.z + joint(b + s.joints.w) * s.weights.w;
}

// What morph targets do to each vertex: how far one moves it and which weight that has, then how
// it turns the normal.
@group(1) @binding(1) var moves: texture_2d<f32>;

struct Shape {
    pos: vec3<f32>,
    normal: vec3<f32>,
};

// The vertex in the shape that its mesh has now.
fn morphed(v: In, s: SkinIn) -> Shape {
    var out = Shape(v.pos, v.normal);
    for (var k = 0u; k < s.morph.y; k++) {
        let i = s.morph.x + 2u * k;
        let by = textureLoad(moves, vec2<u32>(i % 1024u, i / 1024u), 0);
        // After the joints, four to a texel.
        let w = v.joint_base * 16u + u32(by.w);
        let weight = textureLoad(joints, vec2<u32>((w / 4u) % 1024u, w / 4096u), 0)[w % 4u];
        if (weight != 0.0) {
            out.pos += by.xyz * weight;
            out.normal += textureLoad(moves, vec2<u32>((i + 1u) % 1024u, (i + 1u) / 1024u), 0).xyz * weight;
        }
    }
    return out;
}
