//! Checks an Ogg Vorbis file's headers before the decoder reads them. The
//! decoder sets aside as much memory as a header asks for, so a damaged
//! file of 100 bytes could ask for gigabytes and end the game.

/// The most numbers one codebook may unpack to. Encoders stay under 100,000.
const MAX_CODEBOOK: u64 = 1 << 20;

/// An error if any header in the file asks for more than the file can hold.
pub(crate) fn check(bytes: &[u8]) -> Result<(), String> {
    let mut packets = ogg::PacketReader::new(std::io::Cursor::new(bytes));
    // A file can hold several songs, each with its own headers. Damage to the
    // pages themselves is left for the decoder to report.
    while let Ok(Some(packet)) = packets.read_packet() {
        let ok = match packet.data.split_first_chunk::<7>() {
            Some((b"\x03vorbis", rest)) => comments(rest).is_some(),
            Some((b"\x05vorbis", rest)) => codebooks(rest).is_some(),
            _ => true,
        };
        if !ok {
            return Err("the Ogg file's header is damaged.".into());
        }
    }
    Ok(())
}

/// Walks the encoder's name and the comments: each is a length, then text.
fn comments(mut b: &[u8]) -> Option<()> {
    fn length(b: &mut &[u8]) -> Option<usize> {
        let (n, rest) = b.split_first_chunk::<4>()?;
        *b = rest;
        usize::try_from(u32::from_le_bytes(*n)).ok()
    }
    let name = length(&mut b)?;
    b = b.get(name..)?;
    let count = length(&mut b)?;
    // Each comment takes at least the 4 bytes of its length.
    if count > b.len() / 4 {
        return None;
    }
    for _ in 0..count {
        let n = length(&mut b)?;
        b = b.get(n..)?;
    }
    Some(())
}

/// Walks the codebooks, which come first in the setup header
/// (Vorbis I specification, section 3.2.1).
fn codebooks(data: &[u8]) -> Option<()> {
    let mut b = Bits { data, at: 0 };
    for _ in 0..=b.take(8)? {
        if b.take(24)? != 0x56_4342 {
            return None;
        }
        let (dimensions, entries) = (b.take(16)?, b.take(24)?);
        if b.take(1)? == 1 {
            // Ordered: how many entries have each length, from short to long.
            b.take(5)?;
            let mut left = entries;
            while left > 0 {
                left = left.checked_sub(b.take(left.ilog2() + 1)?)?;
            }
        } else {
            let sparse = b.take(1)? == 1;
            for _ in 0..entries {
                if !sparse || b.take(1)? == 1 {
                    b.take(5)?;
                }
            }
        }
        let lookup = b.take(4)?;
        if lookup == 0 {
            continue;
        }
        let size = entries * dimensions;
        if size == 0 || size > MAX_CODEBOOK {
            return None;
        }
        b.take(32)?;
        b.take(32)?;
        let bits = b.take(4)? + 1;
        b.take(1)?;
        let values = match lookup {
            // The largest whole number whose power of `dimensions` fits in `entries`.
            1 => (1..=entries)
                .take_while(|v| {
                    v.checked_pow(dimensions as u32)
                        .is_some_and(|p| p <= entries)
                })
                .count() as u64,
            _ => size,
        };
        b.skip(values * bits)?;
    }
    Some(())
}

/// Reads numbers bit by bit, lowest bit first, as Vorbis packs them.
struct Bits<'a> {
    data: &'a [u8],
    at: u64,
}

impl Bits<'_> {
    fn take(&mut self, bits: u32) -> Option<u64> {
        let mut v = 0;
        for i in 0..bits {
            let byte = self.data.get((self.at / 8) as usize)?;
            v |= u64::from(byte >> (self.at % 8) & 1) << i;
            self.at += 1;
        }
        Some(v)
    }

    fn skip(&mut self, bits: u64) -> Option<()> {
        self.at += bits;
        (self.at <= self.data.len() as u64 * 8).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TONE: &[u8] = include_bytes!("../tests/data/tone.ogg");

    /// The headers in `file`, without their 7-byte start.
    fn headers(file: &[u8]) -> [Vec<u8>; 2] {
        let mut r = ogg::PacketReader::new(std::io::Cursor::new(file));
        r.read_packet_expected().unwrap();
        [0; 2].map(|_| r.read_packet_expected().unwrap().data[7..].to_vec())
    }

    #[test]
    fn good_headers_pass_and_short_ones_do_not() {
        for file in [
            TONE,
            include_bytes!("../tests/data/loop.ogg"),
            include_bytes!("../tests/data/surround.ogg"),
        ] {
            check(file).unwrap();
            let [c, s] = headers(file);
            assert!(comments(&c).is_some() && codebooks(&s).is_some());
            assert!(comments(&c[..c.len() / 2]).is_none());
            assert!(codebooks(&s[..s.len() / 9]).is_none());
        }
    }

    #[test]
    fn headers_that_ask_for_gigabytes_are_refused() {
        // One codebook of 10,000 entries, all 1 bit long, with a lookup table.
        let book = |dimensions: u64| {
            let mut data = vec![0; 64];
            let mut at = 0;
            for (bits, v) in [
                (8, 0),
                (24, 0x56_4342),
                (16, dimensions),
                (24, 10_000),
                (6, 1),
                (14, 10_000),
                (4, 1),
            ] {
                for i in 0..bits {
                    data[at / 8] |= ((v >> i & 1) as u8) << (at % 8);
                    at += 1;
                }
            }
            data
        };
        assert!(codebooks(&book(4)).is_some());
        assert!(codebooks(&book(65_535)).is_none());
        assert!(codebooks(&book(0)).is_none());

        let [mut c, _] = headers(TONE);
        // The encoder's name claims to be 4 GB long, then there are 4 billion comments.
        let name = u32::from_le_bytes(c[..4].try_into().unwrap()) as usize;
        c[4 + name..8 + name].fill(0xFF);
        assert!(comments(&c).is_none());
        c[..4].fill(0xFF);
        assert!(comments(&c).is_none());
    }
}
