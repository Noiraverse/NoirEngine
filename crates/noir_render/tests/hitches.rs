//! How long the slowest frame takes when something shows for the first time. Run it with
//!
//! `cargo test --release -p noir_render --test hitches -- --ignored --nocapture`
//!
//! Set `NOIR_FONT` to a font file with many letters. `NOIR_AHEAD=1` measures only what a game in a
//! window does, and `NOIR_AHEAD=0` only what happens without that. Fonts stay in memory, and the
//! graphics driver may keep shaders, so only one of the two in a program is like a first start.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use noir_core::components::{Camera2d, Image, Position, Sprite, Text};
use noir_core::scene::{Registry, load};
use noir_core::space::{Camera3d, Mesh, Post, Transform};
use noir_core::{Rng, World};
use noir_render::{Offscreen, scene_frame_in, write_png};

const MODELS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/models");
/// Rules and physics need time in a frame too, so drawing should leave most of it.
const FRAME: Duration = Duration::from_millis(5);

struct Game {
    screen: Offscreen,
    dir: PathBuf,
}

impl Game {
    /// Gathers and draws a frame. Says how long that kept the game busy, without the time that
    /// the graphics card takes.
    fn frame(&mut self, world: &World) -> f64 {
        let start = Instant::now();
        let frame = scene_frame_in(world, [320.0, 180.0], [0, 0, 0, 255], &self.dir);
        let gpu = &self.screen.gpu;
        let view = self.screen.target().create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let renderer = &mut self.screen.renderer;
        renderer.draw(&gpu.device, &gpu.queue, &mut encoder, &view, &frame);
        gpu.queue.submit([encoder.finish()]);
        let busy = start.elapsed();
        gpu.device
            .poll(noir_render::wgpu::PollType::wait_indefinitely())
            .unwrap();
        std::thread::sleep(FRAME.saturating_sub(start.elapsed()));
        busy.as_secs_f64() * 1000.0
    }

    /// Plays `count` frames, each after `change`.
    fn play(
        &mut self,
        name: &str,
        world: &mut World,
        count: usize,
        change: impl Fn(&mut World, usize),
    ) {
        let play = |n| {
            change(world, n);
            self.frame(world)
        };
        let mut times: Vec<f64> = (0..count).map(play).collect();
        let slow = |i: &usize| times[*i];
        let at = (0..count)
            .max_by(|a, b| slow(a).total_cmp(&slow(b)))
            .unwrap();
        times.sort_by(f64::total_cmp);
        let (usual, slowest) = (times[count / 2], times[count - 1]);
        println!("{name:36} usual {usual:6.2} ms, slowest {slowest:7.2} ms (frame {at})");
    }
}

fn scene(text: &str) -> World {
    let text = format!("noir-scene 1\n{text}");
    load(&text, &Registry::new(), 0).unwrap().world
}

#[test]
#[ignore = "prints times"]
fn first_times() {
    let dir = std::env::temp_dir().join(format!("noir-hitches-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let font = std::env::var("NOIR_FONT").unwrap_or(format!("{MODELS}/test.ttf"));
    std::fs::copy(font, dir.join("title.ttf")).unwrap();
    std::fs::copy(Path::new(MODELS).join("rig.gltf"), dir.join("rig.gltf")).unwrap();
    let mut rng = Rng::new(3);
    for i in 0..12 {
        let mut dot = |_| [rng.next_u32() as u8 & 0xf0, 30, 9, 255];
        let px: Vec<u8> = (0..512 * 512).flat_map(&mut dot).collect();
        write_png(&dir.join(format!("{i}.png")), 512, 512, &px).unwrap();
    }
    std::fs::write(dir.join("later.scene"), "Camera3d\nPost\n").unwrap();
    let only = std::env::var("NOIR_AHEAD").ok().map(|v| v == "1");
    for ahead in [false, true] {
        if only.is_some_and(|o| o != ahead) {
            continue;
        }
        println!(
            "\n{}",
            ["everything when it's needed", "with Renderer::hurry"][usize::from(ahead)]
        );
        let screen = Offscreen::new(640, 360).unwrap();
        println!("{}", screen.gpu.adapter_name());
        let mut game = Game {
            screen,
            dir: dir.clone(),
        };
        if ahead {
            let Offscreen { gpu, renderer, .. } = &mut game.screen;
            let start = Instant::now();
            renderer.hurry(gpu, Some(&dir));
            println!(
                "hurry itself: {:.2} ms",
                start.elapsed().as_secs_f64() * 1000.0
            );
        }
        game.play("an empty scene", &mut scene(""), 400, |_, _| ());
        text(&mut game);
        let mut world = scene("[a]\nPosition x=50 y=50\nSprite w=9 h=9\n");
        let e = world.entities_with::<Sprite>()[0];
        game.play("a new image of 512x512", &mut world, 120, |w, n| {
            if n % 10 == 0 {
                let file = format!("{}.png", n / 10);
                w.insert(
                    e,
                    Image {
                        file,
                        ..Default::default()
                    },
                );
            }
        });
        space(&mut game);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

fn text(game: &mut Game) {
    let mut world = scene("");
    for i in 0..100 {
        let e = world.spawn();
        let (x, y) = ((i % 10 * 30 + 20) as f32, (i / 10 * 17 + 9) as f32);
        world.insert(e, Position { x, y });
        let text = Text {
            text: "0".into(),
            size: 1.0,
            color: [255; 4],
            font: "title.ttf".into(),
        };
        world.insert(e, text);
    }
    let each = |change: fn(&mut Text, usize, usize)| {
        move |w: &mut World, n: usize| {
            for (i, e) in w.entities_with::<Text>().into_iter().enumerate() {
                change(w.get_mut::<Text>(e).unwrap(), n, i);
            }
        }
    };
    let numbers = each(|t, n, i| t.text = format!("-{}", (n * 7919 + i * 104_729) % 100_000));
    game.play("100 numbers that change", &mut world, 200, numbers);
    let grow = each(|t, n, i| t.size = 0.5 + ((n + i * 7) % 60) as f32 / 12.0);
    game.play("100 numbers that grow", &mut world, 200, grow);
    let new = each(|t, n, i| {
        t.size = 1.0;
        let c = char::from_u32(0xa1 + (n * 3 + i % 3) as u32 % 1500);
        t.text = c.unwrap().to_string().repeat(4);
    });
    game.play("letters nobody has seen", &mut world, 200, new);
    let mut world = scene(
        "[c]\nCamera2d zoom=1\n[t]\nPosition x=160 y=90\nText text=\"Tiếng Việt: Ừ, đường phố, ngõ hẻm\" size=2 font=title.ttf\n",
    );
    let c = world.entities_with::<Camera2d>()[0];
    game.play("a camera that zooms in", &mut world, 200, |w, n| {
        w.get_mut::<Camera2d>(c).unwrap().zoom = 1.0 + n as f32 / 40.0;
    });
}

fn space(game: &mut Game) {
    let mut world = scene("[cam]\nCamera3d y=6 z=12\n[m]\nTransform\nMesh shape=cube\n");
    let e = world.entities_with::<Mesh>()[0];
    let c = world.entities_with::<Camera3d>()[0];
    game.play("the first 3D frame", &mut world, 5, |_, _| ());
    let w = &mut world;
    game.play("the first see-through mesh", w, 5, |w, _| {
        w.get_mut::<Mesh>(e).unwrap().color[3] = 90;
    });
    game.play("the first mirrored mesh", w, 5, |w, _| {
        w.get_mut::<Transform>(e).unwrap().scale = -1.0;
    });
    game.play("the first model", w, 20, |w, _| {
        let mesh = w.get_mut::<Mesh>(e).unwrap();
        (mesh.file, mesh.shape) = ("rig.gltf".into(), String::new());
    });
    game.play("the first post effects", w, 5, |w, _| {
        w.insert(c, Post::default());
    });
}
