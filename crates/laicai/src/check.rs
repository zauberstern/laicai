//! Commands that look at a file and say whether it holds.

use std::io;

use laicai_book::{Book, Journal, MemStorage};
use laicai_core::{CellId, hex};
use laicai_flow::policy::prove::{May, prove};
use laicai_flow::{Action, Actor, Circumstances};
use laicai_seal::witness::Refused;
use laicai_seal::{SignedHead, Witness, archive};
use laicai_wire::gateway::last_position;
use laicai_wire::office;
use laicai_wire::trail::{Agreed, entries_agree};

use crate::args::{Args, DEMO_WITNESS, read_bytes, read_text};
use crate::holdings;
use crate::serve::read_policy;

/// Says what a policy lets an agent and an adviser of a client do.
pub(crate) fn policy(args: &Args) -> Result<(), String> {
    let path = args.word("which policy file?")?;
    if args.given("--prove") {
        return proved(path);
    }
    let policy = read_policy(path)?;
    let cell = CellId(1);
    let agent = Actor::Agent {
        id: "an agent".into(),
        cell,
    };
    let adviser = Actor::Human {
        id: "an adviser".into(),
        cells: vec![cell],
    };
    let proposed = Circumstances {
        proposer: Some(agent.clone()),
        ..Circumstances::default()
    };
    println!("{:<18}{:<8}adviser", "", "agent");
    for action in Action::ALL {
        let may = |who: &Actor| {
            if policy.decide(who, action, cell, &proposed).allowed {
                "yes"
            } else {
                "no"
            }
        };
        println!("{:<18}{:<8}{}", action.name(), may(&agent), may(&adviser));
    }
    println!(
        "\nfor a client of their own; a rule that names one agent, person or client may say \
         otherwise for them. nobody reaches another's. --prove looks at every name."
    );
    Ok(())
}

/// The same for everybody at once: no name, client or circumstance is left out.
fn proved(path: &str) -> Result<(), String> {
    let text = read_text(path)?;
    let proof = prove(&text).map_err(|e| format!("{path}: {e}"))?;
    println!("whoever asks, for whichever client, in whatever circumstances:\n");
    let mut broken = 0;
    for (promise, by) in &proof.promises {
        match by {
            None => println!("  proved  {promise}"),
            Some(by) => println!("  BROKEN  {promise}: {by}"),
        }
        broken += usize::from(by.is_some());
    }
    println!("\n{:<18}{:<11}advisers", "", "agents");
    let word = |may: &May| match may {
        May::Never => "never",
        May::Always => "always",
        May::Sometimes { .. } => "sometimes",
    };
    for (action, agents, people) in &proof.may {
        println!("{:<18}{:<11}{}", action.name(), word(agents), word(people));
    }
    println!("\nalways: for every client of their own, where nothing above forbids it.");
    let each = proof.may.iter().flat_map(|(_, a, p)| [a, p]);
    for may in each {
        if let May::Sometimes { allowed, refused } = may {
            println!("sometimes: yes to {allowed}\n           no to {refused}");
        }
    }
    match &proof.beyond_shipped {
        None => println!("this policy allows nothing that the shipped one refuses."),
        Some(request) => println!("the shipped policy refuses, and this one allows: {request}"),
    }
    for (rule, request) in &proof.undecided {
        println!("`{rule}` fails, and so the gateway refuses: {request}");
    }
    if broken + proof.undecided.len() > 0 {
        return Err(format!("{path}: not a policy to serve by"));
    }
    Ok(())
}

/// Countersigns an archive's head only if the log grew from the head seen
/// last time. The state file holds that one head, and belongs where the
/// operator of the log cannot reach it.
pub(crate) fn witness(args: &Args) -> Result<(), String> {
    let (path, notary) = (args.word("which archive?")?, args.notary()?);
    let state = args.flag("--state").ok_or("--state is required")?;
    let secret = args.seed("LAICAI_WITNESS_SEED", DEMO_WITNESS)?;
    let remembered = match std::fs::read_to_string(state) {
        Ok(line) => Some(
            SignedHead::from_line(&line).ok_or_else(|| format!("{state}: not a laicai head"))?,
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{state}: {e}")),
    };
    let bytes = read_bytes(path)?;
    let (audit, tree) = archive::replay(&bytes, &notary).map_err(|e| format!("{path}: {e}"))?;
    let head = audit
        .last
        .ok_or_else(|| format!("{path}: no signed head to witness"))?;
    let proof = remembered
        .and_then(|seen| tree.consistency(seen.head.size, head.head.size).ok())
        .unwrap_or_default();

    let mut witness = Witness::new(&secret, notary, remembered);
    match witness.observe(head, &proof) {
        Ok(cosigned) => {
            std::fs::write(state, format!("{}\n", head.to_line()))
                .map_err(|e| format!("{state}: {e}"))?;
            println!("{}", head.to_line());
            println!(
                "cosigned by {} {}",
                hex::encode(&cosigned.witness),
                hex::encode(&cosigned.signature)
            );
            Ok(())
        }
        Err(Refused::NotFromTheNotary) => Err(format!("{path}: head not signed by this notary")),
        Err(Refused::Contradiction(evidence)) => Err(format!(
            "{path}: this log does not extend the one witnessed before.\n\
             Both heads below carry the notary's signature. Keep them: together\n\
             they prove the log was rewritten.\n  {}\n  {}",
            evidence.earlier.to_line(),
            evidence.later.to_line()
        )),
    }
}

pub(crate) fn verify_log(args: &Args) -> Result<(), String> {
    let (path, key) = (args.word("which archive?")?, args.notary()?);
    let bytes = read_bytes(path)?;
    let audit = archive::audit(&bytes, &key).map_err(|e| format!("{path}: {e}"))?;
    let last = audit
        .last
        .ok_or_else(|| format!("{path}: there is no signed head in it, so nothing to verify"))?;
    println!(
        "{path}: {} entries, {} signed heads, all consistent",
        audit.entries, audit.heads
    );
    let agreed = entries_agree(&bytes).map_err(|e| format!("{path}: {e}"))?;
    if agreed != Agreed::default() {
        println!(
            "{} answers name the one before them, and {} entries what they began with, all rightly",
            agreed.answers, agreed.flows
        );
    }
    println!("last head: size {} root {}", last.head.size, last.head.root);
    println!(
        "entries cut off after a signed head leave no trace in the file: compare the last head \
         with one kept elsewhere, as `laicai witness` does"
    );
    Ok(())
}

/// Replays a journal without touching it and prints the digest of its book:
/// two copies with the same digest are the same books. Only with the signed
/// log beside it can a journal that lost its end be told from a short one.
pub(crate) fn journal(args: &Args) -> Result<(), String> {
    let path = args.word("which journal?")?;
    let bytes = read_bytes(path)?;
    let vouched = args
        .flag("--archive")
        .map(|log| {
            let key = args.notary()?;
            let bytes = read_bytes(log)?;
            archive::recover(&bytes, &key)
                .and_then(|kept| archive::audit(&bytes[..kept], &key).map(|_| kept))
                .map_err(|e| format!("{log}: {e}"))
                .and_then(|kept| {
                    last_position(&bytes[..kept])
                        .ok_or_else(|| format!("{log}: this log vouches for no journal"))
                })
        })
        .transpose()?;
    // On a copy in memory: opening the file would cut a torn tail off.
    let storage = MemStorage { bytes };
    let (_, found) = match vouched {
        Some(position) => Journal::open_vouched(storage, position),
        None => Journal::open(storage),
    }
    .map_err(|e| format!("{path}: {e}"))?;
    let mut book = Book::new();
    for command in &found.commands {
        book.execute(command);
    }
    book.check()
        .map_err(|broken| format!("{path}: replays to a book that does not hold: {broken:?}"))?;
    println!(
        "{path}: {} commands, {} accounts, {} postings, every invariant holds",
        found.commands.len(),
        book.accounts().count(),
        book.postings().len()
    );
    if found.torn_bytes > 0 {
        println!(
            "a torn tail of {} bytes follows the last whole command; it was never \
             acknowledged, and the next `serve` on this journal will drop it",
            found.torn_bytes
        );
    }
    if !found.unvouched.is_empty() {
        println!(
            "{} more commands follow that the log does not vouch for; they were never \
             acknowledged, and the next `serve` on both files will drop them",
            found.unvouched.len()
        );
    }
    match vouched {
        Some(position) => println!(
            "the signed log vouches for all {} commands",
            position.commands
        ),
        None => println!(
            "checked on its own: give --archive and --notary to learn whether its end is missing"
        ),
    }
    println!("state {}", book.digest().to_hex());
    Ok(())
}

pub(crate) fn office_file(args: &Args) -> Result<(), String> {
    let path = args.word("which office file?")?;
    let text = read_text(path)?;
    let (world, setup) = office::load(&text).map_err(|e| format!("{path}: {e}"))?;
    let book = world.book.memory();
    book.check()
        .map_err(|broken| format!("{path}: opens a book that does not hold: {broken:?}"))?;
    println!(
        "{path}: {} clients, {} instruments, {} issuers; the book opens with {} commands, \
         {} accounts and {} postings, and every invariant holds",
        world.clients.len(),
        world.instruments.len(),
        world.issuers.len(),
        setup.len(),
        book.accounts().count(),
        book.postings().len()
    );
    for place in &world.unfunded {
        println!(
            "{place}: pays out more than this file accounts for; it can be served only with the \
             journal of the bookings that paid for it"
        );
    }
    holdings::check_rates(path, &world);
    println!("state {}", book.digest().to_hex());
    Ok(())
}
