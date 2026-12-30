//! What an office file says about its own structure, for the office itself:
//! who is behind each entity, what every portfolio leans on, and which
//! exchange rates contradict each other.
//!
//! None of it is a tool. An agent sees one client, and these are questions
//! about all of them.

use std::collections::BTreeMap;

use laicai_core::{CellId, Currency, InstrumentId, Ppb, Rate};
use laicai_lens::lean;
use laicai_lens::rates::{Given, contradicting};

use crate::gateway::{Refusal, holdings_in};
use crate::world::World;

/// The share from which an owner has to be known by name in the European
/// Union: Regulation 2024/1624, article 52, from July 2027.
pub const NOTABLE: Ppb = Ppb(250_000_000);

/// Who is behind an entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Behind {
    /// The entity.
    pub entity: CellId,
    /// Whoever holds more than half of it, or controls those who do.
    pub controlled_by: Vec<CellId>,
    /// Whoever owns [`NOTABLE`] of it or more, through whichever chains,
    /// and how much, the most first.
    pub owned_by: Vec<(CellId, Ppb)>,
    /// The part of it that nobody in the office holds directly.
    pub unknown: Ppb,
}

/// Who is behind every entity that somebody in the office owns part of.
pub fn owners(world: &World) -> Vec<Behind> {
    let mut controllers = world.estate.controllers();
    let direct = world.estate.held();
    let mut notable: BTreeMap<CellId, Vec<(CellId, Ppb)>> = BTreeMap::new();
    for owner in world.estate.owners() {
        for (entity, share) in world.estate.effective_in_all(owner) {
            if entity != owner && share >= NOTABLE {
                notable.entry(entity).or_default().push((owner, share));
            }
        }
    }
    direct
        .into_iter()
        .map(|(entity, held)| {
            let mut owned_by = notable.remove(&entity).unwrap_or_default();
            owned_by.sort_by_key(|(owner, share)| (std::cmp::Reverse(*share), *owner));
            Behind {
                entity,
                controlled_by: controllers.remove(&entity).unwrap_or_default(),
                owned_by,
                unknown: Ppb(Ppb::ONE.0 - held.0),
            }
        })
        .collect()
}

/// A fund that part of a portfolio goes through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leans {
    /// The fund.
    pub fund: InstrumentId,
    /// How much of the securities' value goes through it.
    pub share: Ppb,
    /// Whether the client holds it, or meets it only in other funds.
    pub held: bool,
    /// The day the list of what it holds is from, as `yyyymmdd`.
    pub filed: u32,
}

/// What the securities of `cell` go through on the way to their issuers,
/// the most first, by the book as the office file opens it.
///
/// # Errors
///
/// Something held cannot be valued, as in any answer about it.
pub fn leans(world: &World, cell: CellId) -> Result<Vec<Leans>, Refusal> {
    let base = world.clients.get(&cell).map_or(Currency::EUR, |c| c.base);
    let held = holdings_in(world, cell, base)?.into_iter();
    let held: Vec<(InstrumentId, i128)> = held.map(|(id, _, v)| (id, v.minor())).collect();
    let total: i128 = held.iter().map(|(_, value)| value).sum();
    if total <= 0 {
        return Ok(Vec::new());
    }
    let through = lean::through(&world.graph, &held).into_iter();
    let leans = through.map(|(fund, scaled)| Leans {
        fund,
        // Billionths of the unit, over units: billionths of the whole.
        share: Ppb(i64::try_from(scaled / total).unwrap_or(i64::MAX)),
        held: held.iter().any(|(id, value)| *id == fund && *value != 0),
        filed: world.filed_on(fund),
    });
    Ok(leans.collect())
}

/// What a rate is counted in: [`Rate::SCALE`].
const SCALE: u64 = 10_000_000_000;

/// A rate, and what the others say it should be off by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Off {
    /// From and to which currency.
    pub rate: (Currency, Currency),
    /// The currencies that the shortest chain of other rates goes through.
    pub by: Vec<Currency>,
    /// How far apart the two are, in millionths.
    pub apart: u32,
}

/// The rates of `fx` that are more than `most` millionths from what the
/// others make of them.
pub fn rates_apart(fx: &BTreeMap<(Currency, Currency), Rate>, most: u32) -> Vec<Off> {
    let mut known: Vec<Currency> = fx.keys().flat_map(|(a, b)| [*a, *b]).collect();
    known.sort_unstable();
    known.dedup();
    let at = |c: Currency| {
        known
            .binary_search(&c)
            .ok()
            .and_then(|n| u32::try_from(n).ok())
    };
    let given: Vec<((Currency, Currency), Given)> = fx
        .iter()
        .filter_map(|((from, to), rate)| {
            let scaled = u64::try_from(rate.scaled()).ok()?;
            let given = Given {
                from: at(*from)?,
                to: at(*to)?,
                scaled,
            };
            Some(((*from, *to), given))
        })
        .collect();
    let rates: Vec<Given> = given.iter().map(|(_, g)| *g).collect();
    let found = contradicting(&rates, SCALE, most).into_iter();
    let off = found.map(|c| {
        // Every rate but the last of the chain ends at one between.
        let between = c.by.iter().take(c.by.len() - 1).map(|(rate, forth)| {
            let (from, to) = given[*rate].0;
            if *forth { to } else { from }
        });
        Off {
            rate: given[c.rate].0,
            by: between.collect(),
            apart: c.apart,
        }
    });
    off.collect()
}
