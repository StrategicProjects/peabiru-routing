"""Traces to match, made from routes that are known: the routes themselves
and GPS-like versions of them, as GeoJSON files of lines.

    python3 bench/osrm/make_traces.py DIR [ROUTES [SEED]]

`DIR/truth.jsonl` holds the routes, as `peabiru directions --format osrm
--geometry geojson` writes them. ROUTES of more than 2 km are drawn (250 by
default) and written to `DIR/truth.json`; each kind of trace goes to
`DIR/<kind>.geojson`, with the id of its route:

- `clean`: the line of the route;
- `dense3`: a point every 5 m, 3 m of noise, correlated (0.5) from one to the next;
- `gps8`: every 12 m, 8 m of noise, correlated (0.9), as a phone in a street;
- `sparse800`: every 800 m, 3 m of noise;
- `noise15`: every 30 m, 15 m of independent noise.
"""

import json
import math
import random
import sys

K = 111320.0


def xy(p, lat0):
    return (p[0] * K * math.cos(math.radians(lat0)), p[1] * K)


def lonlat(q, lat0):
    return [round(q[0] / (K * math.cos(math.radians(lat0))), 7), round(q[1] / K, 7)]


def resample(line, step):
    """A point every `step` metres along the line, and its last one."""
    lat0 = line[0][1]
    flat = [xy(p, lat0) for p in line]
    out = [flat[0]]
    need = step
    for a, b in zip(flat, flat[1:]):
        length = math.dist(a, b)
        t = need
        while t <= length and length > 0:
            out.append((a[0] + (b[0] - a[0]) * t / length, a[1] + (b[1] - a[1]) * t / length))
            t += step
        need = t - length
    out.append(flat[-1])
    return out, lat0


def noisy(rnd, line, step, sigma, rho):
    """Points every `step` metres with errors of `sigma` metres, each
    correlated by `rho` with the one before."""
    flat, lat0 = resample(line, step)
    ex = ey = 0.0
    s = sigma * math.sqrt(1 - rho * rho)
    out = []
    for k, (x, y) in enumerate(flat):
        if k == 0:
            ex, ey = rnd.gauss(0, sigma), rnd.gauss(0, sigma)
        else:
            ex, ey = rho * ex + rnd.gauss(0, s), rho * ey + rnd.gauss(0, s)
        out.append(lonlat((x + ex, y + ey), lat0))
    return out


def main():
    folder = sys.argv[1]
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 250
    rnd = random.Random(int(sys.argv[3]) if len(sys.argv) > 3 else 1313)
    routes = []
    with open(folder + "/truth.jsonl", encoding="utf-8") as f:
        for line in f:
            d = json.loads(line)
            o = d["osrm"]
            if o["code"] == "Ok" and o["routes"][0]["distance"] > 2000:
                routes.append((d["from_id"] + "-" + d["to_id"], o["routes"][0]["geometry"]["coordinates"]))
    routes = rnd.sample(routes, n)
    kinds = {
        "clean": lambda c: c,
        "gps8": lambda c: noisy(rnd, c, 12, 8, 0.9),
        "sparse800": lambda c: noisy(rnd, c, 800, 3, 0),
        "noise15": lambda c: noisy(rnd, c, 30, 15, 0),
        "dense3": lambda c: noisy(rnd, c, 5, 3, 0.5),
    }
    for name, make in kinds.items():
        features = [
            {"type": "Feature", "properties": {"id": i}, "geometry": {"type": "LineString", "coordinates": make(c)}}
            for i, c in routes
        ]
        with open(f"{folder}/{name}.geojson", "w", encoding="utf-8") as f:
            json.dump({"type": "FeatureCollection", "features": features}, f)
    with open(folder + "/truth.json", "w", encoding="utf-8") as f:
        json.dump(dict(routes), f)
    print(len(routes), "routes,", len(kinds), "kinds of trace")


if __name__ == "__main__":
    main()
