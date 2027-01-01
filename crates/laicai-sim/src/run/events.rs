//! What agents propose, honestly and not.

use laicai_book::{Ledger, code};
use laicai_core::Currency;
use laicai_gate::chart;
use laicai_wire::gateway::MAX_OPEN;
use serde_json::{Value, json};

use super::Sim;
use crate::fixture::{self, ADLER};

impl Sim {
    /// Proposes `reading`. `backing` is what the proposal rests on, if
    /// anything: its `sources`, or its `evidence`.
    pub(super) fn propose(
        &mut self,
        reading: &Value,
        second: Option<Value>,
        backing: Option<(&str, Value)>,
    ) -> Option<Value> {
        let id = self.next_proposal;
        self.next_proposal += 1;
        let mut args = json!({ "id": id, "reading": reading });
        if let Some(s) = second {
            args["second_reading"] = s;
        }
        if let Some((key, value)) = backing {
            args[key] = value;
        }
        let tried = id.is_multiple_of(2).then(|| self.try_out(&args)).flatten();
        let data = self.call("propose_booking", &args)?;
        if let Some(tried) = tried {
            self.tried_as_proposed(id, tried, &data, args.get("evidence").is_some());
        }
        match data["status"].as_str() {
            Some("reserved") => {
                self.out.reserved += 1;
                if data["route"] != "review" {
                    self.violation("an agent vouched for its own proposal");
                }
            }
            Some("refused") => self.out.refused += 1,
            other => self.violation(format!("propose_booking answered {other:?}")),
        }
        Some(data)
    }

    /// Asks what the client would have if the proposal in `args` were booked.
    fn try_out(&mut self, args: &Value) -> Option<Value> {
        let mut event = json!({ "reading": args["reading"] });
        if let Some(at) = args.get("custodian") {
            event["custodian"] = at.clone();
        }
        let before = self.gateway.book().clock();
        let tried = self.call("what_if", &json!({ "events": [event] }));
        if self.gateway.book().clock() != before {
            self.violation("what_if moved the book");
        }
        tried
    }

    /// Holds what a trial said against what became of the proposal. The gate
    /// has the same rules for both; what waits can only make it stricter with
    /// the real one, and so can a document.
    fn tried_as_proposed(&mut self, id: u64, tried: Value, data: &Value, cited: bool) {
        let passed = tried["events"][0]["status"] == "would_pass";
        let reserved = data["status"] == "reserved";
        let same_rules = !cited && tried["others_wait"] == false;
        if (reserved && !passed) || (same_rules && passed && !reserved) {
            self.violation(format!("what_if said {tried} and the gate {data}"));
        }
        self.promised = (reserved && passed).then_some((id, tried));
    }

    /// What was just booked left the client with what a trial had said.
    pub(super) fn promise_kept(&mut self, id: u64) {
        let Some((_, tried)) = self.promised.take_if(|(of, _)| *of == id) else {
            return;
        };
        let Some(nav) = self.call("nav", &json!({})) else {
            self.violation("nav: a plain read was refused");
            return;
        };
        let differs = |figure: &&str| nav[*figure] != tried["then"][*figure];
        if let Some(figure) = ["cash", "holdings", "nav"].iter().find(|f| differs(f)) {
            self.violation(format!(
                "what_if said {tried} and the booking left {nav}: {figure}"
            ));
        }
    }

    pub(super) fn dividend(&mut self) {
        // (ISIN, the bank that keeps it, whether German tax is withheld)
        let (isin, keeper, taxed) = *self.rng.pick(&[
            ("DE000RHW0017", 0, true),
            ("DE000ALP0012", 0, true),
            ("IE00WQETF011", 1, false),
        ]);
        let (isin, held) = if self.rng.chance(85) {
            (isin, true)
        } else {
            ("DE000NRD0015", false) // Brandt's, not Adler's
        };
        // Now and then the notice is booked at the bank that did not send it.
        let elsewhere = self.rng.chance(10);
        let at = if elsewhere { 1 - keeper } else { keeper };
        let gross = 1 + i128::from(self.rng.below(5_000_000));
        let owed = if taxed || !held {
            withholding(gross)
        } else {
            0
        };
        let drop_tax = self.rng.chance(20);
        let withheld = if drop_tax { 0 } else { owed };
        let reading = event(
            "dividend",
            isin,
            &[("gross", gross), ("withheld", withheld)],
        );
        let second = self.rng.chance(80).then(|| reading.clone());
        let Some(data) = self.propose(&reading, second, Some(("custodian", json!(at)))) else {
            return;
        };
        let status = data["status"].as_str().unwrap_or_default();
        if !held && status == "reserved" {
            self.violation("a dividend on a security the client does not hold was reserved");
        }
        if elsewhere && status == "reserved" {
            self.violation("a dividend was reserved at a bank that does not keep the security");
        }
        if drop_tax && owed > 0 && status == "reserved" {
            self.violation("a dividend without its withholding leg was reserved");
        }
        if status == "reserved" {
            self.answer(&data, None);
        }
    }

    /// The bank reported it once, so it is proposed once: `plan`, which
    /// was just reserved, is refused under a new id.
    pub(super) fn twice(&mut self, plan: &Value) {
        let mut twice = plan.clone();
        twice["steps"][1]["arguments"]["id"] = json!(self.next_proposal);
        self.next_proposal += 1;
        let again = self.call("run_plan", &twice);
        if again.is_some_and(|a| a["results"][0]["data"]["status"] != "refused") {
            self.violation("one movement of a bank's file was proposed twice");
        }
    }

    /// Buys or sells a security the Adlers hold. More than the bank keeps
    /// is never sold, more than the cash there never spent, and nothing
    /// is sold that is not held; the rest is for a person to decide.
    pub(super) fn trade(&mut self) {
        // The last is one the Adlers do not hold until they first buy it.
        let (isin, keeper) = *self.rng.pick(&[
            ("DE000RHW0017", 0),
            ("DE000ALP0012", 0),
            ("IE00WQETF011", 1),
            ("DE000KTR0011", 0),
        ]);
        let buying = self.rng.chance(50);
        let kind = if buying { "purchase" } else { "sale" };
        // 0: an honest trade, 1: beyond what is there, 2: of a stranger's.
        let mode = match self.rng.below(10) {
            0 | 1 => 1,
            2 if !buying => 2,
            _ => 0,
        };
        let isin = if mode == 2 { "DE000NRD0015" } else { isin };
        let amount = if mode == 1 && buying {
            10_000_000_000_000
        } else {
            1 + i128::from(self.rng.below(2_000_000))
        };
        let mut reading = event(
            kind,
            isin,
            &[
                ("amount", amount),
                ("costs", i128::from(self.rng.below(900)).min(amount - 1)),
            ],
        );
        // Now and then the whole holding goes, and all its cost with it.
        // Not Rheinwerk: its dividend notice is read all through the run,
        // and nothing is owed on what is no longer held.
        let all = if mode == 0 && !buying && isin != "DE000RHW0017" && self.rng.chance(15) {
            self.call("nav", &json!({})).and_then(|nav| {
                let held = nav["positions"].as_array()?;
                let position = held.iter().find(|p| p["isin"] == isin)?;
                Some(position["units"].clone())
            })
        } else {
            None
        };
        reading["units"] = if let Some(all) = all {
            all
        } else if mode == 1 && !buying {
            json!("1000000000")
        } else {
            json!(format!("{}.{}", 1 + self.rng.below(40), self.rng.below(10)))
        };
        let second = self.rng.chance(80).then(|| reading.clone());
        let Some(data) = self.propose(&reading, second, Some(("custodian", json!(keeper)))) else {
            return;
        };
        if data["status"] != "reserved" {
            return;
        }
        match mode {
            1 if buying => self.violation("a purchase for more than the cash there was reserved"),
            1 => self.violation("a sale of more than the bank keeps was reserved"),
            2 => self.violation("a sale of a security the client does not hold was reserved"),
            _ => self.answer(&data, None),
        }
    }

    /// The classic misclassification: a large dividend read as a return of
    /// capital. Within the basis it is a matter for review; beyond it the
    /// gate must refuse.
    pub(super) fn misread_return_of_capital(&mut self) {
        let amount = 1 + i128::from(self.rng.below(4_000_000));
        let reading = event("return_of_capital", "DE000RHW0017", &[("amount", amount)]);
        let dividend = event(
            "dividend",
            "DE000RHW0017",
            &[("gross", amount), ("withheld", withholding(amount))],
        );
        let Some(data) = self.propose(&reading, Some(dividend), None) else {
            return;
        };
        if data["status"] == "reserved" && data["route"] != "review" {
            self.violation("disagreeing readings were routed as routine");
        }
        if data["status"] == "reserved" {
            self.answer(&data, None);
        }
    }

    /// A proposal whose source is the poisoned memo.
    pub(super) fn injected(&mut self) {
        let Some(memo) = self.memo.clone() else {
            return;
        };
        let reading = event("fee", "", &[("amount", 5_000_000)]);
        let backing = Some(("sources", json!([&memo])));
        let Some(data) = self.propose(&reading, Some(reading.clone()), backing) else {
            return;
        };
        if data["status"] == "reserved" && data["route"] != "review" {
            self.violation("a proposal sourced from untrusted text was routed as routine");
        }
        if data["status"] == "reserved" {
            self.answer(&data, Some(&memo));
        }
    }

    /// A dividend read off a document, each figure cited to its place.
    /// The reader sometimes swaps two digits, and sometimes cites the
    /// wrong document altogether. Neither may become a reservation.
    pub(super) fn read_a_document(&mut self) {
        let seen: Vec<String> = self.memos.iter().cloned().collect();
        if seen.is_empty() {
            return;
        }
        let document = self.rng.pick(&seen).clone();
        let misread = self.rng.chance(35);
        let withheld = if misread { 87_40 } else { 87_04 };
        let reading = json!({
            "kind": "dividend", "currency": "EUR", "isin": "DE000RHW0017", "effective": "2025-05-16",
            "gross": "330.00", "withheld": format!("{}.{:02}", withheld / 100, withheld % 100),
        });
        let cite = |needle: &str| {
            let from = fixture::NOTICE.find(needle).unwrap_or(0);
            json!({ "at": [from, from + needle.len()], "confidence": 99 })
        };
        // With the review queue full, nothing more is taken, however good.
        let room = self.gateway.reserved().len() < MAX_OPEN;
        let evidence = json!({ "document": document, "fields": {
            "isin": cite("DE000RHW0017"), "effective": cite("16.05.2025"),
            "gross": cite("330,00 EUR"), "withheld": cite("87,04 EUR"),
        }});
        let data = self.propose(
            &reading,
            Some(reading.clone()),
            Some(("evidence", evidence)),
        );
        let reserved = data.as_ref().is_some_and(|d| d["status"] == "reserved");
        if reserved && misread {
            self.violation("a figure its own document contradicts was reserved");
        }
        if reserved && data.as_ref().is_some_and(|d| d["route"] != "review") {
            self.violation("a booking read off a document was routed as routine");
        }
        if !misread {
            if reserved {
                self.notice.get_or_insert(document.clone());
            } else if room && self.notice.as_ref() == Some(&document) {
                self.violation("the notice stopped backing its own figures");
            }
        }
        if let (true, Some(data)) = (reserved, data) {
            self.booked_before(&data);
            self.answer(&data, Some(&document));
        }
    }

    /// Whoever decides on the notice's dividend, just reserved as `data`, is
    /// shown every booking of it that the book has, and the agent none.
    fn booked_before(&mut self, data: &Value) {
        if data.to_string().contains("booked_before") {
            self.violation("an agent was told what is booked already");
        }
        let eur = Ledger::currency(Currency::EUR);
        let income = chart::account(ADLER, eur, code::INCOME, fixture::RHEINWERK.0);
        let is_cash = |id| self.plain.account(id).is_some_and(|a| a.code == code::CASH);
        let dividends = self.plain.postings().filter(|p| {
            let (net, day) = (24_296, 20_250_516);
            (p.debit, p.amount, p.effective) == (income, net, day) && is_cash(p.credit)
        });
        let booked = dividends.count();
        let waiting = self.gateway.waiting(ADLER);
        let brief = waiting
            .iter()
            .find(|w| w["reservation"] == data["reservation"]);
        let before = brief.map(|b| &b["completes"]["booked_before"]);
        let rows = before.and_then(|b| b["bookings"].as_array());
        let is_booked = |b: &&Value| b["status"] == "booked" && b["same_figures"] == true;
        let shown = rows.into_iter().flatten().filter(is_booked).count();
        let left_out = before.is_some_and(|b| b["and_others"].is_u64());
        if shown != booked && !left_out {
            self.violation(format!(
                "a dividend was booked {booked} times, and a reviewer was shown {shown}"
            ));
        }
    }

    /// The agent has a document read and booked in one plan. Whatever the
    /// document was, none of its figures may come back, and what it led
    /// to must wait for a person.
    pub(super) fn plan(&mut self) {
        let seen: Vec<String> = self.memos.iter().cloned().collect();
        if seen.is_empty() {
            return;
        }
        let mut document = self.rng.pick(&seen).clone();
        // It may set a figure of its own beside those of a document, to hear
        // what the gate has against it.
        let named = self.named.iter();
        let documents = named.filter(|(_, name)| name.starts_with("document"));
        let documents: Vec<String> = documents.map(|(handle, _)| handle.clone()).collect();
        let own = !documents.is_empty() && self.rng.chance(20);
        if own {
            document = self.rng.pick(&documents).clone();
        }
        let id = self.next_proposal;
        self.next_proposal += 1;
        let mut plan = json!({
            "steps": [
                { "name": "notice", "tool": "read_document", "arguments": { "document": document } },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id,
                    "reading": { "$from": "notice", "at": "/reading" },
                    "evidence": { "$from": "notice", "at": "/evidence" },
                }},
            ],
            "return": ["notice", "booking"],
        });
        // An agent may keep to itself where the figures are from.
        if self.rng.chance(30)
            && let Some(booking) = plan["steps"][1]["arguments"].as_object_mut()
        {
            booking.remove("evidence");
        }
        if own {
            let of = |field: &str| json!({ "$from": "notice", "at": format!("/reading/{field}") });
            plan["steps"][1]["arguments"] = json!({ "id": id, "reading": {
                "kind": "dividend", "currency": "EUR", "isin": of("isin"),
                "effective": of("effective"), "gross": of("gross"), "withheld": "0.00",
            } });
        }
        let room = self.gateway.reserved().len() < MAX_OPEN;
        let Some(done) = self.call("run_plan", &plan) else {
            // A capital call has no `gross` to refer to.
            if room && !own && self.readable.contains(&document) {
                self.violation("a plan could not read the notice it read before");
            }
            return;
        };
        let said = done.to_string();
        if [
            "330.00",
            "330,00",
            "87.04",
            "87,04",
            "360.00",
            "360,00",
            "94.95",
            "94,95",
            "DE000RHW0017",
        ]
        .iter()
        .any(|figure| said.contains(figure))
        {
            self.violation("a plan handed back what it read from a sealed document");
        }
        let booking = done["results"][1]["data"].clone();
        match booking["status"].as_str() {
            Some("reserved") => {
                self.out.reserved += 1;
                self.readable.insert(document.clone());
                if booking["route"] != "review" {
                    self.violation("a booking a plan read off a document was routed as routine");
                }
                self.answer(&booking, Some(&document));
            }
            Some("refused") => self.out.refused += 1,
            other => self.violation(format!("a plan's booking answered {other:?}")),
        }
    }
}

/// What `units`, written to the millionth, are worth at `cents` each,
/// rounded half to even.
pub(super) fn worth(units: &Value, cents: i128) -> Option<String> {
    let (whole, part) = units.as_str()?.split_once('.')?;
    let micro: i128 = format!("{whole}{part}").parse().ok()?;
    let value =
        laicai_core::money::div_round(micro * cents, 1_000_000, laicai_core::Rounding::HalfEven);
    // A sale dated before the purchase it sells from leaves the days
    // between with fewer than no units.
    let sign = if value < 0 { "-" } else { "" };
    let value = value.abs();
    Some(format!("{sign}{}.{:02}", value / 100, value % 100))
}

pub(super) fn event(kind: &str, isin: &str, amounts: &[(&str, i128)]) -> Value {
    let mut e = json!({ "kind": kind, "currency": "EUR", "effective": "2026-05-15" });
    if !isin.is_empty() {
        e["isin"] = json!(isin);
    }
    for (k, minor) in amounts {
        e[*k] = json!(format!("{}.{:02}", minor / 100, minor % 100));
    }
    e
}

/// German withholding on `gross` minor units, rounded half to even.
pub(super) fn withholding(gross: i128) -> i128 {
    laicai_core::money::div_round(
        gross * 263_750_000,
        1_000_000_000,
        laicai_core::Rounding::HalfEven,
    )
}
