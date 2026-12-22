//! Replays and key bindings: any text parses or gives an error, and a
//! replay that parses is the same after writing it out and reading it back.
#![no_main]

use libfuzzer_sys::fuzz_target;
use noir_core::replay::Replay;

fuzz_target!(|text: &str| {
    let mut binds = Default::default();
    let _ = noir_core::input::apply_bindings(&mut binds, text);
    if let Ok(replay) = Replay::parse(text) {
        assert_eq!(Replay::parse(&replay.to_text()), Ok(replay));
    }
});
