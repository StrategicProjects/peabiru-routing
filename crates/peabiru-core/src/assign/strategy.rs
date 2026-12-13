//! The assignment by optimal strategies
//! ([`AssignMethod::FrequencyShare`](super::AssignMethod::FrequencyShare)):
//! H. Spiess and M. Florian, "Optimal strategies: a new assignment model
//! for transit networks", Transportation Research Part B 23(2), 83-102,
//! 1989, <https://doi.org/10.1016/0191-2615(89)90034-9>.
//!
//! The service of the departure window is a set of lines ([`Lines`]): each
//! pattern with departures in the window, with a frequency (departures
//! from its first stop per second of the window) and the mean times of
//! those departures between its stops. A traveller does not choose a path
//! but a strategy: at each stop a set of attractive lines, of which the
//! first vehicle to come is boarded. The strategy of least expected time
//! to a destination is found for all stops at once, from the destination
//! backwards ([`Search::run`]), and the demand of all origins is then
//! loaded on it, each stop sharing its passengers among its attractive
//! lines in proportion to their frequencies ([`Search::load`]).
//!
//! The states of a traveller are those of the search by timetable, so the
//! two methods allow the same trips. For each number of rides still
//! allowed:
//!
//! - *boarding at a stop* (`B`): reached from the origin by the access
//!   mode, or after a ride, at the stop of the alighting or at another
//!   after a walk. A vehicle has to be boarded here. The expected time is
//!   `60 s + wait_factor / F + sum(f x) / F` over the attractive lines,
//!   `F` the sum of their frequencies `f` and `x` the expected time of
//!   each from its departure.
//! - *on board* a line leaving a stop (`X`): the ride to the next stop
//!   and, there, the better of alighting and staying on.
//! - *alighted at a stop* (`A`): the best of the egress to the
//!   destination, boarding again at the stop, and walking to another stop
//!   to board there.
//!
//! Every destination is worked out on its own, and the destinations are
//! added to the tables one after another in their order, so the sums do
//! not depend on the number of threads.

use super::{AssignParams, DemandAssignment, Plan, Totals};
use crate::street::router::worker_threads;
use crate::street::StreetNetwork;
use crate::transit::expanded::{Context, OriginScratch};
use crate::transit::layer::{Pattern, TripSchedule};
use crate::transit::matrix::{weekday, TransitData, TransitParams};
use crate::transit::raptor::{route_type_mode, UNREACHED};
use crate::{RouteError, TransitLayer, TransitMode};
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

/// Seconds between reaching a stop and the first vehicle that can be
/// boarded there, as in the search by timetable.
pub(crate) const BOARD_SECONDS: f64 = 60.0;

/// The most rides a strategy may be limited to: the search holds the
/// network once per ride.
pub(crate) const MAX_RIDES: usize = 8;

const PICKUP: u8 = 1;
const DROPOFF: u8 = 2;
const HAS_PREV: u8 = 4;
const NONE: u32 = u32::MAX;

/// One line of [`Lines::new`]: a sequence of stops and, when it runs, its
/// frequency in vehicles per second, the seconds of each ride between
/// consecutive stops and the seconds it stands at each stop.
pub(crate) struct LineSpec<'a> {
    pub(crate) stops: &'a [u32],
    pub(crate) pickups: &'a [bool],
    pub(crate) dropoffs: &'a [bool],
    /// `(frequency, ride, dwell)`: one ride per pair of consecutive stops,
    /// one dwell per stop. `None` for a line that does not run.
    pub(crate) service: Option<(f64, Vec<f64>, Vec<f64>)>,
}

/// The lines of a window. A segment is a pair of consecutive stops of a
/// line; the segments are numbered line after line (as the loads of
/// `Totals` are), those of a line that does not run included.
pub(crate) struct Lines {
    n_stops: usize,
    /// Per segment: the frequency of its line, 0 when it does not run.
    freq: Vec<f64>,
    ride: Vec<f64>,
    /// Seconds the vehicle stands at the stop the segment starts at.
    dwell: Vec<f64>,
    from: Vec<u32>,
    to: Vec<u32>,
    flags: Vec<u8>,
    line: Vec<u32>,
    /// Per stop, the segments of running lines that end there and let
    /// passengers off.
    arrive_at: Vec<u32>,
    arrive: Vec<u32>,
    /// Per stop, `(stop, seconds)` of the walks that end there.
    walk_at: Vec<u32>,
    walk: Vec<(u32, f64)>,
}

impl Lines {
    /// `walks` holds `(from, to, seconds)`.
    pub(crate) fn new<'a>(
        n_stops: usize,
        lines: impl Iterator<Item = LineSpec<'a>>,
        walks: &[(u32, u32, f64)],
    ) -> Lines {
        let mut l = Lines {
            n_stops,
            freq: Vec::new(),
            ride: Vec::new(),
            dwell: Vec::new(),
            from: Vec::new(),
            to: Vec::new(),
            flags: Vec::new(),
            line: Vec::new(),
            arrive_at: vec![0; n_stops + 1],
            arrive: Vec::new(),
            walk_at: vec![0; n_stops + 1],
            walk: Vec::new(),
        };
        for (k, spec) in lines.enumerate() {
            let n = spec.stops.len();
            for i in 0..n.saturating_sub(1) {
                let (f, ride, dwell) = match &spec.service {
                    Some((f, ride, dwell)) if *f > 0.0 => (*f, ride[i], dwell[i]),
                    _ => (0.0, 0.0, 0.0),
                };
                let mut flags = 0;
                if spec.pickups[i] {
                    flags |= PICKUP;
                }
                if spec.dropoffs[i + 1] {
                    flags |= DROPOFF;
                }
                if i > 0 {
                    flags |= HAS_PREV;
                }
                l.freq.push(f);
                l.ride.push(ride.max(0.0));
                l.dwell.push(if i > 0 { dwell.max(0.0) } else { 0.0 });
                l.from.push(spec.stops[i]);
                l.to.push(spec.stops[i + 1]);
                l.flags.push(flags);
                l.line.push(k as u32);
            }
        }
        // the segments by the stop they end at
        let ends = |seg: usize| l.freq[seg] > 0.0 && l.flags[seg] & DROPOFF != 0;
        for seg in 0..l.freq.len() {
            if ends(seg) {
                l.arrive_at[l.to[seg] as usize + 1] += 1;
            }
        }
        for s in 0..n_stops {
            l.arrive_at[s + 1] += l.arrive_at[s];
        }
        let mut next = l.arrive_at.clone();
        l.arrive = vec![0; l.arrive_at[n_stops] as usize];
        for seg in 0..l.freq.len() {
            if ends(seg) {
                let at = &mut next[l.to[seg] as usize];
                l.arrive[*at as usize] = seg as u32;
                *at += 1;
            }
        }
        // the walks by the stop they end at, in the order given
        for &(_, to, _) in walks {
            l.walk_at[to as usize + 1] += 1;
        }
        for s in 0..n_stops {
            l.walk_at[s + 1] += l.walk_at[s];
        }
        let mut next = l.walk_at.clone();
        l.walk = vec![(0, 0.0); walks.len()];
        for &(from, to, seconds) in walks {
            let at = &mut next[to as usize];
            l.walk[*at as usize] = (from, seconds);
            *at += 1;
        }
        l
    }

    fn n_segments(&self) -> usize {
        self.freq.len()
    }

    /// The lines of a network in the window `[from, from + window)`
    /// (seconds): the patterns of the `modes` with trips of an active
    /// service that leave their first stop in it.
    ///
    /// A scheduled trip is one departure. A trip of `frequencies.txt` is,
    /// for each of its periods, the seconds of the period inside the
    /// window over the headway. The frequency of the pattern is the sum
    /// over the seconds of the window; its times between stops are the
    /// means of those of its trips, weighted by their departures.
    fn of_window(
        layer: &TransitLayer,
        active: &[bool],
        modes: &[TransitMode],
        from: i32,
        window: i32,
        walks: &[(u32, u32, f64)],
    ) -> Lines {
        let (lo, hi) = (i64::from(from), i64::from(from) + i64::from(window));
        let specs = layer.patterns.iter().map(|pat| {
            let n = pat.stops.len();
            let mut spec = LineSpec {
                stops: &pat.stops,
                pickups: &pat.pickups,
                dropoffs: &pat.dropoffs,
                service: None,
            };
            if !line_allowed(pat, modes) || n < 2 {
                return spec;
            }
            let mut departures = 0.0;
            let mut ride = vec![0.0; n - 1];
            let mut dwell = vec![0.0; n];
            for trip in pat.trips.iter() {
                if !trip_runs(trip, active, n) {
                    continue;
                }
                let weight = window_departures(trip, lo, hi);
                if weight <= 0.0 {
                    continue;
                }
                departures += weight;
                for (i, r) in ride.iter_mut().enumerate() {
                    *r += weight
                        * (i64::from(trip.arrivals[i + 1]) - i64::from(trip.departures[i])) as f64;
                }
                for (i, d) in dwell.iter_mut().enumerate() {
                    *d += weight
                        * (i64::from(trip.departures[i]) - i64::from(trip.arrivals[i])) as f64;
                }
            }
            if departures > 0.0 {
                ride.iter_mut().for_each(|r| *r /= departures);
                dwell.iter_mut().for_each(|d| *d /= departures);
                spec.service = Some((departures / f64::from(window), ride, dwell));
            }
            spec
        });
        Lines::new(layer.stop_ids.len(), specs, walks)
    }
}

/// Whether the trips of a pattern are of the modes ridden.
pub(super) fn line_allowed(pat: &Pattern, modes: &[TransitMode]) -> bool {
    matches!(route_type_mode(pat.route_type), Some(Some(m)) if modes.contains(&m))
}

/// Whether a trip of a pattern of `n` stops runs on the date (`active`,
/// per service) with a time at every stop.
pub(super) fn trip_runs(trip: &TripSchedule, active: &[bool], n: usize) -> bool {
    active.get(trip.service as usize).copied().unwrap_or(false)
        && trip.arrivals.len() == n
        && trip.departures.len() == n
}

/// The departures of a trip from its first stop in the window `[lo, hi)`
/// (seconds): 1 or 0 for a trip of the timetable; for a trip of
/// `frequencies.txt`, for each of its periods, the seconds of the period
/// inside the window over the headway.
pub(super) fn window_departures(trip: &TripSchedule, lo: i64, hi: i64) -> f64 {
    let first = i64::from(trip.departures[0]);
    if trip.is_frequency() {
        trip.frequencies
            .iter()
            .filter(|f| f.headway > 0)
            .map(|f| {
                let a = (i64::from(f.start) + first).max(lo);
                let b = (i64::from(f.end) + first).min(hi);
                (b - a).max(0) as f64 / f64::from(f.headway)
            })
            .sum()
    } else if (lo..hi).contains(&first) {
        1.0
    } else {
        0.0
    }
}

/// The parameters of the strategies.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Model {
    /// The expected wait for the first vehicle of lines of combined
    /// frequency `F` is `wait_factor / F`.
    pub(crate) wait_factor: f64,
    /// Seconds added to every boarding ([`BOARD_SECONDS`]).
    pub(crate) board: f64,
    /// Most vehicles boarded.
    pub(crate) max_rides: usize,
    /// No expected time above it is of use, seconds.
    pub(crate) limit: f64,
}

/// An entry of the queue: a state at its expected time, or the boarding
/// of a line at a stop at the expected time from its departure plus the
/// seconds of boarding. Least time first; of equal times, states before
/// boardings and then by number.
#[derive(Clone, Copy, PartialEq)]
struct Item {
    key: f64,
    boarding: bool,
    id: u32,
}

impl Eq for Item {}

impl Ord for Item {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .key
            .total_cmp(&self.key)
            .then_with(|| other.boarding.cmp(&self.boarding))
            .then_with(|| other.id.cmp(&self.id))
    }
}

impl PartialOrd for Item {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// What became of a pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Outcome {
    Unassigned,
    Direct,
    /// Expected seconds in all, waiting and on the streets, and expected
    /// number of rides.
    Assigned {
        time: f64,
        wait: f64,
        walk: f64,
        rides: f64,
    },
}

/// What one destination loads, in the order the load pass met it.
#[derive(Default)]
pub(crate) struct DestLoad {
    /// `(segment, passengers on board, passengers staying on at its end)`.
    pub(crate) segments: Vec<(u32, f64, f64)>,
    /// `(segment boarded at its first stop, passengers, first ride)`.
    pub(crate) boardings: Vec<(u32, f64, bool)>,
    /// `(segment left at its last stop, passengers)`.
    pub(crate) alightings: Vec<(u32, f64)>,
}

/// The search of one destination and its buffers, reused from one
/// destination to the next.
///
/// The states of a layer `L` (rides still allowed after the one of the
/// layer) are numbered: a segment `X`, then `A` and `B` of each stop.
#[derive(Default)]
pub(crate) struct Search {
    layers: usize,
    per_layer: usize,
    n_segments: usize,
    n_stops: usize,
    label: Vec<f64>,
    wait: Vec<f64>,
    walk: Vec<f64>,
    rides: Vec<f64>,
    /// Of `X`: 1 when staying on at the end of the segment is better than
    /// alighting. Of `A`: the stop boarded next, or `NONE` for the egress.
    pred: Vec<u32>,
    done: Vec<bool>,
    volume: Vec<f64>,
    /// Per `B` (layer, stop): the frequencies of its attractive lines
    /// added up, their sums weighted by frequency of expected time, wait,
    /// walk and rides, and the last of its attractive boardings.
    freq: Vec<f64>,
    sums: Vec<[f64; 4]>,
    head: Vec<u32>,
    /// `(segment, previous boarding of the same B)`.
    boardings: Vec<(u32, u32)>,
    /// The states in the order their times became final.
    order: Vec<u32>,
    touched: Vec<u32>,
    heap: BinaryHeap<Item>,
}

impl Search {
    fn x(&self, layer: usize, seg: usize) -> usize {
        layer * self.per_layer + seg
    }

    fn a(&self, layer: usize, stop: usize) -> usize {
        layer * self.per_layer + self.n_segments + stop
    }

    fn b(&self, layer: usize, stop: usize) -> usize {
        layer * self.per_layer + self.n_segments + self.n_stops + stop
    }

    fn reset(&mut self, lines: &Lines, layers: usize) {
        let (n_segments, n_stops) = (lines.n_segments(), lines.n_stops);
        let per_layer = n_segments + 2 * n_stops;
        if self.layers != layers || self.per_layer != per_layer || self.n_stops != n_stops {
            let n = layers * per_layer;
            *self = Search {
                layers,
                per_layer,
                n_segments,
                n_stops,
                label: vec![f64::INFINITY; n],
                wait: vec![0.0; n],
                walk: vec![0.0; n],
                rides: vec![0.0; n],
                pred: vec![NONE; n],
                done: vec![false; n],
                volume: vec![0.0; n],
                freq: vec![0.0; layers * n_stops],
                sums: vec![[0.0; 4]; layers * n_stops],
                head: vec![NONE; layers * n_stops],
                ..Search::default()
            };
            return;
        }
        let first_b = n_segments + n_stops;
        for &node in &self.touched {
            let node = node as usize;
            self.label[node] = f64::INFINITY;
            self.done[node] = false;
            self.volume[node] = 0.0;
            let (layer, local) = (node / per_layer, node % per_layer);
            if local >= first_b {
                let b = layer * n_stops + (local - first_b);
                self.freq[b] = 0.0;
                self.sums[b] = [0.0; 4];
                self.head[b] = NONE;
            }
        }
        self.touched.clear();
        self.boardings.clear();
        self.order.clear();
        self.heap.clear();
    }

    /// A better time for a state that chooses one way on.
    #[allow(clippy::too_many_arguments)]
    fn relax(
        &mut self,
        node: usize,
        label: f64,
        wait: f64,
        walk: f64,
        rides: f64,
        pred: u32,
        limit: f64,
    ) {
        if label < self.label[node] && label <= limit {
            if self.label[node] == f64::INFINITY {
                self.touched.push(node as u32);
            }
            self.label[node] = label;
            self.wait[node] = wait;
            self.walk[node] = walk;
            self.rides[node] = rides;
            self.pred[node] = pred;
            self.heap.push(Item {
                key: label,
                boarding: false,
                id: node as u32,
            });
        }
    }

    /// The strategy of least expected time to a destination that the
    /// stops of `egress` reach in `(stop, seconds)`: afterwards every
    /// state within the limit has its expected time.
    ///
    /// The ways on of all states are taken in order of expected time from
    /// their far end, so that each stop meets its lines from the best on:
    /// a line is attractive at a stop exactly when its time from its
    /// departure, boarding included, is below the expected time of the
    /// stop with the lines before it.
    pub(crate) fn run(&mut self, lines: &Lines, m: &Model, egress: &[(u32, f64)]) {
        self.reset(lines, m.max_rides);
        let layers = self.layers;
        for &(stop, seconds) in egress {
            for layer in 0..layers {
                let a = self.a(layer, stop as usize);
                self.relax(a, seconds, 0.0, seconds, 0.0, NONE, m.limit);
            }
        }
        let first_a = self.n_segments;
        let first_b = self.n_segments + self.n_stops;
        while let Some(item) = self.heap.pop() {
            if item.key > m.limit {
                break;
            }
            let node = item.id as usize;
            let (layer, local) = (node / self.per_layer, node % self.per_layer);
            if item.boarding {
                // the line of segment `local` at the stop it starts at
                let stop = lines.from[local] as usize;
                let b = self.b(layer, stop);
                if self.done[b] || item.key >= self.label[b] {
                    continue;
                }
                let slot = layer * self.n_stops + stop;
                let f = lines.freq[local];
                self.freq[slot] += f;
                let sums = &mut self.sums[slot];
                sums[0] += f * self.label[node];
                sums[1] += f * self.wait[node];
                sums[2] += f * self.walk[node];
                sums[3] += f * self.rides[node];
                let total = self.freq[slot];
                let waiting = m.wait_factor / total + m.board;
                if self.label[b] == f64::INFINITY {
                    self.touched.push(b as u32);
                }
                self.label[b] = waiting + sums[0] / total;
                self.wait[b] = waiting + sums[1] / total;
                self.walk[b] = sums[2] / total;
                self.rides[b] = 1.0 + sums[3] / total;
                self.boardings.push((local as u32, self.head[slot]));
                self.head[slot] = self.boardings.len() as u32 - 1;
                self.heap.push(Item {
                    key: self.label[b],
                    boarding: false,
                    id: b as u32,
                });
                continue;
            }
            if self.done[node] || item.key > self.label[node] {
                continue;
            }
            self.done[node] = true;
            self.order.push(node as u32);
            let (u, wait, walk, rides) = (
                self.label[node],
                self.wait[node],
                self.walk[node],
                self.rides[node],
            );
            if local < first_a {
                // on board segment `local`: those on the segment before
                // may stay on, and the line may be boarded here
                let flags = lines.flags[local];
                if flags & HAS_PREV != 0 {
                    let before = self.x(layer, local - 1);
                    let t = u + lines.dwell[local] + lines.ride[local - 1];
                    self.relax(before, t, wait, walk, rides, 1, m.limit);
                }
                if flags & PICKUP != 0 && u + m.board <= m.limit {
                    self.heap.push(Item {
                        key: u + m.board,
                        boarding: true,
                        id: node as u32,
                    });
                }
            } else if local < first_b {
                // alighted at a stop: from the segments that end there
                let stop = local - first_a;
                let (lo, hi) = (lines.arrive_at[stop], lines.arrive_at[stop + 1]);
                for k in lo..hi {
                    let seg = lines.arrive[k as usize] as usize;
                    let x = self.x(layer, seg);
                    self.relax(x, u + lines.ride[seg], wait, walk, rides, 0, m.limit);
                }
            } else if layer + 1 < layers {
                // boarding at a stop: after a ride that leaves one more
                // ride, at the stop itself or after a walk to it
                let stop = local - first_b;
                let a = self.a(layer + 1, stop);
                self.relax(a, u, wait, walk, rides, stop as u32, m.limit);
                let (lo, hi) = (lines.walk_at[stop], lines.walk_at[stop + 1]);
                for k in lo..hi {
                    let (from, seconds) = lines.walk[k as usize];
                    let a = self.a(layer + 1, from as usize);
                    self.relax(
                        a,
                        u + seconds,
                        wait,
                        walk + seconds,
                        rides,
                        stop as u32,
                        m.limit,
                    );
                }
            }
        }
    }

    /// The expected seconds of a traveller who has to board at `stop`
    /// with all the rides allowed: in all, waiting, on the streets, and
    /// the expected number of rides. `None` when no strategy from the
    /// stop is within the limit.
    pub(crate) fn boarding(&self, stop: usize) -> Option<[f64; 4]> {
        let b = self.b(self.layers - 1, stop);
        self.done[b].then(|| [self.label[b], self.wait[b], self.walk[b], self.rides[b]])
    }

    /// Passengers who start their trip by boarding at `stop`.
    pub(crate) fn inject(&mut self, stop: usize, passengers: f64) {
        let b = self.b(self.layers - 1, stop);
        self.volume[b] += passengers;
    }

    /// The passengers injected, loaded on the strategy: the states from
    /// the farthest from the destination to the nearest, each handing its
    /// passengers on.
    pub(crate) fn load(&mut self, lines: &Lines, out: &mut DestLoad) {
        let first_a = self.n_segments;
        let first_b = self.n_segments + self.n_stops;
        for at in (0..self.order.len()).rev() {
            let node = self.order[at] as usize;
            let v = self.volume[node];
            if v <= 0.0 {
                continue;
            }
            let (layer, local) = (node / self.per_layer, node % self.per_layer);
            if local < first_a {
                if self.pred[node] == 1 {
                    out.segments.push((local as u32, v, v));
                    let next = self.x(layer, local + 1);
                    self.volume[next] += v;
                } else {
                    out.segments.push((local as u32, v, 0.0));
                    out.alightings.push((local as u32, v));
                    let a = self.a(layer, lines.to[local] as usize);
                    self.volume[a] += v;
                }
            } else if local < first_b {
                let next = self.pred[node];
                if next != NONE {
                    let b = self.b(layer - 1, next as usize);
                    self.volume[b] += v;
                }
            } else {
                let slot = layer * self.n_stops + (local - first_b);
                let total = self.freq[slot];
                let first = layer + 1 == self.layers;
                let mut k = self.head[slot];
                while k != NONE {
                    let (seg, before) = self.boardings[k as usize];
                    let share = v * (lines.freq[seg as usize] / total);
                    out.boardings.push((seg, share, first));
                    let x = self.x(layer, seg as usize);
                    self.volume[x] += share;
                    k = before;
                }
            }
        }
    }
}

/// The walks between stops of the search by timetable, `(from, to,
/// seconds)`.
fn transfer_walks(data: &TransitData, walk_mms: i32, max_walk_min: i32) -> Vec<(u32, u32, f64)> {
    let max_mm = walk_mms.saturating_mul(max_walk_min * 60);
    let mut walks = Vec::new();
    for (from, list) in data.transfers.iter().enumerate() {
        for &(to, mm) in list {
            if mm < max_mm && to as usize != from {
                walks.push((from as u32, to, f64::from(mm / walk_mms)));
            }
        }
    }
    walks
}

/// The streets of one origin: the stops it reaches and the direct
/// seconds to each of its destinations with demand.
struct OriginStreets {
    access: Vec<(u32, i32)>,
    direct: Vec<i32>,
}

/// One destination, worked out: what it loads and what became of its
/// pairs, `(demand row, outcome)`.
pub(super) struct DestResult {
    pub(super) load: DestLoad,
    pub(super) pairs: Vec<(u32, Outcome)>,
}

/// The checks of the method frequency_share, and its search parameters.
pub(super) fn strategy_params(p: &AssignParams) -> Result<TransitParams, RouteError> {
    let bad = |msg: String| Err(RouteError::Invalid(msg));
    if !(p.wait_factor.is_finite() && p.wait_factor > 0.0) {
        return bad(format!(
            "wait_factor must be a positive number, got {}",
            p.wait_factor
        ));
    }
    if p.max_rides > MAX_RIDES {
        return bad(format!(
            "with the method frequency_share, max_rides must be at most {MAX_RIDES}, got {}",
            p.max_rides
        ));
    }
    let tp = p.transit();
    tp.validate()?;
    Ok(tp)
}

/// The work of [`crate::assign_demand`] with
/// [`AssignMethod::FrequencyShare`](super::AssignMethod::FrequencyShare).
pub(super) fn assign(
    net: &StreetNetwork,
    layer: &TransitLayer,
    data: &TransitData,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
) -> Result<DemandAssignment, RouteError> {
    let tp = strategy_params(p)?;
    let setup = super::capacity::Setup::new(layer, p, &tp)?;
    let plan = Plan::new(origins.len(), destinations.len(), demand)?;
    let mut totals = Totals::for_call(layer, demand.len(), p, setup);
    let mut outcomes = vec![Outcome::Unassigned; demand.len()];
    let all = 0..plan.dests.len();
    run(
        net,
        layer,
        data,
        origins,
        destinations,
        demand,
        p,
        &tp,
        &plan,
        all,
        |lines, r| {
            add(&mut totals, lines, &r.load);
            for (row, outcome) in r.pairs {
                outcomes[row as usize] = outcome;
            }
            Ok(())
        },
    )?;
    totals.outcomes = Some(outcomes);
    Ok(totals.tables(net, layer, demand, tp.time_window as usize))
}

/// The destinations `range` of the plan worked out, each handed to `sink`
/// in their order with the lines of the window.
#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    net: &StreetNetwork,
    layer: &TransitLayer,
    data: &TransitData,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
    tp: &TransitParams,
    plan: &Plan,
    range: std::ops::Range<usize>,
    mut sink: impl FnMut(&Lines, DestResult) -> Result<(), RouteError>,
) -> Result<(), RouteError> {
    // the destinations of the range, from `first`
    let first = range.start;
    let dest_points: Vec<(f64, f64)> = plan.dests[range.clone()]
        .iter()
        .map(|&d| destinations[d as usize])
        .collect();
    let ctx = Context::with_expected_waits(net, layer, data, &dest_points, tp)?;
    let cancel = &p.cancel;
    let active = layer.active_services(tp.date, weekday(tp.date));
    let walks = transfer_walks(data, ctx.walk_mms(), tp.max_walk_time);
    let lines = Lines::of_window(
        layer,
        &active,
        &tp.transit_modes,
        tp.departure_time,
        tp.time_window * 60,
        &walks,
    );
    drop(walks);
    let model = Model {
        wait_factor: p.wait_factor,
        board: BOARD_SECONDS,
        max_rides: p.max_rides,
        limit: f64::from(tp.max_trip_duration) * 60.0,
    };

    // the origins with demand to a destination of the range
    let in_range = |d: u32| range.contains(&(d as usize));
    let needed: Vec<usize> = (0..plan.origins.len())
        .filter(|&k| plan.wanted[k].iter().any(|&(d, _)| in_range(d)))
        .collect();

    // the streets of each of them
    let n_needed = needed.len();
    let threads = worker_threads(p.n_threads, n_needed);
    let next = AtomicUsize::new(0);
    let done: Vec<Vec<(usize, Option<OriginStreets>)>> = crate::sys::scoped(0..threads, |_| {
        let mut done = Vec::new();
        let mut sc = OriginScratch::default();
        while !cancel.is_cancelled() {
            let i = next.fetch_add(1, AtomicOrdering::Relaxed);
            if i >= n_needed {
                break;
            }
            let k = needed[i];
            let (lat, lon) = origins[plan.origins[k] as usize];
            let mut access = Vec::new();
            let streets = ctx
                .origin_access(lat, lon, &mut sc, &mut access)
                .map(|direct| {
                    plan.wanted[k]
                        .iter()
                        .map(|&(d, _)| {
                            if in_range(d) {
                                direct[d as usize - first]
                            } else {
                                UNREACHED
                            }
                        })
                        .collect()
                })
                .map(|direct| OriginStreets { access, direct });
            done.push((k, streets));
        }
        done
    });
    cancel.check()?;
    let mut streets: Vec<Option<OriginStreets>> = (0..plan.origins.len()).map(|_| None).collect();
    for (k, s) in done.into_iter().flatten() {
        streets[k] = s;
    }

    // the pairs by destination of the range: `(origin of the plan, its
    // entry, row)`, by origin
    let mut by_dest: Vec<Vec<(u32, u32, u32)>> = vec![Vec::new(); range.len()];
    for (k, list) in plan.wanted.iter().enumerate() {
        for (e, &(d, row)) in list.iter().enumerate() {
            if in_range(d) {
                by_dest[d as usize - first].push((k as u32, e as u32, row));
            }
        }
    }

    let one = |j: usize, search: &mut Search| -> DestResult {
        let mut out = DestResult {
            load: DestLoad::default(),
            pairs: Vec::with_capacity(by_dest[j].len()),
        };
        let egress: Vec<(u32, f64)> = ctx
            .egress(j)
            .iter()
            .map(|&(s, t)| (s, f64::from(t)))
            .collect();
        search.run(&lines, &model, &egress);
        for &(k, e, row) in &by_dest[j] {
            let Some(st) = &streets[k as usize] else {
                out.pairs.push((row, Outcome::Unassigned));
                continue;
            };
            // the stop of the least expected time, the first of equals
            let mut best: Option<(f64, u32, f64)> = None;
            for &(stop, seconds) in &st.access {
                if let Some([t, ..]) = search.boarding(stop as usize) {
                    let t = t + f64::from(seconds);
                    if best.map_or(true, |(b, ..)| t < b) {
                        best = Some((t, stop, f64::from(seconds)));
                    }
                }
            }
            let direct = st.direct[e as usize];
            let walks = direct != UNREACHED && f64::from(direct) <= model.limit;
            let outcome = match best {
                Some((t, stop, access))
                    if t <= model.limit && !(walks && f64::from(direct) <= t) =>
                {
                    let [_, wait, walk, rides] = search
                        .boarding(stop as usize)
                        .expect("a stop with a strategy");
                    search.inject(stop as usize, demand[row as usize].2);
                    Outcome::Assigned {
                        time: t,
                        wait,
                        walk: walk + access,
                        rides,
                    }
                }
                _ if walks => Outcome::Direct,
                _ => Outcome::Unassigned,
            };
            out.pairs.push((row, outcome));
        }
        search.load(&lines, &mut out.load);
        out
    };

    // The destinations are worked out a block at a time, by all the
    // workers, and each block is handed on in the order of its
    // destinations.
    let n = range.len();
    let threads = worker_threads(p.n_threads, n);
    let mut searches: Vec<Search> = (0..threads).map(|_| Search::default()).collect();
    let block = (threads * 16).max(16);
    let mut start = 0;
    while start < n {
        let end = (start + block).min(n);
        let next = AtomicUsize::new(start);
        let done: Vec<Vec<(usize, DestResult)>> =
            crate::sys::scoped(searches.iter_mut(), |search| {
                let mut done = Vec::new();
                while !cancel.is_cancelled() {
                    let j = next.fetch_add(1, AtomicOrdering::Relaxed);
                    if j >= end {
                        break;
                    }
                    done.push((j, one(j, search)));
                }
                done
            });
        cancel.check()?;
        let mut results: Vec<Option<DestResult>> = (start..end).map(|_| None).collect();
        for (j, r) in done.into_iter().flatten() {
            results[j - start] = Some(r);
        }
        for r in results {
            sink(
                &lines,
                r.expect("every destination of the block is worked out"),
            )?;
        }
        start = end;
    }
    cancel.check()
}

/// The load of one destination added to the sums.
fn add(totals: &mut Totals, lines: &Lines, load: &DestLoad) {
    debug_assert_eq!(lines.n_segments(), totals.load.len());
    for &(seg, v, staying) in &load.segments {
        let seg = seg as usize;
        totals.load[seg] += v;
        // on board from the departure to the arrival and, for those who
        // stay on, until the next departure
        let next_dwell = if staying > 0.0 {
            lines.dwell[seg + 1]
        } else {
            0.0
        };
        totals.pattern_seconds[lines.line[seg] as usize] +=
            v * lines.ride[seg] + staying * next_dwell;
    }
    for &(seg, v, first) in &load.boardings {
        let stop = lines.from[seg as usize] as usize;
        totals.boardings[stop] += v;
        if first {
            totals.first_boardings[stop] += v;
        } else {
            totals.transfers_in[stop] += v;
        }
        totals.pattern_boardings[lines.line[seg as usize] as usize] += v;
    }
    for &(seg, v) in &load.alightings {
        totals.alightings[lines.to[seg as usize] as usize] += v;
    }
}

/// What one destination adds to the sums, read off the lines: what
/// [`add`] adds, in its order, for the sums to be added elsewhere
/// ([`apply`]) to the same bits.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Ops {
    /// `(segment, pattern, passengers, passenger-seconds)`.
    pub(super) segments: Vec<(u32, u32, f64, f64)>,
    /// `(stop, pattern, passengers, first ride)`.
    pub(super) boardings: Vec<(u32, u32, f64, bool)>,
    /// `(stop, passengers)`.
    pub(super) alightings: Vec<(u32, f64)>,
}

/// The [`Ops`] of the load of one destination.
pub(super) fn ops(lines: &Lines, load: &DestLoad) -> Ops {
    let mut out = Ops::default();
    for &(seg, v, staying) in &load.segments {
        let s = seg as usize;
        let next_dwell = if staying > 0.0 {
            lines.dwell[s + 1]
        } else {
            0.0
        };
        out.segments.push((
            seg,
            lines.line[s],
            v,
            v * lines.ride[s] + staying * next_dwell,
        ));
    }
    for &(seg, v, first) in &load.boardings {
        let s = seg as usize;
        out.boardings.push((lines.from[s], lines.line[s], v, first));
    }
    for &(seg, v) in &load.alightings {
        out.alightings.push((lines.to[seg as usize], v));
    }
    out
}

/// [`Ops`] added to the sums, as [`add`] adds the load they were read
/// from.
pub(super) fn apply(totals: &mut Totals, ops: &Ops) -> Result<(), String> {
    let bad = || "a part of an assignment that does not fit the network".to_string();
    for &(seg, pattern, v, seconds) in &ops.segments {
        *totals.load.get_mut(seg as usize).ok_or_else(bad)? += v;
        *totals
            .pattern_seconds
            .get_mut(pattern as usize)
            .ok_or_else(bad)? += seconds;
    }
    for &(stop, pattern, v, first) in &ops.boardings {
        let stop = stop as usize;
        *totals.boardings.get_mut(stop).ok_or_else(bad)? += v;
        if first {
            totals.first_boardings[stop] += v;
        } else {
            totals.transfers_in[stop] += v;
        }
        *totals
            .pattern_boardings
            .get_mut(pattern as usize)
            .ok_or_else(bad)? += v;
    }
    for &(stop, v) in &ops.alightings {
        *totals.alightings.get_mut(stop as usize).ok_or_else(bad)? += v;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
