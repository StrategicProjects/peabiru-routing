"""The car hierarchy (`peabiru build --car-hierarchy`) on large networks: what
it costs to make and what a car trip takes with it and without it.

    python3 bench/car-hierarchy/run.py --work DIR chile=chile.osm.pbf ...

For each `name=extract` of OpenStreetMap, one process after the other:

- the network built and saved without the hierarchy and with it (seconds,
  peak memory, bytes of the file);
- the hierarchy made alone, on the saved network (seconds, peak, nodes, arcs);
- `--pairs` random pairs of places by the hierarchy and `--slow-pairs` of
  the same by the search, one thread, over the whole network and within 20 km;
- one trip in a new process by each, which is what one call of
  `peabiru directions` waits for;
- `--compare` pairs by both, on all cores: the seconds must be the same and
  the edges of every trip must add up to them.

The random pairs are of `peabiru car-trips` (the same ones every time).
Results go to `results.json` beside this script, by name, the others kept;
the three searches at once of the comparison take gigabytes on a large country;
`--work` keeps the networks (twice the size of the extract, or more), which
are deleted unless `--keep`. The peak is the memory footprint on macOS and the
resident memory elsewhere. Exits 1 if a pair differs. PEABIRU_CLI is the
program (default target/release/peabiru).
"""

import argparse
import json
import os
import platform
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
CLI = os.environ.get("PEABIRU_CLI", str(HERE.parents[1] / "target/release/peabiru"))
MAC = platform.system() == "Darwin"


def run(*args):
    """Run the program: its standard output, seconds and peak in MB."""
    print("  peabiru", *args, flush=True)
    start = time.time()
    p = subprocess.run(["/usr/bin/time", "-l" if MAC else "-v", CLI, *map(str, args)],
                       capture_output=True, text=True)
    seconds = time.time() - start
    if p.returncode != 0:
        sys.exit(p.stderr)
    if MAC:
        peak = int(re.search(r"(\d+)\s+peak memory footprint", p.stderr)[1]) / 1e6
    else:
        peak = int(re.search(r"Maximum resident set size \(kbytes\): (\d+)", p.stderr)[1]) / 1e3
    return p.stdout, round(seconds, 2), round(peak)


def statistics(out, by):
    """What `peabiru car-trips` says of the trips of one of the two."""
    found = {}
    for what, key in [("milliseconds", "ms"), ("nodes", "nodes"), ("minutes of the trips", "minutes")]:
        m = re.search(rf"^{by}\t{what}: mean ([\d.]+), median ([\d.]+), 95% ([\d.]+), most ([\d.]+)",
                      out, re.M)
        if m:
            found[key] = dict(zip(["mean", "median", "p95", "max"], map(float, m.groups())))
    pairs, trips, wrong = re.search(rf"^{by}\t(\d+) pairs, (\d+) with a trip, (\d+) that", out, re.M).groups()
    found |= {"pairs": int(pairs), "trips": int(trips), "not_adding_up": int(wrong)}
    return found


def networks(name, a):
    return Path(a.work) / f"{name}-plain.network", Path(a.work) / f"{name}-car.network"


def build(name, extract, a, r):
    plain, fast = networks(name, a)
    _, seconds, peak = run("build", extract, "-q", "--save-network", plain)
    r["build"] = {"seconds": seconds, "peak_mb": peak, "bytes": plain.stat().st_size}
    _, seconds, peak = run("build", extract, "-q", "--car-hierarchy", "--save-network", fast)
    r["build_with_hierarchy"] = {"seconds": seconds, "peak_mb": peak, "bytes": fast.stat().st_size}
    r["section_bytes"] = fast.stat().st_size - plain.stat().st_size


def contraction(name, extract, a, r):
    plain, _ = networks(name, a)
    out, _, peak = run("car-trips", plain, "--make", 1, "--pairs", 0)
    made = re.search(r"(\d+) nodes \((\d+) for .*?\), (\d+) arcs, (\d+) shortcuts added, (\d+) arcs kept, (\d+)", out)
    keys = ["nodes", "restriction_nodes", "arcs", "shortcuts", "kept", "rounds"]
    r["contraction"] = {"seconds": float(re.search(r"made in ([\d.]+) s", out)[1]), "peak_mb": peak,
                        **dict(zip(keys, map(int, made.groups())))}
    streets = re.search(r"streets\t(\d+) vertices, (\d+) directed edges, (\d+) turn restrictions, (\d+) of", out)
    r["streets"] = dict(zip(["vertices", "edges", "restrictions", "with_via_ways"], map(int, streets.groups())))


def trips(name, extract, a, r):
    _, fast = networks(name, a)
    for where, near in [("country", []), ("within_20_km", ["--near", 20])]:
        r[where] = {}
        for by, pairs in [("hierarchy", a.pairs), ("search", a.slow_pairs)]:
            out, _, _ = run("car-trips", fast, "--by", by, "--pairs", pairs, "--threads", 1, *near)
            r[where][by] = statistics(out, by)


def one_trip(name, extract, a, r):
    _, fast = networks(name, a)
    r["one_trip"] = {}
    for by in ["hierarchy", "search"]:
        _, seconds, peak = run("car-trips", fast, "--by", by, "--pairs", 1, "--near", 20, "--threads", 1)
        r["one_trip"][by] = {"seconds": seconds, "peak_mb": peak}


def compare(name, extract, a, r):
    _, fast = networks(name, a)
    r["compared"] = []
    for more in [[], ["--near", 20], ["--limit", 240], ["--near", 20, "--limit", 15], ["--near", 50, "--heading", 1],
                 ["--near", 1, "--restrictions", 1]]:
        out, _, _ = run("car-trips", fast, "--pairs", a.compare, "--seed", 7, "--threads", a.threads, *more)
        pairs, differ, ways = map(int, re.search(
            r"compared\t(\d+) pairs, (\d+) of other seconds, (\d+) of", out).groups())
        wrong = sum(statistics(out, by)["not_adding_up"] for by in ["hierarchy", "search"])
        r["compared"].append({"options": " ".join(map(str, more)), "pairs": pairs, "of_other_seconds": differ,
                              "by_another_way": ways, "not_adding_up": wrong,
                              "trips": statistics(out, "search")["trips"]})


STEPS = {f.__name__: f for f in [build, contraction, trips, one_trip, compare]}


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("extracts", nargs="+", metavar="name=extract.osm.pbf")
    p.add_argument("--work", required=True, help="directory for the networks")
    p.add_argument("--pairs", type=int, default=5000)
    p.add_argument("--slow-pairs", type=int, default=40)
    p.add_argument("--compare", type=int, default=1000)
    p.add_argument("--threads", type=int, default=4, help="threads of the comparison")
    p.add_argument("--keep", action="store_true")
    p.add_argument("--steps", default=",".join(STEPS), help="some of them alone, on networks kept by an earlier run")
    p.add_argument("--results", default=str(HERE / "results.json"))
    a = p.parse_args()
    Path(a.work).mkdir(parents=True, exist_ok=True)
    steps = [STEPS[s] for s in a.steps.split(",")]
    file, bad = Path(a.results), 0
    for item in a.extracts:
        name, extract = item.split("=", 1)
        print(name, flush=True)
        results = json.loads(file.read_text()) if file.exists() else {}
        r = results.setdefault(name, {})
        for step in steps:
            step(name, extract, a, r)
            file.write_text(json.dumps(results, indent=1) + "\n")
        if compare in steps:
            bad += sum(c["of_other_seconds"] + c["not_adding_up"] for c in r["compared"])
        if not a.keep:
            for network in networks(name, a):
                network.unlink(missing_ok=True)
    sys.exit(1 if bad else 0)


main()
