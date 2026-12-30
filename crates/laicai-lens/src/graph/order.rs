//! Which funds hold which, what holds itself, and the order in which all can be worked out.

use std::thread;

use laicai_core::{InstrumentId, Ppb};

use super::flatten::SHARED;
use super::{GraphError, ONE, dense};

/// Something a fund holds: an issuer by slot or a fund by number, told
/// apart by the top bit.
#[derive(Clone, Copy)]
pub(super) struct Part(u32);

pub(super) enum Place {
    Issuer(u32),
    Fund(u32),
}

impl Part {
    const FUND: u32 = 1 << 31;

    pub(super) fn issuer(slot: u32) -> Part {
        assert!(slot < Part::FUND, "fewer than 2 billion issuers");
        Part(slot)
    }

    pub(super) fn fund(number: u32) -> Part {
        assert!(number < Part::FUND, "fewer than 2 billion funds");
        Part(number | Part::FUND)
    }

    pub(super) fn place(self) -> Place {
        if self.0 & Part::FUND == 0 {
            Place::Issuer(self.0)
        } else {
            Place::Fund(self.0 & !Part::FUND)
        }
    }
}

/// What each fund holds, by number, in one array.
pub(super) struct Edges {
    pub(super) offsets: Vec<usize>,
    pub(super) to: Vec<(Part, u64)>,
    /// The funds each fund holds, once for every time it does, again.
    pub(super) inner_offsets: Vec<usize>,
    pub(super) inner: Vec<u32>,
}

impl Edges {
    pub(super) fn new() -> Edges {
        Edges {
            offsets: vec![0],
            to: Vec::new(),
            inner_offsets: vec![0],
            inner: Vec::new(),
        }
    }

    /// Puts the funds of `more` after these.
    pub(super) fn append(&mut self, more: &Edges) {
        let (from, inner_from) = (self.to.len(), self.inner.len());
        self.to.extend(&more.to);
        self.inner.extend(&more.inner);
        let ends = more.offsets[1..].iter().map(|end| from + end);
        self.offsets.extend(ends);
        let ends = more.inner_offsets[1..].iter().map(|end| inner_from + end);
        self.inner_offsets.extend(ends);
    }

    /// Looks every constituent up once, and refuses what cannot be a fund.
    /// `code` is what each of `ids` is, and `funds` which are funds.
    pub(super) fn resolve(
        ids: &[InstrumentId],
        code: &[Part],
        funds: &[(InstrumentId, &Vec<(InstrumentId, Ppb)>)],
        workers: usize,
    ) -> Result<Edges, GraphError> {
        // Numbers given out in turn need no search, only a table.
        let most = ids.last().map_or(0, |id| id.0 as usize);
        let mut table = Vec::new();
        if most / 4 <= ids.len() {
            table.resize(most + 1, None);
            for (id, code) in ids.iter().zip(code) {
                table[id.0 as usize] = Some(*code);
            }
        }
        let place = |id: InstrumentId| {
            if table.is_empty() {
                ids.binary_search(&id).ok().map(|i| code[i])
            } else {
                *table.get(id.0 as usize)?
            }
        };
        let some = |funds: &[(InstrumentId, &Vec<(InstrumentId, Ppb)>)]| {
            let mut edges = Edges::new();
            for (fund, parts) in funds {
                edges.add(*fund, *parts, place)?;
            }
            Ok(edges)
        };
        let all: usize = funds.iter().map(|(_, parts)| parts.len()).sum();
        if workers == 1 || all < SHARED {
            return some(funds);
        }
        // As many constituents to each worker as to the next. What is wrong
        // with the first fund that is wrong is said, however many there are.
        let mut shares = Vec::new();
        let (mut from, mut size) = (0, 0);
        for (at, (_, parts)) in funds.iter().enumerate() {
            size += parts.len();
            if size >= all.div_ceil(workers) || at + 1 == funds.len() {
                shares.push(&funds[from..=at]);
                (from, size) = (at + 1, 0);
            }
        }
        let mut edges = Edges::new();
        edges.to.reserve_exact(all);
        thread::scope(|scope| {
            let some = &some;
            let work = |share| scope.spawn(move || some(share));
            let work: Vec<_> = shares.into_iter().map(work).collect();
            for share in work {
                edges.append(&share.join().expect("it does not panic")?);
            }
            Ok(edges)
        })
    }

    /// Adds the next fund. What it holds none of, it does not hold.
    pub(super) fn add<'a>(
        &mut self,
        fund: InstrumentId,
        parts: impl IntoIterator<Item = &'a (InstrumentId, Ppb)>,
        place: impl Fn(InstrumentId) -> Option<Part>,
    ) -> Result<(), GraphError> {
        let mut total: u64 = 0;
        for (child, w) in parts {
            let part = place(*child).ok_or(GraphError::UnknownConstituent {
                fund,
                missing: *child,
            })?;
            let w = u64::try_from(w.0).map_err(|_| GraphError::BadWeights(fund))?;
            total = total.saturating_add(w);
            if w != 0 {
                self.to.push((part, w));
                if let Place::Fund(child) = part.place() {
                    self.inner.push(child);
                }
            }
        }
        if total > ONE {
            return Err(GraphError::BadWeights(fund));
        }
        self.offsets.push(self.to.len());
        self.inner_offsets.push(self.inner.len());
        Ok(())
    }

    pub(super) fn of(&self, fund: u32) -> &[(Part, u64)] {
        &self.to[self.offsets[fund as usize]..self.offsets[fund as usize + 1]]
    }

    pub(super) fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    /// The funds a fund holds, once for every time it does.
    pub(super) fn funds_in(&self, fund: u32) -> impl Iterator<Item = u32> + '_ {
        let at = fund as usize;
        self.inner[self.inner_offsets[at]..self.inner_offsets[at + 1]]
            .iter()
            .copied()
    }

    /// Every fund with each fund it holds.
    pub(super) fn between(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        (0..dense(self.len())).flat_map(|fund| self.funds_in(fund).map(move |child| (fund, child)))
    }
}

/// The order funds are worked out in.
pub(super) struct Order {
    /// Everything in a level holds, outside its own ring, only what is in
    /// the levels before it, so a level can be worked out in any order and
    /// by any number of threads. A ring is in one level, side by side.
    pub(super) levels: Vec<Vec<u32>>,
    /// Funds that hold each other, each ring in order.
    pub(super) rings: Vec<Vec<u32>>,
    /// Which ring each fund is in; empty if there are none.
    pub(super) ring_of: Vec<Option<usize>>,
    /// The funds that hold each fund, once for every time they do.
    pub(super) holders: Vec<Vec<u32>>,
}

impl Order {
    /// Kahn's algorithm, a level at a time. What it leaves behind is stuck on
    /// a ring; each ring is then taken as one.
    ///
    /// The error is every fund of a ring that holds nothing else.
    pub(super) fn of(edges: &Edges) -> Result<Order, Vec<u32>> {
        let mut order = Order {
            levels: Vec::new(),
            rings: Vec::new(),
            ring_of: Vec::new(),
            holders: vec![Vec::new(); edges.len()],
        };
        // Funds held and not yet worked out; a ring keeps its count with
        // its first fund.
        let mut pending = vec![0usize; edges.len()];
        for (fund, child) in edges.between() {
            if let Some(held_by) = order.holders.get_mut(child as usize) {
                held_by.push(fund);
                pending[fund as usize] += 1;
            }
        }
        let ready = |pending: &[usize]| -> Vec<u32> {
            (0..dense(pending.len()))
                .filter(|fund| pending[*fund as usize] == 0)
                .collect()
        };
        order.go(ready(&pending), &mut pending);
        let stuck: Vec<bool> = pending.iter().map(|left| *left > 0).collect();
        if !stuck.contains(&true) {
            return Ok(order);
        }

        order.rings = rings(edges, &stuck);
        order.ring_of = vec![None; edges.len()];
        for (at, ring) in order.rings.iter().enumerate() {
            for fund in ring {
                order.ring_of[*fund as usize] = Some(at);
            }
        }
        let leaks = |ring: &Vec<u32>| {
            ring.iter().any(|fund| {
                let within = |(part, w): &(Part, u64)| match part.place() {
                    Place::Fund(child) if ring.binary_search(&child).is_ok() => *w,
                    _ => 0,
                };
                edges.of(*fund).iter().map(within).sum::<u64>() < ONE
            })
        };
        let closed: Vec<&Vec<u32>> = order.rings.iter().filter(|ring| !leaks(ring)).collect();
        if !closed.is_empty() {
            let mut closed: Vec<u32> = closed.into_iter().flatten().copied().collect();
            closed.sort_unstable();
            return Err(closed);
        }
        let mut left = vec![0; edges.len()];
        for (fund, child) in edges.between() {
            if stuck.get(child as usize) == Some(&true) && !order.together(fund, child) {
                left[order.first(fund) as usize] += 1;
            }
        }
        let first = |fund: &u32| stuck[*fund as usize] && order.first(*fund) == *fund;
        let level: Vec<u32> = ready(&left)
            .into_iter()
            .filter(first)
            .flat_map(|fund| order.all_of(fund))
            .collect();
        order.go(level, &mut left);
        Ok(order)
    }

    /// Goes on from `level` for as long as there is something to go on to.
    pub(super) fn go(&mut self, mut level: Vec<u32>, pending: &mut [usize]) {
        while !level.is_empty() {
            let mut next = Vec::new();
            for child in &level {
                for fund in &self.holders[*child as usize] {
                    if self.together(*fund, *child) {
                        continue;
                    }
                    let first = self.first(*fund);
                    pending[first as usize] -= 1;
                    if pending[first as usize] == 0 {
                        next.extend(self.all_of(first));
                    }
                }
            }
            self.levels.push(std::mem::replace(&mut level, next));
        }
    }

    /// The ring `fund` is in, if it is in one.
    pub(super) fn ring(&self, fund: u32) -> Option<&[u32]> {
        let at = (*self.ring_of.get(fund as usize)?)?;
        Some(&self.rings[at])
    }

    pub(super) fn together(&self, a: u32, b: u32) -> bool {
        self.ring(a)
            .is_some_and(|ring| ring.binary_search(&b).is_ok())
    }

    pub(super) fn first(&self, fund: u32) -> u32 {
        self.ring(fund).map_or(fund, |ring| ring[0])
    }

    /// What is worked out together with `first`, itself included.
    pub(super) fn all_of(&self, first: u32) -> Vec<u32> {
        self.ring(first)
            .map_or_else(|| vec![first], <[u32]>::to_vec)
    }
}

/// The strongly connected components among the funds in `stuck` that are
/// rings: more than one fund, or one that holds itself (Tarjan, with the
/// stack written out, since a chain of funds may be longer than ours).
pub(super) fn rings(edges: &Edges, stuck: &[bool]) -> Vec<Vec<u32>> {
    const UNSEEN: usize = usize::MAX;
    let mut seen_at = vec![UNSEEN; edges.len()];
    // The earliest fund still open that each one reaches.
    let mut reaches = vec![UNSEEN; edges.len()];
    let mut open = Vec::new();
    let mut is_open = vec![false; edges.len()];
    let mut seen = 0;
    let mut rings = Vec::new();
    for start in (0..dense(edges.len())).filter(|fund| stuck[*fund as usize]) {
        if seen_at[start as usize] != UNSEEN {
            continue;
        }
        let mut path = vec![(start, edges.funds_in(start))];
        while let Some((fund, children)) = path.last_mut() {
            let at = *fund as usize;
            if seen_at[at] == UNSEEN {
                (seen_at[at], reaches[at]) = (seen, seen);
                seen += 1;
                open.push(*fund);
                is_open[at] = true;
            }
            if let Some(child) = children.next() {
                if stuck.get(child as usize) != Some(&true) {
                    continue;
                }
                if seen_at[child as usize] == UNSEEN {
                    path.push((child, edges.funds_in(child)));
                } else if is_open[child as usize] {
                    reaches[at] = reaches[at].min(seen_at[child as usize]);
                }
                continue;
            }
            path.pop();
            if let Some((above, _)) = path.last() {
                let above = *above as usize;
                reaches[above] = reaches[above].min(reaches[at]);
            }
            if reaches[at] == seen_at[at] {
                let fund = dense(at);
                let from = open.iter().rposition(|f| *f == fund).expect("still open");
                let mut ring = open.split_off(from);
                for f in &ring {
                    is_open[*f as usize] = false;
                }
                if ring.len() > 1 || edges.funds_in(fund).any(|child| child == fund) {
                    ring.sort_unstable();
                    rings.push(ring);
                }
            }
        }
    }
    rings.sort_unstable();
    rings
}
