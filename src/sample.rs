//! Offline preparation only. No filter design or analysis on MIDI hits.

// Search 30..500 Hz after the click. Use the first strong local peak to
// avoid octave drops. Short or noisy recordings retain the spectral fallback.
pub(super) fn cycle(x: &[f32], rate: usize) -> Option<(usize, usize)> {
    let start = rate / 50;
    let tail = x.get(start..)?;
    let step = (rate / 8000).max(1);
    let max_lag = (rate / 30).min(tail.len() / 2) / step;
    let min_lag = rate / 500 / step;
    if max_lag <= min_lag + 1 {
        return None;
    }
    let n = (tail.len() / step - max_lag).min(rate / 25 / step);
    let y: Vec<f64> = tail
        .chunks_exact(step)
        .take(n + max_lag)
        .map(|v| v.iter().map(|&a| a as f64).sum::<f64>())
        .collect();
    let mean = y.iter().sum::<f64>() / y.len() as f64;
    let corr: Vec<_> = (0..=max_lag)
        .map(|lag| {
            let (mut aa, mut ab, mut bb) = (0., 0., 0.);
            for i in 0..n {
                let a = y[i] - mean;
                let b = y[i + lag] - mean;
                aa += a * a;
                ab += a * b;
                bb += b * b;
            }
            ab / (aa * bb).sqrt().max(1e-18)
        })
        .collect();
    let peak = corr[min_lag..].iter().copied().fold(0., f64::max);
    let i = (min_lag..max_lag).find(|&i| {
        corr[i] >= (peak * 0.96).max(0.75) && corr[i] > corr[i - 1] && corr[i] >= corr[i + 1]
    })?;
    let offset = 0.5 * (corr[i - 1] - corr[i + 1]) / (corr[i - 1] - 2. * corr[i] + corr[i + 1]);
    Some((start, ((i as f64 + offset) * step as f64).round() as usize))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    fn tone(hz: f64) -> Vec<f32> {
        (0..9600)
            .map(|i| (2. * PI * hz * i as f64 / 96000.).sin() as f32)
            .collect()
    }
    #[test]
    fn detects_bass() {
        for hz in [50., 73., 180.] {
            assert!(
                cycle(&tone(hz), 96000)
                    .unwrap()
                    .1
                    .abs_diff((96000. / hz).round() as usize)
                    <= 1
            );
        }
        assert_eq!(cycle(&[0.; 5000], 48000), None);
    }
}
