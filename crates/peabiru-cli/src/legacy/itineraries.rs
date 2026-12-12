//! `peabiru itineraries`: `detailed_itineraries()` (no fares),
//! origin `i` to destination `i`, written as CSV with the geometry as WKT
//! (coordinates in shortest round-trip form).

use super::cli::{self, runtime_error, usage_error};
use peabiru_core::{detailed_itineraries_noted, BuildOptions, ItineraryParams, Mode, TransitMode};
use std::fmt::Write as _;
use std::time::Instant;

pub const USAGE: &str = "peabiru itineraries <dir> <origins.csv> <destinations.csv> <out.csv> \
     [--mode WALK|BICYCLE|CAR] [--transit MODES] [--egress WALK] [--date YYYY-MM-DD] \
     [--time HH:MM:SS] [--tw 10] [--max-walk 120] [--max-bike 120] [--max-car 120] \
     [--max-trip 120] [--walk-speed 3.6] [--bike-speed 12] [--max-rides 3] [--max-lts 2] \
     [--threads 0]";

fn mode(cmd: &str, v: &str) -> Mode {
    match v {
        "WALK" => Mode::Walk,
        "BICYCLE" => Mode::Bicycle,
        "CAR" => Mode::Car,
        _ => usage_error(cmd, format!("unknown street mode '{v}'")),
    }
}

/// The fields of one leg's row before its geometry.
struct LegRow<'a> {
    from: &'a str,
    to: &'a str,
    option: u32,
    departure_time: &'a str,
    total_duration: f64,
    total_distance: i32,
    segment: usize,
    mode: &'a str,
    segment_duration: f64,
    wait: f64,
    distance: i32,
    route: &'a str,
}

impl LegRow<'_> {
    /// Ids come from the user's points and routes from GTFS, so text
    /// fields are quoted as RFC 4180 wants when they hold a comma, quote or
    /// line break ([`super::expanded::field`]). A leading `=`, `+`, `-` or
    /// `@` is left as it is: this is a benchmark driver's file, not a
    /// spreadsheet export.
    fn write(&self, s: &mut String) {
        use super::expanded::field;
        let _ = write!(
            s,
            "{},{},{},{},{},{},{},{},{},{},{},{}",
            field(self.from),
            field(self.to),
            self.option,
            field(self.departure_time),
            self.total_duration,
            self.total_distance,
            self.segment,
            field(self.mode),
            self.segment_duration,
            self.wait,
            self.distance,
            field(self.route)
        );
    }
}

pub fn run(args: &[String]) {
    let cmd = "itineraries";
    if args.len() < 4 {
        usage_error(cmd, USAGE);
    }
    let (dir, origins, dests, out) = (&args[0], &args[1], &args[2], &args[3]);
    let mut p = ItineraryParams::default();
    // test switch: every FastRaptor trip fails, so every pair goes to McRAPTOR
    p.fail_fast_raptor = std::env::var_os("PEABIRU_FAIL_FAST_RAPTOR").is_some_and(|v| v == "1");
    p.scenario = super::cli::scenario(cmd);
    let mut i = 4;
    while i < args.len() {
        let name = args[i].as_str();
        let v = cli::value(cmd, args, i);
        match name {
            "--mode" => p.mode = mode(cmd, v),
            "--egress" => p.egress_mode = mode(cmd, v),
            "--transit" => {
                p.transit_modes = if v == "TRANSIT" {
                    TransitMode::ALL.to_vec()
                } else {
                    v.split(',')
                        .map(|m| {
                            TransitMode::from_name(m)
                                .unwrap_or_else(|| usage_error(cmd, format!("unknown mode '{m}'")))
                        })
                        .collect()
                }
            }
            "--date" => p.date = cli::date(cmd, name, v),
            "--time" => p.departure_time = cli::time_of_day(cmd, name, v),
            "--tw" => p.time_window = cli::count(cmd, name, v),
            "--max-walk" => p.max_walk_time = cli::count(cmd, name, v),
            "--max-bike" => p.max_bike_time = cli::count(cmd, name, v),
            "--max-car" => p.max_car_time = cli::count(cmd, name, v),
            "--max-trip" => p.max_trip_duration = cli::count(cmd, name, v),
            "--walk-speed" => p.walk_speed = cli::float(cmd, name, v),
            "--bike-speed" => p.bike_speed = cli::float(cmd, name, v),
            "--max-rides" => p.max_rides = cli::size(cmd, name, v),
            "--max-lts" => p.max_lts = cli::count(cmd, name, v),
            "--threads" => p.n_threads = cli::size(cmd, name, v),
            _ => usage_error(cmd, format!("unknown option '{name}'")),
        }
        i += 2;
    }
    let (oid, opts) = super::read_points(cmd, origins);
    let (did, dpts) = super::read_points(cmd, dests);
    if opts.len() != dpts.len() {
        runtime_error(cmd, "origins and destinations must have as many rows");
    }
    let t0 = Instant::now();
    let net = cli::build_from_dir(cmd, dir, &BuildOptions::default())
        .unwrap_or_else(|e| runtime_error(cmd, e));
    let t1 = Instant::now();
    let (res, notes) = detailed_itineraries_noted(&net, &opts, &dpts, &p)
        .unwrap_or_else(|e| runtime_error(cmd, e));
    for w in notes.warnings(opts.len()) {
        eprintln!("warning: {w}");
    }
    // this command's table has no expected_wait column
    if notes.expected_waits {
        runtime_error(
            cmd,
            "the network has frequency-based trips, whose rides have expected waits: use \
             `peabiru itineraries`, which reports them",
        );
    }
    if !notes.mcraptor_fallbacks.is_empty() {
        let pairs: Vec<String> = notes
            .mcraptor_fallbacks
            .iter()
            .map(|i| (i + 1).to_string())
            .collect();
        eprintln!(
            "{} pairs planned again with the multi-criteria router (the fastest-trip router's path \
             failed): {}",
            pairs.len(),
            pairs.join(",")
        );
    }
    let t2 = Instant::now();
    let mut s = String::from(
        "from_id,to_id,option,departure_time,total_duration,total_distance,segment,mode,\
         segment_duration,wait,distance,route,geometry\n",
    );
    for (k, its) in res.iter().enumerate() {
        for it in its {
            for (j, l) in it.legs.iter().enumerate() {
                LegRow {
                    from: &oid[k],
                    to: &did[k],
                    option: it.option,
                    departure_time: &it.departure_time,
                    total_duration: it.total_duration,
                    total_distance: it.total_distance,
                    segment: j + 1,
                    mode: &l.mode,
                    segment_duration: l.segment_duration,
                    wait: l.wait,
                    distance: l.distance,
                    route: &l.route,
                }
                .write(&mut s);
                s.push_str(",\"LINESTRING (");
                for (n, c) in l.geometry.iter().enumerate() {
                    if n > 0 {
                        s.push_str(", ");
                    }
                    let _ = write!(s, "{:?} {:?}", c[0], c[1]);
                }
                s.push_str(")\"\n");
            }
        }
    }
    cli::write_file(cmd, out, s);
    eprintln!(
        "build {:.2}s itineraries {:.2}s",
        (t1 - t0).as_secs_f64(),
        (t2 - t1).as_secs_f64()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_fields_are_quoted() {
        let mut s = String::new();
        LegRow {
            from: "o,1",
            to: "d1",
            option: 1,
            departure_time: "14:00:00",
            total_duration: 1.5,
            total_distance: 100,
            segment: 1,
            mode: "BUS",
            segment_duration: 1.5,
            wait: 0.0,
            distance: 100,
            route: "Linha 1, \"Centro\"",
        }
        .write(&mut s);
        assert_eq!(
            s,
            "\"o,1\",d1,1,14:00:00,1.5,100,1,BUS,1.5,0,100,\"Linha 1, \"\"Centro\"\"\""
        );
    }
}
