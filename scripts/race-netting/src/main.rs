//! laicai's side of the netting race: reads a graph, then clears it once
//! for every line on standard input and says how long that took.
//!
//!     race-netting <graph> [--trimmed <out> | --worth | --chains | --lent]
//!
//! A graph is `nodes`, `arcs` (u32), then debtor, creditor (u32) and amount
//! (u64) for each arc, little-endian. `--trimmed` writes the part of it that
//! is on loops, for the rivals to be given too, and stops.
//! `--worth` says what a clearing comes to: how many transfers it would take
//! in a book, and how much more is cancelled if everybody who owes more than
//! they are owed brings a tenth of the difference in cash. `--chains` says
//! how many chains of a book's transfers a clearing is split into, how many
//! transfers those are together, the longest loop in it, and how long the
//! splitting took. `--lent` lends the same cash evenly and where it cancels the
//! most.

use std::io::{BufRead, Write};
use std::time::Instant;

use laicai_gate::netting::circle::MAX_CHAIN;
use laicai_gate::netting::{Debt, Purse, clear, lend, reach, split, verify};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&args[1]).expect("a graph");
    let int = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let (nodes, arcs) = (int(0), int(4) as usize);
    let debts: Vec<Debt> = (0..arcs)
        .map(|i| {
            let at = 8 + 16 * i;
            Debt {
                from: int(at),
                to: int(at + 4),
                amount: u64::from_le_bytes(bytes[at + 8..at + 16].try_into().unwrap()),
            }
        })
        .collect();
    if args.get(2).is_some_and(|a| a == "--trimmed") {
        return trimmed(nodes, &debts, &args[3]);
    }
    if args.get(2).is_some_and(|a| a == "--worth") {
        return worth(nodes, &debts);
    }
    if args.get(2).is_some_and(|a| a == "--lent") {
        return lent(nodes, &debts);
    }
    if args.get(2).is_some_and(|a| a == "--chains") {
        return chains(nodes, &debts);
    }
    let out = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        line.unwrap();
        let start = Instant::now();
        let clearing = clear(nodes, &debts, &[]).expect("cleared");
        let solved = start.elapsed();
        let start = Instant::now();
        let total = verify(nodes, &debts, &[], &clearing).expect("proven");
        let checked = start.elapsed();
        writeln!(
            out.lock(),
            "{} {} {}",
            total.cleared,
            solved.as_nanos(),
            checked.as_nanos()
        )
        .unwrap();
        out.lock().flush().unwrap();
    }
}

fn worth(nodes: u32, debts: &[Debt]) {
    let clearing = clear(nodes, debts, &[]).expect("cleared");
    let total = verify(nodes, debts, &[], &clearing).expect("proven");
    let mut net = vec![0i64; nodes as usize];
    let mut takes_part = vec![false; nodes as usize];
    let mut transfers = 0;
    for (d, cancelled) in debts.iter().zip(&clearing.cleared) {
        net[d.from as usize] += i64::try_from(d.amount).unwrap();
        net[d.to as usize] -= i64::try_from(d.amount).unwrap();
        if *cancelled > 0 {
            transfers += 1 + usize::from(*cancelled < d.amount);
            takes_part[d.from as usize] = true;
        }
    }
    // Whoever is let off lets somebody off, so the debtors are everybody.
    transfers += takes_part.iter().filter(|t| **t).count();
    let purses: Vec<Purse> = (0..)
        .zip(&net)
        .filter(|(_, net)| **net >= 10)
        .map(|(party, net)| Purse {
            party,
            cash: net.unsigned_abs() / 10,
        })
        .collect();
    let paid = clear(nodes, debts, &purses).expect("cleared");
    let paid = verify(nodes, debts, &purses, &paid).expect("proven");
    println!(
        "{} {transfers} {} {}",
        total.cleared, paid.cleared, paid.cash
    );
}

fn trimmed(nodes: u32, debts: &[Debt], out: &str) {
    // Kosaraju, plainly: this is not timed.
    let n = nodes as usize;
    let (mut on, mut back) = (vec![Vec::new(); n], vec![Vec::new(); n]);
    for d in debts {
        on[d.from as usize].push(d.to as usize);
        back[d.to as usize].push(d.from as usize);
    }
    let (mut seen, mut order) = (vec![false; n], Vec::new());
    for root in 0..n {
        let mut path = vec![(root, 0)];
        if std::mem::replace(&mut seen[root], true) {
            continue;
        }
        while let Some((node, next)) = path.last_mut() {
            if let Some(to) = on[*node].get(*next).copied() {
                *next += 1;
                if !std::mem::replace(&mut seen[to], true) {
                    path.push((to, 0));
                }
            } else {
                order.push(*node);
                path.pop();
            }
        }
    }
    let mut group = vec![usize::MAX; n];
    for root in order.into_iter().rev() {
        let mut open = vec![root];
        while let Some(node) = open.pop() {
            if group[node] == usize::MAX {
                group[node] = root;
                open.extend(&back[node]);
            }
        }
    }
    let kept: Vec<&Debt> = debts
        .iter()
        .filter(|d| group[d.from as usize] == group[d.to as usize])
        .collect();
    // Numbered in the old order, so that debts stay sorted by debtor. On
    // a loop everybody owes, so the debtors are all there are.
    let mut place = vec![u32::MAX; n];
    let mut count = 0;
    let mut bytes = Vec::new();
    for d in &kept {
        if place[d.from as usize] == u32::MAX {
            place[d.from as usize] = count;
            count += 1;
        }
    }
    for d in &kept {
        bytes.extend(place[d.from as usize].to_le_bytes());
        bytes.extend(place[d.to as usize].to_le_bytes());
        bytes.extend(d.amount.to_le_bytes());
    }
    let mut file = std::fs::File::create(out).unwrap();
    file.write_all(&count.to_le_bytes()).unwrap();
    file.write_all(&u32::try_from(kept.len()).unwrap().to_le_bytes())
        .unwrap();
    file.write_all(&bytes).unwrap();
}

fn chains(nodes: u32, debts: &[Debt]) {
    let clearing = clear(nodes, debts, &[]).expect("cleared");
    verify(nodes, debts, &[], &clearing).expect("proven");
    let start = Instant::now();
    let parts = split(nodes, debts, &[], &clearing, MAX_CHAIN).expect("split");
    let took = start.elapsed();
    let mut left: Vec<u64> = debts.iter().map(|d| d.amount).collect();
    let (mut transfers, mut longest) = (0, 0);
    for part in &parts {
        let mut moved = std::collections::BTreeMap::<u32, i128>::new();
        let mut length = 0;
        for (at, cancelled) in &part.cleared {
            let (at, cancelled) = (*at as usize, *cancelled);
            length += 1 + usize::from(cancelled < left[at]);
            left[at] -= cancelled;
            *moved.entry(debts[at].from).or_default() += i128::from(cancelled);
            *moved.entry(debts[at].to).or_default() -= i128::from(cancelled);
        }
        assert!(moved.values().all(|m| *m == 0), "a part moves somebody");
        length += moved.len();
        assert!(length <= MAX_CHAIN, "a part is too long");
        transfers += length;
        longest = longest.max(length);
    }
    let rest = debts.iter().zip(&clearing.cleared).zip(&left);
    assert!(
        rest.into_iter().all(|((d, c), l)| d.amount - c == *l),
        "the parts are not the whole"
    );
    println!("{} {transfers} {longest} {}", parts.len(), took.as_nanos());
}

/// The same cash twice: brought by everybody who owes more than they are owed,
/// each in the same proportion, and lent where it cancels the most.
fn lent(nodes: u32, debts: &[Debt]) {
    let mut net = vec![0i64; nodes as usize];
    for d in debts {
        net[d.from as usize] += i64::try_from(d.amount).unwrap();
        net[d.to as usize] -= i64::try_from(d.amount).unwrap();
    }
    let gross: u64 = debts.iter().map(|d| d.amount).sum();
    let short: u64 = net.iter().filter(|n| **n > 0).map(|n| n.unsigned_abs()).sum();
    let without = clear(nodes, debts, &[]).expect("cleared");
    let most = verify(nodes, debts, &[], &without).expect("proven").cleared;
    let first = reach(nodes, debts, &without).expect("reached");
    let with = |cash: &[u64]| {
        let all = (0..).zip(cash).filter(|(_, cash)| **cash > 0);
        let purses: Vec<Purse> = all.map(|(party, cash)| Purse { party, cash: *cash }).collect();
        let clearing = clear(nodes, debts, &purses).expect("cleared");
        let total = verify(nodes, debts, &purses, &clearing).expect("proven");
        (total.cleared, total.cash, purses.len())
    };
    print!("{{\"gross\":{gross},\"net\":{short},\"without\":{most},\"furthest\":{},\"lent\":[", first.iter().max().unwrap_or(&0));
    // In ten-thousandths of everything owed.
    for (n, share) in [1, 10, 100].into_iter().enumerate() {
        let sum = gross / 10_000 * share;
        let part = |net: &i64| u128::from(net.max(&0).unsigned_abs()) * u128::from(sum) / u128::from(short);
        let evenly: Vec<u64> = net.iter().map(|net| part(net).try_into().unwrap()).collect();
        let start = Instant::now();
        let best = lend(nodes, debts, sum).expect("lent");
        let took = start.elapsed();
        let ((even, _, _), (best, used, to)) = (with(&evenly), with(&best));
        let comma = if n > 0 { "," } else { "" };
        print!("{comma}{{\"share\":{share},\"cash\":{sum},\"evenly\":{even},\"best\":{best},\"used\":{used},\"to\":{to},\"nanos\":{}}}", took.as_nanos());
    }
    println!("]}}");
}
