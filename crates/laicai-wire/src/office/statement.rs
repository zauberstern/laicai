//! What came after the opening day: the lines of a client's statements,
//! booked, and the notices that came with them, sealed.
//!
//! Whatever a line says beside its figures was written by somebody else.
//! It is kept with the booking, and leaves only as a handle or a
//! pseudonym.

use laicai_book::{Command, Ledger, Transfer, TransferError, code};
use laicai_core::{AccountId, CellId, Currency, CustodianId, Money, TransferId};
use laicai_gate::chart;
use serde_json::Value;

use super::{Opening, Part, Read, wrong};
use crate::world::{Annotation, Document, World};

/// Books the client's `transactions` in the order the file gives them, so
/// that a line added at the end is the only thing a journal lacks.
pub(super) fn transactions(
    part: &Part<'_>,
    cell: CellId,
    base: Currency,
    world: &mut World,
    opening: &mut Opening,
) -> Read<()> {
    for (at, value) in part.list("transactions")? {
        let line = Part::of(
            value,
            at,
            &[
                "date",
                "received",
                "paid",
                "currency",
                "at",
                "counterparty",
                "memo",
                "dividend_of",
                "withheld",
            ],
        )?;
        let date = line.date("date")?;
        if date <= opening.as_of {
            return wrong(
                &line.path("date"),
                "not after the opening day, whose cash has this in it already",
            );
        }
        let currency = if line.has("currency") {
            line.currency("currency")?
        } else {
            base
        };
        let custodian = custodian(&line, world)?.unwrap_or(CustodianId::HOUSE);
        let cash = chart::cash_at(cell, custodian, currency);
        if opening.book.account(cash).is_none() {
            return wrong(
                &line.at,
                format!(
                    "the client has no {} there; give the opening cash, \"0.00\" if there was none",
                    currency.code()
                ),
            );
        }
        let annotation = Annotation {
            counterparty: words(&line, "counterparty")?,
            memo: words(&line, "memo")?,
        };
        let booked = match (line.has("received"), line.has("paid")) {
            (true, false) => received(&line, cell, currency, date, cash, world, opening)?,
            (false, true) => {
                for key in ["dividend_of", "withheld"] {
                    if line.has(key) {
                        return wrong(&line.path(key), "a dividend is received");
                    }
                }
                let capital = chart::account(cell, Ledger::currency(currency), code::CAPITAL, 0);
                move_cash(&line, "paid", (cash, capital), currency, date, opening)?
            }
            _ => return wrong(&line.at, "a line is either `received` or `paid`"),
        };
        if annotation.counterparty.is_some() || annotation.memo.is_some() {
            world.annotations.insert(booked, annotation);
        }
    }
    Ok(())
}

/// Money in. A dividend is income of the share that paid it, with the tax
/// withheld from it; anything else is capital the client brought.
fn received(
    line: &Part<'_>,
    cell: CellId,
    currency: Currency,
    date: u32,
    cash: AccountId,
    world: &World,
    opening: &mut Opening,
) -> Read<TransferId> {
    let money = Ledger::currency(currency);
    if !line.has("dividend_of") {
        if line.has("withheld") {
            return wrong(&line.path("withheld"), "say whose dividend, `dividend_of`");
        }
        let capital = chart::account(cell, money, code::CAPITAL, 0);
        return move_cash(line, "received", (capital, cash), currency, date, opening);
    }
    let place = line.path("dividend_of");
    let Some((instrument, _)) = world.by_isin(line.text("dividend_of")?) else {
        return wrong(&place, "not an instrument in this file");
    };
    let income = chart::account(cell, money, code::INCOME, instrument.0);
    if opening.book.account(income).is_none() {
        return wrong(&place, "the client did not open with this in that currency");
    }
    if line.has("withheld") {
        let tax = chart::account(cell, money, code::TAX_WITHHELD, instrument.0);
        move_cash(line, "withheld", (income, tax), currency, date, opening)?;
    }
    move_cash(line, "received", (income, cash), currency, date, opening)
}

/// Books the amount under `key`, from the first account to the second.
fn move_cash(
    line: &Part<'_>,
    key: &str,
    (from, to): (AccountId, AccountId),
    currency: Currency,
    date: u32,
    opening: &mut Opening,
) -> Read<TransferId> {
    let amount: Money = line.money(key, currency)?;
    if amount.minor() <= 0 {
        return wrong(&line.path(key), "an amount is more than nothing");
    }
    let id = TransferId(opening.next);
    opening.next += 1;
    let Ok(units) = u128::try_from(amount.minor()) else {
        return wrong(&line.path(key), "an amount is more than nothing");
    };
    let money = Ledger::currency(currency);
    let command = Command::CreateTransfers {
        now: opening.book.clock(),
        transfers: vec![Transfer::new(id, from, to, units, money, date)],
    };
    let reply = opening.book.execute(&command);
    match reply.transfer_errors[..] {
        [] => {}
        // The money may have come in by a booking, which is the journal's
        // to know. The book that is served from decides.
        [(_, TransferError::ExceedsCredits)] => opening.unfunded.push(line.at.clone()),
        _ => {
            return wrong(
                &line.at,
                format!("the book refused this: {:?}", reply.transfer_errors),
            );
        }
    }
    opening.commands.push(command);
    Ok(id)
}

/// Files the client's `documents`: notices as text, none of them booked.
pub(super) fn documents(part: &Part<'_>, cell: CellId, world: &mut World) -> Read<()> {
    for (at, value) in part.list("documents")? {
        let notice = Part::of(value, at, &["date", "at", "text"])?;
        let document = Document {
            date: notice.date("date")?,
            custodian: custodian(&notice, world)?,
            text: match words(&notice, "text")? {
                Some(text) => text,
                None => return wrong(&notice.path("text"), "missing"),
            },
        };
        world.documents.entry(cell).or_default().push(document);
    }
    Ok(())
}

/// The bank a line or a notice names, if it names one.
fn custodian(part: &Part<'_>, world: &World) -> Read<Option<CustodianId>> {
    if !part.has("at") {
        return Ok(None);
    }
    let id = CustodianId(part.small_id("at")?);
    if world.custodians.contains_key(&id) {
        Ok(Some(id))
    } else {
        wrong(&part.path("at"), "not the id of a custodian in this file")
    }
}

/// Somebody's words. Empty ones are refused: a counterparty is withheld
/// wherever it appears, and an empty string appears everywhere.
fn words(part: &Part<'_>, key: &str) -> Read<Option<String>> {
    match part.fields.get(key).map(Value::as_str) {
        None => Ok(None),
        Some(Some(said)) if !said.trim().is_empty() => Ok(Some(said.to_owned())),
        Some(_) => wrong(&part.path(key), "expected a string that is not empty"),
    }
}
