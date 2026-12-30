//! Which of the payments that wait can settle together.
//!
//! Anna waits for Ben's money to pay Clara, Clara for Anna's to pay Ben, and
//! Ben for Clara's to pay Anna. One at a time nobody can. All at once
//! everybody can, and nobody needs any money. A payment house that looks at
//! one payment at a time stands still there; this looks at all of them.
//!
//! **There is one best answer.** Everybody's payments are taken in their own
//! sequence, so an answer says how far to go down each queue. What stops a
//! queue is only ever helped by others going further down theirs: they bring
//! money in, or the other half of a trade. So of two answers that both work,
//! going as far as the further of them in every queue works too, and there
//! is one that goes furthest everywhere. No other settles a payment that it
//! does not (Bech and Soramäki, *Gridlock Resolution in Interbank Payment
//! Systems*, 2001, for the case without limits and trades).
//!
//! **And it can be shown to be the best.** [`release`] starts with everything
//! and takes the last payment out of any queue that cannot go that far. What
//! it returns is the sequence in which it took them out. [`verify`] goes
//! through that sequence and asks each time whether the queue was short even
//! with everything still in that was in. If it was, no answer goes that far
//! down that queue, and what is left at the end is the most there is.

use std::collections::BTreeMap;

/// A party in one asset: what it has, and what it lets go of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    /// What it has.
    pub balance: i128,
    /// What of that only its urgent payments may use.
    pub kept: i128,
    /// How much more it lets go out than come in, over all its payments
    /// that are no trade. `None` is as much as it likes.
    pub room: Option<i128>,
}

/// How much more one queue lets go to another than come back from it, over
/// payments that are no trade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    /// Whose limit it is.
    pub from: u32,
    /// Towards whom.
    pub to: u32,
    /// What is left of it. Less than nothing if it was lowered since.
    pub room: i128,
}

/// A payment that waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Payment {
    /// The queue it is in and is paid from.
    pub from: u32,
    /// The queue whose balance it adds to.
    pub to: u32,
    /// How much.
    pub amount: u64,
    /// Whether it may use what is kept back.
    pub urgent: bool,
    /// What it is a trade against, if it is half of one.
    pub half: Half,
}

/// Whether a payment is half of a trade.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Half {
    /// It stands by itself.
    #[default]
    Not,
    /// The other half is the payment at this place: both or neither.
    With(u32),
    /// The other half is not here yet, so it cannot settle.
    Missing,
}

/// All that has to be known to say what can settle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    /// The queues, by number.
    pub queues: Vec<Queue>,
    /// The limits between two of them.
    pub pairs: Vec<Pair>,
    /// The payments. Those of one queue are in its sequence, urgent ones
    /// first.
    pub payments: Vec<Payment>,
}

/// An answer, and why there is none better.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Release {
    /// For each payment, whether it settles.
    pub settles: Vec<bool>,
    /// The others, in a sequence in which each was the last left in a queue
    /// that could not go so far.
    pub taken_out: Vec<u32>,
}

/// Why a question makes no sense.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// This queue has less than nothing, or keeps back less than nothing.
    Queue(usize),
    /// This limit is between queues there are not, or is there twice.
    Pair(usize),
    /// This payment is of nothing or to itself, names a queue or a half that
    /// is not there, or is urgent behind one that is not.
    Payment(usize),
    /// There is more of something than can be numbered.
    TooMany,
}

/// What is wrong with an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The question makes no sense.
    Unfit(Unfit),
    /// It is not about these payments.
    Shape,
    /// This payment was taken out of its queue though the queue could go
    /// that far, or was not the last left in it.
    NotShort(u32),
    /// This queue cannot do what the answer says it does.
    Short(u32),
}

const NONE: u32 = u32::MAX;

/// Turns what the question numbers with `u32` into a place in a list.
fn at(number: u32) -> usize {
    number as usize
}

fn fit(question: &Question) -> Result<(), Unfit> {
    let queues = question.queues.len();
    let few = |n: usize| u32::try_from(n).is_ok_and(|n| n < NONE);
    if !few(queues) || !few(question.payments.len()) || !few(question.pairs.len()) {
        return Err(Unfit::TooMany);
    }
    if let Some(bad) = (question.queues.iter()).position(|q| q.balance < 0 || q.kept < 0) {
        return Err(Unfit::Queue(bad));
    }
    let mut seen = std::collections::BTreeSet::new();
    let bad = |p: &Pair| {
        at(p.from) >= queues || at(p.to) >= queues || p.from == p.to || !seen.insert((p.from, p.to))
    };
    if let Some(bad) = question.pairs.iter().position(bad) {
        return Err(Unfit::Pair(bad));
    }
    let mut calm = vec![false; queues];
    for (here, p) in question.payments.iter().enumerate() {
        let known = at(p.from) < queues && at(p.to) < queues && p.from != p.to && p.amount > 0;
        let paired = match p.half {
            Half::Not | Half::Missing => true,
            Half::With(other) => question.payments.get(at(other)).is_some_and(|o| {
                at(other) != here && matches!(o.half, Half::With(back) if at(back) == here)
            }),
        };
        if !known || !paired || (p.urgent && calm[at(p.from)]) {
            return Err(Unfit::Payment(here));
        }
        calm[at(p.from)] |= !p.urgent;
    }
    Ok(())
}

/// Every queue as it stands if the payments still in it all settle.
struct Standing<'a> {
    question: &'a Question,
    /// The payments of each queue in its sequence. Those taken out are gone.
    queued: Vec<Vec<u32>>,
    balance: Vec<i128>,
    room: Vec<i128>,
    /// How many payments in the queue are no trade.
    plain: Vec<u32>,
    /// How many halves in the queue have lost their other half.
    alone: Vec<u32>,
    /// How many limits of the queue towards one other are passed.
    passed: Vec<u32>,
    pair_room: Vec<i128>,
    pair_used: Vec<u32>,
    /// The limit each payment counts against, and the one it gives back to.
    counts: Vec<[u32; 2]>,
}

impl<'a> Standing<'a> {
    fn everything(question: &'a Question) -> Standing<'a> {
        let n = question.queues.len();
        let pairs: BTreeMap<(u32, u32), u32> = (0..)
            .zip(&question.pairs)
            .map(|(here, p)| ((p.from, p.to), here))
            .collect();
        let limit = |from, to| pairs.get(&(from, to)).copied().unwrap_or(NONE);
        let mut all = Standing {
            question,
            queued: vec![Vec::new(); n],
            balance: question.queues.iter().map(|q| q.balance).collect(),
            room: question
                .queues
                .iter()
                .map(|q| q.room.unwrap_or(0))
                .collect(),
            plain: vec![0; n],
            alone: vec![0; n],
            passed: vec![0; n],
            pair_room: question.pairs.iter().map(|p| p.room).collect(),
            pair_used: vec![0; question.pairs.len()],
            counts: Vec::with_capacity(question.payments.len()),
        };
        for (here, p) in (0..).zip(&question.payments) {
            let (from, to) = (at(p.from), at(p.to));
            all.queued[from].push(here);
            all.balance[from] -= i128::from(p.amount);
            all.balance[to] += i128::from(p.amount);
            let mut counts = [NONE; 2];
            match p.half {
                Half::Not => {
                    all.plain[from] += 1;
                    all.room[from] -= i128::from(p.amount);
                    all.room[to] += i128::from(p.amount);
                    counts = [limit(p.from, p.to), limit(p.to, p.from)];
                }
                Half::With(_) => {}
                Half::Missing => all.alone[from] += 1,
            }
            if let Some(room) = all.pair_room.get_mut(at(counts[0])) {
                *room -= i128::from(p.amount);
                all.pair_used[at(counts[0])] += 1;
            }
            if let Some(room) = all.pair_room.get_mut(at(counts[1])) {
                *room += i128::from(p.amount);
            }
            all.counts.push(counts);
        }
        for (here, p) in question.pairs.iter().enumerate() {
            all.passed[at(p.from)] += u32::from(all.is_passed(here));
        }
        all
    }

    fn is_passed(&self, pair: usize) -> bool {
        self.pair_used[pair] > 0 && self.pair_room[pair] < 0
    }

    /// Whether a queue cannot go as far as its last payment, though every
    /// other goes as far as it still may. One that has nothing left can.
    fn is_short(&self, queue: u32) -> bool {
        let here = at(queue);
        let Some(last) = self.queued[here].last() else {
            return false;
        };
        let terms = &self.question.queues[here];
        let floor = if self.question.payments[at(*last)].urgent {
            0
        } else {
            terms.kept
        };
        self.balance[here] < floor
            || self.alone[here] > 0
            || self.passed[here] > 0
            || (terms.room.is_some() && self.plain[here] > 0 && self.room[here] < 0)
    }

    /// Takes the last payment out of a queue. Returns it, and the queues
    /// that may be short for it.
    fn take_out(&mut self, queue: u32) -> Option<(u32, [u32; 2])> {
        let last = self.queued[at(queue)].pop()?;
        let p = self.question.payments[at(last)];
        let (from, to) = (at(p.from), at(p.to));
        self.balance[from] += i128::from(p.amount);
        self.balance[to] -= i128::from(p.amount);
        let mut other = p.to;
        match p.half {
            Half::Not => {
                self.plain[from] -= 1;
                self.room[from] += i128::from(p.amount);
                self.room[to] -= i128::from(p.amount);
                let [mine, theirs] = self.counts[at(last)];
                self.limit(mine, i128::from(p.amount), 1);
                self.limit(theirs, -i128::from(p.amount), 0);
            }
            // If the other half went first, this one was counted as alone.
            Half::With(half) => {
                other = self.question.payments[at(half)].from;
                let there = self.queued[at(other)].binary_search(&half).is_ok();
                if there {
                    self.alone[at(other)] += 1;
                } else {
                    self.alone[from] -= 1;
                }
            }
            Half::Missing => self.alone[from] -= 1,
        }
        Some((last, [p.to, other]))
    }

    fn limit(&mut self, pair: u32, room: i128, fewer: u32) {
        let here = at(pair);
        if pair == NONE {
            return;
        }
        let before = self.is_passed(here);
        self.pair_room[here] += room;
        self.pair_used[here] -= fewer;
        let after = self.is_passed(here);
        let whose = at(self.question.pairs[here].from);
        self.passed[whose] = self.passed[whose] + u32::from(after) - u32::from(before);
    }
}

/// Finds the most payments that can settle together, every queue in its own
/// sequence. It takes time in proportion to how many there are.
///
/// # Errors
///
/// The question makes no sense.
pub fn release(question: &Question) -> Result<Release, Unfit> {
    fit(question)?;
    let mut all = Standing::everything(question);
    let mut settles = vec![true; question.payments.len()];
    let mut taken_out = Vec::new();
    let mut look: Vec<u32> = (0..question.queues.len())
        .filter_map(|q| u32::try_from(q).ok())
        .collect();
    while let Some(queue) = look.pop() {
        while all.is_short(queue) {
            let Some((payment, others)) = all.take_out(queue) else {
                break;
            };
            settles[at(payment)] = false;
            taken_out.push(payment);
            look.extend(others.iter().filter(|q| all.is_short(**q)));
        }
    }
    Ok(Release { settles, taken_out })
}

/// Checks that an answer can be done and that there is none better, without
/// asking whoever found it. Returns how many payments settle.
///
/// # Errors
///
/// Says what is wrong with it.
pub fn verify(question: &Question, release: &Release) -> Result<usize, Fault> {
    fit(question).map_err(Fault::Unfit)?;
    if release.settles.len() != question.payments.len() {
        return Err(Fault::Shape);
    }
    // None better: whatever was taken out had to be.
    let mut all = Standing::everything(question);
    for out in &release.taken_out {
        let queue = question.payments.get(at(*out)).ok_or(Fault::Shape)?.from;
        let last = all.queued[at(queue)].last() == Some(out);
        if !last || release.settles[at(*out)] || !all.is_short(queue) {
            return Err(Fault::NotShort(*out));
        }
        all.take_out(queue);
    }
    let count = release.settles.iter().filter(|s| **s).count();
    if count + release.taken_out.len() != release.settles.len() {
        return Err(Fault::Shape);
    }
    can_be_done(question, &release.settles)?;
    Ok(count)
}

/// Whether these payments can settle together, added up afresh from nothing
/// but the rules.
fn can_be_done(question: &Question, settles: &[bool]) -> Result<(), Fault> {
    let n = question.queues.len();
    let mut change = vec![0i128; n];
    let mut plain = vec![0i128; n];
    let mut pays = vec![[false; 3]; n];
    let mut between: BTreeMap<(u32, u32), i128> = BTreeMap::new();
    for (p, goes) in question.payments.iter().zip(settles) {
        let (from, to, amount) = (at(p.from), at(p.to), i128::from(p.amount));
        if !goes {
            pays[from][0] = true;
            continue;
        }
        let halved = match p.half {
            Half::Not => false,
            Half::With(half) => !settles_too(settles, half),
            Half::Missing => true,
        };
        // Nobody is passed over in their own queue, and nobody gives
        // without getting.
        if pays[from][0] || halved {
            return Err(Fault::Short(p.from));
        }
        change[from] -= amount;
        change[to] += amount;
        pays[from][1] |= !p.urgent;
        if p.half == Half::Not {
            pays[from][2] = true;
            plain[from] -= amount;
            plain[to] += amount;
            *between.entry((p.from, p.to)).or_default() += amount;
        }
    }
    for (number, queue) in (0..).zip(&question.queues) {
        let here = at(number);
        let after = queue.balance + change[here];
        let [_, calm, any_plain] = pays[here];
        let over = any_plain && queue.room.is_some_and(|room| room + plain[here] < 0);
        if after < 0 || (calm && after < queue.kept) || over {
            return Err(Fault::Short(number));
        }
    }
    for limit in &question.pairs {
        let out = between.get(&(limit.from, limit.to)).copied();
        let back = between.get(&(limit.to, limit.from)).copied();
        if out.is_some_and(|out| out - back.unwrap_or(0) > limit.room) {
            return Err(Fault::Short(limit.from));
        }
    }
    Ok(())
}

fn settles_too(settles: &[bool], half: u32) -> bool {
    settles.get(at(half)).copied().unwrap_or(false)
}
