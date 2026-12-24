//! Lines and rings, made of the same flat quads as sprites.

use std::f32::consts::{PI, TAU};

use noir_core::components::{Line, Ring};

use crate::quads::Quad;

/// The most quads for one ring, and for the inside of a disc.
const MOST: f32 = 512.0;

/// A rectangle around `at`, turned by `angle`.
fn block(at: [f32; 2], [w, h]: [f32; 2], angle: f32, color: [u8; 4]) -> Quad {
    Quad {
        pos: [at[0] - w / 2.0, at[1] - h / 2.0],
        size: [w, h],
        color,
        angle,
        look: 0,
    }
}

/// `l` of a thing at `at` that is turned by `angle`, `scale` times as large.
pub(crate) fn line(l: &Line, at: [f32; 2], angle: f32, scale: f32) -> Option<Quad> {
    let (sin, cos) = angle.sin_cos();
    let way = [l.x * cos - l.y * sin, l.x * sin + l.y * cos].map(|v| v * scale);
    let long = way[0].hypot(way[1]);
    let good = long.is_finite() && long > 0.0 && l.w > 0.0;
    good.then(|| {
        let middle = [at[0] + way[0] / 2.0, at[1] + way[1] / 2.0];
        let turn = way[1].atan2(way[0]);
        block(middle, [long, l.w * scale], turn, l.color)
    })
}

/// `r` of a thing at `at` that is turned by `angle`, `scale` times as large. `dot` is the size of
/// about one pixel, which says how round it has to be.
pub(crate) fn ring(r: &Ring, at: [f32; 2], angle: f32, scale: f32, dot: f32, out: &mut Vec<Quad>) {
    let outer = r.r * scale;
    let wide = (r.w * scale).min(outer);
    let part = r.part.clamp(0.0, 1.0);
    // Also false for what isn't a number.
    let good = outer > 0.0 && outer.is_finite() && wide > 0.0 && part > 0.0 && dot > 0.0;
    if !good {
        return;
    }
    if wide == outer && part == 1.0 || r.color[3] < 255 {
        // Rows on top of each other, so that nothing is drawn twice. That would show in a color
        // that lets others through.
        let rows = (2.0 * outer / dot).ceil().clamp(2.0, MOST);
        let high = 2.0 * outer / rows;
        for i in 0..rows as usize {
            let y = (i as f32 + 0.5) * high - outer;
            spans(outer, outer - wide, part, angle, y, |[from, to]| {
                let middle = at[0] + (from + to) / 2.0;
                out.push(block([middle, at[1] + y], [to - from, high], 0.0, r.color));
            });
        }
        return;
    }
    // So many straight pieces that none is further from the circle than half a pixel.
    let bend = (1.0 - (dot / 2.0 / outer).min(0.5)).acos();
    let pieces = (PI * part / bend).ceil().clamp(3.0, MOST);
    let step = TAU * part / pieces;
    let long = 2.0 * outer * (step / 2.0).min(1.0).tan();
    let middle = outer - wide / 2.0;
    out.extend((0..pieces as usize).map(|i| {
        // From the top, clockwise.
        let along = angle + (i as f32 + 0.5) * step;
        let (sin, cos) = along.sin_cos();
        let to = [at[0] + sin * middle, at[1] - cos * middle];
        block(to, [long, wide], along, r.color)
    }));
}

/// The pieces of the row at `y` that are in a ring from `inner` to `outer`, of which `part` is there
/// from `angle` on.
fn spans(outer: f32, inner: f32, part: f32, angle: f32, y: f32, mut out: impl FnMut([f32; 2])) {
    let half = |r: f32| (r * r - y * y).max(0.0).sqrt();
    let (far, near) = (half(outer), half(inner));
    let sides = match near > 0.0 {
        true => [[-far, -near], [near, far]],
        false => [[-far, far], [0.0, 0.0]],
    };
    // Up to half of the way around, it's what lies between two straight cuts through the middle.
    let turn = TAU * part / 2.0;
    let halves = match part < 1.0 {
        true => [Some(angle), Some(angle + turn)],
        false => [None, None],
    };
    for side in sides {
        for (i, half) in halves.iter().enumerate() {
            let [mut from, mut to] = side;
            if let Some(begin) = half {
                // Clockwise of the first cut, and not of the second.
                for (cut, sign) in [(*begin, 1.0), (begin + turn, -1.0)] {
                    let (sin, cos) = cut.sin_cos();
                    // The cut goes to (sin, -cos). A point is clockwise of it when
                    // x * cos + y * sin is above 0.
                    let (a, b) = (cos * sign, y * sin * sign);
                    if a > 1e-6 {
                        from = from.max(-b / a);
                    } else if a < -1e-6 {
                        to = to.min(-b / a);
                    } else if b < 0.0 {
                        to = from;
                    }
                }
            } else if i > 0 {
                continue;
            }
            if to > from {
                out([from, to]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(quads: &[Quad]) -> f32 {
        quads.iter().map(|q| q.size[0] * q.size[1]).sum()
    }

    #[test]
    fn a_line_goes_from_one_end_to_the_other() {
        let l = Line {
            x: 30.0,
            y: 40.0,
            w: 2.0,
            ..Line::default()
        };
        let q = line(&l, [10.0, 10.0], 0.0, 1.0).unwrap();
        assert_eq!((q.size, q.pos), ([50.0, 2.0], [0.0, 29.0]));
        assert!((q.angle - 40f32.atan2(30.0)).abs() < 1e-6);
        for bad in [0.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                line(
                    &Line {
                        x: bad,
                        y: 0.0,
                        ..l
                    },
                    [0.0; 2],
                    0.0,
                    1.0
                ),
                None
            );
        }
    }

    #[test]
    fn rings_and_discs_have_the_right_size() {
        let of = |r: f32, w: f32, part: f32| {
            let mut out = Vec::new();
            let ring_of = Ring {
                r,
                w,
                part,
                ..Ring::default()
            };
            ring(&ring_of, [50.0, 50.0], 0.0, 1.0, 0.25, &mut out);
            out
        };
        let near = |a: f32, b: f32| (a / b - 1.0).abs() < 0.03;
        assert!(near(area(&of(20.0, 20.0, 1.0)), PI * 400.0));
        // The pieces overlap a little at the inner side.
        assert!(near(area(&of(20.0, 1.0, 1.0)), TAU * 20.0));
        assert!(near(area(&of(20.0, 1.0, 0.25)), TAU * 5.0));
        // In a color that lets others through, nothing is there twice.
        let clear = |r: f32, w: f32, part: f32, angle: f32| {
            let mut out = Vec::new();
            let color = [255, 255, 255, 128];
            let ring_of = Ring { r, w, part, color };
            ring(&ring_of, [50.0, 50.0], angle, 1.0, 0.25, &mut out);
            area(&out)
        };
        for angle in [0.0, 1.0, PI, -2.5] {
            for part in [0.1, 0.25, 0.5, 0.75, 0.9, 1.0] {
                let (disc, thin) = (
                    clear(20.0, 20.0, part, angle),
                    clear(20.0, 5.0, part, angle),
                );
                assert!(near(disc, PI * 400.0 * part), "{part} from {angle}: {disc}");
                assert!(near(thin, PI * 175.0 * part), "{part} from {angle}: {thin}");
            }
        }
        // A quarter begins at the top and goes to the right.
        for q in of(20.0, 1.0, 0.25) {
            let middle = [q.pos[0] + q.size[0] / 2.0, q.pos[1] + q.size[1] / 2.0];
            assert!(middle[0] > 50.0 && middle[1] < 50.0, "{middle:?}");
        }
        for (r, w, part) in [
            (0.0, 1.0, 1.0),
            (f32::NAN, 1.0, 1.0),
            (9.0, 0.0, 1.0),
            (9.0, 1.0, 0.0),
            (f32::INFINITY, 1.0, 1.0),
            (9.0, f32::NAN, 1.0),
            (9.0, 1.0, f32::NAN),
        ] {
            assert!(
                of(r, w, part)
                    .iter()
                    .all(|q| q.size.iter().all(|s| s.is_finite()))
            );
        }
        assert!(of(1e9, 1.0, 1.0).len() <= MOST as usize);
    }
}
