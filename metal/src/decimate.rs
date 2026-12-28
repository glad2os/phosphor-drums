//! Conversion between the host rate and the internal rate.
//! The delays are the same whole numbers of samples at every quality.
use std::f64::consts::PI;

/// Delays of `Upsampler` and `Decimator` in host samples.
pub const UP: usize = 23;
pub const DOWN: usize = 21;

/// Taps of the final 2x stage and of the short 4x to 2x stage.
const LONG: usize = 79;
const SHORT: usize = 19;

/// Halfband FIR with a Kaiser window. Every second tap is zero, so one phase
/// of the input is only delayed and the other one is filtered.
struct Halfband<const HALF: usize> {
    /// First half of the symmetric nonzero taps, outermost first.
    taps: [f32; HALF],
    /// Input history of both phases, newest first, stored twice to stay contiguous.
    odd: Vec<f32>,
    even: Vec<f32>,
    at: usize,
}
impl<const HALF: usize> Halfband<HALF> {
    fn new(length: usize) -> Self {
        assert_eq!(length + 1, HALF * 4);
        let bessel = |x: f64| {
            let (mut sum, mut term) = (1., 1.);
            for k in 1..40 {
                term *= (x / 2. / k as f64).powi(2);
                sum += term;
            }
            sum
        };
        let centre = (length - 1) as f64 / 2.;
        let taps: [f64; HALF] = std::array::from_fn(|i| {
            let d = (2 * i) as f64 - centre;
            let window = bessel(5.65 * (1. - (d / centre).powi(2)).max(0.).sqrt());
            window * (PI * d / 2.).sin() / d
        });
        // Each phase passes DC with a gain of one half.
        let sum: f64 = 2. * taps.iter().sum::<f64>();
        Self {
            taps: taps.map(|v| (v * 0.5 / sum) as f32),
            odd: vec![0.; HALF * 4],
            even: vec![0.; HALF * 4],
            at: 0,
        }
    }
    /// Two input samples, one output sample.
    #[inline]
    fn pair(&mut self, a: f32, b: f32) -> f32 {
        let size = HALF * 2;
        self.at = if self.at == 0 { size - 1 } else { self.at - 1 };
        for (buffer, x) in [(&mut self.odd, a), (&mut self.even, b)] {
            buffer[self.at] = x;
            buffer[self.at + size] = x;
        }
        let x = &self.even[self.at..self.at + size];
        let (new, old) = x.split_at(HALF);
        let mut y = 0.5 * self.odd[self.at + HALF - 1];
        for ((t, a), b) in self.taps.iter().zip(new).zip(old.iter().rev()) {
            y += t * (a + b);
        }
        y
    }
    /// One input sample, two output samples.
    #[inline]
    fn split(&mut self, x: f32) -> [f32; 2] {
        let size = HALF * 2;
        self.at = if self.at == 0 { size - 1 } else { self.at - 1 };
        self.even[self.at] = x;
        self.even[self.at + size] = x;
        let x = &self.even[self.at..self.at + size];
        let (new, old) = x.split_at(HALF);
        let mut y = 0.;
        for ((t, a), b) in self.taps.iter().zip(new).zip(old.iter().rev()) {
            y += t * (a + b);
        }
        [x[HALF], 2. * y]
    }
    fn clear(&mut self) {
        self.odd.fill(0.);
        self.even.fill(0.);
    }
}

/// One channel. Lower qualities fill the missing samples with zeros and enter
/// the delayed phase of the filters: their output is an exact delayed copy, and
/// a change of quality keeps the history.
pub struct Decimator {
    short: Halfband<5>,
    long: Halfband<20>,
}
impl Decimator {
    pub fn new() -> Self {
        Self {
            short: Halfband::new(SHORT),
            long: Halfband::new(LONG),
        }
    }
    /// The first `factor` values of `x` are one host sample at the internal rate.
    #[inline]
    pub fn next(&mut self, x: &[f32; 4], factor: usize) -> f32 {
        let [a, b, c, d] = match factor {
            4 => *x,
            2 => [2. * x[0], 0., 2. * x[1], 0.],
            _ => [4. * x[0], 0., 0., 0.],
        };
        let first = self.short.pair(a, b);
        let second = self.short.pair(c, d);
        self.long.pair(first, second)
    }
    pub fn clear(&mut self) {
        self.short.clear();
        self.long.clear();
    }
}

/// One channel. Lower qualities take every second or fourth sample of the
/// highest one.
pub struct Upsampler {
    long: Halfband<20>,
    short: Halfband<5>,
    last: f32,
}
impl Upsampler {
    pub fn new() -> Self {
        Self {
            long: Halfband::new(LONG),
            short: Halfband::new(SHORT),
            last: 0.,
        }
    }
    /// The first `factor` values of the result are one host sample.
    #[inline]
    pub fn next(&mut self, x: f32, factor: usize) -> [f32; 4] {
        let [first, second] = self.long.split(x);
        // One more sample of delay makes the sum a whole number of host samples.
        let [a, b] = self.short.split(self.last);
        let [c, d] = self.short.split(first);
        self.last = second;
        match factor {
            4 => [a, b, c, d],
            2 => [a, c, 0., 0.],
            _ => [a, 0., 0., 0.],
        }
    }
    pub fn clear(&mut self) {
        self.long.clear();
        self.short.clear();
        self.last = 0.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    /// Output level in dB of a unit sine at the internal rate, 44.1 kHz host.
    fn level(hz: f64, factor: usize) -> f64 {
        let rate = 44100. * factor as f64;
        let mut d = Decimator::new();
        let n = 44100 / 4;
        let mut power = 0.;
        for i in 0..n + 200 {
            let mut x = [0.; 4];
            for (j, x) in x[..factor].iter_mut().enumerate() {
                *x = (TAU * hz * (i * factor + j) as f64 / rate).sin() as f32;
            }
            let y = d.next(&x, factor) as f64;
            if i >= 200 {
                power += y * y;
            }
        }
        10. * (2. * power / n as f64).log10()
    }

    #[test]
    fn top_octave_is_flat_and_images_are_rejected() {
        for factor in [2, 4] {
            let pass = level(20000., factor);
            // These tones fold onto 18 and 20 kHz.
            let (alias18, alias20) = (level(26100., factor), level(24100., factor));
            println!("{factor}x: 20k {pass:.3} dB, onto 18k {alias18:.1}, onto 20k {alias20:.1}");
            assert!(pass.abs() < 0.1, "{factor} {pass}");
            assert!(alias18 < -60., "{factor} {alias18}");
            assert!(alias20 < -55., "{factor} {alias20}");
        }
        // Tones below the internal Nyquist rate that fold into the audible band.
        for hz in [68200., 70200., 78000., 86200.] {
            let alias = level(hz, 4);
            println!("4x: {hz} {alias:.1} dB");
            assert!(alias < -60., "{hz} {alias}");
        }
    }

    #[test]
    fn delay_is_whole_and_equal_at_every_quality() {
        for factor in [1, 2, 4] {
            let mut d = Decimator::new();
            // A slow raised cosine keeps the band edge out of the measurement.
            let bump = |t: f64| {
                if (0. ..64.).contains(&t) {
                    0.5 - 0.5 * (TAU * t / 64.).cos()
                } else {
                    0.
                }
            };
            for i in 0..128 {
                let mut x = [0.; 4];
                for (j, x) in x[..factor].iter_mut().enumerate() {
                    *x = bump(i as f64 + j as f64 / factor as f64) as f32;
                }
                let y = d.next(&x, factor);
                let expected = bump(i as f64 - DOWN as f64) as f32;
                assert!((y - expected).abs() < 1e-3, "{factor} {i} {y} {expected}");
                if factor == 1 {
                    assert_eq!(y, expected);
                }
            }
        }
    }

    #[test]
    fn up_and_down_is_a_flat_whole_delay() {
        for factor in [1, 2, 4] {
            for hz in [100., 5000., 15000., 20000.] {
                let (mut up, mut down) = (Upsampler::new(), Decimator::new());
                let at = |i: usize| (TAU * hz * i as f64 / 44100.).sin();
                let (mut error, mut power) = (0., 0.);
                for i in 0..4000 {
                    let y = down.next(&up.next(at(i) as f32, factor), factor) as f64;
                    if i >= 200 {
                        error += (y - at(i - UP - DOWN)).powi(2);
                        power += at(i - UP - DOWN).powi(2);
                    }
                }
                let error = 10. * (error / power).log10();
                println!("{factor}x {hz} Hz: error {error:.1} dB");
                assert!(error < -50., "{factor} {hz} {error}");
            }
        }
    }
}
