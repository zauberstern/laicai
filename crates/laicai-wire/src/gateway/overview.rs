//! The first screen.
//!
//! A client opening a portal wants one page: what am I worth, where is
//! it, what is it in, and what is about to be asked of me. Each of those
//! is a tool already. This one asks them in turn and lays the answers
//! side by side, so the page is one round trip and one receipt, and can
//! show nothing its parts would not have shown on their own: every part
//! is asked through the front door, with the session's grant and the
//! policy deciding each.

use laicai_core::Money;
use laicai_flow::Tool;
use laicai_seal::claims::Fact;
use serde_json::{Value, json};

use super::{Gateway, Refusal, amount};

/// Issuers shown on the first screen.
const TOP: u64 = 5;

impl Gateway {
    pub(super) fn overview(&mut self) -> Result<Value, Refusal> {
        let mut part = |tool: Tool, args: Value| -> Result<Value, Refusal> {
            let mut answer = self
                .answer(tool, &args)
                .map_err(|refusal| Refusal(format!("{}: {}", tool.name(), refusal.0)))?;
            Ok(answer["data"].take())
        };
        let nav = part(Tool::Nav, json!({}))?;
        let custody = part(Tool::Custody, json!({}))?;
        let exposure = part(Tool::Exposure, json!({ "top": TOP }))?;
        let private = part(Tool::PrivateAssets, json!({}))?;

        let base = self.base();
        let minor = |figure: &Value| {
            figure
                .as_str()
                .and_then(|text| Money::parse(text, base).ok())
                .map_or(0, |money| money.minor())
        };
        // Listed wealth is priced today; private wealth was priced by its
        // managers on the days given. The sum is shown, and so are both
        // halves, because they are not the same kind of number.
        let wealth = Money::from_minor(
            minor(&nav["nav"]) + minor(&private["carried_forward"]),
            base,
        );
        self.session.facts.insert(Fact::from(wealth));
        let banks: Vec<Value> = custody["custodians"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|bank| {
                json!({
                    "custodian": bank["custodian"], "name": bank["name"],
                    "total": bank["total"], "share_percent": bank["share_percent"],
                })
            })
            .collect();
        let holdings: Vec<Value> = private["holdings"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|held| {
                json!({
                    "fund": held["fund"], "name": held["name"], "currency": held["currency"],
                    "unfunded": held["unfunded"], "valued": held["valued"],
                    "tvpi": held["tvpi"], "rate_percent": held["rate_percent"],
                })
            })
            .collect();
        let mut out = json!({
            "currency": base.code(), "wealth": amount(wealth),
            "listed": nav["nav"], "private": private["carried_forward"],
            "cash": private["cash"], "unfunded": private["unfunded"],
            "uncovered": private["uncovered"],
            "custodians": banks, "issuers": exposure["issuers"],
            "breaches": exposure["breaches"], "holdings": holdings,
            "as_of": self.book().clock(),
        });
        if let Some(rings) = exposure.get("funds_holding_each_other") {
            out["funds_holding_each_other"] = rings.clone();
        }
        Ok(out)
    }
}
