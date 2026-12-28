//! Stereo snare voice: a crack, a tuned skin and wires that react to it.
//! `Voice` never allocates after construction.
mod skin;
mod wires;
use phosphor_core::{Halfband, clip, db};
use std::f32::consts::TAU;

/// Tone source of the skin layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    M909,
    Skin,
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
                Self { model: Model::M909, $($id: $start,)* }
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
            /// Returns false for an unknown id. `Voice::hit` checks the range.
            pub fn set(&mut self, id: &str, value: f32) -> bool {
                match id {
                    $(stringify!($id) => self.$id = value,)*
                    _ => return false,
                }
                true
            }
            fn check(&self) -> Result<(), &'static str> {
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
params! {
    tune 80.0 450.0 185.0;
    drop 0.0 24.0 7.0;
    fall 2.0 120.0 25.0;
    ring 20.0 800.0 140.0;
    damp 0.0 1.0 0.4;
    tone 0.0 1.0 0.5;
    strike 0.0 1.0 0.35;
    crack 0.0 2.0 0.6;
    wires 0.0 2.0 0.8;
    rattle 0.0 1.0 0.25;
    tight 0.0 1.0 0.4;
    decay 20.0 1000.0 190.0;
    color 500.0 10000.0 3200.0;
    width 0.5 6.0 3.0;
    air 0.0 1.0 0.3;
    spread 0.0 1.0 0.2;
    drive 0.0 30.0 4.0;
    bias -1.0 1.0 0.0;
    grit 0.0 30.0 3.0;
    vary 0.0 1.0 0.15;
    quality 0.0 2.0 1.0;
    output -48.0 0.0 -5.0;
}

#[derive(Clone, Copy)]
pub(crate) struct Rng(u32);
impl Default for Rng {
    fn default() -> Self {
        Self::new(0)
    }
}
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

/// Stick attack: a noise burst and a short falling chirp.
#[derive(Default)]
struct Crack {
    rng: Rng,
    gain: f32,
    noise: f32,
    rate: f32,
    index: f32,
    len: f32,
    phase: f32,
    sweep: f32,
    fall: f32,
    edge: f32,
    smooth: f32,
}
impl Crack {
    fn hit(&mut self, gain: f32, velocity: f32, rate: f32, host: f32, seed: u64) {
        self.rng = Rng::new(seed);
        self.gain = gain;
        // The one-pole difference below passes the noise above 2.5 kHz.
        self.edge = 1. - (-TAU * 2500. / rate).exp();
        // Equal noise density at every rate.
        self.noise = 0.3 * (rate / 48000.).sqrt();
        self.rate = rate;
        self.index = 0.;
        self.len = rate * (0.004 + 0.008 * velocity);
        self.phase = 0.;
        self.sweep = (host * 0.4).min(3900.) - 480.;
        self.fall = (-1. / (rate * 0.0016)).exp();
    }
    fn next(&mut self) -> f32 {
        if self.index >= self.len {
            return 0.;
        }
        let env = (1. - self.index / self.len).powi(4);
        let noise = self.rng.next();
        self.smooth += self.edge * (noise - self.smooth);
        let y = 0.58 * self.phase.sin() + self.noise * (noise - self.smooth);
        self.phase = (self.phase + TAU * (480. + self.sweep) / self.rate) % TAU;
        self.sweep *= self.fall;
        self.index += 1.;
        y * env * self.gain
    }
}

/// Saturation, DC block and decimation of one channel.
#[derive(Default)]
struct Drive {
    filters: [Halfband; 2],
    dc: f32,
}
impl Drive {
    fn shape(&mut self, x: f32, gain: f32, bias: f32, coeff: f32) -> f32 {
        let y = clip(x * gain + bias) - clip(bias);
        self.dc += coeff * (y - self.dc);
        let y = y - self.dc;
        // Reserve headroom for the decimator and soften combined peaks.
        if y.abs() > 0.65 {
            y.signum() * (0.65 + 0.29 * clip((y.abs() - 0.65) / 0.29))
        } else {
            y
        }
    }
    fn down(&mut self, x: &[f32; 4], factor: usize) -> f32 {
        match factor {
            4 => {
                let a = self.filters[0].pair(x[0], x[1]);
                let b = self.filters[0].pair(x[2], x[3]);
                self.filters[1].pair(a, b)
            }
            2 => self.filters[0].pair(x[0], x[1]),
            _ => x[0],
        }
    }
}

/// Layer bits for `Voice::solo`.
pub const CRACK: u32 = 1;
pub const SKIN: u32 = 2;
pub const WIRES: u32 = 4;

pub struct Voice {
    rate: f32,
    seed: u64,
    count: u64,
    solo: u32,
    crack: Crack,
    skin: skin::Skin,
    wires: wires::Wires,
    drive: [Drive; 2],
    wires_level: f32,
    gain: f32,
    bias: f32,
    coeff: f32,
    output: f32,
    factor: usize,
    /// Old mono signal cut off by a new hit and its fade.
    last_crack: f32,
    carry: f32,
    fade: f32,
    left: usize,
}
impl Voice {
    pub fn new(rate: u32, seed: u64) -> Result<Self, &'static str> {
        if !(8000..=384000).contains(&rate) {
            return Err("rate must be 8000..384000 Hz");
        }
        Ok(Self {
            rate: rate as f32,
            seed,
            count: 0,
            solo: 0,
            crack: Default::default(),
            skin: skin::Skin::new(),
            wires: Default::default(),
            drive: Default::default(),
            wires_level: 0.,
            gain: 1.,
            bias: 0.,
            coeff: 0.,
            output: 0.,
            factor: 1,
            last_crack: 0.,
            carry: 0.,
            fade: 0.,
            left: 0,
        })
    }
    /// Bits CRACK, SKIN and WIRES select the audible layers, 0 plays all.
    /// A muted skin still drives the wires.
    pub fn solo(&mut self, mask: u32) {
        self.solo = mask;
    }
    /// Start a hit over the current tail. Returns the remaining length in samples.
    /// On an error the current tail goes on.
    pub fn hit(&mut self, p: &Params, velocity: f32) -> Result<usize, &'static str> {
        p.check()?;
        if !(0.0..=1.).contains(&velocity) {
            return Err("velocity must be 0..1");
        }
        if self.left == 0 {
            // Silent residue of the last hit must not colour the next one.
            self.clear();
        }
        let base = self.seed ^ mix(self.count);
        self.count += 1;
        let mut random = Rng::new(base);
        let mut vary = |range: f32| random.next() * range * p.vary;
        let mut q = *p;
        q.tune *= (vary(25.) / 1200.).exp2();
        let level = db(vary(1.5));
        q.strike = (q.strike + vary(0.15)).clamp(0., 1.);
        q.color *= vary(0.25).exp2();

        self.factor = 1 << q.quality as u32;
        let rate = self.rate * self.factor as f32;
        // Quiet hits lose attack and brightness faster than body.
        let gain = |power: f32| (velocity.powf(power) * level).max(1e-6);
        let cut = self.skin.hit(&q, gain(1.), rate, self.rate);
        let left = if self.fade > 0. {
            self.carry * self.fade
        } else {
            0.
        };
        self.carry =
            cut * SKIN_LEVEL * self.audible(SKIN) + self.last_crack * self.audible(CRACK) + left;
        self.fade = 1.;
        self.crack
            .hit(q.crack * gain(1.6), velocity, rate, self.rate, base ^ 1);
        let dark = 1.5 * (1. - velocity);
        self.wires
            .hit(&q, gain(1.3), dark, rate, self.rate, [base ^ 2, base ^ 3]);

        self.wires_level = q.wires;
        self.gain = db(q.drive);
        self.bias = q.bias * 0.8;
        self.coeff = 1. - (-TAU * 12. / rate).exp();
        self.output = db(q.output);
        // All decays are exponential: find when the slowest layer is 80 dB down,
        // counting the gain that saturation adds to a quiet tail.
        let ms = (q.ring * (80. + q.drive)).max(q.decay * (80. + q.drive + q.grit)) / 60.;
        let len = (ms.min(4000.) * 0.001 * self.rate) as usize;
        self.left = self.left.max(len);
        Ok(self.left)
    }
    pub fn remaining(&self) -> usize {
        self.left
    }
    /// Overwrite a stereo block. Samples after the end of the voice are zero.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let fade = 200. / self.rate;
        for (l, r) in left.iter_mut().zip(right) {
            if self.left == 0 {
                (*l, *r) = (0., 0.);
                continue;
            }
            self.left -= 1;
            let gain = self.output * (self.left as f32 * fade).min(1.);
            let [a, b] = self.frame();
            (*l, *r) = (a * gain, b * gain);
        }
    }
    fn audible(&self, layer: u32) -> f32 {
        if self.solo == 0 || self.solo & layer != 0 {
            1.
        } else {
            0.
        }
    }
    fn frame(&mut self) -> [f32; 2] {
        let rate = self.rate * self.factor as f32;
        let mut frame = [[0.; 4]; 2];
        let layers = [CRACK, SKIN, WIRES].map(|v| self.audible(v));
        for k in 0..self.factor {
            let crack = self.crack.next();
            let skin = self.skin.next();
            let wires = self.wires.next(self.skin.motion());
            self.last_crack = crack;
            let mut centre = crack * layers[0] + skin * SKIN_LEVEL * layers[1];
            if self.fade > 0. {
                centre += self.carry * self.fade;
                self.fade -= 1000. / rate;
            }
            for (c, out) in frame.iter_mut().enumerate() {
                let x = centre + wires[c] * self.wires_level * layers[2];
                out[k] = self.drive[c].shape(x, self.gain, self.bias, self.coeff);
            }
        }
        [0, 1].map(|c| {
            self.drive[c]
                .down(&frame[c], self.factor)
                .clamp(-0.99, 0.99)
        })
    }
    fn clear(&mut self) {
        self.crack = Default::default();
        self.skin = skin::Skin::new();
        self.wires = Default::default();
        self.drive = Default::default();
        self.last_crack = 0.;
        self.carry = 0.;
        self.fade = 0.;
    }
}
/// Skin gain in the layer sum.
const SKIN_LEVEL: f32 = 0.8;
