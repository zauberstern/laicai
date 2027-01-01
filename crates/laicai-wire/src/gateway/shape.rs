//! What shape a payment completes among the client's payments before it:
//! money that goes round, spreads out or is gathered in
//! ([`laicai_lens::shapes`]). It is a reason for the reviewer to look and no
//! more.
//!
//! The agent is not told, not even that there is none. It talks to the
//! client, and telling a client that their payment looks like laundering is
//! an offence in many places. So nothing happens when the agent proposes: the
//! graph is laid out each time a person looks, and nothing is logged where an
//! agent's receipt could show it.
//!
//! It is laid out twice: as the book was when the proposal was reserved, and
//! as it is now, with the client's other calls that wait, since two halves of
//! a shape may wait together. The reviewer is also shown what went or waits
//! to go to the same payee in the same amount: a reminder of a call reads
//! like another call.

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::{Ledger, Posting, code};
use laicai_core::{AccountId, CellId, Currency, InstrumentId, Money};
use laicai_gate as gate;
use laicai_gate::{Event, chart};
use laicai_lens::shapes::{GATHERED_FROM, Shape, Shapes};
use serde_json::{Value, json};

use super::Gateway;
use super::review::{Held, Waiting};
use super::say::{amount, date};

mod watch;

use watch::{Cash, List, Moved};

mod graph;
mod who;

pub(super) use graph::Found;
use graph::{A_DAY, GRAPHS, Graph, PROPOSED, Part, RULES, days, party, payment, size};
use who::{End, Ends, Other, SamePayee, plain, same};

/// How far back a payment is looked at, in days: the day of the latest line
/// a bank's statement had, and this many before it, each whole.
const DAYS: u64 = 30;

/// The most movements read from each of the client's cash accounts, the
/// latest booked first. Only those of the window are laid out.
pub(super) const READ: usize = 200_000;

/// The most payments of one shape that are listed, and the most bookings
/// that look like a proposal.
pub(super) const LISTED: usize = 50;

/// A payment that was booked, or one that waits for a person too.
#[derive(Clone, Debug)]
struct Booked {
    /// When the book learned of it, and `u64::MAX` for one that waits.
    known: u64,
    /// The proposal it would be paid by, if it waits.
    waits: Option<u64>,
    /// Whether a bank's statement has it. If not it came through the queue.
    stated: bool,
    date: u32,
    from: End,
    to: End,
    amount: Money,
    /// Whether the line has the client's name or an account of theirs
    /// anywhere in it, so that it may be no payment but a transfer between
    /// their banks.
    unsure: bool,
    /// Who the statement says is at the other end, in its own words.
    said: Option<String>,
    /// The holding that called it, whatever account it was paid to, if it
    /// came through the queue.
    fund: Option<InstrumentId>,
    /// The line or the call it comes from. One that names several others is
    /// a payment with each of them here, and only one was made.
    line: u64,
}

/// Every payment of a client, in the order they were booked, and after them
/// the calls that wait.
#[derive(Debug, Default)]
pub(super) struct Past {
    payments: Vec<Booked>,
    /// The calls that were paid before the office opened.
    earlier: Vec<Booked>,
    /// The day of each statement line, with when the book learned of it.
    lines: Vec<(u64, u64)>,
    /// The same for the lines that name nobody.
    unnamed: Vec<(u64, u64)>,
    /// When each proposal that waits was reserved, by its number.
    reserved: BTreeMap<u64, u64>,
    whole: bool,
    /// All that moved the client's cash, if the office watches accounts.
    cash: Cash,
    /// The graphs laid out so far. Most proposals ask of the same few.
    graphs: BTreeMap<Part, Graph>,
}

/// Why the notice does not say who is paid, if it does not.
fn unknown_payee(reading: &Event, brief: &Value) -> Option<&'static str> {
    if brief["accounts_that_could_not_be_read"].is_u64() {
        return Some("the notice names an account that cannot be read");
    }
    let named = brief["asks_payment_to"].as_array();
    let is_call = matches!(reading, Event::CapitalCall { .. });
    (is_call && named.is_none_or(Vec::is_empty))
        .then_some("no document says where this is to be paid")
}

impl Gateway {
    /// What the reviewers of `waiting` are shown beside its brief, `past`
    /// being what [`Gateway::past`] has of its client: the shapes it would
    /// complete if it were approved, and what is booked already.
    pub(super) fn found(&self, cell: CellId, waiting: &Waiting, past: &mut Past) -> Found {
        let mut found = self.shapes(cell, waiting, past);
        if let Some(booked) = self.booked_before(cell, waiting) {
            let completes = found.completes.get_or_insert_with(|| json!({}));
            completes["booked_before"] = booked;
        }
        found
    }

    /// The shapes `waiting` would complete, and the payments it repeats.
    fn shapes(&self, cell: CellId, waiting: &Waiting, past: &mut Past) -> Found {
        let Held::Known(reserved) = &waiting.held else {
            return Found::default();
        };
        let proposal = reserved.proposal();
        let ends = Ends::of(&self.world, cell);
        let Some((money, payees)) = ends.payees(&proposal.reading, &waiting.brief) else {
            return Found::default();
        };
        let unknown_payee = unknown_payee(&proposal.reading, &waiting.brief);
        // A reservation that is gone can only be declined.
        let Some(&then) = past.reserved.get(&proposal.id) else {
            return Found::default();
        };
        let lines = past.lines.partition_point(|(_, known)| *known < then);
        let latest = past.lines[..lines].iter().map(|(day, _)| *day).max();
        let begin = latest.unwrap_or(0).saturating_sub(DAYS);
        let booked = past.payments.partition_point(|p| p.known < then);
        let before = (booked, lines);
        let all = (past.payments.len(), past.lines.len());
        // A cent that goes round hides nothing: it is looked for among
        // those of some size, and of this currency, too.
        let least = Some((money.currency(), size(money)));
        let from = End::Client(proposal.at);
        let mut whole = past.whole;
        let mut shapes: Vec<Value> = Vec::new();
        let among = [(before, None), (all, None), (before, least), (all, least)];
        let among = among.into_iter().flat_map(|(first, least)| {
            [true, false].map(|as_one| Part {
                begin,
                first,
                least,
                as_one,
            })
        });
        for among in among {
            let (found, read) = past.shapes_of(among, proposal.id, &from, &payees, money);
            whole &= read;
            let gathered = past.gathering(among, money);
            let payee = payees.first().zip(gathered);
            let gathered = payee.map(|(payee, gathered)| (payee, gathered, 0));
            for (payee, shape, like_it) in found.into_iter().chain(gathered) {
                if among.as_one == matches!(shape, Shape::Spread { .. }) {
                    continue;
                }
                // What a holding on file sent back and calls again has come
                // round a loop, and that is what such holdings do.
                if matches!(shape, Shape::Loop(_)) && matches!(payee, End::Holding(_)) {
                    continue;
                }
                let mut shown = self.shown(cell, &shape, past);
                match shapes
                    .iter_mut()
                    .find(|s| same(&s["payments"], &shown["payments"]))
                {
                    Some(known) if known["others_like_it"].as_u64() < Some(like_it) => {
                        known["others_like_it"] = json!(like_it);
                    }
                    Some(_) => {}
                    None => {
                        shown["others_like_it"] = json!(like_it);
                        shapes.push(shown);
                    }
                }
            }
        }
        for shape in shapes.iter_mut().filter_map(Value::as_object_mut) {
            shape.retain(|key, value| key != "others_like_it" || *value != json!(0));
        }
        let list = List::of(&self.world, &ends);
        let asked = waiting.brief["asks_payment_to"].as_array();
        let asked = asked.into_iter().flatten().filter_map(Value::as_str);
        let asked: BTreeSet<String> = asked.map(plain).collect();
        let watched = watch::look(&list, &mut past.cash, (&payees, &asked), money);
        let again = match &proposal.reading {
            Event::CapitalCall { fund, .. } => {
                let same = SamePayee::of(&self.world, &ends, *fund, &payees);
                past.paid_before(proposal.id, &same, money)
            }
            _ => Vec::new(),
        };
        let completes = self.completes(cell, (shapes, whole), watched, &again);
        Found {
            completes,
            unknown_payee,
            unnamed: past.unnamed.iter().filter(|(day, _)| *day >= begin).count(),
        }
    }

    /// What was found, as the reviewer is shown it, if there is anything.
    fn completes(
        &self,
        cell: CellId,
        (shapes, whole): (Vec<Value>, bool),
        watched: Option<Value>,
        again: &[&Booked],
    ) -> Option<Value> {
        if shapes.is_empty() && whole && watched.is_none() && again.is_empty() {
            return None;
        }
        let mut found = json!({ "shapes": shapes, "all_payments_read": whole });
        if let Some(watched) = watched {
            found["watched"] = watched;
        }
        if !again.is_empty() {
            let more = again.len().saturating_sub(LISTED);
            let listed = again[more..].iter().map(|p| self.row(cell, p));
            found["paid_before"] = json!({
                "says": "the same amount went to the same payee before, or waits to",
                "payments": listed.collect::<Vec<_>>(),
            });
            if more > 0 {
                found["paid_before"]["and_earlier_ones"] = json!(more);
            }
        }
        Some(found)
    }

    /// The client's calls that wait for a person, as if they were paid. A
    /// call is not in a shape of its own by that: it would have to be paid
    /// before itself.
    fn waiting_calls(&self, cell: CellId, ends: &Ends) -> Vec<Booked> {
        let waiting = self.reserved.get(&cell).into_iter().flatten();
        let mut calls = Vec::new();
        for (_, w) in waiting {
            let Held::Known(reserved) = &w.held else {
                continue;
            };
            let proposal = reserved.proposal();
            let Event::CapitalCall {
                fund, effective, ..
            } = &proposal.reading
            else {
                continue;
            };
            let Some((amount, payees)) = ends.payees(&proposal.reading, &w.brief) else {
                continue;
            };
            if reserved.is_open(self.book()) {
                // Numbers from the other end than the statement lines.
                let line = u64::MAX - proposal.id;
                calls.extend(payees.into_iter().map(|to| Booked {
                    known: u64::MAX,
                    waits: Some(proposal.id),
                    stated: false,
                    date: *effective,
                    from: End::Client(proposal.at),
                    to,
                    amount,
                    unsure: false,
                    said: None,
                    fund: Some(ends.one_holding(*fund)),
                    line,
                }));
            }
        }
        calls
    }

    /// Remembers which accounts the documents of a call asked to be paid, so
    /// that it counts as paid to them once it is booked. The book has the
    /// holding, and nothing else.
    pub(super) fn asked(&mut self, cell: CellId, id: u64, brief: &Value) {
        let accounts = brief["asks_payment_to"].as_array().into_iter().flatten();
        let accounts: Vec<String> = accounts
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        if accounts.is_empty() {
            self.asked.remove(&(cell, id));
        } else {
            self.asked.insert((cell, id), accounts);
        }
    }

    /// The client's payments that have somebody at the other end: what a
    /// statement says who by or to, and what private holdings called or sent.
    /// `most` movements are read of each cash account.
    pub(super) fn past(&self, cell: CellId, most: usize) -> Past {
        let ends = Ends::of(&self.world, cell);
        let accounts: Vec<_> = self
            .book()
            .accounts_between(chart::of(cell))
            .filter(|a| a.code == code::CASH)
            .filter_map(|a| Some((a.id, a.ledger.as_currency()?)))
            .collect();
        let accounts_of_holdings: Vec<_> = self
            .book()
            .accounts_between(chart::of(cell))
            .filter(|a| a.code == code::PAID_IN)
            .filter_map(|a| Some((a.id, a.ledger.as_currency()?)))
            .collect();
        let mut past = Past {
            whole: true,
            ..Past::default()
        };
        let list = List::of(&self.world, &ends);
        let mut moves = Vec::new();
        let mut movements = Vec::new();
        for (cash, currency) in accounts {
            let (read, whole) = read(self.world.book.postings_of(cash), most);
            past.whole &= whole;
            movements.extend(read.into_iter().map(|posting| (posting, cash, currency)));
        }
        movements.sort_by_key(|(posting, ..)| (posting.timestamp, posting.transfer));
        for (line, (posting, cash, currency)) in (0u64..).zip(&movements) {
            let known = posting.timestamp;
            let stated = posting.transfer.0 < PROPOSED;
            let day = days(posting.effective);
            if stated {
                past.lines.push((day, known));
            }
            let mine = End::Client(chart::custodian_of(*cash));
            let paid = posting.debit == *cash;
            let other = self.other_end(posting, paid, *currency, &ends);
            if !list.is_empty() {
                moves.push(moved(posting, paid, *currency, &other, (&list, &ends)));
            }
            let (mut others, said) = match other {
                Other::Nobody => continue,
                Other::Unsaid => {
                    past.unnamed.push((day, known));
                    continue;
                }
                Other::Is(ends, said) => (ends, said),
            };
            // Nothing is moved from an account to itself: such a line says
            // where the money went, and in its own words who paid.
            others.retain(|other| *other != mine);
            if let (true, Some(said)) = (others.is_empty(), &said) {
                others.push(End::Account(plain(said)));
            }
            let minor = i128::try_from(posting.amount).unwrap_or(i128::MAX);
            // Of two others only one has paid it, or been paid.
            let several = others.len() > 1;
            let unsure = several || said.as_ref().is_some_and(|said| ends.mentions(said));
            for other in others {
                let unsure = unsure && !matches!(other, End::Client(_));
                let (from, to) = if paid {
                    (mine.clone(), other)
                } else {
                    (other, mine.clone())
                };
                past.payments.push(Booked {
                    known,
                    waits: None,
                    stated,
                    date: posting.effective,
                    amount: Money::from_minor(minor, *currency),
                    from,
                    to,
                    unsure,
                    said: said.clone(),
                    fund: self.called_by(posting, paid, &ends),
                    line,
                });
            }
        }
        past.earlier = self.called_earlier(&accounts_of_holdings, &ends, most, &mut past.whole);
        past.cash = Cash::of(moves, past.whole);
        past.payments.extend(self.waiting_calls(cell, &ends));
        for ((whose, id), legs) in gate::still_open(self.book()) {
            if let Some(first) = legs.iter().map(|leg| leg.timestamp).min()
                && whose == cell
            {
                past.reserved.insert(id, first);
            }
        }
        past
    }

    /// The calls the office file says were paid before it opened. They are in
    /// no cash account: what the client had that day is what was left. So
    /// they are in no shape either, and count only as paid.
    fn called_earlier(
        &self,
        accounts: &[(AccountId, Currency)],
        ends: &Ends,
        most: usize,
        whole: &mut bool,
    ) -> Vec<Booked> {
        let mut calls = Vec::new();
        for (paid_in, currency) in accounts {
            let (postings, all) = read(self.world.book.postings_of(*paid_in), most);
            *whole &= all;
            let from_capital = |id| {
                let account = self.book().account(id);
                account.is_some_and(|a| a.code == code::CAPITAL)
            };
            let fund = ends.one_holding(chart::sub_of(*paid_in));
            for posting in postings {
                if posting.credit != *paid_in || !from_capital(posting.debit) {
                    continue;
                }
                let minor = i128::try_from(posting.amount).unwrap_or(i128::MAX);
                calls.push(Booked {
                    known: posting.timestamp,
                    waits: None,
                    stated: true,
                    date: posting.effective,
                    from: End::Client(chart::custodian_of(posting.debit)),
                    to: End::Holding(fund),
                    amount: Money::from_minor(minor, *currency),
                    unsure: false,
                    said: None,
                    fund: Some(fund),
                    // In no cash account, so no number of a line there.
                    line: u64::MAX / 2 + calls.len() as u64,
                });
            }
        }
        calls.sort_by_key(|call| call.date);
        calls
    }

    /// Who is at the other end of a movement of the client's cash. Dividends
    /// and trades have nobody: their money comes from and goes to a market.
    fn other_end(&self, posting: &Posting, paid: bool, currency: Currency, ends: &Ends) -> Other {
        let id = if paid { posting.credit } else { posting.debit };
        let account = self.book().account(id);
        let Some(account) = account.filter(|a| a.ledger == Ledger::currency(currency)) else {
            return Other::Nobody;
        };
        match account.code {
            code::CAPITAL => match self.world.annotations.get(&posting.transfer) {
                // What the client began with.
                None => Other::Nobody,
                Some(line) => match &line.counterparty {
                    None => Other::Unsaid,
                    Some(said) => Other::Is(ends.named_in(said), Some(said.clone())),
                },
            },
            code::PAID_IN | code::DISTRIBUTED => {
                // The proposal it came from, if it came from one.
                let from = posting.transfer.0 & !(1 << 127);
                let id_of = |bits: u128| u64::try_from(bits & u128::from(u64::MAX)).ok();
                let asked = id_of(from >> 16).and_then(|id| self.asked.get(&(ends.cell, id)));
                let asked = asked.filter(|_| from >= PROPOSED && paid);
                let to = match asked {
                    Some(accounts) => accounts
                        .iter()
                        .map(|a| ends.end(a))
                        .collect::<BTreeSet<_>>(),
                    None => BTreeSet::from([End::Holding(ends.one_holding(chart::sub_of(id)))]),
                };
                Other::Is(to.into_iter().collect(), None)
            }
            _ => Other::Nobody,
        }
    }

    /// The holding a payment was made for, if the book says so.
    fn called_by(&self, posting: &Posting, paid: bool, ends: &Ends) -> Option<InstrumentId> {
        let account = self.book().account(posting.credit).filter(|_| paid)?;
        (account.code == code::PAID_IN).then(|| ends.one_holding(chart::sub_of(posting.credit)))
    }

    /// A shape as a reviewer reads it.
    fn shown(&self, cell: CellId, shape: &Shape, past: &Past) -> Value {
        let (name, says, numbers) = match shape {
            Shape::Loop(numbers) => (
                "loop",
                "the money would come back to where it started".to_owned(),
                numbers.clone(),
            ),
            Shape::Spread { legs, .. } => (
                "spread",
                format!(
                    "one source paid {} accounts that each pay the same one",
                    legs.len()
                ),
                legs.iter()
                    .flat_map(|(first, second)| [Some(*first), *second])
                    .flatten()
                    .collect(),
            ),
            Shape::Gathering(numbers) => (
                "gathering",
                "this is covered by several smaller payments that came in just before".to_owned(),
                numbers.iter().rev().copied().collect(),
            ),
        };
        let more = numbers.len().saturating_sub(LISTED);
        let payments: Vec<Value> = numbers
            .into_iter()
            .skip(more)
            .filter_map(|n| past.payments.get(usize::try_from(n).ok()?))
            .map(|p| self.row(cell, p))
            .collect();
        let mut shown = json!({ "shape": name, "says": says, "payments": payments });
        if more > 0 {
            shown["and_earlier_ones"] = json!(more);
        }
        shown
    }

    /// A payment as a reviewer reads it.
    fn row(&self, cell: CellId, payment: &Booked) -> Value {
        let mut row = json!({
            "date": date(payment.date), "amount": amount(payment.amount),
            "currency": payment.amount.currency().code(),
            "from": self.named(cell, &payment.from, payment),
            "to": self.named(cell, &payment.to, payment),
        });
        if payment.waits.is_some() {
            row["waits_too"] = json!(true);
        }
        row
    }

    /// One end of a payment, in the statement's own words where it is
    /// nobody the office file knows.
    fn named(&self, cell: CellId, end: &End, payment: &Booked) -> String {
        let world = &self.world;
        match end {
            End::Client(at) => {
                let bank = world.custodians.get(at);
                let client = world.clients.get(&cell).map_or("the client", |c| &c.name);
                bank.map_or_else(|| client.to_owned(), |bank| format!("{client} at {bank}"))
            }
            End::Holding(id) => world
                .private
                .get(id)
                .map_or_else(|| id.to_string(), |holding| holding.name.clone()),
            End::Account(number) => payment.said.as_ref().unwrap_or(number).clone(),
            End::Unnamed => "fees".to_owned(),
        }
    }
}

impl Past {
    /// What went or waits to go to the payee of a call in the same amount, on
    /// whatever day: the day it is due is the proposer's word.
    fn paid_before(&self, id: u64, payee: &SamePayee, money: Money) -> Vec<&Booked> {
        let mut found: Vec<&Booked> = (self.earlier.iter().chain(&self.payments))
            .filter(|p| p.amount == money && p.waits != Some(id))
            .filter(|p| matches!(p.from, End::Client(_)) && payee.is_of(p))
            .collect();
        // A line that names several accounts was one payment.
        found.dedup_by_key(|p| p.line);
        found
    }
}

/// A movement of cash for [`watch`].
fn moved(
    posting: &Posting,
    paid: bool,
    currency: Currency,
    other: &Other,
    (list, ends): (&List, &Ends),
) -> Moved {
    let (others, said) = match other {
        Other::Nobody => (&[][..], None),
        Other::Unsaid => (&[End::Unnamed][..], None),
        Other::Is(others, said) => (&others[..], said.as_deref()),
    };
    let not_client = |end: &&End| !matches!(end, End::Client(_));
    let own = !others.is_empty() && !others.iter().any(|end| not_client(&end));
    let day = (posting.transfer.0 < PROPOSED).then(|| days(posting.effective));
    Moved {
        turn: Moved::turn(day, paid),
        paid,
        watched: if paid {
            BTreeSet::new()
        } else {
            list.named(others, said)
        },
        own,
        own_maybe: own || said.is_some_and(|said| ends.mentions(said)),
        other: others.iter().find(not_client).cloned(),
        minor: i128::try_from(posting.amount).unwrap_or(i128::MAX),
        currency,
    }
}

/// Up to `most` of `postings`, and whether that is all of them and none
/// failed to be read.
pub(super) fn read<T, E>(
    postings: impl Iterator<Item = Result<T, E>>,
    most: usize,
) -> (Vec<T>, bool) {
    let mut taken = Vec::new();
    for posting in postings {
        match posting {
            Ok(posting) if taken.len() < most => taken.push(posting),
            _ => return (taken, false),
        }
    }
    (taken, true)
}

impl Booked {
    /// Whether it may not have been among the latest payments that came in:
    /// it may be no payment, or it came through the queue and nothing but
    /// the proposal says when.
    fn is_unsure(&self) -> bool {
        self.unsure || !self.stated
    }
}

impl Past {
    /// Which payments `part` has, each with the time it is taken to have been
    /// made at, in order.
    ///
    /// What came through the queue has no day but the proposer's word. So it
    /// is in the window from the latest statement line there was when it was
    /// booked, from the next one if the statements then skip days, or from
    /// the day it gives: it is in if any of these is. What went out comes
    /// last of all and what came in first of all.
    ///
    /// Of one day, what came in from others is taken first, then what went
    /// between the client's accounts, then what went out.
    fn window(&self, part: Part) -> Vec<(u64, usize)> {
        let (first, lines) = part.first;
        // Each new latest day of the statements, with when it was known.
        let mut new_days: Vec<(u64, u64)> = Vec::new();
        for (day, known) in &self.lines[..lines] {
            if new_days.last().is_none_or(|(_, latest)| day > latest) {
                new_days.push((*known, *day));
            }
        }
        let last = new_days.last().map_or(0, |(_, day)| *day);
        let mut payments = Vec::new();
        for (at, p) in self.payments[..first].iter().enumerate() {
            let said = days(p.date);
            let until = if p.stated {
                said
            } else {
                let after = new_days.partition_point(|(known, _)| *known <= p.known);
                let latest = after.checked_sub(1).map_or(0, |i| new_days[i].1);
                let next = new_days.get(after).map_or(latest, |(_, day)| *day);
                next.max(said.min(last))
            };
            let left_out = part.least.is_some_and(|(currency, least)| {
                p.amount.currency() != currency || p.amount.minor() < least
            });
            let (day, turn) = match (&p.from, &p.to) {
                (End::Client(_), End::Client(_)) if part.as_one => continue,
                (End::Client(_), End::Client(_)) => (said, 1),
                (End::Client(_), _) if p.stated => (said, 2),
                (End::Client(_), _) => (last.max(part.begin), 3),
                _ if p.stated => (said, 0),
                _ => (part.begin, 0),
            };
            if until >= part.begin && !left_out {
                payments.push((day.max(part.begin), turn, at));
            }
        }
        payments.sort_unstable();
        let mut payments: Vec<_> = payments
            .into_iter()
            .map(|(day, .., at)| (day * A_DAY, at))
            .collect();
        // The first of a day stands at its beginning, and each of the others
        // just after the one before it.
        let mut before = 0;
        for (time, _) in &mut payments {
            before = (before + 1).max(*time);
            *time = before;
        }
        payments
    }

    /// The smaller payments in that a payment of `money` would pass on, if at
    /// least three have paid them. Asks the graph of `part`, which has to be
    /// laid out.
    ///
    /// Of what others are sure to have paid in, the latest count, back to
    /// where they cover it. What may be no payment, or have come at another
    /// time, is taken to be there beside them: it can make a gathering and
    /// never hide one.
    fn gathering(&self, part: Part, money: Money) -> Option<Shape> {
        if !part.as_one || part.least.is_some() {
            return None;
        }
        let graph = self.graphs.get(&part)?;
        let (mut sure, mut unsure) = (0i128, 0i128);
        let mut covered = None;
        let mut payers = BTreeSet::new();
        let mut lines = BTreeSet::new();
        let mut numbers = Vec::new();
        for (time, at) in graph.payments.iter().rev() {
            let p = &self.payments[*at];
            let small =
                p.amount.currency() == money.currency() && p.amount.minor() <= money.minor() / 2;
            if !small || matches!(p.from, End::Client(_)) {
                continue;
            }
            let amount = p.amount.minor();
            // Of the day on which they cover it all count, since nothing says
            // which was first; and money from the queue has no day.
            if p.stated && sure >= money.minor() && Some(time / A_DAY) != covered {
                continue;
            }
            payers.insert(&p.from);
            if !lines.insert(p.line) {
                continue;
            }
            if p.is_unsure() {
                unsure = unsure.saturating_add(amount);
            } else {
                covered = Some(time / A_DAY);
                sure = sure.saturating_add(amount);
            }
            numbers.push(*at as u64);
        }
        let covers = sure.saturating_add(unsure) >= money.minor();
        // No more have paid than there are payments.
        let payers = payers.len().min(lines.len());
        (covers && payers >= GATHERED_FROM).then_some(Shape::Gathering(numbers))
    }

    fn lay_out(&self, part: Part) -> Graph {
        let mut graph = Graph {
            shapes: Shapes::new(RULES),
            payments: Vec::new(),
            ends: BTreeMap::new(),
            only: Vec::new(),
            now: 0,
            whole: true,
        };
        for (time, at) in self.window(part) {
            let booked = &self.payments[at];
            let (from, to) = (
                graph.number(&party(&booked.from, part.as_one), None),
                graph.number(&party(&booked.to, part.as_one), booked.waits),
            );
            let payment = payment(time, from, to, booked.amount);
            graph.whole &= graph.shapes.add(payment).is_ok();
            graph.payments.push((time, at));
            graph.now = time + 1;
        }
        graph
    }

    /// What a payment of `money` from one end to each of `payees` would
    /// complete after those of `part`, how many more of each shape there are
    /// than the one shown, and whether all could be looked at. Payments are
    /// numbered by their place in `self`.
    fn shapes_of<'a>(
        &mut self,
        part: Part,
        id: u64,
        from: &End,
        payees: &'a BTreeSet<End>,
        money: Money,
    ) -> (Vec<(&'a End, Shape, u64)>, bool) {
        let mut graph = self
            .graphs
            .remove(&part)
            .unwrap_or_else(|| self.lay_out(part));
        let answer = graph.ask(id, &party(from, part.as_one), payees, money);
        if self.graphs.len() >= GRAPHS {
            self.graphs.clear();
        }
        self.graphs.insert(part, graph);
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::who::has_word;
    use super::*;

    #[test]
    fn days_are_counted_as_the_calendar_has_them() {
        assert_eq!(days(20_250_101) - days(20_241_231), 1);
        assert_eq!(days(20_240_301) - days(20_240_228), 2);
        assert_eq!(days(20_250_301) - days(20_250_228), 1);
        assert_eq!(days(21_000_301) - days(21_000_228), 1);
        assert_eq!(days(20_261_225) - days(20_251_225), 365);
        assert_eq!(days(20_010_101) - days(20_000_101), 366);
    }

    #[test]
    fn an_account_is_the_same_however_it_is_written() {
        assert_eq!(plain(" np-1 23.4 "), "NP1234");
        for (text, there) in [
            ("np-1 23.4", true),
            ("Familie Adler, Konto NP-1234", true),
            ("Konto NP 1234 (Adler)", true),
            ("NP-1234-7", false),
            ("7-NP-1234", false),
            ("NP-12345", false),
            ("XNP-1234", false),
            ("NP-123", false),
        ] {
            assert_eq!(has_word(text, "NP1234"), there, "{text}");
        }
        assert!(!has_word("Haus 12", "12"));
        assert_eq!(plain("---"), "---");
    }

    #[test]
    fn what_a_book_had_more_of_is_not_called_whole() {
        let line = |amount: &str| json!({ "date": "2026-04-20", "at": 1, "received": amount, "currency": "EUR", "counterparty": "Kunde" });
        let file = json!({
            "laicai_office": 1, "as_of": "2026-01-02",
            "custodians": [{ "id": 1, "name": "Nordsee Privatbank" }],
            "private_holdings": [], "issuers": [], "instruments": [],
            "clients": [{ "cell": 1, "name": "Familie Adler", "base": "EUR", "custody": [{ "at": 1, "account": "NP-1", "cash": { "EUR": "0.00" } }],
                          "transactions": [line("1.00"), line("2.00"), line("3.00")] }],
        });
        let (world, setup) = crate::office::load(&file.to_string()).unwrap();
        let cell = CellId(1);
        let grant = laicai_flow::Grant::new("copilot", cell, &laicai_flow::Tool::ALL, u64::MAX, 1);
        let keys = crate::Keys {
            notary: [1; 32],
            pseudonyms: [2; 32],
        };
        let mut gateway = Gateway::new(world, grant, laicai_flow::Policy::shipped(), &keys);
        gateway.resume_book(&setup, &[]).unwrap();
        let fee = json!({ "id": 1, "custodian": 1, "reading": {
            "kind": "fee", "amount": "0.10", "currency": "EUR", "effective": "2026-05-15" } });
        let told = gateway.call(laicai_flow::Tool::ProposeBooking, &fee);
        assert_eq!(
            told.as_ref().unwrap()["data"]["status"],
            "reserved",
            "{told:?}"
        );
        let waiting = &gateway.reserved[&cell][&1];
        // And the reviewer is told, though there is no shape.
        for (most, told) in [
            (3, None),
            (2, Some(json!({ "shapes": [], "all_payments_read": false }))),
        ] {
            let found = gateway.found(cell, waiting, &mut gateway.past(cell, most));
            assert_eq!(found.completes, told);
        }
        let all = gateway.past(cell, 3);
        assert_eq!((all.payments.len(), all.whole), (3, true));
        // The latest are read first.
        let some = gateway.past(cell, 2);
        assert_eq!((some.payments.len(), some.whole), (2, false));
        assert_eq!(some.payments[0].amount.minor(), 200);
    }

    #[test]
    fn a_size_is_about_a_tenth_and_round() {
        let of = |minor| size(Money::from_minor(minor, Currency::EUR));
        assert_eq!(
            [0, 9, 99, 100, 900_000, 1_000_000].map(of),
            [1, 1, 5, 10, 50_000, 100_000]
        );
    }

    #[test]
    fn what_was_not_read_is_owned_up_to() {
        let fine = |n: usize| (0..n).map(Ok::<_, ()>);
        assert_eq!(read(fine(3), 3), (vec![0, 1, 2], true));
        assert_eq!(read(fine(4), 3), (vec![0, 1, 2], false));
        assert_eq!(read(fine(2).chain([Err(())]), 3), (vec![0, 1], false));
    }
}
