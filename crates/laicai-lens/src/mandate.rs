//! What a portfolio is allowed to look like, checked before the trade.
//!
//! An investment guideline is a sentence in a contract: no more than ten
//! percent in any one issuer, at most thirty in financials, nothing in
//! tobacco at any depth. Checked after the fact, a breach is a letter to
//! the client. Checked on a proposed trade, with look-through, it is a
//! trade that was not placed.
//!
//! A [`Verdict`] separates the breaches a trade *causes* from the ones
//! that were already there, and credits the ones it cures. A portfolio
//! that drifted over a limit should still be allowed to trade back toward
//! it.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{IssuerId, Ppb, Rounding, money::div_round};

use crate::view::Scaled;

/// One guideline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// No single issuer above this share.
    EachIssuerAtMost(Ppb),
    /// These issuers together (a sector, a country, a currency bloc, a
    /// rating bucket) at most this share.
    TogetherAtMost(BTreeSet<IssuerId>, Ppb),
    /// These issuers together at least this share.
    TogetherAtLeast(BTreeSet<IssuerId>, Ppb),
    /// Nothing in these issuers, however indirectly held.
    Never(BTreeSet<IssuerId>),
    /// At most this share may be exposure nobody can place. A limit on
    /// ignorance: without it, the easy way to pass every other rule is to
    /// hold funds whose contents are unknown.
    UnplacedAtMost(Ppb),
}

/// A rule that does not hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breach {
    /// Position of the rule in the mandate.
    pub rule: usize,
    /// The issuer at fault, for rules about single issuers.
    pub issuer: Option<IssuerId>,
    /// What was measured.
    pub measured: Ppb,
    /// What the rule allows.
    pub limit: Ppb,
}

impl Breach {
    /// How far past the limit, in parts per billion of the portfolio.
    fn excess(&self, rule: &Rule) -> i64 {
        match rule {
            Rule::TogetherAtLeast(..) => self.limit.0.saturating_sub(self.measured.0),
            _ => self.measured.0.saturating_sub(self.limit.0),
        }
    }
}

/// Every rule in `mandate` that `exposure` breaks.
///
/// Shares are of the total exposure, rounded half to even at a billionth.
/// A portfolio with no positive total breaks nothing and holds nothing.
#[must_use]
pub fn check(mandate: &[Rule], exposure: &BTreeMap<IssuerId, Scaled>) -> Vec<Breach> {
    let total: Scaled = exposure.values().sum();
    if total <= 0 {
        return Vec::new();
    }
    let share = |amount: Scaled| {
        let s = div_round(
            amount.saturating_mul(i128::from(Ppb::ONE.0)),
            total,
            Rounding::HalfEven,
        );
        Ppb(i64::try_from(s).unwrap_or(if s < 0 { i64::MIN } else { i64::MAX }))
    };
    let together =
        |issuers: &BTreeSet<IssuerId>| share(issuers.iter().filter_map(|i| exposure.get(i)).sum());
    let mut breaches = Vec::new();
    for (rule, r) in mandate.iter().enumerate() {
        let mut breach = |issuer, measured, limit| {
            breaches.push(Breach {
                rule,
                issuer,
                measured,
                limit,
            });
        };
        match r {
            Rule::EachIssuerAtMost(limit) => {
                for (issuer, amount) in exposure {
                    if *issuer != IssuerId::UNMAPPED && share(*amount) > *limit {
                        breach(Some(*issuer), share(*amount), *limit);
                    }
                }
            }
            Rule::TogetherAtMost(issuers, limit) => {
                if together(issuers) > *limit {
                    breach(None, together(issuers), *limit);
                }
            }
            Rule::TogetherAtLeast(issuers, limit) => {
                if together(issuers) < *limit {
                    breach(None, together(issuers), *limit);
                }
            }
            Rule::Never(issuers) => {
                for issuer in issuers {
                    if let Some(amount) = exposure.get(issuer).filter(|a| **a != 0) {
                        breach(Some(*issuer), share(*amount), Ppb::ZERO);
                    }
                }
            }
            Rule::UnplacedAtMost(limit) => {
                let unplaced = share(exposure.get(&IssuerId::UNMAPPED).copied().unwrap_or(0));
                if unplaced > *limit {
                    breach(None, unplaced, *limit);
                }
            }
        }
    }
    breaches
}

/// What a proposed change does to a mandate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    /// Breaches that do not exist now and would after.
    pub caused: Vec<Breach>,
    /// Breaches that exist now and would be further from the limit after.
    pub worsened: Vec<Breach>,
    /// Breaches that exist now and would remain, no worse.
    pub standing: Vec<Breach>,
    /// Breaches that exist now and would not after.
    pub cured: Vec<Breach>,
}

impl Verdict {
    /// Whether the change may go ahead: it neither causes a breach nor
    /// deepens one.
    #[must_use]
    pub fn clear(&self) -> bool {
        self.caused.is_empty() && self.worsened.is_empty()
    }
}

/// Compares a portfolio's standing under `mandate` before and after a
/// proposed change.
#[must_use]
pub fn pre_trade(
    mandate: &[Rule],
    before: &BTreeMap<IssuerId, Scaled>,
    after: &BTreeMap<IssuerId, Scaled>,
) -> Verdict {
    let key = |b: &Breach| (b.rule, b.issuer);
    let mut now: BTreeMap<_, _> = check(mandate, before)
        .into_iter()
        .map(|b| (key(&b), b))
        .collect();
    let mut verdict = Verdict::default();
    for then in check(mandate, after) {
        match now.remove(&key(&then)) {
            None => verdict.caused.push(then),
            Some(was) => {
                let rule = &mandate[then.rule];
                if then.excess(rule) > was.excess(rule) {
                    verdict.worsened.push(then);
                } else {
                    verdict.standing.push(then);
                }
            }
        }
    }
    verdict.cured = now.into_values().collect();
    verdict
}
