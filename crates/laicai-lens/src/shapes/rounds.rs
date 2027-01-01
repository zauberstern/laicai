//! Money that goes round.

use super::{LONGEST, Payment, Seen, Shape, Shapes};

/// What a search knows of an account it has come across.
#[derive(Clone, Copy, Debug)]
pub(super) struct Known {
    /// The earliest time at which money can go on from here, having come
    /// from the payee; `u64::MAX` if it cannot come here.
    pub(super) from: u64,
    /// By number of payments still allowed: one more than the time of the
    /// latest payment from here that makes it back to the payer. Money has
    /// to come in before that. 0 if none does.
    pub(super) until: [u64; LONGEST],
}

/// Room to work in, kept between payments so that none asks for memory.
#[derive(Clone, Debug, Default)]
pub(super) struct Desk {
    /// By account: the search it was last met in, and its place in `known`.
    pub(super) met: Vec<(u32, u32)>,
    pub(super) search: u32,
    pub(super) known: Vec<Known>,
    /// Accounts reached from the payee, in the order of the number of
    /// payments it took, and where each number ends.
    pub(super) ahead: Vec<u32>,
    /// Accounts the last step backwards improved.
    pub(super) behind: Vec<u32>,
    pub(super) next: Vec<u32>,
    /// The way walked so far: account and payment.
    pub(super) way: Vec<(u32, u64)>,
}

impl Desk {
    pub(super) fn clear(&mut self) {
        self.known.clear();
        self.ahead.clear();
        self.behind.clear();
        self.next.clear();
        self.way.clear();
        self.search = self.search.wrapping_add(1);
        if self.search == 0 {
            self.met.fill((0, 0));
            self.search = 1;
        }
    }

    pub(super) fn find(&self, account: u32) -> Option<usize> {
        let (search, place) = self.met[account as usize];
        (search == self.search).then_some(place as usize)
    }

    pub(super) fn place(&mut self, account: u32) -> usize {
        if let Some(place) = self.find(account) {
            return place;
        }
        let place = self.known.len();
        self.met[account as usize] = (self.search, u32::try_from(place).unwrap_or(u32::MAX));
        self.known.push(Known {
            from: u64::MAX,
            until: [0; LONGEST],
        });
        place
    }

    /// Whether `account` is met for the first time in this search.
    pub(super) fn first_met(&mut self, account: u32) -> bool {
        let new = self.met[account as usize].0 != self.search;
        self.met[account as usize].0 = self.search;
        new
    }
}

/// How a search for loops was laid out: how many payments may lie between
/// the payee and the payer, and how many of them were looked at backwards.
struct Plan {
    pub(super) between: usize,
    pub(super) backwards: usize,
}

impl Shapes {
    pub(super) fn loops(&mut self, payment: Payment, seen: &mut Seen) {
        let oldest = payment.time.saturating_sub(self.rules.within);
        // Most payments end here: nothing was received before, or the
        // payee never paid anybody.
        let ends = [
            &self.account(payment.from).received,
            &self.account(payment.to).paid,
        ];
        if ends.map(|side| side.back(oldest, payment.time).next().is_none()) != [false; 2] {
            return;
        }
        let mut desk = std::mem::take(&mut self.desk);
        desk.clear();
        let mut steps = self.rules.steps;
        let plan = self.lay_out(payment, oldest, &mut desk, &mut steps);
        seen.loops_to = plan.between + 1;
        if self.join(&plan, &mut desk, &mut steps, payment) {
            let mut walk = Walk {
                shapes: self,
                desk: &mut desk,
                payment,
                steps,
                shortest: Vec::new(),
                loops: [0; LONGEST + 1],
            };
            let whole = walk.on(payment.to, oldest, plan.between);
            let (loops, shortest) = (walk.loops, std::mem::take(&mut walk.shortest));
            seen.loops = loops;
            if !whole {
                seen.loops_to = 1;
            }
            if !shortest.is_empty() {
                seen.shapes.push(Shape::Loop(shortest));
            }
        } else if steps == 0 {
            seen.loops_to = 1;
        }
        self.desk = desk;
        if seen.loops_to < 2 {
            // Both are too busy to search. Whether the payee paid the payer
            // is known without one.
            let mut steps = self.rules.steps;
            match self.first_between(payment.to, payment.from, oldest, &mut steps) {
                None => seen.loops_to = 2,
                Some(first) if first.time < payment.time => {
                    seen.loops_to = 2;
                    seen.loops[2] = 1;
                    seen.shapes = vec![Shape::Loop(vec![first.number])];
                }
                Some(_) => {}
            }
        }
    }

    /// Works out how early money can arrive going forward from the payee and
    /// how late it can leave going back from the payer, a payment at a time
    /// on the side with less to read, until both reach as far as a loop may
    /// be long.
    fn lay_out(&self, payment: Payment, oldest: u64, desk: &mut Desk, steps: &mut usize) -> Plan {
        let far = self.rules.longest_loop - 1;
        let start = desk.place(payment.to);
        desk.known[start].from = oldest;
        desk.ahead.push(payment.to);
        let end = desk.place(payment.from);
        desk.known[end].until = [payment.time.saturating_add(1); LONGEST];
        desk.behind.push(payment.from);
        let (mut forwards, mut backwards) = (0, 0);
        // `ahead` holds every account reached; the last step's begin here.
        let mut new = 0;
        while forwards + backwards < far {
            let ahead: usize = desk.ahead[new..]
                .iter()
                .map(|a| self.account(*a).paid.entries.len())
                .sum();
            let behind: usize = desk
                .behind
                .iter()
                .map(|a| self.account(*a).received.entries.len())
                .sum();
            if behind == 0 {
                // Nothing further back: every way to the payer is known.
                backwards = far - forwards;
                break;
            }
            if ahead == 0 {
                forwards = far - backwards;
                break;
            }
            // Joining the two reads what was read forwards again, once for
            // every payment gone forwards.
            let forwards_costs = ahead.saturating_mul(2 + forwards);
            if behind.min(forwards_costs) > *steps / 2 {
                break;
            }
            if behind <= forwards_costs {
                *steps -= behind;
                backwards += 1;
                self.step_back(payment, oldest, backwards, desk);
            } else {
                *steps -= ahead;
                forwards += 1;
                let from = new;
                new = desk.ahead.len();
                self.step_on(payment, from, desk);
            }
        }
        Plan {
            between: forwards + backwards,
            backwards,
        }
    }

    fn step_on(&self, payment: Payment, new: usize, desk: &mut Desk) {
        let end = desk.ahead.len();
        desk.next.clear();
        for i in new..end {
            let account = desk.ahead[i];
            let place = desk.place(account);
            let from = desk.known[place].from;
            for entry in self.account(account).paid.since(from) {
                if entry.time >= payment.time {
                    break;
                }
                if entry.peer == payment.from || entry.peer == payment.to {
                    continue;
                }
                let there = desk.place(entry.peer);
                if entry.time + 1 < desk.known[there].from {
                    desk.known[there].from = entry.time + 1;
                    desk.next.push(entry.peer);
                }
            }
        }
        desk.next.sort_unstable();
        desk.next.dedup();
        desk.ahead.extend_from_slice(&desk.next);
    }

    fn step_back(&self, payment: Payment, oldest: u64, step: usize, desk: &mut Desk) {
        desk.next.clear();
        let behind = std::mem::take(&mut desk.behind);
        for account in &behind {
            let place = desk.place(*account);
            let until = desk.known[place].until[step - 1];
            for entry in self.account(*account).received.back(oldest, until - 1) {
                if entry.peer == payment.from {
                    continue;
                }
                let there = desk.place(entry.peer);
                if entry.time + 1 > desk.known[there].until[step] {
                    let first = desk.known[there].until[step] == desk.known[there].until[step - 1];
                    desk.known[there].until[step..].fill(entry.time + 1);
                    // Money does not go through the payee again.
                    if first && entry.peer != payment.to {
                        desk.next.push(entry.peer);
                    }
                }
            }
        }
        desk.behind = std::mem::take(&mut desk.next);
        desk.next = behind;
    }

    /// Carries what is known of the way back on to the accounts reached
    /// from the payee. Returns whether there is any loop to be found.
    fn join(&self, plan: &Plan, desk: &mut Desk, steps: &mut usize, payment: Payment) -> bool {
        let mut reached = std::mem::take(&mut desk.ahead);
        reached.sort_unstable();
        reached.dedup();
        for left in plan.backwards + 1..=plan.between {
            for account in &reached {
                let here = desk.place(*account);
                let mut until = desk.known[here].until[left - 1];
                for entry in self.account(*account).paid.since(desk.known[here].from) {
                    if entry.time >= payment.time {
                        break;
                    }
                    if *steps == 0 {
                        desk.ahead = reached;
                        return false;
                    }
                    *steps -= 1;
                    if entry.time + 1 > until
                        && entry.peer != payment.to
                        && let Some(there) = desk.find(entry.peer)
                        && entry.time + 1 < desk.known[there].until[left - 1]
                    {
                        until = entry.time + 1;
                    }
                }
                desk.known[here].until[left..].fill(until);
            }
        }
        desk.ahead = reached;
        let payee = desk.place(payment.to);
        desk.known[payee].until[plan.between] > 0
    }
}

/// A walk along every loop, from the payee to the payer.
struct Walk<'a> {
    pub(super) shapes: &'a Shapes,
    pub(super) desk: &'a mut Desk,
    pub(super) payment: Payment,
    pub(super) steps: usize,
    pub(super) shortest: Vec<u64>,
    pub(super) loops: [u64; LONGEST + 1],
}

impl Walk<'_> {
    /// Goes on from `account` with payments made from `from` on, `left` of
    /// them at most. Returns whether there were steps enough.
    pub(super) fn on(&mut self, account: u32, from: u64, left: usize) -> bool {
        for entry in self.shapes.account(account).paid.since(from) {
            if entry.time >= self.payment.time {
                break;
            }
            if self.steps == 0 {
                return false;
            }
            self.steps -= 1;
            // Of several payments to one account the first will do: what
            // can follow a later one can follow it too.
            if entry.before > from {
                continue;
            }
            if entry.peer == self.payment.from {
                let length = self.desk.way.len() + 2;
                self.loops[length] += 1;
                if self.shortest.is_empty() || length <= self.shortest.len() {
                    self.shortest.clear();
                    let way = self.desk.way.iter().map(|(_, number)| *number);
                    self.shortest.extend(way);
                    self.shortest.push(entry.number);
                }
                continue;
            }
            let open = left > 1
                && self
                    .desk
                    .find(entry.peer)
                    .is_some_and(|there| entry.time + 1 < self.desk.known[there].until[left - 1]);
            if !open
                || entry.peer == self.payment.to
                || self.desk.way.iter().any(|(on, _)| *on == entry.peer)
            {
                continue;
            }
            self.desk.way.push((entry.peer, entry.number));
            let whole = self.on(entry.peer, entry.time + 1, left - 1);
            self.desk.way.pop();
            if !whole {
                return false;
            }
        }
        true
    }
}
