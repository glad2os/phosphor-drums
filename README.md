# Phosphor Drums

[![CI](https://github.com/glad2os/phosphor-drums/actions/workflows/ci.yml/badge.svg)](https://github.com/glad2os/phosphor-drums/actions/workflows/ci.yml)

Drum synthesizers for macOS with a phosphor LCD look. Each instrument is a separate VST3 plug-in with its own command line tool, and all of them share one Rust DSP core.

| | [Phosphor Kick](docs/KICK.md) | [Phosphor Snare](snare/README.md) |
|---|---|---|
| | ![Phosphor Kick](plugin/Preview.png) | ![Phosphor Snare](snare/plugin/Preview.png) |
| Sound | Pitch sweep over a sine or a wavetable from your WAV, two-band drive, rumble | Stick, body in four models and stereo wires, room and gate |
| Presets | 6 factory, [24 in Vol. 1](presets/Vol1) | 6 factory, [24 in Vol. 1](snare/presets/Vol1) |
| Guides in Russian | [VST3](plugin/README.md) · [CLI](docs/CLI.ru.md) | [VST3](snare/plugin/README.md) · [CLI](snare/docs/CLI.ru.md) |

## Install

1. Build the plug-ins below, or open a successful [CI run](https://github.com/glad2os/phosphor-drums/actions/workflows/ci.yml) and download **Phosphor-Kick-macOS-arm64** and **Phosphor-Snare-macOS-arm64**.
2. Copy the `.vst3` bundles you need into `~/Library/Audio/Plug-Ins/VST3/` and rescan plug-ins in your host. Neither plug-in needs the other.

The plug-ins target Apple Silicon and macOS 13 or later. Builds are ad-hoc signed for development and have no Apple notarization, so macOS may block downloaded builds.

## Build

Install Rust stable (1.87+), Xcode Command Line Tools, CMake 3.22+, Ninja and Git. From the repository root run

```sh
./plugin/build.sh
./snare/plugin/build.sh "dist/Phosphor Kick.vst3"
```

Each script builds, signs and tests one plug-in and writes it to `dist`. Installed copies stay untouched. The optional argument of the second script tests both plug-ins in one host.

The command line tools need Rust only:

```sh
cargo build --workspace --locked --release
./target/release/kick synth -o kick.wav
./target/release/snare synth -o snare.wav
```

## Tests

```sh
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked --all-features
```

## Repository

| Path | Contents |
|---|---|
| [core](core) | Shared DSP and WAV helpers |
| [src](src), [plugin](plugin), [presets](presets) | Phosphor Kick |
| [snare](snare) | Phosphor Snare |

## Source and credits

The DSP lives in [core](core), [src](src) and [snare/src](snare/src), the JUCE wrappers in [plugin](plugin) and [snare/plugin](snare/plugin). The LCD artwork and bitmap glyphs come from [comfyui-phosphor-lcd](https://github.com/glad2os/comfyui-phosphor-lcd). See [the original license](plugin/Phosphor-LICENSE), [JUCE licensing](https://github.com/juce-framework/JUCE/blob/8.0.6/LICENSE.md) and [hound](https://github.com/ruuda/hound). No separate license has been assigned to the original project code.
