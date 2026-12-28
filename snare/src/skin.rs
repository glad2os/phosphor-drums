//! Tone sources of the drum body. Output is mono and includes the hit gain.
use crate::{Model, Params};
use std::f32::consts::TAU;

const MODES: usize = 6;
const HARMONIC: [f32; MODES] = [1., 1.5, 2., 2.5, 3., 3.5];
/// Zeros of the Bessel functions relative to the (0,1) mode.
const MEMBRANE: [f32; MODES] = [1., 1.593, 2.136, 2.295, 2.653, 2.917];
/// J_m(k * r) for r = 0..0.9 in steps of 0.05.
/// Modes: (0,1), (1,1), (2,1), (0,2), (3,1), (1,2).
#[rustfmt::skip]
const BESSEL: [[f32; 19]; MODES] = [
    [1.00000, 0.99639, 0.98559, 0.96773, 0.94300, 0.91166, 0.87405, 0.83058, 0.78172, 0.72798, 0.66994, 0.60821, 0.54346, 0.47635, 0.40759, 0.33789, 0.26797, 0.19854, 0.13029],
    [0.00000, 0.09535, 0.18809, 0.27567, 0.35572, 0.42609, 0.48491, 0.53068, 0.56229, 0.57905, 0.58072, 0.56751, 0.54005, 0.49940, 0.44701, 0.38463, 0.31431, 0.23829, 0.15895],
    [0.00000, 0.00820, 0.03225, 0.07058, 0.12065, 0.17916, 0.24221, 0.30553, 0.36481, 0.41589, 0.45506, 0.47929, 0.48640, 0.47519, 0.44557, 0.39851, 0.33601, 0.26100, 0.17715],
    [1.00000, 0.98105, 0.92526, 0.83580, 0.71773, 0.57764, 0.42333, 0.26322, 0.10590, -0.04042, -0.16841, -0.27203, -0.34693, -0.39060, -0.40255, -0.38424, -0.33896, -0.27153, -0.18799],
    [0.00000, 0.00067, 0.00527, 0.01724, 0.03906, 0.07193, 0.11555, 0.16810, 0.22632, 0.28581, 0.34146, 0.38792, 0.42018, 0.43408, 0.42679, 0.39713, 0.34582, 0.27546, 0.19038],
    [0.00000, 0.17271, 0.32964, 0.45662, 0.54251, 0.58030, 0.56780, 0.50779, 0.40764, 0.27851, 0.13411, -0.01078, -0.14185, -0.24674, -0.31626, -0.34531, -0.33323, -0.28375, -0.20447],
];
/// FM index at full strike.
const INDEX: f32 = 4.;

/// Mode amplitudes for a strike position, 0 = centre, 1 = edge. The sum is 1.
fn excitation(strike: f32) -> [f32; MODES] {
    let at = strike * 18.;
    let i = (at as usize).min(17);
    let a = BESSEL.map(|t| (t[i] + (t[i + 1] - t[i]) * (at - i as f32)).abs());
    let sum: f32 = a.iter().sum();
    a.map(|v| v / sum)
}

/// Decaying phasor: stays stable while pitch moves.
#[derive(Clone, Copy, Default)]
struct Mode {
    re: f32,
    im: f32,
    ratio: f32,
    decay: f32,
}
impl Mode {
    /// Add energy to the ringing state. Only `re` moves, so the output has no step.
    /// A roll fills the mode up to the level of its loudest hit, never above.
    fn strike(&mut self, energy: f32) {
        let limit = energy.max(self.re.hypot(self.im));
        let room = (limit * limit - self.im * self.im).max(0.).sqrt();
        self.re = (self.re + energy).min(room);
    }
    fn next(&mut self, hz: f32, rate: f32) -> f32 {
        let (s, c) = (TAU * hz * self.ratio / rate).sin_cos();
        let (re, im) = (self.re, self.im);
        self.re = (re * c - im * s) * self.decay;
        self.im = (re * s + im * c) * self.decay;
        self.im
    }
}

#[derive(Clone, Copy, Default)]
struct Osc {
    phase: f32,
    amp: f32,
    ratio: f32,
    decay: f32,
}
impl Osc {
    /// Advance by one sample. Returns the phase in cycles and the amplitude.
    fn next(&mut self, step: f32) -> (f32, f32) {
        let now = (self.phase, self.amp);
        self.phase = (self.phase + step * self.ratio).fract();
        self.amp *= self.decay;
        now
    }
    fn triangle(&mut self, step: f32) -> f32 {
        let (phase, amp) = self.next(step);
        (1. - 4. * ((phase + 0.25).fract() - 0.5).abs()) * amp
    }
    fn sine(&mut self, step: f32) -> f32 {
        let (phase, amp) = self.next(step);
        (TAU * phase).sin() * amp
    }
}

pub(crate) struct Skin {
    model: Model,
    modes: [Mode; MODES],
    osc: [Osc; 2],
    rate: f32,
    /// Modes fade out below this frequency, 0.45 of the host rate.
    ceiling: f32,
    tune: f32,
    drop: f32,
    bend: f32,
    fall: f32,
    gain: f32,
    /// Source output without the carry.
    body: f32,
    last: f32,
    /// Old signal cut off by an oscillator restart, fading in about 1 ms.
    carry: f32,
    carry_step: f32,
    /// Largest sample step of this hit and of the one before.
    slope: [f32; 2],
}
impl Skin {
    pub fn new() -> Self {
        Self {
            model: Model::M909,
            modes: Default::default(),
            osc: Default::default(),
            rate: 1.,
            ceiling: 0.,
            tune: 0.,
            drop: 0.,
            bend: 0.,
            fall: 0.,
            gain: 1.,
            body: 0.,
            last: 0.,
            carry: 0.,
            carry_step: 0.,
            slope: [0.; 2],
        }
    }
    /// `rate` includes oversampling. Membrane modes ring on, oscillators restart.
    pub fn hit(&mut self, p: &Params, gain: f32, rate: f32, host: f32) {
        let switched = self.model != p.model;
        self.model = p.model;
        self.rate = rate;
        self.ceiling = 0.45 * host;
        self.tune = p.tune;
        self.drop = p.drop / 12.;
        self.bend = 1.;
        self.fall = (-5000. / (p.fall * rate)).exp();
        self.gain = gain;
        let decay = |ratio: f32| {
            let ring = p.ring / ratio.powf(3. * p.damp);
            (-6907.8 / (ring * rate)).exp()
        };
        let osc = |ratio: f32, amp: f32, decay: f32| Osc {
            phase: 0.,
            amp,
            ratio,
            decay,
        };
        self.slope = [0., self.slope[0]];
        if switched || p.model != Model::Skin {
            self.carry = self.last;
            self.carry_step = self.last.abs() * 1000. / rate;
            self.body = 0.;
        }
        match p.model {
            Model::M909 | Model::M808 => {
                let ratio = 1.4 + 0.6 * p.tone;
                let amp = gain / (1. + p.strike);
                self.osc = [
                    osc(1., amp, decay(1.)),
                    osc(ratio, amp * p.strike, decay(ratio)),
                ];
            }
            Model::Fm => {
                // The second oscillator is the modulator, its amplitude is the index.
                let index = p.ring / 8f32.powf(p.damp);
                self.osc = [
                    osc(1., gain, decay(1.)),
                    osc(
                        1. + 2.5 * p.tone,
                        INDEX * p.strike,
                        (-6907.8 / (index * rate)).exp(),
                    ),
                ];
            }
            Model::Skin => {
                if switched {
                    self.modes = Default::default();
                }
                let energy = excitation(p.strike);
                for (i, m) in self.modes.iter_mut().enumerate() {
                    m.ratio = HARMONIC[i] + (MEMBRANE[i] - HARMONIC[i]) * p.tone;
                    m.decay = decay(m.ratio);
                    m.strike(energy[i] * gain);
                }
            }
        }
    }
    pub fn next(&mut self) -> f32 {
        let hz = self.tune * (self.drop * self.bend).exp2();
        self.bend *= self.fall;
        if self.bend < 1e-20 {
            self.bend = 0.
        }
        let body = match self.model {
            Model::M909 => {
                let step = hz / self.rate;
                self.osc[0].triangle(step) + self.osc[1].triangle(step)
            }
            Model::M808 => {
                let step = hz / self.rate;
                self.osc[0].sine(step) + self.osc[1].sine(step)
            }
            Model::Fm => {
                let step = hz / self.rate;
                let bend = self.osc[1].sine(step);
                let (phase, amp) = self.osc[0].next(step);
                (TAU * phase + bend).sin() * amp
            }
            Model::Skin => {
                let mut sum = 0.;
                for m in &mut self.modes {
                    let headroom = 10. * (1. - hz * m.ratio / self.ceiling);
                    sum += m.next(hz, self.rate) * headroom.clamp(0., 1.);
                }
                sum
            }
        };
        let step = body - self.body;
        self.body = body;
        self.slope[0] = self.slope[0].max(step.abs());
        if self.carry != 0. {
            // Never move faster than the hits themselves do: a fade that runs
            // along with the new attack waits until the attack turns back.
            let limit = self.slope[0].max(self.slope[1]);
            let fade = -self.carry.signum() * self.carry_step.min(self.carry.abs());
            self.carry += fade.clamp(-limit - step, limit - step);
            if self.carry.abs() < 1e-7 {
                self.carry = 0.
            }
        }
        self.last = body + self.carry;
        self.last
    }
    /// Skin movement before the hit gain, for the wire contact.
    pub fn motion(&self) -> f32 {
        (self.last.abs() / self.gain).min(1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn centre_strike_excites_only_round_modes() {
        let p = Params {
            model: Model::Skin,
            strike: 0.,
            ..Default::default()
        };
        let mut skin = Skin::new();
        skin.hit(&p, 1., 48000., 48000.);
        for _ in 0..4800 {
            skin.next();
            for i in [1, 2, 4, 5] {
                assert_eq!((skin.modes[i].re, skin.modes[i].im), (0., 0.));
            }
        }
        assert!(skin.modes[0].re.hypot(skin.modes[0].im) > 0.);
        for i in 0..=100 {
            let a = excitation(i as f32 / 100.);
            assert!((a.iter().sum::<f32>() - 1.).abs() < 1e-5);
        }
        assert!(excitation(0.4)[1] > 0.05);
    }
    #[test]
    fn repeated_strikes_stay_bounded_without_a_step() {
        let mut m = Mode {
            ratio: 1.,
            decay: 0.99999,
            ..Default::default()
        };
        for i in 0..20000 {
            if i % 100 == 0 {
                let before = m.im;
                m.strike(1.);
                assert_eq!(m.im, before);
            }
            assert!(m.next(185., 48000.).abs() <= 1. + 1e-3);
        }
    }
}
