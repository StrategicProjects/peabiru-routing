"""build_network(road_features, surface_speeds) and ``avoid``. The ways are the
core's, tested there; these check the Python layer, and that the tables are
those of the command line: the files river_*.csv and river_directions.jsonl
are what it writes (the test road_features_the_packages_compare_with of
crates/peabiru-cli keeps them so, here and in the other packages) for
river_osm.pbf, which tools/river_sample.py makes."""

import math
import shutil
from pathlib import Path

import pandas as pd
import pytest

import peabiru

from conftest import DEPARTURE

DATA = Path(__file__).parent / "data"
ALL = ["toll", "ferry", "unpaved"]
ROAD = ["toll_distance", "ferry_distance", "unpaved_distance", "not_avoided"]


@pytest.fixture(scope="module")
def river(tmp_path_factory):
    path = tmp_path_factory.mktemp("river")
    shutil.copy(DATA / "river_osm.pbf", path)

    def build(road_features=True, **options):
        return peabiru.build_network(path, n_threads=2, road_features=road_features, **options)

    return build


@pytest.fixture(scope="module")
def marked(river):
    return river(street_names=True)


@pytest.fixture(scope="module")
def places():
    return pd.read_csv(DATA / "river_points.csv")


@pytest.fixture(scope="module")
def steps(marked, places):
    def call(network=marked, **options):
        options = {"drop_geometry": True, "n_threads": 2, **options}
        return peabiru.driving_directions(network, places, places, all_to_all=True, **options)

    return call


@pytest.fixture(scope="module")
def trips(marked, places):
    def call(network=marked, **options):
        options = {"mode": "CAR", "departure_datetime": DEPARTURE, "drop_geometry": True,
                   "n_threads": 2, **options}
        return peabiru.detailed_itineraries(network, places, places, all_to_all=True, **options)

    return call


def assert_as_written(x, name):
    """The table of the command line, with the dtypes of ``x``."""
    want = pd.read_csv(DATA / name, dtype=str, keep_default_na=False)[list(x.columns)]
    for column in x.columns:
        if str(x[column].dtype) == "object":
            if column not in ("not_avoided", "route"):
                texts = [v or None for v in want[column]]
                want[column] = pd.Series(texts, dtype=object)
            else:
                want[column] = want[column].astype(object)
        elif str(x[column].dtype) == "Int32":
            want[column] = pd.array([int(v) if v else None for v in want[column]], dtype="Int32")
        else:
            want[column] = want[column].astype(x[column].dtype)
    pd.testing.assert_frame_equal(x, want)


def test_the_directions_are_those_of_the_command_line(steps):
    x = steps(avoid=ALL)
    assert list(x.columns[16:21]) == ["lat", *ROAD]
    assert [str(t) for t in x[ROAD].dtypes] == ["int32"] * 3 + ["object"]
    assert_as_written(x, "river_directions.csv")
    osrm = steps(avoid="toll", format="osrm", drop_geometry=False)
    lines = [f'{{"from_id":"{r.from_id}","to_id":"{r.to_id}","osrm":{r.osrm}}}' for r in osrm.itertuples()]
    assert lines == (DATA / "river_directions.jsonl").read_text(encoding="utf-8").splitlines()
    # the order and repeats do not matter, and nothing is nothing
    for same in (("unpaved", "ferry", "toll", "toll"), set(ALL), pd.Series(ALL)):
        pd.testing.assert_frame_equal(steps(avoid=same), x)
    for none in (None, [], ()):
        pd.testing.assert_frame_equal(steps(avoid=none), steps())
    with_lines = steps(avoid=ALL, drop_geometry=False)
    assert list(with_lines.columns) == [*x.columns, "geometry"]
    pd.testing.assert_frame_equal(pd.DataFrame(with_lines.drop(columns="geometry")), x)


def test_no_trip_has_the_columns_too(marked, places):
    far = pd.DataFrame({"id": ["far"], "lon": [-33.0], "lat": [-8.0]})
    x = peabiru.driving_directions(marked, places.head(1), far, drop_geometry=True)
    assert len(x) == 0 and list(x.columns[17:]) == ROAD
    x = peabiru.detailed_itineraries(marked, places.head(1), far, mode="CAR", drop_geometry=True)
    assert len(x) == 0 and list(x.columns[16:]) == ROAD


def test_the_itineraries_are_those_of_the_command_line(river, trips, marked, places):
    x = trips(avoid=ALL, max_car_time=13)
    assert list(x.columns[15:20]) == ["route", *ROAD]
    assert_as_written(x, "river_itineraries.csv")
    assert set(x["not_avoided"]) == {"", "toll", "toll;ferry"}
    slower = river(surface_speeds={"gravel": 0.5, "rough_paved": 0.4})
    assert_as_written(trips(slower), "river_itineraries_slower.csv")
    # the details of the rides come after
    more = peabiru.detailed_itineraries(
        marked, places.head(1), places.iloc[[1]], mode="CAR", osm_link_ids=True, ride_details=True
    )
    assert list(more.columns[15:21]) == ["route", *ROAD, "trip_id"]


def test_trips_that_are_not_by_car_have_no_such_metres(trips):
    walks = trips(mode="WALK")
    assert len(walks) > 0
    assert [str(t) for t in walks[ROAD].dtypes] == ["Int32"] * 3 + ["object"]
    assert walks[ROAD[:3]].isna().all(axis=None)
    assert (walks["not_avoided"] == "").all()


def test_the_files_of_output_dir_have_the_columns(trips, tmp_path):
    trips(avoid="toll", output_dir=tmp_path)
    one = pd.read_csv(tmp_path / "from_west_to_east.csv")
    assert list(one.columns[15:20]) == ["route", *ROAD]
    assert one["unpaved_distance"][0] > 2000


def test_a_matched_trace_has_the_metres_too(marked):
    over = pd.DataFrame({"lon": [-34 + x * 0.002 for x in (6.5, 8, 10, 12, 14, 16, 17.5)], "lat": -7.992})
    x = peabiru.match_trace(marked, over, output="directions", drop_geometry=True, n_threads=2)
    assert list(x.columns[17:]) == ROAD
    assert x["toll_distance"].sum() > 2000
    assert (x["not_avoided"] == "").all()


def test_street_edges_has_the_surface_and_the_marks(river, marked):
    want = pd.read_csv(DATA / "river_street_edges.csv", dtype=str, keep_default_na=False)
    ids = want["edge_id"].astype(int).tolist()
    x = peabiru.street_edges(marked, ids)
    assert list(x.columns[11:]) == ["length_m", "surface", *ALL]
    assert [str(t) for t in x[["surface", *ALL]].dtypes] == ["object", "bool", "bool", "bool"]
    for column in x.columns:
        if str(x[column].dtype) == "bool":
            assert x[column].map({True: "true", False: "false"}).tolist() == want[column].tolist()
        elif str(x[column].dtype) == "object":
            assert x[column].tolist() == [v or None for v in want[column]]
        else:
            assert x[column].tolist() == want[column].astype(x[column].dtype).tolist()
    by_name = x.set_index("name")[["surface", *ALL]]
    assert by_name.loc["River Bridge"].tolist() == ["paved", True, False, False]
    assert by_name.loc["River Ferry"].tolist() == [None, False, True, False]
    # taken for unpaved, with nothing said of its surface
    assert by_name.loc["Farm Lane"].tolist() == [None, False, False, True]
    # no edge, and the columns all the same
    none = peabiru.street_edges(marked, [])
    assert none.shape == (0, 16) and [str(t) for t in none.dtypes] == [str(t) for t in x.dtypes]
    # they do not need the names
    with pytest.warns(UserWarning, match="without street names"):
        unnamed = peabiru.street_edges(river(), ids)
    pd.testing.assert_frame_equal(unnamed[["surface", *ALL]], x[["surface", *ALL]])
    # and are not there on a network without road features
    plain = peabiru.street_edges(river(road_features=False, street_names=True), [0, 14, 28, 392, 394])
    some = peabiru.street_edges(marked, [0, 14, 28, 392, 394])
    pd.testing.assert_frame_equal(plain, some.drop(columns=["surface", *ALL]))


def test_a_network_without_them_gives_the_tables_it_gave(river, steps, trips):
    plain = river(road_features=False, street_names=True)
    assert plain.info()["road_features"] is False
    assert "road features" not in repr(plain)
    assert not set(ROAD) & set(steps(plain).columns)
    assert not set(ROAD) & set(trips(plain).columns)
    assert not steps(plain, format="osrm", drop_geometry=False)["osrm"].str.contains("classes").any()
    for call in (steps, trips):
        with pytest.raises(ValueError, match=r"build_network\(road_features=True\)"):
            call(plain, avoid="toll")
        call(plain, avoid=[])


def test_avoid_is_checked(steps, trips, network, points):
    for call in (steps, trips):
        with pytest.raises(ValueError, match="'avoid' must be \"toll\", \"ferry\" or \"unpaved\", not \"sand\""):
            call(avoid=["toll", "sand"])
        for bad in (True, 3, [None], ["toll", math.nan]):
            with pytest.raises((TypeError, ValueError), match="avoid"):
                call(avoid=bad)
    for mode in ("WALK", "BICYCLE"):
        with pytest.raises(ValueError, match='mode="CAR" alone'):
            trips(mode=mode, avoid="toll")
    with pytest.raises(ValueError, match='mode="CAR" alone'):
        peabiru.detailed_itineraries(
            network, points.head(1), points.iloc[[1]], mode=["CAR", "TRANSIT"],
            departure_datetime=DEPARTURE, avoid="toll",
        )


@pytest.mark.parametrize("value, message", [
    (None, "surface_speeds"),
    ("yes", "Must be True, False or a dict"),
    (0.5, "Must be True, False or a dict"),
    ({}, "Must be True, False or a dict"),
    ({"stone": 0.5}, "no value named \"stone\": the names are paved, rough_paved"),
    ({"gravel": 5}, "gravel must be a factor above 0 and up to 1, not 5"),
    ({"gravel": math.nan}, "gravel must be a factor"),
    ({"gravel": "much"}, "gravel must be a factor"),
    ({"earth": 0}, "earth must be a factor"),
    ({"gravel": 0.5, "bad": True}, "bad must be a speed above 0"),
    ({"bad": 0}, "bad must be a speed above 0"),
])
def test_surface_speeds_is_checked(river, value, message):
    with pytest.raises((TypeError, ValueError), match=message):
        river(surface_speeds=value)


def test_surface_speeds(river, trips):
    def seconds(x):
        return trips(river(surface_speeds=x))["total_duration"].sum()

    assert seconds({"gravel": 0.5, "bad": math.inf}) == seconds({"gravel": 0.5})
    assert seconds(True) > seconds(False)
    assert seconds({"paved": 0.5}) > seconds(True)
    with pytest.raises((TypeError, ValueError), match="road_features"):
        river(road_features=None)


def test_a_network_says_that_it_has_them(river, marked, trips, tmp_path):
    assert marked.info()["road_features"] is True
    assert "edges, with street names and road features\n" in repr(marked)
    hierarchy = river(street_names=True, car_hierarchy=True)
    assert "edges, with street names, the car hierarchy and road features\n" in repr(hierarchy)
    want = trips(avoid=ALL)["total_duration"]
    for mappable in (False, True):
        path = peabiru.save_network(hierarchy, tmp_path / "river.network", mappable=mappable)
        peabiru.verify_network(path)
        loaded = peabiru.load_network(path)
        assert (loaded.info(), repr(loaded)) == (hierarchy.info(), repr(hierarchy))
        pd.testing.assert_series_equal(trips(loaded, avoid=ALL)["total_duration"], want)


def test_the_cache_tells_the_options_apart(tmp_path, capsys):
    shutil.copy(DATA / "river_osm.pbf", tmp_path)

    def said(**options):
        capsys.readouterr()
        peabiru.build_network(tmp_path, n_threads=2, verbose=True, cache=True, **options)
        return capsys.readouterr().err

    assert "there is no cache yet" in said()
    assert "built with other options" in said(road_features=True)
    assert "from the cache" in said(road_features=True)
    assert "built with other options" in said(road_features=True, surface_speeds=True)
    slower = {"gravel": 0.5}
    assert "built with other options" in said(road_features=True, surface_speeds=slower)
    assert "from the cache" in said(road_features=True, surface_speeds=slower)
    assert "built with other options" in said()
