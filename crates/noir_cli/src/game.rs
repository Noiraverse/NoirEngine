//! A running game that keys, agents and windows all drive the same way.
//!
//! Every input, from a keyboard or from the control channel, becomes an
//! action queued for the next frame, so it lands on a known frame and is
//! recorded like any other input.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::debug::Meter;
use crate::online::{Link, Online};
use noir_core::levels::SceneFiles;
use noir_core::replay::{Divergence, Runner};
use noir_core::sample::{self, Position, Velocity};
use noir_core::scene::{self, Registry};
use noir_core::touch::{self, Act, Phase, Touches};
use noir_core::{Profile, Schedule, World};
use noir_physics::saved::Store;
use noir_render::{Frame, Offscreen, pixel_hash, sample_frame, scene_frame_fit, write_png};
use serde_json::{Value, json};
use winit::keyboard::KeyCode;

/// Size of screenshots: the sample's 320x180 world at 2x.
pub const SHOT_SIZE: (u32, u32) = (640, 360);

/// What a run plays: the built-in sample or a scene file.
pub enum Content {
    Sample,
    Scene {
        path: PathBuf,
        view: [f32; 2],
        clear: [u8; 4],
        /// `bind` lines: each action and the keys that trigger it.
        binds: Vec<(String, Vec<String>)>,
        /// The `window` line.
        window: noir_core::scene::WindowSettings,
        /// The scene file and each file it includes, with their modified
        /// times, so an edit to any of them reloads the scene.
        files: Vec<(PathBuf, Option<SystemTime>)>,
        /// Whether the game has rules in Noira: a `main.na` next to the
        /// scene, or rules compiled in.
        rules: bool,
        /// Names in the rules that nothing answers to. The game plays, and `noir check` lists them.
        doubts: Vec<String>,
    },
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Components scene files may use.
pub fn registry() -> Registry {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    for add in &crate::game_def().components {
        add(&mut r);
    }
    r
}

/// The same with the components that the rules of this game declare.
pub fn registry_of(world: &World) -> Registry {
    let mut r = registry();
    for d in world.declared() {
        // It took the name when the game loaded, so it still can.
        let _ = r.declare(d.name(), d.schema().clone());
    }
    r
}

/// A component's fields as a scene file writes them, with numbers and booleans as JSON ones.
fn fields_json(
    reg: &Registry,
    world: &World,
    e: noir_core::Entity,
    component: &str,
) -> Option<serde_json::Map<String, Value>> {
    use noir_core::fields::FieldData;
    let fields = reg.fields(world, e, component)?;
    let kinds = reg.by_name(component)?;
    // A text such as "007" is no number.
    let is_text = |k: &str| matches!(kinds.get(world, e, k), Some(FieldData::Text(_)));
    let value = |k: &str, v: String| match (v.parse::<f64>(), v.as_str()) {
        _ if is_text(k) => json!(v),
        (Ok(f), _) if f.is_finite() => json!(f),
        (_, "true") => json!(true),
        (_, "false") => json!(false),
        _ => json!(v),
    };
    Some(
        fields
            .into_iter()
            .map(|(k, v)| (k.into(), value(k, v)))
            .collect(),
    )
}

/// Reads a scene file. A directory means its `main.scene`.
/// Every control-channel `cmd`, as `handle` matches them.
pub const CONTROL_COMMANDS: &[&str] = &[
    "press",
    "hold",
    "release",
    "pointer",
    "stick",
    "look",
    "type",
    "touch",
    "spawn",
    "despawn",
    "step",
    "rebind",
    "pause",
    "resume",
    "state",
    "query",
    "profile",
    "screenshot",
    "result",
    "quit",
];

/// Where control-channel screenshots go: `noir-shots-` and this process's id
/// in the system's temp folder, so two games never share one (TOOLS-14). A client names a file inside it, never a path elsewhere,
/// so it can't overwrite a game's images or other files.
pub fn shots_dir() -> PathBuf {
    std::env::temp_dir().join(format!("noir-shots-{}", std::process::id()))
}

/// Where a player's rebound keys are saved, beside the scene.
pub const BINDINGS_FILE: &str = "bindings.txt";

/// Where things with a `Saved` are kept between runs, beside the scene.
pub const SAVED_FILE: &str = "saved.txt";

/// Where a damaged [`SAVED_FILE`] goes.
pub const DAMAGED_FILE: &str = "saved.damaged.txt";

/// Reads what earlier runs of a game kept. A file that isn't there yet is empty. With `set_aside`,
/// a damaged one gets the name [`DAMAGED_FILE`] and the game starts afresh, because a player who
/// double-clicked it wouldn't see why it doesn't open.
pub fn read_saved(file: &Path, set_aside: bool) -> Result<Store, String> {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(format!("cannot read `{}`: {e}.", file.display())),
    };
    let store = String::from_utf8(bytes)
        .map_err(|_| "it isn't UTF-8 text.".to_string())
        .and_then(|text| Store::read(text.lines()));
    let why = match store {
        Ok(store) => return Ok(store),
        Err(e) => format!("`{}`: {e}", file.display()),
    };
    if set_aside && std::fs::rename(file, file.with_file_name(DAMAGED_FILE)).is_ok() {
        eprintln!(
            "{{\"event\":\"saved_damaged\",\"kept_as\":\"{DAMAGED_FILE}\",\"reason\":{}}}",
            json!(why)
        );
        return Ok(Store::default());
    }
    Err(format!(
        "{why} Fix or delete the file. Deleting it starts the game afresh."
    ))
}

/// Writes what the game keeps for its next run, if it keeps anything.
pub fn write_saved(file: &Path, world: &World) -> Result<(), String> {
    let Some(store) = world.resource::<Store>().filter(|s| s.changes > 0) else {
        return Ok(());
    };
    let earlier = SAVING.lock().map_or(None, |mut s| s.take());
    if let Some(earlier) = earlier {
        let _ = earlier.join();
    }
    write_whole(file, &store.text())
}

/// The save that is on its way to the disk while the game goes on.
static SAVING: std::sync::Mutex<Option<std::thread::JoinHandle<Result<(), String>>>> =
    std::sync::Mutex::new(None);

/// A crash or a power cut half way leaves the old file whole.
fn write_whole(file: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    // Two copies of a game can save at the same moment.
    let new = file.with_extension(format!("{}.new", std::process::id()));
    std::fs::File::create(&new)
        .and_then(|mut f| {
            f.write_all(text.as_bytes())?;
            // Otherwise the new name can be on the disk before what is in it.
            f.sync_all()
        })
        .and_then(|()| std::fs::rename(&new, file))
        .inspect_err(|_| drop(std::fs::remove_file(&new)))
        .map_err(|e| format!("cannot save `{}`: {e}.", file.display()))
}

/// Why a scene in `dir` plays without its game's code, when `dir` is a game
/// crate other than the one running (NEW-7).
fn other_game(dir: &Path) -> Option<String> {
    if !dir.join("Cargo.toml").is_file() {
        return None;
    }
    let real = |p: &Path| p.canonicalize().ok();
    let running = crate::game_def()
        .scene
        .as_deref()
        .and_then(Path::parent)
        .and_then(real);
    if running.is_some() && running == real(dir) {
        return None;
    }
    let shown = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    Some(format!(
        "`{}` is a game crate. `noir run --scene` plays only its scene, without the game's Rust code; to play the whole game, run `cargo run --release -- run` in that folder.",
        shown.display()
    ))
}

/// A file in `sounds/`: its path, modified time and size.
type SoundFile = (PathBuf, Option<SystemTime>, u64);

/// The folder of the scene read last, for [`crate::read_file`].
pub static SCENE_DIR: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

pub fn read_scene(path: &Path, seed: u64) -> Result<(Content, World), String> {
    read_scene_tried(path, seed, &mut Vec::new(), None)
}

/// Brings the rules in Noira of the game at `path` up to date, and gives back
/// what changed, as lines to print.
pub fn fix(path: &Path) -> Result<String, String> {
    let mut said = String::new();
    read_scene_tried(path, 0, &mut Vec::new(), Some(&mut said))?;
    Ok(said)
}

/// Like [`read_scene`], adding to `tried` each scene file it read or tried
/// to, also when the load fails, so a reload can watch a broken include. With
/// `fix`, the rules can be for an older Noira and are brought up to date.
/// What changed goes into it, and the world doesn't play by them then.
fn read_scene_tried(
    path: &Path,
    seed: u64,
    tried: &mut Vec<PathBuf>,
    fix: Option<&mut String>,
) -> Result<(Content, World), String> {
    // A game with its rules compiled in plays by those.
    let compiled = noir_core::rules::compiled().is_some();
    if let Some(e) = noir_rules::not_a_game(path).filter(|_| !compiled) {
        return Err(e);
    }
    if let Some(e) = noir_rules::older_name(path).filter(|_| !compiled && fix.is_none()) {
        return Err(e);
    }
    let path = if path.is_dir() {
        path.join("main.scene")
    } else {
        path.to_path_buf()
    };
    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "cannot read scene `{}`: {e}. Check the path.",
            path.display()
        )
    })?;
    let dir = path.parent().unwrap_or(Path::new("."));
    if let Ok(mut d) = SCENE_DIR.lock() {
        *d = Some(dir.to_path_buf());
    }
    tried.push(path.clone());
    let included = std::cell::RefCell::new(tried);
    let include = |file: &str| {
        scene::inside_folder(file)?;
        let file = dir.join(file);
        included.borrow_mut().push(file.clone());
        std::fs::read_to_string(&file)
            .map_err(|e| format!("cannot read it next to the scene ({e})"))
    };
    let other = other_game(dir);
    let found = match compiled {
        true => None,
        false => noir_rules::find(dir).or_else(|| noir_rules::find_older(dir)),
    };
    let name = |file: &Path| {
        let name = file.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    let rules = match &found {
        Some(file) if fix.is_some() => Some(noir_rules::Source::read_older(dir, &name(file))?),
        Some(file) => {
            included.borrow_mut().push(file.clone());
            noir_rules::same_noira(dir)?;
            let mut looked = Vec::new();
            let rules = noir_rules::Source::read(dir, &name(file), &mut looked);
            included.borrow_mut().extend(looked);
            Some(rules?)
        }
        None => None,
    };
    let engines = || -> Result<Registry, String> {
        let mut r = registry();
        noir_core::rules::declare(&mut r)?;
        Ok(r)
    };
    let registry = || -> Result<Registry, String> {
        let mut r = engines()?;
        if let Some(rules) = &rules {
            noir_rules::declare(rules, &mut r)?;
        }
        Ok(r)
    };
    let of_scene = |found: Vec<scene::SceneError>| {
        let line = |e: scene::SceneError| {
            let why = other
                .as_deref()
                .filter(|_| e.message.contains("unknown component"));
            let why = why.map_or(String::new(), |why| format!(" {why}"));
            format!("scene `{}`, {e}{why}", path.display())
        };
        found.into_iter().map(line).collect::<Vec<_>>()
    };
    // Every mistake is listed, so that nobody has to fix them one by one to see the next.
    let mut mistakes = Vec::new();
    if let Err(e) = registry() {
        // Without the components of the rules, the scene can still have others.
        let (found, _) = scene::mistakes(&text, &engines()?, &include, false);
        mistakes = of_scene(found);
        mistakes.push(e);
        return Err(mistakes.join("\n"));
    }
    let mut s = match scene::load_with(&text, &registry()?, seed, &include) {
        Ok(s) => s,
        Err(_) => {
            let (found, rest) = scene::mistakes(&text, &registry()?, &include, true);
            mistakes = of_scene(found);
            match rest.filter(|_| fix.is_none()) {
                Some(rest) => rest,
                None => return Err(mistakes.join("\n")),
            }
        }
    };
    static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if let Some(why) = other
        && !TOLD.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        eprintln!("note: {why}");
    }
    // Every scene gets the menu keys: game code can add a menu to a scene
    // that has none in its file (PLAYBACK-19).
    for (action, keys) in noir_core::ui::DEFAULT_BINDS {
        if !s.binds.iter().any(|(a, _)| a == action) {
            s.binds
                .push((action.into(), keys.iter().map(|k| k.to_string()).collect()));
        }
    }
    s.world
        .insert_resource(noir_core::input::UsualKeys(s.binds.clone()));
    let saved = dir.join(BINDINGS_FILE);
    if let Ok(text) = std::fs::read(&saved) {
        // Nobody who double-clicked a game would see why it doesn't open.
        let text = String::from_utf8_lossy(&text);
        for wrong in noir_core::input::apply_bindings(&mut s.binds, &text) {
            eprintln!(
                "{{\"event\":\"bindings_damaged\",\"reason\":{}}}",
                json!(format!(
                    "`{}`, {wrong} The scene's keys count there.",
                    saved.display()
                ))
            );
        }
    }
    s.world
        .insert_resource(noir_core::input::Keys(s.binds.clone()));
    let note = |file: &Path| included.borrow_mut().push(file.into());
    if let Err(e) = noir_core::tilemap::read_files_noting(&mut s.world, dir, &note) {
        mistakes.push(format!("scene `{}`, {e}", path.display()));
    }
    let files = wrong_files(&s.world, dir).into_iter();
    mistakes.extend(files.map(|e| format!("scene `{}`: {e}", path.display())));
    let root = dir.to_path_buf();
    let read = move |file: &str| {
        std::fs::read_to_string(root.join(file))
            .map_err(|e| format!("cannot read `{file}` in the game's folder: {e}."))
    };
    let root = dir.to_path_buf();
    s.world.insert_resource(
        SceneFiles::new(registry()?, read)
            .check(move |w| match wrong_files(w, &root) {
                wrong if wrong.is_empty() => Ok(()),
                wrong => Err(wrong.join(" ")),
            })
            .main(&path.file_name().unwrap_or_default().to_string_lossy())
            .actions(s.binds.iter().map(|(a, _)| a.clone()).collect()),
    );
    for checked in [
        noir_physics::saved::check(&s.world, &registry()?),
        noir_core::levels::check(&s.world),
    ] {
        if let Err(e) = checked {
            mistakes.push(format!("scene `{}`: {e}", path.display()));
        }
    }
    let mut doubts = Vec::new();
    doubts.extend(no_way_back(&s.world, &s.binds));
    doubts.extend(seeks_in_3d(&s.world));
    doubts.extend(no_open_page(&s.world));
    doubts.extend(noir_core::tilemap::unused_layers(&s.world).into_iter().map(|(file, layer)| {
        format!("nothing shows the layer `{layer}` of `{file}`. Add a thing with `Tilemap file={file} layer=\"{layer}\"`.")
    }));
    doubts.extend(wrong_targets(&s.world));
    doubts.extend(wrong_keys(&s.world, &s.binds));
    doubts.append(&mut s.doubts);
    if let Some(rules) = &rules {
        // A level with a mistake shows now, and not when someone gets to it.
        for (place, file) in rules.scene_files() {
            if scene::inside_folder(&file).is_ok() && !dir.join(&file).is_file() {
                mistakes.push(format!(
                    "{place}: there is no file `{file}` in the game's folder. Name it from the folder of `main.scene`, such as \"levels/two.scene\"."
                ));
            } else if let Err(m) = noir_core::levels::read(&s.world, &file) {
                mistakes.push(format!("{place}: {m}"));
            }
        }
        let (found, others) = other_scenes(dir, &path, &registry()?);
        for (place, start, end) in rules.scene_file_patterns() {
            for file in found.iter().filter_map(|f| name_from(dir, f)) {
                if file.len() >= start.len() + end.len()
                    && file.starts_with(&start)
                    && file.ends_with(&end)
                    && let Err(m) = noir_core::levels::read(&s.world, &file)
                {
                    mistakes.push(format!("{place}: {m}"));
                }
            }
        }
        for (file, scene) in &others {
            let file = name_from(dir, file).unwrap_or_default();
            doubts.extend(scene.doubts.iter().map(|d| format!("{file}: {d}")));
        }
        let files = s.world.resource::<SceneFiles>().expect("just inserted");
        let whole = |(file, s): (PathBuf, scene::Scene)| unpacked(s.world, &file, dir, files);
        let mut others: Vec<World> = others.into_iter().map(whole).collect();
        if !s.world.query::<noir_core::levels::Prefab>().is_empty()
            && let Some(mut again) = load_alone(&path, &registry()?)
        {
            // Maps have things too, and what is wrong with a map is said already.
            let _ = noir_core::tilemap::read_files(&mut again.world, dir);
            others.push(unpacked(again.world, &path, dir, files));
        }
        match fix {
            Some(_) if !mistakes.is_empty() => {}
            Some(said) => *said = noir_rules::fix(dir, rules, &registry()?, &s.world, &others)?,
            None => {
                let done = noir_rules::install(rules, registry()?, &mut s.world, &others);
                mistakes.extend(done.err());
                doubts.extend(wrong_names(rules, &s.binds, &dir.join("sounds")));
            }
        }
    }
    if !mistakes.is_empty() {
        mistakes.extend(doubts);
        return Err(mistakes.join("\n"));
    }
    noir_core::rules::open(&mut s.world)?;
    let mut files = included.into_inner().clone();
    files.sort();
    files.dedup();
    let content = Content::Scene {
        files: files
            .into_iter()
            .map(|f| {
                let m = modified(&f);
                (f, m)
            })
            .collect(),
        path,
        view: s.view,
        clear: s.clear,
        binds: s.binds,
        window: s.window,
        rules: rules.is_some() || compiled,
        doubts,
    };
    Ok((content, s.world))
}

/// The game's other scenes, for checking what rules may find in its levels
/// and prefabs: the files of all, and what is in those that load. The game says
/// why another doesn't when it uses it.
fn other_scenes(
    dir: &Path,
    main: &Path,
    registry: &Registry,
) -> (Vec<PathBuf>, Vec<(PathBuf, scene::Scene)>) {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let (path, name) = (entry.path(), entry.file_name());
            let skip = ["target", "dist", "golden", "build"]
                .iter()
                .any(|n| name == *n);
            match entry.file_type() {
                Ok(t) if t.is_dir() && !skip => folders.push(path),
                Ok(t)
                    if t.is_file()
                        && path != main
                        && path.extension().is_some_and(|x| x == "scene") =>
                {
                    found.push(path);
                }
                _ => {}
            }
        }
    }
    found.sort();
    let load = |file: &PathBuf| Some((file.clone(), load_alone(file, registry)?));
    let scenes = found.iter().filter_map(load).collect();
    (found, scenes)
}

/// What is in one scene file, if it loads.
fn load_alone(file: &Path, registry: &Registry) -> Option<scene::Scene> {
    let text = std::fs::read_to_string(file).ok()?;
    let folder = file.parent()?;
    let include = |f: &str| {
        scene::inside_folder(f)?;
        std::fs::read_to_string(folder.join(f)).map_err(|e| e.to_string())
    };
    scene::load_with(&text, registry, 0, &include).ok()
}

/// Fills in the prefabs that a scene `file` of the game in `dir` names, so that its things have
/// everything they have in the game.
fn unpacked(mut world: World, file: &Path, dir: &Path, files: &SceneFiles) -> World {
    let folder = file.parent().unwrap_or(dir);
    let within = name_from(dir, folder).unwrap_or_default();
    for e in world.entities_with::<noir_core::levels::Prefab>() {
        let p = world.get_mut::<noir_core::levels::Prefab>(e);
        let p = p.expect("listed");
        if !within.is_empty() && folder.join(&p.file).is_file() {
            p.file = format!("{within}/{}", p.file);
        }
    }
    // Whoever makes a thing from a file says where it goes, so the file may leave that out.
    if let Some(first) = world.entities().first().copied()
        && has_a_place_later(&world, first)
    {
        world.insert(first, noir_core::components::Position { x: 0.0, y: 0.0 });
    }
    world.insert_resource(files.clone());
    noir_core::levels::prefabs(&mut world);
    world
}

/// Whether this is something in 2D that no line of its file puts anywhere.
fn has_a_place_later(world: &World, e: noir_core::Entity) -> bool {
    use noir_core::components::{Anchor, Position, Sprite};
    use noir_core::{attach::Parent, space::Transform};
    let solid =
        world.get::<Sprite>(e).is_some() || world.get::<noir_physics::Collider>(e).is_some();
    let placed = world.get::<Position>(e).is_some()
        || world.get::<Transform>(e).is_some()
        || world.get::<Anchor>(e).is_some()
        || world.get::<Parent>(e).is_some();
    solid && !placed
}

/// How a scene or rules name `file`: from the game's folder `dir`, with `/`.
fn name_from(dir: &Path, file: &Path) -> Option<String> {
    let parts = file.strip_prefix(dir).ok()?.components();
    let parts: Option<Vec<_>> = parts.map(|p| p.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

/// Finds missing and broken files that a scene in `dir` names, so they stop
/// the load with their names instead of drawing blank.
fn wrong_files(world: &World, dir: &Path) -> Vec<String> {
    let mut wrong: Vec<String> = [
        noir_core::components::check(world),
        noir_core::clips::check(world),
        noir_physics::tiles::check(world),
        noir_physics::touches::check(world),
        noir_physics::tweens::check(world),
        noir_physics::groups::check(world),
    ]
    .into_iter()
    .filter_map(Result::err)
    .collect();
    use noir_core::{components, space, tilemap};
    let images = world
        .query::<components::Image>()
        .into_iter()
        .map(|(_, i)| ("Image", i.file.clone()));
    let tiles = world
        .query::<tilemap::Tilemap>()
        .into_iter()
        .flat_map(|(_, t)| {
            let sheets = t.tiled.iter().flat_map(|m| m.images());
            let sheets = sheets.map(|file| ("Tileset", file.clone()));
            sheets.chain([("Tilemap", t.image.clone())])
        });
    let meshes = world
        .query::<space::Mesh>()
        .into_iter()
        .map(|(_, m)| ("Mesh", m.file.clone()));
    let lods = world
        .query::<space::Lod>()
        .into_iter()
        .map(|(_, l)| ("Lod", l.file.clone()));
    let skies = world
        .query::<space::Sky>()
        .into_iter()
        .map(|(_, k)| ("Sky", k.file.clone()));
    let fonts = world
        .query::<components::Text>()
        .into_iter()
        .map(|(_, t)| ("Text", t.font.clone()));
    let named: std::collections::BTreeSet<_> = images
        .chain(tiles)
        .chain(meshes)
        .chain(lods)
        .chain(skies)
        .chain(fonts)
        .filter(|(_, file)| !file.is_empty())
        .collect();
    for (component, file) in named {
        wrong.extend(check_file(component, &file, dir).err());
    }
    wrong
}

/// What is wrong with the models of the game at `path`, in `world` and its other scenes. The game
/// plays without those, or without their pictures.
pub fn wrong_models(world: &World, path: &Path) -> Vec<String> {
    use noir_core::space::{Lod, Mesh};
    let main = match path.is_dir() {
        true => path.join("main.scene"),
        false => path.to_path_buf(),
    };
    let dir = main.parent().unwrap_or(Path::new("."));
    let (_, others) = other_scenes(dir, &main, &registry());
    let mut files = std::collections::BTreeSet::new();
    // The animations that something wants to play, by model.
    let mut plays = std::collections::BTreeSet::new();
    let mut note = |world: &World| {
        use noir_core::{clips::Clips, components::Name, space::Skeleton};
        for (e, mesh) in world.query::<Mesh>() {
            let id = world.get::<Name>(e).map_or("", |n| n.0.as_str());
            let mut add = |clip: &str| {
                if !clip.is_empty() {
                    plays.insert((mesh.file.clone(), clip.to_string(), id.to_string()));
                }
            };
            if let Some(s) = world.get::<Skeleton>(e) {
                add(&s.clip);
            }
            if let Some(c) = world.get::<Clips>(e) {
                add(&c.play);
                for clip in c.read().unwrap_or_default() {
                    add(&clip.name);
                }
            }
        }
        files.extend(
            world
                .query::<Mesh>()
                .into_iter()
                .map(|(_, m)| m.file.clone()),
        );
        files.extend(
            world
                .query::<Lod>()
                .into_iter()
                .map(|(_, l)| l.file.clone()),
        );
    };
    note(world);
    for (_, scene) in &others {
        note(&scene.world);
    }
    files.remove("");
    let mut wrong = Vec::new();
    for file in files {
        match noir_render::model_summary(&dir.join(&file)) {
            Ok(s) => {
                wrong.extend(
                    s.unread
                        .iter()
                        .map(|why| format!("model `{file}` is drawn without {why}.")),
                );
                let names = || s.clips.iter().map(|(name, _)| name.as_str());
                let missing = plays
                    .iter()
                    .filter(|(f, clip, _)| *f == file && !names().any(|n| n == clip));
                for (_, clip, id) in missing {
                    let near = scene::did_you_mean(clip, names());
                    let all: Vec<_> = s
                        .clips
                        .iter()
                        .map(|(n, t)| format!("{n} ({t:.2} s)"))
                        .collect();
                    wrong.push(format!(
                        "`{id}` should play `{clip}`, and model `{file}` has {}.{near}",
                        match all.is_empty() {
                            true => "no animations".to_string(),
                            false => all.join(", "),
                        }
                    ));
                }
            }
            Err(e) => wrong.push(format!("model `{file}` can't be drawn: {e}")),
        }
    }
    wrong
}

fn check_file(component: &str, file: &str, dir: &Path) -> Result<(), String> {
    /// Files that were fine, and when they were saved then. A level or prefab is checked again
    /// while the game plays, which shouldn't read all of its images.
    static FINE: Mutex<BTreeMap<(String, PathBuf), SystemTime>> = Mutex::new(BTreeMap::new());
    scene::inside_folder(file).map_err(|e| format!("{component} {e}"))?;
    let path = dir.join(file);
    let saved = modified(&path);
    let mut fine = FINE.lock().unwrap_or_else(|e| e.into_inner());
    if saved.is_some() && fine.get(&(component.into(), path.clone())).copied() == saved {
        return Ok(());
    }
    if component == "Tileset" && !path.is_file() {
        return Err(format!(
            "no file `{file}`, the picture of a tileset. Choose it again in Tiled, from the game's folder."
        ));
    }
    if !path.is_file() {
        return Err(format!(
            "no file `{file}` next to it. Check the `{component} {}=` path.",
            match component {
                "Text" => "font",
                "Tilemap" => "image",
                _ => "file",
            },
        ));
    }
    if matches!(component, "Image" | "Tilemap" | "Tileset") {
        std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| noir_render::decode_png(&b).map(|_| ()).map_err(|e| e.0))
            .map_err(|e| format!("image `{file}`: {e}."))?;
    }
    if component == "Text" {
        noir_render::ttf::load(&path).map_err(|e| format!("font `{file}`: {e}."))?;
    }
    fine.extend(saved.map(|at| ((component.into(), path), at)));
    Ok(())
}

/// Says so when the player could never ask for another round, because no key does what the scene's
/// `Again` waits for.
fn no_way_back(world: &World, binds: &[(String, Vec<String>)]) -> Option<String> {
    let (_, again) = world
        .query::<noir_physics::arcade::Again>()
        .into_iter()
        .next()?;
    let waits: Vec<&str> = again.action.split_whitespace().collect();
    let bound = |name: &&str| binds.iter().any(|(a, _)| a == name);
    if waits.iter().any(bound) {
        return None;
    }
    let own: Vec<&str> = binds.iter().map(|(a, _)| a.as_str()).collect();
    let own = own.iter().find(|a| !a.starts_with("ui_"));
    let or = own.map_or(String::new(), |a| {
        format!(" Or name an action it has, as in `Again action={a}`.")
    });
    let name = waits.first().unwrap_or(&"fire");
    Some(format!(
        "`Again` waits for `{}`, and the scene has no `bind` for it, so no key starts another round. Add `bind {name} Space Enter`.{or}",
        waits.join(" ")
    ))
}

/// Says so when a menu has pages, and nothing can say which of them is open.
fn no_open_page(world: &World) -> Option<String> {
    use noir_core::ui::{Page, Pages};
    let first = world
        .query::<Page>()
        .first()
        .map(|(_, page)| page.on.clone())?;
    let name = first.split_whitespace().next().unwrap_or("title");
    world.query::<Pages>().is_empty().then(|| {
        format!("the scene has a `Page` and no `Pages`, so every page shows at once. Add `Pages now={name}` to one thing, such as `[game]`.")
    })
}

/// What a [`Seek`](noir_physics::arcade::Seek) in 3D misses: only a `Walker` can follow it there,
/// and it walks at its own speed.
fn seeks_in_3d(world: &World) -> Vec<String> {
    use noir_physics::{arcade::Seek, walker::Walker};
    let speed = Seek::default().speed;
    let doubt = |e, seek: &Seek| {
        let name = world
            .get::<noir_core::components::Name>(e)
            .map_or("", |i| &i.0);
        world.get::<noir_core::space::Transform>(e)?;
        match world.get::<Walker>(e) {
            None => Some(format!(
                "`{name}` has a `Seek` in 3D and no `Walker`, so it stands still. Add `Body kind=kinematic`, `Collider3d shape=ball` and `Walker speed=2`."
            )),
            Some(_) if seek.speed != speed => Some(format!(
                "`{name}` walks at the speed of its `Walker`, so `speed={}` of its `Seek` does nothing. Write `Walker speed=…`.",
                seek.speed
            )),
            _ => None,
        }
    };
    let all = world.query::<Seek>().into_iter();
    all.filter_map(|(e, s)| doubt(e, s)).collect()
}

/// The targets that look like a slip: the scene has nothing with that id, but it has one that is
/// written almost the same. Others may still come, from rules or another scene.
fn wrong_targets(world: &World) -> Vec<String> {
    use noir_core::{components::Name, scene};
    let seeks = world.query::<noir_physics::arcade::Seek>().into_iter();
    let eyes = world.query::<noir_physics::sight::Sight>().into_iter();
    let ids: Vec<&str> = world.query::<Name>().iter().map(|n| &*n.1.0).collect();
    (seeks.map(|(e, s)| (e, "Seek", &s.target)))
        .chain(eyes.map(|(e, s)| (e, "Sight", &s.target)))
        .filter(|(.., target)| !target.is_empty() && !ids.contains(&target.as_str()))
        .filter_map(|(e, what, target)| {
            let right = scene::nearest(target, ids.iter().copied())?;
            let name = world.get::<Name>(e).map_or("", |n| &n.0);
            Some(format!(
                "`{name}` has a `{what} target={target}`, and the scene has no `[{target}]`. Did you mean `{right}`?"
            ))
        })
        .collect()
}

/// The keys in texts, as in `<key jump>`, of actions that the scene doesn't bind.
fn wrong_keys(world: &World, binds: &[(String, Vec<String>)]) -> Vec<String> {
    use noir_core::{components::Name, input::keys_in, scene, ui::Button};
    let actions = || binds.iter().map(|(a, _)| a.as_str());
    let texts = world.query::<noir_core::components::Text>().into_iter();
    let buttons = world.query::<Button>().into_iter();
    (texts.map(|(e, t)| (e, &t.text)))
        .chain(buttons.map(|(e, b)| (e, &b.text)))
        .flat_map(|(e, text)| keys_in(text).into_iter().map(move |a| (e, a)))
        .filter(|(_, action)| !actions().any(|a| a == *action))
        .map(|(e, action)| {
            let name = world.get::<Name>(e).map_or("", |n| &n.0);
            let near = scene::did_you_mean(action, actions());
            format!("`{name}` shows `<key {action}>`, and the scene has no `bind {action}`.{near}")
        })
        .collect()
}

/// The names in `rules` that nothing answers to: actions that no `bind` has, and sounds that aren't
/// there. The game plays, but those lines never do anything.
fn wrong_names(
    rules: &noir_rules::Source,
    binds: &[(String, Vec<String>)],
    folder: &Path,
) -> Vec<String> {
    let actions: Vec<&str> = binds.iter().map(|(a, _)| a.as_str()).collect();
    let menu = |a: &&&str| {
        let mut menu = noir_core::ui::DEFAULT_BINDS.iter();
        !menu.any(|(name, _)| *name == **a)
    };
    let own: Vec<_> = actions.iter().filter(menu).copied().collect();
    let mut sounds: Vec<String> = noir_audio::BUILT_IN.map(String::from).to_vec();
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let files = files.map(|f| f.path()).filter(|f| {
        let end = f.extension().unwrap_or_default().to_ascii_lowercase();
        end == "wav" || end == "ogg"
    });
    sounds.extend(files.filter_map(|f| Some(f.file_stem()?.to_str()?.to_string())));
    sounds.sort();
    sounds.dedup();
    let sounds: Vec<&str> = sounds.iter().map(String::as_str).collect();
    let list = |names: &[&str]| match names {
        [] => "none of its own".to_string(),
        _ => names.join(", "),
    };
    let mut wrong = Vec::new();
    for (place, call, name) in rules.names_given(&["change_key", "held", "pressed", "play"]) {
        if call == "play" {
            if !name.is_empty() && !sounds.contains(&name.as_str()) {
                let near = scene::did_you_mean(&name, sounds.iter().copied());
                wrong.push(format!(
                    "{place}: there is no sound `{name}`.{near} The sounds are: {}. Another one goes into the game's folder as sounds/{name}.wav.",
                    list(&sounds)
                ));
            }
        } else if !actions.contains(&name.as_str()) {
            let near = scene::did_you_mean(&name, actions.iter().copied());
            wrong.push(format!(
                "{place}: there is no `bind {name}` in the scene.{near} The scene binds: {}.",
                list(&own)
            ));
        }
    }
    wrong
}

/// A profile as JSON, for the `profile` command and the result file: each
/// system's average and longest frame in milliseconds, slowest first.
pub fn profile_json(p: &Profile) -> Value {
    let ms = |d: std::time::Duration| (d.as_secs_f64() * 1e6).round() / 1e3;
    let mut systems = p.systems.clone();
    systems.sort_by_key(|t| std::cmp::Reverse(t.total));
    let each = |t: &noir_core::Timing| {
        json!({
            "name": t.name,
            "avg_ms": ms(t.total.div_f64(p.frames.max(1) as f64)),
            "worst_ms": ms(t.worst),
            "worst_frame": t.worst_frame,
        })
    };
    json!({ "frames": p.frames, "systems": systems.iter().map(each).collect::<Vec<_>>() })
}

impl Content {
    pub fn schedule(&self) -> Schedule {
        match self {
            Content::Sample => sample::schedule(),
            Content::Scene { rules, .. } => {
                let def = crate::game_def();
                let (mut systems, mut late) = (def.systems.clone(), def.late_systems.clone());
                if !rules {
                    return noir_physics::scene_schedule_with(&systems, &late);
                }
                type Part = noir_core::System;
                let [start, tick, last]: [Part; 3] = if noir_core::rules::compiled().is_some() {
                    use noir_core::rules;
                    [rules::start, rules::tick, rules::late]
                } else {
                    [noir_rules::start, noir_rules::tick, noir_rules::late]
                };
                systems.push(("rules", tick));
                late.push(("rules_late", last));
                let first = [("rules_start", start)];
                noir_physics::scene_schedule_starting(&first, &systems, &late)
            }
        }
    }

    /// What to draw for `world`.
    pub fn frame(&self, world: &World) -> Frame {
        // A level can change the view.
        let level = world.resource::<scene::ViewSize>();
        let [w, h] = level.map_or(self.view(), |v| v.0);
        self.frame_at(world, w / h)
    }

    /// The frame for a screen whose width over height is `aspect`: the view
    /// widens or grows taller to fill it, and anchored entities move to its
    /// edges.
    pub fn frame_at(&self, world: &World, aspect: f32) -> Frame {
        match self {
            Content::Sample => {
                let mut f = sample_frame(world);
                f.camera.view_size = noir_render::fit(f.camera.view_size, aspect);
                f
            }
            Content::Scene {
                view, clear, path, ..
            } => scene_frame_fit(
                world,
                *view,
                *clear,
                path.parent().unwrap_or(Path::new(".")),
                aspect,
            ),
        }
    }

    /// The folder with the game's files.
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Content::Sample => None,
            Content::Scene { path, .. } => Some(path.parent().unwrap_or(Path::new("."))),
        }
    }

    /// A mixer with the built-in sounds plus any WAV files in the scene's
    /// `sounds/` folder.
    pub fn mixer(&self) -> Result<noir_audio::Mixer, String> {
        let mut m = noir_audio::Mixer::new();
        if let Some(dir) = self.sounds_dir() {
            m.load_dir(&dir)?;
        }
        Ok(m)
    }

    /// Lines of the rules that never do anything, because no key or sound has the name in them.
    pub fn doubts(&self) -> &[String] {
        match self {
            Content::Sample => &[],
            Content::Scene { doubts, .. } => doubts,
        }
    }

    /// Where the scene keeps things between runs; `None` for the sample.
    pub fn saved_file(&self) -> Option<PathBuf> {
        match self {
            Content::Sample => None,
            Content::Scene { path, .. } => Some(path.with_file_name(SAVED_FILE)),
        }
    }

    /// The scene's `sounds/` folder; `None` for the sample.
    pub fn sounds_dir(&self) -> Option<PathBuf> {
        match self {
            Content::Sample => None,
            Content::Scene { path, .. } => {
                Some(path.parent().unwrap_or(Path::new(".")).join("sounds"))
            }
        }
    }

    /// Actions inputs may name.
    pub fn actions(&self) -> Vec<String> {
        match self {
            Content::Sample => sample::ACTIONS.iter().map(|a| a.to_string()).collect(),
            Content::Scene { binds, .. } => binds.iter().map(|(a, _)| a.clone()).collect(),
        }
    }

    /// True for an input string this game understands: one of its actions,
    /// and for scenes also `ACTION:up` and `pointer:X,Y`.
    pub fn accepts(&self, input: &str) -> bool {
        match self {
            Content::Sample => sample::ACTIONS.contains(&input),
            Content::Scene { binds, .. } => {
                let name = input.strip_suffix(":up").unwrap_or(input);
                binds.iter().any(|(a, _)| a == name)
                    || noir_core::input::parse_pointer(input).is_some()
                    || noir_core::input::parse_stick(input).is_some()
                    || noir_core::input::parse_look(input).is_some()
                    || noir_core::ui::typed(input).is_some()
                    || input
                        .strip_prefix(noir_core::ui::CLICK)
                        .is_some_and(|id| !id.is_empty())
            }
        }
    }

    /// Actions bound to a key or mouse button label such as `Space`.
    fn bound(&self, label: &str) -> Vec<String> {
        match self {
            Content::Sample => Vec::new(),
            Content::Scene { binds, .. } => binds
                .iter()
                .filter(|(_, keys)| keys.iter().any(|k| k == label))
                .map(|(a, _)| a.clone())
                .collect(),
        }
    }

    /// How the desktop window opens.
    pub fn window(&self) -> noir_core::scene::WindowSettings {
        match self {
            Content::Sample => Default::default(),
            Content::Scene { window, .. } => window.clone(),
        }
    }

    /// World units shown across and down the window.
    pub fn view(&self) -> [f32; 2] {
        match self {
            Content::Sample => noir_core::scene::DEFAULT_VIEW,
            Content::Scene { view, .. } => *view,
        }
    }
}

/// A screenshot written during the run.
pub struct Shot {
    pub frame: u64,
    pub path: PathBuf,
    pub pixel_hash: u64,
}

/// Renders the world offscreen and writes `path`. Opens the GPU on first
/// use. Errors carry the exit code to use: 3 for GPU trouble, 2 for files.
pub fn take_shot(
    offscreen: &mut Option<Offscreen>,
    content: &Content,
    world: &World,
    path: &Path,
    debug: bool,
) -> Result<Shot, (u8, String)> {
    let size = [SHOT_SIZE.0 as f32, SHOT_SIZE.1 as f32];
    let mut frame = content.frame_at(world, size[0] / size[1]);
    if debug {
        crate::debug::draw(&mut frame, world, size, &[]);
    }
    shoot(offscreen, &frame, world.frame(), path)
}

/// [`take_shot`] of a frame that is ready to draw.
fn shoot(
    offscreen: &mut Option<Offscreen>,
    picture: &Frame,
    frame: u64,
    path: &Path,
) -> Result<Shot, (u8, String)> {
    let gpu = |e: noir_render::RenderError| (3, format!("cannot take screenshots: {e}"));
    if offscreen.is_none() {
        *offscreen = Some(Offscreen::new(SHOT_SIZE.0, SHOT_SIZE.1).map_err(gpu)?);
    }
    let o = offscreen.as_mut().expect("opened above");
    let px = o.render(picture).map_err(gpu)?;
    write_png(path, SHOT_SIZE.0, SHOT_SIZE.1, &px).map_err(|e| (2, e.0))?;
    Ok(Shot {
        frame,
        path: path.to_path_buf(),
        pixel_hash: pixel_hash(&px),
    })
}

/// What a key or button did.
#[derive(Debug, PartialEq)]
pub enum KeyEffect {
    /// The actions it started or stopped, comma-separated.
    Action(String),
    Quit,
}

/// The sample's fixed key map, used by the window and by `press` commands.
pub fn key_effect(code: KeyCode) -> Option<KeyEffect> {
    let action = |a: &str| Some(KeyEffect::Action(a.into()));
    match code {
        KeyCode::KeyR => action("reverse"),
        KeyCode::KeyS => action("spawn"),
        KeyCode::KeyD => action("despawn"),
        KeyCode::Escape => Some(KeyEffect::Quit),
        _ => None,
    }
}

/// Every key a scene can bind, by the label `bind` uses. Left and right
/// Shift, Ctrl and Alt share one label.
const KEYS: [(&str, KeyCode); 66] = [
    ("A", KeyCode::KeyA),
    ("B", KeyCode::KeyB),
    ("C", KeyCode::KeyC),
    ("D", KeyCode::KeyD),
    ("E", KeyCode::KeyE),
    ("F", KeyCode::KeyF),
    ("G", KeyCode::KeyG),
    ("H", KeyCode::KeyH),
    ("I", KeyCode::KeyI),
    ("J", KeyCode::KeyJ),
    ("K", KeyCode::KeyK),
    ("L", KeyCode::KeyL),
    ("M", KeyCode::KeyM),
    ("N", KeyCode::KeyN),
    ("O", KeyCode::KeyO),
    ("P", KeyCode::KeyP),
    ("Q", KeyCode::KeyQ),
    ("R", KeyCode::KeyR),
    ("S", KeyCode::KeyS),
    ("T", KeyCode::KeyT),
    ("U", KeyCode::KeyU),
    ("V", KeyCode::KeyV),
    ("W", KeyCode::KeyW),
    ("X", KeyCode::KeyX),
    ("Y", KeyCode::KeyY),
    ("Z", KeyCode::KeyZ),
    ("0", KeyCode::Digit0),
    ("1", KeyCode::Digit1),
    ("2", KeyCode::Digit2),
    ("3", KeyCode::Digit3),
    ("4", KeyCode::Digit4),
    ("5", KeyCode::Digit5),
    ("6", KeyCode::Digit6),
    ("7", KeyCode::Digit7),
    ("8", KeyCode::Digit8),
    ("9", KeyCode::Digit9),
    ("Space", KeyCode::Space),
    ("Enter", KeyCode::Enter),
    ("Tab", KeyCode::Tab),
    ("Backspace", KeyCode::Backspace),
    ("Delete", KeyCode::Delete),
    ("Left", KeyCode::ArrowLeft),
    ("Right", KeyCode::ArrowRight),
    ("Up", KeyCode::ArrowUp),
    ("Down", KeyCode::ArrowDown),
    ("Shift", KeyCode::ShiftLeft),
    ("Shift", KeyCode::ShiftRight),
    ("Ctrl", KeyCode::ControlLeft),
    ("Ctrl", KeyCode::ControlRight),
    ("Alt", KeyCode::AltLeft),
    ("Alt", KeyCode::AltRight),
    ("Escape", KeyCode::Escape),
    ("F1", KeyCode::F1),
    ("F2", KeyCode::F2),
    ("F3", KeyCode::F3),
    ("F4", KeyCode::F4),
    ("F5", KeyCode::F5),
    ("F6", KeyCode::F6),
    ("F7", KeyCode::F7),
    ("F8", KeyCode::F8),
    ("F9", KeyCode::F9),
    ("F10", KeyCode::F10),
    ("F11", KeyCode::F11),
    ("F12", KeyCode::F12),
    ("Enter", KeyCode::NumpadEnter),
    ("Delete", KeyCode::NumpadDecimal),
];

/// The `bind` label of a key, if scenes can bind it.
pub fn key_label(code: KeyCode) -> Option<&'static str> {
    KEYS.iter().find(|(_, c)| *c == code).map(|(l, _)| *l)
}

/// Key names accepted by `press`, matched without case.
pub fn parse_key(name: &str) -> Result<KeyCode, String> {
    let label = match name.to_ascii_lowercase().as_str() {
        "esc" | "escape" => Some("Escape".to_string()),
        n => {
            noir_core::input::key_name(n.strip_prefix("key").filter(|k| k.len() == 1).unwrap_or(n))
        }
    };
    label
        .and_then(|l| KEYS.iter().find(|(k, _)| *k == l))
        .map(|(_, c)| *c)
        .ok_or_else(|| {
            format!(
                "unknown key `{name}`. Keys are A-Z, 0-9, Escape, F1-F12 and {}. The sample uses R (reverse), S (spawn), D (despawn) and Escape (quit).",
                noir_core::input::NAMED_KEYS[..11].join(", ")
            )
        })
}

/// What a session produced, for the result file and `--record`.
pub struct Session {
    pub world: World,
    pub checkpoints: Vec<(u64, u64)>,
    /// Live inputs as `(frame, action)`, in the order they applied.
    pub live_inputs: Vec<(u64, String)>,
    pub divergence: Option<Divergence>,
    pub shots: Vec<Shot>,
    /// The scene reloaded during the run, so the recording covers only the
    /// run since then, from frame 0 of the reloaded scene.
    pub reloaded: bool,
    /// Its files changed during the run and the game went on with them, so no
    /// recording can play it again from the start.
    pub edited: bool,
    /// What the game had kept when it reloaded last.
    pub saved: Vec<String>,
    /// How long each system took, if anyone asked.
    pub profile: Option<Profile>,
    /// How an online game ended.
    pub link: Option<Link>,
}

pub struct Game<'a> {
    pub content: Content,
    pub world: World,
    schedule: Schedule,
    runner: Runner<'a>,
    pending: Vec<String>,
    live_inputs: Vec<(u64, String)>,
    pub paused: bool,
    pub quit: bool,
    limit: Option<u64>,
    divergence: Option<Divergence>,
    offscreen: Option<Offscreen>,
    shots: Vec<Shot>,
    /// How much of the world's sound log `new_sounds` has handed out.
    sounds_sent: usize,
    /// Releases for taps (`press`), applied the frame after the press.
    release_next: Vec<String>,
    /// The keys of such taps, by their labels.
    keys_up_next: Vec<String>,
    /// The newest WAV's modified time in `sounds/`, and when it was checked.
    sounds_seen: (Vec<SoundFile>, Option<std::time::Instant>),
    reloaded: bool,
    edited: bool,
    /// The keys and buttons that are down, and what each one started.
    held: noir_core::input::KeysDown,
    /// The keys that are down and went to a field.
    typing: std::collections::HashSet<KeyCode>,
    /// A headless game run by a control client: it moves only with `step`.
    pub headless: bool,
    /// The fingers on a touch screen.
    touches: Touches,
    /// The other computer, in an online game.
    online: Option<Online>,
    /// Where to keep things with a `Saved`, if anywhere.
    pub saved_file: Option<PathBuf>,
    /// The changes that are in that file already, and when it was written.
    saved: (u64, std::time::Instant),
    /// What was kept before the first frame.
    saved_first: Vec<String>,
    /// The debug view, while it is open.
    pub debug: Option<Meter>,
}

impl<'a> Game<'a> {
    pub fn new(
        content: Content,
        world: World,
        limit: Option<u64>,
        inputs: &'a [(u64, String)],
        checkpoint_every: u64,
        expected: &'a [(u64, u64)],
        paused: bool,
    ) -> Self {
        Game {
            schedule: content.schedule(),
            content,
            world,
            runner: Runner::new(inputs, checkpoint_every, expected),
            pending: Vec::new(),
            live_inputs: Vec::new(),
            paused,
            quit: false,
            limit,
            divergence: None,
            offscreen: None,
            shots: Vec::new(),
            sounds_sent: 0,
            release_next: Vec::new(),
            keys_up_next: Vec::new(),
            sounds_seen: (Vec::new(), None),
            reloaded: false,
            edited: false,
            held: Default::default(),
            typing: Default::default(),
            headless: false,
            touches: Touches::default(),
            online: None,
            saved_file: None,
            saved: (0, std::time::Instant::now()),
            saved_first: Vec::new(),
            debug: None,
        }
    }

    /// Writes [`SAVED_FILE`] when something changed, once a second at most. A slow disk takes longer
    /// than a frame, so that happens beside the game.
    fn keep_saved(&mut self) {
        let Some(file) = &self.saved_file else { return };
        let Some(store) = self.world.resource::<Store>() else {
            return;
        };
        if store.changes == self.saved.0 || self.saved.1.elapsed().as_secs() < 1 {
            return;
        }
        let Ok(mut saving) = SAVING.lock() else {
            return;
        };
        if saving.as_ref().is_some_and(|s| !s.is_finished()) {
            return;
        }
        self.saved = (store.changes, std::time::Instant::now());
        let (file, text) = (file.clone(), store.text());
        *saving = Some(std::thread::spawn(move || {
            write_whole(&file, &text).inspect_err(|e| {
                eprintln!("{{\"event\":\"save_failed\",\"reason\":{}}}", json!(e));
            })
        }));
    }

    /// Plays with another computer from here on.
    pub fn play_online(&mut self, with: Online) {
        self.online = Some(with);
    }

    /// How things stand with the other computer; `None` when playing alone.
    pub fn link(&self) -> Option<Link> {
        self.online.as_ref().map(Online::link)
    }

    /// Times every system from now on.
    pub fn measure(&mut self) {
        self.schedule.measure();
    }

    /// The frame for a window `size` pixels big, with the touch controls
    /// over it once someone has touched the screen.
    pub fn frame_for(&self, size: [f32; 2]) -> Frame {
        let mut f = self.content.frame_at(&self.world, size[0] / size[1]);
        if self.touches.seen {
            noir_render::draw_touch_controls(&mut f, &self.controls(size), &self.touches, size);
        }
        if let Some(e) = noir_rules::error(&self.world) {
            noir_render::draw_notice(&mut f, e);
        }
        match self.link() {
            Some(Link::Waiting(500..)) => {
                noir_render::draw_notice(&mut f, "WAITING FOR THE OTHER PLAYER");
            }
            Some(Link::Left) => noir_render::draw_notice(&mut f, "THE OTHER PLAYER LEFT"),
            Some(Link::Drifted(_)) => {
                noir_render::draw_notice(&mut f, "THE TWO GAMES NO LONGER MATCH");
            }
            _ => {}
        }
        f
    }

    /// Draws the debug view over a frame from [`Game::frame_for`]. Times are
    /// left out of screenshots, which have to be the same in every run.
    pub fn draw_debug(&self, frame: &mut Frame, size: [f32; 2], times: bool) {
        let lines = self.debug.as_ref().filter(|_| times);
        crate::debug::draw(frame, &self.world, size, lines.map_or(&[], |m| &m.lines));
    }

    /// A frame was shown that took `drawing` to put together.
    pub fn shown(&mut self, drawing: std::time::Duration) {
        if let Some(m) = &mut self.debug {
            m.frame(std::time::Instant::now(), drawing, &mut self.schedule);
        }
    }

    fn controls(&self, size: [f32; 2]) -> Vec<touch::Control> {
        match &self.content {
            Content::Sample => Vec::new(),
            Content::Scene { binds, .. } => match &self.online {
                Some(o) => {
                    let own = crate::online::own_binds(binds, o.player);
                    touch::controls(&self.world, &own, size)
                }
                None => touch::controls(&self.world, binds, size),
            },
        }
    }

    /// Finger `id` came down, slid or lifted at pixel `at` of a window
    /// `size` pixels big. Returns the actions it started or stopped.
    pub fn touch(&mut self, id: u64, phase: Phase, at: [f32; 2], size: [f32; 2]) -> Vec<String> {
        if let Content::Sample = self.content {
            return Vec::new();
        }
        let controls = self.controls(size);
        let mut did = Vec::new();
        for act in self.touches.touch(&controls, id, phase, at) {
            match act {
                // A key holds it too, so nothing starts or stops.
                Act::Action(a) if self.held.holds(a.trim_end_matches(":up")) => {}
                Act::Action(a) => {
                    did.push(a.clone());
                    self.pending.push(a);
                }
                Act::Pointer(at) => {
                    let view = self.content.view();
                    self.point(noir_render::pointer_action(&self.world, view, size, at));
                }
                Act::Click(down) => {
                    if let Some(KeyEffect::Action(a)) = self.button("MouseLeft", down) {
                        did.push(if down { a } else { format!("{a}:up") });
                    }
                }
            }
        }
        did
    }

    /// Sounds requested since the last call, to hand to a mixer.
    pub fn new_sounds(&mut self) -> Vec<noir_core::audio::PlaySound> {
        let log = noir_core::audio::log(&self.world);
        // A reload starts a new world and a new log.
        if log.len() < self.sounds_sent {
            self.sounds_sent = 0;
        }
        let fresh = log[self.sounds_sent..].to_vec();
        self.sounds_sent = log.len();
        fresh
    }

    /// True once the game has quit, diverged or reached its frame limit.
    /// Game code quits by inserting [`noir_core::input::Quit`].
    pub fn done(&self) -> bool {
        self.quit
            || self.world.resource::<noir_core::input::Quit>().is_some()
            || self.divergence.is_some()
            || self.limit.is_some_and(|n| self.world.frame() >= n)
    }

    /// Runs one frame with the queued live inputs. Returns false if it
    /// didn't: the game is over, or the other computer isn't ready.
    pub fn step(&mut self) -> bool {
        // Rules with a mistake wait for an edit that fixes it.
        if self.done() || noir_rules::error(&self.world).is_some() {
            return false;
        }
        let frame = self.world.frame();
        let live = match &mut self.online {
            None => std::mem::take(&mut self.pending),
            Some(o) => match o.exchange(frame, &mut self.pending, &self.content.actions()) {
                Some(both) => both,
                None => return false,
            },
        };
        self.live_inputs
            .extend(live.iter().map(|a| (frame, a.clone())));
        if let Err(d) = self.runner.step(&mut self.world, &self.schedule, live) {
            self.divergence = Some(d);
        }
        if let Some(e) = noir_rules::error(&self.world) {
            eprintln!(
                "{{\"event\":\"rules_error\",\"frame\":{frame},\"reason\":{}}}",
                json!(e)
            );
        }
        if self
            .world
            .remove_resource::<noir_core::input::ResetKeys>()
            .is_some()
        {
            self.usual_keys();
        }
        self.pending.append(&mut self.release_next);
        for label in std::mem::take(&mut self.keys_up_next) {
            self.button(&label, false);
        }
        if let Some(o) = &mut self.online {
            o.stepped(&self.world);
        }
        self.keep_saved();
        true
    }

    /// Reloads a scene when it or a file it includes changed on disk,
    /// keeping the frame count at zero again. Returns what happened, for
    /// the log; `None` when nothing changed.
    pub fn reload_if_changed(&mut self) -> Option<Result<String, String>> {
        // The other computer wouldn't get the edit.
        if self.online.is_some() {
            return None;
        }
        let Content::Scene { path, files, .. } = &mut self.content else {
            return None;
        };
        // Levels and prefabs join the list as the game first uses them.
        if let Some(used) = self.world.resource::<SceneFiles>() {
            let dir = path.parent().unwrap_or(Path::new("."));
            for f in used.files() {
                let f = dir.join(f);
                if !files.iter().any(|(w, _)| *w == f) {
                    let m = modified(&f);
                    files.push((f, m));
                }
            }
        }
        let mut changed = false;
        for (file, seen) in files.iter_mut() {
            let now = modified(file);
            changed |= now != *seen;
            *seen = now;
        }
        if !changed {
            return None;
        }
        let path = path.clone();
        let mut tried = Vec::new();
        let read = read_scene_tried(&path, self.world.seed(), &mut tried, None);
        if read.is_err() {
            // Watch a file the broken scene names, so fixing it reloads (CORE-6).
            for f in tried {
                if !files.iter().any(|(w, _)| *w == f) {
                    let m = modified(&f);
                    files.push((f, m));
                }
            }
        }
        Some(read.map(|(content, mut world)| {
            let schedule = content.schedule();
            self.content = content;
            if noir_rules::installed(&world) && noir_rules::installed(&self.world) {
                // The game goes on from here, with the edit in it.
                match self.carry_on(world) {
                    Ok(()) => return path.display().to_string(),
                    Err(fresh) => world = *fresh,
                }
            }
            if noir_rules::installed(&world) != noir_rules::installed(&self.world) {
                self.schedule = schedule;
            }
            // It starts over with what the game has kept until now.
            if let Some(store) = self.world.resource::<Store>() {
                self.saved_first = store.lines();
                let kept = Store::read(self.saved_first.iter().map(String::as_str));
                world.insert_resource(kept.expect("it wrote them itself"));
                self.saved.0 = 0;
            }
            self.world = world;
            self.sounds_sent = 0;
            // The new world starts at frame 0, so a recording starts over
            // with it; mixing in earlier inputs made it diverge (TEST-7).
            self.runner.restart();
            self.live_inputs.clear();
            self.pending.clear();
            self.release_next.clear();
            for label in self.keys_up_next.drain(..) {
                self.held.forget(&label);
            }
            // Keys still held act again in the new world (CORE-10).
            let mut held = self.held.actions();
            let touched = self.touches.held().filter(|a| !self.held.holds(a));
            held.extend(touched.map(String::from));
            self.pending.extend(held);
            self.divergence = None;
            self.reloaded = true;
            self.edited = false;
            path.display().to_string()
        }))
    }

    /// Moves the running game to `fresh`, its changed files just loaded.
    /// Gives a new game back if the running one can't go on with them.
    fn carry_on(&mut self, fresh: World) -> Result<(), Box<World>> {
        let Content::Scene { path, .. } = &self.content else {
            return Err(Box::new(fresh));
        };
        let path = path.clone();
        let dir = path.parent().unwrap_or(Path::new("."));
        let done = noir_rules::carry_on(&mut self.world, fresh).and_then(|()| {
            noir_core::tilemap::read_files(&mut self.world, dir).map_err(|e| e.to_string())
        });
        match done {
            Ok(()) => {
                self.edited = true;
                Ok(())
            }
            Err(e) => {
                eprintln!("{{\"event\":\"restarted\",\"reason\":{}}}", json!(e));
                let (_, world) = read_scene(&path, self.world.seed()).expect("it just loaded");
                Err(Box::new(world))
            }
        }
    }

    /// A key went down or up. Returns what it did, if anything.
    pub fn key(&mut self, code: KeyCode, down: bool) -> Option<KeyEffect> {
        if let Content::Sample = self.content {
            // The sample only reacts to presses, through its fixed map.
            let effect = key_effect(code).filter(|_| down)?;
            match &effect {
                KeyEffect::Action(a) => self.pending.push(a.clone()),
                KeyEffect::Quit => self.quit = true,
            }
            return Some(effect);
        }
        self.button(key_label(code)?, down)
    }

    /// A key with `text` on it went down or up while a [`Field`](noir_core::ui::Field) may have the
    /// focus. Returns whether the field took it, and then it does nothing else.
    pub fn type_key(&mut self, code: Option<KeyCode>, text: Option<&str>, down: bool) -> bool {
        if !down {
            return code.is_some_and(|c| self.typing.remove(&c));
        }
        let back = code == Some(KeyCode::Backspace);
        let text = if back { Some("\u{8}") } else { text };
        let action = text.and_then(noir_core::ui::type_action);
        let asks = self.world.resource::<noir_core::input::Rebind>().is_some();
        let (Some(action), true) = (action, noir_core::ui::is_typing(&self.world) && !asks) else {
            return false;
        };
        self.typing.extend(code);
        self.pending.push(action);
        true
    }

    /// Text came from an input method, which has no keys for it.
    pub fn type_text(&mut self, text: &str) {
        self.type_key(None, Some(text), true);
    }

    /// Binds `action` to exactly `keys` and saves every binding to
    /// [`BINDINGS_FILE`] beside the scene, where the next load finds it.
    pub fn rebind(&mut self, action: &str, keys: &[&str]) -> Result<(), String> {
        let Content::Scene { binds, path, .. } = &mut self.content else {
            return Err("the sample has fixed keys; scenes can rebind.".into());
        };
        noir_core::input::rebind(binds, action, keys)?;
        self.world
            .insert_resource(noir_core::input::Keys(binds.clone()));
        let file = path.parent().unwrap_or(Path::new(".")).join(BINDINGS_FILE);
        write_whole(&file, &noir_core::input::bindings_text(binds))
    }

    /// Gives every action the keys of the scene, and forgets what the player picked. A recording or
    /// a test leaves the player's file alone.
    fn usual_keys(&mut self) {
        let Some(usual) = self.world.resource::<noir_core::input::UsualKeys>() else {
            return;
        };
        let usual = usual.0.clone();
        let Content::Scene { binds, path, .. } = &mut self.content else {
            return;
        };
        binds.clone_from(&usual);
        if self.saved_file.is_some() {
            let _ = std::fs::remove_file(path.with_file_name(BINDINGS_FILE));
        }
        self.world.insert_resource(noir_core::input::Keys(usual));
    }

    /// Reloads the WAV files in `sounds/` into `mixer` when one was added
    /// or changed, checking at most four times a second. Returns how many
    /// loaded, or why they didn't; `None` when nothing changed.
    pub fn reload_sounds(
        &mut self,
        mixer: &mut noir_audio::Mixer,
    ) -> Option<Result<usize, String>> {
        let dir = self.content.sounds_dir()?;
        let now = std::time::Instant::now();
        if self
            .sounds_seen
            .1
            .is_some_and(|t| now - t < std::time::Duration::from_millis(250))
        {
            return None;
        }
        // Each file's name, time and size: a copied-in file can keep an old
        // time, and a folder made after the start counts as empty (PLAYBACK-11).
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| {
                let m = f.metadata().ok()?;
                Some((f.path(), m.modified().ok(), m.len()))
            })
            .collect();
        files.sort();
        let first = self.sounds_seen.1.is_none();
        let changed = files != self.sounds_seen.0;
        self.sounds_seen = (files, Some(now));
        // The first look only notes the times: the mixer was just built from these files.
        (changed && !first).then(|| mixer.load_dir(&dir))
    }

    /// A key or mouse button, by its `bind` label, went down or up in a
    /// scene. Each action bound to it starts (`jump`) or stops (`jump:up`).
    /// Escape quits unless the scene binds it.
    pub fn button(&mut self, label: &str, down: bool) -> Option<KeyEffect> {
        // A press-a-key prompt comes first, so Escape there cancels it
        // instead of closing the game (PLAYBACK-4).
        if down && let Some(noir_core::input::Rebind(action)) = self.world.remove_resource() {
            // Escape opens the menu in most games. If the new key took it away, nobody could get
            // back there.
            if label == "Escape" && !self.content.bound(label).contains(&action) {
                return Some(KeyEffect::Action(format!("rebind:{action}:cancel")));
            }
            // The key becomes this action's alone, as a player choosing it
            // expects, but menus keep their keys and no action is left
            // with none (PLAYBACK-6).
            let mut keys = vec![label.to_string()];
            if let Content::Scene { binds, .. } = &mut self.content {
                // Who picks a key goes on having the buttons of the gamepad, and the other way round.
                let pad = |key: &str| key.starts_with("Pad");
                let old = binds.iter().filter(|(a, _)| *a == action);
                keys.extend(
                    old.flat_map(|(_, k)| k.iter().cloned())
                        .filter(|k| pad(k) != pad(label)),
                );
                for (_, keys) in binds
                    .iter_mut()
                    .filter(|(a, _)| *a != action && !a.starts_with("ui_"))
                    .filter(|(_, k)| k.len() > 1)
                {
                    keys.retain(|k| k != label);
                }
            }
            return match self.rebind(&action, &keys.iter().map(|k| &**k).collect::<Vec<_>>()) {
                Ok(()) => Some(KeyEffect::Action(format!("rebind:{action}"))),
                Err(e) => {
                    eprintln!("rebind: {e}");
                    None
                }
            };
        }
        if label == "Escape" && self.content.bound(label).is_empty() {
            self.quit |= down;
            return down.then_some(KeyEffect::Quit);
        }
        // Players of a finished game don't get the debug view by accident.
        if label == "F3" && self.content.bound(label).is_empty() && !crate::game_def().for_players {
            if down {
                self.debug = match self.debug {
                    Some(_) => None,
                    None => Some(Meter::default()),
                };
            }
            return None;
        }
        // A release ends what its press started, even if the key was
        // rebound in between (PLAYBACK-18).
        let bound = self.content.bound(label);
        let touched = |a: &str| self.touches.holds(a);
        let actions = if down {
            self.pending.extend(self.held.press(label, &bound, touched));
            bound
        } else {
            let started = self.held.started(label).unwrap_or(bound);
            let ends = self.held.release(label, &started, touched);
            self.pending.extend(ends);
            started
        };
        (!actions.is_empty()).then(|| KeyEffect::Action(actions.join(",")))
    }

    /// Lets go of every key and mouse button. A window in the back may not hear when they come up.
    pub fn let_go(&mut self) {
        let mut down: Vec<String> = self.held.labels().cloned().collect();
        down.retain(|label| !label.starts_with("Pad"));
        for label in down {
            self.button(&label, false);
        }
    }

    /// The mouse moved to world position `x`, `y`, on a screen with the shape of the view.
    pub fn pointer(&mut self, x: f32, y: f32) {
        let view = self.content.view();
        let at = noir_render::world_to_screen(&self.world, view, view, [x, y]);
        let screen = noir_render::on_screen(&self.world, view, view, at);
        self.point(format!("pointer:{x:.2},{y:.2}{screen}"));
    }

    /// The mouse moved, as `pointer:` says. Only the last move in a frame is kept.
    pub fn point(&mut self, pointer: String) {
        if let Content::Scene { .. } = self.content {
            self.pending.retain(|a| !a.starts_with("pointer:"));
            self.pending.push(pointer);
        }
    }

    /// The mouse moved by `x`, `y` dots while the game holds it. The moves of a frame add up.
    pub fn look(&mut self, x: f32, y: f32) {
        if !noir_core::input::holds_mouse(&self.world) || !(x + y).is_finite() {
            return;
        }
        let mut sum = [x, y];
        self.pending.retain(|a| {
            let before = noir_core::input::parse_look(a);
            if let Some([x, y]) = before {
                sum = [sum[0] + x, sum[1] + y];
            }
            before.is_none()
        });
        self.pending
            .push(format!("look:{:.2},{:.2}", sum[0], sum[1]));
    }

    /// Whether an action has this key, by its `bind` label.
    pub fn binds_key(&self, label: &str) -> bool {
        !self.content.bound(label).is_empty()
    }

    /// Whether a person may be playing: a recording or a test has a last frame.
    pub fn is_live(&self) -> bool {
        self.limit.is_none()
    }

    /// A gamepad stick moved: each axis -1 to 1, y down. Rounded to 0.01,
    /// so a resting stick's noise doesn't fill the replay.
    pub fn stick(&mut self, left: bool, x: f32, y: f32) {
        if let Content::Scene { .. } = self.content {
            let side = if left { "left" } else { "right" };
            let prefix = format!("stick:{side}:");
            self.pending.retain(|a| !a.starts_with(&prefix));
            let r = |v: f32| (v.clamp(-1.0, 1.0) * 100.0).round() / 100.0;
            self.pending
                .push(format!("{prefix}{:.2},{:.2}", r(x), r(y)));
        }
    }

    pub fn into_session(self) -> Session {
        Session {
            link: self.link(),
            world: self.world,
            checkpoints: self.runner.taken,
            live_inputs: self.live_inputs,
            divergence: self.divergence,
            shots: self.shots,
            reloaded: self.reloaded,
            edited: self.edited,
            saved: self.saved_first,
            profile: self.schedule.profile(),
        }
    }

    /// Handles one control-channel request (a JSON object with `cmd`) and
    /// returns the JSON reply. Never panics on bad input.
    pub fn handle(&mut self, line: &str) -> Value {
        match self.command(line) {
            Ok(mut reply) => {
                reply["ok"] = json!(true);
                reply
            }
            Err(e) => json!({ "ok": false, "error": e, "frame": self.world.frame() }),
        }
    }

    fn command(&mut self, line: &str) -> Result<Value, String> {
        let req: Value = serde_json::from_str(line).map_err(|e| {
            format!(
                "request is not JSON ({e}). Send one object per line, e.g. {{\"cmd\":\"state\"}}."
            )
        })?;
        let cmd = req["cmd"]
            .as_str()
            .ok_or("request needs a string `cmd`, e.g. {\"cmd\":\"state\"}.")?;
        let frame = self.world.frame();
        match cmd {
            // press: down now, up next frame. hold and release: one half each.
            "press" | "hold" | "release" => {
                let (down, tap) = (cmd != "release", cmd == "press");
                let effect = if let Some(k) = req["key"].as_str() {
                    // Mouse buttons have labels but no key code.
                    // Mouse buttons and gamepad buttons have labels but no key code.
                    let mouse = noir_core::input::key_name(k)
                        .filter(|l| l.starts_with("Mouse") || l.starts_with("Pad"));
                    let (effect, label) = match mouse {
                        Some(label) => (self.button(&label, down), Some(label)),
                        None => {
                            let code = parse_key(k)?;
                            (self.key(code, down), key_label(code).map(String::from))
                        }
                    };
                    let effect =
                        effect.ok_or_else(|| format!("key `{k}` does nothing in this game."))?;
                    if tap && let (KeyEffect::Action(_), Some(label)) = (&effect, label) {
                        self.keys_up_next.push(label);
                    }
                    effect
                } else if let Some(a) = req["action"].as_str() {
                    let effect = self.queue(a, down)?;
                    if tap && let Content::Scene { .. } = self.content {
                        self.release_next.push(format!("{a}:up"));
                    }
                    effect
                } else if let (Some(id), true) = (req["button"].as_str(), tap) {
                    noir_core::ui::button_named(&self.world, id)?;
                    let action = format!("{}{id}", noir_core::ui::CLICK);
                    self.pending.push(action.clone());
                    KeyEffect::Action(action)
                } else {
                    return Err(format!(
                        "`{cmd}` needs `key` (such as Space or R) or `action`, and `press` can have the id of a menu's `button`."
                    ));
                };
                Ok(match effect {
                    KeyEffect::Action(a) => json!({ "action": a, "frame": frame }),
                    KeyEffect::Quit => json!({ "quit": true, "frame": frame }),
                })
            }
            "pointer" => {
                let (Some(x), Some(y)) = (req["x"].as_f64(), req["y"].as_f64()) else {
                    return Err("`pointer` needs numbers `x` and `y`, in world units.".into());
                };
                if let Content::Sample = self.content {
                    return Err("the sample doesn't use the mouse; scenes do.".into());
                }
                self.pointer(x as f32, y as f32);
                Ok(json!({ "pointer": [x, y], "frame": frame }))
            }
            "look" => {
                let (Some(x), Some(y)) = (req["x"].as_f64(), req["y"].as_f64()) else {
                    return Err("`look` needs numbers `x` and `y`: how many dots the mouse moves right and down.".into());
                };
                if !noir_core::input::holds_mouse(&self.world) {
                    return Err("the game doesn't hold the mouse now, which takes a thing with `Mouse hold=true`. Use `pointer` to move the arrow.".into());
                }
                self.look(x as f32, y as f32);
                Ok(json!({ "look": [x, y], "frame": frame }))
            }
            "stick" => {
                let (Some(x), Some(y)) = (req["x"].as_f64(), req["y"].as_f64()) else {
                    return Err(
                        "`stick` needs `x` and `y` from -1 to 1, and `stick`: left or right."
                            .into(),
                    );
                };
                let left = match req["stick"].as_str().unwrap_or("left") {
                    "left" => true,
                    "right" => false,
                    s => return Err(format!("`stick` is left or right, not `{s}`.")),
                };
                if let Content::Sample = self.content {
                    return Err("the sample doesn't use a gamepad; scenes do.".into());
                }
                self.stick(left, x as f32, y as f32);
                Ok(
                    json!({ "stick": if left { "left" } else { "right" }, "x": x, "y": y, "frame": frame }),
                )
            }
            "type" => {
                let text = req["text"].as_str().unwrap_or_default();
                let action = noir_core::ui::type_action(text)
                    .ok_or("`type` needs `text`, such as KHOA. \\b in it is Backspace.")?;
                if !noir_core::ui::is_typing(&self.world) {
                    return Err("no `Field` has the focus, so nothing can be typed now.".into());
                }
                self.pending.push(action);
                Ok(json!({ "typed": text, "frame": frame }))
            }
            // A finger on a screen the size of a screenshot, so a client can aim by looking at one.
            "touch" => {
                let (Some(x), Some(y)) = (req["x"].as_f64(), req["y"].as_f64()) else {
                    return Err(format!(
                        "`touch` needs numbers `x` and `y`, in pixels of a {}x{} screenshot.",
                        SHOT_SIZE.0, SHOT_SIZE.1
                    ));
                };
                let phase = match req["phase"].as_str() {
                    Some("start") => Phase::Start,
                    Some("move") => Phase::Move,
                    Some("end") => Phase::End,
                    _ => return Err("`touch` needs `phase`: start, move or end.".into()),
                };
                if let Content::Sample = self.content {
                    return Err("the sample has no touch controls; scenes do.".into());
                }
                let size = [SHOT_SIZE.0 as f32, SHOT_SIZE.1 as f32];
                let id = req["finger"].as_u64().unwrap_or(0);
                let did = self.touch(id, phase, [x as f32, y as f32], size);
                Ok(json!({ "actions": did, "frame": frame }))
            }
            // The first call starts the clocks; later ones read them.
            "profile" => {
                let p = self.schedule.profile();
                if p.is_none() || req["restart"].as_bool() == Some(true) {
                    self.schedule.measure();
                }
                Ok(profile_json(&p.unwrap_or_default()))
            }
            "spawn" | "despawn" => {
                self.queue(cmd, true)?;
                Ok(json!({ "action": cmd, "frame": frame }))
            }
            "step" => {
                if !self.paused {
                    return Err(
                        "the game is running; send {\"cmd\":\"pause\"} before `step`.".into(),
                    );
                }
                let n = match &req["frames"] {
                    Value::Null => 1,
                    v => v
                        .as_u64()
                        .ok_or("`frames` must be a non-negative integer.")?,
                };
                // `ball` for its position and velocity, or `ball.Text` for a component's fields.
                // A mistake is found before the game moves on.
                let watch: Vec<&str> = match &req["watch"] {
                    Value::Null => Vec::new(),
                    v => v
                        .as_array()
                        .and_then(|ids| ids.iter().map(Value::as_str).collect())
                        .ok_or(
                            "`watch` must be a list of ids, such as [\"ball\", \"score.Text\"].",
                        )?,
                };
                let reg = registry_of(&self.world);
                for (_, component) in watch.iter().filter_map(|w| w.split_once('.')) {
                    if !reg.names().contains(&component) {
                        return Err(format!(
                            "`watch` names `{component}`, but there is no such component. There are: {}.",
                            reg.names().join(", ")
                        ));
                    }
                }
                for _ in 0..n {
                    if self.done() {
                        break;
                    }
                    self.step();
                }
                let mut v = self.status()?;
                if !req["watch"].is_null() {
                    let mut seen = serde_json::Map::new();
                    for id in watch {
                        if let Some((thing, component)) = id.split_once('.') {
                            let fields = noir_core::scene::find(&self.world, thing)
                                .and_then(|e| fields_json(&reg, &self.world, e, component));
                            seen.insert(id.into(), fields.map_or(Value::Null, Value::Object));
                            continue;
                        }
                        let e = noir_core::scene::find(&self.world, id);
                        let p = e.and_then(|e| self.world.get::<Position>(e));
                        let vel = e.and_then(|e| self.world.get::<Velocity>(e));
                        seen.insert(
                            id.into(),
                            match p {
                                Some(p) => json!({
                                    "x": p.x, "y": p.y,
                                    "vx": vel.map_or(0.0, |v| v.x), "vy": vel.map_or(0.0, |v| v.y),
                                }),
                                None => Value::Null,
                            },
                        );
                    }
                    v["watch"] = Value::Object(seen);
                }
                Ok(v)
            }
            "rebind" => {
                let (Some(action), Some(keys)) = (req["action"].as_str(), req["keys"].as_array())
                else {
                    return Err("`rebind` needs `action` and `keys`, e.g. {\"cmd\":\"rebind\",\"action\":\"jump\",\"keys\":[\"W\"]}.".into());
                };
                let keys: Vec<&str> = keys.iter().filter_map(Value::as_str).collect();
                self.rebind(action, &keys)?;
                Ok(json!({ "rebind": action, "keys": keys, "frame": frame }))
            }
            "resume" if self.headless => Err(
                "a headless game has no clock to run on; it moves only with {\"cmd\":\"step\"}."
                    .into(),
            ),
            "pause" | "resume" => {
                self.paused = cmd == "pause";
                Ok(json!({ "paused": self.paused, "frame": frame }))
            }
            "state" => {
                let mut v = self.status()?;
                v["dump"] = json!(self.world.dump());
                Ok(v)
            }
            "query" => {
                let reg = registry_of(&self.world);
                let names = reg.names();
                let name = req["component"]
                    .as_str()
                    .filter(|n| names.contains(n))
                    .ok_or_else(|| {
                        format!("`query` needs `component`, one of: {}.", names.join(", "))
                    })?;
                let entities: Vec<Value> = self
                    .world
                    .entities()
                    .into_iter()
                    .filter_map(|e| {
                        let mut o = serde_json::Map::new();
                        o.insert("entity".into(), json!(e.to_string()));
                        if let Some(noir_core::components::Name(id)) = self.world.get(e) {
                            o.insert("id".into(), json!(id));
                        }
                        o.extend(fields_json(&reg, &self.world, e, name)?);
                        Some(Value::Object(o))
                    })
                    .collect();
                Ok(json!({ "frame": frame, "entities": entities }))
            }
            "screenshot" => {
                let name = req["path"]
                    .as_str()
                    .filter(|p| p.to_ascii_lowercase().ends_with(".png"))
                    .ok_or("`screenshot` needs a `path` ending in `.png`.")?;
                scene::inside_folder(name).map_err(|e| {
                    format!("screenshot {e} Give a name such as `shot.png`; it is saved in the screenshots folder.")
                })?;
                let path = shots_dir().join(name);
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)
                        .map_err(|e| format!("cannot make `{}`: {e}", dir.display()))?;
                }
                let debug = match &req["debug"] {
                    Value::Null => self.debug.is_some(),
                    v => v.as_bool().ok_or("`debug` must be true or false.")?,
                };
                let size = [SHOT_SIZE.0 as f32, SHOT_SIZE.1 as f32];
                let mut picture = self.frame_for(size);
                if debug {
                    self.draw_debug(&mut picture, size, false);
                }
                let shot =
                    shoot(&mut self.offscreen, &picture, frame, &path).map_err(|(_, e)| e)?;
                let reply = json!({
                    "frame": shot.frame,
                    "path": path.display().to_string(),
                    "width": SHOT_SIZE.0,
                    "height": SHOT_SIZE.1,
                    "pixel_hash": format!("{:016x}", shot.pixel_hash),
                });
                self.shots.push(shot);
                Ok(reply)
            }
            "result" => {
                let mut v = self.status()?;
                v["checkpoints"] = self
                    .runner
                    .taken
                    .iter()
                    .map(|(f, h)| json!({ "frame": f, "hash": format!("{h:016x}") }))
                    .collect();
                v["live_inputs"] = self
                    .live_inputs
                    .iter()
                    .map(|(f, a)| json!({ "frame": f, "action": a }))
                    .collect();
                Ok(v)
            }
            "quit" => {
                self.quit = true;
                Ok(json!({ "quit": true, "frame": frame }))
            }
            other => Err(format!(
                "unknown cmd `{other}`. Known: {}.",
                CONTROL_COMMANDS.join(", ")
            )),
        }
    }

    fn queue(&mut self, action: &str, down: bool) -> Result<KeyEffect, String> {
        if !self.content.accepts(action) || action.contains(':') {
            return Err(format!(
                "unknown action `{action}`. This game understands: {}.",
                list(&self.content.actions())
            ));
        }
        if !down && let Content::Sample = self.content {
            return Err("the sample's actions are taps; use `press`.".into());
        }
        self.pending.push(if down {
            action.to_string()
        } else {
            format!("{action}:up")
        });
        Ok(KeyEffect::Action(action.to_string()))
    }

    fn status(&self) -> Result<Value, String> {
        let mut v = json!({
            "frame": self.world.frame(),
            "hash": format!("{:016x}", self.world.state_hash()),
            "paused": self.paused,
            "entities": self.world.len(),
        });
        if let Some(d) = &self.divergence {
            v["diverged_at"] = json!(d.frame);
        }
        if let Some(e) = noir_rules::error(&self.world) {
            v["rules_error"] = json!(e);
        }
        Ok(v)
    }
}

pub fn list(actions: &[String]) -> String {
    if actions.is_empty() {
        "nothing yet".into()
    } else {
        actions.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Game<'static> {
        Game::new(Content::Sample, sample::world(42), None, &[], 60, &[], true)
    }

    #[test]
    fn a_run_that_ends_with_a_mistake_keeps_its_save() {
        let dir = std::env::temp_dir().join(format!("noir-kept-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("main.scene"),
            "noir-scene 1\n[best]\nPosition\nText text=\"\"\nCounter\nSaved\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("main.na"),
            "component Rock\n\non tick\n  add(best, 1)\n  if frame() == 9\n    spawn\n      Position x=1 y=1\n      Rock\n    for rock in all Rock\n      destroy(rock)\n      rock.x = 5\n",
        )
        .unwrap();
        let file = dir.join("s.txt");
        let args = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let words = ["run", "--headless", "--frames", "20", "--scene"];
        let mut words = args(&words);
        words.extend([
            dir.display().to_string(),
            "--saved".into(),
            file.display().to_string(),
        ]);
        words.extend(["--result".into(), dir.join("r.json").display().to_string()]);
        let _ = crate::main_with(words);
        let kept = std::fs::read_to_string(&file).unwrap();
        assert!(kept.contains("best Counter value=9"), "{kept}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Noira never gives memory back, and this game makes 1.6 GB of lists. Its rules have 1 GB.
    #[test]
    fn lists_that_rules_make_do_not_pile_up() {
        let dir = std::env::temp_dir().join(format!("noir-lists-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("main.scene"),
            "noir-scene 1\n[total]\nPosition\nText text=\"\"\nCounter\n",
        )
        .unwrap();
        let rules = "component Rock\n\non start\n  for i in 0..9999\n    spawn\n      Position x=i\n      Rock\n\non tick\n  for i in 0..199\n    let rocks = all Rock\n    add(total, count(rocks))\n    if frame() % 10 == 0 and i == 0\n      destroy(rocks[0])\n      for j in 0..99\n        spawn\n          Position y=j\n          Rock\n";
        std::fs::write(dir.join("main.na"), rules).unwrap();
        let result = dir.join("r.json").display().to_string();
        let words = ["run", "--headless", "--frames", "100", "--scene"];
        let mut words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        words.extend([dir.display().to_string(), "--result".into(), result.clone()]);
        let _ = crate::main_with(words);
        let said = std::fs::read_to_string(&result).unwrap();
        assert!(said.contains("\"pass\""), "{said}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_save_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("noir-damaged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(SAVED_FILE);
        // A power cut can leave zeros.
        for damage in [&b"best Counter val"[..], &[0; 9], &[0xff, 0xfe]] {
            std::fs::write(&file, damage).unwrap();
            let why = read_saved(&file, false).unwrap_err();
            assert!(why.contains("Fix or delete the file"), "{why}");
            assert_eq!(std::fs::read(&file).unwrap(), damage);
            assert!(read_saved(&file, true).unwrap().lines().is_empty());
            assert!(!file.exists());
            assert_eq!(std::fs::read(dir.join(DAMAGED_FILE)).unwrap(), damage);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn press_lands_on_the_next_frame_and_is_recorded() {
        let mut g = game();
        g.handle(r#"{"cmd":"step","frames":100}"#);
        let r = g.handle(r#"{"cmd":"press","key":"r"}"#);
        assert_eq!(r["action"], "reverse");
        assert_eq!(r["frame"], 100);
        g.handle(r#"{"cmd":"step","frames":20}"#);
        assert_eq!(
            g.into_session().live_inputs,
            vec![(100, "reverse".to_string())]
        );
    }

    #[test]
    fn keys_and_press_share_one_map() {
        assert_eq!(
            key_effect(parse_key("escape").unwrap()),
            Some(KeyEffect::Quit)
        );
        assert_eq!(
            key_effect(parse_key("S").unwrap()),
            Some(KeyEffect::Action("spawn".into()))
        );
        assert_eq!(parse_key("space"), Ok(KeyCode::Space));
        assert_eq!(parse_key("KeyW"), Ok(KeyCode::KeyW));
        assert!(parse_key("F13").unwrap_err().contains("R (reverse)"));
        for (label, code) in KEYS {
            assert_eq!(parse_key(label).map(key_label), Ok(Some(label)), "{code:?}");
        }
    }

    #[test]
    fn a_game_crates_scene_names_the_right_command() {
        // NEW-7: `noir run --scene mygame` failed on the game's components with no hint.
        let dir = std::env::temp_dir().join(format!("noir-other-game-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"mygame\"\n").unwrap();
        std::fs::write(dir.join("main.scene"), "noir-scene 1\n[a]\nScore\n").unwrap();
        let err = read_scene(&dir, 1).err().unwrap();
        assert!(err.contains("cargo run --release -- run"), "{err}");
        std::fs::write(dir.join("main.scene"), "noir-scene 1\n[a]\nPosition\n").unwrap();
        assert!(read_scene(&dir, 1).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn levels_touch_and_the_profiler_work_in_a_running_game() {
        let dir = std::env::temp_dir().join(format!("noir-levels-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("levels")).unwrap();
        let write = |f: &str, text: &str| std::fs::write(dir.join(f), text).unwrap();
        write(
            "main.scene",
            "noir-scene 1\nview 320 180\nbind left A\nbind right D\nbind jump Space\nbind fire MouseLeft\n[hero]\nPosition x=5\nKeep\n[one]\nPosition\n",
        );
        write(
            "levels/two.scene",
            "noir-scene 1\nview 100 50\n[two]\nPosition\n",
        );
        write(
            "levels/bad.scene",
            "noir-scene 1\n[x]\nPosition\nImage file=gone.png\n",
        );
        let (content, world) = read_scene(&dir, 1).unwrap();
        let mut g = Game::new(content, world, None, &[], 60, &[], true);
        g.handle(r#"{"cmd":"profile"}"#);

        // The jump button is in the bottom right corner; anywhere else is the mouse.
        let r = g.handle(r#"{"cmd":"touch","phase":"start","x":590,"y":310}"#);
        assert_eq!(r["actions"], json!(["jump"]), "{r}");
        let r = g.handle(r#"{"cmd":"touch","phase":"start","finger":1,"x":320,"y":90}"#);
        assert!(r["actions"].to_string().contains("fire"), "{r}");
        assert!(g.pending.contains(&"pointer:160.00,45.00".to_string()));
        let r = g.handle(r#"{"cmd":"touch","phase":"end","x":590,"y":310}"#);
        assert_eq!(r["actions"], json!(["jump:up"]));
        assert_eq!(g.handle(r#"{"cmd":"touch","x":1,"y":1}"#)["ok"], false);

        // A level with a missing image is refused, and the game goes on.
        let e = noir_core::levels::change_scene(&mut g.world, "levels/bad.scene").unwrap_err();
        assert!(e.contains("levels/gone.png"), "{e}");
        noir_core::levels::change_scene(&mut g.world, "levels/two.scene").unwrap();
        g.step();
        let has = |g: &Game, id: &str| scene::find(&g.world, id).is_some();
        assert!(has(&g, "hero") && has(&g, "two") && !has(&g, "one"));
        assert_eq!(g.content.frame(&g.world).camera.view_size, [100.0, 50.0]);

        let r = g.handle(r#"{"cmd":"profile"}"#);
        assert_eq!(r["frames"], 1);
        assert!(r["systems"].to_string().contains("\"physics\""), "{r}");

        // Saving a level the game has used reloads the game.
        assert!(g.reload_if_changed().is_none());
        std::thread::sleep(std::time::Duration::from_millis(20));
        write("levels/two.scene", "noir-scene 1\n[three]\nPosition\n");
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        assert!(has(&g, "one"), "it starts again at the main scene");
        noir_core::levels::change_scene(&mut g.world, "levels/two.scene").unwrap();
        g.step();
        assert!(has(&g, "three"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keys_rebinding_and_reloads_keep_track() {
        let dir = std::env::temp_dir().join(format!("noir-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let scene = "noir-scene 1\nbind jump J\nbind fire F\n[box]\nPosition\n";
        std::fs::write(dir.join("main.scene"), scene).unwrap();
        let (content, world) = read_scene(&dir, 1).unwrap();
        let mut g = Game::new(content, world, None, &[], 60, &[], true);
        // PLAYBACK-19: menu keys in a scene with no widget.
        assert_eq!(g.content.bound("Up"), ["ui_up"]);
        // F3 opens the debug view and closes it, and does nothing in the game.
        g.button("F3", true);
        g.button("F3", false);
        assert!(g.debug.is_some() && g.pending.is_empty());
        g.button("F3", true);
        assert!(g.debug.is_none());
        // PLAYBACK-18: the release ends the press's action after a rebind.
        g.button("J", true);
        g.world
            .insert_resource(noir_core::input::Rebind("fire".into()));
        g.button("J", true);
        g.button("J", false);
        assert_eq!(g.pending, ["jump", "jump:up"]);
        // PLAYBACK-6: jump kept J, its only key, and fire got it too.
        assert_eq!(g.content.bound("J"), ["jump", "fire"]);
        // PLAYBACK-4: Escape at the prompt cancels it, and doesn't quit.
        g.world
            .insert_resource(noir_core::input::Rebind("ui_up".into()));
        g.button("Escape", true);
        assert!(!g.quit && g.content.bound("Up") == ["ui_up"]);
        g.button("Escape", true);
        assert!(g.quit);
        g.quit = false;
        // CORE-10: a held key acts again after a reload.
        g.pending.clear();
        g.button("J", true);
        std::thread::sleep(std::time::Duration::from_millis(20));
        // CORE-6: a broken include is watched, so fixing it reloads.
        std::fs::write(
            dir.join("main.scene"),
            format!("{scene}[more]\ninclude more.scene\n"),
        )
        .unwrap();
        let r = g.reload_if_changed();
        assert!(matches!(r, Some(Err(_))), "{r:?}");
        std::fs::write(dir.join("more.scene"), "noir-scene 1\n[x]\nPosition\n").unwrap();
        let r = g.reload_if_changed();
        assert!(matches!(r, Some(Ok(_))), "{r:?}");
        assert_eq!(g.pending, ["jump", "fire"]);
        // Game code can't read outside the game's folder.
        assert!(crate::read_file("../x.scene").is_err());
        // PLAY-21: a headless game refuses `resume`.
        g.headless = true;
        assert_eq!(g.handle(r#"{"cmd":"resume"}"#)["ok"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_recording_through_a_reload_replays() {
        // TEST-7: inputs from before a reload were kept, so playback diverged.
        let dir = std::env::temp_dir().join(format!("noir-reload-rec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let scene = |x: u32| {
            format!(
                "noir-scene 1\nbind right D\n[box]\nPosition x={x} y=10\nVelocity\nMove right=right up= down= speed=60\n"
            )
        };
        std::fs::write(dir.join("main.scene"), scene(10)).unwrap();
        let (content, world) = read_scene(&dir, 1).unwrap();
        let mut g = Game::new(content, world, None, &[], 10, &[], true);
        g.handle(r#"{"cmd":"hold","key":"D"}"#);
        g.handle(r#"{"cmd":"step","frames":25}"#);
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("main.scene"), scene(50)).unwrap();
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        g.handle(r#"{"cmd":"step","frames":5}"#);
        g.handle(r#"{"cmd":"hold","key":"D"}"#);
        g.handle(r#"{"cmd":"step","frames":15}"#);
        let schedule = g.content.schedule();
        let s = g.into_session();
        assert!(s.reloaded);
        assert_eq!(s.world.frame(), 20);
        let (_, mut again) = read_scene(&dir, 1).unwrap();
        let played = noir_core::replay::run(
            &mut again,
            &schedule,
            20,
            &s.live_inputs,
            10,
            &s.checkpoints,
        );
        assert!(played.is_ok(), "{:?} {:?}", s.live_inputs, s.checkpoints);
        assert_eq!(again.state_hash(), s.world.state_hash());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn query_returns_any_scene_component_by_name() {
        // CRITIC-10: query only knew Position and Velocity, so scripts parsed the whole dump.
        let mut g = game();
        let e = g.world.spawn();
        g.world
            .insert(e, noir_core::components::Name("banner".into()));
        g.world.insert(
            e,
            noir_core::components::Text {
                text: "GAME OVER".into(),
                size: 1.0,
                color: [255; 4],
                font: String::new(),
            },
        );
        let r = g.handle(r#"{"cmd":"query","component":"Text"}"#);
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["entities"][0]["id"], "banner", "{r}");
        assert_eq!(r["entities"][0]["text"], "GAME OVER", "{r}");
        assert_eq!(r["entities"][0]["size"], 1.0, "{r}");
        let r = g.handle(r#"{"cmd":"query","component":"Position"}"#);
        assert!(r["entities"][0]["x"].is_f64(), "{r}");
        let r = g.handle(r#"{"cmd":"query","component":"Mass"}"#);
        assert!(r["error"].as_str().unwrap().contains("Sprite"), "{r}");
        // A text that looks like a number stays one.
        let e = noir_core::scene::find(&g.world, "banner").unwrap();
        let old = g
            .world
            .get::<noir_core::components::Text>(e)
            .unwrap()
            .clone();
        g.world
            .get_mut::<noir_core::components::Text>(e)
            .unwrap()
            .text = "007".into();
        let r = g.handle(r#"{"cmd":"query","component":"Text"}"#);
        assert_eq!(r["entities"][0]["text"], "007", "{r}");
        g.world.insert(e, old);
        // The same fields come back from a step.
        let r =
            g.handle(r#"{"cmd":"step","watch":["banner.Text","banner.Body","banner","no.Text"]}"#);
        assert_eq!(r["watch"]["banner.Text"]["text"], "GAME OVER", "{r}");
        for none in ["banner.Body", "banner", "no.Text"] {
            assert!(r["watch"][none].is_null(), "{none}: {r}");
        }
        // A mistake in the list is named before the game moves.
        let before = g.handle(r#"{"cmd":"state"}"#)["frame"].clone();
        for bad in [r#"["banner.Txt"]"#, r#""banner""#, "[1]"] {
            let r = g.handle(&format!(r#"{{"cmd":"step","watch":{bad}}}"#));
            assert!(r["error"].as_str().unwrap().contains("watch"), "{r}");
        }
        assert_eq!(g.handle(r#"{"cmd":"state"}"#)["frame"], before);
    }

    #[test]
    fn bad_requests_get_errors_not_panics() {
        let mut g = game();
        for bad in [
            "nope",
            "{}",
            r#"{"cmd":"fly"}"#,
            r#"{"cmd":"press"}"#,
            r#"{"cmd":"step","frames":-1}"#,
            r#"{"cmd":"query","component":"Mass"}"#,
            r#"{"cmd":"screenshot","path":"a.jpg"}"#,
            r#"{"cmd":"press","action":"jump"}"#,
        ] {
            assert_eq!(g.handle(bad)["ok"], false, "{bad}");
        }
        g.handle(r#"{"cmd":"resume"}"#);
        assert!(
            g.handle(r#"{"cmd":"step"}"#)["error"]
                .as_str()
                .unwrap()
                .contains("pause")
        );
    }

    /// A folder with a game in Noira, and the game loaded from it.
    fn noira(name: &str, scene: &str, rules: &str) -> (PathBuf, Game<'static>) {
        let dir = std::env::temp_dir().join(format!("noir-noira-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.scene"), format!("noir-scene 1\n{scene}")).unwrap();
        std::fs::write(dir.join("main.na"), rules).unwrap();
        let (content, world) = read_scene(&dir, 1).unwrap();
        let game = Game::new(content, world, None, &[], 60, &[], false);
        (dir, game)
    }

    /// Saves `rules` with a modified time that differs from the last one.
    fn save_rules(dir: &Path, rules: &str, second: u64) {
        save_file(dir, "main.na", rules, second);
    }

    fn save_file(dir: &Path, name: &str, rules: &str, second: u64) {
        let file = dir.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, rules).unwrap();
        let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000 + second);
        let f = std::fs::File::options().write(true).open(&file).unwrap();
        f.set_modified(time).unwrap();
    }

    #[test]
    fn games_in_noira_match_the_recordings_of_the_rust_ones() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (dir, replay) in crate::exam_checks::noira_games(&root) {
            let example = dir.display();
            let text = std::fs::read_to_string(replay).unwrap();
            let r = noir_core::replay::Replay::parse(&text).unwrap();
            let (content, mut world) = read_scene(&dir, r.seed).unwrap();
            assert!(!r.checkpoints.is_empty() && noir_rules::installed(&world));
            let played = noir_core::replay::run(
                &mut world,
                &content.schedule(),
                r.frames,
                &r.inputs,
                r.checkpoint_every,
                &r.checkpoints,
            );
            assert_eq!(noir_rules::error(&world), None, "{example}");
            assert!(played.is_ok(), "{example}: {played:?}");
        }
    }

    #[test]
    fn every_mistake_is_listed_at_once() {
        let dir = std::env::temp_dir().join(format!("noir-mistakes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let read = |scene: &str, rules: &str| {
            std::fs::write(dir.join("main.scene"), format!("noir-scene 1\n{scene}")).unwrap();
            std::fs::write(dir.join("main.na"), rules).unwrap();
            match read_scene(&dir, 0) {
                Ok((content, _)) => content.doubts().join("\n"),
                Err(e) => e,
            }
        };
        let lines = |said: &str, wanted: &[&str]| {
            let said: Vec<_> = said.lines().collect();
            assert_eq!(said.len(), wanted.len(), "{said:#?}");
            for (line, want) in said.iter().zip(wanted) {
                assert!(line.contains(want), "{line} has no {want}");
            }
        };
        let rules = "component Enemy hp=3\n\non tick\n  if held(\"lefft\") or pressed(\"jump\")\n    \
                     play(\"jumpp\", 1)\n  hero.hp += 1\n  hero.w += hero.foo\n";
        let scene = "bind jump Spce\nbind left A\n[hero]\nPosition y=foo\nSprte w=8 h=8\nEnmy hp=3\n\
                     [Bad]\nPosition\nSprite w=8 h=8 colr=#ffffff\nImage file=no.png\n";
        // What a word that is only misspelled stands for is known afterwards.
        let of_scene = [
            "line 2: unknown key `Spce`",
            "line 5: Position: `y` must be a number",
            "line 6: unknown component `Sprte`. Did you mean `Sprite`?",
            "line 7: unknown component `Enmy`. Did you mean `Enemy`?",
            "line 8: id `Bad`",
            "line 10: `Sprite` has no field `colr`. Did you mean `color`?",
        ];
        let rest = [
            "no file `no.png`",
            "main.na:7:18: `hero` has no field `foo`",
            "main.na:4:11: there is no `bind lefft` in the scene. Did you mean `left`? The scene binds: jump, left.",
            "main.na:5:10: there is no sound `jumpp`. Did you mean `jump`?",
        ];
        lines(&read(scene, rules), &[&of_scene[..], &rest].concat());
        // Rules that can't be read don't hide what is wrong with the scene.
        let mut own = of_scene.to_vec();
        own.retain(|l| !l.contains("unknown component"));
        own.push("main.na:8:7:");
        lines(&read(scene, &format!("{rules}  let = 3\n")), &own);
        // Alone, a wrong name doesn't stop the game.
        let scene = "bind jump Space\nbind left A\n[hero]\nPosition\nSprite w=8 h=8\nEnemy\n";
        let good = rules.replace("hero.foo", "1");
        lines(&read(scene, &good), &rest[2..]);
        let own = good.replace("on tick", "fn held(name)\n  return true\n\non tick");
        lines(&read(scene, &own), &["there is no sound `jumpp`"]);
        lines(
            &read(
                scene,
                &good.replace("lefft", "left").replace("jumpp", "coin"),
            ),
            &[],
        );
        // What works in a scene or in another language gets a way out here.
        for (line, says) in [
            (
                "spawn\n    Position\n    Body kind=fixed",
                "put it in quotes: `\"fixed\"`.",
            ),
            ("hero.Body.kind = fixed", "put it in quotes: `\"fixed\"`."),
            ("cube.x = 2", "Write `cube.Transform.x`."),
            ("let l = [1]\n  l[0] = 2", "change its field instead."),
            (
                "let l = \"ab\"\n  if l[0] == \"a\"\n    return",
                "`Tilemap`",
            ),
            ("hero.x = 2 ^ 3", "Write `x * x` for a square."),
            (
                "for enemy in Enemy\n    enemy.hp = 1",
                "`Enemy` is a component. For the things that have one, write `all Enemy`.",
            ),
        ] {
            let scene = format!("{scene}Body\nCollider w=8 h=8\n[cube]\nTransform\n");
            lines(
                &read(
                    &scene,
                    &format!("component Enemy hp=3\non tick\n  {line}\n"),
                ),
                &[says],
            );
        }
        // The end of a game needs a key that gets the player out of it.
        let good = good.replace("lefft", "left").replace("jumpp", "coin");
        let end = |line: &str| format!("{scene}[end]\nPosition\nText text=\"\"\n{line}\n");
        lines(&read(&end("Again action=\"go jump\""), &good), &[]);
        lines(
            &read(&end("Again"), &good),
            &[
                "`Again` waits for `fire`, and the scene has no `bind` for it, so no key starts another round. Add `bind fire Space Enter`. Or name an action it has, as in `Again action=jump`.",
            ],
        );
        // In 3D only a walker follows, at its own speed.
        let cat = |rest: &str| read(&format!("{scene}[cat]\nTransform\n{rest}\n"), &good);
        let walker = "Body kind=kinematic\nCollider3d shape=ball\nWalker speed=2";
        lines(&cat(&format!("{walker}\nSeek target=hero")), &[]);
        lines(
            &cat("Seek target=hero"),
            &["`cat` has a `Seek` in 3D and no `Walker`, so it stands still."],
        );
        lines(
            &cat(&format!("{walker}\nSeek target=hero speed=3")),
            &["so `speed=3` of its `Seek` does nothing. Write `Walker speed=…`."],
        );
        // A key of an action that isn't there.
        let help = |t: &str| {
            read(
                &format!("{scene}[help]\nPosition\nText text=\"{t}\"\n"),
                &good,
            )
        };
        lines(
            &help("<key left> OR <key jumpp>"),
            &["`help` shows `<key jumpp>`, and the scene has no `bind jumpp`."],
        );
        // A target that nothing is called.
        let eye = |target: &str| {
            read(
                &format!("{scene}[eye]\nPosition\nSight target={target}\n"),
                &good,
            )
        };
        lines(&eye("hero"), &[]);
        lines(&eye("somebody"), &[]);
        lines(
            &eye("herro"),
            &[
                "`eye` has a `Sight target=herro`, and the scene has no `[herro]`. Did you mean `hero`?",
            ],
        );
        // A child's own place does nothing, but one that is only at its parent is fine.
        let child = |rest: &str| format!("{scene}[hat]\nSprite w=2 h=2\n{rest}\n");
        let on = |rest: &str| read(&child(rest), &good);
        lines(&on("Position\nParent of=hero"), &[]);
        lines(&on("Position y=3\nParent of=hero y=-6"), &[]);
        lines(
            &on("Position y=-6\nParent of=hero"),
            &[
                "[hat]: its `Parent` places it, so `Position y=-6` does nothing. To put it there on `hero`, write `Parent of=hero y=-6`.",
            ],
        );
        // A level whose name has a value in it is read as well.
        std::fs::create_dir_all(dir.join("levels")).unwrap();
        std::fs::write(dir.join("levels/2.scene"), "noir-scene 1\n[a]\nPositon\n").unwrap();
        let far = format!("{good}  if hero.x > 90\n    play(f\"levels/{{1 + 1}}.scene\", 1)\n");
        lines(
            &read(scene, &far),
            &["in `levels/2.scene`, line 3: unknown component `Positon`"],
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn models_of_every_scene_are_opened_by_a_check() {
        let dir = std::env::temp_dir().join(format!("noir-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        save("main.scene", "noir-scene 1\n[a]\nTransform\nMesh\n");
        save(
            "b.scene",
            "noir-scene 1\n[b]\nTransform\nMesh file=bad.glb\n",
        );
        save("bad.glb", "glTF, but no more");
        // The game itself plays without it.
        let (_, world) = read_scene(&dir, 0).unwrap();
        let wrong = wrong_models(&world, &dir);
        assert!(
            wrong.len() == 1 && wrong[0].starts_with("model `bad.glb` can't be drawn: "),
            "{wrong:?}"
        );
        std::fs::remove_file(dir.join("b.scene")).unwrap();
        assert!(wrong_models(&world, &dir).is_empty());
        // An animation that the model doesn't have.
        let slime =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/slimes/models/slime.glb");
        std::fs::copy(slime, dir.join("slime.glb")).unwrap();
        let play = |clips: &str| {
            let head = "noir-scene 1\n[a]\nTransform\nMesh file=slime.glb\n";
            save("main.scene", &format!("{head}{clips}\n"));
            wrong_models(&read_scene(&dir, 0).unwrap().1, &dir)
        };
        assert!(play("Clips play=hop list=\"sleep=0.5!\"").is_empty());
        assert_eq!(
            play("Clips play=hopp"),
            [
                "`a` should play `hopp`, and model `slime.glb` has hop (0.60 s), sleep (2.40 s). Did you mean `hop`?"
            ]
        );
        assert_eq!(play("Skeleton clip=wave").len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_mirrored_picture_touches_as_much() {
        let scene = "[a]\nPosition x=10 y=10\nSprite w=-16 h=16\n[b]\nPosition x=20 y=10\n\
             Sprite w=-8 h=-8\nMark\n[seen]\nSeen\n";
        let rules = "component Mark\ncomponent Seen yes=0\non tick\n  if overlap(a, b)\n    \
             seen.yes += 1\n  for m in all Mark touching a\n    seen.yes += 10\n";
        let (dir, mut g) = noira("mirror", scene, rules);
        assert!(g.step());
        assert!(g.world.dump().contains("yes: 11"), "{}", g.world.dump());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rules_ask_what_tiles_a_thing_touches() {
        let scene = "[map]\nPosition x=10 y=20\nTilemap tile=10 file=m.txt\n\
             [hero]\nPosition\nSprite w=8 h=8\n[seen]\nSeen\n";
        let rules = r##"component Seen said=""

on tick
  let across = [45, 45, 49, 49, 55, 200, -90]
  let down = [36, 34, 36, 34, 25, 25, 25]
  for i in 0..7
    hero.x = across[i]
    hero.y = down[i]
    for letters in ["#", "ế^", ".", ""]
      if touches_tile(hero, map, letters)
        seen.said += letters
    seen.said += " "
"##;
        let dir = std::env::temp_dir().join(format!("noir-noira-beside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        write("m.txt", "#..ế^\n....\n####");
        write("main.scene", &format!("noir-scene 1\n{scene}"));
        write("main.na", rules);
        let (content, world) = read_scene(&dir, 1).unwrap();
        let mut g = Game::new(content, world, None, &[], 60, &[], false);
        assert!(g.step(), "{:?}", noir_rules::error(&g.world));
        let e = noir_core::scene::find(&g.world, "seen").unwrap();
        let place = g.world.declared_place("Seen").unwrap();
        let said = g.world.declared_value(place, e, 0).unwrap().text();
        assert_eq!(said, "#. ế^. #. ế^. ế^   ");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn players_type_into_a_field() {
        let scene =
            "bind up W\nbind ok Enter\n[name]\nPosition\nField most=5\nSaved\n[seen]\nSeen\n";
        let rules = "component Seen name=\"\" up=0\non tick\n  if pressed(\"up\")\n    seen.up += 1\n  \
                     if name.entered\n    seen.name = name.Field.text\n    name.hidden = true\n";
        let (dir, mut g) = noira("typing", scene, rules);
        let key = |g: &mut Game, code, text: Option<&str>| {
            for down in [true, false] {
                if !g.type_key(Some(code), text.filter(|_| down), down) {
                    g.key(code, down);
                }
            }
            assert!(g.step());
        };
        // Nothing has the focus before the first frame.
        assert!(g.step());
        key(&mut g, KeyCode::KeyW, Some("w"));
        key(&mut g, KeyCode::KeyA, Some("Ä"));
        key(&mut g, KeyCode::Space, Some(" "));
        key(&mut g, KeyCode::Backspace, Some("\u{8}"));
        g.type_text("ấ");
        key(&mut g, KeyCode::Enter, Some("\r"));
        assert!(g.step());
        // The field is gone, so the keys play again.
        key(&mut g, KeyCode::KeyW, Some("w"));
        assert!(g.step());
        let e = noir_core::scene::find(&g.world, "seen").unwrap();
        let place = g.world.declared_place("Seen").unwrap();
        let value = |i| {
            g.world
                .declared_value(place, e, i)
                .unwrap()
                .text()
                .to_string()
        };
        assert_eq!([value(0), value(1)], ["wÄấ", "1"]);
        let saved = g.world.resource::<Store>().unwrap().text();
        assert!(saved.contains("wÄấ"), "{saved}");
        // A recording plays the same.
        let typed: Vec<_> = g
            .live_inputs
            .iter()
            .filter(|(_, a)| a.contains("type:"))
            .collect();
        assert_eq!(typed.len(), 5, "{typed:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rules_find_what_is_nearest() {
        for (part, far) in [("Position", 5), ("Transform", 13)] {
            let z = if part == "Transform" { "z=12" } else { "" };
            // The second and third are as close, and the last has no place in that world.
            let scene = format!(
                "[a]\n{part} x=1 y=1\nRock\n[b]\n{part} x=5 y=4 {z}\nRock\n[c]\n{part} x=-3 y=4 {z}\nRock\n\
                 [d]\n{part} x=1 y=90\nRock\n[seen]\nSeen\n"
            );
            let rules = format!(
                "component Rock\ncomponent Seen one=false two=false three=false four=false five=false\n\n\
                 on tick\n  let rocks = all Rock\n  seen.one = nearest(all Rock, a) == b\n  \
                 seen.two = not nearest(all Rock, a, {far} - 0.1) and nearest(rocks, a, {far}) == b\n  \
                 destroy(b)\n  let left = nearest(rocks, a)\n  if left\n    seen.three = left == c\n  \
                 clear(all Rock)\n  spawn\n    {part} x=1\n    Rock\n  seen.four = not nearest(rocks, seen_from())\n  \
                 seen.five = not nearest([seen_from()], seen_from())\n\nfn seen_from()\n  return pick(all Rock)\n"
            );
            let (dir, mut g) = noira(&format!("nearest-{part}"), &scene, &rules);
            assert!(g.step(), "{:?}", noir_rules::error(&g.world));
            let e = noir_core::scene::find(&g.world, "seen").unwrap();
            let place = g.world.declared_place("Seen").unwrap();
            for field in 0..5 {
                let is = g.world.declared_value(place, e, field).unwrap();
                assert_eq!(
                    is,
                    noir_core::fields::FieldData::Bool(true),
                    "{part} {field}"
                );
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn rules_read_and_change_tiles_and_boards() {
        let scene = "gravity 0 600\n[map]\nPosition x=10\nTilemap file=m.txt tile=10 solid=\"#o\" things=\"o=coin.scene\"\n\
             Body kind=fixed\n[ball]\nPosition x=35 y=5\nBody fixed_rotation=true\nCollider w=8 h=8\n\
             [b]\nPosition\nBoard cols=4 rows=3 outside=9 cells=\"0 1 2 3 4 5 6 7 8 9 10 11\"\n\
             Tilemap legend=\"1#ffffff\"\nSaved\n[seen]\nSeen\n";
        let rules = r##"component Coin worth=1
component Seen worth=0 under="" out="-" around=0 sum=0 order="" first=0 stop=false

on start
  for coin in all Coin
    seen.worth += coin.worth * coin.x
  seen.first = cell(b, 1, 0)
  shuffle(b)

on tick
  if frame() == 40
    seen.under = tile(map, ball.x, ball.y + 10) + tile(map, 15, 15)
    seen.out = tile(map, 9, 15) + tile(map, 15, 45)
    set_tile(map, ball.x, ball.y + 10, ".")
    set_tile(map, 0, 0, "#")
    seen.under += tile(map, ball.x, ball.y + 10)
    seen.around = cell(b, -1, 0) + cell(b, 4, 2) + cell(b, 0, 3)
    for i in 0..12
      seen.sum += cell(b, i % 4, i // 4)
      seen.order += text(cell(b, i % 4, i // 4)) + " "
    fill(b, 1)
    set_cell(b, 2, 1, 7)
  if seen.stop
    set_tile(map, 15, 15, "!")
    set_cell(b, 0, 0, 5)
    set_cell(b, 4, 0, 5)
"##;
        let dir = std::env::temp_dir().join(format!("noir-noira-grids-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        write("m.txt", "\n##o####\n.......\n####");
        // It has no place of its own.
        let coin = "noir-scene 1\n[coin]\nSprite w=4 h=4\nCoin worth=2\n";
        write("coin.scene", coin);
        write("main.scene", &format!("noir-scene 1\n{scene}"));
        write("main.na", rules);
        let play = |saved: &str| {
            let (content, world) = read_scene(&dir, 1).unwrap();
            let mut g = Game::new(content, world, None, &[], 60, &[], false);
            if !saved.is_empty() {
                g.world.insert_resource(Store::read(saved.lines()).unwrap());
            }
            g
        };
        let mut g = play("");
        let value = |g: &Game, field: usize| {
            let e = noir_core::scene::find(&g.world, "seen").unwrap();
            let place = g.world.declared_place("Seen").unwrap();
            g.world
                .declared_value(place, e, field)
                .unwrap()
                .text()
                .to_string()
        };
        for _ in 0..40 {
            assert!(g.step());
        }
        let ball = noir_core::scene::find(&g.world, "ball").unwrap();
        let y = |g: &Game| {
            g.world
                .get::<noir_core::components::Position>(ball)
                .unwrap()
                .y
        };
        assert!((y(&g) - 6.0).abs() < 0.5, "it lies on the map: {}", y(&g));
        assert!(g.step());
        assert_eq!(value(&g, 0), "70", "a coin worth 2 at x 35");
        assert_eq!(value(&g, 1), "o#.");
        assert_eq!(value(&g, 2), "");
        assert_eq!([value(&g, 3), value(&g, 4)], ["27", "66"]);
        assert_ne!(value(&g, 5), "0 1 2 3 4 5 6 7 8 9 10 11 ");
        // The board is drawn, and the same game gives the same order.
        let b = noir_core::scene::find(&g.world, "b").unwrap();
        let map = g.world.get::<noir_core::tilemap::Tilemap>(b).unwrap();
        assert_eq!(map.rows[1], ['1', '1', '7', '1']);
        let mut again = play("");
        for _ in 0..41 {
            assert!(again.step());
        }
        assert_eq!(again.world.state_hash(), g.world.state_hash());
        // What is saved comes back in the next run.
        let saved = g.world.resource::<Store>().unwrap().text();
        assert!(
            saved.contains("b Board cells=\"1 1 1 1 1 1 7 1 1 1 1 1\" cols=4"),
            "{saved}"
        );
        let mut next = play(&saved);
        assert!(next.step());
        assert_eq!(value(&next, 6), "1");
        for _ in 0..30 {
            assert!(g.step());
        }
        assert!(y(&g) > 20.0, "it falls through the hole: {}", y(&g));
        // A mistake leaves no trace in either.
        let e = noir_core::scene::find(&g.world, "seen").unwrap();
        let place = g.world.declared_place("Seen").unwrap();
        g.world
            .set_declared_value(place, e, 7, noir_core::fields::FieldData::Bool(true));
        g.step();
        let said = noir_rules::error(&g.world).unwrap();
        assert!(said.contains("no cell in column 4, row 0"), "{said}");
        assert_eq!(
            g.world.get::<noir_core::board::Board>(b).unwrap().cells[0],
            1.0
        );
        let map = noir_core::scene::find(&g.world, "map").unwrap();
        let map = g.world.get::<noir_core::tilemap::Tilemap>(map).unwrap();
        assert!(!map.rows.iter().flatten().any(|c| *c == '!'));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rules_quit_change_keys_and_hold_the_mouse() {
        let dir = std::env::temp_dir().join(format!("noir-window-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let scene = "noir-scene 1\nbind jump Space Up PadA PadX\nbind away Q\nbind ask A\nbind reset R\nbind menu Escape PadStart\n\
             [game]\nMouse turn=0.5\nScreen\n[cam]\nCamera3d\nFirstPerson\n\
             [help]\nPosition\nText text=\"<key jump>\"\n";
        let rules = "on tick\n  if pressed(\"reset\")\n    usual_keys()\n  if pressed(\"ask\")\n    change_key(\"jump\")\n  \
             if pressed(\"away\")\n    quit()\n  if pressed(\"menu\")\n    \
             game.Mouse.hold = false\n    game.Screen.full = true\n";
        std::fs::write(dir.join("main.scene"), scene).unwrap();
        std::fs::write(dir.join("main.na"), rules).unwrap();
        let (content, world) = read_scene(&dir, 1).unwrap();
        let mut g = Game::new(content, world, None, &[], 0, &[], false);
        let ask = |g: &mut Game, line: &str| g.handle(line);
        let shown = |g: &Game| noir_core::input::with_keys(&g.world, "<key jump>").into_owned();
        assert_eq!(shown(&g), "SPACE");
        // The moves of one frame add up, and turn the camera.
        ask(&mut g, r#"{"cmd":"look","x":10,"y":4}"#);
        ask(&mut g, r#"{"cmd":"look","x":10,"y":-24}"#);
        g.step();
        let cam = noir_core::scene::find(&g.world, "cam").unwrap();
        let f = g.world.get::<noir_core::space::FirstPerson>(cam).unwrap();
        assert_eq!((f.yaw, f.pitch), (-10.0, 10.0));
        // The key that the player picks doesn't act, and the text names it from then on.
        g.key(KeyCode::KeyA, true);
        g.step();
        assert_eq!(shown(&g), "...");
        g.key(KeyCode::KeyK, true);
        g.key(KeyCode::KeyK, false);
        g.step();
        assert_eq!(shown(&g), "K");
        assert_eq!(
            g.key(KeyCode::KeyK, true),
            Some(KeyEffect::Action("jump".into()))
        );
        // It takes the place of the other keys, but not of the gamepad's.
        assert_eq!(g.content.bound("PadA"), ["jump", "ui_ok"]);
        assert_eq!(g.content.bound("Up"), ["ui_up"]);
        // The key of the menu can't be picked by accident. It changes nothing.
        g.key(KeyCode::KeyA, false);
        g.key(KeyCode::KeyA, true);
        g.step();
        assert_eq!(shown(&g), "...");
        g.key(KeyCode::Escape, true);
        g.key(KeyCode::Escape, false);
        g.step();
        assert_eq!(shown(&g), "K");
        let game = noir_core::scene::find(&g.world, "game").unwrap();
        assert!(!g.world.get::<noir_core::input::Screen>(game).unwrap().full);
        assert_eq!(g.content.bound("Escape"), ["menu"]);
        g.key(KeyCode::Escape, true);
        g.step();
        let game = noir_core::scene::find(&g.world, "game").unwrap();
        assert!(g.world.get::<noir_core::input::Screen>(game).unwrap().full);
        let no = ask(&mut g, r#"{"cmd":"look","x":1,"y":1}"#);
        assert!(
            no["error"]
                .as_str()
                .unwrap()
                .contains("doesn't hold the mouse")
        );
        assert!(!g.done());
        // The scene's keys come back. Only a game that keeps things forgets the file, too.
        let file = dir.join(BINDINGS_FILE);
        for keeps in [false, true] {
            g.saved_file = keeps.then(|| dir.join(SAVED_FILE));
            g.rebind("jump", &["K"]).unwrap();
            assert_eq!(shown(&g), "K");
            g.key(KeyCode::KeyR, true);
            g.key(KeyCode::KeyR, false);
            g.step();
            assert_eq!(shown(&g), "SPACE");
            assert_eq!(g.content.bound("PadX"), ["jump"]);
            assert_eq!(file.exists(), !keeps);
        }
        g.key(KeyCode::KeyQ, true);
        g.step();
        assert!(g.done());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_name_from_another_scene_gets_a_message_of_its_own() {
        let dir = std::env::temp_dir().join(format!("noir-elsewhere-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("levels")).unwrap();
        let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
        write("main.scene", "noir-scene 1\n[game]\nLevels\nKeep\n");
        write(
            "levels/1.scene",
            "noir-scene 1\n[map]\nPosition\nGround\n[wall]\nPosition\n",
        );
        // The second `map` can't be told apart by its name.
        write("levels/2.scene", "noir-scene 1\n[map]\nPosition\n");
        let checked = |rules: &str| {
            write(
                "main.na",
                &format!("component Ground\n\non tick\n  {rules}\n"),
            );
            read_scene(&dir, 1).err().unwrap()
        };
        let known = "isn't in the main scene but in another one, such as a level";
        let e = checked("map.x = 1");
        assert!(
            e.contains(known) && e.contains("Write `for map in all Ground`."),
            "{e}"
        );
        let e = checked("wall.x = 1");
        assert!(
            e.contains(known) && e.contains("`for wall in all Floor`"),
            "{e}"
        );
        let e = checked("mop.x = 1");
        assert!(e.contains("there is no `mop` here or in the scene."), "{e}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rules_open_pages_of_a_menu() {
        let scene = "[game]\nPages now=title\n[play]\nPosition x=50 y=50\nButton text=\"\"\nPage on=title\n\
                     [sound]\nPosition x=50 y=50\nSlider\nPage on=\"settings more\"\n\
                     [word]\nPosition x=50 y=80\nText text=A\nPage on=settings\n\
                     [card]\nPosition x=90 y=80\nSprite w=5 h=5\nPointer\nPage on=settings\n\
                     [fixed]\nAnchor\nSprite w=5 h=5\nRing r=9\nPage on=settings\n\
                     [box]\nPosition x=70 y=80\nSprite w=5 h=5\n";
        let rules = "on tick\n  if play.pressed\n    game.Pages.now = \"settings\"\n";
        let (dir, mut g) = noira("pages", scene, rules);
        let drawn = |g: &Game| {
            let f = noir_render::scene_frame(&g.world, [320.0, 180.0], [0; 4]);
            [f.quads.list.len(), f.sprites.len()]
        };
        let over = |g: &Game| {
            let e = scene::find(&g.world, "card").unwrap();
            g.world.get::<noir_core::aim::Pointer>(e).unwrap().over
        };
        g.pointer(90.0, 80.0);
        g.step();
        // The box, and the button with its outline.
        assert_eq!(drawn(&g), [1, 5]);
        assert!(!over(&g));
        assert!(noir_core::ui::button_named(&g.world, "play").is_ok());
        g.pending.push("click:play".into());
        g.step();
        g.step();
        let e = noir_core::ui::button_named(&g.world, "play").unwrap_err();
        assert!(e.contains("is hidden"), "{e}");
        let [quads, sprites] = drawn(&g);
        assert!(quads == 2 && sprites > 12, "{quads} {sprites}");
        assert!(over(&g));
        assert_eq!(no_open_page(&g.world), None);
        g.world.despawn(scene::find(&g.world, "game").unwrap());
        assert!(
            no_open_page(&g.world)
                .unwrap()
                .contains("`Pages now=title`")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// An action with two keys goes on until the last of them is let go.
    #[test]
    fn two_keys_hold_one_action() {
        let scene = "bind right D Right\nbind jump Space D\n[a]\nN\n";
        let rules = "component N held=0 pressed=0\n\non tick\n  if held(\"right\")\n    a.N.held += 1\n  \
                     if pressed(\"right\")\n    a.N.pressed += 1\n";
        let (dir, mut g) = noira("two_keys", scene, rules);
        let counts = |g: &Game| {
            let e = scene::find(&g.world, "a").unwrap();
            let kept = registry_of(&g.world).keep(&g.world, e);
            format!("{:?}", kept.components)
        };
        let is = |g: &Game, held: u32, pressed: u32| {
            let now = counts(g);
            let has = |name: &str, n: u32| now.contains(&format!("(\"{name}\", \"{n}\")"));
            assert!(
                has("held", held) && has("pressed", pressed),
                "{held} {pressed}: {now}"
            );
        };
        g.button("D", true);
        g.step();
        g.button("Right", true);
        g.step();
        is(&g, 2, 1);
        g.button("D", false);
        g.step();
        is(&g, 3, 1);
        // The other action of that key has ended.
        assert!(
            !g.world
                .resource::<noir_core::input::Input>()
                .unwrap()
                .held("jump")
        );
        g.button("Right", false);
        g.step();
        is(&g, 3, 1);
        // Both within one frame, and let go in the order they came.
        for (key, down) in [("D", true), ("Right", true), ("D", false)] {
            g.button(key, down);
        }
        g.step();
        is(&g, 4, 2);
        g.button("Right", false);
        g.step();
        is(&g, 4, 2);
        // A tap over the control channel, alone and while the other key is down.
        g.handle(r#"{"cmd":"press","key":"D"}"#);
        g.step();
        g.step();
        is(&g, 5, 3);
        g.handle(r#"{"cmd":"press","key":"D"}"#);
        g.handle(r#"{"cmd":"hold","key":"Right"}"#);
        for _ in 0..3 {
            g.step();
        }
        is(&g, 8, 4);
        g.handle(r#"{"cmd":"press","key":"D"}"#);
        g.step();
        g.step();
        is(&g, 10, 4);
        // The window went to the back, and nobody hears of the keys there.
        g.let_go();
        g.step();
        is(&g, 10, 4);
        g.button("Right", false);
        g.button("D", true);
        g.step();
        g.button("D", false);
        g.step();
        is(&g, 11, 5);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A division by 0 doesn't stop a game, so any number can get into `int`.
    #[test]
    fn int_takes_every_number() {
        let run = |rules: &str| {
            let (dir, mut g) = noira("int", "[a]\nC\n", rules);
            g.step();
            let e = scene::find(&g.world, "a").unwrap();
            let kept = registry_of(&g.world).keep(&g.world, e);
            std::fs::remove_dir_all(dir).unwrap();
            (
                noir_rules::error(&g.world).map(String::from),
                format!("{:?}", kept.components),
            )
        };
        let plain = |n: &str| {
            run(&format!(
                "component C n=0 w:whole=0\n\non tick\n  a.w = int({n})\n"
            ))
        };
        let typed = |n: &str| {
            run(&format!(
                "component C n=0 w:whole=0\n\nfn cut(n: number) -> int\n  return int(n) // 1000000\n\non tick\n  a.w = cut({n})\n"
            ))
        };
        let (e, _) = plain("a.n / a.n");
        let why = "`int` takes a number, and 0 divided by 0 gives none.";
        assert_eq!(e.as_deref(), Some(&*format!("main.na:4:9: {why}")));
        let (e, _) = typed("a.n / a.n");
        assert_eq!(e.as_deref(), Some(&*format!("main.na:4:10: {why}")));
        for (n, whole) in [
            ("1 / a.n", "2147483647"),
            ("-1 / a.n", "-2147483648"),
            ("100000000000000000000", "2147483647"),
            ("-7.9", "-7"),
        ] {
            let (e, kept) = plain(n);
            assert_eq!(e, None, "{n}");
            assert!(kept.contains(whole), "{n}: {kept}");
        }
        let (e, kept) = typed("7000000000");
        assert_eq!(e, None);
        assert!(kept.contains("7000"), "{kept}");
        let (e, kept) = typed("1 / a.n");
        assert_eq!(e, None);
        assert!(kept.contains("2147483647"), "{kept}");
    }

    /// The mouse has to be on a button exactly where the picture has it, for any camera and window.
    #[test]
    fn the_mouse_finds_what_stays_on_the_screen() {
        let scene = "view 320 180\n[cam]\nCamera2d x=700 y=300 zoom=1.6 left=0 right=2000\n\
                     [go]\nButton text=\"\" w=50 h=20\nAnchor x=1 y=0.3 dx=-60 dy=7\n\
                     [card]\nSprite w=30 h=30 color=#ff0000\nAnchor x=0 y=1\nMargin\nPointer\n";
        let (dir, mut g) = noira("on_screen", scene, "on tick\n  let n = 1\n");
        let mut found = [0; 2];
        for size in [[640.0, 360.0], [900.0, 360.0], [400.0, 500.0]] {
            let [w, h] = size;
            for i in 0..240 {
                let at = [
                    (i % 20) as f32 / 20.0 * w + 9.0,
                    (i / 20) as f32 / 12.0 * h + 5.0,
                ];
                g.point(noir_render::pointer_action(
                    &g.world,
                    [320.0, 180.0],
                    size,
                    at,
                ));
                assert!(g.step());
                let frame =
                    noir_render::scene_frame_fit(&g.world, [320.0, 180.0], [0; 4], &dir, w / h);
                let [x, y] = noir_render::screen_to_world(&g.world, [320.0, 180.0], size, at);
                // The box of the button is the first of its sprites, and the card is red.
                let on = |s: &noir_render::Sprite| {
                    let [dx, dy] = [x - s.pos[0], y - s.pos[1]];
                    dx >= 0.0 && dy >= 0.0 && dx <= s.size[0] && dy <= s.size[1]
                };
                let red = |s: &&noir_render::Sprite| s.color == [1.0, 0.0, 0.0, 1.0];
                let card = frame.sprites.iter().find(red).unwrap();
                let button = frame.sprites.iter().find(|s| !red(s)).unwrap();
                let e = scene::find(&g.world, "card").unwrap();
                let over = g.world.get::<noir_core::aim::Pointer>(e).unwrap().over;
                assert_eq!(over, on(card), "{size:?} {at:?}");
                found[0] += u32::from(over);
                let e = scene::find(&g.world, "go").unwrap();
                let clicks = |g: &Game| g.world.get::<noir_core::ui::Button>(e).unwrap().clicks;
                let before = clicks(&g);
                g.button("MouseLeft", true);
                assert!(g.step());
                g.button("MouseLeft", false);
                assert!(g.step());
                assert_eq!(clicks(&g) > before, on(button), "{size:?} {at:?}");
                found[1] += u32::from(on(button));
            }
        }
        assert!(found[0] > 4 && found[1] > 4, "{found:?}");
        // A script gives the place in the world.
        let r = g.handle(r#"{"cmd":"pointer","x":700,"y":300}"#);
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(
            g.pending,
            ["pointer:700.00,300.00@160.00,90.00,320.00,180.00"]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rules_know_what_a_named_prefab_has() {
        let dir = std::env::temp_dir().join(format!("noir_named_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
        write(
            "main.scene",
            "noir-scene 1\n[boss]\nPosition\nPrefab file=slime.scene\n[map]\nTilemap file=m.tmx\n",
        );
        write("slime.scene", "noir-scene 1\n[s]\nVelocity\nSlime\n");
        write(
            "m.tmx",
            "<map width=\"1\" height=\"1\" tilewidth=\"8\" tileheight=\"8\"><objectgroup name=\"o\">\
             <object id=\"1\" name=\"pet\" class=\"slime\" x=\"4\" y=\"6\"/></objectgroup></map>",
        );
        let rules =
            "component Slime hp=5\non tick\n  boss.hp -= 1\n  pet.vx = 60\n  pet.hp = boss.hp\n";
        write("main.na", rules);
        let (content, world) = read_scene(&dir, 1).unwrap();
        let mut g = Game::new(content, world, None, &[], 60, &[], false);
        for _ in 0..3 {
            assert!(g.step(), "{:?}", noir_rules::error(&g.world));
        }
        let pet = scene::find(&g.world, "pet").unwrap();
        let at = g.world.get::<noir_core::components::Position>(pet).unwrap();
        assert_eq!((at.x, at.y), (7.0, 6.0));
        // An edited map comes in while the game runs.
        let map = std::fs::read_to_string(dir.join("m.tmx")).unwrap();
        let map = map.replace(
            "</map>",
            "<layer name=\"l\"><data encoding=\"csv\">1</data></layer></map>",
        );
        let set = "<tileset firstgid=\"1\" tilewidth=\"8\" tileheight=\"8\"><tile id=\"0\" class=\"#\"/>\
                   <image source=\"t.png\" width=\"8\" height=\"8\"/></tileset><objectgroup";
        noir_render::write_png(&dir.join("t.png"), 8, 8, &[9; 256]).unwrap();
        assert!(g.reload_if_changed().is_none());
        save_file(&dir, "m.tmx", &map.replace("<objectgroup", set), 5);
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        let map = g.world.entities_with::<noir_core::tilemap::Tilemap>()[0];
        let map = g.world.get::<noir_core::tilemap::Tilemap>(map).unwrap();
        assert_eq!(map.rows, [['#']]);
        write("main.na", &rules.replace("pet.vx", "pet.wx"));
        let e = read_scene(&dir, 1).err().unwrap();
        assert!(e.contains("`pet` has no field `wx`"), "{e}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rules_put_numbers_into_texts() {
        let scene = "bind p2_go space\n[a]\nText text=\"\"\nGun\n[b]\nText text=\"\"\n";
        let rules = r#"component Gun shots=2.5 k:whole=7 name="Ann \"A\"" full=true

fn named(name, n)
  return "<" + name + text(n) + ">"

fn typed(i: int, x: number) -> text
  return f"{i} {i / 2} {x}"

on tick
  let g = a
  a.Text.text = f"{g.shots} {g.k} {g.name} {g.full} {{x}} {named("q", 0.1 + 0.2)} {typed(3, 2.5)}"
  b.Text.text = "A\nB\\ "
  b.Text.text += f"{text(65.004, 0)} {text(-0.001)} {text(2, 1)} {text(-12.25, 1)} {text(1 / 3, 9)}"
  b.Text.text += f" {16777216 * 4} {20000000000 * 20000000000} {text(-2.999)} {0.00001} {1 / 0} {f"{1}"}"
  if pressed(f"p{1 + 1}_go")
    b.Text.text = "GO"
"#;
        let (dir, mut g) = noira("texts", scene, rules);
        let text = |g: &Game, id| {
            let e = noir_core::scene::find(&g.world, id).unwrap();
            let t = g.world.get::<noir_core::components::Text>(e).unwrap();
            t.text.to_string()
        };
        assert!(g.step());
        assert_eq!(text(&g, "a"), "2.5 7 Ann \"A\" true {x} <q0.3> 3 1.5 2.5");
        assert_eq!(
            text(&g, "b"),
            "A\nB\\ 65 0 2.0 -12.3 0.333333 67108864 400000008016350940000 -3 0 inf 1"
        );
        g.button("Space", true);
        assert!(g.step());
        assert_eq!(text(&g, "b"), "GO");
        // The texts of an event are gone after it, so a long game needs no more memory.
        for _ in 0..3000 {
            assert!(g.step());
        }
        assert_eq!(text(&g, "a"), "2.5 7 Ann \"A\" true {x} <q0.3> 3 1.5 2.5");
        assert_eq!(noir_rules::error(&g.world), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_3d_game_that_is_over_stands_still_until_the_next_round() {
        let world = "gravity 0 -9\nbind fire Space\nbind up W\n[cam]\nCamera3d x=0 y=5 z=20\n[floor]\nTransform y=-1\n\
             Body kind=fixed\nCollider3d w=40 h=2 d=40\n[me]\nTransform y=1 x=5\nBody kind=kinematic\n\
             Collider3d shape=capsule r=0.3 h=1.6\nWalker\nTouches\n[pad]\nTransform x=5 y=1\nBody kind=fixed\nCollider3d w=6 h=3 d=60 sensor=true\n[lives]\nText text=\"\"\nCounter\n[ball]\nTransform y=6\nBody\nCollider3d shape=ball r=0.5\n\
             Velocity3d x=3\n[plain]\nTransform y=9 x=-6\nBody\nCollider3d\n[banner]\nPosition\nText text=\"\"\n";
        let rules = "component Seen over=false rounds=0\non tick\n  if me.Touches.thing\n    add(lives, -1)\n  banner.Seen.over = over()\n  if frame() == 20\n    \
             stop(banner, \"GAME OVER\")\n    banner.Seen.over = over()\n  if over() and play_again()\n    \
             banner.Seen.rounds += 1\n    banner.Seen.over = over()\n    ball.Velocity3d.x = -3\n";
        for again in [true, false] {
            let more = if again {
                "Seen\n[again]\nPosition\nText text=\"\"\nAgain wait=5\n"
            } else {
                "Seen\n[again]\nPosition\nText text=\"\"\n"
            };
            let rules = if again {
                rules.to_string()
            } else {
                rules.replace("over() and play_again()", "false")
            };
            let (dir, mut g) = noira(&format!("over_{again}"), &format!("{world}{more}"), &rules);
            let state = |g: &Game| {
                let at = |id| {
                    let e = noir_core::scene::find(&g.world, id).unwrap();
                    let t = g.world.get::<noir_core::space::Transform>(e).unwrap();
                    [t.x, t.y, t.z]
                };
                [at("me"), at("ball"), at("plain")]
            };
            g.button("W", true);
            for _ in 0..20 {
                assert!(g.step());
            }
            let before = state(&g);
            assert!(!noir_physics::arcade::over(&g.world));
            for _ in 0..30 {
                assert!(g.step());
            }
            assert!(noir_physics::arcade::over(&g.world));
            assert_eq!(noir_rules::error(&g.world), None);
            let after = state(&g);
            assert_eq!(after, before);
            let touches = |g: &Game| {
                let me = noir_core::scene::find(&g.world, "me").unwrap();
                let lives = noir_core::scene::find(&g.world, "lives").unwrap();
                (
                    g.world
                        .get::<noir_physics::touches::Touches>(me)
                        .unwrap()
                        .thing,
                    f64::from(
                        g.world
                            .get::<noir_physics::arcade::Counter>(lives)
                            .unwrap()
                            .value,
                    ),
                )
            };
            assert_eq!(
                touches(&g),
                (None, -20.0),
                "one for each frame before the end"
            );
            if !again {
                // Nothing starts another round, so it stays that way.
                std::fs::remove_dir_all(dir).unwrap();
                continue;
            }
            g.button("Space", true);
            for _ in 0..30 {
                assert!(g.step());
            }
            assert!(!noir_physics::arcade::over(&g.world));
            let later = state(&g);
            assert!(later[0][2] < after[0][2] - 1.0, "it walks: {later:?}");
            assert!(
                later[1][0] < after[1][0] - 1.0 && later[2][1] < after[2][1],
                "{later:?}"
            );
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn rules_switch_the_parts_of_a_menu() {
        // As in the guide.
        let scene = "[sure]\nPosition x=50 y=50\nButton text=YES hidden=true\n\
             [resume]\nPosition x=50 y=20\nButton\n[erase]\nPosition x=50 y=80\nButton\n\
             [best]\nText text=B\nCounter value=7\n";
        let rules = "on tick\n  if erase.pressed\n    sure.hidden = false\n    sure.focus = true\n  if sure.pressed\n    \
             best.Counter.value = 0\n    sure.hidden = true\n  resume.off = best.Counter.value == 0\n";
        let (dir, mut g) = noira("menu_switches", scene, rules);
        assert_eq!(g.handle(r#"{"cmd":"pause"}"#)["ok"], true);
        let button = |g: &Game, id| {
            let e = noir_core::scene::find(&g.world, id).unwrap();
            let b = g.world.get::<noir_core::ui::Button>(e).unwrap();
            (b.focus, b.off, b.hidden, b.clicks)
        };
        let mut press = |key: &str| {
            for req in [
                format!(r#"{{"cmd":"press","key":"{key}"}}"#),
                r#"{"cmd":"step","frames":3}"#.into(),
            ] {
                let reply = g.handle(&req);
                assert_eq!(reply["ok"], true, "{reply}");
            }
            assert_eq!(noir_rules::error(&g.world), None);
            ["sure", "resume", "erase"].map(|id| button(&g, id))
        };
        let (shown, gone) = ((false, false, false, 0), (false, false, true, 0));
        assert_eq!(press("Up"), [gone, (true, false, false, 0), shown]);
        assert_eq!(press("Down"), [gone, shown, (true, false, false, 0)]);
        let asked = press("Enter");
        assert_eq!(
            asked,
            [(true, false, false, 0), shown, (false, false, false, 1)]
        );
        // The next one that isn't off gets the focus.
        let erased = press("Enter");
        assert_eq!(
            erased,
            [
                (false, false, true, 1),
                (false, true, false, 0),
                (true, false, false, 1)
            ]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rules_ask_whether_two_things_touch() {
        let flat = "gravity 0 600\n[ground]\nPosition x=50 y=50\nBody kind=fixed\nCollider w=200 h=10\n\
             [hero]\nPosition x=10 y=30\nVelocity\nBody fixed_rotation=true\nCollider w=8 h=8 friction=0\n\
             [coin]\nPosition x=40 y=40\nBody kind=fixed\nCollider w=8 h=8 sensor=true\n[seen]\nSeen\n";
        let deep = "[ground]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=20 h=1 d=20\n\
             [hero]\nTransform y=2 x=-3\nVelocity3d\nBody\nCollider3d friction=0\n\
             [coin]\nTransform y=0.5\nBody kind=fixed\nCollider3d shape=ball r=0.4 sensor=true\n[seen]\nSeen\n";
        for (name, scene, push) in [
            ("flat", flat, "hero.vx = 60"),
            ("deep", deep, "hero.Velocity3d.x = 3"),
        ] {
            let rules = format!(
                "component Seen ground=0 coin=0\non tick\n  {push}\n  if touches(hero, ground)\n    seen.ground += 1\n  if touches(coin, hero)\n    seen.coin += 1\n"
            );
            let (dir, mut g) = noira(&format!("touches_{name}"), scene, &rules);
            for _ in 0..120 {
                assert!(g.step());
            }
            assert_eq!(noir_rules::error(&g.world), None);
            let seen = |field| {
                let e = noir_core::scene::find(&g.world, "seen").unwrap();
                let place = g.world.declared_place("Seen").unwrap();
                let value = g
                    .world
                    .declared_value(place, e, usize::from(field == "coin"));
                value.unwrap().text().parse::<f32>().unwrap()
            };
            let (ground, coin) = (seen("ground"), seen("coin"));
            assert!((60.0..115.0).contains(&ground), "{name}: {ground}");
            assert!((10.0..50.0).contains(&coin), "{name}: {coin}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_2d_body_stands_still_while_a_game_is_over() {
        let scene = "gravity 0 600\nbind fire Space\n[hero]\nPosition y=10\nBody\nCollider w=8 h=8\nTouches\n\
             [ball]\nPosition x=50\nVelocity x=40 y=-90\nBody\nCollider w=8 h=8\n\
             [lift]\nPosition x=90 y=100\nVelocity\nBody kind=kinematic\nCollider w=50 h=6\nTween x=60 seconds=2 back=true repeat=true\n\
             [title]\nPosition\nText text=\"\"\nTween x=60 seconds=1\n[banner]\nPosition\nText text=\"\"\nAgain wait=5\n";
        let rules = "on tick\n  if frame() == 20\n    stop(banner, \"GAME OVER\")\n  if over() and play_again()\n    ball.vx = 40\n";
        let (dir, mut g) = noira("over_2d", scene, rules);
        let at = |g: &Game, id| {
            let e = noir_core::scene::find(&g.world, id).unwrap();
            let p = g.world.get::<noir_core::components::Position>(e).unwrap();
            [p.x, p.y]
        };
        let all = |g: &Game| [at(g, "hero"), at(g, "ball"), at(g, "lift")];
        for _ in 0..20 {
            assert!(g.step());
        }
        let (before, title) = (all(&g), at(&g, "title"));
        for _ in 0..200 {
            assert!(g.step());
        }
        assert_eq!(noir_rules::error(&g.world), None);
        assert_eq!(all(&g), before);
        assert!(at(&g, "title")[0] > title[0] + 10.0, "a text still slides");
        g.button("Space", true);
        for _ in 0..10 {
            assert!(g.step());
        }
        let after = all(&g);
        assert!(
            after[0][1] > before[0][1] + 5.0,
            "it falls again: {after:?}"
        );
        assert!(after[1][0] > before[1][0] + 5.0, "{after:?}");
        let moved = after[2][0] - before[2][0];
        assert!(
            (0.1..10.0).contains(&moved),
            "the lift goes on from there: {moved}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn timers_wait_while_a_game_is_over() {
        // The wave comes in the frame that ends the game, so its `done` must not stay true.
        let scene = "bind fire Space\n[wave]\nTimer seconds=0.1 repeat=true\n[clock]\nTimer seconds=0.1 repeat=true\nAlways\n\
             Ticks\n[banner]\nPosition\nText text=\"\"\n[again]\nPosition\nText text=\"\"\nAgain wait=5\n";
        let rules = "component Ticks\ncomponent Enemy\non tick\n  if wave.Timer.done\n    spawn\n      Enemy\n    \
             if count(all Enemy) == 3\n      stop(banner, \"GAME OVER\")\n  if clock.Timer.done\n    spawn\n      Ticks\n  \
             if over() and play_again()\n    clear(all Enemy)\n";
        for waits in [true, false] {
            let scene = match waits {
                true => scene.to_string(),
                false => scene.replace("Again wait=5\n", ""),
            };
            let rules = match waits {
                true => rules.to_string(),
                false => rules.replace("over() and play_again()", "false"),
            };
            let (dir, mut g) = noira(&format!("timers_{waits}"), &scene, &rules);
            let count = |g: &Game, name: &str| {
                let dump = g.world.dump();
                dump.lines().filter(|l| l.trim() == name).count()
            };
            for _ in 0..60 {
                assert!(g.step());
            }
            assert_eq!(noir_rules::error(&g.world), None);
            assert_eq!(count(&g, "Enemy Enemy"), 3);
            assert!(noir_core::time::over(&g.world));
            assert!(count(&g, "Ticks Ticks") > 8, "one with an Always goes on");
            g.button("Space", true);
            for _ in 0..13 {
                assert!(g.step());
            }
            if waits {
                assert!(!noir_physics::arcade::over(&g.world));
                assert!((1..3).contains(&count(&g, "Enemy Enemy")), "it goes on");
            } else {
                assert_eq!(count(&g, "Enemy Enemy"), 3, "nothing starts another round");
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_noira_game_goes_on_through_edits_and_mistakes() {
        let scene = "[a]\nPosition\n[score]\nText text=\"\"\nCounter\n";
        let rules = "component Walk step=1\non start\n  spawn\n    Walk\non tick\n  for w in all Walk\n    a.x += w.step\n  add(score, 1)\n";
        let (dir, mut g) = noira("edit", scene, rules);
        let x = |g: &Game| {
            let a = noir_core::scene::find(&g.world, "a").unwrap();
            g.world.get::<Position>(a).unwrap().x
        };
        for _ in 0..10 {
            assert!(g.step());
        }
        assert_eq!(x(&g), 10.0);

        // The new step reaches what was spawned, and nothing starts over.
        save_rules(&dir, &rules.replace("step=1", "step=5"), 1);
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        assert!(g.step());
        assert_eq!((x(&g), g.world.frame()), (15.0, 11));

        // A mistake the checker finds leaves the game as it was.
        save_rules(&dir, &rules.replace("w.step", "w.stop"), 2);
        let e = g.reload_if_changed().unwrap().unwrap_err();
        assert!(
            e.contains("main.na:7:") && e.contains("Did you mean `step`"),
            "{e}"
        );
        assert!(g.step());
        assert_eq!(x(&g), 20.0);

        // One that shows during play undoes its event and stops the game until a fix.
        save_rules(&dir, &format!("{rules}  let l = [1]\n  a.x = l[3]\n"), 3);
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        g.step();
        let e = noir_rules::error(&g.world).unwrap();
        assert!(e.starts_with("main.na:10:"), "{e}");
        assert_eq!((x(&g), g.step()), (20.0, false));
        assert!(g.handle(r#"{"cmd":"state"}"#)["rules_error"].is_string());
        save_rules(&dir, rules, 4);
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        assert!(g.step());
        assert_eq!(x(&g), 21.0);
        assert!(g.into_session().edited);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_noira_game_goes_on_when_a_library_changes() {
        let scene = "[a]\nPosition\nWalk\n[score]\nText text=\"\"\nCounter\n";
        let (dir, mut g) = noira("libraries", scene, "component Walk\n");
        let x = |g: &Game| {
            let a = noir_core::scene::find(&g.world, "a").unwrap();
            g.world.get::<Position>(a).unwrap().x
        };
        let walk = "use noirengine\ncomponent Pace step=1\nfn go(w)\n  w.x += 1\n";
        let main = "use walk\nuse score\nuse noirengine\ncomponent Walk\non tick\n  for w in all Walk\n    walk.go(w)\n  scored()\n";
        save_file(&dir, "libraries/walk.na", walk, 1);
        save_file(&dir, "main.na", main, 1);
        // One file is still missing, and the game waits for it.
        let e = g.reload_if_changed().unwrap().unwrap_err();
        assert!(e.contains("main.na:2:") && e.contains("score.na"), "{e}");
        save_file(&dir, "score.na", "fn scored()\n  add(score, 1)\n", 1);
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        assert!(g.step());
        assert_eq!(x(&g), 1.0);

        // A mistake in the library, and a fix.
        save_file(&dir, "libraries/walk.na", &walk.replace("w.x", "w.y.z"), 2);
        let e = g.reload_if_changed().unwrap().unwrap_err();
        assert!(e.contains("libraries/walk.na:4:"), "{e}");
        save_file(&dir, "libraries/walk.na", &walk.replace("+= 1", "+= 5"), 3);
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        assert!(g.step());
        assert_eq!(x(&g), 6.0);

        // One that only shows during play, in the third file.
        save_file(
            &dir,
            "score.na",
            "fn scored()\n  let l = [1]\n  a.x = l[3]\n",
            4,
        );
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        g.step();
        let e = noir_rules::error(&g.world).unwrap();
        assert!(e.starts_with("score.na:3:"), "{e}");
        // And one in something that only the engine knows.
        let bad = "fn scored()\n  spawn\n    Position\n    Collider w=0 - 1 h=1\n";
        save_file(&dir, "score.na", bad, 5);
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        g.step();
        let e = noir_rules::error(&g.world).unwrap();
        assert!(e.starts_with("score.na:2:"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// After an edit there can be things with parts that the new rules never
    /// put together. The checker can't know that those move, so a search has
    /// to notice it while it runs.
    #[test]
    fn a_search_notices_what_moves_after_an_edit() {
        let scene = "[player]\nPosition\n[log]\nLog\n";
        let parts = "component A n=0\ncomponent B m=0\ncomponent Log said=0\n";
        let spawn = "on start\n  for i in 0..9\n    spawn\n      Position x=[1, 90, 2, 90, 3, 90, 90, 90, 4][i]\n      A n=i\n";
        let (dir, mut g) = noira("moves", scene, &format!("{parts}{spawn}      B m=i\n"));
        assert!(g.step());
        let search = "on tick\n  log.said = 0\n  for a in all A near player within 10\n    log.said = log.said * 10 + a.n\n    for b in all B\n      if a.n == 2 and b.m == 6\n        b.x = 5\n      if a.n == 2 and b.m == 4\n        b.x = 90\n";
        save_rules(&dir, &format!("{parts}{spawn}{search}"), 1);
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        assert!(g.step());
        let r = g.handle(r#"{"cmd":"query","component":"Log"}"#);
        // 4 is gone before its turn, and 6 has come in.
        assert_eq!(r["entities"][0]["said"], 268.0, "{r}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_gravity_line_works_in_a_running_game() {
        use noir_core::scene::SceneGravity;
        let (dir, mut g) = noira("gravity", "[a]\nPosition\n", "on tick\n  a.x += 1\n");
        let gravity = |g: &Game| g.world.resource::<SceneGravity>().and_then(|g| g.0);
        assert_eq!(gravity(&g), None);
        let file = dir.join("main.scene");
        std::fs::write(&file, "noir-scene 1\ngravity 0 50\n[a]\nPosition\n").unwrap();
        let f = std::fs::File::options().write(true).open(&file).unwrap();
        let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        f.set_modified(time).unwrap();
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        assert_eq!(gravity(&g), Some([0.0, 50.0]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_for_an_older_noira_is_brought_up_to_date() {
        let (dir, _) = noira("older", "[a]\nPosition\n", "on tick\n  a.x += 1\n");
        let read = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
        // A line that says how, and nothing changes.
        std::fs::remove_file(dir.join("main.na")).unwrap();
        let old = "noira 1\n\nuse steps\non tick\n  a.x += half(5)\n";
        std::fs::write(dir.join("main.noi"), old).unwrap();
        let steps = "noira 2\nfn half(n: int) -> int\n  return n / 2\n";
        std::fs::write(dir.join("steps.noira"), steps).unwrap();
        let e = read_scene(&dir, 1).err().unwrap();
        assert!(e.contains("main.noi` is for an older NoirEngine"), "{e}");
        assert!(e.contains("noir fix"), "{e}");
        assert_eq!(
            (read("main.noi").as_str(), read("steps.noira").as_str()),
            (old, steps)
        );

        let said = fix(&dir).unwrap();
        assert!(said.contains("return n // 2"), "{said}");
        assert_eq!(read("main.na"), "use steps\non tick\n  a.x += half(5)\n");
        assert_eq!(
            read("steps.na"),
            "fn half(n: int) -> int\n  return n // 2\n"
        );
        assert!(!dir.join("main.noi").exists() && !dir.join("steps.noira").exists());
        let (content, world) = read_scene(&dir, 1).unwrap();
        let mut g = Game::new(content, world, None, &[], 60, &[], false);
        assert!(g.step());
        let a = noir_core::scene::find(&g.world, "a").unwrap();
        assert_eq!(g.world.get::<Position>(a).unwrap().x, 2.0);

        // The file has a right name already, and only the line is old.
        std::fs::write(dir.join("main.na"), old).unwrap();
        let e = read_scene(&dir, 1).err().unwrap();
        assert!(
            e.starts_with("main.na:1:1: this file is for an older Noira."),
            "{e}"
        );
        fix(&dir).unwrap();
        // A second time there is nothing to do.
        let before = read("main.na");
        fix(&dir).unwrap();
        assert_eq!(read("main.na"), before);

        // With a mistake in them, all files stay as they are.
        std::fs::write(dir.join("main.na"), "noira 1\non tick\n  b.x = 1\n").unwrap();
        let e = fix(&dir).unwrap_err();
        assert!(e.starts_with("main.na:3:"), "{e}");
        assert!(read("main.na").starts_with("noira 1\n"));

        // Libraries for games too, and those for programs are left for `noira fix`.
        std::fs::create_dir(dir.join("libraries")).unwrap();
        let main = "use patrol\nuse pace\nuse shared\non tick\n  a.x += pace.twice(1)\n";
        std::fs::write(dir.join("main.na"), main).unwrap();
        let patrol = "component Patrol at=1\nfn part(n: int) -> int\n  return n / 2\n";
        std::fs::write(
            dir.join("libraries/patrol.noi"),
            format!("noira 2\n{patrol}"),
        )
        .unwrap();
        let pace = "fn twice(x)\n  return x * 2\n";
        std::fs::write(dir.join("libraries/pace.na"), format!("noira 2\n{pace}")).unwrap();
        let shared = "noira 2\nfn three(from: number, to: number) -> number\n  return 3.0\n";
        std::fs::write(dir.join("libraries/shared.na"), shared).unwrap();
        let e = read_scene(&dir, 1).err().unwrap();
        assert!(e.contains("libraries/pace.na:1:1:"), "{e}");
        assert!(e.contains("`noir fix GAME`"), "{e}");
        fix(&dir).unwrap();
        assert_eq!(read("libraries/patrol.na"), patrol.replace('/', "//"));
        assert!(!dir.join("libraries/patrol.noi").exists());
        assert_eq!(read("libraries/pace.na"), pace);
        assert_eq!(read("libraries/shared.na"), shared);
        let e = read_scene(&dir, 1).err().unwrap();
        assert!(e.starts_with("libraries/shared.na:1:1:"), "{e}");
        assert!(e.contains("`noira fix`") && e.lines().count() == 1, "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rules_play_in_a_scene_with_very_many_things() {
        let dir = std::env::temp_dir().join(format!("noir-many-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut scene = String::from("noir-scene 1\n");
        for i in 0..20_000 {
            scene += &format!("[crate{i}]\nPosition x={}\n", i % 300);
        }
        scene += "[hero]\nPosition y=5\n[lamp]\nPosition\nLit\n";
        std::fs::write(dir.join("main.scene"), scene).unwrap();
        let rules = "component Lit\non tick\n  hero.x = count(all Position)\n  crate15000.y = 7\n  for l in all Lit\n    l.x = distance(hero, crate15000)\n";
        let play = |rules: &str| {
            std::fs::write(dir.join("main.na"), rules).unwrap();
            read_scene(&dir, 1)
        };
        let start = std::time::Instant::now();
        let (content, world) = play(rules).unwrap();
        // It took minutes when the compiler got all the names.
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
        let mut g = Game::new(content, world, None, &[], 60, &[], false);
        g.step();
        let at = |id: &str| {
            *g.world
                .get::<Position>(scene::find(&g.world, id).unwrap())
                .unwrap()
        };
        assert_eq!((at("hero").x, at("crate15000").y), (20_002.0, 7.0));
        assert_eq!(at("lamp").x, 20_002.0f32.hypot(2.0));
        let e = play("on tick\n  crate99999.x = 1\n").err().unwrap();
        assert!(e.contains("there is no `crate99999`"), "{e}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn noira_rules_switch_levels_and_spawn_prefabs() {
        let scene = "[game]\nLevels\nKeep\n[hero]\nPosition\n";
        let slime = "noir-scene 1\n[slime]\nPosition\nVelocity x=60\nSlime hp=9\n[hat]\nParent of=slime y=-5\n";
        let two = "noir-scene 1\n[boss]\nPosition x=100 y=50\nPrefab file=slime.scene\n";
        let start = "component Slime hp=1\non tick\n  if frame() == 3\n    spawn\n      Position x=7\n      Prefab file=\"slime.scene\"\n  for s in all Slime\n    s.hp -= 1\n";
        let next = |file: &str| format!("  if frame() == 9\n    game.Levels.next = \"{file}\"\n");
        let dir = std::env::temp_dir().join(format!("noir-prefabs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let play_all = |rules: &str, more: &str, two: &str| -> Result<Game<'static>, String> {
            for (file, text) in [
                (
                    "main.scene",
                    format!("noir-scene 1\n{scene}{more}").as_str(),
                ),
                ("slime.scene", slime),
                ("levels/two.scene", two),
                ("main.na", rules),
            ] {
                std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
                std::fs::write(dir.join(file), text).unwrap();
            }
            let (content, world) = read_scene(&dir, 1)?;
            let mut g = Game::new(content, world, None, &[], 60, &[], false);
            for _ in 0..12 {
                g.step();
            }
            Ok(g)
        };
        let play = |rules: &str, two: &str| play_all(rules, "", two);
        let slimes = |g: &Game| {
            let world = &g.world;
            let parents = world.query::<noir_core::attach::Parent>();
            let at = |id: &str| world.get::<Position>(scene::find(world, id)?).copied();
            let of = parents.first().map(|(_, p)| p.of.clone());
            (parents.len(), of.clone(), of.and_then(|id| at(&id)))
        };
        let g = play(start, two).unwrap();
        let (hats, _, at) = slimes(&g);
        assert_eq!((hats, at.unwrap().x), (1, 7.0 + 9.0));
        let rules = start.to_string() + &next("levels/two.scene");
        let g = play(&rules, two).unwrap();
        let (hats, of, at) = slimes(&g);
        assert_eq!(
            (hats, of.as_deref(), at.unwrap().y),
            (1, Some("boss"), 50.0)
        );

        // A level without something that the rules use by its id: the message says which one, also
        // when others are missing too.
        let lost = "component Slime hp=1\non tick\n  if frame() == 1\n    game.Levels.next = \"levels/two.scene\"\n  if frame() == 0\n    other.x = 1\n  hero.x += 1\n";
        std::fs::write(dir.join("levels/none.scene"), "noir-scene 1\n").unwrap();
        let lost = lost.replace("levels/two", "levels/none");
        let g = play_all(&lost, "[other]\nPosition\n", two).unwrap();
        let e = noir_rules::error(&g.world).unwrap();
        assert!(
            e.starts_with("main.na:7:") && e.contains("no `[hero]`") && !e.contains("other"),
            "{e}"
        );

        // What has a component only from its prefab still has its own place.
        let bare = "noir-scene 1\n[rock]\nRock\n";
        std::fs::write(dir.join("bare.scene"), bare).unwrap();
        let two = "noir-scene 1\n[small]\nTransform y=2\nPrefab file=bare.scene\n";
        let by_prefab = "component Slime hp=1\ncomponent Rock\nfn near(thing)\n  for r in all Rock\n    if distance(r, thing) < 1\n      return true\n  return false\non tick\n  for r in all Rock\n    r.Transform.y = 0\n    if near(r)\n      r.Transform.x = 1\n";
        assert_eq!(play(by_prefab, two).err(), None);
        // A level with a broken prefab inside is a mistake of the game, too.
        std::fs::write(dir.join("bare.scene"), "noir-scene 1\n[rock]\nRock x=oh\n").unwrap();
        let next_two = by_prefab.to_string()
            + "  if frame() == 9\n    game.Levels.next = \"levels/two.scene\"\n";
        let e = play(&next_two, two).err().unwrap();
        assert!(
            e.contains("in `levels/two.scene`, in `bare.scene`, line 3"),
            "{e}"
        );
        let two = "noir-scene 1\n[boss]\nPosition x=100 y=50\nPrefab file=slime.scene\n";

        // Mistakes show before anyone plays.
        let e = play(&(start.to_string() + &next("levels/tow.scene")), two)
            .err()
            .unwrap();
        assert!(
            e.contains("main.na:10:24") && e.contains("levels/tow.scene"),
            "{e}"
        );
        let e = play(&rules, "noir-scene 1\n[a]\nPosition x=oh\n")
            .err()
            .unwrap();
        assert!(e.contains("main.na:10:24") && e.contains("line 3"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn noira_rules_count_past_what_an_f32_holds() {
        let scene = "[a]\nPosition\n[score]\nText text=\"\"\nCounter value=16777215 end_at=16777300 end_text=WON\n";
        let rules = "on tick\n  add(score, 1)\n";
        let (dir, mut g) = noira("count", scene, rules);
        let text = |g: &Game| {
            let e = noir_core::scene::find(&g.world, "score").unwrap();
            let text = &g.world.get::<noir_core::components::Text>(e).unwrap().text;
            text.clone()
        };
        for shown in ["16777216", "16777217", "16777218"] {
            assert!(g.step());
            assert_eq!(text(&g), shown);
        }
        // An edit keeps the exact number, and so does an event that is undone.
        let broken = format!("{rules}  let l = [1]\n  a.x = l[3]\n");
        for (edit, second, shown) in [
            (format!("{rules}  add(score, 1)\n"), 1, "16777220"),
            (rules.into(), 2, "16777221"),
            (broken, 3, "16777221"),
            (rules.into(), 4, "16777222"),
        ] {
            save_rules(&dir, &edit, second);
            assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
            g.step();
            assert_eq!(text(&g), shown, "{edit}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_counter_shows_the_same_from_rules_and_from_the_engine() {
        let scene = "[score]\nPosition\nText text=\"\"\nCounter label=\"S \"\n[n]\nPosition\n";
        let rules = "on tick\n  set(score, n.x)\n";
        let (dir, mut g) = noira("counter_text", scene, rules);
        let own = |w: &World, id| noir_core::scene::find(w, id).unwrap();
        let mut rng = noir_core::Rng::new(9);
        for i in 0..2_000 {
            let bits = rng.next_u32();
            let v = match i % 4 {
                0 => f32::from_bits(bits),
                1 => (bits % 2_000) as f32 / 200.0 - 5.0,
                2 => (bits % 100_000) as f32 * 0.005,
                _ => bits as f32 / 1_000.0,
            };
            if v.is_nan() {
                continue;
            }
            let e = own(&g.world, "n");
            g.world
                .get_mut::<noir_core::components::Position>(e)
                .unwrap()
                .x = v;
            assert!(g.step());
            let e = own(&g.world, "score");
            assert_eq!(noir_rules::error(&g.world), None);
            let said = g
                .world
                .get::<noir_core::components::Text>(e)
                .unwrap()
                .text
                .clone();
            let right = format!("S {}", noir_core::Amount::from(v).short());
            assert_eq!(said, right, "{v:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rules_can_make_very_many_things_at_once() {
        // Each `Layer` goes to the engine one by one, unlike a `Position`.
        let rules = "component Leaf n=0\non start\n  for i in 0..180000\n    spawn\n      Position x=i y=2\n      \
                     Layer order=3 ysort=true\n      Always\n      Leaf\n";
        let (dir, mut g) = noira("very_many", "[a]\nPosition\n", rules);
        assert!(g.step());
        assert_eq!(noir_rules::error(&g.world), None);
        let leaves = g.world.entities_with::<noir_core::components::Layer>();
        assert_eq!(leaves.len(), 180_000);
        let last = g.world.get::<noir_core::components::Layer>(leaves[179_999]);
        assert!(last.is_some_and(|l| l.order == 3.0 && l.ysort));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn noira_rules_use_physics_and_other_engine_components() {
        let scene = "[floor]\nPosition x=50 y=100\nBody kind=fixed\nCollider w=100 h=10\n[fire]\nPosition\nEmitter\n";
        let rules = "component Crate n=0\non start\n  spawn\n    Position x=50 y=10\n    Body\n    Collider shape=\"ball\" r=5\n    Crate\n  fire.on = false\non late\n  for c in all Crate\n    if c.y > 85\n      c.n = 1\n";
        let (dir, mut g) = noira("physics", scene, rules);
        for _ in 0..240 {
            assert!(g.step());
        }
        let r = g.handle(r#"{"cmd":"query","component":"Crate"}"#);
        assert_eq!(r["entities"][0]["n"], 1.0, "{r}");
        let r = g.handle(r#"{"cmd":"query","component":"Emitter"}"#);
        assert_eq!(r["entities"][0]["on"], false, "{r}");

        // A value the engine refuses is a mistake at its line.
        save_rules(&dir, &rules.replace("c.n = 1", "c.r = -1"), 1);
        assert!(matches!(g.reload_if_changed(), Some(Ok(_))));
        g.step();
        let e = noir_rules::error(&g.world).unwrap_or("none");
        assert!(e.starts_with("main.na:12:") && e.contains("above 0"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
