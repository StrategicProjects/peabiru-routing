"""build_network(cache=True): the network kept in data_path and read back."""

import os
import shutil
import subprocess
import sys
import warnings

import pandas as pd
import pytest

import peabiru

from conftest import DEPARTURE

CACHE = "peabiru.network"


@pytest.fixture
def data(tmp_path):
    """A copy of the sample data (the installed sample is never written to)."""
    return shutil.copytree(peabiru.sample_data_path(), tmp_path / "spo")


def _build(path, capsys, **kw):
    """The network and what verbose=True printed."""
    capsys.readouterr()
    net = peabiru.build_network(path, n_threads=2, verbose=True, **kw)
    return net, capsys.readouterr().err


def _touch(path, secs):
    st = os.stat(path)
    os.utime(path, ns=(st.st_atime_ns, st.st_mtime_ns + secs * 1_000_000_000))


def _outputs(net, points):
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        ttm = peabiru.travel_time_matrix(
            net, points, points, mode=["WALK", "TRANSIT"], departure_datetime=DEPARTURE,
            time_window=20, percentiles=[25, 50, 75], draws_per_minute=2, seed=7, n_threads=2,
        )
        its = peabiru.detailed_itineraries(
            net, points.head(5), points.tail(5), mode=["WALK", "TRANSIT"],
            departure_datetime=DEPARTURE, n_threads=2, drop_geometry=True,
        )
        patterns = peabiru.transit_patterns(net)
    return ttm, its, patterns


def test_the_cache_is_made_then_used_with_the_same_results(data, points, capsys):
    first, err = _build(data, capsys, cache=True)
    assert "Not using the cache" in err and "there is no cache yet" in err
    assert "Kept in the cache" in err
    assert sorted(os.listdir(data)) == sorted(os.listdir(peabiru.sample_data_path()) + [CACHE])

    second, err = _build(data, capsys, cache=True)
    assert "from the cache" in err and "Finished building" not in err
    assert second.data_path == first.data_path == os.path.realpath(data)
    assert (second.elevation, second.has_tif) == ("NONE", False)
    assert second.info() == first.info()

    plain = peabiru.build_network(data, n_threads=2)
    expected = _outputs(plain, points)
    for net in (first, second):
        for got, want in zip(_outputs(net, points), expected):
            if isinstance(want, dict):
                assert got.keys() == want.keys()
                for k in want:
                    pd.testing.assert_frame_equal(got[k], want[k])
            else:
                pd.testing.assert_frame_equal(got, want)

    # overwrite=True builds and replaces a valid cache
    _, err = _build(data, capsys, cache=True, overwrite=True)
    assert "a rebuild was asked for" in err
    assert "from the cache" in _build(data, capsys, cache=True)[1]


def test_a_changed_input_or_option_builds_again(data, capsys):
    def reason():
        return _build(data, capsys, cache=True)[1]

    assert "there is no cache yet" in reason()
    assert "from the cache" in reason()
    _touch(data / "spo_osm.pbf", 10)
    assert "the file spo_osm.pbf changed" in reason()
    _touch(data / "spo_gtfs.zip", 10)
    assert "the file spo_gtfs.zip changed" in reason()
    assert "from the cache" in reason()
    shutil.copy(data / "spo_gtfs.zip", data / "other.zip")
    assert "the file other.zip is new" in reason()
    os.remove(data / "other.zip")
    assert "the file other.zip is gone" in reason()
    # a name with "tif" in it turns off the swap of origins and destinations
    (data / "notes_tif.txt").write_text("x")
    assert "built with other options" in reason()
    assert peabiru.build_network(data, n_threads=2, cache=True).has_tif
    os.remove(data / "notes_tif.txt")
    assert "built with other options" in reason()
    assert "from the cache" in reason()


def test_a_cut_short_or_damaged_cache_is_built_again(data, capsys):
    peabiru.build_network(data, n_threads=2, cache=True)
    file = data / CACHE
    whole = file.read_bytes()
    file.write_bytes(whole[: len(whole) // 2])
    assert "the cache could not be read" in _build(data, capsys, cache=True)[1]
    assert file.read_bytes() == whole
    file.write_bytes(b"not a network")
    assert "not a saved network" in _build(data, capsys, cache=True)[1]
    assert "from the cache" in _build(data, capsys, cache=True)[1]


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX permissions")
def test_a_directory_that_cannot_be_written_builds_with_a_warning(data):
    os.chmod(data, 0o555)
    try:
        if os.access(data, os.W_OK):
            pytest.skip("the directory is writable anyway (root)")
        with pytest.warns(UserWarning, match="could not be kept in the cache"):
            net = peabiru.build_network(data, n_threads=2, cache=True)
    finally:
        os.chmod(data, 0o755)
    assert isinstance(net, peabiru.Network)
    assert not (data / CACHE).exists()


def test_cache_false_neither_reads_nor_writes(data, capsys):
    peabiru.build_network(data, n_threads=2)
    assert not (data / CACHE).exists()
    (data / CACHE).write_bytes(b"not a network")
    _, err = _build(data, capsys)
    assert "Finished building" in err and "the cache" not in err
    assert (data / CACHE).read_bytes() == b"not a network"
    with pytest.raises((TypeError, ValueError), match="cache"):
        peabiru.build_network(data, cache=None)


def test_two_processes_building_at_once_leave_one_whole_cache(data):
    code = "import peabiru, sys; peabiru.build_network(sys.argv[1], n_threads=1, cache=True)"
    runs = [subprocess.Popen([sys.executable, "-c", code, str(data)]) for _ in range(3)]
    assert all(r.wait() == 0 for r in runs)
    assert sorted(os.listdir(data)) == sorted(os.listdir(peabiru.sample_data_path()) + [CACHE])
    with warnings.catch_warnings():
        warnings.simplefilter("error")
        net = peabiru.build_network(data, n_threads=2, cache=True)
    assert net.info() == peabiru.load_network(data / CACHE).info()
