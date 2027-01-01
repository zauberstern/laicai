//! Who owns what, through whom: a family's holding company, foundation and
//! trusts, and the shares they hold of each other. No entity owns itself at
//! any remove, and none is owned more than once over.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{CellId, IssuerId, Ppb, Rounding, money::div_round};

use crate::view::Scaled;

/// Why an ownership structure was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstateError {
    /// An entity owns itself, directly or through others.
    Circular(CellId),
    /// A stake is negative or above the whole.
    BadStake {
        /// The owner.
        owner: CellId,
        /// What it is said to own.
        owned: CellId,
    },
    /// The stakes in one entity add up to more than all of it.
    OwnedTwice(CellId),
}

/// A validated ownership structure over cells.
#[derive(Clone, Debug, Default)]
pub struct Estate {
    /// What each owner holds, and how much of it.
    stakes: BTreeMap<CellId, Vec<(CellId, Ppb)>>,
    /// Every entity, owned before owner.
    order: Vec<CellId>,
}

impl Estate {
    /// Validates `stakes`: for each owner, the entities it holds a share of.
    ///
    /// # Errors
    ///
    /// See [`EstateError`].
    pub fn build(stakes: BTreeMap<CellId, Vec<(CellId, Ppb)>>) -> Result<Estate, EstateError> {
        let mut owned_in_total: BTreeMap<CellId, i64> = BTreeMap::new();
        for (owner, held) in &stakes {
            for (owned, stake) in held {
                if stake.0 < 0 || *stake > Ppb::ONE {
                    return Err(EstateError::BadStake {
                        owner: *owner,
                        owned: *owned,
                    });
                }
                let total = owned_in_total.entry(*owned).or_default();
                *total += stake.0;
                if *total > Ppb::ONE.0 {
                    return Err(EstateError::OwnedTwice(*owned));
                }
            }
        }
        let order = owned_first(&stakes)?;
        Ok(Estate { stakes, order })
    }

    /// Every entity the structure mentions.
    pub fn entities(&self) -> impl Iterator<Item = CellId> + '_ {
        self.order.iter().copied()
    }

    /// The share of `target` that `owner` holds through every path, as an
    /// exact fraction would give it, rounded once per level.
    #[must_use]
    pub fn effective(&self, owner: CellId, target: CellId) -> Ppb {
        let all = self.effective_in_all(owner);
        all.get(&target).copied().unwrap_or(Ppb(0))
    }

    /// What `owner` owns in the end of itself, which is all, and of every
    /// entity it holds something of, through whichever chains.
    #[must_use]
    pub fn effective_in_all(&self, owner: CellId) -> BTreeMap<CellId, Ppb> {
        let mut share: BTreeMap<CellId, i128> = BTreeMap::from([(owner, i128::from(Ppb::ONE.0))]);
        // Owners come after what they own in `order`, so walk it backwards.
        for entity in self.order.iter().rev() {
            let Some(of_entity) = share.get(entity).copied() else {
                continue;
            };
            for (child, stake) in self.stakes.get(entity).into_iter().flatten() {
                *share.entry(*child).or_default() += scale(of_entity, *stake);
            }
        }
        share
            .into_iter()
            .map(|(entity, held)| (entity, Ppb(i64::try_from(held).unwrap_or(i64::MAX))))
            .collect()
    }

    /// Exposure of every entity including what it holds through others, given
    /// each entity's `own`.
    ///
    /// Each stake rounds once, half to even, at a billionth of a cent, so a
    /// figure is within one such unit per issuer and level. Where everything
    /// is wholly owned the parts add up exactly.
    #[must_use]
    pub fn consolidated(
        &self,
        own: &BTreeMap<CellId, BTreeMap<IssuerId, Scaled>>,
    ) -> BTreeMap<CellId, BTreeMap<IssuerId, Scaled>> {
        let mut all: BTreeMap<CellId, BTreeMap<IssuerId, Scaled>> = BTreeMap::new();
        let known: BTreeSet<CellId> = self.order.iter().chain(own.keys()).copied().collect();
        let standalone = known.iter().filter(|c| !self.order.contains(c));
        for entity in standalone.chain(&self.order) {
            let mut total = own.get(entity).cloned().unwrap_or_default();
            for (child, stake) in self.stakes.get(entity).into_iter().flatten() {
                for (issuer, amount) in all.get(child).into_iter().flatten() {
                    *total.entry(*issuer).or_default() += scale(*amount, *stake);
                }
            }
            total.retain(|_, amount| *amount != 0);
            all.insert(*entity, total);
        }
        all
    }

    /// For every entity, whoever controls it: together with the entities they
    /// already control, they hold more than half. Sixty percent of a firm
    /// with sixty percent of another controls both, though the share of the
    /// second is 36. [`Estate::effective`] has the shares; neither contains
    /// the other.
    pub fn controllers(&self) -> BTreeMap<CellId, Vec<CellId>> {
        let half = Ppb::ONE.0 / 2;
        let mut all: BTreeMap<CellId, Vec<CellId>> = BTreeMap::new();
        for owner in self.stakes.keys() {
            // What they have a say over in each entity, until nothing is
            // added. Each entity is taken in once.
            let mut say: BTreeMap<CellId, i64> = BTreeMap::new();
            let mut theirs = BTreeSet::from([*owner]);
            let mut open = vec![*owner];
            while let Some(entity) = open.pop() {
                for (child, stake) in self.stakes.get(&entity).into_iter().flatten() {
                    let say = say.entry(*child).or_default();
                    *say += stake.0;
                    if *say > half && theirs.insert(*child) {
                        open.push(*child);
                    }
                }
            }
            theirs.remove(owner);
            for entity in theirs {
                all.entry(entity).or_default().push(*owner);
            }
        }
        all
    }

    /// Every entity that somebody holds part of, and the part that is held.
    pub fn held(&self) -> BTreeMap<CellId, Ppb> {
        let mut all: BTreeMap<CellId, Ppb> = BTreeMap::new();
        for (child, stake) in self.stakes.values().flatten() {
            all.entry(*child).or_insert(Ppb::ZERO).0 += stake.0;
        }
        all
    }

    /// Who holds any part of an entity directly.
    pub fn owners(&self) -> impl Iterator<Item = CellId> + '_ {
        self.stakes.keys().copied()
    }
}

fn scale(amount: i128, stake: Ppb) -> i128 {
    div_round(
        amount * i128::from(stake.0),
        i128::from(Ppb::ONE.0),
        Rounding::HalfEven,
    )
}

/// Entities ordered so that each comes after everything it owns.
fn owned_first(stakes: &BTreeMap<CellId, Vec<(CellId, Ppb)>>) -> Result<Vec<CellId>, EstateError> {
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        Open,
        Done,
    }
    let mut marks: BTreeMap<CellId, Mark> = BTreeMap::new();
    let mut order = Vec::new();
    // An explicit stack: a structure a hundred thousand entities deep must
    // not overflow ours.
    for root in stakes.keys() {
        let mut stack = vec![(*root, 0usize)];
        while let Some((entity, next)) = stack.pop() {
            if next == 0 {
                match marks.get(&entity) {
                    Some(Mark::Done) => continue,
                    Some(Mark::Open) => return Err(EstateError::Circular(entity)),
                    None => {
                        marks.insert(entity, Mark::Open);
                    }
                }
            }
            let Some((child, _)) = stakes.get(&entity).and_then(|held| held.get(next)) else {
                marks.insert(entity, Mark::Done);
                order.push(entity);
                continue;
            };
            stack.push((entity, next + 1));
            match marks.get(child) {
                Some(Mark::Open) => return Err(EstateError::Circular(*child)),
                Some(Mark::Done) => {}
                None => stack.push((*child, 0)),
            }
        }
    }
    Ok(order)
}
