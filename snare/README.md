# Phosphor Snare

A monophonic snare drum synthesizer for macOS, the companion of [Phosphor Kick](../docs/KICK.md) in [Phosphor Drums](../README.md). Play it as a VST3 instrument or render one-shots from the command line. Both use the same Rust engine, and both plug-ins work side by side in one project.

![Phosphor Snare with the three envelopes](plugin/Preview.png)

**[VST3 guide in Russian](plugin/README.md)** · **[CLI reference in Russian](docs/CLI.ru.md)** · **[Vol. 1 presets](presets/Vol1)**

## Play a snare

1. Build the plug-in below or download the **Phosphor-Snare-macOS-arm64** artifact from a successful CI run.
2. Copy `Phosphor Snare.vst3` into `~/Library/Audio/Plug-Ins/VST3/` and rescan plug-ins in your host.
3. Put **glad2os → Phosphor Snare** on a MIDI track. Play any note or click **Trigger**. Start with **Start**, **Parlour**, **Squelch**, **Girder**, **Membrane** or **Tin**.

The plug-in targets Apple Silicon and macOS 13 or later. Builds are ad-hoc signed and have no Apple notarization.

## Three layers

| Layer | What it is |
|---|---|
| **CRACK** | The stick: a noise burst with a short falling chirp, or the first 24 ms of your WAV |
| **SKIN** | The drum body in one of four models: `909` two triangles, `SKIN` six membrane modes, `808` two sines, `FM` one modulated carrier |
| **WIRES** | Stereo band noise, or up to 1 s of your WAV |

**Rattle** sets what moves the wires. At 0 they follow their own envelope. At 1 the skin drives them, so tuning, strike and damping change the noise as well.

The models borrow the building blocks of classic machines. They are not emulations.

## Shape the sound

- Drag the squares on **ENV** for ring, decay and layer levels, and on **SPECTRUM** for the wires band.
- Open **WAVE** and click **CRACK** or **WIRES** to load a WAV. You can also drop a file on the editor: it goes to WIRES, or to CRACK when dropped on a CRACK control. Projects and presets embed the files, up to 16 MiB each.
- Click a value to type it. **Tune** also takes notes: `185 Hz`, `M57` or `A2`. The editor uses middle C = C3.
- **S** buttons solo a layer while you listen. Solo is never saved or exported.
- The padlock next to a layer protects its dials from **Randomize**. Right-click a dial or a model button to protect just that one.
- **Drag WAV** and **Export WAV** write stereo 32-bit float at the project rate. They match the first hit after a reset.

![The wires band over the skin spectrum](plugin/Spectrum.png)

## Vol. 1 · 24 presets

Click **Folder** or drop the [Vol1](presets/Vol1) folder onto the editor, then browse with the arrows. The default folder is `~/Music/Phosphor Snare/Presets/`. All sounds are synthetic.

| Group | Presets |
|---|---|
| House | Corner Store, Warm Tape, Garage Door, Sunday Clap |
| Acid | Silver Box, Resin, Bassline Bite, Tweaker |
| Techno | Loading Bay, Concrete, Strobe, Foundry |
| Deep and minimal | Paper Cut, Low Ceiling, Pebble, Fog Lamp |
| Electro and breaks | Short Circuit, Crate Break, Rim Runner, Subway Roll |
| Experimental | Glass Jaw, Static Bloom, Tin Rain, Trap Door |

`target/snare-vst/Inspect --bank NEW_DIR` recreates the bank from [Bank.h](plugin/Bank.h) and renders a WAV of every sound.

## Build and test

The tools are the same as for Phosphor Kick: Rust stable (1.87+), Xcode Command Line Tools, CMake 3.22+, Ninja and Git. From the repository root run

```sh
./snare/plugin/build.sh
```

It builds, signs and tests the bundle and writes `dist/Phosphor Snare.vst3`. Your installed copy stays untouched. Pass the path of a built `Phosphor Kick.vst3` to test both plug-ins in one host.

```sh
cargo test --release -p snare --all-features
```

## Render without a DAW

```sh
cargo build --locked --release -p snare
./target/release/snare synth --model 808 --tune 178 --rattle 0.6 -o snare.wav
```

See the [CLI reference](docs/CLI.ru.md) for every option. Credits and licences are listed in the [main README](../README.md#source-and-credits).
