//! `peabiru assign`.

use crate::app::{AssignArgs, AssignTable};
use crate::common::*;
use peabiru_core::{AssignMethod, AssignParams, CapacityRule, TransitMode, VehicleCapacity};
use std::collections::{HashMap, HashSet};

/// The rows of the demand as indices of the origins and destinations.
fn read_demand(path: &std::path::Path, o: &Points, d: &Points) -> Res<Vec<(u32, u32, f64)>> {
    let csv = Csv::read(path)?;
    let (cf, ct, cn) = (csv.col("from_id")?, csv.col("to_id")?, csv.col("trips")?);
    let index = |p: &Points| -> HashMap<String, u32> {
        let ids = p.ids.iter().enumerate();
        ids.map(|(k, id)| (id.clone(), k as u32)).collect()
    };
    let (origins, destinations) = (index(o), index(d));
    let at = |r: usize| format!("{}:{}", csv.path.display(), r + 2);
    let mut demand = Vec::with_capacity(csv.rows.len());
    let mut seen = HashSet::with_capacity(csv.rows.len());
    for r in 0..csv.rows.len() {
        let (from, to) = (csv.get(r, cf), csv.get(r, ct));
        let Some(&i) = origins.get(from) else {
            return Err(runtime(format!(
                "{}: from_id '{from}' is not an id of the origins",
                at(r)
            )));
        };
        let Some(&j) = destinations.get(to) else {
            return Err(runtime(format!(
                "{}: to_id '{to}' is not an id of the destinations",
                at(r)
            )));
        };
        let trips = csv.num(r, cn)?.filter(|t| t.is_finite() && *t >= 0.0);
        let Some(trips) = trips else {
            return Err(runtime(format!(
                "{}: trips must be a number that is not negative, got '{}'",
                at(r),
                csv.get(r, cn)
            )));
        };
        if !seen.insert((i, j)) {
            return Err(runtime(format!(
                "{}: the pair from '{from}' to '{to}' is in the demand more than once",
                at(r)
            )));
        }
        demand.push((i, j, trips));
    }
    Ok(demand)
}

/// `--capacity`: passengers per vehicle on every route, or else a CSV
/// with `capacity` and, per row, `route_id` (and optionally
/// `direction_id`, blank for both directions) or `mode`.
fn read_capacity(v: &str) -> Res<VehicleCapacity> {
    if let Ok(x) = number("capacity", v) {
        if !(x.is_finite() && x > 0.0) {
            return Err(usage(format!(
                "--capacity must be a positive number of passengers per vehicle, got '{v}'"
            )));
        }
        return Ok(VehicleCapacity::Uniform(x));
    }
    let path = std::path::Path::new(v.trim());
    if !path.is_file() {
        return Err(usage(format!(
            "--capacity must be a positive number of passengers per vehicle or a CSV file of \
             them, got '{v}'"
        )));
    }
    let csv = Csv::read(path)?;
    let col = |name: &str| csv.header.iter().position(|h| h == name);
    let cap = csv.col("capacity")?;
    let (route, direction, mode) = (col("route_id"), col("direction_id"), col("mode"));
    if route.is_none() && mode.is_none() {
        return Err(runtime(format!(
            "{}: a table of capacities needs a 'route_id' or a 'mode' column",
            csv.path.display()
        )));
    }
    if csv.rows.is_empty() {
        return Err(runtime(format!(
            "{}: the table of capacities has no rows",
            csv.path.display()
        )));
    }
    let at = |r: usize| format!("{}:{}", csv.path.display(), r + 2);
    let field = |r: usize, c: Option<usize>| c.map_or("", |c| csv.get(r, c).trim());
    let mut rules = Vec::with_capacity(csv.rows.len());
    for r in 0..csv.rows.len() {
        let capacity = csv.num(r, cap)?.filter(|x| x.is_finite() && *x > 0.0);
        let Some(capacity) = capacity else {
            return Err(runtime(format!(
                "{}: capacity must be a positive number of passengers per vehicle, got '{}'",
                at(r),
                csv.get(r, cap)
            )));
        };
        let (id, m, d) = (field(r, route), field(r, mode), field(r, direction));
        rules.push(match (id.is_empty(), m.is_empty()) {
            (false, true) => {
                let direction_id = match d {
                    "" | "NA" => None,
                    "0" => Some(0),
                    "1" => Some(1),
                    other => {
                        return Err(runtime(format!(
                            "{}: direction_id must be 0, 1 or blank, got '{other}'",
                            at(r)
                        )))
                    }
                };
                CapacityRule::Route {
                    route_id: id.to_string(),
                    direction_id,
                    capacity,
                }
            }
            (true, false) => {
                if !d.is_empty() && d != "NA" {
                    return Err(runtime(format!(
                        "{}: a row of a mode is for both directions: leave direction_id blank",
                        at(r)
                    )));
                }
                let Some(mode) = TransitMode::from_name(&m.to_ascii_uppercase()) else {
                    return Err(runtime(format!(
                        "{}: mode must be a public transport mode (BUS, SUBWAY, RAIL, TRAM, \
                         FERRY, CABLE_CAR, GONDOLA or FUNICULAR), got '{m}'",
                        at(r)
                    )));
                };
                CapacityRule::Mode { mode, capacity }
            }
            _ => {
                return Err(runtime(format!(
                    "{}: a row has a route_id or a mode, one of the two",
                    at(r)
                )))
            }
        });
    }
    Ok(VehicleCapacity::Rules(rules))
}

/// `peabiru assign`: one of the tables of `assign_demand()`, as CSV.
pub fn assign(a: AssignArgs) -> Res<()> {
    let ctx = Ctx::new("assign", a.net.quiet);
    let method = match a.method.as_str() {
        "shortest" => AssignMethod::Shortest,
        "frequency_share" => AssignMethod::FrequencyShare,
        other => {
            return Err(usage(format!(
                "--method must be shortest or frequency_share, got '{other}'"
            )))
        }
    };
    if a.wait_factor.is_some() && method != AssignMethod::FrequencyShare {
        return Err(usage(
            "--wait-factor is an option of --method frequency_share",
        ));
    }
    let by_trip = matches!(a.table, AssignTable::Trips);
    if by_trip && method != AssignMethod::Shortest {
        return Err(usage(
            "--table trips is a table of --method shortest: frequency_share shares the \
             passengers of a stop among lines by their frequencies, and no passenger is on a \
             given trip",
        ));
    }
    let capacity = a.capacity.as_deref().map(read_capacity).transpose()?;
    if a.capacity_limit && capacity.is_none() {
        return Err(usage(
            "--capacity-limit limits the loads to the capacity of the vehicles: give it \
             --capacity",
        ));
    }
    if a.capacity_limit && method != AssignMethod::Shortest {
        return Err(usage(
            "--capacity-limit is an option of --method shortest: frequency_share shares the \
             passengers of a stop among lines by their frequencies, and no passenger is on a \
             given vehicle",
        ));
    }
    let (o, d) = read_od(
        &ctx,
        &a.points.origins,
        a.points.destinations.as_deref(),
        true,
        &[],
    )?;
    let demand = read_demand(&a.demand, &o, &d)?;
    let default = ["WALK".to_string(), "TRANSIT".to_string()];
    let m = modes(mode_list(&a.mode, &default), &a.mode.mode_egress)?;
    if !m.has_transit() {
        return Err(usage(
            "an assignment needs public transport in --mode (WALK,TRANSIT by default)",
        ));
    }
    let when = departure(a.transit.departure.as_deref(), &m)?;
    let mtd = max_trip_duration(&a.street)?;
    let street = street(&a.street, &m, mtd)?;
    let call = transit_call(&a.transit, None, when)?;
    let built = build(&ctx, &a.net)?;
    check_service(&ctx, &built.net, when.date)?;
    let mut p = AssignParams::default();
    p.method = method;
    p.by_trip = by_trip;
    p.capacity = capacity;
    p.capacity_limit = a.capacity_limit;
    if let Some(w) = a.wait_factor {
        p.wait_factor = w;
    }
    p.transit_modes = m.transit.clone();
    p.mode = m.street;
    p.egress_mode = m.egress;
    p.date = call.when.date;
    p.departure_time = call.when.time;
    p.time_window = call.time_window;
    p.max_walk_time = street.lim.walk;
    p.max_bike_time = street.lim.bike;
    p.max_car_time = street.lim.car;
    p.max_trip_duration = street.lim.trip;
    p.walk_speed = street.walk_speed;
    p.bike_speed = street.bike_speed;
    p.max_lts = street.max_lts;
    p.max_rides = call.max_rides;
    p.n_threads = threads(&a.net);
    p.cancel = cancel_token().clone();
    let t = peabiru_core::assign_demand(&built.net, &o.coords, &d.coords, &demand, &p)?;
    let mut out = Out::open(a.out.output.as_deref())?;
    let int = |v: Option<u8>| v.map_or_else(String::new, |v| v.to_string());
    let real = |v: Option<f64>| v.map_or_else(String::new, num);
    let n = match a.table {
        AssignTable::Segments => {
            let s = &t.segments;
            let mut head = vec![
                "pattern",
                "route_id",
                "direction_id",
                "stop_sequence",
                "from_stop_id",
                "to_stop_id",
                "load",
            ];
            let caps = s.capacity.as_ref().zip(s.load_factor.as_ref());
            if caps.is_some() {
                head.extend(["capacity", "load_factor"]);
            }
            if s.denied_boardings.is_some() {
                head.push("denied_boardings");
            }
            if s.denied_travellers.is_some() {
                head.push("denied_travellers");
            }
            out.row(&head)?;
            for k in 0..s.load.len() {
                let mut row = vec![
                    s.pattern[k].to_string(),
                    s.route_id[k].clone(),
                    int(s.direction_id[k]),
                    s.stop_sequence[k].to_string(),
                    s.from_stop_id[k].clone(),
                    s.to_stop_id[k].clone(),
                    num(s.load[k]),
                ];
                if let Some((c, f)) = caps {
                    row.extend([real(c[k]), real(f[k])]);
                }
                if let Some(v) = &s.denied_boardings {
                    row.push(num(v[k]));
                }
                if let Some(v) = &s.denied_travellers {
                    row.push(num(v[k]));
                }
                out.row(&row)?;
            }
            s.load.len()
        }
        AssignTable::Stops => {
            let s = &t.stops;
            let mut head = vec![
                "stop_id",
                "boardings",
                "alightings",
                "transfers_in",
                "first_boardings",
            ];
            if s.denied_boardings.is_some() {
                head.push("denied_boardings");
            }
            if s.denied_travellers.is_some() {
                head.push("denied_travellers");
            }
            out.row(&head)?;
            for k in 0..s.stop_id.len() {
                let mut row = vec![
                    s.stop_id[k].clone(),
                    num(s.boardings[k]),
                    num(s.alightings[k]),
                    num(s.transfers_in[k]),
                    num(s.first_boardings[k]),
                ];
                if let Some(v) = &s.denied_boardings {
                    row.push(num(v[k]));
                }
                if let Some(v) = &s.denied_travellers {
                    row.push(num(v[k]));
                }
                out.row(&row)?;
            }
            s.stop_id.len()
        }
        AssignTable::Routes => {
            let r = &t.routes;
            let mut head = vec![
                "route_id",
                "direction_id",
                "boardings",
                "passenger_km",
                "passenger_hours",
                "max_load",
                "max_load_from_stop_id",
                "max_load_to_stop_id",
            ];
            let factor = match (
                &r.max_load_factor,
                &r.max_load_factor_from_stop_id,
                &r.max_load_factor_to_stop_id,
            ) {
                (Some(f), Some(a), Some(b)) => Some((f, a, b)),
                _ => None,
            };
            if factor.is_some() {
                head.extend([
                    "max_load_factor",
                    "max_load_factor_from_stop_id",
                    "max_load_factor_to_stop_id",
                ]);
            }
            if r.denied_boardings.is_some() {
                head.push("denied_boardings");
            }
            if r.denied_travellers.is_some() {
                head.push("denied_travellers");
            }
            out.row(&head)?;
            for k in 0..r.route_id.len() {
                let mut row = vec![
                    r.route_id[k].clone(),
                    int(r.direction_id[k]),
                    num(r.boardings[k]),
                    real(r.passenger_km[k]),
                    num(r.passenger_hours[k]),
                    num(r.max_load[k]),
                    r.max_load_from_stop_id[k].clone(),
                    r.max_load_to_stop_id[k].clone(),
                ];
                if let Some((f, a, b)) = factor {
                    row.extend([
                        real(f[k]),
                        a[k].clone().unwrap_or_default(),
                        b[k].clone().unwrap_or_default(),
                    ]);
                }
                if let Some(v) = &r.denied_boardings {
                    row.push(num(v[k]));
                }
                if let Some(v) = &r.denied_travellers {
                    row.push(num(v[k]));
                }
                out.row(&row)?;
            }
            r.route_id.len()
        }
        AssignTable::Pairs => {
            let r = &t.pairs;
            let mut head = vec![
                "from_id",
                "to_id",
                "trips",
                "assigned",
                "direct",
                "unassigned",
                "travel_time",
                "rides",
                "wait_time",
                "walk_time",
                "ride_time",
            ];
            let limit = match (&r.denied, &r.not_served, &r.extra_time) {
                (Some(a), Some(b), Some(c)) => Some((a, b, c)),
                _ => None,
            };
            if limit.is_some() {
                head.extend(["denied", "not_served", "extra_time"]);
            }
            out.row(&head)?;
            for k in 0..r.trips.len() {
                let mut row = vec![
                    o.ids[r.origin[k] as usize].clone(),
                    d.ids[r.destination[k] as usize].clone(),
                    num(r.trips[k]),
                    num(r.assigned[k]),
                    num(r.direct[k]),
                    num(r.unassigned[k]),
                    real(r.travel_time[k]),
                    real(r.rides[k]),
                    real(r.wait_time[k]),
                    real(r.walk_time[k]),
                    real(r.ride_time[k]),
                ];
                if let Some((a, b, c)) = limit {
                    row.extend([num(a[k]), num(b[k]), real(c[k])]);
                }
                out.row(&row)?;
            }
            r.trips.len()
        }
        AssignTable::Trips => {
            let Some(r) = &t.trips else {
                return Err(runtime("the assignment has no table of trips"));
            };
            let mut head = vec![
                "pattern",
                "route_id",
                "direction_id",
                "trip_id",
                "frequency_start",
                "stop_sequence",
                "from_stop_id",
                "to_stop_id",
                "departure",
                "load",
            ];
            let caps = r.capacity.as_ref().zip(r.load_factor.as_ref());
            if caps.is_some() {
                head.extend(["capacity", "load_factor"]);
            }
            if r.denied_boardings.is_some() {
                head.push("denied_boardings");
            }
            if r.denied_travellers.is_some() {
                head.push("denied_travellers");
            }
            out.row(&head)?;
            for k in 0..r.load.len() {
                let mut row = vec![
                    r.pattern[k].to_string(),
                    r.route_id[k].clone(),
                    int(r.direction_id[k]),
                    r.trip_id[k].clone(),
                    r.frequency_start[k].map_or_else(String::new, |v| v.to_string()),
                    r.stop_sequence[k].to_string(),
                    r.from_stop_id[k].clone(),
                    r.to_stop_id[k].clone(),
                    r.departure[k].to_string(),
                    num(r.load[k]),
                ];
                if let Some((c, f)) = caps {
                    row.extend([real(c[k]), real(f[k])]);
                }
                if let Some(v) = &r.denied_boardings {
                    row.push(num(v[k]));
                }
                if let Some(v) = &r.denied_travellers {
                    row.push(num(v[k]));
                }
                out.row(&row)?;
            }
            r.load.len()
        }
    };
    out.finish()?;
    ctx.progress(format!("{} pairs of demand, {n} rows", demand.len()));
    Ok(())
}
