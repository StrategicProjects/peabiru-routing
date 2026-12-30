//! `peabiru match`.

use crate::app::{DirectionsFormat, MatchArgs, MatchTable};
use crate::common::*;
use crate::trips::{
    check_osrm_options, check_street_names, maneuver_values, osrm_params, MANEUVER_COLS,
};
use peabiru_core::unstable::traces_with_ids;
use peabiru_core::{match_trace, osrm_match, read_traces, MatchParams, MatchedTrace, Trace};
use serde_json::Value;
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
        write_table(&res, table, out, geojson, !a.drop_geometry)?;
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
            let cols = [&["trace_id", "stretch"][..], &MANEUVER_COLS].concat();
            let mut t = Table::start(out, &cols, geojson, geometry)?;
            for trace in res {
                for s in &trace.stretches {
                    for m in &s.maneuvers {
                        let ids = [J::S(&trace.id), n(s.stretch)];
                        let vals = ids.into_iter().chain(maneuver_values(m)).collect();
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
        _ if is_geojson(path) => geojson(ctx, path),
        // the core says what other files are
        Some("gpx" | "kml" | "kmz") => read_traces(path).map_err(runtime),
        _ => Err(usage(format!(
            "--trace must be a .gpx, .kml, .geojson, .json or .csv file, got '{}'",
            path.display()
        ))),
    }
}

fn is_place(lon: f64, lat: f64) -> bool {
    lat.abs() <= 90.0 && lon.abs() <= 180.0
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
        if !is_place(lon, lat) {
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

/// The lines of a GeoJSON file, each a trace; the other geometries are left
/// out (a warning).
fn geojson(ctx: &Ctx, path: &Path) -> Res<Vec<Trace>> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| runtime(format!("cannot read {}: {e}", path.display())))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let v: Value = serde_json::from_str(text)
        .map_err(|e| runtime(format!("{}: not GeoJSON: {e}", path.display())))?;
    let features: Vec<&Value> = match v.get("features") {
        Some(Value::Array(f)) => f.iter().collect(),
        _ => vec![&v],
    };
    let mut groups = Vec::new();
    let mut others = 0;
    for f in features {
        let geometry = match f.get("type").and_then(Value::as_str) {
            Some("Feature") => f.get("geometry").unwrap_or(&Value::Null),
            _ => f,
        };
        let mut lines = Vec::new();
        others += read_lines(path, geometry, &mut lines)?;
        if lines.is_empty() {
            continue;
        }
        // the first of these that it has; the `id` of the feature itself is
        // where GeoJSON puts it, and what GDAL gives as a column of that name
        let property = |key: &str| f.get("properties").and_then(|p| p.get(key));
        let ids = [
            property("trace_id"),
            property("id"),
            f.get("id"),
            property("name"),
        ];
        groups.push((ids.into_iter().flatten().find_map(id_text), lines));
    }
    let traces = traces_with_ids(groups);
    if traces.is_empty() {
        return Err(runtime(format!(
            "{}: there are no lines (LineString, MultiLineString)",
            path.display()
        )));
    }
    if others > 0 {
        ctx.warn(format!(
            "{}: {others} geometry(ies) other than lines are left out",
            path.display()
        ));
    }
    Ok(traces)
}

/// An id as text: a string that is not blank, or a number, a whole one
/// without decimals.
fn id_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Number(n) => Some(match n.as_f64() {
            Some(x) if n.is_f64() && x.fract() == 0.0 && x.abs() < 1e15 => format!("{x:.0}"),
            _ => n.to_string(),
        }),
        _ => None,
    }
}

/// Add the lines of a geometry, `(lat, lon)`, and say how many of its parts
/// are something else.
fn read_lines(path: &Path, g: &Value, lines: &mut Vec<Vec<(f64, f64)>>) -> Res<usize> {
    let part = |key: &str| g.get(key).unwrap_or(&Value::Null);
    let mut line = |v: &Value| -> Res<()> {
        let points = positions(path, v)?;
        if let Some([lon, lat]) = points.iter().find(|p| !is_place(p[0], p[1])) {
            return Err(runtime(format!(
                "{}: [{lon},{lat}] is not a place in degrees (longitude, latitude)",
                path.display()
            )));
        }
        lines.push(points.into_iter().map(|[lon, lat]| (lat, lon)).collect());
        Ok(())
    };
    match g.get("type").and_then(Value::as_str) {
        Some("LineString") => line(part("coordinates"))?,
        Some("MultiLineString") => {
            let bad = || runtime(format!("{}: bad coordinates in a geometry", path.display()));
            let all = part("coordinates").as_array().ok_or_else(bad)?;
            all.iter().try_for_each(line)?;
        }
        Some("GeometryCollection") => {
            let all = part("geometries").as_array();
            let mut others = 0;
            for g in all.into_iter().flatten() {
                others += read_lines(path, g, lines)?;
            }
            return Ok(others);
        }
        Some("Point" | "MultiPoint" | "Polygon" | "MultiPolygon") => return Ok(1),
        // a feature without a geometry
        None if g.is_null() => return Ok(1),
        _ => {
            return Err(runtime(format!(
                "{}: not GeoJSON: a geometry of no known type",
                path.display()
            )))
        }
    }
    Ok(0)
}
