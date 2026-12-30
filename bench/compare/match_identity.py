"""match_trace() gives the same tables and the same OSRM answers in the R,
Python and JavaScript packages as `peabiru match` on the command line: every
value of every column, the lines, and the texts byte for byte; and the traces
of a GPX, a KML, a CSV and a GeoJSON file, in WGS 84 and in UTM, are the same,
ids included.

The traces are made of car trips between points of the network: their lines
as they are, points along them with errors of a few metres to 20 m and 30 m
to 1 km apart, some that leave the streets for a while, and one on no street.
They are written with all their digits, but for those of the CSV, with 10
decimals: with 17 digits, `as.numeric()` of R may be one unit in the last
place off what the others read.
By default on the sample network and its points; give another data directory,
or a network saved with street names, and points (`id`, `lon`, `lat`), and
how many traces to make. Needs the Python package installed, the R package in
a library R finds (with jsonlite and sf), and the JavaScript package built
(js/pkg). Exits 1 when anything differs.
"""

import json
import math
import os
import random
import subprocess
import sys
import tempfile
import warnings
from pathlib import Path
from xml.sax.saxutils import escape

import pandas as pd
import pyproj

import peabiru
from directions_identity import compare, rows_of

ROOT = Path(__file__).resolve().parents[2]
CLI = os.environ.get("PEABIRU_CLI", str(ROOT / "target/release/peabiru"))
TABLES = ["route", "points", "directions"]
FILES = ["traces.gpx", "traces.kml", "traces.geojson", "traces_utm.geojson", "traces.csv"]
# (radius, accuracy, factor of the car speeds)
OPTIONS = [(50, 10, 1), (100, 20, 0.8), (20, 5, 1)]
# the OSRM answers compared: (geometry, driving side)
VIEWS = [("polyline6", "right"), ("polyline", "left"), ("geojson", "right")]
# (metres between points or None for the vertices, error in metres, leaves the streets)
KINDS = [(None, 0, False), (30, 5, False), (100, 10, False), (300, 20, False), (1000, 10, False),
         (60, 5, True)]

R = r"""
suppressMessages(library(peabiru))
options(peabiru.output = "data.frame")
a <- commandArgs(trailingOnly = TRUE)
net <- load_network(a[1])
dir <- a[2]
plan <- jsonlite::fromJSON(file.path(dir, "plan.json"), simplifyVector = FALSE)
put <- function(name, lines) {
  con <- file(file.path(dir, name), open = "wb")
  writeLines(enc2utf8(lines), con, useBytes = TRUE)
  close(con)
}
quiet <- function(...) suppressWarnings(match_trace(net, ...))
for (file in plan$files) for (k in seq_along(plan$options)) {
  o <- plan$options[[k]]
  trace <- file.path(dir, file)
  args <- list(trace, radius = o[[1]], gps_accuracy = o[[2]], carspeed_scale = o[[3]])
  for (table in plan$tables) {
    x <- do.call(quiet, c(args, output = table))
    if (table != "points") {
      plain <- do.call(quiet, c(args, output = table, drop_geometry = TRUE))
      stopifnot(identical(plain, sf::st_drop_geometry(x)))
      xy <- sf::st_coordinates(x$geometry)
      lines <- lapply(split(seq_len(nrow(xy)), xy[, "L1"]), function(i) unname(xy[i, 1:2]))
      x <- c(as.list(plain), list(geometry = unname(lines)))
    }
    put(paste("r", file, k - 1, table, sep = "-"),
        jsonlite::toJSON(as.list(x), digits = I(17), na = "null", auto_unbox = FALSE))
  }
  # the same from the table of points
  stopifnot(identical(do.call(quiet, c(list(read_trace(trace)), args[-1], output = "points")),
                      do.call(quiet, c(args, output = "points"))))
}
for (k in seq_along(plan$views)) {
  v <- quiet(file.path(dir, plan$files[[1]]), output = "directions", format = "osrm",
             geometry = plan$views[[k]][[1]], driving_side = plan$views[[k]][[2]])
  ids <- vapply(v$trace_id, function(i) as.character(jsonlite::toJSON(i, auto_unbox = TRUE)), "")
  put(paste0("r-osrm-", k - 1), paste0("{\"trace_id\":", ids, ",\"osrm\":", v$osrm, "}"))
}
"""

JS = r"""
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import * as peabiru from "%s";
const [net, dir] = process.argv.slice(2);
const network = await peabiru.loadNetwork(readFileSync(net), { nThreads: 2 });
const plan = JSON.parse(readFileSync(`${dir}/plan.json`, "utf8"));
const onWarning = () => {};
const read = (file) => {
  const data = readFileSync(`${dir}/${file}`);
  if (!file.endsWith("csv")) return { name: file, data };
  const [, ...rows] = data.toString().trim().split("\n");
  return rows.map((r) => r.split(",")).map(([trace_id, lon, lat]) => ({ trace_id, lon: Number(lon), lat: Number(lat) }));
};
for (const file of plan.files) {
  const trace = read(file);
  for (const [k, [radius, gpsAccuracy, carspeedScale]] of plan.options.entries()) {
    const options = { radius, gpsAccuracy, carspeedScale, onWarning };
    for (const output of plan.tables) {
      const x = await peabiru.matchTrace(network, trace, { ...options, output });
      writeFileSync(`${dir}/js-${file}-${k}-${output}`, JSON.stringify(x));
      if (file === "traces.geojson") {
        assert.deepEqual(await peabiru.matchTrace(network, JSON.parse(trace.data.toString()), { ...options, output }), x);
      }
      if (output === "points" && trace.name) {
        assert.deepEqual(await peabiru.matchTrace(network, peabiru.readTrace(file, trace.data), { ...options, output }), x);
      }
    }
  }
}
for (const [k, [geometry, drivingSide]] of plan.views.entries()) {
  const v = await peabiru.matchTrace(network, read(plan.files[0]), { output: "directions", format: "osrm", geometry, drivingSide, onWarning });
  writeFileSync(`${dir}/js-osrm-${k}`, v.map((r) => JSON.stringify(r) + "\n").join(""));
}
network.free();
"""


def along(line, step):
    """Points of the line every `step` metres, and its last."""
    out, need = [line[0]], step
    for a, b in zip(line, line[1:]):
        kx = 111195 * math.cos(math.radians(a[1]))
        length, at = math.hypot((b[0] - a[0]) * kx, (b[1] - a[1]) * 111195), 0.0
        while length - at >= need:
            at, need = at + need, step
            t = at / length
            out.append((a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])))
        need -= length - at
    return [*out, line[-1]]


def make_traces(network, pts, n):
    """`n` traces of (name, points), and one on no street."""
    r = random.Random(13)
    traces = []
    while len(traces) < n:
        o, d = r.sample(range(len(pts)), 2)
        trip = peabiru.detailed_itineraries(network, pts.iloc[[o]], pts.iloc[[d]], mode="CAR")
        if len(trip) == 0:
            continue
        line = [c[:2] for c in trip.geometry.iloc[0].coords]
        step, error, leaves = KINDS[len(traces) % len(KINDS)]
        kx = 111195 * math.cos(math.radians(line[0][1]))
        points = line if step is None else [
            (x + r.gauss(0, error) / kx, y + r.gauss(0, error) / 111195) for x, y in along(line, step)
        ]
        if leaves:
            third = len(points) // 3
            points[third:2 * third] = [(x + 5, y) for x, y in points[third:2 * third]]
        traces.append((points, len(traces)))
    far = [(line[0][0] + 5, line[0][1]), (line[0][0] + 5.01, line[0][1])]
    names = {0: "caf\u00e9 <1> & \"2\"", 1: "twice", 2: "twice", 3: "  ", 4: "007", 5: None}
    return [(names.get(k, f"trace {k}"), points) for points, k in traces] + [("far", far)]


def write_files(tmp, traces):
    n = repr
    gpx = "".join(
        "<trk>" + ("" if name is None else f"<name>{escape(name)}</name>") + "<trkseg>"
        + "".join(f'<trkpt lat="{n(y)}" lon="{n(x)}"/>' for x, y in p) + "</trkseg></trk>\n"
        for name, p in traces)
    kml = "".join(
        "<Placemark>" + ("" if name is None else f"<name>{escape(name)}</name>")
        + "<LineString><coordinates>" + " ".join(f"{n(x)},{n(y)}" for x, y in p)
        + "</coordinates></LineString></Placemark>\n" for name, p in traces)
    # an id of the feature itself on some
    features = [
        {"type": "Feature", **({"id": f"f{k}"} if k % 4 == 1 else {}),
         "properties": {"name": name},
         "geometry": {"type": "LineString", "coordinates": p}}
        for k, (name, p) in enumerate(traces)]
    (tmp / "traces.gpx").write_text(f"<gpx>{gpx}</gpx>", encoding="utf-8")
    (tmp / "traces.kml").write_text(f"<kml><Document>{kml}</Document></kml>", encoding="utf-8")
    (tmp / "traces.geojson").write_text(
        json.dumps({"type": "FeatureCollection", "features": features}), encoding="utf-8")
    # and in the UTM zone of the first point
    lon, lat = traces[0][1][0]
    code = (32600 if lat >= 0 else 32700) + int((lon + 180) // 6) + 1
    utm = pyproj.Transformer.from_crs(4326, code, always_xy=True)
    for f in features:
        f["geometry"]["coordinates"] = [utm.transform(*p) for p in f["geometry"]["coordinates"]]
    crs = {"type": "name", "properties": {"name": f"urn:ogc:def:crs:EPSG::{code}"}}
    (tmp / "traces_utm.geojson").write_text(
        json.dumps({"type": "FeatureCollection", "crs": crs, "features": features}), encoding="utf-8")
    (tmp / "traces.csv").write_text("trace_id,lon,lat\n" + "".join(
        f"0{k},{n(round(x, 10))},{n(round(y, 10))}\n" for k, (_, p) in enumerate(traces) for x, y in p))


def rows_of_features(gj, table):
    """The rows of a GeoJSON answer; the points, whose places are columns,
    without a geometry."""
    features = gj["features"] if isinstance(gj, dict) else [{"properties": r} for r in gj]
    names = list(features[0]["properties"])
    return names, [
        (list(f["properties"].values()),
         None if table == "points" else f["geometry"]["coordinates"]) for f in features]


def rows_of_columns(columns, table):
    n = len(columns["trace_id"])
    return rows_of(columns if table != "points" else {**columns, "geometry": [None] * n})


def python_columns(x):
    columns = {c: [None if pd.isna(v) else v for v in x[c].tolist()]
               for c in x.columns if c != "geometry"}
    if "geometry" in x.columns:
        columns["geometry"] = [[list(p) for p in g.coords] for g in x.geometry]
    return columns


def main():
    warnings.filterwarnings("ignore", message=".*follow no street")
    data = sys.argv[1] if len(sys.argv) > 1 else peabiru.sample_data_path()
    points = sys.argv[2] if len(sys.argv) > 2 else str(Path(data) / "spo_points.csv")
    n = int(sys.argv[3]) if len(sys.argv) > 3 else 30
    pts = pd.read_csv(points, dtype={"id": str})[["id", "lon", "lat"]]
    bad = values = 0
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        net = data
        if Path(data).is_dir():
            net = str(tmp / "named.network")
            subprocess.run([CLI, "build", data, "--street-names", "--save-network", net, "-q"],
                           check=True, stdout=subprocess.DEVNULL)
        network = peabiru.load_network(net)
        traces = make_traces(network, pts, n)
        write_files(tmp, traces)
        (tmp / "plan.json").write_text(json.dumps(
            {"files": FILES, "options": OPTIONS, "tables": TABLES, "views": VIEWS}))
        (tmp / "dump.R").write_text(R)
        (tmp / "dump.mjs").write_text(JS % (ROOT / "js/lib/index.js").as_uri())
        subprocess.run(["Rscript", str(tmp / "dump.R"), net, str(tmp)], check=True)
        subprocess.run(["node", str(tmp / "dump.mjs"), net, str(tmp)], check=True)

        def cli(file, *extra):
            return subprocess.run([CLI, "match", net, "--trace", str(tmp / file), "-q", *extra],
                                  check=True, capture_output=True).stdout.decode("utf-8")

        def dumped(name):
            return (tmp / name).read_bytes().decode("utf-8")

        gaps = lost = 0
        for file in FILES:
            for k, (radius, accuracy, scale) in enumerate(OPTIONS):
                options = {"radius": radius, "gps_accuracy": accuracy, "carspeed_scale": scale}
                flags = [f"--{o.replace('_', '-')}={v}" for o, v in options.items()]
                for table in TABLES:
                    want = rows_of_features(
                        json.loads(cli(file, "--table", table, "--format", "geojson", *flags)), table)
                    x = peabiru.match_trace(network, tmp / file, output=table, **options)
                    what = f"{file}, {options}, {table}"
                    bad += compare(f"Python: {what}", rows_of_columns(python_columns(x), table), want)
                    name = f"{file}-{k}-{table}"
                    bad += compare(f"R: {what}", rows_of_columns(json.loads(dumped(f"r-{name}")), table), want)
                    bad += compare(f"JavaScript: {what}",
                                   rows_of_features(json.loads(dumped(f"js-{name}")), table), want)
                    values += len(want[0]) * len(want[1])
                    if table == "route":
                        gaps += (~x["matched"]).sum()
                        lost += (~x.groupby("trace_id")["matched"].any()).sum()
        for k, (geometry, side) in enumerate(VIEWS):
            want = cli(FILES[0], "--format", "osrm", "--geometry", geometry, "--driving-side", side)
            v = peabiru.match_trace(network, tmp / FILES[0], output="directions", format="osrm",
                                    geometry=geometry, driving_side=side)
            mine = "".join(f'{{"trace_id":{json.dumps(i, ensure_ascii=False)},"osrm":{t}}}\n'
                           for i, t in v.itertuples(index=False))
            for who, text in (("Python", mine), ("R", dumped(f"r-osrm-{k}")),
                              ("JavaScript", dumped(f"js-osrm-{k}"))):
                if text != want:
                    bad += 1
                    print(f"{who}: the OSRM answers with {geometry}, {side} differ")

    print(f"{len(traces)} traces of {sum(len(p) for _, p in traces)} points, in {len(FILES)} files and "
          f"with {len(OPTIONS)} sets of options ({gaps} gaps, {lost} traces on no street), and {len(VIEWS)} "
          f"sets of OSRM answers: {values} values in R, Python and JavaScript against the command line: "
          f"{'identical' if bad == 0 else f'{bad} differences'}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
