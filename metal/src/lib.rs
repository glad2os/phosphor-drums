//! Stereo metal voice: hi-hats, rides and crashes.
//! `Voice` never allocates after construction.
mod decimate;
mod filter;
mod osc;
use decimate::Decimator;
pub use decimate::LATENCY;
use filter::{Svf, Tilt, Tuning};
use phosphor_core::{clip, db};
use std::f32::consts::TAU;

/// Tone source of the metal layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    M808,
    Ring,
    Plate,
    Wav,
}
impl Model {
    /// Projects store the index: append new models, never reorder.
    pub const ALL: [Self; 4] = [Self::M808, Self::Ring, Self::Plate, Self::Wav];
}

/// Range and start value of one control.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub id: &'static str,
    pub min: f32,
    pub max: f32,
    pub start: f32,
}

macro_rules! params {
    ($($id:ident $min:literal $max:literal $start:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Params {
            pub model: Model,
            $(pub $id: f32,)*
        }
        impl Default for Params {
            fn default() -> Self {
                Self { model: Model::M808, $($id: $start,)* }
            }
        }
        pub const SPECS: &[Spec] = &[
            $(Spec { id: stringify!($id), min: $min, max: $max, start: $start },)*
        ];
        impl Params {
            pub fn get(&self, id: &str) -> Option<f32> {
                match id {
                    $(stringify!($id) => Some(self.$id),)*
                    _ => None,
                }
            }
            /// Returns false for an unknown id. `check` tests the range.
            pub fn set(&mut self, id: &str, value: f32) -> bool {
                match id {
                    $(stringify!($id) => self.$id = value,)*
                    _ => return false,
                }
                true
            }
            pub fn check(&self) -> Result<(), &'static str> {
                $(if !($min..=$max).contains(&self.$id) {
                    return Err(concat!(stringify!($id), " must be ", $min, "..", $max));
                })*
                if self.quality.fract() != 0. {
                    return Err("quality must be 0, 1 or 2");
                }
                Ok(())
            }
        }
    };
}
// Generated from plugin/Parameters.def.
include!(concat!(env!("OUT_DIR"), "/params.rs"));

#[derive(Clone, Copy)]
pub(crate) struct Rng(u32);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self((mix(seed) >> 32) as u32 | 1)
    }
    /// Uniform white noise, -1..1.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as i32 as f32 / 2147483648.
    }
}
/// SplitMix64: neighbouring seeds give unrelated values.
fn mix(seed: u64) -> u64 {
    let z = seed.wrapping_add(0x9e3779b97f4a7c15);
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

/// What a hit does with the pedal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Articulation {
    /// Openness comes from the `pedal` control.
    Knob,
    Closed,
    Open,
    /// Close with the foot: a quiet chick without the stick.
    Pedal,
    /// Hit on the bell of a cymbal.
    Bell,
}

/// Layer bits for `Voice::solo`.
pub const METAL: u32 = 1;
pub const NOISE: u32 = 2;
pub const STICK: u32 = 4;

/// Decay envelope. The pedal changes `coeff` and never the level.
#[derive(Clone, Copy, Default)]
struct Env {
    level: f32,
    /// The level with a short rise instead of a step.
    out: f32,
    coeff: f32,
}
impl Env {
    /// Add the energy of a hit to a ringing tail, less and less as it piles up.
    fn hit(&mut self, gain: f32) {
        let energy = self.level * self.level;
        self.level = (energy + gain * gain / (1. + 0.5 * energy)).sqrt();
    }
    fn decay(&mut self, t60: f32, rate: f32) {
        self.coeff = (-6.9078 / (t60 * rate)).exp();
    }
    #[inline]
    fn next(&mut self, rise: f32) -> f32 {
        self.out += rise * (self.level - self.out);
        self.level *= self.coeff;
        self.out
    }
    /// Seconds until the level falls to -80 dB, `gain` dB before the output.
    fn left(&self, t60: f32, gain: f32) -> f32 {
        t60 * (80. + gain + 20. * self.level.max(1e-9).log10()).max(0.) / 60.
    }
}

/// Click of the stick: a noise burst with a short falling chirp.
#[derive(Default)]
struct Stick {
    gain: f32,
    noise: f32,
    rate: f32,
    at: f32,
    len: f32,
    phase: f32,
    sweep: f32,
    fall: f32,
}
impl Stick {
    const LOW: f32 = 3200.;
    fn hit(&mut self, gain: f32, velocity: f32, rate: f32) {
        self.gain = gain;
        // Equal noise density at every rate.
        self.noise = 0.5 * (rate / 48000.).sqrt();
        self.rate = rate;
        self.at = 0.;
        self.len = rate * (0.001 + 0.004 * velocity);
        self.phase = 0.;
        self.sweep = 9000. - Self::LOW;
        self.fall = (-1. / (rate * 0.0005)).exp();
    }
    #[inline]
    fn next(&mut self, noise: f32) -> f32 {
        if self.at >= self.len {
            return 0.;
        }
        let env = (1. - self.at / self.len).powi(3);
        self.at += 1.;
        let y = 0.7 * self.phase.sin() + self.noise * noise;
        self.phase = (self.phase + TAU * (Self::LOW + self.sweep) / self.rate) % TAU;
        self.sweep *= self.fall;
        y * env * self.gain
    }
}

/// Places in `Mix`: values that glide when they change under a ringing tail.
const LEFT: usize = 0;
const RIGHT: usize = LEFT + osc::COUNT;
const METAL_GAIN: usize = RIGHT + osc::COUNT;
const NOISE_GAIN: usize = METAL_GAIN + 1;
const STICK_GAIN: usize = NOISE_GAIN + 1;
/// Mono and side share of the noise.
const NOISE_MID: usize = STICK_GAIN + 1;
const NOISE_SIDE: usize = NOISE_MID + 1;
/// Input gain, output gain and share of the saturation.
const GAIN: usize = NOISE_SIDE + 1;
const MAKEUP: usize = GAIN + 1;
const WET: usize = MAKEUP + 1;
const OUTPUT: usize = WET + 1;
type Mix = [f32; OUTPUT + 1];

/// Filters of one channel.
struct Side {
    bands: [Svf; 2],
    noise: Svf,
    tilt: Tilt,
    cut: [Svf; 2],
    down: Decimator,
}
impl Side {
    fn new() -> Self {
        Self {
            bands: Default::default(),
            noise: Default::default(),
            tilt: Default::default(),
            cut: Default::default(),
            down: Decimator::new(),
        }
    }
    fn clear(&mut self) {
        self.bands = Default::default();
        self.noise = Default::default();
        self.tilt.clear();
        self.cut = Default::default();
        self.down.clear();
    }
}
/// Filter settings shared by both channels.
#[derive(Default)]
struct Shape {
    bands: [Tuning; 2],
    noise: Tuning,
    cut: [Tuning; 2],
}

/// Layer levels before the drive.
const METAL_LEVEL: f32 = 2.;
const NOISE_LEVEL: f32 = 1.;
const STICK_LEVEL: f32 = 1.3;
/// A voice stops this long after its last hit, in seconds.
const LONGEST: f32 = 12.;
/// Fade at the end of a voice, in seconds.
const END: f32 = 0.005;

/// Controls that later versions will use. They must stay at the start value.
const PENDING: [&str; 6] = ["bell", "bloom", "swell", "crush", "highcut", "room"];

pub struct Voice {
    rate: f32,
    seed: u64,
    count: u64,
    solo: u32,
    rng: Rng,
    bank: osc::Bank,
    env: [Env; 2],
    stick: Stick,
    sides: [Side; 2],
    shape: Shape,
    mix: Mix,
    goal: Mix,
    glide: f32,
    rise: f32,
    noise: f32,
    factor: usize,
    open: f32,
    left: usize,
    last: [f32; 2],
    /// Output cut off by `reset`, fading in 1 ms.
    tail: [f32; 2],
    fade: f32,
}
impl Voice {
    pub fn new(rate: u32, seed: u64) -> Result<Self, &'static str> {
        if !(32000..=384000).contains(&rate) {
            return Err("rate must be 32000..384000 Hz");
        }
        let mut voice = Self {
            rate: rate as f32,
            seed,
            count: 0,
            solo: 0,
            rng: Rng::new(seed),
            bank: Default::default(),
            env: Default::default(),
            stick: Default::default(),
            sides: [Side::new(), Side::new()],
            shape: Default::default(),
            mix: Default::default(),
            goal: Default::default(),
            glide: 0.,
            rise: 0.,
            noise: 0.,
            factor: 1,
            open: 0.,
            left: 0,
            last: [0.; 2],
            tail: [0.; 2],
            fade: 0.,
        };
        voice.reset();
        Ok(voice)
    }
    /// Bits METAL, NOISE and STICK select the audible layers of the next hits,
    /// 0 plays all.
    pub fn solo(&mut self, mask: u32) {
        self.solo = mask;
    }
    /// Stop with a 1 ms fade and restart the sequence of phases and seeds.
    pub fn reset(&mut self) {
        self.tail = self.last;
        self.fade = 1.;
        self.count = 0;
        self.left = 0;
        self.open = 0.;
        self.bank.reset(&mut Rng::new(!self.seed));
        self.clear();
    }
    fn clear(&mut self) {
        self.env = Default::default();
        self.stick = Default::default();
        self.sides.iter_mut().for_each(Side::clear);
    }
    /// Start a hit over the current tail. Returns the remaining length in samples.
    /// On an error the current tail goes on.
    pub fn hit(
        &mut self,
        p: &Params,
        velocity: f32,
        how: Articulation,
    ) -> Result<usize, &'static str> {
        p.check()?;
        if !(0.0..=1.).contains(&velocity) {
            return Err("velocity must be 0..1");
        }
        if p.model != Model::M808 {
            return Err("this model is not available yet, use 808");
        }
        if how == Articulation::Bell {
            return Err("the bell is not available yet");
        }
        for s in SPECS {
            if PENDING.contains(&s.id) && p.get(s.id) != Some(s.start) {
                return Err("bell, bloom, swell, crush, highcut and room are not available yet");
            }
        }
        let fresh = self.left == 0;
        if fresh {
            // Silent residue of the last hit must not colour the next one.
            self.clear();
        }
        let base = self.seed ^ mix(self.count);
        self.count += 1;
        self.rng = Rng::new(base);
        let mut random = Rng::new(base ^ 1);
        let mut vary = |range: f32| random.next() * range * p.vary;
        let cents = vary(15.);
        let level = db(vary(1.5));
        let balance = vary(1.5);
        let weights: [f32; osc::COUNT] =
            std::array::from_fn(|i| (2. + 4. * p.density - i as f32).clamp(0., 1.) * db(vary(3.)));

        self.factor = 1 << p.quality as u32;
        let rate = self.rate * self.factor as f32;
        self.glide = 1. - (-1000. / rate).exp();
        self.rise = 1. - (-1. / (0.00015 * rate)).exp();
        self.noise = (rate / 48000.).sqrt();

        // Tone.
        let pitch = (p.tune / 12. - p.size + cents / 1200.).exp2();
        for (i, step) in self.bank.step.iter_mut().enumerate() {
            *step = (osc::hz(i, p.clang) * pitch / rate).min(0.45);
        }
        let shift = (p.tune / 24. - p.size / 2.).exp2();
        let bands = [3440. * shift, 7100. * shift];
        self.shape.bands = [
            Tuning::new(bands[0], 2.5, rate),
            Tuning::new(bands[1], 2., rate),
        ];
        // Quiet hits are darker.
        let color = (p.color - 0.5 * p.accent * (1. - velocity)).max(-1.);
        self.shape.noise = Tuning::new(7500. * (0.7 * color).exp2(), 0.6, rate);
        self.sides.iter_mut().for_each(|s| s.tilt.tune(color, rate));
        self.shape.cut = [0.5412, 1.3066].map(|q| Tuning::new(p.lowcut, q, rate));

        // Pedal.
        let open = match how {
            Articulation::Knob => p.pedal,
            Articulation::Open => 1.,
            _ => 0.,
        };
        let foot = how == Articulation::Pedal;
        let times = bands.map(|hz| {
            let full = p.decay * 0.001 * p.size.exp2() * (1. + hz / 4000.).powf(-1.5 * p.damp);
            let closed = (0.12 - 0.105 * p.choke).min(full);
            closed * (full / closed).powf(open)
        });
        let force = |power: f32| velocity.max(1e-3).powf(power * p.accent / 0.6);
        let hit = force(1.) * level;
        let gains = if foot {
            // A pedal that was open closes harder.
            let hard = hit * (0.16 + 0.08 * self.open);
            [hard * 0.3, hard]
        } else {
            [hit * db(balance), hit * db(-balance)]
        };
        for ((env, t60), gain) in self.env.iter_mut().zip(times).zip(gains) {
            env.hit(gain);
            env.decay(t60, rate);
        }
        self.open = open;
        if !foot {
            self.stick.hit(p.stick * force(1.5) * level, velocity, rate);
        }

        // Levels.
        let audible = |layer: u32| (self.solo == 0 || self.solo & layer != 0) as u32 as f32;
        let norm = weights.iter().map(|w| w * w).sum::<f32>().sqrt().recip();
        for (i, w) in weights.iter().enumerate() {
            let [l, r] = osc::pan(i, p.spread);
            self.goal[LEFT + i] = w * norm * l;
            self.goal[RIGHT + i] = w * norm * r;
        }
        self.goal[METAL_GAIN] = METAL_LEVEL * audible(METAL);
        self.goal[NOISE_GAIN] = NOISE_LEVEL * p.noise * audible(NOISE);
        self.goal[STICK_GAIN] = STICK_LEVEL * audible(STICK);
        self.goal[NOISE_MID] = (1. + p.spread * p.spread).sqrt().recip();
        self.goal[NOISE_SIDE] = p.spread * self.goal[NOISE_MID];
        self.goal[GAIN] = db(p.drive);
        self.goal[MAKEUP] = db(-0.6 * p.drive);
        self.goal[WET] = (p.drive / 2.).min(1.);
        self.goal[OUTPUT] = db(p.output);
        if fresh {
            self.mix = self.goal;
        }

        // Every decay is exponential: find when the slowest one is 80 dB down.
        let slowest = self
            .env
            .iter()
            .zip(times)
            .map(|(env, t60)| env.left(t60, 0.4 * p.drive + 12.))
            .fold(0.006, f32::max);
        self.left = (slowest.min(LONGEST) * self.rate) as usize + LATENCY;
        Ok(self.left)
    }
    pub fn remaining(&self) -> usize {
        self.left
    }
    /// Overwrite a stereo block. Samples after the end of the voice are zero.
    /// The output is `LATENCY` samples late.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right) {
            let mut y = [0.; 2];
            if self.left > 0 {
                y = self.next();
                let end = self.left as f32 / (END * self.rate);
                if end < 1. {
                    y = y.map(|v| v * end);
                }
                self.left -= 1;
            } else {
                self.bank.skip(self.factor);
            }
            if self.fade > 0. {
                for (y, tail) in y.iter_mut().zip(self.tail) {
                    *y += tail * self.fade;
                }
                self.fade -= 1000. / self.rate;
            }
            self.last = y;
            [*l, *r] = y;
        }
    }
    fn next(&mut self) -> [f32; 2] {
        let mut inner = [[0.; 2]; 4];
        for frame in &mut inner[..self.factor] {
            for (v, goal) in self.mix.iter_mut().zip(self.goal) {
                *v += self.glide * (goal - *v);
            }
            let m = &self.mix;
            let tones = self.bank.next();
            let env = self.env.each_mut().map(|e| e.next(self.rise));
            let noise = [self.rng.next(), self.rng.next()].map(|v| v * self.noise);
            let stick = self.stick.next(self.rng.next()) * m[STICK_GAIN];
            for (channel, side) in self.sides.iter_mut().enumerate() {
                let (at, sign) = [(LEFT, 1.), (RIGHT, -1.)][channel];
                let tone: f32 = tones.iter().zip(&m[at..]).map(|(t, g)| t * g).sum();
                let low = side.bands[0].band(tone, &self.shape.bands[0]) * env[0];
                let high = side.bands[1].band(tone, &self.shape.bands[1]) * env[1];
                let hiss = m[NOISE_MID] * noise[0] + sign * m[NOISE_SIDE] * noise[1];
                let hiss = side.noise.band(hiss, &self.shape.noise) * env[1];
                let x = side
                    .tilt
                    .next(m[METAL_GAIN] * (0.7 * low + high) + m[NOISE_GAIN] * hiss);
                let x = side.cut[0].high(x + stick, &self.shape.cut[0]);
                let x = side.cut[1].high(x, &self.shape.cut[1]);
                let hot = clip(x * m[GAIN]) * m[MAKEUP];
                frame[channel] = x + m[WET] * (hot - x);
            }
        }
        let output = self.mix[OUTPUT];
        std::array::from_fn(|c| {
            let y = self.sides[c].down.next(&inner.map(|v| v[c]), self.factor) * output;
            // Round off peaks close to full scale.
            if y.abs() > 0.9 {
                y.signum() * (0.9 + 0.09 * clip((y.abs() - 0.9) / 0.09))
            } else {
                y
            }
        })
    }
}
