//! `laicai trace`: how much of an account's money came from others.
//!
//! Money that has been mixed has no colour. What can be said is how much
//! of what an account received must have come from the accounts asked
//! about and how much can have, whichever way everybody in between spent
//! what they had. Both are exact: there is a way for the money to have
//! gone that gives the one figure, a way that gives the other, and a proof
//! that no way gives less or more. Beside them stands the figure that
//! courts have used since 1816, first in first out, which lies between.
//!
//! Without `--to` every account that such money can have reached is
//! listed, by the first-in-first-out figure and with the shortest way
//! there. That figure has money that came to an account twice in it twice:
//! only for one account at a time can it be known what is its own again.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufWriter, Write};

use laicai_wire::payments::Names;
use laicai_wire::payments::trace::{Limit, Paid, Trace, Untraceable};
use serde_json::{Value, json};

use crate::args::Args;
use crate::feed;

/// The first line of a file of opening balances.
const OPENING: &str = "account,currency,amount";

/// The longest way that is written out for each of all accounts. With
/// `--to` it always is.
const WRITTEN_OUT: usize = 100;

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let marked = args
        .flag("--from")
        .ok_or("whose money? give --from <account>,...")?;
    let mut names = Names::default();
    let path = args.flag("--payments");
    let payments = feed::all_payments(path, &mut names)?;
    let account = |name: &str, names: &Names| {
        let missing = || format!("`{name}` neither pays nor is paid in this file");
        names.find(name).ok_or_else(missing)
    };
    let marked = marked.split(',').map(str::trim);
    let marked = marked.map(|name| account(name, &names));
    let marked = marked.collect::<Result<BTreeSet<u32>, _>>()?;
    let target = args.flag("--to").map(|name| account(name, &names));
    let target = target.transpose()?;
    if target.is_some_and(|target| marked.contains(&target)) {
        return Err("--to is one of --from: all that it has is its own".into());
    }
    let mut opening = match args.flag("--opening") {
        Some(path) => openings(path, &mut names).map_err(|e| format!("{path}: {e}"))?,
        None => BTreeMap::new(),
    };

    // Each currency by itself: a franc that comes out of an account did
    // not go in as a euro, and a bank that changed it is a payer like any.
    let mut by_currency: BTreeMap<u32, (Vec<usize>, Vec<Paid>)> = BTreeMap::new();
    for (at, p) in payments {
        let amount = u64::try_from(p.amount).map_err(|_| format!("line {at}: too much"))?;
        let (from, to) = (p.from, p.to);
        let kept = by_currency.entry(p.currency).or_default();
        kept.0.push(at);
        kept.1.push(Paid { from, to, amount });
    }
    let mut out = BufWriter::new(io::stdout().lock());
    for (currency, (lines, paid)) in by_currency {
        let opening = opening.remove(&currency).unwrap_or_default();
        let trace = Trace::new(paid, &opening).map_err(|e| match e {
            Untraceable::Overdrawn(at) => format!(
                "line {}: pays more than the account has, by its opening balance and what \
                 it received",
                lines[at]
            ),
            Untraceable::TooMuch => "more money than can be counted".into(),
        })?;
        let ask = Ask {
            names: &names,
            currency: names.currency_name(currency).unwrap_or_default(),
            lines: &lines,
            marked: &marked,
        };
        let rows = match target {
            Some(target) => ask.one(&trace, target)?.into_iter().collect(),
            None => ask.everybody(&trace),
        };
        for row in rows {
            writeln!(out, "{row}").map_err(|e| format!("writing answers: {e}"))?;
        }
    }
    out.flush().map_err(|e| format!("writing answers: {e}"))
}

/// What was asked of one currency.
struct Ask<'a> {
    names: &'a Names,
    currency: &'a str,
    /// The file's line of each payment.
    lines: &'a [usize],
    marked: &'a BTreeSet<u32>,
}

impl Ask<'_> {
    /// The bounds for one account, or nothing if it received nothing.
    fn one(&self, trace: &Trace, target: u32) -> Result<Option<Value>, String> {
        let bounds = trace.bounds(self.marked, target);
        let bounds = bounds.map_err(|e| format!("a bound without its proof: {e:?}"))?;
        if bounds.received == 0 {
            return Ok(None);
        }
        let limits = bounds.limits.iter().map(|(limit, amount)| match limit {
            Limit::Payment(at) => json!({ "line": self.lines[*at], "amount": amount }),
            Limit::Held(who, at) => json!({
                "held_by": self.names.account(*who),
                "before_line": self.lines[*at],
                "amount": amount,
            }),
            Limit::Opening(who) => json!({
                "opening_of": self.names.account(*who), "amount": amount,
            }),
        });
        Ok(Some(json!({
            "currency": self.currency,
            "to": self.names.account(target),
            "received": bounds.received,
            "least": bounds.least,
            "most": bounds.most,
            "first_in_first_out": trace.in_turn(self.marked, Some(target))[target as usize],
            "nothing_more_past": limits.collect::<Vec<_>>(),
            "shortest_way": self.way(&trace.ways(self.marked).to(target)),
        })))
    }

    /// Everybody it can have reached, those with the most first.
    fn everybody(&self, trace: &Trace) -> Vec<Value> {
        let in_turn = trace.in_turn(self.marked, None);
        let ways = trace.ways(self.marked);
        let mut reached: Vec<_> = ways.reached().collect();
        reached.sort_by_key(|(who, far)| {
            let most = std::cmp::Reverse(in_turn[*who as usize]);
            (most, *far, *who)
        });
        let row = |(who, far): (u32, usize)| {
            let mut row = json!({
                "currency": self.currency,
                "to": self.names.account(who),
                "first_in_first_out_each_time_it_came": in_turn[who as usize],
            });
            if far <= WRITTEN_OUT {
                row["shortest_way"] = json!(self.way(&ways.to(who)));
            } else {
                row["payments_on_the_shortest_way"] = json!(far);
            }
            row
        };
        reached.into_iter().map(row).collect()
    }

    fn way(&self, way: &[usize]) -> Vec<usize> {
        way.iter().map(|at| self.lines[*at]).collect()
    }
}

/// What accounts had before the first payment, by currency.
fn openings(path: &str, names: &mut Names) -> Result<BTreeMap<u32, BTreeMap<u32, u64>>, String> {
    let mut all: BTreeMap<u32, BTreeMap<u32, u64>> = BTreeMap::new();
    for row in feed::rows(Some(path), OPENING)? {
        let (at, row) = row?;
        let fields: Vec<&str> = row.trim_end().split(',').map(str::trim).collect();
        let [account, currency, amount] = fields[..] else {
            return Err(format!("line {at}: not `{OPENING}`"));
        };
        let digits = amount.bytes().all(|b| b.is_ascii_digit());
        let amount = amount.parse().ok().filter(|_| digits).ok_or_else(|| {
            format!("line {at}: the amount is not a whole number of the smallest unit")
        })?;
        let (account, currency) = (names.number(account)?, names.currency(currency)?);
        let known = all.entry(currency).or_default().insert(account, amount);
        if known.is_some() {
            return Err(format!(
                "line {at}: this account and currency are there twice"
            ));
        }
    }
    Ok(all)
}
