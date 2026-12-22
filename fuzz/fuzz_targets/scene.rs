//! Scenes and saves: loading any text gives a world or an error. A world
//! that loads must save, load back with the same hash, and run.
#![no_main]

use libfuzzer_sys::fuzz_target;
use noir_core::scene::{self, Registry};

fuzz_target!(|text: &str| {
    let mut registry = Registry::new();
    noir_physics::register(&mut registry);
    let Ok(mut scene) = scene::load(text, &registry, 7) else {
        return;
    };
    let schedule = noir_physics::scene_schedule_with(&[], &[]);
    for _ in 0..3 {
        let save = scene::save_game(&scene, &registry);
        let again = match scene::load(&save, &registry, 0) {
            Ok(again) => again,
            Err(e) => panic!("a save doesn't load: {e}\n{save}"),
        };
        assert_eq!(
            again.world.state_hash(),
            scene.world.state_hash(),
            "a save loads back as another world:\n{save}"
        );
        schedule.run_frame(&mut scene.world);
    }
});
