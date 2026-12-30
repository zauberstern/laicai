//! Finds a row by an identifier that came in turn, without the index.
//!
//! A hash sends each new identifier to a far corner of the index, and the
//! book waits for that memory. Most callers count upwards: a market numbers
//! its transfers, a client its orders. Theirs are added to the end of a
//! list, which is at hand, and looked for backwards from there.

use core::cmp::Ordering;

use laicai_core::TransferId;

use crate::table::Rows;

/// Lanes that identifiers are sorted into by their upper half. A prime, so
/// that halves that differ only far up do not share one.
const LANES: u64 = 1021;

/// What the lanes know of an identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Known {
    /// It is in this row.
    Row(usize),
    /// It is greater than any before it in its lane, so nobody has it.
    New,
    /// It is in no lane. The index may have it.
    Elsewhere,
}

/// Every identifier that was greater than those before it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Turns {
    /// None until [`Turns::begin`].
    lanes: Vec<Lane>,
}

#[derive(Clone, Debug, Default)]
struct Lane {
    /// No identifier of this lane is greater, wherever it is kept.
    top: u128,
    /// The upper half of all in `ids`: that of the first to come. Any other
    /// goes to the index.
    upper: u64,
    /// The lower halves in rising order, each with its row.
    ids: Rows<(u64, u32)>,
}

fn halves(id: TransferId) -> (u64, u64) {
    let half = |n| u64::try_from(n & u128::from(u64::MAX)).expect("it is one half");
    (half(id.0 >> 64), half(id.0))
}

fn lane(upper: u64) -> usize {
    usize::try_from(upper % LANES).expect("it is below the count")
}

impl Turns {
    /// Whether there are lanes yet.
    pub(crate) fn begun(&self) -> bool {
        !self.lanes.is_empty()
    }

    /// Makes the lanes, given what the index has already.
    pub(crate) fn begin(&mut self, before: impl Iterator<Item = TransferId>) {
        self.lanes = vec![Lane::default(); lane(LANES - 1) + 1];
        for id in before {
            let top = &mut self.lanes[lane(halves(id).0)].top;
            *top = (*top).max(id.0);
        }
    }

    pub(crate) fn find(&self, id: TransferId) -> Known {
        let (upper, low) = halves(id);
        match self.lanes.get(lane(upper)) {
            Some(lane) if id.0 > lane.top => Known::New,
            Some(lane) if lane.upper == upper => {
                lane.find(low).map_or(Known::Elsewhere, Known::Row)
            }
            _ => Known::Elsewhere,
        }
    }

    /// No identifier with this upper half has a greater lower half. `None` if
    /// the lane cannot say, for another half has gone higher in it.
    pub(crate) fn highest_under(&self, upper: u64) -> Option<u64> {
        let (its, low) = halves(TransferId(self.lanes.get(lane(upper))?.top));
        match its.cmp(&upper) {
            Ordering::Less => Some(0),
            Ordering::Equal => Some(low),
            Ordering::Greater => None,
        }
    }

    /// Enters a new identifier and says whether it came in turn. If not, it
    /// belongs in the index.
    pub(crate) fn enter(&mut self, id: TransferId, row: u32) -> bool {
        let (upper, low) = halves(id);
        let Some(lane) = self.lanes.get_mut(lane(upper)) else {
            return false;
        };
        if id.0 <= lane.top {
            return false;
        }
        lane.top = id.0;
        if lane.ids.len() == 0 {
            lane.upper = upper;
        }
        let ours = lane.upper == upper;
        if ours {
            lane.ids.push((low, row));
        }
        ours
    }

    /// Takes out the last identifier entered, if it is in a lane.
    pub(crate) fn take_back(&mut self, id: TransferId, row: u32) -> bool {
        let (upper, low) = halves(id);
        let Some(lane) = self.lanes.get_mut(lane(upper)) else {
            return false;
        };
        let last = lane.ids.len().checked_sub(1).map(|at| lane.ids[at]);
        let ours = lane.upper == upper && last == Some((low, row));
        if ours {
            lane.ids.pop();
        }
        ours
    }
}

impl Lane {
    /// Steps back from the end, twice as far each time, and then halves what
    /// is left: what came lately is found at once.
    fn find(&self, low: u64) -> Option<usize> {
        let (mut from, mut end) = (self.ids.len(), self.ids.len());
        let mut step = 1;
        while from > 0 {
            from = from.saturating_sub(step);
            if self.ids[from].0 <= low {
                break;
            }
            end = from;
            step *= 2;
        }
        while end - from > 1 {
            let middle = usize::midpoint(from, end);
            if self.ids[middle].0 <= low {
                from = middle;
            } else {
                end = middle;
            }
        }
        let (found, row) = (from < end).then(|| self.ids[from])?;
        (found == low).then(|| usize::try_from(row).expect("it has 32 bits"))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::collections::btree_map::Entry;

    use proptest::prelude::*;

    use super::*;

    #[derive(Clone, Debug)]
    enum Step {
        /// An identifier this much above the last of its half, or below it.
        Next(u64, u64),
        Any(u64, u64),
        Undo,
    }

    /// Two of the halves share a lane.
    fn steps() -> impl Strategy<Value = Vec<Step>> {
        let upper = || prop::sample::select(vec![0, 1, 1 + LANES, u64::MAX]);
        let step = prop_oneof![
            6 => (upper(), 1..4_u64).prop_map(|(half, by)| Step::Next(half, by)),
            2 => (upper(), 0..300_u64).prop_map(|(half, low)| Step::Any(half, low)),
            1 => Just(Step::Undo),
        ];
        proptest::collection::vec(step, 0..400)
    }

    proptest! {
        #[test]
        fn lanes_and_an_index_know_what_a_map_knows(steps in steps(), late in 0..40_usize) {
            let mut turns = Turns::default();
            // Those in the index, all of them, and in what order they came.
            let mut index = BTreeMap::new();
            let mut model = BTreeMap::new();
            let mut order: Vec<TransferId> = Vec::new();
            let mut last = BTreeMap::new();
            for (n, step) in steps.into_iter().enumerate() {
                if n == late {
                    turns.begin(order.iter().copied());
                }
                let (upper, low) = match step {
                    Step::Next(upper, by) => (upper, last.get(&upper).unwrap_or(&0) + by),
                    Step::Any(upper, low) => (upper, low),
                    Step::Undo => {
                        if let Some(id) = order.pop() {
                            let row = u32::try_from(order.len()).unwrap();
                            let in_lane = turns.take_back(id, row);
                            prop_assert_eq!(in_lane, index.remove(&id).is_none());
                            model.remove(&id);
                        }
                        continue;
                    }
                };
                let id = TransferId(u128::from(upper) << 64 | u128::from(low));
                if let Entry::Vacant(place) = model.entry(id) {
                    let row = order.len();
                    if !turns.enter(id, u32::try_from(row).unwrap()) {
                        index.insert(id, row);
                    }
                    place.insert(row);
                    order.push(id);
                    last.insert(upper, low);
                }
                for upper in [0, 1, 1 + LANES, u64::MAX] {
                    if let Some(highest) = turns.highest_under(upper) {
                        let greater = |id: &&TransferId| {
                            let (its, low) = halves(**id);
                            its == upper && low > highest
                        };
                        prop_assert_eq!(model.keys().find(greater), None);
                    }
                    for low in (low.saturating_sub(5)..low + 5).chain([0, u64::MAX]) {
                        let id = TransferId(u128::from(upper) << 64 | u128::from(low));
                        let found = match turns.find(id) {
                            Known::Row(row) => Some(row),
                            Known::New => None,
                            Known::Elsewhere => index.get(&id).copied(),
                        };
                        prop_assert_eq!(found, model.get(&id).copied());
                    }
                }
            }
        }
    }
}
