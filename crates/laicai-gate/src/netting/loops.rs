//! The most debt that can be cancelled around loops.
//!
//! Turned round, the question is what is the least that must stay owed.
//! Whatever is cancelled, a party that owes more than it is owed goes on
//! owing the difference, so the debts left open are a flow from those
//! parties to the ones owed more than they owe, along the debts there are.
//! The least that stays owed is the flow that crosses the fewest debts.
//!
//! [`super::flow`] finds it. This file asks it as small a question as it
//! can: debts on no loop are left out, and parties who have nothing to
//! decide are drawn together with a neighbour ([`Knot::draw`]). The levels
//! that come back are also the proof, once everybody is put back in their
//! place. [`super::certificate`] reads them and does not read this file.

use super::certificate::{Certificate, Clearing};
use super::flow::{Arc, Flow, NONE};
use super::{Debt, Purse, Unfit};

/// Works out a clearing of `debts` between parties numbered from nought to
/// `parties`: the most that can be cancelled with the cash in `purses`, and
/// with the least of that cash. Everybody's net position stays as it was.
pub fn clear(parties: u32, debts: &[Debt], purses: &[Purse]) -> Result<Clearing, Unfit> {
    super::fit(parties, debts, purses)?;
    let web = Web::of(parties, debts, purses);
    let (component, count) = web.components();
    let mut knot = Knot::of(&web, &component, count);
    let outside = web.outside.map(|o| knot.group[o as usize]);
    let outside = outside.filter(|o| *o != NONE);
    if web.outside.is_none() {
        knot.draw();
    }
    let mut over = vec![0i64; knot.groups];
    for (a, at) in knot.arcs.iter().zip(&knot.from_web) {
        if (*at as usize) < web.debts {
            over[a.from as usize] += a.amount;
            over[a.to as usize] -= a.amount;
        }
    }
    let mut flow = Flow::new(&knot.arcs, over);
    flow.settle();
    let raised = outside.map_or_else(Vec::new, |o| flow.spare_cash(o));
    Ok(read(&web, &component, &knot, &flow, &raised))
}

/// The debts as they were given, then the ways cash can come in and go
/// out, each an arc between two of `nodes`. The world outside is the last
/// node, and is there only if somebody brings cash.
struct Web {
    nodes: usize,
    outside: Option<u32>,
    arcs: Vec<(u32, u32, i64)>,
    debts: usize,
    purses: usize,
    /// Arcs by the node they leave.
    first: Vec<u32>,
    leaving: Vec<u32>,
}

impl Web {
    fn of(parties: u32, debts: &[Debt], purses: &[Purse]) -> Web {
        let outside = (!purses.is_empty()).then_some(parties);
        let nodes = parties as usize + usize::from(outside.is_some());
        let more = outside.map_or(0, |_| purses.len() + parties as usize);
        let mut arcs = Vec::with_capacity(debts.len() + more);
        arcs.extend(debts.iter().map(|d| (d.from, d.to, signed(d.amount))));
        if let Some(outside) = outside {
            arcs.extend(purses.iter().map(|p| (outside, p.party, signed(p.cash))));
            // More room than there is cash, so that no way out is ever
            // full and the levels owe nothing to one that is.
            let all = purses.iter().map(|p| signed(p.cash)).sum::<i64>() + 1;
            arcs.extend((0..parties).map(|p| (p, outside, all)));
        }
        let mut first = vec![0u32; nodes + 1];
        for (from, ..) in &arcs {
            first[*from as usize + 1] += 1;
        }
        for i in 0..nodes {
            first[i + 1] += first[i];
        }
        let mut next = first.clone();
        let mut leaving = vec![0u32; arcs.len()];
        for (at, (from, ..)) in (0u32..).zip(&arcs) {
            let place = &mut next[*from as usize];
            leaving[*place as usize] = at;
            *place += 1;
        }
        Web {
            nodes,
            outside,
            arcs,
            debts: debts.len(),
            purses: purses.len(),
            first,
            leaving,
        }
    }

    /// Which strongly connected component each node is in (Tarjan, with
    /// the recursion written out). A debt between two components is on no
    /// loop. Components come numbered against the direction of the debts:
    /// one that leaves its component goes to a lower number.
    fn components(&self) -> (Vec<u32>, usize) {
        let mut component = vec![NONE; self.nodes];
        let mut low = vec![0u32; self.nodes];
        let mut next = self.first.clone();
        let (mut path, mut open) = (Vec::new(), Vec::new());
        let (mut clock, mut count) = (0u32, 0u32);
        for root in 0..self.nodes {
            if low[root] != 0 {
                continue;
            }
            clock += 1;
            low[root] = clock;
            path.push((root, clock));
            open.push(root);
            while let Some(&(node, entered)) = path.last() {
                if next[node] < self.first[node + 1] {
                    let to = self.arcs[self.leaving[next[node] as usize] as usize].1 as usize;
                    next[node] += 1;
                    if low[to] == 0 {
                        clock += 1;
                        low[to] = clock;
                        path.push((to, clock));
                        open.push(to);
                    } else if component[to] == NONE {
                        low[node] = low[node].min(low[to]);
                    }
                    continue;
                }
                path.pop();
                if let Some(&(parent, _)) = path.last() {
                    low[parent] = low[parent].min(low[node]);
                }
                if low[node] == entered {
                    while let Some(member) = open.pop() {
                        component[member] = count;
                        if member == node {
                            break;
                        }
                    }
                    count += 1;
                }
            }
        }
        (component, count as usize)
    }
}

/// The part of the web that is on loops, drawn together as far as it goes
/// without asking.
struct Knot {
    /// Which group each node of the web is in, or `NONE` if it is on no
    /// loop, and how many levels it stands above the group's own.
    group: Vec<u32>,
    above: Vec<i64>,
    groups: usize,
    /// The arcs left between groups, and which arc of the web each is.
    arcs: Vec<Arc>,
    from_web: Vec<u32>,
    /// Arcs inside a group: those that follow from the others, because one
    /// of their ends has no other arc on that side.
    follow: Vec<u32>,
    /// Those that go round in the group and are cancelled whole.
    whole: Vec<u32>,
}

impl Knot {
    fn of(web: &Web, component: &[u32], count: usize) -> Knot {
        let mut size = vec![0u32; count];
        for c in component {
            size[*c as usize] += 1;
        }
        // Parties of one component lie together.
        let mut start = vec![0u32; count];
        let mut groups = 0u32;
        for (start, size) in start.iter_mut().zip(&size) {
            *start = groups;
            groups += if *size > 1 { *size } else { 0 };
        }
        let mut group = vec![NONE; web.nodes];
        for (c, group) in component.iter().zip(&mut group) {
            if size[*c as usize] > 1 {
                *group = start[*c as usize];
                start[*c as usize] += 1;
            }
        }
        let (mut arcs, mut from_web) = (Vec::new(), Vec::new());
        for (at, (from, to, amount)) in (0u32..).zip(&web.arcs) {
            if component[*from as usize] != component[*to as usize] {
                continue;
            }
            // An arc is what may stay owed. Cash stands in for what stays
            // owed, so its arcs run the other way: from who pays it,
            // outside. It climbs nothing.
            let (from, to) = (group[*from as usize], group[*to as usize]);
            let debt = (at as usize) < web.debts;
            let (from, to) = if debt { (from, to) } else { (to, from) };
            arcs.push(Arc {
                from,
                to,
                length: i32::from(debt),
                amount: *amount,
            });
            from_web.push(at);
        }
        Knot {
            above: vec![0; web.nodes],
            group,
            groups: groups as usize,
            arcs,
            from_web,
            follow: Vec::new(),
            whole: Vec::new(),
        }
    }

    /// Draws parties together as long as that gets anywhere.
    ///
    /// If only one party owes Ben, and owes him no less than he owes to
    /// everybody, then whatever is cancelled of what he owes is cancelled
    /// of what he is owed, and there is nothing to decide about it. He can
    /// stand with the one who owes him, a level higher, and so can somebody
    /// who owes only one party, a level lower, if it is no less than
    /// everything they are owed. What then goes round inside a group only
    /// helps, and is cancelled whole.
    fn draw(&mut self) {
        while !self.arcs.is_empty() {
            let before = self.arcs.len();
            self.draw_once();
            if self.arcs.len() + before / 32 >= before {
                break;
            }
        }
    }

    fn draw_once(&mut self) {
        // By group: how many arcs come and go, and how much they add up to.
        let mut comes = vec![(0u32, 0i64); self.groups];
        let mut goes = vec![(0u32, 0i64); self.groups];
        for a in &self.arcs {
            let (come, go) = (&mut comes[a.to as usize], &mut goes[a.from as usize]);
            *come = (come.0 + 1, come.1 + a.amount);
            *go = (go.0 + 1, go.1 + a.amount);
        }
        // A group that others are drawn to keeps the one arc it has on a
        // side, or has used it up, and the sum on its other side only gets
        // smaller. So all of this round can be decided on the sums above,
        // as long as each group is itself drawn only once.
        let mut ties = Ties::new(self.groups);
        let mut drawn = vec![false; self.groups];
        let mut kept = 0;
        for at in 0..self.arcs.len() {
            let (a, from_web) = (self.arcs[at], self.from_web[at]);
            let (from, to) = (a.from as usize, a.to as usize);
            // Who is drawn, to whom, and how far above them they stand.
            let (one, other, above) = if comes[to].0 == 1 && a.amount >= goes[to].1 && !drawn[to] {
                (a.to, a.from, i64::from(a.length))
            } else if goes[from].0 == 1 && a.amount >= comes[from].1 && !drawn[from] {
                (a.from, a.to, -i64::from(a.length))
            } else {
                (a.to, a.to, 0)
            };
            if ties.tie(one, other, above) {
                drawn[one as usize] = true;
                self.follow.push(from_web);
            } else {
                self.arcs[kept] = a;
                self.from_web[kept] = from_web;
                kept += 1;
            }
        }
        self.arcs.truncate(kept);
        self.from_web.truncate(kept);

        let mut name = vec![NONE; self.groups];
        let mut groups = 0;
        for at in (0u32..).take(self.groups) {
            if ties.root(at).0 == at {
                name[at as usize] = groups;
                groups += 1;
            }
        }
        self.groups = groups as usize;
        for (group, above) in self.group.iter_mut().zip(&mut self.above) {
            if *group != NONE {
                let (root, more) = ties.root(*group);
                *group = name[root as usize];
                *above += more;
            }
        }
        let mut kept = 0;
        for at in 0..self.arcs.len() {
            let a = self.arcs[at];
            let ((from, low), (to, high)) = (ties.root(a.from), ties.root(a.to));
            if from == to {
                self.whole.push(self.from_web[at]);
                continue;
            }
            // Lengths add up along a path that is no longer than there are
            // parties, and there are fewer of those than `flow::PARTIES`.
            let length = i64::from(a.length) + low - high;
            self.arcs[kept] = Arc {
                from: name[from as usize],
                to: name[to as usize],
                length: i32::try_from(length).unwrap_or(i32::MAX),
                amount: a.amount,
            };
            self.from_web[kept] = self.from_web[at];
            kept += 1;
        }
        self.arcs.truncate(kept);
        self.from_web.truncate(kept);
    }

    /// How much of each arc of the web is cancelled, or paid if it is cash.
    fn moved(&self, web: &Web, flow: &Flow) -> Vec<i64> {
        let mut moved = vec![0i64; web.arcs.len()];
        for (at, from_web) in self.from_web.iter().enumerate() {
            let at_web = *from_web as usize;
            let sent = flow.sent(at);
            let debt = at_web < web.debts;
            moved[at_web] = if debt {
                web.arcs[at_web].2 - sent
            } else {
                sent
            };
        }
        for at in &self.whole {
            moved[*at as usize] = web.arcs[*at as usize].2;
        }
        // What follows is what keeps everybody even. Arcs that follow make
        // up trees, so there is always a party for whom only one is open.
        let mut over = vec![0i64; web.nodes];
        for ((from, to, _), moved) in web.arcs.iter().zip(&moved) {
            over[*from as usize] += moved;
            over[*to as usize] -= moved;
        }
        let mut open = vec![(0u32, 0u32); web.nodes];
        for at in &self.follow {
            let (from, to, _) = web.arcs[*at as usize];
            for node in [from, to] {
                let (count, which) = open[node as usize];
                open[node as usize] = (count + 1, which ^ at);
            }
        }
        for leaf in 0..web.nodes {
            let mut node = leaf;
            while let (1, at) = open[node] {
                let (from, to, _) = web.arcs[at as usize];
                let other = if from as usize == node { to } else { from } as usize;
                let amount = if from as usize == node {
                    -over[node]
                } else {
                    over[node]
                };
                moved[at as usize] = amount;
                over[from as usize] += amount;
                over[to as usize] -= amount;
                open[node] = (0, 0);
                open[other] = (open[other].0 - 1, open[other].1 ^ at);
                node = other;
            }
        }
        moved
    }
}

/// Who stands with whom and how many levels above (union and find, with a
/// distance on every link).
struct Ties {
    up: Vec<(u32, i64)>,
}

impl Ties {
    fn new(n: usize) -> Ties {
        Ties {
            up: (0u32..).take(n).map(|at| (at, 0)).collect(),
        }
    }

    fn root(&mut self, at: u32) -> (u32, i64) {
        let (mut root, mut above) = (at, 0);
        while self.up[root as usize].0 != root {
            above += self.up[root as usize].1;
            root = self.up[root as usize].0;
        }
        let (mut here, mut left) = (at, above);
        while here != root {
            let (up, more) = self.up[here as usize];
            self.up[here as usize] = (root, left);
            (here, left) = (up, left - more);
        }
        (root, above)
    }

    /// Stands `one`, who has not been drawn to anybody yet, and whoever
    /// stands with them, so many levels above `other`. Says no if they are
    /// together already.
    ///
    /// It is `other`'s group that keeps its own level. Whatever comes to a
    /// group then comes to it no higher than that level, whatever goes from
    /// it goes no lower, and so no arc between two groups has a length
    /// below one: this is so for one party, and it stays so when somebody
    /// is drawn in along the only arc they have on a side.
    fn tie(&mut self, one: u32, other: u32, above: i64) -> bool {
        let (root, more) = self.root(other);
        if root == one || one == other {
            return false;
        }
        self.up[one as usize] = (root, above + more);
        true
    }
}

/// The answer in the numbering of the question.
fn read(web: &Web, component: &[u32], knot: &Knot, flow: &Flow, raised: &[bool]) -> Clearing {
    let moved = knot.moved(web, flow);
    let (cleared, cash) = moved.split_at(web.debts);
    let (paid, received) = cash.split_at(web.purses);
    let amounts = |of: &[i64]| of.iter().map(|a| unsigned(*a)).collect::<Vec<u64>>();

    // Debts on no loop only ever go from a higher component to a lower
    // one. Standing every component wholly above the ones that lead to it,
    // with a level between, makes each of them climb more than one.
    let count = component.iter().max().map_or(0, |c| *c as usize + 1);
    let mut levels: Vec<i64> = knot
        .group
        .iter()
        .zip(&knot.above)
        .map(|(group, above)| match *group {
            NONE => 0,
            group => flow.level(group) + above,
        })
        .collect();
    let mut reach = vec![(i64::MAX, i64::MIN); count];
    for (level, c) in levels.iter().zip(component) {
        let (lowest, highest) = &mut reach[*c as usize];
        *lowest = (*lowest).min(*level);
        *highest = (*highest).max(*level);
    }
    let mut base = 0;
    for (lowest, highest) in reach.iter_mut().rev() {
        let height = *highest - *lowest;
        *lowest -= base;
        base += height + 2;
    }
    for (level, c) in levels.iter_mut().zip(component) {
        *level -= reach[*c as usize].0;
    }
    let raised = |group: &u32| raised.get(*group as usize).copied().unwrap_or(false);
    let mut raised: Vec<bool> = knot.group.iter().map(raised).collect();
    let outside = web.outside.and_then(|_| {
        raised.pop();
        levels.pop()
    });
    Clearing {
        cleared: amounts(cleared),
        paid: amounts(paid),
        received: amounts(received),
        certificate: Certificate {
            levels,
            raised,
            outside: outside.unwrap_or(0),
        },
    }
}

/// [`super::fit`] has made sure that every sum of amounts fits.
fn signed(amount: u64) -> i64 {
    i64::try_from(amount).unwrap_or(i64::MAX)
}

fn unsigned(amount: i64) -> u64 {
    u64::try_from(amount).unwrap_or(0)
}
