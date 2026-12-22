#!/bin/sh
# Builds the browser player into web/pkg. Needs the wasm32-unknown-unknown
# target and wasm-bindgen-cli at the same version as the wasm-bindgen crate.
set -e
cd "$(dirname "$0")/.."
cargo build -p noir_player --lib --target wasm32-unknown-unknown --release
# Cargo builds into CARGO_TARGET_DIR when it's set (JUDGE-6).
wasm-bindgen --target web --no-typescript --out-dir web/pkg \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/noir_player.wasm"
