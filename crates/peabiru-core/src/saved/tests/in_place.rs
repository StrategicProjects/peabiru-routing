//! Networks saved to be used where they are (format 4): the same results as
//! those of a network read whole, and errors, wrong answers or panics, and
//! nothing worse, from a file that is not what it says.

use super::*;
use crate::flat::tests::At;
use crate::{DrivingParams, MatchParams, Trace};

/// The network of `bytes` used where they are, which are aligned.
fn opened(bytes: &[u8]) -> Result<Network, NetworkError> {
    Network::open_bytes(At::new(bytes, 0))
}

/// Whether each large array of the streets, of the names and of the car
/// hierarchy is used where it is, by name.
fn in_place_arrays(net: &Network) -> Vec<(&'static str, bool)> {
    let s = net.street();
    let mut all = vec![
        ("v_lat", s.v_lat.is_in_place()),
        ("v_lon", s.v_lon.is_in_place()),
        ("v_flags", s.v_flags.is_in_place()),
        ("pair_from", s.pair_from.is_in_place()),
        ("pair_to", s.pair_to.is_in_place()),
        ("pair_length_mm", s.pair_length_mm.is_in_place()),
        ("pair_way", s.pair_way.is_in_place()),
        ("pair_class", s.pair_class.is_in_place()),
        ("pair_geom", s.pair_geom.is_in_place()),
        ("geom", s.geom.is_in_place()),
        ("pair_in_brad", s.pair_in_brad.is_in_place()),
        ("pair_out_brad", s.pair_out_brad.is_in_place()),
        ("edge_flags", s.edge_flags.is_in_place()),
        ("edge_speed_cms", s.edge_speed_cms.is_in_place()),
        ("out_offsets", s.out_offsets.is_in_place()),
        ("out_edges", s.out_edges.is_in_place()),
        ("in_offsets", s.in_offsets.is_in_place()),
        ("in_edges", s.in_edges.is_in_place()),
        ("restriction_starts", s.restriction_starts.is_in_place()),
        ("edge_slope", s.edge_slope.is_in_place()),
    ];
    all.extend(s.restrictions.in_place());
    all.extend(s.reverse_restrictions.in_place());
    all.extend(s.index.in_place());
    all.extend(s.names.iter().flat_map(|n| n.in_place()));
    all.extend(s.features.iter().flat_map(|f| f.in_place()));
    all.extend(s.car_hierarchy.iter().flat_map(|h| h.in_place()));
    all
}

fn all_in_place(net: &Network, expected: bool) {
    for (name, there) in in_place_arrays(net) {
        // (a big-endian machine copies all)
        assert_eq!(there, expected && cfg!(target_endian = "little"), "{name}");
    }
}

/// What the car functions, which use the names and the hierarchy, give.
pub(super) fn drives(net: &Network, pts: &[(f64, f64)]) -> String {
    let (from, to) = (&pts[..pts.len() - 1], &pts[1..]);
    let mut dp = DrivingParams::default();
    dp.n_threads = 1;
    let mut ip = ItineraryParams::default();
    ip.mode = Mode::Car;
    ip.n_threads = 1;
    let mut mp = MatchParams::default();
    mp.n_threads = 1;
    mp.directions = net.has_street_names();
    let traces = [Trace::new("a", pts.to_vec())];
    let ids: Vec<u32> = (0..net.street().n_edges().min(40) as u32).collect();
    format!(
        "{:?}\n{:?}\n{:?}\n{:?}",
        crate::driving_directions(net, from, to, &dp),
        crate::detailed_itineraries(net, from, to, &ip),
        crate::match_trace(net, &traces, &mp),
        crate::street_edge_attributes(net, &ids),
    )
}

#[test]
fn every_way_of_reading_gives_the_network() {
    let nothing = Network::new(Default::default(), TransitLayer::default());
    let (restricted, corners) = restricted_with_hierarchy();
    let nets = [
        (tiny(true), tiny_points()),
        (tiny_with_hierarchy(true), tiny_points()),
        (restricted, corners),
        (nothing, tiny_points()),
    ];
    let time = 8 * 3600 - 300;
    for (net, pts) in nets {
        let bytes = net.to_mappable_bytes();
        assert_eq!(bytes[8..16], [4, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(bytes, net.to_mappable_bytes(), "saving twice");
        let expected = (probe(&net, &pts, 20190513, time, true), drives(&net, &pts));
        let read = Network::from_bytes(&bytes).unwrap();
        let open = opened(&bytes).unwrap();
        // not aligned, for any of the numbers that need it
        let copied = Network::open_bytes(At::new(&bytes, 1)).unwrap();
        for (back, in_place) in [(&read, false), (&open, true), (&copied, false)] {
            same(&net, back);
            if in_place {
                all_in_place(back, true);
            } else {
                assert!(!back.street().pair_way.is_in_place());
            }
            assert_eq!(probe(back, &pts, 20190513, time, true), expected.0);
            assert_eq!(drives(back, &pts), expected.1);
            assert_eq!(back.to_mappable_bytes(), bytes);
            // and it is saved in the other formats as if just built
            assert_eq!(back.to_bytes(), net.to_bytes());
            back.verify().unwrap();
        }
        // the older formats are read whole, whoever holds them
        let older = Network::open_bytes(net.to_bytes()).unwrap();
        same(&net, &older);
        all_in_place(&older, false);
        older.verify().unwrap();
    }
}

/// The kinds of the sections, whose tables all start at a multiple of 8.
#[test]
fn the_sections_of_a_mappable_file() {
    const FIRST: [&str; 16] = [
        "VERT", "EDGE", "GEOM", "ADJC", "SIDX", "TURN", "SLOP", "FEED", "STOP", "SERV", "PATT",
        "SHAP", "XFER", "TREE", "NOTE", "SCEN",
    ];
    let tags = |net: &Network| -> Vec<String> {
        let bytes = net.to_mappable_bytes();
        let all = sections(&bytes);
        assert!(all.iter().all(|s| s.1.start % 8 == 0 && s.1.end % 8 == 0));
        all.into_iter().map(|s| s.0).collect()
    };
    assert_eq!(tags(&tiny(false)), FIRST);
    let with = |more: &[&str]| -> Vec<String> {
        let all = FIRST.iter().chain(more);
        all.map(|t| t.to_string()).collect()
    };
    assert_eq!(tags(&tiny_with(false, true)), with(&["NAME"]));
    let car = ["CARH", "CARU", "CARD"];
    assert_eq!(tags(&tiny_with_hierarchy(false)), with(&car));
    let all = ["NAME", "CARH", "CARU", "CARD"];
    assert_eq!(tags(&tiny_with_hierarchy(true)), with(&all));
}

/// Files (which Miri cannot map).
#[test]
#[cfg_attr(miri, ignore)]
fn a_mapped_file_gives_the_network() {
    let net = tiny_with_hierarchy(true);
    let dir = std::env::temp_dir().join(format!("peabiru-mapped-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiny.network");
    net.save_mappable(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes, net.to_mappable_bytes());
    let (pts, time) = (tiny_points(), 8 * 3600 - 300);
    let expected = (probe(&net, &pts, 20190513, time, false), drives(&net, &pts));

    let open = Network::open(&path).unwrap();
    let mapped = map::map(&std::fs::File::open(&path).unwrap(), 64).is_some();
    all_in_place(&open, mapped);
    same(&net, &open);
    same(&net, &Network::load(&path).unwrap());
    // a file removed or replaced by another of its name is still there for
    // whoever has it open (where it is not mapped, it was read)
    let clone = open.clone();
    tiny(false).save(&path).unwrap();
    drop(open);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(probe(&clone, &pts, 20190513, time, false), expected.0);
    assert_eq!(drives(&clone, &pts), expected.1);
    clone.verify().unwrap();

    // another format, and what is no network, from a file and named by it
    net.save(&path).unwrap();
    let older = Network::open(&path).unwrap();
    all_in_place(&older, false);
    same(&net, &older);
    let name = path.display().to_string();
    let mut wrong = bytes.clone();
    wrong[8] = 5;
    let cut = &bytes[..bytes.len() - 8];
    for (file, says) in [
        (&b""[..], "not a saved peabiru network"),
        (b"\x89PEABIRU", "not a saved peabiru network"),
        (b"\x89PEABIRU\x04\0\0\0", "not a saved peabiru network"),
        (
            b"something else, longer than the header of a saved network by far",
            "not a saved",
        ),
        (&bytes[..HEADER], "incomplete"),
        (cut, "incomplete"),
        (&wrong, "saved in format 5"),
    ] {
        std::fs::write(&path, file).unwrap();
        for read in [Network::open, Network::load] as [fn(_) -> _; 2] {
            let e = read(&path).unwrap_err().to_string();
            assert!(e.starts_with(&name) && e.contains(says), "{e}");
        }
    }
    let e = Network::open(dir.join("absent")).unwrap_err().to_string();
    assert!(e.contains("absent"), "{e}");
    assert!(Network::open(&dir).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Whatever changes a network opened in place gives what it gives of one
/// read whole, and the bytes stay as they were.
#[test]
fn changes_are_made_on_copies() {
    use crate::{CarSpeeds, NewStop, TransitModification};
    let built = tiny_with_hierarchy(true);
    let bytes = built.to_mappable_bytes();
    let read = Network::from_bytes(&bytes).unwrap();
    let mut open = opened(&bytes).unwrap();
    let (pts, time) = (tiny_points(), 8 * 3600 - 300);

    // car speeds and stress levels of one call
    let mut p = RouteParams::default();
    p.n_threads = 1;
    p.scenario.car_speed_scale = 0.5;
    p.scenario.car_speeds = CarSpeeds::Unchanged;
    let matrix =
        |net: &Network, mode| crate::street_travel_time_matrix(net, &pts, &pts, mode, &p).unwrap();
    for mode in [Mode::Car, Mode::Bicycle] {
        assert_eq!(matrix(&open, mode), matrix(&read, mode));
    }
    let plain = crate::street_travel_time_matrix(&open, &pts, &pts, Mode::Car, &{
        let mut p = RouteParams::default();
        p.n_threads = 1;
        p
    });
    assert_ne!(plain.unwrap(), matrix(&open, Mode::Car));

    // stops linked to a copy of the streets, and timetables
    let at = (LAT0 + 1.3 * STEP, LON0 + 4.4 * STEP);
    let changes = [
        TransitModification::add_stops([NewStop::new("N", at.0, at.1)]),
        TransitModification::remove_trips(["tiny:R2"]),
    ];
    for change in &changes {
        let of = |net: &Network| crate::apply_transit_scenario(net, std::slice::from_ref(change));
        match (of(&open), of(&read)) {
            (Ok(a), Ok(b)) => {
                same(&a, &b);
                assert_eq!(
                    probe(&a, &pts, 20190513, time, true),
                    probe(&b, &pts, 20190513, time, true)
                );
                // saved and opened, it is whole again
                let again = opened(&a.to_mappable_bytes()).unwrap();
                same(&again, &b);
                again.verify().unwrap();
                a.verify().unwrap();
            }
            (Err(a), Err(b)) => assert_eq!(a.to_string(), b.to_string()),
            (a, b) => panic!("{a:?} and {b:?}"),
        }
    }

    // a hierarchy made on it, and notes
    let plain = tiny_with(false, true).to_mappable_bytes();
    let mut without = opened(&plain).unwrap();
    without.make_car_hierarchy(1, &crate::CancelToken::new(), |_, _| ());
    without.set_note("k", "v");
    assert_eq!(drives(&without, &pts), drives(&read, &pts));
    assert_eq!(without.street().car_hierarchy, open.street().car_hierarchy);
    open.set_note("k", "v");
    assert_eq!(without.to_bytes(), open.to_bytes());
    for (net, bytes) in [(&open, &bytes), (&without, &plain)] {
        assert_eq!(net.owner.as_ref().unwrap().bytes(), &bytes[..]);
        net.verify().unwrap();
    }
}

/// The streets of [`tiny`] alone, with a car hierarchy and names: no bigger
/// than a test of many of its bytes can take.
fn small() -> (Network, Vec<(f64, f64)>) {
    let (mut net, pts) = restricted_with_hierarchy();
    let mut names = crate::street::names::NamesBuilder::default();
    let n = net.street().pair_from.len();
    for k in 0..n {
        let name = format!("Praça {}", k % 5);
        let r = names.record(&[("name", &name)], (0, 0));
        names.push(r);
    }
    net.edit_streets(|s| s.names = Some(names.finish()));
    (net, pts)
}

#[test]
fn a_file_that_lies_about_its_lengths_does_not_open() {
    let (net, _) = small();
    let bytes = net.to_mappable_bytes();
    let says = |b: &[u8], what: &str| {
        let e = opened(b).map(|_| ()).unwrap_err().to_string();
        assert!(e.contains(what), "{e}, and not {what}");
    };
    let start = |tag: &str| {
        let all = sections(&bytes);
        all.into_iter().find(|s| s.0 == tag).unwrap().1.start - SECTION_HEADER
    };
    let optional = [start("NAME"), start("CARH")];
    // cut anywhere, as it is and, at every word, with the length set
    for end in (0..bytes.len()).step_by(if cfg!(miri) { 4003 } else { 1 }) {
        let b = &bytes[..end];
        assert!(opened(b).is_err(), "cut at {end}");
        if end >= HEADER && end % 8 == 0 {
            // without its last sections, it is the file of a network that
            // has no hierarchy, or no names either
            let whole = optional.contains(&end);
            let cut = opened(&sealed(b.to_vec()));
            assert_eq!(cut.is_ok(), whole, "cut at {end}");
        }
    }
    let mut longer = bytes.clone();
    longer.extend_from_slice(&[0; 8]);
    says(&longer, "incomplete");
    assert!(opened(&sealed(longer)).is_err());
    // the start
    for at in 0..8 {
        let mut b = bytes.clone();
        b[at] ^= 1;
        says(&b, "not a saved peabiru network");
    }
    let changed = |at: usize, new: u64| {
        let mut b = bytes.clone();
        b[at..at + 8].copy_from_slice(&new.to_le_bytes());
        b
    };
    let word = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    const WRONG: [u64; 6] = [1 << 40, 1 << 61, 1 << 63, u64::MAX - 7, u64::MAX, 7];
    says(&changed(8, 5), "saved in format 5");
    says(&changed(8, 1 << 34 | 4), "damaged");
    for wrong in WRONG {
        says(&changed(48, wrong), "incomplete");
    }
    // each section: its kind, its length (past the end, into the next one,
    // short of it, not whole words), and that of each of its tables
    for (tag, body) in sections(&bytes) {
        let head = body.start - SECTION_HEADER;
        says(&changed(head, 0x3f3f_3f3f), "not the one expected");
        says(&changed(head, word(head) | 1 << 32), "not the one expected");
        let len = body.len() as u64;
        for wrong in WRONG
            .into_iter()
            .chain([len + 8, len + 16, len.wrapping_sub(8), len + 4])
        {
            assert!(opened(&changed(body.start - 8, wrong)).is_err(), "{tag}");
        }
    }
    for (at, len) in tables(&bytes) {
        for wrong in WRONG
            .into_iter()
            .chain([len + 1, len.wrapping_sub(1), len + 8])
        {
            // (one more value of a small number may fit in the padding:
            // it is then seen by the length of another table, or by none)
            if let Ok(net) = opened(&changed(at, wrong)) {
                assert!(net.verify().is_err(), "table at {at} of {wrong} for {len}");
            }
        }
    }
}

/// Where the tables of the streets, the names and the hierarchy are, by
/// their lengths, and how many values each has.
fn tables(bytes: &[u8]) -> Vec<(usize, u64)> {
    let turns = [8, 1, 4, 4, 4, 4];
    let turns: Vec<usize> = [&turns[..], &turns, &[8]].concat();
    let of = |tag: &str| -> &[usize] {
        match tag {
            "VERT" => &[4, 4, 1],
            "EDGE" => &[4, 4, 4, 8, 1, 1, 1, 4, 2],
            "GEOM" => &[8, 8],
            "ADJC" => &[4, 4, 4, 4],
            "TURN" => &turns,
            "NAME" => &[4, 4, 8, 1],
            "CARH" => &[4, 4, 4, 4, 4, 8],
            "CARU" | "CARD" => &[4, 8, 4],
            _ => &[],
        }
    };
    let mut found = Vec::new();
    for (tag, body) in sections(bytes) {
        let mut at = body.start;
        for size in of(&tag) {
            let n = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
            found.push((at, n));
            at += 8 + (size * n as usize).next_multiple_of(8);
        }
        assert!(
            of(&tag).is_empty() || tag == "VERT" || at == body.end,
            "{tag}"
        );
    }
    found
}

/// What opening bytes and a fixed set of calls end in: an error to open, an
/// answer, or a panic that says something.
fn outcome(bytes: &[u8], pts: &[(f64, f64)]) -> &'static str {
    let done = std::panic::catch_unwind(|| {
        opened(bytes).map(|net| {
            let mut p = RouteParams::default();
            p.n_threads = 1;
            for mode in [Mode::Walk, Mode::Car] {
                let _ = crate::street_travel_time_matrix(&net, &pts[..2], pts, mode, &p);
            }
            drives(&net, pts);
        })
    });
    match done {
        Ok(Ok(())) => "answered",
        Ok(Err(_)) => "refused",
        Err(_) => "panicked",
    }
}

/// Bytes changed anywhere in a small file: opening it and every call end,
/// and `verify` sees every change. (Under Miri, or built with
/// `-Zsanitizer=address`, also that no read is outside of the bytes.)
/// `PEABIRU_SAVED_STRIDE` as in the tests of the other formats.
#[test]
fn a_changed_byte_is_an_error_a_panic_or_an_answer() {
    let (net, pts) = small();
    let bytes = net.to_mappable_bytes();
    let pts = &pts[..4];
    let default = if cfg!(miri) { 2_500 } else { 29 };
    let stride = std::env::var("PEABIRU_SAVED_STRIDE").ok();
    let stride = stride.map_or(default, |s| s.parse().expect("a number"));
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut count = std::collections::BTreeMap::new();
    let mut unseen = Vec::new();
    let mut slowest = (std::time::Duration::ZERO, 0, 0u8);
    for at in (0..bytes.len()).step_by(stride) {
        for bit in [0x01, 0x40, 0x80] {
            let mut b = bytes.clone();
            b[at] ^= bit;
            let start = std::time::Instant::now();
            *count.entry(outcome(&b, pts)).or_insert(0) += 1;
            slowest = slowest.max((start.elapsed(), at, bit));
            if !cfg!(miri) && opened(&b).is_ok_and(|net| net.verify().is_ok()) {
                unseen.push((at, bit));
            }
        }
    }
    // numbers put over others
    let mut rng = Rng(17);
    for _ in 0..if cfg!(miri) { 10 } else { 1_500 } {
        let mut b = bytes.clone();
        for _ in 0..1 + rng.next() % 3 {
            let at = HEADER + (rng.next() as usize % (b.len() - HEADER)) / 4 * 4;
            let new = match rng.next() % 3 {
                0 => rng.next() as u32,
                1 => (rng.next() % 300) as u32,
                _ => u32::MAX - (rng.next() % 3) as u32,
            };
            b[at..at + 4].copy_from_slice(&new.to_le_bytes());
        }
        let start = std::time::Instant::now();
        *count.entry(outcome(&b, pts)).or_insert(0) += 1;
        slowest = slowest.max((start.elapsed(), 0, 0));
    }
    std::panic::set_hook(hook);
    eprintln!("{} bytes: {count:?}, slowest {slowest:?}", bytes.len());
    assert!(unseen.is_empty(), "not seen by verify: {unseen:?}");
    if !cfg!(miri) {
        assert!(
            count.values().all(|&n| n > 50) && count.len() == 3,
            "{count:?}"
        );
    }
}

/// Each thing that only `verify` and a whole read look at, wrong, with a
/// checksum that matches: the network opens, and both say what is wrong.
#[test]
fn verify_says_what_is_wrong() {
    let (net, _) = small();
    let bytes = net.to_mappable_bytes();
    let of = |tag: &str| {
        let all = sections(&bytes);
        all.into_iter().find(|s| s.0 == tag).unwrap().1
    };
    let tables: Vec<usize> = tables(&bytes).iter().map(|t| t.0 + 8).collect();
    let table = |tag: &str, i: usize| {
        let body = of(tag);
        *tables.iter().filter(|t| body.contains(t)).nth(i).unwrap()
    };
    let get = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let says = |changes: &[(usize, u32)], what: &str| {
        let mut b = bytes.clone();
        for &(at, new) in changes {
            assert_ne!(get(at), new, "nothing changed");
            b[at..at + 4].copy_from_slice(&new.to_le_bytes());
        }
        // with the checksum of the file that was
        let e = opened(&b).unwrap().verify().unwrap_err().to_string();
        assert!(e.contains("checksum"), "{e}");
        let b = resealed(b);
        let e = opened(&b).unwrap().verify().unwrap_err().to_string();
        assert!(e.contains(what), "{e}, and not {what}");
        assert_eq!(
            Network::from_bytes(&b).map(|_| ()).unwrap_err().to_string(),
            e
        );
    };
    let (n_edges, nv) = (
        net.street().n_edges() as u32,
        net.street().n_vertices() as u32,
    );
    says(&[(table("EDGE", 0), nv)], "edge starts: index");
    says(&[(table("EDGE", 1), nv)], "edge ends: index");
    says(&[(table("EDGE", 2), u32::MAX)], "a negative length");
    says(&[(table("GEOM", 0), u32::MAX)], "ends before it starts");
    // the edges of the vertices: one that is not there, one of another
    // vertex, one twice, offsets that go back
    let out = table("ADJC", 1);
    says(&[(out, n_edges)], "edges by vertex: index");
    says(&[(out, get(out) ^ 1)], "not one of its vertex");
    says(&[(out, get(out + 4))], "not one of its vertex");
    says(
        &[(table("ADJC", 3), get(table("ADJC", 3)) ^ 1)],
        "not one of its vertex",
    );
    says(&[(table("ADJC", 0) + 4, u32::MAX)], "offsets out of order");
    says(&[(table("ADJC", 2), 1)], "offsets out of order");
    // the restrictions: an edge, the place of the via edges, the list of
    // where they start
    says(&[(table("TURN", 2), n_edges)], "turn restrictions: index");
    says(&[(table("TURN", 4) + 4, u32::MAX)], "offsets out of order");
    let starts = table("TURN", 12);
    says(
        &[(starts + 4, get(starts + 4) + 1)],
        "the edge they start on",
    );
    says(&[(table("NAME", 0), 1 << 20)], "street names: index");
    says(&[(table("CARU", 1) + 4, 1 << 30)], "car hierarchy arcs");
    // Seconds of an arc that are not those of the streets, in no shortcut
    // that they would contradict: reading whole does not see it, in this
    // format or the others.
    let (arcs, mid) = (table("CARU", 1), table("CARU", 2));
    let n = get(mid - 8) as usize;
    let plain = (0..n).filter(|i| get(mid + 4 * i) == u32::MAX);
    let read = plain.filter_map(|i| {
        let (mut b, at) = (bytes.clone(), arcs + 8 * i + 4);
        b[at..at + 4].copy_from_slice(&(get(at) + 1).to_le_bytes());
        let b = resealed(b);
        Network::from_bytes(&b).ok().map(|net| (net, b))
    });
    let mut seen = 0;
    for (net, b) in read.take(5) {
        let e = net.verify().unwrap_err().to_string();
        assert!(e.contains("not consistent"), "{e}");
        let open = opened(&b).unwrap();
        assert_eq!(open.verify().unwrap_err().to_string(), e);
        seen += 1;
    }
    assert!(seen > 0);
}

/// What `verify` does not promise: a file made up on purpose, with the right
/// checksum, whose hierarchy has no arcs. It agrees with the streets in all
/// that it says, and passes; trips are then lost, and none is faster.
#[test]
fn a_hierarchy_that_lacks_arcs_is_not_noticed() {
    let (net, pts) = restricted_with_hierarchy();
    let bytes = net.to_mappable_bytes();
    let n = tables(&bytes)
        .iter()
        .find(|t| {
            sections(&bytes)
                .iter()
                .any(|s| s.0 == "CARU" && s.1.start == t.0)
        })
        .unwrap()
        .1;
    let mut none = Sink::default();
    none.vec(&vec![0u32; n as usize]);
    none.vec::<[u32; 2]>(&[]);
    none.vec::<u32>(&[]);
    let none = none.into_bytes();
    let made_up = with_body(&with_body(&bytes, "CARU", &none), "CARD", &none);
    let open = opened(&made_up).unwrap();
    open.verify().unwrap();
    let mut p = ItineraryParams::default();
    (p.mode, p.n_threads) = (Mode::Car, 1);
    let seconds = |net: &Network| -> Vec<Option<i32>> {
        let trips = crate::detailed_itineraries(net, &pts[1..], &pts[..pts.len() - 1], &p);
        let first = |t: &Vec<crate::Itinerary>| t.first().map(|t| t.total_duration_s);
        trips.unwrap().iter().map(first).collect()
    };
    let (right, got) = (seconds(&net), seconds(&open));
    assert_ne!(right, got);
    for (right, got) in right.iter().zip(&got) {
        assert!(got.is_none() || got >= right);
    }
}

/// A network for cars alone says so in every format, none of which 0.1.10
/// takes for one of its own.
#[test]
fn a_network_for_cars_alone_stays_one() {
    let nets = [(false, false), (false, true), (true, false), (true, true)];
    for (names, hierarchy) in nets {
        let street =
            network_from_extract_with(jittered_grid(&mut Rng(3), 7, LAT0, LON0, STEP), names);
        let street = crate::street::car_only::keep_what_a_car_needs(street, 1);
        let mut net = Network::new(street, TransitLayer::default());
        if hierarchy {
            net.make_car_hierarchy(1, &crate::CancelToken::new(), |_, _| ());
        }
        let (whole, mapped) = (net.to_bytes(), net.to_mappable_bytes());
        assert_eq!(whole[8..16], [3, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(mapped[8..16], [4, 0, 0, 0, 1, 0, 0, 0]);
        let back = round_trip(&net);
        let open = opened(&mapped).unwrap();
        same(&net, &open);
        for net in [&back, &open] {
            assert!(net.is_car_only());
            assert_eq!(net.has_street_names(), names);
            assert_eq!(net.has_car_hierarchy(), hierarchy);
            net.verify().unwrap();
        }
        // the mark is under the checksum, and only where it belongs
        for bytes in [&whole, &mapped] {
            let mut b = bytes.clone();
            b[12] = 0;
            assert!(Network::from_bytes(&b).is_err());
            b[12] = 1 | 4;
            assert!(refused(&resealed(b.clone())).contains("damaged"));
            // one with road features has their section
            b[12] = 1 | 2;
            let said = refused(&resealed(b));
            assert!(
                said.contains("not the one expected") || said.contains("incomplete"),
                "{said}"
            );
        }
        let mut b = whole.clone();
        (b[8], b[12]) = (3, 0);
        let as_whole = Network::from_bytes(&resealed(b));
        assert_eq!(as_whole.is_ok(), hierarchy);
    }
    let mut b = tiny(false).to_mappable_bytes();
    b[12] = 1;
    assert!(refused(&resealed(b)).contains("public transport"));
}
