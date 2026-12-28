//! Stereo metal voice: hi-hats, rides and crashes.

/// Tone source of the metal layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    M808,
    Ring,
    Plate,
    Wav,
}
impl Model {
    /// Projects store the index: append new models, never reorder.
    pub const ALL: [Self; 4] = [Self::M808, Self::Ring, Self::Plate, Self::Wav];
}

/// Range and start value of one control.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub id: &'static str,
    pub min: f32,
    pub max: f32,
    pub start: f32,
}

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
