//! The gate itself.
//!
//! A proposal goes in; one of three things comes out. It is refused with the
//! precise reason, or it is reserved in the book as a linked chain of pending
//! transfers awaiting a human, or (when everything is routine) reserved and
//! marked as such. Nothing the gate does posts value: posting is [`approve`],
//! and approving needs a human the policy accepts.
//!
//! The checks come from two places. Accounting gives the invariants: a
//! dividend's legs sum to its gross, capital cannot be returned beyond its
//! basis, a split conserves value. Extraction research gives the rest:
//! models misclassify corporate actions in characteristic ways (a return of
//! capital read as a dividend is the classic), so a proposal can carry a
//! second reading of the same document. The gate sends any disagreement to a
//! person, and any reader who agrees only with itself. See Hunter, Mapper
//! and friends in the `ExtractConf` line of work, and Tam et al., "Let Me
//! Speak Freely?" (2024) for why the readings may reason freely before they
//! are made to fit a form.

use std::collections::BTreeMap;

use laicai_book::{
    Account, Book, Command, Ledger, PendingState, Transfer, code, journal::encode_plainly,
};
use laicai_core::{
    AccountId, CellId, Currency, CustodianId, Digest, Domain, InstrumentId, Money, Ppb, Rounding,
    TransferId, Units, money::div_round,
};
use laicai_flow::{Action, Actor, Circumstances, Policy};

use crate::chart;
use crate::event::Event;

/// Reference data the gate trusts about a security.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Security {
    /// Currency it pays in.
    pub currency: Currency,
    /// Statutory withholding rate on its dividends, before any treaty relief.
    pub withholding: Ppb,
}

/// Tunables. The defaults are conservative on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Events above this many minor units always see a human.
    pub review_above: i128,
    /// Ticks a reservation waits for approval before lapsing.
    pub reservation_timeout: u64,
    /// The least confidence, in percent, an extractor may report in a
    /// field without the proposal going to a person.
    pub confident_from: u8,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            review_above: 10_000_000,
            reservation_timeout: 7 * 24 * 3600,
            confident_from: 90,
        }
    }
}

/// A booking an agent wants made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    /// The proposer's idempotency key; also seeds the transfer ids.
    pub id: u64,
    /// The cell to book in.
    pub cell: CellId,
    /// The custodian whose cash and holdings the event moves: a bank pays
    /// a dividend on what it keeps, into the account it keeps.
    pub at: CustodianId,
    /// Who proposed it.
    pub by: Actor,
    /// The reading the booking would follow.
    pub reading: Event,
    /// A second reading of the same source, if one was made, and by whom.
    pub second_reading: Option<Second>,
    /// Whether untrusted text (a memo, a scanned notice) shaped the proposal.
    pub steered_by_untrusted: bool,
    /// Fields whoever read the source document would not vouch for.
    pub doubts: Vec<Doubt>,
}

/// A second reading, and whose it is.
///
/// Two readings are worth more than one because two readers rarely make
/// the same mistake. One reader asked twice makes it twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Second {
    /// Who read the source this time.
    pub by: Actor,
    /// What they made of it.
    pub event: Event,
}

/// A field of a reading that its extractor could not stand behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// Other fields were tied to a place in the document; this one was not.
    Uncited(&'static str),
    /// The extractor's own confidence in the field, in percent, was below
    /// [`Config::confident_from`].
    Unsure(&'static str, u8),
}

/// Something the gate noticed. Each one either blocks the proposal or sends
/// it to a person; [`Finding::blocks`] says which.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// The instrument is not in the reference data.
    UnknownInstrument(InstrumentId),
    /// The event's currency is not the security's.
    WrongCurrency {
        /// What the security pays in.
        expected: Currency,
    },
    /// An amount that must be positive is not.
    NotPositive,
    /// The cell holds none of the instrument, so nothing can be owed on it.
    NoPosition(InstrumentId),
    /// A dividend from a security with statutory withholding shows none.
    WithholdingMissing {
        /// What the statutory rate gives.
        expected: Money,
    },
    /// Withholding is present but differs from the statutory rate; usually a
    /// treaty rate, occasionally a misread.
    WithholdingDiffers {
        /// What the statutory rate gives.
        expected: Money,
    },
    /// More withheld than paid.
    WithholdingExceedsGross,
    /// More capital returned than there is basis to return.
    BasisExceeded {
        /// Basis available after other open reservations.
        available: Money,
    },
    /// A split ratio of zero, or one that changes nothing.
    BadRatio,
    /// The stated cash in lieu is not what the ratio and price give.
    CashInLieuWrong {
        /// What the gate computes.
        expected: Money,
    },
    /// The client has promised nothing to this holding, or not in this
    /// currency.
    NoCommitment(InstrumentId),
    /// A call for more than is left of the promise.
    BeyondCommitment {
        /// What can still be called, after calls already waiting.
        unfunded: Money,
    },
    /// More marked recallable than was paid, or than was ever drawn.
    RecallExceeds {
        /// The most that could be called again.
        most: Money,
    },
    /// A purchase for more than the cash kept at that custodian.
    CashShort {
        /// Cash there, after what open reservations already claim.
        available: Money,
    },
    /// A sale of more units than the custodian keeps.
    BeyondPosition {
        /// Units there, after what open reservations already claim.
        held: Units,
    },
    /// The bank's charges are not less than what the sale fetched.
    CostsExceedProceeds,
    /// Another booking of this security's units or cost is still waiting
    /// for a person. A sale, a purchase and a split are worked out from
    /// the holding as it is, so they are proposed one at a time.
    AnotherWaits(InstrumentId),
    /// The two readings disagree.
    ReadingsDisagree,
    /// Only one reading was made.
    SingleReading,
    /// A second reading agrees, and it is the proposer's own.
    SameReader,
    /// Untrusted text shaped the proposal.
    UntrustedInfluence,
    /// Above the materiality threshold.
    Material,
    /// The extraction behind the proposal has a weak spot.
    Doubtful(Doubt),
}

impl Finding {
    /// Whether this finding refuses the proposal outright.
    pub fn blocks(&self) -> bool {
        !matches!(
            self,
            Finding::WithholdingDiffers { .. }
                | Finding::ReadingsDisagree
                | Finding::SingleReading
                | Finding::SameReader
                | Finding::UntrustedInfluence
                | Finding::Material
                | Finding::Doubtful(_)
        )
    }
}

/// Where a checked proposal goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Routine. Still reserved, still needs a human to post, but can be
    /// approved in bulk.
    Routine,
    /// Needs a person to look at the findings first.
    Review,
}

/// A proposal that passed every blocking check. Only [`check`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    proposal: Proposal,
    route: Route,
    findings: Vec<Finding>,
    accounts: Vec<Account>,
    transfers: Vec<Transfer>,
}

/// A refused proposal and every reason it was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// All findings, blocking or not, so the proposer can fix them at once.
    pub findings: Vec<Finding>,
}

/// The reservation a checked proposal turned into. Only [`Checked::reserve`]
/// makes one, and only [`Reserved::reopen`] makes it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reserved {
    proposal: Proposal,
    route: Route,
    legs: Vec<Transfer>,
}

/// Why an approval was turned down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Denied {
    /// The policies that said no; empty if none said yes.
    pub because: Vec<String>,
}

/// Checks a proposal against the book and the reference data.
pub fn check(
    book: &Book,
    securities: &BTreeMap<InstrumentId, Security>,
    config: &Config,
    proposal: Proposal,
) -> Result<Checked, Refused> {
    let mut work = Work {
        book,
        cell: proposal.cell,
        at: proposal.at,
        // The cell is part of the id: two clients' agents may both call
        // their first proposal number one. [`still_open`] reads it back.
        seed: (u128::from(proposal.cell.0) << 80) | (u128::from(proposal.id) << 16),
        findings: Vec::new(),
        accounts: Vec::new(),
        transfers: Vec::new(),
    };
    let event = &proposal.reading;
    work.book_event(securities, event);
    let Work {
        mut findings,
        accounts,
        mut transfers,
        ..
    } = work;

    match &proposal.second_reading {
        None => findings.push(Finding::SingleReading),
        Some(second) if second.event != *event => findings.push(Finding::ReadingsDisagree),
        Some(second) if second.by == proposal.by => findings.push(Finding::SameReader),
        Some(_) => {}
    }
    if proposal.steered_by_untrusted {
        findings.push(Finding::UntrustedInfluence);
    }
    findings.extend(proposal.doubts.iter().copied().map(Finding::Doubtful));
    if event.amount().minor().unsigned_abs() > config.review_above.unsigned_abs() {
        findings.push(Finding::Material);
    }

    if findings.iter().any(Finding::blocks) {
        return Err(Refused { findings });
    }
    let route = if findings.is_empty() {
        Route::Routine
    } else {
        Route::Review
    };
    let last = transfers.len().saturating_sub(1);
    for (i, t) in transfers.iter_mut().enumerate() {
        t.flags.pending = true;
        t.timeout = config.reservation_timeout;
        t.flags.linked = i < last;
        t.user_data = u128::from(proposal.id);
    }
    Ok(Checked {
        proposal,
        route,
        findings,
        accounts,
        transfers,
    })
}

impl Checked {
    /// Where it goes.
    pub fn route(&self) -> Route {
        self.route
    }

    /// The non-blocking findings a reviewer should see.
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }

    /// The transfers, already pending and linked.
    pub fn transfers(&self) -> &[Transfer] {
        &self.transfers
    }

    /// The command that opens the accounts the booking needs and the cell
    /// does not have yet: a first purchase of a security, or the first at
    /// this custodian. `None` when there is nothing to open. It is run
    /// before [`Checked::reserve`], and holds no value whether or not the
    /// booking is ever approved.
    pub fn opens(&self, now: u64) -> Option<Command> {
        (!self.accounts.is_empty()).then(|| Command::CreateAccounts {
            now,
            accounts: self.accounts.clone(),
        })
    }

    /// The command that reserves the booking, and the handle to approve it by.
    /// The book can still refuse (a concurrent reservation may have used the
    /// same cash); the caller submits the command and checks the reply.
    pub fn reserve(self, now: u64) -> (Command, Reserved) {
        let command = Command::CreateTransfers {
            now,
            transfers: self.transfers.clone(),
        };
        (
            command,
            Reserved {
                proposal: self.proposal,
                route: self.route,
                legs: self.transfers,
            },
        )
    }
}

impl Reserved {
    /// Whether the book still holds this reservation: not posted, voided or
    /// lapsed.
    #[must_use]
    pub fn is_open(&self, book: &Book) -> bool {
        self.legs
            .iter()
            .any(|leg| book.pending_state(leg.id) == Some(PendingState::Open))
    }

    /// The proposal behind the reservation.
    pub fn proposal(&self) -> &Proposal {
        &self.proposal
    }

    /// Where it was routed.
    pub fn route(&self) -> Route {
        self.route
    }
}

/// Turns a reservation into posted value, if `approver` may.
///
/// The policy hears who proposed it and whether untrusted text was involved;
/// `reviewed` is the approver's statement that they read the findings. The
/// default policy refuses self-approval and unreviewed untrusted input, the
/// two Clark-Wilson rules that matter most here
/// (<https://doi.org/10.1109/SP.1987.10001>).
pub fn approve(
    policy: &Policy,
    reserved: &Reserved,
    approver: &Actor,
    reviewed: bool,
    now: u64,
) -> Result<Command, Denied> {
    let why = Circumstances {
        proposer: Some(reserved.proposal.by.clone()),
        steered_by_untrusted: reserved.proposal.steered_by_untrusted,
        reviewed,
    };
    let verdict = policy.decide(approver, Action::PostBooking, reserved.proposal.cell, &why);
    if !verdict.allowed {
        return Err(Denied {
            because: verdict.because,
        });
    }
    Ok(reserved.resolve(now, true))
}

impl Reserved {
    /// Releases the reservation: the reviewer said no. Declining moves no
    /// value, so unlike [`approve`] it asks the policy nothing; whoever holds
    /// the reservation may let it go. The gateway reaches this from its
    /// host-side `decide`, which is not a tool an agent can call.
    pub fn decline(&self, now: u64) -> Command {
        self.resolve(now, false)
    }

    fn resolve(&self, now: u64, post: bool) -> Command {
        resolve(&self.legs, now, post)
    }

    /// A digest of exactly what was reserved, to be kept with the proposal
    /// wherever that is recorded. [`Reserved::reopen`] asks for it back.
    pub fn sealed(&self) -> Digest {
        sealed(&self.legs)
    }

    /// Takes up a reservation again after a restart: `legs` as the book
    /// still holds them, the proposal as it was recorded, and the digest
    /// recorded with it. `None` if the legs are not the ones that were
    /// reserved then, in which case nobody should approve them now.
    pub fn reopen(
        proposal: Proposal,
        route: Route,
        legs: Vec<Transfer>,
        recorded: Digest,
    ) -> Option<Reserved> {
        (sealed(&legs) == recorded).then_some(Reserved {
            proposal,
            route,
            legs,
        })
    }
}

/// The legs of every reservation `book` still holds, by the cell and the
/// proposal they belong to.
pub fn still_open(book: &Book) -> BTreeMap<(CellId, u64), Vec<Transfer>> {
    let mut open: BTreeMap<(CellId, u64), Vec<Transfer>> = BTreeMap::new();
    for leg in book.open_reservations() {
        let low = |bits: u128| u64::try_from(bits & u128::from(u64::MAX)).ok();
        let (cell, id) = (low(leg.id.0 >> 80), low(leg.id.0 >> 16));
        if let (Some(cell), Some(id)) = (cell.and_then(|c| u32::try_from(c).ok()), id) {
            open.entry((CellId(cell), id))
                .or_default()
                .push(leg.clone());
        }
    }
    open
}

/// Lets go of legs nobody can explain. There is no way to post them: that
/// takes a [`Reserved`], and a [`Reserved`] takes a proposal.
pub fn release(legs: &[Transfer], now: u64) -> Command {
    resolve(legs, now, false)
}

fn sealed(legs: &[Transfer]) -> Digest {
    // When the book took them is the book's to say, and not part of what
    // was asked of it.
    let mut transfers = legs.to_vec();
    for leg in &mut transfers {
        leg.timestamp = 0;
    }
    Domain::ReservedLegs.hash(&encode_plainly(&Command::CreateTransfers {
        now: 0,
        transfers,
    }))
}

fn resolve(legs: &[Transfer], now: u64, post: bool) -> Command {
    let last = legs.len().saturating_sub(1);
    let transfers = legs
        .iter()
        .enumerate()
        .map(|(i, leg)| {
            // The resolving transfer names the same accounts and ledger as
            // the reservation; the book checks that they match.
            let mut t = Transfer::new(
                TransferId(leg.id.0 | (1 << 127)),
                leg.debit,
                leg.credit,
                0,
                leg.ledger,
                leg.effective,
            )
            .with_code(leg.code)
            .with_user_data(leg.user_data);
            t.pending_id = Some(leg.id);
            t.flags.post_pending = post;
            t.flags.void_pending = !post;
            t.flags.linked = i < last;
            t
        })
        .collect();
    Command::CreateTransfers { now, transfers }
}

/// The state of one check: findings so far and the legs being built.
struct Work<'a> {
    book: &'a Book,
    cell: CellId,
    at: CustodianId,
    seed: u128,
    findings: Vec<Finding>,
    accounts: Vec<Account>,
    transfers: Vec<Transfer>,
}

impl Work<'_> {
    /// Adds a leg moving `amount` from `debit` to `credit`; zero legs are
    /// dropped so that, say, a dividend without withholding has one leg.
    fn leg(
        &mut self,
        debit: AccountId,
        credit: AccountId,
        amount: i128,
        ledger: Ledger,
        why: u16,
        effective: u32,
    ) {
        if let Ok(amount) = u128::try_from(amount)
            && amount > 0
        {
            let id = TransferId(self.seed | (self.transfers.len() as u128 + 1));
            self.transfers
                .push(Transfer::new(id, debit, credit, amount, ledger, effective).with_code(why));
        }
    }

    fn security(
        &mut self,
        securities: &BTreeMap<InstrumentId, Security>,
        instrument: InstrumentId,
        currency: Currency,
    ) -> Option<Security> {
        let Some(sec) = securities.get(&instrument).copied() else {
            self.findings.push(Finding::UnknownInstrument(instrument));
            return None;
        };
        if sec.currency != currency {
            self.findings.push(Finding::WrongCurrency {
                expected: sec.currency,
            });
            return None;
        }
        Some(sec)
    }

    /// Works out the legs of `event`, or the findings that stand in its way.
    fn book_event(&mut self, securities: &BTreeMap<InstrumentId, Security>, event: &Event) {
        match *event {
            Event::Dividend {
                instrument,
                gross,
                withheld,
                effective,
            } => {
                if let Some(sec) = self.security(securities, instrument, gross.currency()) {
                    self.dividend(sec, instrument, gross, withheld, effective);
                }
            }
            Event::ReturnOfCapital {
                instrument,
                amount,
                effective,
            } => {
                if let Some(sec) = self.security(securities, instrument, amount.currency()) {
                    self.return_of_capital(sec, instrument, amount, effective);
                }
            }
            Event::Split {
                instrument,
                from,
                to,
                price,
                cash_in_lieu,
                effective,
            } => {
                if let Some(sec) = self.security(securities, instrument, price.currency()) {
                    self.split(sec, instrument, (from, to), price, cash_in_lieu, effective);
                }
            }
            Event::Fee { amount, effective } => self.fee(amount, effective),
            Event::CapitalCall {
                fund,
                amount,
                effective,
            } => self.capital_call(fund, amount, effective),
            Event::Distribution {
                fund,
                amount,
                recallable,
                effective,
            } => self.distribution(fund, amount, recallable, effective),
            Event::Purchase {
                instrument,
                units,
                amount,
                costs,
                effective,
            } => {
                if let Some(sec) = self.security(securities, instrument, amount.currency()) {
                    self.purchase(sec, instrument, units, (amount, costs), effective);
                }
            }
            Event::Sale {
                instrument,
                units,
                amount,
                costs,
                effective,
            } => {
                if let Some(sec) = self.security(securities, instrument, amount.currency()) {
                    self.sale(sec, instrument, units, (amount, costs), effective);
                }
            }
        }
    }

    /// Units the custodian keeps for the cell, net of units already
    /// reserved elsewhere.
    fn held(&mut self, instrument: InstrumentId) -> i128 {
        let units = available(
            self.book,
            chart::position_at(self.cell, self.at, instrument),
        );
        if units <= 0 {
            self.findings.push(Finding::NoPosition(instrument));
        }
        units
    }

    fn dividend(
        &mut self,
        sec: Security,
        instrument: InstrumentId,
        gross: Money,
        withheld: Money,
        effective: u32,
    ) {
        self.held(instrument);
        if withheld.currency() != sec.currency {
            self.findings.push(Finding::WrongCurrency {
                expected: sec.currency,
            });
            return;
        }
        if gross.minor() <= 0 || withheld.minor() < 0 {
            self.findings.push(Finding::NotPositive);
        } else if withheld.minor() > gross.minor() {
            self.findings.push(Finding::WithholdingExceedsGross);
        } else {
            let expected = gross
                .scale(sec.withholding, Rounding::HalfEven)
                .unwrap_or(gross);
            if withheld.is_zero() && !expected.is_zero() {
                self.findings.push(Finding::WithholdingMissing { expected });
            } else if withheld != expected {
                self.findings.push(Finding::WithholdingDiffers { expected });
            }
        }
        let money = Ledger::currency(sec.currency);
        let income = chart::account(self.cell, money, code::INCOME, instrument.0);
        let tax = chart::account(self.cell, money, code::TAX_WITHHELD, instrument.0);
        let cash = chart::cash_at(self.cell, self.at, sec.currency);
        self.leg(
            income,
            cash,
            gross.minor().saturating_sub(withheld.minor()),
            money,
            code::INCOME,
            effective,
        );
        self.leg(
            income,
            tax,
            withheld.minor(),
            money,
            code::TAX_WITHHELD,
            effective,
        );
    }

    fn return_of_capital(
        &mut self,
        sec: Security,
        instrument: InstrumentId,
        amount: Money,
        effective: u32,
    ) {
        self.held(instrument);
        let basis = chart::cost_basis(self.cell, sec.currency, instrument);
        let available = Money::from_minor(available(self.book, basis), sec.currency);
        if amount.minor() <= 0 {
            self.findings.push(Finding::NotPositive);
        } else if amount.minor() > available.minor() {
            self.findings.push(Finding::BasisExceeded { available });
        }
        let cash = chart::cash_at(self.cell, self.at, sec.currency);
        self.leg(
            basis,
            cash,
            amount.minor(),
            Ledger::currency(sec.currency),
            code::COST_BASIS,
            effective,
        );
    }

    fn split(
        &mut self,
        sec: Security,
        instrument: InstrumentId,
        (from, to): (u32, u32),
        price: Money,
        stated: Money,
        effective: u32,
    ) {
        if self.another_waits(sec.currency, instrument) {
            return;
        }
        let units = self.held(instrument);
        if price.minor() <= 0 {
            self.findings.push(Finding::NotPositive);
        }
        let Some((whole, cash)) = (from != to)
            .then(|| split(units, from, to, price))
            .flatten()
        else {
            self.findings.push(Finding::BadRatio);
            return;
        };
        if cash != stated {
            self.findings
                .push(Finding::CashInLieuWrong { expected: cash });
        }
        let shares = Ledger::instrument(instrument);
        let outside = chart::account(self.cell, shares, code::EXTERNAL, 0);
        let mine = chart::position_at(self.cell, self.at, instrument);
        if whole > units {
            self.leg(
                outside,
                mine,
                whole - units,
                shares,
                code::POSITION,
                effective,
            );
        } else {
            self.leg(
                mine,
                outside,
                units - whole,
                shares,
                code::POSITION,
                effective,
            );
        }
        let money = Ledger::currency(sec.currency);
        let gains = chart::account(self.cell, money, code::GAINS, 0);
        self.leg(
            gains,
            chart::cash_at(self.cell, self.at, sec.currency),
            cash.minor(),
            money,
            code::GAINS,
            effective,
        );
    }

    fn fee(&mut self, amount: Money, effective: u32) {
        if amount.minor() <= 0 {
            self.findings.push(Finding::NotPositive);
        }
        let money = Ledger::currency(amount.currency());
        let fees = chart::account(self.cell, money, code::FEES, 0);
        self.leg(
            chart::cash_at(self.cell, self.at, amount.currency()),
            fees,
            amount.minor(),
            money,
            code::FEES,
            effective,
        );
    }
}

impl Work<'_> {
    /// Whether the cell has a commitment to `fund` in `currency`; a
    /// finding if not.
    fn committed(&mut self, fund: InstrumentId, currency: Currency) -> bool {
        let unfunded = chart::account(
            self.cell,
            Ledger::currency(currency),
            code::UNFUNDED,
            fund.0,
        );
        let known = self.book.account(unfunded).is_some();
        if !known {
            self.findings.push(Finding::NoCommitment(fund));
        }
        known
    }

    /// Cash to the holding, and the same amount off what is still
    /// promised. The second leg is not money moving; it is the promise
    /// being used up, kept in the book so that it cannot be used twice.
    fn capital_call(&mut self, fund: InstrumentId, amount: Money, effective: u32) {
        let currency = amount.currency();
        if !self.committed(fund, currency) {
            return;
        }
        let money = Ledger::currency(currency);
        let of = |code| chart::account(self.cell, money, code, fund.0);
        let unfunded = Money::from_minor(available(self.book, of(code::UNFUNDED)), currency);
        if amount.minor() <= 0 {
            self.findings.push(Finding::NotPositive);
        } else if amount.minor() > unfunded.minor() {
            self.findings.push(Finding::BeyondCommitment { unfunded });
        }
        let (paid_in, promise, drawn) = (of(code::PAID_IN), of(code::UNFUNDED), of(code::DRAWN));
        let cash = chart::cash_at(self.cell, self.at, currency);
        self.leg(
            cash,
            paid_in,
            amount.minor(),
            money,
            code::PAID_IN,
            effective,
        );
        self.leg(
            promise,
            drawn,
            amount.minor(),
            money,
            code::DRAWN,
            effective,
        );
    }

    /// Cash from the holding; what is recallable goes back onto the
    /// promise.
    fn distribution(
        &mut self,
        fund: InstrumentId,
        amount: Money,
        recallable: Money,
        effective: u32,
    ) {
        let currency = amount.currency();
        if !self.committed(fund, currency) {
            return;
        }
        let money = Ledger::currency(currency);
        let of = |code| chart::account(self.cell, money, code, fund.0);
        let drawn = available(self.book, of(code::DRAWN));
        let most = Money::from_minor(amount.minor().min(drawn).max(0), currency);
        if amount.minor() <= 0 || recallable.minor() < 0 {
            self.findings.push(Finding::NotPositive);
        } else if recallable.currency() != currency {
            self.findings
                .push(Finding::WrongCurrency { expected: currency });
        } else if recallable.minor() > most.minor() {
            self.findings.push(Finding::RecallExceeds { most });
        }
        let (distributed, promise, used) =
            (of(code::DISTRIBUTED), of(code::UNFUNDED), of(code::DRAWN));
        let cash = chart::cash_at(self.cell, self.at, currency);
        self.leg(
            distributed,
            cash,
            amount.minor(),
            money,
            code::DISTRIBUTED,
            effective,
        );
        self.leg(
            used,
            promise,
            recallable.minor(),
            money,
            code::UNFUNDED,
            effective,
        );
    }
}

impl Work<'_> {
    /// The checks a purchase and a sale share. `false` if the figures are
    /// not ones a booking can be built from.
    fn trade_figures(&mut self, sec: Security, units: Units, amount: Money, costs: Money) -> bool {
        if costs.currency() != sec.currency {
            self.findings.push(Finding::WrongCurrency {
                expected: sec.currency,
            });
            return false;
        }
        if units.0 <= 0 || amount.minor() <= 0 || costs.minor() < 0 {
            self.findings.push(Finding::NotPositive);
            return false;
        }
        true
    }

    /// Whether a booking of `instrument`'s units, at any custodian, or of
    /// its cost is still waiting. Says so in the findings if one is.
    fn another_waits(&mut self, currency: Currency, instrument: InstrumentId) -> bool {
        let shares = Ledger::instrument(instrument);
        let basis = chart::cost_basis(self.cell, currency, instrument);
        let waits = self
            .book
            .accounts_between(chart::of(self.cell))
            .filter(|a| (a.code == code::POSITION && a.ledger == shares) || a.id == basis)
            .any(|a| a.debits_pending > 0 || a.credits_pending > 0);
        if waits {
            self.findings.push(Finding::AnotherWaits(instrument));
        }
        waits
    }

    /// Notes the accounts the cell lacks for holding `instrument` at this
    /// custodian: the security's own, and none that the cell's currency
    /// needs. Cash is never among them: a custodian the client has no
    /// cash at cannot have sold them anything.
    fn open(&mut self, currency: Currency, instrument: InstrumentId) {
        let mut wanted = chart::open(self.cell, currency, &[instrument]);
        if self.at != CustodianId::HOUSE {
            wanted.extend(chart::custody(self.cell, self.at, currency, &[instrument]));
        }
        for account in wanted {
            let its_own = account.ledger == Ledger::instrument(instrument)
                || chart::sub_of(account.id) == instrument;
            if its_own
                && account.code != code::CASH
                && self.book.account(account.id).is_none()
                && self.accounts.iter().all(|a| a.id != account.id)
            {
                self.accounts.push(account);
            }
        }
    }

    /// Units in, and cash out into what they cost. The bank's charges are
    /// part of the cost: that is what the units cost the client, and what
    /// a later sale is measured against.
    fn purchase(
        &mut self,
        sec: Security,
        instrument: InstrumentId,
        units: Units,
        (amount, costs): (Money, Money),
        effective: u32,
    ) {
        if !self.trade_figures(sec, units, amount, costs)
            || self.another_waits(sec.currency, instrument)
        {
            return;
        }
        let Ok(total) = amount.checked_add(costs) else {
            self.findings.push(Finding::NotPositive);
            return;
        };
        let cash = chart::cash_at(self.cell, self.at, sec.currency);
        let there = available(self.book, cash).max(0);
        if total.minor() > there {
            self.findings.push(Finding::CashShort {
                available: Money::from_minor(there, sec.currency),
            });
        }
        self.open(sec.currency, instrument);
        let shares = Ledger::instrument(instrument);
        self.leg(
            chart::account(self.cell, shares, code::EXTERNAL, 0),
            chart::position_at(self.cell, self.at, instrument),
            units.0,
            shares,
            code::POSITION,
            effective,
        );
        self.leg(
            cash,
            chart::cost_basis(self.cell, sec.currency, instrument),
            total.minor(),
            Ledger::currency(sec.currency),
            code::COST_BASIS,
            effective,
        );
    }

    /// Units out, their share of the cost out with them, and the
    /// difference to what they fetched as a gain or a loss.
    ///
    /// Cost is kept per security and not per lot, so the units sold take
    /// the average: `cost · sold / held`, rounded half-even, where `held`
    /// counts every custodian, since the cost does too. Selling the last
    /// unit takes the last cent, so no cost is left behind without units.
    fn sale(
        &mut self,
        sec: Security,
        instrument: InstrumentId,
        units: Units,
        (amount, costs): (Money, Money),
        effective: u32,
    ) {
        if !self.trade_figures(sec, units, amount, costs)
            || self.another_waits(sec.currency, instrument)
        {
            return;
        }
        if costs.minor() >= amount.minor() {
            self.findings.push(Finding::CostsExceedProceeds);
            return;
        }
        let here = self.held(instrument);
        if here <= 0 {
            return;
        }
        if units.0 > here {
            self.findings
                .push(Finding::BeyondPosition { held: Units(here) });
            return;
        }
        let shares = Ledger::instrument(instrument);
        let everywhere: i128 = self
            .book
            .accounts_between(chart::of(self.cell))
            .filter(|a| a.code == code::POSITION && a.ledger == shares)
            .map(|a| available(self.book, a.id).max(0))
            .sum();
        let basis = chart::cost_basis(self.cell, sec.currency, instrument);
        let cost = available(self.book, basis).max(0);
        let released = if units.0 >= everywhere {
            cost
        } else {
            let Some(product) = cost.checked_mul(units.0) else {
                self.findings.push(Finding::NotPositive);
                return;
            };
            div_round(product, everywhere, Rounding::HalfEven)
        };
        let net = amount.minor() - costs.minor();
        let money = Ledger::currency(sec.currency);
        let cash = chart::cash_at(self.cell, self.at, sec.currency);
        let gains = chart::account(self.cell, money, code::GAINS, 0);
        self.leg(
            chart::position_at(self.cell, self.at, instrument),
            chart::account(self.cell, shares, code::EXTERNAL, 0),
            units.0,
            shares,
            code::POSITION,
            effective,
        );
        self.leg(
            basis,
            cash,
            released.min(net),
            money,
            code::COST_BASIS,
            effective,
        );
        // A gain comes in beside the cost; a loss is cost that came back
        // as nothing.
        self.leg(gains, cash, net - released, money, code::GAINS, effective);
        self.leg(basis, gains, released - net, money, code::GAINS, effective);
    }
}

/// A holding's credit balance less what open reservations already claim.
fn available(book: &Book, account: AccountId) -> i128 {
    book.account(account).map_or(0, |a| {
        let credits = i128::try_from(a.credits_posted).unwrap_or(i128::MAX);
        let debits = i128::try_from(a.debits_posted + a.debits_pending).unwrap_or(i128::MAX);
        credits - debits
    })
}

/// Whole units after the split, and the cash owed for the fraction.
///
/// Units are micro-units ([`Units`]). New units are `units · to / from`,
/// floored to the micro-unit; the dust below a micro-unit is not paid for,
/// which no custodian does either. The fraction of a whole unit is sold at
/// the post-split price `price · from / to`, rounded half-even to the minor
/// unit, in one division so no intermediate rounding creeps in.
pub fn split(units: i128, from: u32, to: u32, price: Money) -> Option<(i128, Money)> {
    if from == 0 || to == 0 {
        return None;
    }
    let (from, to) = (i128::from(from), i128::from(to));
    let after = units.checked_mul(to)? / from;
    let whole = after - after % Units::ONE.0;
    let fraction = after - whole;
    let cash = div_round(
        fraction.checked_mul(price.minor())?.checked_mul(from)?,
        to * Units::ONE.0,
        Rounding::HalfEven,
    );
    Some((whole, Money::from_minor(cash, price.currency())))
}
