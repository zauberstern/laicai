//! Two threads for one instrument: one matches, the other books.
//!
//! The ledger takes most of an order's time, and an order cannot be matched
//! before those in front of it. But what the ledger will say to one is
//! nearly always plain beforehand. So [`Tandem`] stands in for the books:
//! what they are certain to take goes to the other thread, and the market
//! goes on to the next order. Where anything is in doubt it fetches the
//! books home, asks them, and has them judge that order before it goes on.
//!
//! Certain means that no order in front can change it:
//!
//! - its key was in no order before the books left, and has not come since;
//! - its trader covers it, counting what goes out and nothing that comes in;
//! - no total of any account can come near what the books can count;
//! - nobody but the market writes these books.
//!
//! The ledger judges those too. Should it refuse one, this file is wrong,
//! and [`in_tandem`] panics. So nobody outside is to hear an answer before
//! it returns.

use core::convert::Infallible;

use crate::orders::{Numbered, Order, Side};
use crate::threads::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use crate::threads::thread;
use crate::venue::{Books, Market, Trader, amount, covered, first_use, room};
use laicai_book::{Account, Book, Command, Reply, Transfer};

/// Transfers that go to the other thread together. They lie side by side,
/// because each cache line fetched from another core by itself is waited
/// for.
const LOAD: usize = if cfg!(test) { 3 } else { 1 << 10 };

/// Loads that may wait for the ledger. More would only push each other out
/// of the cache.
const WAITING: usize = if cfg!(test) { 2 } else { 16 };

/// Orders judged at home before the books are sent out again. A trader who
/// is short asks often, and going to and fro costs more than it saves.
const HOME: usize = if cfg!(test) { 2 } else { 1 << 8 };

/// Commands on their way to the ledger.
#[derive(Debug, Default)]
struct Load {
    /// When each is, and how many of `transfers` are its own.
    commands: Vec<(u64, usize)>,
    transfers: Vec<Transfer>,
}

enum Out<'b, B> {
    Books(&'b mut B),
    Load(Load),
    ComeHome,
}

enum Back<'b, B> {
    Books(&'b mut B),
    /// Taken by the ledger, for its room to be used again.
    Load(Load),
}

/// What is certain about a trader.
#[derive(Clone, Copy, Debug)]
struct Standing {
    /// Whether the books had a highest key for them.
    known: bool,
    /// If not, whether none of the keys they come with was in the books.
    fresh: bool,
    /// The highest key they have come with.
    highest: Option<u64>,
    /// At least this much cash and this many units are free.
    free: [u128; 2],
}

/// Books that are elsewhere, being written. See [the module](self).
pub struct Tandem<'b, B> {
    /// The books, while they are here, and how many more orders they stay.
    home: Option<&'b mut B>,
    stay: usize,
    out: SyncSender<Out<'b, B>>,
    back: Receiver<Back<'b, B>>,
    load: Load,
    clock: u64,
    standings: Numbered<Standing>,
    /// How much may still move before a total could be too large.
    countable: u128,
    /// Whether the ledger is certain to take the market's next command.
    certain: bool,
    /// Whether the books are as a market leaves them. Once they are not,
    /// nothing is certain any more.
    ours: bool,
}

impl<B> std::fmt::Debug for Tandem<'_, B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tandem").finish_non_exhaustive()
    }
}

/// Does `work` with books that run ahead on another thread, and returns when
/// all of it is booked. `coming` names the orders `work` will place, each by
/// its trader and key.
///
/// The orders waiting in `work`'s market must be the ones in `books`, as
/// [`Venue::check`](crate::Venue::check) tells.
///
/// # Panics
///
/// If `work` does, or if the ledger refuses what was certain. An order that
/// `coming` left out, with a key used before, does that, and so does a market
/// that is not the one in `books`.
pub fn in_tandem<B, T>(
    books: &mut B,
    market: &Market,
    coming: impl Iterator<Item = (Trader, u64)>,
    work: impl FnOnce(&mut Tandem<'_, B>) -> T,
) -> T
where
    B: Books<Error = Infallible> + Send,
{
    let book = books.book();
    let ours = laid_out(book, market);
    let most = book.accounts().map(highest_total).max().unwrap_or(0);
    // What waits in escrow may move besides what is still to come.
    let countable = i128::MAX
        .unsigned_abs()
        .saturating_sub(most.saturating_mul(4));
    let mut standings = Numbered::default();
    for (trader, key) in coming {
        let new = || {
            let highest = book.highest_under(trader.0);
            Standing {
                known: highest.is_some(),
                fresh: true,
                highest,
                free: free(book, market, trader),
            }
        };
        let standing = standings.entry(trader.0).or_insert_with(new);
        // Without a highest, each key is looked for.
        if !standing.known {
            standing.fresh = standing.fresh && first_use(book, trader, key).is_none();
        }
    }
    let clock = book.clock();
    thread::scope(|scope| {
        let (out, orders) = sync_channel(WAITING);
        let (done, back) = channel();
        let ledger = scope.spawn(move || keep(&orders, &done));
        let mut tandem = Tandem {
            home: Some(books),
            stay: 0,
            out,
            back,
            load: Load::default(),
            clock,
            standings,
            countable,
            certain: false,
            ours,
        };
        let done = work(&mut tandem);
        drop(tandem);
        if let Err(panic) = ledger.join() {
            std::panic::resume_unwind(panic);
        }
        done
    })
}

/// The other thread: books what it is sent for as long as something comes.
fn keep<'b, B: Books<Error = Infallible>>(
    orders: &Receiver<Out<'b, B>>,
    done: &Sender<Back<'b, B>>,
) {
    let mut books = None;
    let mut command = Command::CreateTransfers {
        now: 0,
        transfers: Vec::new(),
    };
    for order in orders {
        let back = match order {
            Out::Books(sent) => {
                books = Some(sent);
                continue;
            }
            Out::ComeHome => Back::Books(books.take().expect("they are here")),
            Out::Load(mut load) => {
                let mut left = load.transfers.as_slice();
                for (when, count) in load.commands.drain(..) {
                    let (its, rest) = left.split_at(count);
                    left = rest;
                    if let Command::CreateTransfers { now, transfers } = &mut command {
                        *now = when;
                        transfers.clear();
                        transfers.extend_from_slice(its);
                    }
                    let books = books.as_mut().expect("they came first");
                    let Ok(reply) = books.submit(&command);
                    let refused = &reply.transfer_errors;
                    assert!(
                        refused.is_empty(),
                        "this was certain: {command:?} {refused:?}"
                    );
                }
                load.transfers.clear();
                Back::Load(load)
            }
        };
        // Nobody listens once the last has been sent.
        let _ = done.send(back);
    }
}

/// Whether both sides can be paid: escrow has its accounts, and so has every
/// trader. A trader of another market in the same book has none here.
fn laid_out(book: &Book, market: &Market) -> bool {
    let there = |side: Side, id| {
        book.account(id).is_some_and(|account| {
            account.ledger == market.ledger(side)
                && account.cell == market.cell
                && !account.flags.credits_must_not_exceed_debits
        })
    };
    let sides = [Side::Buy, Side::Sell];
    let paid = |trader| {
        let mut sides = sides.into_iter();
        sides.all(|side| there(side, market.account(side, trader)))
    };
    let trader = |account: &Account| {
        let mut sides = sides.into_iter();
        sides.find_map(|side| market.trader(side, account.id))
    };
    sides
        .into_iter()
        .all(|side| there(side, market.escrow(side)))
        && book.accounts().filter_map(trader).all(paid)
}

fn highest_total(account: &Account) -> u128 {
    let posted = account.debits_posted.max(account.credits_posted);
    let pending = account.debits_pending.max(account.credits_pending);
    posted.max(pending)
}

/// How much cash and how many units a trader could put up now.
fn free(book: &Book, market: &Market, trader: Trader) -> [u128; 2] {
    [Side::Buy, Side::Sell].map(|side| room(book, market, side, trader))
}

fn which(side: Side) -> usize {
    match side {
        Side::Buy => 0,
        Side::Sell => 1,
    }
}

/// Also when `work` panics: the market has these orders already.
impl<B> Drop for Tandem<'_, B> {
    fn drop(&mut self) {
        // If nobody takes it, the ledger's thread has said why.
        let _ = self.out.send(Out::Load(std::mem::take(&mut self.load)));
    }
}

impl<'b, B: Books<Error = Infallible>> Tandem<'b, B> {
    /// Sends off what has gathered.
    fn send(&mut self) {
        if !self.load.commands.is_empty() {
            let mut empty = Load::default();
            while let Ok(back) = self.back.try_recv() {
                if let Back::Load(spent) = back {
                    empty = spent;
                }
            }
            let load = std::mem::replace(&mut self.load, empty);
            self.out(Out::Load(load));
        }
    }

    fn out(&self, out: Out<'b, B>) {
        assert!(
            self.out.send(out).is_ok(),
            "the ledger's thread has stopped"
        );
    }

    /// The books, once they have taken all that went ahead.
    fn home(&mut self) -> &mut B {
        if self.home.is_none() {
            self.send();
            self.out(Out::ComeHome);
            while self.home.is_none() {
                match self.back.recv().expect("the ledger's thread has stopped") {
                    Back::Books(books) => self.home = Some(books),
                    Back::Load(_) => {}
                }
            }
            self.stay = HOME;
        }
        self.home.as_mut().expect("they have come")
    }
}

impl<B: Books<Error = Infallible>> Books for Tandem<'_, B> {
    type Error = Infallible;
    const FORESEES: bool = true;

    fn book(&mut self) -> &Book {
        self.home().book()
    }

    fn time(&mut self) -> u64 {
        self.clock
    }

    fn used(&mut self, trader: Trader, key: u64) -> Option<u64> {
        if self.ours
            && let Some(standing) = self.standings.get_mut(&trader.0)
            && standing.fresh
            && standing.highest.is_none_or(|highest| key > highest)
        {
            standing.highest = Some(key);
            return None;
        }
        first_use(self.book(), trader, key)
    }

    fn covers(&mut self, market: &Market, order: &Order) -> bool {
        let Order { side, party, .. } = *order;
        let moves = amount(Side::Buy, order.price, order.quantity)
            .saturating_add(amount(Side::Sell, order.price, order.quantity))
            .saturating_mul(4);
        let wanted = amount(side, order.price, order.quantity);
        let countable = self.countable.checked_sub(moves);
        self.countable = countable.unwrap_or(0);
        let known = self.standings.get_mut(&party);
        self.certain = false;
        if self.ours
            && countable.is_some()
            && let Some(free) = known.map(|known| &mut known.free[which(side)])
            && let Some(left) = free.checked_sub(wanted)
        {
            *free = left;
            self.certain = true;
            return true;
        }
        let book = self.book();
        let answer = covered(book, market, order);
        // They may have more than was counted. This order is still to go off.
        let mut now = free(book, market, Trader(party));
        let left = &mut now[which(side)];
        *left = left.saturating_sub(wanted);
        if let Some(known) = self.standings.get_mut(&party) {
            known.free = now;
        }
        answer
    }

    fn gives_up(&mut self, order: &Order) {
        self.certain = self.ours;
        if let Some(standing) = self.standings.get_mut(&order.party) {
            let free = &mut standing.free[which(order.side)];
            *free = free.saturating_add(amount(order.side, order.price, order.quantity));
        }
    }

    /// A command that is not the market's, and may do anything.
    fn submit(&mut self, command: &Command) -> Result<Reply, Infallible> {
        (self.ours, self.certain) = (false, false);
        self.settle(command)
    }

    fn settle(&mut self, command: &Command) -> Result<Reply, Infallible> {
        let certain = std::mem::take(&mut self.certain);
        let ahead = match command {
            Command::CreateTransfers { now, transfers } if certain && self.stay == 0 => {
                let end = now.checked_add(transfers.len() as u64);
                end.map(|end| (*now, transfers, end))
            }
            _ => None,
        };
        let Some((now, transfers, end)) = ahead else {
            let reply = self.home().submit(command);
            self.stay = self.stay.saturating_sub(1);
            self.clock = self.book().clock();
            return reply;
        };
        if let Some(books) = self.home.take() {
            self.out(Out::Books(books));
        }
        self.clock = end;
        self.load.commands.push((now, transfers.len()));
        self.load.transfers.extend_from_slice(transfers);
        if self.load.transfers.len() >= LOAD {
            self.send();
        }
        Ok(Reply::default())
    }
}

#[cfg(test)]
mod tests {
    use laicai_core::{CellId, Currency, InstrumentId};

    use super::*;
    use crate::threads::in_many_orders;
    use crate::{Kind, Opening, Place, Venue};

    const MARKET: Market = Market {
        cell: CellId(1),
        currency: Currency::EUR,
        instrument: InstrumentId(7),
    };

    fn open(cash: u128) -> (Book, Venue) {
        let trader = |t| Opening {
            trader: Trader(t),
            cash,
            units: 30,
        };
        let mut book = Book::new();
        for command in MARKET.open(1, 1, &[1, 2, 3].map(trader)) {
            assert_eq!(book.execute(&command), Reply::default());
        }
        (book, Venue::new(MARKET))
    }

    /// Orders that cross, some of them given up again.
    fn work(books: &mut impl Books<Error = Infallible>, venue: &mut Venue) -> Vec<String> {
        let mut said = Vec::new();
        for n in 1..=24_u64 {
            let place = Place {
                trader: Trader(1 + n % 3),
                key: n,
                side: if n % 5 < 3 { Side::Buy } else { Side::Sell },
                price: 95 + n * 7 % 11,
                quantity: 1 + n % 4,
                kind: Kind::Limit,
            };
            let Ok(answer) = venue.place(books, 0, 1, &place);
            said.push(format!("{answer:?}"));
            if let Ok(accepted) = answer
                && n % 4 == 0
            {
                let Ok(gone) = venue.cancel(books, 0, 1, place.trader, accepted.number);
                said.push(format!("{gone:?}"));
            }
        }
        said
    }

    #[test]
    fn however_the_two_threads_take_turns_the_market_is_the_same() {
        // Some who run short, so that the books go to and fro, and none.
        for cash in [900, 1_500, 1 << 90] {
            in_many_orders(400, move || {
                let (mut book, mut venue) = open(cash);
                let (mut plain, mut alone) = open(cash);
                let coming = (1..=24).map(|n| (Trader(1 + n % 3), n));
                let said = in_tandem(&mut book, &MARKET, coming, |books| work(books, &mut venue));
                assert_eq!(said, work(&mut plain, &mut alone));
                assert_eq!(book.digest(), plain.digest());
                assert_eq!(venue.check(&book), Ok(()));
            });
        }
    }

    #[test]
    fn what_was_accepted_is_booked_wherever_a_panic_finds_the_other_thread() {
        in_many_orders(400, || {
            let (mut book, mut venue) = open(1 << 90);
            let coming = (1..=24).map(|n| (Trader(1 + n % 3), n));
            let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                in_tandem(&mut book, &MARKET, coming, |books| {
                    work(books, &mut venue);
                    std::panic::resume_unwind(Box::new("something else"));
                });
            }));
            assert!(stopped.is_err());
            assert_eq!(venue.check(&book), Ok(()));
            let (mut plain, mut alone) = open(1 << 90);
            work(&mut plain, &mut alone);
            assert_eq!(book.digest(), plain.digest());
        });
    }
}
