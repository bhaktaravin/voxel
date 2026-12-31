//! Sound effects, computed at startup instead of loaded from files. When time runs backwards,
//! so does everything that is playing.

use std::{
    any::Any,
    f32::consts::{PI, TAU},
    sync::{Arc, Mutex},
};

use glam::{IVec2, Vec3};

use crate::{camera::Camera, terrain::hash};

const SAMPLE_RATE: u32 = 48_000;
const VOLUME: f32 = 0.6;
/// Seconds over which a sound that starts in the middle fades in, to avoid a click.
const FADE_IN: f32 = 0.02;
/// Seconds for everything to fall silent when the game is paused.
const PAUSE_FADE: f32 = 0.02;
/// Beyond this many sounds at once, new ones are left out.
const MAX_VOICES: usize = 48;

#[derive(Clone, Copy)]
pub enum Effect {
    Boom,
    Break,
    Place,
}

/// One playing sound.
struct Voice {
    samples: Arc<[f32]>,
    position: usize,
    /// Loudness on the left and right.
    gains: [f32; 2],
    /// Samples played so far.
    played: u32,
    /// Whether it plays backwards while time runs forwards, because it is in a time bubble.
    reversed: bool,
    /// Whether it belongs to the menu and is heard while the game is paused.
    in_menu: bool,
}

/// Shared with the audio thread.
struct Mixer {
    voices: Vec<Voice>,
    backwards: bool,
    /// From 0 to 1.
    volume: f32,
    paused: bool,
    /// Goes to 0 when paused and back to 1 after.
    presence: f32,
}

impl Mixer {
    /// The next sample for the left and right speaker.
    fn next(&mut self) -> [f32; 2] {
        let backwards = self.backwards;
        let change = if self.paused { -1.0 } else { 1.0 } / (PAUSE_FADE * SAMPLE_RATE as f32);
        self.presence = (self.presence + change).clamp(0.0, 1.0);
        let presence = self.presence;
        let mut sum = [0.0; 2];
        self.voices.retain_mut(|voice| {
            let presence = if voice.in_menu { 1.0 } else { presence };
            if presence == 0.0 {
                return true; // goes on from here later
            }
            let Some(sample) = voice.samples.get(voice.position) else { return false };
            let fade = (voice.played as f32 / (FADE_IN * SAMPLE_RATE as f32)).min(1.0);
            for (sum, gain) in sum.iter_mut().zip(voice.gains) {
                *sum += sample * gain * fade * presence;
            }
            voice.played += 1;
            // Below zero wraps around to a huge number, which is past the end as well.
            voice.position = voice.position.wrapping_add_signed(if backwards != voice.reversed { -1 } else { 1 });
            true
        });
        // Squashes loud moments instead of cutting them off.
        sum.map(|side| (side * VOLUME).tanh() * self.volume)
    }
}

pub struct Sound {
    mixer: Arc<Mutex<Mixer>>,
    boom: Arc<[f32]>,
    breaking: Arc<[f32]>,
    placing: Arc<[f32]>,
    /// Keeps the connection to the speakers open.
    _output: Option<Box<dyn Any>>,
}

impl Sound {
    /// Without working speakers the game is just silent.
    pub fn new() -> Self {
        let mixer = Arc::new(Mutex::new(Mixer {
            voices: Vec::new(),
            backwards: false,
            volume: 1.0,
            paused: false,
            presence: 1.0,
        }));
        let output = match open_output(mixer.clone()) {
            Ok(output) => Some(output),
            Err(error) => {
                log::warn!("No sound: {error}");
                None
            }
        };
        Self {
            mixer,
            boom: boom().into(),
            breaking: crumble().into(),
            placing: thud().into(),
            _output: output,
        }
    }

    /// Plays a sound coming from `source`. `age` is how long ago it began, in seconds: to have
    /// a backwards sound end at a certain moment, pass the time left until then.
    pub fn play(&self, effect: Effect, source: Vec3, listener: &Camera, age: f32) {
        self.start(effect, source, listener, age, false);
    }

    /// Plays a sound backwards in a time bubble, to end in `time_left` seconds.
    pub fn play_in_bubble(&self, effect: Effect, source: Vec3, listener: &Camera, time_left: f32) {
        self.start(effect, source, listener, time_left, true);
    }

    /// Lets the sounds of a time bubble run forwards again.
    pub fn end_bubble(&self) {
        for voice in &mut self.mixer.lock().unwrap().voices {
            voice.reversed = false;
        }
    }

    fn start(&self, effect: Effect, source: Vec3, listener: &Camera, age: f32, reversed: bool) {
        if self._output.is_none() {
            return;
        }
        let samples = match effect {
            Effect::Boom => &self.boom,
            Effect::Break => &self.breaking,
            Effect::Place => &self.placing,
        };
        let position = ((age * SAMPLE_RATE as f32) as usize).min(samples.len() - 1);
        let gains = gains(source, listener);
        let mut mixer = self.mixer.lock().unwrap();
        if mixer.voices.len() < MAX_VOICES {
            mixer.voices.push(Voice { samples: samples.clone(), position, gains, played: 0, reversed, in_menu: false });
        }
    }

    /// `volume` is in percent.
    pub fn set_volume(&self, volume: i32) {
        // Squared, because ears hear small differences better in quiet sounds.
        self.mixer.lock().unwrap().volume = (volume as f32 / 100.0).powi(2);
    }

    /// Stops all sounds where they are, or lets them go on.
    pub fn set_paused(&self, paused: bool) {
        self.mixer.lock().unwrap().paused = paused;
    }

    /// Something to judge the volume by, which is heard even while paused.
    pub fn play_sample(&self) {
        if self._output.is_none() {
            return;
        }
        let mut mixer = self.mixer.lock().unwrap();
        mixer.voices.retain(|voice| !voice.in_menu); // one at a time
        let reversed = mixer.backwards; // which makes it play forwards
        mixer.voices.push(Voice {
            samples: self.breaking.clone(),
            position: 0,
            gains: [0.7; 2],
            played: 0,
            reversed,
            in_menu: true,
        });
    }

    pub fn set_backwards(&self, backwards: bool) {
        self.mixer.lock().unwrap().backwards = backwards;
    }
}

/// How loud a sound is on the left and right: quieter with distance, and louder on the side
/// it comes from.
fn gains(source: Vec3, listener: &Camera) -> [f32; 2] {
    let offset = source - listener.position;
    let loudness = 1.0 / (1.0 + offset.length() / 25.0);
    let right = listener.forward().cross(Vec3::Y).normalize_or_zero();
    // Never entirely on one side, which is unpleasant on headphones.
    let pan = offset.normalize_or_zero().dot(right) * 0.7;
    [((1.0 - pan) / 2.0).sqrt() * loudness, ((1.0 + pan) / 2.0).sqrt() * loudness]
}

/// Random samples from -1 to 1.
fn noise(seed: u32, i: usize) -> f32 {
    hash(seed, IVec2::new(i as i32, 0)) as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// Computes `seconds` of sound from a function of the sample number and the time, and makes
/// sure it ends in silence.
fn synthesize(seconds: f32, mut sample: impl FnMut(usize, f32) -> f32) -> Vec<f32> {
    let count = (seconds * SAMPLE_RATE as f32) as usize;
    (0..count)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            sample(i, t) * ((seconds - t) / 0.05).min(1.0)
        })
        .collect()
}

/// Muffled noise that gets duller as it fades, over a falling bass note.
fn boom() -> Vec<f32> {
    let (mut rumble, mut smoother, mut phase) = (0.0, 0.0, 0.0);
    synthesize(2.2, |i, t| {
        let cutoff = 90.0 + 2600.0 * (-t * 7.0).exp();
        let blend = 1.0 - (-TAU * cutoff / SAMPLE_RATE as f32).exp();
        rumble += (noise(1, i) - rumble) * blend;
        smoother += (rumble - smoother) * blend;
        phase += TAU * (32.0 + 75.0 * (-t * 6.0).exp()) / SAMPLE_RATE as f32;
        let attack = (t / 0.004).min(1.0);
        let body = smoother * 5.0 * (-t * 2.2).exp() + phase.sin() * 1.1 * (-t * 2.8).exp();
        body.tanh() * attack
    })
}

/// A few quick crunches.
fn crumble() -> Vec<f32> {
    let mut dull = 0.0;
    synthesize(0.22, |i, t| {
        dull += (noise(2, i) - dull) * 0.22;
        let grains = 0.4 + 0.6 * (t * 45.0 * PI).sin().abs();
        dull * grains * (t / 0.002).min(1.0) * (-t * 16.0).exp() * 1.3
    })
}

/// A short, low knock.
fn thud() -> Vec<f32> {
    let mut dull = 0.0;
    synthesize(0.14, |i, t| {
        dull += (noise(3, i) - dull) * 0.1;
        let knock = (TAU * 130.0 * t).sin() * 0.6 + dull * 1.2;
        knock * (t / 0.002).min(1.0) * (-t * 32.0).exp()
    })
}

/// Starts playing the mixer through the PulseAudio server, which PipeWire also provides.
#[cfg(target_os = "linux")]
fn open_output(mixer: Arc<Mutex<Mixer>>) -> Result<Box<dyn Any>, String> {
    use pulseaudio::{AsPlaybackSource, Client, protocol};

    const FRAME_BYTES: usize = 2 * size_of::<f32>();
    let params = protocol::PlaybackStreamParams {
        sample_spec: protocol::SampleSpec {
            format: protocol::SampleFormat::Float32Le,
            channels: 2,
            sample_rate: SAMPLE_RATE,
        },
        channel_map: protocol::ChannelMap::stereo(),
        cvolume: Some(protocol::ChannelVolume::norm(2)),
        sink_name: Some(protocol::DEFAULT_SINK.to_owned()),
        // Keep only 40 ms queued up, or sounds would lag behind the picture.
        buffer_attr: protocol::stream::BufferAttr {
            target_length: SAMPLE_RATE / 25 * FRAME_BYTES as u32,
            ..Default::default()
        },
        flags: protocol::stream::StreamFlags { adjust_latency: true, ..Default::default() },
        ..Default::default()
    };
    let fill = move |buffer: &mut [u8]| {
        let mut mixer = mixer.lock().unwrap();
        let mut written = 0;
        for frame in buffer.chunks_exact_mut(FRAME_BYTES) {
            for (bytes, side) in frame.chunks_exact_mut(size_of::<f32>()).zip(mixer.next()) {
                bytes.copy_from_slice(&side.to_le_bytes());
            }
            written += FRAME_BYTES;
        }
        written
    };
    let client = Client::from_env(c"voxel").map_err(|error| error.to_string())?;
    let stream = pollster::block_on(client.create_playback_stream(params, fill.as_playback_source()))
        .map_err(|error| error.to_string())?;
    Ok(Box::new((stream, client)))
}

#[cfg(not(target_os = "linux"))]
fn open_output(_mixer: Arc<Mutex<Mixer>>) -> Result<Box<dyn Any>, String> {
    Err("only supported on Linux so far".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_are_loud_enough_and_start_and_end_silent() {
        for samples in [boom(), crumble(), thud()] {
            let peak = samples.iter().fold(0f32, |peak, sample| peak.max(sample.abs()));
            assert!((0.2..=1.0).contains(&peak), "peak is {peak}");
            assert!(samples[0].abs() < 0.01 && samples.last().unwrap().abs() < 0.01);
        }
    }

    #[test]
    fn reversing_plays_the_same_samples_back_to_the_beginning() {
        let samples: Arc<[f32]> = (0..5000).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
        let voice = Voice { samples, position: 0, gains: [1.0, 0.5], played: 1_000_000, reversed: false, in_menu: false };
        let mut mixer = Mixer { voices: vec![voice], backwards: false, volume: 1.0, paused: false, presence: 1.0 };
        let forwards: Vec<_> = (0..3000).map(|_| mixer.next()).collect();
        mixer.backwards = true;
        mixer.next(); // sample 3000, the turning point
        let mut backwards: Vec<_> = (0..3000).map(|_| mixer.next()).collect();
        backwards.reverse();
        assert_eq!(forwards, backwards);
        assert_eq!(mixer.next(), [0.0; 2]);
        assert!(mixer.voices.is_empty());
    }

    #[test]
    fn pausing_silences_the_world_but_not_the_menu() {
        let samples: Arc<[f32]> = vec![0.5; 20_000].into();
        let voice = |in_menu| Voice {
            samples: samples.clone(),
            position: 0,
            gains: [1.0; 2],
            played: 1_000_000,
            reversed: false,
            in_menu,
        };
        let mut mixer =
            Mixer { voices: vec![voice(false)], backwards: false, volume: 1.0, paused: true, presence: 1.0 };
        let loud = (0.5 * VOLUME).tanh();
        let fading: Vec<_> = (0..2000).map(|_| mixer.next()[0]).collect();
        assert!(fading[0] > loud * 0.9 && fading.is_sorted_by(|a, b| a >= b) && fading[1999] == 0.0);
        let position = mixer.voices[0].position;
        mixer.voices.push(voice(true));
        assert_eq!(mixer.next()[0], loud);
        mixer.voices.pop();
        assert_eq!(mixer.voices[0].position, position);
        mixer.paused = false;
        let last = (0..2000).map(|_| mixer.next()[0]).last();
        assert_eq!(last, Some(loud));
        assert_eq!(mixer.voices[0].position, position + 2000);
    }

    #[test]
    fn sounds_come_from_the_right_side_and_fade_with_distance() {
        let camera = Camera::new(Vec3::ZERO, 1.0); // looks along -z, so +x is right
        let [left, right] = gains(Vec3::new(10.0, 0.0, 0.0), &camera);
        assert!(right > left * 1.5);
        let [far_left, far_right] = gains(Vec3::new(100.0, 0.0, 0.0), &camera);
        assert!(far_right < right / 2.0 && far_left < left / 2.0);
        let [left, right] = gains(Vec3::new(0.0, 0.0, -10.0), &camera);
        assert!((left - right).abs() < 1e-6);
    }
}
