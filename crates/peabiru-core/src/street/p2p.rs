//! R5's `StreetRouter` with its states kept, for the street legs of
//! `detailed_itineraries()`.
//!
//! The travel-time searches of [`super::router`] keep one time per edge and
//! may pop equal times in any order, which gives the right times but not
//! R5's paths: which of two equally fast paths R5 reports depends on the
//! order in which `java.util.PriorityQueue` hands out equal keys, on the A*
//! heuristic toward a destination, on target pruning, and on the order of
//! the states R5 keeps per edge. This module follows `StreetRouter.route()`
//! (R5 7.6) step by step: a state arena with back pointers, the per-edge
//! state lists of `bestStatesAtEdge` in insertion order, the exact queue,
//! the `StopVisitor` of transit stop searches (at most 200 stops, none
//! closer than five minutes by bicycle or car), reverse searches (for
//! egress legs), and `getState(Split)` / `getStateAtVertex` with their
//! tie rules.
//!
//! One deliberate difference: a car search toward a destination (the
//! direct car trip of the itineraries and of `trip_options()`) returns the
//! fastest route. R5 estimates the time left at 2.22 m/s, far below the
//! speed of most streets, so its search is not exact and returns slower,
//! often longer routes than its own travel-time matrix times. Here the
//! estimate never overstates the time left ([`CarBound`],
//! [`CarEst::at`]), the search stops when no state left can
//! arrive sooner, and two states inside the same turn restrictions are
//! compared by time. Walking and cycling searches, and car searches without
//! a destination (access, egress, stops), are R5's.
//!
//! Another: when the origin and the destination meet the same street
//! segment, R5's search reaches the destination only from an end of the
//! segment (to a corner and back); [`Router::along_segment`] gives the trip
//! straight along the segment, which the direct trip of the itineraries
//! takes when it is faster, as the travel-time matrices do.
//!
//! A third: a bicycle travels the parts of the street segments at the
//! start and the end of a trip as those segments allow, as the travel-time
//! matrices time them ([`bicycle_end_mode`]: ridden where a cyclist may
//! ride the direction travelled at `max_lts`, walked where not); R5 rides
//! the parts at the origin, and times the part at the destination by the
//! mode of the state arriving at its vertex.

use super::flags::*;
use super::labels::cms_to_ms;
use super::link::{is_round, Split};
use super::router::{bicycle_end_mode, bicycle_mode_on, car_turn_cost, Mode};
use super::StreetNetwork;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub(crate) mod on_edges;

/// The hash of the edge keys of [`Router::at_edge`] (rustc's `FxHasher`
/// on one word): much faster than SipHash, and nothing depends on the
/// order of that map, which is never iterated.
#[derive(Default)]
struct EdgeHash(u64);

impl std::hash::Hasher for EdgeHash {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }
    fn write_u32(&mut self, i: u32) {
        self.write_u64(u64::from(i));
    }
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

type EdgeMap<V> = HashMap<u32, V, std::hash::BuildHasherDefault<EdgeHash>>;

/// No state (`backState == null`).
pub(crate) const NONE: u32 = u32::MAX;

/// R5 `PointToPointQuery.MAX_ACCESS_STOPS`.
pub(crate) const MAX_ACCESS_STOPS: usize = 200;

/// `SphericalDistanceLibrary.EARTH_CIRCUMFERENCE_METERS * 1000 / (360 *
/// VertexStore.FIXED_FACTOR)`.
fn mm_per_unit_lat_fixed() -> f64 {
    (40041.4385_f64 * 1000.0 * 1000.0) / (360.0 * 1e7)
}

/// What the estimate of a car search toward a destination needs, derived
/// once per network ([`StreetNetwork::car_bound`]; a street scenario makes a
/// new network, with its own).
///
/// A car search toward a destination estimates the time left from a vertex
/// as the straight-line distance to the destination's split point at the
/// speed of the fastest car edge of the network, so that it never
/// overstates it and the search returns the fastest route (an A* search
/// with an admissible estimate). The straight line is measured on a plane
/// that shortens every length the network measures:
///
/// - the metres of a degree of latitude are the least of the network's
///   measures (the 111,111.111 m of a split's partial edges; the
///   haversine of the edge lengths gives 111,132.9 m), less 0.1%;
/// - a degree of longitude is that times the cosine of the largest
///   latitude (in absolute value) of any vertex or point of the edges'
///   geometry, widened by 0.05 degrees (about 5.5 km, more than any link
///   to a point and than the bulge of a great circle over an edge), less
///   0.1%. Over any curve inside that band of latitudes the plane's length
///   is the shorter, and the length of a path is at least its straight
///   line on the plane (triangle inequality).
///
/// See [`CarEst::at`] for the margins of the rounding of times.
///
/// The straight line alone is a weak bound where most streets are much
/// slower than the fastest one, so the estimate is the larger of it and
/// the landmark bound of [`super::landmarks`], also never above the time
/// left.
#[derive(Debug, Clone)]
pub(crate) struct CarBound {
    /// Millimetres per second: the largest car speed of an edge open to
    /// cars, as the searches read it (`cms_to_ms`, an `f32`); 0 when no
    /// edge is open to cars.
    pub(crate) speed_mm_s: f64,
    /// Millimetres on the plane per fixed-point unit (1e-7 degrees) of
    /// latitude and of longitude.
    mm_per_lat: f64,
    mm_per_lon: f64,
    landmarks: super::landmarks::Landmarks,
}

impl CarBound {
    pub(crate) fn of(net: &StreetNetwork) -> CarBound {
        let mut speed = 0.0f64;
        for (e, &f) in net.edge_flags.iter().enumerate() {
            if f & ALLOWS_CAR != 0 {
                let s = f64::from(cms_to_ms(net.edge_speed_cms[e]));
                if s > speed {
                    speed = s;
                }
            }
        }
        let max_abs_lat = net
            .v_lat
            .iter()
            .copied()
            .chain(net.geom.iter().map(|&[lat, _]| lat))
            .map(|l| i64::from(l).abs())
            .max()
            .unwrap_or(0);
        let band = (max_abs_lat as f64 / 1e7 + 0.05).min(90.0);
        // 111,111.111 m a degree, in millimetres per 1e-7 degrees
        let mm_per_lat = 111_111.111 * 1000.0 / 1e7 * (1.0 - 1e-3);
        let mm_per_lon = mm_per_lat * band.to_radians().cos().max(0.0) * (1.0 - 1e-3);
        CarBound {
            speed_mm_s: speed * 1000.0,
            mm_per_lat,
            mm_per_lon,
            landmarks: super::landmarks::Landmarks::of(net),
        }
    }
}

/// One `StreetRouter.State`.
#[derive(Debug, Clone)]
pub(crate) struct St {
    pub(crate) vertex: u32,
    /// `backEdge`; negative for a state not made by traversing an edge.
    pub(crate) back_edge: i32,
    pub(crate) dur: i32,
    /// Millimetres.
    pub(crate) dist: i32,
    /// `streetMode`: the mode the last edge was traversed by (a bicycle
    /// search walks some edges).
    pub(crate) mode: Mode,
    pub(crate) back: u32,
    /// Index into the restriction maps, or `NONE` (`turnRestrictions == null`).
    tr: u32,
    heuristic: i32,
}

/// Restriction progress, `(restriction, position)` sorted by restriction
/// (R5's `TIntIntMap turnRestrictions`; its iteration order changes no
/// outcome).
type RMap = Vec<(u32, u32)>;

/// `java.util.PriorityQueue` with a comparator on an `int` key: the same
/// sift rules, so equal keys leave in R5's order.
#[derive(Default)]
struct JavaQueue {
    a: Vec<(i32, u32)>,
}

impl JavaQueue {
    fn clear(&mut self) {
        self.a.clear();
    }

    fn is_empty(&self) -> bool {
        self.a.is_empty()
    }

    fn offer(&mut self, x: (i32, u32)) {
        let mut k = self.a.len();
        self.a.push(x);
        while k > 0 {
            let parent = (k - 1) >> 1;
            let e = self.a[parent];
            if x.0 >= e.0 {
                break;
            }
            self.a[k] = e;
            k = parent;
        }
        self.a[k] = x;
    }

    fn poll(&mut self) -> Option<(i32, u32)> {
        let last = self.a.pop()?;
        if self.a.is_empty() {
            return Some(last);
        }
        let result = self.a[0];
        let n = self.a.len();
        let half = n >> 1;
        let mut k = 0;
        while k < half {
            let mut child = 2 * k + 1;
            let mut c = self.a[child];
            let right = child + 1;
            if right < n && c.0 > self.a[right].0 {
                child = right;
                c = self.a[child];
            }
            if last.0 <= c.0 {
                break;
            }
            self.a[k] = c;
            k = child;
        }
        self.a[k] = last;
        Some(result)
    }
}

/// Request settings a search reads (R5 `ProfileRequest`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Req {
    /// `walkSpeed`, `bikeSpeed` in m/s as `float`.
    pub(crate) walk: f32,
    pub(crate) bike: f32,
    /// `bikeTrafficStress` (`max_lts`).
    pub(crate) lts: i32,
}

impl Req {
    pub(crate) fn new(walk_speed: f64, bike_speed: f64, max_lts: i32) -> Self {
        Req {
            walk: (walk_speed * 5.0 / 18.0) as f32,
            bike: (bike_speed * 5.0 / 18.0) as f32,
            lts: max_lts,
        }
    }

    /// `getSpeedForMode` (car: R5's unused `carSpeed` default).
    fn speed(&self, mode: Mode) -> f32 {
        match mode {
            Mode::Walk => self.walk,
            Mode::Bicycle => self.bike,
            Mode::Car => 2.22f32,
        }
    }
}

/// What the estimate of a car search toward one destination reads.
pub(crate) struct CarEst<'a> {
    /// `None`: no estimate (a plain search; tests compare with it).
    bound: Option<&'a CarBound>,
    /// Millimetres of margin for the destination's partial edge.
    margin_mm: f64,
    /// The landmark rows of the destination edge's two vertices, and the
    /// seconds the search adds from each to the destination's split.
    ends: [(&'a [u16], i32); 2],
    /// The destination.
    to: Split,
}

impl<'a> CarEst<'a> {
    /// That toward `d`, or one that says nothing.
    pub(crate) fn of(net: &'a StreetNetwork, d: &Split, aims: bool) -> CarEst<'a> {
        let bound = net.car_bound();
        let len = f64::from(net.pair_length_mm[d.edge as usize / 2]);
        // the seconds `split_candidates` adds from each vertex of the
        // destination's edge, before the turn cost
        let partial = |edge: u32, dist_mm: i32| {
            let speed = cms_to_ms(net.edge_speed_cms[edge as usize]);
            let t = (f64::from(dist_mm) / 1000.0 / f64::from(speed) + 0.5).floor();
            if t.is_finite() && t > 0.0 {
                t.min(f64::from(i32::MAX / 4)) as i32
            } else {
                0
            }
        };
        let lm = &bound.landmarks;
        let ends = [
            (lm.row(d.vertex0 as usize), partial(d.edge, d.distance0_mm)),
            (
                lm.row(d.vertex1 as usize),
                partial(d.edge + 1, d.distance1_mm),
            ),
        ];
        CarEst {
            bound: aims.then_some(bound),
            margin_mm: 0.01 * len + 1000.0,
            ends,
            to: *d,
        }
    }

    /// The estimate of a car search from vertex `v` to the destination
    /// `d`, the split this is of: seconds the car cannot beat on any path, so that the search is
    /// exact (an admissible estimate; the search keeps no closed set, a
    /// state that improves on one already expanded is expanded again, so
    /// it needs no more than that).
    ///
    /// A path from `v` to the destination drives `n` whole edges and a part
    /// of the destination's edge. Each edge takes `ceil(len / speed)`
    /// seconds, at least `len / vmax` and at least one second (a step
    /// that adds no time adds one), plus turn costs of 0 or more; edge
    /// lengths are haversines truncated to the millimetre, so they are at
    /// least their straight line less 1 mm each, that is
    /// at least `D - n` with `D` the straight line on the plane of
    /// [`CarBound`] in millimetres; the part of the destination's edge is
    /// rounded to the nearest second (half a second less at worst) and its
    /// length, measured on another plane and cut at the fixed-point split
    /// point, is at least its straight line less `m`, 1% of the edge's
    /// length and a metre. So the time `C >= (D - m - n) / vmax - 1/2`,
    /// and with `n <= C`, `C >= (D - m - vmax / 2) / (vmax + 1)`
    /// (millimetres and seconds), which is the straight-line estimate,
    /// rounded down.
    ///
    /// The landmark estimate: the path reaches the destination from one of
    /// the two vertices of its edge, `x`, and then adds the seconds of the
    /// partial edge `p(x)` (and a turn cost of 0 or more), so it takes at
    /// least `min over x of (lb(v, x) + p(x))` with `lb` the landmark
    /// bound (whole seconds on both sides, no rounding to allow for).
    pub(crate) fn at(&self, net: &StreetNetwork, v: usize) -> i32 {
        let (c, d) = (self, &self.to);
        let Some(bound) = c.bound else { return 0 };
        let speed = bound.speed_mm_s;
        if speed <= 0.0 {
            return 0;
        }
        let dlat = f64::from(d.fixed_lat) - f64::from(net.v_lat[v]);
        let dlon = f64::from(d.fixed_lon) - f64::from(net.v_lon[v]);
        let x = bound.mm_per_lon * dlon;
        let y = bound.mm_per_lat * dlat;
        let dist = (x * x + y * y).sqrt();
        let t = (dist - c.margin_mm - 0.5 * speed) / (speed + 1.0);
        let straight = if t > 0.0 { t as i32 } else { 0 };
        let lm = &bound.landmarks;
        let by_landmarks = c
            .ends
            .iter()
            .map(|&(row, p)| lm.lower_bound(v, row).saturating_add(p))
            .min()
            .unwrap_or(0);
        straight.max(by_landmarks)
    }
}

/// Whether a place on a street is at the junction where the street starts,
/// and at the one where it ends: where its forward edge does, and where the
/// other one does.
pub(crate) type AtEnds = [bool; 2];

/// The trip of [`Router::along_segment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AlongSegment {
    /// The directed edge travelled along.
    pub(crate) edge: u32,
    /// The mode it is travelled by (a bicycle may be walked).
    pub(crate) mode: Mode,
    /// Seconds from the origin: its walk off the street and the length
    /// along the segment.
    pub(crate) dur: i32,
}

/// A street search, as one `StreetRouter` instance.
pub(crate) struct Router<'a> {
    pub(crate) net: &'a StreetNetwork,
    pub(crate) mode: Mode,
    pub(crate) reverse: bool,
    pub(crate) req: Req,
    /// `timeLimitSeconds` (0: none).
    pub(crate) time_limit: i32,
    /// `distanceLimitMeters` (0: none).
    pub(crate) distance_limit_m: i32,
    /// Transit stop search: the stop of each vertex (`-1` for none) and the
    /// `StopVisitor`'s minimum time.
    stop_search: Option<(&'a [i32], i32)>,
    /// `StopVisitor.stops`: stop -> seconds.
    pub(crate) stops: HashMap<u32, i32>,
    /// The stops of `stops` in the order they were first put (the order
    /// of R5's `TIntIntHashMap` follows from it).
    pub(crate) stops_order: Vec<u32>,
    pub(crate) states: Vec<St>,
    /// States taken from the queue and gone on from by `route()`.
    pub(crate) settled: u64,
    maps: Vec<RMap>,
    /// `bestStatesAtEdge`: per edge, its live states in insertion order.
    at_edge: EdgeMap<Vec<u32>>,
    queue: JavaQueue,
    dest: Option<Split>,
    /// The ends of the destination's street that it is at
    /// ([`Router::set_there`]).
    there: AtEnds,
    best_at_dest: i32,
    pub(crate) origin_split: Option<Split>,
    max_abs_origin_lat: i32,
    mm_per_lon_fixed: f64,
    max_speed_s_per_mm: f64,
    /// A car search toward a destination (set by `route()`): see
    /// [`CarEst::at`].
    car: Option<CarEst<'a>>,
    /// Compare the states inside the same turn restrictions by time, as a
    /// car search toward a destination does (set by `route_onto()`).
    by_time: bool,
    /// The marks that a street may not have for [`Router::route`] to enter
    /// it ([`features`](super::features)); those of the ends may have any.
    pub(crate) ban: u8,
    /// The latest that a car search toward a destination is to get there by:
    /// [`Router::route`] ends when nothing left to look at can. Up to then it
    /// does the same whatever this is, so a trip in time is the one found
    /// without a limit, be there others as fast. (`time_limit` leaves states
    /// out of the queue, which can change the order of those of the same
    /// time.) The trip found may still be a later one.
    pub(crate) latest: i32,
    /// Of ways of the same time keep the first by [`Router::by_length`],
    /// and not the first found (set by `route_onto()`).
    ties_by_length: bool,
    /// Route a car search toward a destination with no estimate at all (a
    /// plain search of the same edges and costs; tests compare with it).
    #[cfg(test)]
    pub(crate) no_estimate: bool,
    /// Route a car search toward a destination as R5 does (its estimate
    /// at 2.22 m/s, its stopping rule and dominance), to show what changed.
    #[cfg(test)]
    pub(crate) r5_estimate: bool,
    /// Restrictions by their last edge, for reverse searches (indices into
    /// `reverse_restrictions`).
    reverse_starts: Vec<(u32, u32)>,
    /// Set when the search met something R5 does not reproduce (see
    /// [`Router::unsupported`]).
    pub(crate) unsupported: Option<&'static str>,
    /// The via edges of a turn restriction with two or more of them may
    /// be in either order: R5 reverses that array in place, in the network
    /// every search shares, on each check of a reverse car search
    /// (`TurnRestriction.reverse` in `canTurnFrom`), so the order a check
    /// sees depends on every earlier check, in this call or an earlier one,
    /// on any thread. The arrays reversed are those of the `no_`
    /// restrictions (forward and reverse searches share them) and of the
    /// `no_` ones R5 derives from `only_` restrictions for reverse searches;
    /// no search reverses the array of a forward `only_` restriction. A
    /// check whose outcome depends on the order is "ambiguous". All of this
    /// is of the restrictions with an edge for each via way
    /// ([`Rule::via_is_by_way`](super::Rule::via_is_by_way)), which are
    /// those R5 has alike; the others are read in the order of the search.
    ///
    /// With `via_fresh`, the orders are those of a network on which no
    /// reverse car search ran before the pair, each array reversed by every
    /// check of the pair's own reverse searches, in the order they run:
    /// `via_fresh` holds, per array ([`Router::via_key`]), whether it is
    /// reversed now. With `via_choices`, the `i`-th ambiguous check met
    /// takes the order `choices[i]` (`true`: reversed), or, past the end,
    /// reversed in a reverse search and as built in a forward one. Both
    /// record the orders their ambiguous checks took in `via_used`. With
    /// neither, the order is the one built, and a reverse search that
    /// checks such a restriction sets `unsupported`.
    pub(crate) via_choices: Option<Vec<bool>>,
    pub(crate) via_fresh: Option<HashMap<u64, bool>>,
    pub(crate) via_used: Vec<bool>,
    /// Relations of the network's `no_` restrictions with two or more via
    /// edges, found on the first reverse check that needs them.
    shared_via: Option<HashSet<i64>>,
}

impl<'a> Router<'a> {
    pub(crate) fn new(net: &'a StreetNetwork, mode: Mode, req: Req, reverse: bool) -> Self {
        let mut reverse_starts = Vec::new();
        if reverse && mode == Mode::Car {
            reverse_starts = net
                .reverse_restrictions
                .iter()
                .enumerate()
                .map(|(i, r)| (r.to_edge, i as u32))
                .collect();
            reverse_starts.sort_unstable();
        }
        Router {
            net,
            mode,
            reverse,
            req,
            time_limit: 0,
            distance_limit_m: 0,
            stop_search: None,
            stops: HashMap::new(),
            stops_order: Vec::new(),
            states: Vec::new(),
            settled: 0,
            maps: Vec::new(),
            at_edge: EdgeMap::default(),
            queue: JavaQueue::default(),
            dest: None,
            there: AtEnds::default(),
            best_at_dest: i32::MAX,
            origin_split: None,
            max_abs_origin_lat: i32::MIN,
            mm_per_lon_fixed: 0.0,
            max_speed_s_per_mm: 0.0,
            car: None,
            by_time: false,
            ban: 0,
            latest: i32::MAX,
            ties_by_length: false,
            #[cfg(test)]
            no_estimate: false,
            #[cfg(test)]
            r5_estimate: false,
            reverse_starts,
            unsupported: None,
            via_choices: None,
            via_fresh: None,
            via_used: Vec::new(),
            shared_via: None,
        }
    }

    /// Make this a transit stop search (`transitStopSearch = true`):
    /// `vertex_stop[v]` is the stop at vertex `v`, or -1.
    pub(crate) fn stop_search(&mut self, vertex_stop: &'a [i32]) {
        // ProfileRequest.getMinTimeSeconds: minBikeTime, minCarTime = 5
        let min = match self.mode {
            Mode::Walk => 0,
            Mode::Bicycle | Mode::Car => 300,
        };
        self.stop_search = Some((vertex_stop, min));
    }

    pub(crate) fn set_destination(&mut self, split: Split) {
        self.dest = Some(split);
    }

    /// Say at which ends of its street the destination is: the car is there
    /// once it gets to one of these junctions, whatever street it comes by.
    /// Going onto the street costs no turn, and neither a restriction nor
    /// its only direction is in the way.
    pub(crate) fn set_there(&mut self, there: AtEnds) {
        self.there = there;
    }

    /// The mode the search's mode travels the part of directed edge `e`
    /// at the start or the end of a trip by: a bicycle by
    /// [`bicycle_end_mode`], any other mode by itself.
    fn end_mode(&self, e: usize) -> Mode {
        match self.mode {
            Mode::Bicycle => bicycle_end_mode(self.net.edge_flags[e], self.req.lts),
            m => m,
        }
    }

    fn speed_on(&self, e: usize, mode: Mode) -> f32 {
        match mode {
            Mode::Car => cms_to_ms(self.net.edge_speed_cms[e]),
            m => self.req.speed(m),
        }
    }

    fn push_state(&mut self, s: St) -> u32 {
        self.states.push(s);
        (self.states.len() - 1) as u32
    }

    fn put_at_edge(&mut self, e: u32, id: u32) {
        self.at_edge.entry(e).or_default().push(id);
    }

    fn key(&self, id: u32) -> i32 {
        let s = &self.states[id as usize];
        s.dur.wrapping_add(s.heuristic)
    }

    /// `setOrigin(lat, lon)` once the split is found: the two start states,
    /// queued and recorded, without the limit check.
    ///
    /// A bicycle travels each part of the split edge as the travel-time
    /// matrices time it ([`bicycle_end_mode`]): ridden where it may ride
    /// that direction, walked where it may not (the start state's mode is
    /// then `Walk`). R5 rides both parts.
    pub(crate) fn set_origin_split(&mut self, split: Split) {
        self.set_origin_heading(split, None);
    }

    /// [`Router::set_origin_split`] for a traveller who is on the directed
    /// edge `heading`, one of the two of the split, and goes on along it:
    /// the start state at that edge's end alone. Turning back there is a
    /// turn like any other. A car on a street open to cars one way only must
    /// be given that way: `None` starts along both edges, whatever they
    /// allow.
    pub(crate) fn set_origin_heading(&mut self, split: Split, heading: Option<u32>) {
        self.origin_split = Some(split);
        let fwd = split.edge as usize;
        let off = split.distance_to_edge_mm / ((self.req.walk * 1000.0f32) as i32);
        let m1 = self.end_mode(fwd);
        let m0 = self.end_mode(fwd + 1);
        let sp1 = self.speed_on(fwd, m1);
        let d1 = ((split.distance1_mm / 1000) as f32 / sp1) as i32 + off;
        let sp0 = self.speed_on(fwd + 1, m0);
        let d0 = ((split.distance0_mm / 1000) as f32 / sp0) as i32 + off;
        let (mut v0, mut v1) = (split.vertex0, split.vertex1);
        if self.reverse {
            std::mem::swap(&mut v0, &mut v1);
        }
        let mk = |vertex, edge: usize, dur, dist| St {
            vertex,
            back_edge: edge as i32,
            dur,
            dist,
            mode: self.mode,
            back: NONE,
            tr: NONE,
            heuristic: 0,
        };
        let mut s0 = mk(
            v0,
            fwd + 1,
            d0,
            split.distance0_mm + split.distance_to_edge_mm,
        );
        let mut s1 = mk(v1, fwd, d1, split.distance1_mm + split.distance_to_edge_mm);
        s0.mode = m0;
        s1.mode = m1;
        for mut s in [s0, s1] {
            let edge = s.back_edge as u32;
            if heading.map_or(true, |h| h == edge) {
                self.start_turn_restriction(self.mode, &mut s);
                let id = self.push_state(s);
                self.queue.offer((self.key(id), id));
                self.put_at_edge(edge, id);
            }
        }
        self.max_abs_origin_lat = split.fixed_lat;
    }

    /// `setOrigin(int fromVertex)`: one state with no back edge, queued but
    /// not recorded.
    pub(crate) fn set_origin_vertex(&mut self, v: u32) {
        self.max_abs_origin_lat = self.net.v_lat[v as usize];
        let id = self.push_state(St {
            vertex: v,
            back_edge: -1,
            dur: 0,
            dist: 0,
            mode: self.mode,
            back: NONE,
            tr: NONE,
            heuristic: 0,
        });
        self.queue.offer((self.key(id), id));
    }

    /// The origin of an egress search: a reverse search from a point,
    /// seeded with the partial edges to the split and the walk off the
    /// street, as the costs RAPTOR gets. False when no seed survives.
    pub(crate) fn set_egress_origin(&mut self, split: Split) -> bool {
        debug_assert!(self.reverse);
        self.origin_split = Some(split);
        self.max_abs_origin_lat = split.fixed_lat;
        self.seed(
            split.vertex0,
            split.edge,
            split.distance0_mm,
            split.distance_to_edge_mm,
        );
        self.seed(
            split.vertex1,
            split.edge + 1,
            split.distance1_mm,
            split.distance_to_edge_mm,
        );
        !self.queue.is_empty()
    }

    fn seed(&mut self, vertex: u32, edge: u32, partial_mm: i32, off_mm: i32) {
        let e = edge as usize;
        let probe_start = St {
            vertex: self.net.edge_to(e) as u32,
            back_edge: -1,
            dur: 0,
            dist: 0,
            mode: self.mode,
            back: NONE,
            tr: NONE,
            heuristic: 0,
        };
        let mut probe = self.traverse_with(&probe_start, NONE, e, self.req);
        if probe.is_none() && self.mode == Mode::Bicycle && self.req.lts > 0 && self.req.lts < 4 {
            let mut relaxed = self.req;
            relaxed.lts = 4;
            probe = self.traverse_with(&probe_start, NONE, e, relaxed);
        }
        let Some(probe) = probe else { return };
        let len = self.net.pair_length_mm[e / 2];
        let partial_s = if partial_mm == 0 {
            0
        } else {
            (f64::from(probe.dur) * (f64::from(partial_mm) / f64::from(len))) as i32
        };
        let off_s = off_mm / ((1000.0f32 * self.req.walk) as i32);
        let dur = (i64::from(partial_s) + i64::from(off_s)) as i32;
        if self.time_limit > 0 && dur >= self.time_limit {
            return;
        }
        let mut st = St {
            vertex,
            back_edge: edge as i32,
            dur,
            dist: partial_mm + off_mm,
            mode: probe.mode,
            back: NONE,
            tr: NONE,
            heuristic: 0,
        };
        self.start_turn_restriction(probe.mode, &mut st);
        let id = self.push_state(st);
        self.queue.offer((self.key(id), id));
        self.put_at_edge(edge, id);
    }

    /// `EdgeStore.startTurnRestriction(streetMode, reverseSearch, s1)`:
    /// `prev_mode` is the mode of the state left.
    fn start_turn_restriction(&mut self, prev_mode: Mode, s: &mut St) {
        if prev_mode != Mode::Car || s.back_edge < 0 {
            return;
        }
        let e = s.back_edge as u32;
        let starting: Vec<u32> = if self.reverse {
            let lo = self.reverse_starts.partition_point(|&(f, _)| f < e);
            self.reverse_starts[lo..]
                .iter()
                .take_while(|&&(f, _)| f == e)
                .map(|&(_, r)| r)
                .collect()
        } else {
            if self.net.edge_flags[e as usize] & RESTRICTION_START == 0 {
                return;
            }
            self.net.restrictions_starting_at(e).collect()
        };
        if starting.is_empty() {
            return;
        }
        let mut map = if s.tr == NONE {
            RMap::new()
        } else {
            self.maps[s.tr as usize].clone()
        };
        for r in starting {
            match map.binary_search_by_key(&r, |&(k, _)| k) {
                Ok(i) => map[i].1 = 1,
                Err(i) => map.insert(i, (r, 1)),
            }
        }
        self.maps.push(map);
        s.tr = (self.maps.len() - 1) as u32;
    }

    /// `canTurnFrom(s0, s1)` for a step onto `edge`: `None` when forbidden,
    /// else the restriction progress the new state carries (`None` inside
    /// for no map).
    fn can_turn_from(&mut self, s0: &St, edge: u32) -> Option<Option<RMap>> {
        if s0.tr == NONE || s0.mode != Mode::Car {
            return Some(None);
        }
        let mut out = RMap::new();
        for &(r, pos) in &self.maps[s0.tr as usize] {
            let rest = if self.reverse {
                self.net.reverse_restrictions.at(r as usize)
            } else {
                self.net.restrictions.at(r as usize)
            };
            let via = rest.via_edges;
            let k = via.len();
            let to_edge = if self.reverse {
                rest.from_edge
            } else {
                rest.to_edge
            };
            let p = (pos - 1) as usize;
            // the order of the via edges R5 compares with: as built, or
            // reversed (see `via_fresh`)
            let mut reversed_now = false;
            if k > 1 && !rest.via_is_by_way(self.net) {
                // (R5 has no such list to reverse: see `via_is_by_way`)
                reversed_now = self.reverse;
            } else if k > 1 {
                if let Some(key) = Self::via_key(self.net, &mut self.shared_via, self.reverse, r) {
                    // whether the step's outcome depends on the order
                    let ambiguous = p < k && {
                        let (built, reversed) = (via[p], via[k - 1 - p]);
                        built != reversed && ((edge == built) != (edge == reversed))
                    };
                    if let Some(fresh) = &mut self.via_fresh {
                        let state = fresh.entry(key).or_insert(false);
                        if self.reverse {
                            *state = !*state; // TurnRestriction.reverse
                        }
                        reversed_now = *state;
                        if ambiguous {
                            self.via_used.push(reversed_now);
                        }
                    } else if let Some(choices) = &self.via_choices {
                        if ambiguous {
                            let i = self.via_used.len();
                            reversed_now = choices.get(i).copied().unwrap_or(self.reverse);
                            self.via_used.push(reversed_now);
                        }
                    } else if self.reverse {
                        // the reversal changes the network for every later
                        // search: see `via_fresh`
                        self.unsupported = Some(
                            "a car search backwards through a turn restriction with two or more \
                             via ways",
                        );
                    }
                }
            }
            if p < k {
                let expected = if reversed_now { via[k - 1 - p] } else { via[p] };
                if edge != expected {
                    if rest.only {
                        return None;
                    }
                } else {
                    out.push((r, pos + 1));
                }
            } else if to_edge != edge {
                if rest.only {
                    return None;
                }
            } else if !rest.only {
                return None;
            }
        }
        Some(Some(out))
    }

    /// The via edge array R5 may have reversed that restriction `r` of a
    /// search (reverse or forward) checks, as a key of
    /// [`Router::via_fresh`]: a `no_` restriction's relation (forward and
    /// reverse searches share its array), or, with the top bit set, the
    /// index of a reverse restriction derived from an `only_` one (its own
    /// array). `None` for a forward `only_` restriction, whose array no
    /// search reverses. `shared` caches the relations of the network's `no_`
    /// restrictions with two or more via edges.
    fn via_key(
        net: &StreetNetwork,
        shared: &mut Option<HashSet<i64>>,
        reverse: bool,
        r: u32,
    ) -> Option<u64> {
        if !reverse {
            let rest = net.restrictions.at(r as usize);
            return (!rest.only).then_some(rest.relation as u64);
        }
        let rest = net.reverse_restrictions.at(r as usize);
        let shared = shared.get_or_insert_with(|| {
            net.restrictions
                .iter()
                .filter(|t| !t.only && t.via_edges.len() > 1 && t.via_is_by_way(net))
                .map(|t| t.relation)
                .collect()
        });
        Some(if shared.contains(&rest.relation) {
            rest.relation as u64
        } else {
            (1 << 63) | u64::from(r)
        })
    }

    /// `Edge.traverse(s0, streetMode, req, timeCalculator)` from state
    /// `s0` (id `s0_id`, or `NONE` for a probe) onto directed edge `e`.
    fn traverse_with(&mut self, s0: &St, s0_id: u32, e: usize, req: Req) -> Option<St> {
        let net = self.net;
        let vertex = if self.reverse {
            net.edge_from(e)
        } else {
            net.edge_to(e)
        } as u32;
        let tr = self.can_turn_from(s0, e as u32)?;
        let mut s1 = St {
            vertex,
            back_edge: e as i32,
            dur: s0.dur,
            dist: s0.dist,
            mode: self.mode,
            back: s0_id,
            tr: NONE,
            heuristic: 0,
        };
        // the progress carried on (an empty map is dropped), then the
        // restrictions starting on this edge
        if let Some(m) = tr {
            if !m.is_empty() {
                self.maps.push(m);
                s1.tr = (self.maps.len() - 1) as u32;
            }
        }
        self.start_turn_restriction(s0.mode, &mut s1);
        let flags = net.edge_flags[e];
        if s0.back_edge >= 0
            && s0.back != NONE
            && flags & LINK != 0
            && net.edge_flags[s0.back_edge as usize] & LINK != 0
        {
            return None;
        }
        let mut mode = self.mode;
        match mode {
            Mode::Walk => {
                if flags & ALLOWS_PEDESTRIAN == 0 {
                    return None;
                }
            }
            Mode::Bicycle => mode = bicycle_mode_on(flags, req.lts)?,
            Mode::Car => {
                if flags & ALLOWS_CAR == 0 {
                    return None;
                }
            }
        }
        s1.mode = mode;
        let len = net.pair_length_mm[e / 2];
        let speed = match mode {
            Mode::Car => cms_to_ms(net.edge_speed_cms[e]),
            m => req.speed(m),
        };
        let mut trav = (f64::from(len) / 1000.0 / f64::from(speed)).ceil() as i32;
        if mode != Mode::Car {
            if let Some(&k) = net.edge_slope.get(e) {
                // `MultistageTraversalTimeCalculator` with the slope costs
                trav = crate::elevation::sloped_seconds(trav, k);
            }
        }
        // Never less than 0 for the lengths and speeds of a network. Those of
        // a file used in place may be anything, and going round a loop that
        // takes less than no time would never end.
        let trav = trav.max(0);
        let turn = if s0.back_edge >= 0 && mode == Mode::Car {
            let (from, to) = if self.reverse {
                (e, s0.back_edge as usize)
            } else {
                (s0.back_edge as usize, e)
            };
            car_turn_cost(net.out_angle(from), net.in_angle(to))
        } else {
            0
        };
        s1.dur = s1.dur.wrapping_add(trav + turn);
        s1.dist = s1.dist.wrapping_add(len);
        if s1.dur == s0.dur {
            s1.dur += 1;
        }
        if s1.dist == s0.dist {
            s1.dist += 1;
        }
        Some(s1)
    }

    /// `dominates(s1, s2)`. Two states inside the same turn restrictions
    /// (the same progress through them) are compared by time in a car
    /// search toward a destination, which returns the fastest route; R5
    /// keeps the first of them to reach the edge whatever its time.
    fn dominates(&self, a: &St, b: &St) -> bool {
        let as_fast = match self.ties_by_length && a.dur == b.dur {
            true => self.by_length(a, b).is_le(),
            false => a.dur <= b.dur,
        };
        if a.tr == NONE && b.tr == NONE {
            return as_fast;
        }
        if a.tr != NONE && b.tr != NONE {
            return self.maps[a.tr as usize] == self.maps[b.tr as usize]
                && ((self.car.is_none() && !self.by_time) || as_fast);
        }
        false
    }

    /// The order of two ways of the same time: the shortest first; of the
    /// same length, by the edges from the last one back, the lowest number
    /// first where they part. An order of the ways alone, that going on
    /// along the same edge does not change: the search ends with the first,
    /// however it comes by them.
    fn by_length(&self, a: &St, b: &St) -> Ordering {
        let (mut x, mut y) = (a, b);
        let mut order = a.dist.cmp(&b.dist);
        while order.is_eq() {
            order = x.back_edge.cmp(&y.back_edge);
            if x.back == y.back || x.back == NONE || y.back == NONE {
                break;
            }
            x = &self.states[x.back as usize];
            y = &self.states[y.back as usize];
        }
        order
    }

    /// `isDominated(newState)`: drops the existing states it dominates.
    fn is_dominated(&mut self, s: &St) -> bool {
        let e = s.back_edge as u32;
        let Some(list) = self.at_edge.get_mut(&e) else {
            return false;
        };
        // compacted in place, in order (no allocation per step)
        let mut list = std::mem::take(list);
        let n = list.len();
        let mut w = 0;
        let mut dominated = false;
        for i in 0..n {
            let id = list[i];
            let ex = &self.states[id as usize];
            if self.dominates(ex, s) {
                dominated = true;
                list.copy_within(i..n, w);
                w += n - i;
                break;
            } else if !self.dominates(s, ex) {
                list[w] = id;
                w += 1;
            }
        }
        list.truncate(w);
        *self.at_edge.get_mut(&e).expect("present") = list;
        dominated
    }

    fn calc_heuristic(&self, s: &St) -> i32 {
        let Some(d) = self.dest else { return 0 };
        if let Some(c) = &self.car {
            return c.at(self.net, s.vertex as usize);
        }
        let v = s.vertex as usize;
        let dlat = d.fixed_lat - self.net.v_lat[v];
        let dlon = f64::from(d.fixed_lon) - f64::from(self.net.v_lon[v]);
        let x = self.mm_per_lon_fixed * dlon;
        let y = mm_per_unit_lat_fixed() * f64::from(dlat);
        let dist = (x * x + y * y).sqrt();
        (dist * self.max_speed_s_per_mm) as i32
    }

    /// `StreetRouter.route()`; a car search toward a destination uses an
    /// estimate that never overstates the time left (see
    /// [`CarEst::at`]) and returns the fastest route, where R5's
    /// estimate (at 2.22 m/s for cars) does not.
    pub(crate) fn route(&mut self) {
        #[cfg(test)]
        let (plain, r5) = (self.no_estimate, self.r5_estimate);
        #[cfg(not(test))]
        let (plain, r5) = (false, false);
        if let (Some(d), Mode::Car, false) = (self.dest, self.mode, r5) {
            self.car = Some(CarEst::of(self.net, &d, !plain && !self.reverse));
        } else if let Some(d) = self.dest {
            let max_abs = d
                .fixed_lat
                .abs()
                .max(self.max_abs_origin_lat.wrapping_abs());
            let rad = (f64::from(max_abs) / 1e7).to_radians();
            self.mm_per_lon_fixed = mm_per_unit_lat_fixed() * rad.cos();
            let mut speed = f64::from(self.req.speed(self.mode));
            if speed == 0.0 {
                speed = 36.11;
            }
            self.max_speed_s_per_mm = 1.0 / (speed * 1000.0);
        }
        let dist_limit_mm = if self.distance_limit_m > 0 {
            self.distance_limit_m.wrapping_mul(1000)
        } else {
            i32::MAX
        };
        let time_limit = if self.time_limit > 0 {
            self.time_limit
        } else {
            i32::MAX
        };
        let net = self.net;
        while let Some((key, id)) = self.queue.poll() {
            let s0 = self.states[id as usize].clone();
            if s0.back_edge >= 0
                && !self
                    .at_edge
                    .get(&(s0.back_edge as u32))
                    .is_some_and(|l| l.contains(&id))
            {
                continue;
            }
            // a car search toward a destination stops once no state left
            // can arrive sooner (each state's key is a lower bound of the
            // arrival of any path through it); R5 stops on the time so
            // far, which is the same with no estimate and later with one
            if self.car.is_some() {
                if key > self.best_at_dest.min(self.latest) {
                    break;
                }
            } else if s0.dur > self.best_at_dest {
                break;
            }
            if let Some((vertex_stop, min_time)) = self.stop_search {
                let stop = vertex_stop[s0.vertex as usize];
                if stop >= 0 && s0.dur >= min_time {
                    let e = self.stops.entry(stop as u32).or_insert_with(|| {
                        self.stops_order.push(stop as u32);
                        i32::MAX
                    });
                    if *e > s0.dur {
                        *e = s0.dur;
                    }
                }
                if self.stops.len() >= MAX_ACCESS_STOPS {
                    self.queue.clear();
                    break;
                }
            }
            if let Some(d) = self.dest {
                if s0.vertex == d.vertex0 || s0.vertex == d.vertex1 {
                    if let Some(at) = self.state_at_split(&d) {
                        if self.best_at_dest > at.dur {
                            self.best_at_dest = at.dur;
                        }
                    }
                }
            }
            self.settled += 1;
            let v = s0.vertex as usize;
            let edges = if self.reverse {
                net.in_edges(v)
            } else {
                net.out_edges(v)
            };
            for &e in edges {
                if self.ban != 0 && net.marks(e as usize) & self.ban != 0 {
                    continue;
                }
                let Some(mut s1) = self.traverse_with(&s0, id, e as usize, self.req) else {
                    continue;
                };
                if s1.dist <= dist_limit_mm && s1.dur < time_limit && !self.is_dominated(&s1) {
                    s1.heuristic = self.calc_heuristic(&s1);
                    let nid = self.push_state(s1);
                    self.put_at_edge(e, nid);
                    self.queue.offer((self.key(nid), nid));
                }
            }
        }
    }

    /// The best state at the end of edge `e` (`getStateAtEdge`: the least
    /// time, ties to the later state).
    fn state_at_edge(&self, e: u32) -> Option<u32> {
        let list = self.at_edge.get(&e)?;
        let mut best: Option<u32> = None;
        for &id in list {
            best = match best {
                Some(b) if self.states[b as usize].dur < self.states[id as usize].dur => Some(b),
                _ => Some(id),
            };
        }
        best
    }

    /// `getStateAtVertex(v)`: over the edges into `v` (out of it in a
    /// reverse search), the least time, ties to the first edge.
    pub(crate) fn state_at_vertex(&self, v: u32) -> Option<u32> {
        let net = self.net;
        let edges = if self.reverse {
            net.out_edges(v as usize)
        } else {
            net.in_edges(v as usize)
        };
        let mut ret: Option<u32> = None;
        for &e in edges {
            let Some(id) = self.state_at_edge(e) else {
                continue;
            };
            ret = match ret {
                Some(r) if self.states[r as usize].dur <= self.states[id as usize].dur => Some(r),
                _ => Some(id),
            };
        }
        ret
    }

    /// The candidate states of `getState(split)` (forward search), in R5's
    /// order: from the edges into `vertex0` onto the split edge, then from
    /// the edges into `vertex1` onto its reverse. The part of the edge is
    /// timed at the speed of the arriving state's mode, as R5 times it, but
    /// for a bicycle, which travels it as the direction allows
    /// ([`bicycle_end_mode`], as the travel-time matrices time it). A car
    /// comes only by an edge open to cars, which R5 does not ask: both are
    /// where a point links by [`super::link::find_split`], and one may not
    /// be by [`super::link::find_split_driving`].
    fn split_candidates(&mut self, split: &Split) -> Vec<St> {
        let net = self.net;
        let mut out = Vec::new();
        for (edge, from_v, dist) in [
            (split.edge, split.vertex0, split.distance0_mm),
            (split.edge + 1, split.vertex1, split.distance1_mm),
        ] {
            if !self.may_arrive_by(edge) {
                continue;
            }
            for &inc in net.in_edges(from_v as usize) {
                let Some(list) = self.at_edge.get(&inc).cloned() else {
                    continue;
                };
                for id in list {
                    out.extend(self.onto_split(id, edge, dist));
                }
            }
        }
        out
    }

    /// Whether the search may end on the directed edge `e`, along a part of
    /// it: a car where cars may go, but for going round to where it is, or
    /// where there is nothing to go along; other modes where the split is.
    fn may_arrive_by(&self, e: u32) -> bool {
        self.is_there(e) || self.may_go_along(e) && !is_round(self.net, self.there, e)
    }

    fn may_go_along(&self, e: u32) -> bool {
        self.mode != Mode::Car || self.net.edge_flags[e as usize] & ALLOWS_CAR != 0
    }

    /// Whether the destination is where the edge `e` of its street starts.
    fn is_there(&self, e: u32) -> bool {
        self.there[e as usize % 2]
    }

    /// The state at a split, from the state `id` at the start of the
    /// directed edge `edge` it is on, `dist` millimetres from it; `None`
    /// when a turn restriction forbids the turn onto the edge. At a
    /// destination that is there already ([`Router::set_there`]) nothing is
    /// left to do.
    fn onto_split(&mut self, id: u32, edge: u32, dist: i32) -> Option<St> {
        let net = self.net;
        let s = self.states[id as usize].clone();
        if self.is_there(edge) {
            return Some(St {
                vertex: u32::MAX,
                back_edge: edge as i32,
                dist: s.dist.wrapping_add(dist),
                back: id,
                tr: NONE,
                heuristic: 0,
                ..s
            });
        }
        self.can_turn_from(&s, edge)?;
        let turn = if s.mode == Mode::Car && s.back_edge >= 0 {
            car_turn_cost(
                net.out_angle(s.back_edge as usize),
                net.in_angle(edge as usize),
            )
        } else {
            0
        };
        // a bicycle travels the part as the edge allows (R5: by the mode
        // of the state arriving at the vertex)
        let mode = if self.mode == Mode::Bicycle {
            self.end_mode(edge as usize)
        } else {
            s.mode
        };
        let speed = self.speed_on(edge as usize, mode);
        let trav = (f64::from(dist) / 1000.0 / f64::from(speed) + 0.5).floor() as i32;
        Some(St {
            vertex: u32::MAX,
            back_edge: edge as i32,
            dur: s.dur.wrapping_add(turn + trav),
            dist: s.dist.wrapping_add(dist),
            mode,
            back: id,
            tr: NONE,
            heuristic: 0,
        })
    }

    /// The start states, `(directed edge, seconds)`, of a router whose
    /// origin has been set and that has not searched yet.
    pub(crate) fn starts(&self) -> Vec<(u32, i32)> {
        let start = |s: &St| (s.back_edge as u32, s.dur);
        self.states.iter().map(start).collect()
    }

    /// Drive a trip found by other means (a car hierarchy) step by step, as
    /// [`Router::route`] would, instead of searching: the states of its
    /// path are kept, and the id of the one at `split` is returned, as
    /// [`Router::final_state`] does. `None` when a step is not one that a
    /// search may take (the edges do not follow each other, a permission, a
    /// turn restriction) or the seconds are not the trip's: that would be
    /// an error of whatever found it.
    pub(crate) fn drive(
        &mut self,
        trip: &super::car_hierarchy::Trip,
        split: &Split,
    ) -> Option<u32> {
        let net = self.net;
        let (&first, rest) = trip.edges.split_first()?;
        let mut at =
            self.states
                .iter()
                .position(|s| s.back == NONE && s.back_edge == first as i32)? as u32;
        for &e in rest {
            let s = self.states[at as usize].clone();
            if net.edge_from(e as usize) != s.vertex as usize {
                return None;
            }
            let next = self.traverse_with(&s, at, e as usize, self.req)?;
            at = self.push_state(next);
        }
        let (from, dist) = if trip.onto == split.edge {
            (split.vertex0, split.distance0_mm)
        } else {
            (split.vertex1, split.distance1_mm)
        };
        if self.states[at as usize].vertex != from || !self.may_arrive_by(trip.onto) {
            return None;
        }
        let last = self.onto_split(at, trip.onto, dist)?;
        (last.dur == trip.secs).then(|| self.push_state(last))
    }

    /// `getState(split)` without keeping the state.
    fn state_at_split(&mut self, split: &Split) -> Option<St> {
        let mut best: Option<St> = None;
        for c in self.split_candidates(split) {
            best = match best {
                Some(b) if b.dur < c.dur => Some(b),
                _ => Some(c),
            };
        }
        best
    }

    /// `getState(split)` after the search, kept in the arena: the id of
    /// the state at the destination, or `None` when unreachable.
    pub(crate) fn final_state(&mut self, split: &Split) -> Option<u32> {
        let s = self.state_at_split(split)?;
        Some(self.push_state(s))
    }

    /// The trip straight along the street segment from the origin's split
    /// `o` to the destination's split `d` when both meet the same segment
    /// (the same pair of edges), as the travel-time matrices take it; `None`
    /// when they meet different segments or the mode may not travel along
    /// the segment in the direction from `o` to `d`. Not one of R5's: its
    /// point-to-point search reaches the destination's split only from the
    /// two ends of its segment, so it goes to a corner and back.
    ///
    /// Seconds as the matrices count them: the walk off the street to `o`,
    /// then the length along the segment at the speed of the mode on the
    /// directed edge, each in whole seconds (`mm / (int)(speed * 1000)`);
    /// the walk off the street at `d` is not included (the caller adds it,
    /// as for a state the search reaches). The directed edge's permissions
    /// decide as on any other edge (`traverse_with`): a car needs
    /// `ALLOWS_CAR` on it (a one-way street against its direction has no
    /// such trip, but for that of no length, which is along the edge open),
    /// at the edge's speed in that direction (the car matrices
    /// time the length at the forward direction's speed whatever the edge
    /// allows); a bicycle travels it as the partial edges at the start and
    /// end of a trip ([`bicycle_end_mode`], as the bicycle matrices do):
    /// ridden at the cycling speed where it may ride (permission and level
    /// of traffic stress), walked at the walking speed where it may not but
    /// walking is allowed, ridden where neither is allowed; on foot the
    /// edge must allow walking. Like the partial edges of the search's
    /// start and end, the length has no slope cost.
    pub(crate) fn along_segment(&self, o: &Split, d: &Split) -> Option<AlongSegment> {
        if self.reverse || o.edge != d.edge {
            return None;
        }
        let net = self.net;
        let forward = match d.distance0_mm.cmp(&o.distance0_mm) {
            Ordering::Equal => self.may_go_along(o.edge) || !self.may_go_along(o.edge + 1),
            way => way == Ordering::Greater,
        };
        let e = if forward { o.edge } else { o.edge + 1 } as usize;
        let flags = net.edge_flags[e];
        let mode = match self.mode {
            Mode::Walk => {
                if flags & ALLOWS_PEDESTRIAN == 0 {
                    return None;
                }
                Mode::Walk
            }
            Mode::Bicycle => bicycle_end_mode(flags, self.req.lts),
            Mode::Car => {
                if flags & ALLOWS_CAR == 0 {
                    return None;
                }
                Mode::Car
            }
        };
        let on_mms = (self.speed_on(e, mode) * 1000.0f32) as i32;
        let walk_mms = (self.req.walk * 1000.0f32) as i32;
        if on_mms <= 0 || walk_mms <= 0 {
            return None;
        }
        let along_mm = (d.distance0_mm - o.distance0_mm).abs();
        Some(AlongSegment {
            edge: e as u32,
            mode,
            dur: o.distance_to_edge_mm / walk_mms + along_mm / on_mms,
        })
    }

    /// The states of the path ending at `id`, first to last.
    pub(crate) fn path(&self, id: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut cur = id;
        while cur != NONE {
            out.push(cur);
            cur = self.states[cur as usize].back;
        }
        out.reverse();
        out
    }

    /// The stops a stop search reached, by seconds.
    pub(crate) fn reached_stops(&self) -> &HashMap<u32, i32> {
        &self.stops
    }
}

#[cfg(test)]
#[path = "p2p_tests.rs"]
pub(crate) mod tests;
