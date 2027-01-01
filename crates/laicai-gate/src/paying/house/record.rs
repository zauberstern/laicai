//! How orders and what a party says are written as transfers, and read back.

use laicai_book::{Book, Ledger, Transfer};
use laicai_core::{AccountId, TransferId};

use super::fault::Broken;
use super::marks::Heard;
use super::{House, LAST, Line, Name, Order, Place, Sum, Waiting, code};
use crate::chart;
use crate::paying::clock::{SECOND, date_of};

/// The top byte of the ids a house gives, by what they name.
pub(super) mod kind {
    pub(crate) const PAYMENT: u128 = 1;
    pub(crate) const BROUGHT: u128 = 2;
    pub(crate) const TAKEN: u128 = 3;
    /// Numbered by the book's clock, which never says the same twice.
    pub(crate) const OTHER: u128 = 4;
    /// The end of a reservation, by the reservation's own id.
    pub(crate) const END: u128 = 5;
}

pub(super) const fn id_of(kind: u128, version: u16, name: Name) -> TransferId {
    let name = (name.party as u128) << 64 | name.key as u128;
    TransferId(kind << 120 | (version as u128) << 96 | name)
}

/// The id of what ended a reservation, if it did not settle or lapse.
pub(super) const fn end_of(id: TransferId) -> TransferId {
    TransferId(id.0 & !(0xff << 120) | kind::END << 120)
}

/// The low bits of a number, which is all that is ever asked of it here.
fn low(n: u128, bits: u32) -> u64 {
    u64::try_from(n & ((1 << bits) - 1)).unwrap_or(u64::MAX)
}

pub(super) fn low_u32(n: u128, bits: u32) -> u32 {
    u32::try_from(low(n, bits)).unwrap_or(u32::MAX)
}

pub(super) const MINUTES: u32 = 27;

/// An order's terms as its reservation carries them.
fn terms(order: &Order) -> u128 {
    let (asset, amount) = order.against.map_or((0, 0), |s| (s.asset.0, s.amount));
    u128::from(asset) << 96
        | u128::from(amount) << 32
        | u128::from(order.from) << 4
        | u128::from(order.priority)
}

/// The payment a transfer is, waiting or settled at once, if it is one.
pub(in crate::paying) fn read(t: &Transfer) -> Option<Order> {
    let against = Sum {
        asset: Ledger(low_u32(t.user_data >> 96, 32)),
        amount: low(t.user_data >> 32, 64),
    };
    Some(Order {
        name: name_of(t.id),
        to: chart::sub_of(t.credit).0,
        sum: Sum {
            asset: t.ledger,
            amount: u64::try_from(t.amount).ok()?,
        },
        priority: u8::try_from(low(t.user_data, 4)).ok()?,
        against: (against.amount > 0).then_some(against),
        from: low_u32(t.user_data >> 4, MINUTES),
        till: (t.timeout > 0).then(|| t.timestamp.saturating_add(t.timeout) / SECOND),
    })
}

fn name_of(id: TransferId) -> Name {
    Name {
        party: low_u32(id.0 >> 64, 32),
        key: low(id.0, 64),
    }
}

/// Everything a party can say about its payments, as it is in the book: an
/// amount, or that there is none.
pub(super) fn said(amount: Option<u64>) -> u128 {
    amount.map_or(1, |a| u128::from(a) + 2)
}

pub(super) fn heard(amount: u128) -> Option<u64> {
    amount.checked_sub(2).and_then(|a| u64::try_from(a).ok())
}

impl House {
    /// The other side of everything that is said.
    pub(super) fn heard(&self, asset: Ledger) -> AccountId {
        self.account(Place { party: 0, asset }, code::SAYS)
    }

    /// Reads everything the house remembers back out of the book.
    ///
    /// # Errors
    ///
    /// The book holds something no house could have put there.
    pub fn rebuild(&self, book: &Book) -> Result<House, Broken> {
        let new = House::new(self.cell, self.parties.clone(), self.assets.clone());
        let mut house = House {
            today: date_of(book.clock() / SECOND),
            ..new
        };
        for posting in book.postings() {
            if let Some(t) = book.transfer(posting.transfer) {
                house.recall(&t);
            }
        }
        for t in book.open_reservations() {
            let known = |order: &Order| {
                let ours = house.reservation(t.id, order);
                let same = ours.debit == t.debit && ours.credit == t.credit;
                let here = house.assets.contains(&t.ledger) && ours.user_data == t.user_data;
                let who = [order.name.party, order.to];
                let kind = t.id.0 >> 120 == kind::PAYMENT && t.code == code::PAYMENT;
                same && here
                    && kind
                    && who[0] != who[1]
                    && who.iter().all(|p| house.parties.contains(p))
                    && order.priority <= LAST
            };
            let order = read(&t).filter(known);
            let order = order.ok_or(Broken::Reservation(t.id))?;
            house.enter(
                Waiting {
                    order,
                    id: t.id,
                    since: t.timestamp,
                    due: (t.timeout > 0).then(|| t.timestamp + t.timeout),
                },
                book.clock(),
            );
        }
        house.stirred.clear();
        if house.count > house.room() {
            return Err(Broken::Crowded(house.count));
        }
        Ok(house)
    }

    /// Takes in one settled transfer of the past.
    fn recall(&mut self, t: &Transfer) {
        let party = chart::sub_of(t.debit).0;
        let place = Place {
            party,
            asset: t.ledger,
        };
        match t.code {
            code::PAYMENT if t.effective == self.today && t.user_data >> 32 == 0 => {
                self.count_out(place, chart::sub_of(t.credit).0, t.amount);
            }
            code::KEEPS => self.line(place).kept = heard(t.amount).unwrap_or(0),
            code::LIMITS_ALL => self.line(place).limit = heard(t.amount),
            code::LIMITS_ONE => {
                let other = low_u32(t.user_data, 32);
                self.limit_one(place, other, heard(t.amount));
            }
            code::SUSPENDED => {
                if heard(t.amount).is_some() {
                    self.suspended.insert(party);
                } else {
                    self.suspended.remove(&party);
                }
            }
            code::CLOSED => self.closed = low_u32(t.user_data, 32),
            // Whatever is begun or done next, the one before is over.
            code::MARK => self.unfinished = None,
            code::HEARD => self.hear(Heard::written(t)),
            _ => {}
        }
    }

    pub(super) fn reservation(&self, id: TransferId, order: &Order) -> Transfer {
        let (from, to) = (order.place(), order.payee());
        let (pays, paid) = (
            self.account(from, code::PAYS),
            self.account(to, code::IS_PAID),
        );
        let amount = u128::from(order.sum.amount);
        Transfer::new(id, pays, paid, amount, from.asset, self.today)
            .pending(0)
            .with_code(code::PAYMENT)
            .with_user_data(terms(order))
    }

    /// All of it but what makes no difference.
    pub(super) fn remembered(&self) -> House {
        let mut all = self.clone();
        for line in all.lines.values_mut() {
            line.out_to.retain(|_, out| *out != 0);
        }
        all.lines.retain(|_, line| *line != Line::default());
        all.stirred.clear();
        all
    }
}

/// The id of a transfer the house makes of its own accord.
pub(super) fn own_id(clock: u64, index: usize) -> TransferId {
    let index = u32::try_from(index).unwrap_or(u32::MAX);
    TransferId(kind::OTHER << 120 | u128::from(clock) << 32 | u128::from(index))
}
