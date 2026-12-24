//! Renders the sample offscreen on this machine's GPU.
//!
//! Pixel hashes are stable on one machine and driver, but may differ between
//! GPUs and drivers, so these tests compare renders with each other rather
//! than with a hash pinned in the source.

use std::sync::{Mutex, PoisonError};

use noir_core::sample;
use noir_render::{Offscreen, pixel_hash, sample_frame};

/// Held by a test while it has a GPU device open, as in `scenes.rs`. This file
/// crashed once in CI on Windows with a device open in each test at once.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn offscreen() -> Option<Offscreen> {
    match Offscreen::new(640, 360) {
        Ok(o) => Some(o),
        Err(e) => {
            assert!(e.0.contains("WARP") && e.0.contains("lavapipe"), "{e}");
            eprintln!("skipped: {e}");
            None
        }
    }
}

#[test]
fn sample_frame_renders_boxes_on_the_background() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut o) = offscreen() else { return };
    let world = sample::run(42, 60);
    let px = o.render(&sample_frame(&world)).unwrap();
    assert_eq!(px.len(), 640 * 360 * 4);

    let at = |x: usize, y: usize| &px[(y * 640 + x) * 4..][..4];
    let background = at(0, 0).to_vec();
    assert_eq!(background[3], 255);
    // The world is 320x180 drawn at 2x, so a box centered at (x, y) covers
    // the pixel at (2x, 2y).
    for (_, p) in world.query::<sample::Position>() {
        let (x, y) = ((p.x * 2.0) as usize, (p.y * 2.0) as usize);
        if x < 640 && y < 360 {
            assert_ne!(at(x, y), background.as_slice(), "no box at ({x}, {y})");
        }
    }
}

#[test]
fn same_state_gives_same_pixels() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut o) = offscreen() else { return };
    let frame = sample_frame(&sample::run(7, 30));
    let a = pixel_hash(&o.render(&frame).unwrap());
    let b = pixel_hash(&o.render(&frame).unwrap());
    assert_eq!(a, b);
    let other = pixel_hash(&o.render(&sample_frame(&sample::run(7, 31))).unwrap());
    assert_ne!(a, other, "a frame later should look different");
}

/// Leaving objects out of the shadow cascades they can't reach changes no pixel,
/// wherever the camera and the sun are.
#[test]
fn shadows_need_only_the_objects_near_them() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut gpu) = offscreen() else { return };
    let mut rng = noir_core::Rng::new(7);
    let (mut copied, mut whole, mut shaded) = (0, 0, 0);
    for round in 0..12 {
        // Tight worlds cast into every cascade, wide ones hardly into any.
        let wide = [15.0, 60.0, 250.0][round % 3];
        let mut r = |low: f32, high: f32| rng.range_f32(low, high);
        let mut text = format!(
            "noir-scene 1\nview 320 180\nclear #203040\n[camera]\nCamera3d x={} y={} z={} tx={} ty=0 tz={}\n[sun]\nSun x={} y=-1 z={}\n[floor]\nTransform y=-1 scale={}\nMesh shape=plane\n",
            r(-9.0, 9.0),
            r(2.0, 25.0),
            r(5.0, 25.0),
            r(-9.0, 9.0),
            r(-9.0, 4.0),
            r(-1.5, 1.5),
            r(-1.5, 1.5),
            wide * 2.0,
        );
        for i in 0..400 {
            text += &format!(
                "[m{i}]\nTransform x={} y={} z={} scale={} yaw={} pitch={}\nScale x={}\nMesh shape={}\n",
                r(-wide, wide),
                r(0.0, 12.0),
                r(-wide, wide),
                r(0.2, 3.0),
                r(0.0, 360.0),
                r(0.0, 360.0),
                r(-2.0, 2.0),
                ["cube", "sphere", "plane"][i % 3],
            );
        }
        let scene = noir_core::scene::load(&text, &noir_core::scene::Registry::new(), 0).unwrap();
        let mut frame = noir_render::scene_frame(&scene.world, scene.view, scene.clear);
        let picture = gpu.render(&frame).unwrap();
        let meshes = frame.scene3d.as_mut().unwrap().instances.uses_mut();
        for cascade in 0..3 {
            match meshes
                .iter()
                .filter(|m| m.casts >> cascade & 1 == 1)
                .count()
            {
                n if n * 2 > meshes.len() => whole += 1,
                n if n > 0 => copied += 1,
                _ => {}
            }
        }
        meshes.iter_mut().for_each(|m| m.casts = 0b111);
        assert!(picture == gpu.render(&frame).unwrap(), "round {round}");
        let meshes = frame.scene3d.as_mut().unwrap().instances.uses_mut();
        meshes.iter_mut().for_each(|m| m.casts = 0);
        shaded += usize::from(picture != gpu.render(&frame).unwrap());
    }
    assert!(
        copied > 3 && whole > 3 && shaded > 8,
        "{copied} {whole} {shaded}"
    );
}

/// The same for lights: leaving out what they can't see changes no pixel.
#[test]
fn lamps_need_only_the_objects_near_them() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut gpu) = offscreen() else { return };
    let mut rng = noir_core::Rng::new(11);
    let (mut left_out, mut seen, mut shaded, mut hidden) = (0, 0, 0, 0);
    for round in 0..10 {
        let mut r = |low: f32, high: f32| rng.range_f32(low, high);
        let mut text = format!(
            "noir-scene 1\nview 320 180\n[camera]\nCamera3d x={} y={} z={} tx={} ty=0 tz={}\n[sun]\nSun ambient=0.1\n\
             [floor]\nTransform y=-1 scale=80\nMesh shape=plane\n",
            r(-9.0, 9.0),
            r(2.0, 15.0),
            r(5.0, 15.0),
            r(-5.0, 5.0),
            r(-5.0, 4.0),
        );
        for i in 0..5 {
            text += &format!(
                "[l{i}]\nTransform x={} y={} z={} yaw={} pitch={}\nMesh\nLight kind={} range={} angle={} shadows=true\n",
                r(-12.0, 12.0),
                r(1.0, 9.0),
                r(-12.0, 12.0),
                r(0.0, 360.0),
                r(-90.0, 0.0),
                ["spot", "point"][i % 2],
                r(6.0, 25.0),
                r(10.0, 80.0),
            );
        }
        for i in 0..150 {
            text += &format!(
                "[m{i}]\nTransform x={} y={} z={} scale={} yaw={} pitch={}\nScale x={}\nMesh shape={}\n",
                r(-20.0, 20.0),
                r(0.0, 9.0),
                r(-20.0, 20.0),
                r(0.2, 2.0),
                r(0.0, 360.0),
                r(0.0, 360.0),
                r(-2.0, 2.0),
                ["cube", "sphere", "plane"][i % 3],
            );
        }
        let scene = noir_core::scene::load(&text, &noir_core::scene::Registry::new(), 0).unwrap();
        let mut frame = noir_render::scene_frame(&scene.world, scene.view, scene.clear);
        let picture = gpu.render(&frame).unwrap();
        let scene3d = frame.scene3d.as_mut().unwrap();
        assert!(scene3d.lamps.len() <= 16);
        let views = scene3d.lamps.len() as u32;
        let own: Vec<_> = scene3d.instances.uses().iter().map(|m| m.lamps).collect();
        for m in &own {
            seen += m.count_ones();
            left_out += views - m.count_ones();
        }
        hidden += scene3d
            .instances
            .uses()
            .iter()
            .filter(|m| m.shadow_only() && m.casts == 0)
            .count();
        let every = ((1u32 << views) - 1) as u16;
        for m in scene3d.instances.uses_mut() {
            m.lamps = every;
        }
        assert!(picture == gpu.render(&frame).unwrap(), "round {round}");
        let scene3d = frame.scene3d.as_mut().unwrap();
        scene3d
            .instances
            .uses_mut()
            .iter_mut()
            .for_each(|m| m.lamps = 0);
        shaded += usize::from(picture != gpu.render(&frame).unwrap());
    }
    assert!(
        left_out > 5000 && seen > 500 && shaded > 7 && hidden > 20,
        "{left_out} {seen} {shaded} {hidden}"
    );
}
