//! `driving_directions()`: the core's maneuvers as plain vectors, one
//! element per maneuver, or the JSON text of each pair in the format of
//! OSRM's route answer.

use super::{err, interruptible, network, points, Outcome};
use extendr_api::prelude::*;
use extendr_api::Result;
use peabiru_core::{
    driving_directions, osrm_route, DrivingParams, DrivingSide, Maneuver, OsrmGeometry, OsrmParams,
    RoadFeature,
};

/// The parameters of the OSRM view from the names of a geometry format and
/// of a side of the road.
pub(crate) fn osrm_params(geometry: &str, driving_side: &str) -> Result<OsrmParams> {
    let mut p = OsrmParams::default();
    p.geometry = *OsrmGeometry::ALL
        .iter()
        .find(|g| g.name() == geometry)
        .ok_or_else(|| err(format!("unknown geometry {geometry:?}")))?;
    p.driving_side = *DrivingSide::ALL
        .iter()
        .find(|s| s.name() == driving_side)
        .ok_or_else(|| err(format!("unknown driving_side {driving_side:?}")))?;
    Ok(p)
}

/// What to avoid, from the names `"toll"`, `"ferry"` and `"unpaved"` (`NULL`
/// for nothing).
pub(crate) fn avoid_of(names: &Robj) -> Result<Vec<RoadFeature>> {
    let names = names.as_str_vector().unwrap_or_default();
    let feature = |name: &&str| {
        let mut all = RoadFeature::ALL.iter().copied();
        all.find(|f| f.name() == *name)
            .ok_or_else(|| err(format!("unknown road feature {name:?}")))
    };
    names.iter().map(feature).collect()
}

/// The maneuvers of the car trip from `origins[i]` to `destinations[i]`, as
/// `list(pair, step, type, modifier, exit, name, ref, destination,
/// destination_ref, junction_ref, distance, duration, bearing_before,
/// bearing_after, lon, lat, n_points, x, y)`: `pair` 1-based, `NA` where a
/// maneuver has no value, and the line of each as `n_points` and flat `x`,
/// `y` (these three empty with `drop_geometry`), and before them, on a
/// network with road features, `toll_distance`, `ferry_distance`,
/// `unpaved_distance` and `not_avoided`. `avoid` has what the trips keep
/// off, by name, or is `NULL`. With `osrm` (`c(geometry, driving_side)`, else `NULL`), instead, a character vector
/// with the JSON text of every pair, those without a trip included.
/// @noRd
#[extendr]
#[allow(clippy::too_many_arguments)]
fn rs_driving_directions(
    ptr: Robj,
    olat: &[f64],
    olon: &[f64],
    dlat: &[f64],
    dlon: &[f64],
    departure_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    n_threads: i32,
    drop_geometry: bool,
    scenario: Robj,
    osrm: Robj,
    avoid: Robj,
) -> Result<Robj> {
    let n = network(&ptr)?;
    let osrm = match osrm.as_str_vector().as_deref() {
        Some([geometry, driving_side]) => Some(osrm_params(geometry, driving_side)?),
        Some(_) => return Err(err("osrm must be NULL or c(geometry, driving_side)")),
        None => None,
    };
    let mut p = DrivingParams::default();
    p.departure_time = departure_time;
    p.max_car_time = max_car_time;
    p.max_trip_duration = max_trip_duration;
    p.walk_speed = walk_speed;
    p.scenario = crate::scenario::scenario_of(&scenario)?;
    p.drop_geometry = drop_geometry;
    p.avoid = avoid_of(&avoid)?;
    p.n_threads = n_threads.max(0) as usize;
    let (o, d) = (points(olat, olon), points(dlat, dlon));
    let res = match interruptible(&p.cancel, || driving_directions(&n.net, &o, &d, &p))? {
        Outcome::Done(v) => v,
        Outcome::Stopped(cond) => return super::stopped(cond),
    };
    if let Some(p) = osrm {
        let texts: Vec<String> = res
            .iter()
            .map(|rows| osrm_route(rows, &p).map_err(err))
            .collect::<Result<_>>()?;
        return Ok(texts.into());
    }
    let rows: Vec<&Maneuver> = res.iter().flatten().collect();
    let pair: Vec<i32> = rows.iter().map(|m| m.pair as i32 + 1).collect();
    let mut columns = vec![("pair", pair.into())];
    columns.extend(maneuver_columns(&n.net, &rows, drop_geometry));
    Ok(List::from_pairs(columns).into())
}

/// The columns of maneuvers of `net` from `step` on, those of the road
/// features when it has them, and their lines as `n_points` and flat `x`,
/// `y`, these three empty with `drop_geometry`.
pub(crate) fn maneuver_columns(
    net: &peabiru_core::Network,
    rows: &[&Maneuver],
    drop_geometry: bool,
) -> Vec<(&'static str, Robj)> {
    let int =
        |f: fn(&Maneuver) -> i32| -> Robj { rows.iter().map(|m| f(m)).collect::<Vec<_>>().into() };
    let opt_int = |f: fn(&Maneuver) -> Option<i32>| -> Robj {
        rows.iter().map(|m| f(m)).collect::<Vec<_>>().into()
    };
    let num =
        |f: fn(&Maneuver) -> f64| -> Robj { rows.iter().map(|m| f(m)).collect::<Vec<_>>().into() };
    let text = |f: fn(&Maneuver) -> Option<&str>| -> Robj {
        rows.iter()
            .map(|m| f(m).map(str::to_owned))
            .collect::<Vec<Option<String>>>()
            .into()
    };
    let line = |k: usize| -> Robj {
        rows.iter()
            .filter(|_| !drop_geometry)
            .flat_map(|m| m.geometry.iter().map(move |c| c[k]))
            .collect::<Vec<f64>>()
            .into()
    };
    let n_points: Vec<i32> = rows
        .iter()
        .filter(|_| !drop_geometry)
        .map(|m| m.geometry.len() as i32)
        .collect();
    let mut columns = vec![
        ("step", int(|m| m.step as i32)),
        ("type", text(|m| Some(m.r#type.name()))),
        ("modifier", text(|m| m.modifier.map(|w| w.name()))),
        ("exit", opt_int(|m| m.exit.map(|e| e as i32))),
        ("name", text(|m| m.name.as_deref())),
        ("ref", text(|m| m.r#ref.as_deref())),
        ("destination", text(|m| m.destination.as_deref())),
        ("destination_ref", text(|m| m.destination_ref.as_deref())),
        ("junction_ref", text(|m| m.junction_ref.as_deref())),
        ("distance", int(|m| m.distance)),
        ("duration", int(|m| m.duration)),
        ("bearing_before", opt_int(|m| m.bearing_before)),
        ("bearing_after", opt_int(|m| m.bearing_after)),
        ("lon", num(|m| m.lon)),
        ("lat", num(|m| m.lat)),
    ];
    if net.has_road_features() {
        let left: Vec<String> = rows
            .iter()
            .map(|m| RoadFeature::names(&m.not_avoided))
            .collect();
        columns.extend([
            ("toll_distance", opt_int(|m| m.toll_distance)),
            ("ferry_distance", opt_int(|m| m.ferry_distance)),
            ("unpaved_distance", opt_int(|m| m.unpaved_distance)),
            ("not_avoided", left.into()),
        ]);
    }
    columns.extend([
        ("n_points", n_points.into()),
        ("x", line(0)),
        ("y", line(1)),
    ]);
    columns
}

extendr_module! {
    mod directions;
    fn rs_driving_directions;
}
