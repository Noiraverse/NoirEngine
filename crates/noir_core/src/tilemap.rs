//! Tile maps: a grid of characters read from a text file, drawn and collided
//! one tile at a time. In a scene:
//!
//! ```text
//! [level]
//! Position x=0 y=0
//! Tilemap file=levels/one.txt tile=8 legend="=#5b6ea8 ^#e05a5a" solid="="
//! ```
//!
//! `Position` is the map's top-left corner. Each line of the file is a row;
//! a character in `legend` draws a tile of its color, or a cell of the
//! `image` sheet, any other character (a `.` or a space) is empty. [`solid`] and [`hits`] answer collision
//! questions in world units.

use std::fmt;
use std::path::Path;

use crate::components::Position;
use crate::fields::FieldData;
use crate::scene::{FieldValue, Fields, SceneComponent, color_text, parse_color};
use crate::{Component, World};

#[derive(Clone, PartialEq, Default)]
/// A grid of tiles from a map file, drawn and collided as one entity.
pub struct Tilemap {
    /// The map file, relative to the scene file.
    pub file: String,
    /// Tile size in world units.
    pub tile: f32,
    /// What each character draws as.
    pub legend: Vec<(char, [u8; 4])>,
    /// Characters that block movement.
    pub solid: String,
    /// A sheet of tile pictures, `cols` by `rows` equal cells; empty for
    /// plain colors.
    pub image: String,
    /// Cells across the sheet.
    pub cols: u32,
    /// Cells down the sheet.
    pub sheet_rows: u32,
    /// The sheet cell each character draws, tinted by its `legend` color.
    pub cells: Vec<(char, u32)>,
    /// The file's rows, filled by [`read_files`].
    pub rows: Vec<Vec<char>>,
    /// The rows as the file has them, so a save can tell what play changed.
    pub original: Vec<Vec<char>>,
    /// `rows` came from a save, so [`read_files`] leaves them.
    pub kept: bool,
}

impl Component for Tilemap {
    const NAME: &'static str = "Tilemap";
}

// Rows are left out so state dumps stay short.
impl fmt::Debug for Tilemap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cols = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        // The tiles themselves, hashed short, so changing one changes the state hash (CORE-7).
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for row in &self.rows {
            for c in row.iter().chain(['\n'].iter()) {
                h = (h ^ u64::from(u32::from(*c))).wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        write!(
            f,
            "Tilemap {{ file: {:?}, tile: {}, size: {}x{}, legend: {:?}, solid: {:?}, tiles: {h:016x} }}",
            self.file,
            self.tile,
            cols,
            self.rows.len(),
            self.legend,
            self.solid
        )?;
        // Only maps with pictures show them, so older state hashes still match.
        if !self.image.is_empty() {
            write!(
                f,
                " image {:?} {}x{} cells {:?}",
                self.image, self.cols, self.sheet_rows, self.cells
            )?;
        }
        Ok(())
    }
}

impl SceneComponent for Tilemap {
    fn set_field(&mut self, name: &str, value: &FieldData) -> Result<(), String> {
        if name == "file" {
            return Err("a Tilemap's `file` can't change while the game runs. Use another level, or change its tiles.".into());
        }
        let pairs = self.to_fields().into_iter();
        let mut pairs: Vec<(String, String)> = pairs
            .filter(|(n, _)| *n != name && *n != "tiles")
            .map(|(n, v)| (n.to_string(), v))
            .collect();
        pairs.push((name.into(), value.text()));
        let new: Tilemap = crate::scene::from_pairs(pairs)?;
        let old = std::mem::replace(self, new);
        (self.rows, self.original, self.kept) = (old.rows, old.original, old.kept);
        Ok(())
    }
    fn schema() -> crate::fields::Schema {
        crate::fields::schema("file= tile=8 legend= solid= image= cols:whole=1 rows:whole=1")
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let legend = f.text("legend", Some(""))?;
        let image = f.text("image", Some(""))?;
        let cols = u32::read(f, "cols", 1)?.max(1);
        let sheet_rows = u32::read(f, "rows", 1)?.max(1);
        let mut colors = Vec::new();
        let mut cells = Vec::new();
        for t in legend.split_whitespace() {
            let mut c = t.chars();
            let ch = c.next().unwrap_or(' ');
            let bad = || {
                format!(
                    "each `legend` entry is a character then a color, like =#5b6ea8, or @ and a cell of `image`, like =@3; got `{t}`."
                )
            };
            let mut color = c.as_str();
            if let Some(cell) = color.strip_prefix('@') {
                let end = cell.find('#').unwrap_or(cell.len());
                let n: u32 = cell[..end].parse().map_err(|_| bad())?;
                if image.is_empty() {
                    return Err(format!("`{t}` picks a cell, but there is no `image=`."));
                }
                let count = u64::from(cols) * u64::from(sheet_rows);
                if u64::from(n) >= count {
                    return Err(format!(
                        "`{t}`: the sheet has {count} cells, numbered from 0. Check `cols=` and `rows=`."
                    ));
                }
                cells.push((ch, n));
                color = if end == cell.len() {
                    "#ffffff"
                } else {
                    &cell[end..]
                };
            }
            colors.push((ch, parse_color(color).ok_or_else(bad)?));
        }
        let tile = f.f32("tile", Some(8.0))?;
        if tile <= 0.0 {
            return Err(format!("`tile` must be above 0, got `{tile}`."));
        }
        // Only a save has `tiles`: every row, each ended by a line break.
        let kept = f.has("tiles");
        let rows = f.text("tiles", Some(""))?;
        Ok(Tilemap {
            file: f.text("file", None)?,
            tile,
            legend: colors,
            image,
            cols,
            sheet_rows,
            cells,
            solid: f.text("solid", Some(""))?,
            rows: rows
                .split_terminator('\n')
                .map(|l| l.chars().collect())
                .collect(),
            original: Vec::new(),
            kept,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let legend: Vec<String> = self
            .legend
            .iter()
            .map(|(c, col)| match self.cell(*c) {
                Some(n) => format!("{c}@{n}{}", color_text(*col)),
                None => format!("{c}{}", color_text(*col)),
            })
            .collect();
        let mut v = vec![
            ("file", self.file.clone()),
            ("tile", self.tile.to_string()),
            ("legend", legend.join(" ")),
            ("solid", self.solid.clone()),
        ];
        if !self.image.is_empty() || [self.cols, self.sheet_rows] != [1, 1] {
            v.extend([
                ("image", self.image.clone()),
                ("cols", self.cols.to_string()),
                ("rows", self.sheet_rows.to_string()),
            ]);
        }
        if self.kept || self.rows != self.original {
            let rows = self.rows.iter().map(|r| r.iter().chain(['\n'].iter()));
            v.push(("tiles", rows.flatten().collect()));
        }
        v
    }
}

impl Tilemap {
    /// Takes the tiles from the map file's text, unless they came from a save.
    pub fn fill(&mut self, text: &str) {
        // Some editors start a UTF-8 file with a byte-order mark, which isn't a tile.
        let text = text.trim_start_matches('\u{feff}');
        self.original = text.lines().map(|l| l.chars().collect()).collect();
        if !self.kept {
            self.rows = self.original.clone();
        }
    }

    /// The character at row `r`, column `c`, if the map has one there.
    pub fn get(&self, r: i64, c: i64) -> Option<char> {
        let row = self.rows.get(usize::try_from(r).ok()?)?;
        row.get(usize::try_from(c).ok()?).copied()
    }

    /// The cell of the `image` sheet a character draws, if it has one.
    pub fn cell(&self, ch: char) -> Option<u32> {
        self.cells.iter().find(|(c, _)| *c == ch).map(|(_, n)| *n)
    }

    /// The color a character draws as, if it draws at all.
    pub fn color(&self, ch: char) -> Option<[u8; 4]> {
        self.legend
            .iter()
            .find(|(c, _)| *c == ch)
            .map(|(_, col)| *col)
    }
}

/// Reads the file of every tilemap in `world`, relative to `dir`. A map
/// whose tiles changed before it was saved keeps the tiles from the save.
pub fn read_files(world: &mut World, dir: &Path) -> Result<(), String> {
    read_files_with(world, &|file| {
        let path = dir.join(file);
        std::fs::read_to_string(&path).map_err(|err| {
            format!(
                "cannot read tilemap `{}`: {err}. Check `file=`.",
                path.display()
            )
        })
    })
}

/// Like [`read_files`], with `read` giving a file's text by its scene path,
/// for players that carry their files inside the program.
pub fn read_files_with(
    world: &mut World,
    read: &dyn Fn(&str) -> Result<String, String>,
) -> Result<(), String> {
    for (e, _) in world
        .query::<Tilemap>()
        .into_iter()
        .map(|(e, t)| (e, t.file.clone()))
        .collect::<Vec<_>>()
    {
        let t = world.get_mut::<Tilemap>(e).unwrap();
        crate::scene::inside_folder(&t.file).map_err(|m| format!("Tilemap {m}"))?;
        let text = read(&t.file)?;
        t.fill(&text);
    }
    Ok(())
}

/// Every tilemap in a world with its top-left corner, looked up once for
/// many questions.
pub(crate) struct Maps<'w>(pub(crate) Vec<(Position, &'w Tilemap)>);

impl<'w> Maps<'w> {
    pub(crate) fn of(world: &'w World) -> Self {
        let corner = |e| {
            world
                .get::<Position>(e)
                .copied()
                .unwrap_or(Position { x: 0.0, y: 0.0 })
        };
        let maps = world.query::<Tilemap>().into_iter();
        Maps(maps.map(|(e, t)| (corner(e), t)).collect())
    }

    /// Whether any tile under the box centred at (`x`, `y`) of size `w` x `h`
    /// passes `test`.
    fn any_under(&self, [x, y, w, h]: [f32; 4], test: impl Fn(&Tilemap, char) -> bool) -> bool {
        self.0
            .iter()
            .any(|(o, t)| Self::touches((o, t), [x, y, w, h], &test))
    }

    /// [`Maps::any_under`] for one map.
    pub(crate) fn touches(
        (o, t): (&Position, &Tilemap),
        [x, y, w, h]: [f32; 4],
        test: impl Fn(&Tilemap, char) -> bool,
    ) -> bool {
        // The cells from `at - len / 2` to `at + len / 2` that the map has, with 0.01
        // of slack so a box resting exactly on a tile does not count. A point has none.
        let cells = |at: f32, len: f32, origin: f32, n: usize| {
            let half = (len / 2.0 - 0.01).max(0.0);
            let cell = |v: f32| ((v - origin) / t.tile).floor() as i64;
            (cell(at - half).max(0), cell(at + half).min(n as i64 - 1))
        };
        let (r0, r1) = cells(y, h, o.y, t.rows.len());
        (r0..=r1).any(|r| {
            let row = &t.rows[r as usize];
            let (c0, c1) = cells(x, w, o.x, row.len());
            (c0..=c1).any(|c| test(t, row[c as usize]))
        })
    }

    /// Whether a box touches a tile its map calls solid.
    pub(crate) fn solid(&self, at: [f32; 4]) -> bool {
        self.any_under(at, |t, c| t.solid.contains(c))
    }
}

/// Whether the box centred at (`x`, `y`) touches any of the characters in `chars`.
pub fn hits(world: &World, x: f32, y: f32, w: f32, h: f32, chars: &str) -> bool {
    Maps::of(world).any_under([x, y, w, h], |_, c| chars.contains(c))
}

/// Whether the box centred at (`x`, `y`) touches a tile its map calls solid.
pub fn solid(world: &World, x: f32, y: f32, w: f32, h: f32) -> bool {
    Maps::of(world).solid([x, y, w, h])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_draws_and_collides() {
        let dir = std::env::temp_dir().join(format!("noir_tilemap_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("m.txt"), "....\n.==.\n^..=\n").unwrap();
        let scene = "noir-scene 1\n[map]\nPosition x=10 y=0\nTilemap file=m.txt tile=4 legend=\"=#ffffff ^#ff0000\" solid==\n";
        let mut s = crate::scene::load(scene, &crate::scene::Registry::new(), 0).unwrap();
        read_files(&mut s.world, &dir).unwrap();
        let w = &s.world;
        // Row 1 covers y 4..8; columns 1 and 2 cover x 14..22.
        assert!(solid(w, 16.0, 6.0, 1.0, 1.0));
        assert!(!solid(w, 12.0, 6.0, 1.0, 1.0));
        // A box resting on top of the row (bottom at y=4) does not touch it.
        assert!(!solid(w, 16.0, 2.0, 2.0, 4.0));
        assert!(hits(w, 11.0, 10.0, 1.0, 1.0, "^"));
        assert!(!solid(w, -50.0, -50.0, 2.0, 2.0));
        let saved = crate::scene::save(&s, &crate::scene::Registry::new());
        assert!(
            saved.contains("Tilemap file=m.txt tile=4 legend=\"=#ffffff ^#ff0000\" solid=="),
            "{saved}"
        );
        // CORE-5: a dug tile used to come back after loading a save.
        let reg = crate::scene::Registry::new();
        let e = crate::scene::find(w, "map").unwrap();
        assert!(!crate::scene::save_game(&s, &reg).contains("tiles="));
        s.world.get_mut::<Tilemap>(e).unwrap().rows[1][1] = '.';
        let text = crate::scene::save_game(&s, &reg);
        let mut again = crate::scene::load(&text, &reg, 0).unwrap();
        assert_eq!(again.world.state_hash(), s.world.state_hash());
        read_files(&mut again.world, &dir).unwrap();
        assert_eq!(again.world.state_hash(), s.world.state_hash());
        assert!(!solid(&again.world, 16.0, 6.0, 1.0, 1.0));
        assert_eq!(crate::scene::save_game(&again, &reg), text);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn legends_pick_cells_of_a_sheet() {
        let reg = crate::scene::Registry::new();
        let load =
            |line: &str| crate::scene::load(&format!("noir-scene 1\n[m]\n{line}\n"), &reg, 0);
        let s =
            load("Tilemap file=m.txt image=t.png cols=4 rows=2 legend=\"=@7 ^@2#ff0000 ##00ff00\"")
                .unwrap();
        let t = s.world.query::<Tilemap>()[0].1;
        assert_eq!((t.cell('='), t.color('=')), (Some(7), Some([255; 4])));
        assert_eq!(
            (t.cell('^'), t.color('^')),
            (Some(2), Some([255, 0, 0, 255]))
        );
        assert_eq!((t.cell('#'), t.color('#')), (None, Some([0, 255, 0, 255])));
        let again = crate::scene::load(&crate::scene::save(&s, &reg), &reg, 0).unwrap();
        assert_eq!(again.world.state_hash(), s.world.state_hash());
        for (line, why) in [
            ("Tilemap file=m.txt legend==@1", "no `image=`"),
            (
                "Tilemap file=m.txt image=t.png cols=2 legend==@2",
                "has 2 cells",
            ),
            ("Tilemap file=m.txt image=t.png legend==@x", "like =@3"),
        ] {
            let e = load(line).err().unwrap().message;
            assert!(e.contains(why), "{e}");
        }
    }
}
