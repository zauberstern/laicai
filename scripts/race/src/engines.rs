//! The four ledgers, each written the way a careful engineer would write it
//! against that engine's own client.

use std::collections::BTreeMap;
use std::path::Path;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

use laicai_book::store::Sizes;
use laicai_book::store::disk::FileDisk;
use laicai_book::{
    Account, Answer, Book, Command, DurableBook, DurablePages, FileStorage, Ledger, PagesError,
    Starting, Transfer, code,
};
use laicai_core::{AccountId, CellId, Currency, TransferId};
use tigerbeetle as tb;

use crate::Move;
use crate::served;

const DATE: u32 = 20_261_223;
/// Accounts created per request.
const OPENING: usize = 8_000;

pub enum Engine {
    Laicai(Soon<DurableBook<FileStorage>>),
    /// The same with its history on disk.
    Pages(Soon<DurablePages<FileStorage>>),
    /// `Pages` in a process of its own, behind a socket: see `served`.
    Served(served::Line),
    TigerBeetle(tb::Client),
    Sqlite(rusqlite::Connection),
    Postgres(postgres::Client),
}

/// A book that can say how much an account holds before all of it is back.
pub enum Soon<B> {
    Starting(Option<Starting<B>>),
    Back(Box<B>),
}

impl<B: Send + 'static> Soon<B> {
    fn new(book: Result<Starting<B>, PagesError>) -> Soon<B> {
        Soon::Starting(Some(book.expect("the book opens")))
    }

    /// The whole book, once it is back.
    fn back(&mut self) -> &mut B {
        if let Soon::Starting(book) = self {
            let book = book.take().expect("taken once");
            *self = Soon::Back(Box::new(book.wait().expect("the book opens")));
        }
        match self {
            Soon::Back(book) => book,
            Soon::Starting(_) => unreachable!("just seen to"),
        }
    }

    fn balances(&mut self, ids: &[u64], book: impl Fn(&B) -> &Book) -> Vec<i128> {
        if let (Soon::Starting(Some(early)), [id]) = (&*self, ids)
            && !early.is_back()
            && let Answer::Account(account) =
                early.account(AccountId((*id).into())).expect("it reads")
        {
            return vec![account.credit_balance()];
        }
        held(book(self.back()), ids)
    }
}

/// Movements on an account statement.
pub const LINES: usize = 10;
/// What an account statement takes: transfers by either of their accounts.
/// Without it both would read every transfer there is.
const INDEXES: &str = "create index if not exists transfer_debit on transfer (debit, id);
     create index if not exists transfer_credit on transfer (credit, id);";

impl Engine {
    pub fn connect(name: &str, place: &str) -> Engine {
        match name {
            "laicai" => {
                let journal = FileStorage::open(Path::new(place)).expect("a journal");
                Engine::Laicai(Soon::new(Starting::journal(journal)))
            }
            "pages" => {
                let place = Path::new(place);
                std::fs::create_dir_all(place).expect("a directory");
                let journal = FileStorage::open(&place.join("journal")).expect("a journal");
                let disk = FileDisk::open(&place.join("history")).expect("a directory");
                let book = Starting::pages(journal, Arc::new(disk), Sizes::default());
                Engine::Pages(Soon::new(book))
            }
            "served" => Engine::Served(served::Line::to(place)),
            "tigerbeetle" => Engine::TigerBeetle(tb::Client::new(0, place).expect("a client")),
            "sqlite" => Engine::Sqlite(sqlite(place).expect("the database opens")),
            "postgres" => Engine::Postgres(postgres(place)),
            "sqlite_indexed" => {
                let db = sqlite(place).expect("the database opens");
                db.execute_batch(INDEXES).expect("sql");
                Engine::Sqlite(db)
            }
            "postgres_indexed" => {
                let mut db = postgres(place);
                db.batch_execute(INDEXES).expect("sql");
                Engine::Postgres(db)
            }
            _ => panic!("no engine called {name}"),
        }
    }

    pub fn open_accounts(&mut self, count: u64) {
        self.open_these(&(1..=count).collect::<Vec<_>>());
    }

    /// Opens accounts, numbered in turn.
    pub fn open_these(&mut self, ids: &[u64]) {
        match self {
            Engine::Laicai(book) => {
                let book = book.back();
                for some in ids.chunks(OPENING) {
                    let command = opening(book.book().clock(), some);
                    let reply = book.submit(&command).expect("the disk takes it");
                    assert!(reply.account_errors.is_empty());
                }
            }
            Engine::Pages(book) => {
                let book = book.back();
                for some in ids.chunks(OPENING) {
                    let command = opening(book.book().memory().clock(), some);
                    let reply = book.submit(&command).expect("the disk takes it");
                    assert!(reply.account_errors.is_empty());
                }
            }
            Engine::Served(server) => {
                for some in ids.chunks(OPENING) {
                    server.ask(served::OPEN, some);
                }
            }
            Engine::TigerBeetle(client) => {
                for some in ids.chunks(OPENING) {
                    let accounts: Vec<tb::Account> = some
                        .iter()
                        .map(|id| tb::Account {
                            id: u128::from(*id),
                            ledger: 1,
                            code: 1,
                            ..Default::default()
                        })
                        .collect();
                    let done = wait(client.create_accounts(&accounts)).expect("an answer");
                    assert!(
                        done.iter()
                            .all(|r| r.status == tb::CreateAccountStatus::Created)
                    );
                }
            }
            Engine::Sqlite(db) => {
                let tx = db.transaction().expect("a transaction");
                {
                    let mut insert = tx
                        .prepare("insert into account values (?, 0, 0)")
                        .expect("sql");
                    for id in ids {
                        insert.execute([id.cast_signed()]).expect("a row");
                    }
                }
                tx.commit().expect("a commit");
            }
            Engine::Postgres(db) => {
                db.batch_execute(&format!(
                    "insert into account select i, 0, 0 from generate_series({}, {}) i",
                    ids[0],
                    ids[ids.len() - 1]
                ))
                .expect("sql");
                for alone in ["vacuum analyze account", "checkpoint"] {
                    db.batch_execute(alone).expect("sql");
                }
            }
        }
    }

    /// Posts one batch. When this returns the batch survives a power cut.
    pub fn post(&mut self, batch: &[Move]) {
        match self {
            Engine::Laicai(book) => {
                let book = book.back();
                let command = posting(book.book().clock(), batch);
                let reply = book.submit(&command).expect("the disk takes it");
                assert!(reply.transfer_errors.is_empty());
            }
            Engine::Pages(book) => {
                let book = book.back();
                let command = posting(book.book().memory().clock(), batch);
                let reply = book.submit(&command).expect("the disk takes it");
                assert!(reply.transfer_errors.is_empty());
            }
            Engine::Served(server) => {
                let words = batch
                    .iter()
                    .flat_map(|m| [m.id, m.debit, m.credit, m.cents]);
                let words: Vec<u64> = words.collect();
                server.ask(served::POST, &words);
            }
            Engine::TigerBeetle(client) => {
                let transfers: Vec<tb::Transfer> = batch
                    .iter()
                    .map(|m| tb::Transfer {
                        id: u128::from(m.id),
                        debit_account_id: u128::from(m.debit),
                        credit_account_id: u128::from(m.credit),
                        amount: u128::from(m.cents),
                        user_data_32: DATE,
                        ledger: 1,
                        code: 1,
                        ..Default::default()
                    })
                    .collect();
                let done = wait(client.create_transfers(&transfers)).expect("an answer");
                assert_eq!(done.len(), transfers.len());
                assert!(
                    done.iter()
                        .all(|r| r.status == tb::CreateTransferStatus::Created)
                );
            }
            Engine::Sqlite(db) => post_sqlite(db, batch).expect("sql"),
            Engine::Postgres(db) => post_postgres(db, batch).expect("sql"),
        }
    }

    /// Credits less debits of each account.
    pub fn balances(&mut self, ids: &[u64]) -> Vec<i128> {
        match self {
            Engine::Laicai(book) => book.balances(ids, DurableBook::book),
            Engine::Pages(book) => book.balances(ids, |book| book.book().memory()),
            Engine::Served(server) => server
                .ask(served::BALANCES, ids)
                .iter()
                .map(|cents| cents.cast_signed().into())
                .collect(),
            Engine::TigerBeetle(client) => ids
                .chunks(OPENING)
                .flat_map(|some| {
                    let wide: Vec<u128> = some.iter().map(|id| u128::from(*id)).collect();
                    wait(client.lookup_accounts(&wide)).expect("an answer")
                })
                .map(|a| a.credits_posted.cast_signed() - a.debits_posted.cast_signed())
                .collect(),
            Engine::Sqlite(db) => {
                let mut one = db
                    .prepare("select credits - debits from account where id = ?")
                    .expect("sql");
                ids.iter()
                    .map(|id| {
                        one.query_row([id.cast_signed()], |row| row.get::<_, i64>(0))
                            .expect("an account")
                            .into()
                    })
                    .collect()
            }
            Engine::Postgres(db) => {
                let one = db
                    .prepare("select credits - debits from account where id = $1")
                    .expect("sql");
                ids.iter()
                    .map(|id| {
                        let row = db
                            .query_one(&one, &[&id.cast_signed()])
                            .expect("an account");
                        i128::from(row.get::<_, i64>(0))
                    })
                    .collect()
            }
        }
    }
}

impl Engine {
    /// The last movements of an account, newest first: the identifier and
    /// the amount of each. `None` if the engine has no way but to read
    /// every transfer.
    pub fn statement(&mut self, id: u64) -> Option<Vec<(u64, u64)>> {
        let number = |wide: u128| u64::try_from(wide).expect("ours are small");
        let account = AccountId(id.into());
        let signed = id.cast_signed();
        Some(match self {
            Engine::Laicai(book) => book
                .back()
                .book()
                .postings_of(account)
                .take(LINES)
                .map(|p| (number(p.transfer.0), number(p.amount)))
                .collect(),
            Engine::Pages(book) => book
                .back()
                .book()
                .postings_of(account)
                .take(LINES)
                .map(|p| p.expect("the page reads"))
                .map(|p| (number(p.transfer.0), number(p.amount)))
                .collect(),
            Engine::Served(server) => server
                .ask(served::STATEMENT, &[id])
                .as_chunks()
                .0
                .iter()
                .map(|[id, cents]| (*id, *cents))
                .collect(),
            Engine::TigerBeetle(client) => {
                let flags = tb::AccountFilterFlags::Debits
                    | tb::AccountFilterFlags::Credits
                    | tb::AccountFilterFlags::Reversed;
                let filter = tb::AccountFilter {
                    account_id: id.into(),
                    limit: u32::try_from(LINES).expect("few"),
                    flags,
                    ..Default::default()
                };
                let found = wait(client.get_account_transfers(filter)).expect("an answer");
                let line = |t: &tb::Transfer| (number(t.id), number(t.amount));
                found.iter().map(line).collect()
            }
            Engine::Sqlite(db) => {
                if !is_indexed_sqlite(db) {
                    return None;
                }
                let mut lines = db.prepare_cached(&statement_sql("?1")).expect("sql");
                let line = |row: &rusqlite::Row<'_>| {
                    let (id, cents): (i64, i64) = (row.get(0)?, row.get(1)?);
                    Ok((id.cast_unsigned(), cents.cast_unsigned()))
                };
                let found = lines.query_map([signed], line).expect("sql");
                found.collect::<Result<_, _>>().expect("rows")
            }
            Engine::Postgres(db) => {
                static LINES_OF: std::sync::OnceLock<Option<postgres::Statement>> =
                    std::sync::OnceLock::new();
                let query = LINES_OF.get_or_init(|| {
                    let indexed = "select 1 from pg_indexes where indexname = 'transfer_debit'";
                    let indexed = db.query_opt(indexed, &[]).expect("sql").is_some();
                    indexed.then(|| db.prepare(&statement_sql("$1")).expect("sql"))
                });
                let found = db.query(query.as_ref()?, &[&signed]).expect("sql");
                let line = |row: &postgres::Row| {
                    let (id, cents): (i64, i64) = (row.get(0), row.get(1));
                    (id.cast_unsigned(), cents.cast_unsigned())
                };
                found.iter().map(line).collect()
            }
        })
    }
}

/// The last lines of either side, and of those the last.
fn statement_sql(account: &str) -> String {
    let side = |side: &str| {
        format!(
            "select * from (select id, cents from transfer where {side} = {account}
             order by id desc limit {LINES}) {side}s"
        )
    };
    let (debits, credits) = (side("debit"), side("credit"));
    format!("select id, cents from ({debits} union all {credits}) t order by id desc limit {LINES}")
}

fn is_indexed_sqlite(db: &rusqlite::Connection) -> bool {
    let count = "select count(*) from sqlite_master where name = 'transfer_debit'";
    let count: i64 = db.query_row(count, [], |row| row.get(0)).expect("sql");
    count == 1
}

fn opening(now: u64, ids: &[u64]) -> Command {
    let account = |id: &u64| {
        let id = AccountId(u128::from(*id));
        Account::new(id, CellId(1), ledger(), code::CASH)
    };
    Command::CreateAccounts {
        now,
        accounts: ids.iter().map(account).collect(),
    }
}

fn posting(now: u64, batch: &[Move]) -> Command {
    let transfer = |m: &Move| {
        Transfer::new(
            TransferId(u128::from(m.id)),
            AccountId(u128::from(m.debit)),
            AccountId(u128::from(m.credit)),
            u128::from(m.cents),
            ledger(),
            DATE,
        )
    };
    Command::CreateTransfers {
        now,
        transfers: batch.iter().map(transfer).collect(),
    }
}

fn held(book: &Book, ids: &[u64]) -> Vec<i128> {
    let account = |id: &u64| book.account(AccountId(u128::from(*id)));
    let balance = |id| account(id).expect("an account").credit_balance();
    ids.iter().map(balance).collect()
}

fn ledger() -> Ledger {
    Ledger::currency(Currency::EUR)
}

/// Runs a future to its end on this thread.
fn wait<F: Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(out) => return out,
            Poll::Pending => std::thread::park(),
        }
    }
}

/// What each account gains on either side over a batch, in account order.
/// An account that moves a hundred times in a batch is written once.
fn sums(batch: &[Move]) -> BTreeMap<i64, (i64, i64)> {
    let mut sums: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    for m in batch {
        sums.entry(m.debit.cast_signed()).or_default().0 += m.cents.cast_signed();
        sums.entry(m.credit.cast_signed()).or_default().1 += m.cents.cast_signed();
    }
    sums
}

fn sqlite(place: &str) -> rusqlite::Result<rusqlite::Connection> {
    let db = rusqlite::Connection::open(place)?;
    // `synchronous = full` in WAL mode syncs the log at every commit.
    db.execute_batch(
        "pragma journal_mode = wal; pragma synchronous = full;
         pragma cache_size = -4000000; pragma mmap_size = 0;
         create table if not exists account
           (id integer primary key, debits integer not null, credits integer not null);
         create table if not exists transfer
           (id integer primary key, debit integer not null, credit integer not null,
            cents integer not null, effective integer not null);",
    )?;
    Ok(db)
}

fn post_sqlite(db: &mut rusqlite::Connection, batch: &[Move]) -> rusqlite::Result<()> {
    let tx = db.transaction()?;
    {
        let mut insert = tx.prepare_cached("insert into transfer values (?, ?, ?, ?, ?)")?;
        for m in batch {
            insert.execute((
                m.id.cast_signed(),
                m.debit.cast_signed(),
                m.credit.cast_signed(),
                m.cents.cast_signed(),
                DATE,
            ))?;
        }
        let mut update = tx.prepare_cached(
            "update account set debits = debits + ?, credits = credits + ? where id = ?",
        )?;
        for (id, (debits, credits)) in sums(batch) {
            assert_eq!(update.execute((debits, credits, id))?, 1);
        }
    }
    tx.commit()
}

fn postgres(place: &str) -> postgres::Client {
    // After a kill the server recovers before it lets anyone in.
    let mut db = loop {
        match postgres::Client::connect(place, postgres::NoTls) {
            Ok(db) => break db,
            Err(_) => std::thread::sleep(Duration::from_millis(2)),
        }
    };
    // One round trip a batch: both statements in one function, plans kept.
    db.batch_execute(
        "create table if not exists account
           (id bigint primary key, debits bigint not null, credits bigint not null)
           with (fillfactor = 50);
         create table if not exists transfer
           (id bigint primary key, debit bigint not null, credit bigint not null,
            cents bigint not null, effective integer not null);
         create or replace function post(ids bigint[], debits_ bigint[], credits_ bigint[],
             cents_ bigint[], day integer, accounts bigint[], out_ bigint[], in_ bigint[])
           returns bigint language plpgsql as $$
           declare touched bigint;
           begin
             insert into transfer
               select i, d, c, a, day from unnest(ids, debits_, credits_, cents_) t(i, d, c, a);
             update account set debits = debits + o, credits = credits + n
               from unnest(accounts, out_, in_) s(i, o, n) where account.id = s.i;
             get diagnostics touched = row_count;
             return touched;
           end $$;",
    )
    .expect("sql");
    db
}

fn post_postgres(db: &mut postgres::Client, batch: &[Move]) -> Result<(), postgres::Error> {
    let column =
        |f: fn(&Move) -> u64| -> Vec<i64> { batch.iter().map(|m| f(m).cast_signed()).collect() };
    let sums = sums(batch);
    let accounts: Vec<i64> = sums.keys().copied().collect();
    let out: Vec<i64> = sums.values().map(|s| s.0).collect();
    let into: Vec<i64> = sums.values().map(|s| s.1).collect();
    let post = prepared(db)?;
    let touched: i64 = db
        .query_one(
            &post,
            &[
                &column(|m| m.id),
                &column(|m| m.debit),
                &column(|m| m.credit),
                &column(|m| m.cents),
                &DATE.cast_signed(),
                &accounts,
                &out,
                &into,
            ],
        )?
        .get(0);
    assert_eq!(touched, accounts.len() as i64);
    Ok(())
}

/// The statement, prepared the first time.
fn prepared(db: &mut postgres::Client) -> Result<postgres::Statement, postgres::Error> {
    static POST: std::sync::OnceLock<postgres::Statement> = std::sync::OnceLock::new();
    if let Some(post) = POST.get() {
        return Ok(post.clone());
    }
    let post = db.prepare("select post($1, $2, $3, $4, $5, $6, $7, $8)")?;
    Ok(POST.get_or_init(|| post).clone())
}
