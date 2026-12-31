//! What strangers wrote, spoiled a little. Every reader of outside bytes is
//! given real input with something wrong in it, which gets further into a
//! reader than noise does. A panic in any of them would stop the server, so
//! none may, and each has something to hold besides: see `readers.rs`.

use std::path::Path;
use std::time::{Duration, Instant};

use laicai_core::{CellId, Digest};
use laicai_flow::{Grant, Issuer, Tool, capability};
use laicai_seal::{Log, Notary, archive};
use proptest::prelude::*;
use proptest::sample::Index;

#[path = "strangers/readers.rs"]
mod readers;

use readers::{READERS, Reader};

const REQUEST: &[u8] = b"POST /mcp/2 HTTP/1.1\r\nhost: laicai\r\nauthorization: Bearer lcap1.aa.bb\r\nconnection: close\r\ncontent-length: 46\r\n\r\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}GET /healthz HTTP/1.1\r\n\r\n";
const PROSE: &str = "Your wealth of \u{20ac} 1.234.567,89 (EUR 1,234,567.89) rose 3.5% on 23 December 2026, \
    that is 23.12.2026 or 2026-12-23. Pay CHF 1'000.50 to DE89 3704 0044 0532 0130 00, \
    or GB82WEST12345698765432, before 1/2/2027; \u{ff11}\u{ff12} million, USD 1.2bn.";
const PAYMENTS: &str =
    "1,alice,bob,EUR,100\n2,bob,carol,EUR,250\n3,carol,alice,CHF,18446744073709551615\n";
const FIGURES: &[&str] = &[
    "1234567.89",
    "-0.01",
    "170141183460469231731687303715884105727",
    "0.0000000001",
    "+1",
    "1e5",
];

/// Real input, whichever readers it is meant for.
fn samples() -> Vec<Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut all: Vec<Vec<u8>> = vec![
        REQUEST.to_vec(),
        PROSE.into(),
        PAYMENTS.into(),
        include_bytes!("../../laicai-flow/policies/default.cedar").to_vec(),
        token(&Issuer::from_seed(&[9; 32])).into_bytes(),
        written().0,
        gym_rows(),
        gym_orders(),
    ];
    all.extend(FIGURES.iter().map(|figure| figure.as_bytes().to_vec()));
    for place in [
        "examples",
        "examples/inbox",
        "examples/iso20022",
        "examples/recheck",
        "crates/laicai-book/tests/golden",
        "crates/laicai-seal/tests/golden",
        "crates/laicai-sim/tests/golden",
    ] {
        let mut files: Vec<_> = std::fs::read_dir(root.join(place))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_file())
            .collect();
        files.sort();
        assert!(!files.is_empty(), "{place}");
        all.extend(files.iter().map(|path| std::fs::read(path).unwrap()));
    }
    // A spoiled copy of a long file is as good as one of its beginning.
    for sample in &mut all {
        sample.truncate(20_000);
    }
    all
}

fn token(issuer: &Issuer) -> String {
    issuer.issue(&Grant::new("copilot", CellId(1), &[Tool::Nav], u64::MAX, 1))
}

/// A minute of one market, as `laicai gym build` reads it.
fn gym_rows() -> Vec<u8> {
    let mut bytes = b"laicai gym rows1".to_vec();
    bytes.extend(1_u32.to_le_bytes());
    bytes.extend([7_u64, 1000, 61_000].iter().flat_map(|w| w.to_le_bytes()));
    for n in 0..60_u32 {
        bytes.extend((1000 + 1000 * u64::from(n)).to_le_bytes());
        let row = [
            0,
            500 + n % 3 * 10,
            100 - n,
            [0, 1, 0, 4, 2, 3][n as usize % 6],
        ];
        bytes.extend(row.iter().flat_map(|w| w.to_le_bytes()));
    }
    bytes
}

/// The same for `laicai gym measure`.
fn gym_orders() -> Vec<u8> {
    let mut bytes = b"laicai gym order".to_vec();
    for n in 0..60_u32 {
        bytes.extend(u64::from(n).to_le_bytes());
        let row = [
            n % 7,
            500 + n % 2,
            10 + n % 3,
            [0, 0, 1, 0, 3, 4, 2][n as usize % 7],
        ];
        bytes.extend(row.iter().flat_map(|w| w.to_le_bytes()));
    }
    bytes
}

/// An archive, and the notary who signed it.
fn written() -> (Vec<u8>, Log) {
    let mut log = Log::new(Notary::from_seed(&[8; 32]));
    let mut bytes = Vec::new();
    for n in 0..12_u8 {
        let (key, payload) = (Digest([n % 5; 32]), [n; 40]);
        log.append(key, &payload);
        archive::write_entry(&mut bytes, &key, &payload);
        if n % 3 == 2 {
            archive::write_head(&mut bytes, &log.sign(u64::from(n)));
        }
    }
    (bytes, log)
}

/// One thing done to a document.
#[derive(Clone, Debug)]
enum Harm {
    Set(Index, u8),
    Flip(Index, u8),
    Cut(Index, usize),
    Repeat(Index, usize, usize),
    Put(Index, &'static str),
    End(Index),
}

fn arb_harm() -> impl Strategy<Value = Harm> {
    // What readers of text and of lengths are known to trip over.
    let awkward = proptest::sample::select(vec![
        "",
        "\0",
        "\r\n",
        "\r\n\r\n",
        "\u{feff}",
        "\u{e4}",
        "\u{ff11}",
        "\u{202e}",
        "-",
        "+",
        ".",
        ",",
        "'",
        "\"",
        "{",
        "[",
        "]",
        "}",
        ":",
        "//",
        "1e999999999",
        "0x",
        "NaN",
        "null",
        "99999999999999999999999999999999999999999",
        "-9223372036854775808",
        "18446744073709551616",
        "00000000",
        "29.02.2026",
        "content-length: 0\r\n",
        "\\u0000",
        "\\ud800",
    ]);
    prop_oneof![
        (any::<Index>(), any::<u8>()).prop_map(|(at, byte)| Harm::Set(at, byte)),
        (any::<Index>(), 0_u8..8).prop_map(|(at, bit)| Harm::Flip(at, bit)),
        (any::<Index>(), 1_usize..64).prop_map(|(at, n)| Harm::Cut(at, n)),
        (any::<Index>(), 1_usize..64, 1_usize..40).prop_map(|(at, n, k)| Harm::Repeat(at, n, k)),
        (any::<Index>(), awkward).prop_map(|(at, text)| Harm::Put(at, text)),
        any::<Index>().prop_map(Harm::End),
    ]
}

fn harmed(sample: &[u8], harms: &[Harm]) -> Vec<u8> {
    let mut bytes = sample.to_vec();
    for harm in harms {
        let len = bytes.len();
        if len == 0 {
            break;
        }
        let piece = |at: &Index, n: usize| (at.index(len), (at.index(len) + n).min(len));
        match harm {
            Harm::Set(at, byte) => bytes[at.index(len)] = *byte,
            Harm::Flip(at, bit) => bytes[at.index(len)] ^= 1 << bit,
            Harm::Cut(at, n) => {
                let (from, to) = piece(at, *n);
                bytes.drain(from..to);
            }
            Harm::Repeat(at, n, times) => {
                let (from, to) = piece(at, *n);
                let again = bytes[from..to].repeat(*times);
                bytes.splice(to..to, again);
            }
            Harm::Put(at, text) => {
                let at = at.index(len);
                bytes.splice(at..at, text.bytes());
            }
            Harm::End(at) => bytes.truncate(at.index(len)),
        }
    }
    bytes
}

#[test]
fn every_reader_takes_its_own_samples_and_everybody_elses() {
    for sample in samples() {
        for (_, read) in READERS {
            read(&sample);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_500))]

    #[test]
    fn spoiled_input_stops_no_reader(
        which in any::<Index>(),
        harms in proptest::collection::vec(arb_harm(), 1..6),
    ) {
        thread_local!(static SAMPLES: Vec<Vec<u8>> = samples());
        let bytes = SAMPLES.with(|all| harmed(which.get(all), &harms));
        for (_, read) in READERS {
            read(&bytes);
        }
    }

    /// A token opens something only as it was issued.
    #[test]
    fn no_spoiled_token_opens_anything(harms in proptest::collection::vec(arb_harm(), 1..4)) {
        let issuer = Issuer::from_seed(&[9; 32]);
        let whole = token(&issuer);
        let spoiled = harmed(whole.as_bytes(), &harms);
        if let Ok(spoiled) = std::str::from_utf8(&spoiled)
            && capability::signed(spoiled, &issuer.public()).is_ok()
        {
            prop_assert!(spoiled.eq_ignore_ascii_case(&whole), "{spoiled}");
        }
    }

    /// Whatever was done to an archive, what still passes for one is the
    /// beginning of what was written.
    #[test]
    fn no_spoiled_archive_passes_for_another(harms in proptest::collection::vec(arb_harm(), 1..4)) {
        let (whole, log) = written();
        let spoiled = harmed(&whole, &harms);
        if let Ok(kept) = archive::recover(&spoiled, &log.public())
            && archive::audit(&spoiled[..kept], &log.public()).is_ok()
        {
            prop_assert!(whole.starts_with(&spoiled[..kept]));
        }
    }
}

/// A reader that takes four times as long for twice as much can be kept
/// busy for minutes with a message of the size the server allows.
#[test]
fn no_reader_is_slowed_down_by_repetition() {
    let mut pieces: Vec<Vec<u8>> = samples()
        .iter()
        .map(|s| s[..s.len().min(40)].into())
        .collect();
    for piece in [
        "[",
        "{\"a\":",
        "(",
        "\"",
        "a",
        "0",
        "1,",
        "1.",
        "1 ",
        "EUR ",
        "\u{20ac}1",
        "DE89 ",
        "/",
        "//",
        "'",
        "\n",
        "\r\n",
        " ",
        "-",
        "\0",
        ":",
        ";",
        "a:b\r\n",
        ":61:",
        "<a>",
        "&&",
        "\\",
        "GB82WEST12345698765432",
        "1.1.",
        "31 May ",
        "permit(principal,action,resource);",
    ] {
        pieces.push(piece.into());
    }
    let time = |(_, read): &Reader, piece: &[u8], size: usize| {
        let bytes = piece.repeat(size / piece.len());
        let started = Instant::now();
        read(&bytes);
        started.elapsed()
    };
    for reader in READERS {
        for piece in &pieces {
            let small = time(reader, piece, 1 << 14);
            // Too quick to tell, and what is that quick is not the trouble.
            if small < Duration::from_millis(5) {
                continue;
            }
            // In step would be four times. Sixteen is the trouble, and one
            // pause of the machine must not look like it.
            let slow = (0..3).all(|_| {
                let small = time(reader, piece, 1 << 14);
                time(reader, piece, 1 << 16) > small * 11
            });
            let shown = String::from_utf8_lossy(piece);
            assert!(!slow, "{} on {shown:?}, over and over", reader.0);
        }
    }
}
