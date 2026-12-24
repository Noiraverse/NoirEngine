//! Morph targets: other shapes that a mesh blends into, such as a smile. The graphics card moves
//! the vertices. It reads how from a texture that lists, for each vertex, only the shapes that
//! move it.

use glam::{Mat3, Mat4, Vec3};

/// Texels in a row of the texture.
pub(crate) const ROW: u32 = 1024;
/// The most texels, 128 MB. Each move of a vertex takes two.
const MOST: usize = ROW as usize * 8192;
/// The most shapes of one mesh.
const MOST_SHAPES: usize = 1024;

/// How the shapes of one mesh move its vertices, and turn their normals.
pub(crate) struct Shapes {
    moves: Vec<[Vec<[f32; 3]>; 2]>,
    /// The first one's place in the model's weights.
    first: usize,
}

impl Shapes {
    pub(crate) fn new(
        moves: impl ExactSizeIterator<Item = [Vec<[f32; 3]>; 2]>,
        first: usize,
    ) -> Result<Shapes, String> {
        if moves.len() > MOST_SHAPES {
            return Err(format!(
                "a mesh has {} morph targets, and {MOST_SHAPES} are the most. Export it with fewer.",
                moves.len()
            ));
        }
        Ok(Shapes {
            moves: moves.collect(),
            first,
        })
    }

    /// Where vertex `k` of `base` is when the shape `i` is all there.
    fn moved(&self, i: usize, base: &[[f32; 3]], k: usize) -> Vec3 {
        let by = self.moves[i][0].get(k).copied().unwrap_or_default();
        Vec3::from(base[k]) + Vec3::from(by)
    }

    /// Adds the moves of vertex `k`, whose normal is `normal`. Without a normal in the file it is
    /// that of the triangle `flat`. Returns where they begin and how many there are.
    pub(crate) fn add(
        &self,
        k: usize,
        flat: Option<([u32; 3], &[[f32; 3]])>,
        (place, turn): (Mat4, Mat3),
        normal: Vec3,
        texels: &mut Vec<[f32; 4]>,
    ) -> Result<[u32; 2], String> {
        let first = texels.len();
        let long = (turn * normal).length();
        for (i, [moves, turns]) in self.moves.iter().enumerate() {
            let by = moves.get(k).copied().unwrap_or_default().into();
            let to = match flat {
                Some((corners, base)) => {
                    let [a, b, c] = corners.map(|c| self.moved(i, base, c as usize));
                    let (now, before) = ((b - a).cross(c - a), normal.normalize_or_zero());
                    // Keeps the side that `normal` has, which a mirrored mesh turns around.
                    let [a, b, c] = corners.map(|c| Vec3::from(base[c as usize]));
                    let side = (b - a).cross(c - a).dot(normal).signum();
                    now.normalize_or_zero() * side - before
                }
                None => turns.get(k).copied().unwrap_or_default().into(),
            };
            if by == Vec3::ZERO && to == Vec3::ZERO {
                continue;
            }
            if texels.len() + 2 > MOST {
                return Err(
                    "its morph targets are too large. Export it with fewer of them, or with fewer triangles."
                        .into(),
                );
            }
            // In the size that the vertex' own normal gets.
            let to = match flat {
                Some(_) => (turn * to).normalize_or_zero() * to.length(),
                None if long > 0.0 => turn * to / long,
                None => turn * to,
            };
            let by = place.transform_vector3(by);
            texels.push(by.extend((self.first + i) as f32).into());
            texels.push(to.extend(0.0).into());
        }
        Ok([first as u32, ((texels.len() - first) / 2) as u32])
    }
}
