//! `driving_directions()`: the core's maneuvers as flat columns, one
//! element per maneuver, or the JSON text of each pair in the format of
//! OSRM's route answer.

use super::{f64_bytes, i32_bytes, interruptible, points, value_err, Network};
use peabiru_core::{
    driving_directions as driving_directions_core, osrm_route, DrivingParams, DrivingSide,
    Maneuver, OsrmGeometry, OsrmParams, RoadFeature,
};
use pyo3::prelude::*;
use pyo3::types::PyDict;

/// The parameters of the OSRM view from the names of a geometry format and
/// of a side of the road.
pub(crate) fn osrm_params(geometry: &str, driving_side: &str) -> PyResult<OsrmParams> {
    let mut p = OsrmParams::default();
    p.geometry = *OsrmGeometry::ALL
        .iter()
        .find(|g| g.name() == geometry)
        .ok_or_else(|| value_err(format!("unknown geometry {geometry:?}")))?;
    p.driving_side = *DrivingSide::ALL
        .iter()
        .find(|s| s.name() == driving_side)
        .ok_or_else(|| value_err(format!("unknown driving_side {driving_side:?}")))?;
    Ok(p)
}

/// What to avoid, from the names `toll`, `ferry` and `unpaved`.
pub(crate) fn avoid_of(names: &[String]) -> PyResult<Vec<RoadFeature>> {
    let feature = |name: &String| {
        let mut all = RoadFeature::ALL.iter().copied();
        all.find(|f| f.name() == name)
            .ok_or_else(|| value_err(format!("unknown road feature {name:?}")))
    };
    names.iter().map(feature).collect()
}

/// The maneuvers of the car trip from `origins[i]` to `destinations[i]` as a
/// dict of columns: `pair` (0-based), `step`, `distance`, `duration`,
/// `n_points` as int32 bytes, `lon`, `lat`, `x`, `y` as float64 bytes
/// (`x`, `y` are the lines' points, `n_points` per maneuver; the three empty
/// with `drop_geometry`), and `type`, `modifier`, `exit`, `name`, `ref`,
/// `destination`, `destination_ref`, `junction_ref`, `bearing_before`,
/// `bearing_after` as lists, `None` where a maneuver has no value; on a
/// network with road features also `toll_distance`, `ferry_distance` and
/// `unpaved_distance` as int32 bytes and `not_avoided` as a list. `avoid` has
/// what the trips keep off, by name. With
/// `osrm` (`(geometry, driving_side)`), instead, `osrm`: a list of the JSON
/// text of every pair, those without a trip included.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub(crate) fn driving_directions<'py>(
    py: Python<'py>,
    network: &Bound<'py, Network>,
    olat: &[u8],
    olon: &[u8],
    dlat: &[u8],
    dlon: &[u8],
    departure_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    n_threads: usize,
    drop_geometry: bool,
    scenario: Option<Bound<'py, PyDict>>,
    osrm: Option<(String, String)>,
    avoid: Vec<String>,
) -> PyResult<Bound<'py, PyDict>> {
    let n = network.get();
    let osrm = osrm.map(|(g, s)| osrm_params(&g, &s)).transpose()?;
    let (o, d) = (points(olat, olon)?, points(dlat, dlon)?);
    let mut p = DrivingParams::default();
    p.departure_time = departure_time;
    p.max_car_time = max_car_time;
    p.max_trip_duration = max_trip_duration;
    p.walk_speed = walk_speed;
    p.scenario = crate::scenario::scenario_of(scenario.as_ref())?;
    p.drop_geometry = drop_geometry;
    p.avoid = avoid_of(&avoid)?;
    p.n_threads = n_threads;
    let res = interruptible(py, &p.cancel, || {
        driving_directions_core(&n.net, &o, &d, &p)
    })?;
    let out = PyDict::new(py);
    if let Some(p) = osrm {
        let texts = py
            .detach(|| {
                res.iter()
                    .map(|rows| osrm_route(rows, &p))
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(value_err)?;
        out.set_item("osrm", texts)?;
        return Ok(out);
    }
    let rows: Vec<&Maneuver> = res.iter().flatten().collect();
    let pair: Vec<i32> = rows.iter().map(|m| m.pair as i32).collect();
    out.set_item("pair", i32_bytes(py, &pair)?)?;
    maneuver_columns(py, &n.net, &out, &rows, drop_geometry)?;
    Ok(out)
}

/// Add the columns of maneuvers of `net` from `step` on, those of the road
/// features when it has them, and their lines as `n_points`, `x` and `y`, these three empty with `drop_geometry`.
pub(crate) fn maneuver_columns(
    py: Python<'_>,
    net: &peabiru_core::Network,
    out: &Bound<'_, PyDict>,
    rows: &[&Maneuver],
    drop_geometry: bool,
) -> PyResult<()> {
    let int = |f: fn(&Maneuver) -> i32| -> Vec<i32> { rows.iter().map(|m| f(m)).collect() };
    let num = |f: fn(&Maneuver) -> f64| -> Vec<f64> { rows.iter().map(|m| f(m)).collect() };
    for (name, v) in [
        ("step", int(|m| m.step as i32)),
        ("distance", int(|m| m.distance)),
        ("duration", int(|m| m.duration)),
    ] {
        out.set_item(name, i32_bytes(py, &v)?)?;
    }
    out.set_item("lon", f64_bytes(py, &num(|m| m.lon))?)?;
    out.set_item("lat", f64_bytes(py, &num(|m| m.lat))?)?;
    type Text = fn(&Maneuver) -> Option<&str>;
    let texts: [(&str, Text); 7] = [
        ("type", |m| Some(m.r#type.name())),
        ("modifier", |m| m.modifier.map(|w| w.name())),
        ("name", |m| m.name.as_deref()),
        ("ref", |m| m.r#ref.as_deref()),
        ("destination", |m| m.destination.as_deref()),
        ("destination_ref", |m| m.destination_ref.as_deref()),
        ("junction_ref", |m| m.junction_ref.as_deref()),
    ];
    for (name, f) in texts {
        out.set_item(name, rows.iter().map(|m| f(m)).collect::<Vec<_>>())?;
    }
    out.set_item("exit", rows.iter().map(|m| m.exit).collect::<Vec<_>>())?;
    let bearing = |f: fn(&Maneuver) -> Option<i32>| -> Vec<Option<i32>> {
        rows.iter().map(|m| f(m)).collect()
    };
    out.set_item("bearing_before", bearing(|m| m.bearing_before))?;
    out.set_item("bearing_after", bearing(|m| m.bearing_after))?;
    if net.has_road_features() {
        for (name, v) in [
            ("toll_distance", int(|m| m.toll_distance.unwrap_or(0))),
            ("ferry_distance", int(|m| m.ferry_distance.unwrap_or(0))),
            ("unpaved_distance", int(|m| m.unpaved_distance.unwrap_or(0))),
        ] {
            out.set_item(name, i32_bytes(py, &v)?)?;
        }
        let left = rows.iter().map(|m| RoadFeature::names(&m.not_avoided));
        out.set_item("not_avoided", left.collect::<Vec<_>>())?;
    }
    // the lines are empty with drop_geometry
    let (mut n_points, mut x, mut y) = (Vec::new(), Vec::new(), Vec::new());
    for m in rows.iter().filter(|_| !drop_geometry) {
        n_points.push(m.geometry.len() as i32);
        for c in &m.geometry {
            x.push(c[0]);
            y.push(c[1]);
        }
    }
    out.set_item("n_points", i32_bytes(py, &n_points)?)?;
    out.set_item("x", f64_bytes(py, &x)?)?;
    out.set_item("y", f64_bytes(py, &y)?)
}
