"""transit_supply() and transit_vehicles(): shapes, arguments, and the
tables made again from those of transit_patterns() and from the calendars
of the feeds, read here with pandas."""

import datetime
import io
import os
import zipfile
from fractions import Fraction
from pathlib import Path

import numpy as np
import pandas as pd
import pytest

import peabiru

DATE = "2019-05-13"
BANDS = [("00:00", "07:00"), ("07:00", "09:30:00"), ("09:30", "16:00"), ("16:00", "40:00")]


@pytest.fixture(scope="module")
def poa():
    path = os.environ.get("PEABIRU_POA")
    if not path or not Path(path).is_dir():
        pytest.skip("PEABIRU_POA does not name a directory with the Porto Alegre sample")
    return path, peabiru.build_network(path, n_threads=2)


# --- the supply made again -------------------------------------------------


def _table(z, name, **kw):
    if name not in z.namelist():
        return None
    return pd.read_csv(io.BytesIO(z.read(name)), dtype=str, keep_default_na=False, **kw)


def active_services(folder, date):
    """(feed id, service_id) of the services that run on the date, from
    calendar.txt and calendar_dates.txt of each feed."""
    day = date.replace("-", "")
    weekday = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday",
               "sunday"][datetime.date.fromisoformat(date).weekday()]
    out = set()
    for path in sorted(Path(folder).glob("*.zip")):
        with zipfile.ZipFile(path) as z:
            info = _table(z, "feed_info.txt")
            feed = path.name[:-4]
            if info is not None and "feed_id" in info and len(info) and info["feed_id"][0]:
                feed = info["feed_id"][0]
            runs = {}
            cal = _table(z, "calendar.txt")
            if cal is not None:
                for r in cal.itertuples():
                    runs[r.service_id] = (
                        r.start_date <= day <= r.end_date and getattr(r, weekday) == "1"
                    )
            dates = _table(z, "calendar_dates.txt")
            if dates is not None:
                for r in dates[dates["date"] == day].itertuples():
                    runs[r.service_id] = r.exception_type == "1"
            out |= {(feed, s) for s, on in runs.items() if on}
    return out


def quantile(values, num, den):
    """The quantile num/den of the values without interpolation, the mean
    of the two neighbours when it falls between them, in whole numbers."""
    v = sorted(values)
    n = len(v)
    if (n * num) % den == 0:
        j = n * num // den
        return (v[max(j - 1, 0)] + v[min(j, n - 1)]) / 2
    return float(v[n * num // den])


def departures_of_the_day(network, folder, date):
    """One row per departure of the date: pattern, feed and route,
    direction, departure and running time."""
    t = peabiru.transit_patterns(network)
    stops = t["pattern_stops"]
    first = stops[stops["stop_sequence"] == 1].set_index("pattern")
    feed = first["stop_id"].str.split(":", n=1).str[0]
    length = stops.groupby("pattern")["shape_dist"].last()
    trips = t["trips"].copy()
    trips["feed"] = trips["pattern"].map(feed)
    active = active_services(folder, date)
    trips = trips[[k in active for k in zip(trips["feed"], trips["service_id"])]]
    freq = t["frequencies"].groupby(["pattern", "trip_id"])
    rows = []
    for r in trips.itertuples():
        running = r.last_arrival - r.first_departure
        if r.frequency:
            f = freq.get_group((r.pattern, r.trip_id))
            starts = [s for a, b, h in zip(f["start"], f["end"], f["headway"])
                      for s in range(a, b, h)]
        else:
            starts = [0]
        for s in starts:
            rows.append((r.pattern, r.direction_id, s + r.first_departure, running))
    d = pd.DataFrame(rows, columns=["pattern", "direction_id", "departure", "running"])
    d["feed"] = d["pattern"].map(feed)
    d["route_id"] = d["pattern"].map(t["patterns"].set_index("pattern")["route_id"])
    d["length"] = d["pattern"].map(length)
    return d


def supply_again(d, bands, by, layover):
    """The table of transit_supply() from the departures, with a pandas
    group-by; the keys of the groups first."""
    seconds = [tuple(peabiru._supply._time(x, "band") for x in b) for b in bands]
    d = d.copy()
    d["band"] = 0
    for i, (a, b) in enumerate(seconds):
        d.loc[(d["departure"] >= a) & (d["departure"] < b), "band"] = i + 1
    d = d[d["band"] > 0]
    d["direction"] = [2 if pd.isna(x) else int(x) for x in d["direction_id"]]
    keys = {"route_direction": ["feed", "route_id", "direction"], "route": ["feed", "route_id"],
            "pattern": ["pattern"]}[by] + ["band"]
    out = []
    for key, g in d.groupby(keys, sort=True):
        dep = sorted(g["departure"])
        n = len(dep)
        median = quantile(g["running"], 1, 2)
        metres = sum(float(m) * c for m, c in g.groupby("pattern")["length"].agg(["first", "size"]).itertuples(index=False))
        known = g["length"].notna().all()
        single = g["pattern"].nunique() == 1
        row = dict(zip(keys, key))
        row.update(
            trips=n, first_departure=dep[0], last_departure=dep[-1],
            headway_mean=(dep[-1] - dep[0]) / (n - 1) if n > 1 else np.nan,
            headway_max=max(np.diff(dep)) if n > 1 else pd.NA,
            running_time_median=median,
            running_time_p10=quantile(g["running"], 1, 10),
            running_time_p90=quantile(g["running"], 9, 10),
            distance=(g["length"].iloc[0] if single else metres / n) if known else np.nan,
            vehicle_hours=int(g["running"].sum()) / 3600,
            vehicle_km=metres / 1000 if known else np.nan,
        )
        row["speed_kmh"] = row["distance"] / median * 3.6 if known and median > 0 else np.nan
        out.append(row)
    out = pd.DataFrame(out)
    # the cycle: the two directions of a route in a band, or twice one
    cycle, assumed, vehicles = [], [], []
    medians = {tuple(r[k] for k in keys): r["running_time_median"] for r in out.to_dict("records")}
    for r in out.to_dict("records"):
        if by == "route":
            cycle.append(np.nan), assumed.append(pd.NA), vehicles.append(pd.NA)
            continue
        other = None
        if by == "route_direction" and r["direction"] in (0, 1):
            other = medians.get((r["feed"], r["route_id"], 1 - r["direction"], r["band"]))
        back = r["running_time_median"] if other is None else other
        c = Fraction(r["running_time_median"]) + Fraction(back) + 2 * layover
        cycle.append(float(c)), assumed.append(other is None)
        span = r["last_departure"] - r["first_departure"]
        if r["trips"] > 1 and span > 0:
            h = Fraction(span, r["trips"] - 1)
            vehicles.append(-((-c.numerator * h.denominator) // (c.denominator * h.numerator)))
        else:
            vehicles.append(pd.NA)
    out["cycle_time"], out["vehicles"], out["cycle_assumed"] = cycle, vehicles, assumed
    return out, keys


def compare_supply(network, folder, by, group, bands, layover):
    d = departures_of_the_day(network, folder, DATE)
    want, keys = supply_again(d, bands, group, layover)
    got = peabiru.transit_supply(network, DATE, time_bands=bands, by=by, layover=layover)
    assert len(got) == len(want) and len(got) > 0
    assert int(got["trips"].sum()) == int((d["departure"] < 40 * 3600).sum())
    # the rows of the function in the order of the keys made here: the
    # routes of the function are in the order of the network, which is that
    # of the first pattern of each route
    patterns = peabiru.transit_patterns(network)
    if group == "pattern":
        got = got.sort_values(["pattern", "band"], kind="stable")
    else:
        feed_of = d.drop_duplicates("pattern").set_index("pattern")["feed"]
        first = patterns["patterns"].assign(feed=lambda p: p["pattern"].map(feed_of))
        first = first.dropna(subset=["feed"]).drop_duplicates(["feed", "route_id"])
        order = {k: i for i, k in enumerate(sorted(zip(first["feed"], first["route_id"])))}
        # rows of one route are together: number the routes as they come
        route = (got["route_id"] != got["route_id"].shift()).cumsum() - 1
        in_network = [k for k in zip(first["feed"], first["route_id"])
                      if k in set(zip(want["feed"], want["route_id"]))]
        assert list(got["route_id"].groupby(route).first()) == [k[1] for k in in_network]
        got = got.assign(rank=[order[in_network[i]] for i in route])
        by_cols = ["rank"] + (["direction_id"] if group == "route_direction" else []) + ["band"]
        got = got.sort_values(by_cols, kind="stable", na_position="last")
    got = got.reset_index(drop=True)
    if group == "route_direction":
        assert list(got["direction_id"].fillna(2)) == list(want["direction"])
    assert list(got["band"]) == list(want["band"])
    for col in ["trips", "first_departure", "last_departure"]:
        assert list(got[col]) == list(want[col]), col
    for col in ["headway_max", "vehicles", "cycle_assumed"]:
        a, b = got[col], want[col]
        assert list(a.isna()) == list(pd.isna(b)), col
        assert [int(x) for x in a.dropna()] == [int(x) for x in b[~pd.isna(b)]], col
    for col in ["running_time_median", "running_time_p10", "running_time_p90", "cycle_time"]:
        np.testing.assert_array_equal(got[col].to_numpy(), want[col].to_numpy(float), err_msg=col)
    for col in ["headway_mean", "distance", "speed_kmh", "vehicle_hours", "vehicle_km"]:
        np.testing.assert_allclose(got[col].to_numpy(), want[col].to_numpy(float), rtol=1e-12,
                                   atol=0, equal_nan=True, err_msg=col)
    return got


GROUPINGS = [(("route_id", "direction_id"), "route_direction"), ("route_id", "route"),
             ("pattern", "pattern")]


@pytest.mark.parametrize("by,group", GROUPINGS)
def test_supply_is_a_group_by_of_the_pattern_tables(network, by, group):
    folder = peabiru.sample_data_path()
    got = compare_supply(network, folder, by, group, BANDS, 600)
    assert set(got["band"]) == {1, 2, 3, 4}
    compare_supply(network, folder, by, group, [("00:00", "40:00")], 0)
    # numpy's quantile of the same name gives the same percentiles
    d = departures_of_the_day(network, folder, DATE)
    if group == "pattern" and hasattr(np, "quantile"):
        whole = peabiru.transit_supply(network, DATE, by="pattern")
        for r in whole.itertuples():
            x = d.loc[d["pattern"] == r.pattern, "running"].to_numpy()
            try:
                q = np.quantile(x, 0.5, method="averaged_inverted_cdf")
            except TypeError:  # an older numpy
                break
            assert q == r.running_time_median


@pytest.mark.parametrize("by,group", GROUPINGS)
def test_supply_of_scheduled_feeds_is_a_group_by_too(poa, by, group):
    folder, network = poa
    got = compare_supply(network, folder, by, group, BANDS, 600)
    assert got["distance"].notna().any()
    compare_supply(network, folder, by, group, [("00:00", "40:00")], 300)


# --- shapes and arguments ---------------------------------------------------


def test_transit_supply_table(network):
    x = peabiru.transit_supply(network, DATE)
    assert list(x.columns) == [
        "route_id", "route_short_name", "mode", "direction_id", "band", "band_start",
        "band_end", "trips", "first_departure", "last_departure", "headway_mean",
        "headway_max", "running_time_median", "running_time_p10", "running_time_p90",
        "distance", "speed_kmh", "vehicle_hours", "vehicle_km", "cycle_time", "vehicles",
        "cycle_assumed",
    ]
    assert [str(d) for d in x.dtypes] == [
        "object", "object", "object", "Int32", "int32", "int32", "int32", "int32", "int32",
        "int32", "float64", "Int32", "float64", "float64", "float64", "float64", "float64",
        "float64", "float64", "float64", "Int32", "boolean",
    ]
    assert len(x) > 0 and (x["band"] == 1).all() and (x["band_start"] == 0).all()
    y = peabiru.transit_supply(network, datetime.date(2019, 5, 13), by=["direction_id", "route_id"])
    pd.testing.assert_frame_equal(x, y)
    p = peabiru.transit_supply(network, DATE, by="pattern")
    assert list(p.columns[:5]) == ["pattern", "route_id", "route_short_name", "mode", "band"]
    assert p["cycle_assumed"].all() and str(p["pattern"].dtype) == "int32"
    r = peabiru.transit_supply(network, DATE, by="route_id")
    assert list(r.columns[:4]) == ["route_id", "route_short_name", "mode", "band"]
    assert r["cycle_time"].isna().all() and r["vehicles"].isna().all()
    assert r["cycle_assumed"].isna().all()
    assert int(r["trips"].sum()) == int(x["trips"].sum()) == int(p["trips"].sum())
    bands = pd.DataFrame({"start": ["09:30", "07:00"], "end": ["12:00", "09:30"]})
    z = peabiru.transit_supply(network, DATE, time_bands=bands)
    assert set(z["band"]) == {1, 2} and int(z["trips"].sum()) < int(x["trips"].sum())
    assert set(z.loc[z["band"] == 2, "band_start"]) == {7 * 3600}
    none = peabiru.transit_supply(network, "2031-01-01")
    assert len(none) == 0 and list(none.columns) == list(x.columns)
    assert [str(d) for d in none.dtypes] == [str(d) for d in x.dtypes]


def test_transit_supply_checks_its_arguments(network):
    bad = [
        (dict(date="13/05/2019"), "YYYY-MM-DD"),
        (dict(date="2019-02-30"), "logically invalid"),
        (dict(date=20190513), "single"),
        (dict(date=DATE, by="trip_id"), "'by' must be"),
        (dict(date=DATE, by=("pattern", "route_id")), "'by' must be"),
        (dict(date=DATE, layover=-1), "layover"),
        (dict(date=DATE, layover=1.5), "layover"),
        (dict(date=DATE, time_bands="07:00"), "DataFrame"),
        (dict(date=DATE, time_bands=[]), "at least one band"),
        (dict(date=DATE, time_bands=[("07:00", "08:00", "09:00")]), "pairs"),
        (dict(date=DATE, time_bands=[("7h", "08:00")]), "time of day"),
        (dict(date=DATE, time_bands=[("07:00", "08:60")]), "time of day"),
        (dict(date=DATE, time_bands=[(7, 8)]), "time of day"),
        (dict(date=DATE, time_bands=pd.DataFrame({"from": ["07:00"]})), "start"),
        (dict(date=DATE, time_bands=[("08:00", "08:00")]), "band 1 ends"),
        (dict(date=DATE, time_bands=[("07:00", "09:00"), ("08:00", "10:00")]),
         "bands 1 and 2 overlap"),
    ]
    for kwargs, message in bad:
        with pytest.raises((ValueError, TypeError), match=message):
            peabiru.transit_supply(network, **kwargs)
    with pytest.raises(Exception, match="[Nn]etwork"):
        peabiru.transit_supply(object(), DATE)


def check_vehicles(network, folder, **kwargs):
    """What holds of the vehicles of any network; the tables."""
    x = peabiru.transit_vehicles(network, DATE, **kwargs)
    b, t, s = x["blocks"], x["in_service"], x["summary"]
    d = departures_of_the_day(network, folder, DATE)
    # every departure of the day in one vehicle
    trips = peabiru.transit_patterns(network)["trips"]
    assert len(b) == len(d)
    assert sorted(zip(b["pattern"], b["departure"], b["arrival"] - b["departure"])) == sorted(
        zip(d["pattern"], d["departure"], d["running"]))
    assert set(zip(b["pattern"], b["trip_id"])) <= set(zip(trips["pattern"], trips["trip_id"]))
    assert list(b["vehicle"].unique()) == list(range(1, int(b["vehicle"].max()) + 1))
    assert list(b["order"]) == [k + 1 for n in b.groupby("vehicle").size() for k in range(n)]
    same = (b["vehicle"].to_numpy()[1:] == b["vehicle"].to_numpy()[:-1])
    gap = (b["departure"].to_numpy()[1:] - b["arrival"].to_numpy()[:-1])[same]
    chained = b["block_id"].isna().to_numpy()[1:][same]
    assert (gap >= 0).all()
    assert (gap[chained] >= kwargs.get("layover", 0)).all()
    assert (b["route_id"].to_numpy()[1:] == b["route_id"].to_numpy()[:-1])[same].all()
    if not kwargs.get("terminal_radius"):
        linked = (b["from_stop_id"].to_numpy()[1:] == b["to_stop_id"].to_numpy()[:-1])[same]
        assert linked[chained].all()
    # the summary: the routes, then all
    assert list(s["route_id"].isna()) == [False] * (len(s) - 1) + [True]
    total = s.iloc[-1]
    assert total["trips"] == len(b) == s["trips"].iloc[:-1].sum()
    assert total["vehicles"] == b["vehicle"].max() == s["vehicles"].iloc[:-1].sum()
    hours = (b["arrival"] - b["departure"]).sum() / 3600
    assert total["vehicle_hours"] == pytest.approx(hours, rel=1e-12)
    assert total["vehicle_hours"] == pytest.approx(d["running"].sum() / 3600, rel=1e-12)
    assert total["layover_hours"] == pytest.approx(gap.sum() / 3600, rel=1e-12)
    assert (s["peak_vehicles"] <= s["vehicles"]).all()
    # the peak, by brute force over every departure time
    dep, arr = b["departure"].to_numpy(), b["arrival"].to_numpy()
    moving = dep < arr
    busiest = max(int(((dep <= x0) & (x0 < arr)).sum()) for x0 in np.unique(dep[moving]))
    assert total["peak_vehicles"] == busiest
    at = int(total["peak_time"])
    assert int(((dep <= at) & (at < arr)).sum()) == busiest
    # in service: the count at each time, made again
    res = kwargs.get("resolution", 300)
    times = t.loc[t["route_id"].isna(), "time"].to_numpy()
    assert (np.diff(times) == res).all() and times[0] % res == 0
    assert times[0] <= dep.min() < times[0] + res and times[-1] < arr.max() <= times[-1] + res
    count = [int(((dep <= x0) & (x0 < arr)).sum()) for x0 in times]
    assert list(t.loc[t["route_id"].isna(), "vehicles"]) == count
    assert len(t) == len(times) * len(s)
    per_route = t[t["route_id"].notna()]
    assert list(per_route.groupby("time")["vehicles"].sum()) == count
    assert abs(sum(count) * res - (arr - dep).sum()) <= res * len(b)
    return x


def test_transit_vehicles_tables(network):
    folder = peabiru.sample_data_path()
    x = check_vehicles(network, folder)
    assert list(x) == ["blocks", "in_service", "summary"]
    assert list(x["blocks"].columns) == [
        "vehicle", "route_id", "block_id", "trip_id", "pattern", "departure", "arrival",
        "from_stop_id", "to_stop_id", "order",
    ]
    assert [str(d) for d in x["blocks"].dtypes] == [
        "int32", "object", "object", "object", "int32", "int32", "int32", "object", "object",
        "int32",
    ]
    assert [str(d) for d in x["in_service"].dtypes] == ["object", "int32", "int32"]
    assert list(x["summary"].columns) == [
        "route_id", "trips", "vehicles", "peak_vehicles", "peak_time", "vehicle_hours",
        "layover_hours",
    ]
    assert [str(d) for d in x["summary"].dtypes] == [
        "object", "int32", "int32", "int32", "Int32", "float64", "float64",
    ]
    assert x["blocks"]["block_id"].isna().all()  # the sample has no blocks
    slow = check_vehicles(network, folder, layover=600, resolution=60)
    near = check_vehicles(network, folder, terminal_radius=500, resolution=3600)
    fleet = lambda v: int(v["summary"]["vehicles"].iloc[-1])  # noqa: E731
    assert fleet(near) < fleet(x) < fleet(slow)
    none = peabiru.transit_vehicles(network, datetime.date(2031, 1, 1))
    assert [len(v) for v in none.values()] == [0, 0, 0]
    for name in x:
        assert list(none[name].columns) == list(x[name].columns)


def test_transit_vehicles_of_scheduled_feeds(poa):
    folder, network = poa
    x = check_vehicles(network, folder)
    near = check_vehicles(network, folder, terminal_radius=300, layover=120)
    assert int(near["summary"]["vehicles"].iloc[-1]) < int(x["summary"]["vehicles"].iloc[-1])


def test_transit_vehicles_checks_its_arguments(network):
    bad = [
        (dict(date="2019-13-01"), "logically invalid"),
        (dict(date=DATE, layover=-1), "layover"),
        (dict(date=DATE, resolution=0), "resolution"),
        (dict(date=DATE, resolution=0.5), "resolution"),
        (dict(date=DATE, terminal_radius=-1), "terminal_radius"),
        (dict(date=DATE, terminal_radius=float("inf")), "terminal_radius"),
    ]
    for kwargs, message in bad:
        with pytest.raises((ValueError, TypeError), match=message):
            peabiru.transit_vehicles(network, **kwargs)
    with pytest.raises(Exception, match="[Nn]etwork"):
        peabiru.transit_vehicles(object(), DATE)


# --- routes without direction_id --------------------------------------------


def test_no_warning_when_every_route_has_directions(network):
    import warnings

    with warnings.catch_warnings():
        warnings.simplefilter("error", peabiru.SupplyDirectionWarning)
        s = peabiru.transit_supply(network, DATE)
    assert s["direction_id"].notna().all()
    assert "direction_note" not in s.columns


def test_supply_warns_of_routes_without_direction(poa):
    import warnings

    note = peabiru.SupplyDirectionWarning
    assert issubclass(note, UserWarning)
    _, net = poa
    with pytest.warns(note) as seen:
        s = peabiru.transit_supply(net, DATE)
    mine = [w for w in seen if w.category is note]
    assert len(mine) == 1 and mine[0].filename == __file__
    text = str(mine[0].message)
    # the feed of the Trensurb has no direction_id
    without = s.loc[s["direction_id"].isna(), "route_id"].unique()
    assert len(without) > 0
    assert text.startswith(f"{len(without)} route")
    assert "trips without direction_id" in text
    assert 'by="pattern"' in text and "transit_vehicles()" in text
    assert s.loc[s["direction_id"].isna(), "cycle_assumed"].all()
    assert "direction_note" not in s.columns
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", note)
        pd.testing.assert_frame_equal(peabiru.transit_supply(net, DATE), s)
        # the groups that do not tell directions apart say nothing
        warnings.simplefilter("error", note)
        peabiru.transit_supply(net, DATE, by="route_id")
        peabiru.transit_supply(net, DATE, by="pattern")
