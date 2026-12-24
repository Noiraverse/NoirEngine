//! What a thing touches, as fields that game rules can read.

use noir_core::scene::{FieldValue, Fields, SceneComponent};
use noir_core::tilemap::Tilemap;
use noir_core::{Component, Entity, World};

use crate::space3d::{Collider3d, Physics3d};
use crate::{Body, Collider, Contacts, Physics, keyed};

/// Says what its thing touches. The engine fills it in after each physics step, so a rule in
/// `on tick` reads what the last frame ended with, and one in `on late` what this one did.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Touches {
    /// What it touches: the newest that is still there.
    pub thing: Option<Entity>,
    /// How many things it touches.
    pub count: u32,
    /// Whether a touch began in this frame.
    pub started: bool,
    /// Whether a touch ended in this frame.
    pub ended: bool,
    /// Whether something solid is below it.
    pub below: bool,
    /// Whether something solid is above it.
    pub above: bool,
    /// Whether something solid is at its left.
    pub left: bool,
    /// Whether something solid is at its right.
    pub right: bool,
    /// How fast it and what it touches came together, in units a second, in the frame in which the
    /// touch began. 0 in all others. A map also counts when another part of it is reached.
    pub hit: f32,
}

// As it was before `hit`, for frames without one, so that older recordings fit.
impl std::fmt::Debug for Touches {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut s = f.debug_struct("Touches");
        s.field("thing", &self.thing)
            .field("count", &self.count)
            .field("started", &self.started)
            .field("ended", &self.ended)
            .field("below", &self.below)
            .field("above", &self.above)
            .field("left", &self.left)
            .field("right", &self.right);
        if self.hit != 0.0 {
            s.field("hit", &self.hit);
        }
        s.finish()
    }
}

impl Component for Touches {
    const NAME: &'static str = "Touches";
    fn blank() -> Option<Self> {
        Some(Self::default())
    }
}

impl SceneComponent for Touches {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let d = Self::default();
        Ok(Self {
            thing: FieldValue::read(f, "thing", d.thing)?,
            count: FieldValue::read(f, "count", d.count)?,
            started: FieldValue::read(f, "started", d.started)?,
            ended: FieldValue::read(f, "ended", d.ended)?,
            below: FieldValue::read(f, "below", d.below)?,
            above: FieldValue::read(f, "above", d.above)?,
            left: FieldValue::read(f, "left", d.left)?,
            right: FieldValue::read(f, "right", d.right)?,
            hit: FieldValue::read(f, "hit", d.hit)?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("thing", FieldValue::write(&self.thing)),
            ("count", FieldValue::write(&self.count)),
            ("started", FieldValue::write(&self.started)),
            ("ended", FieldValue::write(&self.ended)),
            ("below", FieldValue::write(&self.below)),
            ("above", FieldValue::write(&self.above)),
            ("left", FieldValue::write(&self.left)),
            ("right", FieldValue::write(&self.right)),
            ("hit", FieldValue::write(&self.hit)),
        ]
    }
    fn schema() -> noir_core::fields::Schema {
        let d = Self::default();
        vec![
            ("thing", FieldValue::data(&d.thing)),
            ("count", FieldValue::data(&d.count)),
            ("started", FieldValue::data(&d.started)),
            ("ended", FieldValue::data(&d.ended)),
            ("below", FieldValue::data(&d.below)),
            ("above", FieldValue::data(&d.above)),
            ("left", FieldValue::data(&d.left)),
            ("right", FieldValue::data(&d.right)),
            ("hit", FieldValue::data(&d.hit)),
        ]
    }
    noir_core::typed_fields!(Self::default(); thing, count, started, ended, below, above, left, right, hit);
}

/// How straight a contact has to push for its side to count: 45 degrees.
const STRAIGHT: f32 = 0.7;

/// Adds each contact of `$e` in one of the two solvers to `$found`: who it is with, and the way
/// from `$e` to it as x and y, which is down. A sensor has no such way, and neither has what `$e`
/// has left in this step. The solver finds contacts before it moves things, so a hero that jumps
/// would still have the ground below. What `$new` names keeps its way, or a ball that bounces off
/// would never have touched on any side.
macro_rules! gather {
    ($p:expr, $e:expr, $down:expr, $new:expr, $found:expr) => {
        if let Some(t) = $p.tracked.get($e) {
            let w = &$p.world;
            let down: f32 = $down;
            let close = w.integration_parameters.prediction_distance();
            for h in w.bodies[t.body].colliders().iter().copied() {
                let who = |a, b| {
                    let other = w.colliders.get(if a == h { b } else { a })?;
                    keyed(other.user_data).filter(|e| $p.tracked.get(*e).is_some())
                };
                for c in w.contact_pairs_with(h) {
                    if !c.has_any_active_contact() {
                        continue;
                    }
                    let Some(other) = who(c.collider1, c.collider2) else {
                        continue;
                    };
                    $found.push((other, None));
                    let way = if c.collider1 == h { 1.0 } else { -1.0 };
                    let place = |h| w.colliders.get(h).map(|c| *c.position());
                    let (Some(one), Some(two)) = (place(c.collider1), place(c.collider2)) else {
                        continue;
                    };
                    for m in c.manifolds() {
                        let one = m.subshape_pos1().map_or(one, |p| one * *p);
                        let two = m.subshape_pos2().map_or(two, |p| two * *p);
                        let near = m.points.iter().any(|p| {
                            (two * p.local_p2 - one * p.local_p1).dot(m.data.normal) <= close
                        });
                        if !m.data.solver_contacts.is_empty() && (near || $new(other)) {
                            let n = m.data.normal * way;
                            $found.push((other, Some([n.x, n.y * down])));
                        }
                    }
                }
                for (a, _, b, _, touching) in w.intersection_pairs_with(h) {
                    if let Some(other) = who(a, b).filter(|_| touching) {
                        $found.push((other, None));
                    }
                }
            }
        }
    };
}

/// System: fills in every [`Touches`]. Runs after both physics steps.
pub fn touches(world: &mut World) {
    let all = world.entities_with::<Touches>();
    if all.is_empty() {
        return;
    }
    if noir_core::time::over(world) {
        // The game is over and nothing moves apart, so what touched at the end would go on costing
        // lives until the next round.
        for e in all {
            let t = world.get_mut::<Touches>(e).expect("listed");
            (t.thing, t.count, t.started, t.ended) = (None, 0, false, false);
        }
        return;
    }
    // Taken away, so that none is left over in a pause.
    let hits = world.remove_resource::<crate::hits::Hits>();
    let hits = hits.unwrap_or_default();
    for e in all {
        let changes = world.resource::<Contacts>().map_or(&[][..], |c| &c.0);
        let mine = |c: &&crate::Contact| c.a == e || c.b == e;
        let other = |c: &crate::Contact| if c.a == e { c.b } else { c.a };
        let new = |o: Entity| {
            let mut started = changes.iter().filter(mine).filter(|c| c.started);
            started.any(|c| other(c) == o)
        };
        let mut found: Vec<(Entity, Option<[f32; 2]>)> = Vec::new();
        if let Some(p) = world.resource::<Physics>() {
            gather!(p, e, 1.0, new, found);
        }
        if let Some(p) = world.resource::<Physics3d>() {
            gather!(p, e, -1.0, new, found);
        }
        let toward = |x: f32, y: f32| {
            let straight = |way: [f32; 2]| way[0] * x + way[1] * y > STRAIGHT;
            found.iter().any(|(_, way)| way.is_some_and(straight))
        };
        let mut now = Touches {
            below: toward(0.0, 1.0),
            above: toward(0.0, -1.0),
            left: toward(-1.0, 0.0),
            right: toward(1.0, 0.0),
            ..Touches::default()
        };
        let mut things: Vec<Entity> = found.into_iter().map(|(other, _)| other).collect();
        things.sort_unstable();
        things.dedup();
        now.count = things.len() as u32;

        now.ended = changes.iter().filter(mine).any(|c| !c.started);
        // The newest that is still there, and otherwise the one it was.
        let fresh = changes.iter().filter(mine).filter(|c| c.started).map(other);
        let fresh = fresh.filter(|o| things.binary_search(o).is_ok()).min();
        now.started = fresh.is_some();
        now.hit = hits.of(e);
        let was = world.get::<Touches>(e).and_then(|t| t.thing);
        let was = was.filter(|o| things.binary_search(o).is_ok());
        now.thing = fresh.or(was).or(things.first().copied());
        if let Some(t) = world.get_mut::<Touches>(e) {
            *t = now;
        }
    }
}

/// Every two things that touch as [`Entity::id`]s, the lower one first, all in order. None while the
/// game is over.
pub fn pairs(world: &World) -> Vec<u64> {
    let mut out: Vec<[u64; 2]> = Vec::new();
    macro_rules! add {
        ($physics:ty) => {
            if let Some(p) = world.resource::<$physics>() {
                let w = &p.world;
                let who = |c| {
                    let e = keyed(w.colliders.get(c)?.user_data)?;
                    p.tracked.get(e).map(|_| e.id())
                };
                let contacts = w.contact_pairs().filter(|c| c.has_any_active_contact());
                let contacts = contacts.map(|c| (c.collider1, c.collider2));
                let sensors = w.intersection_pairs().filter(|p| p.4).map(|p| (p.0, p.2));
                for (a, b) in contacts.chain(sensors) {
                    if let (Some(a), Some(b)) = (who(a), who(b)) {
                        out.push([a.min(b), a.max(b)]);
                    }
                }
            }
        };
    }
    if !noir_core::time::over(world) {
        add!(Physics);
        add!(Physics3d);
    }
    out.sort_unstable();
    out.dedup();
    out.into_flattened()
}

/// What a thing with `Touches` lacks for it to work, if it lacks something. `has` says which
/// components it has.
pub fn missing(has: impl Fn(&str) -> bool) -> Option<&'static str> {
    let shape = has("Collider") || has("Collider3d") || has("Tilemap");
    match (has("Body"), shape) {
        (true, true) => None,
        (true, false) => Some("`Touches` needs a `Collider` too, or a `Collider3d` in 3D."),
        (false, true) => Some("`Touches` needs a `Body` too, such as `Body kind=fixed`."),
        (false, false) => {
            Some("`Touches` needs a `Body` and a `Collider` too, or a `Collider3d` in 3D.")
        }
    }
}

/// Finds a thing in a scene whose [`Touches`] can't work.
pub fn check(world: &World) -> Result<(), String> {
    for (e, _) in world.query::<Touches>() {
        let has = |name: &str| match name {
            "Body" => world.get::<Body>(e).is_some(),
            "Collider" => world.get::<Collider>(e).is_some(),
            "Collider3d" => world.get::<Collider3d>(e).is_some(),
            _ => world.get::<Tilemap>(e).is_some(),
        };
        if let Some(m) = missing(has) {
            let name = world.get::<noir_core::components::Name>(e);
            let name = name.map_or(String::new(), |n| format!("[{}]: ", n.0));
            return Err(format!("{name}{m}"));
        }
    }
    Ok(())
}
