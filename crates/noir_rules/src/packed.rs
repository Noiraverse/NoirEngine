//! Finished rules in one file, which a copy of `noir` plays next to a scene.
//! That is how a game without Rust code is exported without Rust.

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
const START: &[u8] = b"noir-rules 1\n";

struct Packed {
    /// What the rules declare, as `noira components` prints it.
    declared: String,
    built: Built,
    registry: fn() -> Result<Registry, String>,
}

static PLAYED: OnceLock<Packed> = OnceLock::new();

/// Writes parts one after another, each with its length in front.
pub(crate) fn pack(file: &str, declared: &str, texts: &[String], library: &[u8]) -> Vec<u8> {
    let mut out = START.to_vec();
    let parts = [file.as_bytes(), declared.as_bytes(), library];
    for part in parts.into_iter().chain(texts.iter().map(|t| t.as_bytes())) {
        out.extend((part.len() as u64).to_le_bytes());
        out.extend(part);
    }
    out
}

fn unpack(bytes: Vec<u8>, registry: fn() -> Result<Registry, String>) -> Option<Packed> {
    // The game plays by them until it ends.
    let mut rest: &'static [u8] = bytes.leak().strip_prefix(START)?;
    let mut parts = vec![];
    while !rest.is_empty() {
        let (count, more) = rest.split_first_chunk::<8>()?;
        let (part, more) = more.split_at_checked(u64::from_le_bytes(*count).try_into().ok()?)?;
        parts.push(part);
        rest = more;
    }
    let [file, declared, library, texts @ ..] = &parts[..] else {
        return None;
    };
    let text = |part: &&'static [u8]| std::str::from_utf8(part).ok();
    let texts: Option<Vec<_>> = texts.iter().map(text).collect();
    Some(Packed {
        declared: text(declared)?.into(),
        built: Built {
            file: text(file)?,
            texts: texts?.leak(),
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
    fn packed_rules_come_out_as_they_went_in() {
        let none = || Ok(Registry::new());
        let texts = ["jump".to_string(), "".into(), "Tiếng Việt".into()];
        let bytes = pack("main.na", "component Rock\n", &texts, &[0, 255, 10]);
        let packed = unpack(bytes.clone(), none).unwrap();
        assert_eq!(packed.declared, "component Rock\n");
        assert_eq!(
            (packed.built.file, packed.built.texts),
            ("main.na", &["jump", "", "Tiếng Việt"][..])
        );
        assert!(matches!(
            packed.built.library,
            BuiltIn::Inside([0, 255, 10])
        ));
        // Cut off, or something else.
        for end in [0, 5, 20, bytes.len() - 1] {
            assert!(unpack(bytes[..end].to_vec(), none).is_none(), "{end}");
        }
        let mut huge = bytes;
        huge[START.len()..][..8].fill(255);
        assert!(unpack(huge, none).is_none());
    }
}
