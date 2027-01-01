"""match_trace() and read_trace(). The matching is the core's, tested there;
these check the Python layer, and that the tables are those of the command
line: the files spo_match_*.csv and spo_match.jsonl are what it writes for
the traces of spo_ride.gpx (the test matches_the_packages_compare_with of
crates/peabiru-cli keeps them so, here and in the other packages)."""

import csv
import json
import math
import warnings
from pathlib import Path

import numpy as np
import pandas as pd
import pytest

import peabiru
from peabiru import _matching

DATA = Path(__file__).parent / "data"
RIDE = DATA / "spo_ride.gpx"
LOST = '1 trace\\(s\\) follow no street that a car may use: "far"\\.'
MANEUVER = {"step": "int32", "type": "object", "modifier": "object", "exit": "Int32",
            "name": "object", "ref": "object", "destination": "object",
            "destination_ref": "object", "junction_ref": "object", "distance": "int32",
            "duration": "int32", "bearing_before": "Int32", "bearing_after": "Int32",
            "lon": "float64", "lat": "float64"}
DTYPES = {
    "route": {"trace_id": "object", "stretch": "int32", "matched": "bool",
              "first_point": "int32", "last_point": "int32", "distance": "int32",
              "duration": "Int32", "edge_ids": "object"},
    "points": {"trace_id": "object", "point": "int32", "lon": "float64", "lat": "float64",
               "matched": "bool", "stretch": "int32", "edge_id": "Int32", "osm_id": "Int64",
               "offset": "float64", "distance": "float64", "matched_lon": "float64",
               "matched_lat": "float64"},
    "directions": {"trace_id": "object", "stretch": "int32", **MANEUVER},
}
#: a line along two streets of the sample
TWO = pd.DataFrame({"lon": [-46.62965, -46.63306], "lat": [-23.55601, -23.55597]})


@pytest.fixture(scope="module")
def named():
    return peabiru.build_network(peabiru.sample_data_path(), n_threads=2, street_names=True)


@pytest.fixture(scope="module")
def matched(named):
    """match_trace() of the file; its last trace is far from any street."""

    def call(trace=RIDE, **options):
        with pytest.warns(UserWarning, match=LOST) as w:
            x = peabiru.match_trace(named, trace, **{"n_threads": 2, **options})
        assert w[0].filename == __file__
        return x

    return call


def written(table):
    """The rows of a table of the command line, as text."""
    with open(DATA / f"spo_match_{table}.csv", encoding="utf-8", newline=None) as f:
        return list(csv.DictReader(f))


def as_text(v):
    if v is None or v is pd.NA or (isinstance(v, float) and np.isnan(v)):
        return ""
    if isinstance(v, (bool, np.bool_)):
        return str(v).lower()
    return repr(float(v)) if isinstance(v, (float, np.floating)) else str(v)


def assert_same_as_written(x, table):
    want = written(table)
    assert len(x) == len(want)
    for c, dtype in DTYPES[table].items():
        theirs = [r[c] for r in want]
        if dtype == "float64":
            theirs = [v and repr(float(v)) for v in theirs]
        assert [as_text(v) for v in x[c]] == theirs, c


@pytest.mark.parametrize("table", DTYPES)
def test_the_tables_are_those_of_the_command_line(matched, table):
    x = matched(output=table, drop_geometry=True)
    assert type(x) is pd.DataFrame
    assert {c: str(d) for c, d in x.dtypes.items()} == DTYPES[table]
    assert list(x.columns) == list(DTYPES[table])
    assert_same_as_written(x, table)
    # the same whatever the threads
    pd.testing.assert_frame_equal(matched(output=table, drop_geometry=True, n_threads=1), x)


def test_a_gap_and_a_trace_on_no_street(matched, named):
    x = matched(drop_geometry=True)
    assert x["matched"][x["trace_id"].isin(["2", "far"])].tolist() == [True, False, True, False]
    assert (x["duration"].isna() == ~x["matched"]).all()
    assert ((x["edge_ids"] == "[]") == ~x["matched"]).all()
    # the points have no geometry either way
    points = matched(output="points")
    assert type(points) is pd.DataFrame
    pd.testing.assert_frame_equal(points, matched(output="points", drop_geometry=True))
    # directions of a trace on no street: no rows
    far = pd.DataFrame({"lon": [-46.9, -46.91], "lat": [-23.9, -23.9]})
    with pytest.warns(UserWarning, match='use: "1"'):
        none = peabiru.match_trace(named, far, output="directions", drop_geometry=True)
    assert len(none) == 0
    assert {c: str(d) for c, d in none.dtypes.items()} == DTYPES["directions"]


@pytest.mark.parametrize("table", ["route", "directions"])
def test_the_lines_are_those_of_the_command_line(matched, table):
    gpd = pytest.importorskip("geopandas")
    import shapely

    x = matched(output=table)
    assert isinstance(x, gpd.GeoDataFrame)
    assert list(x.columns) == [*DTYPES[table], "geometry"]
    assert x.crs == "EPSG:4326"
    assert_same_as_written(x, table)
    for mine, theirs in zip(x.geometry, written(table)):
        assert mine.coords[:] == shapely.from_wkt(theirs["geometry"]).coords[:]


def test_the_osrm_format_is_the_text_of_the_command_line(matched):
    def osrm(**options):
        return matched(output="directions", format="osrm", **options)

    x = osrm()
    assert list(x.columns) == ["trace_id", "osrm"]
    mine = [f'{{"trace_id":"{i}","osrm":{t}}}' for i, t in x.itertuples(index=False)]
    assert mine == (DATA / "spo_match.jsonl").read_text(encoding="utf-8").splitlines()
    assert json.loads(x["osrm"].iloc[3]) == {
        "code": "NoMatch", "message": "Could not match the trace."}
    pd.testing.assert_frame_equal(osrm(geometry="polyline6", driving_side="right"), x)
    left = osrm(geometry="geojson", driving_side="left")["osrm"].iloc[0]
    assert '"driving_side":"left"' in left and '"type":"LineString"' in left


def test_read_trace_gives_what_match_trace_takes(matched, tmp_path):
    x = peabiru.read_trace(RIDE)
    assert {c: str(d) for c, d in x.dtypes.items()} == {
        "trace_id": "object", "point": "int32", "lon": "float64", "lat": "float64"}
    want = matched(output="points")
    pd.testing.assert_frame_equal(x, want[list(x.columns)])
    same = matched(drop_geometry=True)
    pd.testing.assert_frame_equal(matched(trace=x, drop_geometry=True), same)
    pd.testing.assert_frame_equal(matched(trace=str(RIDE), drop_geometry=True), same)
    # traces come in the order they first appear, points in that of the rows
    mixed = x.sort_values("point", kind="stable")
    pd.testing.assert_frame_equal(matched(trace=mixed, drop_geometry=True), same)

    path = tmp_path / "ride.csv"
    x.to_csv(path, index=False)
    pd.testing.assert_frame_equal(peabiru.read_trace(path), x)
    # an id is the text of the file, and one alone is "1"
    path.write_text("trace_id,lon,lat\n007,1,2\nNA,3,4\n007,5,6\n")
    assert peabiru.read_trace(path)["trace_id"].tolist() == ["007", "007", "NA"]
    path.write_text("\ufefflat, lon\n2,1\n4,3\n", encoding="utf-8")
    points = peabiru.read_trace(path)
    assert points.values.tolist() == [["1", 1, 1.0, 2.0], ["1", 2, 3.0, 4.0]]

    path = tmp_path / "ride.KML"
    path.write_text("<kml><Placemark><name>a</name><LineString><coordinates>1,2,0 3,4,0"
                    "</coordinates></LineString></Placemark></kml>")
    points = peabiru.read_trace(path)
    assert points.values.tolist() == [["a", 1, 1.0, 2.0], ["a", 2, 3.0, 4.0]]


def test_the_line_of_a_car_itinerary_gives_its_edges_back(named):
    gpd = pytest.importorskip("geopandas")
    import shapely

    pts = peabiru.sample_points()
    trip = peabiru.detailed_itineraries(
        named, pts.iloc[[0]], pts.iloc[[20]], mode="CAR", osm_link_ids=True, n_threads=2)
    line = trip.geometry.iloc[0]
    for trace in (trip, trip.geometry, line, [line], shapely.MultiLineString([line])):
        x = peabiru.match_trace(named, trace, gps_accuracy=5, n_threads=2)
        assert isinstance(x, gpd.GeoDataFrame)
        assert x["edge_ids"].tolist() == trip["edge_id_list"].tolist()
        assert x["trace_id"].tolist() == ["1"]
    with pytest.raises(ValueError, match="'trace' CRS must be WGS 84"):
        peabiru.match_trace(named, trip.to_crs(31983))
    with pytest.raises(ValueError, match="'trace' CRS must be WGS 84"):
        peabiru.match_trace(named, trip.geometry.set_crs(None, allow_override=True))


def ids_of(network, trace):
    x = peabiru.match_trace(network, trace, output="points", n_threads=2)
    return x["trace_id"].unique().tolist()


def test_lines_have_the_ids_of_their_features(network):
    gpd = pytest.importorskip("geopandas")
    from shapely import GeometryCollection, LineString, MultiLineString, Point

    line = LineString(TWO.to_numpy())

    def frame(shapes=(line, line, line), **columns):
        return gpd.GeoDataFrame(columns, geometry=list(shapes), crs="EPSG:4326")

    assert ids_of(network, frame()) == ["1", "2", "3"]
    assert ids_of(network, frame(id=[7, None, 1e5], name="b")) == ["7", "b", "100000"]
    x = frame(trace_id=[None, "x", " "], id=["y", "z", None], name=["p", "q", "r"])
    assert ids_of(network, x) == ["y", "x", "r"]
    # two lines of one feature, and features with none
    several = frame([Point(1, 2), MultiLineString([line, line]), GeometryCollection([line]), None],
                    id=list("pabn"))
    with pytest.warns(UserWarning, match=r"2 geometry\(ies\) of 'trace' other than lines") as w:
        assert ids_of(network, several) == ["a", "a/2", "b"]
    assert w[0].filename == __file__
    for none in (several.iloc[[0]], several.iloc[:0]):
        with pytest.raises(ValueError, match="'trace' has no lines"):
            peabiru.match_trace(network, none)


def geojson(path, *features):
    def feature(f):
        own, properties = f
        return {"type": "Feature", **own, "properties": properties,
                "geometry": {"type": "LineString", "coordinates": [[1, 2], [3, 4, 5]]}}

    path.write_text(json.dumps(
        {"type": "FeatureCollection", "features": [feature(f) for f in features]}))
    return path


def test_a_geojson_file_gives_the_ids_of_the_command_line(tmp_path):
    path = tmp_path / "lines.geojson"
    # as in the test traces_that_are_on_no_street of the command line
    geojson(path, ({}, {"name": "a", "id": " ", "trace_id": "b"}), ({"id": "c"}, {"name": "a"}),
            ({"id": 8}, {"name": "a", "id": 9.0}), ({}, {"name": "a", "id": None}),
            ({}, {"id": 1.5}), ({}, None))
    x = peabiru.read_trace(path)
    assert x["trace_id"].unique().tolist() == ["b", "c", "9", "a", "1.5", "6"]
    assert x[["lon", "lat"]].iloc[:2].to_numpy().tolist() == [[1, 2], [3, 4]]
    # a geometry alone, and others left out
    line = {"type": "LineString", "coordinates": [[1, 2], [3, 4]]}
    point = {"type": "Point", "coordinates": [1, 2]}
    path.write_text(json.dumps({"type": "GeometryCollection", "geometries": [line, point, line]}))
    with pytest.warns(UserWarning, match=r"1 geometry\(ies\) of .*lines.geojson other") as w:
        assert peabiru.read_trace(path)["trace_id"].unique().tolist() == ["1", "1/2"]
    assert w[0].filename == __file__


def test_a_geojson_file_in_another_system_is_converted(tmp_path):
    # TWO in SIRGAS 2000 / UTM zone 23S, by PROJ 9.8.1
    path = tmp_path / "utm.geojson"
    path.write_text(json.dumps({
        "type": "LineString",
        "coordinates": [[333667.479043, 7393982.391736], [333319.317597, 7393982.859061]],
        "crs": {"type": "name", "properties": {"name": "urn:ogc:def:crs:EPSG::31983"}}}))
    x = peabiru.read_trace(path)
    assert abs(x[["lon", "lat"]] - TWO).to_numpy().max() < 1e-7


@pytest.mark.parametrize("name, text, message", [
    ("bad.gpx", "<gpx><trk></gpx>", "bad.gpx: byte 11: </gpx> closes <trk>"),
    ("bad.kml", "<kml/>", "there are no lines"),
    ("bad.kmz", "PK", "unzip it"),
    ("ride.fit", "x", "must be a .gpx, .kml, .geojson, .json or .csv file"),
    ("a.csv", "lon,lat\n1,2\n1,\n", "A coordinate is missing in row 2"),
    ("b.csv", "lon,lat\n1,x\n", 'lat "x" of row 1 is not a number'),
    ("c.csv", "trace_id,lon,lat\n ,1,2\n", "The trace_id is missing in row 1"),
    ("d.csv", "lon,lat\n", "has no points"),
    ("e.csv", "id,lat\n1,2\n", "'lon'"),
    ("f.csv", "", "'lon'"),
    ("g.csv", "lon,lat\n-46,62,-23,55\n", "row 1 has 4 fields and the header 2 fields"),
    ("h.csv", "lon,lat\n1,2\n3\n", "row 2 has 1 field and the header 2 fields"),
    ("i.csv", 'lon,lat\n"1",1,2\n3,4\n', "row 2 has 2 fields and the header 2 fields"),
    ("j.csv", "lon,lat\n1,1,2\n2,3,4\n", "row 1 has 3 fields and the header 2 fields"),
    ("k.csv", "lon,lat,lon\n1,2,3\n", "there are two columns 'lon'"),
    ("a.json", "{", "a.json: byte 2: not JSON"),
    ("b.json", "{}", "not GeoJSON: a geometry of no known type"),
    ("vrt.geojson", "<OGRVRTDataSource><OGRVRTLayer name='a'><SrcDataSource>b.gpkg</SrcDataSource>"
     "</OGRVRTLayer></OGRVRTDataSource>", "vrt.geojson: byte 1: not JSON"),
    ("link.geojson", '{"type":"LineString","coordinates":[[1,2],[3,4]],"crs":{"type":"link",'
     '"properties":{"href":"http://127.0.0.1:9/crs"}}}', "the crs is a link, which is not followed"),
    ("nz.geojson", '{"type":"LineString","coordinates":[[1,2],[3,4]],"crs":{"type":"name",'
     '"properties":{"name":"EPSG:2193"}}}', "the crs is 'EPSG:2193', which is not supported"),
    ("c.json", '{"type":"Topology"}', "a geometry of no known type"),
    ("d.json", '{"type":"LineString","coordinates":[[1,2],[3]]}', "bad coordinates"),
    ("e.json", '{"type":"LineString","coordinates":[["1",2],[3,4]]}', "bad coordinates"),
    ("f.json", '{"type":"LineString"}', "bad coordinates"),
])
def test_files_that_are_no_traces_are_errors(network, tmp_path, name, text, message):
    path = tmp_path / name
    path.write_text(text)
    for call in (peabiru.read_trace, lambda p: peabiru.match_trace(network, p)):
        with pytest.raises(ValueError) as e:
            call(path)
        assert message in str(e.value)


def test_a_file_that_is_not_there(network, tmp_path):
    for name in ("none.gpx", "none.csv", "none.geojson"):
        with pytest.raises(FileNotFoundError, match=name):
            peabiru.read_trace(tmp_path / name)
        with pytest.raises(FileNotFoundError, match=name):
            peabiru.match_trace(network, str(tmp_path / name))
    with pytest.raises(TypeError, match="'path'"):
        peabiru.read_trace(1)


def test_a_network_without_street_names_gives_no_directions(network):
    with pytest.raises(ValueError, match=r"built without them.*build_network\(street_names=True\)"):
        peabiru.match_trace(network, TWO, output="directions")
    assert len(peabiru.match_trace(network, TWO, drop_geometry=True)) == 1


def test_radius_accuracy_and_scenario_are_used(network):
    def match(trace=TWO, **options):
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            return peabiru.match_trace(network, trace, drop_geometry=True, n_threads=2, **options)

    x, slow = match(), match(carspeed_scale=0.5)
    assert slow["duration"].iloc[0] > x["duration"].iloc[0]
    assert slow["edge_ids"].tolist() == x["edge_ids"].tolist()
    aside = TWO.assign(lat=TWO["lat"] + 0.0002)
    assert not match(aside, radius=1, gps_accuracy=1)["matched"].any()
    assert match(aside, radius=60, gps_accuracy=1)["matched"].all()


@pytest.mark.parametrize("options, message", [
    (dict(mode="WALK"), 'mode "WALK" in match_trace() is not supported by peabiru'),
    (dict(mode=["CAR", "WALK"]), "'mode'"),
    (dict(radius=0), "'radius'"),
    (dict(radius=1001), "'radius'"),
    (dict(radius=None), "'radius'"),
    (dict(gps_accuracy=-1), "'gps_accuracy'"),
    (dict(gps_accuracy=1e-200), "Element 1 is not >= 0.01"),
    (dict(gps_accuracy="10"), "'gps_accuracy'"),
    (dict(output="table"), "'output' must be \"route\", \"points\" or \"directions\", not \"table\""),
    (dict(format="csv"), "'format' must be \"table\" or \"osrm\", not \"csv\""),
    (dict(format="osrm"), 'it goes with output="directions", not "route"'),
    (dict(format="osrm", output="points"), 'it goes with output="directions", not "points"'),
    (dict(format="osrm", output="directions", drop_geometry=True), "needs the lines"),
    (dict(geometry="polyline"), "'geometry' is an argument of format=\"osrm\""),
    (dict(driving_side="left"), "'driving_side' is an argument of format=\"osrm\""),
    (dict(drop_geometry=None), "'drop_geometry'"),
    (dict(carspeed_scale=-1), "'carspeed_scale'"),
    (dict(n_threads=0), "'n_threads'"),
    (dict(verbose=None), "'verbose'"),
    (dict(trace=1), "'trace' must be the path of a file"),
    (dict(trace=[]), "'trace' must be the path of a file"),
    (dict(trace=TWO[["lon"]]), "'lat'"),
    (dict(trace=TWO.astype({"lon": str})), "'trace$lon'"),
    (dict(trace=TWO.iloc[:0]), "'trace' has no points"),
    (dict(trace=TWO.assign(lat=[1, None])), "A coordinate is missing in row 2 of 'trace'"),
    (dict(trace=TWO.assign(trace_id=[None, "a"])), "The trace_id is missing in row 1"),
    (dict(trace=TWO.assign(lat=[1, 95])), 'point 2 of trace "1" is not a place in degrees'),
])
def test_the_arguments_are_checked(named, options, message):
    with pytest.raises((ValueError, TypeError, NotImplementedError)) as e:
        peabiru.match_trace(named, **{"trace": TWO, **options})
    assert message in str(e.value)


def test_a_mode_in_any_case_and_ids_that_are_numbers(named):
    x = peabiru.match_trace(named, TWO.assign(trace_id=1e5), mode="car", drop_geometry=True)
    assert x["trace_id"].tolist() == ["100000"]


def test_ids_that_are_numbers_are_told_apart():
    def ids(values, dtype=None):
        n = len(values)
        x = pd.DataFrame({"lon": range(1, n + 1), "lat": 1, "trace_id": pd.Series(values, dtype=dtype)})
        return _matching._assign_trace(x).ids

    big = 2**53 + 1
    for dtype in ("int64", "Int64", object):
        assert ids([7, big, -(2**63) + 1], dtype) == ["7", "9007199254740993", "-9223372036854775807"]
    assert ids([2**64 - 1], "uint64") == ["18446744073709551615"]
    assert ids([1e5, 2.0**53 - 1, 0.5, -0.0]) == ["100000", "9007199254740991", "0.5", "0"]
    with pytest.raises(ValueError, match="the number 9007199254740992, too large to be exact"):
        ids([1, 2.0**53, 3])
    with pytest.raises(ValueError, match="An id of 'trace' is the number -inf, too large"):
        ids([1, -math.inf, 3])
    # integers are floats in a column with a missing one: which is told first
    for none in (math.nan, None, pd.NA, pd.NaT, " "):
        with pytest.raises(ValueError, match="The trace_id is missing in row 3"):
            ids(["a", "b", none], object)
    with pytest.raises(ValueError, match="The trace_id is missing in row 2"):
        ids([big, None], "Int64")


def test_ids_of_lines_that_are_numbers():
    gpd = pytest.importorskip("geopandas")
    from shapely import LineString

    lines = [LineString([(1, 2), (3, 4)])] * 2

    def ids(**columns):
        return _matching._assign_trace(gpd.GeoDataFrame(columns, geometry=lines, crs=4326)).ids

    # NaN is no id, and one that is not needed is not looked at
    assert ids(id=[math.nan, 5], name=["a", "b"]) == ["a", "5"]
    assert ids(id=[1.0, 5.0], name=[math.inf, 1]) == ["1", "5"]
    with pytest.raises(ValueError, match="too large to be exact"):
        ids(id=[1, 2.0**60])
