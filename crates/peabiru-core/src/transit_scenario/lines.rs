//! The modifications that add to a network: new stops
//! ([`TransitChange::AddStops`]), new routes ([`TransitChange::AddRoute`])
//! and trips sent another way ([`TransitChange::Reroute`]).
//!
//! They are made so that the network of the scenario is the one a build
//! gives from feeds with the same changes written into them: a new stop
//! is linked to the streets by the procedure of a build, after the stops
//! the network has; the walking distances from the stops are computed
//! again wherever the new links change them; and the transfers between
//! stops are found again, with the patterns the scenario leaves, by the
//! procedure of a build.

use super::street_path::PathFinder;
use super::{
    cut, departures, free_id, invalid, quoted, refresh, select, sort_trips, too_large, Counts,
    HeadwayPeriod, Period, StretchTimes, TransitChange, TransitModification,
    TransitScenarioSummary,
};
use crate::itinerary::pattern_hops;
use crate::street::StreetNetwork;
use crate::transit::layer::{
    FrequencyEntry, Pattern, RouteInfo, Service, ShapeCuts, TransitLayer, TripSchedule,
};
use crate::transit::matrix::TransitData;
use crate::transit::walk;
use crate::{Network, RouteError};
use std::collections::{HashMap, HashSet};

/// The `service_id` of the service of every day (see
/// [`TransitChange::AddRoute`]).
const EVERY_DAY: &str = "peabiru:every_day";

type Line = Vec<[f64; 2]>;

/// What the modifications of this module have done so far to the network
/// of a scenario, besides its layer.
pub(super) struct State<'a> {
    original: &'a Network,
    /// The scenario's own copy of the streets, made when its first stop
    /// is added.
    street: Option<StreetNetwork>,
    /// The street vertices next to what the links of the new stops
    /// changed (see `TransitLayer::link_new_stops`).
    touched: Vec<u32>,
    /// Whether a pattern was added, or trips were moved between patterns.
    lines_changed: bool,
    /// The routes added by scenarios, this one included.
    added: HashSet<String>,
    finder: PathFinder,
}

impl<'a> State<'a> {
    pub(super) fn new(original: &'a Network) -> Self {
        let s = original.scenario();
        let added = (0..s.len())
            .filter(|&k| s.kind[k] == "add_route")
            .map(|k| s.route_id[k].clone())
            .collect();
        State {
            original,
            street: None,
            touched: Vec::new(),
            lines_changed: false,
            added,
            finder: PathFinder::new(),
        }
    }

    /// The network of the scenario: that of `layer` on the streets the
    /// modifications left, with the walking tables they call for.
    pub(super) fn finish(self, layer: TransitLayer, summary: TransitScenarioSummary) -> Network {
        let Some((_, old)) = self.original.transit_pair() else {
            return self.original.derived(layer, summary);
        };
        if self.street.is_none() && !self.lines_changed {
            return self.original.derived(layer, summary);
        }
        let trees = match &self.street {
            None => old.trees.clone(),
            Some(street) => {
                let mut trees = (*old.trees).clone();
                let mut scratch = walk::TreeScratch::new(street);
                let mut tree = |s: usize| {
                    let v = layer.stop_vertex[s];
                    (v >= 0).then(|| {
                        walk::walk_distance_tree_with(
                            street,
                            v as usize,
                            walk::EGRESS_LIMIT_MM,
                            &mut scratch,
                        )
                    })
                };
                for (s, t) in trees.iter_mut().enumerate() {
                    // a walk that the new links change passes one of the
                    // touched vertices, which it reached as before
                    let changed = t.as_ref().is_some_and(|t| {
                        self.touched
                            .iter()
                            .any(|v| t.binary_search_by_key(v, |x| x.0).is_ok())
                    });
                    if changed {
                        *t = tree(s);
                    }
                }
                for s in trees.len()..layer.stop_ids.len() {
                    trees.push(tree(s));
                }
                trees.into()
            }
        };
        // a build has no pattern without trips
        let live: Vec<Vec<u32>> = layer
            .patterns_for_stop
            .iter()
            .map(|list| {
                list.iter()
                    .copied()
                    .filter(|&p| !layer.patterns[p as usize].trips.is_empty())
                    .collect()
            })
            .collect();
        let transfers = walk::find_transfers_on(&layer, &live, &trees);
        let data = TransitData {
            transfers: transfers.into(),
            trees,
        };
        self.original
            .derived_with(self.street, layer, data, summary)
    }

    fn street(&self) -> &StreetNetwork {
        match &self.street {
            Some(s) => s,
            None => self.original.street_arc(),
        }
    }

    /// The running time and the line of each stretch between consecutive
    /// stops of `stops` (indices of the layer).
    fn stretches(
        &mut self,
        layer: &TransitLayer,
        stops: &[u32],
        times: &StretchTimes,
        label: &str,
    ) -> Result<(Vec<i32>, Vec<Line>), RouteError> {
        let n = stops.len().saturating_sub(1);
        match times {
            StretchTimes::Speed(v) if !(v.is_finite() && *v > 0.0) => {
                return Err(invalid(
                    label,
                    format!("speed must be a positive number of km/h, not {v}"),
                ))
            }
            StretchTimes::Times(t) if t.len() != n => {
                return Err(invalid(
                    label,
                    format!(
                        "times must have one time for each of the {n} stretches between stops, \
                         not {}",
                        t.len()
                    ),
                ))
            }
            StretchTimes::Times(t) => {
                if let Some(bad) = t.iter().find(|&&x| x <= 0) {
                    return Err(invalid(
                        label,
                        format!("times must be whole seconds above 0, not {bad}"),
                    ));
                }
            }
            StretchTimes::Speed(_) => {}
        }
        let id = |s: u32| layer.stop_ids[s as usize].as_str();
        let at = |s: u32| (layer.stop_lat[s as usize], layer.stop_lon[s as usize]);
        for &s in stops {
            let (lat, lon) = at(s);
            if !(lat.is_finite() && lon.is_finite()) {
                return Err(invalid(
                    label,
                    format!("stop '{}' has no coordinates", id(s)),
                ));
            }
        }
        let net = match &self.street {
            Some(s) => s,
            None => self.original.street_arc().as_ref(),
        };
        let places: Vec<_> = stops
            .iter()
            .map(|&s| self.finder.place(net, at(s).0, at(s).1))
            .collect();
        let (mut runs, mut lines) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for k in 0..n {
            let (a, b) = (stops[k], stops[k + 1]);
            let path = match (&places[k], &places[k + 1]) {
                (Some(pa), Some(pb)) => self.finder.path(net, pa, pb),
                _ => None,
            };
            match times {
                StretchTimes::Speed(kmh) => {
                    for (s, place) in [(a, &places[k]), (b, &places[k + 1])] {
                        if place.is_none() {
                            return Err(invalid(
                                label,
                                format!(
                                    "stop '{}' has no street a car may use within 1.6 km, so \
                                     the time of its stretches cannot be made from speed: give \
                                     times",
                                    id(s)
                                ),
                            ));
                        }
                    }
                    let Some(path) = &path else {
                        return Err(invalid(
                            label,
                            format!(
                                "there is no way along the streets cars may use from stop '{}' \
                                 to stop '{}', so the time of the stretch cannot be made from \
                                 speed: give times",
                                id(a),
                                id(b)
                            ),
                        ));
                    };
                    // millimetres over km/h: seconds = mm * 3.6 / (1000 * kmh)
                    let seconds = (path.mm as f64 * 3.6 / (1000.0 * kmh) + 0.5).floor();
                    if seconds > f64::from(i32::MAX) {
                        return Err(invalid(
                            label,
                            format!(
                                "at {kmh} km/h the stretch from stop '{}' to stop '{}' would \
                                 take too long to be a time of a day",
                                id(a),
                                id(b)
                            ),
                        ));
                    }
                    runs.push((seconds as i32).max(1));
                }
                StretchTimes::Times(t) => runs.push(t[k]),
            }
            lines.push(match path {
                Some(p) if p.points.len() >= 2 => p.points,
                Some(p) => vec![p.points[0], p.points[0]],
                None => {
                    let ((la, lo), (lb, lob)) = (at(a), at(b));
                    vec![[lo, la], [lob, lb]]
                }
            });
        }
        Ok((runs, lines))
    }
}

/// The index of each stop id of `ids` in the layer; an error naming the
/// first that is not a stop of the network, and the first that follows
/// itself.
fn stops_of(layer: &TransitLayer, ids: &[&String], label: &str) -> Result<Vec<u32>, RouteError> {
    let wanted: HashSet<&str> = ids.iter().map(|s| s.as_str()).collect();
    let index: HashMap<&str, u32> = layer
        .stop_ids
        .iter()
        .enumerate()
        .filter(|(_, id)| wanted.contains(id.as_str()))
        .map(|(k, id)| (id.as_str(), k as u32))
        .collect();
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(&s) = index.get(id.as_str()) else {
            return Err(invalid(
                label,
                format!(
                    "the network has no stop with the stop_id '{id}' (ids are feed_id:stop_id, \
                     as in the table of pattern stops, or the id of a stop added by add_stops)"
                ),
            ));
        };
        if out.last() == Some(&s) {
            return Err(invalid(
                label,
                format!("stop '{id}' is given twice in a row"),
            ));
        }
        out.push(s);
    }
    Ok(out)
}

/// The fields of the selection that a modification without one must
/// leave empty.
fn no_selection(m: &TransitModification, direction: bool, label: &str) -> Result<(), RouteError> {
    let set = [
        ("direction_id", direction && m.direction_id.is_some()),
        ("pattern", !m.patterns.is_empty()),
        ("trip_id", !m.trip_ids.is_empty()),
        ("start", m.start.is_some()),
        ("end", m.end.is_some()),
    ];
    match set.iter().find(|x| x.1) {
        Some((name, _)) => Err(invalid(
            label,
            format!("{name} does not apply to this modification, which selects no trips"),
        )),
        None => Ok(()),
    }
}

fn check_dwell(dwell: i32, label: &str) -> Result<(), RouteError> {
    if dwell < 0 {
        return Err(invalid(
            label,
            format!("dwell must not be negative, not {dwell}"),
        ));
    }
    Ok(())
}

/// One line through the lines of consecutive stretches, and where each
/// stop is along it: at the joints.
fn joined(hops: &[Line]) -> (Line, ShapeCuts) {
    let mut out: Line = Vec::new();
    let mut cuts = Vec::with_capacity(hops.len() + 1);
    cuts.push((0u32, 0f32));
    for hop in hops {
        let skip = usize::from(!out.is_empty() && out.last() == hop.first());
        out.extend_from_slice(&hop[skip..]);
        cuts.push((out.len().saturating_sub(1) as u32, 0.0));
    }
    if out.len() == 1 {
        out.push(out[0]);
    }
    (out, cuts.into())
}

/// A name that no shape of the layer has: `<base>:shape<k>`, `k` from 1.
fn shape_id(layer: &TransitLayer, base: &str) -> String {
    let mut k = 1u64;
    loop {
        let id = format!("{base}:shape{k}");
        if !layer.shape_ids.contains(&id) {
            return id;
        }
        k += 1;
    }
}

/// Add a pattern to the layer, drawn along `hops` (without a shape when
/// `None`); its index.
fn push_pattern(
    layer: &mut TransitLayer,
    pattern: Pattern,
    route: u32,
    hops: Option<&[Line]>,
) -> usize {
    let p = layer.patterns.len();
    for &s in pattern.stops.iter() {
        let list = &mut layer.patterns_for_stop[s as usize];
        if !list.contains(&(p as u32)) {
            list.push(p as u32);
        }
    }
    let shape = hops.filter(|h| !h.is_empty()).map(|hops| {
        let (line, cuts) = joined(hops);
        let id = shape_id(layer, &pattern.route_id);
        layer.shapes.push(line);
        layer.shape_ids.push(id);
        ((layer.shapes.len() - 1) as u32, cuts)
    });
    // the lists go by pattern
    while layer.pattern_shape.len() < p {
        layer.pattern_shape.push(None);
    }
    while layer.pattern_shape_cuts.len() < p {
        layer.pattern_shape_cuts.push(None);
    }
    match shape {
        Some((s, cuts)) => {
            layer.pattern_shape.push(Some(s));
            layer.pattern_shape_cuts.push(Some(cuts));
        }
        None => {
            layer.pattern_shape.push(None);
            layer.pattern_shape_cuts.push(None);
        }
    }
    layer.pattern_route.push(route);
    layer.patterns.push(pattern);
    p
}

/// [`TransitChange::AddStops`].
pub(super) fn add_stops(
    layer: &mut TransitLayer,
    state: &mut State,
    m: &TransitModification,
    label: &str,
) -> Result<Counts, RouteError> {
    let TransitChange::AddStops { stops } = &m.change else {
        unreachable!("called for add_stops")
    };
    if !m.route_ids.is_empty() {
        return Err(invalid(
            label,
            "route_id does not apply to this modification, which selects no trips".into(),
        ));
    }
    no_selection(m, true, label)?;
    if stops.is_empty() {
        return Err(invalid(label, "no stop was given".into()));
    }
    let existing: HashSet<&str> = layer.stop_ids.iter().map(String::as_str).collect();
    let mut seen = HashSet::new();
    for s in stops {
        if s.stop_id.is_empty() {
            return Err(invalid(label, "a stop has an empty stop_id".into()));
        }
        if existing.contains(s.stop_id.as_str()) {
            return Err(invalid(
                label,
                format!(
                    "the network already has a stop with the stop_id '{}'",
                    s.stop_id
                ),
            ));
        }
        if !seen.insert(s.stop_id.as_str()) {
            return Err(invalid(
                label,
                format!("the stop_id '{}' is given twice", s.stop_id),
            ));
        }
        let place = (-90.0..=90.0).contains(&s.lat) && (-180.0..=180.0).contains(&s.lon);
        if !place {
            return Err(invalid(
                label,
                format!(
                    "stop '{}' has coordinates that are not a place (lat {}, lon {})",
                    s.stop_id, s.lat, s.lon
                ),
            ));
        }
    }
    drop(existing);
    if state.street().elevation() != crate::Elevation::None {
        return Err(invalid(
            label,
            "stops cannot be added to a network built with an elevation raster: linking a stop \
             cuts a street in two, and the slope costs of the two parts cannot be made without \
             the raster"
                .into(),
        ));
    }
    let original = state.original;
    let street = state.street.get_or_insert_with(|| {
        // the scenario's own streets; the hierarchies and grid links kept
        // with the original are not those of the copy
        let mut s = original.street_arc().as_ref().clone();
        s.forget_kept();
        s
    });
    let first = layer.stop_ids.len();
    for s in stops {
        layer.stop_ids.push(s.stop_id.clone());
        layer.stop_lat.push(s.lat);
        layer.stop_lon.push(s.lon);
        layer.stop_vertex.push(-1);
        layer
            .stop_names
            .push(s.stop_name.clone().filter(|n| !n.is_empty()));
        layer.patterns_for_stop.push(Vec::new());
    }
    match layer.link_new_stops(street, first) {
        Ok(touched) => state.touched.extend(touched),
        Err(s) => {
            return Err(invalid(
                label,
                format!(
                    "stop '{}' (lat {}, lon {}) has no street that can be walked within 1.6 km, \
                     so it cannot be linked to the streets",
                    layer.stop_ids[s], layer.stop_lat[s], layer.stop_lon[s]
                ),
            ))
        }
    }
    Ok(Counts {
        stops: stops.len() as u32,
        ..Counts::default()
    })
}

/// The service of every day from the first to the last date on which
/// some trip of the layer runs, added to the layer unless it is there.
fn every_day(layer: &mut TransitLayer, label: &str) -> Result<u32, RouteError> {
    let dates = crate::inspect::transit_service_dates(layer)
        .map_err(|e| invalid(label, format!("no service_id was given, and {e}")))?;
    let (Some(&first), Some(&last)) = (dates.first(), dates.last()) else {
        return Err(invalid(
            label,
            "no service_id was given, and no trip of the network runs on any date, so there \
             are no days for the new route to run on"
                .into(),
        ));
    };
    let calendar = Some(([true; 7], first as i32, last as i32));
    let mut k = 1u64;
    loop {
        let id = if k == 1 {
            EVERY_DAY.to_string()
        } else {
            format!("{EVERY_DAY}:{k}")
        };
        match layer.service_ids.iter().position(|s| *s == id) {
            None => {
                layer.service_ids.push(id);
                layer.services.push(Service {
                    calendar,
                    exceptions: HashMap::new(),
                });
                return Ok((layer.services.len() - 1) as u32);
            }
            Some(s)
                if layer.services[s].calendar == calendar
                    && layer.services[s].exceptions.is_empty() =>
            {
                return Ok(s as u32)
            }
            Some(_) => k += 1,
        }
    }
}

/// [`TransitChange::AddRoute`].
pub(super) fn add_route(
    layer: &mut TransitLayer,
    state: &mut State,
    m: &TransitModification,
    label: &str,
) -> Result<Counts, RouteError> {
    let TransitChange::AddRoute {
        stops,
        headways,
        times,
        dwell,
        mode,
        route_short_name,
        service_id,
    } = &m.change
    else {
        unreachable!("called for add_route")
    };
    let [route_id] = m.route_ids.as_slice() else {
        return Err(invalid(
            label,
            format!("a new route has one route_id, not {}", m.route_ids.len()),
        ));
    };
    if route_id.is_empty() {
        return Err(invalid(label, "the route_id is empty".into()));
    }
    no_selection(m, false, label)?;
    if let Some(d) = m.direction_id.filter(|&d| d > 1) {
        return Err(invalid(
            label,
            format!("direction_id must be 0 or 1, not {d}"),
        ));
    }
    check_dwell(*dwell, label)?;
    use crate::TransitMode::*;
    let route_type = match mode {
        Tram => 0,
        Subway => 1,
        Rail => 2,
        Bus => 3,
        Ferry => 4,
        CableCar => 5,
        Gondola => 6,
        Funicular => 7,
    };
    let short_name = route_short_name.clone().filter(|n| !n.is_empty());
    // the route: a new one, or one a scenario added, for its other way
    let exists = layer.routes.iter().any(|r| r.route_id == *route_id)
        || layer.patterns.iter().any(|p| p.route_id == *route_id);
    let route = if !exists {
        None
    } else if !state.added.contains(route_id) {
        return Err(invalid(
            label,
            format!(
                "the network already has a route with the route_id '{route_id}': a new route \
                 needs an id of its own"
            ),
        ));
    } else {
        let r = layer
            .routes
            .iter()
            .position(|r| r.route_id == *route_id)
            .expect("a route added by a scenario");
        let info = &layer.routes[r];
        if info.route_type != route_type || info.short_name != short_name {
            return Err(invalid(
                label,
                format!(
                    "route '{route_id}' was added with another mode or route_short_name: the \
                     patterns of a route have the same ones"
                ),
            ));
        }
        let used: Vec<Option<u8>> = layer
            .patterns
            .iter()
            .filter(|p| p.route_id == *route_id)
            .flat_map(|p| p.trips.iter().map(|t| t.direction_id))
            .collect();
        let free = m.direction_id.is_some()
            && used.iter().all(Option::is_some)
            && !used.contains(&m.direction_id);
        if !free {
            return Err(invalid(
                label,
                format!(
                    "route '{route_id}' was added already: another pattern of it needs a \
                     direction_id (0 or 1) that its patterns do not have yet, and they must \
                     all have one"
                ),
            ));
        }
        Some(r as u32)
    };
    if stops.len() < 2 {
        return Err(invalid(
            label,
            format!("a route needs at least 2 stops, not {}", stops.len()),
        ));
    }
    let stop_index = stops_of(layer, &stops.iter().collect::<Vec<_>>(), label)?;
    // the periods, in order
    if headways.is_empty() {
        return Err(invalid(label, "no headway was given".into()));
    }
    let mut periods: Vec<HeadwayPeriod> = headways.clone();
    periods.sort_by_key(|p| (p.start, p.end));
    for p in &periods {
        if p.start >= p.end {
            return Err(invalid(
                label,
                format!(
                    "a period of headways must end after it starts (start {} s, end {} s)",
                    p.start, p.end
                ),
            ));
        }
        if p.headway <= 0 {
            return Err(invalid(
                label,
                format!("a headway must be above 0 seconds, not {}", p.headway),
            ));
        }
    }
    if let Some(w) = periods.windows(2).find(|w| w[1].start < w[0].end) {
        return Err(invalid(
            label,
            format!(
                "the periods of headways overlap: one ends at {} and another starts at {}",
                super::clock(w[0].end),
                super::clock(w[1].start)
            ),
        ));
    }
    let service = match service_id {
        Some(id) => {
            let mut found = (0..layer.service_ids.len()).filter(|&s| layer.service_ids[s] == *id);
            match (found.next(), found.next()) {
                (Some(s), None) => s as u32,
                (None, _) => {
                    return Err(invalid(
                        label,
                        format!("the network has no service with the service_id '{id}'"),
                    ))
                }
                (Some(_), Some(_)) => {
                    return Err(invalid(
                        label,
                        format!(
                            "several feeds of the network have a service with the service_id \
                             '{id}', so it does not say on which days the route runs"
                        ),
                    ))
                }
            }
        }
        None => every_day(layer, label)?,
    };
    let (runs, lines) = state.stretches(layer, &stop_index, times, label)?;
    // the times of the trip, from second 0
    let n = stop_index.len();
    let (mut arrivals, mut departures_) = (vec![0i32; n], vec![0i32; n]);
    let mut t = 0i64;
    for k in 1..n {
        t += i64::from(runs[k - 1]);
        arrivals[k] = i32::try_from(t).map_err(|_| too_large(label, route_id))?;
        if k + 1 < n {
            t += i64::from(*dwell);
        }
        departures_[k] = i32::try_from(t).map_err(|_| too_large(label, route_id))?;
    }
    let used: HashSet<&str> = layer
        .patterns
        .iter()
        .filter(|p| p.route_id == *route_id)
        .flat_map(|p| p.trips.iter().map(|t| t.trip_id.as_str()))
        .collect();
    let mut k = 1u64;
    let trip_id = loop {
        let id = format!("{route_id}:{k}");
        if !used.contains(id.as_str()) {
            break id;
        }
        k += 1;
    };
    drop(used);
    let pattern_stops = stop_index.clone();
    let route = match route {
        Some(r) => r,
        None => {
            // the agency of the routes that call at its stops, when
            // they have the same one; of all routes, when none calls
            let mut at_stops: Vec<u32> = pattern_stops
                .iter()
                .flat_map(|&s| layer.patterns_for_stop[s as usize].iter())
                .filter_map(|&p| layer.pattern_route.get(p as usize).copied())
                .collect();
            at_stops.sort_unstable();
            at_stops.dedup();
            if at_stops.is_empty() {
                at_stops = (0..layer.routes.len() as u32).collect();
            }
            let agency = at_stops.first().and_then(|&first| {
                let first = &layer.routes[first as usize];
                at_stops
                    .iter()
                    .map(|&r| &layer.routes[r as usize])
                    .all(|r| r.agency_id == first.agency_id && r.agency_name == first.agency_name)
                    .then(|| (first.agency_id.clone(), first.agency_name.clone()))
            });
            let (agency_id, agency_name) = agency.unwrap_or((None, None));
            layer.routes.push(RouteInfo {
                agency_id,
                agency_name,
                route_id: route_id.clone(),
                short_name,
                long_name: None,
                route_type,
            });
            state.added.insert(route_id.clone());
            (layer.routes.len() - 1) as u32
        }
    };
    let frequencies: Vec<FrequencyEntry> = periods
        .iter()
        .map(|p| FrequencyEntry {
            start: p.start,
            end: p.end,
            headway: p.headway,
            exact: false,
        })
        .collect();
    let after = frequencies
        .iter()
        .map(|e| departures(e.start, e.end, e.headway))
        .sum();
    let pattern = Pattern {
        route_id: route_id.clone(),
        route_type,
        stops: stop_index.into(),
        pickups: vec![true; n].into(),
        dropoffs: vec![true; n].into(),
        trips: vec![TripSchedule {
            trip_id,
            direction_id: m.direction_id,
            block_id: None,
            service,
            arrivals,
            departures: departures_,
            frequencies,
        }]
        .into(),
        services: vec![service],
        has_frequencies: true,
        has_schedules: false,
    };
    push_pattern(layer, pattern, route, Some(&lines));
    state.lines_changed = true;
    Ok(Counts {
        patterns: 1,
        departures_after: after,
        ..Counts::default()
    })
}

/// The times of `trip` on the new way: those of the stretch `(a, b)` of
/// its pattern replaced by `runs`, with `dwell` at the stops in between.
fn rerouted(
    trip: &TripSchedule,
    (a, b): (usize, usize),
    runs: &[i32],
    dwell: i32,
    label: &str,
) -> Result<(Vec<i32>, Vec<i32>), RouteError> {
    let n = trip.arrivals.len().min(trip.departures.len());
    let wide = |t: &[i32]| t.iter().map(|&x| i64::from(x)).collect::<Vec<i64>>();
    let (arr, dep) = (wide(&trip.arrivals), wide(&trip.departures));
    let mut new_arr: Vec<i64> = arr[..=a].to_vec();
    let mut new_dep: Vec<i64> = dep[..=a].to_vec();
    let mut t = dep[a];
    for (k, &run) in runs.iter().enumerate() {
        t += i64::from(run);
        if k + 1 < runs.len() {
            new_arr.push(t);
            t += i64::from(dwell);
            new_dep.push(t);
        }
    }
    let shift = t - arr[b];
    for j in b..n {
        new_arr.push(arr[j] + shift);
        new_dep.push(dep[j] + shift);
    }
    let fit = |times: Vec<i64>| -> Result<Vec<i32>, RouteError> {
        times
            .into_iter()
            .map(i32::try_from)
            .collect::<Result<_, _>>()
            .map_err(|_| too_large(label, &trip.trip_id))
    };
    Ok((fit(new_arr)?, fit(new_dep)?))
}

/// [`TransitChange::Reroute`].
pub(super) fn reroute(
    layer: &mut TransitLayer,
    state: &mut State,
    m: &TransitModification,
    label: &str,
) -> Result<Counts, RouteError> {
    let TransitChange::Reroute {
        from_stop_id,
        to_stop_id,
        via,
        times,
        dwell,
    } = &m.change
    else {
        unreachable!("called for reroute")
    };
    check_dwell(*dwell, label)?;
    let selected = select(layer, m, label)?;
    let period = Period::of(m);
    let mut way: Vec<&String> = vec![from_stop_id];
    way.extend(via.iter());
    way.push(to_stop_id);
    // (the two ends may be the one stop of a loop, with stops in between)
    let way_index = if via.is_empty() {
        let ends = stops_of(layer, &[from_stop_id], label)?;
        let to = layer
            .stop_ids
            .iter()
            .position(|s| s == to_stop_id)
            .expect("checked by the selection");
        vec![ends[0], to as u32]
    } else {
        stops_of(layer, &way, label)?
    };
    if way_index.len() == 2 && way_index[0] == way_index[1] {
        return Err(invalid(
            label,
            format!("a way from stop '{from_stop_id}' back to itself needs stops in between (via)"),
        ));
    }
    let (runs, lines) = state.stretches(layer, &way_index, times, label)?;
    let via_index = &way_index[1..way_index.len() - 1];
    let mut counts = Counts::default();
    for sel in &selected {
        let source = sel.pattern;
        let (a, b) = sel.stretch;
        let old = &layer.patterns[source];
        let mut stops: Vec<u32> = old.stops[..=a].to_vec();
        stops.extend_from_slice(via_index);
        stops.extend_from_slice(&old.stops[b..]);
        let flags = |f: &[bool]| -> Vec<bool> {
            let mut out = f[..=a].to_vec();
            out.extend(std::iter::repeat(true).take(via_index.len()));
            out.extend_from_slice(&f[b..]);
            out
        };
        let (pickups, dropoffs) = (flags(&old.pickups), flags(&old.dropoffs));
        // the trips that go and those that stay
        let mut is_chosen = vec![false; old.trips.len()];
        sel.trips.iter().for_each(|&t| is_chosen[t] = true);
        let mut used: HashSet<String> = layer
            .patterns
            .iter()
            .filter(|p| p.route_id == old.route_id)
            .flat_map(|p| p.trips.iter().map(|t| t.trip_id.clone()))
            .collect();
        let (mut stay, mut go) = (Vec::new(), Vec::new());
        for (t, trip) in old.trips.iter().enumerate() {
            if !is_chosen[t] {
                stay.push(trip.clone());
                continue;
            }
            let (arrivals, departures_) = rerouted(trip, (a, b), &runs, *dwell, label)?;
            if !trip.is_frequency() {
                counts.trips_before += 1;
                counts.trips_after += 1;
                go.push(TripSchedule {
                    arrivals,
                    departures: departures_,
                    ..trip.clone()
                });
                continue;
            }
            let (mut inside, mut outside) = (Vec::new(), Vec::new());
            for e in &trip.frequencies {
                let (before, part, after) = cut(e, &period);
                outside.extend(before);
                inside.extend(part);
                outside.extend(after);
            }
            let n: u64 = inside
                .iter()
                .map(|e| departures(e.start, e.end, e.headway))
                .sum();
            counts.departures_before += n;
            counts.departures_after += n;
            let trip_id = if outside.is_empty() {
                trip.trip_id.clone()
            } else {
                stay.push(TripSchedule {
                    frequencies: outside,
                    ..trip.clone()
                });
                free_id(&trip.trip_id, 'r', &mut used)
            };
            go.push(TripSchedule {
                trip_id,
                arrivals,
                departures: departures_,
                frequencies: inside,
                ..trip.clone()
            });
        }
        if go.is_empty() {
            continue;
        }
        counts.patterns += 1;
        let target = layer.patterns.iter().position(|p| {
            p.route_id == old.route_id
                && p.route_type == old.route_type
                && *p.stops == *stops
                && *p.pickups == *pickups
                && *p.dropoffs == *dropoffs
        });
        if target == Some(source) {
            // the same stops (nothing in between, before or after): the
            // trips stay in the pattern, with their new times
            stay.extend(go);
            sort_trips(&mut stay);
            let pattern = &mut layer.patterns[source];
            pattern.trips = stay.into();
            refresh(pattern);
            continue;
        }
        let target = match target {
            Some(t) => t,
            None => {
                // drawn along the old pattern outside the stretch
                let hops: Option<Vec<Line>> = match pattern_hops(layer, source) {
                    None => None,
                    Some(Some(old_hops)) => {
                        let mut hops = old_hops[..a].to_vec();
                        hops.extend(lines.iter().cloned());
                        hops.extend_from_slice(&old_hops[b..]);
                        Some(hops)
                    }
                    Some(None) => {
                        // every stretch of the pattern, as those of a new
                        // route with its times given
                        let all = StretchTimes::Times(vec![1; stops.len() - 1]);
                        Some(state.stretches(layer, &stops, &all, label)?.1)
                    }
                };
                let old = &layer.patterns[source];
                let pattern = Pattern {
                    route_id: old.route_id.clone(),
                    route_type: old.route_type,
                    stops: stops.into(),
                    pickups: pickups.into(),
                    dropoffs: dropoffs.into(),
                    ..Pattern::default()
                };
                let route = layer.pattern_route.get(source).copied().unwrap_or(0);
                push_pattern(layer, pattern, route, hops.as_deref())
            }
        };
        let pattern = &mut layer.patterns[source];
        pattern.trips = stay.into();
        refresh(pattern);
        let pattern = &mut layer.patterns[target];
        let mut trips: Vec<TripSchedule> = pattern.trips.to_vec();
        trips.extend(go);
        sort_trips(&mut trips);
        pattern.trips = trips.into();
        refresh(pattern);
        state.lines_changed = true;
    }
    if counts.patterns == 0 {
        return Err(invalid(
            label,
            format!(
                "no trip of the routes {} selected was sent another way",
                quoted(&m.route_ids)
            ),
        ));
    }
    Ok(counts)
}
