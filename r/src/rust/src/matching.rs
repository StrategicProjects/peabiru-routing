//! `match_trace()` and `read_trace()`: the core's tables of the traces
//! matched to the streets as plain vectors, one element per row, or the JSON
//! text of each trace in the format of OSRM's match answer.

use super::directions::{maneuver_columns, osrm_params};
use super::{err, interruptible, network, rstrs, Outcome};
use extendr_api::prelude::*;
use extendr_api::Result;
use peabiru_core::unstable::{read_traces_with_note, traces_with_ids};
use peabiru_core::{
    match_trace, osrm_match, Maneuver, MatchParams, MatchedPoint, MatchedStretch, Trace,
};

/// The traces with these ids, whose points follow each other in `lat` and
/// `lon`, `n_points` of each, by car. `output` is `"route"`, `"points"` or
/// `"directions"`; the result is a list with `lost`, the ids of the traces
/// that follow no street, and the columns of that table: `trace` (1-based)
/// and those of the command line from the second on, `NA` where there is no
/// value, and the line of each row as `n_points` and flat `x`, `y` (these
/// three empty with `drop_geometry` and missing for the points). With `osrm`
/// (`c(geometry, driving_side)`, else `NULL`; the output has to be
/// `"directions"`), `osrm` instead of the columns: the JSON text of every
/// trace.
/// @noRd
#[extendr]
#[allow(clippy::too_many_arguments)]
fn rs_match_trace(
    ptr: Robj,
    ids: Strings,
    n_points: &[i32],
    lat: &[f64],
    lon: &[f64],
    radius: f64,
    gps_accuracy: f64,
    output: &str,
    n_threads: i32,
    drop_geometry: bool,
    scenario: Robj,
    osrm: Robj,
) -> Result<Robj> {
    let n = network(&ptr)?;
    let osrm = match osrm.as_str_vector().as_deref() {
        Some([geometry, driving_side]) => Some(osrm_params(geometry, driving_side)?),
        Some(_) => return Err(err("osrm must be NULL or c(geometry, driving_side)")),
        None => None,
    };
    let mut rest = lat.iter().zip(lon).map(|(&lat, &lon)| (lat, lon));
    let traces: Vec<Trace> = rstrs(&ids)
        .iter()
        .zip(n_points)
        .map(|(id, &n)| {
            let points = rest.by_ref().take(n.max(0) as usize).collect();
            Trace::new(id.as_ref(), points)
        })
        .collect();
    let mut p = MatchParams::default();
    p.radius = radius;
    p.gps_accuracy = gps_accuracy;
    p.directions = output == "directions";
    p.drop_geometry = drop_geometry;
    p.scenario = crate::scenario::scenario_of(&scenario)?;
    p.n_threads = n_threads.max(0) as usize;
    let res = match interruptible(&p.cancel, || match_trace(&n.net, &traces, &p))? {
        Outcome::Done(v) => v,
        Outcome::Stopped(cond) => return super::stopped(cond),
    };
    let lost: Vec<&str> = res
        .iter()
        .filter(|t| !t.stretches.iter().any(|s| s.matched))
        .map(|t| t.id.as_str())
        .collect();
    let mut columns: Vec<(&str, Robj)> = vec![("lost", lost.into())];
    if let Some(p) = osrm {
        let texts: Vec<String> = res
            .iter()
            .map(|t| osrm_match(&n.net, t, &p).map_err(err))
            .collect::<Result<_>>()?;
        columns.push(("osrm", texts.into()));
        return Ok(List::from_pairs(columns).into());
    }
    match output {
        "route" => {
            let rows: Vec<(i32, &MatchedStretch)> = (1..)
                .zip(&res)
                .flat_map(|(i, t)| t.stretches.iter().map(move |s| (i, s)))
                .collect();
            columns.extend(stretch_columns(&rows, drop_geometry));
        }
        "points" => {
            let rows: Vec<(i32, &MatchedPoint)> = (1..)
                .zip(&res)
                .flat_map(|(i, t)| t.points.iter().map(move |m| (i, m)))
                .collect();
            columns.extend(point_columns(&rows));
        }
        "directions" => {
            let mut at: [Vec<i32>; 2] = [Vec::new(), Vec::new()];
            let mut rows: Vec<&Maneuver> = Vec::new();
            for (i, t) in (1..).zip(&res) {
                for s in &t.stretches {
                    for m in &s.maneuvers {
                        at[0].push(i);
                        at[1].push(s.stretch as i32);
                        rows.push(m);
                    }
                }
            }
            let [trace, stretch] = at;
            columns.push(("trace", trace.into()));
            columns.push(("stretch", stretch.into()));
            columns.extend(maneuver_columns(&n.net, &rows, drop_geometry));
        }
        _ => return Err(err(format!("unknown output {output:?}"))),
    }
    Ok(List::from_pairs(columns).into())
}

/// The columns of `output = "route"`; the lines as in [`maneuver_columns`].
fn stretch_columns(
    rows: &[(i32, &MatchedStretch)],
    drop_geometry: bool,
) -> [(&'static str, Robj); 11] {
    let int = |f: fn(&MatchedStretch) -> i32| -> Robj {
        rows.iter().map(|r| f(r.1)).collect::<Vec<_>>().into()
    };
    let with_line = || {
        rows.iter()
            .filter(|_| !drop_geometry)
            .map(|r| &r.1.geometry)
    };
    let line = |k: usize| -> Robj {
        let of = |g: &Vec<[f64; 2]>| g.iter().map(|c| c[k]).collect::<Vec<f64>>();
        with_line().flat_map(of).collect::<Vec<f64>>().into()
    };
    let matched: Vec<bool> = rows.iter().map(|r| r.1.matched).collect();
    let duration: Vec<Option<i32>> = rows.iter().map(|r| r.1.duration).collect();
    let edges: Vec<String> = rows.iter().map(|r| r.1.edge_id_list()).collect();
    let n_points: Vec<i32> = with_line().map(|g| g.len() as i32).collect();
    [
        (
            "trace",
            rows.iter().map(|r| r.0).collect::<Vec<i32>>().into(),
        ),
        ("stretch", int(|s| s.stretch as i32)),
        ("matched", matched.into()),
        ("first_point", int(|s| s.first_point as i32)),
        ("last_point", int(|s| s.last_point as i32)),
        ("distance", int(|s| s.distance)),
        ("duration", duration.into()),
        ("edge_ids", edges.into()),
        ("n_points", n_points.into()),
        ("x", line(0)),
        ("y", line(1)),
    ]
}

/// The columns of `output = "points"`.
fn point_columns(rows: &[(i32, &MatchedPoint)]) -> [(&'static str, Robj); 12] {
    let int = |f: fn(&MatchedPoint) -> Option<i32>| -> Robj {
        rows.iter().map(|r| f(r.1)).collect::<Vec<_>>().into()
    };
    let num = |f: fn(&MatchedPoint) -> Option<f64>| -> Robj {
        rows.iter().map(|r| f(r.1)).collect::<Vec<_>>().into()
    };
    let matched: Vec<bool> = rows.iter().map(|r| r.1.matched).collect();
    [
        (
            "trace",
            rows.iter().map(|r| r.0).collect::<Vec<i32>>().into(),
        ),
        ("point", int(|m| Some(m.point as i32))),
        ("lon", num(|m| Some(m.lon))),
        ("lat", num(|m| Some(m.lat))),
        ("matched", matched.into()),
        ("stretch", int(|m| Some(m.stretch as i32))),
        ("edge_id", int(|m| m.edge_id.map(|e| e as i32))),
        ("osm_id", num(|m| m.osm_id.map(|w| w as f64))),
        ("offset", num(|m| m.offset)),
        ("distance", num(|m| m.distance)),
        ("matched_lon", num(|m| m.matched_lon)),
        ("matched_lat", num(|m| m.matched_lat)),
    ]
}

/// The traces of a `.gpx`, `.kml`, `.geojson` or `.json` file: `ids` and
/// `n_points`, one per trace, the points of all of them as `lon` and `lat`,
/// and `note`, a warning to give if geometries are left out.
/// @noRd
#[extendr]
fn rs_read_traces(path: &str) -> Result<Robj> {
    let (traces, note) = read_traces_with_note(path).map_err(err)?;
    let ids: Vec<&str> = traces.iter().map(|t| t.id.as_str()).collect();
    let n_points: Vec<i32> = traces.iter().map(|t| t.points.len() as i32).collect();
    let column = |f: fn(&(f64, f64)) -> f64| -> Vec<f64> {
        let points = traces.iter().flat_map(|t| &t.points);
        points.map(f).collect()
    };
    Ok(list!(
        ids = ids,
        n_points = n_points,
        lon = column(|p| p.1),
        lat = column(|p| p.0),
        note = note.into_iter().collect::<Vec<String>>()
    )
    .into())
}

/// The ids of the traces that lines are, as those of a file have them: of
/// each feature its name (`NA` for none) and how many lines it has.
/// @noRd
#[extendr]
fn rs_trace_ids(names: Strings, n_lines: &[i32]) -> Result<Vec<String>> {
    let groups = rstrs(&names)
        .iter()
        .zip(n_lines)
        .map(|(name, &n)| {
            let name = (!name.is_na()).then(|| name.as_ref().to_string());
            (name, vec![vec![(0.0, 0.0)]; n.max(0) as usize])
        })
        .collect();
    let traces = traces_with_ids(groups).map_err(err)?;
    Ok(traces.into_iter().map(|t| t.id).collect())
}

/// The integers whose bits these doubles are, as the class `integer64` of
/// 'bit64' has them, as text; its `NA`, the least of them, is `NA`.
/// @noRd
#[extendr]
fn rs_integer64_text(x: &[f64]) -> Strings {
    let text = |x: &f64| match x.to_bits() as i64 {
        i64::MIN => Rstr::na(),
        n => Rstr::from(n.to_string()),
    };
    x.iter().map(text).collect()
}

extendr_module! {
    mod matching;
    fn rs_match_trace;
    fn rs_read_traces;
    fn rs_trace_ids;
    fn rs_integer64_text;
}
