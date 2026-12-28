//! Struck plate: a bank of decaying modes at the host rate, and the bell of a cymbal.
use crate::Rng;
use std::f32::consts::TAU;

const LANES: usize = 8;
const GROUPS: usize = 19;
/// The largest number of modes in use is 150.
const MODES: usize = GROUPS * LANES;
/// Modes below this frequency, before tuning, feed the bloom.
const LOW: f32 = 1200.;
/// Modes above this part of the sample rate stay silent.
const EDGE: f32 = 0.45;

/// Eight modes side by side, so that the compiler can use vector instructions.
#[derive(Clone, Copy, Default)]
struct Group {
    re: [f32; LANES],
    im: [f32; LANES],
    c: [f32; LANES],
    s: [f32; LANES],
    /// Share of the bloom noise.
    feed: [f32; LANES],
    /// Stereo place, -1..1.
    pan: [f32; LANES],
}
impl Group {
    fn energy(&self, i: usize) -> f32 {
        self.re[i] * self.re[i] + self.im[i] * self.im[i]
    }
}

/// Shape of the plate. It may change under a ringing sound.
pub struct Form {
    pub size: f32,
    pub density: f32,
    pub clang: f32,
    /// Frequency factor of all modes.
    pub pitch: f32,
    /// Decay in seconds of modes that are not in use.
    pub closed: f32,
}
/// Settings of one hit.
pub struct Strike {
    pub gain: f32,
    /// Loss of high modes in a quiet hit, as a power of frequency.
    pub dark: f32,
    /// Random change of the energy of every mode, in dB.
    pub scatter: f32,
    /// Only the pedal: a short knock on the high modes.
    pub foot: bool,
}

pub struct Plate {
    groups: [Group; GROUPS],
    used: usize,
    /// Fixed random table: frequency offset and level of every mode.
    offset: [f32; MODES],
    level: [f32; MODES],
    low: [bool; MODES],
    /// Frequency before tuning and share in a hit, 0 for a silent mode.
    hz: [f32; MODES],
    on: [f32; MODES],
}
impl Plate {
    pub fn new() -> Self {
        // The table belongs to the instrument: the seed of a voice does not change it.
        let mut rng = Rng::new(0x504c_4154);
        let mut groups = [Group::default(); GROUPS];
        for (i, pan) in groups.iter_mut().flat_map(|g| &mut g.pan).enumerate() {
            // Neighbours go to opposite sides.
            let side = if i % 2 == 0 { 1. } else { -1. };
            *pan = side * (0.6 + 0.4 * rng.next());
        }
        Self {
            groups,
            used: 0,
            offset: std::array::from_fn(|_| rng.next()),
            level: std::array::from_fn(|_| {
                let sign = if rng.next() < 0. { -1. } else { 1. };
                sign * phosphor_core::db(4. * rng.next())
            }),
            low: [false; MODES],
            hz: [0.; MODES],
            on: [0.; MODES],
        }
    }
    pub fn clear(&mut self) {
        for g in &mut self.groups {
            g.re = [0.; LANES];
            g.im = [0.; LANES];
        }
        self.used = 0;
    }
    /// Retune the modes without touching their sound. `t60` gives the decay in
    /// seconds at a frequency: with the pedal, and with an open pedal.
    pub fn tune(&mut self, f: &Form, rate: f32, t60: impl Fn(f32) -> [f32; 2]) {
        let count = 24. + 126. * f.density * (0.6 + 0.4 * f.size);
        let floor = 420. * (110f32 / 420.).powf(f.size);
        let mut high = 0f32;
        for i in 0..MODES {
            let (g, j) = (&mut self.groups[i / LANES], i % LANES);
            let u = (i as f32 + 0.5 + 0.4 * f.clang * self.offset[i]) / count;
            let hz = floor * (16000. / floor).powf(u.powf(0.7));
            // The last mode fades in with the count.
            let on = (count - i as f32).clamp(0., 1.);
            let audible = on > 0. && hz * f.pitch < EDGE * rate;
            let [time, open] = if audible { t60(hz) } else { [f.closed; 2] };
            let r = (-6.9078 / (time * rate)).exp();
            let (s, c) = (TAU * (hz * f.pitch / rate).min(EDGE)).sin_cos();
            (g.c[j], g.s[j]) = (r * c, r * s);
            g.feed[j] = 0.;
            self.low[i] = audible && hz < LOW;
            self.hz[i] = hz;
            self.on[i] = if audible { on } else { 0. };
            if audible && !self.low[i] {
                // Equal noise loudness at any decay. A closing pedal only damps:
                // it must not raise the input.
                let r = (-6.9078 / (open * rate)).exp();
                g.feed[j] = on * (1. - r * r).sqrt();
                high += on;
            }
        }
        for feed in self.groups.iter_mut().flat_map(|g| &mut g.feed) {
            *feed /= high.max(1.).sqrt();
        }
        // Modes dropped by a lower count ring out.
        self.used = self.used.max((count.ceil() as usize).div_ceil(LANES));
    }
    /// Add the energy of a hit to the ringing modes.
    pub fn strike(&mut self, h: &Strike, rng: &mut Rng) {
        let weight: [f32; MODES] = std::array::from_fn(|i| {
            let scatter = phosphor_core::db(h.scatter * rng.next());
            let hz = self.hz[i];
            let shape = if h.foot {
                // The two plates touch at the edge.
                (hz / 4000.).powi(2).min(1.)
            } else {
                (hz / 600.).min(1.) * (hz / 1000.).max(1.).powf(-0.7 - h.dark)
            };
            self.on[i] * shape * self.level[i] * scatter
        });
        let ringing = self.energy().1;
        let sum: f32 = weight.iter().map(|w| w * w).sum();
        // A roll piles up less and less energy.
        let gain = h.gain / (sum * (1. + 0.5 * ringing)).max(1e-12).sqrt();
        for (i, w) in weight.iter().enumerate() {
            self.groups[i / LANES].re[i % LANES] += w * gain;
        }
    }
    /// Energy of the low modes and of all modes.
    pub fn energy(&self) -> (f32, f32) {
        let (mut low, mut all) = (0., 0.);
        for i in 0..MODES {
            let e = self.groups[i / LANES].energy(i % LANES);
            all += e;
            if self.low[i] {
                low += e;
            }
        }
        (low, all)
    }
    /// Samples until the slowest mode is `depth` dB down. `bloom` is the level
    /// that the high modes can still reach together.
    pub fn left(&self, depth: f32, bloom: f32) -> f32 {
        let mut longest = 0f32;
        for i in 0..self.used * LANES {
            let (g, j) = (&self.groups[i / LANES], i % LANES);
            let mut energy = g.energy(j) * MODES as f32;
            if g.feed[j] > 0. {
                energy = energy.max(bloom * bloom);
            }
            let loss = -10. * (g.c[j] * g.c[j] + g.s[j] * g.s[j]).log10();
            let level = depth + 10. * energy.max(1e-20).log10();
            longest = longest.max(level.max(0.) / loss.max(1e-7));
        }
        longest
    }
    /// One sample as [middle, side]. `noise` excites the high modes.
    #[inline]
    pub fn next(&mut self, noise: f32) -> [f32; 2] {
        let (mut middle, mut side) = ([0f32; LANES], [0f32; LANES]);
        for g in &mut self.groups[..self.used] {
            for j in 0..LANES {
                let re = g.re[j] * g.c[j] - g.im[j] * g.s[j] + noise * g.feed[j];
                g.im[j] = g.re[j] * g.s[j] + g.im[j] * g.c[j];
                g.re[j] = re;
                middle[j] += g.im[j];
                side[j] += g.im[j] * g.pan[j];
            }
        }
        [middle.iter().sum(), side.iter().sum()]
    }
}

/// Four nearly harmonic modes of the bell, close to the middle of a cymbal.
#[derive(Clone, Copy, Default)]
pub struct Dome {
    re: [f32; 4],
    im: [f32; 4],
    c: [f32; 4],
    s: [f32; 4],
}
impl Dome {
    const HZ: [f32; 4] = [587., 1181., 1762., 2390.];
    const LEVEL: [f32; 4] = [0.45, 0.6, 0.5, 0.4];
    pub fn tune(&mut self, pitch: f32, rate: f32, t60: impl Fn(f32) -> f32) {
        for i in 0..4 {
            let hz = Self::HZ[i] * pitch;
            let r = (-6.9078 / (t60(Self::HZ[i]) * rate)).exp();
            let (s, c) = (TAU * (hz / rate).min(EDGE)).sin_cos();
            (self.c[i], self.s[i]) = (r * c, r * s);
        }
    }
    pub fn strike(&mut self, gain: f32) {
        for i in 0..4 {
            let ringing = self.re[i] * self.re[i] + self.im[i] * self.im[i];
            self.re[i] += gain * Self::LEVEL[i] / (1. + ringing).sqrt();
        }
    }
    /// Samples until the slowest mode is `depth` dB down.
    pub fn left(&self, depth: f32) -> f32 {
        (0..4).fold(0., |longest: f32, i| {
            let energy = 4. * (self.re[i] * self.re[i] + self.im[i] * self.im[i]);
            let loss = -10. * (self.c[i] * self.c[i] + self.s[i] * self.s[i]).log10();
            let level = depth + 10. * energy.max(1e-20).log10();
            longest.max(level.max(0.) / loss.max(1e-7))
        })
    }
    #[inline]
    pub fn next(&mut self) -> f32 {
        let mut y = 0.;
        for i in 0..4 {
            let re = self.re[i] * self.c[i] - self.im[i] * self.s[i];
            self.im[i] = self.re[i] * self.s[i] + self.im[i] * self.c[i];
            self.re[i] = re;
            y += self.im[i];
        }
        y
    }
}
