//! Other scene files while a game runs: [`change_scene`] switches to another
//! level, and [`spawn_prefab`] adds what a file describes to this one.
//!
//! ```no_run
//! use noir_core::levels::{change_scene, spawn_prefab};
//! use noir_core::prelude::*;
//!
//! fn door(world: &mut World) {
//!     if world.actions().iter().any(|a| a == "enter")
//!         && let Err(e) = change_scene(world, "levels/two.scene")
//!     {
//!         eprintln!("{e}");
//!     }
//! }
//!
//! fn shoot(world: &mut World) {
//!     let bullet = spawn_prefab(world, "bullet.scene", 40.0, 20.0).unwrap();
//!     world.insert(bullet, Velocity { x: 200.0, y: 0.0 });
//! }
//! ```
//!
//! Both work inside the same [`World`]: the frame count, the random numbers
//! and a recording all go on, so a replay plays through every level.
//!
//! Whoever runs the game says where files come from, with a [`SceneFiles`]
//! resource. `noir run` and the players do; a test adds its own.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::components::{Name, Position};
use crate::scene::{self, Registry, ViewSize};
use crate::space::Transform;
use crate::tilemap::Tilemap;
use crate::{Entity, World};

crate::scene_component! {
    /// Keeps this entity when [`change_scene`] switches levels, with
    /// everything on it: the player, the score, the inventory. If the new
    /// scene has an entity with the same id, the kept one stays and the
    /// scene's is dropped, so each level can still be played on its own.
    pub struct Keep {}
}

crate::scene_component! {
    /// Lets rules switch levels: they set `next` to a scene file, named from the main scene's
    /// folder, and the switch comes at the end of the frame. Setting it to `now` starts the level
    /// again. `began` is true in the first frame of each level. It needs a [`Keep`], or it would
    /// go away with the first level.
    pub struct Levels { next: String = "", now: String = "", began: bool = true }
}

crate::scene_component! {
    /// Beside a [`Levels`], this fades the screen to `color` before the next level comes, and
    /// back once it is there. Each half takes `seconds`. The old level stands still meanwhile, so
    /// nothing happens to a player who can't see it. `dark` is how far it is, from 0 to 1, and a
    /// scene that sets it to 1 begins with the fade.
    pub struct Fade { seconds: f32 = 0.4, color: [u8; 4] = [0, 0, 0, 255], dark: f32 = 0.0 }
}

/// Whether a level is on its way out behind a [`Fade`]. Everything but the input, the music and
/// the fade itself waits then.
pub fn leaving(world: &World) -> bool {
    world.knows::<Fade>()
        && world.query::<Fade>().into_iter().any(|(e, f)| {
            f.dark > 0.0 && world.get::<Levels>(e).is_some_and(|l| !l.next.is_empty())
        })
}

/// Moves every fade by a frame. Says whether the next level has to wait for one.
fn fade(world: &mut World, leaving: bool) -> bool {
    let mut wait = false;
    for e in world.entities_with::<Fade>() {
        if world.get::<Levels>(e).is_none() {
            continue;
        }
        let f = world.get::<Fade>(e).expect("listed");
        let step = if f.seconds > 0.0 {
            crate::FIXED_DT / f.seconds
        } else {
            1.0
        };
        let dark = (f.dark + if leaving { step } else { -step }).clamp(0.0, 1.0);
        // One frame is all dark, so that the switch can't be seen.
        wait |= leaving && f.seconds > 0.0 && f.dark < 1.0;
        if dark != f.dark {
            world.get_mut::<Fade>(e).expect("listed").dark = dark;
        }
    }
    wait
}

crate::scene_component! {
    /// Fills this entity with what a scene file describes: the first entity's components, except
    /// those that this one has already, and the file's other entities beside it. Then this
    /// component is gone.
    pub struct Prefab { file: String = "" }
}

/// The scene file being played, set by [`change_scene`]; a game still in its
/// first scene has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentScene(pub String);

/// For save games: which level is being played, as hex so any file name fits.
pub(crate) fn save_current(world: &World) -> Option<String> {
    let CurrentScene(file) = world.resource()?;
    Some(file.bytes().map(|b| format!("{b:02x}")).collect())
}

/// Reads what [`save_current`] wrote.
pub(crate) fn load_current(world: &mut World, data: &str) -> Result<(), String> {
    let byte = |pair: &[u8]| {
        let pair = std::str::from_utf8(pair).ok()?;
        u8::from_str_radix(pair, 16).ok()
    };
    let bytes: Option<Vec<u8>> = data.as_bytes().chunks(2).map(byte).collect();
    let file = bytes
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or("the level's file name is damaged.")?;
    world.insert_resource(CurrentScene(file));
    Ok(())
}

type Read = Rc<dyn Fn(&str) -> Result<String, String>>;
type Check = Rc<dyn Fn(&World) -> Result<(), String>>;

/// Where [`change_scene`] and [`spawn_prefab`] get their files: a world
/// resource. Files are read once and kept, so spawning a prefab every frame
/// doesn't touch the disk.
#[derive(Clone)]
pub struct SceneFiles {
    registry: Rc<Registry>,
    read: Read,
    check: Option<Check>,
    actions: Option<Vec<String>>,
    main: String,
    texts: Rc<RefCell<HashMap<String, String>>>,
    /// Prefabs that loaded once, so they will again.
    good: Rc<RefCell<HashSet<String>>>,
}

impl SceneFiles {
    /// Files read with `read`, which takes a path relative to the game's
    /// main scene, with components from `registry`.
    pub fn new(
        registry: Registry,
        read: impl Fn(&str) -> Result<String, String> + 'static,
    ) -> Self {
        SceneFiles {
            registry: Rc::new(registry),
            read: Rc::new(read),
            check: None,
            actions: None,
            main: "main.scene".into(),
            texts: Rc::default(),
            good: Rc::default(),
        }
    }

    /// Runs `check` on every scene and prefab before it's first used, such
    /// as to look for its images.
    pub fn check(mut self, check: impl Fn(&World) -> Result<(), String> + 'static) -> Self {
        self.check = Some(Rc::new(check));
        self
    }

    /// The actions the main scene binds. A level that binds any other is an
    /// error, because the keys come from the main scene.
    pub fn actions(mut self, actions: Vec<String>) -> Self {
        self.actions = Some(actions);
        self
    }

    /// What the main scene's file is called, if that isn't `main.scene`.
    pub fn main(mut self, name: &str) -> Self {
        self.main = name.into();
        self
    }

    /// The components that the game's files can use.
    pub fn registry(&self) -> Rc<Registry> {
        self.registry.clone()
    }

    /// Every file read so far, relative to the main scene, so a host can
    /// watch them for edits.
    pub fn files(&self) -> Vec<String> {
        let mut files: Vec<String> = self.texts.borrow().keys().cloned().collect();
        files.sort();
        files
    }

    fn text(&self, file: &str) -> Result<String, String> {
        if let Some(t) = self.texts.borrow().get(file) {
            return Ok(t.clone());
        }
        scene::inside_folder(file)?;
        let text = (self.read)(file)?;
        self.texts.borrow_mut().insert(file.into(), text.clone());
        Ok(text)
    }

    /// Adds the entities in `file` to `world`.
    fn load(&self, world: World, file: &str) -> Result<scene::Added, String> {
        let text = self.text(file)?;
        let folder = scene::folder(file);
        let include = |f: &str| self.text(&format!("{folder}{f}"));
        let mut added = scene::load_into(world, &text, &self.registry, &include, folder)
            .map_err(|e| format!("in `{file}`, {e}"))?;
        let mut at = 0;
        while let Some(e) = added.entities.get(at).copied() {
            at += 1;
            let world = &mut added.scene.world;
            if world.get::<Tilemap>(e).is_some() {
                crate::tilemap::read_file(world, e, &|map| {
                    let text = self.text(map);
                    text.map_err(|e| format!("in `{file}`, tilemap `{map}`: {e}"))
                })?;
                let new = crate::tilemap::place_things(world, e, folder)?;
                added.entities.extend(new);
            }
            // A level in a folder can use the prefabs beside it, and those beside the main scene.
            if let Some(p) = added.scene.world.get_mut::<Prefab>(e)
                && let Some(beside_main) = p.file.strip_prefix(folder)
                && self.text(&p.file).is_err()
                && self.text(beside_main).is_ok()
            {
                p.file = beside_main.into();
            }
        }
        Ok(added)
    }

    /// Loads `file` into an empty world, to find its mistakes while the game
    /// can still go on without it. `names` are ids it may attach things to.
    fn try_out(&self, file: &str, names: &HashSet<String>) -> Result<scene::Added, String> {
        self.try_deep(file, names, &mut Vec::new())
    }

    /// [`SceneFiles::try_out`] for a file that is in a prefab in each of `outer`.
    fn try_deep(
        &self,
        file: &str,
        names: &HashSet<String>,
        outer: &mut Vec<String>,
    ) -> Result<scene::Added, String> {
        if outer.iter().any(|f| f == file) {
            return Err(format!(
                "`{file}` has itself inside, so it would never end."
            ));
        }
        let added = self.load(World::new(0), file)?;
        outer.push(file.into());
        let inside = added.scene.world.query::<Prefab>();
        if !inside.is_empty() {
            let mut names = names.clone();
            let all = added.scene.world.query::<Name>();
            names.extend(all.into_iter().map(|(_, n)| n.0.clone()));
            for (_, p) in inside {
                let part = self.try_deep(&p.file, &names, outer);
                let part = part.map_err(|e| format!("in `{file}`, Prefab: {e}"))?;
                if part.entities.is_empty() {
                    return Err(format!("`{}` has no entity to spawn.", p.file));
                }
            }
        }
        outer.pop();
        keeps(&added.scene.world).map_err(|e| format!("in `{file}`, {e}"))?;
        added
            .check_parents(|id| names.contains(id))
            .map_err(|e| format!("in `{file}`, {e}"))?;
        if let Some(check) = &self.check {
            check(&added.scene.world).map_err(|e| format!("in `{file}`, {e}"))?;
        }
        Ok(added)
    }
}

fn files(world: &World) -> Result<SceneFiles, String> {
    world.resource::<SceneFiles>().cloned().ok_or_else(|| {
        "nothing says where this world's scene files are. `noir run` does; a test must insert a `SceneFiles` resource.".into()
    })
}

/// Switches to another scene file, named relative to the game's main scene.
///
/// The file is checked now, and an error leaves the game as it was. The
/// switch comes when the current system ends: every entity without a
/// [`Keep`] goes, and the new scene's arrive. `view` and `clear` change with
/// the scene. Keys and the window stay as the main scene set them.
pub fn change_scene(world: &mut World, file: &str) -> Result<(), String> {
    let files = check_level(world, file)?;
    let file = file.to_string();
    world.defer(move |w| switch(w, &files, &file));
    Ok(())
}

/// Finds out if [`change_scene`] would work.
fn check_level(world: &World, file: &str) -> Result<SceneFiles, String> {
    let files = files(world)?;
    let kept: HashSet<String> = kept_names(world).into_iter().map(|(_, n)| n).collect();
    let new = files.try_out(file, &kept)?;
    if let Some(actions) = &files.actions
        && let Some((a, _)) = new.scene.binds.iter().find(|(a, _)| !actions.contains(a))
    {
        return Err(format!(
            "in `{file}`, action `{a}` isn't bound in the game's main scene. Add its `bind` line there: keys come from the main scene."
        ));
    }
    Ok(files)
}

fn kept_names(world: &World) -> Vec<(Entity, String)> {
    world
        .query::<Keep>()
        .into_iter()
        .filter_map(|(e, _)| Some((e, world.get::<Name>(e)?.0.clone())))
        .collect()
}

fn switch(world: &mut World, files: &SceneFiles, file: &str) {
    for e in world.entities() {
        if world.get::<Keep>(e).is_none() {
            world.despawn(e);
        }
    }
    // The lowest free slot comes first again, so that the new things have the order of the file.
    // The focus in a menu goes by it, and what is drawn on top.
    world.free_slots_in_order();
    world.remove_resource::<crate::time::Over>();
    let kept: HashSet<String> = kept_names(world).into_iter().map(|(_, n)| n).collect();
    let live = std::mem::replace(world, World::new(0));
    let added = files
        .load(live, file)
        .expect("change_scene loaded the same text");
    *world = added.scene.world;
    for e in added.entities {
        if world.get::<Name>(e).is_some_and(|n| kept.contains(&n.0)) {
            world.despawn(e);
        }
    }
    world.insert_resource(CurrentScene(file.into()));
    crate::attach::attach(world);
    crate::space::cameras(world);
}

/// Adds the entities in a scene file to the running game and returns the
/// first one, moved to (`x`, `y`). `file` is relative to the main scene.
///
/// The file is an ordinary scene, so it can hold several entities; attach
/// the others to the first with a `Parent` and they come along. Each gets
/// its id plus a number, such as `tank_12_0`, so many copies can live side by
/// side, and links between them (`Parent of=tank`) follow the new ids. The
/// file's own `view`, `clear`, `gravity` and `bind` lines don't count.
pub fn spawn_prefab(world: &mut World, file: &str, x: f32, y: f32) -> Result<Entity, String> {
    spawn(world, file, |w, e| w.insert(e, Position { x, y }))
}

/// [`spawn_prefab`] in 3D: puts the first entity's `Transform` at
/// (`x`, `y`, `z`) and keeps its rotation and scale.
pub fn spawn_prefab_3d(
    world: &mut World,
    file: &str,
    [x, y, z]: [f32; 3],
) -> Result<Entity, String> {
    spawn(world, file, |w, e| {
        let t = w.get::<Transform>(e).copied().unwrap_or_default();
        w.insert(e, Transform { x, y, z, ..t });
    })
}

fn spawn(
    world: &mut World,
    file: &str,
    place: impl Fn(&mut World, Entity),
) -> Result<Entity, String> {
    let (added, files) = bring(world, file)?;
    let root = added[0];
    let name = new_name(world, root, root);
    link(world, &files, &added, name);
    place(world, root);
    crate::attach::attach(world);
    Ok(root)
}

/// Finds out if a prefab can be spawned.
fn check_prefab(world: &World, file: &str) -> Result<SceneFiles, String> {
    let files = files(world)?;
    if !files.good.borrow().contains(file) {
        let names = world
            .query::<Name>()
            .into_iter()
            .map(|(_, n)| n.0.clone())
            .collect();
        let added = files.try_out(file, &names)?;
        if added.entities.is_empty() {
            return Err(format!("`{file}` has no entity to spawn."));
        }
        files.good.borrow_mut().insert(file.into());
    }
    Ok(files)
}

/// Adds the entities of a prefab, still with the ids they have in the file.
fn bring(world: &mut World, file: &str) -> Result<(Vec<Entity>, SceneFiles), String> {
    let files = check_prefab(world, file)?;
    let view = world.resource::<ViewSize>().copied();
    let clear = world.resource::<scene::ClearColor>().copied();
    let gravity = world.resource::<scene::SceneGravity>().copied();
    let live = std::mem::replace(world, World::new(0));
    let added = files.load(live, file).expect("the same text loaded before");
    let missing = added.check_parents(|_| false).err();
    *world = added.scene.world;
    match view {
        Some(v) => world.insert_resource(v),
        None => drop(world.remove_resource::<ViewSize>()),
    }
    match clear {
        Some(c) => world.insert_resource(c),
        None => drop(world.remove_resource::<scene::ClearColor>()),
    }
    match gravity {
        Some(g) => world.insert_resource(g),
        None => drop(world.remove_resource::<scene::SceneGravity>()),
    }
    if let Some(e) = missing {
        for e in added.entities {
            world.despawn(e);
        }
        return Err(format!("in `{file}`, {e}"));
    }
    Ok((added.entities, files))
}

/// The id of `e` with the number of its prefab's first entity, so that it's the only one.
fn new_name(world: &World, e: Entity, root: Entity) -> Option<String> {
    let Name(old) = world.get(e)?;
    Some(format!("{old}_{}_{}", root.index(), root.generation()))
}

/// Gives each entity of a prefab an id of its own, the first one `first`, and points the links
/// between them at those.
fn link(world: &mut World, files: &SceneFiles, added: &[Entity], first: Option<String>) {
    let root = added[0];
    let mut ids: HashMap<String, String> = HashMap::new();
    for e in added {
        let new = match *e == root {
            true => first.clone(),
            false => new_name(world, *e, root),
        };
        if let (Some(Name(old)), Some(new)) = (world.get(*e), new) {
            ids.insert(old.clone(), new);
        }
    }
    for e in added {
        if let Some(n) = world.get_mut::<Name>(*e)
            && let Some(new) = ids.get(&n.0)
        {
            n.0 = new.clone();
        }
        files.registry.relink(world, *e, &ids);
    }
}

/// How many prefabs may be inside one another.
const DEEPEST: usize = 16;

/// System: gets each frame ready for the rules. It tells every [`Levels`] in its first frame
/// which level this is, and unpacks what the scene has in a [`Prefab`].
pub fn begin(world: &mut World) {
    let new = |e: &Entity| world.get::<Levels>(*e).is_some_and(|l| l.now.is_empty());
    let all: Vec<Entity> = world.entities_with::<Levels>();
    for e in all.into_iter().filter(new).collect::<Vec<_>>() {
        let now = current(world);
        world.get_mut::<Levels>(e).expect("listed").now = now;
    }
    prefabs(world);
}

/// The scene file being played, as [`change_scene`] takes it.
fn current(world: &World) -> String {
    match world.resource::<CurrentScene>() {
        Some(CurrentScene(file)) => file.clone(),
        None => {
            let files = world.resource::<SceneFiles>();
            files.map_or(String::new(), |f| f.main.clone())
        }
    }
}

/// System: fills in the entities that have a [`Prefab`]. The rules run between two of these, so
/// what they spawn is whole before anything moves.
pub fn prefabs(world: &mut World) {
    let mut waiting = world.entities_with::<Prefab>();
    if waiting.is_empty() {
        return;
    }
    for _ in 0..DEEPEST {
        for e in waiting {
            let file = world.get::<Prefab>(e).map(|p| p.file.clone());
            if let Some(file) = file
                && let Err(m) = unpack(world, e, &file)
            {
                return crate::rules::stop(world, format!("Prefab: {m}"));
            }
        }
        waiting = world.entities_with::<Prefab>();
        if waiting.is_empty() {
            return crate::attach::attach(world);
        }
    }
    let file = &world.get::<Prefab>(waiting[0]).expect("listed").file;
    let m = format!("Prefab: `{file}` has itself inside, so it would never end.");
    crate::rules::stop(world, m);
}

/// Fills `e` with what `file` describes.
fn unpack(world: &mut World, e: Entity, file: &str) -> Result<(), String> {
    world.remove::<Prefab>(e);
    let (added, files) = bring(world, file)?;
    let root = added[0];
    let name = match world.get::<Name>(e) {
        Some(n) => Some(n.0.clone()),
        None => new_name(world, root, root),
    };
    link(world, &files, &added, name);
    let has = files.registry.keep(world, e).components;
    let mut kept = files.registry.keep(world, root);
    let new = |(name, _): &(&str, _)| !has.iter().any(|(n, _)| n == name);
    kept.components.retain(new);
    let map = kept.components.iter().any(|(n, _)| *n == "Tilemap");
    world.despawn(root);
    files.registry.restore(world, e, kept);
    if map {
        crate::tilemap::read_file(world, e, &|map| files.text(map))?;
    }
    Ok(())
}

/// System: does what rules asked a [`Levels`] for. Runs last in a frame.
pub fn levels(world: &mut World) {
    let all = world.entities_with::<Levels>();
    if all.is_empty() {
        return;
    }
    let asked = all.iter().find_map(|e| {
        let l = world.get::<Levels>(*e).expect("listed");
        (!l.next.is_empty()).then(|| l.next.clone())
    });
    if world.knows::<Fade>() && fade(world, asked.is_some()) {
        for e in all {
            let l = world.get_mut::<Levels>(e).expect("listed");
            l.next
                .clone_from(asked.as_ref().expect("only then it waits"));
            l.began = false;
        }
        return;
    }
    let now = asked.clone().unwrap_or_else(|| current(world));
    for e in all {
        *world.get_mut::<Levels>(e).expect("listed") = Levels {
            next: String::new(),
            now: now.clone(),
            began: asked.is_some(),
        };
    }
    if let Some(file) = asked
        && let Err(m) = change_scene(world, &file)
    {
        crate::rules::stop(world, format!("Levels: {m}"));
    }
}

/// Says what is wrong with a file that a [`Levels`] or [`Prefab`] is about to get, if `field` of
/// `component` is one. Rules ask before they change anything, so the message has their line.
pub fn check_field(world: &World, component: &str, field: &str, file: &str) -> Result<(), String> {
    match (component, field) {
        ("Levels", "next") if !file.is_empty() => check_level(world, file).map(|_| ()),
        ("Prefab", "file") => check_prefab(world, file).map(|_| ()),
        _ => Ok(()),
    }
}

/// Reads a level or prefab that the game may use later, to find its mistakes now.
pub fn read(world: &World, file: &str) -> Result<(), String> {
    read_deep(&files(world)?, file, &mut Vec::new())
}

/// [`read`] for a file that is in a prefab in each of `outer`.
fn read_deep(files: &SceneFiles, file: &str, outer: &mut Vec<String>) -> Result<(), String> {
    if outer.iter().any(|f| f == file) {
        return Err(format!(
            "`{file}` has itself inside, so it would never end."
        ));
    }
    let world = files.load(World::new(0), file)?.scene.world;
    let within = |e: String| format!("in `{file}`, {e}");
    keeps(&world).map_err(within)?;
    if let Some(check) = &files.check {
        check(&world).map_err(within)?;
    }
    outer.push(file.into());
    for (_, p) in world.query::<Prefab>() {
        read_deep(files, &p.file, outer).map_err(within)?;
    }
    outer.pop();
    Ok(())
}

/// The id of `e` for a message, as a scene writes it.
fn id(world: &World, e: Entity) -> String {
    let name = world.get::<Name>(e);
    name.map_or(String::new(), |n| format!("[{}]: ", n.0))
}

/// Finds a [`Levels`] that would go away.
fn keeps(world: &World) -> Result<(), String> {
    let lost = |(e, _): &(Entity, &Levels)| world.get::<Keep>(*e).is_none();
    match world.query::<Levels>().into_iter().find(lost) {
        Some((e, _)) => Err(format!(
            "{}`Levels` needs `Keep` too, or it would be gone in the next level.",
            id(world, e)
        )),
        None => match world
            .query::<Fade>()
            .into_iter()
            .find(|(e, _)| world.get::<Levels>(*e).is_none())
        {
            Some((e, _)) => Err(format!(
                "{}`Fade` needs a `Levels` on the same thing, because it fades from one level to the next.",
                id(world, e)
            )),
            None => Ok(()),
        },
    }
}

/// Finds a [`Levels`] or [`Prefab`] in a scene that can't work.
pub fn check(world: &World) -> Result<(), String> {
    keeps(world)?;
    for (e, p) in world.query::<Prefab>() {
        check_prefab(world, &p.file).map_err(|m| format!("{}Prefab: {m}", id(world, e)))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attach::Parent;
    use crate::components::{Camera2d, Image};
    use crate::scene::find;

    const FILES: [(&str, &str); 9] = [
        (
            "main.scene",
            "noir-scene 1\nview 320 180\nbind go G\n[score]\nText text=0\nKeep\n[hero]\nPosition x=5 y=6\nKeep\n[rock]\nPosition\n",
        ),
        (
            "levels/two.scene",
            "noir-scene 1\nview 100 50\nclear #ff0000\ngravity 0 90\nbind go H\n[hero]\nPosition x=99 y=99\n[tree]\ninclude tree.scene\n\
             [hat]\nParent of=hero y=-4\n[map]\nPosition\nTilemap file=two.txt legend=\"=#ffffff\" solid==\n",
        ),
        (
            "levels/tree.scene",
            "noir-scene 1\n[t]\nPosition x=1 y=2\nImage file=tree.png\n",
        ),
        ("levels/two.txt", "..\n==\n"),
        (
            "tank.scene",
            "noir-scene 1\nview 9 9\ngravity 5 5\n[tank]\nPosition\nSprite w=8 h=8\n[turret]\nParent of=tank y=-6\n[eye]\nCamera2d target=turret\n",
        ),
        ("bad.scene", "noir-scene 1\n[a]\nPosition x=oops\n"),
        ("keys.scene", "noir-scene 1\nbind fly F\n[a]\nPosition\n"),
        ("bar.scene", "noir-scene 1\n[bar]\nParent of=hero\n"),
        (
            "saved.scene",
            "noir-scene 1\nsave frame=0 seed=0 rng=1,1 slots= free=\n",
        ),
    ];

    fn game() -> World {
        let read = |f: &str| {
            FILES
                .iter()
                .find(|(n, _)| *n == f)
                .map(|(_, t)| t.to_string())
                .ok_or(format!("no `{f}`"))
        };
        let mut w = scene::load(FILES[0].1, &Registry::new(), 3).unwrap().world;
        w.insert_resource(SceneFiles::new(Registry::new(), read).actions(vec!["go".into()]));
        w
    }

    #[test]
    fn things_of_a_level_keep_the_order_of_its_file() {
        let mut w = game();
        for _ in 0..3 {
            change_scene(&mut w, "levels/two.scene").unwrap();
            w.apply_deferred();
            let text = files(&w).unwrap().text("levels/two.scene").unwrap();
            let places: Vec<_> = (w.query::<Name>().iter())
                .filter(|(_, n)| n.0 != "hero")
                .filter_map(|(_, n)| text.find(&format!("[{}]", n.0)))
                .collect();
            assert!(places.len() > 1 && places.is_sorted(), "{text}: {places:?}");
        }
    }

    #[test]
    fn a_level_replaces_all_but_kept_entities() {
        let mut w = game();
        let hero = find(&w, "hero").unwrap();
        w.insert(hero, Position { x: 50.0, y: 40.0 });
        let rng = w.rng.state();
        w.advance_frame();
        change_scene(&mut w, "levels/two.scene").unwrap();
        assert!(find(&w, "rock").is_some(), "waits for the system to end");
        w.apply_deferred();
        assert!(find(&w, "rock").is_none());
        assert_eq!(find(&w, "hero"), Some(hero));
        assert_eq!(
            *w.get::<Position>(hero).unwrap(),
            Position { x: 50.0, y: 40.0 }
        );
        let hat = find(&w, "hat").unwrap();
        assert_eq!(
            *w.get::<Position>(hat).unwrap(),
            Position { x: 50.0, y: 36.0 }
        );
        // Files named by a level in a folder are found in that folder.
        let tree = find(&w, "tree").unwrap();
        assert_eq!(w.get::<Image>(tree).unwrap().file, "levels/tree.png");
        assert!(crate::tilemap::solid(&w, 4.0, 12.0, 2.0, 2.0));
        assert_eq!(w.resource::<ViewSize>().unwrap().0, [100.0, 50.0]);
        assert_eq!(
            w.resource::<scene::ClearColor>().unwrap().0,
            [255, 0, 0, 255]
        );
        let gravity = w.resource::<scene::SceneGravity>().unwrap();
        assert_eq!(gravity.0, Some([0.0, 90.0]));
        assert_eq!((w.frame(), w.seed(), w.rng.state()), (1, 3, rng));
        assert_eq!(
            w.query::<Name>()
                .iter()
                .filter(|(_, n)| n.0 == "hero")
                .count(),
            1
        );
    }

    fn add(w: &mut World, prefab: &str) -> Entity {
        let e = w.spawn();
        w.insert(
            e,
            Prefab {
                file: prefab.into(),
            },
        );
        e
    }

    #[test]
    fn a_prefab_fills_in_what_is_missing() {
        let mut w = game();
        let e = add(&mut w, "tank.scene");
        w.insert(e, Position { x: 40.0, y: 30.0 });
        let two = add(&mut w, "tank.scene");
        prefabs(&mut w);
        assert_eq!(crate::rules::error(&w), None);
        assert_eq!(
            *w.get::<Position>(e).unwrap(),
            Position { x: 40.0, y: 30.0 }
        );
        assert!(w.get::<Prefab>(e).is_none() && w.get::<Prefab>(two).is_none());
        for e in [e, two] {
            assert_eq!(w.get::<crate::components::Sprite>(e).unwrap().w, 8.0);
            // Its turret goes with it, and not with the other tank.
            let Name(name) = w.get(e).unwrap();
            let turrets = w.query::<Parent>();
            let mine = turrets.iter().filter(|(_, p)| p.of == *name);
            assert_eq!(mine.count(), 1, "{name}");
        }
        // Its own view and gravity don't count.
        assert_eq!(w.resource::<ViewSize>().unwrap().0, [320.0, 180.0]);

        add(&mut w, "bad.scene");
        prefabs(&mut w);
        assert!(crate::rules::error(&w).unwrap().contains("line 3"));
    }

    #[test]
    fn rules_switch_levels_by_a_field() {
        let mut w = game();
        let g = w.spawn();
        w.insert(g, Levels::default());
        assert!(check(&w).unwrap_err().contains("`Keep`"));
        w.insert(g, Keep {});
        check(&w).unwrap();
        let read = |w: &World| w.get::<Levels>(g).unwrap().clone();
        begin(&mut w);
        assert!(read(&w).began && read(&w).now == "main.scene");
        levels(&mut w);
        assert!(!read(&w).began);

        w.get_mut::<Levels>(g).unwrap().next = "levels/two.scene".into();
        levels(&mut w);
        w.apply_deferred();
        assert!(find(&w, "tree").is_some() && find(&w, "rock").is_none());
        let now = read(&w);
        assert!(now.began && now.next.is_empty() && now.now == "levels/two.scene");

        w.get_mut::<Levels>(g).unwrap().next = "none.scene".into();
        levels(&mut w);
        assert!(crate::rules::error(&w).unwrap().contains("none.scene"));
    }

    #[test]
    fn a_fade_goes_dark_before_the_next_level_and_back_after_it() {
        let mut w = game();
        let g = w.spawn();
        w.insert(g, Keep {});
        w.insert(
            g,
            Fade {
                seconds: 0.1,
                ..Fade::default()
            },
        );
        assert!(check(&w).unwrap_err().contains("`Levels`"));
        w.insert(g, Levels::default());
        check(&w).unwrap();
        let mut s = crate::Schedule::new();
        s.add_system("begin", begin);
        s.add_system("rules", |w| {
            let rock = find(w, "rock").or(find(w, "tree")).unwrap();
            w.get_mut::<Position>(rock).unwrap().x += 1.0;
        });
        s.add_system("levels", levels).run_always(&["levels"]);
        let look = |w: &World| {
            let rock = find(w, "rock").or(find(w, "tree")).unwrap();
            (
                w.get::<Fade>(g).unwrap().dark,
                find(w, "tree").is_some(),
                w.get::<Position>(rock).unwrap().x,
            )
        };
        s.run_frame(&mut w);
        let (dark, _, x) = look(&w);
        assert_eq!(dark, 0.0);
        w.get_mut::<Levels>(g).unwrap().next = "levels/two.scene".into();
        let mut seen = Vec::new();
        for _ in 0..20 {
            s.run_frame(&mut w);
            seen.push(look(&w));
        }
        assert_eq!(crate::rules::error(&w), None);
        let first = seen.iter().position(|s| s.1).unwrap();
        assert_eq!(first, 6, "{seen:?}");
        assert!(seen[..first].windows(2).all(|p| p[0].0 <= p[1].0));
        assert!(
            seen[..first].iter().all(|s| s.2 == x + 1.0),
            "it stands still"
        );
        assert_eq!((seen[first - 1].0, seen[first].0), (1.0, 1.0));
        assert!(
            seen[first..]
                .windows(2)
                .all(|p| p[0].0 >= p[1].0 && p[0].2 + 1.0 == p[1].2)
        );
        assert_eq!(seen[19].0, 0.0);
        assert!(!w.get::<Levels>(g).unwrap().began);
    }

    #[test]
    fn a_bad_level_leaves_the_game_alone() {
        let mut w = game();
        let before = w.state_hash();
        for (file, why) in [
            ("bad.scene", "line 3"),
            ("none.scene", "no `none.scene`"),
            ("../x.scene", "leaves the game's folder"),
            ("keys.scene", "action `fly`"),
            ("saved.scene", "save"),
        ] {
            let e = change_scene(&mut w, file).unwrap_err();
            assert!(e.contains(why), "{file}: {e}");
            w.apply_deferred();
            assert_eq!(w.state_hash(), before);
        }
        assert!(spawn_prefab(&mut w, "bad.scene", 0.0, 0.0).is_err());
        assert_eq!(w.state_hash(), before);
        let e = change_scene(&mut World::new(0), "bad.scene").unwrap_err();
        assert!(e.contains("SceneFiles"), "{e}");
    }

    #[test]
    fn prefabs_spawn_side_by_side() {
        let mut w = game();
        let a = spawn_prefab(&mut w, "tank.scene", 10.0, 20.0).unwrap();
        let b = spawn_prefab(&mut w, "tank.scene", 70.0, 20.0).unwrap();
        let turrets: Vec<_> = w
            .query::<Parent>()
            .into_iter()
            .map(|(e, p)| (find(&w, &p.of).unwrap(), *w.get::<Position>(e).unwrap()))
            .collect();
        assert_eq!(
            turrets,
            [
                (a, Position { x: 10.0, y: 14.0 }),
                (b, Position { x: 70.0, y: 14.0 })
            ]
        );
        for (_, c) in w.query::<Camera2d>() {
            assert!(find(&w, &c.target).is_some(), "{}", c.target);
        }
        assert_eq!(w.resource::<ViewSize>().unwrap().0, [320.0, 180.0]);
        assert_eq!(w.resource::<scene::SceneGravity>().unwrap().0, None);
        w.despawn(a);
        crate::attach::attach(&mut w);
        assert_eq!(w.query::<Parent>().len(), 1);
        // A prefab can hang on something already in the game, while it's there.
        spawn_prefab(&mut w, "bar.scene", 0.0, 0.0).unwrap();
        w.despawn(find(&w, "hero").unwrap());
        crate::attach::attach(&mut w);
        let n = w.len();
        assert!(spawn_prefab(&mut w, "bar.scene", 0.0, 0.0).is_err());
        assert_eq!(w.len(), n);
    }

    #[test]
    fn a_save_keeps_spawned_prefabs_attached() {
        let mut s = scene::load(FILES[0].1, &Registry::new(), 3).unwrap();
        s.world = game();
        spawn_prefab(&mut s.world, "tank.scene", 10.0, 20.0).unwrap();
        change_scene(&mut s.world, "levels/two.scene").unwrap();
        s.world.apply_deferred();
        spawn_prefab(&mut s.world, "tank.scene", 30.0, 20.0).unwrap();
        let reg = Registry::new();
        let text = scene::save_game(&s, &reg);
        let mut again = scene::load(&text, &reg, 0).unwrap();
        let map = find(&again.world, "map").unwrap();
        again
            .world
            .get_mut::<Tilemap>(map)
            .unwrap()
            .fill(FILES[3].1);
        assert_eq!(again.world.state_hash(), s.world.state_hash());
        assert_eq!(
            again.world.resource(),
            Some(&CurrentScene("levels/two.scene".into()))
        );
        assert_eq!((again.view, again.clear), ([100.0, 50.0], [255, 0, 0, 255]));
    }
}
