//! One frame of a journal: how it is written, and how what a crash left is told from damage.

use laicai_core::{Digest, Domain};

use super::codec::{ACCOUNT_ROW, ROW, TAG_PACKED_ACCOUNTS, TAG_PACKED_TRANSFERS, W, encode_to};
use super::{JournalError, Position};
use crate::book::Command;

const MAGIC_V1: [u8; 4] = *b"LCJ1";

const HEADER_V1: usize = 4 + 4 + 32;

const MAGIC_V2: [u8; 4] = *b"LCJ2";

const HEADER_V2: usize = 4 + 4 + 4 + 32 + 32;

pub(super) const MAGIC: [u8; 4] = *b"LCJ4";

pub(super) const HEADER: usize = HEADER_V2 + 4;

/// Closes every frame. Not zero, and not one flipped bit away from it.
pub(super) const END: u8 = 0xA5;

/// More zeros than any frame of the first format ends in by itself.
const UNFILLED_V1: usize = 64;

/// Frames larger than this are refused on write and treated as damage on
/// read: a length field that claims gigabytes is a flipped bit, not a batch.
pub const MAX_FRAME: usize = 8 << 20;

/// What a disk writes whole or not at all. Many write more.
const SECTOR: u64 = 512;

/// A sector of zeros has one of these in it, wherever it begins.
pub(super) const BLANK: usize = 256;

/// Appends a frame to `out` and returns the position after it. `place` is
/// how many frames of its batch come after it, and how many came before.
pub(super) fn write_frame(
    out: &mut W,
    before: Position,
    place: [u32; 2],
    command: &Command,
) -> Result<Position, JournalError> {
    // Judged by its length unpacked, which is what a reader has to hold.
    let most = match command {
        Command::CreateTransfers { transfers, .. } => ROW * transfers.len(),
        Command::CreateAccounts { accounts, .. } => ACCOUNT_ROW * accounts.len(),
        Command::Expire { .. } => 0,
    };
    if most > MAX_FRAME {
        return Err(JournalError::TooLarge);
    }
    let start = out.0.len();
    out.0.resize(start + HEADER, 0);
    encode_to(out, command);
    let (header, payload) = out.0[start..].split_at_mut(HEADER);
    // An identifier is not zero, so rows never have this many in a row.
    // Packed ones see to it themselves.
    if !matches!(payload[0], TAG_PACKED_ACCOUNTS | TAG_PACKED_TRANSFERS)
        && payload
            .as_chunks::<BLANK>()
            .0
            .iter()
            .any(|c| c.iter().all(|b| *b == 0))
    {
        return Err(JournalError::Blank);
    }
    let len = u32::try_from(payload.len()).map_err(|_| JournalError::TooLarge)?;
    if payload.len() > MAX_FRAME {
        return Err(JournalError::TooLarge);
    }
    let after = before.after(payload);
    let place = place.map(u32::to_le_bytes).concat();
    let sum = sum(len, &place, &before.chain, &after.chain);
    let parts: [&[u8]; 5] = [&MAGIC, &len.to_le_bytes(), &place, &before.chain.0, &sum.0];
    header.copy_from_slice(&parts.concat());
    out.u8(END);
    Ok(after)
}

fn sum(len: u32, place: &[u8], before: &Digest, after: &Digest) -> Digest {
    Domain::Journal.hash_parts(&[&len.to_le_bytes(), place, &before.0, &after.0])
}

/// An intact frame.
pub(super) struct Frame<'a> {
    pub(super) payload: &'a [u8],
    /// Frames of the same batch still to come.
    pub(super) left: u32,
    /// Frames of the same batch before it; only today's format says.
    pub(super) nth: Option<u32>,
    /// The digest it was written after; the first format did not say.
    pub(super) before: Option<Digest>,
    /// The digest the next frame has to be written after, where this one
    /// says what it was itself written after.
    pub(super) after: Option<Digest>,
    /// Where the next frame starts.
    pub(super) end: usize,
}

/// Reads the frame at `at` if it is intact, taking its word for its length.
pub(super) fn frame_at(bytes: &[u8], at: usize) -> Option<Frame<'_>> {
    let len = length_at(bytes, at)?;
    frame_of(bytes, at, len)
}

pub(super) fn length_at(bytes: &[u8], at: usize) -> Option<usize> {
    let len = bytes.get(at + 4..at + 8)?.try_into().ok()?;
    usize::try_from(u32::from_le_bytes(len))
        .ok()
        .filter(|len| *len <= MAX_FRAME)
}

/// Reads the frame at `at` as if its length were `len`, if that makes it
/// intact.
fn frame_of(bytes: &[u8], at: usize, len: usize) -> Option<Frame<'_>> {
    let magic = bytes.get(at..at + 4)?;
    let header = match magic {
        m if m == MAGIC => HEADER,
        m if m == MAGIC_V2 => HEADER_V2,
        _ => 0,
    };
    if header > 0 {
        let claim = claim_of(bytes, at, len, header)?;
        claim.holds().then_some(claim.frame)
    } else if magic == MAGIC_V1 {
        let payload = bytes.get(at + HEADER_V1..at + HEADER_V1 + len)?;
        let len32 = u32::try_from(len).ok()?;
        let sum = Domain::Journal.hash_parts(&[&len32.to_le_bytes(), payload]);
        (sum.0 == bytes[at + 8..][..32]).then_some(Frame {
            payload,
            left: 0,
            nth: None,
            before: None,
            after: None,
            end: at + HEADER_V1 + len,
        })
    } else {
        None
    }
}

/// What may be a frame that says what came before it.
pub(super) struct Claim<'a> {
    pub(super) frame: Frame<'a>,
    /// Its length and its place among its batch.
    pub(super) says: (u32, &'a [u8]),
    pub(super) sum: Digest,
}

impl Claim<'_> {
    /// Whether it is intact. If the next frame was written after this one,
    /// that already says so of everything but its place.
    pub(super) fn holds(&self) -> bool {
        let digests = self.frame.before.zip(self.frame.after);
        let (len, place) = self.says;
        digests.is_some_and(|(before, after)| sum(len, place, &before, &after) == self.sum)
    }
}

pub(super) fn claim_of(bytes: &[u8], at: usize, len: usize, header: usize) -> Option<Claim<'_>> {
    let digest = |from: usize| Some(Digest(bytes.get(from..from + 32)?.try_into().ok()?));
    let word = |from: usize| {
        let word = bytes.get(from..from + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(word))
    };
    let (place, digests) = (at + 8, at + header - 64);
    let before = digest(digests)?;
    let payload = bytes.get(at + header..at + header + len)?;
    let end = at + header + len + 1;
    if bytes.get(end - 1) != Some(&END) {
        return None;
    }
    let after = Domain::JournalChain.hash_parts(&[&before.0, payload]);
    Some(Claim {
        frame: Frame {
            payload,
            left: word(place)?,
            nth: (header == HEADER).then(|| word(place + 4)).flatten(),
            before: Some(before),
            after: Some(after),
            end,
        },
        says: (u32::try_from(len).ok()?, &bytes[place..digests]),
        sum: digest(digests + 32)?,
    })
}

/// How many bytes there are up to the zeros at the end.
pub(super) fn used(bytes: &[u8]) -> usize {
    // Megabytes of zeros go by a block at a time.
    let blocks = bytes.rchunks_exact(256);
    let is_blank = |block: &&[u8]| block.iter().fold(0, |any, b| any | b) == 0;
    let blank = 256 * blocks.take_while(is_blank).count();
    let last = bytes[..bytes.len() - blank].iter().rposition(|b| *b != 0);
    last.map_or(0, |last| last + 1)
}

/// Whether the bytes from `at` on, which begin with no intact frame, are what
/// a crash leaves of a batch. They begin at `base` in the file, and the batch
/// has `size` frames if one of them was read.
pub(super) fn is_torn(bytes: &[u8], at: usize, base: u64, size: Option<u32>) -> bool {
    let used = used(bytes);
    if used <= at {
        return true;
    }
    let Some(followed) = is_followed_by_its_own(&bytes[..used], at, size) else {
        return false;
    };
    // The end of the sector that a place is in, and whether none of what
    // was written there arrived.
    let sector_end = |place: usize| {
        let left = SECTOR - (base + place as u64) % SECTOR;
        bytes
            .len()
            .min(place + usize::try_from(left).expect("at most a sector"))
    };
    let is_blank = |from: usize| bytes[from..sector_end(from)].iter().all(|b| *b == 0);
    if is_blank(at) {
        return true;
    }
    let seen = &bytes[at..used.min(sector_end(at)).min(at + 4)];
    if MAGIC_V1.starts_with(seen) && !MAGIC.starts_with(seen) {
        return !followed && is_torn_v1(&bytes[at..]);
    }
    let header = if MAGIC.starts_with(seen) {
        HEADER
    } else if MAGIC_V2.starts_with(seen) {
        HEADER_V2
    } else {
        return false;
    };
    let Some(len) = length_at(bytes, at) else {
        // Not even that much is there, or it says what nobody writes.
        return bytes.len() < at + 8;
    };
    let end = at + header + len + 1;
    if end > used && !followed {
        // Its end never arrived. Unless it is whole and what it says about
        // its length is wrong.
        let fits = used.checked_sub(at + header + 1);
        return fits.is_none_or(|fits| frame_of(bytes, at, fits).is_none());
    }
    // Its end is here. A sector before that may still be missing, and if it
    // is one of the header's, so may be the length.
    let mut place = sector_end(at);
    while place < end.min(used) {
        if is_blank(place) {
            return true;
        }
        place = sector_end(place);
    }
    false
}

/// Whether frames follow the one at `at` that arrived although it did not;
/// nothing if they show that its batch had been finished.
fn is_followed_by_its_own(bytes: &[u8], at: usize, mut size: Option<u32>) -> Option<bool> {
    let mut followed = false;
    let mut next = at + 1;
    while next < bytes.len() {
        let Some(frame) = frame_at(bytes, next) else {
            next += 1;
            continue;
        };
        let before = frame.nth.filter(|nth| *nth > 0)?;
        let its = before + 1 + frame.left;
        if *size.get_or_insert(its) != its || (frame.left == 0 && frame.end != bytes.len()) {
            return None;
        }
        followed = true;
        next = frame.end;
    }
    Some(followed)
}

/// The same for the first format, which had nothing to mark a frame's end.
fn is_torn_v1(rest: &[u8]) -> bool {
    if rest.len() - used(rest) >= UNFILLED_V1 || rest.len() < HEADER_V1 {
        return true;
    }
    let fits = rest.len() - HEADER_V1;
    length_at(rest, 0).is_some_and(|len| len > fits) && frame_of(rest, 0, fits).is_none()
}
