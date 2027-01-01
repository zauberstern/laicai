//! Checks the numbers in an agent's prose against figures served to it with
//! receipts.
//!
//! A number is backed if it equals a fact after rounding to the precision
//! written: `4,2 Mio. €` renders `4 213 775,12`, `4,3 Mio. €` does not.
//! `1.234` is read both as a German and as an American would, and either will
//! do; `1,2,3` is skipped. The kind has to agree too: a percentage is backed
//! only by a ratio, an amount only by one in its currency. Otherwise a few
//! hundred figures would back almost anything.
//!
//! [`check_draft`] allows a letter three things more: `€985,000` may be
//! rounded to its zeros, down to two digits and for money of five digits or
//! more; a share may be rounded from the hundredth of a percent; and digits
//! in a name, as in `S&P 500`, are the name's.
//!
//! Identifiers and years are skipped, unless a currency stands beside them.
//! Dates are found by [`dates`].

use core::ops::{Range, RangeInclusive};

use laicai_core::money::div_round;
use laicai_core::{Currency, Money, Ppb, Rounding, Units};

/// An exact decimal: `mantissa / 10^exponent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Decimal {
    /// Signed digits.
    pub mantissa: i128,
    /// Number of digits after the decimal point.
    pub exponent: u32,
}

impl Decimal {
    /// `mantissa / 10^exponent`.
    pub const fn new(mantissa: i128, exponent: u32) -> Self {
        Self { mantissa, exponent }
    }

    /// Whether the two are the same number, however many zeros each
    /// was written with.
    fn equals(self, other: Decimal) -> bool {
        let e = self.exponent.max(other.exponent);
        self.at(e).is_some() && self.at(e) == other.at(e)
    }

    fn at(self, exponent: u32) -> Option<i128> {
        self.mantissa
            .checked_mul(10i128.checked_pow(exponent.checked_sub(self.exponent)?)?)
    }

    /// `self + other`, exactly.
    #[must_use]
    pub fn checked_add(self, other: Decimal) -> Option<Decimal> {
        let e = self.exponent.max(other.exponent);
        Some(Decimal::new(self.at(e)?.checked_add(other.at(e)?)?, e))
    }

    /// `self - other`, exactly.
    #[must_use]
    pub fn checked_sub(self, other: Decimal) -> Option<Decimal> {
        let e = self.exponent.max(other.exponent);
        Some(Decimal::new(self.at(e)?.checked_sub(other.at(e)?)?, e))
    }

    /// `self / other` to `places` decimal places, rounded half to even.
    /// `None` if `other` is not positive or the figures are too large.
    #[must_use]
    pub fn ratio(self, other: Decimal, places: u32) -> Option<Decimal> {
        let e = self.exponent.max(other.exponent);
        let (n, d) = (self.at(e)?, other.at(e)?);
        if d <= 0 {
            return None;
        }
        let n = n.checked_mul(10i128.checked_pow(places)?)?;
        Some(Decimal::new(div_round(n, d, Rounding::HalfEven), places))
    }

    /// The same value with `places` fewer decimal places: `0.0421` shifted
    /// by two is `4.21`. For showing a fraction as a percentage.
    #[must_use]
    pub fn shifted(self, places: u32) -> Option<Decimal> {
        Some(Decimal::new(
            self.mantissa,
            self.exponent.checked_sub(places)?,
        ))
    }
}

impl core::fmt::Display for Decimal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let digits = self.mantissa.unsigned_abs().to_string();
        let places = self.exponent as usize;
        let sign = if self.mantissa < 0 { "-" } else { "" };
        if places == 0 {
            return write!(f, "{sign}{digits}");
        }
        let digits = format!("{digits:0>width$}", width = places + 1);
        let (whole, fraction) = digits.split_at(digits.len() - places);
        write!(f, "{sign}{whole}.{fraction}")
    }
}

/// What a figure measures. A claim must agree with its fact in kind as
/// well as in value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// An amount of money in one currency.
    Money(Currency),
    /// A share, rate or return: what a percent sign is put after.
    Ratio,
    /// A count, a number of units, or anything else.
    Plain,
}

/// A figure the checker may rely on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fact {
    /// The exact value.
    pub value: Decimal,
    /// What it measures.
    pub kind: Kind,
}

impl From<Money> for Fact {
    fn from(m: Money) -> Self {
        Fact {
            value: Decimal::new(m.minor(), u32::from(m.currency().exponent())),
            kind: Kind::Money(m.currency()),
        }
    }
}

impl From<Ppb> for Fact {
    fn from(p: Ppb) -> Self {
        Fact {
            value: Decimal::new(i128::from(p.0), 9),
            kind: Kind::Ratio,
        }
    }
}

impl From<Units> for Fact {
    fn from(u: Units) -> Self {
        Fact::from(Decimal::new(u.0, 6))
    }
}

impl From<i64> for Fact {
    fn from(n: i64) -> Self {
        Fact::from(Decimal::new(i128::from(n), 0))
    }
}

impl From<Decimal> for Fact {
    fn from(value: Decimal) -> Self {
        Fact {
            value,
            kind: Kind::Plain,
        }
    }
}

/// One number found in the text, with the fact that backs it, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Byte range of the number (with its unit and currency, if any).
    pub span: Range<usize>,
    /// The fact this number is an honest rendering of, or `None`.
    pub backed_by: Option<Fact>,
}

/// Every quantity in `text`, each checked against `facts`.
pub fn check(text: &str, facts: &[Fact]) -> Vec<Finding> {
    findings(text, facts, Token::backed_by)
}

/// Every quantity in the draft of a letter, checked against `facts` with the
/// allowances a letter needs. A number that is part of one of `names`, or
/// that comes from one, such as `0193`, is not a quantity, nor is one in a date
/// with its month in words.
pub fn check_draft(text: &str, facts: &[Fact], names: &[&str]) -> Vec<Finding> {
    let taken = names.iter().flat_map(|name| places(text, name));
    let taken: Vec<Range<usize>> = taken
        .chain(letter_dates(text).into_iter().map(|(span, _)| span))
        .collect();
    let padded: Vec<&str> = names
        .iter()
        .flat_map(|name| name.split(|c: char| !c.is_alphanumeric()))
        .filter(|word| is_padded(word))
        .collect();
    findings(text, facts, |token, facts| {
        token
            .backed_by(facts)
            .or_else(|| token.loosely_backed_by(facts))
    })
    .into_iter()
    .filter(|f| {
        !padded.contains(&&text[f.span.clone()])
            && !taken
                .iter()
                .any(|name| name.start <= f.span.start && f.span.end <= name.end)
    })
    .collect()
}

/// What a sentence says of time. Dates are `yyyymmdd`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Days {
    /// The dates in it, each once, in sequence.
    pub days: Vec<u32>,
    /// Two dates with no figure between them, the earlier first: `from the
    /// tenth to the twentieth it returned 4 %`, but not `on the tenth it was 4 %
    /// and on the twentieth 5 %`.
    pub periods: Vec<(u32, u32)>,
    /// The same, and what `since the tenth` and `until the twentieth` leave
    /// open: from the beginning, 0, or to the end, [`u32::MAX`].
    pub spans: Vec<(u32, u32)>,
    /// Whether it speaks of today without a date.
    pub now: bool,
}

impl Days {
    fn of(said: &str, names: &[&str]) -> Days {
        // Or longer: `aktuelle`, `heutigen`.
        const NOW: [&str; 11] = [
            "today",
            "current",
            "heut",
            "jetzt",
            "aktuell",
            "derzeit",
            "momentan",
            "zurzeit",
            "inzwischen",
            "mittlerweile",
            "gegenwärtig",
        ];
        let dates = letter_dates(said);
        let mut all = Days {
            days: dates.iter().map(|(_, day)| *day).collect(),
            ..Days::default()
        };
        if all.days.is_empty() {
            return all;
        }
        all.days.sort_unstable();
        all.days.dedup();
        for two in dates.windows(2) {
            if let [(one, from), (other, to)] = two
                && from != to
                && check_draft(&said[one.end..other.start], &[], names).is_empty()
            {
                all.periods.push((*from.min(to), *from.max(to)));
            }
        }
        all.spans.clone_from(&all.periods);
        for (at, day) in &dates {
            match opens(&said[..at.start]) {
                Some(Open::After) => all.spans.push((*day, u32::MAX)),
                Some(Open::Before) => all.spans.push((0, *day)),
                None => {}
            }
        }
        let mut words = said.split(|c: char| !c.is_alphanumeric());
        all.now = words.any(|word| {
            let word = word.to_lowercase();
            // No Nowak.
            word == "now" || NOW.iter().any(|now| word.starts_with(now))
        });
        all
    }
}

/// Which side of a date a sentence speaks of.
enum Open {
    Before,
    After,
}

/// What the words before a date say of it: `seit dem`, `by`.
fn opens(before: &str) -> Option<Open> {
    const AFTER: [&str; 5] = ["since", "after", "seit", "ab", "nach"];
    const BEFORE: [&str; 8] = [
        "by", "until", "to", "through", "before", "bis", "vor", "till",
    ];
    let words = before.rsplit(|c: char| !c.is_alphanumeric());
    let mut words = words.filter(|word| !word.is_empty());
    let word = words.find(|word| !FILLERS.contains(word))?.to_lowercase();
    if AFTER.contains(&word.as_str()) {
        return Some(Open::After);
    }
    BEFORE.contains(&word.as_str()).then_some(Open::Before)
}

/// What may stand between such a word and its date.
const FILLERS: [&str; 7] = ["am", "zum", "dem", "den", "the", "on", "einschließlich"];

/// The figures in a draft that a fact backs, but none that `fits` what the same
/// sentence says of time, each with a fact it would be. A sentence without a
/// date is passed over, and so is a figure nothing backs.
pub fn out_of_place(
    text: &str,
    facts: &[Fact],
    names: &[&str],
    fits: impl Fn(&Fact, &Days) -> bool,
) -> Vec<(Range<usize>, Fact)> {
    let mut out = Vec::new();
    for sentence in sentences(text) {
        let said = &text[sentence.clone()];
        let days = Days::of(said, names);
        if days.days.is_empty() {
            continue;
        }
        let fitting: Vec<Fact> = facts.iter().filter(|f| fits(f, &days)).copied().collect();
        let backed = check_draft(said, &fitting, names);
        let fits = |span: &Range<usize>| {
            let mut backed = backed.iter().filter(|f| f.backed_by.is_some());
            backed.any(|f| f.span.start < span.end && span.start < f.span.end)
        };
        for found in check_draft(said, facts, names) {
            if let Some(fact) = found.backed_by
                && !fits(&found.span)
            {
                let (start, end) = (found.span.start, found.span.end);
                out.push((sentence.start + start..sentence.start + end, fact));
            }
        }
    }
    out
}

/// Where the sentences of `text` are, roughly: up to a line's end, or a stop
/// with a space and a capital after it. `Mio.` and its like stop nothing, nor
/// does one letter, as in `z. B.`, unless a word follows that begins a sentence.
/// Nor does a day before its month.
fn sentences(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, c) in text.char_indices() {
        let ends = c == '\n'
            || matches!(c, '.' | '!' | '?') && {
                // `(It was 410.) On`, `**410.** On`
                let rest = &text[at + c.len_utf8()..];
                let rest = rest.trim_start_matches([')', '*', '"', '”', '“', '»', '\'']);
                let next = rest.trim_start_matches(SPACES);
                let word = text[start..at]
                    .rsplit(|c: char| !c.is_alphanumeric())
                    .next();
                next.len() < rest.len()
                    && (next.starts_with(|c: char| c.is_uppercase()) || starts_with_a_date(next))
                    && (!word.is_some_and(is_short) || begins_a_sentence(next))
                    && !starts_with_a_month(next)
            };
        if ends {
            out.push(start..at + c.len_utf8());
            start = at + c.len_utf8();
        }
    }
    out.push(start..text.len());
    out
}

/// Words that end in a stop and no sentence.
const SHORT: [&str; 28] = [
    "Mio", "Mrd", "Tsd", "Mill", "ca", "approx", "Nr", "No", "bzw", "Dr", "Prof", "Mr", "Mrs",
    "Ms", "Hr", "Fr", "Co", "Inc", "Ltd", "St", "inkl", "exkl", "zzgl", "abzgl", "lt", "gem",
    "Fam", "Corp",
];

/// `Zum` in `3 Mio. Zum 30.09.`, which is no noun that is counted.
fn begins_a_sentence(text: &str) -> bool {
    const FIRST: [&str; 16] = [
        "Zum", "Am", "Im", "Bis", "Seit", "Per", "Der", "Die", "Das", "On", "At", "By", "In", "As",
        "Since", "The",
    ];
    let end = text.find(|c: char| !c.is_alphanumeric());
    FIRST.contains(&&text[..end.unwrap_or(text.len())])
}

fn is_short(word: &str) -> bool {
    let mut letters = word.chars();
    let one = letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none();
    one || SHORT.contains(&word)
}

/// `Juni` after `am 30.`, where the stop belongs to the day.
fn starts_with_a_month(text: &str) -> bool {
    let end = text.find(|c: char| !c.is_alphanumeric());
    month(&text[..end.unwrap_or(text.len())]).is_some()
}

/// `30.06.2026: 420`, where a sentence begins with its date.
fn starts_with_a_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    let iso = date_at(bytes, 0, [4, 2, 2], b'-');
    iso.or_else(|| date_at(bytes, 0, [2, 2, 4], b'.')).is_some()
}

/// `0193`: digits with a zero in front, as names have them and quantities
/// do not.
fn is_padded(word: &str) -> bool {
    word.len() > 1 && word.starts_with('0') && word.bytes().all(|c| c.is_ascii_digit())
}

fn findings(
    text: &str,
    facts: &[Fact],
    backing: impl Fn(&Token, &[Fact]) -> Option<Fact>,
) -> Vec<Finding> {
    let mut out = Vec::new();
    for token in tokens(text) {
        let backed_by = backing(&token, facts);
        // `240 000 Euro` is one amount, and `Position 3 500 EUR` may be
        // two numbers. Both are honest if every number in them is. Nobody
        // begins a number with `000`, so there `EUR 10 000` stays whole.
        if token.spaced && backed_by.is_none() && !zero_follows(&text[token.span.clone()]) {
            let parts: Vec<Finding> = tokens_of(&text[token.span.clone()], false)
                .iter()
                .map(|part| Finding {
                    span: token.span.start + part.span.start..token.span.start + part.span.end,
                    backed_by: backing(part, facts),
                })
                .collect();
            if parts.iter().all(|part| part.backed_by.is_some()) {
                out.extend(parts);
                continue;
            }
        }
        out.push(Finding {
            span: token.span,
            backed_by,
        });
    }
    out
}

/// Whether a space and then a zero stand in `text`.
fn zero_follows(text: &str) -> bool {
    text.split(SPACES).skip(1).any(|part| part.starts_with('0'))
}

/// Where `name` stands in `text` as a whole: not as part of a longer word
/// or a longer number.
fn places<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    text.match_indices(name).filter_map(|(at, _)| {
        let end = at + name.len();
        let alone = !text[..at].ends_with(char::is_alphanumeric)
            && !text[end..].starts_with(char::is_alphanumeric)
            && !goes_on(&text[end..]);
        alone.then_some(at..end)
    })
}

/// Whether a number that seemed to end goes on: `.5`, `,000`.
fn goes_on(rest: &str) -> bool {
    rest.strip_prefix(['.', ',', '\''])
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// The findings no fact backs. An empty result is the only good answer.
pub fn unsupported(text: &str, facts: &[Fact]) -> Vec<Range<usize>> {
    check(text, facts)
        .into_iter()
        .filter(|f| f.backed_by.is_none())
        .map(|f| f.span)
        .collect()
}

/// Whether `text`, taken whole, is one figure that says exactly `fact`,
/// without rounding. For holding a reading against the place in the document
/// it claims to come from.
pub fn states(text: &str, fact: Fact) -> bool {
    let text = text.trim_matches(SPACES);
    match tokens(text).as_slice() {
        [token] => {
            !token.spaced
                && token.span == (0..text.len())
                && token.wants.agrees(fact.kind)
                && token.readings.iter().any(|r| r.value.equals(fact.value))
        }
        _ => false,
    }
}

/// An amount of money found in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Amount {
    /// Where it stands, currency included.
    pub span: Range<usize>,
    /// How much.
    pub value: Decimal,
    /// In what.
    pub currency: Currency,
}

/// Every amount of money in `text` that can be read only one way, since a
/// wrong guess becomes a booking. Left out are `1.234 EUR`, which means two
/// things in two countries, `2024 USD`, which may be a year and a heading,
/// and `10 500,00 EUR`, which may be ten of something.
pub fn amounts(text: &str) -> Vec<Amount> {
    tokens(text)
        .into_iter()
        .filter(|token| !token.like_a_year && !token.spaced && !cut_short(text, &token.span))
        .filter_map(|token| match (token.wants, token.readings.as_slice()) {
            (Wants::Money(currency), [only]) => Some(Amount {
                span: token.span,
                value: only.value,
                currency,
            }),
            _ => None,
        })
        .collect()
}

/// What the text around a number says it measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wants {
    /// A percent sign or basis points followed it.
    Ratio,
    /// A currency stood next to it.
    Money(Currency),
    /// Nothing said.
    Anything,
}

impl Wants {
    fn agrees(self, kind: Kind) -> bool {
        match self {
            Wants::Ratio => kind == Kind::Ratio,
            Wants::Money(currency) => kind == Kind::Money(currency),
            Wants::Anything => true,
        }
    }
}

/// One way to read a token: its value, and the width of rounding it implies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reading {
    value: Decimal,
    /// One unit in the last place shown, at the same scale as `value`.
    ulp: Decimal,
}

impl Reading {
    /// This reading as rounded to the zeros it ends in, if it is a whole
    /// number of five digits or more. Two digits always count as meant.
    fn to_its_zeros(self) -> Option<Reading> {
        let digits = self.value.mantissa.unsigned_abs();
        if self.value.exponent != 0 || self.ulp != Decimal::new(1, 0) || digits < 10_000 {
            return None;
        }
        let mut ulp = 1;
        while ulp <= digits / 100 && digits.is_multiple_of(ulp * 10) {
            ulp *= 10;
        }
        Some(Reading {
            ulp: Decimal::new(i128::try_from(ulp).ok()?, 0),
            ..self
        })
    }

    /// Whether rounding `fact` to this reading's precision could yield it.
    /// Exactly on the half, only away from zero or to the even digit: `4,3`
    /// is an honest 4.25 and not an honest 4.35.
    fn admits(&self, fact: Decimal) -> bool {
        let e = fact
            .exponent
            .max(self.value.exponent)
            .max(self.ulp.exponent);
        let (Some(f), Some(v), Some(u)) = (fact.at(e), self.value.at(e), self.ulp.at(e)) else {
            return false;
        };
        // How much further from zero the fact is than the reading.
        let towards = if v == 0 { f.signum() } else { v.signum() };
        let Some(twice) = f.checked_sub(v).and_then(|d| d.checked_mul(2 * towards)) else {
            return false;
        };
        if twice.abs() < u {
            return true;
        }
        let shown_digit_is_even = (v / u) % 2 == 0;
        twice == -u || (twice == u && shown_digit_is_even)
    }
}

struct Token {
    span: Range<usize>,
    readings: Vec<Reading>,
    wants: Wants,
    /// An amount, by its currency, that could be a year all the same.
    like_a_year: bool,
    /// No unit says how many digits are meant: `985,000`, not `0.985 million`.
    written_out: bool,
    /// Its thousands are set apart by spaces, or it is two numbers.
    spaced: bool,
}

impl Token {
    /// The fact this is an honest rendering of, at the precision shown.
    fn backed_by(&self, facts: &[Fact]) -> Option<Fact> {
        self.find(facts, |reading, fact| reading.admits(fact.value))
    }

    /// The same, by the allowances of [`check_draft`].
    fn loosely_backed_by(&self, facts: &[Fact]) -> Option<Fact> {
        let written_out = self.written_out && matches!(self.wants, Wants::Money(_));
        self.find(facts, |reading, fact| {
            (written_out && reading.to_its_zeros().is_some_and(|r| r.admits(fact.value)))
                || (fact.kind == Kind::Ratio
                    && as_served(fact.value).is_some_and(|served| reading.admits(served)))
        })
    }

    fn find(&self, facts: &[Fact], admits: impl Fn(&Reading, Fact) -> bool) -> Option<Fact> {
        let t = self;
        t.readings.iter().find_map(|r| {
            facts
                .iter()
                .copied()
                .find(|f| t.wants.agrees(f.kind) && admits(r, *f))
        })
    }
}

/// A ratio as answers show it: to the hundredth of a percent.
fn as_served(ratio: Decimal) -> Option<Decimal> {
    ratio.ratio(Decimal::new(1, 0), 4)
}

fn tokens(text: &str) -> Vec<Token> {
    tokens_of(text, true)
}

/// Every number in `text`. `grouped` says whether spaces may set the
/// thousands of an amount apart.
fn tokens_of(text: &str, grouped: bool) -> Vec<Token> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if is_word(b[i]) {
            // An identifier such as `DE0005140008` or `Q3`: digits inside a
            // word are part of its name, not a quantity.
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            continue;
        }
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        // `.5` and `,5`: a fraction written without its zero.
        let bare = i > 0
            && matches!(b[i - 1], b'.' | b',')
            && (i < 2 || matches!(b[i - 2], b' ' | b'(' | b'-' | b'\n' | b'\t'));
        let mut start = if bare { i - 1 } else { i };
        let negative = minus_before(text, start).inspect(|s| start = *s).is_some();
        // Digits and the separators between them.
        let mut j = i;
        while j < b.len()
            && (b[j].is_ascii_digit()
                || (matches!(b[j], b'.' | b',' | b'\'')
                    && b.get(j + 1).is_some_and(u8::is_ascii_digit)))
        {
            j += 1;
        }
        let whole = (grouped && !bare)
            .then(|| spaced_thousands(text, start, i, j))
            .flatten();
        let spaced = whole.is_some();
        j = whole.unwrap_or(j);
        let body = if bare {
            format!("0{}", &text[i - 1..j])
        } else {
            text[i..j].replace(SPACES, "")
        };
        let body = body.as_str();
        let unit = unit_after(text, j);
        let (scale, unit_end) = (unit.scale, unit.end);
        let glued = unit_end == j && b.get(j).is_some_and(|c| is_word(*c) || *c == b'-');
        let like_a_year = is_year(body, scale, unit_end != j);
        let taken = out.last().map_or(0, |t: &Token| t.span.end);
        let year = like_a_year && !has_currency(text, start, j, taken);
        if glued || is_date(body) || year {
            i = j.max(i + 1);
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-') {
                i += 1;
            }
            continue;
        }
        let mut readings = readings(body, negative, scale);
        // Accountants write a negative in brackets. So do people adding an
        // aside. Both readings stand, as with the decimal point.
        if !negative && start > 0 && b[start - 1] == b'(' && b.get(unit_end) == Some(&b')') {
            for r in readings.clone() {
                let negated = Reading {
                    value: Decimal::new(-r.value.mantissa, r.value.exponent),
                    ..r
                };
                if !readings.contains(&negated) {
                    readings.push(negated);
                }
            }
        }
        let mut end = unit_end;
        let wants = if scale < 0 {
            Wants::Ratio
        } else if let Some(currency) = unit.currency {
            Wants::Money(currency)
        } else if let Some((currency, after)) = currency_after(text, unit_end) {
            end = after;
            Wants::Money(currency)
        } else if let Some((currency, before)) = currency_before(text, start) {
            start = before;
            Wants::Money(currency)
        } else {
            Wants::Anything
        };
        if !readings.is_empty() {
            out.push(Token {
                span: start..end,
                readings,
                wants,
                like_a_year,
                written_out: scale == 0,
                spaced,
            });
        }
        i = end.max(j);
    }
    out
}

/// Where an amount at `i..j` ends if spaces set its thousands apart, as in
/// `1 234 567,89 EUR`. Only money is read so: a row of numbers is a row.
fn spaced_thousands(text: &str, start: usize, i: usize, j: usize) -> Option<usize> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    if j - i > 3 || digits(&text[i..j]) != j - i {
        return None;
    }
    let mut end = j;
    while let Some(rest) = text[end..].strip_prefix(SPACES)
        && digits(rest) == 3
    {
        end = text.len() - rest.len() + 3;
    }
    if end == j {
        return None;
    }
    if let Some(cents) = text[end..].strip_prefix(['.', ','])
        && digits(cents) > 0
    {
        end = text.len() - cents.len() + digits(cents);
    }
    if goes_on(&text[end..]) {
        return None;
    }
    let unit = unit_after(text, end);
    let money = unit.currency.is_some()
        || currency_after(text, unit.end).is_some()
        || currency_before(text, start).is_some();
    money.then_some(end)
}

/// Whether the number at `span` could be the end or the beginning of one
/// whose thousands are set apart by a gap of any kind or length.
fn cut_short(text: &str, span: &Range<usize>) -> bool {
    let first = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let last = |s: &str| s.bytes().rev().take_while(u8::is_ascii_digit).count();
    // Up to three digits, and not the end of a date or of a decimal.
    let head = |s: &str| {
        let n = last(s);
        (1..=3).contains(&n) && !s[..s.len() - n].ends_with(['.', ',', '-', '/', '\''])
    };
    let (before, amount, after) = (&text[..span.start], &text[span.clone()], &text[span.end..]);
    let (left, right) = (before.trim_end(), after.trim_start());
    (left.len() < before.len() && first(amount) == 3 && head(left))
        || (right.len() < after.len() && first(right) == 3 && head(amount))
}

struct Unit {
    /// The power of ten the unit applies: `%` is `-2`, a million `+6`.
    scale: i32,
    /// Where the unit ends; where the number ends if there is none.
    end: usize,
    /// The currency the unit implies, as `TEUR` does.
    currency: Option<Currency>,
}

/// The unit written after a number, if any.
fn unit_after(text: &str, j: usize) -> Unit {
    const EUR: Option<Currency> = Some(Currency::EUR);
    const UNITS: [(&str, i32, Option<Currency>); 29] = [
        ("%", -2, None),
        ("Prozent", -2, None),
        ("percent", -2, None),
        ("per cent", -2, None),
        ("Basispunkte", -4, None),
        ("basis points", -4, None),
        ("bps", -4, None),
        ("bp", -4, None),
        ("Bp", -4, None),
        ("Milliarden", 9, None),
        ("Milliarde", 9, None),
        ("Mrd.", 9, None),
        ("Mrd", 9, None),
        ("billion", 9, None),
        ("bn", 9, None),
        ("Millionen", 6, None),
        ("Million", 6, None),
        ("Mio.", 6, None),
        ("Mio", 6, None),
        ("million", 6, None),
        ("TEUR", 3, EUR),
        ("T€", 3, EUR),
        ("Tausend", 3, None),
        ("thousand", 3, None),
        ("Tsd.", 3, None),
        ("Tsd", 3, None),
        ("k", 3, None),
        ("m", 6, None),
        ("M", 6, None),
    ];
    let rest = &text[j..];
    let trimmed = rest.trim_start_matches(SPACES);
    let gap = rest.len() - trimmed.len();
    for (word, scale, currency) in UNITS {
        if let Some(after) = trimmed.strip_prefix(word) {
            let boundary = word.ends_with(['.', '%', '€'])
                || !after.starts_with(|c: char| c.is_alphanumeric());
            // One letter is a unit only hard against its number: `5k`, `4.2m`.
            if boundary && (word.len() > 1 || word == "%" || gap == 0) {
                return Unit {
                    scale,
                    end: j + gap + word.len(),
                    currency,
                };
            }
        }
    }
    Unit {
        scale: 0,
        end: j,
        currency: None,
    }
}

/// What may stand between a number and its unit or currency.
const SPACES: [char; 3] = [' ', '\u{a0}', '\u{202f}'];

/// How people write a currency next to an amount.
const CURRENCY_WORDS: [(&str, Currency); 9] = [
    ("€", Currency::EUR),
    ("Euro", Currency::EUR),
    ("euros", Currency::EUR),
    ("$", Currency::USD),
    ("US-Dollar", Currency::USD),
    ("dollars", Currency::USD),
    ("£", Currency::GBP),
    ("Franken", Currency::CHF),
    ("francs", Currency::CHF),
];

/// A currency written after position `at`, and where it ends.
fn currency_after(text: &str, at: usize) -> Option<(Currency, usize)> {
    let rest = &text[at..];
    let trimmed = rest.trim_start_matches(SPACES);
    let gap = rest.len() - trimmed.len();
    let whole_word = |after: &str| !after.starts_with(|c: char| c.is_alphanumeric());
    for (word, currency) in CURRENCY_WORDS {
        if let Some(after) = trimmed.strip_prefix(word)
            && (!word.is_ascii() || whole_word(after))
        {
            return Some((currency, at + gap + word.len()));
        }
    }
    let code = trimmed.get(..3)?;
    let currency = Currency::from_code(code)?;
    whole_word(&trimmed[3..]).then_some((currency, at + gap + 3))
}

/// A currency written before position `at`, and where it starts.
fn currency_before(text: &str, at: usize) -> Option<(Currency, usize)> {
    let before = text[..at].trim_end_matches(SPACES);
    for (word, currency) in CURRENCY_WORDS {
        // Only the symbols are written in front: `€ 5`, `$5`.
        if (!word.is_ascii() || word == "$")
            && let Some(rest) = before.strip_suffix(word)
        {
            return Some((currency, rest.len()));
        }
    }
    let start = before.len().checked_sub(3)?;
    let code = before.get(start..)?;
    let currency = Currency::from_code(code)?;
    let whole_word = !before[..start].ends_with(|c: char| c.is_alphanumeric());
    whole_word.then_some((currency, start))
}

/// Every calendar date in `text`, as `yyyymmdd`, written `30.06.2025` or
/// `2025-06-30`. Left out are dates that never happened and two-digit years.
pub fn dates(text: &str) -> Vec<(Range<usize>, u32)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let date =
            date_at(bytes, at, [4, 2, 2], b'-').or_else(|| date_at(bytes, at, [2, 2, 4], b'.'));
        match date {
            Some((end, date)) => {
                out.push((at..end, date));
                at = end;
            }
            None => at += 1,
        }
    }
    out
}

/// Every calendar date in the draft of a letter: what [`dates`] finds, `5.1.2026`,
/// dates with the month in words, `30. Juni 2026` or `June 30, 2026`, and a day
/// that leaves its year to the date it leads to, `31.05. bis 30.06.2026`.
/// `05/06/2026` is left out: it is one day in London and another in New York.
pub fn letter_dates(text: &str) -> Vec<(Range<usize>, u32)> {
    let mut out = dates(text);
    let mut words: Vec<(usize, &str)> = Vec::new();
    // `5.1.2026`, one digit or two.
    for (at, _) in text.match_indices(|c: char| c.is_ascii_digit()) {
        for widths in [[1, 1, 4], [1, 2, 4], [2, 1, 4]] {
            let date = date_at(text.as_bytes(), at, widths, b'.');
            let goes_on_from = |s: &str| s.ends_with(|c: char| c.is_ascii_digit() || c == '.');
            if let Some((end, date)) = date
                && years().contains(&(date / 10_000))
                && !goes_on_from(&text[..at])
            {
                out.push((at..end, date));
            }
        }
    }
    for (at, _) in text.match_indices(|c: char| c.is_alphanumeric()) {
        let begins = !text[..at].ends_with(char::is_alphanumeric);
        if begins {
            let rest = &text[at..];
            let end = rest.find(|c: char| !c.is_alphanumeric());
            words.push((at, &rest[..end.unwrap_or(rest.len())]));
        }
    }
    // `the 30th of June`
    words.retain(|(_, word)| *word != "of");
    let between = |a: &(usize, &str), b: &(usize, &str), stops: &[&str]| {
        let gap = text[a.0 + a.1.len()..b.0].trim_end_matches(SPACES);
        gap.len() < b.0 - a.0 - a.1.len() && stops.contains(&gap)
    };
    for three in words.windows(3) {
        let [first, second, last] = three else {
            continue;
        };
        // `June 30, 2500 shares` has no year in it.
        let year = (last.1.len() == 4).then(|| number(last.1)).flatten();
        let year = year.filter(|year| years().contains(year));
        let found = if between(first, second, &["", ".", " of"])
            && between(second, last, &["", ".", ","])
        {
            match (month(first.1), month(second.1)) {
                (Some(month), None) => day_of(second.1).map(|day| (month, day)),
                (None, Some(month)) => day_of(first.1).map(|day| (month, day)),
                _ => None,
            }
        } else {
            None
        };
        if let (Some(year), Some((month, day))) = (year, found)
            && exists(year, month, day)
        {
            let span = first.0..last.0 + last.1.len();
            out.push((span, year * 10_000 + month * 100 + day));
        }
    }
    let mut led_to = 0;
    while let Some((span, date)) = out.get(led_to) {
        if let Some(led) = leads_to(&text[..span.start], date / 100 % 100) {
            // `31 December to 30 June 2026` begins the year before, and
            // `30 September and 30 June 2026` are two days of one year.
            let after = !led.listed && led.month * 100 + led.day > date % 10_000;
            let year = date / 10_000 - u32::from(after);
            if exists(year, led.month, led.day) {
                out.push((led.at, year * 10_000 + led.month * 100 + led.day));
            }
        }
        led_to += 1;
    }
    out.sort_by_key(|(span, _)| span.start);
    out
}

/// A day that leaves its year to a later date.
struct Led {
    at: Range<usize>,
    month: u32,
    day: u32,
    /// Whether the two only stand side by side, and are no beginning and end.
    listed: bool,
}

/// A day without a year at the end of `text`, with a word after it that leads
/// to another date.
fn leads_to(text: &str, month_there: u32) -> Option<Led> {
    const LISTS: [&str; 4] = ["und", "sowie", "and", "&"];
    const LEADS: [&str; 9] = [
        "bis", "und", "sowie", "up to", "to", "until", "through", "and", "&",
    ];
    // Whoever writes `from 5 to 30 June` leaves out the month as well.
    const BEFORE: [&str; 13] = [
        "vom", "Vom", "von", "Von", "from", "From", "between", "Between", "zwischen", "Zwischen",
        "am", "Am", "the",
    ];
    let word_off = |text: &'_ str, words: &[&str]| -> Option<usize> {
        let text = text.trim_end_matches(SPACES);
        let mut ends = words.iter().filter_map(|word| text.strip_suffix(word));
        let ends = ends.find(|rest| !rest.ends_with(char::is_alphanumeric));
        ends.map(str::len)
    };
    let mut before = text.trim_end_matches(SPACES);
    while let Some(end) = word_off(before, &FILLERS) {
        before = before[..end].trim_end_matches(SPACES);
    }
    let bare = before.len() == text.trim_end_matches(SPACES).len();
    let mark = before.strip_suffix(['–', '-', ',', '/']).filter(|_| bare);
    before = match (mark, word_off(before, &LEADS)) {
        (Some(before), _) => before,
        (None, Some(end)) => &before[..end],
        (None, None) => return None,
    };
    let day = before.trim_end_matches(SPACES);
    if mark.is_none() && before.len() == day.len() {
        return None;
    }
    let mark = text[before.len()..].trim_start_matches(SPACES);
    let listed = mark.starts_with([',', '/']) || LISTS.iter().any(|word| mark.starts_with(word));
    let led = |start: usize, month, day_of_it| {
        let ahead = &text[..start];
        let ahead = word_off(ahead, &["the", "dem"]).map_or(ahead, |end| &ahead[..end]);
        let range = ["between", "Between", "zwischen", "Zwischen"];
        Led {
            at: start..day.len(),
            month,
            day: day_of_it,
            listed: listed && word_off(ahead, &range).is_none(),
        }
    };
    let start_of = |s: &str| {
        let cut = s.trim_end_matches(char::is_alphanumeric);
        (cut.len() < s.len()).then_some(cut.len())
    };
    if let Some(numbers) = day.strip_suffix('.') {
        // `31.05.`
        let month = start_of(numbers)?;
        if let Some(first) = numbers[..month].strip_suffix('.')
            && let Some(start) = start_of(first)
            && let (Some(d), Some(m)) = (day_of(&first[start..]), number(&numbers[month..]))
            && numbers.len() - month < 3
            && !text[..start].ends_with(['.', ','])
        {
            return Some(led(start, m, d));
        }
    }
    // `vom 5. bis 30. Juni 2026`
    let bare = day.strip_suffix('.').unwrap_or(day);
    if let Some(start) = start_of(bare)
        && let Some(d) = day_of(&bare[start..])
        && word_off(&bare[..start], &BEFORE).is_some_and(|end| end < start)
    {
        return Some(led(start, month_there, d));
    }
    let second = start_of(day)?;
    let gap = day[..second].trim_end_matches(SPACES);
    let first_end = gap
        .strip_suffix(" of")
        .or(gap.strip_suffix('.'))
        .unwrap_or(gap);
    let first = start_of(first_end)?;
    let (one, other) = (&first_end[first..], &day[second..]);
    let (m, d) = match (month(one), month(other)) {
        (Some(m), None) => (m, day_of(other)?),
        (None, Some(m)) => (m, day_of(one)?),
        _ => return None,
    };
    Some(led(first, m, d))
}

/// The years a letter may speak of.
fn years() -> RangeInclusive<u32> {
    1900..=2100
}

fn number(word: &str) -> Option<u32> {
    let digits = word.bytes().all(|c| c.is_ascii_digit());
    digits.then(|| word.parse().ok()).flatten()
}

/// `30` and `30th`.
fn day_of(word: &str) -> Option<u32> {
    let bare = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|end| word.strip_suffix(end));
    let bare = bare.unwrap_or(word);
    (bare.len() < 3).then(|| number(bare)).flatten()
}

/// The month a word names in English or German, in full or by three letters.
fn month(word: &str) -> Option<u32> {
    const MONTHS: [&[&str]; 12] = [
        &["january", "januar", "jänner", "jan"],
        &["february", "februar", "feb"],
        &["march", "märz", "mar", "mär"],
        &["april", "apr"],
        &["may", "mai"],
        &["june", "juni", "jun"],
        &["july", "juli", "jul"],
        &["august", "aug"],
        &["september", "sept", "sep"],
        &["october", "oktober", "oct", "okt"],
        &["november", "nov"],
        &["december", "dezember", "dec", "dez"],
    ];
    let word = word.to_lowercase();
    let mut all = (1..).zip(MONTHS);
    all.find_map(|(n, names)| names.contains(&word.as_str()).then_some(n))
}

/// A date starting at `at`: three runs of digits of the given `widths`,
/// `sep` between them, the four-digit run being the year, and nothing
/// alphanumeric touching either end.
fn date_at(bytes: &[u8], at: usize, widths: [usize; 3], sep: u8) -> Option<(usize, u32)> {
    let touching = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_alphanumeric);
    if at > 0 && touching(at - 1) {
        return None;
    }
    let mut parts = [0u32; 3];
    let mut i = at;
    for (n, width) in widths.into_iter().enumerate() {
        if n > 0 {
            if bytes.get(i) != Some(&sep) {
                return None;
            }
            i += 1;
        }
        for digit in bytes.get(i..i + width)? {
            if !digit.is_ascii_digit() {
                return None;
            }
            parts[n] = parts[n] * 10 + u32::from(digit - b'0');
        }
        i += width;
    }
    let (year, month, day) = if widths[0] == 4 {
        (parts[0], parts[1], parts[2])
    } else {
        (parts[2], parts[1], parts[0])
    };
    (!touching(i) && exists(year, month, day)).then_some((i, year * 10_000 + month * 100 + day))
}

/// Whether the calendar has this day: no 31 April, and 29 February only
/// in a leap year.
#[must_use]
pub fn exists(year: u32, month: u32, day: u32) -> bool {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    year >= 1 && (1..=days).contains(&day)
}

fn readings(body: &str, negative: bool, scale: i32) -> Vec<Reading> {
    let mut out: Vec<Reading> = Vec::new();
    // (thousands separators, decimal separator)
    for (thousands, decimal) in [(&[',', '\''][..], '.'), (&['.', '\''][..], ',')] {
        if let Some(r) = read(body, thousands, decimal, negative, scale)
            && !out.contains(&r)
        {
            out.push(r);
        }
    }
    out
}

fn read(
    body: &str,
    thousands: &[char],
    decimal: char,
    negative: bool,
    scale: i32,
) -> Option<Reading> {
    let (int, frac) = match body.split_once(decimal) {
        Some((i, f)) if f.chars().all(|c| c.is_ascii_digit()) => (i, f),
        Some(_) => return None,
        None => (body, ""),
    };
    let groups: Vec<&str> = int.split(thousands).collect();
    if groups
        .iter()
        .any(|g| !g.chars().all(|c| c.is_ascii_digit()) || g.is_empty())
    {
        return None;
    }
    if groups.len() > 1 && (groups[0].len() > 3 || groups[1..].iter().any(|g| g.len() != 3)) {
        return None;
    }
    let digits: String = groups.concat() + frac;
    let mut mantissa: i128 = digits.parse().ok()?;
    if negative {
        mantissa = -mantissa;
    }
    let shown = u32::try_from(frac.len()).ok()?;
    let (value, ulp) = if scale >= 0 {
        let shift = u32::try_from(scale).ok()?;
        let up = 10i128.checked_pow(shift)?;
        if shown >= shift {
            (
                Decimal::new(mantissa, shown - shift),
                Decimal::new(1, shown - shift),
            )
        } else {
            let k = 10i128.pow(shift - shown);
            (
                Decimal::new(mantissa.checked_mul(k)?, 0),
                Decimal::new(up / 10i128.pow(shown), 0),
            )
        }
    } else {
        let down = scale.unsigned_abs();
        (
            Decimal::new(mantissa, shown + down),
            Decimal::new(1, shown + down),
        )
    };
    Some(Reading { value, ulp })
}

fn minus_before(text: &str, i: usize) -> Option<usize> {
    let before = &text[..i];
    let start = before
        .strip_suffix('-')
        .or_else(|| before.strip_suffix('\u{2212}'))?
        .len();
    let prior = text[..start].chars().next_back();
    prior.is_none_or(|c| !c.is_alphanumeric()).then_some(start)
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

/// `31.12.2025`, `1.1.26` and their kin.
fn is_date(body: &str) -> bool {
    let parts: Vec<&str> = body.split('.').collect();
    parts.len() == 3
        && parts[0].len() <= 2
        && parts[1].len() <= 2
        && matches!(parts[2].len(), 2 | 4)
}

/// Whether a number that could be a year, at `start..end`, has a currency of
/// its own. In `2024 EUR 500` the currency goes with what follows it, and in
/// `5 EUR 2024` with the number before, which ends at `taken`.
fn has_currency(text: &str, start: usize, end: usize, taken: usize) -> bool {
    const BEFORE_A_YEAR: [&str; 7] = ["in", "since", "during", "year", "seit", "Jahr", "Jahre"];
    let word = text[..start].trim_end_matches(SPACES);
    let word = word.rsplit(|c: char| !c.is_alphanumeric()).next();
    let is_told = word.is_some_and(|w| BEFORE_A_YEAR.iter().any(|y| y.eq_ignore_ascii_case(w)));
    if is_told {
        return false;
    }
    currency_after(text, end).is_some_and(|(_, after)| !heads_an_amount(&text[after..]))
        || currency_before(text, start).is_some_and(|(_, from)| from >= taken)
}

/// Whether what follows a currency is the amount it belongs to.
fn heads_an_amount(rest: &str) -> bool {
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    let rest = rest.trim_start_matches(SPACES);
    let rest = rest.strip_prefix(['-', '\u{2212}', '(']).unwrap_or(rest);
    if !rest.starts_with(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let end = rest.find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ',' | '\''));
    let number = &rest[..end.unwrap_or(rest.len())];
    // One that has a currency after it needs none from before.
    !is_year(number.trim_end_matches(['.', ',']), 0, false)
        && currency_after(rest, number.len()).is_none()
}

/// A bare four-digit integer between 1900 and 2100 with no unit is a year,
/// unless it [has a currency](has_currency).
fn is_year(body: &str, scale: i32, has_unit: bool) -> bool {
    !has_unit
        && scale == 0
        && body.len() == 4
        && body.parse::<u32>().is_ok_and(|y| years().contains(&y))
}
