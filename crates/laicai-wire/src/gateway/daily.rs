//! What a client's portfolio was worth at the close of a day.
//!
//! Nothing here is kept. The book says for any day what the client held:
//! every movement carries the day it belongs to. The prices say what
//! each security cost that day, or on the last day before it that a price
//! was given for. A day's value is the one multiplied by the other, with
//! the cash, and it comes out the same whenever it is asked for, until
//! the book or a price of that day or before is corrected.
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
use laicai_core::{CellId, Currency, InstrumentId, Money};
use laicai_gate::chart;

use super::{Gateway, Refusal, date};
use crate::world::Valuation;

/// A balance's changes, by the day each belongs to.
type ByDay = BTreeMap<u32, i128>;

/// What moved in a client's cash and securities, day by day.
#[derive(Debug, Default)]
pub(super) struct Moves {
    units: BTreeMap<InstrumentId, ByDay>,
    cash: BTreeMap<Currency, ByDay>,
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
                    .entry(currency)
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

    /// What `moves` come to at the close of `day`, each holding at the
    /// last price given for that day or one before it.
    pub(super) fn worth(&self, moves: &Moves, day: u32) -> Result<Worth, Refusal> {
        let mut worth = Worth {
            cash: 0,
            held: Vec::new(),
            oldest_price: None,
            carried: 0,
        };
        for (currency, changes) in &moves.cash {
            let held = up_to(changes, day);
            // Nothing in a currency needs no rate to be worth nothing.
            if held != 0 {
                let held = Money::from_minor(held, *currency);
                worth.cash += self.in_base(held, &format!("cash in {currency}"))?.minor();
            }
        }
        for (id, changes) in &moves.units {
            let units = up_to(changes, day);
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
        let from = from.max(first);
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

    /// The value of `cell` at the close of each day there is one for
    /// from `from` to `to`, with the money that came or went that day,
    /// and how many times a holding was valued at an earlier day's price.
    pub(super) fn daily(
        &self,
        cell: CellId,
        told: &[u32],
        from: u32,
        to: u32,
    ) -> Result<(Vec<Valuation>, usize), Refusal> {
        let moves = self.moves(cell)?;
        let base = self.base();
        let mut series = Vec::new();
        let mut carried = 0;
        for day in self.valuation_days(&moves, told, from, to) {
            let worth = self.worth(&moves, day)?;
            let mut flow = 0;
            for (currency, amount) in moves.flows.get(&day).into_iter().flatten() {
                let came = Money::from_minor(*amount, *currency);
                flow += self.in_base(came, &format!("cash in {currency}"))?.minor();
            }
            carried += worth.carried;
            series.push(Valuation {
                date: day,
                value: Money::from_minor(worth.total(), base),
                flow: Money::from_minor(flow, base),
            });
        }
        Ok((series, carried))
    }
}
