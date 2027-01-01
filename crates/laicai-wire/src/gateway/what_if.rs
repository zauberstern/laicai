//! `what_if`: bookings tried on a copy of the client's accounts.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{InstrumentId, Money, Units};
use laicai_gate::{Finding, NotTried, Proposal, Trial, chart};
use laicai_lens::mandate;
use laicai_seal::claims::Fact;
use serde_json::{Value, json};

use super::analysis::breach_rows;
use super::say::{amount, describe};
use super::served::When;
use super::worth::{holdings_among, too_large};
use super::{Gateway, Refusal};

/// The most events one question may be about.
const MAX_EVENTS: usize = 16;

/// What a client has: cash, and what they hold, by units and value.
struct Has {
    cash: Money,
    held: BTreeMap<InstrumentId, (i128, Money)>,
}

impl Has {
    fn figures(&self) -> Result<[Money; 3], Refusal> {
        let mut values = self.held.values().map(|(_, value)| value.minor());
        let base = self.cash.currency();
        let holdings = values.try_fold(0, i128::checked_add);
        let holdings = holdings.ok_or_else(too_large)?;
        let nav = self.cash.minor().checked_add(holdings);
        Ok([self.cash.minor(), holdings, nav.ok_or_else(too_large)?]
            .map(|minor| Money::from_minor(minor, base)))
    }

    fn values(&self) -> BTreeMap<InstrumentId, i128> {
        let values = self.held.iter();
        values
            .map(|(id, (_, value))| (*id, value.minor()))
            .collect()
    }
}

fn row([cash, holdings, nav]: [Money; 3]) -> Value {
    json!({ "cash": amount(cash), "holdings": amount(holdings), "nav": amount(nav) })
}

impl Gateway {
    pub(super) fn what_if(&mut self, args: &Value) -> Result<Value, Refusal> {
        let events = args
            .get("events")
            .and_then(Value::as_array)
            .filter(|events| (1..=MAX_EVENTS).contains(&events.len()))
            .ok_or_else(|| Refusal(format!("`events` is a list of 1 to {MAX_EVENTS}")))?;
        let cell = self.session.grant.cell;
        let mut trial = Trial::of(self.book(), cell);
        let now = self.has(&trial)?;
        let others_wait = self
            .book()
            .accounts_between(chart::of(cell))
            .any(|a| a.debits_pending > 0 || a.credits_pending > 0);
        let mut out = json!({
            "as_of": self.book().clock(), "currency": self.base().code(),
            "others_wait": others_wait,
        });

        let mut tried = Vec::with_capacity(events.len());
        for (number, event) in (1..).zip(events) {
            let within = |refusal: Refusal| Refusal(format!("event {number}: {}", refusal.0));
            let (status, findings) = self.try_out(&mut trial, number, event).map_err(within)?;
            let refused = status == "refused";
            tried.push(json!({ "event": number, "status": status, "findings": findings }));
            if refused {
                out["events"] = json!(tried);
                return Ok(out);
            }
        }
        out["events"] = json!(tried);

        let then = self.has(&trial)?;
        let figures = now.figures()?;
        self.session.facts.dated(When::Now, figures.map(Fact::from));
        out["now"] = row(figures);
        out["then"] = row(then.figures()?);
        out["changes"] = json!(self.changes(&now, &then));
        self.guidelines_then(&mut out, &now, &then);
        Ok(out)
    }

    /// Books one event in `trial`, and says whether it went in and what the
    /// gate has to say about it.
    fn try_out(
        &self,
        trial: &mut Trial,
        number: u64,
        event: &Value,
    ) -> Result<(&'static str, Vec<String>), Refusal> {
        let reading = event
            .get("reading")
            .ok_or_else(|| Refusal("`reading` is required".into()))?;
        let proposal = Proposal {
            id: number,
            cell: self.session.grant.cell,
            at: self.custodian(event)?,
            by: self.session.agent.clone(),
            reading: self.event(reading)?,
            second_reading: None,
            shaped_by: BTreeSet::new(),
            doubts: Vec::new(),
        };
        let securities = self.securities(&proposal.reading);
        // Who read it, and from what, is asked when it is proposed.
        let said = |mut findings: Vec<Finding>| {
            findings.retain(|finding| *finding != Finding::SingleReading);
            describe(&findings)
        };
        Ok(match trial.book(&securities, &self.config, proposal) {
            Ok(findings) => ("would_pass", said(findings)),
            Err(NotTried::Refused(why)) => ("refused", said(why.findings)),
            Err(NotTried::Book(why)) => ("refused", vec![format!("the book: {why}")]),
        })
    }

    fn has(&self, trial: &Trial) -> Result<Has, Refusal> {
        let base = self.base();
        let held = holdings_among(&self.world, trial.accounts(), base)?;
        Ok(Has {
            cash: Money::from_minor(self.cash_among(trial.accounts())?, base),
            held: held.into_iter().map(|(id, u, v)| (id, (u, v))).collect(),
        })
    }

    /// The holdings that are not the same `then`.
    fn changes(&mut self, now: &Has, then: &Has) -> Vec<Value> {
        let nothing = (0, Money::zero(now.cash.currency()));
        let ids: BTreeSet<_> = now.held.keys().chain(then.held.keys()).collect();
        let mut changes = Vec::new();
        for id in ids {
            let (units, value) = *now.held.get(id).unwrap_or(&nothing);
            let (units_then, value_then) = *then.held.get(id).unwrap_or(&nothing);
            if units == units_then {
                continue;
            }
            let instrument = &self.world.instruments[id];
            let facts = [Fact::from(Units(units)), Fact::from(value)];
            self.session.facts.dated(When::Now, facts);
            changes.push(json!({
                "isin": instrument.isin, "name": instrument.name,
                "units": Units(units).to_string(), "value": amount(value),
                "units_then": Units(units_then).to_string(), "value_then": amount(value_then),
            }));
        }
        changes
    }

    /// Adds to `out` what becomes of the client's guidelines, if there are
    /// any.
    fn guidelines_then(&self, out: &mut Value, now: &Has, then: &Has) {
        let Some(guidelines) = self.world.mandates.get(&self.session.grant.cell) else {
            return;
        };
        let rules: Vec<_> = guidelines.iter().map(|g| g.rule.clone()).collect();
        let through = |has: &Has| self.world.graph.look_through(&has.values());
        let verdict = mandate::pre_trade(&rules, &through(now), &through(then));
        let rows = |breaches: &[_]| breach_rows(&self.world, guidelines, breaches);
        out["guidelines"] = json!({
            "clear": verdict.clear(),
            "caused": rows(&verdict.caused), "worsened": rows(&verdict.worsened),
            "standing": rows(&verdict.standing), "cured": rows(&verdict.cured),
        });
    }
}
