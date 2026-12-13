//! Bindings of `apply_transit_scenario()` and `transit_scenario_summary()`.
//! The Python code checks the modifications; the network that comes back
//! is a new one.

use super::{f64_bytes, i32_bytes, value_err, Network};
use peabiru_core::unstable::ModificationFields;
use peabiru_core::{
    apply_transit_scenario as apply_core, transit_scenario_summary as summary_core,
};
use pyo3::prelude::*;
use pyo3::types::PyDict;

/// The value of `key` in a modification as type `$t`, `None` when
/// absent or `None`.
macro_rules! field {
    ($m:expr, $key:literal, $t:ty) => {
        match $m.get_item($key)? {
            Some(value) if !value.is_none() => Some(value.extract::<$t>()?),
            _ => None,
        }
    };
}

/// `network` with the modifications applied, as a new network. Each
/// modification is a dict: `type`, `route_id`, `direction_id`, `pattern`
/// and `trip_id` (empty for all), `start` and `end` in seconds, `factor`,
/// `from_stop_id`, `to_stop_id`, and for new stops, new routes and trips
/// sent another way `stop_id`, `stop_lat`, `stop_lon`, `stop_name`,
/// `headway_start`, `headway_end`, `headway`, `speed`, `times`, `dwell`,
/// `mode`, `route_short_name` and `service_id`.
#[pyfunction]
fn apply_transit_scenario(
    py: Python<'_>,
    network: &Network,
    modifications: Vec<Bound<'_, PyDict>>,
) -> PyResult<Network> {
    let mut list = Vec::with_capacity(modifications.len());
    for m in &modifications {
        let fields = ModificationFields {
            kind: field!(m, "type", String).unwrap_or_default(),
            route_ids: field!(m, "route_id", Vec<String>).unwrap_or_default(),
            direction_id: field!(m, "direction_id", u8),
            patterns: field!(m, "pattern", Vec<u32>).unwrap_or_default(),
            trip_ids: field!(m, "trip_id", Vec<String>).unwrap_or_default(),
            start: field!(m, "start", i32),
            end: field!(m, "end", i32),
            factor: field!(m, "factor", f64),
            from_stop_id: field!(m, "from_stop_id", String),
            to_stop_id: field!(m, "to_stop_id", String),
            stop_ids: field!(m, "stop_id", Vec<String>).unwrap_or_default(),
            stop_lat: field!(m, "stop_lat", Vec<f64>).unwrap_or_default(),
            stop_lon: field!(m, "stop_lon", Vec<f64>).unwrap_or_default(),
            stop_names: field!(m, "stop_name", Vec<Option<String>>).unwrap_or_default(),
            headway_start: field!(m, "headway_start", Vec<i32>).unwrap_or_default(),
            headway_end: field!(m, "headway_end", Vec<i32>).unwrap_or_default(),
            headway: field!(m, "headway", Vec<i32>).unwrap_or_default(),
            speed: field!(m, "speed", f64),
            times: field!(m, "times", Vec<i32>),
            dwell: field!(m, "dwell", i32),
            mode: field!(m, "mode", String),
            route_short_name: field!(m, "route_short_name", String),
            service_id: field!(m, "service_id", String),
        };
        list.push(fields.modification().map_err(value_err)?);
    }
    py.detach(|| apply_core(&network.net, &list))
        .map(|net| Network { net })
        .map_err(value_err)
}

/// The table of `transit_scenario_summary()` as columns (`factor` NaN
/// where there is none).
#[pyfunction]
fn transit_scenario_summary<'py>(
    py: Python<'py>,
    network: &Network,
) -> PyResult<Bound<'py, PyDict>> {
    let s = summary_core(&network.net);
    let int = |v: &[u32]| i32_bytes(py, &v.iter().map(|&x| x as i32).collect::<Vec<_>>());
    let out = PyDict::new(py);
    out.set_item("modification", int(&s.modification)?)?;
    out.set_item("type", s.kind.clone())?;
    out.set_item("route_id", s.route_id.clone())?;
    out.set_item(
        "factor",
        f64_bytes(
            py,
            &s.factor
                .iter()
                .map(|x| x.unwrap_or(f64::NAN))
                .collect::<Vec<_>>(),
        )?,
    )?;
    out.set_item("patterns", int(&s.patterns)?)?;
    out.set_item("stops_added", int(&s.stops_added)?)?;
    out.set_item("trips_before", int(&s.trips_before)?)?;
    out.set_item("trips_after", int(&s.trips_after)?)?;
    out.set_item("departures_before", s.departures_before.clone())?;
    out.set_item("departures_after", s.departures_after.clone())?;
    Ok(out)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(apply_transit_scenario, m)?)?;
    m.add_function(wrap_pyfunction!(transit_scenario_summary, m)?)?;
    Ok(())
}
