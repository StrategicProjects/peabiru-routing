"""`peabiru distance`, `peabiru allocate` and `--travel-times` against the
Python package: the same inputs must give the same tables, value by value.

Not run by `cargo test` (it needs the Python package built). Run it with
the package installed and the binary built:

    python crates/peabiru-cli/tests/python_parity.py target/release/peabiru

It ends with status 1 when a table differs.
"""

from __future__ import annotations

import io
import math
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
import pandas as pd

import peabiru

BIN = sys.argv[1] if len(sys.argv) > 1 else "peabiru"
checked = 0
failed = []


def cli(*args: object) -> pd.DataFrame:
    """The table a command writes, every field as text."""
    r = subprocess.run([BIN, *map(str, args), "-q"], capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"peabiru {' '.join(map(str, args))}: {r.stderr}")
    return pd.read_csv(io.StringIO(r.stdout), dtype=str, keep_default_na=False)


def same(name: str, got: pd.DataFrame, want: pd.DataFrame) -> None:
    """`got` (text, from the command line) is `want` (from Python): the
    same columns in the same order, the same rows, the same values."""
    global checked
    checked += 1
    problems = []
    if list(got.columns) != list(want.columns):
        problems.append(f"columns {list(got.columns)} != {list(want.columns)}")
    elif len(got) != len(want):
        problems.append(f"{len(got)} rows != {len(want)}")
    else:
        for c in want.columns:
            for k, (a, b) in enumerate(zip(got[c].tolist(), want[c].tolist())):
                if b is None or b is pd.NA or (isinstance(b, float) and math.isnan(b)):
                    ok = a == ""
                elif isinstance(b, (bool, np.bool_)):
                    ok = a == ("true" if b else "false")
                elif isinstance(b, (int, np.integer)):
                    ok = a != "" and int(a) == int(b)
                elif isinstance(b, (float, np.floating)):
                    ok = a != "" and float(a) == float(b)
                else:
                    ok = a == str(b)
                if not ok:
                    problems.append(f"{c}[{k}]: {a!r} != {b!r}")
                    break
    if problems:
        failed.append(name)
        print(f"DIFFERENT  {name}: {'; '.join(problems)}")
    else:
        print(f"identical  {name} ({len(want)} rows)")


def main() -> int:
    tmp = Path(tempfile.mkdtemp(prefix="peabiru-cli-parity-"))
    data = peabiru.sample_data_path()
    points = peabiru.sample_points()
    schools = points[points["schools"] > 0].reset_index(drop=True)
    others = points[points["schools"] == 0].reset_index(drop=True)
    # capacities that differ by site, and tables with nothing but ids
    schools = schools.assign(places=[2000.0 + 500 * k for k in range(len(schools))])
    others = others.assign(places=[1500.0 + 250 * k for k in range(len(others))])
    files = {}
    for name, df in [("points", points), ("schools", schools), ("others", others)]:
        files[name] = tmp / f"{name}.csv"
        df.to_csv(files[name], index=False)
        files[name + "_ids"] = tmp / f"{name}-ids.csv"
        df.drop(columns=["lon", "lat"]).to_csv(files[name + "_ids"], index=False)

    # --- distance ---------------------------------------------------------
    for label, o, d, m in [
        ("all, 800 m", "points", "points", 800),
        ("schools to the others, 1500.5 m", "schools", "others", 1500.5),
        ("none", "schools", "others", 0),
    ]:
        want = peabiru.distance_matrix(
            pd.read_csv(files[o]), pd.read_csv(files[d]), max_distance=m
        )
        got = cli("distance", "--origins", files[o], "--destinations", files[d],
                  "--max-distance", m)
        same(f"distance: {label}", got, want)
    near = peabiru.distance_matrix(points, points, max_distance=800)
    near_file = tmp / "near.csv"
    near.to_csv(near_file, index=False)

    # --- locate -----------------------------------------------------------
    network = peabiru.build_network(data)
    ttm = peabiru.travel_time_matrix(network, points, points, mode="WALK", max_trip_duration=60)
    ttm_file = tmp / "ttm.csv"
    ttm.to_csv(ttm_file, index=False)

    def locate(label, table_file, table, cut_points, flags, **kw):
        """One call with a table of travel times: every table it writes."""
        d = pd.read_csv(files["points" + cut_points])
        c = pd.read_csv(files["others" + cut_points])
        e = pd.read_csv(files["schools" + cut_points])
        want = peabiru.locate_facilities(
            None, d, c, existing=e, demand_colname="population", travel_times=table, **kw
        )
        base = ["locate", "--travel-times", table_file, "--demand", files["points" + cut_points],
                "--demand-column", "population", "--candidates", files["others" + cut_points],
                "--existing", files["schools" + cut_points], *flags]
        tables = {"sites": want.sites, "candidates": want.candidates, "demand": want.demand}
        if want.flows is not None:
            tables["flows"] = want.flows
        for name, frame in tables.items():
            same(f"locate, {label}: {name}", cli(*base, "--table", name), frame)

    locate("max_cover", ttm_file, ttm, "", ["--n-facilities", 2, "--cutoff", 12],
           model="max_cover", n_facilities=2, cutoff=12)
    locate("max_cover, ids only, no swap", ttm_file, ttm, "_ids",
           ["--n-facilities", 3, "--cutoff", 10, "--no-swap", "--min-gain", 100],
           model="max_cover", n_facilities=3, cutoff=10, swap=False, min_gain=100)
    locate("set_cover 90%", ttm_file, ttm, "", ["--model", "set_cover", "--cutoff", 10,
                                                "--coverage", 0.9],
           model="set_cover", cutoff=10, coverage=0.9)
    locate("p_median", ttm_file, ttm, "", ["--model", "p_median", "--n-facilities", 2],
           model="p_median", n_facilities=2)
    locate("p_center", ttm_file, ttm, "_ids",
           ["--model", "p_center", "--n-facilities", 2, "--unreachable-time", 90],
           model="p_center", n_facilities=2, unreachable_time=90)
    locate("capacity 3000", ttm_file, ttm, "",
           ["--n-facilities", 4, "--cutoff", 12, "--capacity", 3000],
           model="max_cover", n_facilities=4, cutoff=12, capacity=3000)
    locate("capacity by site", ttm_file, ttm, "_ids",
           ["--n-facilities", 5, "--cutoff", 12, "--capacity", "places"],
           model="max_cover", n_facilities=5, cutoff=12, capacity="places")
    locate("distances", near_file, near, "", ["--n-facilities", 2, "--cutoff", 800],
           model="max_cover", n_facilities=2, cutoff=800)

    # the command routing by itself against Python with the table, and
    # against Python routing by itself. The table has the trip limit of
    # the routed call: a matrix with a longer limit, cut at 12 minutes
    # afterwards, keeps trips of 12 minutes and some seconds that the
    # limit of 12 leaves out
    ttm12 = peabiru.travel_time_matrix(
        network, points, points, mode="WALK", max_trip_duration=12
    )
    for label, flags, kw in [
        ("max_cover", ["--n-facilities", 2, "--cutoff", 12],
         dict(model="max_cover", n_facilities=2, cutoff=12)),
        ("p_median", ["--model", "p_median", "--n-facilities", 2, "--max-trip-duration", 60],
         dict(model="p_median", n_facilities=2, max_trip_duration=60)),
    ]:
        routed = peabiru.locate_facilities(
            network, points, others, existing=schools, demand_colname="population",
            mode="WALK", **kw
        )
        kw.pop("max_trip_duration", None)
        tabled = peabiru.locate_facilities(
            None, points, others, existing=schools, demand_colname="population",
            travel_times=ttm12 if "cutoff" in kw else ttm, **kw
        )
        for name in ("sites", "candidates", "demand"):
            got = cli("locate", data, "--demand", files["points"], "--demand-column",
                      "population", "--candidates", files["others"], "--existing",
                      files["schools"], *flags, "--table", name)
            same(f"locate routing, {label}: {name} (Python routing)", got, getattr(routed, name))
            same(f"locate routing, {label}: {name} (Python with the table)", got,
                 getattr(tabled, name))

    # --- catchment --------------------------------------------------------
    for label, cut_points, flags, kw in [
        ("step 20", "", ["--cutoff", 20], dict(cutoff=20)),
        ("logistic, ids only", "_ids",
         ["--cutoff", 15, "--decay-function", "logistic", "--decay-value", 4],
         dict(cutoff=15, decay_function="logistic", decay_value=4)),
    ]:
        d = pd.read_csv(files["points" + cut_points])
        s = pd.read_csv(files["schools" + cut_points])
        want = peabiru.floating_catchment(
            None, d, s, demand_colname="population", supply_colname="schools",
            travel_times=ttm, **kw
        )
        for name in ("demand", "supply"):
            got = cli("catchment", "--travel-times", ttm_file, "--demand",
                      files["points" + cut_points], "--demand-column", "population",
                      "--supply", files["schools" + cut_points], "--supply-column", "schools",
                      *flags, "--table", name)
            same(f"catchment, {label}: {name}", got, getattr(want, name))

    # --- allocate ---------------------------------------------------------
    # three groups of demand points, each with its curve of maximal covering
    parts = {"a": points.iloc[:9], "b": points.iloc[9:18], "c": points.iloc[18:]}
    curves, rows = [], []
    for g, part in parts.items():
        found = peabiru.locate_facilities(
            None, part, points, model="max_cover", n_facilities=len(points), cutoff=6,
            demand_colname="population", travel_times=ttm, swap=False,
        )
        curves.append(found.sites[["order", "marginal"]].assign(group=g))
        rows.append({"group": g, "total": float(part["population"].sum()), "covered": 0.0})
    curves = pd.concat(curves, ignore_index=True)[["group", "order", "marginal"]]
    groups = pd.DataFrame(rows).assign(
        covered=[0.0, 2500.0, 0.0], urgency=[1.0, 2.5, 1.0], tier=[1, 1, 0],
        open=[True, False, True],
    )
    shuffled = curves.sample(frac=1, random_state=7).reset_index(drop=True)
    plain = curves.drop(columns="order")
    for name, df in [("curves", curves), ("shuffled", shuffled), ("plain", plain),
                     ("groups", groups)]:
        files[name] = tmp / f"{name}.csv"
        df.to_csv(files[name], index=False)
    frames = {"curves": curves, "shuffled": shuffled, "plain": plain}
    cases = [
        ("utilitarian, no groups", "plain", False, 7, {}),
        ("utilitarian", "curves", True, 7, {}),
        ("maximin", "shuffled", True, 9, dict(criterion="maximin")),
        ("weights", "curves", True, 6, dict(weights="urgency")),
        ("maximin with weights", "plain", True, 8, dict(criterion="maximin", weights="urgency")),
        ("tiers", "shuffled", True, 5, dict(tiers="tier")),
        ("eligible", "curves", True, 40, dict(eligible="open")),
        ("all three, maximin", "curves", True, 10,
         dict(criterion="maximin", weights="urgency", tiers="tier", eligible="open")),
    ]
    for label, which, with_groups, budget, kw in cases:
        want = peabiru.allocate_budget(
            frames[which], budget, groups if with_groups else None, **kw
        )
        args = ["allocate", "--curves", files[which], "--budget", budget]
        if with_groups:
            args += ["--groups", files["groups"]]
        for option, value in kw.items():
            args += [f"--{option}", value]
        same(f"allocate, {label}: steps", cli(*args), want.steps)
        same(f"allocate, {label}: groups", cli(*args, "--table", "groups"), want.groups)

    print(f"{checked} tables compared, {len(failed)} different")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
