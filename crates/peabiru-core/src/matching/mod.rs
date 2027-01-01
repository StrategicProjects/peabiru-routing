//! Map matching: the streets a line or the points of a GPS trace follow
//! ([`match_trace`](crate::match_trace)).
//!
//! [`files`] reads traces. [`places`] says where a point may be on the
//! streets, [`hidden`] which of these places the car went by and how, piece
//! by piece, and this module makes the tables of it: the stretches, the
//! points and, by the code of [`crate::guidance`], the directions. The
//! numbers that decide are in [`thresholds`].

mod csv;
pub(crate) mod files;
mod geojson;
mod hidden;
mod json;
pub(crate) mod osrm;
mod places;
#[cfg(test)]
mod tests;
mod thresholds;
mod xml;

use crate::guidance::path::{PathStep, StreetPath};
use crate::guidance::{check_names, directions_along, Maneuver};
use crate::itinerary::geom::{java_round, line_length_raw, without_repeats, Line};
use crate::itinerary::wkt;
use crate::street::p2p::on_edges::drive_steps;
use crate::street::{Mode, StreetNetwork};
use crate::{CancelToken, RouteError};
use hidden::{drives, Drive, Rules};
use std::sync::atomic::{AtomicUsize, Ordering};
use thresholds::LEAST_ACCURACY_M;

/// A line, or the points of a GPS trace, to match to the streets with
/// [`match_trace`](crate::match_trace); [`read_traces`](crate::read_traces)
/// reads them from files.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct Trace {
    /// What tells it from the others.
    pub id: String,
    /// Its points in the order they were passed by, `(lat, lon)` degrees.
    pub points: Vec<(f64, f64)>,
}

impl Trace {
    #[allow(missing_docs)]
    pub fn new(id: impl Into<String>, points: Vec<(f64, f64)>) -> Trace {
        Trace {
            id: id.into(),
            points,
        }
    }
}

/// Parameters of [`match_trace`](crate::match_trace). Fill it in by changing
/// the fields of [`MatchParams::default()`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct MatchParams {
    /// What went along the trace (default [`Mode::Car`], the only one
    /// supported).
    pub mode: Mode,
    /// Metres between a point and the streets it may be on, at most
    /// (default 50, up to 1000).
    pub radius: f64,
    /// How far the points are from where the car was, metres: their standard
    /// deviation (default 10), from 0.01 to 1000. Points closer to each other than twice this
    /// say nothing of where the car goes and are placed on the drive found by
    /// the others. A [`radius`](Self::radius) of less than about four times
    /// this leaves out points that are on the street, and breaks the trace.
    pub gps_accuracy: f64,
    /// Whether to fill in (default false) the
    /// [`maneuvers`](MatchedStretch::maneuvers) of each stretch, on a network
    /// with street names.
    pub directions: bool,
    /// Car speeds changed for this call (see [`Scenario`](crate::Scenario));
    /// the default changes nothing.
    pub scenario: crate::Scenario,
    /// Leave the lines empty (default false).
    pub drop_geometry: bool,
    /// Worker threads, each with a trace at a time; 0 means all cores.
    pub n_threads: usize,
    /// Stops the computation when cancelled.
    pub cancel: CancelToken,
}

impl Default for MatchParams {
    fn default() -> Self {
        MatchParams {
            mode: Mode::Car,
            radius: 50.0,
            gps_accuracy: 10.0,
            directions: false,
            scenario: crate::Scenario::default(),
            drop_geometry: false,
            n_threads: 0,
            cancel: CancelToken::default(),
        }
    }
}

impl MatchParams {
    fn check(&self) -> Result<(), RouteError> {
        let invalid = |m: String| Err(RouteError::Invalid(m));
        if self.mode != Mode::Car {
            return invalid(format!(
                "mode {} is not supported: traces are matched to the streets of cars (CAR)",
                self.mode.r5_name()
            ));
        }
        if !(self.radius > 0.0 && self.radius <= 1000.0) {
            return invalid(format!(
                "radius must be more than 0 and at most 1000 metres, got {}",
                self.radius
            ));
        }
        if !(LEAST_ACCURACY_M..=1000.0).contains(&self.gps_accuracy) {
            return invalid(format!(
                "gps_accuracy must be from {LEAST_ACCURACY_M} to 1000 metres, got {}",
                self.gps_accuracy
            ));
        }
        self.scenario.check().map_err(RouteError::Invalid)
    }
}

/// One trace matched to the streets: one element of what
/// [`match_trace`](crate::match_trace) returns.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct MatchedTrace {
    /// [`Trace::id`].
    pub id: String,
    /// The stretches the trace is made of, in order: those on the streets
    /// and the gaps between them. A trace with nothing on the streets is one
    /// gap; one without points has no stretch.
    pub stretches: Vec<MatchedStretch>,
    /// One for each point of the trace, in order.
    pub points: Vec<MatchedPoint>,
}

/// A part of a trace: along the streets, or a gap.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct MatchedStretch {
    /// Its number within the trace, from 1.
    pub stretch: u32,
    /// Whether it is on the streets; else it is a gap, where the trace is
    /// kept as it came.
    pub matched: bool,
    /// The first and the last point of the trace on its line, by their
    /// numbers. A gap runs from the last point of the stretch before it to the
    /// first of the one after it, which are points of those stretches: two
    /// points in a row when nothing lies between.
    pub first_point: u32,
    #[allow(missing_docs)]
    pub last_point: u32,
    /// Metres: driven along the streets, or of the line of a gap.
    pub distance: i32,
    /// Seconds of the drive at the speeds of the network, turns included, as
    /// in a car itinerary; `None` for a gap.
    pub duration: Option<i32>,
    /// The line driven, or that of the trace in a gap, as `(lon, lat)`
    /// degrees; empty with [`MatchParams::drop_geometry`].
    pub geometry: Vec<[f64; 2]>,
    /// The street edges driven, each of them and in order, for
    /// [`street_edge_attributes`](crate::street_edge_attributes): an edge
    /// driven twice is there twice. Empty for a gap.
    pub edge_ids: Vec<u32>,
    /// With [`MatchParams::directions`], what a driver is told along it, as
    /// [`driving_directions`](crate::driving_directions) says it, from
    /// `depart` to `arrive`; [`Maneuver::pair`] is the number of the trace
    /// in those given, from 0. Empty for a gap.
    pub maneuvers: Vec<Maneuver>,
}

impl MatchedStretch {
    /// [`edge_ids`](Self::edge_ids) as a bracketed list, `[id1, id2, ...]`,
    /// or `[]`, as [`ItineraryLeg::edge_id_list`](crate::ItineraryLeg::edge_id_list).
    pub fn edge_id_list(&self) -> String {
        crate::itinerary::id_list(&self.edge_ids)
    }
}

/// A point of a trace and its place on the streets.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct MatchedPoint {
    /// Its number within the trace, from 1.
    pub point: u32,
    /// The point as given, degrees.
    pub lon: f64,
    #[allow(missing_docs)]
    pub lat: f64,
    /// Whether it is on a stretch along the streets. The fields after
    /// `stretch` are `None` when it is not.
    pub matched: bool,
    /// The [`stretch`](MatchedStretch::stretch) it is on.
    pub stretch: u32,
    /// The street edge, one of the [`edge_ids`](MatchedStretch::edge_ids) of
    /// the stretch, and the OpenStreetMap way it is part of.
    pub edge_id: Option<u32>,
    #[allow(missing_docs)]
    pub osm_id: Option<i64>,
    /// Metres along the edge from its start.
    pub offset: Option<f64>,
    /// Metres between the point and its place on the street.
    pub distance: Option<f64>,
    /// That place, degrees.
    pub matched_lon: Option<f64>,
    #[allow(missing_docs)]
    pub matched_lat: Option<f64>,
}

/// The work of [`crate::match_trace`].
pub(crate) fn match_trace(
    net: &StreetNetwork,
    traces: &[Trace],
    p: &MatchParams,
) -> Result<Vec<MatchedTrace>, RouteError> {
    p.check()?;
    for t in traces {
        let on_earth = |&(lat, lon): &(f64, f64)| lat.abs() <= 90.0 && lon.abs() <= 180.0;
        if let Some(i) = t.points.iter().position(|q| !on_earth(q)) {
            let (lat, lon) = t.points[i];
            return Err(RouteError::Invalid(format!(
                "point {} of trace \"{}\" is not a place in degrees: lat {lat}, lon {lon}",
                i + 1,
                t.id
            )));
        }
        if u32::try_from(t.points.len()).is_err() {
            return Err(RouteError::Invalid(format!(
                "trace \"{}\" has too many points",
                t.id
            )));
        }
    }
    if p.directions {
        check_names(net)?;
    }
    let scen = crate::street::scenario::scenario_network(net, &p.scenario, true)?;
    let net = scen.as_ref().unwrap_or(net);
    let next = AtomicUsize::new(0);
    let threads = crate::street::router::worker_threads(p.n_threads, traces.len());
    type Chunk = Result<Vec<(usize, MatchedTrace)>, RouteError>;
    let chunks: Vec<Chunk> = crate::sys::scoped(0..threads, |_| {
        let mut out = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(trace) = traces.get(i) else { break };
            out.push((i, one_trace(net, trace, i, p)?));
        }
        Ok(out)
    });
    let mut out: Vec<MatchedTrace> = vec![MatchedTrace::default(); traces.len()];
    for chunk in chunks {
        for (i, matched) in chunk? {
            out[i] = matched;
        }
    }
    Ok(out)
}

/// The stretches and points of trace `i`.
fn one_trace(
    net: &StreetNetwork,
    trace: &Trace,
    i: usize,
    p: &MatchParams,
) -> Result<MatchedTrace, RouteError> {
    let rules = Rules {
        radius: p.radius,
        accuracy: p.gps_accuracy,
    };
    let n = trace.points.len();
    let mut out = MatchedTrace {
        id: trace.id.clone(),
        ..MatchedTrace::default()
    };
    if n == 0 {
        return Ok(out);
    }
    // the points in gaps are filled in here, the others below
    let gap = |out: &mut MatchedTrace, first: usize, last: usize| -> Result<(), RouteError> {
        let stretch = out.stretches.len() as u32 + 1;
        let line: Line = trace.points[first..=last]
            .iter()
            .map(|&(lat, lon)| [lon, lat])
            .collect();
        for (k, [lon, lat]) in line.iter().enumerate().skip(out.points.len() - first) {
            out.points.push(MatchedPoint {
                point: (first + k) as u32 + 1,
                lon: *lon,
                lat: *lat,
                stretch,
                ..MatchedPoint::default()
            });
        }
        out.stretches.push(MatchedStretch {
            stretch,
            first_point: first as u32 + 1,
            last_point: last as u32 + 1,
            distance: whole(java_round(line_length_raw(&line)), "metres", trace)?,
            geometry: if p.drop_geometry {
                Vec::new()
            } else {
                at_least_two(line)
            },
            ..MatchedStretch::default()
        });
        Ok(())
    };
    let mut done: Option<usize> = None;
    for d in drives(net, &trace.points, &rules, &p.cancel)? {
        let (first, last) = (d.first, d.last());
        // up to the first point of the drive, which is the drive's
        if done.is_some() || first > 0 {
            gap(&mut out, done.unwrap_or(0), first)?;
            out.points.truncate(first);
        }
        done = Some(last);
        matched(net, trace, i, p, &d, &mut out)?;
    }
    if done.map_or(true, |last| last + 1 < n) {
        gap(&mut out, done.unwrap_or(0), n - 1)?;
    }
    Ok(out)
}

/// A total as the tables have it; an error when it is more than they hold,
/// which takes a trace of 53 times round the Earth.
fn whole(total: i64, what: &str, trace: &Trace) -> Result<i32, RouteError> {
    i32::try_from(total).map_err(|_| {
        RouteError::Invalid(format!(
            "trace \"{}\" has a stretch of {total} {what}, more than the {} there is room for: cut \
             the trace",
            trace.id,
            i32::MAX
        ))
    })
}

/// A line of one point has it twice.
fn at_least_two(mut line: Line) -> Line {
    if let [point] = line[..] {
        line.push(point);
    }
    line
}

/// The stretch of a drive and its points.
fn matched(
    net: &StreetNetwork,
    trace: &Trace,
    i: usize,
    p: &MatchParams,
    drive: &Drive,
    out: &mut MatchedTrace,
) -> Result<(), RouteError> {
    let path = path_of(net, drive);
    // before they are added up along the way
    let total = |f: fn(&PathStep) -> i32| path.steps.iter().map(|s| i64::from(f(s))).sum();
    whole(total(|s| s.seconds), "seconds", trace)?;
    let lines: Vec<Line> = (0..path.steps.len()).map(|k| path.line(net, k)).collect();
    let progress = path.progress(&lines);
    let (seconds, metres) = progress[progress.len() - 1];
    let mut geometry: Line = Vec::new();
    if !p.drop_geometry {
        geometry.push(lines[0][0]);
        for line in &lines {
            geometry.extend_from_slice(&line[1..]);
        }
        geometry = without_repeats(&geometry);
        for x in geometry.iter_mut().flatten() {
            *x = wkt::ordinate_value(*x);
        }
    }
    let maneuvers = if p.directions {
        directions_along(net, &path, i, p.drop_geometry).expect("the names were checked")
    } else {
        Vec::new()
    };
    let stretch = out.stretches.len() as u32 + 1;
    out.stretches.push(MatchedStretch {
        stretch,
        matched: true,
        first_point: drive.first as u32 + 1,
        last_point: drive.last() as u32 + 1,
        distance: whole(java_round(metres), "metres", trace)?,
        duration: Some(seconds),
        geometry,
        edge_ids: drive.edges.clone(),
        maneuvers,
    });
    for (k, (step, place)) in drive.places.iter().enumerate() {
        let point = drive.first + k;
        let (lat, lon) = trace.points[point];
        let e = drive.edges[*step];
        let [matched_lon, matched_lat] = place.degrees();
        out.points.push(MatchedPoint {
            point: point as u32 + 1,
            lon,
            lat,
            matched: true,
            stretch,
            edge_id: Some(e),
            osm_id: Some(net.pair_way[e as usize / 2]),
            offset: Some(f64::from(place.at_mm(net, e)) / 1000.0),
            distance: Some((place.off_m * 1000.0).round() / 1000.0),
            matched_lon: Some(matched_lon),
            matched_lat: Some(matched_lat),
        });
    }
    Ok(())
}

/// The drive as a path along the streets.
fn path_of(net: &StreetNetwork, drive: &Drive) -> StreetPath {
    let (from_mm, to_mm) = drive.ends_mm(net);
    let steps = drive_steps(net, &drive.edges, from_mm, to_mm);
    StreetPath {
        steps: drive
            .edges
            .iter()
            .zip(steps)
            .map(|(&edge, (seconds, mm))| PathStep { edge, seconds, mm })
            .collect(),
        origin: drive.start.split(net),
        destination: drive.end.split(net),
    }
}
