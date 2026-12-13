//! The off-street stretches of a direct trip: a point away from the
//! streets is reached on foot from where it meets the street (its split),
//! at the origin and at the destination alike. On the São Paulo sample of
//! the repository: points of a grid over the sample's box, some on the
//! streets and some hundreds of metres from any street.

use super::geom::off_street_m;
use super::{detailed_itineraries_noted, Itinerary, ItineraryParams};
use crate::street::build::build_network;
use crate::street::link::{find_split, Split};
use crate::street::router::travel_time_seconds;
use crate::street::{BuildOptions, Mode, RouteParams, StreetNetwork};

/// `(lat, lon)`.
type Pt = (f64, f64);

/// The grid points that link, with their splits, by `mode`.
fn grid(net: &StreetNetwork, mode: Mode) -> Vec<(Pt, Split)> {
    // the box of the sample's points, a little wider
    let (lat0, lat1, lon0, lon1) = (-23.575, -23.525, -46.665, -46.605);
    let n = 40;
    let mut out = Vec::new();
    let mut scratch = Vec::new();
    for i in 0..n {
        for j in 0..n {
            let lat = lat0 + (lat1 - lat0) * (f64::from(i) + 0.5) / f64::from(n);
            let lon = lon0 + (lon1 - lon0) * (f64::from(j) + 0.5) / f64::from(n);
            if let Some(s) = find_split(net, lat, lon, mode, &mut scratch) {
                out.push(((lat, lon), s));
            }
        }
    }
    out
}

/// Where a split meets the street, `(lat, lon)`.
fn on_street(s: &Split) -> Pt {
    (f64::from(s.fixed_lat) / 1e7, f64::from(s.fixed_lon) / 1e7)
}

fn walk_secs(s: &Split) -> i32 {
    // 3.6 km/h: 1 m/s
    s.distance_to_edge_mm / 1000
}

fn direct(net: &StreetNetwork, o: Pt, d: Pt, mode: Mode) -> Option<Itinerary> {
    let p = ItineraryParams {
        mode,
        max_walk_time: 240,
        max_bike_time: 240,
        max_car_time: 240,
        max_trip_duration: 240,
        n_threads: 1,
        ..ItineraryParams::default()
    };
    let (mut its, _) = detailed_itineraries_noted(net, None, &[o], &[d], &p).unwrap();
    let mut its = its.pop().unwrap();
    assert!(its.len() <= 1);
    let it = its.pop()?;
    assert_eq!(it.legs.len(), 1);
    assert_eq!(it.total_duration_s, it.legs[0].duration_s);
    assert_eq!(it.total_distance, it.legs[0].distance);
    Some(it)
}

/// Pairs of points of `g`: `n` with the first point far from the streets
/// (by `far`, metres) and the second on them (`near`), `n` the other way
/// round and `n` with both far, 600 m to 2.5 km apart; and the
/// classes they are in.
fn pairs(g: &[(Pt, Split)], far: i32, n: usize) -> Vec<(usize, usize, &'static str)> {
    let is_far = |k: usize| g[k].1.distance_to_edge_mm >= far * 1000;
    let is_near = |k: usize| g[k].1.distance_to_edge_mm <= 10_000;
    let apart = |a: usize, b: usize| {
        let ((la, lo), (lb, lob)) = (g[a].0, g[b].0);
        let m = crate::fastmath_trig::haversine_m(la, lo, lb, lob);
        (600.0..2500.0).contains(&m)
    };
    let mut out = Vec::new();
    for (class, first, second) in [
        (
            "far origin",
            &is_far as &dyn Fn(usize) -> bool,
            &is_near as &dyn Fn(usize) -> bool,
        ),
        ("far destination", &is_near, &is_far),
        ("both far", &is_far, &is_far),
    ] {
        let mut k = 0;
        'outer: for a in (0..g.len()).filter(|&a| first(a)) {
            for b in (0..g.len())
                .rev()
                .filter(|&b| b != a && second(b) && apart(a, b))
            {
                if g[a].1.edge == g[b].1.edge {
                    continue;
                }
                out.push((a, b, class));
                k += 1;
                if k == n {
                    break 'outer;
                }
                continue 'outer;
            }
        }
        assert_eq!(k, n, "{class}: too few pairs");
    }
    out
}

/// Moving an end of a direct trip from a point off the street to where it
/// meets the street takes the off-street walk (at the walking speed,
/// whatever the mode) out of the duration and its length out of the
/// distance: at the origin, at the destination and at both.
#[test]
fn both_ends_count_the_walk_off_the_street() {
    let Some(spo) = crate::sample_data::spo() else {
        return;
    };
    let net = build_network(format!("{spo}/spo_osm.pbf"), &BuildOptions::default()).unwrap();
    for mode in [Mode::Walk, Mode::Bicycle, Mode::Car] {
        let g = grid(&net, mode);
        let far = if mode == Mode::Car { 100 } else { 150 };
        let mut checked = 0;
        for (a, b, class) in pairs(&g, far, 6) {
            let ((o, so), (d, sd)) = (g[a], g[b]);
            let Some(full) = direct(&net, o, d, mode) else {
                continue;
            };
            // the same trip from and to the points on the street
            let bare = direct(&net, on_street(&so), on_street(&sd), mode).expect("reached");
            let from_street = direct(&net, on_street(&so), d, mode).expect("reached");
            let to_street = direct(&net, o, on_street(&sd), mode).expect("reached");
            let (off_o, off_d) = (walk_secs(&so), walk_secs(&sd));
            let (m_o, m_d) = (off_street_m(&so, o), off_street_m(&sd, d));
            let what = format!("{mode:?} {class}: {o:?} -> {d:?}");
            // a point on the street links with no stretch of its own
            assert!(bare.total_duration_s <= full.total_duration_s, "{what}");
            // seconds: the search's start and the end differ by the
            // rounding of a whole second at most
            let near = |x: i32, y: i32| (x - y).abs() <= 1;
            assert!(
                near(full.total_duration_s, bare.total_duration_s + off_o + off_d),
                "{what}: {} against {} + {off_o} + {off_d}",
                full.total_duration_s,
                bare.total_duration_s
            );
            assert!(
                near(from_street.total_duration_s, bare.total_duration_s + off_d),
                "{what}"
            );
            assert!(
                near(to_street.total_duration_s, bare.total_duration_s + off_o),
                "{what}"
            );
            // metres: the line runs along the same streets, rounded once
            let close = |x: i32, y: f64| (f64::from(x) - y).abs() <= 1.0;
            assert!(
                close(
                    full.total_distance,
                    f64::from(bare.total_distance) + m_o + m_d
                ),
                "{what}: {} against {} + {m_o} + {m_d}",
                full.total_distance,
                bare.total_distance
            );
            assert!(
                close(
                    from_street.total_distance,
                    f64::from(bare.total_distance) + m_d
                ),
                "{what}"
            );
            assert!(
                close(
                    to_street.total_distance,
                    f64::from(bare.total_distance) + m_o
                ),
                "{what}"
            );
            // the geometry stays the line along the streets
            assert_eq!(full.legs[0].geometry, bare.legs[0].geometry, "{what}");
            checked += 1;
        }
        assert!(checked >= 15, "{mode:?}: {checked} pairs checked");
    }
}

/// On foot, the direct itinerary takes the time of the travel-time matrix
/// (in seconds, before the matrix rounds them down to minutes), pairs far
/// from the streets included; and the trip limit counts the stretch at the
/// destination.
#[test]
fn walking_itineraries_take_the_matrix_time() {
    let Some(spo) = crate::sample_data::spo() else {
        return;
    };
    let net = build_network(format!("{spo}/spo_osm.pbf"), &BuildOptions::default()).unwrap();
    let g = grid(&net, Mode::Walk);
    // every 23rd point against every 29th
    let a: Vec<usize> = (0..g.len()).step_by(23).collect();
    let b: Vec<usize> = (3..g.len()).step_by(29).collect();
    let (mut o, mut d) = (Vec::new(), Vec::new());
    for &i in &a {
        for &j in &b {
            if g[i].1.edge != g[j].1.edge {
                o.push(g[i].0);
                d.push(g[j].0);
            }
        }
    }
    let rp = RouteParams {
        max_trip_duration: 240,
        n_threads: 0,
        ..RouteParams::default()
    };
    let p = ItineraryParams {
        max_walk_time: 240,
        max_trip_duration: 240,
        ..ItineraryParams::default()
    };
    let (its, _) = detailed_itineraries_noted(&net, None, &o, &d, &p).unwrap();
    let (mut n, mut far, mut exact) = (0, 0, 0);
    for (k, it) in its.iter().enumerate() {
        let secs = travel_time_seconds(&net, &o[k..=k], &d[k..=k], Mode::Walk, &rp, |_, t| {
            t.map(|t| t[0])
        })
        .unwrap()[0];
        let Some(secs) = secs.filter(|&s| s != i32::MAX) else {
            assert!(it.is_empty(), "pair {k}: an itinerary but no matrix time");
            continue;
        };
        if secs > 240 * 60 {
            continue;
        }
        let it = it
            .first()
            .unwrap_or_else(|| panic!("pair {k}: no itinerary, {secs} s"));
        // the matrix times the partial edge at the destination in whole
        // milliseconds per second, the itinerary rounds it to the second
        assert!(
            (it.total_duration_s - secs).abs() <= 1,
            "pair {k}: itinerary {} s, matrix {secs} s",
            it.total_duration_s
        );
        exact += i32::from(it.total_duration_s == secs);
        n += 1;
        let dist = |p: Pt| {
            let mut scratch = Vec::new();
            find_split(&net, p.0, p.1, Mode::Walk, &mut scratch)
                .unwrap()
                .distance_to_edge_mm
        };
        if dist(o[k]) >= 100_000 || dist(d[k]) >= 100_000 {
            far += 1;
        }
    }
    assert!(n >= 400, "{n} pairs");
    assert!(
        far >= 50,
        "{far} pairs with a point 100 m or more from the streets"
    );
    // to the second in about half of them
    assert!(exact * 3 >= n, "{exact} of {n} to the second");

    // the trip limit: a destination just inside it on the street and just
    // outside it once the walk off the street is counted
    let (od, sd) = g
        .iter()
        .copied()
        .filter(|(_, s)| s.distance_to_edge_mm >= 200_000)
        .max_by_key(|(_, s)| s.distance_to_edge_mm)
        .unwrap();
    let start = g
        .iter()
        .find(|(p, s)| {
            s.distance_to_edge_mm <= 5_000
                && crate::fastmath_trig::haversine_m(p.0, p.1, od.0, od.1) > 1500.0
        })
        .unwrap()
        .0;
    let bare = direct(&net, start, on_street(&sd), Mode::Walk).unwrap();
    let full = direct(&net, start, od, Mode::Walk).unwrap();
    assert!(full.total_duration_s >= bare.total_duration_s + walk_secs(&sd) - 1);
    let limit_min = bare.total_duration_s / 60 + 1;
    assert!(
        limit_min * 60 < full.total_duration_s,
        "the stretch is long enough"
    );
    let p = ItineraryParams {
        max_walk_time: limit_min,
        n_threads: 1,
        ..ItineraryParams::default()
    };
    let run = |d: Pt| {
        detailed_itineraries_noted(&net, None, &[start], &[d], &p)
            .unwrap()
            .0
    };
    assert_eq!(run(on_street(&sd))[0].len(), 1);
    assert!(
        run(od)[0].is_empty(),
        "beyond the limit with the walk off the street"
    );
}
