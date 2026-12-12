"""detailed_itineraries() by public transport on the sample, whose GTFS is
frequency-based: routed with expected waits (the search of trip_options())."""

import warnings

import numpy as np
import pandas as pd
import pytest

import peabiru


def transit(network, points, departure, quiet=True, **kw):
    kw.setdefault("drop_geometry", True)
    kw.setdefault("n_threads", 2)
    with warnings.catch_warnings():
        if quiet:
            warnings.simplefilter("ignore", peabiru.ExpectedWaitWarning)
        return peabiru.detailed_itineraries(
            network, points.iloc[:12], points.iloc[12:24], mode=["WALK", "TRANSIT"],
            departure_datetime=departure, **kw,
        )


def test_expected_waits_with_a_warning(network, points, departure):
    with pytest.warns(peabiru.ExpectedWaitWarning, match="frequency-based trips") as seen:
        it = transit(network, points, departure, quiet=False)
    assert len([w for w in seen if w.category is peabiru.ExpectedWaitWarning]) == 1
    assert issubclass(peabiru.ExpectedWaitWarning, UserWarning)
    cols = list(it.columns)
    at = cols.index("wait")
    assert cols[at + 1:at + 4] == ["expected_wait", "distance", "route"]
    assert it["expected_wait"].dtype == np.bool_
    ride = it["route"] != ""
    assert ride.sum() > 5
    # every route of the sample runs by frequency without exact_times
    assert (it["expected_wait"] == ride).all()
    assert (it.loc[~ride, "wait"] == 0).all()
    # a minute to board and half a headway (a minute, at least)
    assert (it.loc[ride, "wait"] >= 1.5).all()
    # legs and waits add up to the total (each rounded to a tenth)
    g = it.assign(t=it["segment_duration"] + it["wait"]).groupby(["from_id", "to_id", "option"])
    off = (g["t"].sum() - g["total_duration"].first()).abs()
    assert (off <= 0.1 * g.size() + 1e-9).all()
    assert (it["option"] == 1).all()
    # the same on every call, whatever the threads
    pd.testing.assert_frame_equal(transit(network, points, departure), it)
    pd.testing.assert_frame_equal(transit(network, points, departure, n_threads=1), it)


def test_the_fastest_option_of_trip_options(network, points, departure):
    it = transit(network, points, departure, ride_details=True)
    opt = peabiru.trip_options(
        network, points.iloc[:12], points.iloc[12:24], mode=["WALK", "TRANSIT"],
        departure_datetime=departure, criteria=["TIME"], drop_geometry=True,
        ride_details=True, n_threads=2,
    )
    legs = opt.itineraries
    best = legs[legs["option"] == 1].reset_index(drop=True)
    shared = [c for c in it.columns if c in best.columns]
    assert {"from_id", "to_id", "segment", "mode", "segment_duration", "wait", "distance",
            "route", "trip_id", "pattern", "board_stop_id", "alight_stop_id"} <= set(shared)
    pd.testing.assert_frame_equal(it[shared], best[shared])
    # a ride names the trip of frequencies.txt that gives its times
    assert it.loc[it["expected_wait"], "trip_id"].notna().all()


def test_alternatives_fares_and_limits(network, points, departure):
    it = transit(network, points, departure)
    alt = transit(network, points, departure, shortest_path=False)
    key = ["from_id", "to_id"]
    pd.testing.assert_series_equal(
        alt.groupby(key)["total_duration"].min(), it.groupby(key)["total_duration"].min()
    )
    assert len(alt.drop_duplicates(key + ["option"])) >= len(it.drop_duplicates(key + ["option"]))
    with pytest.raises(ValueError, match="Must be 0 on a network with frequency-based trips"):
        transit(network, points, departure, shortest_path=False, suboptimal_minutes=5)
    # 200 departure minutes are no problem to a search that draws nothing
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", peabiru.ExpectedWaitWarning)
        peabiru.detailed_itineraries(
            network, points.iloc[:1], points.iloc[19:20], mode=["WALK", "TRANSIT"],
            departure_datetime=departure, time_window=200, shortest_path=False,
            max_trip_duration=30, drop_geometry=True,
        )
    fares = peabiru.setup_fare_structure(network, base_fare=4.4, by="MODE")
    fared = transit(network, points, departure, fare_structure=fares)
    assert {"total_fare", "cumulative_fare", "expected_wait"} <= set(fared.columns)
    assert list(fared["total_duration"]) == list(it["total_duration"])
    g = fared.assign(ride=fared["route"] != "").groupby(key)
    assert ((g["total_fare"].max() > 0) == (g["ride"].sum() > 0)).all()
    one = transit(network, points, departure, max_rides=1)
    assert (one.assign(ride=one["route"] != "").groupby(key)["ride"].sum() <= 1).all()


def test_street_itineraries_have_no_column_or_warning(network, points, departure):
    with warnings.catch_warnings():
        warnings.simplefilter("error", peabiru.ExpectedWaitWarning)
        it = peabiru.detailed_itineraries(
            network, points.iloc[:3], points.iloc[3:6], mode="WALK",
            departure_datetime=departure, drop_geometry=True,
        )
    assert "expected_wait" not in it.columns


def test_geometry_and_output_dir(network, points, departure, tmp_path):
    pytest.importorskip("geopandas")
    it = transit(network, points, departure, drop_geometry=False)
    assert list(it.columns)[-1] == "geometry" and "expected_wait" in it.columns
    with pytest.warns(peabiru.ExpectedWaitWarning):
        out = peabiru.detailed_itineraries(
            network, points.iloc[:4], points.iloc[20:24], mode=["WALK", "TRANSIT"],
            departure_datetime=departure, drop_geometry=True, output_dir=tmp_path,
        )
    assert out == tmp_path
    files = sorted(tmp_path.glob("*.csv"))
    assert files
    rows = pd.concat([pd.read_csv(f, dtype={"from_id": str, "to_id": str}) for f in files])
    cols = list(rows.columns)
    assert cols[cols.index("wait") + 1] == "expected_wait"
    assert rows["expected_wait"].dtype == np.bool_
    assert ",true," in files[0].read_text() or ",false," in files[0].read_text()
