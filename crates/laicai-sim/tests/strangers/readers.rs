// Everything that reads what somebody else wrote, and what must hold of it
// whatever that was. `strangers.rs` runs these in every test run, on
// spoiled copies of real input; `extensions/fuzz` runs the same list for as
// long as it is left to.

use ed25519_dalek::SigningKey;
use laicai_book::{Journal, MemStorage, journal};
use laicai_core::{CellId, Currency, Money, Ppb, Rate, Units, canon};
use laicai_flow::{Door, KeySet, Policy, Revoked, Trust, capability};
use laicai_market::gym::Day;
use laicai_market::gym::measure::{self, measure};
use laicai_market::gym::rebuild::{self, Guess, rebuild};
use laicai_seal::{SignedHead, archive, claims};
use laicai_wire::hub::Servers;
use laicai_wire::paying::orders::Charter;
use laicai_wire::payments::Names;
use laicai_wire::trail::Story;
use laicai_wire::{bank, filings, http, iban, office, paying, prices};

/// The seed of a key that signed nothing.
const NOBODY: [u8; 32] = *b"nobody has signed with this key.";

/// What is read, and the reader with what must hold of it.
pub(crate) type Reader = (&'static str, fn(&[u8]));

pub(crate) const READERS: &[Reader] = &[
    ("request", request),
    ("capability", capability),
    ("login", login),
    ("journal", books),
    ("command", command),
    ("archive", log),
    ("bank", |b| text(b, |t| drop(bank::read(t)))),
    ("prices", |b| text(b, |t| drop(prices::read(t)))),
    ("filings", |b| text(b, |t| drop(filings::read(t)))),
    ("payments", payments),
    ("office", |b| text(b, |t| drop(office::load(t)))),
    ("house", house),
    ("statement", statement),
    ("history", history),
    ("policy", |b| text(b, |t| drop(Policy::parse(t)))),
    ("servers", |b| text(b, |t| drop(Servers::parse(t)))),
    ("pack", |b| text(b, |t| drop(laicai_proof::read(t)))),
    ("prose", prose),
    ("figure", figure),
    ("json", json),
    ("gym", gym),
];

fn text(bytes: &[u8], read: impl Fn(&str)) {
    // A reader of text is given text. What was not is made so, rather than
    // skipped: the bytes around the bad one still count.
    read(&String::from_utf8_lossy(bytes));
}

fn request(bytes: &[u8]) {
    match http::parse(bytes) {
        http::Parsed::Whole(request, used) => {
            assert!(used <= bytes.len());
            assert!(bytes[..used].ends_with(request.body));
            // What came after a request has no part in it, and one that is
            // not all there yet is not taken for one.
            assert_eq!(
                http::parse(&bytes[..used]),
                http::Parsed::Whole(request, used)
            );
            if used > 0 {
                let short = http::parse(&bytes[..used - 1]);
                assert!(matches!(
                    short,
                    http::Parsed::Partial | http::Parsed::Headed(_)
                ));
            }
        }
        http::Parsed::Headed(request) => assert_eq!(request.body, b""),
        http::Parsed::Bad(status) => assert!((400..600).contains(&status)),
        http::Parsed::Partial => {}
    }
}

fn capability(bytes: &[u8]) {
    text(bytes, |token| {
        let issuer = SigningKey::from_bytes(&NOBODY).verifying_key();
        let _ = capability::id_of(token);
        // Nobody signed anything with that key here.
        assert!(capability::signed(token, &issuer).is_err());
        let _ = Revoked::parse(token);
    });
}

fn login(bytes: &[u8]) {
    // Three files in one: the rules, the company's keys, a token.
    text(bytes, |all| {
        let mut parts = all.splitn(3, '\u{0}');
        let rules = parts.next().unwrap_or_default();
        let trust = Trust::parse(rules);
        let keys = KeySet::parse(parts.next().unwrap_or(rules));
        if let (Ok((trust, _)), Ok(keys), Some(token)) = (trust, keys, parts.next()) {
            let _ = trust.admit(&keys, token, Door::Tools, Some(CellId(1)), 1);
        }
    });
}

fn books(bytes: &[u8]) {
    let storage = MemStorage {
        bytes: bytes.to_vec(),
    };
    // What opens is whole, and opens again as the same.
    if let Ok((_, first)) = Journal::open(storage) {
        assert!(first.commands.len() <= bytes.len());
        let whole = journal::whole_len(bytes, None).expect("it opened");
        assert!(whole <= bytes.len());
        let storage = MemStorage {
            bytes: bytes[..whole].to_vec(),
        };
        let (_, again) = Journal::open(storage).expect("it opened");
        assert_eq!(again.commands, first.commands);
    }
}

fn command(bytes: &[u8]) {
    if let Some(command) = journal::decode(bytes) {
        assert_eq!(
            journal::decode(&journal::encode(&command)).as_ref(),
            Some(&command)
        );
    }
}

fn log(bytes: &[u8]) {
    for frame in archive::frames(bytes) {
        if frame.is_err() {
            break;
        }
    }
    assert!(archive::signed_prefix(bytes) <= bytes.len());
    let notary = SigningKey::from_bytes(&NOBODY).verifying_key();
    if let Ok(audit) = archive::audit(bytes, &notary) {
        assert!(audit.last.is_none(), "nobody signed anything with that key");
    }
    text(bytes, |line| {
        let _ = SignedHead::from_line(line);
    });
}

fn gym(bytes: &[u8]) {
    // A recorded day, what one is built from, and orders to measure by.
    if let Ok(day) = Day::from_bytes(bytes) {
        assert_eq!(day.to_bytes(), bytes);
    }
    let guesses = [Guess::Newest, Guess::Drawn(1)];
    if let Ok(sources) = rebuild::read(bytes) {
        for guess in guesses {
            if let Ok((day, _)) = rebuild(1000, 10, &sources, guess) {
                assert!(Day::from_bytes(&day.to_bytes()).is_ok());
            }
        }
    }
    if let Ok(events) = measure::read(bytes) {
        let found = measure(&events, 2, 10, &guesses);
        assert!(found.waited <= found.agents && found.agents <= found.rows);
        for judged in &found.guesses {
            assert_eq!(judged.traded + judged.missed, found.traded + judged.wrongly);
        }
    }
}

fn payments(bytes: &[u8]) {
    text(bytes, |all| {
        let mut names = Names::default();
        for line in all.lines() {
            let _ = names.read(line);
        }
    });
}

fn house(bytes: &[u8]) {
    // A house file, or lines of orders for a house with keys and for one
    // without.
    const HOUSES: [&str; 2] = [
        include_str!("../../../../examples/house.json"),
        include_str!("../../../../examples/house-signed.json"),
    ];
    text(bytes, |all| {
        let _ = Charter::parse(all);
        for house in HOUSES {
            let house = Charter::parse(house).expect("it is an example");
            for line in all.lines() {
                let _ = house.read(line);
            }
        }
    });
}

fn statement(bytes: &[u8]) {
    if let Ok(said) = serde_json::from_slice(bytes) {
        let notary = SigningKey::from_bytes(&NOBODY).verifying_key();
        assert!(paying::check_statement(&said, &notary).is_err());
    }
}

fn history(bytes: &[u8]) {
    if let Ok(said) = serde_json::from_slice(bytes)
        && let Some(story) = Story::from_json(&said)
    {
        let notary = SigningKey::from_bytes(&NOBODY).verifying_key();
        assert!(story.check(&notary).is_err());
        // It is written as it was read.
        assert_eq!(Story::from_json(&story.to_json()), Some(story));
    }
}

fn prose(bytes: &[u8]) {
    text(bytes, |said| {
        // Whatever is pointed at is there to be pointed at.
        for finding in claims::check(said, &[]) {
            assert_ne!(&said[finding.span], "");
        }
        for finding in claims::check_draft(said, &[], &["S&P 500 Tracker", "Issuer 0193"]) {
            assert_ne!(&said[finding.span], "");
        }
        for amount in claims::amounts(said) {
            assert_ne!(&said[amount.span], "");
        }
        // Everything is backed and nothing fits its day.
        let any = claims::Fact::from(5_i64);
        for (span, _) in claims::out_of_place(said, &[any], &[], |_, _| false) {
            assert!(claims::states(&said[span.clone()], any) || !said[span].is_empty());
        }
        for (span, _) in claims::letter_dates(said) {
            assert_ne!(&said[span], "");
        }
        for found in iban::found(said).valid {
            assert_eq!(iban::normal(&found).as_ref(), Some(&found));
        }
    });
}

fn figure(bytes: &[u8]) {
    // A figure that is read says the same when it is written and read again.
    text(bytes, |figure| {
        for currency in [Currency::EUR, Currency::JPY] {
            if let Ok(money) = Money::parse(figure, currency) {
                let written = money.to_string();
                let (written, _) = written.split_once(' ').expect("the currency follows");
                assert_eq!(Money::parse(written, currency), Ok(money));
            }
        }
        if let Ok(rate) = Rate::parse(figure) {
            assert_eq!(Rate::parse(&rate.to_string()), Ok(rate));
        }
        if let Ok(units) = Units::parse(figure) {
            assert_eq!(Units::parse(&units.to_string()), Ok(units));
        }
        let _ = Ppb::parse(figure);
    });
}

fn json(bytes: &[u8]) {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return;
    };
    // One spelling, and it is its own.
    let spelled = canon::foreign(&value);
    let again = serde_json::from_str(&spelled).expect("it was just written");
    assert_eq!(canon::foreign(&again), spelled);
    if let Ok(strict) = canon::to_string(&value) {
        assert_eq!(strict, spelled);
    }
}
