//! How much of what somebody received came from somebody else.
//!
//! Money has no name on it. If an account held 100 of its own, received 50
//! from a thief and paid 60 on, nobody can say how much of the 60 was
//! stolen: it is anything from nothing to 50. Every method that gives one
//! figure has chosen it by a convention, and a different one gives another.
//! What can be said without a convention is the least and the most, and
//! [`Trace::bounds`] says both. It takes the payments in their sequence, so
//! nothing is passed on before it came in, and where an account's opening
//! balance is known, nobody passes on more than they had.
//!
//! Both are the value of a largest flow through the payments, laid out in
//! time, and each comes with the cut that shows there is no larger one. A
//! bound is met: some way of telling the money apart that fits every
//! payment gives exactly that figure.
//!
//! * The **most** is what of the marked accounts' payments can reach the
//!   target.
//! * The **least** is what is left of the receipts once as much of them as
//!   possible is explained by money that is not marked: opening balances,
//!   and money the target itself had already had and paid out.
//!
//! Money is counted once. What comes back to the target after it paid it
//! out is not received a second time.
//!
//! [`Trace::in_turn`] gives the one figure of the convention an English
//! court settled on in 1816 (*Devaynes v Noble*, Clayton's case): what
//! came in first goes out first. It always lies between the two bounds.
//! [`Trace::ways`] finds, for every account, the fewest payments that lead
//! there from a marked one, each later than the one before.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::flow::{self, Arc, ENDLESS, Fault, Sent};

/// A payment. Its place in the list is its place in time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paid {
    /// Who paid.
    pub from: u32,
    /// Who was paid.
    pub to: u32,
    /// How much, all of one currency.
    pub amount: u64,
}

/// Why payments cannot be traced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Untraceable {
    /// The payment at this place spends more than its payer had, by the
    /// opening balance given for it.
    Overdrawn(usize),
    /// All payments and balances together are more than a signed 64-bit
    /// number counts, or there are more of them than can be numbered.
    TooMuch,
}

/// What limits a bound: together these add up to it exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Limit {
    /// All of the payment at this place.
    Payment(usize),
    /// All this account held just before the payment at this place came in.
    Held(u32, usize),
    /// All this account began with.
    Opening(u32),
}

/// How much of what an account received was marked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    /// All that came in, whatever came back included.
    pub received: u64,
    /// No less than this was marked.
    pub least: u64,
    /// No more than this was.
    pub most: u64,
    /// What `most` is the sum of.
    pub limits: Vec<(Limit, u64)>,
}

/// Payments, and what is known of the accounts before the first of them.
#[derive(Clone, Debug)]
pub struct Trace {
    payments: Vec<Paid>,
    accounts: u32,
    /// By account: what it began with, where that is known.
    opening: Vec<Option<u64>>,
    all: u64,
}

/// What an arc of the network stands for.
#[derive(Clone, Copy)]
enum Means {
    Payment(usize),
    Held(u32, usize),
    Opening(u32),
}

/// No payment.
const NEVER: u32 = u32::MAX;

/// The shortest ways to every account that something can have reached. They
/// share their beginnings, and one is written out when it is asked for: all
/// of them together can be as long as the payments squared.
#[derive(Clone, Debug)]
pub struct Ways {
    /// By payment, the one before it on the way.
    before: Vec<u32>,
    /// By account, how far it is and the payment that got there.
    known: BTreeMap<u32, (u32, u32)>,
}

impl Ways {
    /// Every account that was reached, and in how many payments.
    pub fn reached(&self) -> impl Iterator<Item = (u32, usize)> + '_ {
        let known = self.known.iter();
        known.map(|(who, (far, _))| (*who, *far as usize))
    }

    /// The payments that lead to `who`, or none if nothing can have.
    pub fn to(&self, who: u32) -> Vec<usize> {
        let mut last = self.known.get(&who).map_or(NEVER, |(_, last)| *last);
        let mut way = Vec::new();
        while last != NEVER {
            way.push(last as usize);
            last = self.before[last as usize];
        }
        way.reverse();
        way
    }
}

struct Network {
    places: u32,
    arcs: Vec<Arc>,
    means: Vec<Means>,
}

const SOURCE: u32 = 0;
const TARGET: u32 = 1;

impl Network {
    /// Places something can come to from the source, or go from to the
    /// target.
    fn near(&self, onwards: bool) -> Vec<bool> {
        let mut near = vec![false; self.places as usize];
        near[if onwards { SOURCE } else { TARGET } as usize] = true;
        // The arcs stand in the sequence of time, and what one leads to is
        // left by later ones, so once through them is enough.
        let mut see = |arc: &Arc| {
            let (here, there) = if onwards {
                (arc.from, arc.to)
            } else {
                (arc.to, arc.from)
            };
            near[there as usize] |= near[here as usize];
        };
        if onwards {
            self.arcs.iter().for_each(&mut see);
        } else {
            self.arcs.iter().rev().for_each(&mut see);
        }
        near
    }

    /// The most that fits. It is looked for only where something can come
    /// from the source and get to the target, which is seldom much of the
    /// whole; what comes back is about all of it.
    fn send(&self) -> Result<Sent, Fault> {
        let (from, to) = (self.near(true), self.near(false));
        let mut name = vec![u32::MAX; self.places as usize];
        let mut places = 0;
        for at in 0..name.len() {
            if from[at] && to[at] || at == SOURCE as usize || at == TARGET as usize {
                name[at] = places;
                places += 1;
            }
        }
        let mut arcs = Vec::new();
        let mut which = Vec::new();
        for (at, arc) in self.arcs.iter().enumerate() {
            let (from, to) = (name[arc.from as usize], name[arc.to as usize]);
            if from != u32::MAX && to != u32::MAX {
                arcs.push(Arc { from, to, ..*arc });
                which.push(at);
            }
        }
        let stays = |at: usize| matches!(self.means[which[at]], Means::Held(..));
        let small = flow::send_over(places, &arcs, SOURCE, TARGET, stays)?;
        let mut sent = Sent {
            amount: small.amount,
            through: vec![0; self.arcs.len()],
            // What leads nowhere is reached, and what nothing leads to not.
            reached: from,
            levels: vec![0; self.places as usize],
        };
        for (at, through) in which.into_iter().zip(small.through) {
            sent.through[at] = through;
        }
        for (reached, name) in sent.reached.iter_mut().zip(&name) {
            if *name != u32::MAX {
                *reached = small.reached[*name as usize];
            }
        }
        Ok(sent)
    }
}

impl Trace {
    /// Lays out `payments` in the sequence they were made. `opening` has
    /// what accounts began with. One that is not in it may have had any
    /// amount.
    ///
    /// # Errors
    ///
    /// An account with an opening balance spends more than it had, or it is
    /// all too much to count.
    pub fn new(payments: Vec<Paid>, opening: &BTreeMap<u32, u64>) -> Result<Trace, Untraceable> {
        let last = payments.iter().flat_map(|p| [p.from, p.to]);
        let last = last.chain(opening.keys().copied()).max();
        let accounts = last.map_or(Some(0), |a| a.checked_add(1));
        let accounts = accounts.ok_or(Untraceable::TooMuch)?;
        let sum = payments.iter().map(|p| u128::from(p.amount));
        let sum = sum
            .chain(opening.values().map(|o| u128::from(*o)))
            .sum::<u128>();
        let all = u64::try_from(sum).ok().filter(|sum| *sum < ENDLESS / 4);
        let all = all.ok_or(Untraceable::TooMuch)?;
        if payments.len() >= (u32::MAX / 8) as usize {
            return Err(Untraceable::TooMuch);
        }
        let mut begun = vec![None; accounts as usize];
        for (account, amount) in opening {
            begun[*account as usize] = Some(*amount);
        }
        let mut held = begun.clone();
        for (at, p) in payments.iter().enumerate() {
            if let Some(had) = &mut held[p.from as usize] {
                *had = had
                    .checked_sub(p.amount)
                    .ok_or(Untraceable::Overdrawn(at))?;
            }
            if let Some(had) = &mut held[p.to as usize] {
                *had += p.amount;
            }
        }
        Ok(Trace {
            payments,
            accounts,
            opening: begun,
            all,
        })
    }

    /// The payments laid out in time. An account is one place for as long
    /// as it only receives and then only pays; when it receives again it is
    /// the next, and may bring along what it still held. That loses
    /// nothing: money that fits the end of such a stretch fits every moment
    /// in it.
    ///
    /// `marked` says which money is followed: that of the marked accounts,
    /// or everything that is known not to be theirs.
    fn network(&self, marked: &BTreeSet<u32>, target: u32, theirs: bool) -> Network {
        const NOWHERE: u32 = u32::MAX;
        let mut net = Network {
            places: 2,
            arcs: Vec::with_capacity(2 * self.payments.len()),
            means: Vec::with_capacity(2 * self.payments.len()),
        };
        let mut place = vec![NOWHERE; self.accounts as usize];
        let mut has_paid = vec![false; self.accounts as usize];
        let mut held = self.opening.clone();
        for (at, p) in self.payments.iter().enumerate() {
            let (from, to) = (p.from as usize, p.to as usize);
            if p.from == p.to || p.amount == 0 {
                continue;
            }
            // What a marked account pays is marked, whatever it received,
            // and what the target pays out it has had.
            let begins = if marked.contains(&p.from) {
                theirs.then_some(SOURCE)
            } else if p.from == target || !theirs && self.opening[from].is_none() {
                // Whoever may have begun with any amount can have paid it
                // all from that, and nothing before it matters.
                (!theirs).then_some(SOURCE)
            } else {
                if place[from] == NOWHERE {
                    place[from] = net.new_place();
                    if !theirs {
                        let room = self.opening[from].unwrap_or(ENDLESS);
                        net.arc(SOURCE, place[from], room, Means::Opening(p.from));
                    }
                }
                has_paid[from] = true;
                Some(place[from])
            };
            let ends = if p.to == target {
                Some(TARGET)
            } else if marked.contains(&p.to) || !theirs && self.opening[to].is_none() {
                None
            } else {
                if place[to] == NOWHERE {
                    place[to] = net.new_place();
                    if !theirs {
                        let room = self.opening[to].unwrap_or(ENDLESS);
                        net.arc(SOURCE, place[to], room, Means::Opening(p.to));
                    }
                } else if has_paid[to] {
                    let new = net.new_place();
                    let room = held[to].unwrap_or(ENDLESS);
                    net.arc(place[to], new, room, Means::Held(p.to, at));
                    place[to] = new;
                    has_paid[to] = false;
                }
                Some(place[to])
            };
            if let (Some(begins), Some(ends)) = (begins, ends) {
                net.arc(begins, ends, p.amount, Means::Payment(at));
            }
            if let Some(had) = &mut held[from] {
                *had -= p.amount;
            }
            if let Some(had) = &mut held[to] {
                *had += p.amount;
            }
        }
        net
    }

    /// How much of what `target` received came from the `marked` accounts:
    /// no less than this, and no more than that. Everything a marked
    /// account pays counts as marked. A target that is marked itself has
    /// had it all from itself, and is told what the others sent.
    ///
    /// # Errors
    ///
    /// A bound did not pass its own proof. That would be a mistake in this
    /// code and not in the payments.
    pub fn bounds(&self, marked: &BTreeSet<u32>, target: u32) -> Result<Bounds, Fault> {
        let mut marked = marked.clone();
        marked.remove(&target);
        let received = self.payments.iter();
        let received = received.filter(|p| p.to == target && p.from != target);
        let received: u64 = received.map(|p| p.amount).sum();
        let (net, theirs) = self.largest(&marked, target, true)?;
        let (_, others) = self.largest(&marked, target, false)?;
        let mut limits: Vec<(Limit, u64)> = Vec::new();
        for (arc, means) in net.arcs.iter().zip(&net.means) {
            if theirs.reached[arc.from as usize] && !theirs.reached[arc.to as usize] {
                let limit = match *means {
                    Means::Payment(at) => Limit::Payment(at),
                    Means::Held(who, at) => Limit::Held(who, at),
                    Means::Opening(who) => Limit::Opening(who),
                };
                limits.push((limit, arc.room));
            }
        }
        limits.sort_unstable();
        Ok(Bounds {
            received,
            least: received - others.amount,
            most: theirs.amount,
            limits,
        })
    }

    fn largest(
        &self,
        marked: &BTreeSet<u32>,
        target: u32,
        theirs: bool,
    ) -> Result<(Network, Sent), Fault> {
        let net = self.network(marked, target, theirs);
        let sent = net.send()?;
        flow::verify(net.places, &net.arcs, SOURCE, TARGET, &sent)?;
        Ok((net, sent))
    }

    /// How much marked money each account received if what came in first
    /// goes out first, by account. An account whose opening balance is not
    /// known is taken to have begun with the least that covers what it paid.
    /// With a `target`, what comes back to it is not counted again.
    pub fn in_turn(&self, marked: &BTreeSet<u32>, target: Option<u32>) -> Vec<u64> {
        let mut held: Vec<VecDeque<(bool, u64)>> = vec![VecDeque::new(); self.accounts as usize];
        for (account, opening) in self.least_openings().into_iter().enumerate() {
            if opening > 0 {
                held[account].push_back((false, opening));
            }
        }
        let mut got = vec![0u64; self.accounts as usize];
        let mut parcels = Vec::new();
        for p in &self.payments {
            if p.from == p.to {
                continue;
            }
            parcels.clear();
            let mut left = p.amount;
            while left > 0 {
                let Some((theirs, first)) = held[p.from as usize].front_mut() else {
                    break;
                };
                let part = left.min(*first);
                parcels.push((*theirs, part));
                left -= part;
                *first -= part;
                if *first == 0 {
                    held[p.from as usize].pop_front();
                }
            }
            if marked.contains(&p.from) && Some(p.from) != target {
                parcels.clear();
                parcels.push((true, p.amount));
            } else if Some(p.from) == target {
                parcels.clear();
                parcels.push((false, p.amount));
            }
            let to = &mut held[p.to as usize];
            for (theirs, part) in parcels.drain(..) {
                got[p.to as usize] += if theirs { part } else { 0 };
                match to.back_mut() {
                    Some((last, amount)) if *last == theirs => *amount += part,
                    _ => to.push_back((theirs, part)),
                }
            }
        }
        got
    }

    /// What each account began with: what is known, or the least that lets
    /// it pay what it paid.
    fn least_openings(&self) -> Vec<u64> {
        let mut balance = vec![0i128; self.accounts as usize];
        let mut least = vec![0i128; self.accounts as usize];
        for p in &self.payments {
            let from = p.from as usize;
            balance[from] -= i128::from(p.amount);
            least[from] = least[from].min(balance[from]);
            balance[p.to as usize] += i128::from(p.amount);
        }
        let known = self.opening.iter().zip(&least);
        known
            .map(|(known, least)| known.unwrap_or(u64::try_from(-least).unwrap_or(self.all)))
            .collect()
    }

    /// For every account that marked money can have reached, the fewest
    /// payments that lead there, each made after the one before. Of two as
    /// short, the one that got there first. A marked account has none.
    pub fn ways(&self, marked: &BTreeSet<u32>) -> Ways {
        // By payment, the one before it on the way; by account, how far it
        // is and the payment that got there.
        let mut before = vec![NEVER; self.payments.len()];
        let mut known: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
        for (at, p) in (0u32..).zip(&self.payments) {
            let (far, last) = if marked.contains(&p.from) {
                (0, NEVER)
            } else if let Some(known) = known.get(&p.from) {
                *known
            } else {
                continue;
            };
            if marked.contains(&p.to) || p.amount == 0 {
                continue;
            }
            before[at as usize] = last;
            if known.get(&p.to).is_none_or(|(there, _)| far + 1 < *there) {
                known.insert(p.to, (far + 1, at));
            }
        }
        Ways { before, known }
    }

    /// The payments, in their sequence.
    pub fn payments(&self) -> &[Paid] {
        &self.payments
    }
}

impl Network {
    fn new_place(&mut self) -> u32 {
        self.places += 1;
        self.places - 1
    }

    fn arc(&mut self, from: u32, to: u32, room: u64, means: Means) {
        self.arcs.push(Arc {
            from,
            to,
            room,
            cost: 0,
        });
        self.means.push(means);
    }
}
