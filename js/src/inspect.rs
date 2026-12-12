//! Bindings of the network functions (`findSnap()`,
//! `streetNetworkBbox()`, `streetNetworkToSf()`,
//! `transitNetworkToSf()`, `checkTransitAvailability()`,
//! `getGtfsErrors()`): as in the rest of the module, `js/lib/index.js`
//! checks the arguments and builds the results; these hand back columns.

use super::{err, f64_array, i32_array, points, route_err, street_mode, Network};
use js_sys::{Array, Uint8Array};
use peabiru_core::{
    find_snap as find_snap_core, gtfs_errors as gtfs_errors_core,
    street_vertices as street_vertices_core, transit_patterns as transit_patterns_core,
    transit_routes as transit_routes_core, transit_service_dates as transit_service_dates_core,
    transit_stops as transit_stops_core,
};
use wasm_bindgen::prelude::*;

fn bools(v: &[bool]) -> JsValue {
    let b: Vec<u8> = v.iter().map(|&x| u8::from(x)).collect();
    Uint8Array::from(&b[..]).into()
}

/// Strings, `null` where missing.
fn opt_strings<S: AsRef<str>>(v: &[Option<S>]) -> JsValue {
    v.iter()
        .map(|s| {
            s.as_ref()
                .map_or(JsValue::NULL, |s| JsValue::from_str(s.as_ref()))
        })
        .collect::<Array>()
        .into()
}

fn str_array<S: AsRef<str>>(v: &[S]) -> JsValue {
    v.iter()
        .map(|s| JsValue::from_str(s.as_ref()))
        .collect::<Array>()
        .into()
}

/// Snaps of `findSnap()`: `[snap_lat, snap_lon, distance]`
/// (Float64Array, NaN where not found) and `found` (Uint8Array, 0/1).
#[wasm_bindgen]
pub fn find_snap(
    network: &Network,
    lat: &[f64],
    lon: &[f64],
    radius: f64,
    mode: &str,
) -> Result<Array, JsError> {
    let snaps = find_snap_core(&network.net, &points(lat, lon)?, radius, street_mode(mode)?)
        .map_err(route_err)?;
    let col = |f: fn(&peabiru_core::Snap) -> f64| -> JsValue {
        f64_array(
            &snaps
                .iter()
                .map(|s| s.as_ref().map_or(f64::NAN, f))
                .collect::<Vec<_>>(),
        )
    };
    let found: Vec<bool> = snaps.iter().map(Option::is_some).collect();
    Ok([
        col(|s| s.lat),
        col(|s| s.lon),
        col(|s| s.distance_m),
        bools(&found),
    ]
    .into_iter()
    .collect())
}

/// `[xmin, ymin, xmax, ymax]` of the street network (R5's envelope).
#[wasm_bindgen]
pub fn street_bbox(network: &Network) -> Vec<f64> {
    network.net.street().bbox().to_vec()
}

/// The vertices of `streetNetworkToSf()`: `[index (Int32Array),
/// lat, lon (Float64Array), park_and_ride, bike_sharing (Uint8Array)]`.
#[wasm_bindgen]
pub fn street_vertices(network: &Network) -> Array {
    let v = street_vertices_core(&network.net);
    let index: Vec<i32> = v.index.iter().map(|&i| i as i32).collect();
    [
        i32_array(&index),
        f64_array(&v.lat),
        f64_array(&v.lon),
        bools(&v.park_and_ride),
        bools(&v.bike_sharing),
    ]
    .into_iter()
    .collect()
}

/// The stops of `transitNetworkToSf()`: `[stop_index
/// (Int32Array), stop_id, stop_name (arrays, null where blank), lat, lon
/// (Float64Array, NaN for stops not linked to the streets),
/// linked_to_street (Uint8Array)]`.
#[wasm_bindgen]
pub fn transit_stops(network: &Network) -> Array {
    let s = match network.net.transit() {
        Some(_) => transit_stops_core(&network.net),
        None => Default::default(),
    };
    let index: Vec<i32> = s.stop_index.iter().map(|&i| i as i32).collect();
    let nan = |v: &[Option<f64>]| -> Vec<f64> { v.iter().map(|x| x.unwrap_or(f64::NAN)).collect() };
    [
        i32_array(&index),
        str_array(&s.stop_id),
        opt_strings(&s.stop_name),
        f64_array(&nan(&s.lat)),
        f64_array(&nan(&s.lon)),
        bools(&s.linked_to_street),
    ]
    .into_iter()
    .collect()
}

/// The tables of `transitPatterns()`, each an array of columns in the
/// order of its table: `[patterns, pattern_stops, trips, stop_times]`
/// (`stop_times` null unless asked). Integers as Int32Array
/// (`direction_id` -1 where missing), `shape_dist` as Float64Array (NaN
/// where missing), flags as Uint8Array, text as arrays (`shape_id` null
/// where missing).
#[wasm_bindgen]
pub fn transit_patterns(network: &Network, stop_times: bool) -> Result<Array, JsError> {
    let t = transit_patterns_core(&network.net, stop_times).map_err(route_err)?;
    let int = |v: &[u32]| i32_array(&v.iter().map(|&i| i as i32).collect::<Vec<_>>());
    let dir = |v: &[Option<u8>]| {
        i32_array(
            &v.iter()
                .map(|d| d.map_or(-1, i32::from))
                .collect::<Vec<_>>(),
        )
    };
    let (p, s, r) = (&t.patterns, &t.pattern_stops, &t.trips);
    let patterns: Array = [
        int(&p.pattern),
        str_array(&p.route_id),
        dir(&p.direction_id),
        str_array(&p.mode),
        int(&p.n_stops),
        int(&p.n_trips),
        opt_strings(&p.shape_id),
    ]
    .into_iter()
    .collect();
    let dist: Vec<f64> = s.shape_dist.iter().map(|d| d.unwrap_or(f64::NAN)).collect();
    let stops: Array = [
        int(&s.pattern),
        int(&s.stop_sequence),
        str_array(&s.stop_id),
        bools(&s.pickup),
        bools(&s.dropoff),
        f64_array(&dist),
    ]
    .into_iter()
    .collect();
    let trips: Array = [
        str_array(&r.trip_id),
        int(&r.pattern),
        str_array(&r.service_id),
        dir(&r.direction_id),
        i32_array(&r.first_departure),
        i32_array(&r.last_arrival),
        bools(&r.frequency),
    ]
    .into_iter()
    .collect();
    let times: JsValue = match &t.stop_times {
        Some(st) => [
            str_array(&st.trip_id),
            int(&st.pattern),
            int(&st.stop_sequence),
            i32_array(&st.arrival),
            i32_array(&st.departure),
        ]
        .into_iter()
        .collect::<Array>()
        .into(),
        None => JsValue::NULL,
    };
    Ok([patterns.into(), stops.into(), trips.into(), times]
        .into_iter()
        .collect())
}

/// The routes of `transitNetworkToSf()`: `[agency_id,
/// agency_name, route_id, long_name, short_name, mode]` (arrays, null where
/// blank) and the line of each row as `n_points` (Int32Array) and flat `x`,
/// `y` (Float64Array).
#[wasm_bindgen]
pub fn transit_routes(network: &Network) -> Result<Array, JsError> {
    let r = match network.net.transit() {
        Some(_) => transit_routes_core(&network.net).map_err(route_err)?,
        None => Default::default(),
    };
    let (mut n_points, mut x, mut y) = (Vec::with_capacity(r.len()), Vec::new(), Vec::new());
    for i in 0..r.len() {
        let g = r.geometry(i);
        n_points.push(g.len() as i32);
        for &[px, py] in g {
            x.push(px);
            y.push(py);
        }
    }
    let route_id: Vec<Option<&str>> = r.route_id.iter().map(|s| Some(s.as_str())).collect();
    Ok([
        opt_strings(&r.agency_id),
        opt_strings(&r.agency_name),
        opt_strings(&route_id),
        opt_strings(&r.long_name),
        opt_strings(&r.short_name),
        str_array(&r.mode),
        i32_array(&n_points),
        f64_array(&x),
        f64_array(&y),
    ]
    .into_iter()
    .collect())
}

/// The operating dates of the network's services (`yyyymmdd`, ascending),
/// as `checkTransitAvailability()` discovers them.
#[wasm_bindgen]
pub fn transit_service_dates(network: &Network) -> Result<Vec<u32>, JsError> {
    match network.net.transit() {
        Some(_) => transit_service_dates_core(&network.net).map_err(route_err),
        None => Ok(Vec::new()),
    }
}

/// The errors gtfs-lib reports for one feed (its name and the bytes of
/// its `.zip`), as the columns of `getGtfsErrors()`: `[file, line
/// (Int32Array), type, field, id, priority]` (arrays, null where missing).
#[wasm_bindgen]
pub fn gtfs_errors(name: &str, zip: &[u8]) -> Result<Array, JsError> {
    let rows = gtfs_errors_core(name, zip).map_err(err)?;
    let line: Vec<i32> = rows.iter().map(|e| e.line()).collect();
    Ok([
        opt_strings(&rows.iter().map(|e| e.file()).collect::<Vec<_>>()),
        i32_array(&line),
        str_array(&rows.iter().map(|e| e.error_type()).collect::<Vec<_>>()),
        opt_strings(&rows.iter().map(|e| e.field()).collect::<Vec<_>>()),
        opt_strings(&rows.iter().map(|e| e.id()).collect::<Vec<_>>()),
        str_array(
            &rows
                .iter()
                .map(|e| e.priority().as_str())
                .collect::<Vec<_>>(),
        ),
    ]
    .into_iter()
    .collect())
}
