//! What is in the way: a [`Ray`] that goes out from a thing until it meets something, and [`Sight`],
//! which says whether one thing sees another. Both work in 2D and in 3D, and the engine fills them
//! in after each physics step, so rules only read them.

use noir_core::components::{Angle, Position};
use noir_core::math::{cos, sin};
use noir_core::space::Transform;
use noir_core::{Entity, World, nav, scene};

use crate::groups::Passing;
use crate::space3d::Physics3d;
use crate::{Physics, keyed};

noir_core::scene_component! {
    /// A straight line from its thing to the point `x`, `y`, `z` away, that turns with the thing.
    /// It ends at the first thing with a `Body` and a `Collider`: `thing` is which one, and
    /// `distance` how far away. `end_x`, `end_y` and `end_z` are where it ends, in the world, also
    /// when it meets nothing. Sensors don't stop it, and neither does what the [`Group`](crate::groups::Group)s
    /// of the two let through.
    #[derive(Copy)]
    pub struct Ray { x: f32 = 0.0, y: f32 = 0.0, z: f32 = 0.0, thing: Option<Entity> = None, distance: f32 = 0.0,
                     end_x: f32 = 0.0, end_y: f32 = 0.0, end_z: f32 = 0.0 }
}

noir_core::scene_component! {
    /// Looks for the thing with the id `target`. `sees` is true while that is at most `range` away,
    /// inside a cone of `angle` degrees, and nothing that would stop a [`Ray`] is in between. The
    /// solid tiles of a map are in the way too, with a `Body` or without. The cone points where the
    /// thing does, plus `facing` degrees: at 0 that is to the right in 2D, and to -Z in 3D.
    pub struct Sight { target: String = "", range: f32 = 100.0, angle: f32 = 360.0, facing: f32 = 0.0,
                       sees: bool = false, distance: f32 = 0.0 }
}

/// Where a thing is, and which way it points. In 2D, z is 0.
struct Place {
    at: [f32; 3],
    deep: bool,
    /// The angle in 2D, or the yaw and the pitch in 3D, in radians.
    turn: [f32; 2],
}

fn place(world: &World, e: Entity) -> Option<Place> {
    if let Some(p) = world.get::<Position>(e) {
        let turn = world.get::<Angle>(e).map_or(0.0, |a| a.0);
        return Some(Place {
            at: [p.x, p.y, 0.0],
            deep: false,
            turn: [turn, 0.0],
        });
    }
    let t = world.get::<Transform>(e)?;
    Some(Place {
        at: [t.x, t.y, t.z],
        deep: true,
        turn: [t.yaw.to_radians(), t.pitch.to_radians()],
    })
}

impl Place {
    /// A way that the thing has in front of it, as it is in the world.
    fn turned(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let [a, pitch] = self.turn;
        if !self.deep {
            return [x * cos(a) - y * sin(a), x * sin(a) + y * cos(a), 0.0];
        }
        // First up and down, then around.
        let (y, z) = (
            y * cos(pitch) - z * sin(pitch),
            y * sin(pitch) + z * cos(pitch),
        );
        [x * cos(a) + z * sin(a), y, z * cos(a) - x * sin(a)]
    }
}

fn length([x, y, z]: [f32; 3]) -> f32 {
    // Divided first, so that very long ones don't become endless.
    let most = x.abs().max(y.abs()).max(z.abs());
    if most.is_nan() || most <= 1e15 {
        return (x * x + y * y + z * z).sqrt();
    }
    let [x, y, z] = [x / most, y / most, z / most];
    most * (x * x + y * y + z * z).sqrt()
}

/// Casts a ray in one of the two solvers. `$skip` are the things that it goes through.
macro_rules! cast {
    ($p:expr, $rapier:ident, $from:expr, $way:expr, $most:expr, $skip:expr) => {{
        use $rapier::prelude::*;
        let p = $p;
        let solid = |_: ColliderHandle, c: &Collider| {
            keyed(c.user_data).is_some_and(|e| p.tracked.get(e).is_some() && !$skip(e, c.user_data))
        };
        let filter = QueryFilter::default().exclude_sensors().predicate(&solid);
        let ray = $rapier::prelude::Ray::new($from, $way);
        p.world
            .cast_ray(&ray, $most, true, filter)
            .and_then(|(h, d)| Some((keyed(p.world.colliders.get(h)?.user_data)?, d)))
    }};
}

/// The first thing on the way from `from`, and how far away it is.
fn first(
    world: &World,
    passing: &Passing,
    me: Entity,
    deep: bool,
    from: [f32; 3],
    way: [f32; 3],
) -> Option<(Entity, f32)> {
    let most = length(way);
    if !(most.is_finite() && most > 0.0 && from.iter().all(|v| v.is_finite())) {
        return None;
    }
    let way = way.map(|v| v / most);
    let skip = |e: Entity, data: u128| e == me || passing.apart(data, crate::key(me));
    if deep {
        let p = world.resource::<Physics3d>()?;
        cast!(p, rapier3d, from.into(), way.into(), most, skip)
    } else {
        let p = world.resource::<Physics>()?;
        let flat = |v: [f32; 3]| rapier2d::prelude::Vector::new(v[0], v[1]);
        cast!(p, rapier2d, flat(from), flat(way), most, skip)
    }
}

/// System: fills in every [`Ray`] and [`Sight`]. Runs after both physics steps.
pub fn look(world: &mut World) {
    let rays = world.entities_with::<Ray>();
    let eyes = world.entities_with::<Sight>();
    if rays.is_empty() && eyes.is_empty() {
        return;
    }
    let passing = Passing::of(world);
    for e in rays {
        let mut r = *world.get::<Ray>(e).expect("listed");
        let was = r;
        (r.thing, r.distance) = (None, 0.0);
        if let Some(p) = place(world, e) {
            let way = p.turned([r.x, r.y, r.z]);
            let long = length(way);
            let hit = first(world, &passing, e, p.deep, p.at, way);
            r.thing = hit.map(|h| h.0);
            r.distance = hit.map_or(long, |h| h.1);
            let part = if long > 0.0 { r.distance / long } else { 0.0 };
            let end = [0, 1, 2].map(|i| p.at[i] + way[i] * part);
            [r.end_x, r.end_y, r.end_z] = end;
        }
        if r != was
            && let Some(now) = world.get_mut::<Ray>(e)
        {
            *now = r;
        }
    }
    for e in eyes {
        let s = world.get::<Sight>(e).expect("listed");
        let (sees, distance) = sees(world, &passing, e, s);
        if (sees, distance) != (s.sees, s.distance)
            && let Some(now) = world.get_mut::<Sight>(e)
        {
            (now.sees, now.distance) = (sees, distance);
        }
    }
}

/// Whether `e` sees its target, and how far away that is, or 0 if there is none.
fn sees(world: &World, passing: &Passing, e: Entity, s: &Sight) -> (bool, f32) {
    let target = (!s.target.is_empty()).then(|| scene::find(world, &s.target));
    let Some(target) = target.flatten().filter(|t| *t != e) else {
        return (false, 0.0);
    };
    let (Some(from), Some(to)) = (place(world, e), place(world, target)) else {
        return (false, 0.0);
    };
    if from.deep != to.deep {
        return (false, 0.0);
    }
    let way = [0, 1, 2].map(|i| to.at[i] - from.at[i]);
    let far = length(way);
    if far.is_nan() || far > s.range {
        return (false, if far.is_finite() { far } else { 0.0 });
    }
    if s.angle < 360.0 && far > 0.0 {
        let facing = s.facing.to_radians();
        let ahead = from.turned(match from.deep {
            false => [cos(facing), sin(facing), 0.0],
            true => [-sin(facing), 0.0, -cos(facing)],
        });
        let along = (0..3).map(|i| ahead[i] * way[i]).sum::<f32>();
        if along < cos(s.angle.max(0.0).to_radians() / 2.0) * far {
            return (false, far);
        }
    }
    let flat = |p: &Place| [p.at[0], p.at[1]];
    if !from.deep && !nav::clear(world, flat(&from), flat(&to), [0.0; 2]) {
        return (false, far);
    }
    let hit = first(world, passing, e, from.deep, from.at, way);
    (hit.is_none_or(|h| h.0 == target), far)
}
