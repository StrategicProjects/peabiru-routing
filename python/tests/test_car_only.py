"""build_network(car_only=True): car trips as on the whole network, and an
error for everything else."""

import os
import shutil

import pandas as pd
import pytest

import peabiru

from conftest import DEPARTURE


@pytest.fixture(scope="module")
def streets(tmp_path_factory):
    """The sample data without its GTFS feed."""
    path = tmp_path_factory.mktemp("streets")
    shutil.copy(os.path.join(peabiru.sample_data_path(), "spo_osm.pbf"), path)
    return path


@pytest.fixture(scope="module")
def every(streets):
    return peabiru.build_network(streets, n_threads=2, street_names=True, car_hierarchy=True)


@pytest.fixture(scope="module")
def cars(streets):
    return peabiru.build_network(
        streets, n_threads=2, street_names=True, car_hierarchy=True, car_only=True
    )


def test_car_trips_are_those_of_the_whole_network(every, cars, points, tmp_path):
    def directions(network):
        return peabiru.driving_directions(
            network, points, points, all_to_all=True, drop_geometry=True, n_threads=2
        )

    want = directions(every)
    assert len(want) > 600
    path = peabiru.save_network(cars, tmp_path / "cars.network", mappable=True)
    for network in (cars, peabiru.load_network(path)):
        assert network.info()["edges"] < every.info()["edges"]
        pd.testing.assert_frame_equal(directions(network), want)
        pd.testing.assert_frame_equal(
            peabiru.travel_time_matrix(network, points, points, mode="CAR", n_threads=2),
            peabiru.travel_time_matrix(every, points, points, mode="CAR", n_threads=2),
        )
        pd.testing.assert_frame_equal(
            peabiru.find_snap(network, points, mode="CAR"),
            peabiru.find_snap(every, points, mode="CAR"),
        )


def test_a_network_says_that_it_is_for_cars_alone(every, cars, tmp_path):
    assert (every.info()["car_only"], cars.info()["car_only"]) == (False, True)
    assert "edges, for cars alone, with street names and the car hierarchy\n" in repr(cars)
    assert "transit:   none (built for cars alone)" in repr(cars)
    assert "cars alone" not in repr(every)
    for mappable in (False, True):
        path = peabiru.save_network(cars, tmp_path / "cars.network", mappable=mappable)
        peabiru.verify_network(path)
        loaded = peabiru.load_network(path)
        assert (loaded.info(), repr(loaded)) == (cars.info(), repr(cars))


def test_other_modes_are_an_error(cars, points):
    few = points.head(3)
    for mode in ("WALK", "BICYCLE"):
        for call in (
            lambda: peabiru.travel_time_matrix(cars, few, few, mode=mode),
            lambda: peabiru.accessibility(
                cars, few, few, opportunities_colnames="schools", mode=mode, cutoffs=30
            ),
            lambda: peabiru.isochrone(cars, few, mode=mode, cutoffs=[10]),
            lambda: peabiru.isochrone(cars, few, mode=mode, cutoffs=[10], polygon_output=False),
            lambda: peabiru.detailed_itineraries(cars, few, few, mode=mode),
            lambda: peabiru.trip_options(cars, few, few, mode=mode, departure_datetime=DEPARTURE),
            lambda: peabiru.find_snap(cars, few, mode=mode),
        ):
            with pytest.raises(ValueError, match=f"no streets for {mode}: it was built for cars alone"):
                call()
    for mode in (["WALK", "TRANSIT"], ["CAR", "TRANSIT"]):
        when = {"mode": mode, "departure_datetime": DEPARTURE}
        for call in (
            lambda: peabiru.travel_time_matrix(cars, few, few, **when),
            lambda: peabiru.accessibility(
                cars, few, few, opportunities_colnames="schools", cutoffs=30, **when
            ),
            lambda: peabiru.isochrone(cars, few, cutoffs=[10], **when),
            lambda: peabiru.isochrone(cars, few, cutoffs=[10], polygon_output=False, **when),
            lambda: peabiru.expanded_travel_time_matrix(cars, few, few, **when),
            lambda: peabiru.arrival_travel_time_matrix(
                cars, few, few, mode=mode, arrival_datetime=DEPARTURE
            ),
            lambda: peabiru.detailed_itineraries(cars, few, few, **when),
            lambda: peabiru.trip_options(cars, few, few, **when),
        ):
            with pytest.raises(ValueError, match="no public transport: it was built for cars alone"):
                call()
    with pytest.raises(ValueError, match="no public transport: it was built for cars alone"):
        peabiru.apply_transit_scenario(cars, peabiru.scale_frequency("CPTM L07", 2))


def test_building_one_checks_the_data_and_the_argument(streets):
    with pytest.raises(RuntimeError, match=r"spo_gtfs.zip: a network for cars alone \(car_only\)"):
        peabiru.build_network(peabiru.sample_data_path(), car_only=True)
    for value in (None, "yes"):
        with pytest.raises((TypeError, ValueError), match="car_only"):
            peabiru.build_network(streets, car_only=value)


def test_the_cache_tells_it_apart(streets, tmp_path, capsys):
    data = shutil.copytree(streets, tmp_path / "streets")

    def said(**kw):
        capsys.readouterr()
        net = peabiru.build_network(data, n_threads=2, verbose=True, cache=True, **kw)
        return capsys.readouterr().err, net.info()["car_only"]

    assert "there is no cache yet" in said()[0]
    err, only = said(car_only=True)
    assert "built with other options (now car_only=true)" in err and only
    # in a format that is read whole
    assert (data / "peabiru.network").read_bytes()[8] == 3
    err, only = said(car_only=True)
    assert "from the cache" in err and only
    err, only = said()
    assert "built with other options" in err and not only
