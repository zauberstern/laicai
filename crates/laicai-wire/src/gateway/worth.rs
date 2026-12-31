//! What a client has and what it is worth: `nav` and `exposure`.

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::{Account, code};
use laicai_core::{CellId, Currency, InstrumentId, Money, Ppb, Rounding, Units};
use laicai_gate::chart;
use laicai_lens::{ChangeSet, CostModel, Graph};
use laicai_seal::claims::Fact;
use serde_json::{Value, json};

use super::say::{amount, arg_u64, date, page, parse_date, percent, strategy_name};
use super::served::When;
use super::{Gateway, LOOK_THROUGH, Refusal, analysis};
use crate::world::World;

impl Gateway {
    pub(super) fn base(&self) -> Currency {
        self.world
            .clients
            .get(&self.session.grant.cell)
            .map_or(Currency::EUR, |c| c.base)
    }

    /// `m` in this session's reporting currency. A currency with no rate on
    /// file is a refusal: a position silently valued at zero is a wrong
    /// figure with a receipt.
    pub(super) fn in_base(&self, m: Money, of: &str) -> Result<Money, Refusal> {
        in_currency(&self.world, self.base(), m, of)
    }

    /// What `units` of a security called `name` are worth at `price`, in
    /// this session's reporting currency.
    pub(super) fn valued(&self, name: &str, units: i128, price: Money) -> Result<Money, Refusal> {
        valued_in(&self.world, self.base(), name, units, price)
    }

    pub(super) fn holdings(&self) -> Result<Vec<(InstrumentId, i128, Money)>, Refusal> {
        self.holdings_of(self.session.grant.cell)
    }

    /// What `cell` holds: instrument, units, and value in this session's
    /// reporting currency.
    pub(super) fn holdings_of(
        &self,
        cell: CellId,
    ) -> Result<Vec<(InstrumentId, i128, Money)>, Refusal> {
        holdings_in(&self.world, cell, self.base())
    }

    /// Cash in every currency the client holds, not only the one they
    /// report in, as the book has it now.
    fn cash_now(&self) -> Result<i128, Refusal> {
        let cell = self.session.grant.cell;
        self.cash_among(self.book().accounts_between(chart::of(cell)))
    }

    /// The cash in `accounts`, in this session's reporting currency.
    pub(super) fn cash_among<'a>(
        &self,
        accounts: impl Iterator<Item = &'a Account>,
    ) -> Result<i128, Refusal> {
        let mut cash = 0;
        for account in accounts {
            // Nothing in a currency needs no rate to be worth nothing.
            if account.code != code::CASH || account.credit_balance() == 0 {
                continue;
            }
            let Some(currency) = account.ledger.as_currency() else {
                continue;
            };
            let held = Money::from_minor(account.credit_balance(), currency);
            let held = self.in_base(held, &format!("cash in {currency}"))?;
            cash = i128::checked_add(cash, held.minor()).ok_or_else(too_large)?;
        }
        Ok(cash)
    }

    pub(super) fn nav(&mut self, args: &Value) -> Result<Value, Refusal> {
        let (top, skip) = page(args, 25)?;
        let base = self.base();
        // Either what the book and the prices say now, or what they say
        // of the close of one day.
        let on = match args.get("on") {
            None | Some(Value::Null) => None,
            Some(day) => Some(
                day.as_str()
                    .and_then(parse_date)
                    .ok_or_else(|| Refusal("`on` must be a date, yyyy-mm-dd".into()))?,
            ),
        };
        let (cash, mut held, oldest_price) = match on {
            None => (self.cash_now()?, self.holdings()?, None),
            Some(day) => {
                let moves = self.moves(self.session.grant.cell)?;
                let worth = self.worth(&moves, day)?;
                (worth.cash, worth.held, worth.oldest_price)
            }
        };
        // The largest first, so that a short answer is the part that
        // matters, and in the same order every time it is asked.
        held.sort_by_key(|(id, _, value)| (core::cmp::Reverse(value.minor().abs()), *id));
        let holdings: i128 = held.iter().map(|(_, _, value)| value.minor()).sum();
        let count = held.len();
        let when = on.map_or(When::Now, When::Day);
        let mut positions = Vec::new();
        for (id, units, value) in held.into_iter().skip(skip).take(top) {
            let inst = &self.world.instruments[&id];
            let figures = [Fact::from(Units(units)), Fact::from(value)];
            self.session.facts.dated(when, figures);
            positions.push(json!({
                "isin": inst.isin, "name": inst.name,
                "units": Units(units).to_string(), "value": amount(value),
            }));
        }
        let figures = [cash, holdings, cash + holdings].map(|m| Money::from_minor(m, base));
        self.session.facts.dated(when, figures.map(Fact::from));
        self.session
            .facts
            .extend(i64::try_from(count).map(Fact::from));
        let mut out = json!({
            "nav": amount(figures[2]), "cash": amount(figures[0]),
            "holdings": amount(figures[1]), "currency": base.code(),
            "held": count, "positions": positions, "as_of": self.book().clock(),
        });
        if let Some(day) = on {
            self.session.dates.insert(day);
            self.session.facts.valued(day);
            out["on"] = json!(date(day));
            if let Some(priced) = oldest_price {
                self.session.dates.insert(priced);
                out["oldest_price"] = json!(date(priced));
            }
        }
        Ok(out)
    }

    /// Names in `out` the funds that hold each other behind `held`, ring by
    /// ring, if there are any: what is said of them is a solution and not a
    /// sum, and a person who adds the filings up will not arrive at it.
    pub(super) fn say_rings(&self, out: &mut Value, held: BTreeSet<InstrumentId>) {
        let held: Vec<InstrumentId> = held.into_iter().collect();
        let rings = self.world.graph.rings_behind(&held);
        if !rings.is_empty() {
            out["funds_holding_each_other"] = rings
                .iter()
                .map(|ring| json!(self.world.names(ring)))
                .collect();
        }
    }

    /// Brings every exposure kept forward to what funds hold now. `before`
    /// is what they held.
    pub(super) fn compositions_changed(&mut self, before: &Graph) {
        if self.applied.is_empty() {
            return;
        }
        let change = ChangeSet {
            holdings: Vec::new(),
            graph: Some(self.world.graph.clone()),
            definition: LOOK_THROUGH,
        };
        self.exposures
            .refresh(before, &change, CostModel::default());
    }

    pub(super) fn exposure(&mut self, args: &Value) -> Result<Value, Refusal> {
        let top = usize::try_from(arg_u64(args, "top")?.unwrap_or(10).clamp(1, 50)).unwrap_or(10);
        let limit = i64::try_from(arg_u64(args, "limit_percent")?.unwrap_or(10).clamp(1, 100))
            .unwrap_or(10);
        let cell = self.session.grant.cell;
        let now: BTreeMap<InstrumentId, i128> = self
            .holdings()?
            .into_iter()
            .map(|(i, _, v)| (i, v.minor()))
            .collect();
        let applied = self.applied.get(&cell).cloned().unwrap_or_default();
        let mut deltas = Vec::new();
        for id in now.keys().chain(applied.keys()).collect::<BTreeSet<_>>() {
            let d = now.get(id).copied().unwrap_or(0) - applied.get(id).copied().unwrap_or(0);
            if d != 0 {
                deltas.push((cell, *id, d));
            }
        }
        let change = ChangeSet {
            holdings: deltas,
            graph: None,
            definition: LOOK_THROUGH,
        };
        let refresh = self
            .exposures
            .refresh(&self.world.graph, &change, CostModel::default());
        let held = now.keys().copied().collect();
        self.applied.insert(cell, now);
        let base = self.base();
        let rows = self.exposures.top(cell, top + 1);
        // The whole is rounded once. Rounding each issuer and adding them
        // up drifts from it by the cents a fund's look-through splits.
        let total = laicai_lens::view::to_minor(
            self.exposures
                .cell(cell)
                .map_or(0, |m| m.values().copied().sum()),
        );
        let share = |v: i128| analysis::share(v, total);
        let unmapped = self
            .exposures
            .cell(cell)
            .and_then(|m| m.get(&laicai_core::IssuerId::UNMAPPED))
            .map_or(0, |v| laicai_lens::view::to_minor(*v));
        let mut issuers = Vec::new();
        for (issuer, v) in rows {
            if issuer == laicai_core::IssuerId::UNMAPPED {
                continue;
            }
            if issuers.len() == top {
                break;
            }
            let value = Money::from_minor(v, base);
            let facts = &mut self.session.facts;
            facts.dated(When::Now, [Fact::from(value)]);
            facts.insert(Fact::from(share(v)));
            issuers.push(json!({
                "issuer": self.world.issuers.get(&issuer).cloned().unwrap_or_else(|| issuer.to_string()),
                "value": amount(value), "share_percent": percent(share(v)),
            }));
        }
        let breaches: Vec<Value> = self
            .exposures
            .concentration_breaches(cell, Ppb::percent(limit))
            .into_iter()
            .map(|(issuer, s)| {
                // One may stand further down than `top` reaches.
                self.session.facts.insert(Fact::from(s));
                json!({
                    "issuer": self.world.issuers.get(&issuer).cloned().unwrap_or_else(|| issuer.to_string()),
                    "share_percent": percent(s),
                })
            })
            .collect();
        let [total_money, unmapped] = [total, unmapped].map(|m| Money::from_minor(m, base));
        let facts = &mut self.session.facts;
        facts.dated(When::Now, [total_money, unmapped].map(Fact::from));
        facts.insert(Fact::from(Ppb::percent(limit)));
        let mut out = json!({
            "total": amount(total_money), "currency": base.code(), "issuers": issuers,
            "breaches": breaches, "limit_percent": limit, "unmapped": amount(unmapped),
            "refresh": strategy_name(refresh.strategy),
        });
        self.say_rings(&mut out, held);
        Ok(out)
    }
}

/// `m` in `base`, by the rates on file.
fn in_currency(world: &World, base: Currency, m: Money, of: &str) -> Result<Money, Refusal> {
    if m.currency() == base {
        return Ok(m);
    }
    let rate = world.fx.get(&(m.currency(), base)).ok_or_else(|| {
        Refusal(format!(
            "there is no exchange rate from {} to {base} on file, so {of} cannot be valued",
            m.currency()
        ))
    })?;
    m.convert(*rate, base, Rounding::HalfEven)
        .map_err(|_| Refusal(format!("{of} is too large to value")))
}

/// What `units` of a security called `name` are worth in `base` at `price`.
fn valued_in(
    world: &World,
    base: Currency,
    name: &str,
    units: i128,
    price: Money,
) -> Result<Money, Refusal> {
    let value = units
        .checked_mul(price.minor())
        .map(|v| laicai_core::money::div_round(v, Units::ONE.0, Rounding::HalfEven))
        .ok_or_else(|| Refusal(format!("{name} is too large to value")))?;
    let value = in_currency(
        world,
        base,
        Money::from_minor(value, price.currency()),
        name,
    )?;
    if value.minor().unsigned_abs() > laicai_lens::view::MAX_HOLDING.unsigned_abs() {
        return Err(Refusal(format!("{name} is too large to value")));
    }
    Ok(value)
}

/// Nobody has as much as this, and an agent can ask about it all the same.
pub(super) fn too_large() -> Refusal {
    Refusal("these amounts are too large to add up".into())
}

/// What `cell` holds by the book of `world`: instrument, units, and value
/// in `base`.
pub(crate) fn holdings_in(
    world: &World,
    cell: CellId,
    base: Currency,
) -> Result<Vec<(InstrumentId, i128, Money)>, Refusal> {
    // The cell's own accounts, and not every instrument the office
    // knows: a client holds dozens of thousands.
    holdings_among(
        world,
        world.book.memory().accounts_between(chart::of(cell)),
        base,
    )
}

/// The holdings in `accounts`: instrument, units, and value in `base`.
pub(super) fn holdings_among<'a>(
    world: &World,
    accounts: impl Iterator<Item = &'a Account>,
    base: Currency,
) -> Result<Vec<(InstrumentId, i128, Money)>, Refusal> {
    // One instrument kept at two custodians is one holding here, valued
    // once.
    let mut units_of: BTreeMap<InstrumentId, i128> = BTreeMap::new();
    for account in accounts {
        if account.code == code::POSITION
            && let Some(id) = account.ledger.as_instrument()
        {
            let units = units_of.entry(id).or_default();
            *units = i128::checked_add(*units, account.credit_balance()).ok_or_else(too_large)?;
        }
    }
    let mut held = Vec::new();
    for (id, units) in units_of {
        let Some(inst) = world.instruments.get(&id) else {
            continue;
        };
        if units == 0 {
            continue;
        }
        let value = valued_in(world, base, &inst.name, units, inst.price)?;
        held.push((id, units, value));
    }
    Ok(held)
}
