//! Rules that Noira's own compiler made into a library, on NoirEngine's world.
//!
//! An event takes what the rules use out of the world, hands it over in lists, and puts back what changed. The library
//! never calls anything here. After a mistake nothing goes back, so the event leaves no trace.

use std::collections::HashMap;
use std::mem::offset_of;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
use std::rc::Rc;

use noir_core::components::{Angle, Name, Position, Sprite, Text, Velocity};
use noir_core::fields::{Column, FieldData, Schema};
use noir_core::input::Input;
use noir_core::levels;
use noir_core::scene::{ByName, Registry, find};
use noir_core::space::Transform;
use noir_core::storage::Rows;
use noir_core::time::Over;
use noir_core::{Amount, Component, Entity, Rng, Slots, World};
use noir_physics::arcade::{self, Again, Clamp, Counter};
use noir_physics::space3d::Velocity3d;
use noir_physics::touches::Touches;

use crate::grids::Grids;
use crate::{Event, system};

/// What `inside.na` says is in the table. Noira's addresses have 64 bits everywhere, also on the web.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Table {
    memory: u64,
    memory_end: u64,
    stack: u64,
    frame: i64,
    random: u64,
    pub(crate) message: u64,
    lists: u64,
    about: u64,
}

/// A list of Noira's. `at` is where its items are.
#[repr(C)]
pub(crate) struct List {
    count: u64,
    room: u64,
    at: u64,
}
impl List {
    pub(crate) fn new(count: usize, room: usize, at: usize) -> List {
        List {
            count: count as u64,
            room: room as u64,
            at: at as u64,
        }
    }
}

/// Memory that is lent to the library, with room for more than is in it.
#[derive(Default)]
struct Lent<T> {
    items: Vec<T>,
}
impl<T: Copy + Default> Lent<T> {
    fn fit(&mut self, count: usize) {
        // The rules can make this many things before the library needs memory of its own.
        let room = count + count / 2 + 1024;
        if self.items.len() < count + 64 {
            self.items.resize(room, T::default());
        }
    }
    fn lend(&mut self, list: *mut List, count: usize) {
        // SAFETY: `list` is one of the lists that the library named, which stay where they are.
        unsafe { *list = List::new(count, self.items.len(), self.items.as_mut_ptr() as usize) }
    }
}

/// What the library has in a list now.
pub(crate) fn items<'a, T>(list: *const List) -> &'a mut [T] {
    // SAFETY: the library keeps its lists right, and nobody else uses this one while the engine reads it.
    unsafe { std::slice::from_raw_parts_mut((*list).at as usize as *mut T, (*list).count as usize) }
}

/// The bytes of a text of Noira's.
pub(crate) fn text_at(at: u64) -> String {
    let at = at as usize;
    // SAFETY: a text is its length and then its bytes.
    let bytes = unsafe {
        let count = *(at as *const u64) as usize;
        std::slice::from_raw_parts((at + 8) as *const u8, count)
    };
    String::from_utf8_lossy(bytes).into_owned()
}

/// Texts of the engine as Noira has them, for one event.
#[derive(Default)]
pub(crate) struct Texts(Vec<Box<[u64]>>);
impl Texts {
    pub(crate) fn add(&mut self, text: &str) -> u64 {
        let mut words = vec![0u64; 1 + text.len().div_ceil(8)].into_boxed_slice();
        words[0] = text.len() as u64;
        // SAFETY: there is room for the bytes after the first word.
        unsafe {
            std::ptr::copy_nonoverlapping(
                text.as_ptr(),
                words.as_mut_ptr().add(1).cast(),
                text.len(),
            )
        }
        self.0.push(words);
        self.0.last().unwrap().as_ptr() as usize as u64
    }
}

/// How the engine keeps a field, and where that is in its struct.
#[derive(Clone, Copy)]
enum Kind {
    Number(usize),
    Whole(usize),
    Amount(usize),
    /// The same field once more, with all its digits.
    Exact(usize),
    Color(usize),
    Text(usize),
}

/// The rows of one of the engine's own components while the rules have them.
trait Part {
    fn take(&mut self, world: &mut World);
    fn put(&mut self, world: &mut World);
    fn has(&mut self) -> &mut Vec<u64>;
    /// Where the first row is, how large one is, and how many there are.
    fn rows(&mut self) -> (*mut u8, usize, usize);
    fn grow(&mut self, words: usize);
}
struct Own<T>(Rows<T>);
impl<T: Component> Part for Own<T> {
    fn take(&mut self, world: &mut World) {
        self.0 = world.take_rows();
    }
    fn put(&mut self, world: &mut World) {
        world.put_rows(std::mem::take(&mut self.0));
    }
    fn has(&mut self) -> &mut Vec<u64> {
        &mut self.0.has
    }
    fn rows(&mut self) -> (*mut u8, usize, usize) {
        (
            self.0.data.as_mut_ptr().cast(),
            size_of::<T>(),
            self.0.data.len(),
        )
    }
    fn grow(&mut self, words: usize) {
        if self.0.has.len() < words {
            self.0.has.resize(words, 0);
            self.0
                .data
                .resize_with(words * 64, || T::blank().expect("it has one"));
        }
    }
}

fn own<T: Component>() -> Box<dyn Part> {
    Box::new(Own::<T>(Rows::default()))
}

/// The engine's own components that rules can use.
fn own_part(name: &str) -> Option<Box<dyn Part>> {
    Some(match name {
        "Position" => own::<Position>(),
        "Velocity" => own::<Velocity>(),
        "Sprite" => own::<Sprite>(),
        "Text" => own::<Text>(),
        "Counter" => own::<Counter>(),
        "Again" => own::<Again>(),
        "Clamp" => own::<Clamp>(),
        _ => return None,
    })
}

fn own_field(component: &str, field: &str) -> Kind {
    use Kind::*;
    match (component, field) {
        ("Position", "x") => Number(offset_of!(Position, x)),
        ("Position", "y") => Number(offset_of!(Position, y)),
        ("Velocity", "x") => Number(offset_of!(Velocity, x)),
        ("Velocity", "y") => Number(offset_of!(Velocity, y)),
        ("Sprite", "w") => Number(offset_of!(Sprite, w)),
        ("Sprite", "h") => Number(offset_of!(Sprite, h)),
        ("Sprite", "color") => Color(offset_of!(Sprite, color)),
        ("Text", "text") => Text(offset_of!(noir_core::components::Text, text)),
        ("Text", "size") => Number(offset_of!(noir_core::components::Text, size)),
        ("Text", "color") => Color(offset_of!(noir_core::components::Text, color)),
        ("Text", "font") => Text(offset_of!(noir_core::components::Text, font)),
        ("Counter", "value") => Amount(offset_of!(Counter, value)),
        ("Counter", "label") => Text(offset_of!(Counter, label)),
        ("Counter", "end_at") => Amount(offset_of!(Counter, end_at)),
        ("Counter", "end_text") => Text(offset_of!(Counter, end_text)),
        ("Again", "action") => Text(offset_of!(Again, action)),
        ("Again", "text") => Text(offset_of!(Again, text)),
        ("Again", "wait") => Whole(offset_of!(Again, wait)),
        ("Again", "ticks") => Whole(offset_of!(Again, ticks)),
        ("Clamp", "min_x") => Number(offset_of!(Clamp, min_x)),
        ("Clamp", "max_x") => Number(offset_of!(Clamp, max_x)),
        ("Clamp", "min_y") => Number(offset_of!(Clamp, min_y)),
        ("Clamp", "max_y") => Number(offset_of!(Clamp, max_y)),
        _ => unreachable!("Noira knows no other fields of these"),
    }
}

enum Home {
    Own(Box<dyn Part>),
    /// One that the game's file describes, with its place in the world's list.
    Declared(usize, (Vec<u64>, Vec<Column>)),
    /// One of the engine's others, which rules reach by the names of its fields.
    Named(ByName, Schema),
}

struct Shared {
    name: String,
    home: Home,
    list: *mut List,
    has: Lent<u8>,
    /// The engine's bits that `has` was made from, so that only what changed has to be done again.
    seen: Vec<u64>,
    /// How many things there were.
    rows: usize,
    /// Those that have it, when it's one that goes by names.
    things: Vec<Entity>,
    plain: Option<&'static Plain>,
    /// The engine's stamp of what `things`, `has` and the fields of a [`Plain`] one are from, or 0.
    stamp: u64,
}

enum Items {
    Numbers(Lent<f32>),
    Bools(Lent<bool>),
    Wholes(Lent<i32>),
    Ints(Lent<u64>),
}

struct Field {
    component: usize,
    /// For the engine's own components, and the number of the column for the others.
    kind: Option<Kind>,
    column: usize,
    list: *mut List,
    items: Items,
    /// What the things have here, for a component that goes by names.
    values: Vec<FieldData>,
    /// The same for a [`Plain`] one.
    numbers: Vec<f32>,
    reads: bool,
    writes: bool,
    makes: bool,
    /// The engine's own column went to the library.
    direct: bool,
}

/// One of the engine's components that only has numbers and takes any. Games change these for many things in every
/// frame, so they don't go by names.
struct Plain {
    fields: &'static [&'static str],
    get: fn(&World, Entity, usize) -> f32,
    set: fn(&mut World, Entity, usize, f32),
}
macro_rules! plain {
    ($type:ty: $($field:ident)*) => {
        &Plain {
            fields: &[$(stringify!($field)),*],
            get: |w, e, i| {
                let c = w.get::<$type>(e).expect("it has one");
                [$(c.$field),*][i]
            },
            set: |w, e, i, n| {
                if let Some(c) = w.get_mut::<$type>(e) {
                    *[$(&mut c.$field),*][i] = n;
                }
            },
        }
    };
}
fn plain(component: &str) -> Option<&'static Plain> {
    Some(match component {
        "Transform" => plain!(Transform: x y z yaw pitch roll scale),
        "Velocity3d" => plain!(Velocity3d: x y z),
        // Radians in the engine, and degrees here.
        "Angle" => &Plain {
            fields: &["deg"],
            get: |w, e, _| w.get::<Angle>(e).expect("it has one").0.to_degrees(),
            set: |w, e, _, n| {
                if let Some(a) = w.get_mut::<Angle>(e) {
                    a.0 = n.to_radians();
                }
            },
        },
        _ => return None,
    })
}

enum Step {
    /// A number in a [`Plain`] component, where it can't be wrong.
    Number(&'static Plain, Entity, usize, f32),
    Other(Change),
}

/// Something that the rules did to a component that only the engine knows.
struct Change {
    of: ByName,
    component: String,
    thing: Option<Entity>,
    /// For a new thing, how many fields the rules gave it. The others are as the engine makes them.
    new: Option<usize>,
    fields: Vec<(&'static str, FieldData)>,
    place: (u64, u64),
}
impl Change {
    fn make(&self, world: &mut World, e: Entity) -> Result<(), String> {
        if self.new.is_some() {
            return self
                .of
                .insert(world, e, &self.fields)
                .map_err(|m| format!("{}: {m}", self.component));
        }
        let (name, value) = &self.fields[0];
        self.of.set(world, e, name, value)
    }
}

pub(crate) struct Library {
    handle: system::Handle,
    /// Its file. The folder is the library's own and goes away with it.
    #[cfg(not(target_arch = "wasm32"))]
    path: PathBuf,
    /// What messages call the game's files, in the order that Noira read them.
    files: Vec<String>,
    calls: [system::Call; 3],
    /// Which events have rules.
    events: [bool; 3],
    table: Box<Table>,
    memory: system::Memory,
    _stack: Vec<u64>,
    fixed: [*mut List; 7],
    /// What the rules did to components that only the engine knows.
    changes: *mut List,
    /// One number: 1 while the game is over.
    over: *mut List,
    /// Every two things that touch, for rules that ask.
    touching: *mut List,
    asks_touching: bool,
    /// The tiles of maps and the cells of boards, for rules that ask.
    grids: Option<Grids>,
    grid_lists: [*mut List; 5],
    parts: Vec<Shared>,
    fields: Vec<Field>,
    /// The first of every two fields that are x and y of a `Position` or `Velocity`, used in the same way.
    pairs: Vec<usize>,
    names: Vec<(String, Option<Entity>)>,
    actions: Vec<String>,
    /// Whether the rules work out names of actions, so that they need all of them.
    any_action: bool,
    ids: Lent<u64>,
    free: Lent<u64>,
    named: Vec<u64>,
    /// Whether the game's own columns go to the library as they are, instead of a copy. Then a failed event can't be taken
    /// back.
    lend: bool,
}

/// The folder that was made for a library alone. One that came with the game has none here, only a name.
#[cfg(not(target_arch = "wasm32"))]
fn own_folder(library: &Path) -> Option<&Path> {
    library.parent().filter(|f| !f.as_os_str().is_empty())
}

/// Fills one byte for each bit, where `seen` had something else.
fn spread(words: &[u64], seen: &mut Vec<u64>, bytes: &mut [u8]) {
    let all = seen.is_empty();
    seen.resize(bytes.len().div_ceil(64), 0);
    for (i, (chunk, seen)) in bytes.chunks_mut(64).zip(seen).enumerate() {
        let word = words.get(i).copied().unwrap_or(0);
        if all || *seen != word {
            chunk
                .iter_mut()
                .enumerate()
                .for_each(|(bit, b)| *b = (word >> bit & 1) as u8);
            *seen = word;
        }
    }
}

fn each_bit(words: &[u64], rows: usize, mut f: impl FnMut(usize)) {
    noir_core::storage::slots(words)
        .take_while(|row| *row < rows)
        .for_each(&mut f);
}

/// Copies one number of each row. A row takes `step` bytes.
fn read_numbers(from: *const u8, step: usize, to: &mut [f32]) {
    let go = |step: usize, to: &mut [f32]| {
        for (i, n) in to.iter_mut().enumerate() {
            // SAFETY: the caller has at least as many rows as `to`.
            *n = unsafe { *from.add(i * step).cast() };
        }
    };
    // The usual sizes, so that the compiler can take many at a time.
    match step {
        8 => go(8, to),
        12 => go(12, to),
        _ => go(step, to),
    }
}
fn write_numbers(to: *mut u8, step: usize, from: &[f32]) {
    let go = |step: usize| {
        for (i, n) in from.iter().enumerate() {
            // SAFETY: the caller has at least as many rows as `from`.
            unsafe { *to.add(i * step).cast() = *n };
        }
    };
    match step {
        8 => go(8),
        12 => go(12),
        _ => go(step),
    }
}

/// The same for two numbers next to each other in rows that have nothing else, which is a lot faster together.
fn read_pairs(from: &[[f32; 2]], x: &mut [f32], y: &mut [f32]) {
    from.iter()
        .zip(x)
        .zip(y)
        .for_each(|((from, x), y)| [*x, *y] = *from);
}
fn write_pairs(to: &mut [[f32; 2]], x: &[f32], y: &[f32]) {
    to.iter_mut()
        .zip(x)
        .zip(y)
        .for_each(|((to, x), y)| *to = [*x, *y]);
}

fn color_in(c: [u8; 4]) -> u64 {
    u32::from_be_bytes(c).into()
}

/// The oldest Noira whose libraries work here. Rules from earlier ones could
/// skip things in a page.
const OLDEST: [u32; 3] = [0, 1, 20];

/// Reads the first line of what a library says about itself, `noira 0.1.24`.
fn new_enough(line: &str) -> Result<(), String> {
    let version = line.strip_prefix("noira ").and_then(|v| {
        let mut parts = v.split('.').map(|n| n.parse::<u32>().ok());
        let version = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(version)
    });
    if version.is_some_and(|v| v >= OLDEST) {
        return Ok(());
    }
    let [x, y, z] = OLDEST;
    let found = line
        .strip_prefix("noira ")
        .map_or("an older Noira".into(), |v| format!("Noira {v}"));
    Err(format!(
        "these rules were built by {found}, but NoirEngine needs Noira {x}.{y}.{z} or later."
    ))
}

/// Checks that NoirEngine knows everything in the rest of what a library says
/// about itself. A newer Noira can have more.
fn understood(about: &str) -> Result<(), String> {
    for line in about.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        let unknown = match words[..] {
            [
                "column",
                _,
                _,
                "number" | "whole" | "int" | "bool" | "color" | "text",
                _,
            ] => None,
            // A target has the name of a component, which starts with a capital.
            ["column", _, _, kind, _] if kind.starts_with(|c: char| c.is_uppercase()) => None,
            ["column", component, field, kind, _] => Some(format!(
                "`{component}.{field}` is of the type `{kind}` there"
            )),
            ["component" | "name" | "event", _] | ["exact", _, _, _] => None,
            ["action", ..] | ["any", "action"] | ["touching" | "grids"] | ["file", ..] => None,
            _ => Some(format!("they say `{line}`")),
        };
        if let Some(unknown) = unknown {
            return Err(format!(
                "these rules were built by a Noira that is too new for this NoirEngine: {unknown}, which it doesn't know."
            ));
        }
    }
    Ok(())
}

/// Where a line of the rules is. Noira counts the lines of the second file
/// from 1,000,000 on, those of the third from 2,000,000, and so on.
fn place(files: &[String], line: u64, col: u64) -> String {
    const STEP: u64 = 1_000_000;
    let file = files.get((line / STEP) as usize).unwrap_or(&files[0]);
    format!("{file}:{}:{col}", line % STEP)
}

impl Drop for Library {
    /// Everything that the engine got from the library was copied, so nobody misses it. Its memory goes back with it.
    fn drop(&mut self) {
        system::close(&mut self.handle);
        self.memory.give_back(self.table.memory);
        // Windows keeps a file for as long as it is in use.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(folder) = own_folder(&self.path) {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

impl Library {
    /// Opens the library `path`, or its bytes on the web, made from the rules in `file`. `world`
    /// has the components that `registry` declares. With `finished`, the rules work right in the engine's
    /// columns, and an event that fails can't be taken back.
    pub(crate) fn open(
        path: system::Place,
        file: &str,
        registry: &Registry,
        world: &World,
        finished: bool,
    ) -> Result<Library, String> {
        let mut handle = system::open(path)?;
        // An open file can lose its name everywhere but on Windows. So nothing
        // is left of it when the game is killed, as Android does to its apps.
        #[cfg(unix)]
        if finished && let Some(folder) = own_folder(path) {
            let _ = std::fs::remove_dir_all(folder);
        }
        let [open, calls @ ..] =
            ["open", "start", "tick", "late"].map(|name| system::find(&handle, name));
        let memory = system::Memory::new()?;
        // Windows wants to know about every stack, so the usual one has to do there.
        let mut stack = if cfg!(unix) {
            vec![0u64; (1 << 30) / 8]
        } else {
            vec![]
        };
        let mut table = Box::new(Table::default());
        (table.memory, table.memory_end) = memory.span();
        if !stack.is_empty() {
            table.stack = (stack.as_mut_ptr() as usize + stack.len() * 8) as u64 & !15;
        }
        let code = system::call(&open, &mut table);
        assert_eq!(code, 0, "opening runs no rules, so nothing can fail");
        let about = text_at(table.about);
        // Its first line says which Noira made it.
        let (made_by, about) = about.split_once('\n').unwrap_or((&about, ""));
        let good = new_enough(made_by).and_then(|()| understood(about));
        good.inspect_err(|_| {
            system::close(&mut handle);
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(folder) = own_folder(path) {
                let _ = std::fs::remove_dir_all(folder);
            }
        })?;
        let mut lists = {
            let mut at = table.lists as usize as *const u64;
            std::iter::from_fn(move || {
                // SAFETY: there is an address for every list that `about` says there is.
                let list = unsafe { *at };
                at = unsafe { at.add(1) };
                Some(list as usize as *mut List)
            })
        };
        // It only names them when there are several.
        let named = about.lines().filter_map(|l| l.strip_prefix("file "));
        let mut files: Vec<String> = named.map(String::from).collect();
        if files.is_empty() {
            files.push(file.into());
        }
        let fixed = std::array::from_fn(|_| lists.next().unwrap());
        let mut events = [false; 3];
        let (mut parts, mut fields, mut names) = (Vec::<Shared>::new(), vec![], vec![]);
        let mut actions: Vec<String> = vec![];
        let mut any_action = false;
        let mut asks_touching = false;
        let mut grids = None;
        for line in about.lines() {
            let mut words: Vec<&str> = line.split(' ').collect();
            if words[0] == "exact" {
                words.insert(3, "exact");
            }
            match words[0] {
                "component" => {
                    let name = words[1].to_string();
                    let home = match (own_part(&name), world.declared_place(&name)) {
                        (Some(part), _) => Home::Own(part),
                        (None, Some(place)) => Home::Declared(place, Default::default()),
                        _ => {
                            let of = registry
                                .by_name(&name)
                                .unwrap_or_else(|| panic!("no component {name}"));
                            let schema = registry
                                .engine_schemas()
                                .into_iter()
                                .find(|(n, _)| *n == name)
                                .unwrap()
                                .1;
                            Home::Named(of, schema)
                        }
                    };
                    parts.push(Shared {
                        plain: plain(&name),
                        name,
                        home,
                        list: lists.next().unwrap(),
                        has: Lent::default(),
                        seen: vec![],
                        rows: 0,
                        stamp: 0,
                        things: vec![],
                    });
                }
                "name" => names.push((words[1].to_string(), None)),
                "event" => {
                    events[["start", "tick", "late"]
                        .iter()
                        .position(|e| *e == words[1])
                        .unwrap()] = true
                }
                "file" => {}
                "action" => actions.push(line["action ".len()..].to_string()),
                // A rule works out which action it asks for, so this could be anything.
                "any" => any_action = true,
                "touching" => asks_touching = true,
                "grids" => grids = Some(Grids::default()),
                _ => {
                    let component = parts.iter().position(|p| p.name == words[1]).unwrap();
                    let (kind, column) = match &parts[component].home {
                        Home::Declared(place, _) => {
                            let schema = world.declared()[*place].schema();
                            (
                                None,
                                schema
                                    .iter()
                                    .position(|(name, _)| *name == words[2])
                                    .unwrap(),
                            )
                        }
                        Home::Named(_, schema) => (
                            None,
                            schema.iter().position(|(n, _)| *n == words[2]).unwrap(),
                        ),
                        _ => match own_field(words[1], words[2]) {
                            Kind::Amount(at) if words[0] == "exact" => (Some(Kind::Exact(at)), 0),
                            kind => (Some(kind), 0),
                        },
                    };
                    let items = match words[3] {
                        "number" | "whole" => Items::Numbers(Lent::default()),
                        "bool" => Items::Bools(Lent::default()),
                        "int" => Items::Wholes(Lent::default()),
                        _ => Items::Ints(Lent::default()),
                    };
                    let does = |c| words[4].contains(c);
                    let (reads, writes, makes) = (does('r'), does('w'), does('m'));
                    let list = lists.next().unwrap();
                    fields.push(Field {
                        component,
                        kind,
                        column,
                        list,
                        items,
                        values: vec![],
                        numbers: vec![],
                        reads,
                        writes,
                        makes,
                        direct: false,
                    });
                }
            }
        }
        let mut pairs = vec![];
        for (i, two) in fields.windows(2).enumerate() {
            let [x, y]: &[Field; 2] = two.try_into().unwrap();
            let both = |f: fn(&Field) -> bool| f(x) == f(y);
            let small = matches!(parts[x.component].name.as_str(), "Position" | "Velocity");
            if small && x.component == y.component && both(|f| f.reads) && both(|f| f.writes) {
                pairs.push(i);
            }
        }
        const {
            assert!(
                size_of::<Position>() == 8
                    && offset_of!(Position, x) == 0
                    && offset_of!(Position, y) == 4
            )
        };
        const {
            assert!(
                size_of::<Velocity>() == 8
                    && offset_of!(Velocity, x) == 0
                    && offset_of!(Velocity, y) == 4
            )
        };
        Ok(Library {
            handle,
            #[cfg(not(target_arch = "wasm32"))]
            path: path.into(),
            files,
            calls,
            events,
            table,
            memory,
            _stack: stack,
            fixed,
            changes: lists.next().unwrap(),
            over: lists.next().unwrap(),
            touching: lists.next().unwrap(),
            asks_touching,
            grids,
            grid_lists: std::array::from_fn(|_| lists.next().unwrap()),
            parts,
            pairs,
            fields,
            names,
            actions,
            any_action,
            ids: Lent::default(),
            free: Lent::default(),
            named: vec![],
            lend: finished,
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Runs one event of the rules.
    pub(crate) fn run(&mut self, world: &mut World, event: Event) -> Result<(), String> {
        let event = event as usize;
        if !self.events[event] {
            return Ok(());
        }
        let mut texts = Texts::default();
        for (name, was) in &mut self.names {
            let same = |e: &Entity| world.get::<Name>(*e).is_some_and(|n| n.0 == *name);
            *was = was.filter(same).or_else(|| find(world, name));
        }
        self.named.clear();
        self.named
            .extend(self.names.iter().map(|(_, e)| e.map_or(0, Entity::id)));
        // For each part, the slots that changed since the last event, if it's only a few.
        let changed: Vec<Option<Vec<u32>>> = (self.parts.iter_mut())
            .map(|part| {
                let Home::Named(of, _) = &part.home else {
                    return None;
                };
                let since = std::mem::replace(&mut part.stamp, of.stamp(world));
                let changed = of.changed_since(world, since);
                if changed.is_none() {
                    part.things = of.entities(world);
                }
                changed
            })
            .collect();
        for field in &mut self.fields {
            let part = &self.parts[field.component];
            let Home::Named(of, schema) = &part.home else {
                continue;
            };
            let name = schema[field.column].0;
            let things = part.things.iter().filter(|_| field.reads);
            if let Some(plain) = part.plain {
                let i = plain.fields.iter().position(|f| *f == name).unwrap();
                field.numbers.clear();
                if let (Some(slots), Items::Numbers(to)) =
                    (&changed[field.component], &mut field.items)
                {
                    // The library still has the others from the last event.
                    for slot in slots.iter().filter(|_| field.reads) {
                        let at = part.things.binary_search_by_key(slot, |e| e.index());
                        if let Ok(at) = at {
                            to.items[*slot as usize] = (plain.get)(world, part.things[at], i);
                        }
                    }
                    debug_assert!(
                        things.into_iter().all(|e| {
                            let now = to.items[e.index() as usize].to_bits();
                            now == (plain.get)(world, *e, i).to_bits()
                        }),
                        "{} {name} isn't what the engine has",
                        part.name
                    );
                    continue;
                }
                field
                    .numbers
                    .extend(things.map(|e| (plain.get)(world, *e, i)));
            } else {
                field.values = things
                    .map(|e| of.get(world, *e, name).expect("it has one"))
                    .collect();
            }
        }
        if let Some(grids) = &mut self.grids {
            grids.read(world);
        }
        let slots = world.take_slots();
        let count = slots.ids.len();
        let [ids, free, named, held, pressed, sounds, volumes] = self.fixed;
        self.ids.fit(count);
        self.ids.items[..count].copy_from_slice(&slots.ids);
        self.ids.lend(ids, count);
        self.free.fit(slots.free.len());
        self.free
            .items
            .iter_mut()
            .zip(&slots.free)
            .for_each(|(to, from)| *to = u64::from(*from));
        self.free.lend(free, slots.free.len());
        // SAFETY: as in `Lent::lend`, and all of these stay until the event is over.
        let lend = |list: *mut List, of: &mut Vec<u64>| unsafe {
            *list = List::new(of.len(), of.len(), of.as_mut_ptr() as usize);
        };
        lend(named, &mut self.named);
        for (part, changed) in self.parts.iter_mut().zip(&changed) {
            let mut bits = vec![];
            let has: &[u64] = match &mut part.home {
                Home::Named(..)
                    if changed.is_some() && part.rows == count && !part.seen.is_empty() =>
                {
                    part.has.lend(part.list, count);
                    continue;
                }
                Home::Named(..) => {
                    bits.resize(count.div_ceil(64), 0);
                    for row in part.things.iter().map(|e| e.index() as usize) {
                        bits[row / 64] |= 1 << (row % 64);
                    }
                    &bits
                }
                Home::Own(rows) => {
                    rows.take(world);
                    rows.has()
                }
                Home::Declared(place, kept) => {
                    *kept = world.declared_mut()[*place].take();
                    &kept.0
                }
            };
            // The bytes past the last thing aren't known, so they are done again when there are more things.
            if part.has.items.len() < count + 64
                || part.seen.len() != count.div_ceil(64)
                || part.rows != count
            {
                part.seen.clear();
            }
            part.rows = count;
            part.has.fit(count);
            spread(has, &mut part.seen, &mut part.has.items[..count]);
            part.has.lend(part.list, count);
        }
        let mut asked: Vec<String> = vec![];
        for at in self.pairs.iter().copied() {
            let [x, y] = &mut self.fields[at..at + 2] else {
                unreachable!()
            };
            let Home::Own(rows) = &mut self.parts[x.component].home else {
                unreachable!()
            };
            let (Items::Numbers(to_x), Items::Numbers(to_y)) = (&mut x.items, &mut y.items) else {
                unreachable!()
            };
            if x.reads && y.reads {
                to_x.fit(count);
                to_y.fit(count);
                let (from, _, there) = rows.rows();
                // SAFETY: a row is these two numbers and nothing else.
                let from = unsafe { std::slice::from_raw_parts(from.cast(), there.min(count)) };
                read_pairs(from, &mut to_x.items, &mut to_y.items);
            }
        }
        for (i, field) in self.fields.iter_mut().enumerate() {
            let paired = self.pairs.iter().any(|at| i == *at || i == at + 1);
            let part = &mut self.parts[field.component];
            field.direct = false;
            match (&mut part.home, field.kind) {
                (Home::Own(rows), Some(kind)) => {
                    let (from, step, there) = rows.rows();
                    let there = there.min(count);
                    match (&mut field.items, kind) {
                        (Items::Numbers(to), Kind::Number(at)) => {
                            to.fit(count);
                            if field.reads && !paired {
                                read_numbers(from.wrapping_add(at), step, &mut to.items[..there]);
                            }
                        }
                        (Items::Numbers(to), Kind::Whole(at) | Kind::Amount(at)) => {
                            to.fit(count);
                            each_bit(rows.has(), there, |row| {
                                let at = from.wrapping_add(row * step + at);
                                // SAFETY: the row is there, and has a field of this type here.
                                to.items[row] = unsafe {
                                    match kind {
                                        Kind::Whole(_) => *at.cast::<u32>() as f32,
                                        _ => (*at.cast::<Amount>()).into(),
                                    }
                                };
                            });
                        }
                        (Items::Ints(to), Kind::Exact(at)) => {
                            to.fit(count);
                            each_bit(rows.has(), there, |row| {
                                let at = from.wrapping_add(row * step + at);
                                // SAFETY: as above.
                                to.items[row] =
                                    f64::from(unsafe { *at.cast::<Amount>() }).to_bits();
                            });
                        }
                        (Items::Ints(to), Kind::Color(at) | Kind::Text(at)) => {
                            to.fit(count);
                            let is_text = matches!(kind, Kind::Text(_));
                            if field.reads {
                                each_bit(rows.has(), there, |row| {
                                    let at = from.wrapping_add(row * step + at);
                                    // SAFETY: as above.
                                    to.items[row] = unsafe {
                                        if is_text {
                                            let text = &*at.cast::<String>();
                                            if part.name == "Again" && asked.len() < 8 {
                                                asked.extend(
                                                    text.split_whitespace().map(String::from),
                                                );
                                            }
                                            texts.add(text)
                                        } else {
                                            color_in(*at.cast())
                                        }
                                    };
                                });
                            }
                        }
                        _ => unreachable!("the types are the same on both sides"),
                    }
                }
                (Home::Declared(_, (has, columns)), _) => {
                    match (&mut field.items, &mut columns[field.column]) {
                        (Items::Numbers(to), Column::Number(from)) => {
                            if self.lend {
                                from.reserve(1024);
                                field.direct = true;
                            } else {
                                to.fit(count);
                                let there = from.len().min(count);
                                to.items[..there].copy_from_slice(&from[..there]);
                            }
                        }
                        (Items::Numbers(to), Column::Whole(from)) => {
                            to.fit(count);
                            each_bit(has, count, |row| to.items[row] = from[row] as f32);
                        }
                        // Before 0.1.19, Noira had these as plain numbers.
                        (Items::Numbers(to), Column::Int(from)) => {
                            to.fit(count);
                            each_bit(has, count, |row| to.items[row] = from[row] as f32);
                        }
                        (Items::Wholes(to), Column::Int(from)) => {
                            to.fit(count);
                            let there = from.len().min(count);
                            to.items[..there].copy_from_slice(&from[..there]);
                        }
                        (Items::Bools(to), Column::Bool(from)) => {
                            to.fit(count);
                            let there = from.len().min(count);
                            to.items[..there].copy_from_slice(&from[..there]);
                        }
                        (Items::Ints(to), Column::Target(from)) => {
                            to.fit(count);
                            let there = from.len().min(count);
                            to.items[..there].copy_from_slice(&from[..there]);
                        }
                        (Items::Ints(to), Column::Color(from)) => {
                            to.fit(count);
                            to.items
                                .iter_mut()
                                .zip(&*from)
                                .for_each(|(to, from)| *to = color_in(*from));
                        }
                        (Items::Ints(to), Column::Text(from)) => {
                            to.fit(count);
                            each_bit(has, count, |row| to.items[row] = texts.add(&from[row]));
                        }
                        _ => unreachable!("the types are the same on both sides"),
                    }
                }
                _ => {
                    match &mut field.items {
                        Items::Numbers(to) => to.fit(count),
                        Items::Bools(to) => to.fit(count),
                        Items::Wholes(to) => to.fit(count),
                        Items::Ints(to) => to.fit(count),
                    }
                    if let Items::Numbers(to) = &mut field.items {
                        for (e, n) in part.things.iter().zip(field.numbers.drain(..)) {
                            to.items[e.index() as usize] = n;
                        }
                    }
                    for (e, value) in part.things.iter().zip(field.values.drain(..)) {
                        let row = e.index() as usize;
                        match (&mut field.items, value) {
                            (Items::Numbers(to), FieldData::Number(n)) => to.items[row] = n,
                            (Items::Numbers(to), FieldData::Whole(n)) => to.items[row] = n as f32,
                            (Items::Numbers(to), FieldData::Int(n)) => to.items[row] = n as f32,
                            (Items::Numbers(to), FieldData::Amount(n)) => to.items[row] = n.into(),
                            (Items::Bools(to), FieldData::Bool(b)) => to.items[row] = b,
                            (Items::Ints(to), FieldData::Text(t)) => to.items[row] = texts.add(&t),
                            (Items::Ints(to), FieldData::Color(c)) => to.items[row] = color_in(c),
                            (Items::Ints(to), FieldData::Target(t)) => {
                                to.items[row] = t.map_or(0, Entity::id)
                            }
                            _ => unreachable!("the types are the same on both sides"),
                        }
                    }
                }
            }
            if field.direct {
                let Home::Declared(_, (_, columns)) = &mut part.home else {
                    unreachable!()
                };
                let Column::Number(from) = &mut columns[field.column] else {
                    unreachable!()
                };
                // Every column has the same number of rows, and at least one for each thing with it.
                if from.len() < count {
                    from.resize(count, 0.0);
                }
                // SAFETY: as in `Lent::lend`.
                unsafe {
                    *field.list = List::new(count, from.capacity(), from.as_mut_ptr() as usize)
                }
            } else {
                match &mut field.items {
                    Items::Numbers(to) => to.lend(field.list, count),
                    Items::Bools(to) => to.lend(field.list, count),
                    Items::Wholes(to) => to.lend(field.list, count),
                    Items::Ints(to) => to.lend(field.list, count),
                }
            }
        }
        let (mut down, mut new) = (vec![], vec![]);
        if let Some(input) = world.resource::<Input>() {
            let all = input.names().take_while(|_| self.any_action);
            let mut known: Vec<&String> = self.actions.iter().chain(&asked).chain(all).collect();
            known.sort();
            known.dedup();
            down = known
                .iter()
                .filter(|a| input.held(a))
                .map(|a| texts.add(a))
                .collect();
            new = known
                .iter()
                .filter(|a| input.pressed(a))
                .map(|a| texts.add(a))
                .collect();
        }
        lend(held, &mut down);
        lend(pressed, &mut new);
        let mut over = vec![u64::from(arcade::over(world))];
        lend(self.over, &mut over);
        let mut touching = match self.asks_touching {
            true => noir_physics::touches::pairs(world),
            false => vec![],
        };
        lend(self.touching, &mut touching);
        if let Some(grids) = &mut self.grids {
            grids.lend(self.grid_lists, &mut texts);
        }
        let [state, step] = world.rng.state();
        self.table.frame = world.frame() as i64;
        self.table.random = state;
        self.table.message = 0;

        let code = system::call(&self.calls[event], &mut self.table);

        let changes = if code == 0 { self.changes() } else { vec![] };
        // The engine finds a thing by its slot, so those have to be there for this.
        world.put_slots(slots, &[]);
        let tried = match code {
            0 => self.try_changes(world, &changes),
            _ => Err(self.out_of_memory(text_at(self.table.message))),
        };
        let slots = world.take_slots();
        let result = if tried.is_ok() {
            world.rng = Rng::from_state([self.table.random, step]);
            self.take_back(world, slots);
            world.moved();
            Ok(())
        } else {
            world.put_slots(slots, &[]);
            for part in &mut self.parts {
                part.seen.clear();
                part.stamp = 0;
            }
            tried
        };
        // A sound that played before a mistake can't be taken back, also not with the live rules.
        for (sound, how) in items::<u64>(sounds)
            .iter()
            .zip(items::<f32>(volumes).chunks(2))
        {
            let sound = text_at(*sound);
            // `quit()` and `change_key("jump")` come the same way.
            if sound == ":quit" {
                world.insert_resource(noir_core::input::Quit);
            } else if sound == ":keys" {
                world.insert_resource(noir_core::input::ResetKeys);
            } else if let Some(action) = sound.strip_prefix(":key ") {
                world.insert_resource(noir_core::input::Rebind(action.into()));
            } else {
                noir_core::audio::play_pitched(world, &sound, how[0], 0.0, how[1]);
            }
        }
        for part in &mut self.parts {
            match &mut part.home {
                Home::Named(..) => {}
                Home::Own(rows) => rows.put(world),
                Home::Declared(place, kept) => {
                    world.declared_mut()[*place].put(std::mem::take(kept))
                }
            }
        }
        if let Some(grids) = &mut self.grids {
            match result {
                Ok(()) => grids.take_back(world, self.grid_lists),
                Err(_) => grids.forget(),
            }
        }
        // Everything is in its place again, so the engine can do these itself.
        for step in changes.iter().filter(|_| result.is_ok()) {
            match step {
                Step::Number(plain, e, i, n) => (plain.set)(world, *e, *i, *n),
                Step::Other(change) => {
                    if let Some(e) = change.thing.filter(|e| world.is_alive(*e)) {
                        change
                            .make(world, e)
                            .expect("it was fine on a thing just like it");
                    }
                }
            }
        }
        if result.is_ok() {
            Grids::show(world);
            match over[0] {
                0 => drop(world.remove_resource::<Over>()),
                // `stop` was called, now or again.
                2 => arcade::end(world),
                _ => {}
            }
        }
        drop(texts);
        result
    }

    /// Noira's words for this name no place and no way out.
    fn out_of_memory(&self, message: String) -> String {
        if !message.starts_with("the rules need more memory") {
            return message;
        }
        let (from, to) = self.memory.span();
        let things = items::<u64>(self.fixed[0]).len();
        format!(
            "the rules used up all {} MB of their memory, with {things} things in the game. Do they make too many at once, or a text or list that never stops growing?",
            (to - from) >> 20
        )
    }

    /// What the rules did to components that only the engine knows, in order.
    fn changes(&self) -> Vec<Step> {
        let mut out: Vec<Step> = vec![];
        // The places of the texts that name fields of plain components.
        let mut known: Vec<(u64, Option<(&'static Plain, usize)>)> = vec![];
        for part in items::<u64>(self.changes).chunks(5) {
            let [what, thing, bits, line, col] = *part else {
                unreachable!("they come in fives")
            };
            let open = matches!(out.last(), Some(Step::Other(Change { new: Some(all), fields, .. })) if fields.len() < *all);
            if !open {
                let at = known.iter().position(|(at, _)| *at == what);
                let at = at.unwrap_or_else(|| {
                    let text = text_at(what);
                    let field = text.split_once(' ').and_then(|(component, field)| {
                        let plain = plain(component)?;
                        Some((plain, plain.fields.iter().position(|f| *f == field)?))
                    });
                    known.push((what, field));
                    known.len() - 1
                });
                if let Some((plain, i)) = known[at].1 {
                    if let Some(e) = Entity::from_id(thing) {
                        out.push(Step::Number(plain, e, i, f32::from_bits(bits as u32)));
                    }
                    continue;
                }
            }
            let what = text_at(what);
            let (component, field) = what.split_once(' ').unwrap_or((&what, ""));
            let home = self
                .parts
                .iter()
                .find(|p| p.name == component)
                .map(|p| &p.home);
            let Some(Home::Named(of, schema)) = home else {
                unreachable!("only these are noted")
            };
            let change = |new, fields| {
                let (of, component) = (of.clone(), component.to_string());
                Change {
                    of,
                    component,
                    thing: Entity::from_id(thing),
                    new,
                    fields,
                    place: (line, col),
                }
            };
            if field.is_empty() {
                out.push(Step::Other(change(Some(bits as usize), vec![])));
                continue;
            }
            let (name, like) = schema.iter().find(|(n, _)| *n == field).unwrap();
            let number = f32::from_bits(bits as u32);
            let value = match like {
                FieldData::Number(_) => FieldData::Number(number),
                FieldData::Whole(_) => FieldData::Whole(number as u32),
                FieldData::Int(_) => FieldData::Int(number as i32),
                FieldData::Amount(_) => FieldData::Amount(number.into()),
                FieldData::Bool(_) => FieldData::Bool(bits != 0),
                FieldData::Text(_) => FieldData::Text(text_at(bits).into()),
                FieldData::Color(_) => FieldData::Color((bits as u32).to_be_bytes()),
                FieldData::Target(_) => FieldData::Target(Entity::from_id(bits)),
            };
            match out.last_mut() {
                Some(Step::Other(last)) if open => last.fields.push((name, value)),
                _ => out.push(Step::Other(change(None, vec![(name, value)]))),
            }
        }
        out
    }

    /// Finds out if the engine takes all of these, on things that nobody sees. The live rules stop at the first one it
    /// doesn't take.
    fn try_changes(&self, world: &World, steps: &[Step]) -> Result<(), String> {
        let changes: Vec<&Change> = steps
            .iter()
            .filter_map(|s| match s {
                Step::Other(change) => Some(change),
                Step::Number(..) => None,
            })
            .collect();
        if changes.is_empty() {
            return Ok(());
        }
        let mut aside = World::new(0);
        // What each new thing with a `Touches` is made of.
        let mut parts: HashMap<Option<Entity>, Vec<&str>> = HashMap::new();
        let touching = |c: &&&Change| c.component == Touches::NAME && c.new.is_some();
        for change in changes.iter().filter(touching) {
            parts.insert(change.thing, vec![]);
        }
        for change in changes.iter().filter(|c| c.new.is_some()) {
            if let Some(all) = parts.get_mut(&change.thing) {
                all.push(&change.component);
            }
        }
        let mut tried: HashMap<(&str, Option<Entity>), Entity> = HashMap::new();
        for change in changes {
            let e = *tried
                .entry((&change.component, change.thing))
                .or_insert_with(|| {
                    let e = aside.spawn();
                    if change.new.is_none() {
                        let schema = self.parts.iter().find_map(|p| match &p.home {
                            Home::Named(_, schema) if p.name == change.component => Some(schema),
                            _ => None,
                        });
                        let now = |(name, _): &(&'static str, FieldData)| {
                            Some((*name, change.of.get(world, change.thing?, name)?))
                        };
                        let values: Vec<_> = schema.unwrap().iter().filter_map(now).collect();
                        change
                            .of
                            .insert(&mut aside, e, &values)
                            .expect("it has these already");
                    }
                    e
                });
            let (line, col) = change.place;
            let missing = match touching(&&change) {
                true => noir_physics::touches::missing(|name| parts[&change.thing].contains(&name)),
                false => None,
            };
            missing
                .map_or(Ok(()), |m| Err(m.to_string()))
                .and_then(|()| change.make(&mut aside, e))
                .and_then(|()| {
                    change.fields.iter().try_for_each(|(field, value)| {
                        let FieldData::Text(file) = value else {
                            return Ok(());
                        };
                        levels::check_field(world, &change.component, field, file)
                    })
                })
                .map_err(|m| format!("{}: {m}", place(&self.files, line, col)))?;
        }
        Ok(())
    }

    /// Changes the engine's rows to what the rules made of them.
    fn take_back(&mut self, world: &mut World, mut slots: Slots) {
        let ids: &[u64] = items(self.fixed[0]);
        let free: &[u64] = items(self.fixed[1]);
        let (count, words) = (ids.len(), ids.len().div_ceil(64));
        let mut destroyed = vec![];
        let mut fresh = vec![];
        let mut changed = vec![];
        slots.ids.resize(count, 0);
        for (at, (now, before)) in ids.chunks(64).zip(slots.ids.chunks(64)).enumerate() {
            if now == before {
                continue;
            }
            for (i, (id, was)) in now
                .iter()
                .zip(before)
                .enumerate()
                .filter(|(_, (id, was))| id != was)
            {
                changed.push(at * 64 + i);
                if *was as u32 != 0 {
                    destroyed.push(*was);
                }
                if *id as u32 != 0 {
                    fresh.push(at * 64 + i);
                }
            }
        }
        for field in self.fields.iter_mut().filter(|f| f.direct) {
            let part = &mut self.parts[field.component];
            let Home::Declared(_, (_, columns)) = &mut part.home else {
                unreachable!()
            };
            let Column::Number(column) = &mut columns[field.column] else {
                unreachable!()
            };
            let from: &[f32] = items(field.list);
            field.direct = from.as_ptr() == column.as_ptr();
            if field.direct && count > column.len() {
                // SAFETY: the library had room enough in the engine's column, and filled all of these rows.
                unsafe { column.set_len(count) };
            }
        }
        for part in &mut self.parts {
            let bytes: &[u8] = items(part.list);
            let has = match &mut part.home {
                Home::Own(rows) => {
                    rows.grow(words);
                    rows.has()
                }
                Home::Declared(_, (has, columns)) => {
                    if has.len() < words {
                        has.resize(words, 0);
                        for column in columns {
                            grow(column, words * 64);
                        }
                    }
                    has
                }
                Home::Named(..) => continue,
            };
            // When the library moved the list, the engine's copy of it is old.
            let known = bytes.as_ptr() == part.has.items.as_ptr();
            part.seen.resize(if known { words } else { 0 }, 0);
            part.rows = count;
            for row in changed.iter().copied() {
                has[row / 64] =
                    has[row / 64] & !(1 << (row % 64)) | u64::from(bytes[row]) << (row % 64);
            }
            for row in changed.iter().filter(|_| known) {
                part.seen[row / 64] = has[row / 64];
            }
        }
        for at in self
            .pairs
            .iter()
            .copied()
            .filter(|at| self.fields[*at].writes && self.fields[at + 1].writes)
        {
            let Home::Own(rows) = &mut self.parts[self.fields[at].component].home else {
                unreachable!()
            };
            let (to, _, there) = rows.rows();
            // SAFETY: as in `run`.
            let to = unsafe { std::slice::from_raw_parts_mut(to.cast(), there.min(count)) };
            write_pairs(
                to,
                items(self.fields[at].list),
                items(self.fields[at + 1].list),
            );
        }
        for (i, field) in self.fields.iter_mut().enumerate() {
            let paired = self.pairs.iter().any(|at| i == *at || i == at + 1);
            if !field.writes && !field.makes || paired && field.writes {
                continue;
            }
            let part = &mut self.parts[field.component];
            let list = field.list;
            // Rules that only give this to new things can't have changed it anywhere else.
            let each = |has: &[u64], f: &mut dyn FnMut(usize)| {
                if field.writes {
                    each_bit(has, count, f);
                } else {
                    fresh
                        .iter()
                        .filter(|row| noir_core::storage::has(has, **row))
                        .for_each(|row| f(*row));
                }
            };
            match (&mut part.home, field.kind) {
                (Home::Own(rows), Some(kind)) => {
                    let (to, step, _) = rows.rows();
                    let has = std::mem::take(rows.has());
                    match kind {
                        Kind::Number(at) if field.writes => {
                            write_numbers(to.wrapping_add(at), step, items(list));
                        }
                        // SAFETY: every row up to `count` is there now, and has a field of this type here.
                        Kind::Number(at) => {
                            let from: &[f32] = items(list);
                            each(&has, &mut |row| unsafe {
                                *to.add(row * step + at).cast() = from[row]
                            });
                        }
                        Kind::Whole(at) => {
                            let from: &[f32] = items(list);
                            each(&has, &mut |row| {
                                let to = unsafe { &mut *to.add(row * step + at).cast::<u32>() };
                                // The engine can hold whole numbers that an `f32` can't. Those that didn't change stay.
                                if *to as f32 != from[row] {
                                    *to = from[row] as u32;
                                }
                            });
                        }
                        Kind::Amount(at) => {
                            let from: &[f32] = items(list);
                            each(&has, &mut |row| {
                                let to = unsafe { &mut *to.add(row * step + at).cast::<Amount>() };
                                if f32::from(*to) != from[row] {
                                    *to = from[row].into();
                                }
                            });
                        }
                        // These come after the usual numbers, so they have the last word.
                        Kind::Exact(at) => {
                            let from: &[u64] = items(list);
                            each(&has, &mut |row| unsafe {
                                *to.add(row * step + at).cast::<Amount>() =
                                    f64::from_bits(from[row]).into();
                            });
                        }
                        Kind::Color(at) => {
                            let from: &[u64] = items(list);
                            each(&has, &mut |row| unsafe {
                                *to.add(row * step + at).cast() = (from[row] as u32).to_be_bytes();
                            });
                        }
                        Kind::Text(at) => {
                            let from: &[u64] = items(list);
                            each(&has, &mut |row| {
                                let to = unsafe { &mut *to.add(row * step + at).cast::<String>() };
                                *to = text_at(from[row]);
                            });
                        }
                    }
                    *rows.has() = has;
                }
                (Home::Declared(_, (has, columns)), _) => match &mut columns[field.column] {
                    Column::Number(to) => {
                        // What went to the library as it is has everything already.
                        if !field.direct {
                            to[..count].copy_from_slice(items(list));
                        }
                    }
                    Column::Whole(to) => {
                        let from: &[f32] = items(list);
                        each(has, &mut |row| {
                            if to[row] as f32 != from[row] {
                                to[row] = from[row] as u32;
                            }
                        });
                    }
                    Column::Int(to) if matches!(field.items, Items::Wholes(_)) => {
                        to[..count].copy_from_slice(items(list))
                    }
                    Column::Int(to) => {
                        let from: &[f32] = items(list);
                        each(has, &mut |row| {
                            if to[row] as f32 != from[row] {
                                to[row] = from[row] as i32;
                            }
                        });
                    }
                    Column::Bool(to) => to[..count].copy_from_slice(items(list)),
                    Column::Target(to) => to[..count].copy_from_slice(items(list)),
                    Column::Color(to) => {
                        let from: &[u64] = items(list);
                        to.iter_mut()
                            .zip(from)
                            .for_each(|(to, from)| *to = (*from as u32).to_be_bytes());
                    }
                    Column::Text(to) => {
                        let from: &[u64] = items(list);
                        each(has, &mut |row| to[row] = Rc::from(text_at(from[row])));
                    }
                },
                _ => {}
            }
        }
        if !changed.is_empty() {
            slots.ids.copy_from_slice(ids);
        }
        slots.free.clear();
        slots.free.extend(free.iter().map(|row| *row as u32));
        world.put_slots(slots, &destroyed);
    }
}

fn grow(column: &mut Column, rows: usize) {
    match column {
        Column::Number(v) => v.resize(rows.max(v.len()), 0.0),
        Column::Whole(v) => v.resize(rows.max(v.len()), 0),
        Column::Int(v) => v.resize(rows.max(v.len()), 0),
        Column::Bool(v) => v.resize(rows.max(v.len()), false),
        Column::Text(v) => v.resize(rows.max(v.len()), "".into()),
        Column::Color(v) => v.resize(rows.max(v.len()), [0; 4]),
        Column::Target(v) => v.resize(rows.max(v.len()), 0),
    }
}

#[cfg(test)]
mod tests {
    use super::{new_enough, understood};

    #[test]
    fn a_library_from_an_old_noira_is_refused() {
        for line in [
            "noira 0.1.20",
            "noira 0.1.24",
            "noira 0.10.0",
            "noira 1.0.0",
        ] {
            assert!(new_enough(line).is_ok(), "{line}");
        }
        for line in [
            "",
            "component Pos 1",
            "noira 0.0.106",
            "noira 0.1.19",
            "noira 0.1",
            "noira 0.1.24.1",
            "noira v0.1.24",
        ] {
            assert!(new_enough(line).is_err(), "{line}");
        }
    }

    #[test]
    fn a_library_with_something_unknown_is_refused() {
        let known = "component Rock\nname player\naction left\nany action\nevent tick\ncolumn Rock hp whole rw\ncolumn Rock coins int rw\ncolumn Rock aim Rock r\nexact Counter value r";
        assert_eq!(understood(known), Ok(()));
        let e = understood("component Rock\ncolumn Rock hp long rw").unwrap_err();
        assert!(e.contains("`Rock.hp` is of the type `long`"), "{e}");
        assert!(understood("mystery 1").is_err());
    }
}
