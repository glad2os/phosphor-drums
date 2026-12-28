//! Lower sample rate and fewer bits. The aliasing is intended.
pub struct Crush {
    phase: f32,
    held: [f32; 2],
    step: f32,
    levels: f32,
}
impl Crush {
    pub fn new() -> Self {
        Self {
            phase: 1.,
            held: [0.; 2],
            step: 1.,
            levels: 2048.,
        }
    }
    /// From 40 kHz and 12 bits down to 4 kHz and 4 bits.
    pub fn tune(&mut self, amount: f32, rate: f32) {
        self.step = (40000. * 0.1f32.powf(amount) / rate).min(1.);
        self.levels = (11. - 8. * amount).exp2();
    }
    /// The first sample after this is taken at once.
    pub fn clear(&mut self) {
        self.phase = 1.;
        self.held = [0.; 2];
    }
    /// `wet` blends the effect in, 0 returns the input itself.
    #[inline]
    pub fn next(&mut self, x: [f32; 2], wet: f32) -> [f32; 2] {
        if wet == 0. {
            self.held = x;
            return x;
        }
        if self.phase >= 1. {
            self.phase -= 1.;
            self.held = x.map(|v| (v * self.levels).round() / self.levels);
        }
        self.phase += self.step;
        std::array::from_fn(|i| x[i] + wet * (self.held[i] - x[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_is_an_exact_bypass() {
        let mut crush = Crush::new();
        crush.tune(0., 48000.);
        for i in 0..1000 {
            let x = [(i as f32 * 0.37).sin(), (i as f32 * 1.7).cos()];
            assert_eq!(crush.next(x, 0.), x);
        }
    }

    #[test]
    fn full_amount_holds_samples_on_a_coarse_grid() {
        let mut crush = Crush::new();
        crush.tune(1., 48000.);
        let y: Vec<_> = (0..4800)
            .map(|i| crush.next([(i as f32 * 0.1).sin(); 2], 1.)[0])
            .collect();
        let changes = y.windows(2).filter(|w| (w[0] - w[1]).abs() > 1e-3).count();
        // 0.1 s at 4 kHz.
        assert!((300..=400).contains(&changes), "{changes}");
        assert!(y.iter().all(|v| (v * 8. - (v * 8.).round()).abs() < 1e-4));
    }
}
