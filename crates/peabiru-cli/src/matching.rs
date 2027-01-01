//! `peabiru match`.

use crate::app::{DirectionsFormat, MatchArgs, MatchTable};
use crate::common::*;
use crate::trips::{
    check_osrm_options, check_street_names, maneuver_cols, maneuver_values, not_avoided,
    osrm_params,
};
use peabiru_core::unstable::read_traces_with_note;
use peabiru_core::{match_trace, osrm_match, MatchParams, MatchedTrace, Trace};
use std::collections::HashMap;
use std::path::Path;

pub fn match_traces(a: MatchArgs) -> Res<()> {
    let osrm = a.format == DirectionsFormat::Osrm;
    check_osrm_options(osrm, a.geometry, a.driving_side, a.drop_geometry)?;
    let table = match a.table {
        Some(MatchTable::Route | MatchTable::Points) if osrm => {
            return Err(usage(
                "--format osrm writes the directions: leave --table out, or give --table \
                 directions",
            ));
        }
        Some(t) => t,
        None if osrm => MatchTable::Directions,
        None => MatchTable::Route,
    };
    let mut p = MatchParams::default();
    p.mode = street_mode("mode", &a.mode)?;
    p.radius = number("radius", &a.radius)?;
    p.gps_accuracy = number("gps-accuracy", &a.gps_accuracy)?;
    p.directions = table == MatchTable::Directions;
    p.drop_geometry = a.drop_geometry;
    p.n_threads = threads(&a.net);
    p.cancel = cancel_token().clone();
    let ctx = Ctx::new("match", a.net.quiet);
    let traces = read(&ctx, &a.trace)?;
    let built = build(&ctx, &a.net)?;
    if p.directions {
        check_street_names(&built.net)?;
    }
    p.scenario = scenario(&ctx, &a.scenario, &built.net)?;
    let res = match_trace(&built.net, &traces, &p)?;

    let lost: Vec<String> = res
        .iter()
        .filter(|t| !t.stretches.iter().any(|s| s.matched))
        .map(|t| format!("\"{}\"", t.id))
        .collect();
    if !lost.is_empty() {
        ctx.warn(format!(
            "{} trace(s) follow no street that a car may use: {}",
            lost.len(),
            lost.join(", ")
        ));
    }
    let mut out = Out::open(a.out.output.as_deref())?;
    if osrm {
        let p = osrm_params(a.geometry, a.driving_side);
        for t in &res {
            let (id, answer) = (J::S(&t.id).json(), osrm_match(&built.net, t, &p)?);
            out.write_str(&format!("{{\"trace_id\":{id},\"osrm\":{answer}}}\n"))?;
        }
        out.finish()?;
    } else {
        let geojson = a.format == DirectionsFormat::Geojson;
        write_table(&built.net, &res, table, out, geojson, !a.drop_geometry)?;
    }
    let stretches = res.iter().flat_map(|t| &t.stretches);
    let (on, gaps): (Vec<_>, Vec<_>) = stretches.partition(|s| s.matched);
    ctx.progress(format!(
        "{} trace(s), {} stretch(es) on the streets, {} gap(s)",
        res.len(),
        on.len(),
        gaps.len()
    ));
    Ok(())
}

fn write_table(
    net: &peabiru_core::Network,
    res: &[MatchedTrace],
    table: MatchTable,
    out: Out,
    geojson: bool,
    geometry: bool,
) -> Res<()> {
    let n = |x: u32| J::I(i64::from(x));
    match table {
        MatchTable::Route => {
            let cols = [
                "trace_id",
                "stretch",
                "matched",
                "first_point",
                "last_point",
                "distance",
                "duration",
                "edge_ids",
            ];
            let mut t = Table::start(out, &cols, geojson, geometry)?;
            for trace in res {
                for s in &trace.stretches {
                    let edges = s.edge_id_list();
                    let vals = vec![
                        J::S(&trace.id),
                        n(s.stretch),
                        J::B(s.matched),
                        n(s.first_point),
                        n(s.last_point),
                        J::I(i64::from(s.distance)),
                        s.duration.map_or(J::Null, |d| J::I(i64::from(d))),
                        J::S(&edges),
                    ];
                    t.row(vals, Geom::Line(&s.geometry))?;
                }
            }
            t.finish()
        }
        MatchTable::Points => {
            let cols = [
                "trace_id",
                "point",
                "lon",
                "lat",
                "matched",
                "stretch",
                "edge_id",
                "osm_id",
                "offset",
                "distance",
                "matched_lon",
                "matched_lat",
            ];
            // the places are columns already: a geometry in GeoJSON alone
            let mut t = Table::start(out, &cols, geojson, geojson && geometry)?;
            let f = |x: Option<f64>| x.map_or(J::Null, J::N);
            for trace in res {
                for m in &trace.points {
                    let vals = vec![
                        J::S(&trace.id),
                        n(m.point),
                        J::N(m.lon),
                        J::N(m.lat),
                        J::B(m.matched),
                        n(m.stretch),
                        m.edge_id.map_or(J::Null, n),
                        m.osm_id.map_or(J::Null, J::I),
                        f(m.offset),
                        f(m.distance),
                        f(m.matched_lon),
                        f(m.matched_lat),
                    ];
                    let place = [
                        m.matched_lon.unwrap_or(m.lon),
                        m.matched_lat.unwrap_or(m.lat),
                    ];
                    t.row(vals, Geom::Point(place))?;
                }
            }
            t.finish()
        }
        MatchTable::Directions => {
            let cols = [&["trace_id", "stretch"][..], &maneuver_cols(net)].concat();
            let mut t = Table::start(out, &cols, geojson, geometry)?;
            for trace in res {
                for s in &trace.stretches {
                    for m in &s.maneuvers {
                        let ids = [J::S(&trace.id), n(s.stretch)];
                        let left = not_avoided(m);
                        let vals = ids.into_iter().chain(maneuver_values(m, &left)).collect();
                        t.row(vals, Geom::Line(&m.geometry))?;
                    }
                }
            }
            t.finish()
        }
    }
}

/// The traces of `--trace`, by the extension of the file.
fn read(ctx: &Ctx, path: &Path) -> Res<Vec<Trace>> {
    let extension = path.extension().and_then(|e| e.to_str());
    match extension.map(str::to_ascii_lowercase).as_deref() {
        Some("csv") => csv(path),
        // the core says what a KMZ is
        Some("gpx" | "kml" | "kmz" | "geojson" | "json") => {
            let (traces, note) = read_traces_with_note(path).map_err(runtime)?;
            if let Some(note) = note {
                ctx.warn(note);
            }
            Ok(traces)
        }
        _ => Err(usage(format!(
            "--trace must be a .gpx, .kml, .geojson, .json or .csv file, got '{}'",
            path.display()
        ))),
    }
}

/// The points of a CSV file with `lon`, `lat` and perhaps `trace_id`: the
/// traces in the order they first appear, `1` without ids.
fn csv(path: &Path) -> Res<Vec<Trace>> {
    let csv = Csv::read(path)?;
    let (clon, clat) = (csv.col("lon")?, csv.col("lat")?);
    let cid = csv.header.iter().position(|h| h == "trace_id");
    let mut traces: Vec<Trace> = Vec::new();
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    for r in 0..csv.rows.len() {
        let line = || format!("{}:{}", path.display(), r + 2);
        let id = cid.map_or("1", |c| csv.get(r, c));
        if id.trim().is_empty() {
            return Err(runtime(format!("{}: the trace_id is missing", line())));
        }
        let (Some(lon), Some(lat)) = (csv.num(r, clon)?, csv.num(r, clat)?) else {
            return Err(runtime(format!(
                "{}: a coordinate is missing: leave the point out",
                line()
            )));
        };
        if lat.abs() > 90.0 || lon.abs() > 180.0 {
            return Err(runtime(format!(
                "{}: lon {lon}, lat {lat} is not a place in degrees",
                line()
            )));
        }
        let k = *by_id.entry(id).or_insert_with(|| {
            traces.push(Trace::new(id, Vec::new()));
            traces.len() - 1
        });
        traces[k].points.push((lat, lon));
    }
    if traces.is_empty() {
        return Err(runtime(format!("{}: there are no points", path.display())));
    }
    Ok(traces)
}
