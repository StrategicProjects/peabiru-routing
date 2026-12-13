//! Bindings of `applyTransitScenario()` and `transitScenarioSummary()`.
//! The JavaScript side checks the modifications; the network that comes
//! back is a new one.

use super::{err, f64_array, i32_array, route_err, strings, Network};
use js_sys::Array;
use peabiru_core::unstable::ModificationFields;
use peabiru_core::{
    apply_transit_scenario as apply_core, transit_scenario_summary as summary_core,
};
use wasm_bindgen::prelude::*;

fn text(x: &JsValue, what: &str) -> Result<String, JsError> {
    x.as_string()
        .ok_or_else(|| err(format!("{what} must be a string")))
}

/// A text, or `None` for `""`.
fn some_text(x: &JsValue, what: &str) -> Result<Option<String>, JsError> {
    Ok(Some(text(x, what)?).filter(|s| !s.is_empty()))
}

fn texts(x: &JsValue, what: &str) -> Result<Vec<String>, JsError> {
    Array::from(x).iter().map(|v| text(&v, what)).collect()
}

fn number(x: &JsValue, what: &str) -> Result<f64, JsError> {
    x.as_f64()
        .ok_or_else(|| err(format!("{what} must be a number")))
}

fn numbers(x: &JsValue, what: &str) -> Result<Vec<f64>, JsError> {
    Array::from(x).iter().map(|v| number(&v, what)).collect()
}

fn wholes(x: &JsValue, what: &str) -> Result<Vec<i32>, JsError> {
    Ok(numbers(x, what)?.into_iter().map(|v| v as i32).collect())
}

/// A number, or `None` for NaN.
fn some_number(x: &JsValue, what: &str) -> Result<Option<f64>, JsError> {
    Ok(Some(number(x, what)?).filter(|v| !v.is_nan()))
}

/// A whole number, or `None` for NaN.
fn whole(x: &JsValue, what: &str) -> Result<Option<i32>, JsError> {
    Ok(some_number(x, what)?.map(|v| v as i32))
}

/// `network` with the modifications applied, as a new network. Each
/// modification is an array: its type, the routes, `direction_id` (NaN
/// for none), the patterns and the trips (empty for all), `start` and
/// `end` in seconds (NaN for none), the factor (NaN for none), the stops
/// of a stretch (`""` for none); then, for new stops, new routes and
/// trips sent another way, the stop ids, the latitudes, longitudes and
/// names (`""` for none) of new stops, the starts, ends and headways of
/// the periods, the speed (NaN for none), the times (`null` for none),
/// the dwell (NaN for none), the mode, the short name and the service
/// (`""` for none).
#[wasm_bindgen]
pub fn apply_transit_scenario(network: &Network, modifications: Array) -> Result<Network, JsError> {
    let mut list = Vec::with_capacity(modifications.length() as usize);
    for m in modifications.iter() {
        let m = Array::from(&m);
        let times = m.get(18);
        let fields = ModificationFields {
            kind: text(&m.get(0), "the type")?,
            route_ids: texts(&m.get(1), "routeId")?,
            direction_id: whole(&m.get(2), "directionId")?.map(|d| d as u8),
            patterns: numbers(&m.get(3), "pattern")?
                .into_iter()
                .map(|p| p as u32)
                .collect(),
            trip_ids: texts(&m.get(4), "tripId")?,
            start: whole(&m.get(5), "start")?,
            end: whole(&m.get(6), "end")?,
            factor: some_number(&m.get(7), "factor")?,
            from_stop_id: some_text(&m.get(8), "a stop id")?,
            to_stop_id: some_text(&m.get(9), "a stop id")?,
            stop_ids: texts(&m.get(10), "a stop id")?,
            stop_lat: numbers(&m.get(11), "lat")?,
            stop_lon: numbers(&m.get(12), "lon")?,
            stop_names: texts(&m.get(13), "a stop name")?
                .into_iter()
                .map(|s| Some(s).filter(|s| !s.is_empty()))
                .collect(),
            headway_start: wholes(&m.get(14), "start")?,
            headway_end: wholes(&m.get(15), "end")?,
            headway: wholes(&m.get(16), "headway")?,
            speed: some_number(&m.get(17), "speed")?,
            times: if times.is_null() || times.is_undefined() {
                None
            } else {
                Some(wholes(&times, "times")?)
            },
            dwell: whole(&m.get(19), "dwell")?,
            mode: some_text(&m.get(20), "mode")?,
            route_short_name: some_text(&m.get(21), "routeShortName")?,
            service_id: some_text(&m.get(22), "serviceId")?,
        };
        list.push(fields.modification().map_err(err)?);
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
        int(&s.stops_added),
        int(&s.trips_before),
        int(&s.trips_after),
        count(&s.departures_before),
        count(&s.departures_after),
    ]
    .into_iter()
    .collect()
}
