//! Checks the mixer's output on devices that don't run at 48 kHz, looping
//! music, and Ogg files.

use noir_audio::{Clip, Mixer, RATE, load_ogg};
use noir_core::audio::{Bus, PlaySound};

fn mixer(clip: Clip, bus: Bus) -> Mixer {
    let mut m = Mixer::new();
    m.add("s", clip);
    m.play(&PlaySound {
        frame: 0,
        sound: "s".into(),
        volume: 1.0,
        pan: 0.0,
        bus,
        pitch: 1.0,
        held: false,
    })
    .unwrap();
    m
}

/// Noise next to a tone of `hz` in `out`, in dB: what is left after taking
/// away the sine that fits best.
fn noise(out: &[[f32; 2]], hz: f64, rate: f64) -> f64 {
    let w = std::f64::consts::TAU * hz / rate;
    let n = out.len() as f64;
    let (mut s, mut c) = (0.0, 0.0);
    for (i, o) in out.iter().enumerate() {
        s += f64::from(o[0]) * (w * i as f64).sin() * 2.0 / n;
        c += f64::from(o[0]) * (w * i as f64).cos() * 2.0 / n;
    }
    let (mut wrong, mut tone) = (0.0, 0.0);
    for (i, o) in out.iter().enumerate() {
        let want = s * (w * i as f64).sin() + c * (w * i as f64).cos();
        wrong += (f64::from(o[0]) - want).powi(2);
        tone += want * want;
    }
    10.0 * (wrong / tone).log10()
}

/// PLAYBACK-7: picking the nearest sample hissed on 44.1 kHz devices.
#[test]
fn tones_are_clean_on_a_44100_hz_device() {
    for (hz, most) in [(440.0, -55.0), (1000.0, -45.0), (4000.0, -25.0)] {
        let tone = |i: u32| (std::f64::consts::TAU * hz * f64::from(i) / f64::from(RATE)).sin();
        let clip = Clip((0..RATE * 2).map(|i| [tone(i) as f32 * 0.5; 2]).collect());
        let mut out = vec![[0.0; 2]; 44_100];
        mixer(clip, Bus::Sfx).render(&mut out, 44_100);
        let db = noise(&out, hz, 44_100.0);
        assert!(db < most, "{hz} Hz: noise at {db:.1} dB");
    }
}

/// CODE-15: a clip shorter than one output step used to read past its end.
#[test]
fn very_short_music_loops() {
    let mut out = vec![[0.0; 2]; 100];
    mixer(Clip(vec![[0.5; 2]; 2]), Bus::Music).render(&mut out, 8_000);
    assert!(out.iter().all(|s| s[0] > 0.3));
}

/// PLAYBACK-16: the encoder's padding used to play as a gap at every loop.
#[test]
fn ogg_music_ends_where_the_file_says() {
    let clip = load_ogg(include_bytes!("data/loop.ogg")).unwrap();
    assert_eq!(clip.0.len(), 24_000, "0.5 s at 48 kHz");
}

/// PLAYBACK-17: the right ear used to get the center channel.
#[test]
fn surround_ogg_plays_front_left_and_right() {
    let clip = load_ogg(include_bytes!("data/surround.ogg")).unwrap();
    let peak = |c: usize| clip.0.iter().map(|s| s[c].abs()).fold(0.0, f32::max);
    assert!((peak(0) - 0.5).abs() < 0.05, "left {}", peak(0));
    assert!((peak(1) - 0.25).abs() < 0.05, "right {}", peak(1));
}
