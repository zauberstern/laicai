//! What an auditor is told, about packs that hold and packs that do not.
//! Every person, bank and security here is invented.

use laicai_core::hex;
use laicai_proof::{Pack, Refused, Signed, Trust, recheck};
use serde_json::{Value, json};

const FAMILY: [u8; 32] = [1; 32];
const FALKENRIED: [u8; 32] = [2; 32];
const LIMMAT: [u8; 32] = [3; 32];
const PRICES: [u8; 32] = [4; 32];
const RATES: [u8; 32] = [5; 32];

const REGISTER: usize = 0;
const AT_FALKENRIED: usize = 1;
const AT_LIMMAT: usize = 2;
const PRICED: usize = 3;
const RATED: usize = 4;

/// The documents before anyone signs them, each with its signer.
fn documents() -> Vec<(Value, [u8; 32])> {
    vec![
        (
            json!({"kind": "register", "client": "Familie Sommerfeld", "as_of": "2025-01-02",
                "accounts": [
                    {"keeper": "Bankhaus Falkenried", "account": "F-1"},
                    {"keeper": "Limmat Kontor", "account": "L-9"}]}),
            FAMILY,
        ),
        (
            json!({"kind": "statement", "keeper": "Bankhaus Falkenried", "account": "F-1",
                "as_of": "2025-01-02", "cash": {"EUR": "100.00"},
                "positions": [{"isin": "DE000RHW0017", "units": "1.5"}]}),
            FALKENRIED,
        ),
        (
            json!({"kind": "statement", "keeper": "Limmat Kontor", "account": "L-9",
                "as_of": "2025-01-02", "cash": {"USD": "50.00"},
                "positions": [
                    {"isin": "DE000RHW0017", "units": "0.25"},
                    {"isin": "US00ATLAS005", "units": "3"}]}),
            LIMMAT,
        ),
        (
            json!({"kind": "prices", "as_of": "2025-01-02", "prices": [
                {"isin": "DE000RHW0017", "price": "120.02", "currency": "EUR"},
                {"isin": "US00ATLAS005", "price": "210.00", "currency": "USD"}]}),
            PRICES,
        ),
        (
            json!({"kind": "rates", "as_of": "2025-01-02",
                "rates": [{"from": "USD", "to": "EUR", "rate": "0.92"}]}),
            RATES,
        ),
    ]
}

/// 1.75 at 120.02 is 210.035, which rounds half to even to 210.04;
/// 630.00 USD is 579.60; cash is 100.00 and 46.00.
fn claim() -> Value {
    json!({"client": "Familie Sommerfeld", "as_of": "2025-01-02", "currency": "EUR",
        "nav": "935.64", "cash": "146.00", "positions": [
            {"isin": "DE000RHW0017", "value": "210.04"},
            {"isin": "US00ATLAS005", "value": "579.60"}]})
}

fn trust() -> Trust {
    let key = |seed| hex::encode(&Signed::new(json!({}), seed).unwrap().key);
    Trust::from_json(&json!({"laicai_trust": 1, "keys": [
        {"key": key(&FAMILY), "name": "Familie Sommerfeld", "signs": "register"},
        {"key": key(&FALKENRIED), "name": "Bankhaus Falkenried", "signs": "statement"},
        {"key": key(&LIMMAT), "name": "Limmat Kontor", "signs": "statement"},
        {"key": key(&PRICES), "name": "Kursblatt Nord", "signs": "prices"},
        {"key": key(&RATES), "name": "Kursblatt Nord", "signs": "rates"}]}))
    .unwrap()
}

/// Signs `documents` as they now are, by whoever is named beside each.
fn pack(claim: Value, documents: Vec<(Value, [u8; 32])>) -> Pack {
    let documents = documents
        .into_iter()
        .map(|(document, seed)| Signed::new(document, &seed).unwrap())
        .collect();
    Pack { claim, documents }
}

fn refusal(claim: Value, documents: Vec<(Value, [u8; 32])>) -> Refused {
    recheck(&pack(claim, documents), &trust()).unwrap_err()
}

#[test]
fn a_true_claim_is_confirmed_with_the_names_it_rests_on() {
    let found = recheck(&pack(claim(), documents()), &trust()).unwrap();
    assert_eq!(found.nav.to_string(), "935.64 EUR");
    assert_eq!(found.cash.to_string(), "146.00 EUR");
    assert_eq!(found.positions[0].units.to_string(), "1.750000");
    let sources: Vec<_> = found
        .sources
        .iter()
        .map(|(k, n)| format!("{k}: {n}"))
        .collect();
    assert_eq!(
        sources,
        [
            "prices: Kursblatt Nord",
            "rates: Kursblatt Nord",
            "register: Familie Sommerfeld",
            "statement: Bankhaus Falkenried",
            "statement: Limmat Kontor"
        ]
    );
}

#[test]
fn the_order_of_the_documents_does_not_matter() {
    let mut shuffled = documents();
    shuffled.reverse();
    assert!(recheck(&pack(claim(), shuffled), &trust()).is_ok());
}

#[test]
fn a_claim_off_by_a_cent_is_shown_beside_the_right_figure() {
    let mut wrong = claim();
    wrong["nav"] = json!("935.65");
    wrong["positions"][1]["value"] = json!("579.61");
    let refused = refusal(wrong, documents());
    let Refused::Differs(all) = &refused else {
        panic!("{refused:?}")
    };
    assert_eq!(all.len(), 2);
    let said = refused.to_string();
    assert!(
        said.contains("nav: claimed 935.65 EUR, recomputed 935.64 EUR"),
        "{said}"
    );
    assert!(said.contains("US00ATLAS005: claimed 579.61 EUR"), "{said}");
}

#[test]
fn a_position_claimed_or_left_out_is_a_difference() {
    let mut fewer = claim();
    fewer["positions"].as_array_mut().unwrap().pop();
    assert!(
        refusal(fewer, documents())
            .to_string()
            .contains("US00ATLAS005: claimed nothing")
    );
    let mut more = claim();
    more["positions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"isin": "DE000GHOST01", "value": "1.00"}));
    assert!(
        refusal(more, documents())
            .to_string()
            .contains("recomputed nothing")
    );
}

#[test]
fn a_claim_full_of_inventions_does_not_scroll_the_refusal_away() {
    let mut many = claim();
    let invented = (0..500).map(|i| json!({"isin": format!("X{i}"), "value": "1.00"}));
    many["positions"].as_array_mut().unwrap().extend(invented);
    let said = refusal(many, documents()).to_string();
    assert_eq!(said.lines().count(), 22, "{said}");
    assert!(said.ends_with("and 480 more"), "{said}");
}

#[test]
fn a_bank_left_out_is_missed_even_when_the_claim_agrees_with_the_rest() {
    let mut without = documents();
    without.remove(AT_LIMMAT);
    let mut smaller = claim();
    // What the remaining documents come to: 1.5 at 120.02, and the cash.
    smaller["nav"] = json!("280.03");
    smaller["cash"] = json!("100.00");
    smaller["positions"] = json!([{"isin": "DE000RHW0017", "value": "180.03"}]);
    let refused = refusal(smaller, without);
    assert!(
        matches!(refused, Refused::MissingStatement(_)),
        "{refused:?}"
    );
    assert!(refused.to_string().contains("L-9 at Limmat Kontor"));
}

#[test]
fn a_statement_nobody_registered_or_given_twice_is_refused() {
    let mut twice = documents();
    twice.push(twice[AT_LIMMAT].clone());
    assert!(matches!(
        refusal(claim(), twice),
        Refused::StrayStatement(_)
    ));
    let mut stray = documents();
    let mut other = stray[AT_LIMMAT].clone();
    other.0["account"] = json!("L-10");
    stray.push(other);
    assert!(matches!(
        refusal(claim(), stray),
        Refused::StrayStatement(_)
    ));
}

#[test]
fn without_one_register_of_this_client_nothing_is_confirmed() {
    let mut none = documents();
    none.remove(REGISTER);
    assert!(matches!(refusal(claim(), none), Refused::Register(_)));
    let mut two = documents();
    two.push(two[REGISTER].clone());
    assert!(matches!(refusal(claim(), two), Refused::Register(_)));
    let mut another = claim();
    another["client"] = json!("Familie Adler");
    assert!(matches!(
        refusal(another, documents()),
        Refused::Register(_)
    ));
}

#[test]
fn a_document_altered_after_signing_is_refused() {
    let mut altered = pack(claim(), documents());
    altered.documents[AT_FALKENRIED].document["cash"]["EUR"] = json!("100.01");
    assert!(matches!(
        recheck(&altered, &trust()),
        Err(Refused::BadSignature(_))
    ));
}

#[test]
fn a_good_signature_by_the_wrong_party_is_refused() {
    // The client signs as the bank, one bank as another, and the bank
    // sets the prices: every signature is good and none is accepted.
    for (document, signer) in [
        (AT_LIMMAT, FAMILY),
        (AT_LIMMAT, FALKENRIED),
        (PRICED, FALKENRIED),
        (REGISTER, [9; 32]),
    ] {
        let mut signed_wrong = documents();
        signed_wrong[document].1 = signer;
        let refused = refusal(claim(), signed_wrong);
        assert!(matches!(refused, Refused::NotTrusted(_)), "{refused:?}");
    }
}

#[test]
fn a_document_for_another_day_is_refused() {
    for at in [REGISTER, AT_FALKENRIED, PRICED, RATED] {
        let mut stale = documents();
        stale[at].0["as_of"] = json!("2025-01-01");
        assert!(matches!(refusal(claim(), stale), Refused::WrongDay(_)));
    }
}

#[test]
fn a_holding_without_a_price_or_a_rate_is_never_left_out() {
    let mut unpriced = documents();
    unpriced[PRICED].0["prices"].as_array_mut().unwrap().pop();
    assert!(
        refusal(claim(), unpriced)
            .to_string()
            .contains("nobody priced US00ATLAS005")
    );
    let mut unrated = documents();
    unrated.remove(RATED);
    assert!(
        refusal(claim(), unrated)
            .to_string()
            .contains("rate from USD to EUR")
    );
    let mut twice = documents();
    let again = twice[PRICED].clone();
    twice.push(again);
    assert!(refusal(claim(), twice).to_string().contains("priced twice"));
}

#[test]
fn a_rate_given_twice_is_refused_even_when_both_agree() {
    let mut twice = documents();
    let again = twice[RATED].clone();
    twice.push(again);
    let said = refusal(claim(), twice).to_string();
    assert!(
        said.contains("rate from USD to EUR is given twice"),
        "{said}"
    );
}

#[test]
fn what_is_not_there_needs_no_price_and_no_rate() {
    let mut empty = documents();
    empty[AT_LIMMAT].0["cash"]["CHF"] = json!("0.00");
    empty[AT_LIMMAT].0["positions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"isin": "DE000SOLD001", "units": "0"}));
    assert!(recheck(&pack(claim(), empty), &trust()).is_ok());
}

#[test]
fn a_negative_price_is_refused() {
    let mut negative = documents();
    negative[PRICED].0["prices"][0]["price"] = json!("-120.02");
    assert!(matches!(refusal(claim(), negative), Refused::Unreadable(_)));
}

#[test]
fn what_a_signer_said_and_nobody_would_read_is_refused() {
    let mut noted = documents();
    noted[AT_LIMMAT].0["note"] = json!("figures provisional");
    assert!(refusal(claim(), noted).to_string().contains("`note`"));
    let mut short = documents();
    short[AT_LIMMAT].0["positions"][0]["units"] = json!("-1");
    assert!(matches!(refusal(claim(), short), Refused::Unreadable(_)));
    let mut number = documents();
    number[AT_LIMMAT].0["cash"]["USD"] = json!(50);
    assert!(matches!(refusal(claim(), number), Refused::Unreadable(_)));
}

#[test]
fn amounts_beyond_reckoning_are_refused_and_not_wrapped() {
    let mut vast = documents();
    vast[AT_LIMMAT].0["positions"][0]["units"] = json!("9".repeat(32));
    assert_eq!(refusal(claim(), vast), Refused::TooLarge);
}

#[test]
fn a_pack_survives_being_written_down() {
    let pack = pack(claim(), documents());
    assert_eq!(Pack::from_json(&pack.to_json()), Ok(pack));
}
