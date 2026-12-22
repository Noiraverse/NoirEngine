//! Draws small scenes and checks a few pixels of each. Colors are compared
//! loosely, since GPUs and drivers round differently. The models in
//! `tests/models` are cubes and squares with one glTF feature each, and
//! `test.ttf` has only a square A and a tall B.

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use noir_core::scene::{self, Registry};
use noir_render::{Frame, Offscreen, scene_frame_fit};

const CAMERA: &str = "noir-scene 1\nclear #203040\n[camera]\nCamera3d x=0 y=0 z=4 fov=50\n\
                      [sun]\nSun x=-0.3 y=-1 z=-0.6 ambient=0.25\n";

/// Held by a test while it has a GPU device open. With many devices starting
/// and stopping at once, this file crashed (SIGSEGV) under CI's newer lavapipe,
/// and a game only ever has one.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A renderer, and the lock, which is let go after the renderer is dropped.
struct Gpu(Offscreen, #[allow(dead_code)] MutexGuard<'static, ()>);

impl Deref for Gpu {
    type Target = Offscreen;
    fn deref(&self) -> &Offscreen {
        &self.0
    }
}

impl DerefMut for Gpu {
    fn deref_mut(&mut self) -> &mut Offscreen {
        &mut self.0
    }
}

fn offscreen(w: u32, h: u32) -> Option<Gpu> {
    let lock = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    match Offscreen::new(w, h) {
        Ok(o) => Some(Gpu(o, lock)),
        Err(e) => {
            assert!(e.0.contains("WARP") && e.0.contains("lavapipe"), "{e}");
            eprintln!("skipped: {e}");
            None
        }
    }
}

fn frame(text: &str, dir: &Path, aspect: f32) -> Frame {
    let s = scene::load(text, &Registry::new(), 0).unwrap();
    scene_frame_fit(&s.world, s.view, s.clear, dir, aspect)
}

/// A 640x360 picture.
struct Shot(Vec<u8>);

impl Shot {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * 640 + x) * 4;
        [self.0[i], self.0[i + 1], self.0[i + 2]]
    }

    /// The middle column of the pixels that pass `f`.
    fn middle(&self, f: fn([u8; 3]) -> bool) -> usize {
        let xs: Vec<usize> = (0..640 * 360)
            .filter(|i| f(self.at(i % 640, i / 640)))
            .map(|i| i % 640)
            .collect();
        assert!(!xs.is_empty(), "no such pixels");
        (xs.iter().min().unwrap() + xs.iter().max().unwrap()) / 2
    }
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 6)
}

fn models() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/models")
}

fn draw(o: &mut Offscreen, text: &str) -> Shot {
    Shot(o.render(&frame(text, &models(), 16.0 / 9.0)).unwrap())
}

/// `CAMERA` with a model turned by `yaw`.
fn model(o: &mut Offscreen, file: &str, yaw: f32) -> Shot {
    draw(
        o,
        &format!("{CAMERA}[m]\nTransform yaw={yaw}\nMesh file={file}.gltf\n"),
    )
}

#[test]
fn a_sphere_stays_round_in_a_window_of_any_shape() {
    let text = "noir-scene 1\nclear #000000\n[c]\nCamera3d x=0 y=0 z=5 fov=50\n[sun]\nSun ambient=1\n\
                [m]\nTransform\nMesh shape=sphere color=#ff0000\n";
    for (w, h) in [(640u32, 360u32), (640, 480), (840, 360), (360, 640)] {
        let Some(mut o) = offscreen(w, h) else { return };
        let px = o
            .render(&frame(text, Path::new("."), w as f32 / h as f32))
            .unwrap();
        let red: Vec<(u32, u32)> = (0..w * h)
            .filter(|i| px[*i as usize * 4] > 100)
            .map(|i| (i % w, i / w))
            .collect();
        let span = |f: fn(&(u32, u32)) -> u32| {
            red.iter().map(f).max().unwrap() - red.iter().map(f).min().unwrap()
        };
        let (wide, tall) = (span(|p| p.0), span(|p| p.1));
        assert!(wide.abs_diff(tall) <= 3, "{wide}x{tall} at {w}x{h}");
    }
}

#[test]
fn a_camera_can_look_straight_down_and_up() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    for y in [10, -10] {
        // Blue lies toward -Z of the red cube, which is up on screen looking down and down looking up.
        let s = draw(
            &mut o,
            &format!(
                "noir-scene 1\n[c]\nCamera3d x=0 y={y} z=0\n[sun]\nSun ambient=1\n\
                 [m]\nTransform\nMesh shape=cube color=#ff0000\n\
                 [n]\nTransform z=-2\nMesh shape=cube color=#0000ff\n"
            ),
        );
        assert!(s.at(320, 180)[0] > 100, "y={y}: {:?}", s.at(320, 180));
        let (above, below) = (s.at(320, 180 - 62), s.at(320, 180 + 62));
        let blue = if y > 0 { above } else { below };
        assert!(blue[2] > 100, "y={y}: {above:?} {below:?}");
    }
}

#[test]
fn glass_shows_what_is_behind_it_in_any_file_order() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let parts = [
        "[near]\nTransform z=2\nMesh shape=cube color=#0000ff60\n",
        "[far]\nTransform z=1 x=0.1\nMesh shape=sphere color=#00ff0060\n",
        "[wall]\nTransform\nScale x=3 y=3\nMesh shape=cube color=#ff0000\n",
    ];
    let shots = [[0, 1, 2], [2, 1, 0], [1, 2, 0]].map(|order| {
        let scene: String = order.map(|i| parts[i]).concat();
        draw(&mut o, &format!("{CAMERA}{scene}")).at(320, 180)
    });
    assert!(shots[0][0] > 80, "the wall is hidden: {shots:?}");
    assert!(
        close(shots[0], shots[1]) && close(shots[0], shots[2]),
        "{shots:?}"
    );
}

#[test]
fn a_mesh_on_a_joint_moves_with_it() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let shots = [0.0, 0.95].map(|t| {
        draw(
            &mut o,
            &format!(
                "noir-scene 1\nclear #203040\n[c]\nCamera3d x=0 y=2 z=12\n\
                 [h]\nTransform\nMesh file=rig.gltf\nSkeleton speed=0 time={t}\n"
            ),
        )
    });
    let [body, sword] = [
        |c: [u8; 3]| c[2] > 120 && c[0] < 90 && c[1] < 90,
        |c: [u8; 3]| c[0] > 120 && c[1] < 90 && c[2] < 90,
    ]
    .map(|f| shots[1].middle(f) as i32 - shots[0].middle(f) as i32);
    assert!(
        body > 50 && (body - sword).abs() < 6,
        "body {body}, sword {sword}"
    );
}

#[test]
fn mirrored_and_flat_meshes_are_lit_like_any_other() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let mut cube = |more: &str| {
        draw(
            &mut o,
            &format!("{CAMERA}[m]\n{more}\nMesh shape=cube color=#ff0000\n"),
        )
        .at(320, 180)
    };
    let plain = cube("Transform");
    for mirrored in [
        "Transform\nScale x=-1",
        "Transform\nScale x=-1 y=-1 z=-1",
        "Transform scale=-1",
    ] {
        let c = cube(mirrored);
        assert!(close(plain, c), "{mirrored}: {c:?}, not {plain:?}");
    }
    // Squashed flat, its front face is still a lit square, half a meter farther off.
    let flat = cube("Transform\nScale z=0");
    assert!(close(plain, flat), "{flat:?}, not {plain:?}");
    let (a, b) = (
        model(&mut o, "cube", 30.0).at(330, 180),
        model(&mut o, "mirror", 30.0).at(310, 180),
    );
    assert!(close(a, b), "a mirrored node: {b:?}, not {a:?}");
}

#[test]
fn missing_normals_give_flat_faces() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let (a, b) = (model(&mut o, "cube", 30.0), model(&mut o, "nonormal", 30.0));
    for x in [260, 350] {
        assert!(
            close(a.at(x, 190), b.at(x, 190)),
            "{:?} {:?}",
            a.at(x, 190),
            b.at(x, 190)
        );
    }
}

#[test]
fn gltf_materials_draw_as_the_file_says() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let back = [0x20, 0x30, 0x40];
    // A square seen from behind, whose material shows both sides.
    let c = model(&mut o, "double", 0.0).at(300, 160);
    assert!(!close(c, back), "double-sided: {c:?}");
    // The corner of a cut-out texture, and its middle.
    let s = model(&mut o, "mask", 0.0);
    assert!(close(s.at(278, 138), back), "cut out: {:?}", s.at(278, 138));
    assert!(s.at(320, 180)[1] > 100, "kept: {:?}", s.at(320, 180));
    // Red at 30% over the background.
    let c = model(&mut o, "alphaf", 0.0).at(320, 180);
    assert!(c[0] > 90 && c[0] < 160 && c[2] > 40, "blended: {c:?}");
    // Blue vertex colors on the front.
    let c = model(&mut o, "vcol", 0.0).at(320, 180);
    assert!(c[2] > 100 && c[0] < 10, "vertex colors: {c:?}");
    // Integer positions, a required extension.
    let c = model(&mut o, "quant", 0.0).at(320, 180);
    assert!(!close(c, back), "quantized: {c:?}");
}

#[test]
fn gltf_textures_are_placed_and_sampled_as_the_file_says() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let quarters =
        |s: &Shot| [(290, 150), (350, 150), (290, 210), (350, 210)].map(|p| s.at(p.0, p.1));
    // Red, green, blue and yellow quarters; the transform shows only the red one.
    let [r, g, b, _] = quarters(&model(&mut o, "tex", 0.0));
    assert!(r[0] > 100 && g[1] > 100 && b[2] > 100, "{r:?} {g:?} {b:?}");
    let q = quarters(&model(&mut o, "xformreq", 0.0));
    assert!(
        q.iter().all(|c| c[0] > 100 && c[1] < 60 && c[2] < 60),
        "{q:?}"
    );
    // Two texels a side with NEAREST: the color holds up to the middle.
    let s = model(&mut o, "nearest", 0.0);
    let (a, b) = (s.at(290, 150), s.at(316, 150));
    assert!(close(a, b), "blurred: {a:?} {b:?}");
}

#[test]
fn anchored_sprites_follow_their_layers() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let c = draw(
        &mut o,
        "noir-scene 1\n[top]\nSprite w=100 h=40 color=#ff0000\nAnchor x=0.5 y=0.5\nLayer order=5\n\
         [under]\nSprite w=60 h=60 color=#00ff00\nAnchor x=0.5 y=0.5\nLayer order=1\n",
    )
    .at(320, 180);
    assert_eq!(c, [255, 0, 0]);
}

#[test]
fn an_edited_sky_or_model_is_swapped_in() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("noir_render_swap_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let scene = format!("{CAMERA}[k]\nSky file=sky.png\n[m]\nTransform\nMesh file=m.gltf\n");
    let write = |color: [u8; 4], model: &str, age: u64| {
        noir_render::write_png(&dir.join("sky.png"), 8, 4, &color.repeat(32)).unwrap();
        std::fs::write(
            dir.join("m.gltf"),
            std::fs::read(models().join(model)).unwrap(),
        )
        .unwrap();
        // Saved seconds apart, without waiting for the clock.
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
        for f in ["sky.png", "m.gltf"] {
            let f = std::fs::File::options()
                .write(true)
                .open(dir.join(f))
                .unwrap();
            f.set_modified(at).unwrap();
        }
    };
    let mut shot = || Shot(o.render(&frame(&scene, &dir, 16.0 / 9.0)).unwrap());
    write([255, 0, 0, 255], "cube.gltf", 10);
    let before = shot();
    write([0, 0, 255, 255], "alphaf.gltf", 5);
    let after = shot();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(before.at(5, 5), [255, 0, 0]);
    assert_eq!(after.at(5, 5), [0, 0, 255], "the sky kept its old image");
    // The cube covers more of the screen than the see-through square lets through.
    assert!(!close(before.at(320, 180), after.at(320, 180)));
}

#[test]
fn a_broken_model_is_an_error_not_a_hang() {
    let dir = std::env::temp_dir().join(format!("noir_render_broken_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cube = std::fs::read_to_string(models().join("cube.gltf")).unwrap();
    let nodes = |new: &str| {
        let (head, tail) = cube.split_once("\"nodes\": [{\"mesh\": 0}]").unwrap();
        format!("{head}\"nodes\": [{new}]{tail}")
    };
    // The last one says the cube has 3 vertices, while its triangles use 24.
    for (text, says) in [
        (
            nodes(r#"{"mesh": 0, "children": [1]}, {"children": [0]}"#),
            "inside itself",
        ),
        (
            nodes(r#"{"mesh": 0, "children": [1, 2]}, {"children": [2]}, {"mesh": 0}"#),
            "two parents",
        ),
        (
            cube.replacen("\"count\": 24", "\"count\": 3", 1),
            "uses vertex",
        ),
    ] {
        assert_ne!(text, cube);
        std::fs::write(dir.join("bad.gltf"), text).unwrap();
        let e = noir_render::model_summary(&dir.join("bad.gltf")).unwrap_err();
        assert!(e.contains(says), "{e}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn black_and_white_pngs_load() {
    for (color, data, want) in [
        (
            png::ColorType::Grayscale,
            vec![0u8, 200],
            [[0, 0, 0, 255], [200, 200, 200, 255]],
        ),
        (
            png::ColorType::GrayscaleAlpha,
            vec![0, 255, 200, 9],
            [[0, 0, 0, 255], [200, 200, 200, 9]],
        ),
    ] {
        let mut file = Vec::new();
        let mut e = png::Encoder::new(&mut file, 2, 1);
        e.set_color(color);
        e.write_header().unwrap().write_image_data(&data).unwrap();
        let (w, h, px) = noir_render::decode_png(&file).unwrap();
        assert_eq!((w, h, px), (2, 1, want.concat()), "{color:?}");
    }
}

#[test]
fn truetype_text_is_as_sharp_when_the_camera_zooms() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let mut hud = |zoom: f32| {
        draw(
            &mut o,
            &format!(
                "noir-scene 1\n[c]\nCamera2d x=0 y=0 zoom={zoom}\n\
                 [h]\nText text=\"ABBA\" size=1.3 font=test.ttf\nAnchor x=0.5 y=0.5\n"
            ),
        )
        .0
    };
    let plain = hud(1.0);
    assert!(plain.chunks(4).any(|c| c[0] > 200), "no text");
    // The camera's arithmetic may move an edge by a hair, not by a blocky pixel.
    let differ = |a: &[u8], b: &[u8]| {
        a.iter()
            .zip(b)
            .filter(|(a, b)| a.abs_diff(**b) > 60)
            .count()
    };
    assert!(differ(&plain, &hud(4.0)) < 20);
}

/// Text that grows adds glyphs to the atlas one by one. Pictures drawn along
/// the way match those of a renderer that never saw the smaller sizes.
#[test]
fn growing_text_draws_the_same_as_new_text() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let scene = |size: f32| {
        format!(
            "noir-scene 1\n[t]\nPosition x=160 y=90\nText text=\"ABA\" size={size} font=test.ttf\n\
             [u]\nPosition x=160 y=170\nText text=\"small\" size=1\n\
             [s]\nPosition x=20 y=20\nSprite w=10 h=10\n"
        )
    };
    for i in 0..160 {
        let text = scene(1.0 + i as f32 * 0.1);
        let grown = draw(&mut o, &text);
        if i % 53 == 0 || i == 159 {
            let new = draw(&mut Offscreen::new(640, 360).unwrap(), &text);
            assert!(grown.0 == new.0, "step {i} differs");
        }
    }
}
