//! `peabiru itineraries`, `peabiru directions`, `peabiru options` and
//! `peabiru pareto`.

use crate::app::{
    DirectionsArgs, DirectionsFormat, DrivingSideArg, Format, ItinerariesArgs, OptionsArgs,
    OsrmGeometryArg, ParetoArgs, TransitArgs,
};
use crate::common::*;
use peabiru_core::{
    detailed_itineraries_noted, driving_directions, osrm_route, pareto_frontier, trip_options,
    write_itineraries_csv_with, write_trip_options_csv_with, Criterion, DrivingParams, DrivingSide,
    ItineraryColumns, ItineraryLeg, ItineraryParams, Maneuver, Mode, Network, OsrmGeometry,
    OsrmParams, RoadFeature, TripOptionsParams,
};
use std::path::Path;

/// The pairing of origins and destinations: origin `i` to destination
/// `i`, one point to all the others, or every origin to every destination.
fn pairs(ctx: &Ctx, o: &Points, d: &Points, all_to_all: bool) -> Res<(Points, Points)> {
    let (no, nd) = (o.len(), d.len());
    if all_to_all || no == 1 || nd == 1 {
        let oi: Vec<usize> = (0..no)
            .flat_map(|i| std::iter::repeat(i).take(nd))
            .collect();
        let di: Vec<usize> = (0..no).flat_map(|_| 0..nd).collect();
        if !all_to_all && (no > 1 || nd > 1) {
            ctx.warn(if no == 1 {
                "the origins were expanded to match the number of destinations"
            } else {
                "the destinations were expanded to match the number of origins"
            });
        }
        return Ok((o.pick(&oi), d.pick(&di)));
    }
    if no != nd {
        return Err(usage(
            "without --all-to-all, the origins and destinations must have the same number of \
             rows, or one of them a single row",
        ));
    }
    Ok((o.clone(), d.clone()))
}

/// The checks of `output_dir` for files named after each pair.
fn pair_dir(dir: &Path, o: &Points, d: &Points) -> Res<String> {
    let dir = output_dir(dir)?;
    let mut seen = std::collections::HashSet::new();
    for (a, b) in o.ids.iter().zip(&d.ids) {
        if !seen.insert((a, b)) {
            return Err(usage(
                "with --output-dir, origin-destination pairs must be unique: each pair is \
                 written to a file named from_<id>_to_<id>.csv",
            ));
        }
    }
    let ids: Vec<&String> = o.ids.iter().chain(&d.ids).collect();
    check_file_ids(&ids)?;
    Ok(dir)
}

/// What is told of tolls, ferries and unpaved streets, on a network that
/// knows them.
const FEATURE_COLS: [&str; 4] = [
    "toll_distance",
    "ferry_distance",
    "unpaved_distance",
    "not_avoided",
];

/// The optional columns of a leg after `route` (the geometry apart), as
/// the files of `--output-dir` have them: the ride with `--ride-details`,
/// the ids of `--osm-link-ids` (their two stop columns written once).
fn leg_columns(c: &ItineraryColumns) -> Vec<&'static str> {
    const RIDE: [&str; 7] = [
        "trip_id",
        "pattern",
        "direction_id",
        "board_stop_id",
        "alight_stop_id",
        "board_stop_sequence",
        "alight_stop_sequence",
    ];
    let mut cols = Vec::new();
    if c.road_features {
        cols.extend(FEATURE_COLS);
    }
    if c.ride_details {
        cols.extend(RIDE);
    }
    if c.osm_link_ids {
        cols.extend(["osm_id_list", "edge_id_list"]);
        if !c.ride_details {
            cols.extend(["board_stop_id", "alight_stop_id"]);
        }
    }
    cols
}

/// The values of [`leg_columns`] for a leg, each with whether it is text
/// (a number left empty is missing: a street leg).
fn leg_values(c: &ItineraryColumns, l: &ItineraryLeg) -> Vec<(String, bool)> {
    let number = |v: Option<u32>| (v.map_or_else(String::new, |v| v.to_string()), false);
    let text = |v: &str| (v.to_string(), true);
    let mut vals = Vec::new();
    if c.ride_details {
        vals.extend([
            text(&l.trip_id),
            number(l.pattern),
            number(l.direction_id.map(u32::from)),
            text(&l.board_stop_id),
            text(&l.alight_stop_id),
            number(l.board_stop_sequence),
            number(l.alight_stop_sequence),
        ]);
    }
    if c.osm_link_ids {
        vals.extend([(l.osm_id_list(), true), (l.edge_id_list(), true)]);
        if !c.ride_details {
            vals.extend([text(&l.board_stop_id), text(&l.alight_stop_id)]);
        }
    }
    vals
}

/// The optional leg columns asked for.
fn columns(drop_geometry: bool, osm_link_ids: bool, ride_details: bool) -> ItineraryColumns {
    let mut c = ItineraryColumns::default();
    c.drop_geometry = drop_geometry;
    c.osm_link_ids = osm_link_ids;
    c.ride_details = ride_details;
    c
}

/// The departure arguments of a pairwise command.
struct Pairwise {
    o: Points,
    d: Points,
    m: Modes,
    street: Street,
    call: TransitCall,
}

fn pairwise(
    ctx: &Ctx,
    points: &crate::app::PointsArgs,
    all_to_all: bool,
    mode: &[String],
    egress: &str,
    transit: &TransitArgs,
    street_args: &crate::app::StreetArgs,
) -> Res<Pairwise> {
    let (o, d) = read_od(
        ctx,
        &points.origins,
        points.destinations.as_deref(),
        all_to_all,
        &[],
    )?;
    let (o, d) = pairs(ctx, &o, &d, all_to_all)?;
    let m = modes(mode, egress)?;
    let when = departure(transit.departure.as_deref(), &m)?;
    let mtd = max_trip_duration(street_args)?;
    let street = street(street_args, &m, mtd)?;
    let call = transit_call(transit, None, when)?;
    Ok(Pairwise {
        o,
        d,
        m,
        street,
        call,
    })
}

pub fn itineraries(a: ItinerariesArgs) -> Res<()> {
    let ctx = Ctx::new("itineraries", a.net.quiet);
    let walk = ["WALK".to_string()];
    let pw = pairwise(
        &ctx,
        &a.points,
        a.all_to_all,
        mode_list(&a.mode, &walk),
        &a.mode.mode_egress,
        &a.transit,
        &a.street,
    )?;
    let Pairwise {
        o,
        d,
        m,
        street,
        call,
    } = pw;
    if a.drop_geometry && a.osm_link_ids {
        return Err(usage(
            "--osm-link-ids needs the geometry: not with --drop-geometry",
        ));
    }
    let sub = count("suboptimal-minutes", &a.suboptimal_minutes, 0)?;
    if a.fares.fare_structure.is_some() && sub > 0 {
        return Err(usage(
            "--suboptimal-minutes must be 0 when calculating fares",
        ));
    }
    if a.shortest_path && sub > 0 {
        return Err(usage(
            "--suboptimal-minutes must be 0 with --shortest-path true",
        ));
    }
    let dir = a
        .output_dir
        .as_deref()
        .map(|p| pair_dir(p, &o, &d))
        .transpose()?;
    if !a.avoid.is_empty() && (m.street != Mode::Car || m.has_transit()) {
        return Err(usage(
            "--avoid is for car trips: it goes with --mode CAR alone",
        ));
    }
    let built = build(&ctx, &a.net)?;
    let avoid = avoid(&a.avoid, &built.net)?;
    if m.has_transit() {
        check_service(&ctx, &built.net, call.when.date)?;
    }
    // on a network with frequency-based trips public transport is routed
    // with expected waits, by a search that draws nothing
    let expected_waits =
        m.has_transit() && built.net.transit().is_some_and(|t| t.has_frequencies());
    let mcraptor = m.has_transit()
        && !expected_waits
        && !(a.shortest_path && a.fares.fare_structure.is_none());
    check_draws(1, call.time_window, mcraptor)?;
    if expected_waits && sub > 0 {
        return Err(usage(
            "--suboptimal-minutes must be 0 on a network with frequency-based trips: its \
             alternatives are the fastest trip of each departure minute, and none slower is kept",
        ));
    }
    let (fares, max_fare) = fares(&a.fares, &built.net)?;
    let scen = scenario(&ctx, &a.scenario, &built.net)?;
    let mut p = ItineraryParams::default();
    p.scenario = scen;
    p.avoid = avoid;
    p.mode = m.street;
    p.transit_modes = m.transit.clone();
    if m.has_transit() {
        p.egress_mode = m.egress;
    }
    p.date = call.when.date;
    p.departure_time = call.when.time;
    p.time_window = call.time_window;
    p.max_walk_time = street.lim.walk;
    p.max_bike_time = street.lim.bike;
    p.max_car_time = street.lim.car;
    p.max_trip_duration = street.lim.trip;
    p.walk_speed = street.walk_speed;
    p.bike_speed = street.bike_speed;
    p.max_rides = call.max_rides;
    p.max_lts = street.max_lts;
    p.shortest_path = a.shortest_path;
    p.suboptimal_minutes = sub;
    let with_fare = fares.is_some();
    p.fare_structure = fares;
    p.max_fare = max_fare;
    p.n_threads = threads(&a.net);
    p.osm_link_ids = a.osm_link_ids;
    p.cancel = cancel_token().clone();
    let mut leg_cols = columns(a.drop_geometry, a.osm_link_ids, a.ride_details);
    let (res, notes) = detailed_itineraries_noted(&built.net, &o.coords, &d.coords, &p)?;
    for w in notes.warnings(o.len()) {
        ctx.warn(w);
    }
    // the column `expected_wait`, and a note that says why it is there
    leg_cols.expected_wait = notes.expected_waits;
    leg_cols.road_features = built.net.has_road_features();
    if let Some(note) = notes.expected_wait_note() {
        ctx.note(note);
    }
    if let Some(dir) = dir {
        let ids: Vec<(String, String)> = o.ids.iter().cloned().zip(d.ids.iter().cloned()).collect();
        let pts: Vec<_> = o
            .coords
            .iter()
            .copied()
            .zip(d.coords.iter().copied())
            .collect();
        write_itineraries_csv_with(&dir, &ids, &pts, &res, &leg_cols)
            .map_err(|e| runtime(format!("cannot write {dir}: {e}")))?;
        ctx.progress(format!("{} pairs written to {dir}", o.len()));
        return Ok(());
    }
    let mut cols: Vec<&str> = vec![
        "from_id",
        "from_lat",
        "from_lon",
        "to_id",
        "to_lat",
        "to_lon",
        "option",
        "departure_time",
        "total_duration",
        "total_distance",
    ];
    if with_fare {
        cols.push("total_fare");
    }
    cols.extend(["segment", "mode"]);
    if with_fare {
        cols.push("cumulative_fare");
    }
    cols.extend(["segment_duration", "wait"]);
    if leg_cols.expected_wait {
        cols.push("expected_wait");
    }
    cols.extend(["distance", "route"]);
    cols.extend(leg_columns(&leg_cols));
    let out = Out::open(a.out.output.as_deref())?;
    let geojson = a.format == Format::Geojson;
    let mut csv = None;
    let mut gj = None;
    if geojson {
        gj = Some(GeoJson::start(out)?);
    } else {
        let mut out = out;
        let mut h = cols.clone();
        if !a.drop_geometry {
            h.push("geometry");
        }
        out.row(&h)?;
        csv = Some(out);
    }
    let mut n = 0;
    for (k, its) in res.iter().enumerate() {
        for it in its {
            for (j, l) in it.legs.iter().enumerate() {
                let mut vals: Vec<(String, bool)> = vec![
                    (o.ids[k].clone(), true),
                    (num(o.coords[k].0), false),
                    (num(o.coords[k].1), false),
                    (d.ids[k].clone(), true),
                    (num(d.coords[k].0), false),
                    (num(d.coords[k].1), false),
                    (it.option.to_string(), false),
                    (it.departure_time.clone(), true),
                    (num(it.total_duration), false),
                    (it.total_distance.to_string(), false),
                ];
                if with_fare {
                    vals.push((num(it.total_fare.unwrap_or(0.0)), false));
                }
                vals.push(((j + 1).to_string(), false));
                vals.push((l.mode.clone(), true));
                if with_fare {
                    vals.push((num(l.cumulative_fare.unwrap_or(0.0)), false));
                }
                vals.push((num(l.segment_duration), false));
                vals.push((num(l.wait), false));
                if leg_cols.expected_wait {
                    vals.push((l.expected_wait.to_string(), false));
                }
                vals.push((l.distance.to_string(), false));
                vals.push((l.route.clone(), true));
                if leg_cols.road_features {
                    for metres in [it.toll_distance, it.ferry_distance, it.unpaved_distance] {
                        vals.push((metres.map_or_else(String::new, |m| m.to_string()), false));
                    }
                    vals.push((RoadFeature::names(&it.not_avoided), true));
                }
                vals.extend(leg_values(&leg_cols, l));
                let geom = if a.drop_geometry {
                    Geom::None
                } else {
                    Geom::Line(&l.geometry)
                };
                if let Some(out) = csv.as_mut() {
                    let mut rec: Vec<String> = vals.into_iter().map(|v| v.0).collect();
                    if !a.drop_geometry {
                        rec.push(geom.wkt());
                    }
                    out.row(&rec)?;
                } else if let Some(g) = gj.as_mut() {
                    let props: Vec<(&str, J<'_>)> = cols
                        .iter()
                        .zip(&vals)
                        .map(|(c, (v, text))| {
                            let j = if *text {
                                J::S(v.as_str())
                            } else if *c == "expected_wait" {
                                J::B(v == "true")
                            } else {
                                v.parse::<f64>().map_or(J::Null, J::N)
                            };
                            (*c, j)
                        })
                        .collect();
                    g.feature(&props, geom)?;
                }
                n += 1;
            }
        }
    }
    if let Some(out) = csv {
        out.finish()?;
    }
    if let Some(g) = gj {
        g.finish()?;
    }
    ctx.progress(format!("{} pairs, {n} legs", o.len()));
    Ok(())
}

/// The columns of a maneuver, after those that say whose it is.
const MANEUVER_COLS: [&str; 15] = [
    "step",
    "type",
    "modifier",
    "exit",
    "name",
    "ref",
    "destination",
    "destination_ref",
    "junction_ref",
    "distance",
    "duration",
    "bearing_before",
    "bearing_after",
    "lon",
    "lat",
];

/// Those, and what is told of tolls, ferries and unpaved streets on a
/// network that knows them.
pub fn maneuver_cols(net: &Network) -> Vec<&'static str> {
    let more: &[&str] = match net.has_road_features() {
        true => &FEATURE_COLS,
        false => &[],
    };
    [&MANEUVER_COLS[..], more].concat()
}

/// The text of the last of these columns.
pub fn not_avoided(m: &Maneuver) -> String {
    RoadFeature::names(&m.not_avoided)
}

/// The values of a maneuver in [`maneuver_cols`].
pub fn maneuver_values<'a>(m: &'a Maneuver, not_avoided: &'a str) -> Vec<J<'a>> {
    let whole = |v: Option<i32>| v.map_or(J::Null, |v| J::N(f64::from(v)));
    let mut values = vec![
        J::N(f64::from(m.step)),
        J::S(m.r#type.name()),
        js(m.modifier.map(|w| w.name())),
        m.exit.map_or(J::Null, |e| J::N(f64::from(e))),
        js(m.name.as_deref()),
        js(m.r#ref.as_deref()),
        js(m.destination.as_deref()),
        js(m.destination_ref.as_deref()),
        js(m.junction_ref.as_deref()),
        J::N(f64::from(m.distance)),
        J::N(f64::from(m.duration)),
        whole(m.bearing_before),
        whole(m.bearing_after),
        J::N(m.lon),
        J::N(m.lat),
    ];
    if m.toll_distance.is_some() {
        let metres = [m.toll_distance, m.ferry_distance, m.unpaved_distance];
        values.extend(metres.map(whole));
        values.push(J::S(not_avoided));
    }
    values
}

/// The parameters of `--geometry` and `--driving-side`.
pub fn osrm_params(
    geometry: Option<OsrmGeometryArg>,
    driving_side: Option<DrivingSideArg>,
) -> OsrmParams {
    let mut p = OsrmParams::default();
    p.geometry = match geometry {
        Some(OsrmGeometryArg::Polyline6) | None => OsrmGeometry::Polyline6,
        Some(OsrmGeometryArg::Polyline) => OsrmGeometry::Polyline,
        Some(OsrmGeometryArg::Geojson) => OsrmGeometry::Geojson,
    };
    p.driving_side = match driving_side {
        Some(DrivingSideArg::Right) | None => DrivingSide::Right,
        Some(DrivingSideArg::Left) => DrivingSide::Left,
    };
    p
}

/// The options that only `--format osrm` takes, and the one it does not.
pub fn check_osrm_options(
    osrm: bool,
    geometry: Option<OsrmGeometryArg>,
    driving_side: Option<DrivingSideArg>,
    drop_geometry: bool,
) -> Res<()> {
    for (option, given) in [
        ("--geometry", geometry.is_some()),
        ("--driving-side", driving_side.is_some()),
    ] {
        if given && !osrm {
            return Err(usage(format!("{option} goes with --format osrm")));
        }
    }
    if osrm && drop_geometry {
        return Err(usage(
            "--format osrm needs the lines: leave --drop-geometry out",
        ));
    }
    Ok(())
}

/// The directions need a network with street names.
pub fn check_street_names(net: &peabiru_core::Network) -> Res<()> {
    if net.has_street_names() {
        return Ok(());
    }
    Err(usage(
        "the directions need the names and classes of the streets, and the network was built \
         without them: build it with --street-names",
    ))
}

pub fn directions(a: DirectionsArgs) -> Res<()> {
    let osrm = a.format == DirectionsFormat::Osrm;
    check_osrm_options(osrm, a.geometry, a.driving_side, a.drop_geometry)?;
    let ctx = Ctx::new("directions", a.net.quiet);
    let (o, d) = read_od(
        &ctx,
        &a.points.origins,
        a.points.destinations.as_deref(),
        a.all_to_all,
        &[],
    )?;
    let (o, d) = pairs(&ctx, &o, &d, a.all_to_all)?;
    let mut p = DrivingParams::default();
    if let Some(when) = a.departure.as_deref() {
        p.departure_time = datetime("departure", when)?.time;
    }
    p.max_trip_duration = count("max-trip-duration", &a.max_trip_duration, 1)?;
    p.max_car_time = count_or_inf("max-car-time", &a.max_car_time)?.unwrap_or(p.max_trip_duration);
    p.walk_speed = speed("walk-speed", &a.walk_speed)?;
    p.drop_geometry = a.drop_geometry;
    p.n_threads = threads(&a.net);
    p.cancel = cancel_token().clone();
    let built = build(&ctx, &a.net)?;
    check_street_names(&built.net)?;
    p.avoid = avoid(&a.avoid, &built.net)?;
    p.scenario = scenario(&ctx, &a.scenario, &built.net)?;
    let res = driving_directions(&built.net, &o.coords, &d.coords, &p)?;
    if osrm {
        let p = osrm_params(a.geometry, a.driving_side);
        let mut out = Out::open(a.out.output.as_deref())?;
        for (k, rows) in res.iter().enumerate() {
            let (from, to) = (J::S(&o.ids[k]).json(), J::S(&d.ids[k]).json());
            let answer = osrm_route(rows, &p)?;
            out.write_str(&format!(
                "{{\"from_id\":{from},\"to_id\":{to},\"osrm\":{answer}}}\n"
            ))?;
        }
        out.finish()?;
        let trips = res.iter().filter(|rows| !rows.is_empty()).count();
        ctx.progress(format!("{} pairs, {trips} with a route", o.len()));
        return Ok(());
    }
    let mut table = Table::start(
        Out::open(a.out.output.as_deref())?,
        &[&["from_id", "to_id"][..], &maneuver_cols(&built.net)].concat(),
        a.format == DirectionsFormat::Geojson,
        !a.drop_geometry,
    )?;
    let mut n = 0;
    for (k, rows) in res.iter().enumerate() {
        for m in rows {
            let ids = [J::S(&o.ids[k]), J::S(&d.ids[k])];
            let left = not_avoided(m);
            let vals = ids.into_iter().chain(maneuver_values(m, &left)).collect();
            table.row(vals, Geom::Line(&m.geometry))?;
            n += 1;
        }
    }
    table.finish()?;
    ctx.progress(format!("{} pairs, {n} maneuvers", o.len()));
    Ok(())
}

/// The criteria of `--criteria` (by default all, the fare only with a
/// fare structure).
fn criteria(v: Option<&[String]>, with_fare: bool) -> Res<Vec<Criterion>> {
    let Some(v) = v else {
        return Ok(Criterion::ALL
            .iter()
            .copied()
            .filter(|c| with_fare || *c != Criterion::Fare)
            .collect());
    };
    let mut out = Vec::new();
    for c in v {
        let up = c.trim().to_ascii_uppercase();
        let k = Criterion::from_name(&up).ok_or_else(|| {
            usage(format!(
                "--criteria must be among TIME, FARE, TRANSFERS, WALK, got '{c}'"
            ))
        })?;
        if out.contains(&k) {
            return Err(usage("--criteria has a criterion twice"));
        }
        out.push(k);
    }
    if out.is_empty() {
        return Err(usage("--criteria must name at least one criterion"));
    }
    if out.contains(&Criterion::Fare) && !with_fare {
        return Err(usage("the FARE criterion needs a --fare-structure"));
    }
    Ok(out)
}

pub fn options(a: OptionsArgs) -> Res<()> {
    let ctx = Ctx::new("options", a.net.quiet);
    let pw = pairwise(
        &ctx,
        &a.points,
        a.all_to_all,
        &a.mode,
        &a.mode_egress,
        &a.transit,
        &a.street,
    )?;
    let Pairwise {
        o,
        d,
        m,
        street,
        call,
    } = pw;
    let crit = criteria(a.criteria.as_deref(), a.fares.fare_structure.is_some())?;
    let max_options = count_or_inf("max-options", &a.max_options)?.map_or(0, |n| n as usize);
    let walk_resolution = count("walk-resolution", &a.walk_resolution, 1)?;
    if a.drop_geometry && a.osm_link_ids {
        return Err(usage(
            "--osm-link-ids needs the geometry: not with --drop-geometry",
        ));
    }
    let dir = a
        .output_dir
        .as_deref()
        .map(|p| pair_dir(p, &o, &d))
        .transpose()?;
    let built = build(&ctx, &a.net)?;
    if m.has_transit() {
        check_service(&ctx, &built.net, call.when.date)?;
    }
    let (fares, max_fare) = fares(&a.fares, &built.net)?;
    let scen = scenario(&ctx, &a.scenario, &built.net)?;
    let mut p = TripOptionsParams::default();
    p.scenario = scen;
    p.mode = m.street;
    p.transit_modes = m.transit.clone();
    if m.has_transit() {
        p.egress_mode = m.egress;
    }
    p.date = call.when.date;
    p.departure_time = call.when.time;
    p.time_window = call.time_window;
    p.criteria = crit;
    p.max_walk_time = street.lim.walk;
    p.max_bike_time = street.lim.bike;
    p.max_car_time = street.lim.car;
    p.max_trip_duration = street.lim.trip;
    p.walk_speed = street.walk_speed;
    p.bike_speed = street.bike_speed;
    p.max_rides = call.max_rides;
    p.max_lts = street.max_lts;
    let with_fare = fares.is_some();
    p.fare_structure = fares;
    p.max_fare = max_fare;
    p.max_options = max_options;
    p.walk_resolution = walk_resolution;
    // the legs are made only to be written
    p.itineraries = dir.is_some() || a.legs.is_some();
    p.osm_link_ids = a.osm_link_ids;
    p.n_threads = threads(&a.net);
    p.cancel = cancel_token().clone();
    let leg_cols = columns(a.drop_geometry, a.osm_link_ids, a.ride_details);
    let res = trip_options(&built.net, &o.coords, &d.coords, &p)?;
    if let Some(dir) = dir {
        let ids: Vec<(String, String)> = o.ids.iter().cloned().zip(d.ids.iter().cloned()).collect();
        let pts: Vec<_> = o
            .coords
            .iter()
            .copied()
            .zip(d.coords.iter().copied())
            .collect();
        write_trip_options_csv_with(&dir, &ids, &pts, &res, &leg_cols)
            .map_err(|e| runtime(format!("cannot write {dir}: {e}")))?;
        ctx.progress(format!("{} pairs written to {dir}", o.len()));
        return Ok(());
    }
    // the options
    let mut out = Out::open(a.out.output.as_deref())?;
    let mut h = vec!["from_id", "to_id", "option", "total_time"];
    if with_fare {
        h.push("fare");
    }
    h.extend([
        "transfers",
        "walk_time",
        "departure_time",
        "arrival_time",
        "n_departures",
        "first_departure",
        "last_departure",
        "description",
    ]);
    out.row(&h)?;
    let mut n = 0;
    for (k, opts) in res.iter().enumerate() {
        for t in opts {
            let mut rec = vec![
                o.ids[k].clone(),
                d.ids[k].clone(),
                t.option.to_string(),
                num(t.total_time),
            ];
            if with_fare {
                rec.push(num(t.fare.unwrap_or(0.0)));
            }
            rec.extend([
                t.transfers.to_string(),
                num(t.walk_time),
                clock(t.departure_s),
                clock(t.arrival_s),
                t.n_departures().to_string(),
                clock(t.departures[0]),
                clock(*t.departures.last().expect("a departure")),
                t.description.clone(),
            ]);
            out.row(&rec)?;
            n += 1;
        }
    }
    out.finish()?;
    // the departures of each option
    if let Some(path) = &a.departures {
        let mut out = Out::open(Some(path))?;
        out.row(&[
            "from_id",
            "to_id",
            "option",
            "departure_time",
            "arrival_time",
            "total_time",
        ])?;
        for (k, opts) in res.iter().enumerate() {
            for t in opts {
                for ((&dp, &tt), &tm) in t.departures.iter().zip(&t.totals_s).zip(&t.totals) {
                    out.row(&[
                        o.ids[k].clone(),
                        d.ids[k].clone(),
                        t.option.to_string(),
                        clock(dp),
                        clock(dp + tt),
                        num(tm),
                    ])?;
                }
            }
        }
        out.finish()?;
    }
    // the legs of each option
    if let Some(path) = &a.legs {
        let mut cols = vec!["from_id", "to_id", "option", "segment", "mode"];
        if with_fare {
            cols.push("cumulative_fare");
        }
        cols.extend(["segment_duration", "wait", "distance", "route"]);
        cols.extend(leg_columns(&leg_cols));
        let out = Out::open(Some(path))?;
        let (mut csv, mut gj) = (None, None);
        if a.format == Format::Geojson {
            gj = Some(GeoJson::start(out)?);
        } else {
            let mut out = out;
            let mut hh = cols.clone();
            if !a.drop_geometry {
                hh.push("geometry");
            }
            out.row(&hh)?;
            csv = Some(out);
        }
        for (k, opts) in res.iter().enumerate() {
            for t in opts {
                let Some(it) = &t.itinerary else { continue };
                for (j, l) in it.legs.iter().enumerate() {
                    let mut vals: Vec<(String, bool)> = vec![
                        (o.ids[k].clone(), true),
                        (d.ids[k].clone(), true),
                        (t.option.to_string(), false),
                        ((j + 1).to_string(), false),
                        (l.mode.clone(), true),
                    ];
                    if with_fare {
                        vals.push((num(l.cumulative_fare.unwrap_or(0.0)), false));
                    }
                    vals.push((num(l.segment_duration), false));
                    vals.push((num(l.wait), false));
                    vals.push((l.distance.to_string(), false));
                    vals.push((l.route.clone(), true));
                    vals.extend(leg_values(&leg_cols, l));
                    let geom = if a.drop_geometry {
                        Geom::None
                    } else {
                        Geom::Line(&l.geometry)
                    };
                    if let Some(out) = csv.as_mut() {
                        let mut rec: Vec<String> = vals.into_iter().map(|v| v.0).collect();
                        if !a.drop_geometry {
                            rec.push(geom.wkt());
                        }
                        out.row(&rec)?;
                    } else if let Some(g) = gj.as_mut() {
                        let props: Vec<(&str, J<'_>)> = cols
                            .iter()
                            .zip(&vals)
                            .map(|(c, (v, text))| {
                                let j = if *text {
                                    J::S(v.as_str())
                                } else {
                                    v.parse::<f64>().map_or(J::Null, J::N)
                                };
                                (*c, j)
                            })
                            .collect();
                        g.feature(&props, geom)?;
                    }
                }
            }
        }
        if let Some(out) = csv {
            out.finish()?;
        }
        if let Some(g) = gj {
            g.finish()?;
        }
    }
    ctx.progress(format!("{} pairs, {n} options", o.len()));
    Ok(())
}

pub fn pareto(a: ParetoArgs) -> Res<()> {
    let ctx = Ctx::new("pareto", a.net.quiet);
    let (o, d) = read_od(
        &ctx,
        &a.points.origins,
        a.points.destinations.as_deref(),
        true,
        &[],
    )?;
    let m = modes(&a.mode, &a.mode_egress)?;
    let when = departure(a.transit.departure.as_deref(), &m)?;
    let mtd = max_trip_duration(&a.street)?;
    let street = street(&a.street, &m, mtd)?;
    let mut call = transit_call(&a.transit, None, when)?;
    call.seed = a.seed.as_deref().map(|s| int("seed", s)).transpose()?;
    // McRAPTOR samples time_window departures (one draw a minute)
    call.draws = 1;
    let pcts = percentiles(&a.percentiles)?;
    check_draws(1, call.time_window, m.has_transit())?;
    let mut cutoffs = Vec::new();
    for v in &a.fare_cutoffs {
        cutoffs.push(number("fare-cutoffs", v)?);
    }
    let built = build(&ctx, &a.net)?;
    if m.has_transit() {
        check_service(&ctx, &built.net, when.date)?;
    }
    let fs = fare_structure(&a.fare_structure, Some(&built.net))?;
    let scen = peabiru_core::Scenario::default();
    let mut p = transit_params(&m, &street, &call, pcts, threads(&a.net), &scen);
    if !m.has_transit() {
        // by the street mode alone
        p.egress_mode = m.street;
    }
    p.fare_structure = Some(std::sync::Arc::new(fs));
    let f = pareto_frontier(&built.net, &o.coords, &d.coords, &p, &cutoffs)?;
    let mut out = Out::open(a.out.output.as_deref())?;
    out.row(&[
        "from_id",
        "to_id",
        "percentile",
        "travel_time",
        "monetary_cost",
    ])?;
    for r in &f.rows {
        let tt = if r.travel_time > street.lim.trip {
            String::new()
        } else {
            r.travel_time.to_string()
        };
        out.row(&[
            o.ids[r.origin].clone(),
            d.ids[r.destination].clone(),
            r.percentile.to_string(),
            tt,
            num(r.monetary_cost),
        ])?;
    }
    out.finish()?;
    ctx.progress(format!("{} rows", f.rows.len()));
    Ok(())
}
