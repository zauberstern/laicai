//! `laicai groups`: who deals with whom, seen from above.
//!
//! Accounts that belong to one hand keep each other busy. In a file of
//! payments they are a group in which everybody deals with several others
//! of the group, while a shop deals with thousands who never deal with
//! each other. The other figure is the go-between: an account without
//! which those on its two sides have nothing to do with each other. Both
//! have honest reasons to exist, a group of companies and a notary, and
//! are printed for a person to look at.

use std::io::{self, BufWriter, Write};

use laicai_wire::payments::Names;
use laicai_wire::payments::groups::Dealings;
use serde_json::json;

use crate::{feed, flag, number};

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let small = |name, default| {
        let given = number(args, name, default)?;
        let given = u32::try_from(given).ok().filter(|n| *n > 0);
        given.ok_or_else(|| format!("{name} wants a number from 1"))
    };
    let (least, apart) = (small("--least", 3)?, small("--apart", 3)?);
    let mut names = Names::default();
    let mut pairs = Vec::new();
    let mut accounts = 0;
    for payment in feed::payments(flag(args, "--payments"), &mut names)? {
        let (_, p) = payment?;
        accounts = accounts.max(p.from + 1).max(p.to + 1);
        pairs.push((p.from, p.to));
    }
    let dealings = Dealings::new(accounts, pairs.iter().copied());
    let groups = dealings.groups(least);
    let mut group_of = vec![usize::MAX; accounts as usize];
    for (at, group) in groups.iter().enumerate() {
        for account in group {
            group_of[*account as usize] = at;
        }
    }
    let mut payments = vec![0u64; groups.len()];
    for (from, to) in pairs {
        let group = group_of[from as usize];
        if from != to && group == group_of[to as usize] && group != usize::MAX {
            payments[group] += 1;
        }
    }
    let mut out = BufWriter::new(io::stdout().lock());
    let failed = |e: io::Error| format!("writing answers: {e}");
    for (group, payments) in groups.iter().zip(payments) {
        let members: Vec<_> = group.iter().map(|a| names.account(*a)).collect();
        let row = json!({
            "group": members, "each_with_at_least": least, "payments_among_them": payments,
        });
        writeln!(out, "{row}").map_err(failed)?;
    }
    for between in dealings.go_betweens() {
        let sides: Vec<usize> = between.parts;
        // Everybody is the go-between of those who deal only with them.
        // That is worth a line when there are so many on the smaller side.
        if sides.get(1).is_some_and(|side| *side >= apart as usize) {
            let account = names.account(between.account);
            let sides: Vec<_> = sides.into_iter().filter(|s| *s >= apart as usize).collect();
            let row = json!({ "go_between": account, "keeps_apart": sides });
            writeln!(out, "{row}").map_err(failed)?;
        }
    }
    out.flush().map_err(failed)
}
