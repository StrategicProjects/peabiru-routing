//! Public transport scenarios
//! ([`apply_transit_scenario`](crate::apply_transit_scenario)): a network
//! derived from another by changing the timetable of some of its routes
//! (more or fewer trips, trips removed, trips faster or slower), without
//! writing the GTFS feeds again and building from them.
//!
//! The derived network holds the streets, the stops, their links to the
//! streets and the walking tables of the network it came from (the same
//! memory, by reference count), and every trip pattern the modifications
//! do not touch; it copies the patterns they change. A pattern keeps its
//! index, its stops and its line whatever happens to its trips, so the
//! tables of [`transit_patterns`](crate::transit_patterns) of the two
//! networks join by `pattern`.
//!
//! New stops, new routes and trips sent another way (`lines`) add to the
//! network instead: stops and patterns after the ones it has. A scenario
//! with new routes or new ways has its own transfers between stops; one
//! with new stops has, besides, its own copy of the streets, with the new
//! stops linked to it, and its own walking tables.

mod lines;
mod street_path;

use crate::transit::layer::{FrequencyEntry, Pattern, TransitLayer, TripSchedule};
use crate::{Network, RouteError};
use std::collections::{BTreeMap, HashSet};

/// The most trips one group of scheduled trips can be scaled to (see
/// [`TransitChange::ScaleFrequency`]): beyond it the factor is refused
/// rather than the memory filled.
const MAX_GROUP_TRIPS: f64 = 100_000.0;

/// A stop to add to a network ([`TransitChange::AddStops`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct NewStop {
    /// The id of the stop in the network, as written: it is not prefixed
    /// by a feed id, and must not be the id of a stop of the network
    /// (those are `feed_id:stop_id`).
    pub stop_id: String,
    /// Degrees.
    pub lat: f64,
    #[allow(missing_docs)]
    pub lon: f64,
    /// The name of the stop, if it has one.
    pub stop_name: Option<String>,
}

impl NewStop {
    /// A stop without a name.
    pub fn new(stop_id: impl Into<String>, lat: f64, lon: f64) -> Self {
        NewStop {
            stop_id: stop_id.into(),
            lat,
            lon,
            stop_name: None,
        }
    }
}

/// A period of the day of a new route and the interval between its
/// vehicles in it ([`TransitChange::AddRoute`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct HeadwayPeriod {
    /// Seconds after midnight of the service day (they can pass 86400);
    /// the end is not included.
    pub start: i32,
    #[allow(missing_docs)]
    pub end: i32,
    /// Seconds between vehicles, above 0.
    pub headway: i32,
}

impl HeadwayPeriod {
    /// A vehicle every `headway` seconds from `start` to `end`.
    pub fn new(start: i32, end: i32, headway: i32) -> Self {
        HeadwayPeriod {
            start,
            end,
            headway,
        }
    }
}

/// The running times of the stretches of a new route or of a new way
/// between two stops, one stretch per pair of consecutive stops.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum StretchTimes {
    /// A commercial speed in km/h, above 0, over the distance along the
    /// streets. Each stop is put on the nearest street a car may use
    /// (within 300 m, or else within 1.6 km), and the distance of a
    /// stretch is that of the shortest path between the places of its two
    /// stops on the edges that allow cars, each in the direction it
    /// allows; turn restrictions are not read. The time of the stretch is
    /// the distance divided by the speed, rounded to whole seconds
    /// (halves up), and at least 1 second. A stop with no such street
    /// within 1.6 km, and a stretch with no path, are errors that name
    /// them.
    Speed(f64),
    /// The seconds of each stretch, above 0: one fewer than the stops of
    /// a new route, one more than the stops a new way passes.
    Times(Vec<i32>),
}

/// What a [`TransitModification`] does to the trips it selects.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum TransitChange {
    /// More (`factor` above 1) or fewer (below 1) departures; `factor`
    /// must be positive and finite, and 1 changes nothing.
    ///
    /// **Frequency trips.** The headway of each selected period becomes
    /// `headway / factor`, rounded to whole seconds (halves up) and at
    /// least 1. A period that is only partly inside the modification's
    /// time of day is split at its bounds, and each part is a period of
    /// its own, whose first vehicle leaves at its start; a period whose
    /// rounded headway does not change is left whole.
    ///
    /// **Scheduled trips.** The selected trips are taken in groups of one
    /// pattern and one service, in the order of their departures from the
    /// first stop, `d[0] <= ... <= d[n - 1]`. A group of `n` trips becomes
    /// one of `m = round(n * factor)` trips (halves up; at least 1), and a
    /// group of one trip stays as it is (there is no interval to divide).
    /// The new trip `j` (from 0) stands at the position
    /// `x = j * (n - 1) / (m - 1)` among the old ones (`(n - 1) / 2`, the
    /// middle, when `m` is 1), and leaves at the time interpolated between
    /// the departures of the old trips `floor(x)` and `floor(x) + 1`,
    /// rounded to whole seconds (halves up). The first and the last
    /// departure of the group are therefore kept, the new departures are
    /// spread between them as the old ones were (evenly where those were
    /// even), and a group that keeps its size keeps its trips. Each new
    /// trip runs with the times between stops of the old trip that leaves
    /// nearest to it (the earlier of two equally near). Of the new trips
    /// that take their times from the same old trip, the one that leaves
    /// nearest to it (the first of equals) keeps its `trip_id` and its
    /// block; the others are named `<trip_id>:s<k>`, `k` from 1 (the
    /// first number that is free in the pattern), and have no block.
    ScaleFrequency {
        #[allow(missing_docs)]
        factor: f64,
    },
    /// The selected trips are removed. Of a frequency trip, what is
    /// removed is the part of its periods inside the modification's time
    /// of day (a period partly inside is cut at its bounds), and the trip
    /// itself when no period is left. A pattern left without trips stays
    /// in the network, with no trips: the other patterns keep their
    /// indices.
    RemoveTrips,
    /// The selected trips run `factor` times as fast: the running times
    /// between stops are divided by `factor`, which must be positive and
    /// finite. The time a trip stands at each stop and its departure from
    /// its first stop are kept. The running time from the first stop of
    /// the stretch to each later stop of it, in seconds, is divided by
    /// `factor` and rounded (halves up), and the times of the trip follow
    /// from these, so that rounding does not add up along the trip and
    /// times never go back; the stops after the stretch move by what the
    /// stretch gained or lost.
    ///
    /// With `from_stop_id` and `to_stop_id` (both, or neither) the
    /// stretch is the part of each pattern from the first call at the
    /// first stop to the next call at the second; the patterns that do
    /// not call at the two stops in that order are not selected. The ids
    /// are those of the stops of the network (`feed_id:stop_id`, as in
    /// [`PatternStops::stop_id`](crate::PatternStops::stop_id)).
    ///
    /// A frequency trip with periods partly or not all inside the
    /// modification's time of day is divided in two: the trip keeps its
    /// times and the parts of its periods outside, and a new trip named
    /// `<trip_id>:a<k>` (`k` from 1, the first number free in the
    /// pattern) has the new times and the parts inside.
    AdjustSpeed {
        #[allow(missing_docs)]
        factor: f64,
        #[allow(missing_docs)]
        from_stop_id: Option<String>,
        #[allow(missing_docs)]
        to_stop_id: Option<String>,
    },
    /// New stops, in the order given, after the stops the network has.
    /// The modification selects no trips: its `route_ids` and the other
    /// fields of the selection must be empty.
    ///
    /// Each stop is linked to the streets as a build links the stops of a
    /// feed (to the nearest street that can be walked, within 300 m, or
    /// else within 1.6 km, cutting the street there unless an end of it is
    /// within 5 m), after the stops before it. The network of the
    /// scenario then has its own copy of the streets, the walking tables
    /// of the new stops (the streets within 2 km of each), those of the
    /// stops whose walks the new links change, computed again, and the
    /// transfers between all stops, found again: what a network built
    /// with the stops in a feed loaded last, after the other stops, has.
    ///
    /// Errors: an id that is empty, given twice or that of a stop of the
    /// network; coordinates that are not a place; a stop with no street
    /// that can be walked within 1.6 km (a build leaves such a stop out
    /// of the streets, where nothing reaches it); and a network built
    /// with an elevation raster, whose slope costs of the cut streets
    /// cannot be made without the raster.
    AddStops {
        #[allow(missing_docs)]
        stops: Vec<NewStop>,
    },
    /// A new route: one pattern through `stops`, with one frequency trip
    /// that runs as a trip of GTFS `frequencies.txt` with `exact_times =
    /// 0` does, in every function. The modification's `route_ids` holds
    /// the one id of the route and `direction_id` the direction of the
    /// trip, if any; the other fields of the selection must be empty.
    ///
    /// The id must not be that of a route of the network, unless that
    /// route was itself added by a scenario: then this is another pattern
    /// of it (the way back), which must have the same `mode` and
    /// `route_short_name` and a `direction_id` (0 or 1) that no pattern
    /// added to the route has yet.
    ///
    /// The trip is named `<route_id>:<k>` (`k` from 1, the first number
    /// free in the route). It starts at second 0: it reaches each stop
    /// after the times of the stretches before it and `dwell` seconds at
    /// each stop passed, and leaves `dwell` seconds later (the first stop
    /// at 0, and the last has no dwell). Vehicles can be boarded and left
    /// at every stop. The route has no long name. Its agency is that of
    /// the routes that call at its stops, when they all have the same
    /// one, and none otherwise (when no route calls at them, that of all
    /// the routes of the network, on the same condition).
    ///
    /// The pattern is drawn along the path of each stretch on the streets
    /// (see [`StretchTimes::Speed`]); with [`StretchTimes::Times`], a
    /// stretch without such a path is a straight line between its two
    /// stops. The stops are at the joints of the stretches, so that the
    /// distances of
    /// [`PatternStops::shape_dist`](crate::PatternStops::shape_dist) are
    /// those of the paths.
    AddRoute {
        /// The stops, in order, by their ids in the network
        /// (`feed_id:stop_id`, or the id of a stop added by
        /// [`TransitChange::AddStops`]); at least two, none twice in a
        /// row.
        stops: Vec<String>,
        /// When vehicles run and how often; at least one period, none
        /// overlapping another.
        headways: Vec<HeadwayPeriod>,
        /// The running times between stops.
        times: StretchTimes,
        /// Seconds a vehicle stands at each stop but the first and the
        /// last; not negative.
        dwell: i32,
        /// The mode of the route.
        mode: crate::TransitMode,
        #[allow(missing_docs)]
        route_short_name: Option<String>,
        /// The GTFS `service_id` of a service of the network, on whose
        /// days the trip runs (an id that several feeds share is an
        /// error). `None` for every day from the first to the last date
        /// on which some trip of the network runs
        /// ([`transit_service_dates`](crate::transit_service_dates)): a
        /// service named `peabiru:every_day`, added to the network.
        service_id: Option<String>,
    },
    /// Another way between two stops. On the selected trips, the part of
    /// the pattern from the first call at `from_stop_id` to the next call
    /// at `to_stop_id` (as [`TransitChange::AdjustSpeed`] reads a
    /// stretch; patterns without it are not selected) is replaced by the
    /// stops of `via`, in order; with no `via` the stops in between are
    /// passed without a call. The two stops stay.
    ///
    /// The times up to the departure from `from_stop_id` are kept. From
    /// there the trip takes the times of the new stretches (`from` to the
    /// first of `via`, ..., the last of `via` to `to`), with `dwell`
    /// seconds at each stop of `via`; the time it stands at `to_stop_id`
    /// is kept, and its times from there on move by the difference.
    ///
    /// The selected trips leave their pattern for one with the new stops:
    /// a pattern of the route that already has them (same stops, same
    /// boarding and alighting rules), or else a new pattern, after the
    /// ones the network has. The trips that are not selected stay as
    /// they are, in the pattern they were in, which keeps its index (and
    /// stays, without trips, when all were selected). A scheduled trip
    /// keeps its `trip_id`. A frequency trip whose periods are all inside
    /// the modification's time of day moves whole; one with periods
    /// partly or not all inside is divided: the trip stays with the parts
    /// of its periods outside, and a trip named `<trip_id>:r<k>` (`k`
    /// from 1, the first number free in the route) has the new way and
    /// the parts inside.
    ///
    /// A new pattern is drawn along the old pattern's shape up to
    /// `from_stop_id` and from `to_stop_id` on, and in between along the
    /// path of each new stretch on the streets (or, with
    /// [`StretchTimes::Times`], a straight line where there is no path);
    /// when the old shape cannot be cut at its stops, every stretch of
    /// the pattern is drawn that way. A pattern without a shape gives one
    /// without a shape. Vehicles can be boarded and left at the stops of
    /// `via`.
    Reroute {
        #[allow(missing_docs)]
        from_stop_id: String,
        #[allow(missing_docs)]
        to_stop_id: String,
        /// The stops between the two, by their ids in the network; none
        /// twice in a row.
        via: Vec<String>,
        /// The running times of the new stretches, one more than `via`.
        times: StretchTimes,
        /// Seconds a vehicle stands at each stop of `via`; not negative.
        dwell: i32,
    },
}

impl TransitChange {
    /// The name of the change, as [`TransitScenarioSummary::kind`] gives
    /// it.
    pub fn name(&self) -> &'static str {
        match self {
            TransitChange::ScaleFrequency { .. } => "scale_frequency",
            TransitChange::RemoveTrips => "remove_trips",
            TransitChange::AdjustSpeed { .. } => "adjust_speed",
            TransitChange::AddStops { .. } => "add_stops",
            TransitChange::AddRoute { .. } => "add_route",
            TransitChange::Reroute { .. } => "reroute",
        }
    }

    fn factor(&self) -> Option<f64> {
        match self {
            TransitChange::ScaleFrequency { factor }
            | TransitChange::AdjustSpeed { factor, .. } => Some(*factor),
            TransitChange::RemoveTrips
            | TransitChange::AddStops { .. }
            | TransitChange::AddRoute { .. }
            | TransitChange::Reroute { .. } => None,
        }
    }
}

/// One modification of a public transport scenario: a change and the
/// trips it is made to (see
/// [`apply_transit_scenario`](crate::apply_transit_scenario)).
///
/// The trips are those of the routes `route_ids`, narrowed by each of
/// the other fields that is set. A selection that holds no trip is an
/// error, and so is an id that names nothing.
///
/// ```
/// use peabiru_core::TransitModification;
/// let mut m = TransitModification::scale_frequency(["8700-21"], 2.0);
/// m.start = Some(6 * 3600);
/// m.end = Some(9 * 3600);
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TransitModification {
    /// What is done to the selected trips.
    pub change: TransitChange,
    /// GTFS `route_id` of the routes, as in the feed (not prefixed; see
    /// [`PatternRows::route_id`](crate::PatternRows::route_id)); at least
    /// one. An id that two feeds share names the routes of both.
    pub route_ids: Vec<String>,
    /// Only the trips with this GTFS `direction_id` (0 or 1).
    pub direction_id: Option<u8>,
    /// Only the trips of these patterns (indices from 0, as in
    /// [`PatternRows::pattern`](crate::PatternRows::pattern)), which must
    /// be patterns of the routes; empty for every pattern.
    pub patterns: Vec<u32>,
    /// Only the trips with these GTFS `trip_id`s, as in the feed (see
    /// [`PatternTrips::trip_id`](crate::PatternTrips::trip_id)), which
    /// must be trips of the routes and patterns; empty for every trip.
    pub trip_ids: Vec<String>,
    /// The time of day, seconds after midnight of the service day (they
    /// can pass 86400): from `start` (midnight or earlier when `None`) to
    /// `end`, not included (the end of the service day when `None`). A
    /// scheduled trip is selected when it leaves its first stop in it;
    /// of a frequency trip, the part of its periods inside it.
    pub start: Option<i32>,
    #[allow(missing_docs)]
    pub end: Option<i32>,
}

impl TransitModification {
    /// The modification that makes `change` to every trip of `route_ids`.
    pub fn new<S: Into<String>>(
        change: TransitChange,
        route_ids: impl IntoIterator<Item = S>,
    ) -> Self {
        TransitModification {
            change,
            route_ids: route_ids.into_iter().map(Into::into).collect(),
            direction_id: None,
            patterns: Vec::new(),
            trip_ids: Vec::new(),
            start: None,
            end: None,
        }
    }

    /// [`TransitChange::ScaleFrequency`] of every trip of `route_ids`.
    pub fn scale_frequency<S: Into<String>>(
        route_ids: impl IntoIterator<Item = S>,
        factor: f64,
    ) -> Self {
        Self::new(TransitChange::ScaleFrequency { factor }, route_ids)
    }

    /// [`TransitChange::RemoveTrips`] of every trip of `route_ids`.
    pub fn remove_trips<S: Into<String>>(route_ids: impl IntoIterator<Item = S>) -> Self {
        Self::new(TransitChange::RemoveTrips, route_ids)
    }

    /// [`TransitChange::AdjustSpeed`] of every trip of `route_ids`, from
    /// their first stop to their last.
    pub fn adjust_speed<S: Into<String>>(
        route_ids: impl IntoIterator<Item = S>,
        factor: f64,
    ) -> Self {
        Self::new(
            TransitChange::AdjustSpeed {
                factor,
                from_stop_id: None,
                to_stop_id: None,
            },
            route_ids,
        )
    }

    /// [`TransitChange::AddStops`].
    pub fn add_stops(stops: impl IntoIterator<Item = NewStop>) -> Self {
        Self::new(
            TransitChange::AddStops {
                stops: stops.into_iter().collect(),
            },
            Vec::<String>::new(),
        )
    }

    /// [`TransitChange::AddRoute`]: a bus route `route_id` through
    /// `stops`, every day, without dwell at the stops, a short name or a
    /// direction (set the fields of the change, and
    /// [`TransitModification::direction_id`], for others).
    pub fn add_route<S: Into<String>>(
        route_id: impl Into<String>,
        stops: impl IntoIterator<Item = S>,
        headways: impl IntoIterator<Item = HeadwayPeriod>,
        times: StretchTimes,
    ) -> Self {
        Self::new(
            TransitChange::AddRoute {
                stops: stops.into_iter().map(Into::into).collect(),
                headways: headways.into_iter().collect(),
                times,
                dwell: 0,
                mode: crate::TransitMode::Bus,
                route_short_name: None,
                service_id: None,
            },
            [route_id.into()],
        )
    }

    /// [`TransitChange::Reroute`] of every trip of `route_ids` that calls
    /// at the two stops, without dwell at the stops of `via`.
    pub fn reroute<S: Into<String>, V: Into<String>>(
        route_ids: impl IntoIterator<Item = S>,
        from_stop_id: impl Into<String>,
        to_stop_id: impl Into<String>,
        via: impl IntoIterator<Item = V>,
        times: StretchTimes,
    ) -> Self {
        Self::new(
            TransitChange::Reroute {
                from_stop_id: from_stop_id.into(),
                to_stop_id: to_stop_id.into(),
                via: via.into_iter().map(Into::into).collect(),
                times,
                dwell: 0,
            },
            route_ids,
        )
    }
}

/// What the modifications of the scenarios a network was derived with
/// did, one row per modification, in the order they were applied (see
/// [`transit_scenario_summary`](crate::transit_scenario_summary)); no
/// rows for a network as built.
///
/// The counts are of the timetable itself, whatever the days the trips
/// run on: to see a scenario on a date, by route and time band, compare
/// [`transit_supply`](crate::transit_supply) of the two networks.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct TransitScenarioSummary {
    /// The modification, from 1, counted along every scenario the network
    /// was derived with.
    pub modification: Vec<u32>,
    /// `"scale_frequency"`, `"remove_trips"`, `"adjust_speed"`,
    /// `"add_stops"`, `"add_route"` or `"reroute"`.
    pub kind: Vec<String>,
    /// The `route_id`s of the modification, joined by `|` (empty for
    /// `"add_stops"`).
    pub route_id: Vec<String>,
    /// The factor; `None` for the modifications without one.
    pub factor: Vec<Option<f64>>,
    /// Patterns whose trips the modification changed: for `"add_route"`
    /// the one it added, for `"reroute"` those the selected trips left.
    pub patterns: Vec<u32>,
    /// Stops added to the network (`"add_stops"`); 0 for the others.
    pub stops_added: Vec<u32>,
    /// Scheduled trips selected, and the trips in their place afterwards
    /// (for `"reroute"`, the same trips on their new way).
    pub trips_before: Vec<u32>,
    #[allow(missing_docs)]
    pub trips_after: Vec<u32>,
    /// Departures of the selected parts of the periods of frequency
    /// trips (one at the start of each period and every headway after
    /// it, before its end), and those of the periods in their place
    /// afterwards. For `"add_route"`, none before and those of the new
    /// trip after.
    pub departures_before: Vec<u64>,
    #[allow(missing_docs)]
    pub departures_after: Vec<u64>,
}

impl TransitScenarioSummary {
    /// Number of rows.
    pub fn len(&self) -> usize {
        self.modification.len()
    }

    /// Whether there is no row: a network as built.
    pub fn is_empty(&self) -> bool {
        self.modification.is_empty()
    }
}

/// The counts of one modification.
#[derive(Default)]
struct Counts {
    patterns: u32,
    stops: u32,
    trips_before: u64,
    trips_after: u64,
    departures_before: u64,
    departures_after: u64,
}

/// A time of day, from `start` to `end`, the end not included.
#[derive(Clone, Copy)]
struct Period {
    start: i64,
    end: i64,
}

impl Period {
    fn of(m: &TransitModification) -> Period {
        Period {
            start: m.start.map_or(i64::MIN, i64::from),
            end: m.end.map_or(i64::MAX, i64::from),
        }
    }

    fn holds(&self, t: i32) -> bool {
        self.start <= i64::from(t) && i64::from(t) < self.end
    }

    /// The part of the period `e` inside this time of day, if any (an
    /// entry that ends when it starts is inside when its start is).
    fn part(&self, e: &FrequencyEntry) -> Option<(i32, i32)> {
        if e.start >= e.end {
            return self.holds(e.start).then_some((e.start, e.end));
        }
        let start = i64::from(e.start).max(self.start);
        let end = i64::from(e.end).min(self.end);
        // within the entry's own bounds, so they fit
        (start < end).then_some((start as i32, end as i32))
    }

    /// Whether the trip is selected by the time of day.
    fn selects(&self, trip: &TripSchedule) -> bool {
        if trip.is_frequency() {
            trip.frequencies.iter().any(|e| self.part(e).is_some())
        } else {
            trip.departures.first().is_some_and(|&d| self.holds(d))
        }
    }
}

/// Departures of a period: one at its start and every headway after it,
/// before its end (as [`transit_supply`](crate::transit_supply) counts
/// them); none when the headway is not positive.
fn departures(start: i32, end: i32, headway: i32) -> u64 {
    if headway <= 0 || end <= start {
        return 0;
    }
    let span = (i64::from(end) - i64::from(start)) as u64;
    span.div_ceil(headway as u64)
}

/// `e` cut by a time of day: the part before it, the part inside it and
/// the part after it, each `None` when empty.
type Cut = (
    Option<FrequencyEntry>,
    Option<FrequencyEntry>,
    Option<FrequencyEntry>,
);

fn cut(e: &FrequencyEntry, period: &Period) -> Cut {
    let Some((start, end)) = period.part(e) else {
        return (Some(*e), None, None);
    };
    let piece = |start: i32, end: i32| (start < end).then_some(FrequencyEntry { start, end, ..*e });
    let inside = Some(FrequencyEntry { start, end, ..*e });
    (piece(e.start, start), inside, piece(end, e.end))
}

/// The trips of one pattern a modification selects, as indices into its
/// trips, and for [`TransitChange::AdjustSpeed`] the stretch.
struct Selected {
    pattern: usize,
    trips: Vec<usize>,
    /// Positions in the pattern of the first and the last stop of the
    /// stretch.
    stretch: (usize, usize),
}

fn invalid(label: &str, why: String) -> RouteError {
    RouteError::Invalid(format!("{label}: {why}"))
}

fn quoted(ids: &[String]) -> String {
    ids.iter()
        .map(|id| format!("'{id}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The trips `m` selects, by pattern; an error when an id names nothing
/// or no trip is left, saying at which step.
fn select(
    layer: &TransitLayer,
    m: &TransitModification,
    label: &str,
) -> Result<Vec<Selected>, RouteError> {
    if m.route_ids.is_empty() {
        return Err(invalid(label, "no route_id was given".into()));
    }
    if let Some(d) = m.direction_id.filter(|&d| d > 1) {
        return Err(invalid(
            label,
            format!("direction_id must be 0 or 1, not {d}"),
        ));
    }
    if let (Some(s), Some(e)) = (m.start, m.end) {
        if s >= e {
            return Err(invalid(
                label,
                format!("the time of day must end after it starts (start {s} s, end {e} s)"),
            ));
        }
    }
    let of_routes = |p: &Pattern| m.route_ids.contains(&p.route_id);
    for id in &m.route_ids {
        if !layer.patterns.iter().any(|p| p.route_id == *id) {
            return Err(invalid(
                label,
                format!(
                    "the network has no route with the route_id '{id}' (ids are those of the \
                     feed, as in the table of trip patterns)"
                ),
            ));
        }
    }
    let routes = quoted(&m.route_ids);
    for &p in &m.patterns {
        match layer.patterns.get(p as usize) {
            None => {
                return Err(invalid(
                    label,
                    format!(
                        "there is no pattern {p}: the network has {} patterns, numbered from 0",
                        layer.patterns.len()
                    ),
                ))
            }
            Some(pat) if !of_routes(pat) => {
                return Err(invalid(
                    label,
                    format!(
                        "pattern {p} is of route '{}', not of the routes selected ({routes})",
                        pat.route_id
                    ),
                ))
            }
            Some(_) => {}
        }
    }
    let candidates: Vec<usize> = (0..layer.patterns.len())
        .filter(|&p| of_routes(&layer.patterns[p]))
        .filter(|&p| m.patterns.is_empty() || m.patterns.contains(&(p as u32)))
        .collect();
    let trips_of = |p: usize| layer.patterns[p].trips.iter();
    let wanted: HashSet<&str> = m.trip_ids.iter().map(String::as_str).collect();
    if !wanted.is_empty() {
        let found: HashSet<&str> = candidates
            .iter()
            .flat_map(|&p| trips_of(p))
            .map(|t| t.trip_id.as_str())
            .filter(|id| wanted.contains(id))
            .collect();
        if let Some(id) = m.trip_ids.iter().find(|id| !found.contains(id.as_str())) {
            let within = if m.patterns.is_empty() {
                String::new()
            } else {
                " in the patterns selected".to_string()
            };
            return Err(invalid(
                label,
                format!("there is no trip with the trip_id '{id}' on the routes {routes}{within}"),
            ));
        }
    }
    let by_id = |t: &TripSchedule| wanted.is_empty() || wanted.contains(t.trip_id.as_str());
    let by_direction =
        |t: &TripSchedule| m.direction_id.map_or(true, |d| t.direction_id == Some(d));
    let period = Period::of(m);
    let (mut any_trip, mut any_direction, mut any_period) = (false, false, false);
    let mut selected = Vec::new();
    for &p in &candidates {
        let mut trips = Vec::new();
        for (t, trip) in trips_of(p).enumerate() {
            if !by_id(trip) {
                continue;
            }
            any_trip = true;
            if !by_direction(trip) {
                continue;
            }
            any_direction = true;
            if period.selects(trip) {
                trips.push(t);
            }
        }
        if !trips.is_empty() {
            any_period = true;
            let last = layer.patterns[p].stops.len().saturating_sub(1);
            selected.push(Selected {
                pattern: p,
                trips,
                stretch: (0, last),
            });
        }
    }
    if !any_trip {
        return Err(invalid(
            label,
            format!("the routes {routes} have no trips left in the patterns selected"),
        ));
    }
    if !any_direction {
        return Err(invalid(
            label,
            format!(
                "no trip of the routes {routes} selected has the direction_id {}",
                m.direction_id.unwrap_or(0)
            ),
        ));
    }
    if !any_period {
        let clock = |t: Option<i32>, none: &str| t.map_or(none.to_string(), clock);
        return Err(invalid(
            label,
            format!(
                "no trip of the routes {routes} selected leaves its first stop, and no \
                 frequency period runs, from {} to {}",
                clock(m.start, "the start of the day"),
                clock(m.end, "the end of the day")
            ),
        ));
    }
    let stretch = match &m.change {
        TransitChange::AdjustSpeed {
            from_stop_id,
            to_stop_id,
            ..
        } => Some((from_stop_id.as_ref(), to_stop_id.as_ref())),
        TransitChange::Reroute {
            from_stop_id,
            to_stop_id,
            ..
        } => Some((Some(from_stop_id), Some(to_stop_id))),
        _ => None,
    };
    if let Some(ends) = stretch {
        match ends {
            (None, None) => {}
            (Some(from), Some(to)) => {
                let index = |id: &String| {
                    layer.stop_ids.iter().position(|s| s == id).ok_or_else(|| {
                        invalid(
                            label,
                            format!(
                                "the network has no stop with the stop_id '{id}' (ids are \
                                 feed_id:stop_id, as in the table of pattern stops)"
                            ),
                        )
                    })
                };
                let (from_stop, to_stop) = (index(from)? as u32, index(to)? as u32);
                selected.retain_mut(|s| {
                    let stops = &layer.patterns[s.pattern].stops;
                    let Some(a) = stops.iter().position(|&x| x == from_stop) else {
                        return false;
                    };
                    let Some(b) = stops[a + 1..].iter().position(|&x| x == to_stop) else {
                        return false;
                    };
                    s.stretch = (a, a + 1 + b);
                    true
                });
                if selected.is_empty() {
                    return Err(invalid(
                        label,
                        format!(
                            "no pattern of the trips selected calls at '{from}' and then at \
                             '{to}'"
                        ),
                    ));
                }
            }
            _ => {
                return Err(invalid(
                    label,
                    "from_stop_id and to_stop_id go together: give both, or neither".into(),
                ))
            }
        }
    }
    Ok(selected)
}

/// `HH:MM:SS` of seconds after midnight.
fn clock(t: i32) -> String {
    let sign = if t < 0 { "-" } else { "" };
    let t = i64::from(t).abs();
    format!("{sign}{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

fn check_factor(factor: f64, label: &str) -> Result<(), RouteError> {
    if factor.is_finite() && factor > 0.0 {
        Ok(())
    } else {
        Err(invalid(
            label,
            format!("factor must be a positive number, not {factor}"),
        ))
    }
}

/// `num / den` rounded to a whole number, halves up; `den` positive.
fn div_round(num: i64, den: i64) -> i64 {
    (2 * num + den).div_euclid(2 * den)
}

fn first_departure(t: &TripSchedule) -> i32 {
    t.departures.first().copied().unwrap_or(0)
}

/// The order of the trips of a pattern: by first departure, those of
/// equal departure by `trip_id` (the order a build gives them).
fn sort_trips(trips: &mut [TripSchedule]) {
    trips.sort_by(|a, b| {
        (first_departure(a), a.trip_id.as_str()).cmp(&(first_departure(b), b.trip_id.as_str()))
    });
}

/// `<id>:<letter><k>` with the first `k` from 1 that is not in `used`,
/// which then holds it.
fn free_id(id: &str, letter: char, used: &mut HashSet<String>) -> String {
    let mut k = 1u64;
    loop {
        let new = format!("{id}:{letter}{k}");
        if used.insert(new.clone()) {
            return new;
        }
        k += 1;
    }
}

fn too_large(label: &str, trip: &str) -> RouteError {
    invalid(
        label,
        format!("the times of trip '{trip}' would be too large to be times of a day"),
    )
}

/// [`TransitChange::ScaleFrequency`] on the trips `chosen` of `pattern`.
fn scale(
    pattern: &Pattern,
    chosen: &[usize],
    period: &Period,
    factor: f64,
    counts: &mut Counts,
    label: &str,
) -> Result<Vec<TripSchedule>, RouteError> {
    let mut is_chosen = vec![false; pattern.trips.len()];
    chosen.iter().for_each(|&t| is_chosen[t] = true);
    let mut used: HashSet<String> = pattern.trips.iter().map(|t| t.trip_id.clone()).collect();
    let mut out = Vec::with_capacity(pattern.trips.len());
    // scheduled trips chosen, by service, each in the pattern's order
    let mut groups: BTreeMap<u32, Vec<&TripSchedule>> = BTreeMap::new();
    for (t, trip) in pattern.trips.iter().enumerate() {
        if !is_chosen[t] {
            out.push(trip.clone());
        } else if trip.is_frequency() {
            let mut new = trip.clone();
            new.frequencies.clear();
            for e in &trip.frequencies {
                let (before, inside, after) = cut(e, period);
                let Some(inside) = inside else {
                    new.frequencies.push(*e);
                    continue;
                };
                let was = departures(inside.start, inside.end, inside.headway);
                counts.departures_before += was;
                let headway = if e.headway > 0 {
                    let h = (f64::from(e.headway) / factor + 0.5).floor();
                    h.clamp(1.0, f64::from(i32::MAX)) as i32
                } else {
                    e.headway
                };
                if headway == e.headway {
                    counts.departures_after += was;
                    new.frequencies.push(*e);
                    continue;
                }
                counts.departures_after += departures(inside.start, inside.end, headway);
                new.frequencies.extend(before);
                new.frequencies.push(FrequencyEntry { headway, ..inside });
                new.frequencies.extend(after);
            }
            out.push(new);
        } else {
            groups.entry(trip.service).or_default().push(trip);
        }
    }
    for old in groups.into_values() {
        let n = old.len();
        counts.trips_before += n as u64;
        let scaled = if n == 1 {
            1.0
        } else {
            (n as f64 * factor + 0.5).floor().max(1.0)
        };
        if scaled > MAX_GROUP_TRIPS {
            return Err(invalid(
                label,
                format!(
                    "a factor of {factor} would make {scaled} trips of the {n} trips of one \
                     pattern and service of route '{}': too many",
                    pattern.route_id
                ),
            ));
        }
        let m = scaled as usize;
        counts.trips_after += m as u64;
        if m == n {
            out.extend(old.into_iter().cloned());
            continue;
        }
        let d: Vec<i64> = old.iter().map(|t| i64::from(first_departure(t))).collect();
        // each new trip: its departure and the old trip it takes its
        // times from
        let mut new: Vec<(i64, usize)> = Vec::with_capacity(m);
        for j in 0..m {
            // its position among the old trips, num / den
            let (num, den) = if m == 1 {
                (n as i64 - 1, 2)
            } else {
                (j as i64 * (n as i64 - 1), m as i64 - 1)
            };
            let i = (num / den) as usize;
            let rem = num % den;
            let (dep, model) = if rem == 0 {
                (d[i], i)
            } else {
                let dep = d[i] + div_round(rem * (d[i + 1] - d[i]), den);
                (
                    dep,
                    if dep - d[i] <= d[i + 1] - dep {
                        i
                    } else {
                        i + 1
                    },
                )
            };
            new.push((dep, model));
        }
        // of the new trips of one model, the nearest to it keeps its name
        let mut keeps: Vec<Option<usize>> = vec![None; n];
        for (j, &(dep, model)) in new.iter().enumerate() {
            let nearer = |k: usize| (new[k].0 - d[model]).abs() <= (dep - d[model]).abs();
            if !keeps[model].is_some_and(nearer) {
                keeps[model] = Some(j);
            }
        }
        for (j, &(dep, model)) in new.iter().enumerate() {
            let from = old[model];
            let shift = dep - d[model];
            let moved = |times: &[i32]| -> Result<Vec<i32>, RouteError> {
                times
                    .iter()
                    .map(|&t| i32::try_from(i64::from(t) + shift))
                    .collect::<Result<_, _>>()
                    .map_err(|_| too_large(label, &from.trip_id))
            };
            let kept = keeps[model] == Some(j);
            out.push(TripSchedule {
                trip_id: if kept {
                    from.trip_id.clone()
                } else {
                    free_id(&from.trip_id, 's', &mut used)
                },
                direction_id: from.direction_id,
                block_id: if kept { from.block_id.clone() } else { None },
                service: from.service,
                arrivals: moved(&from.arrivals)?,
                departures: moved(&from.departures)?,
                frequencies: Vec::new(),
            });
        }
    }
    sort_trips(&mut out);
    Ok(out)
}

/// [`TransitChange::RemoveTrips`] on the trips `chosen` of `pattern`.
fn remove(
    pattern: &Pattern,
    chosen: &[usize],
    period: &Period,
    counts: &mut Counts,
) -> Vec<TripSchedule> {
    let mut is_chosen = vec![false; pattern.trips.len()];
    chosen.iter().for_each(|&t| is_chosen[t] = true);
    let mut out = Vec::with_capacity(pattern.trips.len());
    for (t, trip) in pattern.trips.iter().enumerate() {
        if !is_chosen[t] {
            out.push(trip.clone());
        } else if trip.is_frequency() {
            let mut left = Vec::with_capacity(trip.frequencies.len() + 1);
            for e in &trip.frequencies {
                let (before, inside, after) = cut(e, period);
                if let Some(inside) = inside {
                    counts.departures_before +=
                        departures(inside.start, inside.end, inside.headway);
                }
                left.extend(before);
                left.extend(after);
            }
            if !left.is_empty() {
                out.push(TripSchedule {
                    frequencies: left,
                    ..trip.clone()
                });
            }
        } else {
            counts.trips_before += 1;
        }
    }
    out
}

/// The times of `trip` with the running times of the stretch divided by
/// `factor` (see [`TransitChange::AdjustSpeed`]).
fn retimed(
    trip: &TripSchedule,
    (a, b): (usize, usize),
    factor: f64,
    label: &str,
) -> Result<(Vec<i32>, Vec<i32>), RouteError> {
    let n = trip.arrivals.len().min(trip.departures.len());
    let arr: Vec<i64> = trip.arrivals.iter().map(|&t| i64::from(t)).collect();
    let dep: Vec<i64> = trip.departures.iter().map(|&t| i64::from(t)).collect();
    let (mut new_arr, mut new_dep) = (arr.clone(), dep.clone());
    // the running time from the first stop of the stretch, before and
    // after
    let (mut run, mut new_run) = (0i64, 0i64);
    for i in a..b.min(n.saturating_sub(1)) {
        run += arr[i + 1] - dep[i];
        let scaled = (run as f64 / factor + 0.5).floor();
        if scaled.abs() > 1e15 {
            return Err(too_large(label, &trip.trip_id));
        }
        let hop = scaled as i64 - new_run;
        new_run = scaled as i64;
        new_arr[i + 1] = new_dep[i] + hop;
        new_dep[i + 1] = new_arr[i + 1] + (dep[i + 1] - arr[i + 1]);
    }
    let shift = new_run - run;
    for i in b + 1..n {
        new_arr[i] = arr[i] + shift;
        new_dep[i] = dep[i] + shift;
    }
    let fit = |times: Vec<i64>| -> Result<Vec<i32>, RouteError> {
        times
            .into_iter()
            .map(i32::try_from)
            .collect::<Result<_, _>>()
            .map_err(|_| too_large(label, &trip.trip_id))
    };
    Ok((fit(new_arr)?, fit(new_dep)?))
}

/// [`TransitChange::AdjustSpeed`] on the trips `chosen` of `pattern`.
fn speed(
    pattern: &Pattern,
    sel: &Selected,
    period: &Period,
    factor: f64,
    counts: &mut Counts,
    label: &str,
) -> Result<Vec<TripSchedule>, RouteError> {
    let mut is_chosen = vec![false; pattern.trips.len()];
    sel.trips.iter().for_each(|&t| is_chosen[t] = true);
    let mut used: HashSet<String> = pattern.trips.iter().map(|t| t.trip_id.clone()).collect();
    let mut out = Vec::with_capacity(pattern.trips.len());
    for (t, trip) in pattern.trips.iter().enumerate() {
        if !is_chosen[t] {
            out.push(trip.clone());
            continue;
        }
        let (arrivals, departures_) = retimed(trip, sel.stretch, factor, label)?;
        if !trip.is_frequency() {
            counts.trips_before += 1;
            counts.trips_after += 1;
            out.push(TripSchedule {
                arrivals,
                departures: departures_,
                ..trip.clone()
            });
            continue;
        }
        let (mut inside, mut outside) = (Vec::new(), Vec::new());
        for e in &trip.frequencies {
            let (before, part, after) = cut(e, period);
            outside.extend(before);
            inside.extend(part);
            outside.extend(after);
        }
        let count = |list: &[FrequencyEntry]| -> u64 {
            list.iter()
                .map(|e| departures(e.start, e.end, e.headway))
                .sum()
        };
        let same = arrivals == trip.arrivals && departures_ == trip.departures;
        if same {
            // nothing to tell apart: the periods stay whole
            let whole: Vec<FrequencyEntry> = trip
                .frequencies
                .iter()
                .filter_map(|e| {
                    period
                        .part(e)
                        .map(|(start, end)| FrequencyEntry { start, end, ..*e })
                })
                .collect();
            counts.departures_before += count(&whole);
            counts.departures_after += count(&whole);
            out.push(trip.clone());
            continue;
        }
        counts.departures_before += count(&inside);
        counts.departures_after += count(&inside);
        if outside.is_empty() {
            out.push(TripSchedule {
                arrivals,
                departures: departures_,
                ..trip.clone()
            });
            continue;
        }
        out.push(TripSchedule {
            frequencies: outside,
            ..trip.clone()
        });
        out.push(TripSchedule {
            trip_id: free_id(&trip.trip_id, 'a', &mut used),
            arrivals,
            departures: departures_,
            frequencies: inside,
            ..trip.clone()
        });
    }
    sort_trips(&mut out);
    Ok(out)
}

/// What a build derives from the trips of a pattern.
fn refresh(pattern: &mut Pattern) {
    let mut services: Vec<u32> = pattern.trips.iter().map(|t| t.service).collect();
    services.sort_unstable();
    services.dedup();
    pattern.services = services;
    pattern.has_frequencies = pattern.trips.iter().any(TripSchedule::is_frequency);
    pattern.has_schedules = pattern.trips.iter().any(|t| !t.is_frequency());
}

/// Apply `m`, the modification `label` names, to `layer`.
fn apply_one(
    layer: &mut TransitLayer,
    m: &TransitModification,
    label: &str,
) -> Result<Counts, RouteError> {
    if let Some(factor) = m.change.factor() {
        check_factor(factor, label)?;
    }
    let selected = select(layer, m, label)?;
    let period = Period::of(m);
    let mut counts = Counts::default();
    for sel in &selected {
        let pattern = &layer.patterns[sel.pattern];
        let trips = match &m.change {
            TransitChange::ScaleFrequency { factor } => {
                scale(pattern, &sel.trips, &period, *factor, &mut counts, label)?
            }
            TransitChange::RemoveTrips => remove(pattern, &sel.trips, &period, &mut counts),
            TransitChange::AdjustSpeed { factor, .. } => {
                speed(pattern, sel, &period, *factor, &mut counts, label)?
            }
            TransitChange::AddStops { .. }
            | TransitChange::AddRoute { .. }
            | TransitChange::Reroute { .. } => unreachable!("applied in `lines`"),
        };
        if trips != *pattern.trips {
            // the trips of this layer's pattern alone
            let pattern = &mut layer.patterns[sel.pattern];
            pattern.trips = trips.into();
            refresh(pattern);
            counts.patterns += 1;
        }
    }
    Ok(counts)
}

/// The work of [`crate::apply_transit_scenario`].
pub(crate) fn apply(
    network: &Network,
    modifications: &[TransitModification],
) -> Result<Network, RouteError> {
    let (layer, _) = network.transit_parts()?;
    // the large tables and the patterns of the copy are those of the
    // original, by reference count
    let mut layer = layer.clone();
    let mut summary = network.scenario().clone();
    let mut state = lines::State::new(network);
    for (k, m) in modifications.iter().enumerate() {
        let label = format!("modification {} ({})", k + 1, m.change.name());
        let counts = match &m.change {
            TransitChange::AddStops { .. } => lines::add_stops(&mut layer, &mut state, m, &label)?,
            TransitChange::AddRoute { .. } => lines::add_route(&mut layer, &mut state, m, &label)?,
            TransitChange::Reroute { .. } => lines::reroute(&mut layer, &mut state, m, &label)?,
            _ => apply_one(&mut layer, m, &label)?,
        };
        let count = |x: u64| u32::try_from(x).unwrap_or(u32::MAX);
        summary
            .modification
            .push(summary.modification.len() as u32 + 1);
        summary.kind.push(m.change.name().to_string());
        summary.route_id.push(m.route_ids.join("|"));
        summary.factor.push(m.change.factor());
        summary.patterns.push(counts.patterns);
        summary.stops_added.push(counts.stops);
        summary.trips_before.push(count(counts.trips_before));
        summary.trips_after.push(count(counts.trips_after));
        summary.departures_before.push(counts.departures_before);
        summary.departures_after.push(counts.departures_after);
    }
    layer.has_frequencies = layer.patterns.iter().any(|p| p.has_frequencies);
    layer.has_schedules = layer.patterns.iter().any(|p| p.has_schedules);
    Ok(state.finish(layer, summary))
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_lines;

/// One modification as the packages hand it: its type by name and every
/// argument of every type in one flat record, the ones a type does not
/// take left empty. Kept here so that the packages and the command line
/// name the types and read the arguments in one way.
#[doc(hidden)]
#[allow(missing_docs)]
#[derive(Debug, Clone, Default)]
pub struct ModificationFields {
    /// `"scale_frequency"`, `"remove_trips"`, `"adjust_speed"`,
    /// `"add_stops"`, `"add_route"` or `"reroute"`.
    pub kind: String,
    pub route_ids: Vec<String>,
    pub direction_id: Option<u8>,
    pub patterns: Vec<u32>,
    pub trip_ids: Vec<String>,
    pub start: Option<i32>,
    pub end: Option<i32>,
    pub factor: Option<f64>,
    pub from_stop_id: Option<String>,
    pub to_stop_id: Option<String>,
    /// The new stops of `add_stops`, the stops of `add_route`, the stops
    /// in between of `reroute`.
    pub stop_ids: Vec<String>,
    /// Of `add_stops`, one for each of `stop_ids`.
    pub stop_lat: Vec<f64>,
    pub stop_lon: Vec<f64>,
    /// Of `add_stops`: empty, or one for each of `stop_ids`.
    pub stop_names: Vec<Option<String>>,
    /// Of `add_route`, one for each period.
    pub headway_start: Vec<i32>,
    pub headway_end: Vec<i32>,
    pub headway: Vec<i32>,
    /// Of `add_route` and `reroute`: one of the two.
    pub speed: Option<f64>,
    pub times: Option<Vec<i32>>,
    pub dwell: Option<i32>,
    /// Of `add_route`: the name of a [`TransitMode`](crate::TransitMode).
    pub mode: Option<String>,
    pub route_short_name: Option<String>,
    pub service_id: Option<String>,
}

impl ModificationFields {
    /// The modification, or what is wrong with the record.
    pub fn modification(self) -> Result<TransitModification, String> {
        let kind = self.kind.clone();
        let factor = || self.factor.ok_or_else(|| format!("{kind} needs a factor"));
        let times = || match (self.speed, self.times.clone()) {
            (Some(speed), None) => Ok(StretchTimes::Speed(speed)),
            (None, Some(times)) => Ok(StretchTimes::Times(times)),
            _ => Err(format!("{kind} needs a speed or times, one of the two")),
        };
        let change = match kind.as_str() {
            "scale_frequency" => TransitChange::ScaleFrequency { factor: factor()? },
            "remove_trips" => TransitChange::RemoveTrips,
            "adjust_speed" => TransitChange::AdjustSpeed {
                factor: factor()?,
                from_stop_id: self.from_stop_id,
                to_stop_id: self.to_stop_id,
            },
            "add_stops" => {
                let n = self.stop_ids.len();
                if self.stop_lat.len() != n
                    || self.stop_lon.len() != n
                    || !(self.stop_names.is_empty() || self.stop_names.len() == n)
                {
                    return Err("add_stops needs one lat and one lon for each stop".into());
                }
                let mut names = self.stop_names.into_iter();
                TransitChange::AddStops {
                    stops: self
                        .stop_ids
                        .into_iter()
                        .zip(self.stop_lat.iter().zip(&self.stop_lon))
                        .map(|(id, (&lat, &lon))| {
                            let mut stop = NewStop::new(id, lat, lon);
                            stop.stop_name = names.next().flatten();
                            stop
                        })
                        .collect(),
                }
            }
            "add_route" => {
                let n = self.headway.len();
                if self.headway_start.len() != n || self.headway_end.len() != n {
                    return Err("add_route needs one start and one end for each headway".into());
                }
                let mode = match &self.mode {
                    None => crate::TransitMode::Bus,
                    Some(name) => crate::TransitMode::from_name(name).ok_or_else(|| {
                        format!("add_route: '{name}' is not a mode of public transport")
                    })?,
                };
                TransitChange::AddRoute {
                    stops: self.stop_ids,
                    headways: (0..n)
                        .map(|k| {
                            HeadwayPeriod::new(
                                self.headway_start[k],
                                self.headway_end[k],
                                self.headway[k],
                            )
                        })
                        .collect(),
                    times: times()?,
                    dwell: self.dwell.unwrap_or(0),
                    mode,
                    route_short_name: self.route_short_name,
                    service_id: self.service_id,
                }
            }
            "reroute" => TransitChange::Reroute {
                from_stop_id: self.from_stop_id.ok_or("reroute needs a from_stop_id")?,
                to_stop_id: self.to_stop_id.ok_or("reroute needs a to_stop_id")?,
                via: self.stop_ids,
                times: times()?,
                dwell: self.dwell.unwrap_or(0),
            },
            other => return Err(format!("unknown modification '{other}'")),
        };
        let mut m = TransitModification::new(change, self.route_ids);
        m.direction_id = self.direction_id;
        m.patterns = self.patterns;
        m.trip_ids = self.trip_ids;
        m.start = self.start;
        m.end = self.end;
        Ok(m)
    }
}
