//! `propose_event`: from what an agent says to a reservation that waits.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{Currency, CustodianId, Digest, InstrumentId, Money, Units};
use laicai_flow::{Action, Handle, Influence, Tool};
use laicai_gate as gate;
use laicai_gate::{Doubt, Event, Finding, Proposal, Route, Second};
use serde_json::{Value, json};

use super::inbox::Reported;
use super::review::{Held, Waiting};
use super::say::{arg_u64, describe, describe_no_rest, parse_date};
use super::{Gateway, MAX_OPEN, Refusal, unreadable};

/// The most memos and documents one proposal may cite as its sources.
pub(super) const MAX_SOURCES: usize = 16;

/// What a reviewer is told of a trade that is not in the file it is said to
/// come from. It may be one that was booked, with a figure changed.
const UNREPORTED: &str = "a bank's file behind this proposal reports no such trade; \
                          see that it is not one that is booked already";

/// Where a proposal comes from.
struct Behind {
    shaped_by: BTreeSet<Influence>,
    doubts: Vec<Doubt>,
    /// The mark of the bank's movement it is.
    movement: Option<Digest>,
    /// What its document is known by.
    document: Option<String>,
    /// Whether a bank's file is behind it that does not report it.
    unreported: bool,
}

/// The answer to a proposal that was not reserved.
fn refused(findings: &[String]) -> Value {
    json!({ "status": "refused", "findings": findings })
}

impl Gateway {
    pub(super) fn propose(&mut self, args: &Value) -> Result<Value, Refusal> {
        let id = arg_u64(args, "id")?
            .filter(|id| *id != 0)
            .ok_or_else(|| Refusal("`id` is required and must not be zero".into()))?;
        if self.reserved().len() >= MAX_OPEN {
            return Err(Refusal(format!(
                "{MAX_OPEN} proposals are waiting for review; none can be added until some are decided"
            )));
        }
        if self.reserved().contains(&id) {
            return Err(Refusal(format!(
                "proposal {id} is already reserved; use a new id"
            )));
        }
        let reading = self.event(
            args.get("reading")
                .ok_or_else(|| Refusal("`reading` is required".into()))?,
        )?;
        let second_reading = args
            .get("second_reading")
            .map(|e| self.event(e))
            .transpose()?
            // It came in the same call from the same agent, whoever the
            // agent says it asked.
            .map(|event| Second {
                by: self.session.agent.clone(),
                event,
            });
        let at = self.custodian(args)?;
        let Behind {
            shaped_by,
            doubts,
            movement,
            document,
            unreported,
        } = match self.behind(args, at)? {
            Ok(behind) => behind,
            Err(findings) => return Ok(refused(&findings)),
        };
        let paid = self.where_paid(args)?;
        let names: Vec<String> = shaped_by.iter().map(ToString::to_string).collect();
        let proposal = Proposal {
            id,
            cell: self.session.grant.cell,
            at,
            by: self.session.agent.clone(),
            reading,
            second_reading,
            shaped_by,
            doubts,
        };
        let securities = self.securities(&proposal.reading);
        match gate::check(self.book(), &securities, &self.config, proposal) {
            Err(why) => Ok(refused(&self.objections(&why.findings))),
            Ok(checked) => {
                let mut findings = describe(checked.findings());
                let legs = checked.transfers().len();
                let route = match checked.route() {
                    Route::Routine => "routine",
                    Route::Review => "review",
                };
                if let Some(refused) = self.open_for(&checked)? {
                    return Ok(refused);
                }
                let (command, reserved) = checked.reserve(self.book().clock());
                let reply = self.execute(command).map_err(unreadable)?;
                if !reply.transfer_errors.is_empty() {
                    let why: Vec<String> = reply
                        .transfer_errors
                        .iter()
                        .map(|(_, e)| format!("the book refused a leg: {e:?}"))
                        .collect();
                    return Ok(refused(&why));
                }
                let mut brief = json!({
                    "reservation": id, "proposed_by": self.session.grant.agent, "route": route,
                    "legs": legs, "reading": args["reading"],
                    "shaped_by_untrusted_text": !names.is_empty(),
                });
                if !names.is_empty() {
                    brief["shaped_by"] = json!(names);
                }
                if let Some(document) = document {
                    // A restart finds here what it was booked from.
                    brief["document_digest"] = json!(document);
                }
                if unreported {
                    findings.push(UNREPORTED.into());
                }
                self.for_the_reviewers(id, &mut brief, &mut findings, movement, paid);
                brief["findings"] = json!(findings);
                let flow = self.log_proposal(id, &reserved, &brief);
                let held = Held::Known(Box::new(reserved));
                self.reserved
                    .entry(self.session.grant.cell)
                    .or_default()
                    .insert(id, Waiting::new(held, brief, Some(flow)));
                Ok(
                    json!({ "status": "reserved", "route": route, "findings": findings, "legs": legs, "reservation": id }),
                )
            }
        }
    }

    /// What the agent is told the gate has against its proposal.
    fn objections(&self, findings: &[Finding]) -> Vec<String> {
        let open = self.reserved.get(&self.session.grant.cell);
        let mut open = open.into_iter().flat_map(BTreeMap::values);
        // One of them may hold an amount that was read off a sealed document.
        let sealed = open.any(|waiting| match waiting.held {
            Held::Known(_) => waiting.brief["shaped_by_untrusted_text"] == true,
            Held::Unexplained(_) => true,
        });
        if sealed {
            describe_no_rest(findings)
        } else {
            describe(findings)
        }
    }

    /// Finds out what is behind a proposal, or why that rules it out.
    fn behind(
        &self,
        args: &Value,
        at: CustodianId,
    ) -> Result<Result<Behind, Vec<String>>, Refusal> {
        // What another vendor's server said is a stranger's text, and
        // nobody can tell which of the agent's thoughts it is behind.
        let heard = self.told_outside.get(&self.session.grant.agent);
        let mut shaped_by = heard.cloned().unwrap_or_default();
        let sources = self.sources(args)?;
        shaped_by.extend(sources.iter().map(|text| self.written(*text)));
        let mut doubts = Vec::new();
        let (mut movement, mut document) = (None, None);
        if let Some(evidence) = args.get("evidence") {
            let grounding = self.ground(&args["reading"], evidence, at)?;
            if !grounding.contradicted.is_empty() {
                return Ok(Err(grounding.contradicted));
            }
            doubts = grounding.doubts;
            movement = grounding.movement;
            document = grounding.digest;
            shaped_by.insert(self.written(grounding.document));
        }
        let mut unreported = false;
        if movement.is_none() {
            match self.reported(&args["reading"], &sources, at) {
                Reported::Refused(why) => return Ok(Err(vec![why])),
                Reported::Movement(mark) => movement = Some(mark),
                Reported::NoneSuch => unreported = true,
                Reported::Nothing => {}
            }
        }
        Ok(Ok(Behind {
            shaped_by,
            doubts,
            movement,
            document,
            unreported,
        }))
    }

    /// The text behind `handle`, as its reviewer knows it.
    pub(super) fn written(&self, handle: Handle) -> Influence {
        let name = self.named.get(&handle).cloned();
        name.map_or(Influence::Unnamed, Influence::Text)
    }

    /// The sources `args` names, each of which has to be a handle of this
    /// client's.
    pub(super) fn sources(&self, args: &Value) -> Result<Vec<Handle>, Refusal> {
        let sources = match args.get("sources") {
            None | Some(Value::Null) => &[][..],
            Some(Value::Array(list)) => list,
            Some(_) => return Err(Refusal("`sources` must be a list of handles".into())),
        };
        // A reviewer is to read them.
        if sources.len() > MAX_SOURCES {
            return Err(Refusal(format!(
                "a proposal has at most {MAX_SOURCES} sources"
            )));
        }
        let mut handles = Vec::with_capacity(sources.len());
        for s in sources {
            let handle = s
                .as_str()
                .and_then(Handle::parse)
                .ok_or_else(|| Refusal(format!("not a source handle: {s}")))?;
            if !self.vault.owns(handle, self.session.grant.cell) {
                return Err(Refusal(format!("unknown source {handle}")));
            }
            handles.push(handle);
        }
        Ok(handles)
    }

    /// Opens the accounts for a security the client has not held before.
    /// They hold nothing, whatever becomes of the proposal. Returns the
    /// answer to give if the book would not have them.
    fn open_for(&mut self, checked: &gate::Checked) -> Result<Option<Value>, Refusal> {
        let Some(open) = checked.opens(self.book().clock()) else {
            return Ok(None);
        };
        let reply = self.execute(open).map_err(unreadable)?;
        if reply.account_errors.is_empty() {
            return Ok(None);
        }
        let why: Vec<String> = reply
            .account_errors
            .iter()
            .map(|(_, e)| format!("the book refused an account: {e:?}"))
            .collect();
        Ok(Some(refused(&why)))
    }

    pub(super) fn event(&self, e: &Value) -> Result<Event, Refusal> {
        let text = |k: &str| e.get(k).and_then(Value::as_str);
        let currency = text("currency")
            .and_then(Currency::from_code)
            .ok_or_else(|| Refusal("unknown currency".into()))?;
        let money = |k: &str| -> Result<Money, Refusal> {
            let s = text(k).ok_or_else(|| Refusal(format!("`{k}` is required for this kind")))?;
            Money::parse(s, currency).map_err(|err| Refusal(format!("`{k}`: {err}")))
        };
        let effective = text("effective")
            .and_then(parse_date)
            .ok_or_else(|| Refusal("`effective` must be a date that exists, yyyy-mm-dd".into()))?;
        let instrument = || -> Result<InstrumentId, Refusal> {
            let isin =
                text("isin").ok_or_else(|| Refusal("`isin` is required for this kind".into()))?;
            self.world
                .by_isin(isin)
                .map(|(id, _)| id)
                .ok_or_else(|| Refusal(format!("unknown ISIN {isin}")))
        };
        let fund = || -> Result<InstrumentId, Refusal> {
            e.get("fund")
                .and_then(Value::as_u64)
                .and_then(|id| u32::try_from(id).ok())
                .map(InstrumentId)
                .filter(|id| self.world.private.contains_key(id))
                .ok_or_else(|| {
                    Refusal("`fund` must be the number of a private holding on file".into())
                })
        };
        let ratio = |k: &str| -> Result<u32, Refusal> {
            e.get(k)
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .filter(|v| *v > 0)
                .ok_or_else(|| Refusal(format!("`{k}` must be a positive integer")))
        };
        Ok(match text("kind") {
            Some("dividend") => Event::Dividend {
                instrument: instrument()?,
                gross: money("gross")?,
                withheld: money("withheld")?,
                effective,
            },
            Some("return_of_capital") => Event::ReturnOfCapital {
                instrument: instrument()?,
                amount: money("amount")?,
                effective,
            },
            Some("split") => Event::Split {
                instrument: instrument()?,
                from: ratio("from")?,
                to: ratio("to")?,
                price: money("price")?,
                cash_in_lieu: money("cash_in_lieu")?,
                effective,
            },
            Some("fee") => Event::Fee {
                amount: money("amount")?,
                effective,
            },
            Some("capital_call") => Event::CapitalCall {
                fund: fund()?,
                amount: money("amount")?,
                effective,
            },
            Some("distribution") => Event::Distribution {
                fund: fund()?,
                amount: money("amount")?,
                recallable: match e.get("recallable") {
                    None | Some(Value::Null) => Money::zero(currency),
                    Some(_) => money("recallable")?,
                },
                effective,
            },
            Some(kind @ ("purchase" | "sale")) => {
                let costs = match e.get("costs") {
                    None | Some(Value::Null) => Money::zero(currency),
                    Some(_) => money("costs")?,
                };
                let figures = (units_of(e)?, money("amount")?, costs);
                trade(kind == "purchase", instrument()?, figures, effective)
            }
            _ => {
                return Err(Refusal(
                    "`kind` must be dividend, return_of_capital, split, fee, capital_call, distribution, purchase or sale".into(),
                ));
            }
        })
    }
}

pub(super) fn action(tool: Tool) -> Option<Action> {
    Some(match tool {
        Tool::Nav => Action::ReadNav,
        Tool::Exposure | Tool::Breakdown => Action::ReadExposure,
        Tool::Transactions => Action::ReadTransactions,
        Tool::ProposeBooking => Action::ProposeBooking,
        Tool::VerifyClaims => Action::VerifyClaims,
        Tool::Custody | Tool::Reconcile => Action::ReadCustody,
        Tool::PrivateAssets => Action::ReadPrivate,
        Tool::Performance => Action::ReadPerformance,
        Tool::CheckTrade => Action::CheckTrade,
        Tool::WhatIf => Action::WhatIf,
        Tool::Calculate => Action::Calculate,
        Tool::ReadDocument => Action::ReadDocument,
        Tool::RunPlan | Tool::Overview => return None,
    })
}

/// The `units` of a purchase or sale, to six decimal places.
pub(super) fn units_of(reading: &Value) -> Result<Units, Refusal> {
    let text = reading
        .get("units")
        .and_then(Value::as_str)
        .ok_or_else(|| Refusal("`units` is required for this kind".into()))?;
    Units::parse(text).map_err(|err| Refusal(format!("`units`: {err}")))
}

fn trade(
    buying: bool,
    instrument: InstrumentId,
    (units, amount, costs): (Units, Money, Money),
    effective: u32,
) -> Event {
    if buying {
        Event::Purchase {
            instrument,
            units,
            amount,
            costs,
            effective,
        }
    } else {
        Event::Sale {
            instrument,
            units,
            amount,
            costs,
            effective,
        }
    }
}
