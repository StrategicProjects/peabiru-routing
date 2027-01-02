//! The maneuvers of a pair as the text of an answer of OSRM's route
//! service ([`osrm_route`](crate::osrm_route)). Every number written is an
//! integer or a coordinate as the table has it, so the text is the same on
//! every platform.

use super::{Maneuver, ManeuverType};
use crate::{RoadFeature, RouteError};
use std::fmt::Write as _;

/// How [`osrm_route`](crate::osrm_route) writes the lines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum OsrmGeometry {
    /// An encoded polyline with 6 decimal places of a degree.
    #[default]
    Polyline6,
    /// An encoded polyline with 5 decimal places of a degree.
    Polyline,
    /// A GeoJSON `LineString`, coordinates `[lon, lat]`.
    Geojson,
}

impl OsrmGeometry {
    /// Every format, in this order.
    pub const ALL: &'static [OsrmGeometry] = &[
        OsrmGeometry::Polyline6,
        OsrmGeometry::Polyline,
        OsrmGeometry::Geojson,
    ];

    /// `"polyline6"`, `"polyline"` or `"geojson"`.
    pub fn name(self) -> &'static str {
        match self {
            OsrmGeometry::Polyline6 => "polyline6",
            OsrmGeometry::Polyline => "polyline",
            OsrmGeometry::Geojson => "geojson",
        }
    }
}

/// The side of the road cars keep to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum DrivingSide {
    #[default]
    Right,
    Left,
}

impl DrivingSide {
    /// Both sides, in this order.
    pub const ALL: &'static [DrivingSide] = &[DrivingSide::Right, DrivingSide::Left];

    /// `"right"` or `"left"`.
    pub fn name(self) -> &'static str {
        match self {
            DrivingSide::Right => "right",
            DrivingSide::Left => "left",
        }
    }
}

/// Parameters of [`osrm_route`](crate::osrm_route). Fill it in by changing
/// the fields of [`OsrmParams::default()`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct OsrmParams {
    /// The format of the lines (default [`OsrmGeometry::Polyline6`]).
    pub geometry: OsrmGeometry,
    /// What each step says in `driving_side` (default
    /// [`DrivingSide::Right`]). It is only reported: the maneuvers do not
    /// depend on it.
    pub driving_side: DrivingSide,
}

/// The work of [`crate::osrm_route`].
pub(crate) fn osrm_route(rows: &[Maneuver], p: &OsrmParams) -> Result<String, RouteError> {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Ok(r#"{"code":"NoRoute","message":"No route found between points"}"#.into());
    };
    check(rows)?;
    let mut out = String::from(r#"{"code":"Ok","waypoints":["#);
    for (k, m) in [first, last].into_iter().enumerate() {
        out.push_str(if k > 0 { r#",{"name":"# } else { r#"{"name":"# });
        string(&mut out, m.name.as_deref().unwrap_or(""));
        out.push_str(r#","location":"#);
        position(&mut out, [m.lon, m.lat]);
        out.push('}');
    }
    out.push_str(r#"],"routes":["#);
    route(&mut out, rows, p);
    out.push_str("]}");
    Ok(out)
}

/// An error unless a route can be written from the maneuvers.
pub(crate) fn check(rows: &[Maneuver]) -> Result<(), RouteError> {
    let is_end = |m: &Maneuver| matches!(m.r#type, ManeuverType::Depart | ManeuverType::Arrive);
    let one_trip = match rows {
        [first, between @ .., last] => {
            first.r#type == ManeuverType::Depart
                && last.r#type == ManeuverType::Arrive
                && !between.iter().any(is_end)
                && rows.iter().all(|m| m.pair == first.pair)
                && rows.iter().zip(1..).all(|(m, step)| m.step == step)
        }
        _ => false,
    };
    if !one_trip {
        return Err(RouteError::Invalid(
            "the maneuvers must be all those of one pair, from depart to arrive, as \
             driving_directions gives them"
                .into(),
        ));
    }
    if rows.iter().any(|m| m.geometry.is_empty()) {
        return Err(RouteError::Invalid(
            "the maneuvers have no lines, which a route needs: compute them without drop_geometry"
                .into(),
        ));
    }
    let on_earth = |place: &[f64; 2]| {
        (-180.0..=180.0).contains(&place[0]) && (-90.0..=90.0).contains(&place[1])
    };
    let places = |m: &Maneuver| on_earth(&[m.lon, m.lat]) && m.geometry.iter().all(on_earth);
    if !rows.iter().all(places) {
        return Err(RouteError::Invalid(
            "the coordinates of the maneuvers must be degrees: longitudes from -180 to 180 and \
             latitudes from -90 to 90"
                .into(),
        ));
    }
    let starts = |m: &Maneuver| m.geometry[0] == [m.lon, m.lat];
    let joined = |w: &[Maneuver]| w[0].geometry.last() == w[1].geometry.first();
    if !(rows.iter().all(starts) && rows.windows(2).all(joined)) {
        return Err(RouteError::Invalid(
            "the line of each maneuver must start where it happens and end where the next one \
             does, as driving_directions gives them"
                .into(),
        ));
    }
    Ok(())
}

/// The maneuvers, which pass [`check`], as a route object with one leg.
pub(crate) fn route(out: &mut String, rows: &[Maneuver], p: &OsrmParams) {
    let metres: i64 = rows.iter().map(|m| i64::from(m.distance)).sum();
    let seconds: i64 = rows.iter().map(|m| i64::from(m.duration)).sum();
    let mut line: Vec<[f64; 2]> = Vec::new();
    for &point in rows.iter().flat_map(|m| &m.geometry) {
        if line.last() != Some(&point) {
            line.push(point);
        }
    }
    out.push('{');
    amounts(out, metres, seconds);
    out.push_str(r#","weight_name":"duration","geometry":"#);
    geometry(out, &line, p.geometry);
    out.push_str(r#","legs":[{"#);
    amounts(out, metres, seconds);
    out.push_str(r#","summary":"#);
    string(out, &summary(rows));
    out.push_str(r#","steps":["#);
    // the exit of the roundabout the car is on, which both of its steps have
    let mut exit = None;
    for (k, m) in rows.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        let exit = match m.r#type {
            ManeuverType::Roundabout => {
                exit = m.exit;
                exit
            }
            ManeuverType::ExitRoundabout => exit.take(),
            _ => None,
        };
        step(out, m, exit, p);
    }
    out.push_str("]}]}");
}

/// `"distance"`, `"duration"` and `"weight"`, which is the duration.
fn amounts(out: &mut String, metres: i64, seconds: i64) {
    let _ = write!(
        out,
        r#""distance":{metres},"duration":{seconds},"weight":{seconds}"#
    );
}

/// The names of the two streets with the most metres, in the order they
/// are driven, a street without a name by its number: `"Rua A, Rua B"`. The
/// metres of a maneuver count for the street it names; between equals the
/// one driven first goes ahead.
fn summary(rows: &[Maneuver]) -> String {
    let mut streets: Vec<(&str, i64)> = Vec::new();
    for m in rows.iter().filter(|m| m.distance > 0) {
        let Some(name) = m.name.as_deref().or(m.r#ref.as_deref()) else {
            continue;
        };
        let metres = i64::from(m.distance);
        match streets.iter_mut().find(|s| s.0 == name) {
            Some(s) => s.1 += metres,
            None => streets.push((name, metres)),
        }
    }
    let mut order: Vec<usize> = (0..streets.len()).collect();
    order.sort_by_key(|&k| std::cmp::Reverse(streets[k].1));
    order.truncate(2);
    order.sort_unstable();
    let names: Vec<&str> = order.into_iter().map(|k| streets[k].0).collect();
    names.join(", ")
}

/// The values of a tag, separated by semicolons, with `separator` between
/// them; `None` when there is none.
fn values(tag: Option<&str>, separator: &str) -> Option<String> {
    let values: Vec<&str> = tag?
        .split(';')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect();
    (!values.is_empty()).then(|| values.join(separator))
}

/// One step: a maneuver and the way to the next.
fn step(out: &mut String, m: &Maneuver, exit: Option<u32>, p: &OsrmParams) {
    out.push('{');
    amounts(out, m.distance.into(), m.duration.into());
    out.push_str(r#","geometry":"#);
    geometry(out, &m.geometry, p.geometry);
    out.push_str(r#","name":"#);
    string(out, m.name.as_deref().unwrap_or(""));
    // the number of the road ahead before the places, as "A 1: Recife, Natal"
    let numbers = values(m.destination_ref.as_deref(), ", ");
    let destinations = match (numbers, values(m.destination.as_deref(), ", ")) {
        (Some(number), Some(places)) => Some(format!("{number}: {places}")),
        (number, places) => number.or(places),
    };
    let optional = [
        ("ref", values(m.r#ref.as_deref(), "; ")),
        ("destinations", destinations),
        ("exits", values(m.junction_ref.as_deref(), "; ")),
    ];
    for (key, value) in optional {
        if let Some(value) = value {
            let _ = write!(out, r#","{key}":"#);
            string(out, &value);
        }
    }
    let place = [m.lon, m.lat];
    let _ = write!(
        out,
        r#","mode":"driving","driving_side":"{}","maneuver":{{"location":"#,
        p.driving_side.name()
    );
    position(out, place);
    let _ = write!(
        out,
        r#","bearing_before":{},"bearing_after":{},"type":"{}""#,
        m.bearing_before.unwrap_or(0),
        m.bearing_after.unwrap_or(0),
        m.r#type.name()
    );
    if let Some(modifier) = m.modifier {
        let _ = write!(out, r#","modifier":"{}""#, modifier.name());
    }
    if let Some(exit) = exit {
        let _ = write!(out, r#","exit":{exit}"#);
    }
    out.push_str(r#"},"intersections":[{"location":"#);
    position(out, place);
    out.push_str(r#","bearings":"#);
    list(out, &m.junction.bearings);
    out.push_str(r#","entry":"#);
    list(out, &m.junction.entry);
    for (key, way) in [("in", m.junction.from), ("out", m.junction.to)] {
        if let Some(way) = way {
            let _ = write!(out, r#","{key}":{way}"#);
        }
    }
    let classes = [
        (RoadFeature::Toll, m.toll_distance),
        (RoadFeature::Ferry, m.ferry_distance),
        (RoadFeature::Unpaved, m.unpaved_distance),
    ];
    let classes = classes
        .iter()
        .filter(|c| c.1.is_some_and(|metres| metres > 0));
    let classes: Vec<String> = classes.map(|c| format!("\"{}\"", c.0.name())).collect();
    if !classes.is_empty() {
        out.push_str(r#","classes":"#);
        list(out, &classes);
    }
    out.push_str("}]}");
}

/// An array of values whose text is JSON already.
fn list<T: std::fmt::Display>(out: &mut String, values: &[T]) {
    out.push('[');
    for (k, v) in values.iter().enumerate() {
        let comma = if k > 0 { "," } else { "" };
        let _ = write!(out, "{comma}{v}");
    }
    out.push(']');
}

pub(crate) fn position(out: &mut String, place: [f64; 2]) {
    list(out, &place);
}

/// A line in the format asked for, of two points at least: that of a trip
/// along nothing has its point twice.
fn geometry(out: &mut String, line: &[[f64; 2]], format: OsrmGeometry) {
    let again = if line.len() == 1 { line } else { &[] };
    let points = line.iter().chain(again).copied();
    match format {
        OsrmGeometry::Polyline6 => string(out, &polyline(points, 1e6)),
        OsrmGeometry::Polyline => string(out, &polyline(points, 1e5)),
        OsrmGeometry::Geojson => {
            out.push_str(r#"{"type":"LineString","coordinates":["#);
            for (k, point) in points.enumerate() {
                if k > 0 {
                    out.push(',');
                }
                position(out, point);
            }
            out.push_str("]}");
        }
    }
}

/// The encoded polyline of points `[lon, lat]`, `scale` units to a degree:
/// the latitude and the longitude of each, rounded, as the difference from
/// the point before, in groups of five bits from the lowest, one character
/// each.
pub(super) fn polyline(points: impl Iterator<Item = [f64; 2]>, scale: f64) -> String {
    let mut out = String::new();
    let mut before = [0i64; 2];
    for [lon, lat] in points {
        let now = [lat, lon].map(|x| (x * scale).round() as i64);
        for (x, x0) in now.into_iter().zip(before) {
            let d = x - x0;
            // the sign goes to the lowest bit
            let mut bits = ((d << 1) ^ (d >> 63)) as u64;
            while bits >= 0x20 {
                out.push(char::from(((bits & 0x1f) as u8 | 0x20) + 63));
                bits >>= 5;
            }
            out.push(char::from(bits as u8 + 63));
        }
        before = now;
    }
    out
}

/// A JSON string: quotes, backslashes and control characters escaped, the
/// rest as it is.
pub(crate) fn string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
