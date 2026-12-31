"""On a network built with the car hierarchy, driving_directions() and the car
trips of detailed_itineraries() are the same in the R, Python and JavaScript
packages as in the command line, and take the seconds they take on a network
built without it.

    R_LIBS=<library with peabiru> PEABIRU_CLI=target/release/peabiru \\
        python bench/compare/car_hierarchy_identity.py [DIR [POINTS.csv]]

Every pair of the points, by default the sample network and its 27 points; or
the directory of another network, with a .pbf file and any GTFS feeds, and
points (`id`, `lon`, `lat`). The directions are compared by
directions_identity.py, on the network that the command line builds and the
packages load; for the itineraries each package builds the network itself.
Needs what directions_identity.py does. Exits 1 when anything differs.
"""

import json
import subprocess
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

import pandas as pd

import peabiru
from directions_identity import CLI, ROOT, compare, rows_of, rows_of_geojson

DEPARTURE = "2019-05-13T14:00:00"

R = r"""
suppressMessages(library(peabiru))
options(peabiru.output = "data.frame")
a <- commandArgs(trailingOnly = TRUE)
net <- build_network(a[1], car_hierarchy = TRUE)
stopifnot(any(grepl("with the car hierarchy", capture.output(print(net)))))
# not read.csv(), which may read another last digit
pts <- as.data.frame(jsonlite::fromJSON(a[2]))
x <- detailed_itineraries(net, pts, pts, mode = "CAR", all_to_all = TRUE, osm_link_ids = TRUE,
                          departure_datetime = as.POSIXct("%s", format = "%%Y-%%m-%%dT%%H:%%M:%%S"))
xy <- sf::st_coordinates(x$geometry)
lines <- lapply(split(seq_len(nrow(xy)), xy[, "L1"]), function(i) unname(xy[i, 1:2]))
out <- c(as.list(sf::st_drop_geometry(x)), list(geometry = unname(lines)))
con <- file(a[3], open = "w", encoding = "UTF-8")
writeLines(jsonlite::toJSON(out, digits = I(17), na = "null", auto_unbox = FALSE), con)
close(con)
""" % DEPARTURE

JS = r"""
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import * as peabiru from "%s";
const [dir, points, out] = process.argv.slice(2);
const files = readdirSync(dir).sort();
const pbf = readFileSync(join(dir, files.find((f) => f.endsWith(".pbf"))));
const gtfs = files.filter((f) => f.endsWith(".zip")).map((name) => ({ name, data: readFileSync(join(dir, name)) }));
const network = await peabiru.buildNetwork({ pbf, gtfs, carHierarchy: true });
if (!network.info().car_hierarchy) throw new Error("no hierarchy");
const pts = JSON.parse(readFileSync(points, "utf8"));
const x = await peabiru.detailedItineraries(network, pts, pts, { mode: "CAR", allToAll: true, osmLinkIds: true, departureDatetime: new Date("%s") });
writeFileSync(out, JSON.stringify(x));
network.free();
""" % ((ROOT / "js/lib/index.js").as_uri(), DEPARTURE)


def seconds_of(directions):
    """The seconds of each pair, from the maneuvers."""
    names, rows = directions
    a, b, d = (names.index(c) for c in ("from_id", "to_id", "duration"))
    out = defaultdict(int)
    for v, _ in rows:
        out[v[a], v[b]] += v[d]
    return out


def main():
    data = sys.argv[1] if len(sys.argv) > 1 else peabiru.sample_data_path()
    points = sys.argv[2] if len(sys.argv) > 2 else str(Path(data) / "spo_points.csv")
    pts = pd.read_csv(points, dtype={"id": str})[["id", "lon", "lat"]]
    bad = 0
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        nets = {}
        for kind, extra in (("search", []), ("hierarchy", ["--car-hierarchy"])):
            nets[kind] = str(tmp / f"{kind}.network")
            subprocess.run([CLI, "build", data, "--street-names", *extra, "--save-network",
                            nets[kind], "-q"], check=True, stdout=subprocess.DEVNULL)

        def cli(command, kind, *extra):
            out = subprocess.run(
                [CLI, command, nets[kind], "--origins", points, "--all-to-all", "-q",
                 "--format", "geojson", *extra], check=True, capture_output=True).stdout
            return rows_of_geojson(json.loads(out.decode("utf-8")))

        # the packages against the command line: the directions
        bad += subprocess.run(
            [sys.executable, str(ROOT / "bench/compare/directions_identity.py"),
             nets["hierarchy"], points]).returncode

        # with the hierarchy against without it: the seconds of every pair
        seconds = {k: seconds_of(cli("directions", k)) for k in nets}
        if seconds["hierarchy"] != seconds["search"]:
            bad += 1
            print("the seconds of the directions differ with the hierarchy")
        car = ["--mode", "CAR", "--osm-link-ids", "--departure", DEPARTURE]
        trips = {k: cli("itineraries", k, *car) for k in nets}
        names, want = trips["hierarchy"]
        kept = [i for i, c in enumerate(names) if "distance" not in c and "id_list" not in c]
        times = {k: [[v[i] for i in kept] for v, _ in t[1]] for k, t in trips.items()}
        if times["hierarchy"] != times["search"]:
            bad += 1
            print("the times of the itineraries differ with the hierarchy")
        other_way = sum(a != b for a, b in zip(want, trips["search"][1]))

        # the packages against the command line: the itineraries
        network = peabiru.build_network(data, car_hierarchy=True)
        assert network.info()["car_hierarchy"]
        x = peabiru.detailed_itineraries(
            network, pts, pts, mode="CAR", all_to_all=True, osm_link_ids=True,
            departure_datetime=pd.Timestamp(DEPARTURE).to_pydatetime())
        columns = {c: [None if pd.isna(v) else v for v in x[c].tolist()]
                   for c in x.columns if c != "geometry"}
        columns["geometry"] = [[list(p) for p in g.coords] for g in x.geometry]
        bad += compare("Python", rows_of(columns), trips["hierarchy"])

        (tmp / "points.json").write_text(json.dumps(pts.to_dict("list")))
        (tmp / "dump.R").write_text(R)
        (tmp / "dump.mjs").write_text(JS)
        subprocess.run(["Rscript", str(tmp / "dump.R"), data, str(tmp / "points.json"),
                        str(tmp / "r.json")],
                       check=True)
        subprocess.run(["node", str(tmp / "dump.mjs"), data, str(tmp / "points.json"),
                        str(tmp / "js.json")], check=True)
        bad += compare("R", rows_of(json.loads((tmp / "r.json").read_text(encoding="utf-8"))),
                       trips["hierarchy"])
        js = json.loads((tmp / "js.json").read_text(encoding="utf-8"))
        bad += compare("JavaScript", rows_of_geojson(js), trips["hierarchy"])

    print(f"{len(want)} car itineraries of {len(pts) ** 2} pairs, in R, Python and JavaScript against "
          f"the command line, and their times against those without the hierarchy: "
          f"{'identical' if bad == 0 else f'{bad} differences'}")
    print(f"itineraries by another way, or with another line, than without it: {other_way}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
