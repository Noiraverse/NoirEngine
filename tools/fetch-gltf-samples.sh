#!/bin/sh
# Downloads the Khronos glTF sample models the exam's assets.gltf item
# loads, into target/gltf-samples. Each model keeps its own license; see
# https://github.com/KhronosGroup/glTF-Sample-Assets for credits.
set -e
cd "$(dirname "$0")/.."
base=https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models
out=target/gltf-samples
mkdir -p "$out"
# Downloads to a .part file first, so a download cut short is tried again.
get() {
  [ -f "$2" ] && return
  curl -fsSL "$1" -o "$2.part"
  mv "$2.part" "$2"
}
for m in Box BoxTextured Duck CesiumMan Fox BrainStem DamagedHelmet; do
  get "$base/$m/glTF-Binary/$m.glb" "$out/$m.glb"
done
# A Draco-compressed box, which must fail with a clear error.
mkdir -p "$out/draco"
for f in Box.gltf Box.bin; do
  get "$base/Box/glTF-Draco/$f" "$out/draco/$f"
done
ls -l "$out" "$out/draco"
