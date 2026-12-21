//! The same exposure, cut another way.
//!
//! Look-through ends at issuers. People then ask what that is by country,
//! by sector, by currency, and for currency they want it after hedges. All
//! of these are regroupings of the issuer figures, so they inherit its
//! exactness: the parts of a slice add up to what was sliced, and what
//! nobody has classified is a bucket of its own, never spread over the
//! others to make a tidier chart.

use std::collections::BTreeMap;

use laicai_core::IssuerId;

use crate::view::Scaled;

/// Exposure grouped under labels of type `K`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slice<K> {
    /// Exposure under each label. Labels with nothing under them are absent.
    pub parts: BTreeMap<K, Scaled>,
    /// Exposure to issuers nobody has labelled, and to holdings the graph
    /// could not place at all.
    pub unclassified: Scaled,
}

impl<K: Ord + Clone> Slice<K> {
    /// Everything in the slice. Equal to the sum of what was sliced.
    #[must_use]
    pub fn total(&self) -> Scaled {
        self.parts.values().sum::<Scaled>() + self.unclassified
    }

    /// The slice after hedges. A hedge moves exposure from one label to
    /// another and changes no total: a forward selling dollars for euros
    /// takes its notional out of the dollar bucket and puts it in the euro
    /// one. A bucket may go negative; an over-hedged currency is a fact
    /// worth seeing.
    #[must_use]
    pub fn hedged(mut self, hedges: &[Hedge<K>]) -> Slice<K> {
        for hedge in hedges {
            let from = self.parts.entry(hedge.from.clone()).or_default();
            *from = from.saturating_sub(hedge.amount);
            let to = self.parts.entry(hedge.to.clone()).or_default();
            *to = to.saturating_add(hedge.amount);
        }
        self.parts.retain(|_, part| *part != 0);
        self
    }
}

/// An instrument that moves exposure between two labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hedge<K> {
    /// The label whose exposure it reduces.
    pub from: K,
    /// The label whose exposure it adds to.
    pub to: K,
    /// How much, in the same scaled units as the exposure.
    pub amount: Scaled,
}

/// Groups issuer exposure by `labels`.
#[must_use]
pub fn by<K: Ord + Clone>(
    exposure: &BTreeMap<IssuerId, Scaled>,
    labels: &BTreeMap<IssuerId, K>,
) -> Slice<K> {
    let mut slice = Slice {
        parts: BTreeMap::new(),
        unclassified: 0,
    };
    for (issuer, amount) in exposure {
        match labels.get(issuer) {
            Some(label) => *slice.parts.entry(label.clone()).or_default() += amount,
            None => slice.unclassified += amount,
        }
    }
    slice.parts.retain(|_, amount| *amount != 0);
    slice
}
