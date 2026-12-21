//! How fast does the book apply transfers? Measured on batches of 8,190
//! transfers, TigerBeetle's batch size, so the numbers are comparable in kind
//! (not in absolute value: TigerBeetle also replicates and writes to disk).

use criterion::{BatchSize, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use laicai_book::{
    Account, Book, Command, DurableBook, FileStorage, Journal, Ledger, MemStorage, Transfer, code,
};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const BATCH: usize = 8_190;
const ACCOUNTS: u128 = 10_000;
/// Transfers in the journal a restart is timed on.
const REPLAYED: u64 = 1_000_000;

fn funded_book() -> Book {
    let ledger = Ledger::currency(Currency::EUR);
    let mut book = Book::new();
    let accounts = (1..=ACCOUNTS)
        .map(|i| Account::new(AccountId(i), CellId(1), ledger, code::CASH))
        .collect();
    book.execute(&Command::CreateAccounts { now: 1, accounts });
    book
}

fn batch(offset: u128, pending: bool) -> Vec<Transfer> {
    sized(offset, BATCH, pending)
}

fn sized(offset: u128, size: usize, pending: bool) -> Vec<Transfer> {
    let ledger = Ledger::currency(Currency::EUR);
    (0..size as u128)
        .map(|i| {
            let n = offset + i;
            let t = Transfer::new(
                TransferId(n + 1),
                AccountId(n % ACCOUNTS + 1),
                AccountId((n * 7 + 3) % ACCOUNTS + 1),
                1 + n % 997,
                ledger,
                20_261_220,
            );
            if pending { t.pending(0) } else { t }
        })
        .filter(|t| t.debit != t.credit)
        .collect()
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("book");
    group.throughput(Throughput::Elements(BATCH as u64));
    for (name, pending) in [("posted", false), ("pending", true)] {
        group.bench_function(name, |b| {
            b.iter_batched(
                || (funded_book(), batch(0, pending)),
                |(mut book, transfers)| {
                    let now = book.clock();
                    let reply = book.execute(&Command::CreateTransfers { now, transfers });
                    // Handed back so that tearing down ten thousand
                    // accounts is not counted as part of the transfer.
                    (book, reply)
                },
                BatchSize::LargeInput,
            );
        });
    }
    group.finish();

    // The same work in smaller batches: what batching buys.
    let mut group = c.benchmark_group("book_batch");
    for size in [1usize, 10, 100, 1_000, BATCH] {
        group.throughput(Throughput::Elements(size as u64));
        group.bench_function(BenchmarkId::from_parameter(size), |b| {
            b.iter_batched(
                || (funded_book(), sized(0, size, false)),
                |(mut book, transfers)| {
                    let now = book.clock();
                    let reply = book.execute(&Command::CreateTransfers { now, transfers });
                    // Handed back so that tearing down ten thousand
                    // accounts is not counted as part of the transfer.
                    (book, reply)
                },
                BatchSize::LargeInput,
            );
        });
    }
    group.finish();

    // And with the journal on a real disk: encode, append, flush to the
    // platter (`F_FULLFSYNC` on macOS, `fdatasync` on Linux), then apply.
    // This is the number that matters if the power can fail.
    let mut group = c.benchmark_group("book_durable");
    group.sample_size(20);
    let path = std::env::temp_dir().join(format!("laicai-bench-{}.journal", std::process::id()));
    for size in [1usize, 100, BATCH] {
        group.throughput(Throughput::Elements(size as u64));
        group.bench_function(BenchmarkId::from_parameter(size), |b| {
            let _ = std::fs::remove_file(&path);
            let storage = FileStorage::open(&path).expect("temp file");
            let (mut journal, _) = Journal::open(storage).expect("empty journal");
            let mut book = funded_book();
            let mut offset = 0u128;
            b.iter(|| {
                let command = Command::CreateTransfers {
                    now: book.clock(),
                    transfers: sized(offset, size, false),
                };
                offset += size as u128;
                journal.append(&command).expect("disk");
                book.execute(&command)
            });
        });
    }
    let _ = std::fs::remove_file(&path);
    group.finish();

    // Coming back up: read a journal, check every frame's checksum,
    // decode it and apply it to an empty book. This is the whole cost of
    // a restart, and the reason there is no snapshot format yet.
    let mut group = c.benchmark_group("book_replay");
    group.sample_size(20);
    let commands: Vec<Command> = std::iter::once(Command::CreateAccounts {
        now: 1,
        accounts: funded_book().accounts().cloned().collect(),
    })
    .chain((0..REPLAYED / 100).map(|i| Command::CreateTransfers {
        now: 20_000 + i * 100,
        transfers: sized(u128::from(i) * 100, 100, false),
    }))
    .collect();
    let mut journal = Journal::open(MemStorage::default()).expect("empty").0;
    journal.append_all(&commands).expect("memory");
    let written = journal.storage().clone();
    group.throughput(Throughput::Elements(REPLAYED));
    group.bench_function(BenchmarkId::from_parameter(REPLAYED), |b| {
        b.iter_batched(
            || written.clone(),
            |storage| DurableBook::open(storage).expect("intact"),
            BatchSize::LargeInput,
        );
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
