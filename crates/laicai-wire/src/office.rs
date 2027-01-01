//! Reading an office from one JSON file: who the clients are, what they held
//! on the opening day, what the instruments are and what the funds hold, and
//! what came after. From it come a [`World`] and the commands that open its
//! book.
//!
//! An unknown key is an error, since a misspelt `withholding` would silently
//! be zero. Amounts, weights and rates are decimal strings. Every error names
//! the place in the file.
//!
//! Once a journal exists, the journal is the book. A client added to the
//! file since, or a line added at the end of a client's `transactions`, is
//! booked in it; a file that tells a different story about a client already
//! there is refused.

use std::collections::BTreeMap;

use laicai_book::{Book, Command};
use laicai_core::{Currency, CustodianId, InstrumentId, IssuerId, Rate};
use laicai_lens::estate::Estate;
use laicai_lens::prices::Prices;
use laicai_lens::{Graph, GraphError, Node};
use serde_json::Value;

use crate::world::{Instrument, PrivateHolding, World};

mod client;
mod part;

use client::{Opening, read_client};
pub use part::OfficeError;
use part::{Part, Read, no_fractions, share, wrong};

mod statement;

/// The format this reader understands, as the file's `laicai_office`.
const VERSION: u64 = 1;

/// Reads an office file into a world and the commands that open its book.
///
/// # Errors
///
/// The first thing wrong with the file, and where it is.
pub fn load(text: &str) -> Read<(World, Vec<Command>)> {
    let document: Value = serde_json::from_str(text).or_else(|e| wrong("office", e))?;
    no_fractions(&document, "office")?;
    let root = Part::of(
        &document,
        "office".to_owned(),
        &[
            "laicai_office",
            "as_of",
            "custodians",
            "private_holdings",
            "watched_accounts",
            "issuers",
            "instruments",
            "fx",
            "clients",
        ],
    )?;
    if root.fields.get("laicai_office").and_then(Value::as_u64) != Some(VERSION) {
        return wrong(
            &root.path("laicai_office"),
            format!("this reader understands version {VERSION}"),
        );
    }
    let as_of = root.date("as_of")?;

    let custodians = read_custodians(&root)?;
    let (issuers, labels) = read_issuers(&root)?;
    let (instruments, graph, dated) = read_instruments(&root, &issuers, as_of)?;
    let private = read_private(&root, &instruments)?;
    let watched = read_watched(&root)?;
    let fx = read_fx(&root)?;

    let mut world = World {
        unfunded: Vec::new(),
        opened: as_of,
        clients: BTreeMap::new(),
        instruments: instruments.into(),
        prices: Prices::new(),
        issuers,
        graph,
        filed: BTreeMap::new(),
        fx,
        labels,
        hedges: BTreeMap::new(),
        history: BTreeMap::new(),
        mandates: BTreeMap::new(),
        estate: Estate::build(BTreeMap::new()).or_else(|e| wrong("office", format!("{e:?}")))?,
        private,
        watched,
        marks: BTreeMap::new(),
        custodians,
        annotations: BTreeMap::new(),
        documents: BTreeMap::new(),
        accounts: BTreeMap::new(),
        book: Book::new().into(),
    };
    for (id, day, price) in dated {
        world.price_given(id, day, price);
    }
    let mut opening = Opening {
        book: Book::new(),
        commands: Vec::new(),
        next: 1,
        as_of,
        unfunded: Vec::new(),
    };
    let mut stakes = BTreeMap::new();
    let clients = root.list("clients")?;
    if clients.is_empty() {
        return wrong(&root.path("clients"), "an office has at least one client");
    }
    for (at, value) in clients {
        read_client(value, at, &mut world, &mut opening, &mut stakes)?;
    }
    for (owner, held) in &stakes {
        if let Some((stranger, _)) = held
            .iter()
            .find(|(cell, _)| !world.clients.contains_key(cell))
        {
            return wrong(
                "office.clients",
                format!(
                    "cell {} owns part of cell {}, which is not in this file",
                    owner.0, stranger.0
                ),
            );
        }
    }
    world.estate = Estate::build(stakes).or_else(|e| wrong("office.clients", format!("{e:?}")))?;
    world.book = opening.book.into();
    world.unfunded = opening.unfunded;
    Ok((world, opening.commands))
}

type Labels = BTreeMap<String, BTreeMap<IssuerId, String>>;

fn read_issuers(root: &Part<'_>) -> Read<(BTreeMap<IssuerId, String>, Labels)> {
    let mut issuers = BTreeMap::new();
    let mut labels = Labels::new();
    for (at, value) in root.list("issuers")? {
        let issuer = Part::of(value, at, &["id", "name", "country", "sector", "currency"])?;
        let id = IssuerId(issuer.id("id")?);
        if issuers
            .insert(id, issuer.text("name")?.to_owned())
            .is_some()
        {
            return wrong(&issuer.path("id"), "this id is used twice");
        }
        for dimension in ["country", "sector", "currency"] {
            if issuer.has(dimension) {
                labels
                    .entry(dimension.to_owned())
                    .or_default()
                    .insert(id, issuer.text(dimension)?.to_owned());
            }
        }
    }
    Ok((issuers, labels))
}

fn read_custodians(root: &Part<'_>) -> Read<BTreeMap<CustodianId, String>> {
    let mut custodians = BTreeMap::new();
    for (at, value) in root.list("custodians")? {
        let bank = Part::of(value, at, &["id", "name"])?;
        let id = CustodianId(bank.small_id("id")?);
        if custodians
            .insert(id, bank.text("name")?.to_owned())
            .is_some()
        {
            return wrong(&bank.path("id"), "this id is used twice");
        }
    }
    Ok(custodians)
}

/// Holdings without a price. They are numbered with the instruments, and
/// may not take a number one of those has.
fn read_private(
    root: &Part<'_>,
    instruments: &BTreeMap<InstrumentId, Instrument>,
) -> Read<BTreeMap<InstrumentId, PrivateHolding>> {
    let mut private = BTreeMap::new();
    for (at, value) in root.list("private_holdings")? {
        let holding = Part::of(value, at, &["id", "name", "currency", "pay_to"])?;
        let id = InstrumentId(holding.id("id")?);
        let mut pay_to = Vec::new();
        for (at, account) in holding.list("pay_to")? {
            let iban = account.as_str().and_then(crate::iban::normal);
            let Some(iban) = iban else {
                return wrong(&at, "expected an IBAN, check digits and all");
            };
            pay_to.push(iban);
        }
        let described = PrivateHolding {
            name: holding.text("name")?.to_owned(),
            currency: holding.currency("currency")?,
            pay_to,
        };
        if instruments.contains_key(&id) || private.insert(id, described).is_some() {
            return wrong(&holding.path("id"), "this id is used twice");
        }
    }
    Ok(private)
}

/// What a unit of one currency is in another, one way as the file has it.
fn read_fx(root: &Part<'_>) -> Read<BTreeMap<(Currency, Currency), Rate>> {
    let mut fx = BTreeMap::new();
    for (at, value) in root.list("fx")? {
        let pair = Part::of(value, at, &["from", "to", "rate"])?;
        let rate = Rate::parse(pair.text("rate")?).or_else(|e| wrong(&pair.path("rate"), e))?;
        let (from, to) = (pair.currency("from")?, pair.currency("to")?);
        if from == to {
            return wrong(&pair.at, "a rate is between two currencies");
        }
        if fx.insert((from, to), rate).is_some() {
            return wrong(&pair.at, "this pair has a rate already");
        }
    }
    Ok(fx)
}

/// Accounts to look out for. One is an IBAN, or whatever else statements
/// name the other end by.
fn read_watched(root: &Part<'_>) -> Read<BTreeMap<String, String>> {
    let mut watched = BTreeMap::new();
    for (at, value) in root.list("watched_accounts")? {
        let one = Part::of(value, at, &["account", "why"])?;
        let account = one.text("account")?;
        let account = crate::iban::normal(account).unwrap_or_else(|| account.to_owned());
        if !account.chars().any(char::is_alphanumeric) {
            return wrong(&one.path("account"), "names no account");
        }
        if watched
            .insert(account, one.text("why")?.to_owned())
            .is_some()
        {
            return wrong(&one.path("account"), "this account is here twice");
        }
    }
    Ok(watched)
}

/// Why what funds hold cannot be looked through, with the funds by `name`.
pub(crate) fn refused_graph(why: &GraphError, name: impl Fn(&InstrumentId) -> String) -> String {
    match why {
        GraphError::Cycle(funds) => {
            let funds: Vec<String> = funds.iter().map(name).collect();
            format!(
                "these hold nothing but each other or themselves, so there is nothing to look through to: {}",
                funds.join(", ")
            )
        }
        GraphError::BadWeights(fund) => {
            format!(
                "the weights of {} are negative or come to more than all of it",
                name(fund)
            )
        }
        GraphError::UnknownConstituent { fund, missing } => {
            format!("{} holds {}, which is not here", name(fund), name(missing))
        }
        GraphError::NotAFund(id) => format!("{} is not a fund", name(id)),
    }
}

/// A security's price on a day, in minor units of its currency.
type Priced = (InstrumentId, u32, i128);

/// The securities, how funds among them are made up, and every price
/// the file gives: `price` is for the day the file is as of, and
/// `prices` are for the days they name.
fn read_instruments(
    root: &Part<'_>,
    issuers: &BTreeMap<IssuerId, String>,
    as_of: u32,
) -> Read<(BTreeMap<InstrumentId, Instrument>, Graph, Vec<Priced>)> {
    const KEYS: [&str; 9] = [
        "id",
        "isin",
        "name",
        "price",
        "prices",
        "currency",
        "withholding",
        "issuer",
        "holds",
    ];
    let listed = root.list("instruments")?;
    let mut instruments = BTreeMap::new();
    let mut by_isin = BTreeMap::new();
    let mut dated = Vec::new();
    for (at, value) in &listed {
        let part = Part::of(value, at.clone(), &KEYS)?;
        let id = InstrumentId(part.id("id")?);
        let isin = part.text("isin")?;
        let price = part.money("price", part.currency("currency")?)?;
        if price.is_negative() {
            return wrong(&part.path("price"), "a price is not negative");
        }
        let mut days = BTreeMap::from([(as_of, price.minor())]);
        for (at, value) in part.list("prices")? {
            let line = Part::of(value, at, &["date", "price"])?;
            let then = line.money("price", price.currency())?;
            if then.is_negative() {
                return wrong(&line.path("price"), "a price is not negative");
            }
            if days.insert(line.date("date")?, then.minor()).is_some() {
                return wrong(
                    &line.path("date"),
                    "this day has a price already; `price` is the one for the day the file is as of",
                );
            }
        }
        dated.extend(days.into_iter().map(|(day, price)| (id, day, price)));
        let instrument = Instrument {
            name: part.text("name")?.to_owned(),
            isin: isin.to_owned(),
            price,
            withholding: share(part.text_or("withholding", "0")?, &part.path("withholding"))?,
        };
        if instruments.insert(id, instrument).is_some() {
            return wrong(&part.path("id"), "this id is used twice");
        }
        if by_isin.insert(isin, id).is_some() {
            return wrong(&part.path("isin"), "this ISIN is listed twice");
        }
    }
    let mut nodes = BTreeMap::new();
    for (at, value) in &listed {
        let part = Part::of(value, at.clone(), &KEYS)?;
        let node = match (part.has("issuer"), part.has("holds")) {
            (true, false) => {
                let issuer = IssuerId(part.id("issuer")?);
                if !issuers.contains_key(&issuer) {
                    return wrong(&part.path("issuer"), "not the id of an issuer in this file");
                }
                Node::Leaf(issuer)
            }
            (false, true) => {
                let mut held = Vec::new();
                for (at, value) in part.list("holds")? {
                    let line = Part::of(value, at, &["isin", "weight"])?;
                    let Some(constituent) = by_isin.get(line.text("isin")?) else {
                        return wrong(&line.path("isin"), "not an instrument in this file");
                    };
                    held.push((*constituent, line.share("weight")?));
                }
                Node::Fund(held)
            }
            _ => {
                return wrong(
                    &part.at,
                    "an instrument has either an `issuer` or what it `holds`",
                );
            }
        };
        nodes.insert(InstrumentId(part.id("id")?), node);
    }
    let graph = Graph::build(nodes).or_else(|e| {
        let name = |id: &InstrumentId| {
            let known = instruments.get(id);
            known.map_or_else(|| id.to_string(), |i: &Instrument| i.name.clone())
        };
        wrong(&root.path("instruments"), refused_graph(&e, name))
    })?;
    Ok((instruments, graph, dated))
}

#[cfg(test)]
mod tests {
    use laicai_core::CellId;
    use laicai_gate::chart;

    use super::*;

    const SMALL: &str = r#"{
        "laicai_office": 1,
        "as_of": "2025-01-02",
        "issuers": [{"id": 1, "name": "Moorland Brewery plc", "country": "GB"}],
        "instruments": [
            {"id": 1, "isin": "GB00MOOR0001", "name": "Moorland Brewery plc",
             "price": "4.20", "currency": "GBP", "issuer": 1},
            {"id": 2, "isin": "GB00PUBS0002", "name": "Public Houses Fund",
             "price": "10.00", "currency": "GBP",
             "holds": [{"isin": "GB00MOOR0001", "weight": "0.6"}]}
        ],
        "clients": [{
            "cell": 7, "name": "The Fenwick Trust", "base": "GBP",
            "cash": {"GBP": "1000.00"},
            "holdings": [{"isin": "GB00PUBS0002", "units": "250", "cost": "2400.00"}]
        }]
    }"#;

    fn refusal(text: &str) -> OfficeError {
        load(text).expect_err("this file is wrong")
    }

    #[test]
    fn an_office_opens_with_the_cash_and_holdings_it_states() {
        let (world, commands) = load(SMALL).expect("loads");
        let cell = CellId(7);
        let balance = |id| {
            let account = world.book.account(id).expect("opened");
            account.credits_posted - account.debits_posted
        };
        assert_eq!(balance(chart::cash(cell, Currency::GBP)), 100_000);
        assert_eq!(
            balance(chart::position(cell, InstrumentId(2))),
            250 * 1_000_000
        );
        assert_eq!(
            balance(chart::cost_basis(cell, Currency::GBP, InstrumentId(2))),
            240_000
        );
        // The commands are the book: replaying them gives the same one.
        let mut replayed = Book::new();
        for command in &commands {
            replayed.execute(command);
        }
        assert_eq!(replayed.digest(), world.book.digest().expect("in memory"));
        assert_eq!(world.labels["country"][&IssuerId(1)], "GB");
        assert!(!world.labels.contains_key("sector"));
    }

    #[test]
    fn what_is_wrong_is_named_with_its_place() {
        let cases = [
            (
                r#""price": "4.20""#,
                r#""price": 4.20"#,
                "office.instruments[0].price",
            ),
            (
                r#""price": "4.20""#,
                r#""price": "4.205""#,
                "office.instruments[0].price",
            ),
            (
                r#""weight": "0.6""#,
                r#""weight": "1.6""#,
                "office.instruments[1].holds[0].weight",
            ),
            (
                r#""weight": "0.6""#,
                r#""wieght": "0.6""#,
                "office.instruments[1].holds[0].wieght",
            ),
            (
                r#""isin": "GB00PUBS0002", "units""#,
                r#""isin": "GB00NONE0009", "units""#,
                "office.clients[0].holdings[0].isin",
            ),
            (
                r#""units": "250""#,
                r#""units": "0""#,
                "office.clients[0].holdings[0].units",
            ),
            (
                r#""base": "GBP""#,
                r#""base": "XXX""#,
                "office.clients[0].base",
            ),
            (
                r#""as_of": "2025-01-02""#,
                r#""as_of": "2025-13-02""#,
                "office.as_of",
            ),
            (
                r#""laicai_office": 1"#,
                r#""laicai_office": 2"#,
                "office.laicai_office",
            ),
            (
                r#""issuer": 1}"#,
                r#""issuer": 9}"#,
                "office.instruments[0].issuer",
            ),
            (
                r#""cash": {"GBP": "1000.00"}"#,
                r#""cash": {"GBP": "-1.00"}"#,
                "office.clients[0].cash.GBP",
            ),
        ];
        for (from, to, at) in cases {
            assert!(SMALL.contains(from), "{from}");
            assert_eq!(refusal(&SMALL.replacen(from, to, 1)).at, at, "{to}");
        }
    }

    #[test]
    fn a_day_the_calendar_lacks_and_a_rate_given_twice_are_refused() {
        let no_such_day = SMALL.replace("2025-01-02", "2025-02-30");
        assert_eq!(refusal(&no_such_day).at, "office.as_of");
        let rate = r#"{"from": "USD", "to": "GBP", "rate": "0.79"}"#;
        let with =
            |fx: String| SMALL.replacen(r#""clients""#, &format!(r#""fx": [{fx}], "clients""#), 1);
        assert!(load(&with(rate.to_owned())).is_ok());
        assert_eq!(refusal(&with(format!("{rate}, {rate}"))).at, "office.fx[1]");
        assert_eq!(
            refusal(&with(rate.replace("USD", "GBP"))).at,
            "office.fx[0]"
        );
    }

    #[test]
    fn a_fund_that_holds_nothing_but_itself_is_refused() {
        let looped = SMALL.replace(
            r#""holds": [{"isin": "GB00MOOR0001", "weight": "0.6"}]"#,
            r#""holds": [{"isin": "GB00PUBS0002", "weight": "1"}]"#,
        );
        let why = refusal(&looped).why;
        assert!(
            why.contains("nothing but each other or themselves"),
            "{why}"
        );
        // Something of it is elsewhere, and that is what it is made of.
        assert!(load(&looped.replace(r#""weight": "1""#, r#""weight": "0.6""#)).is_ok());
    }
}
