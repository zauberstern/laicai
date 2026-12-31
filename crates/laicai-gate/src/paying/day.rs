//! What a day came to, and what money another like it would take. A house
//! that waits needs less money and pays later; the book has when each payment
//! was given and when it settled.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use laicai_book::{Book, DurableBook, Ledger, MemStorage, Transfer};
use laicai_core::CellId;

use super::ceiling::Ceiling;
use super::clock::{SECOND, date_of};
use super::house::{Failed, House, Name, Order, Refusal, Sum, code, first_of, read};
use crate::chart;

/// How much money something takes, all parties together: for each, the most
/// it is ever behind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Money {
    /// If everything settled in one instant. No sequence takes less.
    pub least: u128,
    /// If each payment settled the moment it was given.
    pub most: u128,
}

/// What one day came to in one asset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Figures {
    /// Payments that settled.
    pub settled: usize,
    /// What they came to.
    pub value: u128,
    /// How many of them did not have to wait.
    pub at_once: usize,
    /// How much money moved. The rest was paid with what came in at the
    /// same instant.
    pub moved: u128,
    /// How much money it would have taken with everything netted, and with
    /// nothing waiting.
    pub money: Money,
    /// How much it took.
    pub used: u128,
    /// How long a payment waited, in seconds: each counted as often as it
    /// has units, so a large one counts for more.
    pub waited: u64,
    /// How long the one that waited longest did.
    pub longest: u64,
    /// What had settled by the end of each hour in which something did.
    pub by_hour: Vec<(u32, u128)>,
    /// The most that can have settled by the end of each hour in which a
    /// payment was given or money was brought: no house could have done
    /// better with these payments and this money, even one that splits
    /// payments. It never shrinks, whatever happens later. Empty where it is
    /// too much to count.
    pub at_most: Vec<(u32, u128)>,
    /// Payments that still wait, whenever they were given.
    pub waiting: usize,
    /// What they come to.
    pub waiting_value: u128,
}

/// How far behind each party gets. What is added is one instant.
#[derive(Default)]
struct Behind {
    now: BTreeMap<u32, i128>,
    most: BTreeMap<u32, i128>,
}

impl Behind {
    fn add(&mut self, instant: &[(u32, u32, u128)]) {
        let mut touched = BTreeSet::new();
        for (from, to, amount) in instant {
            let amount = i128::try_from(*amount).unwrap_or(i128::MAX);
            *self.now.entry(*from).or_default() += amount;
            *self.now.entry(*to).or_default() -= amount;
            touched.insert(*from);
        }
        for party in touched {
            let now = self.now.get(&party).copied().unwrap_or(0);
            let most = self.most.entry(party).or_default();
            *most = now.max(*most);
        }
    }

    fn sum(&self) -> u128 {
        self.most.values().map(|m| m.unsigned_abs()).sum()
    }
}

/// What the day `date` (`yyyymmdd`) came to in each asset, read from the book
/// of `house`.
#[must_use]
pub fn figures(book: &Book, house: &House, date: u32) -> BTreeMap<Ledger, Figures> {
    let mut all: BTreeMap<Ledger, Figures> = BTreeMap::new();
    // What was given and settled: when given, from, to, amount.
    let mut given: BTreeMap<Ledger, Vec<(u64, u32, u32, u128)>> = BTreeMap::new();
    let mut used: BTreeMap<Ledger, Behind> = BTreeMap::new();
    let mut waits: BTreeMap<Ledger, u128> = BTreeMap::new();
    let mut hours: BTreeMap<Ledger, BTreeMap<u32, u128>> = BTreeMap::new();
    // One release, which is one instant, in however many assets.
    let mut instant: BTreeMap<Ledger, Vec<(u32, u32, u128)>> = BTreeMap::new();
    let mut release = 0;
    let mut over = |instant: &mut BTreeMap<Ledger, Vec<(u32, u32, u128)>>| {
        for (asset, these) in core::mem::take(instant) {
            used.entry(asset).or_default().add(&these);
        }
    };
    let today = book.postings().filter(|p| p.effective == date);
    for t in today.filter_map(|p| book.transfer(p.transfer)) {
        if ![code::DIFFERENCE, code::PAYMENT].contains(&t.code) {
            continue;
        }
        let of = all.entry(t.ledger).or_default();
        match t.code {
            // A difference is two legs: money out of one party's, and money
            // into another's.
            code::DIFFERENCE if House::is_money(t.debit) => of.moved += t.amount,
            code::PAYMENT => {
                let (from, to) = (chart::sub_of(t.debit).0, chart::sub_of(t.credit).0);
                let first = first_given(book, &t);
                let waited = (t.timestamp / SECOND).saturating_sub(first / SECOND);
                of.settled += 1;
                of.value += t.amount;
                if t.pending_id.is_none() {
                    of.at_once += 1;
                    of.moved += t.amount;
                }
                of.longest = of.longest.max(waited);
                *waits.entry(t.ledger).or_default() += u128::from(waited) * t.amount;
                let hour = u32::try_from(t.timestamp / SECOND % 86_400 / 3_600).unwrap_or(0);
                *hours.entry(t.ledger).or_default().entry(hour).or_default() += t.amount;
                let these = given.entry(t.ledger).or_default();
                these.push((first, from, to, t.amount));
                // Legs of one chain have ids that differ in the last bits.
                let chain = if t.pending_id.is_some() {
                    t.id.0 >> 32
                } else {
                    t.id.0
                };
                if chain != release {
                    over(&mut instant);
                    release = chain;
                }
                instant
                    .entry(t.ledger)
                    .or_default()
                    .push((from, to, t.amount));
            }
            _ => {}
        }
    }
    over(&mut instant);
    for w in house.all_waiting() {
        let of = all.entry(w.order.sum.asset).or_default();
        of.waiting += 1;
        of.waiting_value += u128::from(w.order.sum.amount);
    }
    for (asset, ceiling) in ceilings(book, date) {
        // Money alone is nothing to settle.
        if ceiling.asks() {
            all.entry(asset).or_default().at_most = ceiling.by_hour();
        }
    }
    for (asset, of) in &mut all {
        let mut these = given.remove(asset).unwrap_or_default();
        these.sort_unstable();
        of.money = money(
            these
                .iter()
                .map(|(_, from, to, amount)| (*from, *to, *amount)),
        );
        of.used = used.get(asset).map_or(0, Behind::sum);
        let waited = waits.get(asset).copied().unwrap_or(0);
        of.waited = u64::try_from(waited / of.value.max(1)).unwrap_or(u64::MAX);
        let mut so_far = 0;
        for (hour, value) in hours.remove(asset).unwrap_or_default() {
            so_far += value;
            of.by_hour.push((hour, so_far));
        }
    }
    all
}

/// What there was to settle on the day `date` and what money there was for
/// it: every payment that was given by then and not over before, from when it
/// could settle, and everybody's balance as if no payment had settled that
/// day. One that was let go later in the day was there to be settled.
fn ceilings(book: &Book, date: u32) -> BTreeMap<Ledger, Ceiling> {
    let mut all: BTreeMap<Ledger, Ceiling> = BTreeMap::new();
    let now = book.clock() / SECOND;
    if date > date_of(now) {
        return all;
    }
    // By its first reservation: a payment, when it can settle, and how long
    // it can.
    let mut given: BTreeMap<_, (Order, u64, u64)> = BTreeMap::new();
    for t in book.transfers() {
        let second = t.timestamp / SECOND;
        if date_of(second) > date {
            break;
        }
        if let Some(held) = t.pending_id {
            let over = given.get_mut(&first_of(held));
            if let Some((_, _, over)) = over.filter(|_| t.code != code::CHANGED) {
                *over = second;
            }
        } else if let Some(order) = read(&t).filter(|_| t.code == code::PAYMENT) {
            // Nothing settles before the time its payer gave.
            let from = second.max(u64::from(order.from) * 60);
            // One that settles at once is over then, and one that is changed
            // has the time it had.
            let over = if t.flags.pending {
                order.till.unwrap_or(u64::MAX)
            } else {
                second
            };
            let entry = given.entry(first_of(t.id));
            entry
                .and_modify(|g| g.2 = over)
                .or_insert((order, from, over));
        }
    }
    for (order, from, over) in given.values() {
        // Nor by an hour that has not come.
        if from <= over && *from <= now && date_of(*from) <= date && date_of(*over) >= date {
            let of = all.entry(order.sum.asset).or_default();
            let amount = order.sum.amount.into();
            of.give(hour_on(date, *from), order.name.party, order.to, amount);
        }
    }
    for posting in book.postings().filter(|p| p.effective <= date) {
        let Some(t) = book.transfer(posting.transfer) else {
            continue;
        };
        let pays = [code::PAYMENT, code::SET_OFF, code::DIFFERENCE].contains(&t.code);
        if pays && posting.effective == date {
            continue;
        }
        let amount = i128::try_from(t.amount).unwrap_or(i128::MAX);
        let of = all.entry(t.ledger).or_default();
        let hour = (posting.effective == date).then(|| hour_on(date, t.timestamp / SECOND));
        for (account, amount) in [(t.debit, -amount), (t.credit, amount)] {
            if House::is_money(account) {
                of.bring(hour, chart::sub_of(account).0, amount);
            }
        }
    }
    all
}

/// The hour of the day `date` that `second` is in. What is from before is
/// there when the day begins.
fn hour_on(date: u32, second: u64) -> u32 {
    let today = date_of(second) == date;
    let hour = if today { second % 86_400 / 3_600 } else { 0 };
    u32::try_from(hour).unwrap_or(0)
}

/// When a payment was first given, by the book's count.
fn first_given(book: &Book, settled: &Transfer) -> u64 {
    let held = settled.pending_id.unwrap_or(settled.id);
    let first = book.transfer(first_of(held));
    first.map_or(settled.timestamp, |t| t.timestamp)
}

/// The least and the most money it takes to make these payments, given in
/// this sequence.
pub fn money(payments: impl Iterator<Item = (u32, u32, u128)>) -> Money {
    let mut one_by_one = Behind::default();
    for payment in payments {
        one_by_one.add(&[payment]);
    }
    let left = one_by_one.now.values().filter(|n| **n > 0);
    Money {
        least: left.map(|n| n.unsigned_abs()).sum(),
        most: one_by_one.sum(),
    }
}

/// How a day goes with a certain amount of money.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    /// How far between the least and the most money, in hundredths.
    pub percent: u8,
    /// What that comes to in each asset, all parties together.
    pub brought: BTreeMap<Ledger, u128>,
    /// What the day came to in each asset.
    pub figures: BTreeMap<Ledger, Figures>,
}

/// Runs payments, each at its second, through a new house in memory, once for
/// each of `percents`. Everybody brings the least they need and so much of
/// what more it would take for nothing to wait. The seconds do not go back
/// and are all on one day.
///
/// A payment with a time to wait for is given then and never lapses, and the
/// first half of a trade is given with the second.
///
/// # Errors
///
/// Says which payment could not be given, by its place, and why.
pub fn plan(
    payments: &[(u64, Order)],
    assets: &BTreeSet<Ledger>,
    percents: &[u8],
) -> Result<Vec<Level>, Unplanned> {
    let payments = &due(payments)?;
    let ends = payments.iter().flat_map(|(_, _, o)| [o.name.party, o.to]);
    let parties: BTreeSet<u32> = ends.collect();
    let mut behind: BTreeMap<Ledger, Behind> = BTreeMap::new();
    for (_, _, order) in payments {
        let these = behind.entry(order.sum.asset).or_default();
        these.add(&[(order.name.party, order.to, order.sum.amount.into())]);
    }
    let run = |percent: &u8| {
        let house = House::new(CellId(1), parties.clone(), assets.clone());
        run(house, payments, &behind, *percent)
    };
    percents.iter().map(run).collect()
}

/// Why a plan could not be made.
#[derive(Debug)]
pub enum Unplanned {
    /// The payment at this place was refused.
    Refused(usize, Refusal),
    /// The payment at this place is half of a trade, and the other half is
    /// nowhere.
    Half(usize),
    /// The payment at this place is not due on the day of the first.
    Day(usize),
    /// The house failed.
    Failed(Failed),
}

/// When each payment is due, its place, and what is left of its terms.
type Due = (u64, usize, Order);

/// The payments in the sequence in which money is all they wait for.
fn due(payments: &[(u64, Order)]) -> Result<Vec<Due>, Unplanned> {
    let mut given: BTreeMap<Name, Order> = BTreeMap::new();
    let mut halves: BTreeMap<_, VecDeque<usize>> = BTreeMap::new();
    // By where it goes in the sequence, which for the first half of a trade
    // is where the second is.
    let mut all: BTreeMap<usize, (usize, u64, Order)> = BTreeMap::new();
    for (place, (second, order)) in payments.iter().enumerate() {
        match given.insert(order.name, *order) {
            Some(before) if before == *order => continue,
            Some(_) => return Err(Unplanned::Refused(place, Refusal::KeyTaken)),
            None => {}
        }
        let mut second = (u64::from(order.from) * 60).max(*second);
        if let Some(against) = order.against {
            let (from, to) = (order.name.party, order.to);
            let other = halves.get_mut(&(to, from, against, order.sum));
            if let Some(first) = other.and_then(VecDeque::pop_front) {
                if let Some(first) = all.get_mut(&first) {
                    second = second.max(first.1);
                    (first.0, first.1) = (place, second);
                }
            } else {
                let these = halves.entry((from, to, order.sum, against)).or_default();
                these.push_back(place);
            }
        }
        let order = Order {
            from: 0,
            till: None,
            ..*order
        };
        all.insert(place, (place, second, order));
    }
    if let Some(alone) = halves.values().flatten().min() {
        return Err(Unplanned::Half(*alone));
    }
    let mut sorted: Vec<(u64, usize, usize, Order)> = all
        .into_iter()
        .map(|(place, (turn, second, order))| (second, turn, place, order))
        .collect();
    sorted.sort_unstable_by_key(|(second, turn, place, _)| (*second, *turn, *place));
    let day = sorted.first().map_or(0, |(second, ..)| date_of(*second));
    if let Some(other) = sorted.iter().find(|(second, ..)| date_of(*second) != day) {
        return Err(Unplanned::Day(other.2));
    }
    let due = sorted.into_iter();
    Ok(due
        .map(|(second, _, place, order)| (second, place, order))
        .collect())
}

fn run(
    mut house: House,
    payments: &[Due],
    behind: &BTreeMap<Ledger, Behind>,
    percent: u8,
) -> Result<Level, Unplanned> {
    let failed = |e| Unplanned::Failed(Failed::Journal(e));
    let (mut books, _) = DurableBook::open(MemStorage::default()).map_err(failed)?;
    for command in house.open(books.book()) {
        books.submit(&command).map_err(failed)?;
    }
    let start = payments.first().map_or(0, |(second, ..)| *second);
    let told = house.time(&mut books, start).map_err(Unplanned::Failed)?;
    told.map_err(|why| Unplanned::Refused(0, why))?;
    let mut brought = BTreeMap::new();
    let mut key = 0;
    for (asset, behind) in behind {
        for (party, most) in &behind.most {
            let least = behind.now.get(party).copied().unwrap_or(0).max(0);
            let needs = least + (most - least) * i128::from(percent) / 100;
            let mut left = u128::try_from(needs).unwrap_or(0);
            let (party, asset) = (*party, *asset);
            // A day may take more than can be brought at once.
            while left > 0 {
                let amount = u64::try_from(left).unwrap_or(u64::MAX);
                let done = house.bring(&mut books, Name { party, key }, Sum { asset, amount });
                done.map_err(Unplanned::Failed)?
                    .map_err(|why| Unplanned::Refused(0, why))?;
                *brought.entry(asset).or_default() += u128::from(amount);
                left -= u128::from(amount);
                key += 1;
            }
        }
    }
    for (second, place, order) in payments {
        let refused = |why| Unplanned::Refused(*place, why);
        let told = house.time(&mut books, *second).map_err(Unplanned::Failed)?;
        told.map_err(refused)?;
        let done = house.pay(&mut books, order).map_err(Unplanned::Failed)?;
        done.map_err(refused)?;
    }
    let date = date_of(books.book().clock() / SECOND);
    Ok(Level {
        percent,
        brought,
        figures: figures(books.book(), &house, date),
    })
}
