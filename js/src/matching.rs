//! `matchTrace()` and `readTrace()`: the core's tables of the traces matched
//! to the streets as columns, one element per row, or the JSON text of each
//! trace in the format of OSRM's match answer.

use super::directions::{maneuver_columns, osrm_params};
use super::{err, f64_array, i32_array, points, route_err, strings, Network};
use js_sys::Array;
use peabiru_core::unstable::{traces_from_bytes_with_note, traces_with_ids};
use peabiru_core::{
    match_trace as match_trace_core, osrm_match, Maneuver, MatchParams, MatchedPoint,
    MatchedStretch, Trace,
};
use wasm_bindgen::prelude::*;

/// The traces with these ids, whose points follow each other in `lat` and
/// `lon`, `n_points` of each, by car. `output` is `route`, `points` or
/// `directions`. An array: first the ids of the traces that follow no
/// street, then `trace` (0-based) and the columns of that table in the order
/// of the command line, the whole numbers as Int32Array (-1 where missing),
/// the others as Float64Array (NaN where missing), and last the lines, `x`,
/// `y`, `n_points` per row (none with `drop_geometry`; the points have no
/// such columns). `matched` is 0 or 1. The directions have `trace`,
/// `stretch` and the columns of `driving_directions` from `step` on. With
/// `osrm_geometry` (the output has to be `directions`), after the first
/// element, instead, an array with the JSON text of every trace.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn match_trace(
    network: &Network,
    ids: Vec<String>,
    n_points: &[i32],
    lat: &[f64],
    lon: &[f64],
    radius: f64,
    gps_accuracy: f64,
    output: &str,
    drop_geometry: bool,
    scenario: JsValue,
    osrm_geometry: Option<String>,
    driving_side: &str,
) -> Result<JsValue, JsError> {
    let mut rest = points(lat, lon)?.into_iter();
    let traces: Vec<Trace> = ids
        .into_iter()
        .zip(n_points)
        .map(|(id, &n)| Trace::new(id, rest.by_ref().take(n.max(0) as usize).collect()))
        .collect();
    let mut p = MatchParams::default();
    p.radius = radius;
    p.gps_accuracy = gps_accuracy;
    p.directions = output == "directions";
    p.drop_geometry = drop_geometry;
    p.scenario = crate::scenario::scenario_of(&scenario)?;
    p.n_threads = 1;
    let res = match_trace_core(&network.net, &traces, &p).map_err(route_err)?;
    let lost: Vec<String> = res
        .iter()
        .filter(|t| !t.stretches.iter().any(|s| s.matched))
        .map(|t| t.id.clone())
        .collect();
    let mut columns = vec![strings(&lost)];
    if let Some(geometry) = osrm_geometry {
        let p = osrm_params(&geometry, driving_side)?;
        let texts: Vec<String> = res
            .iter()
            .map(|t| osrm_match(&network.net, t, &p))
            .collect::<Result<_, _>>()
            .map_err(route_err)?;
        columns.push(strings(&texts));
        return Ok(columns.into_iter().collect::<Array>().into());
    }
    match output {
        "route" => {
            let rows: Vec<(i32, &MatchedStretch)> = (0..)
                .zip(&res)
                .flat_map(|(i, t)| t.stretches.iter().map(move |s| (i, s)))
                .collect();
            columns.extend(stretch_columns(&rows));
        }
        "points" => {
            let rows: Vec<(i32, &MatchedPoint)> = (0..)
                .zip(&res)
                .flat_map(|(i, t)| t.points.iter().map(move |m| (i, m)))
                .collect();
            columns.extend(point_columns(&rows));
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
            columns.extend([i32_array(&trace), i32_array(&stretch)]);
            columns.extend(maneuver_columns(&network.net, &rows));
        }
        _ => return Err(err(format!("unknown output {output:?}"))),
    }
    Ok(columns.into_iter().collect::<Array>().into())
}

/// The columns of the output `route`.
fn stretch_columns(rows: &[(i32, &MatchedStretch)]) -> [JsValue; 11] {
    let int = |f: fn(&MatchedStretch) -> i32| -> JsValue {
        i32_array(&rows.iter().map(|r| f(r.1)).collect::<Vec<_>>())
    };
    let line = |k: usize| -> JsValue {
        let all = rows.iter().flat_map(|r| &r.1.geometry);
        f64_array(&all.map(|c| c[k]).collect::<Vec<_>>())
    };
    let edges: Vec<String> = rows.iter().map(|r| r.1.edge_id_list()).collect();
    [
        i32_array(&rows.iter().map(|r| r.0).collect::<Vec<_>>()),
        int(|s| s.stretch as i32),
        int(|s| i32::from(s.matched)),
        int(|s| s.first_point as i32),
        int(|s| s.last_point as i32),
        int(|s| s.distance),
        int(|s| s.duration.unwrap_or(-1)),
        strings(&edges),
        line(0),
        line(1),
        int(|s| s.geometry.len() as i32),
    ]
}

/// The columns of the output `points`; `osm_id` as numbers, which hold the
/// ids of OpenStreetMap exactly.
fn point_columns(rows: &[(i32, &MatchedPoint)]) -> [JsValue; 12] {
    let int = |f: fn(&MatchedPoint) -> i32| -> JsValue {
        i32_array(&rows.iter().map(|r| f(r.1)).collect::<Vec<_>>())
    };
    let num = |f: fn(&MatchedPoint) -> Option<f64>| -> JsValue {
        let values = rows.iter().map(|r| f(r.1).unwrap_or(f64::NAN));
        f64_array(&values.collect::<Vec<_>>())
    };
    [
        i32_array(&rows.iter().map(|r| r.0).collect::<Vec<_>>()),
        int(|m| m.point as i32),
        num(|m| Some(m.lon)),
        num(|m| Some(m.lat)),
        int(|m| i32::from(m.matched)),
        int(|m| m.stretch as i32),
        int(|m| m.edge_id.map_or(-1, |e| e as i32)),
        num(|m| m.osm_id.map(|w| w as f64)),
        num(|m| m.offset),
        num(|m| m.distance),
        num(|m| m.matched_lon),
        num(|m| m.matched_lat),
    ]
}

/// The traces of the bytes of a `.gpx`, `.kml`, `.geojson` or `.json` file
/// called `name`: an array of the ids and the numbers of points
/// (Int32Array), one per trace, the `lat` and `lon` of the points of all of
/// them (Float64Array) and the warning to give if geometries are left out,
/// or null.
#[wasm_bindgen]
pub fn read_traces(name: &str, bytes: &[u8]) -> Result<JsValue, JsError> {
    let (traces, note) = traces_from_bytes_with_note(name, bytes).map_err(route_err)?;
    let ids: Vec<String> = traces.iter().map(|t| t.id.clone()).collect();
    let n_points: Vec<i32> = traces.iter().map(|t| t.points.len() as i32).collect();
    let column = |f: fn(&(f64, f64)) -> f64| -> JsValue {
        let points = traces.iter().flat_map(|t| &t.points);
        f64_array(&points.map(f).collect::<Vec<_>>())
    };
    Ok([
        strings(&ids),
        i32_array(&n_points),
        column(|p| p.0),
        column(|p| p.1),
        note.map_or(JsValue::NULL, |n| n.into()),
    ]
    .into_iter()
    .collect::<Array>()
    .into())
}

/// The ids of the traces that lines are, as those of a file have them: of
/// each feature its name (blank for none) and how many lines it has.
#[wasm_bindgen]
pub fn trace_ids(names: Vec<String>, n_lines: &[i32]) -> Result<Vec<String>, JsError> {
    let groups = names
        .into_iter()
        .zip(n_lines)
        .map(|(name, &n)| (Some(name), vec![vec![(0.0, 0.0)]; n.max(0) as usize]))
        .collect();
    let traces = traces_with_ids(groups).map_err(route_err)?;
    Ok(traces.into_iter().map(|t| t.id).collect())
}
