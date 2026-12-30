//! Reading an office from a file.
//!
//! An office file is one JSON document: who the clients are, what they
//! held on the opening day, what the instruments are and what the funds
//! among them hold. It may go on with what came after: the lines of the
//! custodians' statements and the notices they sent. From it comes a [`World`] and the commands that open
//! its book, the same pair the built-in fictional office provides.
//!
//! The reader is strict because the file is about money. A key it does not
//! know is an error and not a comment, since a misspelt `withholding` that
//! silently became zero would be found by a tax office. Amounts, weights
//! and rates are decimal strings; a JSON number with a fraction is refused
//! wherever it stands. Every error names the place in the file.
//!
//! Once a journal exists, the journal is the book. A client added to the
//! file since is opened in it, and a line added at the end of a client's
//! `transactions` is booked in it; a file that tells a different story about a
//! client already there is refused by whoever opens the journal.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use laicai_book::{Book, Command, Ledger, Transfer, code};
use laicai_core::{
    CellId, Currency, CustodianId, InstrumentId, IssuerId, Money, Ppb, Rate, TransferId, Units,
};
use laicai_gate::chart;
use laicai_lens::estate::Estate;
use laicai_lens::mandate::Rule;
use laicai_lens::prices::Prices;
use laicai_lens::returns::Timing;
use laicai_lens::{Graph, GraphError, Node};
use serde_json::{Map, Value};

use crate::world::{
    Client, CurrencyHedge, Guideline, History, Instrument, Mark, PrivateHolding, Valuation, World,
};

mod statement;

/// The format this reader understands, as the file's `laicai_office`.
pub const VERSION: u64 = 1;

/// What is wrong with an office file, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfficeError {
    /// The place, as a path into the document: `clients[0].holdings[2].units`.
    pub at: String,
    /// What is wrong there.
    pub why: String,
}

impl fmt::Display for OfficeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.at, self.why)
    }
}

impl std::error::Error for OfficeError {}

type Read<T> = Result<T, OfficeError>;

fn wrong<T>(at: &str, why: impl fmt::Display) -> Read<T> {
    Err(OfficeError {
        at: at.to_owned(),
        why: why.to_string(),
    })
}

/// One object of the file, and where it stands.
struct Part<'a> {
    at: String,
    fields: &'a Map<String, Value>,
}

impl<'a> Part<'a> {
    /// `value` as an object holding nothing but `known` keys.
    fn of(value: &'a Value, at: String, known: &[&str]) -> Read<Part<'a>> {
        let Value::Object(fields) = value else {
            return wrong(&at, "expected an object");
        };
        if let Some(stray) = fields.keys().find(|k| !known.contains(&k.as_str())) {
            return wrong(&format!("{at}.{stray}"), "not a key this format has");
        }
        Ok(Part { at, fields })
    }

    fn path(&self, key: &str) -> String {
        format!("{}.{key}", self.at)
    }

    fn has(&self, key: &str) -> bool {
        self.fields.contains_key(key)
    }

    fn text(&self, key: &str) -> Read<&'a str> {
        match self.fields.get(key) {
            Some(Value::String(s)) => Ok(s),
            Some(_) => wrong(&self.path(key), "expected a string"),
            None => wrong(&self.path(key), "missing"),
        }
    }

    fn text_or(&self, key: &str, otherwise: &'a str) -> Read<&'a str> {
        if self.has(key) {
            self.text(key)
        } else {
            Ok(otherwise)
        }
    }

    fn id(&self, key: &str) -> Read<u32> {
        let found = self.fields.get(key).and_then(Value::as_u64);
        match found.map(u32::try_from) {
            Some(Ok(id)) if id > 0 => Ok(id),
            _ => wrong(&self.path(key), "expected a whole number above zero"),
        }
    }

    /// An id that fits sixteen bits, as a custodian's does.
    fn small_id(&self, key: &str) -> Read<u16> {
        u16::try_from(self.id(key)?).or_else(|_| wrong(&self.path(key), "at most 65535"))
    }

    /// The elements of a list, each with its place. A missing list is empty.
    fn list(&self, key: &str) -> Read<Vec<(String, &'a Value)>> {
        match self.fields.get(key) {
            None => Ok(Vec::new()),
            Some(Value::Array(items)) => Ok(items
                .iter()
                .enumerate()
                .map(|(n, item)| (format!("{}[{n}]", self.path(key)), item))
                .collect()),
            Some(_) => wrong(&self.path(key), "expected a list"),
        }
    }

    fn currency(&self, key: &str) -> Read<Currency> {
        currency(self.text(key)?, &self.path(key))
    }

    fn money(&self, key: &str, currency: Currency) -> Read<Money> {
        Money::parse(self.text(key)?, currency).or_else(|e| wrong(&self.path(key), e))
    }

    /// A share of a whole, written as a fraction: `"0.35"`.
    fn share(&self, key: &str) -> Read<Ppb> {
        share(self.text(key)?, &self.path(key))
    }

    fn date(&self, key: &str) -> Read<u32> {
        date(self.text(key)?, &self.path(key))
    }
}

fn currency(code: &str, at: &str) -> Read<Currency> {
    Currency::from_code(code).map_or_else(|| wrong(at, "not a currency laicai knows"), Ok)
}

fn share(text: &str, at: &str) -> Read<Ppb> {
    match Ppb::parse(text) {
        Ok(p) if p >= Ppb::ZERO && p <= Ppb::ONE => Ok(p),
        Ok(_) => wrong(at, "a share lies between 0 and 1"),
        Err(e) => wrong(at, e),
    }
}

/// `2025-01-02` as the `yyyymmdd` number the book dates with.
fn date(text: &str, at: &str) -> Read<u32> {
    let parts: Vec<&str> = text.split('-').collect();
    let number = |s: &str, len: usize| {
        (s.len() == len && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<u32>().ok())
            .flatten()
    };
    if let [y, m, d] = parts[..]
        && let (Some(y), Some(m), Some(d)) = (number(y, 4), number(m, 2), number(d, 2))
        && laicai_seal::claims::exists(y, m, d)
    {
        return Ok(y * 10_000 + m * 100 + d);
    }
    wrong(at, "expected a date as yyyy-mm-dd")
}

fn issuer_set(
    part: &Part<'_>,
    key: &str,
    issuers: &BTreeMap<IssuerId, String>,
) -> Read<BTreeSet<IssuerId>> {
    let mut set = BTreeSet::new();
    for (at, value) in part.list(key)? {
        let id = value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(IssuerId);
        match id {
            Some(id) if issuers.contains_key(&id) => set.insert(id),
            _ => return wrong(&at, "not the id of an issuer in this file"),
        };
    }
    if set.is_empty() {
        return wrong(&part.path(key), "names no issuers");
    }
    Ok(set)
}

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

/// A number with a fraction or an exponent, anywhere, is a float in
/// waiting: the file says amounts are strings, and this holds it to that.
fn no_fractions(value: &Value, at: &str) -> Read<()> {
    match value {
        Value::Number(n) if !n.is_u64() => wrong(
            at,
            "numbers here are whole and not negative; write amounts as strings",
        ),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .try_for_each(|(n, item)| no_fractions(item, &format!("{at}[{n}]"))),
        Value::Object(fields) => fields
            .iter()
            .try_for_each(|(key, item)| no_fractions(item, &format!("{at}.{key}"))),
        _ => Ok(()),
    }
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

fn read_client(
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
struct Opening {
    book: Book,
    commands: Vec<Command>,
    next: u128,
    as_of: u32,
    /// See [`World::unfunded`].
    unfunded: Vec<String>,
}

impl Opening {
    fn run(&mut self, command: Command, at: &str) -> Read<()> {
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

    fn transfer(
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
    fn transfer_on(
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

/// Books a client's promise to a private holding and its history so far.
/// Calls and distributions from before the opening day were paid from and
/// into money that is not in the opening cash, so they are booked against
/// capital, each on its own date: the opening cash stays the figure the
/// file gives, and the dates are there for the rate of return.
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

/// Calls (no third part) and distributions (with what of them is
/// recallable), in the order they happened, so that a recallable
/// distribution is back on the promise before the call that draws on it
/// again.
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
    custodian: CustodianId,
    at: String,
    cash: BTreeMap<Currency, Money>,
    lines: Vec<Holding>,
}

struct Holding {
    at: String,
    instrument: InstrumentId,
    currency: Currency,
    units: Units,
    cost: Money,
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

#[cfg(test)]
mod tests {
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
