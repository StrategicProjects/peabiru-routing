//! A small hash table from node numbers to values, emptied at no cost: the
//! searches here visit a few hundred nodes of millions, so that an array
//! over all of them per worker would be most of their memory.

/// Open addressing with linear probing; a slot counts only when its stamp
/// is the current one. Nothing depends on the order of the slots.
pub(crate) struct Table<V> {
    slots: Vec<(u32, u32, V)>,
    shift: u32,
    stamp: u32,
    len: usize,
}

const FIRST_BITS: u32 = 10;

impl<V: Copy + Default> Table<V> {
    pub(crate) fn new() -> Self {
        Table {
            slots: vec![(0, 0, V::default()); 1 << FIRST_BITS],
            shift: 32 - FIRST_BITS,
            stamp: 1,
            len: 0,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.len = 0;
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.slots.iter_mut().for_each(|s| s.0 = 0);
            self.stamp = 1;
        }
    }

    /// The slot of `key`, or the free one where it goes.
    #[inline]
    fn slot(&self, key: u32) -> usize {
        let mask = self.slots.len() - 1;
        let mut i = (key.wrapping_mul(0x9e37_79b1) >> self.shift) as usize;
        while self.slots[i].0 == self.stamp && self.slots[i].1 != key {
            i = (i + 1) & mask;
        }
        i
    }

    #[inline]
    pub(crate) fn get(&self, key: u32) -> Option<V> {
        let s = &self.slots[self.slot(key)];
        (s.0 == self.stamp).then_some(s.2)
    }

    /// The value of `key`, `new` when it had none.
    #[inline]
    pub(crate) fn entry(&mut self, key: u32, new: V) -> &mut V {
        let mut i = self.slot(key);
        if self.slots[i].0 != self.stamp {
            // at most half full, so that a free slot is always near
            if 2 * (self.len + 1) > self.slots.len() {
                self.grow();
                i = self.slot(key);
            }
            self.len += 1;
            self.slots[i] = (self.stamp, key, new);
        }
        &mut self.slots[i].2
    }

    #[cold]
    fn grow(&mut self) {
        let old = std::mem::take(&mut self.slots);
        self.shift -= 1;
        self.slots = vec![(0, 0, V::default()); 2 * old.len()];
        for s in old {
            if s.0 == self.stamp {
                let i = self.slot(s.1);
                self.slots[i] = s;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_keeps_what_is_put_in_it_until_cleared() {
        let mut t = Table::<u32>::new();
        for round in 0..3 {
            for k in 0..5_000u32 {
                assert_eq!(t.get(k * 7), None);
                *t.entry(k * 7, u32::MAX) = k + round;
            }
            for k in 0..5_000u32 {
                assert_eq!(t.get(k * 7), Some(k + round));
                assert_eq!(*t.entry(k * 7, 0), k + round);
                assert_eq!(t.get(k * 7 + 1), None);
            }
            t.clear();
        }
    }
}
