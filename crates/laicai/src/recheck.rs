//! `laicai sign`, `laicai pack` and `laicai recheck`: a net asset value
//! an outsider can work out again.

use laicai_proof::{Pack, Signed, Trust, recheck};
use serde_json::Value;

use crate::{flag, seed};

const DEMO_SIGNER: [u8; 32] = [0x44; 32];

fn read(path: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))
}

/// The file a command is about: its first argument.
fn subject<'a>(args: &'a [String], what: &str) -> Result<&'a str, String> {
    args.first()
        .filter(|a| !a.starts_with("--"))
        .map(String::as_str)
        .ok_or_else(|| format!("which {what}?"))
}

/// Signs one document and prints it with its signature.
pub(crate) fn sign(args: &[String]) -> Result<(), String> {
    let path = subject(args, "document")?;
    let seed = seed(args, "LAICAI_SIGNER_SEED", DEMO_SIGNER)?;
    let signed = Signed::new(read(path)?, &seed).map_err(|e| format!("{path}: {e}"))?;
    println!("{}", signed.to_json());
    Ok(())
}

/// Puts a claim and its signed documents into one file. It checks
/// nothing; that is for whoever receives it.
pub(crate) fn pack(args: &[String]) -> Result<(), String> {
    let claim = flag(args, "--claim").ok_or("--claim is required")?;
    let documents = args
        .iter()
        .filter(|a| *a != "--claim" && *a != claim)
        .map(|path| Signed::from_json(&read(path)?).map_err(|e| format!("{path}: {e}")))
        .collect::<Result<_, _>>()?;
    let pack = Pack {
        claim: read(claim)?,
        documents,
    };
    println!("{}", pack.to_json());
    Ok(())
}

/// Works the claim in a pack out again and says what it rests on.
pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let path = subject(args, "pack")?;
    let trusted = flag(args, "--trust").ok_or("--trust is required")?;
    let trust = Trust::from_json(&read(trusted)?).map_err(|e| format!("{trusted}: {e}"))?;
    let pack = Pack::from_json(&read(path)?).map_err(|e| format!("{path}: {e}"))?;
    let found = recheck(&pack, &trust).map_err(|e| format!("{path}: not confirmed: {e}"))?;
    println!(
        "confirmed: {} on {} is worth {}",
        found.client, found.as_of, found.nav
    );
    println!("  {:<14} {:>18} {:>22}", "cash", "", found.cash.to_string());
    for line in &found.positions {
        println!(
            "  {:<14} {:>18} {:>22}",
            line.isin,
            line.units.to_string(),
            line.value.to_string()
        );
    }
    println!("if these signed the truth:");
    for (kind, name) in &found.sources {
        println!("  {kind:<10} {name}");
    }
    Ok(())
}
