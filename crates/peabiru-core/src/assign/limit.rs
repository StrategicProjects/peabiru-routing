//! The capacity as a limit ([`AssignParams::capacity_limit`]): travellers
//! who do not fit in a vehicle are left at the stop and go on from there.
//!
//! The assignment without the limit gives every departure minute of every
//! pair its fastest trip; each minute is a group of travellers (its share
//! of the trips of the pair). The vehicles are then followed in time order,
//! one boarding at a time: at each departure of a vehicle from a stop the
//! passengers on board keep their places, and the room left goes to those
//! who want to board there in the order they reached the stop, those who
//! reached it at the same moment sharing it in proportion. Those left
//! behind are routed again from that stop at that moment, never on a
//! vehicle that refused them; those who then cannot arrive within
//! `max_trip_duration` are not served.
//!
//! Every boarding comes after the moment it is decided (a traveller boards
//! a vehicle at least a minute after reaching its stop): when a departure is
//! worked out, every traveller who wants it is known, and what is decided
//! there changes only later departures. One pass in time order is then the
//! result of the rule; two departures at the same moment do not touch each
//! other, and the order between them, fixed, does not matter.
//!
//! A frequency-based trip is boarded at an expected time rather than on a
//! given vehicle: the vehicles of a period are counted one per headway from
//! its start, and a passenger is on the vehicle of the headway its start
//! (boarding time less the time of the template at the stop) falls in. A
//! boarding there is decided at its own time, and only when the vehicle has
//! room on every segment of the ride.

use super::capacity::TripMap;
use super::{
    capacity, minutes_share, AssignParams, DemandAssignment, OriginLoad, Plan, Ride, Totals,
    TripRide, NO_PERIOD,
};
use crate::street::StreetNetwork;
use crate::transit::expanded::Context;
use crate::transit::layer::FrequencyEntry;
use crate::transit::matrix::{weekday, TransitData, TransitParams};
use crate::transit::raptor::route_type_mode;
use crate::{RouteError, TransitLayer};
use std::collections::{BTreeMap, HashMap};

/// No time: a stop not reached.
const UNREACHED: i32 = i32::MAX;
/// A traveller boards a vehicle that leaves more than this after it
/// reaches the stop, as the search of the assignment boards.
const BOARD_WAIT: i32 = 60;
/// Of a stop reached in a round: by a vehicle, not by a walk.
const SELF: u32 = u32::MAX;

/// One ride of a traveller: the trip (and period) and the positions, when
/// the vehicle leaves the boarding stop, the seconds on board and the walk
/// before it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LegV {
    pub(crate) trip: TripRide,
    pub(crate) board_time: i32,
    pub(crate) ride_time: i32,
    pub(crate) transfer: i32,
}

/// One departure minute of a pair whose fastest trip rides public
/// transport, from the assignment without the limit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Traveller {
    /// The row of the demand.
    pub(crate) row: u32,
    /// The departure, seconds after midnight.
    pub(crate) departure: i32,
    pub(crate) access: i32,
    pub(crate) egress: i32,
    /// Seconds from the departure to the destination.
    pub(crate) total: i32,
    pub(crate) legs: Vec<LegV>,
}

/// The boardings refused: per segment of every pattern (as
/// `Totals::load`), per stop, per pattern and per trip ridden; and the
/// travellers refused, each counted once per place however many times it
/// was refused there: per segment, per stop, per row of the routes
/// ([`super::route_row`]) and per trip ridden.
#[derive(Debug, Clone, Default)]
pub(super) struct Denied {
    pub(super) seg: Vec<f64>,
    pub(super) stop: Vec<f64>,
    pub(super) pattern: Vec<f64>,
    pub(super) trip: TripMap<f64>,
    pub(super) seg_travellers: Vec<f64>,
    pub(super) stop_travellers: Vec<f64>,
    pub(super) route_travellers: BTreeMap<(u32, u8), f64>,
    pub(super) trip_travellers: TripMap<f64>,
}

/// A place where a traveller can be refused, for counting each traveller
/// once there: a stop, the boarding of a segment (pattern and position), a
/// row of the routes, a trip (pattern, trip, period) at a position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Stop(u32),
    Segment(usize),
    Route((u32, u8)),
    Trip((u32, u32, u32), u32),
}

/// A vehicle: pattern, trip, period ([`NO_PERIOD`] for a trip of the
/// timetable) and, of a period, the vehicle of it (see [`slot`]).
type Vehicle = (u32, u32, u32, i64);

/// A departure of a vehicle from a stop: when, the vehicle, the position.
type EventKey = (i32, Vehicle, u32);

/// The vehicle of frequency period `f` that a passenger whose template
/// starts at `start` (seconds after midnight) is on: one per headway from
/// the start of the period.
pub(super) fn slot(f: &FrequencyEntry, start: i32) -> i64 {
    (i64::from(start) - i64::from(f.start)).div_euclid(i64::from(f.headway.max(1)))
}

/// The vehicle a ride is on.
fn vehicle(layer: &TransitLayer, leg: &LegV) -> Vehicle {
    let tr = &leg.trip;
    if tr.period == NO_PERIOD {
        return (tr.pattern, tr.trip, NO_PERIOD, 0);
    }
    let trip = &layer.patterns[tr.pattern as usize].trips[tr.trip as usize];
    let start = leg
        .board_time
        .wrapping_sub(trip.departures[tr.board_pos as usize]);
    (
        tr.pattern,
        tr.trip,
        tr.period,
        slot(&trip.frequencies[tr.period as usize], start),
    )
}

/// What a group of travellers has become.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    Riding,
    /// At the destination at this time.
    Arrived(i32),
    NotServed,
}

/// Travellers of one pair and minute who share what happens to them.
#[derive(Debug, Clone)]
struct Group {
    row: u32,
    /// Trips (the unit of the demand).
    w: f64,
    departure: i32,
    /// Seconds to the destination without the limit.
    total: i32,
    access: i32,
    /// The rides made.
    done: Vec<LegV>,
    /// The rides planned, from `next`.
    plan: Vec<LegV>,
    next: usize,
    /// Seconds from the last ride (or from the stop where the group was
    /// left, when it walks from there) to the destination.
    egress: i32,
    denied: bool,
    /// The vehicles that refused it, sorted.
    forbidden: Vec<Vehicle>,
    /// The places where it was refused, sorted.
    refused_at: Vec<Place>,
    end: End,
}

/// A traveller group that wants to board at a departure.
#[derive(Debug, Clone, Copy)]
struct Request {
    group: u32,
    alight: u32,
    /// When the group reached the stop.
    ready: i32,
}

/// What the search from a stop needs of the network.
struct Net<'a> {
    layer: &'a TransitLayer,
    transfers: &'a [Vec<(u32, i32)>],
    active: Vec<bool>,
    /// The patterns of the modes ridden with a service on the date.
    allowed: Vec<bool>,
    walk_mms: i32,
    max_walk_mm: i32,
}

impl<'a> Net<'a> {
    fn new(
        layer: &'a TransitLayer,
        transfers: &'a [Vec<(u32, i32)>],
        tp: &TransitParams,
        walk_mms: i32,
    ) -> Net<'a> {
        let active = layer.active_services(tp.date, weekday(tp.date));
        let allowed = layer
            .patterns
            .iter()
            .map(|pat| {
                route_type_mode(pat.route_type)
                    .flatten()
                    .is_some_and(|m| tp.transit_modes.contains(&m))
                    && pat
                        .services
                        .iter()
                        .any(|&s| active.get(s as usize).copied().unwrap_or(false))
            })
            .collect();
        Net {
            layer,
            transfers,
            active,
            allowed,
            walk_mms,
            max_walk_mm: walk_mms.saturating_mul(tp.max_walk_time.saturating_mul(60)),
        }
    }

    fn runs(&self, service: u32) -> bool {
        self.active.get(service as usize).copied().unwrap_or(false)
    }

    /// The first vehicle of pattern `p` that leaves position `i` after
    /// `earliest` and is not `forbidden`: a trip of the timetable leaving
    /// after it, or a frequency-based trip at its expected boarding (the
    /// next vehicle of the period when that one is forbidden). Of two that
    /// leave at the same time, the first in the order of the pattern's
    /// trips and periods. `(trip, period, vehicle, boarding time)`.
    fn board(
        &self,
        p: u32,
        i: usize,
        earliest: i32,
        forbidden: &[Vehicle],
    ) -> Option<(u32, u32, i64, i32)> {
        let pat = &self.layer.patterns[p as usize];
        let mut best: Option<(u32, u32, i64, i32)> = None;
        let better = |b: i32, best: &Option<(u32, u32, i64, i32)>| best.map_or(true, |x| b < x.3);
        for (t, trip) in pat.trips.iter().enumerate() {
            if !self.runs(trip.service) {
                continue;
            }
            let Some(&dep) = trip.departures.get(i) else {
                continue;
            };
            let t = t as u32;
            if !trip.is_frequency() {
                if dep > earliest
                    && dep < i32::MAX
                    && better(dep, &best)
                    && forbidden.binary_search(&(p, t, NO_PERIOD, 0)).is_err()
                {
                    best = Some((t, NO_PERIOD, 0, dep));
                }
                continue;
            }
            for (e, f) in trip.frequencies.iter().enumerate() {
                let Some(mut b) = crate::options::search::frequency_board(f, dep, earliest) else {
                    continue;
                };
                let found = loop {
                    let s = slot(f, b.wrapping_sub(dep));
                    if forbidden.binary_search(&(p, t, e as u32, s)).is_err() {
                        break Some(s);
                    }
                    // the next vehicle of the period
                    let Some(next) = b.checked_add(f.headway) else {
                        break None;
                    };
                    let start = i64::from(next) - i64::from(dep);
                    let runs = if f.exact {
                        start < i64::from(f.end)
                    } else {
                        start <= i64::from(f.end)
                    };
                    if !runs {
                        break None;
                    }
                    b = next;
                };
                if let Some(s) = found {
                    if better(b, &best) {
                        best = Some((t, e as u32, s, b));
                    }
                }
            }
        }
        best
    }
}

/// How a stop was reached by a vehicle in a round.
#[derive(Debug, Clone, Copy, Default)]
struct RideLabel {
    pattern: u32,
    trip: u32,
    period: u32,
    board_pos: u32,
    alight_pos: u32,
    board_time: i32,
    board_stop: u32,
}

/// The vehicle a pattern's scan is on.
#[derive(Clone, Copy)]
struct OnBoard {
    trip: u32,
    period: u32,
    board_pos: usize,
    board_time: i32,
    board_stop: u32,
}

/// A search from one stop at one time, by rounds (one more vehicle each):
/// the earliest arrival at every stop.
#[derive(Default)]
struct Search {
    n: usize,
    rounds: usize,
    /// Per round and stop: the arrival by a vehicle of the round, and how.
    ride: Vec<i32>,
    label: Vec<RideLabel>,
    /// Per round and stop: the arrival on foot or by vehicle from which a
    /// vehicle of the next round may be boarded, and the stop walked from
    /// ([`SELF`]: this one).
    walk: Vec<i32>,
    walk_from: Vec<u32>,
    /// Per stop, the earliest arrival by a vehicle and the earliest of all,
    /// over the rounds so far: a round keeps only what is earlier.
    best_ride: Vec<i32>,
    best: Vec<i32>,
    marked: Vec<bool>,
    seen: Vec<bool>,
    time: i32,
}

impl Search {
    /// The search from `source` at `time` with at most `rounds` vehicles,
    /// none of `forbidden`, reaching stops before `limit`.
    fn run(
        &mut self,
        net: &Net,
        source: u32,
        time: i32,
        rounds: usize,
        forbidden: &[Vehicle],
        limit: i32,
    ) {
        let layer = net.layer;
        let n = layer.stop_ids.len();
        self.n = n;
        self.rounds = rounds;
        self.time = time;
        let cells = (rounds + 1) * n;
        for v in [&mut self.ride, &mut self.walk] {
            v.clear();
            v.resize(cells, UNREACHED);
        }
        self.walk_from.clear();
        self.walk_from.resize(cells, SELF);
        self.label.resize(cells, RideLabel::default());
        self.best.clear();
        self.best.resize(n, UNREACHED);
        self.best_ride.clear();
        self.best_ride.resize(n, UNREACHED);
        self.marked.clear();
        self.marked.resize(n, false);
        self.seen.clear();
        self.seen.resize(layer.patterns.len(), false);

        let s = source as usize;
        let mut marked: Vec<u32> = Vec::new();
        if time < limit {
            self.walk[s] = time;
            self.best[s] = time;
            marked.push(source);
            for &(t, mm) in &net.transfers[s] {
                if mm < net.max_walk_mm {
                    let tt = time.saturating_add(mm / net.walk_mms);
                    let tu = t as usize;
                    if tt < limit && tt < self.best[tu] {
                        self.walk[tu] = tt;
                        self.walk_from[tu] = source;
                        self.best[tu] = tt;
                        marked.push(t);
                    }
                }
            }
        }
        for r in 1..=rounds {
            if marked.is_empty() {
                break;
            }
            let prev = (r - 1) * n;
            let here = r * n;
            for &m in &marked {
                self.marked[m as usize] = true;
            }
            let mut patterns: Vec<u32> = Vec::new();
            for &m in &marked {
                for &p in &layer.patterns_for_stop[m as usize] {
                    if !self.seen[p as usize] && net.allowed[p as usize] {
                        self.seen[p as usize] = true;
                        patterns.push(p);
                    }
                }
            }
            patterns.sort_unstable();
            let mut reached: Vec<u32> = Vec::new();
            for &p in &patterns {
                self.seen[p as usize] = false;
                let pat = &layer.patterns[p as usize];
                let mut on: Option<OnBoard> = None;
                for (i, &stop) in pat.stops.iter().enumerate() {
                    let su = stop as usize;
                    if let Some(c) = on {
                        if pat.dropoffs[i] {
                            let trip = &pat.trips[c.trip as usize];
                            let arr = if c.period == NO_PERIOD {
                                trip.arrivals[i]
                            } else {
                                c.board_time.wrapping_add(
                                    trip.arrivals[i].wrapping_sub(trip.departures[c.board_pos]),
                                )
                            };
                            if arr < limit && arr < self.best_ride[su] {
                                self.ride[here + su] = arr;
                                self.label[here + su] = RideLabel {
                                    pattern: p,
                                    trip: c.trip,
                                    period: c.period,
                                    board_pos: c.board_pos as u32,
                                    alight_pos: i as u32,
                                    board_time: c.board_time,
                                    board_stop: c.board_stop,
                                };
                                self.best_ride[su] = arr;
                                reached.push(stop);
                            }
                        }
                    }
                    if pat.pickups[i] && self.marked[su] {
                        let earliest = self.walk[prev + su].saturating_add(BOARD_WAIT);
                        if let Some((trip, period, _, b)) = net.board(p, i, earliest, forbidden) {
                            let stay = on.map_or(i32::MAX, |c| {
                                let t = &pat.trips[c.trip as usize];
                                if c.period == NO_PERIOD {
                                    t.departures[i]
                                } else {
                                    c.board_time.wrapping_add(
                                        t.departures[i].wrapping_sub(t.departures[c.board_pos]),
                                    )
                                }
                            });
                            if b < stay {
                                on = Some(OnBoard {
                                    trip,
                                    period,
                                    board_pos: i,
                                    board_time: b,
                                    board_stop: stop,
                                });
                            }
                        }
                    }
                }
            }
            for &m in &marked {
                self.marked[m as usize] = false;
            }
            reached.sort_unstable();
            reached.dedup();
            let mut next: Vec<u32> = Vec::new();
            for &s in &reached {
                let su = s as usize;
                let arr = self.ride[here + su];
                if arr < self.best[su] {
                    self.walk[here + su] = arr;
                    self.walk_from[here + su] = SELF;
                    self.best[su] = arr;
                    next.push(s);
                }
                for &(t, mm) in &net.transfers[su] {
                    if mm < net.max_walk_mm {
                        let tt = arr.saturating_add(mm / net.walk_mms);
                        let tu = t as usize;
                        if tt < limit && tt < self.best[tu] {
                            self.walk[here + tu] = tt;
                            self.walk_from[here + tu] = s;
                            self.best[tu] = tt;
                            next.push(t);
                        }
                    }
                }
            }
            next.sort_unstable();
            next.dedup();
            marked = next;
        }
    }

    /// The earliest arrival at a destination with egress `egress` (`(stop,
    /// seconds)`): `(arrival, round, stop)`; of equal arrivals, the one with
    /// fewer vehicles, then the first stop of `egress`. Round 0 walks from
    /// the stop of the search.
    fn to_destination(&self, egress: &[(u32, i32)]) -> Option<(i32, usize, u32)> {
        let n = self.n;
        let mut best: Option<(i32, usize, u32)> = None;
        for &(s, e) in egress {
            let su = s as usize;
            for r in 0..=self.rounds {
                let t = if r == 0 {
                    self.walk[su]
                } else {
                    self.ride[r * n + su]
                };
                if t == UNREACHED {
                    continue;
                }
                let a = t.saturating_add(e);
                if best.map_or(true, |(b, br, _)| a < b || (a == b && r < br)) {
                    best = Some((a, r, s));
                }
            }
        }
        best
    }

    /// The rides to `stop` reached by a vehicle of round `r`, in order.
    fn legs(&self, stop: u32, r: usize) -> Vec<LegV> {
        let n = self.n;
        let mut legs = Vec::with_capacity(r);
        let (mut stop, mut r) = (stop as usize, r);
        while r > 0 {
            let k = r * n + stop;
            let lab = self.label[k];
            let b = lab.board_stop as usize;
            let kb = (r - 1) * n + b;
            let (transfer, from) = match self.walk_from[kb] {
                SELF => (0, b),
                f => {
                    let f = f as usize;
                    let base = if r == 1 {
                        self.walk[f]
                    } else {
                        self.ride[(r - 1) * n + f]
                    };
                    (self.walk[kb] - base, f)
                }
            };
            legs.push(LegV {
                trip: TripRide {
                    pattern: lab.pattern,
                    trip: lab.trip,
                    period: lab.period,
                    board_pos: lab.board_pos,
                    alight_pos: lab.alight_pos,
                },
                board_time: lab.board_time,
                ride_time: self.ride[k] - lab.board_time,
                transfer,
            });
            stop = from;
            r -= 1;
        }
        legs.reverse();
        legs
    }
}

/// Of passengers who want `want` places on the segments of a vehicle of
/// capacity `capacity` with loads `loads` (from the same segment on), the
/// share that fits on every segment, from 0 to 1. Room of less than a
/// billionth of the capacity, left by rounding, is no room, and a share
/// within a trillionth of all is all.
pub(super) fn share_that_fits(capacity: f64, loads: &[f64], want: &[f64]) -> f64 {
    let mut f = 1.0f64;
    for (&l, &d) in loads.iter().zip(want) {
        if d > 0.0 {
            let room = capacity - l;
            let room = if room <= capacity * 1e-9 { 0.0 } else { room };
            f = f.min(room / d);
        }
    }
    if f >= 1.0 - 1e-12 {
        1.0
    } else {
        f.max(0.0)
    }
}

/// The simulation of a call.
struct Sim<'a> {
    net: Net<'a>,
    setup: &'a capacity::Setup,
    ctx: &'a Context<'a>,
    max_t: i32,
    max_rides: usize,
    /// Per demand row, its destination among those of the search.
    dest: Vec<u32>,
    /// Per pattern, where its segments start in `Denied::seg`.
    offset: &'a [usize],
    groups: Vec<Group>,
    events: BTreeMap<EventKey, Vec<Request>>,
    /// The load of each segment of each vehicle with a capacity boarded.
    loads: HashMap<Vehicle, Vec<f64>>,
    denied: Denied,
    n_denied: usize,
    search: Search,
}

impl Sim<'_> {
    /// When a ride's vehicle leaves its boarding stop, as the departures
    /// are worked out: for a trip of the timetable the latest of its
    /// departures up to there (so that its stops come in order), for a
    /// frequency-based trip the boarding time.
    fn event(&self, leg: &LegV) -> EventKey {
        let v = vehicle(self.net.layer, leg);
        let tr = &leg.trip;
        let time = if tr.period == NO_PERIOD {
            let trip = &self.net.layer.patterns[tr.pattern as usize].trips[tr.trip as usize];
            trip.departures[..=tr.board_pos as usize]
                .iter()
                .copied()
                .max()
                .unwrap_or(leg.board_time)
        } else {
            leg.board_time
        };
        (time, v, tr.board_pos)
    }

    fn request(&mut self, g: u32, leg: LegV, ready: i32) {
        let key = self.event(&leg);
        self.events.entry(key).or_default().push(Request {
            group: g,
            alight: leg.trip.alight_pos,
            ready,
        });
    }

    /// Group `g` boards its next ride.
    fn board(&mut self, g: u32) {
        let gr = &mut self.groups[g as usize];
        let leg = gr.plan[gr.next];
        gr.done.push(leg);
        gr.next += 1;
        let alight = leg.board_time.wrapping_add(leg.ride_time);
        if gr.next < gr.plan.len() {
            let next = gr.plan[gr.next];
            self.request(g, next, alight.wrapping_add(next.transfer));
        } else {
            gr.end = End::Arrived(alight.wrapping_add(gr.egress));
        }
    }

    fn run(&mut self, cancel: &crate::CancelToken) -> Result<(), RouteError> {
        let layer = self.net.layer;
        let mut steps = 0usize;
        while let Some(((time, veh, pos), mut reqs)) = self.events.pop_first() {
            steps += 1;
            if steps % 1024 == 0 {
                cancel.check()?;
            }
            let (p, t, period, _) = veh;
            let pat = &layer.patterns[p as usize];
            let stop = pat.stops[pos as usize];
            reqs.sort_by(|a, b| a.ready.cmp(&b.ready).then(a.group.cmp(&b.group)));
            // (group, admitted, refused, ready)
            let mut outcome: Vec<(u32, f64, f64, i32)> = Vec::with_capacity(reqs.len());
            match self.setup.of_trip(layer, p, t) {
                None => outcome.extend(
                    reqs.iter()
                        .map(|r| (r.group, self.groups[r.group as usize].w, 0.0, r.ready)),
                ),
                Some(c) => {
                    let n_seg = pat.stops.len().saturating_sub(1);
                    let loads = self.loads.entry(veh).or_insert_with(|| vec![0.0; n_seg]);
                    let lo = pos as usize;
                    let mut k = 0;
                    while k < reqs.len() {
                        let mut e = k;
                        while e < reqs.len() && reqs[e].ready == reqs[k].ready {
                            e += 1;
                        }
                        let class = &reqs[k..e];
                        let hi = class.iter().map(|r| r.alight as usize).max().unwrap_or(lo);
                        let mut want = vec![0.0f64; hi - lo];
                        for r in class {
                            let w = self.groups[r.group as usize].w;
                            for v in &mut want[..r.alight as usize - lo] {
                                *v += w;
                            }
                        }
                        let f = share_that_fits(c, &loads[lo..], &want);
                        for r in class {
                            let w = self.groups[r.group as usize].w;
                            let (a, d) = if f >= 1.0 {
                                (w, 0.0)
                            } else if f <= 0.0 {
                                (0.0, w)
                            } else {
                                let a = w * f;
                                (a, w - a)
                            };
                            if a > 0.0 {
                                for l in &mut loads[lo..r.alight as usize] {
                                    *l += a;
                                }
                            }
                            outcome.push((r.group, a, d, r.ready));
                        }
                        k = e;
                    }
                }
            }
            let mut left: Vec<(u32, i32)> = Vec::new();
            for (g, a, d, ready) in outcome {
                if d > 0.0 {
                    self.n_denied += 1;
                    let seg = self.offset[p as usize] + pos as usize;
                    self.denied.seg[seg] += d;
                    self.denied.stop[stop as usize] += d;
                    self.denied.pattern[p as usize] += d;
                    let n_seg = pat.stops.len().saturating_sub(1);
                    self.denied
                        .trip
                        .entry((p, t, period))
                        .or_insert_with(|| vec![0.0; n_seg])[pos as usize] += d;
                    let refused = if a > 0.0 {
                        let mut copy = self.groups[g as usize].clone();
                        copy.w = d;
                        self.groups[g as usize].w = a;
                        self.groups.push(copy);
                        (self.groups.len() - 1) as u32
                    } else {
                        g
                    };
                    // the travellers refused here for the first time: the
                    // group shares its history, so all of it or none
                    let places = [
                        Place::Stop(stop),
                        Place::Segment(seg),
                        Place::Route(super::route_row(layer, p as usize)),
                        Place::Trip((p, t, period), pos),
                    ];
                    let at = &mut self.groups[refused as usize].refused_at;
                    for place in places {
                        let Err(k) = at.binary_search(&place) else {
                            continue;
                        };
                        at.insert(k, place);
                        let dn = &mut self.denied;
                        match place {
                            Place::Stop(s) => dn.stop_travellers[s as usize] += d,
                            Place::Segment(i) => dn.seg_travellers[i] += d,
                            Place::Route(r) => *dn.route_travellers.entry(r).or_insert(0.0) += d,
                            Place::Trip(key, i) => {
                                dn.trip_travellers
                                    .entry(key)
                                    .or_insert_with(|| vec![0.0; n_seg])
                                    [i as usize] += d
                            }
                        }
                    }
                    left.push((refused, ready));
                }
                if a > 0.0 {
                    self.board(g);
                }
            }
            if !left.is_empty() {
                self.again(stop, time, veh, &left);
            }
        }
        cancel.check()
    }

    /// Route again the groups `left` at `stop` at `time` by vehicle `veh`
    /// (`(group, when it reached the stop)`).
    fn again(&mut self, stop: u32, time: i32, veh: Vehicle, left: &[(u32, i32)]) {
        // the groups that share a search: the same vehicles forbidden and
        // the same rides left
        type Batch = (usize, Vec<Vehicle>);
        let mut batches: BTreeMap<Batch, Vec<(u32, i32)>> = BTreeMap::new();
        for &(g, ready) in left {
            let gr = &mut self.groups[g as usize];
            gr.denied = true;
            if let Err(at) = gr.forbidden.binary_search(&veh) {
                gr.forbidden.insert(at, veh);
            }
            let rides = self.max_rides.saturating_sub(gr.done.len());
            batches
                .entry((rides, gr.forbidden.clone()))
                .or_default()
                .push((g, ready));
        }
        for ((rides, forbidden), list) in batches {
            let limit = list
                .iter()
                .map(|&(g, _)| self.groups[g as usize].departure.saturating_add(self.max_t))
                .max()
                .unwrap_or(time);
            self.search
                .run(&self.net, stop, time, rides, &forbidden, limit);
            for (g, ready) in list {
                let gr = &self.groups[g as usize];
                let j = self.dest[gr.row as usize] as usize;
                let deadline = gr.departure.saturating_add(self.max_t);
                let found = self
                    .search
                    .to_destination(self.ctx.egress(j))
                    .filter(|&(a, _, _)| a < deadline);
                let Some((arrival, r, at)) = found else {
                    self.groups[g as usize].end = End::NotServed;
                    continue;
                };
                if r == 0 {
                    // walks from where it was left
                    let gr = &mut self.groups[g as usize];
                    gr.plan.clear();
                    gr.next = 0;
                    gr.egress = arrival - time;
                    gr.end = End::Arrived(arrival);
                    continue;
                }
                let legs = self.search.legs(at, r);
                let last = legs[legs.len() - 1];
                let first = legs[0];
                let gr = &mut self.groups[g as usize];
                gr.egress = arrival - (last.board_time + last.ride_time);
                gr.plan = legs;
                gr.next = 0;
                // still waiting at the same stop: it keeps the time it came
                let board_stop = self.net.layer.patterns[first.trip.pattern as usize].stops
                    [first.trip.board_pos as usize];
                let ready = if board_stop == stop && first.transfer == 0 {
                    ready
                } else {
                    time + first.transfer
                };
                self.request(g, first, ready);
            }
        }
    }
}

/// The tables of a call with the limit: `totals` holds the sums of the
/// assignment without it, `travellers` its departure minutes.
#[allow(clippy::too_many_arguments)]
pub(super) fn assign(
    net: &StreetNetwork,
    layer: &TransitLayer,
    data: &TransitData,
    ctx: &Context<'_>,
    plan: &Plan,
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
    tp: &TransitParams,
    mut totals: Totals,
    travellers: Vec<Traveller>,
) -> Result<DemandAssignment, RouteError> {
    let tw = tp.time_window as usize;
    let n_seg = *totals.offset.last().unwrap_or(&0);
    let zero = Denied {
        seg: vec![0.0; n_seg],
        stop: vec![0.0; layer.stop_ids.len()],
        pattern: vec![0.0; layer.patterns.len()],
        trip: TripMap::new(),
        seg_travellers: vec![0.0; n_seg],
        stop_travellers: vec![0.0; layer.stop_ids.len()],
        route_travellers: BTreeMap::new(),
        trip_travellers: TripMap::new(),
    };
    let walk_mms = ctx.walk_mms();
    let mut dest = vec![u32::MAX; demand.len()];
    for (row, &(_, d, _)) in demand.iter().enumerate() {
        if let Ok(j) = plan.dests.binary_search(&d) {
            dest[row] = j as u32;
        }
    }
    let offset = totals.offset.clone();
    let setup = totals
        .capacity
        .take()
        .expect("the limit is checked to have a capacity");
    let (groups, denied, n_denied) = {
        let mut sim = Sim {
            net: Net::new(layer, &data.transfers, tp, walk_mms),
            setup: &setup,
            ctx,
            max_t: tp.max_trip_duration.saturating_mul(60),
            max_rides: tp.max_rides,
            dest,
            offset: &offset,
            groups: Vec::with_capacity(travellers.len()),
            events: BTreeMap::new(),
            loads: HashMap::new(),
            denied: zero.clone(),
            n_denied: 0,
            search: Search::default(),
        };
        for t in travellers {
            let w = minutes_share(demand[t.row as usize].2, 1, tw);
            let g = sim.groups.len() as u32;
            let first = t.legs[0];
            sim.groups.push(Group {
                row: t.row,
                w,
                departure: t.departure,
                total: t.total,
                access: t.access,
                done: Vec::with_capacity(t.legs.len()),
                plan: t.legs,
                next: 0,
                egress: t.egress,
                denied: false,
                forbidden: Vec::new(),
                refused_at: Vec::new(),
                end: End::Riding,
            });
            let ready = t
                .departure
                .wrapping_add(t.access)
                .wrapping_add(first.transfer);
            sim.request(g, first, ready);
        }
        sim.run(&p.cancel)?;
        (sim.groups, sim.denied, sim.n_denied)
    };
    debug_assert!(groups.iter().all(|g| g.end != End::Riding));

    if n_denied == 0 {
        // nobody left behind: the tables without the limit
        totals.capacity = Some(setup);
        totals.denied = Some(zero);
        let mut out = totals.tables(net, layer, demand, tw);
        let pr = &mut out.pairs;
        let n = pr.origin.len();
        pr.denied = Some(vec![0.0; n]);
        pr.not_served = Some(vec![0.0; n]);
        pr.extra_time = Some(pr.travel_time.iter().map(|t| t.map(|_| 0.0)).collect());
        return Ok(out);
    }

    // the loads of the rides made, one group at a time
    let mut fresh = Totals::for_call(layer, demand.len(), p, Some(setup));
    fresh.pairs = std::mem::take(&mut totals.pairs);
    drop(totals);
    let mut o = OriginLoad::default();
    for g in &groups {
        if g.done.is_empty() {
            continue;
        }
        let a = o.rides.len() as u32;
        let ta = o.trip_rides.len() as u32;
        for leg in &g.done {
            let tr = leg.trip;
            o.rides.push(Ride {
                pattern: tr.pattern,
                board_pos: tr.board_pos,
                alight_pos: tr.alight_pos,
                ride_time: leg.ride_time,
            });
            o.trip_rides.push(tr);
            let start = if tr.period == NO_PERIOD {
                0
            } else {
                let trip = &layer.patterns[tr.pattern as usize].trips[tr.trip as usize];
                leg.board_time
                    .wrapping_sub(trip.departures[tr.board_pos as usize])
            };
            o.trip_spans.push((start, start));
        }
        o.paths.push((a, o.rides.len() as u32, g.w));
        o.trip_paths.push((ta, o.trip_rides.len() as u32, g.w));
    }
    fresh.add(layer, &o);
    if let Some(trips) = &mut fresh.trip_load {
        for (key, v) in &denied.trip {
            trips.entry(*key).or_insert_with(|| vec![0.0; v.len()]);
        }
    }
    fresh.denied = Some(denied);
    let mut out = fresh.tables(net, layer, demand, tw);

    // the pairs: the trips served as travelled
    let n = demand.len();
    let mut den = vec![0.0; n];
    let mut not_served = vec![0.0; n];
    // served, total, wait, street, ride, rides, extra
    let mut sums = vec![[0.0f64; 7]; n];
    for g in &groups {
        let r = g.row as usize;
        if g.denied {
            den[r] += g.w;
        }
        match g.end {
            End::NotServed => not_served[r] += g.w,
            End::Arrived(at) => {
                let total = f64::from(at.wrapping_sub(g.departure));
                let ride: f64 = g.done.iter().map(|l| f64::from(l.ride_time)).sum();
                let street = f64::from(g.access)
                    + g.done.iter().map(|l| f64::from(l.transfer)).sum::<f64>()
                    + f64::from(g.egress);
                let s = &mut sums[r];
                s[0] += g.w;
                s[1] += g.w * total;
                s[2] += g.w * (total - street - ride);
                s[3] += g.w * street;
                s[4] += g.w * ride;
                s[5] += g.w * g.done.len() as f64;
                s[6] += g.w * (total - f64::from(g.total));
            }
            End::Riding => {}
        }
    }
    let pr = &mut out.pairs;
    let mut extra = Vec::with_capacity(n);
    for r in 0..n {
        if den[r] <= 0.0 {
            // never refused: its trips as without the limit
            extra.push(pr.travel_time[r].map(|_| 0.0));
            continue;
        }
        let s = sums[r];
        let mean = |v: f64, per: f64| (s[0] > 0.0).then(|| v / (s[0] * per));
        pr.travel_time[r] = mean(s[1], 60.0);
        pr.wait_time[r] = mean(s[2], 60.0);
        pr.walk_time[r] = mean(s[3], 60.0);
        pr.ride_time[r] = mean(s[4], 60.0);
        pr.rides[r] = mean(s[5], 1.0);
        extra.push(mean(s[6], 60.0));
    }
    pr.denied = Some(den);
    pr.not_served = Some(not_served);
    pr.extra_time = Some(extra);
    Ok(out)
}

/// The trip the simulation gives a group left at `stop` at `time`, for the
/// tests: `(arrival, rides, seconds after the last ride or after `time`)`.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn route_again(
    layer: &TransitLayer,
    transfers: &[Vec<(u32, i32)>],
    p: &AssignParams,
    walk_mms: i32,
    stop: u32,
    time: i32,
    rides: usize,
    forbidden: &[(u32, u32, u32, i64)],
    egress: &[(u32, i32)],
    deadline: i32,
) -> Option<(i32, Vec<LegV>, i32)> {
    let tp = super::shortest_params(p).unwrap();
    let net = Net::new(layer, transfers, &tp, walk_mms);
    let mut forbidden = forbidden.to_vec();
    forbidden.sort_unstable();
    let mut search = Search::default();
    search.run(&net, stop, time, rides, &forbidden, deadline);
    let (arrival, r, at) = search.to_destination(egress)?;
    if arrival >= deadline {
        return None;
    }
    if r == 0 {
        return Some((arrival, Vec::new(), arrival - time));
    }
    let legs = search.legs(at, r);
    let last = legs[legs.len() - 1];
    Some((
        arrival,
        legs.clone(),
        arrival - (last.board_time + last.ride_time),
    ))
}
