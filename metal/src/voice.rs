//! The voice: layers, live controls and signal path.
use crate::{
    Articulation, LATENCY, Model, Params, Rng,
    bloom::{Bloom, STEP},
    crush::Crush,
    decimate::{Decimator, UP, Upsampler},
    filter::{Ramp, Svf, Tilt, svf, tilt},
    mix as scramble, osc,
    plate::{Dome, Form, Plate, Strike},
    ring::{Ring, modulate},
    tape::Tape,
};
use phosphor_core::{Room, clip, db};
use std::f32::consts::TAU;

/// Layer bits for `Voice::solo`.
pub const METAL: u32 = 1;
pub const NOISE: u32 = 2;
pub const STICK: u32 = 4;

/// Decay envelope. The pedal changes `coeff` and never the level.
#[derive(Clone, Copy, Default)]
struct Env {
    level: f32,
    /// The level with a short rise instead of a step.
    out: f32,
    coeff: f32,
}
impl Env {
    /// Add the energy of a hit to a ringing tail, less and less as it piles up.
    fn hit(&mut self, gain: f32) {
        let energy = self.level * self.level;
        self.level = (energy + gain * gain / (1. + 0.5 * energy)).sqrt();
    }
    /// A hit of a recording, which also dies away by itself: nothing piles up.
    /// Returns the shares of the old sound and of the new one.
    fn play(&mut self, gain: f32) -> [f32; 2] {
        let old = self.level;
        self.level = old.max(gain);
        [old, gain].map(|v| v / self.level.max(1e-9))
    }
    fn energy(&self) -> f32 {
        self.level * self.level
    }
    fn decay(&mut self, t60: f32, rate: f32) {
        self.coeff = (-6.9078 / (t60 * rate)).exp();
    }
    #[inline]
    fn next(&mut self, rise: f32) -> f32 {
        self.out += rise * (self.level - self.out);
        self.level *= self.coeff;
        self.out
    }
    /// Seconds until the level falls to -80 dB, `gain` dB before the output.
    fn left(&self, t60: f32, gain: f32) -> f32 {
        t60 * (80. + gain + 20. * self.level.max(1e-9).log10()).max(0.) / 60.
    }
}

/// Click of the stick: a noise burst with a short falling chirp.
#[derive(Default)]
struct Stick {
    gain: f32,
    noise: f32,
    rate: f32,
    at: f32,
    len: f32,
    phase: f32,
    sweep: f32,
    fall: f32,
}
impl Stick {
    const LOW: f32 = 3200.;
    fn hit(&mut self, gain: f32, velocity: f32, rate: f32) {
        self.gain = gain;
        // Equal noise density at every rate.
        self.noise = 0.5 * (rate / 48000.).sqrt();
        self.rate = rate;
        self.at = 0.;
        self.len = rate * (0.001 + 0.004 * velocity);
        self.phase = 0.;
        self.sweep = 9000. - Self::LOW;
        self.fall = (-1. / (rate * 0.0005)).exp();
    }
    #[inline]
    fn next(&mut self, noise: f32) -> f32 {
        if self.at >= self.len {
            return 0.;
        }
        let env = (1. - self.at / self.len).powi(3);
        self.at += 1.;
        let y = 0.7 * self.phase.sin() + self.noise * noise;
        self.phase = (self.phase + TAU * (Self::LOW + self.sweep) / self.rate) % TAU;
        self.sweep *= self.fall;
        y * env * self.gain
    }
}

/// Places in `Mix`: values that glide when they change under a ringing tail.
const LEFT: usize = 0;
const RIGHT: usize = LEFT + osc::COUNT;
const METAL_GAIN: usize = RIGHT + osc::COUNT;
const NOISE_GAIN: usize = METAL_GAIN + 1;
const STICK_GAIN: usize = NOISE_GAIN + 1;
/// Mono and side share of the noise and the plate.
const MIDDLE: usize = STICK_GAIN + 1;
const SIDE: usize = MIDDLE + 1;
/// Input gain, output gain and share of the saturation.
const GAIN: usize = SIDE + 1;
const MAKEUP: usize = GAIN + 1;
const WET: usize = MAKEUP + 1;
/// Shares of the effects behind it, 0 is an exact bypass.
const CRUSH: usize = WET + 1;
const HIGHCUT: usize = CRUSH + 1;
const ROOM: usize = HIGHCUT + 1;
const OUTPUT: usize = ROOM + 1;
/// Amount of ring modulation, its own carrier, and the share of the plate that
/// takes the oversampled way through it.
const RING: usize = OUTPUT + 1;
const OWN: usize = RING + 1;
const DETOUR: usize = OWN + 1;
type Mix = [f32; DETOUR + 1];

/// Places in the filter settings, shared by both channels.
const LOW_BAND: usize = 0;
const HIGH_BAND: usize = 1;
const HISS: usize = 2;
const TILT: usize = 3;
const CUT: usize = 4;
const TOP: usize = 6;
/// The low cut of the plate behind the ring modulation.
const HOT_CUT: usize = 8;
const FILTERS: usize = 10;
/// Two filters with these resonances make a fourth-order Butterworth.
const BUTTERWORTH: [f32; 2] = [0.5412, 1.3066];

/// Filters of one channel.
struct Side {
    bands: [Svf; 2],
    noise: Svf,
    tilt: Tilt,
    cut: [Svf; 2],
    top: [Svf; 2],
    up: Upsampler,
    down: Decimator,
    /// The way of the plate through the ring modulation.
    ring_up: Upsampler,
    ring_cut: [Svf; 2],
    ring_down: Decimator,
}
impl Side {
    fn new() -> Self {
        Self {
            bands: Default::default(),
            noise: Default::default(),
            tilt: Default::default(),
            cut: Default::default(),
            top: Default::default(),
            up: Upsampler::new(),
            down: Decimator::new(),
            ring_up: Upsampler::new(),
            ring_cut: Default::default(),
            ring_down: Decimator::new(),
        }
    }
    fn clear(&mut self) {
        self.bands = Default::default();
        self.noise = Default::default();
        self.tilt = Default::default();
        self.cut = Default::default();
        self.top = Default::default();
        self.up.clear();
        self.down.clear();
    }
}

/// Stereo delay that makes the latency of all signal paths equal.
struct Delay {
    buffer: [[f32; 2]; LATENCY],
    at: usize,
}
impl Delay {
    #[inline]
    fn next(&mut self, x: [f32; 2], samples: usize) -> [f32; 2] {
        let y = self.buffer[(self.at + LATENCY - samples) % LATENCY];
        self.buffer[self.at] = x;
        self.at = (self.at + 1) % LATENCY;
        y
    }
}
/// What the last hit fixed for the whole sound.
#[derive(Clone, Copy)]
struct Touch {
    how: Articulation,
    /// Random change of the pitch.
    cents: f32,
    /// Random gains of the oscillators.
    scatter: [f32; osc::COUNT],
    /// Loss of colour in a quiet hit.
    shade: f32,
    gain: f32,
}

/// Layer levels before the drive.
const METAL_LEVEL: f32 = 2.;
const CROSS_LEVEL: f32 = 0.8;
const PLATE_LEVEL: f32 = 0.4;
const WAV_LEVEL: f32 = 0.3;
const NOISE_LEVEL: f32 = 1.;
/// Border of the two bands of a recording, in Hz.
const WAV_SPLIT: f32 = 4500.;
const STICK_LEVEL: f32 = 1.3;
const BELL_LEVEL: f32 = 0.5;
/// Bloom: gain for a unit of low energy, and the limit of this gain.
const BLOOM_LEVEL: f32 = 14.;
const BLOOM_LIMIT: f32 = 2.5;
/// A voice stops this long after its last hit, in seconds.
const LONGEST: f32 = 12.;
/// Fade at the end of a voice, in seconds.
const END: f32 = 0.005;
/// Time constant of live controls, in seconds.
const SMOOTH: f32 = 0.005;
/// Memory for the speed of a closing pedal, in seconds.
const TRAIL: f32 = 0.06;
/// Openness at which the two plates touch.
const CONTACT: f32 = 0.08;

pub struct Voice {
    rate: f32,
    seed: u64,
    count: u64,
    solo: u32,
    /// Controls in use, the values that they glide to, and the same for CC4.
    now: Params,
    aim: Params,
    foot: f32,
    foot_aim: f32,
    moving: bool,
    touch: Touch,
    rng: Rng,
    random: Rng,
    bank: osc::Bank,
    plate: Box<Plate>,
    /// Source of the WAV model.
    tape: Option<Tape>,
    dome: Dome,
    bloom: Bloom,
    /// Amount of bloom, its current gain and the change per host sample.
    amount: f32,
    surge: f32,
    slope: f32,
    /// Host samples since `reset`: control updates do not depend on blocks.
    clock: usize,
    /// Host samples since the last hit.
    age: usize,
    delay: Delay,
    /// The saturation of the plate is running, it is bypassed without drive.
    hot: bool,
    /// The plate also runs through the ring modulation. The new way is silent
    /// for `warm` samples, until its filters are full.
    detour: bool,
    warm: usize,
    ring: Ring,
    /// Offset of each channel behind the saturation.
    offset: [f32; 2],
    stick_up: Upsampler,
    env: [Env; 2],
    times: [f32; 2],
    stick: Stick,
    sides: [Side; 2],
    shape: Ramp<FILTERS>,
    crush: Crush,
    room: Room,
    mix: Mix,
    goal: Mix,
    glide: f32,
    rise: f32,
    noise: f32,
    factor: usize,
    /// Openness and its slow copy.
    open: f32,
    trail: f32,
    left: usize,
    last: [f32; 2],
    /// Output cut off by `reset`, fading in 1 ms.
    tail: [f32; 2],
    fade: f32,
}
impl Voice {
    pub fn new(rate: u32, seed: u64) -> Result<Self, &'static str> {
        if !(32000..=384000).contains(&rate) {
            return Err("rate must be 32000..384000 Hz");
        }
        let mut voice = Self {
            rate: rate as f32,
            seed,
            count: 0,
            solo: 0,
            now: Params::default(),
            aim: Params::default(),
            foot: 0.,
            foot_aim: 0.,
            moving: false,
            touch: Touch {
                how: Articulation::Knob,
                cents: 0.,
                scatter: [1.; osc::COUNT],
                shade: 0.,
                gain: 0.,
            },
            rng: Rng::new(seed),
            random: Rng::new(seed),
            bank: Default::default(),
            plate: Box::new(Plate::new()),
            tape: None,
            dome: Default::default(),
            bloom: Default::default(),
            amount: 0.,
            surge: 0.,
            slope: 0.,
            clock: 0,
            age: 0,
            delay: Delay {
                buffer: [[0.; 2]; LATENCY],
                at: 0,
            },
            hot: false,
            detour: false,
            warm: 0,
            ring: Default::default(),
            offset: [0.; 2],
            stick_up: Upsampler::new(),
            env: Default::default(),
            times: [0.; 2],
            stick: Default::default(),
            sides: [Side::new(), Side::new()],
            shape: Ramp::new(),
            crush: Crush::new(),
            room: Room::new(rate as f32),
            mix: Default::default(),
            goal: Default::default(),
            glide: 0.,
            rise: 0.,
            noise: 0.,
            factor: 1,
            open: 0.,
            trail: 0.,
            left: 0,
            last: [0.; 2],
            tail: [0.; 2],
            fade: 0.,
        };
        voice.reset();
        Ok(voice)
    }
    /// Take a recording for the WAV model: left and right at the rate `from`.
    /// This allocates. On an error nothing changes.
    pub fn load(&mut self, channels: &[Vec<f32>; 2], from: u32) -> Result<(), &'static str> {
        self.tape = Some(Tape::new(channels, from, self.rate as u32)?);
        self.reset();
        Ok(())
    }
    /// Bits METAL, NOISE and STICK select the audible layers of the next hits,
    /// 0 plays all.
    pub fn solo(&mut self, mask: u32) {
        self.solo = mask;
    }
    /// Stop with a 1 ms fade, restart the sequence of phases and seeds and
    /// forget CC4.
    pub fn reset(&mut self) {
        self.tail = self.last;
        self.fade = 1.;
        self.count = 0;
        self.left = 0;
        (self.open, self.trail) = (0., 0.);
        (self.foot, self.foot_aim) = (0., 0.);
        self.moving = false;
        self.clock = 0;
        self.bank.reset(&mut Rng::new(!self.seed));
        self.ring = Default::default();
        self.clear();
    }
    /// Take over from an engine that is about to be freed: fade its last output.
    pub fn transfer(&mut self, old: &Self) {
        self.last = old.last;
        self.solo(old.solo);
        self.reset();
        (self.foot, self.foot_aim) = (old.foot_aim, old.foot_aim);
    }
    fn clear(&mut self) {
        self.env = Default::default();
        self.stick = Default::default();
        self.plate.clear();
        self.tape.iter_mut().for_each(Tape::clear);
        self.dome = Default::default();
        self.bloom.clear();
        (self.surge, self.slope) = (0., 0.);
        self.delay.buffer.fill([0.; 2]);
        self.hot = false;
        self.detour = false;
        self.offset = [0.; 2];
        self.sides.iter_mut().for_each(Side::clear);
        self.crush.clear();
        self.room.clear();
    }
    /// Start a hit over the current tail. Returns the remaining length in samples.
    /// On an error the current tail goes on.
    pub fn hit(
        &mut self,
        p: &Params,
        velocity: f32,
        how: Articulation,
    ) -> Result<usize, &'static str> {
        p.check()?;
        if !(0.0..=1.).contains(&velocity) {
            return Err("velocity must be 0..1");
        }
        if p.model == Model::Wav && self.tape.is_none() {
            return Err("the wav model needs a WAV file");
        }
        if self.left > 0 && self.now.model != p.model {
            // Another source: fade the old one in 1 ms.
            self.tail = self.last;
            self.fade = 1.;
            self.left = 0;
        }
        let fresh = self.left == 0;
        if fresh {
            // Silent residue of the last hit must not colour the next one.
            self.clear();
        }
        (self.now, self.aim) = (*p, *p);
        self.foot = self.foot_aim;
        self.moving = false;
        self.age = 0;

        let base = self.seed ^ scramble(self.count);
        self.count += 1;
        self.rng = Rng::new(base);
        self.random = Rng::new(base ^ 1);
        let mut vary = |range: f32| self.random.next() * range * p.vary;
        let cents = vary(15.);
        let level = db(vary(1.5));
        let balance = vary(1.5);
        let scatter = std::array::from_fn(|_| db(vary(3.)));
        let force = |power: f32| velocity.max(1e-3).powf(power * p.accent / 0.6);
        let gain = force(1.) * level;
        self.touch = if how == Articulation::Pedal && !fresh {
            // The foot damps the ringing sound and does not recolour it.
            Touch {
                how,
                gain,
                ..self.touch
            }
        } else {
            Touch {
                how,
                cents,
                scatter,
                shade: 0.5 * p.accent * (1. - velocity),
                gain,
            }
        };

        if how != Articulation::Pedal || fresh {
            self.ring.hit();
        }

        self.factor = 1 << p.quality as u32;
        let rate = self.inner_rate();
        self.glide = 1. - (-1000. / rate).exp();
        self.rise = 1. - (-1. / (0.00015 * rate)).exp();
        self.noise = (rate / 48000.).sqrt();
        let before = self.open;
        self.retune(if fresh { 0 } else { STEP });
        self.trail = self.open;
        if fresh {
            self.mix = self.goal;
        }

        if how == Articulation::Pedal {
            // A pedal that was open closes harder.
            self.chick(gain * (0.16 + 0.08 * before), fresh);
        } else {
            self.strike([gain * db(balance), gain * db(-balance)], fresh);
            if p.model == Model::Plate {
                let strike = Strike {
                    gain,
                    dark: self.touch.shade,
                    scatter: 6. * p.vary,
                    foot: false,
                };
                self.plate.strike(&strike, &mut self.random);
            }
            let bell = if how == Articulation::Bell {
                1.
            } else {
                p.bell
            };
            self.dome.strike(BELL_LEVEL * bell * gain);
            self.stick.hit(p.stick * force(1.5) * level, velocity, rate);
        }
        self.left = self.length();
        Ok(self.left)
    }
    /// Add energy to both bands.
    fn strike(&mut self, gains: [f32; 2], fresh: bool) {
        if let Some(tape) = self.tape.as_mut().filter(|_| self.now.model == Model::Wav) {
            tape.strike(std::array::from_fn(|i| self.env[i].play(gains[i])));
            if fresh {
                // A recording has its own attack.
                self.env.iter_mut().for_each(|e| e.out = e.level);
            }
            return;
        }
        for (env, gain) in self.env.iter_mut().zip(gains) {
            env.hit(gain);
        }
    }
    /// The two plates meet: a quiet knock on the high modes, without the stick.
    fn chick(&mut self, gain: f32, fresh: bool) {
        self.strike([gain * 0.3, gain], fresh);
        if self.now.model == Model::Plate {
            let strike = Strike {
                gain,
                dark: self.touch.shade,
                scatter: 6. * self.now.vary,
                foot: true,
            };
            self.plate.strike(&strike, &mut self.random);
        }
    }
    /// Live controls and CC4, 0..127, for the ringing sound. The model, the
    /// quality and the controls of the strike itself wait for the next hit.
    /// Call it once per block. On an error nothing changes.
    pub fn control(&mut self, p: &Params, cc4: f32) -> Result<(), &'static str> {
        p.check()?;
        if !(0.0..=127.).contains(&cc4) {
            return Err("CC4 must be 0..127");
        }
        self.foot_aim = cc4 / 127.;
        self.aim = Params {
            model: self.now.model,
            quality: self.now.quality,
            stick: self.now.stick,
            bell: self.now.bell,
            accent: self.now.accent,
            vary: self.now.vary,
            ..*p
        };
        self.moving = self.aim != self.now || self.foot_aim != self.foot;
        Ok(())
    }
    /// Rate of the layers before the drive. The modes are linear and run at
    /// the host rate, with all other layers.
    fn inner_rate(&self) -> f32 {
        if self.now.model == Model::Plate {
            self.rate
        } else {
            self.rate * self.factor as f32
        }
    }
    /// Apply the controls in `now` without touching the ringing sound. The
    /// filters arrive after `ramp` host samples.
    fn retune(&mut self, ramp: usize) {
        let p = self.now;
        let touch = self.touch;
        let rate = self.inner_rate();
        let (plate, cross) = (p.model == Model::Plate, p.model == Model::Cross);

        // Tone.
        let pitch = (p.tune / 12. - p.size + touch.cents / 1200.).exp2();
        for (i, step) in self.bank.step.iter_mut().enumerate() {
            *step = (osc::hz(i, p.clang, cross) * pitch / rate).min(0.45);
        }
        let wav = p.model == Model::Wav;
        if let Some(tape) = &mut self.tape {
            tape.tune((p.tune / 12. + touch.cents / 1200.).exp2(), rate);
        }
        let shift = (p.tune / 24. - p.size / 2.).exp2();
        let bands = [3440. * shift, 7100. * shift];
        let width = if cross { [0.8, 0.8] } else { [2.5, 2.] };
        let color = (p.color - touch.shade).max(-1.);
        let [cut_a, cut_b] = BUTTERWORTH.map(|q| svf(p.lowcut, q, rate));
        let hot = self.rate * self.factor as f32;
        let [hot_a, hot_b] = BUTTERWORTH.map(|q| svf(p.lowcut, q, hot));
        let [top_a, top_b] = BUTTERWORTH.map(|q| svf(p.highcut, q, self.rate));
        let split = svf(WAV_SPLIT, 0.5, rate);
        let shape = [
            if wav {
                split
            } else {
                svf(bands[0], width[0], rate)
            },
            if wav {
                split
            } else {
                svf(bands[1], width[1], rate)
            },
            svf(7500. * (0.7 * color).exp2(), 0.6, rate),
            tilt(color, rate),
            cut_a,
            cut_b,
            top_a,
            top_b,
            hot_a,
            hot_b,
        ];
        self.shape.aim(shape, ramp);
        self.ring
            .tune(p.ringhz, p.ringsweep, p.ringfall, self.rate, self.factor);

        // Pedal.
        let open = match touch.how {
            Articulation::Knob | Articulation::Bell => p.pedal,
            Articulation::Open => 1.,
            _ => 0.,
        };
        let open = open * (1. - self.foot);
        self.open = open;
        let closed = 0.12 - 0.105 * p.choke;
        let full = |hz: f32, damp: f32| {
            p.decay * 0.001 * p.size.exp2() * (1. + hz / 4000.).powf(-damp * p.damp)
        };
        let pedal = |full: f32| {
            let closed = closed.min(full);
            closed * (full / closed).powf(open)
        };
        // The top of a plate dies much faster than its bottom.
        let damping = if plate { 4. } else { 1.5 };
        self.times = bands.map(|hz| pedal(full(hz, damping)));
        for (env, t60) in self.env.iter_mut().zip(self.times) {
            env.decay(t60, rate);
        }
        // Closing also takes the energy that waits in the bloom, twice as fast
        // as the level.
        let low = full(1200., 1.5);
        self.bloom.tune(
            p.swell * 0.001,
            0.5 / (1. / pedal(low) - 1. / low + 1e-6),
            self.rate,
        );
        self.amount = BLOOM_LEVEL * p.bloom * p.bloom;
        if plate {
            let form = Form {
                size: p.size,
                density: p.density,
                clang: p.clang,
                pitch: (p.tune / 12. + touch.cents / 1200.).exp2(),
                closed,
            };
            // The low modes lose the energy that they give to the bloom.
            let given = p.bloom * p.bloom / (0.5 + 0.008 * p.swell);
            self.plate.tune(&form, rate, |hz| {
                let full = full(hz, damping);
                let full = full / (1. + full * given / (1. + (hz / 1200.).powi(4)));
                [pedal(full), full]
            });
        }
        self.dome.tune(
            (p.tune / 12. + touch.cents / 1200. + 0.5 * (0.6 - p.size)).exp2(),
            rate,
            |hz| pedal(1.5 * full(hz, 1.)),
        );

        // Levels.
        let audible = |layer: u32| (self.solo == 0 || self.solo & layer != 0) as u32 as f32;
        let count = if cross {
            1. + 2. * p.density
        } else {
            2. + 4. * p.density
        };
        let weights: [f32; osc::COUNT] =
            std::array::from_fn(|i| (count - i as f32).clamp(0., 1.) * touch.scatter[i]);
        let norm = weights.iter().map(|w| w * w).sum::<f32>().sqrt().recip();
        for (i, w) in weights.iter().enumerate() {
            let [l, r] = osc::pan(i, p.spread);
            self.goal[LEFT + i] = w * norm * l;
            self.goal[RIGHT + i] = w * norm * r;
        }
        let metal = match p.model {
            Model::Plate => PLATE_LEVEL,
            Model::Cross => CROSS_LEVEL,
            Model::Wav => WAV_LEVEL,
            Model::M808 => METAL_LEVEL,
        };
        self.goal[METAL_GAIN] = metal * audible(METAL);
        self.goal[NOISE_GAIN] = NOISE_LEVEL * p.noise * audible(NOISE);
        self.goal[STICK_GAIN] = STICK_LEVEL * audible(STICK);
        self.goal[MIDDLE] = (1. + p.spread * p.spread).sqrt().recip();
        self.goal[SIDE] = p.spread * self.goal[MIDDLE];
        self.goal[GAIN] = db(p.drive);
        self.goal[MAKEUP] = db(-0.6 * p.drive);
        self.goal[WET] = (p.drive / 2.).min(1.);
        self.goal[CRUSH] = (10. * p.crush).min(1.);
        self.goal[HIGHCUT] = if p.highcut < 20000. { 1. } else { 0. };
        self.goal[ROOM] = p.room;
        self.goal[OUTPUT] = db(p.output);
        self.goal[RING] = p.ring;
        self.goal[OWN] = p.ringown;
        self.goal[DETOUR] = if p.ring > 0. { 1. } else { 0. };
        self.crush.tune(p.crush, self.rate);
        self.room.tune(p.room);
    }
    /// Host samples until the voice is silent. Every decay is exponential:
    /// find when the slowest one is 80 dB down.
    fn length(&self) -> usize {
        let p = &self.now;
        let rate = self.inner_rate();
        let gain = 0.4 * p.drive + 12.;
        let mut seconds = self
            .env
            .iter()
            .zip(self.times)
            .map(|(env, t60)| env.left(t60, gain))
            .fold(0.006, f32::max);
        if let Some(tape) = self
            .tape
            .as_ref()
            .filter(|_| p.model == Model::Wav && p.noise == 0.)
        {
            // Nothing sounds behind the end of the recording.
            seconds = seconds.min(tape.left(rate).max(0.006));
        }
        seconds = seconds.max(self.dome.left(80. + gain) / rate);
        if p.model == Model::Plate {
            let bloom = if p.bloom > 0. { BLOOM_LIMIT } else { 0. };
            seconds = seconds.max(self.plate.left(80. + gain, bloom) / rate);
        }
        if p.room > 0. {
            // The room starts from the loudest moment and smears it a little.
            seconds = seconds.max(0.001 * Room::tail(p.room) * 80. / 60.) + 0.1;
        }
        let limit = (LONGEST * self.rate) as usize;
        let left =
            ((seconds.min(LONGEST) * self.rate) as usize).min(limit.saturating_sub(self.age));
        left + LATENCY
    }
    pub fn remaining(&self) -> usize {
        self.left
    }
    /// Overwrite a stereo block. Samples after the end of the voice are zero.
    /// The output is `LATENCY` samples late.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right) {
            let mut y = [0.; 2];
            if self.left > 0 {
                y = self.next();
                let end = self.left as f32 / (END * self.rate);
                if end < 1. {
                    y = y.map(|v| v * end);
                }
                self.left -= 1;
                self.age += 1;
            } else {
                self.bank.skip(self.factor);
                self.ring.skip();
            }
            self.clock = self.clock.wrapping_add(1);
            if self.fade > 0. {
                for (y, tail) in y.iter_mut().zip(self.tail) {
                    *y += tail * self.fade;
                }
                self.fade -= 1000. / self.rate;
            }
            self.last = y;
            [*l, *r] = y;
        }
    }
    /// Control updates, once every `STEP` host samples.
    fn tick(&mut self) {
        let step = STEP as f32 / self.rate;
        if self.moving {
            let part = 1. - (-step / SMOOTH).exp();
            self.moving = self.now.approach(&self.aim, part);
            self.foot += part * (self.foot_aim - self.foot);
            if (self.foot_aim - self.foot).abs() < 1e-3 {
                self.foot = self.foot_aim;
            } else {
                self.moving = true;
            }
            let before = self.open;
            self.retune(STEP);
            // The trail is far behind when the pedal closes fast.
            let speed = self.trail - self.open;
            if before >= CONTACT && self.open < CONTACT && speed > 0.1 {
                self.chick(0.24 * speed * self.touch.gain, false);
            }
            self.left = self.length();
        }
        self.trail += (1. - (-step / TRAIL).exp()) * (self.open - self.trail);
        // Reach an exact bypass.
        for i in [WET, CRUSH, HIGHCUT, ROOM, RING, OWN, DETOUR] {
            if self.goal[i] == 0. && self.mix[i] < 1e-4 {
                self.mix[i] = 0.;
            }
        }
        let low = if self.now.model == Model::Plate {
            self.plate.energy().0
        } else {
            self.env[0].energy()
        };
        let gain = self.amount * self.bloom.next(low);
        let gain = gain / (1. + gain / BLOOM_LIMIT);
        self.slope = (gain - self.surge) / STEP as f32;
    }
    fn next(&mut self) -> [f32; 2] {
        if self.clock.is_multiple_of(STEP) {
            self.tick();
        }
        self.surge += self.slope;
        self.shape.advance();
        let plate = self.now.model == Model::Plate;
        let y = if plate {
            self.struck()
        } else {
            self.electric()
        };
        let m = &self.mix;
        let mut y = y;
        if m[RING] > 0. {
            // Metal that modulates itself is lopsided, and the saturation turns
            // this into an offset behind the low cut.
            let part = TAU * 20. / self.rate;
            for (y, offset) in y.iter_mut().zip(&mut self.offset) {
                *offset += part * (*y - *offset);
                *y -= m[RING] * m[OWN] * *offset;
            }
        }
        let mut y = self.crush.next(y, m[CRUSH]);
        if m[HIGHCUT] > 0. {
            for (y, side) in y.iter_mut().zip(&mut self.sides) {
                let low = side.top[0].low(*y, &self.shape.now[TOP]);
                let low = side.top[1].low(low, &self.shape.now[TOP + 1]);
                *y += m[HIGHCUT] * (low - *y);
            }
        }
        if m[ROOM] > 0. {
            let wet = self.room.next(y);
            for (y, wet) in y.iter_mut().zip(wet) {
                *y += m[ROOM] * wet;
            }
        } else {
            // Frozen echoes would come back with the room. Free once cleared.
            self.room.clear();
        }
        // Round off peaks close to full scale.
        let y = y.map(|y| y * m[OUTPUT]).map(|y| {
            if y.abs() > 0.9 {
                y.signum() * (0.9 + 0.09 * clip((y.abs() - 0.9) / 0.09))
            } else {
                y
            }
        });
        // The plate has already passed through the delay.
        if plate { y } else { self.delay.next(y, UP) }
    }
    fn glide(&mut self) {
        for (v, goal) in self.mix.iter_mut().zip(self.goal) {
            *v += self.glide * (goal - *v);
        }
    }
    /// Oscillators at the internal rate, `UP` samples ahead of the plate.
    fn electric(&mut self) -> [f32; 2] {
        self.ring.advance();
        let cross = self.now.model == Model::Cross;
        let wav = self.now.model == Model::Wav;
        let mut inner = [[0.; 2]; 4];
        for frame in &mut inner[..self.factor] {
            self.glide();
            let tape = self.tape.as_mut().filter(|_| wav);
            let tape = tape.map(|t| t.next(self.glide));
            let tones = if wav {
                // Keeps their phases running for the next hit of another model.
                self.bank.skip(1);
                [0.; osc::COUNT]
            } else if cross {
                self.bank.next_cross()
            } else {
                self.bank.next()
            };
            let env = self.env.each_mut().map(|e| e.next(self.rise));
            let env = [env[0], env[1] * (1. + self.surge)];
            let bell = self.dome.next();
            let mut metal = [0.; 2];
            for (channel, side) in self.sides.iter_mut().enumerate() {
                if let Some(bands) = tape {
                    // Both bands add up to the recording.
                    let sign = [1., -1.][channel];
                    let (m, shape) = (&self.mix, &self.shape.now);
                    let [low, high] =
                        bands.map(|[middle, side]| m[MIDDLE] * middle + sign * m[SIDE] * side);
                    let low = side.bands[0].low(low, &shape[LOW_BAND]);
                    let high = high - side.bands[1].low(high, &shape[HIGH_BAND]);
                    metal[channel] = low * env[0] + high * env[1] + bell;
                    continue;
                }
                let gains = &self.mix[[LEFT, RIGHT][channel]..];
                let tone: f32 = tones.iter().zip(gains).map(|(t, g)| t * g).sum();
                let low = side.bands[0].band(tone, &self.shape.now[LOW_BAND]) * env[0];
                let high = side.bands[1].band(tone, &self.shape.now[HIGH_BAND]) * env[1];
                metal[channel] = 0.7 * low + high + bell;
            }
            let (x, stick) = self.layers(metal, env[1]);
            let m = &self.mix;
            let sine = self.ring.next();
            let x = x.map(|x| modulate(x, sine, m[OWN], m[RING]));
            let x = self.low_cut(x, stick);
            *frame = x.map(|x| self.saturate(x));
        }
        std::array::from_fn(|c| self.sides[c].down.next(&inner.map(|v| v[c]), self.factor))
    }
    /// Modes at the host rate. Only the ring modulation and the saturation run at
    /// the internal rate.
    fn struck(&mut self) -> [f32; 2] {
        if self.goal[DETOUR] > 0. && !self.detour {
            self.detour = true;
            self.warm = if self.mix[DETOUR] == 0. {
                2 * LATENCY
            } else {
                0
            };
            self.stick_up.clear();
            for side in &mut self.sides {
                side.ring_up.clear();
                side.ring_cut = Default::default();
                side.ring_down.clear();
            }
        }
        self.glide();
        if self.warm > 0 {
            self.warm -= 1;
            self.mix[DETOUR] = 0.;
        }
        // Unit power of the noise that carries the bloom.
        let noise = 3f32.sqrt() * self.surge * self.rng.next();
        let [middle, side] = self.plate.next(noise);
        let side = side * self.mix[SIDE];
        let middle = middle * self.mix[MIDDLE] + self.dome.next();
        self.env[0].next(self.rise);
        let hiss = self.env[1].next(self.rise);
        let (x, stick) = self.layers([middle + side, middle - side], hiss);
        let direct = self.low_cut(x, stick);
        let direct = self.driven(direct);
        if !self.detour {
            self.ring.skip();
            return direct;
        }
        let ringing = self.modulated(x, stick);
        let share = self.mix[DETOUR];
        self.detour = share > 0. || self.warm > 0 || self.goal[DETOUR] > 0.;
        std::array::from_fn(|c| direct[c] + share * (ringing[c] - direct[c]))
    }
    /// The plate with ring modulation. The stick goes around it. The delay is
    /// `LATENCY`, as in `driven`.
    fn modulated(&mut self, x: [f32; 2], stick: f32) -> [f32; 2] {
        self.ring.advance();
        let stick = self.stick_up.next(stick, self.factor);
        let up: [_; 2] = std::array::from_fn(|c| self.sides[c].ring_up.next(x[c], self.factor));
        let mut inner = [[0.; 4]; 2];
        for i in 0..self.factor {
            let sine = self.ring.next();
            for (c, side) in self.sides.iter_mut().enumerate() {
                let x = modulate(up[c][i], sine, self.mix[OWN], self.mix[RING]);
                let x = side.ring_cut[0].high(x + stick[i], &self.shape.now[HOT_CUT]);
                inner[c][i] = side.ring_cut[1].high(x, &self.shape.now[HOT_CUT + 1]);
            }
            for x in &mut inner {
                x[i] = self.saturate(x[i]);
            }
        }
        std::array::from_fn(|c| self.sides[c].ring_down.next(&inner[c], self.factor))
    }
    #[inline]
    fn saturate(&self, x: f32) -> f32 {
        let m = &self.mix;
        x + m[WET] * (clip(x * m[GAIN]) * m[MAKEUP] - x)
    }
    /// Saturation of the plate, bypassed without drive.
    fn driven(&mut self, x: [f32; 2]) -> [f32; 2] {
        let dry = self.delay.next(x, LATENCY);
        let wet = self.mix[WET];
        if wet == 0. {
            self.hot = false;
            return dry;
        }
        if !self.hot {
            self.hot = true;
            for side in &mut self.sides {
                side.up.clear();
                side.down.clear();
            }
        }
        let (gain, makeup) = (self.mix[GAIN], self.mix[MAKEUP]);
        std::array::from_fn(|c| {
            let side = &mut self.sides[c];
            let hot = side
                .up
                .next(x[c], self.factor)
                .map(|x| clip(x * gain) * makeup);
            let hot = side.down.next(&hot, self.factor);
            dry[c] + wet * (hot - dry[c])
        })
    }
    /// Metal with noise, and the stick that goes around the ring modulation.
    #[inline]
    fn layers(&mut self, metal: [f32; 2], env: f32) -> ([f32; 2], f32) {
        let m = &self.mix;
        let noise = [self.rng.next(), self.rng.next()].map(|v| v * self.noise);
        let stick = self.stick.next(self.rng.next()) * m[STICK_GAIN];
        let shape = &self.shape.now;
        let x = std::array::from_fn(|channel| {
            let side = &mut self.sides[channel];
            let sign = [1., -1.][channel];
            let hiss = m[MIDDLE] * noise[0] + sign * m[SIDE] * noise[1];
            let hiss = side.noise.band(hiss, &shape[HISS]) * env;
            let x = m[METAL_GAIN] * metal[channel] + m[NOISE_GAIN] * hiss;
            side.tilt.next(x, &shape[TILT])
        });
        (x, stick)
    }
    #[inline]
    fn low_cut(&mut self, x: [f32; 2], stick: f32) -> [f32; 2] {
        let shape = &self.shape.now;
        std::array::from_fn(|channel| {
            let cut = &mut self.sides[channel].cut;
            let x = cut[0].high(x[channel] + stick, &shape[CUT]);
            cut[1].high(x, &shape[CUT + 1])
        })
    }
}
