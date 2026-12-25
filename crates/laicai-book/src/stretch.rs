//! A stretch of history in memory, one cache line a transfer.
//!
//! A [`Transfer`] is 144 bytes and the [`Posting`] it makes 80 more, and
//! nearly all of that is said elsewhere already: an account's identifier and
//! its ledger are on the account, a movement repeats its transfer, and what
//! settles a reservation has the reservation's accounts. A busy market
//! writes three transfers for every trade and reads next to none of them
//! again, so what a trade costs is mostly how many cache lines it dirties.
//!
//! So a transfer is kept as a [`Row`] of 64 bytes that names its accounts by
//! the numbers of their rows. One that has more to say, such as a
//! reservation that lapses, has a second line for it. Whoever asks is given the whole thing, put together
//! again ([`Segment::settled_at`], [`Segment::movement`]).

use laicai_core::{AccountId, TransferId};

use crate::book::Posting;
use crate::model::{Account, Ledger, PendingState, Transfer, TransferFlags};
use crate::table::{Hash, Index, Rows};

/// A transfer nothing can change any more, and how it ended if it was a
/// reservation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settled {
    pub(crate) transfer: Transfer,
    pub(crate) state: Option<PendingState>,
}

/// What an account is called, given the number of its row.
pub(crate) trait Names {
    fn name(&self, row: u32) -> (AccountId, Ledger);
}

/// For a stretch that is to go to the disk and has its names itself.
pub(crate) struct Spelled;

impl Names for Spelled {
    fn name(&self, _: u32) -> (AccountId, Ledger) {
        unreachable!("the stretch has them spelled out")
    }
}

/// Between whom a transfer is, and in what.
#[derive(Clone, Copy, Debug)]
struct Parties {
    debit: AccountId,
    credit: AccountId,
    ledger: Ledger,
}

/// What a transfer did, and what became of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// It moved its amount at once.
    Move,
    /// It is a reservation, and this is how it stands.
    Hold(PendingState),
    /// It settled a reservation.
    Post,
    /// It let a reservation go.
    Void,
}

impl Kind {
    /// Whether it is a movement in its accounts' history.
    fn moves(self) -> bool {
        matches!(self, Kind::Move | Kind::Post)
    }

    /// Whether it ended a reservation.
    pub(crate) fn ends(self) -> bool {
        matches!(self, Kind::Post | Kind::Void)
    }
}

/// A transfer in one cache line.
#[derive(Clone, Copy, Debug)]
#[repr(align(64))]
pub(crate) struct Row {
    id: TransferId,
    /// For a movement, for its debit account and its credit account, where
    /// the movement before it is (one more than the place; zero for none).
    /// With the head each account keeps, this reads one account's past
    /// without reading everyone's. For any other transfer, the caller's
    /// reference, lower half first. If there is a second
    /// line, its place among those.
    more: [u64; 2],
    amount: u64,
    timestamp: u64,
    /// The rows of the accounts debited and credited. What ended a
    /// reservation has the reservation's, and has here the row of that
    /// twice.
    parties: [u32; 2],
    effective: u32,
    code: u16,
    kind: Kind,
    form: Form,
}

/// How a transfer is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// All of it is in its row.
    Row,
    /// The same, and it was linked to the next in its batch.
    Linked,
    /// There is a second line, and the amount and the link are there.
    Two,
}

const _: () = assert!(size_of::<Row>() == 64);

/// The second line of a transfer that does not fit in a [`Row`].
#[derive(Clone, Copy, Debug)]
#[repr(align(64))]
struct Rest {
    amount: u128,
    user_data: u128,
    /// As in [`Row::more`].
    before: [u64; 2],
    timeout: u64,
    linked: bool,
}

const _: () = assert!(size_of::<Rest>() == 64);

/// What is needed of a transfer to put it back as it was before.
pub(crate) struct Taken {
    pub(crate) kind: Kind,
    pub(crate) amount: u128,
    pub(crate) before: [u64; 2],
    /// The row of the reservation it ended.
    pub(crate) ended: Option<usize>,
    pub(crate) due: Option<(u64, TransferId)>,
}

/// A stretch of history.
#[derive(Clone, Debug, Default)]
pub(crate) struct Segment {
    rows: Rows<Row>,
    rests: Rows<Rest>,
    index: Index,
    /// No id entered in a lane is greater than this says. Ids handed out in
    /// turn are above it while new, and need not be looked for. A stretch
    /// has no lanes until it has [`FEW`] transfers: they are 16 KB, and an
    /// index as small as that is no slower.
    tops: Vec<u128>,
    /// How many of the transfers were reservations left open by the stretch
    /// before.
    pub(crate) held: usize,
    /// How many movements came before this stretch.
    pub(crate) base: u64,
    /// The movements, in order, by the rows of their transfers.
    history: Rows<u32>,
    /// The parties of every transfer spelled out, if it is to be written to
    /// the disk, which is done without the book.
    spelled: Option<Rows<Parties>>,
    /// Once nothing is added any more: the accounts that changed, in no
    /// order, and what they had become.
    pub(crate) accounts: Vec<Account>,
    /// Whether it has ended. What was open then has moved on to the next.
    pub(crate) ended: bool,
}

/// Lanes that identifiers are sorted into by their upper half. A prime, so
/// that halves that differ only far up do not share one.
const LANES: u128 = 1021;

/// Transfers a stretch has before it has lanes.
const FEW: usize = 1 << 10;

fn lane(id: TransferId) -> usize {
    usize::try_from((id.0 >> 64) % LANES).expect("it is below the count")
}

/// A row's number as it is written in other rows.
pub(crate) fn narrow(row: usize) -> u32 {
    u32::try_from(row).expect("memory ends long before")
}

pub(crate) fn wide(row: u32) -> usize {
    usize::try_from(row).expect("it has 32 bits")
}

impl Segment {
    /// What follows this one, with nothing in it yet.
    pub(crate) fn next(&self) -> Segment {
        Segment {
            index: self.index.another(self.rows.len()),
            base: self.recorded(),
            spelled: self.spelled.as_ref().map(|_| Rows::default()),
            ..Segment::default()
        }
    }

    /// Spells out the parties of every transfer from here on. There are to
    /// be none yet.
    pub(crate) fn spell(&mut self) {
        assert!(self.rows.len() == 0, "all of them are spelled or none");
        self.spelled = Some(Rows::default());
    }

    /// How many transfers it has.
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    /// How many movements there were once it ended, or are by now.
    pub(crate) fn recorded(&self) -> u64 {
        self.base + self.moved() as u64
    }

    /// How many movements it has.
    pub(crate) fn moved(&self) -> usize {
        self.history.len()
    }

    pub(crate) fn hash(&self, id: TransferId) -> Hash {
        self.index.hash(id.0)
    }

    pub(crate) fn place(&self, id: TransferId) -> Option<usize> {
        self.find(self.hash(id), id)
    }

    /// The row of the transfer with this id, whose hash is this.
    pub(crate) fn find(&self, hash: Hash, id: TransferId) -> Option<usize> {
        if self.tops.get(lane(id)).is_some_and(|top| id.0 > *top) {
            return None;
        }
        self.index.find(hash, |at| self.rows[at].id == id)
    }

    /// Enters a transfer that is not in it. `parties` are the rows of its
    /// accounts, or twice that of the reservation it ends; `before` is what
    /// [`Row::more`] says of a movement.
    pub(crate) fn enter(
        &mut self,
        hash: Hash,
        transfer: &Transfer,
        kind: Kind,
        parties: [u32; 2],
        before: [u64; 2],
    ) {
        let id = transfer.id;
        let at = self.rows.len();
        if at == FEW && self.tops.is_empty() {
            self.tops = vec![0; usize::try_from(LANES).expect("it is small")];
            for row in 0..at {
                self.top(self.rows[row].id);
            }
        }
        self.top(id);
        if kind.moves() {
            self.history.push(narrow(at));
        }
        if let Some(spelled) = &mut self.spelled {
            spelled.push(Parties {
                debit: transfer.debit,
                credit: transfer.credit,
                ledger: transfer.ledger,
            });
        }
        let amount = u64::try_from(transfer.amount).ok();
        let fits = transfer.timeout == 0 && !(kind.moves() && transfer.user_data != 0);
        let mut row = Row {
            id,
            more: if kind.moves() {
                before
            } else {
                halves(transfer.user_data)
            },
            amount: amount.unwrap_or(0),
            timestamp: transfer.timestamp,
            parties,
            effective: transfer.effective,
            code: transfer.code,
            kind,
            form: if transfer.flags.linked {
                Form::Linked
            } else {
                Form::Row
            },
        };
        if amount.is_none() || !fits {
            let rest = Rest {
                amount: transfer.amount,
                user_data: transfer.user_data,
                before,
                timeout: transfer.timeout,
                linked: transfer.flags.linked,
            };
            row.form = Form::Two;
            row.more = [self.rests.push(rest) as u64, 0];
        }
        self.rows.push(row);
        self.index.insert(hash, at);
    }

    /// Takes over a reservation that is still open.
    pub(crate) fn hold(&mut self, t: &Transfer, parties: [u32; 2]) {
        self.held += 1;
        let open = Kind::Hold(PendingState::Open);
        self.enter(self.hash(t.id), t, open, parties, [0; 2]);
    }

    /// Notes that this id has been entered, if that is noted.
    fn top(&mut self, id: TransferId) {
        if let Some(top) = self.tops.get_mut(lane(id)) {
            *top = (*top).max(id.0);
        }
    }

    /// Takes the last one out again.
    pub(crate) fn take_back(&mut self) -> Taken {
        let at = self.rows.len() - 1;
        let row = self.rows[at];
        let taken = Taken {
            kind: row.kind,
            amount: self.amount(at),
            before: self.before(&row),
            ended: row.kind.ends().then(|| wide(row.parties[0])),
            due: self.due(at),
        };
        if row.kind.moves() {
            self.history.pop();
        }
        if row.form == Form::Two {
            self.rests.pop();
        }
        if let Some(spelled) = &mut self.spelled {
            spelled.pop();
        }
        self.rows.pop();
        self.index.remove(self.hash(row.id), at);
        taken
    }

    fn rest(&self, row: &Row) -> Option<&Rest> {
        (row.form == Form::Two).then(|| {
            let at = usize::try_from(row.more[0]).expect("it is a place in memory");
            &self.rests[at]
        })
    }

    fn before(&self, row: &Row) -> [u64; 2] {
        self.rest(row).map_or(row.more, |rest| rest.before)
    }

    /// The rows of the accounts a transfer is between.
    fn parties(&self, row: &Row) -> [u32; 2] {
        if row.kind.ends() {
            self.rows[wide(row.parties[0])].parties
        } else {
            row.parties
        }
    }

    pub(crate) fn kind(&self, at: usize) -> Kind {
        self.rows[at].kind
    }

    /// Says how a reservation stands from now on.
    pub(crate) fn stands(&mut self, at: usize, state: PendingState) {
        self.rows[at].kind = Kind::Hold(state);
    }

    pub(crate) fn amount(&self, at: usize) -> u128 {
        let row = &self.rows[at];
        self.rest(row).map_or(row.amount.into(), |rest| rest.amount)
    }

    /// The accounts a transfer is between, in a stretch that is to go to the
    /// disk.
    pub(crate) fn between(&self, at: usize) -> [AccountId; 2] {
        let Parties { debit, credit, .. } = self.spelled(at, &Spelled);
        [debit, credit]
    }

    fn spelled(&self, at: usize, names: &impl Names) -> Parties {
        if let Some(spelled) = &self.spelled {
            return spelled[at];
        }
        let [(debit, ledger), (credit, _)] = self.parties_at(at).map(|row| names.name(row));
        Parties {
            debit,
            credit,
            ledger,
        }
    }

    pub(crate) fn parties_at(&self, at: usize) -> [u32; 2] {
        self.parties(&self.rows[at])
    }

    /// When a reservation lapses, if it is one that does.
    pub(crate) fn due(&self, at: usize) -> Option<(u64, TransferId)> {
        let row = &self.rows[at];
        lapses(row.id, row.timestamp, self.rest(row)?.timeout)
    }

    /// A transfer as it was entered, and how it stands.
    pub(crate) fn settled_at(&self, at: usize, names: &impl Names) -> Settled {
        let row = &self.rows[at];
        let state = match row.kind {
            Kind::Hold(state) => Some(state),
            _ => None,
        };
        let Parties {
            debit,
            credit,
            ledger,
        } = self.spelled(at, names);
        let rest = self.rest(row).copied().unwrap_or(Rest {
            amount: row.amount.into(),
            user_data: if row.kind.moves() {
                0
            } else {
                u128::from(row.more[1]) << 64 | u128::from(row.more[0])
            },
            before: [0; 2],
            timeout: 0,
            linked: row.form == Form::Linked,
        });
        let ends = row.kind.ends().then(|| self.rows[wide(row.parties[0])].id);
        let transfer = Transfer {
            id: row.id,
            debit,
            credit,
            amount: rest.amount,
            pending_id: ends,
            ledger,
            code: row.code,
            flags: TransferFlags {
                linked: rest.linked,
                pending: state.is_some(),
                post_pending: row.kind == Kind::Post,
                void_pending: row.kind == Kind::Void,
            },
            timeout: rest.timeout,
            effective: row.effective,
            user_data: rest.user_data,
            timestamp: row.timestamp,
        };
        Settled { transfer, state }
    }

    /// The row of the transfer that made the movement that many after its
    /// first.
    pub(crate) fn mover(&self, at: usize) -> usize {
        wide(self.history[at])
    }

    /// The movement the transfer in this row made, and one more than the
    /// place of the one before it for its debit account and its credit
    /// account.
    pub(crate) fn movement(&self, at: usize, names: &impl Names) -> (Posting, [u64; 2]) {
        let row = &self.rows[at];
        let Parties { debit, credit, .. } = self.spelled(at, names);
        let posting = Posting {
            transfer: row.id,
            debit,
            credit,
            amount: self.amount(at),
            effective: row.effective,
            timestamp: row.timestamp,
        };
        (posting, self.before(row))
    }

    /// Its movements, in order.
    pub(crate) fn postings<'a>(
        &'a self,
        names: &'a impl Names,
    ) -> impl ExactSizeIterator<Item = Posting> {
        (0..self.moved()).map(|at| self.movement(self.mover(at), names).0)
    }

    /// Its transfers, in the order they came.
    pub(crate) fn settled<'a>(&'a self, names: &'a impl Names) -> impl Iterator<Item = Settled> {
        let moved_on = |at: &usize| self.ended && self.is_open(*at);
        let still = (0..self.len()).filter(move |at| !moved_on(at));
        still.map(|at| self.settled_at(at, names))
    }

    fn is_open(&self, at: usize) -> bool {
        self.kind(at) == Kind::Hold(PendingState::Open)
    }

    /// The reservations still open, with the rows of their accounts, in the
    /// order they came.
    pub(crate) fn open<'a>(
        &'a self,
        names: &'a impl Names,
    ) -> impl Iterator<Item = (Transfer, [u32; 2])> {
        let open = (0..self.len()).filter(|at| self.is_open(*at));
        open.map(|at| (self.settled_at(at, names).transfer, self.rows[at].parties))
    }
}

/// When a reservation lapses, if it does.
pub(crate) fn due(t: &Transfer) -> Option<(u64, TransferId)> {
    lapses(t.id, t.timestamp, t.timeout)
}

fn lapses(id: TransferId, from: u64, timeout: u64) -> Option<(u64, TransferId)> {
    (timeout > 0).then(|| (from.saturating_add(timeout), id))
}

fn halves(wide: u128) -> [u64; 2] {
    let half = |n| u64::try_from(n & u128::from(u64::MAX)).expect("it is one half");
    [half(wide), half(wide >> 64)]
}
