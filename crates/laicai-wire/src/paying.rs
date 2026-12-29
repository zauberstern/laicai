//! A payment house, and the signed total of what is in it.
//!
//! [`laicai_gate::paying`] is the house. This is what it says to those
//! outside: how amounts and assets are written, and a statement for every
//! party that what it has is counted in the total ([`statements`]), which
//! the party can check by itself ([`check_statement`]). What it is told is
//! read in [`orders`] and done in [`desk`].

pub mod desk;
pub mod orders;

use ed25519_dalek::VerifyingKey;
use laicai_book::{Book, Ledger};
use laicai_core::{CellId, Currency, Digest, InstrumentId, Money, Units, hex};
pub use laicai_gate::paying::{clock, day, house, release};
use laicai_seal::Notary;
use laicai_seal::total::{Node, Of, Part, Proof, SignedTotal};
use serde_json::{Value, json};

use self::house::{House, Place};

/// How the assets that are not money are written, before their number.
const UNITS: &str = "units:";

/// `EUR`, or `units:7001` for the units of an instrument.
#[must_use]
pub fn asset_name(asset: Ledger) -> String {
    match (asset.as_currency(), asset.as_instrument()) {
        (Some(currency), _) => currency.code().to_owned(),
        (None, Some(instrument)) => format!("{UNITS}{}", instrument.0),
        (None, None) => format!("ledger {}", asset.0),
    }
}

/// Reads what [`asset_name`] writes.
#[must_use]
pub fn asset(name: &str) -> Option<Ledger> {
    let Some(number) = name.strip_prefix(UNITS) else {
        return Currency::from_code(name).map(Ledger::currency);
    };
    let number: u32 = number.parse().ok().filter(|n| *n > 0)?;
    let ledger = Ledger::instrument(InstrumentId(number));
    // Written one way only, so that a name is as good as a number.
    (asset_name(ledger) == name).then_some(ledger)
}

/// An amount as it is written: `101.25`, without its asset.
#[must_use]
pub fn amount_text(asset: Ledger, amount: u128) -> String {
    let amount = i128::try_from(amount).unwrap_or(i128::MAX);
    match asset.as_currency() {
        Some(currency) => {
            let text = Money::from_minor(amount, currency).to_string();
            text.split(' ').next().unwrap_or_default().to_owned()
        }
        None => Units(amount).to_string(),
    }
}

/// Reads an amount that is not less than nothing.
#[must_use]
pub fn amount(asset: Ledger, text: &str) -> Option<u128> {
    let amount = match asset.as_currency() {
        Some(currency) => Money::parse(text, currency).ok()?.minor(),
        None => Units::parse(text).ok()?.0,
    };
    u128::try_from(amount).ok()
}

/// A statement for every party, in every asset: what it has, and the proof
/// that this is in the total the notary signs. `secret` is the notary's.
///
/// # Errors
///
/// Says why there is no total.
pub fn statements(
    house: &House,
    cell: CellId,
    book: &Book,
    secret: &[u8; 32],
) -> Result<Vec<Value>, String> {
    let notary = Notary::from_seed(secret);
    let second = book.clock() / clock::SECOND;
    let count = u32::try_from(book.clock() % clock::SECOND).unwrap_or(u32::MAX);
    let mut all = Vec::new();
    for asset in house.assets() {
        let of = Of {
            cell: cell.0,
            asset: asset.0,
            second,
            count,
        };
        let mut parts = Vec::new();
        for party in house.parties() {
            let has = house.balance(book, Place { party, asset });
            let amount =
                u128::try_from(has).map_err(|_| format!("party {party} has less than nothing"))?;
            parts.push(Part { party, amount });
        }
        let made = notary.total(secret, of, &parts);
        let (total, proofs) = made.map_err(|e| format!("no total: {e}"))?;
        let write = |proof: &Proof| statement(&total, proof);
        all.extend(proofs.iter().map(write));
    }
    Ok(all)
}

fn statement(total: &SignedTotal, proof: &Proof) -> Value {
    let asset = Ledger(total.of.asset);
    let text = |amount| amount_text(asset, amount);
    let beside = |node: &Node| json!([text(node.sum), node.hash.to_hex()]);
    json!({
        "laicai_balance": 1,
        "cell": total.of.cell,
        "asset": asset_name(asset),
        "at": clock::written(total.of.second),
        "second": total.of.second,
        "count": total.of.count,
        "party": proof.part.party,
        "balance": text(proof.part.amount),
        "salt": hex::encode(&proof.salt),
        "place": proof.place,
        "beside": proof.beside.iter().map(beside).collect::<Vec<_>>(),
        "total": {
            "parties": total.parties,
            "sum": text(total.sum),
            "root": total.root.to_hex(),
            "signature": hex::encode(&total.signature),
        },
    })
}

/// Checks a statement of [`statements`] and says what it comes to: who has
/// how much, in a total of how much. All that has to be trusted is the
/// notary's key.
///
/// A house can do more within a second, so a moment is the second and its
/// `count`. Two parties who are shown different totals for the same moment
/// have caught the house, and do well to compare.
///
/// # Errors
///
/// It is no such statement, or it does not prove what it says.
pub fn check_statement(statement: &Value, notary: &VerifyingKey) -> Result<String, String> {
    let (total, proof) = read(statement).ok_or("this is no statement of a balance")?;
    // What it says in words has to be what was proven.
    if *statement != self::statement(&total, &proof) {
        return Err("this statement says more than was signed".into());
    }
    total.verify(notary, &proof).map_err(|e| e.to_string())?;
    let asset = Ledger(total.of.asset);
    Ok(format!(
        "party {} has {} {} at {}, in a total of {} for {} parties",
        proof.part.party,
        amount_text(asset, proof.part.amount),
        asset_name(asset),
        clock::written(total.of.second),
        amount_text(asset, total.sum),
        total.parties,
    ))
}

fn read(statement: &Value) -> Option<(SignedTotal, Proof)> {
    let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    let bytes = |v: &Value| hex::decode(v.as_str()?);
    let asset = asset(statement.get("asset")?.as_str()?)?;
    let amount = |v: &Value| amount(asset, v.as_str()?);
    let node = |v: &Value| {
        Some(Node {
            sum: amount(v.get(0)?)?,
            hash: Digest::from_hex(v.get(1)?.as_str()?)?,
        })
    };
    let total = statement.get("total")?;
    let signed = SignedTotal {
        of: Of {
            cell: number(statement.get("cell")?)?,
            asset: asset.0,
            second: statement.get("second")?.as_u64()?,
            count: number(statement.get("count")?)?,
        },
        parties: number(total.get("parties")?)?,
        sum: amount(total.get("sum")?)?,
        root: Digest::from_hex(total.get("root")?.as_str()?)?,
        signature: bytes(total.get("signature")?)?.try_into().ok()?,
    };
    let beside = statement.get("beside")?.as_array()?;
    let proof = Proof {
        part: Part {
            party: number(statement.get("party")?)?,
            amount: amount(statement.get("balance")?)?,
        },
        salt: bytes(statement.get("salt")?)?.try_into().ok()?,
        place: number(statement.get("place")?)?,
        beside: beside.iter().map(node).collect::<Option<_>>()?,
    };
    Some((signed, proof))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_and_amounts_are_written_one_way() {
        for name in ["EUR", "JPY", "units:7001"] {
            assert_eq!(asset_name(asset(name).unwrap()), name);
        }
        for wrong in ["eur", "units:", "units:0", "units:07", "units:+7", "7001"] {
            assert_eq!(asset(wrong), None, "{wrong}");
        }
        let eur = asset("EUR").unwrap();
        assert_eq!(amount(eur, "101.25"), Some(10_125));
        assert_eq!(amount_text(eur, 10_125), "101.25");
        assert_eq!(amount(eur, "-1"), None);
        let units = asset("units:7001").unwrap();
        let text = amount_text(units, amount(units, "12.5").unwrap());
        assert_eq!(amount(units, &text), Some(12_500_000));
    }
}
