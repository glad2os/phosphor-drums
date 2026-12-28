use snare::{CRACK, Model, Params, SKIN, SPECS, Voice, WIRES};
use std::{f32::consts::TAU, process::Command};

const MODELS: [Model; 2] = [Model::M909, Model::Skin];

fn start(model: Model) -> Params {
    Params {
        model,
        ..Default::default()
    }
}
/// One hit from silence.
fn hit(p: &Params, velocity: f32, rate: u32, seed: u64, solo: u32) -> [Vec<f32>; 2] {
    let mut v = Voice::new(rate, seed).unwrap();
    v.solo(solo);
    let n = v.hit(p, velocity).unwrap();
    let mut out = [vec![0.; n], vec![0.; n]];
    let [l, r] = &mut out;
    v.render(l, r);
    assert_eq!(v.remaining(), 0);
    out
}
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}
fn ratio_db(a: f32, b: f32) -> f32 {
    20. * (a / b).log10()
}
/// Spectral centroid in Hz of the first 2048 samples.
fn centroid(x: &[f32], rate: f32) -> f32 {
    let n = 2048;
    let (mut top, mut sum) = (0., 0.);
    for k in 1..n / 2 {
        let (mut re, mut im) = (0., 0.);
        for (i, v) in x[..n].iter().enumerate() {
            let (s, c) = (TAU * ((k * i) % n) as f32 / n as f32).sin_cos();
            re += v * c;
            im += v * s;
        }
        let power = re * re + im * im;
        top += power * k as f32;
        sum += power;
    }
    top / sum * rate / n as f32
}

#[test]
fn block_size_does_not_change_audio() {
    for model in MODELS {
        let p = start(model);
        let play = |chunk: usize| {
            let mut v = Voice::new(48000, 5).unwrap();
            let mut out = [Vec::new(), Vec::new()];
            // The second hit lands in the tail of the first one.
            for (velocity, n) in [(1., 4096), (0.4, 24576)] {
                v.hit(&p, velocity).unwrap();
                let (mut l, mut r) = (vec![1.; n], vec![1.; n]);
                for (l, r) in l.chunks_mut(chunk).zip(r.chunks_mut(chunk)) {
                    v.render(l, r);
                }
                out[0].extend(l);
                out[1].extend(r);
            }
            out
        };
        let whole = play(usize::MAX);
        for chunk in [1, 17, 64, 512] {
            assert_eq!(play(chunk), whole, "{model:?} {chunk}");
        }
    }
}

fn check_limits(rate: u32) {
    let mut cases = Vec::new();
    for model in MODELS {
        for s in SPECS {
            for v in [s.min, s.max] {
                let mut p = start(model);
                p.set(s.id, v);
                cases.push(p);
            }
        }
        // All controls at an end, and the loudest combination.
        for high in [false, true] {
            let mut p = start(model);
            for s in SPECS {
                p.set(s.id, if high { s.max } else { s.min });
            }
            cases.push(p);
            p.output = 0.;
            p.decay = 1000.;
            p.wires = 2.;
            p.crack = 2.;
            cases.push(p);
        }
    }
    for p in cases {
        for velocity in [0., 1.] {
            let mut v = Voice::new(rate, 9).unwrap();
            let n = v.hit(&p, velocity).unwrap();
            assert!(n > 0 && n <= 4 * rate as usize);
            let (mut l, mut r) = ([0.; 512], [0.; 512]);
            while v.remaining() > 0 {
                v.render(&mut l, &mut r);
                for x in l.iter().chain(&r) {
                    assert!(x.is_finite() && x.abs() <= 1., "{x} at {rate}: {p:?}");
                }
            }
        }
    }
}
// Separate tests, so that the rates run in parallel.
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
fn vary_zero_leaves_only_noise_different() {
    for model in MODELS {
        let hits = |p: &Params, solo: u32| {
            let mut v = Voice::new(48000, 3).unwrap();
            v.solo(solo);
            [(); 2].map(|_| {
                let n = v.hit(p, 0.8).unwrap();
                let (mut l, mut r) = (vec![0.; n], vec![0.; n]);
                v.render(&mut l, &mut r);
                l
            })
        };
        let mut p = start(model);
        p.vary = 0.;
        let [a, b] = hits(&p, SKIN);
        assert_eq!(a, b);
        for noisy in [CRACK, WIRES] {
            let [a, b] = hits(&p, noisy);
            assert_ne!(a, b);
        }
        p.vary = 1.;
        let [a, b] = hits(&p, SKIN);
        assert_ne!(a, b);
    }
}

#[test]
fn spread_zero_is_mono() {
    for model in MODELS {
        let mut p = start(model);
        p.spread = 0.;
        let bits = |x: &[f32]| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        let [l, r] = hit(&p, 1., 48000, 1, 0);
        assert_eq!(bits(&l), bits(&r));
        p.spread = 0.5;
        let [l, r] = hit(&p, 1., 48000, 1, 0);
        assert_ne!(l, r);
        // Crack and skin stay in the centre.
        let [l, r] = hit(&p, 1., 48000, 1, CRACK | SKIN);
        assert_eq!(bits(&l), bits(&r));
    }
}

#[test]
fn velocity_changes_level_and_brightness() {
    for model in MODELS {
        let mut p = start(model);
        p.vary = 0.;
        let mut last = 0.;
        for step in 1..=10 {
            let [l, _] = hit(&p, step as f32 / 10., 48000, 1, 0);
            let level = rms(&l[..9600]);
            assert!(level > last, "{model:?} {step}: {level} after {last}");
            last = level;
        }
        let bright = |v| centroid(&hit(&p, v, 48000, 1, 0)[0], 48000.);
        let (soft, hard) = (bright(0.2), bright(1.));
        assert!(soft < hard, "{model:?}: {soft} Hz, {hard} Hz");
    }
}

#[test]
fn rattle_keeps_the_wire_level() {
    for model in MODELS {
        let level = |rattle| {
            let mut p = start(model);
            p.rattle = rattle;
            p.vary = 0.;
            let mut sum = 0.;
            for seed in 0..8 {
                sum += rms(&hit(&p, 1., 48000, seed, WIRES)[0][..9600]);
            }
            sum / 8.
        };
        let change = ratio_db(level(1.), level(0.));
        println!("{model:?}: rattle 1 against 0 is {change:.2} dB");
        assert!(change.abs() <= 3., "{model:?}: {change} dB");
    }
}

#[test]
fn decay_works_with_full_rattle() {
    for model in MODELS {
        let tail = |decay| {
            let p = Params {
                decay,
                rattle: 1.,
                vary: 0.,
                ..start(model)
            };
            rms(&hit(&p, 1., 48000, 1, WIRES)[0][4800..5760])
        };
        let change = ratio_db(tail(600.), tail(100.));
        assert!(change > 6., "{model:?}: {change} dB");
    }
}

#[test]
fn wire_level_ignores_rate_and_quality() {
    let level = |rate: u32, quality| {
        let p = Params {
            quality,
            vary: 0.,
            ..Default::default()
        };
        let mut sum = 0.;
        for seed in 0..8 {
            sum += rms(&hit(&p, 1., rate, seed, WIRES)[0][..rate as usize / 5]);
        }
        sum
    };
    let base = level(48000, 1.);
    for (rate, quality) in [(44100, 0.), (48000, 2.), (96000, 0.), (192000, 2.)] {
        let change = ratio_db(level(rate, quality), base);
        assert!(
            change.abs() < 1.,
            "{rate} Hz, quality {quality}: {change} dB"
        );
    }
}

#[test]
fn every_control_changes_every_model() {
    for model in MODELS {
        let mut p = start(model);
        p.vary = 0.;
        let base = hit(&p, 1., 48000, 1, 0);
        for s in SPECS {
            let mut q = p;
            let mid = (s.min + s.max) / 2.;
            q.set(s.id, if s.start < mid { s.max } else { s.min });
            let other = hit(&q, 1., 48000, 1, 0);
            let n = base[0].len().min(other[0].len());
            let mut change = 0f32;
            for c in 0..2 {
                for (a, b) in base[c][..n].iter().zip(&other[c]) {
                    change = change.max((a - b).abs());
                }
            }
            assert!(change > 0.003, "{model:?} {}: {change}", s.id);
        }
    }
}

#[test]
fn invalid_values_return_errors() {
    assert!(Voice::new(7999, 1).is_err());
    assert!(Voice::new(384001, 1).is_err());
    let mut v = Voice::new(48000, 1).unwrap();
    for s in SPECS {
        for bad in [s.min - 0.1, s.max + 0.1, f32::NAN, f32::INFINITY] {
            let mut p = Params::default();
            assert!(p.set(s.id, bad));
            assert!(v.hit(&p, 1.).is_err(), "{} {bad}", s.id);
        }
    }
    let mut p = Params::default();
    assert!(!p.set("nothing", 1.));
    p.quality = 0.5;
    assert!(v.hit(&p, 1.).is_err());
    for bad in [-0.1, 1.1, f32::NAN] {
        assert!(v.hit(&Params::default(), bad).is_err());
    }
    assert_eq!(v.remaining(), 0);
}

#[test]
fn seeds_and_cli() {
    let dir = std::env::temp_dir().join(format!("phosphor-snare-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_snare"))
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap()
    };
    let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
    for (seed, name) in [("7", "a.wav"), ("7", "b.wav"), ("8", "c.wav")] {
        assert!(run(&["synth", "--seed", seed, "-o", name]).status.success());
    }
    assert_eq!(read("a.wav"), read("b.wav"));
    assert_ne!(read("a.wav"), read("c.wav"));

    let wav = hound::WavReader::open(dir.join("a.wav")).unwrap();
    let spec = wav.spec();
    assert_eq!((spec.channels, spec.bits_per_sample), (2, 32));
    assert_eq!(spec.sample_format, hound::SampleFormat::Float);

    let before = read("a.wav");
    for args in [
        &["synth", "-o", "a.wav"][..],
        &["synth", "--tune", "20", "-o", "x.wav"],
        &["synth", "--tune", "abc", "-o", "x.wav"],
        &["synth", "--tune"],
        &["synth", "--velocity", "2", "-o", "x.wav"],
        &["synth", "--rate", "10", "-o", "x.wav"],
        &["synth", "--model", "808", "-o", "x.wav"],
        &["synth", "--room", "0.5", "-o", "x.wav"],
        &["synth", "--nothing", "1", "-o", "x.wav"],
        &["nothing"],
    ] {
        let out = run(args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(text.starts_with("snare: ") && !text.contains("panicked"));
    }
    assert_eq!(read("a.wav"), before);
    assert!(!dir.join("x.wav").exists());
    std::fs::remove_dir_all(dir).unwrap();
}
