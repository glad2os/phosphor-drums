//! Snare wires: stereo band noise driven by an envelope or by the skin.
use crate::{Params, Rng, sample};
use phosphor_core::{clip, db};
use std::f32::consts::{PI, SQRT_2};

/// Topology-preserving state variable filter, Butterworth response.
#[derive(Clone, Copy, Default)]
struct Svf {
    g: f32,
    a: f32,
    s: [f32; 2],
}
impl Svf {
    fn tune(&mut self, hz: f32, rate: f32) {
        self.g = (PI * hz / rate).tan();
        self.a = 1. / (1. + self.g * (self.g + SQRT_2));
    }
    /// Returns (low, high).
    fn next(&mut self, x: f32) -> (f32, f32) {
        let high = (x - (self.g + SQRT_2) * self.s[0] - self.s[1]) * self.a;
        let band = self.g * high + self.s[0];
        let low = self.g * band + self.s[1];
        self.s = [self.g * high + band, self.g * band + low];
        (low, high)
    }
}

/// Noise bandwidth in Hz of the 12 dB/oct high-pass and low-pass pair.
fn bandwidth(low: f32, high: f32, nyquist: f32) -> f32 {
    const STEPS: usize = 96;
    let ratio = (nyquist / 10.).powf(1. / STEPS as f32);
    let mut f = 10.;
    let mut sum = 0.;
    for _ in 0..STEPS {
        let next = f * ratio;
        let mid = (f * next).sqrt();
        let (h, l) = ((mid / low).powi(4), (mid / high).powi(4));
        sum += (next - f) * h / ((1. + h) * (1. + l));
        f = next;
    }
    sum
}

/// RMS of both noise bands at level 1.
const LEVEL: f32 = 0.35;
/// Matches the skin-driven level to the enveloped level on the start preset.
const CONTACT: f32 = 1.75;
/// `decay` value that leaves the contact release unscaled.
const DECAY: f32 = 190.;
/// Delay of a recording in the side channel.
const SIDE_MS: f32 = 11.;

#[derive(Default)]
struct Channel {
    rng: Rng,
    low: Svf,
    high: Svf,
    air_low: Svf,
    air_high: Svf,
}
impl Channel {
    fn next(&mut self, x: f32, band: f32, air: f32) -> f32 {
        let body = self.low.next(self.high.next(x).1).0;
        let top = self.air_low.next(self.air_high.next(x).1).0;
        body * band + top * air
    }
}

/// rattle = 0: classic enveloped noise; 1: the skin drives the wires.
#[derive(Default)]
pub(crate) struct Wires {
    mid: Channel,
    side: Channel,
    band: f32,
    air: f32,
    spread: f32,
    gain: f32,
    env: f32,
    decay: f32,
    level: f32,
    release: f32,
    tight: f32,
    rattle: f32,
    grit: f32,
    makeup: f32,
    /// Position in the recording, in oversampled samples, and the side delay.
    index: usize,
    factor: usize,
    delay: usize,
    /// Recording values cut off by a new hit, fading in 1 ms.
    last: [f32; 2],
    carry: [f32; 2],
    /// Output level just before the last hit.
    before: f32,
    fade: f32,
    fade_step: f32,
}
impl Wires {
    /// `gain` and `dark` (octaves) come from velocity.
    pub fn hit(
        &mut self,
        p: &Params,
        gain: f32,
        dark: f32,
        host: f32,
        factor: usize,
        seeds: [u64; 2],
    ) {
        let rate = host * factor as f32;
        self.before = self.mix();
        // A fixed ceiling keeps the noise level equal at every host rate.
        let ceiling = (0.45 * host).min(20000.);
        let half = (p.width * 0.5).exp2();
        let high = (p.color * half).min(ceiling);
        let low = (p.color / half).min(ceiling);
        let top = 7000f32.min(ceiling);
        for (c, seed) in [&mut self.mid, &mut self.side].into_iter().zip(seeds) {
            c.rng = Rng::new(seed);
            c.high.tune(low * (-0.5 * dark).exp2(), rate);
            c.low.tune(high * (-dark).exp2(), rate);
            c.air_high.tune(top, rate);
            c.air_low.tune(ceiling, rate);
        }
        // White noise has variance 1/3, spread evenly up to the Nyquist frequency.
        let scale = |bw: f32| LEVEL * (1.5 * rate / bw).sqrt();
        self.band = scale(bandwidth(low, high, rate * 0.5));
        self.air = p.air * (-0.5 * dark).exp2() * scale(bandwidth(top, ceiling, rate * 0.5));
        self.spread = p.spread;

        self.gain = gain;
        // Noise tails add as energy, a roll stays within 2 dB of one hit.
        self.env = self.env.max(self.env.hypot(gain).min(1.25 * gain));
        self.decay = (-6907.8 / (p.decay * rate)).exp();
        self.rattle = p.rattle;
        self.tight = 0.15 * p.tight * p.tight;
        let release = 25. * (3f32 / 25.).powf(p.tight) * p.decay / DECAY;
        self.release = (-1000. / (release * rate)).exp();
        self.grit = db(p.grit);
        // Grit adds harmonics and sustain: noise at 0.5 keeps its level.
        self.makeup = 0.5 / clip(0.5 * self.grit);

        self.index = 0;
        self.factor = factor;
        self.delay = (SIDE_MS * 0.001 * host) as usize * factor;
        self.fade = 1.;
        self.fade_step = 1000. / rate;
    }
    /// A recording has its own spectrum and level: drop the noise scaling.
    pub fn use_recording(&mut self, p: &Params, dark: f32) {
        self.band = LEVEL;
        self.air = LEVEL * p.air * (-0.5 * dark).exp2();
        // The tail keeps its level when the envelope jumps up.
        let keep = (self.before / self.mix().max(1e-20)).min(1.);
        self.carry = self.last.map(|v| v * keep);
        for c in [&mut self.mid, &mut self.side] {
            for f in [&mut c.low, &mut c.high, &mut c.air_low, &mut c.air_high] {
                f.s = f.s.map(|v| v * keep);
            }
        }
    }
    /// Envelope level: classic at rattle 0, skin contact at 1.
    fn mix(&self) -> f32 {
        self.env + (self.level - self.env) * self.rattle
    }
    /// Next pair of source values: independent noise, or the recording and its
    /// delayed copy. The delay sits in the side channel, so mono stays clean.
    fn source(&mut self, recording: &[f32]) -> [f32; 2] {
        if recording.is_empty() {
            let side = if self.spread == 0. {
                0.
            } else {
                self.side.rng.next()
            };
            return [self.mid.rng.next(), side];
        }
        let late = self.index.checked_sub(self.delay);
        let mut x = [
            sample::at(recording, self.index, self.factor),
            late.map_or(0., |i| sample::at(recording, i, self.factor)),
        ];
        self.index = self.index.saturating_add(1);
        if self.fade > 0. {
            for (x, old) in x.iter_mut().zip(self.carry) {
                *x += old * self.fade;
            }
            self.fade -= self.fade_step;
        }
        self.last = x;
        x
    }
    fn saturate(&self, x: f32) -> f32 {
        clip(x * self.grit) * self.makeup
    }
    /// `motion` is the skin movement of a full hit, 0..1.
    pub fn next(&mut self, motion: f32, recording: &[f32]) -> [f32; 2] {
        let contact = (motion - self.tight).max(0.) * self.gain * CONTACT;
        self.level = contact.max(self.level * self.release); // wires ring on after contact
        let level = self.mix();
        self.env *= self.decay;
        if self.env < 1e-20 {
            self.env = 0.
        }
        if self.level < 1e-20 {
            self.level = 0.
        }
        let x = self.source(recording);
        let mid = self.mid.next(x[0], self.band, self.air) * level;
        if self.spread == 0. {
            return [self.saturate(mid); 2];
        }
        let side = self.side.next(x[1], self.band, self.air) * level * self.spread;
        [self.saturate(mid + side), self.saturate(mid - side)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wires(rattle: f32) -> Wires {
        let p = Params {
            rattle,
            ..Default::default()
        };
        let mut w = Wires::default();
        w.hit(&p, 1., 0., 48000., 1, [1, 2]);
        w
    }
    #[test]
    fn a_still_skin_leaves_driven_wires_silent() {
        let (mut driven, mut classic) = (wires(1.), wires(0.));
        let mut energy = 0.;
        for _ in 0..4800 {
            assert_eq!(driven.next(0., &[]), [0., 0.]);
            energy += classic.next(0., &[])[0].abs();
        }
        assert!(energy > 1.);
    }
    #[test]
    fn noise_level_ignores_rate_and_width() {
        for (host, factor) in [(44100., 1), (48000., 1), (96000., 1), (192000., 4)] {
            let rate = host * factor as f32;
            for (color, width) in [(3200., 3.), (1000., 0.5), (800., 6.)] {
                let p = Params {
                    color,
                    width,
                    air: 0.,
                    ..Default::default()
                };
                let mut c = Wires::default();
                c.hit(&p, 1., 0., host, factor, [3, 4]);
                let n = rate as usize;
                let power: f32 = (0..n)
                    .map(|_| {
                        let x = c.source(&[])[0];
                        c.mid.next(x, c.band, 0.).powi(2)
                    })
                    .sum();
                let ratio = (power / n as f32).sqrt() / LEVEL;
                assert!((0.85..1.15).contains(&ratio), "{rate} {color} {ratio}");
            }
        }
    }
}
