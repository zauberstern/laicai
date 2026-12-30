//! Suspending a party, and the end of the day.

use std::collections::BTreeMap;

use crate::{
    chart,
    paying::{
        clock::date_of,
        release::{release, verify},
    },
};
use laicai_book::{Book, DurableBook, Ledger, Storage, code as account};

use super::{
    Answer, Effects, House, Name, Place, Waiting, code,
    fault::{Broken, Failed, Refusal},
    record::{own_id, said},
};

impl House {
    /// Suspends a party. What waits of its or for it is let go, and no more
    /// is taken. What has settled stays settled.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn suspend<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        party: u32,
    ) -> Answer<Effects> {
        let mut effects = Effects::default();
        self.settle(books, &mut effects)?;
        let place = match self.anywhere(party) {
            Ok(place) => place,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if !self.suspended.insert(party) {
            return Ok(Ok(effects));
        }
        let its = |w: &&Waiting| w.order.name.party == party || w.order.to == party;
        let these: Vec<Waiting> = self.all_waiting().filter(its).copied().collect();
        self.note_and_let_go(
            books,
            (place, code::SUSPENDED, said(Some(1)), 0),
            (&these, code::STOPPED),
            &mut effects,
        )?;
        self.settle(books, &mut effects)?;
        Ok(Ok(effects))
    }

    /// Lets a suspended party back in, with nothing waiting.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn readmit<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        party: u32,
    ) -> Answer<Effects> {
        let place = match self.anywhere(party) {
            Ok(place) => place,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if !self.suspended.remove(&party) {
            return Ok(Ok(Effects::default()));
        }
        self.say(books, place, code::SUSPENDED, said(None), 0)
    }

    /// A place of a party, for what is said of it in every asset.
    fn anywhere(&self, party: u32) -> Result<Place, Refusal> {
        let asset = self.assets.first().copied();
        self.known(party, asset.unwrap_or(Ledger(0)))
    }

    /// Every payment that waits, for whatever it waits.
    pub fn all_waiting(&self) -> impl Iterator<Item = &Waiting> {
        let queued = self.lines.values().flat_map(|l| l.waiting.values());
        queued.chain(self.later.values())
    }

    /// Writes one thing down and lets go of the payments it ends, in one
    /// chain: a crash cannot leave the one without the other.
    fn note_and_let_go<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        (place, code, amount, about): (Place, u16, u128, u128),
        (these, why): (&[Waiting], u16),
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        let id = own_id(books.book().clock(), 0);
        let mut chain = vec![self.noted(id, place, code, amount, about).linked()];
        chain.extend(these.iter().map(|w| self.end(w, why).linked()));
        if let Some(last) = chain.last_mut() {
            last.flags.linked = false;
        }
        House::submit(books, chain)?;
        for w in these {
            self.leave(w);
            effects.let_go.push(w.order.name);
        }
        Ok(())
    }

    /// What everybody still has to bring for all that waits to settle, and
    /// which payments no money would settle.
    #[must_use]
    pub fn needs(&self, book: &Book) -> Needs {
        let asked = self.ask(book, &self.everywhere());
        let mut rich = asked.question.clone();
        for queue in &mut rich.queues {
            // More than all payments there can be come to.
            queue.balance = 1 << 100;
        }
        let settles = release(&rich).map_or_else(
            |_| vec![false; rich.payments.len()],
            |answer| answer.settles,
        );
        let queues = &asked.question.queues;
        let mut after: Vec<i128> = queues.iter().map(|q| q.balance).collect();
        // What a queue has to be left with, once it settles more than what
        // is urgent.
        let mut floor = vec![0; queues.len()];
        // No money makes it later than it is.
        let mut held: Vec<Name> = self.later.values().map(|w| w.order.name).collect();
        for ((p, w), settles) in rich.payments.iter().zip(&asked.waiting).zip(settles) {
            if !settles {
                held.push(w.order.name);
                continue;
            }
            let (from, to) = (p.from as usize, p.to as usize);
            after[from] -= i128::from(p.amount);
            after[to] += i128::from(p.amount);
            if !p.urgent {
                floor[from] = queues[from].kept;
            }
        }
        let short = asked.places.iter().zip(after.iter().zip(&floor));
        let bring = short.filter_map(|(place, (after, floor))| {
            let amount = u128::try_from(floor - after).ok().filter(|a| *a > 0)?;
            Some((*place, amount))
        });
        Needs {
            bring: bring.collect(),
            held,
        }
    }

    /// Closes the day and lets go what waits, except payments that are not to
    /// settle before a later day.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn close<S: Storage>(&mut self, books: &mut DurableBook<S>) -> Answer<(Needs, Effects)> {
        let mut effects = Effects::default();
        self.settle(books, &mut effects)?;
        let Some(asset) = self.assets.first().copied() else {
            return Ok(Err(Refusal::Asset(Ledger(0))));
        };
        if self.closed >= self.today {
            return Ok(Err(Refusal::Closed));
        }
        let needs = self.needs(books.book());
        let today = self.today;
        let over = |w: &&Waiting| date_of(u64::from(w.order.from) * 60) <= today;
        let these: Vec<Waiting> = self.all_waiting().filter(over).copied().collect();
        self.closed = today;
        let party = self.parties.first().copied().unwrap_or(0);
        let place = Place { party, asset };
        self.note_and_let_go(
            books,
            (place, code::CLOSED, said(None), today.into()),
            (&these, code::LAPSED),
            &mut effects,
        )?;
        self.settle(books, &mut effects)?;
        Ok(Ok((needs, effects)))
    }

    /// Whether this is the house in the book and a sound one: every waiting
    /// payment can be read, everything settled is paid, everybody's money is
    /// what was brought in, and nothing waits that could settle.
    ///
    /// # Errors
    ///
    /// Says what is wrong.
    pub fn check(&self, book: &Book) -> Result<(), Broken> {
        let read = self.rebuild(book)?;
        if read.remembered() != self.remembered() {
            return Err(Broken::Memory);
        }
        let mut money: BTreeMap<Ledger, i128> = BTreeMap::new();
        for a in book.accounts_between(chart::of(self.cell)) {
            let uneven = a.debits_posted != a.credits_posted;
            match a.code {
                code::PAYS | code::IS_PAID if uneven => return Err(Broken::Uneven(a.id)),
                code::MONEY | account::EXTERNAL => {
                    *money.entry(a.ledger).or_default() += a.credit_balance();
                }
                _ => {}
            }
        }
        if let Some((asset, _)) = money.iter().find(|(_, sum)| **sum != 0) {
            return Err(Broken::Total(*asset));
        }
        let asked = self.ask(book, &self.everywhere());
        let answer = release(&asked.question).map_err(|_| Broken::Memory)?;
        match verify(&asked.question, &answer) {
            Ok(0) => Ok(()),
            _ => Err(Broken::Idle),
        }
    }
}

/// What everybody still has to bring.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    /// Who is short, and by how much. If all of them bring it, everything
    /// settles but what is `held`.
    pub bring: Vec<(Place, u128)>,
    /// Payments that money alone does not settle now: their time has not
    /// come, the other half is missing, or a limit stands in the way, of
    /// these or of one before them.
    pub held: Vec<Name>,
}
