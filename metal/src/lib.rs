//! Stereo metal voice: hi-hats, rides and crashes.
//! `Voice` never allocates after construction.
mod bloom;
mod crush;
mod decimate;
mod filter;
mod osc;
mod plate;
mod ring;
mod tape;
mod voice;
#[cfg(feature = "vst")]
mod vst;
pub use voice::{METAL, NOISE, STICK, Voice};

/// Delay of the output in host samples, equal for every model and quality.
pub const LATENCY: usize = decimate::UP + decimate::DOWN;

/// Tone source of the metal layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    M808,
    Cross,
    Plate,
    Wav,
}
impl Model {
    /// Projects store the index: append new models, never reorder.
    pub const ALL: [Self; 4] = [Self::M808, Self::Cross, Self::Plate, Self::Wav];
}

/// Range and start value of one control.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub id: &'static str,
    pub min: f32,
    pub max: f32,
    pub start: f32,
}

/// Controls that glide in octaves.
const GEOMETRIC: [&str; 6] = ["decay", "swell", "lowcut", "highcut", "ringhz", "ringfall"];

macro_rules! params {
    ($($id:ident $min:literal $max:literal $start:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Params {
            pub model: Model,
            $(pub $id: f32,)*
        }
        impl Default for Params {
            fn default() -> Self {
                Self { model: Model::M808, $($id: $start,)* }
            }
        }
        pub const SPECS: &[Spec] = &[
            $(Spec { id: stringify!($id), min: $min, max: $max, start: $start },)*
        ];
        impl Params {
            pub fn get(&self, id: &str) -> Option<f32> {
                match id {
                    $(stringify!($id) => Some(self.$id),)*
                    _ => None,
                }
            }
            /// Returns false for an unknown id. `check` tests the range.
            pub fn set(&mut self, id: &str, value: f32) -> bool {
                match id {
                    $(stringify!($id) => self.$id = value,)*
                    _ => return false,
                }
                true
            }
            #[cfg(feature = "vst")]
            pub(crate) fn from_hit(h: &vst::Hit) -> Option<Self> {
                let model = Model::ALL.iter().position(|&m| m as u32 as f32 == h.model)?;
                Some(Self { model: Model::ALL[model], $($id: h.$id,)* })
            }
            /// Move all controls a part of the way, times and frequencies in
            /// octaves. Returns false on arrival.
            fn approach(&mut self, to: &Self, part: f32) -> bool {
                $({
                    let (now, to) = (&mut self.$id, to.$id);
                    let next = if GEOMETRIC.contains(&stringify!($id)) {
                        *now * (to / *now).powf(part)
                    } else {
                        *now + (to - *now) * part
                    };
                    let near = (to - next).abs() < 5e-4 * ($max - $min);
                    let near = near && (to - next).abs() < 2e-3 * to.abs().max(0.1);
                    *now = if near { to } else { next.clamp($min, $max) };
                })*
                self != to
            }
            pub fn check(&self) -> Result<(), &'static str> {
                $(if !($min..=$max).contains(&self.$id) {
                    return Err(concat!(stringify!($id), " must be ", $min, "..", $max));
                })*
                if self.quality.fract() != 0. {
                    return Err("quality must be 0, 1 or 2");
                }
                Ok(())
            }
        }
    };
}
// Generated from plugin/Parameters.def.
include!(concat!(env!("OUT_DIR"), "/params.rs"));

/// Starting points for the three kinds of cymbal. Every other control stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kit {
    Hat,
    Ride,
    Crash,
}
// Generated from plugin/Kits.def.
include!(concat!(env!("OUT_DIR"), "/kits.rs"));
impl Params {
    pub fn apply(&mut self, kit: Kit) {
        for (id, values) in KITS {
            let value = values[kit as usize];
            if *id == "model" {
                self.model = Model::ALL[value as usize];
            } else {
                assert!(self.set(id, value), "unknown control {id}");
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Rng(u32);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self((mix(seed) >> 32) as u32 | 1)
    }
    /// Uniform white noise, -1..1.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as i32 as f32 / 2147483648.
    }
}
/// SplitMix64: neighbouring seeds give unrelated values.
fn mix(seed: u64) -> u64 {
    let z = seed.wrapping_add(0x9e3779b97f4a7c15);
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

/// What a hit does with the pedal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Articulation {
    /// Openness comes from the `pedal` control.
    Knob,
    Closed,
    Open,
    /// Close with the foot: a quiet chick without the stick.
    Pedal,
    /// Hit on the bell of a cymbal.
    Bell,
}
