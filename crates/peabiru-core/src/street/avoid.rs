//! The ends of a car trip that keeps off streets with some marks
//! ([`features`](super::features)), when one of its points is where no other
//! streets lead.
//!
//! Keeping off some marks is a ban: no street with one of them is entered
//! between the streets of the two points. A point may be cut off by it, as a
//! farm at the end of an unpaved road is. So, when no trip keeps the ban:
//!
//! - A point is *cut off* when no way that keeps the ban leads from it to a
//!   large part of the streets left ([`StreetNetwork::find_large_parts`]) or,
//!   for the destination, from one of these to it.
//! - From a cut off origin the car takes its *way out*: the fastest way to
//!   the end of any street of a large part, over all streets but the ferries
//!   that are banned. Of several as fast, the one that serves the trip best.
//!   The destination has its *way in*, the same backwards. Those of a point
//!   that is not cut off are nothing, and take no time.
//! - The trip goes out, then keeps the ban, and then goes in: the fastest of
//!   these.
//! - But when the points are so near each other that the fastest way between
//!   them, over all streets but the ferries that are banned, takes no longer
//!   than the way out and the way in together, it goes that way.
//!
//! These seconds are those driven. The clock of the search starts with the
//! walk from the origin to its street, which is on neither side of what is
//! compared: how fast one walks changes no trip, but for the limit when it is
//! from point to point.
//!
//! There is no such trip when a cut off point has no way out (or in) within
//! the limit, nor when none of its points is cut off.
//!
//! All of it is in whole seconds over the graph that the hierarchy is made
//! from ([`states`](super::car_hierarchy::states)), with the turn costs and
//! restrictions of every other search. The ways out and in are searched for
//! street by street, near the points; what is between them comes from the
//! hierarchy or, on a network without one, from a search.

use super::car_hierarchy::states::{extra_nodes, plain_progress, step_seconds, steps, Progress};
use super::car_hierarchy::table::Table;
use super::car_hierarchy::{ends_at, CarHierarchy, Scratch, Trip};
use super::features::FERRY;
use super::flags::{ALLOWS_CAR, LINK};
use super::link::Split;
use super::p2p::{AtEnds, CarEst};
use super::router::{advance_restrictions, start_restrictions};
use super::StreetNetwork;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// No node.
const NONE: u32 = u32::MAX;

/// A trip asked for.
pub(crate) struct Ask<'a> {
    /// The start states of the search: a directed edge, and the seconds to
    /// its end.
    pub(crate) starts: &'a [(u32, i32)],
    /// How many of them, the first, are of a trip that keeps the ban: all,
    /// but where the car enters the streets that it starts along, as it does
    /// at a junction. The others are for the way between two near points: at
    /// a junction that is cut off without them, they are to be among the
    /// first ([`is_cut_off`]).
    pub(crate) keep: usize,
    /// Those of them that are not driven: of the walk to the street.
    pub(crate) walked: i32,
    pub(crate) to: &'a Split,
    /// The ends of the destination's street that it is at.
    pub(crate) there: AtEnds,
    /// The most seconds it may take, 0 for any.
    pub(crate) limit: i32,
    /// The marks to keep off.
    pub(crate) ban: u8,
    /// Whether a search may aim at the destination by the map (the networks
    /// of some tests are on none).
    pub(crate) estimate: bool,
}

/// The hierarchy gave a way that cannot be: that of a file made up to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Broken;

/// The graph of the hierarchy, a step at a time. The node of the plain
/// progress on an edge has the number of the edge, and those of other
/// progresses come after all the edges, in their order.
struct Graph<'a> {
    net: &'a StreetNetwork,
    extra: Extra<'a>,
}

enum Extra<'a> {
    Of(&'a CarHierarchy),
    Own(Vec<(u32, Progress)>),
}

/// The seconds to a node, and the node before it.
#[derive(Clone, Copy, Default)]
struct Label {
    secs: u32,
    from: u32,
}

/// What a search of [`Graph::spread`] does.
struct Spread<'s> {
    seeds: &'s [(u32, u32)],
    /// From the ends of trips to where these come from.
    back: bool,
    ban: u8,
    /// Nothing that takes so many seconds or more is looked at.
    below: u32,
    /// Seconds that are left from a node, at least.
    ahead: Option<&'s dyn Fn(u32) -> u32>,
}

impl Graph<'_> {
    fn n_edges(&self) -> u32 {
        self.net.n_edges() as u32
    }

    fn n_extra(&self) -> usize {
        match &self.extra {
            Extra::Of(h) => h.n_extra(),
            Extra::Own(all) => all.len(),
        }
    }

    fn extra(&self, i: usize) -> (u32, Progress) {
        match &self.extra {
            Extra::Of(h) => {
                let (e, _, at) = h.extra(i);
                (e, at)
            }
            Extra::Own(all) => all[i].clone(),
        }
    }

    fn edge(&self, x: u32) -> u32 {
        match x.checked_sub(self.n_edges()) {
            None => x,
            Some(i) => self.extra(i as usize).0,
        }
    }

    fn progress(&self, x: u32) -> Progress {
        match x.checked_sub(self.n_edges()) {
            None => plain_progress(self.net, x),
            Some(i) => self.extra(i as usize).1,
        }
    }

    /// The nodes on an edge that a car may use, with their progress.
    fn nodes_on(&self, e: u32) -> Vec<(u32, Progress)> {
        if self.net.edge_flags[e as usize] & ALLOWS_CAR == 0 {
            return Vec::new();
        }
        let mut nodes = vec![(e, plain_progress(self.net, e))];
        // the first of the extra ones that is not before the edge
        let (mut lo, mut hi) = (0, self.n_extra());
        while lo < hi {
            let mid = (lo + hi) / 2;
            match self.extra(mid).0 < e {
                true => lo = mid + 1,
                false => hi = mid,
            }
        }
        for i in lo..self.n_extra() {
            let (on, at) = self.extra(i);
            if on != e {
                break;
            }
            nodes.push((self.n_edges() + i as u32, at));
        }
        nodes
    }

    /// The steps from a node, or to it: the node at the other end, and the
    /// seconds.
    fn steps(&self, x: u32, back: bool) -> Vec<(u32, u32)> {
        let net = self.net;
        let (on, at) = (self.edge(x), self.progress(x));
        let mut out = Vec::new();
        if !back {
            steps(net, on, &at, |f, m| {
                let node = match m == plain_progress(net, f) {
                    true => Some(f),
                    false => {
                        let nodes = self.nodes_on(f).into_iter();
                        nodes.skip(1).find(|n| n.1 == m).map(|n| n.0)
                    }
                };
                // (every progress has a node, but for a file made up)
                out.extend(node.map(|node| (node, step_seconds(net, on, f))));
            });
            return out;
        }
        let link = net.edge_flags[on as usize] & LINK;
        for &e in net.in_edges(net.edge_from(on as usize)) {
            if net.edge_flags[e as usize] & link != 0 {
                continue;
            }
            for (node, before) in self.nodes_on(e) {
                let after = advance_restrictions(net, &before, on).map(|mut m| {
                    start_restrictions(net, &mut m, on);
                    m
                });
                if after.as_ref() == Some(&at) {
                    out.push((node, step_seconds(net, e, on)));
                }
            }
        }
        out
    }

    /// Go from the seeds on, the nearest nodes first. `at` is told each node
    /// with its seconds, and may say below how many the rest is to be.
    fn spread(&self, s: &Spread, mut at: impl FnMut(u32, u32) -> Option<u32>) -> Table<Label> {
        let mut labels = Table::<Label>::new();
        let mut heap = BinaryHeap::new();
        let mut below = s.below;
        let none = Label {
            secs: NONE,
            from: NONE,
        };
        let key = |x: u32, secs: u32| secs.saturating_add(s.ahead.map_or(0, |ahead| ahead(x)));
        for &(x, secs) in s.seeds {
            let label = labels.entry(x, none);
            if secs < label.secs {
                *label = Label { secs, from: NONE };
                heap.push(Reverse((key(x, secs), x, secs)));
            }
        }
        while let Some(Reverse((least, x, secs))) = heap.pop() {
            if least >= below {
                break;
            }
            if labels.get(x).is_some_and(|l| l.secs < secs) {
                continue;
            }
            if let Some(now) = at(x, secs) {
                below = below.min(now);
            }
            // a step is banned by the street that it enters
            let marked = |x: u32| self.net.marks(self.edge(x) as usize) & s.ban != 0;
            if s.back && marked(x) {
                continue;
            }
            for (y, step) in self.steps(x, s.back) {
                let secs = secs.saturating_add(step);
                let least = key(y, secs);
                if least >= below || (!s.back && marked(y)) {
                    continue;
                }
                let label = labels.entry(y, none);
                if secs < label.secs {
                    *label = Label { secs, from: x };
                    heap.push(Reverse((least, y, secs)));
                }
            }
        }
        labels
    }
}

/// One of the two ends of a trip.
struct End {
    /// Where the part of the trip that keeps the ban starts, or ends, with
    /// the seconds on this side of it.
    gates: Vec<(u32, u32)>,
    /// Of a cut off point, the seconds of its way out or in, and the
    /// searched nodes.
    cut_off: Option<(u32, Table<Label>)>,
}

impl End {
    /// The edges from the point to one of the gates, which is a gate of the
    /// other end's side of them too.
    fn edges(&self, g: &Graph, gate: u32) -> Vec<u32> {
        let mut edges = vec![g.edge(gate)];
        let Some((_, labels)) = &self.cut_off else {
            return edges;
        };
        let mut from = labels.get(gate).map_or(NONE, |l| l.from);
        while from != NONE {
            edges.push(g.edge(from));
            from = labels.get(from).map_or(NONE, |l| l.from);
        }
        edges
    }

    /// The seed that the way to `gate` comes from.
    fn seed(&self, gate: u32) -> u32 {
        let mut at = gate;
        if let Some((_, labels)) = &self.cut_off {
            while let Some(l) = labels.get(at).filter(|l| l.from != NONE) {
                at = l.from;
            }
        }
        at
    }
}

/// Whether no way that keeps the ban leads from the seeds to a large part, or
/// from one to them.
fn cut_off(g: &Graph, seeds: &[(u32, u32)], back: bool, ban: u8) -> bool {
    let Some(features) = &g.net.features else {
        return false;
    };
    let spread = Spread {
        seeds,
        back,
        ban,
        // (whatever the limit: that a point is cut off is of the streets)
        below: NONE,
        ahead: None,
    };
    let mut leads_there = false;
    g.spread(&spread, |x, _| {
        leads_there = leads_there || features.in_large_part(g.edge(x), ban);
        leads_there.then_some(0)
    });
    !leads_there
}

/// Whether an origin with these starts ([`Ask::starts`]) is cut off.
pub(crate) fn is_cut_off(
    net: &StreetNetwork,
    hierarchy: Option<&CarHierarchy>,
    starts: &[(u32, i32)],
    ban: u8,
) -> bool {
    cut_off(&graph(net, hierarchy), &open_ones(net, starts), false, ban)
}

fn graph<'a>(net: &'a StreetNetwork, hierarchy: Option<&'a CarHierarchy>) -> Graph<'a> {
    Graph {
        net,
        extra: match hierarchy {
            Some(h) => Extra::Of(h),
            None => Extra::Own(extra_nodes(net)),
        },
    }
}

/// The starts on edges that cars may use.
fn open_ones(net: &StreetNetwork, starts: &[(u32, i32)]) -> Vec<(u32, u32)> {
    let open = |e: u32| net.edge_flags[e as usize] & ALLOWS_CAR != 0;
    let starts = starts.iter().filter(|s| open(s.0));
    starts.map(|&(e, secs)| (e, secs as u32)).collect()
}

/// The end of a trip at these seeds; `None` when the point is cut off and
/// has no way out, or in, of less than `below` seconds.
fn end(g: &Graph, seeds: &[(u32, u32)], back: bool, ban: u8, below: u32) -> Option<End> {
    let features = g.net.features.as_ref()?;
    if !cut_off(g, seeds, back, ban) {
        return Some(End {
            gates: seeds.to_vec(),
            cut_off: None,
        });
    }
    let large = |x: u32| features.in_large_part(g.edge(x), ban);
    let spread = Spread {
        seeds,
        back,
        ban: ban & FERRY,
        below,
        ahead: None,
    };
    let mut gates = Vec::new();
    // (a step takes a second or more: when the first gate is found, the
    // others as near are all known)
    let labels = g.spread(&spread, |x, secs| {
        large(x).then(|| {
            gates.push((x, secs));
            secs.saturating_add(1)
        })
    });
    let secs = gates.first()?.1;
    Some(End {
        gates,
        cut_off: Some((secs, labels)),
    })
}

/// A fastest way from one set of nodes to another.
struct Way {
    secs: u32,
    /// The first node and the last.
    from: u32,
    to: u32,
    edges: Vec<u32>,
}

/// The trip with a way out of where the origin is, or into where the
/// destination is, or both: see the module. By the hierarchy, if there is
/// one to use. That it can be driven is for
/// [`Router::drive`](super::p2p::Router::drive) to see.
pub(crate) fn with_ways_out(
    net: &StreetNetwork,
    hierarchy: Option<&CarHierarchy>,
    ask: &Ask,
) -> Result<Option<Trip>, Broken> {
    let below = match ask.limit {
        0 => NONE,
        limit => limit.max(0) as u32 + 1,
    };
    let g = graph(net, hierarchy);
    let keeping = open_ones(net, &ask.starts[..ask.keep]);
    let starts = open_ones(net, ask.starts);
    let ends = ends_at(net, ask.to, ask.there, |e| g.nodes_on(e));
    let seeds: Vec<(u32, u32)> = ends.iter().map(|&(x, rest, _)| (x, rest)).collect();
    let Some(out) = end(&g, &keeping, false, ask.ban, below) else {
        return Ok(None);
    };
    // (what is left of the limit when the car starts)
    let walked = ask.walked.max(0) as u32;
    let most_in = below.saturating_sub(walked);
    let Some(into) = end(&g, &seeds, true, ask.ban, most_in) else {
        return Ok(None);
    };
    // on the clock of `starts`, as the straight trip is
    let both = match (&out.cut_off, &into.cut_off) {
        (None, None) => return Ok(None),
        (a, b) => {
            let secs = |x: &Option<(u32, _)>| x.as_ref().map(|x| x.0);
            let out = secs(a).unwrap_or(walked);
            out.saturating_add(secs(b).unwrap_or(0))
        }
    };
    // (its tables are of the whole network, and the hierarchy does without)
    let aims = ask.estimate && hierarchy.is_none();
    let bound = aims.then(|| CarEst::of(net, ask.to, true));
    let between = |a: &[(u32, u32)], b: &[(u32, u32)], below: u32, ban: u8| match hierarchy {
        Some(h) => by_hierarchy(&g, h, (a, b), below, ban),
        None => Ok(by_search(&g, bound.as_ref(), (a, b), below, ban)),
    };
    let onto = |last: u32| {
        let there = ends.iter().filter(|x| x.0 == last);
        there.min_by_key(|x| x.1).map(|x| x.2)
    };
    let trip = |secs: u32, edges: Vec<u32>, last: u32| {
        Some(Trip {
            secs: i32::try_from(secs).ok()?,
            edges,
            onto: onto(last)?,
        })
    };
    let straight = between(
        &starts,
        &seeds,
        below.min(both.saturating_add(1)),
        ask.ban & FERRY,
    )?;
    if let Some(way) = straight {
        return Ok(trip(way.secs, way.edges, way.to));
    }
    let Some(way) = between(&out.gates, &into.gates, below, ask.ban)? else {
        return Ok(None);
    };
    let mut edges = out.edges(&g, way.from);
    edges.reverse();
    edges.extend(&way.edges[1..]);
    edges.extend(&into.edges(&g, way.to)[1..]);
    Ok(trip(way.secs, edges, into.seed(way.to)))
}

/// An edge and seconds.
type Seed = (u32, u32);

fn by_hierarchy(
    g: &Graph,
    h: &CarHierarchy,
    (from, to): (&[Seed], &[Seed]),
    below: u32,
    ban: u8,
) -> Result<Option<Way>, Broken> {
    let node = |x: u32| match x.checked_sub(g.n_edges()) {
        None => h.plain_node(x),
        Some(i) => Some(h.extra(i as usize).1),
    };
    let nodes = |list: &[(u32, u32)]| -> Option<Vec<(u32, u32)>> {
        list.iter().map(|&(x, s)| Some((node(x)?, s))).collect()
    };
    let (a, b) = (nodes(from).ok_or(Broken)?, nodes(to).ok_or(Broken)?);
    let Some(way) = h.fastest(&a, &b, below, ban, &mut Scratch::new()) else {
        return Ok(None);
    };
    let which = |all: &[(u32, u32)], list: &[(u32, u32)], x: Option<&u32>| {
        let i = all.iter().position(|n| Some(&n.0) == x)?;
        Some(list[i].0)
    };
    let edges: Vec<u32> = way.nodes.iter().map(|&x| h.edge_of(x)).collect();
    let marked = |&e: &u32| g.net.marks(e as usize) & ban != 0;
    match (
        which(&a, from, way.nodes.first()),
        which(&b, to, way.nodes.last()),
    ) {
        (Some(from), Some(to)) if !edges[1..].iter().any(marked) => Ok(Some(Way {
            secs: way.secs,
            from,
            to,
            edges,
        })),
        _ => Err(Broken),
    }
}

fn by_search(
    g: &Graph,
    bound: Option<&CarEst>,
    (from, to): (&[Seed], &[Seed]),
    below: u32,
    ban: u8,
) -> Option<Way> {
    let mut rest = Table::<u32>::new();
    for &(x, secs) in to {
        let least = rest.entry(x, secs);
        *least = secs.min(*least);
    }
    // what is left to the destination by any way, and so by those of `to`,
    // whose seconds are those of a way on to it
    let ahead = |x: u32| match bound {
        Some(bound) => bound.at(g.net, g.net.edge_to(g.edge(x) as usize)).max(0) as u32,
        None => 0,
    };
    let spread = Spread {
        seeds: from,
        back: false,
        ban,
        below,
        ahead: Some(&ahead),
    };
    let (mut best, mut last) = (below, NONE);
    let labels = g.spread(&spread, |x, secs| {
        let all = secs.saturating_add(rest.get(x)?);
        (all < best).then(|| {
            (best, last) = (all, x);
            all
        })
    });
    let (mut at, mut edges) = (last, Vec::new());
    let first = loop {
        let label = labels.get(at)?;
        edges.push(g.edge(at));
        if label.from == NONE {
            break at;
        }
        at = label.from;
    };
    edges.reverse();
    Some(Way {
        secs: best,
        from: first,
        to: last,
        edges,
    })
}

#[cfg(test)]
#[path = "avoid_tests.rs"]
mod tests;
