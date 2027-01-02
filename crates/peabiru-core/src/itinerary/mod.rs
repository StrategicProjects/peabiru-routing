//! Detailed itineraries (`detailed_itineraries()`).
//!
//! Each origin-destination pair is routed on its own by a trip planner
//! (the ported `TripPlanner`, `FastDetailedItineraryPlanner`): a direct
//! trip by the street mode (R5's `StreetRouter` toward the destination, A*
//! and target pruning included), and, with public transport, the fastest
//! trip found by R5's `FastRaptorWorker` over the departure window from
//! the stops an access search reaches to the stops a backward egress
//! search reaches, rebuilt leg by leg: the access and egress street paths,
//! the walks between stops routed again on the streets, and the rides
//! drawn along the GTFS shapes. With `shortest_path = FALSE` or a fare
//! structure, public transport is routed with R5's McRAPTOR instead (see
//! `mc`), and so is a pair whose FastRaptor path cannot be read back.
//!
//! Those planners board scheduled trips only. On a network with
//! frequency-based trips public transport is routed by the search of
//! `trip_options()` instead, which boards them at their expected times
//! (`options::expected_wait_itineraries`).

pub(crate) mod geom;
mod hops;
mod links;
mod mc;
mod options;
mod transit;
pub(crate) mod via;
pub(crate) mod wkt;

#[cfg(test)]
mod frequency_tests;
#[cfg(test)]
mod off_street_tests;
#[cfg(test)]
mod same_segment_tests;

pub(crate) use hops::{pattern_hops, stop_distances};
#[cfg(test)]
pub(crate) use links::compacted;
pub(crate) use links::list_text as id_list;
use options::expected_wait_itineraries;
pub(crate) use options::trip_options_impl;

use crate::street::avoid::{is_cut_off, with_ways_out, Ask, Broken};
use crate::street::bearing::heading;
use crate::street::features::{self, RoadFeature, FERRY, TOLL, UNPAVED};
use crate::street::link::{
    at_ends, at_one_junction, find_split, find_split_driving, find_split_moving, is_one_way,
    ways_out_of_junction, Split,
};
use crate::street::p2p::{AlongSegment, AtEnds, Req, Router, NONE};
use crate::street::{Bearing, Mode, StreetNetwork};
use crate::transit::matrix::TransitData;
use crate::transit::raptor::TransitMode;
use crate::{CancelToken, FareStructure, RouteError, TransitLayer};
use geom::{
    clock, edge_line, java_round, line_length_raw, minutes_1dp, off_street_m, off_street_s,
    split_to_split_line, without_repeats, Line,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Parameters of [`detailed_itineraries`](crate::detailed_itineraries); the
/// date and departure time have no default. Fill it in by changing the fields of
/// [`ItineraryParams::default()`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ItineraryParams {
    /// The street mode of the trip without public transport and of the
    /// access to it (default [`Mode::Walk`]).
    pub mode: Mode,
    /// The public transport modes; empty
    /// (the default) for a street-only itinerary.
    pub transit_modes: Vec<TransitMode>,
    /// The street mode from public transport to the destination
    /// (default [`Mode::Walk`]).
    pub egress_mode: Mode,
    /// Service date `yyyymmdd` (needed with public transport).
    pub date: u32,
    /// Departure, seconds after midnight.
    pub departure_time: i32,
    /// Departure window in minutes (default 10).
    pub time_window: i32,
    /// With `shortest_path = false`, how many minutes slower than the best an alternative may be
    /// and still be kept (default 0); it must be 0 with `shortest_path` or a
    /// `fare_structure`.
    pub suboptimal_minutes: i32,
    /// Longest walk, bicycle and car leg in minutes (default 120 each);
    /// for no limit of their own, give `max_trip_duration`. Where public
    /// transport is allowed and a trip rides none, the limit leaves out the
    /// walks between the points and the streets and the last stretch of
    /// street, so that the trip may take longer than it, and never longer
    /// than `max_trip_duration`. The travel time matrices do the same.
    pub max_walk_time: i32,
    #[allow(missing_docs)]
    pub max_bike_time: i32,
    #[allow(missing_docs)]
    pub max_car_time: i32,
    /// Trip limit in whole minutes (default 120). Without public transport
    /// it is lowered to the street mode's own limit.
    pub max_trip_duration: i32,
    /// Walking speed, km/h (default 3.6).
    pub walk_speed: f64,
    /// Cycling speed, km/h (default 12).
    pub bike_speed: f64,
    /// Most vehicles boarded (default 3).
    pub max_rides: usize,
    /// Highest level of traffic stress a cyclist rides on, 1 to 4
    /// (default 2), the parts of the streets at the two ends of a trip
    /// included.
    pub max_lts: i32,
    /// The fastest itinerary only (default true);
    /// `false` gives the alternatives McRAPTOR finds (one per sequence of
    /// routes).
    pub shortest_path: bool,
    /// The fare structure (default `None`): with public transport the
    /// trips are routed with McRAPTOR and fares, and the itineraries get
    /// their fares.
    pub fare_structure: Option<Arc<FareStructure>>,
    /// The highest fare (default infinity), read as a 32-bit float; a
    /// finite value needs a `fare_structure`.
    pub max_fare: f64,
    /// Worker threads; 0 means all cores.
    pub n_threads: usize,
    /// Stops the computation when cancelled.
    pub cancel: CancelToken,
    /// Whether to fill in (default false) each street leg's
    /// [`osm_ids`](ItineraryLeg::osm_ids) and
    /// [`edge_ids`](ItineraryLeg::edge_ids). (The stops, trip and pattern
    /// of a ride are always filled in.)
    pub osm_link_ids: bool,
    /// Car speeds and levels of traffic stress changed for this call
    /// (see [`Scenario`](crate::Scenario)); the default changes nothing.
    /// Every street leg (direct trip, access, egress, walks between stops)
    /// is routed on the scenario's network.
    pub scenario: crate::Scenario,
    /// What the direct car trip is to keep off (default nothing), on a
    /// network built with
    /// [`BuildOptions::road_features`](crate::BuildOptions::road_features);
    /// an error on another, and with public transport or with another
    /// [`mode`](ItineraryParams::mode) than the car. See
    /// [`DrivingParams::avoid`](crate::DrivingParams::avoid) for what it
    /// means, and [`Itinerary::not_avoided`] for what could not be.
    pub avoid: Vec<RoadFeature>,
    /// For tests: fail every FastRaptor trip, so that each pair with public
    /// transport that reaches stops is planned again with McRAPTOR.
    #[doc(hidden)]
    pub fail_fast_raptor: bool,
}

impl Default for ItineraryParams {
    fn default() -> Self {
        ItineraryParams {
            mode: Mode::Walk,
            transit_modes: Vec::new(),
            egress_mode: Mode::Walk,
            date: 0,
            departure_time: 0,
            time_window: 10,
            suboptimal_minutes: 0,
            max_walk_time: 120,
            max_bike_time: 120,
            max_car_time: 120,
            max_trip_duration: 120,
            walk_speed: 3.6,
            bike_speed: 12.0,
            max_rides: 3,
            max_lts: 2,
            shortest_path: true,
            fare_structure: None,
            max_fare: f64::INFINITY,
            n_threads: 0,
            cancel: CancelToken::default(),
            osm_link_ids: false,
            scenario: crate::Scenario::default(),
            avoid: Vec::new(),
            fail_fast_raptor: false,
        }
    }
}

impl ItineraryParams {
    pub(crate) fn check(&self) -> Result<(), String> {
        let t = crate::TransitParams {
            date: if self.transit_modes.is_empty() {
                20190513
            } else {
                self.date
            },
            departure_time: self.departure_time,
            time_window: self.time_window,
            max_walk_time: self.max_walk_time,
            max_bike_time: self.max_bike_time,
            max_car_time: self.max_car_time,
            max_trip_duration: self.max_trip_duration,
            walk_speed: self.walk_speed,
            bike_speed: self.bike_speed,
            max_rides: self.max_rides,
            max_lts: self.max_lts,
            draws_per_minute: 1,
            transit_modes: if self.transit_modes.is_empty() {
                TransitMode::ALL.to_vec()
            } else {
                self.transit_modes.clone()
            },
            ..Default::default()
        };
        t.check()?;
        self.scenario.check()?;
        if self.suboptimal_minutes < 0 {
            return Err(format!(
                "suboptimal_minutes must be 0 or more, got {}",
                self.suboptimal_minutes
            ));
        }
        if self.fare_structure.is_some() && self.suboptimal_minutes > 0 {
            return Err(
                "suboptimal_minutes must be 0 when calculating fares with detailed_itineraries()"
                    .into(),
            );
        }
        if self.shortest_path && self.suboptimal_minutes > 0 {
            return Err("suboptimal_minutes must be 0 when shortest_path is true".into());
        }
        if !self.avoid.is_empty() && (self.mode != Mode::Car || !self.transit_modes.is_empty()) {
            return Err(
                "avoid is for car trips without public transport: mode must be the car, with no \
                 transit_modes"
                    .into(),
            );
        }
        crate::transit::matrix::check_max_fare(self.max_fare, self.fare_structure.is_some())
    }

    fn req(&self) -> Req {
        Req::new(self.walk_speed, self.bike_speed, self.max_lts)
    }

    /// `getMaxTimeSeconds(mode)`.
    fn max_time_s(&self, mode: Mode) -> i32 {
        60 * match mode {
            Mode::Walk => self.max_walk_time,
            Mode::Bicycle => self.max_bike_time,
            Mode::Car => self.max_car_time,
        }
    }

    /// `max_trip_duration` as R5 receives it:
    /// lowered to the street mode's limit when there is no public transport.
    pub(crate) fn trip_limit_min(&self) -> i32 {
        if self.transit_modes.is_empty() {
            self.max_trip_duration.min(self.max_time_s(self.mode) / 60)
        } else {
            self.max_trip_duration
        }
    }
}

/// One leg (`segment`) of an [`Itinerary`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ItineraryLeg {
    /// `WALK`, `BICYCLE`, `CAR`, or the public transport mode of a ride
    /// (`BUS`, `RAIL`, `SUBWAY`, `TRAM`, ...).
    pub mode: String,
    /// Seconds on the leg, and `segment_duration` (minutes, one
    /// decimal place).
    pub duration_s: i32,
    #[allow(missing_docs)]
    pub segment_duration: f64,
    /// Seconds waiting before a ride, and `wait` (minutes, one
    /// decimal place); 0 for street legs.
    pub wait_s: i32,
    #[allow(missing_docs)]
    pub wait: f64,
    /// Whether [`wait`](Self::wait) is an expected wait: true for a ride
    /// boarded on a frequency-based trip whose departures are not scheduled
    /// (GTFS `frequencies.txt` without `exact_times = 1`), where the wait is
    /// the minimum time to board plus half the headway and the time the
    /// ride starts at is not a timetabled one; false for every other leg.
    /// Only the itineraries routed with expected waits have such rides
    /// ([`ItineraryNotes::expected_waits`], and those of
    /// [`trip_options`](crate::trip_options)).
    pub expected_wait: bool,
    /// Metres, along [`geometry`](Self::geometry).
    pub distance: i32,
    /// GTFS `route_id` of a ride, empty for a street leg.
    pub route: String,
    /// With a fare structure, the fare paid up to
    /// the end of the leg (0 before the first ride); `None` without one.
    pub cumulative_fare: Option<f64>,
    /// The leg's line as `(lon, lat)` degrees: the values read back from
    /// the WKT text JTS writes (see [`wkt`](Self::wkt)).
    pub geometry: Vec<[f64; 2]>,
    /// The line before JTS's formatting.
    raw: Vec<[f64; 2]>,
    /// With [`ItineraryParams::osm_link_ids`]: the OpenStreetMap way ids
    /// and the street edge indices of a street leg, in order and once
    /// each (`osm_id_list`, `edge_id_list`; see
    /// [`osm_id_list`](Self::osm_id_list)); empty for a ride and otherwise.
    pub osm_ids: Vec<i64>,
    #[allow(missing_docs)]
    pub edge_ids: Vec<u32>,
    /// The stops a ride is boarded and left at, `feed_id:stop_id`
    /// (`board_stop_id`, `alight_stop_id`), as
    /// [`TransitStops::stop_id`](crate::TransitStops::stop_id) and
    /// [`PatternStops::stop_id`](crate::PatternStops::stop_id) give them;
    /// empty for street legs.
    pub board_stop_id: String,
    #[allow(missing_docs)]
    pub alight_stop_id: String,
    /// GTFS `trip_id` of the vehicle of a ride, as in its feed; with
    /// [`pattern`](Self::pattern) it names one row of
    /// [`PatternTrips`](crate::PatternTrips). Empty for street legs, and
    /// for a ride whose vehicle cannot be told from the search's path (no
    /// trip of the pattern running on the date leaves the boarding stop and
    /// reaches the alighting stop at the ride's times). For a ride of a
    /// frequency-based trip it is the trip of `frequencies.txt` whose
    /// period the ride falls in (the template of the ride's times).
    pub trip_id: String,
    /// The trip pattern of a ride: its row in
    /// [`TransitPatterns`](crate::TransitPatterns) (and in
    /// [`TransitRoutes`](crate::TransitRoutes)), from 0. `None` for street
    /// legs.
    pub pattern: Option<u32>,
    /// GTFS `direction_id` (0 or 1) of the ride's trip; `None` for street
    /// legs, when the trip has none, and when [`trip_id`](Self::trip_id)
    /// is empty.
    pub direction_id: Option<u8>,
    /// Where in its pattern a ride is boarded and left: the positions of
    /// the two stops in the pattern, from 1, the `stop_sequence` of
    /// [`PatternStops`](crate::PatternStops) (not GTFS's `stop_sequence`).
    /// The stops the ride passes are the rows of the pattern in between.
    /// `None` for street legs.
    pub board_stop_sequence: Option<u32>,
    #[allow(missing_docs)]
    pub alight_stop_sequence: Option<u32>,
}

impl ItineraryLeg {
    /// The leg's line as WKT text (JTS 1.18.1's
    /// `LineString.toString()` on JDK 21): `LINESTRING (x y, ...)` with at
    /// most 16 fraction digits per ordinate, or `LINESTRING EMPTY`.
    pub fn wkt(&self) -> String {
        let mut s = String::new();
        wkt::line_wkt(&self.raw, &mut s);
        s
    }

    /// `osm_id_list`: [`osm_ids`](Self::osm_ids) as a bracketed
    /// list, `[id1, id2, ...]`, or `[]`.
    pub fn osm_id_list(&self) -> String {
        links::list_text(&self.osm_ids)
    }

    /// `edge_id_list`, as [`osm_id_list`](Self::osm_id_list).
    pub fn edge_id_list(&self) -> String {
        links::list_text(&self.edge_ids)
    }
}

/// One itinerary between an origin-destination pair: one `option`, with
/// its legs.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Itinerary {
    /// The pair (index into the origins and destinations given).
    pub pair: usize,
    /// The number of the itinerary within its pair (`option`), from 1.
    pub option: u32,
    /// Departure, seconds after midnight, and as text (`HH:MM:SS`).
    pub departure_s: i32,
    #[allow(missing_docs)]
    pub departure_time: String,
    /// Door-to-door seconds, and `total_duration` (minutes, one
    /// decimal place).
    pub total_duration_s: i32,
    #[allow(missing_docs)]
    pub total_duration: f64,
    /// Metres, the sum of the legs' distances.
    pub total_distance: i32,
    /// Of the metres of [`total_distance`](Self::total_distance), those on
    /// streets with a toll, on ferries and on unpaved streets, each street of
    /// the trip counted whole as it is there. `None` but for a car trip
    /// without public transport on a network built with
    /// [`BuildOptions::road_features`](crate::BuildOptions::road_features).
    pub toll_distance: Option<i32>,
    #[allow(missing_docs)]
    pub ferry_distance: Option<i32>,
    #[allow(missing_docs)]
    pub unpaved_distance: Option<i32>,
    /// What the trip was to keep off ([`ItineraryParams::avoid`]) and could
    /// not, as [`Maneuver::not_avoided`](crate::Maneuver::not_avoided).
    pub not_avoided: Vec<RoadFeature>,
    /// With a fare structure, the fare of the whole trip; `None` without one.
    pub total_fare: Option<f64>,
    /// The legs in order (`segment` 1, 2, ...).
    pub legs: Vec<ItineraryLeg>,
}

/// A leg before it is turned into output columns.
#[derive(Debug, Clone)]
struct Leg {
    mode: String,
    duration: i32,
    wait: i32,
    route: String,
    /// The line as built, repeated points included (lengths are measured
    /// on it).
    line: Line,
    /// Metres, as the leg reports it.
    distance: i32,
    /// `osm_link_ids`.
    links: links::Links,
    /// Of a ride: its stops, trip and pattern.
    ride: Option<RideRef>,
    /// Of a ride: `wait` is an expected wait
    /// ([`ItineraryLeg::expected_wait`]).
    expected_wait: bool,
}

/// What a ride leg says about its vehicle (see the fields of
/// [`ItineraryLeg`] of the same names).
#[derive(Debug, Clone, PartialEq)]
struct RideRef {
    board_stop_id: String,
    alight_stop_id: String,
    trip_id: String,
    pattern: u32,
    direction_id: Option<u8>,
    board_stop_sequence: u32,
    alight_stop_sequence: u32,
}

impl RideRef {
    /// The ride of `pattern` from position `board_pos` to `alight_pos`
    /// (from 0) on its trip `trip` (an index into the pattern's trips;
    /// `None` when unknown).
    fn new(
        layer: &TransitLayer,
        pattern: usize,
        board_pos: usize,
        alight_pos: usize,
        trip: Option<usize>,
    ) -> RideRef {
        let pat = &layer.patterns[pattern];
        let trip = trip.and_then(|t| pat.trips.get(t));
        RideRef {
            board_stop_id: layer.stop_ids[pat.stops[board_pos] as usize].clone(),
            alight_stop_id: layer.stop_ids[pat.stops[alight_pos] as usize].clone(),
            trip_id: trip.map_or_else(String::new, |t| t.trip_id.clone()),
            pattern: pattern as u32,
            direction_id: trip.and_then(|t| t.direction_id),
            board_stop_sequence: board_pos as u32 + 1,
            alight_stop_sequence: alight_pos as u32 + 1,
        }
    }
}

/// The trip of `pattern` a ride boarded at position `board_pos` at
/// `board_time` and left at `alight_pos` at `alight_time` is on: the first
/// of the pattern's trips running (`active`, by service) with those times
/// at those stops or, for a frequency-based trip, with that ride time and
/// a period in which a vehicle is at the boarding stop at `board_time`: an
/// expected time of a period without `exact_times` when `expected`, else
/// one of the scheduled departures of a period with it.
/// `None` when there is none.
fn trip_of_ride(
    layer: &TransitLayer,
    active: &[bool],
    pattern: usize,
    (board_pos, alight_pos): (usize, usize),
    (board_time, alight_time): (i32, i32),
    expected: bool,
) -> Option<usize> {
    layer.patterns[pattern].trips.iter().position(|t| {
        if !active.get(t.service as usize).copied().unwrap_or(false) {
            return false;
        }
        let (Some(&dep), Some(&arr)) = (t.departures.get(board_pos), t.arrivals.get(alight_pos))
        else {
            return false;
        };
        if t.is_frequency() {
            // the template's times count from the vehicle's start
            let start = board_time.wrapping_sub(dep);
            start.wrapping_add(arr) == alight_time
                && t.frequencies.iter().any(|e| {
                    if expected {
                        !e.exact && e.start <= start && start <= e.end
                    } else {
                        e.exact
                            && e.headway > 0
                            && e.start <= start
                            && start < e.end
                            && (start - e.start) % e.headway == 0
                    }
                })
        } else {
            !expected && dep == board_time && arr == alight_time
        }
    })
}

impl Leg {
    fn finish(self, fare: Option<i32>) -> ItineraryLeg {
        let raw = without_repeats(&self.line);
        let geometry = raw
            .iter()
            .map(|&[x, y]| [wkt::ordinate_value(x), wkt::ordinate_value(y)])
            .collect();
        let mut ride = self.ride;
        let mut take = |f: fn(&mut RideRef) -> &mut String| {
            ride.as_mut()
                .map(|r| std::mem::take(f(r)))
                .unwrap_or_default()
        };
        let board_stop_id = take(|r| &mut r.board_stop_id);
        let alight_stop_id = take(|r| &mut r.alight_stop_id);
        let trip_id = take(|r| &mut r.trip_id);
        ItineraryLeg {
            mode: self.mode,
            duration_s: self.duration,
            segment_duration: minutes_1dp(self.duration),
            wait_s: self.wait,
            wait: minutes_1dp(self.wait),
            expected_wait: self.expected_wait,
            distance: self.distance,
            route: self.route,
            cumulative_fare: fare.map(|f| f64::from(f) / 100.0),
            geometry,
            raw,
            osm_ids: self.links.osm,
            edge_ids: self.links.edges,
            board_stop_id,
            alight_stop_id,
            trip_id,
            pattern: ride.as_ref().map(|r| r.pattern),
            direction_id: ride.as_ref().and_then(|r| r.direction_id),
            board_stop_sequence: ride.as_ref().map(|r| r.board_stop_sequence),
            alight_stop_sequence: ride.as_ref().map(|r| r.alight_stop_sequence),
        }
    }
}

/// A trip of the planner (the ported `Trip`).
#[derive(Debug, Clone)]
struct Trip {
    direct: bool,
    departure: i32,
    /// Seconds and legs as `TripPlanner.plan()` filters and sorts by, before
    /// `Trip.augment` adds the access and egress legs and sums the legs.
    sort_duration: i32,
    sort_legs: usize,
    /// Seconds after `augment` (`total_duration`).
    duration: i32,
    legs: Vec<Leg>,
    /// Of a direct car trip on a network that knows them.
    marked: Option<Marked>,
    /// With a fare structure: the total fare and each leg's cumulative
    /// fare, cents.
    fares: Option<(i32, Vec<i32>)>,
}

/// The metres of a trip on streets with each mark, and what it gave up
/// keeping off.
#[derive(Debug, Clone, Default)]
struct Marked {
    /// Tolls, ferries, unpaved streets.
    metres: [i32; 3],
    not_avoided: Vec<RoadFeature>,
}

impl Marked {
    /// Of `edges`, each travelled for some metres.
    fn of(net: &StreetNetwork, edges: impl Iterator<Item = (usize, f64)>, given_up: u8) -> Marked {
        let (mut metres, mut used) = ([0.0; 3], 0);
        for (e, m) in edges.filter(|(_, m)| *m > 0.0) {
            let marks = net.marks(e);
            used |= marks;
            for (sum, mark) in metres.iter_mut().zip([TOLL, FERRY, UNPAVED]) {
                if marks & mark != 0 {
                    *sum += m;
                }
            }
        }
        Marked {
            metres: metres.map(|m| java_round(m) as i32),
            not_avoided: RoadFeature::of_marks(given_up & used),
        }
    }
}

/// The line of a street path: the full geometry of every edge it
/// traversed, the first edge's start included (`StreetSegment`), and the
/// path's seconds and millimetres.
fn street_path_line(router: &Router, last: u32) -> Line {
    let mut line: Line = Vec::new();
    for id in router.path(last) {
        let e = router.states[id as usize].back_edge;
        if e < 0 {
            continue;
        }
        let g = edge_line(router.net, e as usize);
        if line.is_empty() {
            line.extend_from_slice(&g);
        } else {
            line.extend_from_slice(&g[1..]);
        }
    }
    line
}

/// The distance of an access leg: its line along the streets plus the
/// off-street stretch from the origin `o` to its split, which the leg's
/// duration counts (the egress leg's line ends at the destination itself,
/// so its distance has the stretch at that end already).
fn access_distance(line: &[[f64; 2]], access: &Router, o: (f64, f64)) -> i32 {
    let off = access.origin_split.map_or(0.0, |s| off_street_m(&s, o));
    java_round(line_length_raw(line) + off) as i32
}

/// The way of a direct trip by the street mode, before it is made into a leg.
pub(crate) struct DirectWay<'a> {
    /// The search, with its states.
    pub(crate) router: Router<'a>,
    /// Where the two points meet the streets.
    pub(crate) origin: Split,
    pub(crate) destination: Split,
    pub(crate) route: DirectRoute,
    /// The marks that it was to keep off and does not
    /// ([`ItineraryParams::avoid`]).
    pub(crate) given_up: u8,
}

/// How a [`DirectWay`] goes.
pub(crate) enum DirectRoute {
    /// The path of the search that ends at this state.
    Search(u32),
    /// Straight along the street segment both points meet.
    Along(AlongSegment),
}

impl DirectWay<'_> {
    /// Seconds from the origin to the destination, off the streets at both
    /// ends included. The search starts with the walk from the origin to its
    /// street; the walk from the street to the destination is added here, at
    /// the same speed, so that the direct trip counts the off-street stretch
    /// at both ends, as the travel-time matrices do.
    pub(crate) fn seconds(&self) -> i32 {
        self.arrival()
            .saturating_add(off_street_s(&self.destination, self.router.req.walk))
    }

    /// Seconds from the origin to where the destination meets its street,
    /// the walk from the origin to its own street included.
    fn arrival(&self) -> i32 {
        match &self.route {
            DirectRoute::Along(a) => a.dur,
            DirectRoute::Search(last) => self.router.states[*last as usize].dur,
        }
    }
}

/// What the trip of a car that is told the way has of its own.
///
/// Its two points may be on one-way streets ([`find_split_driving`]), each
/// left along and arrived by in the direction open to cars. With a bearing,
/// the origin is where a car that moves that way is likely to be
/// ([`find_split_moving`]). A destination on a one-way street that no trip
/// gets to in time, be it one that gives up all that it was to keep off, is
/// looked for once more, on the nearest street with two ways; one at a
/// junction is reached with the junction ([`at_ends`]). And an origin at a
/// junction, without a bearing, is on none of the streets that meet there, but
/// where those to keep off are all that lead away: the car leaves by the one
/// that serves the trip best.
///
/// The limit of the trip is of what is driven: the seconds on the streets,
/// without those on foot at the two ends.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Drive {
    /// The bearing of the car at the origin: of a street open both ways it
    /// starts along the direction that agrees, if one does ([`heading`]).
    pub(crate) bearing: Option<Bearing>,
    /// Whether to search where the network's car hierarchy cannot answer.
    /// If not, that is an error.
    pub(crate) search: bool,
}

/// Where a direct trip starts.
struct Start {
    split: Split,
    /// The directed edge it starts along, when only one will do.
    heading: Option<u32>,
    /// Those that it may start along, with the place as a split of each, when
    /// it starts at a junction and may leave by any
    /// ([`ways_out_of_junction`]); empty for any other start.
    ways: Vec<(Split, u32)>,
    /// Whether a car at a junction is on the streets of `ways`, as one
    /// anywhere else is on its own, and enters none of them.
    on_them: bool,
}

/// The trip needs the search, and it was not to be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NeedsSearch;

/// `TripPlanner.findDirectPaths` for one mode: the way of the direct trip,
/// or `None` when a point cannot be linked or the destination is not
/// reached.
///
/// With `drive`, the trip is that of a car that is told the way
/// ([`Drive`]), and none that is driven for longer than the limit of the
/// trip; without it, that of the itineraries. What it was asked to keep off
/// and does not is in [`DirectWay::given_up`].
pub(crate) fn direct_way<'a>(
    net: &'a StreetNetwork,
    p: &ItineraryParams,
    o: (f64, f64),
    d: (f64, f64),
    scratch: &mut Vec<u32>,
    via: &mut via::ViaOrders,
    drive: Option<Drive>,
) -> Result<Option<DirectWay<'a>>, NeedsSearch> {
    let mode = p.mode;
    let ban = p.avoid.iter().fold(0, |marks, f| marks | f.mark());
    let (from, ds) = match &drive {
        None => {
            let Some(os) = find_split(net, o.0, o.1, mode, scratch) else {
                return Ok(None);
            };
            let from = Start {
                split: os,
                heading: None,
                ways: Vec::new(),
                on_them: false,
            };
            (from, find_split(net, d.0, d.1, mode, scratch))
        }
        Some(drive) => {
            debug_assert!(mode == Mode::Car);
            let os = match &drive.bearing {
                Some(bearing) => find_split_moving(net, o.0, o.1, bearing, scratch),
                None => find_split_driving(net, o.0, o.1, scratch),
            };
            let Some(os) = os else { return Ok(None) };
            let from = Start {
                split: os,
                heading: heading(net, &os, drive.bearing),
                ways: match drive.bearing {
                    Some(_) => Vec::new(),
                    None => ways_out_of_junction(net, &os),
                },
                on_them: false,
            };
            (from, find_split_driving(net, d.0, d.1, scratch))
        }
    };
    let Some(ds) = ds else { return Ok(None) };
    let way = way_to(net, p, &from, ds, via, drive, ban)?;
    if way.is_some() || drive.is_none() || !is_one_way(net, &ds) {
        return Ok(way);
    }
    match find_split(net, d.0, d.1, mode, scratch) {
        Some(ds) => way_to(net, p, &from, ds, via, drive, ban),
        None => Ok(None),
    }
}

/// The way of [`way_between`] that gives up as little as can be of keeping
/// off the marks `ban` ([`features::given_up`]).
fn way_to<'a>(
    net: &'a StreetNetwork,
    p: &ItineraryParams,
    from: &Start,
    ds: Split,
    via: &mut via::ViaOrders,
    drive: Option<Drive>,
    ban: u8,
) -> Result<Option<DirectWay<'a>>, NeedsSearch> {
    let mut by_all_streets = None;
    for up in features::given_up(ban) {
        if up == ban && by_all_streets.is_some() {
            return Ok(by_all_streets);
        }
        let way = way_between(net, p, from, ds, via, drive, (ban & !up, up))?;
        if way.is_some() {
            return Ok(way);
        }
        // A trip that keeps off something is one over all streets too, and
        // the limit of a drive is the same for both: when there is none of
        // these, nothing else is to be tried.
        if drive.is_some() && up == 0 && ban != 0 {
            by_all_streets = way_between(net, p, from, ds, via, drive, (0, ban))?;
            if by_all_streets.is_none() {
                break;
            }
        }
    }
    Ok(None)
}

/// The way from a place on the streets to another that keeps off the marks
/// `ban` as [`avoid`](crate::street::avoid) says: a street that starts at the
/// junction the car stands at is entered as any other is, unless no others
/// lead from there to the rest of the streets ([`Start::on_them`]). With a
/// `drive`, none that is driven for longer than the limit of the trip; with a
/// ban alone, none that takes longer than that from point to point, which it
/// may take in full; with neither, the limit is that of the search of the
/// itineraries.
fn way_between<'a>(
    net: &'a StreetNetwork,
    p: &ItineraryParams,
    from: &Start,
    mut ds: Split,
    via: &mut via::ViaOrders,
    drive: Option<Drive>,
    (ban, given_up): (u8, u8),
) -> Result<Option<DirectWay<'a>>, NeedsSearch> {
    let mode = p.mode;
    let os = from.split;
    let mut limit = p.trip_limit_min() * 60;
    if !p.transit_modes.is_empty() {
        limit = limit.min(p.max_time_s(mode));
    }
    let mut router = Router::new(net, mode, p.req(), false);
    // The latest to be at the destination's street, on the clock of the
    // search, which starts with the walk from the origin to its own.
    let on_time = p.trip_limit_min() * 60;
    let latest = match &drive {
        Some(_) => on_time.saturating_add(off_street_s(&os, router.req.walk)),
        None => on_time - off_street_s(&ds, router.req.walk),
    };
    if drive.is_some() {
        // the hierarchy takes what is below its limit
        limit = latest.saturating_add(1);
        router.latest = latest;
    } else {
        // That of the itineraries leaves out a trip that takes all of it. A
        // ban is not given up for that second: a trip that keeps it may.
        limit = limit.saturating_add(i32::from(ban != 0));
        router.time_limit = limit;
    }
    via.prepare(&mut router);
    let marked = |e: u32, ban: u8| net.marks(e as usize) & ban != 0;
    // (a ferry is no street to be on)
    let entered = if from.on_them { ban & FERRY } else { ban };
    if from.ways.is_empty() {
        router.set_origin_heading(os, from.heading);
    }
    for &(split, e) in from.ways.iter().filter(|w| !marked(w.1, entered)) {
        router.set_origin_heading(split, Some(e));
    }
    let there = drive.map_or([false; 2], |_| at_ends(net, &ds));
    // at the far end the lengths of the edge and of its parts may differ by
    // their rounding
    if there[0] {
        ds.distance0_mm = 0;
    }
    if there[1] {
        ds.distance1_mm = 0;
    }
    router.set_there(there);
    router.ban = ban;
    let mut starts = router.starts();
    let keep = starts.len();
    let only_hierarchy = drive.is_some_and(|by| !by.search);
    // from a junction to itself there is nothing to drive
    let arrived = !from.ways.is_empty() && at_one_junction(net, &os, &ds);
    let last = if arrived {
        None
    } else {
        match by_hierarchy(&mut router, via, (&ds, there), limit) {
            Some(last) => last,
            None if only_hierarchy => return Err(NeedsSearch),
            None => {
                router.set_destination(ds);
                router.route();
                let last = router.final_state(&ds);
                via.collect(&mut router);
                last
            }
        }
    };
    // Both points on the same street segment: straight along it, when the
    // mode may go that way and it is faster than the search's route, which
    // reaches the destination only from an end of the segment (to a corner
    // and back), as the travel-time matrices take it. A bicycle that rides
    // along the segment always goes straight along it, as the bicycle
    // matrices take it (the search's route can then be faster only by the
    // rounding of the origin's part to whole metres); one walked along it
    // takes the faster of the two, as the matrices do too. A car with a
    // heading does not go back along the segment, but at a destination at
    // its own place it already is. One at a junction goes along the segments
    // that start there.
    let along_from = |os: Split, heading: Option<u32>| {
        let os = match drive {
            Some(_) if os.edge == ds.edge => in_order(net, os, &ds),
            _ => os,
        };
        let along = router.along_segment(&os, &ds).and_then(|a| match heading {
            Some(h) if h != a.edge => {
                let there = os.distance0_mm == ds.distance0_mm;
                there.then_some(AlongSegment { edge: h, ..a })
            }
            _ => Some(a),
        });
        along.map(|a| (os, a))
    };
    let along = if arrived {
        let at_destination = Split {
            distance_to_edge_mm: os.distance_to_edge_mm,
            ..ds
        };
        along_from(at_destination, None)
    } else if from.ways.is_empty() {
        along_from(os, from.heading)
    } else {
        let ways = from
            .ways
            .iter()
            .filter_map(|&(s, e)| along_from(s, Some(e)));
        ways.min_by_key(|(_, a)| a.dur)
    };
    let along = along.filter(|(_, a)| match last {
        _ if mode == Mode::Bicycle && a.mode == Mode::Bicycle => true,
        Some(l) => a.dur < router.states[l as usize].dur,
        None => true,
    });
    // the place as a split of the street that the trip starts along
    let origin_of = |router: &Router, last: u32| {
        let first = router.states[router.path(last)[0] as usize].back_edge as u32;
        let way = from.ways.iter().find(|w| w.1 == first);
        way.map_or(os, |w| w.0)
    };
    let route = match (along, last) {
        (Some((os, a)), _) => Some((os, DirectRoute::Along(a))),
        (None, last) => last.map(|l| (origin_of(&router, l), DirectRoute::Search(l))),
    };
    let in_time = |w: &DirectWay| (drive.is_none() && ban == 0) || w.arrival() <= latest;
    let mut way = DirectWay {
        router,
        origin: os,
        destination: ds,
        route: DirectRoute::Search(NONE),
        given_up,
    };
    if let Some((origin, route)) = route {
        (way.origin, way.route) = (origin, route);
        if in_time(&way) {
            return Ok(Some(way));
        }
    }
    if ban == 0 {
        return Ok(None);
    }
    // No trip keeps off them all the way: those with ways out.
    if latest <= 0 {
        return Ok(None);
    }
    let hierarchy = net.car_hierarchy.as_deref().filter(|_| via.as_built());
    // the streets there with one of the marks, but for a banned ferry
    let others = |e: u32| marked(e, entered) && !marked(e, ban & FERRY);
    if from.ways.iter().any(|w| others(w.1)) && is_cut_off(net, hierarchy, &starts, ban) {
        let from = Start {
            ways: from.ways.clone(),
            on_them: true,
            ..*from
        };
        return way_between(net, p, &from, ds, via, drive, (ban, given_up));
    }
    for &(split, e) in &from.ways {
        if others(e) {
            let before = way.router.states.len();
            way.router.set_origin_heading(split, Some(e));
            starts.push((e, way.router.states[before].dur));
        }
    }
    let ask = Ask {
        starts: &starts,
        keep,
        walked: off_street_s(&os, way.router.req.walk),
        to: &ds,
        there,
        limit: latest,
        ban,
        #[cfg(not(test))]
        estimate: true,
        #[cfg(test)]
        estimate: !way.router.no_estimate,
    };
    let mut last = None;
    for hierarchy in [hierarchy, None] {
        if hierarchy.is_none() && only_hierarchy {
            return Err(NeedsSearch);
        }
        match with_ways_out(net, hierarchy, &ask) {
            Ok(None) => return Ok(None),
            Ok(Some(trip)) => last = way.router.drive(&trip, &ds),
            // as in `by_hierarchy`, that of a file made up
            Err(Broken) => {}
        }
        if last.is_some() || hierarchy.is_none() {
            break;
        }
    }
    let Some(last) = last else { return Ok(None) };
    way.origin = origin_of(&way.router, last);
    way.route = DirectRoute::Search(last);
    Ok(Some(way).filter(in_time))
}

/// The origin of a drive on the street of its destination, with metres from
/// the start of the street that are less than the destination's when it is
/// before it, more when it is after, and the same at the same place
/// ([`geom::order_along`]), which is then the destination's. Those of two
/// points need not be: a car was sent against a one-way street, or round the
/// block, over some centimetres.
fn in_order(net: &StreetNetwork, os: Split, ds: &Split) -> Split {
    let to = ds.distance0_mm;
    let distance0_mm = match geom::order_along(net, &os, ds) {
        std::cmp::Ordering::Equal => {
            return Split {
                distance_to_edge_mm: os.distance_to_edge_mm,
                ..*ds
            }
        }
        std::cmp::Ordering::Greater => os.distance0_mm.min(to - 1),
        std::cmp::Ordering::Less => os.distance0_mm.max(to + 1),
    };
    Split { distance0_mm, ..os }
}

/// The search of `router`, whose origin is set, by the network's car
/// hierarchy: the state at `to`, `Some(None)` when the car does not get
/// there within `limit` (that of `CarHierarchy::trip`). The seconds are those
/// the search would find. `None` when the search is to be made: another mode,
/// a network without a hierarchy, or a plan that asks in which order the via
/// ways of the restrictions are read, which the hierarchy has as they were
/// built. Also when the trip found cannot be driven: a hierarchy made here has
/// none (the tests look for them), and one from a file made up to have some
/// gets the search's answer.
fn by_hierarchy(
    router: &mut Router,
    via: &via::ViaOrders,
    (to, there): (&Split, AtEnds),
    limit: i32,
) -> Option<Option<u32>> {
    let net = router.net;
    let h = net.car_hierarchy.as_ref()?;
    if router.mode != Mode::Car || !via.as_built() {
        return None;
    }
    let mut scratch = crate::street::car_hierarchy::Scratch::new();
    let trip = h.trip(
        net,
        &router.starts(),
        (to, there),
        limit,
        router.ban,
        &mut scratch,
    );
    let Some(trip) = trip else {
        return Some(None);
    };
    let marked = |&e: &u32| net.marks(e as usize) & router.ban != 0;
    if router.ban != 0 && trip.edges.iter().skip(1).any(marked) {
        return None;
    }
    router.drive(&trip, to).map(Some)
}

/// The direct trip by the street mode ([`direct_way`]) as a trip of one
/// leg.
fn direct_trip(
    net: &StreetNetwork,
    p: &ItineraryParams,
    o: (f64, f64),
    d: (f64, f64),
    scratch: &mut Vec<u32>,
    via: &mut via::ViaOrders,
) -> Option<Trip> {
    // with the search there is no error
    let way = direct_way(net, p, o, d, scratch, via, None).ok()??;
    let mode = p.mode;
    let (os, ds) = (way.origin, way.destination);
    let (line, edges) = match &way.route {
        DirectRoute::Along(a) => (split_to_split_line(net, &os, &ds), vec![(a.edge, a.mode)]),
        DirectRoute::Search(last) => (
            street_path_line(&way.router, *last),
            if p.osm_link_ids {
                links::path_edges(&way.router, *last)
            } else {
                Vec::new()
            },
        ),
    };
    let marked = (mode == Mode::Car && net.features.is_some()).then(|| match &way.route {
        DirectRoute::Along(a) => {
            let along = (a.edge as usize, line_length_raw(&line));
            Marked::of(net, [along].into_iter(), way.given_up)
        }
        DirectRoute::Search(last) => {
            let edges = links::path_edges(&way.router, *last).into_iter();
            let edges =
                edges.map(|(e, _)| (e as usize, line_length_raw(&edge_line(net, e as usize))));
            Marked::of(net, edges, way.given_up)
        }
    });
    let duration = way.seconds();
    // The distance counts the off-street stretches at both ends, as the
    // duration does (the line itself runs along the streets only).
    let distance =
        java_round(line_length_raw(&line) + off_street_m(&os, o) + off_street_m(&ds, d)) as i32;
    let links = if p.osm_link_ids {
        links::compacted(net, &edges)
    } else {
        links::Links::default()
    };
    Some(Trip {
        direct: true,
        departure: p.departure_time,
        sort_duration: duration,
        sort_legs: 1,
        duration,
        legs: vec![Leg {
            mode: mode.r5_name().to_string(),
            duration,
            wait: 0,
            route: String::new(),
            line,
            distance,
            links,
            ride: None,
            expected_wait: false,
        }],
        marked,
        fares: None,
    })
}

/// What the packages warn about after [`detailed_itineraries_noted`](crate::detailed_itineraries_noted).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ItineraryNotes {
    /// The pairs (indices, ascending) whose itineraries depend on the
    /// order in which the via ways of a turn restriction are read: with car
    /// egress, searched backwards, a restriction with two or more via
    /// ways can be read in either order. For every
    /// pair peabiru returns the itineraries of a freshly built network for
    /// that pair alone with one thread; these are the pairs the other
    /// order would change.
    pub history_dependent: Vec<usize>,
    /// The pairs (indices, ascending) whose fastest public transport trip
    /// FastRaptor found but whose path cannot be read back
    /// (`Trip(Path, ...)` fails), so that they are planned again with
    /// McRAPTOR (`FastDetailedItineraryPlanner`). A note, not a warning.
    pub mcraptor_fallbacks: Vec<usize>,
    /// The call routed public transport on a network with frequency-based
    /// trips: its itineraries board those trips at their expected times
    /// (see [`detailed_itineraries`](crate::detailed_itineraries)), and the
    /// packages add the column `expected_wait`
    /// ([`ItineraryLeg::expected_wait`]) and say so once per call
    /// ([`ItineraryNotes::expected_wait_note`]).
    pub expected_waits: bool,
}

impl ItineraryNotes {
    /// The warnings for a call of `n_pairs` pairs (at most one).
    pub fn warnings(&self, n_pairs: usize) -> Vec<String> {
        if self.history_dependent.is_empty() {
            return Vec::new();
        }
        vec![history_warning(&self.history_dependent, n_pairs)]
    }

    /// What the packages say, once per call, when
    /// [`expected_waits`](Self::expected_waits) is set; `None` otherwise.
    pub fn expected_wait_note(&self) -> Option<String> {
        self.expected_waits.then(|| {
            "The network has frequency-based trips: a ride on one of them is boarded at its \
             expected time, so its wait is an expected value (the minimum time to board plus \
             half the headway), not the wait for a timetabled departure. The column \
             expected_wait marks these rides; the result is the same on every call."
                .to_string()
        })
    }
}

/// The work of [`crate::detailed_itineraries_noted`].
pub(crate) fn detailed_itineraries_noted(
    net: &StreetNetwork,
    transit: Option<(&TransitLayer, &TransitData)>,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &ItineraryParams,
) -> Result<(Vec<Vec<Itinerary>>, ItineraryNotes), RouteError> {
    p.check().map_err(RouteError::Invalid)?;
    features::banned(net, &p.avoid)?;
    if origins.len() != destinations.len() {
        return Err(RouteError::Invalid(format!(
            "origins and destinations must pair up: {} origins, {} destinations",
            origins.len(),
            destinations.len()
        )));
    }
    // public transport on a network with frequency-based trips: the trip
    // planners below board scheduled trips only
    if let (false, Some((layer, data))) = (p.transit_modes.is_empty(), transit) {
        if layer.has_frequencies {
            let its = expected_wait_itineraries(net, (layer, data), origins, destinations, p)?;
            let notes = ItineraryNotes {
                expected_waits: true,
                ..ItineraryNotes::default()
            };
            return Ok((its, notes));
        }
    }
    // the fare structure is read in as soon as it is given (for the
    // network's routes, whatever the modes)
    let calc = match (&p.fare_structure, transit) {
        (Some(fs), Some((layer, _))) => Some(crate::fares::FareCalculator::new(fs, layer)?),
        (Some(fs), None) => {
            fs.validate()?;
            None
        }
        _ => None,
    };
    // the scenario's network for every street leg (TripPlanner routes on
    // getTransportNetwork(), the scenario copy)
    let by_car = p.mode == Mode::Car || (!p.transit_modes.is_empty() && p.egress_mode == Mode::Car);
    let scen = crate::street::scenario::scenario_network(net, &p.scenario, by_car)?;
    let net = scen.as_ref().unwrap_or(net);
    let planner = if p.transit_modes.is_empty() {
        None
    } else {
        let Some((layer, data)) = transit else {
            return Err(RouteError::Invalid(
                "public transport itineraries need the network's transit layer".into(),
            ));
        };
        Some(transit::Planner::new(net, layer, data, p, calc.as_ref())?)
    };
    let n = origins.len();
    let next = AtomicUsize::new(0);
    let threads = crate::street::router::worker_threads(p.n_threads, n);
    let cancel = &p.cancel;
    // a car egress search runs backwards, which in R5 reverses the via
    // edges of turn restrictions in place (see `via`)
    let free = !p.transit_modes.is_empty() && p.egress_mode == Mode::Car;
    type Chunk = Result<Vec<(usize, (Vec<Itinerary>, bool), bool)>, RouteError>;
    let chunks: Vec<Chunk> = crate::sys::scoped(0..threads, |_| {
        let mut out = Vec::new();
        let mut scratch = Vec::new();
        while !cancel.is_cancelled() {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                break;
            }
            let (its, depends) = via::settle(free, |via| {
                let trips = plan(
                    net,
                    planner.as_ref(),
                    p,
                    origins[i],
                    destinations[i],
                    &mut scratch,
                    via,
                )?;
                Ok((finish(i, trips), via.mcraptor_fallback))
            })?;
            out.push((i, its, depends));
        }
        Ok(out)
    });
    cancel.check()?;
    let mut slots: Vec<Option<Vec<Itinerary>>> = (0..n).map(|_| None).collect();
    let mut dependent = Vec::new();
    let mut fallbacks = Vec::new();
    for chunk in chunks {
        for (i, (v, fell_back), depends) in chunk? {
            slots[i] = Some(v);
            if depends {
                dependent.push(i);
            }
            if fell_back {
                fallbacks.push(i);
            }
        }
    }
    dependent.sort_unstable();
    fallbacks.sort_unstable();
    let its = slots
        .into_iter()
        .map(|s| s.expect("every pair is planned"))
        .collect();
    let notes = ItineraryNotes {
        history_dependent: dependent,
        mcraptor_fallbacks: fallbacks,
        expected_waits: false,
    };
    Ok((its, notes))
}

/// The warning for the pairs (0-based, sorted) whose itineraries in R5
/// depend on what ran before them.
fn history_warning(pairs: &[usize], n: usize) -> String {
    const SHOWN: usize = 10;
    let mut list: Vec<String> = pairs
        .iter()
        .take(SHOWN)
        .map(|i| (i + 1).to_string())
        .collect();
    if pairs.len() > SHOWN {
        list.push("...".into());
    }
    format!(
        "{} of {} pairs ({} {}) have car searches that cross a turn restriction with two or \
         more via ways, where the result of a backward car search depends on the order the via \
         ways are checked in. peabiru always returns the itineraries of a freshly built \
         network for the pair alone with one thread, so they do not depend on the searches \
         that ran before (other pairs, earlier calls, threads); check the itineraries of \
         these pairs if the restriction matters to your analysis.",
        pairs.len(),
        n,
        if pairs.len() == 1 { "pair" } else { "pairs" },
        list.join(", ")
    )
}

/// `TripPlanner.plan()` for one pair.
fn plan(
    net: &StreetNetwork,
    planner: Option<&transit::Planner>,
    p: &ItineraryParams,
    o: (f64, f64),
    d: (f64, f64),
    scratch: &mut Vec<u32>,
    via: &mut via::ViaOrders,
) -> Result<Vec<Trip>, RouteError> {
    // a missing coordinate reaches R5 as NaN: no street is found
    if ![o.0, o.1, d.0, d.1].iter().all(|v| v.is_finite()) {
        return Ok(Vec::new());
    }
    let mut trips = Vec::new();
    let direct = direct_trip(net, p, o, d, scratch, via);
    if let Some(planner) = planner {
        if !p.shortest_path || planner.fares.is_some() {
            return planner.mc_plan(o, d, direct, planner.fares.as_ref(), scratch, via);
        }
        match planner.fastest_trip(o, d, scratch, via) {
            Ok(t) => {
                trips.extend(direct);
                trips.extend(t);
            }
            // the pair is planned again with McRAPTOR, from the direct trip
            // on (which the egress search may have changed, see `via`)
            Err(e) if transit::is_fallback(&e) => {
                via.mcraptor_fallback = true;
                let direct = direct_trip(net, p, o, d, scratch, via);
                return planner.mc_plan(o, d, direct, None, scratch, via);
            }
            Err(e) => return Err(e),
        }
    } else {
        trips.extend(direct);
    }
    let limit = p.trip_limit_min() * 60;
    trips.retain(|t| t.sort_duration <= limit);
    // sorted direct first, then by legs and duration (stable); with
    // shortest_path only the first of the fastest is kept
    trips.sort_by_key(|t| (i32::from(!t.direct), t.sort_legs, t.sort_duration));
    if p.shortest_path {
        if let Some(best) = trips.iter().map(|t| t.sort_duration).min() {
            let k = trips
                .iter()
                .position(|t| t.sort_duration == best)
                .expect("min");
            let t = trips.swap_remove(k);
            trips = vec![t];
        }
    }
    // with a fare structure the fare columns are reported, 0 for a trip
    // without public transport
    if p.fare_structure.is_some() {
        for t in &mut trips {
            t.fares.get_or_insert_with(|| (0, vec![0; t.legs.len()]));
        }
    }
    Ok(trips)
}

/// The output of a pair's trips.
fn finish(pair: usize, trips: Vec<Trip>) -> Vec<Itinerary> {
    trips
        .into_iter()
        .enumerate()
        .map(|(k, t)| {
            let total_distance = t.legs.iter().map(|l| l.distance).sum();
            let (total_fare, leg_fares) = match t.fares {
                Some((total, legs)) => (Some(f64::from(total) / 100.0), Some(legs)),
                None => (None, None),
            };
            let metres = |i: usize| t.marked.as_ref().map(|m| m.metres[i]);
            Itinerary {
                pair,
                option: k as u32 + 1,
                departure_s: t.departure,
                departure_time: clock(t.departure),
                total_duration_s: t.duration,
                total_duration: minutes_1dp(t.duration),
                total_distance,
                toll_distance: metres(0),
                ferry_distance: metres(1),
                unpaved_distance: metres(2),
                not_avoided: t.marked.map_or_else(Vec::new, |m| m.not_avoided),
                total_fare,
                legs: t
                    .legs
                    .into_iter()
                    .enumerate()
                    .map(|(k, l)| l.finish(leg_fares.as_ref().map(|f| f[k])))
                    .collect(),
            }
        })
        .collect()
}

/// The optional columns of the legs in the files of
/// [`write_itineraries_csv_with`] and
/// [`write_trip_options_csv_with`](crate::write_trip_options_csv_with), all
/// off by default. Fill it in by changing the fields of
/// `ItineraryColumns::default()`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ItineraryColumns {
    /// Leave out the `geometry` column (the WKT text of
    /// [`ItineraryLeg::wkt`], last).
    pub drop_geometry: bool,
    /// `osm_id_list`, `edge_id_list`, `board_stop_id` and `alight_stop_id`
    /// after `route` (for itineraries routed with
    /// [`ItineraryParams::osm_link_ids`]).
    pub osm_link_ids: bool,
    /// The ride of each leg after `route`: `trip_id`, `pattern`,
    /// `direction_id`, `board_stop_id`, `alight_stop_id`,
    /// `board_stop_sequence` and `alight_stop_sequence` (see the fields of
    /// [`ItineraryLeg`]; `pattern` from 0, the sequences from 1), empty on
    /// street legs. With `osm_link_ids` as well, `osm_id_list` and
    /// `edge_id_list` follow them, and the two stop columns are written
    /// once.
    pub ride_details: bool,
    /// `expected_wait` after `wait`: `true` or `false`
    /// ([`ItineraryLeg::expected_wait`]). For the itineraries routed with
    /// expected waits ([`ItineraryNotes::expected_waits`]).
    pub expected_wait: bool,
    /// Add `toll_distance`, `ferry_distance`, `unpaved_distance` and
    /// `not_avoided` after `route`, those of the whole itinerary on each of
    /// its legs, as the packages do on a network with road features
    /// ([`Network::has_road_features`](crate::Network::has_road_features)).
    /// The features that were not avoided have `;` between them
    /// ([`RoadFeature::names`]). Not in the files of the trip options.
    pub road_features: bool,
}

impl ItineraryColumns {
    fn features_header(&self, s: &mut String) {
        if self.road_features {
            s.push_str(",toll_distance,ferry_distance,unpaved_distance,not_avoided");
        }
    }

    fn features_row(&self, it: &Itinerary, s: &mut String) {
        if self.road_features {
            for metres in [it.toll_distance, it.ferry_distance, it.unpaved_distance] {
                s.push(',');
                if let Some(metres) = metres {
                    s.push_str(&metres.to_string());
                }
            }
            s.push(',');
            s.push_str(&RoadFeature::names(&it.not_avoided));
        }
    }

    /// `,wait[,expected_wait],distance,route`: the names of the columns
    /// from `wait` to `route`.
    pub(crate) fn wait_header(&self, s: &mut String) {
        s.push_str(if self.expected_wait {
            ",wait,expected_wait,distance,route"
        } else {
            ",wait,distance,route"
        });
    }

    /// The value of leg `l` in `expected_wait`, after a comma (nothing
    /// without the column).
    pub(crate) fn wait_row(&self, l: &ItineraryLeg, s: &mut String) {
        if self.expected_wait {
            s.push_str(if l.expected_wait { ",true" } else { ",false" });
        }
    }

    /// The names of the columns after `route`, each after a comma.
    pub(crate) fn header(&self, s: &mut String) {
        if self.ride_details {
            s.push_str(
                ",trip_id,pattern,direction_id,board_stop_id,alight_stop_id,\
                 board_stop_sequence,alight_stop_sequence",
            );
            if self.osm_link_ids {
                s.push_str(",osm_id_list,edge_id_list");
            }
        } else if self.osm_link_ids {
            s.push_str(",osm_id_list,edge_id_list,board_stop_id,alight_stop_id");
        }
        if !self.drop_geometry {
            s.push_str(",geometry");
        }
    }

    /// The values of leg `l` in those columns, each after a comma.
    pub(crate) fn row(&self, l: &ItineraryLeg, s: &mut String) {
        use crate::output::csv_field;
        let mut text = |v: &str| {
            s.push(',');
            csv_field(v, s);
        };
        let number = |v: Option<u32>| v.map_or_else(String::new, |v| v.to_string());
        if self.ride_details {
            text(&l.trip_id);
            text(&number(l.pattern));
            text(&number(l.direction_id.map(u32::from)));
            text(&l.board_stop_id);
            text(&l.alight_stop_id);
            text(&number(l.board_stop_sequence));
            text(&number(l.alight_stop_sequence));
            if self.osm_link_ids {
                text(&l.osm_id_list());
                text(&l.edge_id_list());
            }
        } else if self.osm_link_ids {
            text(&l.osm_id_list());
            text(&l.edge_id_list());
            text(&l.board_stop_id);
            text(&l.alight_stop_id);
        }
        if !self.drop_geometry {
            text(&l.wkt());
        }
    }
}

/// Write itineraries to CSV files (`output_dir`): one file per pair with
/// itineraries, `<dir>/from_<origin id>_to_<destination id>.csv`, with
/// the number formats of [`CsvOutput`](crate::CsvOutput): with `osm_link_ids` (the
/// itineraries routed with it) `osm_id_list`, `edge_id_list`,
/// `board_stop_id` and `alight_stop_id` after `route`, and the `geometry`
/// column (the WKT text of [`ItineraryLeg::wkt`]) last unless
/// `drop_geometry`. `ids`
/// and `points` are those of the pairs given to [`detailed_itineraries`](crate::detailed_itineraries)
/// (`(from_id, to_id)` and `((lat, lon), (lat, lon))`).
///
/// The file names are built from the ids: an id holding a path separator
/// (`/`, `\\`) or NUL (on Windows also `< > : " | ? *` or a control
/// character) is an error of kind `InvalidInput`, before anything is written.
#[allow(clippy::type_complexity)]
pub fn write_itineraries_csv(
    dir: &str,
    ids: &[(String, String)],
    points: &[((f64, f64), (f64, f64))],
    itineraries: &[Vec<Itinerary>],
    drop_geometry: bool,
    osm_link_ids: bool,
) -> std::io::Result<()> {
    let columns = ItineraryColumns {
        drop_geometry,
        osm_link_ids,
        ..ItineraryColumns::default()
    };
    write_itineraries_csv_with(dir, ids, points, itineraries, &columns)
}

/// [`write_itineraries_csv`] with the optional columns of `columns`, the
/// ride of each leg among them ([`ItineraryColumns::ride_details`]).
#[allow(clippy::type_complexity)]
pub fn write_itineraries_csv_with(
    dir: &str,
    ids: &[(String, String)],
    points: &[((f64, f64), (f64, f64))],
    itineraries: &[Vec<Itinerary>],
    columns: &ItineraryColumns,
) -> std::io::Result<()> {
    use crate::output::{csv_field, java_double, LINE_END};
    crate::output::check_file_ids(ids.iter().flat_map(|(a, b)| [a.as_str(), b.as_str()]))
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()))?;
    for (k, its) in itineraries.iter().enumerate() {
        if its.is_empty() {
            continue;
        }
        let (from, to) = (&ids[k].0, &ids[k].1);
        let ((olat, olon), (dlat, dlon)) = points[k];
        let fares = its[0].total_fare.is_some();
        let mut s = String::from(if fares {
            "from_id,from_lat,from_lon,to_id,to_lat,to_lon,option,departure_time,\
             total_duration,total_distance,total_fare,segment,mode,cumulative_fare,\
             segment_duration"
        } else {
            "from_id,from_lat,from_lon,to_id,to_lat,to_lon,option,departure_time,\
             total_duration,total_distance,segment,mode,segment_duration"
        });
        columns.wait_header(&mut s);
        columns.features_header(&mut s);
        columns.header(&mut s);
        s.push_str(LINE_END);
        for it in its {
            for (j, l) in it.legs.iter().enumerate() {
                csv_field(from, &mut s);
                for v in [olat, olon] {
                    s.push(',');
                    java_double(v, &mut s);
                }
                s.push(',');
                csv_field(to, &mut s);
                for v in [dlat, dlon] {
                    s.push(',');
                    java_double(v, &mut s);
                }
                s.push_str(&format!(",{},", it.option));
                csv_field(&it.departure_time, &mut s);
                s.push(',');
                java_double(it.total_duration, &mut s);
                s.push_str(&format!(",{},", it.total_distance));
                if let Some(f) = it.total_fare {
                    java_double(f, &mut s);
                    s.push(',');
                }
                s.push_str(&format!("{},", j + 1));
                csv_field(&l.mode, &mut s);
                if let Some(f) = l.cumulative_fare {
                    s.push(',');
                    java_double(f, &mut s);
                }
                for v in [l.segment_duration, l.wait] {
                    s.push(',');
                    java_double(v, &mut s);
                }
                columns.wait_row(l, &mut s);
                s.push_str(&format!(",{},", l.distance));
                csv_field(&l.route, &mut s);
                columns.features_row(it, &mut s);
                columns.row(l, &mut s);
                s.push_str(LINE_END);
            }
        }
        std::fs::write(format!("{dir}/from_{from}_to_{to}.csv"), s)?;
    }
    Ok(())
}
