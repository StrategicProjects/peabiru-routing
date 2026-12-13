//! `assign_demand()`: the four tables of the core as lists of columns.

use super::{err, interruptible, network, points, street_mode, transit_modes, Outcome};
use extendr_api::prelude::*;
use extendr_api::Result;
use peabiru_core::{
    assign_demand, AssignMethod, AssignParams, CapacityRule, TransitMode, VehicleCapacity,
};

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
) -> std::result::Result<Option<VehicleCapacity>, String> {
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
/// missing, `from` and `to` of `pairs` 1-based. With a capacity,
/// `segments` and `trips` end with `capacity` and `load_factor`, and
/// `routes` with `max_load_factor`, `max_load_factor_from_stop_id` and
/// `max_load_factor_to_stop_id`. With `capacity_limit`, `segments`,
/// `stops`, `routes` and `trips` end with `denied_boardings` and
/// `denied_travellers`, and `pairs` with `denied`, `not_served` and `extra_time`.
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
    capacity: f64,
    capacity_route: Vec<String>,
    capacity_direction: &[i32],
    capacity_mode: Vec<String>,
    capacity_value: &[f64],
    capacity_limit: bool,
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
    p.capacity = capacity_rules(
        capacity,
        capacity_route,
        capacity_direction,
        &capacity_mode,
        capacity_value,
    )
    .map_err(err)?;
    p.capacity_limit = capacity_limit;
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
    let table = |cols: Vec<(&str, Robj)>| -> Result<Robj> {
        let (names, values): (Vec<&str>, Vec<Robj>) = cols.into_iter().unzip();
        Ok(List::from_names_and_values(names, values)?.into())
    };
    let s = &t.segments;
    let mut cols: Vec<(&str, Robj)> = vec![
        ("pattern", int(&s.pattern).into()),
        ("route_id", s.route_id.clone().into()),
        ("direction_id", direction(&s.direction_id).into()),
        ("stop_sequence", int(&s.stop_sequence).into()),
        ("from_stop_id", s.from_stop_id.clone().into()),
        ("to_stop_id", s.to_stop_id.clone().into()),
        ("load", s.load.clone().into()),
    ];
    if let (Some(c), Some(f)) = (&s.capacity, &s.load_factor) {
        cols.push(("capacity", c.clone().into()));
        cols.push(("load_factor", f.clone().into()));
    }
    if let Some(v) = &s.denied_boardings {
        cols.push(("denied_boardings", v.clone().into()));
    }
    if let Some(v) = &s.denied_travellers {
        cols.push(("denied_travellers", v.clone().into()));
    }
    let segments = table(cols)?;
    let s = &t.stops;
    let mut cols: Vec<(&str, Robj)> = vec![
        ("stop_id", s.stop_id.clone().into()),
        ("boardings", s.boardings.clone().into()),
        ("alightings", s.alightings.clone().into()),
        ("transfers_in", s.transfers_in.clone().into()),
        ("first_boardings", s.first_boardings.clone().into()),
    ];
    if let Some(v) = &s.denied_boardings {
        cols.push(("denied_boardings", v.clone().into()));
    }
    if let Some(v) = &s.denied_travellers {
        cols.push(("denied_travellers", v.clone().into()));
    }
    let stops = table(cols)?;
    let r = &t.routes;
    let mut cols: Vec<(&str, Robj)> = vec![
        ("route_id", r.route_id.clone().into()),
        ("direction_id", direction(&r.direction_id).into()),
        ("boardings", r.boardings.clone().into()),
        ("passenger_km", r.passenger_km.clone().into()),
        ("passenger_hours", r.passenger_hours.clone().into()),
        ("max_load", r.max_load.clone().into()),
        (
            "max_load_from_stop_id",
            r.max_load_from_stop_id.clone().into(),
        ),
        ("max_load_to_stop_id", r.max_load_to_stop_id.clone().into()),
    ];
    if let (Some(f), Some(a), Some(b)) = (
        &r.max_load_factor,
        &r.max_load_factor_from_stop_id,
        &r.max_load_factor_to_stop_id,
    ) {
        cols.push(("max_load_factor", f.clone().into()));
        cols.push(("max_load_factor_from_stop_id", texts(a)));
        cols.push(("max_load_factor_to_stop_id", texts(b)));
    }
    if let Some(v) = &r.denied_boardings {
        cols.push(("denied_boardings", v.clone().into()));
    }
    if let Some(v) = &r.denied_travellers {
        cols.push(("denied_travellers", v.clone().into()));
    }
    let routes = table(cols)?;
    let r = &t.pairs;
    let mut cols: Vec<(&str, Robj)> = vec![
        ("from", one(&r.origin).into()),
        ("to", one(&r.destination).into()),
        ("trips", r.trips.clone().into()),
        ("assigned", r.assigned.clone().into()),
        ("direct", r.direct.clone().into()),
        ("unassigned", r.unassigned.clone().into()),
        ("travel_time", r.travel_time.clone().into()),
        ("rides", r.rides.clone().into()),
        ("wait_time", r.wait_time.clone().into()),
        ("walk_time", r.walk_time.clone().into()),
        ("ride_time", r.ride_time.clone().into()),
    ];
    if let (Some(a), Some(b), Some(c)) = (&r.denied, &r.not_served, &r.extra_time) {
        cols.push(("denied", a.clone().into()));
        cols.push(("not_served", b.clone().into()));
        cols.push(("extra_time", c.clone().into()));
    }
    let pairs = table(cols)?;
    let Some(r) = &t.trips else {
        return Ok(list!(
            segments = segments,
            stops = stops,
            routes = routes,
            pairs = pairs
        )
        .into());
    };
    let mut cols: Vec<(&str, Robj)> = vec![
        ("pattern", int(&r.pattern).into()),
        ("route_id", r.route_id.clone().into()),
        ("direction_id", direction(&r.direction_id).into()),
        ("trip_id", r.trip_id.clone().into()),
        ("frequency_start", r.frequency_start.clone().into()),
        ("stop_sequence", int(&r.stop_sequence).into()),
        ("from_stop_id", r.from_stop_id.clone().into()),
        ("to_stop_id", r.to_stop_id.clone().into()),
        ("departure", r.departure.clone().into()),
        ("load", r.load.clone().into()),
    ];
    if let (Some(c), Some(f)) = (&r.capacity, &r.load_factor) {
        cols.push(("capacity", c.clone().into()));
        cols.push(("load_factor", f.clone().into()));
    }
    if let Some(v) = &r.denied_boardings {
        cols.push(("denied_boardings", v.clone().into()));
    }
    if let Some(v) = &r.denied_travellers {
        cols.push(("denied_travellers", v.clone().into()));
    }
    let trips = table(cols)?;
    Ok(list!(
        segments = segments,
        stops = stops,
        routes = routes,
        pairs = pairs,
        trips = trips
    )
    .into())
}

/// Texts with `NA` where missing.
fn texts(v: &[Option<String>]) -> Robj {
    let s: Strings = v
        .iter()
        .map(|x| match x {
            Some(x) => Rstr::from(x.as_str()),
            None => Rstr::na(),
        })
        .collect();
    s.into()
}

extendr_module! {
    mod demand;
    fn rs_assign_demand;
}
