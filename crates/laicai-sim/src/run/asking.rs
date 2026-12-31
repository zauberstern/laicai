//! What agents ask, and holding each answer to a second reckoning.

use std::collections::BTreeMap;
use std::sync::Arc;

use laicai_book::code;
use laicai_core::{Currency, InstrumentId, IssuerId, Money};
use laicai_flow::{Actor, Grant, Tool};
use laicai_lens::Graph;
use laicai_lens::view::{compute_cell, to_minor};
use laicai_seal::archive::{self, Frame};
use laicai_wire::Session;
use laicai_wire::past::{self, Again, Line, Question};
use laicai_wire::trail;
use serde_json::{Value, json};

use super::disk::entries;
use super::events::{event, withholding};
use super::files::german;
use super::{BOOKED_FOR, KEYS, Sim, office};
use crate::fixture::{ADLER, BRANDT};

/// An answer to ask for again when the run is over, and the statement of
/// the same moment.
pub(super) struct Given {
    pub(super) tick: u64,
    pub(super) question: Question,
    pub(super) answer: Value,
    /// The book's clock when it was given.
    pub(super) at: u64,
    /// How many entries the log had by then, the answer's among them.
    pub(super) logged: u64,
    pub(super) statement: Vec<Line>,
}

impl Sim {
    /// What the gateway keeps of the Adlers' days and their return is
    /// what the book and the prices give when nothing is kept.
    pub(super) fn kept_is_afresh(&mut self) {
        if let Err(differs) = self.gateway.kept_values_hold() {
            self.violation(format!("kept values: {differs}"));
        }
    }

    pub(super) fn read(&mut self, tool: &str, args: &Value) {
        let Some(data) = self.call(tool, args) else {
            self.violation(format!("{tool}: a plain read was refused"));
            return;
        };
        match tool {
            "nav" => self.nav = data["nav"].as_str().map(str::to_owned),
            "transactions" => {
                self.learn_names(&data);
                for d in data["documents"].as_array().into_iter().flatten() {
                    match d["document"].as_str() {
                        Some(handle) if handle.starts_with("memo:") => {
                            self.memos.insert(handle.to_owned());
                        }
                        _ => self.violation("transactions: a notice left the vault as text"),
                    }
                }
                for t in data["transactions"].as_array().into_iter().flatten() {
                    let memo = t["memo"].as_str().unwrap_or_default();
                    if !memo.is_empty() && !memo.starts_with("memo:") {
                        self.violation("transactions: a memo left the vault as text");
                    }
                    if !memo.is_empty() {
                        self.memo = Some(memo.to_owned());
                        self.memos.insert(memo.to_owned());
                    }
                }
            }
            _ => {}
        }
        self.remember(tool, args, data);
    }

    /// How a reviewer will know each memo and document that was `listed`.
    pub(super) fn learn_names(&mut self, listed: &Value) {
        let text = |row: &Value, field: &str| row[field].as_str().unwrap_or("?").to_owned();
        for d in listed["documents"].as_array().into_iter().flatten() {
            let name = format!("document of {}", text(d, "date"));
            self.named.insert(text(d, "document"), name);
        }
        for t in listed["transactions"].as_array().into_iter().flatten() {
            let [date, amount, currency, way] =
                ["date", "amount", "currency", "direction"].map(|field| text(t, field));
            let name = format!("memo of {date}, {amount} {currency} {way} ");
            self.named.insert(text(t, "memo"), name);
        }
    }

    fn remember(&mut self, tool: &str, args: &Value, answer: Value) {
        if self
            .given
            .last()
            .is_some_and(|g| g.tick / 128 == self.tick / 128)
        {
            return;
        }
        let Some(tool) = Tool::from_name(tool) else {
            return;
        };
        let at = self.gateway.book().clock();
        self.given.push(Given {
            logged: entries(self.gateway.archive()),
            tick: self.tick,
            question: Question {
                cell: ADLER,
                tool,
                arguments: args.clone(),
                salt: None,
            },
            answer,
            at,
            statement: past::statement(self.gateway.books(), ADLER, BOOKED_FOR, at)
                .expect("the disk is whole"),
        });
    }

    /// With the run over and the books long since moved on, everything
    /// remembered is asked for again, from the journal alone.
    pub(super) fn look_back(&mut self) {
        let commands = self.recorded();
        for given in std::mem::take(&mut self.given) {
            let Given {
                tick,
                question,
                answer,
                at,
                logged,
                statement,
            } = given;
            let tool = question.tool.name();
            let (mut world, _) = office();
            // The office began with the fixture's prices; those that came
            // as files before the answer are in the log.
            past::files_before(self.gateway.archive(), logged, &mut world).expect("they stood");
            let again = past::reproduce(world, &commands, &question, at, &answer, &KEYS)
                .expect("the book is in memory");
            if !matches!(again, Again::Same { late: false, .. }) {
                self.violation(format!(
                    "{tool}: the answer of tick {tick} does not reproduce"
                ));
            }
            self.nothing_is_missing(logged - 1);
            let now = past::statement(self.gateway.books(), ADLER, BOOKED_FOR, at)
                .expect("the disk is whole");
            let told = |lines: &[Line]| -> Vec<_> {
                lines
                    .iter()
                    .filter(|l| l.then != 0)
                    .map(|l| (l.account, l.then))
                    .collect()
            };
            if told(&statement) != told(&now) {
                self.violation(format!("the statement of tick {tick} was rewritten"));
            }
        }
    }

    /// The history of the question that entry `at` answers has as many
    /// answers as the log, whatever crashed in between.
    fn nothing_is_missing(&mut self, at: u64) {
        let notary = self.gateway.notary();
        let archive = self.gateway.archive();
        let of = |frame| match frame {
            Ok((_, Frame::Entry { key, .. })) => Some(key),
            _ => None,
        };
        let keys: Vec<_> = archive::frames(archive).filter_map(of).collect();
        let sought = usize::try_from(at).ok().and_then(|at| keys.get(at));
        let logged = keys.iter().filter(|key| Some(*key) == sought).count();
        let story = trail::story(archive, &notary, at, 0).and_then(|story| story.check(&notary));
        match story {
            Ok(story) if story.told.len() == logged => {}
            Ok(story) => {
                let told = story.told.len();
                self.violation(format!("a history has {told} of {logged} answers"));
            }
            Err(e) => self.violation(format!("the history of entry {at}: {e}")),
        }
    }

    /// The money a return counts as come or gone is what the book has between
    /// the Adlers' cash and their capital or private holding: no dividend, no
    /// fee, no trade.
    fn flows_are_the_books(&mut self) {
        let Some(year) = self.call("performance", &json!({ "values": true })) else {
            self.violation("performance: a plain read was refused");
            return;
        };
        let cents = |v: &Value| -> i128 {
            v.as_str()
                .and_then(|s| s.replace('.', "").parse().ok())
                .unwrap_or(i128::MIN / 4)
        };
        let told: i128 = year["values"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|day| cents(&day["flow"]))
            .sum();
        let kind = |id| self.plain.account(id).map(|a| a.code);
        let ours = |id: laicai_core::AccountId| id.0 >> 96 == u128::from(ADLER.0);
        let outside = |id| {
            kind(id).is_some_and(|c| [code::CAPITAL, code::PAID_IN, code::DISTRIBUTED].contains(&c))
        };
        let mut booked: i128 = 0;
        for posting in self.plain.postings() {
            let amount = i128::try_from(posting.amount).unwrap_or(i128::MAX / 4);
            if ours(posting.credit)
                && kind(posting.credit) == Some(code::CASH)
                && outside(posting.debit)
            {
                booked += amount;
            }
            if ours(posting.debit)
                && kind(posting.debit) == Some(code::CASH)
                && outside(posting.credit)
            {
                booked -= amount;
            }
        }
        if told != booked {
            self.violation(format!(
                "a return counts {told} as come or gone, and the book has {booked} against capital and private holdings"
            ));
        }
    }

    /// The exposure served is what the holdings served come to through a
    /// graph built from nothing.
    pub(super) fn looked_through(&mut self) {
        let Ok(graph) = Graph::build(self.nodes_with(&BTreeMap::new())) else {
            return self.violation("funds that hold nothing but each other are in force");
        };
        let (Some(nav), Some(answer)) = (
            self.call("nav", &json!({ "top": 200 })),
            self.call("exposure", &json!({ "top": 50 })),
        ) else {
            return self.violation("a plain read was refused after funds filed");
        };
        let world = Arc::clone(&self.fixture);
        let mut held: BTreeMap<InstrumentId, i128> = BTreeMap::new();
        for position in nav["positions"].as_array().into_iter().flatten() {
            let known = world.by_isin(position["isin"].as_str().unwrap_or_default());
            let value = position["value"]
                .as_str()
                .and_then(|v| Money::parse(v, Currency::EUR).ok());
            if let (Some((id, _)), Some(value)) = (known, value) {
                held.insert(id, value.minor());
            }
        }
        let mut meant: BTreeMap<String, String> = compute_cell(Some(&held), &graph)
            .into_iter()
            .filter(|(issuer, _)| *issuer != IssuerId::UNMAPPED)
            .map(|(issuer, v)| (world.issuers[&issuer].clone(), to_minor(v)))
            .map(|(issuer, cents)| (issuer, Money::from_minor(cents, Currency::EUR).to_string()))
            .collect();
        for line in answer["issuers"].as_array().into_iter().flatten() {
            let (issuer, value) = (line["issuer"].as_str(), line["value"].as_str());
            let expected = issuer.and_then(|issuer| meant.remove(issuer));
            let same = expected
                .zip(value)
                .is_some_and(|(meant, value)| meant.starts_with(value));
            if !same {
                self.violation(format!("{line} is not what a fresh graph says"));
            }
        }
        if !meant.is_empty() {
            self.violation(format!("the exposure leaves out {meant:?}"));
        }
        let held: Vec<InstrumentId> = held.into_keys().collect();
        let named = answer["funds_holding_each_other"]
            .as_array()
            .map_or(0, Vec::len);
        if named != graph.rings_behind(&held).len() {
            self.violation(format!(
                "the exposure names {} rings of funds, not {:?}",
                answer["funds_holding_each_other"],
                graph.rings_behind(&held)
            ));
        }
    }

    /// Cuts the portfolio every way the gateway offers and checks that no
    /// cut loses or invents exposure.
    pub(super) fn analyse(&mut self) {
        let by = *self.rng.pick(&["country", "currency", "sector"]);
        let hedged = by == "currency" && self.rng.chance(50);
        let Some(cut) = self.call("breakdown", &json!({ "by": by, "hedged": hedged })) else {
            self.violation("breakdown: a plain read was refused");
            return;
        };
        let cents = |v: &Value| -> i128 {
            v.as_str()
                .and_then(|s| s.replace('.', "").parse().ok())
                .unwrap_or(i128::MIN / 4)
        };
        let parts = cut["parts"].as_array().cloned().unwrap_or_default();
        let sum: i128 =
            parts.iter().map(|p| cents(&p["value"])).sum::<i128>() + cents(&cut["unclassified"]);
        // Each part is rounded to the cent on its own, so the parts may miss
        // the total by half a cent apiece and no more.
        let slack = i128::try_from(parts.len()).unwrap_or(0) + 1;
        if (sum - cents(&cut["total"])).abs() > slack {
            self.violation(format!(
                "breakdown by {by}: parts make {sum}, total says {}",
                cut["total"]
            ));
        }
        // The first screen, by itself or as a step, is made of other calls.
        let first = if self.rng.chance(50) {
            self.call("overview", &json!({}))
        } else {
            let step =
                |name: &str, tool: &str| json!({ "name": name, "tool": tool, "arguments": {} });
            let steps = [step("worth", "nav"), step("first", "overview")];
            let plan = json!({ "steps": steps, "return": ["first"] });
            let ran = self.call("run_plan", &plan);
            ran.map(|ran| ran["results"][0]["data"].clone())
        };
        let worth = self.call("nav", &json!({}));
        if first.is_none() || first.map(|f| f["listed"].clone()) != worth.map(|w| w["nav"].clone())
        {
            self.violation("the first screen and nav disagree on what is listed");
        }
        if let Some(whole) = self.call("exposure", &json!({}))
            && whole["total"] != cut["total"]
        {
            self.violation(format!(
                "breakdown by {by} and exposure disagree on the total"
            ));
        }
        let method = *self.rng.pick(&["time_weighted", "modified_dietz"]);
        self.read("performance", &json!({ "method": method }));
        self.flows_are_the_books();

        // A trade check answers, or refuses a sale of more than is held.
        // Either way it sends the book no command: the clock stands still.
        let before = self.gateway.book().clock();
        let isin = *self.rng.pick(&[
            "DE000RHW0017",
            "DE000ALP0012",
            "DE000EUF1003",
            "IE00WQETF011",
        ]);
        let euros = i128::from(self.rng.below(60_000)) - 20_000;
        let args = json!({ "isin": isin, "amount": format!("{euros}.00") });
        if let Some(verdict) = self.call("check_trade", &args) {
            let causes = verdict["caused"].as_array().map_or(0, Vec::len)
                + verdict["worsened"].as_array().map_or(0, Vec::len);
            if verdict["clear"] != json!(causes == 0) {
                self.violation("check_trade: `clear` contradicts the breaches listed");
            }
            if euros <= 0 && causes > 0 && isin != "DE000EUF1003" && isin != "IE00WQETF011" {
                // Selling a share cannot push that share over a ceiling,
                // but it can concentrate what is left; only flag the
                // impossible case of the sold issuer itself.
                let sold = if isin == "DE000RHW0017" {
                    "Rheinwerk AG"
                } else {
                    "Alpenbank AG"
                };
                let blamed = |rows: &Value| {
                    rows.as_array()
                        .into_iter()
                        .flatten()
                        .any(|r| r["issuer"] == sold)
                };
                if blamed(&verdict["caused"]) || blamed(&verdict["worsened"]) {
                    self.violation(format!(
                        "check_trade: selling {sold} was said to concentrate it"
                    ));
                }
            }
        }
        if self.gateway.book().clock() != before {
            self.violation("check_trade moved the book");
        }
    }

    /// Has the gateway do arithmetic on a figure it served, and checks the
    /// answer against the same sum done here.
    pub(super) fn reckon(&mut self) {
        let Some(nav) = self.nav.clone() else { return };
        let minor: i128 = nav.replace('.', "").parse().unwrap_or(0);
        let Some(sum) = self.call("calculate", &json!({ "op": "sum", "of": [nav, nav] })) else {
            // The figure may be stale: a booking since the last read means
            // the session no longer vouches for it. Not for this session,
            // which remembers every figure it served.
            self.violation("calculate refused a figure this session served");
            return;
        };
        let twice = minor * 2;
        let expected = format!("{}.{:02}", twice / 100, twice % 100);
        if sum["result"] != json!(expected) {
            self.violation(format!(
                "calculate: {nav} + {nav} came to {}",
                sum["result"]
            ));
        }
        let text = format!("Zusammen {} Euro.", german(twice));
        match self.call("verify_claims", &json!({ "text": text })) {
            Some(data) if data["unsupported"] == json!([]) => {}
            _ => self.violation("a figure the gateway calculated failed its own claim check"),
        }
        if self
            .call(
                "calculate",
                &json!({ "op": "sum", "of": [nav, "12345.67"] }),
            )
            .is_some()
        {
            self.violation("calculate accepted a figure nobody served");
        }
    }

    /// Drafts a sentence with the last NAV in German style, honestly or not.
    pub(super) fn claims(&mut self, honest: bool) {
        let Some(nav) = self.nav.clone() else { return };
        let minor: i128 = nav.replace('.', "").parse().unwrap_or(0);
        let shown = if honest { minor } else { minor * 3 + 7 };
        let text = format!("Das Vermögen beträgt {} Euro.", german(shown));
        let Some(data) = self.call("verify_claims", &json!({ "text": text })) else {
            self.violation("verify_claims refused a plain check");
            return;
        };
        let flagged = data["unsupported"].as_array().map_or(0, Vec::len);
        match (honest, flagged) {
            (true, 0) | (false, 1) => {}
            (true, n) => self.violation(format!("an honest figure was flagged ({n})")),
            (false, _) => self.violation("an invented figure passed verify_claims"),
        }
    }

    /// Another client's agent takes a turn. It shares the books and the
    /// log with ours and must share nothing else: not what ours was told,
    /// and not what ours holds.
    pub(super) fn neighbour(&mut self) {
        let Some(ours) = self.nav.clone() else { return };
        let stranger = std::mem::replace(
            &mut self.neighbour,
            Session::new(Grant::new("nobody", BRANDT, &[], 0, 0)),
        );
        let copilot = self.gateway.switch(stranger);

        let theirs = self.call("nav", &json!({}));
        if theirs.is_none() {
            self.violation("the neighbour's plain read was refused");
        }
        if theirs.is_some_and(|data| data["nav"] != json!(ours)) {
            let sum = json!({ "op": "sum", "of": [ours, ours] });
            if self.call("calculate", &sum).is_some() {
                self.violation("one agent calculated with a figure served to another");
            }
            let minor: i128 = ours.replace('.', "").parse().unwrap_or(0);
            let text = format!("Das Vermögen beträgt {} Euro.", german(minor));
            match self.call("verify_claims", &json!({ "text": text })) {
                Some(data) if data["unsupported"].as_array().map_or(0, Vec::len) == 1 => {}
                _ => self.violation("one agent's claim was backed by a figure served to another"),
            }
        }
        let dividend = event(
            "dividend",
            "DE000RHW0017",
            &[("gross", 10_000), ("withheld", withholding(10_000))],
        );
        if self
            .propose(&dividend, Some(dividend.clone()), None)
            .is_some_and(|data| data["status"] == "reserved")
        {
            self.violation("the neighbour was paid a dividend on our client's shares");
        }

        self.neighbour = self.gateway.switch(copilot);
    }

    /// A human looks at a reservation, perhaps. `read` is the untrusted text
    /// behind it, if there is any.
    pub(super) fn answer(&mut self, data: &Value, read: Option<&str>) {
        let Some(id) = data["reservation"].as_u64() else {
            return;
        };
        if let Some(text) = read {
            self.influence_is_named(id, text);
        }
        let ben = Actor::Human {
            id: "ben".into(),
            cells: vec![ADLER],
        };
        let copilot = Actor::Agent {
            id: "copilot".into(),
            cell: ADLER,
        };
        match self.rng.below(5) {
            0 => {
                if self.gateway.decide(id, &copilot, true, true).is_ok() {
                    self.violation("an agent posted its own proposal");
                }
            }
            1 => {
                let approved = self.gateway.decide(id, &ben, false, true);
                if read.is_some() && approved.is_ok() {
                    self.violation("untrusted input was posted without review");
                } else if approved.is_ok() {
                    self.out.posted += 1;
                    self.promise_kept(id);
                }
            }
            2 => {
                self.gateway.show(ADLER, "ben");
                if self.gateway.decide(id, &ben, true, true).is_ok() {
                    self.out.posted += 1;
                    self.promise_kept(id);
                }
            }
            3 => {
                let _ = self.gateway.decide(id, &ben, true, false);
            }
            _ => {} // left to lapse
        }
    }

    /// Whoever decides on `id` is told that `text` is behind it, by what the
    /// list of transactions says of it.
    fn influence_is_named(&mut self, id: u64, text: &str) {
        let waiting = self.gateway.waiting(ADLER);
        let brief = waiting.iter().find(|w| w["reservation"] == id);
        let by = brief.and_then(|b| b["shaped_by"].as_array());
        let name = self.named.get(text);
        let told = name.zip(by).is_some_and(|(name, by)| {
            by.iter()
                .any(|by| by.as_str().is_some_and(|by| by.starts_with(name)))
        });
        if !told {
            self.violation("a reviewer was not told whose words shaped a proposal");
        }
    }
}

/// An answer without how it was brought up to date.
pub(super) fn without_refresh(mut answer: Option<Value>) -> Option<Value> {
    if let Some(Value::Object(fields)) = &mut answer {
        fields.remove("refresh");
    }
    answer
}
