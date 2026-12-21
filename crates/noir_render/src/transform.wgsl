// Shared by mesh.wgsl and shadow.wgsl, which are appended to it.

struct In {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(7) tint: vec3<f32>,
    // Metallic and roughness from the mesh, and from the instance (below 0: use the mesh's).
    @location(8) mr: vec2<f32>,
    // Translation and uniform scale.
    @location(2) at: vec4<f32>,
    // Yaw, pitch and roll in radians.
    @location(3) rot: vec3<f32>,
    @location(4) color: vec4<f32>,
    @location(5) pbr: vec2<f32>,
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

