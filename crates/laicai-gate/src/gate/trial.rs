//! What a client's book would say after bookings nobody has proposed.
//!
//! The idea of a log that can be forked, so that an agent tries things on a
//! copy and only a chosen copy counts, is `AgileLog`'s (Bhat et al., 2026,
//! <https://arxiv.org/abs/2604.14590>). Theirs can be promoted. A [`Trial`]
//! cannot: it gives away no command, so what was tried has to be proposed,
//! and approved by a person, like everything else.

use std::collections::BTreeMap;

use laicai_book::{Account, Book, Command, Transfer};
use laicai_core::{CellId, InstrumentId};

use super::{Checked, Config, Finding, Proposal, Refused, Security, check};
use crate::chart;

/// Why a booking tried out did not go in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotTried {
    /// The gate would refuse it.
    Refused(Refused),
    /// The gate would let it through and the book would not have it.
    Book(String),
}

/// A copy of one client's settled accounts to try bookings on.
#[derive(Debug)]
pub struct Trial {
    book: Book,
    cell: CellId,
}

impl Trial {
    /// Begins with what `cell` has now in `book`. What waits for approval is
    /// left out: it may never be booked.
    pub fn of(book: &Book, cell: CellId) -> Trial {
        Trial {
            book: book.fork(chart::of(cell)),
            cell,
        }
    }

    /// Books `proposal` here if the gate lets it through, by the rules it
    /// has for a real one, and says what it finds about it.
    ///
    /// # Errors
    ///
    /// If the gate or the book refuses it. Nothing has then moved.
    pub fn book(
        &mut self,
        securities: &BTreeMap<InstrumentId, Security>,
        config: &Config,
        proposal: Proposal,
    ) -> Result<Vec<Finding>, NotTried> {
        assert_eq!(proposal.cell, self.cell, "a trial is of one client");
        let checked = check(&self.book, securities, config, proposal).map_err(NotTried::Refused)?;
        let Checked {
            findings,
            accounts,
            transfers,
            ..
        } = checked;
        let now = self.book.clock();
        let opened = self
            .book
            .execute(&Command::CreateAccounts { now, accounts });
        if let Some((_, why)) = opened.account_errors.first() {
            return Err(NotTried::Book(format!("{why:?}")));
        }
        let settled = |mut leg: Transfer| {
            leg.flags.pending = false;
            leg.timeout = 0;
            leg
        };
        let transfers = transfers.into_iter().map(settled).collect();
        let now = self.book.clock();
        let booked = self
            .book
            .execute(&Command::CreateTransfers { now, transfers });
        if let Some((_, why)) = booked.transfer_errors.first() {
            return Err(NotTried::Book(format!("{why:?}")));
        }
        Ok(findings)
    }

    /// The client's accounts as they would be, in id order.
    pub fn accounts(&self) -> impl Iterator<Item = &Account> {
        self.book.accounts()
    }
}
