//! Renders the sample offscreen on this machine's GPU.
//!
//! Pixel hashes are stable on one machine and driver, but may differ between
//! GPUs and drivers, so these tests compare renders with each other rather
//! than with a hash pinned in the source.

use std::sync::{Mutex, PoisonError};

use noir_core::sample;
use noir_render::{Offscreen, pixel_hash, sample_frame};

/// Held by a test while it has a GPU device open, as in `scenes.rs`. This file
/// crashed once in CI on Windows with a device open in each test at once.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn offscreen() -> Option<Offscreen> {
    match Offscreen::new(640, 360) {
        Ok(o) => Some(o),
        Err(e) => {
            assert!(e.0.contains("WARP") && e.0.contains("lavapipe"), "{e}");
            eprintln!("skipped: {e}");
            None
        }
    }
}

#[test]
fn sample_frame_renders_boxes_on_the_background() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut o) = offscreen() else { return };
    let world = sample::run(42, 60);
    let px = o.render(&sample_frame(&world)).unwrap();
    assert_eq!(px.len(), 640 * 360 * 4);

    let at = |x: usize, y: usize| &px[(y * 640 + x) * 4..][..4];
    let background = at(0, 0).to_vec();
    assert_eq!(background[3], 255);
    // The world is 320x180 drawn at 2x, so a box centered at (x, y) covers
    // the pixel at (2x, 2y).
    for (_, p) in world.query::<sample::Position>() {
        let (x, y) = ((p.x * 2.0) as usize, (p.y * 2.0) as usize);
        if x < 640 && y < 360 {
            assert_ne!(at(x, y), background.as_slice(), "no box at ({x}, {y})");
        }
    }
}

#[test]
fn same_state_gives_same_pixels() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut o) = offscreen() else { return };
    let frame = sample_frame(&sample::run(7, 30));
    let a = pixel_hash(&o.render(&frame).unwrap());
    let b = pixel_hash(&o.render(&frame).unwrap());
    assert_eq!(a, b);
    let other = pixel_hash(&o.render(&sample_frame(&sample::run(7, 31))).unwrap());
    assert_ne!(a, other, "a frame later should look different");
}
