//! Joints between two bodies: a `Joint` on one entity ties it to the body
//! named `to`.

use noir_core::scene::{Fields, SceneComponent};
use noir_core::{Component, World};
use rapier2d::prelude::*;

use crate::Physics;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// How a [`Joint`] lets its two bodies move.
pub enum JointKind {
    /// Turns freely about the anchor: hinges, chains, pendulums.
    Revolute,
    /// Slides along `axis` without turning: pistons, elevators.
    Prismatic,
    /// Welds the two bodies together.
    Fixed,
}

/// Ties this entity's body to the body of the entity whose scene id is
/// `to`. `anchor` is the pivot on this body, relative to its center; the
/// pivot on `to` defaults to wherever that point sits when the joint is
/// made, so the bodies start where the scene puts them. `limits`, when
/// `min` < `max`, bound a revolute joint's angle (degrees) or a prismatic
/// joint's travel (world units).
#[derive(Debug, Clone, PartialEq)]
pub struct Joint {
    /// How the bodies may move.
    pub kind: JointKind,
    /// Scene id of the other entity.
    pub to: String,
    /// Pivot on this body, relative to its center.
    pub anchor: [f32; 2],
    /// The pivot on `to`, relative to its center; `None` works it out.
    pub to_anchor: Option<[f32; 2]>,
    /// Prismatic only: the direction of travel, in `to`'s frame.
    pub axis: [f32; 2],
    /// Lower limit; no limits unless it is below `max`.
    pub min: f32,
    /// Upper limit.
    pub max: f32,
}
impl Component for Joint {
    const NAME: &'static str = "Joint";
}

impl SceneComponent for Joint {
    fn schema() -> noir_core::fields::Schema {
        noir_core::fields::schema("kind=revolute to= x=0 y=0 tx=0 ty=0 ax=1 ay=0 min=0 max=0")
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let kind = match f.text("kind", Some("revolute"))?.as_str() {
            "revolute" => JointKind::Revolute,
            "prismatic" => JointKind::Prismatic,
            "fixed" => JointKind::Fixed,
            k => {
                return Err(format!(
                    "`kind` must be revolute, prismatic or fixed, got `{k}`."
                ));
            }
        };
        let to_anchor = if f.has("tx") || f.has("ty") {
            Some([f.f32("tx", Some(0.0))?, f.f32("ty", Some(0.0))?])
        } else {
            None
        };
        Ok(Joint {
            kind,
            to: f.text("to", None)?,
            anchor: [f.f32("x", Some(0.0))?, f.f32("y", Some(0.0))?],
            to_anchor,
            axis: [f.f32("ax", Some(1.0))?, f.f32("ay", Some(0.0))?],
            min: f.f32("min", Some(0.0))?,
            max: f.f32("max", Some(0.0))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let kind = match self.kind {
            JointKind::Revolute => "revolute",
            JointKind::Prismatic => "prismatic",
            JointKind::Fixed => "fixed",
        };
        let mut v = vec![
            ("kind", kind.to_string()),
            ("to", self.to.clone()),
            ("x", self.anchor[0].to_string()),
            ("y", self.anchor[1].to_string()),
        ];
        if let Some([tx, ty]) = self.to_anchor {
            v.extend([("tx", tx.to_string()), ("ty", ty.to_string())]);
        }
        v.extend([
            ("ax", self.axis[0].to_string()),
            ("ay", self.axis[1].to_string()),
            ("min", self.min.to_string()),
            ("max", self.max.to_string()),
        ]);
        v
    }
}

/// Makes the Rapier joint for each `Joint` whose two bodies exist, removes
/// those whose `Joint` is gone, and forgets joints Rapier dropped with a body.
pub(crate) fn sync(p: &mut Physics, world: &World) {
    let rapier = &mut p.world;
    p.joints.retain(|e, h| {
        let wanted = world.get::<Joint>(*e).is_some();
        if !wanted {
            rapier.remove_impulse_joint(*h);
        }
        wanted && rapier.impulse_joints.get(*h).is_some()
    });
    for e in world.entities_with::<Joint>() {
        if p.joints.contains_key(&e) {
            continue;
        }
        let j = world.get::<Joint>(e).unwrap();
        let Some(other) = noir_core::scene::find(world, &j.to) else {
            continue;
        };
        let (Some(b1), Some(b2)) = (p.tracked.get(other), p.tracked.get(e)) else {
            continue;
        };
        let (h1, h2) = (b1.body, b2.body);
        let (at1, at2) = (
            *p.world.bodies[h1].position(),
            *p.world.bodies[h2].position(),
        );
        // How this body is turned, seen from `to`: a joint that stops turning keeps it.
        let turn = at1.rotation.inverse() * at2.rotation;
        let a2 = Vector::new(j.anchor[0], j.anchor[1]);
        let a1 = match j.to_anchor {
            Some([x, y]) => Vector::new(x, y),
            None => {
                at1.rotation.inverse() * (at2.translation + at2.rotation * a2 - at1.translation)
            }
        };
        let limited = j.min < j.max;
        let joint: GenericJoint = match j.kind {
            JointKind::Revolute => {
                let mut b = RevoluteJointBuilder::new()
                    .local_anchor1(a1)
                    .local_anchor2(a2);
                if limited {
                    b = b.limits([j.min.to_radians(), j.max.to_radians()]);
                }
                b.build().into()
            }
            JointKind::Prismatic => {
                let axis = Vector::new(j.axis[0], j.axis[1]).normalize_or(Vector::X);
                let mut b = PrismaticJointBuilder::new(axis)
                    .local_axis2(turn.inverse() * axis)
                    .local_anchor1(a1)
                    .local_anchor2(a2);
                if limited {
                    b = b.limits([j.min, j.max]);
                }
                b.build().into()
            }
            JointKind::Fixed => FixedJointBuilder::new()
                .local_frame1(Pose::from_parts(a1, turn))
                .local_frame2(Pose::from_translation(a2))
                .build()
                .into(),
        };
        let mut joint = joint;
        // Jointed bodies overlap at the pivot; letting them collide would push the joint apart.
        joint.set_contacts_enabled(false);
        let handle = p.world.insert_impulse_joint(h1, h2, joint);
        p.joints.insert(e, handle);
    }
}

/// A body that swings from one that stands still, and its energy before a step.
pub(crate) struct Swing {
    body: RigidBodyHandle,
    joint: ImpulseJointHandle,
    energy: f32,
}

/// Rapier turns the speed of a jointed body into its new direction in each
/// part of a step, and drops what doesn't fit. So a pendulum came to half its
/// height within a minute. Nothing takes energy from a body that hangs on one
/// joint and touches nothing, so [`keep_swinging`] gives it back.
pub(crate) fn swings(w: &PhysicsWorld) -> Vec<Swing> {
    let hung = |(joint, j): (ImpulseJointHandle, &ImpulseJoint)| {
        let (a, b) = (&w.bodies[j.body1()], &w.bodies[j.body2()]);
        let body = match (a.is_fixed(), b.is_fixed()) {
            (true, false) if b.is_dynamic() => j.body2(),
            (false, true) if a.is_dynamic() => j.body1(),
            _ => return None,
        };
        let alone = w.impulse_joints.attached_joints(body).count() == 1;
        let moving = !w.bodies[body].is_sleeping();
        (alone && moving).then(|| Swing {
            body,
            joint,
            energy: energy(w, body),
        })
    };
    w.impulse_joints().filter_map(hung).collect()
}

/// Its speed and height as one number. Rapier's speeds are half a part of a step ahead of its places.
fn energy(w: &PhysicsWorld, body: RigidBodyHandle) -> f32 {
    let part = w.integration_parameters.dt / w.integration_parameters.num_solver_iterations as f32;
    let rb = &w.bodies[body];
    rb.kinetic_energy() + rb.gravitational_potential_energy(part, w.gravity)
}

/// Gives each of `swings` back what the step took from it.
pub(crate) fn keep_swinging(w: &mut PhysicsWorld, swings: Vec<Swing>) {
    for swing in swings {
        let Some(joint) = w.impulse_joints.get(swing.joint) else {
            continue;
        };
        // At the end of its limits it stops, as it should.
        let stopped = joint.data.limits.iter().any(|l| l.impulse != 0.0);
        let mut colliders = w.bodies[swing.body].colliders().iter();
        let touches =
            colliders.any(|c| w.contact_pairs_with(*c).any(|p| p.has_any_active_contact()));
        if stopped || touches {
            continue;
        }
        let now = w.bodies[swing.body].kinetic_energy();
        let wanted = now + swing.energy - energy(w, swing.body);
        // At the ends of a swing there is no speed to change.
        let more = (wanted / now).sqrt();
        if !(0.9..1.1).contains(&more) {
            continue;
        }
        let rb = &mut w.bodies[swing.body];
        rb.set_linvel(rb.linvel() * more, false);
        rb.set_angvel(rb.angvel() * more, false);
    }
}
