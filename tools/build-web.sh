#!/bin/sh
# Builds the browser player into web/pkg. Needs the wasm32-unknown-unknown
# target and wasm-bindgen-cli at the same version as the wasm-bindgen crate.
set -e
cd "$(dirname "$0")/.."
cargo build -p noir_player --lib --target wasm32-unknown-unknown --release
wasm-bindgen --target web --no-typescript --out-dir web/pkg \
  target/wasm32-unknown-unknown/release/noir_player.wasm
