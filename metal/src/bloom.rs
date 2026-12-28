//! Delayed energy transfer from the low part of the sound to the high one.
//! It runs once every `STEP` samples and only goes upwards, so it cannot run away.

/// Host samples between control updates.
pub const STEP: usize = 32;

/// Two one-pole stages: the top opens about one `swell` after the hit.
#[derive(Clone, Copy, Default)]
pub struct Bloom {
    a: f32,
    b: f32,
    coeff: f32,
    keep: f32,
}
impl Bloom {
    /// `t60` is the time in which a closing pedal removes the stored energy.
    pub fn tune(&mut self, swell: f32, t60: f32, rate: f32) {
        let step = STEP as f32 / rate;
        self.coeff = 1. - (-step / swell).exp();
        self.keep = (-6.9078 * step / t60).exp();
    }
    pub fn next(&mut self, low_energy: f32) -> f32 {
        self.a = (self.a + self.coeff * (low_energy - self.a)) * self.keep;
        self.b = (self.b + self.coeff * (self.a - self.b)) * self.keep;
        self.b
    }
    pub fn clear(&mut self) {
        self.a = 0.;
        self.b = 0.;
    }
}
