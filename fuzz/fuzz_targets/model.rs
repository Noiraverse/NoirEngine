//! glTF and GLB models: a damaged file is an error, and one that loads has
//! only triangles, parts, joints and poses that exist.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| noir_render::fuzzing::model(bytes));
