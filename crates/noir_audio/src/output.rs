//! Plays a [`Mixer`] on the default sound device.

use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

use crate::Mixer;

/// Keeps the sound stream open; sound stops when it's dropped.
pub struct Output {
    stream: cpal::Stream,
    /// The mixer the stream reads from; lock it to play sounds.
    pub mixer: Arc<Mutex<Mixer>>,
    /// Name of the output device.
    pub device: String,
}

impl Output {
    /// Opens the default output device and starts pulling samples from `mixer`.
    pub fn start(mixer: Mixer) -> Result<Output, String> {
        Self::share(Arc::new(Mutex::new(mixer)))
    }

    /// Browsers hold sound back until the player clicks, taps or presses a
    /// key. Call this when they do. It does nothing if sound already plays.
    pub fn wake(&self) {
        let _ = self.stream.play();
    }

    /// [`Output::start`] with a mixer the game keeps, for one that opens the
    /// device late or more than once.
    pub fn share(mixer: Arc<Mutex<Mixer>>) -> Result<Output, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or("no sound output device found; the game runs silent.")?;
        let name = device.id().map(|d| d.to_string()).unwrap_or_default();
        let config = device
            .default_output_config()
            .map_err(|e| format!("cannot read the sound device's settings: {e}"))?;
        let format = config.sample_format();
        let config: cpal::StreamConfig = config.into();
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, &config, mixer.clone()),
            SampleFormat::I16 => build::<i16>(&device, &config, mixer.clone()),
            SampleFormat::U16 => build::<u16>(&device, &config, mixer.clone()),
            SampleFormat::I32 => build::<i32>(&device, &config, mixer.clone()),
            other => {
                return Err(format!(
                    "sound devices with {other} samples aren't supported yet."
                ));
            }
        }?;
        stream
            .play()
            .map_err(|e| format!("cannot start sound: {e}"))?;
        Ok(Output {
            stream,
            mixer,
            device: name,
        })
    }
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mixer: Arc<Mutex<Mixer>>,
) -> Result<cpal::Stream, String> {
    let channels = config.channels as usize;
    let rate = config.sample_rate;
    let mut buf = Vec::new();
    device
        .build_output_stream(
            *config,
            move |data: &mut [T], _| {
                let frames = data.len() / channels.max(1);
                buf.resize(frames, [0.0f32; 2]);
                // A poisoned lock means the game thread panicked; play silence.
                match mixer.lock() {
                    Ok(mut m) => m.render(&mut buf, rate),
                    Err(_) => buf.fill([0.0; 2]),
                }
                for (frame, s) in data.chunks_mut(channels.max(1)).zip(&buf) {
                    for (c, out) in frame.iter_mut().enumerate() {
                        let v = match (channels, c) {
                            (1, _) => (s[0] + s[1]) * 0.5,
                            (_, 0) => s[0],
                            (_, 1) => s[1],
                            _ => 0.0,
                        };
                        *out = T::from_sample(v);
                    }
                }
            },
            |e| eprintln!("sound error: {e}"),
            None,
        )
        .map_err(|e| format!("cannot open the sound stream: {e}"))
}
