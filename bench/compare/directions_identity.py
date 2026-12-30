"""driving_directions() gives the same maneuvers and the same OSRM answers in
the R, Python and JavaScript packages as `peabiru directions` on the command
line: every value of every column, the lines, and the texts byte for byte.

    R_LIBS=<library with peabiru> PEABIRU_CLI=target/release/peabiru \\
        python bench/compare/directions_identity.py [DATA [POINTS.csv]]

Every pair of the points, on one network that the command line builds with
street names and the packages load. By default the sample network and its 27
points; give another data directory, or a network saved with street names,
and points (`id`, `lon`, `lat`), for maneuvers the sample does not have, such
as roundabouts. Needs
the Python package installed, the R package in a library R finds (with
jsonlite and sf), and the JavaScript package built (js/pkg). Exits 1 when
anything differs.
"""

import json
import os
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

import pandas as pd

import peabiru

ROOT = Path(__file__).resolve().parents[2]
CLI = os.environ.get("PEABIRU_CLI", str(ROOT / "target/release/peabiru"))
# the OSRM answers compared: (geometry, driving side)
VIEWS = [("polyline6", "right"), ("polyline", "left"), ("geojson", "right")]

R = r"""
suppressMessages(library(peabiru))
options(peabiru.output = "data.frame")
a <- commandArgs(trailingOnly = TRUE)
net <- load_network(a[1])
pts <- read.csv(a[2], colClasses = c(id = "character"))
x <- driving_directions(net, pts, pts, all_to_all = TRUE)
xy <- sf::st_coordinates(x$geometry)
lines <- lapply(split(seq_len(nrow(xy)), xy[, "L1"]), function(i) unname(xy[i, 1:2]))
out <- c(as.list(sf::st_drop_geometry(x)), list(geometry = unname(lines)))
con <- file(file.path(a[3], "r.json"), open = "w", encoding = "UTF-8")
writeLines(jsonlite::toJSON(out, digits = I(17), na = "null", auto_unbox = FALSE), con)
close(con)
plain <- driving_directions(net, pts, pts, all_to_all = TRUE, drop_geometry = TRUE)
stopifnot(identical(plain, sf::st_drop_geometry(x)))
views <- list(%(views)s)
for (k in seq_along(views)) {
  v <- driving_directions(net, pts, pts, all_to_all = TRUE, format = "osrm",
                          geometry = views[[k]][1], driving_side = views[[k]][2])
  con <- file(file.path(a[3], paste0("r-", k - 1, ".jsonl")), open = "wb")
  writeLines(enc2utf8(paste0("{\"from_id\":\"", v$from_id, "\",\"to_id\":\"", v$to_id,
                             "\",\"osrm\":", v$osrm, "}")), con, useBytes = TRUE)
  close(con)
}
"""

JS = r"""
import { readFileSync, writeFileSync } from "node:fs";
import * as peabiru from "%(lib)s";
const [net, points, dir] = process.argv.slice(2);
const network = await peabiru.loadNetwork(readFileSync(net), { nThreads: 2 });
const pts = JSON.parse(readFileSync(points, "utf8"));
const x = await peabiru.drivingDirections(network, pts, pts, { allToAll: true });
writeFileSync(dir + "/js.json", JSON.stringify(x));
for (const [k, [geometry, drivingSide]] of %(views)s.entries()) {
  const v = await peabiru.drivingDirections(network, pts, pts, { allToAll: true, format: "osrm", geometry, drivingSide });
  writeFileSync(dir + `/js-${k}.jsonl`, v.map((r) => JSON.stringify(r) + "\n").join(""));
}
network.free();
"""


def rows_of(columns):
    """Rows of (values, line) from columns, `geometry` the last."""
    names = [c for c in columns if c != "geometry"]
    values = zip(*(columns[c] for c in names))
    return names, [(list(v), g) for v, g in zip(values, columns["geometry"])]


def rows_of_geojson(gj):
    features = gj["features"]
    names = list(features[0]["properties"])
    return names, [
        (list(f["properties"].values()), f["geometry"]["coordinates"]) for f in features
    ]


def compare(what, mine, cli):
    bad = 0
    if mine[0] != cli[0]:
        print(f"{what}: columns {mine[0]} != {cli[0]}")
        return 1
    if len(mine[1]) != len(cli[1]):
        print(f"{what}: {len(mine[1])} rows != {len(cli[1])}")
        return 1
    for k, (a, b) in enumerate(zip(mine[1], cli[1])):
        if a != b:
            bad += 1
            if bad <= 3:
                print(f"{what}: row {k}: {str(a)[:300]} != {str(b)[:300]}")
    if bad:
        print(f"{what}: {bad} rows differ")
    return bad


def main():
    data = sys.argv[1] if len(sys.argv) > 1 else peabiru.sample_data_path()
    points = sys.argv[2] if len(sys.argv) > 2 else str(Path(data) / "spo_points.csv")
    pts = pd.read_csv(points, dtype={"id": str})[["id", "lon", "lat"]]
    bad = 0
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        net = data
        if Path(data).is_dir():
            net = str(tmp / "named.network")
            subprocess.run([CLI, "build", data, "--street-names", "--save-network", net, "-q"],
                           check=True, stdout=subprocess.DEVNULL)

        def cli(*extra):
            return subprocess.run(
                [CLI, "directions", net, "--origins", points, "--all-to-all", "-q", *extra],
                check=True, capture_output=True).stdout.decode("utf-8")

        want = rows_of_geojson(json.loads(cli("--format", "geojson")))
        texts = [cli("--format", "osrm", "--geometry", g, "--driving-side", s) for g, s in VIEWS]

        network = peabiru.load_network(net)
        x = peabiru.driving_directions(network, pts, pts, all_to_all=True)
        columns = {
            c: [None if pd.isna(v) else v for v in x[c].tolist()]
            for c in x.columns if c != "geometry"
        }
        columns["geometry"] = [[list(p) for p in g.coords] for g in x.geometry]
        bad += compare("Python", rows_of(columns), want)
        for (g, s), text in zip(VIEWS, texts):
            v = peabiru.driving_directions(
                network, pts, pts, all_to_all=True, format="osrm", geometry=g, driving_side=s)
            mine = "".join(f'{{"from_id":"{a}","to_id":"{b}","osrm":{t}}}\n'
                           for a, b, t in v.itertuples(index=False))
            if mine != text:
                bad += 1
                print(f"Python: the OSRM answers with {g}, {s} differ")

        (tmp / "points.json").write_text(json.dumps(pts.to_dict("list")))
        r_views = ", ".join(f'c("{g}", "{s}")' for g, s in VIEWS)
        (tmp / "dump.R").write_text(R % {"views": r_views})
        (tmp / "dump.mjs").write_text(
            JS % {"lib": (ROOT / "js/lib/index.js").as_uri(), "views": json.dumps(VIEWS)})
        subprocess.run(["Rscript", str(tmp / "dump.R"), net, points, str(tmp)], check=True)
        subprocess.run(["node", str(tmp / "dump.mjs"), net, str(tmp / "points.json"), str(tmp)],
                       check=True)
        r = json.loads((tmp / "r.json").read_text(encoding="utf-8"))
        bad += compare("R", rows_of(r), want)
        js = json.loads((tmp / "js.json").read_text(encoding="utf-8"))
        bad += compare("JavaScript", rows_of_geojson(js), want)
        for who, name in (("R", "r"), ("JavaScript", "js")):
            for k, text in enumerate(texts):
                if (tmp / f"{name}-{k}.jsonl").read_bytes() != text.encode("utf-8"):
                    bad += 1
                    print(f"{who}: the OSRM answers with {', '.join(VIEWS[k])} differ")

    names, rows = want
    kinds = Counter(v[names.index("type")] for v, _ in rows)
    given = {c: sum(v[names.index(c)] is not None for v, _ in rows)
             for c in ("exit", "ref", "destination", "destination_ref", "junction_ref")}
    print(f"{len(rows)} maneuvers of {len(pts) ** 2} pairs and {len(VIEWS)} sets of OSRM answers, "
          f"in R, Python and JavaScript against the command line: "
          f"{'identical' if bad == 0 else f'{bad} differences'}")
    print("types:", ", ".join(f"{k} {n}" for k, n in kinds.most_common()))
    print("not missing:", ", ".join(f"{k} {n}" for k, n in given.items()))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
