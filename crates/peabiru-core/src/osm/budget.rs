//! Bounds on what a file may make its reading cost.
//!
//! A few bytes of a file can ask for work or memory with no proportion to
//! them: a relation of a million members that share one long role, or two
//! streets that cross each other at every one of their segments. What no
//! file of streets comes near to is counted, and past a bound the file is
//! refused.

use super::pbf::PbfError;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// A bound and what was spent of it, by all the threads together: whether a
/// file is past it does not depend on their number.
#[derive(Debug)]
pub(crate) struct Budget {
    bound: u64,
    spent: AtomicU64,
    /// What the file has too much of, for the error.
    what: &'static str,
}

impl Budget {
    pub(crate) fn new(bound: u64, what: &'static str) -> Self {
        Budget {
            bound,
            spent: AtomicU64::new(0),
            what,
        }
    }

    /// Spend `n`: an error once it is all more than the bound, and from then
    /// on, when whoever spends is to stop.
    #[inline]
    pub(crate) fn spend(&self, n: usize) -> Result<(), PbfError> {
        // (that the sum of more than 2^64 goes round takes as many bytes)
        let before = self.spent.fetch_add(n as u64, Relaxed);
        match before.saturating_add(n as u64) > self.bound {
            true => Err(PbfError::Format(self.what.to_string())),
            false => Ok(()),
        }
    }
}

/// What one thread spends, put together before the others are told.
pub(crate) struct Share<'b> {
    budget: &'b Budget,
    untold: usize,
}

impl<'b> Share<'b> {
    /// As much as is not told.
    const MOST: usize = 1 << 20;

    pub(crate) fn of(budget: &'b Budget) -> Self {
        Share { budget, untold: 0 }
    }

    #[inline]
    pub(crate) fn spend(&mut self, n: usize) -> Result<(), PbfError> {
        self.untold = self.untold.saturating_add(n);
        match self.untold > Self::MOST {
            true => self.tell(),
            false => Ok(()),
        }
    }

    /// To be called when there is no more to spend.
    pub(crate) fn tell(&mut self) -> Result<(), PbfError> {
        self.budget.spend(std::mem::take(&mut self.untold))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_budget_is_spent_to_the_last_and_once() {
        let budget = Budget::new(10, "too many of them");
        assert!(budget.spend(4).is_ok() && budget.spend(6).is_ok());
        assert!(budget.spend(0).is_ok());
        let e = budget.spend(1).unwrap_err().to_string();
        assert_eq!(e, "malformed PBF file: too many of them");
        assert!(budget.spend(0).is_err());

        let budget = Budget::new(3 << 20, "");
        let (mut one, mut other) = (Share::of(&budget), Share::of(&budget));
        assert!(one.spend(1 << 20).is_ok() && other.spend(1 << 20).is_ok());
        assert!(one.spend(1 << 20).is_ok() && one.tell().is_ok());
        assert!(other.tell().is_ok() && one.spend(1).is_ok());
        assert!(one.tell().is_err() && other.tell().is_err());
    }
}
