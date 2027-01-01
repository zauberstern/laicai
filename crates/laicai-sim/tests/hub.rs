//! Many agents over one set of books, and the HTTP they arrive by.

use laicai_flow::{Actor, Grant, Issuer, Policy, Revoked, Tool};
use laicai_sim::fixture::{self, ADLER, BRANDT};
use laicai_wire::http::{self, Parsed};
use laicai_wire::hub::{Denied, Hub, Review};
use laicai_wire::metrics::{self, Metrics, Outcome};
use laicai_wire::{Host, Keys, Standing};
use proptest::prelude::*;
use serde_json::{Value, json};

/// A host that keeps what it is given and whose clock the test sets.
#[derive(Default)]
struct Shelf {
    now: u64,
    archive: Vec<u8>,
    /// What was taken back; `Err` when the list cannot be read.
    revoked: Option<Result<Revoked, ()>>,
}

impl Host for Shelf {
    fn mark(&self) -> Option<laicai_book::Mark> {
        None
    }

    fn now(&mut self) -> u64 {
        self.now
    }

    fn standing(&mut self, grant: &Grant) -> Standing {
        match &self.revoked {
            Some(Err(())) => Standing::Unknown,
            Some(Ok(list)) if list.covers(grant) => Standing::Revoked,
            _ => Standing::Good,
        }
    }

    fn persist(&mut self, archive: &[u8], _: &[laicai_book::Command]) -> std::io::Result<()> {
        self.archive.extend_from_slice(archive);
        Ok(())
    }
}

fn hub() -> (Hub, Issuer) {
    let issuer = Issuer::from_seed(&[7; 32]);
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let (world, _) = fixture::office();
    (
        Hub::new(world, Policy::shipped(), &keys, issuer.public()),
        issuer,
    )
}

fn call(name: &str, arguments: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } })
}

/// The data of a tool call's answer, or the refusal's words.
fn ask(
    hub: &mut Hub,
    shelf: &mut Shelf,
    token: &str,
    name: &str,
    arguments: &Value,
) -> Result<Value, String> {
    let reply = hub
        .handle(token, &call(name, arguments), shelf)
        .unwrap()
        .unwrap()
        .unwrap();
    if reply["result"]["isError"] == true {
        Err(reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned())
    } else {
        Ok(reply["result"]["structuredContent"]["data"].clone())
    }
}

#[test]
fn two_agents_share_the_books_and_nothing_else() {
    let (mut hub, issuer) = hub();
    let mut shelf = Shelf::default();
    let adler = issuer.issue(&Grant::new("copilot", ADLER, &Tool::ALL, 1_000, 1));
    let brandt = issuer.issue(&Grant::new("analyst", BRANDT, &Tool::ALL, 1_000, 2));

    // Each sees its own client's book.
    let adler_nav = ask(&mut hub, &mut shelf, &adler, "nav", &json!({})).unwrap()["nav"].clone();
    let brandt_nav = ask(&mut hub, &mut shelf, &brandt, "nav", &json!({})).unwrap()["nav"].clone();
    assert_eq!(adler_nav, "408952.96");
    assert_ne!(adler_nav, brandt_nav);
    assert_eq!(hub.sessions(), 2);

    // What one was told does not vouch for the other's prose.
    let draft = json!({ "text": format!("NAV {} EUR", adler_nav.as_str().unwrap()) });
    let own = ask(&mut hub, &mut shelf, &adler, "verify_claims", &draft).unwrap();
    let other = ask(&mut hub, &mut shelf, &brandt, "verify_claims", &draft).unwrap();
    assert_eq!(own["unsupported"], json!([]));
    assert_eq!(other["unsupported"].as_array().unwrap().len(), 1);

    // Both may call their first proposal number one.
    let fee =
        json!({ "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": "2026-06-02" });
    let proposal = json!({ "id": 1, "reading": fee, "second_reading": fee });
    for token in [&adler, &brandt] {
        let reserved = ask(&mut hub, &mut shelf, token, "propose_booking", &proposal).unwrap();
        assert_eq!(reserved["status"], "reserved", "{reserved}");
    }
    // A person posts Adler's; Brandt's still waits.
    let ben = Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    };
    ask(&mut hub, &mut shelf, &adler, "nav", &json!({})).unwrap();
    assert_eq!(hub.gateway().decide(1, &ben, true, true), Ok(()));
    assert_eq!(hub.gateway().reserved(), Vec::<u64>::new());
    ask(&mut hub, &mut shelf, &brandt, "nav", &json!({})).unwrap();
    assert_eq!(hub.gateway().reserved().len(), 1);
    assert_eq!(hub.gateway().book().check(), Ok(()));

    // One log for everyone, already with the host, and it audits: eight
    // answers, the question behind each, the two proposals that wait for a
    // person, and Ben's decision.
    let notary = hub.gateway().notary();
    let audit = laicai_seal::archive::audit(&shelf.archive, &notary).unwrap();
    assert_eq!(audit.entries, 19);
}

#[test]
fn a_token_is_checked_once_and_expires_for_everyone() {
    let (mut hub, issuer) = hub();
    let mut shelf = Shelf {
        now: 500,
        ..Shelf::default()
    };
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });
    let stranger = Issuer::from_seed(&[8; 32]).issue(&Grant::new("x", ADLER, &Tool::ALL, 1_000, 1));
    assert_eq!(
        hub.handle(&stranger, &ping, &mut shelf).unwrap(),
        Err(Denied::BadToken)
    );
    assert_eq!(
        hub.handle("lcap1.zz.zz", &ping, &mut shelf).unwrap(),
        Err(Denied::BadToken)
    );
    assert_eq!(hub.sessions(), 0);

    let token = issuer.issue(&Grant::new("copilot", ADLER, &Tool::ALL, 1_000, 1));
    assert!(ask(&mut hub, &mut shelf, &token, "nav", &json!({})).is_ok());
    shelf.now = 1_001;
    // The door says so, which is how a client learns to get another; the
    // log says what was tried.
    assert_eq!(
        hub.handle(&token, &call("nav", &json!({})), &mut shelf)
            .unwrap(),
        Err(Denied::BadToken)
    );
    let said = String::from_utf8_lossy(&shelf.archive);
    assert!(said.contains("this session's capability has expired"));
    // And a session that was never opened cannot be opened late.
    let late = issuer.issue(&Grant::new("late", BRANDT, &Tool::ALL, 1_000, 3));
    assert_eq!(
        hub.handle(&late, &ping, &mut shelf).unwrap(),
        Err(Denied::BadToken)
    );
}

#[test]
fn a_capability_taken_back_ends_the_session_it_is_used_in() {
    let (mut hub, issuer) = hub();
    let mut shelf = Shelf::default();
    let grant = |name: &str, nonce| Grant::new(name, ADLER, &Tool::ALL, 1_000, nonce);
    let (stolen, kept) = (issuer.issue(&grant("a", 1)), issuer.issue(&grant("a", 2)));
    let ben = Grant::reviewer("ben", ADLER, 1_000, 3);
    let bens = issuer.issue(&ben);
    let nav = call("nav", &json!({}));
    for token in [&stolen, &kept] {
        assert!(hub.handle(token, &nav, &mut shelf).unwrap().is_ok());
    }
    assert!(hub.handle(&stolen, &nav, &mut shelf).unwrap().is_ok());

    // Mid-session, and for that token alone, however it is spelled.
    let taken_back = |text: &str| Some(Ok(Revoked::parse(text).unwrap()));
    shelf.revoked = taken_back(&format!("token {}", grant("a", 1).id()));
    let shouted = format!("lcap1.{}", stolen["lcap1.".len()..].to_uppercase());
    let before = shelf.archive.len();
    for token in [&stolen, &shouted] {
        assert_eq!(
            hub.handle(token, &nav, &mut shelf).unwrap(),
            Err(Denied::BadToken)
        );
    }
    let said = String::from_utf8_lossy(&shelf.archive[before..]).into_owned();
    assert_eq!(said.matches("capability was revoked").count(), 2);
    assert!(hub.handle(&kept, &nav, &mut shelf).unwrap().is_ok());

    // A person's works the same way, and what they tried is on the record.
    assert!(
        hub.review(&bens, Review::Waiting, &mut shelf)
            .unwrap()
            .is_ok()
    );
    shelf.revoked = taken_back("holder ben");
    let before = shelf.archive.len();
    let refused = hub.review(&bens, Review::Waiting, &mut shelf).unwrap();
    assert_eq!(refused, Err(Denied::BadToken));
    let said = String::from_utf8_lossy(&shelf.archive[before..]).into_owned();
    assert!(said.contains(r#""agent":"ben""#) && said.contains("capability was revoked"));

    // With the list unreadable nobody is let in, and everybody is again
    // once it can be read.
    shelf.revoked = Some(Err(()));
    for token in [&stolen, &kept] {
        assert_eq!(
            hub.handle(token, &nav, &mut shelf).unwrap(),
            Err(Denied::Unsure)
        );
    }
    assert_eq!(
        hub.review(&bens, Review::Waiting, &mut shelf).unwrap(),
        Err(Denied::Unsure)
    );
    shelf.revoked = None;
    assert!(hub.handle(&stolen, &nav, &mut shelf).unwrap().is_ok());

    let notary = hub.gateway().notary();
    laicai_seal::archive::audit(&shelf.archive, &notary).unwrap();
}

fn whole(bytes: &[u8]) -> (http::Request<'_>, usize) {
    match http::parse(bytes) {
        Parsed::Whole(request, used) => (request, used),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_request_is_read_whole_or_not_at_all() {
    let post = b"POST /mcp HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer lcap1.aa.bb\r\nContent-Length: 4\r\n\r\n{}\n\nGET /next";
    let (request, used) = whole(post);
    assert_eq!((request.method, request.path), ("POST", "/mcp"));
    assert_eq!(request.bearer, Some("lcap1.aa.bb"));
    assert_eq!(request.body, b"{}\n\n");
    assert_eq!(&post[used..], b"GET /next");
    assert!(!request.close && !request.from_a_browser);

    // Every prefix of a request is a request not yet finished, and once the
    // head is there it says whose it is.
    let head = used - request.body.len();
    for cut in 0..used {
        match http::parse(&post[..cut]) {
            Parsed::Partial => assert!(cut < head, "{cut}"),
            Parsed::Headed(early) => {
                assert!(cut >= head, "{cut}");
                assert_eq!(
                    early,
                    http::Request {
                        body: b"",
                        ..request
                    }
                );
            }
            other => panic!("{cut}: {other:?}"),
        }
    }
    let (get, _) =
        whole(b"GET /healthz HTTP/1.1\r\nconnection: close\r\norigin: http://evil.example\r\n\r\n");
    assert!(get.close && get.from_a_browser && get.body.is_empty() && get.bearer.is_none());
}

#[test]
fn what_two_parsers_could_read_two_ways_is_refused() {
    let status = |head: &str| match http::parse(format!("{head}\r\n\r\n").as_bytes()) {
        Parsed::Bad(status) => status,
        other => panic!("{head}: {other:?}"),
    };
    assert_eq!(
        status("POST /mcp HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 1"),
        400
    );
    assert_eq!(status("POST /mcp HTTP/1.1\r\nContent-Length: +1"), 400);
    assert_eq!(status("POST /mcp HTTP/1.1\r\nContent-Length : 1"), 400);
    assert_eq!(
        status("POST /mcp HTTP/1.1\r\nTransfer-Encoding: chunked"),
        501
    );
    assert_eq!(
        status("POST /mcp HTTP/1.1\r\nAuthorization: Bearer a\r\nAuthorization: Bearer b"),
        400
    );
    assert_eq!(
        status("POST /mcp HTTP/1.1\r\nAuthorization: Basic dTpw"),
        400
    );
    assert_eq!(status("POST /mcp HTTP/1.1\r\n folded: x"), 400);
    assert_eq!(status("POST /mcp HTTP/1.0"), 400);
    assert_eq!(status("POST mcp HTTP/1.1"), 400);
    assert_eq!(status("POST /mcp  HTTP/1.1"), 400);
    assert_eq!(
        status(&format!(
            "POST /mcp HTTP/1.1\r\nContent-Length: {}",
            http::MAX_BODY + 1
        )),
        413
    );
    assert_eq!(
        http::parse(&vec![b'a'; http::MAX_HEAD + 1]),
        Parsed::Bad(431)
    );
    assert_eq!(
        status(&format!(
            "GET / HTTP/1.1\r\nx: {}",
            "a".repeat(http::MAX_HEAD)
        )),
        431
    );
}

#[test]
fn a_response_says_how_long_it_is() {
    let mut out = Vec::new();
    http::respond(&mut out, 401, "text/plain", b"no token\n", true);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "HTTP/1.1 401 Unauthorized\r\ncontent-type: text/plain\r\ncontent-length: 9\r\n\
         www-authenticate: Bearer\r\nconnection: close\r\n\r\nno token\n"
    );
}

#[test]
fn metrics_count_by_tool_and_outcome_and_clients_cannot_mint_labels() {
    let mut m = Metrics::default();
    let nav = call("nav", &json!({}));
    assert_eq!(metrics::what(&nav), "nav");
    assert_eq!(metrics::what(&call("rm -rf", &json!({}))), "other");
    assert_eq!(
        metrics::what(&json!({ "method": "tools/list" })),
        "tools/list"
    );
    assert_eq!(metrics::what(&json!({ "method": "x\"} 1\nevil" })), "other");
    assert_eq!(Outcome::of(Some(&json!({ "error": {} }))), Outcome::Error);
    assert_eq!(
        Outcome::of(Some(&json!({ "result": { "isError": true } }))),
        Outcome::Refused
    );
    assert_eq!(Outcome::of(None), Outcome::Answered);

    m.observe("nav", Outcome::Answered, 40, 20);
    m.observe("nav", Outcome::Answered, 25, 0);
    m.observe("nav", Outcome::Refused, 2_000_000, 300);
    m.turned_away();
    assert_eq!(m.total(), 3);
    let text = m.render(2);
    for line in [
        "laicai_requests_total{what=\"nav\",outcome=\"answered\"} 2",
        "laicai_requests_total{what=\"nav\",outcome=\"refused\"} 1",
        "laicai_request_seconds_bucket{le=\"0.000025\"} 1",
        "laicai_request_seconds_bucket{le=\"0.00005\"} 2",
        "laicai_request_seconds_bucket{le=\"0.25\"} 2",
        "laicai_request_seconds_bucket{le=\"+Inf\"} 3",
        "laicai_request_seconds_sum 2.000065",
        "laicai_request_seconds_count 3",
        "laicai_wait_seconds_bucket{le=\"0.000025\"} 2",
        "laicai_wait_seconds_sum 0.000320",
        "laicai_wait_seconds_count 3",
        "laicai_requests_total{what=\"unread\",outcome=\"denied\"} 1",
        "laicai_sessions 2",
    ] {
        assert!(
            text.lines().any(|l| l == line),
            "missing `{line}` in\n{text}"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn no_bytes_make_the_parser_panic_or_overread(bytes in proptest::collection::vec(any::<u8>(), 0..600)) {
        if let Parsed::Whole(request, used) = http::parse(&bytes) {
            prop_assert!(used <= bytes.len());
            prop_assert!(request.body.len() <= used);
        }
    }

    #[test]
    fn requests_shaped_like_requests_do_not_either(
        method in "[A-Z]{0,7}", path in "[ -~]{0,20}", name in "[ -~]{0,20}", value in "[ -~]{0,30}", length in "[ -~]{0,6}", body in "[ -~]{0,20}",
    ) {
        let text = format!("{method} {path} HTTP/1.1\r\n{name}: {value}\r\ncontent-length: {length}\r\n\r\n{body}");
        if let Parsed::Whole(request, used) = http::parse(text.as_bytes()) {
            prop_assert!(used <= text.len());
            prop_assert_eq!(request.body.len(), length.trim().parse::<usize>().unwrap());
        }
    }
}

#[test]
fn a_person_decides_at_their_own_door_and_it_goes_on_the_record() {
    let (mut hub, issuer) = hub();
    let mut shelf = Shelf::default();
    let copilot = issuer.issue(&Grant::new("copilot", ADLER, &Tool::ALL, 1_000, 1));
    let ben = issuer.issue(&Grant::reviewer("ben", ADLER, 1_000, 2));
    let carla = issuer.issue(&Grant::reviewer("carla", BRANDT, 1_000, 3));

    let fee =
        json!({ "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": "2026-06-02" });
    let mut other = fee.clone();
    other["amount"] = json!("11.00");
    for (id, fee) in [(1, &fee), (2, &other)] {
        let proposal = json!({ "id": id, "reading": fee, "second_reading": fee });
        let reserved = ask(&mut hub, &mut shelf, &copilot, "propose_booking", &proposal).unwrap();
        assert_eq!(reserved["status"], "reserved");
    }
    let before = ask(&mut hub, &mut shelf, &copilot, "nav", &json!({})).unwrap()["nav"].clone();
    let approve = |reservation| Review::Decide {
        reservation,
        post: true,
        reviewed: true,
    };

    // The agent's own token decides nothing, and a person's opens no tool.
    assert_eq!(
        hub.review(&copilot, approve(1), &mut shelf).unwrap(),
        Err(Denied::NotAReviewer)
    );
    assert_eq!(
        hub.handle(&ben, &call("nav", &json!({})), &mut shelf)
            .unwrap(),
        Err(Denied::BadToken)
    );
    assert_eq!(
        hub.review("lcap1.00.00", Review::Waiting, &mut shelf)
            .unwrap(),
        Err(Denied::BadToken)
    );

    // Carla serves another client: she sees none of this and can post none.
    let hers = hub
        .review(&carla, Review::Waiting, &mut shelf)
        .unwrap()
        .unwrap();
    assert_eq!(hers, json!({ "waiting": [] }));
    let not_hers = hub.review(&carla, approve(1), &mut shelf).unwrap().unwrap();
    assert_eq!(
        not_hers,
        json!({ "status": "refused", "reason": "no reservation 1" })
    );

    // Ben sees what was proposed, by whom, and why it came to him.
    let waiting = hub
        .review(&ben, Review::Waiting, &mut shelf)
        .unwrap()
        .unwrap();
    assert_eq!(
        waiting["waiting"][0],
        json!({
            "reservation": 1, "proposed_by": "copilot", "route": "review",
            "findings": ["both readings came from the agent that proposed this"],
            "legs": 1, "reading": fee, "shaped_by_untrusted_text": false,
        })
    );
    assert_eq!(waiting["waiting"].as_array().unwrap().len(), 2);

    // He posts one and declines the other. The fee has left the cash.
    let posted = hub.review(&ben, approve(1), &mut shelf).unwrap().unwrap();
    assert_eq!(posted, json!({ "status": "posted" }));
    let decline = Review::Decide {
        reservation: 2,
        post: false,
        reviewed: false,
    };
    let declined = hub.review(&ben, decline, &mut shelf).unwrap().unwrap();
    assert_eq!(declined, json!({ "status": "declined" }));
    let again = hub.review(&ben, approve(1), &mut shelf).unwrap().unwrap();
    assert_eq!(again["status"], "refused");
    let after = ask(&mut hub, &mut shelf, &copilot, "nav", &json!({})).unwrap()["nav"].clone();
    assert_eq!((before, after), (json!("408952.96"), json!("408942.96")));
    assert_eq!(hub.gateway().book().check(), Ok(()));

    // All of it is in the signed record, with his name on it, and the
    // record still audits.
    let record = String::from_utf8_lossy(&shelf.archive).into_owned();
    for said in [
        r#""by":"ben","cell":1,"decision":"posted""#,
        r#""by":"ben","cell":1,"decision":"declined""#,
        r#""by":"carla","cell":2,"decision":"denied""#,
    ] {
        assert!(record.contains(said), "{said}");
    }
    let notary = hub.gateway().notary();
    assert!(laicai_seal::archive::audit(&shelf.archive, &notary).is_ok());

    // A reviewer's token lapses like any other.
    shelf.now = 1_001;
    assert_eq!(
        hub.review(&ben, Review::Waiting, &mut shelf).unwrap(),
        Err(Denied::BadToken)
    );
}
