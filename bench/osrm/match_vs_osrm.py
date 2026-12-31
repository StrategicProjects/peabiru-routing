"""How much of a known route a matched trace follows, for `peabiru match` and
for the match service of an OSRM server on the same traces.

    python3 bench/osrm/match_vs_osrm.py DIR [http://127.0.0.1:5011]

`DIR` is that of make_traces.py, with `DIR/<kind>.out.geojson` beside each
`DIR/<kind>.geojson`: what `peabiru match --table route --format geojson`
gave for it (`noise15b.out.geojson` is `noise15` matched with
`--gps-accuracy 15 --radius 60`). Per kind, by length, in points every 10 m:

- recall: the share of the route that the matched lines are within 4 m of;
- precision: the share of the matched lines that is within 4 m of the route;
- exact: routes matched in one piece with both at 100%;
- pieces: matched lines in all (one per route is the best);
- unmatched: routes with no line at all.

Without a server, only ours are scored. Needs shapely.
"""

import json
import math
import sys
import urllib.request

from shapely import STRtree
from shapely.geometry import LineString

K = 111320.0
# kind of trace, and the radius given to OSRM for each of its points
RUNS = [("clean", 5), ("dense3", 5), ("gps8", 10), ("sparse800", 5), ("noise15", 10), ("noise15b", 15)]


def points(line, step=10):
    n = max(1, int(line.length / step))
    return [line.interpolate(k * line.length / n) for k in range(n + 1)]


def share(a_lines, b_lines, tol=4):
    """Points of `a_lines` within `tol` metres of `b_lines`, and all of them."""
    if not a_lines:
        return 0, 0
    if not b_lines:
        return 0, sum(len(points(l)) for l in a_lines)
    tree = STRtree(b_lines)
    n = hit = 0
    for l in a_lines:
        for p in points(l):
            n += 1
            hit += b_lines[tree.nearest(p)].distance(p) <= tol
    return hit, n


def main():
    folder = sys.argv[1]
    url = sys.argv[2] if len(sys.argv) > 2 else None
    with open(folder + "/truth.json", encoding="utf-8") as f:
        truth = json.load(f)
    lats = [p[1] for c in truth.values() for p in c]
    c0 = math.cos(math.radians(sum(lats) / len(lats)))

    def flat(coords):
        return [(x * K * c0, y * K) for x, y in coords]

    def score(name, got):
        """`got`: by route, its matched lines and how many they are."""
        rh = rn = ph = pn = pieces = exact = none = 0
        for i, c in truth.items():
            route = [LineString(flat(c))]
            lines, n = got.get(i, ([], 0))
            pieces += n
            none += not lines
            a, b = share(route, lines)
            rh += a
            rn += b
            a2, b2 = share(lines, route)
            ph += a2
            pn += b2
            exact += a == b and a2 == b2 and n == 1
        print(f"{name:28s} recall {100 * rh / rn:6.2f}  precision {100 * ph / max(pn, 1):6.2f}  "
              f"exact {exact:3d}/{len(truth)}  pieces {pieces}  unmatched {none}")

    def ours(path):
        got = {}
        with open(path, encoding="utf-8") as f:
            features = json.load(f)["features"]
        for feature in features:
            p = feature["properties"]
            lines, n = got.setdefault(p["trace_id"], ([], 0))
            if p["matched"]:
                got[p["trace_id"]] = (lines + [LineString(flat(feature["geometry"]["coordinates"]))], n + 1)
        return got

    def osrm(path, radius):
        got = {}
        failed = 0
        with open(path, encoding="utf-8") as f:
            features = json.load(f)["features"]
        for feature in features:
            c = feature["geometry"]["coordinates"]
            body = ";".join(f"{x:.6f},{y:.6f}" for x, y in c)
            query = (f"{url}/match/v1/driving/{body}?geometries=geojson&overview=full&tidy=false&radiuses="
                     + ";".join([str(radius)] * len(c)))
            try:
                with urllib.request.urlopen(query, timeout=120) as h:
                    answer = json.load(h)
            except Exception:
                failed += 1
                continue
            if answer.get("code") != "Ok":
                failed += 1
                continue
            lines = [LineString(flat(m["geometry"]["coordinates"])) for m in answer["matchings"]
                     if len(m["geometry"]["coordinates"]) > 1]
            got[feature["properties"]["id"]] = (lines, len(lines))
        return got, failed

    for kind, radius in RUNS:
        score("ours " + kind, ours(f"{folder}/{kind}.out.geojson"))
        if url:
            traces = "noise15" if kind == "noise15b" else kind
            got, failed = osrm(f"{folder}/{traces}.geojson", radius)
            score(f"OSRM {kind} (failed {failed})", got)


if __name__ == "__main__":
    main()
