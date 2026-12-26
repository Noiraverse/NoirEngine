# Roadmap

This is the order of work after the current bug fixes. The open bugs are on the [known issues](known-issues.md) page. Plans change, and each step lands in the [changelog](../CHANGELOG.md) when it ships.

## 1. Games in Noira

A game whose rules are all in [Noira](noira.md) needs no Rust, no build and no editor, so this comes first.

- Make small games from the guide alone, the way an AI agent would, and fix what goes wrong. The changelog since v0.0.247 has what that found.
- Let `noir check` find mistakes that only show while playing, and say what to write instead.
- Bring to Noira what only Rust games can do so far.

Games in Rust go on working. A one-line change to one took 2.8 s to rebuild at v0.0.99. A faster linker or a prebuilt engine could shorten that, but it isn't being worked on now.

## 2. More safety checks

- Stricter lints in CI, covering overflow and casts that cut off values.
- The fuzzers run every week, and Miri and Kani by hand ([how](testing.md)). Running those two on a schedule comes next.

## 3. Moving to Noira, one part at a time

The long-term goal is an engine written in [Noira](https://github.com/Noiraverse/Noira), the language its games are written in. Rust stays until Noira can give memory back while a program runs, and can open windows and draw everywhere. So far it does that on Windows only, in the project manager of `noir projects`.

After that, parts move over one at a time, starting with small ones such as the random number generator or saves. A part only moves if every recorded game still gives the same results and it is at least as fast as the Rust version. Graphics and physics move last.

Graphics move to [Noice](https://github.com/Noiraverse/Noice), Noira's own graphics library. It will draw what `noir_render` draws today, in 2D and 3D and with the same shaders. Noice 0.1.0 draws 2D shapes and 3D models on Windows, with the processor or through Vulkan. It has no post effects yet and doesn't run on phones or in browsers, so this comes later. At first it is an option that is off by default. It replaces the Rust version when every saved screenshot in the exam still matches and it is at least as fast.

## 4. Graphics

Everything in this section is optional, off by default and experimental. A game never needs any of it to run.

1. Fix the remaining 3D bugs, then add better lighting.
2. Add per-pixel motion vectors and temporal anti-aliasing. The upscalers in the next step need both.
3. Add optional upscaling: DLSS on NVIDIA RTX cards, and FSR for AMD and Intel. Bevy's [dlss_wgpu](https://github.com/bevyengine/dlss_wgpu) crate already wraps DLSS Super Resolution and Ray Reconstruction for wgpu 31, the wgpu version NoirEngine uses. It works only on Vulkan, and each developer has to download NVIDIA's DLSS SDK, because the crate can't redistribute it.
4. Add optional hardware ray tracing and Ray Reconstruction. wgpu 31 has ray queries and ray tracing pipelines behind its `EXPERIMENTAL_RAY_QUERY` and `EXPERIMENTAL_RAY_TRACING_PIPELINES` features ([docs](https://docs.rs/wgpu/latest/wgpu/struct.Features.html)). They are marked experimental and may change, and ray queries are listed for Vulkan only.
5. Multi Frame Generation comes last, and as research only.

## 5. Mobile

1. Try the [touch controls](api-input.md#touch) on real phones. So far they were tested in the Android emulator and in a browser that imitates a phone.
2. Listen to an Android export on a real phone. Images, fonts and models already draw right in the emulator, and sound works in web exports.
3. iPhone and iPad, with one iOS player and export. wgpu supports iOS through Metal ([wgpu](https://github.com/gfx-rs/wgpu)), and Rust's `aarch64-apple-ios` and `aarch64-apple-ios-sim` targets are Tier 2 ([Rust on iOS](https://doc.rust-lang.org/rustc/platform-support/apple-ios.html)). CI would build it and run it in the iOS simulator on GitHub's hosted Mac runners, which come with Xcode and iOS simulators ([runner images](https://github.com/actions/runner-images)) and are free for public repositories ([billing](https://docs.github.com/en/billing/managing-billing-for-your-products/managing-billing-for-github-actions/about-billing-for-github-actions)). Real devices come after that. Publishing through TestFlight or the App Store needs a paid Apple Developer Program membership ([Apple](https://developer.apple.com/programs/)).
