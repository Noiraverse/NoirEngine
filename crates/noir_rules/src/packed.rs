//! Finished rules in one file, which a copy of `noir` or the player in a page
//! plays next to a scene. That is how a game without Rust code is exported
//! without Rust.

use std::sync::OnceLock;

use noir_core::World;
use noir_core::fields::{FieldData, intern};
use noir_core::rules::Compiled;
use noir_core::scene::Registry;

use crate::{Built, BuiltIn, play_built};

/// The file's name in an exported game. `noir` plays as that game if it finds
/// one in its own folder.
pub const PACKED: &str = "main.rules";

/// How the file starts. The number goes up when an older `noir` can't read it.
const START: &[u8] = b"noir-rules 3\n";

/// The name of a game's other files in a web export, packed by [`pack_files`].
pub const FILES: &str = "main.files";

const FILES_START: &[u8] = b"noir-files 1\n";

struct Packed {
    /// What the rules declare, as `noira components` prints it.
    declared: String,
    built: Built,
    registry: fn() -> Result<Registry, String>,
}

static PLAYED: OnceLock<Packed> = OnceLock::new();

/// Tells a broken download from the real file: 64-bit FNV-1a.
fn sum(bytes: &[u8]) -> [u8; 8] {
    let step = |h: u64, b: &u8| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, step).to_le_bytes()
}

/// Writes parts one after another, each with its length in front.
fn join<'a>(start: &[u8], parts: impl Iterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut out = start.to_vec();
    for part in parts {
        out.extend((part.len() as u64).to_le_bytes());
        out.extend(part);
    }
    out
}

/// The parts that [`join`] wrote.
fn split<'a>(bytes: &'a [u8], start: &[u8]) -> Option<Vec<&'a [u8]>> {
    let mut rest = bytes.strip_prefix(start)?;
    let mut parts = vec![];
    while !rest.is_empty() {
        let (count, more) = rest.split_first_chunk::<8>()?;
        let (part, more) = more.split_at_checked(u64::from_le_bytes(*count).try_into().ok()?)?;
        parts.push(part);
        rest = more;
    }
    Some(parts)
}

/// Puts files into one, each with its path in the game's folder.
pub fn pack_files(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let parts = files
        .iter()
        .flat_map(|(name, bytes)| [name.as_bytes(), bytes]);
    join(FILES_START, parts)
}

/// The files in what [`pack_files`] made, or nothing if it's damaged.
pub fn unpack_files<'a>(bytes: &'a [u8]) -> Option<Vec<(&'a str, &'a [u8])>> {
    let parts = split(bytes, FILES_START)?;
    let (files, []) = parts.as_chunks::<2>() else {
        return None;
    };
    let file = |[name, bytes]: &[&'a [u8]; 2]| Some((std::str::from_utf8(name).ok()?, *bytes));
    files.iter().map(file).collect()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pack(file: &str, declared: &str, library: &[u8]) -> Vec<u8> {
    let parts = [file.as_bytes(), declared.as_bytes(), library];
    let parts = join(b"", parts.into_iter());
    [START, &sum(&parts), &parts].concat()
}

fn unpack(bytes: Vec<u8>, registry: fn() -> Result<Registry, String>) -> Option<Packed> {
    // The game plays by them until it ends.
    let bytes: &'static [u8] = bytes.leak();
    let (check, parts) = bytes.strip_prefix(START)?.split_first_chunk()?;
    // The computer runs what is in here, so one wrong byte could do anything.
    if sum(parts) != *check {
        return None;
    }
    let parts = split(parts, b"")?;
    let [file, declared, library] = &parts[..] else {
        return None;
    };
    let text = |part: &&'static [u8]| std::str::from_utf8(part).ok();
    Some(Packed {
        declared: text(declared)?.into(),
        built: Built {
            file: text(file)?,
            library: BuiltIn::Inside(library),
        },
        registry,
    })
}

/// Makes every scene play by the rules in `bytes`, the content of a [`PACKED`]
/// file. `registry` gives everything that a scene can use.
pub fn play_packed(
    bytes: Vec<u8>,
    registry: fn() -> Result<Registry, String>,
) -> Result<(), String> {
    let packed = unpack(bytes, registry)
        .ok_or_else(|| format!("`{PACKED}` is damaged or from another version of NoirEngine."))?;
    let _ = PLAYED.set(packed);
    noir_core::rules::set(Compiled {
        declare: |registry| add_declared("the rules", &played().declared, registry),
        open: |world| run(world, 3),
        start: |world| run(world, 0),
        tick: |world| run(world, 1),
        late: |world| run(world, 2),
    });
    Ok(())
}

fn played() -> &'static Packed {
    PLAYED.get().expect("set before the rules are")
}

fn run(world: &mut World, event: usize) -> Result<(), String> {
    let packed = played();
    play_built(&packed.built, packed.registry, world, event)
}

/// A component's name, and each of its fields with what it starts as.
type Declared = (String, Vec<(String, FieldData)>);

/// Adds the components in `declared`, what `noira components` prints about
/// `file`, to `registry`.
pub(crate) fn add_declared(
    file: &str,
    declared: &str,
    registry: &mut Registry,
) -> Result<(), String> {
    for (name, fields) in read_declared(declared) {
        let fields = fields.into_iter();
        let fields = fields.map(|(name, default)| (intern(&name), default));
        registry
            .declare(&name, fields.collect())
            .map_err(|e| format!("{file}: {e}"))?;
    }
    Ok(())
}

/// Reads what `noira components` prints.
fn read_declared(said: &str) -> Vec<Declared> {
    let mut out: Vec<Declared> = vec![];
    for line in said.lines() {
        if let Some(name) = line.strip_prefix("component ") {
            out.push((name.into(), vec![]));
            continue;
        }
        let mut words = line.splitn(4, ' ').skip(1);
        let (Some(name), Some(kind), Some((_, fields))) =
            (words.next(), words.next(), out.last_mut())
        else {
            continue;
        };
        let value = words.next().unwrap_or("");
        let bits = || value.parse::<u32>().unwrap_or(0);
        let default = match kind {
            "number" => FieldData::Number(f32::from_bits(bits())),
            "whole" => FieldData::Int(value.parse().unwrap_or(0)),
            "bool" => FieldData::Bool(value == "true"),
            "text" => FieldData::Text(value.into()),
            "color" => FieldData::Color(bits().to_be_bytes()),
            _ => FieldData::Target(None),
        };
        fields.push((name.into(), default));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_game_declares_is_read() {
        let said = "component Rock\nfield speed number 1069547520\nfield hp whole 3\nfield debt whole -2147483648\nfield name text Big rock: # 1\nfield none text \nfield on bool true\nfield tint color 4286578943\nfield aim target\ncomponent Empty\n";
        let declared = read_declared(said);
        let texts: Vec<_> = declared[0]
            .1
            .iter()
            .map(|(name, value)| format!("{name}={}", value.text()))
            .collect();
        assert_eq!(
            texts.join(","),
            "speed=1.5,hp=3,debt=-2147483648,name=Big rock: # 1,none=,on=true,tint=#ff8000,aim="
        );
        assert_eq!(declared[1], ("Empty".to_string(), vec![]));
    }

    #[test]
    fn packed_files_come_out_as_they_went_in() {
        let files = [
            ("levels/một.scene".to_string(), b"noir-scene 1\n".to_vec()),
            ("empty.txt".into(), vec![]),
        ];
        let bytes = pack_files(&files);
        let out = unpack_files(&bytes).unwrap();
        assert_eq!(out, files.each_ref().map(|(n, b)| (&n[..], &b[..])));
        assert_eq!(unpack_files(&pack_files(&[])), Some(vec![]));
        for end in [0, 5, 20, bytes.len() - 9] {
            assert!(unpack_files(&bytes[..end]).is_none(), "{end}");
        }
    }

    #[test]
    fn packed_rules_come_out_as_they_went_in() {
        let none = || Ok(Registry::new());
        let bytes = pack("main.na", "component Rock\n", &[0, 255, 10]);
        let packed = unpack(bytes.clone(), none).unwrap();
        assert_eq!(packed.declared, "component Rock\n");
        assert_eq!(packed.built.file, "main.na");
        assert!(matches!(
            packed.built.library,
            BuiltIn::Inside([0, 255, 10])
        ));
        // Cut off, or something else.
        for end in [0, 5, 20, bytes.len() - 1] {
            assert!(unpack(bytes[..end].to_vec(), none).is_none(), "{end}");
        }
        for at in 0..bytes.len() {
            let mut damaged = bytes.clone();
            damaged[at] ^= 1;
            assert!(unpack(damaged, none).is_none(), "{at}");
        }
        let mut huge = bytes;
        huge[START.len()..][..8].fill(255);
        assert!(unpack(huge, none).is_none());
    }
}
