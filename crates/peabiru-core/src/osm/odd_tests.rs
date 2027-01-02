//! Files that no program writes, and those made to do harm: each ends in an
//! error that says what is wrong, or is read at a cost in proportion to what
//! it holds.

use super::pbf::*;
use super::protobuf::{encode::*, Fields, Packed, Value};
use super::written::{blob, block, grid, texts, Block};
use crate::street::build::build_network_from;
use crate::street::{BuildOptions, StreetNetwork};
use std::time::{Duration, Instant};

/// The network of a file, or what is wrong with it.
fn build(file: &[u8]) -> Result<StreetNetwork, String> {
    let how = BuildOptions::default();
    let built = build_network_from("odd.osm.pbf".as_ref(), PbfSource::Bytes(file), &how);
    built.map_err(|e| {
        let e = e.to_string();
        let says = e.strip_prefix("odd.osm.pbf: malformed PBF file: ");
        says.unwrap_or_else(|| panic!("no name or no cause: {e}"))
            .to_string()
    })
}

/// Well above what any of these takes in a debug build on a busy machine,
/// and well below what they took.
fn soon(started: Instant) {
    let took = started.elapsed();
    assert!(took < Duration::from_secs(20), "{took:?}");
}

/// A relation with tags and as many members as `n`, all of the same role:
/// its texts are numbers of a table.
fn relation(id: u64, tags: &[(u64, u64)], role: u64, n: usize) -> Vec<u8> {
    let mut r = Vec::new();
    field_varint(&mut r, 1, id);
    field_bytes(&mut r, 2, &packed(tags.iter().map(|t| t.0)));
    field_bytes(&mut r, 3, &packed(tags.iter().map(|t| t.1)));
    field_bytes(&mut r, 8, &packed(vec![role; n]));
    field_bytes(&mut r, 9, &packed(vec![zz(1); n]));
    field_bytes(&mut r, 10, &packed(vec![0; n]));
    let mut group = Vec::new();
    field_bytes(&mut group, 4, &r);
    group
}

/// The file of a grid of streets and of another block.
fn with_block(block: &[u8]) -> Vec<u8> {
    let mut f = grid(7).file();
    f.extend(blob("OSMData", block, true));
    f
}

/// A role of 1 MiB that 100,000 members have: 100 GiB when each is given a
/// copy.
#[test]
fn a_role_is_not_copied_for_each_member() {
    let t = Instant::now();
    let role = "x".repeat(1 << 20);
    for kind in ["route", "restriction"] {
        let rule = relation(1, &[(1, 2)], 3, 100_000);
        let net = build(&with_block(&block(&["", "type", kind, &role], &[rule]))).unwrap();
        assert!(net.n_edges() > 100);
    }
    soon(t);
}

const TOO_MUCH_TEXT: &str = "its tags repeat the same long texts over and over";
const TOO_MUCH_KEPT: &str = "its turn restrictions and park-and-rides take far more memory than a \
                             file of this size has use for";
const INFLATES: &str = "its blocks inflate to far more than a file of this size holds";

/// A tag of 1 MiB that each of some thousand elements has.
#[test]
fn texts_repeated_without_measure_are_an_error() {
    let t = Instant::now();
    let long = "x".repeat(1 << 20);
    // kept of each restriction
    let table = ["", "type", "restriction", &long, "note"];
    let rules = |n, key| {
        let rules = (0..n).map(|id| relation(id, &[(1, 2), (key, 3)], 0, 1));
        with_block(&block(&table, &rules.collect::<Vec<_>>()))
    };
    assert!(build(&rules(20, 2)).is_ok());
    assert_eq!(build(&rules(100, 2)).unwrap_err(), TOO_MUCH_KEPT);
    // the restrictions have no use for a note
    assert!(build(&rules(10_000, 4)).is_ok());
    // nor do park-and-rides
    let parks = (0..10_000).map(|id| {
        let (mut node, mut group) = (Vec::new(), Vec::new());
        field_varint(&mut node, 1, zz(1_000 + id));
        field_bytes(&mut node, 2, &packed([1]));
        field_bytes(&mut node, 3, &packed([2]));
        field_varint(&mut node, 8, zz(5_000));
        field_varint(&mut node, 9, zz(5_000));
        field_bytes(&mut group, 1, &node);
        group
    });
    let parks = block(&["", "park_ride", &long], &parks.collect::<Vec<_>>());
    assert!(build(&with_block(&parks)).is_ok());
    // told apart for each way
    let table = ["", "highway", "residential", "name", &long];
    let ways = |n| {
        let ways = (0..n).map(|id| {
            let (mut way, mut group) = (Vec::new(), Vec::new());
            field_varint(&mut way, 1, 9_000 + id);
            field_bytes(&mut way, 2, &packed([1, 3]));
            field_bytes(&mut way, 3, &packed([2, 4]));
            field_bytes(&mut way, 8, &packed_delta(&[1, 2]));
            field_bytes(&mut group, 3, &way);
            group
        });
        block(&table, &ways.collect::<Vec<_>>())
    };
    assert!(build(&with_block(&ways(20))).is_ok());
    assert_eq!(build(&with_block(&ways(1_100))).unwrap_err(), TOO_MUCH_TEXT);
    // in many blocks, none of which has too much
    let one = blob("OSMData", &ways(50), true);
    let file = |n| [grid(7).file(), one.repeat(n)].concat();
    assert!(build(&file(2)).is_ok());
    assert_eq!(build(&file(30)).unwrap_err(), TOO_MUCH_TEXT);
    soon(t);
}

/// Relations with nothing but tags or members, which take a byte or two each
/// and are kept in dozens, in one block and in many.
#[test]
fn relations_take_memory_by_what_is_kept_of_them() {
    let t = Instant::now();
    let table = ["", "type", "restriction", "no_u_turn"];
    let in_blocks = |groups: &[Vec<u8>], blocks: usize| {
        let one = blob("OSMData", &block(&table, groups), true);
        build(&[grid(7).file(), one.repeat(blocks)].concat())
    };
    // tags that are not kept, a million of them
    let mut tags = vec![(0, 0); 1_000_000];
    tags.extend([(1, 2), (2, 3)]);
    assert!(in_blocks(&[relation(1, &tags, 0, 1)], 1).is_ok());
    assert!(in_blocks(&[relation(1, &[(1, 2), (2, 3)], 0, 100_000)], 1).is_ok());
    let many = relation(1, &[(1, 2), (2, 3)], 0, 3_000_000);
    assert_eq!(in_blocks(&[many], 1).unwrap_err(), TOO_MUCH_KEPT);
    let some = relation(1, &[(1, 2), (2, 3)], 0, 100_000);
    assert_eq!(in_blocks(&[some], 30).unwrap_err(), TOO_MUCH_KEPT);
    // small ones, a few thousand to a block
    let small: Vec<Vec<u8>> = (0..2_000)
        .map(|id| relation(id, &[(1, 2), (2, 3)], 0, 1))
        .collect();
    assert!(in_blocks(&small, 2).is_ok());
    assert_eq!(in_blocks(&small, 200).unwrap_err(), TOO_MUCH_KEPT);
    soon(t);
}

/// Blocks of nothing but zeros, a thousandth of their size in the file.
#[test]
fn blocks_that_inflate_without_measure_are_an_error() {
    let t = Instant::now();
    // (a field that no reader knows)
    let mut zeros = Vec::new();
    field_bytes(&mut zeros, 99, &vec![0; 16 << 20]);
    for kind in ["OSMData", "OSMHeader"] {
        let one = blob(kind, &zeros, true);
        let file = |n| [grid(7).file(), one.repeat(n)].concat();
        assert!(build(&file(2)).is_ok());
        assert!(one.len() < 20_000);
        assert_eq!(build(&file(12)).unwrap_err(), INFLATES, "{kind}");
    }
    soon(t);
}

/// Of a node that is in the file again, as in two extracts put one after the
/// other, the last occurrence counts, for its tags as for its place: what it
/// no longer has is gone, and a park-and-ride is there once.
#[test]
fn a_node_that_is_there_again_has_its_last_tags_alone() {
    use crate::street::vertex_flags::*;
    let with = |crossing: &[(&str, &str)], park: &[(&str, &str)]| {
        let mut f = grid(7);
        f.nodes[24].2 = texts(crossing);
        f.nodes.push((9_999, [30_180, 25_000], texts(park)));
        f.file()
    };
    let closed = with(
        &[("access", "no"), ("highway", "traffic_signals")],
        &[("park_ride", "yes")],
    );
    let open = with(&[], &[]);
    let flags = |file: &[&[u8]]| {
        let net = build(&file.concat()).unwrap();
        let n = |flag| net.v_flags.iter().filter(|&&f| f & flag != 0).count();
        let of_each = [IMPASSABLE, TRAFFIC_SIGNAL, PARK_AND_RIDE].map(n);
        (net.n_vertices(), net.n_edges(), of_each)
    };
    assert_eq!(flags(&[&open]).2, [0, 0, 0]);
    assert!(flags(&[&closed]).2.iter().all(|&n| n > 0));
    for (first, last) in [(&closed, &open), (&open, &closed), (&closed, &closed)] {
        // (the streets there twice meet at every node, as they do anyway)
        assert_eq!(flags(&[first, last]), flags(&[last, last]));
        assert_eq!(flags(&[first, last]), flags(&[last]));
    }
}

/// The same fields with every repeated one written again and again, a value
/// or a few at a time, packed or not.
fn in_parts(message: &[u8], repeated: &[u32], packed_ones: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for field in Fields::new(message) {
        match field.unwrap() {
            (n, Value::Varint(v)) => field_varint(&mut out, n, v),
            (n, Value::Bytes(b)) if repeated.contains(&n) => {
                let values: Vec<u64> = Packed::new(b).map(Result::unwrap).collect();
                for (i, some) in values.chunks(3).enumerate() {
                    if packed_ones || i % 2 == 1 {
                        field_bytes(&mut out, n, &packed(some.iter().copied()));
                        field_bytes(&mut out, n, &[]);
                    } else {
                        some.iter().for_each(|&v| field_varint(&mut out, n, v));
                    }
                }
            }
            (n, Value::Bytes(b)) => field_bytes(&mut out, n, b),
            (_, other) => panic!("{other:?}"),
        }
    }
    out
}

/// A repeated field that is packed in several parts, or not at all, is all of
/// them one after the other, as the format has it, be it of differences.
#[test]
fn repeated_fields_may_come_in_parts() {
    let mut f = grid(7);
    f.nodes[10].2 = texts(&[("highway", "traffic_signals"), ("note", "a")]);
    f.nodes[24].2 = texts(&[("access", "no")]);
    let member = |kind, id, role: &str| (kind, id, role.to_string());
    f.ways[5].2.push(("name".into(), "b".into()));
    f.relations.push((
        1,
        vec![
            member(MemberKind::Way, 1003, "from"),
            member(MemberKind::Node, 25, "via"),
            member(MemberKind::Way, 2003, "via"),
            member(MemberKind::Way, 1005, "to"),
            member(MemberKind::Relation, 7, ""),
        ],
        texts(&[("type", "restriction"), ("restriction", "no_u_turn")]),
    ));
    let read = |block: &[u8]| {
        let file = blob("OSMData", block, true);
        let all = |_: &[(&str, &str)]| true;
        let how = ReadOptions {
            way_filter: &all,
            relation_filter: Some(&all),
            node_tag_filter: Some(&all),
            ref_count_filter: Some(&all),
            poi_filter: Some(&all),
            n_threads: 1,
        };
        format!("{:?}", read_pbf(&file, &how).unwrap())
    };
    for dense in [false, true] {
        f.dense = dense;
        let whole = f.bytes();
        for packed_ones in [false, true] {
            let mut parts = Vec::new();
            for field in Fields::new(&whole) {
                let (n, Value::Bytes(group)) = field.unwrap() else {
                    panic!("no group")
                };
                let mut to = Vec::new();
                for element in Fields::new(group) {
                    let (kind, Value::Bytes(element)) = element.unwrap() else {
                        panic!("no element")
                    };
                    let repeated: &[u32] = match (n, kind) {
                        (1, _) => &[],
                        (_, 1) => &[2, 3],
                        (_, 2) => &[1, 8, 9, 10],
                        (_, 3) => &[2, 3, 8],
                        _ => &[2, 3, 8, 9, 10],
                    };
                    match n {
                        1 => field_bytes(&mut to, kind, element),
                        _ => field_bytes(&mut to, kind, &in_parts(element, repeated, packed_ones)),
                    }
                }
                field_bytes(&mut parts, n, &to);
            }
            assert_ne!(parts, whole);
            let (parts, whole) = (read(&parts), read(&whole));
            assert!(whole.contains("traffic_signals") && whole.contains("Relation"));
            assert_eq!(parts, whole);
        }
    }
}

/// Nodes that are nowhere on Earth, or that do not say where they are, and
/// elements without an id, which were taken for those of the number 0.
#[test]
fn nodes_out_of_the_map_are_an_error() {
    let refused = |change: &dyn Fn(&mut Block), dense| {
        let mut f = grid(7);
        f.dense = dense;
        change(&mut f);
        build(&f.file()).err()
    };
    let moved = |to: [i64; 2]| move |f: &mut Block| f.nodes[3].1 = to;
    for dense in [false, true] {
        for most in [[900_000_000, 1_800_000_000], [-900_000_000, -1_800_000_000]] {
            assert_eq!(refused(&moved(most), dense), None);
        }
        let says = |which: &str, value: i64| {
            Some(format!(
                "node 4: {which} out of range (offset 0, granularity 100, value {value})"
            ))
        };
        for lat in [900_000_001, 1_000_000_000, i64::from(i32::MIN), 1 << 40] {
            assert_eq!(refused(&moved([lat, 0]), dense), says("latitude", lat));
        }
        for lon in [-1_800_000_001, 2_000_000_000, i64::from(i32::MIN), i64::MAX] {
            assert_eq!(refused(&moved([0, lon]), dense), says("longitude", lon));
        }
    }
    let element = |kind: u32, without: u32| {
        let mut e = Vec::new();
        for field in [1, 8, 9].into_iter().filter(|&f| f != without) {
            match kind {
                1 => field_varint(&mut e, field, zz(5)),
                _ if field == 1 => field_varint(&mut e, field, 5),
                _ => {}
            }
        }
        let mut group = Vec::new();
        field_bytes(&mut group, kind, &e);
        build(&with_block(&block(&[""], &[group]))).err()
    };
    let says = |e: &str| Some(e.to_string());
    assert_eq!(element(1, 0), None);
    let nowhere = "node 5 has no latitude or no longitude";
    assert_eq!(
        (element(1, 8), element(1, 9)),
        (says(nowhere), says(nowhere))
    );
    assert_eq!(element(1, 1), says("a node without an id"));
    assert_eq!(element(3, 1), says("a way without an id"));
    assert_eq!(element(4, 1), says("a relation without an id"));
}

/// Streets across a part of the world: one is a street like any other, and
/// some thousand of them, in a file of a few bytes each, would be in
/// billions of the cells that streets are looked for in.
#[test]
fn streets_across_the_world_are_an_error_when_they_are_many() {
    let t = Instant::now();
    let across = |n: i64, to: [i64; 2]| {
        let mut f = grid(7);
        f.nodes.extend([(900, [0, 0], vec![]), (901, to, vec![])]);
        let tags = texts(&[("highway", "residential")]);
        let back_and_forth = (0..=n).map(|i| 900 + i % 2).collect();
        f.ways.push((9_000, back_and_forth, tags));
        build(&f.file())
    };
    let plain = build(&grid(7).file()).unwrap().n_edges();
    let far = [130_000_000, 130_000_000]; // 2,000 km
    let says = "its streets are far longer than streets are: there is no index of so many places";
    assert_eq!(across(1, far).unwrap().n_edges(), plain + 2);
    assert_eq!(across(2_000, far).unwrap_err(), says);
    // along a parallel, where the box is as thin as the street
    let east = [1_000, 130_000_000];
    assert_eq!(across(1_000, east).unwrap().n_edges(), plain + 2_000);
    // near a pole, a street as short goes half way round the world
    let mut f = grid(7);
    let street = texts(&[("highway", "residential")]);
    for i in 0..10 {
        let ends = [[800_000_000, 0], [899_000_000, 1_790_000_000]];
        f.nodes
            .extend((0..2).map(|j| (900 + 2 * i + j, ends[j as usize], vec![])));
        f.ways
            .push((9_000 + i, vec![900 + 2 * i, 901 + 2 * i], street.clone()));
    }
    assert_eq!(build(&f.file()).unwrap_err(), says);
    soon(t);
}

/// A park-and-ride whose outline goes back and forth along a street that does
/// too, and one that crosses it at every segment of both.
#[test]
fn park_and_rides_that_cross_a_street_over_and_over_end_soon() {
    let t = Instant::now();
    let crossed = |n: i64, at: &dyn Fn(i64, i64) -> [i64; 2]| {
        let mut f = grid(7);
        for line in 0..2 {
            let id = 10_000 * (line + 1);
            f.nodes
                .extend((0..n).map(|i| (id + i, at(line, i), vec![])));
            let kind: &[(&str, &str)] = match line {
                0 => &[("highway", "residential")],
                _ => &[("amenity", "parking"), ("park_ride", "yes")],
            };
            f.ways
                .push((id, (0..n).map(|i| id + i).collect(), texts(kind)));
        }
        build(&f.file())
    };
    // the same segment many times: one line, and a connector for each end
    let along = |_, i: i64| [15_000, 15_000 + (i % 2) * 2_000];
    let few = crossed(4, &along).unwrap();
    let many = crossed(3_000, &along).unwrap();
    assert_eq!(few.n_edges(), many.n_edges());
    // overlaps that are all different, on one line
    let apart = |line, i: i64| [15_000, 15_000 + line + 7 * i * (i % 2)];
    assert!(crossed(300, &apart).is_ok());
    // millions of places
    let across = |line, i: i64| match line {
        0 => [15_000 + 20_000 * (i % 2), 15_000 + i],
        _ => [15_000 + i, 15_000 + 20_000 * (i % 2)],
    };
    assert!(crossed(300, &across).is_ok());
    let says = "its park-and-rides cross too many streets in too many places";
    assert_eq!(crossed(9_000, &across).unwrap_err(), says);
    soon(t);
}

/// Park-and-rides beside a street of very many points, and beside one across
/// a part of the world, which each of them cuts.
#[test]
fn a_long_street_is_not_cut_without_end() {
    let t = Instant::now();
    let cut = |points: i64, to: [i64; 2], n: i64| {
        let mut f = grid(7);
        // from the last junction of the grid
        let place = |i: i64| to.map(|x| 60_000 + x * i / points);
        f.nodes
            .extend((1..=points).map(|i| (100_000 + i, place(i), vec![])));
        let street = texts(&[("highway", "residential")]);
        let nodes = [49].into_iter().chain(100_001..=100_000 + points);
        f.ways.push((9_000, nodes.collect(), street));
        // (from its end on, so that each cuts what is left at its start)
        let parks = (0..n).map(|i| {
            let at = to.map(|x| 60_000 + x - x * (i + 1) / (n + 1));
            (900_000 + i, at, texts(&[("park_ride", "yes")]))
        });
        f.nodes.extend(parks);
        build(&f.file())
    };
    let says = "its park-and-rides cut very long streets too many times";
    assert!(cut(20_000, [5_000_000, 5_000_000], 50).is_ok());
    assert_eq!(cut(60_000, [5_000_000, 5_000_000], 400).unwrap_err(), says);
    assert!(cut(1, [50_000_000, 50_000_000], 1).is_ok());
    assert_eq!(cut(1, [50_000_000, 50_000_000], 50).unwrap_err(), says);
    soon(t);
}

/// A turn restriction of ways of very many nodes, which took the product of
/// their numbers, and very many of them, each of which is read in again.
#[test]
fn restrictions_of_long_ways_end_soon() {
    let t = Instant::now();
    let restricted = |n: i64, relations: i64| {
        let mut f = grid(7);
        let street = || texts(&[("highway", "residential")]);
        for id in [1, 2] {
            let first = 1_000_000 * id;
            f.ways
                .push((5_000 + id, (first..first + n).collect(), street()));
        }
        let member = |id, role: &str| (MemberKind::Way, id, role.to_string());
        f.relations.extend((0..relations).map(|id| {
            let members = vec![
                member(5_001, "from"),
                member(5_002, "via"),
                member(2_000, "to"),
            ];
            let kind = texts(&[("type", "restriction"), ("restriction", "no_u_turn")]);
            (id, members, kind)
        }));
        build(&f.file())
    };
    assert_eq!(restricted(300_000, 1).unwrap().n_restrictions(), 0);
    let says = "its turn restrictions have too many ways to be read in";
    assert_eq!(restricted(300_000, 1_000).unwrap_err(), says);
    soon(t);
}

/// A junction of thousands of streets, where each `only_` restriction is, for
/// searches from the destination on, one for each of them.
#[test]
fn restrictions_at_a_junction_of_thousands_are_an_error() {
    let t = Instant::now();
    let at_hub = |streets: i64, relations: i64| {
        let mut f = grid(7);
        let street = || texts(&[("highway", "residential")]);
        for i in 0..streets {
            let (lat, lon) = (30_000 + 10 * (i / 100), 30_500 + 10 * (i % 100));
            f.nodes.push((100_000 + i, [lat, lon], vec![]));
            f.ways.push((100_000 + i, vec![25, 100_000 + i], street()));
        }
        let member = |kind, id, role: &str| (kind, id, role.to_string());
        f.relations.extend((0..relations).map(|id| {
            let members = vec![
                member(MemberKind::Way, 100_000, "from"),
                member(MemberKind::Node, 25, "via"),
                member(MemberKind::Way, 100_001, "to"),
            ];
            let kind = texts(&[("type", "restriction"), ("restriction", "only_right_turn")]);
            (id, members, kind)
        }));
        build(&f.file())
    };
    let some = at_hub(1_000, 100).unwrap();
    assert_eq!(some.restrictions.len(), 100);
    assert!(some.reverse_restrictions.len() > 100_000);
    let says = "its turn restrictions go along too many streets";
    assert_eq!(at_hub(5_000, 1_000).unwrap_err(), says);
    soon(t);
}

/// Files with one to three bytes changed, or cut short, are read or are an
/// error, and soon: none is a panic. `PEABIRU_PBF_TRIES` says how many.
#[test]
fn a_changed_byte_is_an_error_or_a_network() {
    let tries = std::env::var("PEABIRU_PBF_TRIES").ok();
    let tries = tries.map_or(3_000, |n| n.parse().unwrap());
    let member = |kind, id, role: &str| (kind, id, role.to_string());
    let (node, way) = (MemberKind::Node, MemberKind::Way);
    let files = [false, true].map(|dense| {
        let mut f = grid(4);
        f.dense = dense;
        f.nodes[5].2 = texts(&[("barrier", "gate"), ("access", "yes")]);
        f.nodes[9].2 = texts(&[("highway", "traffic_signals")]);
        f.nodes
            .push((90, [12_000, 15_200], texts(&[("park_ride", "yes")])));
        for (i, at) in [
            [4_000, 4_000],
            [4_000, 16_000],
            [16_000, 16_000],
            [16_000, 4_000],
        ]
        .into_iter()
        .enumerate()
        {
            f.nodes.push((91 + i as i64, at, vec![]));
        }
        let lot = texts(&[("amenity", "parking"), ("park_ride", "yes")]);
        f.ways.push((3_000, vec![91, 92, 93, 94, 91], lot));
        f.ways[1].2 = texts(&[
            ("highway", "primary"),
            ("name", "Rua da Aurora"),
            ("maxspeed", "60"),
            ("surface", "asphalt"),
            ("oneway", "yes"),
        ]);
        let says = |what| texts(&[("type", "restriction"), ("restriction", what)]);
        let by_node = [
            member(way, 1_000, "from"),
            member(node, 4, "via"),
            member(way, 2_003, "to"),
        ];
        let by_way = [
            member(way, 2_000, "from"),
            member(way, 1_003, "via"),
            member(way, 2_003, "to"),
        ];
        f.relations = vec![
            (1, by_node.to_vec(), says("no_left_turn")),
            (2, by_way.to_vec(), says("only_u_turn")),
        ];
        // (as it is, so that a byte of it changes what it says)
        blob("OSMData", &f.bytes(), false)
    });
    for file in &files {
        let net = build(file).unwrap();
        assert!(net.n_edges() > 48 && net.n_restrictions() == 2, "{net:?}");
    }
    let mut rng = crate::street::link::tests::Rng(2_027);
    let (mut read, mut errors, mut longest) = (0, 0, Duration::ZERO);
    for i in 0..tries {
        let mut file = files[i % 2].clone();
        let mut changes = Vec::new();
        for _ in 0..1 + rng.next() % 3 {
            let at = (rng.next() % file.len() as u64) as usize;
            let to = match rng.next() % 4 {
                // the values that say most
                0 => [0, 1, 0x7f, 0x80, 0xff][(rng.next() % 5) as usize],
                // one bit
                1 => file[at] ^ (1 << (rng.next() % 8)),
                _ => rng.next() as u8,
            };
            changes.push((at, to));
            file[at] = to;
        }
        if i % 50 == 0 {
            file.truncate((rng.next() % file.len() as u64) as usize);
        }
        let how = BuildOptions {
            street_names: i % 3 == 0,
            road_features: i % 5 == 0,
            car_only: i % 7 == 0,
            ..BuildOptions::default()
        };
        let t = Instant::now();
        let of = || build_network_from("odd".as_ref(), PbfSource::Bytes(&file), &how).is_ok();
        let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(of));
        let ok = ok.unwrap_or_else(|_| panic!("try {i}: {changes:?}"));
        *(if ok { &mut read } else { &mut errors }) += 1;
        longest = longest.max(t.elapsed());
    }
    println!("{read} read, {errors} errors, the longest in {longest:?}");
    assert!(longest < Duration::from_secs(10), "{longest:?}");
    assert!(read > tries / 20 && errors > tries / 20, "{read} {errors}");
}
