//! Bounds on what a file may make its reading cost.
//!
//! A few bytes of a file can ask for work or memory with no proportion to
//! them: a thousand members of a relation that share one long role, or two
//! streets that cross each other at every one of their segments. What no
//! file of streets comes near to is counted, and past a bound the file is
//! refused.

use super::pbf::PbfError;

/// What is left of a bound.
#[derive(Debug)]
pub(crate) struct Budget {
    /// One more than what is left; 0 once more than that was asked for.
    left: u64,
    /// What the file has too much of, for the error.
    what: &'static str,
}

impl Budget {
    pub(crate) fn new(bound: u64, what: &'static str) -> Self {
        Budget {
            left: bound.saturating_add(1),
            what,
        }
    }

    /// Take `n` off: an error when less than that is left, and from then on.
    #[inline]
    pub(crate) fn spend(&mut self, n: usize) -> Result<(), PbfError> {
        self.left = self.left.saturating_sub(n as u64);
        match self.left {
            0 => Err(PbfError::Format(self.what.to_string())),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_budget_is_spent_to_the_last_and_once() {
        let mut budget = Budget::new(10, "too many of them");
        assert!(budget.spend(4).is_ok() && budget.spend(6).is_ok());
        assert!(budget.spend(0).is_ok());
        let e = budget.spend(1).unwrap_err().to_string();
        assert_eq!(e, "malformed PBF file: too many of them");
        assert!(budget.spend(0).is_err());
        assert!(Budget::new(u64::MAX, "").spend(usize::MAX - 1).is_ok());
    }
}
