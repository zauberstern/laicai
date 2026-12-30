//! What waits, in which order, and what is let go when.

use std::collections::BTreeMap;

use laicai_book::{Book, Command, DurableBook, Reply, Storage, Transfer};
use laicai_core::TransferId;

use super::fault::{Failed, Refusal};
use super::record::{own_id, read};
use super::{Answer, Effects, House, Line, Place, Trade, Waiting, code};
use crate::paying::{
    clock::{SECOND, date_of},
    release::{Half, Pair, Payment, Question, Queue, release, verify},
};

/// A payment's place among its payer's: its priority, then when it came.
pub(super) type Turn = (u8, u64);

impl Waiting {
    pub(super) fn turn(&self) -> Turn {
        (self.order.priority, self.since)
    }
}

impl House {
    pub(super) fn line(&mut self, place: Place) -> &mut Line {
        self.lines.entry(place).or_default()
    }

    pub(super) fn limit_one(&mut self, place: Place, other: u32, amount: Option<u64>) {
        let limits = &mut self.line(place).limits;
        match amount {
            Some(amount) => limits.insert(other, amount),
            None => limits.remove(&other),
        };
    }

    /// Counts a payment that settled against today's limits. One that is
    /// half of a trade is not counted: something came back for it, and what
    /// that is worth the two have agreed.
    pub(super) fn count_out(&mut self, from: Place, to: u32, amount: u128) {
        let amount = i128::try_from(amount).unwrap_or(i128::MAX);
        let back = Place { party: to, ..from };
        for (place, other, amount) in [(from, to, amount), (back, from.party, -amount)] {
            let line = self.line(place);
            line.out_today += amount;
            *line.out_to.entry(other).or_default() += amount;
        }
    }

    /// Lets a payment wait: in its queue, or for its time to come.
    pub(super) fn enter(&mut self, w: Waiting, clock: u64) {
        self.count += 1;
        self.deadlines.extend(w.due.map(|due| (due, w.id)));
        if u64::from(w.order.from) * 60 > clock / SECOND {
            self.later.insert((w.order.from, w.since), w);
        } else {
            self.queue(w);
        }
    }

    pub(super) fn queue(&mut self, w: Waiting) {
        let (place, payee) = (w.order.place(), w.order.payee());
        let amount = i128::from(w.order.sum.amount);
        self.line(payee).incoming += amount;
        let line = self.line(place);
        line.outgoing += amount;
        line.waiting.insert(w.turn(), w);
        if let Some(trade) = w.order.trade() {
            self.trades.entry(trade).or_default().insert(w.turn());
        }
        self.stirred.insert(place);
    }

    /// The payment that waits as `id`, wherever it does.
    pub(super) fn find(&self, t: &Transfer) -> Option<Waiting> {
        let order = read(t)?;
        let line = self.lines.get(&order.place());
        let queued = line.and_then(|l| l.waiting.get(&(order.priority, t.timestamp)));
        queued
            .or_else(|| self.later.get(&(order.from, t.timestamp)))
            .copied()
    }

    /// Forgets a payment that waits no more.
    pub(super) fn leave(&mut self, w: &Waiting) {
        self.count -= 1;
        if let Some(due) = w.due {
            self.deadlines.remove(&(due, w.id));
        }
        if self.later.remove(&(w.order.from, w.since)).is_some() {
            return;
        }
        let (place, payee) = (w.order.place(), w.order.payee());
        let amount = i128::from(w.order.sum.amount);
        self.line(payee).incoming -= amount;
        let line = self.line(place);
        line.outgoing -= amount;
        line.waiting.remove(&w.turn());
        if let Some(trade) = w.order.trade()
            && let Some(turns) = self.trades.get_mut(&trade)
        {
            turns.remove(&w.turn());
            if turns.is_empty() {
                self.trades.remove(&trade);
            }
        }
        // What was behind it may go now.
        self.stirred.insert(place);
    }

    /// Tells the house the time, in seconds since 1970. It goes through every
    /// moment in between at which something lapses or may begin to settle.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn time<S: Storage>(&mut self, books: &mut DurableBook<S>, second: u64) -> Answer<Effects> {
        let mut effects = Effects::default();
        let clock = books.book().clock();
        if second < clock / SECOND {
            return Ok(Err(Refusal::Past));
        }
        let Some(now) = second.checked_mul(SECOND).filter(|n| *n < u64::MAX / 2) else {
            return Ok(Err(Refusal::TooMuch));
        };
        // Whether a day that begins could change anything. One that began and
        // changed nothing is like the next.
        let mut dawns = true;
        while let Some((moment, dawn)) = self.next_moment(books.book().clock(), now, dawns) {
            let before = self.count;
            self.expire(books, moment, &mut effects)?;
            self.settle(books, &mut effects)?;
            dawns = !dawn || self.count != before;
        }
        if now > books.book().clock() {
            self.expire(books, now, &mut effects)?;
        }
        self.settle(books, &mut effects)?;
        Ok(Ok(effects))
    }

    /// The first moment after `clock` and before `now` at which a payment's
    /// time comes, or is up, or limits begin again, and whether it is that.
    fn next_moment(&self, clock: u64, now: u64, dawns: bool) -> Option<(u64, bool)> {
        let from = self.later.keys().next();
        let from = from.map(|(minute, _)| u64::from(*minute) * 60 * SECOND);
        let till = self.deadlines.first().map(|(due, _)| *due);
        let waits = dawns && self.count > self.later.len();
        let day = 86_400 * SECOND;
        let dawn = waits.then(|| (clock / day + 1) * day);
        let ahead = |at: &u64| clock < *at && *at < now;
        let first = [from, till, dawn].into_iter().flatten().filter(ahead).min();
        first.map(|first| (first, Some(first) == dawn))
    }

    fn expire<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        now: u64,
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        let reply = books
            .submit(&Command::Expire { now })
            .map_err(Failed::Journal)?;
        for id in reply.expired {
            let t = books.book().transfer(id);
            let w = t.and_then(|t| self.find(&t));
            let w = w.ok_or_else(|| Failed::Defect(format!("{id:?} lapsed and did not wait")))?;
            self.leave(&w);
            effects.let_go.push(w.order.name);
        }
        Ok(())
    }

    /// Does what the time asks for, by the book's clock.
    fn wake<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        let clock = books.book().clock();
        // The book lets go of what is due with the next command, and that
        // may be the one that would have settled it.
        if self.deadlines.first().is_some_and(|(due, _)| *due <= clock) {
            self.expire(books, clock, effects)?;
        }
        let second = clock / SECOND;
        let today = date_of(second);
        if today != self.today {
            // Limits are for one day.
            self.today = today;
            for (place, line) in &mut self.lines {
                line.out_today = 0;
                line.out_to.clear();
                if !line.waiting.is_empty() {
                    self.stirred.insert(*place);
                }
            }
        }
        while let Some(first) = self.later.first_entry()
            && u64::from(first.key().0) * 60 <= second
        {
            let w = first.remove();
            self.queue(w);
        }
        Ok(())
    }

    /// Writes one chain, which the book is known to accept.
    pub(super) fn submit<S: Storage>(
        books: &mut DurableBook<S>,
        transfers: Vec<Transfer>,
    ) -> Result<(), Failed> {
        let now = books.book().clock();
        let command = Command::CreateTransfers { now, transfers };
        let reply = books.submit(&command).map_err(Failed::Journal)?;
        if reply == Reply::default() {
            return Ok(());
        }
        let first = reply.transfer_errors.first();
        Err(Failed::Defect(format!(
            "the book refused what it should not: {first:?}"
        )))
    }

    /// Settles all that can settle, after something has changed where it is
    /// `stirred`.
    pub(super) fn settle<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        loop {
            self.wake(books, effects)?;
            let stirred = core::mem::take(&mut self.stirred);
            let may = |place: &Place| self.may_go(books.book(), *place);
            let start: Vec<Place> = stirred.into_iter().filter(may).collect();
            if start.is_empty() {
                return Ok(());
            }
            self.release(books, &start, effects)?;
            // What has settled was all that could: if more could now, it
            // could have settled along with it.
            self.stirred.clear();
        }
    }

    /// Whether there would be money for the first payment of a queue, if
    /// everybody who has a payment to this party waiting made it.
    fn may_go(&self, book: &Book, place: Place) -> bool {
        self.lines.get(&place).is_some_and(|line| {
            let first = line.waiting.first_key_value();
            first.is_some_and(|(_, w)| {
                self.balance(book, place) + line.incoming >= i128::from(w.order.sum.amount)
            })
        })
    }

    pub(super) fn release<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        start: &[Place],
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        let asked = self.ask(books.book(), start);
        let answer = release(&asked.question);
        let answer = answer.map_err(|e| Failed::Defect(format!("cannot be worked out: {e:?}")))?;
        // The checker's word, and not the solver's.
        let count = verify(&asked.question, &answer);
        let count = count.map_err(|e| Failed::Defect(format!("not proven: {e:?}")))?;
        if count == 0 {
            return Ok(());
        }
        let goes = asked.waiting.iter().zip(&answer.settles);
        let these: Vec<Waiting> = goes.filter(|(_, goes)| **goes).map(|(w, _)| *w).collect();
        House::submit(books, self.together(books.book().clock(), &these))?;
        for w in &these {
            self.leave(w);
            if w.order.against.is_none() {
                let amount = u128::from(w.order.sum.amount);
                self.count_out(w.order.place(), w.order.to, amount);
            }
            effects.settled.push(w.order.name);
        }
        Ok(())
    }

    /// The chain that settles these payments together.
    fn together(&self, clock: u64, these: &[Waiting]) -> Vec<Transfer> {
        let mut chain: Vec<Transfer> = Vec::with_capacity(these.len() * 2);
        let mut add = |t: Transfer| {
            let id = own_id(clock, chain.len());
            chain.push(Transfer { id, ..t }.linked());
        };
        let mut sides: BTreeMap<Place, [u128; 2]> = BTreeMap::new();
        for w in these {
            let mut post = self.reservation(w.id, &w.order);
            post.flags.pending = false;
            post.flags.post_pending = true;
            post.pending_id = Some(w.id);
            add(post);
            let amount = u128::from(w.order.sum.amount);
            sides.entry(w.order.place()).or_default()[0] += amount;
            sides.entry(w.order.payee()).or_default()[1] += amount;
        }
        for (place, [pays, paid]) in sides {
            let of = |code| self.account(place, code);
            let mut set = |debit, credit, amount, code| {
                if amount > 0 {
                    let blank = TransferId(0);
                    let leg = Transfer::new(blank, debit, credit, amount, place.asset, self.today);
                    add(leg.with_code(code));
                }
            };
            let both = pays.min(paid);
            set(of(code::IS_PAID), of(code::PAYS), both, code::SET_OFF);
            let (money, less, more) = (of(code::MONEY), pays - both, paid - both);
            set(money, of(code::PAYS), less, code::DIFFERENCE);
            set(of(code::IS_PAID), money, more, code::DIFFERENCE);
        }
        if let Some(last) = chain.last_mut() {
            last.flags.linked = false;
        }
        chain
    }

    /// The question of what can settle, for these queues and all they can
    /// help in turn. Nothing could settle before they changed, so whatever
    /// can now takes along a payment from one of them, and otherwise only
    /// queues it pays.
    pub(super) fn ask(&self, book: &Book, start: &[Place]) -> Asked {
        let mut asked = Asked::default();
        let mut numbers: BTreeMap<Place, u32> = BTreeMap::new();
        let mut places: Vec<Place> = Vec::new();
        let mut number = |place: Place, places: &mut Vec<Place>| {
            *numbers.entry(place).or_insert_with(|| {
                places.push(place);
                u32::try_from(places.len() - 1).unwrap_or(u32::MAX)
            })
        };
        for place in start {
            number(*place, &mut places);
        }
        let mut halves: BTreeMap<Trade, Vec<usize>> = BTreeMap::new();
        let mut next = 0;
        while let Some(place) = places.get(next).copied() {
            let from = u32::try_from(next).unwrap_or(u32::MAX);
            next += 1;
            let Some(line) = self.lines.get(&place) else {
                continue;
            };
            for w in line.waiting.values() {
                let to = number(w.order.payee(), &mut places);
                let half = if let Some(trade) = w.order.trade() {
                    if self.trades.contains_key(&trade.other()) {
                        let theirs = Place {
                            party: trade.from,
                            asset: trade.gets.asset,
                        };
                        number(theirs, &mut places);
                    }
                    let place = asked.waiting.len();
                    halves.entry(trade).or_default().push(place);
                    Half::Missing
                } else {
                    Half::Not
                };
                asked.question.payments.push(Payment {
                    from,
                    to,
                    amount: w.order.sum.amount,
                    urgent: w.order.priority == 0,
                    half,
                });
                asked.waiting.push(*w);
            }
        }
        for (trade, mine) in &halves {
            let theirs = halves.get(&trade.other());
            for (mine, theirs) in mine.iter().zip(theirs.into_iter().flatten()) {
                let half = u32::try_from(*theirs).map_or(Half::Missing, Half::With);
                asked.question.payments[*mine].half = half;
            }
        }
        for (from, place) in (0..).zip(&places) {
            let line = self.lines.get(place);
            let left = |limit: u64, used: i128| i128::from(limit) - used;
            asked.question.queues.push(Queue {
                balance: self.balance(book, *place),
                kept: line.map_or(0, |l| l.kept.into()),
                room: line.and_then(|l| Some(left(l.limit?, l.out_today))),
            });
            for (other, limit) in line.into_iter().flat_map(|l| &l.limits) {
                let to = numbers.get(&Place {
                    party: *other,
                    ..*place
                });
                let used = line.and_then(|l| l.out_to.get(other)).copied();
                asked.question.pairs.extend(to.map(|to| Pair {
                    from,
                    to: *to,
                    room: left(*limit, used.unwrap_or(0)),
                }));
            }
        }
        asked.places = places;
        asked
    }

    pub(super) fn everywhere(&self) -> Vec<Place> {
        let busy = self.lines.iter().filter(|(_, l)| !l.waiting.is_empty());
        busy.map(|(place, _)| *place).collect()
    }

    /// Settles whatever can settle anywhere, as a house does when it opens:
    /// the last run may have ended between a payment and what followed from
    /// it.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn resume<S: Storage>(&mut self, books: &mut DurableBook<S>) -> Result<Effects, Failed> {
        let mut effects = Effects::default();
        self.stirred.extend(self.everywhere());
        self.settle(books, &mut effects)?;
        Ok(effects)
    }
}

/// A question, and what its numbers stand for.
#[derive(Default)]
pub(super) struct Asked {
    pub(super) question: Question,
    pub(super) places: Vec<Place>,
    pub(super) waiting: Vec<Waiting>,
}
