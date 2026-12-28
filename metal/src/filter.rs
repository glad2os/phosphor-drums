//! Filters that stay stable while their settings change.
use phosphor_core::db;
use std::f32::consts::PI;

/// Settings of a state variable filter.
#[derive(Clone, Copy, Default)]
pub struct Tuning {
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}
impl Tuning {
    pub fn new(hz: f32, q: f32, rate: f32) -> Self {
        let g = (PI * (hz / rate).min(0.45)).tan();
        let k = 1. / q;
        let a1 = 1. / (1. + g * (g + k));
        Self {
            a1,
            a2: g * a1,
            a3: g * g * a1,
            k,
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
    fn next(&mut self, x: f32, t: &Tuning) -> (f32, f32) {
        let v = x - self.b;
        let band = t.a1 * self.a + t.a2 * v;
        let low = self.b + t.a2 * self.a + t.a3 * v;
        self.a = 2. * band - self.a;
        self.b = 2. * low - self.b;
        (low, band)
    }
    /// Band-pass with unit gain at the centre.
    #[inline]
    pub fn band(&mut self, x: f32, t: &Tuning) -> f32 {
        self.next(x, t).1 * t.k
    }
    #[inline]
    pub fn high(&mut self, x: f32, t: &Tuning) -> f32 {
        let (low, band) = self.next(x, t);
        x - t.k * band - low
    }
}

/// Spectral tilt around 5 kHz, 12 dB each way at the ends of the control.
#[derive(Default)]
pub struct Tilt {
    state: f32,
    g: f32,
    low: f32,
    high: f32,
}
impl Tilt {
    pub fn tune(&mut self, color: f32, rate: f32) {
        let g = (PI * (5000. / rate).min(0.45)).tan();
        self.g = g / (1. + g);
        let (low, high) = (db(-12. * color), db(12. * color));
        // Keep the level at 8 kHz: the control changes timbre, not loudness.
        let w = (8000f32 / 5000.).powi(2);
        let norm = ((low * low + high * high * w) / (1. + w)).sqrt();
        self.low = low / norm;
        self.high = high / norm;
    }
    #[inline]
    pub fn next(&mut self, x: f32) -> f32 {
        let v = (x - self.state) * self.g;
        let low = v + self.state;
        self.state = low + v;
        self.low * low + self.high * (x - low)
    }
    pub fn clear(&mut self) {
        self.state = 0.;
    }
}
