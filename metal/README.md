# Phosphor Metal

A hi-hat, ride and crash synthesizer for macOS, the third instrument of [Phosphor Drums](../README.md) next to [Phosphor Kick](../docs/KICK.md) and [Phosphor Snare](../snare/README.md). Play it as a VST3 instrument or render one-shots from the command line. Both use the same Rust engine, and all plug-ins work side by side in one project.

![Phosphor Metal with a crash on the spectrogram](plugin/Preview.png)

**[VST3 guide in Russian](plugin/README.md)** · **[CLI reference in Russian](docs/CLI.ru.md)** · **[Vol. 1 presets](presets/Vol1)**

## Play a cymbal

1. Build the plug-in below or download the **Phosphor-Metal-macOS-arm64** artifact from a successful CI run.
2. Copy `Phosphor Metal.vst3` into `~/Library/Audio/Plug-Ins/VST3/` and rescan plug-ins in your host.
3. Put **glad2os → Phosphor Metal** on a MIDI track and play the notes below, or click **Trigger**. **HAT**, **RIDE** and **CRASH** set a starting point for each kind of cymbal.

| Note | Hit |
|---|---|
| 42 | Closed hat |
| 44 | Pedal chick, without the stick |
| 46 | Open hat |
| 53 | Bell |
| Any other | Openness from the **Pedal** control |

Notes 42 and 44 choke a ringing open hat, and so does the foot controller (CC4). This works inside one instance of the plug-in.

The plug-in targets Apple Silicon and macOS 13 or later. Builds are ad-hoc signed and have no Apple notarization.

## Four sources

| Model | What it is |
|---|---|
| **808** | Six square oscillators through two band filters |
| **CROSS** | Three pairs of oscillators, multiplied inside each pair |
| **PLATE** | 24 to 150 decaying modes of a metal plate |
| **WAV** | Your recording, up to 8 s and 16 MiB, in stereo |

All models share the pedal, the noise and stick layers, bloom, drive, filters, room and ring modulation. The 808 model borrows a building block of the classic machine and is not an emulation.

## Shape the sound

- **Pedal** damps the sound instead of turning it down: closing it chokes the ringing tail without a jump.
- **Bloom** lets the top of a cymbal open after the hit. Hard hits bloom more.
- **SPECTRO** shows time and frequency. Drag the square for swell and bloom, the dashed line for the low cut, and the empty field for the decay.
- **RING** multiplies the metal by a carrier and adds new tones below it. Turn **Low cut** down to hear them.
- Click **WAV** or drop a file on the editor to play your own recording. Projects and presets embed it.
- Right-click a dial, a model button or the pedal to protect it from **Randomize**.
- **Drag WAV** and **Export WAV** write stereo 32-bit float at the project rate. They match the first hit after a reset.

![The WAVE tab](plugin/Wave.png)

## Vol. 1 · 24 presets

Click **Folder** or drop the [Vol1](presets/Vol1) folder onto the editor, then browse with the arrows. The default folder is `~/Music/Phosphor Metal/Presets/`. All sounds are synthetic. Every group has two hats, a ride and a crash.

| Group | Presets |
|---|---|
| House | Back Room, Offbeat Dust, Velvet Ride, Sunday Crash |
| Acid | Silver Tick, Squelch Hat, Rubber Ride, Acetone |
| Techno | Relay, Tunnel Open, Rolling Steel, Blast Door |
| Deep and minimal | Pin Drop, Soft Pedal, Low Orbit, Mist |
| Electro and breaks | Zapper, Loose Lid, Bell Runner, Trash Lid |
| Experimental | Growler, Bit Rain, Falling Gong, Self Portrait |

`target/metal-vst/Inspect --bank NEW_DIR` recreates the bank from [Bank.h](plugin/Bank.h) and renders a WAV of every sound.

## Build and test

The tools are the same as for Phosphor Kick: Rust stable (1.87+), Xcode Command Line Tools, CMake 3.22+, Ninja and Git. From the repository root run

```sh
./metal/plugin/build.sh
```

It builds, signs and tests the bundle and writes `dist/Phosphor Metal.vst3`. Your installed copy stays untouched. Pass the paths of the other built plug-ins to test all of them in one host.

```sh
cargo test --release -p metal --all-features
```

## Render without a DAW

```sh
cargo build --locked --release -p metal
./target/release/metal synth --kit crash --bloom 1 -o crash.wav
```

See the [CLI reference](docs/CLI.ru.md) for every option. Credits and licences are listed in the [main README](../README.md#source-and-credits).
