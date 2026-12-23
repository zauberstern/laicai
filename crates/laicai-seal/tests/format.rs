//! An archive outlives the binary that wrote it: an auditor years on has
//! to be able to replay it with whatever laicai exists then.
//!
//! `golden/archive-v1.bin` was written while the freshness map was still a
//! sorted list, `golden/archive-v2.bin` when it became a trie. Neither is
//! to be regenerated. If a test here fails, the change under review has
//! altered what is hashed, what is signed or how it is framed, and every
//! archive in the world has just stopped verifying. A new format gets a
//! new tag and a new file.

use laicai_core::Domain;
use laicai_seal::archive;
use laicai_seal::{Log, Notary};

const V1: &[u8] = include_bytes!("golden/archive-v1.bin");
const V2: &[u8] = include_bytes!("golden/archive-v2.bin");

/// Five answers, two of them to the same question, a head after each.
fn written() -> Vec<u8> {
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    let mut bytes = Vec::new();
    for (at, (question, answer)) in (100u64..).zip([
        ("nav", "408952.96"),
        ("cash", "250252.96"),
        ("nav", "408953.00"),
        ("empty", ""),
        ("long", &"0123456789".repeat(400)),
    ]) {
        let key = Domain::SealLeaf.hash(question.as_bytes());
        log.append(key, answer.as_bytes());
        archive::write_entry(&mut bytes, &key, answer.as_bytes());
        archive::write_head(&mut bytes, &log.sign(at));
    }
    bytes
}

#[test]
fn an_archive_from_the_first_release_still_audits() {
    let notary = Notary::from_seed(&[1; 32]).public();
    let audit = archive::audit(V1, &notary).expect("the first release's archive");
    assert_eq!((audit.entries, audit.heads), (5, 5));
    assert_eq!(
        audit.last.unwrap().to_line(),
        "laicai-head-v1 5 0d03efe4e7d1c17e37d3a4e81c2b9e64faba096527904c9e6ac638302da23088 \
         27499fcad4a842fc68a6e940181fc29a57587df00d69377169900d62ab11184d 104 \
         aff0eb9e007cc380694806446460d1a8092a1dc6a48e0b36ffd82f6803a9328183b4f21f2acd12f384a91b9b0bf138bb\
         2795f80ce96686ed4004b99965330c0c"
    );
}

#[test]
fn todays_writer_still_writes_the_second_formats_bytes() {
    assert!(written() == V2, "the archive's bytes have changed");
}

#[test]
fn a_log_begun_in_the_first_format_goes_on_in_the_second() {
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    assert_eq!(log.resume(V1), Ok(5));
    let mut whole = V1.to_vec();
    let key = Domain::SealLeaf.hash(b"nav");
    log.append(key, b"408954.00");
    archive::write_entry(&mut whole, &key, b"408954.00");
    archive::write_head(&mut whole, &log.sign(105));
    let audit = archive::audit(&whole, &log.public()).unwrap();
    assert_eq!((audit.entries, audit.heads), (6, 6));

    // A head's format is not a matter of opinion.
    let last = whole.len() - (5 + 144);
    assert_eq!(whole[last], 4);
    whole[last] = 2;
    assert!(archive::audit(&whole, &log.public()).is_err());
}
