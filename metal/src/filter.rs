//! Filters whose settings glide without clicks.
use phosphor_core::db;
use std::f32::consts::PI;

/// Settings of one filter: a1, a2, a3 and k of a state variable filter, or
/// coefficient, low gain and high gain of a tilt.
pub type Tuning = [f32; 4];

pub fn svf(hz: f32, q: f32, rate: f32) -> Tuning {
    let g = (PI * (hz / rate).min(0.45)).tan();
    let k = 1. / q;
    let a1 = 1. / (1. + g * (g + k));
    [a1, g * a1, g * g * a1, k]
}
/// Spectral tilt around 5 kHz, 12 dB each way at the ends of the control.
pub fn tilt(color: f32, rate: f32) -> Tuning {
    let g = (PI * (5000. / rate).min(0.45)).tan();
    let (low, high) = (db(-12. * color), db(12. * color));
    // Keep the level at 8 kHz: the control changes timbre, not loudness.
    let w = (8000f32 / 5000.).powi(2);
    let norm = ((low * low + high * high * w) / (1. + w)).sqrt();
    [g / (1. + g), low / norm, high / norm, 0.]
}

/// Settings of several filters on a straight line to new ones.
pub struct Ramp<const N: usize> {
    pub now: [Tuning; N],
    goal: [Tuning; N],
    step: [Tuning; N],
    left: usize,
}
impl<const N: usize> Ramp<N> {
    pub fn new() -> Self {
        Self {
            now: [[0.; 4]; N],
            goal: [[0.; 4]; N],
            step: [[0.; 4]; N],
            left: 0,
        }
    }
    /// Arrive after some calls of `advance`, or at once for 0.
    pub fn aim(&mut self, goal: [Tuning; N], samples: usize) {
        self.goal = goal;
        self.left = samples;
        if samples == 0 {
            self.now = goal;
            return;
        }
        for ((step, now), goal) in self.step.iter_mut().zip(&self.now).zip(&goal) {
            *step = std::array::from_fn(|i| (goal[i] - now[i]) / samples as f32);
        }
    }
    #[inline]
    pub fn advance(&mut self) {
        if self.left == 0 {
            return;
        }
        self.left -= 1;
        if self.left == 0 {
            self.now = self.goal;
            return;
        }
        for (now, step) in self
            .now
            .iter_mut()
            .flatten()
            .zip(self.step.iter().flatten())
        {
            *now += step;
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Svf {
    a: f32,
    b: f32,
}
impl Svf {
    #[inline]
    fn next(&mut self, x: f32, [a1, a2, a3, _]: &Tuning) -> (f32, f32) {
        let v = x - self.b;
        let band = a1 * self.a + a2 * v;
        let low = self.b + a2 * self.a + a3 * v;
        self.a = 2. * band - self.a;
        self.b = 2. * low - self.b;
        (low, band)
    }
    /// Band-pass with unit gain at the centre.
    #[inline]
    pub fn band(&mut self, x: f32, t: &Tuning) -> f32 {
        self.next(x, t).1 * t[3]
    }
    #[inline]
    pub fn high(&mut self, x: f32, t: &Tuning) -> f32 {
        let (low, band) = self.next(x, t);
        x - t[3] * band - low
    }
    #[inline]
    pub fn low(&mut self, x: f32, t: &Tuning) -> f32 {
        self.next(x, t).0
    }
}

#[derive(Clone, Copy, Default)]
pub struct Tilt(f32);
impl Tilt {
    #[inline]
    pub fn next(&mut self, x: f32, [g, below, above, _]: &Tuning) -> f32 {
        let v = (x - self.0) * g;
        let low = v + self.0;
        self.0 = low + v;
        below * low + above * (x - low)
    }
}
