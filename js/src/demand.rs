//! `assignDemand()`: the four tables of the core as arrays of columns.

use super::{
    err, f64_array, i32_array, parse_transit_modes, points, route_err, street_mode, strings,
    Network,
};
use js_sys::{Array, Uint8Array};
use peabiru_core::{
    assign_demand as assign_demand_core, unstable, AssignMethod, AssignParams, CapacityRule,
    DemandAssignment, TransitMode, VehicleCapacity,
};
use wasm_bindgen::prelude::*;

fn u32_array(v: &[u32]) -> JsValue {
    i32_array(&v.iter().map(|&x| x as i32).collect::<Vec<_>>())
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
fn nan_array<T: Copy + Into<f64>>(v: &[Option<T>]) -> JsValue {
    f64_array(
        &v.iter()
            .map(|x| x.map_or(f64::NAN, Into::into))
            .collect::<Vec<_>>(),
    )
}

/// The arguments of `assign_demand` the three functions share.
#[allow(clippy::too_many_arguments)]
fn call(
    olat: &[f64],
    olon: &[f64],
    dlat: &[f64],
    dlon: &[f64],
    from: &[i32],
    to: &[i32],
    trips: &[f64],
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
    wait_factor: f64,
    by_trip: bool,
    capacity: f64,
    capacity_route: Vec<String>,
    capacity_direction: &[i32],
    capacity_mode: Vec<String>,
    capacity_value: &[f64],
    capacity_limit: bool,
) -> Result<Call, JsError> {
    let method = match method {
        "shortest" => AssignMethod::Shortest,
        "frequency_share" => AssignMethod::FrequencyShare,
        _ => return Err(err(format!("unknown method '{method}'"))),
    };
    let (o, d) = (points(olat, olon)?, points(dlat, dlon)?);
    if from.len() != to.len() || from.len() != trips.len() {
        return Err(err("the columns of the demand differ in length"));
    }
    let row = |v: i32, len: usize, what: &str| -> Result<u32, JsError> {
        if v < 0 || v as usize >= len {
            return Err(err(format!("a row of the {what} is out of range")));
        }
        Ok(v as u32)
    };
    let mut demand = Vec::with_capacity(from.len());
    for k in 0..from.len() {
        demand.push((
            row(from[k], o.len(), "origins")?,
            row(to[k], d.len(), "destinations")?,
            trips[k],
        ));
    }
    let mut p = AssignParams::default();
    p.method = method;
    p.wait_factor = wait_factor;
    p.by_trip = by_trip;
    p.capacity = capacity_rules(
        capacity,
        capacity_route,
        capacity_direction,
        &capacity_mode,
        capacity_value,
    )
    .map_err(err)?;
    p.capacity_limit = capacity_limit;
    p.mode = street_mode(access_mode)?;
    p.transit_modes = parse_transit_modes(transit_modes)?;
    p.egress_mode = street_mode(egress_mode)?;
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
    p.n_threads = 1;
    Ok(Call { o, d, demand, p })
}

struct Call {
    o: Vec<(f64, f64)>,
    d: Vec<(f64, f64)>,
    demand: Vec<(u32, u32, f64)>,
    p: AssignParams,
}

/// The demand (`from` and `to`, 0-based rows of the origins and of the
/// destinations, and `trips`) loaded on the network: an array of four
/// arrays of columns in the order of each table, `[segments, stops,
/// routes, pairs]` (and `trips` fifth with `by_trip`). Whole numbers are
/// Int32Array, the others Float64Array (NaN where missing, `direction_id`
/// and `frequency_start` too), text arrays of strings; `pairs` starts with
/// the rows of the origins and of the destinations as given.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn assign_demand(
    network: &Network,
    olat: &[f64],
    olon: &[f64],
    dlat: &[f64],
    dlon: &[f64],
    from: &[i32],
    to: &[i32],
    trips: &[f64],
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
    wait_factor: f64,
    by_trip: bool,
    capacity: f64,
    capacity_route: Vec<String>,
    capacity_direction: &[i32],
    capacity_mode: Vec<String>,
    capacity_value: &[f64],
    capacity_limit: bool,
) -> Result<Array, JsError> {
    let c = call(
        olat,
        olon,
        dlat,
        dlon,
        from,
        to,
        trips,
        method,
        access_mode,
        transit_modes,
        egress_mode,
        date,
        departure_time,
        time_window,
        max_walk_time,
        max_bike_time,
        max_car_time,
        max_trip_duration,
        walk_speed,
        bike_speed,
        max_rides,
        max_lts,
        wait_factor,
        by_trip,
        capacity,
        capacity_route,
        capacity_direction,
        capacity_mode,
        capacity_value,
        capacity_limit,
    )?;
    let t = assign_demand_core(&network.net, &c.o, &c.d, &c.demand, &c.p).map_err(route_err)?;
    Ok(tables(&t))
}

/// Part `part` of `parts` of `assign_demand` (the same arguments): the
/// loads of a share of the origins or destinations, as bytes for
/// `assign_demand_merge`, for the workers of a pool.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn assign_demand_part(
    network: &Network,
    olat: &[f64],
    olon: &[f64],
    dlat: &[f64],
    dlon: &[f64],
    from: &[i32],
    to: &[i32],
    trips: &[f64],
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
    wait_factor: f64,
    by_trip: bool,
    capacity: f64,
    capacity_route: Vec<String>,
    capacity_direction: &[i32],
    capacity_mode: Vec<String>,
    capacity_value: &[f64],
    capacity_limit: bool,
    part: usize,
    parts: usize,
) -> Result<Vec<u8>, JsError> {
    let c = call(
        olat,
        olon,
        dlat,
        dlon,
        from,
        to,
        trips,
        method,
        access_mode,
        transit_modes,
        egress_mode,
        date,
        departure_time,
        time_window,
        max_walk_time,
        max_bike_time,
        max_car_time,
        max_trip_duration,
        walk_speed,
        bike_speed,
        max_rides,
        max_lts,
        wait_factor,
        by_trip,
        capacity,
        capacity_route,
        capacity_direction,
        capacity_mode,
        capacity_value,
        capacity_limit,
    )?;
    unstable::assign_demand_part(&network.net, &c.o, &c.d, &c.demand, &c.p, part, parts)
        .map_err(route_err)
}

/// The tables of `assign_demand` (the same arguments) from the bytes of
/// all its parts, in order: the same tables as `assign_demand`.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn assign_demand_merge(
    network: &Network,
    olat: &[f64],
    olon: &[f64],
    dlat: &[f64],
    dlon: &[f64],
    from: &[i32],
    to: &[i32],
    trips: &[f64],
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
    wait_factor: f64,
    by_trip: bool,
    capacity: f64,
    capacity_route: Vec<String>,
    capacity_direction: &[i32],
    capacity_mode: Vec<String>,
    capacity_value: &[f64],
    capacity_limit: bool,
    parts: Array,
) -> Result<Array, JsError> {
    let c = call(
        olat,
        olon,
        dlat,
        dlon,
        from,
        to,
        trips,
        method,
        access_mode,
        transit_modes,
        egress_mode,
        date,
        departure_time,
        time_window,
        max_walk_time,
        max_bike_time,
        max_car_time,
        max_trip_duration,
        walk_speed,
        bike_speed,
        max_rides,
        max_lts,
        wait_factor,
        by_trip,
        capacity,
        capacity_route,
        capacity_direction,
        capacity_mode,
        capacity_value,
        capacity_limit,
    )?;
    let bytes: Vec<Vec<u8>> = parts.iter().map(|v| Uint8Array::new(&v).to_vec()).collect();
    let refs: Vec<&[u8]> = bytes.iter().map(Vec::as_slice).collect();
    let t = unstable::assign_demand_merge(&network.net, &c.o, &c.d, &c.demand, &c.p, &refs)
        .map_err(route_err)?;
    Ok(tables(&t))
}

/// `denied_boardings` or `denied_travellers`, when there are.
fn denied_column(v: &Option<Vec<f64>>) -> Vec<JsValue> {
    v.as_deref().map(f64_array).into_iter().collect()
}

/// `capacity` and `load_factor`, when there are.
fn capacity_columns(c: &Option<Vec<Option<f64>>>, f: &Option<Vec<Option<f64>>>) -> Vec<JsValue> {
    match (c, f) {
        (Some(c), Some(f)) => vec![nan_array(c), nan_array(f)],
        _ => Vec::new(),
    }
}

/// Texts with `null` where missing.
fn texts(v: &[Option<String>]) -> JsValue {
    v.iter()
        .map(|x| x.as_deref().map_or(JsValue::NULL, JsValue::from_str))
        .collect::<Array>()
        .into()
}

/// The tables as arrays of columns.
fn tables(t: &DemandAssignment) -> Array {
    let table = |cols: Vec<JsValue>| -> JsValue { cols.into_iter().collect::<Array>().into() };
    let s = &t.segments;
    let segments = table(
        vec![
            u32_array(&s.pattern),
            strings(&s.route_id),
            nan_array(&s.direction_id),
            u32_array(&s.stop_sequence),
            strings(&s.from_stop_id),
            strings(&s.to_stop_id),
            f64_array(&s.load),
        ]
        .into_iter()
        .chain(capacity_columns(&s.capacity, &s.load_factor))
        .chain(denied_column(&s.denied_boardings))
        .chain(denied_column(&s.denied_travellers))
        .collect(),
    );
    let s = &t.stops;
    let stops = table(
        vec![
            strings(&s.stop_id),
            f64_array(&s.boardings),
            f64_array(&s.alightings),
            f64_array(&s.transfers_in),
            f64_array(&s.first_boardings),
        ]
        .into_iter()
        .chain(denied_column(&s.denied_boardings))
        .chain(denied_column(&s.denied_travellers))
        .collect(),
    );
    let r = &t.routes;
    let routes = table(
        vec![
            strings(&r.route_id),
            nan_array(&r.direction_id),
            f64_array(&r.boardings),
            nan_array(&r.passenger_km),
            f64_array(&r.passenger_hours),
            f64_array(&r.max_load),
            strings(&r.max_load_from_stop_id),
            strings(&r.max_load_to_stop_id),
        ]
        .into_iter()
        .chain(
            match (
                &r.max_load_factor,
                &r.max_load_factor_from_stop_id,
                &r.max_load_factor_to_stop_id,
            ) {
                (Some(f), Some(a), Some(b)) => vec![nan_array(f), texts(a), texts(b)],
                _ => Vec::new(),
            },
        )
        .chain(denied_column(&r.denied_boardings))
        .chain(denied_column(&r.denied_travellers))
        .collect(),
    );
    let r = &t.pairs;
    let mut pairs = vec![
        u32_array(&r.origin),
        u32_array(&r.destination),
        f64_array(&r.trips),
        f64_array(&r.assigned),
        f64_array(&r.direct),
        f64_array(&r.unassigned),
        nan_array(&r.travel_time),
        nan_array(&r.rides),
        nan_array(&r.wait_time),
        nan_array(&r.walk_time),
        nan_array(&r.ride_time),
    ];
    if let (Some(a), Some(b), Some(c)) = (&r.denied, &r.not_served, &r.extra_time) {
        pairs.extend([f64_array(a), f64_array(b), nan_array(c)]);
    }
    let pairs = table(pairs);
    let mut out = vec![segments, stops, routes, pairs];
    if let Some(r) = &t.trips {
        out.push(table(
            vec![
                u32_array(&r.pattern),
                strings(&r.route_id),
                nan_array(&r.direction_id),
                strings(&r.trip_id),
                nan_array(&r.frequency_start),
                u32_array(&r.stop_sequence),
                strings(&r.from_stop_id),
                strings(&r.to_stop_id),
                i32_array(&r.departure),
                f64_array(&r.load),
            ]
            .into_iter()
            .chain(capacity_columns(&r.capacity, &r.load_factor))
            .chain(denied_column(&r.denied_boardings))
            .chain(denied_column(&r.denied_travellers))
            .collect(),
        ));
    }
    out.into_iter().collect()
}
