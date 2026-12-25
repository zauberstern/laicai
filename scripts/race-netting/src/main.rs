//! laicai's side of the netting race: reads a graph, then clears it once
//! for every line on standard input and says how long that took.
//!
//!     race-netting <graph> [--trimmed <out>]
//!
//! A graph is `nodes`, `arcs` (u32), then debtor, creditor (u32) and amount
//! (u64) for each arc, little-endian. `--trimmed` writes the part of it that
//! is on loops, for the rivals to be given too, and stops.

use std::io::{BufRead, Write};
use std::time::Instant;

use laicai_gate::netting::{Debt, clear, verify};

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
