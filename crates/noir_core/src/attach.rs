//! Attaching entities to each other: a turret on a tank, a sword in a hand,
//! a name over a head.
//!
//! ```text
//! [tank]
//! Position x=100 y=80
//! [turret]
//! Parent of=tank y=-6
//! Sprite w=4 h=10
//! ```
//!
//! The child keeps an ordinary `Position` (or `Transform` in 3D) in world
//! units, so drawing, collision and game code read it like any other. After
//! everything has moved, [`attach`] puts it back in its place on the parent.

use std::collections::HashMap;

use crate::components::{Angle, Name, Position};
use crate::math;
use crate::space::Transform;
use crate::{Entity, World};

crate::scene_component! {
    /// Fixes this entity to the entity whose scene id is `of`. It moves and
    /// turns with the parent, and goes when the parent is despawned.
    ///
    /// `x`, `y` and `z` are the offset in the parent's own frame, so they
    /// swing around as it turns. In 2D, `deg` is the child's turn relative to
    /// the parent. In 3D (the parent has a `Transform`), `yaw`, `pitch` and
    /// `roll` are, and the parent's `scale` stretches the offset. With
    /// `turn=false` the child follows without turning, like a health bar.
    pub struct Parent { of: String = "", x: f32 = 0.0, y: f32 = 0.0, z: f32 = 0.0, deg: f32 = 0.0,
                        yaw: f32 = 0.0, pitch: f32 = 0.0, roll: f32 = 0.0, turn: bool = true }
}

/// Finds children in a scene file that say where they are in their `Position` or `Transform`. Their
/// `Parent` sets it, so what they say there does nothing.
pub(crate) fn misplaced(world: &World) -> Vec<String> {
    let mut found = Vec::new();
    for (e, p) in world.query::<Parent>() {
        if [p.x, p.y, p.z] != [0.0; 3] {
            continue;
        }
        let (name, at) = match (world.get::<Transform>(e), world.get::<Position>(e)) {
            (Some(t), _) => ("Transform", [t.x, t.y, t.z]),
            (None, Some(p)) => ("Position", [p.x, p.y, 0.0]),
            _ => continue,
        };
        if at == [0.0; 3] {
            continue;
        }
        let written: Vec<String> = ["x", "y", "z"]
            .iter()
            .zip(at)
            .filter(|(_, v)| *v != 0.0)
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let written = written.join(" ");
        let id = world.get::<Name>(e).map_or("", |n| &n.0);
        found.push(format!(
            "[{id}]: its `Parent` places it, so `{name} {written}` does nothing. To put it there on `{of}`, write `Parent of={of} {written}`.",
            of = p.of,
        ));
    }
    found
}

/// The entities named by each [`Parent`], in child order; `None` when the
/// name is missing from the world.
fn links(world: &World) -> Vec<(Entity, Option<Entity>)> {
    let children = world.query::<Parent>();
    if children.is_empty() {
        return Vec::new();
    }
    let mut ids: HashMap<&str, Entity> = HashMap::new();
    for (e, n) in world.query::<Name>() {
        ids.entry(&n.0).or_insert(e);
    }
    children
        .into_iter()
        .map(|(e, p)| (e, ids.get(p.of.as_str()).copied()))
        .collect()
}

/// `links` with every parent ahead of its children. Entities whose parents
/// form a loop are left out.
fn parents_first(links: &[(Entity, Option<Entity>)]) -> Vec<(Entity, Option<Entity>)> {
    let mut waiting: HashMap<Entity, Vec<(Entity, Option<Entity>)>> = HashMap::new();
    let child: std::collections::HashSet<Entity> = links.iter().map(|(e, _)| *e).collect();
    let mut out = Vec::with_capacity(links.len());
    for &(e, p) in links {
        match p.filter(|p| child.contains(p)) {
            Some(p) => waiting.entry(p).or_default().push((e, Some(p))),
            None => out.push((e, p)),
        }
    }
    let mut i = 0;
    while i < out.len() {
        out.extend(waiting.remove(&out[i].0).unwrap_or_default());
        i += 1;
    }
    out
}

/// The first entity whose parents lead back to itself, if any.
pub(crate) fn looped(world: &World) -> Option<Entity> {
    let links = links(world);
    let placed: std::collections::HashSet<Entity> =
        parents_first(&links).into_iter().map(|(e, _)| e).collect();
    links.iter().map(|(e, _)| *e).find(|e| !placed.contains(e))
}

/// Built-in system: puts every entity with a [`Parent`] in its place on that
/// parent, and despawns the ones whose parent is gone.
pub fn attach(world: &mut World) {
    let mut gone = std::collections::HashSet::new();
    for (e, parent) in parents_first(&links(world)) {
        let Some(on) = parent.filter(|p| !gone.contains(p)) else {
            world.despawn(e);
            gone.insert(e);
            continue;
        };
        let p = world.get::<Parent>(e).cloned().expect("listed by links");
        if let Some(at) = world.get::<Transform>(on).copied() {
            let own = world.get::<Transform>(e).copied().unwrap_or_default();
            world.insert(e, place3d(&at, &p, own.scale));
        } else if let Some(at) = world.get::<Position>(on).copied() {
            let angle = world.get::<Angle>(on).map_or(0.0, |a| a.0);
            let (sin, cos) = (math::sin(angle), math::cos(angle));
            let at = Position {
                x: at.x + p.x * cos - p.y * sin,
                y: at.y + p.x * sin + p.y * cos,
            };
            world.insert(e, at);
            let turned = if p.turn { angle } else { 0.0 } + p.deg.to_radians();
            // No `Angle` on a child that never turns, so it dumps like any other sprite.
            if turned != 0.0 || world.get::<Angle>(e).is_some() {
                world.insert(e, Angle(turned));
            }
        }
    }
}

type Matrix = [[f32; 3]; 3];

/// Yaw about Y, then pitch about X, then roll about Z, as [`Transform`] turns.
fn rotation(yaw: f32, pitch: f32, roll: f32) -> Matrix {
    let sc = |deg: f32| (math::sin(deg.to_radians()), math::cos(deg.to_radians()));
    let ((sy, cy), (sp, cp), (sr, cr)) = (sc(yaw), sc(pitch), sc(roll));
    [
        [cy * cr + sy * sp * sr, sy * sp * cr - cy * sr, sy * cp],
        [cp * sr, cp * cr, -sp],
        [cy * sp * sr - sy * cr, sy * sr + cy * sp * cr, cy * cp],
    ]
}

/// The yaw, pitch and roll of a [`rotation`], in degrees.
fn angles(m: &Matrix) -> [f32; 3] {
    let flat = math::hypot(m[0][2], m[2][2]);
    let pitch = math::atan2(-m[1][2], flat);
    // Looking straight up or down, yaw and roll turn about the same axis: call it all yaw.
    let (yaw, roll) = if flat < 1e-6 {
        (math::atan2(-m[2][0], m[0][0]), 0.0)
    } else {
        (math::atan2(m[0][2], m[2][2]), math::atan2(m[1][0], m[1][1]))
    };
    [yaw.to_degrees(), pitch.to_degrees(), roll.to_degrees()]
}

fn place3d(at: &Transform, p: &Parent, scale: f32) -> Transform {
    let m = rotation(at.yaw, at.pitch, at.roll);
    let o = [p.x * at.scale, p.y * at.scale, p.z * at.scale];
    let along = |r: usize| m[r][0] * o[0] + m[r][1] * o[1] + m[r][2] * o[2];
    let [yaw, pitch, roll] = if p.turn {
        let c = rotation(p.yaw, p.pitch, p.roll);
        let mut out = [[0.0; 3]; 3];
        for (r, row) in out.iter_mut().enumerate() {
            for (k, v) in row.iter_mut().enumerate() {
                *v = m[r][0] * c[0][k] + m[r][1] * c[1][k] + m[r][2] * c[2][k];
            }
        }
        angles(&out)
    } else {
        [p.yaw, p.pitch, p.roll]
    };
    Transform {
        x: at.x + along(0),
        y: at.y + along(1),
        z: at.z + along(2),
        yaw,
        pitch,
        roll,
        scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Registry, find, load};

    fn world(text: &str) -> World {
        load(&format!("noir-scene 1\n{text}"), &Registry::new(), 0)
            .unwrap()
            .world
    }

    #[test]
    fn a_child_moves_and_turns_with_its_parent() {
        // The child comes first in the file, and a grandchild hangs off it.
        let mut w = world(
            "[tip]\nParent of=arm x=5\n[arm]\nParent of=tank x=10\n[bar]\nParent of=tank y=-8 turn=false\n\
             [tank]\nPosition x=100 y=50\nAngle deg=90\n",
        );
        let at = |w: &World, id: &str| *w.get::<Position>(find(w, id).unwrap()).unwrap();
        let near = |p: Position, x: f32, y: f32| (p.x - x).abs() < 1e-4 && (p.y - y).abs() < 1e-4;
        // Placed as soon as the scene loads.
        assert!(near(at(&w, "arm"), 100.0, 60.0), "{:?}", at(&w, "arm"));
        assert!(near(at(&w, "tip"), 100.0, 65.0), "{:?}", at(&w, "tip"));
        assert!(near(at(&w, "bar"), 108.0, 50.0), "{:?}", at(&w, "bar"));
        assert!(w.get::<Angle>(find(&w, "bar").unwrap()).is_none());
        let tank = find(&w, "tank").unwrap();
        w.insert(tank, Angle(0.0));
        w.insert(tank, Position { x: 0.0, y: 0.0 });
        attach(&mut w);
        assert!(near(at(&w, "tip"), 15.0, 0.0), "{:?}", at(&w, "tip"));
        w.despawn(tank);
        attach(&mut w);
        assert!(w.is_empty(), "children go with the parent: {}", w.dump());
    }

    #[test]
    fn a_3d_child_follows_every_turn() {
        for (yaw, pitch, roll) in [(0.0, 0.0, 0.0), (30.0, 40.0, -70.0), (120.0, 90.0, 0.0)] {
            let mut w = world(&format!(
                "[ship]\nTransform x=1 y=2 z=3 yaw={yaw} pitch={pitch} roll={roll} scale=2\n\
                 [gun]\nTransform scale=0.5\nParent of=ship x=1 yaw=20 pitch=10 roll=5\n"
            ));
            attach(&mut w);
            let t = *w.get::<Transform>(find(&w, "gun").unwrap()).unwrap();
            assert_eq!(t.scale, 0.5);
            // The offset is 1 along the ship's own x, doubled by its scale.
            let m = rotation(yaw, pitch, roll);
            for (got, want) in [t.x - 1.0, t.y - 2.0, t.z - 3.0].iter().zip(m) {
                assert!((got - want[0] * 2.0).abs() < 1e-4);
            }
            // The angles written back describe the same turn as ship times gun.
            let (gun, child) = (rotation(20.0, 10.0, 5.0), rotation(t.yaw, t.pitch, t.roll));
            for r in 0..3 {
                for c in 0..3 {
                    let want: f32 = (0..3).map(|k| m[r][k] * gun[k][c]).sum();
                    assert!((child[r][c] - want).abs() < 1e-3, "{t:?}");
                }
            }
        }
    }

    #[test]
    fn bad_parents_are_errors() {
        let bad = |text: &str| {
            load(&format!("noir-scene 1\n{text}"), &Registry::new(), 0)
                .err()
                .unwrap()
        };
        let e = bad("[a]\nPosition\nParent of=b\n");
        assert_eq!(e.line, 4);
        assert!(e.message.contains("no entity `b`"), "{e}");
        let e = bad("[a]\nParent of=b\n[b]\nParent of=a\n");
        assert!(e.message.contains("loop"), "{e}");
    }
}
