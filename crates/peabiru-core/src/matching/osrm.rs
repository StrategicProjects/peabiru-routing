//! A matched trace as the text of an answer of OSRM's match service
//! ([`osrm_match`](crate::osrm_match)).

use super::MatchedTrace;
use crate::guidance::osrm::{check, position, route, string, OsrmParams};
use crate::street::StreetNetwork;
use crate::RouteError;
use std::fmt::Write as _;

/// The work of [`crate::osrm_match`].
pub(crate) fn osrm_match(
    net: &StreetNetwork,
    trace: &MatchedTrace,
    p: &OsrmParams,
) -> Result<String, RouteError> {
    let on_streets = || trace.stretches.iter().filter(|s| s.matched);
    if on_streets().next().is_none() {
        return Ok(r#"{"code":"NoMatch","message":"Could not match the trace."}"#.into());
    }
    if on_streets().any(|s| s.maneuvers.is_empty()) {
        return Err(RouteError::Invalid(
            "the trace has no maneuvers, which the answer is made of: match it with directions"
                .into(),
        ));
    }
    on_streets().try_for_each(|s| check(&s.maneuvers))?;
    let Some(names) = &net.names else {
        return Err(RouteError::Invalid(
            "the names of the streets are needed, and this network was built without them: build \
             it with street_names"
                .into(),
        ));
    };

    let mut out = String::from(r#"{"code":"Ok","matchings":["#);
    for (k, s) in on_streets().enumerate() {
        if k > 0 {
            out.push(',');
        }
        route(&mut out, &s.maneuvers, p);
    }
    out.push_str(r#"],"tracepoints":["#);
    for (k, m) in trace.points.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        let place = (m.edge_id, m.matched_lon, m.matched_lat, m.distance);
        let (Some(edge), Some(lon), Some(lat), Some(distance)) = place else {
            out.push_str("null");
            continue;
        };
        if edge as usize >= net.n_edges() {
            return Err(RouteError::Invalid(format!(
                "edge {edge} of point {} is not of this network, which has {} edges: give the \
                 network the trace was matched to",
                m.point,
                net.n_edges()
            )));
        }
        out.push_str(r#"{"name":"#);
        string(&mut out, names.edge(edge as usize).name.unwrap_or(""));
        out.push_str(r#","location":"#);
        position(&mut out, [lon, lat]);
        let index = on_streets().position(|s| s.stretch == m.stretch);
        let stretch = index.and_then(|k| on_streets().nth(k));
        let (Some(index), Some(stretch)) = (index, stretch) else {
            return Err(RouteError::Invalid(format!(
                "point {} is on stretch {}, which is not one of the trace",
                m.point, m.stretch
            )));
        };
        let _ = write!(out, r#","distance":{distance},"matchings_index":{index}"#);
        out.push_str(match m.point {
            n if n == stretch.first_point => r#","waypoint_index":0}"#,
            n if n == stretch.last_point => r#","waypoint_index":1}"#,
            _ => r#","waypoint_index":null}"#,
        });
    }
    out.push_str("]}");
    Ok(out)
}
