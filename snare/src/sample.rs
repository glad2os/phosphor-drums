//! Preparation of the WAV slots. Everything here except `at` allocates.
use phosphor_core::resample;

const CRACK_MS: f32 = 24.;
const WIRES_MS: f32 = 1000.;
/// Peak of a recorded crack, close to the synthetic one.
const CRACK_PEAK: f32 = 0.8;

/// Drop leading silence, convert the rate and keep the first `ms`.
fn trim(input: &[f32], from: u32, to: u32, ms: f32) -> Result<Vec<f32>, &'static str> {
    if !(8000..=384000).contains(&from) || input.iter().any(|v| !v.is_finite()) {
        return Err("invalid WAV rate or samples");
    }
    let peak = |x: &[f32]| x.iter().fold(0f32, |p, v| p.max(v.abs()));
    let floor = peak(input) * 0.01;
    if floor < 1e-12 {
        return Err("silent WAV");
    }
    let start = input.iter().position(|v| v.abs() >= floor).unwrap();
    let limit = (to as f32 * ms * 0.001).round() as usize;
    let mut out = resample(&input[start..], from, to, limit);
    let top = peak(&out);
    if out.len() < 2 || top < 1e-12 {
        return Err("WAV too short");
    }
    out.iter_mut().for_each(|v| *v /= top);
    Ok(out)
}
pub(crate) fn crack(input: &[f32], from: u32, to: u32) -> Result<Vec<f32>, &'static str> {
    let mut out = trim(input, from, to, CRACK_MS)?;
    let last = (out.len() - 1) as f32;
    for (i, v) in out.iter_mut().enumerate() {
        *v *= CRACK_PEAK * (1. - i as f32 / last).powi(2);
    }
    Ok(out)
}
/// The loudest 10 ms get an RMS of 1, so recordings and noise have similar levels.
pub(crate) fn wires(input: &[f32], from: u32, to: u32) -> Result<Vec<f32>, &'static str> {
    let mut out = trim(input, from, to, WIRES_MS)?;
    let loudest = out
        .chunks((to as usize / 100).max(1))
        .map(|c| c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32)
        .fold(0f32, f32::max)
        .sqrt();
    let fade = to as f32 * 0.005;
    let n = out.len();
    for (i, v) in out.iter_mut().enumerate() {
        *v *= ((n - 1 - i) as f32 / fade).min(1.) / loudest;
    }
    Ok(out)
}
/// Linear interpolation at an oversampled position, zero after the end.
pub(crate) fn at(x: &[f32], index: usize, factor: usize) -> f32 {
    let i = index / factor;
    let get = |i: usize| x.get(i).copied().unwrap_or(0.);
    let (a, b) = (get(i), get(i + 1));
    a + (b - a) * (index % factor) as f32 / factor as f32
}
