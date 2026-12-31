//! `peabiru car-directions`: how long a process that opens or reads a saved
//! network waits for its first driving directions, and whether another
//! network gives the same ones (`bench/mapped-network`).

use super::cli::{self, runtime_error, usage_error};
use peabiru_core::{
    driving_directions, snap_to_street, DrivingParams, Maneuver, Network, SnapParams,
};
use std::time::Instant;

pub const USAGE: &str =
    "peabiru car-directions <saved network> <pairs.csv> [--load 1] [--trips N] [--compare other.net]\n                                             \
     (driving directions of the pairs that `car-trips --out` wrote, one at a time:\n                                             \
     --load reads the file whole; --compare tells the pairs that differ on another)";

type Point = (f64, f64);

/// The first four columns of a file of `car-trips --out`.
fn read_pairs(cmd: &str, file: &str) -> Vec<(Point, Point)> {
    let text = std::fs::read_to_string(file)
        .unwrap_or_else(|e| runtime_error(cmd, format!("{file}: {e}")));
    let pair = |line: &str| {
        let mut x = line.split(',').map(|x| cli::float(cmd, file, x));
        let mut next = || x.next().unwrap_or(f64::NAN);
        ((next(), next()), (next(), next()))
    };
    let four = |l: &str| l.split(',').take(4).collect::<Vec<_>>().join(",");
    text.lines().skip(1).map(|l| pair(&four(l))).collect()
}

pub fn run(args: &[String]) {
    let cmd = "car-directions";
    let [path, pairs, rest @ ..] = args else {
        usage_error(cmd, "expected <saved network> <pairs.csv> [options]");
    };
    let (mut load, mut trips, mut other) = (false, usize::MAX, None);
    let mut i = 0;
    while i < rest.len() {
        let v = cli::value(cmd, rest, i);
        match rest[i].as_str() {
            "--load" => load = v == "1",
            "--trips" => trips = cli::size(cmd, "--trips", v),
            "--compare" => other = Some(v.to_string()),
            name => usage_error(cmd, format!("unknown option '{name}'")),
        }
        i += 2;
    }
    let mut pairs = read_pairs(cmd, pairs);
    pairs.truncate(trips);
    let mut p = DrivingParams::default();
    // any trip of a country
    (p.max_car_time, p.max_trip_duration) = (30_000, 30_000);
    p.n_threads = 1;
    let told = |net: &Network, (from, to): (Point, Point)| -> Vec<Maneuver> {
        let all = driving_directions(net, &[from], &[to], &p);
        all.unwrap_or_else(|e| runtime_error(cmd, e)).remove(0)
    };
    let read = |path: &str| {
        let net = match load {
            true => Network::load(path),
            false => Network::open(path),
        };
        net.unwrap_or_else(|e| runtime_error(cmd, e))
    };
    let ms = |t: Instant| 1e3 * t.elapsed().as_secs_f64();
    let start = Instant::now();
    let net = read(path);
    println!("opened\t{:.3} ms", ms(start));
    if let Some(other) = other {
        compare(cmd, &net, &read(&other), &pairs, told);
        return;
    }
    let (mut times, mut maneuvers) = (Vec::new(), 0);
    for (i, &pair) in pairs.iter().enumerate() {
        let t = Instant::now();
        maneuvers += told(&net, pair).len();
        times.push(ms(t));
        if i == 0 {
            println!("first answer\t{:.3} ms after the start", ms(start));
        }
    }
    times.sort_by(f64::total_cmp);
    if let Some(last) = times.len().checked_sub(1) {
        println!(
            "trips\t{}, {maneuvers} maneuvers; milliseconds: mean {:.3}, median {:.3}, 95% {:.3}, most {:.3}",
            times.len(),
            times.iter().sum::<f64>() / times.len() as f64,
            times[last / 2],
            times[last * 95 / 100],
            times[last]
        );
    }
}

fn compare(
    cmd: &str,
    a: &Network,
    b: &Network,
    pairs: &[(Point, Point)],
    told: impl Fn(&Network, (Point, Point)) -> Vec<Maneuver>,
) {
    let points: Vec<Point> = pairs.iter().flat_map(|p| [p.0, p.1]).collect();
    // not by the number of the street, which is another in each network
    let place = |net: &Network| -> Vec<Option<(f64, f64)>> {
        let at = |&(lat, lon): &Point| {
            let on = snap_to_street(net, lat, lon, &SnapParams::default());
            on.unwrap_or_else(|e| runtime_error(cmd, e))
                .map(|s| (s.lat, s.lon))
        };
        points.iter().map(at).collect()
    };
    let (pa, pb) = (place(a), place(b));
    let linked = pa.iter().zip(&pb).filter(|(a, b)| a != b).count();
    let (mut seconds, mut differ, mut trips) = (0, 0, 0);
    for &pair in pairs {
        let (x, y) = (told(a, pair), told(b, pair));
        let total = |m: &[Maneuver]| -> Option<i64> {
            (!m.is_empty()).then(|| m.iter().map(|m| i64::from(m.duration)).sum())
        };
        trips += usize::from(!x.is_empty());
        seconds += usize::from(total(&x) != total(&y));
        differ += usize::from(x != y);
    }
    println!(
        "compared\t{} pairs, {trips} with a trip, {seconds} of other seconds, {differ} of other \
         directions; {linked} of {} points linked elsewhere",
        pairs.len(),
        points.len()
    );
}
