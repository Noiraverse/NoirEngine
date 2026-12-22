// Depth-only pass that renders meshes from the sun into one shadow cascade.

@group(0) @binding(0) var<uniform> cascade: mat4x4<f32>;

@vertex
fn vs_shadow(v: In) -> @builtin(position) vec4<f32> {
    return cascade * vec4<f32>(rotation(v.rot) * (v.pos * v.axes * v.at.w) + v.at.xyz, 1.0);
}

@vertex
fn vs_shadow_skinned(v: In, s: SkinIn) -> @builtin(position) vec4<f32> {
    let local = (skin(v.joint_base, s) * vec4<f32>(v.pos, 1.0)).xyz;
    return cascade * vec4<f32>(rotation(v.rot) * (local * v.axes * v.at.w) + v.at.xyz, 1.0);
}
