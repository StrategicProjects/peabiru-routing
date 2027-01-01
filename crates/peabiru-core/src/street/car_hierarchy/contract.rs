//! Contraction of a large graph with whole-second arcs into a hierarchy
//! whose shortcuts say what they stand for.
//!
//! The nodes are removed ("contracted") one round at a time, the least
//! important first. When node `x` goes, every way `u -> x -> v` between two
//! nodes still there that may be the only fastest one is kept as an arc
//! `u -> v`, a shortcut, whose middle node is `x`; so the times between the
//! nodes that are left never change, and what a node leaves behind are its
//! arcs to and from the nodes that outlast it.
//!
//! The arcs of a network with road features have marks beside their seconds
//! ([`weight`](super::weight)). Everything here is then true of the ways that
//! have none but the marks of a set, for every set: what is kept is every
//! way that may be the only one as fast with no other marks.
//!
//! The graph of a country has tens of millions of nodes, so everything here
//! is laid out in a few flat arrays: the arcs of the nodes still there
//! ([`Lists`]), which shrink as the arrays of the hierarchy grow.

use super::table::Table;
use super::weight::Weight;
use super::NONE;
use crate::flat::Flat;
use crate::CancelToken;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Mutex;

/// An arc to (or from) `node`. `mid` is the node a shortcut goes round by,
/// `NONE` for an arc of the graph itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Arc {
    pub(super) node: u32,
    /// Its weight: seconds and, with marks, those.
    pub(super) secs: u32,
    pub(super) mid: u32,
}

/// What a list is of: an [`Arc`], or the node and weight of one whose
/// middle node is kept at its other end.
pub(super) trait Link: Copy {
    fn node(&self) -> u32;
    fn set_node(&mut self, node: u32);
    fn secs(&self) -> u32;
}

impl Link for Arc {
    #[inline]
    fn node(&self) -> u32 {
        self.node
    }
    #[inline]
    fn set_node(&mut self, node: u32) {
        self.node = node;
    }
    #[inline]
    fn secs(&self) -> u32 {
        self.secs
    }
}

impl Link for [u32; 2] {
    #[inline]
    fn node(&self) -> u32 {
        self[0]
    }
    #[inline]
    fn set_node(&mut self, node: u32) {
        self[0] = node;
    }
    #[inline]
    fn secs(&self) -> u32 {
        self[1]
    }
}

/// Places for `n` arcs and those that are added before the lists are packed
/// for the first time: an array that grew then would be copied, and those of
/// a country are gigabytes. (Memory that is not used yet takes none.)
pub(super) fn with_room(n: usize) -> usize {
    n + n / 4 + 1024
}

/// A list of arcs per node, in one array. A list that outgrows its place
/// moves to the end of the array; when the array is full, the lists are
/// packed again.
pub(super) struct Lists<A = Arc> {
    arcs: Vec<A>,
    /// Start and length of each list.
    span: Vec<(u32, u32)>,
    /// The lists that start before this place are packed: there is no room
    /// after them. Any other has room for the next power of two.
    packed: usize,
    /// Arcs in all the lists.
    live: usize,
    /// Scratch of `pack`: a bit per place of `arcs`.
    starts: Vec<u64>,
}

impl Lists {
    /// The lists the other way round: per node, the arcs into it.
    pub(super) fn reversed(&self) -> Lists<[u32; 2]> {
        let n = self.span.len();
        let mut span = vec![(0u32, 0u32); n];
        for a in &self.arcs {
            span[a.node as usize].1 += 1;
        }
        let mut at = 0;
        for s in &mut span {
            s.0 = at;
            at += s.1;
            s.1 = 0;
        }
        let mut arcs = Vec::with_capacity(with_room(self.arcs.len()));
        arcs.resize(self.arcs.len(), [NONE, 0]);
        for x in 0..n as u32 {
            for a in self.of(x) {
                let s = &mut span[a.node as usize];
                arcs[(s.0 + s.1) as usize] = [x, a.secs];
                s.1 += 1;
            }
        }
        Lists::packed(arcs, span)
    }
}

impl<A: Link> Lists<A> {
    /// Lists laid end to end, `span` over `arcs`.
    pub(super) fn packed(arcs: Vec<A>, span: Vec<(u32, u32)>) -> Self {
        Lists {
            packed: arcs.len(),
            live: arcs.len(),
            arcs,
            span,
            starts: Vec::new(),
        }
    }

    /// Arcs in all the lists.
    pub(super) fn len(&self) -> usize {
        self.live
    }

    #[inline]
    pub(super) fn of(&self, x: u32) -> &[A] {
        let (start, len) = self.span[x as usize];
        &self.arcs[start as usize..(start + len) as usize]
    }

    /// Take the first arc of `x` to `node` out, if there is one.
    fn remove(&mut self, x: u32, node: u32) -> Option<A> {
        let (start, len) = self.span[x as usize];
        let list = &mut self.arcs[start as usize..(start + len) as usize];
        let i = list.iter().position(|a| a.node() == node)?;
        let arc = list[i];
        list.swap(i, len as usize - 1);
        self.span[x as usize].1 -= 1;
        self.live -= 1;
        Some(arc)
    }

    /// Drop the list of `x`.
    fn drop_list(&mut self, x: u32) {
        self.live -= self.span[x as usize].1 as usize;
        self.span[x as usize] = (0, 0);
    }

    /// Add an arc to the list of `x`, unless one to the same node is as good;
    /// those that it is as good as go. (Without marks: there is one arc to a
    /// node at most, the fastest.)
    fn add<W: Weight>(&mut self, x: u32, arc: A) {
        let (start, len) = self.span[x as usize];
        let (from, mut n) = (start as usize, len as usize);
        let list = &mut self.arcs[from..from + n];
        let (mut put, mut i) = (false, 0);
        while i < n {
            if list[i].node() != arc.node() {
                i += 1;
                continue;
            }
            // (no two of the list are as good as each other, so none is as
            // good as an arc that has just taken the place of one)
            if W::as_good(list[i].secs(), arc.secs()) {
                return;
            }
            if W::as_good(arc.secs(), list[i].secs()) {
                if put {
                    n -= 1;
                    list.swap(i, n);
                    self.live -= 1;
                    continue;
                }
                list[i] = arc;
                put = true;
            }
            if !W::MARKED {
                break;
            }
            i += 1;
        }
        let len = n as u32;
        self.span[x as usize].1 = len;
        if put {
            return;
        }
        let room = if from < self.packed {
            n
        } else {
            n.next_power_of_two()
        };
        self.live += 1;
        if n > 0 && n < room {
            self.arcs[from + n] = arc;
            self.span[x as usize].1 += 1;
            return;
        }
        let room = (n + 1).next_power_of_two();
        if self.arcs.len() + room > self.arcs.capacity() {
            self.pack(room);
        }
        let from = self.span[x as usize].0 as usize;
        let to = self.arcs.len();
        self.arcs.extend_from_within(from..from + n);
        self.arcs.push(arc);
        self.arcs.resize(to + room, arc);
        self.span[x as usize] = (to as u32, len + 1);
    }

    /// Lay the lists end to end again, in the order they are in and where
    /// they are (a copy of the arcs of a country would take a gigabyte),
    /// and see that there is room for `room` more arcs, and for many more
    /// before the next time.
    #[cold]
    fn pack(&mut self, room: usize) {
        // Where the lists start is marked, with the node of each in the
        // place of that of its first arc, which waits in the span. (A list
        // of the lists to sort would be of hundreds of megabytes, each time.)
        self.starts.clear();
        self.starts.resize(self.arcs.len().div_ceil(64), 0);
        for (s, x) in self.span.iter_mut().zip(0..) {
            let from = s.0 as usize;
            s.0 = 0; // an empty list is anywhere
            if s.1 > 0 {
                s.0 = self.arcs[from].node();
                self.arcs[from].set_node(x);
                self.starts[from / 64] |= 1 << (from % 64);
            }
        }
        let mut at = 0;
        for (word, i) in self.starts.iter().zip(0..) {
            let mut word = *word;
            while word != 0 {
                let from = 64 * i + word.trailing_zeros() as usize;
                word &= word - 1;
                let s = &mut self.span[self.arcs[from].node() as usize];
                self.arcs[from].set_node(s.0);
                // the lists before took no more room than they had, so this
                // one goes back or stays
                self.arcs.copy_within(from..from + s.1 as usize, at);
                s.0 = at as u32;
                at += s.1 as usize;
            }
        }
        self.arcs.truncate(at);
        self.packed = at;
        let wanted = with_room(at) + room;
        assert!(
            u32::try_from(wanted).is_ok(),
            "a car hierarchy of more than 2^32 arcs"
        );
        if self.arcs.capacity() < wanted {
            self.arcs.reserve_exact(wanted - at);
        } else {
            self.arcs.shrink_to(wanted);
        }
    }

    /// Pack the lists when they have come to need two thirds of their array
    /// or less, so that it shrinks with them, until it takes little beside
    /// the places of the lists.
    fn slim(&mut self) {
        let room = self.arcs.capacity();
        if 3 * with_room(self.live) < 2 * room && room > self.span.len() / 8 {
            self.pack(0);
        }
    }
}

/// The arcs a node leaves behind, one list per node end to end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Side {
    /// The arcs of node `x` are `arcs[off[x]..off[x + 1]]`.
    pub(super) off: Flat<u32>,
    /// The node at the other end, which outranks `x`, and the weight.
    pub(super) arcs: Flat<[u32; 2]>,
    /// The middle node of each arc, `NONE` when it is one of the graph's.
    pub(super) mid: Flat<u32>,
}

impl Side {
    /// Arcs in all.
    pub(super) fn len(&self) -> usize {
        self.arcs.len()
    }

    #[inline]
    pub(super) fn range(&self, x: u32) -> std::ops::Range<usize> {
        self.off[x as usize] as usize..self.off[x as usize + 1] as usize
    }

    #[inline]
    pub(super) fn of(&self, x: u32) -> &[[u32; 2]] {
        &self.arcs[self.range(x)]
    }

    /// The arcs between `x` and `y`, weight and middle node: one, or with
    /// marks at most [`PARALLEL`], whatever the file they come from says.
    pub(super) fn to(
        &self,
        x: u32,
        y: u32,
        marked: bool,
    ) -> impl Iterator<Item = (u32, u32)> + Clone + '_ {
        let (from, arcs) = (self.range(x).start, self.of(x));
        let those = match marked {
            true => parallel(arcs, y),
            false => match arcs.iter().position(|a| a[0] == y) {
                Some(i) => i..i + 1,
                None => 0..0,
            },
        };
        those.map(move |i| (arcs[i][1], self.mid[from + i]))
    }
}

/// The most arcs there are between two nodes of a hierarchy with marks: one
/// for each set of marks, as of two with the same one is as good as the
/// other.
pub(super) const PARALLEL: usize = 8;

/// Where the arcs to `y` are among those of a node in a hierarchy with
/// marks, which are in the order of the nodes they go to and then of their
/// weights. At most [`PARALLEL`] of them, in any order that they are.
#[inline]
pub(super) fn parallel(arcs: &[[u32; 2]], y: u32) -> std::ops::Range<usize> {
    let first = arcs.partition_point(|a| a[0] < y);
    let those = arcs[first..].iter().take(PARALLEL);
    first..first + those.take_while(|a| a[0] == y).count()
}

/// The arcs of a [`Side`] as they come, by the first numbers of the nodes.
struct Kept {
    off: Vec<u32>,
    arcs: Vec<[u32; 2]>,
    mid: Vec<u32>,
}

impl Kept {
    /// The arcs of `n` nodes, to come. There are more of them than the graph
    /// has, `n_arcs`, though not twice as many in a country, and an array
    /// that grows may leave its old self behind: where places that are not
    /// used take no memory, there are enough of them from the start.
    fn new(n: usize, n_arcs: usize) -> Self {
        let mut off = Vec::with_capacity(n + 1);
        off.push(0);
        let places = if cfg!(unix) { 2 * n_arcs } else { n_arcs };
        Kept {
            off,
            arcs: Vec::with_capacity(places),
            mid: Vec::with_capacity(places),
        }
    }

    fn push(&mut self, arc: Arc) {
        self.arcs.push([arc.node, arc.secs]);
        self.mid.push(arc.mid);
    }

    /// The arcs pushed since the last time are those of the next node.
    fn end_of_node(&mut self) {
        self.off.push(self.arcs.len() as u32);
    }

    /// The side they make, the nodes by their numbers `rank`. With marks,
    /// the arcs of each node are put in order, for [`parallel`].
    fn finish<W: Weight>(mut self, rank: &[u32]) -> Side {
        for a in &mut self.arcs {
            a[0] = rank[a[0] as usize];
        }
        for x in self.mid.iter_mut().filter(|x| **x != NONE) {
            *x = rank[*x as usize];
        }
        if W::MARKED {
            let mut list: Vec<([u32; 2], u32)> = Vec::new();
            for w in self.off.windows(2) {
                let range = w[0] as usize..w[1] as usize;
                let (arcs, mid) = (&mut self.arcs[range.clone()], &mut self.mid[range]);
                list.clear();
                list.extend(arcs.iter().copied().zip(mid.iter().copied()));
                list.sort_unstable();
                for ((a, m), l) in arcs.iter_mut().zip(mid).zip(&list) {
                    (*a, *m) = *l;
                }
            }
        }
        self.arcs.shrink_to_fit();
        self.mid.shrink_to_fit();
        Side {
            off: self.off.into(),
            arcs: self.arcs.into(),
            mid: self.mid.into(),
        }
    }
}

/// What is left of a contracted graph, the nodes numbered in the order
/// they went: an arc always joins a node to one with a higher number.
pub(super) struct Contracted {
    /// The number of each node of the graph.
    pub(super) rank: Vec<u32>,
    /// The arcs from each node to higher ones, and into it from higher
    /// ones.
    pub(super) up: Side,
    pub(super) down: Side,
    pub(super) shortcuts: usize,
    pub(super) rounds: usize,
}

/// Nodes a search for another way settles before it gives up: so many per
/// arc that the nodes still there have on average, between two bounds. The
/// nodes that are left have ever more arcs, and those of a needless
/// shortcut bring more needless ones.
const WITNESS_PER_ARC: usize = 10;
const WITNESS_LEAST: usize = 30;
const WITNESS_MOST: usize = 1_000;
/// The same when the shortcuts are only counted, to order the nodes: that
/// many times fewer.
const ESTIMATE_LESS: usize = 3;
/// Nodes whose shortcuts are found before any of them is added.
const BATCH: usize = 1 << 16;
/// Nodes a worker takes at a time, when each is a search per arc into it
/// (fewer when the nodes have many arcs: the last ones take milliseconds
/// each) and when each is a look at its arcs.
const SEARCHES: usize = 64;
const LOOKS: usize = 4_096;

/// A shortcut to add: from, to, weight, middle.
type Shortcut = (u32, u32, u32, u32);

/// A way round by the middle node, that may be needed.
#[derive(Clone, Copy)]
struct Round {
    to: u32,
    weight: u32,
    /// Another way as good is known.
    known: bool,
}

/// The sets of marks, each after those that it holds.
const SETS: [u32; 8] = [0, 1, 2, 4, 3, 5, 6, 7];

/// The scratch of the searches for another way.
///
/// Each has cache lines of its own (of 128 bytes on some processors): a
/// search writes in it all the time, and would hold up that of the worker
/// beside it.
#[repr(align(128))]
struct Witness {
    /// Seconds, and those of the way round by the middle node when the node
    /// is one looked for (0 when it is not).
    reached: Table<(u32, u32)>,
    heap: BinaryHeap<Reverse<u64>>,
    rounds: Vec<Round>,
}

impl Witness {
    fn new() -> Self {
        Witness {
            reached: Table::new(),
            heap: BinaryHeap::new(),
            rounds: Vec::new(),
        }
    }

    /// Call `found(u, v, weight)` for each way `u -> x -> v` for which no
    /// other as good is found, one that keeps off `x` and off the nodes
    /// before it in the round it goes in (`gone`), by a search that settles
    /// `settle` nodes at most.
    ///
    /// There is a search for every set of marks that the ways round from `u`
    /// have, over the arcs that have no other marks; the ways that one finds
    /// serve the sets that hold its own too.
    ///
    /// A search that gives up has only missed ways, and every time it
    /// holds is that of a way there is: a shortcut may then be added that
    /// is not needed, which changes no time, and none that is needed is
    /// ever left out.
    fn shortcuts<W: Weight>(
        &mut self,
        g: &Graph,
        gone: &[bool],
        x: u32,
        settle: usize,
        mut found: impl FnMut(u32, u32, u32),
    ) {
        for &[u, into] in g.inn.of(x) {
            self.rounds.clear();
            // a bit for each set of marks that the ways have
            let mut sets = 0u32;
            // a way from a node back to itself is never the fastest (its
            // seconds are 1 or more)
            for o in g.out.of(x).iter().filter(|o| o.node != u) {
                let weight = W::sum(into, o.secs);
                sets |= 1 << W::marks(weight);
                self.rounds.push(Round {
                    to: o.node,
                    weight,
                    known: false,
                });
            }
            for marks in SETS.into_iter().filter(|m| sets >> m & 1 != 0) {
                self.search::<W>(g, gone, (x, u), marks, settle);
            }
            for r in self.rounds.iter().filter(|r| !r.known) {
                found(u, r.to, r.weight);
            }
        }
    }

    /// Look for the ways round by `x` from `u` that have the set `marks`,
    /// and see which others are then known.
    fn search<W: Weight>(
        &mut self,
        g: &Graph,
        gone: &[bool],
        (x, u): (u32, u32),
        marks: u32,
        settle: usize,
    ) {
        self.reached.clear();
        self.heap.clear();
        let mut bound = 0;
        // the nodes looked for that no other way is known to
        let mut left = 0;
        let these = |r: &&Round| !r.known && W::marks(r.weight) == marks;
        for r in self.rounds.iter().filter(these) {
            let secs = W::secs(r.weight);
            bound = bound.max(secs);
            let (_, round) = self.reached.entry(r.to, (NONE, 0));
            // of two ways to a node with these marks, the faster
            if *round == 0 {
                left += 1;
                *round = secs;
            } else {
                *round = secs.min(*round);
            }
        }
        if left == 0 {
            return;
        }
        self.reached.entry(u, (0, 0));
        self.heap.push(Reverse(u64::from(u)));
        let mut settled = 0;
        'search: while let Some(Reverse(next)) = self.heap.pop() {
            let (d, a) = ((next >> 32) as u32, next as u32);
            if self.reached.get(a).is_some_and(|r| d > r.0) {
                continue;
            }
            if left == 0 || d >= bound || settled >= settle {
                break;
            }
            settled += 1;
            for o in g.out.of(a) {
                if W::marks(o.secs) & !marks != 0
                    || o.node == x
                    || (o.node < x && gone[o.node as usize])
                {
                    continue;
                }
                let d = d.saturating_add(W::secs(o.secs));
                if d > bound {
                    continue;
                }
                let r = self.reached.entry(o.node, (NONE, 0));
                if d < r.0 {
                    if d <= r.1 && r.0 > r.1 {
                        left -= 1;
                        if left == 0 {
                            r.0 = d;
                            break 'search;
                        }
                    }
                    r.0 = d;
                    self.heap
                        .push(Reverse(u64::from(d) << 32 | u64::from(o.node)));
                }
            }
        }
        let reached = &self.reached;
        let served = |r: &&mut Round| !r.known && marks & !W::marks(r.weight) == 0;
        for r in self.rounds.iter_mut().filter(served) {
            let secs = reached.get(r.to).map_or(NONE, |x| x.0);
            r.known = secs <= W::secs(r.weight);
        }
    }
}

/// The arcs between the nodes still there, both ways. An arc is in both
/// lists, with its middle node in `out` alone.
struct Graph {
    out: Lists,
    inn: Lists<[u32; 2]>,
}

/// `f(scratch, items, out)` over `items`, `grain` at a time, over the
/// workers when there is more than that: `out` is the slot of those items
/// in the result. What an item gives does not depend on the worker (every
/// search starts from clean scratch), so neither does the hierarchy.
fn share<T: Send + Default + Clone>(
    items: &[u32],
    grain: usize,
    workers: &mut [Witness],
    f: impl Fn(&mut Witness, &[u32], &mut T) + Sync,
) -> Vec<T> {
    let mut slots = vec![T::default(); items.len().div_ceil(grain)];
    let n = workers.len().min(slots.len() / 2);
    if n < 2 {
        for (some, slot) in items.chunks(grain).zip(&mut slots) {
            f(&mut workers[0], some, slot);
        }
        return slots;
    }
    let next = Mutex::new(items.chunks(grain).zip(&mut slots));
    crate::sys::scoped(workers[..n].iter_mut(), |w| loop {
        // nothing panics while the lock is held
        let taken = next.lock().unwrap_or_else(|e| e.into_inner()).next();
        let Some((some, slot)) = taken else { break };
        f(w, some, slot);
    });
    slots
}

/// Contract the graph whose arcs leaving each node are `out` (at most one
/// from a node to another, none to itself, of 1 second or more each, with the
/// weights of `W`), over `n_threads` threads. `None` when `cancel` is cancelled first.
///
/// Each round takes the nodes that come before all their neighbours in the
/// order of importance (ties by number), so that no two of them are
/// neighbours, and the outcome is that of removing them one after the
/// other in the order of their numbers. When it is the turn of `x`, the
/// nodes of the round before it are gone and those after it are still
/// there, and no arc of `x` has changed since the round began, as each of
/// the others only adds and removes arcs between its own neighbours, none
/// of which is in the round. So the shortcuts of `x` may be found over the
/// graph as it was when the round began, by all threads at once, as long
/// as the ways found instead keep off the nodes before it: their arcs are
/// still there at its turn. The order the shortcuts are then added in is
/// that of the nodes. The result does not depend on the number of threads.
///
/// The importance of a node is worked out when the contraction starts, and
/// again when a neighbour has gone since the last time and it would be its
/// turn: it waits if it has become more important than a neighbour.
pub(super) fn contract<W: Weight>(
    out: Lists,
    n_threads: usize,
    cancel: &CancelToken,
    mut progress: impl FnMut(usize, usize),
) -> Option<Contracted> {
    if cancel.is_cancelled() {
        return None;
    }
    let n = out.span.len();
    let inn = out.reversed();
    let mut g = Graph { out, inn };
    let mut workers: Vec<Witness> = (0..n_threads.max(1)).map(|_| Witness::new()).collect();
    // how many neighbours of a node have gone, and how deep it is over
    // them: they spread the contraction evenly
    let mut lost = vec![(0u16, 0u16); n];
    let mut gone = vec![false; n];
    let mut prio = vec![0i32; n];
    // the nodes whose importance is to be worked out (again)
    let mut stale = vec![true; n];
    let weigh = |g: &Graph, gone: &[bool], lost: &[(u16, u16)], w: &mut Witness, settle, x: u32| {
        let mut added = 0i32;
        w.shortcuts::<W>(g, gone, x, settle, |_, _, _| added += 1);
        let degree = (g.out.of(x).len() + g.inn.of(x).len()) as i32;
        let (deleted, level) = lost[x as usize];
        2 * added - degree + i32::from(deleted) + i32::from(level)
    };
    let mut remaining: Vec<u32> = (0..n as u32).collect();
    let mut order: Vec<u32> = Vec::with_capacity(n);
    let (mut up, mut down) = (Kept::new(n, g.out.len()), Kept::new(n, g.out.len()));
    let (mut shortcuts, mut rounds) = (0, 0);
    // (kept from one round to the next: what is let go of a thousand times
    // may stay with the process)
    let (mut round, mut again) = (Vec::new(), Vec::new());
    while !remaining.is_empty() {
        let settle =
            (WITNESS_PER_ARC * g.out.len() / remaining.len()).clamp(WITNESS_LEAST, WITNESS_MOST);
        let grain = (4 * SEARCHES * remaining.len() / g.out.len().max(1)).clamp(1, SEARCHES);
        rounds += 1;
        // the first of their neighbours, by what is known of them
        let first = |prio: &[i32], x: u32| {
            let k = (prio[x as usize], x);
            let before = |y: u32| k < (prio[y as usize], y);
            g.out.of(x).iter().all(|a| before(a.node)) && g.inn.of(x).iter().all(|a| before(a[0]))
        };
        round.clear();
        again.clear();
        if rounds > 1 {
            let some = share(
                &remaining,
                LOOKS,
                &mut workers,
                |_, xs, out: &mut Vec<u32>| {
                    out.extend(xs.iter().copied().filter(|&x| first(&prio, x)));
                },
            );
            some.iter().for_each(|some| round.extend_from_slice(some));
            again.extend(round.iter().copied().filter(|&x| stale[x as usize]));
        }
        // (in the first round, all)
        let again = if rounds > 1 { &again } else { &remaining };
        for some in again.chunks(16 * BATCH) {
            if cancel.is_cancelled() {
                return None;
            }
            let settle = settle / ESTIMATE_LESS;
            let fresh = share(some, grain, &mut workers, |w, xs, out: &mut Vec<i32>| {
                out.extend(xs.iter().map(|&x| weigh(&g, &gone, &lost, w, settle, x)));
            });
            for (&x, p) in some.iter().zip(fresh.into_iter().flatten()) {
                prio[x as usize] = p;
                stale[x as usize] = false;
            }
        }
        // (none may be left: then the next round is of others)
        if rounds > 1 {
            round.retain(|&x| first(&prio, x));
        } else {
            let all = remaining.iter().copied();
            round.extend(all.filter(|&x| first(&prio, x)));
        }
        for &x in &round {
            gone[x as usize] = true;
        }
        for batch in round.chunks(BATCH) {
            if cancel.is_cancelled() {
                return None;
            }
            let found = share(
                batch,
                grain,
                &mut workers,
                |w, xs, out: &mut Vec<Shortcut>| {
                    for &x in xs {
                        w.shortcuts::<W>(&g, &gone, x, settle, |u, v, secs| {
                            out.push((u, v, secs, x));
                        });
                    }
                },
            );
            for &x in batch {
                order.push(x);
                let level = lost[x as usize].1.saturating_add(1);
                let mut leave = |y: u32| {
                    let l = &mut lost[y as usize];
                    l.0 = l.0.saturating_add(1);
                    l.1 = l.1.max(level);
                    stale[y as usize] = true;
                };
                for k in 0..g.out.of(x).len() {
                    let arc = g.out.of(x)[k];
                    up.push(arc);
                    // (one of several, when there are: they all go)
                    g.inn.remove(arc.node, x);
                    leave(arc.node);
                }
                up.end_of_node();
                for k in 0..g.inn.of(x).len() {
                    let [y, secs] = g.inn.of(x)[k];
                    let there = g.out.remove(y, x).expect("an arc is in both lists");
                    debug_assert!(W::MARKED || there.secs == secs);
                    down.push(Arc { node: y, ..there });
                    leave(y);
                }
                down.end_of_node();
                g.out.drop_list(x);
                g.inn.drop_list(x);
            }
            for &(u, v, secs, mid) in found.iter().flatten() {
                g.out.add::<W>(u, Arc { node: v, secs, mid });
                g.inn.add::<W>(v, [u, secs]);
                shortcuts += 1;
            }
        }
        remaining.retain(|&x| !gone[x as usize]);
        g.out.slim();
        g.inn.slim();
        progress(order.len(), n);
    }
    drop((g, workers, lost, gone, prio, stale, remaining));
    drop((round, again));
    let mut rank = vec![0u32; n];
    for (r, &x) in order.iter().enumerate() {
        rank[x as usize] = r as u32;
    }
    drop(order);
    let (up, down) = (up.finish::<W>(&rank), down.finish::<W>(&rank));
    Some(Contracted {
        rank,
        up,
        down,
        shortcuts,
        rounds,
    })
}

#[cfg(test)]
mod tests {
    use super::super::weight::{Marked, Plain};
    use super::*;
    use crate::street::link::tests::Rng;

    /// The lists hold what as many vectors do, whatever is added, removed
    /// and packed, and take no more room than they need once slimmed.
    fn compare_lists<W: Weight>() {
        let n = 1_000;
        let mut rng = Rng(77);
        let mut below = |n: usize| (rng.unit() * n as f64) as usize;
        let mut lists = Lists::<[u32; 2]>::packed(Vec::new(), vec![(0, 0); n]);
        let mut plain: Vec<Vec<[u32; 2]>> = vec![Vec::new(); n];
        let (mut largest, mut most) = (0, 0);
        for step in 0..200_000 {
            // (they grow, and then most of them go)
            let (x, y) = (below(n), below(40) as u32);
            if below(10) < if step < 100_000 { 9 } else { 1 } {
                let weight = W::weight(below(1_000) as u32, below(8) as u8);
                lists.add::<W>(x as u32, [y, weight]);
                let same = |a: &&[u32; 2]| a[0] == y;
                let to = plain[x].iter().filter(same);
                if !to.clone().any(|a| W::as_good(a[1], weight)) {
                    most = most.max(to.count());
                    plain[x].retain(|a| a[0] != y || !W::as_good(weight, a[1]));
                    plain[x].push([y, weight]);
                }
            } else if below(20) == 0 {
                lists.drop_list(x as u32);
                plain[x].clear();
            } else {
                let there = lists.remove(x as u32, y);
                let i = plain[x].iter().position(|a| Some(*a) == there);
                assert_eq!(i.is_some(), plain[x].iter().any(|a| a[0] == y));
                i.map(|i| plain[x].swap_remove(i));
            }
            if step % 97 == 0 {
                largest = largest.max(lists.arcs.capacity());
                lists.slim();
                let needed = with_room(lists.len());
                assert!(2 * lists.arcs.capacity() <= 3 * needed, "step {step}");
            }
            if step % 500 == 0 {
                assert_eq!(lists.len(), plain.iter().map(Vec::len).sum::<usize>());
                for (x, plain) in (0..).zip(&plain) {
                    let (mut a, mut b) = (lists.of(x).to_vec(), plain.clone());
                    a.sort_unstable();
                    b.sort_unstable();
                    assert_eq!(a, b, "step {step}");
                }
            }
        }
        assert!(2 * lists.arcs.capacity() < largest);
        // (several arcs between two nodes, where there are marks)
        assert_eq!(most > 1, W::MARKED);
    }

    #[test]
    fn lists_are_those_of_as_many_vectors() {
        compare_lists::<Plain>();
        compare_lists::<Marked>();
    }
}
