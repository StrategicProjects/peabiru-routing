//! PBF reader tests on files built by hand with the test encoder.

use super::pbf::*;
use super::protobuf::encode::*;
use super::written::blob;

/// Strings used by the test block; index 0 is the conventional empty string.
const STRINGS: [&str; 9] = [
    "",
    "highway",
    "residential",
    "barrier",
    "gate",
    "building",
    "yes",
    "type",
    "restriction",
];

fn s(x: &str) -> u64 {
    STRINGS.iter().position(|&y| y == x).unwrap() as u64
}

fn primitive_block() -> Vec<u8> {
    let mut st = Vec::new();
    for x in STRINGS {
        field_bytes(&mut st, 1, x.as_bytes());
    }
    // Dense nodes 1, 2, 3 (node 2 tagged barrier=gate); granularity 100.
    let mut dense = Vec::new();
    field_bytes(&mut dense, 1, &packed_delta(&[1, 2, 3]));
    field_bytes(
        &mut dense,
        8,
        &packed_delta(&[-80_000_000, -80_000_100, -80_000_200]),
    );
    field_bytes(
        &mut dense,
        9,
        &packed_delta(&[-349_000_000, -349_000_100, -349_000_201]),
    );
    field_bytes(&mut dense, 10, &packed([0, s("barrier"), s("gate"), 0, 0]));
    // A plain node 9, referenced by nothing.
    let mut node = Vec::new();
    field_varint(&mut node, 1, zz(9));
    field_varint(&mut node, 8, zz(10));
    field_varint(&mut node, 9, zz(20));
    // Way 10: highway, nodes 1-2-3-4 (4 is outside the extract).
    let mut way = Vec::new();
    field_varint(&mut way, 1, 10);
    field_bytes(&mut way, 2, &packed([s("highway")]));
    field_bytes(&mut way, 3, &packed([s("residential")]));
    field_bytes(&mut way, 8, &packed_delta(&[1, 2, 3, 4]));
    // Way 11: a building, filtered out.
    let mut building = Vec::new();
    field_varint(&mut building, 1, 11);
    field_bytes(&mut building, 2, &packed([s("building")]));
    field_bytes(&mut building, 3, &packed([s("yes")]));
    field_bytes(&mut building, 8, &packed_delta(&[9, 3]));
    // Relation 20: a restriction with way 10 as "from" and node 2 as "via".
    let mut rel = Vec::new();
    field_varint(&mut rel, 1, 20);
    field_bytes(&mut rel, 2, &packed([s("type")]));
    field_bytes(&mut rel, 3, &packed([s("restriction")]));
    field_bytes(&mut rel, 8, &packed([s(""), s("")]));
    field_bytes(&mut rel, 9, &packed_delta(&[10, 2]));
    field_bytes(&mut rel, 10, &packed([1, 0]));

    let mut g1 = Vec::new();
    field_bytes(&mut g1, 2, &dense);
    let mut g2 = Vec::new();
    field_bytes(&mut g2, 1, &node);
    let mut g3 = Vec::new();
    field_bytes(&mut g3, 3, &way);
    field_bytes(&mut g3, 3, &building);
    let mut g4 = Vec::new();
    field_bytes(&mut g4, 4, &rel);

    let mut block = Vec::new();
    field_bytes(&mut block, 1, &st);
    for g in [g1, g2, g3, g4] {
        field_bytes(&mut block, 2, &g);
    }
    block
}

fn file(zlib: bool, features: &[&str]) -> Vec<u8> {
    let mut hb = Vec::new();
    for f in features {
        field_bytes(&mut hb, 4, f.as_bytes());
    }
    let mut out = blob("OSMHeader", &hb, zlib);
    out.extend(blob("OSMData", &primitive_block(), zlib));
    out
}

fn highways(t: &[(&str, &str)]) -> bool {
    tag(t, "highway").is_some()
}

fn restrictions(t: &[(&str, &str)]) -> bool {
    tag(t, "type") == Some("restriction")
}

fn barriers(t: &[(&str, &str)]) -> bool {
    tag(t, "barrier").is_some()
}

fn not_building(t: &[(&str, &str)]) -> bool {
    tag(t, "building").is_none()
}

fn opts(n_threads: usize) -> ReadOptions<'static> {
    ReadOptions {
        way_filter: &highways,
        relation_filter: Some(&restrictions),
        node_tag_filter: Some(&barriers),
        ref_count_filter: Some(&not_building),
        poi_filter: Some(&not_highway),
        n_threads,
    }
}

fn not_highway(t: &[(&str, &str)]) -> bool {
    !highways(t)
}

#[test]
fn reads_ways_relations_and_only_referenced_nodes() {
    for zlib in [false, true] {
        for threads in [1, 4] {
            let ex = read_pbf(
                &file(zlib, &["OsmSchema-V0.6", "DenseNodes"]),
                &opts(threads),
            )
            .unwrap();
            assert_eq!(ex.ways.len(), 1);
            let w = &ex.ways[0];
            assert_eq!((w.id, w.nodes.clone()), (10, vec![1, 2, 3, 4]));
            assert_eq!(w.tags.get("highway"), Some("residential"));

            // node 9 belongs only to the filtered-out building
            assert_eq!(ex.node_ids, vec![1, 2, 3, 4]);
            // 1e-7 degrees: raw nanodegrees * granularity 100 / 100
            assert_eq!(ex.lat[..3], [-80_000_000, -80_000_100, -80_000_200]);
            assert_eq!(ex.lon[..3], [-349_000_000, -349_000_100, -349_000_201]);
            // node 4 is not in the file
            assert_eq!((ex.lat[3], ex.lon[3]), (i32::MIN, i32::MIN));

            // way 10 references 1, 2, 3, 4 once each; the building is not counted
            assert_eq!(ex.ref_counts, vec![1, 1, 1, 1]);

            assert_eq!(ex.node_tags.len(), 1);
            assert_eq!(ex.node_tags[0].0, 2);
            assert_eq!(ex.node_tags[0].1.get("barrier"), Some("gate"));

            // relation 20 has way 10 and node 2, both in the file
            assert_eq!(ex.member_ways_present, vec![10]);
            assert_eq!(ex.member_nodes_present, vec![2]);

            assert_eq!(ex.relations.len(), 1);
            let r = &ex.relations[0];
            assert_eq!(
                r.members[0],
                Member {
                    kind: MemberKind::Way,
                    id: 10,
                    role: Role::Other
                }
            );
            assert_eq!(r.members[1].kind, MemberKind::Node);
            assert_eq!(r.members[1].id, 2);
        }
    }
}

/// Reader threads are capped at the cores available and the blobs, and the
/// extract is the same whatever the count asked for.
#[test]
fn reader_threads_are_capped() {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    assert_eq!(read_threads(0, 10_000), cores.min(10_000));
    assert_eq!(read_threads(5041, 10_000), cores.min(10_000));
    assert_eq!(read_threads(usize::MAX, 10_000), cores.min(10_000));
    assert_eq!(read_threads(1, 10_000), 1);
    assert_eq!(read_threads(5041, 2), cores.min(2));
    let mut f = file(true, &[]);
    f.extend(line_block("residential"));
    let one = read_pbf(&f, &opts(1)).unwrap();
    let many = read_pbf(&f, &opts(usize::MAX)).unwrap();
    assert_eq!(one.ways, many.ways);
    assert_eq!(one.node_ids, many.node_ids);
    assert_eq!(one.ref_counts, many.ref_counts);
}

#[test]
fn rejects_unsupported_required_features() {
    let err = read_pbf(&file(false, &["HistoricalInformation"]), &opts(1)).unwrap_err();
    assert!(err.to_string().contains("HistoricalInformation"));
}

#[test]
fn truncated_file_is_an_error() {
    let mut f = file(true, &["OsmSchema-V0.6"]);
    f.truncate(f.len() - 3);
    assert!(read_pbf(&f, &opts(1)).is_err());
}

#[test]
fn oversized_raw_size_is_rejected_before_allocating() {
    let mut b = Vec::new();
    field_varint(&mut b, 2, 1 << 40);
    field_bytes(
        &mut b,
        3,
        &miniz_oxide::deflate::compress_to_vec_zlib(b"x", 6),
    );
    let mut header = Vec::new();
    field_bytes(&mut header, 1, b"OSMData");
    field_varint(&mut header, 3, b.len() as u64);
    let mut f = (header.len() as u32).to_be_bytes().to_vec();
    f.extend(header);
    f.extend(b);
    let err = read_pbf(&f, &opts(1)).unwrap_err();
    assert!(err.to_string().contains("exceeds 32 MiB"), "{err}");
}

#[test]
fn raw_size_mismatch_is_an_error() {
    let payload = primitive_block();
    let mut b = Vec::new();
    field_varint(&mut b, 2, payload.len() as u64 + 1);
    field_bytes(
        &mut b,
        3,
        &miniz_oxide::deflate::compress_to_vec_zlib(&payload, 6),
    );
    let mut header = Vec::new();
    field_bytes(&mut header, 1, b"OSMData");
    field_varint(&mut header, 3, b.len() as u64);
    let mut f = (header.len() as u32).to_be_bytes().to_vec();
    f.extend(header);
    f.extend(b);
    assert!(read_pbf(&f, &opts(1)).is_err());
}

#[test]
fn blob_size_past_the_end_is_an_error() {
    for size in [u64::MAX, u64::MAX / 2, 1 << 40] {
        let mut header = Vec::new();
        field_bytes(&mut header, 1, b"OSMData");
        field_varint(&mut header, 3, size);
        let mut f = (header.len() as u32).to_be_bytes().to_vec();
        f.extend(header);
        f.extend([0; 8]);
        let err = read_pbf(&f, &opts(1)).unwrap_err().to_string();
        assert!(err.contains("runs past the end of the file"), "{err}");
    }
}

/// A block with dense node 1 at raw latitude `lat` (longitude 0) and a
/// residential way over it.
fn coordinate_block(granularity: i64, lat: i64) -> Vec<u8> {
    let mut st = Vec::new();
    for x in ["", "highway", "residential"] {
        field_bytes(&mut st, 1, x.as_bytes());
    }
    let mut dense = Vec::new();
    field_bytes(&mut dense, 1, &packed_delta(&[1]));
    field_bytes(&mut dense, 8, &packed_delta(&[lat]));
    field_bytes(&mut dense, 9, &packed_delta(&[0]));
    let mut way = Vec::new();
    field_varint(&mut way, 1, 7);
    field_bytes(&mut way, 2, &packed([1]));
    field_bytes(&mut way, 3, &packed([2]));
    field_bytes(&mut way, 8, &packed_delta(&[1, 1]));
    let (mut g1, mut g2) = (Vec::new(), Vec::new());
    field_bytes(&mut g1, 2, &dense);
    field_bytes(&mut g2, 3, &way);
    let mut block = Vec::new();
    field_bytes(&mut block, 1, &st);
    field_bytes(&mut block, 2, &g1);
    field_bytes(&mut block, 2, &g2);
    field_varint(&mut block, 17, granularity as u64);
    blob("OSMData", &block, false)
}

#[test]
fn coordinates_that_overflow_are_an_error() {
    let ok = read_pbf(&coordinate_block(100, -235_000_000), &opts(1)).unwrap();
    assert_eq!(ok.lat, [-235_000_000]);
    for pole in [-900_000_000, 900_000_000] {
        let ok = read_pbf(&coordinate_block(100, pole), &opts(1)).unwrap();
        assert_eq!(i64::from(ok.lat[0]), pole);
    }
    for (granularity, lat) in [
        (1_000_000, i64::MAX / 2), // granularity * raw overflows i64
        (100, 3_000_000_000),      // 300 degrees: beyond 1e-7-degree i32
        (100, 900_000_001),        // beyond a pole, if by a centimetre
        (100, -900_000_001),
        (100, -2_147_483_648), // what stands for a node that is absent
        (1, i64::MAX - 10),    // rounding overflows
    ] {
        let err = read_pbf(&coordinate_block(granularity, lat), &opts(1))
            .unwrap_err()
            .to_string();
        assert!(err.contains("node 1: latitude out of range"), "{err}");
    }
    for granularity in [0, -100] {
        let err = read_pbf(&coordinate_block(granularity, 1), &opts(1))
            .unwrap_err()
            .to_string();
        assert!(err.contains("granularity"), "{err}");
    }
}

/// One block with dense nodes 1..=4 on a line and way 10 over them, tagged
/// `highway=<kind>`.
fn line_block(kind: &str) -> Vec<u8> {
    let mut st = Vec::new();
    for x in ["", "highway", kind] {
        field_bytes(&mut st, 1, x.as_bytes());
    }
    let mut dense = Vec::new();
    field_bytes(&mut dense, 1, &packed_delta(&[1, 2, 3, 4]));
    field_bytes(
        &mut dense,
        8,
        &packed_delta(&[-235_000_000, -235_010_000, -235_020_000, -235_030_000]),
    );
    field_bytes(&mut dense, 9, &packed_delta(&[-466_000_000; 4]));
    let mut way = Vec::new();
    field_varint(&mut way, 1, 10);
    field_bytes(&mut way, 2, &packed([1]));
    field_bytes(&mut way, 3, &packed([2]));
    field_bytes(&mut way, 8, &packed_delta(&[1, 2, 3, 4]));
    let (mut g1, mut g2) = (Vec::new(), Vec::new());
    field_bytes(&mut g1, 2, &dense);
    field_bytes(&mut g2, 3, &way);
    let mut block = Vec::new();
    field_bytes(&mut block, 1, &st);
    field_bytes(&mut block, 2, &g1);
    field_bytes(&mut block, 2, &g2);
    blob("OSMData", &block, false)
}

/// A way present twice (extracts concatenated without deduplication) is
/// kept once, the last occurrence, as osm-lib's map by id does; every
/// occurrence still counts as a reference, so its nodes all become
/// intersections, as in R5.
#[test]
fn repeated_way_keeps_its_last_occurrence() {
    use crate::street::build::network_from_extract;
    let once = line_block("residential");
    let mut twice = once.clone();
    twice.extend(line_block("residential"));
    let a = read_pbf(&once, &opts(1)).unwrap();
    let b = read_pbf(&twice, &opts(2)).unwrap();
    assert_eq!((a.ways.len(), b.ways.len()), (1, 1));
    assert_eq!(a.ref_counts, [1, 1, 1, 1]);
    assert_eq!(b.ref_counts, [2, 2, 2, 2]);
    assert_eq!(network_from_extract(a).pair_from.len(), 1);
    assert_eq!(network_from_extract(b).pair_from.len(), 3);

    // A last occurrence that the filter rejects replaces the kept one.
    let mut f = line_block("residential");
    f.extend(line_block("proposed"));
    let not_highway = |t: &[(&str, &str)]| tag(t, "highway") == Some("residential");
    let o = ReadOptions {
        way_filter: &not_highway,
        ..opts(1)
    };
    let c = read_pbf(&f, &o).unwrap();
    assert!(c.ways.is_empty() && c.node_ids.is_empty() && c.ref_counts.is_empty());
    // ... and the other way round, the last one is kept.
    let mut f = line_block("proposed");
    f.extend(line_block("residential"));
    let d = read_pbf(&f, &o).unwrap();
    assert_eq!(d.ways.len(), 1);
    assert_eq!(d.ways[0].tags.get("highway"), Some("residential"));
}

#[test]
fn file_errors_name_the_file() {
    let dir = std::env::temp_dir().join(format!("peabiru-pbf-error-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("broken.osm.pbf");
    let mut f = file(false, &[]);
    f.truncate(f.len() - 3);
    std::fs::write(&bad, f).unwrap();
    let truncated = read_pbf_file(&bad, &opts(1)).unwrap_err().to_string();
    let absent = read_pbf_file(dir.join("absent.pbf"), &opts(1))
        .unwrap_err()
        .to_string();
    std::fs::remove_dir_all(&dir).unwrap();
    let bad = bad.display().to_string();
    assert!(
        truncated.starts_with(&format!("{bad}: malformed PBF file")),
        "{truncated}"
    );
    assert!(
        absent.contains("absent.pbf: cannot read the PBF file"),
        "{absent}"
    );
}

/// A file without a single street edge does not build an empty network:
/// R5 fails on it as well (`StreetLayer.loadFromOsm` seeks edge 0 of an
/// empty edge store).
#[test]
fn file_without_streets_is_an_error() {
    use crate::street::{build::build_network, BuildOptions};
    let dir = std::env::temp_dir().join(format!("peabiru-no-streets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases: [(&str, Vec<u8>); 4] = [
        ("empty.osm.pbf", Vec::new()),
        ("header.osm.pbf", blob("OSMHeader", &[], false)),
        ("proposed.osm.pbf", line_block("proposed")),
        ("street.osm.pbf", line_block("residential")),
    ];
    let mut results = Vec::new();
    for (name, bytes) in &cases {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        results.push((path.clone(), build_network(&path, &BuildOptions::default())));
    }
    std::fs::remove_dir_all(&dir).unwrap();
    for (path, r) in &results[..3] {
        let err = r.as_ref().unwrap_err().to_string();
        assert_eq!(
            err,
            format!(
                "{}: no street network: the file has no way that can be walked, cycled or driven",
                path.display()
            )
        );
    }
    // One street is enough, even an island R5 prunes: R5 builds it too.
    assert_eq!(results[3].1.as_ref().unwrap().pair_from.len(), 1);
}

/// What a file with ids in any order and any number of times gives, against
/// the rules worked out one element after the other; from its bytes and from
/// the file, with one thread and with several.
#[test]
fn files_in_any_order_are_read_by_the_rules() {
    use crate::street::link::tests::Rng;
    use std::collections::{BTreeMap, BTreeSet};
    type Tagged = Vec<(&'static str, &'static str)>;
    #[derive(Clone)]
    enum Element {
        Node(i64, i64, Tagged),
        Way(i64, Vec<i64>, Tagged),
        Relation(i64, Vec<(u64, i64)>, Tagged),
    }
    let tags_of: [Tagged; 6] = [
        vec![],
        vec![("highway", "residential")],
        vec![("building", "yes")],
        vec![("highway", "residential"), ("building", "yes")],
        vec![("type", "restriction"), ("highway", "barrier")],
        vec![("barrier", "gate")],
    ];
    let path = std::env::temp_dir().join(format!("peabiru-any-order-{}.pbf", std::process::id()));
    let (mut replaced, mut unsorted, mut nodes_replaced) = (0, 0, 0);
    for seed in 1..=60u64 {
        // (the first numbers of a small seed are all small)
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut below = |n: usize| (rng.unit() * n as f64) as usize;
        let mut blocks: Vec<Vec<Element>> = Vec::new();
        for _ in 0..1 + below(40) {
            let element = |_| {
                let tags = tags_of[below(6)].clone();
                // (nodes 60,000 apart, to be of several pages)
                let mut node = || 60_000 * (below(30) as i64 - 5);
                match node() % 180_000 {
                    0 => Element::Node(node(), node(), tags),
                    60_000 => {
                        let nodes = (0..node().rem_euclid(420_000) / 60_000).map(|_| node());
                        let nodes = nodes.collect();
                        Element::Way(below(25) as i64, nodes, tags)
                    }
                    _ => {
                        let members = [(0, node()), (1, below(25) as i64)];
                        Element::Relation(below(8) as i64, members.to_vec(), tags)
                    }
                }
            };
            blocks.push((0..6).map(element).collect());
        }
        let mut f = Vec::new();
        for block in &blocks {
            let strings = ["", "highway", "residential", "building", "yes", "type"];
            let strings = [&strings[..], &["restriction", "barrier", "gate"]].concat();
            let text = |x: &str| strings.iter().position(|&y| y == x).unwrap() as u64;
            let mut st = Vec::new();
            strings
                .iter()
                .for_each(|x| field_bytes(&mut st, 1, x.as_bytes()));
            let mut out = Vec::new();
            field_bytes(&mut out, 1, &st);
            for element in block {
                let mut e = Vec::new();
                let tagged = |e: &mut Vec<u8>, tags: &Tagged| {
                    field_bytes(e, 2, &packed(tags.iter().map(|t| text(t.0))));
                    field_bytes(e, 3, &packed(tags.iter().map(|t| text(t.1))));
                };
                let field = match element {
                    Element::Node(id, at, tags) => {
                        field_varint(&mut e, 1, zz(*id));
                        tagged(&mut e, tags);
                        field_varint(&mut e, 8, zz(*at));
                        field_varint(&mut e, 9, zz(*at + 1));
                        1
                    }
                    Element::Way(id, nodes, tags) => {
                        field_varint(&mut e, 1, *id as u64);
                        tagged(&mut e, tags);
                        field_bytes(&mut e, 8, &packed_delta(nodes));
                        3
                    }
                    Element::Relation(id, members, tags) => {
                        field_varint(&mut e, 1, *id as u64);
                        tagged(&mut e, tags);
                        field_bytes(&mut e, 8, &packed(members.iter().map(|_| 0)));
                        let ids: Vec<i64> = members.iter().map(|m| m.1).collect();
                        field_bytes(&mut e, 9, &packed_delta(&ids));
                        field_bytes(&mut e, 10, &packed(members.iter().map(|m| m.0)));
                        4
                    }
                };
                let mut group = Vec::new();
                field_bytes(&mut group, field, &e);
                field_bytes(&mut out, 2, &group);
            }
            f.extend(blob("OSMData", &out, true));
        }

        let (mut nodes, mut ways, mut relations) =
            <(BTreeMap<_, _>, BTreeMap<_, _>, BTreeMap<_, _>)>::default();
        let mut references: BTreeMap<i64, u32> = BTreeMap::new();
        let mut way_ids = Vec::new();
        let mut tagged: BTreeMap<i64, Tagged> = BTreeMap::new();
        for element in blocks.iter().flatten().cloned() {
            match element {
                Element::Node(id, at, tags) => {
                    nodes_replaced += usize::from(!tags.is_empty() && tagged.contains_key(&id));
                    tagged.insert(id, tags);
                    nodes.insert(id, (at as i32, at as i32 + 1));
                }
                Element::Way(id, nodes, tags) => {
                    if not_building(&tags) {
                        nodes
                            .iter()
                            .for_each(|&n| *references.entry(n).or_default() += 1);
                    }
                    way_ids.push(id);
                    ways.insert(id, (nodes, tags));
                }
                Element::Relation(id, members, tags) => {
                    relations.insert(id, (members, tags));
                }
            }
        }
        unsorted += usize::from(way_ids.windows(2).any(|w| w[0] > w[1]));
        let there: BTreeSet<i64> = ways.keys().copied().collect();
        ways.retain(|_, (nodes, tags)| highways(tags) && nodes.len() >= 2);
        relations.retain(|_, (_, tags)| restrictions(tags));
        let used: BTreeSet<i64> = ways.values().flat_map(|w| w.0.iter().copied()).collect();
        replaced += usize::from(way_ids.len() > there.len());

        std::fs::write(&path, &f).unwrap();
        for ex in [
            read_pbf(&f, &opts(1)).unwrap(),
            read_pbf(&f, &opts(4)).unwrap(),
            read_pbf_file(&path, &opts(4)).unwrap(),
        ] {
            let owned =
                |tags: &Tagged| Tags(tags.iter().map(|t| (t.0.into(), t.1.into())).collect());
            let expected = ways.iter().map(|(&id, (nodes, tags))| Way {
                id,
                tags: owned(tags),
                nodes: nodes.clone(),
            });
            assert!(ex.ways.iter().cloned().eq(expected), "seed {seed}");
            assert!(ex.node_ids.iter().eq(&used), "seed {seed}");
            for (i, id) in ex.node_ids.iter().enumerate() {
                let at = nodes.get(id).copied().unwrap_or((i32::MIN, i32::MIN));
                assert_eq!((ex.lat[i], ex.lon[i]), at, "seed {seed}");
                let count = references.get(id).copied().unwrap_or(0);
                assert_eq!(ex.ref_counts[i], count.min(2), "seed {seed}");
            }
            // of a node that is there more than once, the last tags alone
            let gates = tagged
                .iter()
                .filter(|(id, t)| barriers(t) && used.contains(id));
            let gates = gates.map(|(&id, t)| (id, owned(t)));
            assert!(ex.node_tags.iter().cloned().eq(gates), "seed {seed}");
            let alone = tagged
                .iter()
                .filter(|(_, t)| !t.is_empty() && not_highway(t));
            let alone = alone.map(|(id, _)| (*id, nodes[id].0, nodes[id].1));
            assert!(ex.pois.iter().cloned().eq(alone), "seed {seed}");
            let found = ex.relations.iter();
            let found = found.map(|r| (r.id, r.members.iter().map(|m| m.id).collect::<Vec<_>>()));
            let expected = relations.iter();
            let expected = expected.map(|(&id, r)| (id, r.0.iter().map(|m| m.1).collect()));
            assert!(found.eq(expected), "seed {seed}");
            for r in ex.relations.iter().flat_map(|r| &r.members) {
                let (found, there) = match r.kind {
                    MemberKind::Node => (&ex.member_nodes_present, nodes.contains_key(&r.id)),
                    _ => (&ex.member_ways_present, there.contains(&r.id)),
                };
                assert_eq!(found.binary_search(&r.id).is_ok(), there, "seed {seed}");
            }
        }
    }
    std::fs::remove_file(&path).unwrap();
    assert!(replaced > 20 && unsorted > 20, "{replaced} {unsorted}");
    assert!(nodes_replaced > 100, "{nodes_replaced}");
}
