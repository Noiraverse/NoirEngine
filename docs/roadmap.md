# Roadmap

This is the order of work after the current bug fixes. The open bugs are on the [known issues](known-issues.md) page. Plans change, and each step lands in the [changelog](../CHANGELOG.md) when it ships.

## 1. Faster rebuilds

A one-line change takes 2.8 s to rebuild, and Unity does it in 1.6 s ([comparison](engine-comparison.md)). The plan:

1. Measure how much of the 2.8 s is compiling and how much is linking.
2. Try a faster linker, such as rust-lld, or mold where it's available.
3. Add a development mode where the engine is a prebuilt dynamic library and only the game crate recompiles.

Swapping game code into a running game comes after that.

## 2. More safety checks

- Stricter lints in CI, covering overflow and casts that cut off values.
- Fuzz targets (cargo-fuzz) for the scene, save, replay and asset loaders.
- Miri over any `unsafe` code.
- Kani proofs for a few small core rules: the random number generator, saving and loading back the same world, and replay checkpoints.

## 3. Moving to Rattle, one module at a time

The engine will move from Rust to Rattle step by step, starting with saves and replays, or with the random number generator if that's easier. Each Rattle module keeps a Rust twin, and CI checks that both give exactly the same results.

Rust stays the version that ships until Rattle can build for Windows, macOS, the web and Android. Physics and game rules move last, once Rattle can prove floating-point behavior.

## 4. Graphics

Everything in this section is optional, off by default and experimental. A game never needs any of it to run.

1. Fix the remaining 3D bugs, then add normal maps and better lighting.
2. Add per-pixel motion vectors and temporal anti-aliasing. The upscalers in the next step need both.
3. Add optional upscaling: DLSS on NVIDIA RTX cards, and FSR for AMD and Intel. Bevy's [dlss_wgpu](https://github.com/bevyengine/dlss_wgpu) crate already wraps DLSS Super Resolution and Ray Reconstruction for wgpu 31, the wgpu version NoirEngine uses. It works only on Vulkan, and each developer has to download NVIDIA's DLSS SDK, because the crate can't redistribute it.
4. Add optional hardware ray tracing and Ray Reconstruction. wgpu 31 has ray queries and ray tracing pipelines behind its `EXPERIMENTAL_RAY_QUERY` and `EXPERIMENTAL_RAY_TRACING_PIPELINES` features ([docs](https://docs.rs/wgpu/latest/wgpu/struct.Features.html)). They are marked experimental and may change, and ray queries are listed for Vulkan only.
5. Multi Frame Generation comes last, and as research only.

## 5. Mobile

1. Touch controls in the player. Web and Android games need them now, and iPhone and iPad will need them too. For now a phone needs a keyboard.
2. The missing pieces in web and Android exports. Their players don't load included scenes, tilemaps, sounds, images, fonts or models yet, so a game that uses them only works on the desktop.
3. iPhone and iPad, with one iOS player and export. wgpu supports iOS through Metal ([wgpu](https://github.com/gfx-rs/wgpu)), and Rust's `aarch64-apple-ios` and `aarch64-apple-ios-sim` targets are Tier 2 ([Rust on iOS](https://doc.rust-lang.org/rustc/platform-support/apple-ios.html)). CI would build it and run it in the iOS simulator on GitHub's hosted Mac runners, which come with Xcode and iOS simulators ([runner images](https://github.com/actions/runner-images)) and are free for public repositories ([billing](https://docs.github.com/en/billing/managing-billing-for-your-products/managing-billing-for-github-actions/about-billing-for-github-actions)). Real devices come after that. Publishing through TestFlight or the App Store needs a paid Apple Developer Program membership ([Apple](https://developer.apple.com/programs/)).
