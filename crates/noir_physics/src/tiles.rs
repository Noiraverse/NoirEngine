//! Tilemaps that bodies land on. A `Tilemap` with a `Body kind=fixed` and no
//! `Collider` is solid wherever one of its `solid` characters is.
//!
//! Each row's tiles that touch are one box, and rows with the same boxes are
//! one again. So a floor has no seams that a ball could trip over.

use std::collections::BTreeMap;

use noir_core::tilemap::Tilemap;
use noir_core::{Entity, World};
use rapier2d::prelude::*;

use crate::{Body, BodyKind, Collider, Contact, collider, keyed};

/// The body of a tilemap: one that falls or turns can't be drawn, so it stays.
pub(crate) fn body(body: Body) -> Body {
    match body.kind {
        BodyKind::Dynamic => Body {
            kind: BodyKind::Fixed,
            ..body
        },
        _ => body,
    }
}

/// What the shape was made from, to notice when play changes a tile.
pub(crate) struct Tiles {
    rows: Vec<Vec<char>>,
    solid: String,
    tile: f32,
}

impl Tiles {
    pub(crate) fn of(map: &Tilemap) -> Tiles {
        Tiles {
            rows: map.rows.clone(),
            solid: map.solid.clone(),
            tile: map.tile,
        }
    }

    pub(crate) fn same(&self, map: &Tilemap) -> bool {
        self.tile == map.tile && self.solid == map.solid && self.rows == map.rows
    }

    /// Whether there's a solid tile at this place, counted from the map's corner.
    fn solid_at(&self, at: Vector) -> bool {
        let (col, row) = ((at.x / self.tile).floor(), (at.y / self.tile).floor());
        if col < 0.0 || row < 0.0 {
            return false;
        }
        let tile = self
            .rows
            .get(row as usize)
            .and_then(|r| r.get(col as usize));
        tile.is_some_and(|t| self.solid.contains(*t))
    }

    /// The solid parts as boxes: column, row, how many wide and how many high.
    fn boxes(&self) -> Vec<[usize; 4]> {
        let mut done = Vec::new();
        // Those that reach down to the row above, by where they start.
        let mut open: BTreeMap<usize, [usize; 4]> = BTreeMap::new();
        for (r, row) in self.rows.iter().enumerate() {
            let mut now = BTreeMap::new();
            let mut c = 0;
            while c < row.len() {
                let solid = row[c..].iter().take_while(|t| self.solid.contains(**t));
                let wide = solid.count();
                if wide > 0 {
                    let above = open.remove(&c);
                    let grown = match above {
                        Some([c, top, w, high]) if w == wide => [c, top, w, high + 1],
                        other => {
                            done.extend(other);
                            [c, r, wide, 1]
                        }
                    };
                    now.insert(c, grown);
                }
                c += wide.max(1);
            }
            done.extend(open.into_values());
            open = now;
        }
        done.extend(open.into_values());
        done
    }

    /// Gives a body these tiles, and leaves those alone that it has already. Returns whose
    /// contacts ended with a box that is gone, once for each, and whether it was a sensor.
    pub(crate) fn fit(
        &self,
        w: &mut PhysicsWorld,
        h: RigidBodyHandle,
        e: Entity,
    ) -> Vec<(Entity, bool)> {
        let half = self.tile / 2.0;
        let place = |[c, r, wide, high]: [usize; 4]| {
            let size = [wide as f32 * half, high as f32 * half];
            let corner = [c as f32 * self.tile, r as f32 * self.tile];
            [corner[0] + size[0], corner[1] + size[1], size[0], size[1]]
        };
        let bits = |b: [f32; 4]| b.map(f32::to_bits);
        let boxes = self.boxes().into_iter().map(place);
        let mut wanted: BTreeMap<[u32; 4], [f32; 4]> = boxes.map(|b| (bits(b), b)).collect();
        let mut gone = Vec::new();
        for c in w.bodies[h].colliders().to_vec() {
            let old = &w.colliders[c];
            let at = old.position_wrt_parent().map(|p| p.translation);
            let size = old.shape().as_cuboid().map(|b| b.half_extents);
            let old = at.zip(size).map(|(at, size)| [at.x, at.y, size.x, size.y]);
            if old.and_then(|old| wanted.remove(&bits(old))).is_none() {
                gone.push(c);
            }
        }
        if gone.is_empty() && wanted.is_empty() {
            return vec![];
        }
        let mut ended = Vec::new();
        for c in gone {
            ended.extend(touching(w, c));
            w.remove_collider(c);
        }
        let body = Body {
            kind: BodyKind::Fixed,
            fixed_rotation: false,
        };
        for [x, y, width, height] in wanted.into_values() {
            let mut one = collider(e, &body, &Collider::rect(width * 2.0, height * 2.0));
            // Every contact goes through `no_seams`.
            one.set_active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS);
            // Tiles have no friction to set, so a thing with `friction=0` slides along them.
            one.set_friction_combine_rule(CoefficientCombineRule::Min);
            // Until it has a body, its position is the one within that body.
            one.set_position(Pose::translation(x, y));
            w.colliders.insert_with_parent(one, h, &mut w.bodies);
        }
        // What rested on a tile that is gone has to fall.
        w.wake_up_all(true);
        ended
    }
}

/// Drops a contact with the side of a box that another solid tile covers: from outside, that side
/// isn't there. Without this, whatever slides along a wall of several boxes would catch on them.
/// Returns whether this contact is done, because nothing in it asked for [`crate::NoGrazes`].
pub(crate) fn no_seams<'a>(
    c: &mut ContactModificationContext,
    tiles: impl Fn(&rapier2d::prelude::Collider) -> Option<&'a Tiles>,
) -> bool {
    let (one, two) = (&c.colliders[c.collider1], &c.colliders[c.collider2]);
    let (map, part, other) = match (tiles(one), tiles(two)) {
        (Some(map), _) => (map, one, two),
        (_, Some(map)) => (map, two, one),
        _ => return false,
    };
    let first = std::ptr::eq(part, one);
    let done = !other
        .active_hooks()
        .contains(ActiveHooks::MODIFY_SOLVER_CONTACTS);
    let (Some(at), Some(size)) = (part.position_wrt_parent(), part.shape().as_cuboid()) else {
        return done;
    };
    let (middle, half) = (at.translation, size.half_extents);
    let turned = part.rotation();
    let centre = part.translation();
    let Some(m) = c.rigid_mut() else {
        return done;
    };
    let out = turned.inverse() * if first { *m.normal } else { -*m.normal };
    let covered = |at: Vector| {
        // A little inside, so that a contact at the very end of a box is with its last tile.
        let most = half - Vector::splat(map.tile * 0.01);
        let at = (turned.inverse() * (at - centre)).clamp(-most, most);
        let beyond = half + Vector::splat(map.tile / 2.0);
        let across = middle + Vector::new(out.x.signum() * beyond.x, at.y);
        let along = middle + Vector::new(at.x, out.y.signum() * beyond.y);
        out.x.abs() > 0.001 && map.solid_at(across) || out.y.abs() > 0.001 && map.solid_at(along)
    };
    let points = &m.solver_contacts;
    if points
        .iter()
        .all(|p| covered(if first { p.anchor1 } else { p.anchor2 }))
    {
        m.solver_contacts.clear();
    }
    done
}

/// Everything that touches this collider, once for each of its colliders that does, and whether
/// one of the two is a sensor.
fn touching(w: &PhysicsWorld, h: ColliderHandle) -> Vec<(Entity, bool)> {
    let solid = w
        .contact_pairs_with(h)
        .filter(|c| c.has_any_active_contact())
        .map(|c| (c.collider1, c.collider2, false));
    let sensed = w
        .intersection_pairs_with(h)
        .filter(|(.., touching)| *touching)
        .map(|(a, _, b, _, _)| (a, b, true));
    // One that was removed earlier in this step is still in the pairs.
    let who = |(a, b, sensor)| {
        let other = w.colliders.get(if a == h { b } else { a })?;
        Some((keyed(other.user_data)?, sensor))
    };
    solid.chain(sensed).filter_map(who).collect()
}

/// Makes the changes of a step about whole maps instead of their boxes: a ball that rolls from
/// one to the next neither starts nor stops touching the map. `gone` are contacts that ended
/// with a box that was taken away: the map, what touched it, and whether that was a sensor.
pub(crate) fn whole(
    changes: Vec<Contact>,
    gone: &[(Entity, Entity, bool)],
    is_map: impl Fn(Entity) -> bool,
    now: impl Fn(Entity, Entity) -> usize,
) -> Vec<Contact> {
    let mut out = Vec::new();
    // For each map and thing: how many more boxes touch now than before.
    let mut pairs: BTreeMap<(Entity, Entity), (i64, Contact)> = BTreeMap::new();
    for (map, thing, sensor) in gone {
        let c = Contact {
            a: *map,
            b: *thing,
            started: false,
            sensor: *sensor,
        };
        pairs.entry((*map, *thing)).or_insert((0, c)).0 -= 1;
    }
    for c in changes {
        let pair = match (is_map(c.a), is_map(c.b)) {
            (true, _) => (c.a, c.b),
            (_, true) => (c.b, c.a),
            _ => {
                out.push(c);
                continue;
            }
        };
        let more = pairs.entry(pair).or_insert((0, c));
        more.0 += if c.started { 1 } else { -1 };
        more.1.sensor = c.sensor;
    }
    for ((map, thing), (more, c)) in pairs {
        let now = now(map, thing) as i64;
        let before = now - more;
        if (now > 0) != (before > 0) {
            out.push(Contact {
                started: now > 0,
                ..c
            });
        }
    }
    out
}

/// How many boxes of `map` touch `thing`.
pub(crate) fn count(w: &PhysicsWorld, map: Entity, thing: RigidBodyHandle) -> usize {
    let parts = w.bodies.get(thing).map_or(&[][..], |b| b.colliders());
    let on = |c: &ColliderHandle| touching(w, *c).iter().filter(|(e, _)| *e == map).count();
    parts.iter().map(on).sum()
}

/// Finds a tilemap in a scene whose `Body` can't work.
pub fn check(world: &World) -> Result<(), String> {
    for (e, map) in world.query::<Tilemap>() {
        let kind = world.get::<Body>(e).map(|b| b.kind);
        if kind == Some(BodyKind::Dynamic) && world.get::<Collider>(e).is_none() {
            return Err(format!(
                "tilemap `{}`: a tilemap can't fall, so its body is `Body kind=fixed`.",
                map.file
            ));
        }
        if kind.is_some() && map.solid.is_empty() && world.get::<Collider>(e).is_none() {
            return Err(format!(
                "tilemap `{}`: it has a `Body`, but nothing in it is solid. Name the characters to stand on, such as `solid=\"=#\"`.",
                map.file
            ));
        }
    }
    Ok(())
}
