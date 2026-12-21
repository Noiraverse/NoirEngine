//! The built-in 5x7 pixel font. Each glyph draws as one sprite cut from a
//! font sheet that the renderer keeps in its atlas.
//!
//! Each glyph is 7 rows of 5 bits, the leftmost pixel in bit 4. Letters
//! are upper case only; lower case draws as upper case. A character the
//! font lacks draws as a hollow box. Glyphs advance 6 pixels.

use crate::{Sprite, TextureId};

/// The texture id of the font sheet. Text sprites use it; the renderer
/// draws it from the atlas.
pub const FONT_TEXTURE: TextureId = TextureId(crate::IMAGE_BASE - 1);

/// Sheet cells, one per character from ' ' to '~', then the hollow box
/// for any other character.
const CELLS: u32 = 96;
/// Cells sit 6 pixels apart with a clear column and a clear row around
/// each glyph, so sampling at a glyph's edge never reaches its neighbour.
const CELL_W: u32 = ADVANCE;
const SHEET_H: u32 = GLYPH_H + 2;

fn cell(c: char) -> u32 {
    match c {
        ' '..='~' => c as u32 - ' ' as u32,
        _ => CELLS - 1,
    }
}

/// The font sheet as (width, height, RGBA): white glyphs on clear pixels.
pub fn sheet() -> (u32, u32, Vec<u8>) {
    let w = CELLS * CELL_W + 1;
    let mut px = vec![0u8; (w * SHEET_H * 4) as usize];
    for k in 0..CELLS {
        let bits = if k == CELLS - 1 {
            UNKNOWN
        } else {
            glyph(char::from_u32(' ' as u32 + k).expect("ascii"))
        };
        for (row, b) in bits.iter().enumerate() {
            for col in 0..GLYPH_W {
                if b >> (GLYPH_W - 1 - col) & 1 == 1 {
                    let (x, y) = (k * CELL_W + 1 + col, row as u32 + 1);
                    let i = ((y * w + x) * 4) as usize;
                    px[i..i + 4].copy_from_slice(&[255; 4]);
                }
            }
        }
    }
    (w, SHEET_H, px)
}

/// Width of a pixel-font glyph, in font pixels.
pub const GLYPH_W: u32 = 5;
/// Height of a pixel-font glyph, in font pixels.
pub const GLYPH_H: u32 = 7;
/// Distance from one glyph to the next, gap included.
pub const ADVANCE: u32 = 6;

const UNKNOWN: [u8; 7] = [0x1F, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1F];

/// The glyph's rows, top first; bit 4 is the leftmost pixel. Unknown characters get a hollow box.
pub fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        ' ' => [0; 7],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x11, 0x0A, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '"' => [0x0A, 0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '*' => [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x0C, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        '/' => [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x00],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        ';' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x04, 0x08],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        _ => UNKNOWN,
    }
}

/// Width and height of `text` in font pixels.
pub fn measure(text: &str) -> (u32, u32) {
    let n = text.chars().count() as u32;
    (if n == 0 { 0 } else { n * ADVANCE - 1 }, GLYPH_H)
}

/// Sprites that draw `text` centered on `center`, one per visible glyph.
/// `size` is world units per font pixel.
pub fn text_sprites(text: &str, center: [f32; 2], size: f32, color: [f32; 4]) -> Vec<Sprite> {
    let (w, h) = measure(text);
    let left = center[0] - w as f32 * size / 2.0;
    let top = center[1] - h as f32 * size / 2.0;
    let sheet_w = (CELLS * CELL_W + 1) as f32;
    text.chars()
        .enumerate()
        .filter(|(_, c)| glyph(*c) != [0; 7])
        .map(|(i, c)| {
            let u = (cell(c) * CELL_W + 1) as f32;
            Sprite {
                texture: Some(FONT_TEXTURE),
                uv: [
                    u / sheet_w,
                    1.0 / SHEET_H as f32,
                    (u + GLYPH_W as f32) / sheet_w,
                    (1 + GLYPH_H) as f32 / SHEET_H as f32,
                ],
                ..Sprite::rect(
                    [left + (i as u32 * ADVANCE) as f32 * size, top],
                    [GLYPH_W as f32 * size, GLYPH_H as f32 * size],
                    color,
                )
            }
        })
        .collect()
}

/// Number of lit font pixels in `text`.
pub fn lit_pixels(text: &str) -> u32 {
    text.chars()
        .map(|c| glyph(c).iter().map(|b| b.count_ones()).sum::<u32>())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_sprite_per_glyph_and_the_sheet_holds_every_lit_pixel() {
        let text = "SCORE 0123456789 ABCDEFGHIJKLMNOPQRSTUVWXYZ !?:-+";
        let visible = text.chars().filter(|c| *c != ' ').count();
        assert_eq!(text_sprites(text, [0.0, 0.0], 1.0, [1.0; 4]).len(), visible);
        // The sheet holds exactly the font's lit pixels, and the box once more.
        let (_, _, px) = sheet();
        let lit = px.chunks(4).filter(|p| p[3] == 255).count() as u32;
        let all: String = (' '..='~').collect();
        assert_eq!(lit, lit_pixels(&all) + lit_pixels("\u{1}"));
        assert_eq!(measure("AB"), (11, 7));
        assert_eq!(glyph('a'), glyph('A'));
        assert_eq!(glyph('~'), UNKNOWN);
    }

    #[test]
    fn every_glyph_fits_five_columns() {
        for c in (' '..='~').map(glyph) {
            assert!(c.iter().all(|b| *b < 32));
        }
    }
}
