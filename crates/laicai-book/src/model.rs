//! The shapes the book stores: accounts, transfers, and the codes that say
//! why a transfer was refused.
//!
//! The model follows TigerBeetle's closely, on purpose. Its account and
//! transfer layouts are the result of years of work on exactly this problem,
//! and keeping laicai's book shape-compatible means a deployment can move its
//! books onto a TigerBeetle cluster without changing what an account *is*.
//! The two additions are the [`CellId`] on every account (isolation is a
//! property of the data, not of the query) and the effective date on every
//! transfer (the second clock of a bitemporal ledger).

use laicai_core::{AccountId, CellId, Currency, InstrumentId, TransferId};

/// Which unit an account counts in. Two accounts can only exchange value if
/// they share a ledger; converting between ledgers is always an explicit pair
/// of transfers through an exchange account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ledger(pub u32);

impl Ledger {
    const INSTRUMENT_BASE: u32 = 1_000_000;

    /// The ledger of a currency, numbered by its ISO numeric code.
    pub const fn currency(c: Currency) -> Ledger {
        Ledger(c.numeric() as u32)
    }

    /// The ledger counting units of one instrument. Instrument numbers in
    /// the last million below `u32::MAX` have no ledger: they land on
    /// `u32::MAX`, which [`Ledger::as_instrument`] disowns, so they can
    /// never wrap round into a currency's ledger.
    pub const fn instrument(i: InstrumentId) -> Ledger {
        Ledger(Ledger::INSTRUMENT_BASE.saturating_add(i.0))
    }

    /// The currency this ledger counts, if it counts one.
    pub fn as_currency(self) -> Option<Currency> {
        u16::try_from(self.0).ok().and_then(Currency::from_numeric)
    }

    /// The instrument this ledger counts, if it counts one.
    pub fn as_instrument(self) -> Option<InstrumentId> {
        if self.0 == u32::MAX {
            return None;
        }
        self.0
            .checked_sub(Ledger::INSTRUMENT_BASE)
            .map(InstrumentId)
    }
}

/// What an account is for. Kept as a small integer on the account, like
/// TigerBeetle's `code`, and given names here.
pub mod code {
    /// Money held at a custodian.
    pub const CASH: u16 = 1;
    /// Units of an instrument held.
    pub const POSITION: u16 = 2;
    /// What was paid for a position, net of capital already returned.
    pub const COST_BASIS: u16 = 3;
    /// On a transfer only: units that a split added or took away. They
    /// came with no money, and the price from before says nothing of
    /// what a unit is worth after.
    pub const SPLIT: u16 = 4;
    /// Dividend and interest income.
    pub const INCOME: u16 = 10;
    /// Realised gains.
    pub const GAINS: u16 = 11;
    /// Tax withheld at source.
    pub const TAX_WITHHELD: u16 = 12;
    /// Fees charged.
    pub const FEES: u16 = 13;
    /// Owner's capital: where opening balances come from.
    pub const CAPITAL: u16 = 20;
    /// The outside world: custodians, funds, counterparties.
    pub const EXTERNAL: u16 = 30;
    /// Money paid into a private holding when it called.
    pub const PAID_IN: u16 = 40;
    /// Money a private holding has sent back.
    pub const DISTRIBUTED: u16 = 41;
    /// What was promised to a private holding, in total.
    pub const COMMITTED: u16 = 42;
    /// What of the promise can still be called.
    pub const UNFUNDED: u16 = 43;
    /// What of the promise has been called.
    pub const DRAWN: u16 = 44;
}

/// Account flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AccountFlags {
    /// Debits (pending plus posted) may never exceed posted credits:
    /// an asset account that cannot go negative.
    pub debits_must_not_exceed_credits: bool,
    /// Credits (pending plus posted) may never exceed posted debits.
    pub credits_must_not_exceed_debits: bool,
}

/// An account and its four running totals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// Identity.
    pub id: AccountId,
    /// The cell that owns it. Fixed for life.
    pub cell: CellId,
    /// The unit it counts in.
    pub ledger: Ledger,
    /// What it is for; see [`code`].
    pub code: u16,
    /// Balance constraints.
    pub flags: AccountFlags,
    /// Reserved by pending transfers, debit side.
    pub debits_pending: u128,
    /// Settled, debit side.
    pub debits_posted: u128,
    /// Reserved by pending transfers, credit side.
    pub credits_pending: u128,
    /// Settled, credit side.
    pub credits_posted: u128,
    /// When the book accepted it.
    pub timestamp: u64,
    /// One more than the place, in the book's history, of the latest
    /// movement through this account; zero before the first. The book
    /// threads each account's movements together from here, newest first.
    pub(crate) latest: u64,
}

impl Account {
    /// The greatest of its four totals.
    pub(crate) fn greatest(&self) -> u128 {
        (self.debits_pending.max(self.debits_posted))
            .max(self.credits_pending)
            .max(self.credits_posted)
    }

    /// A fresh account with zero balances, ready to be created.
    pub fn new(id: AccountId, cell: CellId, ledger: Ledger, code: u16) -> Account {
        Account {
            id,
            cell,
            ledger,
            code,
            flags: AccountFlags::default(),
            debits_pending: 0,
            debits_posted: 0,
            credits_pending: 0,
            credits_posted: 0,
            timestamp: 0,
            latest: 0,
        }
    }

    /// The same account, refusing to go below zero on the debit side.
    #[must_use]
    pub fn non_negative(mut self) -> Account {
        self.flags.debits_must_not_exceed_credits = true;
        self
    }

    /// Posted credits minus posted debits, as a signed number.
    pub fn credit_balance(&self) -> i128 {
        signed(self.credits_posted) - signed(self.debits_posted)
    }

    /// Posted debits minus posted credits, as a signed number.
    pub fn debit_balance(&self) -> i128 {
        -self.credit_balance()
    }
}

/// Totals are `u128` like TigerBeetle's, but the book refuses any transfer
/// that would take one past `i128::MAX` (`TransferError::Overflow`), so this
/// conversion is exact for every account the book has produced. Saturating
/// only keeps it total for an `Account` built by hand.
pub(crate) fn signed(v: u128) -> i128 {
    i128::try_from(v).unwrap_or(i128::MAX)
}

/// Transfer flags. At most one of `pending`, `post_pending`, `void_pending`
/// may be set.
///
/// Kept as plain booleans rather than an enum so the shape mirrors
/// TigerBeetle's flag bits one for one.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TransferFlags {
    /// This transfer and the next one in the batch succeed or fail together.
    /// A chain ends at the first transfer without the flag.
    pub linked: bool,
    /// Reserve the amount now; settle or release it later.
    pub pending: bool,
    /// Settle a pending transfer named by `pending_id`.
    pub post_pending: bool,
    /// Release a pending transfer named by `pending_id`.
    pub void_pending: bool,
}

/// A movement of value from one account to another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    /// Identity and idempotency key.
    pub id: TransferId,
    /// The account debited.
    pub debit: AccountId,
    /// The account credited.
    pub credit: AccountId,
    /// How much. For `post_pending`, zero means "the whole pending amount",
    /// and anything less releases the remainder.
    pub amount: u128,
    /// For `post_pending` and `void_pending`: the reservation being resolved.
    pub pending_id: Option<TransferId>,
    /// Must match both accounts' ledger.
    pub ledger: Ledger,
    /// Why the money moved; free for the caller's taxonomy.
    pub code: u16,
    /// See [`TransferFlags`].
    pub flags: TransferFlags,
    /// For `pending`: ticks until the reservation lapses by itself; zero
    /// means never.
    pub timeout: u64,
    /// The valid-time date (`yyyymmdd`) the movement belongs to economically.
    /// The book's own timestamp records when it was *known*; this records
    /// when it *happened*. A restated dividend is a new transfer with an old
    /// effective date, never an edit.
    pub effective: u32,
    /// Opaque reference for the caller, such as a source document id.
    pub user_data: u128,
    /// When the book accepted it; assigned by the book.
    pub timestamp: u64,
}

impl Transfer {
    /// A plain posted transfer.
    pub fn new(
        id: TransferId,
        debit: AccountId,
        credit: AccountId,
        amount: u128,
        ledger: Ledger,
        effective: u32,
    ) -> Transfer {
        Transfer {
            id,
            debit,
            credit,
            amount,
            pending_id: None,
            ledger,
            code: 0,
            flags: TransferFlags::default(),
            timeout: 0,
            effective,
            user_data: 0,
            timestamp: 0,
        }
    }

    /// Marks it linked to the next transfer in its batch.
    #[must_use]
    pub fn linked(mut self) -> Transfer {
        self.flags.linked = true;
        self
    }

    /// Marks it as a reservation that lapses after `timeout` ticks.
    #[must_use]
    pub fn pending(mut self, timeout: u64) -> Transfer {
        self.flags.pending = true;
        self.timeout = timeout;
        self
    }

    /// Sets the taxonomy code.
    #[must_use]
    pub fn with_code(mut self, code: u16) -> Transfer {
        self.code = code;
        self
    }

    /// Sets the caller's reference.
    #[must_use]
    pub fn with_user_data(mut self, user_data: u128) -> Transfer {
        self.user_data = user_data;
        self
    }
}

/// Where a pending transfer stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingState {
    /// Reserved and waiting.
    Open,
    /// Settled by a `post_pending`.
    Posted,
    /// Released by a `void_pending`.
    Voided,
    /// Lapsed because nobody resolved it in time.
    Expired,
}

/// Why an account could not be created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountError {
    /// Zero is reserved to mean "no account".
    IdMustNotBeZero,
    /// An account with this id exists and is identical: nothing to do.
    Exists,
    /// An account with this id exists and differs.
    ExistsWithDifferentFields,
    /// Both balance constraints at once would freeze the account.
    FlagsAreMutuallyExclusive,
    /// New accounts start at zero.
    BalancesMustBeZero,
    /// The clock has no ticks left to number this batch.
    TimestampOverflow,
}

/// Why a transfer was refused. Every refusal is a value, never a panic: the
/// book is fed by untrusted proposals and must answer all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferError {
    /// Another transfer in the same linked chain failed, so this one was
    /// rolled back with it.
    LinkedEventFailed,
    /// The batch ended in the middle of a linked chain.
    LinkedEventChainOpen,
    /// Zero is reserved to mean "no transfer".
    IdMustNotBeZero,
    /// This exact transfer already exists: the retry is answered, not applied.
    Exists,
    /// A different transfer already uses this id.
    ExistsWithDifferentFields,
    /// More than one of pending, post and void was set.
    FlagsAreMutuallyExclusive,
    /// Debiting and crediting the same account.
    AccountsMustBeDifferent,
    /// Moving nothing.
    AmountMustNotBeZero,
    /// No such debit account.
    DebitAccountNotFound,
    /// No such credit account.
    CreditAccountNotFound,
    /// The accounts, or the transfer, disagree about the ledger.
    LedgerMustMatch,
    /// The accounts belong to different cells. Value never crosses cells.
    CellsMustMatch,
    /// Post or void without naming the pending transfer.
    PendingIdRequired,
    /// Post or void naming a transfer that does not exist.
    PendingTransferNotFound,
    /// Post or void naming a transfer that was not a reservation.
    PendingTransferNotPending,
    /// The reservation was already settled.
    PendingTransferAlreadyPosted,
    /// The reservation was already released.
    PendingTransferAlreadyVoided,
    /// The reservation lapsed before it was resolved.
    PendingTransferExpired,
    /// Posting more than was reserved.
    ExceedsPendingAmount,
    /// Post or void named different accounts than the reservation.
    PendingTransferHasDifferentAccounts,
    /// The debit side would exceed its posted credits.
    ExceedsCredits,
    /// The credit side would exceed its posted debits.
    ExceedsDebits,
    /// A total would leave the representable range.
    Overflow,
    /// A batch carried a timestamp earlier than the book's clock.
    TimestampMustNotRegress,
    /// The clock has no ticks left to number this batch.
    TimestampOverflow,
    /// A transfer that neither posts nor voids named a reservation.
    PendingIdMustBeEmpty,
}
