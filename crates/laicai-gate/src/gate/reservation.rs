//! From a proposal that was checked to a reservation, and from there to a booking or a release.

use std::collections::BTreeMap;

use laicai_book::journal::encode_plainly;
use laicai_book::{Account, Book, Command, PendingState, Transfer};
use laicai_core::{CellId, Digest, Domain, TransferId};
use laicai_flow::{Action, Actor, Circumstances, Policy};

use super::{Finding, Proposal, Route};

/// A proposal that passed every blocking check. Only [`check`](super::check) makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub(super) proposal: Proposal,
    pub(super) route: Route,
    pub(super) findings: Vec<Finding>,
    pub(super) accounts: Vec<Account>,
    pub(super) transfers: Vec<Transfer>,
}

/// A refused proposal and every reason it was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// All findings, blocking or not, so the proposer can fix them at once.
    pub findings: Vec<Finding>,
}

/// The reservation a checked proposal turned into. Only [`Checked::reserve`]
/// makes one, and only [`Reserved::reopen`] makes it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reserved {
    pub(super) proposal: Proposal,
    pub(super) route: Route,
    pub(super) legs: Vec<Transfer>,
}

/// Why an approval was turned down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Denied {
    /// The policies that said no; empty if none said yes.
    pub because: Vec<String>,
}

impl Checked {
    /// Where it goes.
    pub fn route(&self) -> Route {
        self.route
    }

    /// The non-blocking findings a reviewer should see.
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }

    /// The transfers, already pending and linked.
    pub fn transfers(&self) -> &[Transfer] {
        &self.transfers
    }

    /// The command that opens the accounts the booking needs and the cell
    /// lacks, as for a first purchase. It runs before [`Checked::reserve`]
    /// and moves nothing, whether or not the booking is approved.
    pub fn opens(&self, now: u64) -> Option<Command> {
        (!self.accounts.is_empty()).then(|| Command::CreateAccounts {
            now,
            accounts: self.accounts.clone(),
        })
    }

    /// The command that reserves the booking, and the handle to approve it by.
    /// The book can still refuse (a concurrent reservation may have used the
    /// same cash); the caller submits the command and checks the reply.
    pub fn reserve(self, now: u64) -> (Command, Reserved) {
        let command = Command::CreateTransfers {
            now,
            transfers: self.transfers.clone(),
        };
        (
            command,
            Reserved {
                proposal: self.proposal,
                route: self.route,
                legs: self.transfers,
            },
        )
    }
}

impl Reserved {
    /// Whether the book still holds this reservation: not posted, voided or
    /// lapsed.
    #[must_use]
    pub fn is_open(&self, book: &Book) -> bool {
        self.legs
            .iter()
            .any(|leg| book.pending_state(leg.id) == Some(PendingState::Open))
    }

    /// The proposal behind the reservation.
    pub fn proposal(&self) -> &Proposal {
        &self.proposal
    }

    /// Where it was routed.
    pub fn route(&self) -> Route {
        self.route
    }
}

/// Turns a reservation into posted value, if the policy lets `approver`.
/// `reviewed` is their statement that they read the findings. The default
/// policy refuses self-approval and unreviewed untrusted input (Clark and
/// Wilson, <https://doi.org/10.1109/SP.1987.10001>).
pub fn approve(
    policy: &Policy,
    reserved: &Reserved,
    approver: &Actor,
    reviewed: bool,
    now: u64,
) -> Result<Command, Denied> {
    let why = Circumstances {
        proposer: Some(reserved.proposal.by.clone()),
        steered_by_untrusted: reserved.proposal.steered_by_untrusted,
        reviewed,
    };
    let verdict = policy.decide(approver, Action::PostBooking, reserved.proposal.cell, &why);
    if !verdict.allowed {
        return Err(Denied {
            because: verdict.because,
        });
    }
    Ok(reserved.resolve(now, true))
}

impl Reserved {
    /// Releases the reservation: the reviewer said no. No value moves, so the
    /// policy is not asked. No tool of an agent leads here.
    pub fn decline(&self, now: u64) -> Command {
        self.resolve(now, false)
    }

    pub(super) fn resolve(&self, now: u64, post: bool) -> Command {
        resolve(&self.legs, now, post)
    }

    /// A digest of exactly what was reserved, to be kept with the proposal
    /// wherever that is recorded. [`Reserved::reopen`] asks for it back.
    pub fn sealed(&self) -> Digest {
        sealed(&self.legs)
    }

    /// Takes up a reservation again after a restart, from its `legs` in the
    /// book, the proposal and the digest recorded with it. `None` if the legs
    /// are not the ones reserved then: nobody should approve them now.
    pub fn reopen(
        proposal: Proposal,
        route: Route,
        legs: Vec<Transfer>,
        recorded: Digest,
    ) -> Option<Reserved> {
        (sealed(&legs) == recorded).then_some(Reserved {
            proposal,
            route,
            legs,
        })
    }
}

/// The legs of every reservation `book` still holds, by the cell and the
/// proposal they belong to.
pub fn still_open(book: &Book) -> BTreeMap<(CellId, u64), Vec<Transfer>> {
    let mut open: BTreeMap<(CellId, u64), Vec<Transfer>> = BTreeMap::new();
    for leg in book.open_reservations() {
        let low = |bits: u128| u64::try_from(bits & u128::from(u64::MAX)).ok();
        let (cell, id) = (low(leg.id.0 >> 80), low(leg.id.0 >> 16));
        if let (Some(cell), Some(id)) = (cell.and_then(|c| u32::try_from(c).ok()), id) {
            open.entry((CellId(cell), id)).or_default().push(leg);
        }
    }
    open
}

/// Lets go of legs nobody can explain. There is no way to post them: that
/// takes a [`Reserved`], and a [`Reserved`] takes a proposal.
pub fn release(legs: &[Transfer], now: u64) -> Command {
    resolve(legs, now, false)
}

fn sealed(legs: &[Transfer]) -> Digest {
    // When the book took them is the book's to say, and not part of what
    // was asked of it.
    let mut transfers = legs.to_vec();
    for leg in &mut transfers {
        leg.timestamp = 0;
    }
    Domain::ReservedLegs.hash(&encode_plainly(&Command::CreateTransfers {
        now: 0,
        transfers,
    }))
}

fn resolve(legs: &[Transfer], now: u64, post: bool) -> Command {
    let last = legs.len().saturating_sub(1);
    let transfers = legs
        .iter()
        .enumerate()
        .map(|(i, leg)| {
            // The resolving transfer names the same accounts and ledger as
            // the reservation; the book checks that they match.
            let mut t = Transfer::new(
                TransferId(leg.id.0 | (1 << 127)),
                leg.debit,
                leg.credit,
                0,
                leg.ledger,
                leg.effective,
            )
            .with_code(leg.code)
            .with_user_data(leg.user_data);
            t.pending_id = Some(leg.id);
            t.flags.post_pending = post;
            t.flags.void_pending = !post;
            t.flags.linked = i < last;
            t
        })
        .collect();
    Command::CreateTransfers { now, transfers }
}
