"""save_network(mappable=True), the file load_network() uses where it is,
and verify_network(). That every function gives the same on it is tested in
the core; these check the Python layer."""

import gc
import pickle
import sys

import pandas as pd
import pytest

import peabiru

from conftest import DEPARTURE


@pytest.fixture(scope="module")
def built():
    return peabiru.build_network(
        peabiru.sample_data_path(), n_threads=2, street_names=True, car_hierarchy=True
    )


@pytest.fixture(scope="module")
def whole(built, tmp_path_factory):
    return peabiru.save_network(built, tmp_path_factory.mktemp("whole") / "spo.network")


@pytest.fixture(scope="module")
def mappable(built, tmp_path_factory):
    path = tmp_path_factory.mktemp("mappable") / "spo.network"
    assert peabiru.save_network(built, path, mappable=True) == str(path)
    return str(path)


def bytes_of(path):
    with open(path, "rb") as f:
        return f.read()


def tables(network, points):
    """What a network gives: directions, itineraries, matrices and a match."""
    few = points.head(8)
    out = {
        "directions": peabiru.driving_directions(
            network, few, few, all_to_all=True, drop_geometry=True, n_threads=2
        ),
        "osrm": peabiru.driving_directions(
            network, few.head(3), few.tail(3), format="osrm", n_threads=2
        ),
        "car": peabiru.detailed_itineraries(
            network, few, few, all_to_all=True, mode="CAR", osm_link_ids=True,
            departure_datetime=DEPARTURE, n_threads=2,
        ),
        "transit": peabiru.travel_time_matrix(
            network, points, points, mode=["WALK", "TRANSIT"], departure_datetime=DEPARTURE,
            time_window=5, draws_per_minute=1, seed=7, n_threads=2,
        ),
        "match": peabiru.match_trace(
            network, few.assign(trace_id="t"), radius=1000, drop_geometry=True, n_threads=2
        ),
        "snap": peabiru.find_snap(network, points),
        "streets": pd.DataFrame(peabiru.street_edges(network, list(range(0, 200, 7)))),
    }
    for mode in ("WALK", "BICYCLE", "CAR"):
        out[mode] = peabiru.travel_time_matrix(network, points, points, mode=mode, n_threads=2)
    return out


def same(a, b):
    assert list(a) == list(b)
    for name in a:
        assert len(a[name]) > 0, name
        pd.testing.assert_frame_equal(a[name], b[name], obj=name)


def test_a_network_used_from_its_file_gives_the_same_tables(built, whole, mappable, points):
    assert (bytes_of(whole)[8], bytes_of(mappable)[8]) == (3, 4)
    loaded, mapped = peabiru.load_network(whole), peabiru.load_network(mappable)
    assert mapped.info() == loaded.info() == built.info()
    assert mapped.info()["street_names"] and mapped.info()["car_hierarchy"]
    assert repr(mapped) == repr(built)
    assert mapped.data_path == built.data_path
    want = tables(loaded, points)
    same(tables(mapped, points), want)
    # saved again, either way, and pickled
    assert mapped._core.to_bytes() == bytes_of(whole)
    copy = pickle.loads(pickle.dumps(mapped))
    assert copy.info() == mapped.info()
    same(tables(copy, points), want)


def test_a_network_is_saved_over_the_file_it_uses(built, points, tmp_path):
    path = tmp_path / "own.network"
    peabiru.save_network(built, path, mappable=True)
    data = path.read_bytes()
    mapped = peabiru.load_network(path)
    want = tables(built, points)
    peabiru.save_network(mapped, path, mappable=True)
    assert path.read_bytes() == data
    same(tables(mapped, points), want)
    # and in the other format, which is another file under the same name
    peabiru.save_network(mapped, path)
    assert path.read_bytes()[8] == 3
    same(tables(mapped, points), want)
    same(tables(peabiru.load_network(path), points), want)
    assert [p.name for p in tmp_path.iterdir()] == ["own.network"]


def test_a_scenario_outlives_the_network_it_was_made_from(mappable, points):
    mapped = peabiru.load_network(mappable)
    stop = pd.DataFrame({"stop_id": ["new"], "lon": [-46.6335], "lat": [-23.5505]})
    more = peabiru.apply_transit_scenario(mapped, peabiru.add_stops(stop))
    want = peabiru.travel_time_matrix(more, points, points, mode="WALK", n_threads=2)
    data = bytes_of(mappable)
    del mapped
    gc.collect()
    pd.testing.assert_frame_equal(
        peabiru.travel_time_matrix(more, points, points, mode="WALK", n_threads=2), want
    )
    # never written to
    assert bytes_of(mappable) == data


def test_verify_network_finds_what_is_wrong_with_a_file(network, whole, mappable, tmp_path):
    plain = peabiru.save_network(network, tmp_path / "plain.network")
    for path in (plain, whole, mappable):
        assert peabiru.verify_network(path) is None
    other = tmp_path / "other.network"
    for path in (whole, mappable):
        data = bytes_of(path)
        for at in (200, len(data) // 3, len(data) - 100):
            flipped = bytearray(data)
            flipped[at] ^= 0x10
            other.write_bytes(bytes(flipped))
            with pytest.raises(ValueError, match="other.network: the saved network is (damaged|not consistent)"):
                peabiru.verify_network(other)
        other.write_bytes(data[: len(data) // 2])
        with pytest.raises(ValueError, match="other.network: the saved network is incomplete"):
            peabiru.verify_network(other)
        with pytest.raises(ValueError, match="incomplete"):
            peabiru.load_network(other)
    # what load_network() does not look at: a latitude
    flipped = bytearray(bytes_of(mappable))
    flipped[200] ^= 0x01
    other.write_bytes(bytes(flipped))
    # (on Windows files are not mapped: the file is read whole and checked)
    if sys.platform == "win32":
        with pytest.raises(ValueError, match="damaged"):
            peabiru.load_network(other)
    else:
        peabiru.load_network(other)
    with pytest.raises(ValueError, match="damaged"):
        peabiru.verify_network(other)
    other.write_text("stop_id,stop_name\n")
    with pytest.raises(ValueError, match="not a saved peabiru network"):
        peabiru.verify_network(other)
    for path in (tmp_path / "absent.network", tmp_path):
        with pytest.raises(FileNotFoundError, match="does not exist"):
            peabiru.verify_network(path)
    with pytest.raises(TypeError, match="path"):
        peabiru.verify_network(1)


def test_save_network_checks_mappable(network, tmp_path):
    for value in (None, "yes", [True, False]):
        with pytest.raises((TypeError, ValueError), match="mappable"):
            peabiru.save_network(network, tmp_path / "x.network", mappable=value)
    assert list(tmp_path.iterdir()) == []
