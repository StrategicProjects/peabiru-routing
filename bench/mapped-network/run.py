"""Saved networks used from their file (`peabiru build --save-network FILE
--mappable`) and networks for cars alone (`--car-only`), on large countries:
sizes, and what the first driving directions of a process wait for and take.

    python3 bench/mapped-network/run.py --work DIR chile=chile.osm.pbf ...

For each `name=extract` of OpenStreetMap, one process after the other, with
the names of the streets and the car hierarchy, the whole network and the one
for cars alone:

- built and saved in the format that is read whole and in the one that is used
  from the file (seconds and peak of the build, bytes, bytes of each section);
- a new process that opens the file, or reads it whole, and gives the
  directions of one trip: milliseconds until the network is there and until
  the answer, with none of the file in the memory of the system and with all
  of it (the median of `--repeats`), and the memory of the process;
- the same for `--trips` random trips across the country, and for trips within
  20 km;
- the check of the whole file (`peabiru verify`);
- the directions of `--compare` trips on the two networks, which must be of
  the same seconds.

"None of the file in memory" is a copy of it just written past the cache of
the system (F_NOCACHE on macOS, posix_fadvise elsewhere); mincore() says
how much of it is there anyway, and is in the results. Two figures of memory
are kept: `resident`, with the pages of the file that were used, which the
system takes back when it needs them, and on macOS `footprint`, without them.

The pairs are of `peabiru car-trips` (the same ones every time). Results go
to `results.json` beside this script, by name, the others kept. `--work` keeps
the networks (some five times the size of the extract), which are deleted
unless `--keep`. Exits 1 if a pair differs. PEABIRU_CLI is the program
(default target/release/peabiru).
"""

import argparse
import ctypes
import csv
import fcntl
import io
import json
import mmap
import os
import platform
import re
import statistics
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
CLI = os.environ.get("PEABIRU_CLI", str(HERE.parents[1] / "target/release/peabiru"))
MAC = platform.system() == "Darwin"
F_NOCACHE = 48
KINDS = {"whole": [], "car_only": ["--car-only"]}


def run(*args, quiet=False):
    """Run the program: its standard output, seconds and memory in MB."""
    if not quiet:
        print("  peabiru", *args, flush=True)
    p = subprocess.run(["/usr/bin/time", "-l" if MAC else "-v", CLI, *map(str, args)],
                       capture_output=True, text=True)
    if p.returncode != 0:
        sys.exit(p.stderr)
    if MAC:
        seconds = float(re.search(r"([\d.,]+) real", p.stderr)[1].replace(",", "."))
        memory = {"resident_mb": int(re.search(r"(\d+)\s+maximum resident", p.stderr)[1]) / 1e6,
                  "footprint_mb": int(re.search(r"(\d+)\s+peak memory footprint", p.stderr)[1]) / 1e6}
    else:
        clock = re.search(r"Elapsed .*: ([\d:.]+)", p.stderr)[1].split(":")
        seconds = sum(float(x) * 60 ** i for i, x in enumerate(reversed(clock)))
        memory = {"resident_mb": int(re.search(r"Maximum resident set size \(kbytes\): (\d+)", p.stderr)[1]) / 1e3}
    return p.stdout, seconds, {k: round(v, 1) for k, v in memory.items()}


def in_memory(file):
    """The share of a file that the system has in memory."""
    libc = ctypes.CDLL(None, use_errno=True)
    libc.mincore.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p]
    size = file.stat().st_size
    with open(file, "rb") as f, mmap.mmap(f.fileno(), size, mmap.MAP_PRIVATE,
                                          mmap.PROT_READ | mmap.PROT_WRITE) as m:
        pages = (size + mmap.PAGESIZE - 1) // mmap.PAGESIZE
        there = (ctypes.c_ubyte * pages)()
        here = ctypes.c_char.from_buffer(m)
        failed = libc.mincore(ctypes.addressof(here), size, there)
        del here
    if failed:
        sys.exit("mincore() failed")
    return round(sum(x & 1 for x in there) / pages, 4)


def copy_past_the_cache(file, to):
    with open(file, "rb", buffering=0) as a, open(to, "wb", buffering=0) as b:
        if MAC:
            fcntl.fcntl(b, F_NOCACHE, 1)
        while block := a.read(1 << 22):
            b.write(block)
        os.fsync(b.fileno())
        if not MAC:
            os.posix_fadvise(b.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)


def read_once(file):
    with open(file, "rb", buffering=0) as f:
        while f.read(1 << 22):
            pass


def network(name, kind, form, a):
    return Path(a.work) / f"{name}-{kind}-{form}.network"


def pairs(name, a, near=False):
    return Path(a.work) / f"{name}-{'near' if near else 'pairs'}.csv"


def build(name, extract, a, r):
    r.setdefault("build", {})
    for kind in a.kinds:
        more = KINDS[kind]
        read, mapped = (network(name, kind, form, a) for form in ["read", "mapped"])
        out, seconds, memory = run("build", extract, "-q", "--street-names", "--car-hierarchy", *more,
                                   "--save-network", read)
        streets = {k: int(re.search(rf"^{t}: (\d+)", out, re.M)[1]) for k, t in
                   [("vertices", "street vertices"), ("edges", "street edges"), ("restrictions", "turn restrictions")]}
        run("build", read, "-q", "--save-network", mapped, "--mappable")
        rows = csv.DictReader(io.StringIO(run("info", mapped, "--sections")[0]))
        r["build"][kind] = {**streets, "seconds": seconds, **memory, "bytes_read_whole": read.stat().st_size,
                            "bytes": mapped.stat().st_size,
                            "sections": {x["section"]: int(x["bytes"]) for x in rows}}
    if "whole" in a.kinds:
        run("car-trips", network(name, "whole", "mapped", a), "--by", "hierarchy", "--threads", 1,
            "--pairs", max(a.trips, a.compare), "--out", pairs(name, a))


def answers(file, name, a, trips, load, cold, near=False):
    """The medians of some processes that answer `trips` pairs."""
    runs, there = [], []
    for _ in range(a.repeats):
        used = file
        if cold:
            used = file.with_suffix(".copy")
            copy_past_the_cache(file, used)
        else:
            read_once(file)
        there.append(in_memory(used))
        out, _, memory = run("car-directions", used, pairs(name, a, near), "--trips", trips,
                             *(["--load", 1] if load else []), quiet=True)
        found = {"open_ms": float(re.search(r"^opened\t([\d.]+)", out, re.M)[1]),
                 "first_answer_ms": float(re.search(r"^first answer\t([\d.]+)", out, re.M)[1]), **memory}
        ms = re.search(r"mean ([\d.]+), median ([\d.]+), 95% ([\d.]+), most ([\d.]+)", out)
        found |= dict(zip(["mean_ms", "median_ms", "p95_ms", "max_ms"], map(float, ms.groups())))
        runs.append(found)
        if cold:
            used.unlink()
    return {k: round(statistics.median(x[k] for x in runs), 3) for k in runs[0]} | {
        "file_in_memory": round(statistics.median(there), 4)}


def start(name, extract, a, r):
    r.setdefault("start", {})
    for kind in a.kinds:
        r["start"].setdefault(kind, {})
        for how, form, load in [("open", "mapped", False), ("load", "mapped", True), ("load_format_3", "read", True)]:
            if form not in a.forms:
                continue
            for cold in [True, False]:
                for trips in [1, a.trips]:
                    key = f"{how}, {'cold' if cold else 'warm'}, {trips} trips"
                    print(f"  {kind}: {key}", flush=True)
                    r["start"][kind][key] = answers(network(name, kind, form, a), name, a, trips, load, cold)


def near(name, extract, a, r):
    r.setdefault("near", {})
    if "whole" in a.kinds:
        run("car-trips", network(name, "whole", "mapped", a), "--by", "hierarchy", "--threads", 1, "--near", 20,
            "--pairs", a.trips, "--out", pairs(name, a, True))
    for kind in a.kinds:
        r["near"][kind] = {}
        for cold in [True, False]:
            for trips in [1, a.trips]:
                key = f"open, {'cold' if cold else 'warm'}, {trips} trips"
                print(f"  {kind}, within 20 km: {key}", flush=True)
                r["near"][kind][key] = answers(network(name, kind, "mapped", a), name, a, trips, False, cold, True)


def verify(name, extract, a, r):
    r.setdefault("verify", {})
    for kind in a.kinds:
        _, seconds, memory = run("verify", network(name, kind, "mapped", a))
        r["verify"][kind] = {"seconds": seconds, **memory}


def compare(name, extract, a, r):
    out, _, _ = run("car-directions", network(name, "whole", "mapped", a), pairs(name, a), "--trips", a.compare,
                    "--compare", network(name, "car_only", "mapped", a))
    found = re.search(r"compared\t(\d+) pairs, (\d+) with a trip, (\d+) of other seconds, (\d+) of other "
                      r"directions; (\d+) of", out)
    r["car_only_compared"] = dict(zip(
        ["pairs", "trips", "of_other_seconds", "of_other_directions", "points_linked_elsewhere"],
        map(int, found.groups())))


STEPS = {f.__name__: f for f in [build, start, near, verify, compare]}


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("extracts", nargs="+", metavar="name=extract.osm.pbf")
    p.add_argument("--work", required=True, help="directory for the networks")
    p.add_argument("--trips", type=int, default=1000)
    p.add_argument("--compare", type=int, default=5000)
    p.add_argument("--repeats", type=int, default=5)
    p.add_argument("--keep", action="store_true")
    p.add_argument("--steps", default=",".join(STEPS), help="some of them alone, on networks kept by an earlier run")
    p.add_argument("--kinds", default=",".join(KINDS), type=lambda kinds: kinds.split(","),
                   help="one of the two networks alone, `whole` before `car_only`, whose trips are the same: with "
                        "--steps and --keep, for a country whose files do not fit the disk together")
    p.add_argument("--forms", default="mapped,read", type=lambda forms: forms.split(","),
                   help="for the step `start`, the file of one of the two formats alone, for the same reason")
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
            bad += r["car_only_compared"]["of_other_seconds"]
        if not a.keep:
            for kind in KINDS:
                for form in ["read", "mapped"]:
                    network(name, kind, form, a).unlink(missing_ok=True)
            pairs(name, a).unlink(missing_ok=True)
            pairs(name, a, True).unlink(missing_ok=True)
    sys.exit(1 if bad else 0)


main()
