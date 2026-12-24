//! The tiles of maps and the cells of boards, as rules get them and give them back.
//!
//! `game_runtime.na` says what is where in the lists.

use noir_core::board::{self, Board};
use noir_core::components::Position;
use noir_core::tilemap::Tilemap;
use noir_core::{Entity, World};

use crate::library::{List, Texts, items, text_at};

const MAP: usize = 8;
const BOARD: usize = 6;

#[derive(Default)]
pub(crate) struct Grids {
    maps: Vec<u64>,
    /// Places in `letters`, counted from 1. 0 is for what no row reaches.
    tiles: Vec<u64>,
    letters: Vec<char>,
    letter_texts: Vec<u64>,
    boards: Vec<u64>,
    cells: Vec<f32>,
    /// The world's stamps of what `tiles` and `cells` are from, or 0.
    stamps: [u64; 2],
}

/// Whether something changed since the last time.
fn is_new<T: noir_core::Component>(world: &World, stamp: &mut u64) -> bool {
    let since = std::mem::replace(stamp, world.stamp::<T>());
    since == 0
        || world
            .changed_since::<T>(since)
            .is_none_or(|c| !c.is_empty())
}

impl Grids {
    /// Notes what the world has now.
    pub(crate) fn read(&mut self, world: &World) {
        let new = is_new::<Tilemap>(world, &mut self.stamps[0]);
        if new {
            self.tiles.clear();
        }
        self.maps.clear();
        let mut first = 0;
        for (e, t) in world.query::<Tilemap>() {
            let (rows, cols) = (t.rows.len(), t.rows.iter().map(Vec::len).max());
            let cols = cols.unwrap_or(0);
            let at = world.get::<Position>(e).copied();
            let at = at.unwrap_or(Position { x: 0.0, y: 0.0 });
            let bits = |n: f32| u64::from(n.to_bits());
            let [x, y, size] = [at.x, at.y, t.tile].map(bits);
            let (wide, high) = (cols as u64, rows as u64);
            self.maps
                .extend([e.id(), first as u64, wide, high, x, y, size, 0]);
            first += rows * cols;
            for row in t.rows.iter().filter(|_| new) {
                self.tiles
                    .extend(row.iter().map(|c| place_of(&mut self.letters, *c)));
                self.tiles.resize(self.tiles.len() + cols - row.len(), 0);
            }
        }
        if is_new::<Board>(world, &mut self.stamps[1]) {
            self.cells.clear();
            self.boards.clear();
            for (e, b) in world.query::<Board>() {
                let first = self.cells.len() as u64;
                let outside = b.outside.to_bits().into();
                let (cols, rows) = (b.cols.into(), b.rows.into());
                self.boards.extend([e.id(), first, cols, rows, outside, 0]);
                self.cells.extend(&b.cells);
            }
        }
    }

    /// Hands everything over for one event.
    pub(crate) fn lend(&mut self, lists: [*mut List; 5], texts: &mut Texts) {
        self.letter_texts.clear();
        self.letter_texts.push(texts.add(""));
        for c in &self.letters {
            self.letter_texts
                .push(texts.add(c.encode_utf8(&mut [0; 4])));
        }
        // The rules can use this many new letters before they need memory of their own.
        self.letter_texts.reserve(64);
        let [maps, tiles, letters, boards, cells] = lists;
        lend(maps, &mut self.maps);
        lend(tiles, &mut self.tiles);
        lend(letters, &mut self.letter_texts);
        lend(boards, &mut self.boards);
        lend(cells, &mut self.cells);
    }

    /// Puts what the rules changed into the world.
    pub(crate) fn take_back(&mut self, world: &mut World, lists: [*mut List; 5]) {
        let texts: &[u64] = items(lists[2]);
        for at in texts.iter().skip(1 + self.letters.len()) {
            self.letters.extend(text_at(*at).chars().next());
        }
        for map in self.maps.chunks_mut(MAP).filter(|m| m[7] != 0) {
            let [id, first, cols, rows, ..] = *map else {
                unreachable!("they come in eights")
            };
            map[7] = 0;
            let Some(t) = there::<Tilemap>(world, id) else {
                continue;
            };
            let (first, cols) = (first as usize, cols as usize);
            for r in 0..rows as usize {
                let tiles = &self.tiles[first + r * cols..][..cols];
                for (c, tile) in tiles.iter().enumerate().filter(|(_, tile)| **tile != 0) {
                    let letter = self.letters[*tile as usize - 1];
                    if t.rows[r].get(c) != Some(&letter) {
                        t.set(r as i64, c as i64, letter);
                    }
                }
            }
            // A row that grew has spaces where it had nothing, which the list doesn't know.
            self.stamps[0] = 0;
        }
        for b in self.boards.chunks_mut(BOARD).filter(|b| b[5] != 0) {
            let [id, first, cols, rows, ..] = *b else {
                unreachable!("they come in sixes")
            };
            b[5] = 0;
            let cells = &self.cells[first as usize..][..(cols * rows) as usize];
            let board = there::<Board>(world, id);
            if let Some(board) = board.filter(|b| b.cells.len() == cells.len()) {
                board.cells.copy_from_slice(cells);
                self.stamps[1] = 0;
            }
        }
    }

    /// Draws the boards again, which the rules could also have changed by their fields.
    pub(crate) fn show(world: &mut World) {
        if world.knows::<Board>() {
            for e in world.entities_with::<Board>() {
                board::show(world, e);
            }
        }
    }

    /// The rules stopped, so what they have now isn't what the world has.
    pub(crate) fn forget(&mut self) {
        self.stamps = [0; 2];
    }
}

/// The component of a thing that the rules may have destroyed or changed since.
fn there<T: noir_core::Component>(world: &mut World, id: u64) -> Option<&mut T> {
    world.get_mut::<T>(Entity::from_id(id)?)
}

fn place_of(letters: &mut Vec<char>, c: char) -> u64 {
    let at = letters.iter().position(|l| *l == c);
    let at = at.unwrap_or_else(|| {
        letters.push(c);
        letters.len() - 1
    });
    at as u64 + 1
}

fn lend<T>(list: *mut List, of: &mut Vec<T>) {
    // SAFETY: `list` is one of the lists that the library named, and `of` stays as it is until the event is over.
    unsafe { *list = List::new(of.len(), of.capacity(), of.as_mut_ptr() as usize) }
}
