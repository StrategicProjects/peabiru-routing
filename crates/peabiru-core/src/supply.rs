//! What the timetable of a network offers on a date, as tables: trips,
//! headways, running times, distance, vehicle-hours and vehicle-kilometres
//! per route and time band ([`transit_supply`](crate::transit_supply)),
//! and the vehicles needed to run the day's trips, trip by trip
//! ([`transit_vehicles`](crate::transit_vehicles)).
//!
//! Both read the trips whose service runs on the date. A trip of
//! `frequencies.txt` stands for its departures: one at the start of each
//! of its periods and every headway after it, before the period's end,
//! each a trip with the running time of the template.

use crate::street::StreetNetwork;
use crate::transit::matrix::weekday;
use crate::{RouteError, TransitLayer};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

/// The most departures a day may have once frequency trips are expanded:
/// beyond it the functions refuse rather than fill the memory.
const MAX_DEPARTURES: usize = 5_000_000;
/// The most rows of [`VehiclesInService`].
const MAX_IN_SERVICE_ROWS: usize = 20_000_000;

/// What a row of [`TransitSupply`] is the supply of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum SupplyBy {
    /// A route and a direction (GTFS `direction_id` of the trips; the
    /// trips without one are a group of their own).
    #[default]
    RouteDirection,
    /// A route, both directions together.
    Route,
    /// A trip pattern (see [`TransitPatterns`](crate::TransitPatterns)).
    Pattern,
}

/// Parameters of [`transit_supply`](crate::transit_supply).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SupplyParams {
    /// The time bands, each `(start, end)` in seconds after midnight of
    /// the service day, the end not included; they can pass 86400, as GTFS
    /// times do, and must not overlap. A trip is counted in the band its
    /// departure from its first stop falls in, and in none when it falls
    /// in no band. Empty (the default): one band, from 0 to 86400,
    /// stretched to whole hours to hold every departure of the day when
    /// some are outside it.
    pub time_bands: Vec<(i32, i32)>,
    /// What each row is the supply of.
    pub by: SupplyBy,
    /// Seconds a vehicle stands at each end of a round trip, in
    /// [`TransitSupply::cycle_time`]; 600 by default, not negative.
    pub layover: i32,
}

impl Default for SupplyParams {
    fn default() -> Self {
        SupplyParams {
            time_bands: Vec::new(),
            by: SupplyBy::default(),
            layover: 600,
        }
    }
}

/// The supply of a network on a date, made by
/// [`transit_supply`](crate::transit_supply): one row per group (see
/// [`SupplyBy`]) and time band with at least one trip, by group (routes in
/// the order of the network, directions 0, 1 and then none; or patterns)
/// and then by band.
///
/// Quantiles of running times are those of the sorted values without
/// interpolation, the mean of the two neighbours where the quantile falls
/// between two values (for `n` values and the quantile `p`: with `n * p`
/// a whole number `j`, the mean of the `j`th and the next; otherwise the
/// value at the position `n * p` rounded up) — R's `quantile(type = 2)`,
/// NumPy's `"averaged_inverted_cdf"`. They are whole or half seconds.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct TransitSupply {
    /// What the rows are the supply of.
    pub by: SupplyBy,
    /// The pattern, from 0; `None` unless by [`SupplyBy::Pattern`].
    pub pattern: Option<Vec<u32>>,
    /// GTFS `route_id`, as in the feed (not prefixed). Routes of two feeds
    /// with the same id are separate groups.
    pub route_id: Vec<String>,
    /// GTFS `route_short_name`, `None` when blank.
    pub route_short_name: Vec<Option<String>>,
    /// The transit mode, named as in
    /// [`PatternRows::mode`](crate::PatternRows::mode).
    pub mode: Vec<&'static str>,
    /// GTFS `direction_id` of the trips, `None` in a row for those that
    /// have none; the column is `None` unless by
    /// [`SupplyBy::RouteDirection`].
    pub direction_id: Option<Vec<Option<u8>>>,
    /// The band, from 1, in the order they were given.
    pub band: Vec<u32>,
    /// The band's start and end, seconds after midnight.
    pub band_start: Vec<i32>,
    #[allow(missing_docs)]
    pub band_end: Vec<i32>,
    /// Trips that leave their first stop in the band.
    pub trips: Vec<u32>,
    /// The first and the last of those departures, seconds after midnight.
    pub first_departure: Vec<i32>,
    #[allow(missing_docs)]
    pub last_departure: Vec<i32>,
    /// Mean and largest number of seconds between two consecutive
    /// departures of the band (the mean is the last minus the first over
    /// the trips minus one); `None` with fewer than two trips.
    pub headway_mean: Vec<Option<f64>>,
    #[allow(missing_docs)]
    pub headway_max: Vec<Option<i32>>,
    /// Median, 10th and 90th percentile of the running times of the
    /// trips, seconds from the departure from the first stop to the
    /// arrival at the last (see the quantile rule above).
    pub running_time_median: Vec<f64>,
    #[allow(missing_docs)]
    pub running_time_p10: Vec<f64>,
    #[allow(missing_docs)]
    pub running_time_p90: Vec<f64>,
    /// Metres from the first stop to the last along the line of the trips'
    /// pattern ([`PatternStops::shape_dist`](crate::PatternStops::shape_dist)
    /// of its last stop), the mean over the trips when they are of several
    /// patterns; `None` when the line of one of them cannot be measured.
    pub distance: Vec<Option<f64>>,
    /// `distance` over the median running time, km/h; `None` without a
    /// distance or with a median of zero.
    pub speed_kmh: Vec<Option<f64>>,
    /// Hours of the trips, first departure to last arrival, added up.
    pub vehicle_hours: Vec<f64>,
    /// Kilometres of the trips (each the length of its pattern's line)
    /// added up; `None` when one of them cannot be measured.
    pub vehicle_km: Vec<Option<f64>>,
    /// Seconds of a round trip, as a planning formula: by route and
    /// direction, for a route with trips of both directions in the band,
    /// the median running time of direction 0 plus that of direction 1
    /// plus two layovers, the same on both rows; otherwise (a single
    /// direction in the band, trips without a direction, or rows that are
    /// patterns) twice the row's median running time plus two layovers,
    /// with [`cycle_assumed`](Self::cycle_assumed) set. `None` by
    /// [`SupplyBy::Route`], where the two directions are not told apart.
    pub cycle_time: Vec<Option<f64>>,
    /// Vehicles that keep the row's mean headway over the cycle:
    /// `cycle_time / headway_mean`, rounded up. `None` without either, and
    /// with a mean headway of zero. An estimate: the count of
    /// [`transit_vehicles`](crate::transit_vehicles) is that of the
    /// timetable itself.
    pub vehicles: Vec<Option<u32>>,
    /// Whether `cycle_time` assumes that the way back takes as long as
    /// the way of the row; `None` where there is no cycle time.
    pub cycle_assumed: Vec<Option<bool>>,
    /// The routes of the result with trips without a GTFS `direction_id`,
    /// by [`SupplyBy::RouteDirection`] (0 otherwise): their rows without
    /// a direction hold the trips of both directions together (see
    /// [`TransitSupply::direction_note`]).
    pub routes_without_direction: usize,
}

impl TransitSupply {
    /// What the packages say, once per call, when
    /// [`routes_without_direction`](Self::routes_without_direction) is not
    /// 0; `None` otherwise. The packages add, in their own terms, where to
    /// look instead: the rows by pattern ([`SupplyBy::Pattern`]) and
    /// [`transit_vehicles`](crate::transit_vehicles).
    pub fn direction_note(&self) -> Option<String> {
        let n = self.routes_without_direction;
        (n > 0).then(|| {
            let (routes, have, their) = if n == 1 {
                ("route", "has", "Its row")
            } else {
                ("routes", "have", "Their rows")
            };
            format!(
                "{n} {routes} of the result {have} trips without direction_id. {their} \
                 without a direction (one per band) put the trips of both directions \
                 together, so headway_mean, headway_max and vehicles there are not those of \
                 one direction: the headway is about half and the vehicles about twice."
            )
        })
    }
}

/// Parameters of [`transit_vehicles`](crate::transit_vehicles).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct VehiclesParams {
    /// Seconds a vehicle needs between reaching a terminal and leaving it
    /// on its next trip, when trips are chained; 0 by default, not
    /// negative. Blocks of the feed are taken as they are.
    pub layover: i32,
    /// Seconds between the times of [`VehiclesInService`]; 300 by
    /// default, positive.
    pub resolution: i32,
    /// Metres within which two terminals of a route are one place when
    /// trips are chained: stops at most this far apart in a straight line,
    /// directly or through other terminals of the route. 0 (the default):
    /// a vehicle only leaves from the stop it arrived at.
    pub terminal_radius: f64,
}

impl Default for VehiclesParams {
    fn default() -> Self {
        VehiclesParams {
            layover: 0,
            resolution: 300,
            terminal_radius: 0.0,
        }
    }
}

/// The vehicles that run the trips of a date, made by
/// [`transit_vehicles`](crate::transit_vehicles).
///
/// The trips of a route with a GTFS `block_id` are run block by block, a
/// block being one vehicle of that route (a block whose trips overlap in
/// time takes as many vehicles as it needs, and a block with trips of
/// several routes one in each). The other trips of the route, and the
/// departures of its frequency trips, are chained: a vehicle that ends a
/// trip at a stop can run a later trip of the same route that leaves from
/// that stop (see [`VehiclesParams::terminal_radius`]), no sooner than
/// [`VehiclesParams::layover`] after it arrived. Trips are taken by
/// departure (those of equal departure in the order of the tables of
/// [`TransitPatterns`](crate::TransitPatterns)) and each is given the
/// vehicle that has waited longest at its first stop, or a new one: the
/// fewest vehicles such a chaining can do with. Vehicles are never moved
/// empty between terminals, nor between routes, so a schedule with
/// deadheading or interlining can need fewer.
///
/// Read the count between two numbers. It is an upper bound: with
/// [`VehiclesParams::terminal_radius`] 0 a vehicle is only chained where it
/// arrived, and the two directions of a route often end at different stops of
/// one terminal, so a feed without `block_id` can ask for many more vehicles
/// than its operator runs. And the peak of [`VehiclesSummary`], the most
/// vehicles on a trip at one time, is a lower bound that no chaining goes
/// under. The count falls as the radius grows, with no value that suits every
/// network.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct TransitVehicles {
    /// One row per trip of the day, by vehicle and then in the order the
    /// vehicle runs them.
    pub blocks: VehicleBlocks,
    /// Vehicles on a trip along the day, per route and for all routes.
    pub in_service: VehiclesInService,
    /// One row per route with trips on the date, then one for all routes.
    pub summary: VehiclesSummary,
}

/// The trips of each vehicle of [`TransitVehicles`].
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct VehicleBlocks {
    /// The vehicle, from 1: numbered route by route (in the order of the
    /// network's routes) and, within a route, by first departure.
    pub vehicle: Vec<u32>,
    /// GTFS `route_id`, as in the feed.
    pub route_id: Vec<String>,
    /// GTFS `block_id` of a vehicle that runs a block of the feed; `None`
    /// for a vehicle whose trips were chained.
    pub block_id: Vec<Option<String>>,
    /// GTFS `trip_id`; that of the template for each departure of a
    /// frequency trip.
    pub trip_id: Vec<String>,
    /// The trip's pattern, from 0.
    pub pattern: Vec<u32>,
    /// Departure from the first stop and arrival at the last, seconds
    /// after midnight of the service day.
    pub departure: Vec<i32>,
    #[allow(missing_docs)]
    pub arrival: Vec<i32>,
    /// The first and the last stop, `feed_id:stop_id`.
    pub from_stop_id: Vec<String>,
    #[allow(missing_docs)]
    pub to_stop_id: Vec<String>,
    /// The position of the trip in its vehicle's day, from 1.
    pub order: Vec<u32>,
}

/// Vehicles on a trip at regular times of the day
/// ([`TransitVehicles::in_service`]): for each route with trips on the
/// date, in the order of the network's routes, and then for all routes
/// together, one row per time, from the multiple of the resolution at or
/// before the first departure of the day to the last one before the last
/// arrival.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct VehiclesInService {
    /// GTFS `route_id`; `None` in the rows of all routes together.
    pub route_id: Vec<Option<String>>,
    /// Seconds after midnight of the service day.
    pub time: Vec<i32>,
    /// Trips under way at that time (departure <= time < arrival).
    pub vehicles: Vec<u32>,
}

/// The day of each route of [`TransitVehicles`], and of all together.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct VehiclesSummary {
    /// GTFS `route_id`; `None` in the last row, of all routes together.
    pub route_id: Vec<Option<String>>,
    /// Trips of the day.
    pub trips: Vec<u32>,
    /// Vehicles that run them (rows of distinct `vehicle` in
    /// [`VehicleBlocks`]).
    pub vehicles: Vec<u32>,
    /// The most trips under way at once, at any time of the day (not only
    /// at the times of [`VehiclesInService`]), and the first time there
    /// are that many, seconds after midnight; `None` when no trip takes
    /// any time.
    pub peak_vehicles: Vec<u32>,
    #[allow(missing_docs)]
    pub peak_time: Vec<Option<i32>>,
    /// Hours on trips, first departure to last arrival, added up.
    pub vehicle_hours: Vec<f64>,
    /// Hours the vehicles stand between two of their trips, added up.
    pub layover_hours: Vec<f64>,
}

/// A trip of the day: a scheduled trip, or one departure of a frequency
/// trip.
#[derive(Debug, Clone, Copy)]
struct DayTrip {
    pattern: u32,
    /// Index of the trip in its pattern.
    trip: u32,
    /// Departure from the first stop and arrival at the last.
    dep: i32,
    arr: i32,
}

/// The trips of `date`, in the order of the trips of the layer (by
/// pattern, then as the pattern lists them, the departures of a frequency
/// trip by period and time).
fn day_trips(layer: &TransitLayer, date: u32) -> Result<Vec<DayTrip>, RouteError> {
    crate::validate_date(date)?;
    let active = layer.active_services(date, weekday(date));
    let time = |start: i64, offset: i32, trip: &str| {
        i32::try_from(start + i64::from(offset)).map_err(|_| {
            RouteError::Invalid(format!(
                "the times of trip '{trip}' are too large to be times of a day"
            ))
        })
    };
    let mut out = Vec::new();
    for (p, pat) in layer.patterns.iter().enumerate() {
        for (t, trip) in pat.trips.iter().enumerate() {
            if !active.get(trip.service as usize).copied().unwrap_or(false) {
                continue;
            }
            let (Some(&first), Some(&last)) = (trip.departures.first(), trip.arrivals.last())
            else {
                continue;
            };
            let mut push = |start: i64| -> Result<(), RouteError> {
                if out.len() >= MAX_DEPARTURES {
                    return Err(RouteError::Invalid(format!(
                        "more than {MAX_DEPARTURES} departures on {date}, with the frequency \
                         trips expanded: too many to list"
                    )));
                }
                out.push(DayTrip {
                    pattern: p as u32,
                    trip: t as u32,
                    dep: time(start, first, &trip.trip_id)?,
                    arr: time(start, last, &trip.trip_id)?,
                });
                Ok(())
            };
            if !trip.is_frequency() {
                push(0)?;
                continue;
            }
            for f in &trip.frequencies {
                if f.headway <= 0 {
                    return Err(RouteError::Invalid(format!(
                        "the frequency trip '{}' has a headway of {} seconds: its departures \
                         cannot be listed; correct headway_secs in frequencies.txt",
                        trip.trip_id, f.headway
                    )));
                }
                let mut start = i64::from(f.start);
                while start < i64::from(f.end) {
                    push(start)?;
                    start += i64::from(f.headway);
                }
            }
        }
    }
    Ok(out)
}

/// The quantile `num / den` of sorted values: see [`TransitSupply`].
/// Twice the value, which is whole.
fn quantile_twice(sorted: &[i32], num: usize, den: usize) -> i64 {
    let n = sorted.len();
    let at = |i: usize| i64::from(sorted[i.min(n - 1)]);
    let np = n * num;
    if np % den == 0 {
        let j = np / den; // 1-based: the mean of the jth and the next
        at(j.saturating_sub(1)) + at(j)
    } else {
        2 * at(np / den)
    }
}

/// The bands in the order given, checked; or the single band of the day.
fn bands_of(params: &SupplyParams, trips: &[DayTrip]) -> Result<Vec<(i32, i32)>, RouteError> {
    if params.time_bands.is_empty() {
        let first = trips.iter().map(|t| t.dep).min().unwrap_or(0);
        let last = trips.iter().map(|t| t.dep).max().unwrap_or(0);
        let start = i64::from(first.min(0)).div_euclid(3600) * 3600;
        let end = (i64::from(last).div_euclid(3600) + 1) * 3600;
        let clamp = |x: i64| x.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        return Ok(vec![(clamp(start), clamp(end.max(86400)))]);
    }
    for (i, &(start, end)) in params.time_bands.iter().enumerate() {
        if start >= end {
            return Err(RouteError::Invalid(format!(
                "time_bands: band {} ends ({end} s) at or before its start ({start} s)",
                i + 1
            )));
        }
    }
    let mut order: Vec<usize> = (0..params.time_bands.len()).collect();
    order.sort_by_key(|&i| params.time_bands[i]);
    for w in order.windows(2) {
        let (a, b) = (params.time_bands[w[0]], params.time_bands[w[1]]);
        if b.0 < a.1 {
            return Err(RouteError::Invalid(format!(
                "time_bands: bands {} and {} overlap",
                w[0].min(w[1]) + 1,
                w[0].max(w[1]) + 1
            )));
        }
    }
    Ok(params.time_bands.clone())
}

/// A group of trips in a band: the group (a route or a pattern), the
/// direction (or 0) and the band.
type GroupKey = (u32, u8, u32);

/// What a group of trips in a band adds up to, before the cycle time.
struct Cell {
    /// Twice the median running time.
    median_twice: i64,
    /// `(last - first departure, trips - 1)`: the mean headway as a
    /// fraction, with two trips or more.
    headway: Option<(i64, i64)>,
}

/// The work of [`crate::transit_supply`].
pub(crate) fn transit_supply(
    net: &StreetNetwork,
    layer: &TransitLayer,
    date: u32,
    params: &SupplyParams,
) -> Result<TransitSupply, RouteError> {
    if params.layover < 0 {
        return Err(RouteError::Invalid(format!(
            "layover must be a number of seconds >= 0, got {}",
            params.layover
        )));
    }
    let trips = day_trips(layer, date)?;
    let bands = bands_of(params, &trips)?;
    let by = params.by;
    let mut out = TransitSupply {
        by,
        pattern: (by == SupplyBy::Pattern).then(Vec::new),
        direction_id: (by == SupplyBy::RouteDirection).then(Vec::new),
        ..TransitSupply::default()
    };

    // the band of a departure: the bands by start, with their positions
    let mut by_start: Vec<(i32, i32, u32)> = bands
        .iter()
        .enumerate()
        .map(|(i, &(s, e))| (s, e, i as u32))
        .collect();
    by_start.sort_unstable();
    let band_of = |dep: i32| -> Option<u32> {
        let i = by_start.partition_point(|b| b.0 <= dep).checked_sub(1)?;
        (dep < by_start[i].1).then_some(by_start[i].2)
    };

    // (group, direction or 0, band) -> (departure, running time, pattern);
    // a direction is 0, 1 or 2 for none
    const NO_DIRECTION: u8 = 2;
    let mut groups: BTreeMap<GroupKey, Vec<(i32, i32, u32)>> = BTreeMap::new();
    for t in &trips {
        let Some(band) = band_of(t.dep) else {
            continue;
        };
        let p = t.pattern as usize;
        let key = match by {
            SupplyBy::Pattern => (t.pattern, 0),
            SupplyBy::Route => (layer.pattern_route[p], 0),
            SupplyBy::RouteDirection => (
                layer.pattern_route[p],
                layer.patterns[p].trips[t.trip as usize]
                    .direction_id
                    .unwrap_or(NO_DIRECTION),
            ),
        };
        let running = t.arr.saturating_sub(t.dep);
        groups
            .entry((key.0, key.1, band))
            .or_default()
            .push((t.dep, running, t.pattern));
    }

    // the length of each pattern's line, measured when first needed
    let mut lengths: Vec<Option<Option<f64>>> = vec![None; layer.patterns.len()];
    let mut length = |p: u32| -> Option<f64> {
        *lengths[p as usize].get_or_insert_with(|| {
            crate::itinerary::stop_distances(net, layer, p as usize).and_then(|d| d.last().copied())
        })
    };

    if by == SupplyBy::RouteDirection {
        // the keys are in order: the bands of a route without direction
        // are side by side
        let mut routes: Vec<u32> = groups
            .keys()
            .filter(|k| k.1 == NO_DIRECTION)
            .map(|k| k.0)
            .collect();
        routes.dedup();
        out.routes_without_direction = routes.len();
    }

    let mut cells: BTreeMap<GroupKey, Cell> = BTreeMap::new();
    for (&(group, direction, band), rows) in &mut groups {
        rows.sort_unstable();
        let n = rows.len();
        let (first, last) = (rows[0].0, rows[n - 1].0);
        let mut running: Vec<i32> = rows.iter().map(|r| r.1).collect();
        running.sort_unstable();
        let total: i64 = running.iter().map(|&r| i64::from(r)).sum();
        let median_twice = quantile_twice(&running, 1, 2);
        let headway = (n >= 2).then(|| (i64::from(last) - i64::from(first), n as i64 - 1));

        // trips of each pattern, in pattern order
        let mut per_pattern: BTreeMap<u32, u32> = BTreeMap::new();
        for r in rows.iter() {
            *per_pattern.entry(r.2).or_default() += 1;
        }
        let metres = per_pattern.iter().try_fold(0.0f64, |acc, (&p, &count)| {
            length(p).map(|m| acc + f64::from(count) * m)
        });
        // the length itself when the trips are of one pattern
        let distance = match per_pattern.len() {
            1 => length(rows[0].2),
            _ => metres.map(|m| m / n as f64),
        };
        let median = median_twice as f64 / 2.0;

        let p0 = match by {
            SupplyBy::Pattern => group as usize,
            _ => rows[0].2 as usize,
        };
        let route = &layer.routes[layer.pattern_route[p0] as usize];
        if let Some(c) = &mut out.pattern {
            c.push(group);
        }
        out.route_id.push(route.route_id.clone());
        out.route_short_name.push(route.short_name.clone());
        out.mode
            .push(crate::patterns::mode_name(layer.patterns[p0].route_type)?);
        if let Some(c) = &mut out.direction_id {
            c.push((direction != NO_DIRECTION).then_some(direction));
        }
        out.band.push(band + 1);
        out.band_start.push(bands[band as usize].0);
        out.band_end.push(bands[band as usize].1);
        out.trips.push(n as u32);
        out.first_departure.push(first);
        out.last_departure.push(last);
        out.headway_mean
            .push(headway.map(|(span, gaps)| span as f64 / gaps as f64));
        out.headway_max
            .push(rows.windows(2).map(|w| w[1].0.saturating_sub(w[0].0)).max());
        out.running_time_median.push(median);
        out.running_time_p10
            .push(quantile_twice(&running, 1, 10) as f64 / 2.0);
        out.running_time_p90
            .push(quantile_twice(&running, 9, 10) as f64 / 2.0);
        out.distance.push(distance);
        out.speed_kmh.push(
            distance
                .filter(|_| median_twice > 0)
                .map(|d| d / median * 3.6),
        );
        out.vehicle_hours.push(total as f64 / 3600.0);
        out.vehicle_km.push(metres.map(|m| m / 1000.0));
        cells.insert(
            (group, direction, band),
            Cell {
                median_twice,
                headway,
            },
        );
    }

    // the cycle time and the vehicles of each row, in the order of the rows
    let layover = i64::from(params.layover);
    for (&(group, direction, band), cell) in &cells {
        let cycle_twice: Option<(i64, bool)> = match by {
            SupplyBy::Route => None,
            SupplyBy::Pattern => Some((2 * cell.median_twice + 4 * layover, true)),
            SupplyBy::RouteDirection => {
                let other = (direction != NO_DIRECTION)
                    .then(|| cells.get(&(group, 1 - direction, band)))
                    .flatten();
                Some(match other {
                    Some(o) => (cell.median_twice + o.median_twice + 4 * layover, false),
                    None => (2 * cell.median_twice + 4 * layover, true),
                })
            }
        };
        out.cycle_time.push(cycle_twice.map(|c| c.0 as f64 / 2.0));
        out.cycle_assumed.push(cycle_twice.map(|c| c.1));
        // ceil(cycle / (span / gaps)), in whole numbers
        out.vehicles.push(match (cycle_twice, cell.headway) {
            (Some((cycle, _)), Some((span, gaps))) if span > 0 => {
                let (num, den) = (cycle * gaps, 2 * span);
                Some(u32::try_from((num + den - 1).div_euclid(den)).unwrap_or(u32::MAX))
            }
            _ => None,
        });
    }
    Ok(out)
}

/// A trip to chain: when it leaves and arrives, and the places (terminals,
/// numbered within the route) it leaves from and arrives at.
#[derive(Debug, Clone, Copy)]
struct Link {
    dep: i32,
    arr: i32,
    from: u32,
    to: u32,
}

/// Chain trips, given by departure: each takes the vehicle that arrived
/// first at its place among those that have been there for `layover`, or
/// a new one. Returns the vehicle of each trip, vehicles numbered from 0
/// in the order they are first used. The fewest vehicles: at each place
/// the trips that leave are matched with those that arrived before, each
/// departure in turn taking an arrival that only later departures could
/// otherwise take.
fn chain(trips: &[Link], layover: i32) -> Vec<u32> {
    // per place: (arrival, vehicle), the earliest first
    let mut waiting: HashMap<u32, BinaryHeap<Reverse<(i32, u32)>>> = HashMap::new();
    let mut vehicles = 0u32;
    let mut out = Vec::with_capacity(trips.len());
    for t in trips {
        let pool = waiting.entry(t.from).or_default();
        let ready = pool.peek().is_some_and(|Reverse((arr, _))| {
            i64::from(*arr) + i64::from(layover) <= i64::from(t.dep)
        });
        let taken = if ready { pool.pop() } else { None };
        let vehicle = match taken.map(|Reverse((_, v))| v) {
            Some(v) => v,
            None => {
                vehicles += 1;
                vehicles - 1
            }
        };
        out.push(vehicle);
        waiting
            .entry(t.to)
            .or_default()
            .push(Reverse((t.arr, vehicle)));
    }
    out
}

/// The places of the terminals of a route: each stop its own place, or,
/// with a radius, the stops within it of each other (directly or through
/// others) one place. `stops` are distinct; returns the place of each.
fn places(layer: &TransitLayer, stops: &[u32], radius: f64) -> Vec<u32> {
    let mut parent: Vec<u32> = (0..stops.len() as u32).collect();
    fn find(parent: &mut [u32], mut i: u32) -> u32 {
        while parent[i as usize] != i {
            parent[i as usize] = parent[parent[i as usize] as usize];
            i = parent[i as usize];
        }
        i
    }
    if radius > 0.0 {
        let at = |s: u32| (layer.stop_lat[s as usize], layer.stop_lon[s as usize]);
        for i in 0..stops.len() {
            for j in i + 1..stops.len() {
                let (a, b) = (at(stops[i]), at(stops[j]));
                // a stop without coordinates is at no distance of any
                if crate::fastmath_trig::haversine_m(a.0, a.1, b.0, b.1) <= radius {
                    let (ri, rj) = (find(&mut parent, i as u32), find(&mut parent, j as u32));
                    parent[ri.max(rj) as usize] = ri.min(rj);
                }
            }
        }
    }
    (0..stops.len() as u32)
        .map(|i| find(&mut parent, i))
        .collect()
}

/// The most intervals `[dep, arr)` open at once and the first time there
/// are that many.
fn peak(trips: impl Iterator<Item = (i32, i32)>) -> (u32, Option<i32>) {
    // an arrival before a departure of the same time
    let mut events: Vec<(i32, i8)> = Vec::new();
    for (dep, arr) in trips {
        if dep < arr {
            events.push((dep, 1));
            events.push((arr, -1));
        }
    }
    events.sort_unstable();
    let (mut now, mut most, mut when) = (0i64, 0i64, None);
    for (time, change) in events {
        now += i64::from(change);
        if now > most {
            most = now;
            when = Some(time);
        }
    }
    (most as u32, when)
}

/// The work of [`crate::transit_vehicles`].
pub(crate) fn transit_vehicles(
    layer: &TransitLayer,
    date: u32,
    params: &VehiclesParams,
) -> Result<TransitVehicles, RouteError> {
    if params.layover < 0 {
        return Err(RouteError::Invalid(format!(
            "layover must be a number of seconds >= 0, got {}",
            params.layover
        )));
    }
    if params.resolution <= 0 {
        return Err(RouteError::Invalid(format!(
            "resolution must be a number of seconds > 0, got {}",
            params.resolution
        )));
    }
    if !(params.terminal_radius.is_finite() && params.terminal_radius >= 0.0) {
        return Err(RouteError::Invalid(format!(
            "terminal_radius must be a finite number of metres >= 0, got {}",
            params.terminal_radius
        )));
    }
    let trips = day_trips(layer, date)?;
    let mut out = TransitVehicles::default();
    if trips.is_empty() {
        return Ok(out);
    }

    // the trips of each route, by departure and then in the order of the
    // tables (the sort is stable)
    let mut of_route: Vec<Vec<DayTrip>> = vec![Vec::new(); layer.routes.len()];
    for t in &trips {
        of_route[layer.pattern_route[t.pattern as usize] as usize].push(*t);
    }

    // the times of in_service
    let res = i64::from(params.resolution);
    let first = trips.iter().map(|t| i64::from(t.dep)).min().unwrap_or(0);
    let last = trips.iter().map(|t| i64::from(t.arr)).max().unwrap_or(0);
    let t0 = first.div_euclid(res) * res;
    // ceil((x - t0) / res): the first time at or after x
    let step = |x: i64| ((x - t0 + res - 1).div_euclid(res)).max(0) as usize;
    let n_times = step(last).max(1);
    let n_routes = of_route.iter().filter(|r| !r.is_empty()).count();
    if n_times.saturating_mul(n_routes + 1) > MAX_IN_SERVICE_ROWS {
        return Err(RouteError::Invalid(format!(
            "resolution = {} gives more than {MAX_IN_SERVICE_ROWS} rows of vehicles in \
             service ({n_times} times of {n_routes} routes): use a larger one",
            params.resolution
        )));
    }
    if i32::try_from(t0).is_err() || i32::try_from(t0 + (n_times as i64 - 1) * res).is_err() {
        return Err(RouteError::Invalid(
            "the times of the trips are too large to be times of a day".into(),
        ));
    }
    let mut all_times = vec![0i64; n_times + 1];
    let count = |trips: &[DayTrip], into: &mut [i64]| {
        for t in trips {
            let (a, b) = (step(i64::from(t.dep)), step(i64::from(t.arr)));
            if a < b {
                into[a.min(n_times)] += 1;
                into[b.min(n_times)] -= 1;
            }
        }
    };
    let in_service = |route: Option<&str>, changes: &[i64], out: &mut VehiclesInService| {
        let mut now = 0i64;
        for (i, change) in changes.iter().take(n_times).enumerate() {
            now += change;
            out.route_id.push(route.map(str::to_string));
            out.time.push((t0 + i as i64 * res) as i32);
            out.vehicles.push(now.max(0) as u32);
        }
    };

    let mut n_vehicles = 0u32;
    let (mut all_running, mut all_standing) = (0i64, 0i64);
    for (r, day) in of_route.iter_mut().enumerate() {
        if day.is_empty() {
            continue;
        }
        day.sort_by_key(|t| t.dep);
        let route_id = layer.routes[r].route_id.as_str();
        let pattern = |t: &DayTrip| &layer.patterns[t.pattern as usize];
        let schedule = |t: &DayTrip| &pattern(t).trips[t.trip as usize];
        let ends = |t: &DayTrip| {
            let stops = &pattern(t).stops;
            (stops[0], stops[stops.len() - 1])
        };
        // a frequency trip's departures cannot be one vehicle
        let block = |t: &DayTrip| {
            let s = schedule(t);
            s.block_id.as_deref().filter(|_| !s.is_frequency())
        };

        // the vehicle of each trip, numbered within the route from 0 in
        // the order they are first used: blocks and chained trips apart,
        // then merged by first departure
        let mut terminals: Vec<u32> = day.iter().flat_map(|t| <[u32; 2]>::from(ends(t))).collect();
        terminals.sort_unstable();
        terminals.dedup();
        let place = places(layer, &terminals, params.terminal_radius);
        let place_of = |stop: u32| place[terminals.binary_search(&stop).unwrap_or(0)];
        let chained: Vec<usize> = (0..day.len())
            .filter(|&i| block(&day[i]).is_none())
            .collect();
        let links: Vec<Link> = chained
            .iter()
            .map(|&i| {
                let (from, to) = ends(&day[i]);
                Link {
                    dep: day[i].dep,
                    arr: day[i].arr,
                    from: place_of(from),
                    to: place_of(to),
                }
            })
            .collect();
        let chain_vehicle = chain(&links, params.layover);
        // key of the vehicle of each trip: (false, chain vehicle) or
        // (true, vehicle of a block), given a number when first met
        let mut key_of: Vec<(bool, u32)> = vec![(false, 0); day.len()];
        for (&i, &v) in chained.iter().zip(&chain_vehicle) {
            key_of[i] = (false, v);
        }
        // per block: its vehicles as (number, free from)
        let mut blocks: HashMap<&str, Vec<(u32, i32)>> = HashMap::new();
        let mut n_block_vehicles = 0u32;
        for (i, t) in day.iter().enumerate() {
            let Some(id) = block(t) else {
                continue;
            };
            let own = blocks.entry(id).or_default();
            let v = match own.iter_mut().find(|v| v.1 <= t.dep) {
                Some(v) => {
                    v.1 = t.arr;
                    v.0
                }
                None => {
                    n_block_vehicles += 1;
                    own.push((n_block_vehicles - 1, t.arr));
                    n_block_vehicles - 1
                }
            };
            key_of[i] = (true, v);
        }
        let mut number: HashMap<(bool, u32), u32> = HashMap::new();
        let mut runs: Vec<Vec<usize>> = Vec::new();
        for (i, key) in key_of.iter().enumerate() {
            let v = *number.entry(*key).or_insert_with(|| {
                runs.push(Vec::new());
                runs.len() as u32 - 1
            });
            runs[v as usize].push(i);
        }

        let (mut running, mut standing) = (0i64, 0i64);
        for (v, run) in runs.iter().enumerate() {
            for (k, &i) in run.iter().enumerate() {
                let t = &day[i];
                let (from, to) = ends(t);
                let b = &mut out.blocks;
                b.vehicle.push(n_vehicles + v as u32 + 1);
                b.route_id.push(route_id.to_string());
                b.block_id.push(block(t).map(str::to_string));
                b.trip_id.push(schedule(t).trip_id.clone());
                b.pattern.push(t.pattern);
                b.departure.push(t.dep);
                b.arrival.push(t.arr);
                b.from_stop_id.push(layer.stop_ids[from as usize].clone());
                b.to_stop_id.push(layer.stop_ids[to as usize].clone());
                b.order.push(k as u32 + 1);
                running += i64::from(t.arr) - i64::from(t.dep);
                if k > 0 {
                    standing += i64::from(t.dep) - i64::from(day[run[k - 1]].arr);
                }
            }
        }
        n_vehicles += runs.len() as u32;
        all_running += running;
        all_standing += standing;

        let mut times = vec![0i64; n_times + 1];
        count(day, &mut times);
        count(day, &mut all_times);
        in_service(Some(route_id), &times, &mut out.in_service);
        let (most, when) = peak(day.iter().map(|t| (t.dep, t.arr)));
        let s = &mut out.summary;
        s.route_id.push(Some(route_id.to_string()));
        s.trips.push(day.len() as u32);
        s.vehicles.push(runs.len() as u32);
        s.peak_vehicles.push(most);
        s.peak_time.push(when);
        s.vehicle_hours.push(running as f64 / 3600.0);
        s.layover_hours.push(standing as f64 / 3600.0);
    }
    in_service(None, &all_times, &mut out.in_service);
    let (most, when) = peak(trips.iter().map(|t| (t.dep, t.arr)));
    let s = &mut out.summary;
    s.route_id.push(None);
    s.trips.push(trips.len() as u32);
    s.vehicles.push(n_vehicles);
    s.peak_vehicles.push(most);
    s.peak_time.push(when);
    s.vehicle_hours.push(all_running as f64 / 3600.0);
    s.layover_hours.push(all_standing as f64 / 3600.0);
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests;
