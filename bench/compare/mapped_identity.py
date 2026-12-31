"""On a network used from its file (format 4, saved with `mappable`), the R,
Python and JavaScript packages give what the command line gives, and that is
what it gives on the same network read whole; and each writes the same file.

    R_LIBS=<library with peabiru> PEABIRU_CLI=target/release/peabiru \\
        python bench/compare/mapped_identity.py [DATA [POINTS.csv [TRACES]]]

Every pair of the points, by default on the sample network and its 27 points;
or give a data directory, or a saved network, and points (`id`, `lon`, `lat`),
and how many traces to match. The network has the names of its streets and
the car hierarchy (when it is built here). Compared: driving directions and
their OSRM answers (directions_identity.py), matched traces
(match_identity.py), and here the car itineraries with their lines and the
walk matrix; the bytes of the network saved again by each package, in both
formats; and that each verifies a good file and refuses a damaged one.
Needs what directions_identity.py and match_identity.py do. Exits 1 when
anything differs.
"""

import json
import subprocess
import sys
import tempfile
from pathlib import Path

import pandas as pd

import peabiru
from directions_identity import CLI, ROOT, compare, rows_of, rows_of_geojson

DEPARTURE = "2019-05-13T14:00:00"

R = r"""
suppressMessages(library(peabiru))
options(peabiru.output = "data.frame")
a <- commandArgs(trailingOnly = TRUE)
dir <- a[1]
net <- load_network(file.path(dir, "mapped.network"))
# not read.csv(), which may read another last digit
pts <- as.data.frame(jsonlite::fromJSON(file.path(dir, "points.json")))
x <- detailed_itineraries(net, pts, pts, mode = "CAR", all_to_all = TRUE, osm_link_ids = TRUE,
                          departure_datetime = as.POSIXct("%s", format = "%%Y-%%m-%%dT%%H:%%M:%%S"))
xy <- sf::st_coordinates(x$geometry)
lines <- lapply(split(seq_len(nrow(xy)), xy[, "L1"]), function(i) unname(xy[i, 1:2]))
walk <- travel_time_matrix(net, pts, pts, mode = "WALK")
verify_network(file.path(dir, "mapped.network"))
bad <- tryCatch({ verify_network(file.path(dir, "damaged.network")); "" }, error = conditionMessage)
save_network(net, file.path(dir, "r4.network"), mappable = TRUE)
save_network(net, file.path(dir, "r3.network"))
out <- list(itineraries = c(as.list(sf::st_drop_geometry(x)), list(geometry = unname(lines))),
            walk = as.list(walk), damaged = bad)
con <- file(file.path(dir, "r.json"), open = "w", encoding = "UTF-8")
writeLines(jsonlite::toJSON(out, digits = I(17), na = "null", auto_unbox = FALSE), con)
close(con)
""" % DEPARTURE

JS = r"""
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import * as peabiru from "%s";
const dir = process.argv[2];
const bytes = readFileSync(join(dir, "mapped.network"));
const network = await peabiru.loadNetwork(bytes);
const pts = JSON.parse(readFileSync(join(dir, "points.json"), "utf8"));
const itineraries = await peabiru.detailedItineraries(network, pts, pts, { mode: "CAR", allToAll: true, osmLinkIds: true, departureDatetime: new Date("%s") });
// columns, the minutes in a typed array
const walk = Object.fromEntries(Object.entries(await peabiru.travelTimeMatrix(network, pts, pts, { mode: "WALK" })).map(([k, v]) => [k, Array.from(v)]));
await peabiru.verifyNetwork(bytes);
const damaged = await peabiru.verifyNetwork(readFileSync(join(dir, "damaged.network"))).then(() => "", (e) => e.message);
writeFileSync(join(dir, "js4.network"), await network.toBytes({ mappable: true }));
writeFileSync(join(dir, "js3.network"), await network.toBytes());
writeFileSync(join(dir, "js.json"), JSON.stringify({ itineraries, walk, damaged }));
network.free();
""" % ((ROOT / "js/lib/index.js").as_uri(), DEPARTURE)


def matrix_rows(columns):
    """Rows of (from, to, minutes) from the columns of a matrix."""
    return sorted(zip(*(columns[c] for c in ("from_id", "to_id", "travel_time_p50"))))


def main():
    data = sys.argv[1] if len(sys.argv) > 1 else peabiru.sample_data_path()
    points = sys.argv[2] if len(sys.argv) > 2 else str(Path(data) / "spo_points.csv")
    traces = sys.argv[3:4]
    pts = pd.read_csv(points, dtype={"id": str})[["id", "lon", "lat"]]
    bad = 0

    def check(ok, what):
        nonlocal bad
        if not ok:
            bad += 1
            print(what)

    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        whole, mapped = str(tmp / "whole.network"), str(tmp / "mapped.network")
        named = ["--street-names", "--car-hierarchy"] if Path(data).is_dir() else []
        subprocess.run([CLI, "build", data, *named, "--save-network", whole, "-q"], check=True,
                       stdout=subprocess.DEVNULL)
        subprocess.run([CLI, "build", whole, "--save-network", mapped, "--mappable", "-q"],
                       check=True, stdout=subprocess.DEVNULL)
        whole_bytes, mapped_bytes = Path(whole).read_bytes(), Path(mapped).read_bytes()
        check(mapped_bytes[8] == 4 and whole_bytes[8] < 4, "the files are not of the two formats")
        damaged = bytearray(mapped_bytes)
        damaged[200] ^= 1
        (tmp / "damaged.network").write_bytes(damaged)
        (tmp / "points.json").write_text(json.dumps(pts.to_dict("list")))

        # the packages against the command line, all on the mapped file
        for script, extra in (("directions_identity.py", []), ("match_identity.py", traces)):
            check(subprocess.run([sys.executable, str(ROOT / "bench/compare" / script), mapped,
                                  points, *extra]).returncode == 0, f"{script} failed")

        # the command line, on the mapped file against the one read whole
        def cli(command, net, *extra):
            return subprocess.run([CLI, command, net, "--origins", points, "-q", *extra],
                                  check=True, capture_output=True).stdout

        car = ["--all-to-all", "--mode", "CAR", "--osm-link-ids", "--departure", DEPARTURE,
               "--format", "geojson"]
        walk = ["--destinations", points, "--mode", "WALK"]
        out = {}
        for what, command, extra in (
            ("directions", "directions", ["--all-to-all", "--format", "geojson"]),
            ("itineraries", "itineraries", car),
            ("walk", "matrix", walk),
        ):
            out[what] = cli(command, mapped, *extra)
            check(out[what] == cli(command, whole, *extra),
                  f"command line: the {what} differ from those on the network read whole")
        itineraries = rows_of_geojson(json.loads(out["itineraries"].decode("utf-8")))
        (tmp / "walk.csv").write_bytes(out["walk"])
        minutes = matrix_rows(pd.read_csv(tmp / "walk.csv", dtype={"from_id": str, "to_id": str})
                              .to_dict("list"))

        network = peabiru.load_network(mapped)
        x = peabiru.detailed_itineraries(
            network, pts, pts, mode="CAR", all_to_all=True, osm_link_ids=True,
            departure_datetime=pd.Timestamp(DEPARTURE).to_pydatetime())
        columns = {c: [None if pd.isna(v) else v for v in x[c].tolist()]
                   for c in x.columns if c != "geometry"}
        columns["geometry"] = [[list(p) for p in g.coords] for g in x.geometry]
        peabiru.verify_network(mapped)
        try:
            said = peabiru.verify_network(tmp / "damaged.network") or ""
        except ValueError as e:
            said = str(e)
        peabiru.save_network(network, tmp / "py4.network", mappable=True)
        peabiru.save_network(network, tmp / "py3.network")
        got = {"Python": ("py", rows_of(columns), matrix_rows(
            peabiru.travel_time_matrix(network, pts, pts, mode="WALK").to_dict("list")), said)}

        (tmp / "dump.R").write_text(R)
        (tmp / "dump.mjs").write_text(JS)
        subprocess.run(["Rscript", str(tmp / "dump.R"), str(tmp)], check=True)
        subprocess.run(["node", str(tmp / "dump.mjs"), str(tmp)], check=True)
        r = json.loads((tmp / "r.json").read_text(encoding="utf-8"))
        got["R"] = ("r", rows_of(r["itineraries"]), matrix_rows(r["walk"]), r["damaged"][0])
        js = json.loads((tmp / "js.json").read_text(encoding="utf-8"))
        got["JavaScript"] = ("js", rows_of_geojson(js["itineraries"]), matrix_rows(js["walk"]),
                             js["damaged"])

        for who, (name, trips, matrix, said) in got.items():
            bad += compare(who, trips, itineraries)
            check(matrix == minutes, f"{who}: the walk matrix differs")
            check("damaged" in said, f"{who}: the damaged file was not refused: {said!r}")
            check((tmp / f"{name}4.network").read_bytes() == mapped_bytes,
                  f"{who}: the mappable file saved again differs")
            check((tmp / f"{name}3.network").read_bytes() == whole_bytes,
                  f"{who}: the file saved again to be read whole differs")

    print(f"{len(itineraries[1])} car itineraries and {len(minutes)} walks of {len(pts) ** 2} "
          f"pairs, and the files saved again, in R, Python and JavaScript against the command "
          f"line on a network used from its file: "
          f"{'identical' if bad == 0 else f'{bad} differences'}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
