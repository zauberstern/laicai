//! A client: what they opened with, what they promised, and how their book is opened.

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::{Book, Command, Ledger, Transfer, code};
use laicai_core::{
    CellId, Currency, CustodianId, InstrumentId, IssuerId, Money, Ppb, TransferId, Units,
};
use laicai_gate::chart;
use laicai_lens::mandate::Rule;
use laicai_lens::returns::Timing;
use serde_json::Value;

use super::part::{Part, Read, currency, issuer_set, wrong};
use super::statement;
use crate::world::{Client, CurrencyHedge, Guideline, History, Mark, Valuation, World};

pub(super) fn read_client(
    value: &Value,
    at: String,
    world: &mut World,
    opening: &mut Opening,
    stakes: &mut BTreeMap<CellId, Vec<(CellId, Ppb)>>,
) -> Read<()> {
    let part = Part::of(
        value,
        at,
        &[
            "cell",
            "name",
            "base",
            "sensitive",
            "cash",
            "holdings",
            "hedges",
            "guidelines",
            "valuations",
            "owns",
            "custody",
            "commitments",
            "transactions",
            "documents",
        ],
    )?;
    let cell = CellId(part.id("cell")?);
    let base = part.currency("base")?;
    let mut sensitive = Vec::new();
    for (at, value) in part.list("sensitive")? {
        match value.as_str() {
            // An empty string is in every answer; registering one would
            // withhold them all.
            Some(s) if !s.is_empty() => sensitive.push(s.to_owned()),
            _ => return wrong(&at, "expected a string that is not empty"),
        }
    }
    let client = Client {
        name: part.text("name")?.to_owned(),
        sensitive,
        base,
    };
    if world.clients.insert(cell, client).is_some() {
        return wrong(&part.path("cell"), "this cell is used twice");
    }

    open_book(&part, cell, world, opening)?;
    for (at, value) in part.list("custody")? {
        let entry = Part::of(value, at, &["at", "account", "cash", "holdings"])?;
        match entry.fields.get("account") {
            None => {}
            Some(Value::String(account)) if !account.trim().is_empty() => {
                let whose = (cell, CustodianId(entry.small_id("at")?));
                if world
                    .accounts
                    .insert(account.trim().to_owned(), whose)
                    .is_some()
                {
                    return wrong(&entry.path("account"), "this account is named twice");
                }
            }
            Some(_) => {
                return wrong(
                    &entry.path("account"),
                    "expected the account as the bank's files name it",
                );
            }
        }
    }
    for (at, value) in part.list("commitments")? {
        open_commitment(value, at, cell, world, opening)?;
    }
    statement::transactions(&part, cell, base, world, opening)?;
    statement::documents(&part, cell, world)?;

    let mut hedges = Vec::new();
    for (at, value) in part.list("hedges")? {
        let hedge = Part::of(value, at, &["sold", "bought", "notional"])?;
        hedge.currency("sold")?;
        hedge.currency("bought")?;
        hedges.push(CurrencyHedge {
            sold: hedge.text("sold")?.to_owned(),
            bought: hedge.text("bought")?.to_owned(),
            notional: hedge.money("notional", base)?,
        });
    }
    if !hedges.is_empty() {
        world.hedges.insert(cell, hedges);
    }

    let mut mandate = Vec::new();
    for (at, value) in part.list("guidelines")? {
        mandate.push(read_guideline(value, at, &world.issuers)?);
    }
    if !mandate.is_empty() {
        world.mandates.insert(cell, mandate);
    }

    if let Some(value) = part.fields.get("valuations") {
        world
            .history
            .insert(cell, read_history(value, part.path("valuations"), base)?);
    }

    let mut owned = Vec::new();
    for (at, value) in part.list("owns")? {
        let stake = Part::of(value, at, &["cell", "share"])?;
        owned.push((CellId(stake.id("cell")?), stake.share("share")?));
    }
    if !owned.is_empty() {
        stakes.insert(cell, owned);
    }
    Ok(())
}

fn read_guideline(
    value: &Value,
    at: String,
    issuers: &BTreeMap<IssuerId, String>,
) -> Read<Guideline> {
    const RULES: [&str; 5] = [
        "each_issuer_at_most",
        "together_at_most",
        "together_at_least",
        "never",
        "unplaced_at_most",
    ];
    let part = Part::of(value, at, &[&["name", "issuers"][..], &RULES[..]].concat())?;
    let named: Vec<&str> = RULES.into_iter().filter(|rule| part.has(rule)).collect();
    let [kind] = named[..] else {
        return wrong(&part.at, "a guideline states exactly one rule");
    };
    let rule = match kind {
        "each_issuer_at_most" => Rule::EachIssuerAtMost(part.share(kind)?),
        "unplaced_at_most" => Rule::UnplacedAtMost(part.share(kind)?),
        "together_at_most" => {
            Rule::TogetherAtMost(issuer_set(&part, "issuers", issuers)?, part.share(kind)?)
        }
        "together_at_least" => {
            Rule::TogetherAtLeast(issuer_set(&part, "issuers", issuers)?, part.share(kind)?)
        }
        _ => Rule::Never(issuer_set(&part, "never", issuers)?),
    };
    if part.has("issuers") && !kind.starts_with("together") {
        return wrong(
            &part.path("issuers"),
            "only a `together` rule takes a list of issuers",
        );
    }
    Ok(Guideline {
        name: part.text("name")?.to_owned(),
        rule,
    })
}

fn read_history(value: &Value, at: String, base: Currency) -> Read<History> {
    // `known` was a series of values handed in. Each day is now valued
    // from the book and the prices of that day, and a second figure for
    // the same day would be one too many.
    if value.get("known").is_some() {
        return wrong(
            &format!("{at}.known"),
            "values are no longer handed in: each day is valued from the book and the prices given for it. Give dated `prices` with the instruments, and what the client was told as `reported`",
        );
    }
    let part = Part::of(value, at, &["flows_at", "reported"])?;
    let mut reported: Vec<Valuation> = Vec::new();
    for (at, value) in part.list("reported")? {
        let close = Part::of(value, at, &["date", "value", "flow"])?;
        let date = close.date("date")?;
        if reported.last().is_some_and(|before| before.date >= date) {
            return wrong(
                &close.path("date"),
                "valuations run oldest first, one a day",
            );
        }
        reported.push(Valuation {
            date,
            value: close.money("value", base)?,
            flow: Money::parse(close.text_or("flow", "0")?, base)
                .or_else(|e| wrong(&close.path("flow"), e))?,
        });
    }
    let flows_at = match part.text("flows_at")? {
        "open" => Timing::Open,
        "close" => Timing::Close,
        _ => return wrong(&part.path("flows_at"), "expected `open` or `close`"),
    };
    Ok(History { reported, flows_at })
}

/// The book as it is opened, and the commands that opened it.
pub(super) struct Opening {
    pub(super) book: Book,
    pub(super) commands: Vec<Command>,
    pub(super) next: u128,
    pub(super) as_of: u32,
    /// See [`World::unfunded`].
    pub(super) unfunded: Vec<String>,
}

impl Opening {
    pub(super) fn run(&mut self, command: Command, at: &str) -> Read<()> {
        let reply = self.book.execute(&command);
        if !reply.account_errors.is_empty() || !reply.transfer_errors.is_empty() {
            return wrong(
                at,
                format!(
                    "the book refused this: {:?} {:?}",
                    reply.account_errors, reply.transfer_errors
                ),
            );
        }
        self.commands.push(command);
        Ok(())
    }

    pub(super) fn transfer(
        &mut self,
        debit: laicai_core::AccountId,
        credit: laicai_core::AccountId,
        amount: i128,
        ledger: Ledger,
        at: &str,
    ) -> Read<()> {
        self.transfer_on(self.as_of, debit, credit, amount, ledger, at)
    }

    /// [`Self::transfer`], for something that happened before the opening
    /// day and is booked with its own date.
    pub(super) fn transfer_on(
        &mut self,
        effective: u32,
        debit: laicai_core::AccountId,
        credit: laicai_core::AccountId,
        amount: i128,
        ledger: Ledger,
        at: &str,
    ) -> Read<()> {
        let Ok(amount) = u128::try_from(amount) else {
            return wrong(at, "an opening amount is not negative");
        };
        if amount == 0 {
            return Ok(());
        }
        let id = TransferId(self.next);
        self.next += 1;
        let now = self.book.clock();
        self.run(
            Command::CreateTransfers {
                now,
                transfers: vec![Transfer::new(id, debit, credit, amount, ledger, effective)],
            },
            at,
        )
    }
}

/// Books a client's promise to a private holding and its history so far. What
/// was called and distributed before the opening day is not in the opening
/// cash, so it is booked against capital, on its own dates, which the rate of
/// return needs.
fn open_commitment(
    value: &Value,
    at: String,
    cell: CellId,
    world: &mut World,
    opening: &mut Opening,
) -> Read<()> {
    let part = Part::of(
        value,
        at,
        &["to", "committed", "called", "distributed", "valued"],
    )?;
    let fund = InstrumentId(part.id("to")?);
    let Some(currency) = world.private.get(&fund).map(|holding| holding.currency) else {
        return wrong(&part.path("to"), "not a private holding in this file");
    };
    let money = Ledger::currency(currency);
    let of = |code| chart::account(cell, money, code, fund.0);
    if opening.book.account(of(code::UNFUNDED)).is_some() {
        return wrong(
            &part.path("to"),
            "this client has a commitment to it already",
        );
    }
    let now = opening.book.clock();
    let mut accounts = chart::commitment(cell, currency, fund);
    if opening.book.account(chart::cash(cell, currency)).is_none() {
        accounts.extend(chart::open(cell, currency, &[]));
    }
    opening.run(Command::CreateAccounts { now, accounts }, &part.at)?;

    let committed = part.money("committed", currency)?;
    if committed.minor() <= 0 {
        return wrong(&part.path("committed"), "a commitment is more than nothing");
    }
    let capital = chart::account(cell, money, code::CAPITAL, 0);
    opening.transfer(
        of(code::COMMITTED),
        of(code::UNFUNDED),
        committed.minor(),
        money,
        &part.path("committed"),
    )?;
    for (date, amount, recallable, at) in read_history_of(&part, currency)? {
        if amount.minor() <= 0 {
            return wrong(&at, "an amount is more than nothing");
        }
        if date > opening.as_of {
            return wrong(
                &at,
                "after the day the office opens; propose it as a booking",
            );
        }
        // A call is cash in and promise used; a distribution is cash out
        // and, where recallable, promise restored.
        let legs = match recallable {
            None => [
                (capital, of(code::PAID_IN), amount),
                (of(code::UNFUNDED), of(code::DRAWN), amount),
            ],
            Some(recallable) => [
                (of(code::DISTRIBUTED), capital, amount),
                (of(code::DRAWN), of(code::UNFUNDED), recallable),
            ],
        };
        for (debit, credit, moved) in legs {
            opening.transfer_on(date, debit, credit, moved.minor(), money, &at)?;
        }
    }

    let marks = read_marks(&part, currency)?;
    if !marks.is_empty() {
        world.marks.insert((cell, fund), marks);
    }
    Ok(())
}

/// A call or a distribution as the file gives it: its day, its amount,
/// what of a distribution is recallable, and its place in the file.
type Dated = (u32, Money, Option<Money>, String);

/// Calls (no third part) and distributions (with what of them is recallable),
/// in the order they happened, so that what can be recalled is back on the
/// promise before the next call draws on it.
fn read_history_of(part: &Part<'_>, currency: Currency) -> Read<Vec<Dated>> {
    let mut events = Vec::new();
    for (at, value) in part.list("called")? {
        let drawn = Part::of(value, at, &["date", "amount"])?;
        let amount = drawn.money("amount", currency)?;
        events.push((drawn.date("date")?, amount, None, drawn.at));
    }
    for (at, value) in part.list("distributed")? {
        let paid = Part::of(value, at, &["date", "amount", "recallable"])?;
        let recallable = match paid.fields.get("recallable") {
            None => Money::zero(currency),
            Some(_) => paid.money("recallable", currency)?,
        };
        let amount = paid.money("amount", currency)?;
        if recallable.minor() < 0 || recallable.minor() > amount.minor() {
            return wrong(
                &paid.path("recallable"),
                "between nothing and the amount paid",
            );
        }
        events.push((paid.date("date")?, amount, Some(recallable), paid.at));
    }
    events.sort_by_key(|(date, ..)| *date);
    Ok(events)
}

/// What the stake was said to be worth, one figure a day, oldest first.
fn read_marks(part: &Part<'_>, currency: Currency) -> Read<Vec<Mark>> {
    let mut marks = Vec::new();
    for (at, value) in part.list("valued")? {
        let mark = Part::of(value, at, &["date", "value"])?;
        let value = mark.money("value", currency)?;
        if value.is_negative() {
            return wrong(
                &mark.path("value"),
                "a holding is not worth less than nothing",
            );
        }
        marks.push(Mark {
            date: mark.date("date")?,
            value,
        });
    }
    if marks.windows(2).any(|pair| pair[0].date >= pair[1].date) {
        return wrong(&part.path("valued"), "one figure a day, oldest first");
    }
    Ok(marks)
}

/// What a client has in one place: at one custodian, or in the house.
struct Place {
    pub(super) custodian: CustodianId,
    pub(super) at: String,
    pub(super) cash: BTreeMap<Currency, Money>,
    pub(super) lines: Vec<Holding>,
}

struct Holding {
    pub(super) at: String,
    pub(super) instrument: InstrumentId,
    pub(super) currency: Currency,
    pub(super) units: Units,
    pub(super) cost: Money,
}

/// Reads the `cash` and `holdings` of `part`, which is a client or one of
/// the client's custody entries.
fn read_place(part: &Part<'_>, custodian: CustodianId, world: &World) -> Read<Place> {
    let mut cash = BTreeMap::new();
    if let Some(value) = part.fields.get("cash") {
        let Value::Object(balances) = value else {
            return wrong(
                &part.path("cash"),
                "expected an object of currency and amount",
            );
        };
        for (code, amount) in balances {
            let at = format!("{}.{code}", part.path("cash"));
            let currency = currency(code, &at)?;
            let Some(amount) = amount.as_str() else {
                return wrong(&at, "expected a string");
            };
            let amount = Money::parse(amount, currency).or_else(|e| wrong(&at, e))?;
            if amount.is_negative() {
                return wrong(&at, "opening cash is not negative");
            }
            cash.insert(currency, amount);
        }
    }
    let mut lines = Vec::new();
    let mut held = BTreeSet::new();
    for (at, value) in part.list("holdings")? {
        let line = Part::of(value, at, &["isin", "units", "cost"])?;
        let Some((instrument, known)) = world.by_isin(line.text("isin")?) else {
            return wrong(&line.path("isin"), "not an instrument in this file");
        };
        if !held.insert(instrument) {
            return wrong(
                &line.path("isin"),
                "held twice in one place; give one line per instrument",
            );
        }
        let units = Units::parse(line.text("units")?).or_else(|e| wrong(&line.path("units"), e))?;
        if units.0 <= 0 {
            return wrong(&line.path("units"), "a holding is more than nothing");
        }
        let currency = known.price.currency();
        lines.push(Holding {
            at: line.at.clone(),
            instrument,
            currency,
            units,
            cost: line.money("cost", currency)?,
        });
        cash.entry(currency).or_insert(Money::zero(currency));
    }
    Ok(Place {
        custodian,
        at: part.at.clone(),
        cash,
        lines,
    })
}

/// Opens a client's accounts and books what they held on the opening day,
/// place by place: capital in, then each holding bought at its cost, so
/// that cash in each place ends at the figure the file gives.
fn open_book(part: &Part<'_>, cell: CellId, world: &World, opening: &mut Opening) -> Read<()> {
    let mut places = vec![read_place(part, CustodianId::HOUSE, world)?];
    for (at, value) in part.list("custody")? {
        let entry = Part::of(value, at, &["at", "account", "cash", "holdings"])?;
        let custodian = CustodianId(entry.small_id("at")?);
        if !world.custodians.contains_key(&custodian) {
            return wrong(&entry.path("at"), "not the id of a custodian in this file");
        }
        if places.iter().any(|place| place.custodian == custodian) {
            return wrong(
                &entry.path("at"),
                "this custodian is listed twice for one client",
            );
        }
        places.push(read_place(&entry, custodian, world)?);
    }

    // The cell's own accounts first, one set per currency in use anywhere.
    let mut priced_in: BTreeMap<Currency, BTreeSet<InstrumentId>> = BTreeMap::new();
    for place in &places {
        for currency in place.cash.keys() {
            priced_in.entry(*currency).or_default();
        }
        for line in &place.lines {
            priced_in
                .entry(line.currency)
                .or_default()
                .insert(line.instrument);
        }
    }
    for (currency, instruments) in priced_in {
        let instruments: Vec<InstrumentId> = instruments.into_iter().collect();
        let now = opening.book.clock();
        opening.run(
            Command::CreateAccounts {
                now,
                accounts: chart::open(cell, currency, &instruments),
            },
            &part.at,
        )?;
    }

    for place in places {
        for (currency, balance) in &place.cash {
            let lines: Vec<&Holding> = place
                .lines
                .iter()
                .filter(|l| l.currency == *currency)
                .collect();
            if place.custodian != CustodianId::HOUSE {
                let instruments: Vec<InstrumentId> = lines.iter().map(|l| l.instrument).collect();
                let now = opening.book.clock();
                opening.run(
                    Command::CreateAccounts {
                        now,
                        accounts: chart::custody(cell, place.custodian, *currency, &instruments),
                    },
                    &place.at,
                )?;
            }
            let money = Ledger::currency(*currency);
            let cash = chart::cash_at(cell, place.custodian, *currency);
            let mut paid_in = *balance;
            for line in &lines {
                paid_in = paid_in
                    .checked_add(line.cost)
                    .or_else(|e| wrong(&line.at, e))?;
            }
            opening.transfer(
                chart::account(cell, money, code::CAPITAL, 0),
                cash,
                paid_in.minor(),
                money,
                &format!("{}.cash", place.at),
            )?;
            for line in lines {
                opening.transfer(
                    cash,
                    chart::cost_basis(cell, *currency, line.instrument),
                    line.cost.minor(),
                    money,
                    &line.at,
                )?;
                let shares = Ledger::instrument(line.instrument);
                opening.transfer(
                    chart::account(cell, shares, code::EXTERNAL, 0),
                    chart::position_at(cell, place.custodian, line.instrument),
                    line.units.0,
                    shares,
                    &line.at,
                )?;
            }
        }
    }
    Ok(())
}
