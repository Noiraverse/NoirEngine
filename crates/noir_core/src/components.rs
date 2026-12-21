//! Built-in 2D components that scenes, the renderer and games share.
//!
//! Their `Debug` output is part of [`crate::World::dump`], so changing a
//! field or a name changes every state hash.

use crate::Component;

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
