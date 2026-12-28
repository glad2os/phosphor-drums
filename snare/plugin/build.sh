#!/bin/bash
# Build, sign and test the Phosphor Snare VST3.
# Usage: build.sh [PHOSPHOR_KICK.vst3], also tests both plug-ins in one host.
set -euo pipefail
kick="${1:-}"
if [ -n "$kick" ]; then
  kick="$(cd "$kick" && pwd)"
fi
cd "$(dirname "$0")/../.."
mkdir -p target/vendor
if [ ! -f target/vendor/JUCE/CMakeLists.txt ]; then
  git clone --depth 1 --branch 8.0.6 https://github.com/juce-framework/JUCE.git target/vendor/JUCE
fi
if [ "$(git -C target/vendor/JUCE rev-parse HEAD)" != "51a8a6d7aeae7326956d747737ccf1575e61e209" ]; then
  echo "Expected JUCE 8.0.6 in target/vendor/JUCE" >&2
  exit 1
fi
cargo build --locked --release -p snare --features vst
cmake -S snare/plugin -B target/snare-vst -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_DEPLOYMENT_TARGET=13.0
cmake --build target/snare-vst --parallel "${JOBS:-4}" --target PhosphorSnare_VST3 Check Inspect
bundle='target/snare-vst/PhosphorSnare_artefacts/Release/VST3/Phosphor Snare.vst3'
codesign --force --sign - "$bundle"
codesign --verify --strict --deep "$bundle"
target/snare-vst/Check_artefacts/Release/Check "$bundle" ${kick:+"$kick"}
target/snare-vst/Inspect
mkdir -p dist
ditto "$bundle" 'dist/Phosphor Snare.vst3'
