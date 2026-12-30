//! The fewest payments that settle everything.
//!
//! What stays owed after a clearing could be paid debt by debt. If all of
//! them agree that somebody else than their own debtor may pay them, it
//! takes far fewer payments: only what each party owes in the end counts.
//! With n parties who owe or are owed something in the end, n - 1 payments
//! always do, and every group among them that is even by itself saves one.
//!
//! How many such groups there are at most is a question nobody knows a
//! quick answer to for many parties. [`settle`] answers it exactly as long
//! as no more than [`EXACT`] are left once those with opposite amounts have
//! paired off, which never costs a payment. Beyond that it says how many
//! there would have to be at least.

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

/// Lets everybody who owes exactly what somebody is owed pay them.
///
/// In a best answer with the two in two groups, putting them together and
/// everybody else of both groups together leaves as many groups.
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
