//! `assignDemand()`: the four tables of the core as arrays of columns.

use super::{
    err, f64_array, i32_array, parse_transit_modes, points, route_err, street_mode, strings,
    Network,
};
use js_sys::Array;
use peabiru_core::{assign_demand as assign_demand_core, AssignMethod, AssignParams};
use wasm_bindgen::prelude::*;

fn u32_array(v: &[u32]) -> JsValue {
    i32_array(&v.iter().map(|&x| x as i32).collect::<Vec<_>>())
}

/// Missing values as NaN.
fn nan_array<T: Copy + Into<f64>>(v: &[Option<T>]) -> JsValue {
    f64_array(
        &v.iter()
            .map(|x| x.map_or(f64::NAN, Into::into))
            .collect::<Vec<_>>(),
    )
}

/// The demand (`from` and `to`, 0-based rows of the origins and of the
/// destinations, and `trips`) loaded on the network: an array of four
/// arrays of columns in the order of each table, `[segments, stops,
/// routes, pairs]`. Whole numbers are Int32Array, the others Float64Array
/// (NaN where missing, `direction_id` too), text arrays of strings;
/// `pairs` starts with the rows of the origins and of the destinations as
/// given.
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
) -> Result<Array, JsError> {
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
    let t = assign_demand_core(&network.net, &o, &d, &demand, &p).map_err(route_err)?;
    let table = |cols: Vec<JsValue>| -> JsValue { cols.into_iter().collect::<Array>().into() };
    let s = &t.segments;
    let segments = table(vec![
        u32_array(&s.pattern),
        strings(&s.route_id),
        nan_array(&s.direction_id),
        u32_array(&s.stop_sequence),
        strings(&s.from_stop_id),
        strings(&s.to_stop_id),
        f64_array(&s.load),
    ]);
    let s = &t.stops;
    let stops = table(vec![
        strings(&s.stop_id),
        f64_array(&s.boardings),
        f64_array(&s.alightings),
        f64_array(&s.transfers_in),
        f64_array(&s.first_boardings),
    ]);
    let r = &t.routes;
    let routes = table(vec![
        strings(&r.route_id),
        nan_array(&r.direction_id),
        f64_array(&r.boardings),
        nan_array(&r.passenger_km),
        f64_array(&r.passenger_hours),
        f64_array(&r.max_load),
        strings(&r.max_load_from_stop_id),
        strings(&r.max_load_to_stop_id),
    ]);
    let r = &t.pairs;
    let pairs = table(vec![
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
    ]);
    Ok([segments, stops, routes, pairs].into_iter().collect())
}
