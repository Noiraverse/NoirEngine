//! The built-in 5x7 pixel font. Each glyph draws as one sprite cut from a
//! font sheet that the renderer keeps in its atlas.
//!
//! Each glyph is 7 rows of 5 bits, the leftmost pixel in bit 4. Letters
//! are upper case only; lower case draws as upper case. Accents stand in the
//! rows above and below, so a text is as wide and as high with them as
//! without. A character the font lacks draws as a hollow box. Glyphs advance
//! 6 pixels.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use noir_core::components::Align;

use crate::{Sprite, TextureId};

/// The texture id of the font sheet. Text sprites use it; the renderer
/// draws it from the atlas.
pub const FONT_TEXTURE: TextureId = TextureId(crate::IMAGE_BASE - 1);

/// Rows for accents above a letter and below it.
const ABOVE: u32 = 5;
const BELOW: u32 = 2;
/// A letter with its accents. The sixth column is the gap to the next letter, where the horn of
/// `Ơ` and `Ư` reaches into.
const WIDE: u32 = GLYPH_W + 1;
const HIGH: u32 = ABOVE + GLYPH_H + BELOW;

/// Sheet cells side by side: in the first line one per character from ' ' to '~', then the hollow
/// box for any other character. The characters past ASCII are in the lines below.
const CELLS: u32 = 96;
/// Cells have a clear column and a clear row around each glyph, so sampling at a glyph's edge never
/// reaches its neighbour.
const CELL_W: u32 = WIDE + 2;
const CELL_H: u32 = HIGH + 2;

/// `HIGH` rows of `WIDE` bits, the leftmost pixel in bit 5.
type Rows = [u8; HIGH as usize];

/// Every character past ASCII that the font has, in upper case.
static MORE: LazyLock<BTreeMap<char, Rows>> = LazyLock::new(|| {
    let mut all = BTreeMap::new();
    for (base, marks, letters) in ACCENTS {
        let mut rows = [0; HIGH as usize];
        place(&mut rows, 0, &glyph(*base), 0);
        for mark in marks.chars() {
            let (row, col, pixels) = accent(mark, *base);
            place(&mut rows, row, pixels, col);
        }
        for c in letters.chars() {
            all.insert(c, rows);
        }
    }
    for (c, bits) in SIGNS {
        let mut rows = [0; HIGH as usize];
        place(&mut rows, 0, bits, 0);
        all.insert(*c, rows);
    }
    all
});

/// Adds 5-bit `pixels` from `row` on, counted from the top of the letter, moved right by `col`.
fn place(rows: &mut Rows, row: i32, pixels: &[u8], col: i32) {
    for (i, b) in pixels.iter().enumerate() {
        let wide = b << 1;
        let at = (row + ABOVE as i32) as usize + i;
        rows[at] |= if col < 0 { wide << -col } else { wide >> col };
    }
}

/// Where an accent goes and what it looks like: the first row, how far to the right, and its rows.
/// A second one above goes beside the first, and a tilde goes over it.
fn accent(mark: char, base: char) -> (i32, i32, &'static [u8]) {
    match mark {
        '`' => (-3, 0, &[0x08, 0x04]),
        '\'' => (-3, 0, &[0x02, 0x04]),
        '^' => (-3, 0, &[0x04, 0x0A]),
        '~' => (-3, 0, &[0x0D, 0x16]),
        ':' => (-2, 0, &[0x0A]),
        'o' => (-4, 0, &[0x04, 0x0A, 0x04]),
        'v' => (-3, 0, &[0x0A, 0x04]),
        'u' => (-3, 0, &[0x11, 0x0E]),
        '?' => (-4, 0, &[0x0C, 0x02, 0x04]),
        '.' => (-2, 0, &[0x04]),
        '"' => (-3, 0, &[0x09, 0x12]),
        '-' => (-2, 0, &[0x0E]),
        // To the right of a small `^` or `u`.
        '1' => (-4, 0, &[0x00, 0x08, 0x14]),
        '2' => (-4, 0, &[0x00, 0x14, 0x08]),
        '3' => (-4, 1, &[0x02, 0x01]),
        '4' => (-4, 1, &[0x01, 0x02]),
        '5' => (-4, 1, &[0x03, 0x01, 0x02]),
        '6' => (-5, 0, &[0x0D, 0x16]),
        // Below, and at the side.
        '_' => (8, 0, &[0x04]),
        ',' => (7, 0, &[0x04, 0x08]),
        ';' => (7, 0, &[0x02, 0x03]),
        'h' => (-1, 1, &[0x01, 0x01]),
        '/' if base == 'D' => (3, 0, &[0x1C]),
        _ => (0, 0, &[]),
    }
}

/// Letters with accents: the letter without, its accents for [`accent`], and what that makes.
const ACCENTS: &[(char, &str, &str)] = &[
    ('A', "`", "À"),
    ('A', "'", "Á"),
    ('A', "?", "Ả"),
    ('A', "~", "Ã"),
    ('A', "_", "Ạ"),
    ('A', "^", "Â"),
    ('A', "13", "Ầ"),
    ('A', "14", "Ấ"),
    ('A', "15", "Ẩ"),
    ('A', "^6", "Ẫ"),
    ('A', "^_", "Ậ"),
    ('A', "u", "Ă"),
    ('A', "23", "Ằ"),
    ('A', "24", "Ắ"),
    ('A', "25", "Ẳ"),
    ('A', "u6", "Ẵ"),
    ('A', "u_", "Ặ"),
    ('A', ":", "Ä"),
    ('A', "o", "Å"),
    ('A', "-", "Ā"),
    ('A', ";", "Ą"),
    ('C', ",", "Ç"),
    ('C', "'", "Ć"),
    ('C', "v", "Č"),
    ('C', "^", "Ĉ"),
    ('C', ".", "Ċ"),
    ('D', "/", "ĐÐ"),
    ('D', "v", "Ď"),
    ('E', "`", "È"),
    ('E', "'", "É"),
    ('E', "?", "Ẻ"),
    ('E', "~", "Ẽ"),
    ('E', "_", "Ẹ"),
    ('E', "^", "Ê"),
    ('E', "13", "Ề"),
    ('E', "14", "Ế"),
    ('E', "15", "Ể"),
    ('E', "^6", "Ễ"),
    ('E', "^_", "Ệ"),
    ('E', ":", "Ë"),
    ('E', "v", "Ě"),
    ('E', "-", "Ē"),
    ('E', ".", "Ė"),
    ('E', ";", "Ę"),
    ('G', "u", "Ğ"),
    ('G', "^", "Ĝ"),
    ('G', ".", "Ġ"),
    ('G', ",", "Ģ"),
    ('H', "^", "Ĥ"),
    ('I', "`", "Ì"),
    ('I', "'", "Í"),
    ('I', "?", "Ỉ"),
    ('I', "~", "Ĩ"),
    ('I', "_", "Ị"),
    ('I', "^", "Î"),
    ('I', ":", "Ï"),
    ('I', "-", "Ī"),
    ('I', ".", "İ"),
    ('I', ";", "Į"),
    ('J', "^", "Ĵ"),
    ('K', ",", "Ķ"),
    ('L', "'", "Ĺ"),
    ('L', "v", "Ľ"),
    ('L', ",", "Ļ"),
    ('N', "~", "Ñ"),
    ('N', "'", "Ń"),
    ('N', "v", "Ň"),
    ('N', ",", "Ņ"),
    ('O', "`", "Ò"),
    ('O', "'", "Ó"),
    ('O', "?", "Ỏ"),
    ('O', "~", "Õ"),
    ('O', "_", "Ọ"),
    ('O', "^", "Ô"),
    ('O', "13", "Ồ"),
    ('O', "14", "Ố"),
    ('O', "15", "Ổ"),
    ('O', "^6", "Ỗ"),
    ('O', "^_", "Ộ"),
    ('O', "h", "Ơ"),
    ('O', "h`", "Ờ"),
    ('O', "h'", "Ớ"),
    ('O', "h?", "Ở"),
    ('O', "h~", "Ỡ"),
    ('O', "h_", "Ợ"),
    ('O', ":", "Ö"),
    ('O', "\"", "Ő"),
    ('O', "-", "Ō"),
    ('R', "'", "Ŕ"),
    ('R', "v", "Ř"),
    ('S', "'", "Ś"),
    ('S', "v", "Š"),
    ('S', ",", "ŞȘ"),
    ('S', "^", "Ŝ"),
    ('T', "v", "Ť"),
    ('T', ",", "ŢȚ"),
    ('U', "`", "Ù"),
    ('U', "'", "Ú"),
    ('U', "?", "Ủ"),
    ('U', "~", "Ũ"),
    ('U', "_", "Ụ"),
    ('U', "^", "Û"),
    ('U', "h", "Ư"),
    ('U', "h`", "Ừ"),
    ('U', "h'", "Ứ"),
    ('U', "h?", "Ử"),
    ('U', "h~", "Ữ"),
    ('U', "h_", "Ự"),
    ('U', ":", "Ü"),
    ('U', "o", "Ů"),
    ('U', "\"", "Ű"),
    ('U', "-", "Ū"),
    ('U', "u", "Ŭ"),
    ('U', ";", "Ų"),
    ('W', "^", "Ŵ"),
    ('Y', "`", "Ỳ"),
    ('Y', "'", "Ý"),
    ('Y', "?", "Ỷ"),
    ('Y', "~", "Ỹ"),
    ('Y', "_", "Ỵ"),
    ('Y', "^", "Ŷ"),
    ('Y', ":", "Ÿ"),
    ('Z', "'", "Ź"),
    ('Z', "v", "Ž"),
    ('Z', ".", "Ż"),
];

/// Letters and signs of their own.
const SIGNS: &[(char, [u8; 7])] = &[
    ('Æ', [0x0F, 0x14, 0x14, 0x1F, 0x14, 0x14, 0x17]),
    ('Œ', [0x0F, 0x14, 0x14, 0x17, 0x14, 0x14, 0x0F]),
    ('Ø', [0x0D, 0x12, 0x15, 0x15, 0x15, 0x09, 0x16]),
    ('Ł', [0x08, 0x08, 0x0A, 0x0C, 0x18, 0x08, 0x0F]),
    ('Þ', [0x10, 0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10]),
    ('ß', [0x0C, 0x12, 0x12, 0x14, 0x12, 0x11, 0x16]),
    ('ẞ', [0x0C, 0x12, 0x12, 0x14, 0x12, 0x11, 0x16]),
    ('–', [0x00, 0x00, 0x00, 0x0E, 0x00, 0x00, 0x00]),
    ('—', [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00]),
    ('…', [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x15]),
    ('‘', [0x04, 0x08, 0x08, 0x00, 0x00, 0x00, 0x00]),
    ('’', [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00]),
    ('“', [0x0A, 0x14, 0x14, 0x00, 0x00, 0x00, 0x00]),
    ('”', [0x05, 0x05, 0x0A, 0x00, 0x00, 0x00, 0x00]),
    ('•', [0x00, 0x00, 0x0E, 0x0E, 0x0E, 0x00, 0x00]),
    ('·', [0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00]),
    ('°', [0x04, 0x0A, 0x04, 0x00, 0x00, 0x00, 0x00]),
    ('×', [0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x00]),
    ('÷', [0x00, 0x04, 0x00, 0x1F, 0x00, 0x04, 0x00]),
    ('¡', [0x04, 0x00, 0x04, 0x04, 0x04, 0x04, 0x04]),
    ('¿', [0x04, 0x00, 0x04, 0x08, 0x10, 0x11, 0x0E]),
    ('«', [0x00, 0x05, 0x0A, 0x14, 0x0A, 0x05, 0x00]),
    ('»', [0x00, 0x14, 0x0A, 0x05, 0x0A, 0x14, 0x00]),
    ('€', [0x07, 0x08, 0x1E, 0x08, 0x1E, 0x08, 0x07]),
    ('£', [0x06, 0x09, 0x08, 0x1C, 0x08, 0x08, 0x1F]),
    ('¥', [0x11, 0x0A, 0x1F, 0x04, 0x1F, 0x04, 0x04]),
    ('₫', [0x02, 0x07, 0x02, 0x0E, 0x12, 0x0E, 0x1F]),
    ('←', [0x00, 0x04, 0x08, 0x1F, 0x08, 0x04, 0x00]),
    ('→', [0x00, 0x04, 0x02, 0x1F, 0x02, 0x04, 0x00]),
    ('↑', [0x04, 0x0E, 0x15, 0x04, 0x04, 0x04, 0x04]),
    ('↓', [0x04, 0x04, 0x04, 0x04, 0x15, 0x0E, 0x04]),
    ('♥', [0x00, 0x0A, 0x1F, 0x1F, 0x0E, 0x04, 0x00]),
];

/// The upper case letter that a character draws as.
fn upper(c: char) -> char {
    let mut all = c.to_uppercase();
    match (all.next(), all.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// Where a character is in the sheet, and its rows if it's one past ASCII.
fn cell(c: char) -> (u32, Option<&'static Rows>) {
    if let ' '..='~' = c {
        return (c as u32 - ' ' as u32, None);
    }
    let c = upper(c);
    match MORE.keys().position(|k| *k == c) {
        Some(at) => (CELLS + at as u32, MORE.get(&c)),
        // `ı` is an `I` in upper case.
        None if c.is_ascii_graphic() => (c as u32 - ' ' as u32, None),
        None => (CELLS - 1, None),
    }
}

/// The font sheet's size in pixels.
fn sheet_size() -> (u32, u32) {
    let lines = 1 + (MORE.len() as u32).div_ceil(CELLS);
    (CELLS * CELL_W, lines * CELL_H)
}

/// The font sheet as (width, height, RGBA): white glyphs on clear pixels.
pub fn sheet() -> (u32, u32, Vec<u8>) {
    let (w, h) = sheet_size();
    let mut px = vec![0u8; (w * h * 4) as usize];
    let ascii = (0..CELLS).map(|k| {
        let mut rows = [0; HIGH as usize];
        let bits = match k == CELLS - 1 {
            true => UNKNOWN,
            false => glyph(char::from_u32(' ' as u32 + k).expect("ascii")),
        };
        place(&mut rows, 0, &bits, 0);
        rows
    });
    for (k, rows) in ascii.chain(MORE.values().copied()).enumerate() {
        let (left, top) = (k as u32 % CELLS * CELL_W + 1, k as u32 / CELLS * CELL_H + 1);
        for (row, b) in rows.iter().enumerate() {
            for col in 0..WIDE {
                if b >> (WIDE - 1 - col) & 1 == 1 {
                    let i = (((top + row as u32) * w + left + col) * 4) as usize;
                    px[i..i + 4].copy_from_slice(&[255; 4]);
                }
            }
        }
    }
    (w, h, px)
}

/// Width of a pixel-font glyph, in font pixels.
pub const GLYPH_W: u32 = 5;
/// Height of a pixel-font glyph, in font pixels.
pub const GLYPH_H: u32 = 7;
/// Distance from one glyph to the next, gap included.
pub const ADVANCE: u32 = 6;
/// Distance from one line to the next. Accents fit in between.
pub const LINE: u32 = 12;

const UNKNOWN: [u8; 7] = [0x1F, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1F];

/// The rows of an ASCII character, top first; bit 4 is the leftmost pixel. Others get a hollow box.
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
        '$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0F],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        '\\' => [0x00, 0x10, 0x08, 0x04, 0x02, 0x01, 0x00],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '^' => [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00],
        '`' => [0x08, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00],
        '{' => [0x06, 0x08, 0x08, 0x10, 0x08, 0x08, 0x06],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '}' => [0x0C, 0x02, 0x02, 0x01, 0x02, 0x02, 0x0C],
        '~' => [0x00, 0x00, 0x08, 0x15, 0x02, 0x00, 0x00],
        _ => UNKNOWN,
    }
}

/// How the lines of a text lie, as a [`Paragraph`](noir_core::components::Paragraph) says it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    /// Lines break before they get wider than this. 0 leaves them as they are.
    pub width: f32,
    /// Where each line begins or ends.
    pub align: Align,
    /// Only this many characters are drawn, each where it is in the whole text.
    pub letters: usize,
}
impl Default for Block {
    fn default() -> Block {
        Block {
            width: 0.0,
            align: Align::Center,
            letters: usize::MAX,
        }
    }
}

/// One line of a text.
pub(crate) struct Row<'a> {
    pub(crate) text: &'a str,
    /// The start of the line, which draws this many of its characters.
    pub(crate) letters: usize,
    pub(crate) wide: f32,
}

impl Block {
    /// The lines of `text`, when each character takes `advance`.
    pub(crate) fn rows<'a>(&self, text: &'a str, advance: impl Fn(char) -> f32) -> Vec<Row<'a>> {
        let mut out: Vec<Row> = Vec::new();
        let mut before = 0;
        let mut add = |text: &'a str, after: usize| {
            let letters = self.letters.saturating_sub(before);
            before += text.chars().count() + after;
            let wide = text.chars().map(&advance).sum();
            out.push(Row {
                text,
                letters,
                wide,
            });
        };
        for line in text.split('\n') {
            let mut left = line;
            // Each part before the last ends at a space, or in a word that is too long.
            loop {
                let mut wide = 0.0;
                let mut space = None;
                let too_far = left.char_indices().position(|(i, c)| {
                    wide += advance(c);
                    if c == ' ' {
                        space = Some(i);
                    }
                    c != ' ' && i > 0 && self.width > 0.0 && wide > self.width
                });
                let Some(count) = too_far else { break };
                if let Some(at) = space {
                    add(&left[..at], 1);
                    left = &left[at + 1..];
                } else {
                    let at = left.char_indices().nth(count).map_or(left.len(), |c| c.0);
                    add(&left[..at], 0);
                    left = &left[at..];
                }
            }
            add(left, 1);
        }
        out
    }

    /// How wide all rows are together.
    pub(crate) fn wide(&self, rows: &[Row]) -> f32 {
        if self.width > 0.0 {
            return self.width;
        }
        rows.iter().map(|r| r.wide).fold(0.0, f32::max)
    }

    /// The left end of a line that is `wide`, in a block of `most` around `center`.
    pub(crate) fn left(&self, center: f32, most: f32, wide: f32) -> f32 {
        match self.align {
            Align::Left => center - most / 2.0,
            Align::Center => center - wide / 2.0,
            Align::Right => center + most / 2.0 - wide,
        }
    }
}

/// Width and height of `text` in font pixels.
pub fn measure(text: &str) -> (u32, u32) {
    let (mut most, mut lines) = (0, 0);
    for line in text.split('\n') {
        most = most.max(line.chars().count() as u32);
        lines += 1;
    }
    let wide = (most * ADVANCE).saturating_sub(1);
    (wide, GLYPH_H + (lines - 1) * LINE)
}

/// The middle of each of `count` lines around `center`, when they are `step` apart.
pub(crate) fn middles(count: usize, center: f32, step: f32) -> impl Iterator<Item = f32> {
    let first = center - count.saturating_sub(1) as f32 * step / 2.0;
    (0..count).map(move |i| first + i as f32 * step)
}

/// How wide and high [`block_sprites`] draws a text, in font pixels of `size` units.
pub fn measure_block(text: &str, block: &Block, size: f32) -> [f32; 2] {
    let rows = block.rows_of(text, size);
    let high = (GLYPH_H as usize + (rows.len() - 1) * LINE as usize) as f32;
    [block.wide(&rows), high * size]
}

impl Block {
    fn rows_of<'a>(&self, text: &'a str, size: f32) -> Vec<Row<'a>> {
        // The last character of a line has no gap after it.
        let gap = size;
        let block = Block {
            width: if self.width > 0.0 {
                self.width + gap
            } else {
                0.0
            },
            ..*self
        };
        let mut rows = block.rows(text, |_| ADVANCE as f32 * size);
        for r in &mut rows {
            let count = r.text.chars().count() as u32;
            r.wide = (count * ADVANCE).saturating_sub(1) as f32 * size;
        }
        rows
    }
}

/// Sprites that draw `text` centered on `center`, one per visible glyph.
/// `size` is world units per font pixel. Each line is centered.
pub fn text_sprites(text: &str, center: [f32; 2], size: f32, color: [f32; 4]) -> Vec<Sprite> {
    block_sprites(text, &Block::default(), center, size, color)
}

/// [`text_sprites`] for a text with lines that wrap or don't show all of their letters yet.
pub fn block_sprites(
    text: &str,
    block: &Block,
    center: [f32; 2],
    size: f32,
    color: [f32; 4],
) -> Vec<Sprite> {
    let rows = block.rows_of(text, size);
    let most = block.wide(&rows);
    let middles = middles(rows.len(), center[1], LINE as f32 * size);
    let mut out = Vec::new();
    for (row, y) in rows.iter().zip(middles) {
        let left = block.left(center[0], most, row.wide);
        let top = y - GLYPH_H as f32 * size / 2.0;
        out.extend(line_sprites(row, [left, top], size, color));
    }
    out
}

fn line_sprites(
    row: &Row,
    [left, top]: [f32; 2],
    size: f32,
    color: [f32; 4],
) -> impl Iterator<Item = Sprite> {
    let (sheet_w, sheet_h) = sheet_size();
    row.text
        .chars()
        .take(row.letters)
        .enumerate()
        .filter(|(_, c)| !matches!(c, ' ' | '\u{a0}'))
        .map(move |(i, c)| {
            let (k, accents) = cell(c);
            // Most letters have no accents, and draw only what they need.
            let (above, w, h) = match accents {
                Some(_) => (ABOVE, WIDE, HIGH),
                None => (0, GLYPH_W, GLYPH_H),
            };
            let u = k % CELLS * CELL_W + 1;
            let v = k / CELLS * CELL_H + 1 + ABOVE - above;
            Sprite {
                texture: Some(FONT_TEXTURE),
                uv: [
                    u as f32 / sheet_w as f32,
                    v as f32 / sheet_h as f32,
                    (u + w) as f32 / sheet_w as f32,
                    (v + h) as f32 / sheet_h as f32,
                ],
                ..Sprite::rect(
                    [
                        left + (i as u32 * ADVANCE) as f32 * size,
                        top - above as f32 * size,
                    ],
                    [w as f32 * size, h as f32 * size],
                    color,
                )
            }
        })
}

/// Number of lit font pixels in `text`.
pub fn lit_pixels(text: &str) -> u32 {
    text.chars()
        .map(|c| match cell(c) {
            (_, Some(rows)) => rows.iter().map(|b| b.count_ones()).sum::<u32>(),
            // The last cell is for what the font lacks.
            (k, None) if k == CELLS - 1 => UNKNOWN.iter().map(|b| b.count_ones()).sum(),
            (k, None) => {
                let c = char::from_u32(' ' as u32 + k).expect("ascii");
                glyph(c).iter().map(|b| b.count_ones()).sum()
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_wrap() {
        let block = |width, letters| Block {
            width,
            align: Align::Left,
            letters,
        };
        let rows = |text, width| -> Vec<&str> {
            let rows = block(width, usize::MAX).rows_of(text, 1.0);
            rows.iter().map(|r| r.text).collect()
        };
        // Seven letters are 41 pixels wide.
        assert_eq!(rows("ONE TWO THREE", 41.0), ["ONE TWO", "THREE"]);
        assert_eq!(rows("ONE TWO THREE", 40.0), ["ONE", "TWO", "THREE"]);
        assert_eq!(rows("A\n\nB  C", 11.0), ["A", "", "B ", "C"]);
        assert_eq!(rows("ABCDE F", 11.0), ["AB", "CD", "E", "F"]);
        assert_eq!(rows("ÄÖÜ", 1.0), ["Ä", "Ö", "Ü"]);
        assert_eq!(rows("ONE TWO", 0.0), ["ONE TWO"]);
        assert_eq!(rows("", 10.0), [""]);
        // Letters come one by one, and each is where it stays.
        let draw = |letters| {
            block_sprites(
                "ONE TWO",
                &block(20.0, letters),
                [50.0, 50.0],
                1.0,
                [1.0; 4],
            )
        };
        let all = draw(usize::MAX);
        assert_eq!(all.len(), 6);
        assert_eq!(all[0].pos, [40.0, 40.5]);
        assert_eq!(all[3].pos, [40.0, 52.5]);
        for (letters, shown) in [(0, 0), (2, 2), (4, 3), (5, 4), (7, 6)] {
            assert_eq!(draw(letters), all[..shown], "{letters}");
        }
        let word = |letters| {
            let block = block(11.0, letters);
            block_sprites("ABCDE", &block, [0.0; 2], 1.0, [1.0; 4]).len()
        };
        assert_eq!([word(2), word(3), word(5)], [2, 3, 5]);
        let right = Block {
            align: Align::Right,
            ..block(41.0, usize::MAX)
        };
        let right = block_sprites("AB", &right, [50.0, 0.0], 1.0, [1.0; 4]);
        assert_eq!(right[1].pos[0] + right[1].size[0], 70.5);
        assert_eq!(measure_block("ONE TWO", &block(20.0, 1), 1.0), [20.0, 19.0]);
    }

    #[test]
    fn a_line_break_starts_a_new_line() {
        let draw = |text| text_sprites(text, [100.0, 50.0], 2.0, [1.0; 4]);
        let two = draw("ABC\nD");
        assert_eq!(two.len(), 4);
        assert_eq!(measure("ABC\nD"), (17, 19));
        // Each line stands in the middle, and both together too.
        let middle = |s: &Sprite| [0, 1].map(|i| s.pos[i] + s.size[i] / 2.0);
        assert_eq!(middle(&two[1]), [100.0, 38.0]);
        assert_eq!(middle(&two[3]), [100.0, 62.0]);
        assert_eq!(draw("\nA")[0].pos, [95.0, 55.0]);
    }

    #[test]
    fn one_sprite_per_glyph_and_the_sheet_holds_every_lit_pixel() {
        let text = "SCORE 0123456789 ABCDEFGHIJKLMNOPQRSTUVWXYZ !?:-+";
        let visible = text.chars().filter(|c| *c != ' ').count();
        assert_eq!(text_sprites(text, [0.0, 0.0], 1.0, [1.0; 4]).len(), visible);
        // The sheet holds exactly the font's lit pixels, and the box once more.
        let (_, _, px) = sheet();
        let lit = px.chunks(4).filter(|p| p[3] == 255).count() as u32;
        let all: String = (' '..='~').chain(MORE.keys().copied()).collect();
        assert_eq!(lit, lit_pixels(&all) + lit_pixels("\u{1}"));
        assert_eq!(measure("AB"), (11, 7));
        assert_eq!(glyph('a'), glyph('A'));
    }

    #[test]
    fn letters_with_accents_have_no_boxes() {
        let box_of = |c: char| cell(c).0 == CELLS - 1;
        for text in [
            "Tiếng Việt: Ừ, đường phố, ngõ hẻm, kẻ trộm, nguyễn, cỡ, lẵng, ặ, ỷ, ỵ, 50.000 ₫",
            "Füße, Æble, Ærø, façade, señor, œuvre, São Paulo, Çağrı İzmir",
            "Žluťoučký kůň, Łódź, żółw, ștergător, őrült űr, Þór, ąęė",
            "“Really?” – ‘yes’… 5 × 3 → 15 € [a] {b} \\ ~ | $ & @ ^ `",
        ] {
            assert_eq!(text.chars().find(|c| box_of(*c)), None, "{text}");
            assert_eq!(measure(text).1, GLYPH_H);
        }
        assert!(box_of('漢') && box_of('\u{1}'));
        // Every one looks different, apart from the ones that are the same letter.
        let same = ['Ð', 'Ș', 'Ț', 'ẞ'];
        let mut seen = BTreeMap::new();
        for (c, rows) in MORE.iter().filter(|(c, _)| !same.contains(c)) {
            assert_eq!(seen.insert(*rows, *c), None, "{c}");
        }
        let e = lit_pixels("e");
        assert!(lit_pixels("é") > e && lit_pixels("ế") > lit_pixels("é"));
    }

    #[test]
    fn every_glyph_fits_five_columns() {
        for c in (' '..='~').map(glyph) {
            assert!(c.iter().all(|b| *b < 32));
        }
    }
}
