//! Per-departure travel times with the routes ridden:
//! `expanded_travel_time_matrix()` and `arrival_travel_time_matrix()` with
//! public transport in `mode` (the modes, access and egress of
//! [`TransitParams`]). A record without public transport has the access
//! mode as its routes (`[WALK]`, `[BICYCLE]`, `[CAR]`: Java's
//! `directModes.toString()`).
//!
//! Both are one R5 regional task per origin with `includePathResults`:
//! the RAPTOR search keeps a path to every stop at every iteration
//! (`FastRaptorWorker.retainPaths`), propagation keeps the path and egress
//! behind each destination's best time per iteration
//! (`PerTargetPropagater.propagateTransit`), and `TravelTimeReducer
//! .recordPathsForTarget` turns them into one record per iteration. The
//! ported `TravelTimeMatrixComputer` (see LICENSE-THIRD-PARTY; the offsets
//! below are those of its bytecode)
//! then breaks each record down into minutes (`extractPathResults`), sorts
//! the records of each departure minute (`PATH_ORDER`) and numbers them as
//! draws (`populateTravelTimesBreakdown`), or for arrival keeps the latest
//! departure that arrives in time (`filterLatestBeforeArrivalTime`). The R
//! wrappers finally blank out rows whose `total_time` exceeds
//! `max_trip_duration`.

use super::egress::{mode_egress_tables, Targets};
use super::matrix::{
    civil_from_days, days_from_civil, egress_seconds, validate_date, weekday, Access, TransitData,
    TransitParams,
};
use super::raptor::{self, Filtered, Leg, PathArena, RaptorRequest, NO_PATH, UNREACHED};
use super::walk;
use super::TransitLayer;
use crate::jcompat::TroveIntKeys;
use crate::street::link::{link_points, Split};
use crate::street::router::{worker_threads, Mode, Search};
use crate::street::StreetNetwork;
use crate::{CancelToken, RouteError};
use std::cmp::Ordering;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::Arc;

/// R5 refuses path results for more destinations than this
/// (`PathResult.MAX_PATH_DESTINATIONS`).
pub const MAX_PATH_DESTINATIONS: usize = 5_000;

/// Bound on `iterations x stops` kept per origin (4 bytes each), so that a
/// huge `time_window` or `draws_per_minute` errors out instead of
/// exhausting memory.
const MAX_ITERATION_STOPS: u64 = 1 << 28;

/// One trip, every time in minutes with one decimal.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Breakdown {
    /// Walking from the origin to the first stop (or the whole walk of a
    /// walk-only trip).
    pub access_time: f64,
    /// Waiting at stops, the first boarding included.
    pub wait_time: f64,
    /// In vehicles.
    pub ride_time: f64,
    /// Walking between stops.
    pub transfer_time: f64,
    /// Walking from the last stop to the destination.
    pub egress_time: f64,
    /// Route ids joined by `|`, or `[WALK]` for a walk-only trip.
    pub routes: String,
    /// Vehicles boarded.
    pub n_rides: u32,
    /// Total travel time: the sum of the five times
    /// above rounded to one decimal (when that sum is 0, the trip's own
    /// total, rounded).
    pub total_time: f64,
}

/// One row of an expanded or arrival matrix (the origin is the row's place
/// in [`ExpandedMatrix`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ExpandedRow {
    /// Destination index.
    pub to: u32,
    /// Departure, seconds after midnight of the service day (can exceed
    /// 24 h for an arrival search crossing midnight).
    pub departure: i32,
    /// 1-based rank of the trip among the departure minute's draws.
    pub draw: u32,
    /// `None` when there is no trip within `max_trip_duration`.
    pub trip: Option<Breakdown>,
}

/// The rows of an expanded or arrival matrix, origin by origin, each
/// origin's rows in a fixed order (see [`expanded_travel_time_matrix`](crate::expanded_travel_time_matrix) and
/// [`arrival_travel_time_matrix`](crate::arrival_travel_time_matrix)).
#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedMatrix(Vec<Vec<ExpandedRow>>);

impl ExpandedMatrix {
    /// Number of origins.
    pub fn n_origins(&self) -> usize {
        self.0.len()
    }

    /// Number of rows, all origins together.
    pub fn n_rows(&self) -> usize {
        self.0.iter().map(Vec::len).sum()
    }

    /// The rows of origin `origin` (an index in the order the origins were
    /// given). Panics when `origin` is out of range.
    pub fn origin(&self, origin: usize) -> &[ExpandedRow] {
        &self.0[origin]
    }

    /// Each origin's rows, in origin order.
    pub fn origins(&self) -> impl ExactSizeIterator<Item = &[ExpandedRow]> + '_ {
        self.0.iter().map(Vec::as_slice)
    }

    /// Each origin's rows, in origin order, without copying.
    pub fn into_vec(self) -> Vec<Vec<ExpandedRow>> {
        self.0
    }
}

/// `Math.round(double)` for the values met here: the nearest integer,
/// ties towards positive infinity.
fn java_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// `PathBreakdown.roundTo1Place`: `Math.round(x * 10) / 10.0`.
fn round1(x: f64) -> f64 {
    java_round(x * 10.0) / 10.0
}

/// `(double)((float) seconds / 60f)`, the minutes conversion of
/// `extractPathResults` (offs 213-218 and alike).
fn minutes_f32(seconds: i32) -> f64 {
    f64::from(seconds as f32 / 60.0f32)
}

/// The minutes the matrices report for a time in seconds, one decimal.
#[cfg(test)]
pub(crate) fn reported_minutes(seconds: i32) -> f64 {
    round1(minutes_f32(seconds))
}

/// The ported `TravelTimeMatrixComputer$PathBreakdown` with its raw
/// (unrounded) minute fields.
#[derive(Debug, Clone)]
struct PathBreakdown {
    access: f64,
    wait: f64,
    ride: f64,
    transfer: f64,
    egress: f64,
    total: f64,
    /// Shared between the records of one path.
    routes: Arc<str>,
    n_rides: u32,
}

impl PathBreakdown {
    /// A walk-only record: every component 0, `routes = directModes`
    /// (`walk_routes` holds `[WALK]`).
    fn walk(walk_routes: &Arc<str>, total: f64) -> Self {
        PathBreakdown {
            access: 0.0,
            wait: 0.0,
            ride: 0.0,
            transfer: 0.0,
            egress: 0.0,
            total,
            routes: walk_routes.clone(),
            n_rides: 0,
        }
    }

    /// `PathBreakdown.unreachable()`: total `Integer.MAX_VALUE` minutes.
    fn unreachable(walk_routes: &Arc<str>) -> Self {
        Self::walk(walk_routes, f64::from(i32::MAX))
    }

    /// The `total_time` of the row of the result: the rounded sum of the
    /// rounded components when positive (`getCombinedTravelTime`), else
    /// the rounded total.
    fn reported_total(&self) -> f64 {
        let combined = round1(
            round1(self.access)
                + round1(self.wait)
                + round1(self.ride)
                + round1(self.transfer)
                + round1(self.egress),
        );
        if combined > 0.0 {
            combined
        } else {
            round1(self.total)
        }
    }

    /// The row of the result (`addPathToDataframe`): `total_time` is the
    /// rounded sum of the rounded components when positive
    /// (`getCombinedTravelTime`), else the rounded total; the caller then
    /// sets the row to `None` when `total_time > max_trip_duration`.
    fn report(&self, max_trip_min: i32) -> Option<Breakdown> {
        let (a, w, r, t, e) = (
            round1(self.access),
            round1(self.wait),
            round1(self.ride),
            round1(self.transfer),
            round1(self.egress),
        );
        let total = self.reported_total();
        (total <= f64::from(max_trip_min)).then(|| Breakdown {
            access_time: a,
            wait_time: w,
            ride_time: r,
            transfer_time: t,
            egress_time: e,
            routes: self.routes.to_string(),
            n_rides: self.n_rides,
            total_time: total,
        })
    }
}

/// `PATH_ORDER`: total time, routes (Java `String.compareTo`, UTF-16 code
/// units), then access, wait, ride, transfer and egress (`Double.compare`).
fn path_order(a: &PathBreakdown, b: &PathBreakdown) -> Ordering {
    a.total
        .total_cmp(&b.total)
        .then_with(|| a.routes.encode_utf16().cmp(b.routes.encode_utf16()))
        .then_with(|| a.access.total_cmp(&b.access))
        .then_with(|| a.wait.total_cmp(&b.wait))
        .then_with(|| a.ride.total_cmp(&b.ride))
        .then_with(|| a.transfer.total_cmp(&b.transfer))
        .then_with(|| a.egress.total_cmp(&b.egress))
}

/// The records of one destination: transit records per departure minute
/// (sorted by `PATH_ORDER`) and walk-only records (`DIRECT_KEY = -1`).
struct DestinationPaths {
    /// Indexed by minute of the window (0 = first departure); a minute's
    /// list is filled when [`Records::minute`] first asks for it.
    by_minute: Vec<Vec<PathBreakdown>>,
    /// Whether `by_minute[k]` has been filled.
    built: Vec<bool>,
    walk: Vec<PathBreakdown>,
    /// An empty route list, for records whose routes are not read.
    no_routes: Arc<str>,
}

impl Default for DestinationPaths {
    fn default() -> Self {
        DestinationPaths {
            by_minute: Vec::new(),
            built: Vec::new(),
            walk: Vec::new(),
            no_routes: "".into(),
        }
    }
}

/// What the transit records of a destination are built from: the best
/// path and egress behind each iteration's time after propagation.
struct TransitSource<'a> {
    layer: &'a TransitLayer,
    paths: &'a PathArena,
    best: &'a [i32],
    best_path: &'a [u32],
    best_egress: &'a [i32],
    access_time: &'a [i32],
    /// The route list of each path, built once per path and origin.
    routes: &'a mut [Option<Arc<str>>],
    per_minute: usize,
    to_time: i32,
}

/// One destination's records as the callers of [`Context::origin_paths`]
/// read them: the walk-only records, sorted, and each minute's transit
/// records, built and sorted on first request. The arrival search usually
/// reads only the last minutes of its window, so the other minutes are
/// never built; the expanded matrix reads them all.
pub(crate) struct Records<'a> {
    dp: &'a mut DestinationPaths,
    src: Option<TransitSource<'a>>,
    /// Whether some iteration reached the destination by transit.
    has_transit: bool,
}

/// The trip of one departure minute of a search with one iteration per
/// minute, as [`Records::minute_trip`] gives it.
pub(crate) enum MinuteTrip<'a> {
    /// No trip within the limits: the expanded matrix has no row for the
    /// minute, or a row without a trip.
    None,
    /// The trip without public transport.
    Direct,
    /// A trip by public transport; the times in seconds.
    Transit {
        /// The path's index in the origin's arena: the same index is the
        /// same rides.
        path: u32,
        legs: &'a [Leg],
        access: i32,
        wait: i32,
        ride: i32,
        transfer: i32,
        egress: i32,
        total: i32,
    },
}

impl Records<'_> {
    /// The trip the expanded matrix reports for departure minute `k`
    /// (0 = first departure) when every minute has one iteration (a
    /// network of scheduled trips, or the search with expected waits): its
    /// transit record when the minute has one, else the walk-only record,
    /// and neither when the `total_time` reported is over
    /// `max_trip_min`.
    pub(crate) fn minute_trip(
        &self,
        k: usize,
        max_trip_min: i32,
    ) -> Result<MinuteTrip<'_>, String> {
        let limit = f64::from(max_trip_min);
        if let Some(s) = &self.src {
            debug_assert_eq!(s.per_minute, 1);
            // iterations run from the latest minute down
            let block = self.dp.built.len() - 1 - k;
            if let Some(&path_k) = s.best_path.get(block).filter(|&&p| p != NO_PATH) {
                let legs = s.paths.legs(path_k);
                let dep = s.to_time - 60 * (1 + block as i32);
                let [access, wait, ride, transfer] = transit_seconds(legs, dep, s.access_time)?;
                let (egress, total) = (s.best_egress[block], s.best[block]);
                let pb = PathBreakdown {
                    access: minutes_f32(access),
                    wait: minutes_f32(wait),
                    ride: minutes_f32(ride),
                    transfer: minutes_f32(transfer),
                    egress: minutes_f32(egress),
                    total: minutes_f32(total),
                    routes: self.dp.no_routes.clone(),
                    n_rides: legs.len() as u32,
                };
                return Ok(if pb.reported_total() <= limit {
                    MinuteTrip::Transit {
                        path: path_k,
                        legs,
                        access,
                        wait,
                        ride,
                        transfer,
                        egress,
                        total,
                    }
                } else {
                    MinuteTrip::None
                });
            }
        }
        Ok(match self.dp.walk.first() {
            Some(pb) if pb.reported_total() <= limit => MinuteTrip::Direct,
            _ => MinuteTrip::None,
        })
    }

    fn is_empty(&self) -> bool {
        self.dp.walk.is_empty() && !self.has_transit
    }

    fn walk(&self) -> &[PathBreakdown] {
        &self.dp.walk
    }

    /// The transit records of departure minute `k` (0 = first departure)
    /// in `PATH_ORDER`: one per iteration of that minute with a transit
    /// path, in iteration order before the (stable) sort, as
    /// `extractPathResults` adds them.
    fn minute(&mut self, k: usize) -> Result<&[PathBreakdown], String> {
        if !self.dp.built[k] {
            let list = &mut self.dp.by_minute[k];
            list.clear();
            if let Some(s) = &mut self.src {
                // iterations run from the latest minute down
                let block = self.dp.built.len() - 1 - k;
                let dep = s.to_time - 60 * (1 + block as i32);
                let end = ((block + 1) * s.per_minute).min(s.best_path.len());
                for i in block * s.per_minute..end {
                    let path_k = s.best_path[i];
                    if path_k == NO_PATH {
                        continue;
                    }
                    let path = s.paths.legs(path_k);
                    let routes = s.routes[path_k as usize]
                        .get_or_insert_with(|| route_list(s.layer, path))
                        .clone();
                    list.push(transit_breakdown(
                        path,
                        routes,
                        dep,
                        s.access_time,
                        s.best_egress[i],
                        s.best[i],
                    )?);
                }
                list.sort_by(path_order); // stable, as `List.sort`
            }
            self.dp.built[k] = true;
        }
        Ok(&self.dp.by_minute[k])
    }
}

/// What every origin shares.
pub(crate) struct Context<'a> {
    net: &'a StreetNetwork,
    /// The scenario's network, which the access and direct searches run on
    /// (`None`: they run on `net`).
    scen: Option<StreetNetwork>,
    layer: &'a TransitLayer,
    data: &'a TransitData,
    filtered: Filtered,
    p: &'a TransitParams,
    dest_splits: Vec<Option<Split>>,
    /// Per destination, `(stop, egress seconds)` in the iteration order of
    /// R5's per-point `TIntIntHashMap` (`EgressCostTable
    /// .destructivelyTransposeForPropagationAsNeeded`): ties between stops
    /// are won by the first one met. Stops at or beyond the egress limit
    /// are left out.
    egress: Vec<Vec<(u32, i32)>>,
    /// Stops within egress reach of some destination.
    retain: Vec<bool>,
    walk_mms: i32,
    /// The access and direct street search.
    access: Access,
    /// `[WALK]` (`[BICYCLE]`, `[CAR]`), the routes of a record without
    /// public transport: Java's `directModes.toString()`.
    walk_routes: Arc<str>,
    /// The draws per minute (`populateExpandedResults` offs 13-46):
    /// `numberOfMonteCarloDraws / timeWindowSize` with frequencies, else 1.
    draws_per_minute: usize,
    /// Frequency-based vehicles are boarded at their expected times, one
    /// iteration per minute, instead of at random offsets
    /// ([`Context::with_expected_waits`]).
    expected: bool,
}

impl<'a> Context<'a> {
    fn new(
        net: &'a StreetNetwork,
        layer: &'a TransitLayer,
        data: &'a TransitData,
        destinations: &[(f64, f64)],
        p: &'a TransitParams,
    ) -> Result<Self, RouteError> {
        validate(layer, destinations.len(), p, false).map_err(RouteError::Invalid)?;
        Self::build(net, layer, data, destinations, p, false)
    }

    /// The context of a search without random draws
    /// (`raptor::route_expected_paths_into`): one iteration per departure
    /// minute on any network, whatever `p.draws_per_minute` and `p.seed`.
    /// The number of destinations is not limited (each origin asks only
    /// for those it wants, see [`Context::origin_paths`]).
    pub(crate) fn with_expected_waits(
        net: &'a StreetNetwork,
        layer: &'a TransitLayer,
        data: &'a TransitData,
        destinations: &[(f64, f64)],
        p: &'a TransitParams,
    ) -> Result<Self, RouteError> {
        validate(layer, destinations.len(), p, true).map_err(RouteError::Invalid)?;
        Self::build(net, layer, data, destinations, p, true)
    }

    fn build(
        net: &'a StreetNetwork,
        layer: &'a TransitLayer,
        data: &'a TransitData,
        destinations: &[(f64, f64)],
        p: &'a TransitParams,
        expected: bool,
    ) -> Result<Self, RouteError> {
        let active = layer.active_services(p.date, weekday(p.date));
        let filtered =
            Filtered::new(layer, &active, &p.transit_modes).map_err(RouteError::Invalid)?;
        let walk_speed = (p.walk_speed * 5.0 / 18.0) as f32;
        let walk_mms = (walk_speed * 1000.0f32) as i32;
        let link = |mode| {
            link_points(
                net,
                destinations.len(),
                |j| destinations[j],
                mode,
                p.n_threads,
                &p.cancel,
            )
            .ok_or(RouteError::Cancelled)
        };
        // the destinations by the egress mode (walking) and, for the
        // direct times, by the access mode
        let egress_splits = link(p.egress_mode)?;
        let egress = if p.egress_mode == Mode::Walk {
            walk::egress_tables(
                layer,
                &data.trees,
                net,
                destinations,
                &egress_splits,
                p.n_threads,
                &p.cancel,
            )
        } else {
            mode_egress_tables(
                net,
                layer,
                p.egress_mode,
                Targets::Points(destinations),
                &egress_splits,
                p.n_threads,
                &p.cancel,
            )
        }
        .ok_or(RouteError::Cancelled)?;
        let dest_splits = if p.mode == p.egress_mode {
            egress_splits
        } else {
            link(p.mode)?
        };
        let scen =
            crate::street::scenario::scenario_network(net, &p.scenario, p.mode == Mode::Car)?;
        let access = Access::new(scen.as_ref().unwrap_or(net), p);
        let seconds = egress_seconds(p);
        let mut retain = vec![false; layer.stop_ids.len()];
        let egress = egress
            .into_iter()
            .map(|table| {
                // `table` is in increasing stop order, the order R5 puts the
                // stops into the map; the stops beyond the egress limit are
                // skipped afterwards, in propagation.
                let mut keys = TroveIntKeys::new();
                for &(s, _) in &table {
                    keys.insert(s as i32);
                    retain[s as usize] = true;
                }
                keys.iteration_order()
                    .filter_map(|s| {
                        let i = table
                            .binary_search_by_key(&(s as u32), |&(t, _)| t)
                            .expect("stop in egress table");
                        let (stop, cost) = table[i];
                        Some((stop, seconds(cost)?))
                    })
                    .collect()
            })
            .collect();
        let draws_per_minute = if layer.has_frequencies && !expected {
            ((p.time_window * p.draws_per_minute) / p.time_window) as usize
        } else {
            1
        };
        Ok(Context {
            net,
            scen,
            layer,
            data,
            filtered,
            p,
            dest_splits,
            egress,
            retain,
            walk_mms,
            walk_routes: format!("[{}]", access.mode().r5_name()).into(),
            access,
            draws_per_minute,
            expected,
        })
    }

    /// The street search of [`Context::origin_paths`] alone: `access`
    /// receives `(stop, seconds)` of the stops the origin reaches, in stop
    /// order, and the direct seconds to every destination are returned
    /// (`UNREACHED` where there is no trip); `None` when the origin is
    /// not linked to the streets.
    pub(crate) fn origin_access<'s>(
        &self,
        lat: f64,
        lon: f64,
        sc: &'s mut OriginScratch,
        access: &mut Vec<(u32, i32)>,
    ) -> Option<&'s [i32]> {
        self.access
            .search(
                self.scen.as_ref().unwrap_or(self.net),
                self.layer,
                (lat, lon),
                &self.dest_splits,
                &mut sc.split,
                &mut sc.search,
                &mut sc.direct,
                access,
            )
            .then_some(&sc.direct[..])
    }

    /// `(stop, seconds)` of the stops within egress reach of destination
    /// `j`.
    pub(crate) fn egress(&self, j: usize) -> &[(u32, i32)] {
        &self.egress[j]
    }

    /// The walking speed of the transfers, millimetres per second.
    pub(crate) fn walk_mms(&self) -> i32 {
        self.walk_mms
    }

    /// The records of every destination `j` with `wanted(j)` from origin
    /// `(lat, lon)`, handed to `on_destination(j, records)` in destination
    /// order; `false` when the origin is not linked (R5 then reports
    /// nothing).
    pub(crate) fn origin_paths(
        &self,
        lat: f64,
        lon: f64,
        sc: &mut OriginScratch,
        wanted: impl Fn(usize) -> bool,
        mut on_destination: impl FnMut(usize, &mut Records) -> Result<(), String>,
    ) -> Result<bool, String> {
        let p = self.p;
        let m = p.max_trip_duration;
        let max_t = m * 60;
        let tw = p.time_window as usize;
        let mut access = Vec::new();
        if !self.access.search(
            self.scen.as_ref().unwrap_or(self.net),
            self.layer,
            (lat, lon),
            &self.dest_splits,
            &mut sc.split,
            &mut sc.search,
            &mut sc.direct,
            &mut access,
        ) {
            return Ok(false);
        }
        let direct = &sc.direct;
        let dp = &mut sc.records;
        dp.by_minute.resize_with(tw, Vec::new);
        dp.built.resize(tw, false);
        let clear = |dp: &mut DestinationPaths| {
            dp.built.iter_mut().for_each(|b| *b = false);
            dp.walk.clear();
        };
        if access.is_empty() {
            // No stop reached: R5 records the direct time as every percentile
            // and no path result (`TravelTimeComputer.java:304-315`); the result then
            // has a walk record of `percentile minutes` when <= M
            // (`extractPathResults` offs 528-604; totalTime is `(double)
            // minutes`).
            for (j, &d) in direct.iter().enumerate() {
                if !wanted(j) {
                    continue;
                }
                clear(dp);
                let minutes = if d == UNREACHED { UNREACHED } else { d / 60 };
                if minutes <= m {
                    dp.walk
                        .push(PathBreakdown::walk(&self.walk_routes, f64::from(minutes)));
                }
                let mut rec = Records {
                    dp: &mut *dp,
                    src: None,
                    has_transit: false,
                };
                on_destination(j, &mut rec)?;
            }
            return Ok(true);
        }
        let req = RaptorRequest {
            from_time: p.departure_time,
            time_window: p.time_window,
            max_rides: p.max_rides,
            max_duration: max_t,
            walk_mms: self.walk_mms,
            max_walk_min: p.max_walk_time,
            monte_carlo_draws: if self.expected {
                0
            } else {
                p.time_window * p.draws_per_minute
            },
            seed: p.seed,
            origin: (lat, lon),
        };
        let search = if self.expected {
            raptor::route_expected_paths_into
        } else {
            raptor::route_paths_into
        };
        search(
            self.layer,
            &self.data.transfers,
            &self.filtered,
            &access,
            &req,
            &self.retain,
            &p.cancel,
            &mut sc.times,
            &mut sc.arena,
        );
        if p.cancel.is_cancelled() {
            // the search stopped early; the caller discards the origin
            return Ok(true);
        }
        let (times, paths) = (&sc.times, &sc.arena);
        let n_stops = self.layer.stop_ids.len();
        // Per stop, the least duration over the iterations: a lower bound
        // on every candidate through that stop.
        let stop_min = &mut sc.stop_min;
        stop_min.clear();
        stop_min.resize(n_stops, UNREACHED);
        for row in times.chunks_exact(n_stops.max(1)) {
            for (m, &t) in stop_min.iter_mut().zip(row) {
                *m = (*m).min(t);
            }
        }
        let stop_min = &*stop_min;
        let per_minute = if self.expected {
            1
        } else {
            req.iterations_per_minute(self.layer.has_frequencies)?
        };
        let n_iter = times.len() / n_stops.max(1);
        let to_time = p.departure_time + p.time_window * 60;
        let mut access_time = vec![-1; self.layer.stop_ids.len()];
        for &(s, t) in &access {
            access_time[s as usize] = t;
        }
        // The route list of each path, built once per path.
        let mut routes: Vec<Option<Arc<str>>> = vec![None; paths.len()];
        let mut best = vec![0; n_iter];
        let mut best_path: Vec<u32> = vec![NO_PATH; n_iter];
        let mut best_egress = vec![0; n_iter];
        for (j, &d) in direct.iter().enumerate() {
            if p.cancel.is_cancelled() {
                return Ok(true);
            }
            if !wanted(j) {
                continue;
            }
            best.iter_mut().for_each(|t| *t = d);
            best_path.iter_mut().for_each(|x| *x = NO_PATH);
            propagate(
                &self.egress[j],
                times,
                stop_min,
                n_stops,
                paths,
                max_t,
                &mut best,
                &mut best_path,
                &mut best_egress,
            );
            // `recordPathsForTarget` + `extractPathResults`: the walk-only
            // records now, the transit ones per minute on request.
            clear(dp);
            for i in 0..n_iter {
                if best_path[i] == NO_PATH && best[i] < UNREACHED {
                    dp.walk
                        .push(PathBreakdown::walk(&self.walk_routes, minutes_f32(best[i])));
                }
            }
            dp.walk.sort_by(path_order);
            let mut rec = Records {
                dp: &mut *dp,
                has_transit: best_path.iter().any(|&k| k != NO_PATH),
                src: Some(TransitSource {
                    layer: self.layer,
                    paths,
                    best: &best,
                    best_path: &best_path,
                    best_egress: &best_egress,
                    access_time: &access_time,
                    routes: &mut routes,
                    per_minute,
                    to_time,
                }),
            };
            on_destination(j, &mut rec)?;
        }
        Ok(true)
    }
}

/// Per-thread buffers reused across origins.
#[derive(Default)]
pub(crate) struct OriginScratch {
    split: Vec<u32>,
    search: Option<Search>,
    direct: Vec<i32>,
    records: DestinationPaths,
    /// RAPTOR durations, iteration-major, and paths.
    times: Vec<i32>,
    arena: PathArena,
    /// Per stop, the least of `times` over the iterations.
    stop_min: Vec<i32>,
}

/// `PerTargetPropagater.propagateTransit` for one destination, keeping the
/// path (an index into `paths.paths`) and egress time behind each
/// iteration's best time. Only a strict improvement replaces them, so equal
/// times keep the stop met first. `stop_min[s]` is the least of stop `s`'s
/// durations over the iterations.
#[allow(clippy::too_many_arguments)]
fn propagate(
    egress: &[(u32, i32)],
    times: &[i32],
    stop_min: &[i32],
    n_stops: usize,
    paths: &PathArena,
    max_t: i32,
    best: &mut [i32],
    best_path: &mut [u32],
    best_egress: &mut [i32],
) {
    // No candidate at or above `bound` replaces anything: the smaller of
    // max_t and the worst time so far (only strict improvements count).
    let mut bound = best.iter().copied().max().map_or(max_t, |w| max_t.min(w));
    for &(stop, e) in egress {
        // every iteration's candidate through this stop is at least its
        // least duration plus the egress walk
        if stop_min[stop as usize].saturating_add(e) >= bound {
            continue;
        }
        let mut worst = 0;
        for (i, t) in best.iter_mut().enumerate() {
            let ts = times[i * n_stops + stop as usize];
            if ts < max_t && ts < *t {
                // saturating: past i32::MAX is past max_t
                let c = ts.saturating_add(e);
                if c < max_t && c < *t {
                    *t = c;
                    if let Some(k) = paths.index(i, stop as usize) {
                        best_path[i] = k;
                        best_egress[i] = e;
                    }
                }
            }
            worst = worst.max(*t);
        }
        bound = max_t.min(worst);
    }
}

/// The routes of a path joined by `|`.
fn route_list(layer: &TransitLayer, path: &[Leg]) -> Arc<str> {
    path.iter()
        .map(|l| layer.patterns[l.pattern as usize].route_id.as_str())
        .collect::<Vec<_>>()
        .join("|")
        .into()
}

/// The breakdown of one transit iteration (`extractPathResults` offs
/// 162-393): access to the first boarding stop, waits derived from the
/// departure (`Path.computeWaitTimes`), rides, transfers and egress.
fn transit_breakdown(
    path: &[Leg],
    routes: Arc<str>,
    departure: i32,
    access_time: &[i32],
    egress: i32,
    total: i32,
) -> Result<PathBreakdown, String> {
    let [access, wait, ride, transfer] = transit_seconds(path, departure, access_time)?;
    Ok(PathBreakdown {
        access: minutes_f32(access),
        wait: minutes_f32(wait),
        ride: minutes_f32(ride),
        transfer: minutes_f32(transfer),
        egress: minutes_f32(egress),
        total: minutes_f32(total),
        routes,
        n_rides: path.len() as u32,
    })
}

/// The seconds of access, waiting, riding and walking between stops of a
/// transit path left at `departure`.
fn transit_seconds(path: &[Leg], departure: i32, access_time: &[i32]) -> Result<[i32; 4], String> {
    let access = path
        .first()
        .map(|l| access_time[l.board_stop as usize])
        .filter(|&t| t >= 0)
        .ok_or("path without access to its first boarding stop")?;
    // `TransitPath::wait_times`, summed
    let mut ready = departure + access;
    let mut wait: i32 = 0;
    for l in path {
        ready += l.transfer_time;
        let w = l.board_time - ready;
        if w < 0 {
            return Err("path with a negative wait".into());
        }
        wait += w;
        ready = l.board_time + l.ride_time;
    }
    Ok([
        access,
        wait,
        path.iter().map(|l| l.ride_time).sum(),
        path.iter().map(|l| l.transfer_time).sum(),
    ])
}

/// `expected`: the checks of [`Context::with_expected_waits`], whose
/// destinations are not limited and whose minutes have one iteration.
fn validate(
    layer: &TransitLayer,
    n_destinations: usize,
    p: &TransitParams,
    expected: bool,
) -> Result<(), String> {
    if !expected && n_destinations > MAX_PATH_DESTINATIONS {
        return Err(format!(
            "at most {MAX_PATH_DESTINATIONS} destinations are supported with paths"
        ));
    }
    // the bounds shared with the plain matrix (they also keep the walk
    // speed a non-zero divisor); percentiles are not used here
    p.check()?;
    let per_minute = if layer.has_frequencies && !expected {
        p.draws_per_minute as u64
    } else {
        1
    };
    let cells = p.time_window as u64 * per_minute * (layer.stop_ids.len() as u64).max(1);
    if cells > MAX_ITERATION_STOPS {
        return Err("time_window x draws_per_minute is too large for this network".into());
    }
    Ok(())
}

/// Run `f` for every origin on `n_threads` threads, results in origin
/// order; `Cancelled` when `cancel` is, and then the workers stop before
/// their next origin.
fn per_origin<T: Send>(
    origins: &[(f64, f64)],
    n_threads: usize,
    cancel: &CancelToken,
    f: impl Fn(f64, f64, &mut OriginScratch) -> Result<T, String> + Sync,
) -> Result<Vec<T>, RouteError> {
    let n_threads = worker_threads(n_threads, origins.len());
    let next = AtomicUsize::new(0);
    let done: Vec<Vec<(usize, Result<T, String>)>> = crate::sys::scoped(0..n_threads, |_| {
        let mut done = Vec::new();
        let mut scratch = OriginScratch::default();
        while !cancel.is_cancelled() {
            let i = next.fetch_add(1, AtomicOrdering::Relaxed);
            if i >= origins.len() {
                break;
            }
            let (lat, lon) = origins[i];
            done.push((i, f(lat, lon, &mut scratch)));
        }
        done
    });
    cancel.check()?;
    let mut out: Vec<Option<T>> = (0..origins.len()).map(|_| None).collect();
    for (i, r) in done.into_iter().flatten() {
        out[i] = Some(r.map_err(RouteError::Invalid)?);
    }
    Ok(out
        .into_iter()
        .map(|r| r.expect("every origin routed"))
        .collect())
}

/// The work of [`crate::expanded_travel_time_matrix`].
pub(crate) fn expanded_travel_time_matrix(
    net: &StreetNetwork,
    layer: &TransitLayer,
    data: &TransitData,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &TransitParams,
) -> Result<ExpandedMatrix, RouteError> {
    let ctx = Context::new(net, layer, data, destinations, p)?;
    let dpm = ctx.draws_per_minute;
    let m = p.max_trip_duration;
    per_origin(origins, p.n_threads, &p.cancel, |lat, lon, scratch| {
        let mut rows = Vec::new();
        ctx.origin_paths(
            lat,
            lon,
            scratch,
            |_| true,
            |j, dp| {
                if dp.is_empty() {
                    return Ok(());
                }
                let walk_first = dp.walk().first().cloned();
                for k in 0..p.time_window as usize {
                    let departure = p.departure_time + 60 * k as i32;
                    let mut draw = 0;
                    for pb in dp.minute(k)? {
                        draw += 1;
                        rows.push(ExpandedRow {
                            to: j as u32,
                            departure,
                            draw,
                            trip: pb.report(m),
                        });
                    }
                    if (draw as usize) < dpm {
                        let filler = walk_first
                            .clone()
                            .unwrap_or_else(|| PathBreakdown::unreachable(&ctx.walk_routes));
                        let trip = filler.report(m);
                        for d in draw as usize + 1..=dpm {
                            rows.push(ExpandedRow {
                                to: j as u32,
                                departure,
                                draw: d as u32,
                                trip: trip.clone(),
                            });
                        }
                    }
                }
                Ok(())
            },
        )?;
        Ok(rows)
    })
    .map(ExpandedMatrix)
}

/// The service date and departure of an arrival search: the departure is
/// `max_trip_duration` before the arrival time, and the search covers the
/// window `[departure, arrival)` minute by minute.
/// Returns `(yyyymmdd, seconds after midnight)`; an earlier day when the
/// window starts before midnight. Daylight-saving shifts are not modelled.
/// An error when `date` is not a calendar date (see
/// [`validate_date`]), `max_trip_duration` is under 1 minute or the
/// departure falls before year 1.
pub fn arrival_departure(
    date: u32,
    arrival_time: i32,
    max_trip_duration: i32,
) -> Result<(u32, i32), RouteError> {
    validate_date(date)?;
    if max_trip_duration < 1 {
        return Err(RouteError::Invalid(format!(
            "max_trip_duration must be at least 1, got {max_trip_duration}"
        )));
    }
    let t = i64::from(arrival_time) - i64::from(max_trip_duration) * 60;
    if t >= 0 {
        return Ok((date, t as i32));
    }
    let days = t.div_euclid(86_400);
    let date = civil_from_days(days_from_civil(date) + days)
        .ok_or_else(|| format!("max_trip_duration {max_trip_duration} min reaches before year 1"))
        .map_err(RouteError::Invalid)?;
    Ok((date, t.rem_euclid(86_400) as i32))
}

/// The work of [`crate::arrival_travel_time_matrix`].
pub(crate) fn arrival_travel_time_matrix(
    net: &StreetNetwork,
    layer: &TransitLayer,
    data: &TransitData,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &TransitParams,
) -> Result<ExpandedMatrix, RouteError> {
    if p.time_window != p.max_trip_duration {
        return Err(RouteError::Invalid(
            "an arrival search needs time_window = max_trip_duration".into(),
        ));
    }
    let ctx = Context::new(net, layer, data, destinations, p)?;
    let dpm = ctx.draws_per_minute;
    let m = p.max_trip_duration;
    let arrival = p.departure_time + m * 60;
    // Arrival of a record leaving at `dep`: `dep + Math.round(totalTime * 60)`
    // (in i64: a long walk-only total plus a late departure can pass i32).
    let arrival = i64::from(arrival);
    let arrives =
        |dep: i32, pb: &PathBreakdown| i64::from(dep) + java_round(pb.total * 60.0) as i64;
    per_origin(origins, p.n_threads, &p.cancel, |lat, lon, scratch| {
        let mut rows = Vec::new();
        ctx.origin_paths(
            lat,
            lon,
            scratch,
            |_| true,
            |j, dp| {
                if dp.is_empty() {
                    return Ok(());
                }
                for k in (0..p.time_window as usize).rev() {
                    let departure = p.departure_time + 60 * k as i32;
                    let mut count = 0;
                    for pb in dp.minute(k)? {
                        count += 1;
                        if arrives(departure, pb) <= arrival {
                            rows.push(ExpandedRow {
                                to: j as u32,
                                departure,
                                draw: count,
                                trip: pb.report(m),
                            });
                            return Ok(());
                        }
                    }
                    if (count as usize) < dpm {
                        if let Some(pb) = dp.walk().first() {
                            if arrives(departure, pb) <= arrival {
                                rows.push(ExpandedRow {
                                    to: j as u32,
                                    departure,
                                    draw: 1,
                                    trip: pb.report(m),
                                });
                                return Ok(());
                            }
                        }
                    }
                }
                Ok(())
            },
        )?;
        Ok(rows)
    })
    .map(ExpandedMatrix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_matches_java() {
        assert_eq!(java_round(2.5), 3.0);
        assert_eq!(java_round(2.4999), 2.0);
        assert_eq!(java_round(0.49999999999999994), 0.0);
        assert_eq!(round1(0.25), 0.3);
        // 27 s: (float) 0.45 is just below 0.45, so it rounds down.
        assert_eq!(round1(minutes_f32(27)), 0.4);
        assert_eq!(round1(minutes_f32(9)), 0.2);
        assert_eq!(round1(minutes_f32(126)), 2.1);
    }

    #[test]
    fn total_is_the_sum_of_rounded_components() {
        let pb = PathBreakdown {
            access: minutes_f32(366),
            wait: minutes_f32(504),
            ride: minutes_f32(1938),
            transfer: 0.0,
            egress: minutes_f32(1500),
            total: minutes_f32(4308),
            routes: "T4|262".into(),
            n_rides: 2,
        };
        let b = pb.report(120).unwrap();
        assert_eq!(
            (b.access_time, b.wait_time, b.ride_time, b.egress_time),
            (6.1, 8.4, 32.3, 25.0)
        );
        assert_eq!(b.total_time, 71.8);
        assert_eq!(pb.report(71), None);
    }

    #[test]
    fn walk_and_unreachable_records() {
        let wr: Arc<str> = "[WALK]".into();
        let w = PathBreakdown::walk(&wr, minutes_f32(126))
            .report(120)
            .unwrap();
        assert_eq!(
            (w.total_time, w.routes.as_str(), w.n_rides),
            (2.1, "[WALK]", 0)
        );
        // 7230 s = 120.5 min: over the limit, so NA.
        assert_eq!(
            PathBreakdown::walk(&wr, minutes_f32(7230)).report(120),
            None
        );
        assert_eq!(PathBreakdown::unreachable(&wr).report(120), None);
    }

    #[test]
    fn path_order_sorts_by_total_then_routes() {
        let mk = |total: i32, routes: &str, wait: i32| PathBreakdown {
            wait: minutes_f32(wait),
            total: minutes_f32(total),
            routes: routes.into(),
            ..PathBreakdown::walk(&"[WALK]".into(), 0.0)
        };
        let mut v = [
            mk(600, "b", 0),
            mk(600, "a", 5),
            mk(300, "z", 0),
            mk(600, "a", 1),
        ];
        v.sort_by(path_order);
        let got: Vec<(f64, &str, f64)> = v.iter().map(|p| (p.total, &*p.routes, p.wait)).collect();
        assert_eq!(
            got,
            [
                (5.0, "z", 0.0),
                (10.0, "a", minutes_f32(1)),
                (10.0, "a", minutes_f32(5)),
                (10.0, "b", 0.0)
            ]
        );
    }

    /// The bound in `propagate` skips only stops that cannot improve any
    /// iteration: the times match a propagation over every stop.
    #[test]
    fn propagate_skip_changes_nothing() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let (n_stops, n_iter, max_t) = (30usize, 40usize, 3600);
        let paths = PathArena::default();
        for _ in 0..200 {
            let times: Vec<i32> = (0..n_stops * n_iter)
                .map(|_| match next(4) {
                    0 => UNREACHED,
                    _ => next(5000) as i32,
                })
                .collect();
            let mut stop_min = vec![UNREACHED; n_stops];
            for row in times.chunks_exact(n_stops) {
                for (m, &t) in stop_min.iter_mut().zip(row) {
                    *m = (*m).min(t);
                }
            }
            // egress seconds, those at or beyond the limit (1200 s) left out
            let egress: Vec<(u32, i32)> = (0..12)
                .map(|_| (next(n_stops as u64) as u32, next(2_000_000) as i32 / 1000))
                .filter(|&(_, e)| e < 1200)
                .collect();
            let direct = [UNREACHED, 900, 4000][next(3) as usize];
            let run = |stop_min: &[i32]| {
                let mut best = vec![direct; n_iter];
                let (mut bp, mut be) = (vec![NO_PATH; n_iter], vec![0; n_iter]);
                propagate(
                    &egress, &times, stop_min, n_stops, &paths, max_t, &mut best, &mut bp, &mut be,
                );
                best
            };
            // a lower bound of i32::MIN never skips
            assert_eq!(run(&stop_min), run(&vec![i32::MIN; n_stops]));
        }
    }

    #[test]
    fn arrival_departure_crosses_midnight() {
        let ad = |d, t, m| arrival_departure(d, t, m).unwrap();
        assert_eq!(ad(20190513, 16 * 3600, 120), (20190513, 14 * 3600));
        assert_eq!(ad(20190513, 1800, 120), (20190512, 81000));
        assert_eq!(ad(20190301, 0, 60), (20190228, 82800));
        assert_eq!(ad(20200301, 0, 60), (20200229, 82800));
        assert_eq!(ad(20200101, 0, 60), (20191231, 82800));
        // exactly one day back, and several
        assert_eq!(ad(20190513, 0, 1440), (20190512, 0));
        assert_eq!(ad(20190513, 0, 3 * 1440 + 1), (20190509, 86340));
    }

    #[test]
    fn arrival_departure_rejects_what_it_cannot_compute() {
        assert!(arrival_departure(20190001, 0, 120).is_err());
        assert!(arrival_departure(0, 0, 120).is_err());
        assert!(arrival_departure(20190230, 0, 120).is_err());
        assert!(arrival_departure(20190513, 0, 0).is_err());
        assert!(arrival_departure(10101, 0, 1).is_err());
        // i32::MAX minutes is about 4083 years: still a date
        assert_eq!(
            arrival_departure(99991231, 0, i32::MAX).map(|(d, _)| d / 10000),
            Ok(5916)
        );
    }
}
