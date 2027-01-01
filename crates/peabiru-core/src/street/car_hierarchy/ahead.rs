//! The seconds a car needs from where it is to the nearest of some
//! junctions, for a search that aims at them.
//!
//! The estimates that the searches make ([`CarBound`](crate::street::p2p::CarBound))
//! come from tables of the whole network. The hierarchy has the seconds
//! themselves: one search from the junctions back up, once, and from each
//! node that is asked about the ways up from it, which are kept. Both look
//! at some hundreds or thousands of nodes whatever the network.

use super::table::Table;
use super::weight::Reading;
use super::{CarHierarchy, NONE};
use crate::street::StreetNetwork;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub(crate) struct SecondsTo<'a> {
    h: &'a CarHierarchy,
    weights: Reading,
    /// Of the nodes a way down to a junction starts at: its seconds.
    down: Table<u32>,
    /// The seconds from the nodes looked at, `NONE` where no way is.
    known: Table<u32>,
}

impl<'a> SecondsTo<'a> {
    pub(crate) fn new(
        h: &'a CarHierarchy,
        net: &StreetNetwork,
        junctions: &[usize],
    ) -> SecondsTo<'a> {
        let weights = Reading::of(h.marked);
        let mut down = Table::<u32>::new();
        let mut heap = BinaryHeap::new();
        let offer = |down: &mut Table<u32>, heap: &mut BinaryHeap<_>, x: u32, secs: u32| {
            let known = down.entry(x, NONE);
            if secs < *known {
                *known = secs;
                heap.push(Reverse((secs, x)));
            }
        };
        for &v in junctions {
            for &e in net.in_edges(v) {
                for x in h.numbers_on(e) {
                    offer(&mut down, &mut heap, x, 0);
                }
            }
        }
        while let Some(Reverse((secs, x))) = heap.pop() {
            if down.get(x).is_some_and(|known| known < secs) {
                continue;
            }
            for &[y, w] in h.down.of(x) {
                offer(
                    &mut down,
                    &mut heap,
                    y,
                    secs.saturating_add(weights.secs(w)),
                );
            }
        }
        SecondsTo {
            h,
            weights,
            down,
            known: Table::new(),
        }
    }

    /// Seconds from the end of directed edge `e` to the nearest junction, 0
    /// at one; `None` when a car gets to none. Never more than a car needs:
    /// in the middle of a turn restriction, which this is not told, it may
    /// need more.
    pub(crate) fn after(&mut self, e: u32) -> Option<u32> {
        let h = self.h;
        let least = h.numbers_on(e).map(|x| self.left_at(x)).min()?;
        (least != NONE).then_some(least)
    }

    /// Every fastest way goes up first and then only down, so it is a way
    /// down from the node or starts with an arc up. The arcs go to nodes of
    /// higher numbers, which ends this.
    fn left_at(&mut self, x: u32) -> u32 {
        let mut todo = vec![x];
        while let Some(&x) = todo.last() {
            if self.known.get(x).is_some() {
                todo.pop();
                continue;
            }
            let mut least = self.down.get(x).unwrap_or(NONE);
            let before = todo.len();
            for &[y, w] in self.h.up.of(x).iter().filter(|a| a[0] > x) {
                match self.known.get(y) {
                    Some(secs) => least = least.min(secs.saturating_add(self.weights.secs(w))),
                    None => todo.push(y),
                }
            }
            if todo.len() == before {
                *self.known.entry(x, NONE) = least;
                todo.pop();
            }
        }
        self.known.get(x).unwrap_or(NONE)
    }
}

impl CarHierarchy {
    /// The nodes on edge `e`, as [`CarHierarchy::nodes_on`] without their
    /// progress.
    fn numbers_on(&self, e: u32) -> impl Iterator<Item = u32> + '_ {
        let plain = self.plain[e as usize];
        let from = self.extra_edge.partition_point(|&x| x < e);
        let extra = self.extra_edge[from..].iter().take_while(move |&&x| x == e);
        let extra = extra.zip(&self.extra_node[from..]).map(|(_, &x)| x);
        (plain != NONE).then_some(plain).into_iter().chain(extra)
    }
}
