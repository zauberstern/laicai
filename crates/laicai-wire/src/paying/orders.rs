//! What a payment house is told: the file that says who is in it, and the
//! orders, one to a line.
//!
//! Where the house file has keys, every line is a signed order. Its signer
//! wrote the order as text and signed exactly that text, together with the
//! house it is for, who they are, and a number of their own that has to
//! rise. So a line that was changed, that was meant for another house, or
//! that was heard before does nothing. Parties sign what is about their own
//! money. The house signs the rest: the time, money that came in, who is
//! suspended, and the end of the day.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use laicai_book::Ledger;
use laicai_core::{CellId, Digest, Domain, hex};
use serde_json::{Value, json};

use super::clock::midnight;
use super::house::{Heard, House, Name, Order, Refusal, Sum};
use super::{amount, asset, asset_name};
use crate::fields::{Fields, Read, day, json as read_json};

/// What a payment's priority is if its order does not say.
const USUAL: u8 = 5;

/// Who signs for the house itself, where parties have their numbers.
pub const HOUSE: u32 = 0;

/// How far above a signer's last number the next may be. Without an end to
/// it, one slip of the hand or one stolen key could use up all there are. It
/// is far enough for a signer who takes the time in milliseconds.
pub const FURTHEST: u64 = 10_000_000_000_000;

/// A house file, read.
pub struct Charter {
    /// Where the house is in its book.
    pub cell: CellId,
    /// The day it opened, as a date.
    pub opened: u32,
    /// What it deals in.
    pub assets: BTreeSet<Ledger>,
    /// Who is in it, for whoever reads the answers.
    pub names: BTreeMap<u32, String>,
    /// Who signs with what, [`HOUSE`] among them. Empty if nobody signs.
    keys: BTreeMap<u32, VerifyingKey>,
}

/// An order.
pub enum Ask {
    /// The time, in seconds since 1970.
    Time(u64),
    /// Money came in for a party, by the party's number for it.
    Bring(Name, Sum),
    /// A party takes money out.
    Take(Name, Sum),
    /// A payment.
    Pay(Order),
    /// A payment is taken back.
    Cancel(Name),
    /// A payment gets another priority.
    Change(Name, u8),
    /// A party keeps money for what is urgent.
    Keep(u32, Sum),
    /// A party limits what it pays one other or all, or no longer does.
    Limit(u32, Ledger, Option<u32>, Option<u64>),
    /// A party is suspended.
    Suspend(u32),
    /// A party is let back.
    Readmit(u32),
    /// What does everybody still have to bring?
    Needs,
    /// The day is over.
    Close,
}

fn small(n: u64, what: &str) -> Read<u32> {
    let number = u32::try_from(n).ok().filter(|n| *n > 0);
    number.ok_or_else(|| format!("{what} run from 1 to {}", u32::MAX))
}

/// A public key as a house file has it.
fn key(text: &str) -> Read<VerifyingKey> {
    let bytes = hex::decode(text).and_then(|b| b.try_into().ok());
    let key = bytes.and_then(|b| VerifyingKey::from_bytes(&b).ok());
    // Under a weak key a signature can be good for more than one order.
    key.filter(|key| !key.is_weak())
        .ok_or_else(|| format!("a `key` is an ed25519 public key in 64 hex digits, not `{text}`"))
}

/// A line of orders, taken in.
pub enum Line {
    /// An order, and which it was of its signer's if it was signed.
    Order(Ask, Option<Heard>),
    /// A signed order that is not to be done, and why. The line came from
    /// somebody else, so it is no reason to stop.
    Refused(String),
}

impl Charter {
    /// Reads a house file.
    ///
    /// # Errors
    ///
    /// Says what is wrong with it.
    pub fn parse(text: &str) -> Read<Charter> {
        let mut file = Fields::of("the house", read_json(text)?)?;
        if file.number("laicai_house")? != 1 {
            return Err("`laicai_house` must be 1, the only version there is".into());
        }
        let cell = CellId(small(file.number("cell")?, "cells")?);
        let opened = file.text("opened")?;
        let opened = day(&opened)
            .filter(|day| midnight(*day).is_some())
            .ok_or_else(|| format!("`opened` must be a yyyy-mm-dd date, got `{opened}`"))?;
        let mut keys = BTreeMap::new();
        if file.has("key") {
            keys.insert(HOUSE, key(&file.text("key")?)?);
        }
        let (Value::Array(listed), Value::Array(entries)) =
            (file.take("assets")?, file.take("parties")?)
        else {
            return Err("`assets` and `parties` must be lists".into());
        };
        file.done()?;
        let mut assets = BTreeSet::new();
        for entry in listed {
            let name = entry.as_str().unwrap_or_default();
            let asset = asset(name).ok_or_else(|| {
                format!("an asset is a currency or `units:` and a number, not {entry}")
            })?;
            if !assets.insert(asset) {
                return Err(format!("{name} is listed twice"));
            }
        }
        let mut names = BTreeMap::new();
        for entry in entries {
            let mut entry = Fields::of("a party", entry)?;
            let id = small(entry.number("id")?, "ids")?;
            // Who this is, for whoever reads the file. The book knows
            // parties by number.
            let name = entry.text("name")?;
            if entry.has("key") {
                keys.insert(id, key(&entry.text("key")?)?);
            }
            entry.done()?;
            if names.insert(id, name).is_some() {
                return Err(format!("party {id} is listed twice"));
            }
        }
        if assets.is_empty() || names.is_empty() {
            return Err("a house needs assets and parties".into());
        }
        // With a key missing, somebody's orders would be done unsigned.
        if !keys.is_empty() && keys.len() != names.len() + 1 {
            return Err("either the house and all its parties have a `key`, or nobody has".into());
        }
        Ok(Charter {
            cell,
            opened,
            assets,
            names,
            keys,
        })
    }

    /// Whether orders have to be signed here.
    #[must_use]
    pub fn is_signed(&self) -> bool {
        !self.keys.is_empty()
    }

    /// What is signed for an order: its text, with everything that keeps it
    /// from being taken for another one. The day the house opened is there so
    /// that a house that begins anew does not do its old orders again.
    fn message(&self, by: u32, number: u64, order: &str) -> Option<Digest> {
        let house = self.keys.get(&HOUSE)?.as_bytes();
        Some(Domain::SignedOrder.hash_parts(&[
            &self.cell.0.to_le_bytes(),
            &self.opened.to_le_bytes(),
            house,
            &by.to_le_bytes(),
            &number.to_le_bytes(),
            order.as_bytes(),
        ]))
    }

    /// Signs an order and writes it as a line. `secret` is the signer's own.
    ///
    /// # Errors
    ///
    /// The house could not do this order, or not on this signature.
    pub fn sign(&self, by: u32, number: u64, order: &str, secret: &[u8; 32]) -> Read<String> {
        let order = order.trim();
        let key = SigningKey::from_bytes(secret);
        let who = signer(by);
        if !self.is_signed() {
            return Err("the house file has no keys, so nobody signs orders here".into());
        }
        if self.keys.get(&by) != Some(&key.verifying_key()) {
            return Err(format!("this is not the key the house file has for {who}"));
        }
        if number == 0 {
            return Err("numbers run from 1".into());
        }
        let ask = Ask::parse(order, self)?;
        may_say(&ask, by)?;
        self.sign_anything(by, number, order, secret)
    }

    /// Signs whatever it is told to, as somebody would who does not ask
    /// whether the house takes it. For the simulator and for tests.
    ///
    /// # Errors
    ///
    /// The house has no key.
    pub fn sign_anything(
        &self,
        by: u32,
        number: u64,
        order: &str,
        secret: &[u8; 32],
    ) -> Read<String> {
        let key = SigningKey::from_bytes(secret);
        let message = self.message(by, number, order).ok_or("there is no key")?;
        let by = if by == HOUSE {
            json!("house")
        } else {
            json!(by)
        };
        let line = json!({
            "by": by,
            "number": number,
            "order": order,
            "signature": hex::encode(&key.sign(&message.0).to_bytes()),
        });
        Ok(line.to_string())
    }

    /// Takes in a line of orders: the order itself, or a signed one if the
    /// house has keys.
    ///
    /// # Errors
    ///
    /// It is no such line.
    pub fn read(&self, line: &str) -> Read<Line> {
        if !self.is_signed() {
            return Ok(Line::Order(Ask::parse(line, self)?, None));
        }
        let mut line = Fields::of("a line", read_json(line)?)?;
        if !line.has("signature") {
            return Err(
                "orders are signed here: a line has `by`, `number`, `order` and `signature`, as \
                 `laicai sign-orders` writes them"
                    .into(),
            );
        }
        let by = match line.take("by")? {
            Value::String(house) if house == "house" => Some(HOUSE),
            by => by.as_u64().and_then(|by| u32::try_from(by).ok()),
        };
        let number = line.number("number")?;
        let (order, signature) = (line.text("order")?, line.text("signature")?);
        line.done()?;
        // From here on it is what its signer wrote that is right or wrong.
        let key = by.and_then(|by| Some((by, self.keys.get(&by)?)));
        let Some((by, key)) = key else {
            return Ok(Line::Refused("nobody in this house signs like that".into()));
        };
        let message = self.message(by, number, &order).unwrap_or_default();
        let signature = hex::decode(&signature).and_then(|s| s.try_into().ok());
        let signature = signature.map(|bytes| Signature::from_bytes(&bytes));
        if signature.is_none_or(|s| key.verify_strict(&message.0, &s).is_err()) {
            let who = signer(by);
            return Ok(Line::Refused(format!("this is not signed by {who}")));
        }
        let ask = Ask::parse(&order, self).and_then(|ask| may_say(&ask, by).map(|()| ask));
        let heard = Heard::new(by, number, message);
        Ok(match ask {
            Ok(ask) => Line::Order(ask, Some(heard)),
            Err(why) => Line::Refused(why),
        })
    }

    /// The house of this file, with nothing done in it yet.
    #[must_use]
    pub fn house(&self) -> House {
        let parties = self.names.keys().copied().collect();
        House::new(self.cell, parties, self.assets.clone())
    }

    /// The party in field `key`, who has to be one of the house's.
    fn party(&self, fields: &mut Fields<'_>, key: &str) -> Read<u32> {
        let number = fields.number(key)?;
        let known = u32::try_from(number).ok();
        known
            .filter(|id| self.names.contains_key(id))
            .ok_or_else(|| format!("there is no party {number} in this house"))
    }

    fn name(&self, fields: &mut Fields<'_>) -> Read<Name> {
        Ok(Name {
            party: self.party(fields, "party")?,
            key: fields.number("key")?,
        })
    }

    fn asset(&self, fields: &mut Fields<'_>) -> Read<Ledger> {
        let name = fields.text("asset")?;
        asset(&name)
            .filter(|asset| self.assets.contains(asset))
            .ok_or_else(|| format!("the house does not deal in `{name}`"))
    }

    fn sum(&self, fields: &mut Fields<'_>) -> Read<Sum> {
        let asset = self.asset(fields)?;
        let amount = counted(fields, asset)?;
        Ok(Sum { asset, amount })
    }
}

/// The public half of a signer's secret, as a house file has it.
#[must_use]
pub fn public_key(secret: &[u8; 32]) -> String {
    hex::encode(SigningKey::from_bytes(secret).verifying_key().as_bytes())
}

/// Whoever signs as `by`, in words.
#[must_use]
pub fn signer(by: u32) -> String {
    if by == HOUSE {
        "the house".into()
    } else {
        format!("party {by}")
    }
}

/// Whether an order is `by`'s to give.
fn may_say(ask: &Ask, by: u32) -> Read<()> {
    let whose = ask.whose();
    if whose == by {
        return Ok(());
    }
    let (whose, who) = (signer(whose), signer(by));
    Err(format!("this is for {whose} to say, and {who} signed it"))
}

/// An amount written as text, as few as one can write it.
fn counted(fields: &mut Fields<'_>, asset: Ledger) -> Read<u64> {
    let text = fields.text("amount")?;
    let amount = amount(asset, &text).and_then(|a| u64::try_from(a).ok());
    amount.ok_or_else(|| {
        let name = asset_name(asset);
        format!("`amount` must be an amount of {name} as text, such as \"101.25\", got `{text}`")
    })
}

/// `2026-12-23 09:30`, with `:15` after it or not, in seconds since 1970.
fn moment(text: &str) -> Option<u64> {
    let (date, time) = text.split_once([' ', 'T'])?;
    let start = midnight(day(date)?)?;
    let mut parts = time.split(':');
    let mut two = |most: u64| {
        let digits = parts.next()?;
        let two = digits.len() == 2 && digits.bytes().all(|b| b.is_ascii_digit());
        two.then(|| digits.parse().ok())?.filter(|n| *n < most)
    };
    let (hours, minutes) = (two(24)?, two(60)?);
    let seconds = if time.len() > 5 { two(60)? } else { 0 };
    let read = start + hours * 3_600 + minutes * 60 + seconds;
    parts.next().is_none().then_some(read)
}

fn timed(fields: &mut Fields<'_>, key: &str) -> Read<u64> {
    let text = fields.text(key)?;
    moment(&text)
        .ok_or_else(|| format!("`{key}` must be a time such as \"2026-12-23 09:30\", got `{text}`"))
}

impl Ask {
    /// Whether it is known again by its key when it is given again.
    #[must_use]
    pub const fn has_key(&self) -> bool {
        matches!(self, Ask::Bring(..) | Ask::Take(..) | Ask::Pay(_))
    }

    /// Whose it is to give: the party's whose money it is about, or the
    /// house's. That money came in is not the word of who it came in for.
    const fn whose(&self) -> u32 {
        match self {
            Ask::Take(name, _) | Ask::Cancel(name) | Ask::Change(name, _) => name.party,
            Ask::Pay(order) => order.name.party,
            Ask::Keep(party, _) | Ask::Limit(party, ..) => *party,
            Ask::Time(_)
            | Ask::Bring(..)
            | Ask::Suspend(_)
            | Ask::Readmit(_)
            | Ask::Needs
            | Ask::Close => HOUSE,
        }
    }

    fn parse(line: &str, charter: &Charter) -> Read<Ask> {
        const KINDS: &str = "a line is one of `time`, `bring`, `take`, `pay`, `cancel`, `change`, \
                             `keep`, `limit`, `suspend`, `readmit`, `needs` and `close`";
        let line = read_json(line)?;
        let kind = line.as_object().filter(|line| line.len() == 1);
        let kind = kind.and_then(|line| line.keys().next()).ok_or_else(|| {
            if line.get("signature").is_some() {
                "this order is signed, and the house file has no keys to check it with"
            } else {
                KINDS
            }
        })?;
        let kind = kind.clone();
        let mut whole = Fields::of("a line", line)?;
        match kind.as_str() {
            "time" => return Ok(Ask::Time(timed(&mut whole, "time")?)),
            "needs" | "close" => {
                if whole.take(&kind)? != json!(true) {
                    return Err(format!("`{kind}` is `true` and nothing else"));
                }
                let needs = kind == "needs";
                return Ok(if needs { Ask::Needs } else { Ask::Close });
            }
            "bring" | "take" | "pay" | "cancel" | "change" | "keep" | "limit" | "suspend"
            | "readmit" => {}
            _ => return Err(KINDS.into()),
        }
        let mut fields = Fields::of(&kind, whole.take(&kind)?)?;
        let ask = match kind.as_str() {
            "bring" => Ask::Bring(charter.name(&mut fields)?, charter.sum(&mut fields)?),
            "take" => Ask::Take(charter.name(&mut fields)?, charter.sum(&mut fields)?),
            "pay" => Ask::Pay(order(&mut fields, charter)?),
            "cancel" => Ask::Cancel(charter.name(&mut fields)?),
            "change" => Ask::Change(charter.name(&mut fields)?, priority(&mut fields)?),
            "keep" => Ask::Keep(
                charter.party(&mut fields, "party")?,
                charter.sum(&mut fields)?,
            ),
            "limit" => {
                let party = charter.party(&mut fields, "party")?;
                let asset = charter.asset(&mut fields)?;
                let to = if fields.has("to") {
                    Some(charter.party(&mut fields, "to")?)
                } else {
                    None
                };
                // Left out, there is no limit any more.
                let amount = if fields.has("amount") {
                    Some(counted(&mut fields, asset)?)
                } else {
                    None
                };
                Ask::Limit(party, asset, to, amount)
            }
            "suspend" => Ask::Suspend(charter.party(&mut fields, "party")?),
            _ => Ask::Readmit(charter.party(&mut fields, "party")?),
        };
        fields.done()?;
        Ok(ask)
    }
}

fn priority(fields: &mut Fields<'_>) -> Read<u8> {
    let number = fields.number("priority")?;
    u8::try_from(number).map_err(|_| Refusal::Priority(u8::MAX).to_string())
}

fn order(fields: &mut Fields<'_>, charter: &Charter) -> Read<Order> {
    let name = charter.name(fields)?;
    let to = charter.party(fields, "to")?;
    let sum = charter.sum(fields)?;
    let priority = if fields.has("priority") {
        priority(fields)?
    } else {
        USUAL
    };
    let against = if fields.has("against") {
        let mut against = Fields::of("`against`", fields.take("against")?)?;
        let sum = charter.sum(&mut against)?;
        against.done()?;
        Some(sum)
    } else {
        None
    };
    let from = if fields.has("from") {
        let from = timed(fields, "from")?;
        let minute = u32::try_from(from / 60).ok().filter(|_| from % 60 == 0);
        minute.ok_or("`from` is a whole minute")?
    } else {
        0
    };
    let till = if fields.has("till") {
        Some(timed(fields, "till")?)
    } else {
        None
    };
    Ok(Order {
        name,
        to,
        sum,
        priority,
        against,
        from,
        till,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_one_of_three_ways() {
        let nine = midnight(20_261_223).unwrap() + 9 * 3_600;
        assert_eq!(moment("2026-12-23 09:00"), Some(nine));
        assert_eq!(moment("2026-12-23T09:00:07"), Some(nine + 7));
        for wrong in [
            "2026-12-23",
            "09:00",
            "2026-02-30 09:00",
            "2026-12-23 24:00",
            "2026-12-23 9:00",
            "2026-12-23 09:00:",
            "2026-12-23 09:00:00:00",
            "2026-12-23 09:60",
            "2026-12-23 +9:00",
        ] {
            assert_eq!(moment(wrong), None, "{wrong}");
        }
    }
}
