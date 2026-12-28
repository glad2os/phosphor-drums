use metal::{Articulation, METAL, Model, NOISE, Params, SPECS, STICK, Voice};
use std::process::Command;

/// Controls that wait for a later stage.
const PENDING: [&str; 6] = ["bell", "bloom", "swell", "crush", "highcut", "room"];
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
fn one(p: &Params, velocity: f32, how: Articulation, rate: u32, solo: u32) -> [Vec<f32>; 2] {
    let mut v = Voice::new(rate, 1).unwrap();
    v.solo(solo);
    play(&mut v, p, &[(0, velocity, how)])
}
fn with(changes: &[(&str, f32)]) -> Params {
    let mut p = Params::default();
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
    assert_eq!(SPECS.len(), 24);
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
    // Stage 2 has one model and no bell.
    assert!(v.hit(&p, 1., Bell).is_err());
    for model in [Model::Ring, Model::Plate, Model::Wav] {
        assert!(v.hit(&Params { model, ..p }, 1., Knob).is_err());
    }
    for id in PENDING {
        let s = SPECS.iter().find(|s| s.id == id).unwrap();
        let other = if s.start == s.min { s.max } else { s.min };
        assert!(v.hit(&with(&[(id, other)]), 1., Knob).is_err(), "{id}");
    }
    assert_eq!(v.remaining(), 0);
    // An error does not disturb a ringing tail.
    let left = v.hit(&p, 1., Open).unwrap();
    assert!(v.hit(&p, 2., Knob).is_err());
    assert_eq!(v.remaining(), left);
}

#[test]
fn block_size_does_not_change_audio() {
    for quality in [0., 1., 2.] {
        let p = with(&[("quality", quality), ("decay", 900.)]);
        let run = |chunk: usize| {
            let mut v = Voice::new(48000, 5).unwrap();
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
            assert!(run(chunk) == whole, "quality {quality}, block {chunk}");
        }
    }
}

fn check_limits(rate: u32) {
    let ready = || SPECS.iter().filter(|s| !PENDING.contains(&s.id));
    let mut cases = Vec::new();
    for s in ready() {
        for v in [s.min, s.max] {
            cases.push(with(&[(s.id, v)]));
        }
    }
    // Every control at an end, and the loudest combinations.
    for high in [false, true] {
        let mut p = Params::default();
        for s in ready() {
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
    for p in &cases {
        // A burst of hits piles up energy.
        let hits: Vec<_> = (0..6)
            .map(|i| (i * quarter, 1., [Open, Knob, Open][i % 3]))
            .collect();
        let mut v = Voice::new(rate, 3).unwrap();
        let out = play(&mut v, p, &hits);
        assert!(out.iter().flatten().all(|v| v.is_finite()), "{p:?}");
        assert!(peak(&out) <= 1., "{} {p:?}", peak(&out));
        assert!(peak(&out) > 1e-6, "silent: {p:?}");
    }
}
#[test]
fn limits_at_44100() {
    check_limits(44100);
}
#[test]
fn limits_at_48000() {
    check_limits(48000);
}
#[test]
fn limits_at_96000() {
    check_limits(96000);
}
#[test]
fn limits_at_192000() {
    check_limits(192000);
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
}

#[test]
fn metal_is_mono_without_spread() {
    for quality in [0., 1., 2.] {
        let p = with(&[("spread", 0.), ("quality", quality)]);
        let [l, r] = one(&p, 1., Open, 48000, METAL);
        assert!(l == r);
    }
    let [l, r] = one(&with(&[("spread", 0.5)]), 1., Open, 48000, METAL);
    assert!(l != r);
    // The stick stays in the centre.
    let [l, r] = one(&with(&[("spread", 1.)]), 1., Open, 48000, STICK);
    assert!(l == r);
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
    }
}

#[test]
fn every_ready_control_changes_the_sound() {
    // Half-open: both ends of the pedal range are audible.
    let base = [("pedal", 0.5), ("spread", 0.25)];
    let start = one(&with(&base), 0.7, Knob, 48000, 0);
    for s in SPECS.iter().filter(|s| !PENDING.contains(&s.id)) {
        for v in [s.min, s.max] {
            let mut p = with(&base);
            if p.get(s.id) == Some(v) {
                continue;
            }
            p.set(s.id, v);
            let other = one(&p, 0.7, Knob, 48000, 0);
            let n = start[0].len().min(other[0].len());
            let change: f32 = (0..n).map(|i| (start[0][i] - other[0][i]).powi(2)).sum();
            assert!(change > 1e-4 * energy(&start), "{} {v}: {change}", s.id);
        }
    }
}

#[test]
fn closing_chokes_the_ringing_hat() {
    let p = with(&[("decay", 3000.), ("vary", 0.)]);
    let ms = |t: f32| (t * 48.) as usize;
    for (how, solo) in [(Closed, 0), (Pedal, 0), (Pedal, METAL)] {
        let mut v = Voice::new(48000, 1).unwrap();
        v.solo(solo);
        let [mut l, _] = play(&mut v, &p, &[(0, 1., Open), (ms(300.), 0.8, how)]);
        // The voice may end before the measurement.
        l.resize(l.len().max(ms(365.)), 0.);
        let before = rms_db(&l[ms(280.)..ms(300.)]);
        let after = rms_db(&l[ms(360.)..ms(365.)]);
        println!("{how:?} {solo}: {:.1} dB in 60 ms", after - before);
        assert!(after < before - 40., "{how:?} {before} {after}");
    }
}

#[test]
fn closing_does_not_jump() {
    let ms = |t: f32| (t * 48.) as usize;
    let p = with(&[("decay", 3000.), ("vary", 0.)]);
    let mut worst = [0f32; 2];
    for seed in 1..=64 {
        // Velocity 0 makes the chick inaudible and leaves only the damping.
        for (i, velocity) in [0., 0.8].into_iter().enumerate() {
            let mut v = Voice::new(48000, seed).unwrap();
            let [l, _] = play(&mut v, &p, &[(0, 1., Open), (ms(300.), velocity, Pedal)]);
            let before = steepest(&l[ms(280.)..ms(300.)]);
            let after = steepest(&l[ms(300.) - 1..ms(320.)]);
            worst[i] = worst[i].max(after / before);
        }
    }
    println!("largest step against the ringing sound, damping and chick: {worst:?}");
    assert!(worst[0] <= 1.);
    // The chick is a new sound, but it must stay under the ringing hat.
    assert!(worst[1] <= 1.1);
}

#[test]
fn repeated_hits_differ_without_vary() {
    // Only the metal: its phases go on between the hits, even through silence.
    let p = with(&[("vary", 0.)]);
    let mut v = Voice::new(48000, 1).unwrap();
    v.solo(METAL);
    let n = 24000;
    let [l, _] = play(&mut v, &p, &[(0, 1., Closed), (n, 1., Closed)]);
    let (a, b) = (&l[..2000], &l[n..n + 2000]);
    let change: f32 = a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum();
    let level: f32 = a.iter().map(|v| v * v).sum();
    assert!(change > 0.1 * level, "{change} {level}");
}

#[test]
fn a_fast_roll_stays_bounded() {
    let p = with(&[("decay", 8000.), ("size", 1.), ("damp", 0.), ("drive", 0.)]);
    let step = 48000 * 60 / 180 / 4;
    let hits: Vec<_> = (0..64).map(|i| (i * step, 1., Open)).collect();
    let [l, _] = play(&mut Voice::new(48000, 1).unwrap(), &p, &hits);
    let level = |i: usize| rms_db(&l[i * step..(i + 1) * step]);
    println!(
        "hits 1, 8, 32, 64: {:.1} {:.1} {:.1} {:.1}",
        level(0),
        level(7),
        level(31),
        level(63)
    );
    assert!(level(63) < level(31) + 1.);
    // The voice ends 12 s after the last hit.
    assert!(l.len() - 63 * step <= 12 * 48000 + 100);
}

#[test]
fn reset_fades_to_silence() {
    let mut v = Voice::new(48000, 1).unwrap();
    v.hit(&Params::default(), 1., Open).unwrap();
    let (mut l, mut r) = (vec![0.; 1000], vec![0.; 1000]);
    v.render(&mut l, &mut r);
    let last = l[999];
    v.reset();
    v.render(&mut l, &mut r);
    assert!((l[0] - last).abs() < 1e-6);
    assert!(l[49..].iter().chain(&r[49..]).all(|&v| v == 0.));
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
    std::fs::remove_file(&path).unwrap();
    for (bad, message) in [
        ("synth --model wav", "not available yet"),
        ("synth --bloom 1", "not available yet"),
        ("synth --decay 9000", "decay must be"),
        ("synth --what 1", "unknown option"),
        ("audition cymbals", "audition needs a set"),
    ] {
        let out = run(&bad.split(' ').collect::<Vec<_>>());
        assert!(!out.status.success(), "{bad}");
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(text.contains(message), "{bad}: {text}");
        assert!(!path.exists());
    }
    std::fs::remove_dir(&dir).unwrap();
}
