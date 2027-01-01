//! What is in the books already, or waits, and looks like a proposal.
//!
//! A notice stays listed after its booking is posted, the same notice can
//! arrive twice, and a bank's statement has the dividend its notice was
//! about. So whoever approves is shown the bookings made from the same
//! document, and those with the same figures wherever they came from. It is
//! a reason to look, and no more: two equal payments on one day do happen.
//!
//! A capital call is known by its figures in [`super::shape`], which finds
//! it on any day and under another account of the holding. Here it is known
//! by its document alone.
//!
//! The agent is not told. What a sealed document says would be told by
//! that too: an agent could propose what it guesses and hear whether the
//! books have it. So nothing happens when the agent proposes, and the
//! question is asked each time a person looks. Then two copies proposed
//! together are both seen, whichever came first.

use laicai_book::{Ledger, PendingState, code};
use laicai_core::{CellId, CustodianId, InstrumentId, Money};
use laicai_gate::{Event, chart};
use serde_json::{Value, json};

use super::Gateway;
use super::restart::PROPOSALS_FROM;
use super::review::{Held, Waiting};
use super::say::{amount, date};
use super::shape::{LISTED, READ, read};

/// What a proposal was of, as far as another can be of the same.
#[derive(Clone, Debug)]
pub(super) struct Proposed {
    /// `None` if the office no longer has the security it was of.
    figures: Option<Figures>,
    /// The digest of the document its evidence was in.
    document: Option<String>,
    at: CustodianId,
}

/// What two bookings of one event agree in. The money is what moved in
/// cash, since a statement line need not say what was withheld.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Figures {
    kind: &'static str,
    of: Subject,
    day: u32,
    cash: Money,
}

/// What an event is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Subject {
    /// A security or a private holding, wherever it is kept.
    Paper(InstrumentId),
    /// The bank that charged a fee, which names nothing else.
    Bank(CustodianId),
}

/// What is left of `money` without `part`.
fn less(money: Money, part: Money) -> Option<Money> {
    let taken = Money::from_minor(part.minor().checked_neg()?, part.currency());
    money.checked_add(taken).ok()
}

impl Figures {
    fn of(event: &Event, at: CustodianId) -> Option<Figures> {
        let (kind, of, day, cash) = match *event {
            Event::Dividend {
                instrument,
                gross,
                withheld,
                effective,
            } => {
                let net = less(gross, withheld)?;
                ("dividend", Subject::Paper(instrument), effective, net)
            }
            Event::ReturnOfCapital {
                instrument,
                amount,
                effective,
            } => {
                let of = Subject::Paper(instrument);
                ("return_of_capital", of, effective, amount)
            }
            Event::Split {
                instrument,
                cash_in_lieu,
                effective,
                ..
            } => ("split", Subject::Paper(instrument), effective, cash_in_lieu),
            Event::Fee { amount, effective } => ("fee", Subject::Bank(at), effective, amount),
            Event::CapitalCall {
                fund,
                amount,
                effective,
            } => ("capital_call", Subject::Paper(fund), effective, amount),
            Event::Distribution {
                fund,
                amount,
                effective,
                ..
            } => ("distribution", Subject::Paper(fund), effective, amount),
            Event::Purchase {
                instrument,
                amount,
                costs,
                effective,
                ..
            } => {
                let paid = amount.checked_add(costs).ok()?;
                ("purchase", Subject::Paper(instrument), effective, paid)
            }
            Event::Sale {
                instrument,
                amount,
                costs,
                effective,
                ..
            } => {
                let fetched = less(amount, costs)?;
                ("sale", Subject::Paper(instrument), effective, fetched)
            }
        };
        Some(Figures {
            kind,
            of,
            day,
            cash,
        })
    }

    /// As a reviewer reads them.
    fn shown(&self) -> Value {
        json!({
            "kind": self.kind, "date": date(self.day),
            "amount": amount(self.cash), "currency": self.cash.currency().code(),
        })
    }
}

impl Gateway {
    /// Remembers what proposal `id` of `cell` is of: `reading`, proposed
    /// `at` a bank, as `brief` was logged with it.
    pub(super) fn remember(
        &mut self,
        (cell, id): (CellId, u64),
        reading: Option<&Event>,
        at: CustodianId,
        brief: &Value,
    ) {
        let proposed = Proposed {
            figures: reading.and_then(|event| Figures::of(event, at)),
            document: brief["document_digest"].as_str().map(str::to_owned),
            at,
        };
        self.proposed.insert((cell, id), proposed);
    }

    /// The bookings, made or waiting, that have the document or the figures
    /// of `waiting`, and whether all of them could be read. `None` if there
    /// is nothing to look at.
    pub(super) fn booked_before(&self, cell: CellId, waiting: &Waiting) -> Option<Value> {
        let Held::Known(reserved) = &waiting.held else {
            return None;
        };
        // A reservation that is gone can only be declined.
        if !reserved.is_open(self.book()) {
            return None;
        }
        let proposal = reserved.proposal();
        let figures = Figures::of(&proposal.reading, proposal.at);
        let document = waiting.brief["document_digest"].as_str();
        let is_call = matches!(proposal.reading, Event::CapitalCall { .. });
        let (mut bookings, mut whole) = (Vec::new(), true);
        for ((_, id), other) in self.proposed.range((cell, 0)..=(cell, u64::MAX)) {
            let same_document = document.is_some() && other.document.as_deref() == document;
            let same_figures = figures.is_some() && other.figures == figures;
            let enough = same_document || same_figures && !is_call;
            if *id == proposal.id || !enough {
                continue;
            }
            let status = match self.state_of(cell, *id) {
                Ok(Some(PendingState::Open)) => "waits",
                Ok(Some(PendingState::Posted)) => "booked",
                // One that was declined or has lapsed came to nothing.
                Ok(_) => continue,
                Err(_) => {
                    whole = false;
                    continue;
                }
            };
            let mut row = other.figures.as_ref().map_or(json!({}), Figures::shown);
            row["reservation"] = json!(id);
            row["custodian"] = json!(other.at.0);
            row["status"] = json!(status);
            row["same_document"] = json!(same_document);
            row["same_figures"] = json!(same_figures);
            bookings.push(row);
        }
        if let Some(figures) = figures {
            let (lines, all) = self.lines_like(cell, &figures);
            bookings.extend(lines);
            whole &= all;
        }
        if bookings.is_empty() && whole {
            return None;
        }
        // The same document is the better reason of the two.
        bookings.sort_by_key(|row| row["same_document"] != true);
        let more = bookings.len().saturating_sub(LISTED);
        bookings.truncate(LISTED);
        let mut before = json!({ "bookings": bookings, "all_bookings_read": whole });
        if more > 0 {
            before["and_others"] = json!(more);
        }
        Some(before)
    }

    /// The lines of the office file with these figures, and whether every
    /// line was read. It says of a dividend and of a holding's distribution
    /// what they are. Any other line is money in or out.
    fn lines_like(&self, cell: CellId, figures: &Figures) -> (Vec<Value>, bool) {
        let code = match figures.kind {
            "dividend" => code::INCOME,
            "distribution" => code::DISTRIBUTED,
            _ => return (Vec::new(), true),
        };
        let Subject::Paper(paper) = figures.of else {
            return (Vec::new(), true);
        };
        let money = Ledger::currency(figures.cash.currency());
        let account = chart::account(cell, money, code, paper.0);
        let (postings, whole) = read(self.world.book.postings_of(account), READ);
        let of_the_office = postings.into_iter().filter(|p| {
            p.transfer.0 < PROPOSALS_FROM
                && p.effective == figures.day
                && i128::try_from(p.amount) == Ok(figures.cash.minor())
                // The tax on a dividend leaves the same account.
                && self.book().account(p.credit).is_none_or(|a| a.code != code::TAX_WITHHELD)
        });
        let lines = of_the_office.map(|_| {
            let mut row = figures.shown();
            row["from"] = json!("the office file");
            row["status"] = json!("booked");
            row["same_document"] = json!(false);
            row["same_figures"] = json!(true);
            row
        });
        (lines.collect(), whole)
    }
}
