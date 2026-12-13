//! `peabiru supply` and `peabiru vehicles`.

use crate::app::{SupplyArgs, SupplyGroup, VehicleTable, VehiclesArgs};
use crate::common::*;
use peabiru_core::{SupplyBy, SupplyParams, VehiclesParams};

/// A time of day `HH:MM` or `HH:MM:SS` (hours as they come), in seconds.
pub fn time_of_day(text: &str) -> Option<i32> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    let digits = |p: &str, most: usize| {
        (1..=most).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit())
    };
    if !(2..=3).contains(&parts.len())
        || !digits(parts[0], 3)
        || !parts[1..].iter().all(|p| p.len() == 2 && digits(p, 2))
    {
        return None;
    }
    let n: Vec<i32> = parts.iter().map(|p| p.parse().unwrap_or(0)).collect();
    let seconds = n.get(2).copied().unwrap_or(0);
    (n[1] < 60 && seconds < 60).then_some(n[0] * 3600 + n[1] * 60 + seconds)
}

/// A whole number of seconds given to `--name`.
fn seconds(name: &str, v: &str) -> Res<i32> {
    v.trim().parse::<i32>().map_err(|_| {
        usage(format!(
            "--{name} must be a whole number of seconds, got '{v}'"
        ))
    })
}

/// `peabiru supply`: the table of `transit_supply()`, as CSV.
pub fn supply(a: SupplyArgs) -> Res<()> {
    let ctx = Ctx::new("supply", a.net.quiet);
    let day = date("date", &a.date)?;
    let mut p = SupplyParams::default();
    p.layover = seconds("layover", &a.layover)?;
    p.by = match a.by {
        SupplyGroup::RouteDirection => SupplyBy::RouteDirection,
        SupplyGroup::Route => SupplyBy::Route,
        SupplyGroup::Pattern => SupplyBy::Pattern,
    };
    for band in a.time_bands.iter().flatten() {
        let ends = band
            .split_once('-')
            .and_then(|(s, e)| Some((time_of_day(s)?, time_of_day(e)?)));
        p.time_bands.push(ends.ok_or_else(|| {
            usage(format!(
                "--time-bands must be START-END with times HH:MM[:SS], got '{band}'"
            ))
        })?);
    }
    let built = build(&ctx, &a.net)?;
    let s = peabiru_core::transit_supply(&built.net, day, &p)?;
    let mut out = Out::open(a.out.output.as_deref())?;
    let mut header: Vec<&str> = Vec::new();
    if s.pattern.is_some() {
        header.push("pattern");
    }
    header.extend(["route_id", "route_short_name", "mode"]);
    if s.direction_id.is_some() {
        header.push("direction_id");
    }
    header.extend([
        "band",
        "band_start",
        "band_end",
        "trips",
        "first_departure",
        "last_departure",
        "headway_mean",
        "headway_max",
        "running_time_median",
        "running_time_p10",
        "running_time_p90",
        "distance",
        "speed_kmh",
        "vehicle_hours",
        "vehicle_km",
        "cycle_time",
        "vehicles",
        "cycle_assumed",
    ]);
    out.row(&header)?;
    for k in 0..s.trips.len() {
        let mut row: Vec<String> = Vec::with_capacity(header.len());
        if let Some(p) = &s.pattern {
            row.push(p[k].to_string());
        }
        row.push(s.route_id[k].clone());
        row.push(s.route_short_name[k].clone().unwrap_or_default());
        row.push(s.mode[k].to_string());
        if let Some(d) = &s.direction_id {
            row.push(opt(d[k]));
        }
        row.extend([
            s.band[k].to_string(),
            s.band_start[k].to_string(),
            s.band_end[k].to_string(),
            s.trips[k].to_string(),
            s.first_departure[k].to_string(),
            s.last_departure[k].to_string(),
            opt(s.headway_mean[k]),
            opt(s.headway_max[k]),
            s.running_time_median[k].to_string(),
            s.running_time_p10[k].to_string(),
            s.running_time_p90[k].to_string(),
            opt(s.distance[k]),
            opt(s.speed_kmh[k]),
            s.vehicle_hours[k].to_string(),
            opt(s.vehicle_km[k]),
            opt(s.cycle_time[k]),
            opt(s.vehicles[k]),
            opt(s.cycle_assumed[k]),
        ]);
        out.row(&row)?;
    }
    out.finish()?;
    if let Some(note) = s.direction_note() {
        ctx.note(format!(
            "{note} Use --by pattern for rows of one direction, and `peabiru vehicles` for the \
             vehicles the timetable needs."
        ));
    }
    ctx.progress(format!("{} rows", s.trips.len()));
    Ok(())
}

/// `peabiru vehicles`: one of the tables of `transit_vehicles()`, as CSV.
pub fn vehicles(a: VehiclesArgs) -> Res<()> {
    let ctx = Ctx::new("vehicles", a.net.quiet);
    let day = date("date", &a.date)?;
    let mut p = VehiclesParams::default();
    p.layover = seconds("layover", &a.layover)?;
    p.resolution = seconds("resolution", &a.resolution)?;
    p.terminal_radius = number("terminal-radius", &a.terminal_radius)?;
    let built = build(&ctx, &a.net)?;
    let v = peabiru_core::transit_vehicles(&built.net, day, &p)?;
    let mut out = Out::open(a.out.output.as_deref())?;
    let n = match a.table {
        VehicleTable::Summary => {
            let s = &v.summary;
            out.row(&[
                "route_id",
                "trips",
                "vehicles",
                "peak_vehicles",
                "peak_time",
                "vehicle_hours",
                "layover_hours",
            ])?;
            for k in 0..s.route_id.len() {
                out.row(&[
                    s.route_id[k].clone().unwrap_or_default(),
                    s.trips[k].to_string(),
                    s.vehicles[k].to_string(),
                    s.peak_vehicles[k].to_string(),
                    opt(s.peak_time[k]),
                    s.vehicle_hours[k].to_string(),
                    s.layover_hours[k].to_string(),
                ])?;
            }
            s.route_id.len()
        }
        VehicleTable::Blocks => {
            let b = &v.blocks;
            out.row(&[
                "vehicle",
                "route_id",
                "block_id",
                "trip_id",
                "pattern",
                "departure",
                "arrival",
                "from_stop_id",
                "to_stop_id",
                "order",
            ])?;
            for k in 0..b.vehicle.len() {
                out.row(&[
                    b.vehicle[k].to_string(),
                    b.route_id[k].clone(),
                    b.block_id[k].clone().unwrap_or_default(),
                    b.trip_id[k].clone(),
                    b.pattern[k].to_string(),
                    b.departure[k].to_string(),
                    b.arrival[k].to_string(),
                    b.from_stop_id[k].clone(),
                    b.to_stop_id[k].clone(),
                    b.order[k].to_string(),
                ])?;
            }
            b.vehicle.len()
        }
        VehicleTable::InService => {
            let t = &v.in_service;
            out.row(&["route_id", "time", "vehicles"])?;
            for k in 0..t.time.len() {
                out.row(&[
                    t.route_id[k].clone().unwrap_or_default(),
                    t.time[k].to_string(),
                    t.vehicles[k].to_string(),
                ])?;
            }
            t.time.len()
        }
    };
    out.finish()?;
    ctx.progress(format!("{n} rows"));
    Ok(())
}
