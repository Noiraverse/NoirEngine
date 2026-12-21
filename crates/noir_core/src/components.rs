//! Built-in 2D components that scenes, the renderer and games share.
//!
//! Their `Debug` output is part of [`crate::World::dump`], so changing a
//! field or a name changes every state hash.

use crate::{Component, World};

/// Center of an entity, in world units. World y grows downward.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}
impl Component for Position {
    const NAME: &'static str = "Position";
}

/// World units per second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Velocity {
    pub x: f32,
    pub y: f32,
}
impl Component for Velocity {
    const NAME: &'static str = "Velocity";
}

/// A solid rectangle centered on the entity's [`Position`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub w: f32,
    pub h: f32,
    /// sRGB, 0..255 per channel, alpha last.
    pub color: [u8; 4],
}
impl Component for Sprite {
    const NAME: &'static str = "Sprite";
}

/// Rotation in radians, positive turning +x toward +y. Sprites draw
/// turned by it about their center; physics writes it for dynamic bodies.
/// In scene files it is `Angle deg=...`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Angle(pub f32);
impl Component for Angle {
    const NAME: &'static str = "Angle";
}

crate::scene_component! {
    /// Where the entity's sprite sits in the draw order: higher `order`
    /// draws on top. With `ysort`, sprites of the same order whose bottom
    /// edge is lower on screen draw on top, for top-down scenes. Without a
    /// `Layer`, a sprite has order 0 and draws in entity order.
    #[derive(Copy)]
    pub struct Layer { order: f32 = 0.0, ysort: bool = false }
}

/// A line of text in the built-in 5x7 pixel font, centered on the
/// entity's [`Position`]. Each font pixel is `size` world units.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub text: String,
    pub size: f32,
    /// sRGB, 0..255 per channel, alpha last.
    pub color: [u8; 4],
}
impl Component for Text {
    const NAME: &'static str = "Text";
}

/// The stable id an entity has in its scene file, such as `paddle_left`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name(pub String);
impl Component for Name {
    const NAME: &'static str = "Name";
}

crate::scene_component! {
    /// Draws the entity's [`Sprite`] with a PNG instead of a flat color; the
    /// sprite's color tints it (white keeps the image as is). `file` is
    /// relative to the scene file. For a sprite sheet, `cols` x `rows` equal
    /// cells, numbered left to right then top to bottom, and `cell` picks one.
    pub struct Image { file: String = "", cols: u32 = 1, rows: u32 = 1, cell: u32 = 0 }
}

impl Image {
    /// The picked cell as `[u_min, v_min, u_max, v_max]`.
    pub fn uv(&self) -> [f32; 4] {
        let (cols, rows) = (self.cols.max(1), self.rows.max(1));
        let cell = self.cell % (cols * rows);
        let (c, r) = ((cell % cols) as f32, (cell / cols) as f32);
        let (w, h) = (1.0 / cols as f32, 1.0 / rows as f32);
        [c * w, r * h, (c + 1.0) * w, (r + 1.0) * h]
    }
}

crate::scene_component! {
    /// Steps the entity's [`Image`] through `count` sheet cells starting at
    /// `first`, showing each for `every` frames. Without `looping` it stops
    /// on the last cell. `tick` counts frames shown so far.
    pub struct Animation { first: u32 = 0, count: u32 = 1, every: u32 = 6, looping: bool = true, tick: u32 = 0 }
}

/// Built-in system: advances every [`Animation`] by one frame.
pub fn animate(world: &mut World) {
    for e in world.entities_with::<Animation>() {
        let a = world.get_mut::<Animation>(e).unwrap();
        let step = a.tick / a.every.max(1);
        let n = a.count.max(1);
        let cell = a.first + if a.looping { step % n } else { step.min(n - 1) };
        a.tick = a.tick.saturating_add(1);
        if let Some(img) = world.get_mut::<Image>(e) {
            img.cell = cell;
        }
    }
}
