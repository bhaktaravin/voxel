//! Sound effects, computed at startup instead of loaded from files. When time runs backwards,
//! so does everything that is playing.

use std::{
    any::Any,
    cell::Cell,
    f32::consts::{PI, TAU},
    sync::{Arc, Mutex},
};

use glam::{IVec2, Vec3};

use crate::{camera::Camera, sheep::Noise, terrain::hash};

const SAMPLE_RATE: u32 = 48_000;
const VOLUME: f32 = 0.6;
/// Seconds over which a sound that starts in the middle fades in, to avoid a click.
const FADE_IN: f32 = 0.02;
/// Seconds for everything to fall silent when the game is paused.
const PAUSE_FADE: f32 = 0.02;
/// Beyond this many sounds at once, new ones are left out.
const MAX_VOICES: usize = 48;

/// Seconds a sheep's bleat lasts.
pub const BLEAT_TIME: f32 = 0.8;

/// Seconds for the wind and water to become louder or quieter.
const LOOP_FADE: f32 = 0.5;
/// What is left of sounds under water, in Hz.
const MUFFLED_CUTOFF: f32 = 450.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Effect {
    Boom,
    Break,
    Place,
    /// Footsteps on grass and earth, on stone, and on wood.
    StepSoft,
    StepHard,
    StepWood,
    Splash,
    Bleat,
    /// A tree hitting the ground.
    Crash,
    /// A door opening or closing.
    Door,
    /// Breaking glass.
    Shatter,
}

impl Effect {
    const ALL: [Self; 11] = [
        Self::Boom,
        Self::Break,
        Self::Place,
        Self::StepSoft,
        Self::StepHard,
        Self::StepWood,
        Self::Splash,
        Self::Bleat,
        Self::Crash,
        Self::Door,
        Self::Shatter,
    ];

    /// Versions of the sound that differ a little, to be used in turn.
    fn variants(self) -> Vec<Arc<[f32]>> {
        let make = |count, synthesize: fn(u32) -> Vec<f32>| (0..count).map(|n| synthesize(n).into()).collect();
        match self {
            Self::Boom => make(1, |_| boom()),
            Self::Break => make(1, |_| crumble()),
            Self::Place => make(1, |_| thud()),
            Self::StepSoft => make(4, |n| footstep(n, 700.0, 70.0, 0.25)),
            Self::StepHard => make(4, |n| footstep(n + 10, 2600.0, 160.0, 0.3)),
            Self::StepWood => make(4, |n| footstep(n + 20, 1100.0, 210.0, 0.9)),
            Self::Splash => make(3, splash),
            Self::Bleat => make(4, bleat),
            Self::Crash => make(2, crash),
            Self::Door => make(3, door),
            Self::Shatter => make(3, shatter),
        }
    }

    /// Beyond this many blocks it can't be heard. Most sounds only get quieter.
    fn range(self) -> f32 {
        match self {
            Self::Bleat => 45.0,
            Self::Splash => 60.0,
            _ => f32::INFINITY,
        }
    }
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

/// A sound that never ends, and fades in and out.
struct Loop {
    samples: Arc<[f32]>,
    position: usize,
    /// Loudness on the left and right, now and where it is going.
    gains: [f32; 2],
    targets: [f32; 2],
}

impl Loop {
    fn new(samples: Vec<f32>) -> Self {
        Self { samples: samples.into(), position: 0, gains: [0.0; 2], targets: [0.0; 2] }
    }

    fn next(&mut self, backwards: bool) -> [f32; 2] {
        let count = self.samples.len();
        self.position = (self.position + if backwards { count - 1 } else { 1 }) % count;
        for (gain, target) in self.gains.iter_mut().zip(self.targets) {
            *gain += (target - *gain) / (LOOP_FADE * SAMPLE_RATE as f32);
        }
        // Each ear hears another part of it, which makes it sound wide.
        let other = (self.position + count / 2) % count;
        [self.samples[self.position] * self.gains[0], self.samples[other] * self.gains[1]]
    }
}

/// Shared with the audio thread.
struct Mixer {
    voices: Vec<Voice>,
    /// The wind, the water and the rain, in this order.
    loops: Vec<Loop>,
    backwards: bool,
    /// From 0 to 1.
    volume: f32,
    paused: bool,
    /// Goes to 0 when paused and back to 1 after.
    presence: f32,
    /// Whether the player's ears are under water, and how far that has taken effect.
    under_water: bool,
    muffled: f32,
    /// Only the low notes of what was last played, on the left and right.
    low: [f32; 2],
}

impl Mixer {
    fn new(voices: Vec<Voice>, loops: Vec<Loop>) -> Self {
        Self {
            voices,
            loops,
            backwards: false,
            volume: 1.0,
            paused: false,
            presence: 1.0,
            under_water: false,
            muffled: 0.0,
            low: [0.0; 2],
        }
    }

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
        if presence > 0.0 {
            for sound in &mut self.loops {
                for (sum, side) in sum.iter_mut().zip(sound.next(backwards)) {
                    *sum += side * presence;
                }
            }
        }
        // Water lets little more than the low notes through.
        let change = if self.under_water { 1.0 } else { -1.0 } / (LOOP_FADE / 4.0 * SAMPLE_RATE as f32);
        self.muffled = (self.muffled + change).clamp(0.0, 1.0);
        for (sum, low) in sum.iter_mut().zip(&mut self.low) {
            *low += (*sum - *low) * (TAU * MUFFLED_CUTOFF / SAMPLE_RATE as f32);
            *sum += (*low - *sum) * self.muffled;
        }
        // Squashes loud moments instead of cutting them off.
        sum.map(|side| (side * VOLUME).tanh() * self.volume)
    }
}

pub struct Sound {
    mixer: Arc<Mutex<Mixer>>,
    /// The variants of each effect, in the order of `Effect::ALL`.
    effects: Vec<Vec<Arc<[f32]>>>,
    /// Goes up with each sound, to pick the next variant.
    played: Cell<usize>,
    /// Keeps the connection to the speakers open.
    _output: Option<Box<dyn Any>>,
}

impl Sound {
    /// Without working speakers the game is just silent.
    pub fn new() -> Self {
        let mixer = Arc::new(Mutex::new(Mixer::new(Vec::new(), vec![Loop::new(wind()), Loop::new(lapping()), Loop::new(rain())])));
        let output = match open_output(mixer.clone()) {
            Ok(output) => Some(output),
            Err(error) => {
                log::warn!("No sound: {error}");
                None
            }
        };
        let effects = Effect::ALL.map(Effect::variants).into();
        Self { mixer, effects, played: Cell::new(0), _output: output }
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

    /// Like `play`, but only as loud as this, from 0 to 1. While time runs backwards, a sound
    /// that would begin now is played from its end instead.
    pub fn play_softly(&self, effect: Effect, loudness: f32, source: Vec3, listener: &Camera) {
        let age = if self.mixer.lock().unwrap().backwards { f32::INFINITY } else { 0.0 };
        self.start_variant(effect, None, loudness, source, listener, age, false);
    }

    /// Plays what a sheep does. `age` and `in_bubble` are as for the other sounds.
    pub fn play_sheep(&self, noise: &Noise, listener: &Camera) {
        let Noise { effect, voice, source, age, in_bubble } = *noise;
        self.start_variant(effect, Some(voice), 1.0, source, listener, age, in_bubble);
    }

    fn start(&self, effect: Effect, source: Vec3, listener: &Camera, age: f32, reversed: bool) {
        self.start_variant(effect, None, 1.0, source, listener, age, reversed);
    }

    #[allow(clippy::too_many_arguments)]
    fn start_variant(
        &self,
        effect: Effect,
        variant: Option<usize>,
        loudness: f32,
        source: Vec3,
        listener: &Camera,
        age: f32,
        reversed: bool,
    ) {
        let nearness = 1.0 - source.distance(listener.position) / effect.range();
        if self._output.is_none() || nearness <= 0.0 {
            return;
        }
        self.played.set(self.played.get().wrapping_add(1));
        let variants = &self.effects[effect as usize];
        let samples = &variants[variant.unwrap_or(self.played.get()) % variants.len()];
        let position = ((age * SAMPLE_RATE as f32) as usize).min(samples.len() - 1);
        let gains = gains(source, listener).map(|gain| gain * loudness * nearness);
        let mut mixer = self.mixer.lock().unwrap();
        if mixer.voices.len() < MAX_VOICES {
            mixer.voices.push(Voice { samples: samples.clone(), position, gains, played: 0, reversed, in_menu: false });
        }
    }

    /// Sets how loud the wind, the water and the rain are, from 0 to 1, where the water is, and whether
    /// the player's ears are in it.
    pub fn surround(&self, wind: f32, (water, direction): (f32, Vec3), rain: f32, listener: &Camera, under_water: bool) {
        let pan = direction.dot(listener.right()) * 0.7;
        let mut mixer = self.mixer.lock().unwrap();
        mixer.under_water = under_water;
        let water = if under_water { 1.0 } else { water };
        let sides = [((1.0 - pan) / 2.0).sqrt(), ((1.0 + pan) / 2.0).sqrt()];
        let targets = [[wind * 0.7; 2], sides.map(|side| side * water), [rain * 0.8; 2]];
        for (sound, targets) in mixer.loops.iter_mut().zip(targets) {
            sound.targets = targets;
        }
    }

    /// Cuts off everything that is playing, except the wind, the water and the rain.
    pub fn clear(&self) {
        let mut mixer = self.mixer.lock().unwrap();
        mixer.voices.clear();
        mixer.backwards = false;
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
            samples: self.effects[Effect::Break as usize][0].clone(),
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
    // Never entirely on one side, which is unpleasant on headphones.
    let pan = offset.normalize_or_zero().dot(listener.right()) * 0.7;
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

/// A heavy thump and a rustle of leaves.
fn crash(n: u32) -> Vec<f32> {
    let (mut low, mut leaves, mut rumble) = (LowPass(0.0), LowPass(0.0), LowPass(0.0));
    synthesize(0.9, |i, t| {
        let thump = (TAU * (48.0 * t - 6.0 * t * t)).sin() * 0.6 + low.next(noise(400 + n, i), 220.0) * 2.0;
        let hiss = leaves.next(noise(410 + n, i), 3200.0);
        // Twigs snapping, many at first.
        let crackle = 0.35 + 0.65 * noise(420 + n, i / 700).abs();
        let rustle = (hiss - rumble.next(hiss, 500.0)) * crackle * (-t * 5.0).exp() * 0.8;
        let fade_out = ((0.9 - t) / 0.1).min(1.0);
        (thump * (-t * 9.0).exp() + rustle) * (t / 0.004).min(1.0) * fade_out * 0.8
    })
}

/// A short creak of the hinge, then a wooden knock.
fn door(n: u32) -> Vec<f32> {
    let differ = 1.0 + noise(500, n as usize) * 0.12;
    let (mut phase, mut low) = (0.0, LowPass(0.0));
    synthesize(0.38, |i, t| {
        // The hinge sticks and slips, which makes a row of clicks.
        phase += (150.0 + 90.0 * (t * 14.0).sin()) * differ / SAMPLE_RATE as f32;
        let creak = low.next((phase.fract() * 2.0 - 1.0).powi(5), 1500.0) * 0.35;
        let creak = creak * (t / 0.02).min(1.0) * ((0.2 - t) / 0.08).clamp(0.0, 1.0);
        let since = t - 0.2;
        let knock = if since < 0.0 {
            0.0
        } else {
            let body = (TAU * 170.0 * differ * since).sin() + 0.5 * (TAU * 410.0 * differ * since).sin();
            (body * 0.5 + noise(510 + n, i) * 0.12) * (since / 0.002).min(1.0) * (-since * 38.0).exp()
        };
        creak + knock
    })
}

/// Many small, high notes that ring out one after the other.
fn shatter(n: u32) -> Vec<f32> {
    let shards: Vec<_> = (0..16)
        .map(|k| {
            let random = |m: usize| noise(520 + n, k * 3 + m) * 0.5 + 0.5;
            (0.16 * random(0) * random(0), 2100.0 + 4200.0 * random(1), 0.4 + 0.6 * random(2))
        })
        .collect();
    synthesize(0.5, |i, t| {
        let ringing: f32 = shards
            .iter()
            .filter(|(start, ..)| t > *start)
            .map(|(start, pitch, loudness)| {
                let age = t - start;
                (TAU * pitch * age).sin() * loudness * (age / 0.001).min(1.0) * (-age * 24.0).exp()
            })
            .sum();
        let crack = noise(530 + n, i) * (t / 0.001).min(1.0) * (-t * 70.0).exp() * 0.35;
        (ringing * 0.16 + crack).tanh()
    })
}

/// Keeps only the notes below some frequency. Works on one sample after the other.
struct LowPass(f32);

impl LowPass {
    fn next(&mut self, sample: f32, cutoff: f32) -> f32 {
        self.0 += (sample - self.0) * (1.0 - (-TAU * cutoff / SAMPLE_RATE as f32).exp());
        self.0
    }
}

/// A scrape and a knock. `brightness` and `pitch` are in Hz.
fn footstep(n: u32, brightness: f32, pitch: f32, knock: f32) -> Vec<f32> {
    let differ = |k: usize| 1.0 + noise(100 + n, k) * 0.15;
    let (brightness, pitch, mut low, mut rumble) = (brightness * differ(0), pitch * differ(1), LowPass(0.0), LowPass(0.0));
    synthesize(0.16, |i, t| {
        let hiss = low.next(noise(200 + n, i), brightness);
        let hiss = (hiss - rumble.next(hiss, 150.0)) * (700.0 / brightness).sqrt().min(1.0) * 2.2;
        // Heel, then toe.
        let press = (-t * 45.0).exp() + 0.6 * (-((t - 0.05) * 70.0).powi(2)).exp();
        let body = (TAU * pitch * t).sin() * (-t * 40.0).exp() * knock;
        (hiss * press + body) * (t / 0.003).min(1.0) * 0.6
    })
}

/// Small round drops of sound that rise in pitch, as when air escapes from water. Returns the
/// sum of all of them at a time.
fn bubbles(seed: u32, count: usize, seconds: f32) -> impl Fn(f32) -> f32 {
    let drops: Vec<_> = (0..count)
        .map(|n| {
            let random = |k: usize| noise(seed, n * 3 + k) * 0.5 + 0.5;
            (random(0) * seconds, 380.0 + 900.0 * random(1), 0.3 + 0.7 * random(2))
        })
        .collect();
    move |t| {
        drops
            .iter()
            .map(|(start, pitch, loudness)| (t - start, pitch, loudness))
            .filter(|(age, ..)| (0.0..0.12).contains(age))
            .map(|(age, pitch, loudness)| {
                (TAU * pitch * (1.0 + age * 4.0) * age).sin() * loudness * (age / 0.004).min(1.0) * (-age * 45.0).exp()
            })
            .sum()
    }
}

/// Water thrown up and falling back.
fn splash(n: u32) -> Vec<f32> {
    let (mut low, mut rumble) = (LowPass(0.0), LowPass(0.0));
    let drops = bubbles(300 + n, 14, 0.6);
    synthesize(0.75, |i, t| {
        let hiss = low.next(noise(310 + n, i), 900.0 + 2600.0 * (-t * 7.0).exp());
        let hiss = hiss - rumble.next(hiss, 250.0);
        let fall = (-t * 7.0).exp() + 0.35 * (-((t - 0.28) * 9.0).powi(2)).exp();
        (hiss * fall * 1.1 + drops(t) * 0.16) * (t / 0.012).min(1.0)
    })
}

/// A sheep: a buzzing voice that trembles, shaped by a mouth that opens.
fn bleat(n: u32) -> Vec<f32> {
    let pitch = [235.0, 290.0, 205.0, 335.0][n as usize % 4];
    let (mut phase, mut low) = (0.0, LowPass(0.0));
    synthesize(BLEAT_TIME, |i, t| {
        let part = t / BLEAT_TIME;
        let tremble = (TAU * (7.5 + n as f32 * 0.4) * t).sin();
        phase += TAU * pitch * (1.0 + 0.10 * (1.0 - part) * (part * 8.0).min(1.0) + 0.025 * tremble) / SAMPLE_RATE as f32;
        let open = (t / 0.12).min(1.0);
        // The notes that the shape of the mouth lets through.
        let mouth = [(330.0 + 420.0 * open, 1.0), (900.0 + 500.0 * open, 0.6 * open), (2700.0, 0.22 * open)];
        let voice: f32 = (1..=12)
            .map(|k| {
                let note = k as f32 * pitch;
                let strength: f32 = mouth.iter().map(|(centre, gain)| gain * (-((note - centre) / 260.0).powi(2)).exp()).sum();
                (phase * k as f32).sin() * (strength + 0.03)
            })
            .sum();
        let breath = low.next(noise(320 + n, i), 1800.0) * 0.12 * open;
        let shape = (t / 0.05).min(1.0) * ((1.0 - part) / 0.35).min(1.0);
        (voice * (0.72 + 0.28 * tremble) + breath) * shape * 0.22
    })
}

/// Computes `seconds` of sound that can be repeated without a gap or click, by blending what
/// comes after the end into the beginning.
fn synthesize_loop(seconds: f32, mut sample: impl FnMut(usize, f32) -> f32) -> Vec<f32> {
    let (count, blend) = ((seconds * SAMPLE_RATE as f32) as usize, SAMPLE_RATE as usize);
    let mut samples: Vec<_> = (0..count + blend).map(|i| sample(i, i as f32 / SAMPLE_RATE as f32)).collect();
    for i in 0..blend {
        let part = i as f32 / blend as f32;
        // Keeps the loudness even, for sounds that have nothing to do with each other.
        samples[i] = samples[i] * part.sqrt() + samples[count + i] * (1.0 - part).sqrt();
    }
    samples.truncate(count);
    samples
}

/// Gusts of dull noise.
fn wind() -> Vec<f32> {
    let (mut low, mut lower, mut rumble) = (LowPass(0.0), LowPass(0.0), LowPass(0.0));
    let (mut gust, mut cutoff) = (0.5, 0.0);
    synthesize_loop(14.0, |i, t| {
        if i % 64 == 0 {
            gust = 0.5 + 0.28 * (t * 0.9).sin() + 0.22 * (t * 2.3 + 1.0).sin();
            cutoff = 220.0 + 420.0 * gust;
        }
        let hiss = low.next(noise(400, i), cutoff);
        let hiss = lower.next(hiss, cutoff);
        (hiss - rumble.next(hiss, 60.0)) * (0.5 + gust) * 1.1
    })
}

/// A steady rush with single drops in it.
fn rain() -> Vec<f32> {
    let (mut low, mut rumble) = (LowPass(0.0), LowPass(0.0));
    let drops = bubbles(430, 260, 9.0);
    synthesize_loop(9.0, |i, t| {
        let hiss = low.next(noise(430, i), 3800.0);
        (hiss - rumble.next(hiss, 450.0)) * 0.42 + drops(t) * 0.05
    })
}

/// Small waves that wash against the shore.
fn lapping() -> Vec<f32> {
    let (mut low, mut rumble, mut swell) = (LowPass(0.0), LowPass(0.0), 0.0);
    let drops = bubbles(410, 40, 12.0);
    synthesize_loop(12.0, |i, t| {
        if i % 64 == 0 {
            // Three rows of waves that rarely arrive together.
            let wave = |every: f32, at: f32| ((t / every + at).fract() * 3.0).powf(0.7) * (-(t / every + at).fract() * 5.0).exp();
            swell = wave(2.1, 0.0) + 0.8 * wave(3.3, 0.4) + 0.6 * wave(1.3, 0.7);
        }
        let hiss = low.next(noise(420, i), 500.0 + 900.0 * swell);
        let hiss = hiss - rumble.next(hiss, 220.0);
        hiss * (0.12 + swell) * 0.9 + drops(t) * 0.05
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

/// Starts playing the mixer through the speakers that Windows has set as the usual ones. Windows
/// converts the sound if they need another format.
#[cfg(windows)]
fn open_output(mixer: Arc<Mutex<Mixer>>) -> Result<Box<dyn Any>, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let speakers = cpal::default_host().default_output_device().ok_or("found no speakers")?;
    let config = cpal::StreamConfig { channels: 2, sample_rate: SAMPLE_RATE, buffer_size: cpal::BufferSize::Default };
    let fill = move |buffer: &mut [f32], _: &cpal::OutputCallbackInfo| {
        let mut mixer = mixer.lock().unwrap();
        for frame in buffer.chunks_exact_mut(2) {
            frame.copy_from_slice(&mixer.next());
        }
    };
    let stream = speakers
        .build_output_stream(config, fill, |error| log::warn!("Sound: {error}"), None)
        .map_err(|error| error.to_string())?;
    stream.play().map_err(|error| error.to_string())?;
    Ok(Box::new(stream))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn open_output(_mixer: Arc<Mutex<Mixer>>) -> Result<Box<dyn Any>, String> {
    Err("only supported on Linux and Windows so far".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_are_loud_enough_and_start_and_end_silent() {
        for effect in Effect::ALL {
            for samples in effect.variants() {
                let peak = samples.iter().fold(0f32, |peak, sample| peak.max(sample.abs()));
                assert!((0.2..=1.0).contains(&peak), "the peak of {effect:?} is {peak}");
                assert!(samples[0].abs() < 0.01 && samples.last().unwrap().abs() < 0.01, "{effect:?}");
            }
        }
    }

    #[test]
    fn reversing_plays_the_same_samples_back_to_the_beginning() {
        let samples: Arc<[f32]> = (0..5000).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
        let voice = Voice { samples, position: 0, gains: [1.0, 0.5], played: 1_000_000, reversed: false, in_menu: false };
        let mut mixer = Mixer::new(vec![voice], Vec::new());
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
        let mut mixer = Mixer::new(vec![voice(false)], Vec::new());
        mixer.paused = true;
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
    fn wind_and_water_repeat_without_a_click_and_run_backwards() {
        for samples in [wind(), lapping()] {
            let loudness = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
            assert!((0.03..0.15).contains(&loudness), "{loudness}");
            let jump = |i: usize| (samples[(i + 1) % samples.len()] - samples[i]).abs();
            let usual = (0..samples.len() - 1).map(jump).fold(0.0, f32::max);
            assert!(jump(samples.len() - 1) <= usual);

            let mut sound = Loop::new(samples);
            (sound.gains, sound.targets) = ([1.0; 2], [1.0; 2]);
            sound.position = sound.samples.len() - 100; // across the end
            let forwards: Vec<_> = (0..500).map(|_| sound.next(false)).collect();
            let mut backwards: Vec<_> = (0..499).map(|_| sound.next(true)).collect();
            backwards.reverse();
            assert_eq!(forwards[..499], backwards);
        }
    }

    #[test]
    fn sounds_are_dull_under_water() {
        let hiss: Arc<[f32]> = (0..40_000).map(|i| if i % 2 == 0 { 0.5 } else { -0.5 }).collect();
        let voice = Voice { samples: hiss, position: 0, gains: [1.0; 2], played: 1_000_000, reversed: false, in_menu: false };
        let mut mixer = Mixer::new(vec![voice], Vec::new());
        let before = mixer.next()[0].abs();
        mixer.under_water = true;
        let after = (0..10_000).map(|_| mixer.next()[0].abs()).last().unwrap();
        assert!(before > 0.2 && after < before / 10.0, "{before} {after}");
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
