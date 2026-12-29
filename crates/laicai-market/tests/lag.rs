//! Orders into a slow market, on days made up by hand.

use laicai_book::Account;
use laicai_core::AccountId;
use laicai_market::lag::{Broke, Days, Heard, Outcome, Quote, Rules, Tape, TapeError, Way, run};

const DAY: u32 = 20_261_222;
/// The round the days here are about begins here and ends at 600,000.
const ROUND: u64 = 1;
const MOVED: u64 = 400_000;

fn lead(at: u64, middle: u64) -> Heard {
    Heard::Lead {
        at,
        bid: middle - 1,
        ask: middle + 1,
    }
}

/// A quote of a hundred shares a side, heard ten after it was so.
fn quote(was: u64, bid: u16, ask: u16) -> Heard {
    quote_of(was, bid, ask, 10_000)
}

fn quote_of(was: u64, bid: u16, ask: u16, size: u64) -> Heard {
    let quote = Quote {
        was,
        bid,
        ask,
        bids: size,
        asks: size,
    };
    Heard::Quote {
        at: was + 10,
        quote,
    }
}

/// The leader goes up six basis points at `MOVED`; the quotes answer
/// `answer` later by a tenth of a dollar, and UP wins or does not.
fn day(answer: u64, up: bool) -> Vec<Heard> {
    vec![
        lead(300_000, 100_000),
        lead(MOVED - 1_500, 100_000),
        lead(MOVED, 100_060),
        quote(MOVED - 1_000, 480, 500),
        quote(MOVED + answer, 580, 600),
        Heard::End { round: ROUND, up },
    ]
}

fn sent(events: Vec<Heard>, rules: &Rules, after: u64) -> Outcome {
    run(&Tape::new(events).unwrap(), rules, after, 0, DAY, &mut 0).unwrap()
}

#[test]
fn an_order_buys_only_what_still_stood_when_it_was_matched() {
    let rules = Rules::default();
    // At fifty cents the fee is 1.75 cents a share: 100 shares cost 51.75.
    let bought = sent(day(200, true), &rules, 199);
    assert_eq!(bought.sent.len(), 1);
    assert_eq!(bought.sent[0].got, Some((500, 10_000)));
    assert_eq!(bought.sent[0].end, Some(48_250_000));
    assert_eq!(bought.sent[0].middle, Some(59_000_000 - 51_750_000));
    assert_eq!(bought.made, 4_825_000);
    let lost = sent(day(200, false), &rules, 199);
    assert_eq!(
        (lost.sent[0].end, lost.made),
        (Some(-51_750_000), -5_175_000)
    );
    // A millisecond later the price is gone, and nothing is bought dearer.
    let late = sent(day(200, true), &rules, 200);
    assert_eq!(
        (late.sent[0].got, late.sent[0].end, late.made),
        (None, Some(0), 0)
    );
}

#[test]
fn a_move_down_buys_the_other_share() {
    let mut events = day(200, false);
    events[2] = lead(MOVED, 99_940);
    events[4] = quote(MOVED + 200, 380, 400);
    let out = sent(events, &Rules::default(), 100);
    // DOWN costs a dollar less what is bid for UP.
    assert_eq!(
        (out.sent[0].way, out.sent[0].got),
        (Way::Down, Some((520, 10_000)))
    );
    assert_eq!(out.made, 10_000_000 - 5_200_000 - 174_720);
}

#[test]
fn what_is_sent_depends_on_nothing_that_came_later() {
    let rules = Rules::default();
    let whole = sent(day(200, true), &rules, 100);
    // The quote the venue already had but the machine had not yet heard.
    let mut events = day(200, true);
    events[4] = quote(MOVED - 5, 580, 600);
    let unheard = sent(events, &rules, 100);
    assert_eq!(unheard.sent[0].limit, 500, "it cannot have known of 600");
    assert_eq!(unheard.sent[0].got, None);
    assert_eq!(
        (whole.sent[0].at, whole.sent[0].limit),
        (unheard.sent[0].at, unheard.sent[0].limit)
    );
    // With everything after the move cut off it sends the same.
    let cut: Vec<_> = day(200, true).into_iter().take(4).collect();
    let cut = sent(cut, &rules, 100);
    assert_eq!(
        (cut.sent[0].at, cut.sent[0].limit),
        (whole.sent[0].at, whole.sent[0].limit)
    );
}

#[test]
fn a_match_that_comes_back_moves_no_balance() {
    let rules = Rules {
        reverts: 1_000_000,
        ..Rules::default()
    };
    let out = sent(day(200, true), &rules, 100);
    assert!(out.sent[0].back && out.sent[0].got.is_some());
    assert_eq!(out.made, 0);
    let cash = out.book.account(AccountId(1)).unwrap();
    assert_eq!(cash.debits_pending, 0, "its money is free again");
    assert_eq!(cash.debits_posted, 0, "and never left");
    // The one that loses is not taken back by whoever won it.
    let lost = sent(day(200, false), &rules, 100);
    assert!(!lost.sent[0].back);
    assert_eq!(lost.made, -5_175_000);
}

#[test]
fn half_the_winners_coming_back_is_every_second_one() {
    let mut events = Vec::new();
    for n in 0..10_u64 {
        let start = 300_000 * (n + 1);
        // Each round begins flat, five minutes after the last ended high.
        events.push(lead(start + 90_000, 100_000));
        events.push(lead(start + 98_500, 100_000));
        events.push(lead(start + 100_000, 100_060));
        events.push(quote(start + 99_000, 480, 500));
        events.push(Heard::End {
            round: n + 1,
            up: true,
        });
    }
    let half = Rules {
        reverts: 500_000,
        ..Rules::default()
    };
    let out = sent(events, &half, 100);
    let back: Vec<bool> = out.sent.iter().map(|s| s.back).collect();
    assert_eq!(back, [false, true].repeat(5));
    assert_eq!(out.made, 5 * 4_825_000);
}

#[test]
fn the_book_and_the_orders_tell_one_story() {
    for up in [true, false] {
        for reverts in [0, 1_000_000] {
            let out = sent(
                day(200, up),
                &Rules {
                    reverts,
                    ..Rules::default()
                },
                100,
            );
            // Hundred-millionths a share times hundredths of a share.
            let told: i128 = (out.sent.iter())
                .filter_map(|s| Some(i128::from(s.end?) * i128::from(s.got?.1)))
                .sum();
            assert_eq!(told, out.made * 100_000);
            let all: Vec<i128> = (1..=4)
                .map(|id| {
                    out.book
                        .account(AccountId(id))
                        .map_or(0, Account::credit_balance)
                })
                .collect();
            assert_eq!(all.iter().sum::<i128>(), 0);
        }
    }
}

#[test]
fn a_round_nobody_saw_the_end_of_is_neither_won_nor_lost() {
    let mut events = day(200, true);
    events.pop();
    let out = sent(events, &Rules::default(), 100);
    assert_eq!((out.sent[0].end, out.made), (None, 0));
}

#[test]
fn nothing_is_sent_late_in_a_round_or_far_from_even() {
    let rules = Rules::default();
    let sends = |bid, ask, moved| {
        let events = vec![
            lead(300_000, 100_000),
            lead(moved - 1_500, 100_000),
            lead(moved, 100_060),
            quote(moved - 1_000, bid, ask),
        ];
        sent(events, &rules, 100).sent.len()
    };
    assert_eq!(sends(480, 500, 540_000), 1, "a minute is left");
    assert_eq!(sends(480, 500, 540_001), 0);
    assert_eq!((sends(880, 900, MOVED), sends(890, 910, MOVED)), (1, 0));
    assert_eq!((sends(90, 100, MOVED), sends(80, 90, MOVED)), (1, 0));
}

#[test]
fn a_move_is_five_basis_points_within_a_second_and_then_a_rest() {
    let moves = |leads: &[(u64, u64)]| {
        let tape = Tape::new(leads.iter().map(|(at, middle)| lead(*at, *middle))).unwrap();
        tape.moves(&Rules::default())
    };
    assert_eq!(moves(&[(0, 100_000), (900, 100_050)]), [(900, Way::Up)]);
    assert_eq!(moves(&[(0, 100_000), (900, 100_049)]), []);
    assert_eq!(moves(&[(0, 100_000), (900, 99_950)]), [(900, Way::Down)]);
    // Reached, but over two seconds.
    assert_eq!(
        moves(&[(0, 100_000), (1_000, 100_030), (2_001, 100_060)]),
        []
    );
    // A feed that said nothing for six seconds did not see a move.
    assert_eq!(moves(&[(0, 100_000), (5_999, 100_100)]).len(), 1);
    assert_eq!(moves(&[(0, 100_000), (6_000, 100_100)]), []);
    // Another within five seconds of the first is the same one.
    let again = |at| {
        moves(&[
            (0, 100_000),
            (900, 100_060),
            (at - 100, 100_060),
            (at, 100_120),
        ])
        .len()
    };
    assert_eq!((again(5_899), again(5_900)), (1, 2));
}

#[test]
fn an_answer_is_a_hundredth_the_way_the_move_went() {
    let answered = |events, most| Tape::new(events).unwrap().answers(&Rules::default(), most);
    assert_eq!(answered(day(38, true), 2_000), [Some(38)]);
    assert_eq!(answered(day(38, true), 38), [None]);
    let mut wrong = day(38, true);
    wrong[4] = quote(MOVED + 38, 380, 400);
    assert_eq!(answered(wrong, 2_000), [None]);
}

#[test]
fn a_tape_that_cannot_have_happened_is_refused() {
    let new = |events: Vec<Heard>| Tape::new(events).err();
    assert_eq!(
        new(vec![lead(2, 10), lead(1, 10)]),
        Some(TapeError::Backwards(1))
    );
    assert_eq!(
        new(vec![quote(2, 1, 2), quote(1, 1, 2)]),
        Some(TapeError::Backwards(1))
    );
    assert_eq!(new(vec![quote(2, 1, 1_001)]), Some(TapeError::Price(0)));
    let quote = Quote {
        was: 6,
        bid: 1,
        ask: 2,
        bids: 1,
        asks: 1,
    };
    assert_eq!(
        new(vec![Heard::Quote { at: 5, quote }]),
        Some(TapeError::Early(0))
    );
    assert_eq!(
        new(vec![Heard::Lead {
            at: 1,
            bid: 2,
            ask: 1
        }]),
        Some(TapeError::Price(0))
    );
    let end = |up| Heard::End { round: 1, up };
    assert_eq!(
        new(vec![end(true), end(true), end(false)]),
        Some(TapeError::Ended(2))
    );
}

#[test]
fn luck_is_counted_in_days_and_not_in_orders() {
    let days = |sums: &[i64]| {
        let mut all = Days::default();
        // A thousand orders a day are still one day.
        for sum in sums {
            all.add(std::iter::repeat_n(*sum, 1_000));
        }
        all
    };
    assert_eq!(days(&[1, 1, 1]).luck(), (1, 8));
    assert_eq!(days(&[1, 1, -1]).luck(), (4, 8));
    assert_eq!(days(&[-1, -1, -1]).luck(), (8, 8));
    assert_eq!(days(&[1; 10]).luck(), (1, 1_024));
    assert_eq!(days(&[1, 1, -1]).days(), (3, 2));
    // Drawn, not tried: twenty days all up are luck once in a million.
    assert_eq!(days(&[1; 20]).luck(), (1, 100_001));
    let (even, of) = days(&[1, -1].repeat(10)).luck();
    assert!((even * 100 / of).abs_diff(59) <= 1, "{even} of {of}");
    assert_eq!(
        days(&[3, -1].repeat(10)).luck(),
        days(&[3, -1].repeat(10)).luck()
    );
}

#[test]
fn an_order_is_for_what_was_shown_and_no_more() {
    let mut events = day(200, true);
    let Heard::Quote { quote, .. } = &mut events[3] else {
        unreachable!()
    };
    quote.asks = 500;
    events.insert(4, quote_of(MOVED + 50, 480, 500, 10_000));
    let out = sent(events, &Rules::default(), 100);
    assert_eq!(out.sent[0].got, Some((500, 500)), "five were shown");
}

#[test]
fn a_feed_that_went_silent_is_not_a_price() {
    let rules = Rules::default();
    let sends = |heard: u64| {
        let mut events = day(200, true);
        events[3] = quote(heard - 10, 480, 500);
        sent(events, &rules, 100).sent.len()
    };
    assert_eq!((sends(MOVED - 5_000), sends(MOVED - 5_001)), (1, 0));
}

#[test]
fn matches_due_back_are_carried_from_day_to_day() {
    let rules = Rules {
        reverts: 400_000,
        ..Rules::default()
    };
    let tape = Tape::new(day(200, true)).unwrap();
    let mut owed = 0;
    let back: Vec<bool> = (0..5)
        .map(|_| run(&tape, &rules, 100, 0, DAY, &mut owed).unwrap().sent[0].back)
        .collect();
    assert_eq!(back, [false, false, true, false, true]);
}

#[test]
fn an_account_that_lost_everything_stops_and_says_when() {
    // Half a million shares a time at ninety cents, and every round lost.
    let rules = Rules {
        most: 50_000_000,
        ..Rules::default()
    };
    let mut events = Vec::new();
    for n in 1..=40_u64 {
        let start = 300_000 * n;
        events.push(lead(start + 90_000, 100_000));
        events.push(lead(start + 98_500, 100_000));
        events.push(lead(start + 100_000, 100_060));
        events.push(quote_of(start + 99_000, 880, 900, 50_000_000));
        events.push(Heard::End {
            round: n,
            up: false,
        });
    }
    let tape = Tape::new(events).unwrap();
    assert_eq!(
        run(&tape, &rules, 100, 0, DAY, &mut 0).err(),
        Some(Broke(7_000_000))
    );
}
