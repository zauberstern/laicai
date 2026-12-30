//! What shape a payment completes among the client's payments before it.
//!
//! Money that is being laundered goes round, spreads out and is gathered
//! in again. When a proposal would send money out, the client's booked
//! payments are laid out as a graph and [`laicai_lens::shapes`] is asked
//! which of those shapes this one would complete. The reviewer is shown
//! the payments that make it. It is a reason to look, and no more: rent
//! collected from three tenants and passed on to a bank is a gathering.
//!
//! The agent is not told, neither that there is a shape nor that there is
//! none. It talks to the client, and in many places telling a client that
//! their payment looks like laundering is an offence of its own; and that
//! a sealed notice names an account the client has dealt with before is
//! something the notice says.
//!
//! So nothing happens when the agent proposes. The graph is laid out each
//! time a person looks at the proposal, and nothing is logged where an
//! agent's receipt could show it.
//!
//! A payment may also be one that was made already: a reminder of a call
//! reads like another call. So the reviewer is shown what went to the same
//! payee in the same amount, too, and what waits to.
//!
//! The graph is laid out twice: as the book was when the proposal was reserved,
//! which nothing booked later can change, and as it is now, together with
//! the client's other calls that wait. Two halves of a shape may have been
//! proposed before either was approved.

use core::ops::Range;
use std::collections::{BTreeMap, BTreeSet};

use laicai_book::{Ledger, Posting, code};
use laicai_core::{AccountId, CellId, Currency, CustodianId, InstrumentId, Money};
use laicai_gate::{self as gate, Event, chart};
use laicai_lens::shapes::{GATHERED_FROM, Payment, Rules, Shape, Shapes};
use serde_json::{Value, json};

use super::{Gateway, Held, Waiting, amount, date};
use crate::{World, iban};

mod watch;

use watch::{Cash, List, Moved};

/// How far back a payment is looked at, in days: the day of the latest line
/// a bank's statement had, and this many before it, each whole.
const DAYS: u64 = 30;

/// Payments on one day follow each other in the order they were booked. A
/// day has room for this many.
const A_DAY: u64 = 1 << 20;

/// The most movements read from each of the client's cash accounts, the
/// latest booked first. Only those of the window are laid out.
pub(super) const READ: usize = 200_000;

/// The most accounts a notice names that are looked at, of those the client
/// has had to do with.
const PAYEES: usize = 16;

/// The most payments of one shape that are listed.
const LISTED: usize = 50;

/// What the window lets through is all in reach, so the search has no
/// window of its own.
const RULES: Rules = Rules {
    within: u64::MAX,
    spread_within: u64::MAX,
    longest_loop: 6,
    steps: 20_000,
};

/// Transfers from here on were proposed and approved; those below are the
/// office file's.
const PROPOSED: u128 = 1 << 80;

/// How many graphs are kept for the next proposal to ask of.
const GRAPHS: usize = 16;

/// Who is at one end of a payment, as the client's books can tell.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum End {
    /// The client, at one of their banks.
    Client(CustodianId),
    /// A private holding, by whichever of its accounts.
    Holding(InstrumentId),
    /// An account number, as the statement or the notice has it, without
    /// its blanks and in capitals.
    Account(String),
    /// Whoever a fee goes to, which nothing says.
    Unnamed,
}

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

/// Which of the payments a graph has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Part {
    /// Those made on this day or later,
    begin: u64,
    /// among the first so many that were booked, with so many lines known,
    first: (usize, usize),
    /// and of those only the ones in this currency of so much or more,
    least: Option<(Currency, i128)>,
    /// with the client one party whatever the bank. Money that came in at
    /// one bank and leaves by another has come round and is passed on all
    /// the same, and what went between the two is no matter. For a spread
    /// the banks are what it goes through.
    as_one: bool,
}

/// A graph to ask of, and which payment each of its numbers is.
#[derive(Debug)]
struct Graph {
    shapes: Shapes,
    /// By number, with the time it is taken to have been made at.
    payments: Vec<(u64, usize)>,
    ends: BTreeMap<End, u32>,
    /// By number: the call that waits, if an end is only there because that
    /// call would pay it.
    only: Vec<Option<u64>>,
    /// The time after the last of them.
    now: u64,
    whole: bool,
}

/// What the reviewers are shown beside a brief.
#[derive(Clone, Debug, Default)]
pub(super) struct Found {
    /// The shapes, and whether everything was read. Nothing if there is
    /// nothing to look at.
    pub(super) completes: Option<Value>,
    /// Why a loop or a spread could not be looked for.
    unknown_payee: Option<&'static str>,
    /// How many payments of the window name nobody, and are in no shape.
    unnamed: usize,
}

impl Found {
    /// Adds what was found to what a reviewer is shown, or to the record of
    /// what they were.
    pub(super) fn add_to(&self, shown: &mut Value) {
        if let Some(completes) = &self.completes {
            shown["completes"] = completes.clone();
        }
        if let Some(why) = self.unknown_payee {
            shown["loops_not_looked_for"] = json!(why);
        }
        if self.unnamed > 0 {
            shown["payments_that_name_nobody"] = json!(self.unnamed);
        }
    }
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
    /// The shapes `waiting` would complete if it were approved, `past` being
    /// what [`Gateway::past`] has of its client.
    pub(super) fn found(&self, cell: CellId, waiting: &Waiting, past: &mut Past) -> Found {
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
        let anything = !shapes.is_empty() || !whole || watched.is_some() || !again.is_empty();
        let completes = anything.then(|| {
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
            found
        });
        Found {
            completes,
            unknown_payee,
            unnamed: past.unnamed.iter().filter(|(day, _)| *day >= begin).count(),
        }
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

    /// The client's payments that have somebody at the other end: money
    /// brought or taken out where the statement says who by or to, and what
    /// private holdings called or sent. `most` movements are read of each
    /// cash account.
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
    /// What went to the payee of a call already, or waits to, and may be
    /// this call: the same amount, on whatever day. A reminder of a call that
    /// was paid looks like another call, and the day it is due is the
    /// proposer's word.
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

/// Whom a call would pay, in all the ways the books may have them.
struct SamePayee<'a> {
    /// The accounts its notice asks to be paid to.
    ends: &'a BTreeSet<End>,
    /// The holding that calls. A second notice with another account is
    /// from the same one.
    fund: InstrumentId,
    /// The words of its name: statements often have nothing else.
    name: Vec<String>,
    /// Names on file of others that have this one in them, as Fonds III has
    /// Fonds II.
    longer: Vec<Vec<String>>,
}

impl SamePayee<'_> {
    fn of<'a>(
        world: &World,
        ends: &Ends,
        fund: InstrumentId,
        payees: &'a BTreeSet<End>,
    ) -> SamePayee<'a> {
        let name = world
            .private
            .get(&fund)
            .map(|holding| spelled(&holding.name));
        let (name, fund) = (name.unwrap_or_default(), ends.one_holding(fund));
        let others = world.private.iter();
        let others = others.filter(|(id, _)| ends.one_holding(**id) != fund);
        let others = others.map(|(_, holding)| spelled(&holding.name));
        SamePayee {
            ends: payees,
            fund,
            longer: others
                .filter(|other| names(other, &name) && !names(&name, other))
                .collect(),
            name,
        }
    }

    fn is_of(&self, payment: &Booked) -> bool {
        let said = payment.said.as_ref();
        self.ends.contains(&payment.to)
            || payment.to == End::Holding(self.fund)
            || payment.fund == Some(self.fund)
            || said.is_some_and(|said| self.is_named_in(&spelled(said)))
    }

    /// Whether the name stands there, and not only as a part of a longer one.
    fn is_named_in(&self, said: &[String]) -> bool {
        if !names(said, &self.name) {
            return false;
        }
        // Whole words first: in "Fonds II Investition" there is no Fonds III,
        // though the letters are there in a row.
        let mut rest = said.to_vec();
        for other in &self.longer {
            while let Some(at) = stands_at(&rest, other) {
                rest.splice(at, [" ".to_owned()]);
            }
        }
        if stands_at(&rest, &self.name).is_some()
            || !self.longer.iter().any(|other| names(said, other))
        {
            return true;
        }
        // A bank that leaves out every blank has only the letters.
        let mut run = as_one_letter(&rest.concat());
        for other in &self.longer {
            run = run.replace(&as_one_letter(&other.concat()), " ");
        }
        names(&[run], &self.name)
    }
}

/// Which whole words of `text`, one after the other, are `name`, wherever
/// either has its blanks.
fn stands_at(text: &[String], name: &[String]) -> Option<Range<usize>> {
    let name = as_one_letter(&name.concat());
    if name.is_empty() {
        return None;
    }
    (0..text.len()).find_map(|first| {
        let mut run = String::new();
        for (at, word) in text.iter().enumerate().skip(first) {
            run.push_str(word);
            let so_far = as_one_letter(&run);
            if so_far == name {
                return Some(first..at + 1);
            }
            if so_far.len() > name.len() {
                break;
            }
        }
        None
    })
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

/// Whether two shapes are the same payments, in whatever order.
fn same(one: &Value, other: &Value) -> bool {
    let rows = |shape: &Value| {
        let mut rows: Vec<_> = shape.as_array().into_iter().flatten().collect();
        rows.sort_by_cached_key(ToString::to_string);
        rows.into_iter().cloned().collect::<Vec<_>>()
    };
    rows(one) == rows(other)
}

/// Who a movement of cash is with.
enum Other {
    /// It is no payment.
    Nobody,
    /// It is one, and the statement does not say.
    Unsaid,
    /// This end, in the statement's words if it has any; or any of these,
    /// where a notice named several.
    Is(Vec<End>, Option<String>),
}

/// Who is who, as far as the office file says.
struct Ends {
    cell: CellId,
    /// The client's name, as [`plain`] writes it.
    client: String,
    /// The words of it, as [`spelled`] writes them.
    name: Vec<String>,
    /// The client's own accounts, as [`plain`] writes them.
    own: BTreeMap<String, CustodianId>,
    /// The holding each account on file is paid for, and for each holding
    /// the first of those it shares an account with, directly or through
    /// others: money paid to one account is paid to one party.
    paid_at: BTreeMap<String, InstrumentId>,
    one: BTreeMap<InstrumentId, InstrumentId>,
}

impl Ends {
    fn of(world: &World, cell: CellId) -> Ends {
        let own = world
            .accounts
            .iter()
            .filter(|(_, (whose, _))| *whose == cell);
        let mut paid_at: BTreeMap<String, InstrumentId> = BTreeMap::new();
        let mut one: BTreeMap<InstrumentId, InstrumentId> = BTreeMap::new();
        for (id, holding) in &world.private {
            one.insert(*id, *id);
            for account in &holding.pay_to {
                let there = *paid_at.entry(account.clone()).or_insert(*id);
                let (here, there) = (one[id], one[&there]);
                let (first, other) = (here.min(there), here.max(there));
                for joined in one.values_mut().filter(|j| **j == other) {
                    *joined = first;
                }
            }
        }
        let client = world.clients.get(&cell);
        Ends {
            cell,
            client: client.map(|c| plain(&c.name)).unwrap_or_default(),
            name: client.map(|c| spelled(&c.name)).unwrap_or_default(),
            own: own
                .map(|(account, (_, at))| match &iban::found(account).valid[..] {
                    [iban] => (iban.clone(), *at),
                    _ => (plain(account), *at),
                })
                .collect(),
            paid_at,
            one,
        }
    }

    /// How much `reading` pays, and to whom, if it sends money out. `brief`
    /// has the accounts its notice names.
    fn payees(&self, reading: &Event, brief: &Value) -> Option<(Money, BTreeSet<End>)> {
        match reading {
            Event::CapitalCall { fund, amount, .. } => {
                let asked = brief["asks_payment_to"].as_array().into_iter().flatten();
                let asked = asked.filter_map(Value::as_str);
                let mut to: BTreeSet<End> = asked.map(|account| self.end(account)).collect();
                if to.is_empty() {
                    to.insert(End::Holding(self.one_holding(*fund)));
                }
                Some((*amount, to))
            }
            Event::Fee { amount, .. } => Some((*amount, BTreeSet::from([End::Unnamed]))),
            _ => None,
        }
    }

    /// Whose account this is.
    fn end(&self, account: &str) -> End {
        let plain = plain(account);
        if let Some(at) = self.own.get(&plain) {
            return End::Client(*at);
        }
        match self.paid_at.get(&plain) {
            Some(holding) => End::Holding(self.one_holding(*holding)),
            None => End::Account(plain),
        }
    }

    /// Whose accounts are named in what a statement says of the other end,
    /// or that itself where none is.
    fn named_in(&self, said: &str) -> Vec<End> {
        let ibans = iban::found(said).valid;
        let (own, others): (Vec<End>, Vec<End>) = ibans
            .iter()
            .map(|account| self.end(account))
            .partition(|end| matches!(end, End::Client(_)));
        if !others.is_empty() {
            return others
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
        }
        // The longest, since one account may begin as another does.
        let word = self.own.iter().filter(|(own, _)| has_word(said, own));
        let word = word.max_by_key(|(own, _)| own.len());
        let (account, at) = match (&own[..], word) {
            ([own, ..], _) => (ibans[0].as_str(), own.clone()),
            ([], Some((account, at))) => (account.as_str(), End::Client(*at)),
            ([], None) => return vec![self.end(said)],
        };
        // "Kunde A, auf Konto NP-1" says where it went and who paid it.
        let mut rest = plain(said).replacen(account, "", 1);
        for word in [&*self.client, "IBAN", "KONTO"] {
            rest = rest.replacen(word, "", 1);
        }
        if rest.chars().any(char::is_alphanumeric) {
            vec![at, End::Account(plain(said))]
        } else {
            vec![at]
        }
    }

    /// Whether what a statement says has an account of the client's anywhere
    /// in it, if only as a part of something longer, or every word of their
    /// name. Less than three characters are no account.
    fn mentions(&self, said: &str) -> bool {
        let named = names(&spelled(said), &self.name);
        let said = plain(said);
        let mut own = self.own.keys().filter(|own| own.chars().count() >= 3);
        named || own.any(|own| said.contains(own.as_str()))
    }

    fn one_holding(&self, fund: InstrumentId) -> InstrumentId {
        self.one.get(&fund).copied().unwrap_or(fund)
    }
}

/// The letters and digits of `account`, in capitals. Statements write one
/// account in many ways.
fn plain(account: &str) -> String {
    let plain: String = account
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect();
    if plain.is_empty() {
        account.to_owned()
    } else {
        plain
    }
}

/// The words of `text` in capitals and without accents.
fn spelled(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    for c in text.chars().flat_map(char::to_uppercase) {
        let last = words.last_mut().expect("there is one from the start");
        match c {
            'Æ' => last.push_str("AE"),
            'Œ' => last.push_str("OE"),
            'ẞ' => last.push_str("SS"),
            '\u{300}'..='\u{36f}' => {}
            c if c.is_alphanumeric() => last.push(without_accent(c)),
            _ if last.is_empty() => {}
            _ => words.push(String::new()),
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// A capital of the Latin alphabet without what is written over, under or
/// through it, and any other letter as it is.
fn without_accent(c: char) -> char {
    const LETTERS: [(char, &str); 19] = [
        ('A', "ÀÁÂÃÄÅĀĂĄǍ"),
        ('C', "ÇĆĈĊČ"),
        ('D', "ÐĎĐ"),
        ('E', "ÈÉÊËĒĔĖĘĚ"),
        ('G', "ĜĞĠĢ"),
        ('H', "ĤĦ"),
        ('I', "ÌÍÎÏĨĪĬĮİ"),
        ('J', "Ĵ"),
        ('K', "Ķ"),
        ('L', "ĹĻĽĿŁ"),
        ('N', "ÑŃŅŇ"),
        ('O', "ÒÓÔÕÖØŌŎŐƠ"),
        ('R', "ŔŖŘ"),
        ('S', "ŚŜŞŠȘ"),
        ('T', "ŢŤŦȚ"),
        ('U', "ÙÚÛÜŨŪŬŮŰŲƯ"),
        ('W', "Ŵ"),
        ('Y', "ÝŶŸ"),
        ('Z', "ŹŻŽ"),
    ];
    match c {
        c if c.is_ascii() => c,
        // Vietnamese has its own.
        '\u{1ea0}'..='\u{1eb7}' => 'A',
        '\u{1eb8}'..='\u{1ec7}' => 'E',
        '\u{1ec8}'..='\u{1ecb}' => 'I',
        '\u{1ecc}'..='\u{1ee3}' => 'O',
        '\u{1ee4}'..='\u{1ef1}' => 'U',
        '\u{1ef2}'..='\u{1ef9}' => 'Y',
        c => {
            let plain = LETTERS.iter().find(|(_, with)| with.contains(c));
            plain.map_or(c, |(plain, _)| *plain)
        }
    }
}

/// `word` without the second letter of those that some banks write as two:
/// Ä is A or AE and Å is A or AA, and a name can come in either way. An E of
/// its own after one goes as well, so Rüegg is RUGG and so is RUEEGG.
fn as_one_letter(word: &str) -> String {
    let mut one = String::with_capacity(word.len());
    for c in word.chars() {
        match (one.chars().next_back(), c) {
            (Some('A' | 'O' | 'U'), 'E') | (Some('A'), 'A') => {}
            _ => one.push(c),
        }
    }
    one
}

/// Whether `text` has every word of `name`, both as [`spelled`] writes them.
/// Banks put blanks where there are none and leave out others. So the whole
/// name may stand anywhere, and so may each of its words that is no shorter
/// than four letters: a shorter one is in too much else.
fn names(text: &[String], name: &[String]) -> bool {
    let run = text.concat();
    let run_as_one = as_one_letter(&run);
    let stands = |word: &str, run: &str| word.chars().count() >= 4 && run.contains(word);
    let within = |word: &str| stands(word, &run) || stands(&as_one_letter(word), &run_as_one);
    let alone = |word: &str| {
        let one = as_one_letter(word);
        text.iter().any(|said| as_one_letter(said) == one)
    };
    let whole = name.concat();
    !name.is_empty() && (within(&whole) || name.iter().all(|word| alone(word) || within(word)))
}

/// Whether `account`, as [`plain`] writes it, stands in `text` by itself and
/// not as a part of a longer number. Less than three characters are none.
fn has_word(text: &str, account: &str) -> bool {
    let apart = |c: char| !c.is_alphanumeric() && c != '-';
    let words: Vec<String> = text
        .split(apart)
        .map(|word| word.chars().filter(|c| c.is_alphanumeric()))
        .map(|word| word.flat_map(char::to_uppercase).collect())
        .collect();
    account.chars().count() >= 3
        && (0..words.len()).any(|first| {
            let mut left = account;
            for word in &words[first..] {
                match left.strip_prefix(word.as_str()) {
                    Some("") => return true,
                    Some(rest) => left = rest,
                    None => return false,
                }
            }
            false
        })
}

/// Up to `most` of `postings`, and whether that is all of them and none
/// failed to be read.
fn read<T, E>(postings: impl Iterator<Item = Result<T, E>>, most: usize) -> (Vec<T>, bool) {
    let mut taken = Vec::new();
    for posting in postings {
        match posting {
            Ok(posting) if taken.len() < most => taken.push(posting),
            _ => return (taken, false),
        }
    }
    (taken, true)
}

/// A round amount no more than a tenth of `money` and more than a
/// twenty-sixth, in its smallest unit: 1, 2 or 5 with noughts. Proposals of
/// about one size share it, and the graph it takes.
fn size(money: Money) -> i128 {
    let tenth = money.minor() / 10;
    let mut round = 1;
    while round <= tenth / 10 {
        round *= 10;
    }
    let of = [5, 2, 1].map(|n| n * round);
    of.into_iter().find(|size| *size <= tenth).unwrap_or(1)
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
    /// Which payments `part` has, each with the time it is taken to have
    /// been made at, in order.
    ///
    /// A bank's statement says when a payment was made. What a proposal says
    /// of that is the proposer's word, who also chooses when to propose. So
    /// what came through the queue is in the window from the latest
    /// statement line there was when it was booked, or from the next one if
    /// the statements then skip some days, or from the day it gives. In the
    /// window what went out is last of all, and what came in first of all.
    ///
    /// Statements have no hours. Of one day, what came in from others is
    /// taken first, then what went between the client's accounts, then what
    /// went out, so that money passed on the same day is followed whichever
    /// way the file lists it.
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

    /// The smaller payments in that a payment of `money` would pass on, if
    /// at least three have paid them.
    ///
    /// Of what others are sure to have paid in, the latest count, back to
    /// where they cover it. A gathering is not there any more once another
    /// payment covers it, so whatever may be no payment, or have come at
    /// another time, must not count as covering anything. It is taken to be
    /// there beside them: it can make a gathering and never hide one.
    ///
    /// Asks the graph of `part`, which has to be laid out.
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
    /// complete after those of `part`, with how many more of each shape
    /// there are than the one shown, and whether all of it could be looked
    /// at. The shapes number the payments by their place in `self`.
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

/// `end`, or the client where all of their banks are one party.
fn party(end: &End, as_one: bool) -> End {
    match end {
        End::Client(_) if as_one => End::Client(CustodianId(0)),
        end => end.clone(),
    }
}

fn payment(time: u64, from: u32, to: u32, money: Money) -> Payment {
    Payment {
        time,
        from,
        to,
        currency: Ledger::currency(money.currency()).0,
        amount: money.minor().unsigned_abs(),
    }
}

impl Graph {
    /// The number of `end`, met in a payment of the call `waits` or in one
    /// that is booked.
    fn number(&mut self, end: &End, waits: Option<u64>) -> u32 {
        if let Some(number) = self.ends.get(end) {
            let only = &mut self.only[*number as usize];
            *only = only.filter(|call| Some(*call) == waits);
            return *number;
        }
        let new = self.unknown();
        self.ends.insert(end.clone(), new);
        self.only.push(waits);
        new
    }

    /// The number of an end there is no payment of.
    fn unknown(&self) -> u32 {
        u32::try_from(self.ends.len()).unwrap_or(u32::MAX)
    }

    fn ask<'a>(
        &mut self,
        id: u64,
        from: &End,
        payees: &'a BTreeSet<End>,
        money: Money,
    ) -> (Vec<(&'a End, Shape, u64)>, bool) {
        let from = self.number(from, None);
        // Of those the client never had to do with one stands for all: no
        // loop and no spread goes through them, and what is gathered is the
        // same.
        let (mut old, new): (Vec<&End>, Vec<&End>) = payees.iter().partition(|end| {
            let number = self.ends.get(end).map(|n| self.only[*n as usize]);
            number.is_some_and(|only| only != Some(id))
        });
        let mut whole = self.whole && old.len() <= PAYEES;
        old.truncate(PAYEES);
        old.extend(new.first());
        let mut found = Vec::new();
        for payee in old {
            let to = self.ends.get(payee).copied().unwrap_or(self.unknown());
            let Ok(seen) = self.shapes.look(payment(self.now, from, to, money)) else {
                return (found, false);
            };
            whole &= seen.loops_to == RULES.longest_loop && seen.spreads_whole;
            for shape in seen.shapes {
                let like_it = match &shape {
                    Shape::Loop(_) => seen.loops.iter().sum::<u64>(),
                    Shape::Spread { .. } => seen.spreads.len() as u64,
                    // [`Past::gathering`] looks for these.
                    Shape::Gathering(_) => continue,
                };
                found.push((payee, self.renumbered(shape), like_it.saturating_sub(1)));
            }
        }
        (found, whole)
    }

    /// `shape` with the payments numbered as they are in [`Past`].
    fn renumbered(&self, shape: Shape) -> Shape {
        let of = |n: u64| {
            let at = usize::try_from(n).ok().and_then(|n| self.payments.get(n));
            at.map_or(u64::MAX, |(_, at)| *at as u64)
        };
        match shape {
            Shape::Loop(numbers) => Shape::Loop(numbers.into_iter().map(of).collect()),
            Shape::Gathering(numbers) => Shape::Gathering(numbers.into_iter().map(of).collect()),
            Shape::Spread { source, legs } => Shape::Spread {
                source,
                legs: legs.into_iter().map(|(a, b)| (of(a), b.map(of))).collect(),
            },
        }
    }
}

/// Days since the first of March of the year 0, for a day as `yyyymmdd`.
fn days(yyyymmdd: u32) -> u64 {
    let (year, month, day) = (
        u64::from(yyyymmdd / 10_000),
        u64::from(yyyymmdd / 100 % 100),
        u64::from(yyyymmdd % 100),
    );
    // Years begin in March, so that a leap day is a year's last.
    let year = if month > 2 {
        year
    } else {
        year.saturating_sub(1)
    };
    let month = if month > 2 { month - 3 } else { month + 9 };
    year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day.max(1) - 1
}

#[cfg(test)]
mod tests {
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
