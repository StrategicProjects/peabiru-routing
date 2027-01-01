"""An argument that is one value refuses it inside a list, a tuple, an array
or a Series, and names the argument: for Python ``[False]`` is true, and
``[0]`` is no zero. js/tests/single_values.test.mjs has the same rule."""

import datetime as dt
import inspect
import re

import numpy as np
import pandas as pd
import pytest

import peabiru

DEPARTURE = dt.datetime(2019, 5, 13, 14, 0)

# the arguments whose default is one value and that take several too, as
# their documentation says
SEVERAL = {
    "mode", "percentiles", "cutoffs", "avoid", "surface_speeds", "opportunities_colnames",
    "carspeed_scale", "fare_cutoffs", "by", "stops", "via", "pattern",
}


# the arguments of these checks say their own rule
OWN_MESSAGE = {"method", "wait_factor", "capacity", "dwell", "start_date", "end_date"}


def containers(value):
    yield [value]
    yield (value,)
    yield np.array([value])
    yield pd.Series([value])


@pytest.fixture(scope="module")
def named():
    return peabiru.build_network(peabiru.sample_data_path(), n_threads=2, street_names=True,
                                 road_features=True)


@pytest.fixture()
def calls(network, named, points, tmp_path):
    pts = points.iloc[:3].reset_index(drop=True)
    od = (network, pts, pts)
    walk = dict(mode="WALK", departure_datetime=DEPARTURE, max_trip_duration=30)
    demand = pd.DataFrame({"from_id": [pts.id[0]], "to_id": [pts.id[1]], "trips": [1.0]})
    places = dict(demand_colname="population", cutoff=10)
    fares = peabiru.setup_fare_structure(network, 4)
    return {
        "travel_time_matrix": (od, walk),
        "expanded_travel_time_matrix": (od, dict(walk, mode=["WALK", "TRANSIT"])),
        "arrival_travel_time_matrix": (od, dict(mode=["WALK", "TRANSIT"], arrival_datetime=DEPARTURE)),
        "accessibility": (od, dict(walk, opportunities_colnames="jobs", cutoffs=20)),
        "pareto_frontier": (od, dict(walk, fare_structure=fares, fare_cutoffs=[0, 4])),
        "isochrone": ((network, pts), dict(mode="WALK", departure_datetime=DEPARTURE, cutoffs=20)),
        "detailed_itineraries": (od, walk),
        "trip_options": (od, dict(walk, mode=["WALK", "TRANSIT"])),
        "assign_demand": ((network, demand, pts, pts), dict(walk, mode=["WALK", "TRANSIT"])),
        "driving_directions": ((named, pts, pts), {}),
        "match_trace": ((network, pts[["lon", "lat"]]), {}),
        "locate_facilities": (od, dict(places, n_facilities=1)),
        "floating_catchment": (od, dict(places, supply_colname="jobs")),
        "allocate_budget": ((pd.DataFrame({"group": ["a"], "marginal": [3.0]}),), dict(budget=1)),
        "distance_matrix": ((pts, pts), {}),
        "find_snap": ((network, pts), {}),
        "setup_fare_structure": ((network, 4), {}),
        "transit_supply": ((network, "2019-05-13"), {}),
        "transit_vehicles": ((network, "2019-05-13"), {}),
        "transit_patterns": ((network,), {}),
        "street_network_to_sf": ((network,), {}),
        "transit_network_to_sf": ((network,), {}),
        "get_gtfs_errors": ((peabiru.sample_data_path(),), {}),
        "check_transit_availability": ((network,), dict(start_date="2019-05-13", end_date="2019-05-14")),
        "build_network": ((peabiru.sample_data_path(),), dict(n_threads=2)),
        "save_network": ((network, str(tmp_path / "net.peabiru")), {}),
        "add_route": (("N", ["a", "b"], [{"start": "06:00", "end": "09:00", "headway": 600}]),
                      dict(times=[60])),
        "add_stops": (([dict(stop_id="x", lon=0, lat=0)],), {}),
        "scale_frequency": (("x", 2), {}),
        "adjust_speed": (("x", 2), {}),
        "remove_trips": ((["x"],), {}),
    }


# values that are no default but that the functions take
GIVEN = {
    "base_fare": 4, "max_trip_duration": 30, "max_walk_time": 10, "max_bike_time": 10,
    "max_car_time": 10, "max_fare": 5.0, "n_threads": 2, "departure_datetime": DEPARTURE,
    "arrival_datetime": DEPARTURE, "percentile": 50, "capacity": "capacity", "seed": 7,
    "cutoff": 10, "n_facilities": 1, "budget": 1, "demand_colname": "population",
    "supply_colname": "jobs", "decay_value": 10, "mode_egress": "WALK", "unreachable_time": 60,
    "max_distance": 1000.0, "bus_speed": 20.0,
}


@pytest.mark.filterwarnings("ignore")
def test_arguments_of_one_value_refuse_it_inside_a_container(calls):
    tried = 0
    for function, (args, given) in calls.items():
        f = getattr(peabiru, function, None)
        assert f is not None, function
        bound = inspect.signature(f).bind_partial(*args).arguments
        for name, p in inspect.signature(f).parameters.items():
            if (function, name) == ("isochrone", "max_trip_duration"):
                continue  # not used: the last cutoff is the limit
            if name in SEVERAL or name in bound and name != "base_fare":
                continue
            value = GIVEN.get(name, given.get(name, p.default))
            if not isinstance(value, (bool, int, float, str, dt.datetime)):
                continue
            call = dict(inspect.signature(f).bind_partial(*args).arguments)
            call.update(given)
            for held in containers(value):
                with pytest.raises((TypeError, ValueError)) as e:
                    f(**{**call, name: held})
                # some say what they take instead: "Must be of type 'number'"
                assert re.search(f"['`]{name}['`]", str(e.value)), (function, name, held, str(e.value))
                if name not in OWN_MESSAGE:
                    assert f"'{name}' failed: Must be a single " in str(e.value), str(e.value)
            tried += 1
    assert tried > 150


def test_arrays_without_dimensions_are_values(network, points):
    pts = points.iloc[:3].reset_index(drop=True)
    given = dict(mode="WALK", max_trip_duration=30)
    a = peabiru.travel_time_matrix(network, pts, pts, **given)
    b = peabiru.travel_time_matrix(network, pts, pts, mode="WALK", max_trip_duration=np.array(30),
                                   walk_speed=np.array(3.6), verbose=np.bool_(False))
    pd.testing.assert_frame_equal(a, b)


def test_one_false_in_a_list_is_not_true(network, points):
    """Each of these was taken as true."""
    with pytest.raises(TypeError, match="'drop_geometry' failed: Must be a single value"):
        peabiru.detailed_itineraries(network, points.iloc[:1], points.iloc[1:2], mode="WALK",
                                     drop_geometry=[False])
    with pytest.raises(TypeError, match="'breakdown' failed: Must be a single value"):
        peabiru.expanded_travel_time_matrix(network, points.iloc[:1], points.iloc[1:2],
                                            mode=["WALK", "TRANSIT"], departure_datetime=DEPARTURE,
                                            breakdown=np.array([False]))


def test_arguments_of_several_values_take_one_in_a_list(network, points):
    pts = points.iloc[:2].reset_index(drop=True)
    a = peabiru.travel_time_matrix(network, pts, pts, mode=["WALK"], percentiles=[50])
    pd.testing.assert_frame_equal(a, peabiru.travel_time_matrix(network, pts, pts, mode="WALK"))
