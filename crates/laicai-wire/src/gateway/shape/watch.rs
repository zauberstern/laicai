//! How much of a payment can have come from an account the office watches.
//!
//! The office file may list accounts somebody has to look at: one a court
//! froze, one a bank warned of. If a payment that waits would go to one,
//! or if money from one reached the client before it, the reviewers are
//! told, and how much of the payment that can be at most.
//!
//! The figure is [`laicai_lens::trace`]'s: all of the client's cash in the
//! payment's currency, in the order it moved, and the largest amount that
//! can have come through to this payment. The client is one party whatever
//! the bank, and began with nothing the book does not have, so what they
//! have spent since cannot still be there. The least it can be is nothing
//! in all but odd cases, and is not given.
//!
//! Everything uncertain is taken so that the figure is no smaller for it.
//! Of one day what came in is first and what went out last; what came
//! through the queue came in at the very beginning and went out at the
//! very end; other payments that wait are not taken off.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{Currency, Money};
use laicai_lens::trace::{Paid, Trace, Untraceable};
use serde_json::{Value, json};

use super::{End, Ends, amount};
use crate::World;

/// A movement of the client's cash, with a payment or without one.
#[derive(Clone, Debug)]
pub(super) struct Moved {
    /// The day it was made and, of a day, what came in before what went
    /// out. What came through the queue has no day of its own.
    pub(super) turn: (u64, u8),
    /// Whether the client paid it.
    pub(super) paid: bool,
    /// Who the other end is, or nobody for a trade, a dividend and what the
    /// client began with.
    pub(super) other: Option<End>,
    pub(super) minor: i128,
    pub(super) currency: Currency,
}

impl Moved {
    /// The turn of a movement on `day`, or of one without a day.
    pub(super) fn turn(day: Option<u64>, paid: bool) -> (u64, u8) {
        match (day, paid) {
            (Some(day), paid) => (day, u8::from(paid)),
            (None, false) => (0, 0),
            (None, true) => (u64::MAX, 1),
        }
    }
}

/// The accounts on the list, by who they belong to, each with its account
/// as the file has it and why it is there. The client's own are no news to
/// anybody and would mark all they have.
pub(super) fn listed(world: &World, ends: &Ends) -> BTreeMap<End, (String, String)> {
    let all = world.watched.iter().map(|(account, why)| {
        let said = (account.clone(), why.clone());
        (ends.end(account), said)
    });
    all.filter(|(end, _)| !matches!(end, End::Client(_)))
        .collect()
}

/// What `payees` and `money` have to do with the accounts on the list, or
/// nothing if that is nothing.
pub(super) fn look(
    list: &BTreeMap<End, (String, String)>,
    cash: &[Moved],
    payees: &BTreeSet<End>,
    money: Money,
) -> Option<Value> {
    let row = |end: &End| {
        let (account, why) = &list[end];
        json!({ "account": account, "why": why })
    };
    let pays: Vec<Value> = payees
        .iter()
        .filter(|payee| list.contains_key(payee))
        .map(row)
        .collect();
    let mut cash: Vec<&Moved> = cash
        .iter()
        .filter(|m| m.currency == money.currency())
        .collect();
    let sent: BTreeSet<&End> = cash
        .iter()
        .filter(|m| !m.paid)
        .filter_map(|m| m.other.as_ref())
        .filter(|end| list.contains_key(end))
        .collect();
    cash.sort_by_key(|m| m.turn);
    let from: Vec<(Value, Option<u64>)> = if sent.is_empty() {
        Vec::new()
    } else {
        let sent: Vec<&End> = sent.into_iter().collect();
        let each = sent
            .iter()
            .map(|end| (row(end), most(&cash, &[*end], money)));
        let mut each: Vec<_> = each.collect();
        if sent.len() > 1 {
            each.push((json!({}), most(&cash, &sent, money)));
        }
        each
    };
    let from: Vec<Value> = from
        .into_iter()
        .filter(|(_, most)| *most != Some(0))
        .map(|(mut row, most)| {
            if row.get("account").is_none() {
                row["of_all_of_these"] = json!(true);
            }
            match most {
                Some(most) => {
                    let most = Money::from_minor(most.into(), money.currency());
                    row["no_more_than"] = json!(amount(most));
                }
                None => row["could_not_be_worked_out"] = json!(true),
            }
            row
        })
        .collect();
    let mut found = json!({});
    if !pays.is_empty() {
        found["pays"] = json!(pays);
    }
    if !from.is_empty() {
        found["can_have_come_from"] = json!(from);
        found["currency"] = json!(money.currency().code());
    }
    (!pays.is_empty() || !from.is_empty()).then_some(found)
}

/// The most of a payment of `money`, made after all of `cash`, that can
/// have come from `marked`.
fn most(cash: &[&Moved], marked: &[&End], money: Money) -> Option<u64> {
    // The client, whoever this payment is to, and the other side of trades.
    const CLIENT: u32 = 0;
    const PAYEE: u32 = 1;
    const MARKET: u32 = 2;
    let mut numbers: BTreeMap<&End, u32> = BTreeMap::new();
    let mut payments = Vec::with_capacity(cash.len() + 1);
    for moved in cash {
        let new = 3 + u32::try_from(numbers.len()).ok()?;
        let other = match &moved.other {
            Some(end) => *numbers.entry(end).or_insert(new),
            None => MARKET,
        };
        let (from, to) = if moved.paid {
            (CLIENT, other)
        } else {
            (other, CLIENT)
        };
        let amount = u64::try_from(moved.minor).ok()?;
        payments.push(Paid { from, to, amount });
    }
    payments.push(Paid {
        from: CLIENT,
        to: PAYEE,
        amount: u64::try_from(money.minor()).ok()?,
    });
    let marked: BTreeSet<u32> = marked
        .iter()
        .filter_map(|end| numbers.get(end))
        .copied()
        .collect();
    let opening = BTreeMap::from([(CLIENT, 0)]);
    let trace = match Trace::new(payments.clone(), &opening) {
        // The days of the statements have them pay what they had not got
        // yet. Then what they held is not known.
        Err(Untraceable::Overdrawn(_)) => Trace::new(payments, &BTreeMap::new()),
        trace => trace,
    };
    trace.ok()?.bounds(&marked, PAYEE).ok().map(|b| b.most)
}
