//! What a glTF file may hold besides plain meshes and skins, on a red square
//! that is drawn from the front.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use noir_render::{Offscreen, model_summary, scene_frame_in};

/// Held while a graphics device is open, as in `scenes.rs`.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A folder of its own for each test.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("noir_gltf_{test}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Accessor 0: the corners of a square from -1 to 1.
        let mut numbers: Vec<f32> = vec![
            -1.0, -1.0, 0.0, 1.0, -1.0, 0.0, -1.0, 1.0, 0.0, 1.0, 1.0, 0.0,
        ];
        // 1: three places. 2: two times. 3: two places, at those times.
        numbers.extend([-4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 4.0, 0.0, 0.0]);
        numbers.extend([0.0, 1.0]);
        numbers.extend([0.0, 0.0, 0.0, 10.0, 0.0, 0.0]);
        // 4: how the square lies in its textures. 5: another way, all in one spot.
        numbers.extend([0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0]);
        numbers.extend([0.75; 8]);
        // 6: every corner follows the first joint, wholly.
        numbers.extend([1.0, 0.0, 0.0, 0.0].repeat(4));
        let mut bytes: Vec<u8> = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
        // 7: joint numbers, 8: corners of two triangles.
        bytes.extend([0; 16]);
        bytes.extend([0, 1, 2, 2, 1, 3, 0, 0]);
        std::fs::write(dir.join("m.bin"), bytes).unwrap();
        // Left half red, right half blue.
        let halves = [255, 0, 0, 255, 0, 0, 255, 255];
        noir_render::write_png(&dir.join("halves.png"), 2, 1, &halves).unwrap();
        std::fs::write(dir.join("green.webp"), GREEN).unwrap();
        Folder(dir)
    }

    /// Writes a model that has these parts beside its buffer.
    fn model(&self, parts: &str) -> PathBuf {
        let mut at = 0;
        let mut views = Vec::new();
        let mut accessors = Vec::new();
        for (kind, component, count, size) in [
            ("VEC3", 5126, 4, 12),
            ("VEC3", 5126, 3, 12),
            ("SCALAR", 5126, 2, 4),
            ("VEC3", 5126, 2, 12),
            ("VEC2", 5126, 4, 8),
            ("VEC2", 5126, 4, 8),
            ("VEC4", 5126, 4, 16),
            ("VEC4", 5121, 4, 4),
            ("SCALAR", 5121, 6, 1),
        ] {
            let i = views.len();
            let long = count * size;
            views.push(format!(
                r#"{{"buffer":0,"byteOffset":{at},"byteLength":{long}}}"#
            ));
            accessors.push(format!(
                r#"{{"bufferView":{i},"componentType":{component},"count":{count},"type":"{kind}","min":[-1,-1,0],"max":[1,1,0]}}"#
            ));
            at += long;
        }
        let text = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"buffers":[{{"uri":"m.bin","byteLength":{at}}}],
            "bufferViews":[{}],"accessors":[{}],{parts}}}"#,
            views.join(","),
            accessors.join(",")
        );
        let file = self.0.join("m.gltf");
        std::fs::write(&file, text).unwrap();
        file
    }

    /// The pixels at these places of a 320 by 180 picture of the model, or
    /// `None` without a graphics card.
    fn draw(&self, more: &str, at: &[(usize, usize)]) -> Option<Vec<[u8; 3]>> {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let mut o = Offscreen::new(320, 180)
            .inspect_err(|e| eprintln!("skipped: {e}"))
            .ok()?;
        let scene = format!(
            "noir-scene 1\nclear #000000\n[c]\nCamera3d x=0 y=0 z=5 fov=50\n[sun]\nSun ambient=1\n\
             [m]\nTransform\nMesh file=m.gltf\n{more}"
        );
        let world = noir_core::scene::load(&scene, &noir_core::scene::Registry::new(), 0)
            .unwrap()
            .world;
        let px = o
            .render(&scene_frame_in(
                &world,
                [320.0, 180.0],
                [0, 0, 0, 255],
                &self.0,
            ))
            .unwrap();
        let pixel = |(x, y): &(usize, usize)| {
            let i = (y * 320 + x) * 4;
            [px[i], px[i + 1], px[i + 2]]
        };
        Some(at.iter().map(pixel).collect())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// One green pixel.
const GREEN: [u8; 36] = [
    82, 73, 70, 70, 28, 0, 0, 0, 87, 69, 66, 80, 86, 80, 56, 76, 15, 0, 0, 0, 47, 0, 0, 0, 0, 7,
    208, 255, 136, 254, 7, 34, 162, 255, 1, 0,
];

const MESH: &str =
    r#""meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":8,"material":0}]}]"#;
const RED: &str =
    r#""materials":[{"pbrMetallicRoughness":{"baseColorFactor":[1,0,0,1],"metallicFactor":0}}]"#;
const ONE: &str = r#""scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}]"#;

fn triangles(file: &Path) -> usize {
    model_summary(file).unwrap().triangles
}

#[test]
fn strips_and_fans_are_triangles_and_points_are_left_out() {
    let f = Folder::new("strips");
    for (mode, want) in [(4, 1), (5, 2), (6, 2)] {
        let mesh = format!(
            r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"mode":{mode}}}]}}]"#
        );
        assert_eq!(
            triangles(&f.model(&format!("{ONE},{mesh}"))),
            want,
            "mode {mode}"
        );
    }
    let points = r#""meshes":[{"primitives":[{"attributes":{"POSITION":0},"mode":0}]}]"#;
    let e = model_summary(&f.model(&format!("{ONE},{points}"))).unwrap_err();
    assert!(e.contains("no triangles"), "{e}");
}

#[test]
fn copies_of_a_mesh_and_hidden_nodes_are_read() {
    let f = Folder::new("copies");
    let nodes = r#""scenes":[{"nodes":[0,1]}],"extensionsRequired":["EXT_mesh_gpu_instancing","KHR_node_visibility"],
        "nodes":[{"mesh":0,"extensions":{"EXT_mesh_gpu_instancing":{"attributes":{"TRANSLATION":1}}}},
                 {"children":[2],"extensions":{"KHR_node_visibility":{"visible":false}}},{"mesh":0,"translation":[90,0,0]}]"#;
    let s = model_summary(&f.model(&format!("{nodes},{MESH},{RED}"))).unwrap();
    assert_eq!((s.triangles, s.min[0], s.max[0]), (6, -5.0, 5.0));
    // Places that the file doesn't have.
    let bad = nodes.replace(r#""TRANSLATION":1"#, r#""TRANSLATION":77"#);
    assert!(model_summary(&f.model(&format!("{bad},{MESH},{RED}"))).is_err());
}

#[test]
fn an_animation_moves_a_model_without_a_skeleton() {
    let f = Folder::new("moves");
    // The second channel moves a material, which isn't a node.
    let slide = r#""animations":[{"samplers":[{"input":2,"output":3}],"channels":[{"sampler":0,"target":{"node":0,"path":"translation"}},
        {"sampler":0,"target":{"path":"pointer","extensions":{"KHR_animation_pointer":{"pointer":"/materials/0/emissiveFactor"}}}}]}]"#;
    f.model(&format!("{ONE},{MESH},{RED},{slide}"));
    let middle = [(160, 90)];
    let Some(c) = f.draw("", &middle) else { return };
    assert!(c[0][0] > 100, "at rest without a Skeleton: {c:?}");
    let c = f.draw("Skeleton speed=0 time=0\n", &middle).unwrap();
    assert!(c[0][0] > 100, "at the start: {c:?}");
    let c = f.draw("Skeleton speed=0 time=0.99\n", &middle).unwrap();
    assert_eq!(c[0], [0; 3], "it slid away");
}

#[test]
fn each_mesh_follows_its_own_skin() {
    let f = Folder::new("skins");
    let two = r#""scenes":[{"nodes":[0,1,2,3]}],"skins":[{"joints":[2]},{"joints":[3]}],
        "nodes":[{"mesh":0,"skin":0},{"mesh":0,"skin":1},{"translation":[-3,0,0]},{"translation":[3,0,0]}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"JOINTS_0":7,"WEIGHTS_0":6},"indices":8}]}]"#;
    let s = model_summary(&f.model(two)).unwrap();
    assert_eq!((s.min[0], s.max[0]), (-4.0, 4.0));
}

#[test]
fn glass_shows_what_is_behind_it() {
    let f = Folder::new("glass");
    let glass = r#""extensionsRequired":["KHR_materials_transmission"],"materials":[{"extensions":{"KHR_materials_transmission":{"transmissionFactor":1}}}]"#;
    f.model(&format!("{ONE},{MESH},{glass}"));
    let behind = "[b]\nTransform z=-2\nMesh shape=cube color=#ff0000\n";
    let Some(c) = f.draw(behind, &[(160, 90), (130, 90)]) else {
        return;
    };
    let [red, pane] = [c[0], c[1]];
    assert!(red[0] > 200 && red[1] < 180, "the cube shows: {red:?}");
    assert!(pane[0] > 40 && pane[0] < 180, "and the pane too: {pane:?}");
}

#[test]
fn textures_can_lie_in_two_ways_and_be_webp() {
    let f = Folder::new("ways");
    let files = |images: &str, material: &str| {
        let mesh = r#""meshes":[{"primitives":[{"attributes":{"POSITION":0,"TEXCOORD_0":4,"TEXCOORD_1":5},"indices":8,"material":0}]}]"#;
        f.model(&format!("{ONE},{mesh},{images},{material}"));
    };
    // Black, but for a glow that reads the blue half everywhere.
    files(
        r#""images":[{"uri":"halves.png"}],"textures":[{"source":0}]"#,
        r#""materials":[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicFactor":0},"emissiveFactor":[0,0,1],"emissiveTexture":{"index":0,"texCoord":1}}]"#,
    );
    let sides = [(140, 90), (180, 90)];
    let Some(c) = f.draw("", &sides) else { return };
    assert!(c[0][0] > 100 && c[0][2] > 200, "red that glows blue: {c:?}");
    assert!(c[1][0] < 100 && c[1][2] > 200, "blue: {c:?}");
    files(
        r#""extensionsRequired":["EXT_texture_webp"],"images":[{"uri":"green.webp"}],"textures":[{"extensions":{"EXT_texture_webp":{"source":0}}}]"#,
        r#""materials":[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicFactor":0}}]"#,
    );
    let c = f.draw("", &sides).unwrap();
    assert!(c[0][1] > 150 && c[0][0] < 60, "{c:?}");
}

#[test]
fn what_only_refines_a_surface_can_be_left_out() {
    let f = Folder::new("refines");
    let with = |e: &str| {
        f.model(&format!(
            r#""extensionsRequired":["{e}"],{ONE},{MESH},{RED}"#
        ))
    };
    assert_eq!(triangles(&with("KHR_materials_sheen")), 2);
    let e = model_summary(&with("KHR_draco_mesh_compression")).unwrap_err();
    assert!(e.contains("KHR_draco_mesh_compression"), "{e}");
}
