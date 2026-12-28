//! DSP and WAV helpers shared by the Phosphor instruments.
mod room;
pub use room::Room;
use std::{error::Error, f64::consts::PI, io::Read};

pub fn db(x: f32) -> f32 {
    10f32.powf(x / 20.)
}
/// Bounded rational approximation of tanh.
#[inline]
pub fn clip(x: f32) -> f32 {
    let x = x.clamp(-3., 3.);
    x * (27. + x * x) / (27. + 9. * x * x)
}

// Symmetric Blackman-windowed halfband FIR. Store the two phases separately.
// One phase has only its centre tap, the other has seven symmetric pairs.
#[derive(Default)]
pub struct Halfband {
    even: [f32; 14],
    odd: [f32; 7],
}
impl Halfband {
    /// Decimate two consecutive input samples into one output sample.
    #[inline]
    pub fn pair(&mut self, a: f32, b: f32) -> f32 {
        self.even.copy_within(..13, 1);
        self.even[0] = a;
        let mut y = self.odd[6] * 0.5;
        self.odd.copy_within(..6, 1);
        self.odd[0] = b;
        for (i, c) in [
            0.31263623,
            -0.09010776,
            0.04010779,
            -0.017917197,
            0.007100923,
            -0.0022303062,
            0.0004103267,
        ]
        .iter()
        .enumerate()
        {
            y += c * (self.even[6 - i] + self.even[7 + i]);
        }
        y
    }
}

/// Read a WAV and average its channels.
pub fn read_mono(input: impl Read) -> Result<(Vec<f32>, u32), Box<dyn Error>> {
    let mut mono = Vec::new();
    let rate = read(input, |channel, channels, x| {
        if channel == 0 {
            mono.push(0.);
        }
        *mono.last_mut().unwrap() += x / channels as f32;
    })?;
    if mono.iter().any(|x| !x.is_finite()) {
        return Err("non-finite sample".into());
    }
    Ok((mono, rate))
}
/// Left and right.
pub type Stereo = [Vec<f32>; 2];
/// Read the first two channels of a WAV. A mono file fills both.
pub fn read_stereo(input: impl Read) -> Result<(Stereo, u32), Box<dyn Error>> {
    let mut stereo = [Vec::new(), Vec::new()];
    let rate = read(input, |channel, channels, x| {
        if channel < 2 {
            stereo[channel].push(x);
        }
        if channels == 1 {
            stereo[1].push(x);
        }
    })?;
    if stereo.iter().flatten().any(|x| !x.is_finite()) {
        return Err("non-finite sample".into());
    }
    Ok((stereo, rate))
}
/// Call `push` with the channel, the number of channels and the sample.
/// Returns the rate.
fn read(input: impl Read, mut push: impl FnMut(usize, usize, f32)) -> Result<u32, Box<dyn Error>> {
    let mut r = hound::WavReader::new(input)?;
    let spec = r.spec();
    let channels = spec.channels as usize;
    if !(1..=16).contains(&channels)
        || !(8000..=384000).contains(&spec.sample_rate)
        || !(1..=32).contains(&spec.bits_per_sample)
    {
        return Err("unsupported WAV".into());
    }
    match spec.sample_format {
        hound::SampleFormat::Float => {
            for (i, x) in r.samples::<f32>().enumerate() {
                push(i % channels, channels, x?);
            }
        }
        hound::SampleFormat::Int => {
            for (i, x) in r.samples::<i32>().enumerate() {
                push(i % channels, channels, x? as f32);
            }
        }
    }
    Ok(spec.sample_rate)
}

// Blackman-windowed sinc, centred at each output time. Cache fractional
// kernels lazily and widen the low pass in time when downsampling.
pub fn resample(x: &[f32], from: u32, to: u32, limit: usize) -> Vec<f32> {
    let n = ((x.len() as u64 * to as u64 / from as u64) as usize).min(limit);
    if from == to {
        return x[..n].to_vec();
    }
    const PHASES: usize = 512;
    let cutoff = (to as f64 / from as f64).min(1.) * 0.94;
    let radius = (24. / cutoff).ceil() as usize;
    let mut kernels = vec![Vec::new(); PHASES + 1];
    (0..n)
        .map(|i| {
            let pos = i as f64 * from as f64 / to as f64;
            let center = pos as usize;
            let phase = (pos.fract() * PHASES as f64).round() as usize;
            let taps = &mut kernels[phase];
            if taps.is_empty() {
                for j in 0..2 * radius {
                    let t = (j + 1) as f64 - radius as f64 - phase as f64 / PHASES as f64;
                    let w = PI * t / radius as f64;
                    let s = PI * t * cutoff;
                    let sinc = if s == 0. { 1. } else { s.sin() / s };
                    taps.push(
                        (cutoff * sinc * (0.42 + 0.5 * w.cos() + 0.08 * (2. * w).cos())) as f32,
                    );
                }
            }
            let start = (center + 1).saturating_sub(radius);
            let skip = radius.saturating_sub(center + 1);
            x[start..]
                .iter()
                .zip(&taps[skip..])
                .map(|(v, c)| v * c)
                .sum()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(hz: f64) -> Vec<f32> {
        (0..9600)
            .map(|i| (2. * PI * hz * i as f64 / 96000.).sin() as f32)
            .collect()
    }
    #[test]
    fn rejects_foldover() {
        for (freq, pass) in [(1000., true), (30000., false)] {
            let out = resample(&tone(freq), 96000, 44100, 5000);
            let peak = out[100..4300].iter().fold(0f32, |p, v| p.max(v.abs()));
            assert!(if pass { peak > 0.99 } else { peak < 0.001 });
        }
    }
    #[test]
    fn halfband_keeps_dc_and_rejects_stopband() {
        let mut f = Halfband::default();
        let mut g = Halfband::default();
        for i in 0..100 {
            let y = f.pair(1., 1.);
            let tone = |j| (std::f32::consts::TAU * 0.375 * (2 * i + j) as f32).sin();
            let z = g.pair(tone(0), tone(1));
            if i > 20 {
                assert!((y - 1.).abs() < 1e-5);
                assert!(z.abs() < 0.001);
            }
        }
    }
}
