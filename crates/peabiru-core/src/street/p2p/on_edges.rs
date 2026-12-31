//! Car searches from a place on a directed edge to places on others, for
//! map matching: the car is on the edge and goes on along it, so the search
//! starts at the edge's end alone and enters each destination's edge at its
//! start alone. The steps, the turn costs and the turn restrictions are
//! those of every other car search; the routes are the fastest.

use super::{Router, St, NONE};
use crate::street::car_hierarchy::SecondsTo;
use crate::street::labels::cms_to_ms;
use crate::street::router::{car_turn_cost, Mode};
use crate::street::StreetNetwork;

/// A place on a directed edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OnEdge {
    pub(crate) edge: u32,
    /// Millimetres from the start of the edge.
    pub(crate) at_mm: i32,
}

/// How far [`Router::route_onto`] looks.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reach {
    /// The longest route, millimetres.
    pub(crate) limit_mm: i32,
    /// The destinations are far: aim at them.
    pub(crate) far: bool,
}

/// The fastest route onto a destination of [`Router::route_onto`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Onto {
    /// Millimetres from the origin to the place on the edge.
    pub(crate) mm: i32,
    /// Seconds, to choose between routes: those of a drive are the sums of
    /// [`drive_steps`].
    seconds: i32,
    /// The state at the start of the destination's edge.
    pub(crate) state: u32,
}

/// Once a destination is reached, the others are looked for half as long
/// again and this many seconds more.
const PATIENCE_S: i32 = 180;

/// An estimate of the time left to the nearest of several edges, which never
/// overstates it. The routes found are the same whichever it is, the fastest
/// and of these the first by [`Router::by_length`]; what differs is what is
/// looked at, and what it takes to make it.
enum Aim<'a> {
    /// By the car hierarchy, where the network has one.
    Hierarchy(SecondsTo<'a>),
    /// By the tables of the network, made for the first search that needs
    /// them.
    Tables(Circle<'a>),
}

impl<'a> Aim<'a> {
    fn at(net: &'a StreetNetwork, starts: &[usize]) -> Aim<'a> {
        match &net.car_hierarchy {
            Some(h) => Aim::Hierarchy(SecondsTo::new(h, net, starts)),
            None => Aim::Tables(Circle::around(net, starts)),
        }
    }

    /// Seconds from the end of directed edge `e`, `None` when no car gets
    /// from there to any of them.
    fn seconds(&mut self, net: &StreetNetwork, e: u32) -> Option<i32> {
        match self {
            Aim::Hierarchy(left) => left.after(e).and_then(|s| i32::try_from(s).ok()),
            Aim::Tables(circle) => Some(circle.seconds(net, net.edge_to(e as usize))),
        }
    }
}

/// The distance to a circle around the starts of the edges, and the landmark
/// rows of these, as [`Router::car_estimate`].
struct Circle<'a> {
    bound: &'a super::CarBound,
    centre: (i32, i32),
    radius_mm: f64,
    rows: Vec<&'a [u16]>,
}

impl<'a> Circle<'a> {
    fn around(net: &'a StreetNetwork, starts: &[usize]) -> Circle<'a> {
        let bound = net.car_bound();
        let centre = (net.v_lat[starts[0]], net.v_lon[starts[0]]);
        let mut circle = Circle {
            bound,
            centre,
            radius_mm: 0.0,
            rows: starts.iter().map(|&v| bound.landmarks.row(v)).collect(),
        };
        let far = starts.iter().map(|&v| circle.straight_mm(net, v));
        circle.radius_mm = far.fold(0.0, f64::max);
        circle
    }

    /// Millimetres from vertex `v` to the centre, on the plane of
    /// [`super::CarBound`].
    fn straight_mm(&self, net: &StreetNetwork, v: usize) -> f64 {
        let dlat = f64::from(self.centre.0) - f64::from(net.v_lat[v]);
        let dlon = f64::from(self.centre.1) - f64::from(net.v_lon[v]);
        let (x, y) = (self.bound.mm_per_lon * dlon, self.bound.mm_per_lat * dlat);
        (x * x + y * y).sqrt()
    }

    fn seconds(&self, net: &StreetNetwork, v: usize) -> i32 {
        let speed = self.bound.speed_mm_s;
        if speed <= 0.0 {
            return 0;
        }
        let left = self.straight_mm(net, v) - self.radius_mm;
        let straight = ((left - 0.5 * speed) / (speed + 1.0)).max(0.0) as i32;
        let lm = &self.bound.landmarks;
        let by_landmarks = self.rows.iter().map(|row| lm.lower_bound(v, row)).min();
        straight.max(by_landmarks.unwrap_or(0))
    }
}

impl Router<'_> {
    /// The fastest route from `from` to each of `to` that is no longer than
    /// the reach allows, `None` for those without one. A destination on the
    /// edge of the origin is reached by going round, even when it is ahead.
    /// For a new router, once.
    pub(crate) fn route_onto(
        &mut self,
        from: OnEdge,
        to: &[OnEdge],
        reach: Reach,
    ) -> Vec<Option<Onto>> {
        debug_assert!(self.mode == Mode::Car && !self.reverse && self.states.is_empty());
        let net = self.net;
        let mut found: Vec<Option<Onto>> = vec![None; to.len()];
        // the destinations by the vertex their edge starts at
        let mut at: Vec<(u32, usize)> = to
            .iter()
            .enumerate()
            .map(|(i, t)| (net.edge_from(t.edge as usize) as u32, i))
            .collect();
        at.sort_unstable();
        let Some(&(first, _)) = at.first() else {
            return found;
        };
        let mut aim = reach.far.then(|| {
            let mut starts: Vec<usize> = at.iter().map(|a| a.0 as usize).collect();
            starts.dedup();
            debug_assert_eq!(starts[0], first as usize);
            Aim::at(net, &starts)
        });
        self.by_time = true;
        // what is found first hangs on the estimate, and the way found is
        // to be the same with the car hierarchy and without
        self.ties_by_length = reach.far;

        let e = from.edge as usize;
        let left_mm = net.pair_length_mm[e / 2] - from.at_mm;
        let mut start = St {
            vertex: net.edge_to(e) as u32,
            back_edge: e as i32,
            dur: first_part_seconds(net, e, left_mm),
            dist: left_mm,
            mode: Mode::Car,
            back: NONE,
            tr: NONE,
            heuristic: 0,
        };
        if start.dist > reach.limit_mm {
            return found;
        }
        self.start_turn_restriction(Mode::Car, &mut start);
        let id = self.push_state(start);
        self.put_at_edge(from.edge, id);
        self.queue.offer((self.key(id), id));

        // no state later than this is looked at
        let mut last = i32::MAX;
        let mut missing = to.len();
        while let Some((key, id)) = self.queue.poll() {
            if key > last {
                break;
            }
            let s0 = self.states[id as usize].clone();
            let kept = self.at_edge.get(&(s0.back_edge as u32));
            if !kept.is_some_and(|l| l.contains(&id)) {
                continue;
            }
            let here = at.partition_point(|a| a.0 < s0.vertex);
            for &(_, i) in at[here..].iter().take_while(|a| a.0 == s0.vertex) {
                let t = to[i];
                if self.can_turn_from(&s0, t.edge).is_none() {
                    continue;
                }
                let onto = Onto {
                    mm: s0.dist.saturating_add(t.at_mm),
                    seconds: s0
                        .dur
                        .saturating_add(turn_seconds(net, s0.back_edge as usize, t.edge as usize))
                        .saturating_add(last_part_seconds(net, t.edge as usize, t.at_mm)),
                    state: id,
                };
                if onto.mm > reach.limit_mm {
                    continue;
                }
                match &mut found[i] {
                    Some(f) => {
                        let order = (onto.seconds, onto.mm).cmp(&(f.seconds, f.mm));
                        let tie = order.is_eq() && self.ties_by_length;
                        let first = || {
                            let before = &self.states[f.state as usize];
                            self.by_length(&s0, before).is_lt()
                        };
                        if order.is_lt() || (tie && first()) {
                            *f = onto;
                        }
                    }
                    none => {
                        *none = Some(onto);
                        missing -= 1;
                    }
                }
            }
            if missing < to.len() {
                let seconds = || found.iter().flatten().map(|f| f.seconds);
                let soonest = seconds().min().expect("one is found");
                last = soonest.saturating_add(soonest / 2 + PATIENCE_S);
                if missing == 0 {
                    last = last.min(seconds().max().expect("one is found"));
                }
            }
            for &e in net.out_edges(s0.vertex as usize) {
                let Some(mut s1) = self.traverse_with(&s0, id, e as usize, self.req) else {
                    continue;
                };
                if s1.dist <= reach.limit_mm && !self.is_dominated(&s1) {
                    if let Some(aim) = &mut aim {
                        let Some(left) = aim.seconds(net, e) else {
                            continue;
                        };
                        s1.heuristic = left;
                    }
                    let nid = self.push_state(s1);
                    self.put_at_edge(e, nid);
                    self.queue.offer((self.key(nid), nid));
                }
            }
        }
        found
    }

    /// The edges of the route that ends at `state`, without the one it
    /// starts on.
    pub(crate) fn edges_to(&self, state: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut s = &self.states[state as usize];
        while s.back != NONE {
            out.push(s.back_edge as u32);
            s = &self.states[s.back as usize];
        }
        out.reverse();
        out
    }
}

/// Seconds of the turn from edge `a` onto edge `b`.
fn turn_seconds(net: &StreetNetwork, a: usize, b: usize) -> i32 {
    car_turn_cost(net.out_angle(a), net.in_angle(b))
}

/// Seconds along the last `mm` of the edge a car starts on, as
/// `set_origin_split` counts them.
fn first_part_seconds(net: &StreetNetwork, e: usize, mm: i32) -> i32 {
    ((mm / 1000) as f32 / cms_to_ms(net.edge_speed_cms[e])) as i32
}

/// Seconds along the first `mm` of the edge a car ends on, as
/// `split_candidates` counts them.
fn last_part_seconds(net: &StreetNetwork, e: usize, mm: i32) -> i32 {
    let speed = f64::from(cms_to_ms(net.edge_speed_cms[e]));
    (f64::from(mm) / 1000.0 / speed + 0.5).floor() as i32
}

/// The seconds on each edge of a drive, the turn onto it included, and the
/// millimetres along it, from a place on the first to a place on the last,
/// as a car itinerary along the same streets counts them. Never empty: with
/// a single edge the car goes along it from `from_mm` to `to_mm`.
pub(crate) fn drive_steps(
    net: &StreetNetwork,
    edges: &[u32],
    from_mm: i32,
    to_mm: i32,
) -> Vec<(i32, i32)> {
    let n = edges.len();
    let length = |i: usize| net.pair_length_mm[edges[i] as usize / 2];
    if n == 1 {
        let mm = to_mm - from_mm;
        // as `Router::along_segment`
        let mm_s = (cms_to_ms(net.edge_speed_cms[edges[0] as usize]) * 1000.0f32) as i32;
        return vec![(if mm_s > 0 { mm / mm_s } else { 0 }, mm)];
    }
    (0..n)
        .map(|i| {
            let e = edges[i] as usize;
            if i == 0 {
                let mm = length(0) - from_mm;
                return (first_part_seconds(net, e, mm), mm);
            }
            let turn = turn_seconds(net, edges[i - 1] as usize, e);
            if i + 1 == n {
                return (turn + last_part_seconds(net, e, to_mm), to_mm);
            }
            let speed = f64::from(cms_to_ms(net.edge_speed_cms[e]));
            let along = (f64::from(length(i)) / 1000.0 / speed).ceil() as i32;
            // a step that takes no time takes a second
            ((turn + along).max(1), length(i))
        })
        .collect()
}
