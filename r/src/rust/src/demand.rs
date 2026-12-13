//! `assign_demand()`: the four tables of the core as lists of columns.

use super::{err, interruptible, network, points, street_mode, transit_modes, Outcome};
use extendr_api::prelude::*;
use extendr_api::Result;
use peabiru_core::{assign_demand, AssignMethod, AssignParams};

/// The demand (`from` and `to`, 1-based rows of the origins and of the
/// destinations, and `trips`) loaded on the network, as
/// `list(segments = list(pattern, route_id, direction_id, stop_sequence,
/// from_stop_id, to_stop_id, load), stops = list(stop_id, boardings,
/// alightings, transfers_in, first_boardings), routes = list(route_id,
/// direction_id, boardings, passenger_km, passenger_hours, max_load,
/// max_load_from_stop_id, max_load_to_stop_id), pairs = list(from, to,
/// trips, assigned, direct, unassigned, travel_time, rides, wait_time,
/// walk_time, ride_time))` and, with `by_trip`, `trips = list(pattern,
/// route_id, direction_id, trip_id, frequency_start, stop_sequence,
/// from_stop_id, to_stop_id, departure, load)`; `NA` where a value is
/// missing, `from` and `to` of `pairs` 1-based.
/// @noRd
#[extendr]
#[allow(clippy::too_many_arguments)]
fn rs_assign_demand(
    ptr: Robj,
    olat: &[f64],
    olon: &[f64],
    dlat: &[f64],
    dlon: &[f64],
    from: &[i32],
    to: &[i32],
    trips: &[f64],
    method: &str,
    mode: &str,
    transit: &str,
    egress_mode: &str,
    date: i32,
    departure_time: i32,
    time_window: i32,
    max_walk_time: i32,
    max_bike_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    bike_speed: f64,
    max_rides: i32,
    max_lts: i32,
    n_threads: i32,
    wait_factor: f64,
    by_trip: bool,
) -> Result<Robj> {
    let method = match method {
        "shortest" => AssignMethod::Shortest,
        "frequency_share" => AssignMethod::FrequencyShare,
        _ => return Err(err(format!("unknown method '{method}'"))),
    };
    let n = network(&ptr)?;
    let (o, d) = (points(olat, olon), points(dlat, dlon));
    if from.len() != to.len() || from.len() != trips.len() {
        return Err(err("the columns of the demand differ in length"));
    }
    let row = |v: i32, len: usize, what: &str| -> Result<u32> {
        if v < 1 || v as usize > len {
            return Err(err(format!("a row of the {what} is out of range")));
        }
        Ok(v as u32 - 1)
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
    p.mode = street_mode(mode)?;
    p.transit_modes = transit_modes(transit)?;
    p.egress_mode = street_mode(egress_mode)?;
    p.date = date.max(0) as u32;
    p.departure_time = departure_time;
    p.time_window = time_window;
    p.max_walk_time = max_walk_time;
    p.max_bike_time = max_bike_time;
    p.max_car_time = max_car_time;
    p.max_trip_duration = max_trip_duration;
    p.walk_speed = walk_speed;
    p.bike_speed = bike_speed;
    p.max_rides = max_rides.max(0) as usize;
    p.max_lts = max_lts;
    p.n_threads = n_threads.max(0) as usize;
    let t = match interruptible(&p.cancel, || assign_demand(&n.net, &o, &d, &demand, &p))? {
        Outcome::Done(v) => v,
        Outcome::Stopped(cond) => return super::stopped(cond),
    };
    let int = |v: &[u32]| -> Vec<i32> { v.iter().map(|&i| i as i32).collect() };
    let one = |v: &[u32]| -> Vec<i32> { v.iter().map(|&i| i as i32 + 1).collect() };
    let direction =
        |v: &[Option<u8>]| -> Vec<Option<i32>> { v.iter().map(|d| d.map(i32::from)).collect() };
    let s = &t.segments;
    let segments = list!(
        pattern = int(&s.pattern),
        route_id = s.route_id.clone(),
        direction_id = direction(&s.direction_id),
        stop_sequence = int(&s.stop_sequence),
        from_stop_id = s.from_stop_id.clone(),
        to_stop_id = s.to_stop_id.clone(),
        load = s.load.clone()
    );
    let s = &t.stops;
    let stops = list!(
        stop_id = s.stop_id.clone(),
        boardings = s.boardings.clone(),
        alightings = s.alightings.clone(),
        transfers_in = s.transfers_in.clone(),
        first_boardings = s.first_boardings.clone()
    );
    let r = &t.routes;
    let routes = list!(
        route_id = r.route_id.clone(),
        direction_id = direction(&r.direction_id),
        boardings = r.boardings.clone(),
        passenger_km = r.passenger_km.clone(),
        passenger_hours = r.passenger_hours.clone(),
        max_load = r.max_load.clone(),
        max_load_from_stop_id = r.max_load_from_stop_id.clone(),
        max_load_to_stop_id = r.max_load_to_stop_id.clone()
    );
    let r = &t.pairs;
    let pairs = list!(
        from = one(&r.origin),
        to = one(&r.destination),
        trips = r.trips.clone(),
        assigned = r.assigned.clone(),
        direct = r.direct.clone(),
        unassigned = r.unassigned.clone(),
        travel_time = r.travel_time.clone(),
        rides = r.rides.clone(),
        wait_time = r.wait_time.clone(),
        walk_time = r.walk_time.clone(),
        ride_time = r.ride_time.clone()
    );
    let Some(r) = &t.trips else {
        return Ok(list!(
            segments = segments,
            stops = stops,
            routes = routes,
            pairs = pairs
        )
        .into());
    };
    let trips = list!(
        pattern = int(&r.pattern),
        route_id = r.route_id.clone(),
        direction_id = direction(&r.direction_id),
        trip_id = r.trip_id.clone(),
        frequency_start = r.frequency_start.clone(),
        stop_sequence = int(&r.stop_sequence),
        from_stop_id = r.from_stop_id.clone(),
        to_stop_id = r.to_stop_id.clone(),
        departure = r.departure.clone(),
        load = r.load.clone()
    );
    Ok(list!(
        segments = segments,
        stops = stops,
        routes = routes,
        pairs = pairs,
        trips = trips
    )
    .into())
}

extendr_module! {
    mod demand;
    fn rs_assign_demand;
}
