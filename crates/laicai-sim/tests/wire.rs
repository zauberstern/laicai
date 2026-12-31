//! The gateway as an MCP client sees it: framing, versions, pins, refusals.

use laicai_flow::{Grant, Policy, Tool};
use laicai_seal::archive::{self, Frame};
use laicai_sim::fixture::{self, ADLER};
use laicai_wire::past::Question;
use laicai_wire::{Gateway, Keys, rpc, verify_result};
use serde_json::{Value, json};

fn gateway(tools: &[Tool]) -> Gateway {
    let (world, _) = fixture::office();
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    Gateway::new(
        world,
        Grant::new("copilot", ADLER, tools, 1_000, 1),
        Policy::shipped(),
        &keys,
    )
}

fn exchange(g: &mut Gateway, input: &str) -> Vec<Value> {
    let mut out = Vec::new();
    g.serve(input.as_bytes(), &mut out, &mut Detached).unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn call(name: &str, args: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": name, "arguments": args } }).to_string()
}

#[test]
fn an_agent_cannot_vouch_for_its_own_reading() {
    let mut g = gateway(&Tool::ALL);
    let fee = json!({ "kind": "fee", "amount": "90000.00", "currency": "EUR", "effective": "2026-05-15" });
    let said = g
        .call(
            Tool::ProposeBooking,
            &json!({ "id": 1, "reading": fee, "second_reading": fee }),
        )
        .unwrap();
    assert_eq!(said["data"]["status"], "reserved");
    assert_eq!(said["data"]["route"], "review");
    // The approver sees it too, before anything is posted.
    assert_eq!(
        g.waiting(ADLER)[0]["findings"],
        json!(["both readings came from the agent that proposed this"])
    );
}

#[test]
fn modern_and_legacy_clients_both_find_their_way_in() {
    let mut g = gateway(&Tool::ALL);
    let replies = exchange(
        &mut g,
        concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"ping","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2024-11-05"}}}"#,
            "\n",
        ),
    );
    assert_eq!(replies.len(), 3, "notifications get no reply");
    assert_eq!(
        replies[0]["result"]["supportedVersions"],
        json!([rpc::PROTOCOL, rpc::LEGACY])
    );
    assert_eq!(replies[0]["result"]["resultType"], "complete");
    assert_eq!(replies[1]["result"]["protocolVersion"], rpc::LEGACY);
    assert_eq!(replies[2]["error"]["code"], -32022);
    assert_eq!(replies[2]["error"]["data"]["requested"], "2024-11-05");
}

#[test]
fn the_listing_is_pinned_and_scoped_to_the_capability() {
    let mut g = gateway(&[Tool::Nav, Tool::VerifyClaims]);
    let list = &exchange(
        &mut g,
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n",
    )[0]["result"];
    let names: Vec<&str> = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["nav", "verify_claims"]);
    // Changing any tool description changes this value. That is the point:
    // update it deliberately, in the same commit, with a reason.
    assert_eq!(list["_meta"]["laicai/pin"], g.pin().to_hex());
    assert_eq!(
        g.pin(),
        laicai_wire::tools::pin(&laicai_wire::tools::listing(Tool::ALL))
    );
}

#[test]
fn every_answer_carries_a_receipt_that_checks_out() {
    let mut g = gateway(&Tool::ALL);
    let reply = &exchange(&mut g, &(call("nav", &json!({})) + "\n"))[0]["result"];
    assert_eq!(reply["isError"], false);
    let structured = &reply["structuredContent"];
    // 250 252.96 cash plus 18 000 + 18 200 + 100 000 + 22 500 in positions.
    assert_eq!(structured["data"]["nav"], "408952.96");
    assert!(verify_result(structured, &g.notary()));
    let mut forged = structured.clone();
    forged["data"]["nav"] = json!("408952.97");
    assert!(!verify_result(&forged, &g.notary()));
}

#[test]
fn answers_given_together_share_a_signature_and_each_has_its_own_receipt() {
    let mut g = gateway(&Tool::ALL);
    let ask = |g: &mut Gateway, name: &str, args: &Value| {
        let message = serde_json::from_str(&call(name, args)).unwrap();
        g.reply(&message).unwrap()
    };
    let fee =
        json!({ "kind": "fee", "amount": "90.00", "currency": "EUR", "effective": "2026-05-15" });
    let propose = json!({ "id": 1, "reading": fee, "second_reading": fee });

    // Among them one question three times, a page made of other answers,
    // and one that is refused and needs no receipt.
    let together = [
        ask(&mut g, "transactions", &json!({})),
        ask(&mut g, "nav", &json!({})),
        ask(&mut g, "transactions", &json!({})),
        ask(&mut g, "overview", &json!({})),
        ask(&mut g, "check_trade", &json!({})),
        ask(&mut g, "transactions", &json!({})),
    ];
    let heads = |g: &mut Gateway| {
        let notary = g.notary();
        laicai_seal::archive::audit(g.archive(), &notary)
            .unwrap()
            .heads
    };
    let receipts = g.receipts(|_| Ok(())).unwrap();
    assert_eq!(heads(&mut g), 1);
    let told = together.map(|reply| reply.seal(&receipts).into_value()["result"].take());
    let index = |told: &Value| told["structuredContent"]["receipt"]["index"].clone();
    for (n, told) in told.iter().enumerate() {
        assert_eq!(told["isError"], n == 4, "{told}");
        assert!(n == 4 || verify_result(&told["structuredContent"], &g.notary()));
    }
    // Said three times, it is the last that can be shown to be the latest.
    assert_eq!(index(&told[0]), index(&told[5]));
    assert_eq!(index(&told[2]), index(&told[5]));

    // One question with two answers takes two signatures: when the second
    // is on the record, the first cannot be shown to be the latest.
    let from = g.archive().len();
    let early = ask(&mut g, "transactions", &json!({}));
    let reserved = ask(&mut g, "propose_booking", &propose);
    let person = laicai_flow::Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    };
    g.decide(1, &person, true, true).unwrap();
    let late = ask(&mut g, "transactions", &json!({}));
    let receipts = g.receipts(|_| Ok(())).unwrap();
    assert_eq!(heads(&mut g), 3);
    let [early, _, late] =
        [early, reserved, late].map(|reply| reply.seal(&receipts).into_value()["result"].take());
    assert_ne!(
        early["structuredContent"]["data"],
        late["structuredContent"]["data"]
    );
    for told in [early, late] {
        assert!(verify_result(&told["structuredContent"], &g.notary()));
    }
    // What is written around the signature in the middle is no lie to an audit.
    let agreed = laicai_wire::trail::entries_agree(g.archive());
    assert!(agreed.unwrap().answers >= 7);
    // And a disk that had not got to all of it when the power went stops no
    // restart, whichever part is missing.
    let (log, notary) = (g.archive().to_vec(), g.notary());
    for hole in (from..log.len()).step_by(512) {
        let mut left = log.clone();
        let sector = hole / 512 * 512;
        left[sector.max(from)..log.len().min(sector + 512)].fill(0);
        let kept = laicai_seal::archive::recover(&left, &notary);
        assert!(kept.is_ok_and(|kept| kept >= from), "{sector}: {kept:?}");
    }
}

#[test]
fn memos_arrive_sealed_and_counterparties_pseudonymised() {
    let mut g = gateway(&Tool::ALL);
    let reply = &exchange(
        &mut g,
        &(call("transactions", &json!({ "limit": 50 })) + "\n"),
    )[0];
    let text = reply.to_string();
    assert!(!text.contains("IGNORE") && !text.contains("ignore all previous"));
    assert!(!text.contains("DE89370400440532013000"));
    let rows = reply["result"]["structuredContent"]["data"]["transactions"]
        .as_array()
        .unwrap();
    let annotated: Vec<&Value> = rows.iter().filter(|r| r.get("memo").is_some()).collect();
    assert_eq!(annotated.len(), 2);
    assert!(
        annotated
            .iter()
            .all(|r| r["memo"].as_str().unwrap().starts_with("memo:1:"))
    );
    assert_eq!(
        annotated[0]["counterparty"], annotated[1]["counterparty"],
        "one custodian, one pseudonym"
    );
}

#[test]
fn look_through_finds_rheinwerk_behind_two_funds() {
    let mut g = gateway(&Tool::ALL);
    let reply = &exchange(
        &mut g,
        &(call("exposure", &json!({ "top": 3, "limit_percent": 10 })) + "\n"),
    )[0];
    let data = &reply["result"]["structuredContent"]["data"];
    assert_eq!(data["issuers"][0]["issuer"], "Rheinwerk AG");
    assert_eq!(data["refresh"], "full");
    assert!(
        data["breaches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["issuer"] == "Rheinwerk AG")
    );
    let again = &exchange(&mut g, &(call("exposure", &json!({})) + "\n"))[0];
    assert_eq!(
        again["result"]["structuredContent"]["data"]["refresh"],
        "unchanged"
    );
}

#[test]
fn refusals_are_answers_not_crashes() {
    let mut g = gateway(&[Tool::Nav]);
    let replies = exchange(
        &mut g,
        &[
            call("exposure", &json!({})),
            call("no_such_tool", &json!({})),
            "{not json".to_owned(),
        ]
        .join("\n"),
    );
    assert_eq!(replies[0]["result"]["isError"], true);
    assert_eq!(
        replies[0]["result"]["content"][0]["text"],
        "this session is not granted `exposure`"
    );
    assert_eq!(replies[1]["error"]["code"], -32602);
    assert_eq!(replies[2]["error"]["code"], -32700);
}

#[test]
fn a_refusal_is_on_the_record_and_a_restart_keeps_it() {
    let mut g = gateway(&[Tool::Nav]);
    assert!(g.call(Tool::Exposure, &json!({})).is_err());
    assert!(g.call(Tool::Exposure, &json!({})).is_err());
    assert!(g.call(Tool::Nav, &json!({})).is_ok());
    let archive = g.archive().to_vec();
    let audit = laicai_seal::archive::audit(&archive, &g.notary()).unwrap();
    assert_eq!(
        (audit.entries, audit.heads),
        (4, 1),
        "two refusals, a question and its answer, signed for together"
    );

    // A new process with the same keys takes the archive up, and its next
    // refusal is a fifth entry, not a second copy of the first.
    let mut again = gateway(&[Tool::Nav]);
    assert_eq!(again.resume_log(&archive), Ok(4));
    assert!(again.call(Tool::Exposure, &json!({})).is_err());
    let whole = [archive, again.archive().to_vec()].concat();
    let audit = laicai_seal::archive::audit(&whole, &again.notary()).unwrap();
    assert_eq!((audit.entries, audit.heads), (5, 2));
}

#[test]
fn an_expired_capability_stops_working_mid_session() {
    let mut g = gateway(&Tool::ALL);
    g.set_time(1_001);
    let reply = &exchange(&mut g, &(call("nav", &json!({})) + "\n"))[0];
    assert_eq!(
        reply["result"]["content"][0]["text"],
        "this session's capability has expired"
    );
}

#[test]
fn an_oversized_line_is_refused_and_the_next_one_served() {
    let mut g = gateway(&Tool::ALL);
    let huge = format!("{{\"pad\":\"{}\"}}", "x".repeat(rpc::MAX_LINE + 10));
    let replies = exchange(
        &mut g,
        &format!("{huge}\n{{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"ping\"}}\n"),
    );
    assert_eq!(replies[0]["error"]["message"], "Request too large");
    assert_eq!(replies[1]["id"], 5);
}

fn refusal(g: &mut Gateway, name: &str, args: &Value) -> String {
    let reply = exchange(g, &(call(name, args) + "\n")).remove(0);
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn odd_proposals_are_refused_before_they_reach_the_book() {
    let mut g = gateway(&Tool::ALL);
    let fee =
        json!({ "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": "2026-06-02" });
    let zero = json!({ "id": 0, "reading": fee, "second_reading": fee });
    assert!(refusal(&mut g, "propose_booking", &zero).contains("must not be zero"));
    let loose = json!({ "id": 5, "reading": fee, "sources": "memo:1:0" });
    assert!(refusal(&mut g, "propose_booking", &loose).contains("list of handles"));
    let far =
        json!({ "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": "429497-01-01" });
    refusal(
        &mut g,
        "propose_booking",
        &json!({ "id": 6, "reading": far }),
    );
    let long = json!({ "text": "1 ".repeat(10_001) });
    assert!(refusal(&mut g, "verify_claims", &long).contains("limited"));
    assert!(refusal(&mut g, "exposure", &json!({ "top": 1.5 })).contains("canonical"));
    assert_eq!(g.reserved(), Vec::<u64>::new());
}

#[test]
fn the_scrubber_ignores_case_and_sees_through_json_escapes() {
    let scrubber = laicai_wire::guard::Scrubber::new(["Dr. \"K\" Adler", "DE89370400440532013000"]);
    assert!(!scrubber.clean(r#"{"name":"dr. \"k\" adler"}"#));
    assert!(!scrubber.clean("iban de89370400440532013000"));
    assert!(scrubber.clean(r#"{"name":"cp:5ef7d7e6"}"#));
}

/// A host whose clock runs a week per request and which keeps what it is
/// given.
#[derive(Default)]
struct Week {
    now: u64,
    archive: Vec<u8>,
    commands: usize,
}

impl laicai_wire::Host for Week {
    fn mark(&self) -> Option<laicai_book::Mark> {
        None
    }

    fn now(&mut self) -> u64 {
        self.now += 700_000;
        self.now
    }

    fn persist(
        &mut self,
        archive: &[u8],
        commands: &[laicai_book::Command],
    ) -> std::io::Result<()> {
        self.archive.extend_from_slice(archive);
        self.commands += commands.len();
        Ok(())
    }
}

#[test]
fn the_host_keeps_the_record_and_the_clock() {
    let (world, _) = fixture::office();
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, 2_000_000, 1);
    let mut g = Gateway::new(world, grant, Policy::shipped(), &keys);
    let mut host = Week::default();
    let fee =
        json!({ "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": "2026-06-02" });
    let input = [
        call(
            "propose_booking",
            &json!({ "id": 7, "reading": fee, "second_reading": fee }),
        ),
        call("nav", &json!({})),
        call("nav", &json!({})),
    ]
    .join("\n");
    let mut out = Vec::new();
    g.serve(input.as_bytes(), &mut out, &mut host).unwrap();
    let replies: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();

    // The reservation made in week one has lapsed by week two.
    assert_eq!(
        replies[0]["result"]["structuredContent"]["data"]["status"],
        "reserved"
    );
    assert_eq!(g.reserved(), Vec::<u64>::new());
    // By week three the capability itself has run out.
    assert_ne!(replies[1]["result"]["isError"], true);
    assert_eq!(replies[2]["result"]["isError"], true);
    // Everything answered is already with the host, and it audits.
    let audit = laicai_seal::archive::audit(&host.archive, &g.notary()).unwrap();
    assert_eq!(
        audit.entries, 6,
        "two questions, their answers, what waits for a person and one refusal"
    );
    let archive = String::from_utf8_lossy(&host.archive);
    assert!(archive.contains(r#""event":"refused""#) && archive.contains("expired"));
    assert!(host.commands >= 3, "the reservation and the expiries");
    assert_eq!(g.archive(), &[] as &[u8], "nothing left behind in memory");
}

/// A host with a stopped clock and nowhere to write.
struct Detached;

impl laicai_wire::Host for Detached {
    fn mark(&self) -> Option<laicai_book::Mark> {
        None
    }

    fn now(&mut self) -> u64 {
        0
    }

    fn persist(&mut self, _: &[u8], _: &[laicai_book::Command]) -> std::io::Result<()> {
        Ok(())
    }
}

fn answer(g: &mut Gateway, name: &str, args: &Value) -> Value {
    let reply = exchange(g, &(call(name, args) + "\n")).remove(0);
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    assert!(verify_result(
        &reply["result"]["structuredContent"],
        &g.notary()
    ));
    reply["result"]["structuredContent"]["data"].clone()
}

#[test]
fn a_breakdown_adds_up_and_shows_what_is_unclassified() {
    let mut g = gateway(&Tool::ALL);
    let total = answer(&mut g, "exposure", &json!({}))["total"].clone();

    let sector = answer(&mut g, "breakdown", &json!({ "by": "sector" }));
    assert_eq!(sector["total"], total);
    let labels: Vec<&str> = sector["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["label"].as_str().unwrap())
        .collect();
    assert_eq!(
        labels,
        ["Financials", "Industrials", "Technology", "Utilities"]
    );
    // Kontor has no sector on file (4,500.00 through the Welt ETF), and
    // the two funds leave 10,450.00 of themselves unexplained. Both are
    // shown as unclassified and not folded into the sectors.
    assert_eq!(sector["unclassified"], "14950.00");

    let currency = answer(&mut g, "breakdown", &json!({ "by": "currency" }));
    let usd = |v: &Value| {
        v["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["label"] == "USD")
            .unwrap()["value"]
            .clone()
    };
    assert_eq!(usd(&currency), "9000.00"); // Atlas, 40% of the ETF's 22,500
    let hedged = answer(
        &mut g,
        "breakdown",
        &json!({ "by": "currency", "hedged": true }),
    );
    assert_eq!(usd(&hedged), "4000.00"); // less the 5,000 sold forward
    assert_eq!(
        hedged["total"], total,
        "a hedge moves exposure and makes none"
    );

    assert_eq!(
        refusal(
            &mut g,
            "breakdown",
            &json!({ "by": "sector", "hedged": true })
        ),
        "only a currency breakdown can be hedged"
    );
    assert_eq!(
        refusal(&mut g, "breakdown", &json!({ "by": "mood" })),
        "`by` must be one of: country, currency, sector"
    );
}

#[test]
fn a_consolidated_breakdown_takes_the_owned_share_and_no_more() {
    let mut g = gateway(&Tool::ALL);
    let alone = answer(&mut g, "breakdown", &json!({ "by": "country" }));
    let with = answer(
        &mut g,
        "breakdown",
        &json!({ "by": "country", "consolidated": true }),
    );
    // The holding company has 200 Kontor at 80.00; the Adlers own 75% of it.
    assert_eq!(alone["total"], "158700.00");
    assert_eq!(with["total"], "170700.00");
    // The Brandt foundation, which the Adlers own nothing of, changes nothing.
    assert_eq!(with["consolidated"], true);
}

#[test]
fn performance_is_measured_and_a_restatement_is_explained() {
    let mut g = gateway(&Tool::ALL);
    let twr = answer(&mut g, "performance", &json!({}));
    assert_eq!(twr["from"], "2025-01-02");
    assert_eq!(twr["to"], "2025-12-31");
    assert_eq!(twr["valuations"], 5);
    assert_eq!(twr["carried_forward"], 0);
    assert_eq!(twr["exact_to_the_last_digit"], true);
    // 405370.00/408700.00 x 411767.96/405370.00 x 412432.96/411767.96
    // x 408952.96/412432.96, which is 408952.96/408700.00: the prices
    // ended the year where they began it, and two dividends came.
    assert_eq!(twr["return_percent"], "0.06");
    // June was first reported 350.00 lower. That moves a quarter into its
    // neighbour and the year not at all.
    assert_eq!(
        twr["restated"],
        json!([{
            "date": "2025-06-30",
            "was": { "value": "411417.96", "flow": "0.00" },
            "now": { "value": "411767.96", "flow": "0.00" },
        }])
    );
    assert_eq!(twr["reported_return_percent"], "0.06");

    let dietz = answer(
        &mut g,
        "performance",
        &json!({ "method": "modified_dietz" }),
    );
    assert_eq!(dietz["return_percent"], "0.06");

    // A period the restatement does not touch reports none.
    let autumn = answer(&mut g, "performance", &json!({ "from": "2025-09-30" }));
    assert_eq!(autumn["valuations"], 2);
    assert_eq!(autumn["return_percent"], "-0.84");
    assert!(autumn.get("restated").is_none());

    assert_eq!(
        refusal(&mut g, "performance", &json!({ "from": "2026-01-01" })),
        "no valuations fall in that period"
    );
    assert_eq!(
        refusal(&mut g, "performance", &json!({ "from": "2025-12-31" })),
        "a return needs two valuations on different days"
    );
    assert_eq!(
        refusal(&mut g, "performance", &json!({ "method": "vibes" })),
        "`method` must be time_weighted or modified_dietz"
    );
    assert_eq!(
        refusal(&mut g, "performance", &json!({ "to": "soon" })),
        "`to` must be a date, yyyy-mm-dd"
    );
}

#[test]
fn a_trade_is_checked_against_the_mandate_before_it_exists() {
    let mut g = gateway(&Tool::ALL);
    // Rheinwerk is 33.93% looked through. Buying 5,000 more crosses 35%.
    let buy = answer(
        &mut g,
        "check_trade",
        &json!({ "isin": "DE000RHW0017", "amount": "5000.00" }),
    );
    assert_eq!(buy["clear"], false, "{buy}");
    assert_eq!(
        buy["caused"],
        json!([{
            "guideline": "No more than 35% in any one issuer", "issuer": "Rheinwerk AG",
            "measured_percent": "35.95", "limit_percent": "35.00",
        }])
    );
    // The same money into the fund that holds it is clear: 30% of it is
    // Rheinwerk, and the rest dilutes.
    let fund = answer(
        &mut g,
        "check_trade",
        &json!({ "isin": "DE000EUF1003", "amount": "5000.00" }),
    );
    assert_eq!(fund["clear"], true);
    // A large purchase of the bank breaks two lines at once: the issuer
    // limit, and financials together, counting the insurer inside the ETF.
    let bank = answer(
        &mut g,
        "check_trade",
        &json!({ "isin": "DE000ALP0012", "amount": "30000.00" }),
    );
    assert_eq!(
        bank["caused"],
        json!([
            {
                "guideline": "No more than 35% in any one issuer", "issuer": "Alpenbank AG",
                "measured_percent": "39.39", "limit_percent": "35.00",
            },
            { "guideline": "Financials at most 40%", "measured_percent": "41.77", "limit_percent": "40.00" },
        ])
    );
    // Selling is clear, and nothing was placed either way.
    let sell = answer(
        &mut g,
        "check_trade",
        &json!({ "isin": "DE000RHW0017", "amount": "-5000.00" }),
    );
    assert_eq!(
        sell,
        json!({ "clear": true, "caused": [], "worsened": [], "standing": [], "cured": [] })
    );
    assert_eq!(answer(&mut g, "nav", &json!({}))["nav"], "408952.96");

    assert_eq!(
        refusal(
            &mut g,
            "check_trade",
            &json!({ "isin": "DE000RHW0017", "amount": "-18000.01" })
        ),
        "that would sell more of it than the client holds"
    );
    assert_eq!(
        refusal(
            &mut g,
            "check_trade",
            &json!({ "isin": "XX", "amount": "1.00" })
        ),
        "unknown instrument XX"
    );
}

#[test]
fn the_gateway_does_the_arithmetic_and_only_on_what_it_served() {
    let mut g = gateway(&Tool::ALL);
    let figure = "408952.96";
    assert_eq!(
        refusal(
            &mut g,
            "calculate",
            &json!({ "op": "sum", "of": [figure, "250252.96"] })
        ),
        format!("`{figure}` is not a figure this session has served; read it first")
    );
    answer(&mut g, "nav", &json!({}));
    let invested = answer(
        &mut g,
        "calculate",
        &json!({ "op": "difference", "of": [figure, "250252.96"] }),
    );
    assert_eq!(
        invested,
        json!({ "op": "difference", "of": [figure, "250252.96"], "result": "158700.00", "unit": "EUR" })
    );
    // Not a served figure with something after it, which would be a sum
    // over 18,000 where 18,000,000 was written.
    for text in ["EUR 18000 000", "EUR 18 000 000", "18000.00 1"] {
        let sum = json!({ "op": "sum", "of": [text, figure] });
        assert_eq!(
            refusal(&mut g, "calculate", &sum),
            format!("`{text}` is not a figure this session has served; read it first")
        );
    }
    // The result is itself a served figure: it can be an operand, and it
    // passes the claim check.
    let cash_share = answer(
        &mut g,
        "calculate",
        &json!({ "op": "share", "of": ["250252.96", figure], "places": 1 }),
    );
    assert_eq!(cash_share["result"], "61.2");
    assert_eq!(cash_share["unit"], "percent");
    let again = answer(
        &mut g,
        "calculate",
        &json!({ "op": "sum", "of": ["158700.00", "250252.96"] }),
    );
    assert_eq!(again["result"], figure);
    let draft = "Invested: 158.700,00 EUR, with 61,2 % held in cash.";
    assert_eq!(
        answer(&mut g, "verify_claims", &json!({ "text": draft }))["unsupported"],
        json!([])
    );

    let change = answer(
        &mut g,
        "calculate",
        &json!({ "op": "change", "of": ["18000.00", "18200.00"], "places": 3 }),
    );
    assert_eq!(change["result"], "1.111");

    for (args, why) in [
        (
            json!({ "op": "sum", "of": [figure] }),
            "`of` takes between 2 and 16 figures",
        ),
        (
            json!({ "op": "share", "of": [figure, figure, figure] }),
            "`share` takes exactly two figures",
        ),
        (
            json!({ "op": "root", "of": [figure, figure] }),
            "`op` must be sum, difference, share or change",
        ),
        (
            json!({ "op": "sum", "of": [figure, "about 5"] }),
            "`about 5` is not a figure this session has served; read it first",
        ),
    ] {
        assert_eq!(refusal(&mut g, "calculate", &args), why);
    }
}

#[test]
fn what_cannot_be_right_is_refused_not_guessed() {
    let mut g = gateway(&Tool::ALL);
    let fee = |effective: &str| {
        let reading =
            json!({ "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": effective });
        json!({ "id": 1, "reading": reading, "second_reading": reading })
    };
    for impossible in [
        "2026-02-29",
        "2026-02-31",
        "2026-04-31",
        "2026-13-01",
        "2026-00-10",
        "1900-02-29",
    ] {
        assert_eq!(
            refusal(&mut g, "propose_booking", &fee(impossible)),
            "`effective` must be a date that exists, yyyy-mm-dd",
            "{impossible}"
        );
    }
    assert_eq!(
        answer(&mut g, "propose_booking", &fee("2028-02-29"))["status"],
        "reserved"
    );

    let split = |from: u64| {
        let reading = json!({
            "kind": "split", "currency": "EUR", "isin": "DE000RHW0017", "from": from, "to": 2,
            "price": "60.00", "cash_in_lieu": "0.00", "effective": "2026-06-02",
        });
        json!({ "id": 2, "reading": reading, "second_reading": reading })
    };
    assert_eq!(
        refusal(&mut g, "propose_booking", &split(0)),
        "`from` must be a positive integer"
    );

    assert_eq!(
        refusal(&mut g, "transactions", &json!({ "limit": -3 })),
        "`limit` must be a non-negative integer"
    );
}

#[test]
fn a_position_with_no_exchange_rate_is_not_worth_zero() {
    let (mut world, _) = fixture::office();
    world.fx.clear();
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let grant = Grant::new("copilot", fixture::BRANDT, &Tool::ALL, 1_000, 1);
    let mut g = Gateway::new(world, grant, Policy::shipped(), &keys);
    // The foundation holds Atlas, priced in dollars, and reports in euros.
    for (tool, args) in [
        ("nav", json!({})),
        ("exposure", json!({})),
        ("breakdown", json!({ "by": "country" })),
    ] {
        assert_eq!(
            refusal(&mut g, tool, &args),
            "there is no exchange rate from USD to EUR on file, so Atlas Robotics Inc. cannot be valued"
        );
    }
}

#[test]
fn dates_in_a_draft_are_held_against_dates_served() {
    let mut g = gateway(&Tool::ALL);
    answer(&mut g, "transactions", &json!({}));
    answer(&mut g, "performance", &json!({}));
    let draft = "Die Dividende vom 16.05.2025 ist gebucht; das Jahr endete am 2025-12-31. \
                 Nächster Termin: 14.03.2026.";
    let checked = answer(&mut g, "verify_claims", &json!({ "text": draft }));
    assert_eq!(
        checked["dates_not_served"],
        json!([{ "text": "14.03.2026", "at": 91 }])
    );
    assert_eq!(checked["unsupported"], json!([]));
}

#[test]
fn a_position_beyond_all_the_money_there_is_gets_a_refusal() {
    let (mut world, _) = fixture::office();
    let price = laicai_core::Money::from_minor(10_i128.pow(25), laicai_core::Currency::EUR);
    assert!(world.instruments.reprice(fixture::RHEINWERK, price));
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, 1_000, 1);
    let mut g = Gateway::new(world, grant, Policy::shipped(), &keys);
    for tool in ["nav", "exposure"] {
        assert_eq!(
            refusal(&mut g, tool, &json!({})),
            "Rheinwerk AG is too large to value"
        );
    }
}

/// Where `needle` stands in the dividend notice, as the citation wants it.
fn cite(needle: &str, confidence: u8) -> Value {
    let from = fixture::NOTICE.find(needle).unwrap();
    json!({ "at": [from, from + needle.len()], "confidence": confidence })
}

#[test]
fn a_reading_is_held_against_the_document_it_came_from() {
    let mut g = gateway(&Tool::ALL);
    let rows = answer(&mut g, "transactions", &json!({ "limit": 50 }));
    // Find the notice by trying each memo: the agent cannot tell them apart.
    let memos: Vec<String> = rows["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["memo"].as_str().map(str::to_owned))
        .collect();
    let reading = json!({
        "kind": "dividend", "currency": "EUR", "isin": "DE000RHW0017", "effective": "2025-05-16",
        "gross": "330.00", "withheld": "87.04",
    });
    let propose = |g: &mut Gateway, id: u64, reading: &Value, document: &str, fields: Value| {
        let args = json!({
            "id": id, "reading": reading, "second_reading": reading,
            "evidence": { "document": document, "fields": fields },
        });
        answer(g, "propose_booking", &args)
    };
    let all = json!({
        "isin": cite("DE000RHW0017", 99), "effective": cite("16.05.2025", 98),
        "gross": cite("330,00 EUR", 97), "withheld": cite("87,04 EUR", 96),
    });
    let notice = memos
        .iter()
        .find(|memo| propose(&mut g, 90, &reading, memo, all.clone())["status"] == "reserved")
        .expect("one memo is the notice")
        .clone();

    // Fully cited and confident: reserved, and still for a person, because
    // a document is untrusted text however well it was read.
    let grounded = propose(&mut g, 91, &reading, &notice, all.clone());
    assert_eq!(grounded["route"], "review");
    assert_eq!(
        grounded["findings"],
        json!([
            "both readings came from the agent that proposed this",
            "untrusted text shaped this proposal"
        ])
    );

    // A digit misread: the reading says 87.40, the notice says 87,04.
    let mut misread = reading.clone();
    misread["withheld"] = json!("87.40");
    let refused = propose(&mut g, 92, &misread, &notice, all.clone());
    assert_eq!(refused["status"], "refused");
    assert_eq!(
        refused["findings"],
        json!(["the document does not say what the reading has for `withheld` at the place cited"])
    );

    // The right figure cited at the wrong place is no better.
    let mut elsewhere = all.clone();
    elsewhere["gross"] = cite("2,20 EUR", 97);
    assert_eq!(
        propose(&mut g, 93, &reading, &notice, elsewhere)["status"],
        "refused"
    );

    // An uncited field and an unsure one are doubts, named for the reviewer.
    let partial = json!({
        "isin": cite("DE000RHW0017", 99), "effective": cite("16.05.2025", 98),
        "gross": cite("330,00", 62),
    });
    let doubtful = propose(&mut g, 94, &reading, &notice, partial);
    assert_eq!(doubtful["status"], "reserved");
    assert_eq!(
        doubtful["findings"],
        json!([
            "both readings came from the agent that proposed this",
            "untrusted text shaped this proposal",
            "whoever read the document was only 62 % sure of `gross`",
            "no place in the document was cited for `withheld`",
        ])
    );

    // Evidence is not a way to read the document a byte at a time.
    let off = json!({ "gross": { "at": [0, 4_000], "confidence": 99 } });
    let args =
        json!({ "id": 95, "reading": reading, "evidence": { "document": notice, "fields": off } });
    assert_eq!(
        refusal(&mut g, "propose_booking", &args),
        "`evidence.fields.gross.at` is not a place in the document"
    );
    let stray = json!({ "amount": cite("330,00", 99) });
    let args = json!({ "id": 96, "reading": reading, "evidence": { "document": notice, "fields": stray } });
    assert!(refusal(&mut g, "propose_booking", &args).contains("does not have"));
}

fn office_with(change: impl FnOnce(&mut laicai_wire::World)) -> Gateway {
    let (mut world, _) = fixture::office();
    change(&mut world);
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, 1_000, 1);
    Gateway::new(world, grant, Policy::shipped(), &keys)
}

#[test]
fn a_very_large_position_still_has_its_share() {
    // Large enough that a careless share overflows, small enough to value.
    let mut g = office_with(|world| {
        let price = laicai_core::Money::from_minor(10_i128.pow(20), laicai_core::Currency::EUR);
        assert!(world.instruments.reprice(fixture::RHEINWERK, price));
    });
    let sector = answer(&mut g, "breakdown", &json!({ "by": "sector" }));
    let shares: Vec<&str> = sector["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["share_percent"].as_str().unwrap())
        .collect();
    assert!(shares.contains(&"100.00"), "{shares:?}");
}

#[test]
fn a_hedge_too_large_to_count_is_refused() {
    let mut g = office_with(|world| {
        world.hedges.get_mut(&ADLER).unwrap()[0].notional =
            laicai_core::Money::from_minor(i128::MAX / 2, laicai_core::Currency::EUR);
    });
    assert_eq!(
        refusal(
            &mut g,
            "breakdown",
            &json!({ "by": "currency", "hedged": true })
        ),
        "a hedge on file is too large to apply"
    );
}

/// Every figure in an answer, as a letter would write it, with where it
/// stands. Dates, handles and numbers that name something are left out.
fn figures_in(data: &Value, at: &str, out: &mut Vec<(String, String)>) {
    const NAMES: [&str; 6] = ["as_of", "custodian", "fund", "at", "reservation", "of"];
    match data {
        Value::Object(fields) => {
            for (key, value) in fields {
                if !NAMES.contains(&key.as_str()) {
                    figures_in(value, &format!("{at}/{key}"), out);
                }
            }
        }
        Value::Array(rows) => {
            for (n, row) in rows.iter().enumerate() {
                figures_in(row, &format!("{at}/{n}"), out);
            }
        }
        Value::String(_) | Value::Number(_) => {
            let text = data
                .as_str()
                .map_or_else(|| data.to_string(), str::to_owned);
            let plain = text.strip_prefix('-').unwrap_or(&text);
            if !plain.is_empty() && plain.chars().all(|c| c.is_ascii_digit() || c == '.') {
                let percent = at.ends_with("_percent");
                out.push((at.to_owned(), text + if percent { " %" } else { "" }));
            }
        }
        _ => {}
    }
}

#[test]
fn every_figure_an_answer_shows_is_one_a_letter_may_quote() {
    let buy = json!({ "isin": "DE000ALP0012", "amount": "30000.00" });
    let statement = json!({
        "custodian": 0,
        "positions": [{ "isin": "DE000RHW0017", "units": "151" }],
        "cash": [{ "currency": "EUR", "amount": "1.00" }],
    });
    let questions = [
        ("nav", json!({ "top": 1 })),
        ("exposure", json!({ "top": 1, "limit_percent": 3 })),
        ("transactions", json!({})),
        ("custody", json!({})),
        ("private_assets", json!({})),
        ("performance", json!({ "values": true })),
        ("check_trade", buy),
        ("overview", json!({})),
        ("reconcile", statement),
        ("breakdown", json!({ "by": "country" })),
        ("breakdown", json!({ "by": "sector" })),
        ("breakdown", json!({ "by": "currency" })),
    ];
    let mut forgotten = Vec::new();
    for (tool, args) in questions {
        // A session of its own, so that no other answer backs the figure.
        let mut g = gateway(&Tool::ALL);
        let mut shown = Vec::new();
        figures_in(&answer(&mut g, tool, &args), tool, &mut shown);
        assert!(!shown.is_empty(), "{tool} showed no figure");
        for (at, text) in shown {
            let checked = answer(&mut g, "verify_claims", &json!({ "text": text }));
            if checked["unsupported"] != json!([]) {
                forgotten.push(format!("{at}: {text}"));
            }
        }
    }
    assert_eq!(forgotten, Vec::<String>::new());
}

#[test]
fn what_is_unmapped_is_shown_however_short_the_list() {
    let mut g = gateway(&Tool::ALL);
    let long = answer(&mut g, "exposure", &json!({}));
    let short = answer(&mut g, "exposure", &json!({ "top": 1 }));
    assert_ne!(long["unmapped"], "0.00");
    assert_eq!(short["unmapped"], long["unmapped"]);
    assert_eq!(short["issuers"].as_array().unwrap().len(), 1);
}

/// The handle of the dividend notice, found the only way an agent can:
/// by asking for each document to be read.
fn notice_handle(g: &mut Gateway) -> String {
    let rows = answer(g, "transactions", &json!({ "limit": 50 }));
    let memos: Vec<String> = rows["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["memo"].as_str().map(str::to_owned))
        .collect();
    let mut notices = memos.into_iter().filter(|memo| {
        let reply = exchange(
            g,
            &(call("read_document", &json!({ "document": memo })) + "\n"),
        );
        reply[0]["result"]["isError"] == false
    });
    let notice = notices.next().expect("one memo is the notice");
    assert_eq!(notices.next(), None, "the injected memo is not a notice");
    notice
}

#[test]
fn a_document_is_read_for_the_agent_and_not_to_it() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    let shape = answer(&mut g, "read_document", &json!({ "document": notice }));
    // What was found and how surely. Not one figure, not one word.
    assert_eq!(
        shape,
        json!({ "kind": "dividend", "fields": [
            { "field": "isin", "confidence": 95 },
            { "field": "effective", "confidence": 95 },
            { "field": "gross", "confidence": 95 },
            { "field": "withheld", "confidence": 95 },
        ]})
    );
    let said = shape.to_string();
    for word in ["330", "87", "Rheinwerk", "DE000RHW0017", "2025"] {
        assert!(!said.contains(word), "{word} left the vault");
    }
    assert_eq!(
        refusal(&mut g, "read_document", &json!({ "document": "memo:2:0" })),
        "unknown source memo:2:0"
    );
}

fn plan(steps: &Value, give_back: &[&str]) -> Value {
    json!({ "steps": steps, "return": give_back })
}

#[test]
fn a_plan_books_a_notice_the_model_never_saw() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    let steps = json!([
        { "name": "notice", "tool": "read_document", "arguments": { "document": notice } },
        { "name": "booking", "tool": "propose_booking", "arguments": {
            "id": 41,
            "reading": { "$from": "notice", "at": "/reading" },
            "evidence": { "$from": "notice", "at": "/evidence" },
        }},
    ]);
    let done = answer(&mut g, "run_plan", &plan(&steps, &["notice", "booking"]));
    assert_eq!(done["ran"], 2);
    // The notice comes back as its shape; the booking as the gate's verdict:
    // reserved, and for a person, because a document shaped it.
    assert_eq!(done["results"][0]["step"], "notice");
    assert_eq!(done["results"][0]["data"]["kind"], "dividend");
    assert_eq!(
        done["results"][1],
        json!({ "step": "booking", "data": {
            "status": "reserved", "route": "review", "reservation": 41, "legs": 2,
            "findings": ["only one reading was given", "untrusted text shaped this proposal"],
        }})
    );
    let said = done.to_string();
    for figure in ["330", "87.04", "87,04"] {
        assert!(!said.contains(figure), "{figure} reached the model");
    }
    // Nor is a figure read off a document a figure served: the agent
    // cannot have it vouched for in prose.
    let draft = json!({ "text": "Die Dividende beträgt 330,00 EUR." });
    assert_eq!(
        answer(&mut g, "verify_claims", &draft)["unsupported"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_plan_that_keeps_its_document_to_itself_is_found_out() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    let read =
        json!({ "name": "notice", "tool": "read_document", "arguments": { "document": notice } });
    let whole = json!({ "$from": "notice", "at": "/reading" });
    let part = |field: &str| json!({ "$from": "notice", "at": format!("/reading/{field}") });
    let parts = json!({
        "kind": "dividend", "currency": "EUR", "effective": "2025-05-16",
        "isin": part("isin"), "gross": part("gross"), "withheld": part("withheld"),
    });
    for (id, reading) in [(41, whole), (42, parts)] {
        let booking = json!({ "name": "booking", "tool": "propose_booking",
            "arguments": { "id": id, "reading": reading } });
        let done = answer(
            &mut g,
            "run_plan",
            &plan(&json!([read, booking]), &["booking"]),
        );
        assert_eq!(done["results"][0]["data"]["status"], "reserved");
        let waiting = g.waiting(ADLER);
        let brief = waiting.iter().find(|w| w["reservation"] == id).unwrap();
        let by = brief["shaped_by"][0].as_str().unwrap();
        assert!(by.starts_with("memo of 2025-05-16, 242.96"), "{by}");
        let ben = laicai_flow::Actor::Human {
            id: "ben".into(),
            cells: vec![ADLER],
        };
        assert!(g.decide(id, &ben, false, true).is_err());
    }
}

#[test]
fn a_plan_whose_arguments_come_to_no_object_is_refused() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    let read =
        json!({ "name": "notice", "tool": "read_document", "arguments": { "document": notice } });
    let nav = json!({ "name": "books", "tool": "nav", "arguments": {} });
    for (step, at) in [
        ("notice", "/reading/isin"),
        ("books", "/positions"),
        ("books", "/nav"),
    ] {
        let booking = json!({ "name": "booking", "tool": "propose_booking",
            "arguments": { "$from": step, "at": at } });
        let steps = json!([read, nav, booking]);
        let refused = g.call(Tool::RunPlan, &plan(&steps, &["booking"]));
        assert_eq!(
            refused.unwrap_err().0,
            "step `booking`: its `arguments` came to no object"
        );
    }
}

#[test]
fn a_plan_that_refers_to_everything_before_it_stays_small() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    let mut steps = vec![
        json!({ "name": "s0", "tool": "read_document", "arguments": { "document": notice } }),
        json!({ "name": "s1", "tool": "nav", "arguments": { "document": "A".repeat(100_000) } }),
    ];
    // Each step takes something from all before it but the sealed one.
    for n in 2..15 {
        let of = |m| json!({ "$from": format!("s{m}"), "at": "/as_of" });
        let all: Vec<Value> = (1..n).map(of).collect();
        steps.push(
            json!({ "name": format!("s{n}"), "tool": "nav", "arguments": { "top": 1, "x": all } }),
        );
    }
    let mut reading = json!({ "kind": "fee", "currency": "EUR", "amount": "10.00" });
    reading["effective"] = json!({ "$from": "s0", "at": "/reading/effective" });
    steps.push(
        json!({ "name": "booking", "tool": "propose_booking", "arguments": {
        "id": { "$from": "s14", "at": "/held" }, "reading": reading } }),
    );
    let began = std::time::Instant::now();
    let done = answer(&mut g, "run_plan", &plan(&json!(steps), &["booking"]));
    assert_eq!(done["results"][0]["data"]["status"], "reserved", "{done}");
    assert!(began.elapsed().as_secs() < 5);
    let by = &g.waiting(ADLER)[0]["shaped_by"];
    assert_eq!(by.as_array().map(Vec::len), Some(1), "{by}");
}

#[test]
fn what_the_gate_has_against_a_sealed_figure_is_not_told_with_the_figure() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    let from = |at: &str| json!({ "$from": "read", "at": format!("/reading/{at}") });
    let mut book = |id: u64, gross: Value, withheld: Value| {
        let steps = json!([
            { "name": "read", "tool": "read_document",
              "arguments": { "document": notice } },
            { "name": "booking", "tool": "propose_booking", "arguments": { "id": id, "reading": {
                "kind": "dividend", "currency": "EUR", "isin": from("isin"),
                "effective": from("effective"), "gross": gross, "withheld": withheld,
            } } },
        ]);
        let told = answer(&mut g, "run_plan", &plan(&steps, &["booking"]));
        told["results"][0]["data"].clone()
    };
    let hidden = "a figure read off the document does not fit; the reason is in the log";
    for (id, status, gross, withheld) in [
        (1, "refused", from("gross"), json!("0.00")),
        (2, "refused", from("withheld"), json!("0.00")),
        (3, "reserved", from("gross"), json!("90.00")),
    ] {
        let told = book(id, gross, withheld);
        assert_eq!(told["status"], status, "{told}");
        let findings = told["findings"].as_array().unwrap();
        assert!(findings.contains(&json!(hidden)), "{told}");
        assert!(
            !told["findings"]
                .to_string()
                .contains(|c: char| c.is_ascii_digit())
        );
    }
    // The reviewer is told all of it.
    let brief = &g.waiting(laicai_core::CellId(1))[0];
    assert!(
        brief["findings"]
            .to_string()
            .contains("statutory 87.04 EUR"),
        "{brief}"
    );
}

#[test]
fn a_sealed_number_does_not_come_back_as_the_name_of_a_booking() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    let steps = json!([
        { "name": "read", "tool": "read_document", "arguments": { "document": notice } },
        { "name": "booking", "tool": "propose_booking", "arguments": {
            "id": { "$from": "read", "at": "/evidence/fields/gross/at/0" },
            "reading": { "$from": "read", "at": "/reading" } } },
    ]);
    assert_eq!(
        refusal(&mut g, "run_plan", &plan(&steps, &["booking"])),
        "step `booking`: a booking's `id` is not read off a document"
    );
}

/// An agent has the hashes of the entries beside its own on its receipt. It
/// knows all of a plan but the figure, and would soon guess that.
#[test]
fn a_sealed_figure_cannot_be_guessed_from_the_hashes_of_the_log() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    for reading in ["/reading", "/reading/gross"] {
        let steps = json!([
            { "name": "read", "tool": "read_document", "arguments": { "document": notice } },
            { "name": "booking", "tool": "propose_booking", "arguments": {
                "id": 1, "reading": { "$from": "read", "at": reading } } },
        ]);
        let _ = g.call(Tool::RunPlan, &plan(&steps, &["booking"]));
    }
    let entries = archive::frames(g.archive()).filter_map(|frame| match frame.unwrap().1 {
        Frame::Entry { key, payload } => Some((key, payload)),
        Frame::Head { .. } => None,
    });
    let mut asked: Option<Question> = None;
    let mut answers = 0;
    for (key, payload) in entries {
        if let Some(question) = asked.take() {
            assert!(question.is(&key));
            answers += usize::from(question.tool == Tool::ProposeBooking);
            let guess = Question {
                salt: None,
                ..question
            };
            assert!(!guess.is(&key));
            continue;
        }
        let event: Value = serde_json::from_slice(payload).unwrap();
        assert_eq!(event["salt"].as_str().map(str::len), Some(32), "{event}");
        asked = Question::logged(payload);
    }
    assert_eq!(answers, 1);
    // Why the second was refused is there for whoever may read the log.
    let log = String::from_utf8_lossy(g.archive()).into_owned();
    assert!(log.contains("proposal 1 is already reserved"));
}

#[test]
fn a_plan_carries_no_more_than_an_agent_could_write_out() {
    let mut g = gateway(&Tool::ALL);
    let ask = |times: usize| {
        plan(
            &json!([
                { "name": "t", "tool": "transactions", "arguments": { "limit": 200 } },
                { "name": "n", "tool": "nav", "arguments": { "x": vec![json!({ "$from": "t" }); times] } },
            ]),
            &[],
        )
    };
    let one = answer(&mut g, "transactions", &json!({ "limit": 200 }));
    let most = (1 << 20) / one.to_string().len();
    assert_eq!(answer(&mut g, "run_plan", &ask(most / 2))["ran"], 2);
    let refused = g.call(Tool::RunPlan, &ask(most * 2)).unwrap_err();
    assert_eq!(
        refused.0,
        "step `n`: the plan carries too much between its steps"
    );
}

#[test]
fn a_plan_says_when_its_document_is_one_source_too_many() {
    let mut g = gateway(&Tool::ALL);
    let rows = answer(&mut g, "transactions", &json!({ "limit": 200 }));
    let of = |list: &str, field: &str| rows[list][0][field].clone();
    let (memo, document) = (of("transactions", "memo"), of("documents", "document"));
    let steps = json!([
        { "name": "read", "tool": "read_document", "arguments": { "document": document } },
        { "name": "booking", "tool": "propose_booking", "arguments": {
            "id": 1, "sources": vec![memo; 16], "reading": { "$from": "read", "at": "/reading" } } },
    ]);
    let refused = g.call(Tool::RunPlan, &plan(&steps, &[])).unwrap_err();
    assert!(refused.0.contains("at most 16 sources"), "{refused:?}");
}

#[test]
fn a_reviewer_is_not_buried_in_names() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    let fee = |id: u64, many: usize| {
        json!({ "id": id, "sources": vec![&notice; many],
            "reading": { "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": "2026-06-02" } })
    };
    let refused = g.call(Tool::ProposeBooking, &fee(1, 17)).unwrap_err();
    assert_eq!(refused.0, "a proposal has at most 16 sources");
    assert_eq!(
        answer(&mut g, "propose_booking", &fee(1, 16))["status"],
        "reserved"
    );
}

#[test]
fn a_plan_passes_figures_between_tools_without_the_model_retyping_them() {
    let mut g = gateway(&Tool::ALL);
    let steps = json!([
        { "name": "books", "tool": "nav", "arguments": {} },
        { "name": "twice", "tool": "calculate", "arguments": {
            "op": "sum",
            "of": [{ "$from": "books", "at": "/nav" }, { "$from": "books", "at": "/nav" }],
        }},
    ]);
    let done = answer(&mut g, "run_plan", &plan(&steps, &["twice"]));
    assert_eq!(done["results"].as_array().unwrap().len(), 1);
    assert_eq!(done["results"][0]["data"]["result"], "817905.92");
}

#[test]
fn a_plan_is_checked_whole_before_any_of_it_runs() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    let before = g.book().clock();
    let nav = json!({ "name": "books", "tool": "nav", "arguments": {} });
    let fee =
        json!({ "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": "2026-06-02" });
    let propose = json!({ "name": "fee", "tool": "propose_booking", "arguments": { "id": 9, "reading": fee } });
    let read =
        json!({ "name": "notice", "tool": "read_document", "arguments": { "document": notice } });
    let leak = json!({ "name": "leak", "tool": "calculate", "arguments": {
        "op": "sum", "of": [{ "$from": "notice", "at": "/reading/gross" }, "1.00"],
    }});
    let cases = [
        (json!([]), "a plan has between 1 and 16 steps"),
        (json!([nav, nav]), "two steps are named `books`"),
        (
            json!([{ "name": "Books", "tool": "nav", "arguments": {} }]),
            "`Books` is not a step name: use a-z, 0-9 and _, starting with a letter",
        ),
        (
            json!([{ "name": "x", "tool": "run_plan", "arguments": {} }]),
            "step `x`: a plan cannot run a plan",
        ),
        (
            json!([{ "name": "x", "tool": "wire_money", "arguments": {} }]),
            "step `x`: no tool named `wire_money`",
        ),
        (
            json!([{ "name": "x", "tool": "nav", "arguments": { "$from": "later", "at": "" } }, nav]),
            "step `x` refers to `later`, which is not an earlier step",
        ),
        (
            json!([propose, nav]),
            "step `fee`: a booking is proposed last, so that a plan cannot be left half done",
        ),
        (
            json!([read, leak]),
            "step `leak`: what was read from a document goes to `propose_booking` and nowhere else",
        ),
        (
            json!([{ "name": "x", "tool": "nav", "arguments": {}, "then": "y" }]),
            "a step has a `name`, a `tool` and `arguments`, and nothing else",
        ),
    ];
    for (steps, why) in cases {
        assert_eq!(refusal(&mut g, "run_plan", &plan(&steps, &[])), why);
    }
    assert_eq!(
        refusal(&mut g, "run_plan", &plan(&json!([nav]), &["nobody"])),
        "`return` names `nobody`, which is not a step"
    );
    // Each of those was refused on paper: no step ran, nothing was
    // reserved and the book never heard of it.
    assert_eq!(g.reserved(), Vec::<u64>::new());
    assert_eq!(g.book().clock(), before);

    // So is a plan with a step the session is not granted.
    let mut narrow = gateway(&[Tool::RunPlan, Tool::Nav]);
    let steps = json!([nav, { "name": "rows", "tool": "transactions", "arguments": {} }]);
    assert_eq!(
        refusal(&mut narrow, "run_plan", &plan(&steps, &[])),
        "step `rows`: this session is not granted `transactions`"
    );
}

#[test]
fn a_typing_error_in_a_plan_with_a_sealed_document_is_in_the_log() {
    let mut g = gateway(&Tool::ALL);
    let notice = notice_handle(&mut g);
    let steps = json!([
        { "name": "read", "tool": "read_document", "arguments": { "document": notice } },
        { "name": "booking", "tool": "propose_booking", "arguments": {
            "id": 1, "reading": { "$from": "read", "at": "/raeding" } } },
    ]);
    let told = g.call(Tool::RunPlan, &plan(&steps, &["booking"]));
    let told = told.unwrap_err().0;
    assert!(told.contains("the reason is in the log"), "{told}");
    let log = String::from_utf8_lossy(g.archive()).into_owned();
    assert!(
        log.contains("`read` returned nothing at `/raeding`"),
        "{log}"
    );
}

#[test]
fn when_another_client_asked_something_cannot_be_worked_out_either() {
    let mut g = gateway(&Tool::ALL);
    g.call(Tool::Nav, &json!({})).unwrap();
    let mut events = 0;
    let frames = archive::frames(g.archive()).map(|frame| frame.unwrap().1);
    let entries = frames.filter_map(|frame| match frame {
        Frame::Entry { key, .. } => Some(key),
        Frame::Head { .. } => None,
    });
    for (index, key) in (0u64..).zip(entries) {
        let parts = [&ADLER.0.to_le_bytes()[..], b"asked", &index.to_le_bytes()];
        assert_ne!(key, laicai_core::Domain::Receipt.hash_parts(&parts));
        events += 1;
    }
    assert_eq!(events, 2);
}
