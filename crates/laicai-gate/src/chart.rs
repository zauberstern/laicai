//! The chart of accounts every cell gets, and the one convention it keeps.
//!
//! **Value moves from the debit account to the credit account, and holdings
//! are credit balances.** Cash arriving is a credit to `CASH`; the income
//! that paid it is the debit. With that convention the book's
//! `debits_must_not_exceed_credits` flag means "cannot go below zero", which
//! is exactly what cash, positions and cost basis need. The book then
//! enforces those floors on its own, behind the gate's friendlier checks.

use laicai_book::{Account, Ledger, code};
use laicai_core::{AccountId, CellId, Currency, CustodianId, InstrumentId};

/// The account of `cell` with this ledger and purpose, where the keeper
/// does not matter or is not recorded. `sub` separates per-instrument
/// accounts on a currency ledger (cost basis, income), and is zero
/// otherwise.
///
/// Layout: `cell:32 | ledger:32 | sub:32 | custodian:16 | code:16`. Ids are
/// derived rather than allocated so that every component computes the same
/// id for the same account without asking anyone.
pub fn account(cell: CellId, ledger: Ledger, code: u16, sub: u32) -> AccountId {
    account_at(cell, CustodianId::HOUSE, ledger, code, sub)
}

/// [`account`], at one custodian.
pub fn account_at(
    cell: CellId,
    custodian: CustodianId,
    ledger: Ledger,
    code: u16,
    sub: u32,
) -> AccountId {
    AccountId(
        (u128::from(cell.0) << 96)
            | (u128::from(ledger.0) << 64)
            | (u128::from(sub) << 32)
            | (u128::from(custodian.0) << 16)
            | u128::from(code),
    )
}

/// The custodian an account is kept at, read back out of its id.
pub fn custodian_of(id: AccountId) -> CustodianId {
    // The sixteen bits above the code; the mask makes the narrowing exact.
    CustodianId(((id.0 >> 16) & 0xffff) as u16)
}

/// Cash in a currency at one custodian.
pub fn cash_at(cell: CellId, custodian: CustodianId, c: Currency) -> AccountId {
    account_at(cell, custodian, Ledger::currency(c), code::CASH, 0)
}

/// Units of an instrument kept at one custodian.
pub fn position_at(cell: CellId, custodian: CustodianId, i: InstrumentId) -> AccountId {
    account_at(cell, custodian, Ledger::instrument(i), code::POSITION, 0)
}

/// The accounts a cell needs at `custodian` beyond what [`open`] gives it:
/// cash in `currency` and a position in each of `instruments`. Cost
/// basis, income and the rest stay with the cell, whoever keeps the
/// asset.
pub fn custody(
    cell: CellId,
    custodian: CustodianId,
    currency: Currency,
    instruments: &[InstrumentId],
) -> Vec<Account> {
    let money = Ledger::currency(currency);
    let cash = Account::new(cash_at(cell, custodian, currency), cell, money, code::CASH);
    let mut out = vec![cash.non_negative()];
    for &i in instruments {
        let units = Ledger::instrument(i);
        out.push(
            Account::new(position_at(cell, custodian, i), cell, units, code::POSITION)
                .non_negative(),
        );
    }
    out
}

/// The instrument a per-instrument account on a currency ledger is for,
/// read back out of its id.
pub fn sub_of(id: AccountId) -> InstrumentId {
    // The thirty-two bits above custodian and code; the mask makes the
    // narrowing exact.
    InstrumentId(((id.0 >> 32) & 0xffff_ffff) as u32)
}

/// The five accounts of a commitment to a private holding that calls and
/// distributes in `currency`: what was paid in and sent back, which is
/// money, and what was promised, drawn and is still callable, which is
/// not money yet and is kept beside it so that a call beyond the promise
/// is an overdraft the book itself refuses.
pub fn commitment(cell: CellId, currency: Currency, fund: InstrumentId) -> Vec<Account> {
    let money = Ledger::currency(currency);
    [
        code::PAID_IN,
        code::DISTRIBUTED,
        code::COMMITTED,
        code::UNFUNDED,
        code::DRAWN,
    ]
    .into_iter()
    .map(|c| {
        let a = Account::new(account(cell, money, c, fund.0), cell, money, c);
        if c == code::UNFUNDED {
            a.non_negative()
        } else {
            a
        }
    })
    .collect()
}

/// The ids of every account `cell` can have: the layout puts the cell
/// first, so they are one unbroken range.
pub fn of(cell: CellId) -> core::ops::RangeInclusive<AccountId> {
    let first = u128::from(cell.0) << 96;
    AccountId(first)..=AccountId(first | ((1 << 96) - 1))
}

/// The cash account for a currency.
pub fn cash(cell: CellId, c: Currency) -> AccountId {
    account(cell, Ledger::currency(c), code::CASH, 0)
}

/// Units held of an instrument.
pub fn position(cell: CellId, i: InstrumentId) -> AccountId {
    account(cell, Ledger::instrument(i), code::POSITION, 0)
}

/// Cost basis of an instrument, in its currency.
pub fn cost_basis(cell: CellId, c: Currency, i: InstrumentId) -> AccountId {
    account(cell, Ledger::currency(c), code::COST_BASIS, i.0)
}

/// Every account a cell needs to hold `instruments` priced in `currency`.
pub fn open(cell: CellId, currency: Currency, instruments: &[InstrumentId]) -> Vec<Account> {
    let money = Ledger::currency(currency);
    let mut out: Vec<Account> = [
        code::CASH,
        code::INCOME,
        code::GAINS,
        code::TAX_WITHHELD,
        code::FEES,
        code::CAPITAL,
        code::EXTERNAL,
    ]
    .into_iter()
    .map(|c| {
        let a = Account::new(account(cell, money, c, 0), cell, money, c);
        if c == code::CASH { a.non_negative() } else { a }
    })
    .collect();
    for &i in instruments {
        let units = Ledger::instrument(i);
        out.push(Account::new(position(cell, i), cell, units, code::POSITION).non_negative());
        out.push(Account::new(
            account(cell, units, code::EXTERNAL, 0),
            cell,
            units,
            code::EXTERNAL,
        ));
        out.push(
            Account::new(cost_basis(cell, currency, i), cell, money, code::COST_BASIS)
                .non_negative(),
        );
        for c in [code::INCOME, code::TAX_WITHHELD] {
            out.push(Account::new(account(cell, money, c, i.0), cell, money, c));
        }
    }
    out
}
