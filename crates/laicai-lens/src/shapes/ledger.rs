//! What is kept of every account's payments: both sides, and how much came and went.

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};

use super::{PARTS, Shapes, Traffic};

/// One payment as one of its two accounts has it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Entry {
    pub(super) time: u64,
    /// One more than the time of the payment before it between the same two
    /// accounts, or 0 if there is none.
    pub(super) before: u64,
    /// Where that payment is in the payer's list, if `before` is not 0.
    pub(super) before_at: u64,
    pub(super) number: u64,
    pub(super) amount: u128,
    pub(super) peer: u32,
    pub(super) currency: u32,
    /// Whether a later payment went between the same two accounts.
    pub(super) followed: bool,
}

/// The payments an account made, or those it received, oldest first.
#[derive(Clone, Debug, Default)]
pub(super) struct Side {
    pub(super) entries: VecDeque<Entry>,
    /// How many were taken off the front.
    pub(super) gone: u64,
    pub(super) parties: usize,
    /// What they come to in each currency, in the currencies' order.
    pub(super) purses: Vec<Purse>,
}

/// The money of one currency on a [`Side`].
#[derive(Clone, Debug, Default)]
pub(super) struct Purse {
    pub(super) currency: u32,
    pub(super) payments: usize,
    /// Their sum, and how often it went past what a number holds.
    pub(super) total: u128,
    pub(super) over: u64,
    /// By number, each payment that is larger than all after it.
    pub(super) largest: VecDeque<(u64, u128)>,
}

impl Side {
    pub(super) fn next_at(&self) -> u64 {
        self.gone + self.entries.len() as u64
    }

    pub(super) fn at(&self, at: u64) -> Option<&Entry> {
        let index = usize::try_from(at.checked_sub(self.gone)?).ok()?;
        self.entries.get(index)
    }

    pub(super) fn follow(&mut self, at: u64) -> bool {
        let Some(index) = at
            .checked_sub(self.gone)
            .and_then(|i| usize::try_from(i).ok())
        else {
            return false;
        };
        match self.entries.get_mut(index) {
            Some(entry) => {
                entry.followed = true;
                true
            }
            None => false,
        }
    }

    /// Those from `from` on, oldest first.
    pub(super) fn since(&self, from: u64) -> impl Iterator<Item = &Entry> {
        let first = self.entries.partition_point(|e| e.time < from);
        self.entries.range(first..)
    }

    /// Those from `from` on and before `until`, latest first.
    pub(super) fn back(&self, from: u64, until: u64) -> impl Iterator<Item = &Entry> {
        let end = match self.entries.back() {
            Some(last) if last.time >= until => self.entries.partition_point(|e| e.time < until),
            _ => self.entries.len(),
        };
        self.entries
            .range(..end)
            .rev()
            .take_while(move |e| e.time >= from)
    }

    pub(super) fn push(&mut self, entry: Entry) {
        let at = self
            .purses
            .binary_search_by_key(&entry.currency, |p| p.currency);
        let at = at.unwrap_or_else(|at| {
            let currency = entry.currency;
            self.purses.insert(
                at,
                Purse {
                    currency,
                    ..Purse::default()
                },
            );
            at
        });
        let purse = &mut self.purses[at];
        let (total, over) = purse.total.overflowing_add(entry.amount);
        purse.total = total;
        purse.over += u64::from(over);
        purse.payments += 1;
        while purse
            .largest
            .back()
            .is_some_and(|(_, amount)| *amount <= entry.amount)
        {
            purse.largest.pop_back();
        }
        purse.largest.push_back((entry.number, entry.amount));
        self.entries.push_back(entry);
    }

    /// Takes off the first if it is from before `oldest`.
    pub(super) fn pop_before(&mut self, oldest: u64) -> Option<Entry> {
        let entry = *self.entries.front().filter(|e| e.time < oldest)?;
        self.entries.pop_front();
        self.gone += 1;
        self.parties -= usize::from(!entry.followed);
        let at = self
            .purses
            .binary_search_by_key(&entry.currency, |p| p.currency);
        if let Ok(at) = at {
            let purse = &mut self.purses[at];
            let (total, under) = purse.total.overflowing_sub(entry.amount);
            purse.total = total;
            purse.over -= u64::from(under);
            purse.payments -= 1;
            if purse
                .largest
                .front()
                .is_some_and(|(number, _)| *number == entry.number)
            {
                purse.largest.pop_front();
            }
            if purse.payments == 0 {
                self.purses.remove(at);
            }
        }
        Some(entry)
    }

    pub(super) fn traffic(&self, currency: u32) -> Traffic {
        let purse = self.purses.binary_search_by_key(&currency, |p| p.currency);
        let purse = purse.ok().map(|at| &self.purses[at]);
        let ends = self.entries.front().zip(self.entries.back());
        Traffic {
            payments: self.entries.len(),
            parties: self.parties,
            total: purse.map_or(0, |p| if p.over > 0 { u128::MAX } else { p.total }),
            largest: purse
                .and_then(|p| p.largest.front())
                .map_or(0, |(_, amount)| *amount),
            times: ends.map(|(first, last)| (first.time, last.time)),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Account {
    pub(super) paid: Side,
    pub(super) received: Side,
}

impl Account {
    pub(super) fn traffic(&self, currency: u32) -> (Traffic, Traffic) {
        (self.paid.traffic(currency), self.received.traffic(currency))
    }
}

/// The latest payment from one account to another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Latest {
    pub(super) time: u64,
    pub(super) number: u64,
    /// Its places in the payer's list and in the payee's.
    pub(super) paid_at: u64,
    pub(super) received_at: u64,
}

/// Mixes a pair of account numbers. The numbers are the caller's own, given
/// out in order, so nobody outside chooses them to collide.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Mix(u64);

impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(u64::from(*b));
        }
    }

    fn write_u64(&mut self, n: u64) {
        let x = (self.0.rotate_left(5) ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = x ^ (x >> 32);
    }
}

pub(super) type Pairs = HashMap<u64, Latest, BuildHasherDefault<Mix>>;

impl Shapes {
    pub(super) fn pair(&self, from: u32, to: u32) -> Option<&Latest> {
        let (part, key) = pair(from, to);
        self.pairs[part].get(&key)
    }
}

pub(super) fn pair(from: u32, to: u32) -> (usize, u64) {
    let key = u64::from(from) << 32 | u64::from(to);
    let mut mix = Mix::default();
    mix.write_u64(key);
    // Bits the maps themselves do not look at first.
    let part = usize::try_from(mix.finish() >> 20).unwrap_or(0) % PARTS;
    (part, key)
}
