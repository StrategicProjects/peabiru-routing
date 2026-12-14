"""Parity of the peabiru Python package with r5r 2.5.0.

The same calls through ``peabiru`` (Python) and ``r5r`` (R), compared value
for value: column names and order, row count and order, the type of every
column, and every value (calls that involve a car, and calls by bicycle
below max_lts = 4, in the relations of bench/compare/car_relation.R and
bench/compare/bicycle_relation.R). Doubles are compared exactly: r5r's results are
written with 17 significant digits, which identify a double uniquely, and
parsed back with Python's correctly rounded ``float()``; integer and string
columns are compared as values, missing values by position. Any difference
is reported and makes the script exit with status 1.

Usage (from the repository root; r5r needs a JDK 21)::

    JAVA_HOME=/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home \\
        python/.venv/bin/python bench/compare/py_parity.py [poa] [spo]

Options (environment):
  N_THREADS   threads for both packages (default 4)
  R5R_XMX     JVM heap (default 6G)
  SCENARIOS   comma-separated scenario name prefixes to run (default all)
  WORK_DIR    directory for the networks and the reference files (default a
              fresh temporary directory); it must not exist, so a failed run
              is never compared against stale files
  KEEP        set to 1 to keep the reference files
  R5R_EXTDATA r5r's sample data (default system.file("extdata", package = "r5r"))

The networks are built from r5r's sample data (``extdata/<city>``: the OSM
.pbf and, for the transit network, the GTFS zips; never the elevation
raster) copied to fresh directories, so r5r's network.dat is never reused. The points are r5r's hexgrid of each city (POA 1227, SPO 323),
all to all, except where a scenario says otherwise; R parses the CSV and
writes the points it routes with 17 significant digits, and peabiru routes
those same doubles.
"""

from __future__ import annotations

import csv
import datetime as dt
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
import warnings
from pathlib import Path
from typing import Any, Dict, List, Optional
from zoneinfo import ZoneInfo

import numpy as np
import pandas as pd

import peabiru

ROOT = Path(__file__).resolve().parents[2]
R_HELPER = Path(__file__).resolve().parent / "py_parity_r5r.R"


def r5r_extdata() -> Path:
    """r5r's sample data (``system.file("extdata", package = "r5r")``),
    or ``R5R_EXTDATA``."""
    env = os.environ.get("R5R_EXTDATA")
    if env:
        return Path(env)
    out = subprocess.run(
        ["Rscript", "-e", 'cat(system.file("extdata", package = "r5r"))'],
        capture_output=True, text=True, check=True,
    ).stdout.strip()
    if not out:
        raise SystemExit("r5r is not installed (or set R5R_EXTDATA)")
    return Path(out)
N_POINTS = {"poa": 1227, "spo": 323}
TZ = "America/Sao_Paulo"


def rows(a: int, b: int) -> Dict[str, Any]:
    """Hexgrid rows a..b (1-based, inclusive)."""
    return {"rows": [a, b]}


def when(s: str, tz: str = TZ, naive: bool = True) -> Dict[str, Any]:
    """A datetime: a POSIXct in ``tz`` for R; for Python a naive datetime
    with the same clock time, or (``naive=False``) an aware one in ``tz``."""
    return {"datetime": s, "tz": tz, "naive": naive}


def scenarios(n: int) -> List[Dict[str, Any]]:
    """The scenario list (the breadth of bench/compare/r_parity.R plus
    Python-specific inputs); ``n`` is the number of hexgrid points."""
    allp = [rows(1, n)]
    dep = when("2019-05-13 14:00:00")
    transit = ["WALK", "TRANSIT"]
    pct5 = [5, 25, 50, 75, 95]
    out: List[Dict[str, Any]] = []

    def add(name, fun, network, origins=None, destinations=None, int_ids=False, **args):
        out.append({
            "name": name, "fun": fun, "network": network,
            "origins": origins or allp, "destinations": destinations or allp,
            "int_ids": int_ids, "args": args,
        })

    ttm = "travel_time_matrix"
    add("ttm_transit", ttm, "transit", mode=transit, departure_datetime=dep,
        percentiles=pct5, seed=42)
    add("ttm_transit_tw1", ttm, "transit", mode=transit, departure_datetime=dep,
        time_window=1, percentiles=pct5, seed=42)
    add("ttm_transit_mwt15", ttm, "transit", mode=transit, departure_datetime=dep,
        max_walk_time=15, percentiles=pct5, seed=42)
    add("ttm_transit_v2", ttm, "transit", mode="TRANSIT",
        departure_datetime=when("2019-05-13 07:30:30"), time_window=5,
        percentiles=[1, 99, 50], max_trip_duration=60, max_rides=2,
        draws_per_minute=3, walk_speed=4.5, seed=7)
    for kind in ("street", "transit"):
        for m in ("WALK", "BICYCLE", "CAR"):
            add(f"ttm_{kind}_{m}", ttm, kind, mode=m, departure_datetime=dep)
    add("ttm_street_WALK_pct", ttm, "street", mode="WALK", departure_datetime=dep,
        percentiles=[75, 25], max_trip_duration=30, walk_speed=4.2)
    add("ttm_street_BICYCLE_v2", ttm, "street", mode="BICYCLE", departure_datetime=dep,
        bike_speed=15, max_lts=3, max_bike_time=20)
    add("ttm_street_BICYCLE_lts4", ttm, "street", mode="BICYCLE", departure_datetime=dep,
        bike_speed=15, max_lts=4)
    add("walk_swap", ttm, "street", destinations=[rows(1, 100)], mode="WALK",
        departure_datetime=dep)

    # edge cases: a point without coordinates and one far from the network
    odd = [rows(1, 30), {"special": "na_point"}, {"special": "far_point"}]
    odd_dest = [rows(1, 60), {"special": "na_point"}, {"special": "far_point"}]
    add("edge_ttm_WALK", ttm, "street", origins=odd, destinations=[rows(1, 60)],
        mode="WALK", departure_datetime=dep)
    add("edge_ttm_transit", ttm, "transit", origins=odd, destinations=odd_dest,
        mode=transit, departure_datetime=dep, seed=42)
    add("edge_access_transit", "accessibility", "transit", origins=odd,
        destinations=odd_dest, opportunities_colnames="jobs", mode=transit,
        departure_datetime=dep, cutoffs=[30, 60], seed=42)

    # accessibility, every setting of bench/r5r/accessibility_settings.csv
    settings = ROOT / "bench" / "r5r" / "accessibility_settings.csv"
    with open(settings, newline="") as f:
        for s in csv.DictReader(f):
            def nums(x: str) -> Optional[List[float]]:
                return None if x == "" else [float(v) for v in x.split(";")]
            pct = nums(s["percentiles"])
            cut = nums(s["cutoffs"])
            dv = nums(s["decay_value"])
            add(f"access_{s['setting']}", "accessibility", s["network"],
                opportunities_colnames=s["opportunities"].split(";"),
                mode=s["mode"].split(";"), departure_datetime=dep,
                time_window=int(s["time_window"]),
                percentiles=[int(v) for v in pct] if pct else None,
                decay_function=s["decay"],
                cutoffs=[int(v) for v in cut] if cut else None,
                decay_value=dv[0] if dv else None,
                max_walk_time="Inf" if s["max_walk_time"] == "Inf" else int(s["max_walk_time"]),
                max_trip_duration=int(s["max_trip_duration"]), seed=42)

    # expanded and arrival matrices
    o50, o200 = [rows(1, 50)], [rows(1, 200)]
    ex, ar = "expanded_travel_time_matrix", "arrival_travel_time_matrix"
    add("expanded_breakdown", ex, "transit", origins=o50, mode=transit,
        departure_datetime=dep, breakdown=True, seed=42)
    add("expanded_nobd", ex, "transit", origins=o50, mode=transit,
        departure_datetime=dep, breakdown=False, seed=42)
    add("expanded_v2", ex, "transit", origins=o50, mode=transit,
        departure_datetime=when("2019-05-13 07:30:30"), time_window=5, breakdown=True,
        max_walk_time=15, max_trip_duration=60, max_rides=2, draws_per_minute=3, seed=7)
    add("arrival", ar, "transit", origins=o200, mode=transit,
        arrival_datetime=when("2019-05-13 16:00:00", naive=False), breakdown=True, seed=42)
    add("arrival_v2", ar, "transit", origins=o200, mode=transit,
        arrival_datetime=when("2019-05-13 08:00:00"), breakdown=False,
        max_walk_time=15, max_trip_duration=60, max_rides=2, draws_per_minute=5, seed=7)
    add("arrival_midnight", ar, "transit", origins=o50, mode=transit,
        arrival_datetime=when("2019-05-14 00:30:00", naive=False), breakdown=True, seed=42)

    # transit mode subsets, bicycle and car access and egress
    add("modes_ttm_bus", ttm, "transit", mode=["WALK", "BUS"], departure_datetime=dep,
        percentiles=pct5, seed=42)
    add("modes_ttm_rail_subway", ttm, "transit", mode=["RAIL", "SUBWAY"],
        departure_datetime=dep, time_window=5, max_rides=2, seed=42)
    add("modes_access_bus", "accessibility", "transit", opportunities_colnames="jobs",
        mode="BUS", departure_datetime=dep, cutoffs=[30, 60], seed=42)
    add("modes_expanded_rail", ex, "transit", origins=o50, mode=["WALK", "RAIL"],
        departure_datetime=dep, breakdown=True, seed=42)
    add("via_ttm_bike", ttm, "transit", mode=["BICYCLE", "TRANSIT"],
        departure_datetime=dep, max_bike_time=20, max_lts=3, bike_speed=14,
        percentiles=[25, 50, 75], seed=42)
    add("via_ttm_car", ttm, "transit", mode=["CAR", "TRANSIT"], departure_datetime=dep,
        max_car_time=15, seed=42)
    add("via_access_car", "accessibility", "transit", opportunities_colnames="jobs",
        mode=["CAR", "BUS"], departure_datetime=dep, cutoffs=[30, 45], max_car_time=10,
        seed=42)
    add("via_expanded_bike", ex, "transit", origins=o50, mode=["BICYCLE", "TRANSIT"],
        departure_datetime=dep, breakdown=True, max_bike_time=15, seed=42)
    add("via_arrival_car", ar, "transit", origins=o50, mode=["CAR", "TRANSIT"],
        arrival_datetime=when("2019-05-13 16:00:00", naive=False), breakdown=True,
        max_car_time=10, seed=42)
    add("egress_ttm_bike", ttm, "transit", mode=transit, mode_egress="BICYCLE",
        departure_datetime=dep, max_bike_time=15, seed=42)
    add("egress_ttm_car", ttm, "transit", mode=["BICYCLE", "TRANSIT"], mode_egress="CAR",
        departure_datetime=dep, max_car_time=10, max_bike_time=10, seed=42)
    add("egress_expanded_car", ex, "transit", origins=o50, mode=transit,
        mode_egress="CAR", departure_datetime=dep, breakdown=True, max_car_time=10,
        time_window=5, seed=42)

    # scenarios: tables written by scenario_files() (r5r's Porto Alegre files
    # as GeoJSON, made-up ways of the network)
    files = SCENARIO_FILES
    if files:
        add("scen_car_scale", ttm, "street", mode="CAR", carspeed_scale=0.7)
        add("scen_car_osm", ttm, "street", mode="CAR", new_carspeeds={"csv": files["osm"]},
            carspeed_scale=0.9)
        add("scen_car_kmh", ttm, "street", mode="CAR", new_carspeeds={"csv": files["kmh"]})
        add("scen_bike_lts", ttm, "street", mode="BICYCLE", new_lts={"csv": files["lts"]})
        add("scen_transit_bike", ttm, "transit", mode=["BICYCLE", "TRANSIT"],
            new_lts={"csv": files["lts"]}, departure_datetime=dep, max_bike_time=20, seed=42)
        add("scen_access_car", "accessibility", "transit", opportunities_colnames="jobs",
            mode=["CAR", "TRANSIT"], carspeed_scale=0.5, departure_datetime=dep,
            cutoffs=[30, 45], max_car_time=15, seed=42)
        add("scen_expanded_bike", ex, "transit", origins=o50, mode=["BICYCLE", "TRANSIT"],
            new_lts={"csv": files["lts"]}, departure_datetime=dep, breakdown=True,
            max_bike_time=15, seed=42)
        if "poly" in files:
            add("scen_poa_poly", ttm, "street", mode="CAR",
                new_carspeeds={"geojson": files["poly"]}, carspeed_scale=1.2)
            add("scen_poa_lines", ttm, "street", mode="BICYCLE",
                new_lts={"geojson": files["lines"]}, max_lts=3)

    # Python-specific inputs: shuffled points, integer ids, a datetime in
    # another time zone, arrival on an aware datetime in UTC
    rng = random.Random(20261109)
    perm_o = rng.sample(range(1, n + 1), min(n, 150))
    perm_d = rng.sample(range(1, n + 1), n)
    add("py_shuffled_ttm_transit", ttm, "transit", origins=[{"index": perm_o}],
        destinations=[{"index": perm_d}], mode=transit,
        departure_datetime=when("2019-05-13 14:20:00", naive=False),
        time_window=7, percentiles=[10, 90], seed=3)
    add("py_shuffled_access_linear", "accessibility", "transit",
        origins=[{"index": perm_o}], destinations=[{"index": perm_d}],
        opportunities_colnames=["population", "healthcare"], mode="TRANSIT",
        departure_datetime=dep, decay_function="linear", cutoffs=[25, 50],
        decay_value=7, percentiles=[50, 20], max_trip_duration=80, seed=11)
    add("py_int_ids_CAR", ttm, "street", origins=[rows(1, 80)],
        destinations=[rows(1, n)], int_ids=True, mode="CAR",
        departure_datetime=dep, max_car_time=25)
    add("py_int_ids_walk_swap", ttm, "street", origins=[rows(1, 120)],
        destinations=[rows(1, 40)], int_ids=True, mode="WALK",
        departure_datetime=dep, walk_speed=5)
    add("py_tz_utc_ttm", ttm, "transit", origins=[rows(1, 100)], mode=transit,
        departure_datetime=when("2019-05-13 15:10:00", tz="UTC", naive=False),
        percentiles=[50], seed=5)
    add("py_tz_utc_arrival", ar, "transit", origins=[rows(1, 40)], mode=transit,
        arrival_datetime=when("2019-05-13 19:00:00", tz="UTC", naive=False),
        max_trip_duration=45, breakdown=True, seed=9)
    add("py_access_BICYCLE_logistic", "accessibility", "street",
        origins=[{"index": perm_o}], opportunities_colnames="schools", mode="BICYCLE",
        decay_function="logistic", cutoffs=[10, 20, 35], decay_value=3.5,
        bike_speed=14, max_lts=4, percentiles=[50])
    return out


def to_py(value: Any) -> Any:
    if isinstance(value, dict) and "csv" in value:
        return pd.read_csv(value["csv"])
    if isinstance(value, dict) and "geojson" in value:
        import geopandas

        return geopandas.read_file(value["geojson"])
    if isinstance(value, dict) and "datetime" in value:
        t = dt.datetime.strptime(value["datetime"], "%Y-%m-%d %H:%M:%S")
        return t if value["naive"] else t.replace(tzinfo=ZoneInfo(value["tz"]))
    if value == "Inf":
        return float("inf")
    return value


def read_exact(path: Path) -> pd.DataFrame:
    """A CSV written by the R helper, every cell as a string."""
    return pd.read_csv(path, dtype=str, keep_default_na=False, na_filter=False)


def read_points(path: Path, int_ids: bool) -> pd.DataFrame:
    raw = read_exact(path)
    df = pd.DataFrame(index=raw.index)
    for c in raw.columns:
        if c == "id":
            df[c] = (
                pd.Series([int(v) for v in raw[c]], dtype=np.int64)
                if int_ids
                else pd.Series(raw[c].tolist(), dtype=object)
            )
        else:
            df[c] = [np.nan if v == "NA" else float(v) for v in raw[c]]
    return df


# the dtype peabiru must give each column, by R type and column name
NULLABLE_INT = ("travel_time_p", "n_rides")


def expected_dtype(column: str, rtype: str) -> str:
    if rtype == "character":
        return "object"
    if rtype == "double":
        return "float64"
    if rtype == "integer":
        return "Int32" if column.startswith(NULLABLE_INT) else "int32"
    return rtype


def compare(py: pd.DataFrame, ref: pd.DataFrame, types: Dict[str, str]) -> List[str]:
    out = []
    if list(py.columns) != list(ref.columns):
        out.append(f"columns: peabiru {list(py.columns)}, r5r {list(ref.columns)}")
    if len(py) != len(ref):
        out.append(f"rows: peabiru {len(py)}, r5r {len(ref)}")
        return out
    for c in [c for c in ref.columns if c in py.columns]:
        rtype = types[c]
        want = expected_dtype(c, rtype)
        if str(py[c].dtype) != want:
            out.append(f"column {c}: dtype {py[c].dtype}, expected {want} (r5r {rtype})")
            continue
        r = ref[c].to_numpy(dtype=object)
        r_na = r == "NA"
        p_na = py[c].isna().to_numpy()
        bad = r_na != p_na
        both = ~r_na & ~p_na
        if rtype == "double":
            rv = np.array([float(v) for v in r[both]], dtype=np.float64)
            pv = py[c].to_numpy(dtype=np.float64)[both]
            # bit for bit (also tells 0.0 from -0.0)
            neq = rv.view(np.int64) != pv.view(np.int64)
        elif rtype == "integer":
            rv = np.array([int(v) for v in r[both]], dtype=np.int64)
            pv = py[c].to_numpy(dtype=np.float64, na_value=np.nan)[both].astype(np.int64)
            neq = rv != pv
        else:
            pv = py[c].to_numpy(dtype=object)[both]
            neq = np.array([a != b for a, b in zip(r[both], pv)], dtype=bool)
        bad[np.flatnonzero(both)[neq]] = True
        if bad.any():
            i = int(np.flatnonzero(bad)[0])
            out.append(
                f"column {c}: {int(bad.sum())} values differ, first at row {i} "
                f"(peabiru {py[c].iloc[i]!r}, r5r {r[i]!r})"
            )
    return out


def car_relation(py: pd.DataFrame, ref: pd.DataFrame, args: Dict[str, Any]) -> List[str]:
    """Travel times that involve a car (the difference "car-turn-at-destination",
    as bench/compare/car_relation.R checks it in R): peabiru counts the turn
    onto the destination's street segment, so each time is r5r's less one to
    plus two minutes; a pair may be in one table only within a minute of the
    limit, or (with public transport) where a car leg goes over max_car_time,
    which may also make a trip later by more; at least half of the times are
    r5r's. Accessibility is compared by its other columns only."""
    out = []
    if list(py.columns) != list(ref.columns):
        return [f"columns: peabiru {list(py.columns)}, r5r {list(ref.columns)}"]
    if "accessibility" in ref.columns:
        rest = [c for c in ref.columns if c != "accessibility"]
        a = py[rest].astype(str).reset_index(drop=True)
        b = ref[rest].astype(str).reset_index(drop=True)
        if len(a) != len(b) or not (a.values == b.values).all():
            out.append("accessibility: the rows differ")
        return out
    cols = [c for c in ref.columns if c.startswith("travel_time_p")]
    keys = ["from_id", "to_id"]
    if not cols and "total_time" in ref.columns:
        # the least time of each pair (a longer car leg can move a trip to
        # another departure minute or draw); fractions of a minute, so the
        # share of equal times is not checked
        cols = ["total_time"]
    if not cols:
        return ["no travel time columns to compare"]
    limit = int(args.get("max_trip_duration", 120))
    modes = args.get("mode", [])
    modes = [modes] if isinstance(modes, str) else list(modes)
    transit = not all(m.upper() in ("WALK", "BICYCLE", "CAR") for m in modes)
    if not transit and "max_car_time" in args:
        limit = min(limit, int(args["max_car_time"]))

    def table(x: pd.DataFrame) -> Dict[Any, Dict[str, Optional[int]]]:
        t: Dict[Any, Dict[str, Optional[int]]] = {}
        for row in x[keys + cols].astype(str).itertuples(index=False):
            k = tuple(row[: len(keys)])
            v = {c: (None if row[len(keys) + i] in ("NA", "<NA>", "nan") else
                     float(row[len(keys) + i])) for i, c in enumerate(cols)}
            old = t.get(k)
            t[k] = v if old is None else {c: min(filter(lambda z: z is not None, (old[c], v[c])),
                                                 default=None) for c in cols}
        return t

    a, b = table(py), table(ref)
    for c in cols:
        d = []
        beyond: List[str] = []
        for k in a.keys() | b.keys():
            x = a.get(k, {}).get(c)
            y = b.get(k, {}).get(c)
            if x is None and y is None:
                continue
            if x is None or y is None:
                t = y if x is None else x
                if t < limit - 1 and (y is None or not transit):
                    out.append(f"{c}: {k} in one table only ({x} against r5r's {y})")
                continue
            d.append(x - y)
            if x - y < -1 or (x - y > 2 and not transit):
                beyond.append(f"{c}: {k} peabiru {x} against r5r's {y}")
        # expanded and arrival matrices hold the trip of each departure
        # minute, not the least time: up to 2% of the pairs may be beyond
        # with public transport, a car leg a second faster (the direction
        # driven faster than the forward one) can come under max_car_time
        if beyond and not ((c == "total_time" or transit) and len(beyond) <= 0.02 * len(d)):
            out.extend(beyond)
        elif beyond:
            print(f"    car relation {c}: {len(beyond)} beyond -1..+2, tolerated", flush=True)
        if d and c != "total_time" and sum(v == 0 for v in d) < len(d) / 2:
            out.append(f"{c}: only {sum(v == 0 for v in d)} of {len(d)} times are r5r's")
        if d:
            print(f"    car relation {c}: " + ", ".join(
                f"{v:+g}: {d.count(v)}" for v in sorted(set(d))[:12]), flush=True)
    return out[:20]


def bicycle_changes(args: Dict[str, Any]) -> bool:
    """Whether the bicycle is the mode of the direct trip or of the access
    (not the egress) below max_lts = 4: the times then follow
    bicycle_relation() instead of being identical."""
    modes = args.get("mode", [])
    modes = [modes] if isinstance(modes, str) else list(modes)
    return "BICYCLE" in [m.upper() for m in modes] and int(args.get("max_lts", 2)) != 4


def bicycle_ends(net: Any, points: pd.DataFrame, args: Dict[str, Any]) -> pd.DataFrame:
    """The bicycle ends of the points on peabiru's network (the internal
    binding bench/compare/bicycle_relation.R also uses), by id: pair,
    forward, backward, origin_extra_s, destination_extra_s."""
    from peabiru import _peabiru
    from peabiru._scenario import scenario_spec

    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        scen = scenario_spec(None, 1.0, args.get("new_lts"), net)
    lat = np.ascontiguousarray(points["lat"], dtype=np.float64).tobytes()
    lon = np.ascontiguousarray(points["lon"], dtype=np.float64).tobytes()
    r = _peabiru.bicycle_ends(net._core, lat, lon, float(args.get("walk_speed", 3.6)),
                              float(args.get("bike_speed", 12.0)), int(args.get("max_lts", 2)),
                              scen)
    out = pd.DataFrame(r)
    # (a point that links to no street has no ends, and no times either)
    for c in ("origin_extra_s", "destination_extra_s"):
        out[c] = out[c].fillna(0).astype(int)
    out["pair"] = out["pair"].fillna(-1).astype(int)
    out.index = [str(i) for i in points["id"]]
    return out[~out.index.duplicated()]


def bicycle_relation(py: pd.DataFrame, ref: pd.DataFrame, ends: pd.DataFrame,
                     args: Dict[str, Any]) -> List[str]:
    """Travel times by bicycle (the difference "bicycle-end-parts", as
    bench/compare/bicycle_relation.R checks it in R; see there): where
    neither point has a walked end part a time is r5r's; otherwise r5r's or
    later by at most ceil((origin_extra_s + destination_extra_s) / 60)
    minutes (a second more, and a minute earlier, between two points on the
    same segment whose direction along it is walked); with public transport
    r5r's or later; a pair in r5r's table only within its bound of the
    limit (any with public transport), none in peabiru's only. Accessibility
    is r5r's or lower; expanded matrices: the least total_time of each pair
    r5r's or later; arrival matrices: the latest departure of each pair
    r5r's or earlier."""
    out: List[str] = []
    if list(py.columns) != list(ref.columns):
        return [f"columns: peabiru {list(py.columns)}, r5r {list(ref.columns)}"]
    modes = args.get("mode", [])
    modes = [modes] if isinstance(modes, str) else list(modes)
    transit = not all(m.upper() in ("WALK", "BICYCLE", "CAR") for m in modes)
    if "accessibility" in ref.columns:
        rest = [c for c in ref.columns if c != "accessibility"]
        a = py[rest].astype(str).reset_index(drop=True)
        b = ref[rest].astype(str).reset_index(drop=True)
        if len(a) != len(b) or not (a.values == b.values).all():
            return ["accessibility: the rows differ"]
        x = py["accessibility"].to_numpy(dtype=np.float64)
        y = np.array([float(v) for v in ref["accessibility"]])
        over = x > y + 1e-12 * np.maximum(1, np.abs(y))
        if over.any():
            out.append(f"accessibility: {int(over.sum())} rows above r5r's")
        print(f"    bicycle relation accessibility: {int((x == y).sum())} equal, "
              f"{int((x < y).sum())} lower of {len(x)}", flush=True)
        return out
    keys = ["from_id", "to_id"]

    def num(v: Any) -> Optional[float]:
        return None if str(v) in ("NA", "<NA>", "nan", "None") else float(v)

    if "total_time" in ref.columns:
        arrival = "arrival_datetime" in args
        col = "departure_time" if arrival else "total_time"

        def least(x: pd.DataFrame) -> Dict[Any, Any]:
            t: Dict[Any, Any] = {}
            for f, d, v, tt in x[keys + [col, "total_time"]].astype(str).itertuples(index=False):
                if num(tt) is None:
                    continue
                val = v if arrival else float(v)
                old = t.get((f, d))
                t[(f, d)] = val if old is None else (max(old, val) if arrival else min(old, val))
            return t

        a, b = least(py), least(ref)
        only = a.keys() - b.keys()
        if only:
            out.append(f"{col}: {len(only)} pairs only in peabiru")
        both = a.keys() & b.keys()

        def sec(t: str) -> int:
            h, m, x = (int(v) for v in t.split(":"))
            return 3600 * h + 60 * m + x

        def same(k: Any) -> bool:
            fo, de = ends.loc[k[0]], ends.loc[k[1]]
            w = "W" in (fo["forward"], fo["backward"], de["forward"], de["backward"])
            return w and fo["pair"] >= 0 and fo["pair"] == de["pair"]

        # (see bicycle_relation.R: two tenths of rounding in expanded matrices,
        # and a minute for a same-segment pair walked along)
        bad = [k for k in both if (sec(a[k]) - sec(b[k]) > (60 if same(k) else 0) if arrival
                                   else a[k] < b[k] - (1 if same(k) else 0.2) - 1e-9)]
        if bad:
            out.append(f"{col}: {len(bad)} pairs beyond r5r's ({'later' if arrival else 'earlier'})")
        print(f"    bicycle relation {col}: {sum(a[k] == b[k] for k in both)} equal, "
              f"{sum(a[k] != b[k] for k in both)} changed, {len(b.keys() - a.keys())} only in r5r",
              flush=True)
        return out
    cols = [c for c in ref.columns if c.startswith("travel_time_p")]
    if not cols:
        return ["no travel time columns to compare"]
    limit = int(args.get("max_trip_duration", 120))
    if not transit and "max_bike_time" in args:
        limit = min(limit, int(args["max_bike_time"]))
    pt = py[keys + cols].astype(str)
    rt = ref[keys + cols].astype(str)
    a = {(r[0], r[1]): r[2:] for r in pt.itertuples(index=False)}
    b = {(r[0], r[1]): r[2:] for r in rt.itertuples(index=False)}

    def walked(e: Any) -> bool:
        return e["forward"] == "W" or e["backward"] == "W"

    for i, c in enumerate(cols):
        hist: Dict[int, int] = {}
        n_both = n_equal = 0
        for k in a.keys() | b.keys():
            x = num(a[k][i]) if k in a else None
            y = num(b[k][i]) if k in b else None
            if x is None and y is None:
                continue
            fo, de = ends.loc[k[0]], ends.loc[k[1]]
            ridden = not walked(fo) and not walked(de)
            same = (not ridden) and fo["pair"] >= 0 and fo["pair"] == de["pair"]
            extra = int(fo["origin_extra_s"]) + int(de["destination_extra_s"]) + int(same)
            bound = -(-extra // 60)
            low = -1 if same else 0
            if x is None:
                if not transit and y + bound < limit:
                    out.append(f"{c}: {k} only in r5r ({y}), away from the limit")
                continue
            if y is None:
                if not (same and x >= limit - 1):
                    out.append(f"{c}: {k} only in peabiru ({x})")
                continue
            dd = int(x - y)
            n_both += 1
            n_equal += dd == 0
            hist[dd] = hist.get(dd, 0) + 1
            high = float("inf") if transit else bound
            if (ridden and not same and dd != 0) or dd < low or dd > high:
                out.append(f"{c}: {k} peabiru {x} against r5r's {y} (bound {low}..+{bound})")
        if n_both and n_equal < 0.25 * n_both:
            out.append(f"{c}: only {n_equal} of {n_both} times are r5r's")
        print(f"    bicycle relation {c}: " + ", ".join(
            f"{v:+d}: {hist[v]}" for v in sorted(hist)[:12]), flush=True)
    return out[:20]


# per city, the scenario tables (see scenario_files())
SCENARIO_FILES: Dict[str, str] = {}

SCENARIO_R = r"""
a <- commandArgs(TRUE)
suppressPackageStartupMessages(library(sf))
set.seed(11)
ways <- unique(suppressWarnings(peabiru::street_network_to_sf(
  peabiru::build_network(a[1], n_threads = 2)))$edges$osm_id)
write.csv(data.frame(osm_id = sample(ways, 1000, replace = TRUE),
                     max_speed = sample(c(0, 0.25, 0.6, 1.5), 1000, replace = TRUE),
                     speed_type = "scale"), file.path(a[2], "osm.csv"), row.names = FALSE)
write.csv(data.frame(osm_id = sample(ways, 500), max_speed = round(runif(500, 0, 90), 1),
                     speed_type = "km/h"), file.path(a[2], "kmh.csv"), row.names = FALSE)
write.csv(data.frame(osm_id = sample(ways, 1000), lts = sample(1:4, 1000, replace = TRUE)),
          file.path(a[2], "lts.csv"), row.names = FALSE)
if (a[3] == "poa") {
  src <- system.file("extdata/poa", package = "r5r")
  st_write(readRDS(file.path(src, "poa_poly_congestion.rds")),
           file.path(a[2], "poly.geojson"), quiet = TRUE)
  st_write(readRDS(file.path(src, "poa_ls_lts.rds")),
           file.path(a[2], "lines.geojson"), quiet = TRUE)
}
"""


def scenario_files(street_dir: str, out: Path, city: str) -> Dict[str, str]:
    """The tables of the scenarios, written by R (with the peabiru R
    package, which lists the network's ways) into ``out``."""
    out.mkdir()
    script = out / "make.R"
    script.write_text(SCENARIO_R)
    r = subprocess.run(["Rscript", str(script), street_dir, str(out), city])
    if r.returncode != 0:
        raise SystemExit("could not write the scenario tables")
    names = ["osm", "kmh", "lts"] + (["poly", "lines"] if city == "poa" else [])
    ext = {"poly": "geojson", "lines": "geojson"}
    return {n: str(out / f"{n}.{ext.get(n, 'csv')}") for n in names}


def main() -> int:
    cities = sys.argv[1:] or ["poa", "spo"]
    assert all(c in N_POINTS for c in cities), cities
    n_threads = int(os.environ.get("N_THREADS", "4"))
    only = [s for s in os.environ.get("SCENARIOS", "").split(",") if s]
    if os.environ.get("WORK_DIR"):
        work = Path(os.environ["WORK_DIR"])
        work.mkdir(parents=True, exist_ok=False)
    else:
        work = Path(tempfile.mkdtemp(prefix="peabiru-py-parity-"))
    refs = work / "refs"
    extdata = r5r_extdata()

    spec: Dict[str, Any] = {"n_threads": n_threads, "cities": {}, "scenarios": []}
    per_city: Dict[str, List[Dict[str, Any]]] = {}
    for city in cities:
        src = extdata / city
        dirs = {}
        for kind in ("street", "transit"):
            d = work / f"{city}-{kind}"
            d.mkdir()
            shutil.copy(src / f"{city}_osm.pbf", d)
            if kind == "transit":
                for z in sorted(src.glob("*.zip")):
                    shutil.copy(z, d)
            dirs[kind] = str(d)
        spec["cities"][city] = {
            "hexgrid": str(src / f"{city}_hexgrid.csv"), **dirs,
        }
        SCENARIO_FILES.clear()
        SCENARIO_FILES.update(scenario_files(dirs["street"], work / f"{city}-scenarios", city))
        per_city[city] = [
            s for s in scenarios(N_POINTS[city])
            if not only or any(s["name"].startswith(p) for p in only)
        ]
    # the scenario list is the same for every city up to the number of
    # points; the helper takes one list, so run it once per city
    failures: List[str] = []
    summary = []
    for city in cities:
        city_spec = {**spec, "cities": {city: spec["cities"][city]},
                     "scenarios": per_city[city]}
        spec_path = work / f"scenarios_{city}.json"
        spec_path.write_text(json.dumps(city_spec, indent=1))
        print(f"== {city}: r5r references ({len(per_city[city])} scenarios) ==", flush=True)
        t0 = time.perf_counter()
        r = subprocess.run(["Rscript", str(R_HELPER), str(spec_path), str(refs)])
        if r.returncode != 0:
            print(f"the R helper failed (status {r.returncode})", file=sys.stderr)
            return 2
        print(f"r5r: {time.perf_counter() - t0:.1f} s", flush=True)

        nets = {
            kind: peabiru.build_network(spec["cities"][city][kind], n_threads=n_threads)
            for kind in ("street", "transit")
        }
        for s in per_city[city]:
            label = f"{city}/{s['name']}"
            stem = refs / f"{city}__{s['name']}__"
            err = Path(str(stem) + "error.txt")
            if err.exists():
                failures.append(f"{label}: r5r failed: {err.read_text().strip()}")
                print(f"{label:40s} r5r error", flush=True)
                continue
            o = read_points(Path(str(stem) + "origins.csv"), s["int_ids"])
            d = read_points(Path(str(stem) + "destinations.csv"), s["int_ids"])
            args = {k: to_py(v) for k, v in s["args"].items()}
            fun = getattr(peabiru, s["fun"])
            with warnings.catch_warnings():
                warnings.simplefilter("ignore")
                t0 = time.perf_counter()
                py = fun(nets[s["network"]], o, d, n_threads=n_threads, **args)
                secs = time.perf_counter() - t0
            ref = read_exact(Path(str(stem) + "r5r.csv"))
            with open(str(stem) + "types.csv", newline="") as f:
                types = {row["column"]: row["type"] for row in csv.DictReader(f)}
            modes = args.get("mode", [])
            modes = [modes] if isinstance(modes, str) else list(modes)
            car = "CAR" in [m.upper() for m in modes + [args.get("mode_egress") or ""]]
            if car:
                why = car_relation(py, ref, args)
            elif bicycle_changes(args):
                pts = pd.concat([o[["id", "lon", "lat"]], d[["id", "lon", "lat"]]])
                why = bicycle_relation(py, ref, bicycle_ends(nets[s["network"]], pts, args), args)
            else:
                why = compare(py, ref, types)
            same = not why
            print(f"{label:40s} rows {len(ref):9d}  peabiru {secs:7.2f} s  identical {same}",
                  flush=True)
            for w in why:
                print(f"    {w}", flush=True)
            if why:
                failures.append(f"{label}: " + "; ".join(why))
            summary.append((city, s["name"], len(ref), same))
            if os.environ.get("KEEP") != "1":
                for suffix in ("r5r.csv",):
                    Path(str(stem) + suffix).unlink()
    n_same = sum(1 for x in summary if x[3])
    print(f"\n{n_same} of {len(summary)} comparisons identical "
          f"({len(failures)} failures)")
    for f in failures:
        print(f"  {f}")
    if failures or os.environ.get("KEEP") == "1":
        print(f"files kept in {work}")
    else:
        shutil.rmtree(work)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
