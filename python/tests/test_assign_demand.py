"""assign_demand(): the shape of the tables, the sums that hold between
them, the arguments, and the tables made again with pandas from the legs
of detailed_itineraries() joined to the tables of transit_patterns()."""

import datetime as dt
import os
import warnings
from pathlib import Path

import numpy as np
import pandas as pd
import pytest

import peabiru

DEPARTURE = dt.datetime(2019, 5, 13, 14, 0)


def some_demand(points, share=0.3, seed=1):
    """A table of demand between the points: about `share` of the pairs,
    with trips in eighths."""
    rng = np.random.default_rng(seed)
    ids = points["id"].to_numpy()
    f, t = np.meshgrid(ids, ids, indexing="ij")
    keep = (rng.random(f.shape) < share) & (f != t)
    n = int(keep.sum())
    return pd.DataFrame({
        "from_id": f[keep], "to_id": t[keep], "trips": rng.integers(1, 400, n) / 8,
    })


def assign(network, demand, points, **kw):
    kw.setdefault("departure_datetime", DEPARTURE)
    kw.setdefault("time_window", 20)
    kw.setdefault("n_threads", 2)
    return peabiru.assign_demand(network, demand, points, points, **kw)


def close(a, b):
    return abs(a - b) <= 1e-9 * max(1.0, abs(a), abs(b))


def check_sums(res, network):
    """What the tables promise of one another."""
    seg, stops, routes, pairs = (res[k] for k in ("segments", "stops", "routes", "pairs"))
    parts = pairs["assigned"] + pairs["direct"] + pairs["unassigned"]
    np.testing.assert_allclose(parts, pairs["trips"], rtol=1e-12, atol=1e-12)
    assert close(stops["first_boardings"].sum(), pairs["assigned"].sum())
    np.testing.assert_allclose(
        stops["first_boardings"] + stops["transfers_in"], stops["boardings"], rtol=1e-9)
    assert close(stops["boardings"].sum(), stops["alightings"].sum())
    assert close(stops["boardings"].sum(), routes["boardings"].sum())
    rides = (pairs["rides"] * pairs["assigned"]).sum()
    assert close(stops["boardings"].sum(), rides)
    assert (seg["load"] > 0).all()
    assert ((stops["boardings"] > 0) | (stops["alightings"] > 0)).all()
    # the pairs without assigned trips have no means, the others all five
    means = ["travel_time", "rides", "wait_time", "walk_time", "ride_time"]
    none = pairs["assigned"] == 0
    assert pairs.loc[none, means].isna().all().all()
    assert pairs.loc[~none, means].notna().all().all()
    some = pairs[~none]
    np.testing.assert_allclose(
        some["wait_time"] + some["walk_time"] + some["ride_time"], some["travel_time"],
        rtol=1e-9)
    # every segment is one of its pattern, between the stops it names
    ps = peabiru.transit_patterns(network)["pattern_stops"]
    j = seg.merge(ps, on=["pattern", "stop_sequence"], how="left")
    assert (j["stop_id"] == j["from_stop_id"]).all()
    nxt = ps.assign(stop_sequence=ps["stop_sequence"] - 1)
    j = seg.merge(nxt, on=["pattern", "stop_sequence"], how="left")
    assert (j["stop_id"] == j["to_stop_id"]).all()
    assert not seg.duplicated(["pattern", "stop_sequence"]).any()
    assert seg.sort_values(["pattern", "stop_sequence"]).index.equals(seg.index)
    # the largest load of a route is at least that of each of its patterns
    top = seg.groupby(["route_id", seg["direction_id"].astype("float").fillna(-1)])["load"].max()
    got = routes.set_index(
        ["route_id", routes["direction_id"].astype("float").fillna(-1)])["max_load"]
    assert (got.reindex(top.index) >= top - 1e-9).all()


def test_tables_and_their_sums(network, points):
    demand = some_demand(points)
    res = assign(network, demand, points)
    assert list(res) == ["segments", "stops", "routes", "pairs"]
    assert list(res["segments"].columns) == [
        "pattern", "route_id", "direction_id", "stop_sequence", "from_stop_id", "to_stop_id",
        "load"]
    assert list(res["stops"].columns) == [
        "stop_id", "boardings", "alightings", "transfers_in", "first_boardings"]
    assert list(res["routes"].columns) == [
        "route_id", "direction_id", "boardings", "passenger_km", "passenger_hours", "max_load",
        "max_load_from_stop_id", "max_load_to_stop_id"]
    assert list(res["pairs"].columns) == [
        "from_id", "to_id", "trips", "assigned", "direct", "unassigned", "travel_time", "rides",
        "wait_time", "walk_time", "ride_time"]
    seg, pairs = res["segments"], res["pairs"]
    assert seg["pattern"].dtype == np.int32 and seg["stop_sequence"].dtype == np.int32
    assert str(seg["direction_id"].dtype) == "Int32"
    assert str(res["routes"]["direction_id"].dtype) == "Int32"
    assert seg["route_id"].dtype == object and pairs["from_id"].dtype == object
    assert seg["load"].dtype == np.float64
    # one row per row of the demand, in its order
    assert pairs["from_id"].tolist() == demand["from_id"].tolist()
    assert pairs["to_id"].tolist() == demand["to_id"].tolist()
    assert pairs["trips"].tolist() == demand["trips"].tolist()
    assert pairs["assigned"].sum() > 0 and len(seg) > 10
    check_sums(res, network)


def same(a, b):
    for k in a:
        pd.testing.assert_frame_equal(a[k], b[k], check_exact=True)


def test_sharing_by_frequency(network, points):
    demand = some_demand(points, seed=2)
    by_timetable = assign(network, demand, points, n_threads=1)
    res = assign(network, demand, points, method="frequency_share", n_threads=1)
    # the same tables, columns and types
    assert list(res) == list(by_timetable)
    for k in res:
        assert res[k].dtypes.equals(by_timetable[k].dtypes)
    assert len(res["segments"]) > 10
    check_sums(res, network)
    pairs = res["pairs"]
    pd.testing.assert_frame_equal(
        pairs[["from_id", "to_id", "trips"]], by_timetable["pairs"][["from_id", "to_id", "trips"]])
    # every pair is whole in one of the three
    whole = sum((pairs[c] == pairs["trips"]).astype(int)
                for c in ["assigned", "direct", "unassigned"])
    assert (whole == 1).all()
    some = pairs[pairs["assigned"] > 0]
    assert (some["rides"] >= 1).all() and (some["rides"] <= 3 + 1e-9).all()
    assert (some["wait_time"] > 1).all()
    assert not res["segments"].equals(by_timetable["segments"])
    # the two methods search the same streets and the same service
    assert abs(pairs["assigned"].sum() / by_timetable["pairs"]["assigned"].sum() - 1) < 0.1
    # threads, and twice the demand
    same(res, assign(network, demand, points, method="frequency_share", n_threads=8))
    twice = assign(network, demand.assign(trips=demand["trips"] * 2), points,
                   method="frequency_share")
    pd.testing.assert_series_equal(
        twice["segments"]["load"], res["segments"]["load"] * 2, check_exact=True)
    pd.testing.assert_series_equal(
        twice["pairs"]["travel_time"], pairs["travel_time"], check_exact=True)
    # waits of a whole headway never make a pair faster, nor does one ride
    random = assign(network, demand, points, method="frequency_share", wait_factor=1)["pairs"]
    both = random["travel_time"].notna() & pairs["travel_time"].notna()
    assert (random.loc[both, "travel_time"] > pairs.loc[both, "travel_time"]).all()
    one = assign(network, demand, points, method="frequency_share", max_rides=1)["pairs"]
    both = one["travel_time"].notna()
    assert (one.loc[both, "rides"] == 1).all()
    assert (one.loc[both, "travel_time"] >= pairs.loc[both, "travel_time"] - 1e-9).all()


def test_threads_doubling_and_splitting(network, points):
    demand = some_demand(points, seed=2)
    one = assign(network, demand, points, n_threads=1)
    same(one, assign(network, demand, points, n_threads=2))
    same(one, assign(network, demand, points, n_threads=8))
    # twice the demand is twice every number of passengers, exactly
    twice = assign(network, demand.assign(trips=demand["trips"] * 2), points)
    for table, cols in [
        ("segments", ["load"]),
        ("stops", ["boardings", "alightings", "transfers_in", "first_boardings"]),
        ("routes", ["boardings", "passenger_km", "passenger_hours", "max_load"]),
        ("pairs", ["trips", "assigned", "direct", "unassigned"]),
    ]:
        pd.testing.assert_frame_equal(twice[table][cols], one[table][cols] * 2, check_exact=True)
        rest = [c for c in one[table].columns if c not in cols]
        pd.testing.assert_frame_equal(twice[table][rest], one[table][rest], check_exact=True)
    # the demand in two parts, added up, is the demand in one
    half = len(demand) // 2
    a = assign(network, demand.iloc[:half], points)
    b = assign(network, demand.iloc[half:], points)
    both = pd.concat([a["segments"], b["segments"]]).groupby(
        ["pattern", "stop_sequence"], as_index=False)["load"].sum()
    j = one["segments"].merge(both, on=["pattern", "stop_sequence"], how="outer")
    np.testing.assert_allclose(j["load_x"], j["load_y"], rtol=1e-12)
    pd.testing.assert_frame_equal(
        pd.concat([a["pairs"], b["pairs"]], ignore_index=True), one["pairs"], check_exact=True)
    # the order of the rows of the demand only orders the pairs
    back = assign(network, demand.iloc[::-1].reset_index(drop=True), points)
    np.testing.assert_allclose(back["segments"]["load"], one["segments"]["load"], rtol=1e-12)
    pd.testing.assert_frame_equal(
        back["pairs"].iloc[::-1].reset_index(drop=True), one["pairs"], check_exact=True)
    # more points, without demand, change nothing
    more = pd.concat([points, pd.DataFrame({
        "id": ["x1", "x2"], "lon": points["lon"][:2] + 0.001, "lat": points["lat"][:2]})],
        ignore_index=True)
    same(one, assign(network, demand, more))
    # the order of the origins is the order of the sums: the same to rounding
    shuffled = points.sample(frac=1, random_state=3).reset_index(drop=True)
    other = peabiru.assign_demand(
        network, demand, shuffled, points, departure_datetime=DEPARTURE, time_window=20,
        n_threads=2)
    for k in one:
        pd.testing.assert_frame_equal(one[k], other[k], check_exact=False, rtol=1e-12)


def test_walkers_and_trips_out_of_reach(network, points):
    demand = some_demand(points, seed=3)
    # with a short walk and a short trip, some demand stays out
    res = assign(network, demand, points, max_walk_time=8, max_trip_duration=25)
    pairs = res["pairs"]
    assert pairs["unassigned"].sum() > 0 and pairs["direct"].sum() > 0
    check_sums(res, network)
    # nobody rides: every table of passengers is empty
    walkers = pairs[pairs["assigned"] == 0]
    only = assign(network, walkers[["from_id", "to_id", "trips"]], points, max_walk_time=8,
                  max_trip_duration=25)
    assert len(only["segments"]) == 0 and len(only["stops"]) == 0 and len(only["routes"]) == 0
    assert (only["pairs"]["assigned"] == 0).all()
    assert only["segments"]["load"].dtype == np.float64
    # no trips: a row of zeros; no rows: empty tables with their columns
    zero = assign(network, demand.iloc[:3].assign(trips=0.0), points)
    assert (zero["pairs"][["assigned", "direct", "unassigned"]] == 0).all().all()
    assert zero["pairs"]["travel_time"].isna().all() and len(zero["segments"]) == 0
    empty = assign(network, demand.iloc[:0], points)
    assert len(empty["pairs"]) == 0 and list(empty["pairs"].columns)[:3] == [
        "from_id", "to_id", "trips"]
    # a point without coordinates is not routed: its demand is unassigned
    lost = points.copy()
    lost.loc[0, "lat"] = np.nan
    d = pd.DataFrame({"from_id": [lost["id"][0], lost["id"][5]],
                      "to_id": [lost["id"][9], lost["id"][0]], "trips": [3.0, 4.0]})
    with pytest.warns(UserWarning, match="missing lon/lat"):
        r = assign(network, d, lost)
    assert r["pairs"]["unassigned"].tolist() == [3.0, 4.0]


def test_arguments(network, points):
    demand = some_demand(points).iloc[:20]
    with pytest.raises(ValueError, match='"shortest" or "frequency_share"'):
        assign(network, demand, points, method="capacity")
    with pytest.raises(ValueError, match='method = "frequency_share"'):
        assign(network, demand, points, wait_factor=1)
    with pytest.raises(ValueError, match="'wait_factor'"):
        assign(network, demand, points, method="frequency_share", wait_factor=0)
    with pytest.raises(TypeError, match="'wait_factor'"):
        assign(network, demand, points, method="frequency_share", wait_factor="a")
    with pytest.raises(ValueError, match="at most 8"):
        assign(network, demand, points, method="frequency_share", max_rides=9)
    with pytest.raises(TypeError, match="'method'"):
        assign(network, demand, points, method=1)
    with pytest.raises(peabiru.UnsupportedError, match="alone"):
        assign(network, demand, points, mode="WALK")
    with pytest.raises(ValueError, match="departure_datetime"):
        peabiru.assign_demand(network, demand, points, points)
    with pytest.raises(TypeError, match="'demand'"):
        assign(network, demand.to_dict("list"), points)
    with pytest.raises(ValueError, match="missing elements {'trips'}"):
        assign(network, demand.drop(columns="trips"), points)
    with pytest.raises(TypeError, match=r"demand\$trips"):
        assign(network, demand.assign(trips="many"), points)
    for bad in (-1.0, np.nan, np.inf):
        d = demand.copy()
        d.loc[d.index[4], "trips"] = bad
        with pytest.raises(ValueError, match="row 5 is not"):
            assign(network, d, points)
    d = demand.copy()
    d.loc[d.index[2], "to_id"] = "nowhere"
    with pytest.raises(ValueError, match=r"'demand\$to_id' has 1 id\(s\) that are not in "
                       r"'destinations\$id': \"nowhere\""):
        assign(network, d, points)
    d = demand.copy()
    d.loc[d.index[2], "from_id"] = None
    with pytest.raises(ValueError, match=r"demand\$from_id"):
        assign(network, d, points)
    twice = pd.concat([demand, demand.iloc[[3]]], ignore_index=True)
    with pytest.raises(ValueError, match=r"more than once \(row 21\)"):
        assign(network, twice, points)
    with pytest.raises(ValueError, match="time_window"):
        assign(network, demand, points, time_window=0)
    with pytest.raises(ValueError, match="max_rides"):
        assign(network, demand, points, max_rides=0)
    with pytest.raises(ValueError, match="no transit services"):
        assign(network, demand, points, departure_datetime=dt.datetime(2031, 1, 1, 8))
    # ids that are numbers are matched as the points' ids are, as text
    numbered = points.assign(id=np.arange(len(points)))
    d = pd.DataFrame({"from_id": [0, 1], "to_id": [20, 21], "trips": [1.0, 2.0]})
    with pytest.warns(UserWarning, match="forcefully cast"):
        r = assign(network, d, numbered)
    assert r["pairs"]["from_id"].tolist() == ["0", "1"]


# --- the tables made again from the itineraries ----------------------------


def from_itineraries(network, demand, points, departure, **kw):
    """The pairs by what their trip of `departure` is (the fastest
    itinerary of the minute), and the tables of the pairs that ride, added
    up from the legs joined to the tables of the patterns."""
    xy = points.set_index("id")[["lon", "lat"]]
    o = demand[["from_id"]].join(xy, on="from_id").rename(columns={"from_id": "id"})
    d = demand[["to_id"]].join(xy, on="to_id").rename(columns={"to_id": "id"})
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", peabiru.ExpectedWaitWarning)
        legs = peabiru.detailed_itineraries(
            network, o, d, mode=["WALK", "TRANSIT"], departure_datetime=departure,
            time_window=1, shortest_path=True, drop_geometry=True, ride_details=True,
            n_threads=2, **kw)
    tables = peabiru.transit_patterns(network, stop_times=True)
    rides = legs[legs["pattern"].notna()].copy()
    rides["pattern"] = rides["pattern"].astype(np.int32)
    rides = rides.merge(demand, on=["from_id", "to_id"])
    kind = demand[["from_id", "to_id"]].copy()
    key = pd.MultiIndex.from_frame(kind)
    kind["kind"] = np.where(
        key.isin(pd.MultiIndex.from_frame(rides[["from_id", "to_id"]])), "transit",
        np.where(key.isin(pd.MultiIndex.from_frame(legs[["from_id", "to_id"]])), "direct",
                 "none"))
    rides["first"] = ~rides.duplicated(["from_id", "to_id"])
    ps, st = tables["pattern_stops"], tables["stop_times"]
    # the stops each ride passes
    on = rides.merge(ps, on="pattern")
    on = on[on["stop_sequence"].between(on["board_stop_sequence"], on["alight_stop_sequence"])]
    seg = on[on["stop_sequence"] < on["alight_stop_sequence"]]
    ridden = {k: set(zip(g["pattern"], g["stop_sequence"]))
              for k, g in seg.groupby(["from_id", "to_id"])}
    segments = seg.groupby(["pattern", "stop_sequence"], as_index=False)["trips"].sum()
    by_trip = seg.groupby(["pattern", "trip_id", "stop_sequence"], as_index=False)["trips"].sum()
    board = on[on["stop_sequence"] == on["board_stop_sequence"]]
    alight = on[on["stop_sequence"] == on["alight_stop_sequence"]]
    stops = pd.DataFrame({
        "boardings": board.groupby("stop_id")["trips"].sum(),
        "alightings": alight.groupby("stop_id")["trips"].sum(),
        "transfers_in": board[~board["first"]].groupby("stop_id")["trips"].sum(),
        "first_boardings": board[board["first"]].groupby("stop_id")["trips"].sum(),
    }).fillna(0.0)
    # time and distance on board, from the timetable of the trip
    t = st.set_index(["pattern", "trip_id", "stop_sequence"])
    b = t["departure"].reindex(pd.MultiIndex.from_frame(
        rides[["pattern", "trip_id", "board_stop_sequence"]])).to_numpy()
    a = t["arrival"].reindex(pd.MultiIndex.from_frame(
        rides[["pattern", "trip_id", "alight_stop_sequence"]])).to_numpy()
    rides["hours"] = rides["trips"] * (a - b) / 3600
    dist = ps.set_index(["pattern", "stop_sequence"])["shape_dist"]
    km = (dist.reindex(pd.MultiIndex.from_frame(
        rides[["pattern", "alight_stop_sequence"]])).to_numpy()
        - dist.reindex(pd.MultiIndex.from_frame(
            rides[["pattern", "board_stop_sequence"]])).to_numpy()) / 1000
    rides["km"] = rides["trips"] * km
    pat = tables["patterns"].set_index("pattern")
    rides["route_id"] = pat["route_id"].reindex(rides["pattern"]).to_numpy()
    rides["dir"] = pat["direction_id"].reindex(rides["pattern"]).astype("float").fillna(-1).to_numpy()
    routes = rides.groupby(["route_id", "dir"]).agg(
        boardings=("trips", "sum"), passenger_hours=("hours", "sum"),
        passenger_km=("km", lambda v: v.sum(skipna=False)))
    seg = seg.assign(
        route_id=pat["route_id"].reindex(seg["pattern"]).to_numpy(),
        dir=pat["direction_id"].reindex(seg["pattern"]).astype("float").fillna(-1).to_numpy())
    nxt = ps.assign(stop_sequence=ps["stop_sequence"] - 1).rename(columns={"stop_id": "to"})
    seg = seg.merge(nxt[["pattern", "stop_sequence", "to"]], on=["pattern", "stop_sequence"])
    between = seg.groupby(["route_id", "dir", "stop_id", "to"])["trips"].sum()
    routes["max_load"] = between.groupby(["route_id", "dir"]).max()
    per_pair = rides.groupby(["from_id", "to_id"]).agg(
        rides=("trips", "size"), ride_time=("hours", "sum"))
    return kind, segments, stops, routes, per_pair, ridden, by_trip


def compare_with_itineraries(network, points, demand, departure, **kw):
    """Assign the demand at one departure minute and make the tables again
    from the itineraries of that minute. Returns the number of pairs that
    are not of the same kind in both (riding, not riding, without a trip),
    of pairs that ride other segments in the two, and of pairs that are the
    same, and of those how many ride. The tables compared are of the
    last."""
    first = peabiru.assign_demand(
        network, demand, points, points, departure_datetime=departure, time_window=1,
        n_threads=2, **kw)
    kind, *_, ridden, _ = from_itineraries(network, demand, points, departure, **kw)
    p = first["pairs"]
    mine = np.where(p["assigned"] > 0, "transit", np.where(p["direct"] > 0, "direct", "none"))
    agree = mine == kind["kind"].to_numpy()
    n_kind = int((~agree).sum())
    # pair by pair, the segments ridden
    for k in np.flatnonzero(agree & (mine == "transit")):
        one = peabiru.assign_demand(
            network, demand.iloc[[k]], points, points, departure_datetime=departure,
            time_window=1, n_threads=1, **kw)["segments"]
        key = (demand["from_id"].iloc[k], demand["to_id"].iloc[k])
        if set(zip(one["pattern"], one["stop_sequence"])) != ridden[key]:
            agree[k] = False
    n_rides = int((~agree).sum()) - n_kind
    part = demand[agree].reset_index(drop=True)
    res = peabiru.assign_demand(
        network, part, points, points, departure_datetime=departure, time_window=1,
        n_threads=2, by_trip=True, **kw)
    _, segments, stops, routes, per_pair, _, by_trip = from_itineraries(
        network, part, points, departure, **kw)
    # the loads of each trip are those of the trips of the itineraries
    # (all the periods of a frequency-based trip together: an itinerary
    # names the trip, not the period)
    t = res["trips"].groupby(["pattern", "trip_id", "stop_sequence"], as_index=False)["load"].sum()
    j = t.merge(by_trip, on=["pattern", "trip_id", "stop_sequence"], how="outer")
    assert j["load"].notna().all() and j["trips"].notna().all()
    np.testing.assert_allclose(j["load"], j["trips"], rtol=1e-9)
    j = res["segments"].merge(segments, on=["pattern", "stop_sequence"], how="outer")
    np.testing.assert_allclose(j["load"], j["trips"], rtol=1e-9)
    s = res["stops"].set_index("stop_id")
    assert sorted(s.index) == sorted(stops.index)
    for c in stops.columns:
        np.testing.assert_allclose(s[c], stops[c].reindex(s.index), rtol=1e-9, atol=1e-12)
    r = res["routes"]
    r = r.set_index(["route_id", r["direction_id"].astype("float").fillna(-1).rename("dir")])
    assert sorted(r.index) == sorted(routes.index)
    w = routes.reindex(r.index)
    for c in ["boardings", "passenger_hours", "max_load"]:
        np.testing.assert_allclose(r[c], w[c], rtol=1e-9)
    known = w["passenger_km"].notna().to_numpy()
    assert (r["passenger_km"].notna().to_numpy() == known).all()
    np.testing.assert_allclose(r["passenger_km"][known], w["passenger_km"][known], rtol=1e-6)
    q = res["pairs"]
    q = q[q["assigned"] > 0].set_index(["from_id", "to_id"])
    w = per_pair.reindex(q.index)
    np.testing.assert_allclose(q["rides"], w["rides"])
    np.testing.assert_allclose(
        q["ride_time"], w["ride_time"] * 60 / part.set_index(["from_id", "to_id"])["trips"]
        .reindex(q.index), rtol=1e-9)
    return np.array([n_kind, n_rides, int(agree.sum()), int((mine[agree] == "transit").sum())])


def test_one_minute_is_the_itineraries_of_that_minute(network, points):
    """On the sample, whose trips are all frequency-based: the pairs that
    ride, walk or stay are the same but for a few where walking and riding
    take almost as long (the search of the matrices, which the assignment
    uses, and that of the itineraries time a walk some seconds apart), and
    the tables of the others are those of their itineraries."""
    demand = some_demand(points, share=0.6, seed=4)
    n = sum(
        compare_with_itineraries(network, points, demand, DEPARTURE + dt.timedelta(minutes=m))
        for m in (0, 17, 41))
    print("sample: other kind, other rides, same, same and riding:", n)
    assert n[3] > 100 and n[1] == 0
    assert n[0] <= 0.05 * n.sum()


@pytest.fixture(scope="module")
def poa():
    path = os.environ.get("PEABIRU_POA")
    if not path or not Path(path).is_dir():
        pytest.skip("PEABIRU_POA does not name a directory with the Porto Alegre sample")
    return peabiru.build_network(path, n_threads=2)


def poa_points(n=60, seed=11):
    rng = np.random.default_rng(seed)
    return pd.DataFrame({
        "id": [f"p{k:02d}" for k in range(n)],
        "lon": -51.24 + 0.11 * rng.random(n),
        "lat": -30.11 + 0.11 * rng.random(n),
    })


def test_timetables_sums_and_the_expanded_matrix(poa):
    """On a network of timetables: the sums, and the pairs table made
    again from expanded_travel_time_matrix(breakdown=True), minute by
    minute."""
    points = poa_points()
    demand = some_demand(points, share=0.15, seed=5)
    kw = dict(departure_datetime=DEPARTURE, time_window=30, max_walk_time=20,
              max_trip_duration=70, n_threads=2)
    res = peabiru.assign_demand(poa, demand, points, points, **kw)
    check_sums(res, poa)
    same(res, peabiru.assign_demand(poa, demand, points, points, **{**kw, "n_threads": 1}))
    m = peabiru.expanded_travel_time_matrix(
        poa, points, points, mode=["WALK", "TRANSIT"], breakdown=True, **kw)
    m = m.merge(demand, on=["from_id", "to_id"])
    m["share"] = m["trips"] / 30
    m["kind"] = np.where(m["total_time"].isna(), "unassigned",
                         np.where(m["routes"] == "[WALK]", "direct", "assigned"))
    got = m.pivot_table(index=["from_id", "to_id"], columns="kind", values="share",
                        aggfunc="sum", fill_value=0.0)
    p = res["pairs"].set_index(["from_id", "to_id"])
    # a minute without a trip is a row without times, or no row at all
    got = got.reindex(p.index).fillna(0.0)
    for c in ("assigned", "direct"):
        np.testing.assert_allclose(p[c], got[c], rtol=1e-9, atol=1e-9)
    np.testing.assert_allclose(
        p["unassigned"], p["trips"] - got["assigned"] - got["direct"], rtol=1e-9, atol=1e-9)
    assert p["assigned"].sum() > 0 and p["direct"].sum() > 0 and p["unassigned"].sum() > 0
    # the means, within the rounding of the matrix (tenths of a minute per part)
    ride = m[m["kind"] == "assigned"].groupby(["from_id", "to_id"]).agg(
        rides=("n_rides", "mean"), ride_time=("ride_time", "mean"),
        wait_time=("wait_time", "mean"), total=("total_time", "mean"))
    q = p[p["assigned"] > 0]
    w = ride.reindex(q.index)
    np.testing.assert_allclose(q["rides"], w["rides"].astype(float), rtol=1e-9)
    assert (q["ride_time"] - w["ride_time"]).abs().max() <= 0.05 + 1e-9
    assert (q["wait_time"] - w["wait_time"]).abs().max() <= 0.05 + 1e-9
    assert (q["travel_time"] - w["total"]).abs().max() <= 0.25 + 1e-9
    # boardings per route, from the routes of the matrix
    lines = m[m["kind"] == "assigned"].assign(route_id=lambda x: x["routes"].str.split("|"))
    lines = lines.explode("route_id").groupby("route_id")["share"].sum()
    mine = res["routes"].groupby("route_id")["boardings"].sum()
    assert sorted(mine.index) == sorted(lines.index)
    np.testing.assert_allclose(mine, lines.reindex(mine.index), rtol=1e-9)


def test_timetables_one_minute_is_the_itineraries(poa):
    points = poa_points()
    demand = some_demand(points, share=0.12, seed=6)
    n = sum(
        compare_with_itineraries(
            poa, points, demand, DEPARTURE + dt.timedelta(minutes=m), max_walk_time=20,
            max_trip_duration=70)
        for m in (0, 23, 47))
    print("timetables: other kind, other rides, same, same and riding:", n)
    assert n[3] > 300
    assert n[0] + n[1] <= 0.02 * n[:3].sum()


def check_trips(res, network):
    """The table of trips against the other tables and the timetable."""
    trips, seg = res["trips"], res["segments"]
    assert list(trips.columns) == [
        "pattern", "route_id", "direction_id", "trip_id", "frequency_start", "stop_sequence",
        "from_stop_id", "to_stop_id", "departure", "load"]
    assert str(trips["direction_id"].dtype) == "Int32"
    assert str(trips["frequency_start"].dtype) == "Int32"
    assert trips["departure"].dtype == np.int32 and trips["pattern"].dtype == np.int32
    assert (trips["load"] > 0).all()
    sums = trips.groupby(["pattern", "stop_sequence"], as_index=False)["load"].sum()
    assert len(sums) == len(seg)
    np.testing.assert_array_equal(sums["pattern"], seg["pattern"])
    np.testing.assert_array_equal(sums["stop_sequence"], seg["stop_sequence"])
    np.testing.assert_allclose(sums["load"], seg["load"], rtol=1e-9)
    tables = peabiru.transit_patterns(network, stop_times=True)
    j = trips.merge(tables["stop_times"], on=["pattern", "trip_id", "stop_sequence"],
                    suffixes=("", "_st"), validate="many_to_one")
    assert len(j) == len(trips)
    np.testing.assert_array_equal(j["departure"], j["departure_st"])
    t = trips.merge(tables["trips"], on=["pattern", "trip_id"], suffixes=("", "_t"),
                    validate="many_to_one")
    assert len(t) == len(trips)
    assert (t["direction_id"].fillna(-1) == t["direction_id_t"].fillna(-1)).all()
    assert (t["frequency_start"].isna() == ~t["frequency"]).all()
    fr = trips[trips["frequency_start"].notna()]
    f = fr.merge(tables["frequencies"], left_on=["pattern", "trip_id", "frequency_start"],
                 right_on=["pattern", "trip_id", "start"])
    assert len(f) == len(fr)


def test_the_load_of_each_trip(network, points):
    """by_trip=True: a fifth table that adds up to the segments and joins
    to the timetable; the other tables unchanged; refused with
    frequency_share."""
    demand = some_demand(points, share=0.4, seed=8)
    res = assign(network, demand, points)
    with_trips = assign(network, demand, points, by_trip=True)
    assert list(with_trips) == ["segments", "stops", "routes", "pairs", "trips"]
    for k in res:
        pd.testing.assert_frame_equal(res[k], with_trips[k])
    check_trips(with_trips, network)
    assert with_trips["trips"]["frequency_start"].notna().any()
    one = assign(network, demand, points, by_trip=True, n_threads=1)
    pd.testing.assert_frame_equal(one["trips"], with_trips["trips"])
    with pytest.raises(ValueError, match="'by_trip' is an argument of method"):
        assign(network, demand, points, method="frequency_share", by_trip=True)
    with pytest.raises((TypeError, ValueError), match="by_trip"):
        assign(network, demand, points, by_trip="yes")


def test_the_load_of_each_trip_on_timetables(poa):
    points = poa_points()
    demand = some_demand(points, share=0.15, seed=5)
    kw = dict(departure_datetime=DEPARTURE, time_window=30, max_walk_time=20,
              max_trip_duration=70, n_threads=2)
    res = peabiru.assign_demand(poa, demand, points, points, by_trip=True, **kw)
    check_trips(res, poa)
    assert res["trips"]["frequency_start"].isna().all()
    # the same vehicle of a line carries the passengers of several minutes:
    # fewer trips than departure minutes x pairs
    assert res["trips"]["trip_id"].nunique() > 10


# --- the load against the capacity of the vehicles -------------------------

CAPACITY_SEG = ["capacity", "load_factor"]
CAPACITY_ROUTES = ["max_load_factor", "max_load_factor_from_stop_id", "max_load_factor_to_stop_id"]


def check_capacity(res, plain):
    """The columns of the capacity: after those of the tables without it,
    which they leave as they were; the load factor the load over the
    capacity; the routes' largest factor the largest of their stop pairs."""
    for k in ("stops", "pairs"):
        pd.testing.assert_frame_equal(res[k], plain[k])
    for k, extra in (("segments", CAPACITY_SEG), ("routes", CAPACITY_ROUTES), ("trips", CAPACITY_SEG)):
        if k not in plain:
            continue
        assert list(res[k].columns) == list(plain[k].columns) + extra
        pd.testing.assert_frame_equal(res[k].drop(columns=extra), plain[k])
    for k in ("segments", "trips"):
        if k in res:
            t = res[k]
            have = t["capacity"].notna()
            assert (have == t["load_factor"].notna()).all()
            assert (t.loc[have, "load_factor"] == t.loc[have, "load"] / t.loc[have, "capacity"]).all()
    seg, routes = res["segments"], res["routes"]
    pairs = (seg.dropna(subset=["capacity"])
             .groupby(["route_id", "direction_id", "from_stop_id", "to_stop_id"], dropna=False)
             [["load", "capacity"]].sum())
    best = (pairs["load"] / pairs["capacity"]).groupby(level=[0, 1], dropna=False).max()
    for _, r in routes.iterrows():
        key = (r["route_id"], r["direction_id"])
        if pd.isna(r["max_load_factor"]):
            assert r["max_load_factor_from_stop_id"] is None
        else:
            want = best.loc[key] if not pd.isna(key[1]) else best.xs(key[0], level=0).iloc[0]
            assert close(r["max_load_factor"], want)


def window_departures(network, lo, hi, services=None):
    """The departures of each pattern in the window [lo, hi) seconds, from
    the tables of transit_patterns(): a trip of the timetable that leaves
    its first stop in it, and for a trip of frequencies.txt the part of
    each period inside it over the headway; only the trips of `services`
    when given."""
    t = peabiru.transit_patterns(network, stop_times=True)
    if services is not None:
        keep = t["trips"]["service_id"].isin(services)
        t["trips"] = t["trips"][keep]
        on = t["trips"][["pattern", "trip_id"]]
        t["stop_times"] = t["stop_times"].merge(on)
        t["frequencies"] = t["frequencies"].merge(on)
    first = t["stop_times"][t["stop_times"]["stop_sequence"] == 1][["pattern", "trip_id", "departure"]]
    f = t["frequencies"].merge(first, on=["pattern", "trip_id"])
    a = np.maximum(f["start"] + f["departure"], lo)
    b = np.minimum(f["end"] + f["departure"], hi)
    f = f.assign(n=np.maximum(b - a, 0) / f["headway"])
    out = f.groupby("pattern")["n"].sum()
    trips = t["trips"]
    timed = trips[~trips["frequency"] & (trips["first_departure"] >= lo) & (trips["first_departure"] < hi)]
    return out.add(timed.groupby("pattern").size(), fill_value=0)


def test_the_load_against_capacity(network, points):
    """capacity on the sample with frequencies: the columns, one number and
    a table, twice the capacity halves the factors, the threads change
    nothing, and with frequency_share the capacity of a segment is c times
    the departures of its pattern in the window."""
    demand = some_demand(points, share=0.4, seed=8)
    plain = assign(network, demand, points, by_trip=True)
    res = assign(network, demand, points, by_trip=True, capacity=80)
    check_capacity(res, plain)
    assert res["segments"]["capacity"].notna().all()
    # every frequency period counts at least the one vehicle it loads
    assert (res["trips"]["capacity"] >= 80 - 1e-9).all()
    sums = res["trips"].groupby(["pattern", "stop_sequence"])["capacity"].sum().to_numpy()
    np.testing.assert_allclose(res["segments"]["capacity"], sums, rtol=1e-12)
    two = assign(network, demand, points, capacity=160.0)
    assert (two["segments"]["load_factor"] == res["segments"]["load_factor"] / 2).all()
    one = assign(network, demand, points, by_trip=True, capacity=80, n_threads=1)
    for k in res:
        pd.testing.assert_frame_equal(one[k], res[k])

    # a table: one route in its direction, the trains by mode; the others without
    r0 = res["routes"].iloc[0]
    table = pd.DataFrame({
        "route_id": [r0["route_id"], None], "direction_id": [r0["direction_id"], None],
        "mode": [None, "rail"], "capacity": [40, 1500],
    })
    tab = assign(network, demand, points, capacity=table)
    check_capacity(tab, assign(network, demand, points))
    seg = tab["segments"]
    own = (seg["route_id"] == r0["route_id"]) & (seg["direction_id"] == r0["direction_id"])
    assert seg.loc[own, "capacity"].notna().all() and seg["capacity"].isna().any()
    assert tab["routes"]["max_load_factor"].isna().any()

    # frequency_share: c times the departures of the window
    fs_plain = assign(network, demand, points, method="frequency_share", time_window=30)
    fs = assign(network, demand, points, method="frequency_share", time_window=30, capacity=80)
    check_capacity(fs, fs_plain)
    lo = 14 * 3600
    dep = window_departures(network, lo, lo + 30 * 60)
    want = 80 * dep.loc[fs["segments"]["pattern"]].to_numpy()
    np.testing.assert_allclose(fs["segments"]["capacity"], want, rtol=1e-12)


def test_capacity_arguments(network, points):
    demand = some_demand(points).iloc[:20]
    r = assign(network, demand, points)["routes"].iloc[0]["route_id"]
    for bad in (0, -1, np.nan, np.inf):
        with pytest.raises(ValueError, match="'capacity'.*positive finite number"):
            assign(network, demand, points, capacity=bad)
    for bad in ("80", True, [80]):
        with pytest.raises(TypeError, match="'capacity'"):
            assign(network, demand, points, capacity=bad)

    def table(**cols):
        return pd.DataFrame(cols)

    cases = [
        (table(route_id=[r], cap=[1]), r"extra elements \{'cap'\}"),
        (table(route_id=[r]), "must include 'capacity'"),
        (table(route_id=pd.Series([], dtype=object), capacity=pd.Series([], dtype=float)),
         "at least 1 row"),
        (table(route_id=[r], capacity=[0]), "row 1 is not"),
        (table(mode=["PLANE"], capacity=[1]), r"'capacity\$mode'.*row 1 is 'PLANE'"),
        (table(route_id=[r], direction_id=[2], capacity=[1]), "0, 1 or missing"),
        (table(route_id=[r], mode=["BUS"], capacity=[1]), "row 1 has both"),
        (table(route_id=[None], capacity=[1]), "row 1 has neither"),
        (table(mode=["BUS"], direction_id=[0], capacity=[1]), "both directions"),
        (table(mode=["BUS", "bus"], capacity=[1, 2]), "row 2 repeats"),
        (table(route_id=[r, r], direction_id=[0, 0], capacity=[1, 2]), "row 2 repeats"),
        (table(route_id=["nowhere"], capacity=[1]),
         "route_id 'nowhere' is not a route of the network"),
    ]
    for cap, msg in cases:
        with pytest.raises(ValueError, match=msg):
            assign(network, demand, points, capacity=cap)
    with pytest.raises(TypeError, match=r"capacity\$capacity"):
        assign(network, demand, points, capacity=table(route_id=[r], capacity=["a"]))


def monday_services(path, date="20190513"):
    """The services of the GTFS zips of a directory that run on a Monday,
    read from calendar.txt and calendar_dates.txt."""
    import zipfile

    running = set()
    for z in Path(path).glob("*.zip"):
        with zipfile.ZipFile(z) as f:
            names = f.namelist()
            if "calendar.txt" in names:
                c = pd.read_csv(f.open("calendar.txt"), dtype={"service_id": str})
                on = (c["monday"] == 1) & (c["start_date"] <= int(date)) & (c["end_date"] >= int(date))
                running |= set(c.loc[on, "service_id"])
            if "calendar_dates.txt" in names:
                c = pd.read_csv(f.open("calendar_dates.txt"), dtype={"service_id": str})
                c = c[c["date"] == int(date)]
                running |= set(c.loc[c["exception_type"] == 1, "service_id"])
                running -= set(c.loc[c["exception_type"] == 2, "service_id"])
    return running


def test_the_load_against_capacity_on_timetables(poa):
    """On a network of timetables, by timetable: the capacity of a segment
    is c times the departures of its pattern from its first stop between
    the first and the last trip with passengers there (those without
    included), counted from the stop times of transit_patterns(); a trip
    is one vehicle."""
    points = poa_points()
    demand = some_demand(points, share=0.15, seed=5)
    kw = dict(departure_datetime=DEPARTURE, time_window=30, max_walk_time=20,
              max_trip_duration=70, n_threads=2)
    plain = peabiru.assign_demand(poa, demand, points, points, by_trip=True, **kw)
    res = peabiru.assign_demand(poa, demand, points, points, by_trip=True, capacity=80, **kw)
    check_capacity(res, plain)
    trips, seg = res["trips"], res["segments"]
    assert (trips["capacity"] == 80).all()
    span = trips.groupby(["pattern", "stop_sequence"])["departure"].agg(["min", "max"])
    t = peabiru.transit_patterns(poa, stop_times=True)
    running = monday_services(os.environ["PEABIRU_POA"])
    st = t["stop_times"].merge(t["trips"][["pattern", "trip_id", "service_id"]])
    st = st[st["service_id"].isin(running)].merge(span.reset_index(), on=["pattern", "stop_sequence"])
    n = st[(st["departure"] >= st["min"]) & (st["departure"] <= st["max"])].groupby(
        ["pattern", "stop_sequence"]).size()
    want = 80 * n.loc[list(zip(seg["pattern"], seg["stop_sequence"]))].to_numpy()
    np.testing.assert_array_equal(seg["capacity"].to_numpy(), want)
    loaded = trips.groupby(["pattern", "stop_sequence"]).size()
    print(f"{len(seg)} segments, {int((n - loaded).sum())} vehicles without passengers counted")
    fs_plain = peabiru.assign_demand(poa, demand, points, points, method="frequency_share", **kw)
    fs = peabiru.assign_demand(poa, demand, points, points, method="frequency_share",
                               capacity=80, **kw)
    check_capacity(fs, fs_plain)
    lo = 14 * 3600
    dep = window_departures(poa, lo, lo + 30 * 60, running)
    np.testing.assert_allclose(
        fs["segments"]["capacity"], 80 * dep.loc[fs["segments"]["pattern"]].to_numpy(), rtol=1e-12)


# --- the capacity as a limit -------------------------------------------------

DENIED = ["denied_boardings", "denied_travellers"]
DENIED_PAIRS = ["denied", "not_served", "extra_time"]


def check_limit(res, plain, cap):
    """What the limit promises: the new columns at the end, no load above
    the capacity of a vehicle of the timetable, the refusals added up the
    same in every table, the trips not served among those refused, and the
    pairs never refused as without the limit."""
    for k in ("segments", "stops", "routes", "trips"):
        if k in plain:
            assert list(res[k].columns) == list(plain[k].columns) + DENIED
    assert list(res["pairs"].columns) == list(plain["pairs"].columns) + DENIED_PAIRS
    seg, stops, routes, pairs = (res[k] for k in ("segments", "stops", "routes", "pairs"))
    total = stops["denied_boardings"].sum()
    for t in ("segments", "routes", "trips"):
        if t in res:
            assert close(res[t]["denied_boardings"].sum(), total)
    assert (seg["denied_boardings"] >= 0).all()
    assert ((seg["load"] > 0) | (seg["denied_boardings"] > 0)).all()
    # each traveller refused counted once: never more than the refusals,
    # zero where they are; over the stops at least the pairs refused
    for t in ("segments", "stops", "routes", "trips"):
        if t in res:
            b, v = res[t]["denied_boardings"], res[t]["denied_travellers"]
            assert (v <= b * (1 + 1e-12) + 1e-12).all()
            assert ((v == 0) == (b == 0)).all()
    assert stops["denied_travellers"].sum() >= pairs["denied"].sum() * (1 - 1e-12)
    if "trips" in res:
        tr = res["trips"]
        timed = tr["frequency_start"].isna()
        assert (tr.loc[timed, "load"] <= cap * (1 + 1e-9)).all()
        assert (tr["load_factor"].dropna() <= 1 + 1e-9).all()
    assert (seg["load_factor"].dropna() <= 1 + 1e-9).all()
    # the vehicles: boardings, alightings and the loads along the patterns
    assert close(stops["boardings"].sum(), stops["alightings"].sum())
    assert close(stops["boardings"].sum(), routes["boardings"].sum())
    np.testing.assert_allclose(
        stops["first_boardings"] + stops["transfers_in"], stops["boardings"], rtol=1e-9)
    tol = 1e-9 * max(1.0, pairs["trips"].sum())
    assert (pairs["not_served"] <= pairs["denied"] + tol).all()
    assert (pairs["denied"] <= pairs["assigned"] + tol).all()
    parts = pairs["assigned"] + pairs["direct"] + pairs["unassigned"]
    np.testing.assert_allclose(parts, pairs["trips"], rtol=1e-12, atol=1e-12)
    served = pairs["assigned"] - pairs["not_served"] > tol
    means = ["travel_time", "rides", "wait_time", "walk_time", "ride_time"]
    assert pairs.loc[served, means + ["extra_time"]].notna().all().all()
    s = pairs[served]
    np.testing.assert_allclose(
        s["wait_time"] + s["walk_time"] + s["ride_time"], s["travel_time"], rtol=1e-9)
    # a trip refused takes no less than without the limit
    assert (s["extra_time"] >= -1e-9).all()
    never = pairs["denied"] == 0
    assert (pairs.loc[never & served, "extra_time"] == 0).all()
    assert (pairs.loc[never, "not_served"] == 0).all()
    cols = ["from_id", "to_id", "trips", "assigned", "direct", "unassigned"] + means
    pd.testing.assert_frame_equal(
        pairs.loc[never, cols], plain["pairs"].loc[never, cols], rtol=1e-9)


def test_the_capacity_as_a_limit(network, points):
    """capacity_limit on the sample with frequencies: a limit that nobody
    reaches gives the tables without it, columns at 0 (the capacity of a
    period counts whole vehicles in both); a small one leaves travellers
    behind, the sums hold, and the threads change nothing."""
    demand = some_demand(points, share=0.4, seed=8)
    plain = assign(network, demand, points, by_trip=True, capacity=80)
    big = assign(network, demand, points, by_trip=True, capacity=1e12, capacity_limit=True)
    huge = assign(network, demand, points, by_trip=True, capacity=1e12)
    for k in ("segments", "stops", "routes", "trips"):
        assert (big[k][DENIED] == 0).all().all()
        pd.testing.assert_frame_equal(big[k].drop(columns=DENIED), huge[k])
    # whole vehicles, with and without the limit: a multiple of the
    # capacity of one
    tr = big["trips"]
    np.testing.assert_allclose(tr["capacity"] / 1e12, np.round(tr["capacity"] / 1e12))
    for t in ("segments", "trips"):
        c = plain[t]["capacity"] / 80
        np.testing.assert_allclose(c, np.round(c), rtol=0, atol=1e-9)
    assert (big["pairs"][["denied", "not_served"]] == 0).all().all()
    pd.testing.assert_frame_equal(big["pairs"].drop(columns=DENIED_PAIRS), huge["pairs"])

    res = assign(network, demand, points, by_trip=True, capacity=5, capacity_limit=True)
    check_limit(res, plain, 5)
    assert res["stops"]["denied_boardings"].sum() > 0
    assert res["pairs"]["not_served"].sum() > 0
    one = assign(network, demand, points, by_trip=True, capacity=5, capacity_limit=True,
                 n_threads=1)
    for k in res:
        pd.testing.assert_frame_equal(one[k], res[k])
    # without by_trip, the same four tables without the fifth
    four = assign(network, demand, points, capacity=5, capacity_limit=True)
    assert list(four) == ["segments", "stops", "routes", "pairs"]
    for k in four:
        pd.testing.assert_frame_equal(four[k], res[k])


def test_the_capacity_as_a_limit_on_timetables(poa):
    """On a network of timetables: one vehicle per trip, none above its
    capacity, and those refused wait for a later one or go another way."""
    points = poa_points()
    demand = some_demand(points, share=0.15, seed=5)
    demand["trips"] *= 20
    kw = dict(departure_datetime=DEPARTURE, time_window=30, max_walk_time=20,
              max_trip_duration=70, n_threads=2, by_trip=True)
    plain = peabiru.assign_demand(poa, demand, points, points, capacity=80, **kw)
    res = peabiru.assign_demand(poa, demand, points, points, capacity=80,
                                capacity_limit=True, **kw)
    check_limit(res, plain, 80)
    assert plain["trips"]["load"].max() > 80
    assert (res["trips"]["load"] <= 80 + 1e-9).all()
    p = res["pairs"]
    hit = p["denied"] > 0
    assert hit.any() and (p.loc[hit & (p["assigned"] > p["not_served"]), "extra_time"] > 0).any()


def test_capacity_limit_arguments(network, points):
    demand = some_demand(points).iloc[:20]
    with pytest.raises(ValueError, match="give 'capacity'"):
        assign(network, demand, points, capacity_limit=True)
    with pytest.raises(ValueError, match="'capacity_limit' is an argument of method"):
        assign(network, demand, points, method="frequency_share", capacity=80,
               capacity_limit=True)
    with pytest.raises((TypeError, ValueError), match="capacity_limit"):
        assign(network, demand, points, capacity=80, capacity_limit="yes")
    plain = assign(network, demand, points, capacity=80, capacity_limit=False)
    assert "denied_boardings" not in plain["stops"]
    assert "denied_travellers" not in plain["stops"]
