//! Finds a [`Tween`] that can't do what it says.

use noir_core::World;
use noir_core::attach::Parent;
use noir_core::components::{Name, Position, Velocity};
use noir_core::space::Transform;
use noir_core::tween::Tween;

use crate::{Body, BodyKind};

/// Finds a thing in a scene whose [`Tween`] can't work.
pub fn check(world: &World) -> Result<(), String> {
    for (e, t) in world.query::<Tween>() {
        let (flat, deep) = (world.get::<Position>(e), world.get::<Transform>(e));
        let child = world.get::<Parent>(e).is_some();
        let flat = flat.is_some() && deep.is_none() && !child;
        let kind = world.get::<Body>(e).map(|b| b.kind);
        let mistake = match kind {
            _ if !flat && deep.is_none() && !child => {
                Some("`Tween` needs a `Position` too, or a `Transform` in 3D.")
            }
            _ if (t.x, t.y, t.z) == (0.0, 0.0, 0.0) => None,
            Some(BodyKind::Dynamic) => Some(
                "gravity and pushes move a dynamic `Body`, so a `Tween` can't. Use `Body kind=kinematic`.",
            ),
            Some(BodyKind::Kinematic) if flat && world.get::<Velocity>(e).is_none() => Some(
                "a `Tween` that moves a `Body` needs a `Velocity` too, so that it carries and pushes others.",
            ),
            _ => None,
        };
        if let Some(m) = mistake {
            let name = world.get::<Name>(e);
            let name = name.map_or(String::new(), |n| format!("[{}]: ", n.0));
            return Err(format!("{name}{m}"));
        }
    }
    Ok(())
}
