//! `laicai shapes --pattern`: figures of payments that an office drew
//! itself.
//!
//! ```json
//! {"laicai_patterns": 1, "patterns": [{"name": "through a mule",
//!   "within": 86400, "payments": [
//!     {"from": "victim", "to": "mule", "at_least": 100000},
//!     {"from": "mule", "to": "exchange", "within": 3600,
//!      "share_millionths": [800000, 1000000]}]}]}
//! ```
//!
//! The parties are names for this pattern only, each a different account.
//! The payments come one after the other. `within` of a pattern is how long
//! all of it takes at most, and of a payment how soon after the one before
//! it comes, both in seconds; `share_millionths` is how much of the one
//! before it is, no less and no more; `at_least` and `at_most` are in the
//! smallest unit. Whatever is left out allows anything.

use std::io::{self, BufWriter, Write};

use laicai_wire::payments::Names;
use laicai_wire::payments::pattern::{LONGEST, Paid, Pattern, Step, Unfit, Watch};
use serde_json::{Value, json};

use crate::feed;
use laicai_wire::fields::{Fields, Read, json as read_json};

/// Prints for every payment which patterns it completes, how often, and
/// the lines of the latest.
pub(crate) fn run(path: &str, payments: Option<&str>, steps: usize) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let patterns = patterns(&text).map_err(|e| format!("{path}: {e}"))?;
    let mut watches: Vec<(String, Watch)> = patterns
        .into_iter()
        .map(|(name, pattern)| (name, Watch::new(pattern, steps)))
        .collect();
    let mut names = Names::default();
    let mut out = BufWriter::new(io::stdout().lock());
    // The file's line of each payment, by its number.
    let mut lines: Vec<usize> = Vec::new();
    let mut latest = 0;
    for payment in feed::payments(payments, &mut names)? {
        let (at, p) = payment?;
        if p.time < latest {
            return Err(format!(
                "line {at}: its time is before {latest}, the last line's"
            ));
        }
        latest = p.time;
        lines.push(at);
        let paid = Paid {
            time: p.time,
            from: p.from,
            to: p.to,
            currency: p.currency,
            amount: p.amount,
        };
        for (name, watch) in &mut watches {
            let found = watch.pay(paid);
            if found.times == 0 && found.whole {
                continue;
            }
            let line = |n: &u64| usize::try_from(*n).ok().and_then(|n| lines.get(n)).copied();
            let row = json!({
                "line": at, "pattern": name, "times": found.times,
                "lines": found.first.iter().map(line).collect::<Vec<_>>(), "whole": found.whole,
            });
            writeln!(out, "{row}").map_err(|e| format!("writing answers: {e}"))?;
        }
    }
    out.flush().map_err(|e| format!("writing answers: {e}"))
}

fn patterns(text: &str) -> Read<Vec<(String, Pattern)>> {
    let mut file = Fields::of("the file", read_json(text)?)?;
    if file.number("laicai_patterns")? != 1 {
        return Err("`laicai_patterns` must be 1, the only version there is".into());
    }
    let Value::Array(listed) = file.take("patterns")? else {
        return Err("`patterns` must be a list".into());
    };
    file.done()?;
    if listed.is_empty() {
        return Err("no pattern in it".into());
    }
    let read = |value: Value| {
        let mut one = Fields::of("a pattern", value)?;
        let name = one.text("name")?;
        let within = one.number("within")?;
        let Value::Array(payments) = one.take("payments")? else {
            return Err(format!("`payments` of `{name}` must be a list"));
        };
        one.done()?;
        let mut parties = Vec::new();
        let steps = (0usize..).zip(payments);
        let steps = steps.map(|(at, p)| step(p, at == 0, &mut parties));
        let steps = steps.collect::<Read<Vec<Step>>>();
        let steps = steps.map_err(|e| format!("`{name}`: {e}"))?;
        let pattern = Pattern::new(steps, within).map_err(|why| match why {
            Unfit::Length => format!("`{name}` has to have 1 to {LONGEST} payments"),
            Unfit::Step(at) => format!(
                "`{name}`: payment {} goes back to who sent it, or allows no amount",
                at + 1
            ),
            Unfit::Apart(at) => format!(
                "`{name}`: payment {} has no party in common with any after it",
                at + 1
            ),
        })?;
        Ok((name, pattern))
    };
    listed.into_iter().map(read).collect()
}

fn step(value: Value, first: bool, parties: &mut Vec<String>) -> Read<Step> {
    let mut step = Fields::of("a payment", value)?;
    for key in ["within", "share_millionths"] {
        if first && step.maybe(key).is_some() {
            return Err(format!(
                "`{key}` is about the payment before, and the first has none"
            ));
        }
    }
    let mut party = |name: String| {
        let known = parties.iter().position(|p| *p == name);
        let at = known.unwrap_or_else(|| {
            parties.push(name);
            parties.len() - 1
        });
        u8::try_from(at).map_err(|_| "too many parties")
    };
    let (from, to) = (party(step.text("from")?)?, party(step.text("to")?)?);
    let mut or = |key: &str, else_: u64| match step.maybe(key) {
        Some(value) => value
            .as_u64()
            .ok_or_else(|| format!("`{key}` of a payment must be a whole number")),
        None => Ok(else_),
    };
    let within = or("within", u64::MAX)?;
    let least = u128::from(or("at_least", 0)?);
    let most = match or("at_most", u64::MAX)? {
        u64::MAX => u128::MAX,
        most => u128::from(most),
    };
    let share = match step.maybe("share_millionths") {
        None => (0, u64::MAX),
        Some(value) => {
            let two = value.as_array().map(Vec::as_slice);
            let two = two.and_then(|two| match two {
                [least, most] => Some((least.as_u64()?, most.as_u64()?)),
                _ => None,
            });
            two.ok_or("`share_millionths` of a payment must be two whole numbers")?
        }
    };
    step.done()?;
    Ok(Step {
        from,
        to,
        within,
        share,
        amount: (least, most),
    })
}
