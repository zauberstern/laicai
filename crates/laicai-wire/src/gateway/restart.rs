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

use laicai_book::{Account, Book, Command, Ledger, PagedBook, Transfer, code};
use laicai_core::{AccountId, CellId, CustodianId, Digest, Domain, TransferId};
use laicai_flow::Actor;
use laicai_gate::{self as gate, Proposal, Reserved, Route, chart};
use laicai_seal::archive::{self, Frame};
use serde_json::{Value, json};

use super::inbox::Filings;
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
        self.asked(self.session.grant.cell, id, brief);
        self.record(self.session.grant.cell, PROPOSED, &event);
    }

    /// Finds the proposals in an archive that has just been audited, and
    /// the agents that heard from another vendor's server.
    pub(super) fn recall(&mut self, bytes: &[u8]) {
        let entries = archive::frames(bytes)
            .flatten()
            .filter_map(|(_, frame)| match frame {
                Frame::Entry { key, payload } => Some((key, payload)),
                Frame::Head { .. } => None,
            });
        let mut filings = Filings::default();
        for (index, (key, payload)) in (0u64..).zip(entries) {
            // The entry's key says what kind of thing it is, so an answer
            // that merely looks like a proposal is not taken for one.
            let ours = |event: &Value, kind: &[u8]| {
                let cell = event["cell"].as_u64().and_then(|c| u32::try_from(c).ok())?;
                let expected =
                    Domain::Receipt.hash_parts(&[&cell.to_le_bytes(), kind, &index.to_le_bytes()]);
                (key == expected).then_some(CellId(cell))
            };
            // Only a question put to such a server has the number of a call.
            if memchr::memmem::find(payload, br#""event":"asked""#).is_some()
                && let Ok(event) = serde_json::from_slice::<Value>(payload)
                && event["call"].is_u64()
                && ours(&event, b"asked").is_some()
                && let Some(agent) = event["agent"].as_str()
            {
                self.told_outside.insert(agent.to_owned());
            }
            if memchr::memmem::find(payload, br#""event":"sent""#).is_some()
                && let Ok(event) = serde_json::from_slice::<Value>(payload)
                && let Some(cell) = ours(&event, b"sent")
            {
                self.sent.recall(cell, &event);
            }
            if memchr::memmem::find(payload, br#""event":"received""#).is_some()
                && let Ok(event) = serde_json::from_slice::<Value>(payload)
                && ours(&event, super::inbox::RECEIVED).is_some()
            {
                self.recall_file(&event);
            }
            if memchr::memmem::find(payload, br#""event":"prices""#).is_some()
                && let Ok(event) = serde_json::from_slice::<Value>(payload)
                && ours(&event, super::inbox::PRICES).is_some()
            {
                self.recall_prices(&event);
            }
            if memchr::memmem::find(payload, br#""event":"filings""#).is_some()
                && let Ok(event) = serde_json::from_slice::<Value>(payload)
                && ours(&event, super::inbox::FILINGS).is_some()
            {
                self.recall_filings(&event, &mut filings);
            }
            // Who approved first, where it takes two. A proposal made
            // later under the same number starts with nobody.
            if memchr::memmem::find(payload, br#""event":"decision""#).is_some()
                && let Ok(event) = serde_json::from_slice::<Value>(payload)
                && let Some(cell) = ours(&event, super::DECISION)
                && let Some(id) = event["reservation"].as_u64()
            {
                match (event["decision"].as_str(), event["by"].as_str()) {
                    (Some(super::FIRST_OF_TWO), Some(by)) => {
                        let first = super::First {
                            by: by.to_owned(),
                            saw: event.get("completes").cloned(),
                        };
                        self.firsts.insert((cell, id), first);
                    }
                    (Some("posted" | "declined"), _) => {
                        self.firsts.remove(&(cell, id));
                    }
                    _ => {}
                }
            }
            // Cheaper than parsing every answer ever given.
            if memchr::memmem::find(payload, br#""event":"proposed""#).is_some()
                && let Ok(event) = serde_json::from_slice::<Value>(payload)
                && let Some(cell) = ours(&event, PROPOSED)
                && let Some(id) = event["reservation"].as_u64()
            {
                if let Some(mark) = event["brief"]["bank_movement"]
                    .as_str()
                    .and_then(Digest::from_hex)
                {
                    self.proposed_of(mark, id);
                }
                self.firsts.remove(&(cell, id));
                self.asked(cell, id, &event["brief"]);
                self.recalled.insert((cell, id), event);
            }
        }
        self.filings_stand(filings);
    }

    /// Rebuilds the book from what a journal recorded, opens in it whatever
    /// `setup` has and the journal does not, and puts every reservation
    /// still open back before a person. Returns the commands the journal
    /// lacks, in order; with nothing recorded, that is all of `setup`.
    ///
    /// What the office file says happened, happened. If the money for it is
    /// held for proposals of that client, they give way, the latest first.
    /// Set the time first, so that those past their deadline are gone.
    ///
    /// # Errors
    ///
    /// The journal and `setup` tell different stories about a client.
    pub fn resume_book(
        &mut self,
        setup: &[Command],
        recorded: &[Command],
    ) -> Result<Vec<Command>, String> {
        let opened = self.world.resume(setup, recorded, self.now)?;
        Ok(self.take_up(opened))
    }

    /// Opens in the book, which is what the journal made it, whatever `setup`
    /// has and it does not, and puts every reservation still open back before
    /// a person. Returns the commands the journal lacks, in order.
    ///
    /// # Errors
    ///
    /// The book and `setup` tell different stories about a client.
    pub fn open_office(&mut self, setup: &[Command]) -> Result<Vec<Command>, String> {
        let opened = self.world.open_office(setup, self.now)?;
        Ok(self.take_up(opened))
    }

    /// Logs what gave way and puts the rest back in the queue.
    fn take_up(&mut self, opened: Opened) -> Vec<Command> {
        for (cell, id) in opened.gave_way {
            let event = json!({
                "event": "gave way", "cell": cell.0, "reservation": id, "at": self.now,
                "reason": "the office file has a line that needs the money",
            });
            self.record(cell, b"gave way", &event);
        }
        self.reopen();
        opened.lacking
    }

    /// Puts every reservation the book still holds back in the queue.
    fn reopen(&mut self) {
        let mut recalled = std::mem::take(&mut self.recalled);
        for ((cell, id), legs) in gate::still_open(self.world.book.memory()) {
            let explained = recalled.remove(&(cell, id)).and_then(|event| {
                let reserved = self.explain(cell, id, &event, legs.clone())?;
                Some(Waiting {
                    first: self.firsts.remove(&(cell, id)),
                    ..Waiting::new(Held::Known(Box::new(reserved)), event["brief"].clone())
                })
            });
            let waiting = explained.unwrap_or_else(|| {
                let brief = json!({
                    "reservation": id, "legs": legs.len(), "route": "review",
                    "findings": ["the log does not say who proposed this or why; it can only be declined"],
                });
                Waiting::new(Held::Unexplained(legs), brief)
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

/// What a book lacked of its office when it was read back.
#[derive(Debug)]
pub struct Opened {
    /// The commands that opened it, in order. The journal lacks them.
    pub lacking: Vec<Command>,
    /// The proposals that gave way to them.
    pub gave_way: Vec<(CellId, u64)>,
}

impl World {
    /// Puts in place of this office's book the one `recorded` rebuilds, with
    /// whatever `setup` has and the journal does not opened in it at `now`.
    /// See [`Gateway::resume_book`]; this is for anyone who reads a journal
    /// without serving from it.
    ///
    /// # Errors
    ///
    /// The journal and `setup` tell different stories about a client.
    pub fn resume(
        &mut self,
        setup: &[Command],
        recorded: &[Command],
        now: u64,
    ) -> Result<Opened, String> {
        self.book = PagedBook::default();
        for command in recorded {
            self.book.execute(command).map_err(|e| e.to_string())?;
        }
        self.open_office(setup, now)
    }

    /// Opens in the book whatever `setup` has and it does not, at `now`, and
    /// returns that; see [`Gateway::open_office`].
    ///
    /// What was opened before is read off the book and not the journal,
    /// whose beginning is not read when there is a checkpoint.
    ///
    /// # Errors
    ///
    /// The book and `setup` tell different stories about a client.
    pub fn open_office(&mut self, setup: &[Command], now: u64) -> Result<Opened, String> {
        let mut before = Openings::of(&self.book, setup)?;
        let mut renamed = BTreeMap::new();
        let mut next = before.highest;
        let mut lacking = Vec::new();
        let mut gave_way = Vec::new();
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
                    if let Command::CreateTransfers { transfers, .. } = &mut command {
                        for transfer in transfers {
                            next += 1;
                            renamed.insert(transfer.id, TransferId(next));
                            transfer.id = TransferId(next);
                        }
                    }
                    let (booked, gone) = make_room(&mut self.book, cell, command, now)?;
                    lacking.extend(booked);
                    gave_way.extend(gone.into_iter().map(|id| (cell, id)));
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
        Ok(Opened { lacking, gave_way })
    }
}

/// Books `command`, which the office file has for `cell`, letting go of
/// proposals if it takes that. Returns what was booked, in order, and the
/// proposals that went.
fn make_room(
    book: &mut PagedBook,
    cell: CellId,
    mut command: Command,
    now: u64,
) -> Result<(Vec<Command>, Vec<u64>), String> {
    let (mut done, mut gone) = (Vec::new(), Vec::new());
    loop {
        let clock = book.memory().clock();
        match &mut command {
            Command::CreateAccounts { now, .. }
            | Command::CreateTransfers { now, .. }
            | Command::Expire { now } => *now = clock,
        }
        let reply = book.execute(&command).map_err(|e| e.to_string())?;
        if reply.account_errors.is_empty() && reply.transfer_errors.is_empty() {
            done.push(command);
            return Ok((done, gone));
        }
        // A refused command moves the clock all the same.
        let clock = book.memory().clock();
        let room = if now > clock {
            Command::Expire { now }
        } else if let Some((id, legs)) = in_the_way(book.memory(), cell, &command) {
            gone.push(id);
            gate::release(&legs, clock)
        } else {
            return Err(format!(
                "the book refused to open client {}: {:?} {:?}",
                cell.0, reply.account_errors, reply.transfer_errors
            ));
        };
        let reply = book.execute(&room).map_err(|e| e.to_string())?;
        if !reply.transfer_errors.is_empty() {
            return Err(format!(
                "the book refused to let go: {:?}",
                reply.transfer_errors
            ));
        }
        done.push(room);
    }
}

/// Of the proposals of `cell` that hold money in an account `command` pays
/// from, the one reserved last. The book's own order decides, and not the
/// number, which is the agent's to choose.
fn in_the_way(book: &Book, cell: CellId, command: &Command) -> Option<(u64, Vec<Transfer>)> {
    let Command::CreateTransfers { transfers, .. } = command else {
        return None;
    };
    let from: BTreeSet<AccountId> = transfers.iter().map(|t| t.debit).collect();
    gate::still_open(book)
        .into_iter()
        .filter(|((whose, _), legs)| {
            *whose == cell && legs.iter().any(|leg| from.contains(&leg.debit))
        })
        .max_by_key(|(_, legs)| legs.iter().map(|leg| leg.timestamp).max())
        .map(|((_, id), legs)| (id, legs))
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
    /// Nothing an agent or a reviewer does creates a transfer with so low
    /// an id, or an account, but for one case: a first purchase of a
    /// security opens the accounts that hold it. Those are bookings and
    /// not openings, and are left out here.
    ///
    /// The book tells them apart. An office opens a security with
    /// transfers of its cost and its units, and no purchase has so low an
    /// id. An opening that a crash cut short has its accounts and not yet
    /// a transfer; `setup` names those, and nothing has moved through them.
    /// So accounts of a security without an opening transfer are left out
    /// if anything has moved through them or `setup` does not name them,
    /// and the office file cannot later claim a bought holding as an
    /// opening of its own.
    fn of(book: &PagedBook, setup: &[Command]) -> Result<Openings, String> {
        let named: BTreeSet<AccountId> = setup
            .iter()
            .filter_map(|command| match command {
                Command::CreateAccounts { accounts, .. } => Some(accounts),
                _ => None,
            })
            .flatten()
            .map(|a| a.id)
            .collect();
        let mut openings = Openings {
            accounts: BTreeMap::new(),
            transfers: BTreeMap::new(),
            highest: 0,
        };
        // The securities each client was opened with.
        let mut opened: BTreeSet<(CellId, Ledger)> = BTreeSet::new();
        let transfers = book.transfers_below(TransferId(PROPOSALS_FROM));
        for transfer in transfers.map_err(|e| e.to_string())? {
            openings.highest = transfer.id.0;
            let cell = owner(transfer.debit);
            for side in [transfer.debit, transfer.credit] {
                if let Some(shares) = book.memory().account(side).and_then(bought) {
                    opened.insert((cell, shares));
                }
            }
            openings
                .transfers
                .entry(cell)
                .or_default()
                .push_back(transfer);
        }
        let used = |a: &Account| {
            a.debits_pending + a.debits_posted + a.credits_pending + a.credits_posted > 0
        };
        let traded: BTreeSet<(CellId, Ledger)> = book
            .memory()
            .accounts()
            .filter(|a| used(a))
            .filter_map(|a| Some((a.cell, bought(a)?)))
            .filter(|security| !opened.contains(security))
            .collect();
        let mut accounts: BTreeMap<CellId, Vec<Account>> = BTreeMap::new();
        for account in book.memory().accounts() {
            if let Some(shares) = bought(account)
                && !opened.contains(&(account.cell, shares))
                && (traded.contains(&(account.cell, shares)) || !named.contains(&account.id))
            {
                continue;
            }
            let of = accounts.entry(account.cell).or_default();
            of.push(account.clone());
        }
        let in_order = |(cell, mut of): (CellId, Vec<Account>)| {
            of.sort_unstable_by_key(|a| a.timestamp);
            (cell, of.into())
        };
        openings.accounts = accounts.into_iter().map(in_order).collect();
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

/// The security an account is for, if it is one of those a first purchase
/// opens: its units, where they came from, what they cost, and what they
/// paid and had withheld.
fn bought(account: &Account) -> Option<Ledger> {
    let named = chart::sub_of(account.id);
    match account.code {
        code::POSITION | code::EXTERNAL => account.ledger.as_instrument().map(|_| account.ledger),
        code::COST_BASIS | code::INCOME | code::TAX_WITHHELD if named.0 != 0 => {
            Some(Ledger::instrument(named))
        }
        _ => None,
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
