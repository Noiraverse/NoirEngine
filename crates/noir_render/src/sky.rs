//! The sky behind 3D scenes, and the ambient light it gives: a gradient or
//! an equirectangular image, turned into 9 spherical-harmonic coefficients
//! of diffuse irradiance (Ramamoorthi and Hanrahan, 2001).

use std::f32::consts::PI;
use std::path::PathBuf;

/// What a 3D frame shows behind its meshes and lights them with.
#[derive(Debug, Clone, PartialEq)]
pub struct Sky {
    /// Linear RGB straight up, at the horizon, and straight down.
    pub top: [f32; 3],
    /// See `top`.
    pub horizon: [f32; 3],
    /// See `top`.
    pub ground: [f32; 3],
    /// An equirectangular PNG to use instead of the gradient.
    pub image: Option<PathBuf>,
}

/// A decoded sky image: linear RGB, row by row from straight up.
pub(crate) struct SkyImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[f32; 3]>,
}

/// The gradient, as the shader draws it.
pub(crate) fn gradient(sky: &Sky, d: [f32; 3]) -> [f32; 3] {
    let (to, t) = if d[1] >= 0.0 {
        (sky.top, d[1])
    } else {
        (sky.ground, -d[1])
    };
    let t = t.sqrt();
    std::array::from_fn(|i| sky.horizon[i] + (to[i] - sky.horizon[i]) * t)
}

/// Where direction `d` lands in an equirectangular image, both 0..1.
pub(crate) fn equirect_uv(d: [f32; 3]) -> (f32, f32) {
    let u = (d[0].atan2(-d[2]) / (2.0 * PI)).rem_euclid(1.0);
    (u, d[1].clamp(-1.0, 1.0).acos() / PI)
}

pub(crate) fn sample(img: &SkyImage, d: [f32; 3]) -> [f32; 3] {
    let (u, v) = equirect_uv(d);
    let x = ((u * img.width as f32) as usize).min(img.width - 1);
    let y = ((v * img.height as f32) as usize).min(img.height - 1);
    img.pixels[y * img.width + x]
}

fn basis([x, y, z]: [f32; 3]) -> [f32; 9] {
    [
        0.282_095,
        0.488_603 * y,
        0.488_603 * z,
        0.488_603 * x,
        1.092_548 * x * y,
        1.092_548 * y * z,
        0.315_392 * (3.0 * z * z - 1.0),
        1.092_548 * x * z,
        0.546_274 * (x * x - y * y),
    ]
}

/// Coefficients that give a white surface's color for normal `n` as
/// `sum(c[i] * basis(n)[i])`; the shader evaluates the same basis.
pub(crate) fn irradiance(radiance: impl Fn([f32; 3]) -> [f32; 3]) -> [[f32; 4]; 9] {
    // Convolution with the cosine lobe, over pi for a white surface.
    const BAND: [f32; 9] = [
        1.0,
        2.0 / 3.0,
        2.0 / 3.0,
        2.0 / 3.0,
        0.25,
        0.25,
        0.25,
        0.25,
        0.25,
    ];
    let (rows, cols) = (32, 64);
    let mut c = [[0.0f32; 4]; 9];
    for r in 0..rows {
        let theta = (r as f32 + 0.5) / rows as f32 * PI;
        let weight = theta.sin() * (PI / rows as f32) * (2.0 * PI / cols as f32);
        for k in 0..cols {
            let phi = (k as f32 + 0.5) / cols as f32 * 2.0 * PI;
            let d = [
                theta.sin() * phi.sin(),
                theta.cos(),
                -theta.sin() * phi.cos(),
            ];
            let l = radiance(d);
            for (ci, y) in c.iter_mut().zip(basis(d)) {
                for ch in 0..3 {
                    ci[ch] += l[ch] * y * weight;
                }
            }
        }
    }
    for (ci, band) in c.iter_mut().zip(BAND) {
        for v in ci.iter_mut() {
            *v *= band;
        }
    }
    c
}

/// Evaluates [`irradiance`] coefficients for normal `n`.
#[cfg(test)]
fn eval(c: &[[f32; 4]; 9], n: [f32; 3]) -> [f32; 3] {
    let b = basis(n);
    std::array::from_fn(|ch| c.iter().zip(b).map(|(ci, y)| ci[ch] * y).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uniform_sky_lights_every_side_the_same() {
        let c = irradiance(|_| [0.5, 0.25, 1.0]);
        for n in [
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, -1.0],
            [0.0, -1.0, 0.0],
        ] {
            let e = eval(&c, n);
            for (got, want) in e.iter().zip([0.5, 0.25, 1.0]) {
                assert!((got - want).abs() < 0.01, "{n:?}: {e:?}");
            }
        }
    }

    #[test]
    fn a_sky_above_lights_tops_more_than_sides_and_bottoms_least() {
        let c = irradiance(|d| if d[1] > 0.0 { [1.0; 3] } else { [0.0; 3] });
        let (top, side, bottom) = (
            eval(&c, [0.0, 1.0, 0.0])[0],
            eval(&c, [1.0, 0.0, 0.0])[0],
            eval(&c, [0.0, -1.0, 0.0])[0],
        );
        // Exact: 1, 0.5 and 0; nine coefficients ring a little.
        assert!(
            (top - 1.0).abs() < 0.1 && (side - 0.5).abs() < 0.05 && bottom.abs() < 0.1,
            "{top} {side} {bottom}"
        );
    }

    #[test]
    fn equirect_uv_matches_the_sampling_grid() {
        assert_eq!(equirect_uv([0.0, 1.0, 0.0]).1, 0.0);
        let (u, v) = equirect_uv([1.0, 0.0, 0.0]);
        assert!((u - 0.25).abs() < 1e-6 && (v - 0.5).abs() < 1e-6);
    }
}
