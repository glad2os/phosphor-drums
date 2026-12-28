#!/bin/bash
# Build, sign and test the Phosphor Metal VST3.
# Usage: build.sh [OTHER.vst3 ...], also tests it with the other plug-ins in one host.
set -euo pipefail
others=()
for path in "$@"; do
  others+=("$(cd "$path" && pwd)")
done
cd "$(dirname "$0")/../.."
mkdir -p target/vendor
if [ ! -f target/vendor/JUCE/CMakeLists.txt ]; then
  git clone --depth 1 --branch 8.0.6 https://github.com/juce-framework/JUCE.git target/vendor/JUCE
fi
if [ "$(git -C target/vendor/JUCE rev-parse HEAD)" != "51a8a6d7aeae7326956d747737ccf1575e61e209" ]; then
  echo "Expected JUCE 8.0.6 in target/vendor/JUCE" >&2
  exit 1
fi
cargo build --locked --release -p metal --features vst
cmake -S metal/plugin -B target/metal-vst -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_DEPLOYMENT_TARGET=13.0
cmake --build target/metal-vst --parallel "${JOBS:-4}" --target PhosphorMetal_VST3 Check Inspect
bundle='target/metal-vst/PhosphorMetal_artefacts/Release/VST3/Phosphor Metal.vst3'
codesign --force --sign - "$bundle"
codesign --verify --strict --deep "$bundle"
target/metal-vst/Check_artefacts/Release/Check "$bundle" ${others[@]+"${others[@]}"}
target/metal-vst/Inspect
mkdir -p dist
ditto "$bundle" 'dist/Phosphor Metal.vst3'
