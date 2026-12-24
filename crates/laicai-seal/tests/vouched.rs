//! A notary going over its own archive again may skip the signatures it has
//! vouched for since. It must come to the same log, and miss nothing.

use laicai_core::{Digest, Domain};
use laicai_seal::archive::{self, AuditError, Frame, Stretch, Written};
use laicai_seal::{Log, Notary};
use proptest::prelude::*;

const WORD: &[u8] = b"so far ";

fn word_key() -> Digest {
    Domain::Receipt.hash(b"the notary's own")
}

fn say(stretch: Stretch) -> Vec<u8> {
    [WORD, &stretch.bytes.to_le_bytes(), &stretch.digest.0].concat()
}

fn read(key: &Digest, payload: &[u8]) -> Option<Stretch> {
    let said = payload.strip_prefix(WORD).filter(|_| *key == word_key())?;
    let (bytes, digest) = said.split_first_chunk()?;
    Some(Stretch {
        bytes: u64::from_le_bytes(*bytes),
        digest: Digest(digest.try_into().ok()?),
    })
}

struct Archive {
    log: Log,
    bytes: Vec<u8>,
}

impl Archive {
    fn new() -> Self {
        Self {
            log: Log::new(Notary::from_seed(&[1; 32])),
            bytes: Vec::new(),
        }
    }

    fn write(&mut self, key: Digest, payload: &[u8]) {
        self.log.append(key, payload);
        archive::write_entry(&mut self.bytes, &key, payload);
    }

    fn sign(&mut self) {
        let head = self.log.sign(self.log.len());
        archive::write_head(&mut self.bytes, &head);
    }

    /// `n` answers to `questions` questions, two under each head.
    fn answer(&mut self, n: u64, questions: u64) {
        for i in 0..n {
            let key = Domain::Receipt.hash(&(i * 7 % questions).to_le_bytes());
            self.write(key, format!("answer {i}").as_bytes());
            if i % 2 == 1 || i + 1 == n {
                self.sign();
            }
        }
    }

    fn vouch_for(&mut self, bytes: usize) {
        let mut written = Written::default();
        written.add(&self.bytes[..bytes]);
        self.write(word_key(), &say(written.so_far()));
        self.sign();
    }
}

fn resumed(bytes: &[u8]) -> Result<(Log, Written), AuditError> {
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    let (entries, written) = log.resume_vouched(bytes, read)?;
    assert_eq!(entries, log.len());
    Ok((log, written))
}

/// The two logs are one: same tree, same head, same proofs, same next head.
fn assert_same(mut log: Log, mut other: Log, receipts: usize) {
    assert_eq!(log.head(), other.head());
    for index in (0..log.len()).step_by(receipts) {
        assert_eq!(log.receipt(index), other.receipt(index));
        assert_eq!(log.tree().leaf(index), other.tree().leaf(index));
    }
    for next in 0..4u64 {
        let key = Domain::Receipt.hash(&(next * 3).to_le_bytes());
        log.append(key, b"next");
        other.append(key, b"next");
        assert_eq!(log.sign(next), other.sign(next));
        let at = log.len() - 1;
        assert_eq!(log.receipt(at), other.receipt(at));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn a_vouched_archive_gives_the_log_a_full_audit_gives(
        before in 1u64..200, after in 0u64..20, questions in 1u64..200
    ) {
        let mut archive = Archive::new();
        archive.answer(before, questions);
        archive.vouch_for(archive.bytes.len());
        archive.answer(after, questions);
        let (log, written) = resumed(&archive.bytes).unwrap();
        let mut all = Written::default();
        all.add(&archive.bytes);
        prop_assert_eq!(written.so_far(), all.so_far());
        let mut full = Log::new(Notary::from_seed(&[1; 32]));
        full.resume(&archive.bytes).unwrap();
        assert_same(log, full, 1);
    }
}

/// Large enough to be shared out over several cores.
#[test]
fn a_long_vouched_archive_gives_the_same_log() {
    let mut archive = Archive::new();
    archive.answer(30_000, 17_000);
    archive.vouch_for(archive.bytes.len());
    archive.answer(100, 90);
    let (log, _) = resumed(&archive.bytes).unwrap();
    assert_same(log, archive.log, 97);
}

#[test]
fn no_flipped_bit_in_a_vouched_archive_is_missed() {
    let mut archive = Archive::new();
    archive.answer(4, 3);
    archive.vouch_for(archive.bytes.len());
    archive.answer(2, 2);
    for bit in 0..archive.bytes.len() * 8 {
        let mut damaged = archive.bytes.clone();
        damaged[bit / 8] ^= 1 << (bit % 8);
        let mut full = Log::new(Notary::from_seed(&[1; 32]));
        assert_eq!(
            resumed(&damaged).map(|(log, _)| log.len()),
            full.resume(&damaged),
            "bit {bit}"
        );
        assert!(full.is_empty(), "bit {bit} was flipped and nobody noticed");
    }
}

/// Which also shows that the signatures of a stretch really are not looked
/// at again: this archive had a bad one before the notary vouched for it.
#[test]
fn what_counts_is_that_the_bytes_are_the_ones_vouched_for() {
    let bad = |vouch: &dyn Fn(&mut Archive)| {
        let mut archive = Archive::new();
        archive.answer(6, 6);
        let end = archive.bytes.len();
        archive.bytes[end - 1] ^= 1;
        vouch(&mut archive);
        archive.answer(2, 2);
        resumed(&archive.bytes).map(|(log, _)| log.len())
    };
    let whole = |a: &mut Archive| a.vouch_for(a.bytes.len());
    assert_eq!(bad(&whole), Ok(9));

    // A word for other bytes, for part of a frame, for entries no head
    // covers, for more than was there, or under anyone else's key is none.
    let other = |a: &mut Archive| {
        let mut written = Written::default();
        written.add(&a.bytes);
        let mut said = written.so_far();
        said.digest.0[0] ^= 1;
        a.write(word_key(), &say(said));
        a.sign();
    };
    let part = |a: &mut Archive| a.vouch_for(a.bytes.len() - 1);
    let unsigned = |a: &mut Archive| {
        a.write(word_key(), b"entry");
        a.vouch_for(a.bytes.len());
    };
    let ahead = |a: &mut Archive| {
        let said = Stretch {
            bytes: u64::MAX,
            digest: Digest::ZERO,
        };
        a.write(word_key(), &say(said));
        a.sign();
    };
    let someone = |a: &mut Archive| {
        let mut written = Written::default();
        written.add(&a.bytes);
        a.write(Domain::Receipt.hash(b"a server"), &say(written.so_far()));
        a.sign();
    };
    let cases: [&dyn Fn(&mut Archive); 5] = [&other, &part, &unsigned, &ahead, &someone];
    for case in cases {
        assert!(matches!(bad(case), Err(AuditError::BadSignature { .. })));
    }
}

#[test]
fn an_auditor_does_not_take_the_notarys_word() {
    let mut archive = Archive::new();
    archive.answer(6, 6);
    let heads: Vec<usize> = archive::frames(&archive.bytes)
        .flatten()
        .filter(|(_, frame)| matches!(frame, Frame::Head { .. }))
        .map(|(offset, _)| offset)
        .collect();
    let end = archive.bytes.len();
    archive.bytes[end - 1] ^= 1;
    archive.vouch_for(end);
    assert_eq!(
        archive::audit(&archive.bytes, &archive.log.public()),
        Err(AuditError::BadSignature { offset: heads[2] })
    );
}
