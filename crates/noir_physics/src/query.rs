//! Raycasts and box casts against the colliders as they stood after the
//! last [`step`](crate::step). Sensors are skipped.

use noir_core::{Entity, World};
use rapier2d::parry::query::ShapeCastOptions;
use rapier2d::parry::shape::Cuboid;
use rapier2d::prelude::*;

use crate::{Physics, keyed};

/// The nearest collider a cast reaches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// The entity whose collider was hit.
    pub entity: Entity,
    /// Where the cast touches the collider's surface.
    pub point: [f32; 2],
    /// The surface's outward normal there.
    pub normal: [f32; 2],
    /// How far along the cast, in world units.
    pub distance: f32,
}

fn ray(from: [f32; 2], dir: [f32; 2]) -> Option<(Vector, Vector)> {
    let d = Vector::new(dir[0], dir[1]);
    (d.length() > 0.0).then(|| (Vector::new(from[0], from[1]), d.normalize()))
}

fn entity(p: &Physics, h: ColliderHandle) -> Option<Entity> {
    let data = p.world.colliders.get(h)?.user_data;
    keyed(data).filter(|e| p.tracked.get(*e).is_some())
}

/// The first collider a ray from `from` along `dir` hits within `max` units.
/// A ray starting inside a collider hits it at distance 0.
pub fn raycast(world: &World, from: [f32; 2], dir: [f32; 2], max: f32) -> Option<Hit> {
    let p = world.resource::<Physics>()?;
    let (o, d) = ray(from, dir)?;
    let q = p
        .world
        .query_pipeline_with_filter(QueryFilter::default().exclude_sensors());
    let (h, i) = q.cast_ray_and_get_normal(&Ray::new(o, d), max, true)?;
    let at = o + d * i.time_of_impact;
    Some(Hit {
        entity: entity(p, h)?,
        point: [at.x, at.y],
        normal: [i.normal.x, i.normal.y],
        distance: i.time_of_impact,
    })
}

/// The first collider an axis-aligned `w` x `h` box, centered on `from`,
/// touches when swept along `dir` for up to `max` units. `distance` is how
/// far the box's center moved.
pub fn boxcast(
    world: &World,
    from: [f32; 2],
    w: f32,
    h: f32,
    dir: [f32; 2],
    max: f32,
) -> Option<Hit> {
    let p = world.resource::<Physics>()?;
    let (o, d) = ray(from, dir)?;
    let q = p
        .world
        .query_pipeline_with_filter(QueryFilter::default().exclude_sensors());
    let shape = Cuboid::new(Vector::new(w / 2.0, h / 2.0));
    let (handle, hit) = q.cast_shape(
        &Pose::from_translation(o),
        d,
        &shape,
        ShapeCastOptions::with_max_time_of_impact(max),
    )?;
    Some(Hit {
        entity: entity(p, handle)?,
        point: [hit.witness1.x, hit.witness1.y],
        normal: [hit.normal1.x, hit.normal1.y],
        distance: hit.time_of_impact,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Body, BodyKind, Collider};
    use noir_core::components::Position;

    #[test]
    fn casts_down_hit_the_floor_top() {
        let mut world = World::new(0);
        let floor = world.spawn();
        world.insert(floor, Position { x: 0.0, y: 100.0 });
        world.insert(
            floor,
            Body {
                kind: BodyKind::Fixed,
                fixed_rotation: false,
            },
        );
        world.insert(floor, Collider::rect(200.0, 20.0));
        assert_eq!(
            raycast(&world, [0.0, 0.0], [0.0, 1.0], 500.0),
            None,
            "no step yet"
        );
        crate::step(&mut world);
        let hit = raycast(&world, [10.0, 0.0], [0.0, 3.0], 500.0).unwrap();
        assert_eq!(hit.entity, floor);
        assert!((hit.distance - 90.0).abs() < 1e-3 && (hit.point[1] - 90.0).abs() < 1e-3);
        assert!((hit.normal[1] + 1.0).abs() < 1e-3, "{:?}", hit.normal);
        let hit = boxcast(&world, [10.0, 0.0], 10.0, 10.0, [0.0, 1.0], 500.0).unwrap();
        assert!((hit.distance - 85.0).abs() < 1e-2, "{}", hit.distance);
        assert!((hit.normal[1] + 1.0).abs() < 1e-3, "{:?}", hit.normal);
        assert_eq!(raycast(&world, [10.0, 0.0], [0.0, -1.0], 500.0), None);
    }
}
