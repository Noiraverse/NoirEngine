//! A frame made from what the last one kept looks like one made afresh.

use noir_core::scene::{Registry, Scene, load, save_game};
use noir_core::space::{Camera3d, Light, Lod, Mesh, Scale, Skeleton, Transform};
use noir_core::{Entity, Rng};
use noir_render::{Frame, Offscreen, scene_frame};

const MODEL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/models/cube.gltf");
const RIG: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/models/rig.gltf");

#[test]
fn a_frame_after_small_changes_is_as_one_made_afresh() {
    let mut text = String::from(
        "noir-scene 1\n[camera]\nCamera3d y=6 z=12\n[sun]\nSun\n\
         [lamp]\nTransform y=3\nMesh\nLight range=9 shadows=true\n",
    );
    for i in 0..150 {
        let shape = ["cube", "sphere", "plane"][i / 7 % 3];
        let (x, z) = ((i % 15) as f32 - 7.0, (i / 15) as f32 * 3.0 - 12.0);
        let glass = if i % 11 == 0 { "80" } else { "ff" };
        text += &format!("[m{i}]\nTransform x={x} z={z} scale=0.8\n");
        text += &match i % 13 {
            0 => format!("Mesh file=\"{MODEL}\"\n"),
            1 => format!("Mesh file=\"{RIG}\"\nSkeleton speed=0 time=0.{i}\n"),
            _ => format!("Mesh shape={shape} color=#c08040{glass}\n"),
        };
    }
    let mut s = load(&text, &Registry::new(), 0).unwrap();
    let frame = |s: &Scene| scene_frame(&s.world, s.view, s.clear);
    // A thread of its own has nothing from the last frame.
    let afresh = |s: &Scene| -> Frame {
        let saved = save_game(s, &Registry::new());
        let made = std::thread::spawn(move || {
            let s = load(&saved, &Registry::new(), 0).unwrap();
            scene_frame(&s.world, s.view, s.clear)
        });
        made.join().unwrap()
    };
    let mut gpu = Offscreen::new(160, 90)
        .inspect_err(|e| eprintln!("no pictures: {e}"))
        .ok();
    let mut rng = Rng::new(5);
    for round in 0..200 {
        let w = &mut s.world;
        let some = rng.next_u32() as usize;
        let all: Vec<Entity> = w.entities_with::<Mesh>();
        let e = all[some % all.len()];
        let far = (some >> 8 & 15) as f32 - 8.0;
        // Most rounds something is animated, as in most games.
        for a in w.entities_with::<Skeleton>() {
            w.get_mut::<Skeleton>(a).unwrap().time += if round % 5 == 0 { 0.0 } else { 0.03 };
        }
        match rng.next_u32() % 23 {
            16 => {
                w.remove::<Skeleton>(e);
            }
            17 => w.insert(e, Skeleton::default()),
            18 => {
                let l = w.entities_with::<Light>()[0];
                w.get_mut::<Transform>(l).unwrap().x = far;
            }
            // Out of view, or back.
            19 | 20 => w.get_mut::<Transform>(e).unwrap().x = far * 9.0,
            21 => {
                for e in all.iter().skip(some % 7).step_by(17) {
                    w.get_mut::<Transform>(*e).unwrap().x = far * (1.0 + (some >> 12 & 7) as f32);
                }
            }
            22 => w.get_mut::<Mesh>(e).unwrap().color[0] ^= 0x7f,
            0 | 9..=13 => w.get_mut::<Transform>(e).unwrap().x = far,
            1 => w.get_mut::<Mesh>(e).unwrap().color[3] ^= 0x7f,
            2 => w.get_mut::<Mesh>(e).unwrap().shape = "sphere".into(),
            3 => w.insert(
                e,
                Scale {
                    x: far / 4.0,
                    y: 1.0,
                    z: 1.0,
                },
            ),
            4 => w.insert(
                e,
                Lod {
                    distance: 14.0,
                    ..Default::default()
                },
            ),
            5 => {
                w.despawn(e);
            }
            6 => {
                let new = w.spawn();
                w.insert(
                    new,
                    Mesh {
                        shape: "cube".into(),
                        ..w.get::<Mesh>(e).unwrap().clone()
                    },
                );
                w.insert(
                    new,
                    Transform {
                        y: far,
                        ..Default::default()
                    },
                );
            }
            7 => {
                let c = w.entities_with::<Camera3d>()[0];
                w.get_mut::<Camera3d>(c).unwrap().tx = far;
            }
            _ => {}
        }
        let (kept, new) = (frame(&s), afresh(&s));
        assert!(kept == new, "round {round}");
        if round % 6 == 0
            && let Some(gpu) = &mut gpu
        {
            // The one that drew the frames before, and one that starts now.
            let picture = Offscreen::new(160, 90).unwrap().render(&new).unwrap();
            assert!(gpu.render(&kept).unwrap() == picture, "round {round}");
        } else if let Some(gpu) = &mut gpu {
            gpu.draw(&kept).unwrap();
        }
    }
}

/// The first frame doesn't know how large a model is, so it draws all of them.
#[test]
fn models_that_nobody_sees_are_left_out_and_the_picture_stays() {
    let model = std::env::temp_dir().join(format!("noir-seen-{}.gltf", std::process::id()));
    std::fs::copy(MODEL, &model).unwrap();
    let file = model.display().to_string().replace('\\', "/");
    let mut text = String::from("noir-scene 1\n[camera]\nCamera3d y=6 z=12\n[sun]\nSun\n");
    text += "[floor]\nTransform y=-1 scale=60\nMesh shape=plane\n";
    for i in 0..400 {
        let (x, z) = ((i % 20) as f32 * 3.0 - 30.0, (i / 20) as f32 * 3.0 - 30.0);
        text += &format!("[m{i}]\nTransform x={x} z={z} yaw={i}\nMesh file=\"{file}\"\n");
    }
    let s = load(&text, &Registry::new(), 0).unwrap();
    let Ok(mut gpu) = Offscreen::new(320, 180) else {
        return;
    };
    let mut draw = || {
        let frame = scene_frame(&s.world, s.view, s.clear);
        let count = frame.scene3d.as_ref().unwrap().instances.uses().len();
        (count, gpu.render(&frame).unwrap())
    };
    let (all, before) = draw();
    let (seen, after) = draw();
    assert_eq!(all, 401);
    assert!((50..350).contains(&seen), "{seen}");
    assert!(before == after);
    std::fs::remove_file(&model).unwrap();
}

/// Draws frame after frame, as a window does, and each one alone too. `change` plays the game: it gets
/// the world and the number of the frame.
fn in_a_row(name: &str, text: &str, mut change: impl FnMut(&mut noir_core::World, u32)) {
    let (Ok(mut window), Ok(mut alone)) = (Offscreen::new(160, 90), Offscreen::new(160, 90)) else {
        return;
    };
    let text = format!("noir-scene 1\nview 320 180\n[camera]\nCamera3d y=6 z=14\n{text}");
    let mut s = load(&text, &Registry::new(), 0).unwrap();
    let mut pictures = std::collections::HashSet::new();
    for n in 0..40 {
        change(&mut s.world, n);
        let row = window
            .render(&scene_frame(&s.world, s.view, s.clear))
            .unwrap();
        // A thread of its own has nothing from the last frame, and gives what it draws a new number.
        let saved = save_game(&s, &Registry::new());
        let made = std::thread::spawn(move || {
            let s = load(&saved, &Registry::new(), 0).unwrap();
            scene_frame(&s.world, s.view, s.clear)
        });
        let one = made.join().unwrap();
        // Now and then one that has never drawn anything.
        if n % 10 == 9 {
            alone = Offscreen::new(160, 90).unwrap();
        }
        assert!(row == alone.render(&one).unwrap(), "{name}: frame {n}");
        pictures.insert(row);
    }
    assert!(pictures.len() > 25, "{name}: {} pictures", pictures.len());
}

/// A floor, a ball and `count` crates. The ball stands between the cubes, which are drawn together, so
/// their places on the graphics card are in another order than in the scene.
fn yard(count: usize) -> String {
    let mut t = String::from(
        "[floor]\nTransform y=-1\nScale x=20 y=0.1 z=20\nMesh color=#3a4256\n[ball]\nTransform x=-3 y=1\nMesh shape=sphere color=#ff4040\n",
    );
    for i in 0..count {
        let (x, z) = ((i % 25) as f32 - 12.0, -((i / 25) as f32));
        t += &format!("[crate{i}]\nTransform x={x} z={z} scale=0.7\nMesh color=#c0a060\n");
    }
    t
}

/// Moves the thing with this id to and fro.
fn sway(w: &mut noir_core::World, id: &str, n: u32) {
    let e = noir_core::scene::find(w, id).unwrap();
    w.get_mut::<Transform>(e).unwrap().y = 1.0 + (n * 3 % 17) as f32 * 0.15 + n as f32 * 0.01;
}

#[test]
fn frames_in_a_row_look_as_each_one_alone() {
    in_a_row("two shapes move", &yard(4), |w, n| {
        sway(w, "ball", n);
        sway(w, "crate3", n + 5);
    });
    in_a_row("one of many moves", &yard(400), |w, n| {
        sway(w, "ball", n);
        sway(w, &format!("crate{}", 399 - n * 9), n);
    });
    in_a_row("things come and go", &yard(60), |w, n| {
        sway(w, "ball", n);
        sway(w, "crate59", n);
        let e = noir_core::scene::find(w, &format!("crate{}", n)).unwrap();
        match n % 3 {
            0 => {
                w.despawn(e);
            }
            1 => {
                let new = w.spawn();
                w.insert(
                    new,
                    Transform {
                        y: 2.0 + n as f32 / 20.0,
                        ..Default::default()
                    },
                );
                w.insert(
                    new,
                    Mesh {
                        shape: "sphere".into(),
                        ..w.get::<Mesh>(e).unwrap().clone()
                    },
                );
            }
            _ => w.get_mut::<Mesh>(e).unwrap().shape = "sphere".into(),
        }
    });
    in_a_row(
        "things fly through the view and change color",
        &yard(300),
        |w, n| {
            sway(w, "ball", n);
            for i in 0..6 {
                let e = noir_core::scene::find(w, &format!("crate{}", i * 47 + 3)).unwrap();
                let t = w.get_mut::<Transform>(e).unwrap();
                (t.x, t.y) = (((n * 5 + i * 13) % 80) as f32 - 40.0, 2.0);
                w.get_mut::<Mesh>(e).unwrap().color[1] = (n * 6) as u8;
            }
            if n % 3 == 0 {
                sway(w, "crate200", n);
            }
        },
    );
    in_a_row("nothing changes at times", &yard(30), |w, n| {
        if n % 6 != 5 {
            sway(w, "crate9", n);
        }
    });
    let rig = format!(
        "{}[rig]\nTransform x=2 y=1\nMesh file=\"{RIG}\"\nSkeleton\n[far]\nTransform x=-1 z=-9\nMesh\nLod distance=20 shape=sphere\n",
        yard(30)
    );
    in_a_row("something is animated", &rig, |w, n| {
        sway(w, "ball", n);
        sway(w, "crate7", n);
        let e = noir_core::scene::find(w, "rig").unwrap();
        w.get_mut::<Skeleton>(e).unwrap().time = n as f32 * 0.04;
    });
    let lamp = format!(
        "[sun]\nSun y=1 ambient=0.1\n[lamp]\nTransform y=3 z=2\nMesh shape=sphere\nLight range=12 shadows=true\n[glass]\nTransform x=1 y=1 z=3\nMesh color=#4080c080\n{}",
        yard(30)
    );
    in_a_row("a lamp and glass", &lamp, |w, n| {
        sway(w, "ball", n);
        sway(w, "crate12", n + 3);
        if n % 4 == 0 {
            sway(w, "lamp", n);
            sway(w, "glass", n);
        }
    });
    in_a_row("the camera moves at times", &yard(200), |w, n| {
        sway(w, "crate50", n);
        sway(w, "ball", n);
        if n / 5 % 2 == 1 {
            let c = w.entities_with::<Camera3d>()[0];
            w.get_mut::<Camera3d>(c).unwrap().tx = n as f32 / 4.0 - 5.0;
        }
    });
}
