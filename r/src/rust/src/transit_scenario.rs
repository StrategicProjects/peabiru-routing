//! Bindings of `apply_transit_scenario()` and `transit_scenario_summary()`.
//! The R code checks the modifications and hands them as columns, one
//! element per modification; the network that comes back is a new one.

use super::{err, network, Network};
use extendr_api::prelude::*;
use extendr_api::Result;
use peabiru_core::{
    apply_transit_scenario, transit_scenario_summary, TransitChange, TransitModification,
};

/// R's `NA_integer_`.
const NA_INT: i32 = i32::MIN;

fn text(x: &Rstr) -> Option<String> {
    (!x.is_na()).then(|| <str>::to_owned(x))
}

/// The network of `ptr` with the modifications applied, as a new network.
/// `kind` is `"scale_frequency"`, `"remove_trips"` or `"adjust_speed"`;
/// `route_id`, `pattern` and `trip_id` are lists of vectors (empty for
/// every pattern or trip); `direction_id`, `start` and `end` (seconds)
/// are `NA` when not given, and so are `factor` and the stops of the
/// stretch of a speed change.
/// @noRd
#[extendr]
#[allow(clippy::too_many_arguments)]
fn rs_apply_transit_scenario(
    ptr: Robj,
    kind: Strings,
    route_id: List,
    direction_id: &[i32],
    pattern: List,
    trip_id: List,
    start: &[i32],
    end: &[i32],
    factor: &[f64],
    from_stop_id: Strings,
    to_stop_id: Strings,
) -> Result<Robj> {
    let n = network(&ptr)?;
    let count = kind.len();
    let lengths = [
        route_id.len(),
        direction_id.len(),
        pattern.len(),
        trip_id.len(),
        start.len(),
        end.len(),
        factor.len(),
        from_stop_id.len(),
        to_stop_id.len(),
    ];
    if lengths.iter().any(|&l| l != count) {
        return Err(err("the columns of the modifications differ in length"));
    }
    let strings = |x: &Robj, what: &str| -> Result<Vec<String>> {
        x.as_string_vector()
            .ok_or_else(|| err(format!("{what} must be a character vector")))
    };
    let mut modifications = Vec::with_capacity(count);
    for i in 0..count {
        let name = kind.elt(i);
        let change = match &*name {
            "scale_frequency" => TransitChange::ScaleFrequency { factor: factor[i] },
            "remove_trips" => TransitChange::RemoveTrips,
            "adjust_speed" => TransitChange::AdjustSpeed {
                factor: factor[i],
                from_stop_id: text(&from_stop_id.elt(i)),
                to_stop_id: text(&to_stop_id.elt(i)),
            },
            other => return Err(err(format!("unknown modification '{other}'"))),
        };
        let mut m = TransitModification::new(change, strings(&route_id[i], "route_id")?);
        m.direction_id = match direction_id[i] {
            NA_INT => None,
            d => Some(u8::try_from(d).map_err(|_| err("direction_id must be 0 or 1"))?),
        };
        m.patterns = pattern[i]
            .as_integer_vector()
            .ok_or_else(|| err("pattern must be an integer vector"))?
            .into_iter()
            .map(|p| u32::try_from(p).map_err(|_| err("pattern must not be negative")))
            .collect::<Result<_>>()?;
        m.trip_ids = strings(&trip_id[i], "trip_id")?;
        m.start = (start[i] != NA_INT).then_some(start[i]);
        m.end = (end[i] != NA_INT).then_some(end[i]);
        modifications.push(m);
    }
    let net = apply_transit_scenario(&n.net, &modifications).map_err(err)?;
    Ok(ExternalPtr::new(Network { net }).into())
}

/// The table of `transit_scenario_summary()` as a list of columns (`kind`
/// is the column `type`).
/// @noRd
#[extendr]
fn rs_transit_scenario_summary(ptr: Robj) -> Result<Robj> {
    let s = transit_scenario_summary(&network(&ptr)?.net);
    let int = |v: &[u32]| v.iter().map(|&x| x as i32).collect::<Vec<_>>();
    let count = |v: &[u64]| v.iter().map(|&x| x as f64).collect::<Vec<_>>();
    Ok(list!(
        modification = int(&s.modification),
        kind = s.kind.clone(),
        route_id = s.route_id.clone(),
        factor = s.factor.clone(),
        patterns = int(&s.patterns),
        trips_before = int(&s.trips_before),
        trips_after = int(&s.trips_after),
        departures_before = count(&s.departures_before),
        departures_after = count(&s.departures_after)
    )
    .into())
}

extendr_module! {
    mod transit_scenario;
    fn rs_apply_transit_scenario;
    fn rs_transit_scenario_summary;
}
