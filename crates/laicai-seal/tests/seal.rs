//! The log's promises, one test each.

use laicai_core::{Currency, Digest, Domain, Money, Ppb};
use laicai_seal::archive::{self, AuditError};
use laicai_seal::claims::{self, Decimal, Fact, Kind};
use laicai_seal::fresh;
use laicai_seal::head::TreeHead;
use laicai_seal::tree::{self, verify_consistency, verify_inclusion};
use laicai_seal::witness::{self, Refused};
use laicai_seal::{Evidence, Log, Notary, ProofError, ReceiptError, SignedHead, Tree, Witness};
use proptest::prelude::*;

fn key(name: &str) -> Digest {
    Domain::Receipt.hash(name.as_bytes())
}

fn leaves(n: u64) -> Tree {
    let mut t = Tree::new();
    for i in 0..n {
        t.push(Domain::SealLeaf.hash(&i.to_le_bytes()));
    }
    t
}

/// The tree straight from RFC 9162's recursive definition, no caching.
fn reference_root(leaves: &[Digest]) -> Digest {
    match leaves.len() {
        0 => tree::empty(),
        1 => leaves[0],
        n => {
            let mut k = 1;
            while k * 2 < n {
                k *= 2;
            }
            tree::node(&reference_root(&leaves[..k]), &reference_root(&leaves[k..]))
        }
    }
}

#[test]
fn roots_match_the_recursive_definition() {
    let t = leaves(37);
    let all: Vec<Digest> = (0..37).map(|i| t.leaf(i).unwrap()).collect();
    for n in 0..=37 {
        assert_eq!(
            t.root_at(n).unwrap(),
            reference_root(&all[..usize::try_from(n).unwrap()]),
            "size {n}"
        );
    }
}

#[test]
fn a_receipt_proves_the_payload_and_nothing_else() {
    let notary = Notary::from_seed(&[9; 32]);
    let mut log = Log::new(notary);
    log.append(key("adler/cash"), b"EUR 1000.00");
    let i = log.append(key("adler/nav"), b"EUR 4213775.12");
    log.sign(1);
    let r = log.receipt(i).unwrap();
    let public = log.public();
    assert_eq!(r.verify(b"EUR 4213775.12", &public), Ok(()));
    assert_eq!(
        r.verify(b"EUR 4213775.13", &public),
        Err(ReceiptError::Inclusion(ProofError::RootMismatch))
    );
    let stranger = Notary::from_seed(&[8; 32]).public();
    assert_eq!(
        r.verify(b"EUR 4213775.12", &stranger),
        Err(ReceiptError::BadSignature)
    );
}

#[test]
fn a_stale_entry_gets_no_receipt() {
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    let old = log.append(key("adler/nav"), b"old");
    let new = log.append(key("adler/nav"), b"new");
    log.sign(1);
    assert_eq!(
        log.receipt(old),
        Err(ReceiptError::Superseded { latest: new })
    );
    assert!(log.receipt(new).is_ok());
}

#[test]
fn a_receipt_from_an_old_head_fails_the_freshness_check() {
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    let first = log.append(key("adler/nav"), b"old");
    log.sign(1);
    let early = log.receipt(first).unwrap();
    log.append(key("adler/nav"), b"new");
    log.sign(2);
    let later = log.receipt(1).unwrap();
    // Splice the old entry's proofs onto the new head: inclusion still holds,
    // freshness does not.
    let forged = laicai_seal::Receipt {
        head: later.head,
        inclusion: log.tree().inclusion(0, 2).unwrap(),
        ..early
    };
    assert_eq!(
        forged.verify(b"old", &log.public()),
        Err(ReceiptError::Freshness(ProofError::RootMismatch))
    );
}

/// The map told plainly: sorted entries, split at the first bit on which
/// they part.
fn reference_fresh(entries: &[(Digest, u64)], from: u8) -> Digest {
    match entries {
        [] => tree::empty(),
        [(key, index)] => fresh::entry(key, *index),
        _ => {
            let bit = |key: &Digest, at: u8| key.0[usize::from(at / 8)] >> (7 - at % 8) & 1;
            let parts = (from..=u8::MAX)
                .find(|at| {
                    entries
                        .iter()
                        .any(|(k, _)| bit(k, *at) != bit(&entries[0].0, *at))
                })
                .unwrap();
            let split = entries.partition_point(|(k, _)| bit(k, parts) == 0);
            Domain::SealFreshNode.hash_parts(&[
                &[parts],
                &reference_fresh(&entries[..split], parts).0,
                &reference_fresh(&entries[split..], parts).0,
            ])
        }
    }
}

#[test]
fn a_new_question_costs_no_more_after_many_others() {
    let mut map = fresh::Freshness::default();
    let cost: Vec<usize> = (0..50_000u64)
        .map(|n| {
            map.bump(key(&n.to_string()), n);
            map.settle()
        })
        .collect();
    let mean = |hashed: &[usize]| hashed.iter().sum::<usize>() / hashed.len();
    // A path in a tree of fifty thousand is some sixteen forks long, and
    // nine or so in a tree of five hundred. The whole map is a hundred
    // thousand nodes.
    assert!(mean(&cost[49_000..]) <= 2 * mean(&cost[..1_000]));
    assert!(cost.iter().all(|hashed| *hashed < 64));
}

#[test]
fn entries_under_one_head_share_the_forks_above_them() {
    let mut map = fresh::Freshness::default();
    for n in 0..50_000u64 {
        map.bump(key(&n.to_string()), n);
    }
    // Every fork was made and hashed once, and there is one between any two
    // neighbours.
    assert_eq!(map.settle(), 49_999);
    assert_eq!(map.settle(), 0);
    let hundreds = |map: &mut fresh::Freshness, by: usize| -> usize {
        let mut hashed = 0;
        for some in (0..256u64).collect::<Vec<_>>().chunks(by) {
            for n in some {
                map.bump(key(&n.to_string()), 50_000 + n);
            }
            hashed += map.settle();
        }
        hashed
    };
    let one_by_one = hundreds(&mut map, 1);
    let together = hundreds(&mut map, 256);
    // The eight or so uppermost of some sixteen are shared.
    assert!(3 * together < 2 * one_by_one, "{together} of {one_by_one}");
}

#[test]
fn a_freshness_proof_answers_for_one_key_and_one_entry() {
    let mut map = fresh::Freshness::default();
    for n in 0..100u64 {
        map.bump(key(&n.to_string()), n);
    }
    map.bump(key("7"), 100);
    let root = map.root();
    let proof = map.prove(&key("7")).unwrap();
    assert_eq!(proof.verify(&key("7"), 100, &root), Ok(()));
    assert!(proof.verify(&key("7"), 7, &root).is_err());
    assert!(proof.verify(&key("8"), 100, &root).is_err());
    assert_eq!(map.prove(&key("never asked")), None);
    let mut disordered = proof.clone();
    disordered.path.reverse();
    assert_eq!(
        disordered.verify(&key("7"), 100, &root),
        Err(ProofError::OutOfRange)
    );
}

proptest! {
    /// Keys crowded into few bits, so that forks land above, below and
    /// between forks already there.
    #[test]
    fn the_freshness_map_is_the_one_told_plainly(
        said in proptest::collection::vec(
            (any::<[u8; 2]>(), 0u8..3, any::<u64>(), any::<bool>()),
            0..60,
        )
    ) {
        let mut map = fresh::Freshness::default();
        let mut plain = std::collections::BTreeMap::new();
        for (bits, at, index, signed) in said {
            let mut k = Digest::ZERO;
            k.0[usize::from(at) * 15] = bits[0] & 0x99;
            k.0[31] = bits[1] & 0x81;
            map.bump(k, index);
            plain.insert(k, index);
            // Several entries may come before anybody asks for the root.
            if !signed {
                prop_assert_eq!(map.latest(&k), Some(index));
                prop_assert_eq!(map.prove(&k).is_some(), plain.len() == 1);
                continue;
            }
            let entries: Vec<_> = plain.iter().map(|(k, i)| (*k, *i)).collect();
            prop_assert_eq!(map.root(), reference_fresh(&entries, 0));
            let mut listed = Tree::new();
            for (k, i) in &entries {
                listed.push(fresh::entry(k, *i));
                prop_assert_eq!(map.latest(k), Some(*i));
                prop_assert_eq!(map.prove(k).unwrap().verify(k, *i, &map.root()), Ok(()));
            }
            prop_assert_eq!(map.listed_root(), listed.root());
        }
    }
}

#[test]
fn nothing_is_provable_before_it_is_signed() {
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    let i = log.append(key("k"), b"v");
    assert_eq!(log.receipt(i), Err(ReceiptError::NotYetSigned));
}

#[test]
fn the_archive_catches_a_single_flipped_bit() {
    let mut log = Log::new(Notary::from_seed(&[3; 32]));
    let mut bytes = Vec::new();
    for (k, v) in [("a", "1"), ("b", "2"), ("a", "3")] {
        log.append(key(k), v.as_bytes());
        archive::write_entry(&mut bytes, &key(k), v.as_bytes());
    }
    archive::write_head(&mut bytes, &log.sign(7));
    let audit = archive::audit(&bytes, &log.public()).unwrap();
    assert_eq!((audit.entries, audit.heads), (3, 1));

    let mut tampered = bytes.clone();
    tampered[5 + 32] ^= 1; // first payload byte
    assert!(matches!(
        archive::audit(&tampered, &log.public()),
        Err(AuditError::Mismatch { .. })
    ));
    let mut truncated = bytes.clone();
    truncated.truncate(bytes.len() - 1);
    assert!(matches!(
        archive::audit(&truncated, &log.public()),
        Err(AuditError::Malformed { .. })
    ));
}

#[test]
fn entries_after_the_last_head_are_not_vouched_for() {
    let mut log = Log::new(Notary::from_seed(&[3; 32]));
    let mut bytes = Vec::new();
    log.append(key("a"), b"1");
    archive::write_entry(&mut bytes, &key("a"), b"1");
    assert_eq!(
        archive::audit(&bytes, &log.public()),
        Err(AuditError::Unsigned { covered: 0 })
    );
    archive::write_head(&mut bytes, &log.sign(7));
    archive::write_entry(&mut bytes, &key("b"), b"2");
    assert_eq!(
        archive::audit(&bytes, &log.public()),
        Err(AuditError::Unsigned { covered: 1 })
    );
}

#[test]
fn claims_are_read_in_both_number_cultures() {
    let nav = Fact::from(Money::from_minor(421_377_512, Currency::EUR));
    let share = Fact::from(Ppb(42_000_000));
    let facts = [nav, share, Fact::from(1234)];
    let ok = "Das Vermögen der Familie Adler liegt bei 4,2 Mio. € (exakt 4.213.775,12 €), \
              der Anteil bei 4,2 %, Stand 31.12.2025. Positions: 1,234.";
    assert_eq!(
        claims::unsupported(ok, &facts),
        Vec::<core::ops::Range<usize>>::new()
    );
    let bad = "The Adler book is worth EUR 4.3m, or 4,213,775.21 precisely, up 425 bps.";
    let flagged: Vec<&str> = claims::unsupported(bad, &facts)
        .into_iter()
        .map(|r| &bad[r])
        .collect();
    assert_eq!(flagged, ["EUR 4.3m", "4,213,775.21", "425 bps"]);
}

#[test]
fn an_amount_that_looks_like_a_year_is_still_an_amount() {
    for text in [
        "2000 EUR",
        "EUR 2000",
        "€ 1950",
        "$2024",
        "2000 Euro",
        "2000 EUR.",
        "'2000 EUR'",
        "2000 EUR, net",
        "2000 EUR,net",
    ] {
        assert_eq!(claims::unsupported(text, &[]).len(), 1, "{text}");
    }
    let paid = [Fact {
        value: Decimal::new(2000, 0),
        kind: Kind::Money(Currency::EUR),
    }];
    assert_eq!(claims::unsupported("2000 EUR in 2024", &paid), []);
    assert_eq!(claims::unsupported("2000 USD", &paid).len(), 1);
    // The currency belongs to the amount before it, and the year is a year.
    assert_eq!(claims::unsupported("paid 2000 EUR 2024", &paid), []);
}

#[test]
fn a_year_before_an_amount_is_still_a_year() {
    let paid = [Fact {
        value: Decimal::new(500, 0),
        kind: Kind::Money(Currency::EUR),
    }];
    for text in [
        "In 2024 EUR 500 were paid",
        "Im Jahr 2024 € 500",
        "2024/2025 EUR 500",
        "500 EUR 2024",
        "2024 EUR: 500",
        "Since 2022 EUR has weakened",
        "Seit 2002 Euro als Bargeld",
    ] {
        assert_eq!(claims::unsupported(text, &paid), [], "{text}");
    }
    let lost = [Fact {
        value: Decimal::new(-500, 0),
        kind: Kind::Money(Currency::EUR),
    }];
    for text in ["2024 EUR -500", "2024 EUR (500)"] {
        assert_eq!(claims::unsupported(text, &lost), [], "{text}");
    }
    // The year is passed over and the amount is not.
    let text = "In 2024 EUR 2000";
    let missing = claims::unsupported(text, &paid);
    assert_eq!(missing.len(), 1);
    assert_eq!(&text[missing[0].clone()], "EUR 2000");
    assert_eq!(
        claims::unsupported("500 EUR and EUR 2000 USD 1", &paid).len(),
        2
    );
    // In a document either could be meant, and a guess would be booked.
    for text in ["gross 2024 USD", "gross USD 2024"] {
        assert_eq!(claims::amounts(text), [], "{text}");
    }
    let text = "brutto 2024 EUR 330,00";
    let found = claims::amounts(text);
    assert_eq!(found.len(), 1);
    assert_eq!(&text[found[0].span.clone()], "EUR 330,00");
    // An amount keeps the currency written before it.
    let found = claims::amounts("Brutto: EUR 1.500,00 US$ 1.620,00");
    assert_eq!(found[0].currency, Currency::EUR);
}

#[test]
fn identifiers_dates_and_years_are_not_quantities() {
    let text = "ISIN DE0005140008, Q3 2025, booked 2025-12-31 on 1.1.26, form W-8BEN.";
    assert_eq!(claims::check(text, &[]), vec![]);
}

#[test]
fn negative_numbers_keep_their_sign() {
    let facts = [Fact::from(Ppb(-32_000_000))];
    assert_eq!(claims::unsupported("down −3,2 %", &facts), vec![]);
    assert_eq!(claims::unsupported("up 3,2 %", &facts).len(), 1);
}

/// An archive of `n` answers, each followed by its head, as a gateway writes it.
fn archived(n: u64) -> (Log, Vec<u8>) {
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    let mut bytes = Vec::new();
    for i in 0..n {
        let (k, payload) = (key(&(i % 3).to_string()), format!("answer {i}"));
        log.append(k, payload.as_bytes());
        archive::write_entry(&mut bytes, &k, payload.as_bytes());
        archive::write_head(&mut bytes, &log.sign(i));
    }
    (log, bytes)
}

#[test]
fn a_restarted_log_carries_on_where_the_archive_ends() {
    let (mut before, mut bytes) = archived(7);
    let mut after = Log::new(Notary::from_seed(&[1; 32]));
    assert_eq!(after.resume(&bytes), Ok(7));
    assert_eq!(after.head(), before.head());

    // Old answers are still provable, and the same next entry gives the
    // same next head: the two logs are one history.
    assert_eq!(after.receipt(6).unwrap(), before.receipt(6).unwrap());
    for log in [&mut before, &mut after] {
        log.append(key("new"), b"after the restart");
    }
    let head = after.sign(99);
    assert_eq!(head, before.sign(99));

    // A witness who saw the log before the restart accepts it after.
    let mut witness = Witness::new(
        &[9; 32],
        after.public(),
        SignedHead::from_line(&archived(7).0.head().unwrap().to_line()),
    );
    assert!(
        witness
            .observe(head, &after.tree().consistency(7, 8).unwrap())
            .is_ok()
    );

    // The appended archive audits as a whole.
    archive::write_entry(&mut bytes, &key("new"), b"after the restart");
    archive::write_head(&mut bytes, &head);
    assert_eq!(archive::audit(&bytes, &after.public()).unwrap().entries, 8);
}

#[test]
fn a_log_does_not_resume_someone_elses_archive_or_a_damaged_one() {
    let (_, bytes) = archived(4);
    let mut stranger = Log::new(Notary::from_seed(&[2; 32]));
    assert!(matches!(
        stranger.resume(&bytes),
        Err(AuditError::BadSignature { .. })
    ));
    assert!(stranger.is_empty());

    let mut damaged = bytes.clone();
    damaged[40] ^= 1;
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    assert!(matches!(
        log.resume(&damaged),
        Err(AuditError::Mismatch { .. })
    ));
    assert!(log.is_empty() && log.head().is_none());
}

#[test]
fn a_torn_tail_is_cut_back_to_the_last_promise() {
    let (_, whole) = archived(5);
    let (_, four) = archived(4);
    // Die anywhere inside the fifth answer's frames: after its entry but
    // before its head, or mid-frame. Either way, four answers were promised.
    for cut in four.len() + 1..whole.len() {
        assert_eq!(
            archive::signed_prefix(&whole[..cut]),
            four.len(),
            "cut at {cut}"
        );
    }
    assert_eq!(archive::signed_prefix(&whole), whole.len());
    assert_eq!(archive::signed_prefix(&[]), 0);
    // Garbage in the middle is not a torn tail: the prefix stops before it
    // and the audit of the full file still fails.
    let mut garbled = whole.clone();
    garbled[four.len()] = 9;
    assert_eq!(archive::signed_prefix(&garbled), four.len());
    assert!(archive::audit(&garbled, &archived(1).0.public()).is_err());
}

#[test]
fn a_head_survives_being_written_down() {
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    log.append(key("a"), b"1");
    let head = log.sign(1_766_275_200_000);
    let line = head.to_line();
    assert_eq!(SignedHead::from_line(&line), Some(head));
    assert!(SignedHead::from_line(&line).unwrap().verify(&log.public()));
    // Anything else on the line, or missing from it, is not a head.
    assert_eq!(SignedHead::from_line(&format!("{line} extra")), None);
    assert_eq!(
        SignedHead::from_line(line.trim_start_matches("laicai-")),
        None
    );
    assert_eq!(SignedHead::from_line(&line[..line.len() - 2]), None);
}

fn witnessed(seed: u8) -> (Log, Witness) {
    let log = Log::new(Notary::from_seed(&[seed; 32]));
    let witness = Witness::new(&[9; 32], log.public(), None);
    (log, witness)
}

#[test]
fn a_witness_countersigns_a_log_that_only_grows() {
    let (mut log, mut witness) = witnessed(1);
    let mut last = 0;
    for round in 1..=20u64 {
        for i in 0..round {
            log.append(key(&format!("{round}/{i}")), b"answer");
        }
        let head = log.sign(round);
        let proof = if last == 0 {
            Vec::new()
        } else {
            log.tree().consistency(last, head.head.size).unwrap()
        };
        let cosigned = witness
            .observe(head, &proof)
            .expect("an honest log is countersigned");
        assert!(cosigned.verify(&head.head));
        assert_eq!(
            witness::quorum(&head.head, &[cosigned], &[witness.public()]),
            1
        );
        // A cosignature vouches for one head and no other.
        let mut other = head.head;
        other.issued_at += 1;
        assert!(!cosigned.verify(&other));
        last = head.head.size;
    }
    // Seeing the same head again is fine: nothing changed.
    let again = log.head().unwrap();
    assert!(witness.observe(again, &[]).is_ok());
}

#[test]
fn a_notary_with_two_histories_is_convicted_by_its_own_signatures() {
    // The witness is shown history A. A client is shown history B, which
    // differs in one early answer. Both carry the notary's signature.
    let (mut shown_to_witness, mut witness) = witnessed(1);
    let mut shown_to_client = Log::new(Notary::from_seed(&[1; 32]));
    for i in 0..8u64 {
        shown_to_witness.append(key(&i.to_string()), b"net worth 408,952.96");
        let rewritten: &[u8] = if i == 2 {
            b"net worth 398,952.96"
        } else {
            b"net worth 408,952.96"
        };
        shown_to_client.append(key(&i.to_string()), rewritten);
    }
    witness.observe(shown_to_witness.sign(1), &[]).unwrap();

    // Same length, different root: no proof can reconcile them.
    let forked = shown_to_client.sign(1);
    let Err(Refused::Contradiction(evidence)) = witness.observe(forked, &[]) else {
        panic!("the fork must be refused with evidence");
    };
    assert!(evidence.holds(&shown_to_witness.public(), &[]));

    // Growing the rewritten history does not help: the notary must now
    // prove it extends what the witness saw, and it cannot.
    shown_to_client.append(key("8"), b"one more");
    let longer = shown_to_client.sign(2);
    let best_effort = shown_to_client.tree().consistency(8, 9).unwrap();
    let Err(Refused::Contradiction(evidence)) = witness.observe(longer, &best_effort) else {
        panic!("a longer fork is still a fork");
    };
    assert!(evidence.holds(&shown_to_witness.public(), &best_effort));
    // The witness did not move: it still remembers the history it accepted.
    assert_eq!(witness.seen(), shown_to_witness.head());

    // Evidence is not something anyone can fabricate against an honest notary.
    let honest = Evidence {
        earlier: shown_to_witness.head().unwrap(),
        later: shown_to_witness.head().unwrap(),
    };
    assert!(!honest.holds(&shown_to_witness.public(), &[]));
}

#[test]
fn a_witness_refuses_rollbacks_and_strangers() {
    let (mut log, mut witness) = witnessed(1);
    log.append(key("a"), b"1");
    let short = log.sign(1);
    log.append(key("b"), b"2");
    let grown = log.sign(2);
    let proof = log.tree().consistency(1, 2).unwrap();
    witness.observe(short, &[]).unwrap();
    witness.observe(grown, &proof).unwrap();
    // Being shown the older head afterwards is a rollback.
    assert!(matches!(
        witness.observe(short, &[]),
        Err(Refused::Contradiction(_))
    ));
    // A head signed by someone else is refused, and is not evidence.
    let mut stranger = Log::new(Notary::from_seed(&[2; 32]));
    stranger.append(key("a"), b"1");
    assert_eq!(
        witness.observe(stranger.sign(1), &[]),
        Err(Refused::NotFromTheNotary)
    );
    // A witness that is not on the client's list does not count.
    let cosigned = witness.observe(grown, &[]).unwrap();
    assert_eq!(
        witness::quorum(&grown.head, &[cosigned, cosigned], &[[0; 32]]),
        0
    );
    assert_eq!(
        witness::quorum(&grown.head, &[cosigned, cosigned], &[witness.public()]),
        1
    );
}

proptest! {
    #[test]
    fn every_inclusion_proof_verifies(n in 1u64..300, pick in any::<u64>()) {
        let t = leaves(n);
        let i = pick % n;
        let path = t.inclusion(i, n).unwrap();
        prop_assert_eq!(verify_inclusion(&t.leaf(i).unwrap(), i, n, &path, &t.root_at(n).unwrap()), Ok(()));
        let wrong = Domain::SealLeaf.hash(b"not a leaf");
        prop_assert!(verify_inclusion(&wrong, i, n, &path, &t.root_at(n).unwrap()).is_err());
    }

    #[test]
    fn every_consistency_proof_verifies(n in 1u64..300, pick in any::<u64>()) {
        let t = leaves(n);
        let m = pick % (n + 1);
        let proof = t.consistency(m, n).unwrap();
        let (old, new) = (t.root_at(m).unwrap(), t.root_at(n).unwrap());
        prop_assert_eq!(verify_consistency(m, &old, n, &new, &proof), Ok(()));
        if m > 0 && m < n {
            let mut rewritten = leaves(m - 1);
            rewritten.push(Domain::SealLeaf.hash(b"history, edited"));
            let forged = rewritten.root();
            prop_assert!(verify_consistency(m, &forged, n, &new, &proof).is_err());
        }
    }

    /// However an honest log grows between visits, the witness follows it.
    #[test]
    fn honest_growth_is_always_countersigned(steps in proptest::collection::vec(0u64..40, 1..30)) {
        let (mut log, mut witness) = witnessed(3);
        let mut last = 0;
        for (round, grow) in steps.into_iter().enumerate() {
            for i in 0..grow {
                log.append(key(&format!("{round}/{i}")), b"x");
            }
            let head = log.sign(round as u64);
            let proof = if last == 0 || last == head.head.size { Vec::new() } else { log.tree().consistency(last, head.head.size).unwrap() };
            prop_assert!(witness.observe(head, &proof).is_ok());
            last = head.head.size;
        }
    }
}

#[test]
fn a_fraction_written_without_its_zero_is_still_a_fraction() {
    let flagged = |text: &str, fact: i128, places: u32| {
        claims::unsupported(text, &[Fact::from(Decimal::new(fact, places))]).len()
    };
    assert_eq!(flagged("roughly .5 million in cash", 50_000_000, 2), 0);
    assert_eq!(flagged("Rund ,5 Mio. in bar", 50_000_000, 2), 0);
    assert_eq!(
        claims::unsupported("down -.5 %", &[Fact::from(Ppb(-5_000_000))]).len(),
        0
    );
    // Read as five million, this would have been called supported:
    assert_eq!(flagged("roughly .5 million in cash", 500_000_000, 2), 1);
    // A full stop that ends a word is not a decimal point.
    assert_eq!(flagged("See no.5 of 5.", 5, 0), 0);
    assert_eq!(flagged("Section 2.5 applies.", 25, 1), 0);
}

#[test]
fn two_freshness_roots_for_one_tree_convict_the_notary() {
    let notary = Notary::from_seed(&[1; 32]);
    let (log, _) = archived(3);
    let honest = log.head().unwrap();
    let mut other = honest.head;
    other.fresh = key("a freshness map nobody built");
    let lie = notary.sign(other);

    let mut witness = Witness::new(&[9; 32], notary.public(), Some(honest));
    let Err(Refused::Contradiction(evidence)) = witness.observe(lie, &[]) else {
        panic!("the same tree with another freshness root was countersigned");
    };
    assert!(evidence.holds(&notary.public(), &[]));
    assert_eq!(witness.seen(), Some(honest));
}

#[test]
fn nothing_but_the_empty_tree_has_size_zero() {
    let tree = leaves(5);
    assert_eq!(
        tree::verify_consistency(0, &tree::empty(), 5, &tree.root(), &[]),
        Ok(())
    );
    assert_eq!(
        tree::verify_consistency(0, &key("not empty"), 5, &tree.root(), &[]),
        Err(ProofError::RootMismatch)
    );
    // A witness whose first sight of a log is a size-zero head with a
    // made-up root holds a lie, and the next honest head exposes it.
    let notary = Notary::from_seed(&[1; 32]);
    let (log, _) = archived(2);
    let bogus = notary.sign(TreeHead {
        size: 0,
        root: key("not empty"),
        fresh: key("x"),
        issued_at: 0,
    });
    let mut witness = Witness::new(&[9; 32], notary.public(), Some(bogus));
    assert!(matches!(
        witness.observe(log.head().unwrap(), &[]),
        Err(Refused::Contradiction(_))
    ));
}

/// The texts among `drafts` that `facts` leave something unsupported in.
fn flagged<'a>(drafts: &[&'a str], facts: &[Fact]) -> Vec<&'a str> {
    drafts
        .iter()
        .copied()
        .filter(|text| !claims::unsupported(text, facts).is_empty())
        .collect()
}

#[test]
fn a_figure_is_backed_only_by_a_fact_of_its_kind() {
    let euros = Fact::from(Money::from_minor(420_000_000, Currency::EUR));
    let dollars = Fact::from(Money::from_minor(990_000, Currency::USD));
    let weight = Fact::from(Ppb(42_000_000));
    let count = Fact::from(42);
    let facts = [euros, dollars, weight, count];

    let honest = [
        "4,2 Mio. EUR",
        "EUR 4.2 million",
        "€4.2m",
        "4.200 TEUR",
        "4.2 Millionen Euro",
        "9,900.00 USD",
        "$9,900",
        "US-Dollar 9.900",
        "4,2 %",
        "4.2 percent",
        "420 Basispunkte",
        "420 bps",
        "42 Positionen",
        "4.2 million",
        "9900",
    ];
    assert_eq!(flagged(&honest, &facts), Vec::<&str>::new());

    let wrong_kind = [
        "4,2 Mio. USD", // the right digits in the wrong currency
        "$4.2m",
        "9.900,00 EUR",
        "42 %",      // a count is not a percentage
        "0,042 EUR", // a weight is not an amount
    ];
    assert_eq!(flagged(&wrong_kind, &facts), wrong_kind);
    assert_eq!(Kind::Money(Currency::EUR), euros.kind);
}

#[test]
fn brackets_may_mean_minus() {
    let loss = [Fact::from(Money::from_minor(-123_450, Currency::EUR))];
    assert_eq!(
        flagged(
            &[
                "Ergebnis (1.234,50) EUR",
                "a loss of (1,234.50)",
                "-1,234.50"
            ],
            &loss
        ),
        Vec::<&str>::new()
    );
    // And may not: an aside in brackets keeps its sign.
    let held = [Fact::from(150)];
    assert_eq!(
        flagged(&["Rheinwerk (150) und andere"], &held),
        Vec::<&str>::new()
    );
    assert_eq!(flagged(&["(1,234.50)"], &held), ["(1,234.50)"]);
}

#[test]
fn dates_are_found_in_both_spellings_and_only_real_ones() {
    let text = "Stichtag 30.06.2025, gebucht 2025-07-01; nicht 31.06.2025, 2025-02-29, 1.1.26, AB2025-07-01 oder 30.06.20251.";
    let found: Vec<(&str, u32)> = claims::dates(text)
        .into_iter()
        .map(|(span, date)| (&text[span], date))
        .collect();
    assert_eq!(
        found,
        [("30.06.2025", 20_250_630), ("2025-07-01", 20_250_701)]
    );
    assert_eq!(claims::dates("29.02.2024").len(), 1);
    assert_eq!(claims::dates(""), []);
}

#[test]
fn a_tie_is_rounded_the_way_people_round() {
    let backed = |text: &str, mantissa: i128| {
        claims::unsupported(text, &[Fact::from(Decimal::new(mantissa, 2))]).is_empty()
    };
    // 4.25 is "4.3" to most people and "4.2" to a banker. Both are honest.
    assert!(backed("4,3", 425) && backed("4,2", 425));
    // 4.35 is "4.4" to both. "4.3" is what nobody's rounding gives.
    assert!(backed("4,4", 435) && !backed("4,3", 435));
    // The same away from zero on the other side of it.
    assert!(backed("-4,3", -425) && backed("-4,2", -425));
    assert!(backed("-4,4", -435) && !backed("-4,3", -435));
    // And nothing reaches across zero.
    assert!(backed("0", 50) && backed("0", -50) && !backed("1", -50));
}

#[test]
fn amounts_are_found_where_only_one_reading_is_possible() {
    let text = "brutto 330,00 EUR, Steuer 87,04 EUR, 150 Stk, Kurs 1.234 EUR, 12 %";
    let found: Vec<(&str, Decimal)> = claims::amounts(text)
        .into_iter()
        .map(|a| {
            assert_eq!(a.currency, laicai_core::Currency::EUR);
            (&text[a.span], a.value)
        })
        .collect();
    // `1.234 EUR` may be a thousand or a little over one. A reader that
    // has to pick does not pick; `150` and `12 %` are not money at all.
    assert_eq!(
        found,
        [
            ("330,00 EUR", Decimal::new(33_000, 2)),
            ("87,04 EUR", Decimal::new(8_704, 2)),
        ]
    );
}

#[test]
fn a_long_archive_names_the_first_head_that_was_not_signed() {
    let (_, bytes) = archived(3000);
    let notary = Notary::from_seed(&[1; 32]).public();
    assert_eq!(archive::audit(&bytes, &notary).map(|a| a.heads), Ok(3000));

    let heads: Vec<usize> = archive::frames(&bytes)
        .flatten()
        .filter(|(_, frame)| matches!(frame, archive::Frame::Head { .. }))
        .map(|(offset, _)| offset)
        .collect();
    // A head frame is a tag, a length and 144 bytes, the last 64 of them
    // the signature.
    let forge = |bytes: &mut [u8], head: usize| bytes[heads[head] + 5 + 143] ^= 1;

    let mut forged = bytes.clone();
    forge(&mut forged, 2500);
    assert_eq!(
        archive::audit(&forged, &notary),
        Err(AuditError::BadSignature {
            offset: heads[2500]
        })
    );
    forge(&mut forged, 1700);
    assert_eq!(
        archive::audit(&forged, &notary),
        Err(AuditError::BadSignature {
            offset: heads[1700]
        })
    );

    // A forged head is reported ahead of anything wrong after it.
    forged[heads[2000] + 6] ^= 1;
    assert_eq!(
        archive::audit(&forged, &notary),
        Err(AuditError::BadSignature {
            offset: heads[1700]
        })
    );
}

/// What a restart makes of an archive: how much of it is kept, if it is
/// carried on at all.
fn restart(bytes: &[u8]) -> Result<usize, AuditError> {
    let notary = Notary::from_seed(&[9; 32]).public();
    let kept = archive::recover(bytes, &notary)?;
    archive::audit(&bytes[..kept], &notary).map(|_| kept)
}

#[test]
fn no_flipped_bit_in_an_archive_is_taken_for_a_crash() {
    let mut log = Log::new(Notary::from_seed(&[9; 32]));
    let mut bytes = Vec::new();
    for (at, answer) in (1u64..).zip(["first", "second", "third"]) {
        let key = Domain::Receipt.hash(answer.as_bytes());
        log.append(key, answer.as_bytes());
        archive::write_entry(&mut bytes, &key, answer.as_bytes());
        archive::write_head(&mut bytes, &log.sign(at));
    }
    assert_eq!(restart(&bytes), Ok(bytes.len()));
    for bit in 0..bytes.len() * 8 {
        let mut damaged = bytes.clone();
        damaged[bit / 8] ^= 1 << (bit % 8);
        assert!(
            restart(&damaged).is_err(),
            "bit {bit} was flipped and the log was carried on"
        );
    }
    for cut in 0..bytes.len() {
        let kept = restart(&bytes[..cut]).unwrap_or_else(|e| panic!("cut at {cut}: {e:?}"));
        assert!(kept <= cut);
        let mut unfilled = bytes[..cut].to_vec();
        unfilled.resize(bytes.len().next_multiple_of(4096), 0);
        assert!(restart(&unfilled).is_ok(), "zeros from {cut}");
    }
}

/// Three flushes of five answers each, and where each of them ends.
fn flushed(answer: impl Fn(u64) -> Vec<u8>) -> (Vec<u8>, Vec<usize>) {
    let mut log = Log::new(Notary::from_seed(&[9; 32]));
    let (mut bytes, mut ends) = (Vec::new(), Vec::new());
    for flush in 1..4_u64 {
        for n in 0..5 {
            let (key, answer) = (key(&format!("{flush} {n}")), answer(5 * flush + n));
            log.append(key, &answer);
            archive::write_entry(&mut bytes, &key, &answer);
        }
        archive::write_head(&mut bytes, &log.sign(flush));
        ends.push(bytes.len());
    }
    (bytes, ends)
}

/// Every way a disk can have put down some sectors of one write and not the
/// rest: `bytes` with zeros in those of `from..to` that it did not.
fn with_sectors_missing(bytes: &[u8], from: usize, to: usize) -> impl Iterator<Item = Vec<u8>> {
    let sectors = from / 512..to.div_ceil(512);
    assert!((4..12).contains(&sectors.len()));
    (1..1_u32 << sectors.len()).map(move |missing| {
        let mut bytes = bytes.to_vec();
        for (n, sector) in sectors.clone().enumerate() {
            if missing >> n & 1 == 1 {
                bytes[(sector * 512).max(from)..(sector * 512 + 512).min(to)].fill(0);
            }
        }
        bytes
    })
}

#[test]
fn any_sectors_of_the_last_flush_may_be_missing_after_a_crash() {
    let (bytes, ends) = flushed(|n| n.to_string().repeat(300).into_bytes());
    for left in with_sectors_missing(&bytes, ends[1], ends[2]) {
        assert_eq!(restart(&left), Ok(ends[1]));
    }
    // So may room after it that was never filled.
    for mut left in with_sectors_missing(&bytes, ends[1], ends[2]) {
        left.resize(bytes.len() + 5_000, 0);
        assert_eq!(restart(&left), Ok(ends[1]));
    }
    // The flush before it was on the disk before the last was begun, and
    // somebody was answered. Its signed head says so, as long as it is there.
    let head = ends[1] - 144..ends[1];
    for left in with_sectors_missing(&bytes, ends[0], ends[1]) {
        if left[head.clone()] == bytes[head.clone()] {
            assert!(restart(&left).is_err());
        }
    }
}

/// Three flushes, the second of one answer and the third of five, each answer
/// but the last with a head of its own. Returns where every head ends.
fn signed_midway(len: usize) -> (Vec<u8>, Vec<Vec<usize>>) {
    let mut log = Log::new(Notary::from_seed(&[9; 32]));
    let (mut bytes, mut ends) = (Vec::new(), Vec::new());
    let enter = |bytes: &mut Vec<u8>, log: &mut Log, key, payload: &[u8]| {
        log.append(key, payload);
        archive::write_entry(bytes, &key, payload);
    };
    let (more, said) = archive::more();
    for (flush, answers) in [(1, 1), (2, 1), (3, 5)] {
        let mut heads = Vec::new();
        for n in 1..=answers {
            let len = if flush == 1 { len } else { 300 };
            let key = key(&format!("{flush} {n}"));
            enter(&mut bytes, &mut log, key, &vec![b'a'; len]);
            if n < answers {
                enter(&mut bytes, &mut log, more, said);
            }
            archive::write_head(&mut bytes, &log.sign(flush));
            heads.push(bytes.len());
            if n < answers {
                enter(&mut bytes, &mut log, more, said);
            }
        }
        ends.push(heads);
    }
    (bytes, ends)
}

#[test]
fn a_flush_with_several_heads_may_miss_any_sectors_after_a_crash() {
    // Wherever sectors begin; 37 has no factor in common with 512.
    for len in (0..512).step_by(37) {
        let (bytes, ends) = signed_midway(len);
        let (begin, heads) = (ends[1][0], &ends[2]);
        assert_eq!(restart(&bytes), Ok(bytes.len()));
        // A sector with one or two bytes of the flush may be damage.
        if (510..512).contains(&(begin % 512)) || (1..3).contains(&(bytes.len() % 512)) {
            continue;
        }
        for (n, mut left) in with_sectors_missing(&bytes, begin, bytes.len()).enumerate() {
            let whole = left.iter().zip(&bytes).take_while(|(a, b)| a == b).count();
            // What nobody was told of may stay, up to a head and no further.
            let most = heads.iter().filter(|end| **end <= whole).max();
            left.resize(bytes.len() + n % 2 * 3_000, 0);
            let kept = restart(&left).unwrap_or_else(|e| panic!("{len}, {n}: {e:?}"));
            assert!(kept == begin || Some(&kept) == most, "{len}, {n}: {kept}");
        }
    }
}

#[test]
fn one_missing_sector_stops_no_restart_wherever_sectors_begin() {
    for len in 0..512 {
        let (bytes, ends) = signed_midway(len);
        let begin = ends[1][0];
        for sector in (begin / 512 * 512..bytes.len()).step_by(512) {
            let hole = sector.max(begin)..bytes.len().min(sector + 512);
            if hole.len() > 2 {
                let mut left = bytes.clone();
                left[hole].fill(0);
                assert!(restart(&left).is_ok(), "{len}, {sector}");
            }
        }
    }
}

#[test]
fn the_very_first_flush_may_have_holes_too() {
    let (bytes, _) = flushed(|n| n.to_string().repeat(300).into_bytes());
    let first = archive::frames(&bytes)
        .find_map(|frame| match frame.unwrap() {
            (at, archive::Frame::Head { .. }) => Some(at + 149),
            _ => None,
        })
        .unwrap();
    for left in with_sectors_missing(&bytes[..first], 0, first) {
        assert_eq!(restart(&left), Ok(0));
        // Without its beginning and its end nothing says what the file is.
        let known = left[0] != 0 || left[first - 149..] == bytes[first - 149..first];
        assert!(archive::begins(&left) || !known);
    }
    let mut other = vec![0; 512];
    other.extend(b"somebody's file, which begins with a hole");
    assert!(!archive::begins(&other));
}

#[test]
fn a_flush_with_several_heads_is_damaged_like_any_other_once_it_was_stored() {
    let (mut bytes, ends) = signed_midway(200);
    let hole = ends[2][0].next_multiple_of(512);
    bytes[hole..hole + 512].fill(0);
    assert!(restart(&bytes).is_ok());
    // The one before it was answered for, whatever this one says.
    let mut before = bytes.clone();
    let hole = ends[0][0].next_multiple_of(512);
    before[hole..hole + 3].fill(0);
    assert!(restart(&before).is_err());
    // And so was this one, once the next was begun, by however little.
    for next in [&[1][..], &[1, 48], &[1, 200, 0]] {
        assert!(restart(&[&bytes, next].concat()).is_err(), "{next:?}");
    }
}

#[test]
fn a_hole_with_more_written_after_the_head_is_no_crash() {
    let (mut bytes, ends) = flushed(|_| vec![b'a'; 600]);
    bytes[ends[1].next_multiple_of(512)..][..512].fill(0);
    assert_eq!(restart(&bytes), Ok(ends[1]));
    // The next flush was begun, so this one was on the disk.
    bytes.extend([1, 200, 0]);
    assert!(restart(&bytes).is_err());
}

#[test]
fn a_few_bytes_in_a_sector_of_their_own_may_be_missing_and_one_may_be_damage() {
    // The first answer is as long as it takes for the second flush to end so
    // many bytes after a sector began.
    let ending = |after: usize| {
        (0..512)
            .map(|len| flushed(|n| vec![b'a'; if n == 5 { len } else { 700 }]))
            .find(|(_, ends)| ends[1] % 512 == after)
            .unwrap()
    };
    for few in 3..8 {
        let (mut bytes, ends) = ending(few);
        bytes.truncate(ends[1]);
        bytes[ends[1] - few..].fill(0);
        assert_eq!(restart(&bytes), Ok(ends[0]), "{few} bytes of the head");
    }
    // The first byte of the last flush is alone in its sector, and one
    // flipped bit makes it zero.
    let (mut bytes, ends) = ending(511);
    assert_eq!(bytes[ends[1]], 1);
    bytes[ends[1]] = 0;
    assert!(restart(&bytes).is_err());
}

#[test]
fn a_flipped_bit_is_no_missing_sector_wherever_sectors_begin() {
    for len in 0..512 {
        let (mut bytes, ends) = flushed(|n| vec![b'a'; if n == 5 { len } else { 700 }]);
        // The tag of an entry in the last flush.
        bytes[ends[1] + 5 + 32 + 700] ^= 2;
        assert!(restart(&bytes).is_err(), "{len}");
    }
}

#[test]
fn an_answer_that_is_all_zeros_is_an_answer() {
    let (bytes, ends) = flushed(|_| vec![0; 1_600]);
    assert_eq!(restart(&bytes), Ok(ends[2]));
}

/// What the check of a letter leaves unsupported in `text`.
fn marked<'a>(text: &'a str, facts: &[Fact], names: &[&str]) -> Vec<&'a str> {
    claims::check_draft(text, facts, names)
        .into_iter()
        .filter(|f| f.backed_by.is_none())
        .map(|f| &text[f.span])
        .collect()
}

#[test]
fn a_round_amount_in_a_letter_is_read_as_rounded() {
    let euros = |minor| [Fact::from(Money::from_minor(minor, Currency::EUR))];
    for (text, minor) in [
        ("€985,000", 98_535_334),
        ("rund 844.000 Euro", 84_380_850),
        ("986,250 EUR", 98_624_869),
        ("€10,733,800", 1_073_383_789),
        ("800.000 Euro", 79_648_544),
        ("-985,000 EUR", -98_535_334),
    ] {
        assert_eq!(marked(text, &euros(minor), &[]), Vec::<&str>::new());
        // The calculator is given figures as they were served, and
        // whoever reads a document is not helped to round it.
        assert_eq!(claims::unsupported(text, &euros(minor)).len(), 1, "{text}");
        assert!(!claims::states(text, euros(minor)[0]));
    }
    for (text, minor) in [
        ("€985,000", 98_550_100),       // nearer to 986,000
        ("611.000 Euro", 61_155_352),   // cut off and not rounded
        ("€985,001", 98_535_334),       // says it is exact
        ("985,000.00 EUR", 98_535_334), // so does this
        ("0.985000 million EUR", 98_535_334),
        ("800,000 EUR", 75_000_100), // two digits are always meant
        ("9,000 EUR", 902_000),      // too small to be a round figure
        ("985,000 USD", 98_535_334),
        ("985,000", 98_535_334), // of what?
    ] {
        assert_eq!(marked(text, &euros(minor), &[]), [text]);
    }
}

#[test]
fn a_round_amount_of_any_length_is_read_without_overflowing() {
    let held = [Fact::from(Money::from_minor(33_333_333, Currency::EUR))];
    for (lead, most) in [("1", 38), ("5", 37), ("17", 37), ("99", 36)] {
        for zeros in 0..=most {
            let text = format!("EUR {lead}{}", "0".repeat(zeros));
            assert_eq!(marked(&text, &held, &[]).len(), 1, "{text}");
        }
    }
}

#[test]
fn the_digits_in_a_name_are_not_a_figure() {
    let names = [
        "S&P 500 Tracker",
        "Fonds 2 Prozent",
        "Issuer 77",
        "42 Capital",
        "Issuer 01542",
    ];
    let text = "Your S&P 500 Tracker, Fonds 2 Prozent, Issuer 77, 42 Capital and Emittent 01542.";
    assert_eq!(marked(text, &[], &names), Vec::<&str>::new());
    assert_eq!(
        marked(text, &[], &[]),
        ["500", "2 Prozent", "77", "42", "01542"]
    );
    // Only the whole name, and only where it stands.
    for (text, left) in [
        ("S&P 500 rose", "500"),
        ("Issuer 77.5", "77.5"),
        ("Issuer 77,000 EUR", "77,000 EUR"),
        ("Issuer 77 holds 77", "77"),
        ("MyIssuer 77", "77"),
        ("0500 EUR", "0500 EUR"),
        ("EUR 0500", "EUR 0500"),
        ("0.5", "0.5"),
        ("05 %", "05 %"),
    ] {
        assert_eq!(marked(text, &[], &names), [left]);
    }
}

#[test]
fn a_zero_in_front_hides_no_figure() {
    let seven = [Fact::from(7)];
    assert_eq!(
        marked("Sie halten 070 Positionen.", &seven, &["Issuer 0193"]),
        ["070"]
    );
    let held = [Fact::from(Money::from_minor(50_000, Currency::EUR))];
    assert_eq!(marked("010 500 EUR", &held, &[]), ["010 500 EUR"]);
    assert_eq!(marked("EUR 010 500", &held, &[]), ["EUR 010 500"]);
    // A letter in German calls `Issuer 0193` an Emittent. Its number is
    // still the one in the name, as long as it is written the same.
    let names = ["Issuer 0193", "Fund 20 of 2031"];
    assert_eq!(marked("Emittent 0193", &[], &names), Vec::<&str>::new());
    for (text, left) in [
        ("Emittent 193", "193"),
        ("Emittent 0194", "0194"),
        ("0193 EUR", "0193 EUR"),
        ("0193 Prozent", "0193 Prozent"),
        ("-0193", "-0193"),
        ("Fonds 20", "20"),
    ] {
        assert_eq!(marked(text, &[], &names), [left], "{text}");
    }
}

#[test]
fn a_share_may_be_rounded_from_the_share_that_was_shown() {
    // Served as 10.45, and 10.5 is how a person rounds that.
    let share = [Fact::from(Ppb(104_470_000))];
    assert_eq!(marked("10,5 Prozent", &share, &[]), Vec::<&str>::new());
    assert_eq!(marked("10.4 per cent", &share, &[]), Vec::<&str>::new());
    assert_eq!(marked("10.6 per cent", &share, &[]), ["10.6 per cent"]);
    assert_eq!(claims::unsupported("10,5 Prozent", &share).len(), 1);
}

#[test]
fn spaces_may_set_thousands_apart_in_a_letter_and_never_in_a_document() {
    let held = [Fact::from(Money::from_minor(24_072_305, Currency::EUR))];
    for text in [
        "240 723,05 Euro",
        "240\u{202f}723,05 €",
        "EUR 240\u{a0}723.05",
        "240 000 Euro",
    ] {
        assert_eq!(marked(text, &held, &[]), Vec::<&str>::new());
    }
    assert_eq!(marked("240 724 Euro", &held, &[]), ["240 724 Euro"]);
    // Two numbers that happen to stand together are still two.
    let two = [
        Fact::from(12),
        Fact::from(Money::from_minor(50_000, Currency::EUR)),
    ];
    assert_eq!(marked("Position 12 500 EUR", &two, &[]), Vec::<&str>::new());
    assert_eq!(marked("rows 100 200 300", &[], &[]).len(), 3);
    // A number does not begin with `000`, whatever was served as 5 or 0.
    let small = [
        Fact::from(5),
        Fact::from(Money::from_minor(0, Currency::EUR)),
    ];
    for text in ["5 000 EUR", "EUR 5 000 000", "EUR 5 000,00"] {
        assert_eq!(marked(text, &small, &[]), [text]);
        assert_eq!(claims::unsupported(text, &small).len(), 1, "{text}");
    }
    // A document gets no guess: ten at 330,00, or 10330,00?
    for gap in [
        " ", "  ", "\t", "\n", "\u{a0}", "\u{202f}", "\u{2009}", "\u{2007}",
    ] {
        for text in ["1_330,00 EUR", "brut 10_330,00 EUR", "EUR 1_330,00"] {
            let text = text.replace('_', gap);
            assert_eq!(claims::amounts(&text), [], "{text:?}");
        }
        for text in [
            "15.05.2026_330,00 EUR",
            "10 Stk_330,00 EUR",
            "EUR 330,00_150 Stk",
        ] {
            let text = text.replace('_', gap);
            assert_eq!(claims::amounts(&text).len(), 1, "{text:?}");
        }
    }
    let whole = Fact::from(Money::from_minor(133_000, Currency::EUR));
    assert!(!claims::states("1 330,00 EUR", whole));
    assert!(claims::states("1.330,00 EUR", whole));
}

#[test]
fn one_million_is_written_without_its_plural() {
    let worth = [Fact::from(Money::from_minor(98_535_334, Currency::EUR))];
    assert_eq!(
        marked("rund 1 Million Euro", &worth, &[]),
        Vec::<&str>::new()
    );
    assert_eq!(marked("rund 1 Milliarde Euro", &worth, &[]).len(), 1);
}

#[test]
fn a_tree_that_forgets_says_the_same_about_what_it_kept() {
    let of = |n: u64| Domain::SealLeaf.hash(&n.to_le_bytes());
    for from in 0..=33 {
        let (mut whole, mut brief) = (leaves(from), leaves(from));
        brief.forget(from);
        for n in from..70 {
            assert_eq!(brief.root(), whole.root(), "{from} forgotten of {n}");
            for i in 0..n {
                let path = brief.inclusion(i, n);
                if i < from {
                    assert_eq!(path, Err(ProofError::OutOfRange));
                } else {
                    assert_eq!(path, whole.inclusion(i, n));
                    assert_eq!(brief.root_at(i), whole.root_at(i));
                    assert_eq!(brief.consistency(i, n), whole.consistency(i, n));
                }
            }
            if 0 < from {
                assert_eq!(brief.root_at(from - 1), None);
            }
            if 1 < from {
                let old = brief.consistency(from - 1, n);
                assert_eq!(old, Err(ProofError::OutOfRange));
            }
            brief.push(of(n));
            whole.push(of(n));
        }
    }
}

#[test]
fn a_log_that_forgets_signs_and_proves_the_same() {
    let mut logs = [(); 2].map(|()| Log::new(Notary::from_seed(&[9; 32])));
    let mut asked = 0_u64;
    for (now, entries) in (1..).zip([1, 2, 1, 5, 3, 64, 1, 7]) {
        let mut said = Vec::new();
        for log in &mut logs {
            let places: Vec<u64> = (asked..asked + entries)
                // Every fifth question has been asked before.
                .map(|n| log.append(key(&(n % 5 * n).to_string()), &n.to_le_bytes()))
                .collect();
            let head = log.sign(now);
            let receipts: Vec<_> = places.iter().map(|place| log.receipt(*place)).collect();
            said.push((head, receipts));
        }
        assert_eq!(said[0], said[1]);
        asked += entries;
        logs[1].forget();
        let last = logs[1].len() - 1;
        assert_eq!(logs[1].receipt(last), Err(ReceiptError::NoSuchEntry));
    }
}

#[test]
fn a_figure_beside_a_date_is_held_to_that_date() {
    let of = |n: i128, day: u32| (Fact::from(Decimal::new(n, 0)), day);
    let served = [of(410, 20_260_531), of(420, 20_260_630), of(430, 0)];
    let facts = served.map(|(fact, _)| fact);
    let marked = |text: &str| -> Vec<String> {
        let fits = |fact: &Fact, said: &claims::Days| {
            let day = served.iter().find(|(f, _)| f == fact).unwrap().1;
            day == 0 || said.days.contains(&day)
        };
        let found = claims::out_of_place(text, &facts, &["Fund 410"], fits);
        found
            .into_iter()
            .map(|(at, _)| text[at].to_owned())
            .collect()
    };
    for (text, wrong) in [
        ("On 2026-05-31 it was 410.", &[][..]),
        ("On 2026-06-30 it was 410.", &["410"]),
        ("On 2026-06-30 Fund 410 stood at 420.", &[]),
        // One served for no day fits any, and one nobody served is not
        // this check's to mark.
        ("On 2026-05-31 it was 430 and not 999.", &[]),
        // Every sentence for itself, and a line is a sentence.
        ("It was 410. On 2026-06-30 we met.", &[]),
        ("- 2026-06-30: 420\n- 2026-05-31: 420", &["420"]),
        // These stops end nothing.
        (
            "Am 30.06.2026, ca. 14 Uhr, und am 1. Juli, Nr. A, war es 410",
            &["410"],
        ),
        ("Ende. Am 30.06.2026 waren es 410.", &["410"]),
        // A sentence may end in a figure, and the next has its own date.
        (
            "On 2026-06-30 it was 410. On 2026-05-31 it was 410.",
            &["410"],
        ),
        (
            "On 2026-06-30 it was 410.00. On 2026-05-31 we met.",
            &["410.00"],
        ),
        ("🌱 On 2026-06-30: 410! 🌱", &["410"]),
        // Nor do these.
        ("On 2026-06-30 Dr. Weber had 410.", &["410"]),
        ("Am 30.06.2026, z. B. Mittags, waren es 410.", &["410"]),
        // The first of two dates may leave its year to the second.
        ("Vom 31.05. bis 30.06.2026: 410 und 420.", &[]),
        ("31.05.2026: 420. 30.06.2026: 410.", &["420", "410"]),
        (
            "(On 2026-06-30 it was 410.) On 2026-05-31 we met.",
            &["410"],
        ),
        ("Am 30.06.2026 waren es lt. Depotauszug 410.", &["410"]),
        ("May 31 to June 30, 2026: 410, then 420.", &[]),
        ("June 30, 2500 shares: 410.", &[]),
        // A word that begins a sentence ends the one before.
        (
            "Zum 30.06.2026 waren es 0,00042 Mio. Zum 31.05.2026 waren es 420.",
            &["420"],
        ),
        ("On 2026-06-30 Series A. On 2026-05-31 420.", &["420"]),
        ("Am 30.06.2026 hatte Fam. Weber 410.", &["410"]),
    ] {
        assert_eq!(marked(text), wrong, "{text}");
    }
}

#[test]
fn a_month_in_words_makes_a_date_and_no_figure() {
    for (text, day) in [
        ("June 30, 2026", 20_260_630),
        ("30. Juni 2026", 20_260_630),
        ("30 June 2026", 20_260_630),
        ("30th June, 2026", 20_260_630),
        ("1. März 2026", 20_260_301),
        ("Sept. 1st 2026", 20_260_901),
        ("29 FEB 2028", 20_280_229),
        ("5. Jänner 2026", 20_260_105),
        ("2026-06-30", 20_260_630),
        ("5.1.2026", 20_260_105),
        ("15.1.2026", 20_260_115),
        ("5.11.2026", 20_261_105),
        ("the 30th of June 2026", 20_260_630),
    ] {
        let text = text.trim_start_matches("the ");
        let said = format!("Am {text}, bestätigt.");
        assert_eq!(
            claims::letter_dates(&said),
            [(3..3 + text.len(), day)],
            "{text}"
        );
        assert_eq!(claims::check_draft(&said, &[], &[]), [], "{text}");
    }
    for no in [
        "31 June 2026",
        "29 February 2026",
        "June 2026",
        "June 30",
        "June 30, 26",
        "June 300, 2026",
        "June; 30 2026",
        "30 days 2026",
        "Junior 30 2026",
        "June 3\n0 2026",
        "30June 2026",
        "June 30, 2500 shares",
        "05/06/2026",
        "1.5.1.2026",
        "June 30 to 2026",
    ] {
        assert_eq!(claims::letter_dates(no), [], "{no}");
    }
    // A day that leaves its year to the date it leads to.
    for (text, first) in [
        ("31.05. bis 30.06.2026", 20_260_531),
        ("31. Mai und 30. Juni 2026", 20_260_531),
        ("31. Mai bis zum 30. Juni 2026", 20_260_531),
        ("May 31 to June 30, 2026", 20_260_531),
        ("May 31st–June 30, 2026", 20_260_531),
        ("31. Mai bis einschließlich 30. Juni 2026", 20_260_531),
        ("31.05. sowie am 30.06.2026", 20_260_531),
        ("31 May up to 30 June 2026", 20_260_531),
        ("31 May and the 30th of June 2026", 20_260_531),
        ("31. Mai / 30. Juni 2026", 20_260_531),
        ("vom 5. bis 30. Juni 2026", 20_260_605),
        ("From 5 to 30 June 2026", 20_260_605),
        ("31 December to 30 June 2026", 20_251_231),
        ("between 31 December and 30 June 2026", 20_251_231),
    ] {
        let days: Vec<u32> = claims::letter_dates(text).iter().map(|d| d.1).collect();
        assert_eq!(days, [first, 20_260_630], "{text}");
        assert_eq!(claims::check_draft(text, &[], &[]), [], "{text}");
    }
    // Two days side by side are of one year.
    for text in [
        "30 September and 30 June 2026",
        "30. September und 30. Juni 2026",
        "30.09./30.06.2026",
    ] {
        let days: Vec<u32> = claims::letter_dates(text).iter().map(|d| d.1).collect();
        assert_eq!(days, [20_260_930, 20_260_630], "{text}");
    }
    let led = &claims::letter_dates("1 April to 30 June 2026")[0];
    assert_eq!(led.0, 0..7);
    for no in [
        "it rose 31.05 to 30.06.2026",
        "31.05. On 30.06.2026",
        "31.13. bis 30.06.2026",
        "it fell 5 to 30 June 2026",
        "you hold 5 and 30 June 2026",
    ] {
        assert_eq!(claims::letter_dates(no).len(), 1, "{no}");
    }
    let found = claims::check_draft("by June 30, 2500 shares", &[], &[]);
    assert_eq!(found.len(), 2);
    // The money beside a date is still money.
    let found = claims::check_draft("On June 30, 2026 EUR 5 and 30 more", &[], &[]);
    assert_eq!(found.len(), 2);
    let found = claims::check_draft("We paid on June 30, 2000 EUR.", &[], &[]);
    assert_eq!(found.len(), 1);
}
