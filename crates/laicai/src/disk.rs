//! The files a server writes: its archive, its journal, and what is asked
//! of other machines before an answer counts.

use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::Arc;

use laicai_book::store::Sizes;
use laicai_book::store::disk::FileDisk;
use laicai_book::{Command, FileStorage, Journal, Mark, journal};
use laicai_flow::Grant;
use laicai_seal::archive;
use laicai_wire::restart::{History, RestartError, restart};
use laicai_wire::{Gateway, Host, Standing, Taken};

use crate::args::{Args, now};
use crate::serve::revoked_list;
use crate::{agree, inbox, revoked};

/// An archive as it was found.
pub(crate) struct LogFile<'a> {
    pub(crate) path: &'a str,
    pub(crate) file: File,
    pub(crate) bytes: Vec<u8>,
}

impl<'a> LogFile<'a> {
    /// Opens the archive at `path` for this process alone to write, or
    /// makes it. A file that is something else is not touched.
    pub(crate) fn open(path: &'a str) -> Result<LogFile<'a>, String> {
        let read = || {
            let mut file = journal::open_appendable(path.as_ref())?;
            journal::claim(&file)?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            if !archive::begins(&bytes) {
                return Err(io::Error::other(
                    "this is not an archive, and it is left as it is",
                ));
            }
            Ok(LogFile { path, file, bytes })
        };
        read().map_err(|e: io::Error| format!("{path}: {e}"))
    }

    /// Cuts off what no head covers, for a log of `entries` to be written
    /// on after its first `keep` bytes.
    pub(crate) fn carry_on(self, keep: usize, entries: u64) -> Result<File, String> {
        let path = self.path;
        let torn = self.bytes.len() - keep;
        if torn > 0 {
            eprintln!("laicai: {path}: dropping {torn} bytes written after the last signed head");
            self.file
                .set_len(keep as u64)
                .and_then(|()| self.file.sync_all())
                .map_err(|e| format!("{path}: {e}"))?;
        }
        if entries > 0 {
            eprintln!("laicai: {path}: continuing a log of {entries} entries");
        }
        Ok(self.file)
    }
}

/// Where the records go. Nothing is answered until `keep` has returned.
#[derive(Default)]
pub(crate) struct Files {
    pub(crate) archive: Option<File>,
    pub(crate) journal: Option<Journal<FileStorage>>,
    /// The other machines that have to hold a record before it counts.
    pub(crate) agreeing: Option<agree::Agreeing>,
}

/// The files, and what else a server looks at beside them.
#[derive(Default)]
pub(crate) struct Disk {
    pub(crate) files: Files,
    /// Where to look before anyone is served.
    pub(crate) revoked: Option<revoked::List>,
    /// Where the banks' files are put.
    pub(crate) inbox: Option<inbox::Inbox>,
}

impl Disk {
    /// Opens what `--archive` and `--journal` name, brings the gateway up to
    /// them and holds the two to each other. Existing files are checked and
    /// carried on, less what a crash left that nobody was told about.
    pub(crate) fn open(
        args: &Args,
        setup: &[Command],
        gateway: &mut Gateway,
    ) -> Result<Disk, String> {
        let adopt = args.given("--adopt-journal");
        let (log, books) = (args.flag("--archive"), args.flag("--journal"));
        agree::no_longer_a_replica(books, log)?;
        let archive = log.map(LogFile::open).transpose()?;
        let storage = books
            .map(|path| FileStorage::open(path.as_ref()).map_err(|e| format!("{path}: {e}")))
            .transpose()?;
        let bytes = archive.as_ref().map(|log| log.bytes.as_slice());
        let past = args.flag("--history");
        let history = past
            .map(|path| match FileDisk::open(path.as_ref()) {
                Ok(disk) => Ok(History {
                    disk: Arc::new(disk),
                    sizes: Sizes::default(),
                }),
                Err(e) => Err(format!("{path}: {e}")),
            })
            .transpose()?;
        gateway.set_time(now());
        let resumed = restart(gateway, setup, bytes, storage, history, adopt).map_err(|e| {
            let path = match e {
                RestartError::Log(_)
                | RestartError::Filings(_)
                | RestartError::JournalMissing { .. } => log,
                RestartError::Journal(_) | RestartError::OtherBooks(_) => books,
                RestartError::History(_) => past,
            };
            format!("{}: {e}", path.unwrap_or_default())
        })?;
        if let Some(why) = resumed.rebuilt {
            eprintln!(
                "laicai: {}: {why}, so it was built again from the journal",
                past.unwrap_or_default()
            );
        }
        let archive = archive
            .map(|log| log.carry_on(resumed.archive_len, resumed.entries))
            .transpose()?;
        if resumed.dropped > 0 {
            eprintln!(
                "laicai: {}: dropped {} commands the log does not vouch for; nobody was told \
                 of them, and the log now says so",
                books.unwrap_or_default(),
                resumed.dropped
            );
        }
        let mut disk = Disk {
            files: Files {
                archive,
                journal: resumed.journal,
                agreeing: agreeing(args)?,
            },
            revoked: revoked_list(args)?,
            inbox: args.flag("--inbox").map(inbox::Inbox::open).transpose()?,
        };
        // What lies in the inbox is filed before anyone is served.
        gateway.take_in(&mut disk);
        disk.persist(&gateway.take_archive(), &[])
            .map_err(|e| format!("{}: {e}", log.unwrap_or_default()))?;
        // Nobody is served by a machine whose records the others do not
        // hold, also when it has nothing new to say.
        let journal = disk.files.journal_len();
        if let Some(others) = &mut disk.files.agreeing {
            others.agree(journal).map_err(|e| e.to_string())?;
        }
        Ok(disk)
    }
}

impl Host for Disk {
    fn now(&mut self) -> u64 {
        now()
    }

    fn mark(&self) -> Option<Mark> {
        self.files.mark()
    }

    fn standing(&mut self, grant: &Grant) -> Standing {
        self.revoked
            .as_mut()
            .map_or(Standing::Good, |list| list.standing(grant))
    }

    fn arrived(&mut self) -> Vec<(String, String)> {
        self.inbox
            .as_mut()
            .map_or_else(Vec::new, inbox::Inbox::arrived)
    }

    fn filed(&mut self, name: &str, outcome: &Result<Taken, String>) {
        inbox::Inbox::filed(name, outcome);
    }

    fn persist(&mut self, archive: &[u8], commands: &[Command]) -> io::Result<()> {
        self.files.keep(archive, commands)
    }
}

impl Files {
    /// Where the journal has got to.
    pub(crate) fn mark(&self) -> Option<Mark> {
        self.journal.as_ref().map(Journal::mark)
    }

    /// Makes one flush durable: the commands, and then the log with its word
    /// on them. Where others have to hold it too, they are sent it while this
    /// machine's disk is still at it.
    pub(crate) fn keep(&mut self, archive: &[u8], commands: &[Command]) -> io::Result<()> {
        let before = self.journal_len();
        let agreeing = self.agreeing.as_ref();
        let ahead = |journal: &[u8]| {
            if let Some(others) = agreeing {
                others.ahead(before, journal, archive);
            }
        };
        match &mut self.journal {
            Some(journal) => journal
                .append_showing(commands, ahead)
                .map_err(|e| io::Error::other(format!("journal: {e}")))?,
            None => ahead(&[]),
        }
        if let Some(file) = &mut self.archive
            && !archive.is_empty()
        {
            file.write_all(archive)?;
            file.sync_data()?;
        }
        // On this machine's disk is not yet kept, where others have to
        // hold it too.
        let journal = self.journal_len();
        if let Some(others) = &mut self.agreeing
            && !(archive.is_empty() && commands.is_empty())
        {
            others.agree(journal)?;
        }
        Ok(())
    }

    /// How much the journal holds. Its file has room at its end that is not
    /// written yet, so the file's length is not it.
    fn journal_len(&self) -> u64 {
        self.journal.as_ref().map_or(0, |j| j.mark().offset)
    }
}

/// The machines `--replicas` names, if any, and when they are enough.
fn agreeing(args: &Args) -> Result<Option<agree::Agreeing>, String> {
    let Some(replicas) = args.flag("--replicas") else {
        return Ok(None);
    };
    let (Some(journal), Some(log)) = (args.flag("--journal"), args.flag("--archive")) else {
        return Err(
            "--replicas hold copies of the journal and the log: give --journal and --archive"
                .into(),
        );
    };
    agree::Agreeing::open(
        replicas,
        args.flag("--group").unwrap_or_default(),
        args.flag("--agree").unwrap_or("majority"),
        args.number_or("--agree-within", 5)?,
        journal,
        log,
    )
    .map(Some)
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use laicai_book::store::disk::MemDisk;
    use laicai_flow::{Policy, Tool};
    use laicai_sim::fixture;
    use laicai_wire::Keys;

    use super::*;
    use crate::args::{DEMO_NOTARY, DEMO_PSEUDONYMS};

    /// The host the server really runs on has to say where its journal is.
    /// One that did not kept all of a day in memory until the next restart.
    #[test]
    fn a_running_server_moves_its_history_to_the_disk() {
        let dir = std::env::temp_dir().join(format!("laicai-moves-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (world, setup) = fixture::office();
        let keys = Keys {
            notary: DEMO_NOTARY,
            pseudonyms: DEMO_PSEUDONYMS,
        };
        let grant = Grant::new("copilot", fixture::ADLER, &Tool::ALL, u64::MAX, 1);
        let mut gateway = Gateway::new(world, grant, Policy::shipped(), &keys);
        let history = History {
            disk: std::sync::Arc::new(MemDisk::default()),
            sizes: Sizes {
                stretch: 2,
                fanout: 2,
                cache: 8,
                threads: false,
            },
        };
        let journal = FileStorage::open(&dir.join("books.journal")).unwrap();
        let resumed = restart(
            &mut gateway,
            &setup,
            None,
            Some(journal),
            Some(history),
            false,
        )
        .unwrap();
        let mut disk = Disk {
            files: Files {
                journal: resumed.journal,
                ..Files::default()
            },
            ..Disk::default()
        };
        let begun = gateway.books().published();

        let fee = r#"{"kind":"fee","currency":"EUR","amount":"1.00","effective":"2026-06-02"}"#;
        let mut asked = String::new();
        for id in 7..27 {
            writeln!(
                asked,
                r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"propose_booking","arguments":{{"id":{id},"reading":{fee},"second_reading":{fee}}}}}}}"#
            )
            .unwrap();
        }
        let mut told = Vec::new();
        gateway
            .serve(asked.as_bytes(), &mut told, &mut disk)
            .unwrap();
        assert!(String::from_utf8(told).unwrap().contains("reserved"));
        assert!(gateway.books().published().is_some());
        assert_ne!(gateway.books().published(), begun);
        let _ = std::fs::remove_dir_all(dir);
    }
}
