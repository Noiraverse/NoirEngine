//! PNG images, and the JPEGs inside models: any bytes decode to an image of
//! the size it says, or give an error.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok((w, h, rgba)) = noir_render::decode_png(bytes) {
        assert_eq!(rgba.len(), (w * h * 4) as usize);
    }
    noir_render::fuzzing::jpeg(bytes);
});
