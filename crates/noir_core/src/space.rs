//! Components for 3D scenes. A scene with a `Camera3d` draws its `Mesh`
//! entities in 3D, under any sprites and text (which become a HUD). Y is up;
//! the camera looks from its position toward its target.

use crate::Component;
use crate::math;
use crate::scene::{Fields, SceneComponent, color_text};

crate::scene_component! {
    /// Where a 3D entity is: position, rotation in degrees (yaw turns about
    /// Y, then pitch about X, then roll about Z) and a uniform scale.
    #[derive(Copy)]
    pub struct Transform { x: f32 = 0.0, y: f32 = 0.0, z: f32 = 0.0,
                           yaw: f32 = 0.0, pitch: f32 = 0.0, roll: f32 = 0.0, scale: f32 = 1.0 }
}

crate::scene_component! {
    /// Stretches a 3D entity's mesh along its own x, y and z axes (before
    /// it turns), on top of the `Transform`'s uniform `scale`.
    #[derive(Copy)]
    pub struct Scale { x: f32 = 1.0, y: f32 = 1.0, z: f32 = 1.0 }
}

crate::scene_component! {
    /// The scene's camera: it sits at (`x`, `y`, `z`) and looks at
    /// (`tx`, `ty`, `tz`). `fov` is the vertical field of view in degrees.
    #[derive(Copy)]
    pub struct Camera3d { x: f32 = 0.0, y: f32 = 5.0, z: f32 = 10.0,
                          tx: f32 = 0.0, ty: f32 = 0.0, tz: f32 = 0.0,
                          fov: f32 = 60.0, near: f32 = 0.1, far: f32 = 1000.0 }
}

/// The directional light: the direction it shines in, how much light the shaded side still gets
/// (0 is black, 1 is no shading), and whether it casts shadows.
#[derive(Clone, Copy, PartialEq)]
pub struct Sun {
    /// The direction it shines in, to the right.
    pub x: f32,
    /// The direction it shines in, up.
    pub y: f32,
    /// The direction it shines in, toward the front.
    pub z: f32,
    /// How much light the shaded side keeps, 0 to 1. It doesn't depend on `intensity`.
    pub ambient: f32,
    /// Whether it casts shadows.
    pub shadows: bool,
    /// sRGB, alpha ignored.
    pub color: [u8; 4],
    /// Brightness; 0 turns it off and leaves the `ambient` light.
    pub intensity: f32,
}

impl Default for Sun {
    fn default() -> Self {
        Sun {
            x: -0.4,
            y: -1.0,
            z: -0.6,
            ambient: 0.3,
            shadows: true,
            color: [255; 4],
            intensity: 1.0,
        }
    }
}

// As it was before `color` and `intensity`, for suns without them, so that older recordings fit.
impl std::fmt::Debug for Sun {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut s = f.debug_struct("Sun");
        s.field("x", &self.x)
            .field("y", &self.y)
            .field("z", &self.z)
            .field("ambient", &self.ambient)
            .field("shadows", &self.shadows);
        if self.color != [255; 4] {
            s.field("color", &self.color);
        }
        if self.intensity != 1.0 {
            s.field("intensity", &self.intensity);
        }
        s.finish()
    }
}

impl Component for Sun {
    const NAME: &'static str = "Sun";
}

impl SceneComponent for Sun {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let d = Sun::default();
        let sun = Sun {
            x: f.f32("x", Some(d.x))?,
            y: f.f32("y", Some(d.y))?,
            z: f.f32("z", Some(d.z))?,
            ambient: f.f32("ambient", Some(d.ambient))?,
            shadows: f.bool("shadows", d.shadows)?,
            color: f.color("color", Some(d.color))?,
            intensity: f.f32("intensity", Some(d.intensity))?,
        };
        if sun.intensity < 0.0 {
            return Err(format!(
                "`intensity` must be 0 or more, got `{}`.",
                sun.intensity
            ));
        }
        Ok(sun)
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("x", self.x.to_string()),
            ("y", self.y.to_string()),
            ("z", self.z.to_string()),
            ("ambient", self.ambient.to_string()),
            ("shadows", self.shadows.to_string()),
            ("color", color_text(self.color)),
            ("intensity", self.intensity.to_string()),
        ]
    }
}

/// What a 3D entity looks like: a built-in `shape` (cube, sphere or plane,
/// each 1 unit across) or a mesh `file`, in a color.
#[derive(Clone, PartialEq)]
pub struct Mesh {
    /// Built-in shape: `cube`, `sphere` or `plane`; empty when `file` is set.
    pub shape: String,
    /// A glTF file relative to the scene; empty for a built-in shape.
    pub file: String,
    /// sRGB, 0..255 per channel, alpha last.
    pub color: [u8; 4],
    /// glTF metallic-roughness material, 0..1 each; `None` uses the
    /// model's own, or 0 and 1 (a rough non-metal) for built-in shapes.
    pub metallic: Option<f32>,
    /// See `metallic`.
    pub roughness: Option<f32>,
    /// Whether light and shadow fall on it. `false` shows its plain color in the dark too, as for a
    /// lamp, a screen or a ghost.
    pub lit: bool,
}

// As it was before `lit`, for meshes that are, so that older recordings still fit.
impl std::fmt::Debug for Mesh {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut s = f.debug_struct("Mesh");
        s.field("shape", &self.shape)
            .field("file", &self.file)
            .field("color", &self.color)
            .field("metallic", &self.metallic)
            .field("roughness", &self.roughness);
        if !self.lit {
            s.field("lit", &false);
        }
        s.finish()
    }
}

impl Component for Mesh {
    const NAME: &'static str = "Mesh";
    fn blank() -> Option<Self> {
        Some(Mesh {
            shape: String::new(),
            file: String::new(),
            color: [0; 4],
            metallic: None,
            roughness: None,
            lit: true,
        })
    }
}

impl SceneComponent for Mesh {
    fn schema() -> crate::fields::Schema {
        crate::fields::schema("shape=cube file= color=#ffffff metallic=-1 roughness=-1 lit=true")
    }
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Mesh {
            shape: f.text("shape", Some("cube"))?,
            file: f.text("file", Some(""))?,
            color: f.color("color", Some([255; 4]))?,
            metallic: f
                .has("metallic")
                .then(|| f.f32("metallic", None))
                .transpose()?,
            roughness: f
                .has("roughness")
                .then(|| f.f32("roughness", None))
                .transpose()?,
            lit: f.bool("lit", true)?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![
            ("shape", self.shape.clone()),
            ("file", self.file.clone()),
            ("color", color_text(self.color)),
        ];
        v.extend(self.metallic.map(|m| ("metallic", m.to_string())));
        v.extend(self.roughness.map(|r| ("roughness", r.to_string())));
        v.extend((!self.lit).then(|| ("lit", "false".into())));
        v
    }
}

/// What a 3D scene shows behind its meshes, and the ambient light it
/// gives them: a gradient from `ground` through `horizon` to `top`, or an
/// equirectangular PNG `file`.
#[derive(Debug, Clone, PartialEq)]
pub struct Sky {
    /// sRGB color straight up.
    pub top: [u8; 4],
    /// sRGB color at the horizon.
    pub horizon: [u8; 4],
    /// sRGB color straight down.
    pub ground: [u8; 4],
    /// An equirectangular PNG relative to the scene; empty for the gradient.
    pub file: String,
}

impl Component for Sky {
    const NAME: &'static str = "Sky";
}

impl SceneComponent for Sky {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Sky {
            top: f.color("top", Some([0x3a, 0x6f, 0xb0, 255]))?,
            horizon: f.color("horizon", Some([0xb8, 0xcc, 0xe0, 255]))?,
            ground: f.color("ground", Some([0x4a, 0x40, 0x38, 255]))?,
            file: f.text("file", Some(""))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("top", color_text(self.top)),
            ("horizon", color_text(self.horizon)),
            ("ground", color_text(self.ground)),
            ("file", self.file.clone()),
        ]
    }
}

crate::scene_component! {
    /// Turns on post effects for a 3D scene: it renders in HDR with 4x
    /// MSAA, pixels brighter than `threshold` bloom by `bloom`, and the
    /// image is scaled by `exposure` and tone mapped (ACES).
    pub struct Post { exposure: f32 = 1.0, bloom: f32 = 0.05, threshold: f32 = 1.0 }
}

crate::scene_component! {
    /// Plays an animation of the entity's skinned glTF [`Mesh`]: the clip
    /// named `clip` (empty plays the first), at `speed`, looped or held on
    /// its last frame. `time` is how far in it is, in seconds.
    pub struct Skeleton { clip: String = "", speed: f32 = 1.0, looping: bool = true, time: f32 = 0.0 }
}

/// Built-in system: advances every [`Skeleton`]'s clock.
pub fn skeletons(world: &mut crate::World) {
    for e in world.entities_with::<Skeleton>() {
        let dt = crate::time::pace_of(world, e).dt;
        let s = world.get_mut::<Skeleton>(e).unwrap();
        s.time += dt * s.speed;
    }
}

crate::scene_component! {
    /// Swaps the entity's [`Mesh`] for a cheaper one, a built-in `shape` or
    /// a model `file`, once the camera is farther than `distance` away.
    pub struct Lod { distance: f32 = 20.0, shape: String = "cube", file: String = "" }
}

/// A point or spot light at the entity's [`Transform`]. Light fades to
/// nothing at `range`. A spot shines along the transform's forward
/// direction (-Z turned by yaw and pitch), in a cone `angle` degrees
/// from its center.
#[derive(Clone, PartialEq)]
pub struct Light {
    /// True for a spot light, false for a point light.
    pub spot: bool,
    /// sRGB, alpha ignored.
    pub color: [u8; 4],
    /// Brightness; 1 adds the full color.
    pub intensity: f32,
    /// Distance at which a point or spot light fades to nothing.
    pub range: f32,
    /// A spot light's half-angle: degrees from the center of its cone to the edge.
    pub angle: f32,
    /// Whether meshes in its way cast shadows. The mesh of the same entity doesn't, so a lamp can
    /// have its light in the middle.
    pub shadows: bool,
}

// As it was before `shadows`, for lights without them, so that older recordings still fit.
impl std::fmt::Debug for Light {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut s = f.debug_struct("Light");
        s.field("spot", &self.spot)
            .field("color", &self.color)
            .field("intensity", &self.intensity)
            .field("range", &self.range)
            .field("angle", &self.angle);
        if self.shadows {
            s.field("shadows", &true);
        }
        s.finish()
    }
}

impl Component for Light {
    const NAME: &'static str = "Light";
}

impl SceneComponent for Light {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let spot = match f.text("kind", Some("point"))?.as_str() {
            "point" => false,
            "spot" => true,
            k => return Err(format!("`kind` must be point or spot, got `{k}`.")),
        };
        Ok(Light {
            spot,
            color: f.color("color", Some([255; 4]))?,
            intensity: f.f32("intensity", Some(1.0))?,
            range: f.f32("range", Some(10.0))?,
            angle: f.f32("angle", Some(30.0))?,
            shadows: f.bool("shadows", false)?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("kind", if self.spot { "spot" } else { "point" }.into()),
            ("color", color_text(self.color)),
            ("intensity", self.intensity.to_string()),
            ("range", self.range.to_string()),
            ("angle", self.angle.to_string()),
            ("shadows", self.shadows.to_string()),
        ]
    }
}

crate::scene_component! {
    /// Puts the entity's [`Camera3d`] on a sphere around a target: the
    /// entity named `follow` (its [`Transform`]), or the camera's own
    /// `tx`, `ty`, `tz`. `yaw` 0 sits on the +Z side; `pitch` is the angle
    /// above the target. The four actions turn it at `turn` degrees a second.
    pub struct Orbit { follow: String = "", distance: f32 = 10.0, yaw: f32 = 0.0, pitch: f32 = 25.0,
                       turn: f32 = 90.0, left: String = "left", right: String = "right",
                       up: String = "up", down: String = "down" }
}

crate::scene_component! {
    /// Drives the entity's [`Camera3d`] like a first-person view: `forward`,
    /// `back`, `left` and `right` walk at `speed` units a second on the
    /// ground plane, `turn_left` and `turn_right` turn at `turn` degrees a
    /// second. `yaw` 0 looks toward -Z; `pitch` looks up.
    pub struct FirstPerson { yaw: f32 = 0.0, pitch: f32 = 0.0, speed: f32 = 5.0, turn: f32 = 90.0,
                             forward: String = "up", back: String = "down", left: String = "left",
                             right: String = "right", turn_left: String = "turn_left",
                             turn_right: String = "turn_right" }
}

/// Built-in system: moves cameras that have an [`Orbit`] or [`FirstPerson`].
pub fn cameras(world: &mut crate::World) {
    let input = world
        .resource::<crate::input::Input>()
        .cloned()
        .unwrap_or_default();
    let axis = |neg: &str, pos: &str| {
        let on = |a: &str| !a.is_empty() && input.held(a);
        f32::from(on(pos)) - f32::from(on(neg))
    };
    let dt = crate::FIXED_DT;
    let [look_x, look_y] = crate::input::mouse_turn(world);
    for e in world.entities_with::<Orbit>() {
        let mut o = world.get::<Orbit>(e).cloned().unwrap();
        o.yaw += axis(&o.left, &o.right) * o.turn * dt - look_x;
        o.pitch = (o.pitch + axis(&o.down, &o.up) * o.turn * dt + look_y).clamp(-89.0, 89.0);
        let followed =
            crate::scene::find(world, &o.follow).and_then(|f| world.get::<Transform>(f).copied());
        let Some(cam) = world.get_mut::<Camera3d>(e) else {
            continue;
        };
        if let Some(t) = followed {
            (cam.tx, cam.ty, cam.tz) = (t.x, t.y, t.z);
        }
        let (yaw, pitch) = (o.yaw.to_radians(), o.pitch.to_radians());
        cam.x = cam.tx + o.distance * math::cos(pitch) * math::sin(yaw);
        cam.y = cam.ty + o.distance * math::sin(pitch);
        cam.z = cam.tz + o.distance * math::cos(pitch) * math::cos(yaw);
        world.insert(e, o);
    }
    for e in world.entities_with::<FirstPerson>() {
        let mut f = world.get::<FirstPerson>(e).cloned().unwrap();
        f.yaw += axis(&f.turn_right, &f.turn_left) * f.turn * dt - look_x;
        if look_y != 0.0 {
            f.pitch = (f.pitch - look_y).clamp(-89.0, 89.0);
        }
        let (yaw, pitch) = (f.yaw.to_radians(), f.pitch.to_radians());
        let (ahead, side) = (axis(&f.back, &f.forward), axis(&f.left, &f.right));
        let Some(cam) = world.get_mut::<Camera3d>(e) else {
            continue;
        };
        // Forward is (-sin yaw, 0, -cos yaw); right is (cos yaw, 0, -sin yaw).
        cam.x += (-math::sin(yaw) * ahead + math::cos(yaw) * side) * f.speed * dt;
        cam.z += (-math::cos(yaw) * ahead - math::sin(yaw) * side) * f.speed * dt;
        cam.tx = cam.x - math::sin(yaw) * math::cos(pitch);
        cam.ty = cam.y + math::sin(pitch);
        cam.tz = cam.z - math::cos(yaw) * math::cos(pitch);
        world.insert(e, f);
    }
}
