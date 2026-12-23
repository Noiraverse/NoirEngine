//! Sound for NoirEngine.
//!
//! [`Mixer`] is a software mixer: it holds clips, plays [`PlaySound`]
//! requests from `noir_core::audio`, and renders stereo `f32` samples. It
//! never touches a sound card, so tests render audio offline and check it.
//! [`Output`] connects a mixer to the default sound device.
//!
//! Clips come from WAV files ([`load_wav`]) or from the built-in synth
//! sounds ([`BUILT_IN`]), so a game can make noise without any audio files.

#![deny(missing_docs)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use noir_core::audio::{Bus, PlaySound, Wanted};

/// Sample rate clips are stored at.
pub const RATE: u32 = 48_000;

/// Sounds every mixer has without loading anything.
pub const BUILT_IN: [&str; 6] = ["blip", "hit", "coin", "jump", "explosion", "tone"];

/// Stereo samples at [`RATE`].
#[derive(Debug, Clone)]
pub struct Clip(pub Vec<[f32; 2]>);

impl Clip {
    /// Length in seconds.
    pub fn seconds(&self) -> f32 {
        self.0.len() as f32 / RATE as f32
    }
}

/// A square or sine wave sweeping from `f0` to `f1` Hz, with a quick attack
/// and a linear fade out.
fn sweep(seconds: f32, f0: f32, f1: f32, square: bool, volume: f32) -> Clip {
    let n = (seconds * RATE as f32) as usize;
    let mut phase = 0.0f32;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / n as f32;
            phase = (phase + (f0 + (f1 - f0) * t) / RATE as f32).fract();
            let wave = if square {
                if phase < 0.5 { 1.0 } else { -1.0 }
            } else {
                (phase * std::f32::consts::TAU).sin()
            };
            let env = (i as f32 / 96.0).min(1.0) * (1.0 - t);
            let s = wave * env * volume;
            [s, s]
        })
        .collect();
    Clip(samples)
}

/// Noise from a fixed-seed generator, so the clip is the same every time.
fn noise(seconds: f32, volume: f32) -> Clip {
    let n = (seconds * RATE as f32) as usize;
    let mut x = 0x1234_5678u32;
    let samples = (0..n)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let t = i as f32 / n as f32;
            let s = (x as f32 / u32::MAX as f32 * 2.0 - 1.0) * (1.0 - t) * (1.0 - t) * volume;
            [s, s]
        })
        .collect();
    Clip(samples)
}

/// One of the [`BUILT_IN`] sounds.
pub fn synth(name: &str) -> Option<Clip> {
    Some(match name {
        "blip" => sweep(0.06, 880.0, 880.0, true, 0.25),
        "hit" => sweep(0.10, 220.0, 110.0, true, 0.3),
        "coin" => {
            let mut c = sweep(0.05, 988.0, 988.0, true, 0.25);
            c.0.extend(sweep(0.15, 1319.0, 1319.0, true, 0.25).0);
            c
        }
        "jump" => sweep(0.15, 300.0, 700.0, true, 0.25),
        "explosion" => noise(0.5, 0.6),
        "tone" => sweep(1.0, 440.0, 440.0, false, 0.4),
        _ => return None,
    })
}

/// Decodes a WAV file (8, 16, 24 or 32-bit integer, or 32-bit float; mono
/// or stereo; any sample rate) into a clip at [`RATE`].
pub fn load_wav(bytes: &[u8]) -> Result<Clip, String> {
    let mut r =
        hound::WavReader::new(bytes).map_err(|e| format!("not a WAV file we can read: {e}"))?;
    let spec = r.spec();
    if !(1..=32).contains(&spec.bits_per_sample) {
        return Err(format!(
            "the WAV file says {} bits per sample; 8 to 32 work.",
            spec.bits_per_sample
        ));
    }
    let mono: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>()
                .map(|s| s.map(|s| s as f32 * scale))
                .collect()
        }
    }
    .map_err(|e| format!("the WAV data is damaged: {e}"))?;
    to_clip(&mono, spec.channels.max(1) as usize, 1, spec.sample_rate)
}

/// Decodes an Ogg Vorbis file into a clip at the mixer's rate.
pub fn load_ogg(bytes: &[u8]) -> Result<Clip, String> {
    headers::check(bytes)?;
    let mut r = lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("not an Ogg Vorbis file we can read: {e}"))?;
    let (ch, rate) = (
        r.ident_hdr.audio_channels.max(1) as usize,
        r.ident_hdr.audio_sample_rate,
    );
    let mut samples = Vec::new();
    while let Some(packet) = r
        .read_dec_packet_itl()
        .map_err(|e| format!("the Ogg data is damaged: {e}"))?
    {
        samples.extend(packet.into_iter().map(|s| f32::from(s) / 32_768.0));
    }
    // The encoder pads the last packet; the file says where the sound ends,
    // and playing the padding leaves a gap each time music loops.
    // (Padding is under one block of 8,192; a bigger difference is several
    // songs joined in one file, which play in full.)
    let decoded = samples.len() / ch;
    let end = r.get_last_absgp().map_or(decoded, |end| end as usize);
    if end < decoded && decoded - end <= 8192 {
        samples.truncate(end * ch);
    }
    // Vorbis orders 3 channels, and 5 or more, as left, center, right.
    let right = if ch == 3 || ch >= 5 { 2 } else { 1 };
    to_clip(&samples, ch, right, rate)
}

/// Interleaved samples with `ch` channels at `rate` Hz, as a stereo clip
/// at [`RATE`]. Mono plays on both sides. `right` is the channel for the
/// right side; the others past the first are dropped.
/// A rate outside 1 kHz to 768 kHz is an error: 0 crashed the resampler, and
/// a rate of a few Hz would stretch a short file into gigabytes (CODE-2).
fn to_clip(samples: &[f32], ch: usize, right: usize, rate: u32) -> Result<Clip, String> {
    if !(1_000..=768_000).contains(&rate) {
        return Err(format!(
            "the sound file says its sample rate is {rate} Hz; 1,000 to 768,000 Hz work."
        ));
    }
    let frames: Vec<[f32; 2]> = samples
        .chunks_exact(ch)
        .map(|f| [f[0], f[right.min(ch - 1)]])
        .collect();
    if rate == RATE || frames.is_empty() {
        return Ok(Clip(frames));
    }
    // Linear resampling: plenty for game sound effects.
    let step = rate as f64 / RATE as f64;
    let n = (frames.len() as f64 / step) as usize;
    Ok(Clip(
        (0..n)
            .map(|i| {
                let pos = i as f64 * step;
                let (a, t) = (pos as usize, (pos.fract()) as f32);
                let b = (a + 1).min(frames.len() - 1);
                [0, 1].map(|c| frames[a][c] + (frames[b][c] - frames[a][c]) * t)
            })
            .collect(),
    ))
}

type Load = fn(&[u8]) -> Result<Clip, String>;

/// What reads a sound file, by its extension.
fn loader(path: &Path) -> Option<Load> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "wav" => Some(load_wav),
        "ogg" => Some(load_ogg),
        _ => None,
    }
}

struct Voice {
    clip: Arc<Clip>,
    /// Position in clip samples; fractional when the output rate differs.
    pos: f64,
    gain: [f32; 2],
    /// How many times as fast as recorded.
    pitch: f64,
    bus: Bus,
    /// For the music that a world holds on to.
    held: Option<Held>,
}

/// How loud a held track is on its way to where it should be.
struct Held {
    sound: String,
    level: f32,
    target: f32,
    /// How much the level may change in a second.
    speed: f32,
    /// Whether the game still names this track. If so it goes on, also when it can't be heard.
    wanted: bool,
}

impl Held {
    /// The level one sample later.
    fn next(&mut self, seconds: f32) -> f32 {
        let step = self.speed * seconds;
        self.level += (self.target - self.level).clamp(-step, step);
        self.level
    }
}

/// Mixes the sounds that are playing into one stereo stream.
pub struct Mixer {
    clips: HashMap<String, Arc<Clip>>,
    voices: Vec<Voice>,
    /// Sound-effect bus volume, 0 to 1.
    pub sfx_volume: f32,
    /// Music bus volume, 0 to 1.
    pub music_volume: f32,
    /// Volume of everything, 0 to 1.
    pub master_volume: f32,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

impl Mixer {
    /// A mixer that knows the built-in sounds.
    pub fn new() -> Self {
        let clips = BUILT_IN
            .iter()
            .map(|n| (n.to_string(), Arc::new(synth(n).expect("built-in"))))
            .collect();
        Mixer {
            clips,
            voices: Vec::new(),
            sfx_volume: 1.0,
            music_volume: 1.0,
            master_volume: 1.0,
        }
    }

    /// Adds or replaces a clip.
    pub fn add(&mut self, name: &str, clip: Clip) {
        self.clips.insert(name.to_string(), Arc::new(clip));
    }

    /// Loads every `.wav` in `dir`, named by file stem (`sounds/hit.wav` is
    /// `hit`). A missing folder is fine; a bad file is an error that names it.
    pub fn load_dir(&mut self, dir: &Path) -> Result<usize, String> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Ok(0);
        };
        let mut n = 0;
        for path in entries.flatten().map(|e| e.path()) {
            if loader(&path).is_some() {
                let bytes = std::fs::read(&path)
                    .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
                n += usize::from(self.load_file(&path, &bytes)?);
            }
        }
        Ok(n)
    }

    /// Adds the sound in a `.wav` or `.ogg` file's `bytes`, named by its
    /// file stem. Returns false for any other kind of file.
    pub fn load_file(&mut self, path: &Path, bytes: &[u8]) -> Result<bool, String> {
        let Some(load) = loader(path) else {
            return Ok(false);
        };
        let clip = load(bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        self.add(name, clip);
        Ok(true)
    }

    /// Whether a clip named `name` is loaded.
    pub fn has(&self, name: &str) -> bool {
        self.clips.contains_key(name)
    }

    /// Starts a sound. Errors name the sound and what exists.
    pub fn play(&mut self, req: &PlaySound) -> Result<(), String> {
        if req.held && (req.sound.is_empty() || self.has(&req.sound)) {
            return Ok(()); // `follow` plays it.
        }
        let clip = self.clips.get(&req.sound).ok_or_else(|| {
            let mut names: Vec<&str> = self.clips.keys().map(|s| s.as_str()).collect();
            names.sort();
            format!(
                "no sound `{}`. Known sounds: {}. Add one as sounds/{}.wav next to the scene.",
                req.sound,
                names.join(", "),
                req.sound
            )
        })?;
        if req.bus == Bus::Music {
            self.voices
                .retain(|v| v.bus != Bus::Music || v.held.is_some());
        }
        // Equal-power pan: the sound is as loud in the middle as at the sides.
        let angle = (req.pan + 1.0) * std::f32::consts::FRAC_PI_4;
        self.voices.push(Voice {
            clip: clip.clone(),
            pos: 0.0,
            gain: [angle.cos() * req.volume, angle.sin() * req.volume],
            pitch: f64::from(req.pitch),
            bus: req.bus,
            held: None,
        });
        Ok(())
    }

    /// Plays the music that a world wants now, and sets the volumes. Call it every frame: it only
    /// changes what differs. A track that isn't there is silent, and [`Mixer::play`] says so when
    /// it gets the log's entry.
    pub fn follow(&mut self, wanted: &Wanted) {
        if let Some(v) = wanted.volumes {
            (self.master_volume, self.music_volume, self.sfx_volume) = (v.all, v.music, v.sounds);
        }
        let speed = |fade: f32| if fade > 0.0 { 1.0 / fade } else { f32::MAX };
        let track = wanted.music.as_ref().filter(|m| !m.sound.is_empty());
        let mut there = false;
        for held in self.voices.iter_mut().filter_map(|v| v.held.as_mut()) {
            let mine = track.filter(|m| m.sound == held.sound);
            there |= mine.is_some();
            held.wanted = mine.is_some();
            held.target = mine.map_or(0.0, |m| m.volume);
            if let Some(m) = &wanted.music {
                held.speed = speed(m.fade);
            }
        }
        let Some(m) = track else { return };
        if there {
            return;
        }
        let Some(clip) = self.clips.get(&m.sound) else {
            return;
        };
        let middle = std::f32::consts::FRAC_1_SQRT_2;
        self.voices
            .retain(|v| v.bus != Bus::Music || v.held.is_some());
        self.voices.push(Voice {
            clip: clip.clone(),
            pos: 0.0,
            gain: [middle, middle],
            pitch: 1.0,
            bus: Bus::Music,
            held: Some(Held {
                sound: m.sound.clone(),
                level: 0.0,
                target: m.volume,
                speed: speed(m.fade),
                wanted: true,
            }),
        });
    }

    /// Sounds playing right now.
    pub fn playing(&self) -> usize {
        self.voices.len()
    }

    /// Mixes the next `out.len()` stereo samples at `rate` Hz. The output
    /// never goes past ±1: loud mixes are squeezed by a soft limiter
    /// instead of clipping.
    pub fn render(&mut self, out: &mut [[f32; 2]], rate: u32) {
        out.fill([0.0, 0.0]);
        let step = RATE as f64 / rate as f64;
        let second = 1.0 / rate as f32;
        let (sfx, music) = (
            self.sfx_volume * self.master_volume,
            self.music_volume * self.master_volume,
        );
        for v in &mut self.voices {
            let bus = if v.bus == Bus::Music { music } else { sfx };
            let len = v.clip.0.len();
            for o in out.iter_mut() {
                let looping = v.bus == Bus::Music && len > 0;
                if v.pos as usize >= len {
                    if !looping {
                        break;
                    }
                    // A clip shorter than one step can need more than one lap.
                    v.pos %= len as f64;
                }
                // Between two samples when the device's rate isn't the clip's.
                let (i, t) = (v.pos as usize, v.pos.fract() as f32);
                let a = v.clip.0[i];
                let b = match v.clip.0.get(i + 1) {
                    Some(&b) => b,
                    None if looping => v.clip.0[0],
                    None => a,
                };
                let level = v.held.as_mut().map_or(1.0, |h| h.next(second));
                for c in 0..2 {
                    o[c] += (a[c] + (b[c] - a[c]) * t) * v.gain[c] * bus * level;
                }
                v.pos += step * v.pitch;
            }
        }
        self.voices.retain(|v| match &v.held {
            Some(h) => h.wanted || h.level > 0.0,
            None => v.bus == Bus::Music || (v.pos as usize) < v.clip.0.len(),
        });
        for o in out.iter_mut() {
            *o = o.map(limit);
        }
    }
}

/// Leaves quiet samples alone and bends loud ones smoothly toward ±1.
fn limit(x: f32) -> f32 {
    const KNEE: f32 = 0.8;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        // tanh rounds to exactly 1.0 for big inputs in f32, so cap just below.
        x.signum() * (KNEE + (1.0 - KNEE) * ((a - KNEE) / (1.0 - KNEE)).tanh()).min(0.999)
    }
}

mod headers;

#[cfg_attr(not(feature = "device"), path = "no_output.rs")]
mod output;
pub use output::Output;

#[cfg(test)]
mod tests {
    use super::*;

    /// The loudest sample of the next `seconds`.
    fn loudest(m: &mut Mixer, seconds: f32) -> f32 {
        let mut out = vec![[0.0; 2]; (seconds * RATE as f32) as usize];
        m.render(&mut out, RATE);
        out.iter().map(|s| s[0].abs()).fold(0.0, f32::max)
    }

    #[test]
    fn held_music_fades_and_goes_on() {
        use noir_core::audio::{Music, Volumes};
        let mut m = Mixer::new();
        for (name, v) in [("calm", 0.5), ("boss", 0.25)] {
            m.add(name, Clip(vec![[v; 2]; 1000]));
        }
        let want = |sound: &str, volume| Wanted {
            music: Some(Music {
                sound: sound.into(),
                volume,
                fade: 1.0,
            }),
            volumes: None,
        };
        let full = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.01, "{a} and not {b}");
        m.follow(&want("calm", 1.0));
        near(loudest(&mut m, 0.5), full * 0.5);
        for _ in 0..3 {
            m.follow(&want("calm", 1.0)); // asked again each frame, and still one voice
        }
        near(loudest(&mut m, 1.0), full);
        m.follow(&want("calm", 0.5));
        loudest(&mut m, 0.6);
        near(loudest(&mut m, 0.1), full * 0.5);
        assert_eq!(m.playing(), 1);
        m.follow(&want("boss", 1.0));
        assert_eq!(m.playing(), 2, "one fades out while the other fades in");
        loudest(&mut m, 1.1);
        assert_eq!(m.playing(), 1);
        near(loudest(&mut m, 0.1), full * 0.5);
        let mut quiet = want("boss", 1.0);
        quiet.volumes = Some(Volumes {
            all: 0.5,
            music: 0.5,
            sounds: 1.0,
        });
        m.follow(&quiet);
        near(loudest(&mut m, 0.1), full * 0.5 * 0.25);
        m.follow(&want("", 1.0));
        loudest(&mut m, 1.1);
        assert_eq!(m.playing(), 0);
        // Without the component, what a game in Rust plays goes on.
        m.play(&req("calm", 1.0, 0.0, Bus::Music)).unwrap();
        m.follow(&Wanted::default());
        assert_eq!(m.playing(), 1);
        let mut gone = req("none", 1.0, 0.0, Bus::Music);
        gone.held = true;
        assert!(m.play(&gone).unwrap_err().contains("Known sounds"));
    }

    #[test]
    fn a_higher_pitch_ends_sooner() {
        let mut m = Mixer::new();
        m.add("beep", Clip(vec![[0.5; 2]; RATE as usize]));
        for (pitch, seconds) in [(1.0, 1.0), (2.0, 0.5), (0.5, 2.0)] {
            let mut r = req("beep", 1.0, 0.0, Bus::Sfx);
            r.pitch = pitch;
            m.play(&r).unwrap();
            loudest(&mut m, seconds - 0.01);
            assert_eq!(m.playing(), 1, "{pitch}");
            loudest(&mut m, 0.02);
            assert_eq!(m.playing(), 0, "{pitch}");
        }
    }

    #[test]
    fn silent_music_goes_on() {
        use noir_core::audio::Music;
        let mut m = Mixer::new();
        // Each sample says where it is in the clip.
        let clip = (0..4 * RATE).map(|i| [i as f32 / (4 * RATE) as f32; 2]);
        m.add("long", Clip(clip.collect()));
        let want = |volume| Wanted {
            music: Some(Music {
                sound: "long".into(),
                volume,
                fade: 0.0,
            }),
            volumes: None,
        };
        for volume in [1.0, 0.0] {
            m.follow(&want(volume));
            loudest(&mut m, 1.0);
        }
        assert_eq!(m.playing(), 1);
        m.follow(&want(1.0));
        let now = loudest(&mut m, 0.01) / std::f32::consts::FRAC_1_SQRT_2;
        assert!((now - 0.5).abs() < 0.01, "after two of four seconds: {now}");
    }

    fn req(sound: &str, volume: f32, pan: f32, bus: Bus) -> PlaySound {
        PlaySound {
            frame: 0,
            sound: sound.into(),
            volume,
            pan,
            pitch: 1.0,
            bus,
            held: false,
        }
    }

    fn peak(buf: &[[f32; 2]], c: usize) -> f32 {
        buf.iter().map(|s| s[c].abs()).fold(0.0, f32::max)
    }

    #[test]
    fn built_ins_play_and_finish() {
        let mut m = Mixer::new();
        for name in BUILT_IN {
            m.play(&req(name, 1.0, 0.0, Bus::Sfx)).unwrap();
        }
        let mut buf = vec![[0.0; 2]; RATE as usize * 2];
        m.render(&mut buf, RATE);
        assert!(peak(&buf, 0) > 0.1);
        assert_eq!(m.playing(), 0, "every built-in is under 2 s");
    }

    #[test]
    fn many_loud_voices_never_clip() {
        let mut m = Mixer::new();
        for _ in 0..64 {
            m.play(&req("explosion", 1.0, 0.0, Bus::Sfx)).unwrap();
        }
        let mut buf = vec![[0.0; 2]; 4800];
        m.render(&mut buf, 44_100);
        assert!(peak(&buf, 0) < 1.0 && peak(&buf, 0) > 0.9);
    }

    #[test]
    fn pan_and_buses() {
        let mut m = Mixer::new();
        m.play(&req("tone", 1.0, -1.0, Bus::Sfx)).unwrap();
        let mut buf = vec![[0.0; 2]; 4800];
        m.render(&mut buf, RATE);
        assert!(peak(&buf, 0) > 0.3 && peak(&buf, 1) < 1e-6);
        m.sfx_volume = 0.0;
        m.render(&mut buf, RATE);
        assert_eq!(peak(&buf, 0), 0.0);
        m.play(&req("tone", 1.0, 0.0, Bus::Music)).unwrap();
        m.render(&mut buf, RATE);
        assert!(peak(&buf, 0) > 0.1, "music has its own volume");
    }

    #[test]
    fn music_loops_and_replaces_music() {
        let mut m = Mixer::new();
        m.play(&req("blip", 1.0, 0.0, Bus::Music)).unwrap();
        m.play(&req("tone", 1.0, 0.0, Bus::Music)).unwrap();
        let mut buf = vec![[0.0; 2]; RATE as usize * 3];
        m.render(&mut buf, RATE);
        assert_eq!(m.playing(), 1);
        assert!(
            peak(&buf[RATE as usize * 2 + 4800..RATE as usize * 2 + 9600], 0) > 0.1,
            "still looping in its third second"
        );
    }

    #[test]
    fn wav_round_trip_and_errors() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 24_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::new(&mut bytes, spec).unwrap();
        for i in 0..2400 {
            w.write_sample(if i % 2 == 0 { 16384i16 } else { -16384 })
                .unwrap();
        }
        w.finalize().unwrap();
        let clip = load_wav(bytes.get_ref()).unwrap();
        assert_eq!(clip.0.len(), 4800, "0.1 s at 48 kHz");
        assert!((clip.0[0][0] - 0.5).abs() < 1e-3 && clip.0[0][0] == clip.0[0][1]);
        assert!(load_wav(b"RIFF....nope").is_err());
        // CODE-2: a 0 Hz header used to panic with "capacity overflow".
        let mut zero = bytes.get_ref().clone();
        zero[24..32].fill(0); // sample rate and byte rate
        let err = load_wav(&zero).unwrap_err();
        assert!(err.contains("0 Hz"), "{err}");
        let err = Mixer::new()
            .play(&req("boop", 1.0, 0.0, Bus::Sfx))
            .unwrap_err();
        assert!(
            err.contains("boop") && err.contains("blip") && err.contains("sounds/boop.wav"),
            "{err}"
        );
    }
}
