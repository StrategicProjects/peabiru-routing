//! Bindings of the network inspection functions (`find_snap()`,
//! `street_network_bbox()`, `street_network_to_sf()`, `street_edges()`,
//! `transit_network_to_sf()`, `check_transit_availability()`,
//! `get_gtfs_errors()`): as in the rest of the extension, the Python code
//! checks the arguments and builds the tables; these hand back columns.

use super::{f64_bytes, i32_bytes, points, runtime_err, street_mode, value_err, Network};
use peabiru_core::{
    find_snap as find_snap_core, gtfs_errors as gtfs_errors_core, gtfs_files_in_dir,
    street_edge_attributes as street_edge_attributes_core, street_vertices as street_vertices_core,
    transit_patterns as transit_patterns_core, transit_routes as transit_routes_core,
    transit_service_dates as transit_service_dates_core, transit_stops as transit_stops_core,
    transit_supply as transit_supply_core, transit_vehicles as transit_vehicles_core, SupplyBy,
    SupplyParams, VehiclesParams,
};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};

fn bool_bytes<'py>(py: Python<'py>, v: &[bool]) -> Bound<'py, PyBytes> {
    let b: Vec<u8> = v.iter().map(|&x| u8::from(x)).collect();
    PyBytes::new(py, &b)
}

/// Snaps of `find_snap()` as `snap_lat`, `snap_lon`, `distance`
/// (f64, NaN where not found) and `found` (bool bytes).
#[pyfunction]
fn find_snap<'py>(
    py: Python<'py>,
    network: &Network,
    lat: &[u8],
    lon: &[u8],
    radius: f64,
    mode: &str,
) -> PyResult<Bound<'py, PyDict>> {
    let pts = points(lat, lon)?;
    let mode = street_mode(mode)?;
    let snaps = py
        .detach(|| find_snap_core(&network.net, &pts, radius, mode))
        .map_err(value_err)?;
    let col = |f: fn(&peabiru_core::Snap) -> f64| -> Vec<f64> {
        snaps
            .iter()
            .map(|s| s.as_ref().map_or(f64::NAN, f))
            .collect()
    };
    let d = PyDict::new(py);
    d.set_item("snap_lat", f64_bytes(py, &col(|s| s.lat))?)?;
    d.set_item("snap_lon", f64_bytes(py, &col(|s| s.lon))?)?;
    d.set_item("distance", f64_bytes(py, &col(|s| s.distance_m))?)?;
    let found: Vec<bool> = snaps.iter().map(Option::is_some).collect();
    d.set_item("found", bool_bytes(py, &found))?;
    Ok(d)
}

/// For the comparison with r5r in the repository's tools (bench/compare),
/// not for users: per point, where it meets the streets by bicycle and how
/// a bicycle travels the two parts of that edge with these settings, as
/// lists (`None` where the point cannot be linked). See
/// `peabiru_core::unstable::bicycle_ends`.
#[pyfunction]
#[pyo3(signature = (network, lat, lon, walk_speed, bike_speed, max_lts, scenario = None))]
#[allow(clippy::too_many_arguments)]
fn bicycle_ends<'py>(
    py: Python<'py>,
    network: &Network,
    lat: &[u8],
    lon: &[u8],
    walk_speed: f64,
    bike_speed: f64,
    max_lts: i32,
    scenario: Option<Bound<'py, PyDict>>,
) -> PyResult<Bound<'py, PyDict>> {
    let pts = points(lat, lon)?;
    let s = super::scenario::scenario_of(scenario.as_ref())?;
    let ends = py
        .detach(|| {
            peabiru_core::unstable::bicycle_ends(
                &network.net,
                &pts,
                walk_speed,
                bike_speed,
                max_lts,
                &s,
            )
        })
        .map_err(value_err)?;
    let int = |f: fn(&peabiru_core::unstable::BicycleEnd) -> i64| -> Vec<Option<i64>> {
        ends.iter().map(|e| e.as_ref().map(f)).collect()
    };
    let chr = |f: fn(&peabiru_core::unstable::BicycleEnd) -> char| -> Vec<Option<String>> {
        ends.iter()
            .map(|e| e.as_ref().map(|e| f(e).to_string()))
            .collect()
    };
    let d = PyDict::new(py);
    d.set_item("pair", int(|e| i64::from(e.pair)))?;
    d.set_item("distance0_mm", int(|e| i64::from(e.distance0_mm)))?;
    d.set_item("distance1_mm", int(|e| i64::from(e.distance1_mm)))?;
    d.set_item("off_street_mm", int(|e| i64::from(e.off_street_mm)))?;
    d.set_item("forward", chr(|e| e.forward))?;
    d.set_item("backward", chr(|e| e.backward))?;
    d.set_item("origin_extra_s", int(|e| i64::from(e.origin_extra_s)))?;
    d.set_item(
        "destination_extra_s",
        int(|e| i64::from(e.destination_extra_s)),
    )?;
    Ok(d)
}

/// `[xmin, ymin, xmax, ymax]` of the street network (R5's envelope).
#[pyfunction]
fn street_bbox(network: &Network) -> [f64; 4] {
    network.net.street().bbox()
}

/// The vertices of `street_network_to_sf()`, as columns.
#[pyfunction]
fn street_vertices<'py>(py: Python<'py>, network: &Network) -> PyResult<Bound<'py, PyDict>> {
    let v = street_vertices_core(&network.net);
    let index: Vec<i32> = v.index.iter().map(|&i| i as i32).collect();
    let d = PyDict::new(py);
    d.set_item("index", i32_bytes(py, &index)?)?;
    d.set_item("lat", f64_bytes(py, &v.lat)?)?;
    d.set_item("lon", f64_bytes(py, &v.lon)?)?;
    d.set_item("park_and_ride", bool_bytes(py, &v.park_and_ride))?;
    d.set_item("bike_sharing", bool_bytes(py, &v.bike_sharing))?;
    Ok(d)
}

/// The columns of `street_edges()` for the edges `edge_ids`, one row each:
/// `edge_id` (i32), `osm_id` (i64), `length_m` (f64), `roundabout` and
/// `ramp` (bool bytes), and the texts as lists (`None` where missing); on a
/// network with road features also `surface` (a text), `toll`, `ferry` and
/// `unpaved` (bool bytes). An error for an id that is not an edge of the
/// network.
#[pyfunction]
fn street_edge_attributes<'py>(
    py: Python<'py>,
    network: &Network,
    edge_ids: Vec<u32>,
) -> PyResult<Bound<'py, PyDict>> {
    let t = py
        .detach(|| street_edge_attributes_core(&network.net, &edge_ids))
        .map_err(value_err)?;
    let ids: Vec<i32> = t.edge_id.iter().map(|&i| i as i32).collect();
    let osm: Vec<u8> = t.osm_id.iter().flat_map(|i| i.to_ne_bytes()).collect();
    let d = PyDict::new(py);
    d.set_item("edge_id", i32_bytes(py, &ids)?)?;
    d.set_item("osm_id", PyBytes::new(py, &osm))?;
    d.set_item("name", t.name)?;
    d.set_item("ref", t.r#ref)?;
    d.set_item("destination", t.destination)?;
    d.set_item("destination_ref", t.destination_ref)?;
    d.set_item("junction_ref", t.junction_ref)?;
    d.set_item("highway", t.highway)?;
    d.set_item("class", t.class)?;
    d.set_item("roundabout", bool_bytes(py, &t.roundabout))?;
    d.set_item("ramp", bool_bytes(py, &t.ramp))?;
    d.set_item("length_m", f64_bytes(py, &t.length_m)?)?;
    if let Some(surface) = t.surface {
        d.set_item("surface", surface)?;
    }
    for (name, marks) in [("toll", t.toll), ("ferry", t.ferry), ("unpaved", t.unpaved)] {
        if let Some(marks) = marks {
            d.set_item(name, bool_bytes(py, &marks))?;
        }
    }
    Ok(d)
}

/// The stops of `transit_network_to_sf()`, as columns (NaN
/// coordinates for stops not linked to the streets).
#[pyfunction]
fn transit_stops<'py>(py: Python<'py>, network: &Network) -> PyResult<Bound<'py, PyDict>> {
    let s = match network.net.transit() {
        Some(_) => transit_stops_core(&network.net),
        None => Default::default(),
    };
    let index: Vec<i32> = s.stop_index.iter().map(|&i| i as i32).collect();
    let nan = |v: &[Option<f64>]| -> Vec<f64> { v.iter().map(|x| x.unwrap_or(f64::NAN)).collect() };
    let d = PyDict::new(py);
    d.set_item("stop_index", i32_bytes(py, &index)?)?;
    d.set_item("stop_id", s.stop_id)?;
    d.set_item("stop_name", s.stop_name)?;
    d.set_item("lat", f64_bytes(py, &nan(&s.lat))?)?;
    d.set_item("lon", f64_bytes(py, &nan(&s.lon))?)?;
    d.set_item("linked_to_street", bool_bytes(py, &s.linked_to_street))?;
    Ok(d)
}

/// The routes of `transit_network_to_sf()`, as columns, with the
/// line of each row as `n_points` (int32) and flat `x`, `y` (f64).
#[pyfunction]
fn transit_routes<'py>(py: Python<'py>, network: &Network) -> PyResult<Bound<'py, PyDict>> {
    let r = match network.net.transit() {
        Some(_) => transit_routes_core(&network.net).map_err(value_err)?,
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
    let d = PyDict::new(py);
    d.set_item("agency_id", r.agency_id.clone())?;
    d.set_item("agency_name", r.agency_name.clone())?;
    d.set_item("route_id", r.route_id.clone())?;
    d.set_item("long_name", r.long_name.clone())?;
    d.set_item("short_name", r.short_name.clone())?;
    d.set_item("mode", r.mode.clone())?;
    d.set_item("n_points", i32_bytes(py, &n_points)?)?;
    d.set_item("x", f64_bytes(py, &x)?)?;
    d.set_item("y", f64_bytes(py, &y)?)?;
    Ok(d)
}

/// The tables of `transit_patterns()` as dicts of columns: integers as
/// int32 bytes, `shape_dist` as float64 bytes (NaN where missing), flags
/// as bool bytes, and lists for text and `direction_id` (`None` where
/// missing). `stop_times` only when asked.
#[pyfunction]
fn transit_patterns<'py>(
    py: Python<'py>,
    network: &Network,
    stop_times: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let t = py
        .detach(|| transit_patterns_core(&network.net, stop_times))
        .map_err(|e| value_err(e.to_string()))?;
    let int = |v: &[u32]| -> PyResult<Bound<'py, PyBytes>> {
        i32_bytes(py, &v.iter().map(|&i| i as i32).collect::<Vec<_>>())
    };
    let (p, s, r) = (&t.patterns, &t.pattern_stops, &t.trips);
    let patterns = PyDict::new(py);
    patterns.set_item("pattern", int(&p.pattern)?)?;
    patterns.set_item("route_id", p.route_id.clone())?;
    patterns.set_item("direction_id", p.direction_id.clone())?;
    patterns.set_item("mode", p.mode.clone())?;
    patterns.set_item("n_stops", int(&p.n_stops)?)?;
    patterns.set_item("n_trips", int(&p.n_trips)?)?;
    patterns.set_item("shape_id", p.shape_id.clone())?;
    let stops = PyDict::new(py);
    let dist: Vec<f64> = s.shape_dist.iter().map(|d| d.unwrap_or(f64::NAN)).collect();
    stops.set_item("pattern", int(&s.pattern)?)?;
    stops.set_item("stop_sequence", int(&s.stop_sequence)?)?;
    stops.set_item("stop_id", s.stop_id.clone())?;
    stops.set_item("pickup", bool_bytes(py, &s.pickup))?;
    stops.set_item("dropoff", bool_bytes(py, &s.dropoff))?;
    stops.set_item("shape_dist", f64_bytes(py, &dist)?)?;
    let trips = PyDict::new(py);
    trips.set_item("trip_id", r.trip_id.clone())?;
    trips.set_item("pattern", int(&r.pattern)?)?;
    trips.set_item("service_id", r.service_id.clone())?;
    trips.set_item("direction_id", r.direction_id.clone())?;
    trips.set_item("first_departure", i32_bytes(py, &r.first_departure)?)?;
    trips.set_item("last_arrival", i32_bytes(py, &r.last_arrival)?)?;
    trips.set_item("frequency", bool_bytes(py, &r.frequency))?;
    let out = PyDict::new(py);
    out.set_item("patterns", patterns)?;
    out.set_item("pattern_stops", stops)?;
    out.set_item("trips", trips)?;
    let f = &t.frequencies;
    let frequencies = PyDict::new(py);
    frequencies.set_item("trip_id", f.trip_id.clone())?;
    frequencies.set_item("pattern", int(&f.pattern)?)?;
    frequencies.set_item("start", i32_bytes(py, &f.start)?)?;
    frequencies.set_item("end", i32_bytes(py, &f.end)?)?;
    frequencies.set_item("headway", i32_bytes(py, &f.headway)?)?;
    frequencies.set_item("exact_times", bool_bytes(py, &f.exact_times))?;
    out.set_item("frequencies", frequencies)?;
    if let Some(st) = &t.stop_times {
        let times = PyDict::new(py);
        times.set_item("trip_id", st.trip_id.clone())?;
        times.set_item("pattern", int(&st.pattern)?)?;
        times.set_item("stop_sequence", int(&st.stop_sequence)?)?;
        times.set_item("arrival", i32_bytes(py, &st.arrival)?)?;
        times.set_item("departure", i32_bytes(py, &st.departure)?)?;
        out.set_item("stop_times", times)?;
    }
    Ok(out)
}

fn u32_bytes<'py>(py: Python<'py>, v: &[u32]) -> PyResult<Bound<'py, PyBytes>> {
    i32_bytes(py, &v.iter().map(|&i| i as i32).collect::<Vec<_>>())
}

fn nan_bytes<'py>(py: Python<'py>, v: &[Option<f64>]) -> PyResult<Bound<'py, PyBytes>> {
    f64_bytes(
        py,
        &v.iter().map(|x| x.unwrap_or(f64::NAN)).collect::<Vec<_>>(),
    )
}

/// The table of `transit_supply()` as a dict of columns: whole numbers as
/// int32 bytes, the others as float64 bytes (NaN where missing), and
/// lists for text and for the whole numbers and flags that can be missing
/// (`None`). `pattern` and `direction_id` only when the rows are by them.
/// `by` is `"route_direction"`, `"route"` or `"pattern"`; the bands are
/// seconds after midnight. `direction_note`: the text of the
/// `SupplyDirectionWarning` when routes of the result have trips without
/// `direction_id`, `None` otherwise.
#[pyfunction]
fn transit_supply<'py>(
    py: Python<'py>,
    network: &Network,
    date: u32,
    bands: Vec<(i32, i32)>,
    by: &str,
    layover: i32,
) -> PyResult<Bound<'py, PyDict>> {
    let mut p = SupplyParams::default();
    p.time_bands = bands;
    p.by = match by {
        "route_direction" => SupplyBy::RouteDirection,
        "route" => SupplyBy::Route,
        "pattern" => SupplyBy::Pattern,
        other => return Err(value_err(format!("unknown grouping '{other}'"))),
    };
    p.layover = layover;
    let s = py
        .detach(|| transit_supply_core(&network.net, date, &p))
        .map_err(|e| value_err(e.to_string()))?;
    let out = PyDict::new(py);
    if let Some(v) = &s.pattern {
        out.set_item("pattern", u32_bytes(py, v)?)?;
    }
    out.set_item("route_id", s.route_id.clone())?;
    out.set_item("route_short_name", s.route_short_name.clone())?;
    out.set_item("mode", s.mode.clone())?;
    if let Some(v) = &s.direction_id {
        out.set_item("direction_id", v.clone())?;
    }
    out.set_item("band", u32_bytes(py, &s.band)?)?;
    out.set_item("band_start", i32_bytes(py, &s.band_start)?)?;
    out.set_item("band_end", i32_bytes(py, &s.band_end)?)?;
    out.set_item("trips", u32_bytes(py, &s.trips)?)?;
    out.set_item("first_departure", i32_bytes(py, &s.first_departure)?)?;
    out.set_item("last_departure", i32_bytes(py, &s.last_departure)?)?;
    out.set_item("headway_mean", nan_bytes(py, &s.headway_mean)?)?;
    out.set_item("headway_max", s.headway_max.clone())?;
    out.set_item(
        "running_time_median",
        f64_bytes(py, &s.running_time_median)?,
    )?;
    out.set_item("running_time_p10", f64_bytes(py, &s.running_time_p10)?)?;
    out.set_item("running_time_p90", f64_bytes(py, &s.running_time_p90)?)?;
    out.set_item("distance", nan_bytes(py, &s.distance)?)?;
    out.set_item("speed_kmh", nan_bytes(py, &s.speed_kmh)?)?;
    out.set_item("vehicle_hours", f64_bytes(py, &s.vehicle_hours)?)?;
    out.set_item("vehicle_km", nan_bytes(py, &s.vehicle_km)?)?;
    out.set_item("cycle_time", nan_bytes(py, &s.cycle_time)?)?;
    out.set_item("vehicles", s.vehicles.clone())?;
    out.set_item("cycle_assumed", s.cycle_assumed.clone())?;
    out.set_item("direction_note", s.direction_note())?;
    Ok(out)
}

/// The tables of `transit_vehicles()` as dicts of columns, encoded as
/// those of `transit_supply()`.
#[pyfunction]
fn transit_vehicles<'py>(
    py: Python<'py>,
    network: &Network,
    date: u32,
    layover: i32,
    resolution: i32,
    terminal_radius: f64,
) -> PyResult<Bound<'py, PyDict>> {
    let mut p = VehiclesParams::default();
    p.layover = layover;
    p.resolution = resolution;
    p.terminal_radius = terminal_radius;
    let v = py
        .detach(|| transit_vehicles_core(&network.net, date, &p))
        .map_err(|e| value_err(e.to_string()))?;
    let (b, t, s) = (&v.blocks, &v.in_service, &v.summary);
    let blocks = PyDict::new(py);
    blocks.set_item("vehicle", u32_bytes(py, &b.vehicle)?)?;
    blocks.set_item("route_id", b.route_id.clone())?;
    blocks.set_item("block_id", b.block_id.clone())?;
    blocks.set_item("trip_id", b.trip_id.clone())?;
    blocks.set_item("pattern", u32_bytes(py, &b.pattern)?)?;
    blocks.set_item("departure", i32_bytes(py, &b.departure)?)?;
    blocks.set_item("arrival", i32_bytes(py, &b.arrival)?)?;
    blocks.set_item("from_stop_id", b.from_stop_id.clone())?;
    blocks.set_item("to_stop_id", b.to_stop_id.clone())?;
    blocks.set_item("order", u32_bytes(py, &b.order)?)?;
    let in_service = PyDict::new(py);
    in_service.set_item("route_id", t.route_id.clone())?;
    in_service.set_item("time", i32_bytes(py, &t.time)?)?;
    in_service.set_item("vehicles", u32_bytes(py, &t.vehicles)?)?;
    let summary = PyDict::new(py);
    summary.set_item("route_id", s.route_id.clone())?;
    summary.set_item("trips", u32_bytes(py, &s.trips)?)?;
    summary.set_item("vehicles", u32_bytes(py, &s.vehicles)?)?;
    summary.set_item("peak_vehicles", u32_bytes(py, &s.peak_vehicles)?)?;
    summary.set_item("peak_time", s.peak_time.clone())?;
    summary.set_item("vehicle_hours", f64_bytes(py, &s.vehicle_hours)?)?;
    summary.set_item("layover_hours", f64_bytes(py, &s.layover_hours)?)?;
    let out = PyDict::new(py);
    out.set_item("blocks", blocks)?;
    out.set_item("in_service", in_service)?;
    out.set_item("summary", summary)?;
    Ok(out)
}

/// The operating dates of the network's services (`yyyymmdd`, ascending),
/// as `check_transit_availability()` discovers them.
#[pyfunction]
fn transit_service_dates(network: &Network) -> PyResult<Vec<u32>> {
    match network.net.transit() {
        Some(_) => transit_service_dates_core(&network.net).map_err(value_err),
        None => Ok(Vec::new()),
    }
}

/// The paths of the network's GTFS feeds, in loading order.
#[pyfunction]
fn feed_paths(network: &Network) -> Vec<String> {
    network.net.transit().map_or_else(Vec::new, |t| {
        t.feed_reports()
            .iter()
            .map(|f| f.path.to_string_lossy().into_owned())
            .collect()
    })
}

/// The GTFS feeds of a directory, in the order R5 loads them.
#[pyfunction]
fn gtfs_files(dir: &str) -> PyResult<Vec<String>> {
    Ok(gtfs_files_in_dir(dir)
        .map_err(|e| runtime_err(format!("{dir}: {e}")))?
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}

/// The errors gtfs-lib reports for the feeds at `paths`, read in this
/// order, as the columns of `get_gtfs_errors()`.
#[pyfunction]
fn gtfs_errors<'py>(py: Python<'py>, paths: Vec<String>) -> PyResult<Bound<'py, PyDict>> {
    let rows = py.detach(|| -> Result<_, String> {
        let mut rows = Vec::new();
        for p in &paths {
            let bytes = std::fs::read(p).map_err(|e| format!("{p}: {e}"))?;
            let name = std::path::Path::new(p)
                .file_name()
                .map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned());
            rows.extend(gtfs_errors_core(&name, &bytes).map_err(|e| e.to_string())?);
        }
        Ok(rows)
    });
    let rows = rows.map_err(runtime_err)?;
    let d = PyDict::new(py);
    d.set_item("file", rows.iter().map(|e| e.file()).collect::<Vec<_>>())?;
    let line: Vec<i32> = rows.iter().map(|e| e.line()).collect();
    d.set_item("line", i32_bytes(py, &line)?)?;
    d.set_item(
        "type",
        rows.iter().map(|e| e.error_type()).collect::<Vec<_>>(),
    )?;
    d.set_item("field", rows.iter().map(|e| e.field()).collect::<Vec<_>>())?;
    d.set_item("id", rows.iter().map(|e| e.id()).collect::<Vec<_>>())?;
    d.set_item(
        "priority",
        rows.iter()
            .map(|e| e.priority().as_str())
            .collect::<Vec<_>>(),
    )?;
    Ok(d)
}

/// Add the functions of this module to the extension.
pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(find_snap, m)?)?;
    m.add_function(wrap_pyfunction!(bicycle_ends, m)?)?;
    m.add_function(wrap_pyfunction!(street_bbox, m)?)?;
    m.add_function(wrap_pyfunction!(street_vertices, m)?)?;
    m.add_function(wrap_pyfunction!(street_edge_attributes, m)?)?;
    m.add_function(wrap_pyfunction!(transit_stops, m)?)?;
    m.add_function(wrap_pyfunction!(transit_routes, m)?)?;
    m.add_function(wrap_pyfunction!(transit_patterns, m)?)?;
    m.add_function(wrap_pyfunction!(transit_supply, m)?)?;
    m.add_function(wrap_pyfunction!(transit_vehicles, m)?)?;
    m.add_function(wrap_pyfunction!(transit_service_dates, m)?)?;
    m.add_function(wrap_pyfunction!(feed_paths, m)?)?;
    m.add_function(wrap_pyfunction!(gtfs_files, m)?)?;
    m.add_function(wrap_pyfunction!(gtfs_errors, m)?)?;
    Ok(())
}
