//! `peabiru scenario` and the scenario file of `--transit-scenario`.

use crate::app::ScenarioCommandArgs;
use crate::common::*;
use peabiru_core::{TransitChange, TransitModification};
use serde_json::Value;
use std::path::Path;

/// The keys of a modification of each type, besides those of every type.
const COMMON: [&str; 7] = [
    "type",
    "route_id",
    "direction_id",
    "pattern",
    "trip_id",
    "start",
    "end",
];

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

/// The modification of one object of the file.
fn modification(v: &Value, at: &str) -> Res<TransitModification> {
    let Value::Object(o) = v else {
        return Err(usage(format!("{at}: must be an object {{\"type\": ...}}")));
    };
    let kind = match o.get("type") {
        Some(Value::String(k)) => k.as_str(),
        _ => {
            return Err(usage(format!(
                "{at}: \"type\" must be \"scale_frequency\", \"remove_trips\" or \"adjust_speed\""
            )))
        }
    };
    let factor = || -> Res<f64> {
        o.get("factor").and_then(Value::as_f64).ok_or_else(|| {
            usage(format!(
                "{at}: \"{kind}\" takes a \"factor\", a number above 0"
            ))
        })
    };
    let text = |key: &str| -> Res<Option<String>> {
        match o.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(usage(format!("{at}: \"{key}\" must be a text"))),
        }
    };
    let (change, own): (TransitChange, &[&str]) = match kind {
        "scale_frequency" => (
            TransitChange::ScaleFrequency { factor: factor()? },
            &["factor"],
        ),
        "remove_trips" => (TransitChange::RemoveTrips, &[]),
        "adjust_speed" => (
            TransitChange::AdjustSpeed {
                factor: factor()?,
                from_stop_id: text("from_stop_id")?,
                to_stop_id: text("to_stop_id")?,
            },
            &["factor", "from_stop_id", "to_stop_id"],
        ),
        other => {
            return Err(usage(format!(
                "{at}: unknown \"type\" \"{other}\"; it must be \"scale_frequency\", \
                 \"remove_trips\" or \"adjust_speed\""
            )))
        }
    };
    if let Some(key) = o
        .keys()
        .find(|k| !COMMON.contains(&k.as_str()) && !own.contains(&k.as_str()))
    {
        return Err(usage(format!(
            "{at}: \"{key}\" is not a key of a \"{kind}\" modification (they are: {})",
            COMMON
                .iter()
                .chain(own)
                .map(|k| format!("\"{k}\""))
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let given = |key: &str| o.get(key).filter(|v| !v.is_null());
    let routes =
        given("route_id").ok_or_else(|| usage(format!("{at}: \"route_id\" is required")))?;
    let mut m = TransitModification::new(change, texts(routes, "route_id", at)?);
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
    Ok(m)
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
