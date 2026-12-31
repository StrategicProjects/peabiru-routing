"""Driving directions against the steps OSRM gives for the same streets.

For each sampled trip of a `peabiru directions` table (CSV, with the lines),
the joined line of its rows is map-matched by an OSRM server, with the first
and last points as the only waypoints, so that OSRM describes the same way.
Its steps are then paired with our rows by place (within TOL metres, in
order), and the types, modifiers and roundabout exits of the pairs counted.

    python3 bench/osrm/directions_vs_osrm.py directions.csv http://127.0.0.1:5011 [TRIPS [SEED]]

The server needs `--max-matching-size 20000` (see the README). Examples of
every kind of difference go to `directions.csv.osrm-examples.json`.
"""

import csv
import json
import math
import random
import sys
import urllib.request
from collections import Counter, defaultdict

csv.field_size_limit(10**9)
TOL = 25.0
# points of a line sent to the server at most
LONGEST = 700


def wkt(s):
    return [tuple(map(float, p.split())) for p in s[12:-1].split(",")]


def metres(a, b):
    return math.hypot((a[0] - b[0]) * math.cos(math.radians(a[1])), a[1] - b[1]) * 111320


def told(kind, modifier, before, after, name, ref, distance, exit_):
    return f"{kind}/{modifier} bb{before} ba{after} {name}|{ref} {distance}m ex{exit_}"


def ours_told(r):
    return told(r["type"], r["modifier"], r["bearing_before"], r["bearing_after"], r["name"], r["ref"],
                r["distance"], r["exit"])


def osrm_told(step):
    m = step["maneuver"]
    return told(m["type"], m.get("modifier"), m["bearing_before"], m["bearing_after"], step.get("name"),
                step.get("ref"), f'{step["distance"]:.0f}', m.get("exit"))


def junction(step):
    x = step["intersections"][0]
    return dict(bearings=x["bearings"], entry=[int(e) for e in x["entry"]], io=(x.get("in"), x.get("out")))


def main():
    path, url = sys.argv[1], sys.argv[2]
    n_trips = int(sys.argv[3]) if len(sys.argv) > 3 else 400
    random.seed(int(sys.argv[4]) if len(sys.argv) > 4 else 7)

    rows = defaultdict(list)
    with open(path, newline="", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            rows[(r["from_id"], r["to_id"])].append(r)
    keys = [k for k, v in rows.items() if len(v) > 2]
    random.shuffle(keys)

    pairs, mods, only_ours, only_osrm = Counter(), Counter(), Counter(), Counter()
    examples = defaultdict(list)
    done = failed = partial = 0
    for key in keys:
        if done >= n_trips:
            break
        rs = rows[key]
        line = []
        for r in rs:
            for p in wkt(r["geometry"]):
                if not line or line[-1] != p:
                    line.append(p)
        if len(line) < 2:
            continue
        # thin long lines, keeping the ends
        if len(line) > LONGEST:
            step = len(line) / LONGEST
            line = [line[int(i * step)] for i in range(LONGEST)] + [line[-1]]
        coords = ";".join(f"{x:.7f},{y:.7f}" for x, y in line)
        query = (f"{url}/match/v1/driving/{coords}?steps=true&geometries=geojson&overview=false&tidy=false"
                 f"&gaps=ignore&waypoints=0;{len(line) - 1}&radiuses=" + ";".join(["6"] * len(line)))
        try:
            with urllib.request.urlopen(query, timeout=120) as h:
                answer = json.load(h)
        except Exception:
            failed += 1
            continue
        if answer.get("code") != "Ok" or len(answer["matchings"]) != 1:
            partial += 1
            continue
        matching = answer["matchings"][0]
        ours_m = sum(int(r["distance"]) for r in rs)
        if abs(matching["distance"] - ours_m) > max(30, 0.02 * ours_m):
            partial += 1
            continue
        done += 1
        ends = ("depart", "arrive")
        theirs = [s for leg in matching["legs"] for s in leg["steps"] if s["maneuver"]["type"] not in ends]
        ours = [r for r in rs if r["type"] not in ends]
        j = 0
        used = set()
        for r in ours:
            p = (float(r["lon"]), float(r["lat"]))
            best = None
            for i in range(j, len(theirs)):
                if i in used:
                    continue
                d = metres(p, tuple(theirs[i]["maneuver"]["location"]))
                if d <= TOL and (best is None or d < best[0]):
                    best = (d, i)
            at = (r["lat"], r["lon"])
            if best is None:
                only_ours[(r["type"], r["modifier"])] += 1
                examples[("ours", r["type"])].append(dict(ours=ours_told(r), at=at))
                continue
            i = best[1]
            used.add(i)
            j = max(j, i + 1)
            t = theirs[i]["maneuver"]
            info = dict(ours=ours_told(r), osrm=osrm_told(theirs[i]), at=at, **junction(theirs[i]))
            pairs[(r["type"], t["type"])] += 1
            if r["type"] != t["type"]:
                examples[("type", r["type"], t["type"])].append(info)
                continue
            examples[("same", r["type"])].append(info)
            same = r["modifier"] == t.get("modifier", "")
            mods[(r["type"], same)] += 1
            if not same:
                examples[("modifier", r["type"])].append(info)
            if r["type"] == "roundabout" and str(t.get("exit", "")) != r["exit"]:
                mods[("roundabout exit differs", False)] += 1
                examples[("exit", "roundabout")].append(info)
        for i, s in enumerate(theirs):
            if i not in used:
                t = s["maneuver"]
                only_osrm[(t["type"], t.get("modifier", ""))] += 1
                at = (t["location"][1], t["location"][0])
                examples[("osrm", t["type"])].append(dict(osrm=osrm_told(s), at=at, **junction(s)))

    print(f"trips compared {done}; not matched as one route or of another length {partial}; "
          f"request failed {failed}")
    total = sum(pairs.values())
    same = sum(n for (a, b), n in pairs.items() if a == b)
    print(f"rows of ours paired with an OSRM step: {total}; same type: {same} ({100 * same / max(total, 1):.1f}%)")
    print(f"ours with no OSRM step within {TOL:.0f} m: {sum(only_ours.values())}; "
          f"OSRM steps with no row of ours: {sum(only_osrm.values())}")
    print("\npaired, ours -> OSRM:")
    for (a, b), n in sorted(pairs.items(), key=lambda x: -x[1]):
        print(f"  {a:16s} -> {b:16s} {n}")
    print("\nmodifier, where the type is the same:")
    by = defaultdict(lambda: [0, 0])
    for (kind, ok), n in mods.items():
        by[kind][0 if ok else 1] += n
    for kind, (ok, no) in sorted(by.items(), key=lambda x: -sum(x[1])):
        print(f"  {kind:26s} same {ok:6d}  differs {no:6d}")
    print("\nonly ours:", sorted(((n, k) for k, n in only_ours.items()), reverse=True)[:14])
    print("only OSRM:", sorted(((n, k) for k, n in only_osrm.items()), reverse=True)[:14])
    with open(path + ".osrm-examples.json", "w", encoding="utf-8") as f:
        json.dump({" / ".join(map(str, k)): v[:4000] for k, v in examples.items()}, f, ensure_ascii=False, indent=0)


if __name__ == "__main__":
    main()
