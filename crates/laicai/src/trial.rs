//! `laicai sim` and `laicai attacks`: laicai tries to break itself.

use std::io::{self, Write};

use laicai_sim::attacks::BOARD;

use crate::args::{Args, read_bytes};

pub(crate) fn sim(args: &Args) -> Result<(), String> {
    if args.given("--tape") {
        return tapes(args);
    }
    let ticks = args.number_or("--ticks", 500)?;
    let seeds: Vec<u64> = match args.number("--seed")? {
        Some(seed) => vec![seed],
        None => (0..args.number_or("--seeds", 100)?).collect(),
    };
    let mut out = io::stdout().lock();
    let mut failed = 0;
    let (mut calls, mut faults) = (0, 0);
    // A seed is a world of its own, so each core can have one. What is
    // printed does not depend on how many there are.
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let outcomes = seeds.chunks(cores).flat_map(|some| {
        std::thread::scope(|scope| {
            let running: Vec<_> = some
                .iter()
                .map(|&s| scope.spawn(move || laicai_sim::run(s, ticks)))
                .collect();
            running
                .into_iter()
                .map(|run| run.join().expect("a panic in the simulator is a finding"))
                .collect::<Vec<_>>()
        })
    });
    for o in outcomes {
        let s = o.seed;
        calls += o.calls;
        faults += o.faults;
        for (tick, what) in &o.violations {
            failed += 1;
            let _ = writeln!(out, "seed {s} tick {tick}: {what}");
        }
    }
    let _ = writeln!(
        out,
        "{} seeds, {ticks} ticks each, {calls} tool calls, {faults} disk faults, {failed} violations",
        seeds.len()
    );
    if failed > 0 {
        Err("replay a seed with `laicai sim --seed <n>`".into())
    } else {
        Ok(())
    }
}

/// Plays the runs that somebody, or a fuzzer, wrote down.
fn tapes(args: &Args) -> Result<(), String> {
    let mut failed = 0;
    for path in args.every("--tape") {
        let out = laicai_sim::run_tape(&read_bytes(path)?);
        for (tick, what) in &out.violations {
            println!("{path} tick {tick}: {what}");
        }
        failed += out.violations.len();
        println!(
            "{path}: {} tool calls, {} reserved, {} posted, {} disk faults, {} payments, \
             {} crashes of their house, {} violations",
            out.calls,
            out.reserved,
            out.posted,
            out.faults,
            out.settled,
            out.crashes,
            out.violations.len()
        );
    }
    if failed > 0 {
        return Err("a tape plays the same every time, so this can be looked into".into());
    }
    Ok(())
}

/// Mounts every attack on the board and says how each one ended.
pub(crate) fn attacks(_: &Args) -> Result<(), String> {
    let mut out = io::stdout().lock();
    let mut through = 0;
    for attack in BOARD {
        let (verdict, detail) = match (attack.mount)() {
            Ok(defence) => ("held", defence.to_owned()),
            Err(how) => {
                through += 1;
                ("GOT THROUGH", how)
            }
        };
        let _ = writeln!(
            out,
            "{verdict:<11}  {:<26}  {}\n{:>13}{detail}",
            attack.class, attack.attempt, ""
        );
    }
    let total = BOARD.len();
    let _ = writeln!(out, "\n{} of {total} attacks stopped", total - through);
    if through > 0 {
        Err("an attack got through".into())
    } else {
        Ok(())
    }
}
