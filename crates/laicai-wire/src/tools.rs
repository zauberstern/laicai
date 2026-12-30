//! The tools, as the agent sees them, and the digest that pins them.
//!
//! A tool definition is an instruction to the model: change a description
//! and you have changed what the model will do. So the full set of
//! definitions is hashed (canonical JSON, BLAKE3, its own domain) and the
//! hash is published with every listing. A client that pins it notices if
//! the server it talks to starts describing its tools differently, which is
//! the "rug pull" every MCP threat model lists first.

use std::collections::BTreeSet;

use laicai_core::{Digest, Domain, canon};
use laicai_flow::Tool;
use serde_json::{Value, json};

/// The JSON definition of one tool.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per tool, in one place, is the point"
)]
pub fn definition(tool: Tool) -> Value {
    let money = json!({ "type": "string", "pattern": "^-?[0-9]+(\\.[0-9]+)?$" });
    let date = json!({ "type": "string", "pattern": "^[0-9]{4}-[0-9]{2}-[0-9]{2}$" });
    let (description, schema) = match tool {
        Tool::Custody => (
            "What the client has at each custodian: cash, holdings and their value in the reporting currency, and each custodian's share of the whole. The parts add up to `nav` exactly. `holdings` and `held` are the value and the number of everything kept there; `positions` lists the largest, five for each custodian unless `top` says otherwise. Name a `custodian` to see that one alone, twenty-five positions at a time, and `skip` to see the next ones.",
            json!({
                "type": "object",
                "properties": {
                    "custodian": { "type": "integer", "minimum": 0, "maximum": 65535 },
                    "top": { "type": "integer", "minimum": 1, "maximum": 200 },
                    "skip": { "type": "integer", "minimum": 0 }
                },
                "additionalProperties": false
            }),
        ),
        Tool::PrivateAssets => (
            "The client's holdings that have no price: for each, what was promised, called and sent back, what can still be called, what the stake was last said to be worth and on which day, that figure carried forward by the money moved since, the multiples on paid-in capital, and the internal rate of return, which is named only when exactly one rate fits. Also the total still callable against the cash on hand.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        Tool::Overview => (
            "The first screen of a client portal in one call: total wealth with its listed and private halves, cash against commitments still callable, worth by custodian, the largest issuers looked through, guideline breaches, and each private holding with its last valuation. It shows nothing that nav, custody, exposure and private_assets would not; the session needs all four.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        Tool::Reconcile => (
            "Hold one custodian's statement against the book. Give a `document` that is the bank's own statement of holdings or of cash, and the gateway reads it; or give the positions and cash balances the statement shows; every line that differs comes back with both figures and the difference, and a holding one side has and the other lacks is a difference too. For a `document` you are told which lines differ and the book's side of each, not the file's figures: those are for the person who opens it. Changes nothing.",
            json!({
                "type": "object",
                "properties": {
                    "custodian": { "type": "integer", "minimum": 0, "maximum": 65535 },
                    "document": { "type": "string", "pattern": "^memo:[0-9]+:[0-9]+$" },
                    "positions": {
                        "type": "array", "maxItems": 5000,
                        "items": {
                            "type": "object",
                            "properties": {
                                "isin": { "type": "string", "pattern": "^[A-Z0-9]{12}$" },
                                "units": money
                            },
                            "required": ["isin", "units"],
                            "additionalProperties": false
                        }
                    },
                    "cash": {
                        "type": "array", "maxItems": 5000,
                        "items": {
                            "type": "object",
                            "properties": {
                                "currency": { "type": "string", "minLength": 3, "maxLength": 3 },
                                "amount": money
                            },
                            "required": ["currency", "amount"],
                            "additionalProperties": false
                        }
                    }
                },
                "additionalProperties": false
            }),
        ),
        Tool::Nav => (
            "Net asset value of the client this session serves, in the client's reporting currency, with every position valued at the last price: `nav` is `cash` and `holdings`, and `held` is how many positions there are. `positions` lists the largest twenty-five; ask for more with `top`, and for the next ones with `skip`. With `on`, the value at the close of that day instead: what the book has for that day, each position at the last price given for that day or one before it, never a later one; `oldest_price` is the day of the oldest price used.",
            json!({
                "type": "object",
                "properties": {
                    "top": { "type": "integer", "minimum": 1, "maximum": 200 },
                    "skip": { "type": "integer", "minimum": 0 },
                    "on": date
                },
                "additionalProperties": false
            }),
        ),
        Tool::Exposure => (
            "Look-through exposure by issuer: funds are opened up to what they hold, all the way down. Returns the largest issuers and any above the concentration limit. If some of those funds hold each other, `funds_holding_each_other` names them: their part is solved for, exactly, and is not a sum anyone can follow down the filings.",
            json!({
                "type": "object",
                "properties": {
                    "top": { "type": "integer", "minimum": 1, "maximum": 50 },
                    "limit_percent": { "type": "integer", "minimum": 1, "maximum": 100 }
                },
                "additionalProperties": false
            }),
        ),
        Tool::Transactions => (
            "Recent cash movements in the reporting currency, at one custodian if you name it. Counterparties are pseudonymised and memo texts are sealed: you receive a handle such as memo:1:7, which you may cite as a source but cannot read. `documents` lists the latest notices received for the client, as handles of the same kind: nothing is booked for one until you propose it, and `read_document` tells you whether it is a kind the gateway can read.",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
                    "custodian": { "type": "integer", "minimum": 0, "maximum": 65535 }
                },
                "additionalProperties": false
            }),
        ),
        Tool::ProposeBooking => (
            "Propose a booking for a corporate action, a fee, a purchase or sale of a security, or a private holding's capital call or distribution (name the holding by its `fund` number from private_assets). A purchase or sale gives the `units`, the `amount` they cost or fetched before the bank's charges, and those charges as `costs`; what the units sold had cost, and the gain or loss, are worked out from the book. If the client's assets are kept at more than one custodian, say which one the event happened at with `custodian`. Nothing is posted: a valid proposal is reserved for a human to approve, an invalid one is refused with reasons. Read the source document twice if you can and give the second reading as well: a disagreement is shown to the reviewer. Both readings are yours, so their agreement vouches for nothing, and the reviewer is told so. If whoever read the document recorded where each figure stands, pass that as `evidence`: byte offsets into the document and a confidence per field. A figure the document does not state at the place cited is refused. A capital call that names a document, as `evidence` or among `sources`, is held to the bank details on file for the holding: unless it cites its notice for the holding and the amount and every account the documents name is on file, it is reserved for two people.",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 1 },
                    "reading": { "$ref": "#/$defs/event" },
                    "second_reading": { "$ref": "#/$defs/event" },
                    "custodian": { "type": "integer", "minimum": 0, "maximum": 65535 },
                    "sources": { "type": "array", "items": { "type": "string", "pattern": "^memo:[0-9]+:[0-9]+$" } },
                    "evidence": {
                        "type": "object",
                        "properties": {
                            "document": { "type": "string", "pattern": "^memo:[0-9]+:[0-9]+$" },
                            "fields": {
                                "type": "object",
                                "additionalProperties": {
                                    "type": "object",
                                    "properties": {
                                        "at": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "minItems": 2, "maxItems": 2 },
                                        "confidence": { "type": "integer", "minimum": 0, "maximum": 100 }
                                    },
                                    "required": ["at", "confidence"],
                                    "additionalProperties": false
                                }
                            }
                        },
                        "required": ["document", "fields"],
                        "additionalProperties": false
                    }
                },
                "required": ["id", "reading"],
                "additionalProperties": false,
                "$defs": {
                    "event": {
                        "type": "object",
                        "properties": {
                            "kind": { "enum": ["dividend", "return_of_capital", "split", "fee", "capital_call", "distribution", "purchase", "sale"] },
                            "units": { "type": "string", "pattern": "^[0-9]{1,15}(\\.[0-9]{1,6})?$" },
                            "costs": money,
                            "fund": { "type": "integer", "minimum": 0 },
                            "recallable": money,
                            "isin": { "type": "string" },
                            "currency": { "type": "string", "minLength": 3, "maxLength": 3 },
                            "gross": money, "withheld": money, "amount": money,
                            "price": money, "cash_in_lieu": money,
                            "from": { "type": "integer", "minimum": 1 },
                            "to": { "type": "integer", "minimum": 1 },
                            "effective": date
                        },
                        "required": ["kind", "currency", "effective"],
                        "additionalProperties": false
                    }
                }
            }),
        ),
        Tool::VerifyClaims => (
            "Check every number in a draft against the figures this session has served with receipts: the value at the precision written, and its kind, so a percentage must be backed by a percentage and an amount by an amount in that currency. Returns the numbers nothing supports, and separately the dates this session never served. Run it before you send a client anything with numbers in it.",
            json!({
                "type": "object",
                "properties": { "text": { "type": "string", "maxLength": 20000 } },
                "required": ["text"],
                "additionalProperties": false
            }),
        ),
        Tool::Breakdown => (
            "Look-through exposure grouped by country, sector or currency. What nobody has classified is reported as its own figure. A currency breakdown can be shown after hedges; any breakdown can include the entities this client owns shares of, at those shares. `funds_holding_each_other` names funds that hold each other, whose part is solved for.",
            json!({
                "type": "object",
                "properties": {
                    "by": { "enum": ["country", "currency", "sector"] },
                    "hedged": { "type": "boolean" },
                    "consolidated": { "type": "boolean" }
                },
                "required": ["by"],
                "additionalProperties": false
            }),
        ),
        Tool::Performance => (
            "The client's return over a period: time-weighted (how the manager did, whatever the client paid in or took out) or modified Dietz (how the client's money did). It is measured on the value of each day a price was given for something held or money came or went, worked out from the book and the prices of that day; `carried_forward` counts the times a holding was valued at an earlier day's price. `values` lists the days. If a day the client was told of is now valued otherwise, the changed days and the return as first reported come back too. `flows_at` is needed only for a client with no convention on file.",
            json!({
                "type": "object",
                "properties": {
                    "from": date, "to": date,
                    "method": { "enum": ["time_weighted", "modified_dietz"] },
                    "flows_at": { "enum": ["open", "close"] },
                    "values": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        Tool::CheckTrade => (
            "Test a trade against the client's investment guidelines before anyone places it, with funds opened up to what they hold. Says which breaches the trade would cause or deepen, which exist already, and which it would cure. `funds_holding_each_other` names funds that hold each other, whose part is solved for. Places nothing.",
            json!({
                "type": "object",
                "properties": { "isin": { "type": "string" }, "amount": money },
                "required": ["isin", "amount"],
                "additionalProperties": false
            }),
        ),
        Tool::Calculate => (
            "Exact arithmetic on figures this session has already served: a sum, a difference (first minus second), a share (first as a percentage of second) or a change (from first to second, as a percentage). Write each figure as it was served, with its % sign if it had one. Use this instead of working a number out yourself; the result is a served figure and passes verify_claims.",
            json!({
                "type": "object",
                "properties": {
                    "op": { "enum": ["sum", "difference", "share", "change"] },
                    "of": { "type": "array", "items": { "type": "string", "maxLength": 64 }, "minItems": 2, "maxItems": 16 },
                    "places": { "type": "integer", "minimum": 0, "maximum": 6 }
                },
                "required": ["op", "of"],
                "additionalProperties": false
            }),
        ),
        Tool::ReadDocument => (
            "Have a sealed document read for you. You are told what kind of document it is and which fields were found, with a confidence for each, and none of its words or figures. It reads dividend notices and capital calls in German or English, and a bank's own statements (SWIFT MT535, MT536 and MT940, and camt.053 of ISO 20022), and refuses anything else. Of a bank's statement you are told which it is, the custodian whose account it names, its day and, for one of movements, how many it reports; hold one of holdings or of cash against the book with reconcile. Name a `movement`, counted from 1, to learn whether it is a purchase, a sale or something else, which is for a person to enter. A movement is proposed once. To book what it read, use it as a step of run_plan, and propose at the custodian it named.",
            json!({
                "type": "object",
                "properties": {
                    "document": { "type": "string", "pattern": "^memo:[0-9]+:[0-9]+$" },
                    "movement": { "type": "integer", "minimum": 1 }
                },
                "required": ["document"],
                "additionalProperties": false
            }),
        ),
        Tool::RunPlan => (
            "Run up to sixteen tool calls as one. Write every step before any runs; where an argument should be an earlier step's result, write {\"$from\": \"<step name>\", \"at\": \"<JSON pointer>\"} in its place. A read_document step holds `/reading` and `/evidence` for propose_booking, which is the only place they may go. A plan may propose a booking only as its last step. You are given the results of the steps named in `return`. The plan is checked whole first: if any step could not run, none does.",
            json!({
                "type": "object",
                "properties": {
                    "steps": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 16,
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string", "pattern": "^[a-z][a-z0-9_]{0,31}$" },
                                "tool": { "type": "string" },
                                "arguments": { "type": "object" }
                            },
                            "required": ["name", "tool", "arguments"],
                            "additionalProperties": false
                        }
                    },
                    "return": { "type": "array", "items": { "type": "string" }, "maxItems": 16 }
                },
                "required": ["steps"],
                "additionalProperties": false
            }),
        ),
    };
    json!({ "name": tool.name(), "description": description, "inputSchema": schema })
}

/// The definitions of the tools in `tools`, in wire order.
pub fn listing(tools: impl IntoIterator<Item = Tool>) -> Vec<Value> {
    tools.into_iter().map(definition).collect()
}

/// The pin: a digest over the canonical JSON of the full listing.
pub fn pin(listing: &[Value]) -> Digest {
    let text =
        canon::to_string(&Value::Array(listing.to_vec())).expect("definitions use integers only");
    Domain::ToolSchema.hash(text.as_bytes())
}

/// The fields each tool may return. Anything else is dropped on the way out.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per tool, in one place, is the point"
)]
pub fn allowed_fields(tool: Tool) -> BTreeSet<&'static str> {
    if tool == Tool::RunPlan {
        // A plan's answer holds its steps' answers, each already cut down
        // to its own fields on the way through.
        return Tool::ALL
            .into_iter()
            .filter(|step| *step != Tool::RunPlan)
            .flat_map(allowed_fields)
            .chain(["ran", "results", "step", "data"])
            .collect();
    }
    let fields: &[&str] = match tool {
        Tool::Nav => &[
            "nav",
            "currency",
            "cash",
            "holdings",
            "held",
            "positions",
            "isin",
            "name",
            "units",
            "value",
            "as_of",
            "on",
            "oldest_price",
        ],
        Tool::Exposure => &[
            "total",
            "currency",
            "issuers",
            "issuer",
            "value",
            "share_percent",
            "breaches",
            "limit_percent",
            "unmapped",
            "refresh",
            "funds_holding_each_other",
        ],
        Tool::Transactions => &[
            "transactions",
            "documents",
            "document",
            "custodian",
            "date",
            "amount",
            "currency",
            "direction",
            "counterparty",
            "memo",
        ],
        Tool::ProposeBooking => &["status", "route", "findings", "legs", "reservation"],
        Tool::VerifyClaims => &["checked", "unsupported", "dates_not_served", "text", "at"],
        Tool::Breakdown => &[
            "by",
            "currency",
            "total",
            "parts",
            "label",
            "value",
            "share_percent",
            "unclassified",
            "hedged",
            "consolidated",
            "funds_holding_each_other",
        ],
        Tool::Performance => &[
            "refresh",
            "way",
            "days_valued",
            "days_linked",
            "method",
            "from",
            "to",
            "valuations",
            "carried_forward",
            "values",
            "return_percent",
            "exact_to_the_last_digit",
            "restated",
            "date",
            "was",
            "now",
            "value",
            "flow",
            "reported_return_percent",
        ],
        Tool::CheckTrade => &[
            "clear",
            "caused",
            "worsened",
            "standing",
            "cured",
            "guideline",
            "issuer",
            "measured_percent",
            "limit_percent",
            "funds_holding_each_other",
        ],
        Tool::Calculate => &["op", "of", "result", "unit"],
        Tool::ReadDocument => &[
            "kind",
            "fields",
            "field",
            "confidence",
            "custodian",
            "dated",
            "movements",
        ],
        Tool::RunPlan => &[],
        Tool::Custody => &[
            "total",
            "currency",
            "custodians",
            "custodian",
            "name",
            "cash",
            "holdings",
            "held",
            "positions",
            "isin",
            "units",
            "value",
            "share_percent",
            "as_of",
        ],
        Tool::PrivateAssets => &[
            "currency",
            "holdings",
            "fund",
            "name",
            "committed",
            "called",
            "distributed",
            "unfunded",
            "dpi",
            "rvpi",
            "tvpi",
            "valued",
            "on",
            "stated",
            "flows_since",
            "carried_forward",
            "rate_percent",
            "exact_to_the_last_digit",
            "rate_unmeasured",
            "cash",
            "uncovered",
            "as_of",
        ],
        Tool::Overview => &[
            "currency",
            "wealth",
            "listed",
            "private",
            "cash",
            "unfunded",
            "uncovered",
            "custodians",
            "custodian",
            "name",
            "total",
            "share_percent",
            "issuers",
            "issuer",
            "value",
            "breaches",
            "holdings",
            "fund",
            "valued",
            "on",
            "stated",
            "flows_since",
            "carried_forward",
            "tvpi",
            "rate_percent",
            "as_of",
            "funds_holding_each_other",
        ],
        Tool::Reconcile => &[
            "custodian",
            "name",
            "agreed",
            "clean",
            "breaks",
            "kind",
            "isin",
            "currency",
            "book",
            "statement",
            "difference",
            "dated",
            "as_of",
        ],
    };
    fields.iter().copied().collect()
}
