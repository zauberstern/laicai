//! A payment house within a run: honest orders, orders nobody gave, and a
//! disk that fails.
//!
//! The house under test is run as `laicai pay` runs it, from files of orders
//! through [`Desk`]. Beside it stands a twin that gets the honest orders
//! only, one by one, and never crashes. Whatever else was tried, the two have
//! to show the same. What everybody has is also added up here, from the
//! answers alone.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use laicai_book::{Ledger, MemStorage};
use laicai_seal::Notary;
use laicai_wire::paying::clock::written;
use laicai_wire::paying::desk::{Desk, done_before, fits};
use laicai_wire::paying::house::{Name, Standing};
use laicai_wire::paying::orders::{Charter, HOUSE, public_key};
use laicai_wire::paying::{amount, amount_text, asset, check_statement, statements};
use serde_json::{Value, json};

use crate::rng::Rng;

const PARTIES: u32 = 4;
const ASSETS: [&str; 2] = ["EUR", "units:7001"];
/// 2026-12-23, nine in the morning.
const OPENED: u64 = 1_798_016_400;
const NOTARY: [u8; 32] = [7; 32];

/// A payment as it was given.
struct Paid {
    to: u32,
    asset: Ledger,
    amount: u128,
    priority: u64,
}

/// A payment house and everything it is held to.
pub(crate) struct Payday {
    rng: Rng,
    charter: Charter,
    /// The same house by its name, with another key for every party.
    impostors: Charter,
    /// Houses with the same parties and keys, each with one thing different:
    /// the cell, the day it opened, or its own key.
    elsewhere: Vec<Charter>,
    signed: bool,
    desk: Desk<MemStorage>,
    twin: Desk<MemStorage>,
    /// The file of orders being done, with what nobody gave in it.
    file: Vec<String>,
    /// Lines that were heard, to try again.
    old: Vec<String>,
    numbers: BTreeMap<u32, u64>,
    second: u64,
    /// The day is over, and the next line begins another.
    closed: bool,
    next_key: u64,
    payments: BTreeMap<(u32, u64), Paid>,
    /// Money over the door, by whether it came in.
    door: BTreeMap<(bool, u32, u64), (Ledger, u128)>,
    has: BTreeMap<(u32, Ledger), i128>,
    waiting: BTreeSet<(u32, u64)>,
    settled: BTreeSet<(u32, u64)>,
    gone: BTreeSet<(u32, u64)>,
    /// Who paid something with the last order, and whether any of it was
    /// urgent.
    paid: BTreeMap<(u32, Ledger), bool>,
    /// Payments that settled, orders refused for who gave them, and crashes.
    pub(crate) counts: (u64, u64, u64),
    wrong: Vec<String>,
}

fn secret(by: u32, salt: u8) -> [u8; 32] {
    let mut secret = [salt; 32];
    secret[..4].copy_from_slice(&by.to_le_bytes());
    secret
}

fn charter(cell: u32, opened: &str, own: u8, salt: Option<u8>) -> Charter {
    let party = |id: u32| {
        let mut party = json!({ "id": id, "name": format!("Bank {id}") });
        if let Some(salt) = salt {
            party["key"] = json!(public_key(&secret(id, salt)));
        }
        party
    };
    let mut house = json!({
        "laicai_house": 1, "cell": cell, "opened": opened, "assets": ASSETS,
        "parties": (1..=PARTIES).map(party).collect::<Vec<_>>(),
    });
    if salt.is_some() {
        house["key"] = json!(public_key(&secret(HOUSE, own)));
    }
    Charter::parse(&house.to_string()).expect("the house file is a good one")
}

fn open(charter: &Charter, bytes: Vec<u8>) -> Result<Desk<MemStorage>, String> {
    fits(charter, bytes.clone())?;
    Desk::open(charter, MemStorage { bytes }, &mut |_| {})
}

/// What a house shows, without the digest of how it got there.
fn shown(desk: &Desk<MemStorage>, charter: &Charter) -> Value {
    let mut shown = desk.show(charter);
    if let Some(shown) = shown.as_object_mut() {
        shown.remove("state");
    }
    shown
}

fn names(list: &Value) -> impl Iterator<Item = (u32, u64)> {
    let name = |v: &Value| {
        Some((
            u32::try_from(v.get(0)?.as_u64()?).ok()?,
            v.get(1)?.as_u64()?,
        ))
    };
    list.as_array().into_iter().flatten().filter_map(name)
}

impl Payday {
    pub(crate) fn new(seed: u64) -> Payday {
        // One seed in four has a house where nobody signs.
        let signed = !seed.is_multiple_of(4);
        let salt = |salt: u8| signed.then_some(salt);
        let house = charter(7, "2026-12-23", 1, salt(1));
        Payday {
            rng: Rng::new(seed ^ 0x7061_7964_6179),
            // The house's own key is the same, so that it is the parties'
            // signatures that tell them apart.
            impostors: charter(7, "2026-12-23", 1, salt(2)),
            elsewhere: vec![
                charter(8, "2026-12-23", 1, salt(1)),
                charter(7, "2026-12-22", 1, salt(1)),
                charter(7, "2026-12-23", 3, salt(1)),
            ],
            signed,
            desk: open(&house, Vec::new()).expect("a house opens on an empty disk"),
            twin: open(&house, Vec::new()).expect("a house opens on an empty disk"),
            charter: house,
            file: Vec::new(),
            old: Vec::new(),
            numbers: BTreeMap::new(),
            second: OPENED,
            closed: false,
            next_key: 1,
            payments: BTreeMap::new(),
            door: BTreeMap::new(),
            has: BTreeMap::new(),
            waiting: BTreeSet::new(),
            settled: BTreeSet::new(),
            gone: BTreeSet::new(),
            paid: BTreeMap::new(),
            counts: (0, 0, 0),
            wrong: Vec::new(),
        }
    }

    /// One order, whatever is tried around it, and every check. What should
    /// not have happened is the answer.
    pub(crate) fn tick(&mut self, tick: u64) -> Vec<String> {
        if self.signed && self.rng.chance(30) {
            self.forge();
        }
        if self.file.is_empty() || self.rng.chance(10) {
            // No two files begin alike, or giving one again could mean
            // either.
            self.file.clear();
            self.second += 1 + self.rng.below(900);
            let time = json!({ "time": written(self.second) });
            self.give(HOUSE, &time);
        } else {
            let (by, order) = self.order();
            self.give(by, &order);
        }
        self.check(tick);
        std::mem::take(&mut self.wrong)
    }

    fn wrong(&mut self, what: impl std::fmt::Display) {
        self.wrong.push(format!("payment house: {what}"));
    }

    fn party(&mut self) -> u32 {
        1 + u32::try_from(self.rng.below(PARTIES.into())).unwrap_or(0)
    }

    fn other(&mut self, party: u32) -> u32 {
        let step = 1 + u32::try_from(self.rng.below(u64::from(PARTIES) - 1)).unwrap_or(0);
        (party - 1 + step) % PARTIES + 1
    }

    fn sum(&mut self) -> (&'static str, String) {
        let asset = usize::from(self.rng.chance(25));
        (ASSETS[asset], format!("{}.00", 1 + self.rng.below(60)))
    }

    /// A payment that waits, and now and then one that does not, or that
    /// there never was.
    fn some_payment(&mut self) -> (u32, u64) {
        let over = self.rng.chance(20);
        let all = if over { &self.settled } else { &self.waiting };
        let all: Vec<_> = all.iter().copied().collect();
        if all.is_empty() {
            return (self.party(), 1 << 40);
        }
        *self.rng.pick(&all)
    }

    /// An honest order, and who gives it.
    fn order(&mut self) -> (u32, Value) {
        let party = self.party();
        let (asset, amount) = self.sum();
        let key = self.next_key;
        if std::mem::take(&mut self.closed) {
            self.second += 86_400;
            return (HOUSE, json!({ "time": written(self.second) }));
        }
        match self.rng.below(24) {
            0..=9 => self.payment(party, asset, &amount),
            10 | 11 => {
                self.next_key += 1;
                let amount = amount.replace(".00", "0.00");
                let bring = json!({ "party": party, "key": key, "asset": asset, "amount": amount });
                self.at_the_door(true, party, key, asset, &amount);
                (HOUSE, json!({ "bring": bring }))
            }
            12 => {
                self.next_key += 1;
                let take = json!({ "party": party, "key": key, "asset": asset, "amount": amount });
                self.at_the_door(false, party, key, asset, &amount);
                (party, json!({ "take": take }))
            }
            13 | 14 => {
                let (party, key) = self.some_payment();
                (party, json!({ "cancel": { "party": party, "key": key } }))
            }
            15 => {
                let (party, key) = self.some_payment();
                let priority = self.rng.below(10);
                let change = json!({ "party": party, "key": key, "priority": priority });
                (party, json!({ "change": change }))
            }
            16 => {
                let amount = if self.rng.chance(50) { "0.00" } else { &amount };
                let keep = json!({ "party": party, "asset": asset, "amount": amount });
                (party, json!({ "keep": keep }))
            }
            17 | 18 => {
                let mut limit = json!({ "party": party, "asset": asset });
                if self.rng.chance(50) {
                    limit["to"] = json!(self.other(party));
                }
                if self.rng.chance(30) {
                    limit["amount"] = json!(amount);
                }
                (party, json!({ "limit": limit }))
            }
            19 if self.rng.chance(20) => (HOUSE, json!({ "suspend": { "party": party } })),
            19 | 20 => {
                let mut all = 1..=PARTIES;
                let out = all.find(|party| self.twin.house().is_suspended(*party));
                let party = out.unwrap_or(party);
                (HOUSE, json!({ "readmit": { "party": party } }))
            }
            21 => (HOUSE, json!({ "needs": true })),
            22 if self.rng.chance(30) => {
                self.closed = true;
                (HOUSE, json!({ "close": true }))
            }
            _ => {
                self.second += self.rng.below(3_600);
                (HOUSE, json!({ "time": written(self.second) }))
            }
        }
    }

    fn payment(&mut self, party: u32, asset: &str, sum: &str) -> (u32, Value) {
        let (key, to) = (self.next_key, self.other(party));
        self.next_key += 1;
        let mut pay = json!({
            "party": party, "key": key, "to": to, "asset": asset, "amount": sum,
            "priority": self.rng.below(10),
        });
        if self.rng.chance(15) {
            // Half of a trade. Amounts are few, so the other half comes too.
            let other = ASSETS[usize::from(asset == ASSETS[0])];
            pay["amount"] = json!("10.00");
            pay["against"] = json!({ "asset": other, "amount": "10.00" });
        }
        if self.rng.chance(10) {
            let minute = (self.second / 60 + 1 + self.rng.below(120)) * 60;
            pay["from"] = json!(written(minute));
        }
        if self.rng.chance(15) {
            pay["till"] = json!(written(self.second + 7_300 + self.rng.below(7_200)));
        }
        let of = laicai_wire::paying::asset(asset).expect("an asset of the house");
        let sum = pay["amount"].as_str().unwrap_or_default();
        let paid = Paid {
            to,
            asset: of,
            amount: amount(of, sum).expect("an amount"),
            priority: pay["priority"].as_u64().unwrap_or(5),
        };
        self.payments.insert((party, key), paid);
        (party, json!({ "pay": pay }))
    }

    fn at_the_door(&mut self, comes: bool, party: u32, key: u64, name: &str, sum: &str) {
        let of = asset(name).expect("an asset of the house");
        let sum = amount(of, sum).expect("an amount");
        self.door.insert((comes, party, key), (of, sum));
    }

    fn line(&mut self, by: u32, order: &Value) -> String {
        if !self.signed {
            return order.to_string();
        }
        // Numbers rise, and need not follow on each other.
        let number = self.numbers.get(&by).copied().unwrap_or(0) + 1 + self.rng.below(3);
        self.numbers.insert(by, number);
        self.charter
            .sign(by, number, &order.to_string(), &secret(by, 1))
            .expect("an honest order can be signed")
    }

    /// An honest order goes to both houses, and one of them may crash.
    fn give(&mut self, by: u32, order: &Value) {
        let line = self.line(by, order);
        let mut answers = Vec::new();
        let done = self
            .twin
            .orders(&self.charter, line.as_bytes(), 0, &mut |a| {
                answers.push(a.clone());
                Ok(())
            });
        let answer = answers.pop().unwrap_or_default();
        if let Err(e) = done {
            self.wrong(format!("stopped at {line}: {e}"));
        }
        self.add_up(&line, &answer);
        self.file.push(line.clone());
        if self.rng.chance(12) {
            self.crash();
        } else {
            let (given, stopped) = self.run(self.file.len() - 1);
            if let Err(e) = stopped {
                self.wrong(format!("stopped: {e}"));
            }
            if given.last() != Some(&answer) {
                self.wrong(format!(
                    "answered {given:?} to {line}, and its twin {answer}"
                ));
            }
            if self.rng.chance(8) {
                self.start_again();
            }
        }
        self.old.push(line);
    }

    /// Does the file from behind line `before`.
    fn run(&mut self, before: usize) -> (Vec<Value>, Result<(), String>) {
        let mut answers = Vec::new();
        let file = self.file.join("\n");
        let done = self
            .desk
            .orders(&self.charter, file.as_bytes(), before, &mut |a| {
                answers.push(a.clone());
                Ok(())
            });
        (answers, done)
    }

    /// The run ends as it should, and somebody gives the next one the same
    /// file. All of it is done, so nothing is written.
    fn start_again(&mut self) {
        if let Err(e) = self.desk.rest() {
            self.wrong(e);
        }
        let bytes = self.desk.storage().bytes.clone();
        self.desk = match open(&self.charter, bytes.clone()) {
            Ok(desk) => desk,
            Err(e) => return self.wrong(format!("did not start again: {e}")),
        };
        self.give_again();
        if self.desk.storage().bytes != bytes {
            self.wrong("did something over that was done");
        }
    }

    /// Gives the whole file again, as `laicai pay` does with one.
    fn give_again(&mut self) {
        let file = self.file.join("\n");
        let finished = self
            .desk
            .finish(&self.charter, file.as_bytes(), 0, &mut |_| Ok(()));
        if let Err(e) = finished {
            self.wrong(format!("could not finish what broke off: {e}"));
        }
        match done_before(&self.charter, file.as_bytes(), self.desk.book()) {
            Ok(done) => {
                let (_, stopped) = self.run(done);
                if let Err(e) = stopped {
                    self.wrong(format!("stopped when it was given again: {e}"));
                }
            }
            Err(e) => self.wrong(format!("could not tell where it was: {e}")),
        }
    }

    /// The machine dies while it does the last line, or just before or just
    /// after. Somebody starts the house and gives it the same file again.
    fn crash(&mut self) {
        self.counts.2 += 1;
        let before = self.desk.storage().bytes.len();
        let (_, stopped) = self.run(self.file.len() - 1);
        if let Err(e) = stopped {
            self.wrong(format!("stopped: {e}"));
        }
        if self.rng.chance(30)
            && let Err(e) = self.desk.rest()
        {
            self.wrong(e);
        }
        let mut bytes = self.desk.storage().bytes.clone();
        self.damage(&bytes);
        // Whatever was flushed is there. Of the rest there may be any part.
        let left = self.rng.below((bytes.len() - before) as u64 + 1);
        bytes.truncate(before + usize::try_from(left).unwrap_or(0));
        self.desk = match open(&self.charter, bytes) {
            Ok(desk) => desk,
            Err(e) => {
                self.wrong(format!("did not survive a crash: {e}"));
                return;
            }
        };
        self.give_again();
    }

    /// One flipped bit anywhere in the journal is seen, and nothing opens.
    fn damage(&mut self, bytes: &[u8]) {
        let mut bytes = bytes.to_vec();
        let at = usize::try_from(self.rng.below(bytes.len() as u64)).unwrap_or(0);
        bytes[at] ^= 1 << self.rng.below(8);
        if open(&self.charter, bytes).is_ok() {
            self.wrong("opened a damaged journal");
        }
    }

    /// Somebody who can write to the file tries to have an order done that
    /// nobody gave. It has to leave nothing in the journal.
    fn forge(&mut self) {
        self.counts.1 += 1;
        let old = (!self.old.is_empty()).then(|| {
            let recent = self.old.len().saturating_sub(20);
            self.rng.pick(&self.old[recent..]).clone()
        });
        let (party, second) = (self.party(), self.second);
        let (to, asset, sum, key) = (self.other(party), ASSETS[0], "1.00", self.next_key);
        let pay = json!({ "party": party, "key": key, "to": to, "asset": asset, "amount": sum });
        let pay = json!({ "pay": pay }).to_string();
        let number = self.numbers.get(&party).copied().unwrap_or(0) + 1;
        let line = match (self.rng.below(6), old) {
            // Heard before. Asking what is needed may be asked again.
            (0, Some(old)) if !old.contains("needs") => old,
            // Signed, and never given like that: one character is another,
            // or it has another number.
            (1, _) => {
                let good = self
                    .charter
                    .sign(party, number, &pay, &secret(party, 1))
                    .expect("an honest order can be signed");
                if self.rng.chance(30) {
                    good.replacen(
                        &format!("\"number\":{number}"),
                        &format!("\"number\":{}", number + 1),
                        1,
                    )
                } else {
                    let mut changed = good.into_bytes();
                    let at = usize::try_from(self.rng.below(changed.len() as u64)).unwrap_or(0);
                    changed[at] ^= 1;
                    String::from_utf8(changed).unwrap_or_default()
                }
            }
            // Meant for another house, by its parties or by itself.
            (2, _) => {
                let there = self.rng.pick(&self.elsewhere);
                let (by, order) = if self.rng.chance(80) {
                    (party, pay)
                } else {
                    (HOUSE, json!({ "time": written(second + 60) }).to_string())
                };
                let number = self.numbers.get(&by).copied().unwrap_or(0) + 1;
                there
                    .sign_anything(by, number, &order, &secret(by, 1))
                    .expect("there is a key")
            }
            // Signed as it should be, by somebody whose it is not to give.
            (3, _) => {
                let by = if self.rng.chance(30) { HOUSE } else { to };
                let number = self.numbers.get(&by).copied().unwrap_or(0) + 1;
                self.charter
                    .sign_anything(by, number, &pay, &secret(by, 1))
                    .expect("there is a key")
            }
            // Signed by whose it is to give, with a number that is past.
            (4, _) => {
                let past = self.rng.below(number);
                self.charter
                    .sign_anything(party, past, &pay, &secret(party, 1))
                    .expect("there is a key")
            }
            _ => self
                .impostors
                .sign(party, number, &pay, &secret(party, 2))
                .expect("good there"),
        };
        let before = self.desk.storage().bytes.len();
        self.file.push(line.clone());
        let (answers, stopped) = self.run(self.file.len() - 1);
        let nothing = |a: &Value| a.get("refused").is_some() || a["again"] == true;
        let refused = answers.last().is_some_and(nothing);
        if stopped.is_err() {
            // It is not even a line of orders. Somebody takes it out.
            self.file.pop();
        }
        if stopped.is_ok() && !refused || self.desk.storage().bytes.len() != before {
            self.wrong(format!("did what nobody asked for: {line}"));
        }
    }

    /// Adds up what everybody has, from what an answer says.
    fn add_up(&mut self, line: &str, answer: &Value) {
        let mut settled: Vec<_> = names(&answer["settled"]).collect();
        let own = names(&json!([answer["payment"]])).next();
        if answer["standing"] == "settled" {
            settled.extend(own);
        }
        let changed = names(&json!([answer["changed"]])).next();
        if let Some(paid) = changed.and_then(|name| self.payments.get_mut(&name)) {
            paid.priority = answer["priority"].as_u64().unwrap_or(5);
        }
        self.paid.clear();
        if answer["standing"] == "waiting" {
            self.waiting.extend(own);
        }
        for name in settled {
            self.waiting.remove(&name);
            if !self.settled.insert(name) || self.gone.contains(&name) {
                self.wrong(format!("{name:?} settled and had ended before, at {line}"));
            }
            self.counts.0 += 1;
            let Some(paid) = self.payments.get(&name) else {
                self.wrong(format!("{name:?} settled and nobody gave it"));
                continue;
            };
            let sum = i128::try_from(paid.amount).unwrap_or(i128::MAX);
            *self.paid.entry((name.0, paid.asset)).or_default() |= paid.priority == 0;
            *self.has.entry((name.0, paid.asset)).or_default() -= sum;
            *self.has.entry((paid.to, paid.asset)).or_default() += sum;
        }
        let cancelled = names(&json!([answer["cancelled"]])).next();
        for name in names(&answer["let_go"]).chain(cancelled) {
            self.waiting.remove(&name);
            if !self.gone.insert(name) || self.settled.contains(&name) {
                self.wrong(format!(
                    "{name:?} was let go and had ended before, at {line}"
                ));
            }
        }
        for (what, comes) in [("brought", true), ("taken", false)] {
            let name = names(&json!([answer[what]])).next();
            if let Some((asset, sum)) = name.and_then(|n| self.door.remove(&(comes, n.0, n.1))) {
                let party = name.map_or(0, |n| n.0);
                let sum = i128::try_from(sum).unwrap_or(i128::MAX);
                *self.has.entry((party, asset)).or_default() += if comes { sum } else { -sum };
            }
        }
    }

    fn check(&mut self, tick: u64) {
        if let Err(broken) = self.desk.house().check(self.desk.book()) {
            self.wrong(broken);
        }
        let now = shown(&self.desk, &self.charter);
        let twin = shown(&self.twin, &self.charter);
        if now != twin {
            let mut both = String::new();
            let _ = write!(both, "{now}, and its twin {twin}");
            self.wrong(format!("shows {both}"));
        }
        for line in now["parties"].as_array().into_iter().flatten() {
            self.check_line(line);
        }
        let (book, house) = (self.desk.book(), self.desk.house());
        let stands = |(party, key): &(u32, u64)| {
            let name = Name {
                party: *party,
                key: *key,
            };
            house.standing(book, name)
        };
        let over = |stands: Option<Standing>| !matches!(stands, None | Some(Standing::Waiting));
        let unpaid = |name: &&_| stands(name) != Some(Standing::Settled);
        let back = |name: &&_| !unpaid(name) || !over(stands(name));
        let changed = self.settled.iter().find(unpaid);
        if let Some(name) = changed.or_else(|| self.gone.iter().find(back)).copied() {
            self.wrong(format!("{name:?} had ended, and now stands otherwise"));
        }
        if tick % 16 == 5 {
            self.check_statements();
        }
    }

    /// One party in one asset: it has what the answers add up to, and the
    /// first payment it has waiting could not settle by itself.
    fn check_line(&mut self, line: &Value) {
        let party = line["party"].as_u64().and_then(|p| u32::try_from(p).ok());
        let asset = line["asset"].as_str().and_then(asset);
        let (Some(party), Some(asset)) = (party, asset) else {
            self.wrong(format!("shows nobody in {line}"));
            return;
        };
        let has = self.has.get(&(party, asset)).copied().unwrap_or(0);
        let text = u128::try_from(has).map(|has| amount_text(asset, has));
        if text.as_deref() != Ok(line["has"].as_str().unwrap_or_default()) {
            self.wrong(format!(
                "the answers leave party {party} {has}, and it shows {line}"
            ));
        }
        let read = |v: &Value| v.as_str().and_then(|text| amount(asset, text)).unwrap_or(0);
        let kept = i128::try_from(read(&line["keeps"])).unwrap_or(i128::MAX);
        if self.paid.get(&(party, asset)) == Some(&false) && has < kept {
            self.wrong(format!(
                "money kept back went for what is not urgent: {line}"
            ));
        }
        let Some(first) = line["waiting"].get(0) else {
            return;
        };
        let begins = first["from"]
            .as_str()
            .is_some_and(|t| *t > *written(self.second));
        let tied = begins
            || first.get("against").is_some()
            || line.get("limit").is_some()
            || line.get("limits").is_some();
        let kept = if first["priority"] == 0 {
            0
        } else {
            read(&line["keeps"])
        };
        let could = u128::try_from(has).is_ok_and(|has| has >= read(&first["amount"]) + kept);
        if !tied && could {
            self.wrong(format!("a payment waits that could settle: {line}"));
        }
    }

    fn check_statements(&mut self) {
        let made = statements(
            self.desk.house(),
            self.charter.cell,
            self.desk.book(),
            &NOTARY,
        );
        let all = match made {
            Ok(all) => all,
            Err(e) => return self.wrong(e),
        };
        let notary = Notary::from_seed(&NOTARY).public();
        for statement in &all {
            if let Err(e) = check_statement(statement, &notary) {
                self.wrong(format!("a statement does not hold: {e}"));
            }
            let Some(asset) = statement["asset"].as_str().and_then(asset) else {
                continue;
            };
            let all = self.has.iter().filter(|((_, of), _)| *of == asset);
            let sum: i128 = all.map(|(_, has)| has).sum();
            let sum = amount_text(asset, u128::try_from(sum).unwrap_or(0));
            if statement["total"]["sum"] != json!(sum) {
                self.wrong(format!(
                    "a total is not what everybody has, {sum}: {statement}"
                ));
            }
        }
    }
}
