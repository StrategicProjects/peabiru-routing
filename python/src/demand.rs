//! `assign_demand()`: the four tables of the core as dicts of columns.

use super::{
    f64_bytes, i32_bytes, interruptible, parse_transit_modes, points, street_mode,
    transit_street_mode, value_err, Network,
};
use peabiru_core::{
    assign_demand as assign_demand_core, AssignMethod, AssignParams, CapacityRule, TransitMode,
    VehicleCapacity,
};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};

/// Decode a buffer of native-endian `i32` that index `n` points.
fn indices(b: &[u8], n: usize, what: &str) -> PyResult<Vec<u32>> {
    if b.len() % 4 != 0 {
        return Err(value_err("an index buffer must hold whole i32 values"));
    }
    b.chunks_exact(4)
        .map(|c| {
            let v = i32::from_ne_bytes(c.try_into().expect("4 bytes"));
            if v < 0 || v as usize >= n {
                return Err(value_err(format!("a {what} index is out of range")));
            }
            Ok(v as u32)
        })
        .collect()
}

/// The capacity of the vehicles as the package hands it over: one number
/// (`capacity`, NaN for none) or, when `value` is not empty, the rows of a
/// table, each of a route (`route` not empty; `direction` -1 for both
/// directions) or of a mode.
fn capacity_rules(
    capacity: f64,
    route: Vec<String>,
    direction: &[i32],
    mode: &[String],
    value: &[f64],
) -> Result<Option<VehicleCapacity>, String> {
    if value.is_empty() {
        return Ok((!capacity.is_nan()).then_some(VehicleCapacity::Uniform(capacity)));
    }
    if route.len() != value.len() || direction.len() != value.len() || mode.len() != value.len() {
        return Err("the columns of the capacities differ in length".into());
    }
    let mut rules = Vec::with_capacity(value.len());
    for (k, route_id) in route.into_iter().enumerate() {
        let capacity = value[k];
        rules.push(if route_id.is_empty() {
            let Some(mode) = TransitMode::from_name(&mode[k]) else {
                return Err(format!(
                    "capacity row {}: unknown mode '{}'",
                    k + 1,
                    mode[k]
                ));
            };
            CapacityRule::Mode { mode, capacity }
        } else {
            let direction_id = match direction[k] {
                d if d < 0 => None,
                d => Some(u8::try_from(d).map_err(|_| {
                    format!(
                        "capacity row {}: direction_id must be 0 or 1, got {d}",
                        k + 1
                    )
                })?),
            };
            CapacityRule::Route {
                route_id,
                direction_id,
                capacity,
            }
        });
    }
    Ok(Some(VehicleCapacity::Rules(rules)))
}

/// Missing values as NaN.
fn nan_bytes<'py>(py: Python<'py>, v: &[Option<f64>]) -> PyResult<Bound<'py, PyBytes>> {
    let v: Vec<f64> = v.iter().map(|x| x.unwrap_or(f64::NAN)).collect();
    f64_bytes(py, &v)
}

fn u32_bytes<'py>(py: Python<'py>, v: &[u32]) -> PyResult<Bound<'py, PyBytes>> {
    let v: Vec<i32> = v.iter().map(|&x| x as i32).collect();
    i32_bytes(py, &v)
}

/// The demand (`from` and `to` as int32 bytes, indices of the origins and
/// destinations; `trips` as float64 bytes) loaded on the network: a dict
/// of the four dicts of columns `segments`, `stops`, `routes` and
/// `pairs`. Whole numbers are int32 bytes, the others float64 bytes (NaN
/// where missing), strings and `direction_id` are lists (`None` where
/// missing); `pairs` has `from` and `to` as the indices given. With
/// `by_trip`, a fifth dict `trips` (`frequency_start` a list, `None` for a
/// trip of the timetable). With a capacity, `segments` and `trips` have
/// `capacity` and `load_factor`, and `routes` `max_load_factor` and its
/// two stops (`None` where missing). With `capacity_limit`, `segments`,
/// `stops`, `routes` and `trips` have `denied_boardings` and
/// `denied_travellers`, and `pairs`
/// `denied`, `not_served` and `extra_time`.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub(crate) fn assign_demand<'py>(
    py: Python<'py>,
    network: &Bound<'py, Network>,
    olat: &[u8],
    olon: &[u8],
    dlat: &[u8],
    dlon: &[u8],
    from: &[u8],
    to: &[u8],
    trips: &[u8],
    method: &str,
    access_mode: &str,
    transit_modes: &str,
    egress_mode: &str,
    date: u32,
    departure_time: i32,
    time_window: i32,
    max_walk_time: i32,
    max_bike_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    bike_speed: f64,
    max_rides: usize,
    max_lts: i32,
    n_threads: usize,
    wait_factor: f64,
    by_trip: bool,
    capacity: f64,
    capacity_route: Vec<String>,
    capacity_direction: Vec<i32>,
    capacity_mode: Vec<String>,
    capacity_value: Vec<f64>,
    capacity_limit: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let method = match method {
        "shortest" => AssignMethod::Shortest,
        "frequency_share" => AssignMethod::FrequencyShare,
        _ => return Err(value_err(format!("unknown method '{method}'"))),
    };
    let n = network.get();
    let (o, d) = (points(olat, olon)?, points(dlat, dlon)?);
    let from = indices(from, o.len(), "from")?;
    let to = indices(to, d.len(), "to")?;
    let trips = super::f64s(trips)?;
    if from.len() != to.len() || from.len() != trips.len() {
        return Err(value_err("the columns of the demand differ in length"));
    }
    let demand: Vec<(u32, u32, f64)> = from
        .iter()
        .zip(&to)
        .zip(&trips)
        .map(|((&f, &t), &n)| (f, t, n))
        .collect();
    let mut p = AssignParams::default();
    p.method = method;
    p.wait_factor = wait_factor;
    p.by_trip = by_trip;
    p.capacity = capacity_rules(
        capacity,
        capacity_route,
        &capacity_direction,
        &capacity_mode,
        &capacity_value,
    )
    .map_err(value_err)?;
    p.capacity_limit = capacity_limit;
    p.mode = street_mode(access_mode)?;
    p.transit_modes = parse_transit_modes(transit_modes)?;
    p.egress_mode = transit_street_mode(egress_mode)?;
    p.date = date;
    p.departure_time = departure_time;
    p.time_window = time_window;
    p.max_walk_time = max_walk_time;
    p.max_bike_time = max_bike_time;
    p.max_car_time = max_car_time;
    p.max_trip_duration = max_trip_duration;
    p.walk_speed = walk_speed;
    p.bike_speed = bike_speed;
    p.max_rides = max_rides;
    p.max_lts = max_lts;
    p.n_threads = n_threads;
    let t = interruptible(py, &p.cancel, || {
        assign_demand_core(&n.net, &o, &d, &demand, &p)
    })?;
    let out = PyDict::new(py);

    let s = &t.segments;
    let seg = PyDict::new(py);
    seg.set_item("pattern", u32_bytes(py, &s.pattern)?)?;
    seg.set_item("route_id", s.route_id.clone())?;
    seg.set_item("direction_id", s.direction_id.clone())?;
    seg.set_item("stop_sequence", u32_bytes(py, &s.stop_sequence)?)?;
    seg.set_item("from_stop_id", s.from_stop_id.clone())?;
    seg.set_item("to_stop_id", s.to_stop_id.clone())?;
    seg.set_item("load", f64_bytes(py, &s.load)?)?;
    if let (Some(c), Some(f)) = (&s.capacity, &s.load_factor) {
        seg.set_item("capacity", nan_bytes(py, c)?)?;
        seg.set_item("load_factor", nan_bytes(py, f)?)?;
    }
    if let Some(v) = &s.denied_boardings {
        seg.set_item("denied_boardings", f64_bytes(py, v)?)?;
    }
    if let Some(v) = &s.denied_travellers {
        seg.set_item("denied_travellers", f64_bytes(py, v)?)?;
    }
    out.set_item("segments", seg)?;

    let s = &t.stops;
    let stops = PyDict::new(py);
    stops.set_item("stop_id", s.stop_id.clone())?;
    stops.set_item("boardings", f64_bytes(py, &s.boardings)?)?;
    stops.set_item("alightings", f64_bytes(py, &s.alightings)?)?;
    stops.set_item("transfers_in", f64_bytes(py, &s.transfers_in)?)?;
    stops.set_item("first_boardings", f64_bytes(py, &s.first_boardings)?)?;
    if let Some(v) = &s.denied_boardings {
        stops.set_item("denied_boardings", f64_bytes(py, v)?)?;
    }
    if let Some(v) = &s.denied_travellers {
        stops.set_item("denied_travellers", f64_bytes(py, v)?)?;
    }
    out.set_item("stops", stops)?;

    let r = &t.routes;
    let routes = PyDict::new(py);
    routes.set_item("route_id", r.route_id.clone())?;
    routes.set_item("direction_id", r.direction_id.clone())?;
    routes.set_item("boardings", f64_bytes(py, &r.boardings)?)?;
    routes.set_item("passenger_km", nan_bytes(py, &r.passenger_km)?)?;
    routes.set_item("passenger_hours", f64_bytes(py, &r.passenger_hours)?)?;
    routes.set_item("max_load", f64_bytes(py, &r.max_load)?)?;
    routes.set_item("max_load_from_stop_id", r.max_load_from_stop_id.clone())?;
    routes.set_item("max_load_to_stop_id", r.max_load_to_stop_id.clone())?;
    if let (Some(f), Some(a), Some(b)) = (
        &r.max_load_factor,
        &r.max_load_factor_from_stop_id,
        &r.max_load_factor_to_stop_id,
    ) {
        routes.set_item("max_load_factor", nan_bytes(py, f)?)?;
        routes.set_item("max_load_factor_from_stop_id", a.clone())?;
        routes.set_item("max_load_factor_to_stop_id", b.clone())?;
    }
    if let Some(v) = &r.denied_boardings {
        routes.set_item("denied_boardings", f64_bytes(py, v)?)?;
    }
    if let Some(v) = &r.denied_travellers {
        routes.set_item("denied_travellers", f64_bytes(py, v)?)?;
    }
    out.set_item("routes", routes)?;

    let r = &t.pairs;
    let pairs = PyDict::new(py);
    pairs.set_item("from", u32_bytes(py, &r.origin)?)?;
    pairs.set_item("to", u32_bytes(py, &r.destination)?)?;
    pairs.set_item("trips", f64_bytes(py, &r.trips)?)?;
    pairs.set_item("assigned", f64_bytes(py, &r.assigned)?)?;
    pairs.set_item("direct", f64_bytes(py, &r.direct)?)?;
    pairs.set_item("unassigned", f64_bytes(py, &r.unassigned)?)?;
    pairs.set_item("travel_time", nan_bytes(py, &r.travel_time)?)?;
    pairs.set_item("rides", nan_bytes(py, &r.rides)?)?;
    pairs.set_item("wait_time", nan_bytes(py, &r.wait_time)?)?;
    pairs.set_item("walk_time", nan_bytes(py, &r.walk_time)?)?;
    pairs.set_item("ride_time", nan_bytes(py, &r.ride_time)?)?;
    if let (Some(a), Some(b), Some(c)) = (&r.denied, &r.not_served, &r.extra_time) {
        pairs.set_item("denied", f64_bytes(py, a)?)?;
        pairs.set_item("not_served", f64_bytes(py, b)?)?;
        pairs.set_item("extra_time", nan_bytes(py, c)?)?;
    }
    out.set_item("pairs", pairs)?;

    if let Some(r) = &t.trips {
        let trips = PyDict::new(py);
        trips.set_item("pattern", u32_bytes(py, &r.pattern)?)?;
        trips.set_item("route_id", r.route_id.clone())?;
        trips.set_item("direction_id", r.direction_id.clone())?;
        trips.set_item("trip_id", r.trip_id.clone())?;
        trips.set_item("frequency_start", r.frequency_start.clone())?;
        trips.set_item("stop_sequence", u32_bytes(py, &r.stop_sequence)?)?;
        trips.set_item("from_stop_id", r.from_stop_id.clone())?;
        trips.set_item("to_stop_id", r.to_stop_id.clone())?;
        trips.set_item("departure", i32_bytes(py, &r.departure)?)?;
        trips.set_item("load", f64_bytes(py, &r.load)?)?;
        if let (Some(c), Some(f)) = (&r.capacity, &r.load_factor) {
            trips.set_item("capacity", nan_bytes(py, c)?)?;
            trips.set_item("load_factor", nan_bytes(py, f)?)?;
        }
        if let Some(v) = &r.denied_boardings {
            trips.set_item("denied_boardings", f64_bytes(py, v)?)?;
        }
        if let Some(v) = &r.denied_travellers {
            trips.set_item("denied_travellers", f64_bytes(py, v)?)?;
        }
        out.set_item("trips", trips)?;
    }
    Ok(out)
}
