#!/bin/sh
# Feeds damaged files to the engine's loaders and reports any that crash,
# hang or use too much memory. Needs Linux or macOS, nightly Rust and
# `cargo install cargo-fuzz`.
#
#   tools/fuzz.sh              every target for 60 seconds each
#   tools/fuzz.sh model 600    one target for 600 seconds
#
# A bad file is kept in fuzz/artifacts/TARGET. Run it again with
# `cargo +nightly fuzz run TARGET FILE`.
set -e
cd "$(dirname "$0")/.."
targets=${1:-scene levels replay model image sound}
secs=${2:-60}
seeds=fuzz/target/seeds

# Good files to start from: the games, the examples and the tests' own.
rm -rf "$seeds"
for t in scene levels replay model image sound; do mkdir -p "$seeds/$t" "fuzz/corpus/$t"; done
copy() {
  to=$1; shift
  for f in "$@"; do
    [ -f "$f" ] && cp "$f" "$seeds/$to/$(echo "$f" | tr / -)"
  done
}
copy scene games/*/*.scene examples/*/*.scene
# Every scene as the main one, then as the level and the prefab it loads.
for f in games/*/*.scene examples/*/*.scene examples/*/levels/*.scene; do
  [ -f "$f" ] && { cat "$f"; printf '\n%%%%\n'; cat examples/chase/main.scene; printf '\n%%%%\n'; cat "$f"; } \
    > "$seeds/levels/$(echo "$f" | tr / -)"
done
copy replay games/*/exam.replay
copy model examples/*/models/* crates/noir_render/tests/models/*
copy image docs/images/*.png examples/*/images/*
copy sound crates/noir_audio/tests/data/*

for t in $targets; do
  dict=
  [ -f "fuzz/$t.dict" ] && dict=-dict=fuzz/$t.dict
  [ "$t" = levels ] && dict=-dict=fuzz/scene.dict
  echo "== $t for $secs seconds"
  # A 10 KB file must load in 10 seconds and 1 GB.
  cargo +nightly fuzz run "$t" "fuzz/corpus/$t" "$seeds/$t" -- \
    -max_total_time="$secs" -timeout=10 -rss_limit_mb=1024 -malloc_limit_mb=1024 \
    -max_len=10000 -print_final_stats=1 $dict
done
