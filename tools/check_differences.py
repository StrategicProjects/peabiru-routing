#!/usr/bin/env python3
"""Check that the three comparison pages list the same differences.

Each package has one page comparing it with r5r 2.5.0 (the only page of the
package that names r5r); the differences are listed there, in the terms of
each language:

- R:          r/vignettes/articles/coming-from-r5r.Rmd
- Python:     python/docs/coming-from-r5.md
- JavaScript: site/js/src/differences.md

The guide of the Rust crate has a page comparing it with r5r too
(site/rust/src/parity.md), in prose; only the differences marked for "Rust"
below must be marked there (and no others).

Each item is preceded by a marker, ``<!-- diff:<id> -->``. This script checks
that every page has the markers of every difference that applies to its
language (ITEMS below), and no others, so that a difference added to or
removed from one page is not forgotten in the others. Run from the
repository's root; exit status 1 on any mismatch.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

PAGES = {
    "R": Path("r/vignettes/articles/coming-from-r5r.Rmd"),
    "Python": Path("python/docs/coming-from-r5.md"),
    "JavaScript": Path("site/js/src/differences.md"),
}

ALL = frozenset(PAGES)
PAGES["Rust"] = Path("site/rust/src/parity.md")

# id -> the languages whose page must list it
ITEMS: dict[str, frozenset[str]] = {
    # general
    "no-java": ALL,
    "result-type": ALL,
    "network-in-memory": ALL,
    "n-threads-build": ALL,
    "verbose-progress": ALL,
    "error-classes": ALL,
    "deprecated-args": ALL,
    # R reprojects sf inputs; the Python and JavaScript pages say "R only"
    "sf-any-crs": ALL,
    # where peabiru does not depend on the run or the machine
    "gtfs-errors-order": ALL,
    "elevation-strictmath": ALL,
    "street-expanded": ALL,
    # r5r refuses; peabiru routes with expected waits
    "itineraries-frequency": ALL,
    # r5r's itineraries leave out the walk off the street at the destination
    # of a direct trip, its matrices count it; peabiru counts it in both
    "itineraries-off-street": ALL,
    "platform-order": ALL,
    # where peabiru routes differently on purpose
    "fares-frequency": ALL,
    # r5r's car itineraries are not the fastest route; peabiru's are
    "itineraries-car-fastest": ALL,
    # r5r's itineraries go to an end of the street segment both points meet
    # and back; peabiru's go straight along it, as the matrices do
    "itineraries-same-segment": ALL,
    # r5r's car times to a point leave out the turn onto the point's street
    # segment; peabiru counts it, as its car itineraries do
    "car-turn-at-destination": ALL,
    # r5r keeps the first way through a turn restriction to reach a street;
    # peabiru the fastest
    "car-fastest-in-restrictions": ALL,
    # r5r's turn restrictions lose their turn where a stop, a park-and-ride
    # or another street cuts one of their streets; peabiru's do not
    "car-restrictions-on-cut-streets": ALL | {"Rust"},
    # r5r puts points at the corners of their streets where the longitudes
    # are many for the latitude (New Zealand, Alaska); peabiru does not
    "linking-at-far-longitudes": ALL | {"Rust"},
    # r5r opens the other direction of a street to bicycles where a tag
    # closes one; peabiru only closes it
    "bicycle-closed-directions": ALL | {"Rust"},
    # r5r rides the parts of the street segments at the two ends of a
    # bicycle trip whatever they allow; peabiru walks those a cyclist may
    # not ride
    "bicycle-end-parts": ALL | {"Rust"},
    # warnings peabiru adds
    "elevation-wrapped": ALL,
    "isochrone-repair": frozenset({"R"}),
    # errors where r5r fails later or routes on wrong values
    "errors-instead-of-failures": ALL,
    "scenario-wrap": ALL,
    # refusals
    "refuse-fare-calculators": ALL,
    "refuse-elevation-formats": ALL,
    "refuse-multiple-pbf": ALL,
    "refuse-pareto-output-dir": frozenset({"R", "Python"}),
    # JavaScript has no output_dir
    "output-dir-ids": frozenset({"R", "Python"}),
    "car-egress-history": ALL,
    # files and geometries
    "write-fare-zip": ALL,
    "isochrone-make-valid": frozenset({"Python", "JavaScript"}),
}

MARKER = re.compile(r"<!--\s*diff:([a-z0-9-]+)\s*-->")


def main() -> int:
    root = Path(__file__).resolve().parent.parent
    bad = False
    for lang, rel in PAGES.items():
        path = root / rel
        found = MARKER.findall(path.read_text(encoding="utf-8"))
        want = {i for i, langs in ITEMS.items() if lang in langs}
        dups = sorted({i for i in found if found.count(i) > 1})
        unknown = sorted(set(found) - set(ITEMS))
        missing = sorted(want - set(found))
        extra = sorted(set(found) & set(ITEMS) - want)
        for what, ids in (("missing", missing), ("not for this language", extra),
                          ("unknown", unknown), ("repeated", dups)):
            if ids:
                bad = True
                print(f"{rel}: {what}: {', '.join(ids)}")
        if not (missing or extra or unknown or dups):
            print(f"{rel}: {len(found)} differences, as expected")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
