//! Everything a market and a book say, folded into one line, so that two
//! builds can be asked whether they are the same program.
//!
//! Usage: same [--seeds FROM TO] [--ops FILE.ops N]
//!
//! Made-up histories are odd on purpose: traders short of money, keys used
//! twice, orders of no size, chains that break, reservations that lapse.
//! Real orders are not odd and are many. Of both it hashes every command
//! that reaches the book, every answer, and the book that is left.

use laicai_book::journal::encode;
use laicai_book::{Account, Book, Command, Ledger, Reply, Transfer};
use laicai_core::{AccountId, CellId, Currency, Domain, InstrumentId, TransferId};
use laicai_market::{Books, Kind, Market, Opening, Place, Side, Trader, Venue};
use race_market::load;

const DAY: u32 = 20_261_224;

/// Chained: each thing said is hashed with all that was said before it.
struct Said([u8; 32]);

impl Said {
    fn hear(&mut self, what: &[u8]) {
        self.0 = Domain::Journal.hash_parts(&[&self.0, what]).0;
    }

    fn debug(&mut self, what: &impl std::fmt::Debug) {
        self.hear(format!("{what:?}").as_bytes());
    }
}

/// A book that listens to what it is told and what it answers.
struct Heard {
    book: Book,
    said: Said,
}

impl Heard {
    fn new() -> Heard {
        Heard {
            book: Book::new(),
            said: Said([0; 32]),
        }
    }
}

impl Books for Heard {
    type Error = core::convert::Infallible;

    fn book(&self) -> &Book {
        &self.book
    }

    fn submit(&mut self, command: &Command) -> Result<Reply, Self::Error> {
        self.said.hear(&encode(command));
        let reply = self.book.execute(command);
        self.said.debug(&reply);
        Ok(reply)
    }
}

/// splitmix64.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn under(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn one_in(&mut self, n: u64) -> bool {
        self.under(n) == 0
    }
}

fn market() -> Market {
    Market {
        cell: CellId(1),
        currency: Currency::EUR,
        instrument: InstrumentId(7),
    }
}

/// What a book is asked at the end.
fn end(heard: &mut Heard) {
    let book = &heard.book;
    book.check().expect("the book holds together");
    let all: Vec<Account> = book.accounts().cloned().collect();
    let some = AccountId(all.get(all.len() / 3).map_or(1, |a| a.id.0));
    let thread: Vec<_> = book.postings_of(some).copied().collect();
    let past = book.credit_balance_as_of(some, DAY, book.clock() / 2);
    let open: Vec<Transfer> = book.open_reservations().into_iter().cloned().collect();
    let digest = book.digest();
    let count = (book.clock(), book.recorded(), book.postings().len());
    heard.said.hear(&digest.0);
    heard.said.debug(&(all, thread, past, open, count));
}

fn market_history(seed: u64) -> [u8; 32] {
    let mut dice = Dice(seed);
    let mut heard = Heard::new();
    let traders = 2 + dice.under(12);
    // From penniless to never short.
    let purse = 10u128.pow(u32::try_from(dice.under(7)).unwrap());
    let openings: Vec<Opening> = (1..=traders)
        .map(|t| Opening {
            trader: Trader(t),
            cash: u128::from(dice.under(100)) * purse,
            units: u128::from(dice.under(20)) * purse,
        })
        .collect();
    for command in market().open(1, DAY, &openings) {
        heard.submit(&command).unwrap();
    }
    let mut venue = Venue::new(market());
    if dice.one_in(3) {
        venue = venue.with_max_fills(usize::try_from(dice.under(5)).unwrap());
    }
    if dice.one_in(4) {
        venue = venue.holding_first();
    }
    let (prices, sizes) = (1 + dice.under(40), 1 + dice.under(60));
    let clock = dice.one_in(2);
    let mut numbers = vec![0];
    for step in 0..400u64 {
        let trader = Trader(dice.under(traders + 1) + u64::from(!dice.one_in(20)));
        let now = if clock { step * 50 } else { 0 };
        let pick = usize::try_from(dice.under(numbers.len() as u64)).unwrap();
        if dice.one_in(4) {
            let whose = if dice.one_in(5) { trader.0 } else { 0 };
            let number = numbers[pick];
            let owner = venue.orders().get(number).map_or(trader.0, |o| o.party);
            let who = Trader(if whose == 0 { owner } else { whose });
            let done = venue.cancel(&mut heard, now, DAY, who, number).unwrap();
            heard.said.debug(&done);
            continue;
        }
        let kind = [
            Kind::Limit,
            Kind::Limit,
            Kind::ImmediateOrCancel,
            Kind::PostOnly,
        ][usize::try_from(dice.under(4)).unwrap()];
        let huge = dice.one_in(200);
        let ask = Place {
            trader,
            key: if dice.one_in(15) { step / 2 } else { step },
            side: if dice.one_in(2) {
                Side::Buy
            } else {
                Side::Sell
            },
            price: if huge {
                u64::MAX
            } else {
                100 + dice.under(prices) - u64::from(dice.one_in(90)) * 100
            },
            quantity: if huge {
                u64::MAX
            } else {
                dice.under(sizes) + u64::from(!dice.one_in(60))
            },
            kind,
        };
        let done = venue.place(&mut heard, now, DAY + u32::from(dice.one_in(9)), &ask);
        heard.said.debug(&done);
        if let Ok(Ok(taken)) = done {
            numbers.push(taken.number);
        }
        let waiting = |side| venue.orders().waiting(side).count();
        let shape = (
            waiting(Side::Buy),
            waiting(Side::Sell),
            venue.orders().len(),
        );
        heard.said.debug(&(
            shape,
            venue.orders().best(Side::Buy),
            venue.orders().best(Side::Sell),
        ));
    }
    venue
        .check(&heard.book)
        .expect("the market and the book agree");
    let queue: Vec<_> = [Side::Buy, Side::Sell]
        .into_iter()
        .flat_map(|s| venue.orders().waiting(s).copied())
        .collect();
    heard.said.debug(&queue);
    end(&mut heard);
    heard.said.0
}

/// The book by itself, asked for things no market would.
fn book_history(seed: u64) -> [u8; 32] {
    let mut dice = Dice(!seed);
    let mut heard = Heard::new();
    let (eur, usd) = (
        Ledger::currency(Currency::EUR),
        Ledger::currency(Currency::USD),
    );
    let many = 2 + dice.under(30);
    // Accounts are opened out of order now and then, and some later.
    for round in 0..3 {
        let accounts = (0..many)
            .map(|n| {
                let id = if dice.one_in(3) {
                    dice.under(many * 3)
                } else {
                    round * many + n
                };
                let ledger = if dice.one_in(8) { usd } else { eur };
                let cell = CellId(1 + u32::from(dice.one_in(8)));
                let mut a = Account::new(AccountId(u128::from(id)), cell, ledger, 1);
                a.flags.debits_must_not_exceed_credits = dice.one_in(4);
                a.flags.credits_must_not_exceed_debits = dice.one_in(6);
                a.debits_posted = u128::from(dice.one_in(40));
                a
            })
            .collect();
        let now = dice.under(5);
        heard
            .submit(&Command::CreateAccounts { now, accounts })
            .unwrap();
        for _ in 0..50 {
            let clock = heard.book.clock();
            if dice.one_in(8) {
                let now = clock + dice.under(60);
                heard.submit(&Command::Expire { now }).unwrap();
                continue;
            }
            let transfers = (0..1 + dice.under(12))
                .map(|_| {
                    let id = |dice: &mut Dice| TransferId(u128::from(dice.under(900)));
                    let account = |dice: &mut Dice| AccountId(u128::from(dice.under(many * 3)));
                    let amount = match dice.under(60) {
                        0 => u128::MAX,
                        1 => i128::MAX.unsigned_abs() - 1,
                        n => u128::from(n - 2),
                    };
                    let ledger = if dice.one_in(9) { usd } else { eur };
                    let ids = (id(&mut dice), account(&mut dice), account(&mut dice));
                    let mut t = Transfer::new(ids.0, ids.1, ids.2, amount, ledger, DAY);
                    match dice.under(6) {
                        0 | 1 => t.flags.pending = true,
                        2 => t.flags.post_pending = true,
                        3 => t.flags.void_pending = true,
                        _ => {}
                    }
                    if dice.one_in(40) {
                        t.flags.pending = true;
                    }
                    if t.flags.pending && dice.one_in(2) {
                        t.timeout = dice.under(80);
                    }
                    if t.flags.post_pending || t.flags.void_pending || dice.one_in(50) {
                        let of = id(&mut dice);
                        // Mostly one that is there, and as it is there.
                        let found = heard.book.open_reservations();
                        let open = found.get(usize::try_from(of.0).unwrap() % found.len().max(1));
                        t.pending_id = Some(open.map_or(of, |o| o.id));
                        if let Some(open) = open
                            && !dice.one_in(6)
                        {
                            (t.debit, t.credit, t.ledger) = (open.debit, open.credit, open.ledger);
                            t.amount = if dice.one_in(2) { 0 } else { open.amount / 2 };
                        }
                    }
                    t.flags.linked = dice.one_in(3);
                    t
                })
                .collect();
            let now = (clock + dice.under(8)).saturating_sub(u64::from(dice.one_in(20)));
            heard
                .submit(&Command::CreateTransfers { now, transfers })
                .unwrap();
        }
    }
    end(&mut heard);
    heard.said.0
}

/// The first asks of a real day, as the race sends them.
fn real(path: &str, most: usize) -> [u8; 32] {
    let ops = load(path, most).unwrap();
    let mut all = Said([0; 32]);
    let instruments = ops.iter().map(|op| op.instrument).max().unwrap_or(0);
    for instrument in 0..=instruments {
        let mine = || ops.iter().filter(move |op| op.instrument == instrument);
        let mut traders: Vec<u32> = mine().map(|op| op.trader).collect();
        traders.sort_unstable();
        traders.dedup();
        let mut heard = Heard::new();
        let openings: Vec<Opening> = traders
            .iter()
            .map(|t| Opening {
                trader: Trader(u64::from(*t)),
                cash: 1 << 40,
                units: 1 << 32,
            })
            .collect();
        for command in market().open(1, DAY, &openings) {
            heard.submit(&command).unwrap();
        }
        let mut venue = Venue::new(market());
        let mut numbers = std::collections::HashMap::new();
        for op in mine() {
            let trader = Trader(u64::from(op.trader));
            if op.kind == race_market::Kind::Cancel {
                let number = numbers.get(&op.id).copied().unwrap_or(0);
                let done = venue.cancel(&mut heard, 0, DAY, trader, number).unwrap();
                heard.said.debug(&done);
                continue;
            }
            let ask = Place {
                trader,
                key: op.id,
                side: if op.buy { Side::Buy } else { Side::Sell },
                price: u64::from(op.price),
                quantity: op.quantity,
                kind: match op.kind {
                    race_market::Kind::Take => Kind::ImmediateOrCancel,
                    _ => Kind::Limit,
                },
            };
            let done = venue.place(&mut heard, 0, DAY, &ask).unwrap();
            if let Ok(taken) = &done {
                numbers.insert(op.id, taken.number);
            }
            heard.said.debug(&done);
        }
        venue
            .check(&heard.book)
            .expect("the market and the book agree");
        end(&mut heard);
        all.hear(&heard.said.0);
    }
    all.0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let after = |name: &str| args.iter().position(|a| a == name).map(|i| &args[i + 1..]);
    let mut all = Said([0; 32]);
    if let Some([from, to, ..]) = after("--seeds") {
        for seed in from.parse::<u64>().unwrap()..to.parse().unwrap() {
            all.hear(&market_history(seed));
            all.hear(&book_history(seed));
        }
    }
    if let Some([path, most, ..]) = after("--ops") {
        all.hear(&real(path, most.parse().unwrap()));
    }
    let hex: String = all.0.iter().map(|b| format!("{b:02x}")).collect();
    println!("{hex}");
}
