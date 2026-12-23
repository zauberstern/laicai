//! Rows of one width, packed by column.
//!
//! The rows of a ledger are wide so that any of them can say anything, and
//! next to each other they say much the same: the same currency and day, no
//! deadline, numbers with a dozen zero bytes in front. So a group of rows is
//! turned on its side. The first byte of every row lies together, then the
//! second, and a column of bytes that is the same in all of them is written
//! once. That is the page layout of Ailamaki et al. (VLDB 2001) with the
//! lightest of the encodings column stores use, and it needs no dictionary,
//! no search and no branch on what the values are.
//!
//! ```text
//! which columns vary, a bit each | the others, once | each that varies, whole, then 0xA5
//! ```
//!
//! The byte after each column is there for the journal, which takes a whole
//! sector of zeros for one that never reached the disk. Rows in groups of
//! [`GROUP`] never look like that.

/// Rows in a group whose longest run of zeros is shorter than a sector.
pub(crate) const GROUP: usize = 256;
const END: u8 = 0xA5;

const fn mask_len(width: usize) -> usize {
    width.div_ceil(8)
}

/// Which columns of a group vary, of which there are at most 255, kept up to date as rows arrive.
#[derive(Clone, Debug, Default)]
pub(crate) struct Varying {
    /// All ones for a column that varies, all zeros for another.
    seen: Vec<u8>,
    count: usize,
}

impl Varying {
    /// How many columns that did not vary do once `row` is in.
    fn more(&mut self, first: &[u8], row: &[u8]) -> usize {
        self.seen.resize(row.len(), 0);
        let columns = || self.seen.iter().zip(first).zip(row);
        // Nearly always none, which the compiler finds out many columns at
        // a time.
        let new = columns().fold(0, |any, ((seen, a), b)| any | (a ^ b) & !seen);
        if new == 0 {
            return 0;
        }
        columns()
            .filter(|((seen, a), b)| (*a ^ *b) & !**seen != 0)
            .count()
    }

    fn add(&mut self, first: &[u8], row: &[u8], more: usize) {
        if more > 0 {
            for ((seen, a), b) in self.seen.iter_mut().zip(first).zip(row) {
                *seen |= if a == b { 0 } else { u8::MAX };
            }
            self.count += more;
        }
    }

    /// Takes in a row unless a group of `rows` with it would pack to more
    /// than `room` bytes.
    pub(crate) fn add_within(
        &mut self,
        first: &[u8],
        row: &[u8],
        rows: usize,
        room: usize,
    ) -> bool {
        let more = self.more(first, row);
        let fits = packed_len(row.len(), rows, self.count + more) <= room;
        if fits {
            self.add(first, row, more);
        }
        fits
    }

    pub(crate) fn clear(&mut self) {
        self.seen.clear();
        self.count = 0;
    }
}

/// Bytes that `rows` rows of `width` take if `varying` of their columns vary.
const fn packed_len(width: usize, rows: usize, varying: usize) -> usize {
    mask_len(width) + (width - varying) + varying * (rows + 1)
}

/// Packs a group of rows, each `width` bytes of `rows`, onto the end of `out`.
pub(crate) fn pack(rows: &[u8], width: usize, out: &mut Vec<u8>) {
    debug_assert!(rows.len().is_multiple_of(width), "whole rows");
    let mut varying = Varying::default();
    let Some(first) = rows.get(..width) else {
        return;
    };
    for row in rows.chunks_exact(width) {
        let more = varying.more(first, row);
        varying.add(first, row, more);
    }
    pack_columns(rows, width, &varying, out);
}

/// The same, for whoever knows which columns vary.
pub(crate) fn pack_columns(rows: &[u8], width: usize, varying: &Varying, out: &mut Vec<u8>) {
    let first = &rows[..width];
    let start = out.len();
    out.resize(start + mask_len(width), 0);
    for (column, seen) in varying.seen.iter().enumerate() {
        if *seen == 0 {
            out.push(first[column]);
        } else {
            out[start + column / 8] |= 1 << (column % 8);
        }
    }
    let count = rows.len() / width;
    for (column, _) in varying
        .seen
        .iter()
        .enumerate()
        .filter(|(_, seen)| **seen != 0)
    {
        let start = out.len();
        out.resize(start + count + 1, END);
        for (to, from) in out[start..]
            .iter_mut()
            .zip(rows[column..].iter().step_by(width))
        {
            *to = *from;
        }
    }
}

/// Unpacks `rows` rows of `width` bytes from the front of `bytes` onto the
/// end of `out`, and returns what follows them. `None` if they are not there.
pub(crate) fn unpack<'a>(
    bytes: &'a [u8],
    width: usize,
    rows: usize,
    out: &mut Vec<u8>,
) -> Option<&'a [u8]> {
    if rows == 0 {
        return Some(bytes);
    }
    let (mask, mut rest) = bytes.split_at_checked(mask_len(width))?;
    let varies = |column: usize| mask[column / 8] & 1 << (column % 8) != 0;
    let mut first = vec![0; width];
    for (column, byte) in first.iter_mut().enumerate() {
        if !varies(column) {
            (*byte, rest) = rest.split_first().map(|(byte, rest)| (*byte, rest))?;
        }
    }
    let varying = (0..width).filter(|column| varies(*column)).count();
    if rest.len() < varying * (rows + 1) {
        return None;
    }
    let start = out.len();
    out.reserve(width * rows);
    for _ in 0..rows {
        out.extend_from_slice(&first);
    }
    for column in (0..width).filter(|column| varies(*column)) {
        let (bytes, after) = rest.split_at(rows);
        let places = out[start + column..].iter_mut().step_by(width);
        for (place, byte) in places.zip(bytes) {
            *place = *byte;
        }
        rest = after.strip_prefix(&[END])?;
    }
    Some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows that share some columns and not others, as a function of `seed`.
    fn rows(width: usize, count: usize, seed: usize) -> Vec<u8> {
        let byte = |row: usize, column: usize| match (column + seed) % 5 {
            0 => 0,
            1 => 7,
            2 => row % 251,
            3 => usize::from(row == count / 2),
            _ => (row / 100) % 251,
        };
        let all = (0..count).flat_map(|row| (0..width).map(move |column| byte(row, column)));
        all.map(|b| u8::try_from(b).unwrap()).collect()
    }

    #[test]
    fn rows_come_back_as_they_were() {
        for width in [1, 7, 8, 9, 85, 124] {
            for count in [0, 1, 2, 255, 256, 700] {
                for seed in 0..5 {
                    let rows = rows(width, count, seed);
                    let mut packed = vec![1, 2, 3];
                    pack(&rows, width, &mut packed);
                    packed.push(9);
                    let mut out = vec![4];
                    let rest = unpack(&packed[3..], width, count, &mut out);
                    assert_eq!(rest, Some(&[9][..]), "{width} wide, {count} rows");
                    assert_eq!(out[1..], rows);
                    // One byte short is noticed and not read past.
                    if count > 0 {
                        let short = &packed[3..packed.len() - 2];
                        assert_eq!(unpack(short, width, count, &mut Vec::new()), None);
                    }
                }
            }
        }
    }

    #[test]
    fn a_group_is_as_long_as_foretold() {
        for seed in 0..5 {
            let rows = rows(85, 300, seed);
            let mut varying = Varying::default();
            let mut taken = 0;
            for row in rows.as_chunks::<85>().0 {
                if !varying.add_within(&rows[..85], row, taken + 1, 4_000) {
                    break;
                }
                taken += 1;
            }
            let pack = |count: usize| {
                let mut out = Vec::new();
                pack(&rows[..count * 85], 85, &mut out);
                out.len()
            };
            assert!(pack(taken) <= 4_000);
            assert!(taken == 300 || pack(taken + 1) > 4_000);
            assert_eq!(pack(taken), packed_len(85, taken, varying.count));
        }
    }

    #[test]
    fn no_group_holds_a_sector_of_zeros() {
        // As bad as it gets: every column varies in the first row alone, or
        // in none.
        for varying in 0..=115 {
            let mut rows = vec![0; 115 * GROUP];
            rows[115 - varying..115].fill(1);
            let mut packed = Vec::new();
            for _ in 0..3 {
                pack(&rows, 115, &mut packed);
            }
            let runs = packed.split(|b| *b != 0).map(<[u8]>::len);
            assert!(runs.max().unwrap() < 512, "{varying} vary");
        }
    }
}
