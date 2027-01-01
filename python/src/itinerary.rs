//! `detailed_itineraries()`: the core's itineraries as flat columns, one
//! element per leg; the lines as `x`, `y` and the points of each leg.

use super::{
    f64_bytes, i32_bytes, interruptible, parse_transit_modes, points, street_mode,
    transit_street_mode, value_err, Network,
};
use peabiru_core::{
    detailed_itineraries_noted, write_itineraries_csv_with, ItineraryColumns, ItineraryLeg,
    ItineraryParams, RoadFeature,
};
use pyo3::prelude::*;
use pyo3::types::PyDict;

/// The optional leg columns of the files of `output_dir`.
pub(crate) fn leg_columns(
    drop_geometry: bool,
    osm_link_ids: bool,
    ride_details: bool,
) -> ItineraryColumns {
    let mut c = ItineraryColumns::default();
    c.drop_geometry = drop_geometry;
    c.osm_link_ids = osm_link_ids;
    c.ride_details = ride_details;
    c
}

/// The `ride_details` columns, one element per leg: `None` on street legs
/// (and a `trip_id` of `None` for a ride whose trip is not known).
#[derive(Default)]
pub(crate) struct RideColumns {
    trip_id: Vec<Option<String>>,
    pattern: Vec<Option<u32>>,
    direction_id: Vec<Option<u8>>,
    board_stop_id: Vec<Option<String>>,
    alight_stop_id: Vec<Option<String>>,
    board_stop_sequence: Vec<Option<u32>>,
    alight_stop_sequence: Vec<Option<u32>>,
}

impl RideColumns {
    pub(crate) fn push(&mut self, l: &ItineraryLeg) {
        let text = |s: &String| (!s.is_empty()).then(|| s.clone());
        self.trip_id.push(text(&l.trip_id));
        self.pattern.push(l.pattern);
        self.direction_id.push(l.direction_id);
        self.board_stop_id.push(text(&l.board_stop_id));
        self.alight_stop_id.push(text(&l.alight_stop_id));
        self.board_stop_sequence.push(l.board_stop_sequence);
        self.alight_stop_sequence.push(l.alight_stop_sequence);
    }

    /// The columns as lists in `out`, under their names.
    pub(crate) fn set(self, out: &Bound<'_, PyDict>) -> PyResult<()> {
        out.set_item("trip_id", self.trip_id)?;
        out.set_item("pattern", self.pattern)?;
        out.set_item("direction_id", self.direction_id)?;
        out.set_item("board_stop_id", self.board_stop_id)?;
        out.set_item("alight_stop_id", self.alight_stop_id)?;
        out.set_item("board_stop_sequence", self.board_stop_sequence)?;
        out.set_item("alight_stop_sequence", self.alight_stop_sequence)
    }
}

/// Itineraries between `origins[i]` and `destinations[i]` as a dict of
/// columns (`pair`, `option`, `total_distance`, `segment`, `distance`,
/// `n_points` as int32 bytes, `total_duration`, `segment_duration`,
/// `wait`, `x`, `y` as float64 bytes, `departure_time`, `mode`, `route` as
/// lists; `x`, `y` and `n_points` empty with `drop_geometry`; with
/// `osm_link_ids` also `osm_id_list`, `edge_id_list`, `board_stop_id`,
/// `alight_stop_id` as lists; with `ride_details`, `ride`, a dict of the
/// seven columns as lists with `None` where a leg has no value; on a network
/// with road features also `toll_distance`, `ferry_distance` and
/// `unpaved_distance`, `None` for trips that are not by car, and `not_avoided`
/// as lists). `avoid` has what the car trips keep off, by name. With
/// `output` (`(dir, from ids, to ids)`) the files are written instead (the
/// geometry as JTS's WKT unless `drop_geometry`) and only `warnings`
/// returned. `warnings`: a list of the texts Python shows as warnings.
/// `expected_wait_note`: the text of the `ExpectedWaitWarning` when public
/// transport was routed on a network with frequency-based trips (else
/// `None`); `expected_wait`, a list of booleans per leg, is there only
/// then.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
#[pyo3(signature = (network, olat, olon, dlat, dlon, mode, transit_modes, egress_mode, date,
    departure_time, time_window, max_walk_time, max_bike_time, max_car_time,
    max_trip_duration, walk_speed, bike_speed, max_rides, max_lts, shortest_path,
    n_threads, scenario, drop_geometry, osm_link_ids, output, suboptimal_minutes=0, fare=None,
    max_fare=f64::INFINITY, ride_details=false, avoid=Vec::new()))]
pub(crate) fn itineraries<'py>(
    py: Python<'py>,
    network: &Bound<'py, Network>,
    olat: &[u8],
    olon: &[u8],
    dlat: &[u8],
    dlon: &[u8],
    mode: &str,
    transit_modes: &str,
    egress_mode: &str,
    date: u32,
    departure_time: i32,
    time_window: i32,
    max_walk_time: i32,
    max_bike_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    bike_speed: f64,
    max_rides: usize,
    max_lts: i32,
    shortest_path: bool,
    n_threads: usize,
    scenario: Option<Bound<'py, PyDict>>,
    drop_geometry: bool,
    osm_link_ids: bool,
    output: Option<(String, Vec<String>, Vec<String>)>,
    suboptimal_minutes: i32,
    fare: Option<Bound<'py, PyDict>>,
    max_fare: f64,
    ride_details: bool,
    avoid: Vec<String>,
) -> PyResult<Bound<'py, PyDict>> {
    let n = network.get();
    let (o, d) = (points(olat, olon)?, points(dlat, dlon)?);
    let mut p = ItineraryParams::default();
    p.scenario = crate::scenario::scenario_of(scenario.as_ref())?;
    p.mode = street_mode(mode)?;
    p.transit_modes = parse_transit_modes(transit_modes)?;
    if !p.transit_modes.is_empty() {
        p.egress_mode = transit_street_mode(egress_mode)?;
    }
    p.date = date;
    p.departure_time = departure_time;
    p.time_window = time_window;
    p.max_walk_time = max_walk_time;
    p.max_bike_time = max_bike_time;
    p.max_car_time = max_car_time;
    p.max_trip_duration = max_trip_duration;
    p.walk_speed = walk_speed;
    p.bike_speed = bike_speed;
    p.max_rides = max_rides;
    p.max_lts = max_lts;
    p.shortest_path = shortest_path;
    p.suboptimal_minutes = suboptimal_minutes;
    p.fare_structure = super::fares::fare_arg(fare.as_ref())?;
    p.max_fare = max_fare;
    p.n_threads = n_threads;
    p.osm_link_ids = osm_link_ids;
    p.avoid = super::directions::avoid_of(&avoid)?;
    let road_features = n.net.has_road_features();
    let (res, notes) = interruptible(py, &p.cancel, || {
        detailed_itineraries_noted(&n.net, &o, &d, &p)
    })?;
    let out = PyDict::new(py);
    out.set_item("warnings", notes.warnings(o.len()))?;
    out.set_item("expected_wait_note", notes.expected_wait_note())?;
    if let Some((dir, from, to)) = output {
        let ids: Vec<(String, String)> = from.into_iter().zip(to).collect();
        let pts: Vec<_> = o.iter().copied().zip(d.iter().copied()).collect();
        let mut columns = leg_columns(drop_geometry, osm_link_ids, ride_details);
        columns.expected_wait = notes.expected_waits;
        columns.road_features = road_features;
        write_itineraries_csv_with(&dir, &ids, &pts, &res, &columns)
            .map_err(|e| value_err(format!("cannot write {dir}: {e}")))?;
        return Ok(out);
    }
    let (mut pair, mut option, mut total_distance, mut segment, mut distance, mut n_points) = (
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let (mut total_duration, mut segment_duration, mut wait, mut x, mut y) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut departure, mut modes, mut route) = (Vec::new(), Vec::new(), Vec::new());
    let (mut total_fare, mut cumulative_fare) = (Vec::new(), Vec::new());
    let mut expected_wait: Vec<bool> = Vec::new();
    let mut links: [Vec<String>; 4] = Default::default();
    let mut ride = RideColumns::default();
    let mut metres: [Vec<Option<i32>>; 3] = Default::default();
    let mut not_avoided = Vec::new();
    for (k, its) in res.iter().enumerate() {
        for it in its {
            for (j, l) in it.legs.iter().enumerate() {
                pair.push(k as i32);
                option.push(it.option as i32);
                total_distance.push(it.total_distance);
                segment.push(j as i32 + 1);
                distance.push(l.distance);
                n_points.push(l.geometry.len() as i32);
                total_duration.push(it.total_duration);
                segment_duration.push(l.segment_duration);
                wait.push(l.wait);
                expected_wait.push(l.expected_wait);
                for c in &l.geometry {
                    x.push(c[0]);
                    y.push(c[1]);
                }
                departure.push(it.departure_time.clone());
                modes.push(l.mode.clone());
                route.push(l.route.clone());
                total_fare.push(it.total_fare.unwrap_or(0.0));
                cumulative_fare.push(l.cumulative_fare.unwrap_or(0.0));
                if osm_link_ids {
                    links[0].push(l.osm_id_list());
                    links[1].push(l.edge_id_list());
                    links[2].push(l.board_stop_id.clone());
                    links[3].push(l.alight_stop_id.clone());
                }
                if ride_details {
                    ride.push(l);
                }
                if road_features {
                    metres[0].push(it.toll_distance);
                    metres[1].push(it.ferry_distance);
                    metres[2].push(it.unpaved_distance);
                    not_avoided.push(RoadFeature::names(&it.not_avoided));
                }
            }
        }
    }
    out.set_item("pair", i32_bytes(py, &pair)?)?;
    out.set_item("option", i32_bytes(py, &option)?)?;
    out.set_item("total_distance", i32_bytes(py, &total_distance)?)?;
    out.set_item("segment", i32_bytes(py, &segment)?)?;
    out.set_item("distance", i32_bytes(py, &distance)?)?;
    out.set_item("n_points", i32_bytes(py, &n_points)?)?;
    out.set_item("total_duration", f64_bytes(py, &total_duration)?)?;
    out.set_item("segment_duration", f64_bytes(py, &segment_duration)?)?;
    out.set_item("wait", f64_bytes(py, &wait)?)?;
    if notes.expected_waits {
        out.set_item("expected_wait", expected_wait)?;
    }
    out.set_item("x", f64_bytes(py, &x)?)?;
    out.set_item("y", f64_bytes(py, &y)?)?;
    out.set_item("departure_time", departure)?;
    out.set_item("mode", modes)?;
    out.set_item("route", route)?;
    out.set_item("total_fare", f64_bytes(py, &total_fare)?)?;
    out.set_item("cumulative_fare", f64_bytes(py, &cumulative_fare)?)?;
    if osm_link_ids {
        let [a, b, c, e] = links;
        out.set_item("osm_id_list", a)?;
        out.set_item("edge_id_list", b)?;
        out.set_item("board_stop_id", c)?;
        out.set_item("alight_stop_id", e)?;
    }
    if road_features {
        let [toll, ferry, unpaved] = metres;
        out.set_item("toll_distance", toll)?;
        out.set_item("ferry_distance", ferry)?;
        out.set_item("unpaved_distance", unpaved)?;
        out.set_item("not_avoided", not_avoided)?;
    }
    if ride_details {
        let columns = PyDict::new(py);
        ride.set(&columns)?;
        out.set_item("ride", columns)?;
    }
    Ok(out)
}
