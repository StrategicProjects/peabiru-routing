//! A large set of 64-bit ids in two bytes each, and flags over its members.
//!
//! The nodes of the streets of a country are a hundred million; their ids
//! in a sorted array, and in the array of all references it is made from,
//! take gigabytes, and a search in it waits for the memory at every step.

use super::par;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU16, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// Ids in order. Those that are the same but for their last 16 bits are
/// together, a *page*, of which only these bits are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct IdSet {
    /// The ids of each page without their last 16 bits, in order.
    pages: Vec<i64>,
    /// The last 16 bits of the ids of page `p` are
    /// `lows[starts[p]..starts[p + 1]]`, in order.
    starts: Vec<usize>,
    lows: Vec<u16>,
}

fn page_of(id: i64) -> i64 {
    id >> 16
}

/// Finds ids in a set. Looking for one near the last takes less.
#[derive(Clone)]
pub(crate) struct Finder<'a> {
    set: &'a IdSet,
    /// The last page looked for, and its place in the set if it is there.
    page: i64,
    at: Option<usize>,
}

impl Finder<'_> {
    /// The place of `id` in the order of the set, if it is in it.
    #[inline]
    pub(crate) fn index(&mut self, id: i64) -> Option<usize> {
        let page = page_of(id);
        if page != self.page {
            self.page = page;
            self.at = self.set.pages.binary_search(&page).ok();
        }
        let p = self.at?;
        let start = self.set.starts[p];
        let lows = &self.set.lows[start..self.set.starts[p + 1]];
        lows.binary_search(&(id as u16)).ok().map(|i| start + i)
    }
}

impl IdSet {
    /// The set of the ids that `each(part, found)` finds in `parts`, any
    /// number of times and in any order. Every part is gone through twice,
    /// over up to `n_threads` threads.
    pub(crate) fn of<P: Sync>(
        parts: &[P],
        n_threads: usize,
        each: impl Fn(&P, &mut dyn FnMut(i64)) + Sync,
    ) -> IdSet {
        // how many there are of each page, repeated ones too
        let mut sizes: HashMap<i64, usize> = HashMap::new();
        par::in_order(
            parts,
            n_threads,
            |part| {
                let mut runs: Vec<(i64, usize)> = Vec::new();
                each(part, &mut |id| match runs.last_mut() {
                    Some(run) if run.0 == page_of(id) => run.1 += 1,
                    _ => runs.push((page_of(id), 1)),
                });
                runs.sort_unstable_by_key(|run| run.0);
                runs.dedup_by(|run, kept| {
                    let same = run.0 == kept.0;
                    kept.1 += if same { run.1 } else { 0 };
                    same
                });
                runs
            },
            |runs| {
                for (page, n) in runs {
                    *sizes.entry(page).or_default() += n;
                }
            },
        );
        let mut pages: Vec<i64> = sizes.keys().copied().collect();
        pages.sort_unstable();
        let mut starts = Vec::with_capacity(pages.len() + 1);
        let mut total = 0;
        for page in &pages {
            starts.push(total);
            total += sizes[page];
        }
        starts.push(total);
        drop(sizes);

        // each to its page, in any order
        let next: Vec<AtomicUsize> = starts.iter().map(|&s| AtomicUsize::new(s)).collect();
        let lows: Vec<AtomicU16> = (0..total).map(|_| AtomicU16::new(0)).collect();
        par::in_order(
            parts,
            n_threads,
            |part| {
                let mut last = (0, None);
                each(part, &mut |id| {
                    let p = match last {
                        (page, Some(p)) if page == page_of(id) => p,
                        _ => pages.partition_point(|&page| page < page_of(id)),
                    };
                    last = (page_of(id), Some(p));
                    lows[next[p].fetch_add(1, Relaxed)].store(id as u16, Relaxed);
                });
            },
            |()| (),
        );
        drop(next);
        // (this takes the array over, and does not copy it)
        let mut lows: Vec<u16> = lows.into_iter().map(AtomicU16::into_inner).collect();

        // in order, each once
        let mut sizes = vec![0usize; pages.len()];
        {
            let mut rest = lows.as_mut_slice();
            let mut slices = Vec::with_capacity(pages.len());
            for (size, w) in sizes.iter_mut().zip(starts.windows(2)) {
                let (page, after) = std::mem::take(&mut rest).split_at_mut(w[1] - w[0]);
                slices.push((page, size));
                rest = after;
            }
            let todo = Mutex::new(slices.chunks_mut(256));
            crate::sys::scoped(0..n_threads.max(1), |_| loop {
                // nothing panics while the lock is held
                let some = todo.lock().unwrap_or_else(|e| e.into_inner()).next();
                let Some(some) = some else { break };
                for (page, size) in some {
                    page.sort_unstable();
                    let mut n = 0;
                    for i in 0..page.len() {
                        if n == 0 || page[n - 1] != page[i] {
                            page[n] = page[i];
                            n += 1;
                        }
                    }
                    **size = n;
                }
            });
        }
        let mut at = 0;
        for (p, size) in sizes.into_iter().enumerate() {
            let from = std::mem::replace(&mut starts[p], at);
            lows.copy_within(from..from + size, at);
            at += size;
        }
        if let Some(end) = starts.last_mut() {
            *end = at;
        }
        lows.truncate(at);
        lows.shrink_to_fit();
        IdSet {
            pages,
            starts,
            lows,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.lows.len()
    }

    pub(crate) fn finder(&self) -> Finder<'_> {
        Finder {
            set: self,
            page: 0,
            at: self.pages.binary_search(&0).ok(),
        }
    }

    /// The ids, in order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = i64> + '_ {
        let pages = self.pages.iter().zip(self.starts.windows(2));
        pages.flat_map(|(&page, w)| {
            let lows = &self.lows[w[0]..w[1]];
            lows.iter().map(move |&low| page << 16 | i64::from(low))
        })
    }
}

/// A flag for each of a number of things, that several threads may raise.
#[derive(Debug, Default)]
pub(crate) struct Flags(Vec<AtomicU64>);

impl Flags {
    /// `n` flags, none of them raised.
    pub(crate) fn new(n: usize) -> Self {
        Flags((0..n.div_ceil(64)).map(|_| AtomicU64::new(0)).collect())
    }

    #[inline]
    pub(crate) fn get(&self, i: usize) -> bool {
        self.0[i / 64].load(Relaxed) >> (i % 64) & 1 != 0
    }

    /// Raise flag `i`; whether it was already.
    #[inline]
    pub(crate) fn raise(&self, i: usize) -> bool {
        // (most are raised many times, and a look costs less)
        self.get(i) || self.0[i / 64].fetch_or(1 << (i % 64), Relaxed) >> (i % 64) & 1 != 0
    }

    pub(crate) fn set(&mut self, i: usize, raised: bool) {
        let word = self.0[i / 64].get_mut();
        *word = *word & !(1 << (i % 64)) | u64::from(raised) << (i % 64);
    }

    /// The numbers of the raised flags among themselves.
    pub(crate) fn ranks(self) -> Ranks {
        let mut n = 0;
        let words = self.0.into_iter().map(|word| {
            let word = word.into_inner();
            let before = n;
            n += word.count_ones();
            (word, before)
        });
        let words = words.collect();
        Ranks {
            words,
            n: n as usize,
        }
    }
}

/// Some things out of many, numbered in order.
pub(crate) struct Ranks {
    /// The flags of 64 things, and how many are raised before them.
    words: Vec<(u64, u32)>,
    n: usize,
}

impl Ranks {
    /// How many there are.
    pub(crate) fn len(&self) -> usize {
        self.n
    }

    /// Whether `i` is one of them.
    pub(crate) fn has(&self, i: usize) -> bool {
        self.words[i / 64].0 >> (i % 64) & 1 != 0
    }

    /// The number of `i`, which is one of them.
    #[inline]
    pub(crate) fn of(&self, i: usize) -> usize {
        let (word, before) = self.words[i / 64];
        before as usize + (word & ((1 << (i % 64)) - 1)).count_ones() as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::street::link::tests::Rng;

    /// Ids of every kind, against a sorted array of them.
    #[test]
    fn a_set_has_the_ids_it_was_made_from() {
        let mut rng = Rng(5);
        let mut parts: Vec<Vec<i64>> = vec![
            vec![],
            vec![
                i64::MIN,
                i64::MAX,
                0,
                -1,
                1,
                65_535,
                65_536,
                -65_536,
                -65_537,
            ],
            (0..70_000).collect(),
        ];
        for _ in 0..40 {
            let near = (rng.unit() * 1e10) as i64;
            let some = (0..500).map(|_| near + (rng.unit() * 3e5) as i64);
            parts.push(some.collect());
        }
        let mut sorted = parts.concat();
        sorted.sort_unstable();
        sorted.dedup();
        for n_threads in [1, 4] {
            let set = IdSet::of(&parts, n_threads, |part, found| {
                part.iter().for_each(|&id| found(id));
            });
            assert_eq!(set.len(), sorted.len());
            assert!(set.iter().eq(sorted.iter().copied()));
            let mut finder = set.finder();
            for &id in parts.iter().flatten() {
                for id in [id, id.wrapping_add(1), id.wrapping_sub(65_536)] {
                    assert_eq!(finder.index(id), sorted.binary_search(&id).ok());
                    assert_eq!(set.finder().index(id), sorted.binary_search(&id).ok());
                }
            }
        }
        let none = IdSet::of(&[(); 0], 3, |(), _| ());
        assert_eq!((none.len(), none.finder().index(0)), (0, None));
        assert_eq!(IdSet::default().finder().index(0), None);
    }

    #[test]
    fn flags_and_the_numbers_of_the_raised_ones() {
        let mut flags = Flags::new(200);
        let raised = [0, 5, 63, 64, 130, 199];
        for i in raised {
            assert!(!flags.raise(i));
            assert!(flags.raise(i));
        }
        flags.set(7, true);
        flags.set(7, false);
        flags.set(5, true);
        assert!((0..200).all(|i| flags.get(i) == raised.contains(&i)));
        let ranks = flags.ranks();
        assert_eq!(ranks.len(), raised.len());
        assert!(raised.iter().enumerate().all(|(n, &i)| ranks.of(i) == n));
        assert!((0..200).all(|i| ranks.has(i) == raised.contains(&i)));
    }
}
