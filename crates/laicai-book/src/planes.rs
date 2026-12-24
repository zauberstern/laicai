//! Rows packed by column of bytes, as the journal kept its larger batches for
//! a while. Nothing writes this any more; it is here to be read.
//!
//! The first byte of every row of a group lies together, then the second,
//! and a column of bytes that is the same in all of them is there once.
//!
//! ```text
//! which columns vary, a bit each | the others, once | each that varies, whole, then 0xA5
//! ```

/// Rows in a group.
pub(crate) const GROUP: usize = 256;
const END: u8 = 0xA5;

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
    let (mask, mut rest) = bytes.split_at_checked(width.div_ceil(8))?;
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

    #[test]
    fn a_group_is_read_whole_or_not_at_all() {
        // Three rows of three bytes, of which the second varies.
        let packed = [0b010, 7, 9, 1, 2, 3, END, 5];
        let mut rows = vec![4];
        assert_eq!(unpack(&packed, 3, 3, &mut rows), Some(&[5][..]));
        assert_eq!(rows, [4, 7, 1, 9, 7, 2, 9, 7, 3, 9]);
        for short in 0..packed.len() - 1 {
            assert_eq!(unpack(&packed[..short], 3, 3, &mut Vec::new()), None);
        }
    }
}
