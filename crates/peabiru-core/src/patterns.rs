//! The trip patterns and timetables of a network as tables
//! ([`transit_patterns`](crate::transit_patterns)): what the routing
//! functions ride on, for loading demand on routes, headways, cycle times
//! and the stops between the two ends of a ride of an itinerary.

use crate::street::StreetNetwork;
use crate::transit::raptor::route_type_mode;
use crate::{RouteError, TransitLayer};

/// The trip patterns of a network and their timetables, made by
/// [`transit_patterns`](crate::transit_patterns). A trip pattern is the
/// trips of one route that call at the same stops in the same order with
/// the same boarding and alighting rules; the routing functions ride
/// patterns, and a ride of an itinerary names its pattern
/// ([`ItineraryLeg::pattern`](crate::ItineraryLeg::pattern)).
///
/// The tables hold the timetable the network routes on: trips left out
/// when it was built (see [`DroppedTrips`](crate::DroppedTrips)) and
/// on-demand trips are not in them, and stop times without a time are
/// filled in as the routing functions fill them (interpolated between
/// the timed stops).
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct TransitPatterns {
    /// One row per pattern.
    pub patterns: PatternRows,
    /// One row per stop of each pattern, in order.
    pub pattern_stops: PatternStops,
    /// One row per trip, by pattern and, within it, by first departure.
    pub trips: PatternTrips,
    /// One row per trip and stop, in the order of `trips` and then of the
    /// stops; `None` unless asked for.
    pub stop_times: Option<PatternStopTimes>,
    /// One row per period of `frequencies.txt` of each frequency trip;
    /// empty when the feeds have none.
    pub frequencies: PatternFrequencies,
}

/// The patterns of [`TransitPatterns`], one row each, in pattern order
/// (the order of the rows of [`TransitRoutes`](crate::TransitRoutes)).
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct PatternRows {
    /// The pattern's index, from 0 (the row number).
    pub pattern: Vec<u32>,
    /// GTFS `route_id`, as in the feed (not prefixed): the `route` of a
    /// ride of an itinerary.
    pub route_id: Vec<String>,
    /// GTFS `direction_id` (0 or 1) of the pattern's trips; `None` when
    /// they have none (or another number), when they do not all have the
    /// same one, and for a pattern without trips.
    pub direction_id: Vec<Option<u8>>,
    /// The transit mode, named as the rides of itineraries are (`"BUS"`,
    /// `"RAIL"`, `"SUBWAY"`, `"TRAM"`, `"FERRY"`, `"CABLE_CAR"`,
    /// `"GONDOLA"`, `"FUNICULAR"` or `"AIR"`).
    pub mode: Vec<&'static str>,
    /// Number of stops (rows of [`PatternStops`]).
    pub n_stops: Vec<u32>,
    /// Number of trips (rows of [`PatternTrips`]), whatever the days they
    /// run on.
    pub n_trips: Vec<u32>,
    /// GTFS `shape_id` of the shape rides of the pattern are drawn along
    /// (that of the first trip of the pattern read from the feed), as in
    /// the feed; `None` for a pattern drawn straight from stop to stop.
    pub shape_id: Vec<Option<String>>,
}

/// The stops of each pattern of [`TransitPatterns`], by pattern and
/// position.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct PatternStops {
    /// The pattern's index, from 0.
    pub pattern: Vec<u32>,
    /// The position of the stop in the pattern, from 1. It is **not**
    /// GTFS's `stop_sequence`, whose numbers need not start at 1 or be
    /// consecutive and can differ between the trips of one pattern.
    pub stop_sequence: Vec<u32>,
    /// The stop, `feed_id:stop_id`: as
    /// [`TransitStops::stop_id`](crate::TransitStops::stop_id) and
    /// [`ItineraryLeg::board_stop_id`](crate::ItineraryLeg::board_stop_id)
    /// give it. A pattern can call at a stop more than once.
    pub stop_id: Vec<String>,
    /// Whether the pattern's vehicles can be boarded at the stop (GTFS
    /// `pickup_type` other than 1).
    pub pickup: Vec<bool>,
    /// Whether they can be left at the stop (`drop_off_type` other than 1).
    pub dropoff: Vec<bool>,
    /// Metres from the first stop of the pattern to this one along the
    /// line itineraries draw for a ride of the pattern (its GTFS shape cut
    /// at the stops or, without a shape, straight lines between the stops'
    /// places on the streets), so that the difference between two stops is
    /// the `distance` of a ride between them, before rounding. `None` for
    /// every stop of a pattern whose line cannot be drawn, and of a
    /// pattern without a shape with a stop that is not linked to the
    /// streets.
    pub shape_dist: Vec<Option<f64>>,
}

/// The trips of [`TransitPatterns`]: by pattern and, within a pattern, by
/// first departure (trips of equal departure in the order of their
/// `trip_id`).
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct PatternTrips {
    /// GTFS `trip_id`, as in the feed (not prefixed). With feeds that
    /// share trip ids, a row is named by `pattern` and `trip_id` together.
    pub trip_id: Vec<String>,
    /// The trip's pattern, from 0.
    pub pattern: Vec<u32>,
    /// GTFS `service_id`, as in the feed.
    pub service_id: Vec<String>,
    /// GTFS `direction_id`, 0 or 1; `None` when blank or anything else.
    pub direction_id: Vec<Option<u8>>,
    /// When the trip leaves its first stop and reaches its last, seconds
    /// after midnight of the service day (they pass 86400 for a trip that
    /// runs past midnight). For a `frequency` trip they count from the
    /// vehicle's start instead (the first is its dwell at the first stop,
    /// the last its running time).
    pub first_departure: Vec<i32>,
    #[allow(missing_docs)]
    pub last_arrival: Vec<i32>,
    /// A trip of `frequencies.txt`: its times are a template that
    /// vehicles repeat during the periods of that table.
    pub frequency: Vec<bool>,
}

/// The stop times of [`TransitPatterns`], one row per trip and stop of its
/// pattern.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct PatternStopTimes {
    /// GTFS `trip_id`, as in [`PatternTrips`].
    pub trip_id: Vec<String>,
    /// The trip's pattern, from 0.
    pub pattern: Vec<u32>,
    /// The position of the stop in the pattern, from 1, as in
    /// [`PatternStops::stop_sequence`].
    pub stop_sequence: Vec<u32>,
    /// When the trip reaches and leaves the stop, seconds after midnight
    /// of the service day; for a trip of `frequencies.txt`, seconds after
    /// the vehicle's start (see [`PatternTrips::frequency`]).
    pub arrival: Vec<i32>,
    #[allow(missing_docs)]
    pub departure: Vec<i32>,
}

/// The periods of the frequency trips of [`TransitPatterns`] (the rows of
/// GTFS `frequencies.txt` the network routes on): in the order of
/// [`PatternTrips`] and, within a trip, by start. During a period a vehicle
/// leaves the first stop of the trip every `headway` seconds, each with
/// the times of the trip's rows in [`PatternStopTimes`] counted from its
/// start.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct PatternFrequencies {
    /// GTFS `trip_id`, as in [`PatternTrips`].
    pub trip_id: Vec<String>,
    /// The trip's pattern, from 0.
    pub pattern: Vec<u32>,
    /// When the period starts and ends, seconds after midnight of the
    /// service day: vehicles start at `start`, `start + headway`, ...
    /// before `end`.
    pub start: Vec<i32>,
    #[allow(missing_docs)]
    pub end: Vec<i32>,
    /// Seconds between vehicles (GTFS `headway_secs`).
    pub headway: Vec<i32>,
    /// GTFS `exact_times = 1`: the vehicles leave exactly at `start`,
    /// `start + headway`, ...; otherwise the headway is kept but the
    /// times of the day are not fixed.
    pub exact_times: Vec<bool>,
}

/// The name of the transit mode of a GTFS `route_type`, as the tables
/// give it.
pub(crate) fn mode_name(route_type: i32) -> Result<&'static str, RouteError> {
    match route_type_mode(route_type) {
        Some(Some(m)) => Ok(m.name()),
        Some(None) => Ok("AIR"),
        None => Err(RouteError::Invalid(format!(
            "Unknown GTFS route_type code: {route_type}"
        ))),
    }
}

/// The work of [`crate::transit_patterns`].
pub(crate) fn transit_patterns(
    net: &StreetNetwork,
    layer: &TransitLayer,
    stop_times: bool,
) -> Result<TransitPatterns, RouteError> {
    let mut t = TransitPatterns {
        stop_times: stop_times.then(PatternStopTimes::default),
        ..TransitPatterns::default()
    };
    for (p, pat) in layer.patterns.iter().enumerate() {
        let index = p as u32;
        let mode = mode_name(pat.route_type)?;
        let mut directions = pat.trips.iter().map(|trip| trip.direction_id);
        let direction = directions
            .next()
            .flatten()
            .filter(|d| directions.all(|other| other == Some(*d)));
        let rows = &mut t.patterns;
        rows.pattern.push(index);
        rows.route_id.push(pat.route_id.clone());
        rows.direction_id.push(direction);
        rows.mode.push(mode);
        rows.n_stops.push(pat.stops.len() as u32);
        rows.n_trips.push(pat.trips.len() as u32);
        rows.shape_id.push(
            layer
                .pattern_shape
                .get(p)
                .copied()
                .flatten()
                .and_then(|s| layer.shape_ids.get(s as usize).cloned()),
        );

        let dists = crate::itinerary::stop_distances(net, layer, p);
        let stops = &mut t.pattern_stops;
        for (k, &s) in pat.stops.iter().enumerate() {
            stops.pattern.push(index);
            stops.stop_sequence.push(k as u32 + 1);
            stops.stop_id.push(layer.stop_ids[s as usize].clone());
            stops
                .pickup
                .push(pat.pickups.get(k).copied().unwrap_or(true));
            stops
                .dropoff
                .push(pat.dropoffs.get(k).copied().unwrap_or(true));
            stops.shape_dist.push(dists.as_ref().map(|d| d[k]));
        }

        for trip in &pat.trips {
            let trips = &mut t.trips;
            trips.trip_id.push(trip.trip_id.clone());
            trips.pattern.push(index);
            trips.service_id.push(
                layer
                    .service_ids
                    .get(trip.service as usize)
                    .cloned()
                    .unwrap_or_default(),
            );
            trips.direction_id.push(trip.direction_id);
            trips
                .first_departure
                .push(trip.departures.first().copied().unwrap_or(0));
            trips
                .last_arrival
                .push(trip.arrivals.last().copied().unwrap_or(0));
            trips.frequency.push(trip.is_frequency());
            for entry in &trip.frequencies {
                let f = &mut t.frequencies;
                f.trip_id.push(trip.trip_id.clone());
                f.pattern.push(index);
                f.start.push(entry.start);
                f.end.push(entry.end);
                f.headway.push(entry.headway);
                f.exact_times.push(entry.exact);
            }
            if let Some(st) = &mut t.stop_times {
                for (k, (&a, &d)) in trip.arrivals.iter().zip(&trip.departures).enumerate() {
                    st.trip_id.push(trip.trip_id.clone());
                    st.pattern.push(index);
                    st.stop_sequence.push(k as u32 + 1);
                    st.arrival.push(a);
                    st.departure.push(d);
                }
            }
        }
    }
    Ok(t)
}
