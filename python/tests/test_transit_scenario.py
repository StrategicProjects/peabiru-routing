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
        "modification", "type", "route_id", "factor", "patterns", "stops_added",
        "trips_before", "trips_after", "departures_before", "departures_after"]
    assert list(peabiru.transit_scenario_summary(network).columns) == list(s.columns)
    assert [str(t) for t in s.dtypes] == [
        "int32", "object", "object", "float64", "int32", "int32", "int32", "int32", "int64",
        "int64"]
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


# New stops, new routes and trips sent another way

A, B, C, D = ("spo_gtfs:800016549", "spo_gtfs:800016590", "spo_gtfs:670012731",
              "spo_gtfs:800015053")
HEADWAYS = [{"start": "06:00", "end": "09:00", "headway": 600},
            {"start": "09:00", "end": "20:00", "headway": 1200}]


def lines():
    return [
        peabiru.add_stops(pd.DataFrame({
            "stop_id": ["new:1"], "lat": [-23.54365], "lon": [-46.63264],
            "stop_name": ["New stop"]})),
        peabiru.add_route("N1", [A, "new:1", D], headways=pd.DataFrame(HEADWAYS), speed=20,
                          route_short_name="N1"),
        peabiru.reroute("2002-10", B, C, via=["new:1"], times=[90, 120], dwell=15,
                        start="12:00", end="18:00"),
    ]


def test_constructors_of_stops_routes_and_ways():
    stops, line, way = lines()
    assert (stops.type, stops.route_id) == ("add_stops", ())
    assert stops.stops == (("new:1", -23.54365, -46.63264, "New stop"),)
    assert peabiru.add_stops([{"stop_id": "n", "lat": 1, "lon": 2}]).stops == (
        ("n", 1.0, 2.0, None),)
    assert (line.type, line.route_id, line.stops) == ("add_route", ("N1",), (A, "new:1", D))
    assert line.headways == ((21600, 32400, 600), (32400, 72000, 1200))
    assert (line.speed, line.times, line.dwell, line.mode) == (20.0, None, 0, "BUS")
    assert (line.route_short_name, line.service_id, line.direction_id) == ("N1", None, None)
    assert peabiru.add_route("N", [A, D], HEADWAYS, times=[60]) == peabiru.add_route(
        "N", (A, D), pd.DataFrame(HEADWAYS), times=np.array([60]))
    assert (way.type, way.route_id, way.from_stop_id, way.to_stop_id) == (
        "reroute", ("2002-10",), B, C)
    assert (way.stops, way.times, way.speed, way.dwell) == (("new:1",), (90, 120), None, 15)
    assert (way.start, way.end) == (43200, 64800)
    assert peabiru.reroute("R", "a", "b", speed=30).stops == ()

    route = lambda **k: peabiru.add_route(**{  # noqa: E731
        "route_id": "N", "stops": [A, D], "headways": HEADWAYS, "speed": 20, **k})
    bad = [
        (lambda: peabiru.add_stops([]), "stop_id"),
        (lambda: peabiru.add_stops(pd.DataFrame({"stop_id": ["n"], "lat": [1.0]})), "lon"),
        (lambda: peabiru.add_stops([{"stop_id": 1, "lat": 1, "lon": 2}]), "stop_id"),
        (lambda: peabiru.add_stops([{"stop_id": "n", "lat": 91, "lon": 2}]), "lat"),
        (lambda: peabiru.add_stops([{"stop_id": "n", "lat": 1, "lon": float("nan")}]), "lon"),
        (lambda: peabiru.add_stops([{"stop_id": "n", "lat": 1, "lon": 2}] * 2), "once"),
        (lambda: route(route_id=["N", "M"]), "route_id"),
        (lambda: route(stops=[A]), "at least 2"),
        (lambda: route(stops="A"), "stops"),
        (lambda: route(headways=[]), "headways"),
        (lambda: route(headways=[{"start": "06:00", "end": "07:00"}]), "headway"),
        (lambda: route(headways=[{"start": "07:00", "end": "07:00", "headway": 60}]), "before"),
        (lambda: route(headways=[{"start": "6", "end": "07:00", "headway": 60}]), "time of day"),
        (lambda: route(headways=[{"start": "06:00", "end": "07:00", "headway": 0}]), "above 0"),
        (lambda: route(headways=[{"start": "06:00", "end": "07:00", "headway": 1.5}]), "whole"),
        (lambda: route(speed=None), "one of the two"),
        (lambda: route(times=[60]), "one of the two"),
        (lambda: route(speed=0), "positive"),
        (lambda: route(speed=None, times=[60, 60]), "1, not 2"),
        (lambda: route(speed=None, times=[0]), "above 0"),
        (lambda: route(mode="BOAT"), "mode"),
        (lambda: route(dwell=-1), "dwell"),
        (lambda: route(direction_id=2), "direction_id"),
        (lambda: route(service_id=3), "service_id"),
        (lambda: peabiru.reroute("R", "a", None, speed=20), "to_stop_id"),
        (lambda: peabiru.reroute("R", "a", "b"), "one of the two"),
        (lambda: peabiru.reroute("R", "a", "b", via=["c"], times=[60]), "2, not 1"),
        (lambda: peabiru.reroute("R", "a", "b", via=[1], speed=20), "via"),
        (lambda: peabiru.reroute("R", "a", "b", speed=20, start="09:00", end="08:00"), "before"),
    ]
    for call, text in bad:
        with pytest.raises(ValueError, match=text):
            call()


def test_new_stops_routes_and_ways_on_the_network(network, tmp_path):
    before = peabiru.transit_patterns(network, stop_times=True)
    sc = peabiru.apply_transit_scenario(network, lines())
    same_tables(peabiru.transit_patterns(network, stop_times=True), before)

    s = peabiru.transit_scenario_summary(sc)
    assert list(s.type) == ["add_stops", "add_route", "reroute"]
    assert list(s.route_id) == ["", "N1", "2002-10"]
    assert list(s.stops_added) == [1, 0, 0]
    assert list(s.patterns) == [0, 1, 1]
    assert list(s.departures_before) == [0, 0, 58]
    assert list(s.departures_after) == [0, 51, 58]
    assert s.factor.isna().all()

    t = peabiru.transit_patterns(sc, stop_times=True)
    n = len(before["patterns"])
    assert len(t["patterns"]) == n + 2
    pd.testing.assert_frame_equal(t["patterns"].iloc[:n], before["patterns"])
    new = t["patterns"].iloc[n:]
    assert list(new.route_id) == ["N1", "2002-10"]
    assert list(new["mode"]) == ["BUS", "BUS"]
    assert list(new.n_stops) == [3, 21]
    line = t["pattern_stops"][t["pattern_stops"].pattern == n]
    assert list(line.stop_id) == [A, "new:1", D]
    assert line.shape_dist.iloc[0] == 0 and line.shape_dist.is_monotonic_increasing
    # 20 km/h along the streets
    times = t["stop_times"][t["stop_times"].trip_id == "N1:1"]
    assert list(times.arrival) == list(times.departure)
    assert np.allclose(times.arrival, line.shape_dist * 3.6 / 20, atol=1.5)
    trips = t["trips"].set_index("trip_id")
    assert trips.loc["N1:1", "service_id"] == "peabiru:every_day"
    assert bool(trips.loc["N1:1", "frequency"])
    f = t["frequencies"][t["frequencies"].trip_id == "N1:1"]
    assert list(zip(f.start, f.end, f.headway)) == [(21600, 32400, 600), (32400, 72000, 1200)]
    assert not f.exact_times.any()
    # the trip of 2002-10 from 12:00 to 18:00, by the new stop
    way = t["pattern_stops"][t["pattern_stops"].pattern == n + 1]
    old = before["pattern_stops"][before["pattern_stops"].pattern == 0]
    assert list(way.stop_id) == list(old.stop_id[:3]) + ["new:1"] + list(old.stop_id[5:])
    f = t["frequencies"]
    inside = f[f.trip_id == "2002-10-0:r1"]
    outside = f[f.trip_id == "2002-10-0"]
    assert inside.start.min() == 43200 and inside.end.max() <= 64800
    assert not ((outside.start >= 43200) & (outside.start < 64800)).any()
    assert len(inside) + len(outside) == (before["frequencies"].trip_id == "2002-10-0").sum()
    st = t["stop_times"]
    new_times = st[st.trip_id == "2002-10-0:r1"].reset_index(drop=True)
    old_times = st[st.trip_id == "2002-10-0"].reset_index(drop=True)
    assert list(new_times.arrival[:3]) == list(old_times.arrival[:3])
    leaves = int(old_times.departure[2])
    assert (new_times.arrival[3], new_times.departure[3]) == (leaves + 90, leaves + 105)
    assert new_times.arrival[4] == leaves + 225
    shift = new_times.arrival[4] - old_times.arrival[5]
    assert list(new_times.arrival[4:] - shift) == list(old_times.arrival[5:])

    stops = peabiru.transit_network_to_sf(sc)["stops"]
    assert len(stops) == len(peabiru.transit_network_to_sf(network)["stops"]) + 1
    last = stops.iloc[-1]
    assert (last.stop_id, last.stop_name, bool(last.linked_to_street)) == (
        "new:1", "New stop", True)
    routes = peabiru.transit_network_to_sf(sc)["routes"]
    assert len(routes[routes.route_id == "N1"].geometry.iloc[0].coords) > 3
    supply = peabiru.transit_supply(sc, DATE)
    row = supply[supply.route_id == "N1"].iloc[0]
    assert (row.trips, row.first_departure, row.last_departure) == (51, 21600, 70800)
    assert abs(row.speed_kmh - 20) < 0.1
    days = peabiru.check_transit_availability(sc)
    assert (days.active_services > 0).all()
    assert len(days) == len(peabiru.check_transit_availability(network))

    # the new line is used
    points = pd.DataFrame({"id": ["a", "b"], "lat": [-23.5472, -23.5437],
                           "lon": [-46.6296, -46.6326]})
    it = peabiru.detailed_itineraries(
        sc, points.iloc[:1], points.iloc[1:], mode=["WALK", "TRANSIT"],
        departure_datetime=pd.Timestamp("2019-05-13 07:00"), drop_geometry=True)
    assert "N1" in set(it.route)

    # saved, pickled, and a scenario on it
    path = peabiru.save_network(sc, tmp_path / "lines.network")
    for copy in (peabiru.load_network(path), pickle.loads(pickle.dumps(sc))):
        pd.testing.assert_frame_equal(peabiru.transit_scenario_summary(copy), s)
        same_tables(peabiru.transit_patterns(copy, stop_times=True), t)
    more = peabiru.apply_transit_scenario(sc, peabiru.scale_frequency("N1", 2))
    assert list(peabiru.transit_scenario_summary(more).departures_after)[-1] == 102
    back = peabiru.apply_transit_scenario(sc, peabiru.add_route(
        "N2", [D, "new:1", A], HEADWAYS[:1], times=[200, 300], dwell=30, mode="TRAM",
        direction_id=1, service_id="USD"))
    times = peabiru.transit_patterns(back, stop_times=True)["stop_times"]
    times = times[times.trip_id == "N2:1"]
    assert list(zip(times.arrival, times.departure)) == [(0, 0), (200, 230), (530, 530)]


def test_stops_routes_and_ways_that_cannot_be_applied(network):
    stops, line, way = lines()
    cases = [
        ([line], r"modification 1 \(add_route\): the network has no stop with the stop_id 'new:1'"),
        ([stops, stops], r"modification 2 \(add_stops\): the network already has a stop with "
                         "the stop_id 'new:1'"),
        ([peabiru.add_stops([{"stop_id": "far", "lat": 10.5, "lon": -46.6}])],
         r"modification 1 \(add_stops\): stop 'far' .* has no street that can be walked"),
        ([peabiru.add_route("CPTM L07", [A, D], HEADWAYS, times=[60])],
         "already has a route with the route_id 'CPTM L07'"),
        ([peabiru.add_route("N", [A, D], HEADWAYS + [{"start": "08:00", "end": "10:00",
                                                       "headway": 60}], times=[60])], "overlap"),
        ([peabiru.add_route("N", [A, D], HEADWAYS, times=[60], service_id="nope")],
         "no service with the service_id 'nope'"),
        ([peabiru.reroute("2002-10", C, B, speed=20)],
         "no pattern of the trips selected calls at"),
        ([peabiru.reroute("nope", B, C, speed=20)], "no route with the route_id 'nope'"),
    ]
    for mods, text in cases:
        with pytest.raises(ValueError, match=text):
            peabiru.apply_transit_scenario(network, mods)
