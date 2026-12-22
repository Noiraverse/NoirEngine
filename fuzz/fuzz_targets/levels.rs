//! Switching levels and spawning prefabs in a running game. The input is
//! several files with a line of `%%` between them: the main scene, then the
//! ones it can load. Whatever they hold, a refused file leaves the game as it
//! was, and a save made afterwards loads back as the same world.
#![no_main]

use libfuzzer_sys::fuzz_target;
use noir_core::levels::{SceneFiles, change_scene, spawn_prefab, spawn_prefab_3d};
use noir_core::scene::{self, Registry};

fn registry() -> Registry {
    let mut registry = Registry::new();
    noir_physics::register(&mut registry);
    registry
}

fuzz_target!(|text: &str| {
    let files: Vec<String> = text.split("\n%%\n").take(5).map(String::from).collect();
    let registry = registry();
    let Ok(mut game) = scene::load(&files[0], &registry, 7) else {
        return;
    };
    // Files are `0` to `4`; the even ones are also in a folder.
    let read = move |f: &str| {
        let n: usize = f.trim_start_matches("in/").parse().map_err(|_| "no file")?;
        files.get(n).cloned().ok_or_else(|| "no file".to_string())
    };
    game.world
        .insert_resource(SceneFiles::new(self::registry(), read));
    let schedule = noir_physics::scene_schedule_with(&[], &[]);
    for file in ["1", "in/2", "3", "in/4", "1"] {
        let world = &mut game.world;
        let before = world.state_hash();
        if change_scene(world, file).is_err() {
            assert_eq!(world.state_hash(), before, "a refused level changed the game");
        }
        world.apply_deferred();
        schedule.run_frame(world);
        for spawned in [
            spawn_prefab(world, file, 12.0, 34.0),
            spawn_prefab_3d(world, file, [1.0, 2.0, 3.0]),
        ] {
            if let Ok(e) = spawned {
                assert!(world.is_alive(e), "a spawned prefab isn't there");
            }
        }
        schedule.run_frame(world);

        let save = scene::save_game(&game, &registry);
        match scene::load(&save, &registry, 0) {
            Ok(again) => assert_eq!(
                again.world.state_hash(),
                game.world.state_hash(),
                "a save loads back as another world:\n{save}"
            ),
            Err(e) => panic!("a save doesn't load: {e}\n{save}"),
        }
        if game.world.len() > 500 {
            return;
        }
    }
});
