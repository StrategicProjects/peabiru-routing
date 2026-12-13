//! Planning tables: the timetable as tables, the supply and the fleet of a
//! day, a table of demand loaded on public transport by the two methods,
//! the load against the capacity of the vehicles, and the network kept in
//! a file.
//!
//! ```sh
//! cargo run --release -p peabiru-core --example planning [network_dir]
//! ```

mod common;

use peabiru_core::{
    assign_demand, build_from_dir, transit_patterns, transit_supply, transit_vehicles,
    AssignMethod, AssignParams, BuildOptions, CapacityRule, Network, SupplyParams, TransitMode,
    VehicleCapacity, VehiclesParams,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = common::data_dir();
    let points = common::read_points(&dir, &[]);
    let mut opts = BuildOptions::default();
    opts.n_threads = 2;
    let net = build_from_dir(&dir, &opts)?;
    let date = 20190513;

    // The timetable as tables: patterns, their stops, their trips, and the
    // periods of the trips that run by frequency (stop times on request).
    let tables = transit_patterns(&net, false)?;
    println!(
        "{} patterns, {} stops in patterns, {} trips, {} frequency periods",
        tables.patterns.pattern.len(),
        tables.pattern_stops.pattern.len(),
        tables.trips.trip_id.len(),
        tables.frequencies.trip_id.len()
    );

    // The supply of the morning peak, per route and direction.
    let mut sp = SupplyParams::default();
    sp.time_bands = vec![(6 * 3600, 9 * 3600)];
    let supply = transit_supply(&net, date, &sp)?;
    if let Some(note) = supply.direction_note() {
        println!("note: {note}");
    }
    for i in 0..supply.route_id.len().min(3) {
        println!(
            "route {}: {} trips, a departure every {:.1} min, {:.1} vehicle-hours",
            supply.route_id[i],
            supply.trips[i],
            supply.headway_mean[i].unwrap_or(f64::NAN) / 60.0,
            supply.vehicle_hours[i]
        );
    }

    // The vehicles that run the trips of the day.
    let fleet = transit_vehicles(&net, date, &VehiclesParams::default())?;
    let all = fleet.summary.route_id.iter().position(Option::is_none);
    if let Some(i) = all {
        println!(
            "{} vehicles for {} trips, at most {} at the same time",
            fleet.summary.vehicles[i], fleet.summary.trips[i], fleet.summary.peak_vehicles[i]
        );
    }

    // Ten trips between every two different points, leaving from 14:00 to
    // 15:00, loaded on public transport by the two methods.
    let n = points.coords.len() as u32;
    let demand: Vec<(u32, u32, f64)> = (0..n)
        .flat_map(|o| (0..n).filter(move |&d| d != o).map(move |d| (o, d, 10.0)))
        .collect();
    let mut ap = AssignParams::default();
    ap.date = date;
    ap.departure_time = 14 * 3600;
    ap.time_window = 60;
    ap.n_threads = 2;
    for method in [AssignMethod::Shortest, AssignMethod::FrequencyShare] {
        ap.method = method;
        let loaded = assign_demand(&net, &points.coords, &points.coords, &demand, &ap)?;
        let sum = |v: &[f64]| v.iter().sum::<f64>();
        let busiest = (0..loaded.segments.load.len())
            .max_by(|&a, &b| loaded.segments.load[a].total_cmp(&loaded.segments.load[b]));
        println!(
            "{method:?}: {:.0} trips on public transport, {:.0} direct, {:.0} unassigned; {:.0} boardings on {} routes",
            sum(&loaded.pairs.assigned),
            sum(&loaded.pairs.direct),
            sum(&loaded.pairs.unassigned),
            sum(&loaded.routes.boardings),
            loaded.routes.route_id.len()
        );
        if let Some(s) = busiest {
            println!(
                "  the busiest segment: route {}, {} to {}, {:.0} passengers",
                loaded.segments.route_id[s],
                loaded.segments.from_stop_id[s],
                loaded.segments.to_stop_id[s],
                loaded.segments.load[s]
            );
        }
    }

    // The load of each trip (method shortest only): the fullest trip
    // between two stops. On this sample every trip runs by frequency, and
    // its rows are per period, all the vehicles of the period together.
    ap.method = AssignMethod::Shortest;
    ap.by_trip = true;
    let loaded = assign_demand(&net, &points.coords, &points.coords, &demand, &ap)?;
    if let Some(trips) = &loaded.trips {
        let fullest =
            (0..trips.load.len()).max_by(|&a, &b| trips.load[a].total_cmp(&trips.load[b]));
        if let Some(k) = fullest {
            let period = trips.frequency_start[k].map_or_else(String::new, |s| {
                format!(" (period from {:02}:{:02})", s / 3600, s / 60 % 60)
            });
            println!(
                "the fullest trip: {}{period}, {} to {}, {:.0} passengers",
                trips.trip_id[k], trips.from_stop_id[k], trips.to_stop_id[k], trips.load[k]
            );
        }
    }

    // The load against the capacity of the vehicles: 1200 passengers a
    // train, 80 a bus. Where the demand goes does not change; the tables
    // gain the capacity of the vehicles that carry each load and the load
    // factor, load over capacity.
    ap.capacity = Some(VehicleCapacity::Rules(vec![
        CapacityRule::Mode {
            mode: TransitMode::Subway,
            capacity: 1200.0,
        },
        CapacityRule::Mode {
            mode: TransitMode::Bus,
            capacity: 80.0,
        },
    ]));
    let against = assign_demand(&net, &points.coords, &points.coords, &demand, &ap)?;
    let r = &against.routes;
    if let Some(factor) = &r.max_load_factor {
        let fullest = (0..factor.len())
            .filter(|&k| factor[k].is_some())
            .max_by(|&a, &b| factor[a].unwrap().total_cmp(&factor[b].unwrap()));
        if let Some(k) = fullest {
            let from = r.max_load_factor_from_stop_id.as_ref().unwrap();
            let to = r.max_load_factor_to_stop_id.as_ref().unwrap();
            println!(
                "the route fullest for its vehicles: {}, {} to {}, load factor {:.2}",
                r.route_id[k],
                from[k].as_deref().unwrap_or(""),
                to[k].as_deref().unwrap_or(""),
                factor[k].unwrap()
            );
        }
    }

    // The network kept in a file, and read back without building it again.
    let file = std::env::temp_dir().join(format!("peabiru-example-{}.network", std::process::id()));
    net.save(&file)?;
    let again = Network::load(&file)?;
    let size = std::fs::metadata(&file)?.len();
    std::fs::remove_file(&file)?;
    let same = transit_patterns(&again, false)?.trips.trip_id == tables.trips.trip_id;
    println!(
        "saved in {:.1} MB; the network read back has the same trips: {same}",
        size as f64 / 1e6
    );
    Ok(())
}
