//! Bindings of `applyTransitScenario()` and `transitScenarioSummary()`.
//! The JavaScript side checks the modifications; the network that comes
//! back is a new one.

use super::{err, f64_array, i32_array, route_err, strings, Network};
use js_sys::Array;
use peabiru_core::{
    apply_transit_scenario as apply_core, transit_scenario_summary as summary_core, TransitChange,
    TransitModification,
};
use wasm_bindgen::prelude::*;

fn text(x: &JsValue, what: &str) -> Result<String, JsError> {
    x.as_string()
        .ok_or_else(|| err(format!("{what} must be a string")))
}

fn texts(x: &JsValue, what: &str) -> Result<Vec<String>, JsError> {
    Array::from(x).iter().map(|v| text(&v, what)).collect()
}

fn number(x: &JsValue, what: &str) -> Result<f64, JsError> {
    x.as_f64()
        .ok_or_else(|| err(format!("{what} must be a number")))
}

/// A whole number, or `None` for NaN.
fn whole(x: &JsValue, what: &str) -> Result<Option<i32>, JsError> {
    let v = number(x, what)?;
    Ok((!v.is_nan()).then_some(v as i32))
}

/// `network` with the modifications applied, as a new network. Each
/// modification is an array: its kind (`"scale_frequency"`,
/// `"remove_trips"` or `"adjust_speed"`), the routes, `direction_id` (NaN
/// for none), the patterns and the trips (empty for all), `start` and
/// `end` in seconds (NaN for none), the factor (NaN for none) and the
/// stops of the stretch of a speed change (`""` for none).
#[wasm_bindgen]
pub fn apply_transit_scenario(network: &Network, modifications: Array) -> Result<Network, JsError> {
    let mut list = Vec::with_capacity(modifications.length() as usize);
    for m in modifications.iter() {
        let m = Array::from(&m);
        let kind = text(&m.get(0), "the type")?;
        let factor = number(&m.get(7), "factor")?;
        let stop = |i: u32| -> Result<Option<String>, JsError> {
            Ok(Some(text(&m.get(i), "a stop id")?).filter(|s| !s.is_empty()))
        };
        let change = match kind.as_str() {
            "scale_frequency" => TransitChange::ScaleFrequency { factor },
            "remove_trips" => TransitChange::RemoveTrips,
            "adjust_speed" => TransitChange::AdjustSpeed {
                factor,
                from_stop_id: stop(8)?,
                to_stop_id: stop(9)?,
            },
            other => return Err(err(format!("unknown modification '{other}'"))),
        };
        let mut md = TransitModification::new(change, texts(&m.get(1), "routeId")?);
        md.direction_id = whole(&m.get(2), "directionId")?.map(|d| d as u8);
        md.patterns = Array::from(&m.get(3))
            .iter()
            .map(|p| Ok(number(&p, "pattern")? as u32))
            .collect::<Result<_, JsError>>()?;
        md.trip_ids = texts(&m.get(4), "tripId")?;
        md.start = whole(&m.get(5), "start")?;
        md.end = whole(&m.get(6), "end")?;
        list.push(md);
    }
    let net = apply_core(&network.net, &list).map_err(route_err)?;
    Ok(Network { net })
}

/// The table of `transitScenarioSummary()` as an array of columns in the
/// order of the table: whole numbers as Int32Array, `factor` and the
/// departures as Float64Array (`factor` NaN where there is none), text as
/// arrays.
#[wasm_bindgen]
pub fn transit_scenario_summary(network: &Network) -> Array {
    let s = summary_core(&network.net);
    let int = |v: &[u32]| i32_array(&v.iter().map(|&x| x as i32).collect::<Vec<_>>());
    let count = |v: &[u64]| f64_array(&v.iter().map(|&x| x as f64).collect::<Vec<_>>());
    [
        int(&s.modification),
        strings(&s.kind),
        strings(&s.route_id),
        f64_array(
            &s.factor
                .iter()
                .map(|x| x.unwrap_or(f64::NAN))
                .collect::<Vec<_>>(),
        ),
        int(&s.patterns),
        int(&s.trips_before),
        int(&s.trips_after),
        count(&s.departures_before),
        count(&s.departures_after),
    ]
    .into_iter()
    .collect()
}
