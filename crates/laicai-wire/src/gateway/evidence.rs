//! Holding a reading against the document it was taken from.
//!
//! Whoever read the notice (a person, an OCR pipeline, a quarantined
//! model) can say where in it each figure stands and how sure they are.
//! The gateway then checks their work without trusting it: the cited
//! place must state the figure, exactly, in either number culture. A
//! misread digit is refused before it is ever a reservation; a field
//! nobody cited, or one the extractor was unsure of, goes to a person
//! with the doubt named.
//!
//! The agent learns from this only whether its own figures match the
//! document. The document's words still never reach it.

use super::{Gateway, Refusal, parse_date};
use laicai_core::{Currency, CustodianId, Money, Units};
use laicai_flow::Handle;
use laicai_gate::Doubt;
use laicai_seal::claims::{self, Fact};
use serde_json::Value;

/// The fields of a reading that a document can vouch for.
const FIELDS: [&str; 9] = [
    "isin",
    "effective",
    "gross",
    "withheld",
    "amount",
    "costs",
    "units",
    "price",
    "cash_in_lieu",
];

/// What the evidence showed.
#[derive(Debug, Default)]
pub(super) struct Grounding {
    /// Fields the document contradicts, said the way the agent will be told.
    pub contradicted: Vec<String>,
    /// Fields that hold as far as they go, but not far enough.
    pub doubts: Vec<Doubt>,
    /// The mark of the bank's movement the reading is, when the evidence
    /// is a bank's file.
    pub movement: Option<laicai_core::Digest>,
}

impl Gateway {
    /// Checks every field of `reading` against the places `evidence` cites.
    ///
    /// A bank's file is held to more than its places: the reading has to
    /// be a movement the file reports, whole, and proposed `at` the bank
    /// that sent it.
    pub(super) fn ground(
        &self,
        reading: &Value,
        evidence: &Value,
        at: CustodianId,
    ) -> Result<Grounding, Refusal> {
        let handle = evidence
            .get("document")
            .and_then(Value::as_str)
            .and_then(Handle::parse)
            .ok_or_else(|| Refusal("`evidence.document` must be a source handle".into()))?;
        // Untrusted, and it stays so: nothing read here is returned, only
        // whether the reading's own figures stand where it says they do.
        let sealed = self
            .vault
            .reveal(handle, self.session.grant.cell)
            .map_err(|_| Refusal(format!("unknown source {handle}")))?;
        let document: &str = sealed.value();
        if let Some((file, custodian)) = self.bank_file(handle)? {
            let held = self.against_file(reading, at, &file, custodian);
            return Ok(Grounding {
                movement: held.as_ref().ok().copied(),
                contradicted: held.err().into_iter().collect(),
                doubts: Vec::new(),
            });
        }
        let Some(Value::Object(cited)) = evidence.get("fields") else {
            return Err(Refusal("`evidence.fields` must be an object".into()));
        };
        if let Some(stray) = cited
            .keys()
            .find(|k| !FIELDS.contains(&k.as_str()) || reading.get(k.as_str()).is_none())
        {
            return Err(Refusal(format!(
                "evidence was given for `{stray}`, which the reading does not have"
            )));
        }
        let currency = reading
            .get("currency")
            .and_then(Value::as_str)
            .and_then(Currency::from_code);

        let mut grounding = Grounding::default();
        for field in FIELDS {
            let Some(value) = reading.get(field).and_then(Value::as_str) else {
                continue;
            };
            let Some(citation) = cited.get(field) else {
                grounding.doubts.push(Doubt::Uncited(field));
                continue;
            };
            let place = span(citation)
                .and_then(|(from, to)| document.get(from..to))
                .ok_or_else(|| {
                    Refusal(format!(
                        "`evidence.fields.{field}.at` is not a place in the document"
                    ))
                })?;
            let stated = match field {
                "isin" => place.trim() == value,
                // A count is written with a comma as often as with a point.
                "units" => Units::parse(value)
                    .is_ok_and(|units| Units::parse(&place.trim().replace(',', ".")) == Ok(units)),
                "effective" => {
                    let place = place.trim();
                    parse_date(value)
                        .is_some_and(|date| claims::dates(place) == [(0..place.len(), date)])
                }
                _ => currency
                    .and_then(|c| Money::parse(value, c).ok())
                    .is_some_and(|money| claims::states(place, Fact::from(money))),
            };
            if !stated {
                grounding.contradicted.push(format!(
                    "the document does not say what the reading has for `{field}` at the place cited"
                ));
                continue;
            }
            let confidence = citation
                .get("confidence")
                .and_then(Value::as_u64)
                .and_then(|c| u8::try_from(c).ok())
                .filter(|c| *c <= 100)
                .ok_or_else(|| {
                    Refusal(format!(
                        "`evidence.fields.{field}.confidence` must be a whole percentage"
                    ))
                })?;
            if confidence < self.config.confident_from {
                grounding.doubts.push(Doubt::Unsure(field, confidence));
            }
        }
        Ok(grounding)
    }
}

/// The byte range a citation names.
fn span(citation: &Value) -> Option<(usize, usize)> {
    match citation.get("at")?.as_array()?.as_slice() {
        [from, to] => Some((
            usize::try_from(from.as_u64()?).ok()?,
            usize::try_from(to.as_u64()?).ok()?,
        )),
        _ => None,
    }
}
