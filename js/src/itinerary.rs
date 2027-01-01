//! `detailedItineraries()`: the core's itineraries as columns, one element
//! per leg.

use super::{
    err, f64_array, i32_array, parse_transit_modes, points, route_err, street_mode, strings,
    Network,
};
use js_sys::Array;
use peabiru_core::{
    detailed_itineraries_noted, ItineraryLeg, ItineraryNotes, ItineraryParams, RoadFeature,
};
use wasm_bindgen::prelude::*;

/// The `rideDetails` columns that are not the two stop ids, one element
/// per leg: `trip_id` (strings, empty where there is none), `pattern`,
/// `direction_id` (Int32Array, -1 where there is none),
/// `board_stop_sequence`, `alight_stop_sequence` (Int32Array, 0 on street
/// legs).
#[derive(Default)]
pub(crate) struct RideColumns {
    trip_id: Vec<String>,
    ints: [Vec<i32>; 4],
}

impl RideColumns {
    pub(crate) fn push(&mut self, l: &ItineraryLeg) {
        self.trip_id.push(l.trip_id.clone());
        for (c, v) in self.ints.iter_mut().zip([
            l.pattern.map_or(-1, |v| v as i32),
            l.direction_id.map_or(-1, i32::from),
            l.board_stop_sequence.map_or(0, |v| v as i32),
            l.alight_stop_sequence.map_or(0, |v| v as i32),
        ]) {
            c.push(v);
        }
    }

    pub(crate) fn into_array(self) -> Array {
        let out = Array::new();
        out.push(&strings(&self.trip_id));
        for c in &self.ints {
            out.push(&i32_array(c));
        }
        out
    }
}

/// Itineraries between `o[i]` and `d[i]` as an array of columns: `pair`
/// (0-based), `option`, `total_distance`, `segment`, `distance`,
/// `n_points` (Int32Array), `total_duration`, `segment_duration`, `wait`,
/// `x` (longitude), `y` (latitude) (Float64Array), `departure_time`,
/// `mode`, `route` (arrays of strings). The lines' points are `x`, `y`,
/// leg after leg, `n_points` per leg. With `osm_link_ids`, four more
/// arrays of strings: `osm_id_list`, `edge_id_list`, `board_stop_id`,
/// `alight_stop_id` (empty without; the two stop ids also with
/// `ride_details`), then `total_fare` and `cumulative_fare`
/// (Float64Array), the pairs (0-based, Int32Array) whose itineraries in
/// R5 depend on what ran before (see [`itinerary_warnings`]), the columns
/// of [`RideColumns`] (empty without `ride_details`), then
/// `expected_wait` (Uint8Array, 1 for a ride boarded at an expected time)
/// when public transport was routed on a network with frequency-based
/// trips, `null` otherwise (see [`expected_wait_note`]), and last, only on a
/// network with road features, `toll_distance`, `ferry_distance`,
/// `unpaved_distance` (Int32Array, -1 for a trip that is not by car) and
/// `not_avoided` (strings). `avoid` has what the car trips keep off, by name.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn itineraries(
    network: &Network,
    olat: &[f64],
    olon: &[f64],
    dlat: &[f64],
    dlon: &[f64],
    mode: &str,
    transit_modes: &str,
    egress_mode: &str,
    date: u32,
    departure_time: i32,
    time_window: i32,
    max_walk_time: i32,
    max_bike_time: i32,
    max_car_time: i32,
    max_trip_duration: i32,
    walk_speed: f64,
    bike_speed: f64,
    max_rides: usize,
    max_lts: i32,
    shortest_path: bool,
    scenario: JsValue,
    osm_link_ids: bool,
    suboptimal_minutes: i32,
    fare: JsValue,
    max_fare: f64,
    ride_details: bool,
    avoid: Vec<String>,
) -> Result<Array, JsError> {
    let (o, d) = (points(olat, olon)?, points(dlat, dlon)?);
    if o.len() != d.len() {
        return Err(err("origins and destinations must pair up"));
    }
    let mut p = ItineraryParams::default();
    p.scenario = crate::scenario::scenario_of(&scenario)?;
    p.mode = street_mode(mode)?;
    p.transit_modes = parse_transit_modes(transit_modes)?;
    if !p.transit_modes.is_empty() {
        p.egress_mode = street_mode(egress_mode)?;
    }
    p.date = date;
    p.departure_time = departure_time;
    p.time_window = time_window;
    p.max_walk_time = max_walk_time;
    p.max_bike_time = max_bike_time;
    p.max_car_time = max_car_time;
    p.max_trip_duration = max_trip_duration;
    p.walk_speed = walk_speed;
    p.bike_speed = bike_speed;
    p.max_rides = max_rides;
    p.max_lts = max_lts;
    p.shortest_path = shortest_path;
    p.suboptimal_minutes = suboptimal_minutes;
    p.fare_structure = super::fares::fare_arg(&fare)?;
    p.max_fare = max_fare;
    p.n_threads = 1;
    p.osm_link_ids = osm_link_ids;
    p.avoid = super::directions::avoid_of(&avoid)?;
    let (res, notes) = detailed_itineraries_noted(&network.net, &o, &d, &p).map_err(route_err)?;
    let mut ints: [Vec<i32>; 6] = Default::default();
    let mut nums: [Vec<f64>; 5] = Default::default();
    let mut fare_cols: [Vec<f64>; 2] = Default::default();
    let mut texts: [Vec<String>; 7] = Default::default();
    let mut ride = RideColumns::default();
    let mut expected_wait: Vec<u8> = Vec::new();
    let mut metres: [Vec<i32>; 3] = Default::default();
    let mut not_avoided: Vec<String> = Vec::new();
    for (k, its) in res.iter().enumerate() {
        for it in its {
            for (j, l) in it.legs.iter().enumerate() {
                for (c, v) in ints.iter_mut().zip([
                    k as i32,
                    it.option as i32,
                    it.total_distance,
                    j as i32 + 1,
                    l.distance,
                    l.geometry.len() as i32,
                ]) {
                    c.push(v);
                }
                for (c, v) in metres.iter_mut().zip([
                    it.toll_distance,
                    it.ferry_distance,
                    it.unpaved_distance,
                ]) {
                    c.push(v.unwrap_or(-1));
                }
                not_avoided.push(RoadFeature::names(&it.not_avoided));
                nums[0].push(it.total_duration);
                nums[1].push(l.segment_duration);
                nums[2].push(l.wait);
                expected_wait.push(u8::from(l.expected_wait));
                for c in &l.geometry {
                    nums[3].push(c[0]);
                    nums[4].push(c[1]);
                }
                fare_cols[0].push(it.total_fare.unwrap_or(f64::NAN));
                fare_cols[1].push(l.cumulative_fare.unwrap_or(f64::NAN));
                texts[0].push(it.departure_time.clone());
                texts[1].push(l.mode.clone());
                texts[2].push(l.route.clone());
                if osm_link_ids {
                    texts[3].push(l.osm_id_list());
                    texts[4].push(l.edge_id_list());
                }
                if osm_link_ids || ride_details {
                    texts[5].push(l.board_stop_id.clone());
                    texts[6].push(l.alight_stop_id.clone());
                }
                if ride_details {
                    ride.push(l);
                }
            }
        }
    }
    let out = Array::new();
    for c in &ints {
        out.push(&i32_array(c));
    }
    for c in &nums {
        out.push(&f64_array(c));
    }
    // the four id columns are empty without osm_link_ids
    for c in &texts {
        out.push(&strings(c));
    }
    // with a fare structure: total_fare, cumulative_fare
    for c in &fare_cols {
        out.push(&f64_array(c));
    }
    let dependent: Vec<i32> = notes.history_dependent.iter().map(|&i| i as i32).collect();
    out.push(&i32_array(&dependent));
    out.push(&ride.into_array());
    if notes.expected_waits {
        out.push(&js_sys::Uint8Array::from(&expected_wait[..]));
    } else {
        out.push(&JsValue::NULL);
    }
    if network.net.has_road_features() {
        for c in &metres {
            out.push(&i32_array(c));
        }
        out.push(&strings(&not_avoided));
    }
    Ok(out)
}

/// What a call says, once, when it routed public transport on a network
/// with frequency-based trips (`ItineraryNotes::expected_wait_note` of the
/// core).
#[wasm_bindgen]
pub fn expected_wait_note() -> String {
    let mut notes = ItineraryNotes::default();
    notes.expected_waits = true;
    notes.expected_wait_note().unwrap_or_default()
}

/// The warnings of a call of `n_pairs` pairs, given the pairs (0-based,
/// ascending, over the whole call) whose itineraries in R5 depend on what
/// ran before (`ItineraryNotes::warnings` of the core).
#[wasm_bindgen]
pub fn itinerary_warnings(history_dependent: &[i32], n_pairs: usize) -> JsValue {
    let mut notes = ItineraryNotes::default();
    notes.history_dependent = history_dependent.iter().map(|&i| i as usize).collect();
    strings(&notes.warnings(n_pairs))
}
