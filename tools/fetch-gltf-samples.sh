#!/bin/sh
# Downloads the Khronos glTF sample models the exam's assets.gltf item
# loads, into target/gltf-samples. Each model keeps its own license; see
# https://github.com/KhronosGroup/glTF-Sample-Assets for credits.
set -e
cd "$(dirname "$0")/.."
base=https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models
out=target/gltf-samples
mkdir -p "$out"
for m in Box BoxTextured Duck CesiumMan Fox BrainStem DamagedHelmet; do
  [ -f "$out/$m.glb" ] || curl -fsSL "$base/$m/glTF-Binary/$m.glb" -o "$out/$m.glb"
done
# A Draco-compressed box, which must fail with a clear error.
mkdir -p "$out/draco"
for f in Box.gltf Box.bin; do
  [ -f "$out/draco/$f" ] || curl -fsSL "$base/Box/glTF-Draco/$f" -o "$out/draco/$f"
done
ls -l "$out" "$out/draco"
