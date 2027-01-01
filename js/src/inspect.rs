//! Bindings of the network functions (`findSnap()`,
//! `streetNetworkBbox()`, `streetNetworkToSf()`, `streetEdges()`,
//! `transitNetworkToSf()`, `checkTransitAvailability()`,
//! `getGtfsErrors()`): as in the rest of the module, `js/lib/index.js`
//! checks the arguments and builds the results; these hand back columns.

use super::{err, f64_array, i32_array, points, route_err, street_mode, Network};
use js_sys::{Array, Uint8Array};
use peabiru_core::{
    find_snap as find_snap_core, gtfs_errors as gtfs_errors_core,
    street_edge_attributes as street_edge_attributes_core, street_vertices as street_vertices_core,
    transit_patterns as transit_patterns_core, transit_routes as transit_routes_core,
    transit_service_dates as transit_service_dates_core, transit_stops as transit_stops_core,
    transit_supply as transit_supply_core, transit_vehicles as transit_vehicles_core, SupplyBy,
    SupplyParams, VehiclesParams,
};
use wasm_bindgen::prelude::*;

fn bools(v: &[bool]) -> JsValue {
    let b: Vec<u8> = v.iter().map(|&x| u8::from(x)).collect();
    Uint8Array::from(&b[..]).into()
}

/// Strings, `null` where missing.
pub(crate) fn opt_strings<S: AsRef<str>>(v: &[Option<S>]) -> JsValue {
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

/// The columns of `streetEdges()` for the edges `edge_ids`, one row each:
/// `[edge_id (Int32Array), osm_id (Float64Array), name, ref, destination,
/// destination_ref, junction_ref, highway (arrays, null where missing),
/// class (array), roundabout, ramp (Uint8Array), length_m
/// (Float64Array)]`, and on a network with road features `[..., surface
/// (array, null where missing), toll, ferry, unpaved (Uint8Array)]`. An error
/// for an id that is not an edge of the network.
#[wasm_bindgen]
pub fn street_edge_attributes(network: &Network, edge_ids: &[u32]) -> Result<Array, JsError> {
    let t = street_edge_attributes_core(&network.net, edge_ids).map_err(route_err)?;
    let ids: Vec<i32> = t.edge_id.iter().map(|&i| i as i32).collect();
    let osm: Vec<f64> = t.osm_id.iter().map(|&i| i as f64).collect();
    let surface = t.surface.iter().map(|s| opt_strings(s));
    let marks = [&t.toll, &t.ferry, &t.unpaved];
    let road = surface.chain(marks.into_iter().flatten().map(|m| bools(m)));
    Ok([
        i32_array(&ids),
        f64_array(&osm),
        opt_strings(&t.name),
        opt_strings(&t.r#ref),
        opt_strings(&t.destination),
        opt_strings(&t.destination_ref),
        opt_strings(&t.junction_ref),
        opt_strings(&t.highway),
        str_array(&t.class),
        bools(&t.roundabout),
        bools(&t.ramp),
        f64_array(&t.length_m),
    ]
    .into_iter()
    .chain(road)
    .collect())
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
/// order of its table: `[patterns, pattern_stops, trips, stop_times,
/// frequencies]` (`stop_times` null unless asked). Integers as Int32Array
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
    let f = &t.frequencies;
    let frequencies: Array = [
        str_array(&f.trip_id),
        int(&f.pattern),
        i32_array(&f.start),
        i32_array(&f.end),
        i32_array(&f.headway),
        bools(&f.exact_times),
    ]
    .into_iter()
    .collect();
    Ok([
        patterns.into(),
        stops.into(),
        trips.into(),
        times,
        frequencies.into(),
    ]
    .into_iter()
    .collect())
}

fn u32_array(v: &[u32]) -> JsValue {
    i32_array(&v.iter().map(|&i| i as i32).collect::<Vec<_>>())
}

/// Numbers as a Float64Array, NaN where missing.
fn nan_array<T: Copy + Into<f64>>(v: &[Option<T>]) -> JsValue {
    f64_array(
        &v.iter()
            .map(|x| x.map_or(f64::NAN, Into::into))
            .collect::<Vec<_>>(),
    )
}

/// The table of `transitSupply()` as an array of columns in the order of
/// the table, `pattern` and `direction_id` null when the rows are not by
/// them: whole numbers as Int32Array, the numbers that can be missing as
/// Float64Array (NaN where missing; `direction_id` too), `cycle_assumed`
/// as Int32Array (1, 0, or -1 where missing), text as arrays (null where
/// missing). `by` is `"route_direction"`, `"route"` or `"pattern"`; the
/// bands are seconds after midnight. After the columns, the text of the
/// note when routes of the result have trips without `direction_id`
/// (`TransitSupply::direction_note` of the core), null otherwise.
#[wasm_bindgen]
pub fn transit_supply(
    network: &Network,
    date: u32,
    band_start: &[i32],
    band_end: &[i32],
    by: &str,
    layover: i32,
) -> Result<Array, JsError> {
    let mut p = SupplyParams::default();
    p.time_bands = band_start
        .iter()
        .copied()
        .zip(band_end.iter().copied())
        .collect();
    p.by = match by {
        "route_direction" => SupplyBy::RouteDirection,
        "route" => SupplyBy::Route,
        "pattern" => SupplyBy::Pattern,
        other => return Err(err(format!("unknown grouping '{other}'"))),
    };
    p.layover = layover;
    let s = transit_supply_core(&network.net, date, &p).map_err(route_err)?;
    let assumed: Vec<i32> = s
        .cycle_assumed
        .iter()
        .map(|a| a.map_or(-1, i32::from))
        .collect();
    Ok([
        s.pattern.as_deref().map_or(JsValue::NULL, u32_array),
        str_array(&s.route_id),
        opt_strings(&s.route_short_name),
        str_array(&s.mode),
        s.direction_id
            .as_deref()
            .map_or(JsValue::NULL, nan_array::<u8>),
        u32_array(&s.band),
        i32_array(&s.band_start),
        i32_array(&s.band_end),
        u32_array(&s.trips),
        i32_array(&s.first_departure),
        i32_array(&s.last_departure),
        nan_array(&s.headway_mean),
        nan_array(&s.headway_max),
        f64_array(&s.running_time_median),
        f64_array(&s.running_time_p10),
        f64_array(&s.running_time_p90),
        nan_array(&s.distance),
        nan_array(&s.speed_kmh),
        f64_array(&s.vehicle_hours),
        nan_array(&s.vehicle_km),
        nan_array(&s.cycle_time),
        nan_array(&s.vehicles),
        i32_array(&assumed),
        s.direction_note()
            .map_or(JsValue::NULL, |note| JsValue::from_str(&note)),
    ]
    .into_iter()
    .collect())
}

/// The tables of `transitVehicles()`, each an array of columns in the
/// order of its table: `[blocks, in_service, summary]`, encoded as those
/// of `transit_supply`.
#[wasm_bindgen]
pub fn transit_vehicles(
    network: &Network,
    date: u32,
    layover: i32,
    resolution: i32,
    terminal_radius: f64,
) -> Result<Array, JsError> {
    let mut p = VehiclesParams::default();
    p.layover = layover;
    p.resolution = resolution;
    p.terminal_radius = terminal_radius;
    let v = transit_vehicles_core(&network.net, date, &p).map_err(route_err)?;
    let (b, t, s) = (&v.blocks, &v.in_service, &v.summary);
    let blocks: Array = [
        u32_array(&b.vehicle),
        str_array(&b.route_id),
        opt_strings(&b.block_id),
        str_array(&b.trip_id),
        u32_array(&b.pattern),
        i32_array(&b.departure),
        i32_array(&b.arrival),
        str_array(&b.from_stop_id),
        str_array(&b.to_stop_id),
        u32_array(&b.order),
    ]
    .into_iter()
    .collect();
    let in_service: Array = [
        opt_strings(&t.route_id),
        i32_array(&t.time),
        u32_array(&t.vehicles),
    ]
    .into_iter()
    .collect();
    let summary: Array = [
        opt_strings(&s.route_id),
        u32_array(&s.trips),
        u32_array(&s.vehicles),
        u32_array(&s.peak_vehicles),
        nan_array(&s.peak_time),
        f64_array(&s.vehicle_hours),
        f64_array(&s.layover_hours),
    ]
    .into_iter()
    .collect();
    Ok([blocks, in_service, summary].into_iter().collect())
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
