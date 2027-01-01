//! The names kept are those of the ways, for the direction asked, and
//! follow the edges through splits, connectors and scenarios.

use super::*;
use crate::osm::pbf::{read_pbf, Extract, ReadOptions, Tags};
use crate::street::build::{network_from_extract, network_from_extract_with};
use crate::street::labels::{is_way_routable, permissions};
use crate::street::link::tests::{jittered_grid, Rng};
use crate::street::parkride::{add_link_pair, get_or_create_vertex_near};
use crate::street::restrictions::Cuts;
use crate::street::{Mode, StreetNetwork};
use crate::{BuildOptions, Network, NewStop, TransitModification};

fn owned(kv: &[(&str, &str)]) -> Vec<(String, String)> {
    kv.iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// The names of the forward and of the backward edge of a way.
fn both<'a>(names: &'a mut Option<StreetNames>, kv: &[(&str, &str)]) -> [EdgeNames<'a>; 2] {
    let mut b = NamesBuilder::default();
    let record = b.record(kv, permissions(kv));
    b.push(record);
    let names = names.insert(b.finish());
    [names.edge(0), names.edge(1)]
}

#[test]
fn every_tag_is_kept_and_an_absent_one_is_none() {
    let mut n = None;
    let [f, b] = both(
        &mut n,
        &[
            ("highway", "motorway_link"),
            ("name", "Acesso Boa Viagem"),
            ("ref", "BR-101;PE-008"),
            ("junction:ref", "12A"),
            ("destination", "Recife;Olinda"),
            ("destination:ref", "BR-232"),
            ("oneway", "yes"),
        ],
    );
    assert_eq!(
        f,
        EdgeNames {
            name: Some("Acesso Boa Viagem"),
            way_ref: Some("BR-101;PE-008"),
            destination: Some("Recife;Olinda"),
            destination_ref: Some("BR-232"),
            junction_ref: Some("12A"),
            highway: Some("motorway_link"),
        }
    );
    // the other direction, which cars may not take, leads nowhere
    assert_eq!(
        b,
        EdgeNames {
            destination: None,
            destination_ref: None,
            ..f
        }
    );
    let [f, b] = both(&mut n, &[("highway", "residential")]);
    assert_eq!(f, b);
    assert_eq!(
        f,
        EdgeNames {
            highway: Some("residential"),
            ..EdgeNames::default()
        }
    );
}

/// `destination` is that of the only direction cars may take, and of none
/// when they may take both or neither; `destination:forward` and
/// `destination:backward` are always those of their direction.
#[test]
fn destinations_are_those_of_the_direction() {
    let road = ("highway", "primary");
    let plain = ("destination", "Plain");
    let ahead = ("destination:forward", "Ahead");
    let back = ("destination:backward", "Back");
    /// Tags, and the destination each way.
    type Case<'a> = (&'a [(&'a str, &'a str)], [Option<&'a str>; 2]);
    let cases: [Case; 13] = [
        (&[road, plain], [None, None]),
        (&[road, plain, ("oneway", "yes")], [Some("Plain"), None]),
        (&[road, plain, ("oneway", "-1")], [None, Some("Plain")]),
        (&[road, plain, ("oneway", "no")], [None, None]),
        (
            &[road, plain, ("oneway:motorcar", "yes")],
            [Some("Plain"), None],
        ),
        // one way for bicycles only
        (&[road, plain, ("oneway:bicycle", "yes")], [None, None]),
        // one way without a oneway tag
        (&[("highway", "motorway"), plain], [Some("Plain"), None]),
        (
            &[road, plain, ("junction", "roundabout")],
            [Some("Plain"), None],
        ),
        // one way, but closed to cars
        (
            &[road, plain, ("oneway", "yes"), ("motor_vehicle", "no")],
            [None, None],
        ),
        (&[road, ahead, back], [Some("Ahead"), Some("Back")]),
        (&[road, plain, back], [None, Some("Back")]),
        // the more precise tag first
        (
            &[road, plain, ahead, ("oneway", "yes")],
            [Some("Ahead"), None],
        ),
        (
            &[road, plain, back, ("oneway", "yes")],
            [Some("Plain"), Some("Back")],
        ),
    ];
    for (kv, expected) in cases {
        let mut n = None;
        let got = both(&mut n, kv).map(|e| e.destination);
        assert_eq!(got, expected, "{kv:?}");
        // `destination:ref` by the same rule, on its own
        let refs: Vec<(String, &str)> = kv
            .iter()
            .map(|(k, v)| (k.replace("destination", "destination:ref"), *v))
            .collect();
        let refs: Vec<(&str, &str)> = refs.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let got = both(&mut n, &refs);
        assert_eq!(got.map(|e| e.destination_ref), expected, "{refs:?}");
        assert_eq!(got.map(|e| e.destination), [None, None], "{refs:?}");
    }
}

#[test]
fn ways_tagged_alike_share_a_record_and_texts_are_kept_once() {
    let mut b = NamesBuilder::default();
    let mut record = |kv: &[(&str, &str)]| b.record(kv, (0, 0));
    let first = record(&[("highway", "primary"), ("name", "A"), ("lanes", "2")]);
    let same = record(&[("name", "A"), ("highway", "primary")]);
    let other = record(&[("highway", "primary"), ("name", "B"), ("ref", "A")]);
    assert_eq!((first, same, other), (0, 0, 1));
    assert_eq!(b.tables.records.len(), 2);
    let texts: Vec<&str> = (0..b.tables.n_texts()).map(|t| b.tables.text(t)).collect();
    assert_eq!(texts, ["A", "primary", "B"]);
}

/// The grid of the linking tests, each way with a name of its own, and a
/// park-and-ride near one of its streets.
fn named_grid() -> Extract {
    let mut ex = jittered_grid(&mut Rng(7), 8, -30.0, -51.2, 0.002);
    for w in &mut ex.ways {
        w.tags.0.push(("name".into(), format!("Street {}", w.id)));
    }
    ex.pois.push((
        1 << 40,
        -299_930_000,
        -511_930_000,
        Tags(owned(&[("park_ride", "yes")])),
    ));
    ex
}

/// Every pair of the network has the name of its way, and one made from no
/// way has none; the number of pairs of each kind.
fn check_grid(net: &StreetNetwork) -> (usize, usize) {
    let names = net.names.as_ref().unwrap();
    assert_eq!(names.pair_record.len(), net.pair_way.len());
    let mut n = (0, 0);
    for (k, &way) in net.pair_way.iter().enumerate() {
        for e in [names.edge(2 * k), names.edge(2 * k + 1)] {
            if way > 0 {
                assert_eq!(e.name, Some(format!("Street {way}").as_str()));
                assert_eq!(e.highway, Some("residential"));
            } else {
                assert_eq!(e, EdgeNames::default());
            }
        }
        *(if way > 0 { &mut n.0 } else { &mut n.1 }) += 1;
    }
    n
}

#[test]
fn splits_keep_the_names_and_connectors_have_none() {
    let mut net = network_from_extract_with(named_grid(), true);
    // the park-and-ride split a street
    let without = network_from_extract_with(
        Extract {
            pois: Vec::new(),
            ..named_grid()
        },
        true,
    );
    let before = check_grid(&without);
    assert_eq!(before.1, 0);
    let (streets, connectors) = check_grid(&net);
    assert_eq!(streets, before.0 + 1);
    assert!(connectors > 0);
    // points linked as transit stops are
    let mut rng = Rng(5);
    for _ in 0..60 {
        let lat = -30.0 + rng.unit() * 0.014;
        let lon = -51.2 + rng.unit() * 0.014;
        let v = get_or_create_vertex_near(&mut net, &mut Cuts::default(), lat, lon, Mode::Walk)
            .unwrap();
        add_link_pair(&mut net, v, 0, 1000, -1);
    }
    let after = check_grid(&net);
    assert!(after.0 > streets + 30, "{after:?}");
    assert_eq!(after.1, connectors + 60);
}

/// Names change nothing else in the network.
#[test]
fn the_rest_of_the_network_is_the_same() {
    let plain = network_from_extract(named_grid());
    assert!(plain.names.is_none());
    let mut named = network_from_extract_with(named_grid(), true);
    assert_eq!(
        crate::street::saved::same(&plain, &named),
        Err("names"),
        "only the names differ"
    );
    named.names = None;
    crate::street::saved::same(&plain, &named).unwrap();
}

/// On the São Paulo sample with its stops linked, and with a stop added by
/// a scenario, the names of each edge are the tags of its way in the file.
#[test]
fn the_sample_has_the_tags_of_its_ways() {
    let Some(spo) = crate::sample_data::spo() else {
        return;
    };
    let read = |name: &str| std::fs::read(format!("{spo}/{name}")).unwrap();
    let (pbf, gtfs) = (read("spo_osm.pbf"), read("spo_gtfs.zip"));
    let ways = |t: &[(&str, &str)]| is_way_routable(t);
    let ex = read_pbf(
        &pbf,
        &ReadOptions {
            way_filter: &ways,
            relation_filter: None,
            node_tag_filter: None,
            ref_count_filter: None,
            poi_filter: None,
            n_threads: 1,
        },
    )
    .unwrap();
    let tags: HashMap<i64, &Tags> = ex.ways.iter().map(|w| (w.id, &w.tags)).collect();
    let opts = BuildOptions {
        street_names: true,
        ..BuildOptions::default()
    };
    let net = crate::build_from_bytes(&pbf, &[("spo_gtfs.zip", &gtfs)], &opts).unwrap();

    let check = |net: &Network| -> usize {
        let s = net.street();
        let ids: Vec<u32> = (0..s.n_edges() as u32).collect();
        let t = crate::street_edge_attributes(net, &ids).unwrap();
        assert_eq!(t.edge_id, ids);
        let mut named = 0;
        for i in 0..ids.len() {
            let of = |key: &str| {
                let way = tags.get(&t.osm_id[i])?;
                way.get(key).map(str::to_string)
            };
            assert_eq!(t.osm_id[i] > 0, tags.contains_key(&t.osm_id[i]));
            assert_eq!(t.name[i], of("name"));
            assert_eq!(t.r#ref[i], of("ref"));
            assert_eq!(t.junction_ref[i], of("junction:ref"));
            assert_eq!(t.highway[i], of("highway"));
            named += usize::from(t.name[i].is_some());
        }
        named
    };
    let named = check(&net);
    assert!(named > 1000, "{named}");

    let (lat, lon) = (-23.5563, -46.6290);
    let stops = vec![NewStop::new("new:1", lat, lon)];
    let more = TransitModification::add_stops(stops);
    let scenario = crate::apply_transit_scenario(&net, &[more]).unwrap();
    assert!(scenario.street().n_edges() > net.street().n_edges());
    assert!(check(&scenario) >= named);
    // the scenario's copy of the streets shares the texts
    let tables = |n: &Network| Arc::clone(&n.street().names.as_ref().unwrap().tables);
    assert!(Arc::ptr_eq(&tables(&net), &tables(&scenario)));
}

#[test]
fn edges_are_given_as_asked_and_a_wrong_one_is_refused() {
    let layer = crate::TransitLayer::default();
    let street = network_from_extract_with(named_grid(), true);
    let n = street.n_edges() as u32;
    let net = Network::new(street, layer);
    assert!(net.has_street_names());
    let t = crate::street_edge_attributes(&net, &[5, 0, 5]).unwrap();
    assert_eq!(t.edge_id, [5, 0, 5]);
    assert_eq!(t.name[0], t.name[2]);
    let edges = crate::street_edges(&net);
    for (row, e) in [(0, 5), (1, 0)] {
        let i = (0..edges.len())
            .find(|&i| edges.edge_index(i) == e)
            .unwrap();
        assert_eq!(t.osm_id[row], edges.osm_id(i));
        assert_eq!(t.class[row], edges.street_class(i));
        assert_eq!(t.length_m[row], edges.length_m(i));
    }
    let none = crate::street_edge_attributes(&net, &[]).unwrap();
    assert_eq!(none, Default::default());
    let e = crate::street_edge_attributes(&net, &[0, n]).unwrap_err();
    let e = e.to_string();
    assert!(
        e.contains(&format!("{n} (number 2 of the list) is not an edge")),
        "{e}"
    );
    assert!(crate::street_edge_attributes(&net, &[u32::MAX]).is_err());
}
