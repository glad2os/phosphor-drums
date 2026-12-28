//! Stereo metal voice: hi-hats, rides and crashes.
//! `Voice` never allocates after construction.
mod bloom;
mod decimate;
mod filter;
mod osc;
mod plate;
use bloom::{Bloom, STEP};
use decimate::{DOWN, Decimator, UP, Upsampler};
use filter::{Svf, Tilt, Tuning};
use phosphor_core::{clip, db};
use std::f32::consts::TAU;

/// Delay of the output in host samples, equal for every model and quality.
pub const LATENCY: usize = UP + DOWN;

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

/// Starting points for the three kinds of cymbal. Every other control stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kit {
    Hat,
    Ride,
    Crash,
}
impl Params {
    #[rustfmt::skip]
    pub fn apply(&mut self, kit: Kit) {
        let (model, values) = match kit {
            Kit::Hat => (Model::M808, [0.1, 1., 0.15, 0.4, 0., 0., 450., 0., 30., 6000.]),
            Kit::Ride => (Model::Plate, [0.6, 0.5, 0.05, 1., 0.25, 1., 3000., 0.2, 25., 400.]),
            Kit::Crash => (Model::Plate, [0.9, 0.9, 0.2, 0.5, 0., 1., 4500., 0.8, 45., 250.]),
        };
        self.model = model;
        [
            self.size, self.density, self.noise, self.stick, self.bell,
            self.pedal, self.decay, self.bloom, self.swell, self.lowcut,
        ] = values;
    }
}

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
    up: Upsampler,
    down: Decimator,
}
impl Side {
    fn new() -> Self {
        Self {
            bands: Default::default(),
            noise: Default::default(),
            tilt: Default::default(),
            cut: Default::default(),
            up: Upsampler::new(),
            down: Decimator::new(),
        }
    }
    fn clear(&mut self) {
        self.bands = Default::default();
        self.noise = Default::default();
        self.tilt.clear();
        self.cut = Default::default();
        self.up.clear();
        self.down.clear();
    }
}

/// Stereo delay that makes the latency of all signal paths equal.
struct Delay {
    buffer: [[f32; 2]; LATENCY],
    at: usize,
}
impl Delay {
    #[inline]
    fn next(&mut self, x: [f32; 2], samples: usize) -> [f32; 2] {
        let y = self.buffer[(self.at + LATENCY - samples) % LATENCY];
        self.buffer[self.at] = x;
        self.at = (self.at + 1) % LATENCY;
        y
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
const PLATE_LEVEL: f32 = 0.4;
const BELL_LEVEL: f32 = 0.5;
/// Bloom: gain for a unit of low energy, and the limit of this gain.
const BLOOM_LEVEL: f32 = 14.;
const BLOOM_LIMIT: f32 = 2.5;
/// A voice stops this long after its last hit, in seconds.
const LONGEST: f32 = 12.;
/// Fade at the end of a voice, in seconds.
const END: f32 = 0.005;

/// Controls that later versions will use. They must stay at the start value.
const PENDING: [&str; 3] = ["crush", "highcut", "room"];

pub struct Voice {
    rate: f32,
    seed: u64,
    count: u64,
    solo: u32,
    rng: Rng,
    model: Model,
    bank: osc::Bank,
    plate: Box<plate::Plate>,
    dome: plate::Dome,
    bloom: Bloom,
    /// Amount of bloom, its current gain and the change per host sample.
    amount: f32,
    surge: f32,
    slope: f32,
    /// Host samples since `reset`: control updates do not depend on blocks.
    clock: usize,
    delay: Delay,
    /// The saturation of the plate is running, it is bypassed without drive.
    hot: bool,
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
            model: Model::M808,
            bank: Default::default(),
            plate: Box::new(plate::Plate::new()),
            dome: Default::default(),
            bloom: Default::default(),
            amount: 0.,
            surge: 0.,
            slope: 0.,
            clock: 0,
            delay: Delay {
                buffer: [[0.; 2]; LATENCY],
                at: 0,
            },
            hot: false,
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
        self.clock = 0;
        self.bank.reset(&mut Rng::new(!self.seed));
        self.clear();
    }
    fn clear(&mut self) {
        self.env = Default::default();
        self.stick = Default::default();
        self.plate.clear();
        self.dome = Default::default();
        self.bloom.clear();
        (self.surge, self.slope) = (0., 0.);
        self.delay.buffer.fill([0.; 2]);
        self.hot = false;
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
        if !matches!(p.model, Model::M808 | Model::Plate) {
            return Err("this model is not available yet, use 808 or plate");
        }
        for s in SPECS {
            if PENDING.contains(&s.id) && p.get(s.id) != Some(s.start) {
                return Err("crush, highcut and room are not available yet");
            }
        }
        if self.left > 0 && self.model != p.model {
            // Another source: fade the old one in 1 ms.
            self.tail = self.last;
            self.fade = 1.;
            self.left = 0;
        }
        self.model = p.model;
        let plate = p.model == Model::Plate;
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
        // The modes are linear and run at the host rate, with all other layers.
        let rate = self.rate * if plate { 1. } else { self.factor as f32 };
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
            Articulation::Knob | Articulation::Bell => p.pedal,
            Articulation::Open => 1.,
            _ => 0.,
        };
        let foot = how == Articulation::Pedal;
        let closed = 0.12 - 0.105 * p.choke;
        let full = |hz: f32, damp: f32| {
            p.decay * 0.001 * p.size.exp2() * (1. + hz / 4000.).powf(-damp * p.damp)
        };
        let pedal = |full: f32| {
            let closed = closed.min(full);
            closed * (full / closed).powf(open)
        };
        // The top of a plate dies much faster than its bottom.
        let damping = if plate { 4. } else { 1.5 };
        let times = bands.map(|hz| pedal(full(hz, damping)));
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
        // Closing also takes the energy that waits in the bloom, twice as fast
        // as the level.
        let low = full(1200., 1.5);
        self.bloom.tune(
            p.swell * 0.001,
            0.5 / (1. / pedal(low) - 1. / low + 1e-6),
            self.rate,
        );
        self.amount = BLOOM_LEVEL * p.bloom * p.bloom;
        if plate {
            let strike = plate::Strike {
                size: p.size,
                density: p.density,
                clang: p.clang,
                pitch: (p.tune / 12. + cents / 1200.).exp2(),
                gain: if foot { gains[1] } else { hit },
                dark: 0.5 * p.accent * (1. - velocity),
                scatter: 6. * p.vary,
                foot,
            };
            // The low modes lose the energy that they give to the bloom.
            let given = p.bloom * p.bloom / (0.5 + 0.008 * p.swell);
            self.plate.hit(&strike, rate, closed, &mut random, |hz| {
                let full = full(hz, damping);
                pedal(full / (1. + full * given / (1. + (hz / 1200.).powi(4))))
            });
        }
        let bell = if how == Articulation::Bell {
            1.
        } else {
            p.bell
        };
        self.dome.hit(
            if foot { 0. } else { BELL_LEVEL * bell * hit },
            (p.tune / 12. + cents / 1200. + 0.5 * (0.6 - p.size)).exp2(),
            rate,
            |hz| pedal(1.5 * full(hz, 1.)),
        );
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
        let metal = if plate { PLATE_LEVEL } else { METAL_LEVEL };
        self.goal[METAL_GAIN] = metal * audible(METAL);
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
        let depth = 80. + 0.4 * p.drive + 12.;
        let mut slowest = slowest.max(self.dome.left(depth) / rate);
        if plate {
            let bloom = if p.bloom > 0. { BLOOM_LIMIT } else { 0. };
            slowest = slowest.max(self.plate.left(depth, bloom) / rate);
        }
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
            self.clock = self.clock.wrapping_add(1);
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
        let plate = self.model == Model::Plate;
        if self.clock.is_multiple_of(STEP) {
            let low = if plate {
                self.plate.energy().0
            } else {
                self.env[0].level * self.env[0].level
            };
            let gain = self.amount * self.bloom.next(low);
            let gain = gain / (1. + gain / BLOOM_LIMIT);
            self.slope = (gain - self.surge) / STEP as f32;
        }
        self.surge += self.slope;
        let y = if plate {
            self.struck()
        } else {
            self.electric()
        };
        let output = self.mix[OUTPUT];
        // Round off peaks close to full scale.
        let y = y.map(|y| y * output).map(|y| {
            if y.abs() > 0.9 {
                y.signum() * (0.9 + 0.09 * clip((y.abs() - 0.9) / 0.09))
            } else {
                y
            }
        });
        // The plate has already passed through the delay.
        if plate { y } else { self.delay.next(y, UP) }
    }
    fn glide(&mut self) {
        for (v, goal) in self.mix.iter_mut().zip(self.goal) {
            *v += self.glide * (goal - *v);
        }
    }
    /// Oscillators at the internal rate, `UP` samples ahead of the plate.
    fn electric(&mut self) -> [f32; 2] {
        let mut inner = [[0.; 2]; 4];
        for frame in &mut inner[..self.factor] {
            self.glide();
            let tones = self.bank.next();
            let env = self.env.each_mut().map(|e| e.next(self.rise));
            let env = [env[0], env[1] * (1. + self.surge)];
            let bell = self.dome.next();
            let mut metal = [0.; 2];
            for (channel, side) in self.sides.iter_mut().enumerate() {
                let gains = &self.mix[[LEFT, RIGHT][channel]..];
                let tone: f32 = tones.iter().zip(gains).map(|(t, g)| t * g).sum();
                let low = side.bands[0].band(tone, &self.shape.bands[0]) * env[0];
                let high = side.bands[1].band(tone, &self.shape.bands[1]) * env[1];
                metal[channel] = 0.7 * low + high + bell;
            }
            let x = self.layers(metal, env[1]);
            let m = &self.mix;
            *frame = x.map(|x| x + m[WET] * (clip(x * m[GAIN]) * m[MAKEUP] - x));
        }
        std::array::from_fn(|c| self.sides[c].down.next(&inner.map(|v| v[c]), self.factor))
    }
    /// Modes at the host rate. Only the saturation runs at the internal rate.
    fn struck(&mut self) -> [f32; 2] {
        self.glide();
        // Unit power of the noise that carries the bloom.
        let noise = 3f32.sqrt() * self.surge * self.rng.next();
        let [middle, side] = self.plate.next(noise);
        let side = side * self.mix[NOISE_SIDE];
        let middle = middle * self.mix[NOISE_MID] + self.dome.next();
        self.env[0].next(self.rise);
        let hiss = self.env[1].next(self.rise);
        let x = self.layers([middle + side, middle - side], hiss);
        let dry = self.delay.next(x, LATENCY);
        let wet = self.mix[WET];
        if self.goal[WET] == 0. && wet < 1e-4 {
            self.hot = false;
            return dry;
        }
        if !self.hot {
            self.hot = true;
            for side in &mut self.sides {
                side.up.clear();
                side.down.clear();
            }
        }
        let (gain, makeup) = (self.mix[GAIN], self.mix[MAKEUP]);
        std::array::from_fn(|c| {
            let side = &mut self.sides[c];
            let hot = side
                .up
                .next(x[c], self.factor)
                .map(|x| clip(x * gain) * makeup);
            let hot = side.down.next(&hot, self.factor);
            dry[c] + wet * (hot - dry[c])
        })
    }
    /// Add noise and stick to the metal and apply the filters before the drive.
    #[inline]
    fn layers(&mut self, metal: [f32; 2], env: f32) -> [f32; 2] {
        let m = &self.mix;
        let noise = [self.rng.next(), self.rng.next()].map(|v| v * self.noise);
        let stick = self.stick.next(self.rng.next()) * m[STICK_GAIN];
        std::array::from_fn(|channel| {
            let side = &mut self.sides[channel];
            let sign = [1., -1.][channel];
            let hiss = m[NOISE_MID] * noise[0] + sign * m[NOISE_SIDE] * noise[1];
            let hiss = side.noise.band(hiss, &self.shape.noise) * env;
            let x = side
                .tilt
                .next(m[METAL_GAIN] * metal[channel] + m[NOISE_GAIN] * hiss);
            let x = side.cut[0].high(x + stick, &self.shape.cut[0]);
            side.cut[1].high(x, &self.shape.cut[1])
        })
    }
}
