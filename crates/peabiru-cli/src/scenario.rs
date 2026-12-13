//! `peabiru scenario` and the scenario file of `--transit-scenario`.

use crate::app::ScenarioCommandArgs;
use crate::common::*;
use peabiru_core::unstable::ModificationFields;
use peabiru_core::TransitModification;
use serde_json::{Map, Value};
use std::path::Path;

/// The keys that choose the trips of a modification.
const SELECTION: [&str; 6] = [
    "route_id",
    "direction_id",
    "pattern",
    "trip_id",
    "start",
    "end",
];

/// The types of modification, each with the keys it takes besides
/// `"type"` (and whether those of [`SELECTION`] are among them).
const TYPES: [(&str, bool, &[&str]); 6] = [
    ("scale_frequency", true, &["factor"]),
    ("remove_trips", true, &[]),
    (
        "adjust_speed",
        true,
        &["factor", "from_stop_id", "to_stop_id"],
    ),
    ("add_stops", false, &["stops"]),
    (
        "add_route",
        false,
        &[
            "route_id",
            "stops",
            "headways",
            "speed",
            "times",
            "dwell",
            "mode",
            "route_short_name",
            "direction_id",
            "service_id",
        ],
    ),
    (
        "reroute",
        true,
        &[
            "from_stop_id",
            "to_stop_id",
            "via",
            "speed",
            "times",
            "dwell",
        ],
    ),
];

/// The types, for a message: `"a", "b" or "c"`.
fn type_names() -> String {
    let names: Vec<String> = TYPES.iter().map(|t| format!("\"{}\"", t.0)).collect();
    let (last, others) = names.split_last().expect("types");
    format!("{} or {last}", others.join(", "))
}

/// One text or a list of texts.
fn texts(v: &Value, key: &str, at: &str) -> Res<Vec<String>> {
    let bad = || usage(format!("{at}: \"{key}\" must be a text or a list of texts"));
    match v {
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Array(items) => items
            .iter()
            .map(|i| i.as_str().map(String::from).ok_or_else(bad))
            .collect(),
        _ => Err(bad()),
    }
}

/// A list of texts, the ids of stops in order.
fn stop_list(v: &Value, key: &str, at: &str) -> Res<Vec<String>> {
    let bad = || usage(format!("{at}: \"{key}\" must be a list of texts, stop ids"));
    let Value::Array(items) = v else {
        return Err(bad());
    };
    items
        .iter()
        .map(|i| i.as_str().map(String::from).ok_or_else(bad))
        .collect()
}

/// One whole number from 0 or a list of them.
fn numbers(v: &Value, key: &str, at: &str) -> Res<Vec<u32>> {
    let bad = || {
        usage(format!(
            "{at}: \"{key}\" must be a whole number, from 0, or a list of them"
        ))
    };
    let one = |i: &Value| {
        i.as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(bad)
    };
    match v {
        Value::Array(items) => items.iter().map(one).collect(),
        other => Ok(vec![one(other)?]),
    }
}

/// A whole number of seconds from `least`.
fn seconds(v: &Value, key: &str, at: &str, least: i32) -> Res<i32> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| *n >= least)
        .ok_or_else(|| {
            usage(format!(
                "{at}: \"{key}\" must be a whole number of seconds, {}",
                if least > 0 { "above 0" } else { "from 0" }
            ))
        })
}

/// A time of day `"HH:MM"` or `"HH:MM:SS"`.
fn time(v: &Value, key: &str, at: &str) -> Res<i32> {
    v.as_str()
        .and_then(crate::supply::time_of_day)
        .ok_or_else(|| {
            usage(format!(
                "{at}: \"{key}\" must be a time of day \"HH:MM\" or \"HH:MM:SS\" (hours can pass 24)"
            ))
        })
}

/// The objects of a list, each with keys among `keys`.
fn rows<'a>(
    v: &'a Value,
    key: &str,
    keys: &[&str],
    at: &str,
) -> Res<Vec<(String, &'a Map<String, Value>)>> {
    let bad = || {
        usage(format!(
            "{at}: \"{key}\" must be a list of objects with the keys {}",
            keys.iter()
                .map(|k| format!("\"{k}\""))
                .collect::<Vec<_>>()
                .join(", ")
        ))
    };
    let Value::Array(items) = v else {
        return Err(bad());
    };
    if items.is_empty() {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(items.len());
    for (k, item) in items.iter().enumerate() {
        let Value::Object(o) = item else {
            return Err(bad());
        };
        let at = format!("{at}: \"{key}\" {}", k + 1);
        if let Some(other) = o.keys().find(|x| !keys.contains(&x.as_str())) {
            return Err(usage(format!(
                "{at}: \"{other}\" is not one of its keys (they are: {})",
                keys.iter()
                    .map(|k| format!("\"{k}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        out.push((at, o));
    }
    Ok(out)
}

/// The modification of one object of the file.
fn modification(v: &Value, at: &str) -> Res<TransitModification> {
    let Value::Object(o) = v else {
        return Err(usage(format!("{at}: must be an object {{\"type\": ...}}")));
    };
    let kind = match o.get("type") {
        Some(Value::String(k)) => k.as_str(),
        _ => return Err(usage(format!("{at}: \"type\" must be {}", type_names()))),
    };
    let Some(&(_, selects, own)) = TYPES.iter().find(|t| t.0 == kind) else {
        return Err(usage(format!(
            "{at}: unknown \"type\" \"{kind}\"; it must be {}",
            type_names()
        )));
    };
    let takes =
        |key: &str| key == "type" || own.contains(&key) || (selects && SELECTION.contains(&key));
    if let Some(key) = o.keys().find(|k| !takes(k)) {
        let mut keys = vec!["type"];
        if selects {
            keys.extend(SELECTION);
        }
        keys.extend(own.iter().filter(|k| !(selects && SELECTION.contains(k))));
        return Err(usage(format!(
            "{at}: \"{key}\" is not a key of a \"{kind}\" modification (they are: {})",
            keys.iter()
                .map(|k| format!("\"{k}\""))
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let given = |key: &str| o.get(key).filter(|v| !v.is_null());
    let text = |key: &str| -> Res<Option<String>> {
        match given(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(usage(format!("{at}: \"{key}\" must be a text"))),
        }
    };
    let mut m = ModificationFields {
        kind: kind.to_string(),
        ..Default::default()
    };
    if own.contains(&"factor") {
        m.factor = Some(o.get("factor").and_then(Value::as_f64).ok_or_else(|| {
            usage(format!(
                "{at}: \"{kind}\" takes a \"factor\", a number above 0"
            ))
        })?);
    }
    m.from_stop_id = text("from_stop_id")?;
    m.to_stop_id = text("to_stop_id")?;
    if kind == "add_stops" {
        let stops = given("stops").ok_or_else(|| usage(format!("{at}: \"stops\" is required")))?;
        for (at, stop) in rows(stops, "stops", &["stop_id", "lat", "lon", "stop_name"], at)? {
            let place = |key: &str| -> Res<f64> {
                stop.get(key)
                    .and_then(Value::as_f64)
                    .ok_or_else(|| usage(format!("{at}: \"{key}\" must be a number, in degrees")))
            };
            let id = match stop.get("stop_id") {
                Some(Value::String(id)) => id.clone(),
                _ => return Err(usage(format!("{at}: \"stop_id\" must be a text"))),
            };
            let name = match stop.get("stop_name") {
                None | Some(Value::Null) => None,
                Some(Value::String(name)) => Some(name.clone()),
                Some(_) => return Err(usage(format!("{at}: \"stop_name\" must be a text"))),
            };
            m.stop_ids.push(id);
            m.stop_lat.push(place("lat")?);
            m.stop_lon.push(place("lon")?);
            m.stop_names.push(name);
        }
    } else {
        let routes =
            given("route_id").ok_or_else(|| usage(format!("{at}: \"route_id\" is required")))?;
        m.route_ids = match (kind, routes) {
            ("add_route", Value::String(id)) => vec![id.clone()],
            ("add_route", _) => {
                return Err(usage(format!(
                    "{at}: \"route_id\" must be a text, the id of the new route"
                )))
            }
            _ => texts(routes, "route_id", at)?,
        };
    }
    if kind == "add_route" {
        let stops = given("stops").ok_or_else(|| usage(format!("{at}: \"stops\" is required")))?;
        m.stop_ids = stop_list(stops, "stops", at)?;
        let headways =
            given("headways").ok_or_else(|| usage(format!("{at}: \"headways\" is required")))?;
        for (at, row) in rows(headways, "headways", &["start", "end", "headway"], at)? {
            let need = |key: &str| {
                row.get(key)
                    .ok_or_else(|| usage(format!("{at}: \"{key}\" is required")))
            };
            m.headway_start.push(time(need("start")?, "start", &at)?);
            m.headway_end.push(time(need("end")?, "end", &at)?);
            m.headway
                .push(seconds(need("headway")?, "headway", &at, 1)?);
        }
        m.mode = text("mode")?;
        m.route_short_name = text("route_short_name")?;
        m.service_id = text("service_id")?;
    }
    if kind == "reroute" {
        for key in ["from_stop_id", "to_stop_id"] {
            if given(key).is_none() {
                return Err(usage(format!("{at}: \"{key}\" is required")));
            }
        }
        if let Some(v) = given("via") {
            m.stop_ids = stop_list(v, "via", at)?;
        }
    }
    if own.contains(&"speed") {
        m.speed = match given("speed") {
            None => None,
            Some(v) => Some(
                v.as_f64()
                    .ok_or_else(|| usage(format!("{at}: \"speed\" must be a number, in km/h")))?,
            ),
        };
        m.times = match given("times") {
            None => None,
            Some(Value::Array(items)) => Some(
                items
                    .iter()
                    .map(|v| seconds(v, "times", at, 1))
                    .collect::<Res<_>>()?,
            ),
            Some(_) => {
                return Err(usage(format!(
                    "{at}: \"times\" must be a list of whole numbers of seconds, above 0"
                )))
            }
        };
        if m.speed.is_some() == m.times.is_some() {
            return Err(usage(format!(
                "{at}: \"{kind}\" takes \"speed\" (km/h) or \"times\" (the seconds of each \
                 stretch between two stops), one of the two"
            )));
        }
        if let Some(v) = given("dwell") {
            m.dwell = Some(seconds(v, "dwell", at, 0)?);
        }
    }
    if let Some(v) = given("direction_id") {
        m.direction_id = Some(
            v.as_u64()
                .filter(|d| *d <= 1)
                .ok_or_else(|| usage(format!("{at}: \"direction_id\" must be 0 or 1")))?
                as u8,
        );
    }
    if let Some(v) = given("pattern") {
        m.patterns = numbers(v, "pattern", at)?;
    }
    if let Some(v) = given("trip_id") {
        m.trip_ids = texts(v, "trip_id", at)?;
    }
    if let Some(v) = given("start") {
        m.start = Some(time(v, "start", at)?);
    }
    if let Some(v) = given("end") {
        m.end = Some(time(v, "end", at)?);
    }
    m.modification().map_err(|e| usage(format!("{at}: {e}")))
}

/// The modifications of a scenario file.
pub fn read(file: &Path) -> Res<Vec<TransitModification>> {
    let text = std::fs::read_to_string(file)
        .map_err(|e| runtime(format!("cannot read {}: {e}", file.display())))?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| usage(format!("{}: not JSON: {e}", file.display())))?;
    let Value::Array(items) = v else {
        return Err(usage(format!(
            "{}: a scenario is a JSON list of modifications, [{{\"type\": ...}}, ...]",
            file.display()
        )));
    };
    items
        .iter()
        .enumerate()
        .map(|(k, item)| modification(item, &format!("{}: modification {}", file.display(), k + 1)))
        .collect()
}

/// `peabiru scenario`: the summary of the scenarios of the network, as
/// CSV.
pub fn scenario(a: ScenarioCommandArgs) -> Res<()> {
    let ctx = Ctx::new("scenario", a.net.quiet);
    let built = build(&ctx, &a.net)?;
    if built.net.transit().is_none() {
        return Err(usage("the network has no public transport (no GTFS feed)"));
    }
    let s = peabiru_core::transit_scenario_summary(&built.net);
    let mut out = Out::open(a.out.output.as_deref())?;
    out.row(&[
        "modification",
        "type",
        "route_id",
        "factor",
        "patterns",
        "stops_added",
        "trips_before",
        "trips_after",
        "departures_before",
        "departures_after",
    ])?;
    for k in 0..s.len() {
        out.row(&[
            s.modification[k].to_string(),
            s.kind[k].clone(),
            s.route_id[k].clone(),
            opt(s.factor[k]),
            s.patterns[k].to_string(),
            s.stops_added[k].to_string(),
            s.trips_before[k].to_string(),
            s.trips_after[k].to_string(),
            s.departures_before[k].to_string(),
            s.departures_after[k].to_string(),
        ])?;
    }
    out.finish()?;
    ctx.progress(format!("{} rows", s.len()));
    Ok(())
}
