//! Short stereo room: four delay lines with a lossless mixing matrix.
//! Buffers are allocated once, in `new`.
use std::f32::consts::TAU;

/// Line lengths in ms. Even lines take the left input, odd lines the right.
const LINES: [f32; 4] = [11.3, 14.9, 19.7, 25.1];
const WET: f32 = 0.45;

#[derive(Default)]
struct Line {
    buffer: Vec<f32>,
    at: usize,
    low: f32,
    gain: f32,
}

pub(crate) struct Room {
    lines: [Line; 4],
    smooth: f32,
    rate: f32,
    used: bool,
}
impl Room {
    pub fn new(rate: f32) -> Self {
        Self {
            lines: LINES.map(|ms| Line {
                buffer: vec![0.; (ms * 0.001 * rate) as usize],
                ..Default::default()
            }),
            smooth: 1. - (-TAU * 6000f32.min(rate * 0.4) / rate).exp(),
            rate,
            used: false,
        }
    }
    /// Tail length to -60 dB in ms.
    pub fn tail(amount: f32) -> f32 {
        120. + 280. * amount
    }
    pub fn tune(&mut self, amount: f32) {
        for line in &mut self.lines {
            let ms = line.buffer.len() as f32 * 1000. / self.rate;
            line.gain = (-6.9078 * ms / Self::tail(amount)).exp();
        }
    }
    pub fn clear(&mut self) {
        if self.used {
            for line in &mut self.lines {
                line.buffer.fill(0.);
                line.low = 0.;
            }
            self.used = false;
        }
        for line in &mut self.lines {
            line.at = 0;
        }
    }
    /// Returns the wet signal only.
    pub fn next(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.used = true;
        let smooth = self.smooth;
        let y = self.lines.each_mut().map(|line| {
            line.low += smooth * (line.buffer[line.at] - line.low);
            line.low * line.gain
        });
        // Half of a 4x4 Hadamard matrix keeps the energy of the loop.
        let (a, b) = (y[0] + y[1], y[0] - y[1]);
        let (c, d) = (y[2] + y[3], y[2] - y[3]);
        let mixed = [a + c, b + d, a - c, b - d];
        for (i, line) in self.lines.iter_mut().enumerate() {
            let v = x[i % 2] + 0.5 * mixed[i];
            line.buffer[line.at] = if v.abs() < 1e-20 { 0. } else { v };
            line.at = (line.at + 1) % line.buffer.len();
        }
        [(y[0] - y[2]) * WET, (y[1] - y[3]) * WET]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tail_decays_in_the_stated_time() {
        for rate in [44100., 192000.] {
            for amount in [0., 1.] {
                let mut room = Room::new(rate);
                room.tune(amount);
                let block = (rate * 0.03) as usize;
                let mut energy = |n: usize, first: bool| {
                    (0..n)
                        .map(|i| {
                            let x = if first && i == 0 { 1. } else { 0. };
                            let y = room.next([x; 2]);
                            y[0] * y[0] + y[1] * y[1]
                        })
                        .sum::<f32>()
                };
                energy(block, true);
                let early = energy(block, false);
                // From 60 ms on, skip to the end of the stated tail.
                let skip = Room::tail(amount) * 0.001 * rate;
                energy(skip as usize - 2 * block, false);
                let late = energy(block, false);
                let drop = 10. * (late / early).log10();
                assert!(late > 0. && drop < -38., "{rate} {amount}: {drop} dB");
            }
        }
    }
}
