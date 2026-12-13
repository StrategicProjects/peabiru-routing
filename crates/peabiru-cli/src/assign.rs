//! `peabiru assign`.

use crate::app::{AssignArgs, AssignTable};
use crate::common::*;
use peabiru_core::{AssignMethod, AssignParams};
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
            out.row(&[
                "pattern",
                "route_id",
                "direction_id",
                "stop_sequence",
                "from_stop_id",
                "to_stop_id",
                "load",
            ])?;
            for k in 0..s.load.len() {
                out.row(&[
                    s.pattern[k].to_string(),
                    s.route_id[k].clone(),
                    int(s.direction_id[k]),
                    s.stop_sequence[k].to_string(),
                    s.from_stop_id[k].clone(),
                    s.to_stop_id[k].clone(),
                    num(s.load[k]),
                ])?;
            }
            s.load.len()
        }
        AssignTable::Stops => {
            let s = &t.stops;
            out.row(&[
                "stop_id",
                "boardings",
                "alightings",
                "transfers_in",
                "first_boardings",
            ])?;
            for k in 0..s.stop_id.len() {
                out.row(&[
                    s.stop_id[k].clone(),
                    num(s.boardings[k]),
                    num(s.alightings[k]),
                    num(s.transfers_in[k]),
                    num(s.first_boardings[k]),
                ])?;
            }
            s.stop_id.len()
        }
        AssignTable::Routes => {
            let r = &t.routes;
            out.row(&[
                "route_id",
                "direction_id",
                "boardings",
                "passenger_km",
                "passenger_hours",
                "max_load",
                "max_load_from_stop_id",
                "max_load_to_stop_id",
            ])?;
            for k in 0..r.route_id.len() {
                out.row(&[
                    r.route_id[k].clone(),
                    int(r.direction_id[k]),
                    num(r.boardings[k]),
                    real(r.passenger_km[k]),
                    num(r.passenger_hours[k]),
                    num(r.max_load[k]),
                    r.max_load_from_stop_id[k].clone(),
                    r.max_load_to_stop_id[k].clone(),
                ])?;
            }
            r.route_id.len()
        }
        AssignTable::Pairs => {
            let r = &t.pairs;
            out.row(&[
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
            ])?;
            for k in 0..r.trips.len() {
                out.row(&[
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
                ])?;
            }
            r.trips.len()
        }
        AssignTable::Trips => {
            let Some(r) = &t.trips else {
                return Err(runtime("the assignment has no table of trips"));
            };
            out.row(&[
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
            ])?;
            for k in 0..r.load.len() {
                out.row(&[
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
                ])?;
            }
            r.load.len()
        }
    };
    out.finish()?;
    ctx.progress(format!("{} pairs of demand, {n} rows", demand.len()));
    Ok(())
}
