//! The gate, one accounting rule at a time.

#![allow(
    clippy::inconsistent_digit_grouping,
    reason = "dates read best as yyyy_mm_dd"
)]

use std::collections::BTreeMap;

use laicai_book::{Account, Book, Command, Ledger, Transfer, code};
use laicai_core::{CellId, Currency, CustodianId, InstrumentId, Money, Ppb, TransferId, Units};
use laicai_flow::{Actor, Influence, Policy};
use laicai_gate::{
    Config, Event, Finding, Proposal, Refused, Route, Second, Security, approve, chart, check,
    split,
};
use proptest::prelude::*;

const ADLER: CellId = CellId(1);
const SAP: InstrumentId = InstrumentId(7);
const EUR: Currency = Currency::EUR;
const PAY_DATE: u32 = 2026_05_15;

fn eur(minor: i128) -> Money {
    Money::from_minor(minor, EUR)
}

fn securities() -> BTreeMap<InstrumentId, Security> {
    // German withholding: 25 % Kapitalertragsteuer plus 5.5 % Solidaritätszuschlag on it.
    BTreeMap::from([(
        SAP,
        Security {
            currency: EUR,
            withholding: Ppb(263_750_000),
        },
    )])
}

/// The Adlers hold 150 SAP shares bought for 18 000 EUR.
fn book() -> Book {
    let mut b = Book::new();
    let r = b.execute(&Command::CreateAccounts {
        now: 1,
        accounts: chart::open(ADLER, EUR, &[SAP]),
    });
    assert_eq!(r.account_errors, []);
    let money = Ledger::currency(EUR);
    let shares = Ledger::instrument(SAP);
    let capital = chart::account(ADLER, money, code::CAPITAL, 0);
    let outside = chart::account(ADLER, shares, code::EXTERNAL, 0);
    let r = b.execute(&Command::CreateTransfers {
        now: 50,
        transfers: vec![
            Transfer::new(
                TransferId(1),
                capital,
                chart::cash(ADLER, EUR),
                2_000_000,
                money,
                2026_01_02,
            ),
            Transfer::new(
                TransferId(2),
                chart::cash(ADLER, EUR),
                chart::cost_basis(ADLER, EUR, SAP),
                1_800_000,
                money,
                2026_01_05,
            ),
            Transfer::new(
                TransferId(3),
                outside,
                chart::position(ADLER, SAP),
                150 * Units::ONE.0.unsigned_abs(),
                shares,
                2026_01_05,
            ),
        ],
    });
    assert_eq!(r.transfer_errors, []);
    b
}

fn agent() -> Actor {
    Actor::Agent {
        id: "copilot".into(),
        cell: ADLER,
    }
}

fn adviser(id: &str) -> Actor {
    Actor::Human {
        id: id.into(),
        cells: vec![ADLER],
    }
}

/// A reading by somebody who did not make the first.
fn second(event: Event) -> Second {
    Second {
        by: Actor::Agent {
            id: "reader".into(),
            cell: ADLER,
        },
        event,
    }
}

fn proposal(id: u64, reading: Event) -> Proposal {
    Proposal {
        id,
        cell: ADLER,
        at: CustodianId::HOUSE,
        by: agent(),
        second_reading: Some(second(reading.clone())),
        reading,
        shaped_by: [].into(),
        doubts: Vec::new(),
    }
}

fn dividend(gross: i128, withheld: i128) -> Event {
    Event::Dividend {
        instrument: SAP,
        gross: eur(gross),
        withheld: eur(withheld),
        effective: PAY_DATE,
    }
}

fn refused(p: Proposal) -> Vec<Finding> {
    let Err(Refused { findings }) = check(&book(), &securities(), &Config::default(), p) else {
        panic!("expected a refusal");
    };
    findings
}

#[test]
fn a_routine_dividend_reserves_then_posts_after_a_second_pair_of_eyes() {
    let mut b = book();
    // 330 EUR gross, 87.04 EUR withheld (26.375 %, half-even), 242.96 EUR paid.
    let checked = check(
        &b,
        &securities(),
        &Config::default(),
        proposal(1, dividend(33_000, 8_704)),
    )
    .unwrap();
    assert_eq!(checked.route(), Route::Routine);
    assert_eq!(
        checked
            .transfers()
            .iter()
            .map(|t| t.amount)
            .collect::<Vec<_>>(),
        [24_296, 8_704]
    );
    let (reserve, reserved) = checked.reserve(100);
    assert_eq!(b.execute(&reserve).transfer_errors, []);
    let cash = chart::cash(ADLER, EUR);
    assert_eq!(
        b.account(cash).unwrap().credit_balance(),
        200_000,
        "reserved is not posted"
    );

    let policy = Policy::shipped();
    let denied = approve(&policy, &reserved, &agent(), true, 200).unwrap_err();
    assert_eq!(
        denied.because,
        ["agents never post", "nobody approves their own proposal"]
    );
    let post = approve(&policy, &reserved, &adviser("ben"), false, 200).unwrap();
    assert_eq!(b.execute(&post).transfer_errors, []);
    assert_eq!(b.account(cash).unwrap().credit_balance(), 224_296);
    assert_eq!(b.check(), Ok(()));
}

#[test]
fn a_declined_reservation_moves_nothing() {
    let mut b = book();
    let checked = check(
        &b,
        &securities(),
        &Config::default(),
        proposal(1, dividend(33_000, 8_704)),
    )
    .unwrap();
    let (reserve, reserved) = checked.reserve(100);
    b.execute(&reserve);
    assert_eq!(b.execute(&reserved.decline(200)).transfer_errors, []);
    let again = approve(&Policy::shipped(), &reserved, &adviser("ben"), true, 300).unwrap();
    assert_ne!(b.execute(&again).transfer_errors.len(), 0);
    assert_eq!(
        b.account(chart::cash(ADLER, EUR)).unwrap().credit_balance(),
        200_000
    );
}

#[test]
fn a_dividend_without_withholding_is_refused() {
    assert_eq!(
        refused(proposal(1, dividend(33_000, 0))),
        [Finding::WithholdingMissing {
            expected: eur(8_704)
        }]
    );
}

#[test]
fn a_treaty_rate_goes_to_review() {
    let checked = check(
        &book(),
        &securities(),
        &Config::default(),
        proposal(1, dividend(33_000, 4_950)),
    )
    .unwrap();
    assert_eq!(checked.route(), Route::Review);
    assert_eq!(
        checked.findings(),
        [Finding::WithholdingDiffers {
            expected: eur(8_704)
        }]
    );
}

#[test]
fn capital_cannot_be_returned_beyond_its_basis_even_across_reservations() {
    let roc = |minor| Event::ReturnOfCapital {
        instrument: SAP,
        amount: eur(minor),
        effective: PAY_DATE,
    };
    assert_eq!(
        refused(proposal(1, roc(1_800_001))),
        [Finding::BasisExceeded {
            available: eur(1_800_000)
        }]
    );

    let mut b = book();
    let first = check(
        &b,
        &securities(),
        &Config::default(),
        proposal(1, roc(1_000_000)),
    )
    .unwrap();
    b.execute(&first.reserve(100).0);
    let second = check(
        &b,
        &securities(),
        &Config::default(),
        proposal(2, roc(1_000_000)),
    )
    .unwrap_err();
    assert_eq!(
        second.findings,
        [Finding::BasisExceeded {
            available: eur(800_000)
        }]
    );
}

#[test]
fn a_three_for_two_split_pays_cash_for_the_half_share() {
    // 151 shares would make 226.5; but the Adlers hold 150, which makes 225
    // exactly. Hold 151 instead to see the fraction.
    let mut b = book();
    let shares = Ledger::instrument(SAP);
    let outside = chart::account(ADLER, shares, code::EXTERNAL, 0);
    b.execute(&Command::CreateTransfers {
        now: 60,
        transfers: vec![Transfer::new(
            TransferId(9),
            outside,
            chart::position(ADLER, SAP),
            1_000_000,
            shares,
            2026_02_01,
        )],
    });
    let price = eur(12_000); // 120 EUR per old share, so 80 EUR per new share.
    let (whole, cash) = split(151 * Units::ONE.0, 2, 3, price).unwrap();
    assert_eq!((whole, cash), (226 * Units::ONE.0, eur(4_000)));
    let event = |stated| Event::Split {
        instrument: SAP,
        from: 2,
        to: 3,
        price,
        cash_in_lieu: eur(stated),
        effective: PAY_DATE,
    };
    let checked = check(
        &b,
        &securities(),
        &Config::default(),
        proposal(1, event(4_000)),
    )
    .unwrap();
    assert_eq!(
        checked
            .transfers()
            .iter()
            .map(|t| t.amount)
            .collect::<Vec<_>>(),
        [75_000_000, 4_000]
    );
    let wrong = check(
        &b,
        &securities(),
        &Config::default(),
        proposal(1, event(4_001)),
    )
    .unwrap_err();
    assert_eq!(
        wrong.findings,
        [Finding::CashInLieuWrong {
            expected: eur(4_000)
        }]
    );
}

#[test]
fn doubt_sends_a_proposal_to_a_person() {
    let mut p = proposal(1, dividend(33_000, 8_704));
    p.second_reading = Some(second(Event::ReturnOfCapital {
        instrument: SAP,
        amount: eur(33_000),
        effective: PAY_DATE,
    }));
    p.shaped_by = [Influence::Unnamed].into();
    let checked = check(&book(), &securities(), &Config::default(), p).unwrap();
    assert_eq!(checked.route(), Route::Review);
    assert_eq!(
        checked.findings(),
        [Finding::ReadingsDisagree, Finding::UntrustedInfluence]
    );

    let mut lone = proposal(2, dividend(33_000, 8_704));
    lone.second_reading = None;
    let big = Config {
        review_above: 10_000,
        ..Config::default()
    };
    let checked = check(&book(), &securities(), &big, lone).unwrap();
    assert_eq!(
        checked.findings(),
        [Finding::SingleReading, Finding::Material]
    );
}

#[test]
fn a_reader_who_agrees_with_themselves_is_one_reader() {
    let mut p = proposal(1, dividend(33_000, 8_704));
    p.second_reading = Some(Second {
        by: p.by.clone(),
        event: p.reading.clone(),
    });
    let checked = check(&book(), &securities(), &Config::default(), p.clone()).unwrap();
    assert_eq!(checked.route(), Route::Review);
    assert_eq!(checked.findings(), [Finding::SameReader]);

    p.second_reading = Some(second(p.reading.clone()));
    let checked = check(&book(), &securities(), &Config::default(), p).unwrap();
    assert_eq!(checked.route(), Route::Routine);
}

#[test]
fn untrusted_bookings_need_the_reviewer_to_say_so() {
    let mut p = proposal(1, dividend(33_000, 8_704));
    p.shaped_by = [Influence::Unnamed].into();
    let (_, reserved) = check(&book(), &securities(), &Config::default(), p)
        .unwrap()
        .reserve(100);
    let policy = Policy::shipped();
    let denied = approve(&policy, &reserved, &adviser("ben"), false, 200).unwrap_err();
    assert_eq!(denied.because, ["untrusted text never posts on its own"]);
    assert!(approve(&policy, &reserved, &adviser("ben"), true, 200).is_ok());
}

#[test]
fn a_policy_that_names_a_server_stops_what_it_shaped() {
    let rule = r#"@id("no quotes")
        forbid (principal, action == Laicai::Action::"post_booking", resource)
        when { context.servers.contains("quotes") };"#;
    let people = "permit (principal is Laicai::Human, action, resource);";
    let policy = Policy::with_rules(&format!("{people}\n{rule}")).unwrap();
    let posts = |server: &str| {
        let mut p = proposal(1, dividend(33_000, 8_704));
        p.shaped_by = [Influence::Server(server.into())].into();
        let (_, reserved) = check(&book(), &securities(), &Config::default(), p)
            .unwrap()
            .reserve(100);
        approve(&policy, &reserved, &adviser("ben"), true, 200).is_ok()
    };
    assert!(!posts("quotes"));
    assert!(posts("mail"));
}

#[test]
fn nothing_is_owed_on_what_is_not_held_or_not_known() {
    let mut p = proposal(1, dividend(33_000, 8_704));
    p.cell = CellId(2);
    assert_eq!(refused(p), [Finding::NoPosition(SAP)]);
    let ghost = Event::Dividend {
        instrument: InstrumentId(99),
        gross: eur(1),
        withheld: eur(0),
        effective: PAY_DATE,
    };
    assert_eq!(
        refused(proposal(1, ghost)),
        [Finding::UnknownInstrument(InstrumentId(99))]
    );
    let dollars = Event::Dividend {
        instrument: SAP,
        gross: Money::from_minor(33_000, Currency::USD),
        withheld: Money::from_minor(8_704, Currency::USD),
        effective: PAY_DATE,
    };
    assert_eq!(
        refused(proposal(1, dollars)),
        [Finding::WrongCurrency { expected: EUR }]
    );
}

#[test]
fn tax_in_another_currency_is_not_tax_on_this_dividend() {
    // 8,704 dollars are not 8,704 euros, even when the digits match.
    let mixed = Event::Dividend {
        instrument: SAP,
        gross: eur(33_000),
        withheld: Money::from_minor(8_704, Currency::USD),
        effective: PAY_DATE,
    };
    assert_eq!(
        refused(proposal(1, mixed)),
        [Finding::WrongCurrency { expected: EUR }]
    );
}

#[test]
fn the_most_negative_amount_is_refused_not_a_crash() {
    // |i128::MIN| does not fit in an i128, so a careless abs() panics here.
    let fee = Event::Fee {
        amount: eur(i128::MIN),
        effective: PAY_DATE,
    };
    assert!(refused(proposal(1, fee)).contains(&Finding::NotPositive));
}

proptest! {
    /// Whatever the ratio, units and price, the split hands back the value it
    /// took, to within the half cent of rounding and the sub-micro-unit dust.
    #[test]
    fn splits_conserve_value(units in 1i128..10_000_000_000, from in 1u32..20, to in 1u32..20, price in 1i128..10_000_000) {
        let (whole, cash) = split(units, from, to, eur(price)).unwrap();
        let (f, t, one) = (i128::from(from), i128::from(to), Units::ONE.0);
        let before = units * price * t;
        let after = whole * price * f + cash.minor() * one * t;
        prop_assert!((before - after).abs() <= one * t / 2 + price * f, "{before} vs {after}");
        prop_assert_eq!(whole % one, 0);
    }

    /// A checked dividend always reserves cleanly and leaves the book's
    /// invariants intact.
    #[test]
    fn checked_bookings_never_break_the_book(gross in 1i128..10_000_000, treaty in any::<bool>()) {
        let mut b = book();
        let rate = if treaty { Ppb(150_000_000) } else { Ppb(263_750_000) };
        let withheld = eur(gross).scale(rate, laicai_core::Rounding::HalfEven).unwrap().minor();
        if let Ok(checked) = check(&b, &securities(), &Config::default(), proposal(1, dividend(gross, withheld))) {
            let (reserve, reserved) = checked.reserve(100);
            prop_assert_eq!(b.execute(&reserve).transfer_errors, vec![]);
            let post = approve(&Policy::shipped(), &reserved, &adviser("ben"), true, 200).unwrap();
            prop_assert_eq!(b.execute(&post).transfer_errors, vec![]);
            prop_assert_eq!(b.check(), Ok(()));
        }
    }
}

/// The linked flags of a command's transfers, in order.
fn links(command: &Command) -> Vec<bool> {
    let Command::CreateTransfers { transfers, .. } = command else {
        panic!("expected transfers");
    };
    transfers.iter().map(|t| t.flags.linked).collect()
}

#[test]
fn a_reservation_stands_or_falls_as_one_and_knows_when_it_is_over() {
    let mut b = book();
    let checked = check(
        &b,
        &securities(),
        &Config::default(),
        proposal(1, dividend(33_000, 8_704)),
    )
    .unwrap();
    // Every leg but the last is chained to the next: the cash and the tax
    // are reserved together or not at all.
    let (reserve, reserved) = checked.reserve(100);
    assert_eq!(links(&reserve), [true, false]);
    assert!(!reserved.is_open(&b), "not open before the book has it");
    assert_eq!(b.execute(&reserve).transfer_errors, []);
    assert!(reserved.is_open(&b));

    let post = approve(&Policy::shipped(), &reserved, &adviser("ben"), false, 200).unwrap();
    assert_eq!(links(&post), [true, false]);
    assert_eq!(links(&reserved.decline(200)), [true, false]);
    assert_eq!(b.execute(&post).transfer_errors, []);
    assert!(!reserved.is_open(&b), "posted is no longer open");
}

#[test]
fn the_limits_are_where_the_rules_say_they_are() {
    let findings = |config: &Config, event: Event| {
        check(&book(), &securities(), config, proposal(1, event))
            .map(|checked| checked.findings().to_vec())
            .map_err(|refused| refused.findings)
    };
    let usual = Config::default();

    // Material is strictly above the threshold.
    let at = Config {
        review_above: 33_000,
        ..Config::default()
    };
    let below = Config {
        review_above: 32_999,
        ..Config::default()
    };
    assert_eq!(findings(&at, dividend(33_000, 8_704)), Ok(vec![]));
    assert_eq!(
        findings(&below, dividend(33_000, 8_704)),
        Ok(vec![Finding::Material])
    );

    // Nothing paid is not a dividend; negative tax is not tax.
    assert_eq!(
        findings(&usual, dividend(0, 0)),
        Err(vec![Finding::NotPositive])
    );
    assert_eq!(
        findings(&usual, dividend(33_000, -1)),
        Err(vec![Finding::NotPositive])
    );
    // All of it withheld is odd but possible; more than all of it is not.
    assert_eq!(
        findings(&usual, dividend(33_000, 33_001)),
        Err(vec![Finding::WithholdingExceedsGross])
    );
    assert_eq!(
        findings(&usual, dividend(33_000, 33_000)),
        Ok(vec![Finding::WithholdingDiffers {
            expected: eur(8_704)
        }])
    );

    // Capital may be returned up to the whole basis and not a cent beyond.
    let capital = |amount| Event::ReturnOfCapital {
        instrument: SAP,
        amount: eur(amount),
        effective: PAY_DATE,
    };
    let basis = 1_800_000; // what the Adlers paid for their shares
    let quiet = Config {
        review_above: i128::MAX,
        ..Config::default()
    };
    assert_eq!(findings(&quiet, capital(basis)), Ok(vec![]));
    assert!(findings(&quiet, capital(basis + 1)).is_err());
}

#[test]
fn a_fee_is_one_leg_and_an_untaxed_dividend_has_no_empty_tax_leg() {
    let mut untaxed = securities();
    untaxed.get_mut(&SAP).unwrap().withholding = Ppb::ZERO;
    let checked = check(
        &book(),
        &untaxed,
        &Config::default(),
        proposal(1, dividend(33_000, 0)),
    )
    .unwrap();
    let amounts: Vec<u128> = checked.transfers().iter().map(|t| t.amount).collect();
    assert_eq!(amounts, [33_000], "no transfer of nothing");
}

#[test]
fn a_reverse_split_takes_shares_away() {
    // One new share for every two old ones: 150 become 75.
    let (whole, cash) = split(150 * Units::ONE.0, 2, 1, eur(12_000)).unwrap();
    assert_eq!((whole, cash), (75 * Units::ONE.0, eur(0)));
    let event = Event::Split {
        instrument: SAP,
        from: 2,
        to: 1,
        price: eur(12_000),
        cash_in_lieu: eur(0),
        effective: PAY_DATE,
    };
    let checked = check(
        &book(),
        &securities(),
        &Config::default(),
        proposal(1, event),
    )
    .unwrap();
    let position = chart::position(ADLER, SAP);
    let [only] = checked.transfers() else {
        panic!("one leg: the shares that go");
    };
    assert_eq!((only.debit, only.amount), (position, 75_000_000));

    // A ratio with a zero in it is no ratio, in either place.
    assert_eq!(split(150, 0, 1, eur(1)), None);
    assert_eq!(split(150, 1, 0, eur(1)), None);
}

const BUYOUT: InstrumentId = InstrumentId(40);

/// The Adlers' book, with 1,000 EUR promised to a buyout fund.
fn committed() -> Book {
    let mut b = book();
    let r = b.execute(&Command::CreateAccounts {
        now: 60,
        accounts: chart::commitment(ADLER, EUR, BUYOUT),
    });
    assert_eq!(r.account_errors, []);
    let money = Ledger::currency(EUR);
    let of = |code| chart::account(ADLER, money, code, BUYOUT.0);
    let r = b.execute(&Command::CreateTransfers {
        now: 70,
        transfers: vec![Transfer::new(
            TransferId(4),
            of(code::COMMITTED),
            of(code::UNFUNDED),
            100_000,
            money,
            2026_01_10,
        )],
    });
    assert_eq!(r.transfer_errors, []);
    b
}

fn call(amount: i128) -> Event {
    Event::CapitalCall {
        fund: BUYOUT,
        amount: eur(amount),
        effective: PAY_DATE,
    }
}

fn balance(b: &Book, code: u16) -> i128 {
    let id = chart::account(ADLER, Ledger::currency(EUR), code, BUYOUT.0);
    b.account(id).unwrap().credit_balance()
}

/// Checks, reserves and posts, as an adviser would.
fn post(b: &mut Book, id: u64, event: Event) {
    let checked = check(b, &securities(), &Config::default(), proposal(id, event)).unwrap();
    let (reserve, reserved) = checked.reserve(1_000 * id);
    assert_eq!(b.execute(&reserve).transfer_errors, []);
    let posting = approve(
        &Policy::shipped(),
        &reserved,
        &adviser("ben"),
        true,
        1_000 * id + 500,
    )
    .unwrap();
    assert_eq!(b.execute(&posting).transfer_errors, []);
}

#[test]
fn a_capital_call_uses_up_the_promise_it_draws_on() {
    let mut b = committed();
    post(&mut b, 1, call(40_000));
    assert_eq!(balance(&b, code::PAID_IN), 40_000);
    assert_eq!(balance(&b, code::UNFUNDED), 60_000);
    assert_eq!(balance(&b, code::DRAWN), 40_000);
    assert_eq!(balance(&b, code::COMMITTED), -100_000);
    let cash = chart::cash(ADLER, EUR);
    assert_eq!(b.account(cash).unwrap().credit_balance(), 160_000);
    assert_eq!(b.check(), Ok(()));
}

#[test]
fn a_call_beyond_the_promise_is_refused_even_across_calls_still_waiting() {
    let mut b = committed();
    let config = Config::default();
    let too_much = check(&b, &securities(), &config, proposal(1, call(100_001)));
    assert_eq!(
        too_much.unwrap_err().findings,
        [Finding::BeyondCommitment {
            unfunded: eur(100_000)
        }]
    );
    // Two calls of 600 each pass alone; the second must see the first.
    let first = check(&b, &securities(), &config, proposal(2, call(60_000))).unwrap();
    assert_eq!(b.execute(&first.reserve(2_000).0).transfer_errors, []);
    let second = check(&b, &securities(), &config, proposal(3, call(60_000)));
    assert_eq!(
        second.unwrap_err().findings,
        [Finding::BeyondCommitment {
            unfunded: eur(40_000)
        }]
    );
}

#[test]
fn nothing_is_called_by_a_fund_nothing_was_promised_to() {
    let stranger = Event::CapitalCall {
        fund: InstrumentId(41),
        amount: eur(1_000),
        effective: PAY_DATE,
    };
    let findings = check(
        &committed(),
        &securities(),
        &Config::default(),
        proposal(1, stranger),
    )
    .unwrap_err()
    .findings;
    assert_eq!(findings, [Finding::NoCommitment(InstrumentId(41))]);
    let in_dollars = Event::CapitalCall {
        fund: BUYOUT,
        amount: Money::from_minor(1_000, Currency::USD),
        effective: PAY_DATE,
    };
    let findings = check(
        &committed(),
        &securities(),
        &Config::default(),
        proposal(2, in_dollars),
    )
    .unwrap_err()
    .findings;
    assert_eq!(findings, [Finding::NoCommitment(BUYOUT)]);
}

#[test]
fn a_recallable_distribution_goes_back_onto_the_promise_and_no_further() {
    let mut b = committed();
    post(&mut b, 1, call(40_000));
    let distribution = |amount: i128, recallable: i128| Event::Distribution {
        fund: BUYOUT,
        amount: eur(amount),
        recallable: eur(recallable),
        effective: PAY_DATE,
    };
    let config = Config::default();
    // More recallable than was paid.
    let over = check(
        &b,
        &securities(),
        &config,
        proposal(2, distribution(10_000, 10_001)),
    );
    assert_eq!(
        over.unwrap_err().findings,
        [Finding::RecallExceeds { most: eur(10_000) }]
    );
    // More recallable than was ever drawn.
    let over = check(
        &b,
        &securities(),
        &config,
        proposal(3, distribution(50_000, 45_000)),
    );
    assert_eq!(
        over.unwrap_err().findings,
        [Finding::RecallExceeds { most: eur(40_000) }]
    );
    post(&mut b, 4, distribution(15_000, 5_000));
    assert_eq!(balance(&b, code::DISTRIBUTED), -15_000);
    assert_eq!(balance(&b, code::UNFUNDED), 65_000);
    assert_eq!(balance(&b, code::DRAWN), 35_000);
    // Promised is what is drawn and what is not, always.
    assert_eq!(
        balance(&b, code::UNFUNDED) + balance(&b, code::DRAWN),
        -balance(&b, code::COMMITTED)
    );
    assert_eq!(b.check(), Ok(()));
}

const BMW: InstrumentId = InstrumentId(8);

/// SAP as [`securities`] has it, and a second share the Adlers do not hold.
fn two_securities() -> BTreeMap<InstrumentId, Security> {
    let mut all = securities();
    all.insert(BMW, all[&SAP]);
    all
}

fn purchase(instrument: InstrumentId, units: i64, amount: i128, costs: i128) -> Event {
    Event::Purchase {
        instrument,
        units: Units::whole(units),
        amount: eur(amount),
        costs: eur(costs),
        effective: PAY_DATE,
    }
}

fn sale(instrument: InstrumentId, units: i64, amount: i128, costs: i128) -> Event {
    Event::Sale {
        instrument,
        units: Units::whole(units),
        amount: eur(amount),
        costs: eur(costs),
        effective: PAY_DATE,
    }
}

/// Checks, opens what is needed, reserves and approves.
fn trade(b: &mut Book, id: u64, event: Event) {
    let checked = check(
        b,
        &two_securities(),
        &Config::default(),
        proposal(id, event),
    )
    .unwrap();
    if let Some(open) = checked.opens(b.clock()) {
        assert_eq!(b.execute(&open).account_errors, []);
    }
    let (reserve, reserved) = checked.reserve(b.clock());
    assert_eq!(b.execute(&reserve).transfer_errors, []);
    let approval = approve(
        &Policy::shipped(),
        &reserved,
        &adviser("ben"),
        true,
        b.clock(),
    )
    .unwrap();
    assert_eq!(b.execute(&approval).transfer_errors, []);
    assert_eq!(b.check(), Ok(()));
}

fn units(b: &Book, instrument: InstrumentId) -> i128 {
    b.account(chart::position(ADLER, instrument))
        .map_or(0, Account::credit_balance)
}

fn cost(b: &Book, instrument: InstrumentId) -> i128 {
    b.account(chart::cost_basis(ADLER, EUR, instrument))
        .map_or(0, Account::credit_balance)
}

fn cash(b: &Book) -> i128 {
    b.account(chart::cash(ADLER, EUR)).unwrap().credit_balance()
}

fn gains(b: &Book) -> i128 {
    let account = chart::account(ADLER, Ledger::currency(EUR), code::GAINS, 0);
    // Income accounts run the other way: what they paid out is a debit.
    -b.account(account).unwrap().credit_balance()
}

#[test]
fn a_purchase_moves_units_cost_and_cash_together_and_only_once_approved() {
    let mut b = book();
    // 10 shares for 1 250.00 EUR and 9.90 EUR in charges.
    let checked = check(
        &b,
        &two_securities(),
        &Config::default(),
        proposal(1, purchase(SAP, 10, 125_000, 990)),
    )
    .unwrap();
    assert_eq!(checked.route(), Route::Routine);
    assert!(checked.opens(100).is_none(), "the Adlers hold SAP already");
    let (reserve, reserved) = checked.reserve(100);
    assert_eq!(links(&reserve), [true, false], "one chain");
    assert_eq!(b.execute(&reserve).transfer_errors, []);
    assert_eq!(
        (units(&b, SAP), cost(&b, SAP), cash(&b)),
        (150 * Units::ONE.0, 1_800_000, 200_000),
        "reserved is not posted"
    );
    let approval = approve(&Policy::shipped(), &reserved, &adviser("ben"), true, 200).unwrap();
    assert_eq!(b.execute(&approval).transfer_errors, []);
    assert_eq!(
        (units(&b, SAP), cost(&b, SAP), cash(&b)),
        (160 * Units::ONE.0, 1_925_990, 74_010)
    );
    assert_eq!(b.check(), Ok(()));
}

#[test]
fn a_first_purchase_opens_the_accounts_it_needs_and_no_cash() {
    let mut b = book();
    let checked = check(
        &b,
        &two_securities(),
        &Config::default(),
        proposal(1, purchase(BMW, 5, 40_000, 0)),
    )
    .unwrap();
    let Some(Command::CreateAccounts { accounts, .. }) = checked.opens(100) else {
        panic!("BMW is new to the Adlers");
    };
    assert!(accounts.iter().all(|a| a.code != code::CASH));
    assert!(accounts.iter().any(|a| a.id == chart::position(ADLER, BMW)));
    trade(&mut b, 2, purchase(BMW, 5, 40_000, 0));
    assert_eq!((units(&b, BMW), cost(&b, BMW)), (5 * Units::ONE.0, 40_000));
    // And a dividend on it can be booked afterwards.
    let later = Event::Dividend {
        instrument: BMW,
        gross: eur(1_000),
        withheld: eur(264),
        effective: PAY_DATE,
    };
    trade(&mut b, 3, later);
}

#[test]
fn a_purchase_for_more_than_the_cash_there_is_refused_across_reservations() {
    let mut b = book();
    let config = Config::default();
    let all = two_securities();
    let too_much = check(
        &b,
        &all,
        &config,
        proposal(1, purchase(SAP, 20, 200_000, 1)),
    );
    assert_eq!(
        too_much.unwrap_err().findings,
        [Finding::CashShort {
            available: eur(200_000)
        }]
    );
    let first = check(
        &b,
        &all,
        &config,
        proposal(2, purchase(SAP, 10, 150_000, 0)),
    )
    .unwrap();
    b.execute(&first.reserve(100).0);
    // The first purchase is only reserved, and its cash is spoken for.
    let second = check(&b, &all, &config, proposal(3, purchase(BMW, 10, 60_000, 0)));
    assert_eq!(
        second.unwrap_err().findings,
        [Finding::CashShort {
            available: eur(50_000)
        }]
    );
}

#[test]
fn a_sale_takes_its_share_of_the_cost_and_books_the_rest_as_gain_or_loss() {
    // 150 shares cost 18 000.00 EUR: 120.00 EUR each.
    let mut b = book();
    // 50 sold for 7 000.00 EUR less 10.00 EUR: cost 6 000.00, gain 990.00.
    trade(&mut b, 1, sale(SAP, 50, 700_000, 1_000));
    assert_eq!(
        (units(&b, SAP), cost(&b, SAP), cash(&b), gains(&b)),
        (100 * Units::ONE.0, 1_200_000, 899_000, 99_000)
    );
    // 40 sold for 4 000.00 EUR: cost 4 800.00, loss 800.00.
    trade(&mut b, 2, sale(SAP, 40, 400_000, 0));
    assert_eq!(
        (units(&b, SAP), cost(&b, SAP), cash(&b), gains(&b)),
        (60 * Units::ONE.0, 720_000, 1_299_000, 19_000)
    );
}

#[test]
fn a_sale_of_more_than_is_kept_there_is_refused() {
    let b = book();
    let config = Config::default();
    let all = two_securities();
    let over = check(&b, &all, &config, proposal(1, sale(SAP, 151, 100_000, 0)));
    assert_eq!(
        over.unwrap_err().findings,
        [Finding::BeyondPosition {
            held: Units::whole(150)
        }]
    );
    let none = check(&b, &all, &config, proposal(4, sale(BMW, 1, 100, 0)));
    assert_eq!(none.unwrap_err().findings, [Finding::NoPosition(BMW)]);
}

/// What a sale releases, and what a split makes, is worked out when it is
/// proposed. Were another booking of the same security to be decided in
/// between, the figures would be of a holding that is no longer there.
#[test]
fn a_security_has_one_booking_of_its_units_or_cost_waiting_at_a_time() {
    let config = Config::default();
    let all = two_securities();
    let split = Event::Split {
        instrument: SAP,
        from: 1,
        to: 2,
        price: eur(12_000),
        cash_in_lieu: eur(0),
        effective: PAY_DATE,
    };
    let capital = Event::ReturnOfCapital {
        instrument: SAP,
        amount: eur(400_000),
        effective: PAY_DATE,
    };
    let waits = [Finding::AnotherWaits(SAP)];
    for first in [
        purchase(SAP, 10, 10_000, 0),
        sale(SAP, 10, 10_000, 0),
        split.clone(),
        capital,
    ] {
        let mut b = book();
        let checked = check(&b, &all, &config, proposal(1, first.clone())).unwrap();
        assert_eq!(b.execute(&checked.reserve(100).0).transfer_errors, []);
        for second in [
            purchase(SAP, 1, 100, 0),
            sale(SAP, 150, 100, 0),
            split.clone(),
        ] {
            let refused = check(&b, &all, &config, proposal(2, second.clone())).unwrap_err();
            assert_eq!(refused.findings, waits, "{first:?} then {second:?}");
        }
        // Another security is not held up, and neither is a dividend.
        check(&b, &all, &config, proposal(3, purchase(BMW, 1, 100, 0))).unwrap();
        let dividend = Event::Dividend {
            instrument: SAP,
            gross: eur(1_000),
            withheld: eur(264),
            effective: PAY_DATE,
        };
        check(&b, &all, &config, proposal(4, dividend)).unwrap();
    }
}

/// The case the rule above is for: capital to be returned is spoken for,
/// the whole holding is sold, and the return is then declined.
#[test]
fn no_cost_is_left_behind_by_selling_out_while_a_return_of_capital_waits() {
    let mut b = book();
    let capital = Event::ReturnOfCapital {
        instrument: SAP,
        amount: eur(400_000),
        effective: PAY_DATE,
    };
    let all = two_securities();
    let waiting = check(&b, &all, &Config::default(), proposal(1, capital)).unwrap();
    let (reserve, reserved) = waiting.reserve(b.clock());
    assert_eq!(b.execute(&reserve).transfer_errors, []);
    let sold = check(
        &b,
        &all,
        &Config::default(),
        proposal(2, sale(SAP, 150, 2_000_000, 0)),
    );
    assert_eq!(sold.unwrap_err().findings, [Finding::AnotherWaits(SAP)]);
    // Once it is declined the sale goes through, and takes all the cost.
    assert_eq!(b.execute(&reserved.decline(b.clock())).transfer_errors, []);
    trade(&mut b, 3, sale(SAP, 150, 2_000_000, 0));
    assert_eq!((units(&b, SAP), cost(&b, SAP)), (0, 0));
}

#[test]
fn a_sale_at_one_bank_takes_the_average_over_what_every_bank_keeps() {
    // 150 at the house for 18 000.00; 50 of them move to a bank.
    let mut b = book();
    let bank = CustodianId(2);
    let now = b.clock();
    b.execute(&Command::CreateAccounts {
        now,
        accounts: chart::custody(ADLER, bank, EUR, &[SAP]),
    });
    let mut moved = Transfer::new(
        TransferId(77),
        chart::position(ADLER, SAP),
        chart::position_at(ADLER, bank, SAP),
        50 * Units::ONE.0.unsigned_abs(),
        Ledger::instrument(SAP),
        PAY_DATE,
    );
    moved.code = code::POSITION;
    let now = b.clock();
    let reply = b.execute(&Command::CreateTransfers {
        now,
        transfers: vec![moved],
    });
    assert_eq!(reply.transfer_errors, []);
    // All 50 kept there are sold: a third of the holding, a third of the cost.
    let mut selling = proposal(1, sale(SAP, 50, 700_000, 0));
    selling.at = bank;
    let checked = check(&b, &two_securities(), &Config::default(), selling).unwrap();
    let (reserve, reserved) = checked.reserve(b.clock());
    assert_eq!(b.execute(&reserve).transfer_errors, []);
    let approval = approve(
        &Policy::shipped(),
        &reserved,
        &adviser("ben"),
        true,
        b.clock(),
    );
    assert_eq!(b.execute(&approval.unwrap()).transfer_errors, []);
    assert_eq!(cost(&b, SAP), 1_200_000);
    assert_eq!(units(&b, SAP), 100 * Units::ONE.0);
}

#[test]
fn a_trade_with_figures_that_are_not_a_trade_is_refused() {
    for event in [
        purchase(SAP, 0, 100, 0),
        purchase(SAP, 1, 0, 0),
        purchase(SAP, 1, 100, -1),
        sale(SAP, -1, 100, 0),
    ] {
        assert_eq!(refused(proposal(1, event)), [Finding::NotPositive]);
    }
    assert_eq!(
        refused(proposal(1, sale(SAP, 1, 100, 100))),
        [Finding::CostsExceedProceeds]
    );
    let dollars = Event::Purchase {
        instrument: SAP,
        units: Units::whole(1),
        amount: Money::from_minor(100, Currency::USD),
        costs: Money::from_minor(0, Currency::USD),
        effective: PAY_DATE,
    };
    assert_eq!(
        refused(proposal(1, dollars)),
        [Finding::WrongCurrency { expected: EUR }]
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Whatever is bought and sold, in whatever order: cost is never
    /// negative, never outlives the units it paid for, and every cent of
    /// cash that came or went is cost or gain.
    #[test]
    fn trades_never_leave_cost_without_units_or_lose_a_cent(
        trades in prop::collection::vec((any::<bool>(), 1i64..400, 1i128..3_000_000, 0i128..2_000), 1..24)
    ) {
        let mut b = book();
        let (cash_before, cost_before) = (cash(&b), cost(&b, SAP));
        let all = two_securities();
        for (n, (buy, count, amount, costs)) in trades.into_iter().enumerate() {
            let event = if buy { purchase(SAP, count, amount, costs) } else { sale(SAP, count, amount, costs) };
            let Ok(checked) = check(&b, &all, &Config::default(), proposal(n as u64 + 1, event)) else {
                continue;
            };
            let (reserve, reserved) = checked.reserve(b.clock());
            prop_assert_eq!(b.execute(&reserve).transfer_errors, []);
            let approval = approve(&Policy::shipped(), &reserved, &adviser("ben"), true, b.clock()).unwrap();
            prop_assert_eq!(b.execute(&approval).transfer_errors, []);
            prop_assert!(cost(&b, SAP) >= 0);
            prop_assert!(units(&b, SAP) != 0 || cost(&b, SAP) == 0);
            prop_assert_eq!(
                cash(&b) - cash_before,
                cost_before - cost(&b, SAP) + gains(&b)
            );
            prop_assert_eq!(b.check(), Ok(()));
        }
    }
}

/// Why the gate turns `event` down.
fn why(b: &Book, event: Event) -> Vec<Finding> {
    match check(b, &securities(), &Config::default(), proposal(9, event)) {
        Ok(_) => Vec::new(),
        Err(refused) => refused.findings,
    }
}

#[test]
fn a_dividend_in_dollars_on_a_share_in_euros_is_refused() {
    let usd = |minor| Money::from_minor(minor, Currency::USD);
    let event = Event::Dividend {
        instrument: SAP,
        gross: usd(10_000),
        withheld: usd(2_638),
        effective: PAY_DATE,
    };
    let expected = Finding::WrongCurrency { expected: EUR };
    assert_eq!(why(&book(), event), [expected]);
}

#[test]
fn a_return_of_capital_returns_something() {
    for amount in [0, -5] {
        let event = Event::ReturnOfCapital {
            instrument: SAP,
            amount: eur(amount),
            effective: PAY_DATE,
        };
        let why = why(&book(), event);
        assert!(why.contains(&Finding::NotPositive), "{amount}: {why:?}");
    }
}

#[test]
fn a_split_needs_a_price_above_zero() {
    let event = Event::Split {
        instrument: SAP,
        from: 2,
        to: 3,
        price: eur(0),
        cash_in_lieu: eur(0),
        effective: PAY_DATE,
    };
    assert!(why(&book(), event).contains(&Finding::NotPositive));
}

#[test]
fn a_capital_call_calls_something() {
    for amount in [0, -5] {
        let why = why(&committed(), call(amount));
        assert!(why.contains(&Finding::NotPositive), "{amount}: {why:?}");
    }
}

fn distribution(amount: i128, recallable: Money) -> Event {
    Event::Distribution {
        fund: BUYOUT,
        amount: eur(amount),
        recallable,
        effective: PAY_DATE,
    }
}

#[test]
fn a_fund_nothing_was_promised_to_distributes_nothing() {
    let findings = why(&book(), distribution(100, eur(0)));
    assert_eq!(findings, [Finding::NoCommitment(BUYOUT)]);
}

#[test]
fn a_distribution_pays_something_and_recalls_no_less_than_nothing() {
    for (amount, recallable) in [(0, 0), (-5, 0), (5, -1)] {
        let why = why(&committed(), distribution(amount, eur(recallable)));
        assert!(
            why.contains(&Finding::NotPositive),
            "{amount}, {recallable}: {why:?}"
        );
    }
}

#[test]
fn what_can_be_recalled_is_in_the_currency_that_was_paid() {
    let dollars = Money::from_minor(0, Currency::USD);
    let expected = Finding::WrongCurrency { expected: EUR };
    assert!(why(&committed(), distribution(100, dollars)).contains(&expected));
}
