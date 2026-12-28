use metal::{Articulation, Kit, LATENCY, METAL, Model, NOISE, Params, SPECS, STICK, Voice};
use std::{f32::consts::TAU, process::Command};

const MODELS: [Model; 4] = [Model::M808, Model::Cross, Model::Plate, Model::Wav];
use Articulation::{Bell, Closed, Knob, Open, Pedal};

/// Render hits at the given sample positions until the voice ends.
fn play(v: &mut Voice, p: &Params, hits: &[(usize, f32, Articulation)]) -> [Vec<f32>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    for (i, &(at, velocity, how)) in hits.iter().enumerate() {
        assert_eq!(out[0].len(), at);
        let left = v.hit(p, velocity, how).unwrap();
        let end = hits.get(i + 1).map_or(at + left, |h| h.0);
        let [l, r] = &mut out;
        l.resize(end, 0.);
        r.resize(end, 0.);
        v.render(&mut l[at..], &mut r[at..]);
    }
    assert_eq!(v.remaining(), 0);
    out
}
/// An engine that can play every model. The recording is stereo noise at
/// 44.1 kHz behind a silent start, 0.6 s long.
fn voice(rate: u32, seed: u64, model: Model) -> Voice {
    let mut v = Voice::new(rate, seed).unwrap();
    if model == Model::Wav {
        let mut state = 1u32;
        let mut noise = |i: usize| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let decay = (i.max(500) as f32 / -9000.).exp();
            if i < 500 {
                0.
            } else {
                decay * state as i32 as f32 / 2147483648.
            }
        };
        let wav = [0, 1].map(|_| (0..27000).map(&mut noise).collect());
        v.load(&wav, 44100).unwrap();
    }
    v
}
fn one(p: &Params, velocity: f32, how: Articulation, rate: u32, solo: u32) -> [Vec<f32>; 2] {
    let mut v = voice(rate, 1, p.model);
    v.solo(solo);
    play(&mut v, p, &[(0, velocity, how)])
}
fn with(changes: &[(&str, f32)]) -> Params {
    change(Params::default(), changes)
}
fn crash(changes: &[(&str, f32)]) -> Params {
    let mut p = Params::default();
    p.apply(Kit::Crash);
    change(p, changes)
}
/// Spectral centroid in Hz of 2048 samples from `ms` on, Hann window.
fn centroid(x: &[f32], ms: f32) -> f32 {
    let n = 2048;
    let x = &x[(ms * 48.) as usize..][..n];
    let (mut top, mut sum) = (0., 0.);
    for k in 1..n / 2 {
        let (mut re, mut im) = (0., 0.);
        for (i, v) in x.iter().enumerate() {
            let window = 0.5 - 0.5 * (TAU * i as f32 / n as f32).cos();
            let (s, c) = (TAU * ((k * i) % n) as f32 / n as f32).sin_cos();
            re += v * window * c;
            im += v * window * s;
        }
        let power = re * re + im * im;
        top += power * k as f32;
        sum += power;
    }
    top / sum * 48000. / n as f32
}
fn change(mut p: Params, changes: &[(&str, f32)]) -> Params {
    for &(id, v) in changes {
        assert!(p.set(id, v), "{id}");
    }
    p
}
fn rms_db(x: &[f32]) -> f32 {
    10. * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32 + 1e-20).log10()
}
fn energy(x: &[Vec<f32>; 2]) -> f32 {
    x.iter().flatten().map(|v| v * v).sum()
}
fn peak(x: &[Vec<f32>; 2]) -> f32 {
    x.iter().flatten().fold(0., |m, v| m.max(v.abs()))
}
fn steepest(x: &[f32]) -> f32 {
    x.windows(2).fold(0., |m, w| m.max((w[1] - w[0]).abs()))
}

#[test]
fn controls_start_inside_their_ranges() {
    assert_eq!(SPECS.len(), 29);
    let mut p = Params::default();
    p.check().unwrap();
    for s in SPECS {
        assert_eq!(p.get(s.id), Some(s.start));
        for bad in [s.min - 1., s.max + 1., f32::NAN] {
            assert!(p.set(s.id, bad));
            assert!(p.check().is_err(), "{} {bad}", s.id);
        }
        p.set(s.id, s.start);
    }
}

#[test]
fn invalid_values_return_errors() {
    assert!(Voice::new(1000, 1).is_err());
    let mut v = Voice::new(48000, 1).unwrap();
    let p = Params::default();
    for velocity in [-0.1, 1.1, f32::NAN] {
        assert!(v.hit(&p, velocity, Knob).is_err());
    }
    assert!(v.hit(&with(&[("quality", 0.5)]), 1., Knob).is_err());
    assert!(v.hit(&with(&[("decay", f32::INFINITY)]), 1., Knob).is_err());
    // The WAV model needs a recording.
    let wav = Params {
        model: Model::Wav,
        ..p
    };
    assert!(v.hit(&wav, 1., Knob).is_err());
    for cc4 in [-1., 128., f32::NAN] {
        assert!(v.control(&p, cc4).is_err());
    }
    assert!(v.control(&with(&[("decay", 1.)]), 0.).is_err());
    assert_eq!(v.remaining(), 0);
    // An error does not disturb a ringing tail.
    let left = v.hit(&p, 1., Open).unwrap();
    assert!(v.hit(&p, 2., Knob).is_err());
    assert_eq!(v.remaining(), left);
}

#[test]
fn block_size_does_not_change_audio() {
    let cases = MODELS.map(|m| [0., 1., 2.].map(|q| (m, q)));
    for (model, quality) in cases.into_iter().flatten() {
        let mut p = with(&[
            ("quality", quality),
            ("decay", 900.),
            ("bloom", 0.8),
            ("bell", 0.3),
            ("lowcut", 400.),
            ("room", 0.3),
            ("crush", 0.3),
            ("highcut", 9000.),
            ("ring", 0.6),
            ("ringsweep", 12.),
            ("ringown", 0.4),
        ]);
        p.model = model;
        let run = |chunk: usize| {
            let mut v = voice(48000, 5, model);
            let mut out = [Vec::new(), Vec::new()];
            // The last block ends in silence, before a new hit.
            for (velocity, how, n) in [
                (1., Open, 4099),
                (0.4, Knob, 1500),
                (1., Open, 3001),
                (0.7, Pedal, 24576),
                (0.7, Closed, 6000),
            ] {
                v.hit(&p, velocity, how).unwrap();
                let (mut l, mut r) = (vec![1.; n], vec![1.; n]);
                for (l, r) in l.chunks_mut(chunk).zip(r.chunks_mut(chunk)) {
                    v.render(l, r);
                }
                out[0].extend(l);
                out[1].extend(r);
            }
            out
        };
        let whole = run(usize::MAX);
        for chunk in [1, 17, 64, 512] {
            assert!(
                run(chunk) == whole,
                "{model:?} quality {quality}, block {chunk}"
            );
        }
    }
}

fn check_limits(model: Model, rate: u32) {
    let mut cases = Vec::new();
    for s in SPECS {
        for v in [s.min, s.max] {
            cases.push(with(&[(s.id, v)]));
        }
    }
    // Every control at an end, and the loudest combinations.
    for high in [false, true] {
        let mut p = Params::default();
        for s in SPECS {
            p.set(s.id, if high { s.max } else { s.min });
        }
        for (lowcut, output) in [(20., 0.), (12000., 0.), (6000., -6.)] {
            for drive in [0., 30.] {
                p.lowcut = lowcut;
                p.output = output;
                p.drive = drive;
                p.decay = p.decay.min(1500.);
                cases.push(p);
            }
        }
    }
    let quarter = rate as usize / 40;
    cases.iter_mut().for_each(|p| p.model = model);
    for p in &cases {
        // A burst of hits piles up energy.
        let hits: Vec<_> = (0..6)
            .map(|i| (i * quarter, 1., [Open, Knob, Open][i % 3]))
            .collect();
        let mut v = voice(rate, 3, model);
        let out = play(&mut v, p, &hits);
        assert!(out.iter().flatten().all(|v| v.is_finite()), "{p:?}");
        assert!(peak(&out) <= 1., "{} {p:?}", peak(&out));
        assert!(peak(&out) > 1e-6, "silent: {p:?}");
    }
}
macro_rules! limits {
    ($($name:ident $model:ident $rate:literal)*) => {
        $(#[test]
        fn $name() {
            check_limits(Model::$model, $rate);
        })*
    };
}
// Separate tests run in parallel.
limits! {
    limits_808_44100 M808 44100
    limits_808_48000 M808 48000
    limits_808_96000 M808 96000
    limits_808_192000 M808 192000
    limits_cross_44100 Cross 44100
    limits_cross_48000 Cross 48000
    limits_cross_96000 Cross 96000
    limits_cross_192000 Cross 192000
    limits_plate_44100 Plate 44100
    limits_plate_48000 Plate 48000
    limits_plate_96000 Plate 96000
    limits_plate_192000 Plate 192000
    limits_wav_44100 Wav 44100
    limits_wav_48000 Wav 48000
    limits_wav_96000 Wav 96000
    limits_wav_192000 Wav 192000
}

#[test]
fn seed_and_events_repeat_exactly() {
    let p = with(&[("vary", 1.)]);
    let hits = [(0, 1., Open), (9000, 0.5, Closed), (12000, 0.8, Knob)];
    let run = |seed| play(&mut Voice::new(48000, seed).unwrap(), &p, &hits);
    assert!(run(7) == run(7));
    assert!(run(7) != run(8));
    // Reset restarts the whole sequence.
    let mut v = Voice::new(48000, 7).unwrap();
    let first = play(&mut v, &p, &hits);
    // Let the very last sample end, or `reset` would fade it into the new hit.
    v.render(&mut [0.; 8], &mut [0.; 8]);
    v.reset();
    assert!(play(&mut v, &p, &hits) == first);
    // Also after another sound and a pause.
    v.hit(&crash(&[("tune", 7.)]), 1., Knob).unwrap();
    v.render(&mut [0.; 900], &mut [0.; 900]);
    v.reset();
    v.render(&mut [0.; 4321], &mut [0.; 4321]);
    assert!(play(&mut v, &p, &hits) == first);
}

#[test]
fn metal_is_mono_without_spread() {
    for model in MODELS {
        for quality in [0., 1., 2.] {
            let mut p = with(&[
                ("bloom", 0.5),
                ("bell", 0.5),
                ("quality", quality),
                ("ring", 0.35 * quality),
                ("ringown", 0.3),
            ]);
            p.model = model;
            p.spread = 0.;
            let [l, r] = one(&p, 1., Open, 48000, METAL);
            assert!(l == r);
            p.spread = 0.5;
            let [l, r] = one(&p, 1., Open, 48000, METAL);
            assert!(l != r);
            // The stick stays in the centre.
            p.spread = 1.;
            let [l, r] = one(&p, 1., Open, 48000, STICK);
            assert!(l == r);
        }
    }
}
#[test]
fn loudness_grows_with_velocity() {
    for how in [Closed, Open, Pedal] {
        let mut last = 0.;
        for step in 1..=10 {
            let p = with(&[("vary", 0.)]);
            let now = energy(&one(&p, step as f32 / 10., how, 48000, 0));
            assert!(now > last, "{how:?} {step}: {now} after {last}");
            last = now;
        }
        let mut last = 0.;
        for step in 1..=10 {
            let p = crash(&[("vary", 0.)]);
            let now = energy(&one(&p, step as f32 / 10., how, 48000, 0));
            assert!(now > last, "crash {how:?} {step}: {now} after {last}");
            last = now;
        }
    }
}

#[test]
fn every_control_changes_the_sound() {
    // Half-open: both ends of the pedal range are audible.
    // The swell needs a bloom, and the bell needs an open low end.
    let base = [("pedal", 0.5), ("bloom", 0.5), ("lowcut", 1000.)];
    for model in MODELS {
        let base = Params {
            model,
            ..with(&base)
        };
        // A recording has no oscillators or modes to choose.
        let source = |id: &str| model != Model::Wav || !["density", "clang"].contains(&id);
        every_control(base, |id| {
            source(id) && (!id.starts_with("ring") || id == "ring")
        });
        // These four need the ring modulation, and the fall needs a sweep.
        let ringing = change(base, &[("ring", 0.7), ("ringsweep", 12.), ("ringown", 0.3)]);
        every_control(ringing, |id| id.starts_with("ring"));
    }
}
fn every_control(base: Params, chosen: impl Fn(&str) -> bool) {
    let start = one(&base, 0.7, Knob, 48000, 0);
    for s in SPECS.iter().filter(|s| chosen(s.id)) {
        for v in [s.min, s.max] {
            let mut p = base;
            if p.get(s.id) == Some(v) {
                continue;
            }
            p.set(s.id, v);
            let other = one(&p, 0.7, Knob, 48000, 0);
            let n = start[0].len().min(other[0].len());
            let change: f32 = (0..n).map(|i| (start[0][i] - other[0][i]).powi(2)).sum();
            // Quality only touches the saturation: on a plate it is subtle by design.
            let least = if s.id == "quality" { 0. } else { 1e-4 };
            assert!(
                change > least * energy(&start),
                "{:?} {} {v}: {change}",
                p.model,
                s.id
            );
        }
    }
}

#[test]
fn closing_chokes_the_ringing_hat() {
    let hat = with(&[("decay", 3000.), ("vary", 0.)]);
    let ms = |t: f32| (t * 48.) as usize;
    for (p, how, solo) in [
        (hat, Closed, 0),
        (hat, Pedal, 0),
        (hat, Pedal, METAL),
        (crash(&[]), Pedal, 0),
        (crash(&[("bloom", 0.)]), Pedal, 0),
        (crash(&[("bloom", 1.), ("swell", 200.)]), Pedal, 0),
    ] {
        let mut v = Voice::new(48000, 1).unwrap();
        v.solo(solo);
        let [mut l, _] = play(&mut v, &p, &[(0, 1., Open), (ms(300.), 0.8, how)]);
        // The voice may end before the measurement.
        l.resize(l.len().max(ms(365.)), 0.);
        let before = rms_db(&l[ms(280.)..ms(300.)]);
        let after = rms_db(&l[ms(360.)..ms(365.)]);
        println!(
            "{:?} bloom {} {how:?} {solo}: {:.1} dB in 60 ms",
            p.model,
            p.bloom,
            after - before
        );
        assert!(after < before - 40., "{how:?} {before} {after}");
    }
}

/// Compare the steepest step in the 20 ms after closing with the 20 ms before it.
/// The sound is partly noise, so the same ratio without closing is the reference.
fn check_closing(p: &Params) {
    let ms = |t: f32| (t * 48.) as usize;
    // The closing leaves the engine this late.
    let close = ms(300.) + LATENCY;
    let ratio = |seed: u64, velocity: Option<f32>| {
        let mut v = Voice::new(48000, seed).unwrap();
        let mut hits = vec![(0, 1., Open)];
        hits.extend(velocity.map(|velocity| (ms(300.), velocity, Pedal)));
        let [l, _] = play(&mut v, p, &hits);
        let before = steepest(&l[close - ms(20.)..close]);
        steepest(&l[close - 1..(close + ms(20.)).min(l.len())]) / before
    };
    // Velocity 0 makes the chick inaudible and leaves only the damping.
    let [ringing, damped, chick] = [None, Some(0.), Some(0.8)].map(|velocity| {
        let mut all: Vec<_> = (1..=64).map(|seed| ratio(seed, velocity)).collect();
        all.sort_by(f32::total_cmp);
        let over = all.iter().filter(|v| **v > 1.).count();
        println!(
            "{:?} {velocity:?}: median {:.2}, worst {:.2}, {over} of 64 above 1",
            p.model, all[32], all[63]
        );
        (all[32], all[63])
    });
    assert!(damped.0 <= ringing.0 && damped.1 <= ringing.1.max(1.));
    // The chick is a new sound, but it must stay under the ringing one.
    assert!(chick.0 <= 1. && chick.1 <= 1.25);
}
#[test]
fn closing_the_hat_does_not_jump() {
    check_closing(&with(&[("decay", 3000.), ("vary", 0.)]));
}
#[test]
fn closing_the_crash_does_not_jump() {
    check_closing(&crash(&[("vary", 0.)]));
}

#[test]
fn repeated_hits_differ_without_vary() {
    // Only the metal: its phases go on between the hits, even through silence.
    for model in [Model::M808, Model::Cross] {
        let mut p = with(&[("vary", 0.)]);
        p.model = model;
        let mut v = Voice::new(48000, 1).unwrap();
        v.solo(METAL);
        let n = 24000;
        let [l, _] = play(&mut v, &p, &[(0, 1., Closed), (n, 1., Closed)]);
        let (a, b) = (&l[..2000], &l[n..n + 2000]);
        let change: f32 = a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum();
        let level: f32 = a.iter().map(|v| v * v).sum();
        assert!(change > 0.1 * level, "{model:?}: {change} {level}");
    }
}

#[test]
fn effects_reach_the_output() {
    for model in MODELS {
        let base = Params {
            model,
            ..with(&[("pedal", 1.), ("lowcut", 1000.), ("vary", 0.)])
        };
        let dry = one(&base, 1., Knob, 48000, 0);
        // The room adds a tail, the high cut removes the top.
        let room = one(&change(base, &[("room", 1.)]), 1., Closed, 48000, 0);
        let closed = one(&base, 1., Closed, 48000, 0);
        assert!(room[0].len() > closed[0].len() + 4800);
        let dark = one(&change(base, &[("highcut", 3000.)]), 1., Knob, 48000, 0);
        assert!(centroid(&dark[0], 0.) < 0.7 * centroid(&dry[0], 0.));
        // Values just inside the range are close to the bypass.
        let near = one(&change(base, &[("highcut", 19990.)]), 1., Knob, 48000, 0);
        assert!((rms_db(&near[0]) - rms_db(&dry[0])).abs() < 1.);
        for (id, v) in [("crush", 0.01), ("room", 0.01), ("ring", 0.01)] {
            let near = one(&change(base, &[(id, v)]), 1., Knob, 48000, 0);
            let error: Vec<_> = dry[0].iter().zip(&near[0]).map(|(a, b)| a - b).collect();
            let ratio = rms_db(&error) - rms_db(&dry[0]);
            println!("{model:?} {id} {v}: change {ratio:.1} dB");
            assert!(ratio < -10., "{model:?} {id}: {ratio}");
        }
    }
}

/// Share of the energy below 5 kHz, from the spectrum of the first 340 ms.
fn low_share(x: &[f32]) -> f32 {
    let n = 16384;
    let (mut low, mut all) = (0., 0.);
    // Every third bin is enough for a share.
    for k in (1..n / 2).step_by(3) {
        let turn = TAU * k as f32 / n as f32;
        let (s, c) = turn.sin_cos();
        let (mut re, mut im, mut wr, mut wi) = (0., 0., 1., 0.);
        for v in &x[..n] {
            re += v * wr;
            im += v * wi;
            (wr, wi) = (wr * c - wi * s, wr * s + wi * c);
        }
        let power = re * re + im * im;
        all += power;
        if k * 48000 / n < 5000 {
            low += power;
        }
    }
    100. * low / all
}

#[test]
fn ring_sounds_of_the_specification() {
    for model in MODELS {
        let base = Params {
            model,
            ..with(&[("vary", 0.), ("lowcut", 6000.)])
        };
        let dry = one(&base, 1., Open, 48000, 0);
        let dry_share = low_share(&dry[0]);
        println!("{model:?} dry: {dry_share:.0} % below 5 kHz");
        for (name, values) in [
            ("CLANG", [0.8, 1370., 0., 50., 0., 3500.]),
            ("ZAP", [0.9, 900., 30., 60., 0., 2500.]),
            ("GROWL", [1., 140., -12., 120., 0., 3000.]),
            ("OWN", [1., 1000., 0., 50., 1., 4000.]),
        ] {
            let ids = [
                "ring",
                "ringhz",
                "ringsweep",
                "ringfall",
                "ringown",
                "lowcut",
            ];
            let mut p = base;
            for (id, v) in ids.into_iter().zip(values) {
                p.set(id, v);
            }
            let out = one(&p, 1., Open, 48000, 0);
            // The same low cut without the ring modulation.
            let cut = one(&change(p, &[("ring", 0.)]), 1., Open, 48000, 0);
            println!(
                "{model:?} {name}: {:.0} %, {:.0} % without ring, peak {:.2} of the dry sound, level {:+.1} dB",
                low_share(&out[0]),
                low_share(&cut[0]),
                peak(&out) / peak(&dry),
                rms_db(&out[0][..4800]) - rms_db(&cut[0][..4800]),
            );
            assert!(low_share(&out[0]) > dry_share, "{model:?} {name}");
            assert!(peak(&out) < 2. * peak(&dry), "{model:?} {name}");
        }
    }
}

#[test]
fn ring_leaves_the_stick_alone() {
    for model in MODELS {
        let mut p = with(&[("vary", 0.), ("lowcut", 1000.), ("quality", 2.)]);
        p.model = model;
        let q = change(p, &[("ring", 1.), ("ringhz", 700.)]);
        let [dry, _] = one(&p, 1., Knob, 48000, STICK);
        let [wet, _] = one(&q, 1., Knob, 48000, STICK);
        let error: Vec<_> = dry.iter().zip(&wet).map(|(a, b)| a - b).collect();
        let ratio = rms_db(&error) - rms_db(&dry);
        println!("{model:?}: change of the stick {ratio:.1} dB");
        // The low cut of the plate runs at another rate here: a small phase shift.
        assert!(ratio < -25., "{model:?}");
    }
}

#[test]
fn self_modulation_has_no_offset() {
    for model in MODELS {
        for (drive, size) in [(0., 0.1), (2., 0.1), (12., 0.1), (30., 1.)] {
            let mut p = with(&[
                ("ring", 1.),
                ("ringown", 1.),
                ("lowcut", 20.),
                ("decay", 3000.),
                ("drive", drive),
                ("size", size),
            ]);
            p.model = model;
            let out = one(&p, 1., Open, 48000, 0);
            let levels: Vec<_> = out[0][..48000]
                .chunks(9600)
                .map(|x| (x.iter().sum::<f32>() / x.len() as f32).abs())
                .map(|x| 20. * x.max(1e-9).log10())
                .collect();
            println!("{model:?} drive {drive}: offset in 200 ms steps {levels:.1?} dBFS");
            let worst = levels.into_iter().fold(f32::MIN, f32::max);
            assert!(worst < -60., "{model:?} drive {drive}");
        }
    }
}

#[test]
fn a_fast_roll_stays_bounded() {
    let hat = [("decay", 8000.), ("size", 1.), ("damp", 0.), ("drive", 0.)];
    for p in [with(&hat), crash(&[]), crash(&[("drive", 0.)]), crash(&hat)] {
        let step = 48000 * 60 / 180 / 4;
        let hits: Vec<_> = (0..64).map(|i| (i * step, 1., Open)).collect();
        let [l, _] = play(&mut Voice::new(48000, 1).unwrap(), &p, &hits);
        // Average of 8 hits: random phases make single ones uneven.
        let level = |i: usize| rms_db(&l[i * step..(i + 8) * step]);
        let one = rms_db(&l[..step]);
        println!(
            "{:?}: first hit {one:.1}, hits 1-8 {:.1}, 25-32 {:.1}, 57-64 {:.1} dB",
            p.model,
            level(0),
            level(24),
            level(56)
        );
        assert!(level(56) < level(24) + 1.);
        assert!(level(56) < one + 14.);
        // The voice ends 12 s after the last hit.
        assert!(l.len() - 63 * step <= 12 * 48000 + LATENCY);
    }
}

#[test]
fn the_top_of_a_crash_falls_without_bloom() {
    let [l, _] = one(&crash(&[("bloom", 0.)]), 1., Knob, 48000, 0);
    let c = [0., 200., 800., 2000.].map(|ms| centroid(&l, ms));
    println!("centroid without bloom at 0, 200, 800, 2000 ms: {c:.0?}");
    assert!(c.windows(2).all(|w| w[1] < w[0]), "{c:?}");
}

#[test]
fn bloom_opens_the_top_after_a_delay() {
    let at = |bloom, velocity, ms| {
        let [l, _] = one(&crash(&[("bloom", bloom)]), velocity, Knob, 48000, 0);
        centroid(&l, ms)
    };
    let (closed, open) = (at(0., 1., 100.), at(1., 1., 100.));
    let quiet = at(1., 0.25, 100.);
    println!(
        "centroid at 100 ms: bloom 0 {closed:.0}, bloom 1 {open:.0}, velocity 0.25 {quiet:.0}"
    );
    assert!(open >= 2. * closed);
    assert!(open > quiet);
    // A longer swell opens later.
    let slow = one(&crash(&[("swell", 200.)]), 1., Knob, 48000, 0);
    assert!(centroid(&slow[0], 50.) < at(0.8, 1., 50.));
}

#[test]
fn bloom_keeps_the_peak() {
    for kit in [Kit::Hat, Kit::Ride, Kit::Crash] {
        for velocity in [0.3, 1.] {
            let peaks = [0., 0.25, 0.5, 0.75, 1.].map(|bloom| {
                let mut p = Params::default();
                p.apply(kit);
                (p.bloom, p.pedal, p.output) = (bloom, 1., -20.);
                20. * peak(&one(&p, velocity, Knob, 48000, 0)).log10()
            });
            let most = peaks.iter().fold(f32::MIN, |m, v| m.max(*v));
            let least = peaks.iter().fold(f32::MAX, |m, v| m.min(*v));
            println!("{kit:?} {velocity}: peak moves by {:.1} dB", most - least);
            assert!(most - least <= 6.);
        }
    }
}

#[test]
fn bell_hit_rings_in_every_model() {
    for model in MODELS {
        let mut p = with(&[("lowcut", 200.), ("pedal", 1.), ("vary", 0.)]);
        p.model = model;
        let plain = one(&p, 1., Knob, 48000, METAL);
        let bell = one(&p, 1., Bell, 48000, METAL);
        assert!(energy(&bell) > 1.1 * energy(&plain), "{model:?}");
        // The note is the same as the control at its end.
        p.bell = 1.;
        assert!(one(&p, 1., Knob, 48000, METAL) == bell);
    }
}

#[test]
fn plate_paths_have_one_delay() {
    // Quiet hits are almost linear: only a wrong delay makes the paths differ.
    let dry = one(&crash(&[("drive", 0.), ("vary", 0.)]), 0.1, Knob, 48000, 0);
    for quality in [0., 1., 2.] {
        let p = crash(&[("drive", 2.), ("vary", 0.), ("quality", quality)]);
        let hot = one(&p, 0.1, Knob, 48000, 0);
        let n = 24000;
        let (a, b) = (&dry[0][..n], &hot[0][..n]);
        let gain =
            a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>() / a.iter().map(|a| a * a).sum::<f32>();
        let error: Vec<_> = a.iter().zip(b).map(|(a, b)| b - gain * a).collect();
        let ratio = rms_db(&error) - rms_db(b);
        println!("quality {quality}: gain {gain:.3}, residue {ratio:.1} dB");
        assert!(ratio < -30.);
    }
}

#[test]
fn changing_the_model_fades_the_old_tail() {
    let hat = with(&[("decay", 3000.), ("stick", 0.), ("vary", 0.)]);
    let wav = Params {
        model: Model::Wav,
        ..hat
    };
    for (from, to) in [
        (hat, crash(&[("stick", 0.)])),
        (crash(&[]), hat),
        (wav, hat),
        (hat, wav),
    ] {
        let mut v = voice(48000, 1, Model::Wav);
        v.hit(&from, 1., Open).unwrap();
        let (mut a, mut b) = (vec![0.; 5000], vec![0.; 5000]);
        v.render(&mut a, &mut b);
        let last = a[4999];
        let ringing = steepest(&a[4000..]);
        v.hit(&to, 1., Open).unwrap();
        v.render(&mut a, &mut b);
        assert!((a[0] - last).abs() <= ringing, "{last} {}", a[0]);
    }
}

#[test]
fn reset_fades_to_silence() {
    for model in MODELS {
        let mut p = with(&[("room", 1.), ("crush", 0.2), ("lowcut", 500.)]);
        p.model = model;
        let mut v = voice(48000, 1, model);
        v.hit(&p, 1., Open).unwrap();
        let (mut l, mut r) = (vec![0.; 1000], vec![0.; 1000]);
        v.render(&mut l, &mut r);
        let last = l[999];
        v.reset();
        v.render(&mut l, &mut r);
        assert!((l[0] - last).abs() < 1e-6);
        // A straight fade: no step is larger than its share of 1 ms.
        assert!(steepest(&l) <= last.abs() / 47.);
        assert!(l[49..].iter().chain(&r[49..]).all(|&v| v == 0.));
    }
}

/// Render blocks of 64 samples and set live controls before each of them.
fn live(
    p: &Params,
    how: Articulation,
    blocks: usize,
    mut at: impl FnMut(usize) -> (Params, f32),
) -> (Vec<f32>, usize) {
    let mut v = voice(48000, 1, p.model);
    v.hit(p, 1., how).unwrap();
    let mut out = vec![0.; blocks * 64];
    for (i, l) in out.chunks_mut(64).enumerate() {
        let (p, cc4) = at(i);
        v.control(&p, cc4).unwrap();
        v.render(l, &mut [0.; 64]);
    }
    (out, v.remaining())
}

#[test]
fn unchanged_controls_leave_the_sound_alone() {
    for model in MODELS {
        let mut p = with(&[
            ("pedal", 1.),
            ("lowcut", 500.),
            ("bloom", 0.5),
            ("ring", 0.5),
        ]);
        p.model = model;
        let [mut l, _] = one(&p, 1., Knob, 48000, 0);
        l.resize(200 * 64, 0.);
        assert!(live(&p, Knob, 200, |_| (p, 0.)).0 == l, "{model:?}");
    }
}

#[test]
fn fast_automation_does_not_click() {
    for model in MODELS {
        for (id, low, high) in [
            ("pedal", 0., 1.),
            ("lowcut", 20., 12000.),
            ("size", 0., 1.),
            ("highcut", 2000., 20000.),
            ("tune", -24., 24.),
            ("density", 0., 1.),
            ("drive", 0., 30.),
            ("ring", 0., 1.),
            ("ringhz", 20., 8000.),
            ("ringsweep", -48., 48.),
            ("ringfall", 5., 1000.),
            ("ringown", 0., 1.),
        ] {
            // No stick and no noise: only the ringing sound can make a step.
            let mut p = crash(&[("decay", 8000.), ("damp", 0.), ("stick", 0.), ("noise", 0.)]);
            p.model = model;
            if id.starts_with("ring") && id != "ring" {
                p = change(p, &[("ring", 1.), ("ringhz", 1000.), ("ringsweep", 24.)]);
            }
            let mut fixed = 0f32;
            for value in [low, high, (low + high) / 2.] {
                let q = change(p, &[(id, value)]);
                let out = live(&q, Knob, 400, |_| (q, 0.)).0;
                fixed = fixed.max(steepest(&out[2000..]));
            }
            // From one end to the other every 13 ms.
            let out = live(&p, Knob, 400, |i| {
                let value = if i / 10 % 2 == 0 { high } else { low };
                (change(p, &[(id, value)]), 0.)
            })
            .0;
            assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.));
            let moving = steepest(&out[2000..]);
            println!("{model:?} {id}: step {moving:.3}, fixed control {fixed:.3}");
            assert!(moving <= 1.25 * fixed, "{model:?} {id}");
        }
    }
}

#[test]
fn live_pedal_and_cc4_choke_the_tail() {
    let level = |x: &[f32], ms: usize| rms_db(&x[ms * 48..(ms + 5) * 48]);
    for model in MODELS {
        let mut p = crash(&[("bloom", 0.5)]);
        p.model = model;
        let closed = change(p, &[("pedal", 0.)]);
        // Close after 200 ms.
        let by_knob = |how| live(&p, how, 300, |i| (if i < 150 { p } else { closed }, 0.));
        let by_cc4 = |how| live(&p, how, 300, |i| (p, if i < 150 { 0. } else { 127. }));
        for (name, (out, left), chokes) in [
            ("pedal knob, knob hit", by_knob(Knob), true),
            ("pedal knob, open hit", by_knob(Open), false),
            ("CC4, knob hit", by_cc4(Knob), true),
            ("CC4, open hit", by_cc4(Open), true),
        ] {
            let drop = level(&out, 190) - level(&out, 280);
            println!("{model:?} {name}: {drop:.1} dB in 80 ms, {left} samples left");
            assert_eq!(drop > 40., chokes, "{model:?} {name}");
            assert_eq!(left < 4800, chokes, "{model:?} {name}");
        }
    }
}

#[test]
fn opening_the_pedal_lets_the_sound_ring() {
    let closed = crash(&[("pedal", 0.)]);
    let open = crash(&[]);
    let (_, short) = live(&closed, Knob, 10, |_| (closed, 0.));
    let (_, long) = live(&closed, Knob, 10, |_| (open, 0.));
    assert!(long > 10 * short, "{short} {long}");
    // Constant automation cannot keep a voice longer than 12 s.
    let p = crash(&[("decay", 8000.), ("damp", 0.), ("size", 1.), ("bloom", 0.)]);
    let blocks = 12 * 48000 / 64;
    let (_, left) = live(&p, Knob, blocks, |i| {
        (change(p, &[("color", (i % 2) as f32)]), 0.)
    });
    assert!(left <= LATENCY, "{left}");
}

#[test]
fn a_fast_closing_pedal_adds_a_chick() {
    // Energy of the high band in the 20 ms after the contact.
    let p = with(&[("pedal", 1.), ("decay", 3000.), ("vary", 0.), ("choke", 1.)]);
    let close = |ms: usize| {
        let blocks = ms * 48 / 64;
        let out = live(&p, Knob, 600, |i| {
            let past = i.saturating_sub(150) as f32 / blocks.max(1) as f32;
            (change(p, &[("pedal", 1. - past.min(1.))]), 0.)
        })
        .0;
        // The loudest 2 ms after the sound has fallen.
        let end = 200 * 48 + ms * 48 + LATENCY;
        let start = if ms < 50 { end + 400 } else { end - 48 * 20 };
        out[start..start + 48 * 40]
            .chunks(96)
            .map(rms_db)
            .fold(f32::MIN, f32::max)
    };
    let (fast, slow) = (close(0), close(400));
    println!("after closing in 0 and 400 ms: {fast:.1} and {slow:.1} dB");
    assert!(fast > slow + 10.);
}

#[test]
fn layer_levels() {
    let p = with(&[("noise", 1.), ("stick", 1.), ("spread", 0.), ("vary", 0.)]);
    for (name, solo) in [
        ("metal", METAL),
        ("noise", NOISE),
        ("stick", STICK),
        ("all", 0),
    ] {
        let x = one(&p, 1., Open, 48000, solo);
        let (peak, body) = (20. * peak(&x).log10(), rms_db(&x[0][240..1200]));
        println!("{name}: peak {peak:.1} dBFS, 5-25 ms RMS {body:.1}");
        assert!(peak > -30.);
    }
}

#[test]
fn cli_writes_stereo_float_and_protects_files() {
    let dir = std::env::temp_dir().join(format!("metal-cli-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("hat.wav");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_metal"))
            .args(args)
            .arg("-o")
            .arg(&path)
            .output()
            .unwrap()
    };
    let args = "synth --model 808 --pedal 0.4 --velocity 1 --seed 1";
    let args: Vec<_> = args.split(' ').collect();
    assert!(run(&args).status.success());
    let mut wav = hound::WavReader::open(&path).unwrap();
    let spec = wav.spec();
    assert_eq!((spec.channels, spec.bits_per_sample), (2, 32));
    assert_eq!(spec.sample_format, hound::SampleFormat::Float);
    // The delay of the engine is cut off: the hit starts at once.
    let start: Vec<f32> = wav.samples().take(96).map(|v| v.unwrap()).collect();
    assert!(start.iter().any(|v: &f32| v.abs() > 0.01));
    // A second run must not overwrite the file.
    let before = std::fs::read(&path).unwrap();
    assert!(!run(&args).status.success());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    // Its own output serves as a recording, and later options may change the model.
    let recording = dir.join("recording.wav");
    std::fs::rename(&path, &recording).unwrap();
    let wav = ["synth", "--wav", recording.to_str().unwrap()];
    assert!(run(&wav).status.success());
    assert_ne!(std::fs::read(&path).unwrap(), before);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(&recording).unwrap();
    for (bad, message) in [
        ("synth --model wav", "needs a recording: --wav FILE"),
        ("synth --wav missing.wav", "missing.wav: "),
        ("synth --wav Cargo.toml", "Cargo.toml: "),
        ("synth --kit gong", "kit must be"),
        ("synth --decay 9000", "decay must be"),
        ("synth --what 1", "unknown option"),
        ("audition drums", "audition needs a set"),
    ] {
        let out = run(&bad.split(' ').collect::<Vec<_>>());
        assert!(!out.status.success(), "{bad}");
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(text.contains(message), "{bad}: {text}");
        assert!(!path.exists());
    }
    std::fs::remove_dir(&dir).unwrap();
}

/// Nothing but the recording itself.
fn bare(changes: &[(&str, f32)]) -> Params {
    let mut p = with(&[
        ("noise", 0.),
        ("color", 0.),
        ("stick", 0.),
        ("pedal", 1.),
        ("decay", 8000.),
        ("damp", 0.),
        ("vary", 0.),
        ("drive", 0.),
        ("lowcut", 20.),
        ("spread", 1.),
        ("output", -20.),
    ]);
    p.model = Model::Wav;
    change(p, changes)
}
fn sine(hz: f32, rate: u32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| (TAU * (hz as f64 * i as f64 / rate as f64).fract() as f32).sin())
        .collect()
}
/// Level of one frequency in dB, Hann window.
fn tone_db(x: &[f32], hz: f32, rate: f32) -> f32 {
    let (mut re, mut im) = (0f64, 0f64);
    for (i, v) in x.iter().enumerate() {
        let window = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / x.len() as f64).cos();
        let (s, c) = (std::f64::consts::TAU * hz as f64 * i as f64 / rate as f64).sin_cos();
        re += *v as f64 * window * c;
        im += *v as f64 * window * s;
    }
    10. * ((re * re + im * im) as f32 / (x.len() as f32 / 4.).powi(2) + 1e-20).log10()
}
#[test]
fn recording_keeps_its_sound_and_follows_tune() {
    // A tone in the left channel and another one in the right.
    let wav = [sine(3000., 44100, 66150), sine(9000., 44100, 66150)];
    for (rate, tune, quality) in [
        (48000, 0., 0.),
        (44100, 0., 1.),
        (96000, 0., 1.),
        (48000, 12., 1.),
        (48000, -12., 1.),
        (48000, 24., 2.),
    ] {
        let mut v = Voice::new(rate, 1).unwrap();
        v.load(&wav, 44100).unwrap();
        let [l, r] = play(
            &mut v,
            &bare(&[("tune", tune), ("quality", quality)]),
            &[(0, 1., Knob)],
        );
        let speed = (tune / 12.).exp2();
        let length = l.len() as f32 / rate as f32;
        assert!((length - 1.5 / speed).abs() < 0.02, "{tune}: {length} s");
        let part = rate as usize / 100..rate as usize / 4;
        for (x, hz, other) in [(&l, 3000., 9000.), (&r, 9000., 3000.)] {
            if hz * speed > 20000. {
                assert!(rms_db(&x[part.clone()]) < -60.);
                continue;
            }
            // Take back the decay: what remains is a steady tone.
            let steady = |x: &[f32]| -> Vec<f32> {
                let growth = 6.9078 / (8. * 0.1f32.exp2() * rate as f32);
                let x = x[part.clone()].iter().enumerate();
                x.map(|(i, v)| v * (growth * i as f32).exp()).collect()
            };
            let level = tone_db(&steady(x), hz * speed, rate as f32);
            // The level hardly depends on the frequency, all else is far below.
            let other_level = tone_db(&steady(&l), 3000. * speed, rate as f32);
            assert!((level - other_level).abs() < 0.4);
            let x = steady(x);
            // Out of the range of the host the other tone must be gone as well.
            let folded = (other * speed).min(rate as f32 - other * speed);
            let leak = if folded == hz * speed {
                -200.
            } else {
                tone_db(&x, folded, rate as f32) - level
            };
            // Power without the tone, both through the same window.
            let window = |i: usize| 0.5 - 0.5 * (TAU * i as f32 / x.len() as f32).cos();
            let power: f64 = (0..x.len())
                .map(|i| ((window(i) * x[i]) as f64).powi(2))
                .sum();
            let tone = 10f64.powf(level as f64 / 10.) * 3. / 16. * x.len() as f64;
            let rest = 10. * (power / tone - 1.).abs().log10();
            println!(
                "{rate} Hz, tune {tune}, {hz} Hz: {level:.2} dB, leak {leak:.0}, rest {rest:.0}"
            );
            assert!(leak < -60. && rest < -45., "{leak} {rest}");
        }
    }
}
#[test]
fn recordings_are_checked() {
    let mut v = Voice::new(48000, 1).unwrap();
    let noise = |n: usize| sine(5000., 48000, n);
    let good = [noise(9000), noise(9000)];
    for (wav, from) in [
        (&[vec![], vec![]], 48000),
        (&[noise(1), noise(1)], 48000),
        (&[vec![0.; 900], vec![0.; 900]], 48000),
        (&[noise(900), noise(800)], 48000),
        (&[noise(900), vec![f32::NAN; 900]], 48000),
        (&good, 100),
    ] {
        assert!(v.load(wav, from).is_err());
        assert!(v.hit(&bare(&[]), 1., Knob).is_err());
    }
    // Only the first eight seconds of a long file play, and nothing remains of
    // tones above the range of the host.
    v.load(&[noise(480000), noise(480000)], 48000).unwrap();
    let left = v.hit(&bare(&[]), 1., Knob).unwrap() - LATENCY;
    assert!(left.abs_diff(8 * 48000) < 480, "{left}");
    let high = sine(30000., 192000, 96000);
    v.load(
        &[
            high.iter()
                .zip(sine(4000., 192000, 96000))
                .map(|(a, b)| a + b)
                .collect(),
            high.clone(),
        ],
        192000,
    )
    .unwrap();
    let [l, r] = play(&mut v, &bare(&[]), &[(0, 1., Knob)]);
    assert!(rms_db(&r[2400..12000]) < rms_db(&l[2400..12000]) - 60.);
    // An error keeps the recording.
    assert!(v.load(&[vec![], vec![]], 48000).is_err());
    assert!(v.hit(&bare(&[]), 1., Knob).is_ok());
}
#[test]
fn recording_rolls_without_clicks_or_runaway() {
    // A low tone shows every step. The filters behind it only see the sum.
    let wav = [sine(200., 48000, 96000), sine(200., 48000, 96000)];
    let mut v = Voice::new(48000, 1).unwrap();
    v.load(&wav, 48000).unwrap();
    let p = bare(&[("damp", 0.3)]);
    let single = play(&mut v, &p, &[(0, 1., Knob)]);
    v.render(&mut [0.; 8], &mut [0.; 8]);
    v.reset();
    let hits: Vec<_> = (0..40).map(|i| (i * 4001, 1., Knob)).collect();
    let roll = play(&mut v, &p, &hits);
    println!(
        "peak {} and {}, step {} and {}",
        peak(&single),
        peak(&roll),
        steepest(&single[0]),
        steepest(&roll[0])
    );
    assert!(peak(&roll) < 5. * peak(&single));
    assert!(steepest(&roll[0]) < 0.35 * peak(&roll));
    let early = rms_db(&roll[0][40000..70000]);
    assert!((rms_db(&roll[0][120000..150000]) - early).abs() < 3.);
    // Noise adds up in power: the roll grows, but not without a limit.
    let level = |hits: &[_], at: usize| {
        let [l, _] = play(&mut voice(48000, 1, Model::Wav), &p, hits);
        rms_db(&l[at..at + 2000])
    };
    let growth = level(&hits, 120000) - level(&hits[..1], 0);
    println!("noise roll grows by {growth:.1} dB");
    assert!((1. ..9.).contains(&growth), "{growth}");
}
#[test]
fn a_quiet_hit_sounds_over_a_loud_roll() {
    // Only the first 70 ms hold the high tone: later on it shows the last hit alone.
    let (high, low) = (sine(5000., 48000, 3360), sine(200., 48000, 96000));
    let wav: Vec<f32> = (0..low.len())
        .map(|i| 0.5 * low[i] + high.get(i).unwrap_or(&0.))
        .collect();
    let mut v = Voice::new(48000, 1).unwrap();
    v.load(&[wav.clone(), wav], 48000).unwrap();
    let p = bare(&[]);
    let mut level = |hits: &[_], at: usize| {
        v.reset();
        let [l, _] = play(&mut v, &p, hits);
        // 20-50 ms after the hit.
        tone_db(&l[at + LATENCY + 960..][..1440], 5000., 48000.)
    };
    // Every place for a hit is taken before the quiet one.
    let mut hits: Vec<_> = (0..8).map(|i| (i * 4001, 1., Knob)).collect();
    let at = 8 * 4001;
    let without = level(&hits, at);
    hits.push((at, 0.1, Knob));
    let with = level(&hits, at);
    let alone = level(&[(0, 0.1, Knob)], 0);
    println!(
        "quiet hit: {alone:.1} dB alone, {with:.1} dB in the roll, {without:.1} dB without it"
    );
    assert!(with > without + 20.);
    assert!((with - alone).abs() < 1.);
}
