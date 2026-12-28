//! Recording of the WAV model and its playback. Only `Tape::new` allocates.
use phosphor_core::resample;

/// The longest part of a file that is used, in seconds.
const LONGEST: usize = 8;
/// The recording is stored at a multiple of the host rate from this rate on, so
/// that a short interpolation is clean.
const STORED: u32 = 176400;
/// Overlapping hits of a roll.
const HEADS: usize = 8;

/// One playing hit. The shares scale it against the envelopes of both bands.
#[derive(Clone, Copy, Default)]
struct Head {
    on: bool,
    at: f64,
    share: [f32; 2],
    aim: [f32; 2],
}
pub struct Tape {
    /// Middle and side, with silence around them for the interpolation.
    frames: Vec<[f32; 2]>,
    rate: f32,
    heads: [Head; HEADS],
    /// Stored frames per internal sample.
    pub step: f64,
}
impl Tape {
    /// Drop leading silence, convert the rate and make the loudest 10 ms have
    /// an RMS of 1.
    pub fn new(channels: &[Vec<f32>; 2], from: u32, host: u32) -> Result<Self, &'static str> {
        let [left, right] = channels;
        if !(8000..=384000).contains(&from) || left.len() != right.len() {
            return Err("invalid WAV rate or channels");
        }
        if channels.iter().flatten().any(|v| !v.is_finite()) {
            return Err("non-finite sample in the WAV");
        }
        let peak = channels.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
        if peak < 1e-12 {
            return Err("silent WAV");
        }
        let start = (0..left.len())
            .find(|&i| left[i].abs().max(right[i].abs()) >= 0.01 * peak)
            .unwrap();
        let scale = host * STORED.div_ceil(host);
        let channels = channels.each_ref().map(|x| {
            // Down first: nothing above the range of the host may stay.
            let low =
                (from > host).then(|| resample(&x[start..], from, host, LONGEST * host as usize));
            let (x, from) = low.as_ref().map_or((&x[start..], from), |x| (&x[..], host));
            resample(x, from, scale, LONGEST * scale as usize)
        });
        let n = channels[0].len();
        if n < 2 * (scale / host) as usize {
            return Err("WAV too short");
        }
        let mut frames = vec![[0.; 2]; n + 4];
        let fade = scale as f32 * 0.005;
        for (i, frame) in frames[1..=n].iter_mut().enumerate() {
            let end = ((n - 1 - i) as f32 / fade).min(1.);
            let [l, r] = [0, 1].map(|c| channels[c][i] / peak * end);
            *frame = [0.5 * (l + r), 0.5 * (l - r)];
        }
        let window = scale as usize / 100;
        let loudest = frames
            .chunks(window)
            .map(|c| c.iter().map(|[m, s]| m * m + s * s).sum::<f32>() / window as f32)
            .fold(0f32, f32::max)
            .sqrt();
        if loudest < 1e-9 {
            return Err("WAV too short");
        }
        for frame in &mut frames {
            *frame = frame.map(|v| v / loudest);
        }
        Ok(Self {
            frames,
            rate: scale as f32,
            heads: Default::default(),
            step: 0.,
        })
    }
    pub fn clear(&mut self) {
        self.heads = Default::default();
    }
    /// `pitch` is the speed, `rate` the internal rate.
    pub fn tune(&mut self, pitch: f32, rate: f32) {
        self.step = (pitch * self.rate / rate) as f64;
    }
    /// Play from the start over the hits that still sound. Both bands bring the
    /// share of the old hits and the share of the new one.
    pub fn strike(&mut self, bands: [[f32; 2]; 2]) {
        let loudness = |h: &Head| if h.on { h.aim[0] + h.aim[1] } else { -1. };
        for h in &mut self.heads {
            h.aim = [0, 1].map(|b| h.aim[b] * bands[b][0]);
        }
        // The quietest place except `new`. A free one comes before all others.
        let quietest = |heads: &[Head; HEADS], new: Option<usize>| {
            (0..HEADS)
                .filter(|&i| Some(i) != new)
                .min_by(|&a, &b| loudness(&heads[a]).total_cmp(&loudness(&heads[b])))
                .unwrap()
        };
        let share = bands.map(|b| b[1]);
        let next = quietest(&self.heads, None);
        self.heads[next] = Head {
            on: true,
            at: 1.,
            share,
            aim: share,
        };
        // Fade the quietest older one to have a free place for the next hit.
        if self.heads.iter().all(|h| h.on) {
            let old = quietest(&self.heads, Some(next));
            self.heads[old].aim = [0.; 2];
        }
    }
    /// Seconds until the last hit ends.
    pub fn left(&self, rate: f32) -> f32 {
        let ends = self.heads.iter().filter(|h| h.on).map(|h| h.at);
        let first = ends.fold(self.frames.len() as f64, f64::min);
        ((self.frames.len() as f64 - first) / self.step) as f32 / rate
    }
    /// Middle and side for the low band, then for the high one.
    #[inline]
    pub fn next(&mut self, glide: f32) -> [[f32; 2]; 2] {
        let mut out = [[0.; 2]; 2];
        for h in self.heads.iter_mut().filter(|h| h.on) {
            let i = h.at as usize;
            let Some(&[a, b, c, d]) = self.frames.get(i - 1..i + 3).and_then(|x| x.first_chunk())
            else {
                h.on = false;
                continue;
            };
            let t = (h.at - i as f64) as f32;
            for band in 0..2 {
                h.share[band] += glide * (h.aim[band] - h.share[band]);
            }
            for k in 0..2 {
                // Cubic Hermite interpolation.
                let (a, b, c, d) = (a[k], b[k], c[k], d[k]);
                let slope = 0.5 * (c - a);
                let bend = a - 2.5 * b + 2. * c - 0.5 * d;
                let twist = 0.5 * (d - a) + 1.5 * (b - c);
                let y = ((twist * t + bend) * t + slope) * t + b;
                out[0][k] += h.share[0] * y;
                out[1][k] += h.share[1] * y;
            }
            h.at += self.step;
            h.on = h.aim != [0.; 2] || h.share[0].max(h.share[1]) > 1e-4;
        }
        out
    }
}
