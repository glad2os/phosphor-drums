use hound::{SampleFormat, WavSpec, WavWriter};
use snare::{Model, Params, SPECS, Voice};
use std::{
    error::Error,
    fmt::Write as _,
    fs::File,
    io::{BufReader, BufWriter, Write as _},
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

const RATE: u32 = 48000;
const SEED: u64 = 1;
const HELP: &str = "snare synth [OPTIONS] [-o snare.wav]
snare audition [-o DIRECTORY] [--rate 48000]
Output is stereo 32-bit float WAV. Existing files are protected.
Options:
  --model 909|skin|808|fm (default 909)
  --velocity 0..1 (default 1) --seed INTEGER (default 1)
  --rate 8000..384000 (default 48000)
  --crack-wav FILE.wav (first 24 ms replace the synthetic crack)
  --wires-wav FILE.wav (up to 1 s replaces the wire noise)";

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
        Model::M909 => "909",
        Model::Skin => "skin",
        Model::M808 => "808",
        Model::Fm => "fm",
    }
}

/// A sequence of (seconds, velocity) hits.
type Hits = Vec<(f64, f32)>;

fn render(voice: &mut Voice, p: &Params, hits: &Hits, rate: u32) -> Result<[Vec<f32>; 2]> {
    let mut out = [Vec::new(), Vec::new()];
    for (i, &(_, velocity)) in hits.iter().enumerate() {
        let left = voice.hit(p, velocity)?;
        let start = out[0].len();
        let end = hits.get(i + 1).map_or(start + left, |&(next, _)| {
            (next * rate as f64).round() as usize
        });
        let [l, r] = &mut out;
        l.resize(end, 0.);
        r.resize(end, 0.);
        voice.render(&mut l[start..], &mut r[start..]);
    }
    Ok(out)
}
fn read(path: &str) -> Result<(Vec<f32>, u32)> {
    let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    phosphor_core::read_mono(BufReader::new(file)).map_err(|e| format!("{path}: {e}").into())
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

fn preset(model: Model, changes: &[(&str, f32)]) -> Params {
    let mut p = Params {
        model,
        ..Default::default()
    };
    for &(id, v) in changes {
        assert!(p.set(id, v), "unknown control {id}");
    }
    p
}
/// Options that differ from the start preset, in `snare synth` syntax.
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
    about: &'static str,
    p: Params,
    hits: Hits,
}
/// Two bars of sixteenths at 125 BPM: accents on 2 and 4, ghost notes between them.
fn roll() -> Hits {
    const BAR: [f32; 16] = [
        0.25, 0.15, 0.3, 0.2, 1., 0.2, 0.35, 0.15, 0.3, 0.2, 0.4, 0.2, 0.95, 0.3, 0.5, 0.7,
    ];
    (0..32)
        .map(|i| (i as f64 * 60. / 125. / 4., BAR[i % 16]))
        .collect()
}
#[rustfmt::skip]
fn takes() -> Vec<Take> {
    type Sound = (&'static str, &'static str, &'static [(&'static str, f32)]);
    const M909: [Sound; 6] = [
        ("start", "start preset", &[]),
        ("tight", "short, dry, high", &[("tune", 215.), ("ring", 90.), ("decay", 95.), ("tight", 0.7), ("color", 4500.), ("drive", 7.)]),
        ("long-wires", "long bright wires", &[("ring", 170.), ("decay", 420.), ("wires", 1.1), ("color", 4200.), ("air", 0.6), ("spread", 0.5)]),
        ("low", "low body, dark wires", &[("tune", 140.), ("drop", 10.), ("fall", 40.), ("ring", 260.), ("color", 1700.), ("air", 0.1), ("wires", 0.6)]),
        ("noise", "mostly wires and crack", &[("strike", 0.1), ("ring", 60.), ("crack", 1.2), ("wires", 1.5), ("decay", 240.), ("width", 4.5), ("rattle", 0.)]),
        ("driven", "heavy saturation", &[("tune", 170.), ("drive", 18.), ("bias", 0.35), ("grit", 14.), ("decay", 220.), ("rattle", 0.5)]),
    ];
    const SKIN: [Sound; 6] = [
        ("start", "start preset with the SKIN model", &[]),
        ("centre", "centre strike, short", &[("strike", 0.), ("tone", 1.), ("damp", 0.6), ("ring", 160.), ("rattle", 0.6)]),
        ("edge", "edge strike, open ring", &[("strike", 0.9), ("tone", 1.), ("damp", 0.15), ("ring", 420.), ("drop", 3.), ("rattle", 0.5)]),
        ("high", "high tuning, tight wires", &[("tune", 310.), ("drop", 4.), ("ring", 180.), ("tone", 0.8), ("tight", 0.75), ("decay", 120.), ("color", 5200.)]),
        ("loose", "low tuning, loose driven wires", &[("tune", 145.), ("ring", 380.), ("tight", 0.05), ("rattle", 1.), ("decay", 320.), ("color", 2400.), ("spread", 0.5)]),
        ("driven", "harmonic modes, heavy saturation", &[("tone", 0.), ("strike", 0.6), ("drive", 18.), ("grit", 12.), ("ring", 220.), ("rattle", 0.7)]),
    ];
    const M808: [Sound; 6] = [
        ("start", "start preset with the 808 model", &[]),
        ("short", "short and bright", &[("tune", 200.), ("ring", 80.), ("decay", 110.), ("color", 4800.), ("strike", 0.6)]),
        ("round", "round body, few wires", &[("tune", 165.), ("ring", 300.), ("drop", 3.), ("wires", 0.35), ("crack", 0.3)]),
        ("snappy", "wires in front", &[("wires", 1.4), ("decay", 260.), ("rattle", 0.), ("air", 0.6), ("ring", 100.)]),
        ("room", "medium room", &[("room", 0.5), ("ring", 160.)]),
        ("driven", "heavy saturation", &[("drive", 20.), ("bias", 0.4), ("grit", 10.), ("ring", 200.), ("rattle", 0.6)]),
    ];
    const FM: [Sound; 6] = [
        ("start", "start preset with the FM model", &[]),
        ("metal", "high index, inharmonic", &[("tone", 0.83), ("strike", 0.9), ("damp", 0.2), ("ring", 240.)]),
        ("knock", "fast index decay", &[("tone", 0.4), ("strike", 1.), ("damp", 1.), ("ring", 120.), ("tight", 0.7)]),
        ("deep", "low tuning, slow drop", &[("tune", 120.), ("drop", 12.), ("fall", 60.), ("strike", 0.4), ("ring", 280.)]),
        ("gated", "room cut by the gate", &[("room", 0.9), ("gate", 140.), ("wires", 1.1), ("decay", 300.)]),
        ("driven", "heavy saturation", &[("drive", 18.), ("strike", 0.7), ("grit", 12.), ("rattle", 0.7)]),
    ];
    let one = || vec![(0., 1.)];
    let mut list = Vec::new();
    for (model, sounds) in [(Model::M909, M909), (Model::Skin, SKIN), (Model::M808, M808), (Model::Fm, FM)] {
        let m = name(model);
        for (i, (title, about, changes)) in sounds.into_iter().enumerate() {
            list.push(Take { file: format!("{m}-sound-{}-{title}.wav", i + 1), about, p: preset(model, changes), hits: one() });
        }
        for v in [0., 0.25, 0.5, 0.75, 1.] {
            list.push(Take { file: format!("{m}-rattle-{v:.2}.wav"), about: "rattle series", p: preset(model, &[("rattle", v)]), hits: one() });
        }
        for v in [0.2, 0.5, 0.8, 1.] {
            list.push(Take { file: format!("{m}-velocity-{v:.1}.wav"), about: "velocity series", p: preset(model, &[]), hits: vec![(0., v)] });
        }
        for v in [0., 0.3] {
            list.push(Take { file: format!("{m}-roll-vary-{v:.1}.wav"), about: "sixteenths, 125 BPM, ghost notes", p: preset(model, &[("vary", v)]), hits: roll() });
        }
    }
    for v in [0.25, 0.5, 1.] {
        list.push(Take { file: format!("909-room-{v:.2}.wav"), about: "room series", p: preset(Model::M909, &[("room", v)]), hits: one() });
    }
    for v in [60., 150.] {
        list.push(Take { file: format!("909-room-gate-{v:.0}.wav"), about: "full room, gate series", p: preset(Model::M909, &[("room", 1.), ("gate", v)]), hits: one() });
    }
    list.push(Take { file: "909-roll-room.wav".into(), about: "sixteenths over a ringing room", p: preset(Model::M909, &[("room", 0.4)]), hits: roll() });
    list
}
fn audition(dir: &Path, rate: u32) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let list = takes();
    let index_path = dir.join("INDEX.md");
    let mut index =
        File::create_new(&index_path).map_err(|e| format!("{}: {e}", index_path.display()))?;
    let mut text = format!(
        "# Phosphor Snare audition\n\n{rate} Hz, stereo, 32-bit float, seed {SEED}. Options are for `snare synth`; controls not listed have the start values below.\n\nPeak and RMS are measured on the file, RMS over the first 200 ms.\n\n| File | What | Velocity | Options | Peak dBFS | RMS dBFS | ms |\n|---|---|---|---|---:|---:|---:|\n"
    );
    for t in &list {
        let audio = render(&mut Voice::new(rate, SEED)?, &t.p, &t.hits, rate)?;
        save(&dir.join(&t.file), &audio, rate)?;
        let peak = audio.iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
        let n = audio[0].len().min(rate as usize / 5);
        let power: f32 = audio.iter().flat_map(|c| &c[..n]).map(|v| v * v).sum();
        let velocity = match t.hits.as_slice() {
            [(_, v)] => v.to_string(),
            _ => "pattern".into(),
        };
        writeln!(
            text,
            "| {} | {} | {velocity} | `{}` | {:.1} | {:.1} | {:.0} |",
            t.file,
            t.about,
            options(&t.p),
            20. * peak.log10(),
            10. * (power / (2 * n) as f32).log10(),
            audio[0].len() as f32 * 1000. / rate as f32,
        )?;
    }
    text += "\nRoll pattern, one bar of velocities, played twice: ";
    let bar: Vec<_> = roll()[..16].iter().map(|h| h.1.to_string()).collect();
    writeln!(text, "{}.\n\nStart values:\n", bar.join(" "))?;
    for s in SPECS {
        writeln!(text, "- `{}` {}", s.id, s.start)?;
    }
    index.write_all(text.as_bytes())?;
    println!("{} files in {}", list.len(), dir.display());
    Ok(())
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_default();
    if matches!(cmd.as_str(), "" | "-h" | "--help") {
        println!("{}", help());
        return Ok(());
    }
    let synth = match cmd.as_str() {
        "synth" => true,
        "audition" => false,
        _ => return Err(help().into()),
    };
    let mut out = PathBuf::from(if synth { "snare.wav" } else { "audition" });
    let (mut p, mut velocity, mut seed, mut rate) = (Params::default(), 1f32, SEED, RATE);
    let (mut crack, mut wires) = (None, None);
    while let Some(key) = args.next() {
        let v = args.next().ok_or(format!("missing value for {key}"))?;
        match key.as_str() {
            "-o" => out = v.into(),
            "--rate" => rate = v.parse()?,
            "--crack-wav" if synth => crack = Some(read(&v)?),
            "--wires-wav" if synth => wires = Some(read(&v)?),
            "--velocity" if synth => velocity = v.parse()?,
            "--seed" if synth => seed = v.parse()?,
            "--model" if synth => {
                let v = v.to_lowercase();
                p.model = Model::ALL
                    .into_iter()
                    .find(|&m| name(m) == v)
                    .ok_or("model must be 909, skin, 808 or fm")?;
            }
            _ => {
                let id = key.strip_prefix("--").filter(|_| synth).unwrap_or("");
                let number = v
                    .trim_end_matches("ms")
                    .trim_end_matches("db")
                    .trim_end_matches("hz");
                if p.get(id).is_none() {
                    return Err(format!("unknown option {key}").into());
                }
                p.set(id, number.parse().map_err(|e| format!("{key} {v}: {e}"))?);
            }
        }
    }
    if !synth {
        return audition(&out, rate);
    }
    let mut voice = Voice::new(rate, seed)?;
    if let Some((x, from)) = &crack {
        voice.set_crack(x, *from)?;
    }
    if let Some((x, from)) = &wires {
        voice.set_wires(x, *from)?;
    }
    let audio = render(&mut voice, &p, &vec![(0., velocity)], rate)?;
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
        eprintln!("snare: {e}");
        std::process::exit(1)
    }
}
