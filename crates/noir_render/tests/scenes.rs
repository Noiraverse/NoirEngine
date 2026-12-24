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

#[test]
fn tiles_draw_their_cell_of_the_sheet() {
    let Some(mut gpu) = offscreen(640, 360) else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("noir_tiles_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Two cells of 2x2 pixels: red over blue, then all white.
    let (r, b, w) = ([255, 0, 0, 255], [0, 0, 255, 255], [255; 4]);
    let px = [r, r, w, w, b, b, w, w].concat();
    noir_render::write_png(&dir.join("sheet.png"), 4, 2, &px).unwrap();
    let text = "noir-scene 1\nview 64 36\nclear #000000\n[m]\nPosition\n\
                Tilemap file=m.txt tile=16 image=sheet.png cols=2 legend=\"=@0 #@1#00ff00 .#ffff00\"\n";
    let mut s = scene::load(text, &Registry::new(), 0).unwrap();
    let e = scene::find(&s.world, "m").unwrap();
    let map = s.world.get_mut::<noir_core::tilemap::Tilemap>(e).unwrap();
    map.fill("=#. =\n");
    let f = scene_frame_fit(&s.world, s.view, s.clear, &dir, 16.0 / 9.0);
    let shot = Shot(gpu.render(&f).unwrap());
    std::fs::remove_dir_all(&dir).ok();
    // A tile is 160 pixels wide here, so its image's rows are 80 tall.
    for (x, y, want) in [
        (2, 2, [255, 0, 0]),
        (157, 77, [255, 0, 0]),
        (157, 82, [0, 0, 255]),
        (162, 2, [0, 255, 0]),
        (317, 157, [0, 255, 0]),
        (400, 80, [255, 255, 0]),
        (500, 80, [0, 0, 0]),
        (400, 200, [0, 0, 0]),
    ] {
        assert!(close(shot.at(x, y), want), "{x},{y}: {:?}", shot.at(x, y));
    }
}

/// The square of `tex.gltf` under another material, with one-color images
/// `a.png` and `b.png`, drawn under a sun from the upper right.
struct Surface(PathBuf, String);

impl Surface {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("noir_maps_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let square = std::fs::read_to_string(models().join("tex.gltf")).unwrap();
        Surface(dir, square)
    }

    /// The middle pixel. `material` goes into the glTF, `images` are a's and b's colors.
    fn draw(&self, o: &mut Offscreen, material: &str, images: [[u8; 3]; 2], more: &str) -> [u8; 3] {
        let cut = |s: &str, from: &str, to: &str, new: &str| {
            let i = s.find(from).unwrap();
            let j = i + s[i..].find(to).unwrap();
            format!("{}{new}{}", &s[..i], &s[j..])
        };
        for (name, [r, g, b]) in ["a.png", "b.png"].iter().zip(images) {
            noir_render::write_png(&self.0.join(name), 1, 1, &[r, g, b, 255]).unwrap();
        }
        let s = cut(
            &self.1,
            "\"images\"",
            "\"materials\"",
            "\"images\": [{\"uri\": \"a.png\"}, {\"uri\": \"b.png\"}], \"textures\": [{\"source\": 0}, {\"source\": 1}], ",
        );
        let s = cut(
            &s,
            "\"materials\"",
            "\"buffers\"",
            &format!("\"materials\": [{{{material}}}], "),
        );
        // A name of its own each time, because the renderer keeps what it has read.
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::fs::write(self.0.join(format!("{n}.gltf")), s).unwrap();
        let scene = format!(
            "noir-scene 1\nclear #000000\n[c]\nCamera3d x=0 y=0 z=2 fov=50\n[sun]\nSun x=-0.6 y=-0.3 z=-0.7 ambient=0.2 shadows=false\n[m]\n{}\n",
            more.replace("MODEL", &format!("Mesh file={n}.gltf"))
        );
        Shot(o.render(&frame(&scene, &self.0, 16.0 / 9.0)).unwrap()).at(320, 180)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

const WHITE: [[u8; 3]; 2] = [[255; 3]; 2];
const MATTE: &str = "\"pbrMetallicRoughness\": {\"metallicFactor\": 0}";

#[test]
fn a_normal_map_shades_like_a_turned_surface() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let s = Surface::new();
    let bumpy = format!("{MATTE}, \"normalTexture\": {{\"index\": 0}}");
    // Texels leaning 45 degrees right, up and left, and how far a flat square must turn to match.
    for (texel, model, turned) in [
        ([128, 128, 255], "Transform\nMODEL", "Transform"),
        ([218, 128, 218], "Transform\nMODEL", "Transform yaw=45"),
        ([128, 218, 218], "Transform\nMODEL", "Transform pitch=-45"),
        ([38, 128, 218], "Transform\nMODEL", "Transform yaw=-45"),
        // Seen in a mirror, a lean to the right is one to the left.
        (
            [218, 128, 218],
            "Transform\nScale x=-1\nMODEL",
            "Transform yaw=-45",
        ),
        // Turned on its side, right becomes up.
        (
            [218, 128, 218],
            "Transform roll=90\nMODEL",
            "Transform pitch=-45",
        ),
    ] {
        let got = s.draw(&mut o, &bumpy, [texel, [0; 3]], model);
        let want = s.draw(&mut o, MATTE, WHITE, &format!("{turned}\nMODEL"));
        assert!(
            close(got, want),
            "{texel:?} {model}: {got:?}, want {want:?}"
        );
    }
}

#[test]
fn materials_use_every_map() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let s = Surface::new();
    let plain = "Transform\nMODEL";
    // Roughness 0.5 in green and metal in blue, against the same numbers on the Mesh.
    let rough = "\"pbrMetallicRoughness\": {\"metallicRoughnessTexture\": {\"index\": 0}, \"baseColorTexture\": {\"index\": 1}}";
    let gold = [[0, 128, 255], [255, 200, 80]];
    let got = s.draw(&mut o, rough, gold, plain);
    let same = "Transform\nMODEL metallic=1 roughness=0.502";
    let want = s.draw(
        &mut o,
        "\"pbrMetallicRoughness\": {\"baseColorTexture\": {\"index\": 1}}",
        gold,
        same,
    );
    assert!(close(got, want), "{got:?}, want {want:?}");
    let over = s.draw(
        &mut o,
        rough,
        gold,
        "Transform\nMODEL metallic=0 roughness=1",
    );
    assert!(!close(got, over), "the Mesh's own numbers win: {over:?}");
    // On black, only the glow is left.
    let glow = "\"pbrMetallicRoughness\": {\"baseColorFactor\": [0,0,0,1], \"metallicFactor\": 0}, \"emissiveFactor\": [1,1,0], \"emissiveTexture\": {\"index\": 0}";
    let got = s.draw(&mut o, glow, [[200, 90, 250], [0; 3]], plain);
    let dark = s.draw(&mut o, glow, [[0; 3]; 2], plain);
    assert!(
        got[0].abs_diff(200) < 12 && got[1].abs_diff(90) < 12,
        "{got:?}"
    );
    assert_eq!(got[2], dark[2], "blue's factor is 0");
    // Occlusion takes away sky light only.
    let shade = format!("{MATTE}, \"occlusionTexture\": {{\"index\": 0}}");
    let (open, shut) = (
        s.draw(&mut o, &shade, WHITE, plain),
        s.draw(&mut o, &shade, [[0; 3]; 2], plain),
    );
    assert!(shut[0] > 60 && open[0] > shut[0] + 5, "{open:?} {shut:?}");
    // Unlit keeps its color, whatever the sun does.
    let flat = format!("{MATTE}, \"extensions\": {{\"KHR_materials_unlit\": {{}}}}").replace(
        "\"metallicFactor\": 0",
        "\"metallicFactor\": 0, \"baseColorTexture\": {\"index\": 0}",
    );
    let got = s.draw(&mut o, &flat, [[30, 180, 90], [0; 3]], plain);
    assert!(close(got, [30, 180, 90]), "{got:?}");
}

#[test]
fn touch_controls_sit_over_the_scene_and_light_up() {
    use noir_core::touch::{Phase, Touches, controls};
    let Some(mut gpu) = offscreen(640, 360) else {
        return;
    };
    let s = scene::load(
        "noir-scene 1\nview 320 180\nclear #000000\nbind left A\nbind right D\nbind jump Space\n[hero]\nPosition x=160 y=90\nSprite w=20 h=20 color=#ff0000\n",
        &Registry::new(),
        0,
    )
    .unwrap();
    let screen = [640.0, 360.0];
    let pads = controls(&s.world, &s.binds, screen);
    let mut fingers = Touches::default();
    let shoot = |fingers: &Touches, gpu: &mut Gpu| {
        let mut f = scene_frame_fit(&s.world, s.view, s.clear, Path::new("."), 640.0 / 360.0);
        noir_render::draw_touch_controls(&mut f, &pads, fingers, screen);
        Shot(gpu.render(&f).unwrap())
    };
    // The middle of the pad's right arm, and a corner of the jump button.
    let [px, py] = pads[0].center;
    let arm = [(px + pads[0].r * 0.66) as usize, py as usize];
    let [bx, by] = pads[1].center;
    let button = [
        (bx - pads[1].r * 0.8) as usize,
        (by - pads[1].r * 0.8) as usize,
    ];

    let idle = shoot(&fingers, &mut gpu);
    let dim = idle.at(arm[0], arm[1])[0];
    assert!(dim > 20 && idle.at(button[0], button[1])[0] > 20);
    assert!(idle.at(320, 180)[0] > 200, "the hero is hidden");
    assert_eq!(idle.at(320, 300), [0, 0, 0], "nothing between the controls");

    fingers.touch(&pads, 1, Phase::Start, [arm[0] as f32, arm[1] as f32]);
    let held = shoot(&fingers, &mut gpu);
    assert!(
        held.at(arm[0], arm[1])[0] > dim + 40,
        "the held arm is brighter"
    );
    assert_eq!(held.at(button[0], button[1]), idle.at(button[0], button[1]));
}

/// Where anything is drawn, as left, top, right and bottom in pixels.
fn drawn(rgba: &[u8], w: usize) -> [usize; 4] {
    let lit = rgba.chunks(4).enumerate().filter(|(_, c)| c[0] > 100);
    lit.fold([usize::MAX, usize::MAX, 0, 0], |b, (i, _)| {
        let (x, y) = (i % w, i / w);
        [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
    })
}

#[test]
fn a_margin_keeps_the_whole_text_on_the_screen() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    // The view is 320 x 180, so 4 units are 8 pixels.
    let mut at = |lines: &str| {
        let scene = format!("noir-scene 1\n[c]\nCamera2d x=70 y=-20 zoom=3\n[a]\n{lines}\n");
        drawn(&draw(&mut o, &scene).0, 640)
    };
    for text in ["B", "SCORE 1234567"] {
        for (font, near) in [("", 1), (" font=test.ttf", 8)] {
            let text = format!("Text text=\"{text}\"{font}\nMargin\n");
            let [left, top, ..] = at(&format!("{text}Anchor x=0 y=0"));
            assert!(
                (8..=8 + near).contains(&left) && (8..=8 + near).contains(&top),
                "{text} {left} {top}"
            );
            let [.., right, bottom] = at(&format!("{text}Anchor x=1 y=1 dx=3"));
            let (right, bottom) = (640 - 1 - right, 360 - 1 - bottom);
            assert!(
                (7..=8 + near).contains(&right) && (7..=8 + near).contains(&bottom),
                "{text} {right} {bottom}"
            );
            // Away from the edges it changes nothing.
            let middle = format!("{text}Anchor x=0.5 y=0.5 dy=9");
            assert_eq!(at(&middle), at(&middle.replace("Margin\n", "")));
        }
    }
    let wide = at("Sprite w=50 h=20\nMargin size=10\nAnchor x=1 y=0");
    assert_eq!(wide, [520, 20, 619, 59]);
    let [left, _, right, _] = at("Sprite w=400 h=20\nMargin\nAnchor x=0.9");
    assert_eq!((left, right), (0, 639));
}

/// A floor in the dark, with these lines.
fn dark(more: &str) -> String {
    format!(
        "noir-scene 1\nview 320 180\nclear #000000\n[c]\nCamera3d x=0 y=9 z=0.01 ty=0\n\
         [s]\nSun ambient=0 shadows=false x=0 y=1 z=0\n[floor]\nTransform scale=30\nMesh shape=plane\n{more}"
    )
}

#[test]
fn a_lamp_casts_shadows_all_around() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    // A room of six walls, with a lamp in the middle and a box between the lamp and each wall.
    let ways = [
        [1, 0, 0],
        [-1, 0, 0],
        [0, 1, 0],
        [0, -1, 0],
        [0, 0, 1],
        [0, 0, -1],
    ];
    for (i, [x, y, z]) in ways.into_iter().enumerate() {
        // The camera looks past the box from beside the lamp.
        let (cx, cy, cz) = if y == 0 { (0, 2, 0) } else { (2, 0, 0) };
        let mut at = |light: &str| {
            let text = format!(
                "noir-scene 1\nclear #000000\n[c]\nCamera3d x={cx} y={cy} z={cz} tx={} ty={} tz={} fov=70\n\
                 [s]\nSun ambient=0 shadows=false x={} y={} z={}\n\
                 [lamp]\nTransform\nMesh shape=sphere\nLight range=30 {light}\n\
                 [wall]\nTransform x={} y={} z={} scale=8\nMesh\n\
                 [box]\nTransform x={} y={} z={}\nMesh\n",
                x * 6,
                y * 6,
                z * 6,
                -x,
                -y,
                -z,
                x * 10,
                y * 10,
                z * 10,
                x * 3,
                y * 3,
                z * 3,
            );
            draw(&mut o, &text)
        };
        let (with, without) = (at("shadows=true"), at("shadows=false"));
        let darker = |s: &Shot, t: &Shot| {
            let sum = |s: &Shot| s.0.chunks(4).map(|c| u64::from(c[0])).sum::<u64>();
            sum(t) as f64 / sum(s) as f64
        };
        let d = darker(&with, &without);
        assert!(d > 1.02, "way {i}: {d}");
        // What the box doesn't cover stays as bright, so nothing shadows itself.
        let same = with.0.chunks(4).zip(without.0.chunks(4));
        let same = same.filter(|(a, b)| a[0].abs_diff(b[0]) <= 2).count();
        assert!(same > 640 * 360 * 6 / 10, "way {i}: {same}");
    }
}

#[test]
fn a_spot_casts_a_shadow_and_lights_the_rest_as_before() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let mut at = |light: &str, more: &str| {
        draw(
            &mut o,
            &dark(&format!(
                "[l]\nTransform x=-3 y=6 pitch=-90\nMesh\nLight kind=spot angle=50 range=20 {light}\n{more}"
            )),
        )
    };
    let block = "[b]\nTransform x=-1 y=3\nMesh shape=cube\n";
    let (plain, shaded) = (at("", block), at("shadows=true", block));
    let changed: Vec<_> = plain
        .0
        .chunks(4)
        .zip(shaded.0.chunks(4))
        .enumerate()
        .filter(|(_, (a, b))| a[0] > b[0] + 20)
        .map(|(i, _)| (i % 640, i / 640))
        .collect();
    // The shadow lies on the side away from the light, and not on the other.
    assert!(changed.len() > 500, "{}", changed.len());
    assert!(
        changed.iter().all(|(x, _)| *x > 270),
        "{:?}",
        changed.iter().min()
    );
    // Nothing is in the way: the same picture.
    let (a, b) = (at("", ""), at("shadows=true", ""));
    let off =
        a.0.iter()
            .zip(&b.0)
            .filter(|(a, b)| a.abs_diff(**b) > 1)
            .count();
    assert_eq!(off, 0);
}

#[test]
fn the_sun_has_a_color_and_a_mesh_can_shine_by_itself() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    let wall = |sun: &str, mesh: &str| {
        format!(
            "noir-scene 1\nclear #000000\n[camera]\nCamera3d x=0 y=0 z=2\n[sun]\nSun x=0 y=0 z=-1 {sun}\n[wall]\nTransform\nMesh color=#c08040 {mesh}\n"
        )
    };
    let mut middle = |sun: &str, mesh: &str| draw(&mut o, &wall(sun, mesh)).at(320, 180);
    let full = middle("ambient=0", "");
    assert_eq!(middle("ambient=0 intensity=1 color=#ffffff", ""), full);
    let red = middle("ambient=0 color=#ff0000", "");
    assert!(red[0] == full[0] && red[1] == 0 && red[2] == 0, "{red:?}");
    let half = middle("ambient=0 intensity=0.5", "");
    assert!(
        half[0] < full[0] && half[0] > full[0] / 2,
        "{half:?} {full:?}"
    );
    assert_eq!(middle("ambient=0 intensity=0", ""), [0, 0, 0]);
    // A little of what shines everywhere stays without the sun.
    assert!(middle("ambient=0.2 intensity=0", "")[0] > 20);
    assert!(close(
        middle("ambient=0 intensity=0", "lit=false"),
        [0xc0, 0x80, 0x40]
    ));
}

#[test]
fn a_cut_out_part_casts_the_shadow_of_what_is_left() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    // A disc cut out of a square, over a floor. Each light has the middle of its shadow, and a
    // place that only a corner of the square would cover.
    let sun = "[sun]\nSun x=0.3 y=-1 z=0.6 ambient=0.2\n";
    let lamp = "[sun]\nSun intensity=0\n\
                [lamp]\nTransform x=-1 y=5 z=-2\nLight range=20 shadows=true intensity=4\n";
    for (light, middle, corner) in [
        (sun, (338, 187), (287, 213)),
        (lamp, (340, 185), (262, 225)),
    ] {
        let s = draw(
            &mut o,
            &format!(
                "noir-scene 1\n[camera]\nCamera3d y=6 z=9\n{light}\
                 [floor]\nTransform scale=14\nMesh shape=plane color=#c0c0c0\n\
                 [disc]\nTransform y=2 z=-1 pitch=-90 scale=4\nMesh file=mask.gltf\n"
            ),
        );
        let (dark, lit) = (s.at(middle.0, middle.1), s.at(corner.0, corner.1));
        assert!(dark[0] + 40 < lit[0], "{light}: {dark:?} {lit:?}");
    }
}

#[test]
fn a_2d_light_stops_at_things_with_a_shadow() {
    let Some(mut o) = offscreen(640, 360) else {
        return;
    };
    // Pixels are half a unit. The light is in the middle, with a box on its right and a round thing
    // below. The one on its left has no shadow.
    let scene = |light: &str| {
        format!(
            "noir-scene 1\n[night]\nLighting2d ambient=0\n\
             [floor]\nPosition x=160 y=90\nSprite w=320 h=180\n\
             [box]\nPosition x=200 y=90\nSprite w=20 h=20\nShadow depth=5\n\
             [disc]\nPosition x=160 y=130\nSprite w=20 h=20\nShadow round=true depth=5\n\
             [none]\nPosition x=120 y=90\nSprite w=20 h=20\n\
             [lamp]\nPosition x=160 y=90\nSprite w=6 h=6\nShadow\nLight2d radius=150 {light}\n"
        )
    };
    let s = draw(&mut o, &scene(""));
    let all = draw(&mut o, &scene("shadows=false"));
    let at = |s: &Shot, x: usize, y: usize| s.at(x * 2, y * 2)[0];
    for (what, x, y, lit) in [
        ("in front of the box", 187, 90, true),
        ("the near edge of the box", 191, 90, true),
        ("the far side of the box", 206, 90, false),
        ("behind the box", 230, 90, false),
        ("beside its shadow", 230, 60, true),
        ("behind the disc", 160, 150, false),
        // The light passes the corner that a box would have there.
        ("beside the shadow of the disc", 178, 150, true),
        ("behind the thing without a shadow", 90, 90, true),
    ] {
        let (light, full) = (at(&s, x, y), at(&all, x, y));
        assert!(full > 60, "{what}: {full}");
        if lit {
            assert!(light > full / 2, "{what}: {light} of {full}");
        } else {
            assert!(light < 8, "{what}: {light} of {full}");
        }
    }
}
