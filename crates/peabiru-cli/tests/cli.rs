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
        "matrix",
        "expanded",
        "arrival",
        "accessibility",
        "isochrone",
        "locate",
        "catchment",
        "itineraries",
        "pareto",
        "options",
        "snap",
        "network",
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
    let f = tmp(if with { "schools.csv" } else { "others.csv" });
    std::fs::write(&f, out.join("\n") + "\n").unwrap();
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
    newer[8] = 2;
    std::fs::write(&cut, &newer).unwrap();
    fails(
        &run(&["info", cut.to_str().unwrap()]),
        1,
        "reads format 1 only: build the network again",
    );
    fails(
        &run(&["info", SPO, "--save-network", "/no/such/dir/x.network"]),
        1,
        "/no/such/dir/x.network",
    );
}
