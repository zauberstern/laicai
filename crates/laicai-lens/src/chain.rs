//! Prices, the values made from them and the returns made from those,
//! kept and brought forward as one chain.
//!
//! A client's value on a day is made from the book and that day's prices,
//! and a return is made from the values, each day linked to the one
//! before. Worked out afresh for every question, that is every holding
//! on every day, every time. Kept, most questions cost nothing, and a
//! correction costs what it touches: a price replaced for one old day
//! changes that client's value on the days until the security's next
//! price, and the return from the first of those days on.
//!
//! There are three ways to bring a client's days forward, and which is
//! cheapest depends on what changed. The few days that may differ can be
//! valued one at a time, each from the start of the book. All days can
//! be valued in one sweep, which carries every balance along and so pays
//! for the book's length once and not once per day; what comes out is
//! then compared with what was kept, so that the return is linked again
//! only from the first day that differs. Or the sweep's result is taken
//! as it is and the whole return linked again, which is cheapest when
//! the first day is among those touched and the comparison could save
//! nothing.
//!
//! The choice is made for the chain and not for each view on its own,
//! after Enzyme (Yadav et al., SIGMOD 2026): what the values pass on
//! decides what the return has to redo, so the cost of a way is what it
//! costs at both. Changes are not acted on as they come. They wait until
//! somebody asks, and are then taken together, so ten corrections of one
//! day value it once. And the estimates learn: each way's count of what
//! valuing really took is held against what was estimated, and the next
//! estimate is scaled by it. Work is counted, never timed, so the same
//! history gives the same choices on every machine.
//!
//! Whichever way is chosen, what is kept afterwards is what working it
//! all out afresh would give. That is the one thing this module has to
//! be right about, and its tests hold each way against the others.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{CellId, Digest};

use crate::returns::{self, Day, Growth, Timing, Unmeasured};

/// What a portfolio was worth at one close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    /// The value, in minor units.
    pub value: i128,
    /// Money that came (positive) or went (negative) that day.
    pub flow: i128,
    /// How many holdings were valued at an earlier day's price.
    pub carried: usize,
}

/// A day's value, or why the day could not be valued.
pub type Valued = Result<Point, String>;

/// The return from the first kept day to the close of a later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// The first day: nothing has grown yet.
    Start,
    /// What the portfolio grew by up to this day.
    Grown(Growth),
    /// A return cannot be measured through this day, or one before it.
    Unmeasured(Unmeasured),
    /// This day, or one before it, has no value.
    Unvalued,
}

/// How a client's days were brought forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Nothing had changed, and nothing was done.
    Kept,
    /// The days that might differ were valued, each by itself.
    Patched,
    /// Every day was valued in one sweep and compared with what was
    /// kept.
    Swept,
    /// Every day was valued in one sweep and the return linked anew.
    Rebuilt(Why),
}

/// Why everything was done again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Nothing was kept for this client yet.
    First,
    /// What a value means has changed: an exchange rate, the day the
    /// books open, a security's currency.
    Definition,
    /// It was the least work.
    Cheapest,
}

/// How the days handed to a valuer are to be valued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Each day by itself, from the start of the book.
    Each,
    /// All of them in order, carrying the balances along.
    Sweep,
}

/// What the parts of a refresh cost, in units of one balance read.
#[derive(Clone, Copy, Debug)]
pub struct Costs {
    /// Getting ready to value days one at a time.
    pub patch_overhead: u64,
    /// Getting ready to sweep.
    pub sweep_overhead: u64,
    /// Linking one day's return to the day before.
    pub link: u64,
    /// Comparing one day with what was kept for it.
    pub compare: u64,
}

impl Default for Costs {
    fn default() -> Costs {
        Costs {
            patch_overhead: 16,
            sweep_overhead: 64,
            link: 4,
            compare: 1,
        }
    }
}

/// What is known of a client's days when they are to be brought forward.
#[derive(Clone, Copy, Debug)]
pub struct Change<'a> {
    /// What a value means now. Nothing kept under another meaning is
    /// used.
    pub definition: Digest,
    /// When within its day money that came or went is counted.
    pub timing: Timing,
    /// The days there is a value for now.
    pub days: &'a BTreeSet<u32>,
    /// Stretches of days, first and last included, whose value may have
    /// changed since the last refresh.
    pub touched: &'a [(u32, u32)],
    /// How many balances a day's value is made of.
    pub series: u64,
    /// How many movements those balances have between them.
    pub movements: u64,
}

/// What a refresh did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refreshed {
    /// The way that was chosen.
    pub way: Way,
    /// What it was expected to cost.
    pub estimated: u64,
    /// What it did cost.
    pub counted: u64,
    /// How many days were valued.
    pub valued: usize,
    /// How many days had their return linked again.
    pub relinked: usize,
}

/// What valuing has cost so far, against what was estimated.
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    estimated: u64,
    counted: u64,
}

impl Seen {
    /// `estimate`, corrected by how estimates have turned out, and by
    /// no more than four times either way. The history is every
    /// client's: one whose days are refused at the first balance reads
    /// next to nothing, and must not make valuing look free for all.
    fn scale(self, estimate: u64) -> u64 {
        if self.estimated == 0 {
            return estimate;
        }
        let scaled = u128::from(estimate) * u128::from(self.counted) / u128::from(self.estimated);
        u64::try_from(scaled)
            .unwrap_or(u64::MAX)
            .clamp(estimate / 4, estimate.saturating_mul(4))
    }

    fn note(&mut self, estimated: u64, counted: u64) {
        self.estimated = self.estimated.saturating_add(estimated);
        self.counted = self.counted.saturating_add(counted);
        // Old history counts for less and less.
        if self.estimated > 1 << 40 || self.counted > 1 << 40 {
            self.estimated /= 2;
            self.counted /= 2;
        }
    }
}

#[derive(Clone, Debug)]
struct Cell {
    definition: Digest,
    timing: Timing,
    days: BTreeMap<u32, Valued>,
    links: BTreeMap<u32, Link>,
}

/// The kept values and returns of every client asked about so far.
#[derive(Clone, Debug, Default)]
pub struct Chain {
    cells: BTreeMap<CellId, Cell>,
    each: Seen,
    sweep: Seen,
}

/// A way, what it is expected to cost, and what it would have to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The way.
    pub way: Way,
    /// Its expected cost.
    pub estimated: u64,
    /// The part of that cost that is reading balances and movements,
    /// before any correction by history.
    valuing: u64,
    /// The days to value one at a time, for [`Way::Patched`].
    need: Vec<u32>,
}

impl Chain {
    /// A chain with nothing kept.
    #[must_use]
    pub fn new() -> Chain {
        Chain::default()
    }

    /// Chooses how to bring `cell` forward. What must be done again for
    /// the figures to be right comes first, then cost.
    #[must_use]
    pub fn plan(&self, cell: CellId, change: &Change<'_>, costs: Costs) -> Plan {
        let all = change.days.len() as u64;
        // Getting ready costs what it costs. What is learned is how
        // much reading the valuing itself takes.
        let sweeping = all
            .saturating_mul(change.series)
            .saturating_add(change.movements);
        let sweep = costs
            .sweep_overhead
            .saturating_add(self.sweep.scale(sweeping));
        let rebuilt = |why| Plan {
            way: Way::Rebuilt(why),
            estimated: sweep.saturating_add(all.saturating_mul(costs.link)),
            valuing: sweeping,
            need: Vec::new(),
        };
        let Some(kept) = self.cells.get(&cell) else {
            return rebuilt(Why::First);
        };
        if kept.definition != change.definition {
            return rebuilt(Why::Definition);
        }
        let need: Vec<u32> = change
            .days
            .iter()
            .copied()
            .filter(|day| {
                !kept.days.contains_key(day)
                    || change
                        .touched
                        .iter()
                        .any(|(first, last)| (first..=last).contains(&day))
            })
            .collect();
        // The first place in the new order of days from which the return
        // may differ.
        let place = |day: u32| change.days.range(..day).count() as u64;
        let mut first = need.first().map_or(all, |day| place(*day));
        if let Some(gone) = kept.days.keys().find(|day| !change.days.contains(day)) {
            first = first.min(place(*gone));
        }
        if kept.timing != change.timing {
            first = 0;
        }
        if need.is_empty() && first == all && kept.days.len() == change.days.len() {
            return Plan {
                way: Way::Kept,
                estimated: 0,
                valuing: 0,
                need,
            };
        }
        let linking = (all - first).saturating_mul(costs.link);
        // A day valued by itself reads every balance from its beginning:
        // half of all movements, for a day in the middle.
        let patching =
            (need.len() as u64).saturating_mul(change.series.saturating_add(change.movements / 2));
        let patched = costs
            .patch_overhead
            .saturating_add(self.each.scale(patching))
            .saturating_add(linking);
        let swept = sweep
            .saturating_add(all.saturating_mul(costs.compare))
            .saturating_add(linking);
        let anew = rebuilt(Why::Cheapest);
        if patched <= swept && patched <= anew.estimated {
            Plan {
                way: Way::Patched,
                estimated: patched,
                valuing: patching,
                need,
            }
        } else if swept <= anew.estimated {
            Plan {
                way: Way::Swept,
                estimated: swept,
                valuing: sweeping,
                need: Vec::new(),
            }
        } else {
            anew
        }
    }

    /// Brings `cell` forward the cheapest way that is right. `value` is
    /// asked for the days to be valued, oldest first, and answers with
    /// their values in that order and with how many balances and
    /// movements it read to make them.
    pub fn refresh(
        &mut self,
        cell: CellId,
        change: &Change<'_>,
        costs: Costs,
        mut value: impl FnMut(Method, &[u32]) -> (Vec<Valued>, u64),
    ) -> Refreshed {
        let plan = self.plan(cell, change, costs);
        let days: Vec<u32> = change.days.iter().copied().collect();
        let mut done = Refreshed {
            way: plan.way,
            estimated: plan.estimated,
            counted: 0,
            valued: 0,
            relinked: 0,
        };
        if plan.way == Way::Kept {
            return done;
        }
        let kept = self.cells.entry(cell).or_insert_with(|| Cell {
            definition: change.definition,
            timing: change.timing,
            days: BTreeMap::new(),
            links: BTreeMap::new(),
        });
        // From which place in `days` the return is linked again.
        let mut from = days.len();
        if kept.timing != change.timing {
            from = 0;
        }
        let asked = if plan.way == Way::Patched {
            plan.need.as_slice()
        } else {
            days.as_slice()
        };
        let (values, work) = value(
            if plan.way == Way::Patched {
                Method::Each
            } else {
                Method::Sweep
            },
            asked,
        );
        done.valued = asked.len();
        done.counted = work;
        let fresh = asked.iter().copied().zip(values);
        match plan.way {
            Way::Kept => {}
            Way::Patched => {
                if !asked.is_empty() {
                    self.each.note(plan.valuing, work);
                }
                let gone: Vec<u32> = kept
                    .days
                    .keys()
                    .copied()
                    .filter(|day| !change.days.contains(day))
                    .collect();
                for day in gone {
                    kept.days.remove(&day);
                    kept.links.remove(&day);
                    from = from.min(days.partition_point(|d| *d < day));
                }
                for (day, value) in fresh {
                    if kept.days.get(&day) != Some(&value) {
                        kept.days.insert(day, value);
                        from = from.min(days.partition_point(|d| *d < day));
                    }
                }
            }
            Way::Swept => {
                if !asked.is_empty() {
                    self.sweep.note(plan.valuing, work);
                }
                let fresh: BTreeMap<u32, Valued> = fresh.collect();
                let differs = fresh
                    .iter()
                    .zip(kept.days.iter().map(Some).chain(std::iter::repeat(None)))
                    .position(|(new, old)| Some(new) != old);
                done.counted = done
                    .counted
                    .saturating_add((days.len() as u64).saturating_mul(costs.compare));
                from = from.min(differs.unwrap_or(days.len()));
                kept.links.retain(|day, _| fresh.contains_key(day));
                kept.days = fresh;
            }
            Way::Rebuilt(_) => {
                if !asked.is_empty() {
                    self.sweep.note(plan.valuing, work);
                }
                kept.days = fresh.collect();
                kept.links.clear();
                from = 0;
            }
        }
        kept.definition = change.definition;
        kept.timing = change.timing;
        done.relinked = relink(kept, &days, from);
        done.counted = done
            .counted
            .saturating_add((done.relinked as u64).saturating_mul(costs.link));
        done
    }

    /// The kept days of `cell` from `from` to `to`, both included, oldest
    /// first.
    pub fn days(&self, cell: CellId, from: u32, to: u32) -> impl Iterator<Item = (u32, &Valued)> {
        let within = (from <= to)
            .then(|| self.cells.get(&cell))
            .flatten()
            .map(|kept| kept.days.range(from..=to));
        within
            .into_iter()
            .flatten()
            .map(|(day, value)| (*day, value))
    }

    /// The first day kept for `cell`.
    #[must_use]
    pub fn first(&self, cell: CellId) -> Option<u32> {
        self.cells
            .get(&cell)
            .and_then(|kept| kept.days.keys().next().copied())
    }

    /// The return of `cell` from its first kept day to the close of
    /// `day`, with money counted at `timing`; `None` if that is not what
    /// is kept.
    #[must_use]
    pub fn link(&self, cell: CellId, day: u32, timing: Timing) -> Option<Link> {
        self.cells
            .get(&cell)
            .filter(|kept| kept.timing == timing)
            .and_then(|kept| kept.links.get(&day).copied())
    }

    /// Forgets what is kept for `cell`.
    pub fn forget(&mut self, cell: CellId) {
        self.cells.remove(&cell);
    }
}

/// Links the return of `days` again from the place `from`, and says how
/// many days that was.
fn relink(kept: &mut Cell, days: &[u32], from: usize) -> usize {
    for place in from..days.len() {
        let day = days[place];
        let value = |day: &u32| kept.days.get(day).and_then(|v| v.as_ref().ok()).copied();
        let link = match place.checked_sub(1).map(|before| days[before]) {
            None => value(&day).map_or(Link::Unvalued, |_| Link::Start),
            Some(before) => {
                let so_far = kept.links.get(&before).copied().unwrap_or(Link::Unvalued);
                match (so_far, value(&before), value(&day)) {
                    // The first thing in the way of a return stays in
                    // its way.
                    (Link::Unmeasured(_) | Link::Unvalued, _, _) => so_far,
                    (Link::Start | Link::Grown(_), Some(b), Some(a)) => {
                        let grown = match so_far {
                            Link::Grown(growth) => growth,
                            _ => Growth::NONE,
                        };
                        let at = |day: u32, p: Point| Day {
                            day,
                            value: p.value,
                            flow: p.flow,
                        };
                        match returns::link(grown, at(before, b), at(day, a), kept.timing) {
                            Ok(growth) => Link::Grown(growth),
                            Err(why) => Link::Unmeasured(why),
                        }
                    }
                    _ => Link::Unvalued,
                }
            }
        };
        kept.links.insert(day, link);
    }
    days.len().saturating_sub(from)
}

#[cfg(test)]
#[allow(
    clippy::inconsistent_digit_grouping,
    reason = "days read best as year_month_day"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use laicai_core::{CellId, Digest};

    use super::{Chain, Change, Costs, Link, Method, Plan, Point, Valued, Way, Why};
    use crate::returns::{Day, Timing, time_weighted};

    const CELL: CellId = CellId(1);

    fn change<'a>(days: &'a BTreeSet<u32>, touched: &'a [(u32, u32)]) -> Change<'a> {
        Change {
            definition: Digest::ZERO,
            timing: Timing::Close,
            days,
            touched,
            series: 8,
            movements: 40,
        }
    }

    /// A chain that has kept `days`, each worth its own number.
    fn kept(days: &BTreeSet<u32>) -> Chain {
        let mut chain = Chain::new();
        chain.refresh(CELL, &change(days, &[]), Costs::default(), |_, asked| {
            // The sweep took what it was expected to.
            let work = asked.len() as u64 * 8 + 40;
            (
                asked
                    .iter()
                    .map(|day| Ok(worth(i128::from(*day))))
                    .collect(),
                work,
            )
        });
        chain
    }

    fn worth(value: i128) -> Point {
        Point {
            value,
            flow: 0,
            carried: 0,
        }
    }

    fn way(plan: &Plan) -> Way {
        plan.way
    }

    #[test]
    fn what_must_be_done_again_comes_before_what_is_cheap() {
        let days: BTreeSet<u32> = (1..=50).collect();
        let nothing = Chain::new();
        let first = nothing.plan(CELL, &change(&days, &[]), Costs::default());
        assert_eq!(way(&first), Way::Rebuilt(Why::First));

        let chain = kept(&days);
        let same = chain.plan(CELL, &change(&days, &[]), Costs::default());
        assert_eq!((way(&same), same.estimated), (Way::Kept, 0));
        let other = Change {
            definition: Digest([7; 32]),
            ..change(&days, &[])
        };
        let meant = chain.plan(CELL, &other, Costs::default());
        assert_eq!(way(&meant), Way::Rebuilt(Why::Definition));
    }

    #[test]
    fn the_way_is_chosen_by_what_values_and_return_cost_together() {
        let days: BTreeSet<u32> = (1..=50).collect();
        let chain = kept(&days);
        let plan =
            |touched: &[(u32, u32)]| chain.plan(CELL, &change(&days, touched), Costs::default());
        // One day in fifty: value it, and link from it on.
        let one = plan(&[(40, 40)]);
        assert_eq!(way(&one), Way::Patched);
        assert_eq!(one.estimated, 16 + (8 + 20) + 11 * 4);
        // The later two fifths: one sweep is less than twenty days each
        // from the start, and comparing what it gives with what was kept
        // saves linking the thirty days before them again.
        let late = plan(&[(31, u32::MAX)]);
        assert_eq!(way(&late), Way::Swept);
        assert_eq!(late.estimated, 64 + 50 * 8 + 40 + 50 + 20 * 4);
        // All days: there is nothing a comparison could save.
        let all = plan(&[(1, u32::MAX)]);
        assert_eq!(way(&all), Way::Rebuilt(Why::Cheapest));
        assert_eq!(all.estimated, 64 + 50 * 8 + 40 + 50 * 4);
    }

    #[test]
    fn an_estimate_is_corrected_by_how_estimates_turned_out() {
        let days: BTreeSet<u32> = (1..=50).collect();
        let touched = [(31, 40)];
        let mut chain = kept(&days);
        let before = chain.plan(CELL, &change(&days, &touched), Costs::default());
        assert_eq!(way(&before), Way::Patched);
        // Valuing days one at a time has cost three times what was
        // thought: these days lie late, where the book is long.
        for _ in 0..4 {
            chain.refresh(
                CELL,
                &change(&days, &[(50, 50)]),
                Costs::default(),
                |method, asked| {
                    assert_eq!(method, Method::Each);
                    (
                        asked
                            .iter()
                            .map(|day| Ok(worth(i128::from(*day))))
                            .collect(),
                        3 * 28,
                    )
                },
            );
        }
        let after = chain.plan(CELL, &change(&days, &touched), Costs::default());
        assert_eq!(way(&after), Way::Swept);
    }

    #[test]
    fn valuing_that_read_next_to_nothing_does_not_make_valuing_free() {
        let days: BTreeSet<u32> = (1..=50).collect();
        let mut chain = Chain::new();
        // Every day of this client was refused at its first balance.
        chain.refresh(CELL, &change(&days, &[]), Costs::default(), |_, asked| {
            (asked.iter().map(|_| Err("no rate".into())).collect(), 1)
        });
        // And a client with movements and no day to value notes nothing.
        chain.refresh(
            CellId(2),
            &change(&BTreeSet::new(), &[]),
            Costs::default(),
            |_, _| (Vec::new(), 0),
        );
        // A sweep is thought a quarter of what it was, and no less: five
        // days are still cheaper valued one at a time.
        let plan = chain.plan(CELL, &change(&days, &[(31, 35)]), Costs::default());
        assert_eq!(way(&plan), Way::Patched);
        let late = chain.plan(CELL, &change(&days, &[(31, u32::MAX)]), Costs::default());
        assert_eq!(late.estimated, 64 + (50 * 8 + 40) / 4 + 50 + 20 * 4);
    }

    /// A small generator, so that the same test runs the same everywhere.
    struct Dice(u64);

    impl Dice {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (self.0 >> 33) % n
        }
    }

    /// The return up to each day, linked from nothing.
    fn linked(truth: &BTreeMap<u32, Valued>, timing: Timing) -> BTreeMap<u32, Link> {
        let mut days = Vec::new();
        let mut out = BTreeMap::new();
        let mut stuck = None;
        for (day, value) in truth {
            let link = match (stuck, value) {
                (Some(link), _) => link,
                (None, Err(_)) => Link::Unvalued,
                (None, Ok(point)) => {
                    days.push(Day {
                        day: *day,
                        value: point.value,
                        flow: point.flow,
                    });
                    match time_weighted(&days, timing) {
                        _ if days.len() == 1 => Link::Start,
                        Ok(growth) => Link::Grown(growth),
                        Err(why) => Link::Unmeasured(why),
                    }
                }
            };
            if matches!(link, Link::Unvalued | Link::Unmeasured(_)) {
                stuck = Some(link);
            }
            out.insert(*day, link);
        }
        out
    }

    #[test]
    fn whichever_way_is_chosen_what_is_kept_is_what_working_it_out_afresh_gives() {
        let mut dice = Dice(2026);
        let mut truth: BTreeMap<u32, Valued> = BTreeMap::new();
        let mut chain = Chain::new();
        let mut ways = BTreeSet::new();
        let mut timing = Timing::Close;
        for round in 0..3000 {
            // Some days come, go or change; the stretches say where.
            let mut touched = Vec::new();
            for _ in 0..dice.below(4) {
                let day = 2025_01_01 + u32::try_from(dice.below(40)).unwrap();
                match dice.below(10) {
                    0 => {
                        truth.remove(&day);
                    }
                    1 => {
                        truth.insert(day, Err("no price".into()));
                    }
                    // Now and then a day worth nothing or less, which
                    // no return is measured through.
                    2 => {
                        truth.insert(day, Ok(worth(i128::from(dice.below(3)) - 1)));
                    }
                    _ => {
                        let point = Point {
                            value: 1000 + i128::from(dice.below(500)),
                            flow: i128::from(dice.below(3)) * 50 - 50,
                            carried: 0,
                        };
                        truth.insert(day, Ok(point));
                    }
                }
                // A stretch may say more than changed, never less.
                touched.push((day, day + u32::try_from(dice.below(3)).unwrap()));
            }
            if dice.below(50) == 0 {
                timing = Timing::Open;
            }
            let days: BTreeSet<u32> = truth.keys().copied().collect();
            let change = Change {
                definition: if round < 1500 {
                    Digest::ZERO
                } else {
                    Digest([1; 32])
                },
                timing,
                days: &days,
                touched: &touched,
                series: 1 + dice.below(4),
                movements: dice.below(200),
            };
            // Overheads that make each way the cheapest now and then.
            let costs = Costs {
                patch_overhead: dice.below(400),
                sweep_overhead: dice.below(400),
                link: 1 + dice.below(6),
                compare: dice.below(30),
            };
            let before: BTreeSet<u32> = chain.days(CELL, 0, u32::MAX).map(|(day, _)| day).collect();
            let done = chain.refresh(CELL, &change, costs, |method, asked| {
                if method == Method::Each {
                    // Only a day that is new or touched is valued.
                    for day in asked {
                        let within = touched.iter().any(|(a, b)| (a..=b).contains(&day));
                        assert!(
                            within || !before.contains(day),
                            "{day} was valued for nothing"
                        );
                    }
                }
                (asked.iter().map(|day| truth[day].clone()).collect(), 1)
            });
            ways.insert(match done.way {
                Way::Kept => 0,
                Way::Patched => 1,
                Way::Swept => 2,
                Way::Rebuilt(_) => 3,
            });
            let now: BTreeMap<u32, Valued> = chain
                .days(CELL, 0, u32::MAX)
                .map(|(day, value)| (day, value.clone()))
                .collect();
            assert_eq!(now, truth, "round {round}, {:?}", done.way);
            for (day, link) in linked(&truth, timing) {
                assert_eq!(
                    chain.link(CELL, day, timing),
                    Some(link),
                    "round {round}, {day}"
                );
            }
            let late = truth.keys().next_back().map_or(0, |day| day + 1);
            assert_eq!(chain.link(CELL, late, timing), None);
        }
        // Each of the four ways was taken.
        assert_eq!(ways.len(), 4);
    }
}
