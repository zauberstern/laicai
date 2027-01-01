//! The fewest payments that settle everything, if anybody may pay anybody.
//!
//! For n parties who end up owing or owed, n - 1 payments always do, and
//! every group among them that is even by itself saves one. Nobody knows a
//! quick way to the most groups. [`settle`] is exact while no more than
//! [`EXACT`] parties are left after equal amounts have paired off, and beyond
//! that says the least there would have to be.

use std::collections::BTreeMap;

/// The most parties for which the fewest payments are known to be.
pub const EXACT: usize = 20;

/// Somebody pays somebody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Payment {
    /// Who pays.
    pub from: u32,
    /// Who is paid.
    pub to: u32,
    /// How much.
    pub amount: u64,
}

/// Payments that leave everybody even.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settled {
    /// The payments. No party both pays and is paid.
    pub payments: Vec<Payment>,
    /// How many it takes at the very least. If it is as many as there are,
    /// nobody can do with fewer.
    pub at_least: usize,
}

/// Settles `net`: what each party owes in the end, or below nought is owed.
/// Returns nothing if that does not add up to nought, or if an amount does
/// not fit.
#[must_use]
pub fn settle(net: &BTreeMap<u32, i128>) -> Option<Settled> {
    let mut open: Vec<(u32, i128)> = Vec::new();
    for (party, net) in net.iter().filter(|(_, net)| **net != 0) {
        u64::try_from(net.unsigned_abs()).ok()?;
        open.push((*party, *net));
    }
    if open.iter().map(|(_, n)| *n).sum::<i128>() != 0 {
        return None;
    }
    let mut payments = Vec::new();
    pair_off(&mut open, &mut payments);
    let paired = payments.len();
    let exact = open.len() <= EXACT;
    let groups = if exact {
        even_groups(&open)
    } else {
        vec![open.clone()]
    };
    for group in groups {
        among(group, &mut payments);
    }
    let owing = open.iter().filter(|(_, n)| *n > 0).count();
    let at_least = if exact {
        payments.len()
    } else {
        // Everybody left pays or is paid at least once.
        paired + owing.max(open.len() - owing)
    };
    Some(Settled { payments, at_least })
}

/// The size of a net amount, which [`settle`] has seen to fit.
fn whole(net: i128) -> u64 {
    u64::try_from(net.unsigned_abs()).unwrap_or(u64::MAX)
}

/// Lets everybody who owes exactly what somebody is owed pay them. It never
/// costs a payment: if a best answer has the two in two groups, moving them
/// together leaves as many.
fn pair_off(open: &mut Vec<(u32, i128)>, payments: &mut Vec<Payment>) {
    let mut owed: BTreeMap<i128, Vec<u32>> = BTreeMap::new();
    for (party, net) in open.iter().rev().filter(|(_, n)| *n < 0) {
        owed.entry(-net).or_default().push(*party);
    }
    let mut paid = Vec::new();
    open.retain(|(from, net)| {
        let Some(to) = owed.get_mut(net).and_then(Vec::pop) else {
            return true;
        };
        payments.push(Payment {
            from: *from,
            to,
            amount: whole(*net),
        });
        paid.push(to);
        false
    });
    paid.sort_unstable();
    open.retain(|(party, _)| paid.binary_search(party).is_err());
}

/// The most groups of `open` that are each even by themselves, by looking
/// at every set of them.
fn even_groups(open: &[(u32, i128)]) -> Vec<Vec<(u32, i128)>> {
    let n = open.len();
    let mut sum = vec![0i128; 1 << n];
    // By set: how many groups can be taken off at most, one party after
    // another, and which party goes last.
    let mut most = vec![(0u8, 0u8); 1 << n];
    for set in 1usize..1 << n {
        let first = set.trailing_zeros() as usize;
        sum[set] = sum[set & (set - 1)] + open[first].1;
        let mut best = (0, 0);
        for (last, party) in (0u8..).zip(open).map(|(at, _)| (at, 1usize << at)) {
            if set & party != 0 && (best.0 < most[set ^ party].0 || set.is_power_of_two()) {
                best = (most[set ^ party].0, last);
            }
        }
        if best.0 == 0 {
            // Any of them may go last.
            best.1 = u8::try_from(first).unwrap_or(0);
        }
        most[set] = (best.0 + u8::from(sum[set] == 0), best.1);
    }
    let mut groups = Vec::new();
    let mut set = (1usize << n) - 1;
    let mut group = Vec::new();
    while set != 0 {
        if sum[set] == 0 && !group.is_empty() {
            groups.push(std::mem::take(&mut group));
        }
        let last = usize::from(most[set].1);
        group.push(open[last]);
        set ^= 1 << last;
    }
    if !group.is_empty() {
        groups.push(group);
    }
    groups
}

/// Settles a group with one payment fewer than it has parties, or less if
/// it happens to come out even on the way: whoever owes the most pays
/// whoever is owed the most.
fn among(group: Vec<(u32, i128)>, payments: &mut Vec<Payment>) {
    use std::collections::BinaryHeap;
    let mut owe: BinaryHeap<(u64, u32)> = BinaryHeap::new();
    let mut owed: BinaryHeap<(u64, u32)> = BinaryHeap::new();
    for (party, net) in group {
        let side = if net > 0 { &mut owe } else { &mut owed };
        side.push((whole(net), party));
    }
    while let (Some((has, from)), Some((wants, to))) = (owe.pop(), owed.pop()) {
        let amount = has.min(wants);
        payments.push(Payment { from, to, amount });
        if has > amount {
            owe.push((has - amount, from));
        }
        if wants > amount {
            owed.push((wants - amount, to));
        }
    }
}
