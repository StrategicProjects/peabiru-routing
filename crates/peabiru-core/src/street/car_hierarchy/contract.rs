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
//! The graph of a country has tens of millions of nodes, so everything here
//! is laid out in a few flat arrays: the arcs of the nodes still there
//! ([`Lists`]), which shrink as the arrays of the hierarchy grow.

use super::table::Table;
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
    pub(super) secs: u32,
    pub(super) mid: u32,
}

/// A list of arcs per node, in one array. A list that outgrows its place
/// moves to the end of the array; when the array is full, the lists are
/// packed again.
pub(super) struct Lists {
    arcs: Vec<Arc>,
    /// Start and length of each list.
    span: Vec<(u32, u32)>,
    /// The lists that start before this place are packed: there is no room
    /// after them. Any other has room for the next power of two.
    packed: usize,
    /// Arcs in all the lists.
    live: usize,
}

impl Lists {
    /// Lists laid end to end, `span` over `arcs`.
    pub(super) fn packed(arcs: Vec<Arc>, span: Vec<(u32, u32)>) -> Self {
        Lists {
            packed: arcs.len(),
            live: arcs.len(),
            arcs,
            span,
        }
    }

    /// The lists the other way round: per node, the arcs into it.
    pub(super) fn reversed(&self) -> Self {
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
        let none = Arc {
            node: NONE,
            secs: 0,
            mid: NONE,
        };
        let mut arcs = vec![none; self.arcs.len()];
        for x in 0..n as u32 {
            for a in self.of(x) {
                let s = &mut span[a.node as usize];
                arcs[(s.0 + s.1) as usize] = Arc { node: x, ..*a };
                s.1 += 1;
            }
        }
        Lists::packed(arcs, span)
    }

    /// Arcs in all the lists.
    pub(super) fn len(&self) -> usize {
        self.live
    }

    #[inline]
    pub(super) fn of(&self, x: u32) -> &[Arc] {
        let (start, len) = self.span[x as usize];
        &self.arcs[start as usize..(start + len) as usize]
    }

    /// Take the arc of `x` to `node` out.
    fn remove(&mut self, x: u32, node: u32) {
        let (start, len) = self.span[x as usize];
        let list = &mut self.arcs[start as usize..(start + len) as usize];
        if let Some(i) = list.iter().position(|a| a.node == node) {
            list.swap(i, len as usize - 1);
            self.span[x as usize].1 -= 1;
            self.live -= 1;
        }
    }

    /// Drop the list of `x`.
    fn drop_list(&mut self, x: u32) {
        self.live -= self.span[x as usize].1 as usize;
        self.span[x as usize] = (0, 0);
    }

    /// Add an arc to the list of `x`, or make the one to the same node as
    /// fast as it when it is slower.
    fn add(&mut self, x: u32, arc: Arc) {
        let (start, len) = self.span[x as usize];
        let (from, n) = (start as usize, len as usize);
        if let Some(a) = self.arcs[from..from + n]
            .iter_mut()
            .find(|a| a.node == arc.node)
        {
            if arc.secs < a.secs {
                *a = arc;
            }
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
        let mut lists: Vec<(u32, u32)> = Vec::new();
        for (s, x) in self.span.iter_mut().zip(0..) {
            if s.1 > 0 {
                lists.push((s.0, x));
            } else {
                s.0 = 0; // an empty list is anywhere
            }
        }
        lists.sort_unstable();
        let mut at = 0;
        for (from, x) in lists {
            // the lists before took no more room than they had, so this
            // one goes back or stays
            let s = &mut self.span[x as usize];
            let from = from as usize;
            self.arcs.copy_within(from..from + s.1 as usize, at);
            s.0 = at as u32;
            at += s.1 as usize;
        }
        self.arcs.truncate(at);
        self.packed = at;
        let wanted = at + at / 4 + room + 1024;
        assert!(
            u32::try_from(wanted).is_ok(),
            "a car hierarchy of more than 2^32 arcs"
        );
        if self.arcs.capacity() < wanted {
            self.arcs.reserve_exact(wanted - at);
        } else {
            self.arcs.shrink_to(2 * wanted);
        }
    }
}

/// The arcs a node leaves behind, one list per node end to end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Side {
    /// The arcs of node `x` are `arcs[off[x]..off[x + 1]]`.
    pub(super) off: Flat<u32>,
    /// The node at the other end, which outranks `x`, and the seconds.
    pub(super) arcs: Flat<[u32; 2]>,
    /// The middle node of each arc, `NONE` when it is one of the graph's.
    pub(super) mid: Flat<u32>,
}

impl Side {
    fn push(&mut self, list: &[Arc]) {
        if self.off.is_empty() {
            self.off.push(0);
        }
        self.arcs.extend(list.iter().map(|a| [a.node, a.secs]));
        self.mid.extend(list.iter().map(|a| a.mid));
        self.off.push(self.arcs.len() as u32);
    }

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

/// A shortcut to add: from, to, seconds, middle.
type Shortcut = (u32, u32, u32, u32);

/// The scratch of the searches for another way.
struct Witness {
    /// Seconds, and those of the way round by the middle node when the node
    /// is one looked for (0 when it is not).
    reached: Table<(u32, u32)>,
    heap: BinaryHeap<Reverse<u64>>,
}

impl Witness {
    fn new() -> Self {
        Witness {
            reached: Table::new(),
            heap: BinaryHeap::new(),
        }
    }

    /// Call `found(u, v, seconds)` for each way `u -> x -> v` for which no
    /// other of no more seconds is found, one that keeps off `x` and off
    /// the nodes before it in the round it goes in (`gone`), by a search
    /// that settles `settle` nodes at most.
    ///
    /// A search that gives up has only missed ways, and every time it
    /// holds is that of a way there is: a shortcut may then be added that
    /// is not needed, which changes no time, and none that is needed is
    /// ever left out.
    fn shortcuts(
        &mut self,
        g: &Graph,
        gone: &[bool],
        x: u32,
        settle: usize,
        mut found: impl FnMut(u32, u32, u32),
    ) {
        let outs = g.out.of(x);
        for into in g.inn.of(x) {
            let u = into.node;
            self.reached.clear();
            self.heap.clear();
            let mut bound = 0;
            // the nodes looked for that no other way is known to
            let mut left = 0;
            for o in outs {
                // a way from a node back to itself is never the fastest
                // (its seconds are 1 or more)
                if o.node != u {
                    let round = into.secs.saturating_add(o.secs);
                    bound = bound.max(round);
                    self.reached.entry(o.node, (NONE, round));
                    left += 1;
                }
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
                    if o.node == x || (o.node < x && gone[o.node as usize]) {
                        continue;
                    }
                    let d = d.saturating_add(o.secs);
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
            for o in outs {
                if let Some((secs, round)) = self.reached.get(o.node) {
                    if round > 0 && secs > round {
                        found(u, o.node, round);
                    }
                }
            }
        }
    }
}

/// The arcs between the nodes still there, both ways.
struct Graph {
    out: Lists,
    inn: Lists,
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
/// from a node to another, none to itself, of 1 second or more each), over
/// `n_threads` threads. `None` when `cancel` is cancelled first.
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
pub(super) fn contract(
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
        w.shortcuts(g, gone, x, settle, |_, _, _| added += 1);
        let degree = (g.out.of(x).len() + g.inn.of(x).len()) as i32;
        let (deleted, level) = lost[x as usize];
        2 * added - degree + i32::from(deleted) + i32::from(level)
    };
    let mut remaining: Vec<u32> = (0..n as u32).collect();
    let mut order: Vec<u32> = Vec::with_capacity(n);
    let (mut up, mut down) = (Side::default(), Side::default());
    let (mut shortcuts, mut rounds) = (0, 0);
    while !remaining.is_empty() {
        let settle =
            (WITNESS_PER_ARC * g.out.len() / remaining.len()).clamp(WITNESS_LEAST, WITNESS_MOST);
        let grain = (4 * SEARCHES * remaining.len() / g.out.len().max(1)).clamp(1, SEARCHES);
        rounds += 1;
        // the first of their neighbours, by what is known of them
        let first = |prio: &[i32], x: u32| {
            let k = (prio[x as usize], x);
            let before = |a: &Arc| k < (prio[a.node as usize], a.node);
            g.out.of(x).iter().all(before) && g.inn.of(x).iter().all(before)
        };
        let mut round: Vec<u32> = if rounds == 1 {
            remaining.clone()
        } else {
            let some = share(
                &remaining,
                LOOKS,
                &mut workers,
                |_, xs, out: &mut Vec<u32>| {
                    out.extend(xs.iter().copied().filter(|&x| first(&prio, x)));
                },
            );
            some.concat()
        };
        let again: Vec<u32> = round
            .iter()
            .copied()
            .filter(|&x| stale[x as usize])
            .collect();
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
        round.retain(|&x| first(&prio, x));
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
                        w.shortcuts(&g, &gone, x, settle, |u, v, secs| {
                            out.push((u, v, secs, x));
                        });
                    }
                },
            );
            for &x in batch {
                order.push(x);
                up.push(g.out.of(x));
                down.push(g.inn.of(x));
                let level = lost[x as usize].1.saturating_add(1);
                let mut leave = |y: u32| {
                    let l = &mut lost[y as usize];
                    l.0 = l.0.saturating_add(1);
                    l.1 = l.1.max(level);
                    stale[y as usize] = true;
                };
                for k in 0..g.out.of(x).len() {
                    let y = g.out.of(x)[k].node;
                    g.inn.remove(y, x);
                    leave(y);
                }
                for k in 0..g.inn.of(x).len() {
                    let y = g.inn.of(x)[k].node;
                    g.out.remove(y, x);
                    leave(y);
                }
                g.out.drop_list(x);
                g.inn.drop_list(x);
            }
            for &(u, v, secs, mid) in found.iter().flatten() {
                g.out.add(u, Arc { node: v, secs, mid });
                g.inn.add(v, Arc { node: u, secs, mid });
                shortcuts += 1;
            }
        }
        remaining.retain(|&x| !gone[x as usize]);
        progress(order.len(), n);
    }
    drop((g, workers, lost, gone, prio, stale, remaining));
    let mut rank = vec![0u32; n];
    for (r, &x) in order.iter().enumerate() {
        rank[x as usize] = r as u32;
    }
    drop(order);
    for side in [&mut up, &mut down] {
        if side.off.is_empty() {
            side.off.push(0); // a graph of no nodes
        }
        for a in &mut side.arcs {
            a[0] = rank[a[0] as usize];
        }
        for m in side.mid.iter_mut().filter(|m| **m != NONE) {
            *m = rank[*m as usize];
        }
        side.off.own().shrink_to_fit();
        side.arcs.own().shrink_to_fit();
        side.mid.own().shrink_to_fit();
    }
    Some(Contracted {
        rank,
        up,
        down,
        shortcuts,
        rounds,
    })
}
