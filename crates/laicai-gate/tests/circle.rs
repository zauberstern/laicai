//! Debts in a book, and clearings booked there: all of one or none of it.

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::{Book, Command, DurableBook, MemStorage, Reply, Transfer};
use laicai_core::{CellId, Currency, TransferId};
use laicai_flow::{Actor, Policy};
use laicai_gate::netting::circle::{
    Approved, Broken, Circle, MAX_CHAIN, NotApproved, NotProposed, Owed, Proposal, Side, approve,
};
use laicai_gate::netting::{Clearing, Fault};
use proptest::prelude::*;

const CIRCLE: Circle = Circle {
    cell: CellId(7),
    currency: Currency::EUR,
};
const TODAY: u32 = 20_261_225;

fn agent() -> Actor {
    Actor::Agent {
        id: "netting agent".into(),
        cell: CIRCLE.cell,
    }
}

fn person(id: &str) -> Actor {
    Actor::Human {
        id: id.into(),
        cells: vec![CIRCLE.cell],
    }
}

fn owed(number: u64, from: u32, to: u32, amount: u64) -> Owed {
    Owed {
        number,
        from,
        to,
        amount,
        since: 20_261_001,
    }
}

fn enter(book: &mut Book, transfers: Vec<Transfer>) -> Reply {
    let now = book.clock();
    book.execute(&Command::CreateTransfers { now, transfers })
}

/// A book in which parties 1 to `parties` owe each other `debts`.
fn book(parties: u32, debts: &[Owed]) -> Book {
    let mut book = Book::new();
    let all: Vec<u32> = (1..=parties).collect();
    for command in CIRCLE.admit(&book, 1, &all) {
        assert_eq!(book.execute(&command), Reply::default());
    }
    for command in CIRCLE.enter(&book, 1, debts) {
        assert_eq!(book.execute(&command), Reply::default());
    }
    book
}

fn propose(book: &Book, cash: &[(u32, u64)]) -> Result<Proposal, NotProposed> {
    let cash: BTreeMap<u32, u64> = cash.iter().copied().collect();
    CIRCLE.propose(&Policy::shipped(), book, &agent(), &cash)
}

fn approved(book: &Book, proposal: &Proposal) -> Result<Approved, NotApproved> {
    approve(&Policy::shipped(), book, proposal.clone(), &person("mara"))
}

fn open(book: &Book) -> Vec<Owed> {
    let open = CIRCLE.open_debts(book).unwrap();
    open.into_values().map(|(debt, _)| debt).collect()
}

/// What each party is owed, less what it owes.
fn net(debts: &[Owed]) -> BTreeMap<u32, i128> {
    let mut net = BTreeMap::new();
    for d in debts {
        *net.entry(d.from).or_default() -= i128::from(d.amount);
        *net.entry(d.to).or_default() += i128::from(d.amount);
    }
    net.retain(|_, n| *n != 0);
    net
}

fn loop_of_three() -> [Owed; 3] {
    [owed(1, 1, 2, 80), owed(2, 2, 3, 50), owed(3, 3, 1, 60)]
}

#[test]
fn a_clearing_is_booked_whole_and_the_rest_stays_owed() {
    let mut book = book(3, &loop_of_three());
    let proposal = propose(&book, &[]).unwrap();
    let ready = approved(&book, &proposal).unwrap();
    assert!(!ready.is_booked(&book));
    assert_eq!(CIRCLE.clearings(&book), []);
    let chain = ready.chain(&book, 9, TODAY).unwrap();
    assert_eq!(book.execute(&chain), Reply::default());

    // What is left has its number and its date.
    assert_eq!(open(&book), [owed(1, 1, 2, 30), owed(3, 3, 1, 10)]);
    assert_eq!(CIRCLE.check(&book), Ok(()));
    assert_eq!(book.check(), Ok(()));
    assert!(ready.is_booked(&book));
    assert_eq!(CIRCLE.clearings(&book), [proposal.id()]);
    // Journals have clearings in them under this id: it does not change.
    let mark = u128::from_le_bytes(*proposal.digest().0.first_chunk().unwrap());
    assert_eq!(proposal.id(), TransferId(0b10 << 126 | (mark >> 22) << 20));
    let Command::CreateTransfers { transfers, .. } = &chain else {
        panic!("not transfers");
    };
    assert_eq!(transfers[2].id, TransferId(proposal.id().0 + 2));
}

#[test]
fn a_long_loop_that_another_completes_is_one_chain() {
    // 30,000 debts of two in a ring, closed by two debts of one: either
    // loop alone leaves half of every debt and is too long, and both
    // together settle each debt once.
    let links = 30_000;
    let ring = (1..links).map(|party| owed(party.into(), party, party + 1, 2));
    let closing = [
        owed(links.into(), links, 1, 1),
        owed(u64::from(links) + 1, links, 1, 1),
    ];
    let debts: Vec<Owed> = ring.chain(closing).collect();
    let mut book = book(links, &debts);
    let proposal = propose(&book, &[]).unwrap();
    assert_eq!(proposal.chains(), 1);
    let chain = approved(&book, &proposal)
        .unwrap()
        .chain(&book, 9, TODAY)
        .unwrap();
    assert_eq!(book.execute(&chain), Reply::default());
    assert_eq!(open(&book), []);
}

#[test]
fn no_clearing_is_booked_twice() {
    let mut book = book(3, &loop_of_three());
    let proposal = propose(&book, &[]).unwrap();
    let ready = approved(&book, &proposal).unwrap();
    let chain = ready.chain(&book, 9, TODAY).unwrap();
    assert_eq!(book.execute(&chain), Reply::default());
    let after = book.digest();
    assert_ne!(book.execute(&chain), Reply::default());
    assert_eq!(open(&book), [owed(1, 1, 2, 30), owed(3, 3, 1, 10)]);
    assert_eq!(book.digest(), after);
    // Nor is it approved, or made into a chain, a second time.
    assert_eq!(approved(&book, &proposal), Err(NotApproved::Outdated));
    assert_eq!(ready.chain(&book, 9, TODAY), Err(NotApproved::Outdated));
    assert_eq!(propose(&book, &[]), Err(NotProposed::Nothing));
}

#[test]
fn a_set_off_too_large_is_refused_and_a_missing_one_is_seen() {
    let book = book(3, &loop_of_three());
    let proposal = propose(&book, &[]).unwrap();
    let chain = approved(&book, &proposal)
        .unwrap()
        .chain(&book, 9, TODAY)
        .unwrap();
    let Command::CreateTransfers { transfers, .. } = chain else {
        panic!("not transfers");
    };
    // Three settled, two reserved again, three set off.
    assert_eq!(transfers.len(), 8);
    // A set-off larger than what was settled finds no money there.
    for at in 5..8 {
        let mut worse = transfers.clone();
        worse[at].amount += 1;
        let mut tried = book.clone();
        let reply = enter(&mut tried, worse);
        assert_eq!(reply.transfer_errors.len(), 8, "leg {at}: {reply:?}");
        assert_eq!(open(&tried), loop_of_three());
    }
    // One left out is not refused by the book, which cannot know that
    // there should have been one. It leaves an account uneven.
    for at in 5..8 {
        let mut fewer = transfers.clone();
        fewer.remove(at);
        fewer.last_mut().unwrap().flags.linked = false;
        let mut tried = book.clone();
        assert_eq!(enter(&mut tried, fewer), Reply::default());
        assert!(matches!(CIRCLE.check(&tried), Err(Broken::Uneven(_))));
    }
}

#[test]
fn an_agent_proposes_and_a_person_approves() {
    let book = book(3, &loop_of_three());
    let proposal = propose(&book, &[]).unwrap();
    let rules = Policy::shipped();
    let by_agent = approve(&rules, &book, proposal.clone(), &agent());
    assert!(matches!(by_agent, Err(NotApproved::Denied(_))));
    let elsewhere = Actor::Human {
        id: "mara".into(),
        cells: vec![CellId(8)],
    };
    let by_stranger = approve(&rules, &book, proposal.clone(), &elsewhere);
    assert!(matches!(by_stranger, Err(NotApproved::Denied(_))));
    let away = Actor::Agent {
        id: "netting agent".into(),
        cell: CellId(8),
    };
    let not_here = CIRCLE.propose(&rules, &book, &away, &BTreeMap::new());
    assert!(matches!(not_here, Err(NotProposed::Denied(_))));
}

#[test]
fn a_proposal_is_for_the_debts_it_was_made_of() {
    let mut book = book(3, &loop_of_three());
    let proposal = propose(&book, &[]).unwrap();
    let more = CIRCLE.owe(&owed(4, 1, 3, 5));
    assert_eq!(enter(&mut book, vec![more]), Reply::default());
    assert_eq!(approved(&book, &proposal), Err(NotApproved::Outdated));
}

#[test]
fn a_proposal_that_was_tampered_with_is_not_approved() {
    let book = book(3, &loop_of_three());
    let good = propose(&book, &[]).unwrap();
    let mut unfair = good.clone();
    unfair.clearing.cleared[0] += 1;
    let refused = approved(&book, &unfair);
    assert!(matches!(
        refused,
        Err(NotApproved::Unproven(Fault::Moved(_)))
    ));
    // Fair, but not the most.
    let mut less = good.clone();
    less.clearing.cleared = vec![49; 3];
    let refused = approved(&book, &less);
    assert!(matches!(
        refused,
        Err(NotApproved::Unproven(Fault::DebtUnproven(_)))
    ));
    let mut empty = good.clone();
    empty.clearing = Clearing::default();
    let refused = approved(&book, &empty);
    assert_eq!(refused, Err(NotApproved::Unproven(Fault::Shape)));
    // Nothing in it can change without its digest changing.
    let mut other = vec![good.clone(); 10];
    other[0].by = person("mara");
    other[1].debts[0].since += 1;
    other[2].debts[0].number += 9;
    other[3].cash.push((1, 1));
    other[4].clearing.cleared[1] -= 1;
    other[5].clearing.certificate.levels[0] += 1;
    other[6].clearing.certificate.outside += 1;
    other[7].circle.cell = CellId(8);
    let raised = &mut other[8].clearing.certificate.raised;
    raised.push(true);
    let flipped = &mut other[9].clearing.certificate.raised;
    flipped[0] = !flipped[0];
    other.push(good.clone());
    other[10].by = person("jonas");
    let digests: BTreeSet<_> = other.iter().map(Proposal::digest).collect();
    assert_eq!(digests.len(), 11);
    assert!(!digests.contains(&good.digest()));
}

#[test]
fn cash_goes_in_at_one_end_and_out_at_the_other() {
    // 1 owes 2 owes 3, and nobody owes 1.
    let mut book = book(3, &[owed(1, 1, 2, 80), owed(2, 2, 3, 50)]);
    assert_eq!(propose(&book, &[]), Err(NotProposed::Nothing));
    let proposal = propose(&book, &[(1, 30)]).unwrap();
    assert_eq!(proposal.clearing.cleared, [30, 30]);
    let sides = proposal.sides();
    let payer = Side {
        let_off: 30,
        pays: 30,
        ..Side::default()
    };
    let paid = Side {
        lets_off: 30,
        is_paid: 30,
        ..Side::default()
    };
    assert_eq!((sides[&1], sides[&3]), (payer, paid));
    let ready = approved(&book, &proposal).unwrap();
    let chain = ready.chain(&book, 9, TODAY).unwrap();
    // More cash in than is owed there, or out than was settled there, and
    // the book takes none of it.
    let Command::CreateTransfers { transfers, .. } = &chain else {
        panic!("not transfers");
    };
    let outside = CIRCLE.outside();
    for (at, leg) in transfers.iter().enumerate() {
        if [leg.debit, leg.credit].contains(&outside) {
            let mut worse = transfers.clone();
            worse[at].amount += 1;
            assert_ne!(enter(&mut book.clone(), worse), Reply::default());
        }
    }
    assert_eq!(book.execute(&chain), Reply::default());
    assert_eq!(open(&book), [owed(1, 1, 2, 50), owed(2, 2, 3, 20)]);
    assert_eq!(CIRCLE.check(&book), Ok(()));
    assert!(book.postings().all(|p| p.effective == TODAY));
    let outside = book.account(CIRCLE.outside()).unwrap();
    assert_eq!((outside.debits_posted, outside.credits_posted), (30, 30));
}

#[test]
fn cash_comes_from_the_parties() {
    let book = book(3, &loop_of_three());
    assert_eq!(propose(&book, &[(9, 5)]), Err(NotProposed::Cash(9)));
    assert_eq!(propose(&book, &[(1, 0)]), Err(NotProposed::Cash(1)));
}

#[test]
fn a_debt_has_one_number_and_one_story() {
    let mut book = book(3, &loop_of_three());
    let again = CIRCLE.owe(&owed(1, 1, 2, 81));
    assert_ne!(enter(&mut book, vec![again]), Reply::default());
    let stranger = CIRCLE.owe(&owed(4, 1, 9, 5));
    assert_ne!(enter(&mut book, vec![stranger]), Reply::default());
    assert_eq!(open(&book), loop_of_three());
    assert_eq!(CIRCLE.known(&book, 1).unwrap().amount, 80);
    assert_eq!(CIRCLE.known(&book, 4), None);
}

#[test]
fn a_reservation_that_is_no_debt_is_noticed() {
    let good = CIRCLE.owe(&owed(4, 1, 2, 5));
    let id = good.id;
    let lapses = good.clone().pending(5);
    let to_self = Transfer {
        credit: CIRCLE.owed(1),
        ..good.clone()
    };
    let away = Transfer {
        credit: CIRCLE.outside(),
        ..good.clone()
    };
    let mut backwards = good;
    core::mem::swap(&mut backwards.debit, &mut backwards.credit);
    let mut taken = 0;
    for odd in [lapses, to_self, away, backwards] {
        let mut book = book(3, &loop_of_three());
        // The accounts refuse the last by themselves.
        if enter(&mut book, vec![odd]) == Reply::default() {
            assert_eq!(CIRCLE.check(&book), Err(Broken::Reservation(id)));
            taken += 1;
        }
    }
    assert_eq!(taken, 3);
    // The same number a second time, under an id of its own.
    let mut twice = CIRCLE.owe(&owed(3, 3, 1, 5));
    twice.id = id;
    let mut book = book(3, &loop_of_three());
    assert_eq!(enter(&mut book, vec![twice]), Reply::default());
    assert_eq!(CIRCLE.check(&book), Err(Broken::Twice(3)));
}

/// `loops` pairs who owe each other unequal amounts: five transfers each.
fn pairs(loops: u32) -> Vec<Owed> {
    let pair = |n: u32| {
        let (a, b) = (2 * n + 1, 2 * n + 2);
        let first = u64::from(n) * 2 + 1;
        // Amounts as large as so many can be, and with nothing regular
        // about them for the journal to squeeze.
        let much = (u64::from(n) + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 17 | 1;
        [owed(first, a, b, much + 1), owed(first + 1, b, a, much)]
    };
    (0..loops).flat_map(pair).collect()
}

#[test]
fn the_longest_chain_fits_the_journal_and_a_longer_clearing_is_two() {
    // One debt settled, one settled and its rest reserved, two set off.
    let most = u32::try_from(MAX_CHAIN / 5).unwrap();
    let longest = book(2 * most, &pairs(most));
    let proposal = propose(&longest, &[]).unwrap();
    let ready = approved(&longest, &proposal).unwrap();
    let chain = ready.chain(&longest, 9, TODAY).unwrap();
    let Command::CreateTransfers { transfers, .. } = &chain else {
        panic!("not transfers");
    };
    assert_eq!(transfers.len(), MAX_CHAIN);
    let (mut books, _) = DurableBook::open(MemStorage::default()).unwrap();
    // Refused by this book, which has no debts; the journal took it.
    assert!(books.submit(&chain).is_ok());

    let debts = pairs(most + 1);
    let mut longer = book(2 * most + 2, &debts);
    let proposal = propose(&longer, &[]).unwrap();
    assert_eq!(proposal.chains(), 2);
    let ready = approved(&longer, &proposal).unwrap();
    for booked in 0..2 {
        assert_eq!(ready.booked(&longer), booked);
        assert!(!ready.is_booked(&longer));
        let chain = ready.chain(&longer, 9, TODAY).unwrap();
        let Command::CreateTransfers { transfers, .. } = &chain else {
            panic!("not transfers");
        };
        assert!(transfers.len() <= MAX_CHAIN);
        assert_eq!(longer.execute(&chain), Reply::default());
        // Fair after each, and one clearing however many chains.
        assert_eq!(CIRCLE.check(&longer), Ok(()));
        assert_eq!(net(&open(&longer)), net(&debts));
        assert_eq!(CIRCLE.clearings(&longer), [proposal.id()]);
    }
    assert!(ready.is_booked(&longer));
    assert_eq!(open(&longer).len(), debts.len() / 2);
    assert_eq!(ready.chain(&longer, 9, TODAY), Err(NotApproved::Outdated));
    assert_eq!(propose(&longer, &[]), Err(NotProposed::Nothing));
}

/// Two rings of `links` debts of one each among parties of their own.
/// Both are closed by the same two debts: one of three from party 1 to
/// party 2, and one of two from there to party 3.
fn two_rings(links: u32) -> Vec<Owed> {
    let ring = |first: u32| {
        let through = (first..first + links - 2).map(|party| (party, party + 1));
        let ends = [(3, first), (first + links - 2, 1)];
        ends.into_iter().chain(through)
    };
    let ones = ring(4).chain(ring(links + 3));
    let shared = [(1, 2, 3), (2, 3, 2)].into_iter();
    let debts = shared.chain(ones.map(|(from, to)| (from, to, 1)));
    (1..)
        .zip(debts)
        .map(|(number, (from, to, amount))| owed(number, from, to, amount))
        .collect()
}

#[test]
fn a_debt_on_two_loops_is_cancelled_a_chain_at_a_time() {
    let links = 20_000;
    let debts = two_rings(links);
    let mut book = book(2 * links + 1, &debts);
    let proposal = propose(&book, &[]).unwrap();
    assert_eq!(proposal.verify().unwrap().cleared, 2 * u64::from(links) + 4);
    assert_eq!(proposal.chains(), 2);
    let ready = approved(&book, &proposal).unwrap();
    let first = ready.chain(&book, 9, TODAY).unwrap();
    assert_eq!(book.execute(&first), Reply::default());

    // Between the chains something of both shared debts is left, under
    // their numbers and dates, and nobody is worth more or less than before.
    let between = open(&book);
    assert_eq!(between[..2], [owed(1, 1, 2, 2), owed(2, 2, 3, 1)]);
    assert_eq!(between.len(), usize::try_from(links).unwrap() + 2);
    assert_eq!(net(&between), net(&debts));
    assert_eq!(CIRCLE.check(&book), Ok(()));
    assert_eq!(book.check(), Ok(()));
    assert_eq!((ready.booked(&book), ready.is_booked(&book)), (1, false));
    // It is not approved again, and nothing else is proposed meanwhile
    // that would leave the second chain without its debts.
    assert_eq!(approved(&book, &proposal), Err(NotApproved::Outdated));

    // A run that died here is taken up from the record.
    let again = Approved::on_record(proposal.clone());
    let second = again.chain(&book, 9, TODAY).unwrap();
    assert_eq!(second, ready.chain(&book, 9, TODAY).unwrap());
    assert_ne!(book.clone().execute(&first), Reply::default());

    // A debt that changed in between stops it there, fair as it stands.
    let mut changed = book.clone();
    let more = [owed(u64::from(3 * links) + 9, 1, 2, 5)];
    for command in CIRCLE.enter(&changed, 1, &more) {
        assert_eq!(changed.execute(&command), Reply::default());
    }
    assert_eq!(again.chain(&changed, 9, TODAY), Err(NotApproved::Outdated));

    assert_eq!(book.execute(&second), Reply::default());
    assert_eq!(open(&book), [owed(1, 1, 2, 1)]);
    assert_eq!(net(&open(&book)), net(&debts));
    assert_eq!(CIRCLE.check(&book), Ok(()));
    assert!(again.is_booked(&book));
    assert_eq!(CIRCLE.clearings(&book), [proposal.id()]);
}

#[test]
fn a_circle_larger_than_a_frame_of_the_journal_gets_in() {
    let (mut books, _) = DurableBook::open(MemStorage::default()).unwrap();
    let all: Vec<u32> = (1..=160_000).collect();
    let debts: Vec<Owed> = (1..=80_000)
        .map(|n| owed(n.into(), n, n + 1, u64::from(n)))
        .collect();
    let mut commands = CIRCLE.admit(books.book(), 1, &all);
    for command in &commands {
        assert_eq!(books.submit(command).unwrap(), Reply::default());
    }
    commands = CIRCLE.enter(books.book(), 1, &debts);
    for command in &commands {
        assert_eq!(books.submit(command).unwrap(), Reply::default());
    }
    assert_eq!(open(books.book()), debts);
    assert_eq!(CIRCLE.admit(books.book(), 1, &all), []);
}

proptest! {
    /// Whatever is owed: a clearing goes through, takes no more off a debt
    /// than there is, leaves everybody's net position where it was but for
    /// the cash, leaves both sides of everybody even, and leaves nothing
    /// for a second one.
    #[test]
    fn clearing_any_circle_moves_nobody(
        debts in prop::collection::vec((1u32..7, 1u32..6, 1u64..40), 1..24),
        cash in prop::collection::btree_map(1u32..7, 1u64..60, 0..3),
    ) {
        let debts: Vec<Owed> = (1u64..)
            .zip(debts)
            .map(|(n, (from, to, amount))| owed(n, from, to + u32::from(to >= from), amount))
            .collect();
        let mut book = book(6, &debts);
        let cash: Vec<(u32, u64)> = cash.into_iter().collect();
        let proposal = match propose(&book, &cash) {
            Ok(proposal) => proposal,
            Err(e) => {
                prop_assert_eq!(e, NotProposed::Nothing);
                return Ok(());
            }
        };
        let ready = approved(&book, &proposal).unwrap();
        prop_assert_eq!(ready.chains(), 1);
        let chain = ready.chain(&book, 9, TODAY).unwrap();
        prop_assert_eq!(book.execute(&chain), Reply::default());
        prop_assert!(ready.is_booked(&book));
        prop_assert_eq!(CIRCLE.check(&book), Ok(()));
        prop_assert_eq!(book.check(), Ok(()));
        let left = open(&book);
        for d in &left {
            let was = debts.iter().find(|w| w.number == d.number).unwrap();
            prop_assert!(d.amount <= was.amount);
            prop_assert_eq!(Owed { amount: was.amount, ..*d }, *was);
        }
        let mut before = net(&debts);
        for (party, side) in proposal.sides() {
            // Paying cash makes a party owe less by as much.
            *before.entry(party).or_default() += i128::from(side.pays) - i128::from(side.is_paid);
        }
        before.retain(|_, n| *n != 0);
        prop_assert_eq!(net(&left), before);
        prop_assert_eq!(propose(&book, &[]), Err(NotProposed::Nothing));
    }
}

#[test]
fn closing_out_a_party_sets_off_what_two_owe_each_other_and_touches_nobody_else() {
    let debts = [
        owed(1, 1, 2, 80),
        owed(2, 2, 1, 30),
        owed(3, 2, 3, 50),
        owed(4, 3, 2, 50),
        owed(5, 3, 1, 60),
        owed(6, 1, 3, 90),
    ];
    let mut book = book(3, &debts);
    let policy = Policy::shipped();
    let proposal = CIRCLE.close_out(&policy, &book, &agent(), 1).unwrap();
    assert_eq!(proposal.debts.len(), 4);
    // 30 against 80 with one, 60 against 90 with the other, and nothing
    // around the loop through all three.
    assert_eq!(proposal.verify().unwrap().cleared, 180);
    let whole = propose(&book, &[]).unwrap();
    assert_ne!(proposal.digest(), whole.digest());
    // Said of everybody, or of another, it is another proposal.
    for closes_out in [None, Some(2)] {
        let other = Proposal {
            closes_out,
            ..proposal.clone()
        };
        assert_ne!(other.digest(), proposal.digest());
        assert_eq!(approved(&book, &other), Err(NotApproved::Outdated));
    }

    // What the others owe each other can change meanwhile. What the party
    // owes cannot.
    enter(&mut book, vec![CIRCLE.owe(&owed(7, 2, 3, 5))]);
    let ready = approved(&book, &proposal).unwrap();
    let mut later = book.clone();
    enter(&mut later, vec![CIRCLE.owe(&owed(8, 1, 3, 5))]);
    assert_eq!(approved(&later, &proposal), Err(NotApproved::Outdated));

    let chain = ready.chain(&book, 9, TODAY).unwrap();
    assert_eq!(book.execute(&chain), Reply::default());
    let left = [
        owed(1, 1, 2, 50),
        owed(3, 2, 3, 50),
        owed(4, 3, 2, 50),
        owed(6, 1, 3, 30),
        owed(7, 2, 3, 5),
    ];
    assert_eq!(open(&book), left);
    assert_eq!(CIRCLE.check(&book), Ok(()));
    let again = CIRCLE.close_out(&policy, &book, &agent(), 1);
    assert_eq!(again, Err(NotProposed::Nothing));
    let nobody = CIRCLE.close_out(&policy, &book, &agent(), 9);
    assert_eq!(nobody, Err(NotProposed::Stranger(9)));
}

proptest! {
    /// Whoever fails, what it and each other owe each other afterwards runs
    /// one way and comes to the same, and every other debt is as it was.
    #[test]
    fn after_a_close_out_each_pair_owes_one_way(
        debts in prop::collection::vec((1u32..5, 1u32..5, 1u64..50), 1..14),
        failed in 1u32..5,
    ) {
        let debts = debts.into_iter().filter(|(from, to, _)| from != to);
        let debts: Vec<Owed> =
            (1..).zip(debts).map(|(n, (from, to, amount))| owed(n, from, to, amount)).collect();
        let mut book = book(4, &debts);
        let proposal = CIRCLE.close_out(&Policy::shipped(), &book, &agent(), failed);
        if let Ok(proposal) = proposal {
            let ready = approved(&book, &proposal).unwrap();
            while !ready.is_booked(&book) {
                let chain = ready.chain(&book, 9, TODAY).unwrap();
                prop_assert_eq!(book.execute(&chain), Reply::default());
            }
        }
        let after = open(&book);
        let between = |all: &[Owed], a: u32, b: u32| -> i128 {
            let these = all.iter().filter(|d| (d.from, d.to) == (a, b));
            these.map(|d| i128::from(d.amount)).sum()
        };
        for other in (1..5).filter(|p| *p != failed) {
            let (owes, is_owed) = (between(&after, failed, other), between(&after, other, failed));
            prop_assert!(owes == 0 || is_owed == 0);
            let before = between(&debts, failed, other) - between(&debts, other, failed);
            prop_assert_eq!(owes - is_owed, before);
        }
        let others = |all: &[Owed]| -> Vec<Owed> {
            let these = all.iter().filter(|d| d.from != failed && d.to != failed);
            these.copied().collect()
        };
        prop_assert_eq!(others(&debts), others(&after));
    }
}
