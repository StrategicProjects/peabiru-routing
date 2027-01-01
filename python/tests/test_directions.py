"""driving_directions(). The maneuvers are the core's, tested there; these
check the Python layer, and that the tables are those of the command line:
the files spo_directions.csv and spo_directions.jsonl are what it writes for
the four pairs below (the test directions_the_packages_compare_with of
crates/peabiru-cli keeps them so, here and in the other packages)."""

import csv
import datetime as dt
import json
from pathlib import Path

import numpy as np
import pandas as pd
import pytest

import peabiru

DATA = Path(__file__).parent / "data"
COLUMNS = ["from_id", "to_id", "step", "type", "modifier", "exit", "name", "ref",
           "destination", "destination_ref", "junction_ref", "distance", "duration",
           "bearing_before", "bearing_after", "lon", "lat"]
DTYPES = (["object"] * 2 + ["int32"] + ["object"] * 2 + ["Int32"] + ["object"] * 5
          + ["int32"] * 2 + ["Int32"] * 2 + ["float64"] * 2)
DEPARTURE = dt.datetime(2019, 5, 13, 14, 0)


@pytest.fixture(scope="module")
def named():
    return peabiru.build_network(peabiru.sample_data_path(), n_threads=2, street_names=True)


@pytest.fixture(scope="module")
def way(named):
    """driving_directions() of the pairs of the files; the last destination
    is far from any street."""
    pts = peabiru.sample_points()[["id", "lon", "lat"]]
    o = pts.iloc[[21, 13, 0, 0]]
    far = pd.DataFrame({"id": ["far"], "lon": [-46.9], "lat": [-23.9]})
    d = pd.concat([pts.iloc[[15, 4, 20]], far])

    def call(network=named, **options):
        options = {"departure_datetime": DEPARTURE, "n_threads": 2, **options}
        return peabiru.driving_directions(network, o, d, **options)

    return call


def written():
    """The rows of the command line's table, as text."""
    with open(DATA / "spo_directions.csv", encoding="utf-8", newline=None) as f:
        return list(csv.DictReader(f))


def as_text(v):
    if v is None or v is pd.NA:
        return ""
    return repr(float(v)) if isinstance(v, (float, np.floating)) else str(v)


def assert_same_as_written(x):
    want = written()
    assert len(x) == len(want)
    for c in COLUMNS:
        theirs = [r[c] for r in want]
        if c in ("lon", "lat"):
            theirs = [repr(float(v)) for v in theirs]
        assert [as_text(v) for v in x[c]] == theirs, c


def test_the_table_is_that_of_the_command_line(way):
    x = way(drop_geometry=True)
    assert type(x) is pd.DataFrame
    assert list(x.columns) == COLUMNS
    assert [str(d) for d in x.dtypes] == DTYPES
    assert_same_as_written(x)
    # the pair without a trip has no rows
    assert "far" not in set(x["to_id"])
    # the same whatever the threads and the departure
    pd.testing.assert_frame_equal(
        way(drop_geometry=True, n_threads=1, departure_datetime=None), x)
    none = way(drop_geometry=True, max_trip_duration=1)
    assert none.shape == (0, 17)
    assert [str(d) for d in none.dtypes] == DTYPES


def test_the_lines_are_those_of_the_command_line(way):
    gpd = pytest.importorskip("geopandas")
    import shapely

    x = way()
    assert isinstance(x, gpd.GeoDataFrame)
    assert list(x.columns) == COLUMNS + ["geometry"]
    assert x.crs == "EPSG:4326"
    assert_same_as_written(x)
    for mine, theirs in zip(x.geometry, written()):
        assert mine.coords[:] == shapely.from_wkt(theirs["geometry"]).coords[:]
    none = way(max_trip_duration=1)
    assert isinstance(none, gpd.GeoDataFrame)
    assert none.shape == (0, 18)


def test_the_osrm_format_is_the_text_of_the_command_line(way):
    x = way(format="osrm")
    assert list(x.columns) == ["from_id", "to_id", "osrm"]
    assert [str(d) for d in x.dtypes] == ["object"] * 3
    mine = [f'{{"from_id":"{o}","to_id":"{d}","osrm":{t}}}' for o, d, t in x.itertuples(index=False)]
    assert mine == (DATA / "spo_directions.jsonl").read_text(encoding="utf-8").splitlines()
    assert json.loads(x["osrm"].iloc[3]) == {
        "code": "NoRoute", "message": "No route found between points"}
    # the defaults, given
    pd.testing.assert_frame_equal(
        way(format="osrm", geometry="polyline6", driving_side="right"), x)
    left = way(format="osrm", driving_side="left")["osrm"].iloc[0]
    assert '"driving_side":"left"' in left
    assert left.replace('"driving_side":"left"', '"driving_side":"right"') == x["osrm"].iloc[0]
    table = way(drop_geometry=True)
    route = json.loads(way(format="osrm", geometry="geojson")["osrm"].iloc[0])["routes"][0]
    assert route["geometry"]["type"] == "LineString"
    first = table[table["to_id"] == x["to_id"].iloc[0]]
    assert [s["maneuver"]["type"] for s in route["legs"][0]["steps"]] == first["type"].tolist()
    assert route["duration"] == first["duration"].sum()
    assert way(format="osrm", geometry="polyline")["osrm"].iloc[0] != x["osrm"].iloc[0]


def test_with_the_way_to_the_streets_the_durations_are_those_of_the_car_itineraries(named):
    pts = peabiru.sample_points()
    options = dict(all_to_all=True, drop_geometry=True, walk_speed=5, n_threads=2)
    x = peabiru.driving_directions(named, pts, pts, **options)
    trips = peabiru.detailed_itineraries(named, pts, pts, mode="CAR", **options)
    pairs = x.groupby(["from_id", "to_id"], sort=False)
    seconds = pairs["duration"].sum()
    assert list(seconds.index) == list(zip(trips["from_id"], trips["to_id"]))
    # an itinerary starts and ends where find_snap() says, on streets with two
    # ways, and the directions on one-way streets too when these are nearer
    snap = peabiru.find_snap(named, pts, mode="CAR").set_index("point_id")

    def usual(ids, rows):
        there = snap.loc[ids]
        return ((np.abs(rows["lon"].to_numpy() - there["snap_lon"].to_numpy()) < 2e-7)
                & (np.abs(rows["lat"].to_numpy() - there["snap_lat"].to_numpy()) < 2e-7))

    same = usual(trips["from_id"], pairs.head(1)) & usual(trips["to_id"], pairs.tail(1))
    assert same.sum() == 25
    # the seconds are those driven; an itinerary has those on foot between the
    # points and the streets too, whole at each end
    walk = np.floor(snap["distance"] / (5 / 3.6))
    walk = walk.loc[trips["from_id"]].to_numpy() + walk.loc[trips["to_id"]].to_numpy()
    assert walk[same].max() == 66
    off = np.abs((seconds.to_numpy() + walk) / 60 - trips["total_duration"].to_numpy())
    assert off[same].max() <= 0.0501
    assert off[~same].max() > 1


def test_limits_and_scenarios(way):
    x = way(drop_geometry=True)
    slow = way(drop_geometry=True, carspeed_scale=0.5)
    assert slow["duration"].sum() > x["duration"].sum()
    short = way(drop_geometry=True, max_car_time=7)
    assert short.groupby("to_id")["duration"].sum().max() <= 7 * 60
    assert short["to_id"].nunique() < x["to_id"].nunique()


def test_the_limits_are_of_the_time_driven_whatever_the_walk_to_the_streets(named):
    pts = peabiru.sample_points()
    pair = ["from_id", "to_id"]

    def all_pairs(f, **options):
        return f(named, pts, pts, all_to_all=True, drop_geometry=True, n_threads=2, **options)

    def pairs(x):
        return set(x[pair].itertuples(index=False, name=None))

    def places(x):
        return x[x["type"] == "arrive"].set_index(pair)[["lon", "lat"]]

    full = all_pairs(peabiru.driving_directions)
    x = full[full.groupby(pair)["duration"].transform("sum") <= 360]
    short = all_pairs(peabiru.driving_directions, max_trip_duration=6)
    in_time = pd.MultiIndex.from_frame(short[pair]).isin(pairs(x))
    pd.testing.assert_frame_equal(
        short[in_time].reset_index(drop=True), x.reset_index(drop=True))
    # the others go to another street than the one-way street of the destination,
    # which they do not reach in time
    others = places(short[~in_time])
    assert (others != places(full).loc[others.index]).any(axis=1).all()
    assert short.groupby(pair)["duration"].sum().max() <= 360
    slow = all_pairs(peabiru.driving_directions, max_car_time=6, walk_speed=0.5)
    pd.testing.assert_frame_equal(slow, short)
    # the itinerary of as long a limit has that walk in it
    trips = all_pairs(
        peabiru.detailed_itineraries, mode="CAR", max_trip_duration=6, walk_speed=0.5)
    assert len(pairs(short) - pairs(trips)) > 50


def test_a_single_point_is_repeated(named):
    pts = peabiru.sample_points()
    with pytest.warns(UserWarning, match="'origins' was expanded"):
        x = peabiru.driving_directions(
            named, pts.iloc[[0]], pts.iloc[[4, 20]], drop_geometry=True, n_threads=2)
    assert x["to_id"].unique().tolist() == pts["id"].iloc[[4, 20]].tolist()
    with pytest.raises(ValueError, match="same number of rows"):
        peabiru.driving_directions(named, pts.iloc[:2], pts.iloc[:3])


def test_a_network_without_street_names_is_an_error(way):
    plain = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    with pytest.raises(ValueError, match=r"built without them.*build_network\(street_names=True\)"):
        way(network=plain)


@pytest.mark.parametrize("options, message", [
    (dict(format="csv"), "'format' must be \"table\" or \"osrm\", not \"csv\""),
    (dict(format=None), "'format'"),
    (dict(format="osrm", geometry="wkt"),
     "'geometry' must be \"polyline6\", \"polyline\" or \"geojson\", not \"wkt\""),
    (dict(format="osrm", driving_side="both"),
     "'driving_side' must be \"right\" or \"left\", not \"both\""),
    (dict(geometry="polyline"), "'geometry' is an argument of format=\"osrm\""),
    (dict(driving_side="right"), "'driving_side' is an argument of format=\"osrm\""),
    (dict(format="osrm", drop_geometry=True), "needs the lines"),
    (dict(drop_geometry=None), "'drop_geometry'"),
    (dict(walk_speed=0), "'walk_speed'"),
    (dict(max_car_time=0), "'max_car_time'"),
    (dict(max_trip_duration=1.5), "'max_trip_duration'"),
    (dict(carspeed_scale=-1), "'carspeed_scale'"),
    (dict(n_threads=0), "'n_threads'"),
    (dict(departure_datetime="now"), "'departure_datetime'"),
])
def test_the_arguments_are_checked(way, options, message):
    with pytest.raises((ValueError, TypeError)) as e:
        way(**options)
    assert message in str(e.value)
