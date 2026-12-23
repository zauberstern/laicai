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
pub(crate) struct Varying(Vec<u8>);

impl Varying {
    /// Takes in a row, given the group's first.
    fn add(&mut self, first: &[u8], row: &[u8]) {
        self.0.resize(row.len(), 0);
        for ((seen, a), b) in self.0.iter_mut().zip(first).zip(row) {
            *seen |= a ^ b;
        }
    }

    /// How many columns vary once `row` is in.
    fn count_with(&self, first: &[u8], row: &[u8]) -> usize {
        let varies = |((seen, a), b): ((&u8, &u8), &u8)| u8::from(seen | a ^ b != 0);
        let columns = self.0.iter().zip(first).zip(row);
        // In a byte each, which the compiler does many at a time.
        columns.map(varies).sum::<u8>().into()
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
        self.0.resize(row.len(), 0);
        let varying = self.count_with(first, row);
        let fits = packed_len(row.len(), rows, varying) <= room;
        if fits {
            self.add(first, row);
        }
        fits
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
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
        varying.add(first, row);
    }
    let start = out.len();
    out.resize(start + mask_len(width), 0);
    for (column, seen) in varying.0.iter().enumerate() {
        if *seen == 0 {
            out.push(first[column]);
        } else {
            out[start + column / 8] |= 1 << (column % 8);
        }
    }
    for (column, _) in varying.0.iter().enumerate().filter(|(_, seen)| **seen != 0) {
        out.extend(rows[column..].iter().step_by(width));
        out.push(END);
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
            assert_eq!(
                pack(taken),
                packed_len(85, taken, varying.count_with(&rows, &rows[..85]))
            );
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
