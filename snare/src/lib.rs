//! Stereo snare voice: a crack, a tuned skin and wires that react to it.
//! `Voice` never allocates after construction.
mod room;
mod sample;
mod skin;
#[cfg(feature = "vst")]
mod vst;
mod wires;
use phosphor_core::{Halfband, clip, db};
use std::f32::consts::TAU;

/// Tone source of the skin layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    M909,
    Skin,
    M808,
    Fm,
}
impl Model {
    /// Projects store the index: append new models, never reorder.
    pub const ALL: [Self; 4] = [Self::M909, Self::Skin, Self::M808, Self::Fm];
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
            #[cfg(feature = "vst")]
            pub(crate) fn from_hit(h: &vst::Hit) -> Option<Self> {
                let model = Model::ALL.iter().position(|&m| m as u32 as f32 == h.model)?;
                Some(Self { model: Model::ALL[model], $($id: h.$id,)* })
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
// Generated from plugin/Parameters.def.
include!(concat!(env!("OUT_DIR"), "/params.rs"));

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

/// Stick attack: a recording, or a noise burst with a short falling chirp.
#[derive(Default)]
struct Crack {
    rng: Rng,
    gain: f32,
    noise: f32,
    rate: f32,
    index: usize,
    len: f32,
    factor: usize,
    phase: f32,
    sweep: f32,
    fall: f32,
    edge: f32,
    smooth: f32,
    last: f32,
    /// Old burst cut off by a new hit, fading in 1 ms.
    carry: f32,
    fade: f32,
}
impl Crack {
    fn hit(&mut self, gain: f32, velocity: f32, host: f32, factor: usize, seed: u64) {
        let rate = host * factor as f32;
        self.factor = factor;
        self.carry = self.last;
        self.fade = 1.;
        self.rng = Rng::new(seed);
        self.gain = gain;
        // The one-pole difference below passes the noise above 2.5 kHz.
        self.edge = 1. - (-TAU * 2500. / rate).exp();
        // Equal noise density at every rate.
        self.noise = 0.3 * (rate / 48000.).sqrt();
        self.rate = rate;
        self.index = 0;
        self.len = rate * (0.004 + 0.008 * velocity);
        self.phase = 0.;
        self.sweep = (host * 0.4).min(3900.) - 480.;
        self.fall = (-1. / (rate * 0.0016)).exp();
    }
    fn next(&mut self, recording: &[f32]) -> f32 {
        self.last = if recording.is_empty() {
            self.burst()
        } else {
            sample::at(recording, self.index, self.factor) * self.gain
        };
        self.index = self.index.saturating_add(1);
        if self.fade > 0. {
            self.last += self.carry * self.fade;
            self.fade -= 1000. / self.rate;
        }
        self.last
    }
    fn burst(&mut self) -> f32 {
        let at = self.index as f32;
        if at >= self.len {
            return 0.;
        }
        let env = (1. - at / self.len).powi(4);
        let noise = self.rng.next();
        self.smooth += self.edge * (noise - self.smooth);
        let y = 0.58 * self.phase.sin() + self.noise * (noise - self.smooth);
        self.phase = (self.phase + TAU * (480. + self.sweep) / self.rate) % TAU;
        self.sweep *= self.fall;
        y * env * self.gain
    }
}

/// Saturation, DC block and decimation of one channel.
#[derive(Default)]
struct Drive {
    filters: [Halfband; 2],
    dc: f32,
    last: f32,
    /// The decimators delay by different times: hide the skip after a change.
    changed: bool,
    skip: f32,
    fade: f32,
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
    fn down(&mut self, x: &[f32; 4], factor: usize, fade: f32) -> f32 {
        if self.changed {
            for f in &mut self.filters {
                for _ in 0..14 {
                    f.pair(x[0], x[0]);
                }
            }
        }
        let y = match factor {
            4 => {
                let a = self.filters[0].pair(x[0], x[1]);
                let b = self.filters[0].pair(x[2], x[3]);
                self.filters[1].pair(a, b)
            }
            2 => self.filters[0].pair(x[0], x[1]),
            _ => x[0],
        };
        if self.changed {
            self.changed = false;
            self.skip = self.last - y;
            self.fade = 1.;
        }
        self.last = if self.fade > 0. {
            self.fade -= fade;
            y + self.skip * (self.fade + fade)
        } else {
            y
        }
        .clamp(-0.99, 0.99);
        self.last
    }
}

/// Layer bits for `Voice::solo`.
pub const CRACK: u32 = 1;
pub const SKIN: u32 = 2;
pub const WIRES: u32 = 4;

/// Skin gain in the layer sum.
const SKIN_LEVEL: f32 = 0.8;

/// Values that must glide when they change under a ringing tail.
#[derive(Clone, Copy, Default, PartialEq)]
struct Mix {
    crack: f32,
    skin: f32,
    wires: f32,
    gain: f32,
    bias: f32,
    output: f32,
    room: f32,
}
impl Mix {
    /// Glide with a time constant of about 1 ms.
    fn approach(&mut self, to: &Self, k: f32) {
        for (v, t) in [
            (&mut self.crack, to.crack),
            (&mut self.skin, to.skin),
            (&mut self.wires, to.wires),
            (&mut self.gain, to.gain),
            (&mut self.bias, to.bias),
            (&mut self.output, to.output),
            (&mut self.room, to.room),
        ] {
            *v += (t - *v) * k;
            if (t - *v).abs() < 1e-6 {
                *v = t
            }
        }
    }
}

pub struct Voice {
    rate: f32,
    seed: u64,
    count: u64,
    solo: u32,
    crack: Crack,
    skin: skin::Skin,
    wires: wires::Wires,
    drive: [Drive; 2],
    room: room::Room,
    /// Recordings that replace the synthetic crack and the wire noise.
    crack_wav: Vec<f32>,
    wires_wav: Vec<f32>,
    wires_level: f32,
    mix: Mix,
    target: Mix,
    coeff: f32,
    factor: usize,
    /// Samples until the gate closes and its current gain.
    gate: usize,
    open: f32,
    left: usize,
    last: [f32; 2],
    /// Output cut off by `reset`, fading in 1 ms.
    tail: [f32; 2],
    fade: f32,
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
            room: room::Room::new(rate as f32),
            crack_wav: Vec::new(),
            wires_wav: Vec::new(),
            wires_level: 0.,
            mix: Default::default(),
            target: Default::default(),
            coeff: 0.,
            factor: 1,
            gate: usize::MAX,
            open: 1.,
            left: 0,
            last: [0.; 2],
            tail: [0.; 2],
            fade: 0.,
        })
    }
    /// Replace the synthetic crack with the first 24 ms of a recording.
    /// Allocates: call it before playing, not on the audio thread.
    pub fn set_crack(&mut self, input: &[f32], rate: u32) -> Result<(), &'static str> {
        self.crack_wav = sample::crack(input, rate, self.rate as u32)?;
        Ok(())
    }
    /// Replace the wire noise with up to 1 s of a recording. Filters, rattle
    /// and decay shape it like the noise. Allocates, see `set_crack`.
    pub fn set_wires(&mut self, input: &[f32], rate: u32) -> Result<(), &'static str> {
        self.wires_wav = sample::wires(input, rate, self.rate as u32)?;
        Ok(())
    }
    /// Bits CRACK, SKIN and WIRES select the audible layers, 0 plays all.
    /// A muted skin still drives the wires.
    pub fn solo(&mut self, mask: u32) {
        self.solo = mask;
        self.set_layers();
    }
    fn set_layers(&mut self) {
        let audible = |layer: u32| {
            if self.solo == 0 || self.solo & layer != 0 {
                1.
            } else {
                0.
            }
        };
        self.target.crack = audible(CRACK);
        self.target.skin = SKIN_LEVEL * audible(SKIN);
        self.target.wires = self.wires_level * audible(WIRES);
    }
    /// Stop with a 1 ms fade and restart the noise sequence.
    pub fn reset(&mut self) {
        self.tail = self.last;
        self.fade = 1.;
        self.count = 0;
        self.left = 0;
        self.clear();
    }
    /// Take over from an engine that is about to be freed: fade its last output.
    pub fn transfer(&mut self, old: &Self) {
        self.last = old.last;
        self.solo(old.solo);
        self.reset();
    }
    /// Start a hit over the current tail. Returns the remaining length in samples.
    /// On an error the current tail goes on.
    pub fn hit(&mut self, p: &Params, velocity: f32) -> Result<usize, &'static str> {
        p.check()?;
        if !(0.0..=1.).contains(&velocity) {
            return Err("velocity must be 0..1");
        }
        let fresh = self.left == 0;
        if fresh {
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

        let factor = 1 << q.quality as u32;
        if factor != self.factor && !fresh {
            self.drive.iter_mut().for_each(|d| d.changed = true);
        }
        self.factor = factor;
        let rate = self.rate * factor as f32;
        // Quiet hits lose attack and brightness faster than body.
        let gain = |power: f32| (velocity.powf(power) * level).max(1e-6);
        self.skin.hit(&q, gain(1.), rate, self.rate);
        self.crack
            .hit(q.crack * gain(1.6), velocity, self.rate, factor, base ^ 1);
        let dark = 1.5 * (1. - velocity);
        self.wires
            .hit(&q, gain(1.3), dark, self.rate, factor, [base ^ 2, base ^ 3]);
        if !self.wires_wav.is_empty() {
            self.wires.use_recording(&q, dark);
        }

        self.wires_level = q.wires;
        self.set_layers();
        self.target.gain = db(q.drive);
        self.target.bias = q.bias * 0.8;
        self.target.output = db(q.output);
        self.target.room = q.room;
        if fresh {
            self.mix = self.target;
        }
        self.coeff = 1. - (-TAU * 12. / rate).exp();
        self.room.tune(q.room);

        // All decays are exponential: find when the slowest layer is 80 dB down,
        // counting the gain that saturation adds to a quiet tail.
        let mut ms = (q.ring * (80. + q.drive)).max(q.decay * (80. + q.drive + q.grit)) / 60.;
        if q.room > 0. {
            // The room starts from the loudest moment and smears it a little.
            ms = ms.max(room::Room::tail(q.room) * 80. / 60.) + 100.;
        }
        let samples = |ms: f32| (ms * 0.001 * self.rate) as usize;
        self.left = self.left.max(samples(ms.min(4000.)));
        self.gate = usize::MAX;
        if q.gate > 0. {
            self.gate = samples(q.gate);
            self.left = self.left.min(self.gate + samples(GATE_MS) + 1);
        }
        Ok(self.left)
    }
    pub fn remaining(&self) -> usize {
        self.left
    }
    /// Overwrite a stereo block. Samples after the end of the voice are zero.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right) {
            let mut y = if self.left > 0 { self.frame() } else { [0.; 2] };
            if self.fade > 0. {
                for (y, t) in y.iter_mut().zip(self.tail) {
                    *y = (*y + t * self.fade).clamp(-0.99, 0.99);
                }
                self.fade -= 1000. / self.rate;
            }
            self.last = y;
            [*l, *r] = y;
        }
    }
    fn frame(&mut self) -> [f32; 2] {
        if self.mix != self.target {
            let k = 1. - (-1000. / self.rate).exp();
            self.mix.approach(&self.target, k);
        }
        let mix = self.mix;
        let mut frame = [[0.; 4]; 2];
        for k in 0..self.factor {
            let crack = self.crack.next(&self.crack_wav);
            let skin = self.skin.next();
            let wires = self.wires.next(self.skin.motion(), &self.wires_wav);
            let centre = crack * mix.crack + skin * mix.skin;
            for (c, out) in frame.iter_mut().enumerate() {
                let x = centre + wires[c] * mix.wires;
                out[k] = self.drive[c].shape(x, mix.gain, mix.bias, self.coeff);
            }
        }
        let mut y = [0, 1].map(|c| self.drive[c].down(&frame[c], self.factor, 1000. / self.rate));
        if mix.room > 0. {
            let wet = self.room.next(y);
            for (y, wet) in y.iter_mut().zip(wet) {
                *y = limit(*y + wet * mix.room);
            }
        } else {
            // Frozen echoes would play under a later hit. Free once cleared.
            self.room.clear();
        }
        self.left -= 1;
        let end = (self.left as f32 * 200. / self.rate).min(1.);
        let gain = mix.output * end * self.next_gate();
        y.map(|v| v * gain)
    }
    /// Close in 5 ms after the gate time. A new hit reopens in 1 ms.
    fn next_gate(&mut self) -> f32 {
        if self.gate > 0 {
            self.gate = self.gate.saturating_sub(1);
            self.open = (self.open + 1000. / self.rate).min(1.);
        } else {
            self.open = (self.open - 1000. / (GATE_MS * self.rate)).max(0.);
        }
        self.open
    }
    fn clear(&mut self) {
        self.crack = Default::default();
        self.skin = skin::Skin::new();
        self.wires = Default::default();
        self.drive = Default::default();
        self.room.clear();
        self.open = 1.;
    }
}
const GATE_MS: f32 = 5.;
/// Transparent up to 0.94, never reaches 1.
fn limit(x: f32) -> f32 {
    if x.abs() > 0.94 {
        x.signum() * (0.94 + 0.05 * clip((x.abs() - 0.94) / 0.05))
    } else {
        x
    }
}
