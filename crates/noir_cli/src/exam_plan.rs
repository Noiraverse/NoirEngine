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
    (
        "core.ecs_fuzz",
        "100,000 random spawn/insert/remove/despawn steps match a simple reference model",
        "a model-based test of World",
    ),
    // Benchmarks
    (
        "bench.draw_calls",
        "10,000 sprites over 8 textures draw in 16 batches or fewer",
        "textured sprites in scenes and a draw-call counter",
    ),
    (
        "bench.particles",
        "100,000 particles update and draw at 60 fps",
        "a particle system",
    ),
    (
        "bench.physics_bodies",
        "2,000 dynamic boxes step in under 4 ms",
        "a bodies-only stress scene in the exam",
    ),
    (
        "bench.text_glyphs",
        "20,000 glyphs on screen at 60 fps",
        "a text stress scene",
    ),
    (
        "bench.memory",
        "Memory stays flat (within 1%) over 10,000 spawn/despawn cycles",
        "a memory probe",
    ),
    (
        "bench.compile_time",
        "A clean release build of a game takes under 2 minutes on this machine",
        "a timed build of an exam game",
    ),
    // 2D
    (
        "2d.textures",
        "PNG sprites load from a scene file and draw pixel-exact (nearest filtering)",
        "texture loading and a Sprite texture field",
    ),
    (
        "2d.rotation",
        "Sprites draw rotated by their Angle",
        "rotation in the sprite shader",
    ),
    (
        "2d.tilemap",
        "A 256x256 tilemap from a text file draws at 60 fps, with per-tile collision",
        "tilemaps",
    ),
    (
        "2d.animation",
        "Sprite-sheet animation plays at its frame times and is deterministic in replays",
        "sprite animation",
    ),
    (
        "2d.camera",
        "A follow camera with bounds, zoom and screen shake, same output in replays",
        "a camera component",
    ),
    (
        "2d.particles",
        "Particle emitters with lifetime, velocity, color over life",
        "a particle system",
    ),
    (
        "2d.lighting",
        "Point lights with falloff over sprites",
        "2D lighting",
    ),
    (
        "2d.layers",
        "Draw order by layer and y-sort",
        "a draw-order field",
    ),
    // 3D
    (
        "3d.meshes",
        "A glTF mesh loads and draws with a perspective camera",
        "a 3D renderer and glTF import",
    ),
    (
        "3d.pbr",
        "Metallic-roughness PBR materials match the glTF sample viewer within a small tolerance",
        "PBR shading",
    ),
    (
        "3d.lights",
        "Directional, point and spot lights",
        "3D lighting",
    ),
    (
        "3d.shadows",
        "Shadow maps with cascades for the directional light",
        "shadow mapping",
    ),
    (
        "3d.skybox",
        "Skybox and image-based lighting",
        "environment lighting",
    ),
    (
        "3d.instancing",
        "100,000 instanced cubes at 60 fps",
        "instanced 3D drawing",
    ),
    (
        "3d.culling",
        "Frustum culling: off-screen objects cost no draw calls",
        "culling",
    ),
    ("3d.lod", "Level-of-detail switching by distance", "LOD"),
    (
        "3d.skinning",
        "A skinned glTF character plays its animations",
        "skeletal animation",
    ),
    (
        "3d.post",
        "HDR, tone mapping, bloom and anti-aliasing (FXAA or MSAA)",
        "a post-processing chain",
    ),
    (
        "3d.physics",
        "3D box stack and ball pit pass like the 2D ones, deterministically",
        "3D physics (Rapier 3D)",
    ),
    ("3d.camera", "Orbit and first-person cameras", "3D cameras"),
    // Physics
    (
        "physics.joints",
        "Revolute, prismatic and fixed joints hold a hanging chain of 20 links",
        "joints",
    ),
    (
        "physics.queries",
        "Raycasts and shape casts return the nearest hit, deterministically",
        "a query API",
    ),
    // Audio
    (
        "audio.play",
        "Sound effects and music play from WAV and OGG files",
        "an audio crate",
    ),
    (
        "audio.log",
        "Headless runs log every sound played, by frame, so tests can check it",
        "audio",
    ),
    (
        "audio.mixing",
        "Volume, pan and buses with no clipping",
        "audio",
    ),
    // Input
    (
        "input.keyboard",
        "Every key reaches game logic as an action, and replays",
        "actions that games define",
    ),
    (
        "input.mouse",
        "Mouse position and buttons in world coordinates, recorded in replays",
        "mouse input",
    ),
    (
        "input.gamepad",
        "Gamepad buttons and sticks, recorded in replays",
        "gamepad input",
    ),
    (
        "input.rebinding",
        "Players rebind actions; the bindings save and load",
        "an input map",
    ),
    // UI
    (
        "ui.widgets",
        "Buttons, labels, sliders and lists that work with mouse, keyboard and gamepad",
        "a UI system",
    ),
    (
        "ui.layout",
        "Anchored layout that keeps working at 4:3, 16:9 and 21:9",
        "UI layout",
    ),
    (
        "ui.fonts",
        "TTF fonts with fallback for missing characters",
        "font loading",
    ),
    // Assets
    (
        "assets.png",
        "PNG images load with clear errors for bad files",
        "an asset loader",
    ),
    ("assets.gltf", "glTF 2.0 sample models load", "glTF import"),
    ("assets.audio", "WAV and OGG files load", "audio import"),
    (
        "assets.hot_reload",
        "Images and sounds reload when their files change",
        "asset hot reload",
    ),
    // Scenes
    (
        "scenes.prefabs",
        "A scene can include another scene and override fields",
        "scene includes",
    ),
    (
        "scenes.save_game",
        "A running game saves and loads mid-play, and the hash matches",
        "world save and load",
    ),
    // Agent tooling
    (
        "agent.golden_images",
        "Every exam game has golden screenshots that a run compares against",
        "the exam games",
    ),
    (
        "agent.docs",
        "Every public API item has docs, and docs/api.md covers every component and command",
        "a docs-coverage check",
    ),
    // Stability
    (
        "stability.soak",
        "A one-hour run keeps memory flat and frame time steady",
        "a soak test (run separately; too long for every exam)",
    ),
    (
        "stability.gpu_loss",
        "Losing the GPU or minimizing the window recovers without a crash",
        "device-loss handling",
    ),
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
        "platform.web",
        "Games build for the web and run in a browser",
        "the web build",
    ),
    (
        "platform.android",
        "Games build an APK that runs on a device",
        "the Android build",
    ),
    (
        "platform.export",
        "`noir export` packages a game for each platform",
        "an export command",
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
        "prod.changelog",
        "A changelog entry for every release",
        "a CHANGELOG.md",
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
