//! Which line of one list is which line of another.
//!
//! A bank's statement and an office's own book tell the same payments in
//! different words, on days that differ by a weekend. Taking the lines one
//! by one and giving each the nearest that is left makes a mistake as soon
//! as two payments are alike: the first takes the second's partner, and two
//! wrong pairs look as good as two right ones. [`pair`] weighs all of them
//! together. It is given what each possible pair costs and what it costs to
//! leave a line alone, and finds the pairing that costs the least of all
//! there are. [`crate::flow`] finds it and proves it.
//!
//! A best pairing need not be the only one. Two payments of the same amount
//! on the same day to the same payee can be swapped, and no list says which
//! is which. Every pair is therefore told apart by whether it is in *all*
//! best pairings or only in this one ([`Pair::sure`]).
//!
//! What is left over may be one line here and several there: a bank books
//! in one sum what the office paid as five. [`split`] looks for the lines
//! that add up to one, and answers only if one set of them does.

use std::cmp::Reverse;

use crate::flow::{self, Arc, Fault};

/// Two lines that may be the same, and how little they look it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Maybe {
    /// A line of the first list.
    pub one: u32,
    /// A line of the second.
    pub other: u32,
    /// How far apart they are. Twice what a line costs alone, or more, and
    /// they are never paired.
    pub cost: u64,
}

/// Two lines that are taken to be the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    /// Which of the possible pairs it is, by its place.
    pub maybe: usize,
    /// Whether no other pairing is as good without this pair.
    pub sure: bool,
}

/// Finds the pairing of least cost among `ones` lines and `others`, where
/// each line that stays alone costs `alone`. The pairs come in the sequence
/// of the first list.
///
/// # Errors
///
/// A possible pair names a line there is not, or costs more than
/// [`flow::DEAREST`]. The fault names its place.
pub fn pair(ones: u32, others: u32, maybes: &[Maybe], alone: u64) -> Result<Vec<Pair>, Fault> {
    let bad = |m: &Maybe| m.one >= ones || m.other >= others || m.cost > flow::DEAREST;
    if let Some(at) = maybes.iter().position(bad) {
        return Err(Fault::Arc(at));
    }
    let places = ones.checked_add(others).and_then(|n| n.checked_add(2));
    let places = places.ok_or(Fault::Shape)?;
    let (source, target) = (places - 2, places - 1);
    let mut arcs: Vec<Arc> = maybes
        .iter()
        .map(|m| one_from(m.one, ones + m.other, m.cost))
        .collect();
    arcs.extend((0..ones).map(|one| one_from(source, one, 0)));
    // A line of the first list that stays alone leaves one of the second
    // alone with it, beyond those that are alone in any case.
    let both = alone.saturating_mul(2).min(flow::DEAREST);
    arcs.extend((0..ones).map(|one| one_from(one, target, both)));
    arcs.extend((0..others).map(|other| one_from(ones + other, target, 0)));
    let sent = flow::send(places, &arcs, source, target)?;
    flow::verify(places, &arcs, source, target, &sent)?;

    // Another pairing as good differs from this one by going round a loop
    // that costs nothing. A pair is in all of them if it is on no such loop.
    let climbs = |a: &Arc| sent.levels[a.to as usize] - sent.levels[a.from as usize];
    let mut free = Vec::new();
    for (arc, through) in arcs.iter().zip(&sent.through) {
        if i64::try_from(arc.cost) == Ok(climbs(arc)) {
            if *through < arc.room {
                free.push((arc.from, arc.to));
            }
            if *through > 0 {
                free.push((arc.to, arc.from));
            }
        }
    }
    let loops = knots(places, &free);
    let mut pairs: Vec<Pair> = (0..maybes.len())
        .filter(|at| sent.through[*at] > 0)
        .map(|at| Pair {
            maybe: at,
            sure: loops[arcs[at].from as usize] != loops[arcs[at].to as usize],
        })
        .collect();
    pairs.sort_unstable_by_key(|p| maybes[p.maybe].one);
    Ok(pairs)
}

fn one_from(from: u32, to: u32, cost: u64) -> Arc {
    Arc {
        from,
        to,
        room: 1,
        cost,
    }
}

/// By place, the number of the loops it is on: two places have the same
/// when there is a way from each to the other (Tarjan, with the recursion
/// written out).
fn knots(places: u32, ways: &[(u32, u32)]) -> Vec<u32> {
    const NONE: u32 = u32::MAX;
    let n = places as usize;
    let mut first = vec![0usize; n + 1];
    for (from, _) in ways {
        first[*from as usize + 1] += 1;
    }
    for at in 0..n {
        first[at + 1] += first[at];
    }
    let mut next = first.clone();
    let mut to = vec![0u32; ways.len()];
    for (from, there) in ways {
        to[next[*from as usize]] = *there;
        next[*from as usize] += 1;
    }
    let mut next = first.clone();
    let (mut knot, mut low) = (vec![NONE; n], vec![0u32; n]);
    let (mut clock, mut count) = (0u32, 0u32);
    let (mut path, mut open) = (Vec::new(), Vec::new());
    for root in 0..places {
        if low[root as usize] != 0 {
            continue;
        }
        path.push((root, 0));
        while let Some((place, entered)) = path.last_mut() {
            let here = *place as usize;
            if *entered == 0 {
                clock += 1;
                *entered = clock;
                low[here] = clock;
                open.push(*place);
            }
            if next[here] < first[here + 1] {
                let there = to[next[here]];
                next[here] += 1;
                if low[there as usize] == 0 {
                    path.push((there, 0));
                } else if knot[there as usize] == NONE {
                    low[here] = low[here].min(low[there as usize]);
                }
                continue;
            }
            let (place, entered) = (*place, *entered);
            path.pop();
            if let Some((parent, _)) = path.last() {
                let parent = *parent as usize;
                low[parent] = low[parent].min(low[here]);
            }
            if low[here] == entered {
                while let Some(member) = open.pop() {
                    knot[member as usize] = count;
                    if member == place {
                        break;
                    }
                }
                count += 1;
            }
        }
    }
    knot
}

/// What [`split`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Split {
    /// Nothing adds up to it.
    None,
    /// These do, by their places, and no others.
    Only(Vec<usize>),
    /// More than one set of lines does.
    Several,
    /// There was too much to try, and up to there not more than one set.
    Unknown,
}

/// Looks among `parts` for two or more, and no more than `most`, that add
/// up to `whole`. All are of one sign, here without it. At most `steps`
/// sums are tried.
pub fn split(whole: u64, parts: &[u64], most: usize, mut steps: usize) -> Split {
    // Largest first: what is too large is passed over early, and what is
    // left is too small early.
    let mut by_size: Vec<usize> = (0..parts.len()).filter(|i| parts[*i] > 0).collect();
    by_size.sort_by_key(|i| (Reverse(parts[*i]), *i));
    let sizes: Vec<u64> = by_size.iter().map(|i| parts[*i]).collect();
    let mut found: Option<Vec<usize>> = None;
    let mut taken: Vec<usize> = Vec::new();
    let mut left = whole;
    let mut at = 0;
    loop {
        if left == 0 && taken.len() > 1 {
            if found.is_some() {
                return Split::Several;
            }
            found = Some(taken.iter().map(|i| by_size[*i]).collect());
        }
        let few = most.saturating_sub(taken.len());
        // The first that is no larger than what is left.
        let at_least = at + sizes[at..].partition_point(|s| *s > left);
        let fits = left > 0 && few > 0 && at_least < sizes.len() && {
            // Even the largest that may come cannot make it up.
            let largest = u128::from(sizes[at_least]) * few as u128;
            largest >= u128::from(left)
        };
        if fits {
            if steps == 0 {
                return Split::Unknown;
            }
            steps -= 1;
            taken.push(at_least);
            left -= sizes[at_least];
            at = at_least + 1;
        } else if let Some(last) = taken.pop() {
            left += sizes[last];
            at = last + 1;
        } else {
            break;
        }
    }
    match found {
        Some(mut lines) => {
            lines.sort_unstable();
            Split::Only(lines)
        }
        None => Split::None,
    }
}
