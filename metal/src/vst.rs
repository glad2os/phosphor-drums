//! Private C ABI for the JUCE wrapper. Each handle is single-threaded.
//! Only `pm_new` and `pm_free` allocate. Panics never leave a function.
use crate::{Articulation, LATENCY, Params, Voice};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    ptr, slice,
};

// Generated from the same Parameters.def that the C++ side includes.
include!(concat!(env!("OUT_DIR"), "/hit.rs"));

const SEED: u64 = 1;

/// Run `f` and return `fallback` after a panic.
fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}
/// `wav` is a file for the WAV model, or null and 0.
/// Returns null for an unsupported sample rate or an unusable WAV.
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_new(rate: u32, wav: *const u8, bytes: usize) -> *mut Voice {
    guard(None, || {
        let mut voice = Voice::new(rate, SEED).ok()?;
        if !wav.is_null() && bytes > 0 {
            let file = unsafe { slice::from_raw_parts(wav, bytes) };
            let (channels, from) = phosphor_core::read_stereo(file).ok()?;
            voice.load(&channels, from).ok()?;
        }
        Some(voice)
    })
    .map_or(ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_free(e: *mut Voice) {
    if !e.is_null() {
        guard((), || drop(unsafe { Box::from_raw(e) }))
    }
}
#[unsafe(no_mangle)]
extern "C" fn pm_reset(e: &mut Voice) {
    guard((), || e.reset())
}
#[unsafe(no_mangle)]
extern "C" fn pm_transfer(next: &mut Voice, old: &Voice) {
    guard((), || next.transfer(old))
}
/// `articulation`: 0 knob, 1 closed, 2 open, 3 pedal, 4 bell.
/// Returns the remaining length in samples. An error returns 0 and stops the voice.
#[unsafe(no_mangle)]
extern "C" fn pm_hit(e: &mut Voice, v: &Hit, velocity: f32, articulation: u32) -> usize {
    let n = guard(0, || {
        let how = match articulation {
            0 => Articulation::Knob,
            1 => Articulation::Closed,
            2 => Articulation::Open,
            3 => Articulation::Pedal,
            4 => Articulation::Bell,
            _ => return 0,
        };
        Params::from_hit(v).map_or(0, |p| e.hit(&p, velocity, how).unwrap_or(0))
    });
    if n == 0 {
        pm_reset(e);
    }
    n
}
/// Live controls once per block, and CC4 as 0..127. Bad values are ignored.
#[unsafe(no_mangle)]
extern "C" fn pm_control(e: &mut Voice, v: &Hit, cc4: f32) {
    guard((), || {
        if let Some(p) = Params::from_hit(v) {
            let _ = e.control(&p, cc4);
        }
    })
}
/// Both pointers must hold `n` samples and must not overlap.
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_render(e: &mut Voice, left: *mut f32, right: *mut f32, n: usize) {
    if n == 0 || left.is_null() || right.is_null() {
        return;
    }
    let (l, r) = unsafe {
        (
            slice::from_raw_parts_mut(left, n),
            slice::from_raw_parts_mut(right, n),
        )
    };
    if !guard(false, || {
        e.render(l, r);
        true
    }) {
        l.fill(0.);
        r.fill(0.);
    }
}
/// Delay of the output in samples. It does not depend on the controls now.
#[unsafe(no_mangle)]
extern "C" fn pm_latency(_: &Voice, _: &Hit) -> u32 {
    LATENCY as u32
}
#[unsafe(no_mangle)]
extern "C" fn pm_solo(e: &mut Voice, mask: u32) {
    guard((), || e.solo(mask))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        cell::Cell,
    };

    /// Counts the allocations of each thread, tests run in parallel.
    struct Counter;
    thread_local!(static CALLS: Cell<usize> = const { Cell::new(0) });
    fn count() {
        let _ = CALLS.try_with(|c| c.set(c.get() + 1));
    }
    unsafe impl GlobalAlloc for Counter {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            count();
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            count();
            unsafe { System.dealloc(p, l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            count();
            unsafe { System.realloc(p, l, n) }
        }
    }
    #[global_allocator]
    static COUNTER: Counter = Counter;

    fn engine(rate: u32) -> *mut Voice {
        unsafe { pm_new(rate, ptr::null(), 0) }
    }
    /// Half a second of mono noise as a WAV file.
    fn recording() -> Vec<u8> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut file = std::io::Cursor::new(Vec::new());
        let mut writer = hound::WavWriter::new(&mut file, spec).unwrap();
        let mut rng = crate::Rng::new(3);
        for _ in 0..22050 {
            writer.write_sample((rng.next() * 9000.) as i16).unwrap();
        }
        writer.finalize().unwrap();
        file.into_inner()
    }
    fn start(model: f32) -> Hit {
        let p = Params::default();
        let mut h = Hit {
            model,
            ..Default::default()
        };
        macro_rules! copy { ($($id:ident)*) => { $(h.$id = p.$id;)* } }
        copy!(size tune density clang noise color stick bell pedal decay damp bloom swell
            choke accent vary drive crush lowcut highcut room spread quality output
            ring ringhz ringsweep ringfall ringown);
        h
    }

    #[test]
    fn hit_control_and_render_do_not_allocate() {
        let file = recording();
        let e = unsafe { &mut *pm_new(48000, file.as_ptr(), file.len()) };
        let (mut l, mut r) = ([0.; 480], [0.; 480]);
        let before = CALLS.get();
        for i in 0..90 {
            let mut h = start((i % 4) as f32);
            h.quality = (i / 4 % 3) as f32;
            h.room = (i % 2) as f32;
            h.crush = (i % 4) as f32 / 3.;
            h.bloom = (i % 5) as f32 / 4.;
            h.pedal = 1.;
            assert!(pm_hit(e, &h, 1., i as u32 % 5) > 0);
            assert_eq!(pm_latency(e, &h), LATENCY as u32);
            for block in 0..3 {
                h.size = block as f32 / 2.;
                h.pedal = 1. - block as f32 / 2.;
                pm_control(e, &h, block as f32 * 60.);
                unsafe { pm_render(e, l.as_mut_ptr(), r.as_mut_ptr(), 480) };
            }
        }
        pm_solo(e, 1);
        pm_reset(e);
        assert_eq!(CALLS.get(), before);
        // The counter itself works.
        drop(std::hint::black_box(vec![1u8]));
        assert!(CALLS.get() > before);
        unsafe { pm_free(e) };
    }
    #[test]
    fn errors_stop_the_voice() {
        assert!(engine(1).is_null());
        let file = recording();
        for (n, rate) in [(9, 48000), (44, 48000), (file.len(), 1)] {
            assert!(unsafe { pm_new(rate, file.as_ptr(), n) }.is_null());
        }
        unsafe { pm_free(ptr::null_mut()) };
        let e = unsafe { &mut *engine(48000) };
        let (mut l, mut r) = ([0.; 200], [0.; 200]);
        for (model, how) in [(-1., 0), (0.5, 0), (3., 0), (4., 0), (f32::NAN, 0), (0., 5)] {
            assert!(pm_hit(e, &start(0.), 1., 2) > 0);
            unsafe { pm_render(e, l.as_mut_ptr(), r.as_mut_ptr(), 200) };
            assert_eq!(pm_hit(e, &start(model), 1., how), 0);
            unsafe { pm_render(e, l.as_mut_ptr(), r.as_mut_ptr(), 200) };
            assert!(l[0] != 0. && l[60..].iter().all(|&v| v == 0.));
        }
        // Bad live values leave the sound alone.
        let n = pm_hit(e, &start(0.), 1., 2);
        pm_control(e, &start(9.), 0.);
        pm_control(e, &start(0.), f32::NAN);
        let mut bad = start(0.);
        bad.decay = f32::INFINITY;
        pm_control(e, &bad, 0.);
        assert_eq!(e.remaining(), n);
        assert_eq!(pm_hit(e, &start(0.), f32::NAN, 0), 0);
        unsafe { pm_free(e) };
    }
    #[test]
    fn transfer_fades_the_old_engine() {
        let (a, b) = unsafe { (&mut *engine(48000), &mut *engine(48000)) };
        let (mut l, mut r) = ([0.; 200], [0.; 200]);
        assert!(pm_hit(a, &start(0.), 1., 2) > 0);
        unsafe { pm_render(a, l.as_mut_ptr(), r.as_mut_ptr(), 200) };
        let last = l[199];
        pm_transfer(b, a);
        unsafe { pm_render(b, l.as_mut_ptr(), r.as_mut_ptr(), 200) };
        assert!(last != 0. && (l[0] - last).abs() < 1e-6);
        assert!(l[60..].iter().chain(&r[60..]).all(|&v| v == 0.));
        unsafe {
            pm_free(a);
            pm_free(b);
        }
    }
}
