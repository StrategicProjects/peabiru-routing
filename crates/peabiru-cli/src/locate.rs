//! `peabiru locate` and `peabiru catchment`: the location models of the
//! core on the travel times from the demand points to the sites, routed
//! on a network or read from a table (`--travel-times`); and `peabiru
//! distance`, which makes such a table from straight-line distances.

use crate::access::decay;
use crate::app::{
    CatchmentArgs, CatchmentTable, DistanceArgs, LocateArgs, LocateTable, NetworkArgs,
    TimesOrNetworkArgs,
};
use crate::common::*;
use crate::matrix::{engine, swap_od, Call};
use peabiru_core::{
    distance_pairs, floating_catchment, locate_facilities, CostTable, DecayFunction,
    FloatingCatchmentParams, LocationModel, LocationParams,
};
use std::collections::HashMap;
use std::path::Path;

/// What both commands route with.
struct Routing<'a> {
    net: &'a TimesOrNetworkArgs,
    mode: &'a crate::app::ModeArgs,
    transit: &'a crate::app::TransitArgs,
    street: &'a crate::app::StreetArgs,
    draws: &'a crate::app::DrawArgs,
    fares: &'a crate::app::FareArgs,
    scenario: &'a crate::app::ScenarioArgs,
    percentile: &'a str,
    street_engine: crate::app::Engine,
}

/// A set of points and whether it has coordinates: with `--travel-times`
/// only the ids are needed, and `lon` and `lat` are written when the file
/// has both.
struct Table {
    points: Points,
    coords: bool,
}

impl Table {
    /// The header of a table of these points: `id`, `lon` and `lat` when
    /// they have them, and `rest`.
    fn header<'a>(&self, rest: &[&'a str]) -> Vec<&'a str> {
        let mut h = vec!["id"];
        if self.coords {
            h.extend(["lon", "lat"]);
        }
        h.extend(rest);
        h
    }

    /// The row of point `i`, with the values of `rest`.
    fn row(&self, i: usize, rest: Vec<String>) -> Vec<String> {
        let mut r = vec![self.points.ids[i].clone()];
        if self.coords {
            r.push(num(self.points.coords[i].1));
            r.push(num(self.points.coords[i].0));
        }
        r.extend(rest);
        r
    }
}

/// The points of a CSV file and the numeric `columns` asked for: to be
/// routed (`id`, `lon`, `lat`), or only their `id` (the coordinates are
/// kept when the file has both columns).
fn read_table(ctx: &Ctx, path: &Path, what: &str, routed: bool, columns: &[String]) -> Res<Table> {
    if routed {
        return Ok(Table {
            points: read_points(ctx, path, what, true, columns)?,
            coords: true,
        });
    }
    let csv = Csv::read(path)?;
    let ci = csv.col("id")?;
    let pos = |name: &str| csv.header.iter().position(|h| h == name);
    let lonlat = pos("lon").zip(pos("lat"));
    let cols: Vec<usize> = columns.iter().map(|c| csv.col(c)).collect::<Res<_>>()?;
    let n = csv.rows.len();
    let mut p = Points {
        ids: Vec::with_capacity(n),
        coords: Vec::with_capacity(n),
        columns: vec![Vec::with_capacity(n); cols.len()],
    };
    let mut seen = std::collections::HashSet::new();
    let mut missing = vec![0usize; cols.len()];
    for r in 0..n {
        let id = csv.get(r, ci);
        if !seen.insert(id) {
            return Err(runtime(format!(
                "{}: the {what} must not have duplicated ids (\"{id}\")",
                path.display()
            )));
        }
        p.ids.push(id.to_string());
        p.coords.push(match lonlat {
            Some((clon, clat)) => (
                csv.num(r, clat)?.unwrap_or(f64::NAN),
                csv.num(r, clon)?.unwrap_or(f64::NAN),
            ),
            None => (f64::NAN, f64::NAN),
        });
        for (k, &c) in cols.iter().enumerate() {
            match csv.num(r, c)? {
                Some(x) if !x.is_finite() => {
                    return Err(runtime(format!(
                        "{}:{}: {} must be finite",
                        path.display(),
                        r + 2,
                        columns[k]
                    )))
                }
                Some(x) => p.columns[k].push(x),
                None => {
                    missing[k] += 1;
                    p.columns[k].push(0.0);
                }
            }
        }
    }
    for (k, n) in missing.iter().enumerate() {
        if *n > 0 {
            ctx.warn(format!(
                "'{}' has {n} missing value(s), treated as 0",
                columns[k]
            ));
        }
    }
    Ok(Table {
        points: p,
        coords: lonlat.is_some(),
    })
}

/// The table of `--travel-times`: the pairs of a demand point (`from_id`)
/// and a site (`to_id`) with a time in `travel_time_pXX` for the
/// percentile, else in `travel_time`, else a `distance`. Rows of other
/// points are ignored and a pair with no time is unreachable.
fn table_costs(path: &Path, percentile: &str, demand: &Points, sites: &Points) -> Res<CostTable> {
    let pct = percentiles(&[percentile.to_string()])?[0];
    let csv = Csv::read(path)?;
    let named = format!("travel_time_p{pct:02}");
    let pos = |name: &str| csv.header.iter().position(|h| h == name);
    let time = pos(&named)
        .or_else(|| pos("travel_time"))
        .or_else(|| pos("distance"));
    let (Some(cf), Some(ct), Some(cv)) = (pos("from_id"), pos("to_id"), time) else {
        let mut absent = Vec::new();
        for (name, found) in [("from_id", pos("from_id")), ("to_id", pos("to_id"))] {
            if found.is_none() {
                absent.push(name);
            }
        }
        if time.is_none() {
            absent.push(&named);
        }
        return Err(runtime(format!(
            "{}: the table of travel times must have the columns from_id, to_id and {named} \
             (or travel_time, or distance); missing: {}",
            path.display(),
            absent.join(", ")
        )));
    };
    let index = |p: &'_ Points| -> HashMap<String, u32> {
        p.ids
            .iter()
            .enumerate()
            .map(|(k, id)| (id.clone(), k as u32))
            .collect()
    };
    let (row_of, col_of) = (index(demand), index(sites));
    let (mut pi, mut pj, mut pt) = (Vec::new(), Vec::new(), Vec::new());
    let mut joined = false;
    for r in 0..csv.rows.len() {
        let (Some(&i), Some(&j)) = (row_of.get(csv.get(r, cf)), col_of.get(csv.get(r, ct))) else {
            continue;
        };
        joined = true;
        if let Some(t) = csv.num(r, cv)?.filter(|t| t.is_finite()) {
            pi.push(i);
            pj.push(j);
            pt.push(t);
        }
    }
    if !csv.rows.is_empty() && !joined {
        return Err(runtime(format!(
            "{}: no row joins a demand point (from_id) to a site (to_id)",
            path.display()
        )));
    }
    CostTable::from_pairs(demand.len(), sites.len(), &pi, &pj, &pt)
        .map_err(|e| runtime(format!("{}: {e}", path.display())))
}

/// The table of costs from each demand point to each site: read from
/// `--travel-times`, or routed, then limited to trips of up to `longest`
/// minutes when given (a longer trip cannot matter to the caller).
fn cost_table(
    ctx: &Ctx,
    r: &Routing,
    demand: &Points,
    sites: &Points,
    longest: Option<i32>,
) -> Res<CostTable> {
    match (&r.net.travel_times, r.net.network()) {
        (Some(path), _) => table_costs(path, r.percentile, demand, sites),
        (None, Some(net)) => route_costs(ctx, r, &net, demand, sites, longest),
        (None, None) => Err(no_source()),
    }
}

fn no_source() -> Fail {
    usage("a NETWORK to route on, or a table of --travel-times, is required")
}

/// Whether the travel times are routed (else read from `--travel-times`);
/// one of the two must be given.
fn source(a: &TimesOrNetworkArgs) -> Res<bool> {
    match (&a.network, &a.travel_times) {
        (None, None) => Err(no_source()),
        (_, times) => Ok(times.is_none()),
    }
}

/// The table of minutes routed on the network.
fn route_costs(
    ctx: &Ctx,
    r: &Routing,
    net: &NetworkArgs,
    demand: &Points,
    sites: &Points,
    longest: Option<i32>,
) -> Res<CostTable> {
    let walk = ["WALK".to_string()];
    let m = modes(mode_list(r.mode, &walk), &r.mode.mode_egress)?;
    let when = departure(r.transit.departure.as_deref(), &m)?;
    let mut mtd = max_trip_duration(r.street)?;
    if let Some(longest) = longest {
        mtd = mtd.min(longest.max(1));
    }
    let street = street(r.street, &m, mtd)?;
    let call = transit_call(r.transit, Some(r.draws), when)?;
    let pcts = percentiles(&[r.percentile.to_string()])?;
    check_draws(
        call.draws,
        call.time_window,
        r.fares.fare_structure.is_some(),
    )?;
    let built = build(ctx, net)?;
    if m.has_transit() {
        check_service(ctx, &built.net, when.date)?;
    }
    let (fares, max_fare) = fares(r.fares, &built.net)?;
    fare_frequency_note(ctx, &built.net, fares.is_some(), &m, when.date);
    let scen = scenario(ctx, r.scenario, &built.net)?;
    let c = Call {
        net: &built.net,
        modes: &m,
        street: &street,
        transit: &call,
        pcts,
        threads: threads(net),
        scenario: &scen,
        engine: engine(r.street_engine),
        fares,
        max_fare,
    };
    let swapped = swap_od(demand, sites, &m, built.has_tif);
    let (ro, rd) = if swapped {
        (sites, demand)
    } else {
        (demand, sites)
    };
    let rows = c.rows(&ro.coords, &rd.coords)?;
    let (mut pi, mut pj, mut pt) = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..rows.from.len() {
        if let Some(t) = rows.times[k][0] {
            let (i, j) = if swapped {
                (rows.to[k], rows.from[k])
            } else {
                (rows.from[k], rows.to[k])
            };
            pi.push(i as u32);
            pj.push(j as u32);
            pt.push(f64::from(t));
        }
    }
    Ok(CostTable::from_pairs(
        demand.len(),
        sites.len(),
        &pi,
        &pj,
        &pt,
    )?)
}

/// The weights of a set of points: its one extra column, or 1 each.
fn weights(p: &Points) -> Vec<f64> {
    p.columns
        .first()
        .cloned()
        .unwrap_or_else(|| vec![1.0; p.len()])
}

fn columns(c: &Option<String>) -> Vec<String> {
    c.iter().cloned().collect()
}

/// `--capacity`: the same at every site, or a column of the sites.
enum Capacity {
    Each(f64),
    Column(String),
}

/// The capacities of a column of the sites: above zero.
fn capacities(t: &Table, path: &Path, column: &str) -> Res<Vec<f64>> {
    let c = &t.points.columns[0];
    match c.iter().position(|x| *x <= 0.0) {
        Some(k) => Err(runtime(format!(
            "{}:{}: {column} must be greater than 0 (the capacity of the site)",
            path.display(),
            k + 2
        ))),
        None => Ok(c.clone()),
    }
}

pub fn locate(a: LocateArgs) -> Res<()> {
    let ctx = Ctx::new("locate", a.net.quiet);
    let model = LocationModel::from_name(a.model.trim()).ok_or_else(|| {
        usage(format!(
            "--model must be max_cover, set_cover, p_median or p_center, got '{}'",
            a.model
        ))
    })?;
    let covering = matches!(model, LocationModel::MaxCover | LocationModel::SetCover);
    let cutoff = match (&a.cutoff, covering) {
        (Some(c), true) => {
            let c = number("cutoff", c)?;
            if !(c.is_finite() && c >= 0.0) {
                return Err(usage("--cutoff must be finite and not negative"));
            }
            Some(c)
        }
        (None, true) => {
            return Err(usage(format!(
                "--cutoff is required with --model {}",
                model.name()
            )))
        }
        (Some(_), false) => {
            return Err(usage(format!(
                "--cutoff must not be given with --model {}",
                model.name()
            )))
        }
        (None, false) => None,
    };
    let n_facilities = count("n-facilities", &a.n_facilities, 0)?;
    let min_gain = number("min-gain", &a.min_gain)?;
    let coverage = number("coverage", &a.coverage)?;
    // a number, or else the name of a column of the sites
    let capacity = a.capacity.as_deref().map(|v| match number("capacity", v) {
        Ok(x) => Capacity::Each(x),
        Err(_) => Capacity::Column(v.trim().to_string()),
    });
    let capacity_column: Vec<String> = match &capacity {
        Some(Capacity::Column(c)) => vec![c.clone()],
        _ => Vec::new(),
    };
    let routed = source(&a.net)?;
    let unreachable = a
        .unreachable_time
        .as_deref()
        .map(|v| number("unreachable-time", v))
        .transpose()?;
    let demand = read_table(
        &ctx,
        &a.demand,
        "demand",
        routed,
        &columns(&a.demand_column),
    )?;
    let candidates = read_table(&ctx, &a.candidates, "candidates", routed, &capacity_column)?;
    let existing = a
        .existing
        .as_deref()
        .map(|p| read_table(&ctx, p, "existing", routed, &capacity_column))
        .transpose()?;
    let capacity = match capacity {
        None => None,
        Some(Capacity::Each(k)) => Some(vec![
            k;
            candidates.points.len()
                + existing.as_ref().map_or(0, |e| e.points.len())
        ]),
        Some(Capacity::Column(c)) => {
            let mut all = Vec::new();
            if let (Some(e), Some(path)) = (&existing, &a.existing) {
                all.extend(capacities(e, path, &c)?);
            }
            all.extend(capacities(&candidates, &a.candidates, &c)?);
            Some(all)
        }
    };
    let site_coords = candidates.coords;
    let candidates = candidates.points;
    let existing = existing.map(|e| e.points);
    let n_existing = existing.as_ref().map_or(0, Points::len);
    // the sites of the table: the existing facilities, then the candidates
    let mut sites = Points {
        ids: Vec::new(),
        coords: Vec::new(),
        columns: Vec::new(),
    };
    for p in existing.iter().chain([&candidates]) {
        sites.ids.extend(p.ids.iter().cloned());
        sites.coords.extend(p.coords.iter().copied());
    }
    if let Some(e) = &existing {
        if let Some(id) = e.ids.iter().find(|id| candidates.ids.contains(id)) {
            return Err(runtime(format!(
                "the candidates and the existing facilities share the id '{id}'"
            )));
        }
    }
    let routing = Routing {
        net: &a.net,
        mode: &a.mode,
        transit: &a.transit,
        street: &a.street,
        draws: &a.draws,
        fares: &a.fares,
        scenario: &a.scenario,
        percentile: &a.percentile,
        street_engine: a.street_engine,
    };
    let costs = cost_table(
        &ctx,
        &routing,
        &demand.points,
        &sites,
        cutoff.map(|c| c.ceil() as i32),
    )?;
    let w = weights(&demand.points);
    let mut p = LocationParams::default();
    p.model = model;
    p.n_facilities = n_facilities as usize;
    p.cutoff = cutoff.unwrap_or(f64::NAN);
    p.existing = (0..n_existing).collect();
    p.swap = !a.no_swap;
    p.min_gain = min_gain;
    p.coverage = coverage;
    p.capacity = capacity.clone();
    p.unreachable_time = unreachable;
    p.n_threads = a.net.threads;
    p.cancel = cancel_token().clone();
    let s = locate_facilities(&costs, &w, &p)?;

    let mut out = Out::open(a.out.output.as_deref())?;
    // the sites as a table, the existing facilities included
    let site_ids = sites.ids.clone();
    let n_sites = sites.len();
    let sites = Table {
        points: sites,
        coords: site_coords,
    };
    let rows = match a.table {
        LocateTable::Sites => {
            out.row(&sites.header(&["order", "marginal", "cumulative"]))?;
            for (k, &j) in s.sites.iter().enumerate() {
                out.row(&sites.row(
                    j,
                    vec![
                        (k + 1).to_string(),
                        num(s.marginal[k]),
                        num(s.cumulative[k]),
                    ],
                ))?;
            }
            s.sites.len()
        }
        LocateTable::Candidates => {
            let mut rest = vec!["potential", "chosen"];
            if capacity.is_some() {
                rest.push("units");
            }
            out.row(&sites.header(&rest))?;
            for j in n_existing..n_sites {
                let mut rest = vec![num(s.potential[j]), s.sites.contains(&j).to_string()];
                if capacity.is_some() {
                    rest.push(s.sites.iter().filter(|&&k| k == j).count().to_string());
                }
                out.row(&sites.row(j, rest))?;
            }
            n_sites - n_existing
        }
        LocateTable::Demand => {
            let mut rest = vec!["demand", "facility_id", "travel_time", "covered"];
            if capacity.is_some() {
                rest.push("served");
            }
            out.row(&demand.header(&rest))?;
            // several parallel columns are read by the same index
            #[allow(clippy::needless_range_loop)]
            for i in 0..demand.points.len() {
                let t = s.assigned_minutes[i];
                let covered = match cutoff {
                    Some(c) => t <= c,
                    None => !t.is_nan(),
                };
                let mut rest = vec![
                    num(w[i]),
                    s.assigned_site[i].map_or_else(String::new, |j| site_ids[j].clone()),
                    num(t),
                    covered.to_string(),
                ];
                if capacity.is_some() {
                    rest.push(num(if w[i] > 0.0 { s.served[i] / w[i] } else { 0.0 }));
                }
                out.row(&demand.row(i, rest))?;
            }
            demand.points.len()
        }
        LocateTable::Flows => {
            if capacity.is_none() {
                return Err(usage("--table flows needs --capacity"));
            }
            out.row(&["demand_id", "facility_id", "served"])?;
            for &(i, j, x) in &s.flows {
                out.row(&[demand.points.ids[i].clone(), site_ids[j].clone(), num(x)])?;
            }
            s.flows.len()
        }
    };
    out.finish()?;
    let unserved = if s.unservable_demand > 0.0 {
        format!("; demand no site can serve: {}", num(s.unservable_demand))
    } else {
        String::new()
    };
    let bound = if s.upper_bound.is_nan() {
        String::new()
    } else {
        format!(", at most {} possible", num(s.upper_bound))
    };
    ctx.progress(format!(
        "{}: {} new site{}, objective {}{bound} (existing only {}, greedy {}, {} swap{}), total demand {}{unserved}; {rows} rows",
        model.name(),
        s.sites.len(),
        if s.sites.len() == 1 { "" } else { "s" },
        num(s.objective),
        num(s.objective_before),
        num(s.objective_greedy),
        s.n_swaps,
        if s.n_swaps == 1 { "" } else { "s" },
        num(s.total_demand),
    ));
    Ok(())
}

pub fn catchment(a: CatchmentArgs) -> Res<()> {
    let ctx = Ctx::new("catchment", a.net.quiet);
    let f = decay(&a.decay_function, a.decay_value.as_deref())?;
    let fixed = matches!(f, DecayFunction::FixedExponential { .. });
    let cutoff = match (&a.cutoff, fixed) {
        (Some(_), true) => return Err(usage("--cutoff must not be given with fixed_exponential")),
        (None, false) => return Err(usage("--cutoff is required with this --decay-function")),
        (None, true) => None,
        (Some(c), false) => {
            let c = number("cutoff", c)?;
            if !(c.is_finite() && c > 0.0) {
                return Err(usage("--cutoff must be finite and positive"));
            }
            Some(c)
        }
    };
    let routed = source(&a.net)?;
    if !routed && a.net.threads != 0 {
        return Err(usage(
            "--threads must not be given with --travel-times: nothing is routed",
        ));
    }
    let demand = read_table(
        &ctx,
        &a.demand,
        "demand",
        routed,
        &columns(&a.demand_column),
    )?;
    let supply = read_table(
        &ctx,
        &a.supply,
        "supply",
        routed,
        &columns(&a.supply_column),
    )?;
    let routing = Routing {
        net: &a.net,
        mode: &a.mode,
        transit: &a.transit,
        street: &a.street,
        draws: &a.draws,
        fares: &a.fares,
        scenario: &a.scenario,
        percentile: &a.percentile,
        street_engine: a.street_engine,
    };
    // only the step function ignores trips longer than the cutoff
    let longest = cutoff
        .filter(|_| matches!(f, DecayFunction::Step))
        .map(|c| c.ceil() as i32);
    let costs = cost_table(&ctx, &routing, &demand.points, &supply.points, longest)?;
    let (w, cap) = (weights(&demand.points), weights(&supply.points));
    let mut p = FloatingCatchmentParams::default();
    p.cutoff = cutoff.unwrap_or(f64::NAN);
    p.decay = f;
    p.cancel = cancel_token().clone();
    let r = floating_catchment(&costs, &w, &cap, &p)?;
    let mut out = Out::open(a.out.output.as_deref())?;
    let rows = match a.table {
        CatchmentTable::Demand => {
            out.row(&demand.header(&["demand", "accessibility"]))?;
            // several parallel columns are read by the same index
            #[allow(clippy::needless_range_loop)]
            for i in 0..demand.points.len() {
                out.row(&demand.row(i, vec![num(w[i]), num(r.index[i])]))?;
            }
            demand.points.len()
        }
        CatchmentTable::Supply => {
            out.row(&supply.header(&["supply", "catchment_demand", "ratio"]))?;
            // several parallel columns are read by the same index
            #[allow(clippy::needless_range_loop)]
            for j in 0..supply.points.len() {
                out.row(&supply.row(
                    j,
                    vec![num(cap[j]), num(r.catchment_demand[j]), num(r.ratio[j])],
                ))?;
            }
            supply.points.len()
        }
    };
    out.finish()?;
    ctx.progress(format!(
        "{} demand points, {} facilities, {rows} rows",
        demand.points.len(),
        supply.points.len()
    ));
    Ok(())
}

/// `peabiru distance`: the pairs of an origin and a destination at most
/// `--max-distance` metres apart in a straight line.
pub fn distance(a: DistanceArgs) -> Res<()> {
    let ctx = Ctx::new("distance", a.quiet);
    let max = number("max-distance", &a.max_distance)?;
    if !(max.is_finite() && max >= 0.0) {
        return Err(usage(format!(
            "--max-distance must be finite and not negative, got '{}'",
            a.max_distance
        )));
    }
    let (o, d) = read_od(
        &ctx,
        &a.points.origins,
        a.points.destinations.as_deref(),
        true,
        &[],
    )?;
    // (lon, lat), every point with coordinates
    let lonlat = |p: &Points, path: &Path| -> Res<Vec<(f64, f64)>> {
        match p
            .coords
            .iter()
            .position(|c| !(c.0.is_finite() && c.1.is_finite() && c.0.abs() <= 90.0))
        {
            Some(k) => Err(runtime(format!(
                "{}:{}: point \"{}\" has no valid coordinates (a distance needs the lon and \
                 lat of every point)",
                path.display(),
                k + 2,
                p.ids[k]
            ))),
            None => Ok(p.coords.iter().map(|c| (c.1, c.0)).collect()),
        }
    };
    let from = lonlat(&o, &a.points.origins)?;
    let to = lonlat(
        &d,
        a.points
            .destinations
            .as_deref()
            .unwrap_or(&a.points.origins),
    )?;
    let pairs = distance_pairs(&from, &to, max, cancel_token())?;
    let mut out = Out::open(a.out.output.as_deref())?;
    out.row(&["from_id", "to_id", "distance"])?;
    for ((&i, &j), &metres) in pairs.from.iter().zip(&pairs.to).zip(&pairs.metres) {
        out.row(&[
            o.ids[i as usize].as_str(),
            d.ids[j as usize].as_str(),
            &num(metres),
        ])?;
    }
    out.finish()?;
    ctx.progress(format!(
        "{} origins, {} destinations, {} pairs within {} m",
        o.len(),
        d.len(),
        pairs.from.len(),
        num(max)
    ));
    Ok(())
}
