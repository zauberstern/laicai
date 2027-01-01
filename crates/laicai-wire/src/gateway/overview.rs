//! The first screen of a client portal: other tools' answers side by side, in
//! one round trip with one receipt. Every part is asked through the front
//! door, so it shows nothing that its parts would not have shown.

use laicai_core::Money;
use laicai_flow::Tool;
use laicai_seal::claims::Fact;
use serde_json::{Value, json};

use super::say::amount;
use super::served::When;
use super::worth::too_large;
use super::{Gateway, Refusal};

/// Issuers shown on the first screen.
const TOP: u64 = 5;

/// What it is made of, in the order in which it is asked.
pub(crate) fn parts() -> [(Tool, Value); 4] {
    [
        (Tool::Nav, json!({})),
        (Tool::Custody, json!({})),
        (Tool::Exposure, json!({ "top": TOP })),
        (Tool::PrivateAssets, json!({})),
    ]
}

impl Gateway {
    pub(super) fn overview(&mut self) -> Result<Value, Refusal> {
        let mut part = |(tool, args): (Tool, Value)| -> Result<Value, Refusal> {
            self.answer(tool, &args)
                .map(|told| told.data)
                .map_err(|refusal| Refusal(format!("{}: {}", tool.name(), refusal.0)))
        };
        let [nav, custody, exposure, private] = parts();
        let nav = part(nav)?;
        let custody = part(custody)?;
        let exposure = part(exposure)?;
        let private = part(private)?;

        let base = self.base();
        // A total can be more than what is read as a figure.
        let minor = |figure: &Value| {
            let money = figure.as_str().map(|text| Money::parse(text, base));
            money.map_or(Ok(0), |money| {
                money.map(|m| m.minor()).map_err(|_| too_large())
            })
        };
        // Listed wealth is priced today; private wealth was priced by its
        // managers on the days given. The sum is shown, and so are both
        // halves, because they are not the same kind of number.
        let wealth = Money::from_minor(
            minor(&nav["nav"])? + minor(&private["carried_forward"])?,
            base,
        );
        self.session.facts.dated(When::Now, [Fact::from(wealth)]);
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
