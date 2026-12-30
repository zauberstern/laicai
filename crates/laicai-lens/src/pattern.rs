//! Payments that make a figure somebody drew.
//!
//! [`crate::shapes`] knows three figures. An office that was cheated in a
//! fourth way knows it better than laicai does, and can write it down: who
//! pays whom, in which sequence, how soon and how much of what came in. A
//! [`Pattern`] is that drawing. [`Watch`] is given payments one by one and
//! says for each which earlier ones it completes the figure with.
//!
//! The parties of a pattern are letters and stand for different accounts.
//! Its payments come one after the other, a later one in a later line. The
//! new payment is always the last, so no answer depends on what comes
//! after it. The search goes backwards from it, and every step reads the
//! payments of an account that is already known, which is why each payment
//! of a pattern has to share a party with one after it.
//!
//! Finding a drawing in a graph takes, in the worst case, time that no
//! computer has. The drawings are small, up to [`LONGEST`] payments, and
//! the work for one answer is bounded: where the bound was met,
//! [`Found::whole`] is false, what was found is there, and there may be
//! more.

use std::collections::{HashMap, VecDeque};

/// The most payments a pattern has.
pub const LONGEST: usize = 8;

/// The whole, in the unit shares are written in.
pub const WHOLE: u64 = 1_000_000;

/// One payment of a pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// Who pays, by number.
    pub from: u8,
    /// Who is paid.
    pub to: u8,
    /// No more than this after the step before it; nothing to say about
    /// the first.
    pub within: u64,
    /// No less and no more than this of the step before it, in millionths.
    pub share: (u64, u64),
    /// No less and no more than this, in the smallest unit.
    pub amount: (u128, u128),
}

/// Why a pattern cannot be looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// It has no payment, or more than [`LONGEST`].
    Length,
    /// This step pays its own payer, or its bounds let nothing through.
    Step(usize),
    /// This step shares no party with any after it.
    Apart(usize),
}

/// A figure of payments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    steps: Vec<Step>,
    within: u64,
}

impl Pattern {
    /// A pattern of `steps`, the last no more than `within` after the first.
    ///
    /// # Errors
    ///
    /// See [`Unfit`].
    pub fn new(steps: Vec<Step>, within: u64) -> Result<Pattern, Unfit> {
        if steps.is_empty() || steps.len() > LONGEST {
            return Err(Unfit::Length);
        }
        let empty = |s: &Step| s.from == s.to || s.share.0 > s.share.1 || s.amount.0 > s.amount.1;
        if let Some(at) = steps.iter().position(empty) {
            return Err(Unfit::Step(at));
        }
        for (at, step) in steps.iter().enumerate().take(steps.len() - 1) {
            let shares = |s: &Step| {
                [s.from, s.to]
                    .iter()
                    .any(|p| [step.from, step.to].contains(p))
            };
            if !steps[at + 1..].iter().any(shares) {
                return Err(Unfit::Apart(at));
            }
        }
        Ok(Pattern { steps, within })
    }
}

/// A payment as [`Watch`] is given it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paid {
    /// When. Never less than that of the payment before.
    pub time: u64,
    /// The account that pays.
    pub from: u32,
    /// The account that is paid.
    pub to: u32,
    /// The currency. A pattern is of one.
    pub currency: u32,
    /// How much, in its smallest unit.
    pub amount: u128,
}

/// What a payment completes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// How many times it completes the figure.
    pub times: u64,
    /// The payments of the first that was found, the latest there are, by
    /// their numbers and in the sequence of the pattern. The new one is the
    /// last.
    pub first: Vec<u64>,
    /// Whether everything was looked at.
    pub whole: bool,
}

/// The payments of a window, asked for one pattern.
#[derive(Clone, Debug)]
pub struct Watch {
    pattern: Pattern,
    steps: usize,
    /// The payments of the window, the oldest first, and how many are gone.
    window: VecDeque<Paid>,
    gone: u64,
    /// By account and by whether it paid: the numbers of its payments.
    lists: HashMap<(u32, bool), VecDeque<u64>>,
}

struct Search<'a> {
    watch: &'a Watch,
    now: Paid,
    now_number: u64,
    /// The account each party stands for.
    party: [Option<u32>; 256],
    chosen: Vec<u64>,
    left: usize,
    found: Found,
}

impl Watch {
    /// Looks for `pattern`, reading at most `steps` earlier payments for
    /// each new one.
    pub fn new(pattern: Pattern, steps: usize) -> Watch {
        Watch {
            pattern,
            steps,
            window: VecDeque::new(),
            gone: 0,
            lists: HashMap::new(),
        }
    }

    /// Says how often `paid` completes the pattern, and adds it.
    pub fn pay(&mut self, paid: Paid) -> Found {
        self.forget(paid.time.saturating_sub(self.pattern.within));
        let number = self.gone + self.window.len() as u64;
        let mut search = Search {
            watch: self,
            now: paid,
            now_number: number,
            party: [None; 256],
            chosen: vec![number; self.pattern.steps.len()],
            left: self.steps,
            found: Found {
                whole: true,
                ..Found::default()
            },
        };
        let last = self.pattern.steps.len() - 1;
        search.take(last, number, paid);
        let found = search.found;
        self.window.push_back(paid);
        for (account, pays) in [(paid.from, true), (paid.to, false)] {
            self.lists
                .entry((account, pays))
                .or_default()
                .push_back(number);
        }
        found
    }

    fn forget(&mut self, oldest: u64) {
        while let Some(paid) = self.window.front().filter(|p| p.time < oldest).copied() {
            self.window.pop_front();
            self.gone += 1;
            for end in [(paid.from, true), (paid.to, false)] {
                if let Some(list) = self.lists.get_mut(&end) {
                    list.pop_front();
                    if list.is_empty() {
                        self.lists.remove(&end);
                    }
                }
            }
        }
    }

    fn at(&self, number: u64) -> Option<Paid> {
        let place = usize::try_from(number.checked_sub(self.gone)?).ok()?;
        self.window.get(place).copied()
    }
}

impl Search<'_> {
    /// Takes payment `number` for step `at` if it fits, and looks for the
    /// steps before it.
    fn take(&mut self, at: usize, number: u64, paid: Paid) {
        let step = self.watch.pattern.steps[at];
        if paid.amount < step.amount.0
            || paid.amount > step.amount.1
            || paid.currency != self.now.currency
        {
            return;
        }
        if at + 1 < self.watch.pattern.steps.len() {
            let next = self.watch.pattern.steps[at + 1];
            let after = self.watch.at(self.chosen[at + 1]).unwrap_or(self.now);
            if after.time - paid.time > next.within || !fits(next.share, after.amount, paid.amount)
            {
                return;
            }
        }
        let before = self.party;
        if self.is(step.from, paid.from) && self.is(step.to, paid.to) {
            self.chosen[at] = number;
            if at == 0 {
                self.found.times += 1;
                if self.found.first.is_empty() {
                    self.found.first.clone_from(&self.chosen);
                }
            } else {
                self.before(at - 1, number);
            }
        }
        self.party = before;
    }

    /// Whether `party` can stand for `account`, which it does from then on.
    fn is(&mut self, party: u8, account: u32) -> bool {
        match self.party[usize::from(party)] {
            Some(known) => known == account,
            None if self.party.contains(&Some(account)) => false,
            None => {
                self.party[usize::from(party)] = Some(account);
                true
            }
        }
    }

    /// Tries for step `at` every payment before `than`, the latest first,
    /// of an account that is known.
    fn before(&mut self, at: usize, than: u64) {
        let step = self.watch.pattern.steps[at];
        let known = |party: u8| self.party[usize::from(party)];
        let list = |account, pays| self.watch.lists.get(&(account, pays));
        let list = match (known(step.from), known(step.to)) {
            // The shorter of the two.
            (Some(from), Some(to)) => match (list(from, true), list(to, false)) {
                (Some(paid), Some(received)) if paid.len() > received.len() => Some(received),
                (Some(paid), Some(_)) => Some(paid),
                _ => None,
            },
            (Some(from), None) => list(from, true),
            (None, Some(to)) => list(to, false),
            // A step whose parties come only later: the one it shares them
            // with has been taken, so there is one.
            (None, None) => None,
        };
        let Some(list) = list else { return };
        let end = list.partition_point(|n| *n < than);
        for number in list.range(..end).rev() {
            if self.left == 0 {
                self.found.whole = false;
                return;
            }
            self.left -= 1;
            let Some(paid) = self.watch.at(*number) else {
                return;
            };
            // Whatever is older than this is too old as well.
            let next = self.watch.pattern.steps[at + 1];
            let after = self.watch.at(than).unwrap_or(self.now);
            if after.time - paid.time > next.within {
                return;
            }
            debug_assert!(*number < self.now_number);
            self.take(at, *number, paid);
        }
    }
}

/// Whether `part` is no less and no more than these millionths of `whole`.
fn fits(share: (u64, u64), part: u128, whole: u128) -> bool {
    let times = |a: u128, b: u64| a.checked_mul(u128::from(b));
    let part = times(part, WHOLE);
    let least = times(whole, share.0);
    let most = if share.1 == u64::MAX {
        None
    } else {
        times(whole, share.1)
    };
    match (part, least) {
        (Some(part), Some(least)) => part >= least && most.is_none_or(|most| part <= most),
        // Nobody has sent this much. It is no reason to say nothing.
        _ => true,
    }
}
