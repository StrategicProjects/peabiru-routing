//! A table of demand loaded on the public transport network
//! ([`assign_demand`](crate::assign_demand)): passengers per pattern and
//! pair of consecutive stops, boardings, alightings and transfers per
//! stop, totals per route, and what became of the demand of each pair.
//!
//! The trips of a pair are spread evenly over the departure minutes of the
//! window, and those of a minute all take the fastest trip of that minute:
//! the trip the expanded travel-time matrix reports for it (range RAPTOR
//! from the origin, one search per origin for all its destinations). On a
//! network with frequency-based trips the search has no random draws: a
//! vehicle of such a trip is boarded at its expected time, as
//! `trip_options()` boards it.
//!
//! Each origin is worked out on its own (the weight of every distinct
//! sequence of rides its trips take), and the origins are added to the
//! tables one after another in the order they were given, so the sums do
//! not depend on the number of threads.

use crate::street::router::worker_threads;
use crate::street::{Mode, StreetNetwork};
use crate::transit::expanded::{Context, MinuteTrip, OriginScratch};
use crate::transit::layer::Pattern;
use crate::transit::matrix::{weekday, TransitData, TransitParams};
use crate::transit::raptor::Leg;
use crate::{CancelToken, RouteError, TransitLayer, TransitMode};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

/// How [`assign_demand`](crate::assign_demand) chooses the trips the
/// demand rides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum AssignMethod {
    /// All or nothing per departure minute: the trips of a pair are spread
    /// evenly over the departure minutes of the window, and those of a
    /// minute all take the fastest trip of that minute. Lines share the
    /// demand of a pair only as far as each is the fastest at some minute;
    /// vehicles have no capacity, and travel times do not depend on the
    /// loads.
    #[default]
    Shortest,
    /// Optimal strategies on the service of the window seen as lines with
    /// frequencies: each pattern with departures in the window is a line
    /// with a frequency (its departures over the length of the window)
    /// and the mean times of those departures between its stops. At each
    /// stop a traveller boards the first vehicle to come of a set of
    /// attractive lines, the set that makes the expected time to the
    /// destination least, and the passengers at the stop are shared among
    /// those lines in proportion to their frequencies. All the trips of a
    /// pair follow one strategy; vehicles have no capacity, and travel
    /// times do not depend on the loads.
    ///
    /// H. Spiess and M. Florian (1989), "Optimal strategies: a new
    /// assignment model for transit networks", Transportation Research
    /// Part B 23(2), 83-102, <https://doi.org/10.1016/0191-2615(89)90034-9>.
    FrequencyShare,
}

/// Parameters of [`assign_demand`](crate::assign_demand): those of the
/// public transport search of
/// [`expanded_travel_time_matrix`](crate::expanded_travel_time_matrix)
/// (see the fields of the same name of
/// [`TransitParams`](crate::TransitParams)), without random draws.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AssignParams {
    /// How the trips are chosen.
    pub method: AssignMethod,
    /// Service date `yyyymmdd`; there is no default date (0 is refused).
    pub date: u32,
    /// Start of the departure window, seconds after midnight of `date`.
    pub departure_time: i32,
    /// Departure window in minutes (default 60): the trips of each pair
    /// are spread evenly over the minutes of `[departure_time,
    /// departure_time + time_window)`.
    pub time_window: i32,
    /// Longest walk in minutes at each end of a trip and in each transfer
    /// (default 120).
    pub max_walk_time: i32,
    /// Trip limit in whole minutes (default 120).
    pub max_trip_duration: i32,
    /// Walking speed, km/h (default 3.6).
    pub walk_speed: f64,
    /// The street mode that reaches public transport, also the mode of the
    /// trip without it (default [`Mode::Walk`]).
    pub mode: Mode,
    /// The street mode from public transport to the destinations (default
    /// [`Mode::Walk`]).
    pub egress_mode: Mode,
    /// Cycling speed, km/h (default 12).
    pub bike_speed: f64,
    /// Highest level of traffic stress a cyclist rides on, 1 to 4
    /// (default 2).
    pub max_lts: i32,
    /// Longest bicycle access or egress in minutes (default 120).
    pub max_bike_time: i32,
    /// Longest car access or egress in minutes (default 120).
    pub max_car_time: i32,
    /// Most vehicles boarded in one trip (default 3). With
    /// [`AssignMethod::FrequencyShare`] at most 8.
    pub max_rides: usize,
    /// Of [`AssignMethod::FrequencyShare`]: the expected wait for the
    /// first vehicle of lines that together pass every `h` seconds is
    /// `wait_factor * h` (after the 60 s of every boarding). The default
    /// 0.5 is that of vehicles evenly spaced and travellers who reach the
    /// stop at any moment; 1 is that of vehicles that come at random. It
    /// must be positive, and must be left at 0.5 with
    /// [`AssignMethod::Shortest`], which reads the timetable.
    pub wait_factor: f64,
    /// Also the table of the load of each trip
    /// ([`DemandAssignment::trips`]), only with [`AssignMethod::Shortest`]
    /// (default `false`). It changes none of the other tables.
    pub by_trip: bool,
    /// The capacity of the vehicles (default `None`): with it, the tables
    /// of segments, trips and routes have the capacity offered and the
    /// load against it ([`AssignedSegments::capacity`],
    /// [`AssignedTrips::capacity`], [`AssignedRoutes::max_load_factor`]).
    /// It changes nothing in where the demand goes: the loads are those of
    /// travellers who all find room, and a load factor above 1 says where
    /// they would not fit. Without it, those columns are `None` and no work
    /// is spent on them.
    pub capacity: Option<VehicleCapacity>,
    /// The capacity as a limit, only with [`AssignMethod::Shortest`] and
    /// [`AssignParams::capacity`] (default `false`): a traveller who does
    /// not fit in a vehicle is left at the stop, and waits for a later
    /// vehicle or goes another way, worked out again from that stop at that
    /// time; those who then cannot arrive within `max_trip_duration` are
    /// not served. Passengers on board keep their places; at a stop the
    /// room left goes to those who reached the stop first, and those who
    /// reached it at the same time share it in proportion. A trip of the
    /// timetable is one vehicle; the vehicles of a frequency period are
    /// counted one per headway, and a passenger boarded at an expected time
    /// is on the vehicle of the headway it falls in. A traveller never
    /// boards a vehicle that has refused it, and does not foresee crowding:
    /// the trip worked out again is the fastest by the timetable. Vehicles
    /// without a capacity have no limit.
    ///
    /// The tables then have the loads that fit
    /// (`load_factor <= 1` up to floating point), and the boardings
    /// refused ([`AssignedStops::denied_boardings`] and the columns of the
    /// same name of the other tables, [`AssignedPairs::not_served`],
    /// [`AssignedPairs::extra_time`]). When no boarding is refused they are
    /// exactly the tables without the limit, with those columns at 0 (the
    /// vehicles of frequency periods are counted the same way in both).
    pub capacity_limit: bool,
    /// The public transport modes to ride (default: all of them); it must
    /// not be empty.
    pub transit_modes: Vec<TransitMode>,
    /// Worker threads; 0 means all cores. The tables do not depend on it.
    pub n_threads: usize,
    /// Stops the computation when cancelled (see [`CancelToken`]).
    pub cancel: CancelToken,
}

impl Default for AssignParams {
    fn default() -> Self {
        let t = TransitParams::default();
        AssignParams {
            method: AssignMethod::default(),
            date: t.date,
            departure_time: t.departure_time,
            time_window: 60,
            max_walk_time: t.max_walk_time,
            max_trip_duration: t.max_trip_duration,
            walk_speed: t.walk_speed,
            mode: t.mode,
            egress_mode: t.egress_mode,
            bike_speed: t.bike_speed,
            max_lts: t.max_lts,
            max_bike_time: t.max_bike_time,
            max_car_time: t.max_car_time,
            max_rides: t.max_rides,
            wait_factor: 0.5,
            by_trip: false,
            capacity: None,
            capacity_limit: false,
            transit_modes: t.transit_modes,
            n_threads: t.n_threads,
            cancel: CancelToken::default(),
        }
    }
}

impl AssignParams {
    /// The parameters of the search.
    fn transit(&self) -> TransitParams {
        TransitParams {
            date: self.date,
            departure_time: self.departure_time,
            time_window: self.time_window,
            max_walk_time: self.max_walk_time,
            max_trip_duration: self.max_trip_duration,
            walk_speed: self.walk_speed,
            mode: self.mode,
            egress_mode: self.egress_mode,
            bike_speed: self.bike_speed,
            max_lts: self.max_lts,
            max_bike_time: self.max_bike_time,
            max_car_time: self.max_car_time,
            max_rides: self.max_rides,
            transit_modes: self.transit_modes.clone(),
            draws_per_minute: 1,
            seed: None,
            n_threads: self.n_threads,
            cancel: self.cancel.clone(),
            ..TransitParams::default()
        }
    }
}

/// The tables of [`assign_demand`](crate::assign_demand). Passengers are
/// in the unit of the demand (trips in the window), and they add up: for
/// each pair, `assigned + direct + unassigned` is its `trips`; the
/// `first_boardings` of all stops are the `assigned` of all pairs; along a
/// pattern, the load after a stop is the load before it plus those who
/// board there less those who alight (up to floating point).
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct DemandAssignment {
    /// The load of each pattern between consecutive stops.
    pub segments: AssignedSegments,
    /// Boardings, alightings and transfers per stop.
    pub stops: AssignedStops,
    /// Totals per route and direction.
    pub routes: AssignedRoutes,
    /// What became of the demand of each pair.
    pub pairs: AssignedPairs,
    /// The load of each trip, with [`AssignParams::by_trip`]; `None`
    /// without it.
    pub trips: Option<AssignedTrips>,
}

/// The loads of [`DemandAssignment`]: one row per pattern and pair of
/// consecutive stops of it with passengers, by pattern and position. The
/// rows join to those of [`PatternStops`](crate::PatternStops) by
/// `pattern` and `stop_sequence`.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct AssignedSegments {
    /// The pattern's index, from 0, as in
    /// [`PatternRows::pattern`](crate::PatternRows::pattern).
    pub pattern: Vec<u32>,
    /// GTFS `route_id` of the pattern, as in the feed (not prefixed).
    pub route_id: Vec<String>,
    /// GTFS `direction_id` of the pattern's trips, as
    /// [`PatternRows::direction_id`](crate::PatternRows::direction_id).
    pub direction_id: Vec<Option<u8>>,
    /// The position in the pattern of the stop the segment starts at, from
    /// 1 ([`PatternStops::stop_sequence`](crate::PatternStops::stop_sequence));
    /// it ends at the next one.
    pub stop_sequence: Vec<u32>,
    /// The stops the segment runs between, `feed_id:stop_id`.
    pub from_stop_id: Vec<String>,
    #[allow(missing_docs)]
    pub to_stop_id: Vec<String>,
    /// Passengers on board between the two stops, all departures of the
    /// window together.
    pub load: Vec<f64>,
    /// With [`AssignParams::capacity`] (else `None`): the passengers the
    /// vehicles that carry the load can carry, vehicle capacity times the
    /// vehicles; `None` in a row where a vehicle has no capacity.
    ///
    /// With [`AssignMethod::Shortest`] the vehicles are those of the
    /// pattern that leave `from_stop_id` from the first to the last that
    /// carries passengers on the segment, both included (the passengers of
    /// the window's minutes ride vehicles that leave up to
    /// `max_trip_duration` later, so the vehicles that leave in the window
    /// are not the ones that carry them): each trip of the timetable that
    /// leaves the stop then is one vehicle, those without passengers
    /// included. The vehicles of a period of a frequency-based trip are
    /// one per headway from the start of the period, and a passenger
    /// boarded at an expected time is on the vehicle of the headway its
    /// start (boarding time less the time of the trip at the stop) falls
    /// in: a period with passengers on the segment counts its vehicles from
    /// the first to the last with passengers there, those in between
    /// included, a whole number (the same with and without
    /// [`AssignParams::capacity_limit`]). With [`AssignMethod::FrequencyShare`] they are the
    /// departures of the line in the window, as the method counts them
    /// (a trip of the timetable that leaves its first stop in the window
    /// is one; a period of a frequency-based trip, the seconds of it
    /// inside the window over the headway), the same on every segment of
    /// the pattern.
    pub capacity: Option<Vec<Option<f64>>>,
    /// `load / capacity`, with [`AssignParams::capacity`].
    pub load_factor: Option<Vec<Option<f64>>>,
    /// With [`AssignParams::capacity_limit`] (else `None`): the boardings
    /// the vehicles of the pattern that leave `from_stop_id` refused, for
    /// lack of room; a traveller refused twice counts twice. With the limit
    /// the table also has a row, with no load, where boardings were refused
    /// and nobody rode.
    pub denied_boardings: Option<Vec<f64>>,
    /// With [`AssignParams::capacity_limit`] (else `None`): the travellers
    /// refused at the boarding of the segment, each counted once however
    /// many vehicles of the pattern refused it there (`<=
    /// denied_boardings`, equal where nobody was refused twice).
    pub denied_travellers: Option<Vec<f64>>,
}

/// The loads of each trip of [`DemandAssignment`]
/// ([`AssignParams::by_trip`]): one row per trip and pair of consecutive
/// stops of its pattern with passengers, by pattern, trip (in the order of
/// [`PatternTrips`](crate::PatternTrips)), period and position. Added up
/// over the trips, the loads are those of [`AssignedSegments`] (up to
/// floating point).
///
/// A trip of the timetable is one vehicle, and its row is that vehicle's
/// load. A frequency-based trip is a template that vehicles repeat during
/// the periods of `frequencies.txt`, and the search boards it at expected
/// times rather than on a given vehicle: its rows are per period
/// (`frequency_start`), all the vehicles of the period that the window's
/// trips ride together. The ride of a passenger is put on the first trip
/// of its pattern (and period) that runs on the date with its times, the
/// rule of the ride details of itineraries.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct AssignedTrips {
    /// The pattern's index, from 0.
    pub pattern: Vec<u32>,
    /// GTFS `route_id` of the pattern, as in the feed (not prefixed).
    pub route_id: Vec<String>,
    /// GTFS `direction_id` of the trip, as
    /// [`PatternTrips::direction_id`](crate::PatternTrips::direction_id).
    pub direction_id: Vec<Option<u8>>,
    /// GTFS `trip_id`, as in the feed (not prefixed): a trip is named by
    /// `pattern` and `trip_id` together, as in
    /// [`PatternTrips`](crate::PatternTrips).
    pub trip_id: Vec<String>,
    /// For a frequency-based trip, the start of the period, seconds after
    /// midnight (as [`PatternFrequencies::start`](crate::PatternFrequencies::start));
    /// `None` for a trip of the timetable.
    pub frequency_start: Vec<Option<i32>>,
    /// The position in the pattern of the stop the segment starts at, from
    /// 1, as in [`AssignedSegments::stop_sequence`].
    pub stop_sequence: Vec<u32>,
    /// The stops the segment runs between, `feed_id:stop_id`.
    pub from_stop_id: Vec<String>,
    #[allow(missing_docs)]
    pub to_stop_id: Vec<String>,
    /// When the trip leaves `from_stop_id`: its departure in
    /// [`PatternStopTimes`](crate::PatternStopTimes), seconds after
    /// midnight of the service day or, for a frequency-based trip,
    /// seconds after the start of each vehicle.
    pub departure: Vec<i32>,
    /// Passengers on board between the two stops: for a frequency-based
    /// trip, on all the vehicles of the period together.
    pub load: Vec<f64>,
    /// With [`AssignParams::capacity`] (else `None`): the capacity of the
    /// vehicle of a trip of the timetable or, for a period of a
    /// frequency-based trip, vehicle capacity times the vehicles of the
    /// period from the first to the last that carry passengers on the
    /// segment, counted one per headway from the start of the period as in
    /// [`AssignedSegments::capacity`]; `None` for a trip without capacity.
    pub capacity: Option<Vec<Option<f64>>>,
    /// `load / capacity`, with [`AssignParams::capacity`]: for a trip of
    /// the timetable, the load of its vehicle against its capacity.
    pub load_factor: Option<Vec<Option<f64>>>,
    /// With [`AssignParams::capacity_limit`] (else `None`): the boardings
    /// the trip (for a frequency-based trip, the vehicles of the period)
    /// refused at `from_stop_id`, as
    /// [`AssignedSegments::denied_boardings`].
    pub denied_boardings: Option<Vec<f64>>,
    /// With [`AssignParams::capacity_limit`] (else `None`): the travellers
    /// the trip (the vehicles of the period) refused at `from_stop_id`,
    /// each counted once however many of its vehicles refused it there.
    pub denied_travellers: Option<Vec<f64>>,
}

/// The stops of [`DemandAssignment`]: one row per stop where someone
/// boards or alights, in the order of the stops of the network
/// ([`TransitStops`](crate::TransitStops)).
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct AssignedStops {
    /// The stop, `feed_id:stop_id`.
    pub stop_id: Vec<String>,
    /// Passengers who board a vehicle at the stop.
    pub boardings: Vec<f64>,
    /// Passengers who leave a vehicle at the stop.
    pub alightings: Vec<f64>,
    /// The boardings that follow another ride (at this stop or, after a
    /// walk, at another).
    pub transfers_in: Vec<f64>,
    /// The boardings of the first ride of a trip: `boardings -
    /// transfers_in`, added up on its own.
    pub first_boardings: Vec<f64>,
    /// With [`AssignParams::capacity_limit`] (else `None`): the boardings
    /// refused at the stop for lack of room (a traveller refused twice
    /// counts twice), not among `boardings`. With the limit the table also
    /// has a row for a stop where boardings were refused and nobody boarded
    /// or alighted.
    pub denied_boardings: Option<Vec<f64>>,
    /// With [`AssignParams::capacity_limit`] (else `None`): the travellers
    /// refused at the stop, each counted once however many vehicles refused
    /// it there (`<= denied_boardings`, equal where nobody was refused
    /// twice). A traveller refused at two stops counts at both, and once in
    /// [`AssignedPairs::denied`]: added up over the stops, this is
    /// `pairs.denied` added up plus, for each traveller, the stops after
    /// the first where it was refused.
    pub denied_travellers: Option<Vec<f64>>,
}

/// The routes of [`DemandAssignment`]: one row per route and direction
/// with boardings, routes in the order of the network, directions 0, 1 and
/// then none. The direction is that of the pattern
/// ([`PatternRows::direction_id`](crate::PatternRows::direction_id)), and
/// routes of two feeds with the same id are separate rows.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct AssignedRoutes {
    /// GTFS `route_id`, as in the feed (not prefixed).
    pub route_id: Vec<String>,
    /// GTFS `direction_id`, `None` for the patterns without one.
    pub direction_id: Vec<Option<u8>>,
    /// Passengers who board a vehicle of the route.
    pub boardings: Vec<f64>,
    /// Passengers times the kilometres they ride: each load times the
    /// length of its segment
    /// ([`PatternStops::shape_dist`](crate::PatternStops::shape_dist)).
    /// `None` when a pattern with passengers cannot be measured.
    pub passenger_km: Vec<Option<f64>>,
    /// Passengers times the hours they ride, from boarding to alighting.
    pub passenger_hours: Vec<f64>,
    /// The largest load between two consecutive stops, the patterns of the
    /// row added up where they run between the same two stops.
    pub max_load: Vec<f64>,
    /// The two stops of `max_load` (`feed_id:stop_id`); of equal loads,
    /// the pair met first by pattern and position.
    pub max_load_from_stop_id: Vec<String>,
    #[allow(missing_docs)]
    pub max_load_to_stop_id: Vec<String>,
    /// With [`AssignParams::capacity`] (else `None`): the largest load
    /// factor between two consecutive stops, the loads and the capacities
    /// ([`AssignedSegments::capacity`]) of the patterns of the row added up
    /// where they run between the same two stops; `None` in a row without
    /// capacity.
    pub max_load_factor: Option<Vec<Option<f64>>>,
    /// The two stops of `max_load_factor`; of equal load factors, the pair
    /// met first by pattern and position.
    pub max_load_factor_from_stop_id: Option<Vec<Option<String>>>,
    #[allow(missing_docs)]
    pub max_load_factor_to_stop_id: Option<Vec<Option<String>>>,
    /// With [`AssignParams::capacity_limit`] (else `None`): the boardings
    /// the vehicles of the row refused.
    pub denied_boardings: Option<Vec<f64>>,
    /// With [`AssignParams::capacity_limit`] (else `None`): the travellers
    /// refused at least once by the vehicles of the row, each counted once
    /// however many times and at however many stops they refused it.
    pub denied_travellers: Option<Vec<f64>>,
}

/// The pairs of [`DemandAssignment`]: one row per row of the demand, in
/// its order.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct AssignedPairs {
    /// Indices of the origin and of the destination, as given.
    pub origin: Vec<u32>,
    #[allow(missing_docs)]
    pub destination: Vec<u32>,
    /// The demand of the pair, as given.
    pub trips: Vec<f64>,
    /// The trips loaded on public transport: those of the departure
    /// minutes whose fastest trip rides at least one vehicle. With
    /// [`AssignMethod::FrequencyShare`] the trips of a pair are not
    /// spread over minutes: all of them are assigned, direct or
    /// unassigned.
    pub assigned: Vec<f64>,
    /// The trips of the minutes whose fastest trip uses no public
    /// transport (the access mode all the way): they load nothing.
    pub direct: Vec<f64>,
    /// The trips of the minutes without a trip within the limits.
    pub unassigned: Vec<f64>,
    /// Mean door-to-door minutes of the assigned trips; `None` when none
    /// is assigned, as the four columns after it. With
    /// [`AssignMethod::FrequencyShare`] this and the four columns after
    /// it are the expected values of the strategy of the pair.
    pub travel_time: Vec<Option<f64>>,
    /// Mean number of vehicles boarded.
    pub rides: Vec<Option<f64>>,
    /// Mean minutes waiting at stops, the first boarding included.
    pub wait_time: Vec<Option<f64>>,
    /// Mean minutes on the streets: to the first stop, between stops and
    /// from the last stop (by the access and egress modes).
    pub walk_time: Vec<Option<f64>>,
    /// Mean minutes in vehicles; `travel_time` is the sum of the three.
    ///
    /// With [`AssignParams::capacity_limit`], `travel_time` and the four
    /// columns before this are the means of the trips served, as travelled
    /// (the waits for a vehicle with room in `wait_time`).
    pub ride_time: Vec<Option<f64>>,
    /// With [`AssignParams::capacity_limit`] (else `None`): the assigned
    /// trips refused boarding at least once.
    pub denied: Option<Vec<f64>>,
    /// With [`AssignParams::capacity_limit`] (else `None`): the assigned
    /// trips that, refused boarding, could not arrive within
    /// `max_trip_duration`; the others of `assigned` are served.
    pub not_served: Option<Vec<f64>>,
    /// With [`AssignParams::capacity_limit`] (else `None`): mean minutes the
    /// trips served took beyond their trip without the limit (0 for those
    /// never refused); `None` in a row where no trip is served.
    pub extra_time: Option<Vec<Option<f64>>>,
}

/// The demand, checked and grouped by origin.
struct Plan {
    /// Destinations with demand, ascending: the destinations of the search.
    dests: Vec<u32>,
    /// Origins with demand, ascending.
    origins: Vec<u32>,
    /// Per origin of `origins`: `(index into dests, demand row)`, by
    /// destination.
    wanted: Vec<Vec<(u32, u32)>>,
}

impl Plan {
    fn new(
        n_origins: usize,
        n_destinations: usize,
        demand: &[(u32, u32, f64)],
    ) -> Result<Plan, RouteError> {
        let bad = |msg: String| Err(RouteError::Invalid(msg));
        if demand.len() > u32::MAX as usize {
            return bad("the demand has too many rows".into());
        }
        let mut seen: HashSet<(u32, u32)> = HashSet::with_capacity(demand.len());
        let mut dest_used = vec![false; n_destinations];
        let mut by_origin: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
        for (row, &(o, d, trips)) in demand.iter().enumerate() {
            if o as usize >= n_origins || d as usize >= n_destinations {
                return bad(format!(
                    "demand row {}: origin {o} or destination {d} is not one of the {n_origins} \
                     origins and {n_destinations} destinations",
                    row + 1
                ));
            }
            if !(trips.is_finite() && trips >= 0.0) {
                return bad(format!(
                    "demand row {}: trips must be a number that is not negative, got {trips}",
                    row + 1
                ));
            }
            if !seen.insert((o, d)) {
                return bad(format!(
                    "demand row {}: the pair of origin {o} and destination {d} is in the demand \
                     more than once",
                    row + 1
                ));
            }
            if trips > 0.0 {
                dest_used[d as usize] = true;
                by_origin.entry(o).or_default().push((d, row as u32));
            }
        }
        let dests: Vec<u32> = (0..n_destinations as u32)
            .filter(|&d| dest_used[d as usize])
            .collect();
        let mut slot = vec![u32::MAX; n_destinations];
        for (k, &d) in dests.iter().enumerate() {
            slot[d as usize] = k as u32;
        }
        let mut origins = Vec::with_capacity(by_origin.len());
        let mut wanted = Vec::with_capacity(by_origin.len());
        for (o, mut list) in by_origin {
            for e in &mut list {
                e.0 = slot[e.0 as usize];
            }
            list.sort_unstable();
            origins.push(o);
            wanted.push(list);
        }
        Ok(Plan {
            dests,
            origins,
            wanted,
        })
    }
}

/// The trips of `minutes` of the `window` departure minutes of a pair with
/// `trips`: all of them exactly when every minute is counted.
fn minutes_share(trips: f64, minutes: u32, window: usize) -> f64 {
    if minutes as usize == window {
        trips
    } else {
        trips * f64::from(minutes) / window as f64
    }
}

/// One ride of a trip in the terms of the tables: positions in the
/// pattern, from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ride {
    pub(crate) pattern: u32,
    pub(crate) board_pos: u32,
    pub(crate) alight_pos: u32,
    pub(crate) ride_time: i32,
}

/// No frequency period: a ride of a trip of the timetable.
const NO_PERIOD: u32 = u32::MAX;

/// One ride of a trip on a given trip of its pattern (an index into its
/// trips) and, for a frequency-based trip, period (an index into its
/// frequencies, else [`NO_PERIOD`]); positions from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TripRide {
    pub(crate) pattern: u32,
    pub(crate) trip: u32,
    pub(crate) period: u32,
    pub(crate) board_pos: u32,
    pub(crate) alight_pos: u32,
}

/// Whether a vehicle of frequency period `f` that starts at `start` is one
/// the search boards: a scheduled departure of a period with
/// `exact_times`, else an expected one, half a headway or more after the
/// start of the period (see `crate::options::search::frequency_board`).
fn boards_in_period(f: &crate::transit::layer::FrequencyEntry, start: i32) -> bool {
    if f.start == crate::gtfs::jparse::INT_MISSING
        || f.end == crate::gtfs::jparse::INT_MISSING
        || f.headway <= 0
    {
        return false;
    }
    let (s, e, h, t) = (
        i64::from(f.start),
        i64::from(f.end),
        i64::from(f.headway),
        i64::from(start),
    );
    if f.exact {
        s <= t && t < e && (t - s) % h == 0
    } else {
        s + h / 2 <= t && t <= e
    }
}

/// What became of one departure minute of a pair, for the tests.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum MinuteChoice {
    Unassigned,
    Direct,
    /// Seconds of access, waiting, riding, walking between stops, egress
    /// and in all, and the rides.
    Transit {
        access: i32,
        wait: i32,
        ride: i32,
        transfer: i32,
        egress: i32,
        total: i32,
        rides: Vec<Ride>,
    },
}

/// The sums of one pair over its departure minutes (seconds, and counts
/// of minutes and of rides): whole numbers, so their order does not matter.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct PairSums {
    row: u32,
    assigned: u32,
    direct: u32,
    unassigned: u32,
    total: i64,
    wait: i64,
    street: i64,
    ride: i64,
    rides: i64,
}

/// What one origin loads: its distinct sequences of rides, each with the
/// passengers that take it, in the order its destinations and minutes met
/// them.
#[derive(Default, Debug, PartialEq)]
struct OriginLoad {
    pairs: Vec<PairSums>,
    rides: Vec<Ride>,
    /// `(range of rides, passengers)`.
    paths: Vec<(u32, u32, f64)>,
    /// With the table of trips: the same passengers on the trips they
    /// ride, `(range of trip_rides, passengers)`.
    trip_rides: Vec<TripRide>,
    trip_paths: Vec<(u32, u32, f64)>,
    /// With the capacity: per entry of `trip_rides`, the earliest and the
    /// latest start of the vehicles of a frequency period boarded (seconds
    /// after the start of the template); not read for a trip of the
    /// timetable.
    trip_spans: Vec<(i32, i32)>,
    /// With the limit: every departure minute of its pairs with a trip by
    /// public transport, in the order its destinations and minutes met them.
    travellers: Vec<limit::Traveller>,
}

/// A worker's buffers.
#[derive(Default)]
struct Scratch {
    search: OriginScratch,
    /// Per destination of the search, the entry of the origin's list, or
    /// `u32::MAX`.
    want: Vec<u32>,
    /// Per path of the search, its entry in `OriginLoad::paths`.
    slot: Vec<u32>,
    /// Per path of the search, its entry in `OriginLoad::trip_paths`.
    trip_slot: Vec<u32>,
    touched: Vec<u32>,
}

/// What every origin shares.
struct Assigner<'a> {
    ctx: &'a Context<'a>,
    layer: &'a TransitLayer,
    active: Vec<bool>,
    plan: &'a Plan,
    demand: &'a [(u32, u32, f64)],
    time_window: usize,
    max_trip_duration: i32,
    /// The first departure, seconds after midnight.
    departure: i32,
    /// The trip each ride is on (the table of trips, the capacity).
    by_trip: bool,
    /// When the vehicles of frequency periods are boarded (the capacity).
    spans: bool,
    /// Every departure minute with its rides (the limit).
    limit: bool,
}

impl Assigner<'_> {
    /// The trip of its pattern (and period) a ride is on: the first of the
    /// pattern's trips running on the date with the ride's times at its
    /// stops or, for a frequency-based trip, with its ride time and a
    /// period with a vehicle the search boards at the ride's boarding time
    /// (the first such period).
    fn trip_ride(&self, leg: &Leg, ride: &Ride) -> Result<TripRide, String> {
        let pat: &Pattern = &self.layer.patterns[leg.pattern as usize];
        let (i, j) = (ride.board_pos as usize, ride.alight_pos as usize);
        let alight_time = leg.board_time.wrapping_add(leg.ride_time);
        for (t, trip) in pat.trips.iter().enumerate() {
            if !self
                .active
                .get(trip.service as usize)
                .copied()
                .unwrap_or(false)
            {
                continue;
            }
            let (Some(&dep), Some(&arr)) = (trip.departures.get(i), trip.arrivals.get(j)) else {
                continue;
            };
            let on = |period: u32| TripRide {
                pattern: leg.pattern,
                trip: t as u32,
                period,
                board_pos: ride.board_pos,
                alight_pos: ride.alight_pos,
            };
            if trip.is_frequency() {
                if arr.wrapping_sub(dep) != leg.ride_time {
                    continue;
                }
                let start = leg.board_time.wrapping_sub(dep);
                if let Some(e) = trip
                    .frequencies
                    .iter()
                    .position(|f| boards_in_period(f, start))
                {
                    return Ok(on(e as u32));
                }
            } else if dep == leg.board_time && arr == alight_time {
                return Ok(on(NO_PERIOD));
            }
        }
        Err("a ride that no running trip of its pattern makes".into())
    }

    /// The positions in its pattern of a ride between two stops: the only
    /// pair of positions of those stops or, in a pattern that calls at one
    /// of them more than once, the first pair a running trip rides in that
    /// time.
    fn ride(&self, leg: &Leg) -> Result<Ride, String> {
        let pat: &Pattern = &self.layer.patterns[leg.pattern as usize];
        let ride = |i: usize, j: usize| Ride {
            pattern: leg.pattern,
            board_pos: i as u32,
            alight_pos: j as u32,
            ride_time: leg.ride_time,
        };
        let mut found: Option<(usize, usize)> = None;
        let mut several = false;
        for (i, &s) in pat.stops.iter().enumerate() {
            if s != leg.board_stop {
                continue;
            }
            for (j, &t) in pat.stops.iter().enumerate().skip(i + 1) {
                if t == leg.alight_stop {
                    several |= found.is_some();
                    found.get_or_insert((i, j));
                }
            }
        }
        let Some((i, j)) = found else {
            return Err("a ride between stops that are not of its pattern".into());
        };
        if !several {
            return Ok(ride(i, j));
        }
        let alight_time = leg.board_time.wrapping_add(leg.ride_time);
        for (i, &s) in pat.stops.iter().enumerate() {
            if s != leg.board_stop {
                continue;
            }
            for (j, &t) in pat.stops.iter().enumerate().skip(i + 1) {
                if t != leg.alight_stop {
                    continue;
                }
                let rides = pat.trips.iter().any(|trip| {
                    if !self
                        .active
                        .get(trip.service as usize)
                        .copied()
                        .unwrap_or(false)
                    {
                        return false;
                    }
                    let (Some(&dep), Some(&arr)) = (trip.departures.get(i), trip.arrivals.get(j))
                    else {
                        return false;
                    };
                    if trip.is_frequency() {
                        arr.wrapping_sub(dep) == leg.ride_time
                    } else {
                        dep == leg.board_time && arr == alight_time
                    }
                });
                if rides {
                    return Ok(ride(i, j));
                }
            }
        }
        Err("a ride that no running trip of its pattern makes".into())
    }

    /// The load of origin `k` of the plan; with `trace`, also what became
    /// of each minute of each of its pairs `(demand row, minute)`.
    fn origin(
        &self,
        k: usize,
        origins: &[(f64, f64)],
        sc: &mut Scratch,
        mut trace: Option<&mut Vec<(u32, u32, MinuteChoice)>>,
    ) -> Result<OriginLoad, String> {
        let list = &self.plan.wanted[k];
        let (lat, lon) = origins[self.plan.origins[k] as usize];
        let tw = self.time_window;
        let mut out = OriginLoad::default();
        // every pair starts with no trip at any minute
        out.pairs.extend(list.iter().map(|&(_, row)| PairSums {
            row,
            unassigned: tw as u32,
            ..PairSums::default()
        }));
        sc.want.clear();
        sc.want.resize(self.plan.dests.len(), u32::MAX);
        for (e, &(d, _)) in list.iter().enumerate() {
            sc.want[d as usize] = e as u32;
        }
        let Scratch {
            search,
            want,
            slot,
            trip_slot,
            touched,
        } = sc;
        let want = &*want;
        let result = self.ctx.origin_paths(
            lat,
            lon,
            search,
            |j| want[j] != u32::MAX,
            |j, rec| {
                let e = want[j] as usize;
                let row = list[e].1;
                let trips = self.demand[row as usize].2;
                let mut sums = PairSums {
                    row,
                    ..PairSums::default()
                };
                // consecutive minutes on the same rides are added at once:
                // `(entry of out.paths, minutes)`
                let mut run: (u32, u32) = (u32::MAX, 0);
                // the same on the trips, with the table of trips
                let mut trip_run: (u32, u32) = (u32::MAX, 0);
                let flush = |paths: &mut Vec<(u32, u32, f64)>, run: (u32, u32)| {
                    if run.1 > 0 {
                        paths[run.0 as usize].2 += minutes_share(trips, run.1, tw);
                    }
                };
                for minute in 0..tw {
                    let choice = match rec.minute_trip(minute, self.max_trip_duration)? {
                        MinuteTrip::None => {
                            sums.unassigned += 1;
                            MinuteChoice::Unassigned
                        }
                        MinuteTrip::Direct => {
                            sums.direct += 1;
                            MinuteChoice::Direct
                        }
                        MinuteTrip::Transit {
                            path,
                            legs,
                            access,
                            wait,
                            ride,
                            transfer,
                            egress,
                            total,
                        } => {
                            sums.assigned += 1;
                            sums.total += i64::from(total);
                            sums.wait += i64::from(wait);
                            sums.street +=
                                i64::from(access) + i64::from(transfer) + i64::from(egress);
                            sums.ride += i64::from(ride);
                            sums.rides += legs.len() as i64;
                            let path = path as usize;
                            if path >= slot.len() {
                                slot.resize(path + 1, u32::MAX);
                            }
                            if slot[path] == u32::MAX {
                                let start = out.rides.len();
                                for leg in legs {
                                    out.rides.push(self.ride(leg)?);
                                }
                                touched.push(path as u32);
                                // the rides of the minute before, boarded
                                // at other times (as every minute's are on
                                // a network with frequencies): one entry
                                let before = out.paths.get(run.0 as usize).map(|&(a, b, _)| {
                                    out.rides[a as usize..b as usize] == out.rides[start..]
                                });
                                if before == Some(true) {
                                    out.rides.truncate(start);
                                    slot[path] = run.0;
                                } else {
                                    slot[path] = out.paths.len() as u32;
                                    out.paths.push((start as u32, out.rides.len() as u32, 0.0));
                                }
                            }
                            if run.0 != slot[path] {
                                flush(&mut out.paths, run);
                                run = (slot[path], 0);
                            }
                            run.1 += 1;
                            if self.by_trip {
                                if path >= trip_slot.len() {
                                    trip_slot.resize(path + 1, u32::MAX);
                                }
                                if trip_slot[path] == u32::MAX {
                                    let start = out.trip_rides.len();
                                    for leg in legs {
                                        let r = self.ride(leg)?;
                                        out.trip_rides.push(self.trip_ride(leg, &r)?);
                                    }
                                    // the trips of the minute before (a
                                    // frequency-based trip's period is
                                    // boarded at another time each minute)
                                    let before = out.trip_paths.get(trip_run.0 as usize).map(
                                        |&(a, b, _)| {
                                            out.trip_rides[a as usize..b as usize]
                                                == out.trip_rides[start..]
                                        },
                                    );
                                    if before == Some(true) {
                                        out.trip_rides.truncate(start);
                                        trip_slot[path] = trip_run.0;
                                    } else {
                                        trip_slot[path] = out.trip_paths.len() as u32;
                                        out.trip_paths.push((
                                            start as u32,
                                            out.trip_rides.len() as u32,
                                            0.0,
                                        ));
                                        if self.spans {
                                            out.trip_spans
                                                .resize(out.trip_rides.len(), (i32::MAX, i32::MIN));
                                        }
                                    }
                                }
                                if self.spans {
                                    // the vehicles of frequency periods
                                    // boarded this minute
                                    let first = out.trip_paths[trip_slot[path] as usize].0 as usize;
                                    for (k, leg) in legs.iter().enumerate() {
                                        let r = out.trip_rides[first + k];
                                        if r.period == NO_PERIOD {
                                            continue;
                                        }
                                        let pat = &self.layer.patterns[r.pattern as usize];
                                        let dep = pat.trips[r.trip as usize].departures
                                            [r.board_pos as usize];
                                        let start = leg.board_time.wrapping_sub(dep);
                                        let s = &mut out.trip_spans[first + k];
                                        s.0 = s.0.min(start);
                                        s.1 = s.1.max(start);
                                    }
                                }
                                if trip_run.0 != trip_slot[path] {
                                    flush(&mut out.trip_paths, trip_run);
                                    trip_run = (trip_slot[path], 0);
                                }
                                trip_run.1 += 1;
                            }
                            if self.limit {
                                let mut t = limit::Traveller {
                                    row,
                                    departure: self.departure + 60 * minute as i32,
                                    access,
                                    egress,
                                    total,
                                    legs: Vec::with_capacity(legs.len()),
                                };
                                for leg in legs {
                                    let r = self.ride(leg)?;
                                    t.legs.push(limit::LegV {
                                        trip: self.trip_ride(leg, &r)?,
                                        board_time: leg.board_time,
                                        ride_time: leg.ride_time,
                                        transfer: leg.transfer_time,
                                    });
                                }
                                out.travellers.push(t);
                            }
                            let entry = &out.paths[slot[path] as usize];
                            if trace.is_some() {
                                MinuteChoice::Transit {
                                    access,
                                    wait,
                                    ride,
                                    transfer,
                                    egress,
                                    total,
                                    rides: out.rides[entry.0 as usize..entry.1 as usize].to_vec(),
                                }
                            } else {
                                MinuteChoice::Unassigned
                            }
                        }
                    };
                    if let Some(t) = trace.as_deref_mut() {
                        t.push((row, minute as u32, choice));
                    }
                }
                flush(&mut out.paths, run);
                flush(&mut out.trip_paths, trip_run);
                out.pairs[e] = sums;
                Ok(())
            },
        );
        for &p in touched.iter() {
            slot[p as usize] = u32::MAX;
            if let Some(t) = trip_slot.get_mut(p as usize) {
                *t = u32::MAX;
            }
        }
        touched.clear();
        if let (Some(t), Ok(false)) = (trace, &result) {
            // an origin that is not linked to the streets: no trip at all
            for &(_, row) in list {
                t.extend((0..tw as u32).map(|m| (row, m, MinuteChoice::Unassigned)));
            }
        }
        result.map(|_| out)
    }
}

/// The direction of a pattern's trips, `None` unless they all have the same.
fn pattern_direction(pat: &Pattern) -> Option<u8> {
    let mut directions = pat.trips.iter().map(|trip| trip.direction_id);
    directions
        .next()
        .flatten()
        .filter(|d| directions.all(|other| other == Some(*d)))
}

/// The row of [`AssignedRoutes`] of pattern `p`: its route and its
/// direction (0, 1 or 2 for none), in the order of the rows.
fn route_row(layer: &TransitLayer, p: usize) -> (u32, u8) {
    let route = layer.pattern_route.get(p).copied().unwrap_or(u32::MAX);
    let rank = pattern_direction(&layer.patterns[p]).map_or(2, |d| d.min(1));
    (route, rank)
}

/// The sums of the tables, the origins added one after another.
struct Totals {
    /// Per pattern, where its segments start in `load`.
    offset: Vec<usize>,
    load: Vec<f64>,
    boardings: Vec<f64>,
    alightings: Vec<f64>,
    transfers_in: Vec<f64>,
    first_boardings: Vec<f64>,
    pattern_boardings: Vec<f64>,
    /// Passengers times seconds on board.
    pattern_seconds: Vec<f64>,
    pairs: Vec<PairSums>,
    /// What became of each pair when the method does not add up minutes
    /// (`pairs` is then not read).
    outcomes: Option<Vec<strategy::Outcome>>,
    /// With the table of trips or the capacity (method shortest): per
    /// `(pattern, trip, period)` ridden, the load of each segment of the
    /// pattern.
    trip_load: Option<capacity::TripMap<f64>>,
    /// With the capacity (method shortest): per frequency period ridden,
    /// per segment, the earliest and the latest start of its vehicles with
    /// passengers there.
    trip_span: Option<capacity::TripMap<(i32, i32)>>,
    /// Whether the tables have the table of trips.
    by_trip: bool,
    capacity: Option<capacity::Setup>,
    /// With the limit: the boardings refused.
    denied: Option<limit::Denied>,
}

impl Totals {
    fn new(layer: &TransitLayer, n_pairs: usize) -> Totals {
        let mut offset = Vec::with_capacity(layer.patterns.len() + 1);
        let mut n = 0;
        for p in &layer.patterns {
            offset.push(n);
            n += p.stops.len().saturating_sub(1);
        }
        offset.push(n);
        let n_stops = layer.stop_ids.len();
        Totals {
            offset,
            load: vec![0.0; n],
            boardings: vec![0.0; n_stops],
            alightings: vec![0.0; n_stops],
            transfers_in: vec![0.0; n_stops],
            first_boardings: vec![0.0; n_stops],
            pattern_boardings: vec![0.0; layer.patterns.len()],
            pattern_seconds: vec![0.0; layer.patterns.len()],
            pairs: (0..n_pairs as u32)
                .map(|row| PairSums {
                    row,
                    ..PairSums::default()
                })
                .collect(),
            outcomes: None,
            trip_load: None,
            trip_span: None,
            by_trip: false,
            capacity: None,
            denied: None,
        }
    }

    /// The sums of a call: the loads of each trip with the table of trips
    /// or the capacity (method shortest), and when its vehicles are
    /// boarded with the capacity.
    fn for_call(
        layer: &TransitLayer,
        n_pairs: usize,
        p: &AssignParams,
        capacity: Option<capacity::Setup>,
    ) -> Totals {
        let mut t = Totals::new(layer, n_pairs);
        let shortest = p.method == AssignMethod::Shortest;
        if shortest && (p.by_trip || capacity.is_some()) {
            t.trip_load = Some(BTreeMap::new());
        }
        if shortest && capacity.is_some() {
            t.trip_span = Some(BTreeMap::new());
        }
        t.by_trip = p.by_trip;
        t.capacity = capacity;
        t
    }

    fn add(&mut self, layer: &TransitLayer, o: &OriginLoad) {
        for s in &o.pairs {
            self.pairs[s.row as usize] = *s;
        }
        for &(a, b, w) in &o.paths {
            for (k, r) in o.rides[a as usize..b as usize].iter().enumerate() {
                let pat = &layer.patterns[r.pattern as usize];
                let board = pat.stops[r.board_pos as usize] as usize;
                let alight = pat.stops[r.alight_pos as usize] as usize;
                self.boardings[board] += w;
                self.alightings[alight] += w;
                if k == 0 {
                    self.first_boardings[board] += w;
                } else {
                    self.transfers_in[board] += w;
                }
                self.pattern_boardings[r.pattern as usize] += w;
                self.pattern_seconds[r.pattern as usize] += w * f64::from(r.ride_time);
                let at = self.offset[r.pattern as usize];
                for l in &mut self.load[at + r.board_pos as usize..at + r.alight_pos as usize] {
                    *l += w;
                }
            }
        }
        if let Some(trips) = &mut self.trip_load {
            for &(a, b, w) in &o.trip_paths {
                for r in &o.trip_rides[a as usize..b as usize] {
                    let p = r.pattern as usize;
                    let n = self.offset[p + 1] - self.offset[p];
                    let loads = trips
                        .entry((r.pattern, r.trip, r.period))
                        .or_insert_with(|| vec![0.0; n]);
                    for l in &mut loads[r.board_pos as usize..r.alight_pos as usize] {
                        *l += w;
                    }
                }
            }
        }
        if let Some(spans) = &mut self.trip_span {
            for &(a, b, _) in &o.trip_paths {
                for k in a as usize..b as usize {
                    let r = o.trip_rides[k];
                    if r.period == NO_PERIOD {
                        continue;
                    }
                    let (first, last) = o.trip_spans[k];
                    let p = r.pattern as usize;
                    let n = self.offset[p + 1] - self.offset[p];
                    let v = spans
                        .entry((r.pattern, r.trip, r.period))
                        .or_insert_with(|| vec![(i32::MAX, i32::MIN); n]);
                    for s in &mut v[r.board_pos as usize..r.alight_pos as usize] {
                        s.0 = s.0.min(first);
                        s.1 = s.1.max(last);
                    }
                }
            }
        }
    }

    fn tables(
        self,
        net: &StreetNetwork,
        layer: &TransitLayer,
        demand: &[(u32, u32, f64)],
        time_window: usize,
    ) -> DemandAssignment {
        let mut out = DemandAssignment::default();
        let cap = self.capacity.as_ref();
        if cap.is_some() {
            out.segments.capacity = Some(Vec::new());
            out.segments.load_factor = Some(Vec::new());
            out.routes.max_load_factor = Some(Vec::new());
            out.routes.max_load_factor_from_stop_id = Some(Vec::new());
            out.routes.max_load_factor_to_stop_id = Some(Vec::new());
        }
        let den = self.denied.as_ref();
        if den.is_some() {
            out.segments.denied_boardings = Some(Vec::new());
            out.routes.denied_boardings = Some(Vec::new());
            out.stops.denied_boardings = Some(Vec::new());
            out.segments.denied_travellers = Some(Vec::new());
            out.routes.denied_travellers = Some(Vec::new());
            out.stops.denied_travellers = Some(Vec::new());
        }
        let direction = pattern_direction;

        // a row of the routes being added up
        struct Group {
            boardings: f64,
            seconds: f64,
            denied: f64,
            metres: Option<f64>,
            /// Per pair of consecutive stops, in the order met: the load.
            pairs: Vec<((u32, u32), f64)>,
            /// With the capacity, per entry of `pairs`: the capacity, `None`
            /// when a pattern there has none.
            caps: Vec<Option<f64>>,
            index: HashMap<(u32, u32), usize>,
        }
        let mut groups: BTreeMap<(u32, u8), (Option<u8>, Group)> = BTreeMap::new();

        for (p, pat) in layer.patterns.iter().enumerate() {
            let loads = &self.load[self.offset[p]..self.offset[p + 1]];
            let pattern_denied = den.map_or(0.0, |d| d.pattern[p]);
            if self.pattern_boardings[p] <= 0.0 && pattern_denied <= 0.0 {
                continue;
            }
            let dir = direction(pat);
            let caps = cap.map(|c| {
                c.segments(
                    layer,
                    p,
                    loads,
                    self.trip_load.as_ref(),
                    self.trip_span.as_ref(),
                )
            });
            let seg = &mut out.segments;
            for (i, &l) in loads.iter().enumerate() {
                let dn = den.map_or(0.0, |d| d.seg[self.offset[p] + i]);
                if l > 0.0 || dn > 0.0 {
                    if let Some(v) = &mut seg.denied_boardings {
                        v.push(dn);
                    }
                    if let (Some(v), Some(d)) = (&mut seg.denied_travellers, den) {
                        v.push(d.seg_travellers[self.offset[p] + i]);
                    }
                    if let (Some(caps), Some(c), Some(f)) =
                        (&caps, &mut seg.capacity, &mut seg.load_factor)
                    {
                        c.push(caps[i]);
                        f.push(caps[i].map(|c| l / c));
                    }
                    seg.pattern.push(p as u32);
                    seg.route_id.push(pat.route_id.clone());
                    seg.direction_id.push(dir);
                    seg.stop_sequence.push(i as u32 + 1);
                    seg.from_stop_id
                        .push(layer.stop_ids[pat.stops[i] as usize].clone());
                    seg.to_stop_id
                        .push(layer.stop_ids[pat.stops[i + 1] as usize].clone());
                    seg.load.push(l);
                }
            }
            let (_, g) = groups.entry(route_row(layer, p)).or_insert_with(|| {
                (
                    dir,
                    Group {
                        boardings: 0.0,
                        seconds: 0.0,
                        denied: 0.0,
                        metres: Some(0.0),
                        pairs: Vec::new(),
                        caps: Vec::new(),
                        index: HashMap::new(),
                    },
                )
            });
            g.boardings += self.pattern_boardings[p];
            g.seconds += self.pattern_seconds[p];
            g.denied += pattern_denied;
            let dists = crate::itinerary::stop_distances(net, layer, p);
            for (i, &l) in loads.iter().enumerate() {
                if l <= 0.0 {
                    continue;
                }
                g.metres = match (g.metres, &dists) {
                    (Some(m), Some(d)) => Some(m + l * (d[i + 1] - d[i])),
                    _ => None,
                };
                let key = (pat.stops[i], pat.stops[i + 1]);
                let n = g.pairs.len();
                let at = *g.index.entry(key).or_insert(n);
                if at == n {
                    g.pairs.push((key, 0.0));
                    g.caps.push(Some(0.0));
                }
                g.pairs[at].1 += l;
                if let Some(caps) = &caps {
                    g.caps[at] = match (g.caps[at], caps[i]) {
                        (Some(a), Some(b)) => Some(a + b),
                        _ => None,
                    };
                }
            }
        }
        for (row, (dir, g)) in groups {
            let route = row.0;
            let r = &mut out.routes;
            r.route_id.push(
                layer
                    .routes
                    .get(route as usize)
                    .map(|x| x.route_id.clone())
                    .unwrap_or_default(),
            );
            r.direction_id.push(dir);
            r.boardings.push(g.boardings);
            r.passenger_km.push(g.metres.map(|m| m / 1000.0));
            r.passenger_hours.push(g.seconds / 3600.0);
            if let Some(v) = &mut r.denied_boardings {
                v.push(g.denied);
            }
            if let (Some(v), Some(d)) = (&mut r.denied_travellers, den) {
                v.push(d.route_travellers.get(&row).copied().unwrap_or(0.0));
            }
            // the first of the largest
            let mut best: Option<((u32, u32), f64)> = None;
            for &(key, l) in &g.pairs {
                if best.map_or(true, |(_, b)| l > b) {
                    best = Some((key, l));
                }
            }
            let ((a, b), l) = best.unwrap_or(((0, 0), 0.0));
            r.max_load.push(l);
            let id = |s: u32| layer.stop_ids.get(s as usize).cloned().unwrap_or_default();
            r.max_load_from_stop_id.push(id(a));
            r.max_load_to_stop_id.push(id(b));
            if let (Some(f), Some(from), Some(to)) = (
                &mut r.max_load_factor,
                &mut r.max_load_factor_from_stop_id,
                &mut r.max_load_factor_to_stop_id,
            ) {
                // the first of the largest, of the pairs with a capacity
                let mut best: Option<((u32, u32), f64)> = None;
                for (&(key, l), c) in g.pairs.iter().zip(&g.caps) {
                    let Some(c) = c else { continue };
                    let lf = l / c;
                    if best.map_or(true, |(_, b)| lf > b) {
                        best = Some((key, lf));
                    }
                }
                f.push(best.map(|b| b.1));
                from.push(best.map(|((a, _), _)| id(a)));
                to.push(best.map(|((_, b), _)| id(b)));
            }
        }

        if let (true, Some(trips)) = (self.by_trip, &self.trip_load) {
            let mut tr = AssignedTrips::default();
            if cap.is_some() {
                tr.capacity = Some(Vec::new());
                tr.load_factor = Some(Vec::new());
            }
            if den.is_some() {
                tr.denied_boardings = Some(Vec::new());
                tr.denied_travellers = Some(Vec::new());
            }
            for (&(p, t, period), loads) in trips {
                let trip_denied = den.and_then(|d| d.trip.get(&(p, t, period)));
                let trip_travellers = den.and_then(|d| d.trip_travellers.get(&(p, t, period)));
                let pat = &layer.patterns[p as usize];
                let trip = &pat.trips[t as usize];
                let start = (period != NO_PERIOD).then(|| trip.frequencies[period as usize].start);
                for (i, &l) in loads.iter().enumerate() {
                    let dn = trip_denied.map_or(0.0, |v| v[i]);
                    if l > 0.0 || dn > 0.0 {
                        if let Some(v) = &mut tr.denied_boardings {
                            v.push(dn);
                        }
                        if let Some(v) = &mut tr.denied_travellers {
                            v.push(trip_travellers.map_or(0.0, |v| v[i]));
                        }
                        tr.pattern.push(p);
                        tr.route_id.push(pat.route_id.clone());
                        tr.direction_id.push(trip.direction_id);
                        tr.trip_id.push(trip.trip_id.clone());
                        tr.frequency_start.push(start);
                        tr.stop_sequence.push(i as u32 + 1);
                        tr.from_stop_id
                            .push(layer.stop_ids[pat.stops[i] as usize].clone());
                        tr.to_stop_id
                            .push(layer.stop_ids[pat.stops[i + 1] as usize].clone());
                        tr.departure.push(trip.departures[i]);
                        tr.load.push(l);
                        if let (Some(cap), Some(c), Some(f)) =
                            (cap, &mut tr.capacity, &mut tr.load_factor)
                        {
                            let v = cap.trip_row(layer, (p, t, period), i, self.trip_span.as_ref());
                            c.push(v);
                            f.push(v.map(|v| l / v));
                        }
                    }
                }
            }
            out.trips = Some(tr);
        }

        let st = &mut out.stops;
        for (s, id) in layer.stop_ids.iter().enumerate() {
            let dn = den.map_or(0.0, |d| d.stop[s]);
            if self.boardings[s] > 0.0 || self.alightings[s] > 0.0 || dn > 0.0 {
                if let Some(v) = &mut st.denied_boardings {
                    v.push(dn);
                }
                if let (Some(v), Some(d)) = (&mut st.denied_travellers, den) {
                    v.push(d.stop_travellers[s]);
                }
                st.stop_id.push(id.clone());
                st.boardings.push(self.boardings[s]);
                st.alightings.push(self.alightings[s]);
                st.transfers_in.push(self.transfers_in[s]);
                st.first_boardings.push(self.first_boardings[s]);
            }
        }

        let pr = &mut out.pairs;
        if let Some(outcomes) = &self.outcomes {
            for (outcome, &(o, d, trips)) in outcomes.iter().zip(demand) {
                pr.origin.push(o);
                pr.destination.push(d);
                pr.trips.push(trips);
                let part = |is: bool| if is { trips } else { 0.0 };
                let times = match *outcome {
                    strategy::Outcome::Assigned {
                        time,
                        wait,
                        walk,
                        rides,
                    } if trips > 0.0 => Some((time, wait, walk, rides)),
                    _ => None,
                };
                pr.assigned.push(part(times.is_some()));
                pr.direct.push(part(*outcome == strategy::Outcome::Direct));
                pr.unassigned
                    .push(part(*outcome == strategy::Outcome::Unassigned));
                pr.travel_time.push(times.map(|t| t.0 / 60.0));
                pr.rides.push(times.map(|t| t.3));
                pr.wait_time.push(times.map(|t| t.1 / 60.0));
                pr.walk_time.push(times.map(|t| t.2 / 60.0));
                pr.ride_time.push(times.map(|t| (t.0 - t.1 - t.2) / 60.0));
            }
            return out;
        }
        for (s, &(o, d, trips)) in self.pairs.iter().zip(demand) {
            pr.origin.push(o);
            pr.destination.push(d);
            pr.trips.push(trips);
            let part = |n: u32| minutes_share(trips, n, time_window);
            pr.assigned.push(part(s.assigned));
            pr.direct.push(part(s.direct));
            pr.unassigned.push(part(if trips > 0.0 {
                s.unassigned
            } else {
                time_window as u32
            }));
            let mean = |sum: i64, per: f64| {
                (s.assigned > 0).then(|| sum as f64 / (f64::from(s.assigned) * per))
            };
            pr.travel_time.push(mean(s.total, 60.0));
            pr.rides.push(mean(s.rides, 1.0));
            pr.wait_time.push(mean(s.wait, 60.0));
            pr.walk_time.push(mean(s.street, 60.0));
            pr.ride_time.push(mean(s.ride, 60.0));
        }
        out
    }
}

/// What is set up once per call.
fn prepare<'a>(
    layer: &'a TransitLayer,
    plan: &'a Plan,
    demand: &'a [(u32, u32, f64)],
    tp: &'a TransitParams,
    ctx: &'a Context<'a>,
) -> Assigner<'a> {
    Assigner {
        ctx,
        layer,
        active: layer.active_services(tp.date, weekday(tp.date)),
        plan,
        demand,
        time_window: tp.time_window as usize,
        max_trip_duration: tp.max_trip_duration,
        departure: tp.departure_time,
        by_trip: false,
        spans: false,
        limit: false,
    }
}

/// The refusal of the table of trips with a method that has no trips.
fn check_by_trip(p: &AssignParams) -> Result<(), RouteError> {
    if p.by_trip && p.method != AssignMethod::Shortest {
        return Err(RouteError::Invalid(
            "by_trip: the table of trips is one of the method shortest; frequency_share shares \
             the passengers of a stop among lines by their frequencies, and no passenger is on \
             a given trip"
                .into(),
        ));
    }
    Ok(())
}

/// The refusals of the capacity as a limit.
fn check_limit(p: &AssignParams) -> Result<(), RouteError> {
    if !p.capacity_limit {
        return Ok(());
    }
    if p.method != AssignMethod::Shortest {
        return Err(RouteError::Invalid(
            "capacity_limit: the limit is one of the method shortest; frequency_share shares \
             the passengers of a stop among lines by their frequencies, and no passenger is on \
             a given vehicle"
                .into(),
        ));
    }
    if p.capacity.is_none() {
        return Err(RouteError::Invalid(
            "capacity_limit: give the capacity of the vehicles (capacity) to limit the loads \
             to it"
                .into(),
        ));
    }
    Ok(())
}

/// The checks of the method shortest, and its search parameters.
fn shortest_params(p: &AssignParams) -> Result<TransitParams, RouteError> {
    if p.wait_factor != 0.5 {
        return Err(RouteError::Invalid(format!(
            "wait_factor is a parameter of the method frequency_share: leave it at 0.5 with \
             the method shortest, got {}",
            p.wait_factor
        )));
    }
    let tp = p.transit();
    tp.validate()?;
    Ok(tp)
}

/// The origins `range` of the plan (all of them when `None`) worked out
/// with the method shortest, each handed to `sink` in their order.
#[allow(clippy::too_many_arguments)]
fn run_shortest(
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
    sink: impl FnMut(OriginLoad) -> Result<(), RouteError>,
) -> Result<(), RouteError> {
    let ctx = shortest_context(net, layer, data, destinations, tp, plan)?;
    run_shortest_with(&ctx, layer, origins, demand, p, tp, plan, range, sink)
}

/// The search of the method shortest, to the destinations of the plan.
fn shortest_context<'a>(
    net: &'a StreetNetwork,
    layer: &'a TransitLayer,
    data: &'a TransitData,
    destinations: &[(f64, f64)],
    tp: &'a TransitParams,
    plan: &Plan,
) -> Result<Context<'a>, RouteError> {
    let dest_points: Vec<(f64, f64)> = plan
        .dests
        .iter()
        .map(|&d| destinations[d as usize])
        .collect();
    Context::with_expected_waits(net, layer, data, &dest_points, tp)
}

/// [`run_shortest`] with the search made.
#[allow(clippy::too_many_arguments)]
fn run_shortest_with(
    ctx: &Context<'_>,
    layer: &TransitLayer,
    origins: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
    tp: &TransitParams,
    plan: &Plan,
    range: std::ops::Range<usize>,
    mut sink: impl FnMut(OriginLoad) -> Result<(), RouteError>,
) -> Result<(), RouteError> {
    let cancel = &p.cancel;
    let mut a = prepare(layer, plan, demand, tp, ctx);
    a.by_trip = p.by_trip || p.capacity.is_some();
    a.spans = p.capacity.is_some();
    a.limit = p.capacity_limit;
    let n = range.end;
    let threads = worker_threads(p.n_threads, range.len());
    let mut scratch: Vec<Scratch> = (0..threads).map(|_| Scratch::default()).collect();
    // The origins are worked out a block at a time, by all the workers,
    // and each block is added to the sums in the order of its origins: the
    // loads of a few origins are held at a time, not of all of them.
    let block = (threads * 16).max(16);
    let mut start = range.start;
    while start < n {
        let end = (start + block).min(n);
        let next = AtomicUsize::new(start);
        let done: Vec<Vec<(usize, Result<OriginLoad, String>)>> =
            crate::sys::scoped(scratch.iter_mut(), |sc| {
                let mut done = Vec::new();
                while !cancel.is_cancelled() {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= end {
                        break;
                    }
                    done.push((k, a.origin(k, origins, sc, None)));
                }
                done
            });
        cancel.check()?;
        let mut loads: Vec<Option<OriginLoad>> = (start..end).map(|_| None).collect();
        for (k, r) in done.into_iter().flatten() {
            loads[k - start] = Some(r.map_err(RouteError::Invalid)?);
        }
        for o in loads {
            sink(o.expect("every origin of the block is worked out"))?;
        }
        start = end;
    }
    cancel.check()
}

/// The work of [`crate::assign_demand`].
pub(crate) fn assign_demand(
    net: &StreetNetwork,
    layer: &TransitLayer,
    data: &TransitData,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
) -> Result<DemandAssignment, RouteError> {
    check_by_trip(p)?;
    check_limit(p)?;
    match p.method {
        AssignMethod::Shortest => {}
        AssignMethod::FrequencyShare => {
            return strategy::assign(net, layer, data, origins, destinations, demand, p)
        }
    }
    let tp = shortest_params(p)?;
    let setup = capacity::Setup::new(layer, p, &tp)?;
    let plan = Plan::new(origins.len(), destinations.len(), demand)?;
    let mut totals = Totals::for_call(layer, demand.len(), p, setup);
    let all = 0..plan.origins.len();
    if p.capacity_limit {
        let ctx = shortest_context(net, layer, data, destinations, &tp, &plan)?;
        let mut travellers = Vec::new();
        run_shortest_with(&ctx, layer, origins, demand, p, &tp, &plan, all, |mut o| {
            totals.add(layer, &o);
            travellers.append(&mut o.travellers);
            Ok(())
        })?;
        return limit::assign(
            net, layer, data, &ctx, &plan, demand, p, &tp, totals, travellers,
        );
    }
    run_shortest(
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
        |o| {
            totals.add(layer, &o);
            Ok(())
        },
    )?;
    Ok(totals.tables(net, layer, demand, tp.time_window as usize))
}

/// What became of every departure minute of every pair with demand:
/// `(demand row, minute of the window, choice)`, by origin, destination
/// and minute. For the tests, which compare it with the other functions.
#[cfg(test)]
pub(crate) fn minute_choices(
    net: &StreetNetwork,
    layer: &TransitLayer,
    data: &TransitData,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
) -> Result<Vec<(u32, u32, MinuteChoice)>, RouteError> {
    let tp = p.transit();
    tp.validate()?;
    let plan = Plan::new(origins.len(), destinations.len(), demand)?;
    let dest_points: Vec<(f64, f64)> = plan
        .dests
        .iter()
        .map(|&d| destinations[d as usize])
        .collect();
    let ctx = Context::with_expected_waits(net, layer, data, &dest_points, &tp)?;
    let a = prepare(layer, &plan, demand, &tp, &ctx);
    let mut sc = Scratch::default();
    let mut out = Vec::new();
    for k in 0..plan.origins.len() {
        a.origin(k, origins, &mut sc, Some(&mut out))
            .map_err(RouteError::Invalid)?;
    }
    Ok(out)
}

/// What the simulation of the capacity as a limit starts from, for a
/// brute force in the tests: the departure minutes of the assignment
/// without the limit, per demand row the egress of its destination, the
/// walks between stops and the walking speed (millimetres per second).
#[cfg(test)]
pub(crate) struct LimitInputs {
    pub(crate) travellers: Vec<limit::Traveller>,
    pub(crate) egress: Vec<Vec<(u32, i32)>>,
    pub(crate) transfers: Vec<Vec<(u32, i32)>>,
    pub(crate) walk_mms: i32,
}

#[cfg(test)]
pub(crate) fn limit_inputs(
    net: &StreetNetwork,
    layer: &TransitLayer,
    data: &TransitData,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
) -> Result<LimitInputs, RouteError> {
    let tp = shortest_params(p)?;
    let plan = Plan::new(origins.len(), destinations.len(), demand)?;
    let ctx = shortest_context(net, layer, data, destinations, &tp, &plan)?;
    let mut q = p.clone();
    q.capacity_limit = true;
    let mut travellers = Vec::new();
    let all = 0..plan.origins.len();
    run_shortest_with(
        &ctx,
        layer,
        origins,
        demand,
        &q,
        &tp,
        &plan,
        all,
        |mut o| {
            travellers.append(&mut o.travellers);
            Ok(())
        },
    )?;
    let egress = demand
        .iter()
        .map(|&(_, d, _)| match plan.dests.binary_search(&d) {
            Ok(j) => ctx.egress(j).to_vec(),
            Err(_) => Vec::new(),
        })
        .collect();
    Ok(LimitInputs {
        travellers,
        egress,
        transfers: data.transfers.to_vec(),
        walk_mms: ctx.walk_mms(),
    })
}

mod capacity;
mod limit;
mod parts;
mod strategy;
#[cfg(test)]
mod tests;

pub use capacity::{CapacityRule, VehicleCapacity};
pub(crate) use parts::{assign_demand_merge, assign_demand_part};
