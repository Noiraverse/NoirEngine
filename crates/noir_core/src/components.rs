//! Built-in 2D components that scenes, the renderer and games share.
//!
//! Their `Debug` output is part of [`crate::World::dump`], so changing a
//! field or a name changes every state hash.

use std::fmt;

use crate::{Component, Entity, World};

/// Center of an entity, in world units. World y grows downward.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    /// Left to right.
    pub x: f32,
    /// Top to bottom.
    pub y: f32,
}
impl Component for Position {
    const NAME: &'static str = "Position";
    fn blank() -> Option<Self> {
        Some(Position { x: 0.0, y: 0.0 })
    }
}

/// World units per second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Velocity {
    /// Rightward speed.
    pub x: f32,
    /// Downward speed.
    pub y: f32,
}
impl Component for Velocity {
    const NAME: &'static str = "Velocity";
    fn blank() -> Option<Self> {
        Some(Velocity { x: 0.0, y: 0.0 })
    }
}

/// A solid rectangle centered on the entity's [`Position`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    /// Width in world units.
    pub w: f32,
    /// Height in world units.
    pub h: f32,
    /// sRGB, 0..255 per channel, alpha last.
    pub color: [u8; 4],
}
impl Component for Sprite {
    const NAME: &'static str = "Sprite";
    fn blank() -> Option<Self> {
        Some(Sprite {
            w: 0.0,
            h: 0.0,
            color: [0; 4],
        })
    }
}

/// Rotation in radians, positive turning +x toward +y. Sprites draw
/// turned by it about their center; physics writes it for dynamic bodies.
/// In scene files it is `Angle deg=...`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Angle(pub f32);
impl Component for Angle {
    const NAME: &'static str = "Angle";
    fn blank() -> Option<Self> {
        Some(Angle(0.0))
    }
}

crate::scene_component! {
    /// Where the entity's sprite sits in the draw order: higher `order`
    /// draws on top. With `ysort`, sprites of the same order whose bottom
    /// edge is lower on screen draw on top, for top-down scenes. Without a
    /// `Layer`, a sprite has order 0 and draws in entity order.
    #[derive(Copy)]
    pub struct Layer { order: f32 = 0.0, ysort: bool = false }
}

crate::scene_component! {
    /// Pins the entity's sprite or text to the screen instead of the world,
    /// for HUDs and menus: the camera doesn't move it and it draws over
    /// everything. `x` and `y` pick the point on the screen, 0 to 1 from the
    /// left and top edge (0.5 is the middle, 1 the right or bottom edge),
    /// and `dx`, `dy` offset it in view units. The screen is the scene's view
    /// widened (or made taller) to the window's shape, so a HUD stays at its
    /// edge at 4:3, 16:9 or 21:9. The entity's `Position` is ignored.
    #[derive(Copy)]
    pub struct Anchor { x: f32 = 0.5, y: f32 = 0.5, dx: f32 = 0.0, dy: f32 = 0.0 }
}

impl Anchor {
    /// Where the middle of something `size` large is on a `screen`, from its top left corner.
    pub fn place(&self, margin: Option<&Margin>, size: [f32; 2], screen: [f32; 2]) -> [f32; 2] {
        let at = [self.x * screen[0] + self.dx, self.y * screen[1] + self.dy];
        let Some(margin) = margin else {
            return at;
        };
        [0, 1].map(|i| {
            let near = size[i] / 2.0 + margin.size;
            let far = screen[i] - near;
            if near < far {
                at[i].clamp(near, far)
            } else {
                screen[i] / 2.0
            }
        })
    }
}

crate::scene_component! {
    /// Beside an [`Anchor`], keeps the whole text and sprite on the screen, at least `size` view
    /// units from its edges. So `Anchor x=0 y=0` with a `Margin` starts in the top left corner,
    /// and a number at `x=1` grows to the left. What is larger than the screen sits in the middle.
    #[derive(Copy)]
    pub struct Margin { size: f32 = 4.0 }
}

/// Finds a [`Margin`] that has no [`Anchor`].
pub fn check(world: &World) -> Result<(), String> {
    let lines = world.entities_with::<Line>().into_iter();
    let shapes = lines.map(|e| (e, "Line"));
    let rings = world.entities_with::<Ring>().into_iter();
    for (e, what) in shapes.chain(rings.map(|e| (e, "Ring"))) {
        if world.get::<crate::space::Transform>(e).is_some() {
            let id = world.get::<Name>(e).map_or("", |n| n.0.as_str());
            return Err(format!(
                "[{id}]: `{what}` is drawn in 2D only, on a thing with a `Position` or an `Anchor`. In 3D, use a thin `Mesh`."
            ));
        }
    }
    let alone = |(e, _): &(Entity, &Margin)| world.get::<Anchor>(*e).is_none();
    let Some((e, _)) = world.query::<Margin>().into_iter().find(alone) else {
        return Ok(());
    };
    let id = world.get::<Name>(e).map_or("", |n| n.0.as_str());
    Err(format!(
        "[{id}]: `Margin` needs an `Anchor` on the same thing, because only those have a place on the screen."
    ))
}

crate::scene_component! {
    /// The 2D view. It centers on (`x`, `y`), or chases the entity named
    /// `target`, closing `follow` of the distance each frame (1 snaps).
    /// `zoom` 2 shows things twice as big. When `right` > `left` (and
    /// `bottom` > `top`) the view stays inside those bounds. Setting `shake`
    /// jolts the view by up to that many units, fading by `fade` units a
    /// second; `ox`, `oy` and `tick` are the shake's current state.
    pub struct Camera2d { x: f32 = 0.0, y: f32 = 0.0, target: String = "", follow: f32 = 1.0, zoom: f32 = 1.0,
                          left: f32 = 0.0, top: f32 = 0.0, right: f32 = 0.0, bottom: f32 = 0.0,
                          shake: f32 = 0.0, fade: f32 = 8.0, ox: f32 = 0.0, oy: f32 = 0.0, tick: u32 = 0 }
}

/// Built-in system: moves every [`Camera2d`] toward its target and steps
/// its shake. The shake comes from a hash of `tick`, not the world's random
/// numbers, so adding a shake leaves the rest of a game's randomness alone.
pub fn follow(world: &mut World) {
    let pace = crate::time::pace(world);
    for e in world.entities_with::<Camera2d>() {
        let c = world.get::<Camera2d>(e).unwrap();
        let goal = if c.target.is_empty() {
            None
        } else {
            crate::scene::find(world, &c.target)
                .and_then(|t| world.get::<Position>(t))
                .copied()
        };
        let c = world.get_mut::<Camera2d>(e).unwrap();
        if let Some(p) = goal {
            c.x += (p.x - c.x) * c.follow;
            c.y += (p.y - c.y) * c.follow;
        }
        c.tick = c.tick.wrapping_add(pace.ticks);
        let noise = |salt: u32| {
            let mut h = c.tick.wrapping_mul(0x9e37_79b9) ^ salt.wrapping_mul(0x85eb_ca6b);
            h ^= h >> 15;
            h = h.wrapping_mul(0x2c1b_3c6d);
            h ^= h >> 12;
            (h & 0xffff) as f32 / 32767.5 - 1.0
        };
        (c.ox, c.oy) = (c.shake * noise(1), c.shake * noise(2));
        c.shake = (c.shake - c.fade * pace.dt).max(0.0);
    }
}

/// A 2D point light at the entity's [`Position`]. Once a scene has one,
/// sprites and tiles are lit: they keep the [`Lighting2d`] ambient share of
/// their color, plus each light's `color` times `intensity`, fading to
/// nothing at `radius`. Text and particles stay unlit. Things with a [`Shadow`]
/// keep it from what is behind them.
#[derive(Clone, PartialEq)]
pub struct Light2d {
    /// Distance at which the light fades to nothing, in world units.
    pub radius: f32,
    /// Brightness at the center; 1 adds the full color.
    pub intensity: f32,
    /// sRGB, alpha ignored.
    pub color: [u8; 4],
    /// Whether things with a [`Shadow`] stop it.
    pub shadows: bool,
}
// Leaves `shadows` out of dumps while it's on, so state hashes from before it existed still match.
impl fmt::Debug for Light2d {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut d = f.debug_struct("Light2d");
        d.field("radius", &self.radius)
            .field("intensity", &self.intensity)
            .field("color", &self.color);
        if !self.shadows {
            d.field("shadows", &self.shadows);
        }
        d.finish()
    }
}
impl Component for Light2d {
    const NAME: &'static str = "Light2d";
}

impl crate::scene::SceneComponent for Light2d {
    fn from_fields(f: &mut crate::scene::Fields) -> Result<Self, String> {
        Ok(Light2d {
            radius: f.f32("radius", Some(64.0))?,
            intensity: f.f32("intensity", Some(1.0))?,
            color: f.color("color", Some([255; 4]))?,
            shadows: <bool as crate::scene::FieldValue>::read(f, "shadows", true)?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("radius", self.radius.to_string()),
            ("intensity", self.intensity.to_string()),
            ("color", crate::scene::color_text(self.color)),
            ("shadows", self.shadows.to_string()),
        ]
    }
}

crate::scene_component! {
    /// Casts a shadow in the light of every [`Light2d`]. A sprite does it as the box that it is, or
    /// as a circle with `round`, and a tilemap with its `solid` tiles. The light still gets `depth`
    /// units into the thing and fades out there, so its near side can be seen.
    #[derive(Copy)]
    pub struct Shadow { round: bool = false, depth: f32 = 6.0 }
}

/// Finds things in a scene whose [`Shadow`] does nothing.
pub(crate) fn no_shadow(world: &World) -> Vec<String> {
    let mut found = Vec::new();
    for (e, _) in world.query::<Shadow>() {
        let id = world.get::<Name>(e).map_or("", |n| &n.0);
        if world.get::<crate::space::Transform>(e).is_some() {
            found.push(format!(
                "[{id}]: `Shadow` is for 2D. In 3D everything casts a shadow in the light of a `Sun`, and of a `Light` with `shadows=true`."
            ));
        } else if let Some(t) = world.get::<crate::tilemap::Tilemap>(e) {
            if t.solid.is_empty() {
                found.push(format!(
                    "[{id}]: the tiles in `solid` cast the shadow, and this `Tilemap` has none. Add for example `solid=\"#\"`."
                ));
            }
        } else if world.get::<Sprite>(e).is_none() {
            found.push(format!(
                "[{id}]: `Shadow` needs a `Sprite` or a `Tilemap` on the same thing, because that is what casts it."
            ));
        }
    }
    found
}

crate::scene_component! {
    /// How much light lit sprites keep away from every [`Light2d`]: 0 is
    /// black, 1 is fully lit. Without one, a scene with lights uses 0.15.
    #[derive(Copy)]
    pub struct Lighting2d { ambient: f32 = 0.15 }
}

/// A line of text in the built-in 5x7 pixel font, or in `font`, centered
/// on the entity's [`Position`]. Each font pixel is `size` world units.
#[derive(Clone, PartialEq)]
pub struct Text {
    /// The line to draw.
    pub text: String,
    /// World units per pixel-font pixel.
    pub size: f32,
    /// sRGB, 0..255 per channel, alpha last.
    pub color: [u8; 4],
    /// A TrueType or OpenType font file, relative to the scene; empty for
    /// the built-in pixel font.
    pub font: String,
}
// Leaves `font` out of dumps while it's empty, so state hashes from before it existed still match.
impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut d = f.debug_struct("Text");
        d.field("text", &self.text)
            .field("size", &self.size)
            .field("color", &self.color);
        if !self.font.is_empty() {
            d.field("font", &self.font);
        }
        d.finish()
    }
}
impl Component for Text {
    const NAME: &'static str = "Text";
    fn blank() -> Option<Self> {
        Some(Text {
            text: String::new(),
            size: 0.0,
            color: [0; 4],
            font: String::new(),
        })
    }
}

/// The stable id an entity has in its scene file, such as `paddle_left`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name(pub String);
impl Component for Name {
    const NAME: &'static str = "Name";
    fn blank() -> Option<Self> {
        Some(Name(String::new()))
    }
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
        // u64, so a huge sheet like 65536 x 65536 cells can't wrap to 0 (CODE-3).
        let (cols, rows) = (u64::from(self.cols.max(1)), u64::from(self.rows.max(1)));
        let cell = u64::from(self.cell) % (cols * rows);
        let (c, r) = ((cell % cols) as f32, (cell / cols) as f32);
        let (w, h) = (1.0 / cols as f32, 1.0 / rows as f32);
        [c * w, r * h, (c + 1.0) * w, (r + 1.0) * h]
    }
}

crate::scene_component! {
    /// Draws a straight line from the thing to the point `x`, `y` away from it, `w` units wide. It
    /// turns with the thing's [`Angle`].
    #[derive(Copy)]
    pub struct Line { x: f32 = 0.0, y: f32 = 0.0, w: f32 = 1.0, color: [u8; 4] = [255; 4] }
}

crate::scene_component! {
    /// Draws a circle around the thing: `r` is how far its outer edge is, and `w` how wide the line
    /// is, inward from there. With `w` as large as `r` it's a full disc. `part` below 1 draws only
    /// that part of it, from the top and clockwise, or from where the thing's [`Angle`] points.
    #[derive(Copy)]
    pub struct Ring { r: f32 = 10.0, w: f32 = 1.0, part: f32 = 1.0, color: [u8; 4] = [255; 4] }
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
        let ticks = crate::time::pace_of(world, e).ticks;
        let a = world.get_mut::<Animation>(e).unwrap();
        let step = a.tick / a.every.max(1);
        let n = a.count.max(1);
        let cell = a.first + if a.looping { step % n } else { step.min(n - 1) };
        a.tick = a.tick.saturating_add(ticks);
        if let Some(img) = world.get_mut::<Image>(e) {
            img.cell = cell;
        }
    }
}

/// Where the lines of a [`Paragraph`] begin or end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// All begin at the left.
    Left,
    /// Each is in the middle.
    Center,
    /// All end at the right.
    Right,
}

impl crate::scene::FieldValue for Align {
    const WORDS: Option<&'static str> = Some("left, center or right");
    fn read(f: &mut crate::scene::Fields, key: &str, default: Self) -> Result<Self, String> {
        let text = f.text(key, Some(&default.write()))?;
        Self::from_data(&crate::fields::FieldData::Text(text.as_str().into()))
            .ok_or_else(|| format!("`{key}` must be left, center or right, got `{text}`."))
    }
    fn write(&self) -> String {
        match self {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
        }
        .into()
    }
    fn from_data(data: &crate::fields::FieldData) -> Option<Self> {
        match data {
            crate::fields::FieldData::Text(t) => match &**t {
                "left" => Some(Align::Left),
                "center" => Some(Align::Center),
                "right" => Some(Align::Right),
                _ => None,
            },
            _ => None,
        }
    }
}

crate::scene_component! {
    /// Makes the entity's [`Text`] a block of several lines, still around its place. Words that
    /// don't fit into `width` units go to the next line. With a `speed`, that many letters appear
    /// in a second. `shown` counts them, and `done` is true once all are there. A game that
    /// changes the text sets `shown` to 0 to begin again, or to a high number to show all at once.
    #[derive(Copy)]
    pub struct Paragraph { width: f32 = 0.0, align: Align = Align::Left, speed: f32 = 0.0, shown: f32 = 0.0, done: bool = false }
}

impl Paragraph {
    /// How many letters are there by now.
    pub fn letters(&self) -> usize {
        if self.speed > 0.0 {
            self.shown as usize
        } else {
            usize::MAX
        }
    }
}

/// Built-in system: shows more letters of every [`Paragraph`] with a `speed`.
pub fn write_out(world: &mut World) {
    for e in world.entities_with::<Paragraph>() {
        let dt = crate::time::pace_of(world, e).dt;
        let count = world
            .get::<Text>(e)
            .map_or(0, |t| t.text.chars().count() as u32);
        let mut p = *world.get::<Paragraph>(e).expect("listed");
        let was = p;
        if p.speed > 0.0 {
            // It stops at the end, so what still stands doesn't change.
            p.shown = (p.shown + p.speed * dt).clamp(0.0, count as f32);
        }
        p.done = p.speed <= 0.0 || p.shown >= count as f32;
        if p != was
            && let Some(now) = world.get_mut::<Paragraph>(e)
        {
            *now = p;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_sheets_pick_a_cell() {
        // CODE-3: cols * rows wrapped to 0 in u32 and divided by zero.
        let img = Image {
            file: String::new(),
            cols: 65536,
            rows: 65536,
            cell: 3,
        };
        let [u0, v0, u1, _] = img.uv();
        assert!(u1 > u0 && v0 == 0.0, "{:?}", img.uv());
    }
}
