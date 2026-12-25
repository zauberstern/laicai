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
//! It is laid out twice: as the book was when the proposal was reserved,
//! which nothing booked later can change, and as it is now, together with
//! the client's other calls that wait. Two halves of a shape may have been
//! proposed before either was approved.

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::{Ledger, Posting, code};
use laicai_core::{CellId, Currency, CustodianId, InstrumentId, Money};
use laicai_gate::{self as gate, Event, chart};
use laicai_lens::shapes::{Payment, Rules, Shape, Shapes};
use serde_json::{Value, json};

use super::{Gateway, Held, Waiting, amount, date};
use crate::{World, iban};

/// How far back a payment is looked at, in days: the day of the latest line
/// a bank's statement had, and this many before it, each whole.
const DAYS: u64 = 30;

/// Payments on one day follow each other in the order they were booked. A
/// day has room for this many.
const A_DAY: u64 = 1 << 20;

/// The most movements read from each of the client's cash accounts, the
/// latest booked first. Only those of the window are laid out.
const READ: usize = 200_000;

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
    /// Whether a bank's statement has it. If not it came through the queue.
    stated: bool,
    date: u32,
    from: End,
    to: End,
    amount: Money,
    /// Who the statement says is at the other end, in its own words.
    said: Option<String>,
}

/// Every payment of a client, in the order they were booked.
#[derive(Debug, Default)]
pub(super) struct Past {
    payments: Vec<Booked>,
    /// The day of each statement line, with when the book learned of it.
    lines: Vec<(u64, u64)>,
    /// The same for the lines that name nobody.
    unnamed: Vec<(u64, u64)>,
    /// The first legs of what waits, by its number: when it was reserved.
    reserved: BTreeMap<u64, u64>,
    whole: bool,
}

/// What the reviewers are shown beside a brief.
#[derive(Clone, Debug, Default)]
pub(super) struct Found {
    /// The shapes, and whether everything was read. Nothing if there is
    /// nothing to say.
    completes: Option<Value>,
    /// Why a loop or a spread could not be looked for.
    unknown_payee: Option<&'static str>,
    /// How many payments of the window name nobody, and are in no shape.
    unnamed: usize,
}

impl Found {
    /// Whether there is something that has to be looked at: a shape, or
    /// that not everything could be read, and there may be one.
    pub(super) fn any(&self) -> bool {
        self.completes.is_some()
    }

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

impl Gateway {
    /// The shapes `waiting` would complete if it were approved, `past` being
    /// what [`Gateway::past`] has of its client.
    pub(super) fn found(&self, cell: CellId, waiting: &Waiting, past: &Past) -> Found {
        let Held::Known(reserved) = &waiting.held else {
            return Found::default();
        };
        let proposal = reserved.proposal();
        let ends = Ends::of(&self.world, cell);
        let Some((money, payees)) = ends.payees(&proposal.reading, &waiting.brief) else {
            return Found::default();
        };
        let is_call = matches!(proposal.reading, Event::CapitalCall { .. });
        let unknown_payee = if waiting.brief["accounts_that_could_not_be_read"].is_u64() {
            Some("the notice names an account that cannot be read")
        } else if is_call
            && waiting.brief["asks_payment_to"]
                .as_array()
                .is_none_or(Vec::is_empty)
        {
            Some("no document says where this is to be paid")
        } else {
            None
        };
        // A reservation that is gone can only be declined.
        let Some(&then) = past.reserved.get(&proposal.id) else {
            return Found::default();
        };
        let line = |(day, known): &(u64, u64)| (*known < then).then_some(*day);
        let latest = past.lines.iter().filter_map(line).max().unwrap_or(0);
        let begin = latest.saturating_sub(DAYS);
        let from = End::Client(proposal.at);
        let mut whole = past.whole;
        let mut shapes = Vec::new();
        let others = self.others(cell, proposal.id, &ends);
        for (until, others) in [(then, &[][..]), (u64::MAX, &others[..])] {
            let payments = past.window(begin, until, others);
            let (found, all) = shapes_of(&payments, &from, &payees, money);
            whole &= all;
            for (payee, shape) in found {
                // What a holding on file sent back and calls again has come
                // round a loop, and that is what such holdings do.
                if matches!(shape, Shape::Loop(_)) && matches!(payee, End::Holding(_)) {
                    continue;
                }
                let shown = self.shown(cell, &shape, &payments);
                if !shapes.contains(&shown) {
                    shapes.push(shown);
                }
            }
        }
        let anything = !shapes.is_empty() || !whole;
        Found {
            completes: anything.then(|| json!({ "shapes": shapes, "all_payments_read": whole })),
            unknown_payee,
            unnamed: past.unnamed.iter().filter(|(day, _)| *day >= begin).count(),
        }
    }

    /// The client's other calls that wait for a person, as if they were paid.
    fn others(&self, cell: CellId, but: u64, ends: &Ends<'_>) -> Vec<Booked> {
        let waiting = self.reserved.get(&cell).into_iter().flatten();
        waiting
            .filter(|(id, _)| **id != but)
            .filter_map(|(_, w)| match &w.held {
                Held::Known(reserved) if reserved.is_open(self.book()) => {
                    Some((reserved.proposal(), &w.brief))
                }
                _ => None,
            })
            .filter_map(|(proposal, brief)| {
                let Event::CapitalCall {
                    fund,
                    amount,
                    effective,
                } = &proposal.reading
                else {
                    return None;
                };
                let (_, mut payees) = ends.payees(&proposal.reading, brief)?;
                // Which of several it would be paid to is not known.
                let to = if payees.len() == 1 {
                    payees.pop_first()?
                } else {
                    End::Holding(ends.one_holding(*fund))
                };
                Some(Booked {
                    known: u64::MAX,
                    stated: false,
                    date: *effective,
                    from: End::Client(proposal.at),
                    to,
                    amount: *amount,
                    said: None,
                })
            })
            .collect()
    }

    /// The client's payments that have somebody at the other end: money
    /// brought or taken out where the statement says who by or to, and what
    /// private holdings called or sent.
    pub(super) fn past(&self, cell: CellId) -> Past {
        let ends = Ends::of(&self.world, cell);
        let accounts: Vec<_> = self
            .book()
            .accounts_between(chart::of(cell))
            .filter(|a| a.code == code::CASH)
            .filter_map(|a| Some((a.id, a.ledger.as_currency()?)))
            .collect();
        let mut past = Past {
            whole: true,
            ..Past::default()
        };
        let mut movements = Vec::new();
        for (cash, currency) in accounts {
            let (read, whole) = read(self.world.book.postings_of(cash), READ);
            past.whole &= whole;
            movements.extend(read.into_iter().map(|posting| (posting, cash, currency)));
        }
        movements.sort_by_key(|(posting, ..)| (posting.timestamp, posting.transfer));
        // A payment between two of the client's own accounts may be on both
        // statements, and is one payment. It is on neither for sure: one may
        // name nobody, or not have come yet.
        let mut on_the_payers = BTreeMap::new();
        for (posting, cash, currency) in &movements {
            let known = posting.timestamp;
            let stated = posting.transfer.0 < PROPOSED;
            let day = days(posting.effective);
            if stated {
                past.lines.push((day, known));
            }
            let mine = End::Client(chart::custodian_of(*cash));
            let paid = posting.debit == *cash;
            let (other, said) = match self.other_end(posting, paid, *currency, &ends) {
                Other::Nobody => continue,
                Other::Unsaid => {
                    past.unnamed.push((day, known));
                    continue;
                }
                Other::Is(end, said) => (end, said),
            };
            let minor = i128::try_from(posting.amount).unwrap_or(i128::MAX);
            let between = matches!(other, End::Client(_));
            let (from, to) = if paid { (mine, other) } else { (other, mine) };
            if between {
                let key = (from.clone(), to.clone(), currency.code(), posting.amount);
                let lines: &mut (u64, u64) = on_the_payers.entry(key).or_default();
                // The first line of a pair is the payment, the second is not.
                let (this, that) = if paid {
                    (&mut lines.0, &mut lines.1)
                } else {
                    (&mut lines.1, &mut lines.0)
                };
                if *that > 0 {
                    *that -= 1;
                    continue;
                }
                *this += 1;
            }
            past.payments.push(Booked {
                known,
                stated,
                date: posting.effective,
                amount: Money::from_minor(minor, *currency),
                from,
                to,
                said,
            });
        }
        for ((whose, id), legs) in gate::still_open(self.book()) {
            if let Some(first) = legs.iter().map(|leg| leg.timestamp).min()
                && whose == cell
            {
                past.reserved.insert(id, first);
            }
        }
        past
    }

    /// Who is at the other end of a movement of the client's cash. Dividends
    /// and trades have nobody: their money comes from and goes to a market.
    fn other_end(
        &self,
        posting: &Posting,
        paid: bool,
        currency: Currency,
        ends: &Ends<'_>,
    ) -> Other {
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
                    Some(said) => Other::Is(ends.end(said), Some(said.clone())),
                },
            },
            code::PAID_IN | code::DISTRIBUTED => {
                Other::Is(End::Holding(ends.one_holding(chart::sub_of(id))), None)
            }
            _ => Other::Nobody,
        }
    }

    /// A shape as a reviewer reads it.
    fn shown(&self, cell: CellId, shape: &Shape, past: &[(u64, Booked)]) -> Value {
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
            .filter_map(|n| past.get(usize::try_from(n).ok()?))
            .map(|(_, p)| {
                let mut row = json!({
                    "date": date(p.date), "amount": amount(p.amount),
                    "currency": p.amount.currency().code(),
                    "from": self.named(cell, &p.from, p), "to": self.named(cell, &p.to, p),
                });
                if p.known == u64::MAX {
                    row["waits_too"] = json!(true);
                }
                row
            })
            .collect();
        let mut shown = json!({ "shape": name, "says": says, "payments": payments });
        if more > 0 {
            shown["and_earlier_ones"] = json!(more);
        }
        shown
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

/// Who a movement of cash is with.
enum Other {
    /// It is no payment.
    Nobody,
    /// It is one, and the statement does not say.
    Unsaid,
    /// This end, in the statement's words if it has any.
    Is(End, Option<String>),
}

/// Who is who, as far as the office file says.
struct Ends<'a> {
    world: &'a World,
    /// The client's own accounts, as [`plain`] writes them.
    own: BTreeMap<String, CustodianId>,
}

impl Ends<'_> {
    fn of(world: &World, cell: CellId) -> Ends<'_> {
        let own = world
            .accounts
            .iter()
            .filter(|(_, (whose, _))| *whose == cell);
        Ends {
            world,
            own: own
                .map(|(account, (_, at))| (plain(account), *at))
                .collect(),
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
        match self.holding_paid_at(&plain) {
            Some(holding) => End::Holding(self.one_holding(holding)),
            None => End::Account(plain),
        }
    }

    /// The first holding on file that is paid into `account`.
    fn holding_paid_at(&self, account: &str) -> Option<InstrumentId> {
        let mut holdings = self.world.private.iter();
        holdings
            .find(|(_, holding)| holding.pay_to.iter().any(|a| a == account))
            .map(|(id, _)| *id)
    }

    /// `fund`, or the first holding that shares an account with it, or with
    /// one that does: money paid to one account is paid to one party.
    fn one_holding(&self, fund: InstrumentId) -> InstrumentId {
        let mut one = fund;
        loop {
            let accounts = self.world.private.get(&one).map(|h| &h.pay_to[..]);
            let accounts = accounts.unwrap_or_default().iter();
            let first = accounts.filter_map(|a| self.holding_paid_at(a)).min();
            match first {
                Some(first) if first < one => one = first,
                _ => return one,
            }
        }
    }
}

/// The IBAN `account` has in it, if it has one; else its letters and
/// digits, in capitals. Statements write one account in many ways.
fn plain(account: &str) -> String {
    if let [iban] = &iban::found(account).valid[..] {
        return iban.clone();
    }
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

impl Past {
    /// The payments made on the day `begin` or later that the book knew of
    /// before `until`, and `others` after them, each with the time it is
    /// taken to have been made at, in order.
    ///
    /// A bank's statement says when a payment was made. What a proposal says
    /// of that is the proposer's word, who could put a payment out of reach
    /// with it; so what came through the queue counts as made on the day of
    /// the latest statement line there was when it was booked.
    fn window(&self, begin: u64, until: u64, others: &[Booked]) -> Vec<(u64, Booked)> {
        let mut lines = self.lines.iter().peekable();
        let mut latest = 0;
        let mut payments = Vec::new();
        for p in self
            .payments
            .iter()
            .filter(|p| p.known < until)
            .chain(others)
        {
            while let Some((day, _)) = lines.next_if(|(_, known)| *known <= p.known.min(until)) {
                latest = latest.max(*day);
            }
            let day = if p.stated { days(p.date) } else { latest };
            if day >= begin {
                payments.push((day * A_DAY, p.clone()));
            }
        }
        payments.sort_by_key(|(time, _)| *time);
        // The first of a day stands at its beginning, and none before the
        // one booked earlier.
        let mut before = 0;
        for (time, _) in &mut payments {
            before = (before + 1).max(*time);
            *time = before;
        }
        payments
    }
}

/// What a payment of `money` from one end to each of `payees` would
/// complete after `past`, and whether all of it could be looked at. The
/// shapes number the payments by their place in `past`.
fn shapes_of<'a>(
    past: &[(u64, Booked)],
    from: &End,
    payees: &'a BTreeSet<End>,
    money: Money,
) -> (Vec<(&'a End, Shape)>, bool) {
    let mut ends: BTreeMap<&End, u32> = BTreeMap::new();
    let mut number = |end| {
        let next = u32::try_from(ends.len()).unwrap_or(u32::MAX);
        *ends.entry(end).or_insert(next)
    };
    let payment = |time, from, to, money: Money| Payment {
        time,
        from,
        to,
        currency: Ledger::currency(money.currency()).0,
        amount: money.minor().unsigned_abs(),
    };
    let mut shapes = Shapes::new(RULES);
    let (mut now, mut whole) = (0, true);
    for (time, booked) in past {
        let (from, to) = (number(&booked.from), number(&booked.to));
        whole &= shapes.add(payment(*time, from, to, booked.amount)).is_ok();
        now = time + 1;
    }
    let from = number(from);
    // Of those the client never had to do with one stands for all: no loop
    // and no spread goes through them, and what is gathered is the same.
    let known = u32::try_from(ends.len()).unwrap_or(u32::MAX);
    let (mut old, new): (Vec<&End>, Vec<&End>) =
        payees.iter().partition(|end| ends.contains_key(end));
    whole &= old.len() <= PAYEES;
    old.truncate(PAYEES);
    old.extend(new.first());
    let mut found = Vec::new();
    for payee in old {
        let to = ends.get(payee).copied().unwrap_or(known);
        let Ok(seen) = shapes.look(payment(now, from, to, money)) else {
            return (found, false);
        };
        whole &= seen.loops_to == RULES.longest_loop && seen.spreads_whole && seen.gathered_whole;
        found.extend(seen.shapes.into_iter().map(|shape| (payee, shape)));
    }
    (found, whole)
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
        let account = "GB82WEST12345698765432";
        for written in [
            "gb82 west 1234 5698 7654 32",
            "Max Muster, IBAN GB82-WEST-12345698765432",
        ] {
            assert_eq!(plain(written), account, "{written}");
        }
        assert_eq!(plain("---"), "---");
    }

    #[test]
    fn what_was_not_read_is_owned_up_to() {
        let fine = |n: usize| (0..n).map(Ok::<_, ()>);
        assert_eq!(read(fine(3), 3), (vec![0, 1, 2], true));
        assert_eq!(read(fine(4), 3), (vec![0, 1, 2], false));
        assert_eq!(read(fine(2).chain([Err(())]), 3), (vec![0, 1], false));
    }
}
