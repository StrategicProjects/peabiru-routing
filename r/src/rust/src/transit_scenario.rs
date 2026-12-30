//! Bindings of `apply_transit_scenario()` and `transit_scenario_summary()`.
//! The R code checks the modifications and hands each as a named list of
//! plain vectors; the network that comes back is a new one.

use super::{err, network, Network};
use extendr_api::prelude::*;
use extendr_api::Result;
use peabiru_core::unstable::ModificationFields;
use peabiru_core::{apply_transit_scenario, transit_scenario_summary};

/// R's `NA_integer_`.
const NA_INT: i32 = i32::MIN;

/// The elements of one modification, by name.
struct Fields<'a>(&'a List);

impl Fields<'_> {
    fn get(&self, name: &str) -> Option<Robj> {
        self.0
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value)
            .filter(|value| !value.is_null())
    }

    /// A character vector, `NA` as `None`; empty when not given.
    fn texts(&self, name: &str) -> Result<Vec<Option<String>>> {
        let Some(value) = self.get(name) else {
            return Ok(Vec::new());
        };
        let strings = Strings::try_from(value)
            .map_err(|_| err(format!("{name} must be a character vector")))?;
        Ok(super::rstrs(&strings)
            .iter()
            .map(|x| (!x.is_na()).then(|| <str>::to_owned(x)))
            .collect())
    }

    /// A character vector without `NA`.
    fn ids(&self, name: &str) -> Result<Vec<String>> {
        self.texts(name)?
            .into_iter()
            .map(|x| x.ok_or_else(|| err(format!("{name} must not have NA"))))
            .collect()
    }

    fn text(&self, name: &str) -> Result<Option<String>> {
        Ok(self.texts(name)?.into_iter().next().flatten())
    }

    /// An integer vector, as given (`NA` included); `None` when not given.
    fn ints(&self, name: &str) -> Result<Option<Vec<i32>>> {
        self.get(name)
            .map(|value| {
                value
                    .as_integer_vector()
                    .ok_or_else(|| err(format!("{name} must be an integer vector")))
            })
            .transpose()
    }

    /// The whole numbers of an integer vector without `NA`.
    fn whole(&self, name: &str) -> Result<Vec<i32>> {
        let values = self.ints(name)?.unwrap_or_default();
        if values.contains(&NA_INT) {
            return Err(err(format!("{name} must not have NA")));
        }
        Ok(values)
    }

    fn int(&self, name: &str) -> Result<Option<i32>> {
        Ok(self
            .ints(name)?
            .and_then(|v| v.first().copied())
            .filter(|&x| x != NA_INT))
    }

    fn reals(&self, name: &str) -> Result<Vec<f64>> {
        match self.get(name) {
            None => Ok(Vec::new()),
            Some(value) => value
                .as_real_vector()
                .ok_or_else(|| err(format!("{name} must be a numeric vector"))),
        }
    }

    fn real(&self, name: &str) -> Result<Option<f64>> {
        Ok(self.reals(name)?.first().copied().filter(|x| !x.is_nan()))
    }
}

/// The network of `ptr` with the modifications applied, as a new network.
/// Each modification is a named list: `type`, `route_id`, `direction_id`,
/// `pattern`, `trip_id`, `start` and `end` (seconds), `factor`,
/// `from_stop_id`, `to_stop_id`, and for new stops, new routes and trips
/// sent another way `stop_id`, `stop_lat`, `stop_lon`, `stop_name`,
/// `headway_start`, `headway_end`, `headway`, `speed`, `times`, `dwell`,
/// `mode`, `route_short_name` and `service_id`. What a type does not take
/// is `NA`, empty or absent.
/// @noRd
#[extendr]
#[allow(clippy::field_reassign_with_default)]
fn rs_apply_transit_scenario(ptr: Robj, modifications: List) -> Result<Robj> {
    let n = network(&ptr)?;
    let mut list = Vec::with_capacity(modifications.len());
    for item in modifications.values() {
        let item = List::try_from(item).map_err(|_| err("a modification must be a named list"))?;
        let f = Fields(&item);
        let mut m = ModificationFields::default();
        m.kind = f
            .text("type")?
            .ok_or_else(|| err("a modification must have a type"))?;
        m.route_ids = f.ids("route_id")?;
        m.direction_id = f
            .int("direction_id")?
            .map(|d| u8::try_from(d).map_err(|_| err("direction_id must be 0 or 1")))
            .transpose()?;
        m.patterns = f
            .whole("pattern")?
            .into_iter()
            .map(|p| u32::try_from(p).map_err(|_| err("pattern must not be negative")))
            .collect::<Result<_>>()?;
        m.trip_ids = f.ids("trip_id")?;
        m.start = f.int("start")?;
        m.end = f.int("end")?;
        m.factor = f.real("factor")?;
        m.from_stop_id = f.text("from_stop_id")?;
        m.to_stop_id = f.text("to_stop_id")?;
        m.stop_ids = f.ids("stop_id")?;
        m.stop_lat = f.reals("stop_lat")?;
        m.stop_lon = f.reals("stop_lon")?;
        m.stop_names = f.texts("stop_name")?;
        m.headway_start = f.whole("headway_start")?;
        m.headway_end = f.whole("headway_end")?;
        m.headway = f.whole("headway")?;
        m.speed = f.real("speed")?;
        m.times = match f.ints("times")? {
            None => None,
            Some(_) => Some(f.whole("times")?),
        };
        m.dwell = f.int("dwell")?;
        m.mode = f.text("mode")?;
        m.route_short_name = f.text("route_short_name")?;
        m.service_id = f.text("service_id")?;
        list.push(m.modification().map_err(err)?);
    }
    let net = apply_transit_scenario(&n.net, &list).map_err(err)?;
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
        stops_added = int(&s.stops_added),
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
