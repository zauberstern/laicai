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

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::{Book, Command, Transfer};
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

    /// Finds the proposals in an archive that has just been audited, and
    /// the agents that heard from another vendor's server.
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
            // Cheaper than parsing every answer ever given.
            if memchr::memmem::find(payload, br#""event":"proposed""#).is_some()
                && let Ok(event) = serde_json::from_slice::<Value>(payload)
                && let Some(cell) = ours(&event, PROPOSED)
                && let Some(id) = event["reservation"].as_u64()
            {
                self.recalled.insert((cell, id), event);
            }
        }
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
        let Opened { lacking, gave_way } = self.world.resume(setup, recorded, self.now)?;
        for (cell, id) in gave_way {
            let event = json!({
                "event": "gave way", "cell": cell.0, "reservation": id, "at": self.now,
                "reason": "the office file has a line that needs the money",
            });
            self.note(cell, b"gave way", &event);
        }
        self.reopen();
        Ok(lacking)
    }

    /// Puts every reservation the book still holds back in the queue.
    fn reopen(&mut self) {
        let mut recalled = std::mem::take(&mut self.recalled);
        for ((cell, id), legs) in gate::still_open(&self.world.book) {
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
        let mut book = Book::new();
        for command in recorded {
            book.execute(command);
        }
        let mut before = Openings::of(recorded.iter().filter(|c| opens(c)))?;
        let mut renamed = BTreeMap::new();
        let mut next = before.highest;
        let mut lacking = Vec::new();
        let mut gave_way = Vec::new();
        for command in setup {
            let cell = cell_of(command)?;
            match before.next(cell) {
                Some(done) if plain(done) == plain(command) => {
                    renamed.extend(ids(command).zip(ids(done)));
                }
                Some(_) => {
                    return Err(format!(
                        "client {} opened differently when this journal was begun; the journal \
                         is the book, so what changed since belongs in it as a booking",
                        cell.0
                    ));
                }
                None => {
                    let mut command = command.clone();
                    if let Command::CreateTransfers { transfers, .. } = &mut command {
                        for transfer in transfers {
                            next += 1;
                            renamed.insert(transfer.id, TransferId(next));
                            transfer.id = TransferId(next);
                        }
                    }
                    let (booked, gone) = make_room(&mut book, cell, command, now)?;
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
        self.book = book;
        Ok(Opened { lacking, gave_way })
    }
}

/// Books `command`, which the office file has for `cell`, letting go of
/// proposals if it takes that. Returns what was booked, in order, and the
/// proposals that went.
fn make_room(
    book: &mut Book,
    cell: CellId,
    mut command: Command,
    now: u64,
) -> Result<(Vec<Command>, Vec<u64>), String> {
    let (mut done, mut gone) = (Vec::new(), Vec::new());
    loop {
        let clock = book.clock();
        match &mut command {
            Command::CreateAccounts { now, .. }
            | Command::CreateTransfers { now, .. }
            | Command::Expire { now } => *now = clock,
        }
        let reply = book.execute(&command);
        if reply.account_errors.is_empty() && reply.transfer_errors.is_empty() {
            done.push(command);
            return Ok((done, gone));
        }
        // A refused command moves the clock all the same.
        let clock = book.clock();
        let room = if now > clock {
            Command::Expire { now }
        } else if let Some((id, legs)) = in_the_way(book, cell, &command) {
            gone.push(id);
            gate::release(&legs, clock)
        } else {
            return Err(format!(
                "the book refused to open client {}: {:?} {:?}",
                cell.0, reply.account_errors, reply.transfer_errors
            ));
        };
        let reply = book.execute(&room);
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

/// What a journal opened, client by client, in order.
struct Openings<'a> {
    of: BTreeMap<CellId, std::collections::VecDeque<&'a Command>>,
    /// The highest transfer id an opening used.
    highest: u128,
}

impl<'a> Openings<'a> {
    fn of(commands: impl Iterator<Item = &'a Command>) -> Result<Openings<'a>, String> {
        let mut openings = Openings {
            of: BTreeMap::new(),
            highest: 0,
        };
        for command in commands {
            let highest = ids(command).map(|id| id.0).max().unwrap_or(0);
            openings.highest = openings.highest.max(highest);
            openings
                .of
                .entry(cell_of(command)?)
                .or_default()
                .push_back(command);
        }
        Ok(openings)
    }

    fn next(&mut self, cell: CellId) -> Option<&'a Command> {
        self.of.get_mut(&cell)?.pop_front()
    }

    fn unread(&self) -> Option<CellId> {
        self.of
            .iter()
            .find(|(_, left)| !left.is_empty())
            .map(|(cell, _)| *cell)
    }
}

/// Whether a command is of the kind that opens an office. Nothing an agent
/// or a reviewer does creates an account, or a transfer with so low an id.
fn opens(command: &Command) -> bool {
    match command {
        Command::CreateAccounts { .. } => true,
        Command::CreateTransfers { .. } => ids(command).all(|id| id.0 < PROPOSALS_FROM),
        Command::Expire { .. } => false,
    }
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
    let owner = |account: AccountId| CellId(u32::try_from(account.0 >> 96).unwrap_or_default());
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

/// A command without the two things that depend on what else was in the
/// file: its time, and the numbers of its transfers.
fn plain(command: &Command) -> Command {
    let mut command = command.clone();
    match &mut command {
        Command::CreateAccounts { now, .. } | Command::Expire { now } => *now = 0,
        Command::CreateTransfers { now, transfers } => {
            *now = 0;
            for transfer in transfers {
                transfer.id = TransferId(0);
            }
        }
    }
    command
}
