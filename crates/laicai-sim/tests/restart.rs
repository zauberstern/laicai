//! What survives the process: the review queue, and an office that grows.

use laicai_book::{Book, Command};
use laicai_core::CellId;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_sim::fixture::{self, ADLER};
use laicai_wire::{Gateway, Keys, office};
use serde_json::{Value, json};

const KEYS: Keys = Keys {
    notary: [1; 32],
    pseudonyms: [2; 32],
};

fn copilot() -> Grant {
    Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1)
}

fn ben() -> Actor {
    Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    }
}

fn fee(id: u64, amount: &str) -> Value {
    json!({ "id": id, "reading": {
        "kind": "fee", "amount": amount, "currency": "EUR", "effective": "2026-05-15",
    } })
}

/// A run of the demo office: what it had on disk before, and so far.
struct Run {
    gateway: Gateway,
    archive: Vec<u8>,
    journal: Vec<Command>,
}

impl Run {
    fn start(archive: Vec<u8>, mut journal: Vec<Command>) -> Run {
        let (world, setup) = fixture::office();
        let mut gateway = Gateway::new(world, copilot(), Policy::shipped(), &KEYS);
        gateway.resume_log(&archive).unwrap();
        journal.extend(gateway.resume_book(&setup, &journal).unwrap());
        Run {
            gateway,
            archive,
            journal,
        }
    }

    fn stop(mut self) -> (Vec<u8>, Vec<Command>) {
        self.archive.extend(self.gateway.take_archive());
        self.journal.extend(self.gateway.drain_commands());
        (self.archive, self.journal)
    }

    fn nav(&mut self) -> Value {
        self.gateway.call(Tool::Nav, &json!({})).unwrap()["data"]["nav"].clone()
    }
}

#[test]
fn what_waited_for_a_person_waits_for_them_after_a_restart() {
    let mut first = Run::start(Vec::new(), Vec::new());
    first
        .gateway
        .call(Tool::ProposeBooking, &fee(1, "10.00"))
        .unwrap();
    // The second is shaped by a memo, which its reviewer has to have read.
    let seen = first.gateway.call(Tool::Transactions, &json!({})).unwrap();
    let mut steered = fee(2, "20.00");
    steered["sources"] = json!([seen["data"]["transactions"][0]["memo"]]);
    first.gateway.call(Tool::ProposeBooking, &steered).unwrap();
    let shown = first.gateway.waiting(ADLER);
    assert_eq!(shown.len(), 2);

    let (archive, journal) = first.stop();
    let mut second = Run::start(archive, journal);
    assert_eq!(second.gateway.waiting(ADLER), shown);
    assert_eq!(second.nav(), "408952.96");

    // Everything that held before the restart holds after it: the policy
    // still hears that untrusted text was involved.
    let blind = second.gateway.decide(2, &ben(), false, true);
    assert!(blind.unwrap_err().0.contains("untrusted text"));
    assert_eq!(second.gateway.decide(1, &ben(), true, true), Ok(()));
    assert_eq!(second.nav(), "408942.96");

    // What was decided does not come back, and what was not does.
    let (archive, journal) = second.stop();
    let third = Run::start(archive, journal);
    assert_eq!(third.gateway.waiting(ADLER), shown[1..]);
    assert_eq!(third.gateway.book().check(), Ok(()));
}

#[test]
fn a_handle_from_before_a_restart_never_stands_for_another_text() {
    let listed = |run: &mut Run, limit: u64| {
        let args = json!({ "limit": limit });
        let seen = run.gateway.call(Tool::Transactions, &args).unwrap();
        let of = |list: &str, field: &str| {
            let rows = seen["data"][list].as_array().unwrap().iter();
            let handles = rows.map(|row| row[field].clone());
            handles.filter(Value::is_string).collect::<Vec<_>>()
        };
        let (memos, documents) = (of("transactions", "memo"), of("documents", "document"));
        assert!(!memos.is_empty() && !documents.is_empty());
        [memos, documents].concat()
    };
    let mut first = Run::start(Vec::new(), Vec::new());
    let handles = listed(&mut first, 200);
    let (archive, journal) = first.stop();
    let mut second = Run::start(archive, journal);
    listed(&mut second, 200);
    for (id, memo) in (1..).zip(&handles) {
        let mut fee = fee(id, "10.00");
        fee["sources"] = json!([memo]);
        let refused = second.gateway.call(Tool::ProposeBooking, &fee);
        assert!(refused.unwrap_err().0.contains("unknown source"));
    }
}

#[test]
fn the_log_says_whose_words_it_was_whatever_was_decided() {
    let mut run = Run::start(Vec::new(), Vec::new());
    let args = json!({ "limit": 1 });
    let seen = run.gateway.call(Tool::Transactions, &args).unwrap();
    let mut fee = fee(1, "10.00");
    fee["sources"] = json!([seen["data"]["transactions"][0]["memo"]]);
    run.gateway.call(Tool::ProposeBooking, &fee).unwrap();
    let by = run.gateway.waiting(ADLER)[0]["shaped_by"].clone();
    assert!(run.gateway.decide(1, &ben(), false, true).is_err());
    run.gateway.decide(1, &ben(), false, false).unwrap();
    let (archive, _) = run.stop();
    let entries =
        laicai_seal::archive::frames(&archive).filter_map(|frame| match frame.unwrap().1 {
            laicai_seal::archive::Frame::Entry { payload, .. } => {
                serde_json::from_slice::<Value>(payload).ok()
            }
            laicai_seal::archive::Frame::Head { .. } => None,
        });
    let decided: Vec<Value> = entries.filter(|e| e["event"] == "decision").collect();
    assert_eq!(decided.len(), 2);
    assert!(decided.iter().all(|e| e["shaped_by"] == by), "{decided:?}");
}

#[test]
fn whose_words_shaped_a_proposal_is_said_so_that_a_restart_does_not_change_it() {
    let propose = |run: &mut Run, id, source: &Value| {
        let mut fee = fee(id, &format!("{id}.00"));
        fee["sources"] = json!([source]);
        run.gateway.call(Tool::ProposeBooking, &fee).unwrap();
        let waiting = run.gateway.waiting(ADLER);
        let brief = waiting.into_iter().find(|w| w["reservation"] == id);
        brief.unwrap()["shaped_by"].clone()
    };
    let memos = |run: &mut Run, limit: u64| -> Vec<Value> {
        let seen = run
            .gateway
            .call(Tool::Transactions, &json!({ "limit": limit }));
        let rows = seen.unwrap()["data"]["transactions"].take();
        let memos = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["memo"].clone());
        memos.filter(|memo| !memo.is_null()).collect()
    };
    let mut first = Run::start(Vec::new(), Vec::new());
    // What is listed first gets the first handle.
    memos(&mut first, 1);
    let before = memos(&mut first, 200);
    let last = before.last().unwrap();
    let said = propose(&mut first, 1, last);
    let name = said[0].as_str().unwrap();
    assert!(name.starts_with("memo of 20"), "{name}");
    assert_ne!(said, propose(&mut first, 2, &before[0]));

    // The next run gives the same memo another handle, and the reviewer
    // still hears the same name.
    let (archive, journal) = first.stop();
    let mut second = Run::start(archive, journal);
    let after = memos(&mut second, 200);
    assert_ne!(last, after.last().unwrap());
    assert_eq!(said, propose(&mut second, 3, after.last().unwrap()));

    // What they decide says what it was they vouched for.
    second.gateway.decide(1, &ben(), true, true).unwrap();
    let (archive, _) = second.stop();
    let log = String::from_utf8_lossy(&archive).into_owned();
    let decision = log.find(r#""event":"decision""#).unwrap();
    assert!(log[decision..].contains(name));
}

#[test]
fn what_the_log_cannot_explain_can_only_be_let_go() {
    let mut first = Run::start(Vec::new(), Vec::new());
    first
        .gateway
        .call(Tool::ProposeBooking, &fee(1, "10.00"))
        .unwrap();
    let (archive, journal) = first.stop();

    // The archive is lost, or belongs to a time when the journal held
    // something else under this number.
    let mut other = Run::start(Vec::new(), Vec::new());
    other
        .gateway
        .call(Tool::ProposeBooking, &fee(1, "99.00"))
        .unwrap();
    let (elsewhere, _) = other.stop();
    assert_ne!(archive, elsewhere);
    for archive in [Vec::new(), elsewhere] {
        let mut second = Run::start(archive, journal.clone());
        let waiting = second.gateway.waiting(ADLER);
        assert_eq!(waiting[0]["reservation"], 1);
        assert!(waiting[0].get("proposed_by").is_none());
        // Whose amount it holds nobody knows, so what is left is not said.
        let dear = json!({ "id": 2, "reading": {
            "kind": "purchase", "isin": "DE000RHW0017", "units": "1",
            "amount": "99999999.00", "currency": "EUR", "effective": "2026-05-15" } });
        let told = second.gateway.call(Tool::ProposeBooking, &dear).unwrap();
        let said = "this costs more than the cash kept there";
        assert_eq!(told["data"]["findings"][0], said);
        let posted = second.gateway.decide(1, &ben(), true, true);
        assert!(posted.unwrap_err().0.contains("only be declined"));
        assert_eq!(second.gateway.decide(1, &ben(), true, false), Ok(()));
        assert_eq!(second.gateway.waiting(ADLER), Vec::<Value>::new());
        assert_eq!(second.gateway.book().open_reservations().len(), 0);
    }
}

fn client(cell: u32, cash: &str) -> Value {
    json!({ "cell": cell, "name": format!("Haushalt {cell}"), "base": "EUR", "cash": { "EUR": cash },
            "holdings": [{ "isin": "DE000EXAMPL1", "units": "10", "cost": "1000.00" }] })
}

/// Opens an office of `clients` on `journal` and returns each one's worth.
fn open(clients: &[Value], journal: &mut Vec<Command>) -> Result<Vec<Value>, String> {
    let file = json!({
        "laicai_office": 1, "as_of": "2026-01-02",
        "issuers": [{ "id": 1, "name": "Beispiel AG" }],
        "instruments": [{ "id": 1, "isin": "DE000EXAMPL1", "name": "Beispiel AG",
                          "price": "100.00", "currency": "EUR", "issuer": 1 }],
        "clients": clients,
    });
    let (world, setup) = office::load(&file.to_string()).unwrap();
    let mut worth = Vec::new();
    let mut gateway = Gateway::new(world, copilot(), Policy::shipped(), &KEYS);
    journal.extend(gateway.resume_book(&setup, journal)?);
    let mut replayed = Book::new();
    for command in journal.iter() {
        replayed.execute(command);
    }
    assert_eq!(replayed.digest(), gateway.book().digest());
    for client in clients {
        let cell = CellId(u32::try_from(client["cell"].as_u64().unwrap()).unwrap());
        let grant = Grant::new("copilot", cell, &[Tool::Nav], u64::MAX, 1);
        gateway.switch(laicai_wire::gateway::Session::new(grant));
        worth.push(gateway.call(Tool::Nav, &json!({})).unwrap()["data"]["nav"].clone());
    }
    Ok(worth)
}

#[test]
fn a_client_added_to_the_office_is_opened_in_the_journal_it_has() {
    let mut journal = Vec::new();
    let (one, two, three) = (client(1, "5.00"), client(2, "6.00"), client(3, "7.00"));
    let before = open(&[one.clone(), three.clone()], &mut journal).unwrap();
    assert_eq!(before, ["1005.00", "1007.00"]);

    // Wherever in the file they are added.
    let begun = journal.clone();
    let after = open(&[two.clone(), one.clone(), three.clone()], &mut journal).unwrap();
    assert_eq!(after, ["1006.00", "1005.00", "1007.00"]);
    assert_eq!(journal[..begun.len()], begun);
    let grown = journal.clone();
    open(&[one.clone(), two.clone(), three.clone()], &mut journal).unwrap();
    assert_eq!(journal, grown, "a third start has nothing left to open");

    // A client who opens with another figure, or is gone, is a different
    // office, and nothing is written.
    let changed = [one.clone(), two.clone(), client(3, "8.00")];
    assert!(
        open(&changed, &mut journal)
            .unwrap_err()
            .contains("client 3")
    );
    assert!(
        open(&[one, two], &mut journal)
            .unwrap_err()
            .contains("client 3")
    );
    assert_eq!(journal, grown);
}

#[test]
fn an_opening_a_crash_cut_short_is_finished() {
    let clients = [client(1, "5.00"), client(2, "6.00")];
    let mut whole = Vec::new();
    open(&clients, &mut whole).unwrap();
    for kept in 0..whole.len() {
        let mut journal = whole[..kept].to_vec();
        open(&clients, &mut journal).unwrap();
        assert_eq!(journal, whole, "cut after {kept} commands");
    }
}
