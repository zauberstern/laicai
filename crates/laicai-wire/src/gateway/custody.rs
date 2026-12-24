//! Where a client's assets are kept, and whether a bank agrees.
//!
//! A family with three banks has three statements and one fortune. The
//! book keeps each holding where it is kept, so the fortune is a sum the
//! book can show the parts of, and a bank's statement is something to
//! hold against the book line by line.

use std::collections::BTreeMap;

use laicai_book::code;
use laicai_core::{Currency, CustodianId, InstrumentId, Money, Ppb, Units, money};
use laicai_gate::chart;
use laicai_seal::claims::Fact;
use serde_json::{Value, json};

use super::{Gateway, Refusal, amount, arg_u64, percent};

/// The most lines of a statement `reconcile` reads in one call.
const MAX_LINES: usize = 5_000;

impl Gateway {
    /// The custodian an argument names: one on file, or the house.
    pub(super) fn custodian(&self, args: &Value) -> Result<CustodianId, Refusal> {
        let Some(number) = arg_u64(args, "custodian")? else {
            return Ok(CustodianId::HOUSE);
        };
        match u16::try_from(number).map(CustodianId) {
            Ok(id) if id == CustodianId::HOUSE || self.world.custodians.contains_key(&id) => Ok(id),
            _ => Err(Refusal(format!("there is no custodian {number} on file"))),
        }
    }

    fn keeper(&self, id: CustodianId) -> &str {
        self.world
            .custodians
            .get(&id)
            .map_or("not recorded", String::as_str)
    }

    /// What each custodian keeps of every instrument the client holds.
    fn kept(&self) -> BTreeMap<InstrumentId, Vec<(CustodianId, i128)>> {
        let mut kept: BTreeMap<InstrumentId, Vec<(CustodianId, i128)>> = BTreeMap::new();
        let cell = self.session.grant.cell;
        for account in self.book().accounts_between(chart::of(cell)) {
            let units = account.credit_balance();
            if account.code != code::POSITION || units == 0 {
                continue;
            }
            if let Some(instrument) = account.ledger.as_instrument() {
                kept.entry(instrument)
                    .or_default()
                    .push((chart::custodian_of(account.id), units));
            }
        }
        kept
    }

    /// Cash the client has at each custodian, by currency.
    fn cash_kept(&self) -> BTreeMap<(CustodianId, Currency), i128> {
        let cell = self.session.grant.cell;
        self.book()
            .accounts_between(chart::of(cell))
            .filter(|account| account.code == code::CASH && account.credit_balance() != 0)
            .filter_map(|account| {
                let currency = account.ledger.as_currency()?;
                Some((
                    (chart::custodian_of(account.id), currency),
                    account.credit_balance(),
                ))
            })
            .collect()
    }

    /// Net asset value, custodian by custodian. The parts add up to what
    /// `nav` says to the cent: a position's value is worked out once, for
    /// the whole holding, and shared among its keepers by units with the
    /// largest-remainder rule, so no rounding happens twice.
    ///
    /// Each custodian's largest positions are listed, five of them unless
    /// `top` says otherwise; `custodian` asks for one bank alone, and then
    /// for twenty-five. `holdings` and `held` are of everything kept
    /// there, listed or not.
    pub(super) fn custody(&mut self, args: &Value) -> Result<Value, Refusal> {
        #[derive(Default)]
        struct Kept {
            cash: i128,
            holdings: i128,
            positions: Vec<(i128, InstrumentId, i128)>,
        }
        let only = match args.get("custodian") {
            None | Some(Value::Null) => None,
            Some(_) => Some(self.custodian(args)?),
        };
        let (top, skip) = super::page(args, if only.is_some() { 25 } else { 5 })?;
        let base = self.base();
        let mut by_keeper: BTreeMap<CustodianId, Kept> = BTreeMap::new();
        for ((keeper, currency), balance) in self.cash_kept() {
            let held = Money::from_minor(balance, currency);
            by_keeper.entry(keeper).or_default().cash +=
                self.in_base(held, &format!("cash in {currency}"))?.minor();
        }
        let kept = self.kept();
        for (instrument, _, value) in self.holdings()? {
            let inst = &self.world.instruments[&instrument];
            let keepers = &kept[&instrument];
            let weights: Option<Vec<i64>> = keepers
                .iter()
                .map(|(_, units)| i64::try_from(*units).ok())
                .collect();
            let shares = weights
                .and_then(|weights| money::allocate(value.minor(), &weights))
                .ok_or_else(|| Refusal(format!("{} is too large to share out", inst.name)))?;
            for ((keeper, units), share) in keepers.iter().zip(shares) {
                let place = by_keeper.entry(*keeper).or_default();
                place.holdings += share;
                place.positions.push((share, instrument, *units));
            }
        }
        let total: i128 = by_keeper.values().map(|k| k.cash + k.holdings).sum();
        let mut custodians = Vec::new();
        for (keeper, mut k) in by_keeper {
            if only.is_some_and(|one| one != keeper) {
                continue;
            }
            k.positions
                .sort_by_key(|(value, id, _)| (core::cmp::Reverse(value.abs()), *id));
            let held = k.positions.len();
            self.session
                .facts
                .extend(i64::try_from(held).map(Fact::from));
            let mut positions = Vec::new();
            for (value, instrument, units) in k.positions.into_iter().skip(skip).take(top) {
                let inst = &self.world.instruments[&instrument];
                let value = Money::from_minor(value, base);
                self.session
                    .facts
                    .extend([Fact::from(Units(units)), Fact::from(value)]);
                positions.push(json!({
                    "isin": inst.isin, "name": inst.name,
                    "units": Units(units).to_string(), "value": amount(value),
                }));
            }
            let figures =
                [k.cash, k.holdings, k.cash + k.holdings].map(|m| Money::from_minor(m, base));
            self.session.facts.extend(figures.map(Fact::from));
            let mut row = json!({
                "custodian": keeper.0, "name": self.keeper(keeper),
                "cash": amount(figures[0]), "holdings": amount(figures[1]),
                "total": amount(figures[2]), "held": held, "positions": positions,
            });
            if total > 0
                && let Some(share) = (k.cash + k.holdings)
                    .checked_mul(i128::from(Ppb::ONE.0))
                    .map(|scaled| money::div_round(scaled, total, money::Rounding::HalfEven))
                    .and_then(|ppb| i64::try_from(ppb).ok())
            {
                self.session.facts.insert(Fact::from(Ppb(share)));
                row["share_percent"] = json!(percent(Ppb(share)));
            }
            custodians.push(row);
        }
        let total = Money::from_minor(total, base);
        self.session.facts.insert(Fact::from(total));
        Ok(json!({
            "total": amount(total), "currency": base.code(),
            "custodians": custodians, "as_of": self.book().clock(),
        }))
    }

    /// Holds a custodian's statement against the book and lists every line
    /// on which they differ. It changes nothing: a break is for a person to
    /// explain, and the explanation, when it is a booking, goes through the
    /// gate like any other.
    pub(super) fn reconcile(&mut self, args: &Value) -> Result<Value, Refusal> {
        if args.get("document").is_some() {
            return self.reconcile_file(args);
        }
        let keeper = self.custodian(args)?;
        let mut breaks = Vec::new();
        let agreed =
            self.positions_against(keeper, lines(args, "positions")?, false, &mut breaks)?
                + self.cash_against(keeper, lines(args, "cash")?, false, &mut breaks)?;
        Ok(json!({
            "custodian": keeper.0, "name": self.keeper(keeper),
            "agreed": agreed, "clean": breaks.is_empty(), "breaks": breaks,
            "as_of": self.book().clock(),
        }))
    }

    /// A bank's own file against the book: its holdings, or its cash in
    /// the currencies it states. A file says nothing about what it does
    /// not cover, so cash is not a break for a statement of holdings, and
    /// dollars are not one for a statement of the euro account.
    ///
    /// The file is someone else's text. The answer says on which lines
    /// the book differs and what the book has there, and none of the
    /// file's own figures: those are for the person who opens it, and for
    /// the gate when a movement is proposed.
    fn reconcile_file(&mut self, args: &Value) -> Result<Value, Refusal> {
        let (statement, file) = self.statement_from(args)?;
        let keeper = self.custodian(&statement)?;
        let mut breaks = Vec::new();
        let agreed = if file.kind == crate::bank::Kind::Holdings {
            self.positions_against(keeper, lines(&statement, "positions")?, true, &mut breaks)?
        } else {
            self.cash_against(keeper, lines(&statement, "cash")?, true, &mut breaks)?
        };
        self.session.dates.insert(file.date);
        Ok(json!({
            "custodian": keeper.0, "name": self.keeper(keeper),
            "kind": file.kind.name(), "dated": super::date(file.date),
            "agreed": agreed, "clean": breaks.is_empty(), "breaks": breaks,
            "as_of": self.book().clock(),
        }))
    }

    /// The statement's positions against the book's at `keeper`: how many
    /// agree, with a break pushed for each that does not. A holding only
    /// one side has is a difference from nothing.
    fn positions_against(
        &mut self,
        keeper: CustodianId,
        statement: &[Value],
        sealed: bool,
        breaks: &mut Vec<Value>,
    ) -> Result<u64, Refusal> {
        let kept = self.kept();
        let mut book: BTreeMap<InstrumentId, i128> = BTreeMap::new();
        let mut held: BTreeMap<&str, InstrumentId> = BTreeMap::new();
        for (instrument, keepers) in &kept {
            if let Some(inst) = self.world.instruments.get(instrument) {
                held.insert(inst.isin.as_str(), *instrument);
            }
            let units: i128 = keepers
                .iter()
                .filter(|(k, _)| *k == keeper)
                .map(|(_, u)| u)
                .sum();
            if units != 0 {
                book.insert(*instrument, units);
            }
        }
        let mut stated: BTreeMap<InstrumentId, i128> = BTreeMap::new();
        for line in statement {
            let isin = text(line, "isin")?;
            // The ISIN comes back in the answer, so it has to look like one.
            if isin.len() != 12
                || !isin
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            {
                return Err(Refusal(
                    "an ISIN is twelve capital letters and digits".into(),
                ));
            }
            let units = Units::parse(text(line, "units")?)
                .map_err(|e| Refusal(format!("units of {isin}: {e}")))?;
            // Nearly every line is something the client holds, so look there
            // before searching everything the office knows.
            let known = held
                .get(isin)
                .copied()
                .or_else(|| self.world.by_isin(isin).map(|(id, _)| id));
            let Some(instrument) = known else {
                if sealed {
                    breaks.push(json!({ "kind": "unknown_instrument" }));
                    continue;
                }
                breaks.push(json!({
                    "kind": "unknown_instrument", "isin": isin, "statement": units.to_string(),
                }));
                continue;
            };
            if stated.insert(instrument, units.0).is_some() {
                return Err(Refusal(format!("{isin} is on the statement twice")));
            }
            book.entry(instrument).or_insert(0);
        }
        let mut agreed = 0;
        for (instrument, in_book) in book {
            let on_statement = stated.get(&instrument).copied().unwrap_or(0);
            if in_book == on_statement {
                agreed += 1;
                continue;
            }
            let inst = &self.world.instruments[&instrument];
            let apart = on_statement.checked_sub(in_book).ok_or_else(beyond)?;
            let figures = [in_book, on_statement, apart].map(Units);
            if sealed {
                self.session.facts.insert(Fact::from(figures[0]));
                breaks.push(json!({
                    "kind": "position", "isin": inst.isin, "name": inst.name,
                    "book": figures[0].to_string(),
                }));
                continue;
            }
            self.session.facts.extend(figures.map(Fact::from));
            breaks.push(json!({
                "kind": "position", "isin": inst.isin, "name": inst.name,
                "book": figures[0].to_string(), "statement": figures[1].to_string(),
                "difference": figures[2].to_string(),
            }));
        }
        Ok(agreed)
    }

    /// [`Self::positions_against`], for cash balances by currency.
    fn cash_against(
        &mut self,
        keeper: CustodianId,
        statement: &[Value],
        of_a_file: bool,
        breaks: &mut Vec<Value>,
    ) -> Result<u64, Refusal> {
        let mut book: BTreeMap<Currency, i128> = self
            .cash_kept()
            .into_iter()
            .filter_map(|((k, currency), balance)| (k == keeper).then_some((currency, balance)))
            .collect();
        let mut stated: BTreeMap<Currency, i128> = BTreeMap::new();
        for line in statement {
            let code = text(line, "currency")?;
            let currency = Currency::from_code(code).ok_or_else(|| {
                Refusal("cash is in a currency laicai knows, by its three letters".into())
            })?;
            let balance = Money::parse(text(line, "amount")?, currency)
                .map_err(|e| Refusal(format!("cash in {currency}: {e}")))?;
            if stated.insert(currency, balance.minor()).is_some() {
                return Err(Refusal(format!("{currency} is on the statement twice")));
            }
            book.entry(currency).or_insert(0);
        }
        let mut agreed = 0;
        for (currency, in_book) in book {
            if of_a_file && !stated.contains_key(&currency) {
                continue;
            }
            let on_statement = stated.get(&currency).copied().unwrap_or(0);
            if in_book == on_statement {
                agreed += 1;
                continue;
            }
            let apart = on_statement.checked_sub(in_book).ok_or_else(beyond)?;
            let figures =
                [in_book, on_statement, apart].map(|minor| Money::from_minor(minor, currency));
            if of_a_file {
                // A file's: see `reconcile_file`.
                self.session.facts.insert(Fact::from(figures[0]));
                breaks.push(json!({
                    "kind": "cash", "currency": currency.code(), "book": amount(figures[0]),
                }));
                continue;
            }
            self.session.facts.extend(figures.map(Fact::from));
            breaks.push(json!({
                "kind": "cash", "currency": currency.code(),
                "book": amount(figures[0]), "statement": amount(figures[1]),
                "difference": amount(figures[2]),
            }));
        }
        Ok(agreed)
    }
}

fn beyond() -> Refusal {
    Refusal("a figure on the statement is too large to compare".into())
}

/// The list under `key`, which may be absent.
fn lines<'a>(args: &'a Value, key: &str) -> Result<&'a [Value], Refusal> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(list)) if list.len() <= MAX_LINES => Ok(list),
        Some(Value::Array(_)) => Err(Refusal(format!(
            "`{key}` has more than {MAX_LINES} lines; reconcile the statement in parts"
        ))),
        Some(_) => Err(Refusal(format!("`{key}` must be a list"))),
    }
}

fn text<'a>(line: &'a Value, key: &str) -> Result<&'a str, Refusal> {
    line.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| Refusal(format!("every line needs `{key}` as a string")))
}
