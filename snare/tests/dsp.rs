use snare::{CRACK, Model, Params, SKIN, SPECS, Voice, WIRES};
use std::{f32::consts::TAU, process::Command};

const MODELS: [Model; 4] = Model::ALL;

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
            let far = if s.start < mid { s.max } else { s.min };
            // The longest gate outlasts the start preset.
            q.set(s.id, if s.id == "gate" { 50. } else { far });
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

    // A render can feed both slots.
    let args = ["--crack-wav", "a.wav", "--wires-wav", "a.wav"];
    let wav = [&["synth", "--seed", "7", "-o", "d.wav"], &args[..]].concat();
    assert!(run(&wav).status.success());
    assert_ne!(read("a.wav"), read("d.wav"));

    let before = read("a.wav");
    for args in [
        &["synth", "-o", "a.wav"][..],
        &["synth", "--tune", "20", "-o", "x.wav"],
        &["synth", "--tune", "abc", "-o", "x.wav"],
        &["synth", "--tune"],
        &["synth", "--velocity", "2", "-o", "x.wav"],
        &["synth", "--rate", "10", "-o", "x.wav"],
        &["synth", "--model", "707", "-o", "x.wav"],
        &["synth", "--gate", "-1", "-o", "x.wav"],
        &["synth", "--nothing", "1", "-o", "x.wav"],
        &["synth", "--crack-wav", "missing.wav", "-o", "x.wav"],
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

/// Largest difference between neighbouring samples.
fn step(x: &[f32]) -> f32 {
    x.windows(2).fold(0., |m, w| m.max((w[1] - w[0]).abs()))
}
fn play(v: &mut Voice, n: usize) -> [Vec<f32>; 2] {
    let mut out = [vec![0.; n], vec![0.; n]];
    let [l, r] = &mut out;
    v.render(l, r);
    out
}

/// The body has no noise, so its steps compare directly. The 5% margin is the
/// overshoot of the decimation filter where the old slope meets the new attack.
#[test]
fn retrigger_body_never_steps_more_than_one_hit() {
    let mut worst = (0., String::new());
    for model in MODELS {
        for ring in [140., 800.] {
            let p = Params {
                ring,
                vary: 0.,
                ..start(model)
            };
            let mut single = vec![0.];
            single.extend(&hit(&p, 1., 48000, 1, SKIN)[0]);
            let single = step(&single);
            for i in 1..400 {
                for velocity in [0.2, 1.] {
                    let at = i * 23;
                    let mut v = Voice::new(48000, 1).unwrap();
                    v.solo(SKIN);
                    v.hit(&p, 1.).unwrap();
                    let mut out = play(&mut v, at)[0].clone();
                    v.hit(&p, velocity).unwrap();
                    out.extend(&play(&mut v, 960)[0]);
                    let ratio = step(&out[at - 1..]) / single;
                    if ratio > worst.0 {
                        worst = (ratio, format!("{model:?} ring {ring} at {at}, {velocity}"));
                    }
                }
            }
        }
    }
    println!("worst retrigger step: {worst:?}");
    assert!(worst.0 <= 1.05, "{worst:?}");
}

/// With noise, compare what is left of the old hit under the new one.
#[test]
fn retrigger_leaves_no_step_in_the_old_tail() {
    let mut worst = (0., String::new());
    for model in MODELS {
        for room in [0., 1.] {
            // Low levels keep saturation out of the comparison.
            let p = Params {
                room,
                drive: 0.,
                grit: 0.,
                output: 0.,
                crack: 0.2,
                wires: 0.2,
                ..start(model)
            };
            let first = hit(&p, 0.5, 48000, 1, 0);
            // The same second hit from silence, with the same noise.
            let mut v = Voice::new(48000, 1).unwrap();
            let n = v.hit(&p, 0.5).unwrap();
            play(&mut v, n);
            v.hit(&p, 0.5).unwrap();
            let second = play(&mut v, 960);
            for i in 1..200 {
                let at = i * 37;
                let mut v = Voice::new(48000, 1).unwrap();
                v.hit(&p, 0.5).unwrap();
                let head = play(&mut v, at);
                v.hit(&p, 0.5).unwrap();
                let both = play(&mut v, 960);
                for c in 0..2 {
                    let mut tail = vec![head[c][at - 1]];
                    tail.extend(both[c].iter().zip(&second[c]).map(|(a, b)| a - b));
                    let ratio = step(&tail) / step(&first[c]);
                    if ratio > worst.0 {
                        worst = (ratio, format!("{model:?} room {room} at {at}"));
                    }
                }
            }
        }
    }
    println!("worst tail step: {worst:?}");
    assert!(worst.0 <= 1., "{worst:?}");
}

#[test]
fn a_fast_roll_does_not_grow() {
    for model in MODELS {
        let p = Params {
            ring: 800.,
            decay: 1000.,
            room: 1.,
            rattle: 0.5,
            drive: 0.,
            vary: 0.,
            ..start(model)
        };
        let mut v = Voice::new(48000, 1).unwrap();
        // Sixteenths at 180 BPM.
        let level: Vec<_> = (0..64)
            .map(|_| {
                v.hit(&p, 1.).unwrap();
                rms(&play(&mut v, 4000)[0])
            })
            .collect();
        let early = level[8..16].iter().sum::<f32>();
        let late = level[56..].iter().sum::<f32>();
        assert!(ratio_db(late, early).abs() < 1., "{model:?}: {level:?}");
        assert!(ratio_db(late / 8., level[0]) < 3., "{model:?}: {level:?}");
    }
}

#[test]
fn reset_fades_and_restarts_the_sequence() {
    for model in MODELS {
        let p = Params {
            room: 0.5,
            vary: 1.,
            ..start(model)
        };
        let mut v = Voice::new(48000, 1).unwrap();
        let sequence = |v: &mut Voice| {
            let mut out = Vec::new();
            for velocity in [1., 0.3, 0.7] {
                v.hit(&p, velocity).unwrap();
                let [l, r] = play(v, 3000);
                out.extend(l);
                out.extend(r);
            }
            out
        };
        let first = sequence(&mut v);
        let last = first[first.len() - 1];
        v.reset();
        assert_eq!(v.remaining(), 0);
        let [_, r] = play(&mut v, 480);
        assert_eq!(r[0], last);
        assert!(step(&r) <= last.abs() / 40.);
        assert!(r[60..].iter().all(|&x| x == 0.));
        assert_eq!(sequence(&mut v), first, "{model:?}");
    }
}

#[test]
fn room_is_stereo_and_survives_a_new_hit() {
    let p = Params {
        spread: 0.,
        room: 1.,
        ..Default::default()
    };
    let [l, r] = hit(&p, 1., 48000, 1, 0);
    assert_ne!(l, r);
    // A silent second hit leaves the room of the first one ringing.
    let mut v = Voice::new(48000, 1).unwrap();
    v.hit(&p, 1.).unwrap();
    play(&mut v, 7200);
    v.hit(&p, 0.).unwrap();
    let after = rms(&play(&mut v, 2400)[0]);
    let alone = rms(&l[7200..9600]);
    assert!(ratio_db(after, alone).abs() < 3., "{after} {alone}");
}

/// Room at zero forgets its echoes instead of playing them under a later hit.
#[test]
fn a_closed_room_does_not_replay_old_hits() {
    for model in MODELS {
        let roll = |first: f32| {
            let mut v = Voice::new(48000, 1).unwrap();
            let mut last = [Vec::new(), Vec::new()];
            for room in [first, 0., 0.5] {
                let p = Params {
                    room,
                    ..start(model)
                };
                v.hit(&p, 1.).unwrap();
                last = play(&mut v, 5760);
            }
            last
        };
        // The third hit must not depend on the room of the first one.
        assert_eq!(roll(0.5), roll(0.), "{model:?}");
    }
}

#[test]
fn gate_cuts_the_room() {
    for (rate, gate) in [(48000, 1.), (48000, 80.), (96000, 300.)] {
        let p = Params {
            gate,
            room: 1.,
            ..Default::default()
        };
        let [l, _] = hit(&p, 1., rate, 1, 0);
        let open = Params { gate: 0., ..p };
        let [free, _] = hit(&open, 1., rate, 1, 0);
        let ms = l.len() as f32 * 1000. / rate as f32;
        assert!((ms - gate - 5.).abs() < 0.2, "{ms}");
        let at = (gate * 0.001 * rate as f32) as usize - 10;
        assert_eq!(l[..at], free[..at]);
        assert!(free.len() > l.len());
        assert!(l[l.len() - 1].abs() < 0.002);
    }
}

/// The voice must not stop while something is audible.
#[test]
fn voices_end_in_silence() {
    for model in MODELS {
        for (room, drive, rattle) in [(0., 4., 0.25), (0., 30., 1.), (1., 4., 0.25), (1., 30., 1.)]
        {
            let p = Params {
                room,
                drive,
                rattle,
                ..start(model)
            };
            let [l, _] = hit(&p, 1., 48000, 1, 0);
            let end = l.len() - 240;
            let level = 20. * rms(&l[end - 480..end]).log10();
            assert!(
                level < -65.,
                "{model:?} {room} {drive} {rattle}: {level} dB"
            );
        }
    }
}

#[test]
fn control_changes_under_a_tail_do_not_click() {
    for model in MODELS {
        let p = Params {
            ring: 800.,
            vary: 0.,
            quality: 2.,
            ..start(model)
        };
        let single = step(&hit(&p, 1., 48000, 1, SKIN)[0]);
        for (id, value) in [
            ("quality", 0.),
            ("quality", 1.),
            ("output", -30.),
            ("bias", 1.),
        ] {
            let mut q = p;
            q.set(id, value);
            for at in (500..3000).step_by(101) {
                let mut v = Voice::new(48000, 1).unwrap();
                v.solo(SKIN);
                v.hit(&p, 1.).unwrap();
                let mut out = play(&mut v, at)[0].clone();
                v.hit(&q, 0.05).unwrap();
                out.extend(&play(&mut v, 200)[0]);
                let ratio = step(&out[at - 1..]) / single;
                assert!(ratio < 1.5, "{model:?} {id} {value} at {at}: {ratio}");
            }
        }
    }
}

/// Noise burst that starts after a silent gap.
fn recording(rate: u32, ms: usize) -> Vec<f32> {
    let mut x = vec![0.; 1000];
    let mut state = 1u32;
    x.extend((0..rate as usize * ms / 1000).map(|i| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let env = (-(i as f32) / (0.15 * rate as f32)).exp();
        0.3 * env * (state as i32 as f32 / 2147483648.)
    }));
    x
}

#[test]
fn recordings_replace_crack_and_noise() {
    let p = Params {
        vary: 0.,
        decay: 1000.,
        ..Default::default()
    };
    for from in [44100, 48000, 96000] {
        let mut v = Voice::new(48000, 1).unwrap();
        v.set_crack(&recording(from, 500), from).unwrap();
        v.set_wires(&recording(from, 3000), from).unwrap();
        let mut take = |solo| {
            v.solo(solo);
            let n = v.hit(&p, 1.).unwrap();
            play(&mut v, n)
        };
        // Leading silence is gone, the crack lasts 24 ms, the wires up to 1 s.
        let [crack, r] = take(CRACK);
        assert_eq!(crack, r);
        assert!(rms(&crack[..240]) > 0.05);
        assert!(rms(&crack[1400..4000]) < 0.002);
        let [wires, r] = take(WIRES);
        assert_ne!(wires, r);
        assert!(rms(&wires[14400..19200]) > 1e-4);
        // The same recording gives the same hit: no random noise is left.
        assert_eq!(take(WIRES)[0], wires);
        // Its level is close to the noise.
        let noise = hit(&p, 1., 48000, 1, WIRES);
        let change = ratio_db(rms(&wires[..2400]), rms(&noise[0][..2400]));
        assert!(change.abs() < 6., "{from}: {change} dB");
        // The skin does not depend on the slots.
        assert_eq!(take(SKIN)[0], hit(&p, 1., 48000, 1, SKIN)[0]);
    }
}

#[test]
fn recordings_keep_the_other_rules() {
    let x = recording(44100, 800);
    let voice = || {
        let mut v = Voice::new(48000, 1).unwrap();
        v.set_crack(&x, 44100).unwrap();
        v.set_wires(&x, 44100).unwrap();
        v
    };
    // Mono without spread, silent wires on a still skin, limits at full level.
    let p = Params {
        spread: 0.,
        ..Default::default()
    };
    let mut v = voice();
    v.hit(&p, 1.).unwrap();
    let [l, r] = play(&mut v, 9600);
    assert_eq!(l, r);
    let loud = Params {
        crack: 2.,
        wires: 2.,
        drive: 30.,
        grit: 30.,
        output: 0.,
        spread: 1.,
        room: 1.,
        ..Default::default()
    };
    for quality in [0., 1., 2.] {
        let q = Params { quality, ..loud };
        let mut v = voice();
        let n = v.hit(&q, 1.).unwrap();
        let out = play(&mut v, n);
        assert!(out.iter().flatten().all(|x| x.is_finite() && x.abs() <= 1.));
    }
    // A new hit fades the old recording instead of cutting it.
    for at in (100..4000).step_by(97) {
        let q = Params {
            vary: 0.,
            color: 500.,
            width: 3.,
            air: 0.,
            ..Default::default()
        };
        let mut single = voice();
        single.solo(WIRES);
        single.hit(&q, 1.).unwrap();
        let limit = step(&play(&mut single, 9600)[0]);
        let mut v = voice();
        v.solo(WIRES);
        v.hit(&q, 1.).unwrap();
        let mut out = play(&mut v, at)[0].clone();
        v.hit(&q, 1.).unwrap();
        out.extend(&play(&mut v, 480)[0]);
        assert!(step(&out[at - 1..]) < 1.5 * limit, "at {at}");
    }
    let mut v = voice();
    for bad in [&[][..], &[0.; 100], &[f32::NAN; 10]] {
        assert!(v.set_crack(bad, 44100).is_err());
        assert!(v.set_wires(bad, 44100).is_err());
    }
    assert!(v.set_wires(&x, 10).is_err());
}
