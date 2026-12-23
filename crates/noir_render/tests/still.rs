//! A frame made from what the last one kept looks like one made afresh.

use noir_core::scene::{Registry, Scene, load, save_game};
use noir_core::space::{Camera3d, Lod, Mesh, Scale, Transform};
use noir_core::{Entity, Rng};
use noir_render::{Frame, Offscreen, scene_frame};

#[test]
fn a_frame_after_small_changes_is_as_one_made_afresh() {
    let mut text = String::from("noir-scene 1\n[camera]\nCamera3d y=6 z=12\n[sun]\nSun\n");
    for i in 0..150 {
        let shape = ["cube", "sphere", "plane"][i / 7 % 3];
        let (x, z) = ((i % 15) as f32 - 7.0, (i / 15) as f32 * 3.0 - 12.0);
        let glass = if i % 11 == 0 { "80" } else { "ff" };
        text += &format!(
            "[m{i}]\nTransform x={x} z={z} scale=0.8\nMesh shape={shape} color=#c08040{glass}\n"
        );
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
    for round in 0..120 {
        let w = &mut s.world;
        let some = rng.next_u32() as usize;
        let all: Vec<Entity> = w.entities_with::<Mesh>();
        let e = all[some % all.len()];
        let far = (some >> 8 & 15) as f32 - 8.0;
        match rng.next_u32() % 9 {
            0 => w.get_mut::<Transform>(e).unwrap().x = far,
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
