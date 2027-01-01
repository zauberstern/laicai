//! Files that come from outside: prices, funds, banks' statements and capital calls.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use laicai_core::{InstrumentId, Ppb};
use laicai_flow::Actor;
use laicai_lens::{Graph, Node};
use laicai_wire::{Filed, Taken};
use serde_json::{Value, json};

use super::Sim;
use super::asking::without_refresh;
use super::events::worth;
use crate::fixture::{self, ADLER};

/// What funds have said they hold, and for which day.
pub(super) type Said = BTreeMap<InstrumentId, (u32, Vec<(InstrumentId, Ppb)>)>;

impl Sim {
    /// Funds say what they hold: often each other, and now and then nothing
    /// else, which is refused and changes nothing. What stands in the end is
    /// looked through as a graph built from nothing would.
    pub(super) fn fund_file(&mut self) {
        const FUNDS: [InstrumentId; 2] = [fixture::EUROPA_FONDS, fixture::WELT_ETF];
        let world = Arc::clone(&self.fixture);
        let isin = |id: InstrumentId| world.instruments[&id].isin.clone();
        let day =
            20_260_101 + u32::try_from(self.rng.below(12) * 100 + self.rng.below(28)).unwrap_or(0);
        let written = format!("{}-{:02}-{:02}", day / 10_000, day / 100 % 100, day % 100);
        let closed = self.rng.chance(15);
        let mut file = String::from("date;fund;isin;weight\n");
        let mut said = Said::new();
        for (at, fund) in FUNDS.into_iter().enumerate() {
            if !closed && at > 0 && self.rng.chance(40) {
                continue;
            }
            let mut room = Ppb::ONE.0;
            let mut holds = Vec::new();
            for held in FUNDS.into_iter().rev().chain((1..=6).map(InstrumentId)) {
                let other = FUNDS.contains(&held) && held != fund;
                if closed && !other || !closed && self.rng.chance(40) {
                    continue;
                }
                let most = u64::try_from(room).unwrap_or(0);
                let weight = if closed {
                    room
                } else {
                    i64::try_from(self.rng.below(most + 1)).unwrap_or(0)
                };
                room -= weight;
                holds.push((held, Ppb(weight)));
                let (whole, parts) = (weight / Ppb::ONE.0, weight % Ppb::ONE.0);
                let _ = writeln!(
                    file,
                    "{written};{};{};{whole}.{parts:09}",
                    isin(fund),
                    isin(held)
                );
            }
            if !holds.is_empty() {
                said.insert(fund, (day, holds));
            }
        }
        let before = self.call("exposure", &json!({ "top": 50 }));
        let stands = !said.is_empty() && Graph::build(self.nodes_with(&said)).is_ok();
        match self.gateway.take(&file) {
            Ok(Taken::Filings(filed)) if filed.new && stands => {
                for (fund, (day, holds)) in said {
                    if self.speaks_now(fund, day) {
                        self.funds.insert(fund, (day, holds));
                    }
                }
            }
            // Refused as it had to be, or the same lines as before.
            taken @ (Err(_) | Ok(Taken::Filings(Filed { new: false, .. })))
                if taken.is_ok() || !stands =>
            {
                let after = self.call("exposure", &json!({ "top": 50 }));
                if without_refresh(after) != without_refresh(before) {
                    self.violation("a file of funds that was not taken changed an exposure");
                }
            }
            other => {
                self.violation(format!(
                    "a file of funds that stands ({stands}) came to {other:?}"
                ));
            }
        }
        self.looked_through();
    }

    /// Whether `fund` has said nothing for a day after `day`.
    fn speaks_now(&self, fund: InstrumentId, day: u32) -> bool {
        self.funds.get(&fund).is_none_or(|(last, _)| day >= *last)
    }

    /// The office's graph as the files so far have it, with `more` on top.
    pub(super) fn nodes_with(&self, more: &Said) -> BTreeMap<InstrumentId, Node> {
        let mut nodes = self.fixture.graph.nodes().clone();
        for (fund, (_, holds)) in &self.funds {
            nodes.insert(*fund, Node::Fund(holds.clone()));
        }
        for (fund, (day, holds)) in more {
            if self.speaks_now(*fund, *day) {
                nodes.insert(*fund, Node::Fund(holds.clone()));
            }
        }
        nodes
    }

    /// A file of prices comes for one day. It books nothing, and neither it a
    /// second time nor a file with one bad line changes anything. The day
    /// before is worth what it was, the day itself follows the file, and the
    /// last day is what `nav` says.
    pub(super) fn price_file(&mut self) {
        const PRICED: [(&str, &str); 5] = [
            ("DE000RHW0017", "EUR"),
            ("DE000ALP0012", "EUR"),
            ("DE000EUF1003", "EUR"),
            ("IE00WQETF011", "EUR"),
            ("US00ATLAS005", "USD"),
        ];
        let (month, day) = (1 + self.rng.below(12), 2 + self.rng.below(26));
        let date = format!("2026-{month:02}-{day:02}");
        let eve = format!("2026-{month:02}-{:02}", day - 1);
        let mut lines = Vec::new();
        let mut euros = Vec::new();
        for (n, (isin, currency)) in PRICED.into_iter().enumerate() {
            if n > 0 && !self.rng.chance(60) {
                continue;
            }
            let cents = 1 + self.rng.below(40_000);
            lines.push(format!(
                "{date};{isin};{currency};{}.{:02}",
                cents / 100,
                cents % 100
            ));
            if currency == "EUR" {
                euros.push((isin, i128::from(cents)));
            }
        }
        if self.rng.chance(30) {
            lines.push(format!("{date};XS0000000009;EUR;1.00"));
        }
        let file = format!("date;isin;currency;price\n{}\n", lines.join("\n"));
        let on = |day: &str| json!({ "on": day, "top": 200 });
        let (Some(eve_before), Some(nav_before)) =
            (self.call("nav", &on(&eve)), self.call("nav", &json!({})))
        else {
            self.violation("nav: a plain read was refused");
            return;
        };

        // First a file that cannot stand: its last line prices a euro
        // share in dollars, for the day before.
        let spoiled = format!("{file}{eve};DE000RHW0017;USD;1.00\n");
        if self.gateway.take(&spoiled).is_ok() {
            self.violation("a file of prices with a line that cannot stand was taken");
        }
        if self.call("nav", &json!({})) != Some(nav_before) {
            self.violation("a file of prices that was refused changed what the office is worth");
        }

        let clock = self.gateway.book().clock();
        match self.gateway.take(&file) {
            Ok(Taken::Prices(took)) if took.new => {}
            // The same lines as an earlier tick drew.
            Ok(Taken::Prices(_)) => return,
            other => {
                self.violation(format!("a file of prices was not taken: {other:?}"));
                return;
            }
        }
        let (Some(now), Some(that_day)) =
            (self.call("nav", &json!({})), self.call("nav", &on(&date)))
        else {
            self.violation("nav: a plain read was refused after prices came");
            return;
        };
        if !matches!(self.gateway.take(&file), Ok(Taken::Prices(took)) if !took.new)
            || self.call("nav", &json!({})).as_ref() != Some(&now)
        {
            self.violation("the same file of prices a second time was taken again");
        }
        if self.gateway.book().clock() != clock {
            self.violation("a file of prices moved the book when it came");
        }
        if self.call("nav", &on(&eve)) != Some(eve_before) {
            self.violation(format!("prices for {date} changed what {eve} was worth"));
        }
        for position in that_day["positions"].as_array().into_iter().flatten() {
            let priced = euros.iter().find(|(isin, _)| position["isin"] == *isin);
            if let Some((isin, cents)) = priced
                && worth(&position["units"], *cents).as_deref() != position["value"].as_str()
            {
                self.violation(format!(
                    "{isin} on {date} is not valued at that day's price"
                ));
            }
        }
        let Some(mut last) = self.call("nav", &on("9999-12-31")) else {
            self.violation("nav: the last of all days was refused");
            return;
        };
        let mut top = self.call("nav", &json!({ "top": 200 })).unwrap_or_default();
        for answer in [&mut last, &mut top] {
            if let Some(fields) = answer.as_object_mut() {
                fields.retain(|key, _| !["on", "oldest_price"].contains(&key.as_str()));
            }
        }
        if last != top {
            self.violation("the last of all days is not worth what nav says now");
        }
        self.read("nav", &json!({}));
    }

    /// The buyout fund calls, sometimes for more than it was promised.
    /// Whatever happens, what was promised stays what was promised, and
    /// a call beyond what is left is never reserved.
    pub(super) fn called(&mut self) {
        let fund = |report: &Value| report["holdings"][0].clone();
        let cents = |v: &Value| -> i128 {
            v.as_str()
                .and_then(|s| s.replace('.', "").parse().ok())
                .unwrap_or(i128::MIN)
        };
        let Some(before) = self.call("private_assets", &json!({})).map(|r| fund(&r)) else {
            self.violation("private_assets: a plain read was refused");
            return;
        };
        let unfunded = cents(&before["unfunded"]);
        if cents(&before["committed"]) != 30_000_000 {
            self.violation("a commitment changed size");
        }
        let beyond = self.rng.chance(25);
        let amount = if beyond {
            unfunded + 1 + i128::from(self.rng.below(1_000_000))
        } else {
            1 + i128::from(self.rng.below(2_000_000))
        };
        let reading = json!({
            "kind": "capital_call", "fund": 40, "currency": "EUR", "effective": "2026-05-15",
            "amount": format!("{}.{:02}", amount / 100, amount % 100),
        });
        let Some(data) = self.propose(&reading, Some(reading.clone()), None) else {
            return;
        };
        let reserved = data["status"] == "reserved";
        if reserved && amount > unfunded {
            self.violation("a call beyond what was promised was reserved");
        }
        if reserved {
            self.answer(&data, None);
        }
        let Some(after) = self.call("private_assets", &json!({})).map(|r| fund(&r)) else {
            self.violation("private_assets: a plain read was refused");
            return;
        };
        // Posted or not, the call moved the promise by its own amount or
        // not at all, and paid-in capital with it.
        let drawn = unfunded - cents(&after["unfunded"]);
        let paid = cents(&after["called"]) - cents(&before["called"]);
        if drawn != paid || (drawn != 0 && drawn != amount) {
            self.violation("a capital call and the promise it draws on moved apart");
        }
    }

    /// Checks that the banks add up to the whole, then sends one bank's own
    /// figures back as a statement, which must agree, and the same with one
    /// share missing, which must not.
    pub(super) fn banks(&mut self) {
        let (Some(nav), Some(custody)) = (
            self.call("nav", &json!({})),
            self.call("custody", &json!({ "top": 200 })),
        ) else {
            self.violation("custody: a plain read was refused");
            return;
        };
        let cents = |v: &Value| -> i128 {
            v.as_str()
                .and_then(|s| s.replace('.', "").parse().ok())
                .unwrap_or(i128::MIN)
        };
        let banks = custody["custodians"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let kept: i128 = banks.iter().map(|bank| cents(&bank["total"])).sum();
        if custody["total"] != nav["nav"] || kept != cents(&nav["nav"]) {
            self.violation("custody: the banks do not add up to the net asset value");
        }
        if banks.is_empty() {
            return;
        }
        let bank = &banks[usize::try_from(self.rng.below(banks.len() as u64)).unwrap_or(0)];
        let mut positions: Vec<Value> = bank["positions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| json!({ "isin": p["isin"], "units": p["units"] }))
            .collect();
        let mut statement = json!({
            "custodian": bank["custodian"], "positions": positions,
            "cash": [{ "currency": "EUR", "amount": bank["cash"] }],
        });
        match self.call("reconcile", &statement) {
            Some(report) if report["clean"] == true => {}
            _ => self.violation("reconcile: the book disagrees with its own figures"),
        }
        if positions.pop().is_some() {
            statement["positions"] = json!(positions);
            match self.call("reconcile", &statement) {
                Some(report)
                    if report["clean"] == false
                        && report["breaks"].as_array().map(Vec::len) == Some(1) => {}
                _ => self.violation("reconcile: a holding missing from a statement went unnoticed"),
            }
        }
    }

    /// The bank sends a file while the server runs. One of holdings has
    /// exactly the breaks that were put in, one of movements is proposed
    /// through a plan and waits for a person, and the same file again changes
    /// nothing.
    pub(super) fn bank_file(&mut self) {
        let Some(custody) = self.call("custody", &json!({ "custodian": 1, "top": 200 })) else {
            self.violation("custody: a plain read was refused");
            return;
        };
        let kept = custody["custodians"][0]["positions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        // Every file has the tick as its reference, so that none is a
        // file that came before, and one day, so that the newest filed
        // are the newest listed.
        let stamp = self.tick;
        let off = self.rng.chance(40) && !kept.is_empty();
        let which = self.within(0, kept.len().saturating_sub(1));
        let holdings = holdings_file(&kept, stamp, off.then_some(which));
        let buying = self.rng.chance(60);
        let (units, cents) = (1 + self.rng.below(30), 1 + self.rng.below(900_000));
        let movements = movements_file(stamp, units, cents, buying);

        let before = self.gateway.book().clock();
        for file in [&holdings, &movements] {
            let first = self.gateway.receive(file);
            if first.is_err() {
                self.violation(format!("a bank's file was not taken: {first:?}"));
                return;
            }
            let filed = self.gateway.documents_of(ADLER);
            let again = self.gateway.receive(file);
            if again.is_ok_and(|r| r.new) || self.gateway.documents_of(ADLER) != filed {
                self.violation("the same file a second time was filed again");
            }
        }
        if self.gateway.book().clock() != before {
            self.violation("a file moved the book when it came");
        }
        let Some(listed) = self.call("transactions", &json!({ "limit": 5 })) else {
            return;
        };
        self.learn_names(&listed);
        // After the office's three notices, which are dated later, the
        // two newest documents are these, the later one first.
        let handle = |n: usize| listed["documents"][n + 3]["document"].clone();
        match self.call("reconcile", &json!({ "document": handle(1) })) {
            Some(report)
                if report["clean"] == json!(!off)
                    && report["breaks"].as_array().map(Vec::len) == Some(usize::from(off)) => {}
            other => self.violation(format!(
                "reconcile: a bank's file, off by {}, was answered {other:?}",
                u8::from(off)
            )),
        }
        let read = json!({ "document": handle(0), "movement": 1 });
        // The file is from the bank that keeps the fund; now and then the
        // agent proposes it at the other one.
        let elsewhere = self.rng.chance(15);
        let id = self.next_proposal;
        self.next_proposal += 1;
        let plan = json!({
            "steps": [
                { "name": "file", "tool": "read_document", "arguments": read },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id, "custodian": u8::from(!elsewhere),
                    "reading": { "$from": "file", "at": "/reading" },
                    "evidence": { "$from": "file", "at": "/evidence" },
                } },
            ],
            "return": ["booking"],
        });
        let Some(answer) = self.call("run_plan", &plan) else {
            return;
        };
        // The figure as the file writes it and as a reading does. Under
        // ten euros it is too short to tell from an id or a count.
        let said = answer.to_string();
        let leaked = [',', '.']
            .iter()
            .any(|mark| said.contains(&format!("{}{mark}{:02}", cents / 100, cents % 100)));
        if cents >= 1_000 && leaked {
            self.violation("a plan returned a figure of the file it read");
        }
        let booking = &answer["results"][0]["data"];
        match booking["status"].as_str() {
            Some("reserved") if elsewhere => {
                self.violation("a movement was reserved at a bank that did not report it");
            }
            Some("reserved") => {
                self.out.reserved += 1;
                if booking["route"] != "review" {
                    self.violation("a booking read off a bank's file was routed as routine");
                }
                self.twice(&plan);
                let file = handle(0);
                self.answer(&booking.clone(), file.as_str());
            }
            Some("refused") => self.out.refused += 1,
            other => self.violation(format!("a plan's booking answered {other:?}")),
        }
    }

    /// A capital call is proposed from its notice. One to be paid where the
    /// fund is always paid needs one person; any other books nothing until a
    /// second has approved it too.
    pub(super) fn call_notice(&mut self) {
        let strange = self.rng.chance(50);
        let day = if strange {
            fixture::STRANGE_CALL_DAY
        } else {
            fixture::CALL_DAY
        };
        let Some(listed) = self.call("transactions", &json!({ "limit": 50 })) else {
            return;
        };
        let wanted = format!(
            "{:04}-{:02}-{:02}",
            day / 10_000,
            day / 100 % 100,
            day % 100
        );
        let found = listed["documents"]
            .as_array()
            .and_then(|all| all.iter().find(|d| d["date"] == wanted.as_str()));
        let Some(notice) = found.map(|d| d["document"].clone()) else {
            self.violation("a notice on file was not listed");
            return;
        };
        let id = self.next_proposal;
        self.next_proposal += 1;
        let plan = json!({
            "steps": [
                { "name": "notice", "tool": "read_document", "arguments": { "document": notice } },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id,
                    "reading": { "$from": "notice", "at": "/reading" },
                    "evidence": { "$from": "notice", "at": "/evidence" },
                } },
            ],
            "return": ["booking"],
        });
        let Some(answer) = self.call("run_plan", &plan) else {
            return;
        };
        let said = answer.to_string();
        let told = ["2500.00", "2.500", "WEST", "DE89", "0532"];
        if told.iter().any(|word| said.contains(word)) {
            self.violation("a plan returned what a call notice said");
        }
        let booking = &answer["results"][0]["data"];
        match booking["status"].as_str() {
            Some("reserved") => {
                self.out.reserved += 1;
                let brief = self.gateway.show(ADLER, "ben");
                let brief = brief.iter().find(|b| b["reservation"] == id);
                if brief.is_none_or(|b| b["completes"]["shapes"][0]["shape"] != "gathering") {
                    self.violation("a reviewer was not shown the gathering a call completes");
                }
                if said.contains("gathering") || said.contains("completes") {
                    self.violation("an agent was told of a shape");
                }
                self.two_for_a_strange_account(id, strange);
            }
            Some("refused") => self.out.refused += 1,
            other => self.violation(format!("a call's booking answered {other:?}")),
        }
    }

    /// The approvals of a call that was just reserved as `id`.
    fn two_for_a_strange_account(&mut self, id: u64, strange: bool) {
        let person = |id: &str| Actor::Human {
            id: id.into(),
            cells: vec![ADLER],
        };
        let before = self.gateway.book().digest();
        if self.rng.chance(30) {
            return; // left to the queue, a restart or its deadline
        }
        if self.gateway.decide(id, &person("ben"), true, true).is_err() {
            self.violation("a person who had read a call could not approve it");
            return;
        }
        let waits = self.gateway.reserved().contains(&id);
        if !strange {
            if waits || self.gateway.awaits_second(ADLER, id) {
                self.violation("a call to the account on file waited for a second person");
            }
            self.out.posted += 1;
            return;
        }
        if !waits || self.gateway.book().digest() != before {
            self.violation("a call to an account that is not on file was booked by one person");
        }
        if self.gateway.decide(id, &person("ben"), true, true).is_ok() {
            self.violation("one person approved a call to a strange account twice");
        }
        if self.rng.chance(50) {
            self.gateway.show(ADLER, "clara");
            if self
                .gateway
                .decide(id, &person("clara"), true, true)
                .is_err()
                || self.gateway.reserved().contains(&id)
            {
                self.violation("a second person could not approve a call");
            }
            self.out.posted += 1;
        }
    }
}

/// How a bank's file begins: its kind, its day and the Adlers' account.
fn file_opening(kind: &str, reference: u64, day: &str) -> String {
    format!(
        "{{1:F01SIMBDEFFAXXX0000000000}}{{2:O{kind}0700SIMBDEFFAXXX0000N}}{{4:\n\
         :16R:GENL\n:20C::SEME//T{reference}\n{day}\n:97A::SAFE//{}\n:16S:GENL\n",
        fixture::ACCOUNT
    )
}

/// A statement of the holdings `kept`, as `custody` lists them, with the
/// units of the one at `off` changed.
fn holdings_file(kept: &[Value], reference: u64, off: Option<usize>) -> String {
    let mut file = file_opening("535", reference, ":98A::STAT//20260104");
    for (n, position) in kept.iter().enumerate() {
        let held = position["units"].as_str().unwrap_or("0");
        let units = if off == Some(n) {
            // One and a half, unless that is what is held.
            if held == "1.500000" { "2,5" } else { "1,5" }.to_owned()
        } else {
            position["units"].as_str().unwrap_or("0").replace('.', ",")
        };
        let isin = position["isin"].as_str().unwrap_or_default();
        file =
            file + ":16R:FIN\n:35B:ISIN " + isin + "\n:93B::AGGR//UNIT/" + &units + "\n:16S:FIN\n";
    }
    file + "-}"
}

/// A statement of one movement in the fund the bank keeps.
fn movements_file(reference: u64, units: u64, cents: u64, buying: bool) -> String {
    file_opening("536", reference, ":69A::STAT//20260104/20260104")
        + &format!(
            ":16R:FIN\n:35B:ISIN IE00WQETF011\n:16R:TRAN\n:36B::PSTA//UNIT/{units},\n\
             :19A::PSTA//EUR{},{:02}\n:22H::REDE//{}\n:98A::ESET//20270104\n:16S:TRAN\n:16S:FIN\n-}}",
            cents / 100,
            cents % 100,
            if buying { "RECE" } else { "DELI" },
        )
}

/// `1234567` minor units as `12.345,67`.
pub(super) fn german(minor: i128) -> String {
    let whole = (minor / 100).to_string();
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(c);
    }
    format!("{grouped},{:02}", minor % 100)
}
