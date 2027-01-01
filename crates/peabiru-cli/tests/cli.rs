//! The commands of `peabiru` on the São Paulo sample of the repository:
//! what they write, their exit status on bad input (2 an argument, 1 a
//! file), and that bad input never panics. The values themselves are
//! compared with the R package by bench/compare/cli_parity.R.

use std::path::PathBuf;
use std::process::{Command, Output};

const SPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../r/inst/extdata/spo");
const DEP: [&str; 2] = ["--departure", "2019-05-13T14:00"];

fn points() -> String {
    format!("{SPO}/spo_points.csv")
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_peabiru"))
        .args(args)
        .output()
        .expect("run peabiru")
}

fn tmp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("peabiru-cli-commands");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[track_caller]
fn ok(o: &Output) -> String {
    assert_eq!(
        o.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    stdout(o)
}

/// Exit status `code`, a message containing `needle`, and no panic.
#[track_caller]
fn fails(o: &Output, code: i32, needle: &str) {
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(code), "stderr: {err}");
    assert!(err.contains(needle), "'{needle}' not in: {err}");
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn help_and_version() {
    let h = ok(&run(&["--help"]));
    for c in [
        "info",
        "verify",
        "matrix",
        "expanded",
        "arrival",
        "accessibility",
        "isochrone",
        "locate",
        "catchment",
        "distance",
        "allocate",
        "itineraries",
        "directions",
        "match",
        "pareto",
        "options",
        "snap",
        "network",
        "street-edges",
        "assign",
        "fares",
        "completions",
    ] {
        assert!(h.contains(&format!("\n  {c} ")), "{c} not in the help");
    }
    // the developer commands stay out of it
    assert!(!h.contains("dump-edges") && !h.contains("ttm"));
    let m = ok(&run(&["matrix", "--help"]));
    assert!(m.contains("--max-walk-time") && m.contains("Examples:"));
    assert_eq!(
        ok(&run(&["--version"])).trim(),
        format!("peabiru {}", env!("CARGO_PKG_VERSION"))
    );
    assert!(ok(&run(&["completions", "bash"])).contains("peabiru"));
}

#[test]
fn street_and_transit_matrices() {
    let p = points();
    let walk = ok(&run(&[
        "matrix",
        SPO,
        "--origins",
        &p,
        "--mode",
        "WALK",
        "-q",
    ]));
    let lines: Vec<&str> = walk.lines().collect();
    assert_eq!(lines[0], "from_id,to_id,travel_time_p50");
    assert_eq!(lines.len(), 1 + 27 * 27);
    let mut args = vec![
        "matrix",
        SPO,
        "--origins",
        &p,
        "--mode",
        "walk,transit",
        "--seed",
        "42",
    ];
    args.extend(DEP);
    args.extend(["--percentiles", "75,25", "--quiet"]);
    let t = ok(&run(&args));
    assert!(t.starts_with("from_id,to_id,travel_time_p25,travel_time_p75\n"));
    // the same into a file
    let f = tmp("ttm.csv");
    args.extend(["-o", f.to_str().unwrap()]);
    ok(&run(&args));
    assert_eq!(std::fs::read_to_string(&f).unwrap(), t);
}

#[test]
fn other_tables() {
    let p = points();
    let mut a = vec![
        "accessibility",
        SPO,
        "--origins",
        &p,
        "--opportunities",
        "jobs",
    ];
    a.extend(["--cutoffs", "30", "-q"]);
    let acc = ok(&run(&a));
    assert!(acc.starts_with("id,opportunity,percentile,cutoff,accessibility\n"));
    assert_eq!(acc.lines().count(), 28);
    let mut e = vec![
        "expanded",
        SPO,
        "--origins",
        &p,
        "--mode",
        "WALK,TRANSIT",
        "-q",
    ];
    e.extend(DEP);
    e.extend(["--seed", "1", "--time-window", "2", "--breakdown"]);
    assert!(ok(&run(&e)).starts_with("from_id,to_id,departure_time,draw_number,access_time"));
    let snap = ok(&run(&["snap", SPO, "--points", &p, "-q"]));
    assert!(snap.starts_with("point_id,lat,lon,snap_lat,snap_lon,distance,found\n"));
    let it = ok(&run(&[
        "itineraries",
        SPO,
        "--origins",
        &p,
        "--mode",
        "CAR",
        "-q",
    ]));
    assert!(it.lines().next().unwrap().ends_with(",route,geometry"));
    // the ride of each leg: nothing on street legs, and nothing else changes
    let mut a = vec!["itineraries", SPO, "--origins", &p, "--mode", "CAR", "-q"];
    a.extend(["--ride-details", "--drop-geometry"]);
    let rd = ok(&run(&a));
    assert!(rd.lines().next().unwrap().ends_with(
        ",route,trip_id,pattern,direction_id,board_stop_id,alight_stop_id,\
         board_stop_sequence,alight_stop_sequence"
    ));
    assert!(rd.lines().skip(1).all(|l| l.ends_with(",,,,,,,")));
    let mut a = vec!["options", SPO, "--origins", &p, "--mode", "WALK,TRANSIT"];
    let legs = tmp("ride-legs.csv");
    a.extend(DEP);
    a.extend([
        "--ride-details",
        "--drop-geometry",
        "-q",
        "--legs",
        legs.to_str().unwrap(),
    ]);
    a.extend(["--all-to-all", "--time-window", "2"]);
    ok(&run(&a));
    let legs = std::fs::read_to_string(&legs).unwrap();
    let head: Vec<&str> = legs.lines().next().unwrap().split(',').collect();
    let at = |name: &str| head.iter().position(|&c| c == name).unwrap();
    let (route, trip, pattern, board) = (
        at("route"),
        at("trip_id"),
        at("pattern"),
        at("board_stop_sequence"),
    );
    let mut rides = 0;
    for l in legs.lines().skip(1) {
        let f: Vec<&str> = l.split(',').collect();
        let ride = !f[route].is_empty();
        rides += usize::from(ride);
        for c in [trip, pattern, board] {
            assert_eq!(f[c].is_empty(), !ride, "{l}");
        }
    }
    assert!(rides > 0);
}

#[test]
fn geometries_and_the_network() {
    let p = points();
    let mut a = vec!["isochrone", SPO, "--origins", &p, "--mode", "WALK", "-q"];
    a.extend(["--cutoffs", "10,20"]);
    let g = ok(&run(&a));
    assert!(g.starts_with("{\"type\":\"FeatureCollection\",\"features\":["));
    assert!(g.contains("\"MultiPolygon\"") && g.contains("\"percentile\":\"p50\""));
    let b = ok(&run(&[
        "network", SPO, "--layer", "bbox", "--format", "csv", "-q",
    ]));
    assert!(b.starts_with("xmin,ymin,xmax,ymax\n-46.6"));
    let r = ok(&run(&["network", SPO, "--layer", "routes", "-q"]));
    assert!(r.contains("\"LineString\""));
    // the pattern tables
    let pt = ok(&run(&["patterns", SPO, "-q"]));
    assert!(pt.starts_with("pattern,route_id,direction_id,mode,n_stops,n_trips,shape_id\n0,"));
    let n_stops: usize = pt
        .lines()
        .skip(1)
        .map(|l| l.split(',').nth(4).unwrap().parse::<usize>().unwrap())
        .sum();
    let ps = ok(&run(&["patterns", SPO, "--table", "stops", "-q"]));
    assert!(ps.starts_with("pattern,stop_sequence,stop_id,pickup,dropoff,shape_dist\n0,1,"));
    assert_eq!(ps.lines().count(), n_stops + 1);
    let tr = ok(&run(&["patterns", SPO, "--table", "trips", "-q"]));
    assert!(tr.starts_with(
        "trip_id,pattern,service_id,direction_id,first_departure,last_arrival,frequency\n"
    ));
    assert!(tr.lines().skip(1).all(|l| l.ends_with(",true")));
    let st = ok(&run(&["patterns", SPO, "--table", "stop_times", "-q"]));
    assert!(st.starts_with("trip_id,pattern,stop_sequence,arrival,departure\n"));
    assert_eq!(st.lines().count(), n_stops + 1); // one trip per pattern in the sample
    let fq = ok(&run(&["patterns", SPO, "--table", "frequencies", "-q"]));
    assert!(fq.starts_with(
        "trip_id,pattern,start,end,headway,exact_times\n2002-10-0,0,0,3540,3600,false\n"
    ));
    // the supply and the vehicles of a date: the trips add up
    let day = ["--date", "2019-05-13", "-q"];
    let trips = |table: &str, column: usize| -> Vec<u64> {
        table
            .lines()
            .skip(1)
            .map(|l| l.split(',').nth(column).unwrap().parse().unwrap())
            .collect()
    };
    let su = ok(&run(&[&["supply", SPO], &day[..]].concat()));
    assert!(su.starts_with(
        "route_id,route_short_name,mode,direction_id,band,band_start,band_end,trips,"
    ));
    assert!(su
        .lines()
        .next()
        .unwrap()
        .ends_with(",cycle_time,vehicles,cycle_assumed"));
    let bands = [
        "--time-bands",
        "00:00-09:00,09:00-16:00,16:00-30:00",
        "--by",
        "pattern",
    ];
    let sb = ok(&run(&[&["supply", SPO], &day[..], &bands[..]].concat()));
    assert!(sb.starts_with("pattern,route_id,route_short_name,mode,band,"));
    let total: u64 = trips(&su, 7).iter().sum();
    assert_eq!(trips(&sb, 7).iter().sum::<u64>(), total);
    let vs = ok(&run(&[&["vehicles", SPO], &day[..]].concat()));
    assert!(vs.starts_with(
        "route_id,trips,vehicles,peak_vehicles,peak_time,vehicle_hours,layover_hours\n"
    ));
    let all = vs.lines().last().unwrap();
    assert!(all.starts_with(&format!(",{total},")), "{all}");
    let vb = ok(&run(
        &[&["vehicles", SPO, "--table", "blocks"], &day[..]].concat()
    ));
    assert!(vb.starts_with("vehicle,route_id,block_id,trip_id,pattern,departure,arrival,from_stop_id,to_stop_id,order\n1,"));
    assert_eq!(vb.lines().count() as u64, total + 1);
    let last: u64 = vb
        .lines()
        .last()
        .unwrap()
        .split(',')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(all.split(',').nth(2).unwrap().parse::<u64>().unwrap(), last);
    let vt = ok(&run(&[
        &[
            "vehicles",
            SPO,
            "--table",
            "in_service",
            "--resolution",
            "3600",
        ],
        &day[..],
    ]
    .concat()));
    assert!(vt.starts_with("route_id,time,vehicles\n"));
    assert!(vt.lines().last().unwrap().starts_with(",93600,"));
    let bad = run(&[&["supply", SPO, "--time-bands", "09:00-08:00"], &day[..]].concat());
    assert_eq!(bad.status.code(), Some(2));
    let bad = run(&[&["vehicles", SPO, "--resolution", "0"], &day[..]].concat());
    assert_eq!(bad.status.code(), Some(2));
    let i = ok(&run(&["info", SPO, "-q"]));
    assert!(i.contains("feeds: spo_gtfs") && i.contains("frequency-based trips: yes"));
    let e = ok(&run(&["info", SPO, "--gtfs-errors", "-q"]));
    assert!(e.starts_with("file,line,type,field,id,priority\n"));
    let d = ok(&run(&[
        "info",
        SPO,
        "--dates",
        "2019-05-13,2019-05-19",
        "-q",
    ]));
    assert_eq!(d.lines().count(), 3);
}

#[test]
fn fare_structures_round_trip() {
    let z = tmp("fares.zip");
    let z = z.to_str().unwrap();
    ok(&run(&[
        "fares",
        "setup",
        SPO,
        "--base-fare",
        "4.4",
        "-o",
        z,
        "-q",
    ]));
    let s = ok(&run(&["fares", "read", z]));
    assert!(s.contains("fare types: "), "{s}");
    let dir = tmp("fares-dir");
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.to_str().unwrap();
    ok(&run(&["fares", "read", z, "--output-dir", d]));
    let z2 = tmp("fares2.zip");
    ok(&run(&["fares", "write", d, "-o", z2.to_str().unwrap()]));
    assert_eq!(std::fs::read(z).unwrap(), std::fs::read(&z2).unwrap());
}

#[test]
fn bad_input_has_the_right_status() {
    let p = points();
    // arguments
    fails(&run(&["frobnicate"]), 2, "unrecognized subcommand");
    fails(
        &run(&["matrix", SPO, "--origins", &p, "--mode", "BOAT"]),
        2,
        "BOAT",
    );
    fails(
        &run(&["matrix", SPO, "--origins", &p, "--mode", "WALK,TRANSIT"]),
        2,
        "--departure is required",
    );
    let bad_date = [
        "matrix",
        SPO,
        "--origins",
        &p,
        "--mode",
        "TRANSIT",
        "--departure",
        "2019-02-30T14:00",
    ];
    fails(&run(&bad_date), 2, "--departure");
    fails(
        &run(&["matrix", SPO, "--origins", &p, "--percentiles", "100"]),
        2,
        "--percentiles",
    );
    fails(
        &run(&["matrix", SPO, "--origins", &p, "--max-lts", "7"]),
        2,
        "max-lts",
    );
    fails(
        &run(&["matrix", SPO, "--origins", &p, "--max-fare", "5"]),
        2,
        "--fare-structure",
    );
    // files
    fails(
        &run(&["matrix", "/nonexistent", "--origins", &p]),
        1,
        "/nonexistent",
    );
    fails(
        &run(&["matrix", SPO, "--origins", "/nonexistent.csv"]),
        1,
        "cannot read",
    );
    let bad = tmp("bad.csv");
    std::fs::write(&bad, "id,lon,lat\na,west,-23.55\n").unwrap();
    fails(
        &run(&["matrix", SPO, "--origins", bad.to_str().unwrap()]),
        1,
        "bad.csv:2: lon 'west' is not a number",
    );
    let dup = tmp("dup.csv");
    std::fs::write(&dup, "id,lon,lat\na,-46.63,-23.55\na,-46.63,-23.55\n").unwrap();
    fails(
        &run(&["matrix", SPO, "--origins", dup.to_str().unwrap()]),
        1,
        "duplicated ids",
    );
    fails(
        &run(&[
            "matrix",
            SPO,
            "--origins",
            &p,
            "-o",
            "/nonexistent/dir/out.csv",
        ]),
        1,
        "cannot write /nonexistent/dir/out.csv",
    );
}

#[test]
fn output_dir_refuses_ids_that_cannot_name_a_file() {
    let f = tmp("slash.csv");
    std::fs::write(
        &f,
        "id,lon,lat\n../x,-46.6290,-23.5563\nb,-46.6321,-23.5577\n",
    )
    .unwrap();
    let dir = tmp("slash-out");
    std::fs::create_dir_all(&dir).unwrap();
    let (f, d) = (f.to_str().unwrap(), dir.to_str().unwrap());
    let out = run(&["matrix", SPO, "--origins", f, "--output-dir", d, "-q"]);
    fails(&out, 2, "file names are built from the ids");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    let out = run(&["itineraries", SPO, "--origins", f, "--output-dir", d, "-q"]);
    fails(&out, 2, "\"../x\"");
}

#[test]
fn quoted_ids_are_read_and_written_as_rfc_4180() {
    let f = tmp("quoted.csv");
    std::fs::write(
        &f,
        "\"id\",lon,lat\n\"a, \"\"first\"\"\",-46.6290,-23.5563\nb,-46.6321,-23.5577\n",
    )
    .unwrap();
    let out = ok(&run(&[
        "matrix",
        SPO,
        "--origins",
        f.to_str().unwrap(),
        "-q",
    ]));
    assert!(out.contains("\"a, \"\"first\"\"\",b,"), "{out}");
}

#[test]
fn old_spellings_still_run() {
    let o = tmp("old.csv");
    let (p, o) = (points(), o.to_str().unwrap().to_string());
    let out = run(&[
        "accessibility",
        SPO,
        &p,
        &o,
        "--opportunities",
        "jobs",
        "--cutoffs",
        "30",
    ]);
    ok(&out);
    assert!(std::fs::read_to_string(&o)
        .unwrap()
        .starts_with("id,opportunity"));
    ok(&run(&["dev", "ttm", SPO, &p, "WALK", &o]));
}

/// The old itineraries command has no column for expected waits: on a
/// network with frequency-based trips it points to the current command,
/// and street trips still run.
#[test]
fn the_old_itineraries_command_refuses_expected_waits() {
    let o = tmp("old-itineraries.csv");
    let (p, o) = (points(), o.to_str().unwrap().to_string());
    let transit = run(&[
        "dev",
        "itineraries",
        SPO,
        &p,
        &p,
        &o,
        "--transit",
        "BUS,SUBWAY",
        "--date",
        "2019-05-13",
        "--time",
        "07:00:00",
    ]);
    fails(&transit, 1, "use `peabiru itineraries`");
    ok(&run(&[
        "dev",
        "itineraries",
        SPO,
        &p,
        &p,
        &o,
        "--mode",
        "WALK",
    ]));
}

/// The sample points with (or without) a school, in a file of their own.
fn school_points(with: bool) -> String {
    let text = std::fs::read_to_string(points()).unwrap();
    let mut lines = text.lines();
    let header = lines.next().unwrap();
    let col = header.split(',').position(|c| c == "schools").unwrap();
    let mut out = vec![header.to_string()];
    for l in lines {
        if (l.split(',').nth(col).unwrap().trim() != "0") == with {
            out.push(l.to_string());
        }
    }
    // several tests ask for these files at once: each writes its own copy
    // and moves it into place, so that none reads a half-written file
    static COPY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = tmp(if with { "schools.csv" } else { "others.csv" });
    let copy = tmp(&format!(
        "points-{}-{}.part",
        std::process::id(),
        COPY.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::write(&copy, out.join("\n") + "\n").unwrap();
    std::fs::rename(&copy, &f).unwrap();
    f.to_str().unwrap().to_string()
}

#[test]
fn locate_and_catchment() {
    let p = points();
    let (schools, others) = (school_points(true), school_points(false));
    // the values the R, Python and JavaScript packages give
    let base = [
        "locate",
        SPO,
        "--demand",
        &p,
        "--demand-column",
        "population",
        "--candidates",
        &others,
        "--existing",
        &schools,
        "--n-facilities",
        "2",
        "--cutoff",
        "12",
    ];
    let out = run(&base);
    let sites = ok(&out);
    let lines: Vec<&str> = sites.lines().collect();
    assert_eq!(lines[0], "id,lon,lat,order,marginal,cumulative");
    assert_eq!(lines.len(), 3);
    assert!(lines[1].starts_with("89a8100c03bffff,") && lines[1].ends_with(",1,5658,43534"));
    assert!(lines[2].starts_with("89a8100c383ffff,") && lines[2].ends_with(",2,2683,46217"));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(
            "objective 46217, at most 46273 possible (existing only 37876, greedy 46040, 1 swap)"
        ),
        "{err}"
    );
    let mut args = base.to_vec();
    args.extend(["--no-swap", "-q"]);
    assert!(ok(&run(&args)).lines().last().unwrap().ends_with(",46040"));
    let mut args = base.to_vec();
    args.extend(["--table", "candidates", "-q"]);
    let c = ok(&run(&args));
    assert!(c.starts_with("id,lon,lat,potential,chosen\n"));
    assert_eq!(c.lines().count(), 1 + 21);
    assert_eq!(c.lines().filter(|l| l.ends_with(",true")).count(), 2);
    let mut args = base.to_vec();
    args.extend(["--table", "demand", "-q"]);
    let d = ok(&run(&args));
    assert!(d.starts_with("id,lon,lat,demand,facility_id,travel_time,covered\n"));
    assert_eq!(d.lines().count(), 1 + 27);

    let median = ok(&run(&[
        "locate",
        SPO,
        "--demand",
        &p,
        "--demand-column",
        "population",
        "--candidates",
        &p,
        "--model",
        "p_median",
        "--n-facilities",
        "2",
        "--max-trip-duration",
        "60",
        "-q",
    ]));
    let lines: Vec<&str> = median.lines().collect();
    assert!(lines[1].starts_with("89a8100c027ffff,") && lines[2].starts_with("89a8100c03bffff,"));
    assert!(lines[2].ends_with(",446711"), "{median}");

    // schools of 3,000 places: four more at the same site
    let mut args = base.to_vec();
    let at = args.len() - 3;
    args[at] = "4";
    args.extend(["--capacity", "3000", "-q"]);
    let full = ok(&run(&args));
    assert_eq!(full.lines().count(), 1 + 4, "{full}");
    assert!(full
        .lines()
        .skip(1)
        .all(|l| l.starts_with("89a8100c00fffff,")));
    assert!(
        full.lines().last().unwrap().ends_with(",4,3000,28623"),
        "{full}"
    );
    args.extend(["--table", "candidates"]);
    let c = ok(&run(&args));
    assert!(c.starts_with("id,lon,lat,potential,chosen,units\n"));
    assert_eq!(c.lines().filter(|l| l.ends_with(",true,4")).count(), 1);
    let at = args.len() - 1;
    args[at] = "flows";
    let f = ok(&run(&args));
    assert!(f.starts_with("demand_id,facility_id,served\n"));
    let total: f64 = f
        .lines()
        .skip(1)
        .map(|l| l.rsplit(',').next().unwrap().parse::<f64>().unwrap())
        .sum();
    assert_eq!(total, 28623.0);

    // the fewest sites for 90% of the residents within 10 minutes
    let part = ok(&run(&[
        "locate",
        SPO,
        "--demand",
        &p,
        "--demand-column",
        "population",
        "--candidates",
        &p,
        "--model",
        "set_cover",
        "--cutoff",
        "10",
        "--coverage",
        "0.9",
        "-q",
    ]));
    assert_eq!(part.lines().count(), 1 + 4, "{part}");
    assert!(part.lines().last().unwrap().ends_with(",43759"), "{part}");

    let f = ok(&run(&[
        "catchment",
        SPO,
        "--demand",
        &p,
        "--demand-column",
        "population",
        "--supply",
        &schools,
        "--supply-column",
        "schools",
        "--cutoff",
        "20",
        "-q",
    ]));
    let lines: Vec<&str> = f.lines().collect();
    assert_eq!(lines[0], "id,lon,lat,demand,accessibility");
    assert_eq!(lines.len(), 1 + 27);
    assert!(
        lines[1].ends_with(",0.00004538646575591159"),
        "{}",
        lines[1]
    );
    let s = ok(&run(&[
        "catchment",
        SPO,
        "--demand",
        &p,
        "--demand-column",
        "population",
        "--supply",
        &schools,
        "--cutoff",
        "20",
        "--table",
        "supply",
        "-q",
    ]));
    assert!(s.starts_with("id,lon,lat,supply,catchment_demand,ratio\n"));
    assert!(s.lines().nth(1).unwrap().contains(",1,22033,"), "{s}");

    // bad arguments: status 2, no panic
    let bad = |extra: &[&str], needle: &str| {
        let mut args = vec!["locate", SPO, "--demand", &p, "--candidates", &others];
        args.extend(extra);
        fails(&run(&args), 2, needle);
    };
    bad(&[], "--cutoff is required");
    bad(&["--model", "median", "--cutoff", "5"], "--model must be");
    bad(
        &["--model", "p_center", "--cutoff", "5"],
        "--cutoff must not be given",
    );
    bad(
        &["--cutoff", "5", "--n-facilities", "0"],
        "n_facilities must be at least 1",
    );
    bad(
        &["--cutoff", "5", "--n-facilities", "22"],
        "only 21 candidate sites",
    );
    fails(
        &run(&[
            "locate",
            SPO,
            "--demand",
            &p,
            "--candidates",
            &p,
            "--existing",
            &schools,
            "--cutoff",
            "5",
        ]),
        1,
        "share the id",
    );
    fails(
        &run(&["catchment", SPO, "--demand", &p, "--supply", &schools]),
        2,
        "--cutoff is required",
    );
}

/// A file of the test directory with this text.
fn file(name: &str, text: &str) -> String {
    let f = tmp(name);
    std::fs::write(&f, text).unwrap();
    f.to_str().unwrap().to_string()
}

/// The sample points without their coordinates: `id` and the other columns.
fn without_coords(path: &str, name: &str) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    let header: Vec<&str> = text.lines().next().unwrap().split(',').collect();
    let keep: Vec<usize> = (0..header.len())
        .filter(|&k| header[k] != "lon" && header[k] != "lat")
        .collect();
    let lines: Vec<String> = text
        .lines()
        .map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            keep.iter().map(|&k| f[k]).collect::<Vec<_>>().join(",")
        })
        .collect();
    file(name, &(lines.join("\n") + "\n"))
}

/// The tests of the commands that need no network still read the sample
/// points: without them (a crate outside the repository) they are skipped.
fn no_sample() -> bool {
    let absent = !std::path::Path::new(&points()).exists();
    if absent {
        eprintln!("skipped: the sample points are not there");
    }
    absent
}

#[test]
fn distance_is_the_core_s() {
    if no_sample() {
        return;
    }
    let p = points();
    let schools = school_points(true);
    // the pairs the core gives for the same points
    let read = |path: &str| -> (Vec<String>, Vec<(f64, f64)>) {
        let text = std::fs::read_to_string(path).unwrap();
        text.lines()
            .skip(1)
            .map(|l| {
                let f: Vec<&str> = l.split(',').collect();
                (
                    f[0].to_string(),
                    (f[1].parse::<f64>().unwrap(), f[2].parse::<f64>().unwrap()),
                )
            })
            .unzip()
    };
    let ((from_ids, from), (to_ids, to)) = (read(&schools), read(&p));
    let pairs =
        peabiru_core::distance_pairs(&from, &to, 750.5, &peabiru_core::CancelToken::default())
            .unwrap();
    let mut want = String::from("from_id,to_id,distance\n");
    for ((&i, &j), metres) in pairs.from.iter().zip(&pairs.to).zip(&pairs.metres) {
        want.push_str(&format!(
            "{},{},{metres}\n",
            from_ids[i as usize], to_ids[j as usize]
        ));
    }
    assert!(pairs.from.len() > 6);
    let args = [
        "distance",
        "--origins",
        &schools,
        "--destinations",
        &p,
        "--max-distance",
        "750.5",
    ];
    let out = run(&args);
    assert_eq!(ok(&out), want);
    assert!(String::from_utf8_lossy(&out.stderr).contains("6 origins, 27 destinations"));
    // the destinations default to the origins, and a pair at 0 m is a pair
    let own = ok(&run(&[
        "distance",
        "--origins",
        &schools,
        "--max-distance",
        "0",
        "-q",
    ]));
    assert_eq!(own.lines().count(), 1 + 6);
    assert!(own.lines().skip(1).all(|l| l.ends_with(",0")));

    fails(&run(&["distance", "--origins", &p]), 2, "--max-distance");
    for bad in ["-1", "Inf", "far"] {
        fails(
            &run(&["distance", "--origins", &p, "--max-distance", bad]),
            2,
            "--max-distance must be",
        );
    }
    let off = file("off.csv", "id,lon,lat\na,-46.6,-23.5\nb,-46.6,-93\n");
    fails(
        &run(&["distance", "--origins", &off, "--max-distance", "10"]),
        1,
        "off.csv:3: point \"b\" has no valid coordinates",
    );
    let twice = file("twice.csv", "id,lon,lat\na,-46.6,-23.5\na,-46.6,-23.6\n");
    fails(
        &run(&["distance", "--origins", &twice, "--max-distance", "10"]),
        1,
        "duplicated ids",
    );
}

#[test]
fn travel_times_from_a_table() {
    let p = points();
    let (schools, others) = (school_points(true), school_points(false));
    let ttm = tmp("walk12.csv");
    let ttm = ttm.to_str().unwrap();
    ok(&run(&[
        "matrix",
        SPO,
        "--origins",
        &p,
        "--mode",
        "WALK",
        "--max-trip-duration",
        "12",
        "-q",
        "-o",
        ttm,
    ]));
    let model = [
        "--demand",
        &p,
        "--demand-column",
        "population",
        "--candidates",
        &others,
        "--existing",
        &schools,
        "--n-facilities",
        "2",
        "--cutoff",
        "12",
        "-q",
    ];
    // the table gives what the command gives when it routes by itself
    for table in ["sites", "candidates", "demand"] {
        let mut routed = vec!["locate", SPO];
        routed.extend(model);
        routed.extend(["--table", table]);
        let mut read = vec!["locate", "--travel-times", ttm];
        read.extend(model);
        read.extend(["--table", table]);
        let (a, b) = (ok(&run(&routed)), ok(&run(&read)));
        assert!(a.lines().count() > 2);
        assert_eq!(a, b, "--table {table}");
    }
    // from the demand points to the facilities, as the command routes them
    // (with more origins than destinations a walking matrix is routed
    // from the destinations, and the two directions can differ)
    let to_schools = tmp("walk12-schools.csv");
    let to_schools = to_schools.to_str().unwrap();
    ok(&run(&[
        "matrix",
        SPO,
        "--origins",
        &p,
        "--destinations",
        &schools,
        "--max-trip-duration",
        "12",
        "-q",
        "-o",
        to_schools,
    ]));
    let supply = ["--supply", &schools, "--supply-column", "schools"];
    for table in ["demand", "supply"] {
        let rest = [
            "--demand",
            &p,
            "--demand-column",
            "population",
            "--cutoff",
            "12",
            "-q",
            "--table",
            table,
        ];
        let mut routed = vec!["catchment", SPO];
        routed.extend(supply);
        routed.extend(rest);
        let mut read = vec!["catchment", "--travel-times", to_schools];
        read.extend(supply);
        read.extend(rest);
        assert_eq!(ok(&run(&routed)), ok(&run(&read)), "--table {table}");
    }

    // the points need only their id: the tables then have no lon and lat
    let (p_ids, o_ids, s_ids) = (
        without_coords(&p, "points-ids.csv"),
        without_coords(&others, "others-ids.csv"),
        without_coords(&schools, "schools-ids.csv"),
    );
    let ids = [
        "locate",
        "--travel-times",
        ttm,
        "--demand",
        &p_ids,
        "--demand-column",
        "population",
        "--candidates",
        &o_ids,
        "--existing",
        &s_ids,
        "--n-facilities",
        "2",
        "--cutoff",
        "12",
        "-q",
    ];
    let sites = ok(&run(&ids));
    assert_eq!(
        sites,
        "id,order,marginal,cumulative\n89a8100c03bffff,1,5658,43534\n89a8100c383ffff,2,2683,46217\n"
    );
    let mut args = ids.to_vec();
    args.extend(["--table", "demand"]);
    assert!(ok(&run(&args)).starts_with("id,demand,facility_id,travel_time,covered\n"));
    fails(
        &run(&[
            "locate",
            SPO,
            "--demand",
            &p_ids,
            "--candidates",
            &o_ids,
            "--cutoff",
            "12",
        ]),
        1,
        "no 'lon' column",
    );

    // a table of distances, from `peabiru distance`
    let near = tmp("near.csv");
    let near = near.to_str().unwrap();
    ok(&run(&[
        "distance",
        "--origins",
        &p,
        "--max-distance",
        "800",
        "-q",
        "-o",
        near,
    ]));
    let by_distance = ok(&run(&[
        "locate",
        "--travel-times",
        near,
        "--demand",
        &p_ids,
        "--demand-column",
        "population",
        "--candidates",
        &p_ids,
        "--n-facilities",
        "2",
        "--cutoff",
        "800",
        "-q",
    ]));
    assert_eq!(by_distance.lines().count(), 1 + 2, "{by_distance}");

    // a capacity per site: the same number in a column is the number
    let with_places = |path: &str, name: &str, places: &str| {
        let text = std::fs::read_to_string(path).unwrap();
        let lines: Vec<String> = text
            .lines()
            .enumerate()
            .map(|(k, l)| format!("{l},{}", if k == 0 { "places" } else { places }))
            .collect();
        file(name, &(lines.join("\n") + "\n"))
    };
    let (o_cap, s_cap) = (
        with_places(&others, "others-places.csv", "3000"),
        with_places(&schools, "schools-places.csv", "3000"),
    );
    for table in ["sites", "candidates", "demand", "flows"] {
        let run_with = |candidates: &str, existing: &str, capacity: &str| {
            ok(&run(&[
                "locate",
                "--travel-times",
                ttm,
                "--demand",
                &p,
                "--demand-column",
                "population",
                "--candidates",
                candidates,
                "--existing",
                existing,
                "--n-facilities",
                "4",
                "--cutoff",
                "12",
                "--capacity",
                capacity,
                "--table",
                table,
                "-q",
            ]))
        };
        let number = run_with(&others, &schools, "3000");
        assert!(number.lines().count() > 4);
        assert_eq!(number, run_with(&o_cap, &s_cap, "places"), "{table}");
    }
    let none = with_places(&others, "others-no-places.csv", "0");
    let capacity = |candidates: &str, existing: &str| {
        run(&[
            "locate",
            "--travel-times",
            ttm,
            "--demand",
            &p,
            "--candidates",
            candidates,
            "--existing",
            existing,
            "--cutoff",
            "12",
            "--capacity",
            "places",
        ])
    };
    fails(
        &capacity(&none, &s_cap),
        1,
        "others-no-places.csv:2: places must be greater than 0",
    );
    fails(&capacity(&o_cap, &schools), 1, "no 'places' column");

    // a table and a network, or routing options, or neither: status 2
    let table = ["--demand", &p, "--candidates", &others, "--cutoff", "12"];
    let bad = |first: &[&str], extra: &[&str], needle: &str| {
        let mut args = first.to_vec();
        args.extend(table);
        args.extend(extra);
        fails(&run(&args), 2, needle);
    };
    bad(
        &["locate", SPO, "--travel-times", ttm],
        &[],
        "cannot be used with",
    );
    for option in [
        ["--mode", "WALK"],
        ["--departure", "2019-05-13T14:00"],
        ["--max-trip-duration", "30"],
        ["--walk-speed", "4"],
        ["--street-engine", "search"],
        ["--carspeed-scale", "0.8"],
    ] {
        bad(
            &["locate", "--travel-times", ttm],
            &option,
            &format!(
                "'--travel-times <FILE.csv>' cannot be used with '{}",
                option[0]
            ),
        );
    }
    bad(
        &["locate"],
        &[],
        "a NETWORK to route on, or a table of --travel-times",
    );
    let catchment = ["--demand", &p, "--supply", &schools, "--cutoff", "12"];
    let mut args = vec!["catchment"];
    args.extend(catchment);
    fails(
        &run(&args),
        2,
        "a NETWORK to route on, or a table of --travel-times",
    );
    let mut args = vec!["catchment", "--travel-times", ttm, "--threads", "2"];
    args.extend(catchment);
    fails(
        &run(&args),
        2,
        "--threads must not be given with --travel-times",
    );
    let mut args = vec!["catchment", "--travel-times", ttm, "--time-window", "5"];
    args.extend(catchment);
    fails(&run(&args), 2, "cannot be used with '--time-window");

    // tables that cannot be used: status 1
    let unusable = |name: &str, text: &str, extra: &[&str], needle: &str| {
        let f = file(name, text);
        let mut args = vec!["locate", "--travel-times", &f];
        args.extend(table);
        args.extend(extra);
        fails(&run(&args), 1, needle);
    };
    unusable(
        "no-time.csv",
        "from_id,to_id,minutes\na,b,3\n",
        &[],
        "from_id, to_id and travel_time_p50 (or travel_time, or distance); missing: travel_time_p50",
    );
    unusable(
        "p75.csv",
        "from_id,travel_time_p50\na,3\n",
        &["--percentile", "75"],
        "missing: to_id, travel_time_p75",
    );
    unusable(
        "strangers.csv",
        "from_id,to_id,travel_time\na,b,3\n",
        &[],
        "no row joins a demand point (from_id) to a site (to_id)",
    );
    unusable(
        "text.csv",
        "from_id,to_id,travel_time\n89a8100c00fffff,89a8100c007ffff,soon\n",
        &[],
        "text.csv:2: travel_time 'soon' is not a number",
    );
    unusable(
        "twice-pair.csv",
        "from_id,to_id,travel_time\n89a8100c00fffff,89a8100c007ffff,3\n89a8100c00fffff,89a8100c007ffff,4\n",
        &[],
        "twice-pair.csv: ",
    );
    // travel_time_pXX of the percentile wins over travel_time, and an
    // empty time is a pair that is not reached
    let both = file(
        "both.csv",
        "from_id,to_id,travel_time,travel_time_p75\n\
         89a8100c00fffff,89a8100c007ffff,50,3\n\
         89a8100c007ffff,89a8100c007ffff,2,\n\
         89a8100c077ffff,89a8100c007ffff,2,NA\n\
         elsewhere,89a8100c007ffff,1,1\n",
    );
    let one = file("one.csv", "id\n89a8100c007ffff\n");
    let d = ok(&run(&[
        "locate",
        "--travel-times",
        &both,
        "--demand",
        &p_ids,
        "--candidates",
        &one,
        "--cutoff",
        "12",
        "--percentile",
        "75",
        "--table",
        "demand",
        "-q",
    ]));
    assert_eq!(d.lines().filter(|l| l.ends_with(",true")).count(), 1, "{d}");
    assert!(
        d.contains("89a8100c00fffff,1,89a8100c007ffff,3,true\n"),
        "{d}"
    );
}

#[test]
fn allocate_shares_a_budget() {
    let curves = file(
        "curves.csv",
        "group,marginal\nnorth,500\nnorth,200\nnorth,50\nsouth,400\nsouth,300\n",
    );
    let groups = file(
        "groups.csv",
        "group,covered,total,weight,tier,open\nnorth,1000,2000,1,0,TRUE\nsouth,0,1000,2,1,false\n\
         west,10,40,1,1,true\n",
    );
    let base = ["allocate", "--curves", &curves, "--budget", "3", "-q"];
    let with = |extra: &[&str]| {
        let mut args = base.to_vec();
        args.extend(extra);
        ok(&run(&args))
    };
    // the second column of the steps: who gets each facility
    let order = |steps: &str| -> Vec<String> {
        steps
            .lines()
            .skip(1)
            .map(|l| l.split(',').nth(1).unwrap().to_string())
            .collect()
    };
    let g = ["--groups", &groups];
    let plain = with(&[]);
    assert_eq!(
        plain,
        "order,group,marginal,covered,lowest_share\n1,north,500,500,\n2,south,400,900,\n\
         3,south,300,1200,\n"
    );
    assert_eq!(
        with(&["--table", "groups"]),
        "group,units,gained,covered,share,priority\nnorth,1,500,500,,1\nsouth,2,700,700,,2\n"
    );
    assert_eq!(
        with(&[g[0], g[1]]),
        "order,group,marginal,covered,lowest_share\n1,north,500,1510,0\n2,south,400,1910,0.25\n\
         3,south,300,2210,0.25\n"
    );
    assert_eq!(
        order(&with(&[g[0], g[1], "--criterion", "maximin"])),
        ["south", "south", "north"]
    );
    assert_eq!(
        order(&with(&[g[0], g[1], "--weights", "weight"])),
        ["south", "south", "north"]
    );
    assert_eq!(
        order(&with(&[g[0], g[1], "--tiers", "tier"])),
        ["north", "north", "north"]
    );
    assert_eq!(
        with(&[g[0], g[1], "--eligible", "open", "--table", "groups"]),
        "group,units,gained,covered,share,priority\nnorth,3,750,1750,0.875,1\nsouth,0,0,0,0,\n\
         west,0,0,10,0.25,\n"
    );
    // the rows of a group in the order of the column `order`
    let shuffled = file(
        "shuffled.csv",
        "order,group,marginal\n2,south,300\n3,north,50\n1,south,400\n2,north,200\n1,north,500\n",
    );
    assert_eq!(
        ok(&run(&[
            "allocate", "--curves", &shuffled, "--budget", "3", "-q"
        ])),
        plain
    );
    // what the core gives, with every rule at once
    let (north, south) = ([500.0, 200.0, 50.0], [400.0, 300.0]);
    let list = [
        peabiru_core::BudgetGroup {
            marginal: &north,
            covered: 1000.0,
            total: 2000.0,
        },
        peabiru_core::BudgetGroup {
            marginal: &south,
            covered: 0.0,
            total: 1000.0,
        },
        peabiru_core::BudgetGroup {
            marginal: &[],
            covered: 10.0,
            total: 40.0,
        },
    ];
    let mut rules = peabiru_core::BudgetRules::default();
    rules.weights = Some(&[1.0, 2.0, 1.0]);
    rules.tiers = Some(&[0, 1, 1]);
    let r = peabiru_core::allocate_budget_with(
        &list,
        4,
        peabiru_core::BudgetCriterion::Maximin,
        &rules,
    )
    .unwrap();
    let mut want = String::from("order,group,marginal,covered,lowest_share\n");
    for (k, &g) in r.group.iter().enumerate() {
        want.push_str(&format!(
            "{},{},{},{},{}\n",
            k + 1,
            ["north", "south", "west"][g],
            r.gain[k],
            r.covered[k],
            r.lowest_share[k]
        ));
    }
    assert_eq!(r.group.len(), 4);
    let out = run(&[
        "allocate",
        "--curves",
        &curves,
        "--groups",
        &groups,
        "--budget",
        "4",
        "--criterion",
        "maximin",
        "--weights",
        "weight",
        "--tiers",
        "tier",
    ]);
    assert_eq!(ok(&out), want);
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("maximin: 4 of 4 facilities given to 2 of 3 groups"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // bad arguments: status 2
    let bad = |extra: &[&str], needle: &str| {
        let mut args = vec!["allocate", "--curves", &curves];
        args.extend(extra);
        fails(&run(&args), 2, needle);
    };
    bad(&[], "--budget");
    bad(&["--budget", "0"], "--budget must be a whole number from 1");
    bad(
        &["--budget", "2", "--criterion", "fair"],
        "--criterion must be utilitarian or maximin",
    );
    bad(
        &["--budget", "2", "--criterion", "maximin"],
        "--groups is required with --criterion maximin",
    );
    bad(
        &["--budget", "2", "--tiers", "tier"],
        "--tiers names a column of --groups",
    );
    // tables that cannot be used: status 1
    let unusable = |curves: &str, groups: Option<&str>, extra: &[&str], needle: &str| {
        let mut args = vec!["allocate", "--curves", curves, "--budget", "2"];
        if let Some(g) = groups {
            args.extend(["--groups", g]);
        }
        args.extend(extra);
        fails(&run(&args), 1, needle);
    };
    let rising = file("rising.csv", "group,marginal\na,5\na,6\n");
    unusable(
        &rising,
        None,
        &[],
        "in group \"a\" a facility adds 6 after one that adds 5",
    );
    let negative = file("negative.csv", "group,marginal\na,5\na,-1\n");
    unusable(
        &negative,
        None,
        &[],
        "negative.csv:3: marginal must be finite and not negative",
    );
    let empty = file("empty-gain.csv", "group,marginal\na,5\na,\n");
    unusable(&empty, None, &[], "empty-gain.csv:3: marginal is missing");
    let east = file("east.csv", "group,marginal\neast,5\n");
    unusable(&east, Some(&groups), &[], "does not: \"east\"");
    unusable(
        &curves,
        Some(&groups),
        &["--weights", "urgency"],
        "no 'urgency' column",
    );
    unusable(
        &curves,
        Some(&groups),
        &["--eligible", "tier"],
        "groups.csv:2: tier must be true or false, got '0'",
    );
    unusable(
        &curves,
        Some(&groups),
        &["--weights", "covered"],
        "groups.csv:3: covered must be finite and greater than 0, got '0'",
    );
    unusable(
        &curves,
        Some(&groups),
        &["--tiers", "open"],
        "groups.csv:2: open 'TRUE' is not a number",
    );
    let repeated = file("repeated.csv", "group,total\na,5\na,6\n");
    unusable(
        &rising,
        Some(&repeated),
        &[],
        "must not be duplicated (\"a\")",
    );
    let no_total = file("no-total.csv", "group,covered\na,5\n");
    unusable(&rising, Some(&no_total), &[], "no 'total' column");
}

#[test]
fn a_saved_network_stands_for_its_directory() {
    let file = tmp("spo.network");
    let file = file.to_str().unwrap();
    let built = run(&["build", SPO, "--save-network", file]);
    let info = ok(&built);
    assert!(String::from_utf8_lossy(&built.stderr).contains("network saved in"));
    let size = std::fs::metadata(file).unwrap().len();
    assert!(size > 100_000, "{size} bytes");

    // the same answers from the file as from the directory
    let read = run(&["info", file]);
    assert!(String::from_utf8_lossy(&read.stderr).contains("network read:"));
    let lines = |s: &str| -> Vec<String> {
        s.lines()
            .filter(|l| !l.starts_with("network:"))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(lines(&ok(&read)), lines(&info));
    for mode in ["WALK", "WALK,TRANSIT"] {
        let args = |net| {
            let mut a = vec!["matrix", net, "--origins"];
            let pts: &'static str = Box::leak(points().into_boxed_str());
            a.extend([pts, "--mode", mode, "--threads", "2", "-q"]);
            a.extend(["--departure", "2019-05-13T14:00", "--seed", "7"]);
            a
        };
        let from_dir = ok(&run(&args(SPO)));
        assert!(from_dir.lines().count() > 100);
        assert_eq!(ok(&run(&args(file))), from_dir, "{mode}");
    }
    // saved again from the file: the same bytes
    let again = tmp("spo-again.network");
    ok(&run(&[
        "info",
        file,
        "--save-network",
        again.to_str().unwrap(),
        "-q",
    ]));
    assert_eq!(std::fs::read(&again).unwrap(), std::fs::read(file).unwrap());

    // what a saved network cannot take, and files that are not one
    fails(
        &run(&["info", file, "--elevation", "NONE"]),
        2,
        "--elevation goes with a network that is built",
    );
    fails(
        &run(&["info", file, "--gtfs", "x.zip"]),
        2,
        "--gtfs goes with",
    );
    fails(
        &run(&["info", file, "--gtfs-errors"]),
        1,
        "does not keep its GTFS feeds",
    );
    let bytes = std::fs::read(file).unwrap();
    let cut = tmp("cut.network");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    fails(
        &run(&["info", cut.to_str().unwrap()]),
        1,
        "the saved network is incomplete",
    );
    let mut newer = bytes.clone();
    newer[8] = 5;
    std::fs::write(&cut, &newer).unwrap();
    fails(
        &run(&["info", cut.to_str().unwrap()]),
        1,
        "reads formats 1 to 4 only: build the network again",
    );
    fails(
        &run(&["info", SPO, "--save-network", "/no/such/dir/x.network"]),
        1,
        "/no/such/dir/x.network",
    );
}

/// Driving directions, as CSV and as GeoJSON, that take the time of the car
/// itinerary but for that between the points and the streets, between points
/// that meet no one-way street; refused on a network without street names.
#[test]
fn directions_of_a_car_trip() {
    let od = |name: &str, row: &str| file(name, &format!("id,lon,lat\n{row}\n"));
    let o = od("way-o.csv", "a,-46.6288744,-23.5532451");
    let d = od(
        "way-d.csv",
        "b,-46.6378178,-23.5451540\nc,-46.6288744,-23.5532451",
    );
    let call = |command: &str, extra: &[&str]| {
        let mut a = vec![command, SPO, "--origins", &o, "--destinations", &d, "-q"];
        a.extend(extra);
        run(&a)
    };
    let named = ["--street-names", "--walk-speed", "5"];
    let with = |extra: &[&str]| call("directions", &[&named, extra].concat());
    let csv = ok(&with(&["--drop-geometry"]));
    let rows: Vec<Vec<&str>> = csv.lines().map(|l| l.split(',').collect()).collect();
    assert_eq!(
        rows[0].join(","),
        "from_id,to_id,step,type,modifier,exit,name,ref,destination,destination_ref,\
         junction_ref,distance,duration,bearing_before,bearing_after,lon,lat"
    );
    let trip: Vec<_> = rows.iter().filter(|r| r[1] == "b").collect();
    assert!(trip.len() > 4, "{csv}");
    let (first, last) = (trip[0], trip[trip.len() - 1]);
    assert_eq!((first[2], first[3], first[13]), ("1", "depart", ""));
    assert_eq!((last[3], last[11], last[14]), ("arrive", "0", ""));
    assert!(trip
        .iter()
        .any(|r| r[3] == "turn" && !r[4].is_empty() && !r[6].is_empty()));
    let seconds: i32 = trip.iter().map(|r| r[12].parse::<i32>().unwrap()).sum();
    let its = ok(&call(
        "itineraries",
        &["--mode", "CAR", "--walk-speed", "5", "--drop-geometry"],
    ));
    let minutes: f64 = its
        .lines()
        .nth(1)
        .unwrap()
        .split(',')
        .nth(8)
        .unwrap()
        .parse()
        .unwrap();
    // on foot from `a` to its street, and from that of `b` to it
    let snap = |points: &str| {
        let found = ok(&run(&[
            "snap", SPO, "--points", points, "--mode", "CAR", "-q",
        ]));
        let row: Vec<&str> = found.lines().nth(1).unwrap().split(',').collect();
        (row[5].parse::<f64>().unwrap() / (5.0 / 3.6)) as i32
    };
    let off = snap(&o) + snap(&d);
    assert_eq!(off, 6);
    assert!(
        (f64::from(seconds + off) / 60.0 - minutes).abs() <= 0.051,
        "{seconds} s, {minutes} min"
    );

    let lines = ok(&with(&[]));
    assert!(lines.lines().next().unwrap().ends_with(",lat,geometry"));
    assert_eq!(lines.matches("LINESTRING (").count(), rows.len() - 1);
    let gj: serde_json::Value = serde_json::from_str(&ok(&with(&["--format", "geojson"]))).unwrap();
    let features = gj["features"].as_array().unwrap();
    assert_eq!(features.len(), rows.len() - 1);
    assert_eq!(features[0]["properties"]["type"], "depart");
    assert!(features[0]["properties"]["bearing_before"].is_null());
    assert_eq!(features[0]["geometry"]["type"], "LineString");

    fails(&call("directions", &[]), 2, "build it with --street-names");

    // the steps of OSRM's route answer, a line per pair
    let osrm = |extra: &[&str]| -> Vec<serde_json::Value> {
        let text = ok(&with(&[&["--format", "osrm"], extra].concat()));
        assert!(text.ends_with('\n'));
        let lines = text.lines();
        lines.map(|l| serde_json::from_str(l).unwrap()).collect()
    };
    let lines = osrm(&["--geometry", "geojson", "--driving-side", "left"]);
    assert_eq!(lines.len(), 2);
    assert_eq!(
        (&lines[0]["from_id"], &lines[0]["to_id"]),
        (&"a".into(), &"b".into())
    );
    let route = &lines[0]["osrm"]["routes"][0];
    assert_eq!(lines[0]["osrm"]["code"], "Ok");
    assert_eq!(route["duration"], seconds);
    let steps = route["legs"][0]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), trip.len());
    for (step, row) in steps.iter().zip(&trip) {
        assert_eq!(step["maneuver"]["type"], row[3]);
        assert_eq!(step["name"], row[6]);
        assert_eq!(step["distance"].to_string(), row[11]);
        assert_eq!(step["driving_side"], "left");
        assert_eq!(step["geometry"]["type"], "LineString");
    }
    let plain = osrm(&[]);
    assert!(plain[0]["osrm"]["routes"][0]["geometry"].is_string());
    assert_eq!(
        plain,
        osrm(&["--geometry", "polyline6", "--driving-side", "right"])
    );
    // the limit is of the seconds driven, however slow the walk to the
    // streets, and that of the itinerary of the time from point to point
    let limit = ((seconds + 59) / 60).to_string();
    let limits = ["--drop-geometry", "--max-trip-duration", &limit];
    let slow = [&limits[..], &["--walk-speed", "0.05"]].concat();
    let directions =
        |extra: &[&str]| ok(&call("directions", &[&["--street-names"], extra].concat()));
    assert_eq!(directions(&slow), csv);
    let less = ((seconds - 1) / 60).to_string();
    let less = directions(&["--drop-geometry", "--max-trip-duration", &less]);
    assert!(
        !less.contains("\na,b,") && less.contains("\na,c,"),
        "{less}"
    );
    let its = ok(&call(
        "itineraries",
        &[&["--mode", "CAR"], &slow[..]].concat(),
    ));
    assert!(!its.contains("\na,b,"), "{its}");

    let none = osrm(&["--max-car-time", "1"]);
    assert_eq!(none[0]["osrm"]["code"], "NoRoute");
    assert!(none[0]["osrm"].get("routes").is_none());
    fails(
        &with(&["--geometry", "polyline"]),
        2,
        "--geometry goes with --format osrm",
    );
    fails(
        &with(&["--driving-side", "left"]),
        2,
        "--driving-side goes with --format osrm",
    );
    fails(
        &with(&["--format", "osrm", "--drop-geometry"]),
        2,
        "--format osrm needs the lines",
    );
}

/// Map matching of the line of a car trip, from every kind of file: the
/// edges and the directions of the trip come back. (Its ends meet no one-way
/// street, for the directions to be of the same trip.)
#[test]
fn a_trip_matched_to_the_streets() {
    let o = file("match-o.csv", "id,lon,lat\na,-46.6288744,-23.5532451\n");
    let d = file("match-d.csv", "id,lon,lat\nb,-46.6378178,-23.5451540\n");
    let od = [SPO, "--origins", &o, "--destinations", &d, "-q"];
    let trip = ok(&run(&[
        &["itineraries"][..],
        &od,
        &["--mode", "CAR", "--osm-link-ids", "--format", "geojson"],
    ]
    .concat()));
    let trip: serde_json::Value = serde_json::from_str(&trip).unwrap();
    let edges = trip["features"][0]["properties"]["edge_id_list"].clone();
    let line = &trip["features"][0]["geometry"]["coordinates"];
    let line: Vec<(f64, f64)> = line
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))
        .collect();

    // the same line four times over
    let each = |f: &dyn Fn(&(f64, f64)) -> String, sep: &str| {
        line.iter().map(f).collect::<Vec<_>>().join(sep)
    };
    let gpx = each(&|(x, y)| format!(r#"<trkpt lat="{y}" lon="{x}"/>"#), "\n");
    let gpx = format!("<gpx><trk><name>ride</name><trkseg>{gpx}</trkseg></trk></gpx>");
    let kml = each(&|(x, y)| format!("{x},{y},0"), " ");
    let kml = format!(
        "<kml><Placemark><name>ride</name><LineString><coordinates>{kml}</coordinates>\
         </LineString></Placemark></kml>"
    );
    let json = each(&|(x, y)| format!("[{x},{y}]"), ",");
    let json = format!(
        r#"{{"type":"Feature","properties":{{"name":"ride"}},"geometry":{{"type":"LineString","coordinates":[{json}]}}}}"#
    );
    let csv = each(&|(x, y)| format!("ride,{x},{y}"), "\n");
    let csv = format!("trace_id,lon,lat\n{csv}\n");
    let files = [
        file("ride.gpx", &gpx),
        file("ride.kml", &kml),
        file("ride.geojson", &json),
        file("ride-points.csv", &csv),
    ];
    let with = |trace: &str, extra: &[&str]| {
        run(&[&["match", SPO, "--trace", trace, "-q"][..], extra].concat())
    };
    let route = ok(&with(&files[0], &["--format", "geojson"]));
    for f in &files[1..] {
        assert_eq!(ok(&with(f, &["--format", "geojson"])), route, "{f}");
    }
    let gj: serde_json::Value = serde_json::from_str(&route).unwrap();
    let features = gj["features"].as_array().unwrap();
    assert_eq!(features.len(), 1);
    let p = &features[0]["properties"];
    assert_eq!(
        (&p["trace_id"], &p["matched"]),
        (&"ride".into(), &true.into())
    );
    assert_eq!(p["edge_ids"], edges);
    assert_eq!(p["last_point"], line.len());
    assert_eq!(features[0]["geometry"]["type"], "LineString");

    let table = ok(&with(&files[0], &[]));
    assert!(table.starts_with(
        "trace_id,stretch,matched,first_point,last_point,distance,duration,edge_ids,geometry\n\
         ride,1,true,1,"
    ));
    assert!(table.contains("\"[") && table.contains("LINESTRING ("));
    let bare = ok(&with(&files[0], &["--drop-geometry", "--threads", "1"]));
    assert!(bare.lines().next().unwrap().ends_with(",edge_ids"));

    let points = ok(&with(&files[0], &["--table", "points"]));
    let mut rows = points.lines();
    assert_eq!(
        rows.next().unwrap(),
        "trace_id,point,lon,lat,matched,stretch,edge_id,osm_id,offset,distance,\
         matched_lon,matched_lat"
    );
    assert_eq!(rows.count(), line.len());
    let points = ok(&with(
        &files[0],
        &["--table", "points", "--format", "geojson"],
    ));
    let points: serde_json::Value = serde_json::from_str(&points).unwrap();
    assert_eq!(points["features"][3]["geometry"]["type"], "Point");

    // the maneuvers between the first and the last are those of the trip
    let named = ["--street-names", "--drop-geometry", "--table", "directions"];
    let told = ok(&with(&files[0], &named));
    let head = "trace_id,stretch,step,type,modifier,exit,name,ref,destination,destination_ref,\
                junction_ref,distance,duration,bearing_before,bearing_after,lon,lat";
    assert_eq!(told.lines().next().unwrap(), head);
    let directions = ok(&run(&[
        &["directions"][..],
        &od,
        &["--street-names", "--drop-geometry"],
    ]
    .concat()));
    let inner = |text: &str| -> Vec<String> {
        let rows: Vec<&str> = text.lines().skip(1).collect();
        let row = |r: &&str| {
            let fields: Vec<&str> = r.split(',').skip(2).collect();
            [&fields[..9], &fields[11..]].concat().join(",")
        };
        rows[1..rows.len() - 1].iter().map(row).collect()
    };
    assert!(inner(&told).len() > 3);
    assert_eq!(inner(&told), inner(&directions));

    let osrm = ok(&with(
        &files[0],
        &[
            "--street-names",
            "--format",
            "osrm",
            "--geometry",
            "geojson",
        ],
    ));
    let osrm: serde_json::Value = serde_json::from_str(&osrm).unwrap();
    assert_eq!(osrm["trace_id"], "ride");
    let osrm = &osrm["osrm"];
    assert_eq!(osrm["code"], "Ok");
    assert_eq!(osrm["matchings"][0]["duration"], p["duration"]);
    assert_eq!(osrm["tracepoints"].as_array().unwrap().len(), line.len());
    assert_eq!(osrm["tracepoints"][0]["waypoint_index"], 0);
}

/// Several traces, one of them on no street, and the ids they get.
#[test]
fn traces_that_are_on_no_street() {
    let csv = file(
        "two-traces.csv",
        "trace_id,lon,lat\nfar,-46.9,-23.9\non,-46.6296531,-23.5560147\nfar,-46.91,-23.9\n\
         on,-46.6330634,-23.5559732\n",
    );
    let o = run(&["match", SPO, "--trace", &csv, "--drop-geometry"]);
    let rows = ok(&o);
    assert!(rows.contains("\nfar,1,false,1,2,1016,,[]\n") && rows.contains("\non,1,true,1,2,"));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("1 trace(s) follow no street that a car may use: \"far\""));
    let osrm = [
        "match",
        SPO,
        "--trace",
        &csv,
        "--street-names",
        "--format",
        "osrm",
        "-q",
    ];
    let osrm = ok(&run(&osrm));
    assert!(osrm.starts_with(
        "{\"trace_id\":\"far\",\"osrm\":{\"code\":\"NoMatch\",\"message\":\"Could not match"
    ));

    let line = r#"{"type":"MultiLineString","coordinates":[[[-46.62965,-23.55601],[-46.63306,-23.55597]],[[-46.63306,-23.55597],[-46.62965,-23.55601]]]}"#;
    let json = format!(
        r#"{{"type":"FeatureCollection","features":[
        {{"type":"Feature","properties":{{"id":7}},"geometry":{line}}},
        {{"type":"Feature","properties":null,"geometry":{{"type":"Point","coordinates":[0,0]}}}},
        {{"type":"Feature","properties":{{}},"geometry":{{"type":"GeometryCollection","geometries":[{line}]}}}}]}}"#
    );
    let json = file("lines.json", &json);
    let o = run(&["match", SPO, "--trace", &json, "--drop-geometry"]);
    let rows = ok(&o);
    let ids: Vec<&str> = rows
        .lines()
        .skip(1)
        .map(|r| r.split(',').next().unwrap())
        .collect();
    assert_eq!(ids, ["7", "7/2", "2", "2/2"]);

    let line =
        r#"{"type":"LineString","coordinates":[[-46.62965,-23.55601],[-46.63306,-23.55597]]}"#;
    let feature = |own: &str, properties: &str| {
        format!(r#"{{"type":"Feature",{own}"properties":{properties},"geometry":{line}}}"#)
    };
    let features = [
        feature("", r#"{"name":"a","id":" ","trace_id":"b"}"#),
        feature(r#""id":"c","#, r#"{"name":"a"}"#),
        feature(r#""id":8,"#, r#"{"name":"a","id":9.0}"#),
        feature("", r#"{"name":"a","id":null}"#),
        feature("", r#"{"id":1.5}"#),
    ];
    let json = format!(
        r#"{{"type":"FeatureCollection","features":[{}]}}"#,
        features.join(",")
    );
    let json = file("ids.geojson", &json);
    let rows = ok(&run(&["match", SPO, "--trace", &json, "--drop-geometry"]));
    let ids: Vec<&str> = rows
        .lines()
        .skip(1)
        .map(|r| r.split(',').next().unwrap())
        .collect();
    assert_eq!(ids, ["b", "c", "9", "a", "1.5"]);
    assert!(String::from_utf8_lossy(&o.stderr).contains("other than lines are left out"));
}

#[test]
fn traces_and_options_that_are_refused() {
    let good = file(
        "good.csv",
        "lon,lat\n-46.62965,-23.55601\n-46.63306,-23.55597\n",
    );
    let with = |trace: &str, extra: &[&str]| {
        run(&[&["match", SPO, "--trace", trace, "-q"][..], extra].concat())
    };
    ok(&with(&good, &[]));
    for (extra, why) in [
        (&["--mode", "WALK"][..], "mode WALK is not supported"),
        (&["--mode", "BUS"], "--mode must be"),
        (&["--radius", "0"], "radius must be"),
        (&["--gps-accuracy", "x"], "--gps-accuracy must be a number"),
        (&["--table", "directions"], "build it with --street-names"),
        (&["--format", "osrm"], "build it with --street-names"),
        (
            &["--format", "osrm", "--table", "points"],
            "leave --table out",
        ),
        (&["--format", "osrm", "--drop-geometry"], "needs the lines"),
        (
            &["--geometry", "polyline"],
            "--geometry goes with --format osrm",
        ),
        (&["--driving-side", "left"], "--driving-side goes with"),
    ] {
        fails(&with(&good, extra), 2, why);
    }
    fails(&with("ride.fit", &[]), 2, "--trace must be a .gpx");
    for (name, text, why) in [
        (
            "bad.gpx",
            "<gpx><trk></gpx>",
            "bad.gpx: byte 11: </gpx> closes <trk>",
        ),
        ("bad.kml", "<kml/>", "there are no lines"),
        ("bad.kmz", "PK", "unzip it"),
        ("bad.geojson", "[1", "bad.geojson: byte 3: not JSON"),
        (
            "vrt.geojson",
            "<OGRVRTDataSource/>",
            "vrt.geojson: byte 1: not JSON",
        ),
        (
            "link.geojson",
            r#"{"type":"LineString","coordinates":[[1,2],[3,4]],"crs":{"type":"link","properties":{"href":"http://127.0.0.1:9/crs"}}}"#,
            "the crs is a link, which is not followed",
        ),
        (
            "bad.json",
            r#"{"type":"Point","coordinates":[1,2]}"#,
            "there are no lines",
        ),
        ("odd.json", r#"{"type":"Line"}"#, "no known type"),
        (
            "north.json",
            r#"{"type":"LineString","coordinates":[[1,2],[3,95]]}"#,
            "[3,95] is not a place",
        ),
        (
            "short.json",
            r#"{"type":"LineString","coordinates":[[1]]}"#,
            "bad coordinates",
        ),
        ("empty.csv", "lon,lat\n", "has no points"),
        ("none.csv", "id,lat\n1,2\n", "there is no column 'lon'"),
        (
            "comma.csv",
            "lon,lat\n-46,62,-23,55\n",
            "comma.csv: row 1 has 4 fields and the header 2 fields",
        ),
        (
            "gap.csv",
            "lon,lat\n1,2\n1,\n",
            "A coordinate is missing in row 2 of",
        ),
        (
            "out.csv",
            "lon,lat\n200,2\n",
            "out.csv: lon \"200\" of row 1 is not a longitude in degrees",
        ),
        (
            "noid.csv",
            "trace_id,lon,lat\n,1,2\n",
            "The trace_id is missing in row 1",
        ),
    ] {
        fails(&with(&file(name, text), &[]), 1, why);
    }
    fails(
        &with("no/such.gpx", &[]),
        1,
        "no/such.gpx: the file cannot be read",
    );
}

/// The directions the tests of the R, Python and JavaScript packages compare
/// theirs with (`spo_directions.csv` and `spo_directions.jsonl`, a copy in
/// each package): four pairs of the sample's points, which between them have
/// every kind of maneuver the sample has, the last to a place far from any
/// street. After a deliberate change, `PEABIRU_UPDATE_FIXTURES=1 cargo test
/// -p peabiru-cli` writes them again.
#[test]
fn directions_the_packages_compare_with() {
    let text = std::fs::read_to_string(points()).unwrap();
    let rows: Vec<Vec<&str>> = text
        .lines()
        .map(|l| l.trim().split(',').collect())
        .collect();
    let column = |name: &str| rows[0].iter().position(|c| *c == name).unwrap();
    let (id, lon, lat) = (column("id"), column("lon"), column("lat"));
    let csv = |name: &str, which: &[usize], more: &str| {
        let mut out = String::from("id,lon,lat\n");
        for &i in which {
            out += &format!("{},{},{}\n", rows[i][id], rows[i][lon], rows[i][lat]);
        }
        file(name, &(out + more))
    };
    let o = csv("fixture-o.csv", &[22, 14, 1, 1], "");
    let d = csv("fixture-d.csv", &[16, 5, 21], "far,-46.9,-23.9\n");
    let call = |extra: &[&str]| {
        let mut a = vec!["directions", SPO, "--street-names", "-q"];
        a.extend(["--origins", &o, "--destinations", &d]);
        a.extend(DEP);
        a.extend(extra);
        ok(&run(&a))
    };
    let table = call(&[]);
    let osrm = call(&["--format", "osrm"]);
    assert_eq!(osrm.lines().count(), 4);
    assert!(osrm.lines().last().unwrap().contains("NoRoute"));
    same_in_each_package(&[
        ("spo_directions.csv", &table),
        ("spo_directions.jsonl", &osrm),
    ]);
}

/// The files that the packages compare with are these, in each of them; with
/// `PEABIRU_UPDATE_FIXTURES` they are written first.
fn same_in_each_package(files: &[(&str, &String)]) {
    for dir in [
        "r/tests/testthat/fixtures",
        "python/tests/data",
        "js/tests/data",
    ] {
        for (name, now) in files {
            let path = format!("{}/../../{dir}/{name}", env!("CARGO_MANIFEST_DIR"));
            if std::env::var_os("PEABIRU_UPDATE_FIXTURES").is_some() {
                std::fs::write(&path, now).unwrap();
            }
            let kept = std::fs::read_to_string(&path).unwrap();
            assert!(kept.replace('\r', "") == **now, "{path} differs");
        }
    }
}

/// The same for map matching: the traces of `spo_ride.gpx` (a track of two
/// segments; one that leaves the streets and comes back; a route on no
/// street) as each table and as OSRM's match answer.
#[test]
fn matches_the_packages_compare_with() {
    let ride = format!(
        "{}/../../r/tests/testthat/fixtures/spo_ride.gpx",
        env!("CARGO_MANIFEST_DIR")
    );
    let call = |extra: &[&str]| {
        let args = ["match", SPO, "--street-names", "-q", "--trace", &ride];
        ok(&run(&[&args[..], extra].concat()))
    };
    let osrm = call(&["--format", "osrm"]);
    assert_eq!(osrm.lines().count(), 4);
    assert!(osrm.lines().last().unwrap().contains("NoMatch"));
    let route = call(&[]);
    assert_eq!(route.matches(",false,").count(), 2);
    same_in_each_package(&[
        (
            "spo_ride.gpx",
            &std::fs::read_to_string(&ride).unwrap().replace('\r', ""),
        ),
        ("spo_match_route.csv", &route),
        ("spo_match_points.csv", &call(&["--table", "points"])),
        (
            "spo_match_directions.csv",
            &call(&["--table", "directions"]),
        ),
        ("spo_match.jsonl", &osrm),
    ]);
}

/// The streets of a car itinerary, from the ids it writes: with their
/// names on a network that keeps them, saved or not, and a warning on one
/// that does not.
#[test]
fn street_edges_of_an_itinerary() {
    let od = |name: &str, row: &str| file(name, &format!("id,lon,lat\n{row}\n"));
    let o = od("street-o.csv", "a,-46.6290,-23.5563");
    let d = od("street-d.csv", "b,-46.6421,-23.5677");
    let trip = |net: &str, extra: &[&str]| {
        let mut a = vec!["itineraries", net, "--origins", &o, "--destinations", &d];
        a.extend(["--mode", "CAR", "--osm-link-ids", "-q"]);
        // the departure is a column, and now is another one in each run
        a.extend(["--departure", "2019-05-13T14:00"]);
        a.extend(extra);
        ok(&run(&a))
    };
    let trips = trip(SPO, &[]);
    assert_eq!(trip(SPO, &["--street-names"]), trips);
    // the last bracketed list of the only row
    let ids = &trips[trips.rfind('[').unwrap()..=trips.rfind(']').unwrap()];
    let n = ids.split(',').count();
    assert!(n > 10, "{trips}");

    let net = tmp("names.network");
    let net = net.to_str().unwrap();
    ok(&run(&[
        "build",
        SPO,
        "--street-names",
        "--save-network",
        net,
    ]));
    let table = |net: &str, extra: &[&str]| {
        let mut a = vec!["street-edges", net, "--edge-ids", ids];
        a.extend(extra);
        run(&a)
    };
    let from_file = table(net, &[]);
    let named = ok(&from_file);
    assert!(!String::from_utf8_lossy(&from_file.stderr).contains("warning"));
    assert_eq!(ok(&table(SPO, &["--street-names"])), named);
    assert_eq!(
        named.lines().next().unwrap(),
        "edge_id,osm_id,name,ref,destination,destination_ref,junction_ref,highway,class,\
         roundabout,ramp,length_m"
    );
    assert_eq!(named.lines().count(), n + 1);
    let column = |s: &str, k: usize| -> Vec<String> {
        s.lines()
            .skip(1)
            .map(|l| l.split(',').nth(k).unwrap().to_string())
            .collect()
    };
    let listed: Vec<String> = ids[1..ids.len() - 1]
        .split(", ")
        .map(str::to_string)
        .collect();
    assert_eq!(column(&named, 0), listed);
    assert!(column(&named, 2).iter().any(|name| !name.is_empty()));
    assert!(column(&named, 7).iter().all(|highway| !highway.is_empty()));

    let plain = table(SPO, &[]);
    let err = String::from_utf8_lossy(&plain.stderr).into_owned();
    assert!(err.contains("built without street names"), "{err}");
    let plain = ok(&plain);
    for k in [0, 1, 8, 9, 11] {
        assert_eq!(column(&plain, k), column(&named, k));
    }
    assert!(column(&plain, 2).iter().all(String::is_empty));

    let edges = |ids: &str| run(&["street-edges", net, "--edge-ids", ids]);
    assert_eq!(ok(&edges("3,1")).lines().count(), 3);
    assert_eq!(ok(&edges("[]")).lines().count(), 1);
    fails(&edges("3,x"), 2, "--edge-ids must be whole numbers");
    fails(&edges("99999999"), 2, "99999999 (number 1 of the list)");
    fails(
        &run(&["info", net, "--street-names"]),
        2,
        "--street-names goes with a network that is built",
    );
}

/// A network with the car hierarchy: built, saved, read and kept in a
/// cache, with the car trips and driving directions of one without it.
#[test]
fn car_hierarchy_of_a_network() {
    let points = format!("{SPO}/spo_points.csv");
    let trips = |net: &str, extra: &[&str]| -> Vec<String> {
        let mut a = vec!["itineraries", net, "--origins", &points];
        a.extend(["--all-to-all", "--mode", "CAR", "--drop-geometry"]);
        a.extend(["--departure", "2019-05-13T14:00", "-q"]);
        a.extend(extra);
        // the pair and its seconds: another way as fast may be another
        let seconds = |l: &str| {
            let cells: Vec<&str> = l.split(',').collect();
            format!("{},{},{}", cells[0], cells[3], cells[8])
        };
        ok(&run(&a)).lines().map(seconds).collect()
    };
    let plain = trips(SPO, &[]);
    assert_eq!(plain[0], "from_id,to_id,total_duration");
    assert!(plain.len() > 600, "{}", plain.len());
    assert_eq!(trips(SPO, &["--car-hierarchy"]), plain);

    let net = tmp("car-hierarchy.network");
    let net = net.to_str().unwrap();
    let built = run(&["build", SPO, "--car-hierarchy", "--save-network", net]);
    let said = String::from_utf8_lossy(&built.stderr).into_owned();
    ok(&built);
    assert!(said.contains("car hierarchy built: "), "{said}");
    assert_eq!(std::fs::read(net).unwrap()[8], 3);
    assert_eq!(trips(net, &[]), plain);
    assert!(ok(&run(&["info", net])).contains("\ncar hierarchy: yes\n"));
    assert!(ok(&run(&["info", SPO])).contains("\ncar hierarchy: no\n"));
    fails(
        &run(&["info", net, "--car-hierarchy"]),
        2,
        "--car-hierarchy goes with a network that is built",
    );

    // in a cache, which another build does not take
    let dir = tmp("cached-car-hierarchy");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(format!("{SPO}/spo_osm.pbf"), dir.join("spo_osm.pbf")).unwrap();
    let dir = dir.to_str().unwrap();
    let info = |extra: &[&str]| {
        let mut a = vec!["info", dir, "--cache"];
        a.extend(extra);
        let out = run(&a);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        (ok(&out).contains("\ncar hierarchy: yes\n"), said)
    };
    assert!(!info(&[]).0);
    let (there, said) = info(&["--car-hierarchy"]);
    assert!(there && said.contains("car_hierarchy=true"), "{said}");
    let (there, said) = info(&["--car-hierarchy"]);
    assert!(there && said.contains("network read"), "{said}");
    assert!(!info(&[]).0);
}

/// A network saved to be used from its file: the same output of every kind
/// of command, `verify`, and what `info --sections` says of it.
#[test]
fn a_mappable_network() {
    let file = |name: &str| tmp(name).to_str().unwrap().to_string();
    let (whole, mapped) = (file("whole.network"), file("mapped.network"));
    let options = ["--street-names", "--car-hierarchy", "--save-network"];
    let build = |file: &str, extra: &[&str]| {
        let mut a = vec!["build", SPO];
        a.extend(options);
        a.push(file);
        a.extend(extra);
        ok(&run(&a));
    };
    build(&whole, &[]);
    build(&mapped, &["--mappable"]);
    let bytes = std::fs::read(&mapped).unwrap();
    assert_eq!((bytes[8], std::fs::read(&whole).unwrap()[8]), (4, 3));
    let pts = points();
    let street: &[&str] = &["--mode", "CAR", "--all-to-all", "-q"];
    let transit: &[&str] = &["--mode", "WALK,TRANSIT", "--seed", "7", "-q"];
    for (command, extra) in [
        ("directions", &["--all-to-all", "-q"][..]),
        ("itineraries", street),
        ("matrix", &["--mode", "WALK", "-q"]),
        ("matrix", transit),
    ] {
        let of = |net: &str| {
            let mut a = vec![command, net, "--origins", &pts];
            a.extend(extra);
            if command != "directions" {
                a.extend(DEP);
            }
            ok(&run(&a))
        };
        let expected = of(&whole);
        assert!(expected.lines().count() > 100);
        assert_eq!(of(&mapped), expected, "{command}");
    }
    assert!(ok(&run(&["info", &mapped])).contains("\ncar hierarchy: yes\n"));
    // saved again from the file, in each way
    let again = file("again.network");
    for (extra, expected) in [(&["--mappable"][..], &mapped), (&[], &whole)] {
        let mut a = vec!["info", &mapped, "--save-network", &again];
        a.extend(extra);
        ok(&run(&a));
        assert!(std::fs::read(&again).unwrap() == std::fs::read(expected).unwrap());
    }
    fails(&run(&["info", SPO, "--mappable"]), 2, "--save-network");

    for net in [&whole, &mapped] {
        let done = run(&["verify", net]);
        ok(&done);
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(
            said.contains("mapped.network") == (net == &mapped),
            "{said}"
        );
        assert!(said.contains("nothing wrong"), "{said}");
        assert!(ok(&run(&["verify", net, "-q"])).is_empty());
    }
    let wrong = file("wrong.network");
    let mut flipped = bytes.clone();
    // a latitude, which opening does not look at
    flipped[200] ^= 4;
    std::fs::write(&wrong, &flipped).unwrap();
    // (where files are not mapped, the file is read whole and checked)
    if cfg!(windows) {
        fails(&run(&["info", &wrong]), 1, "the saved network is damaged");
    } else {
        ok(&run(&["info", &wrong]));
    }
    let e = run(&["verify", &wrong]);
    fails(&e, 1, "wrong.network: the saved network is damaged");
    std::fs::write(&wrong, &bytes[..bytes.len() - 8]).unwrap();
    fails(&run(&["verify", &wrong]), 1, "incomplete");
    fails(&run(&["verify", &pts]), 1, "not a saved peabiru network");
    fails(&run(&["verify", "/no/such.network"]), 1, "/no/such.network");

    // the sections: all of the file, in the order they come
    for (net, format, first) in [(&whole, 3, "STRT"), (&mapped, 4, "VERT")] {
        let table = ok(&run(&["info", net, "--sections"]));
        let rows: Vec<Vec<&str>> = table
            .lines()
            .map(|l| {
                // (some of what they hold is quoted, with commas)
                let (tag, rest) = l.split_once(',').unwrap();
                let mut last = rest.rsplitn(3, ',');
                let (share, bytes) = (last.next().unwrap(), last.next().unwrap());
                vec![tag, last.next().unwrap(), bytes, share]
            })
            .collect();
        assert_eq!(rows[0], ["section", "holds", "bytes", "share"]);
        assert_eq!((rows[1][0], rows[2][0]), ("HEAD", first));
        assert!(rows[1][1].contains(&format!("format {format}, by peabiru")));
        assert_eq!(rows.last().unwrap()[0], "CARD");
        let sum: u64 = rows[1..].iter().map(|r| r[2].parse::<u64>().unwrap()).sum();
        assert_eq!(sum, std::fs::metadata(net).unwrap().len());
        let share: f64 = rows[1..].iter().map(|r| r[3].parse::<f64>().unwrap()).sum();
        assert!((share - 1.0).abs() < 0.002, "{share}");
    }
    fails(&run(&["info", SPO, "--sections"]), 1, "spo");
    fails(
        &run(&["info", &pts, "--sections"]),
        1,
        "not a saved peabiru network",
    );
    // nothing wrote to the file
    assert!(std::fs::read(&mapped).unwrap() == bytes);
}

/// A network for cars alone: smaller, the same for a car, and nothing for
/// the others.
#[test]
fn a_network_for_cars_alone() {
    let pbf = format!("{SPO}/spo_osm.pbf");
    let pts = points();
    let file = |name: &str| tmp(name).to_str().unwrap().to_string();
    let nets = [file("car-only.network"), file("car-only-mapped.network")];
    let whole = file("streets.network");
    let build = |file: &str, extra: &[&str]| {
        let mut a = vec!["build", &pbf, "--street-names", "--save-network", file];
        a.extend(extra);
        ok(&run(&a))
    };
    assert!(!build(&whole, &[]).contains("--car-only"));
    let info = build(&nets[0], &["--car-only"]);
    assert!(
        info.contains("public transport: none (built with --car-only"),
        "{info}"
    );
    build(&nets[1], &["--car-only", "--mappable"]);
    let size = |f: &str| std::fs::metadata(f).unwrap().len();
    assert!(size(&nets[0]) < size(&whole) && size(&nets[1]) < size(&whole) * 5 / 4);
    let directions = |net: &str| {
        let a = ["directions", net, "--origins", &pts, "--all-to-all", "-q"];
        ok(&run(&a))
    };
    let expected = directions(&whole);
    assert!(expected.lines().count() > 1000);
    for net in &nets {
        assert_eq!(directions(net), expected);
        let walk = ["matrix", net, "--origins", &pts, "--mode", "WALK"];
        fails(
            &run(&walk),
            2,
            "no streets for WALK: it was built for cars alone",
        );
        let mut bus = vec!["matrix", net, "--origins", &pts, "--mode", "CAR,BUS"];
        bus.extend(DEP);
        assert_ne!(run(&bus).status.code(), Some(0));
        fails(
            &run(&["info", net, "--car-only"]),
            2,
            "--car-only goes with a network that is built",
        );
        ok(&run(&["verify", net]));
        assert!(ok(&run(&["info", net, "--sections"])).contains("for cars alone"));
    }
    fails(&run(&["info", SPO, "--car-only"]), 1, "spo_gtfs.zip");
    let gtfs = format!("{SPO}/spo_gtfs.zip");
    fails(
        &run(&["info", &pbf, "--car-only", "--gtfs", &gtfs]),
        2,
        "--gtfs",
    );
}

#[test]
fn cache_keeps_the_network_in_its_directory() {
    let dir = tmp("cached-spo");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["spo_osm.pbf", "spo_gtfs.zip"] {
        std::fs::copy(format!("{SPO}/{f}"), dir.join(f)).unwrap();
    }
    let d = dir.to_str().unwrap();
    let cache = dir.join("peabiru.network");
    let pts = points();
    let matrix = |net: &str, extra: &[&str]| {
        let mut a = vec!["matrix", net, "--origins", pts.as_str()];
        a.extend(["--mode", "WALK,TRANSIT", "--threads", "2", "--seed", "7"]);
        a.extend(DEP);
        a.extend(extra);
        run(&a)
    };
    let err = |o: &Output| String::from_utf8_lossy(&o.stderr).into_owned();

    let first = matrix(d, &["--cache"]);
    let expected = ok(&first);
    assert!(
        err(&first).contains("there is no cache yet"),
        "{}",
        err(&first)
    );
    assert!(err(&first).contains("network built:"), "{}", err(&first));
    assert!(cache.is_file());
    let second = matrix(d, &["--cache"]);
    assert_eq!(ok(&second), expected);
    assert!(
        err(&second).contains("network read from the cache"),
        "{}",
        err(&second)
    );
    // the same as without the cache, which neither reads nor writes it
    std::fs::write(&cache, b"not a network").unwrap();
    assert_eq!(ok(&matrix(d, &[])), expected);
    assert_eq!(std::fs::read(&cache).unwrap(), b"not a network");
    let replaced = matrix(d, &["--cache"]);
    assert_eq!(ok(&replaced), expected);
    assert!(err(&replaced).contains("not a saved network"));
    // other options build again; a saved network or a .pbf take no cache
    let other = run(&["info", d, "--cache", "--ignore-gtfs-errors"]);
    ok(&other);
    assert!(
        err(&other).contains("built with other options"),
        "{}",
        err(&other)
    );
    fails(
        &run(&["info", cache.to_str().unwrap(), "--cache"]),
        2,
        "--cache goes with a directory NETWORK",
    );
    let pbf = dir.join("spo_osm.pbf");
    fails(
        &run(&["info", pbf.to_str().unwrap(), "--cache"]),
        2,
        "--cache goes with a directory NETWORK",
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Public transport itineraries on the sample, whose routes run by
/// frequency: routed with expected waits, with the column and a note that
/// say so; the fastest option of `peabiru options` on total time.
#[test]
fn itineraries_on_a_frequency_network() {
    let p = points();
    let mut a = vec!["itineraries", SPO, "--origins", &p, "--all-to-all"];
    a.extend([
        "--mode",
        "WALK,TRANSIT",
        "--drop-geometry",
        "--ride-details",
    ]);
    a.extend(DEP);
    let out = run(&a);
    let text = ok(&out);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("note: The network has frequency-based trips"),
        "{err}"
    );
    let head: Vec<&str> = text.lines().next().unwrap().split(',').collect();
    let col = |n: &str| head.iter().position(|h| *h == n).expect("column");
    assert_eq!(col("expected_wait"), col("wait") + 1);
    assert_eq!(col("distance"), col("wait") + 2);
    let (wait, flag, trip) = (col("wait"), col("expected_wait"), col("trip_id"));
    let (mut rides, mut legs) = (0, 0);
    for l in text.lines().skip(1) {
        let v: Vec<&str> = l.split(',').collect();
        legs += 1;
        if v[trip].is_empty() {
            assert_eq!((v[wait], v[flag]), ("0", "false"), "{l}");
        } else {
            // a minute and half a headway, at least
            assert!(v[wait].parse::<f64>().unwrap() >= 1.5, "{l}");
            assert_eq!(v[flag], "true", "{l}");
            rides += 1;
        }
    }
    assert!(rides > 100 && legs > rides, "{rides} rides, {legs} legs");
    // quiet: no note; the same table
    a.push("-q");
    let quiet = run(&a);
    assert_eq!(ok(&quiet), text);
    assert!(quiet.stderr.is_empty());
    // the files of --output-dir have the column too
    let dir = tmp("expected-wait-out");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = tmp("expected-wait-points.csv");
    let all = std::fs::read_to_string(&p).unwrap();
    let rows: Vec<&str> = all.lines().collect();
    let pts = format!("{}\n{}\n{}\n", rows[0], rows[1], rows[27]);
    std::fs::write(&f, pts).unwrap();
    let (f, d) = (f.to_str().unwrap(), dir.to_str().unwrap());
    let mut a = vec!["itineraries", SPO, "--origins", f, "--all-to-all", "-q"];
    a.extend(["--mode", "WALK,TRANSIT", "--output-dir", d]);
    a.extend(DEP);
    ok(&run(&a));
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let t = std::fs::read_to_string(e.unwrap().path()).unwrap();
        assert!(t
            .lines()
            .next()
            .unwrap()
            .ends_with(",segment_duration,wait,expected_wait,distance,route,geometry"));
        n += 1;
    }
    assert!(n >= 1);
    // GeoJSON: a boolean
    let mut a = vec!["itineraries", SPO, "--origins", f, "--all-to-all", "-q"];
    a.extend(["--mode", "WALK,TRANSIT", "--format", "geojson"]);
    a.extend(DEP);
    let g = ok(&run(&a));
    assert!(g.contains("\"expected_wait\":true") || g.contains("\"expected_wait\": true"));
    // slower alternatives are not kept there
    let mut a = vec!["itineraries", SPO, "--origins", f, "--all-to-all", "-q"];
    a.extend(["--mode", "WALK,TRANSIT", "--shortest-path", "false"]);
    a.extend(DEP);
    ok(&run(&a));
    a.extend(["--suboptimal-minutes", "5"]);
    fails(
        &run(&a),
        2,
        "--suboptimal-minutes must be 0 on a network with frequency-based trips",
    );
    // street itineraries on the same network: the columns of before
    let st = ok(&run(&[
        "itineraries",
        SPO,
        "--origins",
        f,
        "--all-to-all",
        "-q",
    ]));
    assert!(st
        .lines()
        .next()
        .unwrap()
        .ends_with(",wait,distance,route,geometry"));
}

/// The four tables of `peabiru assign` on the sample: their columns, the
/// sums that hold between them, and the errors of the demand.
#[test]
fn assign_loads_a_table_of_demand() {
    if no_sample() {
        return;
    }
    let p = points();
    let ids: Vec<String> = std::fs::read_to_string(&p)
        .unwrap()
        .lines()
        .skip(1)
        .take(30)
        .map(|l| l.split(',').next().unwrap().to_string())
        .collect();
    let mut demand = String::from("from_id,to_id,trips\n");
    for (i, a) in ids.iter().enumerate() {
        for (j, b) in ids.iter().enumerate() {
            if (i * 7 + j * 3) % 5 == 0 && i != j {
                demand += &format!("{a},{b},{}\n", 0.5 + ((i + 2 * j) % 9) as f64);
            }
        }
    }
    let demand = file("assign-demand.csv", &demand);
    let table = |name: &str, more: &[&str]| {
        let mut a = vec!["assign", SPO, "--origins", &p, "--demand", &demand];
        a.extend(DEP);
        a.extend(["--time-window", "15", "--table", name, "-q"]);
        a.extend(more);
        ok(&run(&a))
    };
    let column = |t: &str, k: usize| -> f64 {
        t.lines()
            .skip(1)
            .map(|l| l.split(',').nth(k).unwrap().parse::<f64>().unwrap_or(0.0))
            .sum()
    };
    let seg = table("segments", &[]);
    assert!(seg
        .starts_with("pattern,route_id,direction_id,stop_sequence,from_stop_id,to_stop_id,load\n"));
    assert!(seg.lines().count() > 5);
    let stops = table("stops", &[]);
    assert!(stops.starts_with("stop_id,boardings,alightings,transfers_in,first_boardings\n"));
    let routes = table("routes", &[]);
    assert!(routes.starts_with(
        "route_id,direction_id,boardings,passenger_km,passenger_hours,max_load,\
         max_load_from_stop_id,max_load_to_stop_id\n"
    ));
    let pairs = table("pairs", &[]);
    assert!(pairs.starts_with(
        "from_id,to_id,trips,assigned,direct,unassigned,travel_time,rides,wait_time,\
         walk_time,ride_time\n"
    ));
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(1.0);
    let assigned = column(&pairs, 3);
    assert!(assigned > 0.0);
    assert!(near(
        column(&pairs, 2),
        assigned + column(&pairs, 4) + column(&pairs, 5)
    ));
    assert!(near(column(&stops, 4), assigned));
    assert!(near(column(&stops, 1), column(&stops, 2)));
    assert!(near(column(&stops, 1), column(&routes, 2)));
    // the number of threads changes nothing, and the default is segments
    assert_eq!(table("segments", &["--threads", "1"]), seg);
    assert_eq!(table("pairs", &["--threads", "1"]), pairs);
    let mut a = vec!["assign", SPO, "--origins", &p, "--demand", &demand, "-q"];
    a.extend(DEP);
    a.extend(["--time-window", "15"]);
    assert_eq!(ok(&run(&a)), seg);

    let bad = |demand: &str, more: &[&str]| {
        let mut a = vec!["assign", SPO, "--origins", &p, "--demand", demand, "-q"];
        a.extend(DEP);
        a.extend(more);
        run(&a)
    };
    let id = &ids[0];
    let other = &ids[1];
    let d = file(
        "assign-bad-id.csv",
        &format!("from_id,to_id,trips\n{id},nowhere,1\n"),
    );
    fails(
        &bad(&d, &[]),
        1,
        "to_id 'nowhere' is not an id of the destinations",
    );
    let d = file(
        "assign-bad-from.csv",
        &format!("from_id,to_id,trips\nnowhere,{id},1\n"),
    );
    fails(
        &bad(&d, &[]),
        1,
        "from_id 'nowhere' is not an id of the origins",
    );
    let d = file(
        "assign-negative.csv",
        &format!("from_id,to_id,trips\n{id},{other},-2\n"),
    );
    fails(
        &bad(&d, &[]),
        1,
        "trips must be a number that is not negative",
    );
    let d = file(
        "assign-na.csv",
        &format!("from_id,to_id,trips\n{id},{other},\n"),
    );
    fails(
        &bad(&d, &[]),
        1,
        "trips must be a number that is not negative",
    );
    let d = file(
        "assign-twice.csv",
        &format!("from_id,to_id,trips\n{id},{other},1\n{id},{other},2\n"),
    );
    fails(&bad(&d, &[]), 1, "more than once");
    let d = file("assign-columns.csv", "from,to,trips\n");
    fails(&bad(&d, &[]), 1, "no 'from_id' column");
    fails(
        &bad(&demand, &["--mode", "WALK"]),
        2,
        "needs public transport",
    );
    // by strategies: the same columns and the same sums, other loads
    let fs = ["--method", "frequency_share"];
    let seg_fs = table("segments", &fs);
    assert_eq!(seg_fs.lines().next(), seg.lines().next());
    assert_ne!(seg_fs, seg);
    let (stops_fs, pairs_fs) = (table("stops", &fs), table("pairs", &fs));
    assert_eq!(pairs_fs.lines().next(), pairs.lines().next());
    let assigned = column(&pairs_fs, 3);
    assert!(assigned > 0.0);
    assert!(near(column(&stops_fs, 4), assigned));
    assert!(near(column(&stops_fs, 1), column(&stops_fs, 2)));
    assert!(near(column(&stops_fs, 1), column(&table("routes", &fs), 2)));
    assert_eq!(
        table(
            "segments",
            &["--method", "frequency_share", "--threads", "1"]
        ),
        seg_fs
    );
    let slower = table(
        "pairs",
        &["--method", "frequency_share", "--wait-factor", "1"],
    );
    assert_ne!(slower, pairs_fs, "longer waits");
    fails(
        &bad(&demand, &["--method", "capacity"]),
        2,
        "--method must be shortest or frequency_share",
    );
    fails(
        &bad(&demand, &["--wait-factor", "1"]),
        2,
        "--wait-factor is an option of --method frequency_share",
    );
    fails(
        &bad(
            &demand,
            &["--method", "frequency_share", "--wait-factor", "0"],
        ),
        2,
        "wait_factor must be a positive number",
    );
    fails(
        &bad(
            &demand,
            &["--method", "frequency_share", "--max-rides", "9"],
        ),
        2,
        "max_rides must be at most 8",
    );
    // the table of trips: the segments, trip by trip
    let trips = table("trips", &[]);
    assert!(trips.starts_with(
        "pattern,route_id,direction_id,trip_id,frequency_start,stop_sequence,from_stop_id,\
         to_stop_id,departure,load\n"
    ));
    let mut by_segment: std::collections::BTreeMap<(u32, u32), f64> = Default::default();
    for l in trips.lines().skip(1) {
        let f: Vec<&str> = l.split(',').collect();
        let key = (f[0].parse().unwrap(), f[5].parse().unwrap());
        *by_segment.entry(key).or_insert(0.0) += f[9].parse::<f64>().unwrap();
    }
    assert_eq!(by_segment.len(), seg.lines().count() - 1);
    for (l, (key, load)) in seg.lines().skip(1).zip(&by_segment) {
        let f: Vec<&str> = l.split(',').collect();
        assert_eq!((f[0].parse().unwrap(), f[3].parse().unwrap()), *key);
        assert!(near(f[6].parse().unwrap(), *load), "{l}");
    }
    assert_eq!(table("trips", &["--threads", "1"]), trips);
    fails(
        &bad(
            &demand,
            &["--method", "frequency_share", "--table", "trips"],
        ),
        2,
        "--table trips is a table of --method shortest",
    );
    // the load against the capacity: the columns at the end, the others
    // as they were, the load factor the load over the capacity
    let with = |name: &str, more: &[&str]| {
        let mut m = vec!["--capacity"];
        m.extend(more);
        table(name, &m)
    };
    let seg80 = with("segments", &["80"]);
    let mut lines = seg80.lines();
    assert_eq!(
        lines.next().unwrap(),
        format!("{},capacity,load_factor", seg.lines().next().unwrap())
    );
    for (l, plain) in lines.zip(seg.lines().skip(1)) {
        let f: Vec<&str> = l.split(',').collect();
        assert_eq!(f[..7].join(","), plain);
        let (load, cap, lf): (f64, f64, f64) = (
            f[6].parse().unwrap(),
            f[7].parse().unwrap(),
            f[8].parse().unwrap(),
        );
        assert!(cap >= 80.0 - 1e-9);
        assert_eq!(lf, load / cap, "{l}");
    }
    let routes80 = with("routes", &["80"]);
    assert!(routes80.starts_with(&format!(
        "{},max_load_factor,max_load_factor_from_stop_id,max_load_factor_to_stop_id\n",
        routes.lines().next().unwrap()
    )));
    let trips80 = with("trips", &["80"]);
    assert!(trips80.starts_with(&format!(
        "{},capacity,load_factor\n",
        trips.lines().next().unwrap()
    )));
    assert_eq!(with("stops", &["80"]), stops);
    assert_eq!(with("pairs", &["80"]), pairs);
    assert_eq!(with("segments", &["80", "--threads", "1"]), seg80);
    // a file: the subway by mode, one bus route in one direction; the
    // other routes have the columns blank
    let bus = routes
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect::<Vec<_>>())
        .find(|f| !f[0].starts_with("METR"))
        .map(|f| (f[0].to_string(), f[1].to_string()))
        .unwrap();
    let caps = file(
        "assign-capacity.csv",
        &format!(
            "route_id,direction_id,mode,capacity\n,,subway,1200\n{},{},,80\n",
            bus.0, bus.1
        ),
    );
    let seg_file = with("segments", &[&caps]);
    let mut blank = 0;
    for l in seg_file.lines().skip(1) {
        let f: Vec<&str> = l.split(',').collect();
        if f[1].starts_with("METR") || (f[1] == bus.0 && f[2] == bus.1) {
            assert!(!f[7].is_empty(), "{l}");
        } else {
            assert!(f[7].is_empty() && f[8].is_empty(), "{l}");
            blank += 1;
        }
    }
    assert!(blank > 0);
    assert!(with("routes", &[&caps]).lines().any(|l| l.ends_with(",,,")));
    let seg_fs80 = table(
        "segments",
        &["--method", "frequency_share", "--capacity", "80"],
    );
    assert!(seg_fs80.starts_with(&format!(
        "{},capacity,load_factor\n",
        seg.lines().next().unwrap()
    )));
    for bad_cap in ["0", "-1", "Inf", "nothing.csv"] {
        fails(
            &bad(&demand, &[&format!("--capacity={bad_cap}")]),
            2,
            "--capacity must be a positive number",
        );
    }
    let cases = [
        ("route_id,capacity\n", "has no rows"),
        (
            "direction_id,capacity\n0,1\n",
            "needs a 'route_id' or a 'mode' column",
        ),
        ("route_id,cap\nX,1\n", "capacity"),
        (
            "mode,capacity\nbus,0\n",
            ":2: capacity must be a positive number",
        ),
        (
            "mode,capacity\nplane,1\n",
            ":2: mode must be a public transport mode",
        ),
        (
            "mode,direction_id,capacity\nbus,0,1\n",
            "leave direction_id blank",
        ),
        (
            "route_id,direction_id,capacity\nX,2,1\n",
            "direction_id must be 0, 1 or blank",
        ),
        (
            "route_id,mode,capacity\nX,bus,1\n",
            "a route_id or a mode, one of the two",
        ),
        (
            "route_id,mode,capacity\n,,1\n",
            "a route_id or a mode, one of the two",
        ),
    ];
    for (k, (text, needle)) in cases.iter().enumerate() {
        let f = file(&format!("assign-capacity-bad{k}.csv"), text);
        fails(&bad(&demand, &["--capacity", &f]), 1, needle);
    }
    // the network's own checks
    for (k, (text, needle)) in [
        (
            "route_id,capacity\nnowhere,1\n",
            "capacity row 1: route_id 'nowhere' is not a route",
        ),
        (
            "mode,capacity\nbus,1\nBUS,2\n",
            "capacity row 2: mode BUS is in the table more",
        ),
    ]
    .iter()
    .enumerate()
    {
        let f = file(&format!("assign-capacity-core{k}.csv"), text);
        fails(&bad(&demand, &["--capacity", &f]), 2, needle);
    }
    // the capacity as a limit: the column of the refusals at the end, the
    // loads within the capacity, the same with one thread
    let lim = |name: &str| with(name, &["5", "--capacity-limit"]);
    let seg5 = with("segments", &["5"]);
    let seg_lim = lim("segments");
    assert!(seg_lim.starts_with(&format!(
        "{},denied_boardings,denied_travellers\n",
        seg5.lines().next().unwrap()
    )));
    for l in seg_lim.lines().skip(1) {
        let f: Vec<&str> = l.split(',').collect();
        assert!(f[8].parse::<f64>().unwrap() <= 1.0 + 1e-9, "{l}");
    }
    let stops_lim = lim("stops");
    assert!(stops_lim.starts_with(&format!(
        "{},denied_boardings,denied_travellers\n",
        stops.lines().next().unwrap()
    )));
    let denied = column(&stops_lim, 5);
    assert!(denied > 0.0);
    assert!(near(column(&seg_lim, 9), denied));
    assert!(near(column(&lim("trips"), 12), denied));
    // the travellers refused: at most the refusals, at least the pairs
    // refused over the stops
    let travellers = column(&stops_lim, 6);
    assert!(travellers > 0.0 && travellers <= denied + 1e-9);
    assert!(column(&seg_lim, 10) <= column(&seg_lim, 9) + 1e-9);
    let routes_lim = lim("routes");
    assert!(routes_lim.ends_with('\n'));
    assert!(routes_lim.starts_with(&format!(
        "{},denied_boardings,denied_travellers\n",
        routes80.lines().next().unwrap()
    )));
    let pairs_lim = lim("pairs");
    assert!(pairs_lim.starts_with(&format!(
        "{},denied,not_served,extra_time\n",
        pairs.lines().next().unwrap()
    )));
    assert!(column(&pairs_lim, 12) <= column(&pairs_lim, 11) + 1e-9);
    assert!(column(&pairs_lim, 11) <= travellers + 1e-9);
    assert_eq!(
        with("pairs", &["5", "--capacity-limit", "--threads", "1"]),
        pairs_lim
    );
    fails(
        &bad(&demand, &["--capacity-limit"]),
        2,
        "--capacity-limit limits the loads to the capacity of the vehicles",
    );
    fails(
        &bad(
            &demand,
            &[
                "--method",
                "frequency_share",
                "--capacity",
                "80",
                "--capacity-limit",
            ],
        ),
        2,
        "--capacity-limit is an option of --method shortest",
    );

    let mut a = vec!["assign", SPO, "--origins", &p, "--demand", &demand, "-q"];
    a.extend(["--departure", "2019-05-13T14:00", "--table", "loads"]);
    assert_eq!(run(&a).status.code(), Some(2));
    let a = ["assign", SPO, "--origins", &p, "--demand", &demand, "-q"];
    assert_eq!(run(&a).status.code(), Some(2));
}

#[test]
fn a_transit_scenario_from_a_json_file() {
    let scenario = file(
        "scenario.json",
        r#"[
  {"type": "scale_frequency", "route_id": "CPTM L07", "factor": 2,
   "start": "06:00", "end": "10:00"},
  {"type": "adjust_speed", "route_id": ["CPTM L10"], "factor": 1.2},
  {"type": "remove_trips", "route_id": "CPTM L11", "direction_id": 1}
]"#,
    );
    // the summary, one row per modification
    let summary = ok(&run(&[
        "scenario",
        SPO,
        "--transit-scenario",
        &scenario,
        "-q",
    ]));
    let lines: Vec<&str> = summary.lines().collect();
    assert_eq!(
        lines,
        [
            "modification,type,route_id,factor,patterns,stops_added,trips_before,trips_after,\
             departures_before,departures_after",
            "1,scale_frequency,CPTM L07,2,2,0,0,0,76,150",
            "2,adjust_speed,CPTM L10,1.2,2,0,0,0,364,364",
            "3,remove_trips,CPTM L11,,1,0,0,0,223,0",
        ]
    );
    // a network as built has none
    assert_eq!(ok(&run(&["scenario", SPO, "-q"])).lines().count(), 1);

    // every command runs on the scenario: the supply of the three routes
    // changes and that of the others does not
    let supply = |extra: &[&str]| {
        let mut a = vec!["supply", SPO, "--date", "2019-05-13", "-q"];
        a.extend(extra);
        ok(&run(&a))
    };
    let before = supply(&[]);
    let after = supply(&["--transit-scenario", &scenario]);
    let changed = |l: &&str| {
        ["CPTM L07,", "CPTM L10,", "CPTM L11,"]
            .iter()
            .any(|r| l.starts_with(r))
    };
    let rest = |s: &str| -> Vec<String> {
        s.lines()
            .filter(|l| !changed(l))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(rest(&after), rest(&before));
    assert_eq!(before.lines().filter(changed).count(), 6);
    assert_eq!(after.lines().filter(changed).count(), 5);
    assert!(before
        .lines()
        .filter(changed)
        .all(|l| !after.lines().any(|a| a == l) || l.starts_with("CPTM L11,")));

    // a scenario saved with the network: the same answers from the file,
    // and the summary with it
    let saved = tmp("scenario.network");
    let saved = saved.to_str().unwrap();
    let built = run(&[
        "scenario",
        SPO,
        "--transit-scenario",
        &scenario,
        "--save-network",
        saved,
    ]);
    assert_eq!(ok(&built), summary);
    assert!(String::from_utf8_lossy(&built.stderr).contains("scenario"));
    assert_eq!(ok(&run(&["scenario", saved, "-q"])), summary);
    assert_eq!(
        ok(&run(&["supply", saved, "--date", "2019-05-13", "-q"])),
        after
    );
    let pts = points();
    let matrix = |net: &str, extra: &[&str]| {
        let mut a = vec!["matrix", net, "--origins", &pts, "--mode", "WALK,TRANSIT"];
        a.extend(["--departure", "2019-05-13T14:00", "--seed", "7", "-q"]);
        a.extend(extra);
        ok(&run(&a))
    };
    let on_scenario = matrix(SPO, &["--transit-scenario", &scenario]);
    assert!(on_scenario.lines().count() > 100);
    assert_eq!(matrix(saved, &[]), on_scenario);
    // a scenario on a scenario: the modifications are numbered on
    let more = file(
        "more.json",
        r#"[{"type": "remove_trips", "route_id": "CPTM L12", "start": "22:00:00"}]"#,
    );
    let both = ok(&run(&[
        "scenario",
        saved,
        "--transit-scenario",
        &more,
        "-q",
    ]));
    assert_eq!(both.lines().count(), 5);
    assert!(both
        .lines()
        .nth(4)
        .unwrap()
        .starts_with("4,remove_trips,CPTM L12,,2,0,"));

    // what cannot be read or applied
    let bad = |name: &str, text: &str, code: i32, needle: &str| {
        let f = file(name, text);
        fails(
            &run(&["scenario", SPO, "--transit-scenario", &f]),
            code,
            needle,
        );
    };
    bad("b1.json", "{", 2, "JSON");
    bad("b2.json", r#"{"type": "remove_trips"}"#, 2, "list");
    bad(
        "b3.json",
        r#"[{"type": "close", "route_id": "A"}]"#,
        2,
        "type",
    );
    bad("b4.json", r#"[{"type": "remove_trips"}]"#, 2, "route_id");
    bad(
        "b5.json",
        r#"[{"type": "remove_trips", "route_id": "A", "routeId": "A"}]"#,
        2,
        "routeId",
    );
    bad(
        "b6.json",
        r#"[{"type": "scale_frequency", "route_id": "CPTM L07"}]"#,
        2,
        "factor",
    );
    bad(
        "b7.json",
        r#"[{"type": "remove_trips", "route_id": "CPTM L07", "start": "6h"}]"#,
        2,
        "start",
    );
    bad(
        "b8.json",
        r#"[{"type": "remove_trips", "route_id": "nope"}]"#,
        2,
        "modification 1 (remove_trips): the network has no route with the route_id 'nope'",
    );
    fails(
        &run(&["scenario", SPO, "--transit-scenario", "/nowhere/x.json"]),
        1,
        "x.json",
    );
}

/// With a fare structure on the sample, whose trips run by frequency, the
/// commands that count fares in the travel times ride those trips, as
/// without fares, and say nothing about them.
#[test]
fn fares_on_a_frequency_network_ride_the_trips() {
    let p = points();
    let z = tmp("note-fares.zip");
    let z = z.to_str().unwrap();
    ok(&run(&[
        "fares",
        "setup",
        SPO,
        "--base-fare",
        "4.4",
        "-o",
        z,
        "-q",
    ]));
    let silent = |o: &Output| !String::from_utf8_lossy(&o.stderr).contains("frequenc");
    let transit = ["--mode", "WALK,TRANSIT", "--seed", "42"];
    let with_fares = ["--fare-structure", z];

    let matrix = [&["matrix", SPO, "--origins", &p], &transit[..], &DEP[..]].concat();
    let fared = run(&[&matrix[..], &with_fares[..]].concat());
    let table = ok(&fared);
    assert!(silent(&fared), "{}", String::from_utf8_lossy(&fared.stderr));
    let walk = ok(&run(&["matrix", SPO, "--origins", &p, "-q"]));
    assert_ne!(table, walk);
    // on foot alone, the fare structure is checked and the times are walking
    let on_foot = run(&["matrix", SPO, "--origins", &p, "--fare-structure", z]);
    assert_eq!(ok(&on_foot), walk);

    let access = [
        &[
            "accessibility",
            SPO,
            "--origins",
            &p,
            "--opportunities",
            "jobs",
        ],
        &["--cutoffs", "30"][..],
        &transit[..],
        &DEP[..],
    ]
    .concat();
    let fared = run(&[&access[..], &with_fares[..]].concat());
    ok(&fared);
    assert!(silent(&fared));

    let pareto = [
        &["pareto", SPO, "--origins", &p, "--fare-structure", z],
        &["--fare-cutoffs", "0,4.4,8.8", "--seed", "42"][..],
        &DEP[..],
    ]
    .concat();
    let fared = run(&pareto);
    let frontier = ok(&fared);
    assert!(silent(&fared));
    // rows at the cutoff of one ride: the trips are ridden for a fare
    assert!(frontier.lines().any(|l| l.contains(",4.4")), "{frontier}");
}

/// `peabiru supply` says when routes have trips without `direction_id`:
/// none in the sample; in Porto Alegre (the directory named by
/// `PEABIRU_POA`, when there is one) the routes of the Trensurb.
#[test]
fn supply_notes_the_routes_without_direction() {
    const NOTE: &str = "trips without direction_id";
    let day = ["--date", "2019-05-13"];
    let o = run(&[&["supply", SPO], &day[..]].concat());
    ok(&o);
    assert!(!String::from_utf8_lossy(&o.stderr).contains(NOTE));
    let poa = match std::env::var("PEABIRU_POA") {
        Ok(dir) if std::path::Path::new(&dir).is_dir() => dir,
        _ => {
            eprintln!("skipped the Porto Alegre part: PEABIRU_POA does not name a directory");
            return;
        }
    };
    let o = run(&[&["supply", &poa], &day[..]].concat());
    let table = ok(&o);
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert_eq!(err.matches(NOTE).count(), 1, "{err}");
    assert!(
        err.contains("supply: note: 2 routes of the result have trips without direction_id.")
            && err.contains("Use --by pattern for rows of one direction, and `peabiru vehicles`"),
        "{err}"
    );
    // the rows meant: those without a direction
    let head: Vec<&str> = table.lines().next().unwrap().split(',').collect();
    let col = |n: &str| head.iter().position(|h| *h == n).unwrap();
    let without: std::collections::BTreeSet<&str> = table
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect::<Vec<_>>())
        .filter(|v| v[col("direction_id")].is_empty())
        .map(|v| v[col("route_id")])
        .collect();
    assert_eq!(without.len(), 2, "{without:?}");
    // quiet, and the groups that do not tell directions apart: no note
    let quiet = run(&[&["supply", &poa, "-q"], &day[..]].concat());
    assert_eq!(ok(&quiet), table);
    assert!(quiet.stderr.is_empty());
    for by in ["route", "pattern"] {
        let o = run(&[&["supply", &poa, "--by", by], &day[..]].concat());
        ok(&o);
        assert!(!String::from_utf8_lossy(&o.stderr).contains(NOTE), "{by}");
    }
}

#[test]
fn a_transit_scenario_with_new_stops_and_lines() {
    let scenario = file(
        "lines.json",
        r#"[
  {"type": "add_stops", "stops": [
    {"stop_id": "new:1", "lat": -23.54365, "lon": -46.63264, "stop_name": "New stop"}]},
  {"type": "add_route", "route_id": "N1", "route_short_name": "N1",
   "stops": ["spo_gtfs:800016549", "new:1", "spo_gtfs:800015053"],
   "headways": [{"start": "06:00", "end": "09:00", "headway": 600},
                {"start": "09:00", "end": "20:00", "headway": 1200}],
   "speed": 20},
  {"type": "reroute", "route_id": "2002-10", "from_stop_id": "spo_gtfs:800016590",
   "to_stop_id": "spo_gtfs:670012731", "via": ["new:1"], "times": [90, 120], "dwell": 15,
   "start": "12:00", "end": "18:00"}
]"#,
    );
    let saved = tmp("lines.network");
    let saved = saved.to_str().unwrap();
    let summary = ok(&run(&[
        "scenario",
        SPO,
        "--transit-scenario",
        &scenario,
        "--save-network",
        saved,
        "-q",
    ]));
    let lines: Vec<&str> = summary.lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            "1,add_stops,,,0,1,0,0,0,0",
            "2,add_route,N1,,1,0,0,0,0,51",
            "3,reroute,2002-10,,1,0,0,0,58,58",
        ]
    );
    // the new route and the new way in the tables, from the file too
    let table = |net: &str, name: &str, extra: &[&str]| {
        let mut a = vec!["patterns", net, "--table", name, "-q"];
        a.extend(extra);
        ok(&run(&a))
    };
    let with = ["--transit-scenario", scenario.as_str()];
    let patterns = table(SPO, "patterns", &with);
    assert_eq!(table(saved, "patterns", &[]), patterns);
    assert_eq!(
        patterns.lines().count(),
        table(SPO, "patterns", &[]).lines().count() + 2
    );
    let stops = table(SPO, "stops", &with);
    assert_eq!(table(saved, "stops", &[]), stops);
    assert_eq!(stops.lines().filter(|l| l.contains(",new:1,")).count(), 2);
    let supply = ok(&run(&["supply", saved, "--date", "2019-05-13", "-q"]));
    let new: Vec<&str> = supply.lines().filter(|l| l.starts_with("N1,")).collect();
    assert_eq!(new.len(), 1);
    assert!(new[0].starts_with("N1,N1,BUS,,1,0,86400,51,21600,70800,"));
    // routing on it, the same from the file
    let pts = points();
    let matrix = |net: &str, extra: &[&str]| {
        let mut a = vec!["matrix", net, "--origins", &pts, "--mode", "WALK,TRANSIT"];
        a.extend(["--departure", "2019-05-13T14:00", "--seed", "7", "-q"]);
        a.extend(extra);
        ok(&run(&a))
    };
    let on_scenario = matrix(SPO, &with);
    assert_eq!(matrix(saved, &[]), on_scenario);
    assert_ne!(matrix(SPO, &[]), on_scenario);

    // what cannot be read or applied
    let bad = |name: &str, text: &str, needle: &str| {
        let f = file(name, text);
        fails(
            &run(&["scenario", SPO, "--transit-scenario", &f]),
            2,
            needle,
        );
    };
    bad(
        "l1.json",
        r#"[{"type": "add_stops", "route_id": "A", "stops": []}]"#,
        "\"route_id\" is not a key of a \"add_stops\" modification",
    );
    bad(
        "l2.json",
        r#"[{"type": "add_stops", "stops": [{"stop_id": "n", "lat": "x", "lon": 1}]}]"#,
        "\"stops\" 1: \"lat\" must be a number",
    );
    bad(
        "l3.json",
        r#"[{"type": "add_stops", "stops": [{"stop_id": "n", "lat": 1, "lon": 1, "name": "x"}]}]"#,
        "\"name\" is not one of its keys",
    );
    bad(
        "l4.json",
        r#"[{"type": "add_route", "route_id": "N", "stops": ["a", "b"], "speed": 20}]"#,
        "\"headways\" is required",
    );
    bad(
        "l5.json",
        r#"[{"type": "add_route", "route_id": "N", "stops": ["a", "b"],
            "headways": [{"start": "06:00", "end": "07:00", "headway": 600}]}]"#,
        "\"speed\" (km/h) or \"times\"",
    );
    bad(
        "l6.json",
        r#"[{"type": "add_route", "route_id": "N", "stops": ["a", "b"], "speed": 20, "times": [60],
            "headways": [{"start": "06:00", "end": "07:00", "headway": 600}]}]"#,
        "one of the two",
    );
    bad(
        "l7.json",
        r#"[{"type": "add_route", "route_id": "N", "stops": ["a", "b"], "speed": 20,
            "headways": [{"start": "06:00", "end": "07:00", "headway": 0}]}]"#,
        "\"headway\" must be a whole number of seconds, above 0",
    );
    bad(
        "l8.json",
        r#"[{"type": "add_route", "route_id": "N", "stops": ["a", "b"], "speed": 20, "mode": "BOAT",
            "headways": [{"start": "06:00", "end": "07:00", "headway": 600}]}]"#,
        "'BOAT' is not a mode of public transport",
    );
    bad(
        "l9.json",
        r#"[{"type": "reroute", "route_id": "2002-10", "from_stop_id": "a", "times": [60]}]"#,
        "\"to_stop_id\" is required",
    );
    bad(
        "l10.json",
        r#"[{"type": "reroute", "route_id": "2002-10", "from_stop_id": "a", "to_stop_id": "b",
            "factor": 2, "times": [60]}]"#,
        "\"factor\" is not a key of a \"reroute\" modification",
    );
    bad(
        "l11.json",
        r#"[{"type": "add_stops", "stops": [{"stop_id": "far", "lat": 10.5, "lon": -46.6}]}]"#,
        "modification 1 (add_stops): stop 'far'",
    );
    bad(
        "l12.json",
        r#"[{"type": "add_route", "route_id": "CPTM L07", "stops": ["spo_gtfs:800016549",
            "spo_gtfs:800015053"], "times": [60],
            "headways": [{"start": "06:00", "end": "07:00", "headway": 600}]}]"#,
        "modification 1 (add_route): the network already has a route with the route_id 'CPTM L07'",
    );
}

/// `--road-features`, `--avoid` and `--surface-speeds`: the columns they
/// add, what they leave as it was, and their errors.
#[test]
fn road_features_and_surface_speeds() {
    let pbf = format!("{SPO}/spo_osm.pbf");
    let pts = points();
    let file = |name: &str| tmp(name).to_str().unwrap().to_string();
    let directions = |net: &str, extra: &[&str]| {
        let mut a = vec!["directions", net, "--origins", &pts, "--all-to-all", "-q"];
        a.extend(extra);
        run(&a)
    };
    let itineraries = |net: &str, extra: &[&str]| {
        let mut a = vec!["itineraries", net, "--origins", &pts, "--all-to-all", "-q"];
        a.extend(DEP);
        a.extend(extra);
        run(&a)
    };
    let nets = [file("features.network"), file("features-mapped.network")];
    for (net, mappable) in nets.iter().zip([false, true]) {
        let mut a = vec!["build", &pbf, "--street-names", "--road-features"];
        a.extend(["--car-hierarchy", "--save-network", net]);
        a.extend(mappable.then_some("--mappable"));
        assert!(ok(&run(&a)).contains("\nroad features: yes\n"));
        ok(&run(&["verify", net, "-q"]));
        let sections = ok(&run(&["info", net, "--sections"]));
        assert!(sections.contains("\nROAD,"), "{sections}");
    }
    assert!(!ok(&run(&["info", &pbf])).contains("road features"));

    // (no street of the sample has any of the three)
    let plain = ["--street-names"];
    let without = file("no-features.network");
    let a = ["build", &pbf, "--street-names", "--car-hierarchy"];
    ok(&run(&[&a[..], &["--save-network", &without]].concat()));
    let columns = ",toll_distance,ferry_distance,unpaved_distance,not_avoided";
    let wider = |table: &str, with: &str| {
        let mut rows: Vec<String> = table.lines().map(str::to_string).collect();
        rows[0].push_str(columns);
        for row in &mut rows[1..] {
            row.push_str(with);
        }
        rows.join("\n") + "\n"
    };
    let told = wider(&ok(&directions(&without, &["--drop-geometry"])), ",0,0,0,");
    let trips = ["--mode", "CAR", "--drop-geometry"];
    let gone = wider(&ok(&itineraries(&without, &trips)), ",0,0,0,");
    for net in &nets {
        for avoid in [&[][..], &["--avoid", "toll,ferry,unpaved"]] {
            let extra = [&["--drop-geometry"][..], avoid].concat();
            assert!(ok(&directions(net, &extra)) == told, "{net} {avoid:?}");
            let extra = [&trips[..], avoid].concat();
            assert!(ok(&itineraries(net, &extra)) == gone, "{net} {avoid:?}");
        }
    }
    // those of other modes have no such metres
    let walks = ok(&itineraries(
        &nets[0],
        &["--mode", "WALK", "--drop-geometry"],
    ));
    assert!(walks.lines().next().unwrap().ends_with(columns));
    assert!(walks.lines().skip(1).all(|l| l.ends_with(",,,,")));

    let avoid = ["--avoid", "unpaved"];
    let named = [&plain[..], &avoid].concat();
    fails(
        &directions(&pbf, &named),
        2,
        "build it with --road-features",
    );
    fails(&directions(&nets[0], &["--avoid", "sand"]), 2, "sand");
    let car = ["--mode", "CAR", "--avoid", "toll"];
    fails(&itineraries(&pbf, &car), 2, "build it with --road-features");
    for mode in ["WALK", "CAR,TRANSIT"] {
        let extra = ["--mode", mode, "--avoid", "toll"];
        fails(&itineraries(&nets[0], &extra), 2, "--mode CAR alone");
    }
    for option in ["--road-features", "--surface-speeds"] {
        let e = run(&["info", &nets[0], option]);
        fails(
            &e,
            2,
            &format!("{option} goes with a network that is built"),
        );
    }

    // every street of the sample is paved or taken for it
    let seconds = |extra: &[&str]| {
        let extra = [&["--drop-geometry"][..], &plain, extra].concat();
        let table = ok(&directions(&pbf, &extra));
        let of = |l: &str| l.rsplit(',').nth(4).unwrap().parse::<i64>().unwrap();
        table.lines().skip(1).map(of).sum::<i64>()
    };
    let usual = seconds(&[]);
    assert!(usual > 100_000);
    assert!(seconds(&["--surface-speeds"]) >= usual);
    assert_eq!(seconds(&["--surface-speeds=gravel=0.5, earth=0.1"]), {
        seconds(&["--surface-speeds"])
    });
    assert!(seconds(&["--surface-speeds=paved=0.5,rough_paved=0.5"]) > usual * 5 / 4);
    for (wrong, needle) in [
        ("gravel", "NAME=VALUE"),
        ("gravel=much", "NAME=VALUE"),
        ("stone=0.5", "a name among paved, rough_paved"),
        ("gravel=5", "gravel must be"),
        ("bad=0", "bad must be"),
    ] {
        let e = run(&["info", &pbf, &format!("--surface-speeds={wrong}")]);
        fails(&e, 2, needle);
    }
}

/// The same with road features, on the river of `tools/river_sample.py`:
/// what each package must give with `avoid`, as the directions, the answers of
/// OSRM and the itineraries, with streets slowed by their surface, and for the
/// street edges.
#[test]
fn road_features_the_packages_compare_with() {
    let data = format!("{}/../../js/tests/data", env!("CARGO_MANIFEST_DIR"));
    let (river, pts) = (
        format!("{data}/river_osm.pbf"),
        format!("{data}/river_points.csv"),
    );
    let call = |command: &str, extra: &[&str]| {
        let mut a = vec![command, &river, "--road-features", "-q"];
        a.extend(["--origins", &pts, "--all-to-all"]);
        a.extend(DEP);
        a.extend(extra);
        ok(&run(&a))
    };
    let all = ["--avoid", "toll,ferry,unpaved"];
    let named = ["--street-names"];
    let table = call("directions", &[&named[..], &all].concat());
    assert!(table.contains(",ferry,") || table.contains(",ferry\n"));
    let osrm = ["--avoid", "toll", "--format", "osrm"];
    let osrm = call("directions", &[&named[..], &osrm].concat());
    assert!(osrm.contains("\"classes\":[\"ferry\"]"));
    let trips = ["--mode", "CAR", "--drop-geometry"];
    // tolls are given up where the others take longer
    let limit = ["--max-car-time", "13"];
    let gone = call("itineraries", &[&trips[..], &all, &limit].concat());
    let ends = |with: &str| gone.lines().any(|l| l.ends_with(with));
    assert!(
        ends(",toll") && ends(",toll;ferry") && ends(",0,0,0,"),
        "{gone}"
    );
    // the first street edge of each way, of the 414 there are
    let edges = |ids: &str, extra: &[&str]| {
        let mut a = vec!["street-edges", &river, "--edge-ids", ids, "-q"];
        a.extend(extra);
        ok(&run(&a))
    };
    let marked = ["--street-names", "--road-features"];
    let ids: Vec<String> = (0..414).map(|e| e.to_string()).collect();
    let every = edges(&ids.join(","), &marked);
    let mut ways = std::collections::HashSet::new();
    let way = |l: &str| l.split(',').nth(1).unwrap().to_string();
    let firsts: String = every
        .lines()
        .filter(|l| ways.insert(way(l)))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(firsts.lines().count(), 1 + 40);
    let (names, rows) = firsts.split_once('\n').unwrap();
    assert!(names.ends_with(",ramp,length_m,surface,toll,ferry,unpaved"));
    for (street, with) in [
        ("River Bridge", ",paved,true,false,false"),
        ("Old Causeway", ",gravel,false,false,true"),
        ("River Ferry", ",,false,true,false"),
        ("Farm Lane", ",,false,false,true"),
        ("West Street 3", ",rough_paved,false,false,false"),
        ("Chapel Lane", ",earth,false,false,true"),
    ] {
        let row = rows.lines().find(|l| l.contains(street)).unwrap();
        assert!(row.ends_with(with), "{row}");
    }
    // without road features there are no such columns (the ids are others,
    // for there are no ferries, but the first are the same)
    let few = "0,14,28,392,394";
    let cut = |table: &str| -> Vec<String> {
        let cells = |l: &str| l.split(',').take(12).collect::<Vec<_>>().join(",");
        table.lines().map(cells).collect()
    };
    let plain = edges(few, &named);
    let with = edges(few, &marked);
    assert_eq!(plain.lines().collect::<Vec<_>>(), cut(&with));
    let speeds = ["--surface-speeds=gravel=0.5,rough_paved=0.4"];
    let slower = call("itineraries", &[&trips[..], &speeds].concat());
    same_in_each_package(&[
        (
            "river_points.csv",
            &std::fs::read_to_string(&pts).unwrap().replace('\r', ""),
        ),
        ("river_directions.csv", &table),
        ("river_directions.jsonl", &osrm),
        ("river_itineraries.csv", &gone),
        ("river_itineraries_slower.csv", &slower),
        ("river_street_edges.csv", &firsts),
    ]);
}
