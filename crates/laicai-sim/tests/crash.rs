//! The machine dies at every point there is, and every byte there is goes
//! bad. A restart must come back to a state somebody was told about, with
//! the books and the log telling one story, or refuse to start.

use laicai_book::{Command, Journal, MemStorage};
use laicai_core::Digest;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_seal::archive::{self, Frame};
use laicai_sim::fixture::{self, ADLER};
use laicai_wire::restart::{RestartError, Resumed, restart};
use laicai_wire::{Gateway, Keys};
use serde_json::{Value, json};

fn office() -> (Gateway, Vec<Command>) {
    let (world, setup) = fixture::office();
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    (Gateway::new(world, grant, Policy::shipped(), &keys), setup)
}

/// Both files as they stood after each flush, and the book with them.
#[derive(Clone)]
struct Flushed {
    journal: usize,
    archive: usize,
    book: Digest,
}

struct Disk {
    journal: Vec<u8>,
    archive: Vec<u8>,
    flushes: Vec<Flushed>,
}

fn flush(gateway: &mut Gateway, journal: &mut Journal<MemStorage>, disk: &mut Disk) {
    gateway.vouch();
    journal.append_all(&gateway.drain_commands()).unwrap();
    disk.archive.extend(gateway.take_archive());
    disk.journal.clone_from(&journal.storage().bytes);
    disk.flushes.push(Flushed {
        journal: disk.journal.len(),
        archive: disk.archive.len(),
        book: gateway.book().digest(),
    });
}

/// A short day: two bookings proposed, one approved, one declined, and
/// questions in between.
fn day() -> Disk {
    let (mut gateway, setup) = office();
    let up = restart(
        &mut gateway,
        &setup,
        Some(&[]),
        Some(MemStorage::default()),
        None,
        false,
    )
    .unwrap();
    let mut journal = up.journal.unwrap();
    let mut disk = Disk {
        journal: Vec::new(),
        archive: Vec::new(),
        flushes: Vec::new(),
    };
    flush(&mut gateway, &mut journal, &mut disk);
    let ben = Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    };
    let propose = |gateway: &mut Gateway, id: u64| {
        let fee = json!({ "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": "2026-06-02" });
        let args = json!({ "id": id, "reading": fee, "second_reading": fee });
        let said = gateway.call(Tool::ProposeBooking, &args).unwrap();
        assert_eq!(said["data"]["status"], "reserved");
    };
    let mut now = gateway.book().clock();
    let mut tick = |gateway: &mut Gateway| {
        now += 10;
        gateway.advance(now);
    };
    tick(&mut gateway);
    propose(&mut gateway, 7);
    flush(&mut gateway, &mut journal, &mut disk);
    tick(&mut gateway);
    gateway.decide(7, &ben, true, true).unwrap();
    // The server signs for a decision at once.
    gateway.archive();
    flush(&mut gateway, &mut journal, &mut disk);
    gateway.call(Tool::Nav, &json!({})).unwrap();
    flush(&mut gateway, &mut journal, &mut disk);
    // Three requests that share one flush.
    tick(&mut gateway);
    propose(&mut gateway, 8);
    gateway.call(Tool::Nav, &json!({})).unwrap();
    gateway.decide(8, &ben, true, false).unwrap();
    flush(&mut gateway, &mut journal, &mut disk);
    disk
}

fn come_back(
    archive: &[u8],
    journal: &[u8],
    adopt: bool,
) -> Result<(Gateway, Resumed<MemStorage>), RestartError> {
    let (mut gateway, setup) = office();
    let storage = MemStorage {
        bytes: journal.to_vec(),
    };
    let up = restart(
        &mut gateway,
        &setup,
        Some(archive),
        Some(storage),
        None,
        adopt,
    )?;
    Ok((gateway, up))
}

fn events(archive: &[u8]) -> Vec<Value> {
    archive::frames(archive)
        .filter_map(|frame| match frame.unwrap().1 {
            Frame::Entry { payload, .. } => serde_json::from_slice(payload).ok(),
            Frame::Head { .. } => None,
        })
        .filter(|entry: &Value| entry["event"].is_string())
        .collect()
}

/// Spreads `cases` over the cores: each is a whole restart.
fn each<T: Sync>(cases: &[T], check: impl Fn(&T) + Sync) {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    std::thread::scope(|scope| {
        for part in cases.chunks(cases.len().div_ceil(cores)) {
            scope.spawn(|| part.iter().for_each(&check));
        }
    });
}

#[test]
fn a_crash_at_any_byte_of_a_flush_comes_back_to_one_story() {
    let disk = day();
    let mut cases = Vec::new();
    for (n, pair) in disk.flushes.windows(2).enumerate() {
        let (before, after) = (&pair[0], &pair[1]);
        // The journal is written first, and synced; the log only then.
        cases.extend((before.journal..=after.journal).map(|j| (n, j, before.archive)));
        cases.extend((before.archive..=after.archive).map(|a| (n, after.journal, a)));
    }
    each(&cases, |&(n, j, a)| {
        let at = format!("flush {}: journal cut at {j}, log at {a}", n + 1);
        let (mut gateway, up) = come_back(&disk.archive[..a], &disk.journal[..j], false)
            .unwrap_or_else(|e| panic!("{at}: {e:?}"));
        let (before, after) = (&disk.flushes[n], &disk.flushes[n + 1]);
        let book = gateway.book().digest();
        assert!(book == before.book || book == after.book, "{at}");
        if a == after.archive {
            assert_eq!(book, after.book, "{at}: acknowledged, and lost");
        }

        // One story: a settled booking has its approval on the record.
        let log = [&disk.archive[..up.archive_len], &gateway.take_archive()].concat();
        let settled = gateway.book().postings().len() - office().0.book().postings().len();
        let approved = events(&log)
            .iter()
            .filter(|e| e["event"] == "decision" && e["decision"] == "posted")
            .count();
        let undone = events(&log).iter().any(|e| e["dropped"].as_u64() > Some(0));
        assert!(
            settled == approved || (settled < approved && undone),
            "{at}: {settled} settled, {approved} approved"
        );
        assert!(archive::audit(&log, &gateway.notary()).is_ok(), "{at}");
    });
}

#[test]
fn a_flipped_bit_in_either_file_stops_the_restart() {
    let disk = day();
    let cases: Vec<(bool, usize)> = (0..disk.journal.len())
        .map(|at| (true, at))
        .chain((0..disk.archive.len()).map(|at| (false, at)))
        .collect();
    each(&cases, |&(in_journal, at)| {
        let (mut journal, mut archive) = (disk.journal.clone(), disk.archive.clone());
        let file = if in_journal {
            &mut journal
        } else {
            &mut archive
        };
        file[at] ^= 1 << (at % 8);
        assert!(
            come_back(&archive, &journal, false).is_err(),
            "byte {at} of the {} was damaged and it started",
            if in_journal { "journal" } else { "log" }
        );
    });
}

#[test]
fn files_that_do_not_belong_together_do_not_start() {
    let disk = day();
    let (whole_log, whole_journal) = (&disk.archive[..], &disk.journal[..]);
    let early = &disk.flushes[1];
    // A journal restored from an older copy than the log.
    assert!(come_back(whole_log, &whole_journal[..early.journal], false).is_err());
    // A log restored from an older copy than the journal.
    assert!(come_back(&whole_log[..disk.flushes[0].archive], whole_journal, false).is_err());
    // A log that is gone.
    assert!(come_back(&[], whole_journal, false).is_err());
    // A journal that is gone, and one nobody mentioned.
    assert!(come_back(whole_log, &[], false).is_err());
    let (mut gateway, setup) = office();
    assert!(
        restart::<MemStorage>(&mut gateway, &setup, Some(whole_log), None, None, false).is_err()
    );
}

#[test]
fn an_operator_can_take_the_journal_as_it_is_and_the_log_says_so() {
    let disk = day();
    let (mut gateway, up) = come_back(&[], &disk.journal, true).unwrap();
    assert_eq!(up.dropped, 0);
    assert_eq!(gateway.book().digest(), disk.flushes[4].book);
    let log = gateway.take_archive();
    assert!(events(&log).iter().any(|e| e["adopted"] == true));
    // From then on the two agree, and nobody has to insist again.
    let journal = &up.journal.unwrap().storage().bytes.clone();
    assert!(come_back(&log, journal, false).is_ok());
}

#[test]
fn a_restart_that_finds_nothing_amiss_writes_nothing() {
    let disk = day();
    let (mut gateway, up) = come_back(&disk.archive, &disk.journal, false).unwrap();
    assert_eq!((up.dropped, up.archive_len), (0, disk.archive.len()));
    assert_eq!(gateway.take_archive(), Vec::<u8>::new());
    assert_eq!(gateway.book().digest(), disk.flushes[4].book);
}

/// The log is signed after a decision and again after what it says about the
/// journal. A crash between the two takes the decision off the books, and a
/// person decides again. The log says why there are two.
#[test]
fn what_a_crash_took_off_the_books_can_be_decided_again() {
    let disk = day();
    let ben = Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    };
    let ends = archive::frames(&disk.archive).map(|frame| frame.unwrap().0);
    let ends: Vec<usize> = ends.chain([disk.archive.len()]).collect();
    let mut again = 0;
    for end in ends {
        // The journal was ahead of the log by at most one flush.
        let written = disk.flushes.iter().find(|f| f.archive >= end).unwrap();
        let journal = &disk.journal[..written.journal];
        for failed_starts in [0, 1] {
            // A start that ends before it could write to the log: an option
            // was mistyped, say. By then it had cut the journal.
            let mut journal = journal.to_vec();
            for _ in 0..failed_starts {
                let (_, up) = come_back(&disk.archive[..end], &journal, false).unwrap();
                journal = up.journal.unwrap().storage().bytes.clone();
            }
            let (mut gateway, up) = come_back(&disk.archive[..end], &journal, false).unwrap();
            let mut log = disk.archive[..up.archive_len].to_vec();
            for id in [7, 8] {
                let decided = |event: &Value| {
                    event["event"] == "decision"
                        && event["reservation"] == id
                        && event["decision"] != "denied"
                };
                let before = events(&log).iter().any(decided);
                again += usize::from(gateway.decide(id, &ben, true, true).is_ok() && before);
            }
            gateway.call(Tool::Nav, &json!({})).unwrap();
            gateway.vouch();
            log.extend(gateway.take_archive());
            laicai_wire::trail::entries_agree(&log)
                .unwrap_or_else(|why| panic!("cut at {end}, {failed_starts} failed starts: {why}"));
        }
    }
    assert!(again > 0, "no cut came between a decision and the journal");
}
