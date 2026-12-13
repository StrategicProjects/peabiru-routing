//! The load of an assignment against the capacity of the vehicles
//! ([`AssignParams::capacity`](super::AssignParams::capacity)): what each
//! segment, trip and route offers in the window, worked out at the end
//! from the loads added up, so that the loads themselves (and the parts of
//! an assignment worked out apart) do not depend on it.
//!
//! The capacity changes nothing in where the demand goes: the loads are
//! those of travellers who all find room, and a load factor above 1 says
//! where they would not fit.

use super::strategy::{line_allowed, trip_runs, window_departures};
use super::{AssignMethod, AssignParams, NO_PERIOD};
use crate::transit::layer::Pattern;
use crate::transit::matrix::{weekday, TransitParams};
use crate::transit::raptor::route_type_mode;
use crate::{RouteError, TransitLayer, TransitMode};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The capacity of the vehicles, for
/// [`AssignParams::capacity`](super::AssignParams::capacity): GTFS does
/// not say how many passengers a vehicle carries.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum VehicleCapacity {
    /// Passengers per vehicle, the same on every route; positive and
    /// finite.
    Uniform(f64),
    /// Passengers per vehicle by route (and direction) or by mode. Of the
    /// rules that fit a trip, a rule of its route and direction wins over
    /// one of its route, which wins over one of its mode. A trip no rule
    /// fits has no capacity: the columns of capacity are missing where it
    /// runs. The table must not be empty; a `route_id` the network does not
    /// have, a capacity that is not positive and finite and two rules of the
    /// same route and direction (or mode) are errors. A mode no route of
    /// the network has is not an error.
    Rules(Vec<CapacityRule>),
}

/// One rule of [`VehicleCapacity::Rules`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum CapacityRule {
    /// The vehicles of a route: GTFS `route_id` as in the feed (not
    /// prefixed; it applies to the routes of that id of every feed), and
    /// `direction_id` 0 or 1 for the trips of one direction, `None` for
    /// all of them.
    Route {
        #[allow(missing_docs)]
        route_id: String,
        #[allow(missing_docs)]
        direction_id: Option<u8>,
        /// Passengers per vehicle.
        capacity: f64,
    },
    /// The vehicles of the routes of a mode without a rule of their own.
    Mode {
        #[allow(missing_docs)]
        mode: TransitMode,
        /// Passengers per vehicle.
        capacity: f64,
    },
}

/// The rules checked against a network.
pub(super) struct Capacities {
    uniform: Option<f64>,
    /// Per `route_id`: for both directions, direction 0, direction 1.
    route: HashMap<String, [Option<f64>; 3]>,
    mode: Vec<(TransitMode, f64)>,
}

impl Capacities {
    pub(super) fn new(layer: &TransitLayer, c: &VehicleCapacity) -> Result<Capacities, RouteError> {
        let bad = |msg: String| Err(RouteError::Invalid(msg));
        let positive = |v: f64| v.is_finite() && v > 0.0;
        let mut out = Capacities {
            uniform: None,
            route: HashMap::new(),
            mode: Vec::new(),
        };
        let rules = match c {
            VehicleCapacity::Uniform(v) => {
                if !positive(*v) {
                    return bad(format!(
                        "capacity must be a positive number of passengers per vehicle, got {v}"
                    ));
                }
                out.uniform = Some(*v);
                return Ok(out);
            }
            VehicleCapacity::Rules(rules) => rules,
        };
        if rules.is_empty() {
            return bad("capacity: the table of capacities has no rows".into());
        }
        let known: HashSet<&str> = layer
            .routes
            .iter()
            .map(|r| r.route_id.as_str())
            .chain(layer.patterns.iter().map(|p| p.route_id.as_str()))
            .collect();
        for (k, rule) in rules.iter().enumerate() {
            let row = k + 1;
            match rule {
                CapacityRule::Route {
                    route_id,
                    direction_id,
                    capacity,
                } => {
                    if !positive(*capacity) {
                        return bad(format!(
                            "capacity row {row}: the capacity must be a positive number of \
                             passengers per vehicle, got {capacity}"
                        ));
                    }
                    if !known.contains(route_id.as_str()) {
                        return bad(format!(
                            "capacity row {row}: route_id '{route_id}' is not a route of the \
                             network"
                        ));
                    }
                    let slot = match direction_id {
                        None => 0,
                        Some(0) => 1,
                        Some(1) => 2,
                        Some(d) => {
                            return bad(format!(
                                "capacity row {row}: direction_id must be 0 or 1, got {d}"
                            ))
                        }
                    };
                    let e = out.route.entry(route_id.clone()).or_default();
                    if e[slot].is_some() {
                        let which = match direction_id {
                            Some(d) => format!("direction_id {d}"),
                            None => "no direction_id".into(),
                        };
                        return bad(format!(
                            "capacity row {row}: route_id '{route_id}' with {which} is in the \
                             table more than once"
                        ));
                    }
                    e[slot] = Some(*capacity);
                }
                CapacityRule::Mode { mode, capacity } => {
                    if !positive(*capacity) {
                        return bad(format!(
                            "capacity row {row}: the capacity must be a positive number of \
                             passengers per vehicle, got {capacity}"
                        ));
                    }
                    if out.mode.iter().any(|(m, _)| m == mode) {
                        return bad(format!(
                            "capacity row {row}: mode {} is in the table more than once",
                            mode.name()
                        ));
                    }
                    out.mode.push((*mode, *capacity));
                }
            }
        }
        Ok(out)
    }

    /// Passengers per vehicle of a trip of `pat` in `direction`.
    pub(super) fn of(&self, pat: &Pattern, direction: Option<u8>) -> Option<f64> {
        if self.uniform.is_some() {
            return self.uniform;
        }
        if let Some(r) = self.route.get(pat.route_id.as_str()) {
            let own = match direction {
                Some(0) => r[1],
                Some(1) => r[2],
                _ => None,
            };
            if let Some(c) = own.or(r[0]) {
                return Some(c);
            }
        }
        let mode = route_type_mode(pat.route_type).flatten()?;
        self.mode.iter().find(|(m, _)| *m == mode).map(|&(_, c)| c)
    }
}

/// Vehicles counted by their capacity: the capacity they offer is the sum
/// over the capacities of the vehicles times their number, missing when one
/// of them has none. Vehicles of one capacity are added up before they are
/// multiplied by it, so that with one capacity `c` it is exactly `c` times
/// the vehicles.
#[derive(Default)]
struct Offered {
    by_capacity: Vec<(f64, f64)>,
    missing: bool,
}

impl Offered {
    fn add(&mut self, capacity: Option<f64>, vehicles: f64) {
        let Some(c) = capacity else {
            self.missing = true;
            return;
        };
        match self.by_capacity.iter_mut().find(|(k, _)| *k == c) {
            Some(e) => e.1 += vehicles,
            None => self.by_capacity.push((c, vehicles)),
        }
    }

    fn total(&self) -> Option<f64> {
        if self.missing || self.by_capacity.is_empty() {
            return None;
        }
        Some(self.by_capacity.iter().map(|&(c, n)| c * n).sum())
    }
}

/// The vehicles of a frequency period between the first and the last that
/// start at `span` (seconds after the start of the template).
fn period_vehicles(span: (i32, i32), headway: i32) -> f64 {
    (f64::from(span.1) - f64::from(span.0)) / f64::from(headway) + 1.0
}

/// With the limit, the vehicles of a frequency period from the one of the
/// first start of `span` to the one of the last, one per headway from the
/// start of the period (see `super::limit::slot`), both included.
fn period_slots(span: (i32, i32), f: &crate::transit::layer::FrequencyEntry) -> f64 {
    let slot = |s: i32| (i64::from(s) - i64::from(f.start)).div_euclid(i64::from(f.headway));
    (slot(span.1) - slot(span.0) + 1) as f64
}

/// A trip ridden: `(pattern, trip, period)`.
pub(super) type TripKey = (u32, u32, u32);
/// Per trip ridden, per segment of its pattern.
pub(super) type TripMap<T> = BTreeMap<TripKey, Vec<T>>;

/// What the capacity of an assignment needs from the call.
pub(super) struct Setup {
    caps: Capacities,
    /// The services running on the date.
    active: Vec<bool>,
    kind: Kind,
    /// The capacity is a limit: the vehicles of a frequency period are
    /// counted one per headway.
    slots: bool,
}

enum Kind {
    /// The vehicles that carry the loads, counted per segment from the
    /// loads of each trip.
    Shortest,
    /// The departures of the lines of the window.
    FrequencyShare {
        lo: i64,
        hi: i64,
        modes: Vec<TransitMode>,
    },
}

impl Setup {
    /// The rules of `p` checked against the network; `None` without them.
    pub(super) fn new(
        layer: &TransitLayer,
        p: &AssignParams,
        tp: &TransitParams,
    ) -> Result<Option<Setup>, RouteError> {
        let Some(c) = &p.capacity else {
            return Ok(None);
        };
        let caps = Capacities::new(layer, c)?;
        let kind = match p.method {
            AssignMethod::Shortest => Kind::Shortest,
            AssignMethod::FrequencyShare => {
                let lo = i64::from(tp.departure_time);
                Kind::FrequencyShare {
                    lo,
                    hi: lo + i64::from(tp.time_window) * 60,
                    modes: tp.transit_modes.clone(),
                }
            }
        };
        Ok(Some(Setup {
            caps,
            active: layer.active_services(tp.date, weekday(tp.date)),
            kind,
            slots: p.capacity_limit,
        }))
    }

    /// Passengers per vehicle of trip `trip` of pattern `pattern`; `None`
    /// when it has no capacity.
    pub(super) fn of_trip(&self, layer: &TransitLayer, pattern: u32, trip: u32) -> Option<f64> {
        let pat = &layer.patterns[pattern as usize];
        self.caps.of(pat, pat.trips[trip as usize].direction_id)
    }

    /// The vehicles of a frequency period whose vehicles with passengers
    /// start at `span`.
    fn vehicles(&self, span: (i32, i32), f: &crate::transit::layer::FrequencyEntry) -> f64 {
        if self.slots {
            period_slots(span, f)
        } else {
            period_vehicles(span, f.headway)
        }
    }

    fn running(&self, service: u32) -> bool {
        self.active.get(service as usize).copied().unwrap_or(false)
    }

    /// The capacity offered on each segment of pattern `p` with a load
    /// (`None` on the others and where a vehicle has no capacity):
    /// vehicle capacity times the vehicles that pass there in the window.
    pub(super) fn segments(
        &self,
        layer: &TransitLayer,
        p: usize,
        loads: &[f64],
        trip_load: Option<&TripMap<f64>>,
        trip_span: Option<&TripMap<(i32, i32)>>,
    ) -> Vec<Option<f64>> {
        let pat = &layer.patterns[p];
        match &self.kind {
            Kind::FrequencyShare { lo, hi, modes } => {
                // every segment of a line has the departures of the line
                let n = pat.stops.len();
                let mut off = Offered::default();
                if line_allowed(pat, modes) && n >= 2 {
                    for trip in pat.trips.iter() {
                        if !trip_runs(trip, &self.active, n) {
                            continue;
                        }
                        let w = window_departures(trip, *lo, *hi);
                        if w > 0.0 {
                            off.add(self.caps.of(pat, trip.direction_id), w);
                        }
                    }
                }
                let c = off.total();
                loads
                    .iter()
                    .map(|&l| if l > 0.0 { c } else { None })
                    .collect()
            }
            Kind::Shortest => {
                let (Some(trip_load), Some(trip_span)) = (trip_load, trip_span) else {
                    return vec![None; loads.len()];
                };
                let p = p as u32;
                let ridden: Vec<(&TripKey, &Vec<f64>)> = trip_load
                    .range((p, 0, 0)..=(p, u32::MAX, u32::MAX))
                    .collect();
                let mut out = vec![None; loads.len()];
                for (i, &l) in loads.iter().enumerate() {
                    if l <= 0.0 {
                        continue;
                    }
                    // when the first and the last vehicle with passengers
                    // on the segment leave its first stop
                    let (mut a, mut b) = (i64::MAX, i64::MIN);
                    let mut off = Offered::default();
                    for &(key, tl) in &ridden {
                        if tl[i] <= 0.0 {
                            continue;
                        }
                        let trip = &pat.trips[key.1 as usize];
                        let dep = i64::from(trip.departures[i]);
                        if key.2 == NO_PERIOD {
                            a = a.min(dep);
                            b = b.max(dep);
                        } else {
                            let span = trip_span[key][i];
                            a = a.min(i64::from(span.0) + dep);
                            b = b.max(i64::from(span.1) + dep);
                            let f = &trip.frequencies[key.2 as usize];
                            off.add(self.caps.of(pat, trip.direction_id), self.vehicles(span, f));
                        }
                    }
                    // the trips of the timetable that leave the stop
                    // between them, those without passengers included
                    for trip in pat.trips.iter() {
                        if trip.is_frequency() || !self.running(trip.service) {
                            continue;
                        }
                        let Some(&dep) = trip.departures.get(i) else {
                            continue;
                        };
                        if (a..=b).contains(&i64::from(dep)) {
                            off.add(self.caps.of(pat, trip.direction_id), 1.0);
                        }
                    }
                    out[i] = off.total();
                }
                out
            }
        }
    }

    /// The capacity of a row of the table of trips: one vehicle of a trip
    /// of the timetable or, for a period of a frequency-based trip, the
    /// vehicles of the period from the first to the last that carry
    /// passengers on the segment.
    pub(super) fn trip_row(
        &self,
        layer: &TransitLayer,
        key: (u32, u32, u32),
        segment: usize,
        trip_span: Option<&TripMap<(i32, i32)>>,
    ) -> Option<f64> {
        let pat = &layer.patterns[key.0 as usize];
        let trip = &pat.trips[key.1 as usize];
        let c = self.caps.of(pat, trip.direction_id)?;
        if key.2 == NO_PERIOD {
            return Some(c);
        }
        let span = trip_span?.get(&key)?[segment];
        if span.0 > span.1 {
            // no vehicle of the period with passengers on the segment (a
            // row of refused boardings alone, with the limit)
            return None;
        }
        let f = &trip.frequencies[key.2 as usize];
        Some(c * self.vehicles(span, f))
    }
}
