//! A circle of parties who owe each other, kept in a book, in one cell.
//!
//! - **An open debt is one open reservation** with the debt's number, so the
//!   book alone says what is owed ([`Circle::open_debts`]).
//! - **A clearing is one linked chain, or several that are each fair**
//!   ([`split`]). A chain settles what is cancelled of each debt, reserves
//!   the rest again, and sets every party's two sides against each other,
//!   with cash for a difference.
//! - **The book holds a clearing to what was settled.** It refuses a chain
//!   that sets off too much. One that sets off too little leaves a side
//!   uneven, which [`Circle::check`] sees on a copy before a clearing is
//!   written, and whenever the book is opened.

use core::fmt;
use std::collections::BTreeMap;

use laicai_book::{Account, Book, Command, Ledger, Transfer, code as account};
use laicai_core::{AccountId, CellId, Currency, Digest, Domain, TransferId, day_number};
use laicai_flow::{Action, Actor, Circumstances, Policy};

use super::certificate::{Clearing, Fault, Total, verify};
use super::{
    Debt, Failed, Part, Purse, Settled, Unfit, Unsplit, clear, fails, just_enough, lend,
    oldest_first, reach, settle, split, verify_oldest,
};
use crate::chart;

/// The codes a circle writes into the book.
pub mod code {
    /// An account: what a party owes. Settled debts on its debit side, what
    /// they were paid with on its credit side.
    pub const OWES: u16 = 60;
    /// An account: what a party is owed.
    pub const OWED: u16 = 61;
    /// A transfer: the reservation that is a debt still open.
    pub const DEBT: u16 = 60;
    /// A transfer: some or all of a debt, cancelled.
    pub const CANCELLED: u16 = 61;
    /// A transfer: a party's two sides set against each other.
    pub const SET_OFF: u16 = 62;
    /// A transfer: cash a party brought, or was paid.
    pub const CASH: u16 = 63;
}

/// The most transfers one clearing may take. They have to fit in one frame
/// of the journal, or they could not be booked all or none.
pub const MAX_CHAIN: usize = 70_000;

/// The most chains one clearing may take.
pub const MAX_PARTS: usize = 256;

/// How many accounts or debts go into the journal in one command.
const BATCH: usize = 10_000;

/// Who owes whom in one currency, in one cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Circle {
    /// The cell every account of the circle is in.
    pub cell: CellId,
    /// What is owed.
    pub currency: Currency,
}

/// A debt with a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owed {
    /// The debt's own number, never used twice.
    pub number: u64,
    /// Who owes, by their number in the circle, which is never nought.
    pub from: u32,
    /// Who is owed.
    pub to: u32,
    /// How much, in minor units.
    pub amount: u64,
    /// Since when (`yyyymmdd`).
    pub since: u32,
}

/// What cash from outside would do; see [`Circle::helps`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Helps {
    /// By party: how many debts the first unit it brings would go through.
    /// The cash of whoever is not here would cancel nothing.
    pub first: BTreeMap<u32, u32>,
    /// What is cancelled if nobody brings any.
    pub without: Total,
    /// What is cancelled if everybody asked about does.
    pub with: Total,
    /// Who brings how much, or is lent how much.
    pub cash: BTreeMap<u32, u64>,
    /// By party that brings its own: what is cancelled if only all the
    /// others do.
    pub beside: BTreeMap<u32, Total>,
}

/// What is wrong with a book that should hold a circle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broken {
    /// This reservation is not a debt between two parties.
    Reservation(TransferId),
    /// Something was settled on this account and not set off.
    Uneven(AccountId),
    /// Two open reservations are the same debt.
    Twice(u64),
}

impl Circle {
    fn ledger(&self) -> Ledger {
        Ledger::currency(self.currency)
    }

    /// The account of what a party owes.
    #[must_use]
    pub fn owes(&self, party: u32) -> AccountId {
        chart::account(self.cell, self.ledger(), code::OWES, party)
    }

    /// The account of what a party is owed.
    #[must_use]
    pub fn owed(&self, party: u32) -> AccountId {
        chart::account(self.cell, self.ledger(), code::OWED, party)
    }

    /// Where cash comes from and goes to.
    #[must_use]
    pub fn outside(&self) -> AccountId {
        chart::account(self.cell, self.ledger(), account::EXTERNAL, 0)
    }

    /// Whether an account is one of this circle's.
    #[must_use]
    pub fn has(&self, account: &Account) -> bool {
        let known = [account::EXTERNAL, code::OWES, code::OWED].contains(&account.code);
        let ledger = account.ledger == self.ledger();
        known && ledger && chart::of(self.cell).contains(&account.id)
    }

    /// The commands that give these parties the accounts they need and
    /// `book` does not have, if any.
    #[must_use]
    pub fn admit(&self, book: &Book, now: u64, parties: &[u32]) -> Vec<Command> {
        let plain = |id, code| Account::new(id, self.cell, self.ledger(), code);
        let mut accounts = vec![plain(self.outside(), account::EXTERNAL)];
        for party in parties {
            let mut owes = plain(self.owes(*party), code::OWES);
            owes.flags.credits_must_not_exceed_debits = true;
            accounts.push(owes);
            accounts.push(plain(self.owed(*party), code::OWED).non_negative());
        }
        accounts.retain(|a| book.account(a.id).is_none());
        batches(book, now, &accounts)
            .map(|(now, accounts)| Command::CreateAccounts { now, accounts })
            .collect()
    }

    /// The commands that put debts into the book, one after another; see
    /// [`Circle::owe`].
    #[must_use]
    pub fn enter(&self, book: &Book, now: u64, debts: &[Owed]) -> Vec<Command> {
        let transfers: Vec<Transfer> = debts.iter().map(|d| self.owe(d)).collect();
        batches(book, now, &transfers)
            .map(|(now, transfers)| Command::CreateTransfers { now, transfers })
            .collect()
    }

    /// The transfer that puts a debt into the book. The book refuses a
    /// number it has seen before, and a party it does not know.
    #[must_use]
    pub fn owe(&self, debt: &Owed) -> Transfer {
        self.reserve(self.debt_id(debt.number), debt)
    }

    /// The transfer a debt was put into the book with, if there was one.
    #[must_use]
    pub fn known(&self, book: &Book, number: u64) -> Option<Transfer> {
        book.transfer(self.debt_id(number))
    }

    /// Ids of debts have the two highest bits 01, ids that a clearing makes
    /// have 10. A proposal of the gate's has neither unless its cell is
    /// numbered above two thousand million million.
    fn debt_id(&self, number: u64) -> TransferId {
        TransferId(1 << 126 | u128::from(self.cell.0) << 64 | u128::from(number))
    }

    fn reserve(&self, id: TransferId, debt: &Owed) -> Transfer {
        let (from, to) = (self.owes(debt.from), self.owed(debt.to));
        let amount = u128::from(debt.amount);
        Transfer::new(id, from, to, amount, self.ledger(), debt.since)
            .pending(0)
            .with_code(code::DEBT)
            .with_user_data(debt.number.into())
    }

    /// Every debt still open, by number, and the reservation it is.
    pub fn open_debts(&self, book: &Book) -> Result<BTreeMap<u64, (Owed, TransferId)>, Broken> {
        let mut open = BTreeMap::new();
        for t in book.open_reservations() {
            if t.code != code::DEBT || !chart::of(self.cell).contains(&t.debit) {
                continue;
            }
            let debt = self.read(&t).ok_or(Broken::Reservation(t.id))?;
            if open.insert(debt.number, (debt, t.id)).is_some() {
                return Err(Broken::Twice(debt.number));
            }
        }
        Ok(open)
    }

    /// The debt an open reservation is, if it is one.
    fn read(&self, t: &Transfer) -> Option<Owed> {
        let party = |id: AccountId| chart::sub_of(id).0;
        let debt = Owed {
            number: u64::try_from(t.user_data).ok()?,
            from: party(t.debit),
            to: party(t.credit),
            amount: u64::try_from(t.amount).ok()?,
            since: t.effective,
        };
        // One that lapsed would be a debt that went away by itself.
        let ours = self.reserve(t.id, &debt);
        let same = ours.debit == t.debit && ours.credit == t.credit && ours.ledger == t.ledger;
        (same && t.timeout == 0 && debt.from != debt.to).then_some(debt)
    }

    /// Whether `book` holds a sound circle: every open debt can be read, and
    /// no clearing has left anything on either side of anybody.
    pub fn check(&self, book: &Book) -> Result<(), Broken> {
        self.open_debts(book)?;
        let even = |a: &&Account| a.debits_posted != a.credits_posted;
        match book.accounts_between(chart::of(self.cell)).find(even) {
            Some(uneven) => Err(Broken::Uneven(uneven.id)),
            None => Ok(()),
        }
    }

    /// The fewest payments that would settle everything open, if everybody
    /// agreed to deal with others than they did. Nothing if one of them would
    /// be more than can be counted.
    ///
    /// # Errors
    ///
    /// The book does not hold a sound circle.
    pub fn settled(&self, book: &Book) -> Result<Option<Settled>, Broken> {
        let mut net: BTreeMap<u32, i128> = BTreeMap::new();
        for (debt, _) in self.open_debts(book)?.values() {
            *net.entry(debt.from).or_default() += i128::from(debt.amount);
            *net.entry(debt.to).or_default() -= i128::from(debt.amount);
        }
        Ok(settle(&net))
    }

    /// What comes of it if party `first` pays nothing. Everybody is taken to
    /// have just enough as long as everybody pays, and `more` on top.
    ///
    /// # Errors
    ///
    /// The book does not hold a sound circle.
    pub fn if_fails(
        &self,
        book: &Book,
        first: u32,
        more: &BTreeMap<u32, u64>,
    ) -> Result<Failed, Broken> {
        let open = self.open_debts(book)?.into_values();
        let debts: Vec<Owed> = open.map(|(debt, _)| debt).collect();
        let question = Question::of(&debts, &[]);
        let mut own = just_enough(question.parties(), &question.debts);
        for (own, party) in own.iter_mut().zip(&question.parties) {
            *own = own.saturating_add(more.get(party).copied().unwrap_or(0));
        }
        let Ok(first) = question.parties.binary_search(&first) else {
            return Ok(Failed {
                whole: true,
                ..Failed::default()
            });
        };
        let first = [u32::try_from(first).unwrap_or(u32::MAX)];
        // More than can be counted is not come to rest.
        let found = fails(question.parties(), &question.debts, &own, &first);
        let found = found.unwrap_or_default();
        let name = |of: BTreeMap<u32, u64>| {
            let named = of.into_iter();
            named
                .map(|(at, n)| (question.parties[at as usize], n))
                .collect()
        };
        Ok(Failed {
            cannot_pay: name(found.cannot_pay),
            lost: name(found.lost),
            at_most: found.at_most,
            whole: found.whole,
        })
    }

    /// What cash from outside would add to the most that can be cancelled:
    /// for everybody the first unit of it, and what these parties would bring,
    /// together and each beside the others; or whom to lend a sum so that it
    /// cancels the most. Nothing is proposed.
    ///
    /// # Errors
    ///
    /// The book does not hold a sound circle, the debts are too large to
    /// count, or somebody in `cash` is a stranger or brings none.
    pub fn helps(
        &self,
        book: &Book,
        cash: &BTreeMap<u32, u64>,
        lent: Option<u64>,
    ) -> Result<Helps, NotProposed> {
        let stranger = |party: &&u32| book.account(self.owes(**party)).is_none();
        if let Some(party) = cash.keys().find(stranger) {
            return Err(NotProposed::Cash(*party));
        }
        let open = self.open_debts(book).map_err(NotProposed::Broken)?;
        let debts: Vec<Owed> = open.into_values().map(|(debt, _)| debt).collect();
        let with = |cash: &[(u32, u64)]| {
            let question = Question::of(&debts, cash);
            let (parties, purses) = (question.parties(), &question.purses);
            let unfit = |unfit| match unfit {
                Unfit::Purse(at) => NotProposed::Cash(cash[at].0),
                Unfit::Debt(_) | Unfit::TooMuch => NotProposed::TooMuch,
            };
            let clearing = clear(parties, &question.debts, purses).map_err(unfit)?;
            let total = verify(parties, &question.debts, purses, &clearing);
            let total = total.map_err(NotProposed::Unproven)?;
            Ok((question, clearing, total))
        };
        let (question, clearing, without) = with(&[])?;
        let first = reach(question.parties(), &question.debts, &clearing);
        let first = first.map_err(NotProposed::Unproven)?;
        let first = question.parties.iter().copied().zip(first);
        let mut all: Vec<(u32, u64)> = cash.iter().map(|(p, cash)| (*p, *cash)).collect();
        if let Some(sum) = lent {
            let hands = lend(question.parties(), &question.debts, sum);
            let hands = hands.map_err(|unfit| match unfit {
                Unfit::Purse(_) => NotProposed::NothingLent,
                Unfit::Debt(_) | Unfit::TooMuch => NotProposed::TooMuch,
            })?;
            all = question.parties.iter().copied().zip(hands).collect();
            all.retain(|(_, cash)| *cash > 0);
        }
        let mut beside = BTreeMap::new();
        // Whoever is lent to would not be if another were not there.
        for (party, _) in all.iter().filter(|_| lent.is_none()) {
            let others: Vec<_> = all.iter().filter(|(p, _)| p != party).copied().collect();
            beside.insert(*party, with(&others)?.2);
        }
        Ok(Helps {
            first: first.filter(|(_, debts)| *debts > 0).collect(),
            without,
            with: with(&all)?.2,
            beside,
            cash: all.into_iter().collect(),
        })
    }

    /// Every clearing `book` has had here, oldest first; see
    /// [`Proposal::id`].
    #[must_use]
    pub fn clearings(&self, book: &Book) -> Vec<TransferId> {
        let cell = chart::of(self.cell);
        let ours = book.postings().filter(|p| cell.contains(&p.debit));
        // Nothing but a clearing moves anything here, and the first leg of
        // its first chain is number nought.
        let first = |id: &TransferId| id.0 << 108 == 0;
        ours.map(|p| p.transfer).filter(first).collect()
    }

    /// Works out the most that can be cancelled of what is open, with the
    /// cash that parties said they would bring, and proposes it.
    pub fn propose(
        &self,
        policy: &Policy,
        book: &Book,
        by: &Actor,
        cash: &BTreeMap<u32, u64>,
    ) -> Result<Proposal, NotProposed> {
        self.work_out(policy, book, by, cash, (None, false))
    }

    /// Like [`Circle::propose`], without cash: of all clearings that cancel
    /// as much, the one that cancels the oldest debts ([`oldest_first`]).
    pub fn propose_oldest_first(
        &self,
        policy: &Policy,
        book: &Book,
        by: &Actor,
    ) -> Result<Proposal, NotProposed> {
        self.work_out(policy, book, by, &BTreeMap::new(), (None, true))
    }

    /// Proposes to set off what a failed party and each other party owe each
    /// other, and touches no debt between two others.
    ///
    /// Insolvency law in many places lets the same two set off their debts;
    /// netting around loops through others may be contested. Whether it holds
    /// here is for a lawyer, and the clearing waits for a person like any
    /// other.
    pub fn close_out(
        &self,
        policy: &Policy,
        book: &Book,
        by: &Actor,
        party: u32,
    ) -> Result<Proposal, NotProposed> {
        if book.account(self.owes(party)).is_none() {
            return Err(NotProposed::Stranger(party));
        }
        self.work_out(policy, book, by, &BTreeMap::new(), (Some(party), false))
    }

    fn work_out(
        &self,
        policy: &Policy,
        book: &Book,
        by: &Actor,
        cash: &BTreeMap<u32, u64>,
        (closes_out, oldest): (Option<u32>, bool),
    ) -> Result<Proposal, NotProposed> {
        let verdict = policy.decide(
            by,
            Action::ProposeBooking,
            self.cell,
            &Circumstances::default(),
        );
        if !verdict.allowed {
            return Err(NotProposed::Denied(verdict.because));
        }
        let open = self.open_debts(book).map_err(NotProposed::Broken)?;
        let debts = open.into_values().map(|(debt, _)| debt);
        let debts: Vec<Owed> = debts.filter(|d| is_about(d, closes_out)).collect();
        let mut proposal = Proposal {
            circle: *self,
            closes_out,
            by: by.clone(),
            debts,
            cash: cash.iter().map(|(party, cash)| (*party, *cash)).collect(),
            clearing: Clearing::default(),
            oldest: None,
        };
        let question = proposal.question();
        let unfit = |unfit| match unfit {
            Unfit::Purse(at) => NotProposed::Cash(proposal.cash[at].0),
            Unfit::Debt(_) | Unfit::TooMuch => NotProposed::TooMuch,
        };
        let stranger = |(party, _): &&(u32, u64)| book.account(self.owes(*party)).is_none();
        if let Some((party, _)) = proposal.cash.iter().find(stranger) {
            return Err(NotProposed::Cash(*party));
        }
        proposal.clearing =
            clear(question.parties(), &question.debts, &question.purses).map_err(unfit)?;
        if oldest {
            let (parties, days) = (question.parties(), proposal.days());
            let seconds = oldest_first(parties, &question.debts, &days, &mut proposal.clearing);
            proposal.oldest = Some(seconds.map_err(unfit)?);
        }
        // The checker's word and not the solver's.
        let total = proposal.verify().map_err(NotProposed::Unproven)?;
        if total.cleared == 0 {
            return Err(NotProposed::Nothing);
        }
        let chains = match proposal.plan() {
            Ok(parts) => parts.len(),
            Err(Unsplit::Loop(length)) => return Err(NotProposed::TooLong(length)),
            Err(Unsplit::Uneven) => return Err(NotProposed::Unproven(Fault::Shape)),
        };
        if chains > MAX_PARTS {
            return Err(NotProposed::TooMany(chains));
        }
        Ok(proposal)
    }
}

/// Whether a clearing that closes out this party, or none, is about a debt.
fn is_about(debt: &Owed, closes_out: Option<u32>) -> bool {
    closes_out.is_none_or(|party| debt.from == party || debt.to == party)
}

/// A clearing somebody proposes: everything that was open, how much of each
/// debt to cancel, and the proof that this is the most.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    /// Whose debts.
    pub circle: Circle,
    /// The party it closes out, if it is about only what that one owes and
    /// is owed.
    pub closes_out: Option<u32>,
    /// Who proposes it.
    pub by: Actor,
    /// Every debt that was open and that it is about, by number.
    pub debts: Vec<Owed>,
    /// Who said they would bring how much cash, by party.
    pub cash: Vec<(u32, u64)>,
    /// What is cancelled, debt by debt; who pays, in the order of `cash`;
    /// who is paid, in the order of [`Proposal::parties`].
    pub clearing: Clearing,
    /// If it is the one that cancels the oldest debts, the levels that
    /// prove it, by party ([`verify_oldest`]).
    pub oldest: Option<Vec<i64>>,
}

/// The debts of a proposal with parties numbered without gaps.
struct Question {
    parties: Vec<u32>,
    debts: Vec<Debt>,
    purses: Vec<Purse>,
}

/// Everybody who owes, is owed or brings cash, in order.
fn parties(debts: &[Owed], cash: &[(u32, u64)]) -> Vec<u32> {
    let ends = debts.iter().flat_map(|d| [d.from, d.to]);
    let mut all: Vec<u32> = ends.chain(cash.iter().map(|(p, _)| *p)).collect();
    all.sort_unstable();
    all.dedup();
    all
}

impl Question {
    fn of(debts: &[Owed], cash: &[(u32, u64)]) -> Question {
        let parties = parties(debts, cash);
        let place = |party: u32| {
            let at = parties.binary_search(&party).unwrap_or(usize::MAX);
            u32::try_from(at).unwrap_or(u32::MAX)
        };
        let debts = debts.iter().map(|d| Debt {
            from: place(d.from),
            to: place(d.to),
            amount: d.amount,
        });
        let purses = cash.iter().map(|(party, cash)| Purse {
            party: place(*party),
            cash: *cash,
        });
        Question {
            debts: debts.collect(),
            purses: purses.collect(),
            parties,
        }
    }

    fn parties(&self) -> u32 {
        u32::try_from(self.parties.len()).unwrap_or(u32::MAX)
    }
}

/// What a clearing does for one party.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Side {
    /// How much of what it owes is cancelled.
    pub let_off: u64,
    /// How much of what it is owed is cancelled.
    pub lets_off: u64,
    /// Cash it pays in.
    pub pays: u64,
    /// Cash it is paid.
    pub is_paid: u64,
}

impl Side {
    /// How much of what it is let off is made good by what it lets others
    /// off. Cash makes good the rest, and for the others it is the rest.
    fn set_off(self) -> u64 {
        self.let_off.saturating_sub(self.pays)
    }
}

impl Proposal {
    /// Everybody who owes, is owed or brings cash, in order.
    #[must_use]
    pub fn parties(&self) -> Vec<u32> {
        parties(&self.debts, &self.cash)
    }

    fn question(&self) -> Question {
        Question::of(&self.debts, &self.cash)
    }

    /// Whether it is fair and the most there is, and cancels the oldest
    /// debts if it says so; see [`verify`] and [`verify_oldest`]. This asks
    /// nobody's word, the proposer's included.
    pub fn verify(&self) -> Result<Total, Fault> {
        let question = self.question();
        let (debts, purses) = (&question.debts, &question.purses);
        match &self.oldest {
            None => verify(question.parties(), debts, purses, &self.clearing),
            // That proof is of clearings without cash.
            Some(_) if !purses.is_empty() => Err(Fault::Shape),
            Some(seconds) => {
                let (parties, days) = (question.parties(), self.days());
                verify_oldest(parties, debts, &days, &self.clearing, seconds)
            }
        }
    }

    /// How many days longer than the newest of them each debt is owed.
    fn days(&self) -> Vec<u32> {
        let numbers = self.debts.iter().map(|d| day_number(d.since));
        let numbers: Vec<u32> = numbers.collect();
        let newest = numbers.iter().copied().max().unwrap_or(0);
        numbers.into_iter().map(|n| newest - n).collect()
    }

    /// What it does for each party, by party.
    #[must_use]
    pub fn sides(&self) -> BTreeMap<u32, Side> {
        let mut sides: BTreeMap<u32, Side> = BTreeMap::new();
        for (debt, cancelled) in self.debts.iter().zip(&self.clearing.cleared) {
            sides.entry(debt.from).or_default().let_off += cancelled;
            sides.entry(debt.to).or_default().lets_off += cancelled;
        }
        for ((party, _), paid) in self.cash.iter().zip(&self.clearing.paid) {
            sides.entry(*party).or_default().pays += paid;
        }
        for (party, received) in self.parties().into_iter().zip(&self.clearing.received) {
            sides.entry(party).or_default().is_paid += received;
        }
        sides
    }

    /// The clearing as parts that each fit a chain.
    fn plan(&self) -> Result<Vec<Part>, Unsplit> {
        let question = self.question();
        let (debts, purses) = (&question.debts, &question.purses);
        split(question.parties(), debts, purses, &self.clearing, MAX_CHAIN)
    }

    /// How many chains it takes to book, or nought if it cannot be.
    #[must_use]
    pub fn chains(&self) -> usize {
        self.plan().map_or(0, |parts| parts.len())
    }

    /// What one part does for each party, by party.
    fn sides_of(&self, part: &Part) -> BTreeMap<u32, Side> {
        let mut sides: BTreeMap<u32, Side> = BTreeMap::new();
        for (at, cancelled) in &part.cleared {
            let Some(debt) = self.debts.get(*at as usize) else {
                continue;
            };
            sides.entry(debt.from).or_default().let_off += cancelled;
            sides.entry(debt.to).or_default().lets_off += cancelled;
        }
        for (at, paid) in &part.paid {
            let Some((party, _)) = self.cash.get(*at as usize) else {
                continue;
            };
            sides.entry(*party).or_default().pays += paid;
        }
        let parties = self.parties();
        for (at, received) in &part.received {
            let Some(party) = parties.get(*at as usize) else {
                continue;
            };
            sides.entry(*party).or_default().is_paid += received;
        }
        sides
    }

    /// What its clearing is known by in a book: the id of its first
    /// transfer.
    #[must_use]
    pub fn id(&self) -> TransferId {
        leg_id(&self.digest(), 0, 0)
    }

    /// A digest of all of it, which its transfers carry.
    #[must_use]
    pub fn digest(&self) -> Digest {
        let mut hasher = Domain::Netting.hasher();
        let mut put = |n: u64| {
            hasher.update(&n.to_le_bytes());
        };
        let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        put(self.circle.cell.0.into());
        put(self.circle.currency.numeric().into());
        put(count(self.debts.len()));
        for d in &self.debts {
            for n in [
                d.number,
                d.from.into(),
                d.to.into(),
                d.amount,
                d.since.into(),
            ] {
                put(n);
            }
        }
        put(count(self.cash.len()));
        for (party, cash) in &self.cash {
            put((*party).into());
            put(*cash);
        }
        let c = &self.clearing;
        for list in [&c.cleared, &c.paid, &c.received] {
            put(count(list.len()));
            for n in list {
                put(*n);
            }
        }
        put(count(c.certificate.levels.len()));
        for level in c.certificate.levels.iter().chain([&c.certificate.outside]) {
            put(level.cast_unsigned());
        }
        put(count(c.certificate.raised.len()));
        for raised in &c.certificate.raised {
            put(u64::from(*raised));
        }
        let (kind, name) = match &self.by {
            Actor::Agent { id, .. } => (0, id),
            Actor::Human { id, .. } => (1, id),
        };
        if let Some(seconds) = &self.oldest {
            // No kind of actor, so a digest without this never reads as one
            // with it.
            put(2);
            put(count(seconds.len()));
            for level in seconds {
                put(level.cast_unsigned());
            }
        }
        put(kind);
        hasher.update(name.as_bytes());
        // Said only of those that do, so that the others are known by what
        // they always were. A name has no byte like the first.
        if let Some(party) = self.closes_out {
            hasher.update(&[0xff]);
            hasher.update(&party.to_le_bytes());
        }
        Digest(*hasher.finalize().as_bytes())
    }
}

/// Why nothing was proposed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotProposed {
    /// The policy does not let this actor propose here.
    Denied(Vec<String>),
    /// The book does not hold a sound circle.
    Broken(Broken),
    /// This party is not in the circle, or offers nothing.
    Cash(u32),
    /// A sum to lend is nothing.
    NothingLent,
    /// This party is not in the circle, and cannot be closed out.
    Stranger(u32),
    /// The debts add up to more than can be cleared at once.
    TooMuch,
    /// One loop of it alone would take this many transfers, more than
    /// [`MAX_CHAIN`].
    TooLong(usize),
    /// It would take this many chains, more than [`MAX_PARTS`].
    TooMany(usize),
    /// No debt is on any loop.
    Nothing,
    /// The checker does not believe the solver, which is a defect here.
    Unproven(Fault),
}

/// Why a proposal was not approved. Nothing has changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotApproved {
    /// The policy does not let this actor post it.
    Denied(Vec<String>),
    /// What is owed has changed since it was proposed, so it may no longer
    /// be possible, or the most. It has to be proposed again.
    Outdated,
    /// It is not fair, or not proven to be the most.
    Unproven(Fault),
    /// The book does not hold a sound circle.
    Broken(Broken),
}

/// A proposal a person has approved. Only [`approve`] makes one, and
/// [`Approved::on_record`] makes it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approved {
    proposal: Proposal,
    /// The chains it is booked in. None, if it cannot be booked at all.
    parts: Vec<Part>,
}

/// Approves a proposal, if `approver` may and it still stands.
pub fn approve(
    policy: &Policy,
    book: &Book,
    proposal: Proposal,
    approver: &Actor,
) -> Result<Approved, NotApproved> {
    let why = Circumstances {
        proposer: Some(proposal.by.clone()),
        steered_by_untrusted: false,
        reviewed: true,
    };
    let verdict = policy.decide(approver, Action::PostBooking, proposal.circle.cell, &why);
    if !verdict.allowed {
        return Err(NotApproved::Denied(verdict.because));
    }
    let ready = Approved::on_record(proposal);
    // As nothing of it were booked: if something is, the debts say so.
    ready.stands(book, 0)?;
    Ok(ready)
}

impl Approved {
    /// Takes up an approval that is on the record, after a crash between
    /// the record and the book. The caller vouches for the record.
    #[must_use]
    pub fn on_record(proposal: Proposal) -> Approved {
        let parts = proposal.plan().unwrap_or_default();
        Approved { proposal, parts }
    }

    /// How many chains it takes.
    #[must_use]
    pub fn chains(&self) -> usize {
        self.parts.len()
    }

    /// How many of its chains the book has.
    #[must_use]
    pub fn booked(&self, book: &Book) -> usize {
        let mark = self.proposal.digest();
        let there = |part: &usize| book.transfer(leg_id(&mark, *part, 0)).is_some();
        (0..self.parts.len()).take_while(there).count()
    }

    /// Whether the book has all of it already.
    #[must_use]
    pub fn is_booked(&self, book: &Book) -> bool {
        !self.parts.is_empty() && self.booked(book) == self.parts.len()
    }

    /// Whether what is owed is what was proposed about, less what the first
    /// `booked` chains cancelled. Returns what is open, and how much is left
    /// of each debt of the proposal.
    fn stands(&self, book: &Book, booked: usize) -> Result<Standing, NotApproved> {
        let proposal = &self.proposal;
        let open = proposal.circle.open_debts(book);
        let open = open.map_err(NotApproved::Broken)?;
        let mut left: Vec<u64> = proposal.debts.iter().map(|d| d.amount).collect();
        let gone = self
            .parts
            .iter()
            .take(booked)
            .flat_map(|part| &part.cleared);
        for (at, cancelled) in gone {
            let Some(left) = left.get_mut(*at as usize) else {
                return Err(NotApproved::Unproven(Fault::Shape));
            };
            *left = left.saturating_sub(*cancelled);
        }
        let rest = proposal.debts.iter().zip(&left);
        let rest = rest.filter(|(_, left)| **left > 0);
        let rest = rest.map(|(debt, left)| Owed {
            amount: *left,
            ..*debt
        });
        let now = open.values().map(|(debt, _)| *debt);
        if !now.filter(|d| is_about(d, proposal.closes_out)).eq(rest) {
            return Err(NotApproved::Outdated);
        }
        proposal.verify().map_err(NotApproved::Unproven)?;
        Ok((open, left))
    }

    /// The next chain of the clearing that the book does not have. The book
    /// takes all of a chain or none, and is fair after each. Ask again until
    /// [`Approved::is_booked`].
    ///
    /// # Errors
    ///
    /// All of it is booked, or what is owed has changed since.
    pub fn chain(&self, book: &Book, now: u64, effective: u32) -> Result<Command, NotApproved> {
        let booked = self.booked(book);
        let Some(part) = self.parts.get(booked) else {
            return Err(NotApproved::Outdated);
        };
        let (open, left) = self.stands(book, booked)?;
        let circle = &self.proposal.circle;
        let mark = self.proposal.digest();
        let mut transfers: Vec<Transfer> = Vec::new();
        let mut add = |leg: Transfer| {
            let id = leg_id(&mark, booked, transfers.len());
            transfers.push(Transfer { id, ..leg });
        };
        let blank = TransferId(0);
        for (at, cancelled) in &part.cleared {
            let at = *at as usize;
            let known = self.proposal.debts.get(at).zip(left.get(at));
            let held = known.and_then(|(debt, left)| Some((debt, left, open.get(&debt.number)?)));
            let Some((debt, left, (_, held))) = held else {
                return Err(NotApproved::Outdated);
            };
            let part = Owed {
                amount: *cancelled,
                since: effective,
                ..*debt
            };
            let mut settle = circle.reserve(blank, &part).with_code(code::CANCELLED);
            settle.flags.pending = false;
            settle.flags.post_pending = true;
            settle.pending_id = Some(*held);
            add(settle);
            if cancelled < left {
                let rest = Owed {
                    amount: left - cancelled,
                    ..*debt
                };
                add(circle.reserve(blank, &rest));
            }
        }
        let low = u128::from_le_bytes(*mark.0.first_chunk().unwrap_or(&[0; 16]));
        let mut pay = |from, to, amount: u64, code| {
            if amount > 0 {
                let leg = Transfer::new(blank, from, to, amount.into(), circle.ledger(), effective);
                add(leg.with_code(code).with_user_data(low));
            }
        };
        for (party, side) in self.proposal.sides_of(part) {
            let (debtor, creditor) = (circle.owes(party), circle.owed(party));
            pay(creditor, debtor, side.set_off(), code::SET_OFF);
            pay(circle.outside(), debtor, side.pays, code::CASH);
            pay(creditor, circle.outside(), side.is_paid, code::CASH);
        }
        Ok(Command::CreateTransfers {
            now: now.max(book.clock()),
            transfers: Transfer::chain(transfers),
        })
    }
}

/// What is open by number, and what is left of each debt of a proposal.
type Standing = (BTreeMap<u64, (Owed, TransferId)>, Vec<u64>);

/// Rows in as many commands as the journal wants them in, and when each is.
/// The book gives every row a tick of its own, so the next command is later
/// by as many as the last one had.
fn batches<T: Clone>(book: &Book, now: u64, rows: &[T]) -> impl Iterator<Item = (u64, Vec<T>)> {
    let first = now.max(book.clock());
    let later = (first..).step_by(BATCH);
    later
        .zip(rows.chunks(BATCH))
        .map(|(now, some)| (now, some.to_vec()))
}

/// The id of one transfer of a clearing: nothing else has the digest.
fn leg_id(mark: &Digest, part: usize, leg: usize) -> TransferId {
    let mark = u128::from_le_bytes(*mark.0.first_chunk().unwrap_or(&[0; 16]));
    // Only the first leg of the first chain is number nought, which tells a
    // clearing from its later chains. Those count from one, within the twenty
    // bits `MAX_CHAIN` needs, and add their own number to the digest.
    let later = usize::from(part > 0);
    let mark = (mark >> 22).wrapping_add(part as u128) << 22 >> 22;
    TransferId(0b10 << 126 | mark << 20 | (leg + later) as u128)
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Broken::Reservation(id) => write!(f, "reservation {id} is not a debt in this circle"),
            Broken::Uneven(id) => write!(f, "account {id} was left uneven by a clearing"),
            Broken::Twice(number) => write!(f, "debt {number} is open twice"),
        }
    }
}

impl fmt::Display for NotProposed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotProposed::Denied(because) if because.is_empty() => f.write_str("nothing permits it"),
            NotProposed::Denied(because) => f.write_str(&because.join("; ")),
            NotProposed::Broken(broken) => broken.fmt(f),
            NotProposed::Cash(party) => {
                write!(f, "party {party} is not in the circle, or offers no cash")
            }
            NotProposed::NothingLent => f.write_str("there is nothing to lend"),
            NotProposed::Stranger(party) => write!(f, "there is no party {party} in the circle"),
            NotProposed::TooMuch => f.write_str("the debts add up to more than can be counted"),
            NotProposed::TooLong(n) => write!(
                f,
                "one loop of it would take {n} transfers, and a chain may have {MAX_CHAIN}"
            ),
            NotProposed::TooMany(n) => write!(
                f,
                "it would take {n} chains of transfers, and one clearing may have {MAX_PARTS}"
            ),
            NotProposed::Nothing => {
                f.write_str("no debt is on a loop, so nothing can be cancelled without cash")
            }
            NotProposed::Unproven(fault) => write!(f, "the answer has no proof: {fault:?}"),
        }
    }
}

impl fmt::Display for NotApproved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotApproved::Denied(because) if because.is_empty() => f.write_str("nothing permits it"),
            NotApproved::Denied(because) => f.write_str(&because.join("; ")),
            NotApproved::Outdated => {
                f.write_str("what is owed has changed since; it has to be proposed again")
            }
            NotApproved::Unproven(fault) => {
                write!(f, "it is not proven fair and the most: {fault:?}")
            }
            NotApproved::Broken(broken) => broken.fmt(f),
        }
    }
}
