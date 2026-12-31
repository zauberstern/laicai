//! What happened on a client's accounts, and the notices that came with it.

use std::collections::BTreeMap;

use laicai_core::{InstrumentId, Money};
use laicai_gate::{Event, Security, chart};
use laicai_seal::claims::Fact;
use serde_json::{Value, json};

use super::inbox::digest_of;
use super::say::{amount, arg_u64, date};
use super::served::When;
use super::{Gateway, Refusal, unreadable};
use crate::{bank, guard};

impl Gateway {
    pub(super) fn transactions(&mut self, args: &Value) -> Result<Value, Refusal> {
        let limit = arg_u64(args, "limit")?.unwrap_or(20).clamp(1, 200);
        let base = self.base();
        let cash = chart::cash_at(self.session.grant.cell, self.custodian(args)?, base);
        let mut out = Vec::new();
        let latest: Vec<_> = self
            .world
            .book
            .postings_of(cash)
            .take(usize::try_from(limit).unwrap_or(20))
            .collect::<Result<_, _>>()
            .map_err(unreadable)?;
        for p in latest {
            let money = Money::from_minor(i128::try_from(p.amount).unwrap_or(i128::MAX), base);
            let when = When::Moved(p.effective, p.effective);
            self.session.facts.dated(when, [Fact::from(money)]);
            self.session.dates.insert(p.effective);
            let mut row = json!({
                "date": date(p.effective), "amount": amount(money), "currency": base.code(),
                "direction": if p.credit == cash { "in" } else { "out" },
            });
            if let Some(a) = self.world.annotations.get(&p.transfer) {
                let cell = self.session.grant.cell;
                if let Some(party) = &a.counterparty {
                    row["counterparty"] =
                        json!(guard::pseudonym(&self.pseudonyms, cell, "cp", party));
                }
                if let Some(memo) = &a.memo {
                    let handle = *self
                        .memos
                        .entry(p.transfer)
                        .or_insert_with(|| self.vault.hide(cell, memo.clone()));
                    row["memo"] = json!(handle.to_string());
                    self.named.entry(handle).or_insert_with(|| {
                        let mark = guard::pseudonym(&self.pseudonyms, cell, "text", memo);
                        let (day, code) = (date(p.effective), base.code());
                        let way = if p.credit == cash { "in" } else { "out" };
                        format!("memo of {day}, {} {code} {way} ({mark})", amount(money))
                    });
                }
            }
            out.push(row);
        }
        let documents = self.documents(limit);
        Ok(json!({ "transactions": out, "documents": documents }))
    }

    /// The client's latest notices, each as a handle.
    pub(super) fn documents(&mut self, limit: u64) -> Vec<Value> {
        let cell = self.session.grant.cell;
        let filed = self.world.documents.get(&cell).map_or(&[][..], |d| d);
        let mut latest: Vec<_> = filed.iter().enumerate().collect();
        latest.sort_by_key(|(place, document)| std::cmp::Reverse((document.date, *place)));
        latest.truncate(usize::try_from(limit).unwrap_or(20));
        latest
            .into_iter()
            .map(|(place, document)| {
                self.session.dates.insert(document.date);
                let handle = *self
                    .filed
                    .entry((cell, place))
                    .or_insert_with(|| self.vault.hide(cell, document.text.clone()));
                let mut row =
                    json!({ "date": date(document.date), "document": handle.to_string() });
                if let Some(bank) = document.custodian {
                    row["custodian"] = json!(bank.0);
                }
                self.named.entry(handle).or_insert_with(|| {
                    let mark = guard::pseudonym(&self.pseudonyms, cell, "text", &document.text);
                    let from = document
                        .custodian
                        .map(|bank| format!(" from custodian {}", bank.0));
                    let day = date(document.date);
                    // As the log calls it, where it says what was received.
                    let file = self
                        .received
                        .contains(&digest_of(&document.text))
                        .then(|| bank::read(&document.text).ok())
                        .flatten();
                    let kind = file.map(|file| format!(", {}", file.kind.name()));
                    let [from, kind] = [from, kind].map(Option::unwrap_or_default);
                    format!("document of {day}{from}{kind} ({mark})")
                });
                row
            })
            .collect()
    }

    /// What the gate needs to know of the security `event` is about. It
    /// asks for no other.
    pub(super) fn securities(&self, event: &Event) -> BTreeMap<InstrumentId, Security> {
        let known = |id| self.world.instruments.get(&id).map(|i| (id, i));
        let known = event.instrument().and_then(known);
        known
            .map(|(id, i)| {
                let security = Security {
                    currency: i.price.currency(),
                    withholding: i.withholding,
                };
                (id, security)
            })
            .into_iter()
            .collect()
    }
}
