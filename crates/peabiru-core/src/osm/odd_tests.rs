//! Files that no program writes, and those made to do harm: each ends in an
//! error that says what is wrong, or is read at a cost in proportion to what
//! it holds.

use super::pbf::*;
use super::protobuf::encode::*;
use super::written::{blob, block, grid, texts};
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

/// A tag of 1 MiB that each of some thousand elements has.
#[test]
fn texts_repeated_without_measure_are_an_error() {
    let t = Instant::now();
    let long = "x".repeat(1 << 20);
    let says = "a block repeats its texts in too many tags";
    // copied for each restriction and each park-and-ride
    let table = ["", "type", "restriction", &long, "park_ride"];
    let rules = |n| (0..n).map(|id| relation(id, &[(1, 2), (2, 3)], 0, 1));
    let parks = |n| {
        (0..n).map(|id| {
            let (mut node, mut group) = (Vec::new(), Vec::new());
            field_varint(&mut node, 1, zz(1_000 + id));
            field_bytes(&mut node, 2, &packed([4]));
            field_bytes(&mut node, 3, &packed([3]));
            field_varint(&mut node, 8, zz(5_000));
            field_varint(&mut node, 9, zz(5_000));
            field_bytes(&mut group, 1, &node);
            group
        })
    };
    let rules = |n| with_block(&block(&table, &rules(n).collect::<Vec<_>>()));
    let parks = |n| with_block(&block(&table, &parks(n).collect::<Vec<_>>()));
    assert!(build(&rules(50)).is_ok() && build(&parks(50)).is_ok());
    assert_eq!(build(&rules(100)).unwrap_err(), says);
    assert_eq!(build(&parks(100)).unwrap_err(), says);
    // looked up for each way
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
        with_block(&block(&table, &ways.collect::<Vec<_>>()))
    };
    assert!(build(&ways(20)).is_ok());
    assert_eq!(build(&ways(1_100)).unwrap_err(), says);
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
