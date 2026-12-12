import numpy as np
import pandas as pd
import pytest

import peabiru

COLS = [
    "from_id", "from_lat", "from_lon", "to_id", "to_lat", "to_lon", "option",
    "departure_time", "total_duration", "total_distance", "segment", "mode",
    "segment_duration", "wait", "distance", "route",
]


def test_columns_types_and_geometry(network, points, departure):
    gpd = pytest.importorskip("geopandas")
    it = peabiru.detailed_itineraries(
        network, points.iloc[:5], points.iloc[5:10], mode="WALK",
        departure_datetime=departure, n_threads=2,
    )
    assert isinstance(it, gpd.GeoDataFrame)
    assert list(it.columns) == COLS + ["geometry"]
    assert it.crs == "EPSG:4326"
    assert len(it) > 0
    for c in ["option", "total_distance", "segment", "distance"]:
        assert it[c].dtype == np.int32
    assert set(it["departure_time"]) == {"14:00:00"}
    assert (it["mode"] == "WALK").all()
    assert set(it.geometry.geom_type) == {"LineString"}
    df = peabiru.detailed_itineraries(
        network, points.iloc[:5], points.iloc[5:10], mode="WALK",
        departure_datetime=departure, drop_geometry=True, n_threads=2,
    )
    assert type(df) is pd.DataFrame
    pd.testing.assert_frame_equal(df, pd.DataFrame(it.drop(columns="geometry")))


def test_pairs_all_to_all_and_output_dir(network, points, departure, tmp_path):
    a = peabiru.detailed_itineraries(
        network, points.iloc[:3], points.iloc[3:5], mode="CAR", departure_datetime=departure,
        all_to_all=True, drop_geometry=True,
    )
    pairs = list(dict.fromkeys(zip(a["from_id"], a["to_id"])))
    want = [(o, d) for o in points["id"][:3] for d in points["id"][3:5]]
    assert pairs == [(str(o), str(d)) for o, d in want]
    with pytest.warns(UserWarning, match="'origins' was expanded"):
        peabiru.detailed_itineraries(
            network, points.iloc[:1], points.iloc[3:5], mode="CAR",
            departure_datetime=departure, drop_geometry=True,
        )
    with pytest.raises(ValueError, match="same number of rows"):
        peabiru.detailed_itineraries(
            network, points.iloc[:3], points.iloc[3:5], mode="CAR", departure_datetime=departure,
        )
    out = peabiru.detailed_itineraries(
        network, points.iloc[:3], points.iloc[3:6], mode="WALK", departure_datetime=departure,
        drop_geometry=True, output_dir=tmp_path,
    )
    assert out == tmp_path
    files = sorted(p.name for p in tmp_path.iterdir())
    assert files and all(f.startswith("from_") and "_to_" in f for f in files)
    # with the geometry: the WKT text last, quoted
    geo = tmp_path / "geo"
    geo.mkdir()
    peabiru.detailed_itineraries(
        network, points.iloc[:3], points.iloc[3:6], mode="WALK", departure_datetime=departure,
        output_dir=geo,
    )
    for f in geo.iterdir():
        lines = f.read_text().splitlines()
        assert lines[0].endswith(",route,geometry")
        assert all(line.endswith(')"') and ',"LINESTRING (' in line for line in lines[1:])


def test_osm_link_ids(network, points, departure):
    pytest.importorskip("geopandas")
    it = peabiru.detailed_itineraries(
        network, points.iloc[:5], points.iloc[5:10], mode="CAR",
        departure_datetime=departure, osm_link_ids=True,
    )
    ids = ["osm_id_list", "edge_id_list", "board_stop_id", "alight_stop_id"]
    assert list(it.columns) == COLS + ids + ["geometry"]
    for c in ids[:2]:
        assert it[c].str.fullmatch(r"\[(\d+(, \d+)*)?\]").all()
    assert (it["board_stop_id"] == "").all() and (it["alight_stop_id"] == "").all()
    plain = peabiru.detailed_itineraries(
        network, points.iloc[:5], points.iloc[5:10], mode="CAR", departure_datetime=departure,
    )
    assert it.drop(columns=ids).equals(plain)


def test_unsupported_options(network, points, departure):
    def di(**kw):
        return peabiru.detailed_itineraries(
            network, points.iloc[:1], points.iloc[1:2], departure_datetime=departure, **kw
        )

    with pytest.raises(ValueError, match="drop_geometry"):
        di(mode="WALK", osm_link_ids=True, drop_geometry=True)
    with pytest.raises(ValueError, match="Must be 0"):
        di(mode="WALK", suboptimal_minutes=5)
    with pytest.raises(peabiru.UnsupportedError):
        di(mode="WALK", fare_structure={"type": "boston"})
    # the sample's GTFS is frequency-based, which is refused here
    with pytest.raises(ValueError, match="frequencies"):
        di(mode=["WALK", "TRANSIT"])


def test_scenarios_slow_the_car(network, points, departure):
    def di(**kw):
        return peabiru.detailed_itineraries(
            network, points.iloc[:10], points.iloc[10:20], mode="CAR",
            departure_datetime=departure, drop_geometry=True, **kw
        )

    base = di()
    pd.testing.assert_frame_equal(di(carspeed_scale=1), base)
    slow = di(carspeed_scale=0.5)
    assert (slow["total_duration"].to_numpy() >= base["total_duration"].to_numpy()).all()
    assert (slow["total_duration"].to_numpy() > base["total_duration"].to_numpy()).any()


def test_ride_details_adds_its_columns_after_route(network, points, departure):
    def run(**kw):
        return peabiru.detailed_itineraries(
            network, points.iloc[:5], points.iloc[5:10], mode="WALK",
            departure_datetime=departure, n_threads=2, **kw)

    columns = ["trip_id", "pattern", "direction_id", "board_stop_id", "alight_stop_id",
               "board_stop_sequence", "alight_stop_sequence"]
    plain = run(drop_geometry=True)
    x = run(drop_geometry=True, ride_details=True)
    at = list(x.columns).index("route")
    assert list(x.columns[at + 1:at + 8]) == columns
    pd.testing.assert_frame_equal(x.drop(columns=columns), plain)
    assert x[columns].isna().all().all()
    assert [str(x[c].dtype) for c in columns] == [
        "object", "Int32", "Int32", "object", "object", "Int32", "Int32"]
    both = run(ride_details=True, osm_link_ids=True)
    assert list(both.columns[at + 1:]) == columns + ["osm_id_list", "edge_id_list", "geometry"]
    with pytest.raises(Exception, match="ride_details"):
        run(ride_details="yes")


def test_rides_of_scheduled_itineraries_join_the_tables(departure):
    import os

    path = os.environ.get("PEABIRU_POA")
    if not path:
        pytest.skip("PEABIRU_POA is not set")
    network = peabiru.build_network(path, n_threads=2)
    box = peabiru.street_network_bbox(network, output="vector")
    xmin, ymin, xmax, ymax = (box[k] for k in ("xmin", "ymin", "xmax", "ymax"))
    k = np.arange(1, 241)
    pts = pd.DataFrame({
        "id": k.astype(str),
        "lon": xmin + (0.3 + 0.4 * ((k * 0.6180339887) % 1)) * (xmax - xmin),
        "lat": ymin + (0.3 + 0.4 * ((k * 0.7548776662) % 1)) * (ymax - ymin),
    })
    legs = peabiru.detailed_itineraries(
        network, pts.iloc[:120], pts.iloc[120:], mode=["WALK", "TRANSIT"],
        departure_datetime=departure, n_threads=2, drop_geometry=True, ride_details=True)
    rides = legs[legs["pattern"].notna()].reset_index(drop=True)
    assert len(rides) > 50
    assert rides["trip_id"].notna().all()
    rides["ride"] = range(len(rides))
    tables = peabiru.transit_patterns(network, stop_times=True)
    stops = rides.merge(tables["pattern_stops"], on="pattern")
    stops = stops[stops["stop_sequence"].between(
        stops["board_stop_sequence"], stops["alight_stop_sequence"])]
    stops = stops.merge(tables["stop_times"], on=["pattern", "trip_id", "stop_sequence"])
    stops = stops.sort_values(["ride", "stop_sequence"])
    assert len(stops) == int((rides["alight_stop_sequence"] - rides["board_stop_sequence"] + 1).sum())
    first, last = stops.groupby("ride").first(), stops.groupby("ride").last()
    assert list(first["stop_id"]) == list(rides["board_stop_id"])
    assert list(last["stop_id"]) == list(rides["alight_stop_id"])
    seconds = (last["arrival"] - first["departure"]).to_numpy()
    assert (abs(rides["segment_duration"].to_numpy() * 60 - seconds) <= 3.001).all()
    along = (last["shape_dist"] - first["shape_dist"]).to_numpy()
    assert (abs(rides["distance"].to_numpy() - along) <= 0.501).all()
