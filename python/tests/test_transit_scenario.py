"""apply_transit_scenario(): the modifications, the new network and what
the other functions give on it."""

import pickle

import numpy as np
import pandas as pd
import pytest

import peabiru

DATE = "2019-05-13"


def mods():
    return [
        peabiru.scale_frequency("CPTM L07", 2, start="06:00", end="10:00"),
        peabiru.adjust_speed("CPTM L10", 1.2),
        peabiru.remove_trips("CPTM L11", direction_id=1),
    ]


def same_tables(a, b):
    assert a.keys() == b.keys()
    for name in a:
        pd.testing.assert_frame_equal(a[name], b[name])


def test_constructors_describe_a_modification():
    m = peabiru.scale_frequency(["A", "B", "A"], 2, direction_id=1, pattern=[3, 4],
                                trip_id="t1", start="06:00", end="25:30:15")
    assert isinstance(m, peabiru.TransitModification)
    assert m == peabiru.TransitModification(
        "scale_frequency", ("A", "B"), 1, (3, 4), ("t1",), 21600, 91815, 2.0, None, None)
    assert peabiru.remove_trips("A").type == "remove_trips"
    assert peabiru.remove_trips("A").factor is None
    assert peabiru.remove_trips("A", pattern=np.int64(3)).pattern == (3,)
    s = peabiru.adjust_speed("A", 1.5, from_stop_id="f:1", to_stop_id="f:9")
    assert (s.type, s.factor, s.from_stop_id, s.to_stop_id) == ("adjust_speed", 1.5, "f:1", "f:9")
    with pytest.raises(Exception):
        m.factor = 3  # frozen

    bad = [
        (lambda: peabiru.scale_frequency([], 2), "route_id"),
        (lambda: peabiru.scale_frequency(7, 2), "route_id"),
        (lambda: peabiru.scale_frequency([""], 2), "route_id"),
        (lambda: peabiru.scale_frequency("A", 0), "positive"),
        (lambda: peabiru.scale_frequency("A", float("inf")), "positive"),
        (lambda: peabiru.scale_frequency("A", "2"), "positive"),
        (lambda: peabiru.scale_frequency("A", True), "positive"),
        (lambda: peabiru.adjust_speed("A", -1), "positive"),
        (lambda: peabiru.remove_trips("A", direction_id=2), "direction_id"),
        (lambda: peabiru.remove_trips("A", pattern=-1), "pattern"),
        (lambda: peabiru.remove_trips("A", pattern=1.5), "pattern"),
        (lambda: peabiru.remove_trips("A", pattern=[]), "pattern"),
        (lambda: peabiru.remove_trips("A", trip_id=3), "trip_id"),
        (lambda: peabiru.remove_trips("A", start="6h"), "time of day"),
        (lambda: peabiru.remove_trips("A", end=3600), "time of day"),
        (lambda: peabiru.remove_trips("A", start="09:00", end="09:00"), "before"),
        (lambda: peabiru.adjust_speed("A", 2, from_stop_id="f:1"), "together"),
        (lambda: peabiru.adjust_speed("A", 2, from_stop_id=1, to_stop_id="f:2"), "from_stop_id"),
    ]
    for call, text in bad:
        with pytest.raises(ValueError, match=text):
            call()


def test_scenario_is_a_new_network_and_the_original_stays(network):
    before = peabiru.transit_patterns(network, stop_times=True)
    supply_before = peabiru.transit_supply(network, DATE)
    sc = peabiru.apply_transit_scenario(network, mods())
    assert isinstance(sc, peabiru.Network) and sc is not network
    assert (sc.data_path, sc.elevation, sc.has_tif) == (
        network.data_path, network.elevation, network.has_tif)
    same_tables(peabiru.transit_patterns(network, stop_times=True), before)
    pd.testing.assert_frame_equal(peabiru.transit_supply(network, DATE), supply_before)
    assert len(peabiru.transit_scenario_summary(network)) == 0

    s = peabiru.transit_scenario_summary(sc)
    assert list(s.columns) == [
        "modification", "type", "route_id", "factor", "patterns", "trips_before",
        "trips_after", "departures_before", "departures_after"]
    assert list(peabiru.transit_scenario_summary(network).columns) == list(s.columns)
    assert [str(t) for t in s.dtypes] == [
        "int32", "object", "object", "float64", "int32", "int32", "int32", "int64", "int64"]
    assert list(s.modification) == [1, 2, 3]
    assert list(s.type) == ["scale_frequency", "adjust_speed", "remove_trips"]
    assert list(s.route_id) == ["CPTM L07", "CPTM L10", "CPTM L11"]
    assert list(s.factor[:2]) == [2.0, 1.2] and np.isnan(s.factor[2])
    assert list(s.patterns) == [2, 2, 1]
    assert s.departures_after[0] > s.departures_before[0]
    assert s.departures_after[1] == s.departures_before[1]
    assert s.departures_after[2] == 0

    after = peabiru.transit_supply(sc, DATE)

    def row(x, route, direction):
        return x[(x.route_id == route) & (x.direction_id == direction)].reset_index(drop=True)

    more = int(row(after, "CPTM L07", 0).trips[0] - row(supply_before, "CPTM L07", 0).trips[0])
    assert more > 0 and 2 * more == s.departures_after[0] - s.departures_before[0]
    assert row(after, "CPTM L10", 0).running_time_median[0] == pytest.approx(
        row(supply_before, "CPTM L10", 0).running_time_median[0] / 1.2)
    assert len(row(after, "CPTM L11", 1)) == 0
    own = [c for c in after.columns if c not in ("cycle_time", "vehicles", "cycle_assumed")]
    pd.testing.assert_frame_equal(row(after, "CPTM L11", 0)[own],
                                  row(supply_before, "CPTM L11", 0)[own])
    others = lambda x: x[~x.route_id.isin(s.route_id)].reset_index(drop=True)  # noqa: E731
    pd.testing.assert_frame_equal(others(after), others(supply_before))
    now = peabiru.transit_patterns(sc)["patterns"]
    cols = ["pattern", "route_id", "mode", "n_stops"]
    pd.testing.assert_frame_equal(now[cols], before["patterns"][cols])
    assert list(now.route_id[now.n_trips == 0]) == ["CPTM L11"]
    assert now.direction_id[now.n_trips == 0].isna().all()


def test_scenario_routes(network, points, departure):
    def ttm(n):
        return peabiru.travel_time_matrix(
            n, points, points, mode=["WALK", "TRANSIT"], departure_datetime=departure,
            time_window=30, percentiles=[25, 50, 75], draws_per_minute=2, seed=5, n_threads=2)

    base = ttm(network)
    same = peabiru.apply_transit_scenario(
        network, [peabiru.scale_frequency("CPTM L07", 1), peabiru.adjust_speed("CPTM L10", 1)])
    pd.testing.assert_frame_equal(ttm(same), base)
    same_tables(peabiru.transit_patterns(same, stop_times=True),
                peabiru.transit_patterns(network, stop_times=True))
    assert peabiru.apply_transit_scenario(network, []) is network

    routes = list(dict.fromkeys(peabiru.transit_patterns(network)["patterns"].route_id))
    fast = peabiru.apply_transit_scenario(network, peabiru.adjust_speed(routes, 2))
    quick = ttm(fast)
    pd.testing.assert_frame_equal(ttm(network), base)
    both = base.merge(quick, on=["from_id", "to_id"])
    assert (both.travel_time_p50_y <= both.travel_time_p50_x).all()
    assert (both.travel_time_p50_y < both.travel_time_p50_x).any()

    none = peabiru.apply_transit_scenario(network, peabiru.remove_trips(routes))
    walk = peabiru.travel_time_matrix(network, points, points, mode="WALK", n_threads=2)
    gone = peabiru.travel_time_matrix(none, points, points, mode=["WALK", "TRANSIT"],
                                      departure_datetime=departure, n_threads=2)
    both = walk.merge(gone, on=["from_id", "to_id"])
    assert len(both) == len(gone)
    assert (both.travel_time_p50_x == both.travel_time_p50_y).all()

    od = points.iloc[:6]
    with pytest.warns(peabiru.ExpectedWaitWarning):
        it = peabiru.detailed_itineraries(
            fast, od, od.iloc[::-1], mode=["WALK", "TRANSIT"], departure_datetime=departure,
            drop_geometry=True, n_threads=2)
    assert len(it) > 0
    op = peabiru.trip_options(fast, od, od.iloc[::-1], departure_datetime=departure, n_threads=2)
    assert len(op.options) > 0


def test_scenarios_chain_and_are_saved(network, tmp_path):
    m = mods()
    at_once = peabiru.apply_transit_scenario(network, m)
    steps = peabiru.apply_transit_scenario(peabiru.apply_transit_scenario(network, m[:2]), m[2])
    summary = peabiru.transit_scenario_summary(at_once)
    pd.testing.assert_frame_equal(peabiru.transit_scenario_summary(steps), summary)
    tables = peabiru.transit_patterns(at_once, stop_times=True)
    same_tables(peabiru.transit_patterns(steps, stop_times=True), tables)

    path = peabiru.save_network(at_once, tmp_path / "scenario.network")
    for copy in (peabiru.load_network(path), pickle.loads(pickle.dumps(at_once))):
        pd.testing.assert_frame_equal(peabiru.transit_scenario_summary(copy), summary)
        same_tables(peabiru.transit_patterns(copy, stop_times=True), tables)
        pd.testing.assert_frame_equal(peabiru.transit_supply(copy, DATE),
                                      peabiru.transit_supply(at_once, DATE))
        assert copy.data_path == network.data_path


def test_apply_transit_scenario_refuses_what_it_cannot_apply(network):
    with pytest.raises(TypeError, match="peabiru.Network"):
        peabiru.apply_transit_scenario(None, peabiru.remove_trips("CPTM L07"))
    with pytest.raises(TypeError, match="peabiru.Network"):
        peabiru.transit_scenario_summary(None)
    for bad in ("CPTM L07", [peabiru.remove_trips("CPTM L07"), 3], {"type": "remove_trips"}):
        with pytest.raises(ValueError, match="sequence of modifications"):
            peabiru.apply_transit_scenario(network, bad)
    with pytest.raises(ValueError, match=r"modification 1 \(remove_trips\): the network has no "
                                         "route with the route_id 'nope'"):
        peabiru.apply_transit_scenario(network, peabiru.remove_trips("nope"))
    with pytest.raises(ValueError, match=r"modification 2 \(remove_trips\)"):
        peabiru.apply_transit_scenario(network, [
            peabiru.adjust_speed("CPTM L07", 2), peabiru.remove_trips("CPTM L07", pattern=0)])
    with pytest.raises(ValueError, match="trip_id"):
        peabiru.apply_transit_scenario(network, peabiru.remove_trips("CPTM L07", trip_id="nope"))
    with pytest.raises(ValueError, match="from 03:00:00 to 03:10:00"):
        peabiru.apply_transit_scenario(
            network, peabiru.remove_trips("CPTM L07", start="03:00", end="03:10"))
    with pytest.raises(ValueError, match="stop"):
        peabiru.apply_transit_scenario(
            network, peabiru.adjust_speed("CPTM L07", 2, from_stop_id="x:1", to_stop_id="x:2"))
