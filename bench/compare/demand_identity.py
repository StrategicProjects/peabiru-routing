"""The tables of assign_demand() are the same in the R, Python and JavaScript
packages and in the CLI, and in JavaScript the same on the calling thread and
on workers: every value of every column, on the sample network
(python/peabiru/data/spo), for both methods, with the table of trips, with
the capacity of the vehicles (one number, and a table of routes, directions
and modes that leaves some routes without), with the capacity as a limit,
and on a network of a public transport scenario.

    R_LIBS=<library with peabiru> PEABIRU_CLI=<peabiru binary> \
        python bench/compare/demand_identity.py

Needs the Python package installed, the R package in a library R finds
(with jsonlite), the JavaScript package built (js/pkg) and the CLI (the
binary in PEABIRU_CLI, else `peabiru` on the PATH; without either the CLI
is left out, and said so). Exits 1 when a value differs.
"""

import csv
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime
from pathlib import Path

import pandas as pd

import peabiru

ROOT = Path(__file__).resolve().parents[2]
DATA = Path(peabiru.sample_data_path())
POINTS = DATA / "spo_points.csv"

# capacities by route, direction and mode: METRÔ L3 in one direction, the
# bus 2002-10 in both, the other subway lines (and L3 in the other
# direction) by mode; the other routes have none
TABLE = [
    {"route_id": "METRÔ L3", "direction_id": 1, "mode": None, "capacity": 1800},
    {"route_id": "2002-10", "direction_id": None, "mode": None, "capacity": 90},
    {"route_id": None, "direction_id": None, "mode": "SUBWAY", "capacity": 1200},
]

# smaller vehicles, which fill up: the same keys
SMALL = [
    {"route_id": "METRÔ L3", "direction_id": 1, "mode": None, "capacity": 40},
    {"route_id": "2002-10", "direction_id": None, "mode": None, "capacity": 12},
    {"route_id": None, "direction_id": None, "mode": "SUBWAY", "capacity": 60},
]

# name -> (method, wait_factor, by_trip, time_window, scenario, capacity, limit)
CASES = {
    "shortest": ("shortest", 0.5, True, 60, False, None, False),
    "frequency_share": ("frequency_share", 0.5, False, 60, False, None, False),
    "frequency_share_wait1": ("frequency_share", 1.0, False, 30, False, None, False),
    "scenario_shortest": ("shortest", 0.5, True, 45, True, None, False),
    "shortest_capacity": ("shortest", 0.5, True, 60, False, 80, False),
    "shortest_capacity_table": ("shortest", 0.5, True, 30, False, TABLE, False),
    "frequency_share_capacity": ("frequency_share", 0.5, False, 60, False, TABLE, False),
    "scenario_capacity": ("shortest", 0.5, True, 45, True, 80.5, False),
    "shortest_limit": ("shortest", 0.5, True, 60, False, 15, True),
    "shortest_limit_table": ("shortest", 0.5, False, 30, False, SMALL, True),
    "scenario_limit": ("shortest", 0.5, True, 45, True, 20.5, True),
}

SCENARIO = [
    {"type": "scale_frequency", "route_id": "CPTM L07", "factor": 2},
    {"type": "remove_trips", "route_id": "CPTM L11", "direction_id": 1},
]

R = r"""
suppressMessages(library(peabiru))
options(peabiru.output = "data.frame")
a <- commandArgs(trailingOnly = TRUE)
cases <- jsonlite::fromJSON(a[3], simplifyVector = FALSE)
net <- build_network(a[1], n_threads = 2)
sc <- apply_transit_scenario(net, list(
  scale_frequency("CPTM L07", 2),
  remove_trips("CPTM L11", direction_id = 1)
))
points <- read.csv(file.path(a[1], "spo_points.csv"))[, c("id", "lon", "lat")]
points$id <- as.character(points$id)
demand <- read.csv(a[4], colClasses = c("character", "character", "numeric"))
departure <- as.POSIXct("2019-05-13 14:00:00", tz = "America/Sao_Paulo")
out <- list()
col <- function(rows, k, na) {
  vapply(rows, function(r) if (is.null(r[[k]])) na else r[[k]], na)
}
for (name in names(cases)) {
  k <- cases[[name]]
  cap <- k[[6]]
  if (is.list(cap)) {
    cap <- data.frame(route_id = col(cap, "route_id", NA_character_),
                      direction_id = col(cap, "direction_id", NA_integer_),
                      mode = col(cap, "mode", NA_character_),
                      capacity = as.double(col(cap, "capacity", NA_integer_)))
  }
  x <- assign_demand(if (k[[5]]) sc else net, demand, points, points,
                     method = k[[1]], departure_datetime = departure,
                     time_window = k[[4]], n_threads = 2,
                     wait_factor = k[[2]], by_trip = k[[3]], capacity = cap,
                     capacity_limit = k[[7]])
  for (t in names(x)) out[[paste0(name, "_", t)]] <- x[[t]]
}
cols <- lapply(out, function(d) lapply(as.list(d), function(x) if (is.factor(x)) as.character(x) else x))
writeLines(jsonlite::toJSON(cols, digits = I(17), na = "null", auto_unbox = FALSE, dataframe = "columns"), a[2])
"""

JS = r"""
import { readFileSync, writeFileSync } from "node:fs";
import * as peabiru from "%(lib)s";
const [dir, file, casesFile, demandFile, workers] = process.argv.slice(2);
const read = (name) => readFileSync(dir + "/" + name);
const input = { pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }] };
const net = await peabiru.buildNetwork(Number(workers) > 0 ? { ...input, nThreads: Number(workers) } : input);
const sc = await peabiru.applyTransitScenario(net, [
  { type: "scale_frequency", routeId: "CPTM L07", factor: 2 },
  { type: "remove_trips", routeId: "CPTM L11", directionId: 1 },
]);
const lines = readFileSync(dir + "/spo_points.csv", "utf8").trim().split("\n").slice(1).map((l) => l.split(","));
const points = { id: lines.map((l) => l[0]), lon: lines.map((l) => Number(l[1])), lat: lines.map((l) => Number(l[2])) };
const demand = readFileSync(demandFile, "utf8").trim().split("\n").slice(1).map((l) => {
  const [from_id, to_id, trips] = l.split(",");
  return { from_id, to_id, trips: Number(trips) };
});
const cases = JSON.parse(readFileSync(casesFile, "utf8"));
const out = {};
for (const [name, [method, waitFactor, byTrip, timeWindow, scenario, capacity, capacityLimit]] of Object.entries(cases)) {
  const x = await peabiru.assignDemand(scenario ? sc : net, demand, points, points, {
    method, departureDatetime: "2019-05-13 14:00:00", timeWindow, waitFactor, byTrip, capacity, capacityLimit,
  });
  for (const [t, rows] of Object.entries(x)) out[name + "_" + t] = rows;
}
// rows to columns
const cols = {};
for (const [name, rows] of Object.entries(out)) {
  cols[name] = {};
  for (const row of rows) for (const [k, x] of Object.entries(row)) (cols[name][k] ??= []).push(x);
}
writeFileSync(file, JSON.stringify(cols));
sc.free?.();
net.free?.();
"""


def make_demand(points):
    """From every point to every other, as many trips as a made-up rule gives."""
    ids = points["id"].tolist()
    rows = [
        (a, b, 1.0 + (i * 7 + j * 3) % 13 + (0.25 if (i + j) % 3 == 0 else 0.0))
        for i, a in enumerate(ids)
        for j, b in enumerate(ids)
        if i != j
    ]
    return pd.DataFrame(rows, columns=["from_id", "to_id", "trips"])


def python_tables(points, demand):
    net = peabiru.build_network(str(DATA), n_threads=2)
    sc = peabiru.apply_transit_scenario(net, [
        peabiru.scale_frequency("CPTM L07", 2),
        peabiru.remove_trips("CPTM L11", direction_id=1),
    ])
    out = {}
    for name, (method, wait_factor, by_trip, window, scenario, capacity, limit) in CASES.items():
        if isinstance(capacity, list):
            capacity = pd.DataFrame(capacity).astype({"direction_id": "Int32"})
        x = peabiru.assign_demand(
            sc if scenario else net, demand, points, points, method=method,
            departure_datetime=datetime(2019, 5, 13, 14, 0), time_window=window,
            n_threads=2, wait_factor=wait_factor, by_trip=by_trip, capacity=capacity,
            capacity_limit=limit,
        )
        if limit:
            refused = x["stops"]["denied_boardings"].sum()
            assert refused > 0, f"{name}: nobody refused"
            print(f"{name}: {refused:.1f} boardings refused, "
                  f"{x['stops']['denied_travellers'].sum():.1f} travellers refused over the "
                  f"stops, {x['pairs']['denied'].sum():.1f} trips refused, "
                  f"{x['pairs']['not_served'].sum():.1f} not served")
        for t, d in x.items():
            out[f"{name}_{t}"] = d
    return {
        name: {c: [None if pd.isna(x) else x for x in d[c].tolist()] for c in d.columns}
        for name, d in out.items()
    }


# the columns of text of the tables, as the CLI writes them
TEXT = {
    "route_id", "from_stop_id", "to_stop_id", "stop_id", "trip_id", "from_id", "to_id",
    "max_load_from_stop_id", "max_load_to_stop_id", "max_load_factor_from_stop_id",
    "max_load_factor_to_stop_id",
}


def cli_tables(cli, tmp, points, demand):
    """The tables of `peabiru assign`, one call per table, as columns."""
    pts = tmp / "points.csv"
    points.to_csv(pts, index=False)
    dem = tmp / "demand.csv"
    demand.to_csv(dem, index=False)
    (tmp / "scenario.json").write_text(json.dumps(SCENARIO))
    out = {}
    for name, (method, wait_factor, by_trip, window, scenario, capacity, limit) in CASES.items():
        args = [cli, "assign", str(DATA), "--origins", str(pts), "--demand", str(dem),
                "--departure", "2019-05-13T14:00", "--time-window", str(window),
                "--method", method, "--threads", "2", "--quiet"]
        if wait_factor != 0.5:
            args += ["--wait-factor", str(wait_factor)]
        if scenario:
            args += ["--transit-scenario", str(tmp / "scenario.json")]
        if isinstance(capacity, list):
            path = tmp / f"capacity_{name}.csv"
            with path.open("w", newline="") as f:
                w = csv.writer(f)
                w.writerow(["route_id", "direction_id", "mode", "capacity"])
                for r in capacity:
                    w.writerow(["" if r[k] is None else r[k]
                                for k in ("route_id", "direction_id", "mode", "capacity")])
            args += ["--capacity", str(path)]
        elif capacity is not None:
            args += ["--capacity", str(capacity)]
        if limit:
            args += ["--capacity-limit"]
        tables = ["segments", "stops", "routes", "pairs"] + (["trips"] if by_trip else [])
        for t in tables:
            file = tmp / f"cli_{name}_{t}.csv"
            subprocess.run(args + ["--table", t, "-o", str(file)], check=True)
            with file.open(newline="") as f:
                rows = list(csv.reader(f))
            head, body = rows[0], rows[1:]
            out[f"{name}_{t}"] = {
                c: [None if r[k] == "" else (r[k] if c in TEXT else float(r[k])) for r in body]
                for k, c in enumerate(head)
            }
    return out


def same(a, b):
    if a is None or b is None:
        return a is None and b is None
    if isinstance(a, str) or isinstance(b, str):
        return a == b
    # true and false are 1 and 0; numbers are compared as doubles, exactly
    return float(a) == float(b) and not math.isnan(float(a))


def compare(what, mine, theirs):
    bad = 0
    if list(mine) != list(theirs):
        print(f"{what}: tables {list(theirs)} != {list(mine)}")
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
            n = sum(not same(a, b) for a, b in zip(values, other[col]))
            if n:
                bad += 1
                k = next(i for i, (a, b) in enumerate(zip(values, other[col])) if not same(a, b))
                print(f"{what} {name}.{col}: {n} values differ, first at row {k}: "
                      f"{other[col][k]!r} != {values[k]!r}")
    return bad


def main():
    points = pd.read_csv(POINTS, dtype={"id": str})[["id", "lon", "lat"]]
    demand = make_demand(points)
    mine = python_tables(points, demand)
    bad = 0
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        (tmp / "cases.json").write_text(json.dumps(CASES))
        demand.to_csv(tmp / "demand.csv", index=False)
        (tmp / "dump.R").write_text(R)
        (tmp / "dump.mjs").write_text(JS % {"lib": (ROOT / "js/lib/index.js").as_uri()})
        args = [str(DATA), None, str(tmp / "cases.json"), str(tmp / "demand.csv")]
        subprocess.run(["Rscript", str(tmp / "dump.R"), args[0], str(tmp / "r.json"), *args[2:]],
                       check=True)
        bad += compare("R", mine, json.loads((tmp / "r.json").read_text()))
        for workers in (0, 1, 3):
            out = tmp / f"js{workers}.json"
            subprocess.run(["node", str(tmp / "dump.mjs"), args[0], str(out), *args[2:], str(workers)],
                           check=True)
            what = "JavaScript inline" if workers == 0 else f"JavaScript on {workers} worker(s)"
            bad += compare(what, mine, json.loads(out.read_text()))
        cli = os.environ.get("PEABIRU_CLI") or shutil.which("peabiru")
        if cli:
            bad += compare("CLI", mine, cli_tables(cli, tmp, points, demand))
        else:
            print("the CLI is left out: no PEABIRU_CLI and no peabiru on the PATH")
    cells = sum(len(v) for t in mine.values() for v in t.values())
    rows = {name: len(next(iter(t.values()))) for name, t in mine.items()}
    print(f"{len(mine)} tables, {cells} values in each of R, Python, JavaScript "
          f"(inline, 1 and 3 workers; with the limit, one){' and the CLI' if cli else ''}: "
          f"{'identical' if bad == 0 else f'{bad} columns differ'}")
    print("rows:", ", ".join(f"{k} {v}" for k, v in rows.items()))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
