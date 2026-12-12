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

use crate::transit::layer::{FrequencyEntry, Pattern, TransitLayer, TripSchedule};
use crate::{Network, RouteError};
use std::collections::{BTreeMap, HashSet};

/// The most trips one group of scheduled trips can be scaled to (see
/// [`TransitChange::ScaleFrequency`]): beyond it the factor is refused
/// rather than the memory filled.
const MAX_GROUP_TRIPS: f64 = 100_000.0;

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
}

impl TransitChange {
    /// The name of the change, as [`TransitScenarioSummary::kind`] gives
    /// it.
    pub fn name(&self) -> &'static str {
        match self {
            TransitChange::ScaleFrequency { .. } => "scale_frequency",
            TransitChange::RemoveTrips => "remove_trips",
            TransitChange::AdjustSpeed { .. } => "adjust_speed",
        }
    }

    fn factor(&self) -> Option<f64> {
        match self {
            TransitChange::ScaleFrequency { factor }
            | TransitChange::AdjustSpeed { factor, .. } => Some(*factor),
            TransitChange::RemoveTrips => None,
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
    /// `"scale_frequency"`, `"remove_trips"` or `"adjust_speed"`.
    pub kind: Vec<String>,
    /// The `route_id`s of the modification, joined by `|`.
    pub route_id: Vec<String>,
    /// The factor; `None` for `"remove_trips"`.
    pub factor: Vec<Option<f64>>,
    /// Patterns whose trips the modification changed.
    pub patterns: Vec<u32>,
    /// Scheduled trips selected, and the trips in their place afterwards.
    pub trips_before: Vec<u32>,
    #[allow(missing_docs)]
    pub trips_after: Vec<u32>,
    /// Departures of the selected parts of the periods of frequency
    /// trips (one at the start of each period and every headway after
    /// it, before its end), and those of the periods in their place
    /// afterwards.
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
                     feed, as transit_patterns() shows them)"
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
    if let TransitChange::AdjustSpeed {
        from_stop_id,
        to_stop_id,
        ..
    } = &m.change
    {
        match (from_stop_id, to_stop_id) {
            (None, None) => {}
            (Some(from), Some(to)) => {
                let index = |id: &String| {
                    layer.stop_ids.iter().position(|s| s == id).ok_or_else(|| {
                        invalid(
                            label,
                            format!(
                                "the network has no stop with the stop_id '{id}' (ids are \
                                 feed_id:stop_id, as transit_patterns() shows them)"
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
        let pattern = &*layer.patterns[sel.pattern];
        let trips = match &m.change {
            TransitChange::ScaleFrequency { factor } => {
                scale(pattern, &sel.trips, &period, *factor, &mut counts, label)?
            }
            TransitChange::RemoveTrips => remove(pattern, &sel.trips, &period, &mut counts),
            TransitChange::AdjustSpeed { factor, .. } => {
                speed(pattern, sel, &period, *factor, &mut counts, label)?
            }
        };
        if trips != pattern.trips {
            // from here on the pattern is this layer's own copy
            let pattern = &mut *layer.patterns[sel.pattern];
            pattern.trips = trips;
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
    for (k, m) in modifications.iter().enumerate() {
        let label = format!("modification {} ({})", k + 1, m.change.name());
        let counts = apply_one(&mut layer, m, &label)?;
        let count = |x: u64| u32::try_from(x).unwrap_or(u32::MAX);
        summary
            .modification
            .push(summary.modification.len() as u32 + 1);
        summary.kind.push(m.change.name().to_string());
        summary.route_id.push(m.route_ids.join("|"));
        summary.factor.push(m.change.factor());
        summary.patterns.push(counts.patterns);
        summary.trips_before.push(count(counts.trips_before));
        summary.trips_after.push(count(counts.trips_after));
        summary.departures_before.push(counts.departures_before);
        summary.departures_after.push(counts.departures_after);
    }
    layer.has_frequencies = layer.patterns.iter().any(|p| p.has_frequencies);
    layer.has_schedules = layer.patterns.iter().any(|p| p.has_schedules);
    Ok(network.derived(layer, summary))
}

#[cfg(test)]
mod tests;
