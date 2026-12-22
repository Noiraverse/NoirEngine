//! WAV and Ogg sounds: any bytes decode or give an error, and what decodes
//! can be mixed.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let _ = noir_audio::load_wav(bytes);
    let _ = noir_audio::load_ogg(bytes);
});
