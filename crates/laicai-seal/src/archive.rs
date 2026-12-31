//! The archive: the log's entries and signed heads on disk, for auditors.
//! Replaying it recomputes each root and checks each signature, so an edited,
//! dropped or reordered byte shows as a head that no longer matches.
//!
//! ```text
//! frame: tag u8 | len u32 LE | body
//! entry: key [32] | payload
//! head:  size u64 | root | fresh | issued_at u64 | sig
//! ```
//!
//! A head's tag says how its `fresh` root was computed: 4 for today's trie, 2
//! for the sorted list of the first archives.
//!
//! Signatures cost the most, so a notary may log a [`Stretch`], how long its
//! archive was and its digest, and at a restart skip what it has vouched for
//! ([`crate::Log::resume_vouched`]). An auditor believes no such word:
//! [`audit`] checks every head.

use ed25519_dalek::VerifyingKey;
use laicai_core::share::{cores, shared};
use laicai_core::{Digest, Domain};

use crate::fresh::Freshness;
use crate::head::{SignedHead, TreeHead};
use crate::log::leaf;
use crate::on_every_core;
use crate::tree::Tree;

// No tag is one flipped bit away from another. The two roots of a log with a
// single entry are the same, so there only the tag tells the formats apart.
const ENTRY: u8 = 1;
const LISTED_HEAD: u8 = 2;
const HEAD: u8 = 4;
const HEAD_LEN: u32 = 8 + 32 + 32 + 8 + 64;
/// A head with its tag and length.
const HEAD_FRAME: usize = 5 + HEAD_LEN as usize;
/// The longest first entry [`begins`] believes in. A file of text has more
/// in the place of the length.
const FIRST: u32 = 1 << 26;
/// More zeros than a signature ends in by itself.
const UNFILLED: usize = 8;
/// What a disk writes whole or not at all.
const SECTOR: usize = 512;
/// The least of a sector that says it is missing. One flipped bit can make a
/// byte of a frame zero, and three of them at best by a rare chance.
const MISSED: usize = 3;

/// Appends an entry frame to `out`.
pub fn write_entry(out: &mut Vec<u8>, key: &Digest, payload: &[u8]) {
    let len = u32::try_from(32 + payload.len()).expect("archive entries stay under 4 GiB");
    out.push(ENTRY);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&key.0);
    out.extend_from_slice(payload);
}

/// Appends a head frame to `out`.
pub fn write_head(out: &mut Vec<u8>, head: &SignedHead) {
    out.push(HEAD);
    out.extend_from_slice(&HEAD_LEN.to_le_bytes());
    let h = &head.head;
    out.extend_from_slice(&h.size.to_le_bytes());
    out.extend_from_slice(&h.root.0);
    out.extend_from_slice(&h.fresh.0);
    out.extend_from_slice(&h.issued_at.to_le_bytes());
    out.extend_from_slice(&head.signature);
}

/// The entry a notary logs right before and right after a head that does not
/// end what it writes at once, so that [`recover`] knows it from one that
/// does. The key is a hash that no question has.
#[must_use]
pub fn more() -> (Digest, &'static [u8]) {
    (Domain::Archive.hash(b"more"), br#"{"event":"more"}"#)
}

/// The beginning of an archive: how much of it, and the digest of that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stretch {
    /// How many bytes, the last of them the last of a head.
    pub bytes: u64,
    /// What they hash to.
    pub digest: Digest,
}

/// The digest of an archive as it is written.
#[derive(Clone, Debug)]
pub struct Written {
    hasher: blake3::Hasher,
}

impl Default for Written {
    fn default() -> Self {
        Self {
            hasher: Domain::Archive.hasher(),
        }
    }
}

impl Written {
    /// Goes on with what was written next.
    pub fn add(&mut self, bytes: &[u8]) {
        self.hasher.update(bytes);
    }

    /// Everything so far.
    #[must_use]
    pub fn so_far(&self) -> Stretch {
        Stretch {
            bytes: self.hasher.count(),
            digest: Digest(*self.hasher.finalize().as_bytes()),
        }
    }
}

/// What a clean audit found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Audit {
    /// Entries replayed.
    pub entries: u64,
    /// Heads checked.
    pub heads: u64,
    /// The last head, which an auditor should remember for next time.
    pub last: Option<SignedHead>,
}

/// Where and why an audit stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditError {
    /// The bytes at `offset` are not a frame.
    Malformed {
        /// Byte offset of the bad frame.
        offset: usize,
    },
    /// A head's signature fails.
    BadSignature {
        /// Byte offset of the head.
        offset: usize,
    },
    /// A head disagrees with the entries before it.
    Mismatch {
        /// Byte offset of the head.
        offset: usize,
    },
    /// Entries follow the last head, so nothing vouches for them.
    Unsigned {
        /// How many entries the last head covers.
        covered: u64,
    },
}

impl core::fmt::Display for AuditError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            AuditError::Malformed { offset } => write!(
                f,
                "what stands at byte {offset} is no part of an archive, or was cut or changed"
            ),
            AuditError::BadSignature { offset } => write!(
                f,
                "the signed head at byte {offset} does not carry this notary's signature: the \
                 key is another notary's, or the head was changed"
            ),
            AuditError::Mismatch { offset } => write!(
                f,
                "the signed head at byte {offset} does not fit what stands before it: an entry \
                 was changed, moved or taken out"
            ),
            AuditError::Unsigned { covered } => write!(
                f,
                "entries follow the last signed head, which covers {covered}: nothing vouches \
                 for them"
            ),
        }
    }
}

impl std::error::Error for AuditError {}

/// One frame of an archive.
#[derive(Clone, Copy, Debug)]
pub enum Frame<'a> {
    /// A logged entry.
    Entry {
        /// What the entry answers.
        key: Digest,
        /// The bytes that were logged.
        payload: &'a [u8],
    },
    /// A signed head, covering every entry before it.
    Head {
        /// The head.
        head: SignedHead,
        /// Whether its freshness root is the first format's.
        listed: bool,
    },
}

/// Reads the frame at `offset`, returning it and the offset after it.
fn frame(bytes: &[u8], offset: usize) -> Result<(Frame<'_>, usize), AuditError> {
    let bad = AuditError::Malformed { offset };
    let tag = bytes[offset];
    let len = bytes.get(offset + 1..offset + 5).ok_or(bad)?;
    let len = u32::from_le_bytes(len.try_into().map_err(|_| bad)?) as usize;
    let body = bytes.get(offset + 5..offset + 5 + len).ok_or(bad)?;
    let frame = match tag {
        ENTRY if len >= 32 => Frame::Entry {
            key: Digest(body[..32].try_into().map_err(|_| bad)?),
            payload: &body[32..],
        },
        HEAD | LISTED_HEAD if len == HEAD_LEN as usize => Frame::Head {
            head: parse_head(body).ok_or(bad)?,
            listed: tag == LISTED_HEAD,
        },
        _ => return Err(bad),
    };
    Ok((frame, offset + 5 + len))
}

/// The frames of an archive, in order, each with its byte offset. Stops
/// after the first frame that cannot be read.
pub fn frames(bytes: &[u8]) -> impl Iterator<Item = Result<(usize, Frame<'_>), AuditError>> {
    frames_from(bytes, 0)
}

fn frames_from(
    bytes: &[u8],
    start: usize,
) -> impl Iterator<Item = Result<(usize, Frame<'_>), AuditError>> {
    let mut at = start;
    let mut broken = false;
    std::iter::from_fn(move || {
        if broken || at >= bytes.len() {
            return None;
        }
        let offset = at;
        Some(match frame(bytes, offset) {
            Ok((frame, next)) => {
                at = next;
                Ok((offset, frame))
            }
            Err(e) => {
                broken = true;
                Err(e)
            }
        })
    })
}

/// Whether `bytes` can be an archive: one with a signed head, or as much of
/// the first flush as a crash left, which has a whole entry or the beginning
/// of a head in it, or is no more than a part of its first entry. Anything else is some other file. Ask
/// before cutting back to [`signed_prefix`], which would leave none of it.
#[must_use]
pub fn begins(bytes: &[u8]) -> bool {
    if signed_prefix(bytes) > 0 {
        return true;
    }
    let mut at = 0;
    while at < bytes.len() {
        let Ok((_, next)) = frame(bytes, at) else {
            let mut head = vec![HEAD];
            head.extend(HEAD_LEN.to_le_bytes());
            let holed = sector_missing(bytes, at, bytes.len());
            return torn(&bytes[at..])
                || holed && (at > 0 || bytes.windows(head.len()).any(|at| at == head));
        };
        at = next;
    }
    true
}

/// Whether `rest`, which is no whole frame, is what a crash left of one.
fn torn(rest: &[u8]) -> bool {
    // Blocks that were never filled read as zeros, and hold nothing.
    let unfilled = |bytes: &[u8]| bytes.iter().all(|b| *b == 0);
    if unfilled(rest) {
        return true;
    }
    let (tag, after) = (rest[0], &rest[1..]);
    let len = after.first_chunk().map(|len| u32::from_le_bytes(*len));
    match (tag, len) {
        (ENTRY | HEAD, Some(0)) => unfilled(after),
        (ENTRY, len) => len.is_none_or(|len| (32..FIRST).contains(&len)),
        (HEAD, None) => HEAD_LEN.to_le_bytes().starts_with(after),
        (HEAD, Some(len)) => len == HEAD_LEN && rest.len() < HEAD_FRAME,
        _ => false,
    }
}

/// How many leading bytes of `bytes` end in a complete head frame. What a
/// crash leaves after the last head was never answered for, so it may be cut
/// off. Damage before it is not forgiven: the audit still has to pass.
#[must_use]
pub fn signed_prefix(bytes: &[u8]) -> usize {
    let mut end = 0;
    let mut at = 0;
    while at < bytes.len() {
        let Ok((frame, next)) = frame(bytes, at) else {
            break;
        };
        at = next;
        if matches!(frame, Frame::Head { .. }) {
            end = at;
        }
    }
    end
}

/// Whether a disk that was putting down `from..to` when the power went left
/// out a sector of it: that reads as zeros, or as what stood there before.
fn sector_missing(bytes: &[u8], from: usize, to: usize) -> bool {
    (from / SECTOR..to.div_ceil(SECTOR)).any(|sector| {
        let part = &bytes[(sector * SECTOR).max(from)..((sector + 1) * SECTOR).min(to)];
        part.len() >= MISSED && part.iter().all(|b| *b == 0)
    })
}

/// Where the sector ends in which `at` is the end of something, or the file.
fn whole_sector(bytes: &[u8], at: usize) -> usize {
    at.next_multiple_of(SECTOR).min(bytes.len())
}

/// Whether the head at `at` stands in the middle of a flush: [`more`] follows
/// it. Where that is in a sector that is missing, or was not written to its
/// end, the one before the head tells. No sector has room for a head and for
/// neither of them.
fn midway(bytes: &[u8], at: usize) -> bool {
    let (key, payload) = more();
    let mut more = Vec::new();
    write_entry(&mut more, &key, payload);
    let after = at + HEAD_FRAME;
    let there = &bytes[after..bytes.len().min(after + more.len())];
    let sectors = whole_sector(bytes, after + more.len());
    // The first bytes of any entry are the same, those of a key are not.
    let begun = more.starts_with(there);
    begun && there.len() > 12
        || bytes[..at].ends_with(&more) && (begun || sector_missing(bytes, after, sectors))
}

/// [`signed_prefix`], less what a crash left of the last flush: some of the
/// sectors it was written in, in any order, perhaps with room after it that
/// was never filled. Nobody was answered before all of it was on the disk. If
/// the signed head that ends a flush stands after the point where frames can
/// be followed, and no sector is missing before it or more was written after
/// it, that is something else: its answer may have been given.
///
/// # Errors
///
/// [`AuditError::Malformed`] at the first byte that cannot be followed.
pub fn recover(bytes: &[u8], notary: &VerifyingKey) -> Result<usize, AuditError> {
    let mut heads: Vec<usize> = frames(bytes)
        .map_while(Result::ok)
        .filter_map(|(at, frame)| matches!(frame, Frame::Head { .. }).then_some(at))
        .collect();
    let after = |head: Option<&usize>| head.map_or(0, |at| at + HEAD_FRAME);
    if let Some(&last) = heads.last()
        && let Ok((Frame::Head { head, .. }, end)) = frame(bytes, last)
    {
        let zeros = bytes.iter().rev().take_while(|b| **b == 0).count();
        // Framed like a head, and its signature never arrived.
        if (zeros >= UNFILLED || sector_missing(bytes, last, whole_sector(bytes, end)))
            && !head.verify(notary)
        {
            heads.pop();
        }
    }
    // Where the last flush begins that has a head left.
    let end = after(heads.last());
    let ended = |at: &usize| *at + HEAD_FRAME < end && !midway(bytes, *at);
    let flush = heads.iter().rposition(ended).map_or(0, |n| n + 1);
    // Everything is framed and signed, and an answer never arrived. An answer
    // can also have so many zeros in it, and then the heads fit.
    if sector_missing(
        bytes,
        after(heads[..flush].last()),
        whole_sector(bytes, end),
    ) && let Err(AuditError::Mismatch { offset } | AuditError::BadSignature { offset }) =
        audit(&bytes[..end], notary)
        && let Some(first) = heads.iter().position(|at| *at == offset)
        && first >= flush
        && sector_missing(
            bytes,
            after(heads[..first].last()),
            whole_sector(bytes, offset + HEAD_FRAME),
        )
    {
        heads.truncate(first);
    }
    let end = after(heads.last());
    let tail = &bytes[end..];
    let covered = match heads.last().map(|at| frame(bytes, *at)) {
        Some(Ok((Frame::Head { head, .. }, _))) => head.head.size,
        _ => 0,
    };
    let possible = covered..=covered.saturating_add(tail.len() as u64);
    let (header, body) = (5, HEAD_FRAME - 5);
    let whole = (end..)
        .zip(tail.windows(body))
        .skip(header)
        .filter(|(_, bytes)| {
            parse_head(bytes)
                .is_some_and(|head| possible.contains(&head.head.size) && head.verify(notary))
        });
    for (n, (at, _)) in whole.enumerate() {
        // The length of a head has three zeros in it that are no hole.
        let at = at - header;
        let holed = n > 0 || sector_missing(bytes, end, at);
        let last = || bytes[at + HEAD_FRAME..].iter().all(|b| *b == 0);
        if !holed || !(midway(bytes, at) || last()) {
            return Err(AuditError::Malformed { offset: end });
        }
    }
    Ok(end)
}

/// Replays an archive and checks every head in it.
pub fn audit(bytes: &[u8], notary: &VerifyingKey) -> Result<Audit, AuditError> {
    replay(bytes, notary).map(|(audit, _)| audit)
}

/// [`audit`], and the rebuilt tree with it, for a caller that wants to
/// produce proofs from an archive: a witness comparing it with a head it
/// remembers, say.
pub fn replay(bytes: &[u8], notary: &VerifyingKey) -> Result<(Audit, Tree), AuditError> {
    rebuild(bytes, notary).map(|rebuilt| (rebuilt.audit, rebuilt.tree))
}

/// Everything an audit works out on its way, for a log that carries on.
#[derive(Default)]
pub(crate) struct Rebuilt {
    pub(crate) audit: Audit,
    pub(crate) tree: Tree,
    pub(crate) fresh: Freshness,
    pub(crate) keys: Vec<Digest>,
}

pub(crate) fn rebuild(bytes: &[u8], notary: &VerifyingKey) -> Result<Rebuilt, AuditError> {
    carry_on(Rebuilt::default(), bytes, 0, notary)
}

/// [`rebuild`], without checking again a stretch the notary has vouched for
/// since; `vouched` reads such a word off an entry. The stretch's bytes have
/// to match the digest, and the word itself stands in what is audited in
/// full. If anything does not add up, the whole archive is audited.
pub(crate) fn rebuild_vouched(
    bytes: &[u8],
    notary: &VerifyingKey,
    mut vouched: impl FnMut(&Digest, &[u8]) -> Option<Stretch>,
) -> Result<(Rebuilt, Written), AuditError> {
    let whole = |mut written: Written, done: usize| {
        let rebuilt = rebuild(bytes, notary)?;
        written.add(&bytes[done..]);
        Ok((rebuilt, written))
    };
    let mut entries = Vec::new();
    let mut heads = Vec::new();
    let mut stretch = None;
    for next in frames(bytes) {
        match next {
            Ok((offset, Frame::Entry { key, payload })) => {
                if let Some(said) = vouched(&key, payload)
                    && usize::try_from(said.bytes).is_ok_and(|end| end <= offset)
                {
                    stretch = Some(said);
                }
                entries.push((offset, key, payload));
            }
            Ok((offset, Frame::Head { .. })) => heads.push(offset),
            // The audit says which byte.
            Err(_) => return whole(Written::default(), 0),
        }
    }
    let Some(stretch) = stretch else {
        return whole(Written::default(), 0);
    };
    let end = usize::try_from(stretch.bytes).unwrap_or(bytes.len());
    let covered = entries.partition_point(|(offset, ..)| *offset < end);
    let checked = heads.partition_point(|offset| *offset < end);
    let last = heads[..checked].last().map(|at| frame(bytes, *at));
    let Some(Ok((Frame::Head { head, .. }, after))) = last else {
        return whole(Written::default(), 0);
    };
    let (written, known) = std::thread::scope(|scope| {
        let written = scope.spawn(|| {
            let mut written = Written::default();
            written.add(&bytes[..end]);
            written
        });
        let entries = &entries[..covered];
        let keys: Vec<Digest> = entries.iter().map(|(_, key, _)| *key).collect();
        let known = Rebuilt {
            audit: Audit {
                entries: covered as u64,
                heads: checked as u64,
                last: Some(head),
            },
            tree: Tree::of(on_every_core(entries, |(_, key, payload)| {
                leaf(key, payload)
            })),
            fresh: Freshness::of(&keys),
            keys,
        };
        (written.join().expect("hashing does not panic"), known)
    });
    if after != end || written.so_far() != stretch {
        return whole(written, end);
    }
    let Ok(rebuilt) = carry_on(known, bytes, end, notary) else {
        return whole(written, end);
    };
    let mut written = written;
    written.add(&bytes[end..]);
    Ok((rebuilt, written))
}

/// Audits what follows the first `done` bytes of an archive, `known` being
/// what those come to.
fn carry_on(
    known: Rebuilt,
    bytes: &[u8],
    done: usize,
    notary: &VerifyingKey,
) -> Result<Rebuilt, AuditError> {
    let Rebuilt {
        mut audit,
        mut tree,
        mut fresh,
        mut keys,
    } = known;
    // Rebuilding the tree costs a hash or two an entry. Checking a
    // signature costs thirty times that, and no signature depends on
    // another, so heads are checked a window at a time on every core.
    let mut unchecked = Vec::new();
    let mut walk = || {
        for next in frames_from(bytes, done) {
            match next? {
                (_, Frame::Entry { key, payload }) => {
                    let index = tree.push(leaf(&key, payload));
                    fresh.bump(key, index);
                    keys.push(key);
                    audit.entries += 1;
                }
                (offset, Frame::Head { head, listed }) => {
                    let h = head.head;
                    let latest = if listed {
                        fresh.listed_root()
                    } else {
                        fresh.root()
                    };
                    if h.size != tree.len() || h.root != tree.root() || h.fresh != latest {
                        return Err(AuditError::Mismatch { offset });
                    }
                    audit.heads += 1;
                    audit.last = Some(head);
                    unchecked.push((offset, head));
                    if unchecked.len() == WINDOW {
                        signed(&unchecked, notary)?;
                        unchecked.clear();
                    }
                }
            }
        }
        Ok(())
    };
    let walked = walk();
    // A forged head is reported ahead of anything found after it.
    signed(&unchecked, notary)?;
    walked?;
    let covered = audit.last.as_ref().map_or(0, |h| h.head.size);
    if covered != tree.len() {
        return Err(AuditError::Unsigned { covered });
    }
    Ok(Rebuilt {
        audit,
        tree,
        fresh,
        keys,
    })
}

/// Heads whose signatures are checked together.
const WINDOW: usize = 2048;
/// Heads one thread checks sooner than a second thread could be started.
const ALONE: usize = 256;

/// Checks that the notary signed every one of `heads`, and names the
/// first it did not.
fn signed(heads: &[(usize, SignedHead)], notary: &VerifyingKey) -> Result<(), AuditError> {
    let forged = |part: &[(usize, SignedHead)]| {
        part.iter()
            .find(|(_, head)| !head.verify(notary))
            .map(|(offset, _)| *offset)
    };
    let share = heads.len().div_ceil(cores()).max(ALONE);
    let found = shared(heads.chunks(share).collect(), cores(), forged);
    let first = found.into_iter().flatten().min();
    first.map_or(Ok(()), |offset| Err(AuditError::BadSignature { offset }))
}

fn parse_head(b: &[u8]) -> Option<SignedHead> {
    let size = u64::from_le_bytes(b[0..8].try_into().ok()?);
    let root = Digest(b[8..40].try_into().ok()?);
    let fresh = Digest(b[40..72].try_into().ok()?);
    let issued_at = u64::from_le_bytes(b[72..80].try_into().ok()?);
    let signature = b[80..144].try_into().ok()?;
    Some(SignedHead {
        head: TreeHead {
            size,
            root,
            fresh,
            issued_at,
        },
        signature,
    })
}
