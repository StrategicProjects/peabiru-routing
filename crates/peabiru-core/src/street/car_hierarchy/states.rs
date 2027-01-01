//! The graph the hierarchy of the car trips is built on: where a car can
//! be, and the seconds from there to the next place.
//!
//! What a car may do at the end of a directed edge depends on the edge and
//! on the turn restrictions it is in the middle of, so a node is a directed
//! edge together with the progress through them ([`Progress`]). Each edge a
//! car may use has its *plain* node: the car has just started whatever
//! restrictions start on that edge, and is in no other. Most restrictions
//! have no via edges and end with the next turn, so the plain nodes are all
//! that they need. A restriction with via edges goes on over these, where a
//! car that is inside it and one that is not may do different things: each
//! progress that a car can have on an edge besides the plain one is a node
//! of its own (an *extra* node), found by following the restrictions from
//! the plain nodes on. There are few, as a progress ends with the via
//! edges of its restrictions.

use super::contract::{with_room, Arc, Lists};
use super::weight::{Marked, Weight};
use super::NONE;
use crate::street::flags::{ALLOWS_CAR, LINK};
use crate::street::labels::cms_to_ms;
use crate::street::router::{
    advance_restrictions, car_turn_cost, start_restrictions, traversal_seconds,
};
use crate::street::StreetNetwork;
use std::collections::HashMap;

/// Progress through turn restrictions: `(restriction, position)` by
/// restriction, as the searches keep it.
pub(crate) type Progress = Vec<(u32, u32)>;

/// The nodes: the plain one of each edge, in the order of the edges, then
/// the extra ones by edge and progress.
pub(super) struct Nodes {
    /// The plain node of each directed edge, `NONE` when no car may use it.
    pub(super) plain: Vec<u32>,
    /// The edge of each node.
    pub(super) edge: Vec<u32>,
    /// Edge and progress of the extra nodes, which come after the plain
    /// ones.
    pub(super) extra: Vec<(u32, Progress)>,
}

/// The progress of a car that has just entered `f` and was in no
/// restriction before.
pub(crate) fn plain_progress(net: &StreetNetwork, f: u32) -> Progress {
    let mut m = Progress::new();
    start_restrictions(net, &mut m, f);
    m
}

/// Call `step(f, progress)` for every edge `f` a car at the end of `e`
/// with that progress may go on to, with the progress it then has. Two
/// connectors in a row are not allowed, as in every search.
pub(crate) fn steps(
    net: &StreetNetwork,
    e: u32,
    at: &Progress,
    mut step: impl FnMut(u32, Progress),
) {
    let link = net.edge_flags[e as usize] & LINK;
    for &f in net.out_edges(net.edge_to(e as usize)) {
        let flags = net.edge_flags[f as usize];
        if flags & ALLOWS_CAR == 0 || flags & link != 0 {
            continue;
        }
        let Some(mut m) = advance_restrictions(net, at, f) else {
            continue;
        };
        start_restrictions(net, &mut m, f);
        step(f, m);
    }
}

/// Seconds from the end of `e` to the end of `f`: the turn and the length,
/// 1 at least, as [`Router`](crate::street::p2p::Router) and the matrix
/// count a step.
#[inline]
pub(crate) fn step_seconds(net: &StreetNetwork, e: u32, f: u32) -> u32 {
    let (e, f) = (e as usize, f as usize);
    let along = traversal_seconds(net.pair_length_mm[f / 2], cms_to_ms(net.edge_speed_cms[f]));
    let turn = car_turn_cost(net.out_angle(e), net.in_angle(f));
    // speeds are 1 cm/s or more and lengths fit an i32 of millimetres, so
    // the sum is far from the largest i32
    (along + turn).max(1) as u32
}

/// The weight of the arc of that step: its seconds and, on a network with
/// road features, the marks of the edge it enters.
#[inline]
pub(super) fn step_weight(net: &StreetNetwork, e: u32, f: u32) -> u32 {
    let secs = step_seconds(net, e, f);
    match &net.features {
        Some(features) => Marked::weight(secs, features.marks(f as usize / 2)),
        None => secs,
    }
}

/// The edges that cars may use where restrictions with via edges start, in
/// order and each once, however many start there: the progress of one is as
/// long as they are many.
pub(super) fn starts_with_via(net: &StreetNetwork) -> Vec<u32> {
    let rules = net.restrictions.iter().filter(|r| !r.via_edges.is_empty());
    let by_car = |e: &u32| net.edge_flags[*e as usize] & ALLOWS_CAR != 0;
    let mut starts: Vec<u32> = rules.map(|r| r.from_edge).filter(by_car).collect();
    starts.sort_unstable();
    starts.dedup();
    starts
}

/// The extra nodes, edge and progress, in order. They come of following the
/// restrictions with via edges from where they start: from a plain node
/// whose restrictions have none, the next progress is plain already, and so
/// is that from a node in no restriction.
pub(crate) fn extra_nodes(net: &StreetNetwork) -> Vec<(u32, Progress)> {
    let mut extra: std::collections::BTreeSet<(u32, Progress)> = Default::default();
    let starts = starts_with_via(net).into_iter();
    let mut todo: Vec<(u32, Progress)> = starts.map(|e| (e, plain_progress(net, e))).collect();
    while let Some((e, at)) = todo.pop() {
        steps(net, e, &at, |f, m| {
            if m != plain_progress(net, f) && !extra.contains(&(f, m.clone())) {
                extra.insert((f, m.clone()));
                todo.push((f, m));
            }
        });
    }
    extra.into_iter().collect()
}

impl Nodes {
    pub(super) fn of(net: &StreetNetwork) -> Nodes {
        let mut plain = vec![NONE; net.n_edges()];
        let n = net
            .edge_flags
            .iter()
            .filter(|&&f| f & ALLOWS_CAR != 0)
            .count();
        let mut edge = Vec::with_capacity(n);
        for (e, &flags) in net.edge_flags.iter().enumerate() {
            if flags & ALLOWS_CAR != 0 {
                plain[e] = edge.len() as u32;
                edge.push(e as u32);
            }
        }
        let extra = extra_nodes(net);
        edge.extend(extra.iter().map(|x| x.0));
        Nodes { plain, edge, extra }
    }

    /// The arcs out of every node. Two nodes have at most one arc between
    /// them (the arcs of a node go to different edges); one from a node to
    /// itself, on an edge that ends where it starts, is left out, as it
    /// only loses time.
    pub(super) fn arcs(&self, net: &StreetNetwork) -> Lists {
        let n_plain = self.edge.len() - self.extra.len();
        let ids: HashMap<(u32, &Progress), u32> = self
            .extra
            .iter()
            .enumerate()
            .map(|(i, (e, m))| ((*e, m), (n_plain + i) as u32))
            .collect();
        let most = self
            .edge
            .iter()
            .map(|&e| {
                net.out_edges(net.edge_to(e as usize))
                    .iter()
                    .filter(|&&f| net.edge_flags[f as usize] & ALLOWS_CAR != 0)
                    .count()
            })
            .sum();
        let mut arcs = Vec::with_capacity(with_room(most));
        let mut span = Vec::with_capacity(self.edge.len());
        for (x, &e) in self.edge.iter().enumerate() {
            let at = match x.checked_sub(n_plain) {
                None => plain_progress(net, e),
                Some(i) => self.extra[i].1.clone(),
            };
            let start = arcs.len();
            steps(net, e, &at, |f, m| {
                // a progress that is not the plain one has a node: `of`
                // follows every restriction there is
                let node = if m == plain_progress(net, f) {
                    self.plain[f as usize]
                } else {
                    ids[&(f, &m)]
                };
                if node != x as u32 {
                    arcs.push(Arc {
                        node,
                        secs: step_weight(net, e, f),
                        mid: NONE,
                    });
                }
            });
            span.push((start as u32, (arcs.len() - start) as u32));
        }
        assert!(
            u32::try_from(arcs.len()).is_ok(),
            "a car hierarchy of more than 2^32 arcs"
        );
        Lists::packed(arcs, span)
    }
}
