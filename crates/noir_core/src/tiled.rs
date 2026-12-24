//! Maps drawn with the editor Tiled (`.tmx`), for a [`Tilemap`](crate::tilemap::Tilemap).
//!
//! A tile's class says what it is. One letter is what rules and `solid` see. A longer one, such as
//! `coin`, puts `coin.scene` in the tile's place, and so does the class of an object.

use std::collections::BTreeMap;

use crate::scene::{folder, inside_folder, parse_color, valid_id};
use crate::xml::{self, Node};

/// The letter of a tile that has a picture and no class.
pub const NO_CLASS: char = '?';

/// The bits of a tile's number that say how it is turned.
const FLIP_X: u32 = 1 << 31;
const FLIP_Y: u32 = 1 << 30;
const FLIP_DIAGONAL: u32 = 1 << 29;
const NUMBER: u32 = (1 << 28) - 1;

/// What a map from Tiled has beside the letters of its tiles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tiled {
    /// The number of each tile's picture as the file has it, or 0.
    pictures: Vec<Vec<u32>>,
    sheets: Vec<Sheet>,
    images: Vec<String>,
    /// The first tile that has a letter as its class, for tiles that change.
    by_letter: BTreeMap<char, u32>,
    /// Multiplies the pictures' colors.
    pub tint: [u8; 4],
    /// The size of a tile in pixels.
    pub(crate) tile: f32,
    pub(crate) things: Vec<Placed>,
    /// Every layer that has something in it, and whether this map shows it.
    pub(crate) layers: Vec<(String, bool)>,
}

/// What becomes a thing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placed {
    /// Its middle, in pixels.
    pub(crate) at: [f32; 2],
    pub(crate) file: String,
    /// The object's name, which becomes the id. It can be empty.
    pub(crate) id: String,
}

/// A picture with tiles.
#[derive(Clone, Debug, PartialEq)]
struct Sheet {
    /// The number of its first tile, and how many it has.
    first: u32,
    count: u32,
    cols: u32,
    /// The picture's path in the game's folder. Empty if each tile has a file of its own.
    image: String,
    image_size: [f32; 2],
    tile: [f32; 2],
    margin: f32,
    spacing: f32,
}

/// How to draw one tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look<'a> {
    /// The picture's path in the game's folder.
    pub image: &'a str,
    /// The part of the picture: left, top, right and bottom, from 0 to 1.
    pub uv: [f32; 4],
    /// Its size, in tiles, before it's turned. It stands on the bottom left corner of its tile.
    pub size: [f32; 2],
    /// Whether it's turned to the right by a quarter.
    pub turned: bool,
}

/// What a file gave.
#[derive(Debug)]
pub(crate) struct Found {
    pub(crate) letters: Vec<Vec<char>>,
    pub(crate) map: Tiled,
}

impl Tiled {
    /// How the tile at row `r`, column `c` looks, which has `letter` now and had `first` in the
    /// file.
    pub fn look(&self, [r, c]: [usize; 2], letter: char, first: Option<char>) -> Option<Look<'_>> {
        let n = match first == Some(letter) {
            true => *self.pictures.get(r)?.get(c)?,
            false => *self.by_letter.get(&letter)?,
        };
        let sheet = self.sheets.iter().find(|s| s.has(n & NUMBER) && n != 0)?;
        let at = (n & NUMBER) - sheet.first;
        let place = |i: usize, cell: u32| {
            let start = sheet.margin + cell as f32 * (sheet.tile[i] + sheet.spacing);
            [start, start + sheet.tile[i]].map(|v| v / sheet.image_size[i])
        };
        let ([u0, u1], [v0, v1]) = (place(0, at % sheet.cols), place(1, at / sheet.cols));
        // Over the diagonal is a quarter to the right after a flip from top to bottom.
        let turned = n & FLIP_DIAGONAL != 0;
        let (mut x, mut y) = (n & FLIP_X != 0, n & FLIP_Y != 0);
        if turned {
            (x, y) = (y, !x);
        }
        let [u0, u1] = if x { [u1, u0] } else { [u0, u1] };
        let [v0, v1] = if y { [v1, v0] } else { [v0, v1] };
        Some(Look {
            image: &sheet.image,
            uv: [u0, v0, u1, v1],
            size: sheet.tile.map(|v| v / self.tile),
            turned,
        })
    }

    /// Whether a tile has this letter as its class.
    pub(crate) fn has(&self, letter: char) -> bool {
        self.by_letter.contains_key(&letter)
    }

    /// How far pictures reach over their tile, up and to the right, in tiles.
    pub fn reach(&self) -> f32 {
        let sizes = self.sheets.iter().flat_map(|s| s.tile);
        sizes.fold(self.tile, f32::max) / self.tile - 1.0
    }

    /// The pictures that it draws with, by their path in the game's folder.
    pub fn images(&self) -> &[String] {
        &self.images
    }

    fn note_images(&mut self) {
        for s in &self.sheets {
            let mut all = self
                .pictures
                .iter()
                .flatten()
                .chain(self.by_letter.values());
            if !self.images.contains(&s.image) && all.any(|n| *n != 0 && s.has(n & NUMBER)) {
                self.images.push(s.image.clone());
            }
        }
    }
}

impl Sheet {
    fn has(&self, n: u32) -> bool {
        n >= self.first && n - self.first < self.count
    }
}

/// Whether a map file is one from Tiled.
pub(crate) fn is_map(file: &str) -> bool {
    ends_with(file, ".tmx")
}

/// Why a file that Tiled can write isn't one that maps can use.
pub(crate) fn wrong_kind(file: &str) -> Option<String> {
    let wrong = [".tmj", ".json", ".tsx", ".tsj", ".world"];
    wrong.iter().any(|end| ends_with(file, end)).then(|| {
        format!("tilemap `{file}`: of Tiled's files, a `Tilemap` reads maps in the format `.tmx`. Save the map as one.")
    })
}

fn ends_with(file: &str, end: &str) -> bool {
    let at = file.len().checked_sub(end.len());
    at.and_then(|at| file.get(at..))
        .is_some_and(|e| e.eq_ignore_ascii_case(end))
}

/// Reads the map in `file`. `layer` names one of its layers. If it's empty, that's the first layer
/// with tiles, and all with objects. `read` gives the text of another file.
pub(crate) fn read(
    file: &str,
    text: &str,
    layer: &str,
    read: &dyn Fn(&str) -> Result<String, String>,
) -> Result<Found, String> {
    let bad = |e: String| format!("tilemap `{file}`: {e}");
    let root = xml::parse(text).map_err(bad)?;
    let read = |f: &str| read(f).map_err(|e| format!("the tileset `{f}`: {e}"));
    read_map(file, &root, layer, &read).map_err(bad)
}

fn read_map(
    file: &str,
    root: &Node,
    layer: &str,
    read: &dyn Fn(&str) -> Result<String, String>,
) -> Result<Found, String> {
    if root.name != "map" {
        return Err(format!(
            "it holds a `{}` and not a map of Tiled.",
            root.name
        ));
    }
    if root.get("orientation").is_some_and(|o| o != "orthogonal") {
        return Err("only maps with the orientation Orthogonal work.".into());
    }
    if root.get("infinite") == Some("1") {
        return Err(
            "it's an infinite map. In Tiled, turn off Infinite in Map > Map Properties.".into(),
        );
    }
    let tile = [number(root, "tilewidth")?, number(root, "tileheight")?];
    if tile[0] != tile[1] || tile[0] < 1.0 {
        return Err(format!(
            "its tiles are {} x {}, and they need to be squares.",
            tile[0], tile[1]
        ));
    }
    let mut sets = Sets::default();
    for set in root.kids.iter().filter(|k| k.name == "tileset") {
        sets.add(file, set, read)?;
    }
    let mut layers = Vec::new();
    flat(root, &mut layers);
    let shown = |l: &Node| l.get("visible") != Some("0");
    let is = |l: &Node, name: &str| l.get("name").unwrap_or_default() == name;
    let first = layers.iter().position(|l| l.name == "layer");
    let used: Vec<bool> = (0..layers.len())
        .map(|i| match layer {
            "" => Some(i) == first || layers[i].name == "objectgroup",
            name => is(layers[i], name),
        })
        .collect();
    if !layer.is_empty() && !used.contains(&true) {
        let names: Vec<_> = layers.iter().filter_map(|l| l.get("name")).collect();
        return Err(format!(
            "it has no layer `{layer}`. It has `{}`.",
            names.join("`, `")
        ));
    }
    let mut found = Found {
        letters: vec![],
        map: Tiled {
            tint: [255; 4],
            tile: tile[0],
            by_letter: sets.by_letter(),
            ..Tiled::default()
        },
    };
    for (l, used) in layers.iter().zip(&used) {
        let name = l.get("name").unwrap_or_default();
        let bad = |e: String| format!("layer `{name}`: {e}");
        let moved = [optional(l, "offsetx")?, optional(l, "offsety")?];
        let filled = match l.name.as_str() {
            "layer" if *used && !found.letters.is_empty() => {
                return Err(bad("another layer has the same name.".into()));
            }
            "layer" if *used => {
                if moved != [0.0; 2] {
                    return Err(bad(
                        "it has an offset. Move the `Tilemap` with its `Position`.".into(),
                    ));
                }
                let size = [number(root, "width")?, number(root, "height")?];
                let numbers = tiles(l, size).map_err(bad)?;
                found.fill(&numbers, &sets, file).map_err(bad)?;
                found.map.tint = tint(l, shown(l))?;
                true
            }
            "layer" => l.kid("data").is_some_and(|d| {
                d.text
                    .contains(|c: char| !(c.is_whitespace() || "0,A=".contains(c)))
            }),
            _ => {
                let objects: Vec<&Node> = l.kids.iter().filter(|k| k.name == "object").collect();
                for o in objects.iter().filter(|_| *used) {
                    let ([x, y], class) = object(o, &sets).map_err(bad)?;
                    let at = [x + moved[0], y + moved[1]];
                    let id = o.get("name").unwrap_or_default().to_string();
                    if !id.is_empty() && !valid_id(&id) {
                        return Err(bad(format!(
                            "the object `{id}` needs another name. It becomes the id of the thing, so it may only use a-z, 0-9 and _."
                        )));
                    }
                    let file = format!("{class}.scene");
                    found.map.things.push(Placed { at, file, id });
                }
                !objects.is_empty()
            }
        };
        if filled && shown(l) {
            found.map.layers.push((name.into(), *used));
        }
    }
    found.map.sheets = sets.sheets;
    found.map.note_images();
    Ok(found)
}

/// The layers of a map from the lowest to the highest, with those in groups.
fn flat<'n>(node: &'n Node, into: &mut Vec<&'n Node>) {
    for k in &node.kids {
        match k.name.as_str() {
            "layer" | "objectgroup" => into.push(k),
            "group" => flat(k, into),
            _ => {}
        }
    }
}

impl Found {
    /// Takes the numbers of the tiles in, row by row.
    fn fill(&mut self, numbers: &[Vec<u32>], sets: &Sets, file: &str) -> Result<(), String> {
        for (r, row) in numbers.iter().enumerate() {
            let (mut letters, mut pictures) = (Vec::new(), Vec::new());
            for (c, n) in row.iter().enumerate() {
                let at = n & NUMBER;
                let class = sets.classes.get(&at).map_or("", String::as_str);
                let mut one = class.chars();
                let (letter, picture) = match (one.next(), one.next()) {
                    _ if at == 0 => ('.', 0),
                    (None, _) => (NO_CLASS, *n),
                    (Some(letter), None) => (letter, *n),
                    _ => {
                        let middle = [c, r].map(|i| (i as f32 + 0.5) * self.map.tile);
                        self.map.things.push(Placed {
                            at: middle,
                            file: format!("{class}.scene"),
                            id: String::new(),
                        });
                        ('.', 0)
                    }
                };
                if picture != 0 {
                    let sheet = sets.sheets.iter().find(|s| s.has(at));
                    let sheet = sheet.ok_or_else(|| {
                        format!(
                            "the tile in column {c}, row {r} is number {at}, which no tileset has."
                        )
                    })?;
                    if sheet.image.is_empty() {
                        return Err(format!(
                            "the tile in column {c}, row {r} is from a tileset with a file for each picture. Use one picture with all tiles, or give the tile a class such as `tree`, which puts `tree.scene` there."
                        ));
                    }
                }
                letters.push(letter);
                pictures.push(picture);
            }
            self.letters.push(letters);
            self.map.pictures.push(pictures);
        }
        if self.letters.is_empty() {
            return Err(format!("`{file}` has no tiles."));
        }
        Ok(())
    }
}

#[derive(Default)]
struct Sets {
    sheets: Vec<Sheet>,
    /// The classes of tiles, by number.
    classes: BTreeMap<u32, String>,
}

impl Sets {
    fn add(
        &mut self,
        file: &str,
        set: &Node,
        read: &dyn Fn(&str) -> Result<String, String>,
    ) -> Result<(), String> {
        let first = whole(set, "firstgid")?;
        let Some(source) = set.get("source") else {
            return self.add_set(file, set, first);
        };
        let file = beside(file, source)?;
        if !ends_with(&file, ".tsx") {
            return Err(format!(
                "the tileset `{file}` needs the format `.tsx`. Save it as one."
            ));
        }
        let bad = |e: String| format!("the tileset `{file}`: {e}");
        let set = xml::parse(&read(&file)?).map_err(bad)?;
        self.add_set(&file, &set, first).map_err(bad)
    }

    fn add_set(&mut self, file: &str, set: &Node, first: u32) -> Result<(), String> {
        for tile in set.kids.iter().filter(|k| k.name == "tile") {
            let class = class(tile);
            if !class.is_empty() {
                let id = first.checked_add(whole(tile, "id")?);
                let id = id
                    .filter(|n| *n < FLIP_DIAGONAL)
                    .ok_or("a tile has too large a number.")?;
                self.classes.insert(id, class.into());
            }
        }
        let tile = [number(set, "tilewidth")?, number(set, "tileheight")?];
        let mut sheet = Sheet {
            first,
            count: u32::MAX,
            cols: 1,
            image: String::new(),
            image_size: [1.0; 2],
            tile,
            margin: optional(set, "margin")?.max(0.0),
            spacing: optional(set, "spacing")?.max(0.0),
        };
        if let Some(image) = set.kid("image") {
            if tile[0] < 1.0 || tile[1] < 1.0 {
                return Err(format!("its tiles are {} x {}.", tile[0], tile[1]));
            }
            let source = image.get("source").ok_or("its picture has no file.")?;
            sheet.image = beside(file, source)?;
            sheet.image_size = [number(image, "width")?, number(image, "height")?];
            let fit = |i: usize| {
                let room = sheet.image_size[i] - sheet.margin + sheet.spacing;
                (room / (tile[i] + sheet.spacing)) as u32
            };
            (sheet.cols, sheet.count) = (fit(0), fit(0).saturating_mul(fit(1)));
            if sheet.count == 0 {
                return Err(format!(
                    "its picture `{}` is smaller than a tile.",
                    sheet.image
                ));
            }
        }
        // A number belongs to the last tileset that starts at or below it.
        if let Some(before) = self.sheets.last_mut() {
            before.count = before.count.min(first.saturating_sub(before.first));
        }
        self.sheets.push(sheet);
        Ok(())
    }

    fn by_letter(&self) -> BTreeMap<char, u32> {
        let mut found = BTreeMap::new();
        for (n, class) in &self.classes {
            let mut one = class.chars();
            let drawn = || self.sheets.iter().any(|s| s.has(*n) && !s.image.is_empty());
            if let (Some(letter), None) = (one.next(), one.next())
                && drawn()
            {
                found.entry(letter).or_insert(*n);
            }
        }
        found
    }
}

/// The middle of an object in pixels, and its class.
fn object(o: &Node, sets: &Sets) -> Result<([f32; 2], String), String> {
    let [x, y, w, h] = [
        number(o, "x")?,
        number(o, "y")?,
        optional(o, "width")?,
        optional(o, "height")?,
    ];
    let who = || format!("the object {} at {x}, {y}", o.get("id").unwrap_or_default());
    if o.get("template").is_some() {
        return Err(format!("{} is from a template. Detach it in Tiled.", who()));
    }
    let tile = o.get("gid").and_then(|n| n.parse::<u32>().ok());
    let of_tile = tile.and_then(|n| sets.classes.get(&(n & NUMBER)));
    let of_tile = of_tile.filter(|c| c.chars().count() > 1);
    let class = match (class(o), of_tile) {
        ("", Some(class)) => class,
        ("", None) => {
            return Err(format!(
                "{} has no class. Give it one in Tiled, such as `coin`, which puts `coin.scene` there.",
                who()
            ));
        }
        (class, _) => class,
    };
    // An object with a picture is placed by its bottom left corner, and turned around it.
    let up = if tile.is_some() { -h / 2.0 } else { h / 2.0 };
    let turn = optional(o, "rotation")?.to_radians();
    let (sin, cos) = (crate::math::sin(turn), crate::math::cos(turn));
    let at = [x + w / 2.0 * cos - up * sin, y + w / 2.0 * sin + up * cos];
    Ok((at, class.into()))
}

/// The class of a tile or an object, which some versions of Tiled call its type.
fn class(node: &Node) -> &str {
    let named = [node.get("class"), node.get("type")];
    named
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|c| !c.is_empty())
        .unwrap_or_default()
}

/// The numbers of a layer's tiles, row by row.
fn tiles(layer: &Node, size: [f32; 2]) -> Result<Vec<Vec<u32>>, String> {
    let data = layer.kid("data").ok_or("it has no tiles in it.")?;
    let format = "In Tiled, set Tile Layer Format to CSV in Map > Map Properties.";
    if data.get("compression").is_some_and(|c| !c.is_empty()) {
        return Err(format!("its tiles are compressed. {format}"));
    }
    let numbers: Vec<u32> = match data.get("encoding") {
        Some("csv") => {
            let all = data
                .text
                .split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty());
            let all = all.map(|n| {
                n.parse()
                    .map_err(|_| format!("`{n}` isn't the number of a tile."))
            });
            all.collect::<Result<_, String>>()?
        }
        Some("base64") => {
            let bytes = base64(&data.text).ok_or("its tiles are damaged.")?;
            let all = bytes.chunks(4);
            all.map(|b| b.try_into().map_or(0, u32::from_le_bytes))
                .collect()
        }
        _ => return Err(format!("its tiles are in an old format. {format}")),
    };
    let [wide, high] = size.map(|v| v as usize);
    if wide == 0 || Some(numbers.len()) != wide.checked_mul(high) {
        return Err(format!(
            "it has {} tiles, and the map is {wide} x {high}.",
            numbers.len()
        ));
    }
    Ok(numbers.chunks(wide).map(<[u32]>::to_vec).collect())
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut bits, mut held) = (0_u32, 0);
    for b in text
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
    {
        let six = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(six);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    Some(out)
}

/// The color that a layer's tint, opacity and visibility give.
fn tint(layer: &Node, shown: bool) -> Result<[u8; 4], String> {
    let text = layer.get("tintcolor").unwrap_or("#ffffff");
    // Tiled writes how solid it is first.
    let text = match text.strip_prefix('#') {
        Some(t) if t.len() == 8 && t.is_ascii() => format!("#{}{}", &t[2..], &t[..2]),
        _ => text.to_string(),
    };
    let mut color = parse_color(&text).ok_or_else(|| format!("`{text}` isn't a color."))?;
    let opacity = layer
        .get("opacity")
        .map_or(Ok(1.0), |_| number(layer, "opacity"))?;
    let opacity = if shown { opacity.clamp(0.0, 1.0) } else { 0.0 };
    color[3] = (f32::from(color[3]) * opacity).round() as u8;
    Ok(color)
}

/// The path of `source`, which `file` names from its own folder, in the game's folder.
fn beside(file: &str, source: &str) -> Result<String, String> {
    let all = format!("{}{source}", folder(file)).replace('\\', "/");
    let outside = || {
        format!(
            "`{source}` in `{file}` leaves the game's folder. Put the file into it, and choose it again in Tiled."
        )
    };
    if source.starts_with(['/', '\\']) {
        return Err(outside());
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in all.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop().ok_or_else(outside)?),
            part => parts.push(part),
        }
    }
    let path = parts.join("/");
    inside_folder(&path).map_err(|_| outside())?;
    Ok(path)
}

fn number(node: &Node, attr: &str) -> Result<f32, String> {
    let text = node
        .get(attr)
        .ok_or_else(|| format!("`<{}>` has no `{attr}`.", node.name))?;
    let n = text.trim().parse::<f32>().ok().filter(|n| n.abs() < 1e7);
    n.ok_or_else(|| format!("`{attr}` of `<{}>` can't be `{text}`.", node.name))
}

/// [`number`], or 0 if it isn't there.
fn optional(node: &Node, attr: &str) -> Result<f32, String> {
    node.get(attr).map_or(Ok(0.0), |_| number(node, attr))
}

fn whole(node: &Node, attr: &str) -> Result<u32, String> {
    Ok(number(node, attr)?.max(0.0) as u32)
}

#[cfg(test)]
mod tests {
    use crate::components::Position;
    use crate::levels::Prefab;
    use crate::scene::{Registry, load, save_game};
    use crate::tilemap::{Tilemap, read_files_with, solid, unused_layers};

    const SET: &str = "<tileset version=\"1.10\" name=\"t\" tilewidth=\"16\" tileheight=\"16\" tilecount=\"8\" columns=\"4\">\
        <image source=\"../images/t.png\" width=\"64\" height=\"32\"/>\
        <tile id=\"0\" type=\"#\"/><tile id=\"1\" class=\"#\"/><tile id=\"2\" class=\"coin\"/><tile id=\"3\" class=\"~\"/></tileset>";
    const MAP: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
        <map version=\"1.10\" orientation=\"orthogonal\" width=\"3\" height=\"2\" tilewidth=\"16\" tileheight=\"16\" infinite=\"0\">\n\
        <tileset firstgid=\"1\" source=\"t.tsx\"/>\n\
        <layer id=\"1\" name=\"ground\" width=\"3\" height=\"2\"><data encoding=\"csv\">\n0,3,5,\n1,2,2147483650\n</data></layer>\n\
        <group name=\"g\"><layer id=\"2\" name=\"sky\" width=\"3\" height=\"2\" opacity=\"0.5\" tintcolor=\"#80ff0000\">\
        <data encoding=\"base64\">BAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA</data></layer></group>\n\
        <objectgroup id=\"3\" name=\"things\"><object id=\"7\" name=\"bob\" type=\"slime\" x=\"8\" y=\"4\" width=\"16\" height=\"8\"/>\
        <object id=\"8\" class=\"gate\" x=\"32\" y=\"16\"><point/></object>\
        <object id=\"9\" gid=\"3\" x=\"16\" y=\"32\" width=\"16\" height=\"16\"/></objectgroup></map>\n";

    fn files(map: &str, set: &str) -> impl Fn(&str) -> Result<String, String> {
        let (map, set) = (map.to_string(), set.to_string());
        move |file: &str| match file {
            "levels/one.tmx" => Ok(map.clone()),
            "levels/t.tsx" => Ok(set.clone()),
            _ => Err(format!("no `{file}`")),
        }
    }

    fn play(line: &str, map: &str, set: &str) -> Result<crate::scene::Scene, String> {
        let scene = format!("noir-scene 1\n[m]\nPosition x=100 y=0\nTilemap {line}\n");
        let mut s = load(&scene, &Registry::new(), 0).map_err(|e| e.message)?;
        read_files_with(&mut s.world, &files(map, set))?;
        Ok(s)
    }

    #[test]
    fn a_map_from_tiled_comes_in() {
        let mut s = play("file=levels/one.tmx solid=\"#\"", MAP, SET).unwrap();
        let e = s.world.entities_with::<Tilemap>()[0];
        let t = s.world.get::<Tilemap>(e).unwrap();
        assert_eq!(t.tile, 16.0);
        assert_eq!(t.rows, [['.', '.', '?'], ['#', '#', '#']]);
        assert_eq!(t.tiled.as_ref().unwrap().images(), ["images/t.png"]);
        assert_eq!(t.look(0, 0), None);
        let look = t.look(0, 2).unwrap();
        assert_eq!((look.uv, look.turned), ([0.0, 0.5, 0.25, 1.0], false));
        assert_eq!(t.look(1, 2).unwrap().uv, [0.5, 0.0, 0.25, 0.5]);
        assert!(solid(&s.world, 124.0, 24.0, 2.0, 2.0));
        assert!(!solid(&s.world, 140.0, 8.0, 2.0, 2.0));
        let things = |w: &crate::World| -> Vec<(f32, f32, String)> {
            let all = w.query::<Prefab>().into_iter();
            all.map(|(e, p)| {
                let at = w.get::<Position>(e).unwrap();
                (at.x, at.y, p.file.clone())
            })
            .collect()
        };
        let all = [
            (124.0, 8.0, "coin.scene".to_string()),
            (116.0, 8.0, "slime.scene".to_string()),
            (132.0, 16.0, "gate.scene".to_string()),
            (124.0, 24.0, "coin.scene".to_string()),
        ];
        assert_eq!(things(&s.world), all);
        let bob = crate::scene::find(&s.world, "bob").unwrap();
        assert_eq!(s.world.get::<Prefab>(bob).unwrap().file, "slime.scene");
        let unused = unused_layers(&s.world);
        assert_eq!(unused, [("levels/one.tmx".to_string(), "sky".to_string())]);

        // A changed tile looks like the first one of its class, and like the file's when it's back.
        let t = s.world.get_mut::<Tilemap>(e).unwrap();
        t.set(0, 0, '#');
        t.set(1, 2, '.');
        assert_eq!(t.look(0, 0).unwrap().uv, [0.0, 0.0, 0.25, 0.5]);
        assert_eq!(t.look(1, 2), None);
        let reg = Registry::new();
        let text = save_game(&s, &reg);
        let mut again = load(&text, &reg, 0).unwrap();
        read_files_with(&mut again.world, &files(MAP, SET)).unwrap();
        assert_eq!(again.world.state_hash(), s.world.state_hash());
        assert_eq!(things(&again.world), all);
        assert_eq!(save_game(&again, &reg), text);
        let t = again.world.get_mut::<Tilemap>(e).unwrap();
        assert_eq!(t.look(1, 2), None);
        t.set(1, 2, '#');
        assert_eq!(t.look(1, 2).unwrap().uv, [0.5, 0.0, 0.25, 0.5]);
    }

    #[test]
    fn a_layer_can_be_chosen() {
        let s = play("file=levels/one.tmx layer=sky tile=8", MAP, SET).unwrap();
        let t = s.world.query::<Tilemap>()[0].1;
        assert_eq!(t.rows, [['~', '.', '.'], ['.', '.', '.']]);
        assert_eq!(t.tiled.as_ref().unwrap().tint, [255, 0, 0, 64]);
        assert!(s.world.query::<Prefab>().is_empty());
        let s = play("file=levels/one.tmx layer=things tile=8", MAP, SET).unwrap();
        let first = s.world.entities_with::<Prefab>()[0];
        let at = s.world.get::<Position>(first).unwrap();
        assert_eq!((at.x, at.y), (108.0, 4.0));
        assert_eq!(s.world.query::<Prefab>().len(), 3);
    }

    /// Tiled mirrors over the diagonal first, then from side to side and from top to bottom.
    #[test]
    fn tiles_are_turned_as_in_tiled() {
        for flips in 0..8_u32 {
            let map = MAP.replace("0,3,5", &format!("{},0,0", 1 + (flips << 29)));
            let s = play("file=levels/one.tmx", &map, SET).unwrap();
            let t = s.world.query::<Tilemap>()[0].1;
            let look = t.look(0, 0).unwrap();
            for corner in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] {
                // Where on the screen this corner of the picture is, in Tiled and here.
                let [mut x, mut y]: [f32; 2] = corner;
                if flips & 1 != 0 {
                    (x, y) = (y, x);
                }
                if flips & 4 != 0 {
                    x = 1.0 - x;
                }
                if flips & 2 != 0 {
                    y = 1.0 - y;
                }
                let uv = [corner[0] * 0.25, corner[1] * 0.5];
                let u = if look.uv[0] == uv[0] { 0.0 } else { 1.0 };
                let v = if look.uv[1] == uv[1] { 0.0 } else { 1.0 };
                let here = if look.turned { [1.0 - v, u] } else { [u, v] };
                assert_eq!(here, [x, y], "{flips} {corner:?}");
            }
        }
    }

    #[test]
    fn what_cannot_be_used_says_why() {
        let line = "file=levels/one.tmx";
        let map = |from: &str, to: &str| {
            assert!(MAP.contains(from), "{from}");
            play(line, &MAP.replace(from, to), SET).err().unwrap()
        };
        for (error, why) in [
            (
                map("\"bob\"", "\"m\""),
                "the id `m`, which something else has",
            ),
            (map("\"bob\"", "\"Bob 1\""), "`Bob 1` needs another name"),
            (map("infinite=\"0\"", "infinite=\"1\""), "turn off Infinite"),
            (map("orthogonal", "isometric"), "Orthogonal"),
            (map(" tileheight=\"16\"", " tileheight=\"8\""), "squares"),
            (map("0,3,5", "0,3"), "it has 5 tiles, and the map is 3 x 2"),
            (map("0,3,5", "0,x,5"), "`x` isn't the number"),
            (map("0,3,5", "0,3,99"), "number 99, which no tileset has"),
            (map("width=\"3\"", "width=\"-3\""), "tiles, and the map"),
            (
                map("width=\"3\"", "width=\"9999999\""),
                "tiles, and the map",
            ),
            (
                map(
                    "encoding=\"csv\"",
                    "encoding=\"base64\" compression=\"zstd\"",
                ),
                "compressed",
            ),
            (map(" encoding=\"csv\"", ""), "old format"),
            (map("t.tsx", "../../t.tsx"), "leaves the game's folder"),
            (map("t.tsx", "/etc/t.tsx"), "leaves the game's folder"),
            (map("t.tsx", "C:/t.tsx"), "leaves the game's folder"),
            (map("t.tsx", "no.tsx"), "the tileset `levels/no.tsx`: no"),
            (
                map(" type=\"slime\"", ""),
                "the object 7 at 8, 4 has no class",
            ),
            (map("</map>", ""), "ends in the middle"),
            (
                play("file=levels/one.tmx layer=sea", MAP, SET)
                    .err()
                    .unwrap(),
                "It has `ground`, `sky`, `things`",
            ),
            (
                play("file=levels/one.tmx solid=\"#w\"", MAP, SET)
                    .err()
                    .unwrap(),
                "no tile has that class",
            ),
            (
                play("file=levels/one.tmj", MAP, SET).err().unwrap(),
                "`.tmx`",
            ),
            (
                play(line, MAP, "<tileset/>").err().unwrap(),
                "no `tilewidth`",
            ),
            (
                play(
                    line,
                    MAP,
                    &SET.replace(
                        "<image source=\"../images/t.png\" width=\"64\" height=\"32\"/>",
                        "",
                    ),
                )
                .err()
                .unwrap(),
                "a file for each picture",
            ),
        ] {
            assert!(error.contains(why), "{error}\n{why}");
            assert!(error.starts_with("tilemap `levels/one."), "{error}");
        }
    }

    /// Files come from strangers, so nothing in them may end the game.
    #[test]
    fn damaged_maps_do_no_harm() {
        let mut rng = crate::Rng::new(7);
        let odd = [
            "",
            "-1",
            "0",
            "4294967295",
            "1e30",
            "NaN",
            "\"",
            "<",
            ">",
            "&#0;",
            "é",
            "268435456",
        ];
        for round in 0..6000 {
            let mut texts = [MAP.to_string(), SET.to_string()];
            for _ in 0..1 + rng.next_u32() % 3 {
                let text = &mut texts[(rng.next_u32() % 2) as usize];
                let numbers: Vec<usize> = text
                    .char_indices()
                    .filter(|(_, c)| round % 2 == 0 || c.is_ascii_digit())
                    .map(|(i, _)| i)
                    .collect();
                let at = numbers[rng.next_u32() as usize % numbers.len()];
                let len = text[at..].chars().next().map_or(0, char::len_utf8);
                text.replace_range(at..at + len, odd[rng.next_u32() as usize % odd.len()]);
            }
            if let Ok(s) = play("file=levels/one.tmx solid=\"#\"", &texts[0], &texts[1]) {
                let t = s.world.query::<Tilemap>()[0].1;
                for (r, row) in t.rows.iter().enumerate() {
                    for c in 0..row.len() {
                        t.look(r, c);
                    }
                }
                assert!(t.tiled.as_ref().unwrap().reach() >= 0.0);
            }
        }
    }
}
