# Checking the engine's code

`cargo test --workspace` runs in CI on every commit. `noir exam` takes longer, so CI only runs it for pull requests, every Monday and when you start it by hand. Run it on your own computer before you push. This page covers the slower checks, which you run by hand after changing a file loader, the random number generator or unsafe code. They need nightly Rust. GitHub also runs the fuzzers every Monday.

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

[Noira's own compiler](https://github.com/Noiraverse/Noira) turns a game's rules into a library with machine code, and `noir` loads that. NoirEngine downloads the one version it was tested with, checks that it is exactly that file, and keeps it in Noi's folder, `%LOCALAPPDATA%\noi` or `~/.noi`. `crates/noir_rules/noira.txt` names that version and the SHA-256 of its files for Windows and Linux. To try another one, set the environment variable `NOIRA_COMPILER` to its path.

For games, NoirEngine only has the compiler build programs. What reads a game's rules, checks them and writes a program that plays them is `noirengine`, the framework for games. It is written in Noira too and is in `crates/noir_rules/rules`. `noir` carries those files. The first time it needs them, it has the compiler build them, which takes about half a second, and keeps the result next to the compiler as `noir-rules-...`. It builds a new one after every change to them. They still begin with `noira 1`, because the parts of the compiler that they are built with do. Add a new file there to the list in `crates/noir_rules/src/tool.rs` too. `lights.hlsl` is the shader of the 2D lights. Its first lines say how to make the two `.spv` files again after a change.

`cargo test -p noir_rules` tests `noirengine` by itself, in about a minute. The tests are in `crates/noir_rules/tests/noirengine` and compare what games print, and the mistakes that are found in broken ones, with the files in `tests/all`. The comment on top of `all.na` says what is in those. A changed message or hash fails them. After a change that you want, look at what the test printed and correct the file.

`crates/noir_rules/tests/alone` builds sample games without the Rust engine and plays their recordings, in a few seconds. Every state has to have the hash that the Rust engine wrote down. `odd` in there is a game with very small and large numbers, quotes, and things that come and go. `ways` has many things that look for a way through a map with uneven rows. `clocks` and `drift` have timers and tweens, and `views` has cameras, animations and texts that appear letter by letter. `rooms` goes from level to level and has prefabs inside prefabs, `fades` fades between levels, `menus` has buttons, sliders, lists and text fields, `keeps` has things with a `Saved`, `orbits` has 3D cameras that turn and walk, `heaps` has 3D physics, `strolls` has characters on stairs, slopes and lifts, `seekers` has characters that look for a way in 3D, `crews` has things that are attached to others, `sparks` has particles and animations by name, `hinges` has 3D joints, `bodies` has physics, and `sleeps` wakes piles of boxes that lie still. The recordings of `held` and of the games with physics have the states of the new engine: the Rust one makes a mistake in `held`, and its bodies move a little differently. With the path of the compiler in `NOIRA`, and an empty folder:

```sh
"$NOIRA" run crates/noir_rules/tests/alone/alone.na "$NOIRA" target/alone
```

The Rust tests also change sixteen games at random and play 100 of the results. That checks Noira's fast loops, which take eight things at a time. Do more of it before you move to another Noira, with that version's source next to this folder:

```sh
NOIRA_SOURCE=../Noira NOIR_RANDOM_GAMES=250 cargo test --release -p noir_rules games_do
```

This plays 1,000 random games twice, the second time with a Noira that has no fast loops, and both have to end in the same state. If they don't, it names the first game that differs and leaves its folder there.

After a change to `crates/noir_rules`, run its tests:

```sh
cargo test -p noir_rules
cargo test -p noir_cli noira
```

`noir export` puts that library into `main.rules`, next to a copy of `noir` that becomes the game (`crates/noir_rules/src/packed.rs`). A game with Rust code of its own is built with Cargo instead and has the library inside, and so does any game that a debug build of `noir` exports. When the game starts, it unpacks the library into a folder of its own in the system's folder for temporary files, and removes it at the end. On Linux and macOS it can remove it as soon as the library is open. The exam checks three exported games against recordings, and plays the others with `noir run`, so run that too:

```sh
cargo build --release -p noir_cli
target/release/noir exam --only scenes.noira
```

Games for Android get two libraries, one for phones and one for the x86_64 emulator. They are in the APK, in `lib/arm64-v8a` and `lib/x86_64`, so Android installs them with the game and nothing is unpacked while it runs. The Android workflow on GitHub plays three of the example games in an emulator. To do the same on your computer, which needs the Android SDK and an emulator:

```sh
NOIR_ANDROID=noira target/release/noir exam --only platform.android
```

Games for the web get their rules as a second WebAssembly module, which works in the memory of the first. Chrome and Edge open it since the summer of 2023; before that, they refused modules of this size. The Web workflow on GitHub plays all eleven sample games in Chrome, once with a player built for each game and once with the ready-made one of a release. To do the same, with Edge or Chrome and `wasm-bindgen-cli` installed:

```sh
NOIR_WEB=noira target/release/noir exam --only platform.web
```

The compiler that builds the rules also checks them.

A library gets 1 GB of memory for the lists and texts that its rules make, or less on a computer that can't promise so much, and says so when that is full. Only what it uses is really taken. In a browser it gets 256 MB or less, but at least 32 MB.

A library says which Noira made it, and NoirEngine refuses those from before 0.1.20, whose rules could skip things in a page.

## Games without the Rust engine

`noirengine` can also build a game as a program that is all Noira, with a window from [Noice](https://github.com/Noiraverse/Noice). That works on Windows for now. Skies from files are still missing, and 3D models show only the picture for their color, not those for bumps, metal or glow. A game that needs something that isn't there yet doesn't build, and the message names it. With both repositories next to each other, and the path of the compiler in `NOIRA`:

```sh
mkdir reader
cd reader
"$NOIRA" shared files
cp ../NoirEngine/crates/noir_rules/rules/* files
cd files
"$NOIRA" build main.na --out reader.exe
./reader.exe build ../../NoirEngine/examples/pong/main.na --alone --noice ../../Noice/libraries/noice --out pong.exe
```

On Linux, add `--for windows` to the last line. Keep a game's pictures and maps beside the `.exe`, in the same folders as in the game, and its models too.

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
