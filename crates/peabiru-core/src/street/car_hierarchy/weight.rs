//! The weight of an arc: its seconds and, in the hierarchy of a network with
//! road features, the marks ([`features`](super::super::features)) of the
//! streets that it goes along.
//!
//! A hierarchy that knows the marks answers for a car that keeps off any of
//! them, without having been made for that. The marks are in the three
//! highest bits of the seconds. A shortcut has those of both its arcs, and is
//! only left out for a way as fast that has no mark which it has not: so
//! whatever marks a query leaves out, the times over the arcs that are left
//! are right. Two nodes may then have several arcs between them, none as fast
//! as another with no more marks. (The method: Geisberger, Rice, Sanders,
//! Tsotras 2012, doi:10.1145/2133803.2133805.)

/// Bits of the seconds of a weight with marks: 17 years.
const BITS: u32 = 29;
const SECS: u32 = (1 << BITS) - 1;

/// How the weights of a hierarchy are read.
pub(super) trait Weight: Sync {
    /// Whether there are marks.
    const MARKED: bool;
    fn secs(w: u32) -> u32;
    fn marks(w: u32) -> u32;
    fn weight(secs: u32, marks: u8) -> u32;

    /// The weight of one arc after another.
    #[inline]
    fn sum(a: u32, b: u32) -> u32 {
        let secs = Self::secs(a).saturating_add(Self::secs(b));
        Self::weight(secs, (Self::marks(a) | Self::marks(b)) as u8)
    }

    /// Whether an arc of weight `a` is as fast as one of `b`, with no mark
    /// that this has not.
    #[inline]
    fn as_good(a: u32, b: u32) -> bool {
        Self::secs(a) <= Self::secs(b) && Self::marks(a) & !Self::marks(b) == 0
    }
}

/// Seconds alone.
pub(super) struct Plain;

impl Weight for Plain {
    const MARKED: bool = false;
    #[inline]
    fn secs(w: u32) -> u32 {
        w
    }
    #[inline]
    fn marks(_: u32) -> u32 {
        0
    }
    #[inline]
    fn weight(secs: u32, _: u8) -> u32 {
        secs
    }
}

/// Seconds and marks.
pub(super) struct Marked;

impl Weight for Marked {
    const MARKED: bool = true;
    #[inline]
    fn secs(w: u32) -> u32 {
        w & SECS
    }
    #[inline]
    fn marks(w: u32) -> u32 {
        w >> BITS
    }
    #[inline]
    fn weight(secs: u32, marks: u8) -> u32 {
        u32::from(marks) << BITS | secs.min(SECS)
    }
}

/// The weights of a hierarchy, for its queries, which need no code of their
/// own for each kind.
#[derive(Debug, Clone, Copy)]
pub(super) struct Reading {
    secs: u32,
}

impl Reading {
    pub(super) fn of(marked: bool) -> Reading {
        Reading {
            secs: if marked { SECS } else { u32::MAX },
        }
    }

    #[inline]
    pub(super) fn secs(self, w: u32) -> u32 {
        w & self.secs
    }

    /// The bits of a weight that has one of the marks `ban`.
    #[inline]
    pub(super) fn banned(self, ban: u8) -> u32 {
        (u32::from(ban) << BITS) & !self.secs
    }

    #[inline]
    pub(super) fn as_good(self, a: u32, b: u32) -> bool {
        match self.secs {
            SECS => Marked::as_good(a, b),
            _ => Plain::as_good(a, b),
        }
    }

    #[inline]
    pub(super) fn sum(self, a: u32, b: u32) -> u32 {
        match self.secs {
            SECS => Marked::sum(a, b),
            _ => Plain::sum(a, b),
        }
    }
}
