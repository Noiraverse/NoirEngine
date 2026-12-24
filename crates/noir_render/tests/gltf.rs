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
fn a_model_reads_no_file_outside_its_folder() {
    let f = Folder::new("outside");
    let outside = f.0.join("m.bin");
    let inner = f.0.join("models and more");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::copy(&outside, inner.join("my m.bin")).unwrap();
    let text = std::fs::read_to_string(f.model(&format!("{ONE},{MESH},{RED}"))).unwrap();
    let with = |uri: &str| {
        let file = inner.join("m.gltf");
        std::fs::write(&file, text.replace("m.bin", uri)).unwrap();
        model_summary(&file)
    };
    assert_eq!(with("my%20m.bin").unwrap().triangles, 2);
    assert_eq!(with("my m.bin").unwrap().triangles, 2);
    let whole = outside.display().to_string().replace('\\', "/");
    for uri in [
        "../m.bin",
        "%2e%2e/m.bin",
        "..%2Fm.bin",
        "..%5Cm.bin",
        "models/../../m.bin",
        "file:///m.bin",
        &whole,
    ] {
        let e = with(uri).unwrap_err();
        assert!(e.contains("leaves the game's folder"), "{uri}: {e}");
    }
}

#[test]
fn files_made_to_hang_or_fill_the_memory_open_or_fail_at_once() {
    let f = Folder::new("hostile");
    // A PNG of a few bytes that says it has 900 million pixels.
    let mut png = std::fs::read(f.0.join("halves.png")).unwrap();
    png[16..24].copy_from_slice(&[0, 0, 0x75, 0x30, 0, 0, 0x75, 0x30]);
    let crc = png[12..29].iter().fold(!0u32, |c, b| {
        (0..8).fold(c ^ u32::from(*b), |c, _| {
            (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    });
    png[29..33].copy_from_slice(&(!crc).to_be_bytes());
    let e = noir_render::decode_png(&png).unwrap_err();
    assert!(e.0.contains("30000x30000"), "{}", e.0);

    // Each node inside the one before it.
    let mut nodes: String = (1..50_000)
        .map(|i| format!(r#"{{"children":[{i}]}},"#))
        .collect();
    nodes.push_str(r#"{"mesh":0}"#);
    let deep = format!(r#""scenes":[{{"nodes":[0]}}],"nodes":[{nodes}],{MESH},{RED}"#);
    assert_eq!(triangles(&f.model(&deep)), 2);

    // A .glb with 20,000 buffers that all mean its one binary part.
    let corners = std::fs::read(f.0.join("m.bin")).unwrap();
    let mut json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,{ONE},"buffers":[{}],
        "bufferViews":[{{"buffer":0,"byteLength":48}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[-1,-1,0],"max":[1,1,0]}}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}]}}"#,
        [r#"{"byteLength":48}"#; 20_000].join(",")
    );
    json.push_str(&" ".repeat(json.len().next_multiple_of(4) - json.len()));
    let mut bin = corners;
    bin.resize(4_000_000, 0);
    let mut glb = b"glTF".to_vec();
    for n in [2, 28 + json.len() + bin.len(), json.len()] {
        glb.extend((n as u32).to_le_bytes());
    }
    glb.extend(b"JSON");
    glb.extend(json.as_bytes());
    glb.extend((bin.len() as u32).to_le_bytes());
    glb.extend(b"BIN\0");
    glb.extend(bin);
    let file = f.0.join("many.glb");
    std::fs::write(&file, glb).unwrap();
    assert_eq!(triangles(&file), 1);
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
fn morph_targets_play() {
    let f = Folder::new("morphs");
    // Its one other shape is twice as large, and it is that after a second.
    let grow = r#""animations":[{"samplers":[{"input":2,"output":2}],"channels":[{"sampler":0,"target":{"node":0,"path":"weights"}}]}]"#;
    let mesh = MESH.replace(
        r#""indices":8"#,
        r#""indices":8,"targets":[{"POSITION":0}]"#,
    );
    assert_ne!(mesh, MESH);
    let parts = format!("{ONE},{mesh},{RED},{grow}");
    f.model(&parts);
    let places = [(160, 90), (160 + 45, 90)];
    let Some(c) = f.draw("", &places) else { return };
    assert!(c[0][0] > 100 && c[1] == [0; 3], "at rest: {c:?}");
    for (time, large) in [(0.0, false), (0.99, true)] {
        let c = f.draw(&format!("Skeleton speed=0 time={time}\n"), &places);
        let c = c.unwrap();
        assert!(c[0][0] > 100 && (c[1][0] > 100) == large, "{time}: {c:?}");
        // Its flat face is as bright as before.
        assert!(!large || c[0][0].abs_diff(c[1][0]) < 3, "{time}: {c:?}");
    }
    // Copies elsewhere, each at a time of its own.
    let two =
        "Skeleton speed=0\n[b]\nTransform x=3\nMesh file=m.gltf\nSkeleton speed=0 time=0.99\n";
    let c = f
        .draw(two, &[places[0], places[1], (160 + 70, 90)])
        .unwrap();
    assert!(c[1][0] > 100 && c[2][0] > 100, "{c:?}");
    // A model that is damaged, or has far too many.
    let many = [r#"{"POSITION":0}"#; 1025].join(",");
    for (from, to, says) in [
        (
            r#""targets":[{"POSITION":0}]"#,
            format!(r#""targets":[{many}]"#),
            "1025 morph targets",
        ),
        (
            r#""targets":[{"POSITION":0}]"#,
            r#""targets":[{"POSITION":99}]"#.into(),
            "accessor 99",
        ),
        (r#""output":2"#, r#""output":0"#.into(), "wrong type"),
    ] {
        let e = model_summary(&f.model(&parts.replacen(from, &to, 1)));
        let e = e.err().unwrap_or_default().to_string();
        assert!(e.contains(says), "{says}: {e}");
    }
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
    let e = model_summary(&with("EXT_unknown_packing")).unwrap_err();
    assert!(e.contains("EXT_unknown_packing"), "{e}");
}

/// Two triangles that make a square from -1 to 1.
const CORNERS: [[f32; 3]; 4] = [
    [-1.0, -1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, 1.0, 0.0],
];

fn bytes_of(corners: &[[f32; 3]]) -> Vec<u8> {
    let numbers = corners.iter().flatten();
    numbers.flat_map(|n| n.to_le_bytes()).collect()
}

/// Reads `good` 3,000 times with something wrong in it each time: other bytes, absurd numbers, an
/// early end or parts twice. It may load or say why not, but never panic, hang or take the memory.
fn damaged(good: &[u8], file: &Path, model: &Path) {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below.max(1) as u64) as usize
    };
    let mut slowest = std::time::Duration::ZERO;
    for _ in 0..3000 {
        let mut bad = good.to_vec();
        for _ in 0..1 + random(4) {
            let at = random(bad.len());
            match random(5) {
                0 => bad[at] = random(256) as u8,
                1 => bad[at] ^= 1 << random(8),
                2 => {
                    let absurd = [u32::MAX, 1 << 31, 0, 1 << 30][random(4)].to_le_bytes();
                    let end = (at + 4).min(bad.len());
                    bad[at..end].copy_from_slice(&absurd[..end - at]);
                }
                3 => bad.truncate(at.max(1)),
                _ => {
                    let again = bad[at..].to_vec();
                    bad.extend(again);
                }
            }
        }
        std::fs::write(file, bad).unwrap();
        let start = std::time::Instant::now();
        let _ = model_summary(model);
        slowest = slowest.max(start.elapsed());
    }
    assert!(slowest.as_secs() < 5, "{slowest:?}");
}

/// A model whose only buffer is `bytes`, in which there are only packed things.
fn packed(f: &Folder, bytes: &[u8], extension: &str, parts: &str) -> Result<usize, String> {
    std::fs::write(f.0.join("packed.bin"), bytes).unwrap();
    let file = f.0.join("packed.gltf");
    let text = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,{ONE},"extensionsRequired":["{extension}"],{parts}}}"#
    )
    .replace("LONG", &bytes.len().to_string());
    std::fs::write(&file, text).unwrap();
    let s = model_summary(&file)?;
    assert_eq!((s.min, s.max), ([-1.0, -1.0, 0.0], [1.0, 1.0, 0.0]));
    Ok(s.triangles)
}

#[test]
fn meshes_packed_by_draco_are_read() {
    use draco_core::{
        DataType, FaceIndex, GeometryAttributeType, Mesh, PointAttribute, PointIndex,
    };
    let f = Folder::new("draco");
    let mut mesh = Mesh::new();
    let (kind, bytes) = (GeometryAttributeType::Position, bytes_of(&CORNERS));
    let place = PointAttribute::from_packed_bytes(kind, 3, DataType::Float32, false, 4, bytes);
    mesh.add_attribute(place.unwrap());
    mesh.set_num_faces(2);
    mesh.set_face(FaceIndex(0), [0, 1, 2].map(PointIndex));
    mesh.set_face(FaceIndex(1), [2, 1, 3].map(PointIndex));
    let options = draco_core::EncoderOptions::new();
    let good = draco_core::MeshEncoder::encode_to_vec(mesh, &options).unwrap();
    let parts = r#""buffers":[{"uri":"packed.bin","byteLength":LONG}],"bufferViews":[{"buffer":0,"byteLength":LONG}],
        "accessors":[{"componentType":5126,"count":4,"type":"VEC3","min":[-1,-1,0],"max":[1,1,0]},{"componentType":5123,"count":6,"type":"SCALAR"}],
        "meshes":[{"name":"sail","primitives":[{"attributes":{"POSITION":0},"indices":1,
            "extensions":{"KHR_draco_mesh_compression":{"bufferView":0,"attributes":{"POSITION":0}}}}]}]"#;
    let load = |bytes: &[u8], parts: &str| packed(&f, bytes, "KHR_draco_mesh_compression", parts);
    assert_eq!(load(&good, parts), Ok(2));
    let e = load(&good[..good.len() / 2], parts).unwrap_err();
    assert!(e.contains("compressed mesh `sail` is damaged"), "{e}");
    for (from, to, says) in [
        (r#""POSITION":0}}"#, r#""POSITION":7}}"#, "no POSITION"),
        (r#""indices":1"#, r#""indices":9"#, "accessor 9"),
        (r#""type":"VEC3""#, r#""type":"VEC2""#, "wrong type"),
        (r#""bufferView":0"#, r#""bufferView":5"#, "past the end"),
    ] {
        let e = load(&good, &parts.replacen(from, to, 1)).unwrap_err();
        assert!(e.contains(says), "{says}: {e}");
    }
    load(&good, parts).unwrap();
    damaged(&good, &f.0.join("packed.bin"), &f.0.join("packed.gltf"));
}

#[test]
fn parts_packed_by_meshoptimizer_are_read() {
    let f = Folder::new("meshopt");
    let corners = bytes_of(&CORNERS);
    let mut bytes = vec![0; meshoptimizer::encode_vertex_buffer_bound(4, 12).unwrap()];
    let room = bytes.len();
    let first = meshoptimizer::encode_vertex_buffer(&mut bytes, room, &corners, 4, 12).unwrap();
    bytes.truncate(first);
    let mut faces = vec![0; meshoptimizer::encode_index_buffer_bound(6, 4).unwrap()];
    let room = faces.len();
    let list = [0u16, 1, 2, 2, 1, 3];
    let second = meshoptimizer::encode_index_buffer(&mut faces, room, &list, 6).unwrap();
    bytes.extend(&faces[..second]);
    let name = "EXT_meshopt_compression";
    // Buffer 1 is for those who can't read the packed one. It isn't there.
    let parts = format!(
        r#""buffers":[{{"uri":"packed.bin","byteLength":LONG}},{{"byteLength":60,"extensions":{{"{name}":{{"fallback":true}}}}}}],
        "bufferViews":[{{"buffer":1,"byteLength":48,"byteStride":12,"extensions":{{"{name}":{{"buffer":0,"byteLength":{first},"byteStride":12,"count":4,"mode":"ATTRIBUTES"}}}}}},
            {{"buffer":1,"byteOffset":48,"byteLength":12,"extensions":{{"{name}":{{"buffer":0,"byteOffset":{first},"byteLength":{second},"byteStride":2,"count":6,"mode":"TRIANGLES"}}}}}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[-1,-1,0],"max":[1,1,0]}},{{"bufferView":1,"componentType":5123,"count":6,"type":"SCALAR"}}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}]"#
    );
    let load = |bytes: &[u8], parts: &str| packed(&f, bytes, name, parts);
    assert_eq!(load(&bytes, &parts), Ok(2));
    let newer = parts.replace(name, "KHR_meshopt_compression");
    assert_eq!(load(&bytes, &newer), Ok(2));
    let mut bad = bytes.clone();
    bad[0] = 7;
    let e = load(&bad, &parts).unwrap_err();
    assert!(e.contains("compressed part 0 is damaged"), "{e}");
    for (from, to, says) in [
        (
            r#""count":4,"mode""#,
            r#""count":4000000000,"mode""#,
            "larger than 512 MB",
        ),
        (
            r#""count":4,"mode""#,
            r#""count":40000000,"mode""#,
            "ends too early",
        ),
        ("ATTRIBUTES", "SECRETS", "unknown mode"),
        (r#""byteOffset":48"#, r#""byteOffset":49"#, ""),
    ] {
        let read = load(&bytes, &parts.replacen(from, to, 1));
        let e = read.err().unwrap_or_default();
        assert!(e.contains(says), "{says}: {e}");
    }
    let sizes = [
        "0",
        "1",
        "255",
        "65537",
        "4294967296",
        "18446744073709551615",
        "-1",
        "1e300",
    ];
    for key in ["count", "byteStride", "byteOffset", "byteLength", "buffer"] {
        for size in sizes {
            for (i, _) in parts.match_indices(&format!("\"{key}\":")) {
                let from = i + key.len() + 3;
                let old = parts[from..].find([',', '}']).unwrap();
                let absurd = format!("{}{size}{}", &parts[..from], &parts[from + old..]);
                let read = std::panic::catch_unwind(|| load(&bytes, &absurd));
                // What loads may have other bounds, which `packed` doesn't accept.
                let said = read.err().and_then(|e| e.downcast::<String>().ok());
                assert!(
                    said.is_none_or(|e| e.contains("left == right")),
                    "{key} {size}"
                );
            }
        }
    }
    load(&bytes, &parts).unwrap();
    damaged(&bytes, &f.0.join("packed.bin"), &f.0.join("packed.gltf"));
}

/// A red square of 4 by 4 pixels, as Basis Universal packs one color (UASTC).
fn red_ktx2() -> Vec<u8> {
    let mut b = b"\xABKTX 20\xBB\r\n\x1A\n".to_vec();
    // The format, how large a number is, width, height, depth, layers, faces, levels, packing, then
    // where the description is and how long.
    let head: [u32; 13] = [0, 1, 4, 4, 0, 0, 1, 1, 0, 104, 44, 0, 0];
    b.extend(head.iter().flat_map(|n| n.to_le_bytes()));
    b.extend([0; 16]);
    // The only level: where it is, and its size twice.
    b.extend([148u64, 16, 16].iter().flat_map(|n| n.to_le_bytes()));
    // UASTC with four channels, in blocks of 4 by 4.
    let say: [u32; 11] = [
        44,
        0,
        2 | 40 << 16,
        166 | 1 << 8 | 2 << 16,
        3 | 3 << 8,
        16,
        0,
        127 << 16 | 3 << 24,
        0,
        0,
        u32::MAX,
    ];
    b.extend(say.iter().flat_map(|n| n.to_le_bytes()));
    // Mode 8 in five bits, then red, green, blue and alpha.
    let block = 0x17u128 | 255 << 5 | 255 << 29;
    b.extend(block.to_le_bytes());
    b
}

#[test]
fn ktx2_textures_are_drawn_and_one_that_is_damaged_is_named() {
    let f = Folder::new("ktx2");
    let good = red_ktx2();
    std::fs::write(f.0.join("red.ktx2"), &good).unwrap();
    let mesh = r#""extensionsRequired":["KHR_texture_basisu"],"textures":[{"extensions":{"KHR_texture_basisu":{"source":0}}}],
        "images":[{"uri":"red.ktx2","mimeType":"image/ktx2"}],
        "materials":[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicFactor":0}}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"TEXCOORD_0":4},"indices":8,"material":0}]}]"#;
    let file = f.model(&format!("{ONE},{mesh}"));
    let s = model_summary(&file).unwrap();
    assert_eq!((s.unread, s.color), (vec![], [1.0, 0.0, 0.0]));
    if let Some(c) = f.draw("", &[(160, 90)]) {
        assert!(c[0][0] > 200 && c[0][1] < 80, "{c:?}");
    }
    let mut large = good.clone();
    large[20..24].copy_from_slice(&8192u32.to_le_bytes());
    let mut plain = good.clone();
    plain[12] = 37;
    for (bytes, says) in [
        (&large[..], "its image 0: it is 8192x4; the limit is 4096"),
        (&plain, "not packed by Basis Universal"),
        (&good[..150], "cannot read KTX2"),
        (b"\xFF\xD8nothing", "cannot read JPEG"),
        (b"RIFFnothing", "cannot read WebP"),
        (b"", "the file is empty"),
    ] {
        std::fs::write(f.0.join("red.ktx2"), bytes).unwrap();
        let unread = model_summary(&file).unwrap().unread;
        assert!(
            unread.len() == 1 && unread[0].contains(says),
            "{says}: {unread:?}"
        );
    }
    damaged(&good, &f.0.join("red.ktx2"), &file);
    std::fs::remove_file(f.0.join("red.ktx2")).unwrap();
    let unread = model_summary(&file).unwrap().unread;
    assert!(unread[0].contains("`red.ktx2`: "), "{unread:?}");
}
