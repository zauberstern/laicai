//! Exact money.
//!
//! An amount is an `i128` count of a currency's minor units (cents for EUR,
//! yen for JPY). That gives us 38 decimal digits, enough to hold the world's
//! wealth in Zimbabwean dollars with room to spare, and it means addition is
//! associative, which floating point never is. Conversions between currencies
//! are the only place rounding happens, and the caller names the rounding mode
//! every time.
//!
//! Further reading: Carl Bacon, *Practical Portfolio Performance Measurement
//! and Attribution*, on why reported figures must reconcile to the cent; and
//! the ECB's euro foreign exchange reference rates, which are published as
//! decimal strings precisely so nobody has to trust a float.

use core::fmt;

/// An ISO 4217 currency: its alphabetic code, numeric code and the number of
/// digits after the decimal point in its minor unit.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Currency {
    code: [u8; 3],
    numeric: u16,
    exponent: u8,
}

impl Currency {
    /// Euro.
    pub const EUR: Currency = Currency::new(*b"EUR", 978, 2);
    /// US dollar.
    pub const USD: Currency = Currency::new(*b"USD", 840, 2);
    /// Swiss franc.
    pub const CHF: Currency = Currency::new(*b"CHF", 756, 2);
    /// Pound sterling.
    pub const GBP: Currency = Currency::new(*b"GBP", 826, 2);
    /// Japanese yen, which has no minor unit.
    pub const JPY: Currency = Currency::new(*b"JPY", 392, 0);
    /// Swedish krona.
    pub const SEK: Currency = Currency::new(*b"SEK", 752, 2);

    const ALL: [Currency; 6] = [
        Currency::EUR,
        Currency::USD,
        Currency::CHF,
        Currency::GBP,
        Currency::JPY,
        Currency::SEK,
    ];

    const fn new(code: [u8; 3], numeric: u16, exponent: u8) -> Currency {
        Currency {
            code,
            numeric,
            exponent,
        }
    }

    /// Looks up a currency by its alphabetic code.
    pub fn from_code(code: &str) -> Option<Currency> {
        Currency::ALL.into_iter().find(|c| c.code() == code)
    }

    /// Looks up a currency by its ISO numeric code, which is also the number
    /// of the book's ledger that holds it.
    pub fn from_numeric(numeric: u16) -> Option<Currency> {
        Currency::ALL.into_iter().find(|c| c.numeric == numeric)
    }

    /// The three-letter code.
    pub fn code(&self) -> &str {
        // The constructor only ever receives ASCII literals.
        core::str::from_utf8(&self.code).unwrap_or("???")
    }

    /// The ISO numeric code.
    pub const fn numeric(&self) -> u16 {
        self.numeric
    }

    /// Digits after the decimal point.
    pub const fn exponent(&self) -> u8 {
        self.exponent
    }

    /// Minor units per major unit: 100 for EUR, 1 for JPY.
    pub const fn minor_per_major(&self) -> i128 {
        pow10(self.exponent)
    }
}

impl fmt::Debug for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// What went wrong with an amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoneyError {
    /// Two amounts in different currencies met without a conversion.
    CurrencyMismatch,
    /// A result left the range of `i128`.
    Overflow,
    /// The text was not a plain decimal number.
    Malformed,
    /// The text had more fractional digits than the currency can represent.
    /// We refuse rather than round: silent rounding at the boundary is how
    /// ledgers drift.
    TooPrecise,
    /// A rate or divisor was zero or negative.
    NonPositive,
}

impl fmt::Display for MoneyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            MoneyError::CurrencyMismatch => "currencies differ",
            MoneyError::Overflow => "amount out of range",
            MoneyError::Malformed => "not a decimal number",
            MoneyError::TooPrecise => "more decimal places than the currency allows",
            MoneyError::NonPositive => "rate must be positive",
        })
    }
}

impl std::error::Error for MoneyError {}

/// How to settle a division that does not come out even.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    /// Round half to even, the banker's rule: unbiased over many operations.
    HalfEven,
    /// Toward negative infinity.
    Floor,
    /// Toward positive infinity.
    Ceiling,
    /// Toward zero, discarding the remainder.
    TowardZero,
}

/// Divides `n` by a positive `d`, rounding as asked.
///
/// # Panics
///
/// Panics if `d` is not positive; every caller in the workspace passes a
/// power of ten or a checked rate.
pub fn div_round(n: i128, d: i128, mode: Rounding) -> i128 {
    assert!(d > 0, "divisor must be positive");
    let q = n.div_euclid(d); // floor, since d > 0
    let r = n.rem_euclid(d); // 0 <= r < d
    settle_remainder(q, r, d, mode)
}

/// Where `q + r/d` rounds to, for `0 <= r < d`: `q` itself or the next
/// whole number up.
fn settle_remainder(q: i128, r: i128, d: i128, mode: Rounding) -> i128 {
    if r == 0 {
        return q;
    }
    match mode {
        Rounding::Floor => q,
        Rounding::Ceiling => q + 1,
        Rounding::TowardZero => {
            // Something was left over, so a negative floor is a negative
            // number.
            if q < 0 { q + 1 } else { q }
        }
        Rounding::HalfEven => {
            // Compare r with d - r, not 2r with d: 2r can overflow.
            let rest = d - r;
            if r < rest || (r == rest && q % 2 == 0) {
                q
            } else {
                q + 1
            }
        }
    }
}

const fn pow10(exp: u8) -> i128 {
    let mut v: i128 = 1;
    let mut i = 0;
    while i < exp {
        v *= 10;
        i += 1;
    }
    v
}

/// Parses a plain decimal (`-1234.5`, `0.07`) into an integer scaled by
/// `10^scale`. No exponents, no grouping separators, no rounding.
fn parse_scaled(text: &str, scale: u8) -> Result<i128, MoneyError> {
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        _ => (false, text),
    };
    let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && frac.is_empty() {
        return Err(MoneyError::Malformed);
    }
    if !whole
        .bytes()
        .chain(frac.bytes())
        .all(|b| b.is_ascii_digit())
    {
        return Err(MoneyError::Malformed);
    }
    let frac = frac.trim_end_matches('0');
    if frac.len() > usize::from(scale) {
        return Err(MoneyError::TooPrecise);
    }
    let mut value: i128 = 0;
    for b in whole.bytes().chain(frac.bytes()) {
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(i128::from(b - b'0')))
            .ok_or(MoneyError::Overflow)?;
    }
    let pad = u8::try_from(usize::from(scale) - frac.len()).map_err(|_| MoneyError::Overflow)?;
    value = value.checked_mul(pow10(pad)).ok_or(MoneyError::Overflow)?;
    Ok(if negative { -value } else { value })
}

fn fmt_scaled(f: &mut fmt::Formatter<'_>, value: i128, scale: u8) -> fmt::Result {
    let unit = pow10(scale);
    let sign = if value < 0 { "-" } else { "" };
    let abs = value.unsigned_abs();
    let unit = unit.unsigned_abs();
    if scale == 0 {
        write!(f, "{sign}{abs}")
    } else {
        write!(
            f,
            "{sign}{}.{:0width$}",
            abs / unit,
            abs % unit,
            width = usize::from(scale)
        )
    }
}

/// An exact amount of one currency.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Money {
    minor: i128,
    currency: Currency,
}

impl Money {
    /// An amount given in minor units.
    pub const fn from_minor(minor: i128, currency: Currency) -> Money {
        Money { minor, currency }
    }

    /// Zero of a currency.
    pub const fn zero(currency: Currency) -> Money {
        Money { minor: 0, currency }
    }

    /// Parses `"1234.56"` in the given currency. Refuses text with more
    /// decimal places than the currency has.
    pub fn parse(text: &str, currency: Currency) -> Result<Money, MoneyError> {
        Ok(Money {
            minor: parse_scaled(text, currency.exponent)?,
            currency,
        })
    }

    /// The amount in minor units.
    pub const fn minor(&self) -> i128 {
        self.minor
    }

    /// The currency.
    pub const fn currency(&self) -> Currency {
        self.currency
    }

    /// True for exactly zero.
    pub const fn is_zero(&self) -> bool {
        self.minor == 0
    }

    /// True below zero.
    pub const fn is_negative(&self) -> bool {
        self.minor < 0
    }

    /// The same amount with the sign flipped.
    pub fn checked_neg(self) -> Result<Money, MoneyError> {
        Ok(Money {
            minor: self.minor.checked_neg().ok_or(MoneyError::Overflow)?,
            ..self
        })
    }

    /// Adds two amounts of the same currency.
    pub fn checked_add(self, other: Money) -> Result<Money, MoneyError> {
        self.same(other)?;
        Ok(Money {
            minor: self
                .minor
                .checked_add(other.minor)
                .ok_or(MoneyError::Overflow)?,
            ..self
        })
    }

    /// Subtracts an amount of the same currency.
    pub fn checked_sub(self, other: Money) -> Result<Money, MoneyError> {
        self.same(other)?;
        Ok(Money {
            minor: self
                .minor
                .checked_sub(other.minor)
                .ok_or(MoneyError::Overflow)?,
            ..self
        })
    }

    fn same(&self, other: Money) -> Result<(), MoneyError> {
        if self.currency == other.currency {
            Ok(())
        } else {
            Err(MoneyError::CurrencyMismatch)
        }
    }

    /// Converts into another currency at `rate` units of `to` per unit of
    /// this currency, rounding the final minor unit as asked.
    ///
    /// The arithmetic is done once, in full precision, and rounded once at the
    /// end. Chained conversions should go through a cross rate, not through
    /// repeated calls, or each hop adds its own rounding.
    pub fn convert(self, rate: Rate, to: Currency, mode: Rounding) -> Result<Money, MoneyError> {
        let numerator = self
            .minor
            .checked_mul(rate.scaled)
            .and_then(|v| v.checked_mul(to.minor_per_major()))
            .ok_or(MoneyError::Overflow)?;
        let denominator = self
            .currency
            .minor_per_major()
            .checked_mul(Rate::SCALE)
            .ok_or(MoneyError::Overflow)?;
        Ok(Money {
            minor: div_round(numerator, denominator, mode),
            currency: to,
        })
    }

    /// Multiplies by a fraction expressed in parts per billion, rounding the
    /// result. Used for tax and fee legs: 15% withholding is `Ppb::percent(15)`.
    pub fn scale(self, by: Ppb, mode: Rounding) -> Result<Money, MoneyError> {
        let n = self
            .minor
            .checked_mul(i128::from(by.0))
            .ok_or(MoneyError::Overflow)?;
        Ok(Money {
            minor: div_round(n, i128::from(Ppb::ONE.0), mode),
            ..self
        })
    }
}

impl fmt::Debug for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_scaled(f, self.minor, self.currency.exponent)?;
        write!(f, " {}", self.currency)
    }
}

/// An exchange rate with ten decimal places, enough for every ECB reference
/// rate and for cross rates derived from them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rate {
    scaled: i128,
}

impl Rate {
    /// One unit, expressed in the rate's fixed-point scale.
    pub const SCALE: i128 = 10_000_000_000;

    /// Parses `"1.0835"`. The rate must be positive.
    pub fn parse(text: &str) -> Result<Rate, MoneyError> {
        let scaled = parse_scaled(text, 10)?;
        if scaled <= 0 {
            return Err(MoneyError::NonPositive);
        }
        Ok(Rate { scaled })
    }

    /// A rate from its raw scaled integer.
    pub fn from_scaled(scaled: i128) -> Result<Rate, MoneyError> {
        if scaled <= 0 {
            return Err(MoneyError::NonPositive);
        }
        Ok(Rate { scaled })
    }

    /// The raw scaled integer.
    pub const fn scaled(&self) -> i128 {
        self.scaled
    }
}

impl fmt::Debug for Rate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Rate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_scaled(f, self.scaled, 10)
    }
}

/// A holding size: shares, bonds by nominal, fund units. Six decimal places
/// cover fractional fund units and every split ratio in practice.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Units(pub i128);

impl Units {
    /// One whole unit.
    pub const ONE: Units = Units(1_000_000);

    /// Whole units.
    pub const fn whole(n: i64) -> Units {
        // Widening, then a constant multiply that cannot overflow i128.
        Units(n as i128 * 1_000_000)
    }

    /// Parses `"12.5"`.
    pub fn parse(text: &str) -> Result<Units, MoneyError> {
        Ok(Units(parse_scaled(text, 6)?))
    }
}

impl fmt::Debug for Units {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Units {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_scaled(f, self.0, 6)
    }
}

/// A fraction in parts per billion: `Ppb::ONE` is 100%.
///
/// Fund weights, tax rates and concentration limits all live here. Nine
/// digits keep a three-level fund-of-funds product (`10^27`) comfortably
/// inside `i128`, which is what lets look-through stay exact.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Ppb(pub i64);

impl Ppb {
    /// 100%.
    pub const ONE: Ppb = Ppb(1_000_000_000);
    /// 0%.
    pub const ZERO: Ppb = Ppb(0);

    /// A whole percentage. Saturates far beyond any real percentage, so a
    /// number read off the wire cannot make it overflow.
    pub const fn percent(p: i64) -> Ppb {
        Ppb(p.saturating_mul(10_000_000))
    }

    /// Whole basis points, saturating like [`Ppb::percent`].
    pub const fn bps(b: i64) -> Ppb {
        Ppb(b.saturating_mul(100_000))
    }

    /// Parses a fraction such as `"0.15"`.
    pub fn parse(text: &str) -> Result<Ppb, MoneyError> {
        let v = parse_scaled(text, 9)?;
        Ok(Ppb(i64::try_from(v).map_err(|_| MoneyError::Overflow)?))
    }
}

impl fmt::Debug for Ppb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Ppb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Shown as a percentage with seven decimals, the full precision.
        fmt_scaled(f, i128::from(self.0), 7)?;
        f.write_str("%")
    }
}

/// Splits `total` in proportion to `weights` so that the parts add up to
/// `total` exactly, using the largest-remainder method.
///
/// Each part is first rounded down; the units left over go, one each, to the
/// parts whose discarded remainders were largest (ties to the earliest part,
/// so the result is deterministic). This is how a dividend is shared across
/// sub-accounts, or a split's fractional shares become cash in lieu, without
/// a cent appearing or vanishing.
///
/// Returns `None` if the weights are empty, any weight is negative, they
/// sum to zero, or the total is too close to the edge of `i128` to split.
pub fn allocate(total: i128, weights: &[i64]) -> Option<Vec<i128>> {
    if weights.is_empty() || weights.iter().any(|w| *w < 0) {
        return None;
    }
    let sum: i128 = weights.iter().map(|w| i128::from(*w)).sum();
    if sum == 0 {
        return None;
    }
    let mut parts = Vec::with_capacity(weights.len());
    let mut remainders = Vec::with_capacity(weights.len());
    for (i, w) in weights.iter().enumerate() {
        let n = total.checked_mul(i128::from(*w))?;
        parts.push(n.div_euclid(sum));
        remainders.push((n.rem_euclid(sum), i));
    }
    let floors = parts.iter().try_fold(0i128, |sum, p| sum.checked_add(*p))?;
    hand_out(&mut parts, remainders, total - floors);
    Some(parts)
}

/// Gives `left` units, one each, to the parts with the largest remainders.
fn hand_out(parts: &mut [i128], mut remainders: Vec<(i128, usize)>, mut left: i128) {
    remainders.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, i) in remainders {
        if left == 0 {
            break;
        }
        parts[i] += 1;
        left -= 1;
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_edges_of_i128_round_and_split_without_a_crash() {
        // Half-even with a divisor near the top of the range: 2r overflows.
        let d = i128::MAX;
        assert_eq!(div_round(d - 1, d, Rounding::HalfEven), 1);
        assert_eq!(div_round(d / 2, d, Rounding::HalfEven), 0);
        assert_eq!(div_round(d / 2 + 1, d, Rounding::HalfEven), 1);
        // The floors of i128::MIN in thirds sum to below i128::MIN.
        assert_eq!(allocate(i128::MIN, &[1, 1, 1]), None);
        assert_eq!(allocate(i128::MIN, &[1]), Some(vec![i128::MIN]));
        // A percentage off the wire cannot overflow.
        assert_eq!(Ppb::percent(i64::MAX), Ppb(i64::MAX));
        assert_eq!(Ppb::bps(i64::MIN), Ppb(i64::MIN));
        assert_eq!(Ppb::percent(15), Ppb(150_000_000));
    }

    #[test]
    fn parses_exactly_or_not_at_all() {
        assert_eq!(
            Money::parse("1234.56", Currency::EUR).unwrap().minor(),
            123_456
        );
        assert_eq!(Money::parse("-0.5", Currency::EUR).unwrap().minor(), -50);
        assert_eq!(Money::parse("7", Currency::JPY).unwrap().minor(), 7);
        assert_eq!(
            Money::parse("1.005", Currency::EUR),
            Err(MoneyError::TooPrecise)
        );
        assert_eq!(Money::parse("1.500", Currency::EUR).unwrap().minor(), 150);
        assert_eq!(
            Money::parse("1e3", Currency::EUR),
            Err(MoneyError::Malformed)
        );
        assert_eq!(Money::parse("", Currency::EUR), Err(MoneyError::Malformed));
    }

    #[test]
    fn currencies_never_mix_silently() {
        let a = Money::parse("1", Currency::EUR).unwrap();
        let b = Money::parse("1", Currency::USD).unwrap();
        assert_eq!(a.checked_add(b), Err(MoneyError::CurrencyMismatch));
    }

    #[test]
    fn converts_once_and_rounds_once() {
        let eur = Money::parse("100.00", Currency::EUR).unwrap();
        let rate = Rate::parse("1.0835").unwrap();
        assert_eq!(
            eur.convert(rate, Currency::USD, Rounding::HalfEven)
                .unwrap()
                .minor(),
            10_835
        );
        let yen = eur.convert(
            Rate::parse("162.345").unwrap(),
            Currency::JPY,
            Rounding::HalfEven,
        );
        assert_eq!(yen.unwrap().minor(), 16_234); // 16234.5 rounds to even
    }

    #[test]
    fn half_even_matches_the_textbook() {
        let cases = [
            (5, 10, 0),
            (15, 10, 2),
            (25, 10, 2),
            (-5, 10, 0),
            (-15, 10, -2),
            (14, 10, 1),
        ];
        for (n, d, want) in cases {
            assert_eq!(div_round(n, d, Rounding::HalfEven), want, "{n}/{d}");
        }
        assert_eq!(div_round(-15, 10, Rounding::TowardZero), -1);
        assert_eq!(div_round(-15, 10, Rounding::Floor), -2);
        assert_eq!(div_round(-15, 10, Rounding::Ceiling), -1);
    }

    #[test]
    fn withholding_at_fifteen_percent() {
        let gross = Money::parse("1000.01", Currency::USD).unwrap();
        let wht = gross.scale(Ppb::percent(15), Rounding::HalfEven).unwrap();
        assert_eq!(wht.minor(), 15_000);
    }

    #[test]
    fn signs_mean_what_they_say() {
        let eur = |minor| Money::from_minor(minor, Currency::EUR);
        assert!(eur(0).is_zero() && !eur(1).is_zero());
        assert!(eur(-1).is_negative() && !eur(0).is_negative() && !eur(1).is_negative());
        assert_eq!(eur(5).checked_neg(), Ok(eur(-5)));
        assert_eq!(eur(5).checked_add(eur(7)), Ok(eur(12)));
        assert_eq!(eur(5).checked_sub(eur(7)), Ok(eur(-2)));
        assert_eq!(eur(0).to_string(), "0.00 EUR", "zero has no sign");
        // One spelling per amount: a plus sign is not part of it.
        assert_eq!(
            Money::parse("+5", Currency::EUR),
            Err(MoneyError::Malformed)
        );
    }

    #[test]
    fn a_currency_is_found_by_either_code_and_knows_its_minor_unit() {
        assert_eq!(Currency::from_code("CHF"), Some(Currency::CHF));
        assert_eq!(Currency::from_code("chf"), None);
        assert_eq!(Currency::from_numeric(392), Some(Currency::JPY));
        assert_eq!(Currency::from_numeric(1), None);
        assert_eq!(
            (Currency::EUR.numeric(), Currency::EUR.exponent()),
            (978, 2)
        );
        assert_eq!(
            (Currency::JPY.numeric(), Currency::JPY.exponent()),
            (392, 0)
        );
        assert_eq!(Money::from_minor(7, Currency::JPY).to_string(), "7 JPY");
    }

    #[test]
    fn the_small_types_keep_their_scales() {
        assert_eq!(Units::whole(3), Units(3_000_000));
        assert_eq!(Ppb::parse("0.15"), Ok(Ppb(150_000_000)));
        assert_eq!(Rate::from_scaled(0), Err(MoneyError::NonPositive));
        let rate = Rate::from_scaled(10_835_000_000).unwrap();
        assert_eq!(rate, Rate::parse("1.0835").unwrap());
        assert_eq!(
            (rate.scaled(), rate.to_string().as_str()),
            (10_835_000_000, "1.0835000000")
        );
        assert_eq!(
            MoneyError::TooPrecise.to_string(),
            "more decimal places than the currency allows"
        );
    }

    #[test]
    fn a_weight_may_be_nothing_but_never_less() {
        assert_eq!(allocate(10, &[0, 1]), Some(vec![0, 10]));
        assert_eq!(allocate(10, &[3, -1]), None);
        assert_eq!(allocate(10, &[]), None);
        assert_eq!(allocate(10, &[0, 0]), None);
    }

    #[test]
    fn displays_like_an_accountant() {
        assert_eq!(
            Money::from_minor(-5, Currency::EUR).to_string(),
            "-0.05 EUR"
        );
        assert_eq!(Units::parse("2.5").unwrap().to_string(), "2.500000");
        assert_eq!(Ppb::percent(15).to_string(), "15.0000000%");
    }

    proptest! {
        #[test]
        fn allocation_conserves_every_unit(
            total in -1_000_000_000_000i128..1_000_000_000_000,
            weights in proptest::collection::vec(0i64..1_000_000_000, 1..16),
        ) {
            prop_assume!(weights.iter().any(|w| *w > 0));
            let parts = allocate(total, &weights).unwrap();
            prop_assert_eq!(parts.iter().sum::<i128>(), total);
        }

        #[test]
        fn parse_display_round_trips(minor in -10_000_000_000_000i128..10_000_000_000_000) {
            let m = Money::from_minor(minor, Currency::EUR);
            let text = m.to_string();
            let back = Money::parse(text.trim_end_matches(" EUR"), Currency::EUR).unwrap();
            prop_assert_eq!(back, m);
        }
    }
}
