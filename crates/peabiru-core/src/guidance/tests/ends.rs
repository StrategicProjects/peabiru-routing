//! Trips from and to the junctions of a town: the streets that they leave
//! by and arrive at, by the search and by the car hierarchy.

use super::*;
use crate::itinerary::geom::line_length_raw;

/// The rows from one place to another by the search and by the hierarchy,
/// which are the same.
fn both_ways(town: &Town, from: At, to: At, p: &DrivingParams) -> Vec<Maneuver> {
    let net = town.network(true);
    let mut fast = net.clone();
    let (h, _) = CarHierarchy::of(&fast, 1, &CancelToken::new(), |_, _| ()).unwrap();
    fast.car_hierarchy = Some(std::sync::Arc::new(h));
    let [a, b] = [&net, &fast].map(|net| {
        let mut all = driving_directions(net, &[degrees(from)], &[degrees(to)], p).unwrap();
        all.pop().unwrap()
    });
    assert_eq!(a, b, "{from:?} to {to:?}");
    a
}

/// What is driven: metres, seconds, and the metres of the line.
fn driven(rows: &[Maneuver]) -> (i32, i32, i32) {
    let along = |m: &Maneuver| line_length_raw(&m.geometry);
    (
        rows.iter().map(|m| m.distance).sum(),
        rows.iter().map(|m| m.duration).sum(),
        java_round(rows.iter().map(along).sum()) as i32,
    )
}

/// The junction that a one-way street ends at where it starts is reached
/// without going round it.
#[test]
fn a_one_way_loop_is_not_gone_round_at_its_junction() {
    let j = (0.0, 0.0);
    for radius in [40.0, 1.0] {
        let (p, q) = ((radius, radius), (-radius, radius));
        for way in ["oneway=yes", "oneway=-1", "junction=roundabout"] {
            let mut t = Town::default();
            // (the point meets the street drawn first)
            t.way(
                &format!("highway=residential|name=Laco|{way}"),
                &[j, p, q, j],
            );
            t.way("highway=residential|name=Rua", &[(0.0, -300.0), j]);
            t.bends.extend([p, q]);
            let net = t.network(true);
            let at = find_split_driving(&net, 0.0, 0.0, &mut Vec::new()).unwrap();
            assert!(is_one_way(&net, &at) && at.vertex0 == at.vertex1);
            let rows = both_ways(&t, (0.0, -200.0), j, &DrivingParams::default());
            assert_eq!(driven(&rows), (200, 17, 200), "{way}, {radius} m");
            // into the loop it is still that way round
            if radius > 1.0 {
                let into = both_ways(&t, (0.0, -200.0), (40.0, 39.0), &DrivingParams::default());
                let round = if way == "oneway=-1" { 335 } else { 255 };
                assert!(
                    (driven(&into).0 - round).abs() < 4,
                    "{way}: {:?}",
                    driven(&into)
                );
            }
        }
    }
}
