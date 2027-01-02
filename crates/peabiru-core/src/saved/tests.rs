//! A saved network read back is the network that was saved, and bytes
//! that are not one are refused.

// the parameters are set as a caller outside the crate has to set them
#![allow(clippy::field_reassign_with_default)]

use super::*;
use crate::street::build::{network_from_extract, network_from_extract_with};
use crate::street::link::tests::{jittered_grid, Rng};
use crate::street::TurnRestriction;
use crate::transit::layer::{FeedCheck, TransitLayer};
use crate::{
    AccessibilityParams, Destinations, ItineraryParams, Mode, RouteParams, TransitParams,
    TripOptionsParams,
};
use std::borrow::Cow;
use std::fmt::Write as _;

mod in_place;
mod turns;

/// The corner of the tiny network's 8 by 8 grid of streets (a smaller one
/// is an island, which the build removes) and the side of its blocks.
const LAT0: f64 = -30.0;
const LON0: f64 = -51.2;
const STEP: f64 = 0.002;
/// Positions are given on a grid of 3 by 3 blocks, this many times smaller.
const SCALE: f64 = 7.0 / 3.0;

/// A network of a few streets with a turn restriction and slope factors
/// and a feed of two routes over four stops, one of them too far to be
/// linked: small enough to try every byte of its file. With
/// `frequencies`, one trip runs by frequency (itineraries are then
/// refused, so both kinds are tried).
fn tiny(frequencies: bool) -> Network {
    tiny_with(frequencies, false)
}

/// The tiny network built with or without street names, which its streets
/// have either way.
fn tiny_with(frequencies: bool, street_names: bool) -> Network {
    use crate::gtfs::zip::tests::make_zip;
    let mut ex = jittered_grid(&mut Rng(7), 8, LAT0, LON0, STEP);
    for w in &mut ex.ways {
        w.tags.0.push(("name".into(), format!("Praça {}", w.id)));
        w.tags.0.push(("ref".into(), format!("PE-{}", w.id % 3)));
    }
    let mut street = network_from_extract_with(ex, street_names);
    // no turn from the first edge onto one that leaves its end
    let to_edge = street.out_edges(street.edge_to(0))[0];
    let r = TurnRestriction {
        relation: 9,
        only: false,
        from_edge: 0,
        via_edges: vec![],
        to_edge,
    };
    street.restrictions.push(r.rule());
    street.reverse_restrictions.push(r.rule());
    street.restriction_starts = vec![[0, 0]].into();
    street.edge_flags[0] |= crate::street::flags::RESTRICTION_START;

    let stop = |name: &str, r: f64, c: f64| {
        format!(
            "{name},Stop {name},{},{}\n",
            LAT0 + r * SCALE * STEP,
            LON0 + c * SCALE * STEP
        )
    };
    let stops = format!(
        "stop_id,stop_name,stop_lat,stop_lon\n{}{}{}FAR,,-31.5,-52.5\n",
        stop("A", 0.2, 0.3),
        stop("B", 1.4, 1.6),
        stop("C", 2.7, 2.8)
    );
    let shape = format!(
        "shape_id,shape_pt_lat,shape_pt_lon,shape_pt_sequence,shape_dist_traveled\n\
         S1,{},{},1,0\nS1,{},{},2,500\nS1,{},{},3,1000\nS2,{},{},1,\nS2,{},{},2,\n",
        LAT0,
        LON0,
        LAT0 + 3.5 * STEP,
        LON0 + 3.5 * STEP,
        LAT0 + 7.0 * STEP,
        LON0 + 7.0 * STEP,
        LAT0 + 7.0 * STEP,
        LON0 + 7.0 * STEP,
        LAT0,
        LON0
    );
    let mut files: Vec<(&str, Vec<u8>)> = vec![
        (
            "agency.txt",
            b"agency_id,agency_name,agency_url,agency_timezone\nAG,Agency,http://a,America/Recife\n".to_vec(),
        ),
        ("stops.txt", stops.into_bytes()),
        (
            "routes.txt",
            b"route_id,agency_id,route_short_name,route_long_name,route_type\nR1,AG,1,One,3\nR2,AG,,Two,1\n".to_vec(),
        ),
        (
            "trips.txt",
            b"route_id,service_id,trip_id,shape_id\nR1,WK,T1,S1\nR1,WK,T2,S1\nR2,SA,T3,S2\nR2,WK,T4,\n".to_vec(),
        ),
        (
            "stop_times.txt",
            b"trip_id,arrival_time,departure_time,stop_id,stop_sequence,shape_dist_traveled\n\
T1,08:00:00,08:00:00,A,1,10\nT1,08:04:00,08:05:00,B,2,480\nT1,08:09:00,08:09:00,C,3,990\n\
T2,08:20:00,08:20:00,A,1,10\nT2,08:24:00,08:25:00,B,2,480\nT2,08:29:00,08:29:00,C,3,990\n\
T3,08:10:00,08:10:00,C,1,\nT3,08:16:00,08:16:00,B,2,\nT3,08:21:00,08:21:00,A,3,\n\
T4,08:12:00,08:12:00,C,1,\nT4,08:18:00,08:18:00,A,2,\n".to_vec(),
        ),
        (
            "calendar.txt",
            b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nWK,1,1,1,1,1,0,0,20190101,20191231\n".to_vec(),
        ),
        (
            "calendar_dates.txt",
            b"service_id,date,exception_type\nSA,20190513,1\nSA,20190512,2\nWK,20190514,2\nSA,20190520,1\n".to_vec(),
        ),
        ("shapes.txt", shape.into_bytes()),
    ];
    if frequencies {
        files.push((
            "frequencies.txt",
            b"trip_id,start_time,end_time,headway_secs,exact_times\nT4,07:00:00,10:00:00,600,0\nT4,10:00:00,11:00:00,900,1\n".to_vec(),
        ));
    }
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (*n, b.as_slice())).collect();
    let zip = make_zip(&files, true);
    let feed = Ok((std::path::PathBuf::from("dir/tiny.zip"), Cow::Owned(zip)));
    let mut layer = TransitLayer::from_feeds([feed], Default::default(), FeedCheck::None).unwrap();
    layer.link_stops(&mut street);
    assert_eq!(layer.n_linked_stops(), 3);
    assert!(layer.pattern_shape_cuts.iter().any(Option::is_some));
    assert!(layer.pattern_shape.iter().any(Option::is_none));
    assert_eq!(layer.has_frequencies, frequencies);
    street.elevation = crate::Elevation::Tobler;
    street.edge_slope = (0..street.n_edges())
        .map(|e| (e % 7) as f32 * 0.05)
        .collect();
    street.elevation_warnings = vec!["a warning about the raster".to_string()];
    let mut net = Network::new(street, layer);
    net.set_note("has_tif", "no");
    net.set_note("data_path", "/a/b");
    net.set_note("has_tif", "true");
    net
}

fn tiny_points() -> Vec<(f64, f64)> {
    [(0.1, 0.2), (1.5, 1.5), (2.9, 2.6), (0.4, 2.8), (2.2, 0.6)]
        .iter()
        .map(|&(r, c)| (LAT0 + r * SCALE * STEP, LON0 + c * SCALE * STEP))
        .collect()
}

/// What a set of calls of every kind returns on `net`, as text. `light`
/// leaves out the slower ones.
fn probe(net: &Network, pts: &[(f64, f64)], date: u32, time: i32, light: bool) -> String {
    let mut out = String::new();
    macro_rules! log {
        ($name:literal, $x:expr) => {
            writeln!(out, "{}: {:?}", $name, $x).unwrap()
        };
    }
    let mut rp = RouteParams::default();
    rp.n_threads = 1;
    for mode in [Mode::Walk, Mode::Bicycle, Mode::Car] {
        log!(
            "street",
            crate::street_travel_time_matrix(net, pts, pts, mode, &rp)
        );
    }
    let mut tp = TransitParams::default();
    tp.date = date;
    tp.departure_time = time;
    tp.time_window = 20;
    tp.percentiles = vec![25, 50, 75];
    tp.seed = Some(42);
    tp.n_threads = 1;
    log!(
        "transit",
        crate::transit_travel_time_matrix(net, pts, pts, &tp)
    );
    log!(
        "expanded",
        crate::expanded_travel_time_matrix(net, &pts[..2], pts, &tp)
    );
    let opportunities = vec![vec![1.0; pts.len()]];
    let dest = Destinations::new(pts, &opportunities);
    let ap = AccessibilityParams::default();
    log!(
        "accessibility",
        crate::transit_accessibility(net, pts, &dest, &tp, &ap)
    );
    log!("snap", crate::find_snap(net, pts, 1600.0, Mode::Walk));
    let mut ip = ItineraryParams::default();
    ip.date = date;
    ip.departure_time = time;
    ip.n_threads = 1;
    let (from, to) = (&pts[..pts.len() - 1], &pts[1..]);
    for mode in [Mode::Walk, Mode::Car] {
        ip.mode = mode;
        ip.transit_modes = Vec::new();
        log!(
            "itineraries",
            crate::detailed_itineraries(net, from, to, &ip)
        );
    }
    ip.mode = Mode::Walk;
    ip.transit_modes = tp.transit_modes.clone();
    log!(
        "itineraries",
        crate::detailed_itineraries(net, from, to, &ip)
    );
    log!("stops", crate::transit_stops(net));
    log!("routes", crate::transit_routes(net));
    log!("dates", crate::transit_service_dates(net));
    log!("warnings", net.build_warnings());
    if light {
        return out;
    }
    log!(
        "arrival",
        crate::arrival_travel_time_matrix(net, &pts[..2], pts, &tp)
    );
    ip.shortest_path = false;
    log!(
        "alternatives",
        crate::detailed_itineraries(net, from, to, &ip)
    );
    let mut op = TripOptionsParams::default();
    op.date = date;
    op.departure_time = time;
    op.itineraries = true;
    log!("options", crate::trip_options(net, from, to, &op));
    let surface = crate::street_travel_time_surface(net, &pts[..1], Mode::Walk, &rp, &[50], 11);
    let polygons = surface
        .as_ref()
        .map(|s| crate::isochrone_polygons(s, &[5.0, 15.0]));
    log!("surface", surface);
    log!("polygons", polygons);
    log!(
        "transit surface",
        crate::transit_travel_time_surface(net, &pts[..1], &tp, 10)
    );
    let edges = crate::street_edges(net);
    log!("lines", {
        let centroids: Vec<(f64, f64)> =
            (0..edges.len()).filter_map(|i| edges.centroid(i)).collect();
        crate::street_travel_time_matrix(net, &pts[..1], &centroids, Mode::Bicycle, &rp)
    });
    log!("edges", edges);
    log!("vertices", crate::street_vertices(net));
    out
}

/// Every table of the two networks, compared.
fn same(a: &Network, b: &Network) {
    street::same(a.street(), b.street()).unwrap();
    transit::same(a.layer(), b.layer()).unwrap();
    match (a.transit_pair(), b.transit_pair()) {
        (None, None) => {}
        (Some((_, x)), Some((_, y))) => {
            assert!(x.transfers == y.transfers, "transfers");
            assert!(x.trees == y.trees, "trees");
        }
        _ => panic!("walking tables in one network only"),
    }
    assert_eq!(a.notes(), b.notes());
    assert_eq!(a.scenario(), b.scenario());
}

/// Save and read back, checking the bytes on the way.
fn round_trip(net: &Network) -> Network {
    let bytes = net.to_bytes();
    assert_eq!(bytes, net.to_bytes(), "saving twice");
    let back = Network::from_bytes(&bytes).unwrap();
    assert_eq!(back.to_bytes(), bytes, "saving what was read");
    same(net, &back);
    back
}

#[test]
fn a_tiny_network_comes_back_whole() {
    for frequencies in [false, true] {
        let net = tiny(frequencies);
        let back = round_trip(&net);
        let pts = tiny_points();
        let expected = probe(&net, &pts, 20190513, 8 * 3600 - 300, false);
        assert_eq!(
            probe(&back, &pts, 20190513, 8 * 3600 - 300, false),
            expected
        );
        // the probe finds trips and itineraries, not only errors
        assert!(expected.contains("Some("), "{expected}");
        if !frequencies {
            assert!(
                expected.contains("\"T1\"") || expected.contains("R1"),
                "{expected}"
            );
        }
        assert_eq!(back.note("has_tif"), Some("true"));
        assert_eq!(back.note("data_path"), Some("/a/b"));
        assert_eq!(back.note("data"), None);
        // routing left hierarchies and grid links in `net`: not saved
        assert_eq!(net.to_bytes(), back.to_bytes());
    }
}

#[test]
fn a_file_comes_back_whole() {
    let net = tiny(false);
    let dir = std::env::temp_dir().join(format!("peabiru-saved-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiny.network");
    net.save(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes, net.to_bytes());
    same(&net, &Network::load(&path).unwrap());

    // errors name the file
    let name = path.display().to_string();
    std::fs::write(&path, &bytes[..bytes.len() - 8]).unwrap();
    let e = Network::load(&path).unwrap_err().to_string();
    assert!(e.starts_with(&name) && e.contains("incomplete"), "{e}");
    let mut longer = bytes.clone();
    longer.extend_from_slice(&[0; 8]);
    std::fs::write(&path, &longer).unwrap();
    let e = Network::load(&path).unwrap_err().to_string();
    assert!(e.starts_with(&name) && e.contains("incomplete"), "{e}");
    let mut flipped = bytes.clone();
    flipped[bytes.len() / 2] ^= 1;
    std::fs::write(&path, &flipped).unwrap();
    assert!(Network::load(&path).is_err());
    std::fs::write(&path, b"not a network").unwrap();
    let e = Network::load(&path).unwrap_err().to_string();
    assert!(e.contains("not a saved peabiru network"), "{e}");
    let e = Network::load(dir.join("absent")).unwrap_err().to_string();
    assert!(e.contains("absent"), "{e}");
    let e = net.save(dir.join("no/such/dir")).unwrap_err().to_string();
    assert!(e.contains("no/such/dir"), "{e}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn streets_alone_come_back_whole() {
    let street = network_from_extract(jittered_grid(&mut Rng(3), 7, LAT0, LON0, STEP));
    let net = Network::new(street, TransitLayer::default());
    let back = round_trip(&net);
    assert!(back.transit().is_none());
    let pts = tiny_points();
    assert_eq!(
        probe(&back, &pts, 20190513, 28800, false),
        probe(&net, &pts, 20190513, 28800, false)
    );
    // and a network of nothing at all
    let empty = Network::new(Default::default(), TransitLayer::default());
    round_trip(&empty);
}

/// The bytes with their checksum set right again after a change.
fn resealed(mut bytes: Vec<u8>) -> Vec<u8> {
    let mut sum = checksum_of(u32::from(bytes[8]));
    sum.update(&bytes[HEADER..]);
    sum.update(&bytes[..56]);
    bytes[56..HEADER].copy_from_slice(&sum.value().to_le_bytes());
    bytes
}

#[test]
fn another_format_version_is_refused_by_name() {
    let mut bytes = tiny(false).to_bytes();
    bytes[8] = 5;
    bytes[16..21].copy_from_slice(b"9.8.7");
    let e = Network::from_bytes(&resealed(bytes))
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("format 5 by peabiru 9.8.7")
            && e.contains(&format!(
                "this peabiru ({}) reads formats 1 to 4 only",
                crate::VERSION
            ))
            && e.contains("build the network again"),
        "{e}"
    );
    assert!(Network::from_bytes(&[]).is_err());
    assert!(Network::from_bytes(&MAGIC).is_err());
}

/// The sections of a file: the tag of each and where its body is.
fn sections(bytes: &[u8]) -> Vec<(String, std::ops::Range<usize>)> {
    let mut found = Vec::new();
    let mut at = HEADER;
    while at < bytes.len() {
        let len = u64::from_le_bytes(bytes[at + 8..at + 16].try_into().unwrap()) as usize;
        let tag = String::from_utf8(bytes[at..at + 4].to_vec()).unwrap();
        at += SECTION_HEADER;
        found.push((tag, at..at + len));
        at += len;
    }
    found
}

/// A file with the length of its sections and its checksum set right.
fn sealed(mut bytes: Vec<u8>) -> Vec<u8> {
    let payload = (bytes.len() - HEADER) as u64;
    bytes[48..56].copy_from_slice(&payload.to_le_bytes());
    resealed(bytes)
}

/// What both ways of reading say of a file that is refused.
fn refused(bytes: &[u8]) -> String {
    let said = |r: Result<Network, Bad>| r.map(|_| ()).expect_err("refused");
    let whole = said(from_bytes(bytes));
    assert_eq!(said(from_reader(bytes, 0).unwrap()), whole);
    whole
}

/// Without street names the file is of format 1, of the sections it always
/// had; with them it is of format 2, the same but for one more section.
#[test]
fn names_are_one_more_section_of_another_format() {
    const FIRST: [&str; 12] = [
        "STRT", "SIDX", "RULE", "FEED", "STOP", "SERV", "PATT", "SHAP", "XFER", "TREE", "NOTE",
        "SCEN",
    ];
    for frequencies in [false, true] {
        let plain = tiny(frequencies).to_bytes();
        assert_eq!(plain[8..16], [1, 0, 0, 0, 0, 0, 0, 0]);
        let of_plain = sections(&plain);
        assert!(of_plain.iter().map(|s| s.0.as_str()).eq(FIRST));

        let named = tiny_with(frequencies, true).to_bytes();
        assert_eq!(named[8..16], [2, 0, 0, 0, 0, 0, 0, 0]);
        let of_named = sections(&named);
        assert_eq!(of_named.len(), 13);
        assert_eq!(of_named[12].0, "NAME");
        assert_eq!(named[HEADER..plain.len()], plain[HEADER..]);
        assert_eq!(named[16..48], plain[16..48]);
    }
}

#[test]
fn a_network_with_names_comes_back_whole() {
    let net = tiny_with(false, true);
    let back = round_trip(&net);
    assert!(net.has_street_names() && back.has_street_names());
    let ids: Vec<u32> = (0..net.street().n_edges() as u32).collect();
    let names = crate::street_edge_attributes(&net, &ids).unwrap();
    assert_eq!(crate::street_edge_attributes(&back, &ids).unwrap(), names);
    assert!(names.name.iter().any(|n| n.as_deref() == Some("Praça 3")));
    assert!(names.name.iter().any(Option::is_none), "connectors");
    // the results are those of the network without names
    let plain = tiny(false);
    let (pts, time) = (tiny_points(), 8 * 3600 - 300);
    let expected = probe(&plain, &pts, 20190513, time, false);
    assert_eq!(probe(&net, &pts, 20190513, time, false), expected);
    assert_eq!(probe(&back, &pts, 20190513, time, false), expected);
    // which reads back without any
    let plain = round_trip(&plain);
    assert!(!plain.has_street_names());
    let t = crate::street_edge_attributes(&plain, &ids).unwrap();
    assert_eq!((&t.osm_id, &t.class), (&names.osm_id, &names.class));
    assert_eq!(t.length_m, names.length_m);
    assert!(t.name.iter().chain(&t.highway).all(Option::is_none));

    // the same through a file, and with no street at all
    let path = std::env::temp_dir().join(format!("peabiru-names-{}", std::process::id()));
    net.save(&path).unwrap();
    same(&net, &Network::load(&path).unwrap());
    std::fs::remove_file(&path).unwrap();
    let mut empty = crate::StreetNetwork::default();
    empty.names = Some(crate::street::names::NamesBuilder::default().finish());
    round_trip(&Network::new(empty, TransitLayer::default()));
}

/// The sections of a file must be those of its version.
#[test]
fn sections_and_format_must_go_together() {
    let plain = tiny(false).to_bytes();
    let named = tiny_with(false, true).to_bytes();
    let as_format = |bytes: &[u8], format: u8| {
        let mut b = bytes.to_vec();
        b[8] = format;
        sealed(b)
    };
    // names announced and absent, there and not announced
    assert!(refused(&as_format(&plain, 2)).contains("incomplete"));
    assert!(refused(&as_format(&named, 1)).contains("incomplete"));
    // a last section that is not the names, and one after them
    let at = sections(&named)[12].1.start - SECTION_HEADER;
    let mut other = named.clone();
    other[at..at + 4].copy_from_slice(b"SCEN");
    assert!(refused(&sealed(other)).contains("not the one expected"));
    let mut twice = named.clone();
    twice.extend_from_slice(&named[at..]);
    assert!(refused(&sealed(twice)).contains("incomplete"));
    // no other version
    for format in [0, 5] {
        let e = refused(&as_format(&plain, format));
        assert!(e.contains(&format!("saved in format {format} by")), "{e}");
    }
    let mut high = plain.clone();
    high[12] = 1;
    assert!(refused(&sealed(high)).contains("damaged"));
}

#[test]
fn damaged_names_are_refused() {
    let bytes = tiny_with(false, true).to_bytes();
    let (_, body) = sections(&bytes)[12].clone();
    let word = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) as usize;
    // the tables of the section: the records of the pairs, the texts of
    // the records, the offsets of the texts, the texts
    let mut tables = Vec::new();
    let mut at = body.start;
    for size in [4, 4, 8, 1] {
        tables.push((at + 8, word(at)));
        at += 8 + (size * word(at)).next_multiple_of(8);
    }
    assert_eq!(at, body.end);
    let [pairs, fields, offsets, texts] = tables[..] else {
        unreachable!()
    };
    let n_records = fields.1 / 8;
    assert_eq!(n_records, 16);
    let changed = |at: usize, new: &[u8]| {
        let mut b = bytes.clone();
        b[at..at + new.len()].copy_from_slice(new);
        refused(&sealed(b))
    };
    // a number past the end of its table (the last one is good)
    let e = changed(pairs.0, &(n_records as u32).to_le_bytes());
    assert!(e.contains("street names: index 16 of 16"), "{e}");
    let n_texts = offsets.1 - 1;
    let e = changed(fields.0, &(n_texts as u32).to_le_bytes());
    let expected = format!("street names: index {n_texts} of {n_texts}");
    assert!(e.contains(&expected), "{e}");
    // text that is not UTF-8, or cut inside a character
    let e = changed(texts.0, &[0xff]);
    assert!(e.contains("not UTF-8"), "{e}");
    let cedilla = (texts.0..body.end).find(|&i| bytes[i] == 0xc3).unwrap() - texts.0;
    let e = changed(offsets.0 + 8, &(cedilla as u64 + 1).to_le_bytes());
    assert!(e.contains("cut inside a character"), "{e}");
    // counts that are not those of the tables
    let e = changed(pairs.0 - 8, &(pairs.1 as u64 - 2).to_le_bytes());
    let expected = format!("street names: {} values for {}", pairs.1 - 2, pairs.1);
    assert!(e.contains(&expected), "{e}");
    let e = changed(fields.0 - 8, &(fields.1 as u64 - 2).to_le_bytes());
    assert!(e.contains("in records of 8"), "{e}");
    for at in [pairs.0 - 8, fields.0 - 8, offsets.0 - 8, texts.0 - 8] {
        changed(at, &u64::MAX.to_le_bytes());
        changed(at, &(1u64 << 40).to_le_bytes());
    }
    // the section cut at every word, its length set to what is left
    for end in (body.start..body.end).step_by(8) {
        let mut b = bytes[..end].to_vec();
        let len = (end - body.start) as u64;
        b[body.start - 8..body.start].copy_from_slice(&len.to_le_bytes());
        refused(&sealed(b));
    }
    // and going on after its tables
    let mut longer = bytes.clone();
    longer.extend_from_slice(&[0; 8]);
    let len = (body.len() + 8) as u64;
    longer[body.start - 8..body.start].copy_from_slice(&len.to_le_bytes());
    assert!(refused(&sealed(longer)).contains("longer than its tables"));
    // any other change of a byte is refused, or gives names that can be
    // read and saved
    let mut read = 0;
    for at in body.clone() {
        for bit in [0x01, 0x80] {
            let mut b = bytes.clone();
            b[at] ^= bit;
            if let Ok(net) = from_bytes(&resealed(b.clone())) {
                let ids: Vec<u32> = (0..net.street().n_edges() as u32).collect();
                crate::street_edge_attributes(&net, &ids).unwrap();
                assert_eq!(net.to_bytes(), resealed(b));
                read += 1;
            }
        }
    }
    assert!(read > 100, "{read}");
}

/// The tiny network with the hierarchy of its car trips.
fn tiny_with_hierarchy(street_names: bool) -> Network {
    let mut net = tiny_with(false, street_names);
    net.make_car_hierarchy(1, &crate::CancelToken::new(), |_, _| ());
    assert!(net.has_car_hierarchy());
    net
}

/// The car hierarchy is the last three sections of a file of format 3, which has
/// names or not; the others are those of the network without it.
#[test]
fn a_car_hierarchy_is_three_more_sections_of_another_format() {
    for names in [false, true] {
        let without = tiny_with(false, names).to_bytes();
        let net = tiny_with_hierarchy(names);
        let bytes = net.to_bytes();
        assert_eq!(bytes[8..16], [3, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(bytes[HEADER..without.len()], without[HEADER..]);
        let (tags, before) = (sections(&bytes), sections(&without));
        let more: Vec<&str> = tags[before.len()..].iter().map(|t| t.0.as_str()).collect();
        assert_eq!(more, ["CARH", "CARU", "CARD"]);
        let back = round_trip(&net);
        assert!(back.has_car_hierarchy() && back.has_street_names() == names);

        // a section too many or too few, and in another format
        for i in before.len()..tags.len() {
            let start = tags[i].1.start - SECTION_HEADER;
            assert!(refused(&sealed(bytes[..start].to_vec())).contains("incomplete"));
            let mut twice = bytes.clone();
            twice.extend_from_slice(&bytes[start..]);
            assert!(refused(&sealed(twice)).contains("incomplete"));
            let mut without = bytes[..start].to_vec();
            without.extend_from_slice(&bytes[tags[i].1.end..]);
            refused(&sealed(without));
        }
        for format in [1, 2] {
            let mut other = bytes.clone();
            other[8] = format;
            refused(&sealed(other));
        }
        let mut other = without.clone();
        other[8] = 3;
        assert!(refused(&sealed(other)).contains("incomplete"));
    }
}

/// A grid with turn restrictions by nodes and by ways, with its car
/// hierarchy, and points on it.
fn restricted_with_hierarchy() -> (Network, Vec<(f64, f64)>) {
    let street = crate::street::p2p::tests::restricted_grid(3);
    let mut net = Network::new(street, TransitLayer::default());
    let made = net
        .make_car_hierarchy(1, &crate::CancelToken::new(), |_, _| ())
        .unwrap();
    assert!(made.extra_nodes > 0 && made.shortcuts > 50);
    let mut rng = Rng(5);
    let pts = (0..7)
        .map(|_| (0.006 * rng.unit(), 0.006 * rng.unit()))
        .collect();
    (net, pts)
}

/// The three sections of the car hierarchy.
fn hierarchy_sections(bytes: &[u8]) -> Vec<std::ops::Range<usize>> {
    let all = sections(bytes);
    all[all.len() - 3..].iter().map(|s| s.1.clone()).collect()
}

/// Their tables: where the values of each start, and how many there are.
fn hierarchy_tables(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut tables = Vec::new();
    let sizes: [&[usize]; 3] = [&[4, 4, 4, 4, 4, 8], &[4, 8, 4], &[4, 8, 4]];
    for (body, sizes) in hierarchy_sections(bytes).into_iter().zip(sizes) {
        let mut at = body.start;
        for size in sizes {
            let n = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) as usize;
            tables.push((at + 8, n));
            at += 8 + (size * n).next_multiple_of(8);
        }
        assert_eq!(at, body.end);
    }
    tables
}

/// Each way of a section of the car hierarchy to be wrong is an error that
/// says which.
#[test]
fn a_wrong_car_hierarchy_is_refused() {
    let (net, _) = restricted_with_hierarchy();
    let bytes = net.to_bytes();
    let tables = hierarchy_tables(&bytes);
    let [plain, edge, extra_edge, extra_node, extra_end, progress, up_off, up_arcs, up_mid, down_off, down_arcs, down_mid] =
        tables[..]
    else {
        unreachable!()
    };
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let changed = |changes: &[(usize, u32)]| {
        let mut b = bytes.clone();
        for &(at, new) in changes {
            assert_ne!(word(at), new, "nothing changed");
            b[at..at + 4].copy_from_slice(&new.to_le_bytes());
        }
        refused(&sealed(b))
    };
    let says = |changes: &[(usize, u32)], what: &str| {
        let e = changed(changes);
        assert!(e.contains(what), "{e}, and not {what}");
    };
    let n = edge.1 as u32;
    let n_edges = net.street().n_edges() as u32;

    // the nodes
    says(&[(edge.0, n_edges)], "car hierarchy nodes: index");
    let car = (0..plain.1).find(|&e| word(plain.0 + 4 * e) != u32::MAX);
    let car = plain.0 + 4 * car.unwrap();
    says(&[(car, n)], "not that of its node");
    says(&[(car, (word(car) + 1) % n)], "not that of its node");
    says(&[(car, u32::MAX)], "without one that a car may");
    says(&[(extra_node.0, n)], "car hierarchy restrictions: index");
    says(&[(extra_node.0, word(car))], "not that of one edge");
    says(&[(extra_edge.0, n_edges)], "car hierarchy restrictions");
    says(&[(extra_end.0, u32::MAX)], "out of order");
    says(&[(progress.0, u32::MAX)], "a place that is not in one");
    says(&[(progress.0 + 4, 0)], "a place that is not in one");
    says(&[(progress.0 + 4, 9)], "a place that is not in one");

    for (off, arcs, mid) in [(up_off, up_arcs, up_mid), (down_off, down_arcs, down_mid)] {
        assert_eq!((off.1, arcs.1), (edge.1 + 1, mid.1));
        says(&[(off.0, 1)], "offsets out of order");
        says(&[(off.0 + 4, u32::MAX)], "offsets out of order");
        says(
            &[(off.0 + 4 * off.1 - 4, arcs.1 as u32 + 1)],
            "offsets out of order",
        );
        says(
            &[(off.0 + 4 * off.1 - 4, arcs.1 as u32 - 1)],
            "offsets out of order",
        );
        // the shortcuts, by the node they are of
        let of = |i: usize| {
            (0..n)
                .rfind(|&x| word(off.0 + 4 * x as usize) as usize <= i)
                .unwrap()
        };
        let shortcuts: Vec<usize> = (0..mid.1)
            .filter(|&i| word(mid.0 + 4 * i) != u32::MAX)
            .collect();
        assert!(shortcuts.len() > 20);
        let no_contraction = "an arc that no contraction leaves";
        let not_its_arcs = "a shortcut that is not two arcs of its middle node";
        for &i in &shortcuts {
            let (x, m) = (of(i), word(mid.0 + 4 * i));
            let (to, secs, by) = (arcs.0 + 8 * i, arcs.0 + 8 * i + 4, mid.0 + 4 * i);
            // round by its own node, by one after it, by none there is
            says(&[(by, x)], no_contraction);
            says(&[(by, x + 1)], no_contraction);
            says(&[(by, n + 7)], no_contraction);
            // to its own node, to one before it, to none there is
            says(&[(to, x)], no_contraction);
            says(&[(to, m)], no_contraction);
            says(&[(to, n)], no_contraction);
            // seconds that are not those of the halves
            says(&[(secs, word(secs) + 1)], not_its_arcs);
            says(&[(secs, word(secs) - 1)], not_its_arcs);
            says(&[(secs, u32::MAX)], not_its_arcs);
            says(&[(secs, 0)], no_contraction);
            // round by a node that has no such arcs
            if let Some(other) = (0..x).find(|&o| {
                let (from, end) = (
                    word(up_off.0 + 4 * o as usize),
                    word(up_off.0 + 4 * o as usize + 4),
                );
                from == end
            }) {
                says(&[(by, other)], not_its_arcs);
            }
        }
        // two shortcuts, each a half of the other: whichever is of the
        // node that went first is round by a later one
        let half = |m: u32, y: u32| {
            let range = word(up_off.0 + 4 * m as usize)..word(up_off.0 + 4 * m as usize + 4);
            range
                .map(|k| k as usize)
                .find(|&k| word(up_arcs.0 + 8 * k) == y)
        };
        let mut cycles = 0;
        for &i in &shortcuts {
            let (x, y, m) = (of(i), word(arcs.0 + 8 * i), word(mid.0 + 4 * i));
            let end = if off.0 == up_off.0 { y } else { x };
            let k = half(m, end).expect("the second half");
            says(&[(up_mid.0 + 4 * k, x)], no_contraction);
            cycles += 1;
        }
        assert!(cycles > 20);
        // seconds of two halves that are more than fit
        let i = shortcuts[0];
        let (x, y, m) = (of(i), word(arcs.0 + 8 * i), word(mid.0 + 4 * i));
        let k = half(m, if off.0 == up_off.0 { y } else { x }).unwrap();
        says(&[(up_arcs.0 + 8 * k + 4, u32::MAX)], not_its_arcs);
    }

    // tables of other lengths, those that go together and all of them
    for &(at, len) in &tables {
        for other in [
            len as u64 + 1,
            len as u64 + 2,
            (len as u64).wrapping_sub(1),
            0,
            1 << 40,
            u64::MAX,
        ] {
            if other == len as u64 {
                continue;
            }
            let mut b = bytes.clone();
            b[at - 8..at].copy_from_slice(&other.to_le_bytes());
            refused(&sealed(b));
        }
    }
    // each section cut at every word, and longer than its tables
    for body in hierarchy_sections(&bytes) {
        let with = |end: usize, more: &[u8]| {
            let mut b = bytes[..end].to_vec();
            b.extend_from_slice(more);
            let len = (b.len() - body.start) as u64;
            b[body.start - 8..body.start].copy_from_slice(&len.to_le_bytes());
            b.extend_from_slice(&bytes[body.end..]);
            refused(&sealed(b))
        };
        for end in (body.start..body.end).step_by(8) {
            with(end, &[]);
        }
        assert!(with(body.end, &[0; 8]).contains("longer than its tables"));
    }
}

/// With other bytes for a hierarchy, a file is refused, or read as a
/// network on which every car trip ends, without a panic and in one that a
/// car may make. One byte in 5 of the section is tried, three values each
/// (`PEABIRU_SAVED_STRIDE=1` tries every one), and numbers put anywhere.
#[test]
fn a_damaged_car_hierarchy_is_refused_or_harmless() {
    let (net, pts) = restricted_with_hierarchy();
    let bytes = net.to_bytes();
    // (the headers of the sections between, too)
    let body = hierarchy_sections(&bytes)[0].start..bytes.len();
    let p = crate::ItineraryParams {
        mode: crate::Mode::Car,
        n_threads: 1,
        ..crate::ItineraryParams::default()
    };
    let (o, d): (Vec<_>, Vec<_>) = pts
        .iter()
        .flat_map(|&a| pts.iter().map(move |&b| (a, b)))
        .unzip();
    let seconds = |net: &Network| -> Vec<Option<i32>> {
        let trips = crate::detailed_itineraries(net, &o, &d, &p).unwrap();
        let first = |t: &Vec<crate::Itinerary>| t.first().map(|t| t.total_duration_s);
        trips.iter().map(first).collect()
    };
    let right = seconds(&net);
    assert!(right.iter().flatten().count() > 20);
    let (mut refusals, mut read) = (0, 0);
    let mut look = |b: Vec<u8>| {
        let Ok(net) = from_bytes(&sealed(b)) else {
            refusals += 1;
            return;
        };
        read += 1;
        // an arc of other seconds or to another edge, or a restriction
        // with another place in it: no trip is faster than there is
        for (got, right) in seconds(&net).iter().zip(&right) {
            assert!(got.is_none() || (right.is_some() && got >= right));
        }
    };
    let stride = std::env::var("PEABIRU_SAVED_STRIDE")
        .ok()
        .map_or(5, |s| s.parse().expect("a number"));
    for at in body.clone().step_by(stride) {
        for bit in [0x01, 0x04, 0x80] {
            let mut b = bytes.clone();
            b[at] ^= bit;
            look(b);
        }
    }
    let mut rng = Rng(8);
    for _ in 0..3_000 {
        let mut b = bytes.clone();
        for _ in 0..1 + rng.next() % 3 {
            let at = body.start + (rng.next() as usize % body.len()) / 4 * 4;
            let small = (rng.next() % 200) as u32;
            b[at..at + 4].copy_from_slice(&small.to_le_bytes());
        }
        look(b);
    }
    eprintln!("{refusals} refused, {read} read");
    assert!(refusals > 1_000 && read > 50);
}

#[test]
fn every_flipped_byte_and_every_cut_is_refused() {
    let bytes = tiny(true).to_bytes();
    assert!(bytes.len() < 100_000, "{} bytes", bytes.len());
    let mut copy = bytes.clone();
    for at in 0..bytes.len() {
        for bit in [0x01, 0x80] {
            copy[at] ^= bit;
            assert!(Network::from_bytes(&copy).is_err(), "byte {at} flipped");
            copy[at] ^= bit;
        }
        assert!(Network::from_bytes(&bytes[..at]).is_err(), "cut at {at}");
    }
    // the same from a stream, with the same words
    let said = |r: Result<Network, Bad>| r.map(|_| ()).expect_err("refused");
    for at in (0..bytes.len()).step_by(7) {
        copy[at] ^= 0x10;
        let whole = said(from_bytes(&copy));
        assert_eq!(said(from_reader(&copy[..], 0).unwrap()), whole, "byte {at}");
        copy[at] ^= 0x10;
        let whole = said(from_bytes(&bytes[..at]));
        assert_eq!(
            said(from_reader(&bytes[..at], 0).unwrap()),
            whole,
            "cut {at}"
        );
    }
    // and a file of the right checksum that makes no sense
    for at in (HEADER..bytes.len()).step_by(41) {
        copy[at] ^= 0x80;
        let made_up = resealed(copy.clone());
        copy[at] ^= 0x80;
        let whole = from_bytes(&made_up).map(|n| n.to_bytes());
        let stream = from_reader(&made_up[..], 0).unwrap().map(|n| n.to_bytes());
        assert_eq!(stream, whole, "byte {at}");
    }
    assert!(matches!(from_reader(&bytes[..], 0), Ok(Ok(_))));
}

/// The file with another body for the section `tag`.
fn with_body(bytes: &[u8], tag: &str, body: &[u8]) -> Vec<u8> {
    let all = sections(bytes);
    let at = all.into_iter().find(|s| s.0 == tag).unwrap().1;
    let mut b = bytes[..at.start].to_vec();
    b[at.start - 8..at.start].copy_from_slice(&(body.len() as u64).to_le_bytes());
    b.extend_from_slice(body);
    b.extend_from_slice(&bytes[at.end..]);
    sealed(b)
}

/// A table of offsets may say that there are as many things as a number can
/// count, of which another table has the offsets, one more than that: an
/// error, in every format and by every reader, whether the checksum is right
/// or, from a stream, not known yet to be wrong.
#[test]
fn lists_of_more_things_than_can_be_counted_are_refused() {
    // one feed, with so many tables
    let mut feeds = Sink::default();
    feeds.strings(1, ["f"].into_iter());
    feeds.strings(1, ["p"].into_iter());
    feeds.bools(1, [false].into_iter());
    feeds.offsets(1, [usize::MAX].into_iter());
    feeds.vec::<u64>(&[]);
    // one route, of one pattern, with so many trips
    let mut trips = Sink::default();
    let text = || [Some("a")].into_iter();
    trips.opt_strings(1, text());
    trips.opt_strings(1, text());
    trips.strings(1, ["a"].into_iter());
    trips.opt_strings(1, text());
    trips.opt_strings(1, text());
    trips.vec(&[3i32]);
    trips.strings(1, ["r"].into_iter());
    trips.vec(&[3i32]);
    trips.vec(&[0u32]);
    trips.offsets(1, [0].into_iter());
    trips.vec::<u32>(&[]);
    trips.vec::<u8>(&[]);
    trips.vec::<u8>(&[]);
    trips.offsets(1, [0].into_iter());
    trips.vec::<u32>(&[]);
    trips.vec(&[0u8]);
    trips.vec(&[0u8]);
    trips.bool(false);
    trips.bool(false);
    trips.offsets(1, [usize::MAX].into_iter());
    trips.vec::<u64>(&[]);
    let made_up = [
        ("FEED", feeds.into_bytes(), "feed tables"),
        ("PATT", trips.into_bytes(), "trips"),
    ];
    let hierarchy = tiny_with_hierarchy(true);
    let files = [
        tiny(false).to_bytes(),
        tiny_with(false, true).to_bytes(),
        hierarchy.to_bytes(),
        hierarchy.to_mappable_bytes(),
    ];
    for (file, format) in files.iter().zip(1..) {
        assert_eq!(file[8], format);
        for (tag, body, what) in &made_up {
            let mut b = with_body(file, tag, body);
            let e = refused(&b);
            let says = format!("{what}: offsets of 0 lists for {}", usize::MAX);
            assert!(e.contains(&says), "{e}");
            let open = Network::open_bytes(b.clone()).map(|_| ());
            assert_eq!(open.unwrap_err().to_string(), e);
            b[60] ^= 1;
            assert!(refused(&b).contains("checksum"));
        }
    }
}

/// Two or three words near each other changed at once in any section, for
/// numbers that are wrong together where one alone is seen: a file is refused
/// or read, and read whole saved again, without a panic.
/// (`PEABIRU_SAVED_TRIES=200000` tries as many.)
#[test]
fn words_changed_together_are_refused_or_read() {
    let tries = std::env::var("PEABIRU_SAVED_TRIES").ok();
    let tries: usize = tries.map_or(24_000, |n| n.parse().expect("a number"));
    let mut rng = Rng(99);
    let (mut read, mut refusals, mut panics) = (0, 0, Vec::new());
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let files = [
        tiny(true).to_bytes(),
        tiny_with_hierarchy(true).to_bytes(),
        tiny_with_hierarchy(true).to_mappable_bytes(),
    ];
    for bytes in &files {
        let all = sections(bytes);
        for _ in 0..tries / files.len() {
            let s = &all[rng.next() as usize % all.len()].1;
            let words = s.len() / 8;
            let first = rng.next() as usize % words;
            let mut b = bytes.clone();
            let mut changes = Vec::new();
            // in one try of three, the largest number and no values after it
            let extremes = rng.next() % 3 == 0;
            for k in 0..2 + rng.next() as usize % 2 {
                let near = match extremes {
                    true => first + k,
                    false => first + (rng.next() as usize % 12) * k.min(1),
                };
                let at = s.start + 8 * (near % words);
                let other = s.start + 8 * (rng.next() as usize % words);
                let new = match rng.next() % 7 {
                    _ if extremes => [u64::MAX, 0, 0][k],
                    0 | 1 => u64::MAX,
                    2 | 3 => 0,
                    4 => 1 << 63,
                    5 => rng.next() % 4,
                    _ => u64::from_le_bytes(bytes[other..other + 8].try_into().unwrap()),
                };
                b[at..at + 8].copy_from_slice(&new.to_le_bytes());
                changes.push((at, new));
            }
            let b = resealed(b);
            let done = std::panic::catch_unwind(|| {
                // (what is left to `verify` is not looked at here)
                let _ = Network::open_bytes(b.clone());
                from_bytes(&b).map(|net| net.to_bytes().len())
            });
            match done {
                Ok(Ok(_)) => read += 1,
                Ok(Err(_)) => refusals += 1,
                Err(_) => panics.push((bytes[8], changes)),
            }
        }
    }
    std::panic::set_hook(hook);
    assert!(panics.is_empty(), "{} panics: {panics:?}", panics.len());
    assert!(
        read > tries / 20 && refusals > tries / 20,
        "{read}, {refusals}"
    );
}

/// Files made up on purpose, with a checksum that matches: each either is
/// refused or gives a network on which every call returns (a result or an
/// error) without panicking. One byte in `PEABIRU_SAVED_STRIDE` is tried
/// (default 23, some ten seconds in all; 1 tries every byte, four values
/// each, in some six minutes). To look into a failure: `PEABIRU_SAVED_AT`
/// tries one byte only, and `PEABIRU_SAVED_TRACE` prints each change
/// before trying it and the panics as they happen (with `--nocapture`).
#[test]
fn made_up_files_are_refused_or_route_without_panicking() {
    let stride: usize = std::env::var("PEABIRU_SAVED_STRIDE")
        .ok()
        .map_or(23, |s| s.parse().expect("a number"));
    // to find a change that makes a call run forever (with --nocapture)
    let trace = std::env::var_os("PEABIRU_SAVED_TRACE").is_some();
    let pts = tiny_points();
    let (mut refused, mut read) = (0, 0);
    let mut panics = Vec::new();
    let mut overflows = 0usize;
    // the panics are reported below, all of them
    let hook = std::panic::take_hook();
    if !trace {
        std::panic::set_hook(Box::new(|_| {}));
    }
    let only: Option<usize> = std::env::var("PEABIRU_SAVED_AT")
        .ok()
        .map(|s| s.parse().expect("a number"));
    for frequencies in [false, true] {
        let bytes = tiny(frequencies).to_bytes();
        if trace {
            // where each section starts, to place a byte that fails
            let mut at = HEADER;
            while at < bytes.len() {
                let len = u64::from_le_bytes(bytes[at + 8..at + 16].try_into().unwrap());
                let tag = String::from_utf8_lossy(&bytes[at..at + 4]).into_owned();
                eprintln!("frequencies {frequencies}: {tag} at {at}, body of {len} bytes");
                at += SECTION_HEADER + len as usize;
            }
        }
        let mut rng = Rng(11);
        let mut tries: Vec<(usize, u8)> = Vec::new();
        for at in (usize::from(frequencies)..bytes.len()).step_by(stride) {
            // the checksum itself is set again below
            if (56..HEADER).contains(&at) || only.is_some_and(|o| o != at) {
                continue;
            }
            tries.push((at, bytes[at] ^ 0x01));
            tries.push((at, bytes[at] ^ 0x80));
            tries.push((at, 0xff));
            tries.push((at, (rng.unit() * 256.0) as u8));
        }
        for (at, value) in tries {
            if bytes[at] == value {
                continue;
            }
            if trace {
                eprintln!("frequencies {frequencies}: byte {at} set to {value:#04x}");
            }
            let mut made_up = bytes.clone();
            made_up[at] = value;
            let made_up = resealed(made_up);
            let outcome = std::panic::catch_unwind(|| {
                Network::from_bytes(&made_up).map(|net| {
                    probe(&net, &pts, 20190513, 8 * 3600 - 300, true);
                    net.to_bytes().len()
                })
            });
            match outcome {
                Ok(Ok(_)) => read += 1,
                Ok(Err(_)) => refused += 1,
                Err(panic) => {
                    let said = panic
                        .downcast_ref::<String>()
                        .map(String::as_str)
                        .or_else(|| panic.downcast_ref::<&str>().copied())
                        .unwrap_or("");
                    // The times of a timetable may be any number, in a
                    // file as in a feed (a GTFS time of a million hours
                    // wraps around when read), and sums of them that
                    // overflow wrap around in a release build; only the
                    // overflow checks of a test build see them.
                    if said.ends_with("with overflow") {
                        overflows += 1;
                    } else {
                        panics.push((frequencies, at, value, bytes[at]));
                    }
                }
            }
        }
    }
    std::panic::set_hook(hook);
    assert!(
        panics.is_empty(),
        "panics at (frequencies, byte, value, was): {panics:?}"
    );
    // most changes of a number are still a network; most of a length or
    // an index are not
    assert!(
        refused > 100 && read > 100,
        "{refused} refused, {read} read"
    );
    if trace {
        eprintln!("{refused} refused, {read} read, {overflows} sums of times that overflow");
    }
}

#[test]
fn the_sample_network_comes_back_whole() {
    let Some(spo) = crate::sample_data::spo() else {
        return;
    };
    let pts: Vec<(f64, f64)> = std::fs::read_to_string(format!("{spo}/spo_points.csv"))
        .unwrap()
        .lines()
        .skip(1)
        .step_by(9)
        .map(|line| {
            let f: Vec<&str> = line.split(',').collect();
            (f[2].parse().unwrap(), f[1].parse().unwrap())
        })
        .collect();
    let read = |name: &str| std::fs::read(format!("{spo}/{name}")).unwrap();
    let (pbf, gtfs) = (read("spo_osm.pbf"), read("spo_gtfs.zip"));
    let raster = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/spo_hills.tif"
    ))
    .unwrap();
    let mut opts = crate::BuildOptions::default();
    let plain = crate::build_from_bytes(&pbf, &[("spo_gtfs.zip", &gtfs)], &opts).unwrap();
    opts.elevation = crate::Elevation::Minetti;
    let feeds: [(&str, &[u8]); 1] = [("spo_gtfs.zip", &gtfs)];
    let hilly = crate::build_from_bytes_with_elevation(&pbf, &feeds, &raster, &opts).unwrap();
    // and with all there is for a car
    opts.street_names = true;
    opts.car_hierarchy = true;
    let named = crate::build_from_bytes(&pbf, &feeds, &opts).unwrap();
    let path = std::env::temp_dir().join(format!("peabiru-sample-{}", std::process::id()));
    for net in [&plain, &hilly, &named] {
        // used where it is, in a file
        net.save_mappable(&path).unwrap();
        let open = Network::open(&path).unwrap();
        let read = Network::load(&path).unwrap();
        same(&read, &open);
        assert_eq!(
            probe(&open, &pts, 20190513, 14 * 3600, false),
            probe(&read, &pts, 20190513, 14 * 3600, false)
        );
        assert_eq!(in_place::drives(&open, &pts), in_place::drives(&read, &pts));
        open.verify().unwrap();
        std::fs::remove_file(&path).unwrap();

        let back = round_trip(net);
        assert_eq!(
            probe(&back, &pts, 20190513, 14 * 3600, false),
            probe(net, &pts, 20190513, 14 * 3600, false)
        );
    }
    assert_ne!(plain.to_bytes(), hilly.to_bytes());
}

#[test]
fn a_failed_save_keeps_the_file_that_was_there() {
    let network = tiny(true);
    let dir = std::env::temp_dir().join(format!("peabiru-atomic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("net.pbnet");
    network.save(&path).unwrap();
    let first = std::fs::read(&path).unwrap();
    network.save(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), first);
    // A target that cannot be replaced (a directory): the save fails and
    // leaves nothing behind.
    let taken = dir.join("taken");
    std::fs::create_dir_all(taken.join("inside")).unwrap();
    assert!(network.save(&taken).is_err());
    assert!(taken.join("inside").is_dir());
    let mut left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    left.sort();
    assert_eq!(left, ["net.pbnet", "taken"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two bits changed anywhere in a file of format 2, 3 or 4 are always seen,
/// those at the top of two words among them, which the checksum of format 1
/// never sees.
#[test]
fn two_changed_bits_are_always_seen() {
    let (net, _) = restricted_with_hierarchy();
    let mut rng = Rng(23);
    let files = [
        tiny_with(false, true).to_bytes(),
        net.to_bytes(),
        net.to_mappable_bytes(),
    ];
    for (format, bytes) in (2..).zip(files) {
        assert_eq!(bytes[8], format);
        let words = bytes.len() / 8;
        let mut b = bytes.clone();
        let (mut tried, mut missed) = (0, 0);
        for i in 0..9_000 {
            // in the header too
            let (v, w) = (rng.next() as usize % words, rng.next() as usize % words);
            let (x, y) = match i % 3 {
                0 => (63, 63),
                1 => (63 - rng.next() as usize % 3, 63 - rng.next() as usize % 3),
                _ => (rng.next() as usize % 64, rng.next() as usize % 64),
            };
            if (v, x) == (w, y) {
                continue;
            }
            for (w, bit) in [(v, x), (w, y)] {
                b[8 * w + bit / 8] ^= 1 << (bit % 8);
            }
            tried += 1;
            assert!(
                from_bytes(&b).is_err(),
                "bits {x} and {y} of words {v}, {w}"
            );
            // what format 1 would say of the sections
            let plain = |b: &[u8]| {
                let mut sum = Checksum::plain();
                sum.update(&b[HEADER..]);
                sum.value()
            };
            missed += usize::from(i < 300 && plain(&b) == plain(&bytes));
            for (w, bit) in [(v, x), (w, y)] {
                b[8 * w + bit / 8] ^= 1 << (bit % 8);
            }
        }
        assert!(tried > 8_900 && missed >= 90, "{tried}, {missed}");
        assert_eq!(b, bytes);
    }
}

/// A file of format 2, 3 or 4 with the checksum of format 1, from before they
/// had one of their own, which no release wrote: it is not taken for a good
/// one. One of format 1 is, which releases wrote.
#[test]
fn files_with_the_first_checksum_are_refused_in_the_later_formats() {
    let net = tiny_with_hierarchy(true);
    let files = [
        tiny_with(false, false).to_bytes(),
        tiny_with(false, true).to_bytes(),
        net.to_bytes(),
        net.to_mappable_bytes(),
    ];
    for (format, mut bytes) in (1..).zip(files) {
        assert_eq!(bytes[8], format);
        let right = bytes.clone();
        let mut sum = Checksum::plain();
        sum.update(&bytes[HEADER..]);
        sum.update(&bytes[..56]);
        bytes[56..HEADER].copy_from_slice(&sum.value().to_le_bytes());
        if format == 1 {
            assert!(bytes == right && from_bytes(&bytes).is_ok());
            continue;
        }
        let said = refused(&bytes);
        assert!(said.contains("build the network again"), "{said}");
        // used where it is, the checksum is for `verify` to see
        if bytes[8] == 4 {
            let open = Network::open_bytes(bytes).unwrap();
            same(&net, &open);
            assert_eq!(open.verify().unwrap_err().to_string(), said);
        }
    }
}

/// The bytes of formats 1 to 3 are those that peabiru wrote before there
/// was a format 4, but for the order of some in format 3 and for the
/// checksum of formats 2 and 3 ([`WRITTEN`]): made-up networks of every table
/// that the streets have, in whole numbers alone, and two sums of what was
/// then written after the header (which has the version).
#[test]
fn the_formats_are_written_as_they_were() {
    use crate::street::car_hierarchy::tests::random_network;
    let mut written = Vec::new();
    for seed in 1..=6u64 {
        let mut street = random_network(&mut Rng(seed));
        street.reverse_restrictions = street.restrictions.clone();
        street.edge_slope = (0..street.n_edges()).map(|e| e as f32 * 0.25).collect();
        street.envelope = Some((-1, 2, -3, seed as i32));
        if seed % 2 == 0 {
            let mut names = crate::street::names::NamesBuilder::default();
            for k in 0..street.pair_from.len() {
                let name = format!("Praça {}", k % 5);
                let r = names.record(&[("name", &name)], (0, 0));
                names.push(r);
            }
            street.names = Some(names.finish());
        }
        let mut net = Network::new(street, TransitLayer::default());
        if seed % 3 == 0 {
            net.make_car_hierarchy(1, &crate::CancelToken::new(), |_, _| ());
        }
        for bytes in [net.to_bytes(), net.to_mappable_bytes()] {
            let sums = [Checksum::plain(), checksum_of(u32::from(bytes[8]))].map(|mut sum| {
                sum.update(&bytes[HEADER..]);
                sum.value()
            });
            written.push((bytes[8], bytes.len(), sums));
        }
    }
    assert_eq!(written, WRITTEN);
}

/// The format and the bytes of each network, whole and then to be used where
/// it is, and its sums: the one that files of format 1 have, by which those
/// of formats 1 to 3 are as in peabiru before format 4 (commit fbab8ae5, when
/// all had that sum; format 3, which no release had written, with the arcs of
/// each node of the car hierarchy put in order since), and the one of its own
/// format.
const WRITTEN: [(u8, usize, [u64; 2]); 12] = [
    (
        1,
        2560,
        [12_262_148_573_307_802_466, 12_262_148_573_307_802_466],
    ),
    (
        4,
        2856,
        [5_174_319_669_537_694_660, 18_270_378_404_256_741_461],
    ),
    (
        2,
        3376,
        [544_560_560_883_158_609, 8_456_841_904_629_874_889],
    ),
    (
        4,
        3776,
        [18_244_146_826_069_781_987, 2_276_628_062_633_315_689],
    ),
    (
        3,
        4944,
        [6_354_618_166_870_425_530, 6_426_265_232_317_586_065],
    ),
    (
        4,
        5288,
        [9_687_901_442_856_196_956, 18_025_667_447_159_766_482],
    ),
    (
        2,
        2896,
        [6_702_155_188_878_385_533, 435_521_788_753_199_711],
    ),
    (
        4,
        3232,
        [7_317_267_624_690_099_695, 3_979_356_120_894_787_640],
    ),
    (
        1,
        2544,
        [13_620_775_344_780_084_693, 13_620_775_344_780_084_693],
    ),
    (
        4,
        2840,
        [13_261_265_174_900_313_597, 10_858_373_319_379_624_411],
    ),
    (
        3,
        4008,
        [13_506_968_430_362_600_706, 1_105_026_665_253_036_873],
    ),
    (
        4,
        4256,
        [17_512_998_888_579_519_872, 14_353_195_592_662_952_820],
    ),
];
