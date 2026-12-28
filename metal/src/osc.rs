//! Free-running oscillators of the 808 and CROSS models.
use crate::Rng;
use std::f32::consts::TAU;

pub const COUNT: usize = 6;

/// Often quoted frequencies of the original circuit, not measurements.
/// Density adds them in this order.
const DETUNED: [f32; COUNT] = [540., 800., 205.3, 522.7, 369.6, 304.4];
/// Multiples of one fundamental, each close to its detuned partner.
const HARMONIC: [f32; COUNT] = [615.9, 821.2, 205.3, 513.25, 410.6, 307.95];
/// Stereo place at full spread, -1..1.
const PAN: [f32; COUNT] = [-0.6, 0.6, 0.15, 0.85, -0.9, -0.1];

/// CROSS: three pairs of a sine and a square. Without clang all are multiples
/// of 265 Hz, and so are the sums and differences.
const CROSS_HARMONIC: [f32; COUNT] = [6360., 1060., 4770., 795., 3180., 530.];
const CROSS_DETUNED: [f32; COUNT] = [6143., 1187., 4591., 823., 3017., 541.];

/// Frequency of one oscillator before tuning.
pub fn hz(index: usize, clang: f32, cross: bool) -> f32 {
    let (from, to) = if cross {
        (CROSS_HARMONIC, CROSS_DETUNED)
    } else {
        (HARMONIC, DETUNED)
    };
    from[index] * (to[index] / from[index]).powf(clang)
}
/// Power-preserving channel gains. Both are exactly 1 without spread.
pub fn pan(index: usize, spread: f32) -> [f32; 2] {
    let p = PAN[index] * spread;
    [(1. + p).sqrt(), (1. - p).sqrt()]
}

/// Band-limited correction of a step at phase 0.
#[inline]
fn blep(phase: f32, step: f32) -> f32 {
    if phase < step {
        let t = phase / step;
        t + t - t * t - 1.
    } else if phase > 1. - step {
        let t = (phase - 1.) / step;
        t * t + t + t + 1.
    } else {
        0.
    }
}
#[inline]
fn square(phase: f32, step: f32) -> f32 {
    let naive = if phase < 0.5 { 1. } else { -1. };
    let half = if phase < 0.5 {
        phase + 0.5
    } else {
        phase - 0.5
    };
    naive + blep(phase, step) - blep(half, step)
}

/// The phases never restart between hits, so repeated hits differ.
#[derive(Clone, Copy, Default)]
pub struct Bank {
    phase: [f32; COUNT],
    /// Cycles per internal sample.
    pub step: [f32; COUNT],
}
impl Bank {
    /// The phases stand still until the next hit sets the steps.
    pub fn reset(&mut self, rng: &mut Rng) {
        self.step = [0.; COUNT];
        self.phase = std::array::from_fn(|_| (0.5 + 0.5 * rng.next()).fract());
    }
    #[inline]
    pub fn next(&mut self) -> [f32; COUNT] {
        std::array::from_fn(|i| {
            let y = square(self.phase[i], self.step[i]);
            self.phase[i] += self.step[i];
            if self.phase[i] >= 1. {
                self.phase[i] -= 1.;
            }
            y
        })
    }
    /// Products of the three pairs, in the first three places.
    #[inline]
    pub fn next_cross(&mut self) -> [f32; COUNT] {
        let mut y = [0.; COUNT];
        for (i, y) in y[..COUNT / 2].iter_mut().enumerate() {
            let sine = (TAU * self.phase[2 * i]).sin();
            *y = sine * square(self.phase[2 * i + 1], self.step[2 * i + 1]);
        }
        for (phase, step) in self.phase.iter_mut().zip(self.step) {
            *phase += step;
            if *phase >= 1. {
                *phase -= 1.;
            }
        }
        y
    }
    /// Advance silently by a few samples.
    pub fn skip(&mut self, samples: usize) {
        for (phase, step) in self.phase.iter_mut().zip(self.step) {
            *phase = (*phase + step * samples as f32).fract();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn square_has_little_aliasing() {
        // One second: every component falls on a whole number of Hz.
        const RATE: usize = 96000;
        const HZ: usize = 3217;
        let step = HZ as f32 / RATE as f32;
        let x: Vec<f64> = (0..RATE)
            .map(|i| square(((i * HZ) % RATE) as f32 / RATE as f32, step) as f64)
            .collect();
        let total = x.iter().map(|v| v * v).sum::<f64>() / RATE as f64;
        // Harmonics above the internal rate fold to these places.
        let mut folded: Vec<usize> = (1..800)
            .step_by(2)
            .map(|k| {
                let f = HZ * k % RATE;
                f.min(RATE - f)
            })
            .filter(|f| *f < 20000 && (f % HZ != 0 || (f / HZ).is_multiple_of(2)))
            .collect();
        folded.sort();
        folded.dedup();
        let mut power = 0.;
        for f in folded {
            // Goertzel filter.
            let c = 2. * (TAU * f as f64 / RATE as f64).cos();
            let (mut a, mut b) = (0., 0.);
            for v in &x {
                (a, b) = (v + c * a - b, a);
            }
            power += 2. * (a * a + b * b - c * a * b) / (RATE as f64).powi(2);
        }
        let ratio = 10. * (power / total).log10();
        println!("aliases below 20 kHz: {ratio:.1} dB");
        assert!(ratio < -50., "{ratio}");
    }
}
