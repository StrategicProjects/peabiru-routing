//! `detailed_itineraries()`: the core's itineraries as plain vectors, one
//! element per leg, with the geometry as WKT text for
//! `sf::st_as_sfc()`.

use super::{err, interruptible, network, points, street_mode, transit_modes, Outcome};
use extendr_api::prelude::*;
use extendr_api::Result;
use peabiru_core::{
    detailed_itineraries_noted, write_itineraries_csv_with, ItineraryColumns, ItineraryLeg,
    ItineraryParams, RoadFeature, RouteError,
};

/// The optional leg columns of the files of `output_dir`.
pub(crate) fn leg_columns(
    drop_geometry: bool,
    osm_link_ids: bool,
    ride_details: bool,
) -> ItineraryColumns {
    let mut c = ItineraryColumns::default();
    c.drop_geometry = drop_geometry;
    c.osm_link_ids = osm_link_ids;
    c.ride_details = ride_details;
    c
}

/// The `ride_details` columns, one element per leg: `NA` on street legs
/// (and a `trip_id` of `NA` for a ride whose trip is not known).
#[derive(Default)]
pub(crate) struct RideColumns {
    trip_id: Vec<Option<String>>,
    pattern: Vec<Option<i32>>,
    direction_id: Vec<Option<i32>>,
    board_stop_id: Vec<Option<String>>,
    alight_stop_id: Vec<Option<String>>,
    board_stop_sequence: Vec<Option<i32>>,
    alight_stop_sequence: Vec<Option<i32>>,
}

impl RideColumns {
    pub(crate) fn push(&mut self, l: &ItineraryLeg) {
        let text = |s: &String| (!s.is_empty()).then(|| s.clone());
        self.trip_id.push(text(&l.trip_id));
        self.pattern.push(l.pattern.map(|v| v as i32));
        self.direction_id.push(l.direction_id.map(i32::from));
        self.board_stop_id.push(text(&l.board_stop_id));
        self.alight_stop_id.push(text(&l.alight_stop_id));
        self.board_stop_sequence
            .push(l.board_stop_sequence.map(|v| v as i32));
        self.alight_stop_sequence
            .push(l.alight_stop_sequence.map(|v| v as i32));
    }

    /// The columns as a named list, in their order in the result.
    pub(crate) fn into_robj(self) -> Robj {
        list!(
            trip_id = self.trip_id,
            pattern = self.pattern,
            direction_id = self.direction_id,
            board_stop_id = self.board_stop_id,
            alight_stop_id = self.alight_stop_id,
            board_stop_sequence = self.board_stop_sequence,
            alight_stop_sequence = self.alight_stop_sequence
        )
        .into()
    }
}

/// Itineraries between `origins[i]` and `destinations[i]`, as
/// `list(pair, option, departure_time, total_duration, total_distance,
/// segment, mode, segment_duration, wait, expected_wait, distance, route,
/// osm_id_list, edge_id_list, board_stop_id, alight_stop_id, ride,
/// geometry)` (`pair` 1-based; `expected_wait` `NULL` unless public
/// transport was routed on a network with frequency-based trips; the four
/// id columns `NULL` without `osm_link_ids`, `ride` (the
/// list of the seven `ride_details` columns) `NULL` without `ride_details`,
/// `road` (the list of `toll_distance`, `ferry_distance`, `unpaved_distance`,
/// `NA` for trips that are not by car, and `not_avoided`) `NULL` on a network
/// without road features,
/// `geometry` `NULL` with `drop_geometry`). With `output`
/// (`list(dir, from_ids, to_ids)`) the files are written instead and
/// only `list(warnings, expected_wait_note)` returned. `warnings`: the texts
/// R shows as warnings; `expected_wait_note`: the text R shows as a
/// message when the waits are expected ones, else `NULL`. `fail_fast_raptor`: a test switch that makes the first router
/// fail, so that the fallback runs (option `peabiru.fail_fast_raptor`).
/// `avoid`: what the car trips keep off, by name, or `NULL`.
/// @noRd
#[extendr]
#[allow(clippy::too_many_arguments)]
fn rs_detailed_itineraries(
    ptr: Robj,
    olat: &[f64],
    olon: &[f64],
    dlat: &[f64],
    dlon: &[f64],
    mode: &str,
    transit: &str,
    egress_mode: &str,
    date: i32,
    departure_time: i32,
    time_window: i32,
    max_walk_time: i32,
    max_bike_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    bike_speed: f64,
    max_rides: i32,
    max_lts: i32,
    shortest_path: bool,
    n_threads: i32,
    drop_geometry: bool,
    scenario: Robj,
    osm_link_ids: bool,
    output: Robj,
    suboptimal_minutes: i32,
    fare_structure: Robj,
    max_fare: f64,
    fail_fast_raptor: bool,
    ride_details: bool,
    avoid: Robj,
) -> Result<Robj> {
    let n = network(&ptr)?;
    let (o, d) = (points(olat, olon), points(dlat, dlon));
    let mut p = ItineraryParams::default();
    p.scenario = crate::scenario::scenario_of(&scenario)?;
    p.mode = street_mode(mode)?;
    p.transit_modes = transit_modes(transit)?;
    if !p.transit_modes.is_empty() {
        p.egress_mode = street_mode(egress_mode)?;
    }
    p.date = date.max(0) as u32;
    p.departure_time = departure_time;
    p.time_window = time_window;
    p.max_walk_time = max_walk_time;
    p.max_bike_time = max_bike_time;
    p.max_car_time = max_car_time;
    p.max_trip_duration = max_trip_duration;
    p.walk_speed = walk_speed;
    p.bike_speed = bike_speed;
    p.max_rides = max_rides.max(0) as usize;
    p.max_lts = max_lts;
    p.shortest_path = shortest_path;
    p.suboptimal_minutes = suboptimal_minutes;
    p.fare_structure = super::fares::fare_args(&fare_structure)?;
    p.max_fare = max_fare;
    p.n_threads = n_threads.max(0) as usize;
    p.osm_link_ids = osm_link_ids;
    p.fail_fast_raptor = fail_fast_raptor;
    p.avoid = super::directions::avoid_of(&avoid)?;
    let road_features = n.net.has_road_features();
    let (res, notes) =
        match interruptible(&p.cancel, || detailed_itineraries_noted(&n.net, &o, &d, &p))? {
            Outcome::Done(v) => v,
            Outcome::Stopped(cond) => return super::stopped(cond),
        };
    let warnings = notes.warnings(o.len());
    let note: Robj = match notes.expected_wait_note() {
        Some(text) => text.into(),
        None => ().into(),
    };
    if !output.is_null() {
        let get = |name: &str| -> Result<Vec<String>> {
            output
                .dollar(name)
                .ok()
                .and_then(|x| x.as_string_vector())
                .ok_or_else(|| err(format!("output${name} must be a character vector")))
        };
        let dir = get("dir")?.pop().unwrap_or_default();
        let ids: Vec<(String, String)> = get("from_ids")?.into_iter().zip(get("to_ids")?).collect();
        let pts: Vec<_> = o.iter().copied().zip(d.iter().copied()).collect();
        let mut columns = leg_columns(drop_geometry, osm_link_ids, ride_details);
        columns.expected_wait = notes.expected_waits;
        columns.road_features = road_features;
        write_itineraries_csv_with(&dir, &ids, &pts, &res, &columns)
            .map_err(|e| err(RouteError::Invalid(format!("cannot write {dir}: {e}"))))?;
        return Ok(list!(warnings = warnings, expected_wait_note = note).into());
    }
    let mut pair = Vec::new();
    let mut option = Vec::new();
    let mut departure = Vec::new();
    let mut total_duration = Vec::new();
    let mut total_distance = Vec::new();
    let mut segment = Vec::new();
    let mut mode = Vec::new();
    let mut segment_duration = Vec::new();
    let mut wait = Vec::new();
    let mut expected_wait = Vec::new();
    let mut distance = Vec::new();
    let mut route = Vec::new();
    let mut geometry = Vec::new();
    let with_fares = p.fare_structure.is_some();
    let mut total_fare = Vec::new();
    let mut cumulative_fare = Vec::new();
    let mut links: [Vec<String>; 4] = Default::default();
    let mut ride = RideColumns::default();
    let mut metres: [Vec<Option<i32>>; 3] = Default::default();
    let mut not_avoided = Vec::new();
    for (k, its) in res.iter().enumerate() {
        for it in its {
            for (j, l) in it.legs.iter().enumerate() {
                pair.push(k as i32 + 1);
                option.push(it.option as i32);
                departure.push(it.departure_time.clone());
                total_duration.push(it.total_duration);
                total_distance.push(it.total_distance);
                segment.push(j as i32 + 1);
                mode.push(l.mode.clone());
                segment_duration.push(l.segment_duration);
                wait.push(l.wait);
                expected_wait.push(l.expected_wait);
                distance.push(l.distance);
                route.push(l.route.clone());
                if with_fares {
                    total_fare.push(it.total_fare.unwrap_or(0.0));
                    cumulative_fare.push(l.cumulative_fare.unwrap_or(0.0));
                }
                if osm_link_ids {
                    links[0].push(l.osm_id_list());
                    links[1].push(l.edge_id_list());
                    links[2].push(l.board_stop_id.clone());
                    links[3].push(l.alight_stop_id.clone());
                }
                if ride_details {
                    ride.push(l);
                }
                if road_features {
                    metres[0].push(it.toll_distance);
                    metres[1].push(it.ferry_distance);
                    metres[2].push(it.unpaved_distance);
                    not_avoided.push(RoadFeature::names(&it.not_avoided));
                }
                if !drop_geometry {
                    geometry.push(l.wkt());
                }
            }
        }
    }
    let geometry: Robj = if drop_geometry {
        ().into()
    } else {
        geometry.into()
    };
    let fares = |v: Vec<f64>| -> Robj {
        if with_fares {
            v.into()
        } else {
            ().into()
        }
    };
    let [toll, ferry, unpaved] = metres;
    let road: Robj = if road_features {
        list!(
            toll_distance = toll,
            ferry_distance = ferry,
            unpaved_distance = unpaved,
            not_avoided = not_avoided
        )
        .into()
    } else {
        ().into()
    };
    let [osm, edges, board, alight] = links.map(|v| -> Robj {
        if osm_link_ids {
            v.into()
        } else {
            ().into()
        }
    });
    Ok(list!(
        total_fare = fares(total_fare),
        cumulative_fare = fares(cumulative_fare),
        pair = pair,
        option = option,
        departure_time = departure,
        total_duration = total_duration,
        total_distance = total_distance,
        segment = segment,
        mode = mode,
        segment_duration = segment_duration,
        wait = wait,
        expected_wait = if notes.expected_waits {
            Robj::from(expected_wait)
        } else {
            ().into()
        },
        distance = distance,
        route = route,
        osm_id_list = osm,
        edge_id_list = edges,
        board_stop_id = board,
        alight_stop_id = alight,
        ride = if ride_details {
            ride.into_robj()
        } else {
            ().into()
        },
        road = road,
        geometry = geometry,
        warnings = warnings,
        expected_wait_note = note
    )
    .into())
}

extendr_module! {
    mod itinerary;
    fn rs_detailed_itineraries;
}
