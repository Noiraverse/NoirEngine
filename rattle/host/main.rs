//! Runs the same rules through Rattle and through NoirEngine's Rust, checks that every result
//! matches bit for bit, and times both. Exits with a panic on the first mismatch.

use std::hint::black_box;
use std::time::Instant;

use noir_core::{FIXED_DT, Rng};

#[repr(C)]
struct Pcg32 {
    state: u64,
    inc: u64,
}

unsafe extern "C" {
    safe fn noir_pcg32_new(seed: u64) -> Pcg32;
    safe fn noir_pcg32_next(rng: &mut Pcg32) -> u32;
    safe fn noir_bounce_axis(pos: &mut f32, vel: &mut f32, max: f32);
    // Rattle passes a slice as a pointer and a length.
    fn noir_pcg32_fill(rng: &mut Pcg32, out: *mut u32, len: usize);
}

fn fill(rng: &mut Pcg32, out: &mut [u32]) {
    // SAFETY: the pointer and length come from one live slice.
    unsafe { noir_pcg32_fill(rng, out.as_mut_ptr(), out.len()) }
}

/// The Rust twin of `noir_bounce_axis`: the inner loop of `noir_core::sample::bounce`.
fn bounce_axis(pos: &mut f32, vel: &mut f32, max: f32) {
    if *pos < 0.0 {
        *pos = -*pos;
        *vel = vel.abs();
    } else if *pos > max {
        *pos = 2.0 * max - *pos;
        *vel = -vel.abs();
    }
}

/// The sample's boxes for `frames` steps: integrate, then bounce on both axes. Returns every bit.
fn boxes(seed: u64, frames: u32, bounce: fn(&mut f32, &mut f32, f32)) -> Vec<u32> {
    let (w, h) = noir_core::sample::BOUNDS;
    let mut rng = Rng::new(seed);
    let mut b: Vec<[f32; 4]> = (0..noir_core::sample::ENTITY_COUNT)
        .map(|_| {
            let x = rng.range_f32(0.0, w);
            let y = rng.range_f32(0.0, h);
            [
                x,
                y,
                rng.range_f32(-120.0, 120.0),
                rng.range_f32(-120.0, 120.0),
            ]
        })
        .collect();
    for _ in 0..frames {
        for [x, y, vx, vy] in &mut b {
            *x += *vx * FIXED_DT;
            *y += *vy * FIXED_DT;
            bounce(x, vx, w);
            bounce(y, vy, h);
        }
    }
    b.iter().flatten().map(|f| f.to_bits()).collect()
}

fn time<T>(label: &str, run: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = black_box(run());
    println!(
        "{label:<24} {:>8.2} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    out
}

fn main() {
    for seed in 0..1_000 {
        let (mut ours, mut theirs) = (Rng::new(seed), noir_pcg32_new(seed));
        for i in 0..1_000 {
            assert_eq!(
                ours.next_u32(),
                noir_pcg32_next(&mut theirs),
                "rng seed {seed}, draw {i}"
            );
        }
    }
    for seed in 0..100 {
        assert_eq!(
            boxes(seed, 600, bounce_axis),
            boxes(seed, 600, |p, v, m| noir_bounce_axis(p, v, m)),
            "boxes seed {seed}"
        );
    }
    let (mut ours, mut theirs) = (Rng::new(9), noir_pcg32_new(9));
    let mut buf = vec![0; 10_000];
    fill(&mut theirs, &mut buf);
    assert!(buf.iter().all(|&x| x == ours.next_u32()), "fill");
    println!("match: 1,000,000 rng draws and 100 box runs of 600 frames");

    const DRAWS: u32 = 50_000_000;
    time("rng per call, Rust", || {
        let mut r = Rng::new(42);
        (0..DRAWS).fold(0u32, |a, _| a ^ black_box(r.next_u32()))
    });
    time("rng per call, Rattle", || {
        let mut r = noir_pcg32_new(42);
        (0..DRAWS).fold(0u32, |a, _| a ^ black_box(noir_pcg32_next(&mut r)))
    });
    let mut buf = vec![1u32; DRAWS as usize]; // nonzero, so the pages are mapped before timing
    time("rng fill, Rust", || {
        let mut r = Rng::new(42);
        buf.iter_mut().for_each(|x| *x = r.next_u32());
    });
    time("rng fill, Rattle", || fill(&mut noir_pcg32_new(42), &mut buf));
    time("boxes x20000, Rust", || boxes(42, 20_000, bounce_axis));
    time("boxes x20000, Rattle", || {
        boxes(42, 20_000, |p, v, m| noir_bounce_axis(p, v, m))
    });
}
