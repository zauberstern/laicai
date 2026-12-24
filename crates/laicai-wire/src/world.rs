//! What the gateway knows before any agent asks: the cells it serves, the
//! securities they hold, how funds look through to issuers, and the book.

use std::collections::BTreeMap;

use laicai_book::PagedBook;
use laicai_core::{
    CellId, Currency, CustodianId, InstrumentId, IssuerId, Money, Ppb, Rate, TransferId,
};
use laicai_lens::Graph;
use laicai_lens::estate::Estate;
use laicai_lens::mandate::Rule;
use laicai_lens::returns::Timing;

/// A security, with what the gateway needs to value it and book its events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instrument {
    /// Display name, public reference data.
    pub name: String,
    /// ISIN, how agents refer to it.
    pub isin: String,
    /// Price of one unit.
    pub price: Money,
    /// Statutory dividend withholding.
    pub withholding: Ppb,
}

/// Something held that has no price: a buyout fund, a building, a stake
/// in a firm. It calls money and sends money back, and now and then
/// someone says what it is worth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivateHolding {
    /// Display name, public reference data.
    pub name: String,
    /// The currency it calls and pays in.
    pub currency: Currency,
    /// The accounts it is paid into, as IBANs without spaces. A call
    /// that asks for payment anywhere else waits for two people.
    pub pay_to: Vec<String>,
}

/// What a client's stake in a private holding was said to be worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// The day the figure is for, as `yyyymmdd`.
    pub date: u32,
    /// The figure.
    pub value: Money,
}

/// A family, foundation or other client: one isolation cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    /// Whom this cell belongs to. Sensitive: it never leaves the gateway.
    pub name: String,
    /// Further strings that must never appear in a response (account
    /// numbers, addresses). The scrubber refuses any answer containing one.
    pub sensitive: Vec<String>,
    /// Currency the client reports in.
    pub base: Currency,
}

/// What a custodian said about a cash movement besides its amount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Annotation {
    /// Counterparty account number. Sensitive; pseudonymised on the way out.
    pub counterparty: Option<String>,
    /// Free text. Untrusted; sealed in the vault on the way out.
    pub memo: Option<String>,
}

/// A notice somebody sent about a client's assets. Nothing is booked for
/// it: that is for an agent to propose and a person to post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    /// The day it came, as `yyyymmdd`.
    pub date: u32,
    /// The bank that sent it, where that is known.
    pub custodian: Option<CustodianId>,
    /// What it says. Untrusted; sealed in the vault on the way out.
    pub text: String,
}

/// What a portfolio was worth at one close, and what the client moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Valuation {
    /// The day, as `yyyymmdd`.
    pub date: u32,
    /// Value at the close.
    pub value: Money,
    /// Paid in (positive) or taken out (negative) that day.
    pub flow: Money,
}

/// A client's valuation history, as it stands and as it was last told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    /// The valuations as the books give them now, oldest first.
    pub known: Vec<Valuation>,
    /// The valuations behind the last report the client received. Where
    /// the two differ, something was restated, and the client is owed the
    /// difference in words.
    pub reported: Vec<Valuation>,
    /// Whether flows count from the open or the close of their day.
    pub flows_at: Timing,
}

/// One line of a client's investment guidelines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guideline {
    /// The line as the mandate words it, for reports.
    pub name: String,
    /// What it means.
    pub rule: Rule,
}

/// A currency hedge: its notional leaves one currency and joins another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrencyHedge {
    /// The currency sold forward.
    pub sold: String,
    /// The currency bought.
    pub bought: String,
    /// The notional, in the client's reporting currency.
    pub notional: Money,
}

/// Everything the gateway serves from.
#[derive(Debug)]
pub struct World {
    /// Clients by cell.
    pub clients: BTreeMap<CellId, Client>,
    /// Securities by id.
    pub instruments: BTreeMap<InstrumentId, Instrument>,
    /// Issuer names for exposure reports.
    pub issuers: BTreeMap<IssuerId, String>,
    /// Look-through graph: every instrument a cell can hold is a node.
    pub graph: Graph,
    /// Units of a client's base currency per unit of another currency.
    pub fx: BTreeMap<(Currency, Currency), Rate>,
    /// How issuers are classified, by dimension: `"country"`, `"sector"`,
    /// `"currency"`. An issuer missing from a dimension is reported as
    /// unclassified, never guessed.
    pub labels: BTreeMap<String, BTreeMap<IssuerId, String>>,
    /// Currency hedges in force, by cell.
    pub hedges: BTreeMap<CellId, Vec<CurrencyHedge>>,
    /// Valuation histories, by cell.
    pub history: BTreeMap<CellId, History>,
    /// Investment guidelines, by cell.
    pub mandates: BTreeMap<CellId, Vec<Guideline>>,
    /// Which cells own shares of which.
    pub estate: Estate,
    /// Holdings without a price. Their ids share a space with
    /// `instruments` and never collide with one.
    pub private: BTreeMap<InstrumentId, PrivateHolding>,
    /// What each client's private holdings were last said to be worth,
    /// oldest first.
    pub marks: BTreeMap<(CellId, InstrumentId), Vec<Mark>>,
    /// The banks that keep assets for this office's clients, by id. An
    /// office that does not record where things are kept has none.
    pub custodians: BTreeMap<CustodianId, String>,
    /// Custodian annotations on transfers.
    pub annotations: BTreeMap<TransferId, Annotation>,
    /// Notices received, by the client they concern.
    pub documents: BTreeMap<CellId, Vec<Document>>,
    /// The accounts banks keep for clients, as the banks' own files name
    /// them: whose each is, and at which bank.
    pub accounts: BTreeMap<String, (CellId, CustodianId)>,
    /// The ledger.
    pub book: PagedBook,
    /// Lines of the office file, by their place in it, that spend more than
    /// the file accounts for. They are in the commands that came with this
    /// and not in `book`: only a journal can know of a booking that paid
    /// for them, and without one this is an office that cannot be served.
    pub unfunded: Vec<String>,
}

impl World {
    /// Finds an instrument by ISIN.
    pub fn by_isin(&self, isin: &str) -> Option<(InstrumentId, &Instrument)> {
        self.instruments
            .iter()
            .find(|(_, i)| i.isin == isin)
            .map(|(id, i)| (*id, i))
    }
}
