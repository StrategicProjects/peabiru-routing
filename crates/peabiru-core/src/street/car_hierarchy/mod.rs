//! The contraction hierarchy of the car trips from a place to another:
//! direct car itineraries and driving directions.
//!
//! The search of [`p2p`](super::p2p) looks at a part of the network that
//! grows with the trip, and needs tables of the whole network that take
//! half a minute to make for a large country. The hierarchy is made once,
//! when the network is built ([`BuildOptions::car_hierarchy`]
//! (crate::BuildOptions::car_hierarchy)), is saved with it, and answers with
//! a few thousand nodes whatever the distance.
//!
//! Its trips take the seconds of that search's, on every pair of places:
//!
//! - the graph ([`states`]) has a node for every edge and progress through
//!   turn restrictions a car can be at, and the search's own costs for its
//!   arcs, so its ways are those of the search;
//! - its contraction ([`contract`]) and its queries ([`query`]) are exact;
//! - the two ends and the time limit are the search's ([`CarHierarchy::trip`]).
//!
//! Among ways of the same seconds, the two may take different ones.
//!
//! The hierarchy of the car matrices ([`ch`](super::ch)) is another one:
//! it has no turn restrictions, keeps no middle nodes and is made when a
//! matrix is worth it.

mod ahead;
pub(crate) mod check;
mod contract;
mod query;
mod saved;
mod states;
mod table;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use ahead::SecondsTo;
pub(crate) use query::Scratch;

use super::labels::cms_to_ms;
use super::link::Split;
use super::p2p::AtEnds;
use super::router::{advance_restrictions, car_turn_cost};
use super::StreetNetwork;
use crate::flat::Flat;
use crate::CancelToken;
use contract::Side;
use states::{plain_progress, Nodes, Progress};

/// No node, no arc.
const NONE: u32 = u32::MAX;

/// See the module. The nodes are numbered in the order they were
/// contracted: every arc kept goes up or comes from above.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CarHierarchy {
    /// The plain node of each directed edge, `NONE` when no car may use it.
    plain: Flat<u32>,
    /// The edge of each node.
    edge: Flat<u32>,
    /// The extra nodes, by edge and progress: edge, node, and where the
    /// progress ends in `extra_progress` (it starts where the one before
    /// ends).
    extra_edge: Flat<u32>,
    extra_node: Flat<u32>,
    extra_end: Flat<u32>,
    extra_progress: Flat<[u32; 2]>,
    /// The arcs from each node to higher ones, and into it from them.
    up: Side,
    down: Side,
}

/// What a contraction did.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Made {
    pub(crate) nodes: usize,
    pub(crate) extra_nodes: usize,
    /// Arcs of the graph before the contraction.
    pub(crate) arcs: usize,
    pub(crate) shortcuts: usize,
    /// Arcs kept.
    pub(crate) kept: usize,
    pub(crate) rounds: usize,
}

/// A trip the hierarchy found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Trip {
    /// Seconds from the origin to the place on the destination's edge.
    pub(crate) secs: i32,
    /// The directed edges travelled to their ends, the one of the start
    /// first.
    pub(crate) edges: Vec<u32>,
    /// The directed edge the destination is on, as entered.
    pub(crate) onto: u32,
}

impl CarHierarchy {
    /// Which of its arrays are used where a saved network is.
    #[cfg(test)]
    pub(crate) fn in_place(&self) -> Vec<(&'static str, bool)> {
        vec![
            ("plain", self.plain.is_in_place()),
            ("edge", self.edge.is_in_place()),
            ("extra_edge", self.extra_edge.is_in_place()),
            ("extra_node", self.extra_node.is_in_place()),
            ("extra_end", self.extra_end.is_in_place()),
            ("extra_progress", self.extra_progress.is_in_place()),
            ("up.off", self.up.off.is_in_place()),
            ("up.arcs", self.up.arcs.is_in_place()),
            ("up.mid", self.up.mid.is_in_place()),
            ("down.off", self.down.off.is_in_place()),
            ("down.arcs", self.down.arcs.is_in_place()),
            ("down.mid", self.down.mid.is_in_place()),
        ]
    }

    /// The hierarchy of `net`, over up to `n_threads` threads (0 = all
    /// cores), the same for any number of them; `None` when `cancel` is
    /// cancelled. `progress(done, all)` is told the nodes contracted after
    /// every round.
    pub(crate) fn of(
        net: &StreetNetwork,
        n_threads: usize,
        cancel: &CancelToken,
        progress: impl FnMut(usize, usize),
    ) -> Option<(CarHierarchy, Made)> {
        let nodes = Nodes::of(net);
        let graph = nodes.arcs(net);
        let mut made = Made {
            nodes: nodes.edge.len(),
            extra_nodes: nodes.extra.len(),
            arcs: graph.len(),
            ..Made::default()
        };
        let n_threads = super::router::worker_threads(n_threads, usize::MAX);
        let c = contract::contract(graph, n_threads, cancel, progress)?;
        made.shortcuts = c.shortcuts;
        made.rounds = c.rounds;
        made.kept = c.up.len() + c.down.len();
        let Nodes {
            mut plain,
            edge: edge_of,
            extra,
        } = nodes;
        for x in plain.iter_mut().filter(|x| **x != NONE) {
            *x = c.rank[*x as usize];
        }
        let mut edge = vec![0u32; edge_of.len()];
        for (&r, &e) in c.rank.iter().zip(&edge_of) {
            edge[r as usize] = e;
        }
        let first_extra = edge_of.len() - extra.len();
        let mut h = CarHierarchy {
            plain: plain.into(),
            edge: edge.into(),
            extra_node: c.rank[first_extra..].to_vec().into(),
            up: c.up,
            down: c.down,
            ..CarHierarchy::default()
        };
        for (e, at) in extra {
            h.extra_edge.push(e);
            h.extra_progress.extend(at.iter().map(|&(r, pos)| [r, pos]));
            h.extra_end.push(h.extra_progress.len() as u32);
        }
        Some((h, made))
    }

    /// The nodes on edge `e`, each with its progress through restrictions.
    fn nodes_on<'a>(
        &'a self,
        net: &'a StreetNetwork,
        e: u32,
    ) -> impl Iterator<Item = (u32, Progress)> + 'a {
        let plain = self.plain[e as usize];
        let from = self.extra_edge.partition_point(|&x| x < e);
        let extra = self.extra_edge[from..]
            .iter()
            .take_while(move |&&x| x == e)
            .enumerate()
            .map(move |(k, _)| {
                let i = from + k;
                let start = i.checked_sub(1).map_or(0, |j| self.extra_end[j]);
                let at = &self.extra_progress[start as usize..self.extra_end[i] as usize];
                (
                    self.extra_node[i],
                    at.iter().map(|a| (a[0], a[1])).collect(),
                )
            });
        (plain != NONE)
            .then(|| (plain, plain_progress(net, e)))
            .into_iter()
            .chain(extra)
    }

    /// The fastest trip from `starts` to `to`, within `limit` seconds (0:
    /// no limit) as the search of [`p2p`](super::p2p) counts it; `None`
    /// when there is none.
    ///
    /// `starts` are the search's own start states, one or two: a directed
    /// edge, at the end of which the car is after so many seconds, in no
    /// restriction but those that start on it. The trip ends on `to`'s
    /// edge, entered from either end that a car may enter it by, after a
    /// turn that no restriction the car is in may forbid. At the ends of the
    /// edge where the place is (`there`), it ends with getting there, by
    /// any way in, with no turn.
    ///
    /// The limit: the search keeps a state only when its time is below it,
    /// except the start states, and times only grow. So a trip counts when
    /// the time at the end of its last whole edge is below the limit,
    /// whatever the part of the destination's edge adds, or when it has no
    /// other edge than that of a start.
    pub(crate) fn trip(
        &self,
        net: &StreetNetwork,
        starts: &[(u32, i32)],
        (to, there): (&Split, AtEnds),
        limit: i32,
        s: &mut Scratch,
    ) -> Option<Trip> {
        let limit = match limit {
            0 => u32::MAX,
            l => l.max(0) as u32,
        };
        // the ends: node, seconds from it on, the edge entered
        let mut ends: Vec<(u32, u32, u32)> = Vec::new();
        for (onto, vertex, mm) in [
            (to.edge, to.vertex0, to.distance0_mm),
            (to.edge + 1, to.vertex1, to.distance1_mm),
        ] {
            let there = there[onto as usize % 2];
            if net.edge_flags[onto as usize] & super::flags::ALLOWS_CAR == 0 && !there {
                continue;
            }
            let speed = f64::from(cms_to_ms(net.edge_speed_cms[onto as usize]));
            let along = (f64::from(mm) / 1000.0 / speed + 0.5).floor() as i32;
            for &e in net.in_edges(vertex as usize) {
                if there {
                    let nodes = self.nodes_on(net, e);
                    ends.extend(nodes.map(|(node, _)| (node, 0, onto)));
                    continue;
                }
                let turn = car_turn_cost(net.out_angle(e as usize), net.in_angle(onto as usize));
                for (node, at) in self.nodes_on(net, e) {
                    if advance_restrictions(net, &at, onto).is_some() {
                        ends.push((node, (turn + along) as u32, onto));
                    }
                }
            }
        }
        let starts: Vec<(u32, u32)> = starts
            .iter()
            .map(|&(e, secs)| (self.plain[e as usize], secs as u32))
            .filter(|s| s.0 != NONE)
            .collect();
        // The trips of no edge but the start's, which have no limit. Ends
        // are few, and a node is the start of one edge entered or the
        // other.
        let mut best: Option<(u32, Vec<u32>, u32)> = None;
        for &(x, at) in &starts {
            for &(y, rest, onto) in &ends {
                let secs = at.saturating_add(rest);
                if x == y && best.as_ref().map_or(true, |b| secs < b.0) {
                    best = Some((secs, vec![x], onto));
                }
            }
        }
        // The fastest trip of all. It is below the limit plus the longest
        // end if it counts, so nothing past that is looked for.
        let seeds: Vec<(u32, u32)> = ends.iter().map(|&(x, rest, _)| (x, rest)).collect();
        let longest = seeds.iter().map(|x| x.1).max()?;
        let mut below = limit.saturating_add(longest);
        if let Some(b) = &best {
            below = below.min(b.0);
        }
        if let Some(way) = self.fastest(&starts, &seeds, below, s) {
            // the faster of the ends at that node, if it has two
            let taken = ends.iter().filter(|x| x.0 == way.end);
            let &(_, rest, onto) = taken.min_by_key(|x| x.1)?;
            if way.secs - rest < limit {
                best = Some((way.secs, way.nodes, onto));
            } else {
                // It gets to its last edge too late, by some seconds, but
                // one of the others may be in time with a longer end: each
                // is asked for on its own.
                for &(x, rest, onto) in &ends {
                    let Some(way) = self.fastest(&starts, &[(x, 0)], limit, s) else {
                        continue;
                    };
                    let secs = way.secs.saturating_add(rest);
                    if best.as_ref().map_or(true, |b| secs < b.0) {
                        best = Some((secs, way.nodes, onto));
                    }
                }
            }
        }
        let (secs, nodes, onto) = best?;
        Some(Trip {
            secs: i32::try_from(secs).ok()?,
            edges: nodes.iter().map(|&x| self.edge[x as usize]).collect(),
            onto,
        })
    }
}
