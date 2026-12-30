"""Saving a network to a file, reading it back, and pickling it."""

import multiprocessing
import os
import pickle
import shutil

import pandas as pd
import pytest

import peabiru

from conftest import DEPARTURE

HILLS = os.path.join(os.path.dirname(__file__), "data", "spo_hills.tif")


@pytest.fixture(scope="module")
def saved(network, tmp_path_factory):
    path = tmp_path_factory.mktemp("saved") / "spo.network"
    assert peabiru.save_network(network, path) == str(path)
    return str(path)


def _transit(net, points):
    return peabiru.travel_time_matrix(
        net, points, points, mode=["WALK", "TRANSIT"], departure_datetime=DEPARTURE,
        time_window=20, percentiles=[25, 50, 75], draws_per_minute=2, seed=7, n_threads=2,
    )


def test_a_saved_network_is_read_back_with_the_same_fields(network, saved):
    assert os.path.getsize(saved) > 100_000
    loaded = peabiru.load_network(saved)
    assert isinstance(loaded, peabiru.Network)
    assert loaded.data_path == network.data_path
    assert loaded.elevation == network.elevation
    assert loaded.has_tif == network.has_tif
    assert loaded.info() == network.info()
    assert repr(loaded) == repr(network)
    # a path object, and a home directory
    assert peabiru.load_network(os.path.join(os.path.dirname(saved), "spo.network")).info() == network.info()
    import pathlib

    assert peabiru.load_network(pathlib.Path(saved)).info() == network.info()


def test_a_network_read_back_routes_as_the_one_saved(network, saved, points):
    loaded = peabiru.load_network(saved)
    for mode in ["WALK", "BICYCLE", "CAR"]:
        pd.testing.assert_frame_equal(
            peabiru.travel_time_matrix(loaded, points, points, mode=mode, n_threads=2),
            peabiru.travel_time_matrix(network, points, points, mode=mode, n_threads=2),
        )
    pd.testing.assert_frame_equal(_transit(loaded, points), _transit(network, points))

    def expanded(net):
        return peabiru.expanded_travel_time_matrix(
            net, points.head(10), points, mode=["WALK", "TRANSIT"],
            departure_datetime=DEPARTURE, time_window=5, breakdown=True,
            draws_per_minute=1, seed=7, n_threads=2,
        )

    pd.testing.assert_frame_equal(expanded(loaded), expanded(network))
    pd.testing.assert_frame_equal(
        peabiru.find_snap(loaded, points), peabiru.find_snap(network, points)
    )


def test_saving_twice_and_saving_what_was_read_give_the_same_file(network, saved, tmp_path):
    with open(saved, "rb") as f:
        data = f.read()
    peabiru.save_network(network, tmp_path / "again.network")
    assert (tmp_path / "again.network").read_bytes() == data
    peabiru.save_network(peabiru.load_network(saved), tmp_path / "third.network")
    assert (tmp_path / "third.network").read_bytes() == data


def test_an_elevation_model_and_its_raster_survive_the_file(tmp_path, points):
    data = tmp_path / "data"
    data.mkdir()
    for name in ["spo_osm.pbf", "spo_gtfs.zip"]:
        shutil.copy(os.path.join(peabiru.sample_data_path(), name), data)
    shutil.copy(HILLS, data)
    network = peabiru.build_network(data, elevation="MINETTI", n_threads=2)
    path = peabiru.save_network(network, tmp_path / "hills.network")
    loaded = peabiru.load_network(path)
    assert (loaded.elevation, loaded.has_tif) == ("MINETTI", True)
    assert loaded.data_path == network.data_path
    pd.testing.assert_frame_equal(
        peabiru.travel_time_matrix(loaded, points, points, mode="WALK", n_threads=2),
        peabiru.travel_time_matrix(network, points, points, mode="WALK", n_threads=2),
    )


def test_files_that_are_not_a_saved_network_are_refused(saved, tmp_path):
    with open(saved, "rb") as f:
        data = f.read()
    other = tmp_path / "other.network"

    other.write_bytes(data[: len(data) // 2])
    with pytest.raises(ValueError, match="other.network: the saved network is incomplete"):
        peabiru.load_network(other)
    damaged = bytearray(data)
    damaged[len(data) // 3] ^= 0x10
    other.write_bytes(bytes(damaged))
    with pytest.raises(ValueError, match="damaged"):
        peabiru.load_network(other)
    newer = bytearray(data)
    newer[8] = 3
    other.write_bytes(bytes(newer))
    with pytest.raises(
        ValueError,
        match="saved in format 3 by peabiru .* reads formats 1 and 2 only: build the network again",
    ):
        peabiru.load_network(other)
    other.write_text("stop_id,stop_name\n")
    with pytest.raises(ValueError, match="not a saved peabiru network"):
        peabiru.load_network(other)
    with pytest.raises(FileNotFoundError, match="does not exist"):
        peabiru.load_network(tmp_path / "absent.network")
    with pytest.raises(FileNotFoundError, match="does not exist"):
        peabiru.load_network(tmp_path)
    with pytest.raises(TypeError, match="path"):
        peabiru.load_network(1)


def test_save_network_checks_its_arguments(network, tmp_path):
    with pytest.raises(TypeError, match="network"):
        peabiru.save_network("network", tmp_path / "x.network")
    with pytest.raises(TypeError, match="path"):
        peabiru.save_network(network, 1)
    with pytest.raises(IsADirectoryError, match="is a directory"):
        peabiru.save_network(network, tmp_path)
    with pytest.raises(OSError, match="x.network"):
        peabiru.save_network(network, tmp_path / "nowhere" / "x.network")


def test_a_network_is_pickled_with_all_of_it(network, points):
    for protocol in [2, pickle.HIGHEST_PROTOCOL]:
        copy = pickle.loads(pickle.dumps(network, protocol=protocol))
        assert isinstance(copy, peabiru.Network)
        assert (copy.data_path, copy.elevation, copy.has_tif) == (
            network.data_path, network.elevation, network.has_tif,
        )
        assert copy.info() == network.info()
    pd.testing.assert_frame_equal(_transit(copy, points), _transit(network, points))
    with pytest.raises(ValueError, match="not a saved peabiru network"):
        pickle.loads(pickle.dumps(network).replace(b"\x89PEABIRU", b"\x89PEABIRO"))


def _walk_rows(args):
    network, points = args
    ttm = peabiru.travel_time_matrix(network, points, points, mode="WALK", n_threads=1)
    return ttm.to_csv(index=False)


def test_a_network_goes_to_the_workers_of_a_spawned_pool(network, points):
    expected = _walk_rows((network, points))
    with multiprocessing.get_context("spawn").Pool(2) as pool:
        got = pool.map(_walk_rows, [(network, points), (network, points.head(5))])
    assert got[0] == expected
    assert got[1] == _walk_rows((network, points.head(5)))
