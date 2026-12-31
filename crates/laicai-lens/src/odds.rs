//! Prices of bets that contradict each other. Three teams are left, one of
//! them wins, and a dollar on each costs 0.30, 0.31 and 0.35: whoever buys all
//! three pays 0.96 for a dollar.
//!
//! What goes together is told by whoever runs the market ([`Says`]) and never
//! guessed. [`contradicting`] looks at each such statement, and at chains of
//! "if this then that", for orders against what waits in the books that gain
//! whatever happens. The orders are the proof: [`least_gain`] works out what
//! they bring in the worst case the statements leave, without looking at how
//! they were found. Prices that only several statements of different kinds
//! contradict together are not found; to look for all is as hard as hard
//! problems get.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What a bet that is won pays for one part of a unit, in the parts all money
/// here is counted in. A price is in billionths and a fee in millionths of it.
pub const WON: u128 = 1_000_000_000_000_000;
/// A price of one.
pub const ONE: u32 = 1_000_000_000;
/// All of a price, of which a fee is counted.
const WHOLE: u32 = 1_000_000;

/// So much waits at a price.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    /// The price, in billionths of what the bet pays if it is won.
    pub price: u32,
    /// How much, in the smallest part there is.
    pub units: u64,
}

/// What waits for one bet, the best price first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Quote {
    /// Who would buy it.
    pub bids: Vec<Level>,
    /// Who would sell it.
    pub asks: Vec<Level>,
}

/// What is known to hold of the bets, whoever wins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Says {
    /// Of these, one is won.
    ExactlyOne(Vec<u32>),
    /// Of these, no more than one is won.
    AtMostOne(Vec<u32>),
    /// Of these, one or more are won.
    AtLeastOne(Vec<u32>),
    /// If the first is won, so is the second.
    If(u32, u32),
}

/// An order that would trade at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    /// Which bet.
    pub bet: u32,
    /// Whether it is bought.
    pub buy: bool,
    /// How much of it.
    pub units: u64,
    /// The worst price it trades at.
    pub limit: u32,
    /// What is paid for it, or received, the fee counted in.
    pub money: u128,
}

/// Orders that gain whatever happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contradiction {
    /// The statements the prices contradict, by their places: one, or a chain
    /// of ifs, each leading on from the one before.
    pub says: Vec<usize>,
    /// The orders.
    pub orders: Vec<Order>,
    /// What they gain at the least.
    pub gain: u128,
}

/// What cannot be asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// The bet at this place has a price that is none, or prices that do not
    /// get worse.
    Quote(usize),
    /// The statement at this place names a bet there is not, one bet twice,
    /// or none.
    Says(usize),
    /// There is more waiting than a signed 64-bit number counts, or the fee is
    /// more than everything.
    TooMuch,
}

/// One bet of several that are traded together, and how far into its book.
struct Leg<'a> {
    levels: &'a [Level],
    /// What is gone of the first level.
    gone: u64,
    order: Order,
}

impl<'a> Leg<'a> {
    fn new(bet: u32, buy: bool, quotes: &'a [Quote]) -> Leg<'a> {
        let quote = &quotes[bet as usize];
        Leg {
            levels: if buy { &quote.asks } else { &quote.bids },
            gone: 0,
            order: Order {
                bet,
                buy,
                units: 0,
                limit: 0,
                money: 0,
            },
        }
    }

    /// The best price that is left, and how much waits there.
    fn best(&self) -> Option<Level> {
        let first = self.levels.first()?;
        Some(Level {
            units: first.units - self.gone,
            ..*first
        })
    }

    fn take(&mut self, units: u64, fee: u32) {
        let Some(best) = self.best() else {
            return;
        };
        self.order.units += units;
        self.order.limit = best.price;
        self.order.money += u128::from(units) * each(best.price, self.order.buy, fee);
        self.gone += units;
        if units == best.units {
            self.levels = &self.levels[1..];
            self.gone = 0;
        }
    }
}

/// What one part of a unit costs, or brings, with the fee.
fn each(price: u32, buy: bool, fee: u32) -> u128 {
    let part = if buy { WHOLE + fee } else { WHOLE - fee };
    u128::from(price) * u128::from(part)
}

/// Orders for every statement the prices contradict, those that gain the most
/// first. Several may want the same waiting orders. `fee` is in millionths of
/// what is paid or received.
///
/// # Errors
///
/// A quote or a statement is none.
pub fn contradicting(
    quotes: &[Quote],
    says: &[Says],
    fee: u32,
) -> Result<Vec<Contradiction>, Unfit> {
    fit(quotes, says, fee)?;
    let legs = |bets: &[u32], buy| -> Vec<Leg<'_>> {
        bets.iter().map(|b| Leg::new(*b, buy, quotes)).collect()
    };
    let mut found = Vec::new();
    let mut said = BTreeSet::new();
    for (at, one) in says.iter().enumerate() {
        let (kind, of) = match one {
            Says::ExactlyOne(of) => (0, of),
            Says::AtMostOne(of) => (1, of),
            Says::AtLeastOne(of) => (2, of),
            Says::If(..) => continue,
        };
        let mut of = of.clone();
        of.sort_unstable();
        if !said.insert((kind, of)) {
            continue;
        }
        // Whoever sold every bet pays for one at most. A bet that nobody
        // would buy is only one less to pay for.
        if let Says::ExactlyOne(of) | Says::AtMostOne(of) = one {
            found.extend(sweep(legs(of, false), Pays::OnceForAll, fee).map(|o| (vec![at], o)));
        }
        // Whoever has every bet is paid for one at least.
        if let Says::ExactlyOne(of) | Says::AtLeastOne(of) = one {
            found.extend(sweep(legs(of, true), Pays::Us, fee).map(|o| (vec![at], o)));
        }
    }
    // Whoever has what follows and sold what it follows from never pays more
    // than they are paid. Every statement counts by itself, and of all that
    // follows from a bet, what gains the most.
    let mut leads: BTreeMap<u32, Vec<(u32, usize)>> = BTreeMap::new();
    for (at, one) in says.iter().enumerate() {
        if let Says::If(this, that) = one {
            leads.entry(*this).or_default().push((*that, at));
        }
    }
    for from in leads.keys() {
        if quotes[*from as usize].bids.is_empty() {
            continue;
        }
        let mut best: Option<(u128, Vec<usize>, Vec<Order>)> = None;
        let steps = follows(&leads, *from);
        for (to, (before, at)) in &steps {
            let to = *to;
            let pair = vec![Leg::new(*from, false, quotes), Leg::new(to, true, quotes)];
            let Some(orders) = sweep(pair, Pays::Nobody, fee) else {
                continue;
            };
            let gain = net(&orders).max(0).unsigned_abs();
            if before == from {
                found.push((vec![*at], orders.clone()));
            }
            if best.as_ref().is_none_or(|b| b.0 < gain) {
                best = Some((gain, chain(&steps, *from, to), orders));
            }
        }
        // By one statement it is there already.
        let longer = best.filter(|(_, chain, _)| chain.len() > 1);
        found.extend(longer.map(|(_, chain, orders)| (chain, orders)));
    }
    let mut found: Vec<Contradiction> = found
        .into_iter()
        .filter_map(|(by, orders)| {
            let gain = least_gain(&by.iter().map(|at| &says[*at]).collect::<Vec<_>>(), &orders)?;
            let gain = u128::try_from(gain).ok().filter(|g| *g > 0)?;
            Some(Contradiction {
                says: by,
                orders,
                gain,
            })
        })
        .collect();
    found.sort_by(|a, b| (b.gain, &a.says).cmp(&(a.gain, &b.says)));
    Ok(found)
}

/// Who pays for a unit of every bet in a sweep, in the worst case.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pays {
    /// We do, for one of all we sold.
    OnceForAll,
    /// We are paid for one of all we bought.
    Us,
    /// What we pay, we are paid.
    Nobody,
}

/// Trades the same number of units of every bet, as deep into the books as
/// each more unit still gains.
fn sweep(mut legs: Vec<Leg<'_>>, pays: Pays, fee: u32) -> Option<Vec<Order>> {
    loop {
        if pays == Pays::OnceForAll {
            // What is sold out is done with; the rest goes on.
            if legs.iter().all(|l| l.levels.is_empty()) {
                break;
            }
        } else if legs.iter().any(|l| l.levels.is_empty()) {
            break;
        }
        let (mut brings, mut costs) = (0, 0);
        let mut units = u64::MAX;
        for (leg, best) in legs.iter().filter_map(|l| Some((l, l.best()?))) {
            let each = each(best.price, leg.order.buy, fee);
            *(if leg.order.buy {
                &mut costs
            } else {
                &mut brings
            }) += each;
            units = units.min(best.units);
        }
        match pays {
            Pays::OnceForAll => costs += WON,
            Pays::Us => brings += WON,
            Pays::Nobody => {}
        }
        if brings <= costs {
            break;
        }
        for leg in &mut legs {
            leg.take(units, fee);
        }
    }
    let orders = legs.into_iter().map(|l| l.order).filter(|o| o.units > 0);
    let orders: Vec<Order> = orders.collect();
    (!orders.is_empty()).then_some(orders)
}

/// For a bet, the one it follows from and the statement that says so.
type Steps = BTreeMap<u32, (u32, usize)>;

/// Every bet that follows from one, by the shortest chain.
fn follows(leads: &BTreeMap<u32, Vec<(u32, usize)>>, from: u32) -> Steps {
    let mut steps = Steps::new();
    let mut open = VecDeque::from([from]);
    while let Some(here) = open.pop_front() {
        for (there, at) in leads.get(&here).into_iter().flatten() {
            if *there != from && !steps.contains_key(there) {
                steps.insert(*there, (here, *at));
                open.push_back(*there);
            }
        }
    }
    steps
}

/// The statements that lead from one bet to another, in that sequence.
fn chain(steps: &Steps, from: u32, to: u32) -> Vec<usize> {
    let (mut chain, mut here) = (Vec::new(), to);
    while here != from
        && let Some((before, at)) = steps.get(&here)
    {
        chain.push(*at);
        here = *before;
    }
    chain.reverse();
    chain
}

/// What orders bring before any bet is decided, less what they cost.
fn net(orders: &[Order]) -> i128 {
    let money = |o: &Order| i128::try_from(o.money).unwrap_or(i128::MAX);
    let sums = orders
        .iter()
        .map(|o| if o.buy { -money(o) } else { money(o) });
    sums.sum()
}

/// What `orders` gain in the worst case that `says` leaves: one statement, or
/// a chain of ifs. Anything may happen to a bet it does not speak of. `None`
/// if it is no such chain, or one that comes back to a bet.
pub fn least_gain(says: &[&Says], orders: &[Order]) -> Option<i128> {
    // What each bet pays us if it is won. What we sold, we pay for.
    let mut pays: BTreeMap<u32, i128> = BTreeMap::new();
    for order in orders {
        let won = i128::from(order.units) * WON.cast_signed();
        *pays.entry(order.bet).or_default() += if order.buy { won } else { -won };
    }
    let mut of = |bet: &u32| pays.remove(bet).unwrap_or(0);
    let worst = match says {
        [Says::ExactlyOne(bets)] => bets.iter().map(of).min()?,
        [Says::AtMostOne(bets)] => bets.iter().map(of).min()?.min(0),
        [Says::AtLeastOne(bets)] => {
            let each: Vec<i128> = bets.iter().map(of).collect();
            let least = *each.iter().min()?;
            if least < 0 {
                each.iter().filter(|p| **p < 0).sum()
            } else {
                least
            }
        }
        [Says::If(first, _), ..] => {
            // The bets of the chain are won from some place on, or none is.
            let mut chain = vec![*first];
            for one in says {
                match one {
                    Says::If(this, that) if chain.last() == Some(this) && !chain.contains(that) => {
                        chain.push(*that);
                    }
                    _ => return None,
                }
            }
            let (mut won, mut worst) = (0, 0);
            for bet in chain.iter().rev() {
                won += of(bet);
                worst = worst.min(won);
            }
            worst
        }
        _ => return None,
    };
    let rest: i128 = pays.into_values().map(|p| p.min(0)).sum();
    Some(net(orders) + worst + rest)
}

fn fit(quotes: &[Quote], says: &[Says], fee: u32) -> Result<(), Unfit> {
    let mut all = 0_u128;
    for (at, quote) in quotes.iter().enumerate() {
        let sound = |l: &Level| (1..=ONE).contains(&l.price) && l.units > 0;
        let levels = || quote.bids.iter().chain(&quote.asks);
        if !levels().all(sound)
            || !quote.bids.is_sorted_by(|a, b| a.price > b.price)
            || !quote.asks.is_sorted_by(|a, b| a.price < b.price)
        {
            return Err(Unfit::Quote(at));
        }
        all += levels().map(|l| u128::from(l.units)).sum::<u128>();
    }
    for (at, one) in says.iter().enumerate() {
        let mut bets = match one {
            Says::ExactlyOne(of) | Says::AtMostOne(of) | Says::AtLeastOne(of) => of.clone(),
            Says::If(this, that) => vec![*this, *that],
        };
        let named = bets.len();
        bets.sort_unstable();
        bets.dedup();
        let known = bets
            .last()
            .is_some_and(|last| (*last as usize) < quotes.len());
        if !known || bets.len() < named {
            return Err(Unfit::Says(at));
        }
    }
    if all > u128::from(u64::MAX / 2) || fee > WHOLE {
        return Err(Unfit::TooMuch);
    }
    Ok(())
}
