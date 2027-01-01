//! How arguments are read and answers are written.

use std::collections::BTreeSet;

use laicai_core::{Digest, Money, Ppb, Rounding};
use laicai_gate::{Doubt, Finding};
use laicai_lens::Strategy;
use laicai_seal::claims;
use serde_json::Value;

use super::Refusal;

/// The fields of an answer that hold a name, as the office file gives it.
const NAMED: [&str; 5] = [
    "name",
    "issuer",
    "label",
    "guideline",
    "funds_holding_each_other",
];

/// Adds to `out` every name in `data` with a digit in it. `named` says
/// whether `data` stands under one of the fields in [`NAMED`].
pub(super) fn names_in(data: &Value, named: bool, out: &mut BTreeSet<String>) {
    match data {
        Value::Object(fields) => {
            for (key, value) in fields {
                names_in(value, NAMED.contains(&key.as_str()), out);
            }
        }
        Value::Array(rows) => rows.iter().for_each(|row| names_in(row, named, out)),
        // A name that is a number and no more would let that number pass.
        Value::String(name)
            if named
                && name.contains(|c: char| c.is_ascii_digit())
                && name.contains(char::is_alphabetic) =>
        {
            out.insert(name.clone());
        }
        _ => {}
    }
}

/// How many rows of a list to show, and how many to pass over first:
/// `top`, from 1 to 200 and `default` when it is not given, and `skip`.
pub(super) fn page(args: &Value, default: u64) -> Result<(usize, usize), Refusal> {
    let top = arg_u64(args, "top")?.unwrap_or(default).clamp(1, 200);
    let skip = arg_u64(args, "skip")?.unwrap_or(0);
    Ok((
        usize::try_from(top).unwrap_or(200),
        usize::try_from(skip).unwrap_or(usize::MAX),
    ))
}

pub(super) fn arg_u64(args: &Value, key: &str) -> Result<Option<u64>, Refusal> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| Refusal(format!("`{key}` must be a non-negative integer"))),
    }
}

/// `1234.50`, without the currency code.
pub(super) fn amount(m: Money) -> String {
    let s = m.to_string();
    s.split_once(' ').map_or(s.clone(), |(n, _)| n.to_owned())
}

/// A share as a percentage with two decimals: `48.00`.
pub(super) fn percent(p: Ppb) -> String {
    let hundredths = laicai_core::money::div_round(i128::from(p.0), 100_000, Rounding::HalfEven);
    let sign = if hundredths < 0 { "-" } else { "" };
    let h = hundredths.unsigned_abs();
    format!("{sign}{}.{:02}", h / 100, h % 100)
}

pub(super) fn date(yyyymmdd: u32) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        yyyymmdd / 10_000,
        yyyymmdd / 100 % 100,
        yyyymmdd % 100
    )
}

/// A calendar date written `yyyy-mm-dd`, as `yyyymmdd`; `None` for any
/// other spelling and for a date that never happened.
pub(super) fn parse_date(s: &str) -> Option<u32> {
    match claims::dates(s).as_slice() {
        [(span, date)] if *span == (0..s.len()) && s.contains('-') => Some(*date),
        _ => None,
    }
}

pub(super) fn strategy_name(s: Strategy) -> &'static str {
    match s {
        Strategy::NoOp => "unchanged",
        Strategy::Delta => "delta",
        Strategy::Rebuild { .. } => "rebuild",
        Strategy::Full(_) => "full",
    }
}

/// `findings` without what is left of the client's cash, holdings and
/// promises. That tells how much waits for a person, to an agent that may not
/// know it.
pub(super) fn describe_no_rest(findings: &[Finding]) -> Vec<String> {
    let mut told = describe(findings);
    for (finding, told) in findings.iter().zip(&mut told) {
        let less = match finding {
            Finding::BasisExceeded { .. } => {
                "return of capital exceeds the remaining cost basis; book the excess as a gain"
            }
            Finding::BeyondCommitment { .. } => "the call exceeds what is still uncalled",
            Finding::RecallExceeds { .. } => "not all of this could be called again",
            Finding::CashShort { .. } => "this costs more than the cash kept there",
            Finding::BeyondPosition { .. } => "fewer units of this are kept there",
            Finding::UnknownInstrument(_)
            | Finding::WrongCurrency { .. }
            | Finding::NotPositive
            | Finding::NoPosition(_)
            | Finding::WithholdingMissing { .. }
            | Finding::WithholdingDiffers { .. }
            | Finding::WithholdingExceedsGross
            | Finding::BadRatio
            | Finding::CashInLieuWrong { .. }
            | Finding::NoCommitment(_)
            | Finding::CostsExceedProceeds
            | Finding::AnotherWaits(_)
            | Finding::ReadingsDisagree
            | Finding::SingleReading
            | Finding::SameReader
            | Finding::UntrustedInfluence
            | Finding::Material
            | Finding::Doubtful(_) => continue,
        };
        less.clone_into(told);
    }
    told
}

pub(super) fn describe(findings: &[Finding]) -> Vec<String> {
    findings
        .iter()
        .map(|f| match f {
            Finding::UnknownInstrument(i) => format!("unknown instrument {i}"),
            Finding::WrongCurrency { expected } => format!("this security pays in {expected}"),
            Finding::NotPositive => "amounts must be positive".into(),
            Finding::NoPosition(_) => "the client holds none of this security".into(),
            Finding::WithholdingMissing { expected } => format!("withholding tax is missing; the statutory rate gives {expected}"),
            Finding::WithholdingDiffers { expected } => format!("withholding differs from the statutory {expected}; a treaty rate?"),
            Finding::WithholdingExceedsGross => "more withheld than paid".into(),
            Finding::BasisExceeded { available } => format!("return of capital exceeds the remaining cost basis of {available}; book the excess as a gain"),
            Finding::BadRatio => "the split ratio is not a split".into(),
            Finding::CashInLieuWrong { expected } => format!("cash in lieu should be {expected}"),
            Finding::NoCommitment(_) => "the client has no commitment to this holding in this currency".into(),
            Finding::BeyondCommitment { unfunded } => format!("the call exceeds the {unfunded} still uncalled"),
            Finding::RecallExceeds { most } => format!("at most {most} of this could be called again"),
            Finding::CashShort { available } => format!("this costs more than the {available} in cash kept there"),
            Finding::BeyondPosition { held } => format!("only {held} units of this are kept there"),
            Finding::CostsExceedProceeds => "the charges are not less than what the sale fetched".into(),
            Finding::AnotherWaits(_) => "another booking of this security is still waiting for a person; it is decided first".into(),
            Finding::ReadingsDisagree => "the two readings disagree".into(),
            Finding::SingleReading => "only one reading was given".into(),
            Finding::SameReader => "both readings came from the agent that proposed this".into(),
            Finding::UntrustedInfluence => "untrusted text shaped this proposal".into(),
            Finding::Material => "above the materiality threshold".into(),
            Finding::Doubtful(Doubt::Uncited(field)) => format!("no place in the document was cited for `{field}`"),
            Finding::Doubtful(Doubt::Unsure(field, percent)) => format!("whoever read the document was only {percent} % sure of `{field}`"),
        })
        .collect()
}

pub(super) fn hex(d: &Digest) -> String {
    d.to_hex()
}

#[cfg(test)]
mod tests {
    use laicai_core::{Currency, Units};

    use super::*;

    #[test]
    fn what_is_left_is_said_in_no_objection_that_leaves_it_out() {
        let ten = Money::from_minor(1_000, Currency::EUR);
        let rest = [
            Finding::BasisExceeded { available: ten },
            Finding::BeyondCommitment { unfunded: ten },
            Finding::RecallExceeds { most: ten },
            Finding::CashShort { available: ten },
            Finding::BeyondPosition {
                held: Units::parse("10").unwrap(),
            },
        ];
        let digits = |said: &String| said.contains(|c: char| c.is_ascii_digit());
        assert!(describe(&rest).iter().all(digits));
        assert!(!describe_no_rest(&rest).iter().any(digits));
    }
}
