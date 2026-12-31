//! The signed log beside the book: what is written in it, who signs for it, and the journal's position in it.

use ed25519_dalek::VerifyingKey;
use laicai_book::store::StoreError;
use laicai_book::{Mark, Position};
use laicai_core::{CellId, Digest, Domain, canon};
use laicai_flow::Tool;
use laicai_seal::archive::{self, AuditError, Frame, Stretch};
use serde_json::{Value, json};

use super::{Gateway, MAX_QUESTION, MAX_REASON};
use crate::reply::{Pledge, Receipts};

/// Answers to one question that were logged since the last head.
pub(super) struct Owed {
    /// The hash of what was said, each time the same.
    pub(super) said: Digest,
    pub(super) places: Vec<u64>,
}

/// The key of the entries that hold the journal's position: one question with
/// a latest answer, so the freshness map stays small. No client is numbered
/// zero, so no answer has this key.
fn books_key() -> Digest {
    Domain::Receipt.hash_parts(&[&0u32.to_le_bytes(), b"books"])
}

/// How many entries the log takes before it records its own digest again. A
/// restart checks the signatures of about this many; at some fifteen
/// millionths of a second each, that is not noticed.
const SUM_EVERY: u64 = 2048;

/// The last journal position an archive records. Audit the archive first:
/// this reads what it says and does not ask who said it.
pub fn last_position(archive: &[u8]) -> Option<Position> {
    position_of(&serde_json::from_slice(books_events(archive).last()?).ok()?)
}

fn books_events(archive: &[u8]) -> impl Iterator<Item = &[u8]> {
    let books = books_key();
    archive::frames(archive)
        .flatten()
        .filter_map(move |(_, frame)| match frame {
            Frame::Entry { key, payload } if key == books => Some(payload),
            _ => None,
        })
}

/// The digest of the log so far, where one of its entries records it.
fn stretch_of(payload: &[u8]) -> Option<Stretch> {
    memchr::memmem::find(payload, br#""log":"#)?;
    let event: Value = serde_json::from_slice(payload).ok()?;
    Some(Stretch {
        bytes: event["log"]["bytes"].as_u64()?,
        digest: digest_of(event["log"]["digest"].as_str()?)?,
    })
}

fn position_of(event: &Value) -> Option<Position> {
    Some(Position {
        commands: event["commands"].as_u64()?,
        chain: digest_of(event["chain"].as_str()?)?,
    })
}

pub(super) fn digest_of(hex: &str) -> Option<Digest> {
    let bytes = laicai_core::hex::decode(hex)?;
    Some(Digest(bytes.try_into().ok()?))
}

impl Gateway {
    /// Hands over the archive bytes written since the last call. They end in
    /// a signed head: what is not signed yet is signed now, all at once.
    pub fn take_archive(&mut self) -> Vec<u8> {
        self.sign();
        self.sum_up();
        self.hashed = 0;
        std::mem::take(&mut self.archive)
    }

    /// Continues the log of an earlier session from its archive, which must
    /// be this notary's and check out in full. Call it before the first
    /// request and before [`Gateway::resume_book`], which asks the log who
    /// proposed what still waits. Signatures vouched for since are not
    /// checked again (`Log::resume_vouched`).
    ///
    /// # Errors
    ///
    /// Whatever the audit of the archive found.
    pub fn resume_log(&mut self, archive: &[u8]) -> Result<u64, AuditError> {
        let books = books_key();
        let (mut seen, mut summed) = (0, 0);
        let (entries, written) = self.log.resume_vouched(archive, |key, payload| {
            seen += 1;
            let found = (*key == books).then(|| stretch_of(payload)).flatten();
            if found.is_some() {
                summed = seen;
            }
            found
        })?;
        self.log.forget();
        (self.written, self.summed) = (written, summed);
        let mut last = None;
        for payload in books_events(archive) {
            last = Some(payload);
            let news = [&b"\"adopted\""[..], b"\"history\""];
            if !news
                .iter()
                .any(|word| memchr::memmem::find(payload, word).is_some())
            {
                continue;
            }
            let Ok(event) = serde_json::from_slice::<Value>(payload) else {
                continue;
            };
            if event["adopted"] == true {
                self.histories = [None; 2];
            }
            if let Some(named) = event["history"].as_str().and_then(digest_of) {
                self.histories = [Some(named), self.histories[0]];
            }
        }
        self.vouched = last
            .and_then(|payload| serde_json::from_slice(payload).ok())
            .and_then(|event| position_of(&event));
        self.recall(archive);
        Ok(entries)
    }

    /// The journal's position as the log last recorded it.
    pub fn vouched(&self) -> Option<Position> {
        self.vouched
    }

    /// From now on the log keeps the journal's position, starting from
    /// `position`. It is recorded at once if it is news: the journal is new,
    /// `dropped` commands were taken off its end, or an operator chose it
    /// over what the log said.
    pub(crate) fn keep(&mut self, position: Position, dropped: usize, adopted: bool) {
        self.position = Some(position);
        let news = self.vouched != Some(position);
        let history = self.books().published();
        if news || dropped > 0 || !self.names(history) || self.sum_due() {
            self.record_position(position, dropped, adopted && news);
        }
    }

    /// Puts the journal's position on the record if commands were applied
    /// since it last was, and now and then the log's own digest. A host calls
    /// this last before it takes the archive and commands of a flush, and
    /// stores the commands first: the signed position then says that they
    /// were on the disk. A command applied in between would be dropped at the
    /// next start. Without both files it does nothing.
    pub fn vouch(&mut self) {
        if let Some(position) = self.position
            && (self.vouched != Some(position)
                || !self.names(self.books().unpublished())
                || self.sum_due())
        {
            self.record_position(position, 0, false);
        }
    }

    /// Whether the log names this checkpoint of the books' history as one of
    /// the last two, or there is none to name. After a crash the last may
    /// never have come to count, and then the one before it still does.
    pub(crate) fn names(&self, checkpoint: Option<Digest>) -> bool {
        checkpoint.is_none() || self.histories.contains(&checkpoint)
    }

    /// Moves the books' history towards the disk. A host calls this after it
    /// has stored a flush, with the place its journal has got to.
    ///
    /// A checkpoint counts once the log that names it is on the disk: it is
    /// written after one flush, named in the next, and put in place after
    /// that. Without a log it counts at once.
    ///
    /// # Errors
    ///
    /// If the disk fails. The host should stop.
    pub fn settle(&mut self, mark: Mark) -> Result<(), StoreError> {
        let logged = self.position.is_some();
        if logged && self.names(self.books().unpublished()) {
            self.world.book.publish()?;
        }
        self.world.book.settle(mark)?;
        if !logged {
            self.world.book.publish()?;
        }
        Ok(())
    }

    /// [`Self::settle`] while the flush is still on its way to the disk, for a
    /// host that answers meanwhile. Nothing is put in place, and no stretch
    /// of history ends.
    ///
    /// # Errors
    ///
    /// As [`Self::settle`].
    pub fn settle_meanwhile(&mut self) -> Result<(), StoreError> {
        self.world.book.settle_meanwhile()
    }

    /// Whether history waits for a [`Self::settle`]. A host that has settled
    /// [meanwhile](Self::settle_meanwhile) then lets the last flush reach the
    /// disk, and settles before it answers anybody else.
    pub fn must_settle(&self) -> bool {
        let checkpoint = self.books().unpublished();
        let named = self.position.is_none() || self.names(checkpoint);
        checkpoint.is_some() && named || self.books().ends_next()
    }

    /// Whether the log has grown enough since it last recorded its digest.
    fn sum_due(&self) -> bool {
        self.log.len() - self.summed >= SUM_EVERY
    }

    /// The digest of the whole log up to here.
    fn sum_up(&mut self) -> Stretch {
        self.written.add(&self.archive[self.hashed..]);
        self.hashed = self.archive.len();
        self.written.so_far()
    }

    fn record_position(&mut self, position: Position, dropped: usize, adopted: bool) {
        let mut event = json!({
            "event": "books", "commands": position.commands, "chain": position.chain.to_hex(),
            "at": self.now,
        });
        if dropped > 0 {
            event["dropped"] = json!(dropped);
        }
        if adopted {
            event["adopted"] = json!(true);
            // What it named before was the history of other books.
            self.histories = [None; 2];
        }
        let books = self.books();
        let history = books.unpublished().or(books.published());
        if let Some(checkpoint) = history.filter(|_| !self.names(history)) {
            event["history"] = json!(checkpoint.to_hex());
            self.histories = [history, self.histories[0]];
        }
        if self.sum_due() {
            // A restart takes the log's word only for what ends in a head.
            let so_far = self.sign_midway();
            event["log"] = json!({ "bytes": so_far.bytes, "digest": so_far.digest.to_hex() });
            self.summed = self.log.len();
        }
        self.write_down(books_key(), &event);
        self.vouched = Some(position);
    }

    /// The archive auditors replay. As with [`Self::take_archive`], what is
    /// not signed yet is signed for first.
    pub fn archive(&mut self) -> &[u8] {
        self.sign();
        &self.archive
    }

    /// Signs for every answer logged since the last call, has `store` keep
    /// what the gateway wrote, and only then gives the receipts, without
    /// which no answer can be read.
    ///
    /// # Errors
    ///
    /// Whatever `store` reports. The answers are then lost with it.
    pub fn receipts(
        &mut self,
        store: impl FnOnce(&mut Gateway) -> std::io::Result<()>,
    ) -> std::io::Result<Receipts> {
        self.sign();
        store(self)?;
        Ok(self.unstored())
    }

    /// [`Self::receipts`] for a host that stores on another thread: they stay
    /// sealed until it has. It takes the archive and the commands first.
    pub fn pledge(&mut self) -> Pledge {
        Pledge(self.unstored())
    }

    /// [`Self::receipts`] for a caller of the gateway itself, who stores the
    /// record by themselves.
    pub(crate) fn unstored(&mut self) -> Receipts {
        self.sign();
        Receipts {
            by_place: std::mem::take(&mut self.made),
            notary: self.log.public(),
        }
    }

    /// Signs a head over every entry that has none, and makes the receipts
    /// owed against it. An entry can only be proven to be the latest while
    /// it is, so this comes before a second, different answer to a question.
    pub(super) fn sign(&mut self) {
        if !std::mem::take(&mut self.unsigned) {
            return;
        }
        archive::write_head(&mut self.archive, &self.log.sign(self.now));
        for owed in std::mem::take(&mut self.owed).into_values() {
            let latest = owed.places.last().expect("something was logged");
            let receipt = self.log.receipt(*latest);
            let receipt = receipt.expect("it is the latest, and was just signed");
            for place in owed.places {
                self.made.insert(place, receipt.clone());
            }
        }
        self.log.forget();
    }

    /// [`Self::sign`] with more to come before anything is stored, and the
    /// digest up to there. Should the power go while that is written, the
    /// restart has to know that nobody was answered at this head.
    fn sign_midway(&mut self) -> Stretch {
        let within = self.unsigned;
        let (key, more) = archive::more();
        if within {
            self.append(key, more);
        }
        self.sign();
        let so_far = self.sum_up();
        if within {
            self.append(key, more);
        }
        so_far
    }

    /// The notary's public key.
    pub fn notary(&self) -> VerifyingKey {
        self.log.public()
    }

    /// Notes that whoever asked is owed a receipt for the entry at `place`.
    /// If one like it is owed already, it was noted when it was logged.
    pub(super) fn owe(&mut self, key: Digest, said: Digest, place: u64) {
        self.owed.entry(key).or_insert_with(|| Owed {
            said,
            places: vec![place],
        });
    }

    pub(super) fn record_refusal(&mut self, tool: Tool, args: &Value, reason: &str) {
        // Reasons can quote what the agent sent; keep the record bounded.
        let reason: String = reason.chars().take(MAX_REASON).collect();
        let question: String = canon::foreign(args).chars().take(MAX_QUESTION).collect();
        let event = json!({
            "event": "refused", "agent": self.session.grant.agent,
            "cell": self.session.grant.cell.0, "tool": tool.name(),
            "question": question, "reason": reason, "at": self.now,
        });
        self.record(self.session.grant.cell, b"refused", &event);
    }

    /// Writes something that happened, as opposed to something that was
    /// asked, to the log.
    pub(super) fn record(&mut self, cell: CellId, kind: &[u8], event: &Value) {
        // Each event is its own question, so none supersedes another: its
        // place in the log is part of its key, and that never repeats, not
        // even across restarts.
        let key = Domain::Receipt.hash_parts(&[
            &cell.0.to_le_bytes(),
            kind,
            &self.log.len().to_le_bytes(),
        ]);
        self.write_down(key, event);
    }

    fn write_down(&mut self, key: Digest, event: &Value) {
        let payload = canon::to_string(event).unwrap_or_default();
        self.append(key, payload.as_bytes());
    }

    pub(super) fn append(&mut self, key: Digest, payload: &[u8]) -> u64 {
        self.unsigned = true;
        archive::write_entry(&mut self.archive, &key, payload);
        self.log.append(key, payload)
    }

    /// Logs an answer and, just before it, who asked what: the receipt's
    /// key commits to the question, but nobody can read a hash. Returns the
    /// place of the answer, its key and the hash of what it says.
    pub(super) fn enter(
        &mut self,
        tool: Tool,
        args: &str,
        payload: &[u8],
    ) -> (u64, Digest, Digest) {
        let key = question_key(self.session.grant.cell, tool, args);
        let asked = json!({
            "event": "asked", "agent": self.session.grant.agent,
            "cell": self.session.grant.cell.0, "tool": tool.name(),
            "question": args, "at": self.now,
        });
        let (place, said) = self.quote(self.session.grant.cell, key, &asked, payload);
        (place, key, said)
    }

    /// Logs what `key` was answered with, behind the event that says who
    /// `asked`. Returns the place of the answer and the hash of what it says.
    pub(super) fn quote(
        &mut self,
        cell: CellId,
        key: Digest,
        asked: &Value,
        payload: &[u8],
    ) -> (u64, Digest) {
        let said = laicai_seal::log::leaf(&key, payload);
        if self.owed.get(&key).is_some_and(|owed| owed.said != said) {
            self.sign_midway();
        }
        self.record(cell, b"asked", asked);
        let place = self.append(key, payload);
        // Said again, it is the later one that can be proven the latest.
        if let Some(owed) = self.owed.get_mut(&key) {
            owed.places.push(place);
        }
        (place, said)
    }
}

/// What an answer is filed under in the log: whose books, which tool, and
/// the canonical spelling of the arguments.
pub(crate) fn question_key(cell: CellId, tool: Tool, args: &str) -> Digest {
    Domain::Receipt.hash_parts(&[
        &cell.0.to_le_bytes(),
        tool.name().as_bytes(),
        args.as_bytes(),
    ])
}
