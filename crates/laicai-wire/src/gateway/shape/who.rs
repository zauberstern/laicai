//! Who is at the other end of a payment, by name or by account.

use core::ops::Range;
use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{CellId, CustodianId, InstrumentId, Money};
use laicai_gate::Event;
use serde_json::Value;

use super::Booked;
use crate::{World, iban};

/// Who is at one end of a payment, as the client's books can tell.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum End {
    /// The client, at one of their banks.
    Client(CustodianId),
    /// A private holding, by whichever of its accounts.
    Holding(InstrumentId),
    /// An account number, as the statement or the notice has it, without
    /// its blanks and in capitals.
    Account(String),
    /// Whoever a fee goes to, which nothing says.
    Unnamed,
}

/// Whom a call would pay, in all the ways the books may have them.
pub(super) struct SamePayee<'a> {
    /// The accounts its notice asks to be paid to.
    pub(super) ends: &'a BTreeSet<End>,
    /// The holding that calls. A second notice with another account is
    /// from the same one.
    pub(super) fund: InstrumentId,
    /// The words of its name: statements often have nothing else.
    pub(super) name: Vec<String>,
    /// Names on file of others that have this one in them, as Fonds III has
    /// Fonds II.
    pub(super) longer: Vec<Vec<String>>,
}

impl SamePayee<'_> {
    pub(super) fn of<'a>(
        world: &World,
        ends: &Ends,
        fund: InstrumentId,
        payees: &'a BTreeSet<End>,
    ) -> SamePayee<'a> {
        let name = world
            .private
            .get(&fund)
            .map(|holding| spelled(&holding.name));
        let (name, fund) = (name.unwrap_or_default(), ends.one_holding(fund));
        let others = world.private.iter();
        let others = others.filter(|(id, _)| ends.one_holding(**id) != fund);
        let others = others.map(|(_, holding)| spelled(&holding.name));
        SamePayee {
            ends: payees,
            fund,
            longer: others
                .filter(|other| names(other, &name) && !names(&name, other))
                .collect(),
            name,
        }
    }

    pub(super) fn is_of(&self, payment: &Booked) -> bool {
        let said = payment.said.as_ref();
        self.ends.contains(&payment.to)
            || payment.to == End::Holding(self.fund)
            || payment.fund == Some(self.fund)
            || said.is_some_and(|said| self.is_named_in(&spelled(said)))
    }

    /// Whether the name stands there, once the longer names that do are taken
    /// out. In doubt it does: a payment shown for nothing costs a look.
    pub(super) fn is_named_in(&self, said: &[String]) -> bool {
        let mut rest = said.to_vec();
        for other in &self.longer {
            while let Some(at) = stands_at(&rest, other) {
                rest.splice(at, [" ".to_owned()]);
            }
        }
        names(&rest, &self.name)
    }
}

/// Which words of `text` are `name`, one after the other. Blanks may be
/// missing, also before the first, but there are none within a word of the
/// name: "Fonds 1 2. Abruf" is not of Fonds 12, nor "Fonds II IBAN" of Fonds III.
fn stands_at(text: &[String], name: &[String]) -> Option<Range<usize>> {
    let name: Vec<String> = name.iter().map(|word| as_one_letter(word)).collect();
    // How many of the name's words from `from` on are together `word`.
    let joined = |from: usize, fits: &dyn Fn(&str) -> bool| {
        (from + 1..=name.len())
            .rev()
            .find(|to| fits(&name[from..*to].concat()))
    };
    (0..text.len()).find_map(|first| {
        let begins = as_one_letter(&text[first]);
        let mut had = joined(0, &|words| begins.ends_with(words))?;
        let mut end = first + 1;
        while had < name.len() {
            let word = as_one_letter(text.get(end)?);
            had = joined(had, &|words| word == words)?;
            end += 1;
        }
        Some(first..end)
    })
}

/// Whether two shapes are the same payments, in whatever order.
pub(super) fn same(one: &Value, other: &Value) -> bool {
    let rows = |shape: &Value| {
        let mut rows: Vec<_> = shape.as_array().into_iter().flatten().collect();
        rows.sort_by_cached_key(ToString::to_string);
        rows.into_iter().cloned().collect::<Vec<_>>()
    };
    rows(one) == rows(other)
}

/// Who a movement of cash is with.
pub(super) enum Other {
    /// It is no payment.
    Nobody,
    /// It is one, and the statement does not say.
    Unsaid,
    /// This end, in the statement's words if it has any; or any of these,
    /// where a notice named several.
    Is(Vec<End>, Option<String>),
}

/// Who is who, as far as the office file says.
pub(super) struct Ends {
    pub(super) cell: CellId,
    /// The client's name, as [`plain`] writes it.
    pub(super) client: String,
    /// The words of it, as [`spelled`] writes them.
    pub(super) name: Vec<String>,
    /// The client's own accounts, as [`plain`] writes them.
    pub(super) own: BTreeMap<String, CustodianId>,
    /// The holding each account on file is paid for, and for each holding
    /// the first of those it shares an account with, directly or through
    /// others: money paid to one account is paid to one party.
    pub(super) paid_at: BTreeMap<String, InstrumentId>,
    pub(super) one: BTreeMap<InstrumentId, InstrumentId>,
}

impl Ends {
    pub(super) fn of(world: &World, cell: CellId) -> Ends {
        let own = world
            .accounts
            .iter()
            .filter(|(_, (whose, _))| *whose == cell);
        let mut paid_at: BTreeMap<String, InstrumentId> = BTreeMap::new();
        let mut one: BTreeMap<InstrumentId, InstrumentId> = BTreeMap::new();
        for (id, holding) in &world.private {
            one.insert(*id, *id);
            for account in &holding.pay_to {
                let there = *paid_at.entry(account.clone()).or_insert(*id);
                let (here, there) = (one[id], one[&there]);
                let (first, other) = (here.min(there), here.max(there));
                for joined in one.values_mut().filter(|j| **j == other) {
                    *joined = first;
                }
            }
        }
        let client = world.clients.get(&cell);
        Ends {
            cell,
            client: client.map(|c| plain(&c.name)).unwrap_or_default(),
            name: client.map(|c| spelled(&c.name)).unwrap_or_default(),
            own: own
                .map(|(account, (_, at))| match &iban::found(account).valid[..] {
                    [iban] => (iban.clone(), *at),
                    _ => (plain(account), *at),
                })
                .collect(),
            paid_at,
            one,
        }
    }

    /// How much `reading` pays, and to whom, if it sends money out. `brief`
    /// has the accounts its notice names.
    pub(super) fn payees(&self, reading: &Event, brief: &Value) -> Option<(Money, BTreeSet<End>)> {
        match reading {
            Event::CapitalCall { fund, amount, .. } => {
                let asked = brief["asks_payment_to"].as_array().into_iter().flatten();
                let asked = asked.filter_map(Value::as_str);
                let mut to: BTreeSet<End> = asked.map(|account| self.end(account)).collect();
                if to.is_empty() {
                    to.insert(End::Holding(self.one_holding(*fund)));
                }
                Some((*amount, to))
            }
            Event::Fee { amount, .. } => Some((*amount, BTreeSet::from([End::Unnamed]))),
            _ => None,
        }
    }

    /// Whose account this is.
    pub(super) fn end(&self, account: &str) -> End {
        let plain = plain(account);
        if let Some(at) = self.own.get(&plain) {
            return End::Client(*at);
        }
        match self.paid_at.get(&plain) {
            Some(holding) => End::Holding(self.one_holding(*holding)),
            None => End::Account(plain),
        }
    }

    /// Whose accounts are named in what a statement says of the other end,
    /// or that itself where none is.
    pub(super) fn named_in(&self, said: &str) -> Vec<End> {
        let ibans = iban::found(said).valid;
        let (own, others): (Vec<End>, Vec<End>) = ibans
            .iter()
            .map(|account| self.end(account))
            .partition(|end| matches!(end, End::Client(_)));
        if !others.is_empty() {
            return others
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
        }
        // The longest, since one account may begin as another does.
        let word = self.own.iter().filter(|(own, _)| has_word(said, own));
        let word = word.max_by_key(|(own, _)| own.len());
        let (account, at) = match (&own[..], word) {
            ([own, ..], _) => (ibans[0].as_str(), own.clone()),
            ([], Some((account, at))) => (account.as_str(), End::Client(*at)),
            ([], None) => return vec![self.end(said)],
        };
        // "Kunde A, auf Konto NP-1" says where it went and who paid it.
        let mut rest = plain(said).replacen(account, "", 1);
        for word in [&*self.client, "IBAN", "KONTO"] {
            rest = rest.replacen(word, "", 1);
        }
        if rest.chars().any(char::is_alphanumeric) {
            vec![at, End::Account(plain(said))]
        } else {
            vec![at]
        }
    }

    /// Whether what a statement says has an account of the client's anywhere
    /// in it, if only as a part of something longer, or every word of their
    /// name. Less than three characters are no account.
    pub(super) fn mentions(&self, said: &str) -> bool {
        let named = names(&spelled(said), &self.name);
        let said = plain(said);
        let mut own = self.own.keys().filter(|own| own.chars().count() >= 3);
        named || own.any(|own| said.contains(own.as_str()))
    }

    pub(super) fn one_holding(&self, fund: InstrumentId) -> InstrumentId {
        self.one.get(&fund).copied().unwrap_or(fund)
    }
}

/// The letters and digits of `account`, in capitals. Statements write one
/// account in many ways.
pub(super) fn plain(account: &str) -> String {
    let plain: String = account
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect();
    if plain.is_empty() {
        account.to_owned()
    } else {
        plain
    }
}

/// The words of `text` in capitals and without accents.
pub(super) fn spelled(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    for c in text.chars().flat_map(char::to_uppercase) {
        let last = words.last_mut().expect("there is one from the start");
        match c {
            'Æ' => last.push_str("AE"),
            'Œ' => last.push_str("OE"),
            'ẞ' => last.push_str("SS"),
            '\u{300}'..='\u{36f}' => {}
            c if c.is_alphanumeric() => last.push(without_accent(c)),
            _ if last.is_empty() => {}
            _ => words.push(String::new()),
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// A capital of the Latin alphabet without what is written over, under or
/// through it, and any other letter as it is.
fn without_accent(c: char) -> char {
    const LETTERS: [(char, &str); 19] = [
        ('A', "ÀÁÂÃÄÅĀĂĄǍ"),
        ('C', "ÇĆĈĊČ"),
        ('D', "ÐĎĐ"),
        ('E', "ÈÉÊËĒĔĖĘĚ"),
        ('G', "ĜĞĠĢ"),
        ('H', "ĤĦ"),
        ('I', "ÌÍÎÏĨĪĬĮİ"),
        ('J', "Ĵ"),
        ('K', "Ķ"),
        ('L', "ĹĻĽĿŁ"),
        ('N', "ÑŃŅŇ"),
        ('O', "ÒÓÔÕÖØŌŎŐƠ"),
        ('R', "ŔŖŘ"),
        ('S', "ŚŜŞŠȘ"),
        ('T', "ŢŤŦȚ"),
        ('U', "ÙÚÛÜŨŪŬŮŰŲƯ"),
        ('W', "Ŵ"),
        ('Y', "ÝŶŸ"),
        ('Z', "ŹŻŽ"),
    ];
    match c {
        c if c.is_ascii() => c,
        // Vietnamese has its own.
        '\u{1ea0}'..='\u{1eb7}' => 'A',
        '\u{1eb8}'..='\u{1ec7}' => 'E',
        '\u{1ec8}'..='\u{1ecb}' => 'I',
        '\u{1ecc}'..='\u{1ee3}' => 'O',
        '\u{1ee4}'..='\u{1ef1}' => 'U',
        '\u{1ef2}'..='\u{1ef9}' => 'Y',
        c => {
            let plain = LETTERS.iter().find(|(_, with)| with.contains(c));
            plain.map_or(c, |(plain, _)| *plain)
        }
    }
}

/// `word` without the second letter of those that some banks write as two:
/// Ä is A or AE and Å is A or AA, and a name can come in either way. An E of
/// its own after one goes as well, so Rüegg is RUGG and so is RUEEGG.
pub(super) fn as_one_letter(word: &str) -> String {
    let mut one = String::with_capacity(word.len());
    for c in word.chars() {
        match (one.chars().next_back(), c) {
            (Some('A' | 'O' | 'U'), 'E') | (Some('A'), 'A') => {}
            _ => one.push(c),
        }
    }
    one
}

/// Whether `text` has every word of `name`, both as [`spelled`] writes them.
/// Banks put blanks where there are none and leave out others, so the whole
/// name may stand anywhere, and so may each word of four letters or more.
fn names(text: &[String], name: &[String]) -> bool {
    let run = text.concat();
    let run_as_one = as_one_letter(&run);
    let stands = |word: &str, run: &str| word.chars().count() >= 4 && run.contains(word);
    let within = |word: &str| stands(word, &run) || stands(&as_one_letter(word), &run_as_one);
    let alone = |word: &str| {
        let one = as_one_letter(word);
        text.iter().any(|said| as_one_letter(said) == one)
    };
    let whole = name.concat();
    !name.is_empty() && (within(&whole) || name.iter().all(|word| alone(word) || within(word)))
}

/// Whether `account`, as [`plain`] writes it, stands in `text` by itself and
/// not as a part of a longer number. Less than three characters are none.
pub(super) fn has_word(text: &str, account: &str) -> bool {
    let apart = |c: char| !c.is_alphanumeric() && c != '-';
    let words: Vec<String> = text
        .split(apart)
        .map(|word| word.chars().filter(|c| c.is_alphanumeric()))
        .map(|word| word.flat_map(char::to_uppercase).collect())
        .collect();
    account.chars().count() >= 3
        && (0..words.len()).any(|first| {
            let mut left = account;
            for word in &words[first..] {
                match left.strip_prefix(word.as_str()) {
                    Some("") => return true,
                    Some(rest) => left = rest,
                    None => return false,
                }
            }
            false
        })
}
