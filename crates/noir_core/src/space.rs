//! Components for 3D scenes. A scene with a `Camera3d` draws its `Mesh`
//! entities in 3D, under any sprites and text (which become a HUD). Y is up;
//! the camera looks from its position toward its target.

use crate::Component;
use crate::scene::{Fields, SceneComponent, color_text};

crate::scene_component! {
    /// Where a 3D entity is: position, rotation in degrees (yaw turns about
    /// Y, then pitch about X, then roll about Z) and a uniform scale.
    #[derive(Copy)]
    pub struct Transform { x: f32 = 0.0, y: f32 = 0.0, z: f32 = 0.0,
                           yaw: f32 = 0.0, pitch: f32 = 0.0, roll: f32 = 0.0, scale: f32 = 1.0 }
}

crate::scene_component! {
    /// The scene's camera: it sits at (`x`, `y`, `z`) and looks at
    /// (`tx`, `ty`, `tz`). `fov` is the vertical field of view in degrees.
    #[derive(Copy)]
    pub struct Camera3d { x: f32 = 0.0, y: f32 = 5.0, z: f32 = 10.0,
                          tx: f32 = 0.0, ty: f32 = 0.0, tz: f32 = 0.0,
                          fov: f32 = 60.0, near: f32 = 0.1, far: f32 = 1000.0 }
}

crate::scene_component! {
    /// The directional light: the direction it shines in, and how much light
    /// the shaded side still gets (0 is black, 1 is no shading).
    #[derive(Copy)]
    pub struct Sun { x: f32 = -0.4, y: f32 = -1.0, z: f32 = -0.6, ambient: f32 = 0.3 }
}

/// What a 3D entity looks like: a built-in `shape` (cube, sphere or plane,
/// each 1 unit across) or a mesh `file`, in a color.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub shape: String,
    pub file: String,
    /// sRGB, 0..255 per channel, alpha last.
    pub color: [u8; 4],
}

impl Component for Mesh {
    const NAME: &'static str = "Mesh";
}

impl SceneComponent for Mesh {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        Ok(Mesh {
            shape: f.text("shape", Some("cube"))?,
            file: f.text("file", Some(""))?,
            color: f.color("color", Some([255; 4]))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("shape", self.shape.clone()),
            ("file", self.file.clone()),
            ("color", color_text(self.color)),
        ]
    }
}
