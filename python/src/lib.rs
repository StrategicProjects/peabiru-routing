//! Python bindings of the peabiru routing core.
//!
//! Everything about the arguments (their checks, defaults,
//! datetime handling, trip limits, column assembly) lives in the Python
//! code of the package (`peabiru/_routing.py`); these functions only take
//! already validated values, run the core with the GIL released and hand
//! back plain columns.
//!
//! Columns cross the boundary as `bytes` holding native-endian `f64`/`i32`
//! arrays, which the Python side views with `numpy.frombuffer`: one buffer
//! per column instead of one Python object per cell (a matrix can have
//! millions of rows), without a compile-time dependency on numpy. Row
//! indices are 0-based.
//!
//! A routing call runs the core on a thread of its own while the calling
//! thread, without the GIL, wakes up every [`POLL`] to run Python's signal
//! handlers: Ctrl-C cancels the computation, and once its workers have
//! stopped the call raises `KeyboardInterrupt`.

use peabiru_core::{
    arrival_travel_time_matrix, build_from_dir, expanded_travel_time_matrix,
    isochrone_lines as isochrone_lines_core, isochrone_polygons as isochrone_polygons_core,
    street_accessibility, street_edges as street_edges_core, street_travel_time_matrix,
    street_travel_time_surface, transit_accessibility, transit_travel_time_matrix,
    transit_travel_time_surface, validate_date, AccessibilityParams, BuildOptions, CancelToken,
    CsvOutput, DecayFunction, Destinations, ExpandedRow, Mode, RouteError, RouteParams,
    SurfaceSpeeds, TransitLayer, TransitMode, TransitParams,
};
use pyo3::exceptions::{PyOSError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod demand;
mod directions;
mod fares;
mod inspect;
mod itinerary;
mod location;
mod matching;
mod options;
mod scenario;
mod transit_scenario;

/// Missing value in the `i32` columns handed to Python.
const NA_I32: i32 = i32::MIN;

/// A column handed to Python: native-endian values in a `bytes` object.
type Col<'py> = Bound<'py, PyBytes>;

/// A network built once and shared by every routing call.
#[pyclass(frozen, module = "peabiru._peabiru", name = "Network")]
struct Network {
    net: peabiru_core::Network,
}

fn runtime_err(msg: impl std::fmt::Display) -> PyErr {
    PyRuntimeError::new_err(msg.to_string())
}

/// The error of a failed build; for feeds with errors of priority `HIGH`,
/// a message pointing to `lister` to see them.
fn build_error(e: &peabiru_core::NetworkError, lister: &str) -> String {
    match e.high_priority_gtfs_errors() {
        None => e.to_string(),
        Some(feeds) => {
            let list: Vec<String> = feeds
                .iter()
                .map(|(p, n)| {
                    let name = p.file_name().map_or_else(
                        || p.display().to_string(),
                        |f| f.to_string_lossy().into_owned(),
                    );
                    format!("{name}: {n} error{}", if *n == 1 { "" } else { "s" })
                })
                .collect();
            format!(
                "High priority GTFS errors found; network build failed ({}). Use {lister} to see them.",
                list.join(", ")
            )
        }
    }
}

fn value_err(msg: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(msg.to_string())
}

/// How often a routing call checks for signals while the core runs.
const POLL: Duration = Duration::from_millis(50);

/// Tells the calling thread that the work has ended, also when it ended in
/// a panic: dropped by the worker, it sets the flag and wakes the caller.
/// The caller waits on the flag and not on the thread having exited, which
/// happens a moment after the wake-up and would cost it a whole [`POLL`].
struct Wake<'a> {
    done: &'a AtomicBool,
    caller: std::thread::Thread,
}

impl Drop for Wake<'_> {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        self.caller.unpark();
    }
}

/// Run `work` as [`run_interruptible`] does, its error raised as
/// `ValueError` for invalid input and as `RuntimeError` otherwise.
fn interruptible<T: Send>(
    py: Python<'_>,
    cancel: &CancelToken,
    work: impl FnOnce() -> Result<T, RouteError> + Send,
) -> PyResult<T> {
    run_interruptible(py, cancel, work)?.map_err(|e| match e {
        RouteError::Invalid(msg) => value_err(msg),
        e => runtime_err(e),
    })
}

/// Run `work` on a thread of its own and wait for it with the GIL
/// released, running Python's signal handlers every [`POLL`]. When they
/// raise (`KeyboardInterrupt` on Ctrl-C), `cancel` is cancelled, the
/// workers are waited for, and that exception is raised. `work` must hand
/// `cancel` to the core.
fn run_interruptible<T: Send, E: Send>(
    py: Python<'_>,
    cancel: &CancelToken,
    work: impl FnOnce() -> Result<T, E> + Send,
) -> PyResult<Result<T, E>> {
    let done = AtomicBool::new(false);
    let wake = Wake {
        done: &done,
        caller: std::thread::current(),
    };
    std::thread::scope(|scope| {
        let worker = scope.spawn(move || {
            let _wake = wake;
            work()
        });
        let mut raised = None;
        while !done.load(Ordering::Acquire) {
            py.detach(|| std::thread::park_timeout(POLL));
            if raised.is_none() && !done.load(Ordering::Acquire) {
                if let Err(e) = py.check_signals() {
                    cancel.cancel();
                    raised = Some(e);
                }
            }
        }
        let r = worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        match (raised, r) {
            (Some(e), _) => Err(e),
            (None, r) => Ok(r),
        }
    })
}

/// Where and for which ids to write CSV files instead of returning the
/// result (`output_dir`): the `output` argument of a routing
/// function, `None` or `(dir, origin ids, destination ids)`.
type Output = Option<(String, Vec<String>, Vec<String>)>;

/// The writer of an [`Output`].
/// An error for ids the file names cannot be built from.
fn csv_writer(
    out: &(String, Vec<String>, Vec<String>),
    n_threads: usize,
) -> PyResult<CsvOutput<'_>> {
    CsvOutput::new(&out.0, &out.1, &out.2, n_threads).map_err(value_err)
}

/// The outcome of writing the files: a file that could not be written is an
/// `OSError` (of the subclass its error kind maps to).
fn written(r: std::io::Result<()>) -> PyResult<()> {
    r.map_err(PyErr::from)
}

fn transit(n: &Network) -> PyResult<&TransitLayer> {
    n.net.transit().ok_or_else(|| {
        value_err(match n.net.is_car_only() {
            true => "the network has no public transport: it was built for cars alone (car_only)",
            false => "the network has no public transport (no GTFS feed)",
        })
    })
}

/// Decode a buffer of native-endian `f64`.
fn f64s(b: &[u8]) -> PyResult<Vec<f64>> {
    if b.len() % 8 != 0 {
        return Err(value_err("a coordinate buffer must hold whole f64 values"));
    }
    Ok(b.chunks_exact(8)
        .map(|c| f64::from_ne_bytes(c.try_into().expect("8 bytes")))
        .collect())
}

/// Points as `(lat, lon)` from two `f64` buffers.
fn points(lat: &[u8], lon: &[u8]) -> PyResult<Vec<(f64, f64)>> {
    let (lat, lon) = (f64s(lat)?, f64s(lon)?);
    if lat.len() != lon.len() {
        return Err(value_err("lat and lon must have the same length"));
    }
    Ok(lat.into_iter().zip(lon).collect())
}

fn i32_bytes<'py>(py: Python<'py>, v: &[i32]) -> PyResult<Bound<'py, PyBytes>> {
    PyBytes::new_with(py, v.len() * 4, |buf| {
        for (c, x) in buf.chunks_exact_mut(4).zip(v) {
            c.copy_from_slice(&x.to_ne_bytes());
        }
        Ok(())
    })
}

fn f64_bytes<'py>(py: Python<'py>, v: &[f64]) -> PyResult<Bound<'py, PyBytes>> {
    PyBytes::new_with(py, v.len() * 8, |buf| {
        for (c, x) in buf.chunks_exact_mut(8).zip(v) {
            c.copy_from_slice(&x.to_ne_bytes());
        }
        Ok(())
    })
}

#[pymethods]
impl Network {
    /// Sizes of the network: vertices, edges, feeds, stops, patterns,
    /// services, whether any trip is frequency-based and whether the
    /// network keeps the names of its streets and the hierarchy of its car
    /// trips, whether it was built for cars alone and whether it knows its
    /// tolls, ferries and unpaved streets.
    fn info<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        d.set_item("vertices", self.net.street().n_vertices())?;
        d.set_item("edges", self.net.street().n_edges())?;
        d.set_item("elevation", self.net.street().elevation().name())?;
        d.set_item("street_names", self.net.has_street_names())?;
        d.set_item("car_hierarchy", self.net.has_car_hierarchy())?;
        d.set_item("car_only", self.net.is_car_only())?;
        d.set_item("road_features", self.net.has_road_features())?;
        match self.net.transit() {
            Some(t) => {
                d.set_item("feeds", t.feed_ids().to_vec())?;
                d.set_item("stops", t.n_stops())?;
                d.set_item("patterns", t.n_patterns())?;
                d.set_item("services", t.n_services())?;
                d.set_item("frequencies", t.has_frequencies())?;
            }
            None => {
                d.set_item("feeds", Vec::<String>::new())?;
                d.set_item("stops", 0)?;
                d.set_item("patterns", 0)?;
                d.set_item("services", 0)?;
                d.set_item("frequencies", false)?;
            }
        }
        Ok(d)
    }

    /// Warnings about the network build: those about the GTFS feeds, then
    /// those about the elevation raster.
    fn build_warnings(&self) -> Vec<String> {
        self.net.build_warnings()
    }

    /// Number of services in the network and of those active on `date`
    /// (`yyyymmdd`).
    fn transit_availability(&self, date: u32) -> PyResult<(usize, usize)> {
        validate_date(date).map_err(value_err)?;
        let Some(t) = self.net.transit() else {
            return Ok((0, 0));
        };
        let active = t.n_services_active_on(date).map_err(value_err)?;
        Ok((t.n_services(), active))
    }

    /// Write the network to the file `path` (see `peabiru.save_network`).
    fn save(&self, py: Python<'_>, path: String, mappable: bool) -> PyResult<()> {
        py.detach(|| match mappable {
            true => self.net.save_mappable(&path),
            false => self.net.save(&path),
        })
        .map_err(|e| PyOSError::new_err(e.to_string()))
    }

    /// The network as the bytes of a saved network.
    fn to_bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        let bytes = py.detach(|| self.net.to_bytes());
        PyBytes::new(py, &bytes)
    }

    /// The text kept with the network under `key`, if any.
    fn note(&self, key: &str) -> Option<String> {
        self.net.note(key).map(str::to_string)
    }
}

/// Read a network from a file `Network.save()` wrote, or use it from the
/// file when it was written so (`mappable`).
#[pyfunction]
fn load_network(py: Python<'_>, path: String) -> PyResult<Network> {
    py.detach(|| peabiru_core::Network::open(&path))
        .map(|net| Network { net })
        .map_err(value_err)
}

/// Check the whole file of a saved network, of any format: an error that
/// says what is wrong with it.
#[pyfunction]
fn verify_network(py: Python<'_>, path: String) -> PyResult<()> {
    py.detach(|| {
        let net = peabiru_core::Network::open(&path).map_err(|e| e.to_string())?;
        net.verify().map_err(|e| format!("{path}: {e}"))
    })
    .map_err(value_err)
}

/// A network from the bytes `Network.to_bytes()` gave.
#[pyfunction]
fn network_from_bytes(py: Python<'_>, bytes: &[u8]) -> PyResult<Network> {
    py.detach(|| peabiru_core::Network::from_bytes(bytes))
        .map(|net| Network { net })
        .map_err(value_err)
}

/// The core's check of the ids that `output_dir`'s file names are built
/// from.
#[pyfunction]
fn check_output_ids(ids: Vec<String>) -> PyResult<()> {
    peabiru_core::unstable::check_output_ids(ids.iter().map(String::as_str)).map_err(value_err)
}

/// Version of the Rust core this extension was built against.
#[pyfunction]
fn core_version() -> &'static str {
    peabiru_core::VERSION
}

/// Build a network from a directory with one `.pbf`, any GTFS zips and an
/// optional `.tif` elevation raster (used unless `elevation` is `"NONE"`).
/// `has_tif` (whether the directory holds a raster, as the package finds
/// it) and the directory are kept with the network as notes, so that a
/// saved network carries them. `street_names` keeps the names of the
/// streets, for `street_edges()`; `car_hierarchy` makes the hierarchy of
/// the car trips, which Ctrl-C stops; `car_only` keeps only what a car
/// needs; `road_features` marks the tolls, ferries and unpaved streets;
/// `surface_speeds` has the values that replace those of the table that
/// slows cars down (none for the table as it is, `None` for no table).
#[allow(clippy::too_many_arguments)]
#[pyfunction]
fn build_network(
    py: Python<'_>,
    data_path: String,
    n_threads: usize,
    elevation: String,
    has_tif: bool,
    street_names: bool,
    car_hierarchy: bool,
    car_only: bool,
    road_features: bool,
    surface_speeds: Option<Vec<(String, f64)>>,
) -> PyResult<Network> {
    let elevation = peabiru_core::Elevation::from_name(&elevation)
        .ok_or_else(|| value_err(format!("unknown elevation model {elevation:?}")))?;
    let mut opts = BuildOptions::default();
    opts.n_threads = n_threads;
    opts.elevation = elevation;
    opts.street_names = street_names;
    opts.car_hierarchy = car_hierarchy;
    opts.car_only = car_only;
    opts.road_features = road_features;
    opts.surface_speeds = surface_speeds.map(surface_speeds_of).transpose()?;
    let lister = format!("peabiru.get_gtfs_errors({data_path:?})");
    let mut net = run_interruptible(py, &opts.cancel, || build_from_dir(&data_path, &opts))?
        .map_err(|e| runtime_err(build_error(&e, &lister)))?;
    net.set_note("data_path", &data_path);
    net.set_note("has_tif", if has_tif { "true" } else { "false" });
    Ok(Network { net })
}

/// The usual table of `surface_speeds` with these values in place of its own.
fn surface_speeds_of(values: Vec<(String, f64)>) -> PyResult<SurfaceSpeeds> {
    let mut speeds = SurfaceSpeeds::default();
    for (name, value) in values {
        if !speeds.set(&name, value) {
            return Err(value_err(format!("surface_speeds has no value {name:?}")));
        }
    }
    Ok(speeds)
}

/// `build_network()` through the cache file of the directory: the
/// network, whether it was read from the cache, the cache file, why the
/// cache was not used (`None` when it was) and why the network built could
/// not be saved there (or `None`). `rebuild` builds and replaces a valid
/// cache too.
#[pyfunction]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn build_network_cached(
    py: Python<'_>,
    data_path: String,
    n_threads: usize,
    elevation: String,
    has_tif: bool,
    street_names: bool,
    car_hierarchy: bool,
    car_only: bool,
    road_features: bool,
    surface_speeds: Option<Vec<(String, f64)>>,
    rebuild: bool,
) -> PyResult<(Network, bool, String, Option<String>, Option<String>)> {
    let elevation = peabiru_core::Elevation::from_name(&elevation)
        .ok_or_else(|| value_err(format!("unknown elevation model {elevation:?}")))?;
    let mut opts = BuildOptions::default();
    opts.n_threads = n_threads;
    opts.elevation = elevation;
    opts.street_names = street_names;
    opts.car_hierarchy = car_hierarchy;
    opts.car_only = car_only;
    opts.road_features = road_features;
    opts.surface_speeds = surface_speeds.map(surface_speeds_of).transpose()?;
    let mut cache = peabiru_core::CacheParams::default();
    cache.rebuild = rebuild;
    cache.notes = vec![(
        "has_tif".to_string(),
        if has_tif { "true" } else { "false" }.to_string(),
    )];
    let lister = format!("peabiru.get_gtfs_errors({data_path:?})");
    let c = run_interruptible(py, &opts.cancel, || {
        peabiru_core::build_from_dir_cached(&data_path, &opts, &cache)
    })?
    .map_err(|e| runtime_err(build_error(&e, &lister)))?;
    Ok((
        Network { net: c.network },
        c.loaded,
        c.path.to_string_lossy().into_owned(),
        c.reason,
        c.save_error,
    ))
}

fn street_mode(mode: &str) -> PyResult<Mode> {
    match mode {
        "WALK" => Ok(Mode::Walk),
        "BICYCLE" => Ok(Mode::Bicycle),
        "CAR" => Ok(Mode::Car),
        _ => Err(value_err(format!("unsupported street mode '{mode}'"))),
    }
}

/// A street mode around public transport; empty (no public transport)
/// is walking, which nothing then reads.
fn transit_street_mode(mode: &str) -> PyResult<Mode> {
    if mode.is_empty() {
        Ok(Mode::Walk)
    } else {
        street_mode(mode)
    }
}

/// The transit modes of a `transit_mode` string (`"BUS;RAIL"`, or
/// every mode and `TRANSIT` for `"TRANSIT"`); `TRANSIT` itself selects no
/// route.
fn parse_transit_modes(modes: &str) -> PyResult<Vec<TransitMode>> {
    modes
        .split(';')
        .filter(|m| !m.is_empty() && *m != "TRANSIT")
        .map(|m| {
            TransitMode::from_name(m)
                .ok_or_else(|| value_err(format!("unknown transit mode '{m}'")))
        })
        .collect()
}

/// Street-only travel-time matrix: the reported pairs as
/// `(from, to, minutes)` int32 buffers, origin-major. With `output` (see
/// [`Output`]) the files are written instead, with one `travel_time_pXX`
/// column per value of `percentiles`, and the buffers are empty.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn street_ttm<'py>(
    py: Python<'py>,
    network: &Bound<'py, Network>,
    olat: &[u8],
    olon: &[u8],
    dlat: &[u8],
    dlon: &[u8],
    mode: &str,
    walk_speed: f64,
    bike_speed: f64,
    max_lts: i32,
    max_trip_duration: i32,
    n_threads: usize,
    percentiles: Vec<i32>,
    scenario: Option<Bound<'py, PyDict>>,
    output: Output,
) -> PyResult<(Col<'py>, Col<'py>, Col<'py>)> {
    let scenario = scenario::scenario_of(scenario.as_ref())?;
    let n = network.get();
    let (o, d) = (points(olat, olon)?, points(dlat, dlon)?);
    let mode = street_mode(mode)?;
    let mut params = route_params(
        walk_speed,
        bike_speed,
        max_lts,
        max_trip_duration,
        n_threads,
    );
    params.scenario = scenario.clone();
    if let Some(out) = &output {
        let w = csv_writer(out, n_threads)?;
        written(interruptible(py, &params.cancel, || {
            for r in w.origin_chunks(d.len()) {
                let m = street_travel_time_matrix(&n.net, &o[r.clone()], &d, mode, &params)?;
                if let Err(e) = w.write_street_matrix(r.start, &m, &percentiles) {
                    return Ok(Err(e));
                }
            }
            Ok(Ok(()))
        })?)?;
        let empty = i32_bytes(py, &[])?;
        return Ok((empty.clone(), empty.clone(), empty));
    }
    let (from, to, tt) = interruptible(py, &params.cancel, || {
        let m = street_travel_time_matrix(&n.net, &o, &d, mode, &params)?;
        let nd = d.len();
        let (mut from, mut to, mut tt) = (Vec::new(), Vec::new(), Vec::new());
        for (k, v) in m.as_slice().iter().enumerate() {
            if let Some(v) = v {
                from.push((k / nd) as i32);
                to.push((k % nd) as i32);
                tt.push(*v as i32);
            }
        }
        Ok((from, to, tt))
    })?;
    Ok((
        i32_bytes(py, &from)?,
        i32_bytes(py, &to)?,
        i32_bytes(py, &tt)?,
    ))
}

#[allow(clippy::too_many_arguments)]
fn transit_params(
    modes: Vec<TransitMode>,
    access_mode: Mode,
    egress_mode: Mode,
    date: u32,
    departure_time: i32,
    time_window: i32,
    percentiles: Vec<i32>,
    max_walk_time: i32,
    max_bike_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    bike_speed: f64,
    max_lts: i32,
    max_rides: usize,
    draws_per_minute: i32,
    seed: Option<i32>,
    n_threads: usize,
) -> TransitParams {
    let mut p = TransitParams::default();
    p.transit_modes = modes;
    p.mode = access_mode;
    p.egress_mode = egress_mode;
    p.date = date;
    p.departure_time = departure_time;
    p.time_window = time_window;
    p.percentiles = percentiles;
    p.max_walk_time = max_walk_time;
    p.max_bike_time = max_bike_time;
    p.max_car_time = max_car_time;
    p.max_trip_duration = max_trip_duration;
    p.walk_speed = walk_speed;
    p.bike_speed = bike_speed;
    p.max_lts = max_lts;
    p.max_rides = max_rides;
    p.draws_per_minute = draws_per_minute;
    p.seed = seed;
    p.n_threads = n_threads;
    p.cancel = CancelToken::new();
    p
}

/// Street routing parameters with a fresh cancellation token.
fn route_params(
    walk_speed: f64,
    bike_speed: f64,
    max_lts: i32,
    max_trip_duration: i32,
    n_threads: usize,
) -> RouteParams {
    let mut p = RouteParams::default();
    p.walk_speed = walk_speed;
    p.bike_speed = bike_speed;
    p.max_lts = max_lts;
    p.max_trip_duration = max_trip_duration;
    p.n_threads = n_threads;
    p.cancel = CancelToken::new();
    p
}

/// Public transport travel-time matrix: the reported pairs as `from`, `to`
/// and one int32 buffer per percentile (ascending), with `i32::MIN` for
/// NA; origin-major. With `output` (see [`Output`]) the files
/// are written instead and the buffers are empty.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn transit_ttm<'py>(
    py: Python<'py>,
    network: &Bound<'py, Network>,
    olat: &[u8],
    olon: &[u8],
    dlat: &[u8],
    dlon: &[u8],
    transit_modes: &str,
    access_mode: &str,
    egress_mode: &str,
    bike_speed: f64,
    max_lts: i32,
    max_bike_time: i32,
    max_car_time: i32,
    date: u32,
    departure_time: i32,
    time_window: i32,
    percentiles: Vec<i32>,
    max_walk_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    max_rides: usize,
    draws_per_minute: i32,
    seed: Option<i32>,
    n_threads: usize,
    scenario: Option<Bound<'py, PyDict>>,
    output: Output,
    fare: Option<Bound<'py, PyDict>>,
    max_fare: f64,
) -> PyResult<(Col<'py>, Col<'py>, Vec<Col<'py>>)> {
    let scenario = scenario::scenario_of(scenario.as_ref())?;
    let n = network.get();
    let modes = parse_transit_modes(transit_modes)?;
    let egress = transit_street_mode(egress_mode)?;
    let access = street_mode(access_mode)?;
    transit(n)?;
    let (o, d) = (points(olat, olon)?, points(dlat, dlon)?);
    let np = percentiles.len();
    let mut p = transit_params(
        modes.clone(),
        access,
        egress,
        date,
        departure_time,
        time_window,
        percentiles,
        max_walk_time,
        max_bike_time,
        max_car_time,
        max_trip_duration,
        walk_speed,
        bike_speed,
        max_lts,
        max_rides,
        draws_per_minute,
        seed,
        n_threads,
    );
    p.fare_structure = fares::fare_arg(fare.as_ref())?;
    p.max_fare = max_fare;
    p.scenario = scenario.clone();
    if let Some(out) = &output {
        let w = csv_writer(out, n_threads)?;
        written(interruptible(py, &p.cancel, || {
            for r in w.origin_chunks(d.len() * np) {
                let m = transit_travel_time_matrix(&n.net, &o[r.clone()], &d, &p)?;
                if let Err(e) = w.write_transit_matrix(r.start, &m) {
                    return Ok(Err(e));
                }
            }
            Ok(Ok(()))
        })?)?;
        let empty = i32_bytes(py, &[])?;
        return Ok((empty.clone(), empty, Vec::new()));
    }
    let (from, to, cols) = interruptible(py, &p.cancel, || {
        let m = transit_travel_time_matrix(&n.net, &o, &d, &p)?;
        let (mut from, mut to) = (Vec::new(), Vec::new());
        let mut cols: Vec<Vec<i32>> = vec![Vec::new(); np];
        for (i, row) in m.rows().enumerate() {
            for (j, cell) in row.chunks_exact(np).enumerate() {
                if cell[0].is_none() {
                    continue;
                }
                from.push(i as i32);
                to.push(j as i32);
                for (c, v) in cols.iter_mut().zip(cell) {
                    c.push(v.map_or(NA_I32, |v| v as i32));
                }
            }
        }
        Ok((from, to, cols))
    })?;
    let cols = cols
        .iter()
        .map(|c| i32_bytes(py, c))
        .collect::<PyResult<Vec<_>>>()?;
    Ok((i32_bytes(py, &from)?, i32_bytes(py, &to)?, cols))
}

fn decay(name: &str, value: f64) -> PyResult<DecayFunction> {
    Ok(match name {
        "step" => DecayFunction::Step,
        "exponential" => DecayFunction::Exponential,
        "fixed_exponential" => DecayFunction::FixedExponential {
            decay_constant: value,
        },
        "linear" => DecayFunction::Linear {
            width_minutes: value as i32,
        },
        "logistic" => DecayFunction::Logistic {
            standard_deviation_minutes: value,
        },
        _ => return Err(value_err(format!("unknown decay function '{name}'"))),
    })
}

/// Accessibility values `[origin][opportunity][percentile][cutoff]`,
/// flattened into one f64 buffer. `mode` is the street mode (of the
/// access to public transport when `transit_modes` is not empty); `opportunities` holds one f64 buffer per
/// opportunity column. With `output` (see [`Output`]; the third element
/// holds the opportunity column names instead of destination ids) the files
/// are written instead and the buffer is empty.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn accessibility<'py>(
    py: Python<'py>,
    network: &Bound<'py, Network>,
    olat: &[u8],
    olon: &[u8],
    dlat: &[u8],
    dlon: &[u8],
    opportunities: Vec<Vec<u8>>,
    mode: &str,
    transit_modes: &str,
    egress_mode: &str,
    decay_function: &str,
    decay_value: f64,
    cutoffs: Vec<i32>,
    percentiles: Vec<i32>,
    date: u32,
    departure_time: i32,
    time_window: i32,
    max_walk_time: i32,
    max_bike_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    bike_speed: f64,
    max_lts: i32,
    max_rides: usize,
    draws_per_minute: i32,
    seed: Option<i32>,
    n_threads: usize,
    scenario: Option<Bound<'py, PyDict>>,
    output: Output,
    fare: Option<Bound<'py, PyDict>>,
    max_fare: f64,
) -> PyResult<Bound<'py, PyBytes>> {
    let scenario = scenario::scenario_of(scenario.as_ref())?;
    let n = network.get();
    let modes = parse_transit_modes(transit_modes)?;
    let egress = transit_street_mode(egress_mode)?;
    let access = street_mode(mode)?;
    let (o, d) = (points(olat, olon)?, points(dlat, dlon)?);
    let opp: Vec<Vec<f64>> = opportunities
        .iter()
        .map(|b| f64s(b))
        .collect::<PyResult<_>>()?;
    if opp.iter().any(|c| c.len() != d.len()) {
        return Err(value_err(
            "every opportunity column must have one value per destination",
        ));
    }
    let per_origin = opp.len() * percentiles.len() * cutoffs.len();
    let mut a = AccessibilityParams::default();
    a.cutoffs = cutoffs;
    a.decay = decay(decay_function, decay_value)?;
    let street = if !modes.is_empty() {
        None
    } else {
        Some(access)
    };
    let t = if street.is_none() {
        Some(transit(n)?)
    } else {
        None
    };
    let cancel = CancelToken::new();
    let w = output
        .as_ref()
        .map(|(dir, ids, _)| CsvOutput::new(dir, ids, &[], n_threads))
        .transpose()
        .map_err(value_err)?;
    let names: &[String] = output.as_ref().map_or(&[], |out| &out.2);
    // every origin's values are few: the origins are routed in slices only
    // to bound them
    let chunks: Vec<std::ops::Range<usize>> = match &w {
        Some(w) => w.origin_chunks(per_origin).collect(),
        None => std::iter::once(0..o.len()).collect(),
    };
    let mut p = transit_params(
        modes.clone(),
        access,
        egress,
        date,
        departure_time,
        time_window,
        percentiles.clone(),
        max_walk_time,
        max_bike_time,
        max_car_time,
        max_trip_duration,
        walk_speed,
        bike_speed,
        max_lts,
        max_rides,
        draws_per_minute,
        seed,
        n_threads,
    );
    p.cancel = cancel.clone();
    p.fare_structure = fares::fare_arg(fare.as_ref())?;
    p.max_fare = max_fare;
    p.scenario = scenario.clone();
    let mut params = route_params(
        walk_speed,
        bike_speed,
        max_lts,
        max_trip_duration,
        n_threads,
    );
    params.cancel = cancel.clone();
    params.scenario = scenario;
    let values = interruptible(py, &cancel, || {
        let dest = Destinations::new(&d, &opp);
        let mut all = None;
        for r in &chunks {
            let o = &o[r.clone()];
            let acc = match (street, t) {
                (None, Some(_)) => transit_accessibility(&n.net, o, &dest, &p, &a)?,
                (Some(m), _) => {
                    street_accessibility(&n.net, o, &dest, m, &params, &percentiles, &a)?
                }
                (None, None) => unreachable!("transit checked above"),
            };
            match &w {
                Some(w) => {
                    if let Err(e) = w.write_accessibility(r.start, &acc, names) {
                        return Ok(Err(e));
                    }
                }
                None => all = Some(acc),
            }
        }
        Ok(Ok(all))
    })?;
    match values {
        Ok(Some(acc)) => f64_bytes(py, acc.values()),
        Ok(None) => f64_bytes(py, &[]),
        Err(e) => Err(PyErr::from(e)),
    }
}

/// Expanded (or, with `arrival`, arrival) travel-time matrix as a dict of
/// columns: `from`, `to` (0-based int32), `departure` (int32 seconds after
/// midnight), `draw` (int32), the breakdown times (f64, NaN for
/// NA), `n_rides` (int32, `i32::MIN` for NA), `total_time` (f64),
/// and `routes` dictionary-encoded as `route_codes` (int32, -1 for NA) into
/// the list of strings `route_levels`. For an arrival search the
/// parameters must already be the departure side (date and time of
/// `arrival - max_trip_duration`, `time_window = max_trip_duration`), as
/// the Python side sets them. With `output` (see [`Output`]) the files are
/// written instead (with the breakdown columns when `breakdown`) and the
/// dict is empty.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn expanded<'py>(
    py: Python<'py>,
    network: &Bound<'py, Network>,
    olat: &[u8],
    olon: &[u8],
    dlat: &[u8],
    dlon: &[u8],
    transit_modes: &str,
    access_mode: &str,
    egress_mode: &str,
    bike_speed: f64,
    max_lts: i32,
    max_bike_time: i32,
    max_car_time: i32,
    arrival: bool,
    date: u32,
    departure_time: i32,
    time_window: i32,
    max_walk_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    max_rides: usize,
    draws_per_minute: i32,
    seed: Option<i32>,
    n_threads: usize,
    breakdown: bool,
    scenario: Option<Bound<'py, PyDict>>,
    output: Output,
) -> PyResult<Bound<'py, PyDict>> {
    let scenario = scenario::scenario_of(scenario.as_ref())?;
    let n = network.get();
    let modes = parse_transit_modes(transit_modes)?;
    let egress = transit_street_mode(egress_mode)?;
    let access = street_mode(access_mode)?;
    let t = transit(n)?;
    let (o, d) = (points(olat, olon)?, points(dlat, dlon)?);
    let mut p = transit_params(
        modes.clone(),
        access,
        egress,
        date,
        departure_time,
        time_window,
        vec![50],
        max_walk_time,
        max_bike_time,
        max_car_time,
        max_trip_duration,
        walk_speed,
        bike_speed,
        max_lts,
        max_rides,
        draws_per_minute,
        seed,
        n_threads,
    );
    p.scenario = scenario.clone();
    let route = |o: &[(f64, f64)]| {
        if arrival {
            arrival_travel_time_matrix(&n.net, o, &d, &p)
        } else {
            expanded_travel_time_matrix(&n.net, o, &d, &p)
        }
    };
    if let Some(out) = &output {
        let w = csv_writer(out, n_threads)?;
        // at most one row per destination, departure minute and draw
        let draws = if t.has_frequencies() {
            draws_per_minute.max(1) as usize
        } else {
            1
        };
        let per_origin = d.len() * time_window.max(1) as usize * draws;
        written(interruptible(py, &p.cancel, || {
            for r in w.origin_chunks(per_origin) {
                let m = route(&o[r.clone()])?;
                if let Err(e) = w.write_expanded(r.start, &m, breakdown) {
                    return Ok(Err(e));
                }
            }
            Ok(Ok(()))
        })?)?;
        return Ok(PyDict::new(py));
    }
    let cols = interruptible(py, &p.cancel, || {
        Ok(ExpandedColumns::new(route(&o)?.into_vec()))
    })?;
    let out = PyDict::new(py);
    out.set_item("from", i32_bytes(py, &cols.from)?)?;
    out.set_item("to", i32_bytes(py, &cols.to)?)?;
    out.set_item("departure", i32_bytes(py, &cols.departure)?)?;
    out.set_item("draw", i32_bytes(py, &cols.draw)?)?;
    let names = [
        "access_time",
        "wait_time",
        "ride_time",
        "transfer_time",
        "egress_time",
        "total_time",
    ];
    for (name, col) in names.iter().zip(&cols.times) {
        out.set_item(*name, f64_bytes(py, col)?)?;
    }
    out.set_item("n_rides", i32_bytes(py, &cols.n_rides)?)?;
    out.set_item("route_codes", i32_bytes(py, &cols.route_codes)?)?;
    out.set_item("route_levels", cols.route_levels)?;
    Ok(out)
}

/// The rows of an expanded matrix as columns.
struct ExpandedColumns {
    from: Vec<i32>,
    to: Vec<i32>,
    departure: Vec<i32>,
    draw: Vec<i32>,
    times: [Vec<f64>; 6],
    n_rides: Vec<i32>,
    route_codes: Vec<i32>,
    route_levels: Vec<String>,
}

impl ExpandedColumns {
    fn new(rows: Vec<Vec<ExpandedRow>>) -> Self {
        let len: usize = rows.iter().map(Vec::len).sum();
        let mut c = ExpandedColumns {
            from: Vec::with_capacity(len),
            to: Vec::with_capacity(len),
            departure: Vec::with_capacity(len),
            draw: Vec::with_capacity(len),
            times: Default::default(),
            n_rides: Vec::with_capacity(len),
            route_codes: Vec::with_capacity(len),
            route_levels: Vec::new(),
        };
        let mut levels: HashMap<String, i32> = HashMap::new();
        for (i, origin_rows) in rows.into_iter().enumerate() {
            for r in origin_rows {
                c.from.push(i as i32);
                c.to.push(r.to as i32);
                c.departure.push(r.departure);
                c.draw.push(r.draw as i32);
                let vals = r.trip.as_ref().map(|b| {
                    [
                        b.access_time,
                        b.wait_time,
                        b.ride_time,
                        b.transfer_time,
                        b.egress_time,
                        b.total_time,
                    ]
                });
                for (k, col) in c.times.iter_mut().enumerate() {
                    col.push(vals.map_or(f64::NAN, |v| v[k]));
                }
                match r.trip {
                    Some(b) => {
                        c.n_rides.push(b.n_rides as i32);
                        let next = c.route_levels.len() as i32;
                        let code = *levels.entry(b.routes).or_insert_with_key(|k| {
                            c.route_levels.push(k.clone());
                            next
                        });
                        c.route_codes.push(code);
                    }
                    None => {
                        c.n_rides.push(NA_I32);
                        c.route_codes.push(-1);
                    }
                }
            }
        }
        c
    }
}

/// Polygon isochrones as a dict of buffers the Python side assembles into
/// geometries: per row (origin, percentile, cutoff; in this order) `origin`
/// (0-based int32), `isochrone` (f64), `percentile` and `n_polygons`
/// (int32); per polygon `n_rings`; per ring `n_points` (int32); per point
/// `x` (longitude) and `y` (latitude), f64. `mode` is the street mode (of
/// the access to public transport when `transit_modes` is not empty); `max_trip_duration` is the search
/// limit (the largest cutoff plus 10).
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn isochrone_polygons<'py>(
    py: Python<'py>,
    network: &Bound<'py, Network>,
    olat: &[u8],
    olon: &[u8],
    mode: &str,
    transit_modes: &str,
    egress_mode: &str,
    cutoffs: Vec<f64>,
    zoom: i32,
    percentiles: Vec<i32>,
    date: u32,
    departure_time: i32,
    time_window: i32,
    max_walk_time: i32,
    max_bike_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    bike_speed: f64,
    max_lts: i32,
    max_rides: usize,
    draws_per_minute: i32,
    seed: Option<i32>,
    n_threads: usize,
) -> PyResult<Bound<'py, PyDict>> {
    let n = network.get();
    let modes = parse_transit_modes(transit_modes)?;
    let egress = transit_street_mode(egress_mode)?;
    let access = street_mode(mode)?;
    let o = points(olat, olon)?;
    let street = if !modes.is_empty() {
        None
    } else {
        Some(access)
    };
    let t = if street.is_none() {
        Some(transit(n)?)
    } else {
        None
    };
    let cancel = CancelToken::new();
    let rows = interruptible(py, &cancel, || {
        let surface = match (street, t) {
            (None, Some(_)) => {
                let mut p = transit_params(
                    modes.clone(),
                    access,
                    egress,
                    date,
                    departure_time,
                    time_window,
                    percentiles,
                    max_walk_time,
                    max_bike_time,
                    max_car_time,
                    max_trip_duration,
                    walk_speed,
                    bike_speed,
                    max_lts,
                    max_rides,
                    draws_per_minute,
                    seed,
                    n_threads,
                );
                p.cancel = cancel.clone();
                transit_travel_time_surface(&n.net, &o, &p, zoom)?
            }
            (Some(m), _) => {
                let mut params = route_params(
                    walk_speed,
                    bike_speed,
                    max_lts,
                    max_trip_duration,
                    n_threads,
                );
                params.cancel = cancel.clone();
                street_travel_time_surface(&n.net, &o, m, &params, &percentiles, zoom)?
            }
            (None, None) => unreachable!("transit checked above"),
        };
        isochrone_polygons_core(&surface, &cutoffs)
    })?;
    let (mut origin, mut iso, mut pct, mut n_polygons) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut n_rings, mut n_points, mut x, mut y) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for r in &rows {
        origin.push(r.origin as i32);
        iso.push(r.isochrone);
        pct.push(r.percentile);
        n_polygons.push(r.polygons.len() as i32);
        for poly in &r.polygons {
            n_rings.push(poly.len() as i32);
            for ring in poly {
                n_points.push(ring.len() as i32);
                for &[px, py] in ring {
                    x.push(px);
                    y.push(py);
                }
            }
        }
    }
    let out = PyDict::new(py);
    out.set_item("origin", i32_bytes(py, &origin)?)?;
    out.set_item("isochrone", f64_bytes(py, &iso)?)?;
    out.set_item("percentile", i32_bytes(py, &pct)?)?;
    out.set_item("n_polygons", i32_bytes(py, &n_polygons)?)?;
    out.set_item("n_rings", i32_bytes(py, &n_rings)?)?;
    out.set_item("n_points", i32_bytes(py, &n_points)?)?;
    out.set_item("x", f64_bytes(py, &x)?)?;
    out.set_item("y", f64_bytes(py, &y)?)?;
    Ok(out)
}

/// The street edges of `street_network_to_sf()` as a dict of
/// buffers: `edge_index`, `from_vertex`, `to_vertex`, `bicycle_lts`
/// (int32), `osm_id` (f64), `length`, `car_speed` (f64),
/// `walk`, `car`, `bicycle` (int32 0/1), `street_class` (a list of
/// strings), the centroid line isochrones route to as `lat`, `lon` (f64, NaN without
/// one), and the line of each edge as `n_points` (int32) and flat `x`, `y`
/// (f64).
#[pyfunction]
fn street_edges<'py>(
    py: Python<'py>,
    network: &Bound<'py, Network>,
) -> PyResult<Bound<'py, PyDict>> {
    let n = network.get();
    let e = py.detach(|| street_edges_core(&n.net));
    let rows = 0..e.len();
    let ints = |f: &dyn Fn(usize) -> i32| -> Vec<i32> { rows.clone().map(f).collect() };
    let floats = |f: &dyn Fn(usize) -> f64| -> Vec<f64> { rows.clone().map(f).collect() };
    let cen = e.centroid_points();
    let (mut n_points, mut x, mut y) = (Vec::with_capacity(e.len()), Vec::new(), Vec::new());
    for i in rows.clone() {
        let g = e.geometry(i);
        n_points.push(g.len() as i32);
        for &[px, py] in g {
            x.push(px);
            y.push(py);
        }
    }
    let out = PyDict::new(py);
    out.set_item(
        "edge_index",
        i32_bytes(py, &ints(&|i| e.edge_index(i) as i32))?,
    )?;
    out.set_item("osm_id", f64_bytes(py, &floats(&|i| e.osm_id(i) as f64))?)?;
    out.set_item(
        "from_vertex",
        i32_bytes(py, &ints(&|i| e.from_vertex(i) as i32))?,
    )?;
    out.set_item(
        "to_vertex",
        i32_bytes(py, &ints(&|i| e.to_vertex(i) as i32))?,
    )?;
    let classes: Vec<&str> = rows.clone().map(|i| e.street_class(i)).collect();
    out.set_item("street_class", classes)?;
    out.set_item("length", f64_bytes(py, &floats(&|i| e.length_m(i)))?)?;
    out.set_item("walk", i32_bytes(py, &ints(&|i| i32::from(e.walk(i))))?)?;
    out.set_item("car", i32_bytes(py, &ints(&|i| i32::from(e.car(i))))?)?;
    out.set_item(
        "car_speed",
        f64_bytes(py, &floats(&|i| e.car_speed_kph(i)))?,
    )?;
    out.set_item(
        "bicycle",
        i32_bytes(py, &ints(&|i| i32::from(e.bicycle(i))))?,
    )?;
    out.set_item("bicycle_lts", i32_bytes(py, &ints(&|i| e.bicycle_lts(i)))?)?;
    let lat: Vec<f64> = cen.iter().map(|c| c.0).collect();
    let lon: Vec<f64> = cen.iter().map(|c| c.1).collect();
    out.set_item("lat", f64_bytes(py, &lat)?)?;
    out.set_item("lon", f64_bytes(py, &lon)?)?;
    out.set_item("n_points", i32_bytes(py, &n_points)?)?;
    out.set_item("x", f64_bytes(py, &x)?)?;
    out.set_item("y", f64_bytes(py, &y)?)?;
    Ok(out)
}

/// Line isochrones from a matrix of median minutes (int32, `i32::MIN`
/// where not reported), `n_origins` rows of `n_edges` values,
/// origin-major: the rows as `(origin, edge, travel_time)`
/// int32 buffers (0-based) and `isochrone` f64.
#[pyfunction]
fn isochrone_lines<'py>(
    py: Python<'py>,
    n_origins: usize,
    n_edges: usize,
    minutes: &[u8],
    cutoffs: Vec<f64>,
) -> PyResult<(Col<'py>, Col<'py>, Col<'py>, Col<'py>)> {
    if minutes.len() % 4 != 0 {
        return Err(value_err("the minutes buffer must hold whole int32 values"));
    }
    let m: Vec<Option<u32>> = minutes
        .chunks_exact(4)
        .map(|c| u32::try_from(i32::from_ne_bytes(c.try_into().expect("4 bytes"))).ok())
        .collect();
    let lines = isochrone_lines_core(n_origins, n_edges, &m, &cutoffs).map_err(value_err)?;
    let origin: Vec<i32> = lines.iter().map(|l| l.origin as i32).collect();
    let edge: Vec<i32> = lines.iter().map(|l| l.edge as i32).collect();
    let tt: Vec<i32> = lines.iter().map(|l| l.travel_time as i32).collect();
    let iso: Vec<f64> = lines.iter().map(|l| l.isochrone).collect();
    Ok((
        i32_bytes(py, &origin)?,
        i32_bytes(py, &edge)?,
        i32_bytes(py, &tt)?,
        f64_bytes(py, &iso)?,
    ))
}

#[pymodule]
fn _peabiru(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add("NA_I32", NA_I32)?;
    m.add_class::<Network>()?;
    m.add_function(wrap_pyfunction!(core_version, m)?)?;
    m.add_function(wrap_pyfunction!(check_output_ids, m)?)?;
    m.add_function(wrap_pyfunction!(build_network, m)?)?;
    m.add_function(wrap_pyfunction!(build_network_cached, m)?)?;
    m.add_function(wrap_pyfunction!(load_network, m)?)?;
    m.add_function(wrap_pyfunction!(verify_network, m)?)?;
    m.add_function(wrap_pyfunction!(network_from_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(street_ttm, m)?)?;
    m.add_function(wrap_pyfunction!(transit_ttm, m)?)?;
    m.add_function(wrap_pyfunction!(accessibility, m)?)?;
    m.add_function(wrap_pyfunction!(expanded, m)?)?;
    m.add_function(wrap_pyfunction!(isochrone_polygons, m)?)?;
    m.add_function(wrap_pyfunction!(street_edges, m)?)?;
    m.add_function(wrap_pyfunction!(isochrone_lines, m)?)?;
    m.add_function(wrap_pyfunction!(itinerary::itineraries, m)?)?;
    m.add_function(wrap_pyfunction!(directions::driving_directions, m)?)?;
    m.add_function(wrap_pyfunction!(matching::match_trace, m)?)?;
    m.add_function(wrap_pyfunction!(matching::read_traces, m)?)?;
    m.add_function(wrap_pyfunction!(matching::trace_ids, m)?)?;
    m.add_function(wrap_pyfunction!(options::trip_options_py, m)?)?;
    m.add_function(wrap_pyfunction!(location::locate_facilities, m)?)?;
    m.add_function(wrap_pyfunction!(location::floating_catchment, m)?)?;
    m.add_function(wrap_pyfunction!(location::distance_pairs, m)?)?;
    m.add_function(wrap_pyfunction!(location::allocate_budget, m)?)?;
    m.add_function(wrap_pyfunction!(demand::assign_demand, m)?)?;
    inspect::register(m)?;
    fares::register(m)?;
    transit_scenario::register(m)?;
    Ok(())
}
