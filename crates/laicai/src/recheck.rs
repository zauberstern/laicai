//! `laicai sign`, `laicai pack` and `laicai recheck`: a net asset value
//! an outsider can work out again.

use laicai_proof::{Pack, Signed, Trust, plain, recheck};
use serde_json::Value;

use crate::seed;

const DEMO_SIGNER: [u8; 32] = [0x44; 32];

fn read(path: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", plain(path)))?;
    laicai_proof::read(&text).map_err(|e| format!("{}: {e}", plain(path)))
}

/// The files a command names, and the one its `option` names. Anything
/// else is an error: an auditor who gave two packs, or misspelled an
/// option, must not read a verdict on less than they asked about.
fn arguments<'a>(args: &'a [String], option: &str) -> Result<(Vec<&'a str>, &'a str), String> {
    let mut files = Vec::new();
    let mut named = None;
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        if arg == option {
            let value = args
                .next()
                .ok_or_else(|| format!("{option} names no file"))?;
            if named.replace(value).is_some() {
                return Err(format!("{option} is given twice"));
            }
        } else if arg.starts_with("--") {
            return Err(format!("`{arg}` is not an option here"));
        } else {
            files.push(arg);
        }
    }
    let named = named.ok_or_else(|| format!("{option} is required"))?;
    Ok((files, named))
}

/// Signs one document and prints it with its signature.
pub(crate) fn sign(args: &[String]) -> Result<(), String> {
    let files: Vec<&String> = args.iter().filter(|a| *a != "--demo-keys").collect();
    let [path] = files[..] else {
        return Err("sign takes one document".into());
    };
    let seed = seed(args, "LAICAI_SIGNER_SEED", DEMO_SIGNER)?;
    let signed = Signed::new(read(path)?, &seed).map_err(|e| format!("{}: {e}", plain(path)))?;
    println!("{}", signed.to_json());
    Ok(())
}

/// Puts a claim and its signed documents into one file. It checks
/// nothing; that is for whoever receives it.
pub(crate) fn pack(args: &[String]) -> Result<(), String> {
    let (files, claim) = arguments(args, "--claim")?;
    let documents = files
        .into_iter()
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
pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let (files, trusted) = arguments(args, "--trust")?;
    let [path] = files[..] else {
        return Err("recheck takes one pack".into());
    };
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
