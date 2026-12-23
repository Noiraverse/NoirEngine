//! Keeps a game going when its files change.
//!
//! A value that play has changed stays. One that is still what it started
//! as takes the new file's value, so an edited `speed=60` works at once.

use std::collections::{HashMap, HashSet};

use noir_core::components::Name;
use noir_core::fields::{FieldData, Schema};
use noir_core::scene::{FieldTexts, Kept, Registry};
use noir_core::{Entity, World};

type Parts = HashMap<&'static str, FieldTexts>;

/// What each entity with an id has in a scene that was just loaded.
pub(crate) struct Start(HashMap<String, Parts>);

impl Start {
    pub(crate) fn of(registry: &Registry, world: &World) -> Start {
        let entity = |e| {
            let Kept { name, components } = registry.keep(world, e);
            Some((name?.0, components.into_iter().collect()))
        };
        Start(world.entities().into_iter().filter_map(entity).collect())
    }
}

fn texts(schema: &Schema) -> FieldTexts {
    schema.iter().map(|(n, d)| (*n, d.text())).collect()
}

fn field<'a>(fields: &'a FieldTexts, name: &str) -> Option<&'a String> {
    fields.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
}

/// Fields with the file's new values, except those that play has changed.
fn merge(old: &FieldTexts, now: &FieldTexts, new: &FieldTexts) -> FieldTexts {
    let pick = |(name, new): &(&'static str, String)| {
        let kept = field(now, name).filter(|now| field(old, name).is_some_and(|old| old != *now));
        (*name, kept.unwrap_or(new).clone())
    };
    new.iter().map(pick).collect()
}

/// Moves a running game to its changed files. `old` and `old_start` are what
/// the game was loaded with. `new` and `new_start` are the same for the files
/// as they are now. The world must fit the old files.
pub(crate) fn carry_on(
    world: &mut World,
    (old, old_start): (&Registry, &Start),
    (new, new_start): (&Registry, &Start),
) -> Result<(), String> {
    let old_schemas: HashMap<_, _> = old.schemas().into_iter().collect();
    let new_schemas: HashMap<_, _> = new.schemas().into_iter().collect();
    let declared: HashSet<_> = world.declared().iter().map(|d| d.name()).collect();

    // Everything in text first: the declared values go away with their columns.
    let mut going_on: Vec<(Entity, Option<String>, Kept)> = Vec::new();
    for e in world.entities() {
        let kept = old.keep(world, e);
        let id = kept.name.as_ref().map(|n| n.0.clone());
        let removed = |id: &String| old_start.0.contains_key(id) && !new_start.0.contains_key(id);
        if id.as_ref().is_some_and(removed) {
            world.despawn(e);
        } else {
            going_on.push((e, id, kept));
        }
    }
    world.undeclare_all();
    new.declare_in(world);

    for (e, id, kept) in going_on {
        let from = |start: &Start| id.as_ref().and_then(|id| start.0.get(id)).cloned();
        let (before, after) = (from(old_start), from(new_start));
        let in_scene = before.is_some() && after.is_some();
        let (before, mut after) = (before.unwrap_or_default(), after.unwrap_or_default());
        for (name, now) in kept.components {
            let start = after.remove(name);
            if in_scene && start.is_none() && before.contains_key(name) {
                // The scene no longer gives it this component.
                if let Some(c) = new.by_name(name) {
                    c.remove(world, e);
                }
                continue;
            }
            let Some(new_schema) = new_schemas.get(name) else {
                continue; // no longer declared
            };
            if declared.contains(name) {
                let mut old_schema = old_schemas[name].clone();
                let default = texts(&old_schema);
                let was = before.get(name).unwrap_or(&default);
                let start = start.unwrap_or_else(|| texts(new_schema));
                // A field whose type changed starts over.
                old_schema.retain(|(n, old)| {
                    let new = new_schema.iter().find(|(m, _)| m == n);
                    new.is_some_and(|(_, new)| same_kind(old, new))
                });
                let known = |f: &&(&'static str, String)| old_schema.iter().any(|(n, _)| *n == f.0);
                let now = now.iter().filter(known).cloned().collect();
                new.read(world, e, name, merge(was, &now, &start))
                    .map_err(|m| format!("{name}: {m}"))?;
            } else if let (Some(was), Some(start)) = (before.get(name), start)
                && *was != start
            {
                let mut fields = merge(was, &now, &start);
                // Keep what play added, such as an emitter's particles.
                let added = |f: &&(&'static str, String)| {
                    field(&start, f.0).is_none() && field(was, f.0).is_none()
                };
                fields.extend(now.iter().filter(added).cloned());
                new.read(world, e, name, fields)
                    .map_err(|m| format!("{name}: {m}"))?;
            }
        }
        // Components the scene now gives it. One that play took off stays off.
        for (name, start) in after {
            if !before.contains_key(name) {
                new.read(world, e, name, start)
                    .map_err(|m| format!("{name}: {m}"))?;
            }
        }
    }

    // New entities, in a fixed order.
    let mut added: Vec<_> = new_start.0.iter().collect();
    added.retain(|(id, _)| !old_start.0.contains_key(*id));
    added.sort_by_key(|(id, _)| *id);
    for (id, parts) in added {
        if noir_core::scene::find(world, id).is_some() {
            continue;
        }
        let e = world.spawn();
        world.insert(e, Name(id.clone()));
        for (name, fields) in parts {
            new.read(world, e, name, fields.clone())
                .map_err(|m| format!("{name}: {m}"))?;
        }
    }
    new.find_targets(world);
    Ok(())
}

fn same_kind(a: &FieldData, b: &FieldData) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use noir_core::components::{Position, Sprite};
    use noir_core::fields::{FieldData, schema};
    use noir_core::scene::{find, load};

    fn load_with(enemy: &'static str, scene: &str) -> (Registry, World, Start) {
        let mut r = Registry::new();
        r.declare("Enemy", schema(enemy)).unwrap();
        r.declare("Hunter", vec![("target", FieldData::Target(None))])
            .unwrap();
        let world = load(&format!("noir-scene 1\n{scene}"), &r, 1)
            .unwrap()
            .world;
        let start = Start::of(&r, &world);
        (r, world, start)
    }

    fn enemy(w: &World, e: Entity, field: &str) -> Option<FieldData> {
        let d = w.declared_place("Enemy")?;
        let mut schema = w.declared()[d].schema().iter();
        w.declared_value(d, e, schema.position(|(n, _)| *n == field)?)
    }

    #[test]
    fn an_edit_keeps_what_play_changed_and_follows_the_rest() {
        let scene = "[a]\nPosition x=1 y=1\nSprite w=4 h=4\nEnemy hp=9\n[b]\nPosition\nSprite w=1 h=1\n[gone]\nPosition\n[h]\nHunter target=a\n";
        let (old, mut w, old_start) = load_with("hp=5 speed=30 tag=1", scene);
        let a = find(&w, "a").unwrap();
        w.get_mut::<Position>(a).unwrap().x = 50.0;
        let spawned = w.spawn();
        let v = [5.0, 30.0, 1.0].map(FieldData::Number).to_vec();
        w.insert_declared(spawned, "Enemy", v);
        let enemy_place = w.declared_place("Enemy").unwrap();
        w.set_declared_value(enemy_place, a, 0, FieldData::Number(2.0));

        let edited = "[a]\nPosition x=7 y=8\nSprite w=6 h=4\nEnemy hp=20\n[b]\nPosition\nEnemy\n[h]\nHunter target=a\n[new]\nPosition x=3\n";
        let (new, _, new_start) = load_with("hp=5 speed=60 tag=x armor=1", edited);
        carry_on(&mut w, (&old, &old_start), (&new, &new_start)).unwrap();

        // Moved along x only, so y follows the file.
        assert_eq!(w.get::<Position>(a), Some(&Position { x: 50.0, y: 8.0 }));
        assert_eq!(w.get::<Sprite>(a).unwrap().w, 6.0);
        assert_eq!(enemy(&w, a, "hp"), Some(FieldData::Number(2.0)));
        for e in [a, spawned, find(&w, "b").unwrap()] {
            assert_eq!(enemy(&w, e, "speed"), Some(FieldData::Number(60.0)));
            assert_eq!(enemy(&w, e, "tag"), Some(FieldData::Text("x".into())));
            assert_eq!(enemy(&w, e, "armor"), Some(FieldData::Number(1.0)));
        }
        // The file no longer gives `b` a sprite.
        assert_eq!(w.get::<Sprite>(find(&w, "b").unwrap()), None);
        assert!(find(&w, "gone").is_none() && find(&w, "new").is_some());
        let h = find(&w, "h").unwrap();
        let hunters = w.declared_place("Hunter").unwrap();
        let target = w.declared_value(hunters, h, 0);
        assert_eq!(target, Some(FieldData::Target(Some(a))));
    }

    #[test]
    fn loading_the_same_files_again_changes_nothing() {
        let scene = "[a]\nPosition x=1 y=1\nEnemy hp=9\n[h]\nHunter target=a\n[e]\nEmitter\n";
        let (old, mut w, old_start) = load_with("hp=5", scene);
        w.get_mut::<Position>(find(&w, "a").unwrap()).unwrap().x = 0.1;
        let gone = w.spawn();
        let h = find(&w, "h").unwrap();
        let hunters = w.declared_place("Hunter").unwrap();
        w.set_declared_value(hunters, h, 0, FieldData::Target(Some(gone)));
        w.despawn(gone);
        let before = w.dump();
        let (new, _, new_start) = load_with("hp=5", scene);
        carry_on(&mut w, (&old, &old_start), (&new, &new_start)).unwrap();
        assert_eq!(w.dump(), before);
    }
}
