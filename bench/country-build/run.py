"""Building the network of a country (`peabiru build COUNTRY.osm.pbf
--save-network FILE`): seconds, memory and size of the file, with this
version and with an earlier one.

    python3 bench/country-build/run.py --work DIR [--before PROGRAM] chile=chile.osm.pbf ...

For each `name=extract` of OpenStreetMap, one process after the other, the
network is built and saved

- `streets`: with the streets alone;
- `names`: with their names (`--street-names`);
- `phone`: with the names and the car hierarchy (`--car-hierarchy`), what an
  app that gives driving directions needs;
- `phone_car_only`: the same for cars alone (`--car-only`);

by the program PEABIRU_CLI (default target/release/peabiru) and, with
`--before`, by another one, whose file must be the same to the last byte
(compared by SHA-256).

`peak_mb` is the most memory the process had, in millions of bytes: the
footprint on macOS, which counts what the system has compressed or swapped
and not the files it keeps in memory, and the resident memory elsewhere
(`resident_mb`, which is there on both, is less than the footprint when the
system is short of memory). `cpu_seconds` are of all threads together.
Results go to `results.json` beside this script, by name, the others kept.
`--work` keeps one file at a time, up to two and a half times the size of the
extract. Exits 1 if a file differs.
"""

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
CLI = os.environ.get("PEABIRU_CLI", str(HERE.parents[1] / "target/release/peabiru"))
MAC = platform.system() == "Darwin"
NETWORKS = {
    "streets": [],
    "names": ["--street-names"],
    "phone": ["--street-names", "--car-hierarchy"],
    "phone_car_only": ["--street-names", "--car-hierarchy", "--car-only"],
}


def build(program, extract, options, file):
    """One build: what it took, what is in the network, and the file's hash."""
    print(f"  {Path(program).name} build {extract}", *options, flush=True)
    p = subprocess.run(["/usr/bin/time", "-l" if MAC else "-v", program, "build", extract, "-q", *options,
                        "--save-network", str(file)], capture_output=True, text=True)
    if p.returncode != 0:
        sys.exit(p.stderr)
    if MAC:
        real, user, system = (float(x.replace(",", ".")) for x in re.search(
            r"([\d.,]+) real\s+([\d.,]+) user\s+([\d.,]+) sys", p.stderr).groups())
        resident = int(re.search(r"(\d+)\s+maximum resident", p.stderr)[1]) / 1e6
        peak = int(re.search(r"(\d+)\s+peak memory footprint", p.stderr)[1]) / 1e6
    else:
        clock = re.search(r"Elapsed .*: ([\d:.]+)", p.stderr)[1].split(":")
        real = sum(float(x) * 60 ** i for i, x in enumerate(reversed(clock)))
        user = float(re.search(r"User time \(seconds\): ([\d.]+)", p.stderr)[1])
        system = float(re.search(r"System time \(seconds\): ([\d.]+)", p.stderr)[1])
        resident = peak = int(re.search(r"Maximum resident set size \(kbytes\): (\d+)", p.stderr)[1]) * 1024 / 1e6
    found = {"seconds": real, "cpu_seconds": round(user + system, 2), "peak_mb": round(peak),
             "resident_mb": round(resident)}
    print("   ", found, flush=True)
    size = {k: int(re.search(rf"^{t}: (\d+)", p.stdout, re.M)[1]) for k, t in
            [("vertices", "street vertices"), ("edges", "street edges"), ("restrictions", "turn restrictions")]}
    size["bytes"] = file.stat().st_size
    with open(file, "rb") as f:
        size["sha256"] = hashlib.file_digest(f, "sha256").hexdigest()
    file.unlink()
    return found, size


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("extracts", nargs="+", metavar="name=extract.osm.pbf")
    p.add_argument("--work", required=True, help="directory for the networks")
    p.add_argument("--before", help="the program of an earlier version")
    p.add_argument("--networks", default=",".join(NETWORKS), help="some of the four alone")
    p.add_argument("--results", default=str(HERE / "results.json"))
    a = p.parse_args()
    Path(a.work).mkdir(parents=True, exist_ok=True)
    results, differ = Path(a.results), 0
    for item in a.extracts:
        name, extract = item.split("=", 1)
        print(name, flush=True)
        for kind in a.networks.split(","):
            file = Path(a.work) / f"{name}-{kind}.network"
            after, size = build(CLI, extract, NETWORKS[kind], file)
            row = {**size, "after": after}
            if a.before:
                row["before"], other = build(a.before, extract, NETWORKS[kind], file)
                row["same_file"] = other == size
                differ += not row["same_file"]
            all_of_them = json.loads(results.read_text()) if results.exists() else {}
            country = all_of_them.setdefault(name, {})
            country["extract_bytes"] = Path(extract).stat().st_size
            country[kind] = row
            results.write_text(json.dumps(all_of_them, indent=1) + "\n")
    sys.exit(1 if differ else 0)


main()
