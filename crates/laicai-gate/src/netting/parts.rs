//! A clearing too large for one chain, as several that are each fair.
//!
//! What a clearing cancels runs round in loops, and cash runs from whoever
//! brings it to whoever is paid. Count the world outside as one more party
//! and all of it is loops. [`split`] takes them off one at a time and puts
//! them together into parts of no more than so many transfers. A part is
//! whole loops and nothing else, so it moves nobody: a book that has some
//! of the parts and not yet the others is as fair as one that has all.

use super::{Clearing, Debt, Purse};

/// Some of the loops of a clearing: a clearing by itself, and a small one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Part {
    /// How much of which debt it cancels, by the debt's place.
    pub cleared: Vec<(u32, u64)>,
    /// How much of which purse is paid in, by the purse's place.
    pub paid: Vec<(u32, u64)>,
    /// How much cash which party is paid out, by party.
    pub received: Vec<(u32, u64)>,
}

/// Why a clearing was not split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsplit {
    /// One loop booked alone takes this many transfers, and half a loop
    /// is not fair.
    Loop(usize),
    /// It moves somebody, so it is no clearing. [`super::verify`] would
    /// have said so.
    Uneven,
}

/// The place on a walk of a party that is not on it.
const NOWHERE: usize = usize::MAX;

/// The parts of `clearing`, none of more than `limit` transfers in a book.
///
/// Together they cancel and pay exactly what it does. The same clearing is
/// always split the same way.
///
/// # Errors
///
/// It does not fit `limit` as it is, and a single loop of it is longer
/// than `limit` if booked alone; or `clearing` is not one that
/// [`super::verify`] passes.
pub fn split(
    parties: u32,
    debts: &[Debt],
    purses: &[Purse],
    clearing: &Clearing,
    limit: usize,
) -> Result<Vec<Part>, Unsplit> {
    let small = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let (n, outside) = (parties as usize, parties);
    let cash = purses.iter().map(|p| (outside, p.party));
    let back = (0..small(clearing.received.len())).map(|party| (party, outside));
    let ends: Vec<(u32, u32)> = debts
        .iter()
        .map(|d| (d.from, d.to))
        .chain(cash)
        .chain(back)
        .collect();
    let Clearing {
        cleared,
        paid,
        received,
        ..
    } = clearing;
    let mut flow: Vec<u64> = cleared
        .iter()
        .chain(paid)
        .chain(received)
        .copied()
        .collect();
    let fits = ends
        .iter()
        .all(|(from, to)| *from <= outside && *to <= outside);
    if flow.len() != ends.len() || !fits {
        return Err(Unsplit::Uneven);
    }

    // Mostly it fits as it is, and then nobody has to walk anywhere.
    if let Some(whole) = whole(parties, &ends, debts, purses.len(), &flow, limit)? {
        // A clearing of nothing is no part at all.
        let any = whole != Part::default();
        return Ok(any.then_some(whole).into_iter().collect());
    }

    // What leaves each party, one after the other.
    let mut first = vec![0usize; n + 2];
    for ((from, _), _) in ends.iter().zip(&flow).filter(|(_, f)| **f > 0) {
        first[*from as usize + 1] += 1;
    }
    for node in 0..=n {
        first[node + 1] += first[node];
    }
    let mut next = first.clone();
    let mut leaving = vec![0u32; first[n + 1]];
    for (arc, ((from, _), _)) in ends
        .iter()
        .zip(&flow)
        .enumerate()
        .filter(|(_, (_, f))| **f > 0)
    {
        leaving[next[*from as usize]] = small(arc);
        next[*from as usize] += 1;
    }
    next.copy_from_slice(&first);

    let mut packer = Packer::new(debts, &ends, n, debts.len() + purses.len(), limit);
    // A walk along what is left, and where on it each party stands.
    let mut place = vec![NOWHERE; n + 1];
    let (mut nodes, mut arcs): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new());
    for start in 0..=outside {
        nodes.clear();
        nodes.push(start);
        place[start as usize] = 0;
        while let Some(top) = nodes.last().map(|top| *top as usize) {
            while next[top] < first[top + 1] && flow[leaving[next[top]] as usize] == 0 {
                next[top] += 1;
            }
            if next[top] == first[top + 1] {
                if arcs.is_empty() {
                    break;
                }
                // Something came here and nothing goes on.
                return Err(Unsplit::Uneven);
            }
            let arc = leaving[next[top]];
            let head = ends[arc as usize].1;
            arcs.push(arc);
            if place[head as usize] == NOWHERE {
                place[head as usize] = nodes.len();
                nodes.push(head);
                continue;
            }
            // Back where the walk has been: a loop.
            let from = place[head as usize];
            let round = &arcs[from..];
            let least = round.iter().map(|a| flow[*a as usize]).min().unwrap_or(0);
            packer.add(round, least)?;
            for arc in round {
                flow[*arc as usize] -= least;
            }
            // Go on from before the first debt that is used up.
            let used = round.iter().position(|a| flow[*a as usize] == 0);
            let cut = from + used.unwrap_or(0);
            for node in nodes.drain(cut + 1..) {
                place[node as usize] = NOWHERE;
            }
            arcs.truncate(cut);
        }
        place[start as usize] = NOWHERE;
    }
    Ok(packer.finish())
}

/// All of a clearing as one part, if that is no more than `limit` transfers.
fn whole(
    parties: u32,
    ends: &[(u32, u32)],
    debts: &[Debt],
    purses: usize,
    flow: &[u64],
    limit: usize,
) -> Result<Option<Part>, Unsplit> {
    let mut moved = vec![0i128; parties as usize + 1];
    let mut let_off = vec![false; parties as usize + 1];
    let (mut part, mut transfers) = (Part::default(), 0);
    for (at, ((from, to), amount)) in ends.iter().zip(flow).enumerate() {
        if *amount == 0 {
            continue;
        }
        moved[*from as usize] -= i128::from(*amount);
        moved[*to as usize] += i128::from(*amount);
        let place = |from: usize| u32::try_from(at - from).unwrap_or(u32::MAX);
        if let Some(debt) = debts.get(at) {
            transfers += 1 + usize::from(*amount < debt.amount);
            let_off[*from as usize] = true;
            part.cleared.push((place(0), *amount));
        } else if at < debts.len() + purses {
            transfers += 1;
            part.paid.push((place(debts.len()), *amount));
        } else {
            transfers += 1;
            part.received.push((place(debts.len() + purses), *amount));
        }
    }
    if moved.iter().any(|m| *m != 0) {
        return Err(Unsplit::Uneven);
    }
    transfers += let_off.iter().filter(|l| **l).count();
    Ok((transfers <= limit).then_some(part))
}

/// Puts loops into parts, and knows how long the part in hand has become.
struct Packer<'a> {
    debts: &'a [Debt],
    ends: &'a [(u32, u32)],
    limit: usize,
    /// How much of each debt the loops so far cancel, in any part.
    gone: Vec<u64>,
    /// How much of each debt, purse and payment the part in hand has.
    here: Vec<u64>,
    /// The debts, purses and payments in the part in hand.
    touched: Vec<u32>,
    /// Which part last had each party.
    seen: Vec<usize>,
    /// Where the payments out begin, after the debts and the purses.
    payments: usize,
    transfers: usize,
    parts: Vec<Part>,
}

impl<'a> Packer<'a> {
    fn new(
        debts: &'a [Debt],
        ends: &'a [(u32, u32)],
        parties: usize,
        payments: usize,
        limit: usize,
    ) -> Packer<'a> {
        Packer {
            debts,
            ends,
            limit,
            gone: vec![0; debts.len()],
            here: vec![0; ends.len()],
            touched: Vec::new(),
            seen: vec![usize::MAX; parties],
            payments,
            transfers: 0,
            parts: Vec::new(),
        }
    }

    /// How many transfers `round` adds to the part in hand, and how many
    /// it saves there by cancelling the rest of a debt.
    ///
    /// A debt takes one transfer to settle and one more to reserve what is
    /// left of it. A party takes one to set its sides off, and cash one
    /// each way.
    fn weigh(&self, round: &[u32], amount: u64) -> (usize, usize) {
        let (mut more, mut less) = (0, 0);
        for arc in round {
            let at = *arc as usize;
            let new = self.here[at] == 0;
            if let Some(debt) = self.debts.get(at) {
                let all = self.gone[at] + amount == debt.amount;
                more += usize::from(new) * (2 - usize::from(all));
                less += usize::from(!new && all);
            } else {
                more += usize::from(new);
            }
            let party = self.ends[at].0 as usize;
            more += usize::from(
                self.seen
                    .get(party)
                    .is_some_and(|part| *part != self.parts.len()),
            );
        }
        (more, less)
    }

    fn add(&mut self, round: &[u32], amount: u64) -> Result<(), Unsplit> {
        let (mut more, mut less) = self.weigh(round, amount);
        if self.transfers + more - less > self.limit && !self.touched.is_empty() {
            self.close();
            (more, less) = self.weigh(round, amount);
        }
        if more > self.limit {
            return Err(Unsplit::Loop(more));
        }
        self.transfers = self.transfers + more - less;
        for arc in round {
            let at = *arc as usize;
            if self.here[at] == 0 {
                self.touched.push(*arc);
            }
            self.here[at] += amount;
            if let Some(gone) = self.gone.get_mut(at) {
                *gone += amount;
            }
            if let Some(seen) = self.seen.get_mut(self.ends[at].0 as usize) {
                *seen = self.parts.len();
            }
        }
        Ok(())
    }

    fn close(&mut self) {
        self.touched.sort_unstable();
        let (debts, purses) = (self.debts.len(), self.payments);
        let mut part = Part::default();
        for arc in self.touched.drain(..) {
            let at = arc as usize;
            let amount = std::mem::take(&mut self.here[at]);
            if at < debts {
                part.cleared.push((arc, amount));
            } else if at < purses {
                part.paid
                    .push((u32::try_from(at - debts).unwrap_or(u32::MAX), amount));
            } else {
                part.received
                    .push((u32::try_from(at - purses).unwrap_or(u32::MAX), amount));
            }
        }
        self.parts.push(part);
        self.transfers = 0;
    }

    fn finish(mut self) -> Vec<Part> {
        if !self.touched.is_empty() {
            self.close();
        }
        self.parts
    }
}
