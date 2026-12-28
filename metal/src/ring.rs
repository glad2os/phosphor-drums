//! Ring modulation of the metal and the noise.
use std::f32::consts::{SQRT_2, TAU};

/// The carrier is shared by both channels. Its phase runs on between the hits,
/// only the sweep of its frequency starts again.
#[derive(Default)]
pub struct Ring {
    phase: f32,
    /// Cycles per internal sample.
    step: f32,
    /// Falls from 1 after a hit.
    sweep: f32,
    fall: f32,
    hz: f32,
    octaves: f32,
    /// Internal samples per host sample.
    factor: f32,
    rate: f32,
}
impl Ring {
    pub fn hit(&mut self) {
        self.sweep = 1.;
    }
    /// `fall` in milliseconds, `rate` of the host.
    pub fn tune(&mut self, hz: f32, semitones: f32, fall: f32, rate: f32, factor: usize) {
        self.hz = hz;
        self.octaves = semitones / 12.;
        self.fall = (-5000. / (fall * rate)).exp();
        self.rate = rate;
        self.factor = factor as f32;
    }
    /// Once per host sample.
    #[inline]
    pub fn advance(&mut self) {
        let hz = (self.hz * (self.octaves * self.sweep).exp2()).clamp(20., 12000.);
        self.step = hz / (self.rate * self.factor);
        self.sweep *= self.fall;
    }
    /// One host sample without sound.
    pub fn skip(&mut self) {
        if self.rate > 0. {
            self.advance();
            self.phase = (self.phase + self.step * self.factor).fract();
        }
    }
    /// The sine carrier with the power of 1, once per internal sample.
    #[inline]
    pub fn next(&mut self) -> f32 {
        let y = (TAU * self.phase).sin() * SQRT_2;
        self.phase = (self.phase + self.step).fract();
        y
    }
}

/// `amount` 0 is an exact bypass. `own` 1 replaces the sine by the metal itself.
#[inline]
pub fn modulate(x: f32, sine: f32, own: f32, amount: f32) -> f32 {
    if amount == 0. {
        return x;
    }
    let carrier = if own == 0. {
        sine
    } else {
        sine + ((8. * x).tanh() - sine) * own
    };
    x + (x * carrier - x) * amount
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_becomes_its_sum_and_difference() {
        let mut ring = Ring::default();
        ring.tune(1000., 0., 60., 48000., 2);
        ring.hit();
        let n = 9600;
        let mut y = Vec::new();
        for i in 0..n {
            if i % 2 == 0 {
                ring.advance();
            }
            let x = (TAU * (i * 6000 % 96000) as f32 / 96000.).sin();
            y.push(modulate(x, ring.next(), 0., 1.));
        }
        let level = |hz: usize| {
            let (mut re, mut im) = (0., 0.);
            for (i, y) in y.iter().enumerate() {
                let (s, c) = (std::f64::consts::TAU * (i * hz % 96000) as f64 / 96000.).sin_cos();
                re += *y as f64 * c;
                im += *y as f64 * s;
            }
            20. * (2. * re.hypot(im) / n as f64).log10()
        };
        let [low, tone, high] = [5000, 6000, 7000].map(level);
        println!("5, 6 and 7 kHz: {low:.1}, {tone:.1} and {high:.1} dB");
        assert!((low + 3.).abs() < 0.1 && (high + 3.).abs() < 0.1);
        assert!(tone < -40.);
    }

    #[test]
    fn the_sweep_ends_at_the_chosen_frequency() {
        let mut ring = Ring::default();
        ring.tune(900., 24., 50., 48000., 1);
        ring.hit();
        ring.advance();
        assert!((ring.step * 48000. - 3600.).abs() < 1.);
        // One fifth of the fall time is one time constant.
        (0..480).for_each(|_| ring.advance());
        let expected = 900. * (2. * (-1f32).exp()).exp2();
        assert!((ring.step * 48000. - expected).abs() < 1.);
        (0..48000).for_each(|_| ring.advance());
        assert!((ring.step * 48000. - 900.).abs() < 0.1);
        // The frequency stays in the audible range at the ends of the controls.
        for (hz, sweep, end) in [(8000., 48., 12000.), (20., -48., 20.)] {
            ring.tune(hz, sweep, 1000., 48000., 1);
            ring.hit();
            ring.advance();
            assert_eq!(ring.step * 48000., end);
        }
    }
}
