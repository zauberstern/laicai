//! The most that can go from one place to another, for the least cost, and
//! a proof that it is.
//!
//! Which account should pay which bill, which line of a statement is which
//! line of the book, how much of what somebody received can have come from
//! a stranger: each is a question about sending something through a network
//! whose arcs have room for only so much. [`send`] answers it exactly, in
//! whole numbers, and what it returns carries two proofs that [`verify`]
//! reads in one pass without trusting the search.
//!
//! * **There is no more.** `reached` is a set of places with the source in
//!   it and the target outside. Every arc that leaves it is full and every
//!   arc that enters it is empty, so all that can cross has crossed (Ford
//!   and Fulkerson, 1956).
//! * **It costs no less.** `levels` puts a price on every place. No arc
//!   with room left climbs more than it costs, and none in use climbs less,
//!   so any other way of sending as much gives back on one arc what it
//!   saves on another.
//!
//! The method is the primal-dual one: measure the cheapest way to every
//! place, fill all the ways that cost exactly that, measure again. Within
//! one price the filling is Dinic's.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

/// Room without a limit.
pub const ENDLESS: u64 = u64::MAX;

/// The most one unit may cost on one arc.
pub const DEAREST: u64 = 1 << 30;

/// A way from one place to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arc {
    /// Where it begins.
    pub from: u32,
    /// Where it ends.
    pub to: u32,
    /// How much fits through it.
    pub room: u64,
    /// What one unit costs, no more than [`DEAREST`].
    pub cost: u64,
}

/// What is sent, and why nobody can send more or for less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    /// How much arrives.
    pub amount: u64,
    /// How much goes through each arc, in the sequence they were given.
    pub through: Vec<u64>,
    /// By place: whether it is on the source's side of the cut that nothing
    /// more fits through.
    pub reached: Vec<bool>,
    /// By place: its price.
    pub levels: Vec<i64>,
}

/// What is wrong with an answer, or with the question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// This arc names a place there is not, begins where it ends, or costs
    /// more than [`DEAREST`].
    Arc(usize),
    /// The source is the target, or one of them is not there.
    Ends,
    /// It is not about these places and arcs.
    Shape,
    /// More goes through this arc than fits.
    Crowded(usize),
    /// What comes to this place is not what leaves it.
    Lost(u32),
    /// More could be sent, for all the cut shows.
    MoreFits(usize),
    /// It could be cheaper, for all the prices show.
    Dear(usize),
}

fn fit(places: u32, arcs: &[Arc], source: u32, target: u32) -> Result<(), Fault> {
    if source >= places || target >= places || source == target {
        return Err(Fault::Ends);
    }
    if u32::try_from(arcs.len()).map_or(true, |n| n >= u32::MAX / 2) {
        return Err(Fault::Shape);
    }
    let bad = |a: &Arc| a.from >= places || a.to >= places || a.from == a.to || a.cost > DEAREST;
    match arcs.iter().position(bad) {
        Some(at) => Err(Fault::Arc(at)),
        None => Ok(()),
    }
}

/// Sends as much as fits from `source` to `target`, for the least cost.
///
/// # Errors
///
/// The question makes no sense, or without a limit on some way from the
/// source to the target the answer would have none ([`Fault::Ends`]).
pub fn send(places: u32, arcs: &[Arc], source: u32, target: u32) -> Result<Sent, Fault> {
    send_over(places, arcs, source, target, |_| false)
}

/// [`send`] for a network in which some arcs only stay with the same
/// somebody, by their number.
///
/// Dinic's rounds are as many as there are lengths of a route, and through a
/// day of a busy account a route has hundreds of steps, nearly all of them
/// from one hour of the account to the next. If those count for nothing a
/// route is as long as there are payments in it, which is a few.
pub(crate) fn send_over(
    places: u32,
    arcs: &[Arc],
    source: u32,
    target: u32,
    stays: impl Fn(usize) -> bool,
) -> Result<Sent, Fault> {
    fit(places, arcs, source, target)?;
    let mut search = Search::new(places, arcs);
    search.stays = (0..arcs.len()).map(stays).collect();
    let costly = arcs.iter().any(|a| a.cost > 0);
    let mut amount = 0u64;
    while !costly || search.price(source, target) {
        while search.lay_out(source, target) {
            let more = search.fill(source, target);
            amount = amount.checked_add(more).ok_or(Fault::Ends)?;
        }
        if !costly {
            break;
        }
    }
    if amount >= ENDLESS / 2 {
        return Err(Fault::Ends);
    }
    let reached = search.reach(source);
    Ok(Sent {
        amount,
        through: (0..arcs.len()).map(|at| search.left[2 * at + 1]).collect(),
        reached,
        levels: search.level,
    })
}

/// Checks an answer without searching for one.
///
/// # Errors
///
/// The first thing that does not hold.
pub fn verify(
    places: u32,
    arcs: &[Arc],
    source: u32,
    target: u32,
    sent: &Sent,
) -> Result<(), Fault> {
    fit(places, arcs, source, target)?;
    let n = places as usize;
    if sent.through.len() != arcs.len() || sent.reached.len() != n || sent.levels.len() != n {
        return Err(Fault::Shape);
    }
    if !sent.reached[source as usize] || sent.reached[target as usize] {
        return Err(Fault::Ends);
    }
    let mut stays = vec![0i128; n];
    for (at, (arc, through)) in arcs.iter().zip(&sent.through).enumerate() {
        if *through > arc.room {
            return Err(Fault::Crowded(at));
        }
        let (from, to) = (arc.from as usize, arc.to as usize);
        stays[from] -= i128::from(*through);
        stays[to] += i128::from(*through);
        let (out, back) = match (sent.reached[from], sent.reached[to]) {
            (true, false) => (true, false),
            (false, true) => (false, true),
            _ => (false, false),
        };
        if out && *through < arc.room || back && *through > 0 {
            return Err(Fault::MoreFits(at));
        }
        let climbs = i128::from(sent.levels[to]) - i128::from(sent.levels[from]);
        let cost = i128::from(arc.cost);
        if climbs > cost && *through < arc.room || climbs < cost && *through > 0 {
            return Err(Fault::Dear(at));
        }
    }
    stays[source as usize] += i128::from(sent.amount);
    stays[target as usize] -= i128::from(sent.amount);
    match (0u32..).zip(&stays).find(|(_, stays)| **stays != 0) {
        Some((place, _)) => Err(Fault::Lost(place)),
        None => Ok(()),
    }
}

/// The cut nearest the target, for an answer whose [`Sent::reached`] is the
/// one nearest the source. Everything is on the source's side of it from
/// which nothing more can be sent on to the target.
pub fn beyond_help(places: u32, arcs: &[Arc], target: u32, sent: &Sent) -> Vec<bool> {
    let search = Search::new(places, arcs);
    let mut beyond = vec![true; places as usize];
    beyond[target as usize] = false;
    let mut open = vec![target];
    while let Some(place) = open.pop() {
        for way in search.ways(place) {
            // The way from there to here is the other one of the two.
            let at = way.way as usize / 2;
            let through = sent.through[at];
            let room = if way.way % 2 == 1 {
                arcs[at].room - through
            } else {
                through
            };
            if room > 0 && beyond[way.to as usize] {
                beyond[way.to as usize] = false;
                open.push(way.to);
            }
        }
    }
    beyond
}

/// One end of an arc: which way it goes, twice its number and one more if
/// it goes against the arc.
#[derive(Clone, Copy, Default)]
struct Way {
    to: u32,
    way: u32,
}

struct Search {
    first: Vec<u32>,
    ways: Vec<Way>,
    /// By way, how much more fits through. What went along an arc can come
    /// back.
    left: Vec<u64>,
    cost: Vec<i64>,
    level: Vec<i64>,
    /// By arc: whether it counts for no step.
    stays: Vec<bool>,
    /// How many steps from the source, along ways of the least price.
    steps: Vec<u32>,
    next: Vec<u32>,
    open: VecDeque<u32>,
    /// By place: whether it is on the route or was given up.
    shut: Vec<bool>,
    route: Vec<Way>,
}

const FAR: u32 = u32::MAX;

impl Search {
    fn new(places: u32, arcs: &[Arc]) -> Search {
        let n = places as usize;
        let mut first = vec![0u32; n + 1];
        for arc in arcs {
            first[arc.from as usize + 1] += 1;
            first[arc.to as usize + 1] += 1;
        }
        for at in 0..n {
            first[at + 1] += first[at];
        }
        let mut next = first.clone();
        let mut ways = vec![Way::default(); 2 * arcs.len()];
        let mut left = Vec::with_capacity(2 * arcs.len());
        let mut cost = Vec::with_capacity(2 * arcs.len());
        for (at, arc) in (0u32..).zip(arcs) {
            for (here, to, way) in [(arc.from, arc.to, 2 * at), (arc.to, arc.from, 2 * at + 1)] {
                let place = &mut next[here as usize];
                ways[*place as usize] = Way { to, way };
                *place += 1;
            }
            left.extend([arc.room, 0]);
            // No more than `DEAREST`, so it fits.
            let one = i64::try_from(arc.cost).unwrap_or(i64::MAX);
            cost.extend([one, -one]);
        }
        Search {
            first,
            ways,
            left,
            cost,
            level: vec![0; n],
            steps: vec![FAR; n],
            next,
            stays: Vec::new(),
            open: VecDeque::new(),
            shut: vec![false; n],
            route: Vec::new(),
        }
    }

    fn ways(&self, place: u32) -> &[Way] {
        let place = place as usize;
        &self.ways[self.first[place] as usize..self.first[place + 1] as usize]
    }

    /// What a way costs beyond what it climbs: nothing on a cheapest route,
    /// and never less than nothing where there is room.
    fn beyond(&self, from: u32, way: Way) -> i64 {
        self.cost[way.way as usize] + self.level[from as usize] - self.level[way.to as usize]
    }

    /// Raises every place by how much further it is than its price says
    /// (Dijkstra). Says whether the target can be reached at all.
    fn price(&mut self, source: u32, target: u32) -> bool {
        let mut far = vec![i64::MAX; self.level.len()];
        let mut open = BinaryHeap::from([Reverse((0i64, source))]);
        far[source as usize] = 0;
        let mut most = None;
        while let Some(Reverse((here, place))) = open.pop() {
            if here > far[place as usize] {
                continue;
            }
            if place == target {
                most = Some(here);
                break;
            }
            for way in self.ways(place) {
                if self.left[way.way as usize] == 0 {
                    continue;
                }
                let there = here + self.beyond(place, *way);
                if there < far[way.to as usize] {
                    far[way.to as usize] = there;
                    open.push(Reverse((there, way.to)));
                }
            }
        }
        // Whoever is further than the target, or was not reached, rises as
        // far as the target does.
        let Some(most) = most else { return false };
        for (level, far) in self.level.iter_mut().zip(&far) {
            *level += (*far).min(most);
        }
        true
    }

    /// Counts the steps to every place along the cheapest ways with room.
    /// Says whether they lead to the target.
    fn lay_out(&mut self, source: u32, target: u32) -> bool {
        self.steps.fill(FAR);
        self.open.clear();
        self.open.push_back(source);
        self.steps[source as usize] = 0;
        // Whoever is no step further goes before all who are one, so places
        // come up in the sequence of their steps.
        while let Some(place) = self.open.pop_front() {
            let here = self.steps[place as usize];
            if here >= self.steps[target as usize] {
                break;
            }
            for i in self.first[place as usize]..self.first[place as usize + 1] {
                let way = self.ways[i as usize];
                let there = here + self.length(way);
                if there < self.steps[way.to as usize]
                    && self.left[way.way as usize] > 0
                    && self.beyond(place, way) == 0
                {
                    self.steps[way.to as usize] = there;
                    if there == here {
                        self.open.push_front(way.to);
                    } else {
                        self.open.push_back(way.to);
                    }
                }
            }
        }
        self.next.copy_from_slice(&self.first);
        self.shut.fill(false);
        self.steps[target as usize] != FAR
    }

    /// How many steps a way is.
    fn length(&self, way: Way) -> u32 {
        u32::from(!self.stays[way.way as usize / 2])
    }

    /// Fills shortest routes and says how much that was. A place is given up
    /// once nothing leads on from it but places given up or on the route.
    /// There is a shortest route when this begins, so it is never nothing,
    /// and where every way is a step no shortest route is left.
    fn fill(&mut self, source: u32, target: u32) -> u64 {
        let mut all = 0u64;
        self.route.clear();
        self.shut[source as usize] = true;
        let mut here = source;
        loop {
            if here == target {
                let most = self.route.iter().map(|w| self.left[w.way as usize]);
                let most = most.min().unwrap_or(0);
                let mut full = 0;
                for (step, way) in self.route.iter().enumerate().rev() {
                    let way = way.way as usize;
                    if self.left[way] != ENDLESS {
                        self.left[way] -= most;
                    }
                    let back = &mut self.left[way ^ 1];
                    *back = back.saturating_add(most);
                    if self.left[way] == 0 {
                        full = step;
                    }
                }
                all = all.saturating_add(most);
                if all == ENDLESS {
                    return all;
                }
                for way in self.route.drain(full..) {
                    self.shut[way.to as usize] = false;
                }
                here = self.route.last().map_or(source, |w| w.to);
                continue;
            }
            let end = self.first[here as usize + 1];
            let mut step = None;
            while self.next[here as usize] < end {
                let way = self.ways[self.next[here as usize] as usize];
                if self.left[way.way as usize] > 0
                    && !self.shut[way.to as usize]
                    && self.steps[way.to as usize]
                        == self.steps[here as usize].saturating_add(self.length(way))
                    && self.beyond(here, way) == 0
                {
                    step = Some(way);
                    break;
                }
                self.next[here as usize] += 1;
            }
            if let Some(way) = step {
                self.route.push(way);
                here = way.to;
                self.shut[here as usize] = true;
            } else if self.route.pop().is_some() {
                here = self.route.last().map_or(source, |w| w.to);
            } else {
                return all;
            }
        }
    }

    /// Every place something more could still be sent to, whatever it costs.
    fn reach(&self, source: u32) -> Vec<bool> {
        let mut reached = vec![false; self.level.len()];
        reached[source as usize] = true;
        let mut open = vec![source];
        while let Some(place) = open.pop() {
            for way in self.ways(place) {
                if self.left[way.way as usize] > 0 && !reached[way.to as usize] {
                    reached[way.to as usize] = true;
                    open.push(way.to);
                }
            }
        }
        reached
    }
}
