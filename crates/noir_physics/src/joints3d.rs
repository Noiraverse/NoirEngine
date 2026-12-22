//! Joints between two 3D bodies: a [`Joint3d`] on one entity ties it to the
//! body named `to`.

use noir_core::scene::{Fields, SceneComponent};
use noir_core::{Component, Entity, World};
use rapier3d::prelude::*;

use crate::key;
use crate::space3d::Physics3d;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// How a [`Joint3d`] lets its two bodies move.
pub enum Joint3dKind {
    /// Turns about `axis` only: doors, wheels, levers.
    Revolute,
    /// Turns any way about the anchor: chains, ropes, hanging lamps.
    Ball,
    /// Slides along `axis` without turning: drawers, pistons, lifts.
    Prismatic,
    /// Welds the two bodies together.
    Fixed,
}

/// Ties this entity's 3D body to the body of the entity whose scene id is
/// `to`. `anchor` is the pivot on this body, relative to its center; the
/// pivot on `to` defaults to wherever that point sits when the joint is
/// made, so the bodies start where the scene puts them. `min` and `max`,
/// when `min` < `max`, bound a revolute joint's angle (degrees) or a
/// prismatic joint's travel (meters), both 0 where the bodies start.
#[derive(Debug, Clone, PartialEq)]
pub struct Joint3d {
    /// How the bodies may move.
    pub kind: Joint3dKind,
    /// Scene id of the other entity.
    pub to: String,
    /// Pivot on this body, relative to its center.
    pub anchor: [f32; 3],
    /// The pivot on `to`, relative to its center; `None` works it out.
    pub to_anchor: Option<[f32; 3]>,
    /// The hinge line or the direction of travel, in `to`'s frame.
    pub axis: [f32; 3],
    /// Lower limit; no limits unless it is below `max`.
    pub min: f32,
    /// Upper limit.
    pub max: f32,
}
impl Component for Joint3d {
    const NAME: &'static str = "Joint3d";
}

impl SceneComponent for Joint3d {
    fn schema() -> noir_core::fields::Schema {
        noir_core::fields::schema(
            "kind=revolute to= x=0 y=0 z=0 tx=0 ty=0 tz=0 ax=0 ay=1 az=0 min=0 max=0",
        )
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let kind = match f.text("kind", Some("revolute"))?.as_str() {
            "revolute" => Joint3dKind::Revolute,
            "ball" => Joint3dKind::Ball,
            "prismatic" => Joint3dKind::Prismatic,
            "fixed" => Joint3dKind::Fixed,
            k => {
                return Err(format!(
                    "`kind` must be revolute, ball, prismatic or fixed, got `{k}`."
                ));
            }
        };
        let to_anchor = if f.has("tx") || f.has("ty") || f.has("tz") {
            Some([
                f.f32("tx", Some(0.0))?,
                f.f32("ty", Some(0.0))?,
                f.f32("tz", Some(0.0))?,
            ])
        } else {
            None
        };
        // Naming any part of the axis replaces the default, so `ax=1` alone is the X axis.
        let axis = if f.has("ax") || f.has("ay") || f.has("az") {
            [
                f.f32("ax", Some(0.0))?,
                f.f32("ay", Some(0.0))?,
                f.f32("az", Some(0.0))?,
            ]
        } else {
            [0.0, 1.0, 0.0]
        };
        if axis == [0.0; 3] {
            return Err("`ax`, `ay` and `az` can't all be 0.".into());
        }
        Ok(Joint3d {
            kind,
            to: f.text("to", None)?,
            anchor: [
                f.f32("x", Some(0.0))?,
                f.f32("y", Some(0.0))?,
                f.f32("z", Some(0.0))?,
            ],
            to_anchor,
            axis,
            min: f.f32("min", Some(0.0))?,
            max: f.f32("max", Some(0.0))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let kind = match self.kind {
            Joint3dKind::Revolute => "revolute",
            Joint3dKind::Ball => "ball",
            Joint3dKind::Prismatic => "prismatic",
            Joint3dKind::Fixed => "fixed",
        };
        let mut v = vec![("kind", kind.to_string()), ("to", self.to.clone())];
        let mut three = |names: [&'static str; 3], at: [f32; 3]| {
            v.extend(names.into_iter().zip(at.map(|n| n.to_string())));
        };
        three(["x", "y", "z"], self.anchor);
        if let Some(at) = self.to_anchor {
            three(["tx", "ty", "tz"], at);
        }
        three(["ax", "ay", "az"], self.axis);
        v.extend([("min", self.min.to_string()), ("max", self.max.to_string())]);
        v
    }
}

/// Makes the Rapier joint for each `Joint3d` whose two bodies exist, removes
/// those whose `Joint3d` is gone, and forgets joints Rapier dropped with a body.
pub(crate) fn sync(p: &mut Physics3d, world: &World) {
    let rapier = &mut p.world;
    p.joints.retain(|e, h| {
        let wanted = world.get::<Joint3d>(*e).is_some();
        if !wanted {
            rapier.remove_impulse_joint(*h);
        }
        wanted && rapier.impulse_joints.get(*h).is_some()
    });
    for e in world.entities_with::<Joint3d>() {
        if p.joints.contains_key(&e) {
            continue;
        }
        let j = world.get::<Joint3d>(e).unwrap();
        let Some(other) = noir_core::scene::find(world, &j.to).filter(|o| *o != e) else {
            continue;
        };
        let (Some(b1), Some(b2)) = (p.tracked.get(&other), p.tracked.get(&e)) else {
            continue;
        };
        let (h1, h2) = (b1.body, b2.body);
        let (at1, at2) = (
            *p.world.bodies[h1].position(),
            *p.world.bodies[h2].position(),
        );
        let back = at1.rotation.inverse();
        // How this body is turned, seen from `to`.
        let turn = back * at2.rotation;
        let a2 = Vector::from(j.anchor);
        let a1 = j.to_anchor.map_or_else(
            || back * (at2.translation + at2.rotation * a2 - at1.translation),
            Vector::from,
        );
        // Rapier hinges and slides along the frame's X axis. Both frames start
        // turned alike in the world, so angles and travel are 0 at the start.
        let axis = Vector::from(j.axis).normalize_or(Vector::Y);
        let frame = Rotation::from_rotation_arc(Vector::X, axis);
        let (mask, limited) = match j.kind {
            Joint3dKind::Revolute => (
                JointAxesMask::LOCKED_REVOLUTE_AXES,
                Some((JointAxis::AngX, [j.min.to_radians(), j.max.to_radians()])),
            ),
            Joint3dKind::Ball => (JointAxesMask::LOCKED_SPHERICAL_AXES, None),
            Joint3dKind::Prismatic => (
                JointAxesMask::LOCKED_PRISMATIC_AXES,
                Some((JointAxis::LinX, [j.min, j.max])),
            ),
            Joint3dKind::Fixed => (JointAxesMask::LOCKED_FIXED_AXES, None),
        };
        // Jointed bodies overlap at the pivot; letting them collide would push the joint apart.
        let mut b = GenericJointBuilder::new(mask)
            .local_frame1(Pose::from_parts(a1, frame))
            .local_frame2(Pose::from_parts(a2, turn.inverse() * frame))
            .contacts_enabled(false)
            .user_data(key(e));
        if let Some((axis, limits)) = limited.filter(|_| j.min < j.max) {
            b = b.limits(axis, limits);
        }
        let handle = p.world.insert_impulse_joint(h1, h2, b.build());
        p.joints.insert(e, handle);
    }
}

/// Finds each entity's joint in a loaded solver: the joints carry the index
/// of the entity they were made for, as bodies' colliders do.
pub(crate) fn find_joints(
    w: &PhysicsWorld,
    entity: impl Fn(u32) -> Option<Entity>,
) -> std::collections::BTreeMap<Entity, ImpulseJointHandle> {
    w.impulse_joints()
        .filter_map(|(h, j)| Some((entity(j.data.user_data as u32)?, h)))
        .collect()
}
