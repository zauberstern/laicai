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
//! very end; other payments that wait are not taken off. What may have gone
//! to another bank of the client's has not left. If not all of the past was
//! read, nothing is taken to have been spent.
//!
//! Money that came in another currency is not followed through its
//! exchange. The reviewers are told that it came.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{Currency, Money};
use laicai_lens::trace::{Paid, Trace};
use serde_json::{Value, json};

use super::{End, Ends, amount, as_one_letter, plain, spelled};
use crate::World;

/// How many days may be between the two ends of a transfer from one of the
/// client's banks to another.
const ON_ITS_WAY: u64 = 7;

/// What banks may keep of such a transfer, in the smallest unit, or a
/// hundredth of it if that is more.
const CHARGE: i128 = 5_000;

/// The most amounts, and payments of each, that are held against one that
/// came in.
const AMOUNTS: usize = 64;

/// The most accounts that are each followed, those that sent the most. All
/// of them together always are.
const EACH: usize = 16;

/// The shortest name or number that is looked for inside what a statement
/// says.
const SHORTEST: usize = 3;

/// A movement of the client's cash, with a payment or without one.
#[derive(Clone, Debug)]
pub(super) struct Moved {
    /// The day it was made and, of a day, what came in before what went
    /// out. What came through the queue has no day of its own.
    pub(super) turn: (u64, u8),
    /// Whether the client paid it.
    pub(super) paid: bool,
    /// Which of the [`List`] sent it.
    pub(super) watched: BTreeSet<usize>,
    /// Whether nobody but the client is at the other end,
    pub(super) own: bool,
    /// or may be.
    pub(super) own_maybe: bool,
    /// Who else is, or nobody for a trade, a dividend and what the client
    /// began with.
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

struct Watched {
    /// As the office file has it.
    account: String,
    why: String,
    /// The same as [`plain`] writes it, and whose it is.
    plain: String,
    end: End,
}

/// The accounts on the office's list. The client's own are left out: they
/// are no news to anybody and would mark all they have.
pub(super) struct List {
    all: Vec<Watched>,
    /// By name or number, as [`key`] writes it.
    by_key: BTreeMap<String, usize>,
    longest: usize,
}

impl List {
    pub(super) fn of(world: &World, ends: &Ends) -> List {
        let all = world.watched.iter().map(|(account, why)| Watched {
            account: account.clone(),
            why: why.clone(),
            plain: plain(account),
            end: ends.end(account),
        });
        let all: Vec<Watched> = all.filter(|w| !matches!(w.end, End::Client(_))).collect();
        let keys = all.iter().map(|w| key(&spelled(&w.account)));
        let keys = keys.enumerate().map(|(at, key)| (key, at));
        let by_key: BTreeMap<String, usize> =
            keys.filter(|(key, _)| key.len() >= SHORTEST).collect();
        let longest = by_key.keys().map(String::len).max().unwrap_or(0);
        List {
            all,
            by_key,
            longest,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Which of the list are among `others`, or stand in what the statement
    /// said of them, in whole words.
    pub(super) fn named(&self, others: &[End], said: Option<&str>) -> BTreeSet<usize> {
        let is = |w: &Watched| match (&w.end, said) {
            // Another account of the same holding is another account.
            (End::Holding(_), Some(_)) => false,
            (end, _) => others.contains(end),
        };
        let all = self.all.iter().enumerate();
        let mut found: BTreeSet<usize> = all.filter(|(_, w)| is(w)).map(|(at, _)| at).collect();
        let words = said.map(spelled).unwrap_or_default();
        for first in 0..words.len() {
            let mut run = String::new();
            for word in &words[first..] {
                run += &as_one_letter(word);
                if run.len() > self.longest {
                    break;
                }
                found.extend(self.by_key.get(&run));
            }
        }
        found
    }

    fn row(&self, at: usize) -> Value {
        json!({ "account": self.all[at].account, "why": self.all[at].why })
    }
}

/// Words written as one, whichever way a bank spells and spaces them.
fn key(words: &[String]) -> String {
    words.iter().map(|word| as_one_letter(word)).collect()
}

/// The client's cash as it moved, and what was worked out of it. That does
/// not depend on the payment that is looked at but for its currency.
#[derive(Debug, Default)]
pub(super) struct Cash {
    /// In the order it is taken to have moved.
    moves: Vec<Moved>,
    whole: bool,
    left: BTreeMap<(Currency, Option<usize>), Option<Left>>,
}

/// What of the money of watched accounts is left.
#[derive(Clone, Copy, Debug)]
struct Left {
    /// All that was sent.
    sent: u64,
    /// What the client has, if what they had was known all along, and how
    /// much of that it can be at most.
    of: Option<(u64, u64)>,
}

impl Left {
    /// The most of a payment of `money` that it can be.
    fn most(self, money: u64) -> u64 {
        match self.of {
            Some((has, most)) if money <= has => money.min(most),
            // More is paid than there seems to be, so it is not known what
            // there is.
            _ => money.min(self.sent),
        }
    }
}

impl Cash {
    pub(super) fn of(mut moves: Vec<Moved>, whole: bool) -> Cash {
        moves.sort_by_key(|m| m.turn);
        Cash {
            moves: without_own(moves),
            whole,
            left: BTreeMap::new(),
        }
    }

    /// What is left of the money that number `one` of the list sent, or all
    /// of them. Nothing if it is more than can be counted.
    fn left(&mut self, currency: Currency, one: Option<usize>) -> Option<Left> {
        let key = (currency, one);
        if let Some(known) = self.left.get(&key) {
            return *known;
        }
        let left = self.work_out(currency, one);
        self.left.insert(key, left);
        left
    }

    fn work_out(&self, currency: Currency, one: Option<usize>) -> Option<Left> {
        // The client, whoever the payment is to, and the other side of
        // trades.
        const CLIENT: u32 = 0;
        const PAYEE: u32 = 1;
        const MARKET: u32 = 2;
        // Whoever pays is a party by what is known of them.
        let mut numbers: BTreeMap<(&BTreeSet<usize>, Option<&End>), u32> = BTreeMap::new();
        let mut marked = BTreeSet::new();
        let mut payments = Vec::with_capacity(self.moves.len() + 1);
        let (mut sent, mut has) = (0u64, 0i128);
        for moved in self.moves.iter().filter(|m| m.currency == currency) {
            let new = 3 + u32::try_from(numbers.len()).ok()?;
            let who = (&moved.watched, moved.other.as_ref());
            let other = if moved.watched.is_empty() && moved.other.is_none() {
                MARKET
            } else {
                *numbers.entry(who).or_insert(new)
            };
            let amount = u64::try_from(moved.minor).ok()?;
            let is = one.map_or(!moved.watched.is_empty(), |one| {
                moved.watched.contains(&one)
            });
            if is {
                marked.insert(other);
                sent = sent.checked_add(amount)?;
            }
            let (from, to) = if moved.paid {
                has -= moved.minor;
                (CLIENT, other)
            } else {
                has += moved.minor;
                (other, CLIENT)
            };
            payments.push(Paid { from, to, amount });
        }
        let has = u64::try_from(has).ok().filter(|_| self.whole);
        let of = has.and_then(|has| {
            payments.push(Paid {
                from: CLIENT,
                to: PAYEE,
                amount: has,
            });
            // By the days of the statements some have paid what they had
            // not got yet. Then what they held is not known.
            let trace = Trace::new(payments, &BTreeMap::from([(CLIENT, 0)])).ok()?;
            Some((has, trace.bounds(&marked, PAYEE).ok()?.most))
        });
        Some(Left { sent, of })
    }
}

/// `moves` without those that only went, or may have, from one of the
/// client's banks to another. Both ends are left out if the statements have
/// both, also where one of them does not say so, and but for what the banks
/// kept of it. Of one end alone, what came in is there and what went out may
/// not have gone.
fn without_own(mut moves: Vec<Moved>) -> Vec<Moved> {
    // What went out, by amount, each in the order it did.
    let mut out: BTreeMap<(Currency, i128), Vec<usize>> = BTreeMap::new();
    for (at, m) in moves.iter().enumerate().filter(|(_, m)| m.paid) {
        out.entry((m.currency, m.minor)).or_default().push(at);
    }
    let mut gone = vec![false; moves.len()];
    let mut charged = Vec::new();
    for at in 0..moves.len() {
        let came = &moves[at];
        if came.paid || !came.own_maybe || !came.watched.is_empty() {
            continue;
        }
        let day = |at: usize| moves[at].turn.0;
        let (first, last) = (
            came.turn.0.saturating_sub(ON_ITS_WAY),
            came.turn.0.saturating_add(ON_ITS_WAY),
        );
        let dearest = came.minor.saturating_add((came.minor / 100).max(CHARGE));
        let amounts = (came.currency, came.minor)..=(came.currency, dearest);
        let near = out.range(amounts).take(AMOUNTS).flat_map(|(_, out)| {
            let begin = out.partition_point(|o| day(*o) < first);
            let near = out[begin..].iter().copied();
            near.take_while(|o| day(*o) <= last)
                .filter(|o| !gone[*o])
                .take(AMOUNTS)
        });
        let best = near.min_by_key(|o| {
            let m = &moves[*o];
            let sure = (!m.own, !m.own_maybe);
            (m.minor, sure, day(*o).abs_diff(came.turn.0), *o)
        });
        if let Some(out) = best {
            let kept = moves[out].minor - came.minor;
            gone[at] = true;
            gone[out] = true;
            if kept > 0 {
                // It is a charge now, and has left.
                moves[out].minor = kept;
                moves[out].own_maybe = false;
                charged.push(out);
            }
        }
    }
    for out in charged {
        gone[out] = false;
    }
    let kept = moves.into_iter().zip(gone);
    kept.filter(|(m, gone)| !(*gone || m.paid && m.own_maybe))
        .map(|(m, _)| m)
        .collect()
}

/// What a payment of `money` has to do with the accounts on the list, or
/// nothing if that is nothing. `payees` are whom it is to, and the accounts
/// that its documents ask for.
pub(super) fn look(
    list: &List,
    cash: &mut Cash,
    (payees, asked): (&BTreeSet<End>, &BTreeSet<String>),
    money: Money,
) -> Option<Value> {
    let mut pays = Vec::new();
    for (at, watched) in list.all.iter().enumerate() {
        if asked.contains(&watched.plain) {
            pays.push(list.row(at));
        } else if payees.contains(&watched.end) {
            let mut row = list.row(at);
            row["another_account_of_the_same_holding"] = json!(true);
            pays.push(row);
        }
    }

    // By who sent it: how much in this currency, and in others.
    let mut sent: BTreeMap<usize, i128> = BTreeMap::new();
    let mut others: BTreeMap<(usize, Currency), i128> = BTreeMap::new();
    for moved in &cash.moves {
        for at in &moved.watched {
            let sum = if moved.currency == money.currency() {
                sent.entry(*at).or_default()
            } else {
                others.entry((*at, moved.currency)).or_default()
            };
            *sum = sum.saturating_add(moved.minor);
        }
    }
    let mut from = Vec::new();
    let mut each: Vec<(usize, i128)> = sent.into_iter().collect();
    each.sort_by_key(|(at, sum)| (std::cmp::Reverse(*sum), *at));
    let count = each.len();
    let followed = each.into_iter().take(EACH).map(|(at, _)| Some(at));
    let together = (count > 1).then_some(None);
    for one in followed.chain(together) {
        let mut row = one.map_or_else(|| json!({ "of_all_of_these": true }), |at| list.row(at));
        let left = cash.left(money.currency(), one);
        match left.zip(u64::try_from(money.minor()).ok()) {
            Some((left, money_)) => match left.most(money_) {
                0 => continue,
                most => {
                    let most = Money::from_minor(most.into(), money.currency());
                    row["no_more_than"] = json!(amount(most));
                }
            },
            None => row["could_not_be_worked_out"] = json!(true),
        }
        if one.is_none() && count > EACH {
            row["and_so_many_more"] = json!(count - EACH);
        }
        from.push(row);
    }
    let unfollowed = others.len().saturating_sub(EACH);
    let others: Vec<Value> = others
        .into_iter()
        .take(EACH)
        .map(|((at, currency), sum)| {
            let mut row = list.row(at);
            row["sent"] = json!(Money::from_minor(sum, currency).to_string());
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
    if !others.is_empty() {
        found["sent_in_another_currency_and_not_followed"] = json!(others);
        if unfollowed > 0 {
            found["and_so_many_more_in_other_currencies"] = json!(unfollowed);
        }
    }
    let anything = found.as_object().is_some_and(|found| !found.is_empty());
    anything.then_some(found)
}
