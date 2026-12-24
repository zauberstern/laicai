//! A quick look through the end of a journal, for whoever wants a few rows
//! of it and cannot wait for the rest.
//!
//! [`Journal::open_from`](super::Journal::open_from) reads all there is into
//! memory, finds each frame by the length of the one before, and has to make
//! sense of whatever a crash left. Here several threads each read a stretch
//! that begins anywhere, look for the first frame in it, and keep nothing but
//! what they were asked for. That no frame was missed or made up shows when
//! the stretches are put side by side: each has to begin where the last
//! ended, and with the digest that one ended with. If anything at all is out
//! of the ordinary there is no answer, and opening the journal will tell.

use std::io;
use std::ops::Range;
use std::sync::Arc;

use laicai_core::{AccountId, Digest, TransferId};

use super::{
    ACCOUNT_ROW, ACCOUNTS, AMOUNT, CREDIT, Claim, Command, DEBIT, END, FLAGS, GROUP, HEADER,
    IDENTIFIER, MAGIC, Mark, PENDING, R, ROW, TAG_PACKED_ACCOUNTS, TAG_PACKED_TRANSFERS, TRANSFERS,
    claim_of, decode, length_at, packed_rows, read_account, read_transfer, used, without_ends,
};
use crate::hands::Hands;
use crate::model::{Account, Transfer, TransferFlags};
use crate::packed::{Layout, View};

/// How much one thread reads at a time. It fits in the cache nearest to it.
const STRETCH: usize = 32 << 10;
/// How much it reads beyond that, so that the last frame that begins in a
/// stretch is nearly always there whole.
const BEYOND: usize = 2 << 10;

/// Looks at what a [`Storage`](super::Storage) holds, from any thread and at
/// any place.
pub trait Peek: Send + Sync {
    /// How long it is.
    fn len(&self) -> io::Result<u64>;
    /// Whether nothing is in it.
    fn is_empty(&self) -> io::Result<bool> {
        Ok(self.len()? == 0)
    }
    /// Fills `into` with what is there from `at` on.
    fn read(&self, at: u64, into: &mut [u8]) -> io::Result<()>;
}

#[cfg(unix)]
impl Peek for std::fs::File {
    fn len(&self) -> io::Result<u64> {
        Ok(self.metadata()?.len())
    }

    fn read(&self, at: u64, into: &mut [u8]) -> io::Result<()> {
        std::os::unix::fs::FileExt::read_exact_at(self, into, at)
    }
}

impl Peek for Vec<u8> {
    fn len(&self) -> io::Result<u64> {
        Ok(self.as_slice().len() as u64)
    }

    fn read(&self, at: u64, into: &mut [u8]) -> io::Result<()> {
        let from = usize::try_from(at).unwrap_or(usize::MAX);
        let part = self.get(from..from.saturating_add(into.len()));
        into.copy_from_slice(part.ok_or(io::ErrorKind::UnexpectedEof)?);
        Ok(())
    }
}

/// What was found in one stretch.
struct Found<T> {
    kept: T,
    /// Where its first frame begins, what that was written after, and how
    /// many of its batch were to follow it.
    first: Option<(u64, Digest, u32)>,
    /// Where its last frame ends, what the next has to be written after, and
    /// how many of the batch are still to come.
    last: (u64, Digest, u32),
    /// Where the zeros begin that it ends in, unless it is all zeros.
    used: Option<u64>,
}

/// Goes through the commands from `from` on with as many `hands` as there are.
/// Each stretch begins with a `T` of its own, which `keep` is given with every
/// command in it, and they are returned in order.
///
/// `None` if `keep` says so once, and unless there are whole batches in
/// today's format, each frame written after the one before it, and then
/// nothing.
pub(crate) fn skim<T: Default + Send + 'static>(
    journal: &Arc<dyn Peek>,
    from: Mark,
    hands: &Hands,
    keep: impl Fn(&mut T, Glimpse) -> Option<()> + Send + Sync + 'static,
) -> io::Result<Option<Vec<T>>> {
    let end = journal.len()?;
    let Some(before) = from.offset.checked_sub(1) else {
        return through(journal, from, end, hands, keep);
    };
    // What closed the last frame has to be there.
    let mut closed = [0];
    if from.offset > end {
        return Ok(None);
    }
    journal.read(before, &mut closed)?;
    if closed != [END] {
        return Ok(None);
    }
    through(journal, from, end, hands, keep)
}

fn through<T: Default + Send + 'static>(
    journal: &Arc<dyn Peek>,
    from: Mark,
    end: u64,
    hands: &Hands,
    keep: impl Fn(&mut T, Glimpse) -> Option<()> + Send + Sync + 'static,
) -> io::Result<Option<Vec<T>>> {
    let begins = (from.offset..end).step_by(STRETCH);
    let stretches = begins.map(|at| at..end.min(at + STRETCH as u64)).collect();
    let journal = journal.clone();
    let look =
        move |bytes: &mut Vec<u8>, stretch| in_stretch(bytes, &*journal, stretch, end, &keep);
    let (mut at, mut chain, mut owed) = (from.offset, from.position.chain, 0);
    let mut all = Vec::new();
    for found in hands.share(stretches, look) {
        let Some(found) = found? else {
            return Ok(None);
        };
        if let Some((begins, before, left)) = found.first {
            if begins != at || before != chain || (owed > 0 && left != owed - 1) {
                return Ok(None);
            }
            (at, chain, owed) = found.last;
        } else if found.used.is_some_and(|used| used > at) {
            // That is neither the inside of a frame nor nothing.
            return Ok(None);
        }
        all.push(found.kept);
    }
    Ok((owed == 0).then_some(all))
}

/// Goes through the frames that begin in a stretch.
fn in_stretch<T: Default>(
    bytes: &mut Vec<u8>,
    journal: &dyn Peek,
    stretch: Range<u64>,
    end: u64,
    keep: &impl Fn(&mut T, Glimpse) -> Option<()>,
) -> io::Result<Option<Found<T>>> {
    let left = usize::try_from(end - stretch.start).unwrap_or(usize::MAX);
    let mine = left.min(STRETCH);
    bytes.resize(left.min(STRETCH + BEYOND), 0);
    journal.read(stretch.start, bytes)?;
    let used = used(&bytes[..mine]);
    let mut found = Found {
        kept: T::default(),
        first: None,
        last: (stretch.start, Digest::ZERO, 0),
        used: (used > 0).then_some(stretch.start + used as u64),
    };
    let mut at = 0;
    while at < used {
        if found.first.is_none() {
            let Some(next) = next_magic(bytes, at).filter(|next| *next < mine) else {
                break;
            };
            at = next;
        }
        if let Some(len) = length_at(bytes, at)
            && let whole = at + HEADER + len + 1
            && whole > bytes.len()
            && whole <= left
        {
            let had = bytes.len();
            bytes.resize(whole, 0);
            journal.read(stretch.start + had as u64, &mut bytes[had..])?;
        }
        let next = Some(at)
            .filter(|at| bytes[*at..].starts_with(&MAGIC))
            .and_then(|at| claim_of(bytes, at, length_at(bytes, at)?, HEADER))
            // All but the last are vouched for by the one that follows. The
            // first may only look like a frame.
            .filter(|c| (found.first.is_some() && c.frame.end < used) || c.holds());
        let digests = next
            .as_ref()
            .and_then(|c| c.frame.before.zip(c.frame.after));
        let Some((Claim { frame, .. }, (before, after))) = next.zip(digests) else {
            if found.first.is_some() {
                return Ok(None);
            }
            // It only looked like one.
            at += 1;
            continue;
        };
        let (_, chain, owed) = found.last;
        if found.first.is_none() {
            found.first = Some((stretch.start + at as u64, before, frame.left));
        } else if before != chain || (owed > 0 && frame.left != owed - 1) {
            return Ok(None);
        }
        let kept = Glimpse::of(frame.payload).and_then(|g| keep(&mut found.kept, g));
        if kept.is_none() {
            return Ok(None);
        }
        at = frame.end;
        found.last = (stretch.start + at as u64, after, frame.left);
    }
    Ok(Some(found))
}

/// Where the next frame may begin.
fn next_magic(bytes: &[u8], from: usize) -> Option<usize> {
    // Most blocks have none of its first letter in them, and that is seen
    // for a whole block at a time.
    let blocks = (from..bytes.len()).step_by(BLOCK);
    let mut places = blocks
        .filter(|at| {
            let block = &bytes[*at..bytes.len().min(at + BLOCK)];
            block
                .iter()
                .fold(0, |any, b| any | u8::from(*b == MAGIC[0]))
                != 0
        })
        .flat_map(|at| at..at + BLOCK);
    places.find(|at| bytes[bytes.len().min(*at)..].starts_with(&MAGIC))
}
const BLOCK: usize = 64;

/// A command of which only some rows are wanted.
#[derive(Debug)]
pub(crate) enum Glimpse {
    /// Transfers, as they were packed.
    Transfers(Packed),
    /// Accounts, as they were packed.
    Accounts(Packed),
    /// Anything else.
    Whole(Command),
}

/// Rows packed to the bit.
#[derive(Debug)]
pub(crate) struct Packed {
    now: u64,
    count: usize,
    layout: &'static Layout,
    groups: Vec<u8>,
}

impl Packed {
    fn of(payload: &[u8], width: usize, layout: &'static Layout) -> Option<Packed> {
        let mut r = R(payload);
        Some(Packed {
            now: r.u64()?,
            count: packed_rows(&mut r, width)?,
            layout,
            groups: without_ends(&mut r)?,
        })
    }

    /// The rows a group at a time, with how many came before; `None` in the
    /// place of what is not a group.
    fn groups(&self) -> impl Iterator<Item = Option<(usize, View, &[u8])>> {
        let (mut before, mut left) = (0, self.groups.as_slice());
        std::iter::from_fn(move || {
            let begins = before;
            let some = GROUP.min(self.count.checked_sub(begins).filter(|left| *left > 0)?);
            before += some;
            let Some(view) = View::of(left, self.layout, some) else {
                before = self.count;
                return Some(None);
            };
            let bytes = left;
            left = &left[view.len()..];
            Some(Some((begins, view, bytes)))
        })
    }
}

/// One row.
fn row<const N: usize>(view: &View, bytes: &[u8], at: usize) -> [u128; N] {
    let mut row = [0; N];
    view.clone().read(bytes, at, &mut row);
    row
}

impl Glimpse {
    fn of(payload: &[u8]) -> Option<Glimpse> {
        match payload.split_first()? {
            (&TAG_PACKED_TRANSFERS, rows) => {
                Packed::of(rows, ROW, &TRANSFERS).map(Glimpse::Transfers)
            }
            (&TAG_PACKED_ACCOUNTS, rows) => {
                Packed::of(rows, ACCOUNT_ROW, &ACCOUNTS).map(Glimpse::Accounts)
            }
            _ => decode(payload).map(Glimpse::Whole),
        }
    }

    /// The transfers in it that name an account, each with its place among
    /// all of them, and no less than all of them move together. `None` if one
    /// is of a kind that others can depend on.
    pub(crate) fn naming(&self, id: AccountId) -> Option<(Vec<(usize, Transfer)>, u128)> {
        let is_plain = |t: &Transfer| t.flags == TransferFlags::default() && t.pending_id.is_none();
        let (mut found, mut moved) = (Vec::new(), 0_u128);
        match self {
            Glimpse::Transfers(packed) => {
                for group in packed.groups() {
                    let (before, view, bytes) = group?;
                    if [PENDING, FLAGS].iter().any(|n| view.greatest(*n) != 0) {
                        return None;
                    }
                    let most = view.greatest(AMOUNT).saturating_mul(view.rows() as u128);
                    moved = moved.saturating_add(most);
                    for at in view.rows_with(bytes, &[DEBIT, CREDIT], id.0) {
                        found.push((before + at, read_transfer(&row::<11>(&view, bytes, at))?));
                    }
                }
            }
            Glimpse::Whole(Command::CreateTransfers { transfers, .. }) => {
                for (at, t) in transfers.iter().enumerate() {
                    if !is_plain(t) {
                        return None;
                    }
                    moved = moved.saturating_add(t.amount);
                    if t.debit == id || t.credit == id {
                        found.push((at, t.clone()));
                    }
                }
            }
            Glimpse::Accounts(_) | Glimpse::Whole(_) => {}
        }
        Some((found, moved))
    }

    /// Those of the accounts it opens that are among `ids`, which are in
    /// order, each with the time at which it is opened. `None` if it is
    /// damaged.
    pub(crate) fn opening(&self, ids: &[AccountId]) -> Option<Vec<(u64, Account)>> {
        let mut found = Vec::new();
        match self {
            Glimpse::Accounts(packed) => {
                for group in packed.groups() {
                    let (before, view, bytes) = group?;
                    let from = |id: u128| ids.partition_point(|one| one.0 < id);
                    let mut next = from(view.least(IDENTIFIER));
                    if ids
                        .get(next)
                        .is_none_or(|id| id.0 > view.greatest(IDENTIFIER))
                    {
                        continue;
                    }
                    let mut rows = Vec::new();
                    view.column(bytes, IDENTIFIER, |at, id| {
                        // Mostly they only go up, and so does this.
                        if next > 0 && ids[next - 1].0 >= id {
                            next = from(id);
                        }
                        while ids.get(next).is_some_and(|one| one.0 < id) {
                            next += 1;
                        }
                        if ids.get(next).is_some_and(|one| one.0 == id) {
                            rows.push(at);
                        }
                    });
                    for at in rows {
                        let account = read_account(&row::<5>(&view, bytes, at))?;
                        found.push((packed.now + (before + at) as u64, account));
                    }
                }
            }
            Glimpse::Whole(Command::CreateAccounts { now, accounts }) => {
                let some = (*now..)
                    .zip(accounts)
                    .filter(|(_, a)| ids.binary_search(&a.id).is_ok());
                found.extend(some.map(|(now, a)| (now, a.clone())));
            }
            Glimpse::Transfers(_) | Glimpse::Whole(_) => {}
        }
        Some(found)
    }

    /// When it says that it was made.
    pub(crate) fn now(&self) -> u64 {
        match self {
            Glimpse::Transfers(Packed { now, .. })
            | Glimpse::Accounts(Packed { now, .. })
            | Glimpse::Whole(
                Command::CreateTransfers { now, .. }
                | Command::CreateAccounts { now, .. }
                | Command::Expire { now },
            ) => *now,
        }
    }

    /// How many rows it has.
    pub(crate) fn rows(&self) -> usize {
        match self {
            Glimpse::Transfers(packed) | Glimpse::Accounts(packed) => packed.count,
            Glimpse::Whole(Command::CreateTransfers { transfers, .. }) => transfers.len(),
            Glimpse::Whole(Command::CreateAccounts { accounts, .. }) => accounts.len(),
            Glimpse::Whole(Command::Expire { .. }) => 0,
        }
    }

    /// Whether it opens accounts.
    pub(crate) fn opens(&self) -> bool {
        matches!(
            self,
            Glimpse::Accounts(_) | Glimpse::Whole(Command::CreateAccounts { .. })
        )
    }

    /// Calls `with` for the identifier of every transfer in it, in order.
    pub(crate) fn identifiers(&self, mut with: impl FnMut(TransferId)) {
        match self {
            Glimpse::Transfers(packed) => {
                for (_, view, bytes) in packed.groups().flatten() {
                    view.column(bytes, IDENTIFIER, |_, id| with(TransferId(id)));
                }
            }
            Glimpse::Whole(Command::CreateTransfers { transfers, .. }) => {
                transfers.iter().map(|t| t.id).for_each(with);
            }
            Glimpse::Accounts(_) | Glimpse::Whole(_) => {}
        }
    }
}
