//! Which orders a house has heard, begun and answered.

use std::collections::BTreeSet;

use laicai_book::{Book, DurableBook, Ledger, Storage, Transfer};
use laicai_core::Digest;

use super::fault::Failed;
use super::record::{low_u32, own_id};
use super::{House, Place, code};

impl House {
    /// The number of the last signed order that was heard of a signer, or
    /// nought.
    #[must_use]
    pub fn last_heard(&self, by: u32) -> u64 {
        self.heard.get(&by).copied().unwrap_or(0)
    }

    /// The signed order that was begun last, if nothing says it was done. It
    /// may be done once more: nothing came since.
    #[must_use]
    pub const fn unfinished(&self) -> Option<Heard> {
        self.unfinished
    }

    pub(super) fn hear(&mut self, heard: Heard) {
        self.heard.insert(heard.by, heard.number);
        self.unfinished = Some(heard);
    }

    /// Writes down up to which of its own numbers the house has heard each
    /// giver, and in the same piece whether the last was signed.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn mark<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        marks: &[(u128, Mark)],
        heard: Option<Heard>,
    ) -> Result<(), Failed> {
        let place = Place {
            party: self.parties.first().copied().unwrap_or(0),
            asset: self.assets.first().copied().unwrap_or(Ledger(0)),
        };
        if marks.is_empty() {
            return Ok(());
        }
        let clock = books.book().clock();
        let written = marks.iter().map(|(order, mark)| {
            let amount = 1 + u128::from(mark.done) + 2 * u128::from(mark.once);
            (code::MARK, amount, *order)
        });
        let heard_as = |h: Heard| {
            (
                code::HEARD,
                h.number.into(),
                h.order << 32 | u128::from(h.by),
            )
        };
        let written = written.chain(heard.map(heard_as)).enumerate();
        let noted = written.map(|(at, (code, amount, about))| {
            self.noted(own_id(clock, at), place, code, amount, about)
        });
        let noted = noted.collect();
        House::submit(books, noted)?;
        self.unfinished = None;
        if let Some(heard) = heard {
            self.hear(heard);
        }
        Ok(())
    }

    /// Everything [`House::mark`] wrote down, from the first.
    pub fn marks(book: &Book) -> impl Iterator<Item = (u128, Mark)> {
        let all = book.postings().filter_map(|p| book.transfer(p.transfer));
        all.filter(|t| t.code == code::MARK).map(|t| {
            let bits = t.amount.saturating_sub(1);
            let mark = Mark {
                done: bits & 1 != 0,
                once: bits & 2 != 0,
            };
            (t.user_data, mark)
        })
    }

    /// The signed orders that were heard and of which it is written down that
    /// they were done. The mark that comes next after one says so, or says
    /// that a run broke off in it.
    #[must_use]
    pub fn answered(book: &Book) -> BTreeSet<Heard> {
        let mut answered = BTreeSet::new();
        let mut last = None;
        for t in book.postings().filter_map(|p| book.transfer(p.transfer)) {
            if t.code == code::HEARD {
                last = Some(Heard::written(&t));
            } else if t.code == code::MARK {
                let done = t.amount.saturating_sub(1) & 1 != 0;
                answered.extend(last.take().filter(|_| done));
            }
        }
        answered
    }
}

/// Where an order is that somebody may give again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// It is done. If it is not, it is about to be, and if nothing says
    /// later that it is done, nobody knows whether it was.
    pub done: bool,
    /// It does nothing more if it is given again.
    pub once: bool,
}

/// A signed order, as the house remembers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Heard {
    /// Who signed it: a party, or nought for the house itself.
    pub by: u32,
    /// Which of its signer's it is. The numbers rise.
    pub number: u64,
    /// As much of its digest as the book has room for: 96 bits.
    pub(super) order: u128,
}

impl Heard {
    /// The signed order of this number, by the digest that was signed.
    #[must_use]
    pub fn new(by: u32, number: u64, signed: Digest) -> Heard {
        let bytes = signed.0.first_chunk().copied().unwrap_or_default();
        Heard {
            by,
            number,
            order: u128::from_le_bytes(bytes) >> 32,
        }
    }

    pub(super) fn written(t: &Transfer) -> Heard {
        Heard {
            by: low_u32(t.user_data, 32),
            number: u64::try_from(t.amount).unwrap_or(u64::MAX),
            order: t.user_data >> 32,
        }
    }
}
