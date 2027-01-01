//! History on the disk beside the journal and the log: which of it counts,
//! and that the books are the same whether it does or not.

use std::sync::Arc;

use laicai_book::store::Sizes;
use laicai_book::store::disk::{MemDisk, MemFiles};
use laicai_book::{Command, Journal, MemStorage};
use laicai_core::Digest;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_seal::archive::{self, Frame};
use laicai_sim::fixture::{self, ADLER};
use laicai_wire::past::statement;
use laicai_wire::restart::{History, Rebuilt, RestartError, Resumed, restart};
use laicai_wire::{Gateway, Keys, World, office};
use serde_json::{Value, json};

struct Office {
    gateway: Gateway,
    journal: Journal<MemStorage>,
    log: Vec<u8>,
    history: MemDisk,
}

fn start(
    log: &[u8],
    journal: &[u8],
    history: MemFiles,
    adopt: bool,
) -> Result<(Office, Resumed<MemStorage>), RestartError> {
    start_sized(2, log, journal, history, adopt)
}

fn start_sized(
    stretch: usize,
    log: &[u8],
    journal: &[u8],
    history: MemFiles,
    adopt: bool,
) -> Result<(Office, Resumed<MemStorage>), RestartError> {
    start_as(fixture::office(), stretch, log, journal, history, adopt)
}

fn start_as(
    (world, setup): (World, Vec<Command>),
    stretch: usize,
    log: &[u8],
    journal: &[u8],
    history: MemFiles,
    adopt: bool,
) -> Result<(Office, Resumed<MemStorage>), RestartError> {
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    let mut gateway = Gateway::new(world, grant, Policy::shipped(), &keys);
    let history = MemDisk::from(history);
    let storage = MemStorage {
        bytes: journal.to_vec(),
    };
    let mut up = restart(
        &mut gateway,
        &setup,
        Some(log),
        Some(storage),
        Some(History {
            disk: Arc::new(history.clone()),
            sizes: Sizes {
                stretch,
                fanout: 2,
                cache: 8,
                threads: false,
            },
        }),
        adopt,
    )?;
    let log = [&log[..up.archive_len], &gateway.take_archive()].concat();
    let office = Office {
        gateway,
        journal: up.journal.take().unwrap(),
        log,
        history,
    };
    Ok((office, up))
}

impl Office {
    /// Books one fee of `cents`, in three flushes.
    fn book(&mut self, id: u64, cents: u64) {
        self.propose(id, cents);
        self.approve(id);
    }

    fn propose(&mut self, id: u64, cents: u64) {
        let now = self.gateway.book().clock() + 10;
        self.gateway.advance(now);
        let amount = format!("{}.{:02}", cents / 100, cents % 100);
        let fee = json!({ "kind": "fee", "currency": "EUR", "amount": amount, "effective": "2026-06-02" });
        let args = json!({ "id": id, "reading": fee, "second_reading": fee });
        let said = self.gateway.call(Tool::ProposeBooking, &args).unwrap();
        assert_eq!(said["data"]["status"], "reserved", "{said}");
        self.flush();
    }

    fn approve(&mut self, id: u64) {
        let ben = Actor::Human {
            id: "ben".into(),
            cells: vec![ADLER],
        };
        self.gateway.decide(id, &ben, true, true).unwrap();
        self.flush();
        self.flush();
    }

    fn flush(&mut self) {
        self.gateway.vouch();
        let commands: Vec<Command> = self.gateway.drain_commands();
        self.journal.append_all(&commands).unwrap();
        self.log.extend(self.gateway.take_archive());
        self.gateway.settle(self.journal.mark()).unwrap();
        // What a restart would begin at is always on the record already.
        if let Some(checkpoint) = self.gateway.books().published() {
            assert!(named(&self.log).contains(&checkpoint.to_hex()));
        }
    }

    fn digest(&self) -> Digest {
        self.gateway.books().digest().unwrap()
    }

    fn journal(&self) -> &[u8] {
        &self.journal.storage().bytes
    }

    fn files(&self) -> MemFiles {
        self.history.files().clone()
    }
}

/// Every checkpoint the log names, oldest first.
fn named(log: &[u8]) -> Vec<String> {
    archive::frames(log)
        .filter_map(|frame| match frame.unwrap().1 {
            Frame::Entry { payload, .. } => serde_json::from_slice::<Value>(payload).ok(),
            Frame::Head { .. } => None,
        })
        .filter_map(|event| Some(event["history"].as_str()?.to_owned()))
        .collect()
}

/// Twelve fees booked, the first of `cents`.
fn day(cents: u64) -> Office {
    let (mut office, _) = start(&[], &[], MemFiles::default(), false).unwrap();
    for n in 0..12 {
        office.book(7 + n, cents + n);
    }
    office
}

#[test]
fn a_restart_begins_at_the_last_checkpoint_the_log_names() {
    let office = day(1_000);
    let (again, up) = start(&office.log, office.journal(), office.files(), false).unwrap();
    assert!(up.rebuilt.is_none());
    let all = office.journal.position().commands;
    assert!(up.begun.position.commands > all / 2, "{:?}", up.begun);
    assert_eq!(again.digest(), office.digest());
    assert_eq!(again.log, office.log, "nothing was amiss");
}

/// The log says of itself what it came to, so that a restart need not check
/// every signature it ever made. It may not miss anything for that.
#[test]
fn a_long_log_records_its_own_digest_and_still_shows_any_damage() {
    let mut office = day(1_000);
    for _ in 0..1100 {
        office.gateway.call(Tool::Nav, &json!({})).unwrap();
        office.flush();
    }
    let sums = |log: &[u8]| {
        archive::frames(log)
            .filter_map(|frame| match frame.unwrap() {
                (at, Frame::Entry { payload, .. }) => Some((at, payload)),
                (_, Frame::Head { .. }) => None,
            })
            .filter_map(|(at, payload)| {
                let event: Value = serde_json::from_slice(payload).ok()?;
                let sum = event.get("log")?;
                let digest = sum["digest"].as_str()?.to_owned();
                Some((at, sum["bytes"].as_u64()?, digest))
            })
            .collect::<Vec<_>>()
    };
    let recorded = sums(&office.log);
    assert_eq!(recorded.len(), 1);
    let (at, bytes, digest) = &recorded[0];
    assert_eq!(*bytes, *at as u64);
    assert_eq!(archive::signed_prefix(&office.log[..*at]), *at);
    let mut written = archive::Written::default();
    written.add(&office.log[..*at]);
    assert_eq!(written.so_far().digest.to_hex(), *digest);

    // The digest goes on over a restart where it left off.
    let (mut again, _) = start(&office.log, office.journal(), office.files(), false).unwrap();
    assert_eq!(again.log, office.log);
    // From here on as a server answers, which leaves the signing to the
    // flush.
    let nav = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "nav", "arguments": {} } });
    for _ in 0..1100 {
        assert!(again.gateway.reply(&nav).is_some());
        again.flush();
    }
    let recorded = sums(&again.log);
    assert_eq!(recorded.len(), 2);
    // Here it stands in the middle of a flush, behind a head and the entry
    // that says so.
    let (at, bytes, digest) = &recorded[1];
    let summed = usize::try_from(*bytes).unwrap();
    assert_eq!(archive::signed_prefix(&again.log[..summed]), summed);
    let (key, more) = archive::more();
    let mut between = Vec::new();
    archive::write_entry(&mut between, &key, more);
    assert_eq!(again.log[summed..*at], between);
    let mut written = archive::Written::default();
    written.add(&again.log[..summed]);
    assert_eq!(written.so_far().digest.to_hex(), *digest);

    for at in (0..again.log.len()).step_by(again.log.len() / 40) {
        let mut damaged = again.log.clone();
        damaged[at] ^= 4;
        let up = start(&damaged, again.journal(), again.files(), false);
        assert!(matches!(up, Err(RestartError::Log(_))), "byte {at}");
    }
}

#[test]
fn history_nobody_vouched_for_is_built_again_from_the_journal() {
    let (office, other) = (day(1_000), day(2_000));
    assert_ne!(office.digest(), other.digest());
    // Sound in itself, of the same office, and not what these books say.
    let (mut again, up) = start(&office.log, office.journal(), other.files(), false).unwrap();
    assert_eq!(up.rebuilt, Some(Rebuilt::Unnamed));
    assert_eq!(again.digest(), office.digest());
    // What was built instead is on the record, and good for the next time.
    again.book(50, 100);
    let (last, up) = start(&again.log, again.journal(), again.files(), false).unwrap();
    assert!(up.rebuilt.is_none());
    assert_eq!(last.digest(), again.digest());
}

#[test]
fn history_that_is_gone_is_built_again_and_the_log_names_it() {
    let office = day(1_000);
    // In other pieces than before, so it is not the one the log knows.
    let (again, up) =
        start_sized(3, &office.log, office.journal(), MemFiles::default(), false).unwrap();
    assert!(up.rebuilt.is_none(), "there was none to do again");
    assert_eq!(again.digest(), office.digest());
    let checkpoint = again.gateway.books().published().unwrap();
    assert!(named(&again.log).ends_with(&[checkpoint.to_hex()]));
}

#[test]
fn a_journal_taken_as_it_is_brings_its_own_history() {
    let (office, other) = (day(1_000), day(2_000));
    // Restored from a copy: other books, and the history of these.
    let (again, up) = start(&office.log, other.journal(), office.files(), true).unwrap();
    assert_eq!(up.rebuilt, Some(Rebuilt::Unnamed));
    assert_eq!(again.digest(), other.digest());
    let (last, _) = start(&again.log, again.journal(), again.files(), false).unwrap();
    assert_eq!(last.digest(), other.digest());
}

#[test]
fn what_the_log_named_before_a_journal_was_adopted_no_longer_counts() {
    let (office, other) = (day(1_000), day(2_000));
    // Adopted while no history was kept, so nothing new was named.
    let (adopted, _) = start_sized(
        1 << 20,
        &office.log,
        other.journal(),
        MemFiles::default(),
        true,
    )
    .unwrap();
    // The history of the books before is still lying there.
    let (again, up) = start(&adopted.log, adopted.journal(), office.files(), false).unwrap();
    assert_eq!(up.rebuilt, Some(Rebuilt::Unnamed));
    assert_eq!(again.digest(), other.digest());
}

#[test]
fn a_journal_cut_short_does_not_start_for_having_a_history() {
    let office = day(1_000);
    let short = &office.journal()[..office.journal().len() / 4];
    assert!(start(&office.log, short, office.files(), false).is_err());
    // Nor one that ends with it, short of what the log says was there.
    let (_, up) = start(&office.log, office.journal(), office.files(), false).unwrap();
    let end = usize::try_from(up.begun.offset).unwrap();
    assert!(end < office.journal().len());
    let short = &office.journal()[..end];
    assert!(start(&office.log, short, office.files(), false).is_err());
}

#[test]
fn a_checkpoint_the_log_has_not_named_does_not_count() {
    let mut office = day(1_000);
    let before = office.gateway.books().published();
    // The host moves history on, over and over, and never writes the log.
    for n in 0..60 {
        let now = office.gateway.book().clock() + 10;
        office.gateway.advance(now + n);
        office
            .journal
            .append_all(&office.gateway.drain_commands())
            .unwrap();
        office.gateway.settle(office.journal.mark()).unwrap();
    }
    assert!(office.gateway.books().unpublished().is_some());
    assert_eq!(office.gateway.books().published(), before);
}

#[test]
fn an_agent_is_told_the_same_from_the_disk_as_from_memory() {
    let office = day(1_000);
    let (mut paged, _) = start(&office.log, office.journal(), office.files(), false).unwrap();
    let in_memory = paged.gateway.book().postings().len();
    let (mut plain, _) = start_sized(
        1 << 20,
        &office.log,
        office.journal(),
        MemFiles::default(),
        false,
    )
    .unwrap();
    let ask = |office: &mut Office| {
        let said = office
            .gateway
            .call(Tool::Transactions, &json!({ "limit": 200 }));
        said.unwrap()["data"].clone()
    };
    let told = ask(&mut paged);
    assert_eq!(told, ask(&mut plain));
    let rows = told["transactions"].as_array().unwrap().len();
    assert!(
        in_memory < rows,
        "{rows} rows, {in_memory} of them in memory"
    );
}

/// The example office, with whatever `change` does to its clients.
fn example(change: impl FnOnce(&mut Vec<Value>)) -> (World, Vec<Command>) {
    let file = include_str!("../../../examples/office.json");
    let mut file: Value = serde_json::from_str(file).unwrap();
    change(file["clients"].as_array_mut().unwrap());
    office::load(&file.to_string()).unwrap()
}

#[test]
fn an_office_that_has_changed_is_held_to_the_openings_in_its_history() {
    let new =
        json!({ "cell": 77, "name": "Haushalt Neu", "base": "EUR", "cash": { "EUR": "5.00" } });
    let same = || example(|_| ());
    let grown = || example(|clients| clients.insert(0, new.clone()));
    let begin =
        |office, from: &Office| start_as(office, 2, &from.log, from.journal(), from.files(), false);

    let (mut first, _) = start_as(same(), 2, &[], &[], MemFiles::default(), false).unwrap();
    for n in 0..12 {
        first.book(7 + n, 1_000 + n);
    }
    first.propose(40, 500);
    let known = first.gateway.book().clock();
    let told = statement(first.gateway.books(), ADLER, u32::MAX, known).unwrap();

    // Unchanged, it opens nothing again.
    let (again, up) = begin(same(), &first).unwrap();
    assert!(up.begun.position.commands > same().1.len() as u64);
    assert_eq!(again.journal(), first.journal());
    assert_eq!(again.digest(), first.digest());

    // A client added is opened behind what is there, once.
    let (mut second, up) = begin(grown(), &again).unwrap();
    assert!(up.begun.position.commands > 0);
    assert!(second.journal().starts_with(again.journal()));
    assert!(second.journal().len() > again.journal().len());
    let all = statement(
        second.gateway.books(),
        laicai_core::CellId(77),
        u32::MAX,
        u64::MAX,
    );
    assert_eq!(all.unwrap()[0].now, 500);
    second.flush();
    let (mut third, up) = begin(grown(), &second).unwrap();
    assert!(up.begun.position.commands > 0);
    assert_eq!(third.journal(), second.journal());
    assert_eq!(third.digest(), second.digest());

    // What was waiting still waits, with its reasons, and history on the
    // disk says what it said.
    assert_eq!(third.gateway.waiting(ADLER), first.gateway.waiting(ADLER));
    let after = statement(third.gateway.books(), ADLER, u32::MAX, known).unwrap();
    assert_eq!(after, told);
    third.approve(40);

    // A client who opens otherwise, or is gone, is another office.
    let gone = example(|clients| drop(clients.remove(1)));
    let other = example(|clients| clients[0]["cash"]["EUR"] = json!("1.00"));
    for office in [gone, other] {
        let Err(RestartError::OtherBooks(why)) = begin(office, &first) else {
            panic!("it started");
        };
        assert!(why.contains("move its directory away"), "{why}");
    }
}

#[test]
fn a_proposal_gives_way_as_well_when_the_start_is_at_a_checkpoint() {
    let paid = json!({ "date": "2026-06-03", "paid": "100000.00" });
    let grown = || {
        example(|clients| {
            let lines = clients[0]["transactions"].as_array_mut().unwrap();
            lines.push(paid.clone());
        })
    };
    let begin = |from: &Office| {
        let (office, up) =
            start_as(grown(), 2, &from.log, from.journal(), from.files(), false).unwrap();
        assert!(up.begun.position.commands > 0);
        office
    };
    let gave_way = |office: &Office| {
        let log = String::from_utf8_lossy(&office.log).into_owned();
        log.matches(r#""event":"gave way""#).count()
    };

    let (mut first, _) =
        start_as(example(|_| ()), 2, &[], &[], MemFiles::default(), false).unwrap();
    for n in 0..12 {
        first.book(7 + n, 1_000 + n);
    }
    first.propose(40, 500);
    first.propose(41, 20_000_000);

    let mut second = begin(&first);
    assert_eq!(second.gateway.reserved(), [40]);
    assert_eq!(gave_way(&second), 1);
    second.flush();

    // It stays gone, is not let go twice, and its money is free.
    let mut third = begin(&second);
    assert_eq!(third.gateway.reserved(), [40]);
    assert_eq!(gave_way(&third), 1);
    assert_eq!(third.digest(), second.digest());
    assert_eq!(third.journal(), second.journal());
    third.propose(42, 14_000_000);
    third.approve(40);

    // Cut short before the log had it, the start is made again.
    let (again, up) = start_as(
        grown(),
        2,
        &first.log,
        second.journal(),
        first.files(),
        false,
    )
    .unwrap();
    assert!(up.dropped > 0);
    assert_eq!(again.gateway.reserved(), [40]);
    assert_eq!(gave_way(&again), 1);
    assert_eq!(again.digest(), second.digest());
}

/// What is booked leaves the memory for the disk, and is booked all the
/// same.
#[test]
fn a_movement_booked_long_ago_is_not_booked_again() {
    let three_banks = include_str!("../../../examples/three-banks.json");
    let movements = include_str!("../../../examples/inbox/nordsee-20261223-movements.fin");
    let loaded = office::load(three_banks).unwrap();
    let (mut o, _) = start_as(loaded, 2, &[], &[], MemFiles::default(), false).unwrap();
    o.gateway.receive(movements).unwrap();
    let listed = o
        .gateway
        .call(Tool::Transactions, &json!({ "limit": 1 }))
        .unwrap();
    let file = &listed["data"]["documents"][0]["document"];
    let plan = |id: u64| {
        json!({
            "steps": [
                { "name": "file", "tool": "read_document",
                  "arguments": { "document": file, "movement": 1 } },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id, "custodian": 2,
                    "reading": { "$from": "file", "at": "/reading" },
                    "evidence": { "$from": "file", "at": "/evidence" },
                } },
            ],
            "return": ["booking"],
        })
    };
    let propose = |o: &mut Office, id: u64| {
        let said = o.gateway.call(Tool::RunPlan, &plan(id)).unwrap();
        o.flush();
        said["data"]["results"][0]["data"].clone()
    };
    assert_eq!(propose(&mut o, 1)["status"], "reserved");
    o.approve(1);
    let first = laicai_core::TransferId((u128::from(ADLER.0) << 80) | (1 << 16) | 1);
    for id in 2..40 {
        let fee = json!({ "kind": "fee", "currency": "EUR", "amount": format!("{id}.00"),
            "effective": "2026-12-23" });
        let args = json!({ "id": id, "custodian": 2, "reading": fee });
        let said = o.gateway.call(Tool::ProposeBooking, &args).unwrap();
        assert_eq!(said["data"]["status"], "reserved", "{said}");
        o.approve(id);
    }
    assert!(o.gateway.book().pending_state(first).is_none());
    let again = propose(&mut o, 40);
    assert_eq!(again["status"], "refused", "{again}");
}

#[test]
fn what_was_booked_long_ago_is_shown_and_a_book_that_cannot_be_read_says_so() {
    let (mut o, _) = start(&[], &[], MemFiles::default(), false).unwrap();
    o.book(1, 5_00);
    for id in 2..40 {
        o.book(id, 600 + id);
    }
    let first = laicai_core::TransferId((u128::from(ADLER.0) << 80) | (1 << 16) | 1);
    assert!(o.gateway.book().pending_state(first).is_none());
    o.propose(40, 5_00);
    let before = |o: &mut Office| {
        let shown = o.gateway.show(ADLER, "ben");
        shown[0]["completes"]["booked_before"].clone()
    };
    // With the disk gone nobody is told that there is nothing.
    let files = std::mem::take(&mut *o.history.files());
    let found = before(&mut o);
    assert_eq!(found["all_bookings_read"], false, "{found}");
    *o.history.files() = files;
    let found = before(&mut o);
    assert_eq!(found["all_bookings_read"], true, "{found}");
    assert_eq!(found["bookings"][0]["reservation"], 1, "{found}");
}
