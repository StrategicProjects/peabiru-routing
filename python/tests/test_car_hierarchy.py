"""build_network(car_hierarchy=True). That the trips by the hierarchy take
the seconds of the search is tested in the core on thousands of networks;
these check the Python layer."""

import pickle
import shutil

import pandas as pd
import pytest

import peabiru

from conftest import DEPARTURE


@pytest.fixture(scope="module")
def named():
    return peabiru.build_network(peabiru.sample_data_path(), n_threads=2, street_names=True)


@pytest.fixture(scope="module")
def prepared():
    return peabiru.build_network(
        peabiru.sample_data_path(), n_threads=2, street_names=True, car_hierarchy=True
    )


def directions(network, points, **kw):
    return peabiru.driving_directions(
        network, points, points, all_to_all=True, drop_geometry=True, n_threads=2, **kw
    )


def seconds(steps):
    return steps.groupby(["from_id", "to_id"])["duration"].sum()


def test_car_trips_take_the_same_time_by_the_hierarchy(named, prepared, points):
    want = seconds(directions(named, points))
    assert len(want) > 600
    pd.testing.assert_series_equal(seconds(directions(prepared, points)), want)
    # the trips within a limit are the same ones
    short = seconds(directions(named, points, max_trip_duration=5))
    assert len(short) < len(want)
    pd.testing.assert_series_equal(
        seconds(directions(prepared, points, max_trip_duration=5)), short
    )

    def trips(network):
        x = peabiru.detailed_itineraries(
            network, points, points, all_to_all=True, mode="CAR",
            departure_datetime=DEPARTURE, drop_geometry=True, n_threads=2,
        )
        return x.drop(columns=["distance", "total_distance"])

    assert len(trips(named)) > 600
    pd.testing.assert_frame_equal(trips(prepared), trips(named))

    # a call that changes the speeds of cars searches, on both
    pd.testing.assert_frame_equal(
        directions(prepared, points, carspeed_scale=0.5),
        directions(named, points, carspeed_scale=0.5),
    )
    # and so do the matrices
    pd.testing.assert_frame_equal(
        peabiru.travel_time_matrix(prepared, points, points, mode="CAR", n_threads=2),
        peabiru.travel_time_matrix(named, points, points, mode="CAR", n_threads=2),
    )


def test_a_network_says_that_it_has_the_hierarchy(named, prepared):
    assert (named.info()["car_hierarchy"], prepared.info()["car_hierarchy"]) == (False, True)
    assert "edges, with street names and the car hierarchy\n" in repr(prepared)
    assert "hierarchy" not in repr(named)
    only = peabiru.build_network(peabiru.sample_data_path(), n_threads=2, car_hierarchy=True)
    assert "edges, with the car hierarchy\n" in repr(only)
    for value in (None, "yes"):
        with pytest.raises((TypeError, ValueError), match="car_hierarchy"):
            peabiru.build_network(peabiru.sample_data_path(), car_hierarchy=value)


def test_the_hierarchy_is_saved_with_the_network(prepared, points, tmp_path):
    path = tmp_path / "prepared.network"
    peabiru.save_network(prepared, path)
    assert path.read_bytes()[8] == 3
    want = directions(prepared, points)
    for again in (peabiru.load_network(path), pickle.loads(pickle.dumps(prepared))):
        assert again.info() == prepared.info()
        pd.testing.assert_frame_equal(directions(again, points), want)


def test_the_cache_tells_the_hierarchy_apart(tmp_path, capsys):
    data = shutil.copytree(peabiru.sample_data_path(), tmp_path / "spo")

    def said(**kw):
        capsys.readouterr()
        net = peabiru.build_network(data, n_threads=2, verbose=True, cache=True, **kw)
        return capsys.readouterr().err, net.info()["car_hierarchy"]

    assert "there is no cache yet" in said()[0]
    err, has = said(car_hierarchy=True)
    assert "built with other options (now car_hierarchy=true)" in err and has
    err, has = said(car_hierarchy=True)
    assert "from the cache" in err and has
    err, has = said()
    assert "built with other options" in err and not has


def test_a_public_transport_scenario_keeps_it_unless_it_adds_stops(prepared):
    fewer = peabiru.apply_transit_scenario(prepared, peabiru.scale_frequency("CPTM L07", 2))
    assert fewer.info()["car_hierarchy"]
    stop = pd.DataFrame({"stop_id": ["new"], "lon": [-46.6335], "lat": [-23.5505]})
    assert not peabiru.apply_transit_scenario(prepared, peabiru.add_stops(stop)).info()["car_hierarchy"]
