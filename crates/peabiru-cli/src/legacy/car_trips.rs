//! `peabiru car-trips`: car trips between random points by the car
//! hierarchy and by the search, compared and timed (`bench/car-hierarchy`).

use super::cli::{self, runtime_error, usage_error};
use peabiru_core::unstable::{
    check_car_hierarchy, edge, make_car_hierarchy, via_way_restrictions, CarPair, CarPairTrip,
};
use peabiru_core::{BuildOptions, Network};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

pub const USAGE: &str =
    "peabiru car-trips <network> [--make 1] [--save out.net] [--verify 1] [--pairs 1000] [--points points.csv]\n                                             \
     [--near km] [--restrictions 1] [--limit min] [--heading 1] [--by both|hierarchy|search] [--seed 1]\n                                             \
     [--threads 0] [--out trips.csv]\n                                             \
     (car trips by the car hierarchy and by the search: seconds, nodes and times;\n                                             \
     --make adds the hierarchy to a network without it)";

struct Options {
    make: bool,
    verify: bool,
    save: Option<String>,
    pairs: usize,
    points: Option<String>,
    near_km: Option<f64>,
    /// From where a restriction with via ways starts.
    restrictions: bool,
    limit_s: i32,
    heading: bool,
    hierarchy: bool,
    search: bool,
    seed: u64,
    threads: usize,
    out: Option<String>,
}

/// Pseudo-random numbers (splitmix64), the same on every machine.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// Between -1 and 1.
    fn around(&mut self) -> f64 {
        self.below(2_000_001) as f64 / 1e6 - 1.0
    }
}

/// One of the two on one pair.
#[derive(Clone)]
struct Run {
    trip: Option<CarPairTrip>,
    settled: u64,
    seconds: f64,
    /// Whether the edges add up to the seconds of the trip.
    adds_up: bool,
}

struct Row {
    from: (f64, f64),
    to: (f64, f64),
    hierarchy: Option<Run>,
    search: Option<Run>,
}

pub fn run(args: &[String]) {
    let cmd = "car-trips";
    let Some(path) = args.first().filter(|a| !a.starts_with("--")) else {
        usage_error(cmd, "expected <network> [options]");
    };
    let mut o = Options {
        make: false,
        verify: false,
        save: None,
        pairs: 1000,
        points: None,
        near_km: None,
        restrictions: false,
        limit_s: 0,
        heading: false,
        hierarchy: true,
        search: true,
        seed: 1,
        threads: 0,
        out: None,
    };
    let mut i = 1;
    while i < args.len() {
        let name = args[i].as_str();
        let v = cli::value(cmd, args, i);
        match name {
            "--make" => o.make = v == "1",
            "--verify" => o.verify = v == "1",
            "--save" => o.save = Some(v.to_string()),
            "--pairs" => o.pairs = cli::size(cmd, name, v),
            "--points" => o.points = Some(v.to_string()),
            "--near" => o.near_km = Some(cli::float(cmd, name, v)),
            "--restrictions" => o.restrictions = v == "1",
            "--limit" => o.limit_s = 60 * cli::count(cmd, name, v),
            "--heading" => o.heading = v == "1",
            "--by" => {
                o.hierarchy = v != "search";
                o.search = v != "hierarchy";
            }
            "--seed" => o.seed = cli::size(cmd, name, v) as u64,
            "--threads" => o.threads = cli::size(cmd, name, v),
            "--out" => o.out = Some(v.to_string()),
            _ => usage_error(cmd, format!("unknown option '{name}'")),
        }
        i += 2;
    }
    let t = Instant::now();
    let mut net = open(cmd, path, o.threads);
    println!(
        "network\tread or built in {:.2} s",
        t.elapsed().as_secs_f64()
    );
    if o.make {
        make(&mut net, o.threads);
    }
    let s = net.street();
    if o.verify {
        let t = Instant::now();
        check_car_hierarchy(s).unwrap_or_else(|e| runtime_error(cmd, e));
        println!("verified\tin {:.2} s", t.elapsed().as_secs_f64());
    }
    println!(
        "streets\t{} vertices, {} directed edges, {} turn restrictions, {} of them with via ways",
        s.n_vertices(),
        s.n_edges(),
        s.n_restrictions(),
        via_way_restrictions(s).len()
    );
    if let Some(out) = &o.save {
        let t = Instant::now();
        net.save(out).unwrap_or_else(|e| runtime_error(cmd, e));
        println!("saved\t{out} in {:.2} s", t.elapsed().as_secs_f64());
    }
    let pairs = pairs(cmd, &net, &o);
    if pairs.is_empty() {
        return;
    }
    if o.search {
        // what the first search of a process makes, apart from the rest
        let t = Instant::now();
        let some = pairs
            .iter()
            .find_map(|&(a, b)| CarPair::link(net.street(), a, b));
        if let Some(p) = some {
            let _ = p.trip(net.street(), false, None, 1);
        }
        println!(
            "search\tfirst trip of the process in {:.2} s",
            t.elapsed().as_secs_f64()
        );
    }
    let rows = route(cmd, &net, &o, &pairs);
    report(&rows, &o);
    if let Some(out) = &o.out {
        write(cmd, out, &rows);
    }
}

/// A saved network, or that of a directory or an extract.
fn open(cmd: &str, path: &str, threads: usize) -> Network {
    let mut opts = BuildOptions::default();
    opts.n_threads = threads;
    let net = if std::path::Path::new(path).is_dir() {
        cli::build_from_dir(cmd, path, &opts)
    } else if path.ends_with(".pbf") {
        peabiru_core::build_network(path, &opts)
    } else {
        Network::load(path)
    };
    net.unwrap_or_else(|e| runtime_error(cmd, e))
}

fn make(net: &mut Network, threads: usize) {
    let t = Instant::now();
    let mut told = 0;
    let made = make_car_hierarchy(net, threads, crate::common::cancel_token(), |done, all| {
        let tenth = 10 * done / all.max(1);
        if tenth > told {
            told = tenth;
            eprintln!(
                "{}% of {all} nodes ({:.1} s)",
                10 * tenth,
                t.elapsed().as_secs_f64()
            );
        }
    });
    let Some(m) = made else {
        std::process::exit(130);
    };
    println!("hierarchy\tmade in {:.2} s", t.elapsed().as_secs_f64());
    println!(
        "hierarchy\t{} nodes ({} for restrictions with via ways), {} arcs, {} shortcuts added, {} \
         arcs kept, {} rounds",
        m.nodes, m.restriction_nodes, m.arcs, m.shortcuts, m.kept, m.rounds
    );
}

type Pair = ((f64, f64), (f64, f64));

/// Every pair of the points of a file, or random pairs of street ends, a
/// little off them, the second near the first when asked, and the first
/// where a restriction with via ways starts when asked.
fn pairs(cmd: &str, net: &Network, o: &Options) -> Vec<Pair> {
    if let Some(file) = &o.points {
        let (_, pts) = super::read_points(cmd, file);
        return pts
            .iter()
            .flat_map(|&a| pts.iter().map(move |&b| (a, b)))
            .collect();
    }
    let s = net.street();
    let mut r = Random(o.seed);
    let mut out = Vec::with_capacity(o.pairs);
    let via = via_way_restrictions(s);
    if o.restrictions && via.is_empty() {
        runtime_error(cmd, "the network has no turn restriction with via ways");
    }
    let point = |r: &mut Random, of: &[u32]| {
        let e = match of.len() {
            0 => r.below(s.n_edges()),
            n => of[r.below(n)] as usize,
        };
        let (lat, lon) = edge(s, e).from;
        let off = 0.001;
        (
            f64::from(lat) / 1e7 + off * r.around(),
            f64::from(lon) / 1e7 + off * r.around(),
        )
    };
    let mut tries = 0;
    while out.len() < o.pairs && tries < 100 * o.pairs {
        tries += 1;
        let a = point(&mut r, if o.restrictions { &via } else { &[] });
        let b = match o.near_km {
            None => point(&mut r, &[]),
            Some(km) => {
                let d = km / 111.0;
                (
                    a.0 + d * r.around(),
                    a.1 + d * r.around() / a.0.to_radians().cos(),
                )
            }
        };
        if CarPair::link(s, a, b).is_some() {
            out.push((a, b));
        }
    }
    out
}

fn route(cmd: &str, net: &Network, o: &Options, pairs: &[Pair]) -> Vec<Row> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let n = if o.threads == 0 { cores } else { o.threads };
    let next = AtomicUsize::new(0);
    let one = |i: usize| -> Option<Row> {
        let (from, to) = pairs[i];
        let p = CarPair::link(net.street(), from, to)?;
        let heading = o.heading.then(|| p.start_edges()[i % 2]);
        let by = |hierarchy: bool| {
            let t = Instant::now();
            let (trip, settled) = p
                .trip(net.street(), hierarchy, heading, o.limit_s)
                .unwrap_or_else(|e| runtime_error(cmd, format!("{e}: {from:?} to {to:?}")));
            let seconds = t.elapsed().as_secs_f64();
            let worked_out = |t: &CarPairTrip| p.worked_out(net.street(), t) == Some(t.seconds);
            Run {
                adds_up: trip.as_ref().map_or(true, worked_out),
                trip,
                settled,
                seconds,
            }
        };
        Some(Row {
            from,
            to,
            hierarchy: o.hierarchy.then(|| by(true)),
            search: o.search.then(|| by(false)),
        })
    };
    let mut rows: Vec<(usize, Row)> = std::thread::scope(|scope| {
        let work = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= pairs.len() {
                    return mine;
                }
                mine.extend(one(i).map(|r| (i, r)));
            }
        };
        let all: Vec<_> = (0..n).map(|_| scope.spawn(work)).collect();
        all.into_iter()
            .flat_map(|h| h.join().expect("a worker"))
            .collect()
    });
    rows.sort_by_key(|r| r.0);
    rows.into_iter().map(|r| r.1).collect()
}

fn report(rows: &[Row], o: &Options) {
    for (name, runs) in [
        (
            "hierarchy",
            rows.iter()
                .filter_map(|r| r.hierarchy.as_ref())
                .collect::<Vec<_>>(),
        ),
        (
            "search",
            rows.iter().filter_map(|r| r.search.as_ref()).collect(),
        ),
    ] {
        if runs.is_empty() {
            continue;
        }
        let trips: Vec<&CarPairTrip> = runs.iter().filter_map(|r| r.trip.as_ref()).collect();
        let wrong = runs.iter().filter(|r| !r.adds_up).count();
        println!(
            "{name}\t{} pairs, {} with a trip, {wrong} that the edges do not add up to",
            runs.len(),
            trips.len()
        );
        let line = |what: &str, mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
            println!(
                "{name}\t{what}: mean {:.3}, median {:.3}, 95% {:.3}, most {:.3}",
                v.iter().sum::<f64>() / v.len() as f64,
                at(0.5),
                at(0.95),
                at(1.0)
            );
        };
        line(
            "milliseconds",
            runs.iter().map(|r| 1e3 * r.seconds).collect(),
        );
        line("nodes", runs.iter().map(|r| r.settled as f64).collect());
        if !trips.is_empty() {
            line(
                "minutes of the trips",
                trips.iter().map(|t| f64::from(t.seconds) / 60.0).collect(),
            );
        }
    }
    if o.hierarchy && o.search {
        let both = || {
            rows.iter().map(|r| {
                let get = |x: &Option<Run>| x.as_ref().and_then(|x| x.trip.clone());
                (get(&r.hierarchy), get(&r.search))
            })
        };
        let seconds = |t: &Option<CarPairTrip>| t.as_ref().map(|t| t.seconds);
        let differ = both().filter(|(a, b)| seconds(a) != seconds(b)).count();
        let ways = both()
            .filter(|(a, b)| a != b && seconds(a) == seconds(b))
            .count();
        println!(
            "compared\t{} pairs, {differ} of other seconds, {ways} of the same seconds by another way",
            rows.len()
        );
    }
}

fn write(cmd: &str, out: &str, rows: &[Row]) {
    let mut csv = String::from(
        "from_lat,from_lon,to_lat,to_lon,hierarchy_s,hierarchy_mm,hierarchy_nodes,hierarchy_ms,\
         search_s,search_mm,search_nodes,search_ms\n",
    );
    for r in rows {
        let cells = |x: &Option<Run>| match x {
            None => ",,,".to_string(),
            Some(x) => {
                let (s, mm) = x.trip.as_ref().map_or_else(Default::default, |t| {
                    (t.seconds.to_string(), t.distance_mm.to_string())
                });
                format!("{s},{mm},{},{:.3}", x.settled, 1e3 * x.seconds)
            }
        };
        csv.push_str(&format!(
            "{},{},{},{},{},{}\n",
            r.from.0,
            r.from.1,
            r.to.0,
            r.to.1,
            cells(&r.hierarchy),
            cells(&r.search)
        ));
    }
    cli::write_file(cmd, out, csv);
}
