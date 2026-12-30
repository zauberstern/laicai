//! `laicai owners` and `laicai leans`: an office asks about its own
//! structure.

use laicai_core::{CellId, InstrumentId};
use laicai_seal::archive;
use laicai_wire::holdings::{leans, owners, rates_apart};
use laicai_wire::{World, past::files_before};
use serde_json::json;

use crate::{flag, notary_key, office, past};

/// How far apart rates are that are still the same. Published rates have
/// four digits after the point, and three of them round apart by less.
const SAME: u32 = 1_000;

/// Prints for every entity that somebody in the office owns part of who
/// controls it and who owns a quarter or more.
pub(crate) fn owned(args: &[String]) -> Result<(), String> {
    let (world, _, _) = office(args)?;
    let name = |cell: &CellId| {
        let client = world.clients.get(cell);
        json!({ "cell": cell.0, "name": client.map(|c| c.name.as_str()) })
    };
    for behind in owners(&world) {
        let owned_by = behind.owned_by.iter().map(|(owner, share)| {
            let mut owner = name(owner);
            owner["share"] = json!(share.to_string());
            owner
        });
        let row = json!({
            "entity": name(&behind.entity),
            "controlled_by": behind.controlled_by.iter().map(name).collect::<Vec<_>>(),
            "owns_a_quarter_or_more": owned_by.collect::<Vec<_>>(),
            "held_by_nobody_here": behind.unknown.to_string(),
        });
        println!("{row}");
    }
    Ok(())
}

/// Prints for every client the funds their securities go through.
pub(crate) fn leaning(args: &[String]) -> Result<(), String> {
    let mut world = match flag(args, "--journal") {
        Some(_) => past::books(args)?.0,
        None => office(args)?.0,
    };
    if let Some(path) = flag(args, "--archive") {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let audit = archive::audit(&bytes, &notary_key(args)?);
        let audit = audit.map_err(|e| format!("{path}: {e}"))?;
        files_before(&bytes, audit.entries, &mut world).map_err(|e| format!("{path}: {e}"))?;
    }
    let cells: Vec<CellId> = match past::cell(args)? {
        Some(cell) if world.clients.contains_key(&cell) => vec![cell],
        Some(cell) => return Err(format!("this office has no client {}", cell.0)),
        None => world.clients.keys().copied().collect(),
    };
    for cell in cells {
        for lean in leans(&world, cell).map_err(|e| format!("client {}: {}", cell.0, e.0))? {
            let date = lean.filed;
            let filed = format!(
                "{:04}-{:02}-{:02}",
                date / 10_000,
                date / 100 % 100,
                date % 100
            );
            let row = json!({
                "cell": cell.0, "fund": fund(&world, lean.fund),
                "of_securities": lean.share.to_string(), "held_directly": lean.held,
                "what_it_holds_is_from": filed,
            });
            println!("{row}");
        }
    }
    Ok(())
}

fn fund(world: &World, id: InstrumentId) -> String {
    world.names(&[id]).pop().unwrap_or_default()
}

/// Prints the exchange rates of an office that contradict each other.
pub(crate) fn check_rates(path: &str, world: &World) {
    for off in rates_apart(&world.fx, SAME) {
        let (from, to) = off.rate;
        let by = off.by.iter().map(ToString::to_string).collect::<Vec<_>>();
        let by = if by.is_empty() {
            format!("the rate from {to} to {from}")
        } else {
            format!("the rates by way of {}", by.join(" and "))
        };
        let percent = (off.apart / 10_000, off.apart / 100 % 100);
        println!(
            "{path}: the rate from {from} to {to} is {}.{:02}% from what {by} make of it; one of \
             them is wrong",
            percent.0, percent.1
        );
    }
}
