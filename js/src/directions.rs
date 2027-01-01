//! `drivingDirections()`: the core's maneuvers as columns, one element per
//! maneuver, or the JSON text of each pair in the format of OSRM's route
//! answer.

use super::{err, f64_array, i32_array, inspect::opt_strings, points, route_err, strings, Network};
use js_sys::Array;
use peabiru_core::{
    driving_directions as driving_directions_core, osrm_route, DrivingParams, DrivingSide,
    Maneuver, OsrmGeometry, OsrmParams, RoadFeature,
};
use wasm_bindgen::prelude::*;

/// The parameters of the OSRM view from the names of a geometry format and
/// of a side of the road.
pub(crate) fn osrm_params(geometry: &str, driving_side: &str) -> Result<OsrmParams, JsError> {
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

/// What to avoid, from the names `toll`, `ferry` and `unpaved`.
pub(crate) fn avoid_of(names: &[String]) -> Result<Vec<RoadFeature>, JsError> {
    let feature = |name: &String| {
        let mut all = RoadFeature::ALL.iter().copied();
        all.find(|f| f.name() == name)
            .ok_or_else(|| err(format!("unknown road feature {name:?}")))
    };
    names.iter().map(feature).collect()
}

/// The maneuvers of the car trip from `o[i]` to `d[i]` as an array of
/// columns: `pair` (0-based), `step`, `exit` (0 where there is none),
/// `distance`, `duration`, `bearing_before`, `bearing_after` (-1 where there
/// is none), `n_points` (Int32Array), `lon`, `lat`, `x` (longitude), `y`
/// (latitude) (Float64Array), `type`, `modifier`, `name`, `ref`,
/// `destination`, `destination_ref`, `junction_ref` (arrays, null where
/// missing) and, on a network with road features, `toll_distance`,
/// `ferry_distance`, `unpaved_distance` (Int32Array) and `not_avoided` (an
/// array). The lines' points are `x`, `y`, `n_points` per maneuver (none
/// with `drop_geometry`). `avoid` has what the trips keep off, by name. With `osrm_geometry`, instead, an array with the
/// JSON text of every pair, those without a trip included.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn driving_directions(
    network: &Network,
    olat: &[f64],
    olon: &[f64],
    dlat: &[f64],
    dlon: &[f64],
    departure_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    drop_geometry: bool,
    scenario: JsValue,
    osrm_geometry: Option<String>,
    driving_side: &str,
    avoid: Vec<String>,
) -> Result<JsValue, JsError> {
    let (o, d) = (points(olat, olon)?, points(dlat, dlon)?);
    let mut p = DrivingParams::default();
    p.departure_time = departure_time;
    p.max_car_time = max_car_time;
    p.max_trip_duration = max_trip_duration;
    p.walk_speed = walk_speed;
    p.scenario = crate::scenario::scenario_of(&scenario)?;
    p.drop_geometry = drop_geometry;
    p.avoid = avoid_of(&avoid)?;
    p.n_threads = 1;
    let res = driving_directions_core(&network.net, &o, &d, &p).map_err(route_err)?;
    if let Some(geometry) = osrm_geometry {
        let p = osrm_params(&geometry, driving_side)?;
        let texts: Vec<String> = res
            .iter()
            .map(|rows| osrm_route(rows, &p))
            .collect::<Result<_, _>>()
            .map_err(route_err)?;
        return Ok(strings(&texts));
    }
    let rows: Vec<&Maneuver> = res.iter().flatten().collect();
    let pair: Vec<i32> = rows.iter().map(|m| m.pair as i32).collect();
    let columns = [i32_array(&pair)].into_iter();
    Ok(columns
        .chain(maneuver_columns(&network.net, &rows))
        .collect::<Array>()
        .into())
}

/// The columns of maneuvers of `net` from `step` on, in the order that
/// [`driving_directions`] gives them.
pub(crate) fn maneuver_columns(net: &peabiru_core::Network, rows: &[&Maneuver]) -> Vec<JsValue> {
    let int = |f: fn(&Maneuver) -> i32| -> JsValue {
        i32_array(&rows.iter().map(|m| f(m)).collect::<Vec<_>>())
    };
    let num = |f: fn(&Maneuver) -> f64| -> JsValue {
        f64_array(&rows.iter().map(|m| f(m)).collect::<Vec<_>>())
    };
    let text = |f: fn(&Maneuver) -> Option<&str>| -> JsValue {
        opt_strings(&rows.iter().map(|m| f(m)).collect::<Vec<_>>())
    };
    let line = |k: usize| -> JsValue {
        let v: Vec<f64> = rows
            .iter()
            .flat_map(|m| m.geometry.iter().map(move |c| c[k]))
            .collect();
        f64_array(&v)
    };
    let mut columns = vec![
        int(|m| m.step as i32),
        int(|m| m.exit.map_or(0, |e| e as i32)),
        int(|m| m.distance),
        int(|m| m.duration),
        int(|m| m.bearing_before.unwrap_or(-1)),
        int(|m| m.bearing_after.unwrap_or(-1)),
        int(|m| m.geometry.len() as i32),
        num(|m| m.lon),
        num(|m| m.lat),
        line(0),
        line(1),
        text(|m| Some(m.r#type.name())),
        text(|m| m.modifier.map(|w| w.name())),
        text(|m| m.name.as_deref()),
        text(|m| m.r#ref.as_deref()),
        text(|m| m.destination.as_deref()),
        text(|m| m.destination_ref.as_deref()),
        text(|m| m.junction_ref.as_deref()),
    ];
    if net.has_road_features() {
        let left = rows.iter().map(|m| RoadFeature::names(&m.not_avoided));
        columns.extend([
            int(|m| m.toll_distance.unwrap_or(0)),
            int(|m| m.ferry_distance.unwrap_or(0)),
            int(|m| m.unpaved_distance.unwrap_or(0)),
            strings(&left.collect::<Vec<_>>()),
        ]);
    }
    columns
}
