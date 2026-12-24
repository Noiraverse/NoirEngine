# World and Rust API

A game's systems work on the `World`: its entities, their components, resources and the random number generator. `use noir_core::prelude::*;` brings in `World`, `Entity`, the built-in components, `find` and `set_text`. Everything else on this page is a method on `World` or comes from the path given.

## Entities and components

| Call | What it does |
|---|---|
| `world.spawn() -> Entity` | A new entity with no components. |
| `world.insert(e, Position { x: 1.0, y: 2.0 })` | Adds a component, or replaces the one `e` has. Panics if `e` was despawned. |
| `world.get::<T>(e) -> Option<&T>` | `e`'s component, if it has one. |
| `world.get_mut::<T>(e) -> Option<&mut T>` | The same, to change it. |
| `world.remove::<T>(e) -> Option<T>` | Takes a component off. |
| `world.despawn(e) -> bool` | Removes the entity and all its components. Old handles to it stop working. |
| `world.is_alive(e) -> bool` | Whether `e` is still there. |
| `world.entities_with::<T>() -> Vec<Entity>` | Entities that have a `T`, sorted. Collect first, then change things freely. |
| `world.query::<T>() -> Vec<(Entity, &T)>` | Every entity with a `T` and its value, sorted. |
| `world.join_mut::<A, B>(\|e, a, b\| ...)` | Every entity with both, `B` mutable. The fast path, sorted. |
| `world.join::<A, B>(\|e, a, b\| ...)` | Every entity with an `A`, and its `B` as an `Option`. Read-only, sorted. |
| `world.view::<T>()` | Looks up many entities' `T` in a loop: `view.get(e)` is `world.get(e)` without finding `T` each time. |
| `find(world, "ball") -> Option<Entity>` | The entity with that scene id. |
| `set_text(world, "score", "SCORE 3")` | Sets the `Text` of the entity with that scene id. |

`join_mut` is several times faster than looking up each entity. When an update needs more than the two components, or adds and removes things, use `entities_with` with `get` and `get_mut`. Both go in the same order on every run, lowest entity number first:

```rust
use noir_core::prelude::*;

fn drift(world: &mut World) {
    world.join_mut::<Velocity, Position>(|_entity, v, p| {
        p.x += v.x / 60.0;
    });
}

fn fall(world: &mut World) {
    for e in world.entities_with::<Velocity>() {
        if let Some(v) = world.get_mut::<Velocity>(e) {
            v.y += 10.0;
        }
    }
}
```

A component made with `scene_component!` is stored for speed. If you write `impl Component` yourself, add `fn blank() -> Option<Self>` that returns any value, and loops over it run at the same speed.

## Changes that wait

`world.defer(|w| { ... })` queues a change, and `world.defer_despawn(e)` queues a despawn. The schedule applies the queue after every system, in the order it was queued, so a system can spawn or despawn while it walks a list without changing that list.

## Resources

A resource is one value of a type, outside any entity: `world.insert_resource(noir_physics::Gravity([0.0, 0.0]))`, `world.resource::<T>()`, `world.resource_mut::<T>()` and `world.remove_resource::<T>()`. Resources aren't in the state hash or `--dump`, so keep what decides the game in components. `noir_core::input::Input` and `noir_physics::Contacts` are resources the engine sets every frame.

## Frames and random numbers

`world.frame()` is the number of frames run so far, and `world.seed()` is the seed the world started with (`--seed`, 0 by default). Every frame is one fixed step of `FIXED_DT` seconds (1/60), so a speed in units per second moves `speed * FIXED_DT` a frame.

For angles and distances in game code, use `math::sin`, `math::cos`, `math::atan2` and `math::hypot` from the prelude instead of `f32::sin` and the rest. They give the same bits on Windows, Linux and macOS, so a replay recorded on one plays the same on the others.

`world.rng` is the world's random number generator, a seeded `noir_core::Rng`. Use it instead of any other source of randomness, because replays and the state hash depend on it: the same seed and inputs give the same numbers on every machine. `world.rng.next_f32()` is in `[0, 1)`, `world.rng.range_f32(min, max)` is in `[min, max)`, and `world.rng.next_u32()` is any `u32`. Its state is in the state hash and in save games.

```rust
use noir_core::prelude::*;

fn scatter(world: &mut World) {
    let e = world.spawn();
    let x = world.rng.range_f32(0.0, 320.0);
    world.insert(e, Position { x, y: 0.0 });
}
```

## Timers and tweens

| Component | Fields |
|---|---|
| `Timer` | `seconds` (1); `repeat` (`false`); `on` (`true`); `passed`: seconds so far (0); `done`: true for one frame at the end |
| `Tween` | `x`, `y`, `z`: how far it moves (0); `turn`: degrees (0); `grow`: times as large (1); `fade`: how much of the color's alpha stays, 0 to 1 (1); `seconds` one way (1); `ease`: `linear`, `in`, `out`, `in_out`, `overshoot` or `bounce` (`in_out`); `reverse`, `back` and `repeat` (`false`); `on`, `passed` and `done` as in `Timer` |

A tween counts from how its thing is when it starts, and leaves alone what it doesn't change. It moves a `Position`, a `Transform` or the offset of a `Parent`. A 2D thing with a `Velocity` gets the speed that takes it there, so a kinematic platform carries and pushes others. `turn` is the `Angle`, or `yaw` in 3D. `grow` and `fade` change `Sprite` and `Text`, and `grow` the `scale` of a `Transform` too.

Both run right after the game's own systems, so those see `done` in the next frame. [Timers in Noira](noira-time.md#timers-and-things-that-move-by-themselves) has examples.

## Pause and slow motion

| Component | Fields |
|---|---|
| `Time` | `speed` of everything the engine moves, from 0, a pause, to 4 (1) |
| `Always` | none: its thing goes on at the normal speed. Not for a thing with a `Body` |

Every frame still runs, with your systems in it, but less time passes in each. A `Velocity` stays what it is. `noir_core::time::pace(world)` gives this frame's `dt` in seconds and its whole `ticks`, for your own systems. It's worked out right after them, so a new `speed` counts in the same frame for the engine and in the next for `pace`. Only the first `Time` counts. In a pause no contacts start or stop, and the walking of a `Walker` waits.

## Kept between runs

A `Saved` on an entity keeps its game's own components for the next run, and also a `Counter`'s value, `Volumes` and `Screen`. Only entities with a scene id can have it. The first frame that an entity is there, before your systems run, it gets what was saved, and what it has at the end of each frame is noted.

`noir run` writes it to `saved.txt` beside the scene within a second of a change, and at the end. `--saved FILE` names another file. Headless runs keep nothing without it, and online games never do, because the two computers would differ. A recording has a `saved` line for each component that was kept before it began. The web player uses the browser's storage and the Android player the app's folder. In a test, insert `noir_physics::saved::Store::read(lines)?` as a resource before the first frame.

## Music and volume

| Component | Fields |
|---|---|
| `Music` | `sound`: the track that loops now, or empty for none; `volume` (1); `fade`: seconds from silent to full volume, or back (1) |
| `Volumes` | `all`, `music` and `sounds`, each 0 to 1 (1) |

A change of `sound` fades from one track to the other, and a new `volume` is reached at the same speed. Only the first entity with each of them counts. Give it a `Keep`, and the music goes on when the level changes. The components are part of a saved game, so its music plays again after loading.

The result file lists each change of track with the bus `music`, and an empty `sound` where the music ends. From Rust, `noir_core::audio::play_music(world, "theme", volume)` also starts a looping track at once, in place of the last one that was started that way.

## Levels and prefabs

| Call | What it does |
|---|---|
| `change_scene(world, "levels/two.scene") -> Result<(), String>` | Switches to another scene file when the current system ends. A file with a mistake is an error, and the game goes on where it was. To fade the screen in between, use a `Levels` with a [`Fade`](noira-levels.md#levels) and set its `next`. |
| `spawn_prefab(world, "bullet.scene", x, y) -> Result<Entity, String>` | Adds a scene file's entities to the game and returns the first, placed at (`x`, `y`). |
| `spawn_prefab_3d(world, "crate.scene", [x, y, z])` | The same, placing a `Transform`. |

```rust
use noir_core::prelude::*;

fn door(world: &mut World) {
    let entered = world
        .resource::<noir_core::input::Input>()
        .is_some_and(|i| i.pressed("enter"));
    if entered && let Err(e) = change_scene(world, "levels/two.scene") {
        eprintln!("{e}");
    }
}

fn shoot(world: &mut World) {
    if let Ok(bullet) = spawn_prefab(world, "bullet.scene", 40.0, 20.0) {
        world.insert(bullet, Velocity { x: 200.0, y: 0.0 });
    }
}
```

Paths are relative to the main scene. Files that a level names, such as its tilemap, are relative to the level's own folder.

Switching levels removes every entity except those with a `Keep` component: give one to the player and the score. If the new scene has an entity with a kept one's id, the kept one stays. That way each level can hold its own `[hero]` and still be played alone. `view`, `clear` and `gravity` follow the level. Key bindings and the window come from the main scene, so a level that binds an action the main scene lacks is an error. The frame count, the random numbers and a recording carry on, so one replay covers a whole game.

Without code, and from [rules in Noira](noira-levels.md#levels), two components do the same. `Levels` needs a `Keep` beside it: its `next` is the scene to switch to, `now` the one being played, and `began` is true in a level's first frame. `Prefab file=slime.scene` fills its entity with what the file describes, except for components the entity has already, and then it's gone. The engine unpacks them before the first frame and after each part of the game's code. From inside a folder, such as `levels/`, a `Prefab` also finds files beside the main scene.

A prefab is an ordinary scene file. Attach its other entities to the first with [`Parent`](api-2d.md#attaching-entities) and they move together. Each spawned entity's id gets a number added, such as `tank_12_0`, and links inside the prefab follow. Files are read once, so spawning often is cheap.

In a window, saving a level or prefab the game has used restarts the game at its main scene, with the new file. To work on one level, play it alone with `noir run --scene`.

`noir run` and the web and Android players set this up. A test that calls these functions inserts a `noir_core::levels::SceneFiles` resource first, with a `Registry` and a function that reads a file.

## Loading and saving scenes

```rust
use noir_core::scene::{self, Registry};

fn load(text: &str) -> Result<(), noir_core::scene::SceneError> {
    let mut reg = Registry::new(); // built-ins; reg.register::<MyComp>() adds yours
    noir_physics::register(&mut reg); // Body, Collider, Joint and the 3D collider
    let mut s = scene::load(text, &reg, 7)?; // errors look like "line 3: unknown component ..."
    let _ball = scene::find(&s.world, "ball");
    let mut schedule = noir_core::Schedule::new();
    schedule.add_system("motion", noir_physics::motion);
    schedule.add_system("physics", noir_physics::step);
    schedule.run_frames(&mut s.world, 60);
    let _text_again = scene::save(&s, &reg); // loads back to the same world
    let _snapshot = scene::save_game(&s, &reg); // mid-play save; scene::load continues it exactly
    Ok(())
}
```

`save_game` writes every live entity, named or not, plus the frame, the random generator, entity ids, the 2D and 3D physics solvers' state and the level `change_scene` last switched to, so the loaded world hashes the same and plays on the same. It keeps tiles changed during play, takes any name or text, and skips other resources. A game keeping state in a resource must put it back itself, or call `reg.register_state(name, write, read)`.

A custom component is usually declared with `scene_component!` (see [api.md](api.md#game-crates)). By hand, it implements `Component` (a `NAME` and `Debug`) and `SceneComponent` (`from_fields` and `to_fields`); `crates/noir_core/src/components.rs` has examples.

## Reading the game's own files

`noir_cli::read_file("levels/two.scene")` gives the text of a file in the game's folder, by its path there, so game code can pick a level or a prefab while it runs. It works the same in web and Android exports, which build every `.scene` and `.txt` file in the game's folder in, subfolders included. A path that leaves the folder is an error. On the desktop the folder is the running scene's.
