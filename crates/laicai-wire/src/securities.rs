//! The office's securities, found by id and by ISIN.
//!
//! Everything that comes from outside names a security by its ISIN: each
//! line of the office file, each row of a price file, each balance on a
//! bank's statement, each trade an agent asks about. The list is walked
//! for none of them. A second map says which id an ISIN is, and the two
//! are made together and cannot come apart: what a security is called and
//! what its ISIN is are fixed here, and only its price moves.
//!
//! What they are taken together, which every value kept for a client rests
//! on, is worked out here too, once, and not again for each question.

use std::collections::BTreeMap;
use std::ops::Deref;

use laicai_core::digest::Domain;
use laicai_core::{Digest, InstrumentId, Money};

use crate::world::Instrument;

/// Securities by id, with the way back from an ISIN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Securities {
    by_id: BTreeMap<InstrumentId, Instrument>,
    by_isin: BTreeMap<String, InstrumentId>,
    described: Digest,
}

impl Securities {
    /// The security with this ISIN. An office file lists none twice; were
    /// one here twice, it is the one with the lowest id.
    #[must_use]
    pub fn by_isin(&self, isin: &str) -> Option<(InstrumentId, &Instrument)> {
        let id = self.by_isin.get(isin)?;
        self.by_id.get(id).map(|known| (*id, known))
    }

    /// Sets what one unit of `id` last cost. False if it is not here, or
    /// is not priced in that currency.
    pub fn reprice(&mut self, id: InstrumentId, price: Money) -> bool {
        match self.by_id.get_mut(&id) {
            Some(known) if known.price.currency() == price.currency() => {
                known.price = price;
                true
            }
            _ => false,
        }
    }

    /// What each is called and priced in, all of them in one digest. No
    /// price is in it, so it stays what it was for as long as this lives.
    #[must_use]
    pub fn described(&self) -> Digest {
        self.described
    }
}

impl From<BTreeMap<InstrumentId, Instrument>> for Securities {
    fn from(by_id: BTreeMap<InstrumentId, Instrument>) -> Securities {
        let mut by_isin = BTreeMap::new();
        let mut described = Domain::Definition.hasher();
        described.update(b"securities 1");
        for (id, known) in &by_id {
            by_isin.entry(known.isin.clone()).or_insert(*id);
            let line = format!("{id:?}{:?}{}\n", known.price.currency(), known.name);
            described.update(line.as_bytes());
        }
        Securities {
            by_id,
            by_isin,
            described: Digest(*described.finalize().as_bytes()),
        }
    }
}

/// To read them, they are a map by id.
impl Deref for Securities {
    type Target = BTreeMap<InstrumentId, Instrument>;

    fn deref(&self) -> &Self::Target {
        &self.by_id
    }
}

#[cfg(test)]
mod tests {
    use laicai_core::{Currency, Ppb};

    use super::*;

    fn security(isin: &str, name: &str, minor: i128) -> Instrument {
        Instrument {
            name: name.to_owned(),
            isin: isin.to_owned(),
            price: Money::from_minor(minor, Currency::EUR),
            withholding: Ppb::ZERO,
        }
    }

    /// Every ISIN is found as walking the list finds it, and nothing else is.
    #[test]
    fn an_isin_finds_what_a_walk_of_the_list_finds() {
        // Numbered against the order of the ISINs, and one listed twice.
        let mut listed: BTreeMap<InstrumentId, Instrument> = (1..=500)
            .map(|n| {
                let isin = format!("XX{:010}", 7 * (500 - n));
                (InstrumentId(n), security(&isin, &format!("S{n}"), 100))
            })
            .collect();
        let twice = listed[&InstrumentId(40)].isin.clone();
        listed.insert(InstrumentId(900), security(&twice, "again", 100));
        let securities = Securities::from(listed.clone());
        for n in 0..3_600 {
            let isin = format!("XX{n:010}");
            let walked = listed.iter().find(|(_, i)| i.isin == isin);
            let walked = walked.map(|(id, i)| (*id, i));
            assert_eq!(securities.by_isin(&isin), walked, "{isin}");
        }
        assert_eq!(securities.by_isin(&twice).unwrap().0, InstrumentId(40));
        assert_eq!(securities.by_isin(""), None);
        assert_eq!(securities.by_isin("XX"), None);
    }

    #[test]
    fn a_price_moves_and_what_a_security_is_does_not() {
        let one = |name: &str| BTreeMap::from([(InstrumentId(1), security("XX1", name, 100))]);
        let mut securities = Securities::from(one("Rheinwerk"));
        let before = securities.described();
        let euros = Money::from_minor(250, Currency::EUR);
        assert!(securities.reprice(InstrumentId(1), euros));
        assert_eq!(securities.by_isin("XX1").unwrap().1.price, euros);
        assert_eq!(securities.described(), before);
        // Another currency would make it another security.
        assert!(!securities.reprice(InstrumentId(1), Money::from_minor(250, Currency::USD)));
        assert!(!securities.reprice(InstrumentId(2), euros));
        assert_eq!(securities[&InstrumentId(1)].price, euros);
        assert_ne!(Securities::from(one("Alpenbank")).described(), before);
    }
}
