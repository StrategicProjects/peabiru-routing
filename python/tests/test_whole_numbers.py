"""The arguments that are counts or whole numbers, with the table of values
that r/tests/testthat/test-whole_numbers.R and js/tests/whole_numbers.test.mjs
try too: one rule in the three packages. A number as close to a whole one as
the square root of the machine epsilon is that whole number, whichever side it
is on; any other value is an error that names the argument."""

import datetime as dt
import math

import numpy as np
import pandas as pd
import pytest

import peabiru
from peabiru import _peabiru
from peabiru._assign import assign_n_threads
from peabiru._checks import assert_count, assert_integerish

REFUSED = [2.5, 2.7, -0.4, None, math.nan, "3", True]
NEAR = 1e-9
# math.inf is no limit for these, and an error for the others
WITHOUT_LIMIT = ("max_walk_time", "max_bike_time", "max_car_time", "n_threads", "max_options")
# None is the default of these, or all the cores
NONE_IS_GIVEN = ("seed", "cutoffs", "decay_value", "n_threads")

DEPARTURE = dt.datetime(2019, 5, 13, 14, 0)
LIMITS = dict(max_walk_time=20, max_bike_time=20, max_car_time=20, max_trip_duration=29,
              max_rides=2, max_lts=3, n_threads=2)
WINDOW = dict(time_window=5)
DRAWS = dict(draws_per_minute=3, seed=7)


class Handed(BaseException):
    """What a function handed the engine, which was not run."""


@pytest.fixture(scope="module")
def named():
    return peabiru.build_network(peabiru.sample_data_path(), n_threads=2, street_names=True)


def cases(network, named):
    pts = peabiru.sample_points().iloc[:3].reset_index(drop=True)
    transit = dict(mode=["WALK", "TRANSIT"], departure_datetime=DEPARTURE, max_trip_duration=30)
    od = (network, pts, pts)
    demand = pd.DataFrame({"from_id": [pts.id[0]], "to_id": [pts.id[1]], "trips": [1.0]})
    fares = peabiru.setup_fare_structure(network, 4)
    places = dict(demand_colname="population", cutoff=10)
    return [
        ("travel_time_matrix", "transit_ttm", od, transit, {**LIMITS, **WINDOW, **DRAWS, "percentiles": 50}),
        ("expanded_travel_time_matrix", "expanded", od, transit, {**LIMITS, **WINDOW, **DRAWS}),
        ("arrival_travel_time_matrix", "expanded", od,
         dict(mode=["WALK", "TRANSIT"], arrival_datetime=DEPARTURE), {**LIMITS, **DRAWS}),
        ("accessibility", "accessibility", od,
         dict(transit, opportunities_colnames="jobs", cutoffs=20, decay_function="linear", decay_value=5),
         {**LIMITS, **WINDOW, **DRAWS, "percentiles": 50, "cutoffs": 20, "decay_value": 10}),
        ("pareto_frontier", "pareto", od, dict(transit, fare_structure=fares, fare_cutoffs=[0, 4]),
         {**LIMITS, **WINDOW, "seed": 7, "percentiles": 50}),
        ("isochrone", "isochrone_polygons", (network, pts),
         dict(mode=["WALK", "TRANSIT"], departure_datetime=DEPARTURE, cutoffs=20),
         {**{k: v for k, v in LIMITS.items() if k != "max_trip_duration"}, **WINDOW, **DRAWS,
          "percentiles": 50, "zoom": 10}),
        ("detailed_itineraries", "itineraries", od, transit, {**LIMITS, **WINDOW, "suboptimal_minutes": 0}),
        ("trip_options", "trip_options_py", od, transit,
         {**LIMITS, **WINDOW, "max_options": 3, "walk_resolution": 2}),
        ("assign_demand", "assign_demand", (network, demand, pts, pts), transit, {**LIMITS, **WINDOW}),
        ("locate_facilities", "locate_facilities", od, places,
         dict(n_facilities=2, percentile=50, max_trip_duration=29, n_threads=2)),
        ("floating_catchment", "floating_catchment", od, dict(places, supply_colname="jobs"),
         dict(percentile=50, max_trip_duration=29)),
        ("allocate_budget", "allocate_budget", (pd.DataFrame({"group": ["a"], "marginal": [3.0]}),), {},
         dict(budget=2)),
        ("street_edges", "street_edge_attributes", (network,), {}, dict(edge_ids=3)),
        ("transit_supply", "transit_supply", (network, "2019-05-13"), {}, dict(layover=120)),
        ("transit_vehicles", "transit_vehicles", (network, "2019-05-13"), {},
         dict(layover=120, resolution=60)),
        ("driving_directions", "driving_directions", (named, pts, pts),
         dict(departure_datetime=DEPARTURE),
         dict(max_car_time=8, max_trip_duration=9, n_threads=2)),
        ("match_trace", "match_trace", (network, pts[["lon", "lat"]]), {}, dict(n_threads=2)),
    ]


@pytest.mark.filterwarnings("ignore")
def test_whole_number_arguments_are_rounded_when_near_one_and_refused_otherwise(
    network, named, monkeypatch
):
    tried = 0
    for function, engine, args, given, whole in cases(network, named):
        def stub(*a):
            raise Handed(a[1:])

        with monkeypatch.context() as m:
            m.setattr(_peabiru, engine, stub)

            def handed(name, value):
                try:
                    getattr(peabiru, function)(*args, **{**given, name: value})
                except Handed as h:
                    return repr(h.args[0])
                raise AssertionError("the engine was not called")

            for name, n in whole.items():
                expected = handed(name, n)
                for value in (n - NEAR, n + NEAR, float(n), np.int64(n), np.float64(n)):
                    assert handed(name, value) == expected, (function, name, value)
                for value in REFUSED + ([] if name in WITHOUT_LIMIT else [math.inf]):
                    if value is None and (
                        name in NONE_IS_GIVEN
                        or (function, name) == ("isochrone", "percentiles")
                        or name == "max_trip_duration" and "demand_colname" in given
                    ):
                        continue
                    with pytest.raises((ValueError, TypeError), match=name):
                        handed(name, value)
                tried += 1
    assert tried > 80


def test_cutoff_of_an_isochrone(network, points, monkeypatch):
    def limit(cutoff):
        def stub(*a):
            raise Handed(a)

        monkeypatch.setattr(_peabiru, "isochrone_polygons", stub)
        with pytest.raises(Handed) as h:
            peabiru.isochrone(network, points.iloc[:1], mode="WALK", cutoffs=cutoff, seed=1)
        return h.value.args[0][6], h.value.args[0][15]

    # 0.29 * 100 is 28.999999999999996
    assert limit(0.29 * 100) == limit(29) == ([0, 29], 39)
    assert limit(28.5) == ([0, 28.5], 38)


def test_whole_numbers_of_transit_scenarios():
    def route(times=60, dwell=20, headway=600):
        return peabiru.add_route(
            "N", ["a", "b"], [{"start": "06:00", "end": "09:00", "headway": headway}],
            times=[times], dwell=dwell,
        )

    for d in (-NEAR, NEAR):
        assert route(60 + d, 20 + d, 600 + d) == route()
        assert peabiru.scale_frequency("x", 2, pattern=[3 + d, 3]) == peabiru.scale_frequency(
            "x", 2, pattern=3)
    for value in REFUSED + [math.inf]:
        with pytest.raises(ValueError, match="times"):
            route(times=value)
        with pytest.raises(ValueError, match="dwell"):
            route(dwell=value)
        with pytest.raises(ValueError, match="headway"):
            route(headway=value)
        if value is not None:
            with pytest.raises(ValueError, match="pattern"):
                peabiru.scale_frequency("x", 2, pattern=value)


def test_bounds_and_repeats_are_those_of_the_whole_numbers():
    def check(x):
        return assert_integerish(x, "x", lower=1, upper=99, unique=True)

    assert check([1 - NEAR, 99 + NEAR]) == [1, 99]
    with pytest.raises(ValueError, match="duplicated"):
        check([50, 50 + NEAR])
    with pytest.raises(TypeError, match="not close to an integer"):
        check(0.4)
    with pytest.raises(ValueError, match="is not >= 1"):
        check(0)
    assert assert_count(1 - NEAR, "x", positive=True) == 1
    with pytest.raises(ValueError, match="Must be >= 1"):
        assert_count(NEAR, "x", positive=True)
    assert assign_n_threads(1 - NEAR) == 1


def test_percentile_of_the_location_functions_has_the_bounds_of_percentiles(points):
    table = pd.DataFrame({"from_id": ["a"], "to_id": ["b"], "travel_time_p100": [3]})
    with pytest.raises(ValueError, match="'percentile' failed: Element 1 is not <= 99"):
        peabiru.floating_catchment(
            None, demand=pd.DataFrame({"id": ["a"], "n": [1]}), supply=pd.DataFrame({"id": ["b"], "n": [1]}),
            demand_colname="n", supply_colname="n", cutoff=10, percentile=100, travel_times=table,
        )
