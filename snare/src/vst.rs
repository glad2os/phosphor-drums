//! Private C ABI for the JUCE wrapper. Each handle is single-threaded.
//! Only `ps_new` and `ps_free` allocate. Panics never leave a function.
use crate::{Params, Voice};
use std::{
    io::Cursor,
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
fn make(rate: u32, crack: &[u8], wires: &[u8]) -> Option<Voice> {
    let mut voice = Voice::new(rate, SEED).ok()?;
    if !crack.is_empty() {
        let (x, from) = phosphor_core::read_mono(Cursor::new(crack)).ok()?;
        voice.set_crack(&x, from).ok()?;
    }
    if !wires.is_empty() {
        let (x, from) = phosphor_core::read_mono(Cursor::new(wires)).ok()?;
        voice.set_wires(&x, from).ok()?;
    }
    Some(voice)
}
/// `crack` and `wires` are WAV files in memory, a length of 0 means none.
/// Returns null for an unsupported sample rate or a bad WAV.
#[unsafe(no_mangle)]
unsafe extern "C" fn ps_new(
    rate: u32,
    crack: *const u8,
    crack_len: usize,
    wires: *const u8,
    wires_len: usize,
) -> *mut Voice {
    // The host keeps both byte arrays alive for the duration of this call.
    let bytes = |p: *const u8, len| {
        if len == 0 || p.is_null() {
            &[][..]
        } else {
            unsafe { slice::from_raw_parts(p, len) }
        }
    };
    guard(None, || {
        make(rate, bytes(crack, crack_len), bytes(wires, wires_len))
    })
    .map_or(ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn ps_free(e: *mut Voice) {
    if !e.is_null() {
        guard((), || drop(unsafe { Box::from_raw(e) }))
    }
}
#[unsafe(no_mangle)]
extern "C" fn ps_reset(e: &mut Voice) {
    guard((), || e.reset())
}
#[unsafe(no_mangle)]
extern "C" fn ps_transfer(next: &mut Voice, old: &Voice) {
    guard((), || next.transfer(old))
}
/// Returns the remaining length in samples. An error returns 0 and stops the voice.
#[unsafe(no_mangle)]
extern "C" fn ps_hit(e: &mut Voice, v: &Hit, velocity: f32) -> usize {
    let n = guard(0, || {
        Params::from_hit(v).map_or(0, |p| e.hit(&p, velocity).unwrap_or(0))
    });
    if n == 0 {
        ps_reset(e);
    }
    n
}
/// Both pointers must hold `n` samples and must not overlap.
#[unsafe(no_mangle)]
unsafe extern "C" fn ps_render(e: &mut Voice, left: *mut f32, right: *mut f32, n: usize) {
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
#[unsafe(no_mangle)]
extern "C" fn ps_solo(e: &mut Voice, mask: u32) {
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
        unsafe { ps_new(rate, ptr::null(), 0, ptr::null(), 0) }
    }
    fn wav(samples: &[f32]) -> Vec<u8> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44100,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut bytes = Cursor::new(Vec::new());
        let mut w = hound::WavWriter::new(&mut bytes, spec).unwrap();
        samples.iter().for_each(|&v| w.write_sample(v).unwrap());
        w.finalize().unwrap();
        bytes.into_inner()
    }
    fn start(model: f32) -> Hit {
        let p = Params::default();
        let mut h = Hit {
            model,
            ..Default::default()
        };
        macro_rules! copy { ($($id:ident)*) => { $(h.$id = p.$id;)* } }
        copy!(tune drop fall ring damp tone strike crack wires rattle tight decay color
            width air spread drive bias grit room gate vary quality output);
        h
    }

    #[test]
    fn hit_and_render_do_not_allocate() {
        let x: Vec<f32> = (0..9000).map(|i| (i as f32 * 0.7).sin()).collect();
        let x = wav(&x);
        for n in [0, x.len()] {
            no_allocations(unsafe { &mut *ps_new(48000, x.as_ptr(), n, x.as_ptr(), n) });
        }
    }
    fn no_allocations(e: &mut Voice) {
        let (mut l, mut r) = ([0.; 480], [0.; 480]);
        let before = CALLS.get();
        for i in 0..48 {
            let mut h = start((i % 4) as f32);
            h.quality = (i % 3) as f32;
            h.room = (i % 2) as f32;
            h.gate = if i % 5 == 0 { 7. } else { 0. };
            assert!(ps_hit(e, &h, 1.) > 0);
            unsafe { ps_render(e, l.as_mut_ptr(), r.as_mut_ptr(), 480) };
        }
        ps_solo(e, 1);
        ps_reset(e);
        assert_eq!(CALLS.get(), before);
        // The counter itself works.
        drop(std::hint::black_box(vec![1u8]));
        assert!(CALLS.get() > before);
        unsafe { ps_free(e) };
    }
    #[test]
    fn errors_stop_the_voice() {
        assert!(engine(1).is_null());
        for bad in [
            b"RIFF".to_vec(),
            wav(&[]),
            wav(&[0.; 100]),
            wav(&[f32::NAN; 9]),
        ] {
            let (p, n) = (bad.as_ptr(), bad.len());
            assert!(unsafe { ps_new(48000, p, n, ptr::null(), 0) }.is_null());
            assert!(unsafe { ps_new(48000, ptr::null(), 0, p, n) }.is_null());
        }
        unsafe { ps_free(ptr::null_mut()) };
        let e = unsafe { &mut *engine(48000) };
        let (mut l, mut r) = ([0.; 100], [0.; 100]);
        for model in [-1., 0.5, 4., f32::NAN] {
            assert!(ps_hit(e, &start(0.), 1.) > 0);
            unsafe { ps_render(e, l.as_mut_ptr(), r.as_mut_ptr(), 100) };
            assert_eq!(ps_hit(e, &start(model), 1.), 0);
            unsafe { ps_render(e, l.as_mut_ptr(), r.as_mut_ptr(), 100) };
            assert!(l[0] != 0. && l[60..].iter().all(|&v| v == 0.));
        }
        assert_eq!(ps_hit(e, &start(0.), f32::NAN), 0);
        unsafe { ps_free(e) };
    }
    #[test]
    fn transfer_fades_the_old_engine() {
        let (a, b) = unsafe { (&mut *engine(48000), &mut *engine(96000)) };
        let (mut l, mut r) = ([0.; 200], [0.; 200]);
        ps_hit(a, &start(1.), 1.);
        unsafe { ps_render(a, l.as_mut_ptr(), r.as_mut_ptr(), 200) };
        let last = l[199];
        ps_transfer(b, a);
        unsafe { ps_render(b, l.as_mut_ptr(), r.as_mut_ptr(), 200) };
        assert_eq!(l[0], last);
        assert!(l.windows(2).all(|w| w[1].abs() <= w[0].abs()));
        assert_eq!(l[100], 0.);
        unsafe {
            ps_free(a);
            ps_free(b);
        }
    }
}
