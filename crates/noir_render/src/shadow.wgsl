// Depth-only pass that renders meshes from the sun into one shadow cascade.

@group(0) @binding(0) var<uniform> cascade: mat4x4<f32>;

@vertex
fn vs_shadow(v: In) -> @builtin(position) vec4<f32> {
    let world = rotation(v.rot) * (v.pos * v.at.w) + v.at.xyz;
    return cascade * vec4<f32>(world, 1.0);
}
