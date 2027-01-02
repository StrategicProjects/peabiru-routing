//! Public transport in a saved network: the layer (feeds, stops,
//! services, patterns with their trips, shapes) and the walking tables
//! (transfers and the streets reached on foot from each stop), written
//! and read here.
//!
//! Everything is saved as it is but the list of the patterns that call
//! at each stop, which is made again when reading, from the patterns and
//! exactly as the build makes it. Maps are written in the order of their
//! keys, so that the bytes do not depend on the order of a hash map.

use super::layer::{
    DroppedTrips, FeedReport, FrequencyEntry, Pattern, RouteInfo, Service, ShapeCuts, TransitLayer,
    TripSchedule,
};
use super::matrix::TransitData;
use crate::saved::io::{all_below, Read, Sink, Source};

/// A list of (stop or vertex, time or distance) pairs for each stop.
pub(crate) type Lists = Vec<Vec<(u32, i32)>>;

fn save_dropped(d: &DroppedTrips, to: &mut Sink) {
    // every field by name: a new reason does not compile here
    let DroppedTrips {
        no_stop_times,
        unknown_stop,
        unknown_route,
        unknown_service,
        missing_end_time,
        negative_time,
        invalid_frequencies,
    } = *d;
    let all = [
        no_stop_times,
        unknown_stop,
        unknown_route,
        unknown_service,
        missing_end_time,
        negative_time,
        invalid_frequencies,
    ];
    to.column(all.len(), all.iter().map(|&n| n as u64));
}

fn load_dropped(from: &mut Source) -> Read<DroppedTrips> {
    let v: Vec<u64> = from.vec_of(7, "trips left out")?;
    let n = |i: usize| usize::try_from(v[i]).map_err(|_| "trips left out: a count out of range");
    Ok(DroppedTrips {
        no_stop_times: n(0)?,
        unknown_stop: n(1)?,
        unknown_route: n(2)?,
        unknown_service: n(3)?,
        missing_end_time: n(4)?,
        negative_time: n(5)?,
        invalid_frequencies: n(6)?,
    })
}

/// The section of the feeds: their ids and what loading each found.
pub(crate) fn save_feeds(layer: &TransitLayer, to: &mut Sink) {
    let ids = &layer.feed_ids;
    to.strings(ids.len(), ids.iter().map(String::as_str));
    let reports = &layer.feed_reports;
    let paths: Vec<String> = reports
        .iter()
        .map(|r| r.path.to_string_lossy().into_owned())
        .collect();
    to.strings(paths.len(), paths.iter().map(String::as_str));
    to.bools(reports.len(), reports.iter().map(|r| r.no_agency));
    to.offsets(
        reports.len(),
        reports.iter().map(|r| r.tables_in_subfolder.len()),
    );
    let tables = reports.iter().flat_map(|r| &r.tables_in_subfolder);
    to.strings(tables.clone().count(), tables.map(String::as_str));
    for r in reports {
        save_dropped(&r.dropped_trips, to);
    }
    save_dropped(&layer.dropped_trips, to);
}

/// The section of the stops.
pub(crate) fn save_stops(layer: &TransitLayer, to: &mut Sink) {
    let n = layer.stop_ids.len();
    to.strings(n, layer.stop_ids.iter().map(String::as_str));
    to.vec(&layer.stop_lat);
    to.vec(&layer.stop_lon);
    to.vec(&layer.stop_vertex);
    to.opt_strings(
        layer.stop_names.len(),
        layer.stop_names.iter().map(Option::as_deref),
    );
}

/// The section of the services: their ids, calendars and exceptions (by
/// date).
pub(crate) fn save_services(layer: &TransitLayer, to: &mut Sink) {
    let ids = &layer.service_ids;
    to.strings(ids.len(), ids.iter().map(String::as_str));
    let s = &layer.services;
    let n = s.len();
    to.bools(n, s.iter().map(|s| s.calendar.is_some()));
    let cal = |s: &Service| s.calendar.unwrap_or_default();
    to.column(
        n,
        s.iter().map(|s| {
            let days = cal(s).0;
            (0..7).fold(0u8, |m, d| m | (u8::from(days[d]) << d))
        }),
    );
    to.column(n, s.iter().map(|s| cal(s).1));
    to.column(n, s.iter().map(|s| cal(s).2));
    to.offsets(n, s.iter().map(|s| s.exceptions.len()));
    let mut dates: Vec<(u32, bool)> = Vec::new();
    for s in s {
        let at = dates.len();
        dates.extend(s.exceptions.iter().map(|(&d, &runs)| (d, runs)));
        dates[at..].sort_unstable();
    }
    to.column(dates.len(), dates.iter().map(|d| d.0));
    to.bools(dates.len(), dates.iter().map(|d| d.1));
}

/// The section of the routes and patterns, with the trips of each
/// pattern and their times.
pub(crate) fn save_patterns(layer: &TransitLayer, to: &mut Sink) {
    let r = &layer.routes;
    let n = r.len();
    to.opt_strings(n, r.iter().map(|r| r.agency_id.as_deref()));
    to.opt_strings(n, r.iter().map(|r| r.agency_name.as_deref()));
    to.strings(n, r.iter().map(|r| r.route_id.as_str()));
    to.opt_strings(n, r.iter().map(|r| r.short_name.as_deref()));
    to.opt_strings(n, r.iter().map(|r| r.long_name.as_deref()));
    to.column(n, r.iter().map(|r| r.route_type));

    let p = &layer.patterns;
    let n = p.len();
    to.strings(n, p.iter().map(|p| p.route_id.as_str()));
    to.column(n, p.iter().map(|p| p.route_type));
    to.vec(&layer.pattern_route);
    to.offsets(n, p.iter().map(|p| p.stops.len()));
    let calls = p.iter().map(|p| p.stops.len()).sum();
    to.column(calls, p.iter().flat_map(|p| p.stops.iter().copied()));
    // one flag per stop, whatever the vectors hold (they go together)
    let pick = p.iter().flat_map(|p| p.pickups.iter().copied());
    to.bools(pick.clone().count(), pick);
    let drop = p.iter().flat_map(|p| p.dropoffs.iter().copied());
    to.bools(drop.clone().count(), drop);
    to.offsets(n, p.iter().map(|p| p.services.len()));
    let services = p.iter().flat_map(|p| p.services.iter().copied());
    to.column(services.clone().count(), services);
    to.bools(n, p.iter().map(|p| p.has_frequencies));
    to.bools(n, p.iter().map(|p| p.has_schedules));
    to.bool(layer.has_frequencies);
    to.bool(layer.has_schedules);

    to.offsets(n, p.iter().map(|p| p.trips.len()));
    let trips = || p.iter().flat_map(|p| &p.trips);
    let n = trips().count();
    to.strings(n, trips().map(|t| t.trip_id.as_str()));
    to.column(n, trips().map(|t| t.service));
    // -1 for a trip without a direction
    to.column(n, trips().map(|t| t.direction_id.map_or(-1i32, i32::from)));
    to.opt_strings(n, trips().map(|t| t.block_id.as_deref()));
    let arr = trips().flat_map(|t| t.arrivals.iter().copied());
    to.column(arr.clone().count(), arr);
    let dep = trips().flat_map(|t| t.departures.iter().copied());
    to.column(dep.clone().count(), dep);
    to.offsets(n, trips().map(|t| t.frequencies.len()));
    let freqs = || trips().flat_map(|t| &t.frequencies);
    let n = freqs().count();
    to.column(n, freqs().map(|f| f.start));
    to.column(n, freqs().map(|f| f.end));
    to.column(n, freqs().map(|f| f.headway));
    to.bools(n, freqs().map(|f| f.exact));
}

/// The section of the shapes: the points of each, the shape of each
/// pattern and where its stops lie along it.
pub(crate) fn save_shapes(layer: &TransitLayer, to: &mut Sink) {
    let s = &layer.shapes;
    to.offsets(s.len(), s.iter().map(Vec::len));
    let points = || s.iter().flatten();
    let n = points().count();
    to.column(n, points().map(|p| p[0]));
    to.column(n, points().map(|p| p[1]));
    to.strings(s.len(), layer.shape_ids.iter().map(String::as_str));
    let of = &layer.pattern_shape;
    to.column(of.len(), of.iter().map(|s| s.map_or(-1, i64::from)));
    let cuts = &layer.pattern_shape_cuts;
    to.bools(cuts.len(), cuts.iter().map(Option::is_some));
    let len = |c: &Option<ShapeCuts>| c.as_ref().map_or(0, |c| c.len());
    to.offsets(cuts.len(), cuts.iter().map(len));
    let all = || cuts.iter().flatten().flat_map(|c| c.iter());
    let n = all().count();
    to.column(n, all().map(|c| c.0));
    to.column(n, all().map(|c| c.1));
}

fn save_lists(lists: &[&[(u32, i32)]], to: &mut Sink) {
    to.offsets(lists.len(), lists.iter().map(|l| l.len()));
    let n = lists.iter().map(|l| l.len()).sum();
    to.column(n, lists.iter().flat_map(|l| l.iter().map(|x| x.0)));
    to.column(n, lists.iter().flat_map(|l| l.iter().map(|x| x.1)));
}

/// The section of the transfers between stops (after whether the network
/// has walking tables at all).
pub(crate) fn save_transfers(data: Option<&TransitData>, to: &mut Sink) {
    to.bool(data.is_some());
    let lists: Vec<&[(u32, i32)]> = data.map_or(Vec::new(), |d| {
        d.transfers.iter().map(Vec::as_slice).collect()
    });
    save_lists(&lists, to);
}

/// The section of the streets reached on foot from each stop.
pub(crate) fn save_trees(data: Option<&TransitData>, to: &mut Sink) {
    let trees: &[Option<Vec<(u32, i32)>>] = data.map_or(&[], |d| &d.trees);
    to.bools(trees.len(), trees.iter().map(Option::is_some));
    let lists: Vec<&[(u32, i32)]> = trees.iter().map(|t| t.as_deref().unwrap_or(&[])).collect();
    save_lists(&lists, to);
}

/// The feeds section as read.
pub(crate) struct Feeds {
    feed_ids: Vec<String>,
    feed_reports: Vec<FeedReport>,
    dropped_trips: DroppedTrips,
}

/// Read the section of the feeds.
pub(crate) fn load_feeds(from: &mut Source) -> Read<Feeds> {
    let feed_ids = from.strings_any("feed ids")?;
    let paths = from.strings_any("feed files")?;
    let n = paths.len();
    let no_agency = from.bools(n, "feeds")?;
    let off = from.offsets(n, "feed tables")?;
    let mut tables = from.strings(off.total(), "feed tables")?.into_iter();
    let mut feed_reports = Vec::with_capacity(n);
    for (i, path) in paths.into_iter().enumerate() {
        feed_reports.push(FeedReport {
            path: path.into(),
            tables_in_subfolder: tables.by_ref().take(off.range(i).len()).collect(),
            no_agency: no_agency[i],
            dropped_trips: load_dropped(from)?,
        });
    }
    let dropped_trips = load_dropped(from)?;
    from.end()?;
    Ok(Feeds {
        feed_ids,
        feed_reports,
        dropped_trips,
    })
}

/// The stops section as read.
pub(crate) struct Stops {
    stop_ids: Vec<String>,
    stop_lat: Vec<f64>,
    stop_lon: Vec<f64>,
    stop_vertex: Vec<i32>,
    stop_names: Vec<Option<String>>,
}

impl Stops {
    pub(crate) fn n(&self) -> usize {
        self.stop_ids.len()
    }
}

impl Services {
    pub(crate) fn n(&self) -> usize {
        self.services.len()
    }
}

/// Read the section of the stops of a network of `n_vertices` street
/// vertices: an error for a stop linked to a vertex that does not exist.
pub(crate) fn load_stops(from: &mut Source, n_vertices: usize) -> Read<Stops> {
    let stop_ids = from.strings_any("stop ids")?;
    let n = stop_ids.len();
    if n > i32::MAX as usize {
        return Err(format!("stops: {n} of them"));
    }
    let stop_lat = from.vec_of(n, "stop latitudes")?;
    let stop_lon = from.vec_of(n, "stop longitudes")?;
    let stop_vertex: Vec<i32> = from.vec_of(n, "stop vertices")?;
    if let Some(v) = stop_vertex
        .iter()
        .find(|&&v| v < -1 || v as i64 >= n_vertices as i64)
    {
        return Err(format!("stop vertices: vertex {v} of {n_vertices}"));
    }
    let stop_names = from.opt_strings(n, "stop names")?;
    from.end()?;
    Ok(Stops {
        stop_ids,
        stop_lat,
        stop_lon,
        stop_vertex,
        stop_names,
    })
}

/// The services section as read.
pub(crate) struct Services {
    service_ids: Vec<String>,
    services: Vec<Service>,
}

/// Read the section of the services.
pub(crate) fn load_services(from: &mut Source) -> Read<Services> {
    let service_ids = from.strings_any("service ids")?;
    let n = service_ids.len();
    let has_calendar = from.bools(n, "calendars")?;
    let days: Vec<u8> = from.vec_of(n, "calendars")?;
    let start: Vec<i32> = from.vec_of(n, "calendars")?;
    let end: Vec<i32> = from.vec_of(n, "calendars")?;
    let off = from.offsets(n, "calendar dates")?;
    let dates: Vec<u32> = from.vec_of(off.total(), "calendar dates")?;
    let runs = from.bools(off.total(), "calendar dates")?;
    from.end()?;
    let mut services = Vec::with_capacity(n);
    for i in 0..n {
        if days[i] >= 1 << 7 {
            return Err("calendars: more than seven days".to_string());
        }
        let r = off.range(i);
        if dates[r.clone()].windows(2).any(|w| w[0] >= w[1]) {
            return Err("calendar dates: out of order".to_string());
        }
        services.push(Service {
            calendar: has_calendar[i].then(|| {
                let week = std::array::from_fn(|d| days[i] >> d & 1 == 1);
                (week, start[i], end[i])
            }),
            exceptions: r.map(|k| (dates[k], runs[k])).collect(),
        });
    }
    Ok(Services {
        service_ids,
        services,
    })
}

/// The routes and patterns section as read.
pub(crate) struct Patterns {
    routes: Vec<RouteInfo>,
    patterns: Vec<Pattern>,
    pattern_route: Vec<u32>,
    has_frequencies: bool,
    has_schedules: bool,
}

/// Read the section of the routes and patterns of a layer of `n_stops`
/// stops and `n_services` services. An error unless every pattern has a
/// stop, its stops and its trips' services exist, each trip has a time at
/// every stop, and the summaries kept with the patterns (their services,
/// whether they hold frequency or timetable trips) are those of their
/// trips.
pub(crate) fn load_patterns(
    from: &mut Source,
    n_stops: usize,
    n_services: usize,
) -> Read<Patterns> {
    let agency_ids = from.opt_strings_any("routes")?;
    let n = agency_ids.len();
    let agency_names = from.opt_strings(n, "routes")?;
    let route_ids = from.strings(n, "routes")?;
    let short_names = from.opt_strings(n, "routes")?;
    let long_names = from.opt_strings(n, "routes")?;
    let route_types: Vec<i32> = from.vec_of(n, "routes")?;
    let mut columns = (
        agency_ids.into_iter(),
        agency_names.into_iter(),
        route_ids.into_iter(),
        short_names.into_iter(),
        long_names.into_iter(),
    );
    let mut routes = Vec::with_capacity(n);
    for &route_type in &route_types {
        let mut next = || -> Option<RouteInfo> {
            Some(RouteInfo {
                agency_id: columns.0.next()?,
                agency_name: columns.1.next()?,
                route_id: columns.2.next()?,
                short_name: columns.3.next()?,
                long_name: columns.4.next()?,
                route_type,
            })
        };
        routes.push(next().ok_or("routes: a column too short")?);
    }

    let pattern_route_ids = from.strings_any("patterns")?;
    let n = pattern_route_ids.len();
    let pattern_types: Vec<i32> = from.vec_of(n, "patterns")?;
    let pattern_route: Vec<u32> = from.vec_of(n, "pattern routes")?;
    all_below(&pattern_route, routes.len(), "pattern routes")?;
    let stop_off = from.offsets(n, "pattern stops")?;
    let stops: Vec<u32> = from.vec_of(stop_off.total(), "pattern stops")?;
    all_below(&stops, n_stops, "pattern stops")?;
    let pickups = from.bools(stops.len(), "pattern stops")?;
    let dropoffs = from.bools(stops.len(), "pattern stops")?;
    let service_off = from.offsets(n, "pattern services")?;
    let services: Vec<u32> = from.vec_of(service_off.total(), "pattern services")?;
    let has_f = from.bools(n, "patterns")?;
    let has_s = from.bools(n, "patterns")?;
    let (has_frequencies, has_schedules) = (from.bool()?, from.bool()?);

    let trip_off = from.offsets(n, "trips")?;
    let n_trips = trip_off.total();
    let mut trip_ids = from.strings(n_trips, "trips")?.into_iter();
    let trip_service: Vec<u32> = from.vec_of(n_trips, "trip services")?;
    all_below(&trip_service, n_services, "trip services")?;
    let trip_direction: Vec<i32> = from.vec_of(n_trips, "trip directions")?;
    if let Some(d) = trip_direction.iter().find(|d| !(-1..=1).contains(*d)) {
        return Err(format!("trip directions: {d} is not 0, 1 or none"));
    }
    let mut trip_blocks = from.opt_strings(n_trips, "trip blocks")?.into_iter();
    let arrivals: Vec<i32> = from.vec()?;
    let departures: Vec<i32> = from.vec_of(arrivals.len(), "stop times")?;
    let freq_off = from.offsets(n_trips, "frequencies")?;
    let n_freq = freq_off.total();
    let start: Vec<i32> = from.vec_of(n_freq, "frequencies")?;
    let end: Vec<i32> = from.vec_of(n_freq, "frequencies")?;
    let headway: Vec<i32> = from.vec_of(n_freq, "frequencies")?;
    let exact = from.bools(n_freq, "frequencies")?;
    from.end()?;

    let mut patterns = Vec::with_capacity(n);
    let mut times = 0usize; // stop times taken so far
    for (p, route_id) in pattern_route_ids.into_iter().enumerate() {
        let r = stop_off.range(p);
        let n_calls = r.len();
        if n_calls == 0 {
            return Err("patterns: one without stops".to_string());
        }
        let mut trips = Vec::with_capacity(trip_off.range(p).len());
        for t in trip_off.range(p) {
            let at = times
                ..times
                    .checked_add(n_calls)
                    .filter(|&e| e <= arrivals.len())
                    .ok_or("stop times: fewer than the trips have stops")?;
            times = at.end;
            trips.push(TripSchedule {
                trip_id: trip_ids.next().ok_or("trips: an id missing")?,
                service: trip_service[t],
                direction_id: u8::try_from(trip_direction[t]).ok(),
                block_id: trip_blocks.next().ok_or("trips: a block missing")?,
                arrivals: arrivals[at.clone()].to_vec(),
                departures: departures[at].to_vec(),
                frequencies: freq_off
                    .range(t)
                    .map(|k| FrequencyEntry {
                        start: start[k],
                        end: end[k],
                        headway: headway[k],
                        exact: exact[k],
                    })
                    .collect(),
            });
        }
        let pattern = Pattern {
            route_id,
            route_type: pattern_types[p],
            stops: stops[r.clone()].to_vec().into(),
            pickups: pickups[r.clone()].to_vec().into(),
            dropoffs: dropoffs[r].to_vec().into(),
            trips: trips.into(),
            services: services[service_off.range(p)].to_vec(),
            has_frequencies: has_f[p],
            has_schedules: has_s[p],
        };
        // what the build derives from the trips
        let mut of_trips: Vec<u32> = pattern.trips.iter().map(|t| t.service).collect();
        of_trips.sort_unstable();
        of_trips.dedup();
        if pattern.services != of_trips
            || pattern.has_frequencies != pattern.trips.iter().any(TripSchedule::is_frequency)
            || pattern.has_schedules != pattern.trips.iter().any(|t| !t.is_frequency())
        {
            return Err("patterns: a summary that is not that of the trips".to_string());
        }
        patterns.push(pattern);
    }
    if times != arrivals.len() {
        return Err("stop times: more than the trips have stops".to_string());
    }
    if has_frequencies != patterns.iter().any(|p| p.has_frequencies)
        || has_schedules != patterns.iter().any(|p| p.has_schedules)
    {
        return Err("patterns: a summary that is not that of the trips".to_string());
    }
    Ok(Patterns {
        routes,
        patterns,
        pattern_route,
        has_frequencies,
        has_schedules,
    })
}

/// The patterns that call at each of `n_stops` stops, given the stops of each
/// pattern: once each and in order, as `TransitLayer::from_feeds` lists them.
fn patterns_by_stop<'a>(calls: impl Iterator<Item = &'a [u32]>, n_stops: usize) -> Vec<Vec<u32>> {
    let mut lists = vec![Vec::new(); n_stops];
    for (pattern, stops) in (0..).zip(calls) {
        for &s in stops {
            let list: &mut Vec<u32> = &mut lists[s as usize];
            // (one that calls twice is the last that was listed)
            if list.last() != Some(&pattern) {
                list.push(pattern);
            }
        }
    }
    lists
}

/// Read the section of the shapes and put the layer together. An error
/// unless each pattern's shape exists and, where the stops' places along
/// it are saved, there is one per stop, on the shape.
pub(crate) fn load_layer(
    feeds: Feeds,
    stops: Stops,
    services: Services,
    patterns: Patterns,
    from: &mut Source,
) -> Read<TransitLayer> {
    let off = from.offsets_any("shapes")?;
    let lon: Vec<f64> = from.vec_of(off.total(), "shape points")?;
    let lat: Vec<f64> = from.vec_of(off.total(), "shape points")?;
    let shapes: Vec<Vec<[f64; 2]>> = (0..off.n())
        .map(|i| off.range(i).map(|k| [lon[k], lat[k]]).collect())
        .collect();
    let shape_ids = from.strings(off.n(), "shape ids")?;
    let n = patterns.patterns.len();
    let of: Vec<i64> = from.vec_of(n, "pattern shapes")?;
    let mut pattern_shape = Vec::with_capacity(n);
    for &s in &of {
        pattern_shape.push(match s {
            -1 => None,
            s if s >= 0 && (s as u64) < shapes.len() as u64 => Some(s as u32),
            s => return Err(format!("pattern shapes: shape {s} of {}", shapes.len())),
        });
    }
    let has_cuts = from.bools(n, "shape cuts")?;
    let cut_off = from.offsets(n, "shape cuts")?;
    let segment: Vec<u32> = from.vec_of(cut_off.total(), "shape cuts")?;
    let fraction: Vec<f32> = from.vec_of(cut_off.total(), "shape cuts")?;
    from.end()?;
    let mut pattern_shape_cuts = Vec::with_capacity(n);
    for p in 0..n {
        let r = cut_off.range(p);
        if !has_cuts[p] {
            if !r.is_empty() {
                return Err("shape cuts: cuts of a pattern without them".to_string());
            }
            pattern_shape_cuts.push(None);
            continue;
        }
        // one location per stop, each a point of the pattern's shape (a
        // fraction of 1 or more stands for the next point)
        let points = pattern_shape[p].map_or(0, |s| shapes[s as usize].len());
        let on_shape = |k: usize| {
            let next = usize::from(fraction[k] >= 1.0);
            (segment[k] as usize).saturating_add(next) < points
        };
        if r.len() != patterns.patterns[p].stops.len() || !r.clone().all(on_shape) {
            return Err("shape cuts: not one per stop, on the pattern's shape".to_string());
        }
        let cuts: ShapeCuts = r.map(|k| (segment[k], fraction[k])).collect();
        pattern_shape_cuts.push(Some(cuts));
    }

    let calls = patterns.patterns.iter().map(|p| &p.stops[..]);
    let patterns_for_stop = patterns_by_stop(calls, stops.stop_ids.len());
    if services.service_ids.len() != services.services.len() {
        return Err("services: ids and calendars apart".to_string());
    }
    // Every field by name: a field added to the layer and not saved does
    // not compile here.
    Ok(TransitLayer {
        feed_ids: feeds.feed_ids,
        stop_ids: stops.stop_ids.into(),
        stop_lat: stops.stop_lat.into(),
        stop_lon: stops.stop_lon.into(),
        stop_vertex: stops.stop_vertex.into(),
        services: services.services.into(),
        patterns: patterns.patterns,
        patterns_for_stop: patterns_for_stop.into(),
        has_frequencies: patterns.has_frequencies,
        has_schedules: patterns.has_schedules,
        dropped_trips: feeds.dropped_trips,
        feed_reports: feeds.feed_reports,
        stop_names: stops.stop_names.into(),
        service_ids: services.service_ids.into(),
        routes: patterns.routes.into(),
        pattern_route: patterns.pattern_route,
        pattern_shape,
        pattern_shape_cuts: pattern_shape_cuts.into(),
        shapes: shapes.into(),
        shape_ids: shape_ids.into(),
    })
}

/// Lists of `(index, millimetres)` with every index below `bound`, read
/// straight from the section (these are the largest tables of a network).
fn load_lists(from: &mut Source, n: usize, bound: usize, what: &str) -> Read<Vec<Vec<(u32, i32)>>> {
    let off = from.offsets(n, what)?;
    let index = from.column::<u32>(off.total(), what)?;
    if let Some(x) = index.iter().find(|&x| x as usize >= bound) {
        return Err(format!("{what}: index {x} of {bound}"));
    }
    let mm = from.column::<i32>(off.total(), what)?;
    Ok((0..n)
        .map(|i| {
            index
                .slice(off.range(i))
                .zip(mm.slice(off.range(i)))
                .collect()
        })
        .collect())
}

/// Read the section of the transfers of a layer of `n_stops` stops:
/// `None` for a network without walking tables.
pub(crate) fn load_transfers(from: &mut Source, n_stops: usize) -> Read<Option<Lists>> {
    let has = from.bool()?;
    let n = if has { n_stops } else { 0 };
    let lists = load_lists(from, n, n_stops, "transfers")?;
    from.end()?;
    Ok(has.then_some(lists))
}

/// Read the section of the streets reached from each stop and put the
/// walking tables together: an error unless the linked stops, and only
/// they, have their streets, each list in the order of its vertices.
pub(crate) fn load_data(
    transfers: Option<Vec<Vec<(u32, i32)>>>,
    layer: &TransitLayer,
    n_vertices: usize,
    from: &mut Source,
) -> Read<Option<TransitData>> {
    let n = if transfers.is_some() {
        layer.stop_ids.len()
    } else {
        0
    };
    let there = from.bools(n, "stop trees")?;
    let lists = load_lists(from, n, n_vertices, "stop trees")?;
    from.end()?;
    let mut trees = Vec::with_capacity(n);
    for (s, list) in lists.into_iter().enumerate() {
        if there[s] != (layer.stop_vertex[s] >= 0) || (!there[s] && !list.is_empty()) {
            return Err("stop trees: not those of the linked stops".to_string());
        }
        if list.windows(2).any(|w| w[0].0 >= w[1].0) {
            return Err("stop trees: vertices out of order".to_string());
        }
        trees.push(there[s].then_some(list));
    }
    // a network has the tables when it has a feed (`Network::new`)
    if transfers.is_some() == layer.feed_ids.is_empty() {
        return Err("walking tables: there without feeds, or missing with them".to_string());
    }
    Ok(transfers.map(|transfers| TransitData {
        transfers: transfers.into(),
        trees: trees.into(),
    }))
}

/// The section of the summary of the scenarios a network was derived
/// with (`crate::transit_scenario`): its columns, one after the other.
pub(crate) fn save_scenario(t: &crate::TransitScenarioSummary, to: &mut Sink) {
    let n = t.len();
    to.strings(n, t.kind.iter().map(String::as_str));
    to.strings(n, t.route_id.iter().map(String::as_str));
    to.bools(n, t.factor.iter().map(Option::is_some));
    to.column(n, t.factor.iter().map(|f| f.unwrap_or(0.0)));
    to.column(n, t.patterns.iter().copied());
    to.column(n, t.stops_added.iter().copied());
    to.column(n, t.trips_before.iter().copied());
    to.column(n, t.trips_after.iter().copied());
    to.column(n, t.departures_before.iter().copied());
    to.column(n, t.departures_after.iter().copied());
}

/// Read the section of the summary of the scenarios. An error unless
/// each row names a modification this version makes, with a factor
/// where it has one.
pub(crate) fn load_scenario(from: &mut Source) -> Read<crate::TransitScenarioSummary> {
    let kind = from.strings_any("scenario")?;
    let n = kind.len();
    let route_id = from.strings(n, "scenario")?;
    let has_factor = from.bools(n, "scenario")?;
    let factor: Vec<f64> = from.vec_of(n, "scenario")?;
    let patterns: Vec<u32> = from.vec_of(n, "scenario")?;
    let stops_added: Vec<u32> = from.vec_of(n, "scenario")?;
    let trips_before: Vec<u32> = from.vec_of(n, "scenario")?;
    let trips_after: Vec<u32> = from.vec_of(n, "scenario")?;
    let departures_before: Vec<u64> = from.vec_of(n, "scenario")?;
    let departures_after: Vec<u64> = from.vec_of(n, "scenario")?;
    from.end()?;
    for (k, name) in kind.iter().enumerate() {
        let with_factor = match name.as_str() {
            "scale_frequency" | "adjust_speed" => true,
            "remove_trips" | "add_stops" | "add_route" | "reroute" => false,
            other => return Err(format!("scenario: a modification named '{other}'")),
        };
        let valid = factor[k].is_finite() && factor[k] > 0.0;
        if has_factor[k] != with_factor
            || (with_factor && !valid)
            || (!with_factor && factor[k] != 0.0)
        {
            return Err("scenario: a factor that is not that of its modification".to_string());
        }
    }
    Ok(crate::TransitScenarioSummary {
        modification: (1..=n as u32).collect(),
        kind,
        route_id,
        factor: factor
            .into_iter()
            .zip(has_factor)
            .map(|(f, has)| has.then_some(f))
            .collect(),
        patterns,
        stops_added,
        trips_before,
        trips_after,
        departures_before,
        departures_after,
    })
}

/// Whether two layers hold the same data, for the tests of saving.
#[cfg(test)]
pub(crate) fn same(a: &TransitLayer, b: &TransitLayer) -> Result<(), &'static str> {
    macro_rules! same {
        ($($f:ident),*) => {$(
            if a.$f != b.$f {
                return Err(stringify!($f));
            }
        )*};
    }
    same!(
        feed_ids,
        stop_ids,
        stop_vertex,
        patterns_for_stop,
        has_frequencies,
        has_schedules,
        dropped_trips,
        feed_reports,
        stop_names,
        service_ids,
        routes,
        pattern_route,
        pattern_shape,
        shape_ids
    );
    let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    if bits(&a.stop_lat) != bits(&b.stop_lat) || bits(&a.stop_lon) != bits(&b.stop_lon) {
        return Err("stop coordinates");
    }
    // the rest has no `PartialEq`, or floats that may be NaN: by its bytes
    let bytes = |l: &TransitLayer| {
        let mut s = Sink::default();
        save_services(l, &mut s);
        save_patterns(l, &mut s);
        save_shapes(l, &mut s);
        s.into_bytes()
    };
    if bytes(a) != bytes(b) {
        return Err("services, patterns or shapes");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::patterns_by_stop;
    use crate::street::link::tests::Rng;

    #[test]
    fn the_patterns_of_a_stop_are_listed_once_and_in_order() {
        let mut rng = Rng(6);
        let (n_stops, mut twice) = (12, 0);
        for _ in 0..200 {
            let mut below = |n: u64| (rng.next() % n) as u32;
            let calls: Vec<Vec<u32>> = (0..below(30))
                .map(|_| (0..1 + below(9)).map(|_| below(n_stops)).collect())
                .collect();
            let lists = patterns_by_stop(calls.iter().map(Vec::as_slice), n_stops as usize);
            for (s, list) in (0..).zip(&lists) {
                let calling = |p: &u32| calls[*p as usize].contains(&s);
                let expected: Vec<u32> = (0..calls.len() as u32).filter(calling).collect();
                assert_eq!(*list, expected);
            }
            let listed: usize = lists.iter().map(Vec::len).sum();
            twice += calls.iter().map(Vec::len).sum::<usize>() - listed;
        }
        assert!(twice > 1_000, "{twice}");
    }

    /// As many patterns at one stop as a made-up file of some hundred
    /// megabytes has: looking for each among those before it took minutes.
    #[test]
    fn a_stop_of_very_many_patterns_is_listed_in_no_time() {
        let n = 3_000_000;
        let lists = patterns_by_stop(std::iter::repeat(&[1, 0, 1][..]).take(n), 2);
        assert!(lists.iter().all(|l| l.iter().copied().eq(0..n as u32)));
    }
}
