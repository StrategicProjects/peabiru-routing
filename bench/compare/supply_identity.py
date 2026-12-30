"""The tables of transit_supply(), transit_vehicles(), the frequencies of
transit_patterns() and street_edges() are the same in the R, Python and JavaScript
packages: every value of every column, on the sample network
(python/peabiru/data/spo).

    R_LIBS=<library with peabiru> python bench/compare/supply_identity.py

Needs the Python package installed, the R package in a library R finds
(with jsonlite and sf), and the JavaScript package built (js/pkg). Exits 1 when a
value differs.
"""

import json
import math
import subprocess
import sys
import tempfile
import warnings
from pathlib import Path

import pandas as pd

import peabiru

ROOT = Path(__file__).resolve().parents[2]
DATA = Path(peabiru.sample_data_path())
DATE = "2019-05-13"
BANDS = [("05:00", "09:00"), ("09:00", "16:00:00"), ("16:00", "30:00")]
BY = {"route_direction": ["route_id", "direction_id"], "route": "route_id", "pattern": "pattern"}

R = r"""
suppressMessages(library(peabiru))
options(peabiru.output = "data.frame")
a <- commandArgs(trailingOnly = TRUE)
net <- build_network(a[1], n_threads = 2)
date <- "%(date)s"
bands <- list(c("05:00", "09:00"), c("09:00", "16:00:00"), c("16:00", "30:00"))
out <- list()
out[["frequencies"]] <- transit_patterns(net)$frequencies
for (by in list(c("route_id", "direction_id"), "route_id", "pattern")) {
  name <- if (length(by) == 2) "route_direction" else sub("_id", "", by)
  out[[paste0("supply_day_", name)]] <- transit_supply(net, date, by = by)
  out[[paste0("supply_bands_", name)]] <- transit_supply(net, date, time_bands = bands, by = by, layover = 300)
}
v <- transit_vehicles(net, date)
w <- transit_vehicles(net, date, layover = 120, resolution = 900, terminal_radius = 300)
for (t in names(v)) {
  out[[paste0("vehicles_", t)]] <- v[[t]]
  out[[paste0("vehicles_near_", t)]] <- w[[t]]
}
named <- build_network(a[1], n_threads = 2, street_names = TRUE)
points <- read.csv(file.path(a[1], "spo_points.csv"))
trip <- detailed_itineraries(named, points[1, ], points[21, ], mode = "CAR", osm_link_ids = TRUE,
                             n_threads = 2)
out[["street_edges"]] <- street_edges(named, seq_len(%(edges)d) - 1)
out[["street_edges_trip"]] <- street_edges(named, trip$edge_id_list)
out[["street_edges_unnamed"]] <- suppressWarnings(street_edges(net, trip$edge_id_list))
cols <- lapply(out, function(d) lapply(as.list(d), function(x) if (is.factor(x)) as.character(x) else x))
writeLines(jsonlite::toJSON(cols, digits = I(17), na = "null", auto_unbox = FALSE, dataframe = "columns"), a[2])
"""

JS = r"""
import { readFileSync, writeFileSync } from "node:fs";
import * as peabiru from "%(lib)s";
const [dir, file] = process.argv.slice(2);
const read = (name) => readFileSync(dir + "/" + name);
const net = await peabiru.buildNetwork({ pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }] });
const date = "%(date)s";
const timeBands = [["05:00", "09:00"], ["09:00", "16:00:00"], ["16:00", "30:00"]];
const out = {};
out.frequencies = (await peabiru.transitPatterns(net)).frequencies;
for (const [name, by] of [["route_direction", ["route_id", "direction_id"]], ["route", "route_id"], ["pattern", "pattern"]]) {
  out["supply_day_" + name] = await peabiru.transitSupply(net, { date, by });
  out["supply_bands_" + name] = await peabiru.transitSupply(net, { date, timeBands, by, layover: 300 });
}
const v = await peabiru.transitVehicles(net, { date });
const w = await peabiru.transitVehicles(net, { date, layover: 120, resolution: 900, terminalRadius: 300 });
for (const t of Object.keys(v)) {
  out["vehicles_" + t] = v[t];
  out["vehicles_near_" + t] = w[t];
}
const named = await peabiru.buildNetwork({ pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }], streetNames: true });
const points = readFileSync(dir + "/spo_points.csv", "utf8").trim().split("\n").map((line) => line.replaceAll('"', "").split(","));
const point = (i) => ({ id: [points[i][points[0].indexOf("id")]], lon: [Number(points[i][points[0].indexOf("lon")])], lat: [Number(points[i][points[0].indexOf("lat")])] });
const trip = (await peabiru.detailedItineraries(named, point(1), point(21), { mode: "CAR", osmLinkIds: true })).features[0].properties;
out.street_edges = await peabiru.streetEdges(named, Array.from({ length: %(edges)d }, (_, i) => i));
out.street_edges_trip = await peabiru.streetEdges(named, trip.edge_id_list);
out.street_edges_unnamed = await peabiru.streetEdges(net, trip.edge_id_list, { onWarning: () => {} });
// rows to columns
const cols = {};
for (const [name, rows] of Object.entries(out)) {
  cols[name] = {};
  for (const row of rows) for (const [k, x] of Object.entries(row)) (cols[name][k] ??= []).push(x);
}
writeFileSync(file, JSON.stringify(cols));
"""


def python_tables():
    net = peabiru.build_network(str(DATA), n_threads=2)
    out = {"frequencies": peabiru.transit_patterns(net)["frequencies"]}
    for name, by in BY.items():
        out[f"supply_day_{name}"] = peabiru.transit_supply(net, DATE, by=by)
        out[f"supply_bands_{name}"] = peabiru.transit_supply(
            net, DATE, time_bands=BANDS, by=by, layover=300
        )
    v = peabiru.transit_vehicles(net, DATE)
    w = peabiru.transit_vehicles(net, DATE, layover=120, resolution=900, terminal_radius=300)
    for t in v:
        out[f"vehicles_{t}"] = v[t]
        out[f"vehicles_near_{t}"] = w[t]
    named = peabiru.build_network(str(DATA), n_threads=2, street_names=True)
    points = pd.read_csv(DATA / "spo_points.csv")
    trip = peabiru.detailed_itineraries(
        named, points.iloc[[0]], points.iloc[[20]], mode="CAR", osm_link_ids=True,
        n_threads=2,
    )["edge_id_list"].iloc[0]
    out["street_edges"] = peabiru.street_edges(named, list(range(named.info()["edges"])))
    out["street_edges_trip"] = peabiru.street_edges(named, trip)
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        out["street_edges_unnamed"] = peabiru.street_edges(net, trip)
    return {
        name: {c: [None if pd.isna(x) else x for x in d[c].tolist()] for c in d.columns}
        for name, d in out.items()
    }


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
    mine = python_tables()
    edges = len(mine["street_edges"]["edge_id"])
    bad = 0
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        (tmp / "dump.R").write_text(R % {"date": DATE, "edges": edges})
        (tmp / "dump.mjs").write_text(JS % {"date": DATE, "edges": edges, "lib": (ROOT / "js/lib/index.js").as_uri()})
        subprocess.run(["Rscript", str(tmp / "dump.R"), str(DATA), str(tmp / "r.json")], check=True)
        subprocess.run(["node", str(tmp / "dump.mjs"), str(DATA), str(tmp / "js.json")], check=True)
        bad += compare("R", mine, json.loads((tmp / "r.json").read_text()))
        bad += compare("JavaScript", mine, json.loads((tmp / "js.json").read_text()))
    cells = sum(len(v) for t in mine.values() for v in t.values())
    rows = {name: len(next(iter(t.values()))) for name, t in mine.items()}
    print(f"{len(mine)} tables, {cells} values in each of R, Python and JavaScript: "
          f"{'identical' if bad == 0 else f'{bad} columns differ'}")
    print("rows:", ", ".join(f"{k} {v}" for k, v in rows.items()))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
