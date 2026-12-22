#!/usr/bin/env bash
# The checks every commit must pass. Run from the repo root: bash scripts/gates.sh
# Stops at the first failure.
set -euo pipefail

exe=$([ "${OS:-}" = Windows_NT ] && echo .exe || true)
step() { echo "== $*"; }

step format
cargo fmt --all -- --check
step clippy
cargo clippy --workspace --all-targets -- -D warnings
step tests
cargo test --workspace -q
step web build
if ! rustup target list --installed | grep -q '^wasm32-unknown-unknown$'; then
    echo "the web target is missing; add it with: rustup target add wasm32-unknown-unknown" >&2
    exit 1
fi
cargo build -p noir_player --target wasm32-unknown-unknown --release -q
step release build
cargo build --release -q
step exam
./target/release/noir$exe exam > target/gates-exam.txt 2>&1 || true
grep '^Score' target/gates-exam.txt
# Only the two platform runs this machine can't do may fail, plus items not built yet.
if grep '^FAIL' target/gates-exam.txt | grep -v 'not built yet' | grep -vE 'platform\.(linux|macos)|core\.cross_os'; then
    echo "exam failures above; full output in target/gates-exam.txt" >&2
    exit 1
fi
step determinism
hash=$(./target/release/noir$exe run --headless --frames 600 --seed 42 2>&1 | grep '^hash' | cut -d' ' -f2)
if [ "$hash" != 7c8ce898c8ec7b13 ]; then
    echo "seed-42 hash is $hash, expected 7c8ce898c8ec7b13" >&2
    exit 1
fi
echo "all gates pass"
