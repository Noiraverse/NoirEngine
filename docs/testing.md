# Checking the engine's code

`cargo test --workspace` and `noir exam` run in CI on every commit. This page covers the slower checks, which you run by hand after changing a file loader, the random number generator or unsafe code. They need nightly Rust. GitHub also runs the fuzzers every Monday.

## Fuzzing

The fuzzers change good files at random, millions of times, and watch for a crash, a hang or runaway memory. A damaged file should give an error and never end the game.

```sh
rustup toolchain install nightly
cargo install cargo-fuzz
tools/fuzz.sh            # every target, a minute each
tools/fuzz.sh model 600  # one target, ten minutes
```

This works on Linux and macOS. The targets are in `fuzz/fuzz_targets`:

| Target | What it feeds in | What must hold |
| --- | --- | --- |
| `scene` | scenes and saves | a world that loads can be saved, loads back with the same state hash, and runs |
| `levels` | several scenes: one to play, and others it switches to and spawns as prefabs | a refused file leaves the game as it was, and a save made afterwards loads back the same |
| `replay` | replays and key bindings | a replay reads back the same after it's written out |
| `model` | glTF and GLB models | every triangle, texture and joint a model names exists |
| `image` | PNG and JPEG images | the pixels match the size the file gives |
| `sound` | WAV and Ogg sounds | it decodes or gives an error |

The weekly run gives each target 15 minutes. It's the Fuzz workflow on the repository's Actions page, and it doesn't affect CI. When it fails, the run's `crash-TARGET` download holds the file that broke something. On your own machine that file is kept in `fuzz/artifacts/TARGET`. Run it again with `cargo +nightly fuzz run TARGET FILE`, fix the loader, and add a normal test with the smallest file or text that shows the bug.

## Noira's own compiler

[Noira's own compiler](https://github.com/kynthesis/Noira) turns a game's rules into a library with machine code, and `noir` loads that. NoirEngine downloads the one version it was tested with, checks that it is exactly that file, and keeps it in Noi's folder, `%LOCALAPPDATA%\noi` or `~/.noi`. `crates/noir_rules/noira.txt` names that version and the SHA-256 of its five files. To try another one, 0.1.0 or later, set the environment variable `NOIRA_COMPILER` to its path.

The `noira` crate, which reads the rules line by line, is still there to compare with. `NOIRA_COMPILER=crate` turns it on. Both must end with the same state hash and stop with the same mistakes, so after a change to `crates/noir_rules`, run its tests both ways:

```sh
cargo test -p noir_cli noira
NOIRA_COMPILER=crate cargo test -p noir_cli noira
```

`noir export` puts that library inside a game for this computer, which stays one file. When the game starts, it unpacks the library into a folder of its own in the system's folder for temporary files, and removes it at the end. On Linux and macOS it can remove it as soon as the library is open. The exam checks exported games against recordings, so run that both ways too:

```sh
cargo build --release -p noir_cli
target/release/noir exam --only scenes.noira
NOIRA_COMPILER=crate target/release/noir exam --only scenes.noira
```

Games for Android get two libraries, one for phones and one for the x86_64 emulator. They are in the APK, in `lib/arm64-v8a` and `lib/x86_64`, so Android installs them with the game and nothing is unpacked while it runs. That needs Noira 0.1.7 or later, because Android can't load the libraries of earlier ones. With an earlier one, they are exported through Rust. The Android workflow on GitHub plays the three example games in an emulator. To do the same on your computer, which needs the Android SDK and an emulator:

```sh
NOIR_ANDROID=noira target/release/noir exam --only platform.android
```

Games for the web get their rules as a second WebAssembly module, which works in the memory of the first. That needs Noira 0.1.20 or later, because rules from earlier ones can skip things there. With an earlier one, they are exported through Rust. Chrome and Edge open it since the summer of 2023; before that, they refused modules of this size. The Web workflow on GitHub plays the three example games in Chrome. To do the same, with Edge or Chrome and `wasm-bindgen-cli` installed:

```sh
NOIR_WEB=noira target/release/noir exam --only platform.web
```

The compiler that builds the rules also checks them. Before 0.1.11 it can't tell NoirEngine which components a game declares, so the `noira` crate reads those, and stops at anything in the file that is newer than the crate.

A library gets 256 MB of memory for the lists and texts that its rules make, and says so when that is full. In a browser that doesn't allow this much, it gets less, but at least 32 MB.

A library says which Noira made it, and NoirEngine refuses those from before 0.1.0. In them, a `near` loop could miss something that moved during the loop.

## Proofs

[Kani](https://model-checking.github.io/kani/) checks a rule for every possible input instead of trying some. It covers the random number generator: from any state, a saved generator carries on the same, a fraction is at least 0 and under 1, and a range never returns its upper bound.

```sh
cargo install --locked kani-verifier
cargo kani setup
cargo kani -p noir_core  # about 4 minutes
```

Kani is too slow for text, so saves and replays have tests that try every short case instead: all 4,369 texts of up to 3 awkward characters, and every checkpoint in replays of up to 20 frames.

## Memory safety

Nearly all of the engine is safe Rust. The exceptions are a few calls into Windows, Android and the web, and the allocator that counts memory for the exam. [Miri](https://github.com/rust-lang/miri) runs the allocator's test and stops at any misuse of memory. It can't run the system calls.

```sh
rustup +nightly component add miri
cargo +nightly miri test -p noir_cli --test alloc
```
