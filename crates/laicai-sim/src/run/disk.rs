//! Damage to the disk, and starting again after it.

use std::collections::BTreeSet;
use std::sync::Arc;

use laicai_book::store::disk::{MemDisk, MemFiles};
use laicai_book::{Command, Journal, MemStorage};
use laicai_core::Digest;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_gate::Config;
use laicai_seal::archive;
use laicai_wire::Gateway;
use laicai_wire::restart::{History, restart};
use serde_json::json;

use super::{KEYS, SIZES, Sim, office};
use crate::fixture::{ADLER, BRANDT};

/// What one flush left: the length of each file, and the book they are of.
#[derive(Clone)]
pub(super) struct Flushed {
    pub(super) journal: usize,
    pub(super) log: usize,
    pub(super) book: Digest,
}

impl Sim {
    /// Time leaps past every reservation's deadline. Whatever is still open
    /// must lapse, and a lapsed reservation must never post.
    pub(super) fn leap(&mut self) {
        let now = self.gateway.book().clock() + Config::default().reservation_timeout + 1;
        let open = self.gateway.reserved();
        if let Err(e) = self.gateway.execute(Command::Expire { now }) {
            self.violation(format!("history failed on a good disk: {e}"));
        }
        let ben = Actor::Human {
            id: "ben".into(),
            cells: vec![ADLER],
        };
        // Whoever asks: a call that takes two may have ben's word already.
        let clara = Actor::Human {
            id: "clara".into(),
            cells: vec![ADLER],
        };
        for id in open {
            if self.gateway.decide(id, &ben, true, true).is_ok()
                || self.gateway.decide(id, &clara, true, true).is_ok()
            {
                self.violation(format!("reservation {id} posted after it lapsed"));
            }
        }
    }

    /// The disk goes wrong, on a copy, and the office starts again from it.
    /// If the machine died in the last flush, the book must be as before or
    /// after it; if a bit flipped, the restart must refuse. The history may
    /// be gone or old, and that must change nothing.
    pub(super) fn damage_disk(&mut self) {
        self.out.faults += 1;
        let mut journal = self.journal.storage().bytes.clone();
        let mut log = self.gateway.archive().to_vec();
        let mut history = self.history.files();
        // A bit in the journal, and one in the history.
        let (mut in_journal, mut in_history) = (None, false);
        let crashed = self.rng.chance(50);
        if crashed {
            // The journal is written first, the log only once it is safe,
            // and the history moves when both are.
            history = self.past.clone();
            if self.meanwhile && self.rng.chance(50) {
                // It had moved a little before the other two were written.
                history = self.history.photo().after_crash(self.rng.chance(50));
            }
            match self.rng.below(5) {
                0 => {
                    if self.rng.chance(50) {
                        journal.truncate(self.within(self.flushed.journal, journal.len()));
                    } else {
                        self.lose_sectors(&mut journal);
                    }
                    log.truncate(self.flushed.log);
                }
                1 => log.truncate(self.within(self.flushed.log, log.len())),
                2 => history = self.history.photo().after_crash(self.rng.chance(50)),
                3 => history = MemFiles::default(),
                _ => history = self.older.clone(),
            }
        } else {
            // A stretch of nothing but new accounts leaves a run without rows.
            let mut files: Vec<_> = history.files.values_mut().collect();
            files.retain(|bytes| !bytes.is_empty());
            let which = self.rng.below(4);
            in_history = which > 1 && !files.is_empty();
            let file = if in_history {
                let nth = usize::try_from(self.rng.below(files.len() as u64)).unwrap_or(0);
                files.swap_remove(nth)
            } else if which == 1 {
                &mut log
            } else {
                &mut journal
            };
            let at = usize::try_from(self.rng.below(file.len() as u64)).unwrap_or(0);
            file[at] ^= 1 << self.rng.below(8);
            in_journal = (!in_history && which != 1).then_some(at as u64);
        }
        let (world, setup) = office();
        let nobody = Grant::new("", ADLER, &[], 0, 0);
        let mut again = Gateway::new(world, nobody, Policy::shipped(), &KEYS);
        let storage = MemStorage { bytes: journal };
        let history = Some(History {
            disk: Arc::new(MemDisk::from(history)),
            sizes: SIZES,
        });
        let up = restart(
            &mut again,
            &setup,
            Some(&log),
            Some(storage),
            history,
            false,
        );
        // Damage to a page shows when the page is read, and this reads all.
        let up = up.and_then(|up| Ok((up.begun, again.books().digest()?)));
        match up {
            // A page that nothing refers to any more may say what it likes.
            Ok((_, book)) if in_history && book == self.pending.book => {}
            // The history stands in for the journal it was made from.
            Ok((begun, book))
                if in_journal.is_some_and(|at| at < begun.offset) && book == self.pending.book => {}
            Ok(_) if !crashed => self.violation("it started on a damaged file"),
            Err(e) if crashed => self.violation(format!("it did not survive a crash: {e}")),
            Ok((_, book)) => {
                if book != self.flushed.book && book != self.pending.book {
                    self.violation("a crash brought back a book that never was");
                }
                // The log is written after the journal and vouches for it,
                // so whatever the book still holds, the log can explain.
                for cell in [ADLER, BRANDT] {
                    for waiting in again.waiting(cell) {
                        if waiting["reading"].is_null() {
                            self.violation(format!("a crash orphaned {waiting}"));
                        }
                    }
                }
            }
            Err(_) => {}
        }
    }

    /// Leaves any of the sectors of the last flush and zeros for the others,
    /// as a crash does while writing into space zeroed beforehand.
    fn lose_sectors(&mut self, journal: &mut Vec<u8>) {
        let mut from = self.flushed.journal;
        while from < journal.len() {
            let end = journal.len().min((from / 512 + 1) * 512);
            if self.rng.chance(50) {
                journal[from..end].fill(0);
            }
            from = end;
        }
        journal.resize(self.within(from, from + 2000), 0);
    }

    /// Every command the journal holds.
    pub(super) fn recorded(&self) -> Vec<Command> {
        let disk = self.journal.storage().clone();
        let (_, found) = Journal::open(disk).expect("nothing has damaged the original");
        found.commands
    }

    /// One flush: the commands, and then the log with its word on them.
    pub(super) fn journal_commands(&mut self) {
        self.flushed = self.pending.clone();
        self.gateway.vouch();
        let commands = self.gateway.drain_commands();
        for command in &commands {
            self.plain.execute(command);
        }
        if self.journal.append_all(&commands).is_err() {
            self.violation("the in-memory journal refused an append");
        }
        self.pending = Flushed {
            journal: self.journal.storage().bytes.len(),
            log: self.gateway.archive().len(),
            book: self.plain.digest(),
        };
        if self.rng.chance(2) {
            self.older = self.past.clone();
        }
        self.past = self.history.files();
        self.history.rewind();
        let before = self.gateway.books().published();
        // A server goes on while the flush is on its way, unless history has
        // to know that it has arrived.
        self.meanwhile = !self.gateway.must_settle() && self.rng.chance(50);
        let settled = if self.meanwhile {
            self.gateway.settle_meanwhile()
        } else {
            self.gateway.settle(self.journal.mark())
        };
        if let Err(e) = settled {
            self.violation(format!("history failed on a good disk: {e}"));
        }
        if self.gateway.books().published() != before {
            self.out.checkpoints += 1;
        }
    }

    /// Starts a second gateway from the files of this one. It must hold the
    /// same book, and put before a person exactly what the book still
    /// reserves, as this one describes it.
    pub(super) fn restart_beside(&mut self) {
        let (world, setup) = office();
        let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, self.out.seed);
        let mut other = Gateway::new(world, grant, Policy::shipped(), &KEYS);
        if other.resume_log(self.gateway.archive()).is_err() {
            return self.violation("a restart cannot take up the log");
        }
        match other.resume_book(&setup, &self.recorded()) {
            Err(why) => return self.violation(format!("a restart is refused: {why}")),
            Ok(more) if !more.is_empty() => {
                return self.violation("a restart opened the office again");
            }
            Ok(_) => {}
        }
        let books = [&other, &self.gateway].map(|g| g.books().digest().expect("the disk is whole"));
        if books[0] != books[1] {
            self.violation("a restart holds another book");
        }
        // The prices that came as files are in the log and nowhere else,
        // and so is what funds have said they hold.
        for (tool, args) in [
            (Tool::Exposure, json!({ "top": 50 })),
            (Tool::Nav, json!({ "top": 200 })),
            (Tool::Performance, json!({ "values": true })),
        ] {
            // How much was kept is the one thing a restart may change.
            let said = |g: &mut Gateway| {
                g.call(tool, &args).map(|answer| {
                    let mut data = answer["data"].clone();
                    if let Some(fields) = data.as_object_mut() {
                        fields.remove("refresh");
                    }
                    data
                })
            };
            if said(&mut other) != said(&mut self.gateway) {
                self.violation(format!("a restart answers {} differently", tool.name()));
            }
        }
        let open: BTreeSet<(u32, u64)> = laicai_gate::still_open(self.gateway.book())
            .into_keys()
            .map(|(cell, id)| (cell.0, id))
            .collect();
        let mut back = BTreeSet::new();
        for cell in [ADLER, BRANDT] {
            let known = self.gateway.waiting(cell);
            for waiting in other.waiting(cell) {
                back.extend(waiting["reservation"].as_u64().map(|id| (cell.0, id)));
                if !known.contains(&waiting) {
                    self.violation(format!("a restart tells {waiting} differently"));
                }
            }
        }
        if open != back {
            self.violation(format!("the book holds {open:?}, a restart shows {back:?}"));
        }
    }
}

/// How many entries a log holds.
pub(super) fn entries(log: &[u8]) -> u64 {
    archive::frames(log)
        .flatten()
        .filter(|(_, frame)| matches!(frame, archive::Frame::Entry { .. }))
        .count() as u64
}
