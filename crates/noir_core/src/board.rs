//! Boards: a number for each cell of a grid, for games such as falling blocks, mines or cards,
//! and for lists that change.
//!
//! ```text
//! [well]
//! Board cols=10 rows=20 outside=1
//! Position x=120 y=10
//! Tilemap tile=8 legend="1#5b6ea8 2#e05a5a"
//! ```
//!
//! A [`Tilemap`] without a `file` on the same thing draws the board: 0 to 9 are the tiles `0` to
//! `9`, and 10 to 35 are `a` to `z`.

use std::fmt;

use crate::fields::FieldData;
use crate::scene::{FieldValue, Fields, SceneComponent};
use crate::tilemap::Tilemap;
use crate::{Component, Entity, World};

/// The most cells a board can have.
const MOST: u64 = 1_000_000;

#[derive(Clone, PartialEq)]
/// A number for each cell of a grid.
pub struct Board {
    /// Cells across.
    pub cols: u32,
    /// Cells down.
    pub rows: u32,
    /// What [`Board::get`] gives for a cell that isn't on the board.
    pub outside: f32,
    /// Row by row, from the top left. There are always `cols * rows`.
    pub cells: Vec<f32>,
}

impl Component for Board {
    const NAME: &'static str = "Board";
}

impl Default for Board {
    fn default() -> Self {
        Board::new(10, 10)
    }
}

impl Board {
    /// A board with 0 in every cell.
    pub fn new(cols: u32, rows: u32) -> Board {
        Board {
            cols,
            rows,
            outside: 0.0,
            cells: vec![0.0; cols as usize * rows as usize],
        }
    }

    /// Where a cell is in `cells`.
    pub fn place(&self, col: i64, row: i64) -> Option<usize> {
        let (cols, rows) = (i64::from(self.cols), i64::from(self.rows));
        let on = (0..cols).contains(&col) && (0..rows).contains(&row);
        on.then(|| (row * cols + col) as usize)
    }

    /// The number in a cell, or `outside`.
    pub fn get(&self, col: i64, row: i64) -> f32 {
        self.place(col, row).map_or(self.outside, |i| self.cells[i])
    }

    /// Changes the number in a cell. Says whether there is such a cell.
    pub fn set(&mut self, col: i64, row: i64, n: f32) -> bool {
        let at = self.place(col, row);
        at.map(|i| self.cells[i] = n).is_some()
    }

    fn text(&self) -> String {
        // Zeros at the end say nothing.
        let used = self.cells.iter().rposition(|n| *n != 0.0);
        let used = &self.cells[..used.map_or(0, |i| i + 1)];
        used.iter()
            .map(f32::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The tile that stands for a number.
    fn tile(n: f32) -> char {
        let whole = n.is_finite() && (0.0..36.0).contains(&n);
        let digit = whole.then(|| char::from_digit(n as u32, 36)).flatten();
        digit.unwrap_or('?')
    }
}

impl fmt::Debug for Board {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Board")
            .field("cols", &self.cols)
            .field("rows", &self.rows)
            .field("outside", &self.outside)
            .field("cells", &self.text())
            .finish()
    }
}

impl SceneComponent for Board {
    fn schema() -> crate::fields::Schema {
        crate::fields::schema("cols:whole=10 rows:whole=10 outside=0 cells=")
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let (cols, rows) = (u32::read(f, "cols", 10)?, u32::read(f, "rows", 10)?);
        let count = u64::from(cols) * u64::from(rows);
        if count == 0 || count > MOST {
            return Err(format!(
                "a board has from 1 to {MOST} cells, and {cols} times {rows} is {count}."
            ));
        }
        let mut board = Board::new(cols, rows);
        board.outside = f.f32("outside", Some(0.0))?;
        let text = f.text("cells", Some(""))?;
        for (i, word) in text.split_whitespace().enumerate() {
            let n = word.parse().ok().filter(|n: &f32| n.is_finite());
            let n = n.ok_or_else(|| {
                format!("`cells` has numbers with spaces between, such as \"0 1 1 0\", and `{word}` is none.")
            })?;
            *board.cells.get_mut(i).ok_or_else(|| {
                format!("`cells` has more numbers than the board has cells, which is {count}.")
            })? = n;
        }
        Ok(board)
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("cols", self.cols.to_string()),
            ("rows", self.rows.to_string()),
            ("outside", self.outside.to_string()),
            ("cells", self.text()),
        ]
    }
    fn set_field(&mut self, name: &str, value: &FieldData) -> Result<(), String> {
        let mut pairs: Vec<(String, String)> = self
            .to_fields()
            .into_iter()
            .filter(|(n, _)| *n != name && *n != "cells")
            .map(|(n, v)| (n.to_string(), v))
            .collect();
        pairs.push((name.into(), value.text()));
        let mut new: Board = crate::scene::from_pairs(pairs)?;
        if name != "cells" {
            // What is on both the old and the new board stays in its cell.
            for row in 0..self.rows.min(new.rows).into() {
                for col in 0..self.cols.min(new.cols).into() {
                    new.set(col, row, self.get(col, row));
                }
            }
        }
        *self = new;
        Ok(())
    }
}

/// Puts what is on the board `e` into its [`Tilemap`], if that has no file.
pub fn show(world: &mut World, e: Entity) {
    let (Some(b), Some(t)) = (world.get::<Board>(e), world.get::<Tilemap>(e)) else {
        return;
    };
    if !t.file.is_empty() {
        return;
    }
    let rows = b.cells.chunks(b.cols as usize);
    let rows: Vec<Vec<char>> = rows
        .map(|r| r.iter().map(|n| Board::tile(*n)).collect())
        .collect();
    if t.rows != rows {
        let t = world.get_mut::<Tilemap>(e).expect("it has one");
        t.rows.clone_from(&rows);
        t.original = rows;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Registry, find, load, save_game};

    #[test]
    fn a_board_keeps_its_cells_and_shows_them() {
        let reg = Registry::new();
        let scene = "noir-scene 1\n[b]\nPosition\nTilemap tile=8 legend=\"1#ffffff\" solid=\"1\"\n\
             Board cols=3 rows=2 outside=7 cells=\"0 1 0 0 12 40\"\n";
        let mut s = load(scene, &reg, 0).unwrap();
        let none = |_: &str| -> Result<String, String> { panic!("it has no file") };
        crate::tilemap::read_files_with(&mut s.world, &none).unwrap();
        let e = find(&s.world, "b").unwrap();
        let rows = |w: &World| {
            let t = w.get::<Tilemap>(e).unwrap();
            t.rows
                .iter()
                .map(|r| r.iter().collect())
                .collect::<Vec<String>>()
        };
        assert_eq!(rows(&s.world), ["010", "0c?"]);
        assert!(crate::tilemap::solid(&s.world, 12.0, 4.0, 1.0, 1.0));
        let b = s.world.get_mut::<Board>(e).unwrap();
        assert_eq!(
            [b.get(1, 0), b.get(-1, 0), b.get(3, 0), b.get(0, 2)],
            [1.0, 7.0, 7.0, 7.0]
        );
        assert!(b.set(2, 0, 2.5) && !b.set(0, 2, 1.0));
        b.set_field("cols", &FieldData::Whole(2)).unwrap();
        b.set_field("rows", &FieldData::Whole(3)).unwrap();
        assert_eq!(b.cells, [0.0, 1.0, 0.0, 12.0, 0.0, 0.0]);
        show(&mut s.world, e);
        assert_eq!(rows(&s.world), ["01", "0c", "00"]);
        // A saved game has them too.
        let text = save_game(&s, &reg);
        let mut again = load(&text, &reg, 0).unwrap();
        crate::tilemap::read_files_with(&mut again.world, &none).unwrap();
        assert_eq!(again.world.state_hash(), s.world.state_hash());
        assert_eq!(save_game(&again, &reg), text);
    }

    #[test]
    fn it_says_what_is_wrong() {
        for (line, why) in [
            ("cols=0", "10 is 0"),
            ("cols=4000000000 rows=4000000000", "from 1 to 1000000"),
            ("cols=2 rows=1 cells=\"1 2 3\"", "which is 2"),
            ("cells=\"1 x\"", "`x` is none"),
            ("cells=\"nan\"", "`nan` is none"),
        ] {
            let e = load(
                &format!("noir-scene 1\n[b]\nBoard {line}\n"),
                &Registry::new(),
                0,
            );
            let e = e.err().unwrap().message;
            assert!(e.contains(why), "{e}");
        }
    }
}
