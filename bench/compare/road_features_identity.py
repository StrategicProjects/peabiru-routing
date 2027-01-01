"""Networks with their tolls, ferries and unpaved streets, and with cars slowed
by the surface, are the same in the R, Python and JavaScript packages as on the
command line: driving_directions(), its OSRM answers and the car trips of
detailed_itineraries(), with several sets of `avoid`, and street_edges() of every
edge (of 14,000, on a network with more), every value of every column, the lines, and the texts byte for byte. So is a network without them,
whose results have none of the columns.

    R_LIBS=<library with peabiru> PEABIRU_CLI=target/release/peabiru \\
        python bench/compare/road_features_identity.py [EXTRACT.osm.pbf POINTS.csv]

Every pair of the points (`id`, `lon`, `lat`), by default those of the small
sample made by tools/river_sample.py; give an extract with tolls, ferries and
unpaved streets for more. Each package builds its own networks. PEABIRU_CLI may
be that of another version, for what is not to change. Needs what
directions_identity.py does. Exits 1 when anything differs.
"""

import json
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

import pandas as pd

import peabiru
from directions_identity import CLI, ROOT, compare, rows_of, rows_of_geojson

DEPARTURE = "2019-05-13T14:00:00"
SAMPLE = ROOT / "js/tests/data"
ROAD = ["toll_distance", "ferry_distance", "unpaved_distance", "not_avoided"]
ALL = ["toll", "ferry", "unpaved"]
EDGES = ["surface", *ALL]
# the networks: name, road_features, surface_speeds, car_hierarchy, and the
# sets to avoid on each
NETWORKS = [
    ("plain", False, False, True, [[]]),
    ("slower", False, True, False, [[]]),
    ("marked", True, False, True,
     [[], ["toll"], ["ferry"], ["unpaved"], ["toll", "ferry"], ALL]),
    ("marked and slower", True, {"gravel": 0.5, "bad": 30}, True, [[], ["unpaved"], ALL]),
]

R = r"""
suppressMessages(library(peabiru))
options(peabiru.output = "data.frame")
a <- commandArgs(trailingOnly = TRUE)
networks <- jsonlite::fromJSON(a[2], simplifyVector = FALSE)
# not read.csv(), which may read another last digit
pts <- as.data.frame(jsonlite::fromJSON(a[3]))
save <- function(x, file) {
  xy <- sf::st_coordinates(x$geometry)
  lines <- lapply(split(seq_len(nrow(xy)), xy[, "L1"]), function(i) unname(xy[i, 1:2]))
  out <- c(as.list(sf::st_drop_geometry(x)), list(geometry = unname(lines)))
  con <- file(file.path(a[4], file), open = "w", encoding = "UTF-8")
  writeLines(jsonlite::toJSON(out, digits = I(17), na = "null", auto_unbox = FALSE), con)
  close(con)
}
departure <- as.POSIXct("%s", format = "%%Y-%%m-%%dT%%H:%%M:%%S")
k <- 0
for (j in seq_along(networks)) {
  n <- networks[[j]]
  speeds <- if (is.list(n[[3]])) unlist(n[[3]]) else n[[3]]
  net <- build_network(a[1], street_names = TRUE, road_features = n[[2]], surface_speeds = speeds,
                       car_hierarchy = n[[4]])
  edges <- street_edges(net, seq_len(peabiru:::rs_network_info(net$ptr)$edges) - 1)
  con <- file(file.path(a[4], paste0("r-e", j - 1, ".json")), open = "w", encoding = "UTF-8")
  writeLines(jsonlite::toJSON(as.list(edges), digits = I(17), na = "null", auto_unbox = FALSE), con)
  close(con)
  for (avoid in n[[5]]) {
    avoid <- unlist(avoid)
    save(driving_directions(net, pts, pts, all_to_all = TRUE, avoid = avoid), paste0("r-d", k, ".json"))
    save(detailed_itineraries(net, pts, pts, mode = "CAR", all_to_all = TRUE, osm_link_ids = TRUE,
                              departure_datetime = departure, avoid = avoid), paste0("r-i", k, ".json"))
    v <- driving_directions(net, pts, pts, all_to_all = TRUE, format = "osrm", avoid = avoid)
    con <- file(file.path(a[4], paste0("r-o", k, ".jsonl")), open = "wb")
    writeLines(enc2utf8(paste0("{\"from_id\":\"", v$from_id, "\",\"to_id\":\"", v$to_id,
                               "\",\"osrm\":", v$osrm, "}")), con, useBytes = TRUE)
    close(con)
    k <- k + 1
  }
}
""" % DEPARTURE

JS = r"""
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import * as peabiru from "%s";
const [dir, networks, points, out] = process.argv.slice(2);
const pbf = readFileSync(join(dir, readdirSync(dir).find((f) => f.endsWith(".pbf"))));
const pts = JSON.parse(readFileSync(points, "utf8"));
const departureDatetime = new Date("%s");
let k = 0;
let j = 0;
for (const [, roadFeatures, surfaceSpeeds, carHierarchy, sets] of JSON.parse(readFileSync(networks, "utf8"))) {
  const network = await peabiru.buildNetwork({ pbf, streetNames: true, roadFeatures, surfaceSpeeds, carHierarchy });
  const edges = await peabiru.streetEdges(network, Array.from({ length: network.info().edges }, (_, i) => i));
  writeFileSync(join(out, `js-e${j++}.json`), JSON.stringify(edges));
  for (const avoid of sets) {
    const save = (kind, x) => writeFileSync(join(out, `js-${kind}${k}.json`), JSON.stringify(x));
    save("d", await peabiru.drivingDirections(network, pts, pts, { allToAll: true, avoid }));
    save("i", await peabiru.detailedItineraries(network, pts, pts, { mode: "CAR", allToAll: true, osmLinkIds: true, departureDatetime, avoid }));
    const v = await peabiru.drivingDirections(network, pts, pts, { allToAll: true, format: "osrm", avoid });
    writeFileSync(join(out, `js-o${k}.jsonl`), v.map((r) => JSON.stringify(r) + "\n").join(""));
    k++;
  }
  network.free();
}
""" % ((ROOT / "js/lib/index.js").as_uri(), DEPARTURE)


def of_frame(x):
    columns = {c: [None if pd.isna(v) else v for v in x[c].tolist()]
               for c in x.columns if c != "geometry"}
    columns["geometry"] = [[list(p) for p in g.coords] for g in x.geometry]
    return rows_of(columns)


def edge_rows(columns):
    """The names of the columns, and the rows, of a table of street edges."""
    return list(columns), list(zip(*columns.values()))


def compare_edges(network, names, tmp, j, features, name):
    """How many of the tables of every street edge of network `j` differ from
    the command line's, and how many edges are compared."""
    n = network.info()["edges"]
    # no more ids than an argument of the command line can have; the step is
    # odd, for edges of both directions
    edges = list(range(0, n, -(-n // 14_000) | 1))
    count, ids = len(edges), ",".join(map(str, edges))
    path = tmp / f"cli-e{j}.csv"
    subprocess.run([CLI, "street-edges", names, "--edge-ids", ids, "-q", "-o", str(path)],
                   check=True)
    want = pd.read_csv(path, dtype=str, keep_default_na=False)
    bad = 0
    if [c for c in want.columns if c in EDGES] != (EDGES if features else []):
        bad += 1
        print(f"the columns of the street edges, {name}: {list(want.columns)}")
    x = peabiru.street_edges(network, edges)
    rows = json.loads((tmp / f"js-e{j}.json").read_text("utf-8"))

    def every(table):  # the packages wrote all the edges
        return table[0], [table[1][e] for e in edges]

    mine = {
        "Python": edge_rows({c: [None if pd.isna(v) else v for v in x[c].tolist()] for c in x}),
        "R": every(edge_rows(json.loads((tmp / f"r-e{j}.json").read_text("utf-8")))),
        "JavaScript": every((list(rows[0]), [tuple(r.values()) for r in rows])),
    }

    def same(v, text):
        if v is None or isinstance(v, (bool, str)):
            return ("" if v is None else str(v).lower() if isinstance(v, bool) else v) == text
        return float(v) == float(text)

    there = list(want.itertuples(index=False, name=None))
    for who, (columns, got) in mine.items():
        if columns != list(want.columns) or len(got) != len(there):
            bad += 1
            print(f"{who}, street edges, {name}: {len(got)} rows of {columns}")
            continue
        wrong = [i for i, (a, b) in enumerate(zip(got, there)) if not all(map(same, a, b))]
        if wrong:
            bad += 1
            i = wrong[0]
            print(f"{who}, street edges, {name}: {len(wrong)} rows differ, first {got[i]} != {there[i]}")
    if features:
        kinds = Counter(want["surface"])
        marks = {c: int((want[c] == "true").sum()) for c in ALL}
        print(f"{name}: {count} street edges, {marks}, surfaces {dict(kinds)}")
    return bad, count


def main():
    given = sys.argv[1:] or [SAMPLE / "river_osm.pbf", SAMPLE / "river_points.csv"]
    pbf, points = (Path(p).resolve() for p in given)
    pts = pd.read_csv(points, dtype={"id": str})[["id", "lon", "lat"]]
    bad = rows = 0
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        data = tmp / "data"
        data.mkdir()
        (data / pbf.name).symlink_to(pbf)
        (tmp / "points.json").write_text(json.dumps(pts.to_dict("list")))
        (tmp / "networks.json").write_text(json.dumps(NETWORKS))
        (tmp / "dump.R").write_text(R)
        (tmp / "dump.mjs").write_text(JS)
        given = [str(data), str(tmp / "networks.json"), str(tmp / "points.json"), str(tmp)]
        subprocess.run(["Rscript", str(tmp / "dump.R"), *given], check=True)
        subprocess.run(["node", str(tmp / "dump.mjs"), *given], check=True)

        k = edges = 0
        for j, (name, features, speeds, hierarchy, sets) in enumerate(NETWORKS):
            saved = str(tmp / "cli.network")
            options = ["--street-names"]
            options += ["--road-features"] if features else []
            options += ["--car-hierarchy"] if hierarchy else []
            if speeds:
                values = [] if speeds is True else [f"{n}={v}" for n, v in speeds.items()]
                options.append("--surface-speeds" + ("=" + ",".join(values) if values else ""))
            subprocess.run([CLI, "build", str(data), *options, "--save-network", saved, "-q"],
                           check=True, stdout=subprocess.DEVNULL)
            network = peabiru.build_network(
                str(data), street_names=True, road_features=features, surface_speeds=speeds,
                car_hierarchy=hierarchy)
            wrong, count = compare_edges(network, saved, tmp, j, features, name)
            bad, edges = bad + wrong, edges + count

            for avoid in sets:
                def cli(command, *extra):
                    extra = [*extra, "--avoid", ",".join(avoid)] if avoid else extra
                    return subprocess.run(
                        [CLI, command, saved, "--origins", str(points), "--all-to-all", "-q",
                         *extra], check=True, capture_output=True).stdout.decode("utf-8")

                table = rows_of_geojson(json.loads(cli("directions", "--format", "geojson")))
                trips = rows_of_geojson(json.loads(cli(
                    "itineraries", "--format", "geojson", "--mode", "CAR", "--osm-link-ids",
                    "--departure", DEPARTURE)))
                text = cli("directions", "--format", "osrm")
                x = peabiru.driving_directions(network, pts, pts, all_to_all=True, avoid=avoid)
                y = peabiru.detailed_itineraries(
                    network, pts, pts, mode="CAR", all_to_all=True, osm_link_ids=True,
                    departure_datetime=pd.Timestamp(DEPARTURE).to_pydatetime(), avoid=avoid)
                v = peabiru.driving_directions(
                    network, pts, pts, all_to_all=True, format="osrm", avoid=avoid)
                what = f"{name}, avoid {avoid}"
                mine = {
                    "Python": (of_frame(x), of_frame(y), "".join(
                        f'{{"from_id":"{a}","to_id":"{b}","osrm":{t}}}\n'
                        for a, b, t in v.itertuples(index=False)).encode("utf-8"))}
                for who, short, read in (("R", "r", rows_of), ("JavaScript", "js", rows_of_geojson)):
                    d, i = (read(json.loads((tmp / f"{short}-{c}{k}.json").read_text("utf-8")))
                            for c in "di")
                    mine[who] = d, i, (tmp / f"{short}-o{k}.jsonl").read_bytes()
                for who, (d, i, o) in mine.items():
                    bad += compare(f"{who}, directions, {what}", d, table)
                    bad += compare(f"{who}, itineraries, {what}", i, trips)
                    if o != text.encode("utf-8"):
                        bad += 1
                        print(f"{who}: the OSRM answers differ, {what}")
                for names, _ in (table, trips):
                    if [c for c in names if c in ROAD] != (ROAD if features else []):
                        bad += 1
                        print(f"the columns of the road features, {what}: {names}")
                rows += len(table[1]) + len(trips[1])
                names, said = trips[0], [v for v, _ in trips[1]]
                seconds = sum(v[names.index("total_duration")] for v in said)
                line = f"{what}: {len(said)} itineraries, {len(table[1])} maneuvers, {seconds:.0f} min"
                if features:
                    metres = [sum(v[names.index(c)] for v in said) for c in ROAD[:3]]
                    left = Counter(v[names.index("not_avoided")] for v in said)
                    line += ", toll %d, ferry %d, unpaved %d m" % tuple(metres)
                    line += f"; not avoided: {dict(left)}"
                print(line)
                k += 1

    print(f"{rows} rows and {k} sets of OSRM answers of {len(pts) ** 2} pairs and {edges} street edges, in R, Python and "
          f"JavaScript against the command line: {'identical' if bad == 0 else f'{bad} differences'}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
