//! Bindings of `apply_transit_scenario()` and `transit_scenario_summary()`.
//! The Python code checks the modifications; the network that comes back
//! is a new one.

use super::{f64_bytes, i32_bytes, value_err, Network};
use peabiru_core::{
    apply_transit_scenario as apply_core, transit_scenario_summary as summary_core, TransitChange,
    TransitModification,
};
use pyo3::prelude::*;
use pyo3::types::PyDict;

/// One modification: its kind (`"scale_frequency"`, `"remove_trips"` or
/// `"adjust_speed"`), the routes, `direction_id`, the patterns and the
/// trips (empty for all), `start` and `end` in seconds, the factor and the
/// stops of the stretch of a speed change.
type Modification = (
    String,
    Vec<String>,
    Option<u8>,
    Vec<u32>,
    Vec<String>,
    Option<i32>,
    Option<i32>,
    Option<f64>,
    Option<String>,
    Option<String>,
);

/// `network` with the modifications applied, as a new network.
#[pyfunction]
fn apply_transit_scenario(
    py: Python<'_>,
    network: &Network,
    modifications: Vec<Modification>,
) -> PyResult<Network> {
    let mut list = Vec::with_capacity(modifications.len());
    for (kind, routes, direction_id, patterns, trip_ids, start, end, factor, from, to) in
        modifications
    {
        let factor = || factor.ok_or_else(|| value_err(format!("{kind} needs a factor")));
        let change = match kind.as_str() {
            "scale_frequency" => TransitChange::ScaleFrequency { factor: factor()? },
            "remove_trips" => TransitChange::RemoveTrips,
            "adjust_speed" => TransitChange::AdjustSpeed {
                factor: factor()?,
                from_stop_id: from,
                to_stop_id: to,
            },
            other => return Err(value_err(format!("unknown modification '{other}'"))),
        };
        let mut m = TransitModification::new(change, routes);
        m.direction_id = direction_id;
        m.patterns = patterns;
        m.trip_ids = trip_ids;
        m.start = start;
        m.end = end;
        list.push(m);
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
