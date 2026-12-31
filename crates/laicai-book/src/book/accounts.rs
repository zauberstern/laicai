//! The accounts of a book and where each stands.

use std::collections::BTreeMap;

use laicai_core::AccountId;
use laicai_core::share::shared;

use crate::model::{Account, Ledger};
use crate::stretch::{Names, narrow, wide};
use crate::table::{Index, Rows};

/// How many transfers a batch may have and still keep its accounts' places
/// on the stack. A trade in a market is this many or fewer.
pub(super) const FEW: usize = 8;

/// Places where an account's row may be noted, to be found without hashing.
const NEAR: u128 = 1 << 13;

/// With more accounts than this, looking there first mostly finds another,
/// and nothing is noted any more.
const MANY: usize = 1 << 14;

/// With fewer than this, the index is as small, and a book in which little
/// happens is spared a table of 32 KB.
const SOME: usize = 1 << 8;

/// The place for `id`. Ids of one kind numbered in turn have places of
/// their own. Any that share one are found through the index.
fn near(id: AccountId) -> usize {
    let mixed = (id.0 << 2) ^ (id.0 >> 96);
    usize::try_from(mixed % NEAR).expect("it is less than NEAR")
}

/// Every account. A row is never removed, so its number is good for as long
/// as the book is.
#[derive(Clone, Debug, Default)]
pub(super) struct Accounts {
    pub(super) rows: Rows<Held>,
    pub(super) index: Index,
    /// One more than the row of an account, at [`near`] its id; zero for
    /// none. Looked at before the index. Empty in a book of up to [`SOME`]
    /// accounts, and in one of more than [`MANY`].
    pub(super) near: Vec<u32>,
    /// How many of the first rows are in id order already, which is all of
    /// them after a restart and where numbers are given out in turn.
    pub(super) sorted: usize,
    /// The order of the others. Only opening an account changes it.
    pub(super) ordered: BTreeMap<AccountId, usize>,
    /// The accounts that changed in this stretch, if anybody will want to
    /// know.
    pub(super) touched: Option<Vec<usize>>,
    /// Which stretch this is.
    pub(super) stretch: u32,
}

/// On two cache lines, side by side, and never on three.
#[derive(Clone, Debug)]
#[repr(align(128))]
pub(crate) struct Held {
    pub(super) account: Account,
    /// The last stretch in which it changed.
    pub(super) touched: u32,
}

impl From<Account> for Held {
    fn from(account: Account) -> Held {
        Held {
            account,
            touched: 0,
        }
    }
}

impl Accounts {
    /// All of these, which are given in id order, put in place by as many
    /// as `hands` threads.
    pub(super) fn ordered(parts: &[Vec<Held>], hands: usize) -> Accounts {
        let empty = Index::default();
        let entries = shared(parts.iter().collect(), hands, |part| {
            empty.entries(part.iter().map(|held| held.account.id.0))
        });
        let mut sorted = 0;
        let entries: Vec<_> = parts
            .iter()
            .zip(entries)
            .map(|(part, entries)| {
                let base = sorted;
                sorted += part.len();
                (base, entries)
            })
            .collect();
        let mut accounts = Accounts {
            rows: Rows::joined(parts, hands),
            index: empty.filled(&entries, hands),
            sorted,
            ..Accounts::default()
        };
        if sorted <= MANY {
            for (at, held) in parts.iter().flatten().enumerate() {
                accounts.note(held.account.id, at);
            }
        }
        accounts
    }

    /// Notes the row of an account where [`Accounts::place`] looks first.
    pub(super) fn note(&mut self, id: AccountId, at: usize) {
        if at >= MANY {
            self.near = Vec::new();
            return;
        }
        if at == SOME {
            self.near = vec![0; usize::try_from(NEAR).expect("it is small")];
            for at in 0..SOME {
                self.near[near(self.rows[at].account.id)] = narrow(at + 1);
            }
        }
        if let Some(place) = self.near.get_mut(near(id)) {
            *place = narrow(at + 1);
        }
    }

    pub(super) fn place(&self, id: AccountId) -> Option<usize> {
        let is_it = |at: usize| self.rows[at].account.id == id;
        let noted = self.near.get(near(id)).and_then(|row| row.checked_sub(1));
        if let Some(at) = noted.and_then(|row| usize::try_from(row).ok())
            && is_it(at)
        {
            return Some(at);
        }
        self.index.find(self.index.hash(id.0), is_it)
    }

    pub(super) fn get(&self, id: AccountId) -> Option<&Account> {
        Some(&self.rows[self.place(id)?].account)
    }

    pub(super) fn open(&mut self, account: Account) {
        let id = account.id;
        let touched = self.stretch;
        let at = self.rows.push(Held { account, touched });
        self.index.insert(self.index.hash(id.0), at);
        self.note(id, at);
        if self.sorted == at && (at == 0 || self.rows[at - 1].account.id < id) {
            self.sorted += 1;
        } else {
            self.ordered.insert(id, at);
        }
        self.touched.iter_mut().for_each(|all| all.push(at));
    }

    /// An account that is about to change.
    pub(super) fn changing(&mut self, at: usize) -> &mut Account {
        let held = &mut self.rows[at];
        if let Some(touched) = &mut self.touched
            && held.touched != self.stretch
        {
            held.touched = self.stretch;
            touched.push(at);
        }
        &mut held.account
    }

    /// The accounts whose ids lie in `ids`, in id order.
    pub(super) fn between(
        &self,
        ids: core::ops::RangeInclusive<AccountId>,
    ) -> impl Iterator<Item = &Account> {
        let from = self.sorted_below(|id| id < *ids.start());
        let to = self.sorted_below(|id| id <= *ids.end());
        let mut sorted = (from..to).peekable();
        let mut others = self.ordered.range(ids).peekable();
        std::iter::from_fn(move || {
            let at = match (sorted.peek(), others.peek()) {
                (Some(at), Some((id, _))) if self.rows[*at].account.id < **id => sorted.next(),
                (_, Some(_)) => others.next().map(|(_, at)| *at),
                (_, None) => sorted.next(),
            };
            at.map(|at| &self.rows[at].account)
        })
    }

    /// How many of the sorted rows come before the first whose id is not `low`.
    pub(super) fn sorted_below(&self, low: impl Fn(AccountId) -> bool) -> usize {
        let (mut from, mut to) = (0, self.sorted);
        while from < to {
            let middle = usize::midpoint(from, to);
            if low(self.rows[middle].account.id) {
                from = middle + 1;
            } else {
                to = middle;
            }
        }
        from
    }
}

impl Names for Accounts {
    fn name(&self, row: u32) -> (AccountId, Ledger) {
        let account = &self.rows[wide(row)].account;
        (account.id, account.ledger)
    }
}
