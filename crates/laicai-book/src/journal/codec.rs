//! A command as bytes, and back.

use laicai_core::{AccountId, CellId, TransferId};

use super::frame::{BLANK, END, MAX_FRAME};
use crate::book::Command;
use crate::model::{Account, AccountFlags, Ledger, Transfer, TransferFlags};
use crate::packed::{Field, Group, Layout, Per, View};
use crate::planes;

pub(crate) struct W(pub(crate) Vec<u8>);

impl W {
    pub(crate) fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub(crate) fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u128(&mut self, v: u128) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
}

pub(crate) struct R<'a>(pub(crate) &'a [u8]);

impl R<'_> {
    pub(crate) fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    pub(crate) fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    pub(crate) fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
    pub(crate) fn u128(&mut self) -> Option<u128> {
        self.take().map(u128::from_le_bytes)
    }
}

const TAG_ACCOUNTS: u8 = 1;

const TAG_TRANSFERS: u8 = 2;

const TAG_EXPIRE: u8 = 3;

/// As [`TAG_TRANSFERS`], with the rows packed by column of bytes. Still read
/// and no longer written.
const TAG_PLANES: u8 = 4;

/// As [`TAG_TRANSFERS`] and [`TAG_ACCOUNTS`], with the rows packed to the bit.
pub(super) const TAG_PACKED_TRANSFERS: u8 = 5;

pub(super) const TAG_PACKED_ACCOUNTS: u8 = 6;

/// Bytes of a transfer in a command, and of an account.
pub(super) const ROW: usize = 115;

pub(super) const ACCOUNT_ROW: usize = 27;

/// Rows in a batch from which on packing them saves something.
const PACKED_FROM: usize = 8;

/// Rows packed together.
pub(super) const GROUP: usize = 256;

/// Packed rows can be all zeros for as long as they like, and a sector of
/// those is taken for one that never reached the disk. So a byte that is not
/// zero follows every so many, few enough that there is never a [`BLANK`].
pub(super) const STRETCH: usize = BLANK - 1;

/// A transfer as a command names it.
pub(super) const TRANSFERS: Layout = Layout {
    keys: 1,
    fields: &[
        Field::new(16, Per::Row), // identifier
        Field::new(16, Per::Row), // debit
        Field::new(16, Per::Row), // credit
        Field::new(16, Per::Row), // amount
        Field::new(16, Per::Row), // the reservation it is about
        Field::new(4, Per::Row),  // ledger
        Field::new(2, Per::Row),  // code
        Field::new(1, Per::Row),  // flags
        Field::new(8, Per::Row),  // timeout
        Field::new(4, Per::Row),  // effective
        Field::new(16, Per::Row), // the caller's own
    ],
};

/// Which of those are which.
pub(super) const IDENTIFIER: usize = 0;

pub(super) const DEBIT: usize = 1;

pub(super) const CREDIT: usize = 2;

pub(super) const AMOUNT: usize = 3;

pub(super) const PENDING: usize = 4;

pub(super) const FLAGS: usize = 7;

/// An account as a command names it.
pub(super) const ACCOUNTS: Layout = Layout {
    keys: 1,
    fields: &[
        Field::new(16, Per::Row), // identifier
        Field::new(4, Per::Row),  // cell
        Field::new(4, Per::Row),  // ledger
        Field::new(2, Per::Row),  // code
        Field::new(1, Per::Row),  // flags
    ],
};

/// Serialises a command as the journal keeps it. How it does may change from
/// one version to the next.
pub fn encode(command: &Command) -> Vec<u8> {
    let mut w = W(Vec::new());
    encode_to(&mut w, command);
    w.0
}

/// Serialises a command one row after the other, as every version has. This
/// is the one to take a digest of if the digest is to be kept.
pub fn encode_plainly(command: &Command) -> Vec<u8> {
    let mut w = W(Vec::new());
    plainly(&mut w, command);
    w.0
}

pub(super) fn encode_to(w: &mut W, command: &Command) {
    let start = w.0.len();
    let plain = match command {
        Command::CreateAccounts { now, accounts } if accounts.len() >= PACKED_FROM => {
            let rows = accounts.iter().map(account_row);
            write_packed(w, TAG_PACKED_ACCOUNTS, *now, &ACCOUNTS, rows);
            ACCOUNT_ROW * accounts.len()
        }
        Command::CreateTransfers { now, transfers } if transfers.len() >= PACKED_FROM => {
            let rows = transfers.iter().map(transfer_row);
            write_packed(w, TAG_PACKED_TRANSFERS, *now, &TRANSFERS, rows);
            ROW * transfers.len()
        }
        _ => return plainly(w, command),
    };
    if w.0.len() - start > 1 + 8 + 4 + plain {
        // They have nothing in common, and packing only added to them.
        w.0.truncate(start);
        plainly(w, command);
    }
}

fn plainly(w: &mut W, command: &Command) {
    match command {
        Command::CreateAccounts { now, accounts } => {
            w.u8(TAG_ACCOUNTS);
            w.u64(*now);
            w.u32(u32::try_from(accounts.len()).expect("batch fits u32"));
            for a in accounts {
                w.u128(a.id.0);
                w.u32(a.cell.0);
                w.u32(a.ledger.0);
                w.u16(a.code);
                w.u8(account_flags(a));
            }
        }
        Command::CreateTransfers { now, transfers } => {
            w.u8(TAG_TRANSFERS);
            w.u64(*now);
            w.u32(u32::try_from(transfers.len()).expect("batch fits u32"));
            for t in transfers {
                write_row(w, t);
            }
        }
        Command::Expire { now } => {
            w.u8(TAG_EXPIRE);
            w.u64(*now);
        }
    }
}

fn write_packed<const N: usize>(
    w: &mut W,
    tag: u8,
    now: u64,
    layout: &'static Layout,
    mut rows: impl ExactSizeIterator<Item = [u128; N]>,
) {
    w.u8(tag);
    w.u64(now);
    w.u32(u32::try_from(rows.len()).expect("batch fits u32"));
    let mut group = Group::new(layout);
    let mut packed = Vec::new();
    while rows.len() > 0 {
        group.fill(rows.by_ref().take(GROUP));
        group.write(&mut packed);
    }
    for stretch in packed.chunks(STRETCH) {
        w.0.extend_from_slice(stretch);
        w.u8(END);
    }
}

/// What was packed, without the bytes that keep it from being all zeros.
pub(super) fn without_ends(r: &mut R<'_>) -> Option<Vec<u8>> {
    let mut packed = Vec::with_capacity(r.0.len());
    for stretch in std::mem::take(&mut r.0).chunks(STRETCH + 1) {
        let (end, stretch) = stretch.split_last()?;
        if *end != END {
            return None;
        }
        packed.extend_from_slice(stretch);
    }
    Some(packed)
}

/// Reads `n` rows that [`write_packed`] has written, and nothing else.
fn read_packed<T>(
    r: &mut R<'_>,
    n: usize,
    layout: &'static Layout,
    read: impl Fn(&[u128]) -> Option<T>,
) -> Option<Vec<T>> {
    let packed = without_ends(r)?;
    let mut packed = &packed[..];
    let mut found = Vec::with_capacity(n);
    let mut rows = Vec::new();
    while found.len() < n {
        let group = View::of(packed, layout, GROUP.min(n - found.len()))?;
        group.read_all(packed, &mut rows);
        for row in rows.chunks_exact(layout.fields.len()) {
            found.push(read(row)?);
        }
        packed = &packed[group.len()..];
    }
    packed.is_empty().then_some(found)
}

fn account_flags(a: &Account) -> u8 {
    u8::from(a.flags.debits_must_not_exceed_credits)
        | u8::from(a.flags.credits_must_not_exceed_debits) << 1
}

fn account_row(a: &Account) -> [u128; 5] {
    [
        a.id.0,
        a.cell.0.into(),
        a.ledger.0.into(),
        a.code.into(),
        account_flags(a).into(),
    ]
}

pub(super) fn read_account(row: &[u128]) -> Option<Account> {
    let [id, cell, ledger, code, flags] = *row.first_chunk()?;
    let (id, cell) = (AccountId(id), CellId(cell.try_into().ok()?));
    let ledger = Ledger(ledger.try_into().ok()?);
    let mut account = Account::new(id, cell, ledger, code.try_into().ok()?);
    account.flags = AccountFlags {
        debits_must_not_exceed_credits: flags & 1 != 0,
        credits_must_not_exceed_debits: flags & 2 != 0,
    };
    Some(account)
}

fn transfer_flags(t: &Transfer) -> u8 {
    u8::from(t.flags.linked)
        | u8::from(t.flags.pending) << 1
        | u8::from(t.flags.post_pending) << 2
        | u8::from(t.flags.void_pending) << 3
}

fn transfer_row(t: &Transfer) -> [u128; 11] {
    [
        t.id.0,
        t.debit.0,
        t.credit.0,
        t.amount,
        t.pending_id.map_or(0, |p| p.0),
        t.ledger.0.into(),
        t.code.into(),
        transfer_flags(t).into(),
        t.timeout.into(),
        t.effective.into(),
        t.user_data,
    ]
}

pub(super) fn read_transfer(row: &[u128]) -> Option<Transfer> {
    let [
        id,
        debit,
        credit,
        amount,
        pending,
        ledger,
        code,
        flags,
        timeout,
        effective,
        user_data,
    ] = *row.first_chunk()?;
    Some(Transfer {
        id: TransferId(id),
        debit: AccountId(debit),
        credit: AccountId(credit),
        amount,
        pending_id: (pending != 0).then_some(TransferId(pending)),
        ledger: Ledger(ledger.try_into().ok()?),
        code: code.try_into().ok()?,
        flags: TransferFlags {
            linked: flags & 1 != 0,
            pending: flags & 2 != 0,
            post_pending: flags & 4 != 0,
            void_pending: flags & 8 != 0,
        },
        timeout: timeout.try_into().ok()?,
        effective: effective.try_into().ok()?,
        user_data,
        timestamp: 0,
    })
}

/// A transfer as a command names it, [`ROW`] bytes.
fn write_row(w: &mut W, t: &Transfer) {
    w.u128(t.id.0);
    w.u128(t.debit.0);
    w.u128(t.credit.0);
    w.u128(t.amount);
    w.u128(t.pending_id.map_or(0, |p| p.0));
    w.u32(t.ledger.0);
    w.u16(t.code);
    w.u8(transfer_flags(t));
    w.u64(t.timeout);
    w.u32(t.effective);
    w.u128(t.user_data);
}

fn read_row(r: &mut R<'_>) -> Option<Transfer> {
    read_transfer(&[
        r.u128()?,
        r.u128()?,
        r.u128()?,
        r.u128()?,
        r.u128()?,
        r.u32()?.into(),
        r.u16()?.into(),
        r.u8()?.into(),
        r.u64()?.into(),
        r.u32()?.into(),
        r.u128()?,
    ])
}

/// Reads how many rows a packed batch has, of so many bytes unpacked.
pub(super) fn packed_rows(r: &mut R<'_>, width: usize) -> Option<usize> {
    let n = usize::try_from(r.u32()?).ok()?;
    (PACKED_FROM..=MAX_FRAME / width).contains(&n).then_some(n)
}

/// Deserialises a command; `None` if the bytes are not one.
pub fn decode(bytes: &[u8]) -> Option<Command> {
    let mut r = R(bytes);
    let command = match r.u8()? {
        TAG_ACCOUNTS => {
            let now = r.u64()?;
            let n = r.u32()?;
            let mut accounts = Vec::new();
            for _ in 0..n {
                accounts.push(read_account(&[
                    r.u128()?,
                    r.u32()?.into(),
                    r.u32()?.into(),
                    r.u16()?.into(),
                    r.u8()?.into(),
                ])?);
            }
            Command::CreateAccounts { now, accounts }
        }
        TAG_TRANSFERS => {
            let now = r.u64()?;
            let n = r.u32()?;
            let mut transfers = Vec::new();
            for _ in 0..n {
                transfers.push(read_row(&mut r)?);
            }
            Command::CreateTransfers { now, transfers }
        }
        tag @ (TAG_PACKED_ACCOUNTS | TAG_PACKED_TRANSFERS) => {
            let now = r.u64()?;
            let accounts = tag == TAG_PACKED_ACCOUNTS;
            let n = packed_rows(&mut r, if accounts { ACCOUNT_ROW } else { ROW })?;
            if accounts {
                let accounts = read_packed(&mut r, n, &ACCOUNTS, read_account)?;
                Command::CreateAccounts { now, accounts }
            } else {
                let transfers = read_packed(&mut r, n, &TRANSFERS, read_transfer)?;
                Command::CreateTransfers { now, transfers }
            }
        }
        TAG_PLANES => {
            let now = r.u64()?;
            let n = packed_rows(&mut r, ROW)?;
            let mut transfers = Vec::with_capacity(n);
            let mut rows = Vec::new();
            while transfers.len() < n {
                rows.clear();
                let some = planes::GROUP.min(n - transfers.len());
                r.0 = planes::unpack(r.0, ROW, some, &mut rows)?;
                let mut group = R(&rows);
                for _ in 0..some {
                    transfers.push(read_row(&mut group)?);
                }
            }
            Command::CreateTransfers { now, transfers }
        }
        TAG_EXPIRE => Command::Expire { now: r.u64()? },
        _ => return None,
    };
    r.0.is_empty().then_some(command)
}
