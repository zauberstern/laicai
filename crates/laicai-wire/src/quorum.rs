//! When enough machines hold a record for it to count as kept.
//!
//! One machine takes the bookings and writes them down. Others hold
//! copies. A booking is acknowledged once the machines that have it on
//! their disks are, between them, enough; and what "enough" means is one
//! function, an [`Agreement`], so that it is a setting and not a design.
//! More than half of all machines is the usual meaning. `FlexiRaft` (Yao et
//! al., SIGMOD 2021) showed that it need not be the only one: with the
//! machines in groups, one per data centre, more than half of the first
//! machine's own group is enough to acknowledge, which keeps a booking
//! from waiting on a line between two cities, and the price is paid when
//! taking over, which then needs to hear from more machines.
//!
//! That price is the other half of this module. A machine may take over
//! only from a set of machines that every agreeing set has a member in:
//! then whatever was acknowledged is on at least one of them, and the
//! longest copy among them has it. [`may_take_over`] is that test, and it
//! is made from the same function, so the two cannot drift apart.
//!
//! Nothing here sends anything. It is arithmetic on who holds how much,
//! the same on every machine and in every test.

use std::collections::{BTreeMap, BTreeSet};

/// A machine. The one that takes bookings is [`FIRST`].
pub type Member = u16;

/// The machine that takes bookings.
pub const FIRST: Member = 0;

/// The machines, and which group each is in: a data centre, a city, a
/// room. Machines that were given no group are all in one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Members {
    groups: BTreeMap<Member, String>,
}

impl Members {
    /// The machines `groups` names, each with its group.
    pub fn new(groups: impl IntoIterator<Item = (Member, String)>) -> Members {
        Members {
            groups: groups.into_iter().collect(),
        }
    }

    /// Every machine.
    pub fn all(&self) -> impl Iterator<Item = Member> + '_ {
        self.groups.keys().copied()
    }

    /// How many there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.groups.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// The machines in the group `member` is in.
    fn beside(&self, member: Member) -> impl Iterator<Item = Member> + '_ {
        let group = self.groups.get(&member);
        self.groups
            .iter()
            .filter(move |(_, g)| Some(*g) == group)
            .map(|(m, _)| *m)
    }
}

/// Whether the machines in the set, of all the machines there are, are
/// enough between them. It must not turn false when a machine is added
/// to the set: [`may_take_over`] relies on it.
pub type Agreement = fn(&Members, &BTreeSet<Member>) -> bool;

fn more_than_half(of: impl Iterator<Item = Member>, have: &BTreeSet<Member>) -> bool {
    let (mut all, mut with) = (0usize, 0usize);
    for member in of {
        all += 1;
        with += usize::from(have.contains(&member));
    }
    2 * with > all
}

/// More than half of all machines.
#[must_use]
pub fn majority(members: &Members, have: &BTreeSet<Member>) -> bool {
    more_than_half(members.all(), have)
}

/// More than half of the machines in the first machine's own group,
/// wherever the others are: the `FlexiRaft` quorum for acknowledging within
/// one data centre.
#[must_use]
pub fn own_group(members: &Members, have: &BTreeSet<Member>) -> bool {
    more_than_half(members.beside(FIRST), have)
}

/// Every machine.
#[must_use]
pub fn everyone(members: &Members, have: &BTreeSet<Member>) -> bool {
    members.all().all(|member| have.contains(&member))
}

/// The agreement a setting names: `majority`, `group` or `all`.
#[must_use]
pub fn named(name: &str) -> Option<Agreement> {
    match name {
        "majority" => Some(majority),
        "group" => Some(own_group),
        "all" => Some(everyone),
        _ => None,
    }
}

/// Whether a machine that has heard from `reached` may take over: every
/// set of machines that is enough to acknowledge has a member among
/// them, so the longest copy among them holds all that was acknowledged.
#[must_use]
pub fn may_take_over(members: &Members, enough: Agreement, reached: &BTreeSet<Member>) -> bool {
    let unreached: BTreeSet<Member> = members.all().filter(|m| !reached.contains(m)).collect();
    !enough(members, &unreached)
}

/// How much of the journal and of the log a machine holds, in bytes.
pub type Held = (u64, u64);

/// What each machine is known to hold on its disk.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    held: BTreeMap<Member, Held>,
}

impl Progress {
    /// Nothing is known to be held anywhere.
    #[must_use]
    pub fn new() -> Progress {
        Progress::default()
    }

    /// Notes that `member` says it holds `held`. What a machine holds
    /// only grows, so word of less than it said before is old word, and
    /// is not taken.
    pub fn note(&mut self, member: Member, held: Held) {
        let known = self.held.entry(member).or_default();
        *known = (known.0.max(held.0), known.1.max(held.1));
    }

    /// Forgets `member`: a machine that came back says anew what it has.
    pub fn forget(&mut self, member: Member) {
        self.held.remove(&member);
    }

    /// What `member` is known to hold.
    #[must_use]
    pub fn of(&self, member: Member) -> Held {
        self.held.get(&member).copied().unwrap_or_default()
    }

    /// Whether the machines that hold at least `this` are enough.
    #[must_use]
    pub fn agreed_on(&self, members: &Members, enough: Agreement, this: Held) -> bool {
        let have = self
            .held
            .iter()
            .filter(|(_, held)| held.0 >= this.0 && held.1 >= this.1)
            .map(|(member, _)| *member)
            .collect();
        enough(members, &have)
    }

    /// The longest copy that enough machines hold. What a machine
    /// says it holds is a state the first machine was in, its journal
    /// and its log together, so of two copies one holds all the other
    /// does and there is a longest.
    #[must_use]
    pub fn agreed(&self, members: &Members, enough: Agreement) -> Held {
        let mut said: Vec<Held> = self.held.values().copied().collect();
        said.sort_unstable_by(|a, b| b.cmp(a));
        said.into_iter()
            .find(|held| self.agreed_on(members, enough, *held))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        Agreement, FIRST, Member, Members, Progress, everyone, majority, may_take_over, named,
        own_group,
    };

    /// Three machines here and two in another city.
    fn five() -> Members {
        Members::new((0..5).map(|m| (m, if m < 3 { "here" } else { "there" }.to_owned())))
    }

    fn set(of: &[Member]) -> BTreeSet<Member> {
        of.iter().copied().collect()
    }

    #[test]
    fn enough_is_what_the_setting_says() {
        let all = five();
        assert!(majority(&all, &set(&[0, 3, 4])));
        assert!(!majority(&all, &set(&[0, 1])));
        // Two of the three here are enough, whatever the other city has.
        assert!(own_group(&all, &set(&[0, 1])));
        assert!(own_group(&all, &set(&[1, 2])));
        assert!(!own_group(&all, &set(&[0, 3, 4])));
        assert!(everyone(&all, &set(&[0, 1, 2, 3, 4])));
        assert!(!everyone(&all, &set(&[0, 1, 2, 3])));
        assert!(named("majority").is_some() && named("group").is_some());
        assert!(named("all").is_some() && named("most").is_none());
        // Half is not more than half: two of four could be answered by
        // the other two.
        let four = Members::new((0..4).map(|m| (m, String::new())));
        assert!(!majority(&four, &set(&[0, 1])));
        assert!(majority(&four, &set(&[0, 1, 2])));
        // One machine alone agrees with itself, under any of them.
        let one = Members::new([(FIRST, String::new())]);
        for enough in [majority, own_group, everyone] {
            assert!(enough(&one, &set(&[FIRST])));
            assert!(!enough(&one, &set(&[])));
        }
    }

    #[test]
    fn what_is_agreed_is_the_longest_copy_that_enough_machines_hold() {
        let three = Members::new((0..3).map(|m| (m, String::new())));
        let mut progress = Progress::new();
        progress.note(0, (900, 500));
        assert_eq!(progress.agreed(&three, majority), (0, 0));
        progress.note(1, (700, 400));
        assert_eq!(progress.agreed(&three, majority), (700, 400));
        assert_eq!(progress.agreed(&three, everyone), (0, 0));
        // A flush can add to the log alone.
        progress.note(2, (700, 450));
        assert_eq!(progress.agreed(&three, majority), (700, 450));
        assert_eq!(progress.agreed(&three, everyone), (700, 400));
        // Old word does not take anything back.
        progress.note(2, (10, 10));
        assert_eq!(progress.of(2), (700, 450));
        // Both files have to be there for a record to be.
        assert!(progress.agreed_on(&three, majority, (700, 450)));
        assert!(!progress.agreed_on(&three, majority, (900, 450)));
        progress.forget(2);
        assert_eq!(progress.agreed(&three, majority), (700, 400));
    }

    /// Every set of machines out of five.
    fn sets() -> impl Iterator<Item = BTreeSet<Member>> {
        (0u16..32).map(|bits| (0..5).filter(|m| bits >> m & 1 == 1).collect())
    }

    #[test]
    fn whoever_may_take_over_has_all_that_was_acknowledged() {
        let all = five();
        let rules: [Agreement; 3] = [majority, own_group, everyone];
        for enough in rules {
            // Adding a machine never makes a set less than enough.
            for have in sets() {
                for more in sets().filter(|more| more.is_superset(&have)) {
                    assert!(!enough(&all, &have) || enough(&all, &more));
                }
            }
            for reached in sets() {
                let meets_all = sets()
                    .filter(|have| enough(&all, have))
                    .all(|have| !have.is_disjoint(&reached));
                assert_eq!(may_take_over(&all, enough, &reached), meets_all);
            }
            // Whatever the machines hold of one history: the longest
            // copy among any set that may take over holds all that is
            // agreed, in both files.
            let mut dice = 7u64;
            for _ in 0..500 {
                let mut progress = Progress::new();
                for member in 0..5 {
                    dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    // The state after so many flushes, some of which
                    // added to the log alone.
                    let flushes = (dice >> 40) % 9;
                    progress.note(member, (flushes / 2 * 100, flushes * 30));
                }
                let agreed = progress.agreed(&all, enough);
                assert!(progress.agreed_on(&all, enough, agreed));
                for reached in sets().filter(|r| may_take_over(&all, enough, r)) {
                    let longest = reached
                        .iter()
                        .map(|m| progress.of(*m))
                        .max()
                        .unwrap_or_default();
                    assert!(longest.0 >= agreed.0 && longest.1 >= agreed.1);
                }
            }
        }
        // Within one group two of three acknowledge; taking over then
        // needs two of those three, however many answer from elsewhere.
        assert!(!may_take_over(&all, own_group, &BTreeSet::from([0, 3, 4])));
        assert!(may_take_over(&all, own_group, &BTreeSet::from([1, 2])));
        assert!(may_take_over(&all, majority, &BTreeSet::from([2, 3, 4])));
        assert!(may_take_over(&all, everyone, &BTreeSet::from([4])));
    }
}
