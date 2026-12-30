"""build_network(street_names=True) and street_edges(). The values are the
core's, tested there; these check the Python layer."""

import os
import pickle
import re
import shutil
import warnings

import numpy as np
import pandas as pd
import pytest

import peabiru

COLUMNS = ["edge_id", "osm_id", "name", "ref", "destination", "destination_ref",
           "junction_ref", "highway", "class", "roundabout", "ramp", "length_m"]
TEXTS = COLUMNS[2:8]
DTYPES = ["int32", "int64"] + ["object"] * 7 + ["bool", "bool", "float64"]


@pytest.fixture(scope="module")
def named():
    return peabiru.build_network(peabiru.sample_data_path(), n_threads=2, street_names=True)


def test_a_row_per_id_in_the_order_given(named):
    x = peabiru.street_edges(named, [172, 83, 172])
    assert list(x.columns) == COLUMNS
    assert [str(d) for d in x.dtypes] == DTYPES
    assert x["edge_id"].tolist() == [172, 83, 172]
    assert x["osm_id"].tolist() == [8579499, 8579169, 8579499]
    assert x["name"].tolist() == [None, "Rua Conselheiro Furtado", None]
    assert x["destination"][1] == "Cambuci;Paraiso;Aclima\u00e7\u00e3o"
    assert x["highway"].tolist() == ["trunk_link", "tertiary", "trunk_link"]
    assert x["class"].tolist() == ["OTHER", "TERTIARY", "OTHER"]
    assert x["ramp"].tolist() == [True, False, True]
    assert x["roundabout"].tolist() == [False, False, False]
    assert x["length_m"].tolist() == pytest.approx([36.648, 32.398, 36.648])
    for same in (np.array([172, 83, 172]), pd.Series([172, 83, 172]), (172.0, 83, 172), "[172, 83, 172]"):
        pd.testing.assert_frame_equal(peabiru.street_edges(named, same), x)
    # no ids, no rows
    for none in ([], np.array([], dtype=int), "[]", "[ ]"):
        y = peabiru.street_edges(named, none)
        assert y.shape == (0, 12)
        assert [str(d) for d in y.dtypes] == DTYPES


def test_the_edge_id_list_of_an_itinerary(named, points):
    pytest.importorskip("geopandas")
    trip = peabiru.detailed_itineraries(
        named, points.iloc[[0]], points.iloc[[20]], mode="CAR", osm_link_ids=True, n_threads=2
    )
    assert len(trip) == 1
    listed = trip["edge_id_list"].iloc[0]
    ids = [int(i) for i in re.findall(r"\d+", listed)]
    x = peabiru.street_edges(named, listed)
    assert x["edge_id"].tolist() == ids
    pd.testing.assert_frame_equal(x, peabiru.street_edges(named, ids))
    assert "Zona Sul;Av. 23 de Maio;Zona Oeste" in x["destination"].tolist()
    assert x["name"].notna().sum() > 10
    assert x["ramp"].tolist() == [h is not None and h.endswith("_link") for h in x["highway"]]
    # the same edges as the street network's
    e = peabiru.street_network_to_sf(named)["edges"].set_index("edge_index").loc[ids]
    assert x["osm_id"].tolist() == e["osm_id"].tolist()
    assert x["class"].tolist() == e["street_class"].tolist()
    assert x["length_m"].tolist() == e["length"].tolist()
    # the ways of the itinerary, which lists once a way followed for several edges
    ways = x["osm_id"][x["osm_id"] != x["osm_id"].shift()]
    assert ways.tolist() == [int(i) for i in re.findall(r"\d+", trip["osm_id_list"].iloc[0])]


def test_a_network_without_street_names_warns_and_gives_the_rest(network, named):
    with pytest.warns(UserWarning, match="built without street names") as caught:
        x = peabiru.street_edges(network, [172, 83])
    assert caught[0].filename == __file__
    with warnings.catch_warnings():
        warnings.simplefilter("error")
        y = peabiru.street_edges(named, [172, 83])
    assert all(v is None for c in TEXTS for v in x[c])
    assert [str(d) for d in x.dtypes] == DTYPES
    assert not x["ramp"].any()
    same = [c for c in COLUMNS if c not in TEXTS + ["ramp"]]
    pd.testing.assert_frame_equal(x[same], y[same])
    # info() and printing say which is which
    assert (network.info()["street_names"], named.info()["street_names"]) == (False, True)
    assert "edges, with street names\n" in repr(named)
    assert "street names" not in repr(network)


def test_street_edges_checks_its_arguments(named):
    n = named.info()["edges"]
    refused = rf"edge_ids: {n} \(number 2 of the list\) is not an edge of the network"
    for ids in ([1, n], f"[1, {n}]"):
        with pytest.raises(ValueError, match=refused):
            peabiru.street_edges(named, ids)
    for ids, kind, match in [
        ([-1], ValueError, "Element 1 is not >= 0"),
        ([1.5], TypeError, "not close to an integer"),
        ([1, None], ValueError, "Contains missing values"),
        (None, TypeError, "not 'None'"),
        (True, TypeError, "Must be of type 'integerish'"),
        ("1, 2", ValueError, "Must be whole numbers, or one string"),
        ("[1, 2.5]", ValueError, "Must be whole numbers, or one string"),
        ("[99999999999]", ValueError, "Element 1 is not <= "),
        ([99999999999], ValueError, "Element 1 is not <= "),
        (["[1]", "[2]"], ValueError, "Must have length 1"),
    ]:
        with pytest.raises(kind, match=f"'edge_ids' failed: .*{match}"):
            peabiru.street_edges(named, ids)
    with pytest.raises(TypeError, match="network"):
        peabiru.street_edges("network", [1])
    for value in (None, "yes"):
        with pytest.raises((TypeError, ValueError), match="street_names"):
            peabiru.build_network(peabiru.sample_data_path(), street_names=value)


def test_street_names_are_saved_and_change_no_route(network, named, points, tmp_path):
    path = tmp_path / "named.network"
    peabiru.save_network(named, path)
    assert path.read_bytes()[8] == 2
    ids = range(named.info()["edges"])
    want = peabiru.street_edges(named, list(ids))
    for again in (peabiru.load_network(path), pickle.loads(pickle.dumps(named))):
        assert again.info() == named.info()
        pd.testing.assert_frame_equal(peabiru.street_edges(again, list(ids)), want)
    # without names, the format of before
    peabiru.save_network(network, path)
    assert path.read_bytes()[8] == 1
    assert peabiru.load_network(path).info()["street_names"] is False
    pd.testing.assert_frame_equal(
        peabiru.travel_time_matrix(named, points, points, mode="CAR", n_threads=2),
        peabiru.travel_time_matrix(network, points, points, mode="CAR", n_threads=2),
    )


def test_the_cache_tells_street_names_apart(tmp_path, capsys):
    data = shutil.copytree(peabiru.sample_data_path(), tmp_path / "spo")

    def said(**kw):
        capsys.readouterr()
        net = peabiru.build_network(data, n_threads=2, verbose=True, cache=True, **kw)
        return capsys.readouterr().err, net.info()["street_names"]

    assert "there is no cache yet" in said()[0]
    err, names = said(street_names=True)
    assert "built with other options (now street_names=true)" in err and names
    err, names = said(street_names=True)
    assert "from the cache" in err and names
    err, names = said()
    assert "built with other options" in err and not names
    assert os.path.exists(data / "peabiru.network")


def test_a_public_transport_scenario_keeps_the_street_names(named):
    stop = pd.DataFrame({"stop_id": ["new"], "lon": [-46.6335], "lat": [-23.5505]})
    scenario = peabiru.apply_transit_scenario(named, peabiru.add_stops(stop))
    assert scenario.info()["street_names"]
    assert "Rua Conselheiro Furtado" in peabiru.street_edges(scenario, [83, 172])["name"].tolist()
