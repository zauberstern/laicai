//! The recomputation.
//!
//! The rules are the ones `nav` follows, written down again here because
//! an auditor has to be able to read them:
//!
//! 1. A holding is its units over all accounts, times its price, rounded
//!    half to even to the price currency's minor unit.
//! 2. That value is converted to the reporting currency and rounded half
//!    to even once more.
//! 3. Each account's cash balance in each currency is converted by itself
//!    and rounded half to even.
//! 4. Net asset value is the sum. Nothing is left out for want of a price
//!    or a rate: that is a refusal.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use laicai_core::{Currency, Money, MoneyError, Rate, Rounding, Units, money};
use serde_json::{Value, json};

use crate::document::{Fields, Signed, Trust};
use crate::text::plain;

/// A claim and the documents that are said to bear it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    /// `client`, `as_of`, `currency` and `nav`; optionally `cash` and
    /// `positions`, each `{"isin", "value"}`.
    pub claim: Value,
    /// The signed documents, in any order.
    pub documents: Vec<Signed>,
}

/// One holding as recomputed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// What is held.
    pub isin: String,
    /// How much, over all accounts.
    pub units: Units,
    /// Its value in the reporting currency.
    pub value: Money,
}

/// A claim that came out right, and what it rests on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rechecked {
    /// Whose net asset value it is.
    pub client: String,
    /// The day every document is for.
    pub as_of: String,
    /// The figure.
    pub nav: Money,
    /// The cash in it.
    pub cash: Money,
    /// The holdings in it, by ISIN.
    pub positions: Vec<Line>,
    /// Who signed what, as the auditor's trust file names them.
    pub sources: BTreeSet<(String, String)>,
}

/// A claimed figure that is not what comes out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// Which figure: `nav`, `cash` or an ISIN.
    pub figure: String,
    /// What was claimed, if anything was.
    pub claimed: Option<Money>,
    /// What the signed documents give, if they give anything.
    pub recomputed: Option<Money>,
}

/// The most differences a refusal lists. A claim is not signed, and one
/// with a thousand made-up positions would scroll the refusal away.
const LISTED: usize = 20;

/// Why a claim was not confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Something is not in the format.
    Unreadable(String),
    /// A document was altered after it was signed, or never was signed.
    BadSignature(String),
    /// A good signature by someone the auditor does not accept it from.
    NotTrusted(String),
    /// A document for another day than the claim's.
    WrongDay(String),
    /// The register does not fit: none, more than one, or another client's.
    Register(String),
    /// The register lists an account and there is no statement for it.
    MissingStatement(String),
    /// A statement for an account the register does not list, or a second
    /// one for an account that has one.
    StrayStatement(String),
    /// A price or a rate that is needed and absent, or given twice.
    Reference(String),
    /// An amount too large to work with.
    TooLarge,
    /// All the documents hold, and the claim is not what they come to.
    Differs(Vec<Difference>),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Unreadable(s)
            | Refused::BadSignature(s)
            | Refused::NotTrusted(s)
            | Refused::WrongDay(s)
            | Refused::Register(s)
            | Refused::MissingStatement(s)
            | Refused::StrayStatement(s)
            | Refused::Reference(s) => f.write_str(&plain(s)),
            Refused::TooLarge => f.write_str("an amount is too large to work with"),
            Refused::Differs(all) => {
                f.write_str("the claim is not what the signed documents come to")?;
                let said = |m: Option<Money>| m.map_or("nothing".to_owned(), |m| m.to_string());
                for d in all.iter().take(LISTED) {
                    write!(
                        f,
                        "\n  {}: claimed {}, recomputed {}",
                        plain(&d.figure),
                        said(d.claimed),
                        said(d.recomputed)
                    )?;
                }
                if all.len() > LISTED {
                    write!(f, "\n  and {} more", all.len() - LISTED)?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for Refused {}

impl Pack {
    /// The form it travels in.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "laicai_pack": 1,
            "claim": self.claim,
            "documents": self.documents.iter().map(Signed::to_json).collect::<Vec<_>>(),
        })
    }

    /// Reads what [`Pack::to_json`] wrote, checking nothing but its shape.
    ///
    /// # Errors
    ///
    /// If it is anything else.
    pub fn from_json(value: &Value) -> Result<Pack, Refused> {
        let at = Fields::of(value, "the pack", &["laicai_pack", "claim", "documents"])?;
        at.version("laicai_pack")?;
        Ok(Pack {
            claim: at.get("claim")?.clone(),
            documents: at
                .list("documents")?
                .iter()
                .map(Signed::from_json)
                .collect::<Result<_, _>>()?,
        })
    }
}

/// An account: the bank that keeps it, and its number there.
type Account = (String, String);

/// What the documents say, once each has been let in.
#[derive(Default)]
struct Inputs {
    register: Option<BTreeSet<Account>>,
    statements: BTreeSet<Account>,
    /// Cash balances, one for each account and currency.
    cash: Vec<Money>,
    units: BTreeMap<String, i128>,
    prices: BTreeMap<String, Money>,
    rates: BTreeMap<(Currency, Currency), Rate>,
    sources: BTreeSet<(String, String)>,
}

/// Works the claim in `pack` out again from its documents, accepting each
/// only from whom `trust` says it may come.
///
/// # Errors
///
/// The first thing found wrong with the documents; or, if they all hold,
/// every claimed figure that is not what they come to.
pub fn recheck(pack: &Pack, trust: &Trust) -> Result<Rechecked, Refused> {
    let known = ["client", "as_of", "currency", "nav", "cash", "positions"];
    let claim = Fields::of(&pack.claim, "the claim", &known)?;
    let (client, as_of) = (claim.text("client")?, claim.text("as_of")?);
    let base = currency(claim.text("currency")?)?;

    let mut inputs = Inputs::default();
    for signed in &pack.documents {
        inputs.admit(signed, trust, client, as_of)?;
    }
    let register = inputs
        .register
        .as_ref()
        .ok_or_else(|| Refused::Register("no register says which accounts there are".into()))?;
    if let Some((keeper, account)) = register.difference(&inputs.statements).next() {
        return Err(Refused::MissingStatement(format!(
            "{client} lists account {account} at {keeper}, and there is no statement for it"
        )));
    }
    if let Some((keeper, account)) = inputs.statements.difference(register).next() {
        return Err(Refused::StrayStatement(format!(
            "there is a statement for account {account} at {keeper}, which {client} does not list"
        )));
    }

    let mut cash = Money::zero(base);
    for balance in &inputs.cash {
        cash = cash
            .checked_add(inputs.convert(*balance, base)?)
            .map_err(arithmetic)?;
    }
    let mut nav = cash;
    let mut positions = Vec::new();
    for (isin, units) in &inputs.units {
        if *units == 0 {
            continue;
        }
        let price = inputs
            .prices
            .get(isin)
            .ok_or_else(|| Refused::Reference(format!("nobody priced {isin}")))?;
        let value = units
            .checked_mul(price.minor())
            .map(|v| money::div_round(v, Units::ONE.0, Rounding::HalfEven))
            .ok_or(Refused::TooLarge)?;
        let value = inputs.convert(Money::from_minor(value, price.currency()), base)?;
        nav = nav.checked_add(value).map_err(arithmetic)?;
        positions.push(Line {
            isin: isin.clone(),
            units: Units(*units),
            value,
        });
    }

    let differences = compare(&claim, nav, cash, &positions)?;
    if !differences.is_empty() {
        return Err(Refused::Differs(differences));
    }
    Ok(Rechecked {
        client: client.to_owned(),
        as_of: as_of.to_owned(),
        nav,
        cash,
        positions,
        sources: inputs.sources,
    })
}

/// Every figure the claim makes, against the one that came out.
fn compare(
    claim: &Fields<'_>,
    nav: Money,
    cash: Money,
    positions: &[Line],
) -> Result<Vec<Difference>, Refused> {
    let base = nav.currency();
    let mut pairs = vec![(
        "nav".to_owned(),
        Some(amount(claim.text("nav")?, base)?),
        Some(nav),
    )];
    if claim.has("cash") {
        let claimed = amount(claim.text("cash")?, base)?;
        pairs.push(("cash".into(), Some(claimed), Some(cash)));
    }
    if claim.has("positions") {
        let mut claimed = BTreeMap::new();
        for line in claim.list("positions")? {
            let at = Fields::of(line, "a claimed position", &["isin", "value"])?;
            let isin = at.text("isin")?;
            if claimed
                .insert(isin, amount(at.text("value")?, base)?)
                .is_some()
            {
                return Err(Refused::Unreadable(format!("{isin} is claimed twice")));
            }
        }
        for line in positions {
            let was = claimed.remove(line.isin.as_str());
            pairs.push((line.isin.clone(), was, Some(line.value)));
        }
        for (isin, value) in claimed {
            pairs.push((isin.to_owned(), Some(value), None));
        }
    }
    Ok(pairs
        .into_iter()
        .filter(|(_, claimed, recomputed)| claimed != recomputed)
        .map(|(figure, claimed, recomputed)| Difference {
            figure,
            claimed,
            recomputed,
        })
        .collect())
}

impl Inputs {
    /// Lets one document in, or says why not.
    fn admit(
        &mut self,
        signed: &Signed,
        trust: &Trust,
        client: &str,
        as_of: &str,
    ) -> Result<(), Refused> {
        let kind = signed.document.get("kind").and_then(Value::as_str);
        let (kind, own): (&str, &[&str]) = match kind {
            Some("register") => ("register", &["kind", "as_of", "client", "accounts"]),
            Some("statement") => (
                "statement",
                &["kind", "as_of", "keeper", "account", "cash", "positions"],
            ),
            Some("prices") => ("prices", &["kind", "as_of", "prices"]),
            Some("rates") => ("rates", &["kind", "as_of", "rates"]),
            _ => {
                return Err(Refused::Unreadable(
                    "a document is not a register, a statement, prices or rates".into(),
                ));
            }
        };
        if !signed.holds()? {
            return Err(Refused::BadSignature(format!(
                "the signature on the {kind} document does not fit what it says"
            )));
        }
        let at = Fields::of(&signed.document, kind, own)?;
        // A register speaks for one client and a statement for one bank,
        // so the key has to be that client's or that bank's.
        let speaker = match kind {
            "register" => Some(at.text("client")?),
            "statement" => Some(at.text("keeper")?),
            _ => None,
        };
        let who = trust
            .names(&signed.key, kind)
            .find(|name| speaker.is_none_or(|s| s == *name))
            .ok_or_else(|| {
                Refused::NotTrusted(format!(
                    "the {kind} document{} is signed with a key the trust file does not accept \
                     for it",
                    speaker.map_or(String::new(), |s| format!(" of {s}"))
                ))
            })?;
        let day = at.text("as_of")?;
        if day != as_of {
            return Err(Refused::WrongDay(format!(
                "the {kind} document from {who} is for {day}, and the claim for {as_of}"
            )));
        }
        self.sources.insert((kind.to_owned(), who.to_owned()));
        match kind {
            "register" => self.register(&at, client),
            "statement" => self.statement(&at),
            "prices" => self.prices(&at),
            _ => self.rates(&at),
        }
    }

    fn register(&mut self, at: &Fields<'_>, client: &str) -> Result<(), Refused> {
        let whose = at.text("client")?;
        if whose != client {
            return Err(Refused::Register(format!(
                "the register is {whose}'s, and the claim {client}'s"
            )));
        }
        let mut accounts = BTreeSet::new();
        for account in at.list("accounts")? {
            let at = Fields::of(account, "a registered account", &["keeper", "account"])?;
            accounts.insert((
                at.text("keeper")?.to_owned(),
                at.text("account")?.to_owned(),
            ));
        }
        if self.register.replace(accounts).is_some() {
            return Err(Refused::Register("there are two registers".into()));
        }
        Ok(())
    }

    fn statement(&mut self, at: &Fields<'_>) -> Result<(), Refused> {
        let (keeper, account) = (at.text("keeper")?, at.text("account")?);
        if !self
            .statements
            .insert((keeper.to_owned(), account.to_owned()))
        {
            return Err(Refused::StrayStatement(format!(
                "there are two statements for account {account} at {keeper}"
            )));
        }
        for (code, balance) in at.object("cash")? {
            let balance = balance
                .as_str()
                .ok_or_else(|| Refused::Unreadable("a cash balance is not text".into()))?;
            self.cash.push(amount(balance, currency(code)?)?);
        }
        for position in at.list("positions")? {
            let at = Fields::of(position, "a position", &["isin", "units"])?;
            let isin = at.text("isin")?;
            let units = Units::parse(at.text("units")?).map_err(arithmetic)?.0;
            if units < 0 {
                return Err(Refused::Unreadable(format!(
                    "{keeper} states less than nothing of {isin}, which is not handled here"
                )));
            }
            let held = self.units.entry(isin.to_owned()).or_default();
            *held = held.checked_add(units).ok_or(Refused::TooLarge)?;
        }
        Ok(())
    }

    fn prices(&mut self, at: &Fields<'_>) -> Result<(), Refused> {
        for price in at.list("prices")? {
            let at = Fields::of(price, "a price", &["isin", "price", "currency"])?;
            let isin = at.text("isin")?;
            let price = amount(at.text("price")?, currency(at.text("currency")?)?)?;
            if price.is_negative() {
                return Err(Refused::Unreadable(format!(
                    "the price of {isin} is negative"
                )));
            }
            if self.prices.insert(isin.to_owned(), price).is_some() {
                return Err(Refused::Reference(format!("{isin} is priced twice")));
            }
        }
        Ok(())
    }

    fn rates(&mut self, at: &Fields<'_>) -> Result<(), Refused> {
        for rate in at.list("rates")? {
            let at = Fields::of(rate, "a rate", &["from", "to", "rate"])?;
            let (from, to) = (currency(at.text("from")?)?, currency(at.text("to")?)?);
            let rate = Rate::parse(at.text("rate")?).map_err(arithmetic)?;
            if self.rates.insert((from, to), rate).is_some() {
                return Err(Refused::Reference(format!(
                    "the rate from {from} to {to} is given twice"
                )));
            }
        }
        Ok(())
    }

    fn convert(&self, m: Money, base: Currency) -> Result<Money, Refused> {
        // Nothing in a currency needs no rate to be worth nothing.
        if m.currency() == base || m.is_zero() {
            return Ok(Money::from_minor(m.minor(), base));
        }
        let rate = self.rates.get(&(m.currency(), base)).ok_or_else(|| {
            Refused::Reference(format!(
                "nobody gave a rate from {} to {base}",
                m.currency()
            ))
        })?;
        m.convert(*rate, base, Rounding::HalfEven)
            .map_err(arithmetic)
    }
}

fn arithmetic(e: MoneyError) -> Refused {
    match e {
        MoneyError::Overflow => Refused::TooLarge,
        other => Refused::Unreadable(format!("an amount cannot be read: {other}")),
    }
}

fn currency(code: &str) -> Result<Currency, Refused> {
    Currency::from_code(code)
        .ok_or_else(|| Refused::Unreadable(format!("`{code}` is not a currency known here")))
}

fn amount(text: &str, currency: Currency) -> Result<Money, Refused> {
    Money::parse(text, currency).map_err(arithmetic)
}
