use hound::{SampleFormat, WavSpec, WavWriter};
use metal::{Articulation, Kit, LATENCY, Model, Params, SPECS, Voice};
use std::{
    error::Error,
    fmt::Write as _,
    fs::File,
    io::{BufWriter, Write as _},
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

const RATE: u32 = 48000;
const SEED: u64 = 1;
const BPM: f64 = 122.;
const HELP: &str = "metal synth [OPTIONS] [-o metal.wav]
metal audition hats|cymbals [-o DIRECTORY] [--rate 48000]
metal bench
Output is stereo 32-bit float WAV. Existing files are protected.
Options:
  --kit hat|ride|crash (starting point, later options change it)
  --model 808|cross|plate|wav
  --wav FILE (recording for the wav model, which it selects)
  --velocity 0..1 (default 1) --seed INTEGER (default 1)
  --rate 32000..384000 (default 48000)";

fn help() -> String {
    let mut text = HELP.to_string();
    for s in SPECS {
        write!(
            text,
            "\n  --{} {}..{} (default {})",
            s.id, s.min, s.max, s.start
        )
        .unwrap();
    }
    text
}
fn name(model: Model) -> &'static str {
    match model {
        Model::M808 => "808",
        Model::Cross => "cross",
        Model::Plate => "plate",
        Model::Wav => "wav",
    }
}

#[derive(Clone, Copy)]
struct Hit {
    seconds: f64,
    velocity: f32,
    how: Articulation,
}
fn at(seconds: f64, velocity: f32, how: Articulation) -> Hit {
    Hit {
        seconds,
        velocity,
        how,
    }
}

/// Render a sequence and cut the delay of the engine from its start.
fn render(voice: &mut Voice, p: &Params, hits: &[Hit], rate: u32) -> Result<[Vec<f32>; 2]> {
    let mut out = [Vec::new(), Vec::new()];
    for (i, h) in hits.iter().enumerate() {
        let left = voice.hit(p, h.velocity, h.how)?;
        let start = out[0].len();
        let end = hits.get(i + 1).map_or(start + left, |next| {
            (next.seconds * rate as f64).round() as usize
        });
        let [l, r] = &mut out;
        l.resize(end, 0.);
        r.resize(end, 0.);
        voice.render(&mut l[start..], &mut r[start..]);
    }
    for channel in &mut out {
        channel.drain(..LATENCY);
    }
    Ok(out)
}
fn save(path: &Path, audio: &[Vec<f32>; 2], rate: u32) -> Result<()> {
    let spec = WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let file = File::create_new(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut writer = WavWriter::new(BufWriter::new(file), spec)?;
    for (&l, &r) in audio[0].iter().zip(&audio[1]) {
        writer.write_sample(l)?;
        writer.write_sample(r)?;
    }
    Ok(writer.finalize()?)
}

fn preset(kit: Kit, changes: &[(&str, f32)]) -> Params {
    let mut p = Params::default();
    p.apply(kit);
    for &(id, v) in changes {
        assert!(p.set(id, v), "unknown control {id}");
    }
    p
}
/// Options that differ from the start preset, in `metal synth` syntax.
fn options(p: &Params) -> String {
    let mut text = format!("--model {}", name(p.model));
    for s in SPECS {
        let v = p.get(s.id).unwrap();
        if v != s.start {
            write!(text, " --{} {v}", s.id).unwrap();
        }
    }
    text
}

struct Take {
    file: String,
    about: String,
    events: &'static str,
    p: Params,
    hits: Vec<Hit>,
}
/// Two bars of sixteenths: open hats between the kicks, closed ones elsewhere.
fn pattern() -> Vec<Hit> {
    const BAR: [f32; 16] = [
        0.7, 0.4, 0.95, 0.35, 0.65, 0.4, 0.95, 0.45, 0.7, 0.35, 0.95, 0.4, 0.65, 0.5, 1., 0.55,
    ];
    (0..32)
        .map(|i| {
            let how = match i % 4 {
                2 => Articulation::Open,
                _ => Articulation::Closed,
            };
            at(i as f64 * 60. / BPM / 4., BAR[i % 16], how)
        })
        .collect()
}
#[rustfmt::skip]
fn hats() -> Vec<Take> {
    type Sound = (&'static str, &'static str, &'static [(&'static str, f32)]);
    const SOUNDS: [Sound; 6] = [
        ("start", "start preset", &[]),
        ("tight", "high, short and dry", &[("tune", 5.), ("size", 0.), ("choke", 0.95), ("decay", 260.), ("noise", 0.05), ("lowcut", 8000.), ("stick", 0.7)]),
        ("dirty", "low cut, strong drive", &[("size", 0.35), ("lowcut", 3200.), ("drive", 16.), ("decay", 380.), ("color", 0.), ("noise", 0.1), ("spread", 0.4)]),
        ("airy", "mostly noise, wide", &[("noise", 0.9), ("color", 0.6), ("lowcut", 7000.), ("decay", 600.), ("damp", 0.1), ("spread", 0.8), ("choke", 0.5)]),
        ("bell-like", "two harmonic oscillators, low cut", &[("density", 0.), ("clang", 0.), ("tune", 7.), ("lowcut", 2500.), ("noise", 0.), ("decay", 500.), ("damp", 0.5)]),
        ("long", "slow open hat, loose pedal", &[("size", 0.5), ("tune", 3.), ("decay", 1400.), ("choke", 0.15), ("damp", 0.2), ("noise", 0.25), ("lowcut", 5000.), ("drive", 6.)]),
    ];
    use Articulation::{Closed, Knob, Open, Pedal};
    let mut list = Vec::new();
    for (i, (title, about, changes)) in SOUNDS.into_iter().enumerate() {
        for (state, how) in [("closed", Closed), ("open", Open)] {
            list.push(Take { file: format!("hat-{}-{title}-{state}.wav", i + 1), about: format!("{about}, {state}"), events: if how == Open { "note 46" } else { "note 42" }, p: preset(Kit::Hat, changes), hits: vec![at(0., 1., how)] });
        }
    }
    for pedal in [0., 0.25, 0.5, 0.75, 1.] {
        list.push(Take { file: format!("pedal-{pedal:.2}.wav"), about: "start preset, pedal series".into(), events: "one hit, openness from the knob", p: preset(Kit::Hat, &[("pedal", pedal)]), hits: vec![at(0., 1., Knob)] });
    }
    const RINGS: [Sound; 4] = [
        ("clang", "ring modulation, fixed carrier", CLANG),
        ("zap", "ring modulation, falling carrier", &[("ring", 0.9), ("ringhz", 900.), ("ringsweep", 30.), ("ringfall", 60.), ("lowcut", 2500.)]),
        ("growl", "ring modulation, low rising carrier", &[("ring", 1.), ("ringhz", 140.), ("ringsweep", -12.), ("ringfall", 120.), ("lowcut", 3000.)]),
        ("own", "the metal modulates itself", &[("ring", 1.), ("ringhz", 1000.), ("ringfall", 50.), ("ringown", 1.), ("lowcut", 4000.)]),
    ];
    const CLANG: &[(&str, f32)] = &[("ring", 0.8), ("ringhz", 1370.), ("ringfall", 50.), ("lowcut", 3500.)];
    for (title, about, changes) in RINGS {
        list.push(Take { file: format!("ring-{title}.wav"), about: about.into(), events: "note 46", p: preset(Kit::Hat, changes), hits: vec![at(0., 1., Open)] });
    }
    for ring in [0., 0.25, 0.5, 0.75, 1.] {
        let mut p = preset(Kit::Hat, CLANG);
        p.ring = ring;
        list.push(Take { file: format!("ring-series-{ring:.2}.wav"), about: "ring-clang, amount series".into(), events: "note 46", p, hits: vec![at(0., 1., Open)] });
    }
    // A longer decay leaves enough sound to choke.
    const RINGING: &[(&str, f32)] = &[("decay", 1200.)];
    list.push(Take { file: "choke-closed.wav".into(), about: "open hat closed by a closed hit".into(), events: "note 46 at 0 ms, note 42 at 300 ms", p: preset(Kit::Hat, RINGING), hits: vec![at(0., 1., Open), at(0.3, 0.8, Closed)] });
    list.push(Take { file: "choke-pedal.wav".into(), about: "open hat closed by the pedal".into(), events: "note 46 at 0 ms, note 44 at 300 ms", p: preset(Kit::Hat, RINGING), hits: vec![at(0., 1., Open), at(0.3, 0.8, Pedal)] });
    for vary in [0., 0.3] {
        list.push(Take { file: format!("pattern-vary-{vary}.wav"), about: "two bars of sixteenths at 122 BPM".into(), events: "note 46 on every third sixteenth of a beat, note 42 elsewhere", p: preset(Kit::Hat, &[("vary", vary)]), hits: pattern() });
    }
    list
}

/// Two bars of eighths: accents on the bell between the beats.
fn ride_pattern() -> Vec<Hit> {
    const BAR: [f32; 8] = [0.75, 0.9, 0.6, 0.95, 0.7, 0.9, 0.6, 1.];
    (0..16)
        .map(|i| {
            let how = match i % 4 {
                3 => Articulation::Bell,
                _ => Articulation::Knob,
            };
            at(i as f64 * 60. / BPM / 2., BAR[i % 8], how)
        })
        .collect()
}
/// Two bars of growing sixteenths, one second of ringing, then a hand on the edge.
fn roll() -> Vec<Hit> {
    let step = 60. / BPM / 4.;
    let mut hits: Vec<_> = (0..33)
        .map(|i| {
            at(
                i as f64 * step,
                0.12 + 0.88 * (i as f32 / 32.).powi(2),
                Articulation::Knob,
            )
        })
        .collect();
    hits.push(at(32. * step + 1., 0.01, Articulation::Pedal));
    hits
}
#[rustfmt::skip]
fn cymbals() -> Vec<Take> {
    type Sound = (&'static str, &'static str, &'static [(&'static str, f32)]);
    const CRASHES: [Sound; 6] = [
        ("start", "CRASH button", &[]),
        ("small", "small and fast", &[("size", 0.4), ("tune", 4.), ("decay", 2600.), ("swell", 18.), ("lowcut", 500.), ("density", 0.7)]),
        ("dark", "large, dark, slow", &[("size", 1.), ("tune", -4.), ("color", -0.35), ("swell", 90.), ("noise", 0.05), ("decay", 6000.), ("lowcut", 150.)]),
        ("bright", "bright and noisy", &[("color", 0.6), ("noise", 0.5), ("bloom", 1.), ("swell", 25.), ("lowcut", 700.), ("spread", 0.7)]),
        ("driven", "heavy saturation", &[("drive", 18.), ("bloom", 0.6), ("decay", 3000.), ("spread", 0.4)]),
        ("china", "sparse, irregular, short", &[("density", 0.35), ("size", 0.55), ("tune", 2.), ("decay", 1500.), ("damp", 0.15), ("drive", 10.), ("swell", 12.), ("lowcut", 600.)]),
    ];
    const RIDES: [Sound; 6] = [
        ("start", "RIDE button", &[]),
        ("dry", "short, stick in front", &[("decay", 1300.), ("damp", 0.6), ("stick", 1.6), ("bloom", 0.1), ("lowcut", 700.)]),
        ("wash", "long wash behind the stick", &[("bloom", 0.5), ("density", 0.9), ("decay", 4500.), ("swell", 60.), ("spread", 0.6)]),
        ("ping", "high, few modes, bright", &[("size", 0.25), ("density", 0.2), ("tune", 5.), ("color", 0.5), ("bell", 0.4), ("lowcut", 900.)]),
        ("dark", "large and dark", &[("size", 0.9), ("tune", -3.), ("color", -0.4), ("bloom", 0.3), ("stick", 0.8), ("lowcut", 250.)]),
        ("techno", "thin, driven, for busy patterns", &[("lowcut", 2500.), ("drive", 12.), ("decay", 1800.), ("color", 0.3), ("bloom", 0.35), ("density", 0.7)]),
    ];
    use Articulation::Knob;
    let one = |velocity| vec![at(0., velocity, Knob)];
    let mut list = Vec::new();
    for (kind, kit, sounds) in [("crash", Kit::Crash, CRASHES), ("ride", Kit::Ride, RIDES)] {
        for (i, (title, about, changes)) in sounds.into_iter().enumerate() {
            list.push(Take { file: format!("{kind}-{}-{title}.wav", i + 1), about: about.into(), events: "one hit", p: preset(kit, changes), hits: one(1.) });
        }
    }
    const CRASH_RINGS: [Sound; 2] = [
        ("clang", "CRASH button, fixed carrier", &[("ring", 0.5), ("ringhz", 620.)]),
        ("fall", "CRASH button, carrier falls three octaves", &[("ring", 0.8), ("ringhz", 300.), ("ringsweep", 36.), ("ringfall", 700.)]),
    ];
    const RIDE_RINGS: [Sound; 2] = [
        ("bell", "RIDE button, high carrier", &[("ring", 0.4), ("ringhz", 2100.)]),
        ("own", "RIDE button modulates itself", &[("ring", 0.7), ("ringown", 1.)]),
    ];
    for (kind, kit, sounds) in [("crash", Kit::Crash, CRASH_RINGS), ("ride", Kit::Ride, RIDE_RINGS)] {
        for (title, about, changes) in sounds {
            list.push(Take { file: format!("{kind}-ring-{title}.wav"), about: about.into(), events: "one hit", p: preset(kit, changes), hits: one(1.) });
        }
    }
    for bloom in [0., 0.25, 0.5, 0.75, 1.] {
        list.push(Take { file: format!("bloom-{bloom:.2}.wav"), about: "CRASH button, bloom series".into(), events: "one hit", p: preset(Kit::Crash, &[("bloom", bloom)]), hits: one(1.) });
    }
    for velocity in [0.2, 0.5, 0.8, 1.] {
        list.push(Take { file: format!("velocity-{velocity:.1}.wav"), about: format!("CRASH button at velocity {velocity}"), events: "one hit", p: preset(Kit::Crash, &[]), hits: one(velocity) });
    }
    list.push(Take { file: "crash-roll-choke.wav".into(), about: "growing roll, then a hand on the edge".into(), events: "33 sixteenths at 122 BPM, velocity 0.12 to 1; note 44 at velocity 0.01 one second later", p: preset(Kit::Crash, &[]), hits: roll() });
    list.push(Take { file: "ride-pattern.wav".into(), about: "two bars of eighths at 122 BPM".into(), events: "note 53 (bell) on every fourth eighth, knob hits elsewhere", p: preset(Kit::Ride, &[]), hits: ride_pattern() });
    list
}

fn audition(cymbal: bool, dir: &Path, rate: u32) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut index = File::create_new(dir.join("INDEX.md"))
        .map_err(|e| format!("{}: {e}", dir.join("INDEX.md").display()))?;
    let mut text = format!(
        "# Phosphor Metal audition: {}\n\n\
         Stereo 32-bit float WAV, {rate} Hz, seed {SEED}. Options show the difference from the \
         start preset.\nPeak and RMS are measurements, not a judgement of the sound.\n\n\
         | File | What it is | Events | Options | Peak dBFS | RMS dBFS | Length ms |\n\
         |---|---|---|---|---:|---:|---:|\n",
        if cymbal { "cymbals" } else { "hats" }
    );
    let list = if cymbal { cymbals() } else { hats() };
    for t in &list {
        let audio = render(&mut Voice::new(rate, SEED)?, &t.p, &t.hits, rate)?;
        save(&dir.join(&t.file), &audio, rate)?;
        let all = || audio.iter().flatten();
        let peak = all().fold(0f32, |m, v| m.max(v.abs()));
        let power = all().map(|v| v * v).sum::<f32>() / (2 * audio[0].len()) as f32;
        writeln!(
            text,
            "| {} | {} | {} | `{}` | {:.1} | {:.1} | {:.0} |",
            t.file,
            t.about,
            t.events,
            options(&t.p),
            20. * peak.log10(),
            10. * power.log10(),
            audio[0].len() as f32 * 1000. / rate as f32,
        )?;
    }
    let (bar, note) = if cymbal {
        (
            &ride_pattern()[..8],
            "The roll starts with the CRASH button.",
        )
    } else {
        (
            &pattern()[..16],
            "Single hits use velocity 1, both closing hits 0.8.",
        )
    };
    let bar: Vec<_> = bar.iter().map(|h| h.velocity.to_string()).collect();
    writeln!(
        text,
        "\nPattern velocities, one bar, played twice: {}.\n{note}\n\nStart values:\n",
        bar.join(" ")
    )?;
    for s in SPECS {
        writeln!(text, "- `{}` {}", s.id, s.start)?;
    }
    index.write_all(text.as_bytes())?;
    println!("{} files in {}", list.len(), dir.display());
    Ok(())
}

/// Time the engine on one core. A share of 100 % is the edge of real time.
fn bench() -> Result<()> {
    let kit = |kit, changes: &[(&str, f32)]| preset(kit, changes);
    let full: &[(&str, f32)] = &[
        ("size", 1.),
        ("density", 1.),
        ("bloom", 1.),
        ("decay", 8000.),
        ("quality", 2.),
    ];
    let mut effects = full.to_vec();
    effects.extend([("room", 1.), ("crush", 0.5), ("highcut", 9000.)]);
    let mut cross = kit(
        Kit::Hat,
        &[("pedal", 1.), ("decay", 8000.), ("quality", 2.)],
    );
    let hat = cross;
    cross.model = Model::Cross;
    let mut recording = hat;
    recording.model = Model::Wav;
    let ring = |mut p: Params| {
        (p.ring, p.ringsweep, p.ringown) = (0.8, 24., 0.5);
        p
    };
    let cases = [
        ("PLATE, 150 modes, quality 2", kit(Kit::Crash, full), false),
        (
            "the same with crush, high cut and room",
            kit(Kit::Crash, &effects),
            false,
        ),
        (
            "the same while every control moves",
            kit(Kit::Crash, &effects),
            true,
        ),
        ("808, quality 2", hat, false),
        ("CROSS, quality 2", cross, false),
        ("808 with RING, quality 2", ring(hat), false),
        (
            "PLATE with RING, quality 2",
            ring(kit(Kit::Crash, full)),
            false,
        ),
        ("WAV, eight hits at once, quality 2", recording, false),
    ];
    let wave = |hz: f32| (0..RATE * 8).map(|i| (i as f32 * hz).sin()).collect();
    let wave = [wave(0.3), wave(0.4)];
    println!("Stereo, {RATE} Hz, blocks of 128 samples, median of 7 runs");
    for (about, p, moving) in cases {
        let mut times = Vec::new();
        for _ in 0..7 {
            let mut voice = Voice::new(RATE, SEED)?;
            if p.model == Model::Wav {
                voice.load(&wave, RATE)?;
                for _ in 0..7 {
                    voice.hit(&p, 1., Articulation::Open)?;
                }
            }
            voice.hit(&p, 1., Articulation::Open)?;
            let (mut l, mut r) = ([0.; 128], [0.; 128]);
            let blocks = RATE as usize * 4 / 128;
            let start = std::time::Instant::now();
            for i in 0..blocks {
                if moving {
                    let mut p = p;
                    p.size = (i % 50) as f32 / 50.;
                    p.lowcut = 100. + 100. * (i % 30) as f32;
                    voice.control(&p, 0.)?;
                }
                voice.render(&mut l, &mut r);
                std::hint::black_box((&l, &r));
            }
            let audio = (blocks * 128) as f64 / RATE as f64;
            times.push(100. * start.elapsed().as_secs_f64() / audio);
        }
        times.sort_by(f64::total_cmp);
        println!("{:5.2} % of one core  {about}", times[3]);
    }
    Ok(())
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_default();
    if matches!(cmd.as_str(), "" | "-h" | "--help") {
        println!("{}", help());
        return Ok(());
    }
    let mut cymbal = false;
    let synth = match cmd.as_str() {
        "bench" => return bench(),
        "synth" => true,
        "audition" => match args.next().as_deref() {
            Some("hats") => false,
            Some("cymbals") => {
                cymbal = true;
                false
            }
            _ => return Err("audition needs a set: hats or cymbals".into()),
        },
        _ => return Err(help().into()),
    };
    let mut out = PathBuf::from(if synth { "metal.wav" } else { "audition" });
    let mut recording = None;
    let (mut p, mut velocity, mut seed, mut rate) = (Params::default(), 1f32, SEED, RATE);
    while let Some(key) = args.next() {
        let v = args.next().ok_or(format!("missing value for {key}"))?;
        match key.as_str() {
            "-o" => out = v.into(),
            "--rate" => rate = v.parse()?,
            "--velocity" if synth => velocity = v.parse()?,
            "--seed" if synth => seed = v.parse()?,
            "--kit" if synth => p.apply(match v.to_lowercase().as_str() {
                "hat" => Kit::Hat,
                "ride" => Kit::Ride,
                "crash" => Kit::Crash,
                _ => return Err("kit must be hat, ride or crash".into()),
            }),
            "--wav" if synth => {
                let file = std::fs::read(&v).map_err(|e| format!("{v}: {e}"))?;
                if file.len() > 16 << 20 {
                    return Err(format!("{v}: larger than 16 MiB").into());
                }
                let audio = phosphor_core::read_stereo(&file[..]);
                recording = Some(audio.map_err(|e| format!("{v}: {e}"))?);
                p.model = Model::Wav;
            }
            "--model" if synth => {
                let v = v.to_lowercase();
                p.model = Model::ALL
                    .into_iter()
                    .find(|&m| name(m) == v)
                    .ok_or("model must be 808, cross, plate or wav")?;
            }
            _ => {
                let id = key.strip_prefix("--").filter(|_| synth).unwrap_or("");
                let v = v.to_lowercase();
                let number = v
                    .trim_end_matches("ms")
                    .trim_end_matches("db")
                    .trim_end_matches("hz")
                    .trim_end_matches("st");
                if p.get(id).is_none() {
                    return Err(format!("unknown option {key}").into());
                }
                p.set(id, number.parse().map_err(|e| format!("{key} {v}: {e}"))?);
            }
        }
    }
    if !synth {
        return audition(cymbal, &out, rate);
    }
    let hits = [at(0., velocity, Articulation::Knob)];
    let mut voice = Voice::new(rate, seed)?;
    if let Some((channels, from)) = &recording {
        voice.load(channels, *from)?;
    } else if p.model == Model::Wav {
        return Err("the wav model needs a recording: --wav FILE".into());
    }
    let audio = render(&mut voice, &p, &hits, rate)?;
    save(&out, &audio, rate)?;
    println!(
        "{}  {:.0} ms",
        out.display(),
        audio[0].len() as f32 * 1000. / rate as f32
    );
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("metal: {e}");
        std::process::exit(1)
    }
}
