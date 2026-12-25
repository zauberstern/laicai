//! The least that must stay owed, as a flow of least length.
//!
//! Some parties have a surplus and some a shortfall, and every unit of
//! surplus has to find a way to a shortfall along arcs with room. An arc
//! has a length, and the flow found is the one of least total length. The
//! method is the primal-dual one of Ford and Fulkerson: measure how far
//! everybody is, fill shortest routes, measure again.
//!
//! What is kept from round to round is a level for every party, such that
//! no way with room climbs more levels than it is long. Such levels are what
//! proves the flow least, and they never stop holding from the first round.

/// Not a party, not an arc, or further than anybody.
pub(super) const NONE: u32 = u32::MAX;

/// As many parties as a [`Way`] can tell apart.
pub(super) const PARTIES: u32 = 1 << 30;

/// Something that can be sent from one party to another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Arc {
    pub(super) from: u32,
    pub(super) to: u32,
    pub(super) length: i32,
    pub(super) amount: i64,
}

/// One end of an arc, as the party there sees it: eight bytes, because the
/// search reads all of them again and again and seldom needs more.
#[derive(Clone, Copy, Default)]
struct Way {
    /// Who is at the other end, and in the two lowest bits whether anything
    /// more can be sent there and whether anything more can come from there.
    to: u32,
    /// How many levels sending something this way may climb.
    climb: i32,
}

const OUT: u32 = 1;
const IN: u32 = 2;

/// What is left of an arc, and where its two ends are among the ways.
#[derive(Clone, Copy)]
struct Room {
    /// How much more can be sent along it, and how much has been.
    left: i64,
    sent: i64,
    ends: [u32; 2],
}

#[derive(Clone, Copy)]
struct Party {
    level: i64,
    /// How far the search has found it to be.
    far: u32,
    /// The how-manieth the last search reached.
    order: u32,
}

pub(super) struct Flow {
    parties: Vec<Party>,
    /// More is owed by a party than to it by this much, and has not found a
    /// way yet; below nought, more to it than by it.
    over: Vec<i64>,
    /// The ways of each party, and the arc each is an end of.
    first: Vec<u32>,
    ways: Vec<Way>,
    arc: Vec<u32>,
    rooms: Vec<Room>,
    /// Who has a surplus still, and who a shortfall.
    surplus: Vec<u32>,
    shortfall: Vec<u32>,
    /// Whether the last search went from the shortfalls to the surpluses.
    against: bool,
    /// Room for the searches: parties by how far they are, the next way
    /// each has to try, and the ways of the route being walked.
    shells: Vec<Vec<u32>>,
    next: Vec<u32>,
    route: Vec<u32>,
}

impl Flow {
    /// `over` says how much each party has to send, or below nought to get.
    pub(super) fn new(arcs: &[Arc], over: Vec<i64>) -> Flow {
        let n = over.len();
        let mut first = vec![0u32; n + 2];
        for a in arcs {
            first[a.from as usize + 2] += 1;
            first[a.to as usize + 2] += 1;
        }
        for i in 2..first.len() {
            first[i] += first[i - 1];
        }
        let mut ways = vec![Way::default(); 2 * arcs.len()];
        let mut arc = vec![0u32; 2 * arcs.len()];
        let mut rooms = Vec::with_capacity(arcs.len());
        for (at, a) in (0u32..).zip(arcs) {
            let mut end = |of: u32, to: u32, climb: i32| {
                let place = &mut first[of as usize + 1];
                ways[*place as usize] = Way { to, climb };
                arc[*place as usize] = at;
                *place += 1;
                *place - 1
            };
            rooms.push(Room {
                left: a.amount,
                sent: 0,
                ends: [
                    end(a.from, a.to << 2 | OUT, a.length),
                    end(a.to, a.from << 2 | IN, -a.length),
                ],
            });
        }
        first.pop();
        let nobody = Party {
            level: 0,
            far: NONE,
            order: NONE,
        };
        Flow {
            parties: vec![nobody; n],
            over,
            first,
            ways,
            arc,
            rooms,
            surplus: Vec::new(),
            shortfall: Vec::new(),
            against: false,
            shells: vec![Vec::new()],
            next: vec![0; n],
            route: Vec::new(),
        }
    }

    /// Finds a way for every surplus. There must be one.
    pub(super) fn settle(&mut self) {
        self.gather();
        while !self.surplus.is_empty() {
            assert!(self.search(None), "a surplus with nowhere to go");
            self.fill();
        }
    }

    /// How much of this arc is used.
    pub(super) fn sent(&self, arc: usize) -> i64 {
        self.rooms[arc].sent
    }

    pub(super) fn level(&self, party: u32) -> i64 {
        self.parties[party as usize].level
    }

    /// Notes who has a surplus and who a shortfall.
    fn gather(&mut self) {
        let over = || (0u32..).zip(&self.over);
        self.surplus = over().filter(|(_, o)| **o > 0).map(|(at, _)| at).collect();
        self.shortfall = over().filter(|(_, o)| **o < 0).map(|(at, _)| at).collect();
    }

    /// The ways of a party, by place.
    fn ways(&self, party: u32) -> core::ops::Range<u32> {
        self.first[party as usize]..self.first[party as usize + 1]
    }

    /// Moves everybody by how far they are from the nearest surplus, or
    /// from the nearest shortfall if there are fewer of those (Dijkstra,
    /// with a shell of parties for every distance). A shortest route from
    /// the one to the other then climbs by exactly the length of each way
    /// it takes. Says whether there is any.
    ///
    /// Leaves everyone who was reached numbered in `order`. With a party
    /// that is `closed`, nobody goes through it and no level moves, so only
    /// ways that climb by their length already are used.
    fn search(&mut self, closed: Option<u32>) -> bool {
        // Every sum below is of what it costs to go with the flow. Seen
        // from the shortfalls, one goes against it.
        self.against = self.shortfall.len() < self.surplus.len();
        let (roots, others, sign, open) = if self.against {
            (&self.shortfall, &self.surplus, -1, IN)
        } else {
            (&self.surplus, &self.shortfall, 1, OUT)
        };
        for party in &mut self.parties {
            party.order = NONE;
        }
        for at in roots {
            self.parties[*at as usize].far = 0;
            self.shells[0].push(*at);
        }
        let (mut shell, mut furthest, mut count) = (0u32, 0, 0u32);
        while (shell as usize) < self.shells.len() {
            let mut at = 0;
            while let Some(here) = self.shells[shell as usize].get(at).copied() {
                at += 1;
                let party = &mut self.parties[here as usize];
                // Found again nearer by, and dealt with there.
                if party.far != shell || party.order != NONE {
                    continue;
                }
                party.order = count;
                count += 1;
                furthest = shell;
                let level = party.level;
                let ways =
                    self.first[here as usize] as usize..self.first[here as usize + 1] as usize;
                for way in &self.ways[ways] {
                    if way.to & open == 0 {
                        continue;
                    }
                    let party = &mut self.parties[way.to as usize >> 2];
                    let spare = i64::from(way.climb) + level - party.level;
                    let far = u32::try_from(i64::from(shell) + sign * spare).unwrap_or(NONE);
                    if far < party.far
                        && (closed.is_none() || far == 0 && closed != Some(way.to >> 2))
                    {
                        party.far = far;
                        if self.shells.len() <= far as usize {
                            self.shells.resize_with(far as usize + 1, Vec::new);
                        }
                        self.shells[far as usize].push(way.to >> 2);
                    }
                }
            }
            self.shells[shell as usize].clear();
            shell += 1;
        }
        let reached = |at: &u32| self.parties[*at as usize].order != NONE;
        let found = others.iter().any(reached);
        for party in &mut self.parties {
            // Whoever cannot be reached goes as far as anybody.
            party.level += sign * i64::from(party.far.min(furthest));
            party.far = NONE;
        }
        found
    }

    /// Fills routes from everybody the search was looking for back to
    /// where it began, each step to somebody it reached earlier. It reached
    /// everybody from somebody, so a route hardly ever has to turn round
    /// before the arcs it uses are full. What this leaves for want of a
    /// step to somebody reached later, the next round finds.
    fn fill(&mut self) {
        let ends = self.first.len() - 1;
        self.next.copy_from_slice(&self.first[..ends]);
        let others = if self.against {
            self.surplus.clone()
        } else {
            self.shortfall.clone()
        };
        for start in others {
            if self.parties[start as usize].order != NONE {
                self.walk(start);
            }
        }
        self.surplus.retain(|at| self.over[*at as usize] > 0);
        self.shortfall.retain(|at| self.over[*at as usize] < 0);
    }

    /// Fills routes from `start` until it is even or no route is left.
    fn walk(&mut self, start: u32) {
        // Going back from a shortfall, one looks for a surplus, and what
        // is sent comes the other way.
        let (sign, open) = if self.against { (1, OUT) } else { (-1, IN) };
        let mut route = std::mem::take(&mut self.route);
        route.clear();
        let mut here = start;
        loop {
            let wants = -sign * self.over[here as usize];
            if wants > 0 {
                let mut most = wants.min(sign * self.over[start as usize]);
                for i in &route {
                    most = most.min(self.room(*i, open));
                }
                self.over[start as usize] -= sign * most;
                self.over[here as usize] += sign * most;
                let mut full = None;
                for (step, i) in route.iter().enumerate() {
                    if self.send(*i, open, most) && full.is_none() {
                        full = Some(step);
                    }
                }
                if self.over[start as usize] == 0 {
                    break;
                }
                // Go on from before the first arc that is full. If none
                // is, the end of the route is even now, and the way may
                // lead past it.
                route.truncate(full.unwrap_or(route.len()));
                here = route
                    .last()
                    .map_or(start, |i| self.ways[*i as usize].to >> 2);
                continue;
            }
            let Party { order, level, .. } = self.parties[here as usize];
            let end = self.first[here as usize + 1];
            let mut step = None;
            while self.next[here as usize] < end {
                let i = self.next[here as usize];
                let way = self.ways[i as usize];
                if way.to & open != 0 {
                    let to = self.parties[way.to as usize >> 2];
                    if to.order < order && to.level == level + i64::from(way.climb) {
                        step = Some((i, way.to >> 2));
                        break;
                    }
                }
                self.next[here as usize] += 1;
            }
            if let Some((i, to)) = step {
                route.push(i);
                here = to;
            } else if route.pop().is_some() {
                here = route
                    .last()
                    .map_or(start, |i| self.ways[*i as usize].to >> 2);
                self.next[here as usize] += 1;
            } else {
                break;
            }
        }
        self.route = route;
    }

    /// How much more can go (`OUT`) or come (`IN`) this way.
    fn room(&self, way: u32, open: u32) -> i64 {
        let room = &self.rooms[self.arc[way as usize] as usize];
        // What came along an arc can go back.
        if (room.ends[0] == way) == (open == OUT) {
            room.left
        } else {
            room.sent
        }
    }

    /// Lets `amount` go (`OUT`) or come (`IN`) this way. Says whether that
    /// was all the room there was.
    fn send(&mut self, way: u32, open: u32, amount: i64) -> bool {
        let room = &mut self.rooms[self.arc[way as usize] as usize];
        let forth = (room.ends[0] == way) == (open == OUT);
        let amount = if forth { amount } else { -amount };
        room.left -= amount;
        room.sent += amount;
        let Room { left, sent, ends } = *room;
        self.note(ends, left, sent);
        if forth { left == 0 } else { sent == 0 }
    }

    /// Marks both ends of an arc with whether there is room.
    fn note(&mut self, ends: [u32; 2], left: i64, sent: i64) {
        let (out, back) = (u32::from(left > 0), u32::from(sent > 0));
        let near = &mut self.ways[ends[0] as usize].to;
        *near = *near & !3 | (out * OUT) | (back * IN);
        let far = &mut self.ways[ends[1] as usize].to;
        *far = *far & !3 | (back * OUT) | (out * IN);
    }

    /// Arcs to `outside` bring cash in and arcs from it pay cash out. Of
    /// all the flows of least length, finds one that needs the least cash:
    /// takes back what came in at one party and went out at another
    /// wherever other arcs can do its work. Returns, by party, whether one
    /// more unit of cash asked of it would have to come from outside.
    pub(super) fn spare_cash(&mut self, outside: u32) -> Vec<bool> {
        // Cash between unequal levels is worth more than it costs. Only
        // the rest may change.
        let ways: Vec<u32> = self
            .ways(outside)
            .filter(|i| {
                let party = self.ways[*i as usize].to >> 2;
                self.level(party) == self.level(outside)
            })
            .collect();
        let cash = |flow: &Flow, way: u32| {
            let at = flow.arc[way as usize] as usize;
            let out = flow.rooms[at].ends[0] == way;
            (
                at,
                flow.ways[way as usize].to >> 2,
                if out { -1 } else { 1 },
            )
        };
        for way in &ways {
            let (at, party, sign) = cash(self, *way);
            self.over[party as usize] += sign * self.rooms[at].sent;
        }
        self.gather();
        while self.search(Some(outside)) {
            self.fill();
        }
        // What found no way is the cash that is needed.
        for way in &ways {
            let (at, party, sign) = cash(self, *way);
            let room = &mut self.rooms[at];
            let needed = (sign * self.over[party as usize]).max(0);
            room.left += room.sent - needed;
            room.sent = needed;
            let Room { left, sent, ends } = *room;
            self.note(ends, left, sent);
        }
        // Whoever such cash can still be passed on to pays it in effect.
        let mut raised = vec![false; self.parties.len()];
        let mut open = self.surplus.clone();
        for at in &open {
            raised[*at as usize] = true;
        }
        while let Some(from) = open.pop() {
            for way in &self.ways
                [self.first[from as usize] as usize..self.first[from as usize + 1] as usize]
            {
                let to = way.to >> 2;
                let climbs = self.level(to) == self.level(from) + i64::from(way.climb);
                if way.to & OUT != 0 && to != outside && climbs && !raised[to as usize] {
                    raised[to as usize] = true;
                    open.push(to);
                }
            }
        }
        raised
    }
}
