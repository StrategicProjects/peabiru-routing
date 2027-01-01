//! The fastest car trip between two places, by the hierarchy.

use super::table::Table;
use super::weight::Reading;
use super::{CarHierarchy, NONE};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Where a trip starts: a node, and the seconds to it.
pub(crate) type Start = (u32, u32);

/// Where a trip can end: a node, and the seconds from it on.
pub(crate) type End = (u32, u32);

/// A label: seconds, the node before, and the arc between the two in the
/// arrays of its side.
#[derive(Clone, Copy, Default)]
struct Label {
    secs: u32,
    from: u32,
    arc: u32,
}

/// One of the two searches, which only goes up.
struct Half {
    labels: Table<Label>,
    heap: BinaryHeap<Reverse<u64>>,
}

impl Half {
    fn new() -> Self {
        Half {
            labels: Table::new(),
            heap: BinaryHeap::new(),
        }
    }

    fn offer(&mut self, node: u32, label: Label) {
        let none = Label {
            secs: NONE,
            ..label
        };
        let l = self.labels.entry(node, none);
        if label.secs < l.secs {
            *l = label;
            self.heap
                .push(Reverse(u64::from(label.secs) << 32 | u64::from(node)));
        }
    }

    /// The seconds of the next label to settle.
    fn next(&self) -> Option<u32> {
        self.heap.peek().map(|k| (k.0 >> 32) as u32)
    }

    /// The nodes from the start of the search to `x`, with the arcs.
    fn back(&self, x: u32) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        let mut l = self.labels.get(x).expect("labelled");
        while l.from != NONE {
            out.push((l.from, l.arc));
            l = self.labels.get(l.from).expect("labelled");
        }
        out
    }
}

/// The scratch of the queries, for one thread.
pub(crate) struct Scratch {
    out: Half,
    back: Half,
    /// Nodes settled by both searches since the scratch was made.
    pub(crate) settled: u64,
}

impl Scratch {
    pub(crate) fn new() -> Self {
        Scratch {
            out: Half::new(),
            back: Half::new(),
            settled: 0,
        }
    }
}

/// A fastest way through the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Way {
    /// Seconds, those before the first node and after the last included.
    pub(crate) secs: u32,
    /// The end it takes.
    pub(crate) end: u32,
    /// The nodes from the start to the end; none when an arc could not be
    /// unpacked, which no hierarchy made or read here has.
    pub(crate) nodes: Vec<u32>,
}

impl CarHierarchy {
    /// The fastest way from one of `starts` to one of `ends` of less than
    /// `below` seconds that enters no street with one of the marks `ban`
    /// (the start may be on one), `None` when there is none.
    ///
    /// An arc with one of the marks is as if it were not there, here and in
    /// what follows: without those arcs, what is left is a hierarchy of the
    /// streets without the marks ([`weight`](super::weight)). One without
    /// marks is only asked for `ban` 0.
    ///
    /// Two searches, one from the starts along the arcs to higher nodes and
    /// one from the ends back along the arcs from higher nodes. For any two
    /// nodes the hierarchy has a fastest way that first only goes up and
    /// then only down ([`contract`](super::contract)), so the searches meet
    /// at its highest node, each with its fastest time to it.
    ///
    /// Each search stops once the least time it has left is not below the
    /// best way found: a way through a node settled later takes that long
    /// at least.
    ///
    /// A node is not gone on from ("stalled") when an arc from a higher
    /// node this search has labelled gives it less time than its own label:
    /// the label is then not the fastest time to the node, so that no
    /// fastest way goes up through it. On the way the searches are to
    /// find, every node of the going-up part has its fastest time as its
    /// label when it is settled (from the start on, one after the other),
    /// so none of these is ever stalled. This holds for any costs of 0 or
    /// more, whatever they stand for: turn costs and restrictions are in
    /// the nodes and the arcs.
    pub(crate) fn fastest(
        &self,
        starts: &[Start],
        ends: &[End],
        below: u32,
        ban: u8,
        s: &mut Scratch,
    ) -> Option<Way> {
        debug_assert!(self.marked || ban == 0);
        let weights = Reading::of(self.marked);
        let banned = weights.banned(ban);
        let Scratch { out, back, settled } = s;
        for (half, seeds) in [(&mut *out, starts), (&mut *back, ends)] {
            half.labels.clear();
            half.heap.clear();
            for &(node, secs) in seeds {
                let (from, arc) = (NONE, NONE);
                half.offer(node, Label { secs, from, arc });
            }
        }
        let mut best = below;
        let mut top = NONE;
        loop {
            // the search with the least time left goes on
            let (a, b) = (out.next().unwrap_or(NONE), back.next().unwrap_or(NONE));
            if a.min(b) >= best {
                break;
            }
            let (this, other, go, against) = if a <= b {
                (&mut *out, &*back, &self.up, &self.down)
            } else {
                (&mut *back, &*out, &self.down, &self.up)
            };
            let Some(Reverse(key)) = this.heap.pop() else {
                break;
            };
            let (secs, x) = ((key >> 32) as u32, key as u32);
            if this.labels.get(x).is_some_and(|l| l.secs < secs) {
                continue;
            }
            *settled += 1;
            if let Some(l) = other.labels.get(x) {
                let sum = secs.saturating_add(l.secs);
                if sum < best {
                    best = sum;
                    top = x;
                }
            }
            let stalled = against.of(x).iter().any(|&[y, w]| {
                w & banned == 0
                    && this
                        .labels
                        .get(y)
                        .is_some_and(|l| l.secs.saturating_add(weights.secs(w)) < secs)
            });
            if stalled {
                continue;
            }
            for (i, &[y, w]) in go.range(x).zip(go.of(x)) {
                if w & banned != 0 {
                    continue;
                }
                let to = secs.saturating_add(weights.secs(w));
                if to < best {
                    let (from, arc) = (x, i as u32);
                    let secs = to;
                    this.offer(y, Label { secs, from, arc });
                }
            }
        }
        if top == NONE {
            return None;
        }
        let mut nodes = Vec::new();
        let mut steps = 2 * self.edge.len();
        let mut whole = true;
        let mut upward = out.back(top);
        upward.reverse();
        nodes.push(upward.first().map_or(top, |a| a.0));
        for (k, &(from, arc)) in upward.iter().enumerate() {
            let to = upward.get(k + 1).map_or(top, |a| a.0);
            let arc = (self.up.arcs[arc as usize][1], self.up.mid[arc as usize]);
            whole = whole && self.unpack((from, to, arc), &mut steps, &mut nodes);
        }
        let mut at = top;
        for (to, arc) in back.back(top) {
            let arc = (self.down.arcs[arc as usize][1], self.down.mid[arc as usize]);
            whole = whole && self.unpack((at, to, arc), &mut steps, &mut nodes);
            at = to;
        }
        if !whole {
            nodes.clear();
        }
        Some(Way {
            secs: best,
            end: at,
            nodes,
        })
    }

    /// Append the nodes after the first of an arc: from, to, and its weight
    /// and middle node. Whether it could be done.
    ///
    /// The middle node may have several arcs to one of the two, with other
    /// marks, though never more than eight: the halves are those whose
    /// weights make that of the arc.
    ///
    /// A shortcut stands for two arcs of its middle node, which comes
    /// before both its ends, so this ends. Reading a file checks that
    /// ([`CarHierarchy::load_nodes`]), and this does not count on it: `steps`,
    /// the arcs that may still be taken off the stack for the whole way,
    /// starts at twice the nodes there are. A fastest way repeats no node,
    /// as every arc takes a second at least; so it has fewer arcs than
    /// there are nodes, and fewer shortcuts than that were taken apart for
    /// them. No number of the file sets that bound, nor, as a step puts
    /// two arcs on the stack at most, how far the stack grows.
    fn unpack(&self, arc: (u32, u32, (u32, u32)), steps: &mut usize, nodes: &mut Vec<u32>) -> bool {
        let weights = Reading::of(self.marked);
        let mut todo = vec![arc];
        while let Some((u, v, (weight, mid))) = todo.pop() {
            if *steps == 0 {
                return false;
            }
            *steps -= 1;
            if mid == NONE {
                nodes.push(v);
                continue;
            }
            // the two halves, as `mid` left them behind
            let down = self.down.to(mid, u, self.marked);
            let up = self.up.to(mid, v, self.marked);
            let halves = down.flat_map(|a| up.clone().map(move |b| (a, b)));
            let mut halves = halves.filter(|(a, b)| weights.sum(a.0, b.0) == weight);
            let Some((first, second)) = halves.next() else {
                return false;
            };
            todo.push((mid, v, second));
            todo.push((u, mid, first));
        }
        true
    }
}
