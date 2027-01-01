//! Holding a reading against the document it was taken from.
//!
//! Whoever read the notice says where each figure stands and how sure they
//! are. The cited place must state the figure exactly, in either number
//! culture, or the proposal is refused. A field nobody cited, or one the
//! reader was unsure of, goes to a person with the doubt named. The agent
//! learns only whether its own figures match.

use laicai_core::{Currency, CustodianId, Money, Units};
use laicai_flow::Handle;
use laicai_gate::Doubt;
use laicai_seal::claims::{self, Fact};
use serde_json::Value;

use super::say::parse_date;
use super::{Gateway, Refusal};
use crate::guard;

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
#[derive(Debug)]
pub(super) struct Grounding {
    /// The document it was in.
    pub document: Handle,
    /// Fields the document contradicts, said the way the agent will be told.
    pub contradicted: Vec<String>,
    /// Fields that hold as far as they go, but not far enough.
    pub doubts: Vec<Doubt>,
    /// The mark of the bank's movement the reading is, when the evidence
    /// is a bank's file.
    pub movement: Option<laicai_core::Digest>,
    /// What the text is known by, when it is not a bank's file, which has
    /// many bookings in it.
    pub digest: Option<String>,
}

impl Grounding {
    fn of(document: Handle) -> Grounding {
        Grounding {
            document,
            contradicted: Vec::new(),
            doubts: Vec::new(),
            movement: None,
            digest: None,
        }
    }
}

impl Gateway {
    /// Checks every field of `reading` against the places `evidence` cites.
    /// For a bank's file the reading also has to be a movement it reports,
    /// whole, proposed `at` the bank that sent it.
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
        let document = self
            .vault
            .reveal(handle, self.session.grant.cell)
            .map_err(|_| Refusal(format!("unknown source {handle}")))?;
        if let Some((file, custodian)) = self.bank_file(handle)? {
            let held = self.against_file(reading, at, &file, custodian);
            return Ok(Grounding {
                movement: held.as_ref().ok().copied(),
                contradicted: held.err().into_iter().collect(),
                ..Grounding::of(handle)
            });
        }
        let Some(Value::Object(cited)) = evidence.get("fields") else {
            return Err(Refusal("`evidence.fields` must be an object".into()));
        };
        if let Some(stray) = cited.keys().find(|k| {
            !(FIELDS.contains(&k.as_str()) || *k == "fund") || reading.get(k.as_str()).is_none()
        }) {
            return Err(Refusal(format!(
                "evidence was given for `{stray}`, which the reading does not have"
            )));
        }
        let currency = reading
            .get("currency")
            .and_then(Value::as_str)
            .and_then(Currency::from_code);

        let cell = self.session.grant.cell;
        let mut grounding = Grounding {
            digest: Some(guard::document_digest(&self.pseudonyms, cell, document)),
            ..Grounding::of(handle)
        };
        self.holding_named(reading, cited, document, &mut grounding)?;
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

impl Gateway {
    /// Holds the private holding a reading is about against the place
    /// the evidence cites for it: the holding's name has to stand there.
    fn holding_named(
        &self,
        reading: &Value,
        cited: &serde_json::Map<String, Value>,
        document: &str,
        grounding: &mut Grounding,
    ) -> Result<(), Refusal> {
        let Some(fund) = reading.get("fund").and_then(Value::as_u64) else {
            return Ok(());
        };
        let Some(citation) = cited.get("fund") else {
            grounding.doubts.push(Doubt::Uncited("fund"));
            return Ok(());
        };
        let place = span(citation)
            .and_then(|(from, to)| document.get(from..to))
            .ok_or_else(|| {
                Refusal("`evidence.fields.fund.at` is not a place in the document".into())
            })?;
        // The name, and not the beginning of a longer one.
        let alone = |at: Option<usize>| {
            at.and_then(|at| document.as_bytes().get(at))
                .is_none_or(|b| !b.is_ascii_alphanumeric())
        };
        let bounded =
            span(citation).is_some_and(|(from, to)| alone(from.checked_sub(1)) && alone(Some(to)));
        let named = u32::try_from(fund)
            .ok()
            .and_then(|id| self.world.private.get(&laicai_core::InstrumentId(id)))
            .is_some_and(|holding| bounded && holding.name == place);
        if !named {
            grounding
                .contradicted
                .push("the document does not name that holding at the place cited".into());
        }
        Ok(())
    }

    /// Where the documents behind a proposed capital call ask to be paid,
    /// held against the holding's accounts in the office file. `None` for any
    /// other proposal, and for a call that names no document.
    ///
    /// One person may approve only a call that cites its notice for the
    /// holding and the amount, and whose documents name at least one account,
    /// all on file, and nowhere the word IBAN without an account after it.
    /// Every document the proposal names is searched.
    pub(super) fn where_paid(&self, args: &Value) -> Result<Option<Paid>, Refusal> {
        let reading = &args["reading"];
        if reading.get("kind").and_then(Value::as_str) != Some("capital_call") {
            return Ok(None);
        }
        let cell = self.session.grant.cell;
        let evidence = args.get("evidence");
        let cited = evidence.and_then(|e| e.get("document"));
        let named = cited.into_iter().chain(
            args.get("sources")
                .and_then(Value::as_array)
                .into_iter()
                .flatten(),
        );
        let named: Vec<Handle> = named
            .filter_map(Value::as_str)
            .filter_map(Handle::parse)
            .collect();
        // Which of several is the notice is only known if one is cited.
        let one = cited.is_some() || named.windows(2).all(|two| two[0] == two[1]);
        let notice = named.first().copied().filter(|_| one);
        let mut found = crate::iban::Found::default();
        let mut holders: Vec<String> = Vec::new();
        let mut any = false;
        for handle in named {
            let sealed = self
                .vault
                .reveal(handle, cell)
                .map_err(|_| Refusal(format!("unknown source {handle}")))?;
            let here = crate::iban::found(sealed);
            for name in crate::holder::named(sealed) {
                if !holders.contains(&name) && holders.len() <= crate::holder::MOST {
                    holders.push(name);
                }
            }
            found.doubtful += here.doubtful;
            for iban in here.valid {
                if !found.valid.contains(&iban) {
                    found.valid.push(iban);
                }
            }
            any = true;
        }
        if !any {
            return Ok(None);
        }
        let holding = reading
            .get("fund")
            .and_then(Value::as_u64)
            .and_then(|id| u32::try_from(id).ok())
            .and_then(|id| self.world.private.get(&laicai_core::InstrumentId(id)));
        let on_file = holding.map_or(&[][..], |holding| &holding.pay_to);
        let holders = holding.map_or_else(Vec::new, |holding| {
            let fits = |says: String| Holder {
                fits: crate::holder::fits(&says, &holding.name),
                on_file: holding.name.clone(),
                says,
            };
            holders.into_iter().map(fits).collect()
        });
        let tied = evidence
            .and_then(|e| e.get("fields"))
            .is_some_and(|fields| fields.get("fund").is_some() && fields.get("amount").is_some());
        let strange = found.doubtful > 0 || found.valid.iter().any(|iban| !on_file.contains(iban));
        let why = if strange {
            Some("the notice asks for payment to an account that is not on file for this holding")
        } else if found.valid.is_empty() {
            Some("the notice names no account that is on file for this holding")
        } else if !tied {
            Some("the holding and the amount are not tied to places in the notice")
        } else {
            None
        };
        Ok(Some(Paid {
            why,
            pay_to: found.valid,
            holders,
            unreadable: found.doubtful,
            notice,
        }))
    }
}

/// What the documents behind a capital call say about where to pay.
pub(super) struct Paid {
    /// Why two people have to approve, when they do.
    pub why: Option<&'static str>,
    /// The accounts the documents name.
    pub pay_to: Vec<String>,
    /// Whose accounts they say those are.
    pub holders: Vec<Holder>,
    /// How often they say IBAN with no account after it.
    pub unreadable: usize,
    /// The notice: what is cited as evidence, or else the only source.
    pub notice: Option<Handle>,
}

/// Whose account it is by the notice, beside the name on file.
pub(super) struct Holder {
    pub says: String,
    pub on_file: String,
    /// See [`crate::holder::fits`].
    pub fits: &'static str,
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
