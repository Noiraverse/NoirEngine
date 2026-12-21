//! Exam items the engine can't pass yet: `(id, pass bar, what's missing)`.
//! Each one fails with its "missing" text until a real check replaces it.
//! Move an item into `exam.rs` with a real check when the feature lands.

pub const PLANNED: &[(&str, &str, &str)] = &[
    // Core
    (
        "core.cross_os",
        "The sample and physics golden hashes match on Windows, Linux, macOS, web and Android",
        "a CI job per platform that runs `noir exam --only core.determinism` and `physics.determinism`",
    ),
    // Benchmarks
    // 2D
    // 3D
    // Physics
    // Input
    // UI
    // Assets
    // Scenes
    // Agent tooling
    // Stability
    // Platforms
    (
        "platform.linux",
        "`noir run` and the exam work on Linux",
        "a Linux run of the exam (WSL or CI)",
    ),
    (
        "platform.macos",
        "`noir run` and the exam work on macOS",
        "a Mac to build and test on",
    ),
    (
        "platform.android",
        "Games build an APK that runs on a device",
        "the Android build",
    ),
    (
        "platform.export",
        "`noir export` packages a game for each platform",
        "exports for the web and Android (Windows works: `noir export`)",
    ),
    // 3D games
    (
        "games.platformer_3d",
        "3D platformer: reach the goal",
        "the 3D renderer and 3D physics",
    ),
    (
        "games.kart",
        "Kart racer: finish 3 laps",
        "the 3D renderer and 3D physics",
    ),
    (
        "games.arena",
        "FPS arena: clear a wave of bots",
        "the 3D renderer and 3D physics",
    ),
    // Production
    (
        "prod.semver",
        "A written API stability policy and semver from 1.0",
        "the policy",
    ),
    (
        "prod.examples",
        "A runnable example for every feature",
        "examples",
    ),
    (
        "prod.docs_site",
        "A published documentation site",
        "a docs site (after the repo goes public)",
    ),
];
