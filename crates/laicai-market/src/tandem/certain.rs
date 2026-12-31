//! What the books are certain to take, as arithmetic. Proved in `proofs.rs`.

/// How much may still move before the total of an account could be too large
/// for the books.
#[derive(Clone, Copy, Debug)]
pub(super) struct Countable(u128);

impl Countable {
    /// For books in which no total of an account is above `most`.
    pub(super) fn beyond(most: u128) -> Countable {
        // An account's total and what waits in escrow, which may still be
        // added to it, are each `most` or less.
        let room = i128::MAX.unsigned_abs();
        Countable(room.saturating_sub(most.saturating_mul(4)))
    }

    /// Counts an order for `cash` and `units`. False if a total could then be
    /// too large, now and for every later order.
    pub(super) fn count(&mut self, cash: u128, units: u128) -> bool {
        let moves = cash.saturating_add(units).saturating_mul(4);
        let left = self.0.checked_sub(moves);
        self.0 = left.unwrap_or(0);
        left.is_some()
    }
}

/// How much a trader has free on one side, cash or units: this or more.
#[derive(Clone, Copy, Debug)]
pub(super) struct Free(pub(super) u128);

impl Free {
    /// Puts up `wanted`, if that much is free.
    pub(super) fn spend(&mut self, wanted: u128) -> bool {
        let left = self.0.checked_sub(wanted);
        self.0 = left.unwrap_or(self.0);
        left.is_some()
    }

    /// What is left once `wanted`, which the books are about to judge, is
    /// taken or refused.
    pub(super) fn after(self, wanted: u128) -> Free {
        Free(self.0.saturating_sub(wanted))
    }

    /// Takes back what an order held that is given up.
    pub(super) fn give_back(&mut self, held: u128) {
        self.0 = self.0.saturating_add(held);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_an_order_too_large_to_count_none_is_counted() {
        let mut left = Countable(40);
        assert!(left.count(5, 4));
        assert!(!left.count(2, 0));
        assert!(!left.count(1, 0));
    }
}

#[cfg(kani)]
#[path = "proofs.rs"]
mod proofs;
