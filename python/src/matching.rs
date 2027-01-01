//! `match_trace()` and `read_trace()`: the core's tables of the traces
//! matched to the streets as flat columns, one element per row, or the JSON
//! text of each trace in the format of OSRM's match answer.

use super::directions::{maneuver_columns, osrm_params};
use super::{f64_bytes, i32_bytes, interruptible, points, value_err, Network};
use peabiru_core::unstable::{read_traces_with_note, traces_with_ids};
use peabiru_core::{
    match_trace as match_trace_core, osrm_match, Maneuver, MatchParams, MatchedPoint,
    MatchedStretch, Trace,
};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use std::path::PathBuf;

/// The traces with these ids, whose points follow each other in `lat` and
/// `lon`, `n_points` of each, by car. `output` is `route`, `points` or
/// `directions`. A dict with `lost`, the ids of the traces that follow no
/// street, and the columns of that table: `trace` (0-based) and those of
/// the command line from the second on. The whole and the decimal numbers
/// are int32 and float64 bytes (NaN where missing); text, and whole numbers
/// that may be missing, lists with `None`. The lines are `x`, `y`,
/// `n_points` per row (empty with `drop_geometry`; the points have none).
/// With `osrm` (`(geometry, driving_side)`; the output has to be
/// `directions`), `osrm` instead of the columns: the JSON text of every
/// trace.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub(crate) fn match_trace<'py>(
    py: Python<'py>,
    network: &Bound<'py, Network>,
    ids: Vec<String>,
    n_points: Vec<i32>,
    lat: &[u8],
    lon: &[u8],
    radius: f64,
    gps_accuracy: f64,
    output: &str,
    n_threads: usize,
    drop_geometry: bool,
    scenario: Option<Bound<'py, PyDict>>,
    osrm: Option<(String, String)>,
) -> PyResult<Bound<'py, PyDict>> {
    let n = network.get();
    let osrm = osrm.map(|(g, s)| osrm_params(&g, &s)).transpose()?;
    let mut rest = points(lat, lon)?.into_iter();
    let traces: Vec<Trace> = ids
        .into_iter()
        .zip(n_points)
        .map(|(id, n)| Trace::new(id, rest.by_ref().take(n.max(0) as usize).collect()))
        .collect();
    let mut p = MatchParams::default();
    p.radius = radius;
    p.gps_accuracy = gps_accuracy;
    p.directions = output == "directions";
    p.drop_geometry = drop_geometry;
    p.scenario = crate::scenario::scenario_of(scenario.as_ref())?;
    p.n_threads = n_threads;
    let res = interruptible(py, &p.cancel, || match_trace_core(&n.net, &traces, &p))?;
    let out = PyDict::new(py);
    let lost: Vec<&str> = res
        .iter()
        .filter(|t| !t.stretches.iter().any(|s| s.matched))
        .map(|t| t.id.as_str())
        .collect();
    out.set_item("lost", lost)?;
    if let Some(p) = osrm {
        let texts = py
            .detach(|| {
                res.iter()
                    .map(|t| osrm_match(&n.net, t, &p))
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(value_err)?;
        out.set_item("osrm", texts)?;
        return Ok(out);
    }
    match output {
        "route" => {
            let rows: Vec<(i32, &MatchedStretch)> = (0..)
                .zip(&res)
                .flat_map(|(i, t)| t.stretches.iter().map(move |s| (i, s)))
                .collect();
            stretch_columns(py, &out, &rows, drop_geometry)?;
        }
        "points" => {
            let rows: Vec<(i32, &MatchedPoint)> = (0..)
                .zip(&res)
                .flat_map(|(i, t)| t.points.iter().map(move |m| (i, m)))
                .collect();
            point_columns(py, &out, &rows)?;
        }
        "directions" => {
            let (mut trace, mut stretch) = (Vec::new(), Vec::new());
            let mut rows: Vec<&Maneuver> = Vec::new();
            for (i, t) in (0..).zip(&res) {
                for s in &t.stretches {
                    for m in &s.maneuvers {
                        trace.push(i);
                        stretch.push(s.stretch as i32);
                        rows.push(m);
                    }
                }
            }
            out.set_item("trace", i32_bytes(py, &trace)?)?;
            out.set_item("stretch", i32_bytes(py, &stretch)?)?;
            maneuver_columns(py, &n.net, &out, &rows, drop_geometry)?;
        }
        _ => return Err(value_err(format!("unknown output {output:?}"))),
    }
    Ok(out)
}

/// The columns of the output `route`.
fn stretch_columns(
    py: Python<'_>,
    out: &Bound<'_, PyDict>,
    rows: &[(i32, &MatchedStretch)],
    drop_geometry: bool,
) -> PyResult<()> {
    let int = |f: fn(&MatchedStretch) -> i32| -> Vec<i32> { rows.iter().map(|r| f(r.1)).collect() };
    for (name, v) in [
        ("trace", rows.iter().map(|r| r.0).collect()),
        ("stretch", int(|s| s.stretch as i32)),
        ("first_point", int(|s| s.first_point as i32)),
        ("last_point", int(|s| s.last_point as i32)),
        ("distance", int(|s| s.distance)),
    ] {
        out.set_item(name, i32_bytes(py, &v)?)?;
    }
    let matched: Vec<bool> = rows.iter().map(|r| r.1.matched).collect();
    out.set_item("matched", matched)?;
    let duration: Vec<Option<i32>> = rows.iter().map(|r| r.1.duration).collect();
    out.set_item("duration", duration)?;
    let edges: Vec<String> = rows.iter().map(|r| r.1.edge_id_list()).collect();
    out.set_item("edge_ids", edges)?;
    let (mut n_points, mut x, mut y) = (Vec::new(), Vec::new(), Vec::new());
    for (_, s) in rows.iter().filter(|_| !drop_geometry) {
        n_points.push(s.geometry.len() as i32);
        x.extend(s.geometry.iter().map(|c| c[0]));
        y.extend(s.geometry.iter().map(|c| c[1]));
    }
    out.set_item("n_points", i32_bytes(py, &n_points)?)?;
    out.set_item("x", f64_bytes(py, &x)?)?;
    out.set_item("y", f64_bytes(py, &y)?)
}

/// The columns of the output `points`.
fn point_columns(
    py: Python<'_>,
    out: &Bound<'_, PyDict>,
    rows: &[(i32, &MatchedPoint)],
) -> PyResult<()> {
    let int = |f: fn(&MatchedPoint) -> i32| -> Vec<i32> { rows.iter().map(|r| f(r.1)).collect() };
    let num = |f: fn(&MatchedPoint) -> Option<f64>| -> Vec<f64> {
        rows.iter().map(|r| f(r.1).unwrap_or(f64::NAN)).collect()
    };
    for (name, v) in [
        ("trace", rows.iter().map(|r| r.0).collect()),
        ("point", int(|m| m.point as i32)),
        ("stretch", int(|m| m.stretch as i32)),
    ] {
        out.set_item(name, i32_bytes(py, &v)?)?;
    }
    for (name, v) in [
        ("lon", num(|m| Some(m.lon))),
        ("lat", num(|m| Some(m.lat))),
        ("offset", num(|m| m.offset)),
        ("distance", num(|m| m.distance)),
        ("matched_lon", num(|m| m.matched_lon)),
        ("matched_lat", num(|m| m.matched_lat)),
    ] {
        out.set_item(name, f64_bytes(py, &v)?)?;
    }
    let matched: Vec<bool> = rows.iter().map(|r| r.1.matched).collect();
    out.set_item("matched", matched)?;
    let edge: Vec<Option<u32>> = rows.iter().map(|r| r.1.edge_id).collect();
    out.set_item("edge_id", edge)?;
    let way: Vec<Option<i64>> = rows.iter().map(|r| r.1.osm_id).collect();
    out.set_item("osm_id", way)
}

/// The traces of a `.gpx`, `.kml`, `.geojson` or `.json` file as a dict:
/// `ids` (a list) and `n_points` (int32 bytes), one per trace, the points of
/// all of them as `lon` and `lat` (float64 bytes), and `note`, the warning to
/// give if geometries are left out or None.
#[pyfunction]
pub(crate) fn read_traces(py: Python<'_>, path: PathBuf) -> PyResult<Bound<'_, PyDict>> {
    let (traces, note) = py
        .detach(|| read_traces_with_note(&path))
        .map_err(value_err)?;
    let out = PyDict::new(py);
    let ids: Vec<&str> = traces.iter().map(|t| t.id.as_str()).collect();
    out.set_item("ids", ids)?;
    let n_points: Vec<i32> = traces.iter().map(|t| t.points.len() as i32).collect();
    out.set_item("n_points", i32_bytes(py, &n_points)?)?;
    let column = |f: fn(&(f64, f64)) -> f64| -> Vec<f64> {
        let points = traces.iter().flat_map(|t| &t.points);
        points.map(f).collect()
    };
    out.set_item("lon", f64_bytes(py, &column(|p| p.1))?)?;
    out.set_item("lat", f64_bytes(py, &column(|p| p.0))?)?;
    out.set_item("note", note)?;
    Ok(out)
}

/// The ids of the traces that lines are, as those of a file have them: of
/// each feature its name (`None` for none) and how many lines it has.
#[pyfunction]
pub(crate) fn trace_ids(features: Vec<(Option<String>, usize)>) -> PyResult<Vec<String>> {
    let groups = features
        .into_iter()
        .map(|(name, n)| (name, vec![vec![(0.0, 0.0)]; n]))
        .collect();
    let traces = traces_with_ids(groups).map_err(value_err)?;
    Ok(traces.into_iter().map(|t| t.id).collect())
}
