"""A public transport scenario gives the same network in the R, Python and
JavaScript packages and in the command line: every value of every column
of transit_scenario_summary(), of the tables of transit_patterns() (with
the stop times), of transit_supply() and of a travel-time matrix by public
transport, on the sample network (python/peabiru/data/spo), for two
scenarios: one with the three kinds of modification of the timetable, and
one with a new stop, a new route (both ways, by speed and by times) and
trips sent another way.

    R_LIBS=<library with peabiru> PEABIRU_CLI=<the peabiru binary> \
        python bench/compare/transit_scenario_identity.py

Needs the Python package installed, the R package in a library R finds
(with jsonlite), the JavaScript package built (js/pkg) and the command
line built (PEABIRU_CLI, or target/release/peabiru). Exits 1 when a value
differs.
"""

import csv
import datetime as dt
import io
import json
import math
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import pandas as pd

import peabiru

ROOT = Path(__file__).resolve().parents[2]
DATA = Path(peabiru.sample_data_path())
DATE = "2019-05-13"
CLI = os.environ.get("PEABIRU_CLI", str(ROOT / "target/release/peabiru"))
SNAKE = {"routeId": "route_id", "directionId": "direction_id", "tripId": "trip_id",
         "fromStopId": "from_stop_id", "toStopId": "to_stop_id", "stopId": "stop_id",
         "stopName": "stop_name", "routeShortName": "route_short_name",
         "serviceId": "service_id"}

R = r"""
suppressMessages(library(peabiru))
options(peabiru.output = "data.frame")
a <- commandArgs(trailingOnly = TRUE)
net <- build_network(a[1], n_threads = 2)
# a list of objects is a table; anything else a vector
value <- function(x) {
  if (is.list(x) && length(x) > 0 && all(vapply(x, is.list, logical(1)))) {
    keys <- unique(unlist(lapply(x, names)))
    as.data.frame(lapply(stats::setNames(keys, keys), function(k) {
      unlist(lapply(x, function(row) if (is.null(row[[k]])) NA else row[[k]]))
    }))
  } else {
    unlist(x)
  }
}
mods <- lapply(jsonlite::fromJSON(a[3], simplifyVector = FALSE), function(m) {
  do.call(m$type, lapply(m[setdiff(names(m), "type")], value))
})
sc <- apply_transit_scenario(net, mods)
pts <- read.csv(file.path(a[1], "spo_points.csv"), colClasses = c(id = "character"))
out <- transit_patterns(sc, stop_times = TRUE)
out$summary <- transit_scenario_summary(sc)
out$supply <- transit_supply(sc, "%(date)s")
out$ttm <- travel_time_matrix(sc, pts, pts, mode = c("WALK", "TRANSIT"),
  departure_datetime = as.POSIXct("%(date)s 14:00:00", tz = "America/Sao_Paulo"),
  time_window = 30, percentiles = c(25, 50, 75), draws_per_minute = 2, seed = 5, n_threads = 2)
cols <- lapply(out, function(d) lapply(as.list(d), function(x) if (is.factor(x)) as.character(x) else x))
writeLines(jsonlite::toJSON(cols, digits = I(17), na = "null", auto_unbox = FALSE, dataframe = "columns"), a[2])
"""

JS = r"""
import { readFileSync, writeFileSync } from "node:fs";
import * as peabiru from "%(lib)s";
const [dir, file, scenario] = process.argv.slice(2);
const read = (name) => readFileSync(dir + "/" + name);
const net = await peabiru.buildNetwork({ pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }] });
const sc = await peabiru.applyTransitScenario(net, JSON.parse(readFileSync(scenario)));
const [header, ...lines] = read("spo_points.csv").toString().trim().split(/\r?\n/);
const k = Object.fromEntries(header.split(",").map((n, i) => [n, i]));
const rows = lines.map((l) => l.split(","));
const pts = { id: rows.map((r) => r[k.id]), lon: rows.map((r) => Number(r[k.lon])), lat: rows.map((r) => Number(r[k.lat])) };
const out = await peabiru.transitPatterns(sc, { stopTimes: true });
out.summary = await peabiru.transitScenarioSummary(sc);
out.supply = await peabiru.transitSupply(sc, { date: "%(date)s" });
const ttm = await peabiru.travelTimeMatrix(sc, pts, pts, {
  mode: ["WALK", "TRANSIT"], departureDatetime: "%(date)s 14:00:00", timeWindow: 30,
  percentiles: [25, 50, 75], drawsPerMinute: 2, seed: 5,
});
// rows to columns; the matrix comes as columns
const cols = { ttm: {} };
for (const [name, column] of Object.entries(ttm)) cols.ttm[name] = Array.from(column, (x) => (x === peabiru.NA_INT32 ? null : x));
for (const [name, table] of Object.entries(out)) {
  cols[name] = {};
  for (const row of table) for (const [c, x] of Object.entries(row)) (cols[name][c] ??= []).push(x);
}
writeFileSync(file, JSON.stringify(cols));
"""


def scenario(net):
    """One scenario with the three kinds of modification, as the plain
    objects of the JavaScript package: a period, several routes, a
    direction, a pattern, a stretch between two stops and a trip."""
    t = peabiru.transit_patterns(net)
    p = t["patterns"]
    l11 = int(p.pattern[(p.route_id == "CPTM L11") & (p.direction_id == 0)].iloc[0])
    stops = t["pattern_stops"]
    stops = stops[stops.pattern == l11].sort_values("stop_sequence").stop_id.tolist()
    trip = t["trips"]
    trip = trip.trip_id[trip.pattern == int(p.pattern[p.route_id == "CPTM L12"].iloc[0])].iloc[0]
    return [
        {"type": "scale_frequency", "routeId": ["CPTM L07", "CPTM L10"], "factor": 1.5,
         "start": "06:00", "end": "10:30:00"},
        {"type": "adjust_speed", "routeId": "CPTM L11", "factor": 1.25, "directionId": 0,
         "pattern": l11, "fromStopId": stops[2], "toStopId": stops[9]},
        {"type": "remove_trips", "routeId": "CPTM L12", "tripId": [trip], "start": "20:00"},
        {"type": "remove_trips", "routeId": "CPTM L08", "directionId": 1},
    ]


def lines(net):
    """A scenario with a new stop, a new route both ways (by speed with a
    dwell, and by times on a service of the feed) and the trips of a route
    sent through the new stop in a part of the day and past two stops all
    day."""
    stops = peabiru.transit_patterns(net)["pattern_stops"]
    stops = stops[stops.pattern == 0].sort_values("stop_sequence").stop_id.tolist()
    line = [stops[0], "new:1", stops[9], stops[21]]
    return [
        {"type": "add_stops", "stops": [
            {"stopId": "new:1", "lat": -23.54365, "lon": -46.63264, "stopName": "New stop"},
            {"stopId": "new:2", "lat": -23.5512, "lon": -46.6341}]},
        {"type": "add_route", "routeId": "N1", "routeShortName": "N1", "stops": line,
         "headways": [{"start": "06:00", "end": "09:00", "headway": 600},
                      {"start": "09:00", "end": "20:30:00", "headway": 1200}],
         "speed": 22.5, "dwell": 20, "directionId": 0},
        {"type": "add_route", "routeId": "N1", "routeShortName": "N1", "stops": line[::-1],
         "headways": [{"start": "05:30", "end": "25:00", "headway": 900}],
         "times": [240, 300, 210], "directionId": 1, "mode": "BUS", "serviceId": "USD"},
        {"type": "reroute", "routeId": "2002-10", "fromStopId": stops[2], "toStopId": stops[5],
         "via": ["new:1"], "times": [90, 120], "dwell": 15, "start": "12:00", "end": "18:00"},
        {"type": "reroute", "routeId": ["2002-10"], "fromStopId": stops[12],
         "toStopId": stops[15], "speed": 18, "directionId": 0},
        {"type": "scale_frequency", "routeId": "N1", "factor": 2, "directionId": 1},
    ]


def snake(x):
    """The keys of a modification as R, Python and the command line spell
    them."""
    if isinstance(x, dict):
        return {SNAKE.get(k, k): snake(v) for k, v in x.items()}
    if isinstance(x, list):
        return [snake(v) for v in x]
    return x


def as_python(m):
    kind = {"scale_frequency": peabiru.scale_frequency, "remove_trips": peabiru.remove_trips,
            "adjust_speed": peabiru.adjust_speed, "add_stops": peabiru.add_stops,
            "add_route": peabiru.add_route, "reroute": peabiru.reroute}[m["type"]]
    return kind(**{k: v for k, v in snake(m).items() if k != "type"})


def tables_of(sc):
    out = dict(peabiru.transit_patterns(sc, stop_times=True))
    out["summary"] = peabiru.transit_scenario_summary(sc)
    out["supply"] = peabiru.transit_supply(sc, DATE)
    pts = peabiru.sample_points()
    out["ttm"] = peabiru.travel_time_matrix(
        sc, pts, pts, mode=["WALK", "TRANSIT"], departure_datetime=dt.datetime(2019, 5, 13, 14),
        time_window=30, percentiles=[25, 50, 75], draws_per_minute=2, seed=5, n_threads=2)
    return {
        name: {c: [None if pd.isna(x) else x for x in d[c].tolist()] for c in d.columns}
        for name, d in out.items()
    }


def cli_tables(file, tmp):
    """The same tables from the command line, as text (CSV)."""
    def run(*args):
        r = subprocess.run([CLI, *args, "--transit-scenario", str(file), "-q"],
                           check=True, capture_output=True, text=True)
        rows = list(csv.reader(io.StringIO(r.stdout)))
        return {name: [row[k] for row in rows[1:]] for k, name in enumerate(rows[0])}

    out = {}
    for table, flag in [("patterns", "patterns"), ("pattern_stops", "stops"), ("trips", "trips"),
                        ("frequencies", "frequencies"), ("stop_times", "stop_times")]:
        out[table] = run("patterns", str(DATA), "--table", flag)
    out["summary"] = run("scenario", str(DATA))
    out["supply"] = run("supply", str(DATA), "--date", DATE)
    out["ttm"] = run("matrix", str(DATA), "--origins", str(DATA / "spo_points.csv"),
                     "--mode", "WALK,TRANSIT", "--departure", f"{DATE}T14:00:00",
                     "--time-window", "30", "--percentiles", "25,50,75",
                     "--draws-per-minute", "2", "--seed", "5", "--threads", "2")
    return out


def same(a, b):
    if a is None or b is None:
        return a is None and b is None
    if isinstance(a, str) or isinstance(b, str):
        return a == b
    # true and false are 1 and 0; numbers are compared as doubles, exactly
    return float(a) == float(b) and not math.isnan(float(a))


def same_text(a, text):
    """A value against its text in a CSV file of the command line."""
    if a is None:
        return text == ""
    if isinstance(a, str):
        return a == text
    if isinstance(a, bool):
        return text == ("true" if a else "false")
    try:
        return float(a) == float(text)
    except ValueError:
        return False


def compare(what, mine, theirs, equal=same):
    bad = 0
    if sorted(mine) != sorted(theirs):
        print(f"{what}: tables {sorted(theirs)} != {sorted(mine)}")
        return 1
    for name, table in mine.items():
        other = theirs[name]
        rows = len(next(iter(table.values())))
        if rows == 0:
            # a table without rows has no columns to tell in JavaScript
            if any(len(v) for v in other.values()):
                bad += 1
                print(f"{what} {name}: rows where there are none")
            continue
        if list(table) != list(other):
            bad += 1
            print(f"{what} {name}: columns {list(other)} != {list(table)}")
            continue
        for col, values in table.items():
            if len(values) != len(other[col]):
                bad += 1
                print(f"{what} {name}.{col}: {len(other[col])} rows != {len(values)}")
                continue
            n = sum(not equal(a, b) for a, b in zip(values, other[col]))
            if n:
                bad += 1
                k = next(i for i, (a, b) in enumerate(zip(values, other[col])) if not equal(a, b))
                print(f"{what} {name}.{col}: {n} values differ, first at row {k}: "
                      f"{other[col][k]!r} != {values[k]!r}")
    return bad


def main():
    net = peabiru.build_network(str(DATA), n_threads=2)
    base = tables_of(net)
    failed = 0
    for name, mods in (("timetable", scenario(net)), ("lines", lines(net))):
        mine = tables_of(peabiru.apply_transit_scenario(net, [as_python(m) for m in mods]))
        changed = [table for table in mine if mine[table] != base[table]]
        bad = 0
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            (tmp / "dump.R").write_text(R % {"date": DATE})
            (tmp / "dump.mjs").write_text(
                JS % {"date": DATE, "lib": (ROOT / "js/lib/index.js").as_uri()})
            # the modifications as each one takes them: plain objects with
            # the keys of JavaScript, and with those of the others
            (tmp / "js.json").write_text(json.dumps(mods))
            (tmp / "snake.json").write_text(json.dumps(snake(mods)))
            subprocess.run(["Rscript", str(tmp / "dump.R"), str(DATA), str(tmp / "r.json"),
                            str(tmp / "snake.json")], check=True)
            subprocess.run(["node", str(tmp / "dump.mjs"), str(DATA), str(tmp / "out.json"),
                            str(tmp / "js.json")], check=True)
            bad += compare("R", mine, json.loads((tmp / "r.json").read_text()))
            bad += compare("JavaScript", mine, json.loads((tmp / "out.json").read_text()))
            bad += compare("command line", mine, cli_tables(tmp / "snake.json", tmp), same_text)
        cells = sum(len(v) for t in mine.values() for v in t.values())
        rows = {table: len(next(iter(t.values()))) for table, t in mine.items()}
        print(f"{name}: {len(mods)} modifications; {len(mine)} tables, {cells} values in each "
              f"of R, Python, JavaScript and the command line: "
              f"{'identical' if bad == 0 else f'{bad} columns differ'}")
        print("  rows:", ", ".join(f"{k} {v}" for k, v in rows.items()))
        print("  tables the scenario changes:", ", ".join(changed))
        failed += bad
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
