//! `laicai sign`, `laicai pack` and `laicai recheck`: a net asset value
//! an outsider can work out again.

use laicai_proof::{Pack, Signed, Trust, plain, recheck};
use serde_json::Value;

use crate::args::{Args, DEMO_SIGNER};

fn read(path: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", plain(path)))?;
    laicai_proof::read(&text).map_err(|e| format!("{}: {e}", plain(path)))
}

/// Signs one document and prints it with its signature.
pub(crate) fn sign(args: &Args) -> Result<(), String> {
    let path = args.word("sign takes one document")?;
    let seed = args.seed("LAICAI_SIGNER_SEED", DEMO_SIGNER)?;
    let signed = Signed::new(read(path)?, &seed).map_err(|e| format!("{}: {e}", plain(path)))?;
    println!("{}", signed.to_json());
    Ok(())
}

/// Puts a claim and its signed documents into one file. It checks
/// nothing; that is for whoever receives it.
pub(crate) fn pack(args: &Args) -> Result<(), String> {
    let claim = args.flag("--claim").ok_or("--claim is required")?;
    let documents = args
        .words
        .iter()
        .map(|path| Signed::from_json(&read(path)?).map_err(|e| format!("{}: {e}", plain(path))))
        .collect::<Result<_, _>>()?;
    let pack = Pack {
        claim: read(claim)?,
        documents,
    };
    println!("{}", pack.to_json());
    Ok(())
}

/// Works the claim in a pack out again and says what it rests on.
pub(crate) fn run(args: &Args) -> Result<(), String> {
    let trusted = args.flag("--trust").ok_or("--trust is required")?;
    let path = args.word("recheck takes one pack")?;
    let trust =
        Trust::from_json(&read(trusted)?).map_err(|e| format!("{}: {e}", plain(trusted)))?;
    let pack = Pack::from_json(&read(path)?).map_err(|e| format!("{}: {e}", plain(path)))?;
    let found =
        recheck(&pack, &trust).map_err(|e| format!("{}: not confirmed: {e}", plain(path)))?;
    println!(
        "confirmed: {} on {} is worth {}",
        plain(&found.client),
        plain(&found.as_of),
        found.nav
    );
    println!("  {:<14} {:>18} {:>22}", "cash", "", found.cash.to_string());
    for line in &found.positions {
        println!(
            "  {:<14} {:>18} {:>22}",
            plain(&line.isin),
            line.units.to_string(),
            line.value.to_string()
        );
    }
    println!("if these signed the truth:");
    for (kind, name) in &found.sources {
        println!("  {kind:<10} {}", plain(name));
    }
    Ok(())
}
