//! Text scenes: plain files that people and agents read, write and diff.
//!
//! ```text
//! noir-scene 1
//! # Settings come before the first entity.
//! view 320 180
//! clear #101018
//!
//! [ball]
//! Position x=160 y=90
//! Velocity x=60 y=-40
//! Sprite w=4 h=4 color=#ffffff
//! ```
//!
//! - `[id]` starts an entity. Ids are unique and use `a-z`, `0-9` and `_`,
//!   so they stay stable as the file changes; the id becomes a [`Name`].
//! - Each following line is one component: its name, then `key=value`
//!   fields. Numbers are decimal; colors are `#rrggbb` or `#rrggbbaa` (sRGB).
//! - Entities spawn in file order, so the same file always gives the same
//!   world and the same state hash.
//! - Blank lines and lines starting with `#` are ignored.
//!
//! A [`Registry`] lists the components a file may use. It starts with the
//! built-ins (`Position`, `Velocity`, `Sprite`); games register their own.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::components::{Name, Position, Sprite, Text, Velocity};
use crate::fields::{self, FieldData, Schema};
use crate::storage::slots;
use crate::{Amount, Component, Entity, FIXED_DT, World};

/// First line of every scene file.
pub const HEADER: &str = "noir-scene 1";

/// A scene error, with the 1-based line it was found on.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneError {
    /// 1-based line in the scene file.
    pub line: usize,
    /// What is wrong and how to fix it.
    pub message: String,
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for SceneError {}

/// The `key=value` fields of one component line.
pub struct Fields {
    pairs: Vec<(String, String)>,
    used: Vec<bool>,
    /// Take infinity and NaN, which a running game can hold and a save must keep.
    any_number: bool,
}

impl Fields {
    /// Fields as a running game holds them, so any number goes.
    fn from_pairs(pairs: Vec<(String, String)>) -> Fields {
        Fields {
            used: vec![false; pairs.len()],
            pairs,
            any_number: true,
        }
    }

    fn take(&mut self, key: &str) -> Option<&str> {
        let i = self.pairs.iter().position(|(k, _)| k == key)?;
        self.used[i] = true;
        Some(&self.pairs[i].1)
    }

    /// Whether the line sets `key`, for fields that are optional with no default.
    pub fn has(&self, key: &str) -> bool {
        self.pairs.iter().any(|(k, _)| k == key)
    }

    /// Raw text; `default` of `None` makes the field required.
    pub fn text(&mut self, key: &str, default: Option<&str>) -> Result<String, String> {
        match self.take(key) {
            Some(v) => Ok(v.to_string()),
            None => default
                .map(str::to_string)
                .ok_or_else(|| format!("missing `{key}=`.")),
        }
    }

    /// `true` or `false`.
    pub fn bool(&mut self, key: &str, default: bool) -> Result<bool, String> {
        match self.take(key) {
            None => Ok(default),
            Some("true") => Ok(true),
            Some("false") => Ok(false),
            Some(v) => Err(format!("`{key}` must be true or false, got `{v}`.")),
        }
    }

    /// A number; `default` of `None` makes the field required.
    pub fn f32(&mut self, key: &str, default: Option<f32>) -> Result<f32, String> {
        let any = self.any_number;
        match self.take(key) {
            Some(v) => v
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite() || any)
                .ok_or_else(|| format!("`{key}` must be a number, got `{v}`.")),
            None => default.ok_or_else(|| format!("missing `{key}=`.")),
        }
    }

    /// A number that counts exactly, or `default` when it's missing.
    pub fn amount(&mut self, key: &str, default: Amount) -> Result<Amount, String> {
        let any = self.any_number;
        let Some(v) = self.take(key) else {
            return Ok(default);
        };
        v.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() || any)
            .map(Amount::from)
            .ok_or_else(|| format!("`{key}` must be a number, got `{v}`."))
    }

    /// An sRGB color, `#rrggbb` or `#rrggbbaa`.
    pub fn color(&mut self, key: &str, default: Option<[u8; 4]>) -> Result<[u8; 4], String> {
        let Some(v) = self.take(key) else {
            return default.ok_or_else(|| format!("missing `{key}=`."));
        };
        parse_color(v)
            .ok_or_else(|| format!("`{key}` must be a color like #ff8800 or #ff880080, got `{v}`."))
    }

    /// The first field that nothing took.
    fn left(&self) -> Option<&str> {
        let mut all = self.pairs.iter().zip(&self.used);
        all.find(|(_, used)| !**used).map(|((k, _), _)| &**k)
    }

    fn finish(self, component: &str) -> Result<(), String> {
        self.left().map_or(Ok(()), |k| Err(no_field(component, k)))
    }
}

/// Parses `#rrggbb` or `#rrggbbaa`.
pub fn parse_color(v: &str) -> Option<[u8; 4]> {
    let hex = v.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([
        byte(0)?,
        byte(2)?,
        byte(4)?,
        if hex.len() == 8 { byte(6)? } else { 255 },
    ])
}

/// Formats a color as the scene format writes it.
pub fn color_text(c: [u8; 4]) -> String {
    let rgb = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    if c[3] == 255 {
        rgb
    } else {
        format!("{rgb}{:02x}", c[3])
    }
}

/// A field type [`scene_component!`](crate::scene_component) can read and write.
pub trait FieldValue: Sized {
    /// Takes `key` from `f`, or returns `default` when it is missing.
    fn read(f: &mut Fields, key: &str, default: Self) -> Result<Self, String>;
    /// The value as written in a scene file.
    fn write(&self) -> String;
    /// The value for rules that pick fields by name.
    fn data(&self) -> FieldData {
        fields::guess(&self.write())
    }
    /// The words it can be, for a type that only takes some.
    const WORDS: Option<&'static str> = None;
    /// The value `data` holds, if it's of this type.
    fn from_data(data: &FieldData) -> Option<Self>;
}

impl FieldValue for f32 {
    fn data(&self) -> FieldData {
        FieldData::Number(*self)
    }
    fn from_data(data: &FieldData) -> Option<Self> {
        match data {
            FieldData::Number(v) => Some(*v),
            _ => None,
        }
    }
    fn read(f: &mut Fields, key: &str, default: Self) -> Result<Self, String> {
        f.f32(key, Some(default))
    }
    fn write(&self) -> String {
        self.to_string()
    }
}

impl FieldValue for [u8; 4] {
    fn read(f: &mut Fields, key: &str, default: Self) -> Result<Self, String> {
        f.color(key, Some(default))
    }
    fn write(&self) -> String {
        color_text(*self)
    }
    fn data(&self) -> FieldData {
        FieldData::Color(*self)
    }
    fn from_data(data: &FieldData) -> Option<Self> {
        match data {
            FieldData::Color(v) => Some(*v),
            _ => None,
        }
    }
}

impl FieldValue for i32 {
    fn data(&self) -> FieldData {
        FieldData::Int(*self)
    }
    fn from_data(data: &FieldData) -> Option<Self> {
        match data {
            FieldData::Int(v) => Some(*v),
            _ => None,
        }
    }
    fn read(f: &mut Fields, key: &str, default: Self) -> Result<Self, String> {
        match f.take(key) {
            None => Ok(default),
            Some(v) => v
                .parse()
                .map_err(|_| format!("`{key}` must be {}, got `{v}`.", default.data().kind())),
        }
    }
    fn write(&self) -> String {
        self.to_string()
    }
}

impl FieldValue for u32 {
    fn data(&self) -> FieldData {
        FieldData::Whole(*self)
    }
    fn from_data(data: &FieldData) -> Option<Self> {
        match data {
            FieldData::Whole(v) => Some(*v),
            _ => None,
        }
    }
    fn read(f: &mut Fields, key: &str, default: Self) -> Result<Self, String> {
        match f.take(key) {
            None => Ok(default),
            Some(v) => v
                .parse()
                .map_err(|_| format!("`{key}` must be a whole number 0 or more, got `{v}`.")),
        }
    }
    fn write(&self) -> String {
        self.to_string()
    }
}

impl FieldValue for bool {
    fn data(&self) -> FieldData {
        FieldData::Bool(*self)
    }
    fn from_data(data: &FieldData) -> Option<Self> {
        match data {
            FieldData::Bool(v) => Some(*v),
            _ => None,
        }
    }
    fn read(f: &mut Fields, key: &str, default: Self) -> Result<Self, String> {
        f.bool(key, default)
    }
    fn write(&self) -> String {
        self.to_string()
    }
}

impl FieldValue for String {
    fn data(&self) -> FieldData {
        FieldData::Text(self.as_str().into())
    }
    fn from_data(data: &FieldData) -> Option<Self> {
        match data {
            FieldData::Text(v) => Some(v.to_string()),
            _ => None,
        }
    }
    fn read(f: &mut Fields, key: &str, default: Self) -> Result<Self, String> {
        f.text(key, Some(&default))
    }
    // Raw text: the scene writer quotes and escapes every value once.
    fn write(&self) -> String {
        self.clone()
    }
}

/// Another thing, or none. Only the engine fills these in, and a save keeps them.
impl FieldValue for Option<Entity> {
    fn data(&self) -> FieldData {
        FieldData::Target(*self)
    }
    fn from_data(data: &FieldData) -> Option<Self> {
        match data {
            FieldData::Target(v) => Some(*v),
            _ => None,
        }
    }
    fn read(f: &mut Fields, key: &str, default: Self) -> Result<Self, String> {
        match f.take(key) {
            None => Ok(default),
            Some("") => Ok(None),
            Some(v) => fields::read_slot(v)
                .map(Some)
                .ok_or(format!("the engine fills in `{key}`, so leave it out.")),
        }
    }
    fn write(&self) -> String {
        self.map_or(String::new(), |e| {
            format!("@{}.{}", e.index(), e.generation())
        })
    }
}

/// Lets a `scene_component!` default be written as a plain literal.
pub trait IntoField<T> {
    /// Converts the literal.
    fn into_field(self) -> T;
}
impl<T: FieldValue> IntoField<T> for T {
    fn into_field(self) -> T {
        self
    }
}
impl IntoField<Amount> for f32 {
    fn into_field(self) -> Amount {
        self.into()
    }
}
impl IntoField<String> for &str {
    fn into_field(self) -> String {
        self.to_string()
    }
}

/// Field access without going through text, for types whose fields are all
/// [`FieldValue`]s. Goes inside an `impl SceneComponent`.
#[doc(hidden)]
#[macro_export]
macro_rules! typed_fields {
    ($start:expr; $($field:ident),*) => {
        #[allow(unused_variables)] // a component with no fields
        fn field(&self, name: &str) -> Option<$crate::fields::FieldData> {
            $(if name == stringify!($field) {
                return Some($crate::scene::FieldValue::data(&self.$field));
            })*
            None
        }
        #[allow(unused_variables)]
        fn set_field(&mut self, name: &str, value: &$crate::fields::FieldData) -> Result<(), String> {
            $(if name == stringify!($field) {
                self.$field = $crate::scene::FieldValue::from_data(value)
                    .ok_or_else(|| $crate::scene::wrong_value(&self.$field, Self::schema(), name, value))?;
                return Ok(());
            })*
            Err($crate::scene::no_field(<Self as $crate::Component>::NAME, name))
        }
        fn from_values(values: &[(&str, $crate::fields::FieldData)]) -> Result<Self, String> {
            let mut c: Self = $start;
            for (name, value) in values {
                c.set_field(name, value)?;
            }
            Ok(c)
        }
    };
}

/// Declares a component that scene files can use, with a default for each
/// field. Field types: `f32`, `u32`, `bool`, `String`, [`Amount`](crate::Amount),
/// and `Option<Entity>` for a thing that the engine fills in.
///
/// ```
/// noir_core::scene_component! {
///     /// Points for each side.
///     #[derive(Copy)]
///     pub struct Score { left: u32 = 0, right: u32 = 0 }
/// }
/// let mut r = noir_core::scene::Registry::new();
/// r.register::<Score>();
/// ```
#[macro_export]
macro_rules! scene_component {
    ($(#[$m:meta])* $vis:vis struct $name:ident { $($field:ident : $ty:ty = $def:expr),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq)]
        $vis struct $name { $(#[doc = concat!("Scene field `", stringify!($field), "`, default `", stringify!($def), "`.")] pub $field: $ty),* }
        impl $crate::Component for $name {
            const NAME: &'static str = stringify!($name);
            fn blank() -> Option<Self> {
                Some(Self::default())
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $crate::scene::IntoField::into_field($def)),* }
            }
        }
        impl $crate::scene::SceneComponent for $name {
            #[allow(unused_variables)] // a component with no fields
            fn from_fields(f: &mut $crate::scene::Fields) -> Result<Self, String> {
                Ok(Self { $($field: $crate::scene::FieldValue::read(f, stringify!($field), $crate::scene::IntoField::into_field($def))?),* })
            }
            fn to_fields(&self) -> Vec<(&'static str, String)> {
                vec![$((stringify!($field), $crate::scene::FieldValue::write(&self.$field))),*]
            }
            fn schema() -> $crate::fields::Schema {
                let _d = Self::default();
                vec![$((stringify!($field), $crate::scene::FieldValue::data(&_d.$field))),*]
            }
            $crate::typed_fields!(Self::default(); $($field),*);
        }
    };
}

/// A component that can be read from and written to a scene file.
pub trait SceneComponent: Component + Sized {
    /// Builds the component from a scene line's fields.
    fn from_fields(f: &mut Fields) -> Result<Self, String>;
    /// Fields in the order they should be written.
    fn to_fields(&self) -> Vec<(&'static str, String)>;

    /// Every field that game rules may use, with its default. Unless a type
    /// says otherwise, these are the fields it writes when given none.
    fn schema() -> Schema {
        let mut none = Fields::from_pairs(Vec::new());
        Self::from_fields(&mut none).map_or(Vec::new(), |c| {
            c.to_fields()
                .into_iter()
                .map(|(name, text)| (name, fields::guess(&text)))
                .collect()
        })
    }

    /// The value of a field, or `None` if there is none by that name.
    fn field(&self, name: &str) -> Option<FieldData> {
        let (_, default) = Self::schema().into_iter().find(|(n, _)| *n == name)?;
        let written = self.to_fields().into_iter().find(|(n, _)| *n == name);
        Some(written.map_or(default.clone(), |(_, text)| {
            default.parse_like(&text).unwrap_or(default)
        }))
    }

    /// Changes one field. The error says why the value can't be used.
    fn set_field(&mut self, name: &str, value: &FieldData) -> Result<(), String> {
        let mut pairs: Vec<(String, String)> = self
            .to_fields()
            .into_iter()
            .filter(|(n, _)| *n != name)
            .map(|(n, v)| (n.to_string(), v))
            .collect();
        pairs.push((name.to_string(), value.text()));
        let mut f = Fields::from_pairs(pairs);
        *self = Self::from_fields(&mut f)?;
        f.finish(Self::NAME)
    }

    /// Builds the component from field values. One that equals its default
    /// counts as left out.
    fn from_values(values: &[(&str, FieldData)]) -> Result<Self, String> {
        let defaults = Self::schema();
        let given = |(n, v): &&(&str, FieldData)| !defaults.iter().any(|(d, dv)| d == n && dv == v);
        let pairs = values
            .iter()
            .filter(given)
            .map(|(n, v)| (n.to_string(), v.text()))
            .collect();
        from_pairs(pairs)
    }
}

/// Builds a component from fields as a scene line writes them, for types
/// that write their own [`SceneComponent::from_values`].
pub fn from_pairs<T: SceneComponent>(pairs: Vec<(String, String)>) -> Result<T, String> {
    let mut f = Fields::from_pairs(pairs);
    let c = T::from_fields(&mut f)?;
    f.finish(T::NAME)?;
    Ok(c)
}

/// The message for a value of the wrong kind.
#[doc(hidden)]
pub fn wrong_value<T: FieldValue>(_: &T, schema: Schema, name: &str, value: &FieldData) -> String {
    match (T::WORDS, value) {
        (Some(words), FieldData::Text(t)) => format!("`{name}` must be {words}, got `{t}`."),
        _ => wrong_kind(schema, name),
    }
}
/// What is wrong when a field gets a value of another kind.
#[doc(hidden)]
pub fn wrong_kind(schema: Schema, name: &str) -> String {
    let kind = schema.iter().find(|(n, _)| *n == name);
    format!(
        "`{name}` must be {}.",
        kind.map_or("something else", |(_, d)| d.kind())
    )
}

/// The one of `options` that is at most two changed, added or missing
/// letters away from `word`, or one for a short word.
pub fn nearest<'a>(word: &str, options: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let word: Vec<char> = word.chars().collect();
    let limit = if word.len() < 4 { 1 } else { 2 };
    let far = |option: &str| {
        let option: Vec<char> = option.chars().collect();
        let mut row: Vec<usize> = (0..=option.len()).collect();
        for (i, a) in word.iter().enumerate() {
            let mut diagonal = std::mem::replace(&mut row[0], i + 1);
            for (j, b) in option.iter().enumerate() {
                let change = diagonal + usize::from(a != b);
                diagonal = row[j + 1];
                row[j + 1] = change.min(row[j] + 1).min(diagonal + 1);
            }
        }
        (row[option.len()], option.len())
    };
    let near = options.into_iter().filter_map(|o| {
        let (far, len) = far(o);
        (far <= limit && far < len).then_some((far, o))
    });
    near.min().map(|(_, o)| o)
}

/// ` Did you mean ...?` for the [`nearest`] of `options`, or nothing.
pub fn did_you_mean<'a>(word: &str, options: impl IntoIterator<Item = &'a str>) -> String {
    nearest(word, options).map_or(String::new(), |o| format!(" Did you mean `{o}`?"))
}

/// The message for a field that isn't there.
#[doc(hidden)]
pub fn no_field(component: &str, name: &str) -> String {
    format!("`{component}` has no field `{name}`.")
}

impl SceneComponent for Position {
    crate::typed_fields!(Position { x: 0.0, y: 0.0 }; x, y);
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Position {
            x: f.f32("x", Some(0.0))?,
            y: f.f32("y", Some(0.0))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![("x", self.x.to_string()), ("y", self.y.to_string())]
    }
}

impl SceneComponent for Velocity {
    crate::typed_fields!(Velocity { x: 0.0, y: 0.0 }; x, y);
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Velocity {
            x: f.f32("x", Some(0.0))?,
            y: f.f32("y", Some(0.0))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![("x", self.x.to_string()), ("y", self.y.to_string())]
    }
}

impl SceneComponent for Text {
    crate::typed_fields!(
        Text { text: String::new(), size: 1.0, color: [255; 4], font: String::new() };
        text, size, color, font
    );
    fn schema() -> crate::fields::Schema {
        crate::fields::schema("text= size=1 color=#ffffff font=")
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Text {
            text: f.text("text", None)?,
            size: f.f32("size", Some(1.0))?,
            color: f.color("color", Some([255; 4]))?,
            font: f.text("font", Some(""))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![
            ("text", self.text.clone()),
            ("size", self.size.to_string()),
            ("color", color_text(self.color)),
        ];
        if !self.font.is_empty() {
            v.push(("font", self.font.clone()));
        }
        v
    }
}

impl SceneComponent for Sprite {
    crate::typed_fields!(Sprite { w: 0.0, h: 0.0, color: [255; 4] }; w, h, color);
    fn schema() -> crate::fields::Schema {
        crate::fields::schema("w=0 h=0 color=#ffffff")
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Sprite {
            w: f.f32("w", None)?,
            h: f.f32("h", None)?,
            color: f.color("color", Some([255; 4]))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("w", self.w.to_string()),
            ("h", self.h.to_string()),
            ("color", color_text(self.color)),
        ]
    }
}

impl SceneComponent for crate::components::Angle {
    fn field(&self, name: &str) -> Option<FieldData> {
        (name == "deg").then(|| FieldData::Number(self.0.to_degrees()))
    }
    fn set_field(&mut self, name: &str, value: &FieldData) -> Result<(), String> {
        match (name, value) {
            ("deg", FieldData::Number(deg)) => {
                self.0 = deg.to_radians();
                Ok(())
            }
            ("deg", _) => Err(wrong_kind(Self::schema(), name)),
            _ => Err(no_field(Self::NAME, name)),
        }
    }
    fn schema() -> crate::fields::Schema {
        crate::fields::schema("deg=0")
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        if f.has("rad") {
            return Ok(Self(f.f32("rad", None)?));
        }
        Ok(Self(f.f32("deg", Some(0.0))?.to_radians()))
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        // Degrees read better, but not every angle survives the trip there and back.
        let deg = self.0.to_degrees();
        if deg.to_radians().to_bits() == self.0.to_bits() {
            vec![("deg", deg.to_string())]
        } else {
            vec![("rad", self.0.to_string())]
        }
    }
}

type Loader = Box<dyn Fn(&mut World, Entity, &mut Fields) -> Result<(), String>>;
type Writer = Box<dyn Fn(&World, Entity) -> Option<Vec<(&'static str, String)>>>;

type Inserter = fn(&mut World, Entity, &[(&str, FieldData)]) -> Result<(), String>;

/// Reaches one component type by the names of its fields.
#[derive(Clone, Copy)]
struct Access {
    schema: fn() -> Schema,
    has: fn(&World, Entity) -> bool,
    entities: fn(&World) -> Vec<Entity>,
    stamp: fn(&World) -> u64,
    changed: fn(&World, u64) -> Option<Vec<u32>>,
    get: fn(&World, Entity, &str) -> Option<FieldData>,
    set: fn(&mut World, Entity, &str, &FieldData) -> Result<(), String>,
    insert: Inserter,
    remove: fn(&mut World, Entity),
}

impl Access {
    fn of<T: SceneComponent>() -> Access {
        Access {
            schema: T::schema,
            has: |w, e| w.get::<T>(e).is_some(),
            entities: World::entities_with::<T>,
            stamp: World::stamp::<T>,
            changed: World::changed_since::<T>,
            get: |w, e, name| w.get::<T>(e)?.field(name),
            set: |w, e, name, value| {
                w.get_mut::<T>(e)
                    .ok_or_else(|| format!("it has no `{}`.", T::NAME))?
                    .set_field(name, value)
            },
            insert: |w, e, values| {
                w.insert(e, T::from_values(values)?);
                Ok(())
            },
            remove: |w, e| {
                w.remove::<T>(e);
            },
        }
    }
}

/// A component of the registry, for rules that pick components and fields
/// by name. It stays quick to use because it's looked up once.
#[derive(Clone)]
pub enum ByName {
    /// A Rust type.
    #[doc(hidden)]
    Rust(RustType),
    /// A component that a game file describes.
    #[doc(hidden)]
    Declared(&'static str),
}

/// What [`ByName`] knows of a Rust type.
#[doc(hidden)]
#[derive(Clone)]
pub struct RustType(Access);

impl ByName {
    /// Whether `e` has the component.
    pub fn has(&self, w: &World, e: Entity) -> bool {
        match self {
            ByName::Rust(t) => (t.0.has)(w, e),
            ByName::Declared(n) => w.declared_place(n).is_some_and(|d| w.has_declared(d, e)),
        }
    }
    /// The entities that have it, sorted.
    pub fn entities(&self, w: &World) -> Vec<Entity> {
        match self {
            ByName::Rust(t) => (t.0.entities)(w),
            ByName::Declared(n) => w
                .declared_place(n)
                .map_or(Vec::new(), |d| w.declared_entities(d)),
        }
    }
    /// The [`World::stamp`] of the component, or 0 if it has none.
    pub fn stamp(&self, w: &World) -> u64 {
        match self {
            ByName::Rust(t) => (t.0.stamp)(w),
            ByName::Declared(_) => 0,
        }
    }
    /// See [`World::changed_since`].
    pub fn changed_since(&self, w: &World, stamp: u64) -> Option<Vec<u32>> {
        match self {
            ByName::Rust(t) => (t.0.changed)(w, stamp),
            ByName::Declared(_) => None,
        }
    }
    /// The value of a field on `e`.
    pub fn get(&self, w: &World, e: Entity, field: &str) -> Option<FieldData> {
        match self {
            ByName::Rust(t) => (t.0.get)(w, e, field),
            ByName::Declared(n) => {
                let place = w.declared_place(n)?;
                let i = w.declared()[place]
                    .schema()
                    .iter()
                    .position(|(name, _)| *name == field)?;
                w.declared_value(place, e, i)
            }
        }
    }
    /// Changes a field on `e`. The error says what is wrong with the value.
    pub fn set(
        &self,
        w: &mut World,
        e: Entity,
        field: &str,
        value: &FieldData,
    ) -> Result<(), String> {
        match self {
            ByName::Rust(t) => (t.0.set)(w, e, field, value),
            ByName::Declared(n) => {
                let place = w
                    .declared_place(n)
                    .ok_or_else(|| format!("`{n}` is not declared."))?;
                let schema = w.declared()[place].schema();
                let i = schema.iter().position(|(name, _)| *name == field);
                let i = i.ok_or_else(|| no_field(n, field))?;
                if !w.has_declared(place, e) {
                    return Err(format!("it has no `{n}`."));
                }
                if w.set_declared_value(place, e, i, value.clone()) {
                    Ok(())
                } else {
                    Err(wrong_kind(w.declared()[place].schema().clone(), field))
                }
            }
        }
    }
    /// Gives `e` the component. Fields left out get their defaults.
    pub fn insert(
        &self,
        w: &mut World,
        e: Entity,
        values: &[(&str, FieldData)],
    ) -> Result<(), String> {
        match self {
            ByName::Rust(t) => (t.0.insert)(w, e, values),
            ByName::Declared(n) => {
                let d = w
                    .declared_named(n)
                    .ok_or_else(|| format!("`{n}` is not declared."))?;
                let mut all: Vec<FieldData> = d.schema().iter().map(|(_, v)| v.clone()).collect();
                for (name, value) in values {
                    let i = d.schema().iter().position(|(field, _)| field == name);
                    let i = i.ok_or_else(|| no_field(n, name))?;
                    if std::mem::discriminant(&all[i]) != std::mem::discriminant(value) {
                        return Err(wrong_kind(d.schema().clone(), name));
                    }
                    all[i] = value.clone();
                }
                w.insert_declared(e, n, all);
                Ok(())
            }
        }
    }
    /// Takes the component off `e`.
    pub fn remove(&self, w: &mut World, e: Entity) {
        match self {
            ByName::Rust(t) => (t.0.remove)(w, e),
            ByName::Declared(n) => {
                if let Some(place) = w.declared_place(n) {
                    w.remove_declared(place, e);
                }
            }
        }
    }
}

/// An entity's components, taken down by [`Registry::keep`].
pub struct Kept {
    /// Its id or name.
    pub name: Option<Name>,
    /// Each component with its fields.
    pub components: Vec<(&'static str, FieldTexts)>,
}

/// A component's fields as a scene file writes them.
pub type FieldTexts = Vec<(&'static str, String)>;

/// Points targets at the entities they name, those in `here` first. Returns
/// the first one that names nothing: its component and the id.
fn resolve(world: &mut World, here: &[Entity]) -> Option<(&'static str, String)> {
    let mut lost = None;
    let targets = world.remove_resource::<Unresolved>();
    for (e, component, field, id) in targets.unwrap_or_default().0 {
        let named = |e: &&Entity| world.get::<Name>(**e).is_some_and(|n| n.0 == id);
        let target = here
            .iter()
            .find(named)
            .copied()
            .or_else(|| find(world, &id));
        if let Some(place) = world.declared_place(component) {
            world.set_declared_value(place, e, field, FieldData::Target(target));
        }
        if target.is_none() && lost.is_none() {
            lost = Some((component, id));
        }
    }
    lost
}

/// Targets that a file names, to look up once all its entities exist.
#[derive(Default)]
struct Unresolved(Vec<(Entity, &'static str, usize, String)>);

struct Entry {
    name: &'static str,
    /// `None` for a component that a game file describes.
    ty: Option<std::any::TypeId>,
    load: Loader,
    write: Writer,
    by_name: ByName,
    /// Its fields, if a game file describes it.
    declared: Option<Schema>,
}

fn load_one<T: SceneComponent>(w: &mut World, e: Entity, f: &mut Fields) -> Result<(), String> {
    let c = T::from_fields(f)?;
    w.insert(e, c);
    Ok(())
}

fn write_one<T: SceneComponent>(w: &World, e: Entity) -> Option<Vec<(&'static str, String)>> {
    w.get::<T>(e).map(T::to_fields)
}

/// The components a scene file may use, in the order files write them.
pub struct Registry {
    entries: Vec<Entry>,
    states: Vec<State>,
    links: Vec<Link>,
    /// How many of the entries are the engine's own.
    engine: usize,
}

/// Rewrites one component's link to another entity's id, by a map from old
/// ids to new.
type Link = Box<dyn Fn(&mut World, Entity, &HashMap<String, String>)>;

/// World state outside components, such as a physics solver's, that a
/// save game must carry: `write` gives it as one line of text (no
/// newlines), `read` puts it back once the entities are loaded.
struct State {
    name: &'static str,
    write: fn(&World) -> Option<String>,
    read: fn(&mut World, &str) -> Result<(), String>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    /// A registry with the built-in components.
    pub fn new() -> Self {
        let mut r = Registry {
            entries: Vec::new(),
            states: Vec::new(),
            links: Vec::new(),
            engine: 0,
        };
        r.register::<Position>()
            .register::<Velocity>()
            .register::<Sprite>()
            .register::<crate::components::Angle>()
            .register::<crate::components::Layer>()
            .register::<crate::components::Anchor>()
            .register::<crate::components::Margin>()
            .register::<crate::levels::Fade>()
            .register::<crate::components::Paragraph>()
            .register::<crate::ui::Button>()
            .register::<crate::ui::Pages>()
            .register::<crate::ui::Page>()
            .register::<crate::ui::Field>()
            .register::<crate::ui::Slider>()
            .register::<crate::ui::List>()
            .register::<crate::components::Camera2d>()
            .register::<crate::components::Light2d>()
            .register::<crate::components::Shadow>()
            .register::<crate::components::Lighting2d>()
            .register::<Text>()
            .register::<crate::input::Move>()
            .register::<crate::aim::Pointer>()
            .register::<crate::aim::Sticks>()
            .register::<crate::time::Time>()
            .register::<crate::time::Always>()
            .register::<crate::tween::Timer>()
            .register::<crate::tween::Tween>()
            .register::<crate::audio::Music>()
            .register::<crate::audio::Volumes>()
            .register::<crate::tilemap::Tilemap>()
            .register::<crate::board::Board>()
            .register::<crate::components::Image>()
            .register::<crate::components::Animation>()
            .register::<crate::particles::Emitter>()
            .register::<crate::space::Transform>()
            .register::<crate::space::Scale>()
            .register::<crate::space::Mesh>()
            .register::<crate::space::Camera3d>()
            .register::<crate::space::Sun>()
            .register::<crate::space::Light>()
            .register::<crate::space::Lod>()
            .register::<crate::space::Sky>()
            .register::<crate::space::Post>()
            .register::<crate::space::Orbit>()
            .register::<crate::space::FirstPerson>()
            .register::<crate::input::Mouse>()
            .register::<crate::input::Screen>()
            .register::<crate::space::Skeleton>()
            .register::<crate::clips::Clips>()
            .register::<crate::components::Line>()
            .register::<crate::components::Ring>()
            .register::<crate::touch::TouchButton>()
            .register::<crate::touch::TouchPad>()
            .register::<crate::attach::Parent>()
            .register::<crate::levels::Keep>()
            .register::<crate::levels::Levels>()
            .register::<crate::levels::Prefab>()
            .register_link::<crate::attach::Parent>(|p| &mut p.of)
            .register_link::<crate::components::Camera2d>(|c| &mut c.target)
            .register_link::<crate::space::Orbit>(|o| &mut o.follow)
            .register_state(
                "level",
                crate::levels::save_current,
                crate::levels::load_current,
            )
            .register_state("over", crate::time::save_over, crate::time::load_over)
            .engine_ends_here();
        r
    }

    /// Adds a component type. Registering the same type twice is fine.
    ///
    /// # Panics
    ///
    /// If another type already uses this name: scene files couldn't tell
    /// them apart, and state hashes would depend on which came first (CORE-2).
    pub fn register<T: SceneComponent>(&mut self) -> &mut Self {
        let ty = std::any::TypeId::of::<T>();
        if self
            .entries
            .iter()
            .any(|e| e.name == T::NAME && e.ty != Some(ty))
        {
            panic!(
                "two component types are named `{}`; rename one (its scene_component! name).",
                T::NAME
            );
        }
        self.entries.retain(|e| e.name != T::NAME);
        self.entries.push(Entry {
            name: T::NAME,
            ty: Some(ty),
            load: Box::new(load_one::<T>),
            write: Box::new(write_one::<T>),
            by_name: ByName::Rust(RustType(Access::of::<T>())),
            declared: None,
        });
        self
    }

    /// Adds a component that a game file describes instead of a Rust type.
    /// The error says why the name can't be used.
    pub fn declare(&mut self, name: &str, schema: Schema) -> Result<&mut Self, String> {
        if self
            .entries
            .iter()
            .any(|e| e.name == name && e.ty.is_some())
        {
            return Err(format!(
                "`{name}` is already a component of the engine. Pick another name."
            ));
        }
        let name = fields::intern(name);
        self.entries.retain(|e| e.name != name);
        let fields = schema.clone();
        self.entries.push(Entry {
            name,
            ty: None,
            load: Box::new(move |w, e, f| {
                w.declare(name, &fields);
                let mut values = Vec::new();
                for (i, (key, default)) in fields.iter().enumerate() {
                    values.push(match default {
                        FieldData::Number(d) => FieldData::Number(f.f32(key, Some(*d))?),
                        FieldData::Amount(d) => FieldData::Amount(f.amount(key, *d)?),
                        FieldData::Whole(d) => FieldData::Whole(FieldValue::read(f, key, *d)?),
                        FieldData::Int(d) => FieldData::Int(FieldValue::read(f, key, *d)?),
                        FieldData::Bool(d) => FieldData::Bool(f.bool(key, *d)?),
                        FieldData::Text(d) => FieldData::Text(f.text(key, Some(d))?.into()),
                        FieldData::Color(d) => FieldData::Color(f.color(key, Some(*d))?),
                        FieldData::Target(_) => {
                            let id = f.text(key, Some(""))?;
                            let slot = fields::read_slot(&id);
                            if slot.is_none() && !id.is_empty() {
                                if w.resource::<Unresolved>().is_none() {
                                    w.insert_resource(Unresolved::default());
                                }
                                let list = w.resource_mut::<Unresolved>().expect("just added");
                                list.0.push((e, name, i, id));
                            }
                            FieldData::Target(slot)
                        }
                    });
                }
                w.insert_declared(e, name, values);
                Ok(())
            }),
            write: Box::new(move |w, e| {
                let place = w.declared_place(name)?;
                let schema = w.declared()[place].schema();
                let text = |v: FieldData| match v {
                    FieldData::Target(t) => fields::target_text(w, t),
                    v => v.text(),
                };
                let field = |(i, (n, _)): (usize, &(&'static str, _))| {
                    Some((*n, text(w.declared_value(place, e, i)?)))
                };
                w.has_declared(place, e)
                    .then(|| schema.iter().enumerate().filter_map(field).collect())
            }),
            by_name: ByName::Declared(name),
            declared: Some(schema),
        });
        Ok(self)
    }

    /// Every component with its fields and their defaults, in registration
    /// order: the engine's, the game's own Rust ones, then declared ones.
    pub fn schemas(&self) -> Vec<(&'static str, Schema)> {
        let schema = |e: &Entry| match (&e.declared, &e.by_name) {
            (Some(s), _) => s.clone(),
            (None, ByName::Rust(t)) => (t.0.schema)(),
            (None, ByName::Declared(_)) => Vec::new(),
        };
        self.entries.iter().map(|e| (e.name, schema(e))).collect()
    }

    /// Says that all components so far are the engine's own. What comes after them is the game's.
    pub fn engine_ends_here(&mut self) -> &mut Self {
        self.engine = self.entries.len();
        self
    }

    /// [`Registry::schemas`] of the game's own components only.
    pub fn game_schemas(&self) -> Vec<(&'static str, Schema)> {
        self.schemas().split_off(self.engine)
    }

    /// [`Registry::schemas`] without the components that a game file describes.
    pub fn engine_schemas(&self) -> Vec<(&'static str, Schema)> {
        let all = self.schemas().into_iter().zip(&self.entries);
        all.filter(|(_, e)| e.declared.is_none())
            .map(|(s, _)| s)
            .collect()
    }

    /// The component called `name`, to use its fields by name.
    pub fn by_name(&self, name: &str) -> Option<ByName> {
        self.entries
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.by_name.clone())
    }

    /// Declares every described component in `world`, also those no entity
    /// of its scene has.
    pub fn declare_in(&self, world: &mut World) {
        for e in &self.entries {
            if let Some(schema) = &e.declared {
                world.declare(e.name, schema);
            }
        }
    }

    /// Adds world state for [`save_game`] to carry. Registering a name
    /// twice replaces it.
    pub fn register_state(
        &mut self,
        name: &'static str,
        write: fn(&World) -> Option<String>,
        read: fn(&mut World, &str) -> Result<(), String>,
    ) -> &mut Self {
        self.states.retain(|s| s.name != name);
        self.states.push(State { name, write, read });
        self
    }

    /// Says that a field of `T` holds another entity's scene id. When a
    /// prefab spawns, its entities get new ids and such fields follow them.
    pub fn register_link<T: Component>(&mut self, field: fn(&mut T) -> &mut String) -> &mut Self {
        self.links.push(Box::new(move |w, e, ids| {
            if let Some(c) = w.get_mut::<T>(e) {
                let id = field(c);
                if let Some(new) = ids.get(id) {
                    *id = new.clone();
                }
            }
        }));
        self
    }

    /// Points `e`'s links at the new ids.
    pub(crate) fn relink(&self, world: &mut World, e: Entity, ids: &HashMap<String, String>) {
        for link in &self.links {
            link(world, e, ids);
        }
    }

    /// The fields of `e`'s component called `name`, as a scene file writes
    /// them, or `None` if it has none.
    pub fn fields(
        &self,
        world: &World,
        e: Entity,
        name: &str,
    ) -> Option<Vec<(&'static str, String)>> {
        (self.entries.iter().find(|x| x.name == name)?.write)(world, e)
    }

    /// Every component of `e` with its fields as a save writes them, to give
    /// back with [`Registry::restore`]. A target is written by slot, so it
    /// still finds its entity.
    pub fn keep(&self, world: &World, e: Entity) -> Kept {
        let fields = |x: &Entry| Some((x.name, (x.write)(world, e)?));
        Kept {
            name: world.get::<Name>(e).cloned(),
            components: self.entries.iter().filter_map(fields).collect(),
        }
    }

    /// Gives `e` the components that [`Registry::keep`] took down.
    pub fn restore(&self, world: &mut World, e: Entity, kept: Kept) {
        if let Some(name) = kept.name {
            world.insert(e, name);
        }
        for (name, fields) in kept.components {
            self.read(world, e, name, fields)
                .expect("a component reads what it wrote");
        }
        resolve(world, &[]);
    }

    /// Gives `e` the component called `name`, from fields as a scene file
    /// writes them. Call [`Registry::find_targets`] after the last one.
    pub fn read(
        &self,
        world: &mut World,
        e: Entity,
        name: &str,
        fields: FieldTexts,
    ) -> Result<(), String> {
        let entry = self.entries.iter().find(|x| x.name == name);
        let entry = entry.ok_or_else(|| format!("unknown component `{name}`."))?;
        let pairs = fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        let mut f = Fields::from_pairs(pairs);
        (entry.load)(world, e, &mut f)?;
        self.finish(name, &f)
    }

    /// Refuses a field that `component` doesn't have, and says which others have it.
    fn finish(&self, component: &str, f: &Fields) -> Result<(), String> {
        let Some(field) = f.left() else {
            return Ok(());
        };
        let has = |(name, schema): (&str, Schema)| {
            let there = schema.iter().any(|(n, _)| *n == field);
            there.then(|| format!("`{name}`"))
        };
        let owners: Vec<_> = self.schemas().into_iter().filter_map(has).collect();
        let own = self.schemas().into_iter().find(|(n, _)| *n == component);
        let own: Vec<_> = own
            .iter()
            .flat_map(|(_, s)| s.iter().map(|(name, _)| *name))
            .collect();
        let near = did_you_mean(field, own.iter().copied());
        let list = match own.len() {
            0 => " It has none.".to_string(),
            1 => format!(" Its field is {}.", own[0]),
            _ => format!(" Its fields are {}.", own.join(", ")),
        };
        let list = if near.is_empty() { list } else { String::new() };
        let hint = match owners.len() {
            1 => format!(" {} has one.", owners[0]),
            2 | 3 => format!(" {} have one.", owners.join(" and ")),
            _ => near,
        };
        Err(no_field(component, field) + &hint + &list)
    }

    /// Points the targets that [`Registry::read`] found at the entities they name.
    pub fn find_targets(&self, world: &mut World) {
        resolve(world, &[]);
    }

    /// Every registered component name, in registration order.
    pub fn names(&self) -> Vec<&'static str> {
        self.entries.iter().map(|e| e.name).collect()
    }
}

/// A loaded scene: its world plus the settings that came before the first
/// entity.
pub struct Scene {
    /// The entities and their components.
    pub world: World,
    /// Width and height of the visible area, in world units.
    pub view: [f32; 2],
    /// Background color, sRGB.
    pub clear: [u8; 4],
    /// The `gravity` line, in world units per second squared, y down.
    pub gravity: Option<[f32; 2]>,
    /// `bind` lines: each action and the keys that trigger it, in file order.
    pub binds: Vec<(String, Vec<String>)>,
    /// The `window` line: how the desktop window opens.
    pub window: WindowSettings,
    /// What the file says that has no effect, for `noir check`.
    pub doubts: Vec<String>,
}

/// How a game's desktop window opens, from the scene's `window` line:
/// `window title="Block Hop" w=1280 h=720 fullscreen=false vsync=true`.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowSettings {
    /// The title bar's text.
    pub title: String,
    /// Width and height in logical pixels (before display scaling).
    pub size: [u32; 2],
    /// Borderless fullscreen on the current display.
    pub fullscreen: bool,
    /// Wait for the display between frames; `false` draws as fast as it can.
    pub vsync: bool,
}

impl Default for WindowSettings {
    fn default() -> Self {
        WindowSettings {
            title: "NoirEngine".into(),
            size: [960, 540],
            fullscreen: false,
            vsync: true,
        }
    }
}

/// Checks that `file`, a path a scene or model names, stays inside the
/// folder it's relative to: no absolute path, drive or `..`. A downloaded
/// scene, prefab or model then can't read files elsewhere on the disk.
// shortcut: lexical only, so a symlink inside the game folder can still point out; canonicalize if games ever ship symlinks.
pub fn inside_folder(file: &str) -> Result<(), String> {
    // The same rules on every OS: a game folder moves between machines, so `\\` is a
    // separator and drive letters (`C:`) and UNC paths (`\\\\server`) are refused on Linux too.
    let ok = !file.is_empty()
        && !file.starts_with(['/', '\\'])
        && !file.contains(':')
        && file.split(['/', '\\']).all(|part| part != "..");
    if ok {
        Ok(())
    } else {
        Err(format!(
            "`{file}` leaves the game's folder. Paths must be relative and inside it, with no `..`, drive or leading `/`."
        ))
    }
}

/// The scene's `view` setting as a world resource, for systems that need to
/// know how much of the world is on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewSize(pub [f32; 2]);

/// The scene's `clear` setting as a world resource, so it changes with the
/// scene being played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClearColor(pub [u8; 4]);

/// The running scene's `gravity` line, a resource that 2D physics reads.
/// Without the line, physics uses its own default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneGravity(pub Option<[f32; 2]>);

/// View size when a scene has no `view` line.
pub const DEFAULT_VIEW: [f32; 2] = [320.0, 180.0];
/// Background when a scene has no `clear` line.
pub const DEFAULT_CLEAR: [u8; 4] = [16, 16, 24, 255];

/// Parses `text` into a fresh world seeded with `seed`.
pub fn load(text: &str, registry: &Registry, seed: u64) -> Result<Scene, SceneError> {
    load_with(text, registry, seed, &|_| {
        Err("this scene was loaded from text, so it can't include files.".into())
    })
}

/// Like [`load`], with `include` giving the text of a file that an
/// `include FILE` line names (relative to the scene).
pub fn load_with(
    text: &str,
    registry: &Registry,
    seed: u64,
    include: &dyn Fn(&str) -> Result<String, String>,
) -> Result<Scene, SceneError> {
    let added = load_inner(text, registry, World::new(seed), true, include, &[], "")?;
    if !added.is_save {
        added.check_parents(|_| false)?;
    }
    let is_save = added.is_save;
    let mut scene = added.scene;
    if !is_save {
        scene.doubts = crate::attach::misplaced(&scene.world);
        scene
            .doubts
            .extend(crate::components::no_shadow(&scene.world));
        crate::attach::attach(&mut scene.world);
    }
    // Aim Orbit and FirstPerson cameras now, so frame 0 isn't drawn looking
    // at the origin. With no input this moves nothing, and every step aims them again.
    crate::space::cameras(&mut scene.world);
    Ok(scene)
}

/// How the message about a component that nobody registered starts.
const UNKNOWN: &str = "unknown component";

/// Every mistake in `text`, in the order of its lines, and the scene without
/// them. With `known` false, components that `registry` doesn't have are left
/// out without a word, because the rules that declare them can't be read.
pub fn mistakes(
    text: &str,
    registry: &Registry,
    include: &dyn Fn(&str) -> Result<String, String>,
    known: bool,
) -> (Vec<SceneError>, Option<Scene>) {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let mut found: Vec<SceneError> = Vec::new();
    let read = |lines: &[String]| load_with(&lines.join("\n"), registry, 0, include);
    let mut last = read(&lines);
    // shortcut: it reads the scene again for each mistake, so it stops after 100 of them.
    while let Err(e) = &last
        && found.len() < 100
    {
        let e = e.clone();
        let at = e.line - 1;
        let line = lines.get(at).cloned().unwrap_or_default();
        if known || !e.message.starts_with(UNKNOWN) {
            found.push(e.clone());
        }
        if e.message.contains(HEADER) {
            break;
        }
        // The change that leaves the most of the line and that nothing else is wrong with afterwards.
        let better = repairs(line.trim(), at, registry)
            .into_iter()
            .find_map(|r| {
                lines[at] = r;
                let now = read(&lines);
                let better = now.as_ref().err().is_none_or(|n| n.line != e.line);
                better.then_some(now)
            });
        match better {
            Some(now) => last = now,
            None => break,
        }
    }
    found.sort_by_key(|e| e.line);
    (found, last.ok())
}

/// What a line with a mistake may have meant, so that the lines after it
/// can still be checked.
fn repairs(line: &str, at: usize, registry: &Registry) -> Vec<String> {
    if line.starts_with('[') {
        return vec![format!("[line_{}]", at + 1)];
    }
    let mut words = line.split_whitespace();
    let word = words.next().unwrap_or_default();
    let mut out = Vec::new();
    if word == "bind"
        && let Some(action) = words.next()
    {
        out.push(format!("bind {action} Enter"));
    }
    let near = nearest(word, registry.names());
    if let Some(near) = near {
        out.push(line.replacen(word, near, 1));
        // Without one of its fields.
        let tokens = tokenize(line).unwrap_or_default();
        for i in 1..tokens.len() {
            let mut left = vec![near.to_string()];
            for (_, token) in tokens.iter().enumerate().skip(1).filter(|(j, _)| *j != i) {
                let (key, value) = token.split_once('=').unwrap_or((token, ""));
                left.push(format!("{key}={}", quote(value)));
            }
            out.push(left.join(" "));
        }
        out.push(near.to_string());
    }
    out.push(String::new());
    out
}

/// Adds `text`'s entities to a world that already has some. Paths in it are
/// relative to `folder`. An error loses the world, so try the text on an
/// empty one first.
pub(crate) fn load_into(
    world: World,
    text: &str,
    registry: &Registry,
    include: &dyn Fn(&str) -> Result<String, String>,
    folder: &str,
) -> Result<Added, SceneError> {
    load_inner(text, registry, world, false, include, &[], folder)
}

/// What loading a scene's text gave.
pub(crate) struct Added {
    /// The world it was loaded into, and its settings.
    pub(crate) scene: Scene,
    /// The entities it added, in file order.
    pub(crate) entities: Vec<Entity>,
    /// The line of each `Parent`.
    parents: Vec<(usize, Entity)>,
    first: Prefab,
    is_save: bool,
}

impl Added {
    /// Checks that every parent is in the world, or is an id `known` says will be.
    pub(crate) fn check_parents(&self, known: impl Fn(&str) -> bool) -> Result<(), SceneError> {
        if self.parents.is_empty() {
            return Ok(());
        }
        let w = &self.scene.world;
        let ids: HashSet<&str> = w
            .query::<Name>()
            .into_iter()
            .map(|(_, n)| n.0.as_str())
            .collect();
        for (line, e) in &self.parents {
            let of = &w.get::<crate::attach::Parent>(*e).expect("it loaded").of;
            if !ids.contains(of.as_str()) && !known(of) {
                return Err(SceneError {
                    line: *line,
                    message: format!("Parent: no entity `{of}` in this scene. Check `of=`."),
                });
            }
        }
        let looped = crate::attach::looped(w);
        match self.parents.iter().find(|(_, e)| Some(*e) == looped) {
            Some((line, _)) => Err(SceneError {
                line: *line,
                message: "Parent: these parents form a loop, so none of them has a place.".into(),
            }),
            None => Ok(()),
        }
    }
}

/// The folder part of a path, with its last separator: `levels/`, or nothing.
pub(crate) fn folder(file: &str) -> &str {
    file.rfind(['/', '\\']).map_or("", |i| &file[..=i])
}

/// Makes the files that `pairs` name relative to `folder`'s parent.
fn rebase(pairs: &mut [(String, String)], folder: &str) {
    for (k, v) in pairs.iter_mut() {
        if !folder.is_empty() && matches!(k.as_str(), "file" | "font" | "image") && !v.is_empty() {
            *v = format!("{folder}{v}");
        }
    }
}

/// Each component of a scene's first entity, with the fields its lines
/// gave (after merging over an include): what including that scene copies.
type Prefab = Vec<(&'static str, Vec<(String, String)>)>;

/// How deep includes may nest.
const MAX_INCLUDE_DEPTH: usize = 8;

fn load_inner(
    text: &str,
    registry: &Registry,
    world: World,
    // Whether `world` is new, so a `save` may fill it.
    fresh: bool,
    include: &dyn Fn(&str) -> Result<String, String>,
    // The files being included, outermost first, to catch a loop.
    chain: &[&str],
    folder_of: &str,
) -> Result<Added, SceneError> {
    let mut entities = Vec::new();
    let mut parents = Vec::new();
    let mut scene = Scene {
        world,
        view: DEFAULT_VIEW,
        clear: DEFAULT_CLEAR,
        gravity: None,
        binds: Vec::new(),
        window: WindowSettings::default(),
        doubts: Vec::new(),
    };
    let mut current: Option<(Entity, Vec<&'static str>)> = None;
    let mut ids: HashSet<String> = HashSet::new();
    let mut header = false;
    // Components the current entity got from `include`, for overrides to merge into.
    let mut base: Prefab = Vec::new();
    let mut first: Prefab = Vec::new();
    // From a `save` line: the live entities to fill, in index order.
    let mut saved: Option<std::collections::VecDeque<Entity>> = None;
    let mut states: Vec<(usize, &State, &str)> = Vec::new();
    registry.declare_in(&mut scene.world);
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let err = |message: String| SceneError {
            line: i + 1,
            message,
        };
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !header {
            if line != HEADER {
                return Err(err(format!("the first line must be `{HEADER}`.")));
            }
            header = true;
            continue;
        }
        if let Some(id) = line.strip_prefix('[') {
            let id = id
                .strip_suffix(']')
                .ok_or_else(|| err(format!("`{line}` needs a closing `]`.")))?;
            let next =
                |saved: &mut Option<std::collections::VecDeque<Entity>>, w: &mut World| match saved
                {
                    Some(live) => live.pop_front().ok_or_else(|| {
                        err("this save lists more entities than its `slots` hold.".into())
                    }),
                    None => Ok(w.spawn()),
                };
            // In a save, `[~]` has no name and `[~"Enemy 1"]` one that a scene couldn't
            // give it: any text, and as many times as the game used it.
            if let Some(name) = id.strip_prefix('~')
                && saved.is_some()
            {
                let e = next(&mut saved, &mut scene.world)?;
                match tokenize(name).map_err(err)?.as_slice() {
                    [] => {}
                    [name] => scene.world.insert(e, Name(name.clone())),
                    _ => return Err(err(format!("`{line}` needs one name in quotes."))),
                }
                entities.push(e);
                current = Some((e, Vec::new()));
                base.clear();
                continue;
            }
            if !valid_id(id) {
                return Err(err(format!("id `{id}` may only use a-z, 0-9 and _.")));
            }
            if !ids.insert(id.to_string()) {
                return Err(err(format!("id `{id}` is used twice; ids must be unique.")));
            }
            let e = next(&mut saved, &mut scene.world)?;
            scene.world.insert(e, Name(id.to_string()));
            entities.push(e);
            current = Some((e, Vec::new()));
            base.clear();
            continue;
        }
        let tokens = tokenize(line).map_err(err)?;
        let word = tokens[0].as_str();
        let rest: Vec<&str> = tokens[1..].iter().map(String::as_str).collect();
        let Some((e, seen)) = &mut current else {
            match (word, rest.as_slice()) {
                ("view", [w, h]) => {
                    let n = |s: &str| s.parse::<f32>().ok().filter(|n| *n > 0.0);
                    scene.view = [
                        n(w).ok_or_else(|| {
                            err(format!("view width must be a positive number, got `{w}`."))
                        })?,
                        n(h).ok_or_else(|| {
                            err(format!("view height must be a positive number, got `{h}`."))
                        })?,
                    ];
                }
                ("gravity", [x, y]) => {
                    let n = |s: &str| {
                        s.parse::<f32>()
                            .ok()
                            .filter(|n| n.is_finite())
                            .ok_or_else(|| {
                                err(format!(
                                    "gravity must be two numbers, across and down, got `{s}`."
                                ))
                            })
                    };
                    scene.gravity = Some([n(x)?, n(y)?]);
                }
                ("save", _) if !fresh => {
                    return Err(err(
                        "a save game can't be a level or a prefab; load it as the main scene."
                            .into(),
                    ));
                }
                ("save", pairs) => {
                    if saved.is_some() || !ids.is_empty() {
                        return Err(err("`save` must come once, before the first entity.".into()));
                    }
                    let get = |k: &str| {
                        pairs
                            .iter()
                            .find_map(|p| p.strip_prefix(k)?.strip_prefix('='))
                            .ok_or_else(|| err(format!("`save` needs `{k}=`.")))
                    };
                    let nums = |k: &str| -> Result<Vec<u64>, SceneError> {
                        let v = get(k)?;
                        if v.is_empty() {
                            return Ok(Vec::new());
                        }
                        v.split(',')
                            .map(|n| {
                                n.parse().map_err(|_| {
                                    err(format!("`{k}` must be numbers split by commas."))
                                })
                            })
                            .collect()
                    };
                    let one = |k: &str| -> Result<u64, SceneError> {
                        get(k)?
                            .parse()
                            .map_err(|_| err(format!("`{k}` must be a whole number.")))
                    };
                    let rng = nums("rng")?;
                    let [state, inc] = rng[..] else {
                        return Err(err("`rng` must be two numbers.".into()));
                    };
                    let narrow = |v: Vec<u64>| v.into_iter().map(|n| n as u32).collect::<Vec<_>>();
                    let mut world = World::new(one("seed")?);
                    world.rng = crate::Rng::from_state([state, inc]);
                    let live = world
                        .restore_slots(one("frame")?, narrow(nums("slots")?), narrow(nums("free")?))
                        .map_err(err)?;
                    scene.world = world;
                    registry.declare_in(&mut scene.world);
                    saved = Some(live.into());
                }
                ("state", [name, data]) if saved.is_some() => {
                    let s = registry
                        .states
                        .iter()
                        .find(|s| s.name == *name)
                        .ok_or_else(|| err(format!("unknown state `{name}`.")))?;
                    let data = raw.trim().rsplit_once(' ').map_or("", |(_, d)| d);
                    states.push((i + 1, s, data));
                }
                ("clear", [c]) => {
                    let mut f = Fields {
                        pairs: vec![("clear".into(), (*c).into())],
                        used: vec![false],
                        any_number: saved.is_some(),
                    };
                    scene.clear = f.color("clear", None).map_err(err)?;
                }
                ("window", pairs) => {
                    let mut f = Fields {
                        used: vec![false; pairs.len()],
                        any_number: saved.is_some(),
                        pairs: pairs
                            .iter()
                            .map(|p| {
                                p.split_once('=')
                                    .map(|(k, v)| (k.to_string(), v.to_string()))
                                    .ok_or_else(|| {
                                        err(format!("`{p}` must be key=value, e.g. `w=1280`."))
                                    })
                            })
                            .collect::<Result<_, _>>()?,
                    };
                    let d = WindowSettings::default();
                    let side = |f: &mut Fields, k: &str, d: u32| -> Result<u32, SceneError> {
                        let v = f.f32(k, Some(d as f32)).map_err(err)?;
                        if v.fract() != 0.0 || !(64.0..=16384.0).contains(&v) {
                            return Err(err(format!(
                                "window `{k}` must be a whole number of pixels from 64 to 16384, got `{v}`."
                            )));
                        }
                        Ok(v as u32)
                    };
                    scene.window = WindowSettings {
                        title: f.text("title", Some(&d.title)).map_err(err)?,
                        size: [side(&mut f, "w", d.size[0])?, side(&mut f, "h", d.size[1])?],
                        fullscreen: f.bool("fullscreen", d.fullscreen).map_err(err)?,
                        vsync: f.bool("vsync", d.vsync).map_err(err)?,
                    };
                    f.finish("window").map_err(err)?;
                }
                ("bind", [action, keys @ ..]) if !keys.is_empty() => {
                    if !crate::input::valid_action(action) {
                        return Err(err(format!(
                            "action `{action}`: use lowercase letters, digits and _, e.g. `bind move_left A Left`."
                        )));
                    }
                    let keys = keys
                        .iter()
                        .map(|k| {
                            crate::input::key_name(k).ok_or_else(|| {
                                err(format!(
                                    "unknown key `{k}`. Keys are A-Z, 0-9 and {}.",
                                    crate::input::NAMED_KEYS.join(", ")
                                ))
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    match scene.binds.iter_mut().find(|(a, _)| a == action) {
                        Some((_, ks)) => ks.extend(keys),
                        None => scene.binds.push((action.to_string(), keys)),
                    }
                }
                _ => {
                    return Err(err(format!(
                        "`{line}` is not a setting. Before the first `[id]`, use `view W H`, `clear #rrggbb`, `gravity X Y`, `window title=... w=... h=...` or `bind ACTION KEY...`."
                    )));
                }
            }
            continue;
        };
        if word == "include" {
            let [file] = rest.as_slice() else {
                return Err(err(
                    "`include` takes one file, e.g. `include enemy.scene`.".into()
                ));
            };
            if !seen.is_empty() || !base.is_empty() {
                return Err(err("`include` must be the first line of an entity.".into()));
            }
            let mut chain = chain.to_vec();
            chain.push(file);
            if chain[..chain.len() - 1].contains(file) {
                return Err(err(format!("includes loop: {}.", chain.join(" includes "))));
            }
            if chain.len() > MAX_INCLUDE_DEPTH {
                return Err(err(format!(
                    "includes nest deeper than {MAX_INCLUDE_DEPTH}."
                )));
            }
            let text = include(file).map_err(|m| err(format!("include `{file}`: {m}")))?;
            // A prefab's own includes and files are relative to the prefab (TEST-2).
            let folder = folder(file);
            let nested = |f: &str| include(&format!("{folder}{f}"));
            let prefab = load_inner(&text, registry, World::new(0), true, &nested, &chain, "")
                .map_err(|m| err(format!("in `{file}`, {m}")))?;
            if prefab.scene.world.entities().is_empty() {
                return Err(err(format!("`{file}` has no entity to include.")));
            }
            for (name, mut pairs) in prefab.first {
                rebase(&mut pairs, folder);
                if name == "Parent" {
                    parents.push((i + 1, *e));
                }
                let entry = registry
                    .entries
                    .iter()
                    .find(|en| en.name == name)
                    .expect("it loaded");
                let mut f = Fields {
                    used: vec![false; pairs.len()],
                    any_number: saved.is_some(),
                    pairs: pairs.clone(),
                };
                rebase(&mut f.pairs, folder_of);
                (entry.load)(&mut scene.world, *e, &mut f)
                    .map_err(|m| err(format!("{name}: {m}")))?;
                if ids.len() + usize::from(saved.is_some()) <= 1 {
                    first.push((name, pairs.clone()));
                }
                base.push((name, pairs));
            }
            continue;
        }
        let entry = registry
            .entries
            .iter()
            .find(|en| en.name == word)
            .ok_or_else(|| {
                err(match nearest(word, registry.names()) {
                    Some(near) => format!("{UNKNOWN} `{word}`. Did you mean `{near}`?"),
                    None => format!(
                        "{UNKNOWN} `{word}`. Known: {}.",
                        registry.names().join(", ")
                    ),
                })
            })?;
        if seen.contains(&entry.name) {
            return Err(err(format!("`{word}` appears twice on this entity.")));
        }
        seen.push(entry.name);
        if entry.name == "Parent" {
            parents.retain(|(_, child)| child != e);
            parents.push((i + 1, *e));
        }
        let mut pairs = Vec::new();
        for kv in rest {
            let (k, v) = kv
                .split_once('=')
                .ok_or_else(|| err(format!("`{kv}` should be key=value.")))?;
            if pairs.iter().any(|(pk, _): &(String, String)| pk == k) {
                return Err(err(format!("field `{k}` is given twice.")));
            }
            pairs.push((k.to_string(), v.to_string()));
        }
        // Over an included component: its fields, with these replacing the ones they name.
        if let Some((_, inherited)) = base.iter().find(|(n, _)| *n == entry.name) {
            let mine = std::mem::take(&mut pairs);
            pairs = inherited
                .iter()
                .filter(|(k, _)| !mine.iter().any(|(m, _)| m == k))
                .cloned()
                .collect();
            pairs.extend(mine);
        }
        if ids.len() + usize::from(saved.is_some()) <= 1 {
            first.retain(|(n, _)| *n != entry.name);
            first.push((entry.name, pairs.clone()));
        }
        let used = vec![false; pairs.len()];
        let mut fields = Fields {
            pairs,
            used,
            any_number: saved.is_some(),
        };
        rebase(&mut fields.pairs, folder_of);
        (entry.load)(&mut scene.world, *e, &mut fields).map_err(|m| err(format!("{word}: {m}")))?;
        registry.finish(word, &fields).map_err(err)?;
    }
    if !header {
        return Err(SceneError {
            line: 1,
            message: format!("empty file; it must start with `{HEADER}`."),
        });
    }
    let is_save = saved.is_some();
    if saved.is_some_and(|live| !live.is_empty()) {
        return Err(SceneError {
            line: text.lines().count(),
            message: "this save lists fewer entities than its `slots` hold.".into(),
        });
    }
    // An included file's targets are looked up by the file that includes it.
    if let Some((component, id)) = resolve(&mut scene.world, &entities)
        && chain.is_empty()
    {
        let line = text.lines().position(|l| {
            let mut words = l.split_whitespace();
            words.next() == Some(component) && words.any(|w| w.ends_with(&format!("={id}")))
        });
        return Err(SceneError {
            line: line.map_or(1, |i| i + 1),
            message: format!("{component}: no entity `{id}` in this scene."),
        });
    }
    scene.world.insert_resource(ViewSize(scene.view));
    scene.world.insert_resource(ClearColor(scene.clear));
    scene.world.insert_resource(SceneGravity(scene.gravity));
    for (line, s, data) in states {
        (s.read)(&mut scene.world, data).map_err(|message| SceneError {
            line,
            message: format!("state {}: {message}", s.name),
        })?;
    }
    Ok(Added {
        scene,
        entities,
        parents,
        first,
        is_save,
    })
}

/// Writes the whole running world as scene text: every live entity, named
/// or not, plus the frame, random state and entity ids, so loading it gives
/// a world with the same [`World::state_hash`] that plays on the same way.
/// Only registered components are written, and resources are not, so
/// physics rebuilds its solver state on the next step.
pub fn save_game(scene: &Scene, registry: &Registry) -> String {
    let w = &scene.world;
    let (generations, free) = w.slots();
    let list = |v: &[u32]| v.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    let [state, inc] = w.rng.state();
    // A game that changed levels shows the new one's view and background.
    let view = w.resource::<ViewSize>().map_or(scene.view, |v| v.0);
    let clear = w.resource::<ClearColor>().map_or(scene.clear, |c| c.0);
    let gravity = w.resource::<SceneGravity>().map_or(scene.gravity, |g| g.0);
    let mut out = save_head(scene, view, clear, gravity);
    out += &format!(
        "save frame={} seed={} rng={state},{inc} slots={} free={}\n",
        w.frame(),
        w.seed(),
        list(&generations),
        list(free)
    );
    for s in &registry.states {
        if let Some(data) = (s.write)(w) {
            out += &format!("state {} {data}\n", s.name);
        }
    }
    let mut used = HashSet::new();
    for e in w.entities() {
        match w.get::<Name>(e) {
            Some(Name(id)) if valid_id(id) && used.insert(id) => out += &format!("\n[{id}]\n"),
            Some(Name(id)) => out += &format!("\n[~{}]\n", quote(id)),
            None => out += "\n[~]\n",
        }
        out += &entity_lines(w, e, registry);
    }
    out
}

/// Whether a scene may name an entity `id`.
pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn save_head(scene: &Scene, view: [f32; 2], clear: [u8; 4], gravity: Option<[f32; 2]>) -> String {
    let mut out = format!(
        "{HEADER}\nview {} {}\nclear {}\n",
        view[0],
        view[1],
        color_text(clear)
    );
    if let Some([x, y]) = gravity {
        out += &format!("gravity {x} {y}\n");
    }
    let w = &scene.window;
    if *w != WindowSettings::default() {
        out += &format!(
            "window title={} w={} h={} fullscreen={} vsync={}\n",
            quote(&w.title),
            w.size[0],
            w.size[1],
            w.fullscreen,
            w.vsync
        );
    }
    for (action, keys) in &scene.binds {
        out += &format!("bind {action} {}\n", keys.join(" "));
    }
    out
}

fn entity_lines(world: &World, e: Entity, registry: &Registry) -> String {
    let mut out = String::new();
    for entry in &registry.entries {
        if let Some(fields) = (entry.write)(world, e) {
            let kv: Vec<String> = fields
                .into_iter()
                .map(|(k, v)| format!("{k}={}", quote(&v)))
                .collect();
            out += &format!("{} {}\n", entry.name, kv.join(" ")).replace(" \n", "\n");
        }
    }
    out
}

/// Writes every named entity back as scene text, in entity order. Loading
/// the result gives the same world, as long as names are scene ids used once
/// and numbers are finite, as in any scene file. [`save_game`] takes any world.
pub fn save(scene: &Scene, registry: &Registry) -> String {
    let mut out = save_head(scene, scene.view, scene.clear, scene.gravity);
    for e in scene.world.entities() {
        let Some(Name(id)) = scene.world.get::<Name>(e) else {
            continue;
        };
        out += &format!("\n[{id}]\n");
        out += &entity_lines(&scene.world, e, registry);
    }
    out
}

/// Splits a line on whitespace; `"..."` keeps spaces, with `\"`, `\\`
/// and `\n` (a line break) inside.
pub fn tokenize(line: &str) -> Result<Vec<String>, String> {
    let (mut out, mut cur, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => (quoted, any) = (!quoted, true),
            '\\' if quoted => cur.push(match chars.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some(c) => c,
                None => return Err("a line can't end with `\\`.".into()),
            }),
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if quoted {
        return Err("a `\"` is never closed on this line.".into());
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

/// Quotes a value when it needs it to survive [`tokenize`].
pub fn quote(v: &str) -> String {
    if !v.is_empty()
        && !v
            .chars()
            .any(|c| c.is_whitespace() || c == '"' || c == '\\')
    {
        return v.to_string();
    }
    format!(
        "\"{}\"",
        v.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    )
}

/// The entity whose scene id is `id`.
pub fn find(world: &World, id: &str) -> Option<Entity> {
    world
        .query::<Name>()
        .into_iter()
        .find(|(_, n)| n.0 == id)
        .map(|(e, _)| e)
}

/// Sets the `Text` of the entity whose scene id is `id`, if it has one.
pub fn set_text(world: &mut World, id: &str, text: &str) {
    if let Some(e) = find(world, id)
        && let Some(t) = world.get_mut::<Text>(e)
    {
        t.text = text.into();
    }
}

/// Built-in system: moves every entity by its velocity each frame.
pub fn motion(world: &mut World) {
    motion_except(world, &[]);
}

/// [`motion`] for all but the entities whose slots have a bit in `skip`.
pub fn motion_except(world: &mut World, skip: &[u64]) {
    let dt = crate::time::pace(world).dt;
    // These go at the normal speed, so they take their steps one by one when the rest doesn't.
    let always = match dt == FIXED_DT {
        true => Vec::new(),
        false => world.view::<crate::time::Always>().has().to_vec(),
    };
    let bits = |set: &[u64], i: usize| set.get(i).copied().unwrap_or(0);
    let v = world.take_rows::<Velocity>();
    let mut p = world.take_rows::<Position>();
    let step = |p: &mut Position, v: &Velocity, dt: f32| {
        p.x += v.x * dt;
        p.y += v.y * dt;
    };
    let (ps, vs) = (p.data.as_chunks_mut::<64>().0, v.data.as_chunks::<64>().0);
    for (i, (ps, vs)) in ps.iter_mut().zip(vs).enumerate() {
        let all = p.has[i] & v.has[i] & !bits(skip, i);
        for slot in slots(&[all & bits(&always, i)]) {
            step(&mut ps[slot], &vs[slot], FIXED_DT);
        }
        let moves = all & !bits(&always, i);
        if moves == u64::MAX {
            // All 64, so the compiler can do several at once.
            for (p, v) in ps.iter_mut().zip(vs) {
                step(p, v, dt);
            }
        } else {
            for slot in slots(&[moves]) {
                step(&mut ps[slot], &vs[slot], dt);
            }
        }
    }
    world.put_rows(v);
    world.put_rows(p);
    world.moved();
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::scene_component! {
        struct Label { text: String = "", file: String = "" }
    }

    #[test]
    fn prefab_includes_and_files_are_relative_to_the_prefab() {
        // TEST-2: a nested include and its image were looked up from the top scene's folder.
        let files = |f: &str| match f {
            "prefabs/enemy.scene" => Ok("noir-scene 1\n[e]\ninclude parts/body.scene\n".into()),
            "prefabs/parts/body.scene" => {
                Ok("noir-scene 1\n[b]\nPosition x=1 y=2\nImage file=ship.png\n".into())
            }
            other => Err(format!("no file `{other}`")),
        };
        let t = "noir-scene 1\n[a]\ninclude prefabs/enemy.scene\n";
        let s = load_with(t, &Registry::new(), 0, &files).unwrap();
        let img = s
            .world
            .get::<crate::components::Image>(find(&s.world, "a").unwrap())
            .unwrap();
        assert_eq!(img.file, "prefabs/parts/ship.png");
    }

    #[test]
    fn a_field_of_another_component_is_pointed_to() {
        let said = |line: &str| {
            let t = format!("noir-scene 1\n[a]\n{line}\n");
            load_with(&t, &Registry::new(), 0, &|_| Err(String::new()))
                .err()
                .unwrap()
                .message
        };
        assert_eq!(
            said("Mesh shape=box scale=2"),
            "`Mesh` has no field `scale`. `Transform` has one."
        );
        assert_eq!(
            said("Mesh shpe=box"),
            "`Mesh` has no field `shpe`. Did you mean `shape`?"
        );
        // Too many have an `x` for that to help.
        assert_eq!(
            said("Mesh x=2"),
            "`Mesh` has no field `x`. Its fields are shape, file, color, metallic, roughness, lit."
        );
    }

    #[test]
    fn first_person_cameras_are_aimed_on_load() {
        // Frame 0 used to look from the camera straight down at the origin.
        let t = "noir-scene 1\n[cam]\nCamera3d x=0 y=1.6 z=0\nFirstPerson\n";
        let s = load(t, &Registry::new(), 0).unwrap();
        let cam = s
            .world
            .get::<crate::space::Camera3d>(find(&s.world, "cam").unwrap())
            .unwrap();
        assert_eq!((cam.tx, cam.ty, cam.tz), (0.0, 1.6, -1.0));
    }

    #[test]
    fn text_fields_survive_save_and_load() {
        // CODE-1: each save used to add a layer of quotes to `scene_component!` text.
        let mut reg = Registry::new();
        reg.register::<Label>();
        let t = "noir-scene 1\n[a]\nLabel text=\"two words\"\n";
        let mut saved = save(&load(t, &reg, 0).unwrap(), &reg);
        for _ in 0..3 {
            let s = load(&saved, &reg, 0).unwrap();
            let l = s.world.get::<Label>(find(&s.world, "a").unwrap()).unwrap();
            assert_eq!((l.text.as_str(), l.file.as_str()), ("two words", ""));
            saved = save(&s, &reg);
        }
    }

    #[test]
    fn binds_load_save_and_explain_mistakes() {
        let text = "noir-scene 1\nbind left a Left\nbind jump space\nbind left J\n";
        let s = load(text, &Registry::new(), 0).unwrap();
        assert_eq!(
            s.binds,
            vec![
                (
                    "left".to_string(),
                    vec!["A".into(), "Left".into(), "J".into()]
                ),
                ("jump".to_string(), vec!["Space".into()]),
            ]
        );
        let again = load(&save(&s, &Registry::new()), &Registry::new(), 0).unwrap();
        assert_eq!(again.binds, s.binds);
        let Err(e) = load("noir-scene 1\nbind jump F13", &Registry::new(), 0) else {
            panic!()
        };
        assert!(
            e.to_string().contains("line 2") && e.to_string().contains("Escape, F1"),
            "{e}"
        );
        let Err(e) = load("noir-scene 1\nbind Jump W", &Registry::new(), 0) else {
            panic!()
        };
        assert!(e.to_string().contains("lowercase"), "{e}");
    }
    use crate::components::Text;

    const TEXT: &str = "noir-scene 1
# a comment
view 160 90
clear #102030

[ball]
Position x=80 y=45
Velocity x=30 y=-12.5
Sprite w=4 h=4 color=#ff880080

[wall_top]
Position x=80
Sprite w=160 h=2
";

    #[test]
    fn loads_in_file_order_and_round_trips() {
        let reg = Registry::new();
        let scene = load(TEXT, &reg, 7).unwrap();
        assert_eq!(scene.view, [160.0, 90.0]);
        assert_eq!(scene.clear, [0x10, 0x20, 0x30, 255]);
        let ball = find(&scene.world, "ball").unwrap();
        assert_eq!(ball.index(), 0);
        assert_eq!(
            scene.world.get::<Velocity>(ball),
            Some(&Velocity { x: 30.0, y: -12.5 })
        );
        let wall = find(&scene.world, "wall_top").unwrap();
        assert_eq!(scene.world.get::<Sprite>(wall).unwrap().color, [255; 4]);

        let text = save(&scene, &reg);
        let again = load(&text, &reg, 7).unwrap();
        assert_eq!(again.world.dump(), scene.world.dump());
        assert_eq!(save(&again, &reg), text);
    }

    #[test]
    fn errors_name_the_line_and_the_fix() {
        let reg = Registry::new();
        let e = |t: &str| load(t, &reg, 0).err().unwrap().to_string();
        assert_eq!(e("hello"), "line 1: the first line must be `noir-scene 1`.");
        assert!(
            e("noir-scene 1\n[a]\nPositon x=1")
                .starts_with("line 3: unknown component `Positon`. Did you mean `Position`?")
        );
        assert!(e("noir-scene 1\n[a]\n[a]").contains("line 3: id `a` is used twice"));
        assert!(e("noir-scene 1\n[Big]").contains("a-z, 0-9"));
        assert!(e("noir-scene 1\n[a]\nSprite w=1").contains("line 3: Sprite: missing `h=`"));
        assert!(e("noir-scene 1\n[a]\nPosition x=1 z=2").contains("no field `z`"));
        assert!(e("noir-scene 1\n[a]\nPosition x=abc").contains("must be a number"));
        assert!(e("noir-scene 1\n[a]\nSprite w=1 h=1 color=red").contains("#ff8800"));
        assert!(e("noir-scene 1\nPosition x=1").contains("not a setting"));
        assert!(e("noir-scene 1\n[a]\nPosition\nPosition").contains("appears twice"));
    }

    #[test]
    fn paths_stay_inside_the_folder() {
        for ok in ["a.png", "images/a.png", "./a.png", "levels\\1.txt"] {
            assert!(inside_folder(ok).is_ok(), "{ok}");
        }
        for bad in ["../a.png", "a/../../b", "/etc/passwd", "\\x"] {
            assert!(inside_folder(bad).is_err(), "{bad}");
        }
        for bad in [
            "C:/x.png",
            "C:x.png",
            "\\\\server\\s\\x",
            "..\\a.png",
            "a\\..\\..\\b",
            "",
        ] {
            assert!(inside_folder(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn window_line_loads_saves_and_checks() {
        let reg = Registry::new();
        let s = load(
            "noir-scene 1\nwindow title=\"Block Hop\" w=1280 h=720 fullscreen=true vsync=false\n",
            &reg,
            0,
        )
        .unwrap();
        let want = WindowSettings {
            title: "Block Hop".into(),
            size: [1280, 720],
            fullscreen: true,
            vsync: false,
        };
        assert_eq!(s.window, want);
        assert_eq!(load(&save(&s, &reg), &reg, 0).unwrap().window, want);
        let plain = load("noir-scene 1\n", &reg, 0).unwrap();
        assert_eq!(plain.window, WindowSettings::default());
        assert!(!save(&plain, &reg).contains("window"));
        for bad in ["w=10", "h=1.5", "fullscreen=yes", "size=3", "title"] {
            let e = load(&format!("noir-scene 1\nwindow {bad}\n"), &reg, 0).err();
            assert!(e.is_some_and(|e| e.line == 2), "{bad}");
        }
    }

    #[test]
    fn quoted_text_keeps_spaces_and_round_trips() {
        let reg = Registry::new();
        let t = "noir-scene 1\n[score]\nPosition x=160 y=10\nText text=\"P1 0 - 0 P2\" size=2\n\n[odd]\nText text=\"say \\\"hi\\\" \\\\\" color=#ff0000\n";
        let s = load(t, &reg, 0).unwrap();
        let text = |id| {
            s.world
                .get::<Text>(find(&s.world, id).unwrap())
                .unwrap()
                .text
                .clone()
        };
        assert_eq!(text("score"), "P1 0 - 0 P2");
        assert_eq!(text("odd"), "say \"hi\" \\");
        let saved = save(&s, &reg);
        assert_eq!(save(&load(&saved, &reg, 0).unwrap(), &reg), saved);
        let err = load("noir-scene 1\n[a]\nText text=\"open", &reg, 0)
            .err()
            .unwrap()
            .to_string();
        assert!(
            err.contains("line 3") && err.contains("never closed"),
            "{err}"
        );
    }

    #[test]
    fn motion_moves_by_velocity() {
        let mut scene = load(TEXT, &Registry::new(), 0).unwrap();
        for _ in 0..60 {
            motion(&mut scene.world);
        }
        let ball = find(&scene.world, "ball").unwrap();
        let p = scene.world.get::<Position>(ball).unwrap();
        assert!(
            (p.x - 110.0).abs() < 1e-3 && (p.y - 32.5).abs() < 1e-3,
            "{p:?}"
        );
    }

    #[test]
    fn save_game_keeps_ids_rng_and_unnamed_entities() {
        let reg = Registry::new();
        let mut a = load(TEXT, &reg, 3).unwrap();
        let first = a.world.entities()[0];
        a.world.despawn(first);
        let extra = a.world.spawn();
        a.world.insert(extra, Position { x: 1.0, y: 2.0 });
        let _ = a.world.rng.next_u32();
        let text = save_game(&a, &reg);
        let mut b = load(&text, &reg, 0).unwrap();
        assert_eq!(a.world.state_hash(), b.world.state_hash(), "{text}");
        assert_eq!(a.world.rng.next_u32(), b.world.rng.next_u32());
        assert_eq!(a.world.spawn(), b.world.spawn());
        let bad = text.replacen("free=", "free=0,", 1);
        assert!(load(&bad, &reg, 0).is_err());
    }

    #[test]
    fn a_save_loads_whatever_the_game_put_in_it() {
        // CORE-4 and CORE-8: each of these saved, then failed to load or changed the hash.
        let reg = Registry::new();
        let mut s = load("noir-scene 1\n[hud]\nText text=\"\"\n", &reg, 0).unwrap();
        set_text(&mut s.world, "hud", "GAME OVER\nPRESS \"FIRE\" \\ n\r");
        for name in ["bullet", "bullet", "hud", "Enemy 1", "", "a]b \"c\"\n"] {
            let e = s.world.spawn();
            s.world.insert(e, Name(name.into()));
        }
        for x in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            let e = s.world.spawn();
            s.world.insert(e, Position { x, y: -0.0 });
        }
        for i in 0..360 {
            let e = s.world.spawn();
            s.world
                .insert(e, crate::components::Angle(i as f32 * 0.0173));
        }
        let text = save_game(&s, &reg);
        let again = load(&text, &reg, 0).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(again.world.dump(), s.world.dump());
        assert_eq!(save_game(&again, &reg), text);
        // A scene file still refuses them.
        for bad in ["[a]\nPosition x=inf", "[~]", "[~\"b\"]"] {
            let t = format!("noir-scene 1\n{bad}\n");
            assert!(load(&t, &reg, 0).is_err(), "{bad} loaded");
        }
    }

    #[test]
    fn any_short_text_reads_back_from_a_save() {
        // Every text of up to 3 of the characters that mean something in a scene.
        let odd = [
            "\"", "\\", " ", "\t", "\n", "\r", "n", "=", "#", "[", "]", "~", "\0", "é", "\u{85}",
            "\u{2028}",
        ];
        let mut texts = vec![String::new()];
        for from in [0, 1, 17] {
            let longer: Vec<_> = texts[from..]
                .iter()
                .flat_map(|t| odd.map(|c| t.clone() + c))
                .collect();
            texts.extend(longer);
        }
        assert_eq!(texts.len(), 1 + 16 + 16 * 16 + 16 * 16 * 16);
        let reg = Registry::new();
        let mut s = load("noir-scene 1\n[a]\nText text=a\n", &reg, 0).unwrap();
        let text = s.world.get::<Text>(find(&s.world, "a").unwrap()).cloned();
        for t in &texts {
            let e = s.world.spawn();
            s.world.insert(e, Name(t.clone()));
            let text = Text {
                text: t.clone(),
                ..text.clone().unwrap()
            };
            s.world.insert(e, text);
        }
        let again = load(&save_game(&s, &reg), &reg, 0).unwrap_or_else(|e| panic!("{e}"));
        for e in s.world.entities() {
            assert_eq!(again.world.get::<Name>(e), s.world.get::<Name>(e));
            let text = |s: &Scene| s.world.get::<Text>(e).unwrap().text.clone();
            assert_eq!(text(&again), text(&s));
        }
    }
}
