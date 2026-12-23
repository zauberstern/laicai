//! Picking up where the last run stopped.
//!
//! Two files outlive the process: the journal, which is the book, and the
//! archive, which is the log. Neither is enough for the review queue. The
//! book knows what money is held and nothing of who asked for it; the log
//! knows who asked and nothing of what has lapsed since. So a proposal is
//! logged when it is reserved, with a digest of the legs it reserved, and
//! on the way up the two are put together: what the book still holds and
//! the log can explain waits for a person again, as it did before. What
//! only the book knows is shown as well, and can only be let go.
//!
//! The journal also outlives the office file it was opened from. A client
//! added to that file is opened in the book the next time it starts. A
//! client whose opening changed is refused, because the journal has
//! already said what they opened with and the book was built on it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use laicai_book::{Account, Command, PagedBook, Transfer};
use laicai_core::{AccountId, CellId, CustodianId, Digest, Domain, TransferId};
use laicai_flow::Actor;
use laicai_gate::{self as gate, Proposal, Reserved, Route};
use laicai_seal::archive::{self, Frame};
use serde_json::{Value, json};

use super::{Gateway, Held, Waiting};
use crate::World;

/// The kind of log entry a reservation leaves.
const PROPOSED: &[u8] = b"proposed";

/// Transfers below this were made by an office opening. A proposal's
/// carry its cell above this bit.
const PROPOSALS_FROM: u128 = 1 << 80;

impl Gateway {
    /// Logs what was proposed, by whom, and a digest of what it reserved.
    /// The head is signed with the answer that follows.
    pub(super) fn log_proposal(&mut self, id: u64, reserved: &Reserved, brief: &Value) {
        let event = json!({
            "event": "proposed", "agent": self.session.grant.agent,
            "cell": self.session.grant.cell.0, "reservation": id,
            "custodian": reserved.proposal().at.0, "brief": brief,
            "legs": reserved.sealed().to_hex(), "at": self.now,
        });
        self.note(self.session.grant.cell, PROPOSED, &event);
    }

    /// Finds the proposals in an archive that has just been audited.
    pub(super) fn recall(&mut self, bytes: &[u8]) {
        let entries = archive::frames(bytes)
            .flatten()
            .filter_map(|(_, frame)| match frame {
                Frame::Entry { key, payload } => Some((key, payload)),
                Frame::Head { .. } => None,
            });
        for (index, (key, payload)) in (0u64..).zip(entries) {
            // The entry's key says what kind of thing it is, so an answer
            // that merely looks like a proposal is not taken for one.
            let proposed = |event: &Value| {
                let cell = event["cell"].as_u64().and_then(|c| u32::try_from(c).ok())?;
                let id = event["reservation"].as_u64()?;
                let expected = Domain::Receipt.hash_parts(&[
                    &cell.to_le_bytes(),
                    PROPOSED,
                    &index.to_le_bytes(),
                ]);
                (key == expected).then_some((CellId(cell), id))
            };
            // Cheaper than parsing every answer ever given.
            if memchr::memmem::find(payload, br#""event":"proposed""#).is_some()
                && let Ok(event) = serde_json::from_slice::<Value>(payload)
                && let Some(place) = proposed(&event)
            {
                self.recalled.insert(place, event);
            }
        }
    }

    /// Rebuilds the book from what a journal recorded, opens in it whatever
    /// `setup` has and the journal does not, and puts every reservation
    /// still open back before a person. Returns the commands the journal
    /// lacks, in order; with nothing recorded, that is all of `setup`.
    ///
    /// # Errors
    ///
    /// The journal and `setup` tell different stories about a client.
    pub fn resume_book(
        &mut self,
        setup: &[Command],
        recorded: &[Command],
    ) -> Result<Vec<Command>, String> {
        let lacking = self.world.resume(setup, recorded)?;
        self.reopen();
        Ok(lacking)
    }

    /// Opens in the book, which is what the journal made it, whatever `setup`
    /// has and it does not, and puts every reservation still open back before
    /// a person. Returns the commands the journal lacks, in order.
    ///
    /// # Errors
    ///
    /// The book and `setup` tell different stories about a client.
    pub fn open_office(&mut self, setup: &[Command]) -> Result<Vec<Command>, String> {
        let lacking = self.world.open_office(setup)?;
        self.reopen();
        Ok(lacking)
    }

    /// Puts every reservation the book still holds back in the queue.
    fn reopen(&mut self) {
        let mut recalled = std::mem::take(&mut self.recalled);
        for ((cell, id), legs) in gate::still_open(self.world.book.memory()) {
            let explained = recalled.remove(&(cell, id)).and_then(|event| {
                let reserved = self.explain(cell, id, &event, legs.clone())?;
                Some(Waiting {
                    held: Held::Known(Box::new(reserved)),
                    brief: event["brief"].clone(),
                })
            });
            let waiting = explained.unwrap_or_else(|| Waiting {
                brief: json!({
                    "reservation": id, "legs": legs.len(), "route": "review",
                    "findings": ["the log does not say who proposed this or why; it can only be declined"],
                }),
                held: Held::Unexplained(legs),
            });
            self.reserved.entry(cell).or_default().insert(id, waiting);
        }
    }

    /// The reservation `event` describes, if `legs` are the ones it made.
    fn explain(
        &self,
        cell: CellId,
        id: u64,
        event: &Value,
        legs: Vec<Transfer>,
    ) -> Option<Reserved> {
        let brief = &event["brief"];
        let proposal = Proposal {
            id,
            cell,
            at: CustodianId(u16::try_from(event["custodian"].as_u64()?).ok()?),
            by: Actor::Agent {
                id: event["agent"].as_str()?.to_owned(),
                cell,
            },
            reading: self.event(&brief["reading"]).ok()?,
            second_reading: None,
            steered_by_untrusted: brief["shaped_by_untrusted_text"].as_bool()?,
            doubts: Vec::new(),
        };
        let route = match brief["route"].as_str()? {
            "routine" => Route::Routine,
            _ => Route::Review,
        };
        let recorded = event["legs"].as_str().and_then(Digest::from_hex)?;
        Reserved::reopen(proposal, route, legs, recorded)
    }
}

impl World {
    /// Puts in place of this office's book the one `recorded` rebuilds, with
    /// whatever `setup` has and the journal does not opened in it, and
    /// returns that; see [`Gateway::resume_book`]. For anyone who reads a
    /// journal without serving from it.
    ///
    /// # Errors
    ///
    /// The journal and `setup` tell different stories about a client.
    pub fn resume(
        &mut self,
        setup: &[Command],
        recorded: &[Command],
    ) -> Result<Vec<Command>, String> {
        self.book = PagedBook::default();
        for command in recorded {
            self.book.execute(command).map_err(|e| e.to_string())?;
        }
        self.open_office(setup)
    }

    /// Opens in the book whatever `setup` has and it does not, and returns
    /// that; see [`Gateway::open_office`].
    ///
    /// What was opened before is read off the book and not the journal,
    /// whose beginning is not read when there is a checkpoint.
    ///
    /// # Errors
    ///
    /// The book and `setup` tell different stories about a client.
    pub fn open_office(&mut self, setup: &[Command]) -> Result<Vec<Command>, String> {
        let mut before = Openings::of(&self.book)?;
        let mut renamed = BTreeMap::new();
        let mut next = before.highest;
        let mut lacking = Vec::new();
        for command in setup {
            let cell = cell_of(command)?;
            match before.next(cell, command) {
                Next::Same(done) => renamed.extend(ids(command).zip(done)),
                Next::Different => {
                    return Err(format!(
                        "client {} opened differently when this journal was begun; the journal \
                         is the book, so what changed since belongs in it as a booking",
                        cell.0
                    ));
                }
                Next::Nothing => {
                    let mut command = command.clone();
                    let now = self.book.memory().clock();
                    match &mut command {
                        Command::CreateTransfers { now: at, transfers } => {
                            *at = now;
                            for transfer in transfers {
                                next += 1;
                                renamed.insert(transfer.id, TransferId(next));
                                transfer.id = TransferId(next);
                            }
                        }
                        Command::CreateAccounts { now: at, .. } | Command::Expire { now: at } => {
                            *at = now;
                        }
                    }
                    let reply = self.book.execute(&command).map_err(|e| e.to_string())?;
                    if !reply.account_errors.is_empty() || !reply.transfer_errors.is_empty() {
                        return Err(format!(
                            "the book refused to open client {}: {:?} {:?}",
                            cell.0, reply.account_errors, reply.transfer_errors
                        ));
                    }
                    lacking.push(command);
                }
            }
        }
        if let Some(cell) = before.unread() {
            return Err(format!(
                "this journal opens more for client {} than the office does; is it another \
                 office's?",
                cell.0
            ));
        }
        self.annotations = std::mem::take(&mut self.annotations)
            .into_iter()
            .map(|(id, said)| (renamed.get(&id).copied().unwrap_or(id), said))
            .collect();
        Ok(lacking)
    }
}

/// What the book was opened with, client by client, in order.
struct Openings {
    accounts: BTreeMap<CellId, VecDeque<Account>>,
    transfers: BTreeMap<CellId, VecDeque<Transfer>>,
    /// The highest transfer id an opening used.
    highest: u128,
}

/// What the book has where an office's next opening command would be.
enum Next {
    /// The same, with transfers of these ids.
    Same(Vec<TransferId>),
    /// Something else, or only a part.
    Different,
    /// Nothing.
    Nothing,
}

impl Openings {
    /// Nothing an agent or a reviewer does creates an account, or a transfer
    /// with so low an id.
    fn of(book: &PagedBook) -> Result<Openings, String> {
        let mut accounts: BTreeMap<CellId, Vec<Account>> = BTreeMap::new();
        for account in book.memory().accounts() {
            let of = accounts.entry(account.cell).or_default();
            of.push(account.clone());
        }
        let in_order = |(cell, mut of): (CellId, Vec<Account>)| {
            of.sort_unstable_by_key(|a| a.timestamp);
            (cell, of.into())
        };
        let mut openings = Openings {
            accounts: accounts.into_iter().map(in_order).collect(),
            transfers: BTreeMap::new(),
            highest: 0,
        };
        let transfers = book.transfers_below(TransferId(PROPOSALS_FROM));
        for transfer in transfers.map_err(|e| e.to_string())? {
            openings.highest = transfer.id.0;
            let cell = owner(transfer.debit);
            openings
                .transfers
                .entry(cell)
                .or_default()
                .push_back(transfer);
        }
        Ok(openings)
    }

    fn next(&mut self, cell: CellId, command: &Command) -> Next {
        match command {
            Command::CreateAccounts { accounts, .. } => {
                let same = |a: &Account, b: &Account| {
                    (a.id, a.cell, a.ledger, a.code, a.flags)
                        == (b.id, b.cell, b.ledger, b.code, b.flags)
                };
                take(self.accounts.entry(cell).or_default(), accounts, same)
                    .map_or_else(|other| other, |_| Next::Same(Vec::new()))
            }
            Command::CreateTransfers { transfers, .. } => {
                let same = |a: &Transfer, b: &Transfer| plain(a) == plain(b);
                take(self.transfers.entry(cell).or_default(), transfers, same).map_or_else(
                    |other| other,
                    |done| Next::Same(done.iter().map(|t| t.id).collect()),
                )
            }
            Command::Expire { .. } => Next::Nothing,
        }
    }

    fn unread(&self) -> Option<CellId> {
        let accounts = self.accounts.iter().filter(|(_, left)| !left.is_empty());
        let transfers = self.transfers.iter().filter(|(_, left)| !left.is_empty());
        let cells = accounts.map(|(cell, _)| cell);
        cells.chain(transfers.map(|(cell, _)| cell)).min().copied()
    }
}

/// Takes off the front of `there` what `meant` says, if it is there.
fn take<T>(
    there: &mut VecDeque<T>,
    meant: &[T],
    same: impl Fn(&T, &T) -> bool,
) -> Result<Vec<T>, Next> {
    if there.is_empty() {
        return Err(Next::Nothing);
    }
    if there.len() < meant.len() || !there.iter().zip(meant).all(|(a, b)| same(a, b)) {
        return Err(Next::Different);
    }
    Ok(there.drain(..meant.len()).collect())
}

/// The client an account belongs to, by its number.
fn owner(account: AccountId) -> CellId {
    CellId(u32::try_from(account.0 >> 96).unwrap_or_default())
}

fn ids(command: &Command) -> impl Iterator<Item = TransferId> {
    let transfers = match command {
        Command::CreateTransfers { transfers, .. } => &transfers[..],
        _ => &[],
    };
    transfers.iter().map(|t| t.id)
}

/// The one client an opening command is about.
fn cell_of(command: &Command) -> Result<CellId, String> {
    let cells: BTreeSet<CellId> = match command {
        Command::CreateAccounts { accounts, .. } => accounts.iter().map(|a| a.cell).collect(),
        Command::CreateTransfers { transfers, .. } => transfers
            .iter()
            .flat_map(|t| [owner(t.debit), owner(t.credit)])
            .collect(),
        Command::Expire { .. } => BTreeSet::new(),
    };
    match cells.first() {
        Some(cell) if cells.len() == 1 => Ok(*cell),
        _ => Err("an opening command is about exactly one client".into()),
    }
}

/// A transfer without the two things that depend on what else was in the
/// file: its number, and when the book took it.
fn plain(transfer: &Transfer) -> Transfer {
    Transfer {
        id: TransferId(0),
        timestamp: 0,
        ..transfer.clone()
    }
}
