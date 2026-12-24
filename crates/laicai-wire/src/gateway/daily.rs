//! What a client's portfolio was worth at the close of a day.
//!
//! The book says for any day what the client held: every movement
//! carries the day it belongs to. The prices say what each security cost
//! that day, or on the last day before it that a price was given for. A
//! day's value is the one multiplied by the other, with the cash, and it
//! comes out the same whenever it is asked for, until the book or a
//! price of that day or before is corrected.
//!
//! The days a return is measured on are kept, with the return linked
//! from them, and brought forward when somebody asks: see
//! [`laicai_lens::chain`]. What is kept is never anything but what
//! [`Gateway::daily_afresh`] makes of the book and the prices as they
//! are, and [`Gateway::kept_values_hold`] says so or says where not.
//!
//! A return is measured on these values. The days it is measured on are
//! the days something is known: a price was given for something held,
//! money came from or went to the client, or the client was told a
//! figure. Money that came or went is what the book has against the
//! client's capital and against their private holdings, which a value
//! here does not include: a capital call takes cash out of what is
//! valued, and is no loss.

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::code;
use laicai_core::digest::Domain;
use laicai_core::{AccountId, CellId, Currency, Digest, InstrumentId, Money, TransferId};
use laicai_gate::chart;
use laicai_lens::chain::{Change, Costs, Method, Point, Refreshed, Valued, Way, Why};
use laicai_lens::returns::Timing;

use super::{Gateway, Refusal, date};
use crate::world::Valuation;

/// A balance's changes, by the day each belongs to.
type ByDay = BTreeMap<u32, i128>;

/// What moved in a client's cash and securities, day by day.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Moves {
    units: BTreeMap<InstrumentId, ByDay>,
    /// Cash by account, so that each bank's is converted on its own, as
    /// `nav` converts it.
    cash: BTreeMap<(Currency, AccountId), ByDay>,
    /// The days a split changed the units of a holding.
    splits: BTreeMap<InstrumentId, BTreeSet<u32>>,
    /// Cash that came from the client or a private holding (positive) or
    /// went to one (negative).
    flows: BTreeMap<u32, BTreeMap<Currency, i128>>,
    /// The first day anything moved.
    first: Option<u32>,
}

/// A portfolio at the close of one day.
#[derive(Debug)]
pub(super) struct Worth {
    /// Cash in every currency, in the reporting currency's minor units.
    pub(super) cash: i128,
    /// Each holding: its units, and its value in the reporting currency.
    pub(super) held: Vec<(InstrumentId, i128, Money)>,
    /// The day of the oldest price a holding was valued at.
    pub(super) oldest_price: Option<u32>,
    /// How many holdings were valued at the price of an earlier day.
    pub(super) carried: usize,
}

impl Worth {
    /// Cash and holdings together.
    pub(super) fn total(&self) -> i128 {
        self.cash
            + self
                .held
                .iter()
                .map(|(_, _, value)| value.minor())
                .sum::<i128>()
    }
}

fn up_to(changes: &ByDay, day: u32) -> i128 {
    changes.range(..=day).map(|(_, change)| *change).sum()
}

/// The earliest day on which two tellings of one balance differ.
fn parted<V: PartialEq>(old: &BTreeMap<u32, V>, new: &BTreeMap<u32, V>) -> Option<u32> {
    let changed = new.iter().find(|(day, v)| old.get(day) != Some(v));
    let gone = old.keys().find(|day| !new.contains_key(day));
    changed
        .map(|(day, _)| *day)
        .into_iter()
        .chain(gone.copied())
        .min()
}

/// The earliest day on which two sets of balances differ.
fn first_parted<K: Ord, V: PartialEq>(
    old: &BTreeMap<K, BTreeMap<u32, V>>,
    new: &BTreeMap<K, BTreeMap<u32, V>>,
) -> Option<u32> {
    let none = BTreeMap::new();
    let keys: BTreeSet<&K> = old.keys().chain(new.keys()).collect();
    keys.into_iter()
        .filter_map(|key| parted(old.get(key).unwrap_or(&none), new.get(key).unwrap_or(&none)))
        .min()
}

impl Moves {
    /// The earliest day from which `self` and `later` say something
    /// different, if they do. Money that came or went, and the days of
    /// splits, are looked at for themselves: two bookings of one day can
    /// leave a balance where it was and still change what came from
    /// outside.
    fn parts_from(&self, later: &Moves) -> Option<u32> {
        let days = |splits: &BTreeMap<InstrumentId, BTreeSet<u32>>| -> BTreeMap<_, _> {
            splits
                .iter()
                .map(|(id, days)| (*id, days.iter().map(|day| (*day, ())).collect()))
                .collect()
        };
        [
            first_parted(&self.units, &later.units),
            first_parted(&self.cash, &later.cash),
            first_parted(&days(&self.splits), &days(&later.splits)),
            parted(&self.flows, &later.flows),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// How many balances there are, and how many movements in them.
    fn size(&self) -> (u64, u64) {
        let all = self.cash.values().chain(self.units.values());
        all.fold((0, 0), |(series, movements), changes| {
            (series + 1, movements + changes.len() as u64)
        })
    }
}

/// What is remembered of a client between two questions, to tell what
/// has changed.
#[derive(Debug)]
pub(super) struct Seen {
    /// The settled totals of the client's cash and securities accounts.
    /// Nothing is booked to them without one growing.
    stamp: (usize, u128),
    moves: Moves,
    /// How far down the list of changed prices this client's values
    /// have taken account of.
    prices: usize,
    /// What a value meant, and when money was counted, when the days
    /// were last brought forward.
    meant: (Digest, Timing),
}

/// What `performance` reads from the kept days.
pub(super) struct Daily {
    /// The days of the period, oldest first.
    pub(super) days: Vec<Valuation>,
    /// How many times a holding was valued at an earlier day's price.
    pub(super) carried: usize,
    /// Whether the period starts on the first day kept, so that the
    /// kept return up to its last day is the period's.
    pub(super) from_the_first: bool,
    /// How the days were brought forward for this answer.
    pub(super) refreshed: Refreshed,
}

/// The name of a way, for an answer.
pub(super) fn way_name(way: Way) -> &'static str {
    match way {
        Way::Kept => "kept",
        Way::Patched => "patched",
        Way::Swept => "swept",
        Way::Rebuilt(Why::First) => "first",
        Way::Rebuilt(Why::Definition) => "definition",
        Way::Rebuilt(Why::Cheapest) => "rebuilt",
    }
}

impl Gateway {
    /// Every movement of `cell`'s cash and securities, by its day.
    pub(super) fn moves(&self, cell: CellId) -> Result<Moves, Refusal> {
        let mut moves = Moves::default();
        let accounts: Vec<_> = self
            .book()
            .accounts_between(chart::of(cell))
            .filter(|a| a.code == code::CASH || a.code == code::POSITION)
            .map(|a| (a.id, a.code, a.ledger))
            .collect();
        for (id, kind, ledger) in accounts {
            for posting in self.world.book.postings_of(id) {
                let posting =
                    posting.map_err(|_| Refusal("the book's past could not be read".into()))?;
                let amount = i128::try_from(posting.amount)
                    .map_err(|_| Refusal("a movement is too large to value".into()))?;
                let (change, other) = if posting.credit == id {
                    (amount, posting.debit)
                } else {
                    (-amount, posting.credit)
                };
                let day = posting.effective;
                moves.first = Some(moves.first.map_or(day, |first| first.min(day)));
                if kind == code::POSITION {
                    if let Some(instrument) = ledger.as_instrument() {
                        if self.is_split(posting.transfer)? {
                            moves.splits.entry(instrument).or_default().insert(day);
                        }
                        *moves
                            .units
                            .entry(instrument)
                            .or_default()
                            .entry(day)
                            .or_default() += change;
                    }
                    continue;
                }
                let Some(currency) = ledger.as_currency() else {
                    continue;
                };
                *moves
                    .cash
                    .entry((currency, id))
                    .or_default()
                    .entry(day)
                    .or_default() += change;
                let from_outside = self.book().account(other).is_some_and(|a| {
                    [code::CAPITAL, code::PAID_IN, code::DISTRIBUTED].contains(&a.code)
                });
                if from_outside {
                    *moves
                        .flows
                        .entry(day)
                        .or_default()
                        .entry(currency)
                        .or_default() += change;
                }
            }
        }
        Ok(moves)
    }

    /// Whether the settled movement `id` is of units a split made.
    fn is_split(&self, id: TransferId) -> Result<bool, Refusal> {
        let read = |id| {
            self.world
                .book
                .transfer(id)
                .map_err(|_| Refusal("the book's past could not be read".into()))
        };
        let Some(settled) = read(id)? else {
            return Ok(false);
        };
        // What a person approved was reserved first, and says what it is.
        let said = match settled.pending_id {
            Some(reserved) => read(reserved)?.map_or(settled.code, |t| t.code),
            None => settled.code,
        };
        Ok(said == code::SPLIT)
    }

    /// What `moves` come to at the close of `day`, each holding at the
    /// last price given for that day or one before it.
    ///
    /// # Errors
    ///
    /// The day is before the books open, or something held that day
    /// cannot be valued.
    pub(super) fn worth(&self, moves: &Moves, day: u32) -> Result<Worth, Refusal> {
        self.worth_with(moves, day, &mut |_, changes| up_to(changes, day))
    }

    /// As [`Gateway::worth`], with each balance at the close of `day`
    /// supplied by `held`, which is given the balance's place among the
    /// cash accounts and then the securities, and its movements.
    fn worth_with(
        &self,
        moves: &Moves,
        day: u32,
        held: &mut dyn FnMut(usize, &ByDay) -> i128,
    ) -> Result<Worth, Refusal> {
        if day < self.world.opened {
            return Err(Refusal(format!(
                "the books open on {}, and no day before it can be valued",
                date(self.world.opened)
            )));
        }
        let mut worth = Worth {
            cash: 0,
            held: Vec::new(),
            oldest_price: None,
            carried: 0,
        };
        for (place, ((currency, _), changes)) in moves.cash.iter().enumerate() {
            let amount = held(place, changes);
            // Nothing in a currency needs no rate to be worth nothing.
            if amount != 0 {
                let amount = Money::from_minor(amount, *currency);
                worth.cash += self
                    .in_base(amount, &format!("cash in {currency}"))?
                    .minor();
            }
        }
        for (place, (id, changes)) in moves.units.iter().enumerate() {
            let units = held(moves.cash.len() + place, changes);
            let Some(inst) = self.world.instruments.get(id) else {
                continue;
            };
            if units == 0 {
                continue;
            }
            let Some((priced, price)) = self.world.prices.on_or_before(*id, day) else {
                return Err(Refusal(format!(
                    "{} has no price for {} or any day before it, so that day cannot be valued",
                    inst.name,
                    date(day)
                )));
            };
            // Units a split made are not worth what a unit was before it.
            let split = moves
                .splits
                .get(id)
                .filter(|_| priced < day)
                .and_then(|days| days.range(priced + 1..=day).next().copied());
            if let Some(split) = split {
                return Err(Refusal(format!(
                    "{} was split on {} and has no price for that day or since, so {} cannot be valued",
                    inst.name,
                    date(split),
                    date(day)
                )));
            }
            let price = Money::from_minor(price, inst.price.currency());
            worth
                .held
                .push((*id, units, self.valued(&inst.name, units, price)?));
            worth.oldest_price = Some(worth.oldest_price.map_or(priced, |o| o.min(priced)));
            worth.carried += usize::from(priced != day);
        }
        Ok(worth)
    }

    /// The days from `from` to `to` on which `moves` can be valued anew:
    /// a price was given for something held, money came or went, or the
    /// day is one of `told`. None is before the first movement.
    fn valuation_days(&self, moves: &Moves, told: &[u32], from: u32, to: u32) -> BTreeSet<u32> {
        let Some(first) = moves.first else {
            return BTreeSet::new();
        };
        let from = from.max(first).max(self.world.opened);
        let mut days: BTreeSet<u32> = told
            .iter()
            .chain(moves.flows.keys())
            .copied()
            .filter(|day| (from..=to).contains(day))
            .collect();
        for (id, changes) in &moves.units {
            days.extend(
                self.world
                    .prices
                    .days(*id, from, to)
                    .filter(|day| up_to(changes, *day) != 0),
            );
        }
        days
    }

    /// A day's worth as it is kept: the total, and the money that came
    /// or went that day in the reporting currency.
    fn point(&self, moves: &Moves, day: u32, worth: Result<Worth, Refusal>) -> Valued {
        let worth = worth.map_err(|Refusal(why)| why)?;
        let mut flow = 0;
        for (currency, amount) in moves.flows.get(&day).into_iter().flatten() {
            let came = Money::from_minor(*amount, *currency);
            flow += self
                .in_base(came, &format!("cash in {currency}"))
                .map_err(|Refusal(why)| why)?
                .minor();
        }
        Ok(Point {
            value: worth.total(),
            flow,
            carried: worth.carried,
        })
    }

    /// The value of each of `days`, oldest first, and how many balances
    /// and movements were read for them. Each day by itself reads every
    /// balance from its beginning; a sweep carries the balances from
    /// one day to the next. Both give the same.
    fn values(&self, moves: &Moves, method: Method, days: &[u32]) -> (Vec<Valued>, u64) {
        let mut work = 0u64;
        let mut out = Vec::with_capacity(days.len());
        match method {
            Method::Each => {
                for day in days {
                    let worth = self.worth_with(moves, *day, &mut |_, changes| {
                        work += 1 + changes.range(..=*day).count() as u64;
                        up_to(changes, *day)
                    });
                    out.push(self.point(moves, *day, worth));
                }
            }
            Method::Sweep => {
                let mut carried: Vec<_> = moves
                    .cash
                    .values()
                    .chain(moves.units.values())
                    .map(|changes| (changes.iter().peekable(), 0i128))
                    .collect();
                for day in days {
                    let worth = self.worth_with(moves, *day, &mut |place, changes| {
                        work += 1;
                        let Some((rest, so_far)) = carried.get_mut(place) else {
                            return up_to(changes, *day);
                        };
                        while let Some((_, change)) = rest.next_if(|(at, _)| *at <= day) {
                            *so_far += *change;
                            work += 1;
                        }
                        *so_far
                    });
                    out.push(self.point(moves, *day, worth));
                }
            }
        }
        (out, work)
    }

    /// What a value means for `cell`: everything it is made with that is
    /// neither a booking nor a price.
    fn meaning(&self, cell: CellId) -> Digest {
        let mut hash = Domain::Definition.hasher();
        hash.update(b"daily values 1");
        hash.update(&self.world.opened.to_le_bytes());
        let base = self.world.clients.get(&cell).map(|c| c.base);
        hash.update(format!("{base:?}{:?}", self.world.fx).as_bytes());
        for (id, inst) in &self.world.instruments {
            let line = format!("{id:?}{:?}{}\n", inst.price.currency(), inst.name);
            hash.update(line.as_bytes());
        }
        // The days the client was told of are days there is a value for.
        hash.update(format!("{:?}", self.told(cell)).as_bytes());
        Digest(*hash.finalize().as_bytes())
    }

    /// The settled totals of `cell`'s cash and securities accounts.
    fn stamp(&self, cell: CellId) -> (usize, u128) {
        self.book()
            .accounts_between(chart::of(cell))
            .filter(|a| a.code == code::CASH || a.code == code::POSITION)
            .fold((0, 0), |(accounts, posted), a| {
                (
                    accounts + 1,
                    posted
                        .saturating_add(a.debits_posted)
                        .saturating_add(a.credits_posted),
                )
            })
    }

    /// Every day the client was told a figure for.
    fn told(&self, cell: CellId) -> Vec<u32> {
        self.world.history.get(&cell).map_or_else(Vec::new, |h| {
            h.reported
                .iter()
                .map(|v| v.date)
                .filter(|day| *day >= self.world.opened)
                .collect()
        })
    }

    /// Brings the kept days of `cell` forward to the book and the prices
    /// as they are, with money counted at `timing`.
    fn refresh_values(&mut self, cell: CellId, timing: Timing) -> Result<Refreshed, Refusal> {
        let stamp = self.stamp(cell);
        let meant = (self.meaning(cell), timing);
        let seen = self.seen.remove(&cell);
        let mut touched = Vec::new();
        let mut as_it_was = false;
        let (moves, mark) = match seen {
            Some(seen) if seen.stamp == stamp => {
                as_it_was = seen.meant == meant;
                (seen.moves, seen.prices)
            }
            Some(seen) => {
                let moves = self.moves(cell)?;
                // What was booked changes its day and every day after.
                touched.extend(seen.moves.parts_from(&moves).map(|day| (day, u32::MAX)));
                (moves, seen.prices)
            }
            None => {
                self.values.forget(cell);
                (self.moves(cell)?, self.world.prices.mark())
            }
        };
        // A price changes its day and those after it, up to the day
        // before the security's next price.
        for (instrument, day) in self.world.prices.changed_since(mark) {
            if moves.units.contains_key(instrument) {
                let next = day
                    .checked_add(1)
                    .and_then(|after| self.world.prices.days(*instrument, after, u32::MAX).next());
                touched.push((*day, next.map_or(u32::MAX, |next| next - 1)));
            }
        }
        let now = Seen {
            stamp,
            prices: self.world.prices.mark(),
            meant,
            moves,
        };
        // Nothing was booked, no price of anything held came, and a
        // value means what it did: the days are the days there were.
        if as_it_was && touched.is_empty() {
            self.seen.insert(cell, now);
            return Ok(Refreshed {
                way: Way::Kept,
                estimated: 0,
                counted: 0,
                valued: 0,
                relinked: 0,
            });
        }
        let moves = &now.moves;
        let days = self.valuation_days(moves, &self.told(cell), 0, u32::MAX);
        let (series, movements) = moves.size();
        let change = Change {
            definition: meant.0,
            timing,
            days: &days,
            touched: &touched,
            series,
            movements,
        };
        let mut kept = std::mem::take(&mut self.values);
        let refreshed = kept.refresh(cell, &change, Costs::default(), |method, days| {
            self.values(moves, method, days)
        });
        self.values = kept;
        self.seen.insert(cell, now);
        Ok(refreshed)
    }

    /// The value of this session's client at the close of each day there
    /// is one for from `from` to `to`, with the money that came or went
    /// that day, read from the kept days once they are brought forward.
    ///
    /// # Errors
    ///
    /// The book cannot be read, or a day of the period cannot be valued.
    pub(super) fn daily(&mut self, from: u32, to: u32, timing: Timing) -> Result<Daily, Refusal> {
        let cell = self.session.grant.cell;
        let refreshed = self.refresh_values(cell, timing)?;
        let base = self.base();
        let mut days = Vec::new();
        let mut carried = 0;
        for (day, value) in self.values.days(cell, from, to) {
            let point = value.as_ref().map_err(|why| Refusal(why.clone()))?;
            carried += point.carried;
            days.push(Valuation {
                date: day,
                value: Money::from_minor(point.value, base),
                flow: Money::from_minor(point.flow, base),
            });
        }
        let first = self.values.first(cell);
        Ok(Daily {
            from_the_first: first.is_some() && first == days.first().map(|v| v.date),
            days,
            carried,
            refreshed,
        })
    }

    /// The value of this session's client on each day from `from` to
    /// `to`, worked out from the book and the prices with nothing kept.
    /// What [`Gateway::daily`] reads is held against this.
    fn daily_afresh(&self, from: u32, to: u32) -> Result<Vec<(u32, Valued)>, Refusal> {
        let cell = self.session.grant.cell;
        let moves = self.moves(cell)?;
        Ok(self
            .valuation_days(&moves, &self.told(cell), from, to)
            .into_iter()
            .map(|day| (day, self.point(&moves, day, self.worth(&moves, day))))
            .collect())
    }

    /// Whether the days and the return kept for this session's client are
    /// what the book and the prices give when worked out afresh; if not,
    /// the first thing that differs. For the simulator and for tests:
    /// no answer depends on it.
    ///
    /// # Errors
    ///
    /// What differs, in words.
    pub fn kept_values_hold(&mut self) -> Result<(), String> {
        let cell = self.session.grant.cell;
        let timing = self
            .world
            .history
            .get(&cell)
            .map_or(Timing::Close, |h| h.flows_at);
        self.refresh_values(cell, timing)
            .map_err(|Refusal(why)| why)?;
        let afresh = self.daily_afresh(0, u32::MAX).map_err(|Refusal(why)| why)?;
        let kept: Vec<(u32, Valued)> = self
            .values
            .days(cell, 0, u32::MAX)
            .map(|(day, value)| (day, value.clone()))
            .collect();
        if let Some(differs) = kept.iter().zip(&afresh).find(|(k, a)| k != a) {
            return Err(format!(
                "kept {:?} where the book and the prices give {:?}",
                differs.0, differs.1
            ));
        }
        if kept.len() != afresh.len() {
            return Err(format!(
                "{} days are kept and there are {}",
                kept.len(),
                afresh.len()
            ));
        }
        // The return kept up to each day is the return measured over
        // the days up to it, as far as they can be valued.
        let mut days = Vec::new();
        for (day, value) in &afresh {
            let Ok(point) = value else { break };
            days.push(laicai_lens::returns::Day {
                day: *day,
                value: point.value,
                flow: point.flow,
            });
            if days.len() < 2 {
                continue;
            }
            let measured = laicai_lens::returns::time_weighted(&days, timing);
            let link = self.values.link(cell, *day, timing);
            let same = match (measured, link) {
                (Ok(growth), Some(laicai_lens::chain::Link::Grown(kept))) => growth == kept,
                (Err(why), Some(laicai_lens::chain::Link::Unmeasured(kept))) => why == kept,
                _ => false,
            };
            if !same {
                return Err(format!(
                    "the return kept up to {} is {link:?}, and measured it is {measured:?}",
                    date(*day)
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(
    clippy::inconsistent_digit_grouping,
    reason = "days read best as year_month_day"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use laicai_core::{AccountId, Currency, InstrumentId};

    use super::Moves;

    /// A client with cash and a share, something of each on one day.
    fn moves() -> Moves {
        let on = |amount: i128| BTreeMap::from([(2025_06_30, amount)]);
        Moves {
            units: BTreeMap::from([(InstrumentId(1), on(10))]),
            cash: BTreeMap::from([((Currency::EUR, AccountId(7)), on(-250_000))]),
            splits: BTreeMap::new(),
            flows: BTreeMap::from([(2025_06_30, BTreeMap::from([(Currency::EUR, -250_000)]))]),
            first: Some(2025_06_30),
        }
    }

    #[test]
    fn two_bookings_that_cancel_in_cash_still_change_what_came_from_outside() {
        let before = moves();
        assert_eq!(before.parts_from(&moves()), None);
        // A dividend and a call of the same amount on that day: the cash
        // is where it was, and 2,500.00 more went to the fund.
        let mut after = moves();
        after.flows = BTreeMap::from([(2025_06_30, BTreeMap::from([(Currency::EUR, -500_000)]))]);
        assert_eq!(before.parts_from(&after), Some(2025_06_30));
        // A split, and as many units out again the same day.
        let mut split = moves();
        split.splits = BTreeMap::from([(InstrumentId(1), BTreeSet::from([2025_06_30]))]);
        assert_eq!(before.parts_from(&split), Some(2025_06_30));
        // And the plain case: the earliest day anything differs.
        let mut booked = moves();
        booked
            .units
            .entry(InstrumentId(1))
            .or_default()
            .insert(2025_03_03, 5);
        booked
            .cash
            .entry((Currency::EUR, AccountId(7)))
            .or_default()
            .insert(2025_02_01, 1);
        assert_eq!(before.parts_from(&booked), Some(2025_02_01));
    }
}
