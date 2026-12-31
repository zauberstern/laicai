//! Netting debts around loops, with a signed record of who decided what.
//!
//! [`laicai_gate::netting`] finds a clearing, proves it and books it. Here
//! every proposal, every decision and a statement for every party become
//! entries of a signed log. The bytes for the archive have to be on the disk
//! before the command for the journal is, so an approval is recorded before
//! its clearing is booked, and [`Netting::unfinished`] gives the command that
//! carries out one that a crash cut short.

use std::collections::BTreeMap;

use ed25519_dalek::VerifyingKey;
use laicai_book::{Book, Command, Reply, Transfer};
use laicai_core::{CellId, Currency, Digest, Domain, Money, canon};
use laicai_flow::{Actor, Policy};
use laicai_gate::netting::circle::{
    self, Approved, Circle, NotApproved, NotProposed, Owed, Proposal, Side,
};
use laicai_gate::netting::{Certificate, Clearing};
use laicai_seal::archive::{self, Frame};
use laicai_seal::{Log, Notary};
use serde_json::{Value, json};

use crate::gateway::receipt_json;

/// Who is in a circle, and what they owe each other in.
#[derive(Clone, Debug)]
pub struct Members {
    circle: Circle,
    names: BTreeMap<u32, String>,
}

/// Debts on their way into a circle.
#[derive(Clone, Debug, Default)]
pub struct Pile(BTreeMap<u64, Owed>);

/// Which of the clearings that cancel the most is proposed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Any, with what these parties said they would bring.
    Cash(BTreeMap<u32, u64>),
    /// The one that cancels the oldest debts. Nobody brings cash.
    OldestFirst,
}

/// What a person says to a proposal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ruling {
    /// Book it, to count from this day (`yyyymmdd`).
    Approve(u32),
    /// Do not.
    Decline,
}

/// What comes of a ruling.
#[derive(Clone, Debug)]
pub struct Decided {
    /// For the archive, whatever came of it.
    pub archive: Vec<u8>,
    /// For the journal, once that is on the disk: the first chain of the
    /// clearing, and [`Netting::unfinished`] has the others. Or why the
    /// policy turned the person away, which is on the record too.
    pub outcome: Result<Option<Command>, String>,
}

/// What became of a proposal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    Waiting,
    Declined,
    Approved(u32),
}

#[derive(Debug)]
struct Recorded {
    proposal: Proposal,
    fate: Fate,
    /// Each party's statement, and where in the log it is.
    statements: BTreeMap<u32, (u64, Value)>,
}

/// A circle and its record.
#[derive(Debug)]
pub struct Netting {
    members: Members,
    log: Log,
    /// By number, from 1.
    proposals: Vec<Recorded>,
}

impl Members {
    /// A circle in `cell`, with its parties by number. Numbers run from 1.
    #[must_use]
    pub fn new(cell: CellId, currency: Currency, names: BTreeMap<u32, String>) -> Members {
        let circle = Circle { cell, currency };
        Members { circle, names }
    }

    /// The cell the circle is in.
    #[must_use]
    pub fn cell(&self) -> CellId {
        self.circle.cell
    }

    /// What everything is owed in.
    #[must_use]
    pub fn currency(&self) -> Currency {
        self.circle.currency
    }

    /// The party with this number.
    ///
    /// # Errors
    ///
    /// There is none.
    pub fn party(&self, number: u64) -> Result<u32, String> {
        let known = u32::try_from(number).ok();
        known
            .filter(|id| self.names.contains_key(id))
            .ok_or_else(|| format!("there is no party {number} in the circle"))
    }
}

impl Pile {
    /// Adds a debt of `from` to `to`, open since a day (`yyyymmdd`).
    ///
    /// # Errors
    ///
    /// It is nothing anybody could owe, or its number is taken.
    pub fn add(
        &mut self,
        members: &Members,
        number: u64,
        (from, to): (u64, u64),
        amount: u128,
        since: u32,
    ) -> Result<(), String> {
        let (from, to) = (members.party(from)?, members.party(to)?);
        if from == to {
            return Err(format!("party {from} cannot owe itself"));
        }
        let amount = u64::try_from(amount).ok().filter(|a| *a > 0);
        let debt = Owed {
            number,
            from,
            to,
            amount: amount.ok_or("`amount` must be more than nothing, and countable")?,
            since,
        };
        match self.0.insert(number, debt) {
            None => Ok(()),
            Some(_) => Err(format!("debt {number} is there twice")),
        }
    }
}

impl Netting {
    /// A circle with nothing on its record yet, and the seed of the notary
    /// that signs it.
    #[must_use]
    pub fn new(members: Members, notary: &[u8; 32]) -> Netting {
        Netting {
            members,
            log: Log::new(Notary::from_seed(notary)),
            proposals: Vec::new(),
        }
    }

    /// The key the record verifies under.
    #[must_use]
    pub fn notary(&self) -> VerifyingKey {
        self.log.public()
    }

    /// Takes up the record in `bytes`, all of which a head has to cover, and
    /// returns how many entries it has.
    ///
    /// # Errors
    ///
    /// It is not one this notary signed, or not of this circle.
    pub fn resume(&mut self, bytes: &[u8]) -> Result<u64, String> {
        let refused = |e| format!("not a log this notary can continue: {e}");
        let entries = self.log.resume(bytes).map_err(refused)?;
        let mut index = 0;
        for frame in archive::frames(bytes) {
            let (_, frame) = frame.map_err(refused)?;
            if let Frame::Entry { payload, .. } = frame {
                recall(&mut self.proposals, self.members.circle, index, payload)
                    .ok_or_else(|| format!("entry {index} is not of this circle"))?;
                index += 1;
            }
        }
        Ok(entries)
    }

    /// Whether `book`, read from a journal, is this circle's and sound. A
    /// new book is.
    ///
    /// # Errors
    ///
    /// Says what is wrong with it.
    pub fn owns(&self, book: &Book) -> Result<(), String> {
        let circle = &self.members.circle;
        let begun = book.account(circle.outside()).is_some();
        let new = book.accounts().next().is_none();
        if !(begun || new) || book.accounts().any(|a| !circle.has(a)) {
            return Err(
                "this journal is not this circle's. A circle's cell and currency are fixed \
                 once its journal exists"
                    .into(),
            );
        }
        let unsound = |e| format!("does not hold a sound circle: {e}");
        circle.check(book).map_err(unsound)
    }

    /// The commands that let in the parties `book` does not have, if any.
    #[must_use]
    pub fn admit(&self, book: &Book, now: u64) -> Vec<Command> {
        let parties: Vec<u32> = self.members.names.keys().copied().collect();
        self.members.circle.admit(book, now, &parties)
    }

    /// Holds `book` to the record, and returns the next chain of a clearing
    /// that was approved and is not all in it. Ask again after each.
    ///
    /// # Errors
    ///
    /// The book has a clearing nobody approved, or lacks one that cannot be
    /// carried out any more. They do not belong together.
    pub fn unfinished(&self, book: &Book, now: u64) -> Result<Option<Command>, String> {
        let approved = self.proposals.iter().filter_map(|r| match r.fate {
            Fate::Approved(date) => Some((&r.proposal, date)),
            Fate::Waiting | Fate::Declined => None,
        });
        let approved: Vec<(&Proposal, u32)> = approved.collect();
        let had = self.members.circle.clearings(book);
        let on_record: Vec<_> = approved.iter().map(|(p, _)| p.id()).collect();
        if !on_record.starts_with(&had) || on_record.len() - had.len() > 1 {
            return Err("its clearings are not those the archive has the approvals of".into());
        }
        // The last one begun may lack its later chains, and the one after
        // it all of them.
        let begun = had.len().checked_sub(1).and_then(|at| approved.get(at));
        for (proposal, date) in begun.into_iter().chain(approved.get(had.len())) {
            let ready = Approved::on_record((*proposal).clone());
            if !ready.is_booked(book) {
                let chain = ready.chain(book, now, *date);
                let stuck = |e| format!("an approved clearing cannot be booked: {e}");
                return chain.map(Some).map_err(stuck);
            }
        }
        Ok(None)
    }

    /// The commands that put `pile` into the book, without the debts it has,
    /// and how many debts are in them.
    ///
    /// # Errors
    ///
    /// The book has one of them and says something else there, or they add up
    /// to more than can be counted.
    pub fn owe(&self, book: &Book, pile: &Pile, now: u64) -> Result<(Vec<Command>, usize), String> {
        let circle = &self.members.circle;
        let mut new = Vec::new();
        for debt in pile.0.values() {
            let transfer = circle.owe(debt);
            match circle.known(book, debt.number) {
                None => new.push(*debt),
                // The book wrote on it when it was accepted, and no more.
                Some(known)
                    if known
                        == Transfer {
                            timestamp: known.timestamp,
                            ..transfer
                        } => {}
                Some(_) => {
                    let number = debt.number;
                    return Err(format!(
                        "debt {number} is in the journal already, and says something else"
                    ));
                }
            }
        }
        let batches = circle.enter(book, now, &new);
        // On a copy first, so that they are all taken in or none is.
        let mut trial = book.clone();
        if batches.iter().any(|b| trial.execute(b) != Reply::default()) {
            return Err("the book does not take these debts".into());
        }
        Ok((batches, new.len()))
    }

    /// Proposes to cancel the most that can be cancelled of what `book` says
    /// is owed, with cash from whoever offers some or the oldest first.
    /// Returns the proposal's number and what to write to the archive.
    ///
    /// # Errors
    ///
    /// Says why there is nothing to propose.
    pub fn propose(
        &mut self,
        policy: &Policy,
        book: &Book,
        by: &Actor,
        with: &Choice,
        now: u64,
    ) -> Result<(usize, Vec<u8>), String> {
        let circle = &self.members.circle;
        let proposal = match with {
            Choice::Cash(cash) => circle.propose(policy, book, by, cash),
            Choice::OldestFirst => circle.propose_oldest_first(policy, book, by),
        };
        let proposal = proposal.map_err(|e| format!("not proposed: {e}"))?;
        Ok(self.proposed(proposal, now))
    }

    /// Proposes to set off what a failed party and each other party owe each
    /// other, and touches nothing else. Returns what [`Netting::propose`]
    /// does.
    ///
    /// # Errors
    ///
    /// Says why there is nothing to propose.
    pub fn close_out(
        &mut self,
        policy: &Policy,
        book: &Book,
        by: &Actor,
        party: u32,
        now: u64,
    ) -> Result<(usize, Vec<u8>), String> {
        let proposal = self.members.circle.close_out(policy, book, by, party);
        let proposal = proposal.map_err(|e| match e {
            NotProposed::Nothing => format!(
                "not proposed: nobody both owes party {party} and is owed by it, so there is \
                 nothing to set off"
            ),
            e => format!("not proposed: {e}"),
        })?;
        Ok(self.proposed(proposal, now))
    }

    /// Puts a proposal on the record.
    fn proposed(&mut self, proposal: Proposal, now: u64) -> (usize, Vec<u8>) {
        let number = self.proposals.len() + 1;
        let (c, mark) = (&proposal.clearing, proposal.digest());
        let (role, name) = named(&proposal.by);
        let debt = |d: &Owed| json!([d.number, d.from, d.to, d.amount, d.since]);
        let mut event = json!({
            "event": "netting_proposed", "proposal": number, "at": now, role: name,
            "cell": proposal.circle.cell.0, "currency": proposal.circle.currency.code(),
            "debts": proposal.debts.iter().map(debt).collect::<Vec<_>>(),
            "cash": proposal.cash, "cancelled": c.cleared, "paid": c.paid,
            "received": c.received, "levels": c.certificate.levels,
            "raised": c.certificate.raised, "outside": c.certificate.outside,
            "digest": mark.to_hex(),
        });
        if let Some(seconds) = &proposal.oldest {
            event["oldest_first"] = json!(seconds);
        }
        if let Some(party) = proposal.closes_out {
            event["closes_out"] = json!(party);
        }
        let bytes = self.record(&[(key(&mark, "proposed"), event)], now);
        self.proposals.push(Recorded {
            proposal,
            fate: Fate::Waiting,
            statements: BTreeMap::new(),
        });
        (number, bytes)
    }

    /// Rules on a proposal.
    ///
    /// # Errors
    ///
    /// It has been ruled on, or cannot be booked as things are. Nothing is
    /// to be written and it still waits.
    pub fn decide(
        &mut self,
        policy: &Policy,
        book: &Book,
        number: usize,
        ruling: Ruling,
        by: &Actor,
        now: u64,
    ) -> Result<Decided, String> {
        let recorded = self.get(number)?;
        if recorded.fate != Fate::Waiting {
            return Err(format!("proposal {number} has been decided"));
        }
        let proposal = recorded.proposal.clone();
        let mark = proposal.digest();
        let (role, name) = named(by);
        let mut event = json!({
            "event": "netting_decided", "proposal": number, "at": now, role: name,
            "cell": proposal.circle.cell.0, "digest": mark.to_hex(),
        });
        // Turning one down asks for the same standing as letting it through.
        let ready = match circle::approve(policy, book, proposal.clone(), by) {
            Ok(ready) => Some(ready),
            Err(NotApproved::Denied(because)) => {
                event["decision"] = json!("denied");
                event["because"] = json!(because);
                let why = NotApproved::Denied(because);
                return Ok(Decided {
                    archive: self.record(&[(key(&mark, "denied"), event)], now),
                    outcome: Err(format!("not allowed: {why}")),
                });
            }
            Err(_) if ruling == Ruling::Decline => None,
            Err(why) => return Err(format!("not approved: {why}")),
        };
        let (Ruling::Approve(date), Some(ready)) = (ruling, ready) else {
            event["decision"] = json!("declined");
            self.proposals[number - 1].fate = Fate::Declined;
            return Ok(Decided {
                archive: self.record(&[(key(&mark, "decided"), event)], now),
                outcome: Ok(None),
            });
        };
        let reduced = proposal.debts.iter().zip(&proposal.clearing.cleared);
        let newest = reduced.filter(|(_, c)| **c > 0).map(|(d, _)| d.since).max();
        if newest.is_some_and(|since| date < since) {
            return Err("not approved: --date is before one of the debts it cancels".into());
        }
        let refused = |e| format!("not approved: {e}");
        // On a copy first: what is approved has to be something that can be
        // carried out, and that leaves the circle sound after every chain. A
        // set-off that is too small only shows afterwards.
        let mut trial = book.clone();
        let mut chain = None;
        while !ready.is_booked(&trial) {
            let next = ready.chain(&trial, now, date).map_err(refused)?;
            let reply = trial.execute(&next);
            if reply != Reply::default() {
                let first = reply.transfer_errors.first();
                return Err(format!("the book refuses it: {first:?}"));
            }
            let unsound = |e| format!("not approved: {e}");
            proposal.circle.check(&trial).map_err(unsound)?;
            chain.get_or_insert(next);
        }
        event["decision"] = json!("approved");
        event["effective"] = json!(date);
        let mut events = vec![(key(&mark, "decided"), event)];
        let first = self.log.len() + 1;
        let mut statements = BTreeMap::new();
        let all = statements_of(&proposal, number, &self.members);
        for (index, (party, statement)) in (first..).zip(all) {
            events.push((statement_key(&mark, party), statement.clone()));
            statements.insert(party, (index, statement));
        }
        let recorded = &mut self.proposals[number - 1];
        recorded.fate = Fate::Approved(date);
        recorded.statements = statements;
        Ok(Decided {
            archive: self.record(&events, now),
            outcome: Ok(chain),
        })
    }

    /// Logs entries, signs a head that covers them, and returns the bytes of
    /// all that for the archive.
    fn record(&mut self, events: &[(Digest, Value)], now: u64) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (key, event) in events {
            let payload = canon::to_string(event).expect("events hold whole numbers only");
            self.log.append(*key, payload.as_bytes());
            archive::write_entry(&mut bytes, key, payload.as_bytes());
        }
        archive::write_head(&mut bytes, &self.log.sign(now));
        bytes
    }

    fn get(&self, number: usize) -> Result<&Recorded, String> {
        let found = number.checked_sub(1).and_then(|at| self.proposals.get(at));
        found.ok_or_else(|| format!("there is no proposal {number}"))
    }

    /// The statement of every party a proposal touches, or of one. Those of
    /// an approved clearing come with a receipt the party can check without
    /// seeing what others owe.
    ///
    /// # Errors
    ///
    /// There is no such proposal.
    pub fn statements(&self, number: usize, one: Option<u32>) -> Result<Vec<Value>, String> {
        let recorded = self.get(number)?;
        let wanted = |party: &u32| one.is_none_or(|one| one == *party);
        if recorded.statements.is_empty() {
            let drafts = statements_of(&recorded.proposal, number, &self.members);
            let drafts = drafts.into_iter().filter(|(party, _)| wanted(party));
            return Ok(drafts.map(|(_, s)| json!({ "draft": s })).collect());
        }
        let kept = recorded.statements.iter().filter(|(p, _)| wanted(p));
        kept.map(|(_, (index, statement))| {
            let receipt = self.log.receipt(*index).map_err(|e| format!("{e:?}"))?;
            Ok(json!({
                "statement": statement,
                "receipt": receipt_json(&receipt, &self.log.public()),
            }))
        })
        .collect()
    }

    /// A proposal in one line.
    ///
    /// # Errors
    ///
    /// There is no such proposal.
    pub fn summary(&self, number: usize) -> Result<Value, String> {
        let recorded = self.get(number)?;
        let proposal = &recorded.proposal;
        let money = |minor: i128| amount(minor, proposal.circle.currency);
        let sum = |amounts: &[u64]| amounts.iter().map(|a| i128::from(*a)).sum::<i128>();
        let open: i128 = proposal.debts.iter().map(|d| i128::from(d.amount)).sum();
        let (_, by) = named(&proposal.by);
        let mut line = json!({
            "proposal": number,
            "state": match recorded.fate {
                Fate::Waiting => "waiting for a person",
                Fate::Declined => "declined",
                Fate::Approved(_) => "booked",
            },
            "proposed_by": by,
            "owed": money(open),
            "cancelled": money(sum(&proposal.clearing.cleared)),
            "cash_needed": money(sum(&proposal.clearing.paid)),
            "debts_reduced": proposal.clearing.cleared.iter().filter(|c| **c > 0).count(),
            "chains": proposal.chains(),
            "most_possible": proposal.verify().is_ok(),
            "oldest_first": proposal.oldest.is_some(),
            "digest": proposal.digest().to_hex(),
        });
        if let Some(party) = proposal.closes_out {
            line["closes_out"] = json!(party);
        }
        Ok(line)
    }

    /// The fewest payments that would settle all that is open, one to a line,
    /// and how many there are.
    ///
    /// # Errors
    ///
    /// The book does not hold a sound circle, or a payment would be of more
    /// than can be counted.
    pub fn settle(&self, book: &Book) -> Result<Vec<Value>, String> {
        let circle = &self.members.circle;
        let settled = circle.settled(book).map_err(|e| e.to_string())?;
        let settled = settled.ok_or("somebody owes more in the end than one payment can be of")?;
        let open = circle.open_debts(book).map_err(|e| e.to_string())?.len();
        let payments = settled.payments.iter();
        let mut lines: Vec<Value> = payments
            .map(|p| {
                json!({
                    "from": p.from, "to": p.to,
                    "amount": amount(p.amount.into(), circle.currency),
                })
            })
            .collect();
        lines.push(json!({
            "payments": settled.payments.len(), "instead_of": open,
            "fewest_possible": settled.at_least == settled.payments.len(),
            "at_least": settled.at_least,
        }));
        Ok(lines)
    }

    /// Who could no longer pay if `party` paid nothing, and what everybody
    /// would lose. Everybody is taken to have just enough while all others
    /// pay, and `more` on top.
    ///
    /// # Errors
    ///
    /// The book does not hold a sound circle.
    pub fn if_fails(
        &self,
        book: &Book,
        party: u32,
        more: &BTreeMap<u32, u64>,
    ) -> Result<Value, String> {
        let circle = &self.members.circle;
        let found = circle.if_fails(book, party, more);
        let found = found.map_err(|e| e.to_string())?;
        let money = |n: u64| amount(n.into(), circle.currency);
        let each = |of: &BTreeMap<u32, u64>, what: &str| -> Vec<Value> {
            let each = of.iter().map(|(party, n)| {
                let name = self.members.names.get(party);
                json!({ "party": party, "name": name, what: money(*n) })
            });
            each.collect()
        };
        let mut told = json!({
            "if_fails": party,
            "cannot_pay_in_full": each(&found.cannot_pay, "can_pay"),
            "lose": each(&found.lost, "loses"),
            "lost_in_all": amount(
                found.lost.values().map(|n| i128::from(*n)).sum(), circle.currency,
            ),
            "whole": found.whole,
        });
        let least: u128 = found.lost.values().map(|n| u128::from(*n)).sum();
        if found.at_most > least {
            // Every payment is of whole cents, rounded up above.
            let most = i128::try_from(found.at_most).map_err(|_| "too much")?;
            told["lost_in_all_at_most"] = json!(amount(most, circle.currency));
        }
        Ok(told)
    }

    /// What cash from outside would add to a clearing: whose first cent goes
    /// how far, and what the parties in `cash` would do with theirs, or whom
    /// to lend a sum.
    ///
    /// # Errors
    ///
    /// The book does not hold a sound circle, or one of them is a stranger.
    pub fn cash_helps(
        &self,
        book: &Book,
        cash: &BTreeMap<u32, u64>,
        lent: Option<u64>,
    ) -> Result<Vec<Value>, String> {
        let circle = &self.members.circle;
        let found = circle.helps(book, cash, lent).map_err(|e| e.to_string())?;
        let money = |n: u64| amount(n.into(), circle.currency);
        let name = |party: &u32| self.members.names.get(party);
        let mut first: Vec<(&u32, &u32)> = found.first.iter().collect();
        first.sort_by_key(|(party, debts)| (std::cmp::Reverse(**debts), **party));
        let first = first.into_iter().map(|(party, debts)| {
            json!({ "party": party, "name": name(party), "first_cent_cancels": debts })
        });
        let mut told: Vec<Value> = first.collect();
        for (party, others) in &found.beside {
            // The others may use more of theirs if this one is not there.
            told.push(json!({
                "party": party, "name": name(party), "offers": money(cash[party]),
                "cancelled_without_it": money(others.cleared),
                "it_adds": money(found.with.cleared - others.cleared),
            }));
        }
        if lent.is_some() {
            for (party, cash) in &found.cash {
                told.push(json!({ "party": party, "name": name(party), "lend": money(*cash) }));
            }
        }
        let mut all = json!({ "cancelled_without_cash": money(found.without.cleared) });
        if !cash.is_empty() || lent.is_some() {
            let more = found.with.cleared - found.without.cleared;
            all["cancelled_with_it"] = json!(money(found.with.cleared));
            all["cash_used"] = json!(money(found.with.cash));
            if found.with.cash > 0 {
                let each = u128::from(more) * 100 / u128::from(found.with.cash);
                all["each_cent_cancels"] = json!(format!("{}.{:02}", each / 100, each % 100));
            }
        }
        told.push(all);
        Ok(told)
    }

    /// What is owed, and what waits for a person.
    ///
    /// # Errors
    ///
    /// The book does not hold a sound circle.
    pub fn show(&self, book: &Book) -> Result<Value, String> {
        let circle = &self.members.circle;
        let open = circle.open_debts(book).map_err(|e| e.to_string())?;
        let owed: i128 = open.values().map(|(d, _)| i128::from(d.amount)).sum();
        let numbered = (1usize..).zip(&self.proposals);
        let waiting = numbered.filter(|(_, r)| r.fate == Fate::Waiting);
        Ok(json!({
            "parties": self.members.names.len(),
            "open_debts": open.len(),
            "owed": amount(owed, circle.currency),
            "clearings": circle.clearings(book).len(),
            "waiting": waiting.map(|(number, _)| number).collect::<Vec<_>>(),
            "state": book.digest().to_hex(),
        }))
    }
}

fn named(actor: &Actor) -> (&'static str, &str) {
    match actor {
        Actor::Agent { id, .. } => ("agent", id),
        Actor::Human { id, .. } => ("by", id),
    }
}

fn key(mark: &Digest, what: &str) -> Digest {
    Domain::Netting.hash_parts(&[&mark.0, what.as_bytes()])
}

fn statement_key(mark: &Digest, party: u32) -> Digest {
    Domain::Netting.hash_parts(&[&mark.0, b"statement", &party.to_le_bytes()])
}

/// Takes one entry of the archive into account.
fn recall(proposals: &mut Vec<Recorded>, circle: Circle, index: u64, payload: &[u8]) -> Option<()> {
    let event: Value = serde_json::from_slice(payload).ok()?;
    let number = usize::try_from(event["proposal"].as_u64()?).ok()?;
    if event["event"] == "netting_proposed" {
        let proposal = proposed(&event, circle)?;
        let same = event["digest"].as_str() == Some(&proposal.digest().to_hex());
        proposals.push(Recorded {
            proposal,
            fate: Fate::Waiting,
            statements: BTreeMap::new(),
        });
        return (same && number == proposals.len()).then_some(());
    }
    let recorded = proposals.get_mut(number.checked_sub(1)?)?;
    match event["event"].as_str()? {
        "netting_decided" => match event["decision"].as_str()? {
            "approved" => {
                let date = u32::try_from(event["effective"].as_u64()?).ok()?;
                recorded.fate = Fate::Approved(date);
            }
            "declined" => recorded.fate = Fate::Declined,
            "denied" => {}
            _ => return None,
        },
        "netting_statement" => {
            let party = u32::try_from(event["party"].as_u64()?).ok()?;
            recorded.statements.insert(party, (index, event));
        }
        _ => return None,
    }
    Some(())
}

/// Reads a proposal back, as one of this circle's. Whether it is one, its
/// digest tells.
fn proposed(event: &Value, circle: Circle) -> Option<Proposal> {
    let small = |v: &Value| u32::try_from(v.as_u64()?).ok();
    let list = |key: &str| event[key].as_array().map(|v| v.iter());
    let amounts = |key: &str| list(key)?.map(Value::as_u64).collect::<Option<Vec<u64>>>();
    let id = |key: &str| event[key].as_str().map(str::to_owned);
    let by = match (id("agent"), id("by")) {
        (Some(id), None) => Actor::Agent {
            id,
            cell: circle.cell,
        },
        (None, Some(id)) => Actor::Human {
            id,
            cells: vec![circle.cell],
        },
        _ => return None,
    };
    let debt = |d: &Value| {
        Some(Owed {
            number: d[0].as_u64()?,
            from: small(&d[1])?,
            to: small(&d[2])?,
            amount: d[3].as_u64()?,
            since: small(&d[4])?,
        })
    };
    let closes_out = match event.get("closes_out") {
        Some(party) => Some(small(party)?),
        None => None,
    };
    let proposal = Proposal {
        circle,
        closes_out,
        by,
        debts: list("debts")?.map(debt).collect::<Option<_>>()?,
        cash: list("cash")?
            .map(|c| Some((small(&c[0])?, c[1].as_u64()?)))
            .collect::<Option<_>>()?,
        clearing: Clearing {
            cleared: amounts("cancelled")?,
            paid: amounts("paid")?,
            received: amounts("received")?,
            certificate: Certificate {
                levels: list("levels")?.map(Value::as_i64).collect::<Option<_>>()?,
                raised: list("raised")?.map(Value::as_bool).collect::<Option<_>>()?,
                outside: event["outside"].as_i64()?,
            },
        },
        oldest: match event.get("oldest_first") {
            None => None,
            Some(levels) => {
                let levels = levels.as_array()?.iter().map(Value::as_i64);
                Some(levels.collect::<Option<_>>()?)
            }
        },
    };
    Some(proposal)
}

/// What a clearing means for each party that has a part in it: which of its
/// debts and claims get smaller, and that what it is worth in the circle
/// does not change.
fn statements_of(proposal: &Proposal, number: usize, members: &Members) -> Vec<(u32, Value)> {
    let currency = proposal.circle.currency;
    let money = |minor: i128| amount(minor, currency);
    let mut lines: BTreeMap<u32, (Vec<Value>, Vec<Value>, i128)> = BTreeMap::new();
    for (debt, cancelled) in proposal.debts.iter().zip(&proposal.clearing.cleared) {
        let line = |other: &str, party: u32| {
            json!({
                "debt": debt.number, other: party, "was": money(debt.amount.into()),
                "cancelled": money((*cancelled).into()),
                "left": money(i128::from(debt.amount) - i128::from(*cancelled)),
            })
        };
        let of = lines.entry(debt.from).or_default();
        of.2 -= i128::from(debt.amount);
        if *cancelled > 0 {
            of.0.push(line("to", debt.to));
        }
        let of = lines.entry(debt.to).or_default();
        of.2 += i128::from(debt.amount);
        if *cancelled > 0 {
            of.1.push(line("from", debt.from));
        }
    }
    let sides = proposal.sides().into_iter();
    let part = sides.filter(|(_, side)| *side != Side::default());
    part.map(|(party, side)| {
        let (debts, claims, net) = lines.remove(&party).unwrap_or_default();
        let after = net + i128::from(side.let_off) - i128::from(side.lets_off);
        let with_cash = after + i128::from(side.is_paid) - i128::from(side.pays);
        let mut statement = json!({
            "event": "netting_statement", "proposal": number, "party": party,
            "name": members.names.get(&party), "currency": currency.code(),
            "owes": debts, "is_owed": claims,
            "let_off": money(side.let_off.into()), "lets_off": money(side.lets_off.into()),
            "pays": money(side.pays.into()), "is_paid": money(side.is_paid.into()),
            "net_before": money(net), "net_after": money(after),
            "net_after_with_cash": money(with_cash),
        });
        // Then the sums above are of what this party and that one owe each
        // other, and of nothing else.
        if let Some(failed) = proposal.closes_out {
            statement["closes_out"] = json!(failed);
        }
        (party, statement)
    })
    .collect()
}

/// `-101.25`: an amount as it is written in files, less than nothing too.
fn amount(minor: i128, currency: Currency) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let whole = i128::try_from(minor.unsigned_abs()).unwrap_or(i128::MAX);
    let text = Money::from_minor(whole, currency).to_string();
    format!("{sign}{}", text.split(' ').next().unwrap_or_default())
}
